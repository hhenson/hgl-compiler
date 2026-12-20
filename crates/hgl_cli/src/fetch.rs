//! `hgl fetch`: reads its options, calls [`hgl_fetch::fetch`] and prints
//! what it reports (LIB-10, LIB-11, LIB-13).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use hgl_fetch::{Cache, Event, Options};

/// Arguments of `hgl fetch`.
#[derive(Args)]
pub struct FetchArgs {
    /// Fetch nothing: refuse where a tree is not in the cache or a
    /// release's commit would be looked up.
    #[arg(long)]
    offline: bool,

    /// Fetch std from this address in place of its own, where its entry
    /// gives none; the lock still holds std's own address. For tests.
    #[arg(long, hide = true, value_name = "ADDRESS")]
    std_address: Option<String>,
}

/// Runs `hgl fetch` from the current directory.
pub fn run(arguments: &FetchArgs) -> ExitCode {
    let cache = match Cache::from_environment() {
        Ok(cache) => cache,
        Err(message) => {
            eprintln!("hgl: {message}");
            return ExitCode::from(2);
        }
    };
    let options = Options {
        start: PathBuf::from("."),
        offline: arguments.offline,
        cache,
        std_address: arguments.std_address.clone(),
    };
    let mut report = |event: Event| match event {
        Event::Library(line) => println!("{line}"),
        Event::Warning(message) | Event::Waiting(message) => eprintln!("hgl: {message}"),
    };
    match hgl_fetch::fetch(&options, &mut report) {
        Ok(outcome) => {
            if outcome.wrote {
                // The lock is beside the manifest, as the example in
                // LIB-10 shows it: its name says which file.
                let name = outcome.lock.file_name().unwrap_or_default();
                println!("wrote {}", name.to_string_lossy());
            }
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("hgl: {}", failure.message());
            ExitCode::from(failure.status())
        }
    }
}
