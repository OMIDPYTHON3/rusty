//! Logs page: application and collector events, including permission
//! problems, configuration changes and sensor availability notices.

use crate::app::App;
use crate::collect::LogLevel;
use crate::ui::widgets;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .title(
            Line::from(format!(" Logs · {} ", app.logs.len())).style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 {
        return;
    }
    let visible = inner.height as usize;
    let max_scroll = app.logs.len().saturating_sub(visible);
    let scroll = app.logs_scroll.min(max_scroll);
    let mut lines: Vec<Line<'static>> = Vec::new();
    for entry in app.logs.iter().skip(scroll).take(visible) {
        let color = match entry.level {
            LogLevel::Info => theme.accent2,
            LogLevel::Warn => theme.warn,
            LogLevel::Error => theme.error,
        };
        let level = match entry.level {
            LogLevel::Info => "INFO ",
            LogLevel::Warn => "WARN ",
            LogLevel::Error => "ERROR",
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{} ", entry.time), Style::default().fg(theme.dim)),
            Span::styled(
                format!("[{level}] "),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{:<8} ", widgets::truncate(&entry.source, 8)),
                Style::default().fg(theme.accent),
            ),
            Span::styled(entry.message.clone(), Style::default().fg(theme.fg)),
        ]));
    }
    if app.logs.is_empty() {
        lines.push(Line::from(widgets::dim("No log entries.", theme)));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}
