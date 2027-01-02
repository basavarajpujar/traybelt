//! What keeps the processor and graphics card busy, how hot they are, and the battery.

use crate::battery::{self, Battery};
use crate::sensors::{self, Fan, Kind, Part};
use crate::{gpu, process};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// How long the first reading watches for. Later ones cover the time since the last.
const FIRST: Duration = Duration::from_millis(800);
/// A gap longer than this, such as after the page was closed, starts again.
const LONGEST: Duration = Duration::from_secs(20);

#[derive(Debug, Serialize)]
pub struct App {
    pub name: String,
    /// Share of the whole processor, 0 to 100.
    pub cpu: f32,
    /// The same as a number of threads kept fully busy.
    pub threads: f32,
    /// Share of the graphics card, 0 to 100.
    pub gpu: f32,
    /// Processor time used so far, in seconds. One busy thread adds a second every second.
    pub seconds: u64,
    pub processes: usize,
}

#[derive(Debug, Serialize)]
pub struct GpuBusy {
    pub name: String,
    pub busy: f32,
    pub watts: Option<f32>,
}

#[derive(Debug, Serialize)]
pub struct CpuReport {
    pub name: String,
    pub threads: usize,
    /// Share of the whole processor in use, 0 to 100.
    pub busy: f32,
    pub gpus: Vec<GpuBusy>,
    pub apps: Vec<App>,
    pub parts: Vec<Part>,
    pub fans: Vec<Fan>,
    /// How long the processor has slowed itself down for heat since startup.
    pub slowed_seconds: Option<u64>,
    /// Missing where this can't be measured.
    pub batteries: Option<Vec<Battery>>,
}

/// Busyness is a difference between two moments, so the last one is kept.
struct Watch {
    system: System,
    at: Instant,
    slowed_ms: Option<u64>,
    /// When each process started, and the processor time it had used, in milliseconds.
    used: HashMap<Pid, (u64, u64)>,
}

/// What happened between two measurements.
struct Step {
    covered: Duration,
    /// How much of that the processor spent slowed down, in milliseconds.
    slowed_ms: u64,
    /// Processor time each process used, in milliseconds.
    used: HashMap<Pid, u64>,
}

impl Watch {
    fn start() -> Result<Watch, String> {
        let mut watch = Watch {
            system: System::new().map_err(|e| e.to_string())?,
            at: Instant::now(),
            slowed_ms: None,
            used: HashMap::new(),
        };
        watch.step();
        Ok(watch)
    }

    /// Measure again.
    fn step(&mut self) -> Step {
        let what = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_cpu()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet);
        self.system.refresh_cpu_usage();
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, what);
        let before = std::mem::replace(&mut self.slowed_ms, sensors::slowed_ms());
        let slowed = self.slowed_ms.zip(before).map_or(0, |(now, then)| {
            now.saturating_sub(then) // starts again at 0 after some kinds of sleep
        });
        // The library's own figure needs a different number of readings on each system.
        let processes = self.system.processes().iter();
        let totals: HashMap<Pid, (u64, u64)> = processes
            .map(|(pid, p)| (*pid, (p.start_time(), p.accumulated_cpu_time())))
            .collect();
        let used = totals
            .iter()
            .map(|(pid, (started, total))| {
                // A new process, or a new one with an old number, used all of it since.
                let before = self.used.get(pid).filter(|(at, _)| at == started);
                (*pid, total.saturating_sub(before.map_or(0, |b| b.1)))
            })
            .collect();
        self.used = totals;
        let now = Instant::now();
        Step {
            covered: now - std::mem::replace(&mut self.at, now),
            slowed_ms: slowed,
            used,
        }
    }
}

/// Programs the system kernel runs for itself, such as "kworker/3:1".
fn in_kernel(p: &sysinfo::Process) -> bool {
    let kernel = Some(Pid::from_u32(2));
    cfg!(target_os = "linux") && (Some(p.pid()) == kernel || p.parent() == kernel)
}

pub fn report() -> Result<CpuReport, String> {
    static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
    let mut kept = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let mut watch = match kept.take() {
        Some(watch) if (FIRST..LONGEST).contains(&watch.at.elapsed()) => watch,
        _ => {
            let watch = Watch::start()?;
            std::thread::sleep(FIRST);
            watch
        }
    };
    let step = watch.step();
    let covered = step.covered.as_millis().max(1) as f32;
    let system = &watch.system;
    let threads = system.cpus().len().max(1);
    let (cards, on_gpu) = gpu::activity(step.covered);

    let mut apps: HashMap<String, App> = HashMap::new();
    for (pid, p) in system.processes() {
        let name = if in_kernel(p) {
            "Linux kernel".to_string()
        } else {
            let args = process::arguments(p);
            process::label(p.exe(), &args, &p.name().to_string_lossy(), p.cwd())
        };
        let app = apps.entry(name.clone()).or_insert(App {
            name,
            cpu: 0.0,
            threads: 0.0,
            gpu: 0.0,
            seconds: 0,
            processes: 0,
        });
        app.threads += *step.used.get(pid).unwrap_or(&0) as f32 / covered;
        app.gpu += on_gpu.get(&pid.as_u32()).unwrap_or(&0.0);
        app.seconds += p.accumulated_cpu_time() / 1000;
        app.processes += 1;
    }
    let mut apps: Vec<App> = apps
        .into_values()
        .map(|a| App {
            cpu: (a.threads / threads as f32 * 100.0).min(100.0),
            ..a
        })
        .filter(|a| a.cpu >= 0.05 || a.gpu >= 0.5)
        .collect();
    apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then_with(|| a.name.cmp(&b.name)));

    let (mut parts, mut fans) = sensors::read();
    for part in parts.iter_mut().filter(|p| p.kind == Kind::Processor) {
        // Ignore moments too short to notice.
        part.slowed = step.slowed_ms as f32 > covered * 0.1;
    }
    let mut gpus = vec![];
    for card in cards {
        parts.extend(card.celsius.map(|celsius| Part {
            kind: Kind::Graphics,
            name: Some(card.name.clone()),
            celsius,
            limit: card.limit,
            slowed: card.slowed,
        }));
        fans.extend(card.fan.map(|percent| Fan {
            name: card.name.clone(),
            rpm: None,
            percent: Some(percent),
        }));
        gpus.push(GpuBusy {
            name: card.name,
            busy: card.busy,
            watts: card.watts,
        });
    }
    parts.sort_by_key(|p| p.kind);

    let report = CpuReport {
        name: system
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default(),
        threads,
        busy: system.global_cpu_usage(),
        gpus,
        apps,
        parts,
        fans,
        slowed_seconds: watch.slowed_ms.map(|ms| ms / 1000),
        batteries: battery::batteries(),
    };
    *kept = Some(watch);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sees_a_busy_program() {
        // Keep one thread busy for longer than the first reading.
        let busy = std::thread::spawn(|| {
            let start = Instant::now();
            while start.elapsed() < FIRST * 4 {
                std::hint::spin_loop();
            }
        });
        let report = report().unwrap();
        busy.join().unwrap();
        let most = report.apps.iter().find(|a| a.name.contains("traybelt"));
        let used = most.expect("this test isn't listed").threads;
        assert!(used > 0.2, "only {used} threads");
        assert!(report.busy > 0.0 && report.busy <= 100.0);
    }
}
