use super::{App, PracticeSession, Screen};
use crate::model::NewWordOrder;
use crate::srs::{
    collect_practice_entries, compute_deck_stats, PracticeScope, PRACTICE_SCOPES,
};
use crate::storage::save_progress;
use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::SeedableRng;

impl App {
    /// Opens the level-targeted practice setup screen for the specified deck.
    pub fn open_practice_setup(&mut self, deck_idx: usize) {
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            return;
        };
        slot.stats = compute_deck_stats(&slot.deck, &slot.progress, Utc::now());
        self.active_deck_idx = Some(deck_idx);
        self.status_message = None;
        let has_learned = slot
            .progress
            .records
            .values()
            .any(|wp| wp.is_introduced());
        self.practice_setup_idx = if has_learned {
            0
        } else {
            PRACTICE_SCOPES.len() - 1
        };
        self.screen = Screen::PracticeSetup;
    }

    pub(super) fn handle_practice_setup_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'Q') | KeyCode::Backspace => {
                self.status_message = None;
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.status_message = None;
                self.practice_setup_idx = self.practice_setup_idx.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.status_message = None;
                self.practice_setup_idx =
                    (self.practice_setup_idx + 1).min(PRACTICE_SCOPES.len() - 1);
            }
            KeyCode::Char('m' | 'M') | KeyCode::Tab => {
                self.status_message = None;
                self.practice_update_srs = !self.practice_update_srs;
            }
            KeyCode::Char('o' | 'O') => {
                if let Some(slot) = self.decks.get_mut(deck_idx) {
                    slot.progress.new_word_order = slot.progress.new_word_order.toggle();
                    let label = slot.progress.new_word_order.label();
                    match save_progress(&slot.deck, &slot.progress) {
                        Ok(()) => {
                            self.status_message = Some(format!("Đã đổi thứ tự ôn: {label}"));
                        }
                        Err(err) => {
                            self.status_message =
                                Some(format!("Không thể lưu cấu hình: {err}"));
                        }
                    }
                }
            }
            KeyCode::Char(c @ '1'..='9') => {
                self.status_message = None;
                let idx = (c as usize) - ('1' as usize);
                if idx < PRACTICE_SCOPES.len() {
                    self.practice_setup_idx = idx;
                }
            }
            KeyCode::Enter => {
                let scope = PRACTICE_SCOPES[self.practice_setup_idx];
                let update_srs = self.practice_update_srs;
                self.start_practice_session(deck_idx, scope, update_srs);
            }
            _ => {}
        }
    }

    /// Starts a voluntary practice round for the chosen scope and SRS update preference.
    pub(super) fn start_practice_session(
        &mut self,
        deck_idx: usize,
        scope: PracticeScope,
        update_srs: bool,
    ) {
        let Some(slot) = self.decks.get(deck_idx) else {
            self.screen = Screen::DeckMenu;
            return;
        };

        let mut queue: Vec<String> = collect_practice_entries(&slot.deck, &slot.progress, scope)
            .into_iter()
            .map(|e| e.id.clone())
            .collect();

        if queue.is_empty() {
            self.status_message = Some(format!(
                "Chưa có từ nào thuộc mục \"{}\". Hãy chọn cấp độ khác.",
                scope.short_label()
            ));
            return;
        }

        self.rng_counter = self.rng_counter.wrapping_add(1);
        if slot.progress.new_word_order == NewWordOrder::Shuffled {
            let mut rng = StdRng::seed_from_u64(self.rng_counter);
            queue.shuffle(&mut rng);
        }

        let total_words = queue.len();
        self.reset_session_counters(deck_idx, true);
        self.status_message = None;
        self.practice_session = Some(PracticeSession {
            scope,
            update_srs,
            queue,
            total_words,
            completed_words: 0,
        });
        self.advance_to_next_card();
    }
}
