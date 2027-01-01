//! `--jobs` on the SDK: what each command that builds C++ gives the build
//! tools, and that another number builds nothing again. A wrapper on the
//! `PATH` records what a tool is given.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::{Command, Output};

use super::executable::publish_executable;
use super::{argument, scratch, sdk_named, text, write};

const SOURCE: &str = "module demo.jobs\n\
    export fn pulse(const value: i64) -> i64 { yield 1s: value }\n\
    test sums { assert 2 + 3 == 5 }\n";
const APP: &str = "application demo.app\n\
    use demo.jobs::{pulse}\n\
    eval pulse(value: 51)\n";

/// The variable `--jobs` comes before.
const VARIABLE: &str = "CMAKE_BUILD_PARALLEL_LEVEL";

/// Records a build of a workspace (`ninja -C DIR ...`, and no `-t` tool),
/// and fails it where the test wants nothing compiled.
const NINJA: &str = r#"#!/bin/sh
if [ "$1" = -C ] && [ "$3" != -t ]; then
    printf '%s\n' "$*" >>"$HGL_TEST_JOBS_TRACE"
    if [ -n "$HGL_TEST_JOBS_FAIL" ]; then exit 1; fi
fi
# The trace above sees the requested number. Real work (including a cold
# runtime build through CMake) only has this case's one reserved slot.
skip=
for arg do
    shift
    if [ -n "$skip" ]; then skip=; continue; fi
    case "$arg" in
        -j) skip=yes ;;
        -j[0-9]*) ;;
        *) set -- "$@" "$arg" ;;
    esac
done
exec "$HGL_TEST_REAL_TOOL" -j1 "$@"
"#;

/// Checks the ordinary runtime build's environment, records its build, and fails it.
const CMAKE: &str = r#"#!/bin/sh
if [ "${CPATH+x}" = x ]; then
    echo 'CMake inherited CPATH' >&2
    exit 1
fi
if [ "$1" = --build ]; then
    printf '%s\n' "$*" >>"$HGL_TEST_JOBS_TRACE"
    exit 1
fi
exec "$HGL_TEST_REAL_TOOL" "$@"
"#;

/// A program, and one build tool wrapped to record its calls.
struct Traced {
    root: PathBuf,
    sources: String,
    real: PathBuf,
    path: OsString,
    trace: PathBuf,
}

impl Traced {
    fn new(test: &str, tool: &str, script: &str) -> Self {
        let root = scratch(test);
        write(&root, "src/jobs.hgl", SOURCE);
        write(&root, "src/app.hgl", APP);
        let bin = root.join("bin");
        publish_executable(
            &bin.join(tool),
            script.as_bytes(),
            fs::Permissions::from_mode(0o755),
        );
        let path = std::env::join_paths(
            std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        Self {
            sources: argument(&root.join("src")),
            real: which::which(tool).expect("the SDK's build uses the tool"),
            path,
            trace: root.join("jobs.log"),
            root,
        }
    }

    /// `hgl arguments`, with no number of jobs in its environment.
    fn hgl(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
        command
            .args(arguments)
            .env(super::common::PROGRESS, "off")
            .env_remove(VARIABLE)
            .env_remove("MAKEFLAGS")
            .env_remove("HGL_TEST_JOBS_FAIL")
            .env("PATH", &self.path)
            .env("HGL_TEST_REAL_TOOL", &self.real)
            .env("HGL_TEST_JOBS_TRACE", &self.trace);
        command
    }

    fn path(&self, name: &str) -> String {
        argument(&self.root.join(name))
    }

    /// The calls recorded since the last time this was asked.
    fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(&self.trace).unwrap_or_default();
        fs::remove_file(&self.trace).ok();
        calls.lines().map(str::to_string).collect()
    }
}

/// The number after `option` in a recorded call, where it is there.
fn given<'a>(call: &'a str, option: &str) -> Option<&'a str> {
    let mut words = call.split(' ');
    words.find(|word| *word == option)?;
    words.next()
}

fn said(output: &Output) -> String {
    format!("{}{}", text(&output.stdout), text(&output.stderr))
}

/// `build`, `run` and `test`, and their debugger's forms, give Ninja the
/// option's number, else the variable's, else none.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn each_command_gives_ninja_the_number_of_jobs() {
    if !sdk_named() {
        return;
    }
    let traced = Traced::new("jobs-commands", "ninja", NINJA);
    let sources = traced.sources.as_str();
    let [build, run, test, run_debug, test_debug] =
        ["build", "run", "test", "run-debug", "test-debug"].map(|name| traced.path(name));
    let commands: [&[&str]; 5] = [
        &["build", sources, "--out", &build],
        &["run", sources, "--keep", &run],
        &["test", sources, "--target", "hgraph", "--keep", &test],
        &["run", sources, "--debug-build", &run_debug],
        &[
            "test",
            sources,
            "--target",
            "hgraph",
            "--debug-build",
            &test_debug,
        ],
    ];
    for arguments in commands {
        for (option, variable, expected) in [
            (Some("3"), Some("5"), Some("3")),
            (None, Some("5"), Some("5")),
            (None, None, None),
        ] {
            let mut command = traced.hgl(arguments);
            command.env("HGL_TEST_JOBS_FAIL", "1");
            if let Some(jobs) = option {
                command.args(["--jobs", jobs]);
            }
            if let Some(jobs) = variable {
                command.env(VARIABLE, jobs);
            }
            let output = command.output().unwrap();
            let calls = traced.calls();
            assert_eq!(calls.len(), 1, "{arguments:?}: {}", said(&output));
            assert_eq!(
                given(&calls[0], "-j"),
                expected,
                "{arguments:?}: {}",
                calls[0]
            );
        }
    }
}

/// The runtime library's build, made once for each toolchain, takes the
/// number too. A fresh cache reaches the ordinary build without inheriting CPATH.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_runtime_librarys_build_is_given_the_number_of_jobs() {
    if !sdk_named() {
        return;
    }
    let traced = Traced::new("jobs-runtime", "cmake", CMAKE);
    let output = traced
        .hgl(&["build", &traced.sources, "-j", "3"])
        .env(VARIABLE, "5")
        .env("CPATH", &traced.root)
        .env("HGL_NATIVE_CACHE", traced.path("native-cache"))
        .env_remove("HGL_NATIVE_LIBRARIES")
        .output()
        .unwrap();
    let calls = traced.calls();
    assert_eq!(calls.len(), 1, "{}", said(&output));
    assert_eq!(given(&calls[0], "--parallel"), Some("3"), "{}", calls[0]);
}

/// The number is no part of what was built: after a build with one, no
/// command with another runs Ninja again.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn another_number_of_jobs_builds_nothing_again() {
    if !sdk_named() {
        return;
    }
    let traced = Traced::new("jobs-reused", "ninja", NINJA);
    let sources = traced.sources.as_str();
    let workspace = traced.path("workspace");
    let succeeded = |arguments: &[&str]| {
        let output = traced.hgl(arguments).output().unwrap();
        assert!(output.status.success(), "{}", said(&output));
        text(&output.stdout)
    };
    let build = ["build", sources, "--tests", "--out", &workspace];
    let first = succeeded(&[&build[..], &["-j", "2"]].concat());
    assert!(first.starts_with("built "), "{first}");
    assert!(!traced.calls().is_empty());
    let second = succeeded(&[&build[..], &["-j", "3"]].concat());
    assert!(second.starts_with("reused "), "{second}");
    succeeded(&[
        "test",
        sources,
        "--target",
        "hgraph",
        "--keep",
        &workspace,
        "--optimise",
        "normal",
        "-j",
        "1",
    ]);
    succeeded(&["run", sources, "--keep", &workspace, "-j", "4"]);
    assert_eq!(traced.calls(), Vec::<String>::new());
}
