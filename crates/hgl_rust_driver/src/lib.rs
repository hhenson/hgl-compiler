//! The hgl-rust target's driver: `hgl test` and `hgl emit` with
//! `--target hgl-rust`.
//!
//! It hands the program to the transpiler (`hgl_rust`), writes what comes back
//! as a Cargo workspace (`workspace`, `manifests`), has Cargo build that with
//! no network (`cargo`), and has the shared runner launch the tests
//! (`hgl_driver::launch`). The other commands are not there yet, and say so.
//!
//! A test that reaches an unsupported form is reported as not run. Cargo
//! starts only when a selected test can run. The driver tests generated
//! scalar nodes and a program whose nodes are written by hand.

#![forbid(unsafe_code)]

mod cargo;
mod manifests;
#[cfg(test)]
mod tests;
mod workspace;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use hgl_analyser::Program;
use hgl_diagnostics::{Category, Diagnostics, Severity};
use hgl_driver::case_outcome::{CaseOutcome, place};
use hgl_driver::cases::{Action, NativeTest, TestCase};
use hgl_driver::launch::{Host, print_cases, select_tests, write_record};
use hgl_driver::progress::{self, Phase};
use hgl_driver::record::RecordFile;
use hgl_driver::report::{
    Warnings, count, print_empty_test_selection, print_problems, print_report,
    report as print_diagnostics,
};
use hgl_driver::source::{Parsed, ProgramSources, parse_sources};
use hgl_driver::target::{BuildArgs, PrepareArgs, RunArgs, TargetDriver, TestArgs};
use hgl_driver::tree::{SourcePath, SourceTrees};
use hgl_driver::{EXIT_FAILED, outln};
use hgl_lower::Lowered;
use hgl_runner::{Case, Report, Selection};
use hgl_rust::{CALLABLE_LIMITS, Output, RETURNING_PASSES, TARGET};
use hgl_source::SourceMap;

use workspace::Workspace;

/// Connects the CLI's target interface to the Rust emitter and Cargo.
pub struct HglRust;

impl TargetDriver for HglRust {
    fn callable_limits(&self) -> hgl_analyser::CallableLimits {
        CALLABLE_LIMITS
    }

    fn returning_passes(&self) -> usize {
        RETURNING_PASSES
    }

    fn emit(
        &self,
        program: &Program,
        sources: &SourceMap,
        _: &SourceTrees,
        mut diagnostics: Diagnostics,
        out: &Path,
    ) -> ExitCode {
        let lowered = lower(program, &mut diagnostics);
        // RUN-2: a build error can belong to an admitted run.
        let rejected = diagnostics.as_slice().iter().any(|diagnostic| {
            diagnostic.severity == Severity::Error && diagnostic.category != Category::Build
        });
        if rejected {
            progress::end();
            outln!("nothing written: the program is rejected");
            return print_diagnostics(sources, diagnostics);
        }
        let output = hgl_rust::transpile(&lowered, &mut diagnostics);
        progress::end();
        if diagnostics.has_errors() {
            outln!("nothing written: the {TARGET} target does not write all of the program yet");
        } else {
            match Workspace::open(Some(out), &[]).and_then(|workspace| workspace.write(&output)) {
                Ok(files) => outln!(
                    "wrote {} for {TARGET} to {}",
                    count(files, "file"),
                    out.display()
                ),
                Err(error) => {
                    eprintln!("hgl: cannot write to {}: {error}", out.display());
                    return ExitCode::from(EXIT_FAILED);
                }
            }
        }
        print_diagnostics(sources, diagnostics)
    }

    fn check_prepare(&self) -> Result<(), ExitCode> {
        Err(declined("hgl prepare"))
    }

    fn prepare(
        &self,
        _: &Program,
        _: &SourceMap,
        _: &SourceTrees,
        _: &PrepareArgs,
        _: Diagnostics,
    ) -> ExitCode {
        declined("hgl prepare")
    }

    fn build(&self, _: &BuildArgs) -> ExitCode {
        declined("hgl build")
    }

    fn clean(&self, _: &BuildArgs) -> ExitCode {
        declined("hgl build --clean")
    }

    fn run(&self, _: &RunArgs) -> ExitCode {
        declined("hgl run")
    }

    fn test(
        &self,
        arguments: &TestArgs,
        selection: &Selection,
        paths: Option<&[SourcePath]>,
    ) -> ExitCode {
        if arguments.debug_build.is_some() {
            return declined("hgl test --debug-build");
        }
        let record = arguments.record.as_deref();
        match record.map(|path| RecordFile::create(path, TARGET)) {
            Some(Err(reason)) => {
                eprintln!("hgl: {reason}");
                ExitCode::from(EXIT_FAILED)
            }
            record => test(arguments, selection, paths, record.and_then(Result::ok))
                .unwrap_or_else(|status| status),
        }
    }

    /// Only the hgraph target's builds start such a child.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_build_child(&self, _: u32, _: &Path, _: &[OsString]) -> ExitCode {
        ExitCode::from(EXIT_FAILED)
    }
}

/// Says that the target has no `command` yet. Nothing is written.
fn declined(command: &str) -> ExitCode {
    progress::end();
    eprintln!("hgl: the {TARGET} target does not write what `{command}` makes yet");
    ExitCode::from(EXIT_FAILED)
}

/// What the target writes for `program`.
#[cfg(test)]
fn transpiled(program: &Program, diagnostics: &mut Diagnostics) -> Output {
    hgl_rust::transpile(&lower(program, diagnostics), diagnostics)
}

/// Lowers the program and collects language, admission and build diagnostics.
fn lower<'a>(program: &'a Program, diagnostics: &mut Diagnostics) -> Lowered<'a> {
    progress::begin(Phase::Lowering);
    hgl_lower::lower(program, CALLABLE_LIMITS, RETURNING_PASSES, diagnostics)
}

/// Checks the program's cases and runs its tests. The status is an error where
/// no case could be checked.
fn test(
    arguments: &TestArgs,
    selection: &Selection,
    paths: Option<&[SourcePath]>,
    record: Option<RecordFile>,
) -> Result<ExitCode, ExitCode> {
    let inputs = match paths {
        Some(paths) => ProgramSources::read_paths(paths),
        None => ProgramSources::read(&arguments.roots),
    }?;
    let Parsed {
        sources,
        files,
        diagnostics,
        ..
    } = parse_sources(&inputs, arguments.limits.limits(), None, true)?;
    let mut prepared =
        hgl_runner::prepare_all(&sources, &files, &diagnostics, selection, &arguments.denied);
    let Some(program) = prepared.program else {
        return Err(print_report(&sources, &prepared.report, None));
    };
    // ERR-10, MESH-10: lowering has warnings too, also of a selection that
    // no target runs.
    let warn = |analysed: &Diagnostics| {
        let mut diagnostics = analysed.clone();
        hgl_lower::check_program(
            &program,
            CALLABLE_LIMITS,
            RETURNING_PASSES,
            &mut diagnostics,
        );
        Warnings::lowered(&sources, &diagnostics).show()
    };
    if let Some(shown) = hgl_driver::report::checked_selection(
        &sources,
        &mut prepared.report,
        selection,
        arguments.results_json.as_deref(),
        warn,
    ) {
        return Ok(write_record(record, &[], shown));
    }
    // The lowered program is dropped before Cargo starts.
    let (output, warnings) = {
        let mut diagnostics = prepared.report.surviving.clone();
        let lowered = lower(&program, &mut diagnostics);
        let warnings = Warnings::lowered(&sources, &diagnostics);
        // What is not written blocks tests, and is reported with each of them.
        let output = hgl_rust::transpile(&lowered, &mut diagnostics);
        (output, warnings)
    };
    warnings.show()?;
    Ok(run_tests(
        &output,
        &prepared.report,
        &sources,
        arguments,
        paths.unwrap_or(&arguments.roots),
        selection,
        record,
    ))
}

/// Builds the program that `output` is and runs the selected cases of `report`
/// on it. Cargo is not started where none of them can run.
fn run_tests(
    output: &Output,
    report: &Report,
    sources: &SourceMap,
    arguments: &TestArgs,
    source_paths: &[SourcePath],
    selection: &Selection,
    record: Option<RecordFile>,
) -> ExitCode {
    let json = arguments.results_json.as_deref();
    let cases = report.cases.iter();
    let cases: Vec<_> = cases.map(|case| test_case(case, output, sources)).collect();
    let chosen = match select_tests(&cases, selection) {
        Ok(chosen) => chosen,
        Err(problems) => return print_problems(sources, &problems),
    };
    if chosen.is_empty() {
        let shown = print_empty_test_selection(selection.source_files.is_some(), json);
        return write_record(record, &[], shown);
    }
    let runs = |case: &&TestCase| matches!(case.action, Action::Run(_));
    if !chosen.iter().any(runs) {
        return print_cases(&chosen, Err("the target gave it no outcome"), record, json);
    }
    // The workspace's lock is held until the last test has ended.
    let built = Workspace::open(arguments.keep.as_deref(), source_paths).and_then(|workspace| {
        Ok((
            workspace.build(output, arguments.jobs, arguments.optimisation)?,
            workspace,
        ))
    });
    match built {
        Ok((built, workspace)) => {
            let jobs = arguments.jobs.map(|jobs| jobs.to_string());
            let host = Host {
                directory: &workspace.directory,
                // One executable has the tests of every module.
                executable: &|_| built.executable.clone(),
                enforces_time_limits: false,
                libraries: None,
                jobs: jobs.as_deref(),
                written: &|_| {},
            };
            print_cases(&chosen, Ok(&host), record, json)
        }
        Err(reason) => print_cases(&chosen, Err(&reason), record, json),
    }
}

/// What a run needs to know of `case`.
fn test_case(case: &Case, output: &Output, sources: &SourceMap) -> TestCase {
    TestCase::from_runner(case, sources, || {
        let test = output
            .tests
            .iter()
            .find(|test| test.identity() == case.identity)?;
        Some(match &test.blocked {
            Some(blocked) => Action::Checked(CaseOutcome::blocked(blocked, sources)),
            None => Action::Run(NativeTest {
                module: test.module.clone(),
                // A module's tests are launched together. The path names
                // their results files, which are numbered.
                stem: test.module.clone(),
                timeout: test.limit(),
                // ERR-1, TST-3: the host numbers statements from one,
                // including those sharing an HGL source line.
                statements: (1..)
                    .zip(test.statements.iter().map(|at| place(sources, *at)))
                    .collect(),
            }),
        })
    })
}
