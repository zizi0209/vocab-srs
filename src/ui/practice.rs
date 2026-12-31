use super::theme::{detail_line, key_span, ACCENT, DANGER, MUTED, SUCCESS, TEXT_MAIN, WARN};
use crate::app::App;
use crate::srs::{count_practice_scopes, practice_scope_count, PRACTICE_SCOPES};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub(super) fn render_practice_setup(frame: &mut Frame, app: &App, area: Rect) {
    let Some(deck_idx) = app.active_deck_idx else {
        return;
    };
    let Some(slot) = app.decks.get(deck_idx) else {
        return;
    };

    let counts = count_practice_scopes(&slot.deck, &slot.progress);
    let unlocked = counts.unseen == 0 && counts.all_in_deck > 0;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(11),
            Constraint::Length(4),
        ])
        .split(area);

    let unlock_badge = if unlocked {
        Span::styled(
            " ★ ĐÃ HỌC HẾT TỪ MỚI TRONG FILE ",
            Style::default()
                .bg(SUCCESS)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " ÔN TẬP TỰ CHỌN ",
            Style::default()
                .bg(ACCENT)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
    };

    let header_lines = vec![
        Line::from(vec![
            unlock_badge,
            Span::styled(
                format!("  {} ", slot.deck.name),
                Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    "— Đã học: {}/{} từ  |  Chưa xem Flashcard: {}",
                    counts.all_learned, counts.all_in_deck, counts.unseen
                ),
                Style::default().fg(MUTED),
            ),
        ]),
        Line::from(Span::styled(
            "Chọn phạm vi cấp độ muốn luyện gõ ngay (không cần chờ hết lịch SRS hay học xong toàn bộ bộ từ).",
            Style::default().fg(MUTED),
        )),
    ];
    let header = Paragraph::new(header_lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT)),
    );
    frame.render_widget(header, chunks[0]);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(chunks[1]);

    let items: Vec<ListItem> = PRACTICE_SCOPES
        .iter()
        .enumerate()
        .map(|(idx, &scope)| {
            let count = practice_scope_count(&counts, scope);
            let count_color = if count == 0 {
                MUTED
            } else if idx == 0 || idx == PRACTICE_SCOPES.len() - 1 {
                ACCENT
            } else {
                SUCCESS
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!("[{}] ", idx + 1), Style::default().fg(WARN)),
                Span::styled(
                    scope.label(),
                    Style::default().fg(if count == 0 { MUTED } else { TEXT_MAIN }),
                ),
                Span::styled(
                    format!("   ({count} từ)"),
                    Style::default()
                        .fg(count_color)
                        .add_modifier(Modifier::BOLD),
                ),
            ]))
        })
        .collect();

    let mut list_state = ListState::default();
    list_state.select(Some(app.practice_setup_idx));

    let list = List::new(items)
        .block(
            Block::default()
                .title(" Chọn cấp độ / phạm vi luyện gõ ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ACCENT)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(28, 45, 65))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(list, body[0], &mut list_state);

    let mode_label = if app.practice_update_srs {
        "TĂNG TỐC (Cập nhật cấp độ SRS)"
    } else {
        "ÔN TỰ DO (Không đổi lịch SRS)"
    };
    let mode_desc = if app.practice_update_srs {
        "Gõ đúng sẽ tăng cấp độ và gia hạn ngày ôn ngay; gõ sai sẽ hạ 1 cấp."
    } else {
        "Luyện gõ thoải mái để tăng độ phản xạ; sai chỉ lặp lại trong vòng này, không ảnh hưởng lịch SRS."
    };

    let selected_scope = PRACTICE_SCOPES[app.practice_setup_idx];
    let selected_count = practice_scope_count(&counts, selected_scope);

    let info_lines = vec![
        Line::from(""),
        detail_line("Mục đang chọn:", selected_scope.short_label(), ACCENT),
        detail_line("Số từ trong vòng:", format!("{selected_count} từ"), SUCCESS),
        Line::from(""),
        detail_line(
            "Chế độ tính điểm [m]:",
            mode_label,
            if app.practice_update_srs { WARN } else { SUCCESS },
        ),
        Line::from(Span::styled(mode_desc, Style::default().fg(MUTED))),
        Line::from(""),
        detail_line(
            "Thứ tự xuất hiện [o]:",
            slot.progress.new_word_order.label(),
            ACCENT,
        ),
        Line::from(""),
        Line::from(Span::styled(
            "Ghi chú: Từ gõ sai trong vòng sẽ được đưa lại sau 2 câu để bạn ôn kỹ trước khi kết thúc.",
            Style::default().fg(MUTED),
        )),
    ];
    let info = Paragraph::new(info_lines).wrap(Wrap { trim: true }).block(
        Block::default()
            .title(" Tùy chọn vòng ôn ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(MUTED)),
    );
    frame.render_widget(info, body[1]);

    let mut footer_lines = Vec::new();
    if let Some(msg) = &app.status_message {
        footer_lines.push(Line::from(Span::styled(
            format!("⚠ {msg}"),
            Style::default().fg(DANGER).add_modifier(Modifier::BOLD),
        )));
    }
    footer_lines.push(Line::from(vec![
        key_span("[↑/↓ / 1-9]"),
        Span::raw(" Chọn cấp độ   "),
        key_span("[Enter]"),
        Span::raw(" Bắt đầu luyện gõ   "),
        key_span("[m/Tab]"),
        Span::raw(" Đổi chế độ SRS   "),
        key_span("[o]"),
        Span::raw(" Đổi thứ tự   "),
        key_span("[Esc]"),
        Span::raw(" Quay lại"),
    ]));
    let footer = Paragraph::new(footer_lines).wrap(Wrap { trim: true }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(MUTED)),
    );
    frame.render_widget(footer, chunks[2]);
}
