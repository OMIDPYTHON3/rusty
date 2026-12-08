//! Processes page: sortable live list with an incremental filter.

use crate::app::App;
use crate::ui::widgets;
use crate::util;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let procs = app.processes_for_display();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(3)])
        .split(area);

    let header = if app.processes.filtering {
        format!(
            " Filter: {}█  (Enter apply · Esc clear)",
            app.processes.filter
        )
    } else if !app.processes.filter.is_empty() {
        format!(
            " Filter: {}  ({} matches · / edit · Esc clear)",
            app.processes.filter,
            procs.len()
        )
    } else {
        format!(" Processes: {} · sorted by CPU · / to filter", procs.len())
    };
    frame.render_widget(
        Paragraph::new(header).style(Style::default().fg(if app.processes.filtering {
            theme.accent
        } else {
            theme.dim
        })),
        chunks[0],
    );

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .title(
            Line::from(" Processes ").style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(chunks[1]);
    frame.render_widget(block, chunks[1]);
    if inner.height == 0 || inner.width < 20 {
        return;
    }

    let width = inner.width as usize;
    let fixed = 7 + 6 + 8 + 11 + 5 + 5; // gaps and fixed columns
    let name_w = width.saturating_sub(fixed).clamp(6, 48);
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled(
            widgets::pad_left("PID", 7),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            widgets::pad("NAME", name_w),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            widgets::pad("STATE", 6),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            widgets::pad_left("CPU%", 7),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            widgets::pad_left("MEM", 10),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            widgets::pad_left("THR", 4),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        "─".repeat(width),
        Style::default().fg(theme.border),
    )));

    if procs.is_empty() {
        lines.push(Line::from(widgets::dim(
            "No processes visible. Process data is sampled while this view is open.",
            theme,
        )));
    }

    let visible = inner.height.saturating_sub(2) as usize;
    let mut state = app.processes.list;
    state.clamp(procs.len(), visible);
    for (i, p) in procs.iter().skip(state.offset).take(visible).enumerate() {
        let selected = state.offset + i == state.selected;
        let base = widgets::row_style(theme, selected);
        let state_text: String = match p.state {
            'R' => "Run".into(),
            'S' => "Sleep".into(),
            'D' => "Wait".into(),
            'Z' => "Zombie".into(),
            'T' => "Stop".into(),
            'I' => "Idle".into(),
            other => other.to_string(),
        };
        let cpu_color = if p.cpu_pct >= 50.0 {
            theme.error
        } else if p.cpu_pct >= 10.0 {
            theme.warn
        } else {
            theme.accent
        };
        let spans = vec![
            Span::styled(
                widgets::pad_left(&p.pid.to_string(), 7),
                Style::default().fg(theme.accent2),
            ),
            Span::raw(" "),
            Span::styled(widgets::pad(&p.name, name_w), Style::default().fg(theme.fg)),
            Span::raw(" "),
            Span::styled(widgets::pad(&state_text, 6), Style::default().fg(theme.dim)),
            Span::raw(" "),
            Span::styled(
                widgets::pad_left(&format!("{:.1}%", p.cpu_pct), 7),
                Style::default().fg(cpu_color),
            ),
            Span::raw(" "),
            Span::styled(
                widgets::pad_left(&util::format_bytes(p.rss_kb * 1024), 10),
                Style::default().fg(theme.fg),
            ),
            Span::raw(" "),
            Span::styled(
                widgets::pad_left(&p.threads.to_string(), 4),
                Style::default().fg(theme.dim),
            ),
        ];
        lines.push(Line::from(spans).style(base));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}
