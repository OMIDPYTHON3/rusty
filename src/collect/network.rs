//! Network interfaces and throughput from /proc/net/dev and /sys/class/net.

use crate::collect::LogMsg;
use crate::util;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct NetInterface {
    pub name: String,
    pub mac: Option<String>,
    pub state: String,
    pub speed_mbps: Option<u64>,
    pub mtu: Option<u64>,
    pub wireless: bool,
    pub virtual_dev: bool,
    pub carrier: Option<bool>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_rate: f64,
    pub tx_rate: f64,
}

impl NetInterface {
    pub fn is_up(&self) -> bool {
        self.state == "up" || self.state == "unknown"
    }

    pub fn kind(&self) -> &'static str {
        if self.name == "lo" {
            "loopback"
        } else if self.wireless {
            "wireless"
        } else if self.virtual_dev {
            "virtual"
        } else {
            "ethernet"
        }
    }
}

#[derive(Clone, Copy)]
struct Prev {
    rx: u64,
    tx: u64,
    at: Instant,
}

pub struct NetworkCollector {
    prev: HashMap<String, Prev>,
    warned: bool,
}

impl NetworkCollector {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
            warned: false,
        }
    }

    pub fn sample(&mut self, logs: &mut Vec<LogMsg>) -> Vec<NetInterface> {
        let Some(text) = util::read_str("/proc/net/dev") else {
            if !self.warned {
                self.warned = true;
                logs.push(LogMsg::error("net", "/proc/net/dev is not readable"));
            }
            return Vec::new();
        };
        let now = Instant::now();
        let mut out = Vec::new();
        for line in text.lines() {
            let Some((name, rest)) = line.split_once(':') else {
                continue;
            };
            let name = name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            let fields: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if fields.len() < 16 {
                continue;
            }
            // rx: bytes packets errs drop fifo frame compressed multicast
            // tx: bytes packets errs drop fifo colls carrier compressed
            let rx_bytes = fields[0];
            let tx_bytes = fields[8];
            let base = format!("/sys/class/net/{name}");
            let state =
                util::read_str(format!("{base}/operstate")).unwrap_or_else(|| "unknown".into());
            let mac =
                util::read_str(format!("{base}/address")).filter(|m| m != "00:00:00:00:00:00");
            let speed_mbps = util::read_u64(format!("{base}/speed")).filter(|s| *s > 0);
            let mtu = util::read_u64(format!("{base}/mtu"));
            let wireless = std::path::Path::new(&format!("{base}/wireless")).exists()
                || std::path::Path::new(&format!("{base}/phy80211")).exists();
            let virtual_dev = !std::path::Path::new(&format!("{base}/device")).exists();
            let carrier = util::read_str(format!("{base}/carrier")).map(|v| v == "1");
            let (rx_rate, tx_rate) = match self.prev.get(&name) {
                Some(p) => {
                    let secs = now.duration_since(p.at).as_secs_f64().max(0.001);
                    (
                        rx_bytes.saturating_sub(p.rx) as f64 / secs,
                        tx_bytes.saturating_sub(p.tx) as f64 / secs,
                    )
                }
                None => (0.0, 0.0),
            };
            self.prev.insert(
                name.clone(),
                Prev {
                    rx: rx_bytes,
                    tx: tx_bytes,
                    at: now,
                },
            );
            out.push(NetInterface {
                name,
                mac,
                state,
                speed_mbps,
                mtu,
                wireless,
                virtual_dev,
                carrier,
                rx_bytes,
                tx_bytes,
                rx_rate,
                tx_rate,
            });
        }
        out.sort_by(|a, b| {
            let key = |n: &NetInterface| (n.name == "lo", !n.is_up(), n.name.clone());
            key(a).cmp(&key(b))
        });
        out
    }
}

/// Pick the interface a widget should show: an explicit name when it still
/// exists, otherwise the first non-loopback interface that is up, then any.
pub fn select<'a>(interfaces: &'a [NetInterface], configured: &str) -> Option<&'a NetInterface> {
    if configured != "auto" {
        if let Some(iface) = interfaces.iter().find(|i| i.name == configured) {
            return Some(iface);
        }
    }
    interfaces
        .iter()
        .find(|i| i.name != "lo" && i.is_up())
        .or_else(|| interfaces.iter().find(|i| i.name != "lo"))
        .or_else(|| interfaces.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_prefers_a_real_up_interface() {
        let mk = |name: &str, state: &str| NetInterface {
            name: name.into(),
            state: state.into(),
            ..Default::default()
        };
        let ifaces = vec![mk("lo", "unknown"), mk("wlan0", "down"), mk("eth0", "up")];
        assert_eq!(select(&ifaces, "auto").unwrap().name, "eth0");
        assert_eq!(select(&ifaces, "wlan0").unwrap().name, "wlan0");
        assert_eq!(select(&ifaces, "missing").unwrap().name, "eth0");
        assert_eq!(select(&ifaces, "lo").unwrap().name, "lo");
    }
}
