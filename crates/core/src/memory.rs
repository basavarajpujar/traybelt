//! RAM, swap and VRAM: what is left and who is using it.

use crate::gpu::{self, Gpu};
use crate::{ai, process};
use serde::Serialize;
use sysinfo::System;

#[derive(Debug, Serialize)]
pub struct Level {
    pub total: u64,
    pub free: u64,
}

/// Cheap enough to run every few seconds for the tray.
#[derive(Debug, Serialize)]
pub struct Levels {
    pub ram: Level,
    pub swap: Level,
    pub gpus: Vec<Gpu>,
}

#[derive(Debug, Serialize)]
pub struct App {
    pub name: String,
    pub ram: u64,
    pub swap: u64,
    pub vram: u64,
    pub processes: usize,
    pub estimated: bool,
}

#[derive(Debug, Serialize)]
pub struct LoadedModel {
    /// Empty when something computes on the GPU but its model can't be identified.
    pub names: Vec<String>,
    pub app: String,
    pub pid: u32,
    pub ram: u64,
    pub vram: u64,
}

#[derive(Debug, Serialize)]
pub struct MemoryReport {
    pub levels: Levels,
    pub apps: Vec<App>,
    pub models: Vec<LoadedModel>,
}

pub fn levels() -> Levels {
    // A total of 0 tells the interface that the figure isn't available.
    let (mut ram, mut swap) = (Level { total: 0, free: 0 }, Level { total: 0, free: 0 });
    if let Ok(mut system) = System::new() {
        system.refresh_memory();
        ram = Level {
            total: system.total_memory(),
            free: system.available_memory(),
        };
        swap = Level {
            total: system.total_swap(),
            free: system.free_swap(),
        };
    }
    Levels {
        ram,
        swap,
        gpus: gpu::gpus(),
    }
}

pub fn report() -> MemoryReport {
    let processes = process::list(&ai::ollama_models());
    let mut apps: Vec<App> = process::by_app(&processes)
        .into_iter()
        .map(|(name, group)| App {
            name: name.to_string(),
            ram: group.iter().map(|p| p.ram).sum(),
            swap: group.iter().map(|p| p.swap).sum(),
            vram: group.iter().map(|p| p.vram).sum(),
            processes: group.len(),
            estimated: group.iter().any(|p| p.estimated),
        })
        .collect();
    apps.sort_by(|a, b| b.ram.cmp(&a.ram).then_with(|| a.name.cmp(&b.name)));
    let mut models: Vec<LoadedModel> = processes
        .into_iter()
        .filter(|p| !p.models.is_empty() || (p.compute && p.vram > 0))
        .map(|p| LoadedModel {
            names: p.models,
            app: p.app,
            pid: p.pid,
            ram: p.ram,
            vram: p.vram,
        })
        .collect();
    models.sort_by_key(|m| std::cmp::Reverse(m.vram + m.ram));
    MemoryReport {
        levels: levels(),
        apps,
        models,
    }
}
