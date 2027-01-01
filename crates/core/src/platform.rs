//! Everything that differs between Linux, macOS and Windows.

use std::path::{Path, PathBuf};

/// True when we can see which files programs have open, not just where they run.
pub const SEES_OPEN_FILES: bool = cfg!(target_os = "linux");

/// A shell command that deletes `path`, for the person to copy. Never run by Traybelt.
pub fn delete_command(path: &Path) -> String {
    let text = path.display().to_string();
    if cfg!(windows) {
        format!(
            "Remove-Item -Recurse -LiteralPath '{}'",
            text.replace('\'', "''")
        )
    } else {
        format!("rm -r {}", quote(&text))
    }
}

/// Quote one argument for a POSIX shell.
pub fn quote(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:@%=,".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::fs;

    fn kb_field(text: &str, name: &str) -> Option<u64> {
        let line = text
            .lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
        Some(
            line.trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()?
                * 1024,
        )
    }

    /// (RAM, is an estimate). PSS splits shared memory fairly so that apps add up;
    /// it is hidden for other users' processes, which get an estimate.
    pub fn process_ram(pid: u32, _resident: u64) -> (u64, bool) {
        let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap_or_default();
        if let Some(pss) = kb_field(&rollup, "Pss") {
            return (pss, false);
        }
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        let field = |n| kb_field(&status, n).unwrap_or(0);
        (field("RssAnon") + field("RssShmem"), true)
    }

    pub fn process_swap(pid: u32) -> u64 {
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        kb_field(&status, "VmSwap").unwrap_or(0)
    }

    /// Files a process has open or mapped.
    pub fn open_files(pid: u32) -> Vec<PathBuf> {
        let maps = fs::read_to_string(format!("/proc/{pid}/maps")).unwrap_or_default();
        let mut out: Vec<PathBuf> = maps
            .lines()
            .filter_map(|l| Some(PathBuf::from(&l[l.find('/')?..])))
            .collect();
        out.dedup();
        if let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) {
            out.extend(
                fds.flatten()
                    .filter_map(|e| fs::read_link(e.path()).ok())
                    .filter(|p| p.is_absolute()),
            );
        }
        out
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    pub fn process_ram(_pid: u32, resident: u64) -> (u64, bool) {
        (resident, true)
    }

    pub fn process_swap(_pid: u32) -> u64 {
        0
    }

    pub fn open_files(_pid: u32) -> Vec<PathBuf> {
        vec![]
    }
}

pub use imp::*;
