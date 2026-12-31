use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Supported file types for vocabulary decks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckFileType {
    Xlsx,
    Xls,
    Ods,
    Csv,
    Tsv,
}

impl DeckFileType {
    /// Returns a short uppercase display label for UI badges.
    pub fn label(self) -> &'static str {
        match self {
            DeckFileType::Xlsx => "XLSX",
            DeckFileType::Xls => "XLS",
            DeckFileType::Ods => "ODS",
            DeckFileType::Csv => "CSV",
            DeckFileType::Tsv => "TSV",
        }
    }
}

/// A single vocabulary entry parsed from a deck file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VocabEntry {
    /// Stable identifier derived from the normalized word (with suffix on duplicates).
    pub id: String,
    /// Target English word or phrase to type.
    pub word: String,
    /// Part of speech (e.g. "n.", "v.", "adj.").
    pub pos: Option<String>,
    /// Phonetic transcription (e.g. "/ˈæləkeɪt/").
    pub ipa: Option<String>,
    /// Vietnamese meaning or concise definition.
    pub meaning: String,
    /// Example English sentence demonstrating usage in context.
    pub example: Option<String>,
    /// Vietnamese translation of the example sentence.
    pub example_meaning: Option<String>,
    /// Optional usage note, collocation, or TOEIC tip.
    pub note: Option<String>,
}

/// Metadata and entries for a loaded vocabulary deck.
#[derive(Debug, Clone)]
pub struct Deck {
    pub name: String,
    pub file_path: PathBuf,
    pub file_type: DeckFileType,
    pub entries: Vec<VocabEntry>,
}

/// Ordering strategy for introducing unseen words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NewWordOrder {
    Sequential,
    Shuffled,
}

impl NewWordOrder {
    /// Returns the complementary ordering mode.
    pub fn toggle(self) -> Self {
        match self {
            NewWordOrder::Sequential => NewWordOrder::Shuffled,
            NewWordOrder::Shuffled => NewWordOrder::Sequential,
        }
    }

    /// Returns a readable label for the UI.
    pub fn label(self) -> &'static str {
        match self {
            NewWordOrder::Sequential => "Theo thứ tự file",
            NewWordOrder::Shuffled => "Ngẫu nhiên (Shuffle)",
        }
    }
}

/// Preferred English TTS voice gender.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VoicePreference {
    #[default]
    Female,
    Male,
}

impl VoicePreference {
    /// Returns the complementary voice gender.
    pub fn toggle(self) -> Self {
        match self {
            VoicePreference::Female => VoicePreference::Male,
            VoicePreference::Male => VoicePreference::Female,
        }
    }

    /// Returns a readable label for the UI.
    pub fn label(self) -> &'static str {
        match self {
            VoicePreference::Female => "Nữ (EN-US)",
            VoicePreference::Male => "Nam (EN-US)",
        }
    }

    /// Returns the Windows SAPI voice gender filter key.
    pub fn sapi_gender(self) -> &'static str {
        match self {
            VoicePreference::Female => "female",
            VoicePreference::Male => "male",
        }
    }
}

/// Spaced repetition state for a single vocabulary word.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordProgress {
    pub word_id: String,
    /// Mastery ladder: 0 = unseen or lapsed, 1 = initial recall, 2..6 = graduated intervals.
    pub box_level: u8,
    /// Total number of incorrect attempts across all sessions.
    pub lapse_count: u32,
    /// Consecutive misses in the current learning cycle (shortens intra-session spacing).
    pub session_misses: u32,
    /// Total correct attempts across all sessions.
    pub correct_count: u32,
    /// SM-2 ease factor (minimum 1.3, initial 2.5).
    pub ease_factor: f64,
    /// Long-term review interval in days once graduated from the session.
    pub interval_days: u32,
    /// Long-term due timestamp for cross-day spaced repetition.
    pub next_review_at: Option<DateTime<Utc>>,
    /// Timestamp of the most recent review.
    pub last_reviewed_at: Option<DateTime<Utc>>,
    /// Intra-session turn target when the word should reappear (`n` or `x` questions later).
    pub due_at_turn: Option<u64>,
    /// True once the word has passed its intra-session verification check.
    pub session_verified: bool,
    /// True when the word was downgraded by 1 level and is awaiting intra-session re-verification.
    #[serde(default)]
    pub recovery_pending: bool,
    /// True once the word has been introduced via Smart Flashcard or previously reviewed.
    #[serde(default)]
    pub flashcard_seen: bool,
    /// Self-assessed familiarity during Flashcard introduction (0 = unseen, 1 = hard, 2 = medium, 3 = easy).
    #[serde(default)]
    pub flashcard_confidence: u8,
}

impl WordProgress {
    /// Creates an initial unseen progress record for a word ID.
    pub fn new(word_id: String) -> Self {
        Self {
            word_id,
            box_level: 0,
            lapse_count: 0,
            session_misses: 0,
            correct_count: 0,
            ease_factor: 2.5,
            interval_days: 0,
            next_review_at: None,
            last_reviewed_at: None,
            due_at_turn: None,
            session_verified: false,
            recovery_pending: false,
            flashcard_seen: false,
            flashcard_confidence: 0,
        }
    }

    /// Returns true if the word has already been introduced via Flashcard or reviewed previously.
    pub fn is_introduced(&self) -> bool {
        self.flashcard_seen || self.last_reviewed_at.is_some() || self.due_at_turn.is_some()
    }
}

fn default_auto_pronounce() -> bool {
    true
}

fn default_flashcard_batch_size() -> usize {
    5
}

/// Persistent progress state for a single deck, stored as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckProgress {
    pub deck_name: String,
    pub total_turns: u64,
    pub daily_reviewed: u32,
    pub last_study_date: Option<NaiveDate>,
    pub new_word_order: NewWordOrder,
    #[serde(default = "default_auto_pronounce")]
    pub auto_pronounce: bool,
    #[serde(default)]
    pub voice_preference: VoicePreference,
    #[serde(default = "default_flashcard_batch_size")]
    pub flashcard_batch_size: usize,
    pub records: HashMap<String, WordProgress>,
}

impl DeckProgress {
    /// Creates an empty progress state for a deck.
    pub fn new(deck_name: String) -> Self {
        Self {
            deck_name,
            total_turns: 0,
            daily_reviewed: 0,
            last_study_date: None,
            new_word_order: NewWordOrder::Sequential,
            auto_pronounce: true,
            voice_preference: VoicePreference::Female,
            flashcard_batch_size: 5,
            records: HashMap::new(),
        }
    }
}

/// Summary statistics computed from a deck and its saved progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeckStats {
    pub total_words: usize,
    pub unseen: usize,
    pub learning: usize,
    pub mastered: usize,
    pub due_now: usize,
    pub daily_reviewed: u32,
}
