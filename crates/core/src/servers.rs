//! Development servers and databases that are running: what they cost and how to stop them.

use crate::ports::{Protocol, Socket};
use crate::{platform, process};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Programs listed even when their ports are hidden from us.
const SERVICES: [(&str, &str); 17] = [
    ("apache2", "Apache"),
    ("caddy", "Caddy"),
    ("clickhouse-server", "ClickHouse"),
    ("httpd", "Apache"),
    ("influxd", "InfluxDB"),
    ("mariadbd", "MariaDB"),
    ("memcached", "Memcached"),
    ("minio", "MinIO"),
    ("mongod", "MongoDB"),
    ("mysqld", "MySQL"),
    ("nats-server", "NATS"),
    ("nginx", "nginx"),
    ("ollama", "Ollama"),
    ("postgres", "PostgreSQL"),
    ("redis-server", "Redis"),
    ("valkey-server", "Valkey"),
    ("qdrant", "Qdrant"),
];
const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "fish", "cmd", "pwsh"];
/// Tools whose job is to start a server, so they belong to it.
const LAUNCHERS: [&str; 41] = [
    "air",
    "artisan",
    "astro",
    "bun",
    "cargo",
    "concurrently",
    "deno",
    "flask",
    "foreman",
    "go",
    "gunicorn",
    "hypercorn",
    "just",
    "make",
    "manage.py",
    "nest",
    "next",
    "ng",
    "nodemon",
    "npm",
    "npm-cli",
    "npx",
    "npx-cli",
    "nuxt",
    "nx",
    "pipenv",
    "pnpm",
    "poetry",
    "rails",
    "react-scripts",
    "remix",
    "ts-node",
    "tsx",
    "turbo",
    "uv",
    "uvicorn",
    "vite",
    "watchexec",
    "webpack",
    "wrangler",
    "yarn",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Dev,
    Service,
}

#[derive(Debug, Serialize)]
pub struct Server {
    pub kind: Kind,
    pub name: String,
    pub project: Option<String>,
    pub folder: Option<PathBuf>,
    /// Empty for a service whose ports are hidden from us.
    pub ports: Vec<u16>,
    pub seconds: u64,
    pub ram: u64,
    pub swap: u64,
    pub estimated: bool,
    pub processes: usize,
    /// The systemd service that runs it, if any.
    pub service: Option<String>,
    /// Command that stops it. Never run by Traybelt.
    pub command: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct Proc {
    parent: Option<u32>,
    args: Vec<String>,
    comm: String,
    exe: Option<PathBuf>,
    cwd: Option<PathBuf>,
    seconds: u64,
    memory: u64,
}

impl Proc {
    fn program(&self) -> String {
        process::program(self.exe.as_deref(), &self.args, &self.comm)
    }

    fn service(&self) -> Option<&'static str> {
        let program = self.program();
        SERVICES
            .iter()
            .find(|(id, _)| *id == program)
            .map(|(_, name)| *name)
    }

    fn is_dev(&self) -> bool {
        process::is_interpreter(&self.program())
            || self.exe.as_deref().is_some_and(|exe| {
                // `go run` builds in a temporary folder; others build inside the project.
                exe.components().any(|c| c.as_os_str() == "go-build")
                    || exe
                        .iter()
                        .any(|c| c.to_string_lossy().starts_with("go-build"))
                    || process::built_in_project(exe)
            })
    }

    /// Whether this process is only here to run `child`.
    fn launched(&self, child: &Proc) -> bool {
        let program = self.program();
        if SHELLS.contains(&program.as_str()) {
            // "sh -c …" or "sh start.sh", but never a shell someone is typing in.
            return self.args.get(1).is_some_and(|a| {
                !a.starts_with('-') || (!a.starts_with("--") && a.ends_with('c'))
            });
        }
        let known = |word: &str| {
            let word = process::base(word);
            let word = [".js", ".cjs", ".mjs", ".exe", ".cmd"]
                .iter()
                .find_map(|end| word.strip_suffix(end))
                .unwrap_or(word);
            LAUNCHERS.contains(&word)
        };
        if !process::is_interpreter(&program) {
            return known(&program)
                || (self.service().is_some() && self.service() == child.service());
        }
        // "npm run dev" is one piece of text when the program renamed itself.
        let title = self.args.first().and_then(|a| a.split(' ').next());
        // Servers that reload or use workers start themselves again.
        (self.args.len() > 1 && self.args == child.args)
            || title.is_some_and(known)
            || known(process::script(&self.args))
    }
}

#[derive(Debug, PartialEq)]
struct Group {
    kind: Kind,
    root: u32,
    /// The process that answers on the port.
    main: u32,
    members: BTreeSet<u32>,
}

/// Put each server together with what launched it and what it launched.
fn group(all: &HashMap<u32, Proc>, listening: &HashMap<u32, BTreeSet<u16>>) -> Vec<Group> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, p) in all {
        if let Some(parent) = p.parent {
            children.entry(parent).or_default().push(*pid);
        }
    }
    // A shell running several things is somebody's script, and stopping it would stop them all.
    let busy = |id: u32| {
        SHELLS.contains(&all[&id].program().as_str())
            && children.get(&id).is_some_and(|c| c.len() > 1)
    };
    let mut roots: BTreeMap<u32, (Kind, u32)> = BTreeMap::new();
    for (pid, p) in all {
        let kind = if p.service().is_some() {
            Kind::Service
        } else if listening.contains_key(pid) && p.is_dev() {
            Kind::Dev
        } else {
            continue;
        };
        let (mut root, mut at) = (*pid, p);
        let mut seen = HashSet::from([root]);
        while let Some((id, parent)) = at.parent.and_then(|id| Some((id, all.get(&id)?))) {
            let shares_port = match (listening.get(&root), listening.get(&id)) {
                (Some(a), Some(b)) => !a.is_disjoint(b),
                _ => false,
            };
            if !(shares_port || parent.launched(at)) || busy(id) || !seen.insert(id) {
                break;
            }
            (root, at) = (id, parent);
        }
        let main = roots.entry(root).or_insert((kind, *pid));
        // Prefer the process with the port, then the biggest.
        let rank = |id: &u32| (listening.contains_key(id), all[id].memory, *id);
        if rank(pid) > rank(&main.1) {
            *main = (kind, *pid);
        }
    }
    roots
        .iter()
        .map(|(root, (kind, main))| {
            let mut members = BTreeSet::new();
            let mut next = vec![*root];
            while let Some(pid) = next.pop() {
                if members.insert(pid) {
                    let below = children.get(&pid).into_iter().flatten();
                    next.extend(below.filter(|c| !roots.contains_key(c)));
                }
            }
            Group {
                kind: *kind,
                root: *root,
                main: *main,
                members,
            }
        })
        .collect()
}

fn snapshot() -> Result<HashMap<u32, Proc>, String> {
    let mut system = System::new().map_err(|e| e.to_string())?;
    let what = ProcessRefreshKind::nothing()
        .without_tasks()
        .with_memory()
        .with_cmd(UpdateKind::Always)
        .with_exe(UpdateKind::Always)
        .with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    Ok(system
        .processes()
        .iter()
        // Containers have their own list.
        .filter(|(pid, _)| !platform::in_container(pid.as_u32()))
        .map(|(pid, p)| {
            let proc = Proc {
                parent: p.parent().map(|id| id.as_u32()),
                args: process::arguments(p),
                comm: p.name().to_string_lossy().into_owned(),
                exe: p.exe().map(Path::to_path_buf),
                cwd: p.cwd().map(Path::to_path_buf),
                seconds: p.run_time(),
                memory: p.memory(),
            };
            (pid.as_u32(), proc)
        })
        .collect())
}

/// The command that stops each process listening on a port, for processes that are servers.
pub(crate) fn stop_commands(sockets: &[Socket]) -> HashMap<u32, String> {
    let Ok(all) = snapshot() else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for g in group(&all, &listening(sockets)) {
        let service = platform::service(g.root, &g.members);
        if let Some(command) = stop_command(&g, &all[&g.main], service.as_ref()) {
            out.extend(g.members.iter().map(|pid| (*pid, command.clone())));
        }
    }
    out
}

fn stop_command(g: &Group, main: &Proc, service: Option<&platform::Service>) -> Option<String> {
    match service {
        Some(s) => Some(s.stop_command()),
        // Without its program, it belongs to someone else and we can't stop it.
        None => main
            .exe
            .is_some()
            .then(|| platform::stop_command(&g.members)),
    }
}

fn listening(sockets: &[Socket]) -> HashMap<u32, BTreeSet<u16>> {
    let mut listening: HashMap<u32, BTreeSet<u16>> = HashMap::new();
    for socket in sockets.iter().filter(|s| s.protocol == Protocol::Tcp) {
        for pid in &socket.pids {
            listening
                .entry(*pid)
                .or_default()
                .insert(socket.address.port());
        }
    }
    listening
}

pub fn report() -> Result<Vec<Server>, String> {
    let all = snapshot()?;
    let listening = listening(&platform::sockets()?);
    let mut out: Vec<Server> = group(&all, &listening)
        .into_iter()
        .map(|g| describe(&g, &all, &listening))
        .collect();
    out.sort_by(|a, b| b.ram.cmp(&a.ram).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

fn describe(
    g: &Group,
    all: &HashMap<u32, Proc>,
    listening: &HashMap<u32, BTreeSet<u16>>,
) -> Server {
    let main = &all[&g.main];
    let (mut ram, mut swap, mut estimated) = (0, 0, false);
    for pid in &g.members {
        let (bytes, guess) = platform::process_ram(*pid, all[pid].memory);
        ram += bytes;
        estimated |= guess;
        swap += platform::process_swap(*pid);
    }
    let ports: BTreeSet<u16> = g
        .members
        .iter()
        .filter_map(|p| listening.get(p))
        .flatten()
        .copied()
        .collect();
    let service = platform::service(g.root, &g.members);
    let folder = main.cwd.clone().filter(|_| g.kind == Kind::Dev);
    Server {
        kind: g.kind,
        name: main.service().map_or_else(
            || process::label(main.exe.as_deref(), &main.args, &main.comm, None),
            str::to_string,
        ),
        project: folder.as_deref().and_then(process::project),
        folder,
        ports: ports.into_iter().collect(),
        seconds: all[&g.root].seconds,
        ram,
        swap,
        estimated,
        processes: g.members.len(),
        command: stop_command(g, main, service.as_ref()),
        service: service.map(|s| s.unit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(parent: u32, exe: &str, args: &[&str]) -> Proc {
        Proc {
            parent: Some(parent),
            args: args.iter().map(|a| a.to_string()).collect(),
            comm: process::base(exe).to_string(),
            exe: Some(exe.into()),
            ..Proc::default()
        }
    }

    fn check(all: Vec<(u32, Proc)>, ports: &[(u32, u16)]) -> Vec<(u32, u32, Vec<u32>)> {
        let mut listening: HashMap<u32, BTreeSet<u16>> = HashMap::new();
        for (pid, port) in ports {
            listening.entry(*pid).or_default().insert(*port);
        }
        group(&all.into_iter().collect(), &listening)
            .into_iter()
            .map(|g| (g.root, g.main, g.members.into_iter().collect()))
            .collect()
    }

    #[test]
    fn joins_a_server_with_its_launchers_but_not_the_terminal() {
        let found = check(
            vec![
                (10, proc(1, "/usr/bin/bash", &["bash"])),
                (11, proc(10, "/usr/bin/node", &["npm run dev"])),
                (12, proc(11, "/usr/bin/dash", &["sh", "-c", "next dev"])),
                (
                    13,
                    proc(12, "/usr/bin/node", &["node", "/a/.bin/next", "dev"]),
                ),
                (14, proc(13, "/usr/bin/node", &["next-server (v15)"])),
                (15, proc(14, "/a/esbuild", &["esbuild"])),
                (16, proc(10, "/usr/bin/vim", &["vim"])),
            ],
            &[(14, 3000)],
        );
        assert_eq!(found, [(11, 14, vec![11, 12, 13, 14, 15])]);
    }

    #[test]
    fn leaves_out_the_tool_someone_started_it_from() {
        let found = check(
            vec![
                (20, proc(1, "/usr/bin/node", &["node", "/bin/some-agent"])),
                (21, proc(20, "/usr/bin/bash", &["bash", "-lc", "vite"])),
                (22, proc(21, "/usr/bin/node", &["node", "/a/.bin/vite"])),
                (
                    30,
                    proc(1, "/usr/bin/bash", &["bash", "--init-file", "/x.sh"]),
                ),
                (
                    31,
                    proc(30, "/usr/bin/python3", &["python3", "-m", "http.server"]),
                ),
            ],
            &[(22, 5173), (31, 8000)],
        );
        assert_eq!(found, [(21, 22, vec![21, 22]), (31, 31, vec![31])]);
    }

    #[test]
    fn leaves_out_a_script_that_also_runs_other_things() {
        let found = check(
            vec![
                (80, proc(1, "/usr/bin/bash", &["bash", "work.sh"])),
                (81, proc(80, "/usr/bin/rsync", &["rsync", "a", "b"])),
                (82, proc(80, "/usr/bin/dash", &["sh", "-c", "node api.js"])),
                (83, proc(82, "/usr/bin/node", &["node", "api.js"])),
            ],
            &[(83, 4000)],
        );
        assert_eq!(found, [(82, 83, vec![82, 83])]);
    }

    #[test]
    fn joins_workers_and_keeps_separate_servers_apart() {
        let serve = ["python3", "app.py"];
        let found = check(
            vec![
                // Reloader and worker.
                (40, proc(1, "/usr/bin/python3", &serve)),
                (41, proc(40, "/usr/bin/python3", &serve)),
                // One server that started another.
                (50, proc(1, "/usr/bin/node", &["node", "gateway.js"])),
                (51, proc(50, "/usr/bin/node", &["node", "api.js"])),
                // A database with helpers, and a desktop app with a port.
                (60, proc(1, "/usr/bin/postgres", &["postgres"])),
                (61, proc(60, "/usr/bin/postgres", &["postgres: writer"])),
                (70, proc(1, "/opt/chat/chat", &["chat"])),
            ],
            &[(41, 5000), (50, 80), (51, 81), (60, 5432), (70, 9000)],
        );
        assert_eq!(
            found,
            [
                (40, 41, vec![40, 41]),
                (50, 50, vec![50]),
                (51, 51, vec![51]),
                (60, 60, vec![60, 61]),
            ]
        );
    }
}
