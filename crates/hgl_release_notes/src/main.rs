//! Run the fast release-note policy check from the repository root.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(base) = std::env::args().nth(1) else {
        eprintln!("A comparison base is required to check release notes.");
        return ExitCode::FAILURE;
    };
    match hgl_release_notes::check(Path::new("."), &base) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
