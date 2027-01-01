//! `--target hgl-rust` the way a user would run it. The target does not write
//! these programs yet (slice R2 of `docs/design/hgl-rust/PLAN.md`), so nothing
//! here is built: `crates/hgl_rust_driver` tests that.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

use common::{argument, fixture, hgl_in, scratch, text, write};

const PROGRAM: &str = concat!(
    "module demo.one\n",
    "const fn yes() -> bool => true\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "const fn wrong() -> i64 => \"text\"\n",
    "test holds {\n",
    "    let answer: any = yes()\n",
    "    assert yes()\n",
    "}\n",
);

/// A program of one test, and a place for the native builds' cache.
struct Demo {
    directory: PathBuf,
    source: String,
    cache: PathBuf,
}

impl Demo {
    fn new(test: &str) -> Self {
        let directory = scratch(test);
        fs::create_dir(directory.join("empty")).unwrap();
        Self {
            source: write(&directory, "demo.hgl", PROGRAM),
            cache: directory.join("cache"),
            directory,
        }
    }

    /// Runs `hgl` with no program on the PATH, so with no Cargo.
    fn hgl(&self, arguments: &[&str]) -> Output {
        let (cache, path) = (
            argument(&self.cache),
            argument(&self.directory.join("empty")),
        );
        let set = [("HGL_NATIVE_CACHE", &*cache), ("PATH", &*path)];
        hgl_in(arguments, &set, &[])
    }

    /// Runs `hgl emit` for the Rust target.
    fn emit(&self, source: &str, out: &Path) -> Output {
        self.hgl(&[
            "emit",
            source,
            "--target",
            "hgl-rust",
            "--out",
            &argument(out),
        ])
    }
}

/// TST-4: the test is not run and says why and where; the rejection case is checked
/// as on any target. Cargo is not looked for and nothing is written but the
/// record.
#[test]
fn a_test_is_not_run_and_its_rejection_case_is_checked() {
    let demo = Demo::new("not_run");
    let record = argument(&demo.directory.join("record.txt"));
    let output = demo.hgl(&[
        "test",
        &demo.source,
        "--target",
        "hgl-rust",
        "--record",
        &record,
    ]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(text(&output.stderr), "");
    assert_eq!(
        text(&output.stdout),
        format!(
            "passed   rejection   {source}:4 const fn wrong\n\
             not run  executable  demo.one::holds\n    \
             {source}:6:9: the hgl-rust target does not write the local type `any` yet\n\
             rejection cases: 1 passed, 0 failed\n\
             executable cases: 0 passed, 0 failed, 1 not run\n",
            source = demo.source
        )
    );
    assert_eq!(
        fs::read_to_string(record).unwrap(),
        "target hgl-rust\ntest demo.one::holds\nnot run\n"
    );
    assert!(!demo.cache.exists());

    let output = demo.hgl(&[
        "test",
        &demo.source,
        "--target",
        "hgl-rust",
        "--rejections-only",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
}

/// CTRL-5: `hgl test` with a target lowers under the command's limit. Both
/// branches of the outer `if` write what follows it, one copy more than a
/// limit of zero admits.
#[test]
fn a_test_is_not_run_past_a_limit_of_the_command() {
    let demo = Demo::new("limited");
    let source = fixture("demo.copied_continuation.hgl");
    let run = |limit: &[&str]| {
        let line = ["test", source.as_str(), "--target", "hgl-rust"];
        demo.hgl(&[&line[..], limit].concat())
    };
    let reason = "a graph exceeding the continuation copy limit for guarded returns";
    let limited = run(&["--returning-passes-limit", "0"]);
    let said = text(&limited.stdout);
    assert_eq!(limited.status.code(), Some(2), "{said}");
    assert!(said.contains(reason), "{said}");
    // The default has room for the copy: only Cargo is missing.
    let usual = text(&run(&[]).stdout);
    assert!(!usual.contains(reason), "{usual}");
}

/// SVC-11: a test that binds an adaptor is not run without it, and does not
/// pass.
#[test]
fn a_test_that_binds_is_not_run() {
    let demo = Demo::new("binds");
    let source = write(
        &demo.directory,
        "binds.hgl",
        "module demo.binds\nfeed prices() -> i64\n\
         adaptor still serves prices { prices = 0 }\nfn quiet(const n: i64) { }\n\
         test runs {\n    bind still\n    eval quiet(1)\n}\n\
         test only {\n    bind still\n}\n",
    );
    let output = demo.hgl(&["test", &source, "--target", "hgl-rust"]);
    let said = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{said}");
    for (name, line) in [("runs", 6), ("only", 10)] {
        let report = format!(
            "not run  executable  demo.binds::{name}\n    \
             {source}:{line}:5: the hgl-rust target does not write a `bind` statement in a test yet"
        );
        assert!(said.contains(&report), "{said}");
    }
    assert!(said.contains("executable cases: 0 passed, 0 failed, 2 not run\n"));
}

/// `emit` reports each form that is not written where it stands, and writes
/// nothing.
#[test]
fn a_program_is_not_emitted() {
    let demo = Demo::new("emit");
    let out = demo.directory.join("out");
    let output = demo.emit(&demo.source, &out);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "nothing written: the hgl-rust target does not write all of the program yet\n"
    );
    let said = text(&output.stderr);
    let report = "error[build/target.unsupported]: the hgl-rust target does not write";
    assert_eq!(said.matches(report).count(), 1, "{said}");
    assert!(said.contains("the local type `any` yet"), "{said}");
    assert!(!out.exists());
}

/// RUN-2: lowering rejects a run whose service has no binding.
#[test]
fn emit_attributes_an_unbound_service_to_program_rejection() {
    let demo = Demo::new("admission");
    let source = write(
        &demo.directory,
        "admission.hgl",
        "module admission\nfeed prices() -> i64\n\
         fn client(const n: i64) -> i64 => prices()\n\
         test unbound { eval client(1) }\n",
    );
    let out = demo.directory.join("out");
    let output = demo.emit(&source, &out);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "nothing written: the program is rejected\n"
    );
    let said = text(&output.stderr);
    assert!(
        said.contains("error[phase/admission.not_bound]") && said.contains("`prices`"),
        "{said}"
    );
    assert!(!said.contains("target.unsupported"), "{said}");
    assert!(!out.exists());
}

/// SVC-39: a run whose cycle is decided during wiring passes admission.
#[test]
fn wired_service_timing_passes_lowering_before_target_checks() {
    let demo = Demo::new("wired_timing");
    let source = write(
        &demo.directory,
        "wired_timing.hgl",
        "module timing
feed a() -> i64
fn one() -> i64 { when { return 1 } }
const fn deep() -> bool {
    var n = 0
    while n < 1_000_000 { n += 1 }
    return n > 5
}
adaptor x{deep: bool} serves a { a = if deep { a() } else { one() } }
test t {
    bind x{deep: deep()}
    eval one()
}
",
    );
    let out = demo.directory.join("out");
    let output = demo.emit(&source, &out);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "nothing written: the hgl-rust target does not write all of the program yet\n"
    );
    let said = text(&output.stderr);
    assert!(
        !said.contains("error[build/services.wired_timing]"),
        "{said}"
    );
    assert!(said.contains("error[build/target.unsupported]"), "{said}");
    assert!(!out.exists());
}

/// A filtered run keys its cache by the complete source inventory (TST-15).
#[test]
fn a_filtered_run_keys_its_workspace_by_the_source_inventory() {
    let demo = Demo::new("workspace_key");
    let root = demo.directory.join("src");
    let source = write(
        &root,
        "m.hgl",
        "module m\nfn kept(x: i64) -> i64 => x\ntest runs { eval kept([1]) }\n",
    );
    let roots = argument(&root);
    let workspaces = || {
        let output = demo.hgl(&[
            "test",
            &roots,
            "--target",
            "hgl-rust",
            "--test-path",
            &source,
        ]);
        let said = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{said}\n{}",
            text(&output.stderr)
        );
        assert!(said.contains("not run  executable  m::runs"), "{said}");
        // The workspace is written before the driver looks for Cargo.
        fs::read_dir(demo.cache.join("hgl-rust"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.join("Cargo.toml").is_file())
            .collect::<BTreeSet<_>>()
    };
    let first = workspaces();
    assert_eq!(first.len(), 1);
    write(
        &root,
        "extra.hgl",
        "module extra\nfn added(x: i64) -> i64 => x\n",
    );
    let changed = workspaces();
    assert_eq!(changed.len(), 2);
    assert!(first.is_subset(&changed));
    assert_eq!(workspaces(), changed);
}

/// A run that waits for the workspace of another says so in every form of the
/// progress (#5733). In the live form the notice clears the line drawn in place,
/// so that it does not go on from it.
#[test]
fn a_wait_for_the_workspace_is_said() {
    let demo = Demo::new("workspace_wait");
    let source = write(
        &demo.directory,
        "m.hgl",
        "module m\nfn kept(x: i64) -> i64 => x\ntest runs { eval kept([1]) }\n",
    );
    let keep = demo.directory.join("w");
    fs::create_dir(&keep).unwrap();
    for (form, clear) in [("off", ""), ("plain", ""), ("live", "\r\x1b[2K")] {
        let held = fs::File::create(keep.join(".hgl-lock")).unwrap();
        held.lock().unwrap();
        let mut hgl = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .args(["test", &source, "--target", "hgl-rust", "--progress", form])
            .arg("--keep")
            .arg(&keep)
            // No Cargo: the run ends soon after it has the workspace.
            .env("PATH", demo.directory.join("empty"))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stderr = BufReader::new(hgl.stderr.take().unwrap());
        let (send, lines) = channel();
        let reader = std::thread::spawn(move || {
            let mut line = Vec::new();
            while stderr
                .read_until(b'\n', &mut line)
                .is_ok_and(|read| read > 0)
            {
                let _ = send.send(text(&std::mem::take(&mut line)));
            }
        });
        // A limit for a hang. The workspace is let go before any check.
        let mut said = Vec::new();
        while let Ok(line) = lines.recv_timeout(Duration::from_secs(30)) {
            let found = line.contains("waiting for another command");
            said.push(line);
            if found {
                break;
            }
        }
        drop(held);
        hgl.wait().unwrap();
        reader.join().unwrap();
        let notice = format!(
            "{clear}hgl: waiting for another command that uses {}\n",
            keep.display()
        );
        let last = said.last().map_or("", String::as_str);
        assert!(last.ends_with(&notice), "{form}: {said:?}");
    }
}

/// The commands that the target has not got yet say so, with status 2, and
/// write nothing.
#[test]
fn the_other_commands_are_declined() {
    let demo = Demo::new("declined");
    let project = demo.directory.join("project");
    write(&project, "hgl.toml", "source = ['src']\n");
    let out = argument(&demo.directory.join("out"));
    let source = &*demo.source;
    for (command, arguments) in [
        ("hgl build", vec!["build", source, "--out", &out]),
        (
            "hgl build --clean",
            vec!["build", source, "--clean", "--out", &out],
        ),
        ("hgl run", vec!["run", source, "--keep", &out]),
        (
            "hgl test --debug-build",
            vec!["test", source, "--debug-build", &out],
        ),
    ] {
        let output = demo.hgl(&[&arguments[..], &["--target", "hgl-rust"]].concat());
        assert_eq!(output.status.code(), Some(2), "{command}");
        assert_eq!(text(&output.stdout), "", "{command}");
        assert_eq!(
            text(&output.stderr),
            format!("hgl: the hgl-rust target does not write what `{command}` makes yet\n")
        );
    }
    let mut prepare = std::process::Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    prepare
        .args(["prepare", "--target", "hgl-rust"])
        .current_dir(&project);
    // The refusal in #3048 §4 takes precedence over source diagnostics.
    for source in [
        "module demo.two\n",
        "module demo.two\nconst fn wrong() -> i64 => \"text\"\n",
    ] {
        write(&project, "src/demo.hgl", source);
        let output = prepare.output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(
            text(&output.stderr),
            "hgl: the hgl-rust target does not write what `hgl prepare` makes yet\n"
        );
        assert!(!project.join("native").exists());
    }
    assert!(!demo.cache.exists() && !demo.directory.join("out").exists());
}

/// The target is accepted and not offered: no help names it.
#[test]
fn no_help_names_the_target() {
    let demo = Demo::new("help");
    for command in ["test", "emit", "build", "run", "prepare"] {
        for help in ["-h", "--help"] {
            let output = demo.hgl(&[command, help]);
            assert_eq!(output.status.code(), Some(0));
            let said = text(&output.stdout);
            assert!(said.contains("--target"), "{command}");
            assert!(!said.contains("hgl-rust"), "{command}: {said}");
        }
    }
}

/// UNIT-11, DBG-2, DBG-3: a dependency on unsupported core code blocks the whole emit.
/// Core's `debug_print` cannot write a width beside `?` yet (FMT-4).
#[test]
fn a_core_dependency_cannot_silently_drop_an_export() {
    let demo = Demo::new("core_blocked");
    let source = write(
        &demo.directory,
        "watch.hgl",
        r#"module demo.watch
export fn keep(x: i64) -> i64 => x
export const fn watch(text: str) { debug_print("seen {:>10?}", text) }
"#,
    );
    let out = demo.directory.join("out");
    let output = demo.emit(&source, &out);
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(said.contains("error[build/target.unsupported]"), "{said}");
    assert!(said.contains("the specifier `>10?`"), "{said}");
    // The refusal is in core, and is reported at the program's call.
    assert!(said.contains("watch.hgl:3:"), "{said}");
    assert!(said.contains("debug_print"), "{said}");
    assert!(!out.exists());
}
