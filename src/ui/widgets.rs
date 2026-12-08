//! Reusable terminal widgets: bordered panels, meters, history graphs and
//! column formatting. Everything is built from ratatui `Line`/`Span` so the
//! look stays consistent across pages.

use crate::theme::Theme;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};
use ratatui::Frame;

pub fn panel(frame: &mut Frame, area: Rect, title: &str, theme: &Theme, focused: bool) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(
            Line::from(format!(" {title} ")).style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// Solid meter matching the reference: bright filled blocks over a dark track.
pub fn bar(
    ratio: f64,
    width: usize,
    color: ratatui::style::Color,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let width = width.max(1);
    let filled = (ratio.clamp(0.0, 1.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    vec![
        Span::styled("█".repeat(filled), Style::default().fg(color)),
        Span::styled(
            "░".repeat(width - filled),
            Style::default().fg(theme.gauge_bg),
        ),
    ]
}

pub fn meter(
    label: &str,
    value: &str,
    ratio: f64,
    bar_width: usize,
    theme: &Theme,
    color: ratatui::style::Color,
) -> Line<'static> {
    let mut spans = vec![
        Span::styled(label.to_string(), Style::default().fg(theme.fg)),
        Span::styled(
            format!("{value:<8}"),
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    spans.extend(bar(ratio, bar_width, color, theme));
    Line::from(spans)
}

const BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Right-aligned sparkline of the most recent `width` samples.
pub fn history_span(
    data: &std::collections::VecDeque<f64>,
    width: usize,
    max: f64,
    color: ratatui::style::Color,
) -> Span<'static> {
    let width = width.max(1);
    let max = if max.is_finite() && max > 0.0 {
        max
    } else {
        1.0
    };
    let mut chars = String::with_capacity(width);
    let skip = data.len().saturating_sub(width);
    for _ in 0..width.saturating_sub(data.len()) {
        chars.push(' ');
    }
    for value in data.iter().skip(skip) {
        let level = ((value / max).clamp(0.0, 1.0) * 8.0).round() as usize;
        chars.push(BLOCKS[level.min(8)]);
    }
    Span::styled(chars, Style::default().fg(color))
}

pub fn history_graph(
    data: &std::collections::VecDeque<f64>,
    width: usize,
    max: f64,
    theme: &Theme,
) -> Line<'static> {
    Line::from(history_span(data, width, max, theme.accent))
}

pub fn auto_max(data: &std::collections::VecDeque<f64>) -> f64 {
    let max = data.iter().copied().fold(0.0f64, f64::max);
    (max * 1.15).max(1.0)
}

pub fn kv(label: &str, value: String, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(label.to_string(), Style::default().fg(theme.fg)),
        Span::styled(value, Style::default().fg(theme.accent2)),
    ])
}

pub fn kv_opt(label: &str, value: Option<String>, theme: &Theme) -> Line<'static> {
    let (text, color) = match value {
        Some(v) => (v, theme.accent2),
        None => ("N/A".to_string(), theme.dim),
    };
    Line::from(vec![
        Span::styled(label.to_string(), Style::default().fg(theme.fg)),
        Span::styled(text, Style::default().fg(color)),
    ])
}

pub fn section(title: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        format!("── {title} "),
        Style::default()
            .fg(theme.accent2)
            .add_modifier(Modifier::BOLD),
    ))
}

pub fn na(theme: &Theme) -> Span<'static> {
    Span::styled("N/A", Style::default().fg(theme.dim))
}

pub fn dim(text: impl Into<String>, theme: &Theme) -> Span<'static> {
    Span::styled(text.into(), Style::default().fg(theme.dim))
}

pub fn selected_style(theme: &Theme) -> Style {
    Style::default()
        .bg(theme.accent)
        .fg(theme.bg)
        .add_modifier(Modifier::BOLD)
}

pub fn row_style(theme: &Theme, selected: bool) -> Style {
    if selected {
        selected_style(theme)
    } else {
        Style::default().fg(theme.fg)
    }
}

/// Char-aware truncation with an ellipsis.
pub fn truncate(s: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= width {
        return s.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(width - 1).collect();
    out.push('…');
    out
}

pub fn pad(s: &str, width: usize) -> String {
    let t = truncate(s, width);
    let n = t.chars().count();
    format!("{t}{}", " ".repeat(width.saturating_sub(n)))
}

pub fn pad_left(s: &str, width: usize) -> String {
    let t = truncate(s, width);
    let n = t.chars().count();
    format!("{}{t}", " ".repeat(width.saturating_sub(n)))
}

pub fn temp_text(v: Option<f64>) -> String {
    match v {
        Some(t) => format!("{t:.0} °C"),
        None => "N/A".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_handles_edges() {
        assert_eq!(truncate("abcdef", 10), "abcdef");
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abcdef", 0), "");
        assert_eq!(truncate("abcdef", 1), "…");
    }

    #[test]
    fn padding_aligns() {
        assert_eq!(pad("ab", 4), "ab  ");
        assert_eq!(pad_left("ab", 4), "  ab");
        assert_eq!(pad("abcdef", 3), "ab…");
    }

    #[test]
    fn bar_never_overflows() {
        let theme = crate::theme::get("strata");
        let spans = bar(1.5, 10, theme.accent, &theme);
        let text: String = spans.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(text.chars().count(), 10);
        assert!(text.chars().all(|c| c == '█'));
        let empty = bar(-1.0, 5, theme.accent, &theme);
        let text: String = empty.iter().map(|s| s.content.to_string()).collect();
        assert!(text.chars().all(|c| c == '░'));
    }
}
