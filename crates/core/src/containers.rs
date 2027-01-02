//! Running containers, as Docker and Podman report them. Only asks; never changes anything.

use rayon::prelude::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Docker takes about two seconds to measure memory.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Debug, Serialize)]
pub struct Container {
    pub engine: &'static str,
    pub name: String,
    pub image: String,
    /// The Compose project it belongs to.
    pub project: Option<String>,
    pub ports: Vec<u16>,
    /// When it started, as an ISO 8601 date.
    pub started: String,
    pub ram: Option<u64>,
    /// Command that stops it. Never run by Traybelt.
    pub command: String,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub engine: &'static str,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct ContainersReport {
    /// Which of Docker and Podman are installed.
    pub engines: Vec<&'static str>,
    pub containers: Vec<Container>,
    pub problems: Vec<Problem>,
}

pub fn report() -> ContainersReport {
    let installed: Vec<(&'static str, PathBuf)> = ["docker", "podman"]
        .into_iter()
        .filter_map(|name| Some((name, find(name)?)))
        .collect();
    let answers: Vec<_> = installed
        .par_iter()
        .map(|(engine, program)| (*engine, running(engine, program)))
        .collect();
    let mut report = ContainersReport {
        engines: installed.iter().map(|(name, _)| *name).collect(),
        containers: vec![],
        problems: vec![],
    };
    let mut seen = BTreeSet::new();
    for (engine, answer) in answers {
        match answer {
            // "docker" can be another name for Podman, which would list everything twice.
            Ok(found) => report.containers.extend(
                found
                    .into_iter()
                    .filter(|(id, _)| seen.insert(id.clone()))
                    .map(|(_, c)| c),
            ),
            Err(reason) => report.problems.push(Problem { engine, reason }),
        }
    }
    report
        .containers
        .sort_by(|a, b| b.ram.cmp(&a.ram).then_with(|| a.name.cmp(&b.name)));
    report
}

/// Apps started from a desktop often get a shorter search path than a terminal does.
fn find(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = ["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"].map(PathBuf::from);
    std::env::split_paths(&path)
        .chain(usual)
        .map(|folder| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|file| file.is_file())
}

fn running(engine: &'static str, program: &PathBuf) -> Result<Vec<(String, Container)>, String> {
    if engine == "docker" {
        stays_here(program)?;
    }
    let ids = run(program, &["ps", "-q", "--no-trunc"])?;
    let ids: Vec<&str> = ids.split_whitespace().collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let inspect = [&["inspect", "--type", "container"][..], &ids].concat();
    let format = "{{.ID}} {{.MemUsage}}";
    // No "--no-trunc": older Podman doesn't know it here, and `read` accepts short ids.
    let stats = ["stats", "--no-stream", "--format", format];
    let (details, memory) = rayon::join(|| run(program, &inspect), || run(program, &stats));
    // One that stopped in between makes `inspect` fail; the next reading will be right.
    let details = details?;
    Ok(read(engine, &details, &memory.unwrap_or_default()))
}

/// Docker can be set up to control another computer. Asking it would go online.
fn stays_here(program: &PathBuf) -> Result<(), String> {
    let host = match std::env::var("DOCKER_HOST") {
        Ok(host) if !host.is_empty() => host,
        _ => run(
            program,
            &[
                "context",
                "inspect",
                "--format",
                "{{.Endpoints.docker.Host}}",
            ],
        )
        // Podman pretending to be Docker has no contexts.
        .unwrap_or_default(),
    };
    let host = host.trim();
    if host.is_empty() || host.starts_with("unix:") || host.starts_with("npipe:") {
        Ok(())
    } else {
        Err("it's set up to use another computer, which Traybelt doesn't contact".into())
    }
}

fn read(engine: &'static str, details: &str, memory: &str) -> Vec<(String, Container)> {
    let memory: HashMap<&str, u64> = memory
        .lines()
        .filter_map(|line| {
            let (id, used) = line.split_once(' ')?;
            Some((id, size(used.split('/').next()?)?))
        })
        .collect();
    let details: Vec<Value> = serde_json::from_str(details).unwrap_or_default();
    details
        .iter()
        .filter_map(|c| {
            let text = |path: &str| Some(c.pointer(path)?.as_str()?.to_string());
            let id = text("/Id")?;
            let name = text("/Name")?.trim_start_matches('/').to_string();
            let ports: BTreeSet<u16> = c
                .pointer("/NetworkSettings/Ports")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|ports| ports.values())
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|p| p["HostPort"].as_str()?.parse().ok())
                .collect();
            let container = Container {
                engine,
                image: text("/Config/Image").unwrap_or_default(),
                project: c["Config"]["Labels"]["com.docker.compose.project"]
                    .as_str()
                    .map(str::to_string),
                ports: ports.into_iter().collect(),
                started: text("/State/StartedAt").unwrap_or_default(),
                ram: memory
                    .iter()
                    .find(|(short, _)| id.starts_with(*short))
                    .map(|(_, bytes)| *bytes),
                command: format!("{engine} stop {name}"),
                name,
            };
            Some((id, container))
        })
        .collect()
}

/// "12.5MiB" from Docker, "13.1MB" from Podman.
fn size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic())?;
    let number: f64 = text[..split].trim().parse().ok()?;
    let unit = match text[split..].to_ascii_lowercase().as_str() {
        "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "kib" => 1024.0,
        "mib" => 1024f64.powi(2),
        "gib" => 1024f64.powi(3),
        _ => return None,
    };
    Some((number * unit) as u64)
}

/// Run a command that only reads, and give up if it hangs.
fn run(program: &PathBuf, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let collect = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = collect(out.map(|p| Box::new(p) as _));
    let err = collect(err.map(|p| Box::new(p) as _));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            return Err("it didn't answer".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if status.success() {
        return Ok(out.join().unwrap_or_default());
    }
    let err = err.join().unwrap_or_default();
    Err(reason(&err))
}

/// The usual failures in plain words, otherwise the engine's own first line.
fn reason(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("permission denied") {
        "your account isn't allowed to use it".into()
    } else if lower.contains("cannot connect") || lower.contains("failed to connect") {
        "it isn't running".into()
    } else {
        let line = error.lines().find(|l| !l.trim().is_empty());
        line.unwrap_or("it gave no reason").trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_engine_answers() {
        let details = r#"[{"Id":"abc123","Name":"/shop-db-1","State":{"StartedAt":"2027-01-01T10:00:00.5Z"},
            "Config":{"Image":"postgres:17","Env":["PASSWORD=x"],"Labels":{"com.docker.compose.project":"shop"}},
            "NetworkSettings":{"Ports":{"5432/tcp":[{"HostIp":"0.0.0.0","HostPort":"5433"},{"HostIp":"::","HostPort":"5433"}],"9/tcp":null}}},
            {"Id":"def456","Name":"plain","State":{},"Config":{"Image":"x","Labels":null},"NetworkSettings":{}}]"#;
        let found = read("docker", details, "abc 12.5MiB / 1GiB\ndef456 2MB / 1GB\n");
        let (_, db) = &found[0];
        assert_eq!(
            (db.name.as_str(), db.ports.as_slice()),
            ("shop-db-1", &[5433][..])
        );
        assert_eq!(db.project.as_deref(), Some("shop"));
        assert_eq!(db.ram, Some(13_107_200));
        assert_eq!(db.command, "docker stop shop-db-1");
        let (_, plain) = &found[1];
        assert_eq!((plain.name.as_str(), plain.ram), ("plain", Some(2_000_000)));
        assert!(plain.ports.is_empty() && plain.project.is_none());
        let sent = serde_json::to_string(&found[0].1).unwrap();
        assert!(!sent.contains("PASSWORD"), "settings can hold secrets");
    }

    #[test]
    fn explains_failures() {
        assert_eq!(
            reason("Cannot connect to the Docker daemon at x"),
            "it isn't running"
        );
        assert_eq!(reason("\nodd problem\nmore"), "odd problem");
    }

    /// Run on GitHub, where `check.yml` starts a container in each engine first.
    #[test]
    #[ignore = "needs Docker and Podman with a container called traybelt-test"]
    fn finds_real_containers() {
        let report = report();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        for (engine, port) in [("docker", 18080), ("podman", 18081)] {
            let found = report
                .containers
                .iter()
                .find(|c| c.engine == engine && c.name == "traybelt-test")
                .unwrap_or_else(|| panic!("no {engine} container in {report:?}"));
            assert_eq!(found.ports, [port]);
            assert!(found.ram.is_some_and(|b| b > 0), "{found:?}");
            assert!(found.started.starts_with("20"), "{found:?}");
        }
    }
}
