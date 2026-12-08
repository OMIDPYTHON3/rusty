//! Configuration: defaults, TOML persistence under the XDG config directory,
//! validation and safe atomic updates.

use crate::util;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Configuration shared between the UI thread and the sampler thread.
pub type SharedConfig = Arc<RwLock<Config>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum WidgetId {
    Cpu,
    Gpu,
    Memory,
    Network,
    Disk,
}

impl WidgetId {
    pub const ALL: [WidgetId; 5] = [
        WidgetId::Cpu,
        WidgetId::Gpu,
        WidgetId::Memory,
        WidgetId::Network,
        WidgetId::Disk,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WidgetId::Cpu => "CPU",
            WidgetId::Gpu => "GPU",
            WidgetId::Memory => "Memory",
            WidgetId::Network => "Network",
            WidgetId::Disk => "Disk",
        }
    }
}

impl fmt::Display for WidgetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            WidgetId::Cpu => "CPU",
            WidgetId::Gpu => "GPU",
            WidgetId::Memory => "Memory",
            WidgetId::Network => "Network",
            WidgetId::Disk => "Disk",
        })
    }
}

#[derive(Debug, Clone)]
pub struct MetricDef {
    pub id: &'static str,
    pub label: &'static str,
}

pub const CPU_METRICS: &[MetricDef] = &[
    MetricDef {
        id: "util",
        label: "Utilization",
    },
    MetricDef {
        id: "voltage",
        label: "Voltage",
    },
    MetricDef {
        id: "power",
        label: "Power",
    },
    MetricDef {
        id: "freq",
        label: "Frequency",
    },
    MetricDef {
        id: "pl1",
        label: "PL1 limit",
    },
    MetricDef {
        id: "pl2",
        label: "PL2 limit",
    },
    MetricDef {
        id: "temp",
        label: "Temperature",
    },
    MetricDef {
        id: "load",
        label: "Load average",
    },
    MetricDef {
        id: "cores",
        label: "Per-core load",
    },
    MetricDef {
        id: "graph",
        label: "History graph",
    },
];

pub const GPU_METRICS: &[MetricDef] = &[
    MetricDef {
        id: "util",
        label: "Utilization",
    },
    MetricDef {
        id: "voltage",
        label: "Voltage",
    },
    MetricDef {
        id: "clock",
        label: "Clock",
    },
    MetricDef {
        id: "power",
        label: "Power",
    },
    MetricDef {
        id: "temp",
        label: "Temperature",
    },
    MetricDef {
        id: "vram",
        label: "VRAM",
    },
    MetricDef {
        id: "graph",
        label: "History graph",
    },
];

pub const MEMORY_METRICS: &[MetricDef] = &[
    MetricDef {
        id: "ram",
        label: "RAM",
    },
    MetricDef {
        id: "swap",
        label: "Swap",
    },
];

pub const NETWORK_METRICS: &[MetricDef] = &[
    MetricDef {
        id: "down",
        label: "Download",
    },
    MetricDef {
        id: "up",
        label: "Upload",
    },
    MetricDef {
        id: "totals",
        label: "Totals",
    },
    MetricDef {
        id: "ping",
        label: "Ping latency",
    },
    MetricDef {
        id: "loss",
        label: "Packet loss",
    },
    MetricDef {
        id: "status",
        label: "Connection status",
    },
    MetricDef {
        id: "graph",
        label: "History graph",
    },
];

pub const DISK_METRICS: &[MetricDef] = &[
    MetricDef {
        id: "io",
        label: "Read/write speed",
    },
    MetricDef {
        id: "iops",
        label: "IOPS",
    },
    MetricDef {
        id: "space",
        label: "Space usage",
    },
    MetricDef {
        id: "temp",
        label: "Temperature",
    },
    MetricDef {
        id: "graph",
        label: "History graph",
    },
];

pub fn metrics_for(widget: WidgetId) -> &'static [MetricDef] {
    match widget {
        WidgetId::Cpu => CPU_METRICS,
        WidgetId::Gpu => GPU_METRICS,
        WidgetId::Memory => MEMORY_METRICS,
        WidgetId::Network => NETWORK_METRICS,
        WidgetId::Disk => DISK_METRICS,
    }
}

fn default_metrics(widget: WidgetId) -> Vec<String> {
    metrics_for(widget)
        .iter()
        .map(|m| m.id.to_string())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub refresh_ms: u64,
    pub theme: String,
    pub ping_host: String,
    pub ping_port: u16,
    pub history_points: usize,
    pub show_footer: bool,
    pub compact: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            refresh_ms: 1000,
            theme: "strata".to_string(),
            ping_host: "8.8.8.8".to_string(),
            ping_port: 53,
            history_points: 80,
            show_footer: true,
            compact: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DashboardConfig {
    pub order: Vec<WidgetId>,
}

impl Default for DashboardConfig {
    fn default() -> Self {
        Self {
            order: WidgetId::ALL.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetConfig {
    pub enabled: bool,
    pub refresh_ms: u64,
    /// "auto" or a device name detected at runtime.
    pub device: String,
    pub metrics: Vec<String>,
    pub compact: bool,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            refresh_ms: 0, // 0 = follow the global refresh interval
            device: "auto".to_string(),
            metrics: Vec::new(),
            compact: false,
        }
    }
}

impl WidgetConfig {
    fn with_defaults(widget: WidgetId) -> Self {
        Self {
            metrics: default_metrics(widget),
            ..Self::default()
        }
    }

    pub fn metric_enabled(&self, id: &str) -> bool {
        self.metrics.iter().any(|m| m == id)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    pub cpu: WidgetConfig,
    pub gpu: WidgetConfig,
    pub memory: WidgetConfig,
    pub network: WidgetConfig,
    pub disk: WidgetConfig,
}

impl WidgetsConfig {
    pub fn get(&self, id: WidgetId) -> &WidgetConfig {
        match id {
            WidgetId::Cpu => &self.cpu,
            WidgetId::Gpu => &self.gpu,
            WidgetId::Memory => &self.memory,
            WidgetId::Network => &self.network,
            WidgetId::Disk => &self.disk,
        }
    }

    pub fn get_mut(&mut self, id: WidgetId) -> &mut WidgetConfig {
        match id {
            WidgetId::Cpu => &mut self.cpu,
            WidgetId::Gpu => &mut self.gpu,
            WidgetId::Memory => &mut self.memory,
            WidgetId::Network => &mut self.network,
            WidgetId::Disk => &mut self.disk,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub dashboard: DashboardConfig,
    pub widgets: WidgetsConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            dashboard: DashboardConfig::default(),
            widgets: WidgetsConfig {
                cpu: WidgetConfig::with_defaults(WidgetId::Cpu),
                gpu: WidgetConfig::with_defaults(WidgetId::Gpu),
                memory: WidgetConfig::with_defaults(WidgetId::Memory),
                network: WidgetConfig::with_defaults(WidgetId::Network),
                disk: WidgetConfig::with_defaults(WidgetId::Disk),
            },
        }
    }
}

impl Config {
    /// Clamp and repair values that could break the UI, keeping the user's
    /// intent where possible. Returns human-readable notes about repairs.
    pub fn validate(&mut self) -> Vec<String> {
        let mut notes = Vec::new();
        if !(250..=60_000).contains(&self.general.refresh_ms) {
            let old = self.general.refresh_ms;
            self.general.refresh_ms = self.general.refresh_ms.clamp(250, 60_000);
            notes.push(format!(
                "refresh_ms {old} clamped to {}",
                self.general.refresh_ms
            ));
        }
        if !(10..=600).contains(&self.general.history_points) {
            self.general.history_points = self.general.history_points.clamp(10, 600);
            notes.push("history_points clamped to 10..600".to_string());
        }
        if self.general.ping_host.trim().is_empty() {
            self.general.ping_host = "8.8.8.8".to_string();
            notes.push("ping_host was empty, reset to 8.8.8.8".to_string());
        }
        if self.general.ping_port == 0 {
            self.general.ping_port = 53;
        }
        if !crate::theme::THEME_NAMES.contains(&self.general.theme.as_str()) {
            notes.push(format!(
                "unknown theme '{}', using strata",
                self.general.theme
            ));
            self.general.theme = "strata".to_string();
        }

        // Dashboard order: keep known widgets, drop duplicates, append missing.
        let mut order: Vec<WidgetId> = Vec::new();
        for id in self.dashboard.order.drain(..) {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        for id in WidgetId::ALL {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        self.dashboard.order = order;

        for id in WidgetId::ALL {
            let cfg = self.widgets.get_mut(id);
            if cfg.refresh_ms != 0 && !(250..=60_000).contains(&cfg.refresh_ms) {
                cfg.refresh_ms = cfg.refresh_ms.clamp(250, 60_000);
                notes.push(format!("{id} refresh interval clamped"));
            }
            if cfg.device.trim().is_empty() {
                cfg.device = "auto".to_string();
            }
            // Keep only metrics that exist for this widget, preserving order.
            let known = metrics_for(id);
            let mut seen: Vec<String> = Vec::new();
            for m in cfg.metrics.drain(..) {
                if known.iter().any(|d| d.id == m) && !seen.contains(&m) {
                    seen.push(m);
                }
            }
            cfg.metrics = seen;
        }
        notes
    }

    pub fn refresh_for(&self, widget: WidgetId) -> u64 {
        let own = self.widgets.get(widget).refresh_ms;
        if own == 0 {
            self.general.refresh_ms
        } else {
            own
        }
    }

    pub fn widget_enabled(&self, widget: WidgetId) -> bool {
        self.widgets.get(widget).enabled
    }
}

pub fn default_config_path() -> PathBuf {
    util::config_dir().join("config.toml")
}

pub struct LoadedConfig {
    pub config: Config,
    pub notes: Vec<String>,
}

/// Load config, creating it with defaults when absent. A corrupt file is
/// preserved as config.toml.invalid and replaced with defaults.
pub fn load_or_create(path: &PathBuf) -> LoadedConfig {
    let mut notes = Vec::new();
    let mut created = false;
    let config = match fs::read_to_string(path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(cfg) => cfg,
            Err(err) => {
                notes.push(format!("config parse error: {err}"));
                let backup = path.with_extension("toml.invalid");
                let _ = fs::rename(path, &backup);
                notes.push(format!("invalid file preserved at {}", backup.display()));
                created = true;
                Config::default()
            }
        },
        Err(_) => {
            created = true;
            Config::default()
        }
    };
    let mut config = config;
    notes.extend(config.validate());
    if created {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Err(err) = save(path, &config) {
            notes.push(format!("could not write default config: {err}"));
        } else {
            notes.push(format!(
                "default configuration created at {}",
                path.display()
            ));
        }
    }
    LoadedConfig { config, notes }
}

/// Atomic save: write a sibling temp file, then rename over the target.
pub fn save(path: &PathBuf, config: &Config) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = toml::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Reset the persisted configuration to defaults.
pub fn reset(path: &PathBuf) -> std::io::Result<Config> {
    let config = Config::default();
    save(path, &config)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrips_through_toml() {
        let cfg = Config::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.general.refresh_ms, cfg.general.refresh_ms);
        assert_eq!(back.dashboard.order, cfg.dashboard.order);
        assert!(back.widgets.cpu.metric_enabled("util"));
    }

    #[test]
    fn validation_clamps_and_deduplicates() {
        let mut cfg = Config::default();
        cfg.general.refresh_ms = 1;
        cfg.general.history_points = 5;
        cfg.general.theme = "nope".into();
        cfg.dashboard.order = vec![WidgetId::Cpu, WidgetId::Cpu];
        cfg.widgets.cpu.metrics = vec!["util".into(), "bogus".into(), "util".into()];
        let notes = cfg.validate();
        assert!(!notes.is_empty());
        assert_eq!(cfg.general.refresh_ms, 250);
        assert_eq!(cfg.general.history_points, 10);
        assert_eq!(cfg.general.theme, "strata");
        assert_eq!(cfg.dashboard.order.len(), 5);
        assert_eq!(cfg.widgets.cpu.metrics, vec!["util"]);
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let cfg: Config = toml::from_str("[general]\nrefresh_ms = 500\n").unwrap();
        assert_eq!(cfg.general.refresh_ms, 500);
        assert_eq!(cfg.general.ping_host, "8.8.8.8");
        assert!(cfg.widgets.memory.enabled);
    }

    #[test]
    fn widget_refresh_falls_back_to_global() {
        let mut cfg = Config::default();
        cfg.general.refresh_ms = 1000;
        cfg.widgets.cpu.refresh_ms = 0;
        cfg.widgets.gpu.refresh_ms = 2500;
        assert_eq!(cfg.refresh_for(WidgetId::Cpu), 1000);
        assert_eq!(cfg.refresh_for(WidgetId::Gpu), 2500);
    }
}
