//! Connects `hgl format` to the formatter.
//!
//! The formatter gives a file's new text (`hgl_format`). This module finds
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
use hgl_format::{Options, Outcome};
use hgl_parser::Limits;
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

    /// The columns a line may take, from 40 to 400. It has no effect yet:
    /// lines are kept as written.
    #[arg(
        long,
        value_name = "COLUMNS",
        default_value_t = 120,
        value_parser = clap::value_parser!(u16).range(40..=400)
    )]
    width: u16,
}

/// What became of the files, for the last line and the exit status.
#[derive(Default)]
struct Counts {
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
    let options = Options {
        width: usize::from(arguments.width),
    };
    if arguments.stdin {
        return standard_input(arguments, options);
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
    let mut counts = Counts::default();
    for source in &sources {
        one_file(&source.path, arguments.check, options, &mut counts);
    }
    if arguments.check {
        print_counts(&counts);
    }
    if counts.failed > 0 {
        ExitCode::from(EXIT_FAILED)
    } else if counts.rejected > 0 || arguments.check && counts.changed > 0 {
        ExitCode::from(EXIT_REJECTED)
    } else {
        ExitCode::SUCCESS
    }
}

/// The last line of `--check`: `1 file would change, 24 have the layout`.
fn print_counts(counts: &Counts) {
    let have = |number| if number == 1 { "has" } else { "have" };
    let mut line = format!(
        "{} would change, {} {} the layout",
        count(counts.changed, "file"),
        counts.unchanged,
        have(counts.unchanged)
    );
    if counts.rejected > 0 {
        let number = counts.rejected;
        line += &format!(", {number} {} a syntax error", have(number));
    }
    if counts.failed > 0 {
        line += &format!(", {} failed", counts.failed);
    }
    outln!("{line}");
}

/// Formats the file at `path` in place and prints its name if it changes,
/// or with `check` says that it would.
fn one_file(path: &Path, check: bool, options: Options, counts: &mut Counts) {
    let name = path.display().to_string();
    // Where a step fails, its reason has been printed.
    let outcome = read_source(path).and_then(|text| formatted(&name, text, options));
    match outcome {
        Err(_) => counts.failed += 1,
        Ok(Outcome::Rejected) => counts.rejected += 1,
        Ok(Outcome::Unchanged) => counts.unchanged += 1,
        Ok(Outcome::Changed(_)) if check => {
            outln!("would change: {name}");
            counts.changed += 1;
        }
        Ok(Outcome::Changed(text)) => match replace(path, &text) {
            Ok(()) => {
                outln!("{name}");
                counts.changed += 1;
            }
            Err(error) => {
                eprintln!("hgl: cannot write {name}: {error}");
                counts.failed += 1;
            }
        },
    }
}

/// Formats `text` and prints what the parser reports of it. On a fault of
/// the formatter that has been printed, and the status to end with is
/// returned.
fn formatted(name: &str, text: Vec<u8>, options: Options) -> Result<Outcome, ExitCode> {
    let mut sources = SourceMap::new();
    let file = sources.add_bytes(name, text).map_err(|error| {
        eprintln!("hgl: {error}");
        ExitCode::from(EXIT_FAILED)
    })?;
    let mut diagnostics = Diagnostics::new();
    let limits = Limits::DEFAULT;
    let outcome = hgl_format::format(&sources, file, options, limits, &mut diagnostics);
    match outcome {
        Ok(Outcome::Rejected) => {
            // The status is this command's to choose, from all the files.
            let _ = report(&sources, diagnostics);
            Ok(Outcome::Rejected)
        }
        Ok(outcome) => Ok(outcome),
        Err(fault) => {
            eprintln!("hgl: {name} is left as it is, for a fault of the formatter: {fault}");
            Err(ExitCode::from(EXIT_FAILED))
        }
    }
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
fn standard_input(arguments: &FormatArgs, options: Options) -> ExitCode {
    let mut before = Vec::new();
    if let Err(error) = io::stdin().lock().read_to_end(&mut before) {
        eprintln!("hgl: cannot read standard input: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    match formatted(&arguments.name, before.clone(), options) {
        Err(status) => status,
        Ok(Outcome::Rejected) => ExitCode::from(EXIT_REJECTED),
        Ok(Outcome::Changed(_)) if arguments.check => ExitCode::from(EXIT_REJECTED),
        Ok(Outcome::Changed(text)) => {
            out!("{text}");
            ExitCode::SUCCESS
        }
        Ok(Outcome::Unchanged) => {
            if !arguments.check {
                // The bytes as they came. They are UTF-8, or the lexer had
                // rejected them (LEX-16).
                out!("{}", String::from_utf8_lossy(&before));
            }
            ExitCode::SUCCESS
        }
    }
}
