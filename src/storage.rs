use crate::error::AppError;
use crate::model::{Deck, DeckProgress};
use std::fs;
use std::path::{Path, PathBuf};

/// Computes the progress JSON file path alongside the deck's directory (`../progress/<deck>.progress.json`).
pub fn progress_file_path(deck: &Deck) -> PathBuf {
    let base_dir = deck
        .file_path
        .parent()
        .and_then(|p| p.parent())
        .or_else(|| deck.file_path.parent())
        .unwrap_or_else(|| Path::new("."));

    let slug = sanitize_file_stem(&deck.name);
    base_dir
        .join("progress")
        .join(format!("{slug}.progress.json"))
}

/// Loads saved deck progress from disk, or returns a fresh `DeckProgress` if none exists yet.
pub fn load_progress(deck: &Deck) -> Result<DeckProgress, AppError> {
    let path = progress_file_path(deck);
    if !path.exists() {
        return Ok(DeckProgress::new(deck.name.clone()));
    }

    let content = fs::read_to_string(&path).map_err(|source| AppError::ProgressRead {
        path: path.clone(),
        source,
    })?;

    serde_json::from_str::<DeckProgress>(&content).map_err(|source| AppError::ProgressDeserialize {
        path,
        source,
    })
}

/// Atomically persists deck progress to disk using a temporary file and rename.
pub fn save_progress(deck: &Deck, progress: &DeckProgress) -> Result<(), AppError> {
    let path = progress_file_path(deck);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| AppError::ProgressWrite {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let json = serde_json::to_string_pretty(progress).map_err(|source| AppError::ProgressSerialize {
        deck_name: deck.name.clone(),
        source,
    })?;

    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json).map_err(|source| AppError::ProgressWrite {
        path: tmp_path.clone(),
        source,
    })?;

    fs::rename(&tmp_path, &path).map_err(|source| AppError::ProgressWrite {
        path,
        source,
    })?;

    Ok(())
}

/// Deletes saved progress for a deck when the user explicitly confirms a reset.
pub fn reset_progress(deck: &Deck) -> Result<DeckProgress, AppError> {
    let path = progress_file_path(deck);
    if path.exists() {
        fs::remove_file(&path).map_err(|source| AppError::ProgressWrite {
            path,
            source,
        })?;
    }
    Ok(DeckProgress::new(deck.name.clone()))
}

fn sanitize_file_stem(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "deck".to_string()
    } else {
        sanitized
    }
}
