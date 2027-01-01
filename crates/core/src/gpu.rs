//! Video memory, through NVIDIA's own library. Other GPU makers are not supported yet.

use nvml_wrapper::enums::device::UsedGpuMemory;
use nvml_wrapper::Nvml;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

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
