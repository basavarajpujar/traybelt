//! Looks through personal folders for generated project folders and very large files.

use super::measure::{identity, on_disk};
use rayon::prelude::*;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Default)]
pub struct Found {
    /// (folder, how it comes back)
    pub builds: Vec<(PathBuf, &'static str)>,
    /// (file, size, last change)
    pub files: Vec<(PathBuf, u64, Option<SystemTime>)>,
}

impl Found {
    fn merge(mut self, other: Found) -> Found {
        self.builds.extend(other.builds);
        self.files.extend(other.files);
        self
    }
}

/// How a generated folder can be recreated, or None if it isn't one.
/// Ambiguous names count only next to the file that proves what they are.
fn restores(parent: &Path, name: &str, siblings: &HashSet<OsString>) -> Option<&'static str> {
    let beside = |n: &str| siblings.contains(&OsString::from(n));
    match name {
        "node_modules" if beside("package.json") => Some("Reinstall with npm, yarn or pnpm"),
        ".next" | ".nuxt" | ".turbo" | ".parcel-cache" => {
            Some("Recreated by the next build or dev run")
        }
        "target" if beside("Cargo.toml") => Some("Recreated by cargo build"),
        "Library" if beside("Assets") && beside("ProjectSettings") => {
            Some("Unity imports it again, slowly")
        }
        _ if parent.join(name).join("pyvenv.cfg").exists() => {
            Some("Recreate the environment and reinstall its packages")
        }
        _ => None,
    }
}

pub fn scan(dir: &Path, big: u64) -> Found {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return Found::default();
    };
    walk(dir, identity(&meta).0, big)
}

fn walk(dir: &Path, device: u64, big: u64) -> Found {
    let mut found = Found::default();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    let entries: Vec<_> = entries.flatten().collect();
    let names: HashSet<OsString> = entries.iter().map(|e| e.file_name()).collect();
    let mut deeper = Vec::new();
    for entry in entries {
        // Not following links: this is the entry's own metadata.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(how) = restores(dir, &name, &names) {
                found.builds.push((path, how));
            } else if name != ".git"
                && name != "node_modules"
                && entry.metadata().is_ok_and(|m| identity(&m).0 == device)
            {
                deeper.push(path);
            }
        } else if kind.is_file() {
            if let Ok(m) = entry.metadata() {
                if on_disk(&m) >= big {
                    found.files.push((path, on_disk(&m), m.modified().ok()));
                }
            }
        }
    }
    let below = deeper
        .par_iter()
        .map(|d| walk(d, device, big))
        .reduce(Found::default, Found::merge);
    found.merge(below)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_takes_proven_folders() {
        let dir = tempfile::tempdir().unwrap();
        for d in [
            "web/node_modules/a",
            "loose/node_modules",
            "rust/target",
            "docs/target",
            "py/env",
        ] {
            fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        for f in ["web/package.json", "rust/Cargo.toml", "py/env/pyvenv.cfg"] {
            fs::write(dir.path().join(f), "").unwrap();
        }
        let mut names: Vec<_> = scan(dir.path(), 1 << 30)
            .builds
            .into_iter()
            .map(|(p, _)| p.strip_prefix(dir.path()).unwrap().to_path_buf())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["py/env", "rust/target", "web/node_modules"].map(PathBuf::from)
        );
    }
}
