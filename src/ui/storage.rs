//! Storage page: block devices (throughput, temperature, mount) and mounted
//! filesystems (capacity, usage).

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
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    let (disks, mounts) = app
        .snapshot
        .as_ref()
        .map(|s| (s.disks.as_slice(), s.mounts.as_slice()))
        .unwrap_or((&[], &[]));

    // Block devices
    let block = panel(
        frame,
        chunks[0],
        &format!(" Block devices · {} ", disks.len()),
        app,
        app.storage.focus == 0,
    );
    if block.width > 20 && block.height > 2 {
        let width = block.width as usize;
        let fixed = 14 + 12 + 10 + 13 + 13 + 6;
        let mount_w = width.saturating_sub(fixed + 7).max(6);
        let mut lines = vec![header(
            app,
            vec![
                widgets::pad("NAME", 14),
                widgets::pad("TYPE", 12),
                widgets::pad_left("SIZE", 10),
                widgets::pad_left("READ", 13),
                widgets::pad_left("WRITE", 13),
                widgets::pad_left("TEMP", 6),
                format!(" {}", widgets::pad("MOUNT", mount_w)),
            ],
        )];
        let visible = block.height.saturating_sub(2) as usize;
        let mut state = app.storage.devices;
        state.clamp(disks.len(), visible);
        for (i, d) in disks.iter().skip(state.offset).take(visible).enumerate() {
            let selected = state.offset + i == state.selected;
            let mount = d.mountpoint.clone().unwrap_or_else(|| "".to_string());
            let spans = vec![
                Span::styled(
                    widgets::pad(&d.name, 14),
                    Style::default().fg(theme.accent2),
                ),
                Span::styled(
                    widgets::pad(d.kind.label(), 12),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_bytes(d.size_bytes), 10),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&opt_rate(d.read_bps), 13),
                    Style::default().fg(theme.accent),
                ),
                Span::styled(
                    widgets::pad_left(&opt_rate(d.write_bps), 13),
                    Style::default().fg(theme.accent2),
                ),
                Span::styled(
                    widgets::pad_left(&widgets::temp_text(d.temp_c), 6),
                    Style::default().fg(if d.temp_c.is_some() {
                        theme.warn
                    } else {
                        theme.dim
                    }),
                ),
                Span::styled(
                    format!(" {}", widgets::pad(&mount, mount_w)),
                    Style::default().fg(theme.dim),
                ),
            ];
            lines.push(Line::from(spans).style(widgets::row_style(theme, selected)));
        }
        if disks.is_empty() {
            lines.push(Line::from(widgets::dim("No block devices visible.", theme)));
        }
        frame.render_widget(Paragraph::new(lines), block);
    }

    // Filesystems
    let mounts_block = panel(
        frame,
        chunks[1],
        &format!(" Filesystems · {} ", mounts.len()),
        app,
        app.storage.focus == 1,
    );
    if mounts_block.width > 24 && mounts_block.height > 2 {
        let width = mounts_block.width as usize;
        let fixed = 22 + 10 + 10 + 10 + 10 + 6;
        let source_w = width.saturating_sub(fixed + 6).max(6);
        let mut lines = vec![header(
            app,
            vec![
                widgets::pad("MOUNT", 22),
                widgets::pad("FSTYPE", 10),
                widgets::pad_left("SIZE", 10),
                widgets::pad_left("USED", 10),
                widgets::pad_left("AVAIL", 10),
                widgets::pad_left("USE%", 6),
                format!(" {}", widgets::pad("SOURCE", source_w)),
            ],
        )];
        let visible = mounts_block.height.saturating_sub(2) as usize;
        let mut state = app.storage.mounts;
        state.clamp(mounts.len(), visible);
        for (i, m) in mounts.iter().skip(state.offset).take(visible).enumerate() {
            let selected = state.offset + i == state.selected;
            let pct_color = if m.pct >= 90.0 {
                theme.error
            } else if m.pct >= 75.0 {
                theme.warn
            } else {
                theme.accent
            };
            let spans = vec![
                Span::styled(
                    widgets::pad(&m.mountpoint, 22),
                    Style::default().fg(theme.accent2),
                ),
                Span::styled(widgets::pad(&m.fstype, 10), Style::default().fg(theme.fg)),
                Span::styled(
                    widgets::pad_left(&util::format_bytes(m.total), 10),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_bytes(m.used), 10),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_bytes(m.avail), 10),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&format!("{:.0}%", m.pct), 6),
                    Style::default().fg(pct_color),
                ),
                Span::styled(
                    format!(" {}", widgets::pad(&m.source, source_w)),
                    Style::default().fg(theme.dim),
                ),
            ];
            lines.push(Line::from(spans).style(widgets::row_style(theme, selected)));
        }
        if mounts.is_empty() {
            lines.push(Line::from(widgets::dim(
                "No mounted filesystems visible.",
                theme,
            )));
        }
        frame.render_widget(Paragraph::new(lines), mounts_block);
    }
}

fn panel(frame: &mut Frame, area: Rect, title: &str, app: &App, focused: bool) -> Rect {
    let theme = &app.theme;
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(
            Line::from(title.to_string()).style(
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

fn opt_rate(value: Option<f64>) -> String {
    value
        .map(util::format_rate)
        .unwrap_or_else(|| "N/A".to_string())
}

fn header(app: &App, cells: Vec<String>) -> Line<'static> {
    Line::from(Span::styled(
        cells.join(""),
        Style::default()
            .fg(app.theme.accent)
            .add_modifier(Modifier::BOLD),
    ))
}
