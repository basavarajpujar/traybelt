//! Everything that differs between Linux, macOS and Windows.

use crate::ports::{Protocol, Socket};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// True when we can see which files programs have open, not just where they run.
pub const SEES_OPEN_FILES: bool = cfg!(target_os = "linux");

/// True when ports are listed even if the program behind them is hidden from us.
pub const LISTS_HIDDEN_PORTS: bool = cfg!(target_os = "linux");

/// A command that asks programs to stop, for the person to copy. Never run by Traybelt.
pub fn stop_command(pids: &BTreeSet<u32>) -> String {
    let (start, each) = if cfg!(windows) {
        ("taskkill", " /PID ")
    } else {
        ("kill", " ")
    };
    pids.iter()
        .fold(start.to_string(), |text, pid| format!("{text}{each}{pid}"))
}

/// A systemd service.
#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    pub unit: String,
    /// Belongs to this person, not to the whole system.
    pub own: bool,
}

impl Service {
    /// Killing a service's processes isn't enough: systemd may start them again.
    pub fn stop_command(&self) -> String {
        let unit = quote(&self.unit);
        if self.own {
            format!("systemctl --user stop {unit}")
        } else {
            format!("sudo systemctl stop {unit}")
        }
    }
}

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
    use std::collections::HashMap;
    use std::fs;
    use std::net::{IpAddr, SocketAddr};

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

    /// Processes by the sockets they hold.
    fn socket_owners() -> HashMap<u64, Vec<u32>> {
        let mut owners: HashMap<u64, Vec<u32>> = HashMap::new();
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let files = fs::read_dir(entry.path().join("fd"));
            for file in files.into_iter().flatten().flatten() {
                let Ok(target) = fs::read_link(file.path()) else {
                    continue;
                };
                let target = target.to_string_lossy();
                let inode = target
                    .strip_prefix("socket:[")
                    .and_then(|t| t.strip_suffix(']'));
                if let Some(inode) = inode.and_then(|i| i.parse().ok()) {
                    let pids = owners.entry(inode).or_default();
                    if !pids.contains(&pid) {
                        pids.push(pid);
                    }
                }
            }
        }
        owners
    }

    /// "0100007F:0BB8": 32-bit words in the computer's own byte order, then the port.
    fn address(text: &str) -> Option<SocketAddr> {
        let (ip, port) = text.split_once(':')?;
        let mut bytes = Vec::new();
        for i in (0..ip.len()).step_by(8) {
            let word = u32::from_str_radix(ip.get(i..i + 8)?, 16).ok()?;
            bytes.extend(word.to_ne_bytes());
        }
        let ip: IpAddr = match bytes.len() {
            4 => <[u8; 4]>::try_from(bytes).ok()?.into(),
            16 => <[u8; 16]>::try_from(bytes).ok()?.into(),
            _ => return None,
        };
        Some(SocketAddr::new(ip, u16::from_str_radix(port, 16).ok()?))
    }

    /// Sockets waiting for connections in one of the kernel's tables, with their inode.
    fn waiting(table: &str, protocol: Protocol) -> Vec<(SocketAddr, u64)> {
        // TCP "listening", or UDP not tied to one remote address.
        let state = match protocol {
            Protocol::Tcp => "0A",
            Protocol::Udp => "07",
        };
        let parse = |line: &str| {
            let columns: Vec<&str> = line.split_whitespace().collect();
            (columns.get(3) == Some(&state)).then_some(())?;
            Some((address(columns[1])?, columns.get(9)?.parse().ok()?))
        };
        table.lines().skip(1).filter_map(parse).collect()
    }

    pub fn sockets() -> Result<Vec<Socket>, String> {
        let owners = socket_owners();
        let mut out = Vec::new();
        for (name, protocol, needed) in [
            ("tcp", Protocol::Tcp, true),
            ("udp", Protocol::Udp, true),
            // Missing when IPv6 is turned off.
            ("tcp6", Protocol::Tcp, false),
            ("udp6", Protocol::Udp, false),
        ] {
            let table = match fs::read_to_string(format!("/proc/net/{name}")) {
                Ok(table) => table,
                Err(error) if needed => return Err(error.to_string()),
                Err(_) => continue,
            };
            for (address, inode) in waiting(&table, protocol) {
                out.push(Socket {
                    protocol,
                    address,
                    pids: owners.get(&inode).cloned().unwrap_or_default(),
                });
            }
        }
        Ok(out)
    }

    fn cgroup(pid: u32) -> Option<String> {
        let text = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
        let line = text.lines().find_map(|l| l.strip_prefix("0::"))?;
        Some(line.to_string())
    }

    pub fn in_container(pid: u32) -> bool {
        // Read in full: older systems list several groups.
        let text = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
        ["docker-", "/docker/", "libpod", "containerd", "kubepods"]
            .iter()
            .any(|mark| text.contains(mark))
            // The engine itself runs in "docker.service" or "containerd.service".
            && !text.contains("/containerd.service")
    }

    /// The service running exactly these processes. One that also runs anything else,
    /// such as a terminal, isn't returned: stopping it would stop that too.
    pub fn service(pid: u32, members: &BTreeSet<u32>) -> Option<Service> {
        let group = cgroup(pid)?;
        let unit = group.rsplit('/').next()?;
        if !unit.ends_with(".service") {
            return None;
        }
        let inside = fs::read_to_string(format!("/sys/fs/cgroup{group}/cgroup.procs")).ok()?;
        let mut pids = inside.lines().filter_map(|l| l.parse::<u32>().ok());
        pids.all(|p| members.contains(&p)).then(|| Service {
            unit: unit.to_string(),
            own: group.contains("/user@"),
        })
    }

    #[cfg(all(test, target_endian = "little"))]
    mod tests {
        use super::*;

        #[test]
        fn reads_kernel_tables() {
            let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1001        0 777 1
   1: 0100007F:0BB8 0100007F:9999 01 00000000:00000000 00:00000000 00000000  1001        0 778 1
   2: 00000000000000000000000001000000:1F90 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000 0 0 779 1";
            let found = waiting(table, Protocol::Tcp);
            assert_eq!(
                found,
                [
                    ("127.0.0.1:3000".parse().unwrap(), 777),
                    ("[::1]:8080".parse().unwrap(), 779)
                ]
            );
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    // Containers run inside a virtual machine here, and there is no systemd.
    pub fn in_container(_pid: u32) -> bool {
        false
    }

    pub fn service(_pid: u32, _members: &BTreeSet<u32>) -> Option<Service> {
        None
    }

    pub fn sockets() -> Result<Vec<Socket>, String> {
        let found = listeners::get_all().map_err(|e| e.to_string())?;
        Ok(found
            .into_iter()
            .filter(|l| {
                l.protocol == listeners::Protocol::UDP || l.state == listeners::SocketState::Listen
            })
            .map(|l| Socket {
                protocol: match l.protocol {
                    listeners::Protocol::TCP => Protocol::Tcp,
                    listeners::Protocol::UDP => Protocol::Udp,
                },
                address: l.socket,
                pids: vec![l.process.pid],
            })
            .collect())
    }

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
