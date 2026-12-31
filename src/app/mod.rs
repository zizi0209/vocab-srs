//! Application state, screen router, and per-screen event controllers.

mod audio_ctrl;
mod flashcard;
mod menu;
mod practice;
mod stats;
mod study;

use crate::audio::TtsSpeaker;
use crate::error::AppError;
use crate::loader::{default_deck_dirs, discover_decks};
use crate::model::{Deck, DeckProgress, DeckStats, VocabEntry, WordProgress};
use crate::quiz::{build_hint, contains_japanese, MeaningSibling, SynonymIndex, TypingEvaluation};
use crate::srs::{compute_deck_stats, PracticeScope, PromptReason, ReviewFeedback};
use crate::storage::load_progress;
use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Active screen in the terminal UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    DeckMenu,
    Flashcard,
    PracticeSetup,
    Study,
    DeckStats,
    SessionComplete,
}

/// Current interaction phase inside the Study (Repetition) screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StudyPhase {
    Answering,
    FeedbackCorrect {
        feedback: ReviewFeedback,
    },
    FeedbackIncorrect {
        evaluation: TypingEvaluation,
        feedback: ReviewFeedback,
        retype_input: String,
        retype_mismatch: bool,
    },
}

/// State for an active Smart Flashcard micro-batch before SRS repetition.
#[derive(Debug, Clone)]
pub struct FlashcardSession {
    pub queue: Vec<VocabEntry>,
    pub current_idx: usize,
    pub flipped: bool,
    pub completed_in_batch: usize,
    pub total_unique: usize,
    pub repeat_counts: HashMap<String, u32>,
    pub meaning_siblings: HashMap<String, Vec<MeaningSibling>>,
    pub study_notice: Option<String>,
}

impl FlashcardSession {
    /// Returns the currently visible flashcard entry.
    pub fn current_entry(&self) -> Option<&VocabEntry> {
        self.queue.get(self.current_idx)
    }

    /// Returns same-meaning siblings in the deck for the current flashcard entry.
    pub fn current_siblings(&self) -> &[MeaningSibling] {
        self.current_entry()
            .and_then(|e| self.meaning_siblings.get(&e.id))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

/// Non-penalized feedback when the user types a valid same-meaning sibling from the deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynonymNudge {
    pub typed_word: String,
    pub matched_sibling_word: String,
    pub matched_sibling_meaning: String,
    pub pos_compatible: bool,
    pub disambiguation_hint: Option<String>,
}

/// Active card currently displayed on the Study (Repetition) screen.
#[derive(Debug, Clone)]
pub struct ActiveCard {
    pub entry: VocabEntry,
    pub reason: PromptReason,
    pub word_progress: WordProgress,
    pub masked_example: Option<String>,
    pub meaning_siblings: Vec<MeaningSibling>,
    pub synonym_nudge: Option<SynonymNudge>,
    pub hint_level: u8,
    pub show_example_meaning: bool,
    pub input: String,
    pub empty_submit_notice: bool,
    pub effective_base_turn: u64,
}

/// Loaded deck paired with its persisted progress, computed stats, and prebuilt synonym index.
#[derive(Debug, Clone)]
pub struct DeckSlot {
    pub deck: Deck,
    pub progress: DeckProgress,
    pub stats: DeckStats,
    pub synonym_index: SynonymIndex,
}

/// Voluntary practice round targeting a chosen level or full deck.
#[derive(Debug, Clone)]
pub struct PracticeSession {
    pub scope: PracticeScope,
    pub update_srs: bool,
    pub queue: Vec<String>,
    pub total_words: usize,
    pub completed_words: usize,
}

/// Top-level application state.
pub struct App {
    pub screen: Screen,
    pub should_quit: bool,
    pub deck_dirs: Vec<PathBuf>,
    pub decks: Vec<DeckSlot>,
    pub load_errors: Vec<String>,
    pub selected_deck_idx: usize,
    pub status_message: Option<String>,

    // Active session state
    pub active_deck_idx: Option<usize>,
    pub cram_mode: bool,
    pub practice_session: Option<PracticeSession>,
    pub practice_setup_idx: usize,
    pub practice_update_srs: bool,
    pub flashcard: Option<FlashcardSession>,
    pub active_card: Option<ActiveCard>,
    pub study_phase: StudyPhase,
    pub last_word_id: Option<String>,
    pub session_answered: u32,
    pub session_correct: u32,
    pub session_streak: u32,
    pub rng_counter: u64,

    // Audio TTS connector
    pub speaker: TtsSpeaker,

    // Stats screen state
    pub stats_scroll: usize,
    pub confirm_reset: bool,
}

impl App {
    /// Initializes application state by scanning default deck folders and loading saved progress.
    pub fn initialize() -> Result<Self, AppError> {
        Self::initialize_with(default_deck_dirs(), TtsSpeaker::new_lazy())
    }

    /// Initializes application state with explicit deck directories and TTS connector.
    pub fn initialize_with(deck_dirs: Vec<PathBuf>, speaker: TtsSpeaker) -> Result<Self, AppError> {
        if !deck_dirs.iter().any(|d| d.exists()) {
            if let Some(primary) = deck_dirs.first() {
                std::fs::create_dir_all(primary).map_err(|source| AppError::DeckDirAccess {
                    path: primary.clone(),
                    source,
                })?;
            }
        }

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);

        let mut app = Self {
            screen: Screen::DeckMenu,
            should_quit: false,
            deck_dirs,
            decks: Vec::new(),
            load_errors: Vec::new(),
            selected_deck_idx: 0,
            status_message: None,
            active_deck_idx: None,
            cram_mode: false,
            practice_session: None,
            practice_setup_idx: 0,
            practice_update_srs: false,
            flashcard: None,
            active_card: None,
            study_phase: StudyPhase::Answering,
            last_word_id: None,
            session_answered: 0,
            session_correct: 0,
            session_streak: 0,
            rng_counter: seed,
            speaker,
            stats_scroll: 0,
            confirm_reset: false,
        };

        app.reload_decks()?;
        Ok(app)
    }

    /// Re-scans the deck directories, loads saved progress, and builds synonym indices.
    pub fn reload_decks(&mut self) -> Result<(), AppError> {
        let (loaded_decks, per_file_errors) = discover_decks(&self.deck_dirs)?;
        let now = Utc::now();

        let mut slots = Vec::with_capacity(loaded_decks.len());
        let mut errors: Vec<String> = per_file_errors.into_iter().map(|e| e.to_string()).collect();

        for deck in loaded_decks {
            match load_progress(&deck) {
                Ok(progress) => {
                    let stats = compute_deck_stats(&deck, &progress, now);
                    let synonym_index = SynonymIndex::from_deck(&deck);
                    slots.push(DeckSlot {
                        deck,
                        progress,
                        stats,
                        synonym_index,
                    });
                }
                Err(err) => {
                    errors.push(err.to_string());
                }
            }
        }

        self.decks = slots;
        self.load_errors = errors;
        if self.selected_deck_idx >= self.decks.len() {
            self.selected_deck_idx = self.decks.len().saturating_sub(1);
        }
        Ok(())
    }

    /// Routes a keyboard event to the active screen controller.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            let _ = self.speaker.stop();
            self.should_quit = true;
            return;
        }

        match self.screen {
            Screen::DeckMenu => self.handle_menu_key(key),
            Screen::Flashcard => self.handle_flashcard_key(key),
            Screen::PracticeSetup => self.handle_practice_setup_key(key),
            Screen::Study => self.handle_study_key(key),
            Screen::DeckStats => self.handle_stats_key(key),
            Screen::SessionComplete => self.handle_complete_key(key),
        }
    }

    /// Returns the formatted hint string for the active card if any hint has been requested.
    pub fn active_hint_text(&self) -> Option<String> {
        let card = self.active_card.as_ref()?;
        if card.hint_level == 0 {
            return None;
        }
        let pattern = build_hint(&card.entry.word, card.hint_level);
        if card.hint_level >= 2 {
            if let Some(ipa) = &card.entry.ipa {
                let label = if contains_japanese(&card.entry.word) {
                    "Đọc"
                } else {
                    "IPA"
                };
                return Some(format!("{pattern}   {label}: {ipa}"));
            }
        }
        Some(pattern)
    }

    pub(super) fn reset_session_counters(&mut self, deck_idx: usize, cram_mode: bool) {
        self.active_deck_idx = Some(deck_idx);
        self.cram_mode = cram_mode;
        self.practice_session = None;
        self.session_answered = 0;
        self.session_correct = 0;
        self.session_streak = 0;
        self.last_word_id = None;
        self.flashcard = None;
        self.active_card = None;
    }
}
