//! Temperatures and fans.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Processor,
    Graphics,
    Drive,
    Memory,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Part {
    pub kind: Kind,
    pub name: Option<String>,
    pub celsius: f32,
    /// Where the part protects itself, by slowing down or switching off.
    pub limit: Option<f32>,
    /// Slowing itself down to stay cool right now.
    pub slowed: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Fan {
    pub name: String,
    pub rpm: Option<u32>,
    pub percent: Option<u32>,
}

/// Sensors that aren't connected give readings such as -128 or 65262.
fn real(celsius: f32) -> bool {
    celsius > 0.0 && celsius < 130.0
}

fn real_limit(celsius: f32) -> bool {
    (50.0..130.0).contains(&celsius)
}

#[cfg(target_os = "linux")]
pub fn read() -> (Vec<Part>, Vec<Fan>) {
    linux::read(std::path::Path::new("/sys/class/hwmon"))
}

/// How long the processor has been slowing itself down for heat since startup, in
/// milliseconds. Only Intel processors on Linux count this.
#[cfg(target_os = "linux")]
pub fn slowed_ms() -> Option<u64> {
    linux::slowed_ms(std::path::Path::new("/sys/devices/system/cpu"))
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn text(path: PathBuf) -> Option<String> {
        let text = fs::read_to_string(path).ok()?;
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    }

    fn folders(root: &Path) -> Vec<PathBuf> {
        let entries = fs::read_dir(root).into_iter().flatten().flatten();
        let mut out: Vec<PathBuf> = entries.map(|e| e.path()).collect();
        out.sort();
        out
    }

    fn kind(chip: &str) -> Option<Kind> {
        Some(match chip {
            "coretemp" | "k10temp" | "k8temp" | "zenpower" | "via_cputemp" | "cpu_thermal"
            | "soc_thermal" => Kind::Processor,
            "amdgpu" | "radeon" | "nouveau" | "i915" | "xe" => Kind::Graphics,
            "nvme" | "drivetemp" => Kind::Drive,
            "spd5118" | "jc42" => Kind::Memory,
            _ => return None,
        })
    }

    struct Reading {
        label: String,
        celsius: f32,
        limit: Option<f32>,
    }

    fn readings(chip: &Path) -> Vec<Reading> {
        // Numbers can have gaps, and go past 40 on processors with many cores.
        let mut names: Vec<(u32, String)> = folders(chip)
            .iter()
            .filter_map(|f| {
                let name = f.file_name()?.to_str()?.strip_suffix("_input")?;
                Some((name.strip_prefix("temp")?.parse().ok()?, name.to_string()))
            })
            .collect();
        names.sort();
        let number = |name: &str, what: &str| {
            let value = text(chip.join(format!("{name}_{what}")))?;
            Some(value.parse::<f32>().ok()? / 1000.0)
        };
        let reading = |(_, name): (u32, String)| {
            Some(Reading {
                celsius: number(&name, "input").filter(|t| real(*t))?,
                limit: ["crit", "max"]
                    .iter()
                    .find_map(|what| number(&name, what).filter(|t| real_limit(*t))),
                label: text(chip.join(format!("{name}_label"))).unwrap_or_default(),
            })
        };
        names.into_iter().filter_map(reading).collect()
    }

    fn part(chip: &Path, chip_name: &str) -> Option<Part> {
        let kind = kind(chip_name)?;
        let all = readings(chip);
        let chosen = if kind == Kind::Processor {
            // Tctl can be set higher than the real temperature on some AMD processors.
            let named = |label: &str| all.iter().find(|r| r.label == label);
            let hottest = || all.iter().max_by(|a, b| a.celsius.total_cmp(&b.celsius));
            named("Tdie").or_else(|| named("Tctl")).or_else(hottest)
        } else {
            all.first() // the overall figure; the rest are spots inside
        }?;
        Some(Part {
            kind,
            name: match kind {
                Kind::Drive => text(chip.join("device/model")),
                _ => None,
            },
            celsius: chosen.celsius,
            limit: chosen.limit,
            slowed: false,
        })
    }

    fn fans(chip: &Path, count: &mut usize) -> Vec<Fan> {
        let mut out = vec![];
        for file in folders(chip) {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let Some(fan) = name.strip_suffix("_input").filter(|n| n.starts_with("fan")) else {
                continue;
            };
            let Some(rpm) = text(file.clone()).and_then(|t| t.parse::<u32>().ok()) else {
                continue;
            };
            let label = text(chip.join(format!("{fan}_label")));
            // Motherboards list every connector; an unnamed 0 is most likely an empty one.
            if rpm > 20_000 || (rpm == 0 && label.is_none()) {
                continue;
            }
            *count += 1;
            out.push(Fan {
                name: label.map_or(format!("Fan {count}"), |l| l.replace('_', " ")),
                rpm: Some(rpm),
                percent: None,
            });
        }
        out
    }

    pub fn read(root: &Path) -> (Vec<Part>, Vec<Fan>) {
        let (mut parts, mut all_fans, mut count) = (vec![], vec![], 0);
        for chip in folders(root) {
            let name = text(chip.join("name")).unwrap_or_default();
            parts.extend(part(&chip, &name));
            all_fans.extend(fans(&chip, &mut count));
        }
        (parts, all_fans)
    }

    pub fn slowed_ms(root: &Path) -> Option<u64> {
        // Each thread keeps its own count for the whole chip, and some may miss events.
        folders(root)
            .iter()
            .filter_map(|cpu| {
                text(cpu.join("thermal_throttle/package_throttle_total_time_ms"))?
                    .parse()
                    .ok()
            })
            .max()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn chip(root: &Path, number: u32, name: &str, files: &[(&str, &str)]) {
            let folder = root.join(format!("hwmon{number}"));
            fs::create_dir_all(folder.join("device")).unwrap();
            fs::write(folder.join("name"), format!("{name}\n")).unwrap();
            for (file, text) in files {
                fs::write(folder.join(file), format!("{text}\n")).unwrap();
            }
        }

        #[test]
        fn reads_sensors() {
            let root = tempfile::tempdir().unwrap();
            let r = root.path();
            chip(
                r,
                0,
                "coretemp",
                &[
                    ("temp1_input", "70000"),
                    ("temp1_label", "Package id 0"),
                    ("temp1_max", "80000"),
                    ("temp1_crit", "100000"),
                    ("temp30_input", "75000"),
                    ("temp30_crit", "100000"),
                ],
            );
            chip(
                r,
                1,
                "k10temp",
                &[
                    ("temp1_input", "80000"),
                    ("temp1_label", "Tctl"),
                    ("temp2_input", "60000"),
                    ("temp2_label", "Tdie"),
                ],
            );
            chip(
                r,
                2,
                "nvme",
                &[
                    ("temp1_input", "40000"),
                    ("temp1_max", "65261850"),
                    ("temp2_input", "50000"),
                    ("device/model", "Example Drive   "),
                ],
            );
            chip(
                r,
                3,
                "nct6775",
                &[
                    ("temp1_input", "-128000"),
                    ("fan1_input", "1200"),
                    ("fan2_input", "0"),
                    ("fan3_input", "0"),
                    ("fan3_label", "gpu_fan"),
                    ("fan4_input", "65535"),
                ],
            );
            chip(r, 4, "amdgpu", &[("temp1_input", "-1000")]);
            let part = |kind, name: Option<&str>, celsius, limit| Part {
                kind,
                name: name.map(Into::into),
                celsius,
                limit,
                slowed: false,
            };
            let fan = |name: &str, rpm| Fan {
                name: name.into(),
                rpm: Some(rpm),
                percent: None,
            };
            let (parts, fans) = read(r);
            assert_eq!(
                parts,
                [
                    part(Kind::Processor, None, 75.0, Some(100.0)),
                    part(Kind::Processor, None, 60.0, None),
                    part(Kind::Drive, Some("Example Drive"), 40.0, None),
                ]
            );
            assert_eq!(fans, [fan("Fan 1", 1200), fan("gpu fan", 0)]);
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn slowed_ms() -> Option<u64> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn read() -> (Vec<Part>, Vec<Fan>) {
    let mut parts: Vec<Part> = vec![];
    let Ok(sensors) = sysinfo::Components::new_with_refreshed_list() else {
        return (parts, vec![]);
    };
    for sensor in sensors.iter() {
        let label = sensor.label();
        let kind = if label.contains("CPU") || label.contains("tdie") {
            Kind::Processor
        } else if label.contains("GPU") {
            Kind::Graphics
        } else if label.contains("NAND") {
            Kind::Drive
        } else {
            continue;
        };
        let Some(celsius) = sensor.temperature().filter(|t| real(*t)) else {
            continue;
        };
        let limit = sensor.critical().filter(|t| real_limit(*t));
        // One figure for each kind of part: its hottest sensor.
        match parts.iter_mut().find(|p| p.kind == kind) {
            Some(part) if part.celsius >= celsius => {}
            Some(part) => (part.celsius, part.limit) = (celsius, limit),
            None => parts.push(Part {
                kind,
                name: None,
                celsius,
                limit,
                slowed: false,
            }),
        }
    }
    (parts, vec![])
}
