//! Rendering: frame chrome, tab pages and reusable terminal widgets.

pub mod hardware;
pub mod help;
pub mod logs;
pub mod network;
pub mod overview;
pub mod processes;
pub mod settings;
pub mod storage;
pub mod widgets;

use crate::app::state::Tab;
use crate::app::App;
use crate::theme::Theme;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.bg).fg(theme.fg)),
        area,
    );

    if area.width < 40 || area.height < 8 {
        let msg = Paragraph::new(vec![
            Line::styled(
                "Strata Monitor",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Line::from(""),
            Line::from(format!(
                "Terminal too small: {}x{}",
                area.width, area.height
            )),
            Line::styled("Minimum: 40x8", Style::default().fg(theme.dim)),
        ])
        .alignment(ratatui::layout::Alignment::Center);
        frame.render_widget(msg, area);
        return;
    }

    let outer = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .title(
            Line::from(" Strata Monitor ")
                .style(
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )
                .centered(),
        )
        .style(Style::default().bg(theme.bg));
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let footer_h = if app.config.general.show_footer { 1 } else { 0 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(3),
            Constraint::Length(footer_h),
        ])
        .split(inner);

    draw_header(frame, app, chunks[0]);
    match app.tab {
        Tab::Overview => overview::draw(frame, app, chunks[1]),
        Tab::Processes => processes::draw(frame, app, chunks[1]),
        Tab::Hardware => hardware::draw(frame, app, chunks[1]),
        Tab::Storage => storage::draw(frame, app, chunks[1]),
        Tab::Network => network::draw(frame, app, chunks[1]),
        Tab::Logs => logs::draw(frame, app, chunks[1]),
        Tab::Settings => settings::draw(frame, app, chunks[1]),
    }
    if footer_h > 0 {
        draw_footer(frame, app, chunks[2]);
    }

    if app.help {
        help::draw(frame, app, area);
    }
    if let Some(modal) = &app.modal {
        settings::draw_modal(frame, app, modal, area);
    }
    draw_toast(frame, app, area, footer_h);
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let host = crate::util::hostname();
    let distro = crate::util::distro_name();
    let left = format!(" {host} - {distro}");
    let cpu = app
        .cpu_util()
        .map(|v| format!("{v:.0}%"))
        .unwrap_or_else(|| "--".to_string());
    let (status, mode) = if app.frozen {
        ("● Frozen", "[FROZEN]")
    } else {
        ("● Live", "[LIVE]")
    };
    let stale = !app.frozen
        && app
            .snapshot
            .as_ref()
            .map(|s| s.taken.elapsed().as_secs_f64() > 5.0)
            .unwrap_or(false);
    let stale_tag = if stale { " STALE" } else { "" };
    let right_plain = format!("{status} · {cpu} {mode}{stale_tag} ");
    let right_len = right_plain.chars().count() as u16 + 1;

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(right_len)])
        .split(rows[0]);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("▌", Style::default().fg(theme.accent)),
            Span::styled(
                left,
                Style::default()
                    .fg(theme.accent2)
                    .add_modifier(Modifier::BOLD),
            ),
        ])),
        top[0],
    );
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                status,
                Style::default()
                    .fg(if app.frozen { theme.warn } else { theme.ok })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" · {cpu} "), Style::default().fg(theme.fg)),
            Span::styled(mode, Style::default().fg(theme.accent)),
            Span::styled(stale_tag, Style::default().fg(theme.warn)),
        ])),
        top[1],
    );

    let mut spans: Vec<Span> = Vec::new();
    for (i, tab) in Tab::ALL.iter().enumerate() {
        let active = app.tab == *tab;
        let text = if active {
            format!("[{} {}]", i + 1, tab.title())
        } else {
            format!(" {} {} ", i + 1, tab.title())
        };
        let style = if active {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(theme.dim)
        };
        spans.push(Span::styled(text, style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), rows[1]);
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let hints = match app.tab {
        Tab::Overview => "1-7 views · ↑↓ widget · Space show/hide · Enter settings · f freeze · r refresh · t theme · ? help · q quit",
        Tab::Processes => "↑↓ select · PgUp/PgDn · / filter · Esc clear · Tab section · ? help · q quit",
        Tab::Hardware => "↑↓ scroll · PgUp/PgDn · Home/End · Tab section · ? help · q quit",
        Tab::Storage => "←→ pane · ↑↓ select · Enter bind to widget · Tab section · ? help · q quit",
        Tab::Network => "↑↓ interface · Enter bind to widget · Tab section · ? help · q quit",
        Tab::Logs => "↑↓ scroll · PgUp/PgDn · c clear · Tab section · ? help · q quit",
        Tab::Settings => "Space toggle · Enter edit · a add · Del remove · Shift+↑↓ move · ←→ pane · R reset · Tab section · q quit",
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" ", Style::default()),
            Span::styled(hints, Style::default().fg(theme.dim)),
        ])),
        area,
    );
}

fn draw_toast(frame: &mut Frame, app: &App, area: Rect, footer_h: u16) {
    let Some((msg, _)) = &app.toast else { return };
    let width = (msg.chars().count() as u16 + 4).min(area.width.saturating_sub(2));
    if width < 6 || area.height < footer_h + 4 {
        return;
    }
    let rect = Rect {
        x: area.right().saturating_sub(width + 2),
        y: area.bottom().saturating_sub(footer_h + 3),
        width,
        height: 1,
    };
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {} ", widgets::truncate(msg, width as usize - 2)),
            Style::default()
                .bg(app.theme.accent)
                .fg(app.theme.bg)
                .add_modifier(Modifier::BOLD),
        ))),
        rect,
    );
}

/// Shared centered popup helper.
pub fn popup(area: Rect, pct_x: u16, pct_y: u16) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - pct_y) / 2),
            Constraint::Percentage(pct_y),
            Constraint::Percentage((100 - pct_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - pct_x) / 2),
            Constraint::Percentage(pct_x),
            Constraint::Percentage((100 - pct_x) / 2),
        ])
        .split(vertical[1])[1]
}

/// Popup frame with a title, clearing the area behind it.
pub fn popup_block(frame: &mut Frame, area: Rect, title: &str, theme: &Theme) -> Rect {
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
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

/// Render a wrapped paragraph filling the area.
pub fn message(frame: &mut Frame, area: Rect, text: &str, color: Color, theme: &Theme) {
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(color))
            .wrap(Wrap { trim: true })
            .block(Block::default().style(Style::default().bg(theme.bg))),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::state::{Modal, Tab};
    use crate::collect::Collector;
    use crate::config::{Config, LoadedConfig, WidgetId};
    use crate::ping::PingState;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::sync::{Arc, RwLock};

    fn test_app() -> App {
        let config = Config::default();
        let shared = Arc::new(RwLock::new(config.clone()));
        let loaded = LoadedConfig {
            config,
            notes: vec![],
        };
        let unique = format!(
            "strata-ui-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let mut app = App::new(loaded, shared, dir.join("config.toml"), dir.join("state"));
        let mut collector = Collector::new();
        let snap = collector.sample(true, PingState::default());
        app.ingest(snap);
        app
    }

    fn render(app: &App, width: u16, height: u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn every_page_renders_at_multiple_sizes() {
        let mut app = test_app();
        for (w, h) in [(40u16, 8u16), (80, 24), (100, 30), (120, 40), (200, 50)] {
            for tab in Tab::ALL {
                app.tab = tab;
                render(&app, w, h);
            }
        }
    }

    #[test]
    fn overlays_render() {
        let mut app = test_app();
        app.help = true;
        render(&app, 100, 30);
        app.help = false;
        app.modal = Some(Modal::Device {
            widget: WidgetId::Gpu,
            selected: 0,
            options: vec!["auto".into(), "GPU".into()],
        });
        render(&app, 100, 30);
        app.modal = Some(Modal::AddMetric {
            widget: WidgetId::Cpu,
            selected: 0,
        });
        render(&app, 100, 30);
        app.modal = Some(Modal::RefreshEdit {
            widget: WidgetId::Cpu,
            buffer: "1000".into(),
        });
        render(&app, 100, 30);
        app.modal = Some(Modal::ConfirmReset { yes_selected: true });
        render(&app, 100, 30);
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let app = test_app();
        render(&app, 20, 5);
        render(&app, 1, 1);
    }

    #[test]
    fn keyboard_flow_customizes_settings() {
        let mut app = test_app();
        app.on_key(key(KeyCode::Char('7')));
        assert_eq!(app.tab, Tab::Settings);
        app.on_key(key(KeyCode::Enter));
        // CPU rows: Refresh, Compact, then metrics.
        app.on_key(key(KeyCode::Down));
        let before = app.config.widgets.cpu.compact;
        app.on_key(key(KeyCode::Char(' ')));
        assert_ne!(app.config.widgets.cpu.compact, before);
        app.on_key(key(KeyCode::Down));
        let metrics = app.config.widgets.cpu.metrics.len();
        app.on_key(key(KeyCode::Delete));
        assert_eq!(app.config.widgets.cpu.metrics.len(), metrics - 1);
        app.on_key(key(KeyCode::Char('a')));
        assert!(app.modal.is_some());
        app.on_key(key(KeyCode::Enter));
        assert_eq!(app.config.widgets.cpu.metrics.len(), metrics);
        render(&app, 100, 30);
    }

    #[test]
    fn process_filter_accepts_typing() {
        let mut app = test_app();
        app.on_key(key(KeyCode::Char('2')));
        app.on_key(key(KeyCode::Char('/')));
        for c in "ss".chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
        app.on_key(key(KeyCode::Enter));
        assert_eq!(app.processes.filter, "ss");
        render(&app, 100, 30);
    }
}
