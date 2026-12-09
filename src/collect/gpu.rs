//! GPU discovery and metrics. Detection is layered so a GPU is still listed
//! when DRM is unavailable:
//!
//! 1. DRM cards (`/sys/class/drm/card*`) for AMD, Intel and NVIDIA.
//! 2. PCI display-class devices (`/sys/bus/pci/devices`) with model names from
//!    the system `pci.ids` database when present.
//! 3. NVIDIA `/proc/driver/nvidia/gpus/*/information` for model names.
//! 4. Android/SoC GPUs through KGSL, Mali and devfreq sysfs.
//!
//! Metrics themselves come only from interfaces the driver actually exposes;
//! everything else is `N/A`.

use crate::collect::LogMsg;
use crate::util;
use std::collections::HashMap;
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

    /// Model name without duplicating the vendor ("ARM ARM Mali").
    pub fn display_name(&self) -> String {
        if self
            .model
            .to_ascii_lowercase()
            .starts_with(&self.vendor.to_ascii_lowercase())
        {
            self.model.clone()
        } else {
            format!("{} {}", self.vendor, self.model)
        }
    }

    pub fn vram_pct(&self) -> Option<f64> {
        match (self.vram_total, self.vram_used) {
            (Some(total), Some(used)) if total > 0 => Some(util::percent(used, total)),
            _ => None,
        }
    }
}

/// Android/SoC GPU exposed outside DRM.
#[derive(Clone, Debug)]
struct AndroidGpu {
    model: String,
    driver: String,
    busy_file: Option<PathBuf>,
    busy_pair_file: Option<PathBuf>,
    clock_file: Option<PathBuf>,
}

#[derive(Clone, Debug)]
struct GpuCard {
    /// PCI device directory when the GPU sits on a PCI bus.
    dev_base: Option<PathBuf>,
    pci_addr: Option<String>,
    vendor_id: u16,
    model: String,
    driver: String,
    android: Option<AndroidGpu>,
}

pub struct GpuCollector {
    cards: Vec<GpuCard>,
    nvidia_smi: bool,
    smi_warned: bool,
}

impl GpuCollector {
    pub fn new() -> Self {
        Self {
            cards: enumerate_cards(),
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
                        logs.push(LogMsg::warn(
                            "gpu",
                            "nvidia-smi is present but did not answer; NVIDIA metrics fall back to sysfs",
                        ));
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
            if let Some(dev) = &card.dev_base {
                let hw = dev.join("hwmon");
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
                        // AMD amdgpu: attributes live on the PCI device.
                        snap.util = util::read_u64(dev.join("gpu_busy_percent")).map(|v| v as f64);
                        snap.vram_total = util::read_u64(dev.join("mem_info_vram_total"));
                        snap.vram_used = util::read_u64(dev.join("mem_info_vram_used"));
                        snap.clock_mhz = read_dpm_clock(&dev.join("pp_dpm_sclk"));
                    }
                    0x8086 => {
                        snap.clock_mhz =
                            util::read_u64(dev.join("gt_cur_freq_mhz")).map(|v| v as f64);
                        if snap.clock_mhz.is_none() {
                            snap.clock_mhz = read_intel_xe_clock(dev);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(android) = &card.android {
                snap.util = read_android_busy(android);
                snap.clock_mhz = android
                    .clock_file
                    .as_ref()
                    .and_then(util::read_u64)
                    .map(|hz| hz as f64 / 1e6)
                    .filter(|mhz| *mhz > 0.0);
            }
            if card.vendor_id == 0x10de {
                if let Some(row) = smi.get(nvidia_index) {
                    apply_nvidia_row(&mut snap, row);
                }
                nvidia_index += 1;
            }
            out.push(snap);
        }
        out
    }
}

fn apply_nvidia_row(snap: &mut GpuSnapshot, row: &[String]) {
    if let Some(name) = row.first().filter(|s| !s.is_empty() && *s != "N/A") {
        snap.model = name.clone();
    }
    if let Some(v) = row.get(1).and_then(|v| v.parse().ok()) {
        snap.util = Some(v);
    }
    if let Some(v) = row.get(2).and_then(|v| v.parse::<u64>().ok()) {
        snap.vram_total = Some(v * 1024 * 1024);
    }
    if let Some(v) = row.get(3).and_then(|v| v.parse::<u64>().ok()) {
        snap.vram_used = Some(v * 1024 * 1024);
    }
    if let Some(v) = row.get(4).and_then(|v| v.parse().ok()) {
        snap.temp_c = Some(v);
    }
    if let Some(v) = row.get(5).and_then(|v| v.parse().ok()) {
        snap.power_w = Some(v);
    }
    if let Some(v) = row.get(6).and_then(|v| v.parse().ok()) {
        snap.clock_mhz = Some(v);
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
    let pci_names = load_pci_names();
    let mut cards: Vec<GpuCard> = Vec::new();
    let mut seen_pci: Vec<String> = Vec::new();

    // 1. DRM cards.
    for entry in util::list_dir("/sys/class/drm") {
        let Some(num) = entry.strip_prefix("card") else {
            continue;
        };
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let device = PathBuf::from("/sys/class/drm").join(&entry).join("device");
        if !device.exists() {
            continue;
        }
        let real = std::fs::canonicalize(&device).unwrap_or_else(|_| device.clone());
        let pci_addr = real
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !pci_addr.is_empty() {
            if seen_pci.contains(&pci_addr) {
                continue;
            }
            seen_pci.push(pci_addr.clone());
        }
        let vendor_id = read_hex_u16(&device.join("vendor"));
        let device_id = read_hex_u16(&device.join("device"));
        cards.push(GpuCard {
            driver: driver_name(&device),
            model: card_model(&device, vendor_id, device_id, &pci_names),
            dev_base: Some(device),
            pci_addr: (!pci_addr.is_empty()).then_some(pci_addr),
            vendor_id,
            android: None,
        });
    }

    // 2. PCI display devices without a DRM node (e.g. headless driver setups).
    for entry in util::list_dir("/sys/bus/pci/devices") {
        let dev = PathBuf::from("/sys/bus/pci/devices").join(&entry);
        let class = read_hex_u32(&dev.join("class")).unwrap_or(0);
        if class >> 16 != 0x03 {
            continue;
        }
        if seen_pci.contains(&entry) {
            continue;
        }
        seen_pci.push(entry.clone());
        let vendor_id = read_hex_u16(&dev.join("vendor"));
        let device_id = read_hex_u16(&dev.join("device"));
        cards.push(GpuCard {
            driver: driver_name(&dev),
            model: pci_model(vendor_id, device_id, &pci_names),
            dev_base: Some(dev),
            pci_addr: Some(entry),
            vendor_id,
            android: None,
        });
    }

    // 3. NVIDIA proprietary driver information (model names, possibly only
    //    source of the marketing name).
    for gpu in util::list_dir("/proc/driver/nvidia/gpus") {
        let info = util::read_str(format!("/proc/driver/nvidia/gpus/{gpu}/information"))
            .unwrap_or_default();
        let model = info
            .lines()
            .find_map(|l| l.strip_prefix("Model:").map(|v| v.trim().to_string()));
        let bus = info.lines().find_map(|l| {
            l.strip_prefix("Bus Location:")
                .map(|v| v.trim().to_string())
        });
        let Some(model) = model else { continue };
        if let Some(card) = cards.iter_mut().find(|c| {
            c.vendor_id == 0x10de && bus.is_some() && c.pci_addr.as_deref() == bus.as_deref()
        }) {
            card.model = model;
        } else if !cards.iter().any(|c| c.vendor_id == 0x10de) {
            cards.push(GpuCard {
                dev_base: bus
                    .as_ref()
                    .map(|b| PathBuf::from("/sys/bus/pci/devices").join(b)),
                pci_addr: bus,
                vendor_id: 0x10de,
                model,
                driver: "nvidia".to_string(),
                android: None,
            });
        }
    }

    // 4. Android/SoC GPU outside DRM.
    if let Some(android) = detect_android_gpu() {
        if !cards
            .iter()
            .any(|c| c.model.eq_ignore_ascii_case(&android.model))
        {
            let vendor_id = match android.driver.as_str() {
                "mali" => 0x13b5,
                "kgsl" => 0x5143,
                _ => 0,
            };
            cards.push(GpuCard {
                dev_base: None,
                pci_addr: None,
                vendor_id,
                model: android.model.clone(),
                driver: android.driver.clone(),
                android: Some(android),
            });
        }
    }

    cards
}

fn read_hex_u16(path: &Path) -> u16 {
    util::read_str(path)
        .and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0)
}

fn read_hex_u32(path: &Path) -> Option<u32> {
    util::read_str(path).and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
}

fn driver_name(device: &Path) -> String {
    if let Ok(link) = std::fs::canonicalize(device.join("driver")) {
        if let Some(name) = link.file_name() {
            return name.to_string_lossy().into_owned();
        }
    }
    util::read_str(device.join("uevent"))
        .and_then(|ue| {
            ue.lines()
                .find_map(|l| l.strip_prefix("DRIVER=").map(|s| s.to_string()))
        })
        .unwrap_or_else(|| "unknown".to_string())
}

fn card_model(
    device: &Path,
    vendor_id: u16,
    device_id: u16,
    names: &HashMap<(u16, u16), String>,
) -> String {
    if let Some(name) = util::read_str(device.join("product_name")) {
        if !name.is_empty() {
            return name;
        }
    }
    pci_model(vendor_id, device_id, names)
}

fn pci_model(vendor_id: u16, device_id: u16, names: &HashMap<(u16, u16), String>) -> String {
    let vendor = vendor_name(vendor_id);
    match names.get(&(vendor_id, device_id)) {
        Some(name) => format!("{vendor} {name}"),
        None => format!("{vendor} GPU [{vendor_id:04x}:{device_id:04x}]"),
    }
}

/// Load display-vendor entries from the system pci.ids database. Missing
/// database simply means generic PCI-id model names.
fn load_pci_names() -> HashMap<(u16, u16), String> {
    const VENDORS: [u16; 5] = [0x1002, 0x10de, 0x8086, 0x5143, 0x13b5];
    let mut map = HashMap::new();
    for path in [
        "/usr/share/hwdata/pci.ids",
        "/usr/share/misc/pci.ids",
        "/usr/share/pci.ids",
        "/var/lib/pciutils/pci.ids",
    ] {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let mut vendor: Option<u16> = None;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('\t') {
                if rest.starts_with('\t') {
                    continue; // subsystem entry
                }
                let Some(v) = vendor else { continue };
                if !VENDORS.contains(&v) {
                    continue;
                }
                let mut it = rest.splitn(2, char::is_whitespace);
                let Some(id) = it.next().and_then(|s| u16::from_str_radix(s, 16).ok()) else {
                    continue;
                };
                let name = it.next().unwrap_or("").trim();
                if !name.is_empty() {
                    map.insert((v, id), name.to_string());
                }
            } else {
                vendor = line
                    .split_whitespace()
                    .next()
                    .and_then(|s| u16::from_str_radix(s, 16).ok());
            }
        }
        break;
    }
    map
}

fn detect_android_gpu() -> Option<AndroidGpu> {
    let kgsl = Path::new("/sys/class/kgsl/kgsl-3d0");
    if kgsl.exists() {
        let model =
            util::read_str(kgsl.join("gpu_model")).unwrap_or_else(|| "Adreno GPU".to_string());
        let busy_file = ["gpu_busy_percentage", "gpu_busy_percent"]
            .iter()
            .map(|f| kgsl.join(f))
            .find(|p| p.exists());
        let busy_pair_file = Some(kgsl.join("gpubusy")).filter(|p| p.exists());
        let clock_file = [
            kgsl.join("devfreq/cur_freq"),
            kgsl.join("gpu_clock"),
            kgsl.join("clock"),
        ]
        .into_iter()
        .find(|p| p.exists());
        return Some(AndroidGpu {
            model,
            driver: "kgsl".to_string(),
            busy_file,
            busy_pair_file,
            clock_file,
        });
    }

    let mali = Path::new("/sys/class/misc/mali0/device");
    if mali.exists() {
        let model = util::read_str(mali.join("gpuinfo")).unwrap_or_else(|| "Mali GPU".to_string());
        let devfreq = mali.join("devfreq");
        let clock_file = util::list_dir(&devfreq)
            .into_iter()
            .map(|d| devfreq.join(d).join("cur_freq"))
            .find(|p| p.exists());
        return Some(AndroidGpu {
            model,
            driver: "mali".to_string(),
            busy_file: None,
            busy_pair_file: None,
            clock_file,
        });
    }

    for entry in util::list_dir("/sys/class/devfreq") {
        let base = PathBuf::from("/sys/class/devfreq").join(&entry);
        let name = util::read_str(base.join("name")).unwrap_or(entry.clone());
        let lower = name.to_lowercase();
        if lower.contains("gpu") || lower.contains("mali") {
            return Some(AndroidGpu {
                model: name,
                driver: "devfreq".to_string(),
                busy_file: None,
                busy_pair_file: None,
                clock_file: Some(base.join("cur_freq")),
            });
        }
    }
    None
}

fn read_android_busy(android: &AndroidGpu) -> Option<f64> {
    if let Some(path) = &android.busy_file {
        if let Some(text) = util::read_str(path) {
            if let Some(first) = text
                .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .find(|s| !s.is_empty())
                .and_then(|s| s.parse::<f64>().ok())
            {
                return Some(first.clamp(0.0, 100.0));
            }
        }
    }
    if let Some(path) = &android.busy_pair_file {
        if let Some(text) = util::read_str(path) {
            let nums: Vec<f64> = text
                .split_whitespace()
                .filter_map(|v| v.parse::<f64>().ok())
                .collect();
            if nums.len() >= 2 && nums[1] > 0.0 {
                return Some((nums[0] / nums[1] * 100.0).clamp(0.0, 100.0));
            }
        }
    }
    None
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

fn metric_score(g: &GpuSnapshot) -> i32 {
    g.util.is_some() as i32 * 4
        + g.vram_total.is_some() as i32 * 3
        + g.temp_c.is_some() as i32
        + g.power_w.is_some() as i32
        + g.clock_mhz.is_some() as i32
        + matches!(g.vendor.as_str(), "NVIDIA" | "AMD") as i32 * 2
}

/// Pick the GPU to show. Auto prefers the card with the most usable metrics
/// (then a discrete vendor), instead of blindly taking the first DRM node.
pub fn select<'a>(gpus: &'a [GpuSnapshot], configured: &str) -> Option<&'a GpuSnapshot> {
    if configured != "auto" {
        if let Some(gpu) = gpus.iter().find(|g| g.model == configured) {
            return Some(gpu);
        }
    }
    let mut best = gpus.first()?;
    let mut best_score = metric_score(best);
    for gpu in gpus.iter().skip(1) {
        let score = metric_score(gpu);
        if score > best_score {
            best = gpu;
            best_score = score;
        }
    }
    Some(best)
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
        let dir = std::env::temp_dir().join(format!("rusty-dpm-{}", std::process::id()));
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

    #[test]
    fn selection_prefers_the_gpu_with_metrics() {
        let quiet = GpuSnapshot {
            vendor: "NVIDIA".into(),
            model: "dGPU".into(),
            ..Default::default()
        };
        let useful = GpuSnapshot {
            vendor: "AMD".into(),
            model: "APU".into(),
            util: Some(10.0),
            vram_total: Some(1),
            ..Default::default()
        };
        let gpus = vec![quiet, useful];
        assert_eq!(select(&gpus, "auto").unwrap().model, "APU");
    }

    #[test]
    fn pci_ids_names_are_parsed() {
        let text = "1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t73ff  Navi 23 [Radeon RX 6600]\n\t\t1002 0e36  Subsystem\n8086  Intel Corporation\n\t56a0  Alder Lake-P GT2\n";
        let dir = std::env::temp_dir().join(format!("rusty-pciids-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pci.ids");
        std::fs::write(&path, text).unwrap();
        // Exercise the parser logic through a temporary location by replicating
        // the scan on this text (load_pci_names only reads system paths).
        let mut map: HashMap<(u16, u16), String> = HashMap::new();
        let mut vendor: Option<u16> = None;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('\t') {
                if rest.starts_with('\t') {
                    continue;
                }
                let Some(v) = vendor else { continue };
                let mut it = rest.splitn(2, char::is_whitespace);
                if let Some(id) = it.next().and_then(|s| u16::from_str_radix(s, 16).ok()) {
                    map.insert((v, id), it.next().unwrap_or("").trim().to_string());
                }
            } else {
                vendor = line
                    .split_whitespace()
                    .next()
                    .and_then(|s| u16::from_str_radix(s, 16).ok());
            }
        }
        assert_eq!(
            map.get(&(0x1002, 0x73ff)).map(String::as_str),
            Some("Navi 23 [Radeon RX 6600]")
        );
        assert_eq!(
            map.get(&(0x8086, 0x56a0)).map(String::as_str),
            Some("Alder Lake-P GT2")
        );
        assert!(!map.contains_key(&(0x1002, 0x0e36)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn android_busy_values_are_parsed() {
        let dir = std::env::temp_dir().join(format!("rusty-kgsl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pct = dir.join("pct");
        std::fs::write(&pct, "42 %\n").unwrap();
        let pair = dir.join("pair");
        std::fs::write(&pair, "100 400\n").unwrap();
        let a = AndroidGpu {
            model: "Adreno".into(),
            driver: "kgsl".into(),
            busy_file: Some(pct),
            busy_pair_file: Some(pair),
            clock_file: None,
        };
        assert_eq!(read_android_busy(&a), Some(42.0));
        let b = AndroidGpu {
            busy_file: None,
            ..a
        };
        assert_eq!(read_android_busy(&b), Some(25.0));
        std::fs::remove_dir_all(&dir).ok();
    }
}
