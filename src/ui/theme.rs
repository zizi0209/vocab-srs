use crate::quiz::{split_sentence_for_highlight, MeaningSibling};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

pub(super) const ACCENT: Color = Color::Cyan;
pub(super) const SUCCESS: Color = Color::Green;
pub(super) const WARN: Color = Color::Yellow;
pub(super) const DANGER: Color = Color::Red;
pub(super) const MUTED: Color = Color::DarkGray;
pub(super) const TEXT_MAIN: Color = Color::White;

pub(super) fn key_span(label: &str) -> Span<'_> {
    Span::styled(label, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
}

pub(super) fn detail_line<'a>(label: &'a str, value: impl Into<String>, color: Color) -> Line<'a> {
    Line::from(vec![
        Span::styled(format!("{label:<22}"), Style::default().fg(MUTED)),
        Span::styled(value.into(), Style::default().fg(color)),
    ])
}

pub(super) fn percent_of(part: usize, total: usize) -> usize {
    (part * 100).checked_div(total).unwrap_or(0)
}

pub(super) fn session_accuracy(correct: u32, answered: u32) -> u32 {
    (correct * 100).checked_div(answered).unwrap_or(100)
}

pub(super) fn highlighted_sentence_spans(
    label: &'static str,
    sentence: &str,
    target_word: &str,
    highlight_color: Color,
    base_color: Color,
) -> Vec<Span<'static>> {
    let mut spans = vec![Span::styled(label, Style::default().fg(MUTED))];
    for (part, matched) in split_sentence_for_highlight(sentence, target_word) {
        let style = if matched {
            Style::default()
                .fg(highlight_color)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(base_color)
        };
        spans.push(Span::styled(part, style));
    }
    spans
}

pub(super) fn format_sibling_summary(siblings: &[MeaningSibling]) -> String {
    let mut labels: Vec<String> = siblings
        .iter()
        .take(4)
        .map(|s| match &s.pos {
            Some(pos) => format!("{} [{}]", s.word, pos),
            None => s.word.clone(),
        })
        .collect();
    if siblings.len() > 4 {
        labels.push(format!("(+{} từ khác)", siblings.len() - 4));
    }
    labels.join(", ")
}

pub(super) fn split_note_tag_and_tip(note: Option<&str>) -> (Option<String>, Option<String>) {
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
