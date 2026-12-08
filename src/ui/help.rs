//! Full keyboard reference overlay.

use crate::app::App;
use crate::ui::widgets;
use crate::ui::{popup, popup_block};
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

fn row(key: &str, desc: &str, theme: &crate::theme::Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("  {:<18}", key),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(desc.to_string(), Style::default().fg(theme.fg)),
    ])
}

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let popup_area = popup(area, 80, 88);
    let inner = popup_block(frame, popup_area, "Keyboard shortcuts", theme);
    let lines = vec![
        widgets::section("Global", theme),
        row("q / Ctrl+C", "Quit", theme),
        row("?", "Toggle this help", theme),
        row("t", "Cycle theme (persisted)", theme),
        row("f", "Freeze / resume updates", theme),
        row("r", "Refresh immediately", theme),
        row("Tab / Shift+Tab", "Next / previous section", theme),
        row("1 … 7", "Jump to a section", theme),
        Line::from(""),
        widgets::section("Navigation", theme),
        row("↑ ↓ / k j", "Move selection or scroll", theme),
        row("PgUp / PgDn", "Page", theme),
        row("Home / End", "First / last", theme),
        row("Enter", "Activate / edit", theme),
        row("Space", "Toggle", theme),
        row("Esc", "Back / clear filter / close", theme),
        Line::from(""),
        widgets::section("Overview", theme),
        row("Space / Del", "Show or hide the selected widget", theme),
        row("Enter", "Open the selected widget in Settings", theme),
        Line::from(""),
        widgets::section("Processes", theme),
        row("/", "Start filtering", theme),
        row("Esc", "Clear the filter", theme),
        Line::from(""),
        widgets::section("Storage & Network", theme),
        row("← →", "Switch pane (Storage)", theme),
        row("Enter", "Bind the selection to the widget", theme),
        Line::from(""),
        widgets::section("Settings", theme),
        row("Space", "Enable / disable a metric or widget", theme),
        row("Enter", "Edit interval / choose device", theme),
        row("a", "Add a metric", theme),
        row("Delete", "Remove a metric / reset a device", theme),
        row("Shift+↑ ↓", "Reorder widget or metric", theme),
        row("R", "Reset configuration to defaults", theme),
        Line::from(""),
        Line::from(Span::styled(
            "Press ?, q or Esc to close",
            Style::default().fg(theme.dim),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Left), inner);
}
