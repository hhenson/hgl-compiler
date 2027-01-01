//! The build of a workspace with Cargo: how it is started, what it says, and
//! what the user is told where it fails.

use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;

use hgl_driver::progress::{self, Phase};
use hgl_rust::runtime::OLDEST_RUST;
use hgl_rust::{PROGRAM, TARGET};
use serde_json::Value;

use crate::profile::Profile;

/// A successful build.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Built {
    /// The executable of the program's tests.
    pub(crate) executable: PathBuf,
    /// How many crates were compiled: none where nothing had changed.
    pub(crate) compiled: usize,
}

/// Builds the workspace in `directory`, with `jobs` at once where that is
/// given. `profile` is the one that the workspace's manifest has.
pub(crate) fn build(
    directory: &Path,
    jobs: Option<NonZeroUsize>,
    profile: Profile,
) -> Result<Built, String> {
    progress::begin(Phase::Compiling);
    let output = command(directory, jobs, profile)
        .output()
        .map_err(|error| not_started(&error))?;
    let said = Said::read(&output.stdout, &output.stderr);
    if !output.status.success() {
        // A Cargo that is too old may refuse the manifests before it looks at
        // `rust-version`, and then does not say which it is.
        let asked = Command::new("cargo")
            .arg("--version")
            .current_dir(directory)
            .output();
        let version = asked.map(|asked| String::from_utf8_lossy(&asked.stdout).into_owned());
        return Err(said.failure(&version.unwrap_or_default(), directory));
    }
    #[cfg(test)]
    assert!(
        said.problems.is_empty(),
        "Cargo output for {}: {}",
        directory.display(),
        said.problems.join("\n")
    );
    progress::units(said.compiled, Some(said.fresh));
    let compiled = said.compiled;
    said.executable
        .map(|executable| Built {
            executable,
            compiled,
        })
        .ok_or_else(|| "Cargo named no executable of the program's tests".to_string())
}

/// Cargo's option for a build directory that is the workspace's own `target`.
/// Without it a user's `CARGO_BUILD_BUILD_DIR`, or `build.build-dir` in a Cargo
/// configuration file, is one directory for every workspace, in which crates of
/// the same names are taken for each other (#3095). The option overrides
/// both. The path is relative to where Cargo is started, the workspace: in an
/// absolute one Cargo would read a `{` as the start of a variable.
pub(crate) const OWN_BUILD_DIRECTORY: [&str; 2] = ["--config", "build.build-dir='target'"];

/// `cargo build` of the workspace in `directory` with `profile`.
pub(crate) fn command(directory: &Path, jobs: Option<NonZeroUsize>, profile: Profile) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(directory)
        .args(["build", "--offline", "--quiet", "--color", "never"])
        // Each crate and each error as a line of JSON on standard output:
        // where the executable is depends on the user's configuration.
        .args(["--message-format", "json", "--target-dir"])
        .arg(directory.join("target"))
        .args(OWN_BUILD_DIRECTORY)
        // We run the executable here.
        .args(["--target", "host-tuple"])
        .args(profile.arguments())
        // The highest-priority flags mask Cargo's build and target flags.
        .env("CARGO_ENCODED_RUSTFLAGS", profile.flags());
    if let Some(jobs) = jobs {
        command.args(["--jobs", &jobs.to_string()]);
    }
    command
}

/// What Cargo said of a build.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    /// The executable of [`PROGRAM`].
    executable: Option<PathBuf>,
    /// The crates compiled, and those found up to date.
    pub(crate) compiled: usize,
    pub(crate) fresh: usize,
    /// The compiler's errors, as it prints them.
    errors: String,
    /// Whether one of them is the linker's, which is no fault of the code.
    linker: bool,
    /// What Cargo itself printed.
    printed: String,
    /// Output that should fail a successful generated-code test build.
    #[cfg(test)]
    pub(crate) problems: Vec<String>,
}

impl Said {
    /// Reads Cargo's standard output, a message a line, and its standard error.
    pub(crate) fn read(messages: &[u8], printed: &[u8]) -> Self {
        let messages = String::from_utf8_lossy(messages);
        let printed = String::from_utf8_lossy(printed);
        let mut said = Self {
            printed: printed.trim_end().to_string(),
            ..Self::default()
        };
        #[cfg(test)]
        {
            // Lossy decoding only allocates when the input is invalid UTF-8.
            if matches!(messages, std::borrow::Cow::Owned(_)) {
                said.problems.push("Cargo stdout is not UTF-8".into());
            }
            if matches!(printed, std::borrow::Cow::Owned(_)) {
                said.problems.push("Cargo stderr is not UTF-8".into());
            } else if !printed.is_empty() {
                said.problems
                    .push(format!("unexpected Cargo stderr: {printed}"));
            }
        }
        for line in messages.lines() {
            let message = match serde_json::from_str::<Value>(line) {
                Ok(message) => message,
                Err(_error) => {
                    #[cfg(test)]
                    said.problems
                        .push(format!("invalid Cargo message: {_error}: {line}"));
                    continue;
                }
            };
            match message["reason"].as_str() {
                Some("compiler-artifact") => {
                    let target = &message["target"];
                    let fresh = message["fresh"].as_bool();
                    let kinds = target["kind"].as_array();
                    let executable = message["executable"].as_str();
                    if let (Some(fresh), Some(_), Some(kinds), Some(path)) = (
                        fresh,
                        target["name"].as_str(),
                        kinds,
                        message.get("executable"),
                    ) && (path.is_null() || executable.is_some())
                        && !kinds.is_empty()
                        && kinds.iter().all(Value::is_string)
                    {
                        if fresh {
                            said.fresh += 1;
                        } else {
                            said.compiled += 1;
                        }
                        if target["name"] == PROGRAM
                            && kinds.iter().any(|kind| kind == "bin")
                            && let Some(executable) = executable
                        {
                            said.executable = Some(PathBuf::from(executable));
                        }
                    } else {
                        #[cfg(test)]
                        said.problems
                            .push(format!("invalid Cargo artifact: {line}"));
                    }
                }
                Some("compiler-message") => {
                    let diagnostic = &message["message"];
                    let text = diagnostic["message"].as_str();
                    let rendered = diagnostic["rendered"].as_str();
                    match diagnostic["level"].as_str() {
                        Some("error") => {
                            said.linker |= text.is_some_and(|text| {
                                text.starts_with("linker `") || text.starts_with("linking with `")
                            });
                            said.errors.push_str(rendered.unwrap_or_default());
                        }
                        #[cfg(test)]
                        Some("warning") if text.is_some() => {
                            said.problems
                                .push(rendered.or(text).unwrap_or(line).to_owned());
                        }
                        _ => {}
                    }
                    #[cfg(test)]
                    if diagnostic["level"].as_str().is_none() || text.is_none() {
                        said.problems
                            .push(format!("invalid compiler diagnostic: {line}"));
                    }
                }
                #[cfg(test)]
                Some("build-script-executed")
                    if message["package_id"].is_string()
                        && message["out_dir"].is_string()
                        && ["linked_libs", "linked_paths", "cfgs", "env"]
                            .iter()
                            .all(|field| message[*field].is_array()) => {}
                #[cfg(test)]
                Some("build-finished") if message["success"].is_boolean() => {}
                _ => {
                    #[cfg(test)]
                    said.problems
                        .push(format!("unexpected or incomplete Cargo message: {line}"));
                }
            }
        }
        said
    }

    /// Why the build in `directory` failed, for the user. `version` is what
    /// `cargo --version` prints.
    fn failure(&self, version: &str, directory: &Path) -> String {
        let old = refused_version(&self.printed).or_else(|| old_version(version));
        let directory = directory.display();
        let all = [self.errors.trim_end(), &self.printed]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(found) = old {
            format!(
                "the {TARGET} target builds with Rust {OLDEST_RUST} or later, and this is Rust \
                 {found}: update it, see https://rustup.rs"
            )
        } else if !self.errors.is_empty() && !self.linker {
            format!(
                "the Rust that hgl wrote does not compile, which is a fault of hgl and not of the \
                 program. It is in {directory}\n{all}"
            )
        } else {
            format!("Cargo could not build {directory}\n{all}")
        }
    }
}

/// Why Cargo was not started, for the user.
fn not_started(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        format!(
            "the {TARGET} target builds with Rust {OLDEST_RUST} or later, and there is no `cargo` \
             on the PATH: install Rust, see https://rustup.rs"
        )
    } else {
        format!("`cargo` could not be started: {error}")
    }
}

/// The compiler's version where Cargo refused it for a crate's `rust-version`:
/// `error: rustc 1.98.1 is not supported by the following packages:`.
fn refused_version(printed: &str) -> Option<&str> {
    printed.lines().find_map(|line| {
        let line = line.strip_prefix("error: rustc ")?;
        let (version, _) = line.split_once(" is not supported by the following package")?;
        Some(version)
    })
}

/// The version in `cargo 1.80.0 (376290515 2024-07-16)`, where it is older than
/// [`OLDEST_RUST`].
fn old_version(said: &str) -> Option<&str> {
    let version = said.strip_prefix("cargo ")?.split_whitespace().next()?;
    (numbers(version)? < numbers(OLDEST_RUST)?).then_some(version)
}

/// The numbers of a release, without what follows a `-`: `1.101.0-nightly`.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let release = version.split('-').next()?;
    release.split('.').map(|part| part.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use hgl_driver::target::Optimisation;

    use super::*;

    /// The first two rows of the issue's table, and an old Cargo that reads no
    /// such manifest: each from what is said, with no process started.
    #[test]
    fn a_missing_or_old_rust_is_named_with_the_oldest_one() {
        let missing = not_started(&io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(
            missing,
            format!(
                "the hgl-rust target builds with Rust {OLDEST_RUST} or later, and there is no \
                 `cargo` on the PATH: install Rust, see https://rustup.rs"
            )
        );
        let refused = "error: rustc 1.98.1 is not supported by the following packages:\n  \
                       hgl_engine@0.0.0 requires rustc 1.100.0\n";
        let unread = "error: failed to parse manifest at `/w/Cargo.toml`\n";
        for (printed, version, found) in [
            (refused, "cargo 1.98.1 (e8bbc3f6c 2026-09-08)\n", "1.98.1"),
            (unread, "cargo 1.80.0 (376290515 2024-07-16)\n", "1.80.0"),
        ] {
            assert_eq!(
                Said::read(b"", printed.as_bytes()).failure(version, Path::new("/w")),
                format!(
                    "the hgl-rust target builds with Rust {OLDEST_RUST} or later, and this is \
                     Rust {found}: update it, see https://rustup.rs"
                )
            );
        }
    }

    /// The third row: the errors are kept and the warnings are not.
    #[test]
    fn code_that_does_not_compile_is_a_fault_of_hgl() {
        let messages = r#"{"reason":"compiler-artifact","target":{"name":"hgl_engine","kind":["lib"]},"fresh":true,"executable":null}
{"reason":"compiler-message","message":{"level":"warning","message":"unused","rendered":"warning: unused\n"}}
{"reason":"compiler-message","message":{"level":"error","message":"mismatched types","rendered":"error[E0308]: mismatched types\n --> crates/a/src/lib.rs:3:5\n\n"}}
{"reason":"build-finished","success":false}
"#;
        let printed = "error: could not compile `a` (lib) due to 1 previous error\n";
        let said = Said::read(messages.as_bytes(), printed.as_bytes());
        assert_eq!((said.fresh, said.compiled), (1, 0));
        let current = format!("cargo {OLDEST_RUST} (0 2026-12-01)");
        assert_eq!(
            said.failure(&current, Path::new("/w")),
            "the Rust that hgl wrote does not compile, which is a fault of hgl and not of the \
             program. It is in /w\n\
             error[E0308]: mismatched types\n --> crates/a/src/lib.rs:3:5\n\
             error: could not compile `a` (lib) due to 1 previous error"
        );
    }

    #[test]
    fn generated_builds_reject_warnings_and_unreadable_output() {
        let finished = br#"{"reason":"build-finished","success":true}"#;
        assert!(Said::read(finished, b"").problems.is_empty());
        let warning = br#"{"reason":"compiler-message","message":{"level":"warning","message":"injected warning","rendered":"warning: injected warning"}}"#;
        assert_eq!(
            Said::read(warning, b"").problems,
            ["warning: injected warning"]
        );
        for (stdout, stderr, reason) in [
            (
                finished.as_slice(),
                b"unexpected".as_slice(),
                "unexpected Cargo stderr",
            ),
            (
                b"not JSON".as_slice(),
                b"".as_slice(),
                "invalid Cargo message",
            ),
            (
                b"\xff".as_slice(),
                b"".as_slice(),
                "Cargo stdout is not UTF-8",
            ),
            (
                finished.as_slice(),
                b"\xff".as_slice(),
                "Cargo stderr is not UTF-8",
            ),
        ] {
            let error = Said::read(stdout, stderr).problems.join("\n");
            assert!(error.contains(reason), "{error}");
        }
        for (incomplete, expected) in [
            (
                r#"{"reason":"compiler-artifact"}"#,
                "invalid Cargo artifact",
            ),
            (r#"{"reason":"build-finished"}"#, "incomplete Cargo message"),
            (
                r#"{"reason":"build-script-executed"}"#,
                "incomplete Cargo message",
            ),
            (
                r#"{"reason":"compiler-message","message":{"level":"note"}}"#,
                "invalid compiler diagnostic",
            ),
        ] {
            let finished = std::str::from_utf8(finished).unwrap();
            let output = format!("{incomplete}\n{finished}");
            let said = Said::read(output.as_bytes(), b"");
            assert_eq!((said.compiled, said.fresh), (0, 0));
            assert_eq!(said.problems.len(), 1);
            assert!(said.problems[0].contains(expected), "{:?}", said.problems);
        }
    }

    /// Anything else is Cargo's to say: a host with no linker, or a rustup with
    /// no toolchain.
    #[test]
    fn another_failure_is_not_blamed_on_hgl() {
        let linker = r#"{"reason":"compiler-message","message":{"level":"error","message":"linker `cc` not found","rendered":"error: linker `cc` not found\n"}}"#;
        assert_eq!(
            Said::read(linker.as_bytes(), b"").failure("", Path::new("/w")),
            "Cargo could not build /w\nerror: linker `cc` not found"
        );
        let toolchain = "error: rustup could not choose a version of cargo to run\n";
        assert_eq!(
            Said::read(b"", toolchain.as_bytes()).failure("", Path::new("/w")),
            format!("Cargo could not build /w\n{}", toolchain.trim_end())
        );
    }

    #[test]
    fn a_newer_rust_is_not_old() {
        assert_eq!(old_version(&format!("cargo {OLDEST_RUST}")), None);
        assert_eq!(old_version("cargo 1.101.0-nightly (a 2026-12-20)"), None);
        assert_eq!(old_version("cargo 2.0.0"), None);
        assert_eq!(old_version(""), None);
    }

    /// The user's flags for their own crates do not reach the engine, and the
    /// number of jobs does reach Cargo.
    #[test]
    fn cargo_is_started_offline_with_the_jobs_and_without_the_users_flags() {
        let dev = "-Coverflow-checks=on\x1f-Cdebug-assertions=on";
        let release = "-Coverflow-checks=on\x1f-Cdebug-assertions=off\x1f-Copt-level=3\x1f\
                       -Ccodegen-units=1";
        for (optimisation, name, settings, flags) in [
            (
                Optimisation::None,
                "dev",
                ["opt-level=0", "lto=false", "debug-assertions=true"],
                dev,
            ),
            (
                Optimisation::Normal,
                "dev",
                ["opt-level=2", "lto=false", "debug-assertions=true"],
                dev,
            ),
            (
                Optimisation::Full,
                "release",
                ["opt-level=3", "lto=true", "debug-assertions=false"],
                release,
            ),
        ] {
            let profile = Profile::of(optimisation);
            let command = command(Path::new("/w"), NonZeroUsize::new(3), profile);
            let arguments: Vec<_> = command.get_args().map(|part| part.to_str()).collect();
            let arguments: Vec<_> = arguments.into_iter().flatten().collect();
            assert_eq!(arguments[..2], ["build", "--offline"]);
            assert_eq!(arguments[arguments.len() - 2..], ["--jobs", "3"]);
            for expected in [
                OWN_BUILD_DIRECTORY,
                ["--target", "host-tuple"],
                ["--profile", name],
            ] {
                assert!(
                    arguments.windows(2).any(|two| two == expected),
                    "{expected:?}"
                );
            }
            let shared = ["panic=\"unwind\"", "overflow-checks=true"];
            for setting in settings.into_iter().chain(shared) {
                let setting = format!("profile.{name}.{setting}");
                let expected = ["--config", setting.as_str()];
                assert!(
                    arguments.windows(2).any(|two| two == expected),
                    "{expected:?}"
                );
            }
            // Only the driver's own flags, which a package's settings cannot undo.
            assert!(command.get_envs().any(|(key, value)| {
                key == "CARGO_ENCODED_RUSTFLAGS" && value.is_some_and(|value| value == flags)
            }));
            assert_eq!(command.get_current_dir(), Some(Path::new("/w")));
        }
    }

    #[test]
    fn a_library_artifact_cannot_replace_the_program_executable() {
        let messages = r#"{"reason":"compiler-artifact","target":{"name":"hgl_program","kind":["bin"]},"fresh":false,"executable":"program"}
{"reason":"compiler-artifact","target":{"name":"hgl_program","kind":["lib"]},"fresh":false,"executable":null}
"#;
        let said = Said::read(messages.as_bytes(), b"");
        assert_eq!(said.executable, Some(PathBuf::from("program")));
        let library_only = messages
            .lines()
            .last()
            .unwrap()
            .replace("null", r#""library""#);
        assert_eq!(Said::read(library_only.as_bytes(), b"").executable, None);
    }

    /// Both the environment and ancestor configuration can set options
    /// that would stop the locally launched program from building or running,
    /// or take away its level or its checks.
    #[test]
    #[ignore = "needs Cargo, which builds a crate"]
    fn cargo_builds_for_the_host_with_unwinding_despite_ambient_settings() {
        let scratch = crate::tests::scratch();
        let directory = scratch.path().join("workspace");
        fs::create_dir_all(directory.join("src")).unwrap();
        fs::write(
            directory.join("Cargo.toml"),
            "[workspace]\n[package]\nname = \"hgl_program\"\nversion = \"0.0.0\"\n\
             edition = \"2024\"\n[dependencies]\nhgl_engine = { path = \"engine\" }\n",
        )
        .unwrap();
        fs::create_dir_all(directory.join("engine/src")).unwrap();
        fs::write(
            directory.join("engine/Cargo.toml"),
            "[package]\nname = \"hgl_engine\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        fs::write(
            directory.join("engine/src/lib.rs"),
            "#[inline(never)] pub fn add(left: u8, right: u8) -> u8 { left + right }\n\
             #[inline(never)] pub fn asserts() -> bool { cfg!(debug_assertions) }\n",
        )
        .unwrap();
        fs::write(
            directory.join("src/main.rs"),
            r#"#[cfg(not(panic = "unwind"))] compile_error!("unwinding required");
use std::{hint::black_box, panic::catch_unwind};
fn main() {
    let own = catch_unwind(|| black_box(255_u8) + black_box(1)).is_err();
    let engine = catch_unwind(|| hgl_engine::add(black_box(255), black_box(1))).is_err();
    print!("{own} {engine} {} {}", cfg!(debug_assertions), hgl_engine::asserts());
}
"#,
        )
        .unwrap();
        fs::create_dir(scratch.path().join(".cargo")).unwrap();
        let mut ambient = String::from(
            r#"[build]
target = "not-a-target"
rustflags = ["--invalid-build-flag"]

[target.'cfg(all())']
rustflags = ["--invalid-target-flag"]

[profile.dev]
panic = "abort"
opt-level = 1
overflow-checks = false
debug-assertions = false

[profile.release]
panic = "abort"
opt-level = 1
lto = "off"
overflow-checks = false
debug-assertions = true
"#,
        );
        // Cargo takes a package's own settings before the profile's. It may be
        // named with its version or without.
        for (name, asserts) in [("dev", false), ("release", true)] {
            for package in ["hgl_program@0.0.0", "hgl_engine"] {
                ambient.push_str(&format!(
                    "\n[profile.{name}.package.\"{package}\"]\ncodegen-units = 7\n\
                     overflow-checks = false\ndebug-assertions = {asserts}\n"
                ));
            }
        }
        fs::write(scratch.path().join(".cargo/config.toml"), ambient).unwrap();
        for (by_variable, optimisation, level) in [
            (false, Optimisation::None, "0"),
            (true, Optimisation::None, "0"),
            (false, Optimisation::Normal, "2"),
            (true, Optimisation::Normal, "2"),
            (false, Optimisation::Full, "3"),
            (true, Optimisation::Full, "3"),
        ] {
            let mut command = command(&directory, None, Profile::of(optimisation));
            if by_variable {
                command
                    .env("CARGO_BUILD_TARGET", "also-not-a-target")
                    .env("CARGO_BUILD_RUSTFLAGS", "--invalid-env-build-flag")
                    .env("RUSTFLAGS", "--invalid-env-flag");
                for (setting, value) in [
                    ("PANIC", "abort"),
                    ("OPT_LEVEL", "1"),
                    ("OVERFLOW_CHECKS", "false"),
                ] {
                    for name in ["DEV", "RELEASE"] {
                        command.env(format!("CARGO_PROFILE_{name}_{setting}"), value);
                    }
                }
                command
                    .env("CARGO_PROFILE_DEV_DEBUG_ASSERTIONS", "false")
                    .env("CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS", "true");
            }
            let output = command.output().unwrap();
            let printed = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{printed}");
            // Cargo says the level of each crate, and the program what it was
            // compiled with.
            let messages = String::from_utf8(output.stdout.clone()).unwrap();
            let messages = messages.lines().map(serde_json::from_str::<Value>);
            let made: Vec<_> = messages
                .map(Result::unwrap)
                .filter(|message| message["reason"] == "compiler-artifact")
                .collect();
            assert_eq!(made.len(), 2);
            for made in made {
                assert_eq!(made["profile"]["opt_level"], level, "{made}");
            }
            let said = Said::read(&output.stdout, &output.stderr);
            let ran = Command::new(said.executable.unwrap()).output().unwrap();
            assert!(ran.status.success());
            let asserts = optimisation != Optimisation::Full;
            assert_eq!(
                String::from_utf8_lossy(&ran.stdout),
                format!("true true {asserts} {asserts}"),
                "{optimisation:?}, {by_variable}"
            );
        }
    }

    /// A build directory that the user shares between workspaces, by the
    /// variable or by a configuration file, is not used: of two workspaces with
    /// a crate of the same name each compiles its own, once (#3095).
    #[test]
    #[ignore = "needs Cargo, which builds two crates"]
    fn a_shared_build_directory_is_not_used() {
        for by_variable in [true, false] {
            let scratch = crate::tests::scratch();
            let shared = scratch.path().join("shared");
            if !by_variable {
                // Cargo reads the configuration of each directory above the
                // workspace. A TOML string in `'` has no escapes.
                let text = format!("[build]\nbuild-dir = '{}'\n", shared.display());
                fs::create_dir(scratch.path().join(".cargo")).unwrap();
                fs::write(scratch.path().join(".cargo/config.toml"), text).unwrap();
            }
            // Both are written before either is built: a file newer than the
            // other's build would be compiled even in a shared directory. The
            // braces are no variable of Cargo's.
            let workspaces = ["one", "{two}"].map(|name| {
                let directory = scratch.path().join(name);
                fs::create_dir_all(directory.join("src")).unwrap();
                let manifest = format!(
                    "[workspace]\n[package]\nname = \"{PROGRAM}\"\nversion = \"0.0.0\"\n\
                     edition = \"2024\"\n"
                );
                fs::write(directory.join("Cargo.toml"), manifest).unwrap();
                let main = format!("fn main() {{ print!(\"{{}}\", \"{name}\"); }}\n");
                fs::write(directory.join("src/main.rs"), main).unwrap();
                (name, directory)
            });
            let build = |directory: &Path| {
                let mut command = command(directory, None, Profile::of(Optimisation::None));
                if by_variable {
                    command.env("CARGO_BUILD_BUILD_DIR", &shared);
                } else {
                    command.env_remove("CARGO_BUILD_BUILD_DIR");
                }
                let output = command.output().unwrap();
                let printed = String::from_utf8_lossy(&output.stderr);
                assert!(output.status.success(), "{printed}");
                Said::read(&output.stdout, &output.stderr)
            };
            for compiled in [1, 0] {
                for (name, directory) in &workspaces {
                    let said = build(directory);
                    assert_eq!(said.compiled, compiled, "{name}, {by_variable}");
                    let ran = Command::new(said.executable.unwrap()).output().unwrap();
                    assert_eq!(String::from_utf8_lossy(&ran.stdout), *name);
                }
            }
            assert!(!shared.exists());
        }
    }
}
