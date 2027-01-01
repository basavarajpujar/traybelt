//! Disk space, and what could be cleared. Only ever reports.

pub mod measure;
pub mod scan;

use crate::{ai, human, platform, process, GIB, MIB};
use measure::{measure, on_disk, Size};
use platform::{delete_command, quote};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use sysinfo::Disks;

/// Smaller finds are left out.
const MIN: u64 = 50 * MIB;
/// A personal file is listed from this size.
const BIG_FILE: u64 = GIB;
const KEEP_JOURNAL: u64 = 500 * MIB;
const WEEK: Duration = Duration::from_secs(7 * 86400);

#[derive(Debug, Serialize)]
pub struct Drive {
    pub mount: PathBuf,
    pub total: u64,
    pub free: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Cache,
    Leftover,
    Build,
    Model,
    Personal,
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub group: Group,
    pub name: String,
    pub path: PathBuf,
    /// What deleting it would actually free.
    pub bytes: u64,
    pub partial: bool,
    pub in_use: bool,
    /// Unix seconds: last change, or download date for models.
    pub changed: Option<u64>,
    pub note: String,
    /// Command for the person to run. Never run by Traybelt.
    pub command: Option<String>,
}

impl Candidate {
    fn new(group: Group, name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Candidate {
            group,
            name: name.into(),
            path: path.into(),
            bytes: 0,
            partial: false,
            in_use: false,
            changed: None,
            note: String::new(),
            command: None,
        }
    }
    fn note(mut self, text: impl Into<String>) -> Self {
        self.note = text.into();
        self
    }
    fn command(mut self, text: impl Into<String>) -> Self {
        self.command = Some(text.into());
        self
    }
    fn deletable(self) -> Self {
        let text = delete_command(&self.path);
        self.command(text)
    }
    fn add_note(&mut self, text: &str) {
        if !self.note.is_empty() {
            self.note.push_str(". ");
        }
        self.note.push_str(text);
    }
    fn sized(mut self, size: &Size) -> Self {
        self.bytes = size.frees;
        self.partial = size.partial;
        if size.total - size.frees >= MIN {
            self.add_note(&format!(
                "{} more is shared with other folders",
                human(size.total - size.frees)
            ));
        }
        self
    }
}

#[derive(Debug, Serialize)]
pub struct DiskReport {
    pub drives: Vec<Drive>,
    pub candidates: Vec<Candidate>,
    /// Whether "in use" covers open files, or only where programs run.
    pub sees_open_files: bool,
}

fn seconds(t: SystemTime) -> Option<u64> {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Path with the home folder shortened to ~.
fn short(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => Path::new("~").join(rest).display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

pub fn drives() -> Vec<Drive> {
    let mut seen = HashSet::new();
    let Ok(disks) = Disks::new_with_refreshed_list() else {
        return vec![];
    };
    let mut out: Vec<Drive> = disks
        .iter()
        .filter(|d| d.total_space() >= 2 * GIB && d.file_system() != "squashfs")
        // macOS lists its internal volumes too; they share the same space.
        .filter(|d| !d.mount_point().starts_with("/System/Volumes"))
        .filter(|d| cfg!(windows) || seen.insert(d.name().to_os_string()))
        .map(|d| Drive {
            mount: d.mount_point().to_path_buf(),
            total: d.total_space(),
            free: d.available_space(),
        })
        .collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

/// Caches, leftovers and models at known places, still to be measured.
fn known_places(home: &Path) -> Vec<Candidate> {
    use Group::*;
    let mut out = Vec::new();
    let hub = std::env::var_os("HF_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".cache/huggingface"));
    for path in children(&hub.join("hub")) {
        if let Some(name) = ai::hugging_face_name(&file_name(&path)) {
            out.push(
                Candidate::new(Model, name, path)
                    .note("Hugging Face")
                    .deletable(),
            );
        }
    }
    for path in children(&hub)
        .into_iter()
        .filter(|p| is_real_dir(p) && file_name(p) != "hub")
    {
        out.push(
            Candidate::new(Cache, format!("Hugging Face {}", file_name(&path)), path).deletable(),
        );
    }
    for (folder, name) in [
        ("torch", "PyTorch weights"),
        ("hy3dgen", "Hunyuan3D weights"),
        ("whisper", "Whisper weights"),
        ("modelscope", "ModelScope models"),
    ] {
        out.push(Candidate::new(Model, name, home.join(".cache").join(folder)).deletable());
    }

    // Windows mixes caches with app data, so only known folders are offered there.
    if !cfg!(windows) {
        let mut roots = vec![home.join(".cache")];
        if cfg!(target_os = "macos") {
            roots.push(home.join("Library/Caches"));
        }
        for path in roots
            .iter()
            .flat_map(|r| children(r))
            .filter(|p| is_real_dir(p))
        {
            let name = file_name(&path);
            let item = Candidate::new(Cache, short(&path, home), &path);
            out.push(match name.as_str() {
                "huggingface" | "torch" | "hy3dgen" | "whisper" | "modelscope" => continue,
                "pip" => item.command("pip cache purge"),
                "uv" => item.command("uv cache clean"),
                "composer" => item.command("composer clear-cache"),
                "google-chrome" | "chromium" | "mozilla" | "Google" => {
                    item.note("Clear it from the browser's settings")
                }
                _ => item.deletable(),
            });
        }
    } else if let Some(local) = dirs::data_local_dir() {
        for (folder, command) in [
            ("pip\\Cache", "pip cache purge"),
            ("uv\\cache", "uv cache clean"),
            ("npm-cache", "npm cache clean --force"),
        ] {
            out.push(Candidate::new(Cache, folder, local.join(folder)).command(command));
        }
    }
    out.push(
        Candidate::new(Cache, "npm download cache", home.join(".npm/_cacache"))
            .command("npm cache clean --force"),
    );
    for folder in [
        ".npm/_npx",
        ".gradle/caches",
        ".cargo/registry",
        "go/pkg/mod/cache",
    ] {
        out.push(
            Candidate::new(Cache, short(&home.join(folder), home), home.join(folder)).deletable(),
        );
    }
    for conda in ["miniconda3", "anaconda3", "miniforge3", "mambaforge"] {
        let root = home.join(conda);
        out.push(
            Candidate::new(Cache, "conda package cache", root.join("pkgs"))
                .command("conda clean --all"),
        );
        for env in children(&root.join("envs"))
            .into_iter()
            .filter(|p| is_real_dir(p))
        {
            let name = file_name(&env);
            let command = format!("conda env remove -n {}", quote(&name));
            out.push(
                Candidate::new(Build, format!("conda: {name}"), env)
                    .note("Recreate the environment and reinstall its packages")
                    .command(command),
            );
        }
    }
    for path in children(&home.join("Downloads")) {
        out.push(Candidate::new(Personal, short(&path, home), path));
    }
    if cfg!(target_os = "linux") {
        out.push(
            Candidate::new(Leftover, "Trash", home.join(".local/share/Trash"))
                .command("gio trash --empty"),
        );
        out.push(
            Candidate::new(Leftover, "System journal", "/var/log/journal")
                .note("If trimmed to 500 MB")
                .command("sudo journalctl --vacuum-size=500M"),
        );
        out.push(
            Candidate::new(Leftover, "Crash reports", "/var/crash").command("sudo rm /var/crash/*"),
        );
        out.push(
            Candidate::new(Cache, "apt package downloads", "/var/cache/apt/archives")
                .command("sudo apt clean"),
        );
    } else if cfg!(target_os = "macos") {
        out.push(
            Candidate::new(Leftover, "Trash", home.join(".Trash")).note("Empty it from the Dock"),
        );
    }
    out
}

/// Measured straight away rather than as one folder.
fn linux_leftovers() -> Vec<Candidate> {
    let mut out = Vec::new();
    if !cfg!(target_os = "linux") {
        return out;
    }
    let mut rotated = 0;
    let mut stack = vec![PathBuf::from("/var/log")];
    while let Some(dir) = stack.pop() {
        for path in children(&dir) {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let ext = path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let old = matches!(ext.as_str(), "gz" | "xz" | "old")
                || (!ext.is_empty() && ext.bytes().all(|b| b.is_ascii_digit()));
            if meta.is_dir() && path != Path::new("/var/log/journal") {
                stack.push(path);
            } else if meta.is_file() && old {
                rotated += on_disk(&meta);
            }
        }
    }
    let mut logs = Candidate::new(Group::Leftover, "Old rotated logs", "/var/log")
        .note("Files in /var/log ending .1, .gz and similar")
        .command(r"sudo find /var/log -type f -regex '.*\.\(gz\|xz\|old\|[0-9]+\)' -delete");
    logs.bytes = rotated;
    out.push(logs);

    let listing = std::process::Command::new("snap")
        .args(["list", "--all"])
        .env("LC_ALL", "C")
        .output();
    let listing = listing
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let snaps: Vec<Vec<&str>> = listing
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect())
        .filter(|c: &Vec<&str>| c.len() >= 6)
        .collect();
    let enabled: HashSet<&str> = snaps
        .iter()
        .filter(|c| !c[c.len() - 1].contains("disabled"))
        .map(|c| c[0])
        .collect();
    for c in snaps
        .iter()
        .filter(|c| c[c.len() - 1].contains("disabled") && enabled.contains(c[0]))
    {
        let path = format!("/var/lib/snapd/snaps/{}_{}.snap", c[0], c[2]);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let mut item = Candidate::new(
            Group::Leftover,
            format!("Old snap: {} {}", c[0], c[1]),
            path,
        )
        .note("A newer version is installed")
        .command(format!("sudo snap remove {} --revision={}", c[0], c[2]));
        item.bytes = on_disk(&meta);
        out.push(item);
    }
    out
}

fn ollama_candidates(models: &[ai::OllamaModel]) -> Vec<Candidate> {
    let mut owners: HashMap<(&Path, &str), usize> = HashMap::new();
    for m in models {
        for b in &m.blobs {
            *owners.entry((&m.root, b)).or_default() += 1;
        }
    }
    let size_up = |m: &ai::OllamaModel| {
        let mut item = Candidate::new(Group::Model, &m.name, &m.root)
            .note("Ollama")
            .command(format!("ollama rm {}", quote(&m.name)));
        let mut shared = 0;
        for b in &m.blobs {
            let Ok(meta) = fs::metadata(m.root.join("blobs").join(format!("sha256-{b}"))) else {
                continue;
            };
            if owners[&(m.root.as_path(), b.as_str())] == 1 {
                item.bytes += on_disk(&meta);
            } else {
                shared += on_disk(&meta);
            }
            item.changed = item.changed.max(meta.modified().ok().and_then(seconds));
        }
        if shared >= MIN {
            item.add_note(&format!(
                "{} more is shared with other models",
                human(shared)
            ));
        }
        item
    };
    models.iter().map(size_up).collect()
}

/// This user's files in /tmp that nothing has touched for a week.
#[cfg(target_os = "linux")]
fn old_temp(used: &HashSet<PathBuf>) -> Option<Candidate> {
    use std::os::unix::fs::MetadataExt;
    let me = unsafe { libc::getuid() };
    let mine: Vec<PathBuf> = children(Path::new("/tmp"))
        .into_iter()
        .filter(|p| !file_name(p).starts_with('.') && !used.contains(p))
        .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.uid() == me))
        .collect();
    let old: Vec<u64> = mine
        .par_iter()
        .map(|p| measure(p))
        .filter(|s| {
            s.newest
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > WEEK)
        })
        .map(|s| s.frees)
        .collect();
    let mut item = Candidate::new(
        Group::Leftover,
        format!("{} old items in /tmp", old.len()),
        "/tmp",
    )
    .note("Yours, untouched for a week. A restart may clear them too");
    item.bytes = old.iter().sum();
    Some(item)
}
#[cfg(not(target_os = "linux"))]
fn old_temp(_: &HashSet<PathBuf>) -> Option<Candidate> {
    let _ = WEEK;
    None
}

fn is_database(path: &Path) -> bool {
    let name = file_name(path).to_lowercase();
    [".ibd", ".myd", ".mdb", ".sqlite", ".sqlite3", ".db"]
        .iter()
        .any(|e| name.ends_with(e))
        || ["ibdata", "undo_", "binlog.", "ib_logfile"]
            .iter()
            .any(|s| name.starts_with(s))
}

/// Takes several seconds: it looks through the whole home folder.
pub fn report() -> DiskReport {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let build = rayon::ThreadPoolBuilder::new()
        .num_threads((cores / 2).clamp(2, 8))
        .build();
    let candidates = match build {
        Ok(pool) => pool.install(find_candidates),
        Err(_) => find_candidates(),
    };
    DiskReport {
        drives: drives(),
        candidates,
        sees_open_files: platform::SEES_OPEN_FILES,
    }
}

fn find_candidates() -> Vec<Candidate> {
    let Some(home) = dirs::home_dir() else {
        return vec![];
    };
    let ollama = ai::ollama_models();
    let processes = process::list(&ollama);
    let used = process::paths_in_use(&processes);
    let active: HashSet<&str> = processes
        .iter()
        .flat_map(|p| p.models.iter().map(String::as_str))
        .collect();
    let chrome_runs = processes.iter().any(|p| p.app == "chrome");
    // A terminal sitting in the home folder doesn't make everything below it busy.
    let folders: HashSet<&Path> = processes
        .iter()
        .filter_map(|p| p.cwd.as_deref())
        .filter(|c| !home.starts_with(c))
        .collect();

    let measured = || {
        let places: Vec<Candidate> = known_places(&home)
            .into_iter()
            .filter(|c| fs::symlink_metadata(&c.path).is_ok())
            .collect();
        places
            .into_par_iter()
            .map(|c| {
                let size = measure(&c.path);
                let mut c = c.sized(&size);
                if c.name == "System journal" {
                    c.bytes = c.bytes.saturating_sub(KEEP_JOURNAL);
                }
                c.in_use = match c.group {
                    Group::Leftover => false,
                    Group::Model => active.contains(c.name.as_str()) || used.contains(&c.path),
                    _ => {
                        used.contains(&c.path) || (chrome_runs && c.path.ends_with("google-chrome"))
                    }
                };
                c
            })
            .collect::<Vec<_>>()
    };
    let scanned = || {
        let skip = [
            "Downloads",
            "miniconda3",
            "anaconda3",
            "miniforge3",
            "mambaforge",
            "snap",
            "go",
            "Library",
            "AppData",
            "Applications",
        ];
        let roots: Vec<PathBuf> = children(&home)
            .into_iter()
            .filter(|p| {
                is_real_dir(p)
                    && !file_name(p).starts_with('.')
                    && !skip.contains(&file_name(p).as_str())
            })
            .collect();
        let found: Vec<scan::Found> = roots.par_iter().map(|r| scan::scan(r, BIG_FILE)).collect();
        let (builds, files): (Vec<_>, Vec<_>) =
            found.into_iter().map(|f| (f.builds, f.files)).unzip();
        let mut out: Vec<Candidate> = builds
            .into_par_iter()
            .flatten()
            .map(|(path, how)| {
                let mut c = Candidate::new(Group::Build, short(&path, &home), &path)
                    .note(how)
                    .deletable()
                    .sized(&measure(&path));
                let project = path.parent().unwrap_or(&path);
                c.in_use = used.contains(&path) || folders.iter().any(|f| f.starts_with(project));
                c
            })
            .collect();
        for (path, bytes, changed) in files.into_iter().flatten() {
            let mut c = Candidate::new(Group::Personal, short(&path, &home), &path);
            c.bytes = bytes;
            c.changed = changed.and_then(seconds);
            c.in_use = used.contains(&path) || folders.iter().any(|f| path.starts_with(f));
            if is_database(&path) {
                c.add_note("Database file: don't delete it by hand");
            }
            out.push(c);
        }
        out
    };
    let ((mut all, more), (temp, leftovers)) = rayon::join(
        || rayon::join(measured, scanned),
        || rayon::join(|| old_temp(&used), linux_leftovers),
    );
    all.extend(more);
    all.extend(temp);
    all.extend(leftovers);
    let mut models = ollama_candidates(&ollama);
    for m in &mut models {
        m.in_use = active.contains(m.name.as_str());
    }
    all.extend(models);
    all.retain(|c| c.bytes >= MIN);
    all.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    all
}
