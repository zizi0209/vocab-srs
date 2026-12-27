use super::{App, Screen, StudyPhase};
use crate::model::VocabEntry;
use crate::quiz::{contains_japanese, extract_japanese_kana_reading};
use crate::storage::save_progress;

impl App {
    pub(super) fn toggle_auto_pronounce(&mut self, deck_idx: usize) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            return;
        };
        slot.progress.auto_pronounce = !slot.progress.auto_pronounce;
        let state_label = if slot.progress.auto_pronounce {
            "BẬT"
        } else {
            "TẮT"
        };
        match save_progress(&slot.deck, &slot.progress) {
            Ok(()) => {
                self.status_message = Some(format!("Tự động phát âm: {state_label}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Không thể lưu cấu hình âm thanh: {err}"));
            }
        }
    }

    pub(super) fn toggle_voice_preference(&mut self, deck_idx: usize, speak_sample: bool) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            return;
        };
        slot.progress.voice_preference = slot.progress.voice_preference.toggle();
        let voice = slot.progress.voice_preference;
        let label = voice.label();
        match save_progress(&slot.deck, &slot.progress) {
            Ok(()) => {
                self.status_message = Some(format!("Đã chuyển giọng đọc: {label}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Không thể lưu giọng đọc: {err}"));
            }
        }
        if speak_sample {
            self.speak_current_word();
        }
    }

    pub(super) fn speak_text_for_active_deck(&mut self, text: &str) {
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(slot) = self.decks.get(deck_idx) else {
            return;
        };
        let voice = slot.progress.voice_preference;
        match self.speaker.speak(text, voice) {
            Ok(()) => {
                let notice = if self.screen == Screen::Study
                    && matches!(self.study_phase, StudyPhase::Answering)
                {
                    "🔊 Đang phát âm gợi ý...".to_string()
                } else {
                    format!("🔊 Đang đọc: {text}")
                };
                if self.screen == Screen::Flashcard {
                    if let Some(fc) = self.flashcard.as_mut() {
                        fc.study_notice = Some(notice);
                    }
                } else {
                    self.status_message = Some(notice);
                }
            }
            Err(err) => {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    pub(super) fn speak_current_word(&mut self) {
        let text = match self.screen {
            Screen::Flashcard => self
                .flashcard
                .as_ref()
                .and_then(|fc| fc.current_entry())
                .map(Self::speech_text_for_entry),
            Screen::Study => self
                .active_card
                .as_ref()
                .map(|c| Self::speech_text_for_entry(&c.entry)),
            _ => None,
        };
        if let Some(word) = text {
            self.speak_text_for_active_deck(&word);
        }
    }

    pub(super) fn speak_current_example(&mut self) {
        let example = match self.screen {
            Screen::Flashcard => self
                .flashcard
                .as_ref()
                .and_then(|fc| fc.current_entry())
                .and_then(|e| e.example.clone()),
            Screen::Study => {
                let revealed = !matches!(self.study_phase, StudyPhase::Answering);
                if revealed {
                    self.active_card
                        .as_ref()
                        .and_then(|c| c.entry.example.clone())
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(sentence) = example {
            self.speak_text_for_active_deck(&sentence);
        }
    }

    pub(super) fn pronounce_active_flashcard_if_auto(&mut self) {
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(slot) = self.decks.get(deck_idx) else {
            return;
        };
        if !slot.progress.auto_pronounce {
            return;
        }
        let voice = slot.progress.voice_preference;
        if let Some(word) = self
            .flashcard
            .as_ref()
            .and_then(|fc| fc.current_entry())
            .map(Self::speech_text_for_entry)
        {
            if let Err(err) = self.speaker.speak(&word, voice) {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    pub(super) fn speech_text_for_entry(entry: &VocabEntry) -> String {
        if contains_japanese(&entry.word) {
            if let Some(ipa) = entry.ipa.as_deref() {
                if let Some(kana) = extract_japanese_kana_reading(ipa) {
                    return kana;
                }
            }
        }
        entry.word.clone()
    }
}
