//! #3859. Manual two-process check. Run with cargo run --release
//! -p hgl_net_tcp --example pair. No test harness opens a socket.

#[cfg(unix)]
mod exchange;
#[cfg(unix)]
mod run;

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    run::main()
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This program requires Linux or macOS.");
}
