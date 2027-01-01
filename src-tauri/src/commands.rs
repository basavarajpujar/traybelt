//! What the window may ask for. `async` keeps slow work off the interface thread.

use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;
use traybelt_core::{disk::DiskReport, memory::MemoryReport};

#[tauri::command(async)]
pub fn memory() -> MemoryReport {
    traybelt_core::memory::report()
}

#[tauri::command(async)]
pub fn disk() -> DiskReport {
    traybelt_core::disk::report()
}

#[tauri::command]
pub fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn show_in_folder(path: std::path::PathBuf) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}
