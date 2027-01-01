//! Connects `hgl doc` to analysis and the independent documentation stage.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, ValueEnum};
use hgl_driver::EXIT_FAILED;
use hgl_driver::checked::{self, CheckedProgram};
use hgl_driver::report::report;
use hgl_driver::source::parse_program;
use hgl_runner::Analysis;

use crate::LimitArgs;

mod site;

/// Arguments of `hgl doc`.
#[derive(Args)]
pub(crate) struct DocArgs {
    #[command(flatten)]
    pub(crate) project: crate::project::ProjectArgs,

    /// The output format. HTML is the default.
    #[arg(long, value_enum, default_value = "html")]
    format: Format,

    /// Output directory. HTML defaults to hgl-doc; JSON defaults to stdout.
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,

    /// Include private declarations and named tests.
    #[arg(long)]
    private: bool,

    #[command(flatten)]
    pub(crate) limits: LimitArgs,
}

/// The documentation formats this command writes.
#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Html,
    Json,
}

/// Analyses a program, then writes its API documentation when the source is accepted.
pub(crate) fn run(arguments: &DocArgs) -> ExitCode {
    let limits = arguments.limits.limits();
    let parsed = match parse_program(&arguments.project.roots, limits, true) {
        Ok(program) => program,
        Err(status) => return status,
    };
    // TST-13: a rejection owner is not documented, and a case whose
    // annotations are met rejects nothing (#1940).
    let CheckedProgram {
        program,
        diagnostics,
        ..
    } = checked::check(
        &parsed.sources,
        &parsed.files,
        &parsed.kept,
        &parsed.diagnostics,
        &parsed.example_diagnostics,
        Analysis::Tests,
    );
    let status = report(&parsed.sources, diagnostics);
    if status != ExitCode::SUCCESS {
        return status;
    }

    let roots: Vec<_> = arguments
        .project
        .roots
        .iter()
        .map(|root| &root.path)
        .filter(|root| root.is_dir())
        .filter_map(|root| {
            Some(DirectoryRoot {
                absolute: std::path::absolute(root).ok()?,
                canonical: fs::canonicalize(root).ok(),
            })
        })
        .collect();
    let paths: std::collections::HashMap<_, _> = parsed
        .files
        .iter()
        .map(|input| {
            let name = parsed.sources.file(input.file).name();
            let path = if input.file.supplied_index().is_some() {
                // Compiled-in core names already describe their logical location.
                name.to_owned()
            } else {
                portable_path(Path::new(name), &roots)
            };
            (input.file, path)
        })
        .collect();
    let path = |file| paths[&file].clone();
    let result = match arguments.format {
        Format::Html => site::write(
            arguments
                .out
                .as_deref()
                .unwrap_or_else(|| Path::new("hgl-doc")),
            hgl_doc::build_site(&program, &parsed.sources, path, arguments.private),
        ),
        Format::Json => write_json(arguments.out.as_deref(), |output| {
            hgl_doc::write_json(output, &program, &parsed.sources, path, arguments.private)
        }),
    };
    if let Err(error) = result {
        eprintln!("hgl: cannot write documentation: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    ExitCode::SUCCESS
}

fn write_json(
    out: Option<&Path>,
    document: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(out) = out {
        fs::create_dir_all(out)?;
        let mut output = BufWriter::new(File::create(out.join("documentation.json"))?);
        document(&mut output)?;
        output.flush()
    } else {
        let mut output = BufWriter::new(hgl_driver::stdout::lock());
        document(&mut output)?;
        output.flush()
    }
}

/// A directory root as supplied and as identified by the filesystem.
struct DirectoryRoot {
    absolute: PathBuf,
    canonical: Option<PathBuf>,
}

/// Use the innermost supplied directory that contains the file. A
/// separately supplied file has its basename. Join components explicitly,
/// so neither the checkout location nor the platform separator is emitted.
fn portable_path(path: &Path, roots: &[DirectoryRoot]) -> String {
    let absolute = std::path::absolute(path).ok();
    let canonical = fs::canonicalize(path).ok();
    let relative = roots
        .iter()
        .flat_map(|root| {
            // The written path can retain a link inside a source root that
            // leads outside it. The canonical path handles equivalent input
            // spellings (including `..`) independent of which root found it.
            [
                beneath(absolute.as_deref(), Some(&root.absolute)),
                beneath(canonical.as_deref(), root.canonical.as_deref()),
            ]
            .into_iter()
            .flatten()
        })
        .map(|file| {
            let parts: Vec<_> = file
                .iter()
                .map(|component| component.to_string_lossy())
                .collect();
            (parts.len(), parts.join("/"))
        })
        .min();
    relative.map_or_else(
        || {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        },
        |(_, file)| file,
    )
}

fn beneath<'a>(file: Option<&'a Path>, root: Option<&Path>) -> Option<&'a Path> {
    let relative = file?.strip_prefix(root?).ok()?;
    relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
        .then_some(relative)
}
