//! Network page: per-interface counters plus the live connectivity probe.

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
        .constraints([Constraint::Min(4), Constraint::Length(7)])
        .split(area);
    let ifaces = app
        .snapshot
        .as_ref()
        .map(|s| s.network.as_slice())
        .unwrap_or(&[]);

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border_focus))
        .title(
            Line::from(format!(" Interfaces · {} ", ifaces.len())).style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(chunks[0]);
    frame.render_widget(block, chunks[0]);
    if inner.height > 1 && inner.width > 30 {
        let width = inner.width as usize;
        let fixed = 12 + 7 + 8 + 12 + 12 + 12 + 12;
        let mac_w = width.saturating_sub(fixed + 6).max(6);
        let mut lines = vec![Line::from(Span::styled(
            [
                widgets::pad("IFACE", 12),
                widgets::pad("STATE", 7),
                widgets::pad_left("SPEED", 8),
                widgets::pad_left("RX/s", 12),
                widgets::pad_left("TX/s", 12),
                widgets::pad_left("TOTAL RX", 12),
                widgets::pad_left("TOTAL TX", 12),
                format!(" {}", widgets::pad("MAC", mac_w)),
            ]
            .join(""),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))];
        let visible = inner.height.saturating_sub(1) as usize;
        let mut state = app.network;
        state.clamp(ifaces.len(), visible);
        for (i, iface) in ifaces.iter().skip(state.offset).take(visible).enumerate() {
            let selected = state.offset + i == state.selected;
            let state_color = if iface.is_up() { theme.ok } else { theme.dim };
            let spans = vec![
                Span::styled(
                    widgets::pad(&iface.name, 12),
                    Style::default().fg(theme.accent2),
                ),
                Span::styled(
                    widgets::pad(&iface.state, 7),
                    Style::default().fg(state_color),
                ),
                Span::styled(
                    widgets::pad_left(
                        &iface
                            .speed_mbps
                            .map(|s| format!("{s}M"))
                            .unwrap_or_else(|| "N/A".into()),
                        8,
                    ),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_rate(iface.rx_rate), 12),
                    Style::default().fg(theme.accent),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_rate(iface.tx_rate), 12),
                    Style::default().fg(theme.accent2),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_bytes(iface.rx_bytes), 12),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    widgets::pad_left(&util::format_bytes(iface.tx_bytes), 12),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    format!(
                        " {}",
                        widgets::pad(iface.mac.as_deref().unwrap_or("N/A"), mac_w)
                    ),
                    Style::default().fg(theme.dim),
                ),
            ];
            lines.push(Line::from(spans).style(widgets::row_style(theme, selected)));
        }
        if ifaces.is_empty() {
            lines.push(Line::from(widgets::dim(
                "No network interfaces visible.",
                theme,
            )));
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }

    let ping = app.ping();
    let target = ping
        .map(|p| p.target.clone())
        .unwrap_or_else(|| "8.8.8.8".to_string());
    let lines = vec![
        Line::from(vec![
            Span::styled("Target   : ", Style::default().fg(theme.fg)),
            Span::styled(target, Style::default().fg(theme.accent2)),
            Span::styled(
                "   (TCP connect probe, no root required)",
                Style::default().fg(theme.dim),
            ),
        ]),
        Line::from(vec![
            Span::styled("Latency  : ", Style::default().fg(theme.fg)),
            Span::styled(
                ping.and_then(|p| p.latency_ms)
                    .map(|ms| format!("{ms:.1} ms"))
                    .unwrap_or_else(|| "N/A".to_string()),
                Style::default().fg(theme.accent),
            ),
            Span::styled("    Loss: ", Style::default().fg(theme.fg)),
            Span::styled(
                ping.map(|p| format!("{:.0}% ({}/{})", p.loss_pct, p.received, p.sent))
                    .unwrap_or_else(|| "N/A".to_string()),
                Style::default().fg(theme.accent2),
            ),
        ]),
        Line::from(vec![
            Span::styled("Status   : ", Style::default().fg(theme.fg)),
            match ping {
                Some(p) if p.connected => Span::styled("reachable", Style::default().fg(theme.ok)),
                Some(_) => Span::styled("unreachable", Style::default().fg(theme.error)),
                None => widgets::na(theme),
            },
        ]),
        Line::from(vec![
            Span::styled("Error    : ", Style::default().fg(theme.fg)),
            Span::styled(
                ping.and_then(|p| p.error.clone())
                    .unwrap_or_else(|| "-".to_string()),
                Style::default().fg(theme.dim),
            ),
        ]),
        Line::from(widgets::dim(
            "Enter binds the selected interface to the Network widget.",
            theme,
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.border))
                .title(
                    Line::from(" Connectivity ").style(
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                )
                .style(Style::default().bg(theme.bg)),
        ),
        chunks[1],
    );
}
