# Configuration

Strata Monitor follows the XDG Base Directory specification:

| Purpose | Path |
|---|---|
| Configuration | `$XDG_CONFIG_HOME/strata-monitor/config.toml` (default `~/.config/strata-monitor/config.toml`) |
| State | `$XDG_STATE_HOME/strata-monitor/session.toml` (default `~/.local/state/strata-monitor/session.toml`) |

`XDG_CONFIG_HOME` and `XDG_STATE_HOME` are honored only when they contain
absolute paths, as the specification requires. A custom configuration file can
be passed with `--config PATH`; it is created there if missing.

The file is created automatically with defaults on first start. Every change
made in the Settings page is written immediately with an atomic
write-temp-then-rename, and is picked up by the sampler thread without a
restart.

## Validation and recovery

On load, values are repaired rather than trusted blindly:

- `refresh_ms` is clamped to 250–60000 ms.
- `history_points` is clamped to 10–600.
- An unknown `theme` falls back to `strata`.
- An empty `ping_host` becomes `8.8.8.8`; port 0 becomes 53.
- Duplicate/unknown widget ids are removed from `order`; missing widgets are
  appended.
- Per-widget refresh intervals are clamped (0 means "follow global").
- Unknown or duplicate metric ids are removed from each widget.

A file that is not valid TOML is preserved as `config.toml.invalid` and replaced
with defaults; the event is recorded on the Logs page. `--reset-config` (or
`R` in the Settings page) restores all defaults.

## Default file

```toml
[general]
refresh_ms = 1000        # global sampling interval, 250..60000
theme = "strata"         # strata | amber | ocean | mono | magenta
ping_host = "8.8.8.8"     # TCP probe destination
ping_port = 53           # TCP probe port
history_points = 80      # graph samples kept per metric (10..600)
show_footer = true       # key hints at the bottom
compact = false          # compact panels: no meters/graphs

[dashboard]
order = ["cpu", "gpu", "memory", "network", "disk"]

[widgets.cpu]
enabled = true
refresh_ms = 0           # 0 = use general.refresh_ms
device = "auto"          # not used for CPU
metrics = [
  "util", "voltage", "power", "freq", "pl1", "pl2",
  "temp", "load", "cores", "graph",
]
compact = false

[widgets.gpu]
enabled = true
refresh_ms = 0
device = "auto"          # "auto" or a detected GPU model
metrics = ["util", "voltage", "clock", "power", "temp", "vram", "graph"]
compact = false

[widgets.memory]
enabled = true
refresh_ms = 0
device = "auto"          # not used for memory
metrics = ["ram", "swap"]
compact = false

[widgets.network]
enabled = true
refresh_ms = 0
device = "auto"          # "auto" or an interface name, e.g. "wlan0"
metrics = ["down", "up", "totals", "ping", "loss", "status", "graph"]
compact = false

[widgets.disk]
enabled = true
refresh_ms = 0
device = "auto"          # "auto" or e.g. "nvme0n1" / "sda1"
metrics = ["io", "iops", "space", "temp", "graph"]
compact = false
```

## Fields

### `[general]`

| Key | Type | Meaning |
|---|---|---|
| `refresh_ms` | integer | Global sample interval in milliseconds. The sampler runs at the fastest interval requested by any enabled widget. |
| `theme` | string | Color theme: `strata` (green/cyan), `amber`, `ocean`, `mono`, `magenta`. `t` cycles and saves it. |
| `ping_host` | string | Host probed for latency/loss. Accepts IPv4, IPv6 or a DNS name. |
| `ping_port` | integer | TCP port used for the probe. Default 53 because `8.8.8.8:53` answers without root. |
| `history_points` | integer | Number of samples retained for the history graphs. |
| `show_footer` | bool | Show the keyboard hint line. |
| `compact` | bool | Compact every panel (widget-level `compact` also applies). |

### `[dashboard]`

| Key | Meaning |
|---|---|
| `order` | Widget draw order. Reorder with `Shift+↑/↓` in Settings. All five widgets are always listed; `enabled` controls visibility. |

### `[widgets.<id>]`

| Key | Meaning |
|---|---|
| `enabled` | Show the widget on the Overview dashboard. |
| `refresh_ms` | Widget-specific interval; `0` follows `general.refresh_ms`. Each panel is gated independently. |
| `device` | `auto` or a detected device name (GPU model, network interface, disk). Values come from the Device picker in Settings, or `Enter` on the Storage/Network pages. |
| `metrics` | Ordered list of enabled metrics for this widget. Order affects the panel layout. |
| `compact` | Panel-specific compact mode. |

## Metric ids

| Widget | Metrics |
|---|---|
| CPU | `util`, `voltage`, `power`, `freq`, `pl1`, `pl2`, `temp`, `load`, `cores`, `graph` |
| GPU | `util`, `voltage`, `clock`, `power`, `temp`, `vram`, `graph` |
| Memory | `ram`, `swap` |
| Network | `down`, `up`, `totals`, `ping`, `loss`, `status`, `graph` |
| Disk | `io`, `iops`, `space`, `temp`, `graph` |

Unsupported metrics are still listed but render `N/A`; the Hardware page
explains which sensors the kernel exposed.

## The Settings page

1. Left pane: widgets in dashboard order.
   - `Space` enable/disable, `Delete` hide, `a` show.
   - `Shift+↑/↓` reorder.
   - `Enter` open the widget's details.
2. Right pane: widget details.
   - `Refresh` → `Enter`, type milliseconds (`0` = global), `Enter` apply.
   - `Device` → `Enter`, choose with arrows, `Enter` apply.
   - `Compact mode` → `Space` or `Enter` toggle.
   - Metric rows → `Space` toggle, `a` add a disabled metric, `Delete`
     remove, `Shift+↑/↓` reorder.
3. `←` returns to the widget list; `R` asks to reset everything;
   `Esc` closes editors without saving.

Every accepted change is persisted immediately.

## Themes

`strata` (default neon green/cyan), `amber`, `ocean`, `mono`, `magenta`.
The theme name is stored in `general.theme`.
