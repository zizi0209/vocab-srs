use super::theme::{
    format_sibling_summary, highlighted_sentence_spans, key_span, session_accuracy,
    split_note_tag_and_tip, ACCENT, DANGER, MUTED, SUCCESS, TEXT_MAIN, WARN,
};
use crate::app::{ActiveCard, App, DeckSlot, StudyPhase};
use crate::quiz::{
    contains_japanese, format_word_shape_cue, has_same_length_compatible_sibling,
    mask_word_in_sentence,
};
use crate::srs::PromptReason;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Frame;

pub(super) fn render_study(frame: &mut Frame, app: &App, area: Rect) {
    let Some(deck_idx) = app.active_deck_idx else {
        return;
    };
    let Some(slot) = app.decks.get(deck_idx) else {
        return;
    };
    let Some(card) = &app.active_card else {
        return;
    };

    let input_height =
        if matches!(app.study_phase, StudyPhase::Answering) && card.synonym_nudge.is_some() {
            9
        } else {
            8
        };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(11),
            Constraint::Length(input_height),
            Constraint::Length(3),
        ])
        .split(area);

    render_study_header(frame, app, slot, chunks[0]);
    render_study_card(frame, app, card, chunks[1]);
    render_study_input_or_feedback(frame, card, &app.study_phase, chunks[2]);
    render_study_footer(frame, &app.study_phase, chunks[3]);
}

fn render_study_header(frame: &mut Frame, app: &App, slot: &DeckSlot, area: Rect) {
    let accuracy = session_accuracy(app.session_correct, app.session_answered);
    let mode_badge = if let Some(ps) = &app.practice_session {
        let srs_tag = if ps.update_srs { "SRS" } else { "TỰ DO" };
        Span::styled(
            format!(
                " ÔN {} ({}/{}) [{}] ",
                ps.scope.short_label().to_uppercase(),
                ps.completed_words.min(ps.total_words),
                ps.total_words,
                srs_tag
            ),
            Style::default()
                .bg(WARN)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
    } else if app.cram_mode {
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

    let mut lines = vec![
        Line::from(vec![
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
        ]),
        Line::from(""),
    ];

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
    if !is_revealed {
        let compatible_count = card
            .meaning_siblings
            .iter()
            .filter(|s| s.pos_compatible)
            .count();
        if compatible_count > 0 {
            let shape = format_word_shape_cue(&card.entry.word);
            let detail = if has_same_length_compatible_sibling(
                &card.entry.word,
                &card.meaning_siblings,
            ) {
                format!(
                    "{shape} · Có {compatible_count} từ cùng nghĩa trong bộ (gõ nhầm từ đồng nghĩa không bị tính sai)"
                )
            } else {
                format!("{shape} (có {compatible_count} từ cùng nghĩa khác độ dài trong bộ)")
            };
            lines.push(Line::from(vec![
                Span::styled(
                    "Phân biệt: ",
                    Style::default().fg(WARN).add_modifier(Modifier::BOLD),
                ),
                Span::styled(detail, Style::default().fg(WARN)),
            ]));
        }
    }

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

    if is_revealed && !card.meaning_siblings.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Cùng nghĩa: ", Style::default().fg(MUTED)),
            Span::styled(
                format_sibling_summary(&card.meaning_siblings),
                Style::default().fg(ACCENT),
            ),
        ]));
    }

    lines.push(Line::from(""));

    if let Some(example) = &card.entry.example {
        if is_revealed {
            let mut spans =
                highlighted_sentence_spans("Ví dụ: ", example, &card.entry.word, WARN, TEXT_MAIN);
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
            } else if let Some(nudge) = &card.synonym_nudge {
                lines.push(Line::from(""));
                lines.push(Line::from(vec![
                    Span::styled(
                        "  ↻ ĐÚNG NGHĨA! ",
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(
                            "\"{}\" ({}) cũng mang nghĩa này, nhưng thẻ đang hỏi từ khác (không tính sai).",
                            nudge.typed_word, nudge.matched_sibling_meaning
                        ),
                        Style::default().fg(TEXT_MAIN),
                    ),
                ]));
                if let Some(hint) = &nudge.disambiguation_hint {
                    lines.push(Line::from(vec![
                        Span::styled("  Phân biệt (miễn phí): ", Style::default().fg(WARN)),
                        Span::styled(
                            hint.clone(),
                            Style::default().fg(WARN).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                } else {
                    let pos_note = card
                        .entry
                        .pos
                        .as_deref()
                        .map(|p| format!("từ loại [{p}], "))
                        .unwrap_or_default();
                    let shape = format_word_shape_cue(&card.entry.word);
                    lines.push(Line::from(Span::styled(
                        format!("  Chú ý {pos_note}độ dài {shape} — hãy nhập từ tương ứng."),
                        Style::default().fg(WARN),
                    )));
                }
            }
            let input_box = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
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
