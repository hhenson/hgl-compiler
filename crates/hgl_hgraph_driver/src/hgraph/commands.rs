//! The build command and the application and debugger paths that use it.

use hgl_driver::outln;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::ExitCode;

use hgl_analyser::Program;
use hgl_analyser::denied::Denied;
use hgl_diagnostics::{Diagnostics, Location};
use hgl_driver::cases::Action;
use hgl_driver::report::Warnings;
use hgl_driver::target::Optimisation;
use hgl_driver::tree::{SourcePath, SourceTrees};
use hgl_hgraph::provider::ProviderFiles;
use hgl_runner::Selection;
use hgl_source::SourceMap;

use super::application::{self, RanApplication};
use super::build::Interrupt;
use super::plan;
use super::providers::{self, Providers};
use super::stamp::{Request, debug_source_path};
use super::{BuildPlan, BuildSession, BuiltProgram, DEBUG_SOURCES, Replacements, Written, sdk};
use crate::{
    BuildArgs, BuildFormat, EXIT_FAILED, EXIT_REJECTED, LimitArgs, ProgramSources, RunArgs,
    TestArgs, count,
};

/// Inputs the build, run, test and debugger commands give to the same builder.
pub(super) struct BuildRequest<'a> {
    roots: &'a [SourcePath],
    keep: Option<&'a Path>,
    debug: bool,
    optimisation: Optimisation,
    tests: bool,
    compile_commands: bool,
    clean: bool,
    running: bool,
    limits: LimitArgs,
    denied: &'a [Denied],
    jobs: Option<NonZeroUsize>,
    no_pch: bool,
    replacements: Replacements<'a>,
}

/// Whether to reuse a stamped build or prepare its sources. A toolchain
/// failure is retained on a miss so source diagnostics can take precedence.
pub(super) enum BuildStart {
    Hit(BuildSession, Box<BuiltProgram>, ProgramSources),
    Miss(ProgramSources, Result<(BuildSession, String), String>),
}

/// Whether a test front-end failure also prints the ordinary stdout summary.
pub(super) enum TestFailure {
    /// Keep the ordinary test summary on stdout.
    Summary,
    /// Reserve stdout for the debugger's JSON description.
    DiagnosticsOnly,
}

impl<'a> BuildRequest<'a> {
    /// A build with the requested inventory, including a clean rebuild.
    fn for_build(arguments: &'a BuildArgs, clean: bool) -> Self {
        Self {
            roots: &arguments.roots,
            keep: arguments.out.as_deref(),
            debug: arguments.debug,
            optimisation: arguments.optimisation,
            tests: arguments.tests,
            compile_commands: arguments.compile_commands,
            clean,
            running: false,
            limits: arguments.limits,
            denied: &arguments.denied,
            jobs: arguments.jobs,
            no_pch: arguments.no_pch,
            replacements: Replacements {
                application: arguments.application.as_deref(),
                arguments: &arguments.arguments,
                configuration: &arguments.config,
            },
        }
    }

    /// A test build in the requested workspace.
    pub(super) fn tests(arguments: &'a TestArgs) -> Self {
        Self {
            roots: &arguments.roots,
            keep: arguments.keep.as_deref(),
            debug: false,
            optimisation: arguments.optimisation,
            tests: true,
            compile_commands: false,
            clean: false,
            running: false,
            limits: arguments.limits,
            denied: &arguments.denied,
            jobs: arguments.jobs,
            no_pch: arguments.no_pch,
            replacements: Replacements {
                application: None,
                arguments: &[],
                configuration: &[],
            },
        }
    }

    /// The same test inventory in a persistent debug workspace.
    pub(super) fn debug_tests(arguments: &'a TestArgs, directory: &'a Path) -> Self {
        Self {
            keep: Some(directory),
            debug: true,
            ..Self::tests(arguments)
        }
    }

    /// Hold the same lock from discovery through cleanup and publication.
    pub(super) fn lock(&self) -> Result<super::Workspace, String> {
        let mut workspace = super::Workspace::open(
            self.keep,
            self.roots,
            &super::build::cache()?,
            self.debug,
            self.optimisation,
        )?;
        // A clean retires both inventories. Select production for runs
        // before discovery or SDK failure can withdraw the wrong stamp.
        if !self.clean
            && let Some(previous) = super::PreviousBuild::read_checked(&workspace.directory)
                .map_err(|error| error.to_string())?
            && previous.includes_tests() == Some(!self.tests)
        {
            match workspace.other(self.tests, true) {
                Ok(Some(other)) => return Ok(other),
                Ok(None) => {}
                // Keep the outer lock through verification. This mixed
                // inventory can supply a hit but cannot be rebuilt by a run.
                Err(reason) if self.running => workspace.production_error = Some(reason),
                Err(reason) => return Err(reason),
            }
        }
        Ok(workspace)
    }

    /// Recheck even a selector's snapshot under the workspace lock. A
    /// formerly duplicate directory entry may now be a separate input.
    pub(super) fn discover(
        &self,
        selected: Option<&[SourcePath]>,
        workspace: Option<&super::Workspace>,
    ) -> Result<Vec<SourcePath>, ExitCode> {
        let status = match hgl_driver::source::discover_sources(self.roots, |_, _, _| {}) {
            Ok(paths) if selected.is_some_and(|snapshot| snapshot != paths) => {
                build_error("source paths changed during test selection".into())
            }
            Ok(paths) => return Ok(paths),
            Err(status) => status,
        };
        if let Some(workspace) = workspace.filter(|workspace| workspace.production_error.is_none())
        {
            super::PreviousBuild::withdraw_if_safe(workspace).map_err(build_error)?;
        }
        Err(status)
    }

    /// Opens the session and derives its key from the input snapshot.
    pub(super) fn keyed_session(
        &self,
        workspace: super::Workspace,
        inputs: &ProgramSources,
        interrupt: &Interrupt,
    ) -> Result<(BuildSession, String), String> {
        let session = self.open(workspace, inputs.trees.paths(), interrupt)?;
        self.with_key(session, inputs)
    }

    fn open(
        &self,
        workspace: super::Workspace,
        paths: &[SourcePath],
        interrupt: &Interrupt,
    ) -> Result<BuildSession, String> {
        BuildSession::open(
            workspace,
            paths,
            self.debug,
            self.optimisation,
            self.clean,
            self.jobs,
            self.no_pch,
            interrupt,
        )
    }

    fn with_key(
        &self,
        mut session: BuildSession,
        inputs: &ProgramSources,
    ) -> Result<(BuildSession, String), String> {
        let key = session.key(inputs, self.limits, self.denied, &self.replacements)?;
        Ok((session, key))
    }

    pub(super) fn start(
        &self,
        paths: Option<&[SourcePath]>,
        interrupt: &Interrupt,
        selection: Option<&Selection>,
    ) -> Result<BuildStart, ExitCode> {
        // Keep source diagnostics ahead of a failure to open the workspace.
        let workspace = self.lock();
        let paths = self.discover(paths, workspace.as_ref().ok())?;
        let session = workspace.and_then(|workspace| self.open(workspace, &paths, interrupt));
        interrupt.check().map_err(build_error)?;
        let inputs = match ProgramSources::read_paths(&paths) {
            Ok(inputs) => inputs,
            Err(status) => {
                if let Ok(session) = session {
                    let _ = session.begin();
                }
                return Err(status);
            }
        };
        let session = session.and_then(|session| self.with_key(session, &inputs));
        let session = match session {
            Ok((mut session, key)) => {
                // A build reports the requested inventory. A run can use
                // the same verified application from either inventory.
                let request = if self.running {
                    Request::Run(self.replacements.application)
                } else if let Some(selection) =
                    selection.filter(|selection| !selection.tests.is_empty())
                {
                    Request::Named(selection)
                } else {
                    Request::Build(self.tests)
                };
                if let Some(built) = session.reused(&key, request, self.compile_commands) {
                    return Ok(BuildStart::Hit(session, Box::new(built), inputs));
                }
                if let Some(reason) = session.workspace.production_error {
                    return Ok(BuildStart::Miss(inputs, Err(reason)));
                }
                if self.running
                    && let Some(built) = session.run_inventory(&key, request)
                {
                    return Ok(BuildStart::Hit(session, Box::new(built), inputs));
                }
                session.begin().map(|()| (session, key))
            }
            Err(reason) => Err(reason),
        };
        Ok(BuildStart::Miss(inputs, session))
    }

    fn build(&self, interrupt: &Interrupt) -> Result<(BuildSession, BuiltProgram), ExitCode> {
        let (inputs, session) = match self.start(None, interrupt, None)? {
            BuildStart::Hit(session, built, inputs) => {
                if self.tests {
                    self.recheck(&inputs, &built.program, None, TestFailure::Summary)?;
                } else {
                    built.program.warnings.show()?;
                }
                interrupt.finish().map_err(build_error)?;
                return Ok((session, *built));
            }
            BuildStart::Miss(inputs, session) => (inputs, session),
        };
        let (written, program, chosen) = self.prepare(&inputs, None)?;
        if (self.running || self.debug)
            && let Some(path) = &chosen
        {
            runnable_application(&program, path, self.debug)?;
        }
        let (session, key) = session.map_err(|reason| self.failed(chosen.as_deref(), reason))?;
        if self.compile_commands {
            session
                .workspace
                .check_compile_commands()
                .map_err(build_error)?;
        }
        let description = if self.running
            && let Some(path) = &chosen
        {
            BuildPlan::application(&written.output, path)
                .and_then(|plan| session.finish_native(&key, &written, &program, interrupt, plan))
        } else {
            session.finish_build(&key, &written, &program, interrupt)
        }
        .map_err(|reason| self.failed(chosen.as_deref(), reason))?;
        Ok((
            session,
            BuiltProgram {
                program,
                description,
                reused: false,
            },
        ))
    }

    pub(super) fn prepare(
        &self,
        inputs: &ProgramSources,
        selection: Option<&Selection>,
    ) -> Result<(Written, plan::Program, Option<String>), ExitCode> {
        let limits = self.limits.limits();
        let has_replacements =
            !self.replacements.arguments.is_empty() || !self.replacements.configuration.is_empty();
        if self.tests && !has_replacements {
            let parsed = crate::parse_sources(inputs, limits, None, true)?;
            return self.prepare_tests(
                parsed.sources,
                &parsed.files,
                &parsed.kept,
                &parsed.diagnostics,
                &inputs.trees,
                None,
                selection,
            );
        }
        let checked = crate::prepare_program(
            inputs,
            limits,
            self.denied,
            &self.replacements,
            self.running,
            self.debug,
            self.tests,
        )?;
        if self.tests {
            return self.prepare_tests(
                checked.sources,
                &checked.parsed,
                &checked.kept,
                &checked.front_end,
                &inputs.trees,
                checked.original_source.as_ref(),
                selection,
            );
        }
        let (written, warnings) = self.lower(
            &checked.program,
            checked.diagnostics,
            &checked.sources,
            &inputs.trees,
            checked.original_source.as_ref(),
            checked
                .chosen
                .as_deref()
                .filter(|_| self.running && !self.debug),
        );
        warnings.show()?;
        let program = plan::Program::new(&written.output, None, &checked.sources, warnings);
        Ok((written, program, checked.chosen))
    }

    /// Shows diagnostics for the current use of the native inventory.
    /// A build with tests checks every owner. A test run checks its selection.
    pub(super) fn recheck(
        &self,
        inputs: &ProgramSources,
        program: &plan::Program,
        selection: Option<&Selection>,
        failure: TestFailure,
    ) -> Result<Vec<hgl_driver::cases::TestCase>, ExitCode> {
        if let Some(selection) = selection {
            let problems = program.unknown(selection);
            if !problems.is_empty() {
                program.warnings.show()?;
                if matches!(failure, TestFailure::DiagnosticsOnly) {
                    crate::write_problems(&SourceMap::new(), &problems);
                    return Err(ExitCode::from(EXIT_FAILED));
                }
                let report = hgl_runner::Report {
                    problems,
                    ..Default::default()
                };
                return Err(crate::print_test_prevention(
                    &SourceMap::new(),
                    &report,
                    true,
                ));
            }
        } else if let Some(warnings) = &program.build_owner_warnings {
            program.warnings.show_with(warnings)?;
            return Ok(Vec::new());
        }
        if !program
            .rejection_owners
            .iter()
            .flatten()
            .any(|owner| selection.is_none_or(|selection| owner.selected(selection)))
        {
            program.warnings.show()?;
            return Ok(Vec::new());
        }
        let parsed = crate::parse_sources(inputs, self.limits.limits(), None, true)?;
        let checked = Self::check_tests(
            &parsed.sources,
            &parsed.files,
            &parsed.kept,
            &parsed.diagnostics,
            selection,
            self.denied,
        );
        if checked.program.is_none() {
            return Err(crate::print_test_prevention(
                &parsed.sources,
                &checked.report,
                matches!(failure, TestFailure::Summary),
            ));
        }
        program
            .warnings
            .show_with(&Warnings::new(&parsed.sources, &checked.rejection_warnings))?;
        Ok(checked
            .report
            .cases
            .iter()
            .filter(|case| selection.is_some() && case.kind == hgl_runner::CaseKind::Rejection)
            .map(|case| hgl_driver::cases::TestCase::from_runner(case, &parsed.sources, || None))
            .collect())
    }

    fn check_tests(
        sources: &SourceMap,
        files: &[hgl_analyser::ParsedFile],
        kept: &hgl_analyser::Kept,
        front_end: &Diagnostics,
        selection: Option<&Selection>,
        denied: &[Denied],
    ) -> hgl_runner::PreparedRun {
        match selection {
            Some(selection) => {
                hgl_runner::prepare_all(sources, files, kept, front_end, selection, denied)
            }
            None => hgl_runner::prepare_build(sources, files, kept, front_end, denied),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_tests(
        &self,
        sources: SourceMap,
        files: &[hgl_analyser::ParsedFile],
        kept: &hgl_analyser::Kept,
        front_end: &Diagnostics,
        trees: &SourceTrees,
        original_source: Option<&(hgl_source::SourceFile, crate::replace::SourceEdits)>,
        selection: Option<&Selection>,
    ) -> Result<(Written, plan::Program, Option<String>), ExitCode> {
        let mut checked =
            Self::check_tests(&sources, files, kept, front_end, selection, self.denied);
        let Some(program) = checked.program.take() else {
            if selection.is_some() && checked.unknown_selectors {
                crate::write_problems(&sources, &checked.report.problems);
                return Err(ExitCode::from(EXIT_FAILED));
            }
            return Err(crate::print_test_prevention(
                &sources,
                &checked.report,
                selection.is_none(),
            ));
        };
        let (written, warnings) = self.lower(
            &program,
            checked.report.surviving.clone(),
            &sources,
            trees,
            original_source,
            None,
        );
        let owner_warnings = Warnings::new(&sources, &checked.rejection_warnings);
        warnings.show_with(&owner_warnings)?;
        let mut program = plan::Program::new(&written.output, Some(checked), &sources, warnings);
        if selection.is_none() {
            program.build_owner_warnings = Some(owner_warnings);
        }
        let chosen = self
            .replacements
            .application
            .map(|path| choose_application(&program, Some(path)))
            .transpose()?;
        Ok((written, program, chosen))
    }

    /// Lowers and writes `program`. `diagnostics` is what its check reported;
    /// the warnings given back are those and lowering's (ERR-10, MESH-10).
    fn lower(
        &self,
        program: &Program,
        mut diagnostics: Diagnostics,
        sources: &SourceMap,
        trees: &SourceTrees,
        original_source: Option<&(hgl_source::SourceFile, crate::replace::SourceEdits)>,
        application: Option<&str>,
    ) -> (Written, Warnings) {
        hgl_driver::progress::begin(hgl_driver::progress::Phase::Lowering);
        let bundled = RefCell::new(BTreeMap::new());
        let position = |at: Location, line: usize| {
            let source = sources.file(at.file);
            let name = source.name();
            let line = match original_source {
                Some((original, edits)) if original.name() == name => {
                    original.line_index(edits.original_offset(at.span.start)?) + 1
                }
                _ => line,
            };
            let path = if self.debug {
                if let Some(path) = bundled_debug_source(name) {
                    bundled.borrow_mut().insert(path.clone(), source.text());
                    path
                } else {
                    debug_source_path(name)
                }
            } else {
                name.to_string()
            };
            Some((path, line))
        };
        let kept = ProviderFiles {
            root: &|at: Location| providers::root(trees, at),
            header: &providers::committed,
        };
        let lowered = hgl_lower::Lowered::of(program, &self.limits.lowering, &mut diagnostics);
        let warnings = Warnings::lowered(sources, &diagnostics);
        let entries = if let Some(path) = application {
            hgl_hgraph::Entries::Application(path)
        } else if self.tests {
            hgl_hgraph::Entries::All
        } else {
            hgl_hgraph::Entries::Production
        };
        let mut output = hgl_hgraph::transpile_project(
            &lowered,
            &position,
            kept,
            entries,
            self.debug,
            &|at| super::library_source(trees, at),
            &mut diagnostics,
        );
        if self.debug {
            output
                .files
                .extend(
                    bundled
                        .into_inner()
                        .into_iter()
                        .map(|(path, text)| hgl_hgraph::File {
                            path,
                            text: text.to_string(),
                        }),
                );
        }
        let providers = Providers::new(&output, sources, trees);
        (Written { output, providers }, warnings)
    }

    fn failed(&self, path: Option<&str>, reason: String) -> ExitCode {
        if self.running
            && !self.debug
            && let Some(path) = path
        {
            return ran(path, hgl_hgraph::TARGET, RanApplication::NotRun(reason));
        }
        build_error(reason)
    }
}

/// Store the supplied Core sources named by debug lines. The `.source`
/// suffix keeps project discovery from reading a generated copy as HGL.
fn bundled_debug_source(name: &str) -> Option<String> {
    let (name, _) = hgl_analyser::CORE_FILES
        .iter()
        .find(|(file, _)| *file == name)?;
    let relative = name.strip_prefix("<core>/")?;
    let relative = relative.strip_prefix("core/").unwrap_or(relative);
    Some(format!("{DEBUG_SOURCES}/{relative}.source"))
}

pub(super) fn build_error(reason: String) -> ExitCode {
    hgl_driver::progress::end();
    eprintln!("hgl: {reason}");
    ExitCode::from(EXIT_FAILED)
}

fn runnable_application<'a>(
    program: &'a plan::Program,
    path: &str,
    debug: bool,
) -> Result<&'a plan::Application, ExitCode> {
    let Some(application) = program.applications.iter().find(|app| app.path == path) else {
        hgl_driver::progress::end();
        eprintln!("hgl: the target wrote no application `{path}`");
        return Err(ExitCode::from(EXIT_FAILED));
    };
    if let Some(reason) = &application.blocked {
        hgl_driver::progress::end();
        eprintln!("{reason}");
        // RUN-2: a run that fails admission is the program's fault.
        if application.rejected {
            if !debug {
                outln!("not run: the run of {path} fails admission");
            }
            return Err(ExitCode::from(EXIT_REJECTED));
        }
        if !debug {
            outln!(
                "not run: the {} target does not write all that {path} needs yet",
                hgl_hgraph::TARGET
            );
        }
        return Err(ExitCode::from(EXIT_FAILED));
    }
    Ok(application)
}

fn choose_application(program: &plan::Program, named: Option<&str>) -> Result<String, ExitCode> {
    let paths: Vec<_> = program
        .applications
        .iter()
        .map(|app| app.path.as_str())
        .collect();
    crate::chosen_application(&paths, named)
}

/// Builds or reuses the application's artifacts, then runs its host.
pub(super) fn run(arguments: &RunArgs) -> ExitCode {
    let request = BuildRequest {
        roots: &arguments.roots,
        keep: arguments.keep.as_deref(),
        debug: arguments.debug_build.is_some(),
        optimisation: arguments.optimisation,
        tests: false,
        compile_commands: false,
        clean: false,
        running: true,
        limits: arguments.limits,
        denied: &arguments.denied,
        jobs: arguments.jobs,
        no_pch: arguments.no_pch,
        replacements: Replacements {
            application: arguments.application.as_deref(),
            arguments: &arguments.arguments,
            configuration: &arguments.config,
        },
    };
    if let Some(directory) = arguments.debug_build.as_deref() {
        return match legacy_debug(&request, directory) {
            Ok(launch) => {
                hgl_driver::progress::end();
                outln!("{launch}");
                ExitCode::SUCCESS
            }
            Err(status) => status,
        };
    }
    let stop = application::Stop::new();
    let interrupt = match Interrupt::watch(Some(stop.clone())) {
        Ok(interrupt) => interrupt,
        Err(reason) => return build_error(reason),
    };
    let (build, built) = match request.build(&interrupt) {
        Ok(built) => built,
        Err(status) => return status,
    };
    let chosen = match choose_application(&built.program, arguments.application.as_deref()) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let app = match runnable_application(&built.program, &chosen, request.debug) {
        Ok(app) => app,
        Err(status) => return status,
    };
    let libraries = sdk::library_path(&built.description);
    ran(
        &app.path,
        hgl_hgraph::TARGET,
        application::launch(
            &build.workspace,
            build.inputs.paths(),
            &app.path,
            &libraries,
            &stop,
        ),
    )
}

/// Validates the legacy debugger request before creating its session
/// directory. Each launch has its own executable until the caller ends it.
fn legacy_debug(
    request: &BuildRequest<'_>,
    directory: &Path,
) -> Result<serde_json::Value, ExitCode> {
    let interrupt = Interrupt::watch(None).map_err(build_error)?;
    let inputs = ProgramSources::read(request.roots)?;
    let (output, program, chosen) = request.prepare(&inputs, None)?;
    let chosen =
        chosen.ok_or_else(|| build_error("the program has no application to run".into()))?;
    let app = runnable_application(&program, &chosen, true)?;
    let directory = debug_session(directory).map_err(build_error)?;
    let workspace = super::Workspace::open(
        Some(directory.path()),
        request.roots,
        &super::build::cache().map_err(build_error)?,
        true,
        request.optimisation,
    )
    .map_err(build_error)?;
    let mut session = BuildSession::open(
        workspace,
        inputs.trees.paths(),
        true,
        request.optimisation,
        false,
        request.jobs,
        request.no_pch,
        &interrupt,
    )
    .map_err(build_error)?;
    let key = session
        .key(
            &inputs,
            request.limits,
            request.denied,
            &request.replacements,
        )
        .map_err(build_error)?;
    session.begin().map_err(build_error)?;
    let description = session
        .finish_build(&key, &output, &program, &interrupt)
        .map_err(build_error)?;
    let launch = application::debug_launch(
        &session.workspace,
        session.inputs.paths(),
        &app.path,
        sdk::library_path(&description),
        session.toolchain.hgraph(),
    )
    .map_err(build_error)?;
    let _ = directory.keep();
    let mut legacy = serde_json::json!(launch);
    legacy["version"] = serde_json::json!(1);
    Ok(legacy)
}

fn debug_session(directory: &Path) -> Result<tempfile::TempDir, String> {
    fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    tempfile::Builder::new()
        .prefix("session-")
        .tempdir_in(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))
}

/// Builds or reuses a program without starting any executable. A clean
/// build clears the workspace before compiling, under the same lock.
pub(super) fn build(arguments: &BuildArgs, clean: bool) -> ExitCode {
    let request = BuildRequest::for_build(arguments, clean);
    let interrupt = match Interrupt::watch(None) {
        Ok(interrupt) => interrupt,
        Err(reason) => return build_error(reason),
    };
    let (session, built) = match request.build(&interrupt) {
        Ok(built) => built,
        Err(status) => return status,
    };
    if let Some(path) = arguments.application.as_deref() {
        if let Err(status) = choose_application(&built.program, Some(path)) {
            return status;
        }
        if arguments.debug
            && let Err(status) = runnable_application(&built.program, path, true)
        {
            return status;
        }
    }
    hgl_driver::progress::end();
    let compile_commands = if arguments.compile_commands {
        match session.compile_commands() {
            Ok(path) => Some(path),
            Err(reason) => return build_error(reason),
        }
    } else {
        None
    };
    match arguments.format {
        BuildFormat::Text => {
            let action = if built.reused { "reused" } else { "built" };
            outln!(
                "{action} {}, {} and {} on {} in {}",
                count(built.program.units.len(), "unit"),
                count(
                    built
                        .program
                        .applications
                        .iter()
                        .filter(|app| app.blocked.is_none())
                        .count(),
                    "application"
                ),
                count(test_executables(&built.program).len(), "test executable"),
                hgl_hgraph::TARGET,
                session.workspace.directory.display(),
            );
        }
        BuildFormat::Json => {
            match build_description(&session, &built, arguments, compile_commands.as_deref()) {
                Ok(description) => outln!("{description}"),
                Err(reason) => return build_error(reason),
            }
        }
    }
    ExitCode::SUCCESS
}

fn test_executables(program: &plan::Program) -> BTreeSet<&str> {
    program
        .tests
        .iter()
        .flatten()
        .filter_map(|test| match &test.action {
            Action::Run(test) => Some(test.stem.as_str()),
            Action::Checked(_) => None,
        })
        .collect()
}

fn build_description(
    session: &BuildSession,
    built: &BuiltProgram,
    arguments: &BuildArgs,
    compile_commands: Option<&Path>,
) -> Result<serde_json::Value, String> {
    let workspace = &session.workspace;
    let directory = workspace
        .directory
        .to_str()
        .ok_or_else(|| "the build workspace path is not UTF-8".to_string())?;
    let applications: Vec<_> = built
        .program
        .applications
        .iter()
        .map(|app| {
            serde_json::json!({
                "application": app.path,
                "executable": app.blocked.is_none().then(|| workspace.application(&app.path)),
                "blocked": app.blocked,
            })
        })
        .collect();
    let tests: Vec<_> = test_executables(&built.program)
        .into_iter()
        .map(|stem| workspace.test_executable(stem))
        .collect();
    let mut description = serde_json::json!({
        "version": 1,
        "target": hgl_hgraph::TARGET,
        "workspace": directory,
        "reused": built.reused,
        "units": built.program.units,
        "applications": applications,
        "tests": tests,
    });
    if let Some(path) = compile_commands {
        description["compileCommands"] = serde_json::json!(path);
    }
    let debug_app =
        arguments
            .application
            .as_deref()
            .or_else(|| match built.program.applications.as_slice() {
                [only] if only.blocked.is_none() => Some(only.path.as_str()),
                _ => None,
            });
    if arguments.debug
        && let Some(path) = debug_app
    {
        let launch = application::debug_launch(
            workspace,
            session.inputs.paths(),
            path,
            sdk::library_path(&built.description),
            session.toolchain.hgraph(),
        )?;
        description["debugLaunch"] = serde_json::json!(launch);
    }
    Ok(description)
}

/// What `hgl run` prints of what became of application `path` on the
/// target `name`, and the status it ends with: the run's output once the
/// run has stopped, a line for each publication (core's CRUN-8), or why
/// it failed (CRUN-6: "A run that failed has no output") or was not run.
fn ran(path: &str, name: &str, ran: RanApplication) -> ExitCode {
    hgl_driver::progress::end();
    match ran {
        RanApplication::Stopped { output, by_host } => {
            let how = if by_host { " until it was stopped" } else { "" };
            match output {
                Some(published) => {
                    for (at, value) in &published {
                        outln!("{at}  {value}");
                    }
                    outln!(
                        "ran {path} on {name}{how}: {}",
                        count(published.len(), "publication")
                    );
                }
                None => outln!("ran {path} on {name}{how}: its entry has no result"),
            }
            ExitCode::SUCCESS
        }
        RanApplication::Failed(message) => {
            eprintln!("hgl: {path} failed: {message}");
            ExitCode::from(EXIT_REJECTED)
        }
        RanApplication::NotRun(reason) => {
            eprintln!("hgl: {path} was not run: {reason}");
            ExitCode::from(EXIT_FAILED)
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The arguments of `hgl test` with no root and no nesting allowed.
    pub(in crate::hgraph) fn test_args(keep: Option<&Path>, no_pch: bool) -> TestArgs {
        TestArgs {
            roots: vec![],
            debug_build: None,
            optimisation: Optimisation::None,
            keep: keep.map(Path::to_owned),
            record: None,
            results_json: None,
            limits: LimitArgs {
                nesting_limit: Default::default(),
                tree_depth_limit: Default::default(),
                lowering: Default::default(),
            },
            denied: vec![],
            jobs: None,
            no_pch,
        }
    }

    #[test]
    fn build_and_test_requests_preserve_the_header_choice() {
        for no_pch in [false, true] {
            let test = test_args(None, no_pch);
            let build = BuildArgs {
                roots: vec![],
                tests: true,
                compile_commands: false,
                out: None,
                debug: false,
                optimisation: Optimisation::Normal,
                format: BuildFormat::Text,
                application: None,
                arguments: vec![],
                config: vec![],
                limits: test.limits,
                denied: vec![],
                jobs: None,
                no_pch,
            };
            assert_eq!(BuildRequest::for_build(&build, false).no_pch, no_pch);
            assert_eq!(BuildRequest::for_build(&build, true).no_pch, no_pch);
            assert_eq!(BuildRequest::tests(&test).no_pch, no_pch);
            assert_eq!(
                BuildRequest::debug_tests(&test, Path::new(".")).no_pch,
                no_pch
            );
        }
    }

    /// Routing a test build and cleaning a manifestless child both need
    /// readable ownership before either inventory can be changed (#4195).
    #[cfg(unix)]
    #[test]
    fn unreadable_stamps_stop_routing_and_child_cleanup() {
        use std::os::unix::fs::PermissionsExt as _;

        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let arguments = test_args(Some(root), false);
        let request = BuildRequest::tests(&arguments);
        let outer = request.lock().unwrap();
        let child = outer.other(true, true).unwrap().unwrap();
        let product = child.directory.join("debug-sources/core.hgl.source");
        fs::create_dir_all(product.parent().unwrap()).unwrap();
        fs::write(&product, "source").unwrap();
        let stamp = serde_json::json!({
            "version": 2, "key": "prior", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [{"path": "debug-sources/core.hgl.source",
                           "digest": blake3::hash(b"source").to_hex().to_string()}]
        }).to_string();
        let previous = child.directory.join(".hgl-previous-build.json");
        fs::write(&previous, &stamp).unwrap();
        drop(child);
        fs::set_permissions(&previous, fs::Permissions::from_mode(0o000)).unwrap();
        let Err(denied) = fs::read(&previous) else {
            // A privileged process can bypass mode bits.
            fs::set_permissions(&previous, fs::Permissions::from_mode(0o600)).unwrap();
            return;
        };
        let error = super::super::clean::workspace(&outer, None).unwrap_err();
        assert!(error.contains(&previous.display().to_string()), "{error}");
        assert!(error.contains(&denied.to_string()), "{error}");
        assert!(product.is_file());
        drop(outer);

        let active = root.join(".hgl-built.json");
        fs::write(&active, &stamp).unwrap();
        let history = root.join(".hgl-previous-build.json");
        fs::set_permissions(&previous, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&history, &stamp).unwrap();
        fs::set_permissions(&history, fs::Permissions::from_mode(0o000)).unwrap();
        let Err(error) = request.lock() else {
            panic!("selected an inventory despite an unreadable stamp");
        };
        assert!(error.contains(&history.display().to_string()), "{error}");
        assert!(error.contains(&denied.to_string()), "{error}");
        assert!(active.is_file());
        fs::set_permissions(&history, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(request.lock().unwrap().directory, root.join(".hgl-tests"));
    }
}
