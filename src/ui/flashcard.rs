use super::theme::{
    format_sibling_summary, highlighted_sentence_spans, key_span, split_note_tag_and_tip, ACCENT,
    DANGER, MUTED, SUCCESS, TEXT_MAIN, WARN,
};
use crate::app::{App, DeckSlot, FlashcardSession};
use crate::model::VocabEntry;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Frame;

pub(super) fn render_flashcard(frame: &mut Frame, app: &App, area: Rect) {
    let Some(deck_idx) = app.active_deck_idx else {
        return;
    };
    let Some(slot) = app.decks.get(deck_idx) else {
        return;
    };
    let Some(fc) = &app.flashcard else {
        return;
    };
    let Some(entry) = fc.current_entry() else {
        return;
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(14),
            Constraint::Length(6),
            Constraint::Length(3),
        ])
        .split(area);

    render_flashcard_header(frame, slot, fc, chunks[0]);
    render_flashcard_body(frame, fc, entry, chunks[1]);
    render_flashcard_actions(frame, fc, chunks[2]);
    render_flashcard_footer(frame, fc, chunks[3]);
}

fn render_flashcard_header(
    frame: &mut Frame,
    slot: &DeckSlot,
    fc: &FlashcardSession,
    area: Rect,
) {
    let audio_badge = if slot.progress.auto_pronounce {
        Span::styled(
            format!(" 🔊 Auto: BẬT ({}) ", slot.progress.voice_preference.label()),
            Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!(" 🔇 Auto: TẮT ({}) ", slot.progress.voice_preference.label()),
            Style::default().fg(MUTED),
        )
    };

    let progress_shown = (fc.completed_in_batch + 1).min(fc.total_unique);
    let line = Line::from(vec![
        Span::styled(
            " SMART FLASHCARD ",
            Style::default()
                .bg(Color::Magenta)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}  ", slot.deck.name),
            Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "| Thẻ: {}/{}  Đã xong: {}  Còn chưa học: {}  |",
                progress_shown, fc.total_unique, fc.completed_in_batch, slot.stats.unseen
            ),
            Style::default().fg(ACCENT),
        ),
        audio_badge,
    ]);

    let header = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Magenta)),
    );
    frame.render_widget(header, area);
}

fn render_flashcard_body(
    frame: &mut Frame,
    fc: &FlashcardSession,
    entry: &VocabEntry,
    area: Rect,
) {
    let (topic_tag, memory_tip) = split_note_tag_and_tip(entry.note.as_deref());
    let repeat_num = fc.repeat_counts.get(&entry.id).copied().unwrap_or(0);

    let mut top_spans = vec![Span::styled(
        if fc.flipped {
            " MẶT SAU · GIẢI MÃ & GHI NHỚ "
        } else {
            " MẶT TRƯỚC · KÍCH HOẠT GỢI NHỚ "
        },
        Style::default()
            .bg(if fc.flipped { SUCCESS } else { ACCENT })
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD),
    )];

    if let Some(tag) = topic_tag {
        top_spans.push(Span::raw("  "));
        top_spans.push(Span::styled(
            format!(" {tag} "),
            Style::default()
                .bg(Color::Rgb(35, 48, 70))
                .fg(WARN)
                .add_modifier(Modifier::BOLD),
        ));
    }

    if repeat_num > 0 {
        top_spans.push(Span::styled(
            format!("   ↻ Đang ôn lại lần {repeat_num}"),
            Style::default().fg(WARN).add_modifier(Modifier::BOLD),
        ));
    }

    let mut lines = vec![Line::from(top_spans), Line::from("")];

    let pos_text = entry
        .pos
        .as_deref()
        .map(|p| format!("  [{p}]"))
        .unwrap_or_default();
    let ipa_text = entry
        .ipa
        .as_deref()
        .map(|i| format!("  {i}"))
        .unwrap_or_default();

    lines.push(Line::from(vec![
        Span::styled("  ", Style::default()),
        Span::styled(
            entry.word.clone(),
            Style::default()
                .fg(TEXT_MAIN)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        ),
        Span::styled(pos_text, Style::default().fg(WARN).add_modifier(Modifier::BOLD)),
        Span::styled(ipa_text, Style::default().fg(ACCENT)),
        Span::styled("    🔊 [p] Nghe phát âm", Style::default().fg(SUCCESS)),
    ]));
    lines.push(Line::from(""));

    if !fc.flipped {
        if let Some(example) = &entry.example {
            let spans = highlighted_sentence_spans(
                "Ngữ cảnh: ",
                example,
                &entry.word,
                ACCENT,
                Color::Rgb(210, 225, 240),
            );
            lines.push(Line::from(spans));
            lines.push(Line::from(Span::styled(
                "          🔊 [e] Nghe đọc cả câu ví dụ",
                Style::default().fg(MUTED),
            )));
            lines.push(Line::from(""));
        }

        lines.push(Line::from(Span::styled(
            "▶ Hãy thử nhớ nghĩa tiếng Việt & cách dùng từ này, sau đó nhấn [Space] hoặc [Enter] để lật thẻ.",
            Style::default().fg(WARN),
        )));
    } else {
        lines.push(Line::from(vec![
            Span::styled("Nghĩa:    ", Style::default().fg(MUTED)),
            Span::styled(
                entry.meaning.clone(),
                Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(""));

        if let Some(tip) = memory_tip {
            lines.push(Line::from(vec![
                Span::styled("Mẹo nhớ:  ", Style::default().fg(WARN).add_modifier(Modifier::BOLD)),
                Span::styled(tip, Style::default().fg(Color::Rgb(255, 230, 150))),
            ]));
            lines.push(Line::from(""));
        }

        if let Some(example) = &entry.example {
            let mut spans =
                highlighted_sentence_spans("Ví dụ:    ", example, &entry.word, WARN, TEXT_MAIN);
            spans.push(Span::styled("   🔊 [e]", Style::default().fg(SUCCESS)));
            lines.push(Line::from(spans));
        }

        if let Some(ex_vi) = &entry.example_meaning {
            lines.push(Line::from(vec![
                Span::styled("Dịch:     ", Style::default().fg(MUTED)),
                Span::styled(
                    ex_vi.clone(),
                    Style::default().fg(Color::Rgb(170, 210, 185)),
                ),
            ]));
        }

        let siblings = fc.current_siblings();
        if !siblings.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("Cùng nghĩa: ", Style::default().fg(MUTED)),
                Span::styled(format_sibling_summary(siblings), Style::default().fg(ACCENT)),
            ]));
        }
    }

    if let Some(notice) = &fc.study_notice {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("ℹ {notice}"),
            Style::default().fg(ACCENT),
        )));
    }

    let border_color = if fc.flipped { SUCCESS } else { ACCENT };
    let card_widget = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(if fc.flipped {
                    " Thẻ học thông minh (Mặt sau) "
                } else {
                    " Thẻ học thông minh (Mặt trước) "
                })
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color)),
        );
    frame.render_widget(card_widget, area);
}

fn render_flashcard_actions(frame: &mut Frame, fc: &FlashcardSession, area: Rect) {
    let lines = if !fc.flipped {
        vec![
            Line::from(""),
            Line::from(vec![
                key_span("  [Space / Enter] "),
                Span::styled(
                    "Lật thẻ để xem nghĩa, mẹo ghi nhớ & đánh giá mức độ nhớ",
                    Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::raw("  Hoặc nhấn "),
                key_span("[1]"),
                Span::raw(" để đẩy thẻ về cuối cụm xem lại sau."),
            ]),
        ]
    } else {
        vec![
            Line::from(Span::styled(
                "Đánh giá mức độ ghi nhớ (sau cụm thẻ sẽ tự động chuyển sang luyện gõ Repetition):",
                Style::default().fg(MUTED),
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled("  [1] ", Style::default().fg(DANGER).add_modifier(Modifier::BOLD)),
                Span::raw("Chưa nhớ (Xem lại cuối cụm)    "),
                Span::styled(
                    "[2 / Enter] ",
                    Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
                ),
                Span::raw("Tạm nhớ → Luyện gõ ngay    "),
                Span::styled("[3] ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                Span::raw("Rất quen → Kiểm tra giãn cách"),
            ]),
        ]
    };

    let box_widget = Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .title(" Tự đánh giá & Chuyển pha ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(if fc.flipped { SUCCESS } else { ACCENT })),
        );
    frame.render_widget(box_widget, area);
}

fn render_flashcard_footer(frame: &mut Frame, fc: &FlashcardSession, area: Rect) {
    let spans = vec![
        key_span("[Space]"),
        Span::raw(if fc.flipped { " Úp thẻ  " } else { " Lật thẻ  " }),
        key_span("[p/F3]"),
        Span::raw(" Nghe từ  "),
        key_span("[e/F4]"),
        Span::raw(" Nghe câu  "),
        key_span("[a]"),
        Span::raw(" Auto-Audio  "),
        key_span("[v]"),
        Span::raw(" Giọng đọc  "),
        key_span("[l]"),
        Span::raw(" Luyện gõ  "),
        key_span("[Esc]"),
        Span::raw(" Menu"),
    ];
    let footer = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(MUTED)),
    );
    frame.render_widget(footer, area);
}
