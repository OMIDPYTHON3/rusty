//! Hardware page: detected devices, sensor inventory and metric availability.
//! Missing interfaces are explicitly reported as unavailable rather than
//! invented.

use crate::app::App;
use crate::ui::widgets;
use crate::util;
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
            Line::from(" Hardware ").style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let lines = build_lines(app);
    let max_scroll = lines.len().saturating_sub(inner.height as usize);
    let scroll = app.hardware_scroll.min(max_scroll) as u16;
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}

fn build_lines(app: &App) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let Some(snap) = &app.snapshot else {
        lines.push(Line::from(widgets::dim(
            "Waiting for the first sample…",
            theme,
        )));
        return lines;
    };

    let cpu = &snap.cpu;
    lines.push(widgets::section("System", theme));
    lines.push(widgets::kv("Host      : ", util::hostname(), theme));
    lines.push(widgets::kv("Distro    : ", util::distro_name(), theme));
    lines.push(widgets::kv("Kernel    : ", util::kernel_release(), theme));
    lines.push(widgets::kv("Arch      : ", cpu.info.arch.clone(), theme));
    lines.push(Line::from(""));

    lines.push(widgets::section("CPU", theme));
    lines.push(widgets::kv("Vendor    : ", cpu.info.vendor.clone(), theme));
    lines.push(widgets::kv("Model     : ", cpu.info.model.clone(), theme));
    lines.push(widgets::kv("Arch      : ", cpu.info.arch.clone(), theme));
    lines.push(widgets::kv(
        "Cores     : ",
        cpu.info.cores.to_string(),
        theme,
    ));
    lines.push(widgets::kv(
        "Sockets   : ",
        cpu.info.sockets.to_string(),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "Max freq  : ",
        cpu.info.max_freq_mhz.map(util::format_mhz),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "Cache     : ",
        cpu.info.cache_kb.map(|kb| format!("{kb} KiB")),
        theme,
    ));
    lines.push(widgets::kv(
        "Util      : ",
        format!("{:.1}%", cpu.util),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "Frequency : ",
        cpu.freq_mhz.map(util::format_mhz),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "Temp      : ",
        cpu.temp_c.map(|t| format!("{t:.1} °C")),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "Voltage   : ",
        cpu.voltage_v.map(|v| format!("{v:.2} V")),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "Power     : ",
        cpu.power_w.map(|w| format!("{w:.1} W")),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "PL1       : ",
        cpu.pl1_w.map(|w| format!("{w:.1} W")),
        theme,
    ));
    lines.push(widgets::kv_opt(
        "PL2       : ",
        cpu.pl2_w.map(|w| format!("{w:.1} W")),
        theme,
    ));
    let mark = |ok: bool| if ok { "yes" } else { "N/A" };
    lines.push(Line::from(vec![
        Span::styled("Sensors   : ", Style::default().fg(theme.fg)),
        Span::styled(
            format!(
                "freq {}  temp {}  power {}  voltage {}  PL1/PL2 {}",
                mark(cpu.freq_mhz.is_some()),
                mark(cpu.temp_c.is_some()),
                mark(cpu.power_w.is_some()),
                mark(cpu.voltage_v.is_some()),
                mark(cpu.pl1_w.is_some() || cpu.pl2_w.is_some()),
            ),
            Style::default().fg(theme.accent),
        ),
    ]));
    if !cpu.per_core.is_empty() {
        let per: Vec<String> = cpu
            .per_core
            .iter()
            .enumerate()
            .map(|(i, v)| format!("C{i}:{v:.0}%"))
            .collect();
        lines.push(widgets::kv("Per-core  : ", per.join("  "), theme));
    }
    lines.push(Line::from(""));

    lines.push(widgets::section("GPU", theme));
    if snap.gpus.is_empty() {
        lines.push(Line::from(widgets::dim(
            "No DRM GPU detected (or /sys/class/drm is not readable).",
            theme,
        )));
    }
    for gpu in &snap.gpus {
        lines.push(Line::from(Span::styled(
            gpu.display_name(),
            Style::default()
                .fg(theme.accent2)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(widgets::kv("Driver    : ", gpu.driver.clone(), theme));
        lines.push(widgets::kv_opt(
            "Util      : ",
            gpu.util.map(|v| format!("{v:.0}%")),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "Temp      : ",
            gpu.temp_c.map(|v| format!("{v:.0} °C")),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "Power     : ",
            gpu.power_w.map(|v| format!("{v:.1} W")),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "Clock     : ",
            gpu.clock_mhz.map(util::format_mhz),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "Voltage   : ",
            gpu.voltage_v.map(|v| format!("{v:.2} V")),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "VRAM      : ",
            gpu.vram_total.map(|t| {
                format!(
                    "{} used / {} free of {} ({:.0}%)",
                    util::format_bytes(gpu.vram_used.unwrap_or(0)),
                    util::format_bytes(gpu.vram_available().unwrap_or(0)),
                    util::format_bytes(t),
                    gpu.vram_pct().unwrap_or(0.0)
                )
            }),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "Fan       : ",
            gpu.fan_rpm.map(|v| format!("{v} RPM")),
            theme,
        ));
        let mut avail = Vec::new();
        if gpu.util.is_some() {
            avail.push("util");
        }
        if gpu.temp_c.is_some() {
            avail.push("temp");
        }
        if gpu.power_w.is_some() {
            avail.push("power");
        }
        if gpu.clock_mhz.is_some() {
            avail.push("clock");
        }
        if gpu.voltage_v.is_some() {
            avail.push("voltage");
        }
        if gpu.vram_total.is_some() {
            avail.push("vram");
        }
        lines.push(widgets::kv(
            "Metrics   : ",
            if avail.is_empty() {
                "none readable (driver exposes no metrics)".to_string()
            } else {
                avail.join(", ")
            },
            theme,
        ));
    }
    lines.push(Line::from(""));

    lines.push(widgets::section("Memory", theme));
    lines.push(widgets::kv(
        "RAM total : ",
        util::format_bytes(snap.memory.total),
        theme,
    ));
    lines.push(widgets::kv(
        "Available : ",
        util::format_bytes(snap.memory.available),
        theme,
    ));
    lines.push(widgets::kv(
        "Free      : ",
        util::format_bytes(snap.memory.free),
        theme,
    ));
    lines.push(widgets::kv(
        "Buff/cache: ",
        util::format_bytes(snap.memory.buffers + snap.memory.cached),
        theme,
    ));
    lines.push(widgets::kv(
        "Swap free : ",
        util::format_bytes(snap.memory.swap_free),
        theme,
    ));
    lines.push(widgets::kv(
        "Swap      : ",
        format!(
            "{} used / {} total",
            util::format_bytes(snap.memory.swap_used),
            util::format_bytes(snap.memory.swap_total)
        ),
        theme,
    ));
    lines.push(Line::from(""));

    lines.push(widgets::section("Network", theme));
    if snap.network.is_empty() {
        lines.push(Line::from(widgets::dim(
            "No network interfaces visible (/proc/net/dev not readable).",
            theme,
        )));
    }
    for iface in &snap.network {
        lines.push(Line::from(Span::styled(
            iface.name.clone(),
            Style::default()
                .fg(theme.accent2)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(widgets::kv(
            "State     : ",
            format!(
                "{} ({}, carrier {}, MTU {})",
                iface.state,
                iface.kind(),
                match iface.carrier {
                    Some(true) => "up",
                    Some(false) => "down",
                    None => "unknown",
                },
                iface
                    .mtu
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "N/A".into()),
            ),
            theme,
        ));
        lines.push(widgets::kv_opt(
            "Speed     : ",
            iface.speed_mbps.map(|s| format!("{s} Mb/s")),
            theme,
        ));
        lines.push(widgets::kv_opt("MAC       : ", iface.mac.clone(), theme));
        lines.push(widgets::kv(
            "Counters  : ",
            format!(
                "RX {}  TX {}",
                util::format_bytes(iface.rx_bytes),
                util::format_bytes(iface.tx_bytes)
            ),
            theme,
        ));
    }
    lines.push(Line::from(""));

    lines.push(widgets::section("Storage", theme));
    if snap.disks.is_empty() {
        lines.push(Line::from(widgets::dim(
            "No block devices visible (/sys/block not readable).",
            theme,
        )));
    }
    for disk in &snap.disks {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<14}", disk.name),
                Style::default()
                    .fg(theme.accent2)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    "{:<22}",
                    widgets::truncate(disk.model.as_deref().unwrap_or("-"), 22)
                ),
                Style::default().fg(theme.dim),
            ),
            Span::styled(
                format!("{:<14}", disk.kind.label()),
                Style::default().fg(theme.fg),
            ),
            Span::styled(
                format!("{:<10}", util::format_bytes(disk.size_bytes)),
                Style::default().fg(theme.fg),
            ),
            Span::styled(
                widgets::temp_text(disk.temp_c),
                Style::default().fg(if disk.temp_c.is_some() {
                    theme.warn
                } else {
                    theme.dim
                }),
            ),
        ]));
    }
    for mount in &snap.mounts {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<24}", widgets::truncate(&mount.mountpoint, 24)),
                Style::default().fg(theme.fg),
            ),
            Span::styled(
                format!("{:<10}", mount.fstype),
                Style::default().fg(theme.dim),
            ),
            Span::styled(
                format!(
                    "{} / {} ({:.0}%)",
                    util::format_bytes(mount.used),
                    util::format_bytes(mount.total),
                    mount.pct
                ),
                Style::default().fg(theme.accent2),
            ),
        ]));
    }
    lines.push(Line::from(""));

    lines.push(widgets::section(
        &format!(
            "Sensors (hwmon) · {} chips · {} readings",
            snap.sensors.chips.len(),
            snap.sensors.all_readings()
        ),
        theme,
    ));
    if snap.sensors.chips.is_empty() {
        lines.push(Line::from(widgets::dim(
            "No hwmon sensors exposed by this kernel.",
            theme,
        )));
    }
    for chip in &snap.sensors.chips {
        lines.push(Line::from(vec![
            Span::styled(
                chip.name.clone(),
                Style::default()
                    .fg(theme.accent2)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {}", widgets::truncate(&chip.path, 44)),
                Style::default().fg(theme.dim),
            ),
        ]));
        for reading in &chip.readings {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {:<18}", widgets::truncate(&reading.label, 18)),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    format!("{:>10.2} {}", reading.value, reading.unit),
                    Style::default().fg(theme.accent),
                ),
                Span::styled(
                    format!("  {}", reading.kind.label()),
                    Style::default().fg(theme.dim),
                ),
            ]));
        }
    }
    lines.push(Line::from(""));

    lines.push(widgets::section(
        &format!("Thermal zones · {}", snap.sensors.thermal.len()),
        theme,
    ));
    for zone in &snap.sensors.thermal {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<24}", widgets::truncate(&zone.name, 24)),
                Style::default().fg(theme.fg),
            ),
            Span::styled(
                widgets::temp_text(zone.temp_c),
                Style::default().fg(theme.accent),
            ),
        ]));
    }
    if snap.sensors.thermal.is_empty() {
        lines.push(Line::from(widgets::dim("No thermal zones exposed.", theme)));
    }
    lines.push(Line::from(""));

    lines.push(widgets::section("Powercap / RAPL", theme));
    if snap.sensors.powercap.is_empty() {
        lines.push(Line::from(widgets::dim(
            "No powercap zones exposed.",
            theme,
        )));
    }
    for zone in &snap.sensors.powercap {
        lines.push(Line::from(Span::styled(
            zone.name.clone(),
            Style::default()
                .fg(theme.accent2)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(match zone.energy_uj {
            Some(e) => widgets::kv(
                "  Energy counter : ",
                format!("{:.1} J", e as f64 / 1e6),
                theme,
            ),
            None => Line::from(vec![
                Span::styled("  Energy counter : ", Style::default().fg(theme.fg)),
                Span::styled(
                    "N/A (unreadable; may require permissions)",
                    Style::default().fg(theme.dim),
                ),
            ]),
        });
        for c in &zone.constraints {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {:<18}", widgets::truncate(&c.name, 18)),
                    Style::default().fg(theme.fg),
                ),
                Span::styled(
                    format!(
                        "limit {}  max {}",
                        c.limit_w
                            .map(|v| format!("{v:.1} W"))
                            .unwrap_or_else(|| "N/A".into()),
                        c.max_w
                            .map(|v| format!("{v:.1} W"))
                            .unwrap_or_else(|| "N/A".into())
                    ),
                    Style::default().fg(theme.accent),
                ),
            ]));
        }
    }
    lines
}
