use super::{App, FlashcardSession, Screen};
use crate::model::VocabEntry;
use crate::quiz::MeaningSibling;
use crate::srs::{
    apply_flashcard_studied, compute_deck_stats, has_due_repetition, select_flashcard_batch,
};
use crate::storage::save_progress;
use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent};
use std::collections::HashMap;

impl App {
    pub(super) fn start_flashcard_session(&mut self, deck_idx: usize) {
        self.reset_session_counters(deck_idx, false);
        self.start_flashcard_batch(deck_idx);
    }

    pub(super) fn start_flashcard_batch(&mut self, deck_idx: usize) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            self.screen = Screen::DeckMenu;
            return;
        };

        self.rng_counter = self.rng_counter.wrapping_add(1);
        let now = Utc::now();
        slot.stats = compute_deck_stats(&slot.deck, &slot.progress, now);
        let batch_size = slot.progress.flashcard_batch_size.max(1);
        let batch: Vec<VocabEntry> =
            select_flashcard_batch(&slot.deck, &slot.progress, batch_size, self.rng_counter)
                .into_iter()
                .cloned()
                .collect();

        if batch.is_empty() {
            self.flashcard = None;
            self.advance_to_next_card();
            return;
        }

        let total_unique = batch.len();
        let first_word = Self::speech_text_for_entry(&batch[0]);
        let auto_speak = slot.progress.auto_pronounce;
        let voice = slot.progress.voice_preference;
        let meaning_siblings: HashMap<String, Vec<MeaningSibling>> = batch
            .iter()
            .map(|entry| {
                (
                    entry.id.clone(),
                    slot.synonym_index.siblings_for(&slot.deck, entry),
                )
            })
            .collect();

        self.active_card = None;
        self.flashcard = Some(FlashcardSession {
            queue: batch,
            current_idx: 0,
            flipped: false,
            completed_in_batch: 0,
            total_unique,
            repeat_counts: HashMap::new(),
            meaning_siblings,
            study_notice: None,
        });
        self.screen = Screen::Flashcard;

        if auto_speak {
            if let Err(err) = self.speaker.speak(&first_word, voice) {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }

    pub(super) fn handle_flashcard_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'Q') => {
                let _ = self.speaker.stop();
                self.flashcard = None;
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Char('p' | 'P') | KeyCode::F(3) => self.speak_current_word(),
            KeyCode::Char('e' | 'E') | KeyCode::F(4) => self.speak_current_example(),
            KeyCode::Char('a' | 'A') | KeyCode::F(5) => self.toggle_auto_pronounce(deck_idx),
            KeyCode::Char('v' | 'V') | KeyCode::F(6) => self.toggle_voice_preference(deck_idx, true),
            KeyCode::Char(' ') => {
                if let Some(fc) = self.flashcard.as_mut() {
                    fc.flipped = !fc.flipped;
                    fc.study_notice = None;
                }
            }
            KeyCode::Enter => {
                let is_flipped = self.flashcard.as_ref().is_some_and(|fc| fc.flipped);
                if !is_flipped {
                    if let Some(fc) = self.flashcard.as_mut() {
                        fc.flipped = true;
                        fc.study_notice = None;
                    }
                } else {
                    self.grade_flashcard(2);
                }
            }
            KeyCode::Char('1') => self.repeat_current_flashcard(),
            KeyCode::Char('2') => self.flip_or_grade_flashcard(2),
            KeyCode::Char('3') => self.flip_or_grade_flashcard(3),
            KeyCode::Char('l' | 'L') => {
                let now = Utc::now();
                let has_due = self
                    .decks
                    .get(deck_idx)
                    .is_some_and(|slot| has_due_repetition(&slot.deck, &slot.progress, now));
                if has_due {
                    let _ = self.speaker.stop();
                    self.flashcard = None;
                    self.advance_to_next_card();
                } else if let Some(fc) = self.flashcard.as_mut() {
                    fc.study_notice = Some(
                        "Chưa có từ nào trong hàng đợi luyện gõ. Hãy học thẻ hiện tại rồi nhấn [2] hoặc [3].".to_string(),
                    );
                }
            }
            _ => {}
        }
    }

    fn flip_or_grade_flashcard(&mut self, confidence: u8) {
        let is_flipped = self.flashcard.as_ref().is_some_and(|fc| fc.flipped);
        if is_flipped {
            self.grade_flashcard(confidence);
        } else if let Some(fc) = self.flashcard.as_mut() {
            fc.flipped = true;
            fc.study_notice = Some("Đã lật thẻ — chọn lại [1/2/3] để đánh giá.".to_string());
        }
    }

    fn repeat_current_flashcard(&mut self) {
        let Some(fc) = self.flashcard.as_mut() else {
            return;
        };
        let Some(entry) = fc.current_entry().cloned() else {
            return;
        };
        let count = fc.repeat_counts.entry(entry.id.clone()).or_insert(0);
        *count += 1;
        fc.queue.push(entry);
        fc.current_idx += 1;
        fc.flipped = false;
        fc.study_notice = Some("Đã đẩy thẻ về cuối cụm để xem lại lần nữa.".to_string());
        self.pronounce_active_flashcard_if_auto();
    }

    fn grade_flashcard(&mut self, confidence: u8) {
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        let Some(fc) = self.flashcard.as_mut() else {
            return;
        };
        let Some(entry) = fc.current_entry().cloned() else {
            return;
        };

        let offset = if confidence >= 3 {
            (fc.completed_in_batch as u64) + 4
        } else {
            (fc.completed_in_batch as u64) + 1
        };

        if let Some(slot) = self.decks.get_mut(deck_idx) {
            slot.progress = apply_flashcard_studied(&slot.progress, &entry.id, confidence, offset);
            slot.stats = compute_deck_stats(&slot.deck, &slot.progress, Utc::now());
            if let Err(err) = save_progress(&slot.deck, &slot.progress) {
                self.status_message = Some(format!("Cảnh báo lưu tiến trình: {err}"));
            }
        }

        fc.completed_in_batch += 1;
        fc.current_idx += 1;
        fc.flipped = false;
        fc.study_notice = None;

        if fc.current_idx >= fc.queue.len() {
            let _ = self.speaker.stop();
            self.flashcard = None;
            let all_introduced = self
                .decks
                .get(deck_idx)
                .is_some_and(|slot| slot.stats.unseen == 0);
            self.status_message = Some(if all_introduced {
                "★ Đã xem hết toàn bộ từ trong file! Đang luyện gõ SRS (nhấn [Esc] → [c] để ôn theo cấp độ).".to_string()
            } else {
                "✓ Đã học xong cụm Flashcard! Bắt đầu luyện gõ theo Spaced Repetition.".to_string()
            });
            self.advance_to_next_card();
        } else {
            self.pronounce_active_flashcard_if_auto();
        }
    }
}
