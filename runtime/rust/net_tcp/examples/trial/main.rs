//! Manual TCP trial (#3547). Run with cargo run --release -p hgl_net_tcp
//! --example trial -- loop 100. One thread per process, on trusted links only.

#[cfg(unix)]
mod carrier;
#[cfg(unix)]
mod options;
#[cfg(unix)]
mod orders;
#[cfg(unix)]
mod probe;
#[cfg(unix)]
mod run;
#[cfg(unix)]
mod traffic;

#[cfg(unix)]
fn main() -> std::io::Result<()> {
    run::main()
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This trial requires Linux or macOS.");
}
