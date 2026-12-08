# Troubleshooting

Strata Monitor shows `N/A` instead of guessing. If a metric is missing, the
question is almost always "does this kernel expose it, and can this user read
it?". The Logs page (key `6`) records every interface that was present but
unreadable, plus configuration events.

## Everything is N/A

The environment does not expose the kernel interfaces. Common causes:

- running inside a container, sandbox or proot that hides `/proc` or `/sys`;
- `/sys` is not mounted (`mount | grep sysfs`);
- the process runs in a namespace without access to the host hardware.

Check from the same shell:

```sh
ls /sys/class/hwmon /sys/class/thermal /sys/class/drm /sys/block
head -5 /proc/meminfo /proc/stat
```

Memory and CPU utilization only need `/proc`; sensors, GPUs and disks need
`/sys`. On Android-based environments (such as the Ubuntu container inside
OpenCode Mobile), `/sys` access is deliberately restricted and many metrics
will legitimately be `N/A`.

## No network interfaces

`/proc/net/dev` or `/sys/class/net` is unreadable in this namespace. Check:

```sh
ip link            # or: ls /sys/class/net
cat /proc/net/dev
```

Inside restricted containers these files can be hidden. The rest of the
monitor keeps working.

## No block devices or disk space

`/sys/block` is hidden or empty (common in sandboxes). Filesystem space may
still appear for mounts that are visible via `statvfs`. Check `lsblk` and
`cat /proc/self/mountinfo`.

## GPU shows N/A

- Ensure `/sys/class/drm/card*` exists and the GPU driver is loaded
  (`lspci -nnk | grep -A3 VGA`).
- AMD: the `amdgpu` driver exposes utilization and VRAM.
- NVIDIA: install the driver; for utilization/VRAM also install
  `nvidia-smi` (part of the driver). It is optional - the monitor never
  requires it.
- Intel: utilization is not available through stable sysfs; clocks and
  temperature may still appear.
- VMs often expose no real GPU metrics.

## CPU temperature is N/A

- The CPU sensor driver may not be loaded. On Intel: `sudo modprobe coretemp`.
  On AMD: `sudo modprobe k10temp`. Then check `ls /sys/class/hwmon` and
  `cat /sys/class/hwmon/hwmon*/name`.
- ARM SoCs need their own thermal driver; many phones expose thermal zones but
  not hwmon.
- Virtual machines often have no CPU temperature sensor at all.

## CPU power, PL1 or PL2 are N/A

These come from the powercap RAPL driver. Check:

```sh
ls /sys/class/powercap
cat /sys/class/powercap/intel-rapl:0/energy_uj
```

On some distributions `energy_uj` is mode 0400 and only readable by root.
Strata Monitor logs this. Running the whole monitor as root is not required;
if you want package power you can adjust the permissions/udev rule yourself, or
run it once with elevated privileges. PL1/PL2 constraints may also be absent on
many laptops and all ARM SoCs.

## CPU voltage is N/A

By design. Voltage is only shown when a hwmon channel is clearly labelled as a
CPU rail (`vcore`, `cpu`, `vdd`, `soc`, `core`). Many CPUs expose no voltage
sensor at all, and an unlabelled channel is never guessed.

## Ping shows N/A or is unreachable

The probe is a TCP connect, not ICMP, so it needs no root and no
`CAP_NET_RAW`. It measures the TCP handshake to `ping_host:ping_port`
(default `8.8.8.8:53`).

- A firewall may block port 53 outbound. Try another reachable target, e.g.
  a local router on port 80/443, by editing `[general] ping_host/ping_port`
  in the config file or via `--config`.
- In a network namespace without connectivity, loss will be 100%.
- The "Ping" number is the connect latency; it is not an ICMP echo RTT.
- The Status line reflects the last probe only; packet loss is a 20-probe
  sliding window.

## Colors look wrong

The themes use truecolor RGB. Terminals without truecolor fall back to
approximations. Use a modern terminal (`xterm-256color`, foot, kitty,
alacritty, wezterm, gnome-terminal, Termux). Set `TERM=xterm-256color` if it is
missing, and cycle themes with `t`.

## The terminal is left in a strange state

The app restores the cursor, alternate screen and raw mode on normal exit and
on panic. If the process was killed with `SIGKILL`, run:

```sh
reset
# or
stty sane; tput rmcup; tput cnorm
```

## High CPU use

- Raise `general.refresh_ms` (default 1000 ms).
- Set slower per-widget intervals in Settings.
- Disable history graphs, per-core load, or widgets you do not need.
- The Processes page samples `/proc/[pid]` only while it is open.
- The UI redraws only when data or input changes.

## Configuration not found or ignored

- Confirm the path: the Logs page records it at startup, or run
  `strata-monitor --help`.
- `XDG_CONFIG_HOME` is only honored when absolute.
- Use `--config /path/to/config.toml` to bypass discovery.
- A corrupt file is renamed to `config.toml.invalid`; fix it and restart or
  use `--reset-config`.

## Build problems

| Symptom | Fix |
|---|---|
| `error: rustc ... is too old` | Install a current toolchain with rustup (1.80+). |
| `linker 'cc' not found` | Install a C toolchain: `apt install build-essential`, `dnf install gcc`, `pacman -S base-devel`. |
| `cannot find -l...` / weird linker errors | Make sure libc development headers are installed (`libc6-dev`, `glibc-devel`, `musl-dev`). |
| Cross build: `linker not found` | Install the cross gcc and set the linker variable, see README. |
| Cross build: wrong ELF machine | Check `readelf -h` on the output; make sure `--target` and the linker match. |
| musl build fails | `apt install musl-tools`; some dependencies may need `musl-gcc`. |
| Out of memory during release build | LTO is memory hungry: reduce with `CARGO_PROFILE_RELEASE_LTO=thin` or close other apps. |

## Reporting a bug

Include: distribution and version, `uname -a`, architecture, the output of
`strata-monitor --version`, which metrics show N/A, and the Logs page content.
