//! Hardware sensor discovery through hwmon, thermal zones and powercap.
//! Only sensors the kernel actually exposes are reported; nothing is
//! synthesized.

use crate::collect::hwmon_dirs;
use crate::util;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorKind {
    Temp,
    Voltage,
    Fan,
    Power,
    Current,
    Energy,
    Humidity,
}

impl SensorKind {
    pub fn label(self) -> &'static str {
        match self {
            SensorKind::Temp => "Temperature",
            SensorKind::Voltage => "Voltage",
            SensorKind::Fan => "Fan",
            SensorKind::Power => "Power",
            SensorKind::Current => "Current",
            SensorKind::Energy => "Energy",
            SensorKind::Humidity => "Humidity",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SensorReading {
    pub label: String,
    pub kind: SensorKind,
    pub value: f64,
    pub unit: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct SensorChip {
    pub name: String,
    pub path: String,
    pub readings: Vec<SensorReading>,
}

#[derive(Clone, Debug, Default)]
pub struct ThermalZone {
    pub name: String,
    pub temp_c: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct PowercapConstraint {
    pub name: String,
    pub limit_w: Option<f64>,
    pub max_w: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct PowercapZone {
    pub name: String,
    pub energy_uj: Option<u64>,
    pub constraints: Vec<PowercapConstraint>,
}

#[derive(Clone, Debug, Default)]
pub struct SensorsSnapshot {
    pub chips: Vec<SensorChip>,
    pub thermal: Vec<ThermalZone>,
    pub powercap: Vec<PowercapZone>,
}

impl SensorsSnapshot {
    pub fn all_readings(&self) -> usize {
        self.chips.iter().map(|c| c.readings.len()).sum::<usize>()
            + self.thermal.len()
            + self
                .powercap
                .iter()
                .map(|p| p.constraints.len())
                .sum::<usize>()
    }

    pub fn max_temp(&self) -> Option<f64> {
        let hwmon = self
            .chips
            .iter()
            .flat_map(|c| c.readings.iter())
            .filter(|r| r.kind == SensorKind::Temp)
            .map(|r| r.value);
        let thermal = self.thermal.iter().filter_map(|z| z.temp_c);
        hwmon
            .chain(thermal)
            .fold(None, |acc, v| Some(acc.map_or(v, |a: f64| a.max(v))))
    }
}

fn label_for(dir: &std::path::Path, prefix: &str) -> String {
    util::read_str(dir.join(format!("{prefix}_label"))).unwrap_or_else(|| prefix.to_string())
}

/// Classify a sysfs attribute suffix and give its display unit. The raw
/// value is converted separately by `reading_from_raw`.
fn convert(file: &str) -> Option<(SensorKind, &'static str)> {
    let (prefix, suffix) = file.split_once('_')?;
    let base: String = prefix.chars().take_while(|c| !c.is_ascii_digit()).collect();
    match (base.as_str(), suffix) {
        ("temp", "input") => Some((SensorKind::Temp, "°C")),
        ("in", "input") => Some((SensorKind::Voltage, "V")),
        ("fan", "input") => Some((SensorKind::Fan, "RPM")),
        ("power", "average") | ("power", "input") => Some((SensorKind::Power, "W")),
        ("curr", "input") => Some((SensorKind::Current, "A")),
        ("energy", "input") => Some((SensorKind::Energy, "J")),
        ("humidity", "input") => Some((SensorKind::Humidity, "%")),
        _ => None,
    }
}

fn reading_from_raw(kind: SensorKind, raw: f64) -> f64 {
    match kind {
        SensorKind::Temp => raw / 1000.0,
        SensorKind::Voltage => raw / 1000.0,
        SensorKind::Fan => raw,
        SensorKind::Power => raw / 1_000_000.0,
        SensorKind::Current => raw / 1000.0,
        SensorKind::Energy => raw / 1_000_000.0,
        SensorKind::Humidity => raw / 1000.0,
    }
}

fn scan_chip(dir: &std::path::Path, name: String) -> SensorChip {
    let mut readings = Vec::new();
    let mut files = util::list_dir(dir);
    files.sort();
    // Avoid showing both power*_average and power*_input for one channel.
    let mut seen_power: Vec<String> = Vec::new();
    for file in files {
        if !file.ends_with("_input") && !file.ends_with("_average") {
            continue;
        }
        let Some((kind, unit)) = convert(&file) else {
            continue;
        };
        let prefix = file
            .rsplit_once('_')
            .map(|(p, _)| p)
            .unwrap_or(&file)
            .to_string();
        if kind == SensorKind::Power {
            if seen_power.contains(&prefix) {
                continue;
            }
            seen_power.push(prefix.clone());
        }
        let Some(raw) = util::read_f64(dir.join(&file)) else {
            continue;
        };
        let value = reading_from_raw(kind, raw);
        if matches!(
            kind,
            SensorKind::Temp | SensorKind::Voltage | SensorKind::Fan | SensorKind::Power
        ) && value == 0.0
        {
            continue;
        }
        readings.push(SensorReading {
            label: label_for(dir, &prefix),
            kind,
            value,
            unit,
        });
        if readings.len() >= 64 {
            break;
        }
    }
    SensorChip {
        name,
        path: dir.display().to_string(),
        readings,
    }
}

pub fn sample() -> SensorsSnapshot {
    let chips: Vec<SensorChip> = hwmon_dirs()
        .into_iter()
        .map(|(dir, name)| scan_chip(&dir, name))
        .filter(|c| !c.readings.is_empty())
        .collect();

    let mut thermal = Vec::new();
    for zone in util::list_dir("/sys/class/thermal") {
        if !zone.starts_with("thermal_zone") {
            continue;
        }
        let base = format!("/sys/class/thermal/{zone}");
        let name = util::read_str(format!("{base}/type")).unwrap_or(zone);
        let temp_c = util::read_f64(format!("{base}/temp"))
            .map(|t| t / 1000.0)
            .filter(|t| *t > -50.0 && *t < 200.0);
        thermal.push(ThermalZone { name, temp_c });
    }
    thermal.sort_by(|a, b| a.name.cmp(&b.name));

    let mut powercap = Vec::new();
    for zone in util::list_dir("/sys/class/powercap") {
        let dir = std::path::PathBuf::from("/sys/class/powercap").join(&zone);
        let Some(name) = util::read_str(dir.join("name")) else {
            continue;
        };
        let energy_uj = util::read_u64(dir.join("energy_uj"));
        let mut constraints = Vec::new();
        for idx in 0..4 {
            let cname = util::read_str(dir.join(format!("constraint_{idx}_name")));
            let limit = util::read_u64(dir.join(format!("constraint_{idx}_power_limit_uw")));
            let max = util::read_u64(dir.join(format!("constraint_{idx}_max_power_uw")));
            if cname.is_none() && limit.is_none() && max.is_none() {
                continue;
            }
            constraints.push(PowercapConstraint {
                name: cname.unwrap_or_else(|| format!("constraint {idx}")),
                limit_w: limit.map(|v| v as f64 / 1e6),
                max_w: max.map(|v| v as f64 / 1e6),
            });
        }
        powercap.push(PowercapZone {
            name,
            energy_uj,
            constraints,
        });
    }
    powercap.sort_by(|a, b| a.name.cmp(&b.name));

    SensorsSnapshot {
        chips,
        thermal,
        powercap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_units_are_converted() {
        assert_eq!(reading_from_raw(SensorKind::Temp, 42_000.0), 42.0);
        assert_eq!(reading_from_raw(SensorKind::Voltage, 1080.0), 1.08);
        assert_eq!(reading_from_raw(SensorKind::Power, 5_200_000.0), 5.2);
        assert_eq!(reading_from_raw(SensorKind::Fan, 1200.0), 1200.0);
    }

    #[test]
    fn known_inputs_are_recognized() {
        assert!(convert("temp1_input").is_some());
        assert!(convert("in0_input").is_some());
        assert!(convert("fan2_input").is_some());
        assert!(convert("power1_average").is_some());
        assert!(convert("name").is_none());
        assert!(convert("uevent").is_none());
    }

    #[test]
    fn max_temperature_merges_sources() {
        let snap = SensorsSnapshot {
            chips: vec![SensorChip {
                readings: vec![
                    SensorReading {
                        label: "a".into(),
                        kind: SensorKind::Temp,
                        value: 40.0,
                        unit: "°C",
                    },
                    SensorReading {
                        label: "b".into(),
                        kind: SensorKind::Voltage,
                        value: 12.0,
                        unit: "V",
                    },
                ],
                ..Default::default()
            }],
            thermal: vec![ThermalZone {
                name: "cpu".into(),
                temp_c: Some(55.0),
            }],
            powercap: vec![],
        };
        assert_eq!(snap.max_temp(), Some(55.0));
    }
}
