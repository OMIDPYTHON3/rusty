//! Memory and swap statistics from /proc/meminfo.

use crate::util;

#[derive(Clone, Debug, Default)]
pub struct MemorySnapshot {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub used: u64,
    pub buffers: u64,
    pub cached: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    pub swap_used: u64,
}

impl MemorySnapshot {
    pub fn used_pct(&self) -> f64 {
        util::percent(self.used, self.total)
    }

    pub fn swap_pct(&self) -> f64 {
        util::percent(self.swap_used, self.swap_total)
    }
}

pub fn sample() -> MemorySnapshot {
    match util::read_str("/proc/meminfo") {
        Some(text) => parse_meminfo(&text),
        None => MemorySnapshot::default(),
    }
}

/// Parse meminfo text. Values are in kB in the kernel interface and are
/// converted to bytes here.
pub fn parse_meminfo(text: &str) -> MemorySnapshot {
    let mut values: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
    for line in text.lines() {
        if let Some((key, rest)) = line.split_once(':') {
            if let Some(num) = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
            {
                values.insert(key.trim(), num.saturating_mul(1024));
            }
        }
    }
    let total = values.get("MemTotal").copied().unwrap_or(0);
    let free = values.get("MemFree").copied().unwrap_or(0);
    let buffers = values.get("Buffers").copied().unwrap_or(0);
    let cached = values.get("Cached").copied().unwrap_or(0)
        + values.get("SReclaimable").copied().unwrap_or(0);
    let available = values
        .get("MemAvailable")
        .copied()
        .unwrap_or_else(|| free.saturating_add(buffers).saturating_add(cached));
    let used = total.saturating_sub(available);
    let swap_total = values.get("SwapTotal").copied().unwrap_or(0);
    let swap_free = values.get("SwapFree").copied().unwrap_or(0);
    MemorySnapshot {
        total,
        free,
        available,
        used,
        buffers,
        cached,
        swap_total,
        swap_free,
        swap_used: swap_total.saturating_sub(swap_free),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "MemTotal:       16384000 kB\nMemFree:         4096000 kB\nMemAvailable:    8192000 kB\nBuffers:          512000 kB\nCached:          2048000 kB\nSwapTotal:       2097152 kB\nSwapFree:        1048576 kB\n";

    #[test]
    fn parses_meminfo_values() {
        let m = parse_meminfo(SAMPLE);
        assert_eq!(m.total, 16_384_000 * 1024);
        assert_eq!(m.available, 8_192_000 * 1024);
        assert_eq!(m.used, (16_384_000 - 8_192_000) * 1024);
        assert_eq!(m.swap_used, 1_048_576 * 1024);
        assert!((m.used_pct() - 50.0).abs() < 0.01);
    }

    #[test]
    fn missing_swap_is_zero_not_a_crash() {
        let m = parse_meminfo("MemTotal: 100 kB\nMemFree: 50 kB\n");
        assert_eq!(m.swap_total, 0);
        assert_eq!(m.swap_pct(), 0.0);
    }
}
