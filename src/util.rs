//! Small shared helpers: sysfs/proc reads, formatting, XDG paths.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Read a text file and trim trailing whitespace/newlines.
pub fn read_str(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Read a numeric sysfs/proc value.
pub fn read_u64(path: impl AsRef<Path>) -> Option<u64> {
    read_str(path)?.parse::<u64>().ok()
}

pub fn read_f64(path: impl AsRef<Path>) -> Option<f64> {
    read_str(path)?.parse::<f64>().ok()
}

/// List entries of a directory, ignoring errors and sorting for determinism.
pub fn list_dir(path: impl AsRef<Path>) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(path)
        .ok()
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Binary byte formatting used for memory and storage capacities.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Decimal byte rate, used for network throughput so the labels match
/// the conventional KB/s and MB/s units.
pub fn format_rate(bytes_per_sec: f64) -> String {
    let v = bytes_per_sec.max(0.0);
    if v >= 1_000_000.0 {
        format!("{:.1} MB/s", v / 1_000_000.0)
    } else if v >= 1_000.0 {
        format!("{:.1} KB/s", v / 1_000.0)
    } else {
        format!("{v:.0} B/s")
    }
}

/// Frequency in MHz rendered as MHz below 1000 and GHz above.
pub fn format_mhz(mhz: f64) -> String {
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0} MHz")
    }
}

/// HH:MM:SS for uptime and short durations.
pub fn format_duration(secs: u64) -> String {
    let days = secs / 86_400;
    let h = (secs % 86_400) / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if days > 0 {
        format!("{days}d {h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

/// Local wall-clock time for log lines.
pub fn clock_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // localtime_r converts to the user's timezone; fall back to UTC math if
    // it fails (which would mean a broken TZ database).
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        let tod = secs.rem_euclid(86_400) as u64;
        return format!("{:02}:{:02}:{:02}", tod / 3600, (tod % 3600) / 60, tod % 60);
    }
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

pub fn kernel_release() -> String {
    if let Some(release) = read_str("/proc/sys/kernel/osrelease") {
        return release;
    }
    // /proc may be restricted in sandboxes, but uname(2) still works.
    unsafe {
        let mut uts: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut uts) == 0 {
            let release = std::ffi::CStr::from_ptr(uts.release.as_ptr());
            return release.to_string_lossy().into_owned();
        }
    }
    "unknown".to_string()
}

pub fn hostname() -> String {
    read_str("/proc/sys/kernel/hostname")
        .or_else(|| read_str("/etc/hostname"))
        .unwrap_or_else(|| "linux".to_string())
}

/// Parse /etc/os-release, which is standardized across distributions.
pub fn distro_name() -> String {
    let Some(text) = read_str("/etc/os-release").or_else(|| read_str("/usr/lib/os-release")) else {
        return "Linux".to_string();
    };
    let mut pretty = None;
    let mut name = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
            pretty = Some(v.trim_matches('"').to_string());
        } else if let Some(v) = line.strip_prefix("NAME=") {
            name = Some(v.trim_matches('"').to_string());
        }
    }
    pretty.or(name).unwrap_or_else(|| "Linux".to_string())
}

pub fn arch_label() -> &'static str {
    env::consts::ARCH
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// XDG config directory: $XDG_CONFIG_HOME/rusty or ~/.config/rusty
pub fn config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("rusty")
}

/// XDG state directory: $XDG_STATE_HOME/rusty or ~/.local/state/rusty
pub fn state_dir() -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local/state"))
        .join("rusty")
}

/// Percentage of used over total, guarded against division by zero.
pub fn percent(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 / total as f64 * 100.0
    }
}

pub fn ratio(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_human_readable() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GiB");
    }

    #[test]
    fn rates_use_decimal_units() {
        assert_eq!(format_rate(999.0), "999 B/s");
        assert_eq!(format_rate(1500.0), "1.5 KB/s");
        assert_eq!(format_rate(2_500_000.0), "2.5 MB/s");
    }

    #[test]
    fn frequency_switches_units() {
        assert_eq!(format_mhz(750.0), "750 MHz");
        assert_eq!(format_mhz(1510.0), "1.51 GHz");
    }

    #[test]
    fn durations_render_days_when_needed() {
        assert_eq!(format_duration(754), "00:12:34");
        assert_eq!(format_duration(90_061), "1d 01:01:01");
    }

    #[test]
    fn clock_is_hh_mm_ss() {
        let c = clock_now();
        assert_eq!(c.len(), 8, "{c}");
        assert_eq!(&c[2..3], ":");
        assert_eq!(&c[5..6], ":");
    }

    #[test]
    fn percentages_are_guarded() {
        assert_eq!(percent(1, 0), 0.0);
        assert_eq!(percent(1, 4), 25.0);
        assert_eq!(ratio(4, 4), 1.0);
    }
}
