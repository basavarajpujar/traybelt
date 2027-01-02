//! Video memory and graphics card activity, through NVIDIA's own library. Other GPU makers are not supported yet.

use nvml_wrapper::bitmasks::device::ThrottleReasons;
use nvml_wrapper::enum_wrappers::device::{TemperatureSensor, TemperatureThreshold};
use nvml_wrapper::enums::device::UsedGpuMemory;
use nvml_wrapper::Nvml;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
pub struct Gpu {
    pub name: String,
    pub total: u64,
    pub free: u64,
}

#[derive(Debug, Default, Clone)]
pub struct GpuUse {
    pub vram: u64,
    /// Runs computations (AI, CUDA) rather than only drawing.
    pub compute: bool,
}

fn nvml() -> Option<&'static Nvml> {
    static NVML: OnceLock<Option<Nvml>> = OnceLock::new();
    NVML.get_or_init(|| Nvml::init().ok()).as_ref()
}

pub fn gpus() -> Vec<Gpu> {
    let Some(nvml) = nvml() else { return vec![] };
    (0..nvml.device_count().unwrap_or(0))
        .filter_map(|i| {
            let device = nvml.device_by_index(i).ok()?;
            let memory = device.memory_info().ok()?;
            Some(Gpu {
                name: device.name().unwrap_or_else(|_| "GPU".into()),
                total: memory.total,
                free: memory.free,
            })
        })
        .collect()
}

pub fn usage() -> HashMap<u32, GpuUse> {
    let mut out: HashMap<u32, GpuUse> = HashMap::new();
    let Some(nvml) = nvml() else { return out };
    for i in 0..nvml.device_count().unwrap_or(0) {
        let Ok(device) = nvml.device_by_index(i) else {
            continue;
        };
        // A process can be in both lists with the same figure; count it once per GPU.
        let mut on_this: HashMap<u32, GpuUse> = HashMap::new();
        let lists = [
            (true, device.running_compute_processes()),
            (false, device.running_graphics_processes()),
        ];
        for (compute, list) in lists {
            for p in list.unwrap_or_default() {
                let entry = on_this.entry(p.pid).or_default();
                if let UsedGpuMemory::Used(bytes) = p.used_gpu_memory {
                    entry.vram = entry.vram.max(bytes);
                }
                entry.compute |= compute;
            }
        }
        for (pid, usage) in on_this {
            let entry = out.entry(pid).or_default();
            entry.vram += usage.vram;
            entry.compute |= usage.compute;
        }
    }
    out
}

/// What one card is doing right now.
pub struct Activity {
    pub name: String,
    /// 0 to 100.
    pub busy: f32,
    pub watts: Option<f32>,
    pub celsius: Option<f32>,
    /// Where it starts slowing itself down.
    pub limit: Option<f32>,
    /// Slowing itself down to stay cool.
    pub slowed: bool,
    /// Fan speed, 0 to 100.
    pub fan: Option<u32>,
}

/// Each card, and how busy each process kept the cards over the last `covered`.
pub fn activity(covered: Duration) -> (Vec<Activity>, HashMap<u32, f32>) {
    let (mut cards, mut processes) = (vec![], HashMap::new());
    let Some(nvml) = nvml() else {
        return (cards, processes);
    };
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.saturating_sub(covered).as_micros() as u64);
    for i in 0..nvml.device_count().unwrap_or(0) {
        let Ok(device) = nvml.device_by_index(i) else {
            continue;
        };
        let hot = ThrottleReasons::HW_THERMAL_SLOWDOWN | ThrottleReasons::SW_THERMAL_SLOWDOWN;
        cards.push(Activity {
            name: device.name().unwrap_or_else(|_| "GPU".into()),
            busy: device.utilization_rates().map_or(0.0, |u| u.gpu as f32),
            watts: device.power_usage().ok().map(|mw| mw as f32 / 1000.0),
            celsius: device
                .temperature(TemperatureSensor::Gpu)
                .ok()
                .map(|t| t as f32),
            limit: device
                .temperature_threshold(TemperatureThreshold::Slowdown)
                .ok()
                .map(|t| t as f32),
            slowed: device
                .current_throttle_reasons()
                .is_ok_and(|r| r.intersects(hot)),
            fan: device.fan_speed(0).ok(),
        });
        // Older cards don't say; then only the total is known.
        let mut samples: HashMap<u32, (u32, u32)> = HashMap::new();
        for s in device.process_utilization_stats(since).unwrap_or_default() {
            let (total, count) = samples.entry(s.pid).or_default();
            *total += s.sm_util.min(100);
            *count += 1;
        }
        for (pid, (total, count)) in samples {
            *processes.entry(pid).or_default() += total as f32 / count as f32;
        }
    }
    (cards, processes)
}
