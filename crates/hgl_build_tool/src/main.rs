//! Build-time commands for core conformance, release verification and packaging.

use std::error::Error;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Output};

use clap::{Parser, Subcommand, ValueEnum};
use hgl_source_checks::file_length;

mod accepted;
mod analyser_layers;
mod conformance;
mod core_gate;
mod core_target;
#[cfg(all(test, unix))]
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[cfg(unix)]
mod includes;
mod judge;
mod launch;
mod list_checks;
mod packed;
mod pr_steps;
mod records;
mod release;
// `words` is for `hgl explain` and the tests of `hgl_cli`.
#[allow(dead_code)]
#[path = "../../hgl_cli/tests/common/rule_head.rs"]
mod rule_head;
mod rule_heads;
#[cfg(unix)]
mod run_output;
#[cfg(unix)]
mod test_pack;
mod unique;
#[cfg(unix)]
mod workspace;

use core_target::CoreTarget;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, ValueEnum)]
enum Target {
    #[value(name = "aarch64-apple-darwin")]
    Macos,
    #[value(name = "x86_64-unknown-linux-gnu")]
    Linux,
}

impl Target {
    fn triple(self) -> &'static str {
        match self {
            Self::Macos => "aarch64-apple-darwin",
            Self::Linux => "x86_64-unknown-linux-gnu",
        }
    }
}

#[derive(Parser)]
#[command(about = "Run the HGL workspace's build and release checks")]
struct Arguments {
    #[command(subcommand)]
    mode: Mode,
}

#[derive(Subcommand)]
enum Mode {
    /// Generate the native gate paths and any active pull-request pack steps.
    GeneratePrSteps,
    /// Run the workspace harnesses listed by Cargo on standard input, then doctests.
    #[cfg(unix)]
    TestWorkspace {
        #[arg(last = true)]
        cargo_options: Vec<OsString>,
    },
    /// Build Cargo test programs and archive them with their tracked sources.
    #[cfg(unix)]
    PackTests {
        archive: PathBuf,
        /// Select the programs used by the pull-request checks.
        #[arg(long)]
        pull_request: bool,
        #[arg(last = true)]
        cargo_options: Vec<OsString>,
    },
    /// Relocate an unpacked test archive and run a command from it.
    #[cfg(unix)]
    Packed {
        /// Accept a reduced archive for a pull-request check.
        #[arg(long)]
        pull_request: bool,
        #[command(subcommand)]
        command: test_pack::PackCommand,
    },
    /// Compile one generated unit in a packed gate.
    #[cfg(unix)]
    #[command(hide = true)]
    PackedCompile {
        #[arg(last = true, required = true)]
        command: Vec<OsString>,
    },
    /// Compare a packed gate with the preceding group’s saved step logs.
    #[cfg(unix)]
    ComparePackedObjects {
        previous: PathBuf,
        current: PathBuf,
        /// Include keys requested by the other gate in the preceding group.
        #[arg(long)]
        other_gate: Option<PathBuf>,
    },
    /// Run a selection of SDK and Core checks in a relocated pack.
    PackedSdk { suite: packed::Suite },
    /// Check each selected native case and both of its output streams.
    #[cfg(unix)]
    CheckRunOutput(run_output::Options),
    /// Check accepted Markdown examples against a scope and diagnostics manifest.
    CheckSpecAccepted {
        chapters: PathBuf,
        manifest: PathBuf,
        #[arg(long)]
        core_dir: PathBuf,
        #[arg(long, default_value = "hgl")]
        hgl: PathBuf,
    },
    /// Validate case metadata and pack placement against chapter rules.
    CheckConformance {
        /// Root against which the layout paths are resolved.
        root: PathBuf,
        /// TOML describing source roots, suite modules and chapter directories.
        layout: PathBuf,
        /// Write the derived JSON map here, or to stdout for "-".
        #[arg(long, conflicts_with = "check_map")]
        map: Option<PathBuf>,
        /// Compare an existing JSON map with the derived map.
        #[arg(long)]
        check_map: Option<PathBuf>,
    },
    /// Check raw Markdown rule heads, including those hidden in code.
    CheckRuleHeads {
        /// Only descend into this subdirectory of each repository.
        #[arg(long)]
        nested_dir: PathBuf,
        /// Markdown files or directories to check together.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Run the pinned core's suite roots, each alone, and compare them with the recorded gaps.
    CheckCore {
        hgl: PathBuf,
        core: PathBuf,
        #[arg(long, value_enum, default_value = "hgraph")]
        target: CoreTarget,
        #[arg(long)]
        write_list: bool,
        /// Check a single packed suite without regenerating the shared list.
        #[arg(long, hide = true, conflicts_with = "write_list")]
        only_suite: Option<String>,
        /// Keep what each run of a test published, a file for each suite.
        #[arg(long, value_name = "DIR")]
        record: Option<PathBuf>,
    },
    /// Compare what each run of a test published in two records of `hgl test
    /// --record`.
    ///
    /// Exits 0 when at least one test ran on both sides and there are no
    /// unresolved differences, 1 when the comparison fails, and 2 for
    /// unreadable or invalid input.
    CompareRecords {
        left: PathBuf,
        right: PathBuf,
        /// The differences that are right, each with its reason.
        #[arg(long, value_name = "FILE")]
        accepted: Option<PathBuf>,
    },
    /// Run the conformance pack on a target and hold its records to the
    /// expected ones.
    ///
    /// Exits 0 when every case passes as expected or is listed as pending, 1
    /// when one does not, and 2 for unreadable or invalid input.
    Judge(judge::command::Options),
    /// Run each check of a hand-kept count or list that is not in
    /// `cargo test -p hgl_source_checks`, which has those that only read source (#2694).
    CheckLists {
        /// Only the checks of the lists that follow the spec pins.
        #[arg(long, conflicts_with = "no_pins")]
        pins: bool,
        /// Not the checks of the lists that follow the spec pins.
        #[arg(long)]
        no_pins: bool,
        /// Without either: compare the analyser's layer table and release
        /// notes with the merge base, and run the pins' checks when `spec/`
        /// or a list or test helper named by check-lists-pins differs.
        #[arg(long, default_value = "origin/main")]
        base: String,
        /// Run the test programs built into this directory, without Cargo.
        #[arg(long, conflicts_with = "cargo_options")]
        programs: Option<PathBuf>,
        /// Further options of `cargo test`, after `--`.
        #[arg(last = true)]
        cargo_options: Vec<OsString>,
    },
    /// Run list checks from sources without Git, skipping pins and base comparison.
    CheckSourceLists {
        /// Print the available check names and exit.
        #[arg(long, conflicts_with = "names")]
        list: bool,
        /// Exact test names. Omit to run all source checks.
        #[arg(value_name = "NAME")]
        names: Vec<String>,
    },
    /// Verify every Rust file under `crates/` stays within its line limit: one for
    /// source files, one for files under a `tests` directory.
    CheckFileLength {
        #[arg(long, default_value = "crates")]
        root: PathBuf,
        #[arg(long, default_value_t = file_length::LIMITS[0])]
        max_source_lines: usize,
        #[arg(long, default_value_t = file_length::LIMITS[1])]
        max_test_lines: usize,
    },
    /// Hold the analyser's layer table to the base's: its totals may only fall (#1957).
    CheckAnalyserLayers {
        /// The base's `layers.toml`, which the change is compared with.
        #[arg(long)]
        base: PathBuf,
        #[arg(long, default_value = "crates/hgl_analyser/layers.toml")]
        table: PathBuf,
    },
    /// Print the workspace version.
    Version,
    /// Hash the release target's native build recipe and toolchain.
    NativeKey {
        #[arg(long, value_enum, default_value = "aarch64-apple-darwin")]
        target: Target,
    },
    /// Restore the native libraries and notices from a verified cache.
    CopyNative {
        source: PathBuf,
        destination: PathBuf,
        #[arg(long)]
        debug: Option<PathBuf>,
    },
    /// Publish a verified native cache atomically.
    SaveNative {
        source: PathBuf,
        destination: PathBuf,
        #[arg(long)]
        debug: Option<PathBuf>,
    },
    /// Find live artifacts from a verified push to main.
    FindVerifiedRun {
        repository: String,
        commit: String,
        current_run: String,
    },
    /// Collect the Rust toolchain and compiler dependencies' license notices.
    Licenses {
        destination: PathBuf,
        #[arg(long, value_enum, default_value = "aarch64-apple-darwin")]
        target: Target,
    },
    /// Check a release's layout, architecture, load paths and notices.
    Verify {
        bundle: PathBuf,
        #[arg(long, value_enum, default_value = "aarch64-apple-darwin")]
        target: Target,
        #[arg(long)]
        forbid: Vec<PathBuf>,
    },
    /// Verify debug libraries and their association with the release.
    VerifyDebug {
        tree: PathBuf,
        #[arg(long)]
        release: Option<PathBuf>,
        #[arg(long, value_enum, default_value = "aarch64-apple-darwin")]
        target: Target,
        #[arg(long)]
        forbid: Vec<PathBuf>,
    },
    /// Read a string field of a debugger launch description.
    LaunchField {
        description: PathBuf,
        keys: Vec<String>,
    },
    /// Print the described command, one argument per line.
    LaunchCommand { description: PathBuf },
    /// Run the debugger fixture's command outside the debugger.
    RunDescribed { description: PathBuf },
}

fn check_status(passed: bool) -> u8 {
    u8::from(!passed)
}

fn run(mode: Mode) -> Result<u8> {
    match mode {
        Mode::GeneratePrSteps => pr_steps::write()?,
        #[cfg(unix)]
        Mode::TestWorkspace { cargo_options } => return test_pack::cargo_workspace(&cargo_options),
        #[cfg(unix)]
        Mode::PackTests {
            archive,
            pull_request,
            cargo_options,
        } => test_pack::create(&archive, &cargo_options, pull_request)?,
        #[cfg(unix)]
        Mode::Packed {
            command,
            pull_request,
        } => return test_pack::run(command, pull_request),
        #[cfg(unix)]
        Mode::PackedCompile { command } => return packed::objects::compile(&command),
        #[cfg(unix)]
        Mode::ComparePackedObjects {
            previous,
            current,
            other_gate,
        } => {
            packed::objects::compare_logs(&previous, &current, other_gate.as_deref())?;
        }
        Mode::PackedSdk { suite } => return packed::sdk(suite, &std::env::current_dir()?, None),
        #[cfg(unix)]
        Mode::CheckRunOutput(options) => return options.check(),
        Mode::CheckSpecAccepted {
            chapters,
            manifest,
            core_dir,
            hgl,
        } => {
            return Ok(accepted::check(&chapters, &manifest, &core_dir, &hgl));
        }
        Mode::CheckConformance {
            root,
            layout,
            map,
            check_map,
        } => {
            return conformance::check(&root, &layout, map.as_deref(), check_map.as_deref());
        }
        Mode::CheckRuleHeads { nested_dir, paths } => {
            return Ok(rule_heads::check(&paths, &nested_dir));
        }
        Mode::CheckCore {
            hgl,
            core,
            target,
            write_list,
            only_suite,
            record,
        } => {
            return core_gate::check(
                &hgl,
                &core,
                target,
                write_list,
                record.as_deref(),
                only_suite.as_deref(),
            )
            .map(check_status);
        }
        Mode::CompareRecords {
            left,
            right,
            accepted,
        } => return records::check(&left, &right, accepted.as_deref()).map(check_status),
        Mode::Judge(options) => return options.check().map(check_status),
        Mode::CheckLists {
            pins,
            no_pins,
            base,
            programs,
            cargo_options,
        } => {
            let selection = match (pins, no_pins) {
                (true, _) => list_checks::Selection::Pins,
                (_, true) => list_checks::Selection::Static,
                _ => list_checks::Selection::Auto,
            };
            let source = match programs {
                Some(directory) => list_checks::Source::Built(directory),
                None => list_checks::Source::Cargo(cargo_options),
            };
            return list_checks::check(selection, &base, &source).map(check_status);
        }
        Mode::CheckSourceLists { list, names } => {
            return list_checks::check_sources(list, &names).map(check_status);
        }
        Mode::CheckFileLength {
            root,
            max_source_lines,
            max_test_lines,
        } => {
            let limits = [max_source_lines, max_test_lines];
            let [source, test] = file_length::check(&root, limits)?;
            return Ok(check_status(
                source <= max_source_lines && test <= max_test_lines,
            ));
        }
        Mode::CheckAnalyserLayers { base, table } => {
            return analyser_layers::check(&table, &base).map(check_status);
        }
        Mode::Version => println!("{}", release::version()?),
        Mode::NativeKey { target } => println!("{}", release::native_key(target)?),
        Mode::CopyNative {
            source,
            destination,
            debug,
        } => {
            release::copy_native(&source, &destination, debug.as_deref())?;
        }
        Mode::SaveNative {
            source,
            destination,
            debug,
        } => {
            release::save_native(&source, &destination, debug.as_deref())?;
        }
        Mode::FindVerifiedRun {
            repository,
            commit,
            current_run,
        } => {
            release::find_verified_run(&repository, &commit, &current_run)?;
        }
        Mode::Licenses {
            destination,
            target,
        } => release::licenses(&destination, target)?,
        Mode::Verify {
            bundle,
            target,
            forbid,
        } => release::verify(&bundle, &forbid, target)?,
        Mode::VerifyDebug {
            tree,
            release: bundle,
            target,
            forbid,
        } => {
            release::verify_debug(&tree, bundle.as_deref().unwrap_or(&tree), &forbid, target)?;
        }
        Mode::LaunchField { description, keys } => launch::field(&description, &keys)?,
        Mode::LaunchCommand { description } => launch::command(&description)?,
        Mode::RunDescribed { description } => launch::run(&description)?,
    }
    Ok(0)
}

fn main() -> ExitCode {
    let result = run(Arguments::parse().mode);
    #[cfg(unix)]
    if packed::children::stopped() {
        // The packed commands report cancellation as 128 + SIGTERM.
        return ExitCode::from(143);
    }
    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("hgl_build_tool: {error}");
            if error.is::<records::Unreadable>() {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn output(command: &mut Command) -> Result<Output> {
    let result = command.output().map_err(|error| {
        format!(
            "could not start {}: {error}",
            command.get_program().to_string_lossy()
        )
    })?;
    if result.status.success() {
        Ok(result)
    } else {
        Err(format!(
            "{}: {}\n{}",
            command.get_program().to_string_lossy(),
            result.status,
            String::from_utf8_lossy(&result.stderr),
        )
        .into())
    }
}

fn text(command: &mut Command) -> Result<String> {
    Ok(String::from_utf8(output(command)?.stdout)?)
}
