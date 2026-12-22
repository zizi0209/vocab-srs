use crate::app::{ActiveCard, App, DeckSlot, FlashcardSession, Screen, StudyPhase};
use crate::quiz::{contains_japanese, mask_word_in_sentence, split_sentence_for_highlight};
use crate::srs::{rank_weak_words, PromptReason};
use crate::storage::progress_file_path;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, Gauge, List, ListItem, ListState, Paragraph, Row, Table, Wrap,
};
use ratatui::Frame;

const ACCENT: Color = Color::Cyan;
const SUCCESS: Color = Color::Green;
const WARN: Color = Color::Yellow;
const DANGER: Color = Color::Red;
const MUTED: Color = Color::DarkGray;
const TEXT_MAIN: Color = Color::White;

/// Renders the entire TUI frame based on the current screen.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    match app.screen {
        Screen::DeckMenu => render_deck_menu(frame, app, area),
        Screen::Flashcard => render_flashcard(frame, app, area),
        Screen::Study => render_study(frame, app, area),
        Screen::DeckStats => render_deck_stats(frame, app, area),
        Screen::SessionComplete => render_session_complete(frame, app, area),
    }
}

fn render_deck_menu(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(10),
            Constraint::Length(if app.load_errors.is_empty() { 4 } else { 7 }),
        ])
        .split(area);

    // Header banner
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

    // Main split: Left = deck list, Right = selected deck details
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[1]);

    render_deck_list(frame, app, body[0]);
    render_deck_detail(frame, app, body[1]);

    // Footer / Errors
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
            let pct = if slot.stats.total_words == 0 {
                0
            } else {
                (slot.stats.mastered * 100) / slot.stats.total_words
            };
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
        Line::from(""),
        Line::from(Span::styled(
            "Lộ trình học thông minh (Flashcard → Repetition):",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from("1. Học cụm 5 thẻ Flashcard thông minh (IPA, phát âm mẫu, ví dụ, mẹo nhớ)."),
        Line::from("2. Tự động chuyển sang luyện gõ từ + điền câu Cloze theo Spaced Repetition."),
        Line::from("3. Gõ sai → lặp lại sau 3→2→1 câu; nhớ chắc → ôn lại sau 1→3→7→15+ ngày."),
    ];

    let info = Paragraph::new(details).wrap(Wrap { trim: true });
    frame.render_widget(info, sections[1]);
}

fn render_flashcard(frame: &mut Frame, app: &App, area: Rect) {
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
    render_flashcard_body(frame, slot, fc, entry, chunks[1]);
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
                progress_shown,
                fc.total_unique,
                fc.completed_in_batch,
                slot.stats.unseen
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
    _slot: &DeckSlot,
    fc: &FlashcardSession,
    entry: &crate::model::VocabEntry,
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

    // Hero Word + POS + IPA + Audio button hint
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
            let mut spans = vec![Span::styled("Ngữ cảnh: ", Style::default().fg(MUTED))];
            for (part, matched) in split_sentence_for_highlight(example, &entry.word) {
                if matched {
                    spans.push(Span::styled(
                        part,
                        Style::default()
                            .fg(ACCENT)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                    ));
                } else {
                    spans.push(Span::styled(part, Style::default().fg(Color::Rgb(210, 225, 240))));
                }
            }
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
        // Back of flashcard: Meaning + Memory hook + Full Example + Translation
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
            let mut spans = vec![Span::styled("Ví dụ:    ", Style::default().fg(MUTED))];
            for (part, matched) in split_sentence_for_highlight(example, &entry.word) {
                if matched {
                    spans.push(Span::styled(
                        part,
                        Style::default()
                            .fg(WARN)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                    ));
                } else {
                    spans.push(Span::styled(part, Style::default().fg(TEXT_MAIN)));
                }
            }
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

fn render_study(frame: &mut Frame, app: &App, area: Rect) {
    let Some(deck_idx) = app.active_deck_idx else {
        return;
    };
    let Some(slot) = app.decks.get(deck_idx) else {
        return;
    };
    let Some(card) = &app.active_card else {
        return;
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(11),
            Constraint::Length(8),
            Constraint::Length(3),
        ])
        .split(area);

    render_study_header(frame, app, slot, chunks[0]);
    render_study_card(frame, app, card, chunks[1]);
    render_study_input_or_feedback(frame, card, &app.study_phase, chunks[2]);
    render_study_footer(frame, &app.study_phase, chunks[3]);
}

fn render_study_header(frame: &mut Frame, app: &App, slot: &DeckSlot, area: Rect) {
    let accuracy = if app.session_answered == 0 {
        100
    } else {
        (app.session_correct * 100) / app.session_answered
    };
    let mode_badge = if app.cram_mode {
        Span::styled(
            " ÔN TỰ DO (CRAM) ",
            Style::default()
                .bg(WARN)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " LUYỆN GÕ SRS ",
            Style::default()
                .bg(ACCENT)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
    };

    let audio_tag = if slot.progress.auto_pronounce {
        "🔊"
    } else {
        "🔇"
    };

    let line = Line::from(vec![
        mode_badge,
        Span::styled(
            format!("  {}  ", slot.deck.name),
            Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "| Mới: {}  Cần ôn: {}  Thuộc: {}/{}  ",
                slot.stats.unseen,
                slot.stats.due_now,
                slot.stats.mastered,
                slot.stats.total_words
            ),
            Style::default().fg(MUTED),
        ),
        Span::styled(
            format!(
                "| Phiên: {} câu ({}%)  Chuỗi: {}  {audio_tag}",
                app.session_answered, accuracy, app.session_streak
            ),
            Style::default().fg(SUCCESS),
        ),
    ]);

    let header = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT)),
    );
    frame.render_widget(header, area);
}

fn render_study_card(frame: &mut Frame, app: &App, card: &ActiveCard, area: Rect) {
    let (badge_text, badge_color) = match card.reason {
        PromptReason::NewWord => (" ÔN TỪ VỪA HỌC (FLASHCARD) ", ACCENT),
        PromptReason::RetryAfterMiss { misses } => {
            if misses >= 2 {
                (" LẶP LẠI NGẮN (ƯU TIÊN CAO) ", DANGER)
            } else {
                (" ÔN LẠI TỪ VỪA SAI ", WARN)
            }
        }
        PromptReason::SessionVerification => (" KIỂM TRA ĐỘ NHỚ ", Color::Magenta),
        PromptReason::LongTermDue => (" ĐẾN HẠN ÔN TẬP ", SUCCESS),
        PromptReason::CramPractice => (" LUYỆN TẬP TỰ DO ", WARN),
    };

    let mut lines = Vec::new();
    lines.push(Line::from(vec![
        Span::styled(
            badge_text,
            Style::default()
                .bg(badge_color)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "   Cấp độ: {}/6   Đã sai: {} lần",
                card.word_progress.box_level, card.word_progress.lapse_count
            ),
            Style::default().fg(MUTED),
        ),
    ]));
    lines.push(Line::from(""));

    // Meaning & POS
    let pos_text = card
        .entry
        .pos
        .as_deref()
        .map(|p| format!("[{p}] "))
        .unwrap_or_default();

    lines.push(Line::from(vec![
        Span::styled("Nghĩa: ", Style::default().fg(MUTED)),
        Span::styled(pos_text, Style::default().fg(WARN).add_modifier(Modifier::BOLD)),
        Span::styled(
            card.entry.meaning.clone(),
            Style::default()
                .fg(TEXT_MAIN)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    let is_revealed = !matches!(app.study_phase, StudyPhase::Answering);
    if let Some(note) = &card.entry.note {
        if is_revealed {
            lines.push(Line::from(vec![
                Span::styled("Ghi chú: ", Style::default().fg(MUTED)),
                Span::styled(note.clone(), Style::default().fg(ACCENT)),
            ]));
        } else if let (Some(tag), _) = split_note_tag_and_tip(Some(note)) {
            let masked_tag = mask_word_in_sentence(&tag, &card.entry.word);
            lines.push(Line::from(vec![
                Span::styled("Chủ đề:  ", Style::default().fg(MUTED)),
                Span::styled(format!("[{masked_tag}]"), Style::default().fg(ACCENT)),
            ]));
        }
    }

    lines.push(Line::from(""));

    // Example sentence (masked during Answering, highlighted during Feedback)
    if let Some(example) = &card.entry.example {
        if is_revealed {
            let mut spans = vec![Span::styled("Ví dụ: ", Style::default().fg(MUTED))];
            for (part, matched) in split_sentence_for_highlight(example, &card.entry.word) {
                if matched {
                    spans.push(Span::styled(
                        part,
                        Style::default()
                            .fg(WARN)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                    ));
                } else {
                    spans.push(Span::styled(part, Style::default().fg(TEXT_MAIN)));
                }
            }
            spans.push(Span::styled("   🔊 [F4]", Style::default().fg(SUCCESS)));
            lines.push(Line::from(spans));
        } else if let Some(masked) = &card.masked_example {
            lines.push(Line::from(vec![
                Span::styled("Ví dụ: ", Style::default().fg(MUTED)),
                Span::styled(masked.clone(), Style::default().fg(Color::Rgb(210, 225, 240))),
            ]));
        }
    }

    if let Some(ex_meaning) = &card.entry.example_meaning {
        if is_revealed || card.show_example_meaning {
            lines.push(Line::from(vec![
                Span::styled("Dịch:  ", Style::default().fg(MUTED)),
                Span::styled(
                    ex_meaning.clone(),
                    Style::default().fg(Color::Rgb(170, 200, 180)),
                ),
            ]));
        } else {
            lines.push(Line::from(Span::styled(
                "       [Nhấn F2 để hiện dịch nghĩa | F3 hoặc Ctrl+P để nghe gợi ý phát âm]",
                Style::default().fg(MUTED),
            )));
        }
    }

    if !is_revealed {
        if let Some(hint) = app.active_hint_text() {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled("Gợi ý: ", Style::default().fg(WARN)),
                Span::styled(hint, Style::default().fg(WARN).add_modifier(Modifier::BOLD)),
            ]));
        }
    }

    if let Some(msg) = &app.status_message {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            msg.clone(),
            Style::default().fg(SUCCESS),
        )));
    }

    let card_widget = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" Thẻ luyện tập Repetition ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        );
    frame.render_widget(card_widget, area);
}

fn render_study_input_or_feedback(
    frame: &mut Frame,
    card: &ActiveCard,
    phase: &StudyPhase,
    area: Rect,
) {
    match phase {
        StudyPhase::Answering => {
            let prompt_hint = if contains_japanese(&card.entry.word) {
                "Gõ từ tiếng Nhật (Kanji/Kana) hoặc Romaji rồi nhấn [Enter]:"
            } else {
                "Gõ từ tiếng Anh tương ứng rồi nhấn [Enter]:"
            };
            let mut lines = vec![
                Line::from(Span::styled(prompt_hint, Style::default().fg(MUTED))),
                Line::from(""),
                Line::from(vec![
                    Span::styled("  > ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                    Span::styled(
                        format!("{}_", card.input),
                        Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
                    ),
                ]),
            ];
            if card.empty_submit_notice {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "  Bạn chưa nhập từ. Hãy gõ từ hoặc nhấn [F1] để xem đáp án.",
                    Style::default().fg(WARN),
                )));
            }
            let input_box = Paragraph::new(lines).block(
                Block::default()
                    .title(" Trả lời ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ACCENT)),
            );
            frame.render_widget(input_box, area);
        }
        StudyPhase::FeedbackCorrect { feedback } => {
            let ipa = card
                .entry
                .ipa
                .as_deref()
                .map(|s| format!("  {s}"))
                .unwrap_or_default();
            let pos = card
                .entry
                .pos
                .as_deref()
                .map(|s| format!("  [{s}]"))
                .unwrap_or_default();

            let lines = vec![
                Line::from(vec![
                    Span::styled(
                        "✓ CHÍNH XÁC!   ",
                        Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        card.entry.word.clone(),
                        Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(ipa, Style::default().fg(ACCENT)),
                    Span::styled(pos, Style::default().fg(WARN)),
                    Span::styled("   🔊 [p] Nghe lại", Style::default().fg(SUCCESS)),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled("Lịch ôn: ", Style::default().fg(MUTED)),
                    Span::styled(feedback.summary_vi.clone(), Style::default().fg(SUCCESS)),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "Nhấn [Enter] hoặc [Space] để sang từ tiếp theo...",
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                )),
            ];
            let box_widget = Paragraph::new(lines)
                .wrap(Wrap { trim: true })
                .block(
                    Block::default()
                        .title(" Kết quả ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(SUCCESS)),
                );
            frame.render_widget(box_widget, area);
        }
        StudyPhase::FeedbackIncorrect {
            evaluation,
            feedback,
            retype_input,
            retype_mismatch,
        } => {
            let ipa = card
                .entry
                .ipa
                .as_deref()
                .map(|s| format!("  {s}"))
                .unwrap_or_default();
            let typo_note = if evaluation.edit_distance <= 2 {
                " (Gần đúng - nhầm chính tả nhẹ)"
            } else {
                ""
            };

            let mut lines = vec![
                Line::from(vec![
                    Span::styled(
                        "✗ CHƯA ĐÚNG   ",
                        Style::default().fg(DANGER).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("Bạn nhập: ", Style::default().fg(MUTED)),
                    Span::styled(evaluation.normalized_input.clone(), Style::default().fg(DANGER)),
                    Span::styled("  →  Đáp án: ", Style::default().fg(MUTED)),
                    Span::styled(
                        evaluation.expected.clone(),
                        Style::default().fg(WARN).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(ipa, Style::default().fg(ACCENT)),
                    Span::styled(typo_note, Style::default().fg(MUTED)),
                ]),
                Line::from(vec![
                    Span::styled("Lịch ôn: ", Style::default().fg(MUTED)),
                    Span::styled(feedback.summary_vi.clone(), Style::default().fg(WARN)),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled(
                        format!("Gõ lại \"{}\" để ghi nhớ: ", evaluation.expected),
                        Style::default().fg(TEXT_MAIN),
                    ),
                    Span::styled(
                        format!("{retype_input}_"),
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                ]),
            ];

            if *retype_mismatch {
                lines.push(Line::from(Span::styled(
                    "Chưa khớp đáp án! Hãy gõ lại đúng chính tả (hoặc nhấn [Tab] để bỏ qua).",
                    Style::default().fg(DANGER),
                )));
            }

            let box_widget = Paragraph::new(lines)
                .wrap(Wrap { trim: true })
                .block(
                    Block::default()
                        .title(" Sửa lỗi & Ghi nhớ chủ động ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(DANGER)),
                );
            frame.render_widget(box_widget, area);
        }
    }
}

fn render_study_footer(frame: &mut Frame, phase: &StudyPhase, area: Rect) {
    let spans = match phase {
        StudyPhase::Answering => vec![
            key_span("[Enter]"),
            Span::raw(" Kiểm tra  "),
            key_span("[Tab]"),
            Span::raw(" Gợi ý  "),
            key_span("[F1]"),
            Span::raw(" Đáp án  "),
            key_span("[F2]"),
            Span::raw(" Dịch  "),
            key_span("[F3/Ctrl+P]"),
            Span::raw(" Nghe từ  "),
            key_span("[F5]"),
            Span::raw(" Auto-Audio  "),
            key_span("[Esc]"),
            Span::raw(" Menu"),
        ],
        StudyPhase::FeedbackCorrect { .. } => vec![
            key_span("[Enter / Space]"),
            Span::raw(" Từ tiếp theo  "),
            key_span("[p/F3]"),
            Span::raw(" Nghe từ  "),
            key_span("[e/F4]"),
            Span::raw(" Nghe câu  "),
            key_span("[a]"),
            Span::raw(" Auto-Audio  "),
            key_span("[Esc]"),
            Span::raw(" Menu"),
        ],
        StudyPhase::FeedbackIncorrect { .. } => vec![
            key_span("[Enter]"),
            Span::raw(" Xác nhận gõ lại  "),
            key_span("[Tab/F1]"),
            Span::raw(" Bỏ qua  "),
            key_span("[F3/Ctrl+P]"),
            Span::raw(" Nghe từ  "),
            key_span("[F4/Ctrl+E]"),
            Span::raw(" Nghe câu  "),
            key_span("[Esc]"),
            Span::raw(" Menu"),
        ],
    };

    let footer = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(MUTED)),
    );
    frame.render_widget(footer, area);
}

fn render_deck_stats(frame: &mut Frame, app: &App, area: Rect) {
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
                    Cell::from(format!("{} lần", wp.lapse_count))
                        .style(Style::default().fg(if wp.lapse_count > 0 { DANGER } else { MUTED })),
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
            key_span("[Shift+R]"),
            Span::raw(" Đặt lại tiến trình   "),
            key_span("[Esc]"),
            Span::raw(" Quay lại"),
        ])
    };

    let footer = Paragraph::new(footer_line).block(Block::default().borders(Borders::ALL));
    frame.render_widget(footer, chunks[2]);
}

fn render_session_complete(frame: &mut Frame, app: &App, area: Rect) {
    let deck_name = app
        .active_deck_idx
        .and_then(|i| app.decks.get(i))
        .map(|s| s.deck.name.as_str())
        .unwrap_or("Deck");

    let accuracy = if app.session_answered == 0 {
        100
    } else {
        (app.session_correct * 100) / app.session_answered
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "★ HOÀN THÀNH TẤT CẢ TỪ CẦN ÔN HÔM NAY! ★",
            Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(format!("Bộ từ: {deck_name}")),
        Line::from(format!(
            "Phiên vừa rồi: {} câu trả lời | Độ chính xác: {}%",
            app.session_answered, accuracy
        )),
        Line::from(""),
        Line::from("Tất cả các từ trong file đã vượt qua Flashcard & kiểm tra Repetition dài hạn."),
        Line::from(""),
        Line::from(vec![
            key_span("[c]"),
            Span::raw(" Ôn luyện tự do (Cram mode)   "),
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

fn split_note_tag_and_tip(note: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(raw) = note.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    if let Some(rest) = raw.strip_prefix('[') {
        if let Some(end_idx) = rest.find(']') {
            let tag = rest[..end_idx].trim();
            let tip = rest[end_idx + 1..].trim();
            return (
                (!tag.is_empty()).then(|| tag.to_string()),
                (!tip.is_empty()).then(|| tip.to_string()),
            );
        }
    }
    (None, Some(raw.to_string()))
}

fn key_span(label: &str) -> Span<'_> {
    Span::styled(label, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
}

fn detail_line<'a>(label: &'a str, value: impl Into<String>, color: Color) -> Line<'a> {
    Line::from(vec![
        Span::styled(format!("{label:<22}"), Style::default().fg(MUTED)),
        Span::styled(value.into(), Style::default().fg(color)),
    ])
}
