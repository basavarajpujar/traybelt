//! Network ports that programs are waiting on, and who could reach them.

use crate::{platform, process, servers};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, SocketAddr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Protocol {
    Tcp,
    Udp,
}

/// One open socket, as the operating system reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Socket {
    pub protocol: Protocol,
    pub address: SocketAddr,
    /// Empty when the system hides the owner. Several when processes share it.
    pub pids: Vec<u32>,
}

#[derive(Debug, Serialize)]
pub struct Port {
    pub port: u16,
    pub protocol: Protocol,
    /// None when the system hides which program it is.
    pub app: Option<String>,
    pub pids: Vec<u32>,
    pub addresses: Vec<String>,
    /// False when only this computer can connect. A firewall may still block the rest.
    pub reachable: bool,
    /// What this port number is normally for; only given when the app is hidden.
    pub usual: Option<&'static str>,
    /// Command that asks the program to stop. Never run by Traybelt.
    pub command: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PortsReport {
    pub ports: Vec<Port>,
    /// False when ports of other users' programs are missing from the list altogether.
    pub lists_hidden: bool,
}

pub fn report() -> Result<PortsReport, String> {
    let sockets = platform::sockets()?;
    let pids: BTreeSet<u32> = sockets.iter().flat_map(|s| s.pids.clone()).collect();
    let names = process::names(&pids);
    let stop = servers::stop_commands(&sockets);
    let mut ports = group(sockets, |pid| names.get(&pid).cloned());
    for port in &mut ports {
        // For a server, stop what started it too, or it may come straight back.
        if let Some(command) = port.pids.iter().find_map(|pid| stop.get(pid)) {
            port.command = Some(command.clone());
        }
    }
    Ok(PortsReport {
        ports,
        lists_hidden: platform::LISTS_HIDDEN_PORTS,
    })
}

/// One row per app and port: programs often open the same port once for IPv4 and once for IPv6.
fn group(sockets: Vec<Socket>, name: impl Fn(u32) -> Option<String>) -> Vec<Port> {
    type Key = (u16, Protocol, Option<String>);
    let mut rows: BTreeMap<Key, (BTreeSet<u32>, BTreeSet<IpAddr>)> = BTreeMap::new();
    for s in sockets {
        let app = s.pids.iter().find_map(|p| name(*p));
        let row = rows.entry((s.address.port(), s.protocol, app)).or_default();
        row.0.extend(s.pids);
        row.1.insert(s.address.ip().to_canonical());
    }
    rows.into_iter()
        .map(|((port, protocol, app), (pids, addresses))| Port {
            port,
            protocol,
            usual: if app.is_none() { usual(port) } else { None },
            command: (app.is_some() && !pids.is_empty()).then(|| platform::stop_command(&pids)),
            app,
            reachable: addresses.iter().any(|a| !a.is_loopback()),
            addresses: addresses.iter().map(IpAddr::to_string).collect(),
            pids: pids.into_iter().collect(),
        })
        .collect()
}

fn usual(port: u16) -> Option<&'static str> {
    Some(match port {
        22 => "SSH",
        25 => "email",
        53 => "DNS",
        67 | 68 | 546 | 547 => "DHCP",
        80 | 443 => "a web server",
        123 => "time sync",
        137..=139 | 445 => "file sharing",
        631 => "printing",
        3306 => "MySQL",
        3389 => "remote desktop",
        5353 => "device discovery",
        5432 => "PostgreSQL",
        6379 => "Redis",
        11434 => "Ollama",
        27017 => "MongoDB",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn socket(address: &str, pids: &[u32]) -> Socket {
        Socket {
            protocol: Protocol::Tcp,
            address: address.parse().unwrap(),
            pids: pids.to_vec(),
        }
    }

    #[test]
    fn groups_by_app_and_port() {
        let sockets = vec![
            socket("127.0.0.1:3000", &[1]),
            socket("[::1]:3000", &[1]),
            socket("0.0.0.0:8080", &[2]),
            socket("[::ffff:127.0.0.1]:9000", &[1]),
            socket("0.0.0.0:22", &[]),
        ];
        let rows = group(sockets, |pid| Some(format!("app{pid}")));
        let short: Vec<_> = rows
            .iter()
            .map(|r| (r.port, r.app.as_deref(), r.reachable, r.addresses.len()))
            .collect();
        assert_eq!(
            short,
            [
                (22, None, true, 1),
                (3000, Some("app1"), false, 2),
                (8080, Some("app2"), true, 1),
                (9000, Some("app1"), false, 1),
            ]
        );
        assert_eq!(rows[0].usual, Some("SSH"));
        assert!(
            rows[0].command.is_none(),
            "can't stop a program we can't see"
        );
        assert!(rows[1].command.as_deref().unwrap().ends_with(" 1"));
    }

    #[test]
    fn finds_a_real_port() {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let report = report().unwrap();
        for (port, protocol) in [
            (tcp.local_addr().unwrap().port(), Protocol::Tcp),
            (udp.local_addr().unwrap().port(), Protocol::Udp),
        ] {
            let found = report
                .ports
                .iter()
                .find(|p| p.port == port && p.protocol == protocol)
                .expect("the port we just opened");
            assert_eq!(found.pids, [std::process::id()]);
            assert!(!found.reachable);
        }
    }
}
