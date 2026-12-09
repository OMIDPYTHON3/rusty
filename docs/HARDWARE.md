# Hardware compatibility

Rusty reads only kernel interfaces. If the kernel (or a container)
does not expose an interface, the metric is displayed as `N/A`; no value is
estimated, averaged from unrelated sensors or invented.

## Interface map

| Metric | Primary interface | Fallback / notes |
|---|---|---|
| CPU vendor | `/proc/cpuinfo` `vendor_id` (x86) | ARM `CPU implementer` mapping, else `Unknown` |
| CPU model | `/proc/cpuinfo` `model name` / `Processor` / `Hardware` | ARM `CPU part` name table, `/proc/device-tree/model` |
| CPU cores | `processor` entries in `/proc/cpuinfo` | `/sys/devices/system/cpu/present` |
| CPU utilization | `/proc/stat` (aggregate and per-core deltas) | — |
| CPU frequency | `/sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq` | `cpuinfo_cur_freq`, cpufreq `policy*`, `/proc/cpuinfo` `cpu MHz` |
| CPU temperature | hwmon (`coretemp`, `k10temp`, `zenpower`, `cpu_thermal`, `soc_thermal`, …) | thermal zones whose type mentions cpu/soc/pkg, then `acpitz` |
| CPU package power | powercap RAPL `energy_uj` delta over time | `N/A` without RAPL |
| PL1 / PL2 | powercap `constraint_{0,1}_power_limit_uw`, or by constraint name `long_term`/`short_term` | `N/A` |
| CPU voltage | hwmon `in*_input` **only when the channel is labelled** vcore/cpu/vdd/soc/core | never guessed from an unlabelled channel |
| GPU detection | `/sys/class/drm/card[0-9]+/device` | PCI display-class devices, NVIDIA `/proc/driver/nvidia`, Android KGSL/Mali/devfreq |
| GPU model | `product_name`, NVIDIA `/proc/driver/nvidia/gpus/*/information` | system `pci.ids` names, `"<Vendor> GPU [vvvv:dddd]"` |
| GPU utilization | AMD `gpu_busy_percent`; NVIDIA via optional `nvidia-smi` | `N/A` otherwise |
| GPU clock | AMD `pp_dpm_sclk` (active line), Intel `gt_cur_freq_mhz` or Xe `tile*/gt*/freq*/cur_freq`, NVIDIA `nvidia-smi` | `N/A` |
| GPU power / temp / voltage | card hwmon `power*_average`, `temp*_input`, `in*_input` | `nvidia-smi` for NVIDIA temp/power |
| GPU VRAM | AMD `mem_info_vram_total/used` | NVIDIA via `nvidia-smi`; Intel `N/A` |
| RAM / swap | `/proc/meminfo` | used = total − available |
| Network interfaces | `/sys/class/net/*` + `/proc/net/dev` | state, MAC, speed, RX/TX counters |
| Disk throughput / IOPS | `/sys/block/*/stat` and partition stats | deltas per sample |
| Disk capacity / usage | `statvfs()` on mount points from `/proc/self/mountinfo` | per-mount, matched to kernel device names |
| Disk temperature | `/sys/block/<dev>/device/hwmon*/temp*_input` | global `nvme` / `drivetemp` hwmon matched by sysfs path |
| Sensors | `/sys/class/hwmon/*` (`temp`, `in`, `fan`, `power`, `curr`, `energy`, `humidity`) | labels read from `*_label` |
| Thermal zones | `/sys/class/thermal/thermal_zone*/{type,temp}` | — |
| Power limits | `/sys/class/powercap/*` constraints | `N/A` when unreadable |
| Load average / uptime | `/proc/loadavg`, `/proc/uptime` | — |
| Ping latency / loss | TCP connect to `ping_host:ping_port` (default `8.8.8.8:53`) | unprivileged; not ICMP |
| Processes | `/proc/[pid]/stat` | CPU% from tick deltas |

## CPU vendors

| Vendor | Detection | Utilization | Frequency | Temp | Power | PL1/PL2 | Voltage |
|---|---|---|---|---|---|---|---|
| Intel | `vendor_id` | yes | cpufreq | coretemp / pkg thermal | RAPL | RAPL | only if a labelled hwmon rail exists |
| AMD | `vendor_id` | yes | cpufreq | k10temp / zenpower | RAPL (amd-rapl) | RAPL | only if a labelled hwmon rail exists |
| ARM (aarch64) | `CPU implementer` / part table | yes | cpufreq | SoC hwmon / thermal | `N/A` on most SoCs | `N/A` | regulator hwmon if labelled |

The RAPL `energy_uj` file is mode 0400 on some hardened distributions. In that
case package power shows `N/A`, and the Logs page records that elevated
permissions would be required. Running as root is never needed for the rest of
the monitor.

## GPU vendors

| Vendor | Driver | Util | Clock | Temp | Power | VRAM | Notes |
|---|---|---|---|---|---|---|---|
| AMD | amdgpu | yes (`gpu_busy_percent`) | yes (DPM) | hwmon | hwmon | yes | best sysfs coverage |
| Intel | i915 / xe | `N/A` | yes | hwmon when present | hwmon when present | `N/A` | no stable per-GPU busy counter in sysfs |
| NVIDIA | nouveau | `N/A` | `N/A` | hwmon | hwmon | `N/A` | open driver exposes sensors |
| NVIDIA | proprietary + `nvidia-smi` | yes | yes | yes | yes | yes | optional external tool, never required |
| Qualcomm Adreno | KGSL | yes when `gpu_busy_percentage` is exposed | `devfreq/cur_freq` | hwmon when present | `N/A` | `N/A` (shared RAM) |
| ARM Mali | mali / devfreq | `N/A` (no stable counter) | devfreq `cur_freq` | hwmon when present | `N/A` | `N/A` (shared RAM) |
| Other SoC GPU | devfreq | `N/A` | devfreq when present | hwmon when present | `N/A` | `N/A` |

GPUs are detected in layers, so a card is listed even when DRM is absent: DRM
nodes first, then PCI display devices, then NVIDIA `/proc` data, then Android
KGSL/Mali/devfreq. Model names use the distribution's `pci.ids` database when
installed. Metrics are still only read from interfaces the driver exposes.

`nvidia-smi` is used only when it is already installed. The application runs
fully without any external command.

## Verified support

"Verified" means the path was executed in the environment where this project
was built (aarch64 Ubuntu 24.04 inside OpenCode Mobile on Android). "Untested"
means the code follows the documented kernel interface but no such hardware was
available.

| Hardware / scenario | Status |
|---|---|
| ARM aarch64 CPU (8 cores) | **Verified**: model, cores, utilization, frequency |
| No GPU / no DRM | **Verified**: `N/A` panel, no crash |
| ARM Mali GPU detection (no DRM) | **Verified** on this device: listed as `ARM Mali GPU`; driver sysfs is not readable, so metrics are `N/A` |
| Android KGSL / devfreq GPU | Implemented, **untested** (no such device exposed here) |
| PCI GPU fallback + `pci.ids` names | Implemented, **untested** (no PCI bus in this sandbox) |
| No hwmon / temperature sensor | **Verified**: `N/A` + log hint |
| No CPU voltage/power counters | **Verified**: `N/A` |
| Restricted `/proc/net/dev`, `/sys/block`, `/sys/class/net` | **Verified**: graceful `N/A` and log entries |
| Filesystem capacity via statvfs | **Verified** on the container root (f2fs, 105.8 GiB) |
| Processes and filtering | **Verified** (11 processes) |
| Terminal sizes 40×8 … 200×50, resize | **Verified** through render tests |
| Intel CPU | Implemented, **untested** (no Intel hardware) |
| AMD CPU | Implemented, **untested** (no AMD hardware) |
| NVIDIA GPU | Implemented, **untested** (no NVIDIA hardware) |
| AMD GPU | Implemented, **untested** (no AMD GPU) |
| Intel GPU | Implemented, **untested** (no Intel GPU) |
| Multiple disks / NICs | Implemented, **untested** (interfaces hidden here) |
| x86_64 execution | Release binary cross-compiled; **not executed** (no x86_64 host/emulator here) |
| Other distributions | Uses only portable kernel interfaces and `/etc/os-release`; **only Ubuntu 24.04 was run** |

## Permissions

Ordinary monitoring needs no root. Typical exceptions:

- powercap `energy_uj` on systems configured with restrictive permissions;
- some GPU/hwmon sysfs entries limited by udev rules;
- process information for PIDs owned by other users (visibility limited by
  `hidepid` mount options or `/proc` permissions).

The Logs page records when an interface exists but cannot be read, and the
Hardware page shows `N/A (unreadable; may require permissions)` for powercap
energy counters.
