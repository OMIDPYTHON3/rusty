//! GPU discovery and metrics for AMD (amdgpu), Intel (i915/xe) and NVIDIA
//! (nouveau or the optional nvidia-smi tool) through DRM/hwmon sysfs.

use crate::collect::LogMsg;
use crate::util;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct GpuSnapshot {
    pub vendor: String,
    pub model: String,
    pub driver: String,
    pub util: Option<f64>,
    pub voltage_v: Option<f64>,
    pub clock_mhz: Option<f64>,
    pub power_w: Option<f64>,
    pub temp_c: Option<f64>,
    pub vram_total: Option<u64>,
    pub vram_used: Option<u64>,
    pub fan_rpm: Option<u64>,
}

impl GpuSnapshot {
    pub fn vram_available(&self) -> Option<u64> {
        match (self.vram_total, self.vram_used) {
            (Some(total), Some(used)) => Some(total.saturating_sub(used)),
            _ => None,
        }
    }

    pub fn vram_pct(&self) -> Option<f64> {
        match (self.vram_total, self.vram_used) {
            (Some(total), Some(used)) if total > 0 => Some(util::percent(used, total)),
            _ => None,
        }
    }
}

struct GpuCard {
    dir: PathBuf,
    vendor_id: u16,
    model: String,
    driver: String,
}

pub struct GpuCollector {
    cards: Vec<GpuCard>,
    nvidia_smi: bool,
    smi_warned: bool,
}

impl GpuCollector {
    pub fn new() -> Self {
        let cards = enumerate_cards();
        Self {
            cards,
            nvidia_smi: have_nvidia_smi(),
            smi_warned: false,
        }
    }

    pub fn sample(&mut self, logs: &mut Vec<LogMsg>) -> Vec<GpuSnapshot> {
        let smi = if self.nvidia_smi {
            match query_nvidia_smi() {
                Some(rows) => rows,
                None => {
                    if !self.smi_warned {
                        self.smi_warned = true;
                        logs.push(LogMsg::warn("gpu", "nvidia-smi is present but did not answer; NVIDIA metrics fall back to sysfs"));
                    }
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };

        let mut nvidia_index = 0usize;
        let mut out = Vec::with_capacity(self.cards.len());
        for card in &self.cards {
            let mut snap = GpuSnapshot {
                vendor: vendor_name(card.vendor_id).to_string(),
                model: card.model.clone(),
                driver: card.driver.clone(),
                ..Default::default()
            };
            let hw = card.dir.join("device/hwmon");
            snap.temp_c = read_hwmon_max(&hw, "temp", "_input")
                .map(|v| v / 1000.0)
                .filter(|v| *v > 0.0);
            snap.power_w = read_hwmon_max(&hw, "power", "_average")
                .or_else(|| read_hwmon_max(&hw, "power", "_input"))
                .map(|v| v / 1e6)
                .filter(|v| *v > 0.0);
            snap.voltage_v = read_hwmon_max(&hw, "in", "_input")
                .map(|v| v / 1000.0)
                .filter(|v| *v > 0.0);
            snap.fan_rpm = read_hwmon_max(&hw, "fan", "_input")
                .map(|v| v as u64)
                .filter(|v| *v > 0);

            match card.vendor_id {
                0x1002 => {
                    // AMD: amdgpu exposes busy percent, VRAM and DPM clocks.
                    let dev = card.dir.join("device");
                    snap.util = util::read_u64(dev.join("gpu_busy_percent")).map(|v| v as f64);
                    snap.vram_total = util::read_u64(dev.join("mem_info_vram_total"));
                    snap.vram_used = util::read_u64(dev.join("mem_info_vram_used"));
                    snap.clock_mhz = read_dpm_clock(&dev.join("pp_dpm_sclk"));
                }
                0x8086 => {
                    let dev = card.dir.join("device");
                    snap.clock_mhz = util::read_u64(dev.join("gt_cur_freq_mhz")).map(|v| v as f64);
                    if snap.clock_mhz.is_none() {
                        snap.clock_mhz = read_intel_xe_clock(&dev);
                    }
                }
                0x10de => {
                    // NVIDIA: prefer nvidia-smi when installed, otherwise hwmon
                    // (nouveau) only. Utilization and VRAM need the tool.
                    if let Some(row) = smi.get(nvidia_index) {
                        let r = row.clone();
                        if let Some(name) = r.first().filter(|s| !s.is_empty() && *s != "N/A") {
                            snap.model = name.clone();
                        }
                        snap.util = r.get(1).and_then(|v| v.parse().ok());
                        snap.vram_total = r
                            .get(2)
                            .and_then(|v| v.parse::<u64>().ok())
                            .map(|mb| mb * 1024 * 1024);
                        snap.vram_used = r
                            .get(3)
                            .and_then(|v| v.parse::<u64>().ok())
                            .map(|mb| mb * 1024 * 1024);
                        snap.temp_c = r.get(4).and_then(|v| v.parse().ok()).or(snap.temp_c);
                        snap.power_w = r.get(5).and_then(|v| v.parse().ok()).or(snap.power_w);
                        snap.clock_mhz = r.get(6).and_then(|v| v.parse().ok()).or(snap.clock_mhz);
                    }
                    nvidia_index += 1;
                }
                _ => {}
            }
            out.push(snap);
        }
        out
    }
}

fn have_nvidia_smi() -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join("nvidia-smi").is_file())
}

fn query_nvidia_smi() -> Option<Vec<Vec<String>>> {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,utilization.gpu,memory.total,memory.used,temperature.gpu,power.draw,clocks.gr",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let rows: Vec<Vec<String>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(',').map(|v| v.trim().to_string()).collect())
        .collect();
    (!rows.is_empty()).then_some(rows)
}

fn enumerate_cards() -> Vec<GpuCard> {
    let mut cards = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for entry in util::list_dir("/sys/class/drm") {
        let Some(num) = entry.strip_prefix("card") else {
            continue;
        };
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let dir = PathBuf::from("/sys/class/drm").join(&entry);
        let device = dir.join("device");
        if !device.exists() {
            continue;
        }
        let real = std::fs::canonicalize(&device).unwrap_or_else(|_| device.clone());
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        let vendor_id = util::read_str(device.join("vendor"))
            .and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0);
        let device_id = util::read_str(device.join("device"))
            .and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0);
        let driver = util::read_str(device.join("uevent"))
            .and_then(|ue| {
                ue.lines()
                    .find_map(|l| l.strip_prefix("DRIVER=").map(|s| s.to_string()))
            })
            .unwrap_or_else(|| "unknown".to_string());
        let model = card_model(&dir, &device, vendor_id, device_id);
        cards.push(GpuCard {
            dir,
            vendor_id,
            model,
            driver,
        });
    }
    cards
}

fn card_model(dir: &Path, device: &Path, vendor_id: u16, device_id: u16) -> String {
    if let Some(name) = util::read_str(device.join("product_name")) {
        if !name.is_empty() {
            return name;
        }
    }
    if vendor_id == 0x10de {
        // The proprietary driver publishes the marketing name here.
        for gpu in util::list_dir("/proc/driver/nvidia/gpus") {
            let info = format!("/proc/driver/nvidia/gpus/{gpu}/information");
            if let Some(text) = util::read_str(&info) {
                if let Some(model) = text
                    .lines()
                    .find_map(|l| l.strip_prefix("Model:").map(|s| s.trim().to_string()))
                {
                    return model;
                }
            }
        }
    }
    let _ = dir;
    format!(
        "{} GPU [{:04x}:{:04x}]",
        vendor_name(vendor_id),
        vendor_id,
        device_id
    )
}

fn vendor_name(vendor_id: u16) -> &'static str {
    match vendor_id {
        0x1002 => "AMD",
        0x10de => "NVIDIA",
        0x8086 => "Intel",
        0x5143 => "Qualcomm",
        0x13b5 => "ARM",
        0x1010 => "Imagination",
        _ => "Unknown",
    }
}

fn read_hwmon_max(base: &Path, stem: &str, suffix: &str) -> Option<f64> {
    let mut best: Option<f64> = None;
    for hw in util::list_dir(base) {
        let dir = base.join(&hw);
        for entry in util::list_dir(&dir) {
            if entry.starts_with(stem) && entry.ends_with(suffix) {
                if let Some(v) = util::read_f64(dir.join(&entry)) {
                    best = Some(best.map_or(v, |b: f64| b.max(v)));
                }
            }
        }
    }
    best
}

fn read_dpm_clock(path: &Path) -> Option<f64> {
    let text = util::read_str(path)?;
    for line in text.lines() {
        if line.trim_end().ends_with('*') {
            // "1: 1700Mhz *"
            let token = line
                .split_whitespace()
                .find(|t| t.to_ascii_lowercase().contains("mhz"))?;
            let num: String = token
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            return num.parse().ok();
        }
    }
    None
}

fn read_intel_xe_clock(device: &Path) -> Option<f64> {
    for tile in util::list_dir(device) {
        if !tile.starts_with("tile") {
            continue;
        }
        for gt in util::list_dir(device.join(&tile)) {
            if !gt.starts_with("gt") {
                continue;
            }
            for freq in util::list_dir(device.join(&tile).join(&gt)) {
                if freq.starts_with("freq") {
                    if let Some(v) =
                        util::read_u64(device.join(&tile).join(&gt).join(freq).join("cur_freq"))
                    {
                        return Some(v as f64);
                    }
                }
            }
        }
    }
    None
}

/// Pick the GPU to show. Auto prefers a discrete card (NVIDIA/AMD) over an
/// integrated one, then falls back to the first detected card.
pub fn select<'a>(gpus: &'a [GpuSnapshot], configured: &str) -> Option<&'a GpuSnapshot> {
    if configured != "auto" {
        if let Some(gpu) = gpus.iter().find(|g| g.model == configured) {
            return Some(gpu);
        }
    }
    gpus.iter()
        .find(|g| g.vendor == "NVIDIA" || g.vendor == "AMD")
        .or_else(|| gpus.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vram_available_is_derived() {
        let g = GpuSnapshot {
            vram_total: Some(8 << 30),
            vram_used: Some(2 << 30),
            ..Default::default()
        };
        assert_eq!(g.vram_available(), Some(6 << 30));
        assert_eq!(g.vram_pct(), Some(25.0));
        let none = GpuSnapshot::default();
        assert_eq!(none.vram_available(), None);
    }

    #[test]
    fn dpm_clock_uses_active_line() {
        let dir = std::env::temp_dir().join(format!("strata-dpm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pp_dpm_sclk");
        std::fs::write(&path, "0: 500Mhz\n1: 1700Mhz *\n2: 2100Mhz\n").unwrap();
        assert_eq!(read_dpm_clock(&path), Some(1700.0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn selection_prefers_discrete_gpu() {
        let mk = |vendor: &str, model: &str| GpuSnapshot {
            vendor: vendor.into(),
            model: model.into(),
            ..Default::default()
        };
        let gpus = vec![mk("Intel", "iGPU"), mk("NVIDIA", "RTX")];
        assert_eq!(select(&gpus, "auto").unwrap().model, "RTX");
        assert_eq!(select(&gpus, "iGPU").unwrap().vendor, "Intel");
        assert_eq!(select(&gpus, "missing").unwrap().model, "RTX");
    }
}
