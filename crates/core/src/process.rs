//! Running programs, with names people recognise.

use crate::ai::{self, OllamaModel};
use crate::{gpu, platform, MIB};
use regex_lite::Regex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

static INTERPRETER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(node|nodejs|bun|deno|java|ruby|php|perl|pythonw?[\d.]*)(\.exe)?$").unwrap()
});
static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^v?\d[\d.]*$").unwrap());

#[derive(Debug, Clone)]
pub struct Process {
    pub pid: u32,
    pub app: String,
    pub ram: u64,
    pub estimated: bool,
    pub swap: u64,
    pub vram: u64,
    pub compute: bool,
    pub models: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub exe: Option<PathBuf>,
}

pub fn list(ollama: &[OllamaModel]) -> Vec<Process> {
    let Ok(mut system) = System::new() else {
        return vec![];
    };
    let what = ProcessRefreshKind::nothing()
        .without_tasks()
        .with_memory()
        .with_cmd(UpdateKind::Always)
        .with_exe(UpdateKind::Always)
        .with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let on_gpu = gpu::usage();
    let blob_names = ai::blob_names(ollama);

    let mut out = Vec::new();
    for (pid, p) in system.processes() {
        let pid = pid.as_u32();
        let gpu = on_gpu.get(&pid).cloned().unwrap_or_default();
        if p.memory() == 0 && gpu.vram == 0 {
            continue; // kernel thread
        }
        let args = arguments(p);
        let app = label(p.exe(), &args, &p.name().to_string_lossy(), p.cwd());
        let (ram, estimated) = platform::process_ram(pid, p.memory());
        let runtime = gpu.compute || ai::is_runtime(&app);
        let models = if runtime || ram > 200 * MIB {
            ai::models_of(
                &args,
                &platform::open_files(pid),
                runtime,
                &app,
                &blob_names,
            )
        } else {
            vec![]
        };
        out.push(Process {
            pid,
            app,
            ram,
            estimated,
            swap: platform::process_swap(pid),
            vram: gpu.vram,
            compute: gpu.compute,
            models,
            cwd: p.cwd().map(Path::to_path_buf),
            exe: p.exe().map(Path::to_path_buf),
        });
    }
    out
}

/// Just the names of some processes; much quicker than `list`.
pub fn names(pids: &BTreeSet<u32>) -> HashMap<u32, String> {
    let Ok(mut system) = System::new() else {
        return HashMap::new();
    };
    let pids: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
    let what = ProcessRefreshKind::nothing()
        .without_tasks()
        .with_cmd(UpdateKind::Always)
        .with_exe(UpdateKind::Always)
        .with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&pids), true, what);
    system
        .processes()
        .iter()
        .map(|(pid, p)| {
            let args = arguments(p);
            let name = label(p.exe(), &args, &p.name().to_string_lossy(), p.cwd());
            (pid.as_u32(), name)
        })
        .collect()
}

pub(crate) fn arguments(p: &sysinfo::Process) -> Vec<String> {
    p.cmd()
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .filter(|a| !a.is_empty())
        .collect()
}

/// Every path running programs use, plus all parent folders.
pub fn paths_in_use(processes: &[Process]) -> HashSet<PathBuf> {
    let mut used = HashSet::new();
    for p in processes {
        let mut found = platform::open_files(p.pid);
        found.extend(p.cwd.clone());
        found.extend(p.exe.clone());
        for path in found {
            for parent in path.ancestors() {
                if !used.insert(parent.to_path_buf()) {
                    break;
                }
            }
        }
    }
    used
}

pub(crate) fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Project folder containing `cwd`, if it is inside the home folder.
pub(crate) fn project(cwd: &Path) -> Option<String> {
    let home = dirs::home_dir()?;
    if cwd == home || !cwd.starts_with(&home) {
        return None;
    }
    let root = project_root(cwd, &home).unwrap_or(cwd);
    Some(root.file_name()?.to_string_lossy().into_owned())
}

/// Whether a program was built from a project in the home folder, not installed there.
pub(crate) fn built_in_project(exe: &Path) -> bool {
    dirs::home_dir().is_some_and(|home| {
        let hidden = |p: &Path| p.iter().any(|c| c.to_string_lossy().starts_with('.'));
        exe.strip_prefix(&home).is_ok_and(|inside| !hidden(inside))
            && project_root(exe, &home).is_some()
    })
}

fn project_root<'a>(path: &'a Path, home: &Path) -> Option<&'a Path> {
    let markers = [
        ".git",
        "package.json",
        "pyproject.toml",
        "requirements.txt",
        "Cargo.toml",
        "go.mod",
    ];
    path.ancestors()
        .take_while(|p| *p != home)
        .find(|p| markers.iter().any(|m| p.join(m).exists()))
}

fn first_word(args: &[String]) -> &str {
    // Some programs rewrite their title as one long string; keep the part before the options.
    let arg0 = args
        .first()
        .map_or("", |a| a.split(" --").next().unwrap_or(a));
    base(arg0.split(' ').next().unwrap_or(""))
}

fn program_file(exe: Option<&Path>, args: &[String], comm: &str) -> String {
    let name = exe
        .and_then(|e| e.file_name())
        .map(|n| n.to_string_lossy().replace(" (deleted)", ""))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| first_word(args).to_string());
    if name.is_empty() || VERSION.is_match(&name) {
        return comm.to_string();
    }
    name
}

pub(crate) fn is_interpreter(program: &str) -> bool {
    INTERPRETER.is_match(program)
}

/// The program's own name, such as "node" or "mysqld".
pub(crate) fn program(exe: Option<&Path>, args: &[String], comm: &str) -> String {
    let name = program_file(exe, args, comm);
    name.trim_end_matches(".exe").to_string()
}

pub fn label(exe: Option<&Path>, args: &[String], comm: &str, cwd: Option<&Path>) -> String {
    let first_word = first_word(args);
    let name = program_file(exe, args, comm);
    if !INTERPRETER.is_match(&name) {
        return name.trim_end_matches(".exe").to_string();
    }
    let title = if !first_word.is_empty() && !INTERPRETER.is_match(first_word) {
        first_word.to_string() // renamed itself, such as next-server
    } else {
        format!("{} {}", name.trim_end_matches(".exe"), script(args))
            .trim()
            .to_string()
    };
    match cwd.and_then(project) {
        Some(p) => format!("{title} ({p})"),
        None => title,
    }
}

pub(crate) fn script(args: &[String]) -> &str {
    let takes_value = [
        "--import",
        "--require",
        "-r",
        "--loader",
        "-X",
        "-W",
        "-cp",
        "-classpath",
    ];
    let mut rest = args.iter().skip(1);
    while let Some(a) = rest.next() {
        if matches!(a.as_str(), "-c" | "-e" | "-") {
            return "";
        }
        if takes_value.contains(&a.as_str()) {
            rest.next();
        } else if !a.starts_with('-') {
            return base(a);
        }
    }
    ""
}

/// Group key helper for callers that total by app.
pub fn by_app(processes: &[Process]) -> HashMap<&str, Vec<&Process>> {
    let mut map: HashMap<&str, Vec<&Process>> = HashMap::new();
    for p in processes {
        map.entry(&p.app).or_default().push(p);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_programs() {
        let l =
            |exe: &str, a: &[&str], comm: &str| label(Some(Path::new(exe)), &args(a), comm, None);
        assert_eq!(
            l("/usr/bin/node", &["next-server (v15)"], "x"),
            "next-server"
        );
        assert_eq!(
            l(
                "/usr/bin/node",
                &["node", "--import", "tsx", "/a/run.ts"],
                "node"
            ),
            "node run.ts"
        );
        assert_eq!(
            l(
                "/usr/bin/python3.12",
                &["python3", "-m", "http.server"],
                "python3"
            ),
            "python3.12 http.server"
        );
        assert_eq!(l("/x/versions/2.1.0", &["claude"], "claude"), "claude");
        assert_eq!(
            l(
                "/opt/google/chrome/chrome",
                &["/opt/google/chrome/chrome --type=gpu"],
                "chrome"
            ),
            "chrome"
        );
        assert_eq!(
            label(None, &args(&["/usr/sbin/cupsd", "-l"]), "cupsd", None),
            "cupsd"
        );
    }

    #[test]
    fn never_shows_inline_code() {
        assert_eq!(
            label(
                Some(Path::new("/usr/bin/python3")),
                &args(&["python3", "-c", "secret"]),
                "python3",
                None
            ),
            "python3"
        );
    }
}
