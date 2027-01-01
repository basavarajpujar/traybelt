//! Tray icon: live figures, and a way into each utility.

use crate::launcher::show;
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};
use tauri_plugin_autostart::ManagerExt;
use traybelt_core::{disk, human, memory};

const REFRESH: Duration = Duration::from_secs(5);
/// (id, title) of each utility in the menu; ids match `ui/src/tools`.
const TOOLS: [(&str, &str); 3] = [
    ("memory", "Memory"),
    ("disk", "Disk cleanup"),
    ("ports", "Network ports"),
];

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let figure = || MenuItem::new(app, "…", false, None::<&str>);
    let (ram, vram, space) = (figure()?, figure()?, figure()?);
    let login = CheckMenuItem::with_id(
        app,
        "login",
        "Start at login",
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;
    let menu = Menu::with_items(
        app,
        &[&ram, &vram, &space, &PredefinedMenuItem::separator(app)?],
    )?;
    for (id, title) in TOOLS {
        menu.append(&MenuItem::with_id(
            app,
            format!("open:{id}"),
            title,
            true,
            None::<&str>,
        )?)?;
    }
    menu.append_items(&[
        &PredefinedMenuItem::separator(app)?,
        &login,
        &MenuItem::with_id(app, "quit", "Quit Traybelt", true, None::<&str>)?,
    ])?;

    let toggle = login.clone();
    let tray = TrayIconBuilder::with_id("main")
        .icon(tauri::image::Image::from_bytes(include_bytes!(
            "../icons/64x64.png"
        ))?)
        .tooltip("Traybelt")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(not(windows)))
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "quit" => app.exit(0),
            "login" => {
                let auto = app.autolaunch();
                let result = if auto.is_enabled().unwrap_or(false) {
                    auto.disable()
                } else {
                    auto.enable()
                };
                if let Err(error) = result {
                    eprintln!("traybelt: could not change start at login: {error}");
                }
                let _ = toggle.set_checked(auto.is_enabled().unwrap_or(false));
            }
            id => {
                if let Some(tool) = id.strip_prefix("open:") {
                    show(app, tool);
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            // Windows: left click opens the window, right click the menu.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if cfg!(windows) {
                    show(tray.app_handle(), "");
                }
            }
        })
        .build(app)?;

    std::thread::spawn(move || loop {
        let text = figures();
        let set = |item: &MenuItem<Wry>, text: &str| {
            let _ = item.set_text(text);
        };
        set(&ram, &text.ram);
        set(&vram, &text.vram);
        set(&space, &text.disk);
        if cfg!(windows) {
            let _ = tray.set_tooltip(Some(format!("{}\n{}", text.ram, text.vram)));
        } else {
            let _ = tray.set_title(Some(&text.short));
        }
        std::thread::sleep(REFRESH);
    });
    Ok(())
}

struct Figures {
    ram: String,
    vram: String,
    disk: String,
    /// Shown next to the icon.
    short: String,
}

fn figures() -> Figures {
    let levels = memory::levels();
    let whole = |bytes: u64| format!("{:.0}G", bytes as f64 / traybelt_core::GIB as f64);
    let (total, free) = levels
        .gpus
        .iter()
        .fold((0, 0), |(t, f), g| (t + g.total, f + g.free));
    let home = dirs_drive();
    Figures {
        ram: format!(
            "RAM: {} left of {}",
            human(levels.ram.free),
            human(levels.ram.total)
        ),
        vram: if total > 0 {
            format!("VRAM: {} left of {}", human(free), human(total))
        } else {
            "VRAM: not available".into()
        },
        disk: home.map_or("Disk: not available".into(), |d| {
            format!("Disk: {} left of {}", human(d.free), human(d.total))
        }),
        short: if total > 0 {
            format!("{} · GPU {}", whole(levels.ram.free), whole(free))
        } else {
            whole(levels.ram.free)
        },
    }
}

/// The drive holding the home folder.
fn dirs_drive() -> Option<disk::Drive> {
    let home = std::env::home_dir()?;
    disk::drives()
        .into_iter()
        .filter(|d| home.starts_with(&d.mount))
        .max_by_key(|d| d.mount.as_os_str().len())
}
