//! Selects program roots before source discovery (LIB-12). The CLI reads
//! local manifests and a lock, and never resolves releases or fetches here.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, CommandFactory};
use hgl_driver::EXIT_FAILED;
use hgl_fetch::Cache;
use hgl_manifest::{
    LOCK_FILE, Lock, MANIFEST_FILE, Manifest, Requirement, Source, Warning, check_in_step,
    compiler_release, find_manifest,
};

use crate::{Cli, Command};

/// The root options shared by commands that can read a project (LIB-12).
#[derive(Args)]
pub(super) struct ProjectArgs {
    /// Source roots. A directory is searched recursively for .hgl files.
    /// A file is taken as it is. With none, find hgl.toml here or above.
    #[arg(value_name = "ROOT")]
    pub(super) roots: Vec<PathBuf>,

    /// Use libraries that require a later compiler release (LIB-13).
    #[arg(long)]
    ignore_library_compiler: bool,
}

/// LIB-12: explicit roots bypass discovery even beside an invalid manifest.
pub(super) fn resolve(command: &mut Command) -> Result<(), ExitCode> {
    let (name, args) = match command {
        Command::Check(args) => ("check", &mut args.project),
        Command::Doc(args) => ("doc", &mut args.project),
        Command::Test(args) => ("test", &mut args.project),
        Command::Emit(args) => ("emit", &mut args.project),
        Command::Build(args) => ("build", &mut args.project),
        Command::Run(args) => ("run", &mut args.project),
        _ => return Ok(()),
    };
    if !args.roots.is_empty() {
        return Ok(());
    }
    let Some(file) = find_manifest(Path::new(".")).map_err(failure)? else {
        // Let clap produce the original usage error, including the options
        // actually given on this invocation.
        let required = Cli::command()
            .mut_subcommand(name, |cmd| cmd.mut_arg("roots", |arg| arg.required(true)));
        if let Err(error) = required.try_get_matches() {
            let _ = error.print();
        }
        return Err(failure(
            "no hgl.toml was found here or in any parent directory",
        ));
    };
    let hgl_manifest::Parsed {
        manifest: project,
        mut warnings,
    } = Manifest::read_project(&file).map_err(failure)?;
    args.roots = roots(
        &project,
        name == "test",
        args.ignore_library_compiler,
        &mut warnings,
    )
    .map_err(failure)?;
    for warning in warnings {
        eprintln!("hgl: {warning}");
    }
    if !project.dependencies.contains_key("std") && !project.test_dependencies.contains_key("std") {
        hgl_driver::report::install_hint(missing_std);
    }
    Ok(())
}

fn failure(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("hgl: {message}");
    ExitCode::from(EXIT_FAILED)
}

/// LIB-12: include test roots and test-only libraries only for `hgl test`.
fn roots(
    project: &Manifest,
    test: bool,
    ignore_compiler: bool,
    warnings: &mut Vec<Warning>,
) -> Result<Vec<PathBuf>, String> {
    let mut roots = source_roots(project)?;
    if test && let Some(tests) = &project.tests {
        roots.extend(tests.iter().map(|path| project.directory().join(path)));
    }
    let (lock, mut paths) = checked_lock(project, warnings)?;
    let Some(lock) = lock else { return Ok(roots) };

    let compiler = compiler_release();
    for library in lock.libraries {
        if library.test && !test {
            continue;
        }
        let name = &library.name;
        let manifest = match library.source {
            // check_in_step verified the name and path against the project.
            Source::Path { .. } => paths.remove(name).expect("checked path manifest"),
            Source::Release { commit, .. } | Source::Rev { commit, .. } => {
                // LIB-11: use only the commit in the lock, even for a tag.
                Cache::check_name(name)?;
                let cache = Cache::from_environment()?;
                if !cache.has(name, &commit) {
                    return Err(fetch(format!(
                        "library `{name}` at {commit} is missing from the cache"
                    )));
                }
                let file = cache.tree(name, &commit).join(MANIFEST_FILE);
                let parsed = Manifest::read(&file).map_err(|error| error.to_string())?;
                warnings.extend(parsed.warnings);
                parsed.manifest
            }
        };
        manifest
            .check_library_name(name)
            .map_err(|error| error.to_string())?;
        // LIB-13, FND-12: the override skips only this comparison.
        if !ignore_compiler
            && manifest.needs_later_compiler(&compiler)
            && let Some(wanted) = manifest.library.as_ref().and_then(|table| table.compiler)
        {
            return Err(format!(
                "library `{name}` needs compiler {wanted}, and this compiler is {compiler}. \
                 Upgrade or pass --ignore-library-compiler to continue"
            ));
        }
        roots.extend(source_roots(&manifest)?);
    }
    Ok(roots)
}

/// LIB-10: preserve the path manifests we checked for later root selection.
fn checked_lock(
    project: &Manifest,
    warnings: &mut Vec<Warning>,
) -> Result<(Option<Lock>, BTreeMap<String, Manifest>), String> {
    let file = project.directory().join(LOCK_FILE);
    let lock = match fs::read_to_string(&file) {
        Ok(text) => {
            let (lock, found) = Lock::parse(&file, &text).map_err(|error| error.to_string())?;
            warnings.extend(found);
            Some(lock)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("{}: {error}", file.display())),
    };
    let mut paths = BTreeMap::new();
    if lock.is_some() {
        for (name, entry) in project
            .dependencies
            .iter()
            .chain(&project.test_dependencies)
        {
            if let Requirement::Path { path } = entry
                && !paths.contains_key(name)
            {
                let file = project.directory().join(path).join(MANIFEST_FILE);
                let parsed = Manifest::read(&file).map_err(|error| error.to_string())?;
                warnings.extend(parsed.warnings);
                paths.insert(name.clone(), parsed.manifest);
            }
        }
    }
    check_in_step(lock.as_ref(), project, &paths).map_err(fetch)?;
    Ok((lock, paths))
}

fn fetch(reason: impl std::fmt::Display) -> String {
    format!("{reason}. Please run `hgl fetch`")
}

/// LIB-6: every source directory is relative to its own manifest.
fn source_roots(manifest: &Manifest) -> Result<Vec<PathBuf>, String> {
    let source = manifest
        .source
        .as_ref()
        .ok_or_else(|| format!("{}: missing `source`", manifest.file.display()))?;
    Ok(source
        .iter()
        .map(|path| manifest.directory().join(path))
        .collect())
}

/// LIB-14: UNIT-2 points at the module path of the failed import. Match
/// its first identifier only, so e.g. `stdout` never gets this advice.
fn missing_std(
    sources: &hgl_source::SourceMap,
    diagnostic: &hgl_diagnostics::Diagnostic,
) -> Option<&'static str> {
    if diagnostic.code.as_str() != hgl_analyser::codes::IMPORT_UNKNOWN_MODULE {
        return None;
    }
    let at = diagnostic.primary;
    let path = sources.file(at.file).slice(at.span);
    let first = path
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next();
    (first == Some("std")).then_some("`std` is not in `hgl.toml`: add `std` to `[dependencies]`")
}
