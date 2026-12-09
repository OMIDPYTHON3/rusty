//! Application state: owns the visible snapshot, per-widget caches,
//! histories, settings navigation and persisted configuration.

pub mod keys;
pub mod settings;
pub mod state;

use crate::collect::{disk, gpu, network, processes::ProcessInfo, LogLevel, LogMsg, Snapshot};
use crate::config::{self, Config, LoadedConfig, SharedConfig, WidgetId};
use crate::ping::PingState;
use crate::theme::{self, Theme};
use crate::util;
use state::{
    DetailRow, Histories, ListState, LogEntry, Modal, ProcessState, SettingsState, StorageState,
    Tab, WidgetData,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LOG_CAP: usize = 500;

pub struct App {
    pub config: Config,
    shared: SharedConfig,
    pub config_path: PathBuf,
    pub state_dir: PathBuf,
    pub theme: Theme,
    pub tab: Tab,
    pub snapshot: Option<Snapshot>,
    pub widgets: HashMap<WidgetId, WidgetData>,
    widget_seen: HashMap<WidgetId, Instant>,
    pub histories: Histories,
    pub logs: VecDeque<LogEntry>,
    pub frozen: bool,
    pub quit: bool,
    pub help: bool,
    pub toast: Option<(String, Instant)>,
    pub needs_redraw: bool,
    pub overview_selected: usize,
    pub processes: ProcessState,
    pub storage: StorageState,
    pub network: ListState,
    pub hardware_scroll: usize,
    pub logs_scroll: usize,
    pub settings: SettingsState,
    pub modal: Option<Modal>,
    pub want_processes: Arc<AtomicBool>,
    pub force_refresh: Arc<AtomicBool>,
}

impl App {
    pub fn new(
        loaded: LoadedConfig,
        shared: SharedConfig,
        config_path: PathBuf,
        state_dir: PathBuf,
    ) -> Self {
        let theme = theme::get(&loaded.config.general.theme);
        let tab = load_session_tab(&state_dir);
        let mut app = Self {
            config: loaded.config,
            shared,
            config_path,
            state_dir,
            theme,
            tab,
            snapshot: None,
            widgets: HashMap::new(),
            widget_seen: HashMap::new(),
            histories: Histories::default(),
            logs: VecDeque::new(),
            frozen: false,
            quit: false,
            help: false,
            toast: None,
            needs_redraw: true,
            overview_selected: 0,
            processes: ProcessState::default(),
            storage: StorageState::default(),
            network: ListState::default(),
            hardware_scroll: 0,
            logs_scroll: 0,
            settings: SettingsState::default(),
            modal: None,
            want_processes: Arc::new(AtomicBool::new(false)),
            force_refresh: Arc::new(AtomicBool::new(false)),
        };
        for note in loaded.notes {
            let level = if note.contains("error") || note.contains("invalid") {
                LogLevel::Warn
            } else {
                LogLevel::Info
            };
            app.push_log(level, "config", note);
        }
        app
    }

    pub fn push_log(&mut self, level: LogLevel, source: &str, message: impl Into<String>) {
        self.logs.push_back(LogEntry {
            time: util::clock_now(),
            level,
            source: source.to_string(),
            message: message.into(),
        });
        while self.logs.len() > LOG_CAP {
            self.logs.pop_front();
        }
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
        self.needs_redraw = true;
    }

    pub fn tick(&mut self) {
        self.want_processes
            .store(self.tab == Tab::Processes, Ordering::Relaxed);
        if let Some((_, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(3) {
                self.toast = None;
                self.needs_redraw = true;
            }
        }
    }

    /// Fold a fresh sample into the caches. Each dashboard widget is gated by
    /// its own refresh interval, so a 5 s widget does not repaint at 250 ms.
    pub fn ingest(&mut self, snap: Snapshot) {
        if self.frozen {
            return;
        }
        let now = Instant::now();
        let cap = self.config.general.history_points;
        for widget in WidgetId::ALL {
            if !self.config.widget_enabled(widget) {
                continue;
            }
            let interval = Duration::from_millis(self.config.refresh_for(widget));
            let due = self
                .widget_seen
                .get(&widget)
                .map_or(true, |seen| now.duration_since(*seen) >= interval);
            if !due {
                continue;
            }
            self.widget_seen.insert(widget, now);
            let data = match widget {
                WidgetId::Cpu => WidgetData::Cpu(snap.cpu.clone()),
                WidgetId::Gpu => WidgetData::Gpu(snap.gpus.clone()),
                WidgetId::Memory => WidgetData::Memory(snap.memory.clone()),
                WidgetId::Network => WidgetData::Network(snap.network.clone()),
                WidgetId::Disk => WidgetData::Disk(snap.disks.clone(), snap.mounts.clone()),
            };
            match &data {
                WidgetData::Cpu(cpu) => self.histories.cpu.push(cpu.util, cap),
                WidgetData::Gpu(gpus) => {
                    if let Some(g) = gpu::select(gpus, &self.config.widgets.gpu.device) {
                        if let Some(u) = g.util {
                            self.histories.gpu.push(u, cap);
                        }
                    }
                }
                WidgetData::Memory(mem) => self.histories.mem.push(mem.used_pct(), cap),
                WidgetData::Network(ifaces) => {
                    if let Some(iface) =
                        network::select(ifaces, &self.config.widgets.network.device)
                    {
                        self.histories.net_rx.push(iface.rx_rate, cap);
                        self.histories.net_tx.push(iface.tx_rate, cap);
                    }
                }
                WidgetData::Disk(devs, mounts) => {
                    if let Some(dev) = disk::select(devs, &self.config.widgets.disk.device) {
                        if let Some(v) = dev.read_bps {
                            self.histories.disk_read.push(v, cap);
                        }
                        if let Some(v) = dev.write_bps {
                            self.histories.disk_write.push(v, cap);
                        }
                    }
                    let _ = mounts;
                }
            }
            self.widgets.insert(widget, data);
        }

        for LogMsg {
            level,
            source,
            message,
        } in &snap.logs
        {
            self.push_log(*level, source, message.clone());
        }
        self.snapshot = Some(snap);
        self.needs_redraw = true;
    }

    pub fn widget_data(&self, widget: WidgetId) -> Option<&WidgetData> {
        self.widgets.get(&widget)
    }

    pub fn enabled_widgets(&self) -> Vec<WidgetId> {
        self.config
            .dashboard
            .order
            .iter()
            .copied()
            .filter(|w| self.config.widget_enabled(*w))
            .collect()
    }

    pub fn selected_widget(&self) -> Option<WidgetId> {
        let enabled = self.enabled_widgets();
        enabled
            .get(self.overview_selected.min(enabled.len().saturating_sub(1)))
            .copied()
    }

    pub fn ping(&self) -> Option<&PingState> {
        self.snapshot.as_ref().map(|s| &s.ping)
    }

    pub fn processes_for_display(&self) -> Vec<&ProcessInfo> {
        let filter = self.processes.filter.to_ascii_lowercase();
        self.snapshot
            .as_ref()
            .map(|s| {
                s.processes
                    .iter()
                    .filter(|p| {
                        filter.is_empty()
                            || p.name.to_ascii_lowercase().contains(&filter)
                            || p.pid.to_string().contains(&filter)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Device names offered by the settings device picker.
    pub fn device_options(&self, widget: WidgetId) -> Vec<String> {
        let mut out = vec!["auto".to_string()];
        if let Some(snap) = &self.snapshot {
            match widget {
                WidgetId::Gpu => out.extend(snap.gpus.iter().map(|g| g.model.clone())),
                WidgetId::Network => out.extend(snap.network.iter().map(|n| n.name.clone())),
                WidgetId::Disk => out.extend(snap.disks.iter().map(|d| d.name.clone())),
                _ => {}
            }
        }
        out.retain(|o| o != "auto");
        out.sort();
        out.dedup();
        out.insert(0, "auto".to_string());
        out
    }

    pub fn detail_rows(&self, widget: WidgetId) -> Vec<DetailRow> {
        settings::detail_rows(widget)
    }

    pub fn persist(&mut self) {
        if let Ok(mut guard) = self.shared.write() {
            *guard = self.config.clone();
        }
        if let Err(err) = config::save(&self.config_path, &self.config) {
            self.push_log(
                LogLevel::Error,
                "config",
                format!("could not save {}: {err}", self.config_path.display()),
            );
        }
    }

    pub fn cycle_theme(&mut self) {
        let next = theme::next(&self.config.general.theme).to_string();
        self.config.general.theme = next.clone();
        self.theme = theme::get(&next);
        self.persist();
        self.toast(format!("Theme: {next}"));
    }

    pub fn toggle_freeze(&mut self) {
        self.frozen = !self.frozen;
        self.toast(if self.frozen { "Frozen" } else { "Live" });
    }

    pub fn request_refresh(&mut self) {
        self.force_refresh.store(true, Ordering::Relaxed);
        self.toast("Refreshing");
    }

    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.needs_redraw = true;
        }
    }

    pub fn next_tab(&mut self) {
        let i = (self.tab.index() + 1) % Tab::ALL.len();
        self.set_tab(Tab::from_index(i));
    }

    pub fn prev_tab(&mut self) {
        let i = (self.tab.index() + Tab::ALL.len() - 1) % Tab::ALL.len();
        self.set_tab(Tab::from_index(i));
    }

    pub fn save_session(&self) {
        let _ = std::fs::create_dir_all(&self.state_dir);
        let text = format!("last_tab = \"{}\"\n", self.tab.state_name());
        let _ = std::fs::write(self.state_dir.join("session.toml"), text);
    }

    pub fn reset_config(&mut self) {
        self.config = Config::default();
        self.theme = theme::get(&self.config.general.theme);
        self.persist();
        self.settings = SettingsState::default();
        self.overview_selected = 0;
        self.toast("Configuration reset to defaults");
        self.push_log(LogLevel::Info, "config", "configuration reset to defaults");
    }
}

fn load_session_tab(dir: &Path) -> Tab {
    std::fs::read_to_string(dir.join("session.toml"))
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                line.strip_prefix("last_tab")
                    .and_then(|rest| rest.split_once('='))
                    .map(|(_, v)| v.trim().trim_matches('"').to_string())
            })
        })
        .and_then(|name| Tab::from_state_name(&name))
        .unwrap_or(Tab::Overview)
}
