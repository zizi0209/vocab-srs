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

/// Extracts the Japanese kana reading from a reading/furigana field (e.g. `"あした (ashita)"` -> `"あした"`).
pub fn extract_japanese_kana_reading(reading_info: &str) -> Option<String> {
    let (kana, _) = parse_reading_and_romaji(reading_info);
    if !kana.is_empty() && contains_japanese(&kana) {
        Some(kana)
    } else {
        None
    }
}

pub(crate) fn parse_reading_and_romaji(info: &str) -> (String, String) {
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

pub(crate) fn katakana_to_hiragana(text: &str) -> String {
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

pub(crate) fn kana_to_romaji(kana: &str) -> String {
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

pub(crate) fn japanese_kanji_stem(word: &str) -> Option<String> {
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

#[rustfmt::skip]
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
