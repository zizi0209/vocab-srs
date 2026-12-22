use crate::audio::TtsSpeaker;
use crate::error::AppError;
use crate::loader::{default_deck_dirs, discover_decks};
use crate::model::{Deck, DeckProgress, DeckStats, VocabEntry, WordProgress};
use crate::quiz::{
    build_hint, contains_japanese, evaluate_typing_with_reading, extract_japanese_kana_reading,
    mask_word_in_sentence, TypingEvaluation,
};
use crate::srs::{
    apply_answer, apply_flashcard_studied, compute_deck_stats, has_due_repetition,
    rank_weak_words, select_flashcard_batch, select_next_prompt, AnswerOutcome, PromptReason,
    ReviewFeedback,
};
use crate::storage::{load_progress, reset_progress, save_progress};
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
    pub study_notice: Option<String>,
}

impl FlashcardSession {
    /// Returns the currently visible flashcard entry.
    pub fn current_entry(&self) -> Option<&VocabEntry> {
        self.queue.get(self.current_idx)
    }
}

/// Active card currently displayed on the Study (Repetition) screen.
#[derive(Debug, Clone)]
pub struct ActiveCard {
    pub entry: VocabEntry,
    pub reason: PromptReason,
    pub word_progress: WordProgress,
    pub masked_example: Option<String>,
    pub hint_level: u8,
    pub show_example_meaning: bool,
    pub input: String,
    pub empty_submit_notice: bool,
    pub effective_base_turn: u64,
}

/// Loaded deck paired with its persisted progress and computed summary stats.
#[derive(Debug, Clone)]
pub struct DeckSlot {
    pub deck: Deck,
    pub progress: DeckProgress,
    pub stats: DeckStats,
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
        if let Some(primary) = deck_dirs.first() {
            if !primary.exists() {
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

    /// Re-scans the deck directories and loads progress for each discovered deck.
    pub fn reload_decks(&mut self) -> Result<(), AppError> {
        let (loaded_decks, per_file_errors) = discover_decks(&self.deck_dirs)?;
        let now = Utc::now();

        let mut slots = Vec::with_capacity(loaded_decks.len());
        let mut errors: Vec<String> = per_file_errors.into_iter().map(|e| e.to_string()).collect();

        for deck in loaded_decks {
            match load_progress(&deck) {
                Ok(progress) => {
                    let stats = compute_deck_stats(&deck, &progress, now);
                    slots.push(DeckSlot {
                        deck,
                        progress,
                        stats,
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

    /// Handles a single keyboard event based on the active screen.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            let _ = self.speaker.stop();
            self.should_quit = true;
            return;
        }

        match self.screen {
            Screen::DeckMenu => self.handle_menu_key(key),
            Screen::Flashcard => self.handle_flashcard_key(key),
            Screen::Study => self.handle_study_key(key),
            Screen::DeckStats => self.handle_stats_key(key),
            Screen::SessionComplete => self.handle_complete_key(key),
        }
    }

    fn handle_menu_key(&mut self, key: KeyEvent) {
        self.status_message = None;
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                let _ = self.speaker.stop();
                self.should_quit = true;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.decks.is_empty() {
                    self.selected_deck_idx = self.selected_deck_idx.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.decks.is_empty() {
                    self.selected_deck_idx =
                        (self.selected_deck_idx + 1).min(self.decks.len() - 1);
                }
            }
            KeyCode::Char('r') => match self.reload_decks() {
                Ok(()) => {
                    self.status_message =
                        Some(format!("Đã tải lại {} bộ từ vựng.", self.decks.len()));
                }
                Err(err) => {
                    self.status_message = Some(format!("Lỗi tải lại: {err}"));
                }
            },
            KeyCode::Char('o') => {
                self.toggle_selected_order();
            }
            KeyCode::Char('a') => {
                self.toggle_auto_pronounce(self.selected_deck_idx);
            }
            KeyCode::Char('v') => {
                self.toggle_voice_preference(self.selected_deck_idx, false);
            }
            KeyCode::Char('f') if !self.decks.is_empty() => {
                self.start_flashcard_session(self.selected_deck_idx);
            }
            KeyCode::Char('s') if !self.decks.is_empty() => {
                self.active_deck_idx = Some(self.selected_deck_idx);
                self.stats_scroll = 0;
                self.confirm_reset = false;
                self.screen = Screen::DeckStats;
            }
            KeyCode::Enter if !self.decks.is_empty() => {
                self.start_session(self.selected_deck_idx, false);
            }
            _ => {}
        }
    }

    fn toggle_selected_order(&mut self) {
        let Some(slot) = self.decks.get_mut(self.selected_deck_idx) else {
            return;
        };
        slot.progress.new_word_order = slot.progress.new_word_order.toggle();
        let label = slot.progress.new_word_order.label();
        match save_progress(&slot.deck, &slot.progress) {
            Ok(()) => {
                self.status_message = Some(format!("Đã đổi thứ tự từ mới: {label}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Không thể lưu cấu hình: {err}"));
            }
        }
    }

    fn toggle_auto_pronounce(&mut self, deck_idx: usize) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            return;
        };
        slot.progress.auto_pronounce = !slot.progress.auto_pronounce;
        let state_label = if slot.progress.auto_pronounce {
            "BẬT"
        } else {
            "TẮT"
        };
        match save_progress(&slot.deck, &slot.progress) {
            Ok(()) => {
                self.status_message = Some(format!("Tự động phát âm: {state_label}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Không thể lưu cấu hình âm thanh: {err}"));
            }
        }
    }

    fn toggle_voice_preference(&mut self, deck_idx: usize, speak_sample: bool) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            return;
        };
        slot.progress.voice_preference = slot.progress.voice_preference.toggle();
        let voice = slot.progress.voice_preference;
        let label = voice.label();
        match save_progress(&slot.deck, &slot.progress) {
            Ok(()) => {
                self.status_message = Some(format!("Đã chuyển giọng đọc: {label}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Không thể lưu giọng đọc: {err}"));
            }
        }
        if speak_sample {
            self.speak_current_word();
        }
    }

    fn speak_text_for_active_deck(&mut self, text: &str) {
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(slot) = self.decks.get(deck_idx) else {
            return;
        };
        let voice = slot.progress.voice_preference;
        match self.speaker.speak(text, voice) {
            Ok(()) => {
                let notice = if self.screen == Screen::Study
                    && matches!(self.study_phase, StudyPhase::Answering)
                {
                    "🔊 Đang phát âm gợi ý...".to_string()
                } else {
                    format!("🔊 Đang đọc: {text}")
                };
                if self.screen == Screen::Flashcard {
                    if let Some(fc) = self.flashcard.as_mut() {
                        fc.study_notice = Some(notice);
                    }
                } else {
                    self.status_message = Some(notice);
                }
            }
            Err(err) => {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    fn speak_current_word(&mut self) {
        let text = match self.screen {
            Screen::Flashcard => self
                .flashcard
                .as_ref()
                .and_then(|fc| fc.current_entry())
                .map(speech_text_for_entry),
            Screen::Study => self
                .active_card
                .as_ref()
                .map(|c| speech_text_for_entry(&c.entry)),
            _ => None,
        };
        if let Some(word) = text {
            self.speak_text_for_active_deck(&word);
        }
    }

    fn speak_current_example(&mut self) {
        let example = match self.screen {
            Screen::Flashcard => self
                .flashcard
                .as_ref()
                .and_then(|fc| fc.current_entry())
                .and_then(|e| e.example.clone()),
            Screen::Study => {
                let revealed = !matches!(self.study_phase, StudyPhase::Answering);
                if revealed {
                    self.active_card
                        .as_ref()
                        .and_then(|c| c.entry.example.clone())
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(sentence) = example {
            self.speak_text_for_active_deck(&sentence);
        }
    }

    fn reset_session_counters(&mut self, deck_idx: usize, cram_mode: bool) {
        self.active_deck_idx = Some(deck_idx);
        self.cram_mode = cram_mode;
        self.session_answered = 0;
        self.session_correct = 0;
        self.session_streak = 0;
        self.last_word_id = None;
        self.flashcard = None;
        self.active_card = None;
    }

    fn start_session(&mut self, deck_idx: usize, cram_mode: bool) {
        self.reset_session_counters(deck_idx, cram_mode);
        if cram_mode {
            self.advance_to_next_card();
            return;
        }

        let now = Utc::now();
        let should_run_srs = self
            .decks
            .get(deck_idx)
            .is_some_and(|slot| has_due_repetition(&slot.deck, &slot.progress, now));

        if should_run_srs {
            self.advance_to_next_card();
        } else {
            self.start_flashcard_batch(deck_idx);
        }
    }

    fn start_flashcard_session(&mut self, deck_idx: usize) {
        self.reset_session_counters(deck_idx, false);
        self.start_flashcard_batch(deck_idx);
    }

    fn start_flashcard_batch(&mut self, deck_idx: usize) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            self.screen = Screen::DeckMenu;
            return;
        };

        self.rng_counter = self.rng_counter.wrapping_add(1);
        let now = Utc::now();
        slot.stats = compute_deck_stats(&slot.deck, &slot.progress, now);
        let batch_size = slot.progress.flashcard_batch_size.max(1);
        let batch: Vec<VocabEntry> =
            select_flashcard_batch(&slot.deck, &slot.progress, batch_size, self.rng_counter)
                .into_iter()
                .cloned()
                .collect();

        if batch.is_empty() {
            // No unseen words left; continue directly into Repetition / Complete.
            self.flashcard = None;
            self.advance_to_next_card();
            return;
        }

        let total_unique = batch.len();
        let first_word = speech_text_for_entry(&batch[0]);
        let auto_speak = slot.progress.auto_pronounce;
        let voice = slot.progress.voice_preference;

        self.active_card = None;
        self.flashcard = Some(FlashcardSession {
            queue: batch,
            current_idx: 0,
            flipped: false,
            completed_in_batch: 0,
            total_unique,
            repeat_counts: HashMap::new(),
            study_notice: None,
        });
        self.screen = Screen::Flashcard;

        if auto_speak {
            if let Err(err) = self.speaker.speak(&first_word, voice) {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    fn handle_flashcard_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'Q') => {
                let _ = self.speaker.stop();
                self.flashcard = None;
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Char('p' | 'P') | KeyCode::F(3) => {
                self.speak_current_word();
            }
            KeyCode::Char('e' | 'E') | KeyCode::F(4) => {
                self.speak_current_example();
            }
            KeyCode::Char('a' | 'A') | KeyCode::F(5) => {
                self.toggle_auto_pronounce(deck_idx);
            }
            KeyCode::Char('v' | 'V') | KeyCode::F(6) => {
                self.toggle_voice_preference(deck_idx, true);
            }
            KeyCode::Char(' ') => {
                if let Some(fc) = self.flashcard.as_mut() {
                    fc.flipped = !fc.flipped;
                    fc.study_notice = None;
                }
            }
            KeyCode::Enter => {
                let is_flipped = self.flashcard.as_ref().is_some_and(|fc| fc.flipped);
                if !is_flipped {
                    if let Some(fc) = self.flashcard.as_mut() {
                        fc.flipped = true;
                        fc.study_notice = None;
                    }
                } else {
                    self.grade_flashcard(2);
                }
            }
            KeyCode::Char('1') => {
                self.repeat_current_flashcard();
            }
            KeyCode::Char('2') => {
                let is_flipped = self.flashcard.as_ref().is_some_and(|fc| fc.flipped);
                if is_flipped {
                    self.grade_flashcard(2);
                } else if let Some(fc) = self.flashcard.as_mut() {
                    fc.flipped = true;
                    fc.study_notice = Some("Đã lật thẻ — chọn lại [1/2/3] để đánh giá.".to_string());
                }
            }
            KeyCode::Char('3') => {
                let is_flipped = self.flashcard.as_ref().is_some_and(|fc| fc.flipped);
                if is_flipped {
                    self.grade_flashcard(3);
                } else if let Some(fc) = self.flashcard.as_mut() {
                    fc.flipped = true;
                    fc.study_notice = Some("Đã lật thẻ — chọn lại [1/2/3] để đánh giá.".to_string());
                }
            }
            KeyCode::Char('l' | 'L') => {
                let now = Utc::now();
                let has_due = self
                    .decks
                    .get(deck_idx)
                    .is_some_and(|slot| has_due_repetition(&slot.deck, &slot.progress, now));
                if has_due {
                    let _ = self.speaker.stop();
                    self.flashcard = None;
                    self.advance_to_next_card();
                } else if let Some(fc) = self.flashcard.as_mut() {
                    fc.study_notice = Some(
                        "Chưa có từ nào trong hàng đợi luyện gõ. Hãy học thẻ hiện tại rồi nhấn [2] hoặc [3].".to_string(),
                    );
                }
            }
            _ => {}
        }
    }

    fn repeat_current_flashcard(&mut self) {
        let Some(fc) = self.flashcard.as_mut() else {
            return;
        };
        let Some(entry) = fc.current_entry().cloned() else {
            return;
        };
        let count = fc.repeat_counts.entry(entry.id.clone()).or_insert(0);
        *count += 1;
        fc.queue.push(entry);
        fc.current_idx += 1;
        fc.flipped = false;
        fc.study_notice = Some("Đã đẩy thẻ về cuối cụm để xem lại lần nữa.".to_string());
        self.pronounce_active_flashcard_if_auto();
    }

    fn grade_flashcard(&mut self, confidence: u8) {
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(fc) = self.flashcard.as_mut() else {
            return;
        };
        let Some(entry) = fc.current_entry().cloned() else {
            return;
        };

        let offset = if confidence >= 3 {
            (fc.completed_in_batch as u64) + 4
        } else {
            (fc.completed_in_batch as u64) + 1
        };

        if let Some(slot) = self.decks.get_mut(deck_idx) {
            slot.progress = apply_flashcard_studied(&slot.progress, &entry.id, confidence, offset);
            slot.stats = compute_deck_stats(&slot.deck, &slot.progress, Utc::now());
            if let Err(err) = save_progress(&slot.deck, &slot.progress) {
                self.status_message = Some(format!("Cảnh báo lưu tiến trình: {err}"));
            }
        }

        fc.completed_in_batch += 1;
        fc.current_idx += 1;
        fc.flipped = false;
        fc.study_notice = None;

        if fc.current_idx >= fc.queue.len() {
            let _ = self.speaker.stop();
            self.flashcard = None;
            self.status_message = Some(
                "✓ Đã học xong cụm Flashcard! Bắt đầu luyện gõ theo Spaced Repetition.".to_string(),
            );
            self.advance_to_next_card();
        } else {
            self.pronounce_active_flashcard_if_auto();
        }
    }

    fn pronounce_active_flashcard_if_auto(&mut self) {
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(slot) = self.decks.get(deck_idx) else {
            return;
        };
        if !slot.progress.auto_pronounce {
            return;
        }
        let voice = slot.progress.voice_preference;
        if let Some(word) = self
            .flashcard
            .as_ref()
            .and_then(|fc| fc.current_entry())
            .map(speech_text_for_entry)
        {
            if let Err(err) = self.speaker.speak(&word, voice) {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    fn advance_to_next_card(&mut self) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            self.screen = Screen::DeckMenu;
            return;
        };

        self.rng_counter = self.rng_counter.wrapping_add(1);
        let now = Utc::now();
        slot.stats = compute_deck_stats(&slot.deck, &slot.progress, now);

        let next = select_next_prompt(
            &slot.deck,
            &slot.progress,
            now,
            self.cram_mode,
            self.last_word_id.as_deref(),
            self.rng_counter,
        );

        match next {
            Some(prompt) => {
                // Flashcard-first rule: introduce unseen words via Smart Flashcard before SRS typing.
                if !self.cram_mode
                    && prompt.reason == PromptReason::NewWord
                    && !prompt.word_progress.is_introduced()
                {
                    self.start_flashcard_batch(deck_idx);
                    return;
                }

                let effective_base_turn = prompt
                    .fast_forwarded_turn
                    .unwrap_or(slot.progress.total_turns);
                if let Some(ff) = prompt.fast_forwarded_turn {
                    slot.progress.total_turns = ff;
                }
                let masked_example = prompt
                    .entry
                    .example
                    .as_deref()
                    .map(|s| mask_word_in_sentence(s, &prompt.entry.word));

                self.active_card = Some(ActiveCard {
                    entry: prompt.entry.clone(),
                    reason: prompt.reason,
                    word_progress: prompt.word_progress,
                    masked_example,
                    hint_level: 0,
                    show_example_meaning: false,
                    input: String::new(),
                    empty_submit_notice: false,
                    effective_base_turn,
                });
                self.study_phase = StudyPhase::Answering;
                self.screen = Screen::Study;
            }
            None => {
                let _ = self.speaker.stop();
                self.active_card = None;
                self.screen = Screen::SessionComplete;
            }
        }
    }

    fn handle_study_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        // Global audio/mode shortcuts inside Study screen (safe even while typing).
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('p' | 'P') => {
                    self.speak_current_word();
                    return;
                }
                KeyCode::Char('e' | 'E') => {
                    self.speak_current_example();
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::F(3) => {
                self.speak_current_word();
                return;
            }
            KeyCode::F(4) => {
                self.speak_current_example();
                return;
            }
            KeyCode::F(5) => {
                self.toggle_auto_pronounce(deck_idx);
                return;
            }
            KeyCode::F(6) => {
                self.toggle_voice_preference(deck_idx, true);
                return;
            }
            _ => {}
        }

        match self.study_phase.clone() {
            StudyPhase::Answering => self.handle_answering_key(key),
            StudyPhase::FeedbackCorrect { .. } => match key.code {
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.status_message = None;
                    self.advance_to_next_card();
                }
                KeyCode::Char('p' | 'P') => self.speak_current_word(),
                KeyCode::Char('e' | 'E') => self.speak_current_example(),
                KeyCode::Char('a' | 'A') => self.toggle_auto_pronounce(deck_idx),
                KeyCode::Char('v' | 'V') => self.toggle_voice_preference(deck_idx, true),
                KeyCode::Esc => {
                    let _ = self.speaker.stop();
                    self.status_message = None;
                    self.active_card = None;
                    self.screen = Screen::DeckMenu;
                }
                _ => {}
            },
            StudyPhase::FeedbackIncorrect {
                evaluation,
                feedback,
                mut retype_input,
                ..
            } => match key.code {
                KeyCode::Esc => {
                    let _ = self.speaker.stop();
                    self.status_message = None;
                    self.active_card = None;
                    self.screen = Screen::DeckMenu;
                }
                KeyCode::Tab | KeyCode::F(1) => {
                    self.status_message = None;
                    self.advance_to_next_card();
                }
                KeyCode::Backspace => {
                    if key.modifiers.contains(KeyModifiers::CONTROL) {
                        retype_input.clear();
                    } else {
                        retype_input.pop();
                    }
                    self.study_phase = StudyPhase::FeedbackIncorrect {
                        evaluation,
                        feedback,
                        retype_input,
                        retype_mismatch: false,
                    };
                }
                KeyCode::Char(c) => {
                    if !key.modifiers.contains(KeyModifiers::CONTROL) {
                        retype_input.push(c);
                    }
                    self.study_phase = StudyPhase::FeedbackIncorrect {
                        evaluation,
                        feedback,
                        retype_input,
                        retype_mismatch: false,
                    };
                }
                KeyCode::Enter => {
                    let reading = self
                        .active_card
                        .as_ref()
                        .and_then(|c| c.entry.ipa.as_deref());
                    let check = evaluate_typing_with_reading(&retype_input, &evaluation.expected, reading);
                    if check.is_correct {
                        self.status_message = None;
                        self.advance_to_next_card();
                    } else {
                        self.study_phase = StudyPhase::FeedbackIncorrect {
                            evaluation,
                            feedback,
                            retype_input,
                            retype_mismatch: true,
                        };
                    }
                }
                _ => {}
            },
        }
    }

    fn handle_answering_key(&mut self, key: KeyEvent) {
        let Some(card) = self.active_card.as_mut() else {
            return;
        };

        match key.code {
            KeyCode::Esc => {
                let _ = self.speaker.stop();
                self.active_card = None;
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Tab => {
                card.hint_level = (card.hint_level + 1).min(2);
                card.empty_submit_notice = false;
            }
            KeyCode::F(2) => {
                card.show_example_meaning = !card.show_example_meaning;
            }
            KeyCode::F(1) => {
                self.grade_current_card(true);
            }
            KeyCode::Backspace => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    pop_last_word(&mut card.input);
                } else {
                    card.input.pop();
                }
                card.empty_submit_notice = false;
            }
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL) {
                    card.input.push(c);
                    card.empty_submit_notice = false;
                }
            }
            KeyCode::Enter => {
                if card.input.trim().is_empty() {
                    card.empty_submit_notice = true;
                } else {
                    self.grade_current_card(false);
                }
            }
            _ => {}
        }
    }

    fn grade_current_card(&mut self, gave_up: bool) {
        self.status_message = None;
        let Some(card) = self.active_card.clone() else {
            return;
        };
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            return;
        };

        let evaluation = if gave_up {
            TypingEvaluation {
                is_correct: false,
                edit_distance: card.entry.word.chars().count(),
                normalized_input: "(Bỏ qua)".to_string(),
                expected: card.entry.word.clone(),
            }
        } else {
            evaluate_typing_with_reading(
                &card.input,
                &card.entry.word,
                card.entry.ipa.as_deref(),
            )
        };

        let outcome = if evaluation.is_correct {
            if card.hint_level > 0 {
                AnswerOutcome::AssistedCorrect
            } else {
                AnswerOutcome::ExactCorrect
            }
        } else {
            AnswerOutcome::Incorrect
        };

        self.session_answered += 1;
        if evaluation.is_correct {
            self.session_correct += 1;
            self.session_streak += 1;
        } else {
            self.session_streak = 0;
        }
        self.last_word_id = Some(card.entry.id.clone());

        let now = Utc::now();
        let feedback = if self.cram_mode {
            ReviewFeedback {
                new_box_level: card.word_progress.box_level,
                next_turn_gap: None,
                next_interval_days: None,
                summary_vi: "Chế độ ôn tự do (không thay đổi lịch SRS dài hạn)".to_string(),
            }
        } else {
            let (updated_progress, fb) = apply_answer(
                &slot.progress,
                &card.entry.id,
                outcome,
                card.effective_base_turn,
                now,
            );
            slot.progress = updated_progress;
            slot.stats = compute_deck_stats(&slot.deck, &slot.progress, now);
            if let Err(err) = save_progress(&slot.deck, &slot.progress) {
                self.status_message = Some(format!("Cảnh báo lưu tiến trình: {err}"));
            }
            fb
        };

        let auto_pronounce = slot.progress.auto_pronounce;
        let voice = slot.progress.voice_preference;

        self.study_phase = if evaluation.is_correct {
            StudyPhase::FeedbackCorrect { feedback }
        } else {
            StudyPhase::FeedbackIncorrect {
                evaluation,
                feedback,
                retype_input: String::new(),
                retype_mismatch: false,
            }
        };

        if auto_pronounce {
            let spoken = speech_text_for_entry(&card.entry);
            if let Err(err) = self.speaker.speak(&spoken, voice) {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    fn handle_stats_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        if self.confirm_reset {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    if let Some(slot) = self.decks.get_mut(deck_idx) {
                        match reset_progress(&slot.deck) {
                            Ok(fresh) => {
                                slot.stats = compute_deck_stats(&slot.deck, &fresh, Utc::now());
                                slot.progress = fresh;
                                self.status_message =
                                    Some("Đã đặt lại tiến trình học của bộ từ.".to_string());
                            }
                            Err(err) => {
                                self.status_message = Some(format!("Lỗi đặt lại: {err}"));
                            }
                        }
                    }
                    self.confirm_reset = false;
                    self.stats_scroll = 0;
                }
                _ => {
                    self.confirm_reset = false;
                }
            }
            return;
        }

        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Backspace => {
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.stats_scroll = self.stats_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(slot) = self.decks.get(deck_idx) {
                    let count = rank_weak_words(&slot.deck, &slot.progress).len();
                    if self.stats_scroll + 1 < count {
                        self.stats_scroll += 1;
                    }
                }
            }
            KeyCode::Char('R') => {
                self.confirm_reset = true;
            }
            KeyCode::Enter => {
                self.start_session(deck_idx, false);
            }
            _ => {}
        }
    }

    fn handle_complete_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('c') | KeyCode::Char('C') => {
                if let Some(deck_idx) = self.active_deck_idx {
                    self.start_session(deck_idx, true);
                }
            }
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => {
                self.screen = Screen::DeckMenu;
            }
            _ => {}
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
                let label = if crate::quiz::contains_japanese(&card.entry.word) {
                    "Đọc"
                } else {
                    "IPA"
                };
                return Some(format!("{pattern}   {label}: {ipa}"));
            }
        }
        Some(pattern)
    }
}

fn speech_text_for_entry(entry: &VocabEntry) -> String {
    if contains_japanese(&entry.word) {
        if let Some(ipa) = entry.ipa.as_deref() {
            if let Some(kana) = extract_japanese_kana_reading(ipa) {
                return kana;
            }
        }
    }
    entry.word.clone()
}

fn pop_last_word(text: &mut String) {
    while text.ends_with(' ') {
        text.pop();
    }
    while let Some(ch) = text.chars().last() {
        if ch == ' ' {
            break;
        }
        text.pop();
    }
}
