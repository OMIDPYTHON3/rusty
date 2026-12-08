//! Background sampling thread. Collects snapshots off the UI thread at the
//! fastest interval requested by the dashboard (or the global interval) and
//! hands the latest one to the renderer.

use crate::collect::{Collector, Snapshot};
use crate::config::{Config, SharedConfig, WidgetId};
use crate::ping::PingProber;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub struct Sampler {
    rx: Receiver<Snapshot>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Sampler {
    pub fn spawn(
        config: SharedConfig,
        want_processes: Arc<AtomicBool>,
        force: Arc<AtomicBool>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = shutdown.clone();
        let handle = thread::Builder::new()
            .name("strata-sampler".into())
            .spawn(move || {
                let prober = PingProber::spawn(config.clone());
                let mut collector = Collector::new();
                while !thread_shutdown.load(Ordering::Relaxed) {
                    let cfg = config.read().unwrap_or_else(|e| e.into_inner()).clone();
                    let interval = sample_interval(&cfg);
                    let want = want_processes.load(Ordering::Relaxed);
                    let snapshot = collector.sample(want, prober.state());
                    if tx.send(snapshot).is_err() {
                        break;
                    }
                    force.store(false, Ordering::Relaxed);
                    let until = Instant::now() + Duration::from_millis(interval);
                    while !thread_shutdown.load(Ordering::Relaxed) && !force.load(Ordering::Relaxed)
                    {
                        let remaining = until.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        thread::sleep(remaining.min(Duration::from_millis(25)));
                    }
                }
            })
            .ok();
        Self {
            rx,
            shutdown,
            handle,
        }
    }

    /// Take the most recent pending snapshot, discarding older ones. The UI
    /// only needs current values; histories are maintained by the app.
    pub fn latest(&self) -> Option<Snapshot> {
        let mut last = None;
        while let Ok(snapshot) = self.rx.try_recv() {
            last = Some(snapshot);
        }
        last
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The sampler runs as fast as the fastest consumer needs it.
fn sample_interval(cfg: &Config) -> u64 {
    let mut ms = cfg.general.refresh_ms;
    for widget in WidgetId::ALL {
        if cfg.widget_enabled(widget) {
            ms = ms.min(cfg.refresh_for(widget));
        }
    }
    ms.clamp(250, 60_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_follows_fastest_widget() {
        let mut cfg = Config::default();
        cfg.general.refresh_ms = 2000;
        cfg.widgets.network.refresh_ms = 500;
        assert_eq!(sample_interval(&cfg), 500);
        cfg.widgets.network.enabled = false;
        assert_eq!(sample_interval(&cfg), 2000);
    }

    #[test]
    fn interval_is_clamped() {
        let mut cfg = Config::default();
        cfg.general.refresh_ms = 1;
        for widget in WidgetId::ALL {
            cfg.widgets.get_mut(widget).refresh_ms = 0;
        }
        assert_eq!(sample_interval(&cfg), 250);
    }
}
