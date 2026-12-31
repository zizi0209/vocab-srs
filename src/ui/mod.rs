//! Terminal user interface views rendered with Ratatui.

mod flashcard;
mod menu;
mod practice;
mod stats;
mod study;
mod theme;

use crate::app::{App, Screen};
use ratatui::Frame;

/// Renders the entire TUI frame based on the current screen.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    match app.screen {
        Screen::DeckMenu => menu::render_deck_menu(frame, app, area),
        Screen::Flashcard => flashcard::render_flashcard(frame, app, area),
        Screen::PracticeSetup => practice::render_practice_setup(frame, app, area),
        Screen::Study => study::render_study(frame, app, area),
        Screen::DeckStats => stats::render_deck_stats(frame, app, area),
        Screen::SessionComplete => stats::render_session_complete(frame, app, area),
    }
}
