//! Read-only system measurements behind Traybelt.
//!
//! Nothing in this crate deletes, stops or changes anything. Cleanup commands are
//! returned as text for the person to run. Operating-system differences live in `platform`.

pub mod ai;
pub mod battery;
mod command;
pub mod containers;
pub mod cpu;
pub mod disk;
pub mod git;
pub mod gpu;
pub mod memory;
pub mod platform;
pub mod ports;
pub mod process;
pub mod sensors;
pub mod servers;

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;

/// Short size such as "3.5 GB".
pub fn human(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.0} MB", bytes as f64 / MIB as f64)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}
