use crate::error::AppError;
use crate::model::{Deck, DeckFileType, VocabEntry};
use calamine::{open_workbook_auto, Data, Reader};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Column index mapping resolved from a deck's header row.
#[derive(Debug, Clone)]
struct ColumnMap {
    word: usize,
    meaning: usize,
    pos: Option<usize>,
    ipa: Option<usize>,
    example: Option<usize>,
    example_meaning: Option<usize>,
    note: Option<usize>,
}

/// Discovers and loads all supported deck files from the candidate deck directories.
/// Returns loaded decks and any per-file errors so broken files are reported explicitly.
pub fn discover_decks(search_dirs: &[PathBuf]) -> Result<(Vec<Deck>, Vec<AppError>), AppError> {
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut candidate_files: Vec<PathBuf> = Vec::new();

    for dir in search_dirs {
        if !dir.exists() {
            continue;
        }
        let entries = fs::read_dir(dir).map_err(|source| AppError::DeckDirAccess {
            path: dir.clone(),
            source,
        })?;

        for entry_res in entries {
            let entry = entry_res.map_err(|source| AppError::DeckDirAccess {
                path: dir.clone(),
                source,
            })?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if file_name.starts_with("~$") || file_name.starts_with('.') {
                continue;
            }
            if detect_file_type(&path).is_err() {
                continue;
            }
            let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen_paths.insert(canonical) {
                candidate_files.push(path);
            }
        }
    }

    candidate_files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    let mut decks = Vec::new();
    let mut errors = Vec::new();
    for path in candidate_files {
        match load_deck(&path) {
            Ok(deck) => decks.push(deck),
            Err(err) => errors.push(err),
        }
    }

    Ok((decks, errors))
}

/// Resolves the default deck directories relative to the working directory, executable, and Cargo workspace root.
pub fn default_deck_dirs() -> Vec<PathBuf> {
    let cwd = std::env::current_dir().ok();
    let exe_path = std::env::current_exe().ok();
    resolve_deck_dirs(cwd.as_deref(), exe_path.as_deref())
}

/// Pure resolver for candidate deck directories given optional current working directory and executable path.
pub fn resolve_deck_dirs(cwd: Option<&Path>, exe_path: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_unique = |dir: PathBuf| {
        let key = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if seen.insert(key) {
            candidates.push(dir);
        }
    };

    if let Some(dir) = cwd {
        push_unique(dir.join("decks"));
    }
    if let Some(exe_dir) = exe_path.and_then(|p| p.parent()) {
        push_unique(exe_dir.join("decks"));
        // When launched directly from target/debug or target/release, fall back to the Cargo workspace root.
        for ancestor in exe_dir.ancestors().skip(1).take(3) {
            if ancestor.join("Cargo.toml").is_file() {
                let workspace_decks = ancestor.join("decks");
                if workspace_decks.is_dir() {
                    push_unique(workspace_decks);
                }
            }
        }
    }

    let (existing, missing): (Vec<PathBuf>, Vec<PathBuf>) =
        candidates.into_iter().partition(|dir| dir.is_dir());
    if existing.is_empty() {
        missing
    } else {
        existing
    }
}

/// Determines the supported deck file type from a path's extension.
pub fn detect_file_type(path: &Path) -> Result<DeckFileType, AppError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "xlsx" => Ok(DeckFileType::Xlsx),
        "xls" => Ok(DeckFileType::Xls),
        "ods" => Ok(DeckFileType::Ods),
        "csv" => Ok(DeckFileType::Csv),
        "tsv" => Ok(DeckFileType::Tsv),
        _ => Err(AppError::UnsupportedFormat {
            path: path.to_path_buf(),
            extension: ext,
        }),
    }
}

/// Loads a single Excel, ODS, CSV, or TSV file into a `Deck`.
pub fn load_deck(path: &Path) -> Result<Deck, AppError> {
    let file_type = detect_file_type(path)?;
    let rows = match file_type {
        DeckFileType::Xlsx | DeckFileType::Xls | DeckFileType::Ods => read_spreadsheet_rows(path)?,
        DeckFileType::Csv => read_delimited_rows(path, b',')?,
        DeckFileType::Tsv => read_delimited_rows(path, b'\t')?,
    };

    let entries = parse_rows_into_entries(path, &rows)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("deck")
        .to_string();

    Ok(Deck {
        name,
        file_path: path.to_path_buf(),
        file_type,
        entries,
    })
}

fn read_spreadsheet_rows(path: &Path) -> Result<Vec<Vec<String>>, AppError> {
    let mut workbook = open_workbook_auto(path).map_err(|err| AppError::DeckOpen {
        path: path.to_path_buf(),
        message: err.to_string(),
    })?;

    let sheet_names = workbook.sheet_names().to_vec();
    if sheet_names.is_empty() {
        return Err(AppError::EmptyDeck {
            path: path.to_path_buf(),
        });
    }

    for sheet_name in sheet_names {
        let range = workbook
            .worksheet_range(&sheet_name)
            .map_err(|err| AppError::DeckOpen {
                path: path.to_path_buf(),
                message: err.to_string(),
            })?;

        let rows: Vec<Vec<String>> = range
            .rows()
            .map(|row| row.iter().map(cell_to_string).collect())
            .filter(|row: &Vec<String>| row.iter().any(|cell| !cell.is_empty()))
            .collect();

        if !rows.is_empty() {
            return Ok(rows);
        }
    }

    Err(AppError::EmptyDeck {
        path: path.to_path_buf(),
    })
}

fn read_delimited_rows(path: &Path, delimiter: u8) -> Result<Vec<Vec<String>>, AppError> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_path(path)
        .map_err(|err| AppError::DeckOpen {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;

    let mut rows = Vec::new();
    for (idx, result) in reader.records().enumerate() {
        let record = result.map_err(|source| AppError::CsvParse {
            path: path.to_path_buf(),
            record_index: idx + 1,
            source,
        })?;
        let row: Vec<String> = record
            .iter()
            .map(|field| field.trim().to_string())
            .collect();
        if row.iter().any(|cell| !cell.is_empty()) {
            rows.push(row);
        }
    }

    if rows.is_empty() {
        return Err(AppError::EmptyDeck {
            path: path.to_path_buf(),
        });
    }

    Ok(rows)
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => dt.to_string(),
        Data::DateTimeIso(s) => s.trim().to_string(),
        Data::DurationIso(s) => s.trim().to_string(),
        Data::Error(e) => format!("{e:?}"),
    }
}

fn parse_rows_into_entries(path: &Path, rows: &[Vec<String>]) -> Result<Vec<VocabEntry>, AppError> {
    if rows.is_empty() {
        return Err(AppError::EmptyDeck {
            path: path.to_path_buf(),
        });
    }

    let first_row = &rows[0];
    let col_map = resolve_column_map(path, first_row)?;

    let mut entries = Vec::new();
    let mut id_counts: HashMap<String, usize> = HashMap::new();

    for row in rows.iter().skip(1) {
        let word = get_cell(row, col_map.word).unwrap_or_default();
        let meaning = get_cell(row, col_map.meaning).unwrap_or_default();
        if word.is_empty() || meaning.is_empty() {
            continue;
        }

        let base_id = normalize_word_id(&word);
        let count = id_counts.entry(base_id.clone()).or_insert(0);
        *count += 1;
        let id = if *count == 1 {
            base_id
        } else {
            format!("{base_id}#{}", *count)
        };

        entries.push(VocabEntry {
            id,
            word,
            pos: col_map.pos.and_then(|i| get_cell(row, i)),
            ipa: col_map.ipa.and_then(|i| get_cell(row, i)),
            meaning,
            example: col_map.example.and_then(|i| get_cell(row, i)),
            example_meaning: col_map.example_meaning.and_then(|i| get_cell(row, i)),
            note: col_map.note.and_then(|i| get_cell(row, i)),
        });
    }

    if entries.is_empty() {
        return Err(AppError::NoValidEntries {
            path: path.to_path_buf(),
        });
    }

    Ok(entries)
}

fn resolve_column_map(path: &Path, headers: &[String]) -> Result<ColumnMap, AppError> {
    let normalized: Vec<String> = headers
        .iter()
        .map(|h| h.trim().trim_start_matches('\u{feff}').to_lowercase())
        .collect();

    let word = find_header(
        &normalized,
        &[
            "word",
            "vocab",
            "vocabulary",
            "english",
            "term",
            "từ",
            "từ vựng",
            "tu vung",
            "en",
        ],
    );
    let meaning = find_header(
        &normalized,
        &[
            "meaning",
            "definition",
            "vietnamese",
            "vn",
            "vi",
            "nghĩa",
            "nghia",
            "dịch",
            "dich",
            "mean",
        ],
    );

    let (word_idx, meaning_idx) = match (word, meaning) {
        (Some(w), Some(m)) => (w, m),
        (None, _) => {
            return Err(AppError::MissingColumns {
                path: path.to_path_buf(),
                reason: "Missing required 'word' column".to_string(),
                found_headers: headers.to_vec(),
            });
        }
        (_, None) => {
            return Err(AppError::MissingColumns {
                path: path.to_path_buf(),
                reason: "Missing required 'meaning' column".to_string(),
                found_headers: headers.to_vec(),
            });
        }
    };

    let pos = find_header(
        &normalized,
        &[
            "pos",
            "type",
            "word_type",
            "word type",
            "part_of_speech",
            "part of speech",
            "từ loại",
            "tu loai",
            "loại từ",
            "loai tu",
        ],
    );
    let ipa = find_header(
        &normalized,
        &[
            "ipa",
            "phonetic",
            "phonetics",
            "pronunciation",
            "phiên âm",
            "phien am",
            "furigana",
            "reading",
            "kana",
            "cách đọc",
            "cach doc",
        ],
    );
    let example = find_header(
        &normalized,
        &[
            "example",
            "examples",
            "sentence",
            "example_sentence",
            "example sentence",
            "context",
            "ví dụ",
            "vi du",
            "câu ví dụ",
            "cau vi du",
        ],
    );
    let example_meaning = find_header(
        &normalized,
        &[
            "example_meaning",
            "example meaning",
            "example_vn",
            "example vn",
            "sentence_meaning",
            "translation",
            "dịch ví dụ",
            "dich vi du",
            "nghĩa ví dụ",
            "nghia vi du",
        ],
    );
    let note = find_header(
        &normalized,
        &[
            "note",
            "notes",
            "tip",
            "tips",
            "collocation",
            "collocations",
            "topic",
            "ghi chú",
            "ghi chu",
        ],
    );

    Ok(ColumnMap {
        word: word_idx,
        meaning: meaning_idx,
        pos,
        ipa,
        example,
        example_meaning,
        note,
    })
}

fn find_header(headers: &[String], aliases: &[&str]) -> Option<usize> {
    headers
        .iter()
        .position(|h| aliases.iter().any(|alias| h == alias))
}

fn get_cell(row: &[String], index: usize) -> Option<String> {
    row.get(index)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn normalize_word_id(word: &str) -> String {
    word.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
