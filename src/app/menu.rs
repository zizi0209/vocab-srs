use super::{App, Screen};
use crate::storage::save_progress;
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    pub(super) fn handle_menu_key(&mut self, key: KeyEvent) {
        self.status_message = None;
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                let _ = self.speaker.stop();
                self.should_quit = true;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.decks.is_empty() {
                    self.selected_deck_idx = self.selected_deck_idx.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.decks.is_empty() {
                    self.selected_deck_idx =
                        (self.selected_deck_idx + 1).min(self.decks.len() - 1);
                }
            }
            KeyCode::Char('r') => match self.reload_decks() {
                Ok(()) => {
                    self.status_message =
                        Some(format!("Đã tải lại {} bộ từ vựng.", self.decks.len()));
                }
                Err(err) => {
                    self.status_message = Some(format!("Lỗi tải lại: {err}"));
                }
            },
            KeyCode::Char('o') => self.toggle_selected_order(),
            KeyCode::Char('a') => self.toggle_auto_pronounce(self.selected_deck_idx),
            KeyCode::Char('v') => self.toggle_voice_preference(self.selected_deck_idx, false),
            KeyCode::Char('f') if !self.decks.is_empty() => {
                self.start_flashcard_session(self.selected_deck_idx);
            }
            KeyCode::Char('c' | 'C') if !self.decks.is_empty() => {
                self.open_practice_setup(self.selected_deck_idx);
            }
            KeyCode::Char('s') if !self.decks.is_empty() => {
                self.active_deck_idx = Some(self.selected_deck_idx);
                self.stats_scroll = 0;
                self.confirm_reset = false;
                self.screen = Screen::DeckStats;
            }
            KeyCode::Enter if !self.decks.is_empty() => {
                self.start_session(self.selected_deck_idx, false);
            }
            _ => {}
        }
    }

    fn toggle_selected_order(&mut self) {
        let Some(slot) = self.decks.get_mut(self.selected_deck_idx) else {
            return;
        };
        slot.progress.new_word_order = slot.progress.new_word_order.toggle();
        let label = slot.progress.new_word_order.label();
        match save_progress(&slot.deck, &slot.progress) {
            Ok(()) => {
                self.status_message = Some(format!("Đã đổi thứ tự từ mới: {label}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Không thể lưu cấu hình: {err}"));
            }
        }
    }
}
