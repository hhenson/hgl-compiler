//! Connects `hgl format` to the formatter.
//!
//! The formatter gives a text or a refusal (`hgl_format`). This module finds
//! the files, and replaces the ones that change.

use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use hgl_diagnostics::Diagnostics;
use hgl_driver::report::{count, report};
use hgl_driver::source::{discover_sources, read_source};
use hgl_driver::tree::SourcePath;
use hgl_driver::{EXIT_FAILED, EXIT_REJECTED, out, outln};
use hgl_format::{Refusal, Settings};
use hgl_source::SourceMap;
use tempfile::NamedTempFile;

/// Arguments of `hgl format`.
#[derive(Args)]
pub(crate) struct FormatArgs {
    /// The files to format, and the directories to search for `.hgl` files.
    #[arg(value_name = "PATH", required_unless_present = "stdin")]
    paths: Vec<PathBuf>,

    /// Write nothing. Name each file that would change, and exit with
    /// status 1 where there is one.
    #[arg(long)]
    check: bool,

    /// Read one source file from standard input, and write the result to
    /// standard output.
    #[arg(long, conflicts_with = "paths")]
    stdin: bool,

    /// The name that diagnostics give the text of `--stdin`.
    #[arg(
        long,
        value_name = "NAME",
        requires = "stdin",
        default_value = "<stdin>"
    )]
    name: String,

    /// The columns a line may take. It has no effect yet: lines are kept
    /// as written.
    #[arg(
        long,
        value_name = "COLUMNS",
        default_value_t = 120,
        value_parser = clap::value_parser!(u16).range(1..)
    )]
    width: u16,
}

impl FormatArgs {
    fn settings(&self) -> Settings {
        Settings {
            width: usize::from(self.width),
        }
    }
}

/// What became of the files, for the last line and the exit status.
#[derive(Default)]
struct Outcome {
    changed: usize,
    unchanged: usize,
    /// Files with a syntax error.
    rejected: usize,
    /// Files that could not be read, formatted or written.
    failed: usize,
}

/// `hgl format`: a file with a syntax error is reported and left as it is,
/// and the others are formatted all the same.
pub(crate) fn run(arguments: &FormatArgs) -> ExitCode {
    if arguments.stdin {
        return standard_input(arguments);
    }
    let roots: Vec<SourcePath> = arguments
        .paths
        .iter()
        .cloned()
        .map(SourcePath::given)
        .collect();
    let sources = match discover_sources(&roots, |_, _, _| {}) {
        Ok(sources) => sources,
        Err(status) => return status,
    };
    let mut outcome = Outcome::default();
    for source in &sources {
        one_file(&source.path, arguments, &mut outcome);
    }
    let done = if arguments.check {
        "would change"
    } else {
        "formatted"
    };
    let mut summary = format!(
        "{} {done}, {} unchanged",
        count(outcome.changed, "file"),
        outcome.unchanged
    );
    for (number, what) in [
        (outcome.rejected, "with a syntax error"),
        (outcome.failed, "failed"),
    ] {
        if number > 0 {
            summary += &format!(", {number} {what}");
        }
    }
    outln!("{summary}");
    if outcome.failed > 0 {
        ExitCode::from(EXIT_FAILED)
    } else if outcome.rejected > 0 || arguments.check && outcome.changed > 0 {
        ExitCode::from(EXIT_REJECTED)
    } else {
        ExitCode::SUCCESS
    }
}

/// Formats the file at `path` in place, or with `--check` says whether it
/// would change.
fn one_file(path: &Path, arguments: &FormatArgs, outcome: &mut Outcome) {
    // The reason has been printed where it cannot be read.
    let Ok(before) = read_source(path) else {
        outcome.failed += 1;
        return;
    };
    let name = path.display().to_string();
    let after = match formatted(&name, before.clone(), arguments.settings()) {
        Ok(after) => after,
        Err(Refusal::Rejected) => {
            outcome.rejected += 1;
            return;
        }
        Err(_) => {
            outcome.failed += 1;
            return;
        }
    };
    if after.as_bytes() == before {
        outcome.unchanged += 1;
    } else if arguments.check {
        outln!("{name}");
        outcome.changed += 1;
    } else if let Err(error) = replace(path, &after) {
        eprintln!("hgl: cannot write {name}: {error}");
        outcome.failed += 1;
    } else {
        outcome.changed += 1;
    }
}

/// Formats `text`. On a refusal the reason has been printed.
fn formatted(name: &str, text: Vec<u8>, settings: Settings) -> Result<String, Refusal> {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let result = sources
        .add_bytes(name, text)
        .map_err(Refusal::TooLarge)
        .and_then(|file| hgl_format::format(&sources, file, settings, &mut diagnostics));
    match &result {
        Ok(_) => {}
        // The status is this command's to choose, from all the files.
        Err(Refusal::Rejected) => {
            let _ = report(&sources, diagnostics);
        }
        Err(refusal) => eprintln!("hgl: {name} is not formatted: {refusal}"),
    }
    result
}

/// Replaces the file at `path` in one step, so that it never holds a part of
/// `text`. A link stays a link, and the file keeps its permissions.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    let path = path.canonicalize()?;
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut written = NamedTempFile::new_in(directory)?;
    written.write_all(text.as_bytes())?;
    let permissions = fs::metadata(&path)?.permissions();
    // A file that may not be written is not replaced either.
    if permissions.readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    written.as_file().set_permissions(permissions)?;
    written.persist(&path)?;
    Ok(())
}

/// `hgl format --stdin`. With `--check` nothing is written.
fn standard_input(arguments: &FormatArgs) -> ExitCode {
    let mut before = Vec::new();
    if let Err(error) = io::stdin().lock().read_to_end(&mut before) {
        eprintln!("hgl: cannot read standard input: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    match formatted(&arguments.name, before.clone(), arguments.settings()) {
        Ok(after) if !arguments.check => {
            out!("{after}");
            ExitCode::SUCCESS
        }
        Ok(after) if after.as_bytes() == before => ExitCode::SUCCESS,
        Ok(_) | Err(Refusal::Rejected) => ExitCode::from(EXIT_REJECTED),
        Err(_) => ExitCode::from(EXIT_FAILED),
    }
}
