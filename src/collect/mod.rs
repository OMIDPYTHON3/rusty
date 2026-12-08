//! Data collection from Linux kernel interfaces. Each submodule is
//! independent and returns `Option` values for metrics the kernel or the
//! hardware does not expose; the UI renders those as `N/A`.

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod processes;
pub mod sensors;

use crate::ping::PingState;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct LogMsg {
    pub level: LogLevel,
    pub source: &'static str,
    pub message: String,
}

impl LogMsg {
    pub fn info(source: &'static str, message: impl Into<String>) -> Self {
        Self {
            level: LogLevel::Info,
            source,
            message: message.into(),
        }
    }

    pub fn warn(source: &'static str, message: impl Into<String>) -> Self {
        Self {
            level: LogLevel::Warn,
            source,
            message: message.into(),
        }
    }

    pub fn error(source: &'static str, message: impl Into<String>) -> Self {
        Self {
            level: LogLevel::Error,
            source,
            message: message.into(),
        }
    }
}

/// One complete sample of the machine.
#[derive(Clone)]
pub struct Snapshot {
    pub taken: Instant,
    pub cpu: cpu::CpuSnapshot,
    pub gpus: Vec<gpu::GpuSnapshot>,
    pub memory: memory::MemorySnapshot,
    pub network: Vec<network::NetInterface>,
    pub disks: Vec<disk::DiskDevice>,
    pub mounts: Vec<disk::MountInfo>,
    pub sensors: sensors::SensorsSnapshot,
    pub processes: std::sync::Arc<Vec<processes::ProcessInfo>>,
    pub uptime_secs: u64,
    pub load: (f64, f64, f64),
    pub ping: PingState,
    pub logs: Vec<LogMsg>,
}

/// Owns all stateful collectors. One instance lives in the sampler thread.
pub struct Collector {
    cpu: cpu::CpuCollector,
    gpu: gpu::GpuCollector,
    network: network::NetworkCollector,
    disk: disk::DiskCollector,
    processes: processes::ProcessCollector,
    logs: Vec<LogMsg>,
    last_processes: std::sync::Arc<Vec<processes::ProcessInfo>>,
}

impl Collector {
    pub fn new() -> Self {
        Self {
            cpu: cpu::CpuCollector::new(),
            gpu: gpu::GpuCollector::new(),
            network: network::NetworkCollector::new(),
            disk: disk::DiskCollector::new(),
            processes: processes::ProcessCollector::new(),
            logs: Vec::new(),
            last_processes: std::sync::Arc::new(Vec::new()),
        }
    }

    /// Collect one snapshot. `want_processes` lets the UI skip the
    /// comparatively expensive /proc/[pid] walk when it is not visible.
    pub fn sample(&mut self, want_processes: bool, ping: PingState) -> Snapshot {
        let cpu = self.cpu.sample(&mut self.logs);
        let gpus = self.gpu.sample(&mut self.logs);
        let memory = memory::sample();
        let network = self.network.sample(&mut self.logs);
        let (disks, mounts) = self.disk.sample(&mut self.logs);
        let sensors = sensors::sample();
        if want_processes {
            self.last_processes = std::sync::Arc::new(self.processes.sample(&mut self.logs));
        }
        let uptime_secs = crate::util::read_str("/proc/uptime")
            .and_then(|s| {
                s.split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
            })
            .unwrap_or(0.0) as u64;
        let load = read_loadavg();
        Snapshot {
            taken: Instant::now(),
            cpu,
            gpus,
            memory,
            network,
            disks,
            mounts,
            sensors,
            processes: self.last_processes.clone(),
            uptime_secs,
            load,
            ping,
            logs: std::mem::take(&mut self.logs),
        }
    }
}

fn read_loadavg() -> (f64, f64, f64) {
    let Some(text) = crate::util::read_str("/proc/loadavg") else {
        return (0.0, 0.0, 0.0);
    };
    let mut it = text.split_whitespace();
    let a = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let b = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let c = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    (a, b, c)
}

/// Natural sort for hwmon0, hwmon2, hwmon10.
pub(crate) fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> (String, u64) {
        let idx = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        (s[..idx].to_string(), s[idx..].parse().unwrap_or(0))
    };
    let (ap, an) = split(a);
    let (bp, bn) = split(b);
    ap.cmp(&bp).then(an.cmp(&bn)).then(a.cmp(b))
}

/// All hwmon chips on the system as (directory, chip name), naturally sorted.
pub(crate) fn hwmon_dirs() -> Vec<(std::path::PathBuf, String)> {
    let mut names: Vec<String> = crate::util::list_dir("/sys/class/hwmon")
        .into_iter()
        .filter(|n| n.starts_with("hwmon"))
        .collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    names
        .into_iter()
        .map(|n| {
            let path = std::path::PathBuf::from("/sys/class/hwmon").join(&n);
            let name = crate::util::read_str(path.join("name")).unwrap_or(n);
            (path, name)
        })
        .collect()
}
