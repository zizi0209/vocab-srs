use super::evaluation::evaluate_typing_with_reading;
use super::extract_target_variants;
use crate::model::{Deck, VocabEntry};
use std::collections::{HashMap, HashSet};

/// Another entry in the same deck whose meaning overlaps with the active prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeaningSibling {
    pub word_id: String,
    pub word: String,
    pub pos: Option<String>,
    pub ipa: Option<String>,
    pub meaning: String,
    pub pos_compatible: bool,
}

/// Precomputed inverted index from normalized meaning glosses to entry indices in a deck.
#[derive(Debug, Clone, Default)]
pub struct SynonymIndex {
    by_gloss: HashMap<String, Vec<usize>>,
}

impl SynonymIndex {
    /// Builds a meaning-gloss index once per loaded deck for O(k) sibling lookup.
    pub fn from_deck(deck: &Deck) -> Self {
        let mut by_gloss: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, entry) in deck.entries.iter().enumerate() {
            for gloss in extract_meaning_glosses(&entry.meaning) {
                by_gloss.entry(gloss).or_default().push(idx);
            }
        }
        Self { by_gloss }
    }

    /// Returns all entries in `deck` sharing at least one gloss with `target`, excluding self and already-accepted variants.
    pub fn siblings_for(&self, deck: &Deck, target: &VocabEntry) -> Vec<MeaningSibling> {
        let target_glosses = extract_meaning_glosses(&target.meaning);
        if target_glosses.is_empty() {
            return Vec::new();
        }

        let mut seen_indices: HashSet<usize> = HashSet::new();
        let mut candidates: Vec<usize> = Vec::new();
        for gloss in &target_glosses {
            if let Some(indices) = self.by_gloss.get(gloss) {
                for &idx in indices {
                    if seen_indices.insert(idx) {
                        candidates.push(idx);
                    }
                }
            }
        }
        candidates.sort_unstable();

        candidates
            .into_iter()
            .filter_map(|idx| deck.entries.get(idx))
            .filter(|entry| entry.id != target.id && !is_already_accepted(entry, target))
            .map(|entry| MeaningSibling {
                word_id: entry.id.clone(),
                word: entry.word.clone(),
                pos: entry.pos.clone(),
                ipa: entry.ipa.clone(),
                meaning: entry.meaning.clone(),
                pos_compatible: are_pos_compatible(target.pos.as_deref(), entry.pos.as_deref()),
            })
            .collect()
    }
}

/// Extracts concise, normalized gloss clauses from a Vietnamese or mixed meaning string.
pub fn extract_meaning_glosses(meaning: &str) -> Vec<String> {
    let after_arrow = match meaning.split_once('→') {
        Some((_, rhs)) => rhs,
        None => meaning,
    };
    let lower = after_arrow.trim().to_lowercase();
    let without_angle = strip_delimited_spans(&lower, '‹', '›');
    let without_parens = strip_delimited_spans(&without_angle, '(', ')');

    let core = [" — ", " - "]
        .iter()
        .filter_map(|sep| without_parens.split_once(sep).map(|(lhs, _)| lhs))
        .next()
        .unwrap_or(&without_parens)
        .trim();

    if core.is_empty() {
        return Vec::new();
    }

    let chunks: Vec<String> = core
        .split([';', ','])
        .map(normalize_whitespace)
        .filter(|s| !s.is_empty())
        .collect();

    let mut glosses = Vec::new();
    if chunks.len() <= 4
        && chunks
            .iter()
            .all(|chunk| chunk.split_whitespace().count() <= 5)
    {
        for chunk in chunks {
            if chunk.chars().count() >= 2 && !glosses.contains(&chunk) {
                glosses.push(chunk);
            }
        }
    } else {
        let whole = normalize_whitespace(core);
        if whole.chars().count() >= 2 {
            glosses.push(whole);
        }
    }
    glosses
}

/// Returns true if two optional POS tags can refer to the same part of speech (or either is missing).
pub fn are_pos_compatible(pos_a: Option<&str>, pos_b: Option<&str>) -> bool {
    let norm_a = pos_a.and_then(normalize_pos_class);
    let norm_b = pos_b.and_then(normalize_pos_class);
    match (norm_a, norm_b) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

/// Convenience wrapper computing same-meaning siblings without a prebuilt `SynonymIndex`.
pub fn find_meaning_siblings(deck: &Deck, target: &VocabEntry) -> Vec<MeaningSibling> {
    SynonymIndex::from_deck(deck).siblings_for(deck, target)
}

/// Matches typed input against any same-meaning sibling, preferring POS-compatible matches.
pub fn find_matching_sibling<'a>(
    input: &str,
    siblings: &'a [MeaningSibling],
) -> Option<&'a MeaningSibling> {
    let mut fallback: Option<&MeaningSibling> = None;
    for sibling in siblings {
        let matched =
            evaluate_typing_with_reading(input, &sibling.word, sibling.ipa.as_deref()).is_correct;
        if matched {
            if sibling.pos_compatible {
                return Some(sibling);
            }
            if fallback.is_none() {
                fallback = Some(sibling);
            }
        }
    }
    fallback
}

/// Returns true if any POS-compatible sibling shares the same character length as a target variant.
pub fn has_same_length_compatible_sibling(target_word: &str, siblings: &[MeaningSibling]) -> bool {
    let target_lengths: Vec<usize> = extract_target_variants(target_word)
        .into_iter()
        .map(non_whitespace_char_count)
        .collect();

    siblings.iter().filter(|s| s.pos_compatible).any(|sib| {
        extract_target_variants(&sib.word)
            .into_iter()
            .any(|v| target_lengths.contains(&non_whitespace_char_count(v)))
    })
}

fn is_already_accepted(candidate: &VocabEntry, target: &VocabEntry) -> bool {
    let entry_variants = extract_target_variants(&candidate.word);
    !entry_variants.is_empty()
        && entry_variants.iter().all(|variant| {
            evaluate_typing_with_reading(variant, &target.word, target.ipa.as_deref()).is_correct
        })
}

fn non_whitespace_char_count(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn normalize_pos_class(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let token: String = trimmed
        .chars()
        .take_while(|c| !matches!(c, '.' | '/' | '(' | ' ' | ','))
        .collect();
    (!token.is_empty()).then_some(token)
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_delimited_spans(text: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for ch in text.chars() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth = depth.saturating_sub(1);
        } else if depth == 0 {
            out.push(ch);
        }
    }
    out
}
