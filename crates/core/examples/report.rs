//! `cargo run --example report -- mem|cpu|disk|ports|servers|containers|git` prints the same JSON the app shows.
fn main() {
    let json = match std::env::args().nth(1).as_deref() {
        Some("cpu") => serde_json::to_string_pretty(&traybelt_core::cpu::report()),
        Some("disk") => serde_json::to_string_pretty(&traybelt_core::disk::report()),
        Some("git") => serde_json::to_string_pretty(&traybelt_core::git::report()),
        Some("servers") => serde_json::to_string_pretty(&traybelt_core::servers::report()),
        Some("containers") => serde_json::to_string_pretty(&traybelt_core::containers::report()),
        Some("ports") => serde_json::to_string_pretty(&traybelt_core::ports::report()),
        _ => serde_json::to_string_pretty(&traybelt_core::memory::report()),
    };
    println!("{}", json.unwrap());
}
