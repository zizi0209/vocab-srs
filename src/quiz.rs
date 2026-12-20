/// Result of comparing a user's typed answer against the expected vocabulary word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingEvaluation {
    pub is_correct: bool,
    pub edit_distance: usize,
    pub normalized_input: String,
    pub expected: String,
}

/// Returns true if the text contains Hiragana, Katakana, or CJK Kanji characters.
pub fn contains_japanese(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x3040..=0x309F | 0x30A0..=0x30FF | 0x4E00..=0x9FFF
        )
    })
}

/// Removes inline `[furigana]` bracket annotations from Japanese example sentences.
pub fn strip_furigana_brackets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_bracket = false;
    for ch in text.chars() {
        if ch == '[' {
            in_bracket = true;
        } else if ch == ']' {
            in_bracket = false;
        } else if !in_bracket {
            out.push(ch);
        }
    }
    out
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

/// Extracts the Japanese kana reading from a reading/furigana field (e.g. `"あした (ashita)"` -> `"あした"`).
pub fn extract_japanese_kana_reading(reading_info: &str) -> Option<String> {
    let (kana, _) = parse_reading_and_romaji(reading_info);
    if !kana.is_empty() && contains_japanese(&kana) {
        Some(kana)
    } else {
        None
    }
}

fn parse_reading_and_romaji(info: &str) -> (String, String) {
    let trimmed = info.trim();
    if let Some(open_idx) = trimmed.find('(') {
        let kana = trimmed[..open_idx].trim().to_string();
        let rest = &trimmed[open_idx + 1..];
        let romaji = rest.trim_end_matches(')').trim().to_string();
        (kana, romaji)
    } else if contains_japanese(trimmed) {
        (trimmed.to_string(), String::new())
    } else {
        (String::new(), trimmed.to_string())
    }
}

fn katakana_to_hiragana(text: &str) -> String {
    text.chars()
        .map(|ch| {
            let code = ch as u32;
            if (0x30A1..=0x30F6).contains(&code) {
                char::from_u32(code - 0x60).unwrap_or(ch)
            } else {
                ch
            }
        })
        .collect()
}

fn kana_to_romaji(kana: &str) -> String {
    let hira: Vec<char> = katakana_to_hiragana(kana).chars().collect();
    let mut out = String::new();
    let mut i = 0usize;

    while i < hira.len() {
        let ch = hira[i];
        if ch == 'っ' {
            if i + 1 < hira.len() {
                let next_pair: String = hira[i + 1..(i + 3).min(hira.len())].iter().collect();
                let next_single = hira[i + 1].to_string();
                let next_rom = lookup_kana(&next_pair).or_else(|| lookup_kana(&next_single));
                if let Some(rom) = next_rom {
                    if let Some(first) = rom.chars().next() {
                        out.push(if first == 'c' { 't' } else { first });
                    }
                }
            }
            i += 1;
            continue;
        }
        if ch == 'ー' {
            if let Some(last) = out.chars().last() {
                if matches!(last, 'a' | 'i' | 'u' | 'e' | 'o') {
                    out.push(last);
                }
            }
            i += 1;
            continue;
        }
        if i + 1 < hira.len() {
            let pair: String = hira[i..i + 2].iter().collect();
            if let Some(rom) = lookup_kana(&pair) {
                out.push_str(rom);
                i += 2;
                continue;
            }
        }
        let single = ch.to_string();
        if let Some(rom) = lookup_kana(&single) {
            out.push_str(rom);
        } else if !matches!(ch, ' ' | '・' | '　') {
            out.push(ch);
        }
        i += 1;
    }
    out
}

fn lookup_kana(s: &str) -> Option<&'static str> {
    match s {
        "きゃ" => Some("kya"), "きゅ" => Some("kyu"), "きょ" => Some("kyo"),
        "しゃ" => Some("sha"), "しゅ" => Some("shu"), "しょ" => Some("sho"),
        "ちゃ" => Some("cha"), "ちゅ" => Some("chu"), "ちょ" => Some("cho"),
        "にゃ" => Some("nya"), "にゅ" => Some("nyu"), "にょ" => Some("nyo"),
        "ひゃ" => Some("hya"), "ひゅ" => Some("hyu"), "ひょ" => Some("hyo"),
        "みゃ" => Some("mya"), "みゅ" => Some("myu"), "みょ" => Some("myo"),
        "りゃ" => Some("rya"), "りゅ" => Some("ryu"), "りょ" => Some("ryo"),
        "ぎゃ" => Some("gya"), "ぎゅ" => Some("gyu"), "ぎょ" => Some("gyo"),
        "じゃ" => Some("ja"),  "じゅ" => Some("ju"),  "じょ" => Some("jo"),
        "びゃ" => Some("bya"), "びゅ" => Some("byu"), "びょ" => Some("byo"),
        "ぴゃ" => Some("pya"), "ぴゅ" => Some("pyu"), "ぴょ" => Some("pyo"),
        "ふぁ" => Some("fa"),  "ふぃ" => Some("fi"),  "ふぇ" => Some("fe"), "ふぉ" => Some("fo"),
        "てぃ" => Some("ti"),  "でぃ" => Some("di"),  "ちぇ" => Some("che"), "しぇ" => Some("she"), "じぇ" => Some("je"),
        "あ" => Some("a"), "い" => Some("i"), "う" => Some("u"), "え" => Some("e"), "お" => Some("o"),
        "か" => Some("ka"), "き" => Some("ki"), "く" => Some("ku"), "け" => Some("ke"), "こ" => Some("ko"),
        "さ" => Some("sa"), "し" => Some("shi"), "す" => Some("su"), "せ" => Some("se"), "そ" => Some("so"),
        "た" => Some("ta"), "ち" => Some("chi"), "つ" => Some("tsu"), "て" => Some("te"), "と" => Some("to"),
        "な" => Some("na"), "に" => Some("ni"), "ぬ" => Some("nu"), "ね" => Some("ne"), "の" => Some("no"),
        "は" => Some("ha"), "ひ" => Some("hi"), "ふ" => Some("fu"), "へ" => Some("he"), "ほ" => Some("ho"),
        "ま" => Some("ma"), "み" => Some("mi"), "む" => Some("mu"), "め" => Some("me"), "も" => Some("mo"),
        "や" => Some("ya"), "ゆ" => Some("yu"), "よ" => Some("yo"),
        "ら" => Some("ra"), "り" => Some("ri"), "る" => Some("ru"), "れ" => Some("re"), "ろ" => Some("ro"),
        "わ" => Some("wa"), "を" => Some("o"), "ん" => Some("n"),
        "が" => Some("ga"), "ぎ" => Some("gi"), "ぐ" => Some("gu"), "げ" => Some("ge"), "ご" => Some("go"),
        "ざ" => Some("za"), "じ" => Some("ji"), "ず" => Some("zu"), "ぜ" => Some("ze"), "ぞ" => Some("zo"),
        "だ" => Some("da"), "ぢ" => Some("ji"), "づ" => Some("zu"), "で" => Some("de"), "ど" => Some("do"),
        "ば" => Some("ba"), "び" => Some("bi"), "ぶ" => Some("bu"), "べ" => Some("be"), "ぼ" => Some("bo"),
        "ぱ" => Some("pa"), "ぴ" => Some("pi"), "ぷ" => Some("pu"), "ぺ" => Some("pe"), "ぽ" => Some("po"),
        "ぁ" => Some("a"), "ぃ" => Some("i"), "ぅ" => Some("u"), "ぇ" => Some("e"), "ぉ" => Some("o"),
        _ => None,
    }
}

/// Builds a progressive masked hint string for the target word.
/// Level 1 reveals first character + length; Level 2 reveals first and last characters.
pub fn build_hint(word: &str, hint_level: u8) -> String {
    if hint_level == 0 {
        return String::new();
    }

    let trimmed = word.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    let total_letters = chars.iter().filter(|c| !c.is_whitespace()).count();

    let masked: String = chars
        .iter()
        .enumerate()
        .map(|(idx, &ch)| {
            if ch.is_whitespace() {
                "  ".to_string()
            } else if ch == '-' || ch == '\'' {
                format!("{ch} ")
            } else if idx == 0 {
                format!("{ch} ")
            } else if hint_level >= 2 && idx == chars.len().saturating_sub(1) && chars.len() > 2 {
                format!("{ch} ")
            } else {
                "_ ".to_string()
            }
        })
        .collect();

    format!("{} ({total_letters} ký tự)", masked.trim_end())
}

/// Masks occurrences of the target word (and simple inflections) inside an example sentence.
pub fn mask_word_in_sentence(sentence: &str, target_word: &str) -> String {
    let primary = target_word
        .split('/')
        .next()
        .unwrap_or(target_word)
        .trim();

    if primary.is_empty() {
        return sentence.to_string();
    }

    if contains_japanese(primary) {
        let plain = strip_furigana_brackets(sentence);
        if plain.contains(primary) {
            return plain.replace(primary, "________");
        }
        if let Some(stem) = japanese_kanji_stem(primary) {
            if plain.contains(&stem) {
                return plain.replace(&stem, "________");
            }
        }
        return plain;
    }

    // Handle multi-word phrases directly (case-insensitive substring replacement).
    if primary.contains(' ') {
        return replace_case_insensitive_phrase(sentence, primary, "________");
    }

    let target_lower = primary.to_lowercase();
    let stem = compute_stem(&target_lower);
    let tokens = tokenize_preserving_punctuation(sentence);

    tokens
        .into_iter()
        .map(|(token, is_word)| {
            if !is_word {
                return token;
            }
            let lower = token.to_lowercase();
            if is_inflection_match(&lower, &target_lower, &stem) {
                "________".to_string()
            } else {
                token
            }
        })
        .collect()
}

/// Splits a sentence into alternating `(slice, is_highlighted)` pieces for UI highlighting.
pub fn split_sentence_for_highlight(sentence: &str, target_word: &str) -> Vec<(String, bool)> {
    let primary = target_word
        .split('/')
        .next()
        .unwrap_or(target_word)
        .trim();

    if primary.is_empty() {
        return vec![(sentence.to_string(), false)];
    }

    if contains_japanese(primary) {
        if let Some(pos) = sentence.find(primary) {
            let end = pos + primary.len();
            let mut parts = Vec::new();
            if pos > 0 {
                parts.push((sentence[..pos].to_string(), false));
            }
            parts.push((sentence[pos..end].to_string(), true));
            if end < sentence.len() {
                parts.push((sentence[end..].to_string(), false));
            }
            return parts;
        }
        return vec![(sentence.to_string(), false)];
    }

    if primary.contains(' ') {
        let lower_sent = sentence.to_lowercase();
        let lower_target = primary.to_lowercase();
        if let Some(pos) = lower_sent.find(&lower_target) {
            let end = pos + lower_target.len();
            let mut parts = Vec::new();
            if pos > 0 {
                parts.push((sentence[..pos].to_string(), false));
            }
            parts.push((sentence[pos..end].to_string(), true));
            if end < sentence.len() {
                parts.push((sentence[end..].to_string(), false));
            }
            return parts;
        }
        return vec![(sentence.to_string(), false)];
    }

    let target_lower = primary.to_lowercase();
    let stem = compute_stem(&target_lower);

    tokenize_preserving_punctuation(sentence)
        .into_iter()
        .map(|(tok, is_word)| {
            let matched = is_word && is_inflection_match(&tok.to_lowercase(), &target_lower, &stem);
            (tok, matched)
        })
        .collect()
}

fn japanese_kanji_stem(word: &str) -> Option<String> {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() < 2 {
        return None;
    }
    let last = *chars.last()?;
    let is_inflecting_ending = matches!(
        last,
        'る' | 'う' | 'つ' | 'く' | 'ぐ' | 'す' | 'む' | 'ぬ' | 'ぶ' | 'い'
    );
    if !is_inflecting_ending {
        return None;
    }
    let stem: String = chars[..chars.len() - 1].iter().collect();
    let has_kanji = stem.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
    if has_kanji && stem.chars().count() >= 1 {
        Some(stem)
    } else {
        None
    }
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
    // Check common English inflections (-s, -es, -ed, -d, -ing, -ies, -ied, -ly).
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
    if let Some(idx) = lower_haystack.find(&lower_needle) {
        let mut out = String::with_capacity(haystack.len());
        out.push_str(&haystack[..idx]);
        out.push_str(replacement);
        out.push_str(&haystack[idx + lower_needle.len()..]);
        out
    } else {
        haystack.to_string()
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
