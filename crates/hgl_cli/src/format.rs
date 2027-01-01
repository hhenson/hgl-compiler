//! Connects `hgl format` to the formatter.
//!
//! The formatter gives a file's new text (`hgl_format`). This module finds
//! the files and the width their `hgl.toml` sets, and replaces the files that
//! change.

use std::collections::HashMap;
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
use hgl_manifest::{Manifest, Parsed, WIDTHS, find_manifest};
use hgl_parser::Limits;
use hgl_source::SourceMap;
use tempfile::NamedTempFile;

use crate::project::{failure, in_cache, own_roots};

/// Arguments of `hgl format`.
#[derive(Args)]
pub(crate) struct FormatArgs {
    /// The files to format, and the directories to search for `.hgl` files.
    /// With none, the `source` and `tests` of the hgl.toml here or above.
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,

    /// Write nothing. Name each file that would change, and exit with
    /// status 1 where there is one.
    #[arg(long)]
    check: bool,

    /// Read one source file from standard input, and write the result to
    /// standard output.
    #[arg(long, conflicts_with = "paths")]
    stdin: bool,

    /// The path of the text of `--stdin`, for diagnostics and to find its
    /// hgl.toml.
    #[arg(
        long,
        value_name = "NAME",
        requires = "stdin",
        default_value = "<stdin>"
    )]
    name: String,

    /// The columns a line may take, from 40 to 400. Lines are broken and
    /// joined to fit. Without it, the `width` under `[format]` in the nearest
    /// hgl.toml at or above each file, or 120.
    #[arg(
        long,
        value_name = "COLUMNS",
        value_parser = clap::value_parser!(u16).range(WIDTHS)
    )]
    width: Option<u16>,
}

/// The width of each file.
struct Widths {
    /// `--width`, which replaces what any manifest sets.
    given: Option<u16>,
    /// What each manifest read so far sets, by its path. `None` for one that
    /// is refused.
    read: HashMap<PathBuf, Option<Options>>,
}

impl Widths {
    /// The options for the file at `path`. `None` where its manifest cannot be
    /// read, for which the reason has been printed.
    fn of(&mut self, path: &Path) -> Option<Options> {
        if let Some(width) = self.given {
            return Some(options(Some(width)));
        }
        let directory = match path.parent() {
            Some(directory) if !directory.as_os_str().is_empty() => directory,
            _ => Path::new("."),
        };
        // An editor may name a file in a directory that is not there yet.
        if !directory.is_dir() {
            return Some(Options::default());
        }
        let file = match find_manifest(directory) {
            Ok(Some(file)) => file,
            Ok(None) => return Some(Options::default()),
            Err(error) => {
                eprintln!("hgl: {error}");
                return None;
            }
        };
        if let Some(known) = self.read.get(&file) {
            return *known;
        }
        match Manifest::read(&file) {
            Ok(parsed) => Some(self.add(&parsed)),
            Err(error) => {
                eprintln!("hgl: {error}");
                self.read.insert(file, None);
                None
            }
        }
    }

    /// Keeps what a manifest sets, and prints its warnings (LIB-6).
    fn add(&mut self, parsed: &Parsed) -> Options {
        for warning in &parsed.warnings {
            eprintln!("hgl: {warning}");
        }
        let set = options(parsed.manifest.format.width);
        self.read.insert(parsed.manifest.file.clone(), Some(set));
        set
    }
}

/// The formatter's options with `width`, or with its default.
fn options(width: Option<u16>) -> Options {
    width.map_or_else(Options::default, |width| Options {
        width: usize::from(width),
    })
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
    let mut widths = Widths {
        given: arguments.width,
        read: HashMap::new(),
    };
    if arguments.stdin {
        return match widths.of(Path::new(&arguments.name)) {
            Some(options) => standard_input(arguments, options),
            None => ExitCode::from(EXIT_FAILED),
        };
    }
    let roots: Vec<SourcePath> = if arguments.paths.is_empty() {
        match project_roots(arguments.check, &mut widths) {
            Ok(roots) => roots,
            Err(status) => return status,
        }
    } else {
        let given = arguments.paths.iter().cloned();
        given.map(SourcePath::given).collect()
    };
    let sources = match discover_sources(&roots, |_, _, _| {}) {
        Ok(sources) => sources,
        Err(status) => return status,
    };
    let mut counts = Counts::default();
    for source in &sources {
        match widths.of(&source.path) {
            Some(options) => one_file(&source.path, arguments.check, options, &mut counts),
            None => counts.failed += 1,
        }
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

/// The roots of the project found from the current directory: its `source`
/// and its `tests`, and no library.
fn project_roots(check: bool, widths: &mut Widths) -> Result<Vec<SourcePath>, ExitCode> {
    let Some(file) = find_manifest(Path::new(".")).map_err(failure)? else {
        return Err(failure(
            "no hgl.toml was found here or in any parent directory: give a PATH to format",
        ));
    };
    let parsed = Manifest::read(&file).map_err(failure)?;
    let project = &parsed.manifest;
    if !check && in_cache(project) {
        return Err(failure(format!(
            "{}: a fetched library's tree is never changed (LIB-11)",
            project.directory().display()
        )));
    }
    widths.add(&parsed);
    own_roots(project).map_err(failure)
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
    // Found before it is read, so that `replace` sees a link that is moved
    // in between.
    let found = path.canonicalize();
    // Where a step fails, its reason has been printed.
    let Ok(before) = read_source(path) else {
        counts.failed += 1;
        return;
    };
    match formatted(&name, before.clone(), options) {
        Err(_) => counts.failed += 1,
        Ok(Outcome::Rejected) => counts.rejected += 1,
        Ok(Outcome::Unchanged) => counts.unchanged += 1,
        Ok(Outcome::Changed(_)) if check => {
            outln!("would change: {name}");
            counts.changed += 1;
        }
        Ok(Outcome::Changed(text)) => {
            match found.and_then(|found| replace(path, &found, &before, &text)) {
                Ok(()) => {
                    outln!("{name}");
                    counts.changed += 1;
                }
                Err(error) => {
                    eprintln!("hgl: cannot write {name}: {error}");
                    counts.failed += 1;
                }
            }
        }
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
///
/// `found` is the file that `path` led to and `before` what it held when it
/// was read. Where either is another by now, someone else has written it, and
/// it is left as it is. A save between that look and the replacement is not
/// seen: no system call compares and replaces a file at once.
fn replace(path: &Path, found: &Path, before: &[u8], text: &str) -> io::Result<()> {
    let directory = found.parent().unwrap_or(Path::new("."));
    let mut written = NamedTempFile::new_in(directory)?;
    written.write_all(text.as_bytes())?;
    let permissions = fs::metadata(found)?.permissions();
    // A file that may not be written is not replaced either.
    if permissions.readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    written.as_file().set_permissions(permissions)?;
    // The last step before the replacement, to leave little time for a save.
    if path.canonicalize()? != found || fs::read(found)? != before {
        return Err(io::Error::other("it changed while it was formatted"));
    }
    written.persist(found)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_saved_meanwhile_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("a.hgl");
        fs::write(&path, "saved").unwrap();
        let found = path.canonicalize().unwrap();
        assert!(replace(&path, &found, b"read", "new").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"saved");
        replace(&path, &found, b"saved", "new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        let left = fs::read_dir(directory.path()).unwrap().count();
        assert_eq!(left, 1, "no temporary file stays");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_moved_meanwhile_is_not_followed() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let at = |name: &str| directory.path().join(name);
        fs::write(at("one"), "same").unwrap();
        fs::write(at("two"), "same").unwrap();
        symlink(at("one"), at("link")).unwrap();
        let found = at("link").canonicalize().unwrap();
        fs::remove_file(at("link")).unwrap();
        symlink(at("two"), at("link")).unwrap();
        assert!(replace(&at("link"), &found, b"same", "new").is_err());
        assert_eq!(fs::read(at("one")).unwrap(), b"same");
        assert_eq!(fs::read(at("two")).unwrap(), b"same");
    }
}
