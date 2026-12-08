//! UI-facing state types kept separate from the collectors.

use crate::collect::{
    cpu::CpuSnapshot, disk::DiskDevice, disk::MountInfo, gpu::GpuSnapshot, memory::MemorySnapshot,
    network::NetInterface, LogLevel,
};
use crate::config::WidgetId;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Processes,
    Hardware,
    Storage,
    Network,
    Logs,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Overview,
        Tab::Processes,
        Tab::Hardware,
        Tab::Storage,
        Tab::Network,
        Tab::Logs,
        Tab::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Processes => "Processes",
            Tab::Hardware => "Hardware",
            Tab::Storage => "Storage",
            Tab::Network => "Network",
            Tab::Logs => "Logs",
            Tab::Settings => "Settings",
        }
    }

    pub fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Tab {
        Tab::ALL[i.min(Tab::ALL.len() - 1)]
    }

    /// Stable name used by the session state file.
    pub fn state_name(self) -> &'static str {
        match self {
            Tab::Overview => "overview",
            Tab::Processes => "processes",
            Tab::Hardware => "hardware",
            Tab::Storage => "storage",
            Tab::Network => "network",
            Tab::Logs => "logs",
            Tab::Settings => "settings",
        }
    }

    pub fn from_state_name(name: &str) -> Option<Tab> {
        Tab::ALL.iter().copied().find(|t| t.state_name() == name)
    }
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub time: String,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct History {
    data: VecDeque<f64>,
}

impl History {
    pub fn push(&mut self, value: f64, cap: usize) {
        if !value.is_finite() {
            return;
        }
        self.data.push_back(value);
        while self.data.len() > cap.max(1) {
            self.data.pop_front();
        }
    }

    pub fn data(&self) -> &VecDeque<f64> {
        &self.data
    }
}

#[derive(Clone, Debug, Default)]
pub struct Histories {
    pub cpu: History,
    pub gpu: History,
    pub mem: History,
    pub net_rx: History,
    pub net_tx: History,
    pub disk_read: History,
    pub disk_write: History,
}

/// Per-widget cached data, refreshed at the widget's own interval.
#[derive(Clone)]
pub enum WidgetData {
    Cpu(CpuSnapshot),
    Gpu(Vec<GpuSnapshot>),
    Memory(MemorySnapshot),
    Network(Vec<NetInterface>),
    Disk(Vec<DiskDevice>, Vec<MountInfo>),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ListState {
    pub selected: usize,
    pub offset: usize,
}

impl ListState {
    pub fn clamp(&mut self, len: usize, visible: usize) {
        if len == 0 {
            self.selected = 0;
            self.offset = 0;
            return;
        }
        self.selected = self.selected.min(len - 1);
        let visible = visible.max(1);
        if self.selected < self.offset {
            self.offset = self.selected;
        }
        if self.selected >= self.offset + visible {
            self.offset = self.selected + 1 - visible;
        }
        let max_offset = len.saturating_sub(visible);
        self.offset = self.offset.min(max_offset);
    }

    pub fn down(&mut self, len: usize) {
        if len > 0 {
            self.selected = (self.selected + 1).min(len - 1);
        }
    }

    pub fn up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn page_down(&mut self, len: usize, step: usize) {
        if len > 0 {
            self.selected = (self.selected + step).min(len - 1);
        }
    }

    pub fn page_up(&mut self, step: usize) {
        self.selected = self.selected.saturating_sub(step);
    }

    pub fn home(&mut self) {
        self.selected = 0;
        self.offset = 0;
    }

    pub fn end(&mut self, len: usize) {
        self.selected = len.saturating_sub(1);
    }
}

#[derive(Default)]
pub struct ProcessState {
    pub list: ListState,
    pub filter: String,
    pub filtering: bool,
}

#[derive(Default)]
pub struct StorageState {
    /// 0 = block devices, 1 = filesystems.
    pub focus: usize,
    pub devices: ListState,
    pub mounts: ListState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsPane {
    #[default]
    Widgets,
    Details,
}

#[derive(Default)]
pub struct SettingsState {
    pub focus: SettingsPane,
    pub widget_sel: usize,
    pub detail_sel: usize,
}

/// One navigable row in the widget details pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailRow {
    Refresh,
    Device,
    Compact,
    Metric(String),
}

#[derive(Clone, Debug)]
pub enum Modal {
    AddMetric {
        widget: WidgetId,
        selected: usize,
    },
    Device {
        widget: WidgetId,
        selected: usize,
        options: Vec<String>,
    },
    RefreshEdit {
        widget: WidgetId,
        buffer: String,
    },
    ConfirmReset {
        yes_selected: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_capped_and_ignores_nan() {
        let mut h = History::default();
        for i in 0..10 {
            h.push(i as f64, 5);
        }
        h.push(f64::NAN, 5);
        assert_eq!(h.data().len(), 5);
        assert_eq!(h.data().back().copied(), Some(9.0));
    }

    #[test]
    fn list_state_keeps_selection_visible() {
        let mut s = ListState::default();
        s.clamp(100, 10);
        for _ in 0..25 {
            s.down(100);
        }
        s.clamp(100, 10);
        assert_eq!(s.selected, 25);
        assert!(s.offset <= s.selected && s.selected < s.offset + 10);
        s.end(100);
        s.clamp(100, 10);
        assert_eq!(s.selected, 99);
        assert_eq!(s.offset, 90);
        s.home();
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn tabs_roundtrip_state_names() {
        for tab in Tab::ALL {
            assert_eq!(Tab::from_state_name(tab.state_name()), Some(tab));
        }
        assert_eq!(Tab::from_state_name("bogus"), None);
    }
}
