//! `cargo run --example report -- mem|disk` prints the same JSON the app shows.
fn main() {
    let json = match std::env::args().nth(1).as_deref() {
        Some("disk") => serde_json::to_string_pretty(&traybelt_core::disk::report()),
        _ => serde_json::to_string_pretty(&traybelt_core::memory::report()),
    };
    println!("{}", json.unwrap());
}
