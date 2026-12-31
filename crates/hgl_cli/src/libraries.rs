//! `hgl libraries`: the libraries of the build as the lock holds them
//! (LIB-12). It stands beside the compiler pipeline: it reads the manifests,
//! the lock and the cache's directories, and fetches and writes nothing.
//! `docs/architecture/cli.md` describes both forms.

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::Args;
use hgl_fetch::{Cache, Locked, LockedLibrary, Missing, Namer, locked};
use hgl_manifest::{MANIFEST_FILE, Manifest, Source, find_manifest};
use serde_json::{Value, json};

use crate::project::failure;

/// Arguments of `hgl libraries`.
#[derive(Args)]
pub struct LibrariesArgs {
    /// Write versioned JSON to standard output.
    #[arg(long)]
    json: bool,
}

/// Lists the libraries of the project found from the current directory.
pub fn run(arguments: &LibrariesArgs) -> ExitCode {
    let (project, locked) = match read() {
        Ok(read) => read,
        Err(message) => return failure(message),
    };
    for warning in &locked.warnings {
        eprintln!("hgl: {warning}");
    }
    for held in &locked.libraries {
        if held.manifest.is_none() {
            eprintln!(
                "hgl: library `{}` is missing from the cache, so what it names is not shown. \
                 Run `hgl fetch`",
                held.library.name
            );
        }
    }
    let mut stdout = hgl_driver::stdout::lock();
    hgl_driver::stdout::record(if arguments.json {
        write_json(&mut stdout, &project, &locked)
    } else {
        write_text(&mut stdout, &project, &locked)
    });
    ExitCode::SUCCESS
}

/// The project's manifest and its libraries, those for its tests among them.
fn read() -> Result<(Manifest, Locked), String> {
    let file = find_manifest(Path::new("."))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("no {MANIFEST_FILE} was found here or in any parent directory"))?;
    let parsed = Manifest::read_project(&file).map_err(|error| error.to_string())?;
    let project = parsed.manifest;
    // With `Missing::Allow` nothing is fetched, so nothing is reported.
    let mut locked = locked(
        &project,
        true,
        Missing::Allow,
        Cache::from_environment,
        &mut |_| {},
    )?;
    let mut warnings: Vec<String> = parsed.warnings.iter().map(ToString::to_string).collect();
    warnings.append(&mut locked.warnings);
    locked.warnings = warnings;
    Ok((project, locked))
}

/// Whether the library's tree is where it is read from: `path` for one read
/// where it lies.
fn state(held: &LockedLibrary) -> &'static str {
    match (&held.library.source, &held.manifest) {
        (Source::Path { .. }, _) => "path",
        (_, Some(_)) => "cached",
        (_, None) => "missing",
    }
}

/// The commit of a fetched library.
fn commit(source: &Source) -> Option<&str> {
    match source {
        Source::Release { commit, .. } | Source::Rev { commit, .. } => Some(commit),
        Source::Path { .. } => None,
    }
}

/// `{"version": 1, "libraries": [...]}`, an entry for each library in the
/// lock's order.
fn write_json(writer: &mut impl Write, project: &Manifest, locked: &Locked) -> io::Result<()> {
    let libraries: Vec<Value> = locked
        .libraries
        .iter()
        .map(|held| {
            let name = &held.library.name;
            let named_by: Vec<Value> = locked
                .named_by(project, name)
                .iter()
                .map(|namer| json!({ "library": namer.library, "table": namer.table }))
                .collect();
            let source = match &held.library.source {
                Source::Release { release, git, .. } => {
                    json!({ "kind": "release", "release": release.to_string(), "git": git })
                }
                Source::Rev { rev, git, .. } => json!({ "kind": "rev", "rev": rev, "git": git }),
                Source::Path { path, .. } => json!({ "kind": "path", "path": path }),
            };
            json!({
                "name": name,
                "namedBy": named_by,
                "source": source,
                "commit": commit(&held.library.source),
                "directory": held.directory.display().to_string(),
                "state": state(held),
                "test": held.library.test,
            })
        })
        .collect();
    let mut report = json!({ "version": 1 });
    report["libraries"] = Value::Array(libraries);
    serde_json::to_writer(&mut *writer, &report)?;
    writeln!(writer)
}

/// A line for each library, and under it a line for each other fact.
fn write_text(writer: &mut impl Write, project: &Manifest, locked: &Locked) -> io::Result<()> {
    if locked.libraries.is_empty() {
        return writeln!(writer, "no libraries");
    }
    for held in &locked.libraries {
        let name = &held.library.name;
        let test = if held.library.test {
            "  (tests only)"
        } else {
            ""
        };
        match &held.library.source {
            Source::Release { release, git, .. } => {
                writeln!(writer, "{name} {release}  {git}{test}")?;
            }
            Source::Rev { rev, git, .. } => {
                writeln!(writer, "{name} rev {rev}  {git}{test}")?;
            }
            Source::Path { path, .. } => {
                writeln!(writer, "{name} path {}{test}", path.display())?;
            }
        }
        let named_by: Vec<String> = locked
            .named_by(project, name)
            .iter()
            .map(namer_text)
            .collect();
        writeln!(writer, "  named by   {}", named_by.join(", "))?;
        if let Some(commit) = commit(&held.library.source) {
            writeln!(writer, "  commit     {commit}")?;
        }
        writeln!(writer, "  directory  {}", held.directory.display())?;
        writeln!(writer, "  state      {}", state(held))?;
    }
    Ok(())
}

/// The project by its manifest and table, a library by its name.
fn namer_text(namer: &Namer) -> String {
    match namer.library {
        Some(library) => library.to_owned(),
        None => format!("{MANIFEST_FILE} [{}]", namer.table),
    }
}
