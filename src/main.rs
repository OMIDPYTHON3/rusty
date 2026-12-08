//! Strata Monitor: a professional, lightweight Linux system monitor TUI.
//!
//! The binary has no daemon and no GUI: it samples /proc, /sys, hwmon,
//! thermal zones, powercap and DRM directly, renders with ratatui, and
//! persists all customization in ~/.config/strata-monitor/config.toml.

mod app;
mod collect;
mod config;
mod ping;
mod sampler;
mod theme;
mod ui;
mod util;

use app::App;
use config::SharedConfig;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::error::Error;
use std::io::{self, stdout, Stdout};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

fn main() {
    match run() {
        Ok(()) => {}
        Err(err) => {
            eprintln!("strata-monitor: {err}");
            std::process::exit(1);
        }
    }
}

struct Args {
    config: Option<PathBuf>,
    reset: bool,
    help: bool,
    version: bool,
}

fn parse_args() -> Result<Args, Box<dyn Error>> {
    let mut args = Args {
        config: None,
        reset: false,
        help: false,
        version: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--config" | "-c" => {
                let value = it.next().ok_or("--config requires a path")?;
                args.config = Some(PathBuf::from(value));
            }
            "--reset-config" => args.reset = true,
            "--help" | "-h" => args.help = true,
            "--version" | "-V" => args.version = true,
            other => return Err(format!("unknown argument '{other}' (try --help)").into()),
        }
    }
    Ok(args)
}

fn print_help() {
    println!(
        "Strata Monitor {version} - Linux system monitor TUI

USAGE:
    strata-monitor [OPTIONS]

OPTIONS:
    -c, --config <PATH>   Use a specific configuration file
        --reset-config    Reset the configuration to defaults and exit
    -h, --help            Print this help
    -V, --version         Print version information

CONFIGURATION:
    Default: $XDG_CONFIG_HOME/strata-monitor/config.toml
             (~/.config/strata-monitor/config.toml)
    State:   $XDG_STATE_HOME/strata-monitor/

KEYS:
    q quit · ? help · t theme · f freeze · r refresh · Tab section
    1-7 jump to a section · arrows navigate · Enter select
    Space toggle · a add · Delete remove

Strata Monitor reads Linux kernel interfaces (/proc, /sys, hwmon,
thermal, powercap, DRM) and never requires root for ordinary monitoring.",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn run() -> Result<(), Box<dyn Error>> {
    let args = parse_args()?;
    if args.version {
        println!(
            "strata-monitor {} ({} {})",
            env!("CARGO_PKG_VERSION"),
            util::arch_label(),
            std::env::consts::OS
        );
        return Ok(());
    }
    if args.help {
        print_help();
        return Ok(());
    }

    let config_path = args.config.unwrap_or_else(config::default_config_path);
    if args.reset {
        config::reset(&config_path)?;
        println!("Configuration reset to defaults: {}", config_path.display());
        return Ok(());
    }

    let loaded = config::load_or_create(&config_path);
    let shared: SharedConfig = Arc::new(RwLock::new(loaded.config.clone()));
    let state_dir = util::state_dir();
    let mut app = App::new(loaded, shared.clone(), config_path, state_dir);
    let sampler = sampler::Sampler::spawn(
        shared,
        app.want_processes.clone(),
        app.force_refresh.clone(),
    );

    install_panic_hook();
    let mut session = TerminalSession::open()?;
    while !app.quit {
        app.tick();
        if let Some(snapshot) = sampler.latest() {
            app.ingest(snapshot);
        }
        if app.needs_redraw {
            session.terminal.draw(|frame| ui::draw(frame, &app))?;
            app.needs_redraw = false;
        }
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => app.on_key(key),
                Event::Resize(_, _) => app.needs_redraw = true,
                _ => {}
            }
        }
    }
    app.save_session();
    drop(sampler);
    drop(session);
    Ok(())
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
        previous(info);
    }));
}

/// Restores the terminal on normal exit and on panic (the panic hook covers
/// the abort case used by the release profile).
struct TerminalSession {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalSession {
    fn open() -> io::Result<Self> {
        enable_raw_mode()?;
        execute!(stdout(), EnterAlternateScreen, crossterm::cursor::Hide)?;
        let terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    }
}
