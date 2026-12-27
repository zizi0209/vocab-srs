use super::japanese::{contains_japanese, japanese_kanji_stem, strip_furigana_brackets};
use super::{extract_target_variants, primary_target_variant};

/// Builds a progressive masked hint string for the target word.
/// Level 1 reveals first character + length; Level 2 reveals first and last characters.
pub fn build_hint(word: &str, hint_level: u8) -> String {
    if hint_level == 0 {
        return String::new();
    }
    let primary = primary_target_variant(word);
    format_masked_hint(primary, 0, hint_level >= 2)
}

/// Builds a minimal prefix-disambiguation hint distinguishing `target_word` from `collided_word`
/// while leaving at least one character masked for multi-character words.
pub fn build_disambiguation_hint(target_word: &str, collided_word: &str) -> String {
    let target_primary = primary_target_variant(target_word);
    let collided_primary = primary_target_variant(collided_word);
    let target_chars: Vec<char> = target_primary.chars().collect();
    if target_chars.is_empty() {
        return String::new();
    }

    let collided_chars: Vec<char> = collided_primary.chars().collect();
    let common_len = target_chars
        .iter()
        .zip(collided_chars.iter())
        .take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
        .count();

    let max_reveal = if target_chars.len() >= 2 {
        target_chars.len() - 2
    } else {
        0
    };
    let reveal_until = common_len.min(max_reveal);
    format_masked_hint(target_primary, reveal_until, false)
}

/// Formats a non-spoiler word shape cue (word count and letter count) for disambiguation.
pub fn format_word_shape_cue(word: &str) -> String {
    let variants = extract_target_variants(word);
    if variants.len() <= 1 {
        let single = variants.first().copied().unwrap_or_else(|| word.trim());
        let word_count = single.split_whitespace().count();
        let char_count = single.chars().filter(|c| !c.is_whitespace()).count();
        if word_count > 1 {
            format!("{word_count} từ · {char_count} ký tự")
        } else {
            format!("{char_count} ký tự")
        }
    } else {
        let mut counts: Vec<String> = Vec::new();
        for variant in variants {
            let char_count = variant
                .chars()
                .filter(|c| !c.is_whitespace())
                .count()
                .to_string();
            if !counts.contains(&char_count) {
                counts.push(char_count);
            }
        }
        format!("{} ký tự", counts.join(" / "))
    }
}

/// Masks occurrences of the target word (all slash variants and simple inflections) inside an example sentence.
pub fn mask_word_in_sentence(sentence: &str, target_word: &str) -> String {
    let mut variants = extract_target_variants(target_word);
    if variants.is_empty() {
        return sentence.to_string();
    }
    variants.sort_by_key(|v| std::cmp::Reverse(v.len()));

    if variants.iter().any(|v| contains_japanese(v)) {
        let mut plain = strip_furigana_brackets(sentence);
        for variant in &variants {
            if plain.contains(variant) {
                plain = plain.replace(variant, "________");
            } else if let Some(stem) = japanese_kanji_stem(variant) {
                if plain.contains(&stem) {
                    plain = plain.replace(&stem, "________");
                }
            }
        }
        return plain;
    }

    let mut working = sentence.to_string();
    let mut single_words: Vec<(String, String)> = Vec::new();
    for variant in variants {
        if variant.contains(' ') {
            working = replace_case_insensitive_phrase(&working, variant, "________");
        } else {
            let lower = variant.to_lowercase();
            let stem = compute_stem(&lower);
            single_words.push((lower, stem));
        }
    }

    if single_words.is_empty() {
        return working;
    }

    tokenize_preserving_punctuation(&working)
        .into_iter()
        .map(|(token, is_word)| {
            if !is_word {
                return token;
            }
            let lower = token.to_lowercase();
            if single_words
                .iter()
                .any(|(target_lower, stem)| is_inflection_match(&lower, target_lower, stem))
            {
                "________".to_string()
            } else {
                token
            }
        })
        .collect()
}

/// Splits a sentence into alternating `(slice, is_highlighted)` pieces for UI highlighting.
pub fn split_sentence_for_highlight(sentence: &str, target_word: &str) -> Vec<(String, bool)> {
    let mut variants = extract_target_variants(target_word);
    if variants.is_empty() {
        return vec![(sentence.to_string(), false)];
    }
    variants.sort_by_key(|v| std::cmp::Reverse(v.len()));

    if variants.iter().any(|v| contains_japanese(v)) {
        for variant in &variants {
            if let Some(pos) = sentence.find(variant) {
                return slice_highlighted_span(sentence, pos, pos + variant.len());
            }
        }
        return vec![(sentence.to_string(), false)];
    }

    for variant in variants.iter().filter(|v| v.contains(' ')) {
        let lower_sent = sentence.to_lowercase();
        let lower_target = variant.to_lowercase();
        if lower_sent.len() == sentence.len() {
            if let Some(pos) = lower_sent.find(&lower_target) {
                return slice_highlighted_span(sentence, pos, pos + lower_target.len());
            }
        }
    }

    let single_words: Vec<(String, String)> = variants
        .into_iter()
        .filter(|v| !v.contains(' '))
        .map(|v| {
            let lower = v.to_lowercase();
            let stem = compute_stem(&lower);
            (lower, stem)
        })
        .collect();

    if single_words.is_empty() {
        return vec![(sentence.to_string(), false)];
    }

    tokenize_preserving_punctuation(sentence)
        .into_iter()
        .map(|(tok, is_word)| {
            let tok_lower = tok.to_lowercase();
            let matched = is_word
                && single_words
                    .iter()
                    .any(|(target_lower, stem)| is_inflection_match(&tok_lower, target_lower, stem));
            (tok, matched)
        })
        .collect()
}

fn format_masked_hint(word: &str, reveal_until_idx: usize, reveal_last: bool) -> String {
    let chars: Vec<char> = word.trim().chars().collect();
    let total_letters = chars.iter().filter(|c| !c.is_whitespace()).count();

    let masked: String = chars
        .iter()
        .enumerate()
        .map(|(idx, &ch)| {
            if ch.is_whitespace() {
                "  ".to_string()
            } else if ch == '-'
                || ch == '\''
                || idx <= reveal_until_idx
                || (reveal_last && idx == chars.len().saturating_sub(1) && chars.len() > 2)
            {
                format!("{ch} ")
            } else {
                "_ ".to_string()
            }
        })
        .collect();

    format!("{} ({total_letters} ký tự)", masked.trim_end())
}

fn slice_highlighted_span(sentence: &str, start: usize, end: usize) -> Vec<(String, bool)> {
    let mut parts = Vec::new();
    if start > 0 {
        parts.push((sentence[..start].to_string(), false));
    }
    parts.push((sentence[start..end].to_string(), true));
    if end < sentence.len() {
        parts.push((sentence[end..].to_string(), false));
    }
    parts
}

fn tokenize_preserving_punctuation(text: &str) -> Vec<(String, bool)> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut current_is_word: Option<bool> = None;

    for ch in text.chars() {
        let is_word_char = ch.is_alphanumeric() || ch == '-' || ch == '\'';
        match current_is_word {
            Some(flag) if flag == is_word_char => current.push(ch),
            Some(flag) => {
                result.push((std::mem::take(&mut current), flag));
                current.push(ch);
                current_is_word = Some(is_word_char);
            }
            None => {
                current.push(ch);
                current_is_word = Some(is_word_char);
            }
        }
    }

    if let Some(flag) = current_is_word {
        result.push((current, flag));
    }
    result
}

fn compute_stem(word_lower: &str) -> String {
    let chars: Vec<char> = word_lower.chars().collect();
    if chars.len() <= 3 {
        return word_lower.to_string();
    }
    if word_lower.ends_with('e') || word_lower.ends_with('y') {
        chars[..chars.len() - 1].iter().collect()
    } else {
        word_lower.to_string()
    }
}

fn is_inflection_match(token_lower: &str, target_lower: &str, stem: &str) -> bool {
    if token_lower == target_lower {
        return true;
    }
    let suffixes = ["s", "es", "ed", "d", "ing", "ies", "ied", "ly", "er", "est"];
    for suffix in suffixes {
        if token_lower == format!("{target_lower}{suffix}") {
            return true;
        }
        if stem.len() >= 3 && token_lower == format!("{stem}{suffix}") {
            return true;
        }
    }
    false
}

fn replace_case_insensitive_phrase(haystack: &str, needle: &str, replacement: &str) -> String {
    let lower_haystack = haystack.to_lowercase();
    let lower_needle = needle.to_lowercase();
    if lower_haystack.len() == haystack.len() {
        if let Some(idx) = lower_haystack.find(&lower_needle) {
            let mut out = String::with_capacity(haystack.len());
            out.push_str(&haystack[..idx]);
            out.push_str(replacement);
            out.push_str(&haystack[idx + lower_needle.len()..]);
            return out;
        }
    }
    haystack.to_string()
}
