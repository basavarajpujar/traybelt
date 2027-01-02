//! Window side: its own process, started by `launcher` and gone when closed.

use crate::commands;
use std::io::{self, BufRead, Write};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// `traybelt --window <tool>`; only meant to be run by the tray process.
pub const FLAG: &str = "--window";

/// The tray's answers to copy requests.
pub struct Answers(Mutex<Receiver<Result<(), String>>>);

pub fn run(tool: &str) {
    // WebKitGTK can show an empty window with NVIDIA's driver unless this is off.
    #[cfg(target_os = "linux")]
    if std::path::Path::new("/proc/driver/nvidia").exists()
        && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
    {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    let page = format!("index.html#{tool}");
    let (send, answers) = channel();
    tauri::Builder::default()
        .manage(Answers(Mutex::new(answers)))
        .invoke_handler(tauri::generate_handler![
            commands::memory,
            commands::cpu,
            commands::disk,
            commands::ports,
            commands::servers,
            commands::containers,
            commands::git,
            commands::copy_text,
            commands::show_in_folder
        ])
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App(page.into()))
                .title("Traybelt")
                .inner_size(940.0, 720.0)
                .min_inner_size(560.0, 420.0)
                .build()?;
            let app = app.handle().clone();
            std::thread::spawn(move || {
                for line in io::stdin().lock().lines().map_while(Result::ok) {
                    if let Some(tool) = line.strip_prefix("open ") {
                        if let Err(error) = focus(&app, tool) {
                            eprintln!("traybelt: could not show the window: {error}");
                        }
                    } else if line == "copied" {
                        let _ = send.send(Ok(()));
                    } else if let Some(why) = line.strip_prefix("failed ") {
                        let _ = send.send(Err(why.to_string()));
                    }
                }
                // The tray process has quit.
                app.exit(0);
            });
            Ok(())
        })
        .run(crate::context())
        .expect("could not open Traybelt's window");
}

fn focus(app: &AppHandle, tool: &str) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    if !tool.is_empty() {
        window.emit("open-tool", tool)?;
    }
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

/// Ask the tray process to copy, so the text outlives this window.
pub fn copy(app: &AppHandle, text: &str) -> Result<(), String> {
    let answers = app.state::<Answers>();
    let answers = answers.0.lock().unwrap_or_else(PoisonError::into_inner);
    while answers.try_recv().is_ok() {} // a late answer to an earlier request
    let text = serde_json::to_string(text).map_err(|e| e.to_string())?;
    writeln!(io::stdout(), "copy {text}").map_err(|e| e.to_string())?;
    answers
        .recv_timeout(Duration::from_secs(3))
        .unwrap_or_else(|_| Err("no answer from the tray".into()))
}
