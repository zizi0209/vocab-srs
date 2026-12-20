use std::path::PathBuf;
use thiserror::Error;

/// Domain-specific error types for loading decks, persisting progress, and running the TUI.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("Failed to access decks directory '{path}': {source}")]
    DeckDirAccess {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Failed to open deck file '{path}': {message}")]
    DeckOpen { path: PathBuf, message: String },

    #[error("Deck file '{path}' has unsupported format '{extension}'. Supported: .xlsx, .xls, .ods, .csv, .tsv")]
    UnsupportedFormat { path: PathBuf, extension: String },

    #[error("Deck file '{path}' is empty or contains no worksheets")]
    EmptyDeck { path: PathBuf },

    #[error("Invalid column layout in '{path}': {reason}. Found headers: {found_headers:?}. Expected at least a word column (e.g. 'word', 'vocab', 'từ vựng') and a meaning column (e.g. 'meaning', 'nghĩa').")]
    MissingColumns {
        path: PathBuf,
        reason: String,
        found_headers: Vec<String>,
    },

    #[error("No valid vocabulary rows found in '{path}'")]
    NoValidEntries { path: PathBuf },

    #[error("Failed to parse CSV in '{path}' at record {record_index}: {source}")]
    CsvParse {
        path: PathBuf,
        record_index: usize,
        source: csv::Error,
    },

    #[error("Failed to read progress file '{path}': {source}")]
    ProgressRead {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Failed to parse progress JSON in '{path}': {source}")]
    ProgressDeserialize {
        path: PathBuf,
        source: serde_json::Error,
    },

    #[error("Failed to serialize progress for '{deck_name}': {source}")]
    ProgressSerialize {
        deck_name: String,
        source: serde_json::Error,
    },

    #[error("Failed to write progress file '{path}': {source}")]
    ProgressWrite {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Terminal UI error: {0}")]
    Terminal(#[from] std::io::Error),

    #[error("Audio pronunciation error: {0}")]
    Audio(String),
}
