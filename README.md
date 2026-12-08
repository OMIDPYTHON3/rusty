# Strata Monitor

A professional Linux system monitor for the terminal, written entirely in Rust.
Strata Monitor reads the kernel's own interfaces (`/proc`, `/sys`, hwmon,
thermal zones, powercap and DRM) and renders a fast, responsive dashboard with
[ratatui](https://ratatui.rs) and crossterm.

Dark background, neon green/cyan accents, ASCII-bordered panels, live meters and
history graphs. No daemon, no web server, no browser, no Docker, no root.

```
╭──────────────────────── Strata Monitor ────────────────────────╮
│▌ host - Ubuntu 24.04 LTS                    ● Live · 12% [LIVE]│
│[1 Overview] 2 Processes  3 Hardware  4 Storage  5 Network ...  │
│╭ CPU ─────────────────────────────╮ ╭ GPU ────────────────────╮ │
││Util:  12.4%  ███░░░░░░░░  C0 ...  │ │Util: 96%  ██████████    │ │
││V:     1.08 V                      │ │V:    0.87 V             │ │
││W:     5.2 W                       │ │Clk:  750 MHz            │ │
││Frq:   1.51 GHz                    │ │W:    9.0 W              │ │
│╰───────────────────────────────────╯ ╰─────────────────────────╯ │
│ ... Memory · Network · Disk ...                                  │
│ Uptime: 00:12:34 │ Load: 0.60 0.72 0.80 │ Temp: 59 °C            │
╰─────────────────────────────────────────────────────────────────╯
```

## Features

- **Hardware detection**: CPU vendor/model/architecture/cores, GPUs, RAM and
  swap, network interfaces, SSDs/HDDs/partitions, hwmon/thermal/powercap
  sensors. Anything the kernel does not expose is shown as `N/A`, never
  invented.
- **CPU**: utilization (total and per core), voltage, package power, frequency,
  PL1/PL2 limits, temperature and load average. Intel and AMD through
  cpufreq/hwmon/powercap RAPL, ARM SoCs through cpufreq/hwmon/thermal.
- **GPU**: utilization, voltage, clock, power, temperature, VRAM total/used/free
  for AMD (amdgpu), Intel (i915/xe) and NVIDIA (nouveau sysfs, or the optional
  `nvidia-smi` tool when installed).
- **Memory**: total, used, available and cached RAM; swap total/used.
- **Network**: per-interface RX/TX rates and totals, interface selection, live
  latency, packet loss and connection status. The probe is an unprivileged TCP
  connect (default `8.8.8.8:53`, configurable), not raw ICMP.
- **Storage**: read/write throughput, IOPS, capacity, used/available space,
  usage percentage and disk temperature when the kernel exposes it.
- **Fully customizable dashboard**: every widget and metric can be enabled,
  disabled, added, removed, reordered, given its own refresh interval, and
  pointed at a specific GPU/interface/disk - from inside the terminal.
- **XDG configuration** at `~/.config/strata-monitor/config.toml`, with automatic
  creation, validation, atomic updates, reset to defaults and persistence.
- **Low overhead**: sampling runs on a background thread; the UI redraws only
  when data or input changes; no polling loop at full speed.

## Requirements

- Linux (any distribution; nothing is Ubuntu-specific).
- x86_64 or aarch64 (other architectures build too, but only these two are
  cross-compilation targets).
- Rust 1.80+ to build. The produced binary needs only libc at runtime.

## Build

```sh
git clone <repo> && cd strata-monitor
cargo build --release
./target/release/strata-monitor
```

The release profile uses `opt-level = 3`, fat LTO, one codegen unit, symbol
stripping and `panic = "abort"`, producing a single executable.

### Install the toolchain per distribution

The Rust version shipped by some distributions is too old; `rustup` is
recommended when `cargo --version` is below 1.80.

| Distribution | Command |
|---|---|
| Debian / Ubuntu | `sudo apt install build-essential cargo rustc` |
| Fedora | `sudo dnf install gcc cargo rust` |
| RHEL / Rocky / Alma | `sudo dnf install gcc cargo rust` |
| Arch / Manjaro | `sudo pacman -S base-devel rust` |
| openSUSE | `sudo zypper install gcc cargo rust` |
| Alpine (musl) | `sudo apk add build-base cargo rust` |
| NixOS | `nix-shell -p cargo rustc gcc --run "cargo build --release"` |
| Void | `sudo xbps-install -S base-devel rust cargo` |
| Any distro | `curl https://sh.rustup.rs -sSf \| sh` |

### Install the binary

```sh
install -Dm755 target/release/strata-monitor ~/.local/bin/strata-monitor
# make sure ~/.local/bin is in PATH
```

There are no distribution packages; every distribution runs the same binary.

### Cross-compilation

Both target architectures are supported from either host:

```sh
# Build for the host architecture
cargo build --release

# x86_64 target (on an aarch64 host)
rustup target add x86_64-unknown-linux-gnu
sudo apt install gcc-x86-64-linux-gnu
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
  cargo build --release --target x86_64-unknown-linux-gnu

# aarch64 target (on an x86_64 host)
rustup target add aarch64-unknown-linux-gnu
sudo apt install gcc-aarch64-linux-gnu
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
  cargo build --release --target aarch64-unknown-linux-gnu
```

Outputs: `target/<triple>/release/strata-monitor`. Local builds are also copied
to `dist/` in this working tree.

For a fully static musl binary (optional):

```sh
rustup target add x86_64-unknown-linux-musl
sudo apt install musl-tools
cargo build --release --target x86_64-unknown-linux-musl
```

## Usage

```sh
strata-monitor                    # run
strata-monitor --config my.toml    # alternate configuration file
strata-monitor --reset-config     # restore defaults and exit
strata-monitor --version
strata-monitor --help
```

### Keyboard controls

| Key | Action |
|---|---|
| `q` / `Q` / `Ctrl+C` | Quit |
| `?` | Help overlay with the complete reference |
| `t` / `T` | Cycle theme (persisted) |
| `f` / `F` | Freeze / resume updates |
| `r` (or `R` outside Settings) | Refresh immediately |
| `Tab` / `Shift+Tab` | Next / previous section |
| `1` … `7` | Overview, Processes, Hardware, Storage, Network, Logs, Settings |
| Arrows / `k` `j` | Navigate or scroll |
| `PgUp` / `PgDn` / `Home` / `End` | Page / jump |
| `Enter` | Select, edit, bind device |
| `Space` | Enable / disable metric or widget |
| `a` | Add metric (Settings) |
| `Delete` | Remove metric, reset device, hide widget |
| `Shift+↑/↓` | Reorder widget or metric (Settings) |
| `/` | Filter processes (Processes) |
| `Esc` | Back / clear filter / close overlay |

## Configuration

All settings are stored under the XDG base directories:

- Config: `$XDG_CONFIG_HOME/strata-monitor/config.toml`
  (default `~/.config/strata-monitor/config.toml`)
- State: `$XDG_STATE_HOME/strata-monitor/` (last section, optional)

The file is created automatically on first start. The in-app Settings page
writes changes atomically. Corrupt files are preserved as `config.toml.invalid`
and replaced with defaults. See [docs/CONFIGURATION.md](docs/CONFIGURATION.md)
for the full reference.

## Hardware support and limitations

See [docs/HARDWARE.md](docs/HARDWARE.md) for the interface used by every metric
and the honest support matrix. Short version:

- Metrics the kernel does not expose are `N/A`; nothing is estimated or faked.
- CPU package power and PL1/PL2 need the powercap RAPL driver; on hardened
  systems `energy_uj` may be root-only (a log entry explains this).
- GPU metric coverage depends on the driver. AMD exposes the most via sysfs;
  NVIDIA needs `nvidia-smi` for utilization/VRAM (optional, not required);
  Intel exposes clocks and often temperature but not busy percentage.
- The ping is a TCP handshake probe, so it works without root and without
  `CAP_NET_RAW`; it measures reachability, not ICMP echo.

## Testing

47 automated tests cover `/proc` and `/sys` parsers with synthetic fixtures,
delta calculations, config round-trips/validation, themes, formatting, all
seven pages rendered at 40×8, 80×24, 100×30, 120×40 and 200×50, overlays,
keyboard flows and the process filter. A pseudo-terminal integration test
navigates every section, opens editors and exits cleanly.

Verified in this environment:

- aarch64, Ubuntu 24.04.5 LTS (running inside OpenCode Mobile's built-in
  Ubuntu on Android), 8-core ARM CPU, release and debug builds, full test suite
  and live pty session.
- x86_64 release binary cross-compiled successfully (not executed here: no
  x86_64 host or emulator was available).

The container used for development deliberately hides `/sys/class/net`,
`/sys/block`, hwmon and DRM, so those paths were exercised for their graceful
`N/A` behaviour, not with real devices. Intel/AMD CPUs and discrete GPUs were
not available to test; their collectors follow the documented kernel
interfaces but are marked untested in [docs/HARDWARE.md](docs/HARDWARE.md).

## Project layout

```
src/
  main.rs            terminal setup, CLI, event loop, panic-safe restore
  app/               application state (mod.rs), keys.rs, settings.rs, state.rs
  collect/           cpu, gpu, memory, network, disk, sensors, processes
  config.rs          TOML schema, validation, XDG persistence
  ping.rs            unprivileged TCP connectivity probe thread
  sampler.rs         background sampling thread and interval policy
  theme.rs           color themes
  ui/                frame chrome plus one module per page and shared widgets
  util.rs            sysfs reads, formatting, XDG paths
```

## License

MIT. See [LICENSE](LICENSE).
