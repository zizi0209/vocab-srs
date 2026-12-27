//! Active recall evaluation, Cloze masking, Japanese reading support, and synonym disambiguation.

mod cloze;
mod evaluation;
mod japanese;
mod synonyms;

pub use cloze::{
    build_disambiguation_hint, build_hint, format_word_shape_cue, mask_word_in_sentence,
    split_sentence_for_highlight,
};
pub use evaluation::{
    evaluate_typing, evaluate_typing_with_reading, levenshtein, normalize_answer, TypingEvaluation,
};
pub use japanese::{contains_japanese, extract_japanese_kana_reading, strip_furigana_brackets};
pub use synonyms::{
    are_pos_compatible, extract_meaning_glosses, find_matching_sibling, find_meaning_siblings,
    has_same_length_compatible_sibling, MeaningSibling, SynonymIndex,
};

/// Extracts accepted slash-separated variants when spaced as `" / "`, keeping tokens like `"HTTP/2"` intact.
pub fn extract_target_variants(target_word: &str) -> Vec<&str> {
    if target_word.contains(" / ") {
        target_word
            .split(" / ")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect()
    } else {
        let trimmed = target_word.trim();
        if trimmed.is_empty() {
            Vec::new()
        } else {
            vec![trimmed]
        }
    }
}

pub(crate) fn primary_target_variant(target_word: &str) -> &str {
    extract_target_variants(target_word)
        .into_iter()
        .next()
        .unwrap_or_else(|| target_word.trim())
}
