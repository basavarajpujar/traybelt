// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod tray;

use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

/// Started at login: tray only, no window.
const BACKGROUND: &str = "--background";

/// Show a utility, opening the window if needed.
pub fn open_window(app: &AppHandle, tool: &str) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("main") {
        if !tool.is_empty() {
            window.emit("open-tool", tool)?;
        }
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    WebviewWindowBuilder::new(
        app,
        "main",
        WebviewUrl::App(format!("index.html#{tool}").into()),
    )
    .title("Traybelt")
    .inner_size(940.0, 720.0)
    .min_inner_size(560.0, 420.0)
    .build()?;
    Ok(())
}

/// `open_window` for places that can't pass an error on.
pub fn show(app: &AppHandle, tool: &str) {
    if let Err(error) = open_window(app, tool) {
        eprintln!("traybelt: could not open the window: {error}");
    }
}

fn main() {
    // WebKitGTK can show an empty window with NVIDIA's driver unless this is off.
    #[cfg(target_os = "linux")]
    if std::path::Path::new("/proc/driver/nvidia").exists()
        && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
    {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show(app, "");
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args([BACKGROUND])
                .build(),
        )
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::memory,
            commands::disk,
            commands::copy_text,
            commands::show_in_folder
        ])
        .setup(|app| {
            let tray = tray::create(app.handle());
            if let Err(error) = &tray {
                eprintln!("traybelt: no tray icon: {error}");
            }
            if tray.is_err() || !std::env::args().any(|a| a == BACKGROUND) {
                open_window(app.handle(), "")?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("could not start Traybelt")
        .run(|_, event| {
            // Closing the window ends its page process and leaves the tray running.
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}
