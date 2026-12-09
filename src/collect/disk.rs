//! Block devices, partitions and filesystems. Throughput and IOPS come from
//! /sys/block/*/stat, capacity from statvfs() on mounted filesystems, and
//! disk temperature from hwmon when the kernel exposes it.

use crate::collect::{hwmon_dirs, LogMsg};
use crate::util;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiskKind {
    Ssd,
    Hdd,
    Partition,
    Virtual,
    #[default]
    Unknown,
}

impl DiskKind {
    pub fn label(self) -> &'static str {
        match self {
            DiskKind::Ssd => "SSD/Flash",
            DiskKind::Hdd => "HDD",
            DiskKind::Partition => "Partition",
            DiskKind::Virtual => "Virtual",
            DiskKind::Unknown => "Disk",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DiskDevice {
    pub name: String,
    pub model: Option<String>,
    pub kind: DiskKind,
    pub size_bytes: u64,
    pub read_bps: Option<f64>,
    pub write_bps: Option<f64>,
    pub read_iops: Option<f64>,
    pub write_iops: Option<f64>,
    pub temp_c: Option<f64>,
    pub mountpoint: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MountInfo {
    pub source: String,
    pub mountpoint: String,
    pub fstype: String,
    pub dev_name: Option<String>,
    pub total: u64,
    pub used: u64,
    pub avail: u64,
    pub pct: f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct DiskStat {
    read_sectors: u64,
    write_sectors: u64,
    read_ios: u64,
    write_ios: u64,
}

#[derive(Clone, Copy)]
struct PrevStat {
    stat: DiskStat,
    at: Instant,
}

/// Everything needed to describe one block device or partition.
struct DeviceSpec<'a> {
    name: &'a str,
    stat_path: PathBuf,
    kind: DiskKind,
    model: Option<String>,
    size_sectors: u64,
}

pub struct DiskCollector {
    prev: HashMap<String, PrevStat>,
    warned_mounts: bool,
}

impl DiskCollector {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
            warned_mounts: false,
        }
    }

    pub fn sample(&mut self, logs: &mut Vec<LogMsg>) -> (Vec<DiskDevice>, Vec<MountInfo>) {
        let mounts = match read_mounts() {
            Some(mounts) => mounts,
            None => {
                if !self.warned_mounts {
                    self.warned_mounts = true;
                    logs.push(LogMsg::warn("disk", "/proc/self/mountinfo is not readable"));
                }
                Vec::new()
            }
        };
        let now = Instant::now();
        let mut devices = Vec::new();
        let mut sysfs_seen = false;
        for entry in util::list_dir("/sys/block") {
            sysfs_seen = true;
            if ["loop", "ram", "zram", "sr", "fd"]
                .iter()
                .any(|p| entry.starts_with(p))
            {
                continue;
            }
            let base = PathBuf::from("/sys/block").join(&entry);
            let rotational = util::read_u64(base.join("queue/rotational")).unwrap_or(0) == 1;
            let model = util::read_str(base.join("device/model"));
            let size_sectors = util::read_u64(base.join("size")).unwrap_or(0);
            let kind = if entry.starts_with("dm-") || entry.starts_with("md") {
                DiskKind::Virtual
            } else if rotational {
                DiskKind::Hdd
            } else {
                DiskKind::Ssd
            };
            devices.push(self.device(
                DeviceSpec {
                    name: &entry,
                    stat_path: base.join("stat"),
                    kind,
                    model: model.clone(),
                    size_sectors,
                },
                &mounts,
                now,
            ));

            // Partitions live as subdirectories with a `partition` attribute.
            for part in util::list_dir(&base) {
                let pdir = base.join(&part);
                if !pdir.join("partition").exists() {
                    continue;
                }
                let psize = util::read_u64(pdir.join("size")).unwrap_or(0);
                devices.push(self.device(
                    DeviceSpec {
                        name: &part,
                        stat_path: pdir.join("stat"),
                        kind: DiskKind::Partition,
                        model: model.clone(),
                        size_sectors: psize,
                    },
                    &mounts,
                    now,
                ));
            }
        }
        // Some sandboxes hide /sys/block entirely; /proc/partitions still gives
        // the device inventory and sizes, just without I/O counters.
        if !sysfs_seen {
            devices.extend(self.proc_partitions(&mounts));
        }
        devices.sort_by(|a, b| a.name.cmp(&b.name));
        (devices, mounts)
    }

    /// Fallback inventory from /proc/partitions (sizes only, no I/O stats).
    fn proc_partitions(&mut self, mounts: &[MountInfo]) -> Vec<DiskDevice> {
        let Some(text) = util::read_str("/proc/partitions") else {
            return Vec::new();
        };
        let entries = parse_proc_partitions(&text);
        let names: Vec<String> = entries.iter().map(|(n, _)| n.clone()).collect();
        entries
            .into_iter()
            .map(|(name, blocks)| {
                let is_partition = names.iter().any(|other| {
                    other != &name && name.starts_with(other.as_str()) && {
                        let rest = &name[other.len()..];
                        rest.starts_with('p') || rest.starts_with(|c: char| c.is_ascii_digit())
                    }
                });
                let kind = if name.starts_with("dm-") || name.starts_with("md") {
                    DiskKind::Virtual
                } else if is_partition {
                    DiskKind::Partition
                } else {
                    DiskKind::Unknown
                };
                let mount = mounts
                    .iter()
                    .find(|m| m.dev_name.as_deref() == Some(name.as_str()));
                DiskDevice {
                    name,
                    model: None,
                    kind,
                    size_bytes: blocks.saturating_mul(1024),
                    read_bps: None,
                    write_bps: None,
                    read_iops: None,
                    write_iops: None,
                    temp_c: None,
                    mountpoint: mount.map(|m| m.mountpoint.clone()),
                }
            })
            .collect()
    }

    fn device(&mut self, spec: DeviceSpec, mounts: &[MountInfo], now: Instant) -> DiskDevice {
        let DeviceSpec {
            name,
            stat_path,
            kind,
            model,
            size_sectors,
        } = spec;
        let stat = util::read_str(stat_path).map(|s| parse_stat(&s));
        let (read_bps, write_bps, read_iops, write_iops) = match (stat, self.prev.get(name)) {
            (Some(stat), Some(prev)) => {
                let secs = now.duration_since(prev.at).as_secs_f64().max(0.001);
                (
                    Some(
                        stat.read_sectors.saturating_sub(prev.stat.read_sectors) as f64 * 512.0
                            / secs,
                    ),
                    Some(
                        stat.write_sectors.saturating_sub(prev.stat.write_sectors) as f64 * 512.0
                            / secs,
                    ),
                    Some(stat.read_ios.saturating_sub(prev.stat.read_ios) as f64 / secs),
                    Some(stat.write_ios.saturating_sub(prev.stat.write_ios) as f64 / secs),
                )
            }
            (Some(_), None) => (Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            (None, _) => (None, None, None, None),
        };
        if let Some(stat) = stat {
            self.prev
                .insert(name.to_string(), PrevStat { stat, at: now });
        }

        let mount = mounts.iter().find(|m| m.dev_name.as_deref() == Some(name));
        let temp_c = if kind == DiskKind::Partition {
            None
        } else {
            disk_temp(name)
        };
        DiskDevice {
            name: name.to_string(),
            model,
            kind,
            size_bytes: size_sectors.saturating_mul(512),
            read_bps,
            write_bps,
            read_iops,
            write_iops,
            temp_c,
            mountpoint: mount.map(|m| m.mountpoint.clone()),
        }
    }
}

/// /sys/block/<dev>/stat:
/// read ios, read merges, read sectors, read ticks, write ios, write merges,
/// write sectors, write ticks, in flight, io ticks, weighted ticks
fn parse_stat(text: &str) -> DiskStat {
    let f: Vec<u64> = text
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    if f.len() < 8 {
        return DiskStat::default();
    }
    DiskStat {
        read_ios: f[0],
        read_sectors: f[2],
        write_ios: f[4],
        write_sectors: f[6],
    }
}

/// Parse /proc/partitions rows: major minor #blocks name.
fn parse_proc_partitions(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let _major = fields.next()?;
            let _minor = fields.next()?;
            let blocks: u64 = fields.next()?.parse().ok()?;
            let name = fields.next()?.to_string();
            if ["loop", "ram", "zram", "sr", "fd"]
                .iter()
                .any(|p| name.starts_with(p))
            {
                return None;
            }
            Some((name, blocks))
        })
        .collect()
}

fn statvfs(path: &str) -> Option<(u64, u64, u64)> {
    let c_path = CString::new(path).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    let bsize = st.f_frsize as u64;
    let total = st.f_blocks as u64 * bsize;
    let free = st.f_bfree as u64 * bsize;
    let avail = st.f_bavail as u64 * bsize;
    Some((total, total.saturating_sub(free), avail))
}

const PSEUDO_FS: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "tmpfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "bpf",
    "tracefs",
    "debugfs",
    "securityfs",
    "configfs",
    "fusectl",
    "mqueue",
    "hugetlbfs",
    "ramfs",
    "autofs",
    "binfmt_misc",
    "efivarfs",
    "nsfs",
    "rpc_pipefs",
    "squashfs",
];

/// Parse /proc/self/mountinfo and keep real filesystems with a statvfs result.
fn read_mounts() -> Option<Vec<MountInfo>> {
    let text = util::read_str("/proc/self/mountinfo")?;
    let mut out: Vec<MountInfo> = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some(sep) = parts.iter().position(|p| *p == "-") else {
            continue;
        };
        if parts.len() < sep + 3 || parts.len() < 5 {
            continue;
        }
        let majmin = parts[2];
        let mountpoint = unescape_mount(parts[4]);
        let fstype = parts[sep + 1].to_string();
        let source = unescape_mount(parts[sep + 2]);
        if PSEUDO_FS.contains(&fstype.as_str()) {
            continue;
        }
        // Container bind mounts of /proc, /sys, /dev and /run would otherwise
        // duplicate the root filesystem many times over.
        if mountpoint != "/" {
            if fstype == "bind" || fstype == "none" {
                continue;
            }
            let noisy = ["/proc", "/sys", "/dev", "/run"];
            if noisy
                .iter()
                .any(|p| mountpoint == *p || mountpoint.starts_with(&format!("{p}/")))
            {
                continue;
            }
        }
        let Some((total, used, avail)) = statvfs(&mountpoint) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        if out.iter().any(|m| m.mountpoint == mountpoint) {
            continue;
        }
        let dev_name = std::fs::canonicalize(format!("/sys/dev/block/{majmin}"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        out.push(MountInfo {
            source,
            mountpoint,
            fstype,
            dev_name,
            total,
            used,
            avail,
            pct: util::percent(used, total),
        });
    }
    out.sort_by(|a, b| a.mountpoint.cmp(&b.mountpoint));
    Some(out)
}

/// mountinfo escapes spaces and a few other characters as octal.
fn unescape_mount(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 4], 8) {
                out.push(v as char);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn disk_temp(name: &str) -> Option<f64> {
    // Direct hwmon child of the block device (NVMe, SATA with drivetemp).
    let base = PathBuf::from("/sys/block").join(name).join("device");
    for hw in util::list_dir(base.join("hwmon")) {
        for entry in util::list_dir(base.join("hwmon").join(&hw)) {
            if entry.starts_with("temp") && entry.ends_with("_input") {
                if let Some(milli) = util::read_f64(base.join("hwmon").join(&hw).join(&entry)) {
                    if milli > 0.0 {
                        return Some(milli / 1000.0);
                    }
                }
            }
        }
    }
    // Global hwmon fallback for nvme/drivetemp chips, matched by sysfs path.
    let controller = name.split('p').next().unwrap_or(name);
    for (dir, chip) in hwmon_dirs() {
        if chip != "nvme" && chip != "drivetemp" {
            continue;
        }
        let target = std::fs::canonicalize(dir.join("device"))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if target.contains(controller) {
            for entry in util::list_dir(&dir) {
                if entry.starts_with("temp") && entry.ends_with("_input") {
                    if let Some(milli) = util::read_f64(dir.join(&entry)) {
                        if milli > 0.0 {
                            return Some(milli / 1000.0);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Pick the disk a widget should show.
pub fn select<'a>(devices: &'a [DiskDevice], configured: &str) -> Option<&'a DiskDevice> {
    if configured != "auto" {
        if let Some(dev) = devices.iter().find(|d| d.name == configured) {
            return Some(dev);
        }
    }
    devices
        .iter()
        .find(|d| d.mountpoint.as_deref() == Some("/"))
        .or_else(|| devices.iter().find(|d| d.kind != DiskKind::Partition))
        .or_else(|| devices.first())
}

/// The filesystem to show for capacity: the selected device's mount, else root.
pub fn space_for<'a>(
    device: Option<&'a DiskDevice>,
    mounts: &'a [MountInfo],
) -> Option<&'a MountInfo> {
    if let Some(dev) = device {
        if let Some(mnt) = &dev.mountpoint {
            if let Some(m) = mounts.iter().find(|m| &m.mountpoint == mnt) {
                return Some(m);
            }
        }
    }
    mounts
        .iter()
        .find(|m| m.mountpoint == "/")
        .or_else(|| mounts.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_block_stat_fields() {
        let s = parse_stat("100 0 800 10 50 0 400 5 0 0 0\n");
        assert_eq!(s.read_ios, 100);
        assert_eq!(s.read_sectors, 800);
        assert_eq!(s.write_ios, 50);
        assert_eq!(s.write_sectors, 400);
    }

    #[test]
    fn short_stat_is_default() {
        let s = parse_stat("1 2 3");
        assert_eq!(s.read_ios, 0);
    }

    #[test]
    fn parses_proc_partitions() {
        let text = "major minor  #blocks  name\n\n 179        0   61071360 mmcblk0\n 179        1     524288 mmcblk0p1\n 253        0   10485760 dm-0\n";
        let parts = parse_proc_partitions(text);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], ("mmcblk0".to_string(), 61_071_360));
        assert_eq!(parts[1].0, "mmcblk0p1");
        assert_eq!(parts[2].0, "dm-0");
    }

    #[test]
    fn mountinfo_octal_escapes_are_decoded() {
        assert_eq!(unescape_mount("/mnt/my\\040disk"), "/mnt/my disk");
        assert_eq!(unescape_mount("/plain"), "/plain");
    }

    #[test]
    fn selection_prefers_root_device() {
        let mk = |name: &str, mount: Option<&str>, kind| DiskDevice {
            name: name.into(),
            mountpoint: mount.map(|m| m.into()),
            kind,
            ..Default::default()
        };
        let devs = vec![
            mk("sda", None, DiskKind::Ssd),
            mk("sda1", Some("/"), DiskKind::Partition),
        ];
        assert_eq!(select(&devs, "auto").unwrap().name, "sda1");
        assert_eq!(select(&devs, "sda").unwrap().name, "sda");
    }
}
