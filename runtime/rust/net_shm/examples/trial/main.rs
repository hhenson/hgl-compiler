//! #3548. Opt-in process checks and measurements, outside the unit tier.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod local;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    local::run()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("The carrier trial runs on Linux and macOS");
}
