use super::theme::{key_span, session_accuracy, ACCENT, DANGER, MUTED, SUCCESS, TEXT_MAIN, WARN};
use crate::app::App;
use crate::srs::rank_weak_words;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, Wrap};
use ratatui::Frame;

pub(super) fn render_deck_stats(frame: &mut Frame, app: &App, area: Rect) {
    let Some(deck_idx) = app.active_deck_idx else {
        return;
    };
    let Some(slot) = app.decks.get(deck_idx) else {
        return;
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(3),
        ])
        .split(area);

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" Thống kê từ hay sai — {} ", slot.deck.name),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "(Tổng: {} | Đã thuộc: {} | Đang học: {} | Chưa học: {})",
                slot.stats.total_words,
                slot.stats.mastered,
                slot.stats.learning,
                slot.stats.unseen
            ),
            Style::default().fg(MUTED),
        ),
    ]))
    .block(Block::default().borders(Borders::ALL));
    frame.render_widget(header, chunks[0]);

    let weak_words = rank_weak_words(&slot.deck, &slot.progress);
    if weak_words.is_empty() {
        let empty = Paragraph::new("Chưa có dữ liệu từ sai hoặc đang học trong bộ từ này.")
            .alignment(Alignment::Center)
            .block(Block::default().borders(Borders::ALL).title(" Danh sách "));
        frame.render_widget(empty, chunks[1]);
    } else {
        let rows: Vec<Row> = weak_words
            .iter()
            .skip(app.stats_scroll)
            .take(chunks[1].height.saturating_sub(3) as usize)
            .map(|(entry, wp)| {
                Row::new(vec![
                    Cell::from(entry.word.clone())
                        .style(Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD)),
                    Cell::from(entry.meaning.clone()),
                    Cell::from(format!("{} lần", wp.lapse_count)).style(Style::default().fg(
                        if wp.lapse_count > 0 {
                            DANGER
                        } else {
                            MUTED
                        },
                    )),
                    Cell::from(format!("Cấp {}/6", wp.box_level)).style(Style::default().fg(WARN)),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Percentage(24),
                Constraint::Percentage(46),
                Constraint::Percentage(15),
                Constraint::Percentage(15),
            ],
        )
        .header(
            Row::new(vec!["Từ vựng", "Nghĩa", "Số lần sai", "Mức nhớ"])
                .style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
        )
        .block(
            Block::default()
                .title(format!(" Từ cần chú ý ({}) ", weak_words.len()))
                .borders(Borders::ALL),
        );
        frame.render_widget(table, chunks[1]);
    }

    let footer_line = if app.confirm_reset {
        Line::from(Span::styled(
            "XÁC NHẬN: Xóa toàn bộ tiến trình của bộ từ này? Nhấn [y] để đồng ý, phím khác để hủy.",
            Style::default().fg(DANGER).add_modifier(Modifier::BOLD),
        ))
    } else {
        Line::from(vec![
            key_span("[↑/↓]"),
            Span::raw(" Cuộn   "),
            key_span("[Enter]"),
            Span::raw(" Vào học ngay   "),
            key_span("[c]"),
            Span::raw(" Ôn theo cấp độ   "),
            key_span("[Shift+R]"),
            Span::raw(" Đặt lại tiến trình   "),
            key_span("[Esc]"),
            Span::raw(" Quay lại"),
        ])
    };

    let footer = Paragraph::new(footer_line).block(Block::default().borders(Borders::ALL));
    frame.render_widget(footer, chunks[2]);
}

pub(super) fn render_session_complete(frame: &mut Frame, app: &App, area: Rect) {
    let deck_name = app
        .active_deck_idx
        .and_then(|i| app.decks.get(i))
        .map(|s| s.deck.name.as_str())
        .unwrap_or("Deck");

    let accuracy = session_accuracy(app.session_correct, app.session_answered);
    let title_text = if app.practice_session.is_some() {
        "★ HOÀN THÀNH VÒNG ÔN TẬP TỰ CHỌN! ★"
    } else {
        "★ HOÀN THÀNH TẤT CẢ TỪ CẦN ÔN HÔM NAY! ★"
    };
    let subtitle_text = if let Some(ps) = &app.practice_session {
        format!(
            "Bạn đã hoàn thành vòng luyện gõ \"{}\" ({} từ).",
            ps.scope.short_label(),
            ps.total_words
        )
    } else {
        "Tất cả các từ đến hạn đã vượt qua Flashcard & kiểm tra Repetition dài hạn.".to_string()
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            title_text,
            Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(format!("Bộ từ: {deck_name}")),
        Line::from(format!(
            "Phiên vừa rồi: {} câu trả lời | Độ chính xác: {}%",
            app.session_answered, accuracy
        )),
        Line::from(""),
        Line::from(subtitle_text),
        Line::from(""),
        Line::from(vec![
            key_span("[c]"),
            Span::raw(" Chọn cấp độ ôn tiếp   "),
            key_span("[Enter / Esc]"),
            Span::raw(" Về danh sách bộ từ"),
        ]),
    ];

    let widget = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .title(" Tổng kết ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(SUCCESS)),
        );
    frame.render_widget(widget, area);
}
