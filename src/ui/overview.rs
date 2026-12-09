//! Overview dashboard: responsive two-column panels with per-widget refresh
//! gating, matching the Rusty reference layout.

use crate::app::state::WidgetData;
use crate::app::App;
use crate::collect::{
    cpu::CpuSnapshot, disk, disk::DiskDevice, disk::MountInfo, gpu, gpu::GpuSnapshot,
    memory::MemorySnapshot, network, network::NetInterface,
};
use crate::config::WidgetId;
use crate::theme::{self, Theme};
use crate::ui::widgets;
use crate::util;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

struct Row {
    widgets: Vec<(usize, WidgetId)>,
    height: u16,
}

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let enabled = app.enabled_widgets();
    if enabled.is_empty() {
        crate::ui::message(
            frame,
            area,
            "All dashboard widgets are hidden.\nPress 7 for Settings, then Space to re-enable a widget.",
            app.theme.warn,
            &app.theme,
        );
        return;
    }
    let status_h = u16::from(area.height >= 5);
    let content = Rect {
        height: area.height.saturating_sub(status_h),
        ..area
    };
    let wide = area.width >= 100;
    let col_width = if wide {
        (area.width.saturating_sub(1)) / 2
    } else {
        area.width
    };
    let mut rows: Vec<Row> = Vec::new();
    let mut index = 0usize;
    if wide {
        while index < enabled.len() {
            let pair: Vec<WidgetId> = enabled[index..(index + 2).min(enabled.len())].to_vec();
            let height = pair
                .iter()
                .map(|w| widget_height(app, *w, col_width))
                .max()
                .unwrap_or(3);
            rows.push(Row {
                widgets: pair
                    .iter()
                    .enumerate()
                    .map(|(j, w)| (index + j, *w))
                    .collect(),
                height,
            });
            index += 2;
        }
    } else {
        for widget in &enabled {
            rows.push(Row {
                widgets: vec![(index, *widget)],
                height: widget_height(app, *widget, col_width),
            });
            index += 1;
        }
    }

    let selected = app.overview_selected.min(enabled.len().saturating_sub(1));
    let selected_row = if wide { selected / 2 } else { selected };

    // Stretch rows to use the full content height when there is room.
    let total: u16 = rows.iter().map(|r| r.height).sum();
    if total < content.height && !rows.is_empty() {
        let extra = content.height - total;
        let per = extra / rows.len() as u16;
        let mut remainder = extra % rows.len() as u16;
        for row in &mut rows {
            row.height += per;
            if remainder > 0 {
                row.height += 1;
                remainder -= 1;
            }
        }
    }

    let mut start = selected_row.min(rows.len().saturating_sub(1));
    let mut used = rows.get(start).map(|r| r.height).unwrap_or(0);
    while start > 0 && used + rows[start - 1].height <= content.height {
        start -= 1;
        used += rows[start].height;
    }

    let mut y = content.y;
    for row in rows.iter().skip(start) {
        if y >= content.bottom() {
            break;
        }
        let height = row.height.min(content.bottom() - y);
        let row_area = Rect {
            x: content.x,
            y,
            width: content.width,
            height,
        };
        if wide {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(50),
                    Constraint::Length(1),
                    Constraint::Percentage(50),
                ])
                .split(row_area);
            for (slot, (idx, widget)) in row.widgets.iter().enumerate() {
                let target = if slot == 0 { cols[0] } else { cols[2] };
                draw_widget(frame, app, *widget, target, *idx == selected);
            }
        } else if let Some((idx, widget)) = row.widgets.first() {
            draw_widget(frame, app, *widget, row_area, *idx == selected);
        }
        y += height;
    }

    if status_h > 0 {
        draw_status(
            frame,
            app,
            Rect {
                y: area.bottom() - 1,
                height: 1,
                ..area
            },
        );
    }
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let (uptime, load, temp) = match &app.snapshot {
        Some(s) => (
            if s.uptime_secs == 0 {
                "N/A".to_string()
            } else {
                util::format_duration(s.uptime_secs)
            },
            format!("{:.2} {:.2} {:.2}", s.load.0, s.load.1, s.load.2),
            widgets::temp_text(s.sensors.max_temp()),
        ),
        None => ("--:--:--".to_string(), "N/A".to_string(), "N/A".to_string()),
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!(" Uptime: {uptime}  "),
                Style::default().fg(theme.dim),
            ),
            Span::styled("│ ", Style::default().fg(theme.border)),
            Span::styled(format!("Load: {load}  "), Style::default().fg(theme.dim)),
            Span::styled("│ ", Style::default().fg(theme.border)),
            Span::styled(format!("Temp: {temp} "), Style::default().fg(theme.dim)),
        ]))
        .alignment(ratatui::layout::Alignment::Right),
        area,
    );
}

fn compact_for(app: &App, widget: WidgetId) -> bool {
    app.config.general.compact || app.config.widgets.get(widget).compact
}

fn widget_height(app: &App, widget: WidgetId, width: u16) -> u16 {
    let cfg = app.config.widgets.get(widget);
    let compact = compact_for(app, widget);
    let inner_w = width.saturating_sub(2) as usize;
    let mut left: usize = cfg
        .metrics
        .iter()
        .filter(|m| !(compact && m.as_str() == "graph"))
        .map(|m| metric_line_count(widget, m, compact))
        .sum();
    let cores = if widget == WidgetId::Cpu && cfg.metric_enabled("cores") {
        match app.widget_data(WidgetId::Cpu) {
            Some(WidgetData::Cpu(c)) => c.per_core.len().min(16),
            _ => 0,
        }
    } else {
        0
    };
    let split = widget == WidgetId::Cpu && cores > 0 && inner_w >= 48;
    if cores > 0 && !split {
        left += cores;
    }
    let lines = if split { left.max(cores) } else { left };
    (lines as u16 + 2).clamp(3, 20)
}

/// Rows a metric occupies inside its panel. Multi-line metrics draw a value
/// line plus a meter.
fn metric_line_count(widget: WidgetId, metric: &str, compact: bool) -> usize {
    match (widget, metric) {
        (WidgetId::Gpu, "vram")
        | (WidgetId::Memory, "ram")
        | (WidgetId::Memory, "swap")
        | (WidgetId::Disk, "space") => {
            if compact {
                1
            } else {
                2
            }
        }
        (WidgetId::Cpu, "cores") => 0,
        _ => 1,
    }
}

fn draw_widget(frame: &mut Frame, app: &App, widget: WidgetId, area: Rect, focused: bool) {
    if area.height < 3 {
        return;
    }
    match widget {
        WidgetId::Cpu => draw_cpu(frame, app, area, focused),
        WidgetId::Gpu => draw_gpu(frame, app, area, focused),
        WidgetId::Memory => draw_memory(frame, app, area, focused),
        WidgetId::Network => draw_network(frame, app, area, focused),
        WidgetId::Disk => draw_disk(frame, app, area, focused),
    }
}

fn data_cpu(app: &App) -> Option<&CpuSnapshot> {
    match app.widget_data(WidgetId::Cpu) {
        Some(WidgetData::Cpu(c)) => Some(c),
        _ => None,
    }
}

fn data_gpus(app: &App) -> Option<&Vec<GpuSnapshot>> {
    match app.widget_data(WidgetId::Gpu) {
        Some(WidgetData::Gpu(g)) => Some(g),
        _ => None,
    }
}

fn data_memory(app: &App) -> Option<&MemorySnapshot> {
    match app.widget_data(WidgetId::Memory) {
        Some(WidgetData::Memory(m)) => Some(m),
        _ => None,
    }
}

fn data_network(app: &App) -> Option<&Vec<NetInterface>> {
    match app.widget_data(WidgetId::Network) {
        Some(WidgetData::Network(n)) => Some(n),
        _ => None,
    }
}

fn data_disks(app: &App) -> Option<(&Vec<DiskDevice>, &Vec<MountInfo>)> {
    match app.widget_data(WidgetId::Disk) {
        Some(WidgetData::Disk(d, m)) => Some((d, m)),
        _ => None,
    }
}

fn draw_cpu(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let theme = &app.theme;
    let cfg = &app.config.widgets.cpu;
    let compact = compact_for(app, WidgetId::Cpu);
    let inner = widgets::panel(frame, area, "CPU", theme, focused);
    let data = data_cpu(app);
    let split = cfg.metric_enabled("cores") && inner.width >= 48;
    let (left_area, right_area) = if split {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(inner);
        (cols[0], Some(cols[1]))
    } else {
        (inner, None)
    };
    let bar_w = (left_area.width as usize).saturating_sub(20).max(1);
    let mut lines: Vec<Line<'static>> = Vec::new();
    for metric in &cfg.metrics {
        match metric.as_str() {
            "util" => {
                let (pct, ratio, color) = match data {
                    Some(c) => (
                        format!("{:.1}%", c.util),
                        c.util / 100.0,
                        theme::load_color(theme, c.util),
                    ),
                    None => ("N/A".to_string(), 0.0, theme.dim),
                };
                lines.push(widgets::meter("Util: ", &pct, ratio, bar_w, theme, color));
            }
            "voltage" => lines.push(widgets::kv_opt(
                "V:     ",
                data.and_then(|c| c.voltage_v).map(|v| format!("{v:.2} V")),
                theme,
            )),
            "power" => lines.push(widgets::kv_opt(
                "W:     ",
                data.and_then(|c| c.power_w).map(|v| format!("{v:.1} W")),
                theme,
            )),
            "freq" => lines.push(widgets::kv_opt(
                "Frq:   ",
                data.and_then(|c| c.freq_mhz).map(util::format_mhz),
                theme,
            )),
            "pl1" => lines.push(widgets::kv_opt(
                "PL1:   ",
                data.and_then(|c| c.pl1_w).map(|v| format!("{v:.0} W")),
                theme,
            )),
            "pl2" => lines.push(widgets::kv_opt(
                "PL2:   ",
                data.and_then(|c| c.pl2_w).map(|v| format!("{v:.0} W")),
                theme,
            )),
            "temp" => lines.push(widgets::kv_opt(
                "Temp:  ",
                data.and_then(|c| c.temp_c).map(|t| format!("{t:.0} °C")),
                theme,
            )),
            "load" => lines.push(widgets::kv_opt(
                "Load:  ",
                app.snapshot
                    .as_ref()
                    .map(|s| format!("{:.2} {:.2} {:.2}", s.load.0, s.load.1, s.load.2)),
                theme,
            )),
            "graph" if !compact => lines.push(widgets::history_graph(
                app.histories.cpu.data(),
                left_area.width as usize,
                100.0,
                theme,
            )),
            _ => {}
        }
    }
    if cfg.metric_enabled("cores") && !split {
        if let Some(cores) = data.map(|c| c.per_core.as_slice()) {
            lines.extend(core_lines(cores, left_area.width as usize, theme));
        }
    }
    frame.render_widget(Paragraph::new(lines), left_area);
    if let Some(right) = right_area {
        let cores = data.map(|c| c.per_core.as_slice()).unwrap_or(&[]);
        frame.render_widget(
            Paragraph::new(core_lines(cores, right.width as usize, theme)),
            right,
        );
    }
}

fn core_lines(cores: &[f64], width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let bar_w = width.saturating_sub(11).max(3);
    let max_lines = 16.min(cores.len());
    for (i, pct) in cores.iter().take(max_lines).enumerate() {
        let mut spans = vec![Span::styled(
            format!("C{i:<2} "),
            Style::default().fg(theme.fg),
        )];
        spans.extend(widgets::bar(
            *pct / 100.0,
            bar_w,
            theme::load_color(theme, *pct),
            theme,
        ));
        spans.push(Span::styled(
            format!(" {pct:>3.0}%"),
            Style::default().fg(theme.fg),
        ));
        out.push(Line::from(spans));
    }
    if cores.len() > max_lines {
        out.push(Line::from(widgets::dim(
            format!("+{} more cores", cores.len() - max_lines),
            theme,
        )));
    }
    out
}

fn draw_gpu(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let theme = &app.theme;
    let cfg = &app.config.widgets.gpu;
    let compact = compact_for(app, WidgetId::Gpu);
    let gpus = data_gpus(app);
    let gpu = gpus.and_then(|g| gpu::select(g, &cfg.device));
    let title = match gpu {
        Some(g) => format!("GPU · {}", g.vendor),
        None => "GPU · none detected".to_string(),
    };
    let inner = widgets::panel(frame, area, &title, theme, focused);
    let bar_w = (inner.width as usize).saturating_sub(22).max(1);
    let mut lines = Vec::new();
    for metric in &cfg.metrics {
        match metric.as_str() {
            "util" => {
                let (text, ratio, color) = match gpu.and_then(|g| g.util) {
                    Some(u) => (format!("{u:.0}%"), u / 100.0, theme::load_color(theme, u)),
                    None => ("N/A".to_string(), 0.0, theme.dim),
                };
                lines.push(widgets::meter("Util: ", &text, ratio, bar_w, theme, color));
            }
            "voltage" => lines.push(widgets::kv_opt(
                "V:     ",
                gpu.and_then(|g| g.voltage_v).map(|v| format!("{v:.2} V")),
                theme,
            )),
            "clock" => lines.push(widgets::kv_opt(
                "Clk:   ",
                gpu.and_then(|g| g.clock_mhz).map(util::format_mhz),
                theme,
            )),
            "power" => lines.push(widgets::kv_opt(
                "W:     ",
                gpu.and_then(|g| g.power_w).map(|v| format!("{v:.1} W")),
                theme,
            )),
            "temp" => lines.push(widgets::kv_opt(
                "Temp:  ",
                gpu.and_then(|g| g.temp_c).map(|t| format!("{t:.0} °C")),
                theme,
            )),
            "vram" => {
                let (text, ratio) = match gpu {
                    Some(g) => match (g.vram_used, g.vram_total) {
                        (Some(used), Some(total)) => (
                            format!(
                                "{} / {} ({:.0}%)",
                                util::format_bytes(used),
                                util::format_bytes(total),
                                util::percent(used, total)
                            ),
                            util::ratio(used, total),
                        ),
                        _ => ("N/A".to_string(), 0.0),
                    },
                    None => ("N/A".to_string(), 0.0),
                };
                lines.push(Line::from(vec![
                    Span::styled("VRAM:  ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
                if !compact {
                    let mut bar_spans = vec![Span::raw("       ")];
                    bar_spans.extend(widgets::bar(ratio, bar_w, theme.accent2, theme));
                    lines.push(Line::from(bar_spans));
                }
            }
            "graph" if !compact => {
                let max = widgets::auto_max(app.histories.gpu.data()).max(1.0);
                lines.push(widgets::history_graph(
                    app.histories.gpu.data(),
                    inner.width as usize,
                    if app.histories.gpu.data().is_empty() {
                        100.0
                    } else {
                        max
                    },
                    theme,
                ));
            }
            _ => {}
        }
    }
    if gpus.is_none() {
        lines.insert(0, Line::from(widgets::dim("No DRM GPU detected", theme)));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_memory(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let theme = &app.theme;
    let cfg = &app.config.widgets.memory;
    let compact = compact_for(app, WidgetId::Memory);
    let inner = widgets::panel(frame, area, "Memory", theme, focused);
    let mem = data_memory(app);
    let bar_w = (inner.width as usize).saturating_sub(1).max(1);
    let mut lines = Vec::new();
    for metric in &cfg.metrics {
        match metric.as_str() {
            "ram" => {
                let (text, ratio) = match mem {
                    Some(m) => (
                        format!(
                            "{} / {} ({:.0}%) · {} avail",
                            util::format_bytes(m.used),
                            util::format_bytes(m.total),
                            m.used_pct(),
                            util::format_bytes(m.available)
                        ),
                        util::ratio(m.used, m.total),
                    ),
                    None => ("N/A".to_string(), 0.0),
                };
                lines.push(Line::from(vec![
                    Span::styled("RAM:   ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
                if !compact {
                    let mut spans = vec![Span::raw("       ")];
                    spans.extend(widgets::bar(
                        ratio,
                        bar_w,
                        theme::load_color(theme, ratio * 100.0),
                        theme,
                    ));
                    lines.push(Line::from(spans));
                }
            }
            "swap" => {
                let (text, ratio) = match mem {
                    Some(m) => (
                        format!(
                            "{} / {} ({:.0}%)",
                            util::format_bytes(m.swap_used),
                            util::format_bytes(m.swap_total),
                            m.swap_pct()
                        ),
                        util::ratio(m.swap_used, m.swap_total),
                    ),
                    None => ("N/A".to_string(), 0.0),
                };
                lines.push(Line::from(vec![
                    Span::styled("Swap:  ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
                if !compact {
                    let mut spans = vec![Span::raw("       ")];
                    spans.extend(widgets::bar(ratio, bar_w, theme.accent, theme));
                    lines.push(Line::from(spans));
                }
            }
            _ => {}
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_network(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let theme = &app.theme;
    let cfg = &app.config.widgets.network;
    let compact = compact_for(app, WidgetId::Network);
    let ifaces = data_network(app);
    let iface = ifaces.and_then(|i| network::select(i, &cfg.device));
    let title = match iface {
        Some(i) => format!("Network · {}", i.name),
        None => "Network · none".to_string(),
    };
    let inner = widgets::panel(frame, area, &title, theme, focused);
    let ping = app.ping();
    let mut lines = Vec::new();
    for metric in &cfg.metrics {
        match metric.as_str() {
            "down" => lines.push(Line::from(vec![
                Span::styled("↓ ", Style::default().fg(theme.accent)),
                Span::styled(
                    iface
                        .map(|i| util::format_rate(i.rx_rate))
                        .unwrap_or_else(|| "N/A".to_string()),
                    Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
                ),
            ])),
            "up" => lines.push(Line::from(vec![
                Span::styled("↑ ", Style::default().fg(theme.accent2)),
                Span::styled(
                    iface
                        .map(|i| util::format_rate(i.tx_rate))
                        .unwrap_or_else(|| "N/A".to_string()),
                    Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
                ),
            ])),
            "totals" => lines.push(Line::from(vec![
                Span::styled("Σ ", Style::default().fg(theme.dim)),
                Span::styled(
                    iface
                        .map(|i| {
                            format!(
                                "↓ {}  ↑ {}",
                                util::format_bytes(i.rx_bytes),
                                util::format_bytes(i.tx_bytes)
                            )
                        })
                        .unwrap_or_else(|| "N/A".to_string()),
                    Style::default().fg(theme.accent2),
                ),
            ])),
            "ping" => {
                let target = ping
                    .map(|p| p.target.clone())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| app.config.general.ping_host.clone());
                let text = match ping.and_then(|p| p.latency_ms) {
                    Some(ms) => format!("{ms:.1} ms ({target})"),
                    None => format!("N/A ({target})"),
                };
                lines.push(Line::from(vec![
                    Span::styled("Ping:  ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
            }
            "loss" => {
                let text = ping
                    .map(|p| format!("{:.0}% ({}/{})", p.loss_pct, p.received, p.sent))
                    .unwrap_or_else(|| "N/A".to_string());
                lines.push(Line::from(vec![
                    Span::styled("Loss:  ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
            }
            "status" => {
                let text = match iface {
                    Some(i) => {
                        let speed = i
                            .speed_mbps
                            .map(|s| format!(" · {s} Mb/s"))
                            .unwrap_or_default();
                        format!(
                            "{} · {}{}",
                            i.state,
                            ping.map(|p| if p.connected {
                                "reachable"
                            } else {
                                "unreachable"
                            })
                            .unwrap_or("unknown"),
                            speed
                        )
                    }
                    None => "N/A".to_string(),
                };
                lines.push(Line::from(vec![
                    Span::styled("State: ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
            }
            "graph" if !compact => {
                let half = (inner.width as usize).saturating_sub(4) / 2;
                let rx_max = widgets::auto_max(app.histories.net_rx.data());
                let tx_max = widgets::auto_max(app.histories.net_tx.data());
                lines.push(Line::from(vec![
                    Span::styled("↓", Style::default().fg(theme.accent)),
                    widgets::history_span(app.histories.net_rx.data(), half, rx_max, theme.accent),
                    Span::styled("↑", Style::default().fg(theme.accent2)),
                    widgets::history_span(app.histories.net_tx.data(), half, tx_max, theme.accent2),
                ]));
            }
            _ => {}
        }
    }
    if ifaces.map(|i| i.is_empty()).unwrap_or(true) {
        lines.insert(
            0,
            Line::from(widgets::dim("No network interfaces visible", theme)),
        );
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_disk(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let theme = &app.theme;
    let cfg = &app.config.widgets.disk;
    let compact = compact_for(app, WidgetId::Disk);
    let disks = data_disks(app);
    let dev = disks.and_then(|(d, _)| disk::select(d, &cfg.device));
    let mounts = disks.map(|(_, m)| m.as_slice()).unwrap_or(&[]);
    let title = match dev {
        Some(d) => format!("Disk · {} ({})", d.name, d.kind.label()),
        None => "Disk · none".to_string(),
    };
    let inner = widgets::panel(frame, area, &title, theme, focused);
    let bar_w = (inner.width as usize).saturating_sub(1).max(1);
    let mut lines = Vec::new();
    for metric in &cfg.metrics {
        match metric.as_str() {
            "io" => lines.push(Line::from(vec![
                Span::styled("IO:    ", Style::default().fg(theme.fg)),
                Span::styled(
                    dev.map(|d| {
                        format!(
                            "{} R  {} W",
                            d.read_bps
                                .map(util::format_rate)
                                .unwrap_or_else(|| "N/A".into()),
                            d.write_bps
                                .map(util::format_rate)
                                .unwrap_or_else(|| "N/A".into())
                        )
                    })
                    .unwrap_or_else(|| "N/A".to_string()),
                    Style::default().fg(theme.accent2),
                ),
            ])),
            "iops" => lines.push(Line::from(vec![
                Span::styled("IOPS:  ", Style::default().fg(theme.fg)),
                Span::styled(
                    dev.map(|d| {
                        format!(
                            "{} R  {} W",
                            d.read_iops
                                .map(|v| format!("{v:.1}"))
                                .unwrap_or_else(|| "N/A".into()),
                            d.write_iops
                                .map(|v| format!("{v:.1}"))
                                .unwrap_or_else(|| "N/A".into())
                        )
                    })
                    .unwrap_or_else(|| "N/A".to_string()),
                    Style::default().fg(theme.accent2),
                ),
            ])),
            "space" => {
                let mnt = disk::space_for(dev, mounts);
                let text = match mnt {
                    Some(m) => format!(
                        "{} / {} ({:.0}%) · {}",
                        util::format_bytes(m.used),
                        util::format_bytes(m.total),
                        m.pct,
                        m.mountpoint
                    ),
                    None => "N/A".to_string(),
                };
                let ratio = mnt.map(|m| m.pct / 100.0).unwrap_or(0.0);
                lines.push(Line::from(vec![
                    Span::styled("Space: ", Style::default().fg(theme.fg)),
                    Span::styled(text, Style::default().fg(theme.accent2)),
                ]));
                if !compact {
                    let mut spans = vec![Span::raw("       ")];
                    spans.extend(widgets::bar(
                        ratio,
                        bar_w,
                        theme::load_color(theme, ratio * 100.0),
                        theme,
                    ));
                    lines.push(Line::from(spans));
                }
            }
            "temp" => lines.push(widgets::kv_opt(
                "Temp:  ",
                dev.and_then(|d| d.temp_c).map(|t| format!("{t:.0} °C")),
                theme,
            )),
            "graph" if !compact => {
                let half = (inner.width as usize).saturating_sub(4) / 2;
                let r_max = widgets::auto_max(app.histories.disk_read.data());
                let w_max = widgets::auto_max(app.histories.disk_write.data());
                lines.push(Line::from(vec![
                    Span::styled("R", Style::default().fg(theme.accent)),
                    widgets::history_span(
                        app.histories.disk_read.data(),
                        half,
                        r_max,
                        theme.accent,
                    ),
                    Span::styled("W", Style::default().fg(theme.accent2)),
                    widgets::history_span(
                        app.histories.disk_write.data(),
                        half,
                        w_max,
                        theme.accent2,
                    ),
                ]));
            }
            _ => {}
        }
    }
    if disks.map(|(d, _)| d.is_empty()).unwrap_or(true) {
        lines.insert(
            0,
            Line::from(widgets::dim("No block devices visible", theme)),
        );
    }
    frame.render_widget(Paragraph::new(lines), inner);
}
