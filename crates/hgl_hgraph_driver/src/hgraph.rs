//! The hgraph driver for `hgl emit`, `hgl build`, `hgl test` and `hgl run`.
//! It prepares the SDK toolchain once, builds the emitted sources in a
//! locked workspace, and records the successful artifacts by their input
//! content. A matching build can launch its application or its selected
//! tests without the frontend or Ninja.

mod application;
mod build;
mod clean;
mod commands;
mod debug_tests;
mod inputs;
mod plan;
mod prepare;
mod providers;
mod sdk;
mod stamp;
mod timing;

use hgl_driver::outln;
use std::collections::BTreeSet;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hgl_analyser::Program;
use hgl_analyser::denied::Denied;
use hgl_diagnostics::{Diagnostics, Location};
use hgl_hgraph::Output;
use hgl_hgraph::provider::ProviderFiles;
use hgl_runner::Selection;
use hgl_source::SourceMap;

use super::replace::Replacements;
use super::target::TargetDriver;
use super::{BuildArgs, LimitArgs, ProgramSources, RunArgs, TestArgs, count, report};
use build::{BuildPlan, COMPILE_COMMANDS, Interrupt, Workspace, write_if_changed};
use hgl_driver::cases::{Action, TestCase};
use hgl_driver::launch::{
    Host, TestRuns, print_cases, print_cases_with_stop, select_tests, write_record,
};
use hgl_driver::progress::{self, Phase};
use hgl_driver::record::RecordFile;
use hgl_driver::report::Warnings;
use hgl_driver::target::{Optimisation, PrepareArgs};
use hgl_driver::tree::{SourcePath, SourceTrees, TreeKind};
use providers::{Files, Providers};

use sdk::{Description, Toolchain};
use stamp::{Coverage, PreviousBuild, Request, Stamp};

/// LIB-10 to LIB-12: a library being built in its own directory is the
/// project. Only sources brought in through dependencies can be pruned.
fn library_source(trees: &SourceTrees, at: Location) -> bool {
    trees
        .tree(at.file)
        .is_some_and(|tree| matches!(tree.kind, TreeKind::Path | TreeKind::Fetched))
}

/// Connects the CLI target interface to hgraph's emitter and build driver.
pub struct Hgraph;

impl TargetDriver for Hgraph {
    fn callable_limits(&self) -> hgl_analyser::CallableLimits {
        hgl_hgraph::CALLABLE_LIMITS
    }

    fn returning_passes(&self) -> usize {
        hgl_hgraph::RETURNING_PASSES
    }

    fn emit(
        &self,
        program: &Program,
        sources: &SourceMap,
        trees: &SourceTrees,
        mut diagnostics: Diagnostics,
        out: &Path,
    ) -> ExitCode {
        let file_name = |at: Location| sources.file(at.file).name().to_string();
        let lowered = hgl_lower::lower(
            program,
            self.callable_limits(),
            self.returning_passes(),
            &mut diagnostics,
        );
        let kept = ProviderFiles {
            root: &|at: Location| providers::root(trees, at),
            header: &providers::committed,
        };
        let files = hgl_hgraph::transpile_project(
            &lowered,
            &|at, line| Some((file_name(at), line)),
            kept,
            hgl_hgraph::Entries::All,
            false,
            &|at| library_source(trees, at),
            &mut diagnostics,
        )
        .files;
        let name = hgl_hgraph::TARGET;
        progress::end();
        if diagnostics.has_errors() {
            outln!("nothing written: the {name} target does not write all of the program yet");
            return report(sources, diagnostics);
        }
        match write(&files, out) {
            Ok(()) => outln!(
                "wrote {} for {name} to {}",
                count(files.len(), "file"),
                out.display()
            ),
            Err(error) => {
                eprintln!("hgl: cannot write to {}: {error}", out.display());
                return ExitCode::from(super::EXIT_FAILED);
            }
        }
        report(sources, diagnostics)
    }

    fn prepare(
        &self,
        program: &Program,
        sources: &SourceMap,
        trees: &SourceTrees,
        project: &PrepareArgs,
        diagnostics: Diagnostics,
    ) -> ExitCode {
        prepare::run(program, sources, trees, project, diagnostics)
    }

    fn build(&self, arguments: &BuildArgs) -> ExitCode {
        commands::build(arguments, false)
    }

    fn clean(&self, arguments: &BuildArgs) -> ExitCode {
        commands::build(arguments, true)
    }

    fn run(&self, arguments: &RunArgs) -> ExitCode {
        commands::run(arguments)
    }

    fn test(
        &self,
        arguments: &TestArgs,
        selection: &Selection,
        paths: Option<&[SourcePath]>,
    ) -> ExitCode {
        test(arguments, selection, paths)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_build_child(&self, parent: u32, program: &Path, arguments: &[OsString]) -> ExitCode {
        build::native_build_child(parent, program, arguments)
    }
}

/// Workspace directory for embedded sources named by debugger line tables.
const DEBUG_SOURCES: &str = "debug-sources";

/// Writes `files` under `directory`, each where it differs from what is
/// there: `hgl emit --target hgraph`.
fn write(files: &[hgl_hgraph::File], directory: &Path) -> Result<(), String> {
    for file in files {
        let path = file
            .path
            .split('/')
            .fold(directory.to_path_buf(), |path, part| path.join(part));
        write_if_changed(&path, &file.text)?;
    }
    Ok(())
}

/// The locked workspace and its selected native toolchain.
pub(super) struct BuildSession {
    workspace: Workspace,
    previous: Option<PreviousBuild>,
    toolchain: Toolchain,
    toolchain_key: String,
    debug: bool,
    optimisation: Optimisation,
    jobs: Option<String>,
    /// Discovered paths for this invocation, including on a cache hit.
    inputs: SourceTrees,
    /// The files of the program's providers as its key was made.
    files: Files,
}

/// How many jobs a command runs at once, in its builds and its test
/// executables: `--jobs`, else the variable [`build::JOBS`] where it is
/// set and not empty, else `None`, which leaves it to each. It is no
/// part of the toolchain's key or the build's, so that another number
/// builds nothing again.
fn chosen_jobs(option: Option<NonZeroUsize>, variable: Option<String>) -> Option<String> {
    option
        .map(|jobs| jobs.to_string())
        .or_else(|| variable.filter(|jobs| !jobs.is_empty()))
}

/// What the target wrote for a program, with its providers.
pub(super) struct Written {
    output: Output,
    providers: Providers,
}

/// The run information belonging to a successful program build.
pub(super) struct BuiltProgram {
    program: plan::Program,
    description: Description,
    reused: bool,
}

impl BuildSession {
    #[allow(clippy::too_many_arguments)]
    fn open(
        workspace: Workspace,
        paths: &[SourcePath],
        debug: bool,
        optimisation: Optimisation,
        clean: bool,
        jobs: Option<NonZeroUsize>,
        no_pch: bool,
        interrupt: &Interrupt,
    ) -> Result<Self, String> {
        let workspace = workspace.protect(paths)?;
        let previous =
            PreviousBuild::read_checked(&workspace.directory).map_err(|error| error.to_string())?;
        let previous = if clean {
            clean::workspace(&workspace, previous.as_ref())?;
            None
        } else {
            previous
        };
        let hgraph = match sdk::chosen(debug) {
            Ok(hgraph) => hgraph,
            Err(reason) => {
                PreviousBuild::invalidate(&workspace, previous.as_ref())?;
                return Err(reason);
            }
        };
        if let Some(warning) = &hgraph.tag_mismatch {
            // Said on standard error so JSON build/debug output and test
            // summaries on standard output stay clean.
            eprintln!("hgl: {warning}");
        }
        let found = Toolchain::from_hgraph(hgraph, debug, no_pch, interrupt);
        if let Err(reason) = interrupt.check() {
            PreviousBuild::invalidate(&workspace, previous.as_ref())?;
            return Err(reason);
        }
        let (toolchain, toolchain_key) = match found.and_then(|toolchain| {
            let key = toolchain.try_key(&workspace.cache)?;
            Ok((toolchain, key))
        }) {
            Ok(pair) => pair,
            Err(reason) => {
                PreviousBuild::invalidate(&workspace, previous.as_ref())?;
                return Err(reason);
            }
        };
        if debug {
            // Said before the build, which may fail. Standard output is
            // left to what a debugger's integration reads.
            eprintln!("hgl: {}", toolchain.hgraph().said());
        }
        let jobs = chosen_jobs(jobs, std::env::var(build::JOBS).ok());
        Ok(Self {
            workspace,
            previous,
            toolchain,
            toolchain_key,
            debug,
            optimisation,
            jobs,
            inputs: SourceTrees::default(),
            files: Files::default(),
        })
    }

    pub(super) fn key(
        &mut self,
        sources: &ProgramSources,
        limits: LimitArgs,
        denied: &[Denied],
        replacements: &Replacements<'_>,
    ) -> Result<String, String> {
        self.inputs = sources.trees.clone();
        let selected = sdk::toolchain_directory(&self.workspace.cache, &self.toolchain_key);
        let key = Files::of(&sources.trees, selected).and_then(|files| {
            self.workspace.inputs.extend(files.input_paths())?;
            self.files = files;
            stamp::key(
                &sources.files,
                providers::roots(&sources.trees),
                &self.files,
                limits,
                denied,
                &self.toolchain_key,
                &self.workspace.cache,
                self.debug,
                self.optimisation,
                replacements,
            )
        });
        if key.is_err() {
            self.begin()?;
        }
        key
    }

    fn reused(&mut self, key: &str, request: Request<'_>, export: bool) -> Option<BuiltProgram> {
        let previous = self.previous.as_ref()?;
        if !previous.reusable(&self.workspace, key, request)
            || (export && !previous.can_export(&self.workspace))
        {
            return None;
        }
        let description = self.toolchain.prepared_program(
            &self.workspace.cache,
            &self.toolchain_key,
            self.optimisation,
        )?;
        progress::build_reused();
        Some(BuiltProgram {
            program: self.previous.take()?.stamp.program,
            description,
            reused: true,
        })
    }

    /// A mixed build is optional for a run. If it cannot be opened or
    /// verified (including rejection owners, TST-13, TST-14), keep the
    /// locked production workspace for the rebuild.
    fn run_inventory(&mut self, key: &str, request: Request<'_>) -> Option<BuiltProgram> {
        let other = self.workspace.mixed()?.protect(self.inputs.paths()).ok()?;
        let previous = PreviousBuild::read(&other)?;
        let production = std::mem::replace(&mut self.workspace, other);
        let original = self.previous.replace(previous);
        let reused = self.reused(key, request, false);
        if reused.is_none() {
            self.workspace = production;
            self.previous = original;
        }
        reused
    }

    /// Calls `then` with the built test executables, whose results files the
    /// stamp records for a clean.
    fn hosted<R>(&self, description: &Description, then: impl FnOnce(&Host) -> R) -> R {
        then(&Host {
            directory: &self.workspace.directory,
            executable: &|stem| self.workspace.test_executable(stem),
            enforces_time_limits: true,
            libraries: sdk::library_path(description),
            jobs: self.jobs.as_deref(),
            written: &|paths| {
                let _ = Stamp::record_optional(&self.workspace, paths);
            },
        })
    }

    /// Withdraws the runnable stamp before checking or writing a new build.
    pub(super) fn begin(&self) -> Result<(), String> {
        PreviousBuild::invalidate(&self.workspace, self.previous.as_ref())
    }

    /// Exports compile commands from the manifest of this locked workspace.
    fn compile_commands(&self) -> Result<PathBuf, String> {
        let path = self.workspace.compile_commands(self.toolchain.ninja()?)?;
        Stamp::record_optional(&self.workspace, &[COMPILE_COMMANDS])?;
        Ok(path)
    }

    /// Writes the program and publishes its stamp after Ninja succeeds.
    fn finish_build(
        &self,
        key: &str,
        written: &Written,
        program: &plan::Program,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        self.finish_native(
            key,
            written,
            program,
            interrupt,
            BuildPlan::program(&written.output, program.tests.is_some()),
        )
    }

    fn finish_native(
        &self,
        key: &str,
        written: &Written,
        program: &plan::Program,
        interrupt: &Interrupt,
        plan: BuildPlan,
    ) -> Result<Description, String> {
        interrupt.check()?;
        let Written { output, providers } = written;
        let plan = plan.with_core_pch(output, self.toolchain.pch_family());
        self.workspace.check_outputs(output, &plan)?;
        providers.check_headers()?;
        let ninja = self.toolchain.ninja()?;
        let description = self.toolchain.prepare(
            &self.workspace.cache,
            &self.toolchain_key,
            self.jobs.as_deref(),
            interrupt,
        );
        interrupt.check()?;
        let description = self.toolchain.optimised_description(
            &self.workspace.cache,
            &self.toolchain_key,
            description?,
            self.optimisation,
            interrupt,
        )?;
        self.workspace.write(
            output,
            &plan,
            providers,
            &self.files,
            &description,
            program.tests.is_some(),
        )?;
        let previous = self.previous.as_ref().map(|previous| &previous.stamp);
        let jobs = self.jobs.as_deref();
        let core_wrapper = plan.core_wrapper();
        let artifacts = self
            .workspace
            .build(ninja, plan, providers, jobs, previous, interrupt);
        interrupt.check()?;
        let (mut artifacts, coverage) = artifacts?;
        // A reusable debug launch needs the sources from its line tables
        // as well as the executable.
        artifacts.extend(
            output
                .files
                .iter()
                .filter(|file| Path::new(&file.path).starts_with(DEBUG_SOURCES))
                .map(|file| file.path.clone()),
        );
        if self.toolchain.try_key(&self.workspace.cache)? != self.toolchain_key {
            return Err("the C++ toolchain changed during the build".to_string());
        }
        self.files.validate()?;
        // Re-read `.hgl-previous-build.json` so compiler side products and
        // debug copies recorded during this build carry into the saved stamp.
        let history = PreviousBuild::read(&self.workspace);
        let stamp = Stamp::describe(
            &self.workspace,
            key,
            artifacts,
            program,
            &coverage,
            previous,
            history.as_ref().or(self.previous.as_ref()),
            output,
            core_wrapper,
        )?;
        interrupt.finish()?;
        Stamp::save(&self.workspace, &stamp)?;
        Ok(description)
    }
}

/// Builds the executable cases on a miss and runs the selected cases.
fn test(arguments: &TestArgs, selection: &Selection, paths: Option<&[SourcePath]>) -> ExitCode {
    if let Some(directory) = arguments.debug_build.as_deref() {
        return debug_tests::run(arguments, directory, selection, paths);
    }
    let json = arguments.results_json.as_deref();
    let record = match arguments
        .record
        .as_deref()
        .map(|path| RecordFile::create(path, hgl_hgraph::TARGET))
    {
        None => None,
        Some(Ok(record)) => Some(record),
        Some(Err(reason)) => {
            eprintln!("hgl: {reason}");
            return ExitCode::from(super::EXIT_FAILED);
        }
    };
    let runs = TestRuns::default();
    let interrupt = match Interrupt::watch_tests(runs.clone()) {
        Ok(interrupt) => interrupt,
        Err(reason) => return commands::build_error(reason),
    };
    let (inputs, session) =
        match commands::BuildRequest::tests(arguments).start(paths, &interrupt, Some(selection)) {
            Ok(commands::BuildStart::Hit(session, built)) => {
                if let Err(status) = built.program.warnings.show() {
                    return status;
                }
                let cases = built.program.tests.as_deref().unwrap_or_default();
                let ready = interrupt.finish();
                return match ready {
                    Ok(()) => session.hosted(&built.description, |host| {
                        show_tests(cases, selection, Ok(host), record, json, &runs)
                    }),
                    Err(reason) => show_tests(cases, selection, Err(&reason), record, json, &runs),
                };
            }
            Ok(commands::BuildStart::Miss(inputs, session)) => (inputs, session),
            Err(status) => return status,
        };
    let super::Parsed {
        sources,
        files,
        diagnostics,
        trees,
        ..
    } = match super::parse_sources(&inputs, arguments.limits.limits(), None, true) {
        Ok(parsed) => parsed,
        Err(status) => return status,
    };
    let mut prepared =
        hgl_runner::prepare_all(&sources, &files, &diagnostics, selection, &arguments.denied);
    let Some(program) = prepared.program else {
        return super::print_report(&sources, &prepared.report, None);
    };
    // ERR-10, MESH-10: lowering has warnings too, also of a selection that
    // no target runs.
    let warn = |analysed: &Diagnostics| {
        let mut diagnostics = analysed.clone();
        hgl_lower::check_program(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut diagnostics,
        );
        Warnings::lowered(&sources, &diagnostics).show()
    };
    if (arguments.keep.is_none() || selection.rejections_only)
        && let Some(shown) = hgl_driver::report::checked_selection(
            &sources,
            &mut prepared.report,
            selection,
            json,
            warn,
        )
    {
        return write_record(record, &[], shown);
    }
    // TST-14, TST-15: prepare_all checked every owner. Restrict only
    // registration and native links, using qualified identities even
    // when the caller gave a bare name shared by several modules.
    let named = (!selection.tests.is_empty()).then(|| {
        let mut names = BTreeSet::new();
        if let Ok((session, key)) = &session
            && let Some(previous) = &session.previous
            && let Some(registered) = previous.registrations(key)
        {
            names.clone_from(registered);
        }
        for case in &prepared.report.cases {
            if case.kind == hgl_runner::CaseKind::Executable
                && selection.selects_case(
                    &case.identity,
                    case.kind,
                    case.selection,
                    &case.site.place.file,
                )
            {
                names.insert(case.identity.clone());
            }
        }
        names
    });
    let mut diagnostics = prepared.report.surviving.clone();
    let file_name = |at: Location| sources.file(at.file).name().to_string();
    progress::begin(Phase::Lowering);
    // The lowered program holds every specialised body; it is dropped once
    // transpiled, before the native build starts.
    let kept = ProviderFiles {
        root: &|at: Location| providers::root(&trees, at),
        header: &providers::committed,
    };
    let (output, warnings) = {
        let lowered = hgl_lower::lower(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut diagnostics,
        );
        let warnings = Warnings::lowered(&sources, &diagnostics);
        let entries = named
            .as_ref()
            .map_or(hgl_hgraph::Entries::All, hgl_hgraph::Entries::Named);
        let output = hgl_hgraph::transpile_project(
            &lowered,
            &|at, line| Some((file_name(at), line)),
            kept,
            entries,
            false,
            &|at| library_source(&trees, at),
            &mut diagnostics,
        );
        (output, warnings)
    };
    if let Err(status) = warnings.show() {
        return status;
    }
    let providers = Providers::new(&output, &sources, &trees);
    let written = Written { output, providers };
    let output = &written.output;
    let program = plan::Program::new(output, Some(&prepared.report), &sources, warnings);
    let cases = program.tests.as_deref().unwrap_or_default();
    let chosen = match select_tests(cases, selection) {
        Ok(chosen) => chosen,
        Err(problems) => return super::print_problems(&sources, &problems),
    };
    if chosen.is_empty() {
        let shown = super::print_empty_test_selection(selection.source_files.is_some(), json);
        return write_record(record, &[], shown);
    }
    if !chosen
        .iter()
        .any(|case| matches!(case.action, Action::Run(_)))
    {
        if arguments.keep.is_some()
            && !selection.rejections_only
            && let Ok((session, _)) = &session
            && interrupt.check().is_ok()
            // Kept files are optional for cases checked without a native run.
            && session.workspace.check_generated(&output.files).is_ok()
            && session.workspace.mark_child().is_ok()
        {
            let _ = write(&output.files, &session.workspace.directory);
        }
        return print_cases(&chosen, Err("the target gave it no outcome"), record, json);
    }
    let build = session.and_then(|(session, key)| {
        let plan = if let Some(names) = named {
            let stems = chosen
                .iter()
                .filter_map(|case| match &case.action {
                    Action::Run(test) => Some(test.stem.as_str()),
                    Action::Checked(_) => None,
                })
                .collect();
            BuildPlan::tests(output, &stems, Coverage::Named(names))?
        } else {
            BuildPlan::program(output, true)
        };
        let description = session.finish_native(&key, &written, &program, &interrupt, plan)?;
        Ok((session, description))
    });
    match build {
        Ok((session, description)) => session.hosted(&description, |host| {
            print_cases_with_stop(&chosen, Ok(host), record, json, Some(&runs))
        }),
        Err(reason) => print_cases(&chosen, Err(&reason), record, json),
    }
}

fn show_tests(
    cases: &[TestCase],
    selection: &Selection,
    run: Result<&Host, &str>,
    record: Option<RecordFile>,
    json: Option<&Path>,
    runs: &TestRuns,
) -> ExitCode {
    match select_tests(cases, selection) {
        Ok(chosen) if chosen.is_empty() => {
            let shown = super::print_empty_test_selection(selection.source_files.is_some(), json);
            write_record(record, &[], shown)
        }
        Ok(chosen) => print_cases_with_stop(&chosen, run, record, json, Some(runs)),
        Err(problems) => super::print_problems(&SourceMap::new(), &problems),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_option_comes_before_the_variable_and_then_neither() {
        let four = NonZeroUsize::new(4);
        let variable = || Some("7".to_string());
        assert_eq!(chosen_jobs(four, variable()).as_deref(), Some("4"));
        assert_eq!(chosen_jobs(four, None).as_deref(), Some("4"));
        assert_eq!(chosen_jobs(None, variable()).as_deref(), Some("7"));
        assert_eq!(chosen_jobs(None, Some(String::new())), None);
        assert_eq!(chosen_jobs(None, None), None);
    }
}
