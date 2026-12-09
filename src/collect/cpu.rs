//! CPU information, utilization, frequency, temperature, package power and
//! RAPL limits. Works on x86_64 (Intel/AMD) and aarch64 (ARM SoCs).

use crate::collect::{hwmon_dirs, LogMsg};
use crate::util;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct CpuInfo {
    pub vendor: String,
    pub model: String,
    pub arch: String,
    pub cores: usize,
    pub sockets: usize,
    pub max_freq_mhz: Option<f64>,
    pub cache_kb: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct CpuSnapshot {
    pub info: CpuInfo,
    pub util: f64,
    pub per_core: Vec<f64>,
    pub freq_mhz: Option<f64>,
    pub temp_c: Option<f64>,
    pub power_w: Option<f64>,
    pub voltage_v: Option<f64>,
    pub pl1_w: Option<f64>,
    pub pl2_w: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
struct CpuTimes {
    idle: u64,
    total: u64,
}

impl CpuTimes {
    fn delta(self, prev: CpuTimes) -> Option<(u64, u64)> {
        let total = self.total.checked_sub(prev.total)?;
        let idle = self.idle.checked_sub(prev.idle)?;
        (total > 0).then_some((idle, total))
    }
}

/// Parse the aggregate and per-core lines of /proc/stat.
fn parse_stat(text: &str) -> (Option<CpuTimes>, Vec<CpuTimes>) {
    let mut aggregate = None;
    let mut cores = Vec::new();
    for line in text.lines() {
        if !line.starts_with("cpu") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let head = parts.next().unwrap_or("");
        let fields: Vec<u64> = parts.filter_map(|v| v.parse().ok()).collect();
        if fields.len() < 4 {
            continue;
        }
        // user nice system idle iowait irq softirq steal
        let total: u64 = fields.iter().take(8).sum();
        let idle = fields[3] + fields.get(4).copied().unwrap_or(0);
        let times = CpuTimes { idle, total };
        if head == "cpu" {
            aggregate = Some(times);
        } else if head[3..].chars().all(|c| c.is_ascii_digit()) {
            cores.push(times);
        }
    }
    (aggregate, cores)
}

fn usage(prev: Option<CpuTimes>, cur: CpuTimes) -> Option<f64> {
    let prev = prev?;
    let (idle, total) = cur.delta(prev)?;
    let busy = total.saturating_sub(idle);
    Some((busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
}

#[derive(Debug)]
struct RaplState {
    dir: PathBuf,
    last_energy_uj: Option<u64>,
    last_time: Instant,
}

pub struct CpuCollector {
    info: CpuInfo,
    prev_total: Option<CpuTimes>,
    prev_cores: Vec<CpuTimes>,
    util: f64,
    per_core: Vec<f64>,
    rapl: Option<RaplState>,
    rapl_denied_logged: bool,
    temp_missing_logged: bool,
}

impl CpuCollector {
    pub fn new() -> Self {
        let info = detect_info();
        let rapl_dir = find_rapl_dir();
        Self {
            info,
            prev_total: None,
            prev_cores: Vec::new(),
            util: 0.0,
            per_core: Vec::new(),
            rapl: rapl_dir.map(|dir| RaplState {
                dir,
                last_energy_uj: None,
                last_time: Instant::now(),
            }),
            rapl_denied_logged: false,
            temp_missing_logged: false,
        }
    }

    pub fn sample(&mut self, logs: &mut Vec<LogMsg>) -> CpuSnapshot {
        let stat = util::read_str("/proc/stat").unwrap_or_default();
        let (total, cores) = parse_stat(&stat);
        if let Some(total) = total {
            if let Some(u) = usage(self.prev_total, total) {
                self.util = u;
            }
            self.prev_total = Some(total);
        }
        if !cores.is_empty() {
            let mut pct = Vec::with_capacity(cores.len());
            for (i, cur) in cores.iter().enumerate() {
                let prev = self.prev_cores.get(i).copied();
                let p = usage(prev, *cur)
                    .unwrap_or_else(|| self.per_core.get(i).copied().unwrap_or(0.0));
                pct.push(p);
            }
            self.per_core = pct;
            self.prev_cores = cores;
        }

        let freq_mhz = read_freq_mhz();
        let temp_c = read_cpu_temp().or_else(|| {
            if !self.temp_missing_logged {
                self.temp_missing_logged = true;
                logs.push(LogMsg::warn(
                    "cpu",
                    "no CPU temperature sensor exposed by this kernel; showing N/A",
                ));
            }
            None
        });
        let voltage_v = read_cpu_voltage();
        let (power_w, pl1_w, pl2_w) = self.read_power(logs);

        CpuSnapshot {
            info: self.info.clone(),
            util: self.util,
            per_core: self.per_core.clone(),
            freq_mhz,
            temp_c,
            power_w,
            voltage_v,
            pl1_w,
            pl2_w,
        }
    }

    fn read_power(&mut self, logs: &mut Vec<LogMsg>) -> (Option<f64>, Option<f64>, Option<f64>) {
        let Some(rapl) = self.rapl.as_mut() else {
            return (None, None, None);
        };
        let pl1 = read_constraint(&rapl.dir, "constraint_0_power_limit_uw")
            .or_else(|| read_constraint_by_name(&rapl.dir, "long_term"));
        let pl2 = read_constraint(&rapl.dir, "constraint_1_power_limit_uw")
            .or_else(|| read_constraint_by_name(&rapl.dir, "short_term"));

        let energy_path = rapl.dir.join("energy_uj");
        let now = Instant::now();
        let power = match util::read_u64(&energy_path) {
            Some(energy) => {
                let watts = match rapl.last_energy_uj {
                    Some(prev) if energy >= prev => {
                        let secs = now.duration_since(rapl.last_time).as_secs_f64();
                        let micro_joules = (energy - prev) as f64;
                        (secs > 0.05).then(|| micro_joules / 1e6 / secs)
                    }
                    _ => None,
                };
                rapl.last_energy_uj = Some(energy);
                rapl.last_time = now;
                watts
            }
            None => {
                if !self.rapl_denied_logged {
                    self.rapl_denied_logged = true;
                    logs.push(LogMsg::warn(
                        "cpu",
                        "CPU package power counter is not readable (permissions?); power shows N/A",
                    ));
                }
                None
            }
        };
        (power, pl1, pl2)
    }
}

fn read_constraint(dir: &Path, file: &str) -> Option<f64> {
    util::read_u64(dir.join(file)).map(|uw| uw as f64 / 1_000_000.0)
}

fn read_constraint_by_name(dir: &Path, needle: &str) -> Option<f64> {
    for idx in 0..4 {
        let name = util::read_str(dir.join(format!("constraint_{idx}_name")))?;
        if name.to_ascii_lowercase().contains(needle) {
            return read_constraint(dir, &format!("constraint_{idx}_power_limit_uw"));
        }
    }
    None
}

fn find_rapl_dir() -> Option<PathBuf> {
    let mut candidates: Vec<String> = util::list_dir("/sys/class/powercap")
        .into_iter()
        .filter(|n| n.contains("intel-rapl") && !n.contains(':'))
        .collect();
    candidates.sort();
    candidates
        .into_iter()
        .map(|n| PathBuf::from("/sys/class/powercap").join(n))
        .find(|p| p.join("energy_uj").exists())
}

fn detect_info() -> CpuInfo {
    let text = util::read_str("/proc/cpuinfo").unwrap_or_default();
    let mut vendor = String::new();
    let mut model = String::new();
    let mut hardware = String::new();
    let mut implementer = String::new();
    let mut parts: Vec<String> = Vec::new();
    let mut processors = 0usize;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "processor" => processors += 1,
            "vendor_id" => vendor = value.to_string(),
            "model name" | "cpu model" => model = value.to_string(),
            "Processor" => model = value.to_string(),
            "Hardware" => hardware = value.to_string(),
            "CPU implementer" => implementer = value.to_string(),
            "CPU part" if !parts.iter().any(|p| p == value) => parts.push(value.to_string()),
            _ => {}
        }
    }
    if vendor.is_empty() {
        vendor = arm_vendor(&implementer);
    }
    if model.is_empty() {
        model = hardware;
    }
    if model.is_empty() {
        model = device_tree_model().unwrap_or_default();
    }
    if model.is_empty() {
        let names: Vec<String> = parts.iter().filter_map(|p| arm_part_name(p)).collect();
        model = names.join(" / ");
    }
    if model.is_empty() {
        model = "Unknown CPU".to_string();
    }
    if processors == 0 {
        processors = cpu_count();
    }
    let sockets = {
        let mut ids: Vec<String> = Vec::new();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim() == "physical id" {
                    let id = v.trim().to_string();
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
        }
        ids.len().max(1)
    };
    CpuInfo {
        vendor,
        model,
        arch: util::arch_label().to_string(),
        cores: processors.max(1),
        sockets,
        max_freq_mhz: read_max_freq_mhz(),
        cache_kb: read_cache_kb(),
    }
}

fn read_max_freq_mhz() -> Option<f64> {
    for path in [
        "/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq",
        "/sys/devices/system/cpu/cpufreq/policy0/cpuinfo_max_freq",
        "/sys/devices/system/cpu/cpu0/cpufreq/base_frequency",
    ] {
        if let Some(khz) = util::read_u64(path) {
            if khz > 0 {
                return Some(khz as f64 / 1000.0);
            }
        }
    }
    None
}

/// Sum of the L1/L2/L3 cache sizes exposed for cpu0.
fn read_cache_kb() -> Option<u64> {
    let base = "/sys/devices/system/cpu/cpu0/cache";
    let mut total = 0u64;
    let mut found = false;
    for index in util::list_dir(base) {
        if !index.starts_with("index") {
            continue;
        }
        if let Some(text) = util::read_str(format!("{base}/{index}/size")) {
            let (num, mult) = match text.chars().last() {
                Some('K') | Some('k') => (text[..text.len() - 1].to_string(), 1),
                Some('M') | Some('m') => (text[..text.len() - 1].to_string(), 1024),
                _ => (text.clone(), 1),
            };
            if let Ok(n) = num.trim().parse::<u64>() {
                total += n * mult;
                found = true;
            }
        }
    }
    found.then_some(total)
}

fn arm_vendor(implementer: &str) -> String {
    let code = u32::from_str_radix(implementer.trim_start_matches("0x"), 16).unwrap_or(0);
    match code {
        0x41 => "ARM".to_string(),
        0x42 => "Broadcom".to_string(),
        0x43 => "Cavium".to_string(),
        0x48 => "HiSilicon".to_string(),
        0x4e => "NVIDIA".to_string(),
        0x51 => "Qualcomm".to_string(),
        0x53 => "Samsung".to_string(),
        0x61 => "Apple".to_string(),
        0xc0 => "Ampere".to_string(),
        _ => {
            if implementer.is_empty() {
                "Unknown".to_string()
            } else {
                format!("ARM ({implementer})")
            }
        }
    }
}

/// Common ARM Cortex/Neoverse part numbers, used when /proc/cpuinfo has no
/// marketing name (typical on aarch64).
fn arm_part_name(part: &str) -> Option<String> {
    let code = u32::from_str_radix(part.trim_start_matches("0x"), 16).ok()?;
    let name = match code {
        0xd03 => "Cortex-A53",
        0xd05 => "Cortex-A55",
        0xd07 => "Cortex-A57",
        0xd08 => "Cortex-A72",
        0xd09 => "Cortex-A73",
        0xd0a => "Cortex-A75",
        0xd0b => "Cortex-A76",
        0xd0c => "Neoverse-N1",
        0xd0d => "Cortex-A77",
        0xd40 => "Neoverse-V1",
        0xd41 => "Cortex-A78",
        0xd44 => "Cortex-X1",
        0xd46 => "Cortex-A510",
        0xd47 => "Cortex-A710",
        0xd48 => "Cortex-X2",
        0xd49 => "Neoverse-N2",
        0xd4d => "Cortex-A715",
        0xd4e => "Cortex-X3",
        0xd80 => "Cortex-A520",
        0xd81 => "Cortex-A720",
        0xd82 => "Cortex-X4",
        _ => return Some(format!("ARM processor (part {part})")),
    };
    Some(format!("ARM {name}"))
}

fn device_tree_model() -> Option<String> {
    let raw = std::fs::read_to_string("/proc/device-tree/model").ok()?;
    let cleaned = raw.replace('\0', "");
    let cleaned = cleaned.trim();
    (!cleaned.is_empty()).then(|| cleaned.to_string())
}

fn cpu_count() -> usize {
    if let Some(present) = util::read_str("/sys/devices/system/cpu/present") {
        // Format: 0-7 or 0-3,5
        let mut count = 0;
        for part in present.split(',') {
            if let Some((a, b)) = part.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    count += b.saturating_sub(a) + 1;
                }
            } else if part.parse::<usize>().is_ok() {
                count += 1;
            }
        }
        if count > 0 {
            return count;
        }
    }
    1
}

fn read_freq_mhz() -> Option<f64> {
    let mut values = Vec::new();
    for entry in util::list_dir("/sys/devices/system/cpu") {
        if let Some(rest) = entry.strip_prefix("cpu") {
            if !rest.chars().all(|c| c.is_ascii_digit()) || rest.is_empty() {
                continue;
            }
            let base = format!("/sys/devices/system/cpu/{entry}/cpufreq");
            for file in ["scaling_cur_freq", "cpuinfo_cur_freq"] {
                if let Some(khz) = util::read_u64(format!("{base}/{file}")) {
                    values.push(khz as f64 / 1000.0);
                    break;
                }
            }
        }
    }
    if values.is_empty() {
        for entry in util::list_dir("/sys/devices/system/cpu/cpufreq") {
            if entry.starts_with("policy") {
                if let Some(khz) = util::read_u64(format!(
                    "/sys/devices/system/cpu/cpufreq/{entry}/scaling_cur_freq"
                )) {
                    values.push(khz as f64 / 1000.0);
                }
            }
        }
    }
    if values.is_empty() {
        // x86 fallback: current clock reported in /proc/cpuinfo
        let text = util::read_str("/proc/cpuinfo").unwrap_or_default();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim() == "cpu MHz" {
                    if let Ok(mhz) = v.trim().parse::<f64>() {
                        values.push(mhz);
                    }
                }
            }
        }
    }
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f64>() / values.len() as f64)
    }
}

fn cpu_temp_chip(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "coretemp",
        "k10temp",
        "zenpower",
        "cpu_thermal",
        "soc_thermal",
        "x86_pkg_temp",
    ]
    .iter()
    .any(|c| n.contains(c))
        || n.contains("cpu")
        || n.contains("soc")
}

fn read_cpu_temp() -> Option<f64> {
    let mut best: Option<f64> = None;
    let mut acpi: Option<f64> = None;
    for (dir, name) in hwmon_dirs() {
        let is_cpu = cpu_temp_chip(&name);
        let is_acpi = name == "acpitz";
        if !is_cpu && !is_acpi {
            continue;
        }
        for entry in util::list_dir(&dir) {
            if entry.starts_with("temp") && entry.ends_with("_input") {
                if let Some(milli) = util::read_f64(dir.join(&entry)) {
                    let c = milli / 1000.0;
                    if c <= 0.0 || c > 150.0 {
                        continue;
                    }
                    if is_cpu {
                        best = Some(best.map_or(c, |b: f64| b.max(c)));
                    } else {
                        acpi = Some(acpi.map_or(c, |b: f64| b.max(c)));
                    }
                }
            }
        }
    }
    if best.is_none() {
        for zone in util::list_dir("/sys/class/thermal") {
            if !zone.starts_with("thermal_zone") {
                continue;
            }
            let base = format!("/sys/class/thermal/{zone}");
            let kind = util::read_str(format!("{base}/type"))
                .unwrap_or_default()
                .to_ascii_lowercase();
            if kind.contains("cpu") || kind.contains("soc") || kind.contains("pkg") {
                if let Some(milli) = util::read_f64(format!("{base}/temp")) {
                    let c = milli / 1000.0;
                    if c > 0.0 && c <= 150.0 {
                        best = Some(best.map_or(c, |b: f64| b.max(c)));
                    }
                }
            }
        }
    }
    best.or(acpi)
}

/// Voltage is only reported when a hwmon channel clearly labels a CPU rail.
/// We never guess from an unlabelled channel.
fn read_cpu_voltage() -> Option<f64> {
    let needles = ["vcore", "cpu", "vdd", "soc", "core"];
    for (dir, _name) in hwmon_dirs() {
        for entry in util::list_dir(&dir) {
            if !(entry.starts_with("in") && entry.ends_with("_input")) {
                continue;
            }
            let prefix = entry.trim_end_matches("_input");
            let label = util::read_str(dir.join(format!("{prefix}_label")))
                .unwrap_or_default()
                .to_ascii_lowercase();
            if needles.iter().any(|n| label.contains(n)) {
                if let Some(mv) = util::read_f64(dir.join(&entry)) {
                    if mv > 0.0 {
                        return Some(mv / 1000.0);
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT: &str = "cpu  100 0 50 850 0 0 0 0 0 0\ncpu0 50 0 25 425 0 0 0 0 0 0\ncpu1 50 0 25 425 0 0 0 0 0 0\nintr 42\n";

    #[test]
    fn parses_aggregate_and_cores() {
        let (total, cores) = parse_stat(STAT);
        let total = total.unwrap();
        assert_eq!(total.total, 1000);
        assert_eq!(total.idle, 850);
        assert_eq!(cores.len(), 2);
    }

    #[test]
    fn utilization_uses_deltas() {
        let prev = CpuTimes {
            idle: 100,
            total: 200,
        };
        let cur = CpuTimes {
            idle: 150,
            total: 400,
        };
        // 50 idle out of 200 total => 75% busy
        assert_eq!(usage(Some(prev), cur).unwrap(), 75.0);
        assert!(usage(None, cur).is_none());
    }

    #[test]
    fn full_idle_is_zero_percent() {
        let prev = CpuTimes {
            idle: 100,
            total: 100,
        };
        let cur = CpuTimes {
            idle: 200,
            total: 200,
        };
        assert_eq!(usage(Some(prev), cur).unwrap(), 0.0);
    }
}
