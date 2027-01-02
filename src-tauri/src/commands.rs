//! What the window may ask for. `async` keeps slow work off the interface thread.

use tauri::AppHandle;
use traybelt_core::{
    containers::ContainersReport, cpu::CpuReport, git::GitReport, servers::Server,
};
use traybelt_core::{disk::DiskReport, memory::MemoryReport, ports::PortsReport};

#[tauri::command(async)]
pub fn memory() -> MemoryReport {
    traybelt_core::memory::report()
}

#[tauri::command(async)]
pub fn cpu() -> Result<CpuReport, String> {
    traybelt_core::cpu::report()
}

#[tauri::command(async)]
pub fn disk() -> DiskReport {
    traybelt_core::disk::report()
}

#[tauri::command(async)]
pub fn ports() -> Result<PortsReport, String> {
    traybelt_core::ports::report()
}

#[tauri::command(async)]
pub fn servers() -> Result<Vec<Server>, String> {
    traybelt_core::servers::report()
}

#[tauri::command(async)]
pub fn containers() -> ContainersReport {
    traybelt_core::containers::report()
}

#[tauri::command(async)]
pub fn git() -> GitReport {
    traybelt_core::git::report()
}

#[tauri::command(async)]
pub fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    crate::window::copy(&app, &text)
}

#[tauri::command(async)]
pub fn show_in_folder(path: std::path::PathBuf) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}
