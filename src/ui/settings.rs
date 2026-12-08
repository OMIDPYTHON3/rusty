//! Settings page and modal editors.

use crate::app::state::{DetailRow, ListState, Modal, SettingsPane};
use crate::app::App;
use crate::ui::widgets;
use crate::ui::{popup, popup_block};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(38),
            Constraint::Length(1),
            Constraint::Min(20),
        ])
        .split(area);

    // Widget list
    let left = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(
            Style::default().fg(if app.settings.focus == SettingsPane::Widgets {
                theme.border_focus
            } else {
                theme.border
            }),
        )
        .title(
            Line::from(" Widgets ").style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .title_bottom(
            Line::from(" Space on/off · Enter edit ")
                .style(Style::default().fg(theme.dim))
                .right_aligned(),
        )
        .style(Style::default().bg(theme.bg));
    let left_inner = left.inner(cols[0]);
    frame.render_widget(left, cols[0]);
    let order = &app.config.dashboard.order;
    let mut state = ListState {
        selected: app.settings.widget_sel,
        offset: 0,
    };
    state.clamp(order.len(), left_inner.height as usize);
    let rows: Vec<Line<'static>> = order
        .iter()
        .enumerate()
        .skip(state.offset)
        .take(left_inner.height as usize)
        .map(|(i, widget)| {
            let enabled = app.config.widget_enabled(*widget);
            let selected = i == app.settings.widget_sel;
            let marker = if enabled { "●" } else { "○" };
            let line = Line::from(vec![
                Span::styled(
                    format!(" {marker} "),
                    Style::default().fg(if enabled { theme.accent } else { theme.dim }),
                ),
                Span::styled(
                    format!("{:<8}", widget.label()),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    if enabled { "shown" } else { "hidden" },
                    Style::default().fg(if enabled { theme.accent2 } else { theme.dim }),
                ),
            ]);
            if selected {
                line.style(widgets::selected_style(theme))
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), left_inner);

    // Details
    let widget = app.selected_settings_widget();
    let right = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(
            Style::default().fg(if app.settings.focus == SettingsPane::Details {
                theme.border_focus
            } else {
                theme.border
            }),
        )
        .title(
            Line::from(format!(" {widget} settings ")).style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .title_bottom(
            Line::from(" ← back ")
                .style(Style::default().fg(theme.dim))
                .right_aligned(),
        )
        .style(Style::default().bg(theme.bg));
    let right_inner = right.inner(cols[2]);
    frame.render_widget(right, cols[2]);
    let detail_rows = app.detail_rows(widget);
    let mut dstate = ListState {
        selected: app.settings.detail_sel,
        offset: 0,
    };
    dstate.clamp(detail_rows.len(), right_inner.height as usize);
    let cfg = app.config.widgets.get(widget);
    let lines: Vec<Line<'static>> = detail_rows
        .iter()
        .enumerate()
        .skip(dstate.offset)
        .take(right_inner.height as usize)
        .map(|(i, row)| {
            let selected = i == app.settings.detail_sel;
            let (key, value) = match row {
                DetailRow::Refresh => (
                    "Refresh".to_string(),
                    if cfg.refresh_ms == 0 {
                        format!("{} ms (global)", app.config.general.refresh_ms)
                    } else {
                        format!("{} ms", cfg.refresh_ms)
                    },
                ),
                DetailRow::Device => ("Device".to_string(), cfg.device.clone()),
                DetailRow::Compact => (
                    "Compact mode".to_string(),
                    if cfg.compact {
                        "on".into()
                    } else {
                        "off".into()
                    },
                ),
                DetailRow::Metric(id) => {
                    let enabled = cfg.metric_enabled(id);
                    let pos = cfg
                        .metrics
                        .iter()
                        .position(|m| m == id)
                        .map(|p| format!("#{}", p + 1))
                        .unwrap_or_default();
                    let label = crate::config::metrics_for(widget)
                        .iter()
                        .find(|d| d.id == id)
                        .map(|d| d.label.to_string())
                        .unwrap_or_else(|| id.clone());
                    (
                        format!("[{}] {label}", if enabled { "x" } else { " " }),
                        pos,
                    )
                }
            };
            let line = Line::from(vec![
                Span::styled(
                    format!(" {:<22}", widgets::truncate(&key, 22)),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(value, Style::default().fg(theme.accent2)),
            ]);
            if selected {
                line.style(widgets::selected_style(theme))
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), right_inner);
}

pub fn draw_modal(frame: &mut Frame, app: &App, modal: &Modal, area: Rect) {
    let theme = &app.theme;
    match modal {
        Modal::AddMetric { widget, selected } => {
            let popup_area = popup(area, 52, 62);
            let inner = popup_block(frame, popup_area, &format!("Add metric · {widget}"), theme);
            let options = app.available_metrics(*widget);
            let mut lines: Vec<Line<'static>> = Vec::new();
            for (i, def) in options.iter().enumerate() {
                let selected = i == *selected;
                let line = Line::from(vec![
                    Span::styled(format!(" {:<18}", def.label), Style::default().fg(theme.fg)),
                    Span::styled(def.id.to_string(), Style::default().fg(theme.dim)),
                ]);
                lines.push(if selected {
                    line.style(widgets::selected_style(theme))
                } else {
                    line
                });
            }
            lines.push(Line::from(""));
            lines.push(Line::from(widgets::dim("Enter add · Esc close", theme)));
            frame.render_widget(Paragraph::new(lines), inner);
        }
        Modal::Device {
            widget,
            selected,
            options,
        } => {
            let popup_area = popup(area, 52, 55);
            let inner = popup_block(frame, popup_area, &format!("{widget} device"), theme);
            let mut lines: Vec<Line<'static>> = Vec::new();
            for (i, option) in options.iter().enumerate() {
                let is_selected = i == *selected;
                let current = app.config.widgets.get(*widget).device == *option;
                let marker = if current { "●" } else { "○" };
                let line = Line::from(vec![
                    Span::styled(format!(" {marker} "), Style::default().fg(theme.accent)),
                    Span::styled(option.clone(), Style::default().fg(theme.fg)),
                ]);
                lines.push(if is_selected {
                    line.style(widgets::selected_style(theme))
                } else {
                    line
                });
            }
            lines.push(Line::from(""));
            lines.push(Line::from(widgets::dim("Enter select · Esc close", theme)));
            frame.render_widget(Paragraph::new(lines), inner);
        }
        Modal::RefreshEdit { widget, buffer } => {
            let popup_area = popup(area, 55, 30);
            let inner = popup_block(
                frame,
                popup_area,
                &format!("{widget} refresh interval"),
                theme,
            );
            let lines = vec![
                Line::from(vec![
                    Span::styled("Milliseconds (0 = global): ", Style::default().fg(theme.fg)),
                    Span::styled(
                        format!("{buffer}█"),
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
                Line::from(widgets::dim(
                    "Enter apply · Esc cancel · allowed 0 or 250-60000",
                    theme,
                )),
            ];
            frame.render_widget(Paragraph::new(lines), inner);
        }
        Modal::ConfirmReset { yes_selected } => {
            let popup_area = popup(area, 60, 30);
            let inner = popup_block(frame, popup_area, "Reset configuration", theme);
            let yes = if *yes_selected {
                Span::styled("[ Yes ]", widgets::selected_style(theme))
            } else {
                Span::styled("[ Yes ]", Style::default().fg(theme.fg))
            };
            let no = if !*yes_selected {
                Span::styled("[ No ]", widgets::selected_style(theme))
            } else {
                Span::styled("[ No ]", Style::default().fg(theme.fg))
            };
            let lines = vec![
                Line::from(Span::styled(
                    "Reset every setting to its default value?",
                    Style::default().fg(theme.warn),
                )),
                Line::from(""),
                Line::from(vec![yes, Span::raw("  "), no]),
                Line::from(""),
                Line::from(widgets::dim(
                    "←→ choose · Enter confirm · Esc cancel",
                    theme,
                )),
            ];
            frame.render_widget(Paragraph::new(lines), inner);
        }
    }
}
