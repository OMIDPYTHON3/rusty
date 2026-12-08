//! Connectivity probe. A dedicated thread performs an unprivileged TCP
//! connect probe (default 8.8.8.8:53, configurable). Latency is the TCP
//! handshake time, which needs no root privileges, unlike raw ICMP.
//! Packet loss is computed over a sliding window of the last probes.

use crate::config::SharedConfig;
use std::collections::VecDeque;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const WINDOW: usize = 20;
const PROBE_INTERVAL: Duration = Duration::from_secs(1);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Default)]
pub struct PingState {
    pub target: String,
    pub latency_ms: Option<f64>,
    pub loss_pct: f64,
    pub sent: u64,
    pub received: u64,
    pub connected: bool,
    pub error: Option<String>,
}

fn record(window: &mut VecDeque<bool>, state: &mut PingState, latency: Option<f64>) {
    let ok = latency.is_some();
    window.push_back(ok);
    while window.len() > WINDOW {
        window.pop_front();
    }
    state.sent += 1;
    if ok {
        state.received += 1;
        state.latency_ms = latency;
        state.connected = true;
        state.error = None;
    } else {
        state.latency_ms = None;
        state.connected = false;
    }
    state.loss_pct = if window.is_empty() {
        0.0
    } else {
        window.iter().filter(|ok| !**ok).count() as f64 / window.len() as f64 * 100.0
    };
}

fn probe(host: &str, port: u16) -> Result<f64, String> {
    let addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err("resolve: no addresses".to_string());
    }
    let mut last_err = String::from("connect failed");
    for addr in addrs {
        let start = Instant::now();
        match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(_stream) => return Ok(start.elapsed().as_secs_f64() * 1000.0),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

pub struct PingProber {
    state: Arc<Mutex<PingState>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl PingProber {
    pub fn spawn(config: SharedConfig) -> Self {
        let state = Arc::new(Mutex::new(PingState::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = state.clone();
        let thread_shutdown = shutdown.clone();
        let handle = thread::Builder::new()
            .name("strata-ping".into())
            .spawn(move || {
                let mut window: VecDeque<bool> = VecDeque::new();
                while !thread_shutdown.load(Ordering::Relaxed) {
                    let (host, port) = {
                        let cfg = config.read().unwrap_or_else(|e| e.into_inner());
                        (cfg.general.ping_host.clone(), cfg.general.ping_port)
                    };
                    let label = if port == 53 {
                        host.clone()
                    } else {
                        format!("{host}:{port}")
                    };
                    {
                        let mut st = thread_state.lock().unwrap_or_else(|e| e.into_inner());
                        if st.target != label {
                            st.target = label;
                            window.clear();
                        }
                    }
                    let result = probe(&host, port);
                    {
                        let mut st = thread_state.lock().unwrap_or_else(|e| e.into_inner());
                        record(&mut window, &mut st, result.as_ref().ok().copied());
                        if let Err(err) = &result {
                            st.error = Some(err.clone());
                        }
                    }
                    // Sleep in slices so shutdown stays responsive.
                    let until = Instant::now() + PROBE_INTERVAL;
                    while Instant::now() < until && !thread_shutdown.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            })
            .ok();
        Self {
            state,
            shutdown,
            handle,
        }
    }

    pub fn state(&self) -> PingState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for PingProber {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loss_is_computed_over_the_window() {
        let mut window = VecDeque::new();
        let mut state = PingState::default();
        record(&mut window, &mut state, Some(12.5));
        assert_eq!(state.latency_ms, Some(12.5));
        assert_eq!(state.loss_pct, 0.0);
        record(&mut window, &mut state, None);
        assert!(state.latency_ms.is_none());
        assert!(!state.connected);
        assert!((state.loss_pct - 50.0).abs() < 0.01);
        assert_eq!(state.sent, 2);
        assert_eq!(state.received, 1);
    }

    #[test]
    fn window_is_bounded() {
        let mut window = VecDeque::new();
        let mut state = PingState::default();
        for _ in 0..(WINDOW * 2) {
            record(&mut window, &mut state, Some(1.0));
        }
        assert_eq!(window.len(), WINDOW);
    }

    #[test]
    fn unreachable_target_reports_an_error() {
        // Port 1 on localhost is almost certainly closed; either way the
        // probe must return promptly with an error rather than panic.
        let result = probe("127.0.0.1", 1);
        assert!(result.is_err());
    }
}
