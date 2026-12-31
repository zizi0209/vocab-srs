use super::theme::{detail_line, key_span, percent_of, ACCENT, DANGER, MUTED, SUCCESS, TEXT_MAIN, WARN};
use crate::app::App;
use crate::storage::progress_file_path;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub(super) fn render_deck_menu(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(10),
            Constraint::Length(if app.load_errors.is_empty() { 4 } else { 7 }),
        ])
        .split(area);

    let header_lines = vec![
        Line::from(vec![
            Span::styled(
                " VOCAB SRS ",
                Style::default()
                    .bg(ACCENT)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  Smart Flashcard + Active Recall Typing + Pronunciation Audio + SRS",
                Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Thư mục nạp file Excel/CSV: ", Style::default().fg(MUTED)),
            Span::styled(
                app.deck_dirs
                    .first()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "./decks".to_string()),
                Style::default().fg(WARN),
            ),
        ]),
    ];
    let header = Paragraph::new(header_lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT)),
    );
    frame.render_widget(header, chunks[0]);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[1]);

    render_deck_list(frame, app, body[0]);
    render_deck_detail(frame, app, body[1]);

    let mut footer_lines = Vec::new();
    if let Some(msg) = &app.status_message {
        footer_lines.push(Line::from(Span::styled(
            format!("Thông báo: {msg}"),
            Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
        )));
    } else {
        footer_lines.push(Line::from(vec![
            key_span("[↑/↓]"),
            Span::raw(" Chọn bộ từ   "),
            key_span("[Enter]"),
            Span::raw(" Học (Flashcard → Luyện gõ)   "),
            key_span("[f]"),
            Span::raw(" Học Flashcard mới   "),
            key_span("[c]"),
            Span::raw(" Ôn theo cấp độ   "),
            key_span("[s]"),
            Span::raw(" Từ hay sai"),
        ]));
        footer_lines.push(Line::from(vec![
            key_span("[o]"),
            Span::raw(" Đổi thứ tự   "),
            key_span("[a]"),
            Span::raw(" Tự động phát âm   "),
            key_span("[v]"),
            Span::raw(" Đổi giọng đọc   "),
            key_span("[r]"),
            Span::raw(" Nạp lại   "),
            key_span("[q]"),
            Span::raw(" Thoát"),
        ]));
    }

    for err in app.load_errors.iter().take(2) {
        footer_lines.push(Line::from(Span::styled(
            format!("⚠ Lỗi nạp file: {err}"),
            Style::default().fg(DANGER),
        )));
    }

    let footer = Paragraph::new(footer_lines)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        );
    frame.render_widget(footer, chunks[2]);
}

fn render_deck_list(frame: &mut Frame, app: &App, area: Rect) {
    if app.decks.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "Chưa tìm thấy file từ vựng nào!",
                Style::default().fg(WARN).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from("Hãy chép file .xlsx / .xls / .csv vào thư mục decks/"),
            Line::from("Cột bắt buộc: word (từ vựng), meaning (nghĩa)"),
            Line::from("Cột tùy chọn: pos, ipa, example, example_meaning, note"),
            Line::from(""),
            Line::from("Sau đó nhấn [r] để nạp lại danh sách."),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .title(" Danh sách bộ từ vựng ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ACCENT)),
        );
        frame.render_widget(empty, area);
        return;
    }

    let items: Vec<ListItem> = app
        .decks
        .iter()
        .map(|slot| {
            let pct = percent_of(slot.stats.mastered, slot.stats.total_words);
            let line1 = Line::from(vec![
                Span::styled(
                    format!("[{}] ", slot.deck.file_type.label()),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    slot.deck.name.clone(),
                    Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" ({} từ)", slot.stats.total_words),
                    Style::default().fg(MUTED),
                ),
            ]);
            let line2 = Line::from(vec![
                Span::raw("    "),
                Span::styled(
                    format!("Thuộc: {} ({}%)", slot.stats.mastered, pct),
                    Style::default().fg(SUCCESS),
                ),
                Span::raw(" | "),
                Span::styled(
                    format!("Cần gõ ôn: {}", slot.stats.due_now),
                    Style::default().fg(if slot.stats.due_now > 0 { WARN } else { MUTED }),
                ),
                Span::raw(" | "),
                Span::styled(
                    format!("Mới (Flashcard): {}", slot.stats.unseen),
                    Style::default().fg(ACCENT),
                ),
            ]);
            ListItem::new(vec![line1, line2])
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.selected_deck_idx));

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Bộ từ vựng ({}) ", app.decks.len()))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ACCENT)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(28, 45, 65))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(list, area, &mut state);
}

fn render_deck_detail(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Chi tiết & Cấu hình học ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    let Some(slot) = app.decks.get(app.selected_deck_idx) else {
        frame.render_widget(block, area);
        return;
    };

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(inner);

    let ratio = if slot.stats.total_words == 0 {
        0.0
    } else {
        (slot.stats.mastered as f64 / slot.stats.total_words as f64).clamp(0.0, 1.0)
    };
    let gauge = Gauge::default()
        .block(Block::default().title(" Mức độ thuộc dài hạn ").borders(Borders::ALL))
        .gauge_style(Style::default().fg(SUCCESS).bg(Color::Rgb(30, 30, 35)))
        .ratio(ratio)
        .label(format!(
            "{}/{} từ đã thuộc ({:.0}%)",
            slot.stats.mastered,
            slot.stats.total_words,
            ratio * 100.0
        ));
    frame.render_widget(gauge, sections[0]);

    let progress_path = progress_file_path(&slot.deck);
    let audio_label = if slot.progress.auto_pronounce {
        "BẬT (tự đọc ở Flashcard & Kết quả)"
    } else {
        "TẮT (nhấn [p/F3] để nghe thủ công)"
    };
    let details = vec![
        Line::from(""),
        detail_line("File nguồn:", slot.deck.file_path.display().to_string(), TEXT_MAIN),
        detail_line("File tiến trình:", progress_path.display().to_string(), MUTED),
        detail_line(
            "Thứ tự từ mới [o]:",
            slot.progress.new_word_order.label(),
            ACCENT,
        ),
        detail_line(
            "Tự động phát âm [a]:",
            audio_label,
            if slot.progress.auto_pronounce { SUCCESS } else { WARN },
        ),
        detail_line(
            "Giọng đọc mẫu [v]:",
            slot.progress.voice_preference.label(),
            ACCENT,
        ),
        Line::from(""),
        detail_line(
            "Chưa học (Flashcard):",
            format!("{} từ", slot.stats.unseen),
            ACCENT,
        ),
        detail_line(
            "Cần luyện gõ SRS:",
            format!("{} từ", slot.stats.due_now),
            WARN,
        ),
        detail_line(
            "Đã ôn hôm nay:",
            format!("{} lượt", slot.stats.daily_reviewed),
            SUCCESS,
        ),
        detail_line(
            "Ôn theo cấp độ [c]:",
            if slot.stats.unseen == 0 && slot.stats.total_words > 0 {
                "★ ĐÃ MỞ KHÓA (đã xem hết file — nhấn [c] để chọn cấp độ)".to_string()
            } else {
                "Sẵn sàng (nhấn [c] để ôn tự chọn theo từng cấp 0–6)".to_string()
            },
            if slot.stats.unseen == 0 && slot.stats.total_words > 0 {
                SUCCESS
            } else {
                ACCENT
            },
        ),
        Line::from(""),
        Line::from(Span::styled(
            "Lộ trình học thông minh (Flashcard → Repetition):",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from("1. Học cụm 5 thẻ Flashcard thông minh (IPA, phát âm mẫu, ví dụ, mẹo nhớ)."),
        Line::from("2. Tự động chuyển sang luyện gõ từ + điền câu Cloze theo Spaced Repetition."),
        Line::from("3. Gõ sai / dùng gợi ý → hạ 1 cấp; nhớ chắc → ôn lại sau 1→3→7→15+ ngày."),
    ];

    let info = Paragraph::new(details).wrap(Wrap { trim: true });
    frame.render_widget(info, sections[1]);
}
