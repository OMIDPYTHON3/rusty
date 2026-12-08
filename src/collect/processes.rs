//! Process list from /proc/[pid]/stat. CPU percentages are deltas between
//! samples, normalized so 100% means one fully busy core.

use crate::collect::LogMsg;
use crate::util;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct ProcessInfo {
    pub pid: i32,
    pub name: String,
    pub state: char,
    pub cpu_pct: f64,
    pub rss_kb: u64,
    pub threads: u32,
}

pub struct ProcessCollector {
    prev: HashMap<i32, u64>,
    prev_total: Option<u64>,
    page_size: u64,
    warned: bool,
}

impl ProcessCollector {
    pub fn new() -> Self {
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        Self {
            prev: HashMap::new(),
            prev_total: None,
            page_size: if page_size > 0 {
                page_size as u64
            } else {
                4096
            },
            warned: false,
        }
    }

    pub fn sample(&mut self, logs: &mut Vec<LogMsg>) -> Vec<ProcessInfo> {
        let total = read_total_ticks();
        let ncpu = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1) as f64;
        let delta_total = match (self.prev_total, total) {
            (Some(prev), Some(cur)) if cur > prev => cur - prev,
            _ => 0,
        };
        if delta_total == 0 && !self.warned {
            // First sample: percentages are zero until a second sample exists.
            self.warned = true;
            logs.push(LogMsg::info(
                "proc",
                "process CPU percentages appear after the second sample",
            ));
        }
        let mut out = Vec::new();
        let mut next: HashMap<i32, u64> = HashMap::new();
        for entry in util::list_dir("/proc") {
            let Ok(pid) = entry.parse::<i32>() else {
                continue;
            };
            let Some(text) = util::read_str(format!("/proc/{pid}/stat")) else {
                continue;
            };
            let Some(stat) = parse_stat(&text) else {
                continue;
            };
            next.insert(pid, stat.ticks);
            let cpu_pct = match (self.prev.get(&pid), delta_total) {
                (Some(prev_ticks), d) if d > 0 && stat.ticks >= *prev_ticks => {
                    (stat.ticks - prev_ticks) as f64 / d as f64 * ncpu * 100.0
                }
                _ => 0.0,
            };
            out.push(ProcessInfo {
                pid,
                name: stat.name,
                state: stat.state,
                cpu_pct: cpu_pct.clamp(0.0, 100.0 * ncpu),
                rss_kb: stat.rss_pages.saturating_mul(self.page_size) / 1024,
                threads: stat.threads,
            });
        }
        self.prev = next;
        self.prev_total = total;
        out.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.rss_kb.cmp(&a.rss_kb))
        });
        out
    }
}

struct ParsedStat {
    name: String,
    state: char,
    ticks: u64,
    threads: u32,
    rss_pages: u64,
}

/// /proc/<pid>/stat has a comm field that may contain spaces and parentheses,
/// so parse from the last ')' instead of splitting naively.
fn parse_stat(text: &str) -> Option<ParsedStat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    if close <= open {
        return None;
    }
    let name = text[open + 1..close].to_string();
    let rest: Vec<&str> = text[close + 1..].split_whitespace().collect();
    if rest.len() < 22 {
        return None;
    }
    let state = rest[0].chars().next().unwrap_or('?');
    let utime: u64 = rest[11].parse().ok()?;
    let stime: u64 = rest[12].parse().ok()?;
    let threads: u32 = rest[17].parse().unwrap_or(0);
    let rss_pages: u64 = rest[21].parse().unwrap_or(0);
    Some(ParsedStat {
        name,
        state,
        ticks: utime + stime,
        threads,
        rss_pages,
    })
}

fn read_total_ticks() -> Option<u64> {
    let text = util::read_str("/proc/stat")?;
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let total: u64 = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse::<u64>().ok())
        .take(8)
        .sum();
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_with_spaces_and_parens() {
        let line = "42 (my (weird) process) S 1 42 42 0 -1 4194560 100 0 0 0 10 20 0 0 20 0 3 0 100 12345 678 0 0 0 0 0 0 0 0 0 0 0 0 0";
        let stat = parse_stat(line).unwrap();
        assert_eq!(stat.name, "my (weird) process");
        assert_eq!(stat.state, 'S');
        assert_eq!(stat.ticks, 30);
        assert_eq!(stat.threads, 3);
        assert_eq!(stat.rss_pages, 678);
        let open = line.find('(').unwrap();
        let close = line.rfind(')').unwrap();
        assert!(close > open);
    }

    #[test]
    fn rejects_truncated_lines() {
        assert!(parse_stat("1 (short) R 1 2 3").is_none());
        assert!(parse_stat("no parens").is_none());
    }
}
