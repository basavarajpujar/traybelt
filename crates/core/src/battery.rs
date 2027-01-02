//! Laptop batteries: charge left, power use and wear.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Charging,
    Discharging,
    /// Plugged in, and full or deliberately held below full.
    Idle,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Battery {
    /// Charge left, 0 to 100.
    pub percent: f32,
    pub state: State,
    /// Power going in or out.
    pub watts: Option<f32>,
    /// Time until empty or full at the present rate.
    pub seconds: Option<u64>,
    /// How much it holds compared with when it was new, 0 to 100.
    pub health: Option<f32>,
    pub cycles: Option<u32>,
}

#[cfg(target_os = "linux")]
pub fn batteries() -> Option<Vec<Battery>> {
    let root = std::path::Path::new("/sys/class/power_supply");
    Some(linux::read(root))
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::fs;
    use std::path::Path;

    /// Below this, a rate is noise and a time worked out from it is meaningless.
    const LEAST_WATTS: f32 = 0.1;

    /// `now`, `full` and `new` are energies in watt-hours.
    fn battery(
        state: State,
        percent: Option<f32>,
        watts: Option<f32>,
        [now, full, new]: [Option<f32>; 3],
        cycles: Option<u32>,
    ) -> Option<Battery> {
        let full = full.filter(|f| *f > 0.0);
        let percent = percent.or_else(|| Some(now? / full? * 100.0))?;
        let watts = watts
            .map(f32::abs)
            .filter(|w| *w >= LEAST_WATTS && state != State::Idle);
        let to_go = match state {
            State::Discharging => now,
            State::Charging => full.zip(now).map(|(f, n)| (f - n).max(0.0)),
            State::Idle => None,
        };
        Some(Battery {
            percent: percent.clamp(0.0, 100.0),
            state,
            watts,
            seconds: to_go
                .zip(watts)
                .map(|(wh, w)| (wh / w * 3600.0) as u64)
                .filter(|s| (60..7 * 86400).contains(s)),
            // New batteries often hold slightly more than promised.
            health: full
                .zip(new.filter(|n| *n > 0.0))
                .map(|(f, n)| (f / n * 100.0).min(100.0)),
            // Many batteries report 0 when they don't count.
            cycles: cycles.filter(|c| *c > 0),
        })
    }

    pub fn read(root: &Path) -> Vec<Battery> {
        let mut folders: Vec<_> = fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        folders.sort();
        folders.iter().filter_map(|f| one(f)).collect()
    }

    fn one(folder: &Path) -> Option<Battery> {
        let text = |name: &str| {
            let text = fs::read_to_string(folder.join(name)).ok()?;
            Some(text.trim().to_string())
        };
        // "Device" is the battery of a mouse, headset or the like.
        if text("type")? != "Battery"
            || text("scope").as_deref() == Some("Device")
            || text("present").as_deref() == Some("0")
        {
            return None;
        }
        // The kernel counts in millionths.
        let number = |name: &str| Some(text(name)?.parse::<f32>().ok()? / 1e6);
        let volts = number("voltage_now");
        // Charge is turned into energy at one voltage throughout, so ratios stay right.
        let steady = number("voltage_min_design").filter(|v| *v > 0.0).or(volts);
        let energy = |what: &str| {
            number(&format!("energy_{what}"))
                .or_else(|| Some(number(&format!("charge_{what}"))? * steady?))
        };
        let watts = number("power_now").or_else(|| Some(number("current_now")? * volts?));
        let state = match text("status").as_deref() {
            Some("Charging") => State::Charging,
            Some("Discharging") => State::Discharging,
            _ => State::Idle,
        };
        battery(
            state,
            text("capacity").and_then(|c| c.parse().ok()),
            watts,
            [energy("now"), energy("full"), energy("full_design")],
            text("cycle_count").and_then(|c| c.parse().ok()),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
            fs::create_dir(root.join(name)).unwrap();
            for (file, text) in files {
                fs::write(root.join(name).join(file), format!("{text}\n")).unwrap();
            }
        }

        #[test]
        fn reads_batteries() {
            let root = tempfile::tempdir().unwrap();
            supply(root.path(), "AC", &[("type", "Mains"), ("online", "0")]);
            supply(
                root.path(),
                "BAT0",
                &[
                    ("type", "Battery"),
                    ("status", "Discharging"),
                    ("capacity", "50"),
                    ("energy_now", "20000000"),
                    ("energy_full", "40000000"),
                    ("energy_full_design", "50000000"),
                    ("power_now", "10000000"),
                    ("cycle_count", "300"),
                ],
            );
            // Counts charge instead of energy, and a negative current while in use.
            supply(
                root.path(),
                "BAT1",
                &[
                    ("type", "Battery"),
                    ("status", "Discharging"),
                    ("charge_now", "2000000"),
                    ("charge_full", "4000000"),
                    ("charge_full_design", "4000000"),
                    ("current_now", "-1000000"),
                    ("voltage_now", "10000000"),
                    ("cycle_count", "0"),
                ],
            );
            supply(
                root.path(),
                "BAT2",
                &[
                    ("type", "Battery"),
                    ("status", "Not charging"),
                    ("capacity", "80"),
                    ("power_now", "0"),
                ],
            );
            supply(
                root.path(),
                "mouse",
                &[("type", "Battery"), ("scope", "Device"), ("capacity", "9")],
            );
            let expected = |percent, state, watts, seconds, health, cycles| Battery {
                percent,
                state,
                watts,
                seconds,
                health,
                cycles,
            };
            assert_eq!(
                read(root.path()),
                [
                    expected(
                        50.0,
                        State::Discharging,
                        Some(10.0),
                        Some(7200),
                        Some(80.0),
                        Some(300)
                    ),
                    expected(
                        50.0,
                        State::Discharging,
                        Some(10.0),
                        Some(7200),
                        Some(100.0),
                        None
                    ),
                    expected(80.0, State::Idle, None, None, None, None),
                ]
            );
        }
    }
}

/// Not measured here yet.
#[cfg(not(target_os = "linux"))]
pub fn batteries() -> Option<Vec<Battery>> {
    None
}
