//! Tray side: starts the window process and talks to it.
//!
//! One message per line. To the window: `open <tool>`, `copied`, `failed <why>`.
//! From the window: `copy <JSON string>`. The tray does the copying because on
//! Linux copied text disappears when the process that copied it ends.

use crate::window::FLAG;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

#[derive(Default)]
struct State {
    /// The open window's input, with its process id.
    window: Option<(u32, ChildStdin)>,
    quit_with_window: bool,
}

#[derive(Default)]
pub struct Launcher(Mutex<State>);

impl Launcher {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Without a tray icon nothing could reopen or quit Traybelt once the window is closed.
pub fn quit_with_window(app: &AppHandle) {
    app.state::<Launcher>().lock().quit_with_window = true;
}

/// Show a utility, or just the window if `tool` is empty.
pub fn show(app: &AppHandle, tool: &str) {
    let launcher = app.state::<Launcher>();
    let mut state = launcher.lock();
    if let Some((_, window)) = &mut state.window {
        if writeln!(window, "open {tool}").is_ok() {
            return;
        }
    }
    match start(app, tool) {
        Ok(window) => state.window = Some(window),
        Err(error) => eprintln!("traybelt: could not open the window: {error}"),
    }
}

fn program() -> io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    // Linux adds this when an update replaced the file while Traybelt was running.
    let text = path.to_string_lossy();
    Ok(text
        .strip_suffix(" (deleted)")
        .map_or(path.clone(), PathBuf::from))
}

fn start(app: &AppHandle, tool: &str) -> io::Result<(u32, ChildStdin)> {
    let mut child = Command::new(program()?)
        .args([FLAG, tool])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let id = child.id();
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other("no connection to the window"));
    };
    let app = app.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some(text) = line.strip_prefix("copy ") {
                let answer = match copy(&app, text) {
                    Ok(()) => "copied".to_string(),
                    Err(error) => format!("failed {}", error.replace('\n', " ")),
                };
                if let Some((_, window)) = &mut app.state::<Launcher>().lock().window {
                    let _ = writeln!(window, "{answer}");
                }
            }
        }
        let _ = child.wait();
        let launcher = app.state::<Launcher>();
        let mut state = launcher.lock();
        if state.window.as_ref().is_some_and(|(open, _)| *open == id) {
            state.window = None;
        }
        if state.quit_with_window {
            app.exit(0);
        }
    });
    Ok((id, input))
}

fn copy(app: &AppHandle, json: &str) -> Result<(), String> {
    let text: String = serde_json::from_str(json).map_err(|e| e.to_string())?;
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}
