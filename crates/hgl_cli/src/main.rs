//! The `hgl` command.
//!
//! Each subcommand runs a prefix of the compiler pipeline and reports what
//! came out. Four stages exist so far:
//!
//! ```text
//! hgl tokens <file>     source text --[lex]--> tokens, printed one per line
//! hgl tree <file>       tokens --[parse]--> syntax tree, printed as an outline
//! hgl format [paths]    syntax tree --[lay out]--> source text, in its one layout
//! hgl check [roots]     syntax trees --[analyse]--> program; its errors reported, each
//!                       rejection case left out and checked
//! hgl doc [roots]       program --[document]--> JSON API model
//! hgl test [roots]      the program's cases, each checked; the outcome of each
//! hgl emit [roots]      program --[transpile]--> files for a target, written
//! hgl prepare           program --[transpile]--> the headers of the project's own
//!                       native functions, for their author to implement
//! hgl build [roots]     program --[transpile and build]--> native artifacts
//! hgl run [roots]       an application of the program, run on a target
//! hgl add, hgl update   release tags --[choose]--> hgl.toml, then fetch
//! hgl fetch             hgl.toml --[fetch]--> the libraries' trees in the cache, hgl.lock
//! hgl libraries         hgl.toml, hgl.lock --> each library of the build, printed
//! ```
//!
//! `tokens` and `tree` read one file, and `format` reads each file on its
//! own, with the width its `hgl.toml` sets. Program commands read every `.hgl`
//! file under the roots given or found through `hgl.toml` (LIB-12).
//! `test --target` also runs the program's tests on that target.
//!
//! This file contains no compiler logic. It reads arguments, finds and
//! reads files, calls the stage crates, and prints. Argument parsing is delegated to the `clap`
//! crate: the structs and enums below *are* the command-line grammar, and
//! `clap` generates the parser and the `--help` text from them and from
//! their doc comments.
//!
//! # Exit status
//!
//! | Status | Meaning                                                    |
//! | ------ | ---------------------------------------------------------- |
//! | 0      | The source was accepted; every selected case passed; the application's run ended. |
//! | 1      | The source was rejected, a case failed, or the application's run failed; the reasons are on standard error. |
//! | 2      | The command could not run: bad arguments, unreadable file, a selected test or an application that was not run. |
//!
//! `hgl fetch`, `hgl add` and `hgl update` exit with status 1 where a manifest, a library or the lock
//! is refused, and with status 2 where git fails, `--offline` would fetch,
//! or no `hgl.toml` is found. `hgl libraries` exits with status 2 where it
//! cannot tell the libraries, as a command that builds them does.
//!
//! A real-time application run that stops cleanly after an interrupt exits
//! with status 0 and prints the publications recorded before it stopped.
//!
//! A file that is not UTF-8 is source the language rejects (LEX-16), so it
//! exits with status 1 and a diagnostic like any other rejection.
//!
//! `hgl format --check` exits with status 1 where a file would change.

mod check_json;
mod doc;
mod fetch;
mod format;
mod libraries;
mod open_calls_json;
mod progress;
mod project;
mod test_paths;

use hgl_driver::{out, outln};
use std::io::{BufWriter, Write as _};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Parser, Subcommand, ValueEnum};
use hgl_analyser::denied::{self, Denied};
use hgl_analyser::{Detail, ImportKind, Program};
use hgl_diagnostics::{Diagnostics, Severity};
use hgl_driver::checked::{self, CheckedProgram};
use hgl_driver::replace::{self, Replacement};
use hgl_driver::report::{count, print_empty_test_selection, print_report, report};
use hgl_driver::source::{
    CORE_MODULE, Parsed, ProgramSources, parse_program, parse_program_as_written,
    parse_program_examples_apart, parse_sources, read_source,
};
use hgl_driver::target::{
    BuildArgs as TargetBuildArgs, BuildFormat as TargetBuildFormat, LimitArgs as TargetLimitArgs,
    Optimisation, RunArgs as TargetRunArgs, TestArgs as TargetTestArgs,
};
use hgl_driver::tree::{SourcePath, SourceTrees};
use hgl_driver::{EXIT_FAILED, EXIT_REJECTED};
use hgl_lexer::{Token, TokenKind, lex, literal};
use hgl_lower::Lowered;
use hgl_parser::{Entry, Limits};
use hgl_runner::{Analysis, Selection};
use hgl_source::{FileId, SourceMap};
use hgl_targets::Target;

/// The whole command line. `#[derive(Parser)]` makes `Cli::parse()`
/// available, which reads the process arguments into this struct or prints
/// a usage error and exits with status 2.
#[derive(Parser)]
#[command(
    name = "hgl",
    version = hgl_targets::COMPILER_VERSION,
    about = "HGL compiler (experimental; makes no conformance claim)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// Show no progress of `check`, `test`, `build` and `run`. What they
    /// print of diagnostics and results is unchanged.
    #[arg(long, short, global = true)]
    quiet: bool,

    /// How `check`, `test`, `build` and `run` show their progress on
    /// standard error: live on a terminal, plain lines otherwise, JSON
    /// events where the command writes JSON. Where it is not given,
    /// `HGL_PROGRESS` gives it, and otherwise it is `auto`.
    // The variable is read in `progress::chosen`, not by clap, which
    // would reject a value the option replaces.
    #[arg(long, value_enum, value_name = "FORM", global = true)]
    progress: Option<progress::Mode>,
}

impl Command {
    /// For a command that shows its progress, whether what it writes to
    /// standard output is JSON; `None` for one that shows none.
    fn progress_json(&self) -> Option<bool> {
        match self {
            Command::Check(arguments) => Some(arguments.writes_json() || arguments.open_calls),
            Command::Test(arguments) => Some(arguments.debug_build.is_some()),
            Command::Build(arguments) => Some(matches!(arguments.format, ReportFormat::Json)),
            Command::Run(arguments) => Some(arguments.debug_build.is_some()),
            _ => None,
        }
    }
}

/// The subcommands. Each variant's doc comment is its `--help` summary.
#[derive(Subcommand)]
enum Command {
    /// Print the tokens of a source file, one per line.
    Tokens(TokensArgs),
    /// Print the syntax tree of a source file.
    Tree(TreeArgs),
    /// Format source files in place: indentation, the spaces between
    /// tokens, blank lines and comments.
    Format(format::FormatArgs),
    /// Check a program: every `.hgl` file under the source roots, each
    /// rejection case (`# expect-error`) left out and checked as `test` does.
    Check(CheckArgs),
    /// Write the API documentation of a checked program.
    Doc(doc::DocArgs),
    /// Run the cases of a program: its tests and its `# expect-error`
    /// rejection cases.
    Test(TestArgs),
    /// Write a program for a target, into a directory.
    Emit(EmitArgs),
    /// Write the headers of the project's native value functions, and a
    /// source to implement each in where there is none, beside `hgl.toml`.
    // The roots are the manifest's. One given is still read, to say so.
    #[command(mut_arg("roots", |arg| arg.hide(true)))]
    Prepare(PrepareArgs),
    /// Build a program's units and executables without running them.
    Build(BuildArgs),
    /// Run an application of a program on a target, and print its
    /// output.
    Run(RunArgs),
    /// Bring the libraries of `hgl.toml` into the cache and write
    /// `hgl.lock` beside it.
    Fetch(fetch::FetchArgs),
    /// Add a library at the newest release this compiler supports and fetch.
    Add(fetch::AddArgs),
    /// Raise library releases to the newest this compiler supports and fetch.
    Update(fetch::UpdateArgs),
    /// List the libraries of the build: what names each, where it comes from
    /// and where its tree is. It fetches nothing.
    Libraries(libraries::LibrariesArgs),
    /// Test instrumentation (#1437): print the analyser's typed bodies,
    /// for `diff -u` between two compiler revisions.
    #[command(hide = true)]
    DumpTypedBodies(DumpArgs),
    /// Test instrumentation (#1949): print what lowering gives a target,
    /// its instances and reader variants, for `diff -u` between two
    /// compiler revisions.
    #[command(hide = true)]
    DumpLowered(DumpArgs),
    /// Test instrumentation (#1437): print the analyser's body tree, the
    /// untyped core of each source owner with its origins.
    #[command(hide = true)]
    DumpBodyTree(BodyTreeArgs),
    /// Internal process entry that passes the build lock to native jobs.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[command(hide = true)]
    NativeBuildChild {
        parent: u32,
        program: PathBuf,
        #[arg(last = true)]
        arguments: Vec<std::ffi::OsString>,
    },
}

/// Arguments of `hgl tokens`.
#[derive(Args)]
struct TokensArgs {
    /// The source file to lex.
    file: PathBuf,

    /// Also print whitespace and comments.
    #[arg(long)]
    trivia: bool,
}

/// Arguments of `hgl tree`.
#[derive(Args)]
struct TreeArgs {
    /// The source file to parse.
    file: PathBuf,

    /// Parse a fragment that has no `module` line, as the examples in a
    /// document often have.
    #[arg(long, value_enum)]
    fragment: Option<Fragment>,

    // `flatten` puts the options of `LimitArgs` among this command's own.
    #[command(flatten)]
    limits: LimitArgs,
}

/// Arguments of `hgl check`.
#[derive(Args)]
struct CheckArgs {
    #[command(flatten)]
    project: project::ProjectArgs,

    /// Also print each module found: its files, imports, declarations
    /// and tests.
    #[arg(long)]
    modules: bool,

    /// Write versioned JSON diagnostics with UTF-16 ranges to stdout; an
    /// error a rejection case's annotation met has `"expected": true`.
    #[arg(long, conflicts_with = "modules")]
    json: bool,

    /// How to report the diagnostics: `json` is `--json`.
    #[arg(long, value_enum, conflicts_with_all = ["modules", "json"])]
    format: Option<ReportFormat>,

    /// Write redirectable and undecided operator calls as JSON.
    /// Exit with status 1 if the list is nonempty.
    #[arg(long, conflicts_with_all = ["modules", "json", "format"])]
    open_calls: bool,

    #[command(flatten)]
    deny: DenyArgs,

    #[command(flatten)]
    limits: ProgramLimitArgs,
}

impl CheckArgs {
    /// Whether the diagnostics are written as JSON.
    fn writes_json(&self) -> bool {
        self.json || matches!(self.format, Some(ReportFormat::Json))
    }
}

/// Arguments of the hidden `hgl dump-typed-bodies`.
#[derive(Args)]
struct DumpArgs {
    /// Source roots, as for `hgl check`.
    #[arg(required = true, value_name = "ROOT", value_parser = project::given_root())]
    roots: Vec<SourcePath>,

    /// Analyse as a production build does, without the test view and the
    /// documentation examples (SDOC-9).
    #[arg(long)]
    production: bool,

    #[command(flatten)]
    limits: ProgramLimitArgs,
}

/// Arguments of the hidden `hgl dump-body-tree`.
#[derive(Args)]
struct BodyTreeArgs {
    /// Source roots, as for `hgl check`.
    #[arg(required = true, value_name = "ROOT", value_parser = project::given_root())]
    roots: Vec<SourcePath>,

    /// Print every origin record too.
    #[arg(long)]
    full: bool,

    #[command(flatten)]
    limits: LimitArgs,
}

/// Arguments of `hgl test`.
#[derive(Args)]
struct TestArgs {
    #[command(flatten)]
    project: project::ProjectArgs,

    /// Run the test with this name only, given as `name` or
    /// `module.path::name`. May be repeated. Declaration and import
    /// rejection cases are independent of this name filter.
    #[arg(long = "test", value_name = "NAME")]
    tests: Vec<String>,

    /// Select cases written in this file or directory, recursively.
    /// May be repeated. With --test, restrict those names to these paths.
    #[arg(long = "test-path", value_name = "PATH")]
    test_paths: Vec<PathBuf>,

    /// Check only the selected rejection cases.
    #[arg(long)]
    rejections_only: bool,

    /// Run the integration tests too. Without this an
    /// `integration_test` is left out, unless `--test` names it.
    #[arg(long, conflicts_with = "integration_only")]
    integration: bool,

    /// Run integration tests, their rejection cases, and declaration-owned rejection cases.
    #[arg(long)]
    integration_only: bool,

    /// The target to run the tests on. With none, the tests are listed
    /// and not run.
    #[arg(long, value_enum)]
    target: Option<Target>,

    /// Build the selected tests with native debug symbols. Print a JSON
    /// launch plan for the modules without starting any test. Reuse DIR
    /// on later calls.
    #[arg(long, value_name = "DIR", requires = "target", conflicts_with = "keep")]
    debug_build: Option<PathBuf>,

    #[command(flatten)]
    native: NativeArgs,

    /// Build the program in this directory, which keeps what the target
    /// wrote. With none, it is built in a directory under the cache
    /// for its source roots, which is kept for the next run.
    #[arg(long, visible_alias = "out", value_name = "DIR", requires = "target")]
    keep: Option<PathBuf>,

    /// Write each selected case, its outcome, reason and source place as
    /// JSON to a new file. The printed report is unchanged.
    #[arg(long, value_name = "FILE", conflicts_with = "debug_build")]
    results_json: Option<PathBuf>,

    /// Write what each run of a test published to this file, which
    /// `hgl_build_tool compare-records` reads
    /// (`docs/architecture/runner.md`).
    #[arg(
        long,
        hide = true,
        value_name = "FILE",
        requires = "target",
        conflicts_with = "debug_build"
    )]
    record: Option<PathBuf>,

    #[command(flatten)]
    deny: DenyArgs,

    #[command(flatten)]
    limits: ProgramLimitArgs,
}

/// Arguments of `hgl emit`.
#[derive(Args)]
struct EmitArgs {
    #[command(flatten)]
    project: project::ProjectArgs,

    /// The target to write for.
    #[arg(long, value_enum, default_value_t)]
    target: Target,

    /// The directory to write into. It is made when it is not there,
    /// and a file already in it with a written file's name is replaced.
    #[arg(long, value_name = "DIR")]
    out: PathBuf,

    #[command(flatten)]
    deny: DenyArgs,

    #[command(flatten)]
    limits: LimitArgs,
}

/// Arguments of `hgl prepare`.
#[derive(Args)]
struct PrepareArgs {
    #[command(flatten)]
    project: project::ProjectArgs,

    /// The target to prepare for.
    #[arg(long, value_enum, default_value_t)]
    target: Target,

    #[command(flatten)]
    limits: LimitArgs,
}

/// Arguments of `hgl build`.
#[derive(Args)]
struct BuildArgs {
    #[command(flatten)]
    project: project::ProjectArgs,

    /// The target to build for.
    #[arg(long, value_enum, default_value_t)]
    target: Target,

    /// Build the test executables as well.
    #[arg(long)]
    tests: bool,

    #[command(flatten)]
    native: NativeArgs,

    /// Write compile_commands.json for the generated C++ in the workspace.
    /// Includes test entry units with --tests.
    #[arg(long)]
    compile_commands: bool,

    /// Clear this program's generated build outputs before building again.
    #[arg(long)]
    clean: bool,

    /// The build workspace, or the program's workspace under the cache.
    #[arg(long, visible_alias = "keep", value_name = "DIR")]
    out: Option<PathBuf>,

    /// Build with native debug symbols and the original HGL source paths.
    #[arg(long)]
    debug: bool,

    /// How to report the build.
    #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
    format: ReportFormat,

    /// An application to describe or apply replacements to.
    #[arg(long, value_name = "PATH")]
    application: Option<String>,

    /// Replace an entry argument, as for `hgl run` (RUN-2).
    #[arg(long = "arg", value_name = "NAME=VALUE", value_parser = replace::replacement)]
    arguments: Vec<Replacement>,

    /// Supply run configuration, as for `hgl run` (RUN-6).
    #[arg(long = "config", value_name = "FIELD=VALUE", value_parser = replace::replacement)]
    config: Vec<Replacement>,

    #[command(flatten)]
    deny: DenyArgs,

    #[command(flatten)]
    limits: ProgramLimitArgs,
}

/// The forms in which `check` and `build` report.
#[derive(Clone, Copy, ValueEnum)]
enum ReportFormat {
    Text,
    Json,
}

/// Arguments of `hgl run`.
#[derive(Args)]
struct RunArgs {
    #[command(flatten)]
    project: project::ProjectArgs,

    /// The application to run, by its path: `examples.entry.backtest`.
    /// It may be left out where the program has one application.
    #[arg(long, value_name = "PATH")]
    application: Option<String>,

    /// The target to run it on.
    #[arg(long, value_enum, default_value_t)]
    target: Target,

    /// Replace an argument of the application's entry: `--arg upto=5`.
    /// The value is HGL, a constant of the parameter's type, and what
    /// the application writes is the default (RUN-2). It may be given
    /// more than once.
    #[arg(long = "arg", value_name = "NAME=VALUE", value_parser = replace::replacement)]
    arguments: Vec<Replacement>,

    /// Supply a field of the run's configuration, over the default the
    /// application's `inject run_config{...}` gives it (RUN-6):
    /// `--config length=10s`. The fields are `start`, `end` and
    /// `length`, core's `RunConfig`'s; the value is HGL, of the field's
    /// type, as an argument's is. An `end` or a `length` given replaces
    /// a default of either. It may be given more than once.
    #[arg(long = "config", value_name = "FIELD=VALUE", value_parser = replace::replacement)]
    config: Vec<Replacement>,

    #[command(flatten)]
    native: NativeArgs,

    /// Build with native debug symbols and print a JSON launch description.
    /// A fresh session directory under DIR holds the executable and generated C++.
    /// Debug symbols refer to the original HGL application files.
    /// The application is started by the debugger.
    #[arg(long, value_name = "DIR", conflicts_with = "keep")]
    debug_build: Option<PathBuf>,

    /// Build the application in this directory, which keeps what the
    /// target wrote. With none, it is built in a directory under the
    /// cache for its source roots, which is kept for the next run.
    #[arg(long, visible_alias = "out", value_name = "DIR")]
    keep: Option<PathBuf>,

    #[command(flatten)]
    deny: DenyArgs,

    #[command(flatten)]
    limits: ProgramLimitArgs,
}

/// The options of every command that compiles a native program.
#[derive(Args, Clone, Copy)]
struct NativeArgs {
    /// Optimise generated code. Default: normal for build and run,
    /// none for test and debug builds.
    #[arg(long, value_name = "LEVEL", value_parser = optimisation_level())]
    optimise: Option<Optimisation>,

    /// Run at most N compiles at once, in all that this command builds;
    /// `test` also runs at most N test executables at once. Without it the
    /// environment or the build tool gives the number.
    #[arg(short, long, value_name = "N", value_parser = jobs)]
    jobs: Option<NonZeroUsize>,

    /// Skip building and using the precompiled C++ header for module units.
    /// It changes nothing for a target that writes no C++.
    #[arg(long, env = "HGL_NO_PCH")]
    no_pch: bool,
}

/// Reads the value of `--jobs`, saying what is allowed where it is not one.
fn jobs(text: &str) -> Result<NonZeroUsize, String> {
    // `NonZeroUsize` parses a whole number and refuses zero.
    text.parse()
        .map_err(|_| "expected a whole number from 1".to_string())
}

/// The checks a project switches on, for every command that judges a program
/// to check, build or run it.
#[derive(Args)]
struct DenyArgs {
    /// Reject what the check NAME finds, and build and run nothing then.
    /// `debug-print` finds each call of core's `debug_print`, and
    /// `missing-docs` each exported declaration, field, enum member and
    /// native property with no documentation comment. May be repeated.
    #[arg(long = "deny", value_name = "NAME", value_parser = denied_name())]
    denied: Vec<Denied>,
}

/// Reads the value of `--deny`. `clap` refuses any other and lists these.
fn denied_name() -> impl TypedValueParser<Value = Denied> {
    PossibleValuesParser::new(Denied::ALL.map(Denied::option_name)).map(|name| {
        Denied::ALL
            .into_iter()
            .find(|check| check.option_name() == name)
            .expect("clap admits only the names of `Denied::ALL`")
    })
}

/// The compiler's limits, for every command that parses. They are the
/// compiler's and not the language's: source past one is reported, and the
/// option raises it.
#[derive(Args, Clone, Copy)]
struct LimitArgs {
    /// Report nesting of expressions, types and blocks deeper than this.
    #[arg(long, value_name = "LEVELS", default_value_t = Limits::DEFAULT.nesting)]
    nesting_limit: usize,

    /// Report a syntax tree deeper than this. A long chain such as
    /// `a + b + ...` or an `else if` ladder adds a level for each link.
    #[arg(long, value_name = "LEVELS", default_value_t = Limits::DEFAULT.tree_depth)]
    tree_depth_limit: usize,
}

impl LimitArgs {
    /// The options as the parser takes them.
    fn limits(self) -> Limits {
        Limits {
            nesting: self.nesting_limit,
            tree_depth: self.tree_depth_limit,
        }
    }
}

/// The limits of lowering (FN-17, CTRL-5). They are the command's and no
/// target's.
// `PartialEq` compares two of them field by field with `==`.
#[derive(Args, Clone, Copy, PartialEq)]
struct LoweringArgs {
    /// Make no instance of a function for the functions it is given that
    /// copies more nodes than this.
    #[arg(long, value_name = "NODES", default_value_t = hgl_lower::Limits::default().callable.size)]
    instance_size_limit: usize,

    /// Make no such instance once all of them would copy more nodes than
    /// this.
    #[arg(long, value_name = "NODES", default_value_t = hgl_lower::Limits::default().callable.total)]
    instance_total_limit: usize,

    /// Make no such instance whose body nests deeper than this.
    #[arg(long, value_name = "LEVELS", default_value_t = hgl_lower::Limits::default().callable.depth)]
    instance_depth_limit: usize,

    /// Make no such instance where one chain of calls asks for the same
    /// function, given ever deeper functions, more often than this.
    #[arg(long, value_name = "REQUESTS", default_value_t = hgl_lower::Limits::default().callable.growth)]
    instance_growth_limit: usize,

    /// Write out at most this many passes of the loops that return in one
    /// graph, and as many extra copies of what follows its branches. A pass
    /// counts again for each path that writes it.
    #[arg(long, value_name = "PASSES", default_value_t = hgl_lower::Limits::default().returning_passes)]
    returning_passes_limit: usize,
}

/// The values the options have where none is given.
impl Default for LoweringArgs {
    fn default() -> Self {
        let hgl_lower::Limits {
            callable,
            returning_passes,
        } = hgl_lower::Limits::default();
        Self {
            instance_size_limit: callable.size,
            instance_total_limit: callable.total,
            instance_depth_limit: callable.depth,
            instance_growth_limit: callable.growth,
            returning_passes_limit: returning_passes,
        }
    }
}

impl LoweringArgs {
    /// The options as lowering takes them.
    fn limits(self) -> hgl_lower::Limits {
        hgl_lower::Limits {
            callable: hgl_analyser::CallableLimits {
                size: self.instance_size_limit,
                total: self.instance_total_limit,
                depth: self.instance_depth_limit,
                growth: self.instance_growth_limit,
            },
            returning_passes: self.returning_passes_limit,
        }
    }
}

/// The limits of a command that reads a program and lowers it.
#[derive(Args, Clone, Copy)]
struct ProgramLimitArgs {
    #[command(flatten)]
    source: LimitArgs,

    #[command(flatten)]
    lowering: LoweringArgs,
}

impl ProgramLimitArgs {
    /// The source limits, as the parser takes them.
    fn limits(self) -> Limits {
        self.source.limits()
    }

    /// The stack that analysing and lowering under these limits needs.
    ///
    /// [`analysis_stack`] of the default limits is enough for lowering under
    /// its own. Lowering calls itself for each level of an instance's body,
    /// and for each pass of a loop that returns, which is a selection in the
    /// one before it. Each of them past the default adds its share of that
    /// stack.
    fn stack(self) -> usize {
        let (given, usual) = (self.lowering.limits(), hgl_lower::Limits::default());
        let enough = analysis_stack(Limits::DEFAULT);
        let more = |given: usize, usual: usize| {
            given
                .saturating_sub(usual)
                .saturating_mul(enough.div_ceil(usual))
        };
        analysis_stack(self.limits())
            .saturating_add(more(given.callable.depth, usual.callable.depth))
            .saturating_add(more(given.returning_passes, usual.returning_passes))
    }
}

impl From<ProgramLimitArgs> for TargetLimitArgs {
    fn from(arguments: ProgramLimitArgs) -> Self {
        Self {
            nesting_limit: arguments.source.nesting_limit,
            tree_depth_limit: arguments.source.tree_depth_limit,
            lowering: arguments.lowering.limits(),
        }
    }
}

/// What a file given to `hgl tree --fragment` holds. `ValueEnum` makes the
/// variant names, in lower case, the values the option accepts.
#[derive(Clone, Copy, ValueEnum)]
enum Fragment {
    /// Declarations: functions, structs, tests and so on.
    Declarations,
    /// Statements, as inside a function body.
    Statements,
}

/// Parse the target-independent level names shown in CLI help.
fn optimisation_level() -> impl TypedValueParser<Value = Optimisation> {
    let levels = [Optimisation::None, Optimisation::Normal, Optimisation::Full];
    PossibleValuesParser::new(levels.map(Optimisation::name)).map(move |name| {
        levels
            .into_iter()
            .find(|level| level.name() == name)
            .unwrap()
    })
}

impl NativeArgs {
    fn optimisation(self, debug: bool, default: Optimisation) -> Optimisation {
        self.optimise
            .unwrap_or(if debug { Optimisation::None } else { default })
    }
}

impl Command {
    /// Refuse other limits of lowering than the defaults for a target. The
    /// drivers still lower under the defaults (#5692), so the options would
    /// be accepted and do nothing.
    fn check_lowering_limits(&self) -> Result<(), ExitCode> {
        let limits = match self {
            Self::Build(args) => args.limits,
            Self::Run(args) => args.limits,
            Self::Test(args) if args.target.is_some() => args.limits,
            _ => return Ok(()),
        };
        if limits.lowering == LoweringArgs::default() {
            return Ok(());
        }
        eprintln!(
            "hgl: a target lowers under the default limits only: leave out --instance-size-limit, \
             --instance-total-limit, --instance-depth-limit, --instance-growth-limit and \
             --returning-passes-limit"
        );
        Err(ExitCode::from(2))
    }

    /// Reject incompatible settings before discovering a project or opening its cache.
    fn check_optimisation(&self) -> Result<(), ExitCode> {
        let (level, debug_option) = match self {
            Self::Build(args) => (args.native.optimise, args.debug.then_some("--debug")),
            Self::Run(args) => (
                args.native.optimise,
                args.debug_build.as_ref().map(|_| "--debug-build"),
            ),
            Self::Test(args) => {
                if args.native.optimise.is_some() && args.target.is_none() {
                    eprintln!("hgl: --optimise on hgl test requires --target");
                    return Err(ExitCode::from(2));
                }
                (
                    args.native.optimise,
                    args.debug_build.as_ref().map(|_| "--debug-build"),
                )
            }
            _ => return Ok(()),
        };
        if let (Some(level), Some(option)) = (level, debug_option)
            && level != Optimisation::None
        {
            eprintln!(
                "hgl: {option} requires --optimise none, but --optimise {} was given",
                level.name()
            );
            return Err(ExitCode::from(2));
        }
        Ok(())
    }
}

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    if let Err(status) = cli.command.check_optimisation() {
        return status;
    }
    if let Err(status) = cli.command.check_lowering_limits() {
        return status;
    }
    if let Err(status) = project::resolve(&mut cli.command, cli.quiet) {
        return status;
    }
    if let Some(json) = cli.command.progress_json() {
        match progress::chosen(cli.progress) {
            Ok(mode) => progress::install(mode, cli.quiet, json),
            Err(message) => {
                eprintln!("hgl: {message}");
                // As clap ends on a value it does not know.
                return ExitCode::from(2);
            }
        }
    }
    let status = match cli.command {
        Command::Tokens(arguments) => tokens(&arguments),
        Command::Tree(arguments) => {
            let stack = arguments.limits.limits().stack_size();
            // `move` gives the closure the arguments to keep, since it
            // runs on another thread.
            on_stack_of(stack, move || tree(&arguments))
        }
        Command::Format(arguments) => {
            let stack = Limits::DEFAULT.stack_size();
            on_stack_of(stack, move || format::run(&arguments))
        }
        // A command that analyses needs the analyser's stack too, which
        // is the larger.
        Command::Check(arguments) => {
            let stack = arguments.limits.stack();
            on_stack_of(stack, move || check(&arguments))
        }
        Command::DumpTypedBodies(arguments) => {
            let stack = arguments.limits.stack();
            on_stack_of(stack, move || dump_typed_bodies(&arguments))
        }
        Command::DumpLowered(arguments) => {
            let stack = arguments.limits.stack();
            on_stack_of(stack, move || dump_lowered(&arguments))
        }
        Command::DumpBodyTree(arguments) => {
            let stack = analysis_stack(arguments.limits.limits());
            on_stack_of(stack, move || dump_body_tree(&arguments))
        }
        Command::Doc(arguments) => {
            let stack = analysis_stack(arguments.limits.limits());
            on_stack_of(stack, move || doc::run(&arguments))
        }
        Command::Test(arguments) => {
            let stack = arguments.limits.stack();
            on_stack_of(stack, move || test(arguments))
        }
        Command::Emit(arguments) => {
            let stack = analysis_stack(arguments.limits.limits());
            on_stack_of(stack, move || emit(&arguments))
        }
        Command::Prepare(arguments) => {
            let stack = analysis_stack(arguments.limits.limits());
            on_stack_of(stack, move || prepare(&arguments))
        }
        Command::Build(arguments) => {
            let stack = arguments.limits.stack();
            on_stack_of(stack, move || {
                let driver = arguments.target.driver();
                let request = TargetBuildArgs {
                    optimisation: arguments
                        .native
                        .optimisation(arguments.debug, Optimisation::Normal),
                    roots: arguments.project.roots,
                    tests: arguments.tests,
                    compile_commands: arguments.compile_commands,
                    out: arguments.out,
                    debug: arguments.debug,
                    format: match arguments.format {
                        ReportFormat::Text => TargetBuildFormat::Text,
                        ReportFormat::Json => TargetBuildFormat::Json,
                    },
                    application: arguments.application,
                    arguments: arguments.arguments,
                    config: arguments.config,
                    limits: arguments.limits.into(),
                    denied: arguments.deny.denied,
                    jobs: arguments.native.jobs,
                    no_pch: arguments.native.no_pch,
                };
                if arguments.clean {
                    driver.clean(&request)
                } else {
                    driver.build(&request)
                }
            })
        }
        Command::Run(arguments) => {
            let stack = arguments.limits.stack();
            on_stack_of(stack, move || {
                let request = TargetRunArgs {
                    optimisation: arguments
                        .native
                        .optimisation(arguments.debug_build.is_some(), Optimisation::Normal),
                    roots: arguments.project.roots,
                    application: arguments.application,
                    arguments: arguments.arguments,
                    config: arguments.config,
                    debug_build: arguments.debug_build,
                    keep: arguments.keep,
                    limits: arguments.limits.into(),
                    denied: arguments.deny.denied,
                    jobs: arguments.native.jobs,
                    no_pch: arguments.native.no_pch,
                };
                arguments.target.driver().run(&request)
            })
        }
        Command::Fetch(arguments) => fetch::run(arguments),
        Command::Add(arguments) => fetch::add(arguments),
        Command::Update(arguments) => fetch::update(arguments),
        Command::Libraries(arguments) => libraries::run(&arguments),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::NativeBuildChild {
            parent,
            program,
            arguments,
        } => Target::default()
            .driver()
            .native_build_child(parent, &program, &arguments),
    };
    // The summary of what the command did, after all it printed.
    hgl_driver::progress::finish();
    hgl_driver::stdout::finish(status)
}

/// The stack a command that analyses needs: the parser's or the
/// analyser's, whichever is the larger, for trees as deep as `limits`
/// admit. Core's module, when the compiler supplies it, is read under
/// the default limits, so the stack is for those at least.
fn analysis_stack(limits: Limits) -> usize {
    let deepest = Limits {
        nesting: limits.nesting.max(Limits::DEFAULT.nesting),
        tree_depth: limits.tree_depth.max(Limits::DEFAULT.tree_depth),
    };
    deepest.stack_size().max(hgl_analyser::stack_size(deepest))
}

/// Runs `work` on a thread of its own with `stack` bytes of stack, and
/// gives the exit status it returns.
///
/// Parsing and analysing use the call stack in proportion to the nesting
/// they are allowed to read. The stack of a program's first thread is
/// fixed by the system, and small on some (1 MiB on Windows), so a
/// command that parses runs on a thread whose stack is sized for the
/// limits it was given. That is what lets the limits be raised.
fn on_stack_of(stack: usize, work: impl FnOnce() -> ExitCode + Send + 'static) -> ExitCode {
    match std::thread::Builder::new().stack_size(stack).spawn(work) {
        // `join` waits for the thread. If the thread panicked, the panic
        // carries on here as if there had been no thread.
        Ok(thread) => thread
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(error) => {
            eprintln!("hgl: cannot reserve {stack} bytes of stack for these limits: {error}");
            ExitCode::from(EXIT_FAILED)
        }
    }
}

/// Reads the file at `path` into a new source map.
///
/// On failure the reason has been printed and the exit status to end with
/// is returned. `Result<A, B>` is "an `A` on success or a `B` on failure".
fn load(path: &Path) -> Result<(SourceMap, FileId), ExitCode> {
    let mut sources = SourceMap::new();
    // `?` returns the failure from this function when there is one.
    let file = load_into(&mut sources, path)?;
    Ok((sources, file))
}

/// Reads the file at `path` and adds it to `sources`. Fails as [`load`]
/// does.
fn load_into(sources: &mut SourceMap, path: &Path) -> Result<FileId, ExitCode> {
    let name = path.display().to_string();
    let bytes = read_source(path)?;
    match sources.add_bytes(name, bytes) {
        Ok(file) => Ok(file),
        Err(error) => {
            eprintln!("hgl: {error}");
            Err(ExitCode::from(EXIT_FAILED))
        }
    }
}

/// `hgl tokens`: lexes a file and prints each token.
///
/// The output has one line per token:
///
/// ```text
/// 1:1    KwLet      "let"
/// 1:5    Ident      "window"
/// 1:12   Eq         "="
/// 1:14   Duration   "1h30m"     5400000000 us
/// 2:12   Tenor      "1Y6M"      18 months, 0 days
/// ```
///
/// The columns are the token's `line:column`, its kind, its text, and, for
/// a literal, the value the compiler read from it.
fn tokens(arguments: &TokensArgs) -> ExitCode {
    let (sources, file) = match load(&arguments.file) {
        Ok(loaded) => loaded,
        Err(status) => return status,
    };

    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);

    let source = sources.file(file);
    let mut output = BufWriter::new(hgl_driver::stdout::lock());
    for token in &tokens {
        if token.kind.is_trivia() && !arguments.trivia {
            continue;
        }
        let position = source.line_col(token.span.start).to_string();
        // `{:?}` prints the debug form: for a kind its name, for text a
        // quoted string with line breaks and tabs shown as escapes.
        let kind = format!("{:?}", token.kind);
        let text = format!("{:?}", source.slice(token.span));
        let written = match literal_value(token, source.slice(token.span)) {
            Some(value) => writeln!(output, "{position:<8} {kind:<12} {text:<24} {value}"),
            None => writeln!(output, "{position:<8} {kind:<12} {text}"),
        };
        if written.is_err() {
            hgl_driver::stdout::record(written);
            break;
        }
    }
    hgl_driver::stdout::record(output.flush());
    report(&sources, diagnostics)
}

/// `hgl tree`: lexes and parses a file and prints its syntax tree.
///
/// The output has one line for each node and each token, indented under
/// the node that holds it, with the range of bytes it covers:
///
/// ```text
/// SourceFile@0..24
///   ModuleDecl@0..23
///     KwModule@0..6 "module"
///     Whitespace@6..7 " "
/// ```
///
/// A tree is printed whatever the source is: the parser reports what the
/// grammar does not allow and keeps going.
fn tree(arguments: &TreeArgs) -> ExitCode {
    let (sources, file) = match load(&arguments.file) {
        Ok(loaded) => loaded,
        Err(status) => return status,
    };

    let mut diagnostics = Diagnostics::new();
    let entry = match arguments.fragment {
        None => Entry::SourceFile,
        Some(Fragment::Declarations) => Entry::Declarations,
        Some(Fragment::Statements) => Entry::Statements,
    };
    let limits = arguments.limits.limits();
    let parse = hgl_parser::parse_file(&sources, file, entry, limits, &mut diagnostics);
    // The dump already ends with a line break.
    out!("{}", hgl_parser::dump(&parse.syntax()));
    report(&sources, diagnostics)
}

/// `hgl check`: lexes and parses every source file of a program, analyses
/// the program, and reports what is wrong with it.
///
/// On standard output, after the modules when `--modules` asks for them:
///
/// ```text
/// checked 3 files in 2 modules: no errors
/// ```
///
/// An application is counted apart: `in 2 modules and 1 application`.
///
/// Each rejection owner is left out of the program and its case checked,
/// as `hgl test` does (TST-13, #1940). Where there are cases, a line
/// counts them and the errors their annotations met, which are not shown:
///
/// ```text
/// rejection cases: 625 passed, 0 failed; 636 errors expected
/// ```
///
/// The analyser reads modules, declarations and imports, resolves names,
/// reads the types written, and types the bodies of value functions,
/// nodes, sources, graphs and tests. The output says what is checked,
/// and that no test is run.
fn check(arguments: &CheckArgs) -> ExitCode {
    let inputs = match ProgramSources::read(&arguments.project.roots) {
        Ok(inputs) => inputs,
        Err(status) => return status,
    };
    let Parsed {
        sources,
        files: parsed,
        kept,
        diagnostics: front_end,
        example_diagnostics,
        supplied,
        ..
    } = match parse_sources(&inputs, arguments.limits.limits(), None, true) {
        Ok(program) => program,
        Err(status) => return status,
    };
    // TST-13: the rejection owners are left out, and each case checked;
    // an error its annotation expects rejects nothing (#1940).
    let CheckedProgram {
        program,
        mut diagnostics,
        expected,
        passed,
        failed,
        ..
    } = checked::check(
        &sources,
        &parsed,
        &kept,
        &front_end,
        &example_diagnostics,
        Analysis::Tests,
    );
    // RUN-2, SVC-11, ERR-10: check run admission and dropped graph calls.
    if !diagnostics.has_errors() {
        let limits = arguments.limits.lowering.limits();
        hgl_lower::limits::check(&program, &limits, &mut diagnostics);
    }
    denied::check(&program, &arguments.deny.denied, &mut diagnostics);
    // Checking is over: its line comes before the result.
    hgl_driver::progress::end();
    if arguments.writes_json() {
        diagnostics.sort_by_location();
        // The document holds the expected errors too, each flagged.
        hgl_driver::progress::diagnostics(diagnostics.len() + expected.len());
        if let Err(error) = check_json::write(
            hgl_driver::stdout::lock(),
            &sources,
            &diagnostics,
            &expected,
        ) {
            eprintln!("hgl: cannot write diagnostics: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
        return if diagnostics.has_errors() {
            ExitCode::from(EXIT_REJECTED)
        } else {
            ExitCode::SUCCESS
        };
    }
    // CORE-11: a library's check succeeds when the list is empty.
    if arguments.open_calls {
        if diagnostics.has_errors() {
            return report(&sources, diagnostics);
        }
        let calls = hgl_runner::open_calls(&sources, &parsed, &kept, &front_end);
        let output = BufWriter::new(hgl_driver::stdout::lock());
        if let Err(error) = open_calls_json::write(output, &sources, &calls) {
            eprintln!("hgl: cannot write the open calls: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
        let status = report(&sources, diagnostics);
        return if status == ExitCode::SUCCESS && !calls.is_empty() {
            ExitCode::from(EXIT_REJECTED)
        } else {
            status
        };
    }
    // The module the compiler supplied is not counted or listed: the
    // counts and the listing are of what the source roots hold. It is
    // in the program only when its files were read whole: under a
    // parser limit too small for them, no module is made of them.
    let supplied_modules = usize::from(supplied > 0 && program.module(CORE_MODULE).is_some());

    if arguments.modules {
        out!("{}", list_modules(&sources, &program, supplied > 0));
    }
    let of = |severity: Severity| {
        diagnostics
            .as_slice()
            .iter()
            .filter(|diagnostic| diagnostic.severity == severity)
            .count()
    };
    let (errors, warnings) = (of(Severity::Error), of(Severity::Warning));
    // A warning does not reject the source (ERR-1): it is counted
    // after the errors, where there is one.
    // UNIT-14: an application is counted apart from the modules.
    let applications = program
        .modules
        .iter()
        .filter(|module| module.application)
        .count();
    let modules = count(
        program
            .modules
            .len()
            .saturating_sub(supplied_modules + applications),
        "module",
    );
    outln!(
        "checked {} in {}: {}{}",
        count(parsed.len().saturating_sub(supplied), "file"),
        match applications {
            0 => modules,
            applications => format!("{modules} and {}", count(applications, "application")),
        },
        match errors {
            0 => "no errors".to_string(),
            errors => count(errors, "error"),
        },
        match warnings {
            0 => String::new(),
            warnings => format!(", {}", count(warnings, "warning")),
        }
    );
    // TST-15: the rejection cases are counted apart; the errors their
    // annotations expect are counted and not shown.
    if passed + failed > 0 {
        outln!(
            "rejection cases: {passed} passed, {failed} failed; {} expected",
            count(expected.len(), "error")
        );
    }
    outln!(
        "modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run"
    );
    report(&sources, diagnostics)
}

impl DumpArgs {
    /// Parse and analyse the dump inputs, then report diagnostics after the dump.
    fn with_program(&self, dump: impl FnOnce(&Program, &mut Diagnostics)) -> ExitCode {
        let Parsed {
            sources,
            files: parsed,
            kept,
            mut diagnostics,
            ..
        } = match parse_program_as_written(&self.roots, self.limits.limits(), !self.production) {
            Ok(program) => program,
            Err(status) => return status,
        };
        let program = if self.production {
            hgl_analyser::analyse_production(&parsed, &kept, &mut diagnostics)
        } else {
            hgl_analyser::analyse_with(&parsed, &kept, &mut diagnostics)
        };
        dump(&program, &mut diagnostics);
        report(&sources, diagnostics)
    }
}

/// `hgl dump-typed-bodies`: reads the program as `hgl check` does and
/// prints [`hgl_analyser::dump_typed_bodies`] to standard output, the
/// diagnostics to standard error, and exits as `check` does.
fn dump_typed_bodies(arguments: &DumpArgs) -> ExitCode {
    let limits = arguments.limits.lowering.limits();
    arguments.with_program(|program, diagnostics| {
        // UNIT-14: a concrete instance uses the module indices of the
        // typed program that produced it, including in the dump.
        let dump = |view: &Program| {
            out!("{}", hgl_analyser::dump_typed_bodies(view));
            if !diagnostics.has_errors() {
                out!("{}", concrete_instances(view, &limits));
            }
        };
        if program.application_views.is_empty() {
            dump(program);
        } else {
            for view in &program.application_views {
                dump(view);
            }
        }
    })
}

/// `hgl dump-lowered`: reads the program as `hgl check` does, lowers it
/// under the command's limits (FN-17, CTRL-5), and prints
/// the lowered facts, graphs, nodes and value functions to
/// standard output, the diagnostics to standard error, and exits as
/// `check` does. A program with errors is not lowered, and one lowering
/// rejects (GEN-7) prints nothing.
fn dump_lowered(arguments: &DumpArgs) -> ExitCode {
    arguments.with_program(|program, diagnostics| {
        if !diagnostics.has_errors() {
            let limits = arguments.limits.lowering.limits();
            let lowered = Lowered::of(program, &limits, diagnostics);
            if !diagnostics.has_errors() {
                out!("{}", hgl_lower::print::lowered(&lowered));
                out!("{}", hgl_lower::print::graphs(&lowered, None));
                out!("{}", hgl_lower::print::nodes(&lowered, None));
                out!("{}", hgl_lower::print::functions(&lowered, None));
            }
        }
    })
}

/// `hgl dump-body-tree`: reads the program as `hgl check` does and
/// prints [`hgl_analyser::dump_body_tree`] to standard output and the
/// parser's diagnostics to standard error.
fn dump_body_tree(arguments: &BodyTreeArgs) -> ExitCode {
    let Parsed {
        sources,
        files: parsed,
        diagnostics,
        ..
    } = match parse_program_as_written(&arguments.roots, arguments.limits.limits(), true) {
        Ok(program) => program,
        Err(status) => return status,
    };
    out!("{}", hgl_analyser::dump_body_tree(&parsed, arguments.full));
    report(&sources, diagnostics)
}

/// Every concrete instance the monomorphisation pass makes under
/// `limits`, as lowering names them (GEN-2, GEN-8): by module, then
/// declaration, then the instance's name suffix, which is unique within
/// its declaration. Then any report the pass gave.
fn concrete_instances(program: &Program, limits: &hgl_lower::Limits) -> String {
    let mut reports = Diagnostics::new();
    let lowered = Lowered::of(program, limits, &mut reports);
    let instances = &lowered.instances;
    let mut out = String::new();
    for (module, declared) in program.modules.iter().enumerate() {
        let mut number = 0;
        for (declaration, written) in declared.declarations.iter().enumerate() {
            let mut found: Vec<_> = instances.declared(module, declaration).iter().collect();
            found.sort_by(|left, right| left.suffix.cmp(&right.suffix));
            for instance in found {
                out.push_str(&hgl_analyser::dump_owner(
                    program,
                    module,
                    &format!("concrete {number}"),
                    &written.name,
                    written.at,
                ));
                let key = (
                    (module, declaration),
                    &instance.suffix,
                    instance.materialized,
                    instance.pack_use,
                );
                out.push_str(&hgl_analyser::dump_payload(
                    "declaration/suffix/materialized/pack_use",
                    &key,
                ));
                out.push_str(&hgl_analyser::dump_payload(
                    "signature",
                    &instance.signature,
                ));
                out.push_str(&hgl_analyser::dump_payload("body", &instance.body));
                number += 1;
            }
        }
    }
    if !reports.as_slice().is_empty() {
        out.push_str(&hgl_analyser::dump_payload(
            "monomorphise reports",
            &reports.as_slice(),
        ));
    }
    out
}

/// A program accepted for a target, as `hgl emit` and `hgl prepare` read
/// it.
struct Accepted {
    program: Program,
    sources: SourceMap,
    trees: SourceTrees,
    /// The warnings of the check.
    diagnostics: Diagnostics,
}

/// Reads and checks a program to write something of it. Where it is
/// rejected, the reasons and `nothing written` have been printed, and the
/// exit status is returned. The checks of `denied` reject it too.
fn accepted(roots: &[SourcePath], limits: Limits, denied: &[Denied]) -> Result<Accepted, ExitCode> {
    let Parsed {
        sources,
        files: parsed,
        kept,
        diagnostics: front_end,
        example_diagnostics,
        trees,
        ..
    } = parse_program_examples_apart(roots, limits)?;
    // TST-13: rejection owners are not written (#1940), and each case is
    // checked with the documentation examples, which are not written
    // either, and do not reject what is (SDOC-6, SDOC-9).
    let CheckedProgram {
        program,
        mut diagnostics,
        ..
    } = checked::check(
        &sources,
        &parsed,
        &kept,
        &front_end,
        &example_diagnostics,
        Analysis::TestsWithoutExamples,
    );
    denied::check(&program, denied, &mut diagnostics);
    if diagnostics.has_errors() {
        outln!("nothing written: the program is rejected");
        return Err(report(&sources, diagnostics));
    }
    Ok(Accepted {
        program,
        sources,
        trees,
        diagnostics,
    })
}

/// `hgl emit`: checks the program, and writes it for the target when
/// it is accepted and the target can write all of it. Nothing is
/// written otherwise: half a program is of no use to run.
fn emit(arguments: &EmitArgs) -> ExitCode {
    match accepted(
        &arguments.project.roots,
        arguments.limits.limits(),
        &arguments.deny.denied,
    ) {
        Ok(Accepted {
            program,
            sources,
            trees,
            diagnostics,
        }) => {
            arguments
                .target
                .driver()
                .emit(&program, &sources, &trees, diagnostics, &arguments.out)
        }
        Err(status) => status,
    }
}

/// `hgl prepare`: checks the project, and has the target write what the
/// author of its native value functions implements (NATIVE-7).
fn prepare(arguments: &PrepareArgs) -> ExitCode {
    let driver = arguments.target.driver();
    if let Err(status) = driver.check_prepare() {
        return status;
    }
    let project = arguments
        .project
        .prepared()
        .expect("`resolve` refuses to prepare without a manifest");
    match accepted(&arguments.project.roots, arguments.limits.limits(), &[]) {
        Ok(Accepted {
            program,
            sources,
            trees,
            diagnostics,
        }) => driver.prepare(&program, &sources, &trees, &project, diagnostics),
        Err(status) => status,
    }
}

/// `hgl test`: checks the cases of a program and prints the outcome of
/// each (TST-15).
///
/// ```text
/// passed   rejection   cases/rolling.hgl:4 fn invalid
/// FAILED   rejection   examples.rejection::bad_default
///     expected type/rolling_window.size_kind on line 9 of cases/rolling.hgl: not reported
/// passed   executable  examples.rejection::survives
/// FAILED   executable  examples.rejection::wrong
///     cases/rolling.hgl:31:5: the assertion does not hold
/// not run  executable  examples.rejection::later
///     cases/rolling.hgl:40:18: the <target> target does not write a temporal value of `set<list<bool>>` yet
/// rejection cases: 1 passed, 1 failed
/// executable cases: 1 passed, 1 failed, 1 not run
/// ```
///
/// A rejection case is a declaration, import or test marked with
/// `# expect-error` annotations (TST-12). An executable case is a named
/// test. It is run on the target `--target` names, and listed as not
/// run when none is named:
///
/// ```text
/// not run  executable  examples.rejection::survives
/// executable cases: 1 not run: no target was given to run a test on
/// ```
fn test(arguments: TestArgs) -> ExitCode {
    let (paths, source_files) =
        match test_paths::sources(&arguments.project.roots, &arguments.test_paths) {
            Ok(Some(selected)) => (Some(selected.paths), Some(selected.names)),
            Ok(None) => (None, None),
            Err(status) => return status,
        };
    let selection = Selection {
        tests: arguments.tests,
        rejections_only: arguments.rejections_only,
        integration: arguments.integration,
        integration_only: arguments.integration_only,
        source_files,
    };
    if let Some(target) = arguments.target {
        let request = TargetTestArgs {
            optimisation: arguments
                .native
                .optimisation(arguments.debug_build.is_some(), Optimisation::None),
            roots: arguments.project.roots,
            debug_build: arguments.debug_build,
            keep: arguments.keep,
            record: arguments.record,
            results_json: arguments.results_json,
            limits: arguments.limits.into(),
            denied: arguments.deny.denied,
            jobs: arguments.native.jobs,
            no_pch: arguments.native.no_pch,
        };
        return target.driver().test(&request, &selection, paths.as_deref());
    }
    let parsed = match paths {
        Some(paths) => ProgramSources::read_paths(&paths)
            .and_then(|inputs| parse_sources(&inputs, arguments.limits.limits(), None, true)),
        None => parse_program(&arguments.project.roots, arguments.limits.limits(), true),
    };
    let Parsed {
        sources,
        files,
        kept,
        diagnostics,
        ..
    } = match parsed {
        Ok(program) => program,
        Err(status) => return status,
    };
    // No target was named, so no case is run.
    let hgl_runner::PreparedRun {
        report, program, ..
    } = hgl_runner::prepare(
        &sources,
        &files,
        &kept,
        &diagnostics,
        &selection,
        &arguments.deny.denied,
    );
    // ERR-10, MESH-10: lowering has warnings too. `hgl check` rejects a run
    // that fails admission; here no case is run.
    if let Some(program) = &program {
        let warnings = hgl_driver::report::Warnings::checked_under(
            &sources,
            program,
            &report.surviving,
            &arguments.limits.lowering.limits(),
        );
        if let Err(status) = warnings.show() {
            return status;
        }
    }
    if selection.source_files.is_some() && report.cases.is_empty() && !report.prevented() {
        return print_empty_test_selection(true, arguments.results_json.as_deref());
    }
    print_report(&sources, &report, arguments.results_json.as_deref())
}

/// The modules of a program as text, for `hgl check --modules`:
///
/// ```text
/// module pricing
///   file src/pricing.hgl
///   file src/curves.hgl part curves
///   use lib::{shared}
///   export temporal function price(quote: Quote, const depth: i64 = ...) -> f64
///   test struct Fixture
///   test smoke
/// ```
///
/// A declaration is listed as what it is and its name, with `export`
/// before one that is exported and `test` before one declared in a test
/// context. A function, operator or native function has its signature
/// after its name, with each type as the analyser read it: `_` is a type
/// that is not known. A named test is listed as `test` and its name.
fn list_modules(sources: &SourceMap, program: &Program, core_supplied: bool) -> String {
    let mut out = String::new();
    for module in &program.modules {
        // Core's module is listed when the program brings it, and not
        // when the compiler supplied it.
        if core_supplied && module.path == CORE_MODULE {
            continue;
        }
        // UNIT-14: an application is a unit of its own, headed by its
        // own word.
        let unit = if module.application {
            "application"
        } else {
            "module"
        };
        out.push_str(&format!("{unit} {}\n", module.path));
        for file in &module.files {
            let name = sources.file(file.file).name();
            match &file.part {
                Some(part) => out.push_str(&format!("  file {name} part {part}\n")),
                None => out.push_str(&format!("  file {name}\n")),
            }
        }
        for import in module.files.iter().flat_map(|file| &file.imports) {
            match import.kind {
                ImportKind::Selective => {
                    out.push_str(&format!("  use {}::{{{}}}\n", import.from, import.name));
                }
                ImportKind::Alias => {
                    out.push_str(&format!("  use {} as {}\n", import.from, import.name));
                }
            }
        }
        // `zip` pairs each declaration with what was read of its types.
        for (declaration, detail) in module.declarations.iter().zip(&module.details) {
            let export = if declaration.exported { "export " } else { "" };
            let test = if declaration.test_only { "test " } else { "" };
            out.push_str(&format!(
                "  {export}{test}{} {}",
                declaration.kind.describe(),
                declaration.name
            ));
            if let Detail::Callable(signature) = detail {
                out.push_str(&signature.to_string());
            }
            // An implementation says which module's operator it found.
            if let Some((_, Some(operator))) = declaration.kind.candidate() {
                out.push_str(&format!(" of {}", program.modules[operator.module].path));
            }
            out.push('\n');
        }
        for test in &module.tests {
            out.push_str(&format!("  test {}\n", test.name));
        }
    }
    out
}

/// The value of a literal token as text, or `None` for other tokens and for
/// literals that have no value (those are reported as diagnostics instead).
fn literal_value(token: &Token, text: &str) -> Option<String> {
    if token.malformed {
        return None;
    }
    match token.kind {
        // `.ok()?` gives the value on success and returns `None` from this
        // function on failure.
        TokenKind::Int => Some(literal::decode_integer(text).ok()?.to_string()),
        TokenKind::Float => Some(format!("{:?}", literal::decode_float(text).ok()?)),
        TokenKind::Str => Some(format!("{:?}", literal::decode_string(text).ok()?)),
        TokenKind::Duration => Some(format!("{} us", literal::decode_duration(text).ok()?)),
        // LEX-28: the counts a tenor denotes.
        TokenKind::Tenor => Some(match literal::decode_tenor(text).ok()? {
            literal::Tenor::Moves { months, days } => format!("{months} months, {days} days"),
            literal::Tenor::BusinessDays(count) => format!("{count} business days"),
        }),
        TokenKind::Temporal => Some(temporal_value(&literal::decode_temporal(text).ok()?)),
        _ => None,
    }
}

/// The fields of a temporal literal, for example
/// `date 2026-09-03, time 09:30:00.000000, offset +01:00, zone Europe/London`.
fn temporal_value(value: &literal::TemporalLiteral<'_>) -> String {
    let mut fields = Vec::new();
    if let Some(date) = value.date {
        fields.push(format!(
            "date {:04}-{:02}-{:02}",
            date.year, date.month, date.day
        ));
    }
    if let Some(time) = value.time {
        fields.push(format!(
            "time {:02}:{:02}:{:02}.{:06}",
            time.hour, time.minute, time.second, time.microsecond
        ));
    }
    if let Some(offset) = value.offset {
        let sign = if offset.minutes < 0 { '-' } else { '+' };
        let minutes = offset.minutes.abs();
        fields.push(format!(
            "offset {sign}{:02}:{:02}",
            minutes / 60,
            minutes % 60
        ));
    }
    if let Some(zone) = value.zone {
        fields.push(format!("zone {zone}"));
    }
    fields.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the command line `arguments` is refused or answered with,
    /// where it is not accepted.
    fn refusal(arguments: &[&str]) -> Option<String> {
        Cli::try_parse_from(arguments)
            .err()
            .map(|error| error.to_string())
    }

    /// The limits of lowering that `arguments` give their command.
    fn lowering_limits(arguments: &[&str]) -> [usize; 5] {
        let limits = match Cli::try_parse_from(arguments).unwrap().command {
            Command::Check(args) => args.limits,
            Command::Test(args) => args.limits,
            Command::Build(args) => args.limits,
            Command::Run(args) => args.limits,
            Command::DumpTypedBodies(args) | Command::DumpLowered(args) => args.limits,
            _ => unreachable!(),
        };
        let given = TargetLimitArgs::from(limits).lowering;
        let callable = given.callable;
        [
            callable.size,
            callable.total,
            callable.depth,
            callable.growth,
            given.returning_passes,
        ]
    }

    /// FN-17, CTRL-5: each command that gives lowering its limits has an
    /// option for each, with lowering's default, and no other command has one.
    #[test]
    fn a_command_that_lowers_has_the_limits_of_lowering() {
        const OPTIONS: [&str; 5] = [
            "--instance-size-limit=7",
            "--instance-total-limit=7",
            "--instance-depth-limit=7",
            "--instance-growth-limit=7",
            "--returning-passes-limit=7",
        ];
        let usual = [200_000, 2_000_000, 512, 64, 128];
        for command in [
            "check",
            "test",
            "build",
            "run",
            "dump-typed-bodies",
            "dump-lowered",
        ] {
            assert_eq!(lowering_limits(&["hgl", command, "."]), usual, "{command}");
            for (place, option) in OPTIONS.into_iter().enumerate() {
                let mut expected = usual;
                expected[place] = 7;
                let given = lowering_limits(&["hgl", command, ".", option]);
                assert_eq!(given, expected, "{command} {option}");
            }
        }
        for line in [
            &["hgl", "tree", "m.hgl"][..],
            &["hgl", "dump-body-tree", "."],
            &["hgl", "emit", ".", "--out", "."],
        ] {
            assert_eq!(refusal(line), None, "{line:?}");
            for option in OPTIONS {
                let said = refusal(&[line, &[option]].concat()).unwrap();
                assert!(said.contains("unexpected argument"), "{said}");
            }
        }
    }

    /// FN-17, CTRL-5: a command for a target refuses a limit that its driver
    /// would not use, and takes one that is the default.
    #[test]
    fn a_target_refuses_other_limits_of_lowering() {
        let target = Target::default().to_possible_value().unwrap();
        let on_target = ["hgl", "test", ".", "--target", target.get_name()];
        for (line, takes) in [
            (&["hgl", "build", "."][..], false),
            (&["hgl", "run", "."][..], false),
            (&on_target[..], false),
            (&["hgl", "test", "."][..], true),
            (&["hgl", "check", "."][..], true),
            (&["hgl", "dump-lowered", "."][..], true),
        ] {
            for (option, accepted) in [
                ("--instance-size-limit=200000", true),
                ("--instance-size-limit=7", takes),
                ("--returning-passes-limit=7", takes),
            ] {
                let given = [line, &[option]].concat();
                let command = Cli::try_parse_from(&given).unwrap().command;
                let checked = command.check_lowering_limits();
                assert_eq!(checked.is_ok(), accepted, "{given:?}");
            }
        }
    }

    /// FN-17, CTRL-5: a limit raised past its default is given more stack,
    /// and a lower one takes none away.
    #[test]
    fn a_raised_limit_of_lowering_has_its_stack() {
        let stack = |option: &str| {
            let line = ["hgl", "check", ".", option];
            match Cli::try_parse_from(line).unwrap().command {
                Command::Check(args) => args.limits.stack(),
                _ => unreachable!(),
            }
        };
        let usual = analysis_stack(Limits::DEFAULT);
        assert_eq!(stack("--returning-passes-limit=1"), usual);
        assert_eq!(stack("--instance-size-limit=400000"), usual);
        assert!(stack("--returning-passes-limit=256") >= 2 * usual);
        assert!(stack("--instance-depth-limit=1024") >= 2 * usual);
        let most = format!("--returning-passes-limit={}", usize::MAX);
        assert_eq!(stack(&most), usize::MAX);
    }

    #[test]
    fn skipping_the_precompiled_header_is_opt_in() {
        use clap::{CommandFactory, FromArgMatches};

        for name in ["build", "test", "run"] {
            for no_pch in [false, true] {
                // Ignore an inherited gate setting without changing the process environment.
                let cli = Cli::command().mut_subcommand(name, |command| {
                    command.mut_arg("no_pch", |arg| {
                        assert_eq!(arg.get_env(), Some(std::ffi::OsStr::new("HGL_NO_PCH")));
                        arg.env(None::<&str>)
                    })
                });
                let args = ["hgl", name]
                    .into_iter()
                    .chain(no_pch.then_some("--no-pch"));
                let matches = cli.try_get_matches_from(args).unwrap();
                let native = match Cli::from_arg_matches(&matches).unwrap().command {
                    Command::Build(args) => args.native,
                    Command::Test(args) => args.native,
                    Command::Run(args) => args.native,
                    _ => unreachable!(),
                };
                assert_eq!(native.no_pch, no_pch);
            }
        }
        assert!(refusal(&["hgl", "emit", "--out", ".", "--no-pch"]).is_some());
    }

    #[test]
    fn optimisation_levels_and_debug_requirements() {
        let target = Target::default().to_possible_value().unwrap();
        for name in ["build", "run", "test"] {
            let help = refusal(&["hgl", name, "--help"]).unwrap();
            assert!(help.contains("--optimise <LEVEL>"), "{help}");
            assert!(help.contains("none, normal, full"), "{help}");
            assert!(refusal(&["hgl", name, "--optimise", "fast"]).is_some());

            let mut line = vec!["hgl", name, "--target", target.get_name()];
            if name == "build" {
                line.push("--debug");
            } else {
                line.extend(["--debug-build", "debug"]);
            }
            for (level, accepted) in [("none", true), ("normal", false), ("full", false)] {
                let args = line.iter().copied().chain(["--optimise", level]);
                let command = Cli::try_parse_from(args).unwrap().command;
                assert_eq!(command.check_optimisation().is_ok(), accepted);
            }
        }
        let command = Cli::try_parse_from(["hgl", "test", "--optimise", "none"])
            .unwrap()
            .command;
        assert_eq!(command.check_optimisation(), Err(ExitCode::from(2)));
    }

    #[test]
    fn jobs_is_an_option_of_each_command_that_can_build_cpp() {
        let spellings: [&[&str]; 4] = [&["-j", "3"], &["-j3"], &["--jobs", "3"], &["--jobs=3"]];
        for command in ["build", "run", "test"] {
            for spelling in spellings {
                let line = [&["hgl", command], spelling].concat();
                assert_eq!(refusal(&line), None, "{line:?}");
            }
            let help = refusal(&["hgl", command, "--help"]).unwrap();
            assert!(help.contains("-j, --jobs <N>"), "{help}");
        }
        for command in ["check", "emit", "prepare", "doc", "fetch"] {
            let said = refusal(&["hgl", command, "-j", "3"]).unwrap();
            assert!(said.contains("unexpected argument '-j'"), "{said}");
        }
    }

    #[test]
    fn a_number_of_jobs_is_a_whole_number_from_one() {
        for command in ["build", "run", "test"] {
            for value in ["0", "four", "-1", "1.5", ""] {
                let option = format!("--jobs={value}");
                let said = refusal(&["hgl", command, &option]).unwrap();
                assert!(said.contains("expected a whole number from 1"), "{said}");
            }
        }
    }
}
