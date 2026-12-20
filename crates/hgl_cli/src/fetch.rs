//! Library commands beside the compiler pipeline (LIB-10 to LIB-14).
//! Read the options, ask hgl_fetch to do the work and print its progress.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use hgl_fetch::{Cache, Change, Event, Options};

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

/// Arguments of `hgl add NAME` or `hgl add --git ADDRESS`.
#[derive(Args)]
pub struct AddArgs {
    /// The built-in library name, std.
    #[arg(required_unless_present = "git", conflicts_with = "git")]
    name: Option<String>,
    /// The repository whose library to add.
    #[arg(long, value_name = "ADDRESS")]
    git: Option<String>,
    #[arg(long, hide = true, value_name = "ADDRESS")]
    std_address: Option<String>,
}

/// Arguments of `hgl update [NAME]`.
#[derive(Args)]
pub struct UpdateArgs {
    /// Raise only this library's release.
    name: Option<String>,
    #[arg(long, hide = true, value_name = "ADDRESS")]
    std_address: Option<String>,
}

/// Fetch the project's declared requirements without choosing a release (LIB-13).
pub fn run(arguments: FetchArgs) -> ExitCode {
    execute(arguments.offline, arguments.std_address, None)
}

/// Add a dependency and fetch (LIB-12).
pub fn add(arguments: AddArgs) -> ExitCode {
    let change = match arguments.git {
        Some(address) => Change::AddGit(address),
        None => Change::Add(arguments.name.expect("clap requires NAME or --git")),
    };
    execute(false, arguments.std_address, Some(change))
}

/// Raise release requirements and fetch (LIB-12).
pub fn update(arguments: UpdateArgs) -> ExitCode {
    execute(
        false,
        arguments.std_address,
        Some(Change::Update(arguments.name)),
    )
}

fn execute(offline: bool, std_address: Option<String>, change: Option<Change>) -> ExitCode {
    let cache = match Cache::from_environment() {
        Ok(cache) => cache,
        Err(message) => {
            eprintln!("hgl: {message}");
            return ExitCode::from(2);
        }
    };
    let options = Options {
        start: PathBuf::from("."),
        offline,
        cache,
        std_address,
    };
    let mut report = |event: Event| match event {
        Event::Library(line) => println!("{line}"),
        Event::Warning(message) | Event::Waiting(message) => eprintln!("hgl: {message}"),
    };
    let result = match change {
        Some(change) => hgl_fetch::change(&options, change, &mut report),
        None => hgl_fetch::fetch(&options, &mut report),
    };
    match result {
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
