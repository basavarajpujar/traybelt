// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Traybelt runs as two processes: a small one for the tray that stays, and one
//! for the window that ends when it is closed. A web view keeps its libraries in
//! memory for as long as its process lives, so this is what gives the memory back.

mod commands;
mod launcher;
mod tray;
mod updates;
mod window;

use tauri::RunEvent;

/// Started at login: tray only, no window.
const BACKGROUND: &str = "--background";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == window::FLAG) {
        window::run(args.get(1).map_or("", String::as_str));
    } else {
        run_tray(args.iter().any(|a| a == BACKGROUND));
    }
}

/// In one place because the macro may only be used once per program.
fn context() -> tauri::Context {
    tauri::generate_context!()
}

fn run_tray(background: bool) {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            launcher::show(app, "");
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args([BACKGROUND])
                .build(),
        )
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(launcher::Launcher::default())
        .setup(move |app| {
            // The window has its own process, and with it the Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let tray = tray::create(app.handle());
            if let Err(error) = &tray {
                eprintln!("traybelt: no tray icon: {error}");
                launcher::quit_with_window(app.handle());
            }
            if tray.is_err() || !background {
                launcher::show(app.handle(), "");
            }
            Ok(())
        })
        .build(context())
        .expect("could not start Traybelt")
        .run(|_, event| {
            // Having no window is normal here.
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}
