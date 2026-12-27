use super::japanese::{
    contains_japanese, kana_to_romaji, katakana_to_hiragana, parse_reading_and_romaji,
};

/// Result of comparing a user's typed answer against the expected vocabulary word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingEvaluation {
    pub is_correct: bool,
    pub edit_distance: usize,
    pub normalized_input: String,
    pub expected: String,
}

/// Normalizes whitespace and case for fair typing comparison.
pub fn normalize_answer(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Evaluates a user's typed answer against the target word (supporting `/` variants).
pub fn evaluate_typing(input: &str, target_word: &str) -> TypingEvaluation {
    evaluate_typing_with_reading(input, target_word, None)
}

/// Evaluates a user's typed answer against the target word and optional Japanese reading/romaji.
pub fn evaluate_typing_with_reading(
    input: &str,
    target_word: &str,
    reading_info: Option<&str>,
) -> TypingEvaluation {
    let norm_input = normalize_answer(input);
    let mut variants: Vec<String> = target_word
        .split('/')
        .map(normalize_answer)
        .filter(|v| !v.is_empty())
        .collect();

    if contains_japanese(target_word) {
        if let Some(info) = reading_info {
            let (kana, romaji) = parse_reading_and_romaji(info);
            if !kana.is_empty() {
                variants.push(normalize_answer(&kana));
                variants.push(katakana_to_hiragana(&kana));
                let auto_romaji = kana_to_romaji(&kana);
                if !auto_romaji.is_empty() {
                    variants.push(auto_romaji);
                }
            }
            if !romaji.is_empty() {
                variants.push(normalize_answer(&romaji));
            }
        }
    }

    let is_correct = !norm_input.is_empty()
        && (variants.iter().any(|v| v == &norm_input)
            || (contains_japanese(target_word)
                && variants.iter().any(|v| {
                    !v.is_empty() && katakana_to_hiragana(v) == katakana_to_hiragana(&norm_input)
                })));

    let best_distance = variants
        .iter()
        .map(|v| levenshtein(&norm_input, v))
        .min()
        .unwrap_or_else(|| levenshtein(&norm_input, &normalize_answer(target_word)));

    TypingEvaluation {
        is_correct,
        edit_distance: best_distance,
        normalized_input: norm_input,
        expected: target_word.trim().to_string(),
    }
}

/// Computes Levenshtein edit distance on Unicode scalar values.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let n = a_chars.len();
    let m = b_chars.len();

    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }

    let mut prev: Vec<usize> = (0..=m).collect();
    let mut curr = vec![0usize; m + 1];

    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[m]
}
