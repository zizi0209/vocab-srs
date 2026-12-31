use super::{App, Screen};
use crate::srs::{compute_deck_stats, rank_weak_words};
use crate::storage::reset_progress;
use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    pub(super) fn handle_stats_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        if self.confirm_reset {
            match key.code {
                KeyCode::Char('y' | 'Y') => {
                    if let Some(slot) = self.decks.get_mut(deck_idx) {
                        match reset_progress(&slot.deck) {
                            Ok(fresh) => {
                                slot.stats = compute_deck_stats(&slot.deck, &fresh, Utc::now());
                                slot.progress = fresh;
                                self.status_message =
                                    Some("Đã đặt lại tiến trình học của bộ từ.".to_string());
                            }
                            Err(err) => {
                                self.status_message = Some(format!("Lỗi đặt lại: {err}"));
                            }
                        }
                    }
                    self.confirm_reset = false;
                    self.stats_scroll = 0;
                }
                _ => {
                    self.confirm_reset = false;
                }
            }
            return;
        }

        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Backspace => {
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.stats_scroll = self.stats_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(slot) = self.decks.get(deck_idx) {
                    let count = rank_weak_words(&slot.deck, &slot.progress).len();
                    if self.stats_scroll + 1 < count {
                        self.stats_scroll += 1;
                    }
                }
            }
            KeyCode::Char('R') => {
                self.confirm_reset = true;
            }
            KeyCode::Char('c' | 'C') => {
                self.open_practice_setup(deck_idx);
            }
            KeyCode::Enter => {
                self.start_session(deck_idx, false);
            }
            _ => {}
        }
    }

    pub(super) fn handle_complete_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('c' | 'C') => {
                if let Some(deck_idx) = self.active_deck_idx {
                    self.open_practice_setup(deck_idx);
                }
            }
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => {
                self.screen = Screen::DeckMenu;
            }
            _ => {}
        }
    }
}
