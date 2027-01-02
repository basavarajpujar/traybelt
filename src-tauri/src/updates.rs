//! Looks for a newer Traybelt, and says so in the tray menu. Never downloads or installs it.
//!
//! This is the only thing in Traybelt that uses the internet. It asks GitHub where
//! the "latest release" link leads, and the answer ends in the version number.

use semver::Version;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime};
use std::{fs, io};
use tauri::{AppHandle, Manager};

pub const LATEST: &str = "https://github.com/basavarajpujar/traybelt/releases/latest";
/// Gives the network time to connect after logging in.
const FIRST: Duration = Duration::from_secs(20);
/// How often to see if a check is due. A single day-long wait would stretch while asleep.
const WAKE: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Having this file means checking is turned off.
fn off_file(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("no-update-check"))
}

pub fn enabled(app: &AppHandle) -> bool {
    // If we can't tell what was chosen, stay off the internet.
    off_file(app).is_some_and(|file| file.try_exists().is_ok_and(|off| !off))
}

pub fn set_enabled(app: &AppHandle, on: bool) -> io::Result<()> {
    let file = off_file(app).ok_or_else(|| io::Error::other("no settings folder"))?;
    if on {
        match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    } else {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, "")
    }
}

/// Check soon after starting, then daily. A message on `now` asks for a check at once.
pub fn watch(app: AppHandle, now: Receiver<()>, found: impl Fn(&Version) + Send + 'static) {
    std::thread::spawn(move || {
        let mut wait = FIRST;
        let mut checked: Option<SystemTime> = None;
        loop {
            let asked = match now.recv_timeout(wait) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            wait = WAKE;
            // A clock set backwards counts as due.
            let due = checked.is_none_or(|at| at.elapsed().map_or(true, |past| past >= DAY));
            if !enabled(&app) || !(asked || due) {
                continue;
            }
            // Being offline is normal: say nothing and try again in an hour.
            if let Ok(latest) = latest() {
                checked = Some(SystemTime::now());
                if latest > app.package_info().version {
                    found(&latest);
                }
            }
        }
    });
}

fn latest() -> Result<Version, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("Traybelt")
        .build()
        .into();
    let answer = agent.head(LATEST).call().map_err(|e| e.to_string())?;
    let link = answer.headers().get("location");
    link.and_then(|l| l.to_str().ok())
        .and_then(version)
        .ok_or_else(|| "unexpected answer".into())
}

/// The version at the end of ".../releases/tag/v1.2.3".
fn version(link: &str) -> Option<Version> {
    Version::parse(link.rsplit_once("/releases/tag/v")?.1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_from_the_link() {
        let base = "https://github.com/someone/app/releases";
        let v = |tag: &str| version(&format!("{base}/tag/{tag}"));
        assert_eq!(v("v1.2.3"), Some(Version::new(1, 2, 3)));
        assert!(v("v0.10.0") > v("v0.9.0"), "compared as numbers, not text");
        assert_eq!(v("nightly"), None);
        assert_eq!(version(base), None, "no release yet");
    }
}
