//! #5722: the selected cases of a checked document, run as the packed runner
//! asks for them: this program's own test of the document, with the cases in its
//! environment. Each test asks in both forms, that of `HGL_DOCUMENT_CASES` and
//! that of the code before it (`HGL_DOCUMENT_FILES`, `HGL_DOCUMENT_TESTS`), and
//! names nothing that came with the first. So this file shows on either code
//! which outcomes the run accepts. `providers.rs` has a provider that does not
//! compile: the cheat sheet's own run reads no manifest and these scratch
//! fixtures write none, whereas an example with `hgl.toml` runs as its project
//! (LIB-12, #5992).

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

use super::executable::publish_executable;
use super::{scratch, sdk_named, text, write};

/// What the target refuses for its form, before any build.
const REFUSED: &str = "\
fn pass(value: set<dict<i64, bool>>) -> set<dict<i64, bool>> {
    when { return value }
}
test sets {
    assert eval pass(value: [{{1: true},}]) == [{{1: true},}]
}
";

/// A workspace with one source of one document, and the test in it to run.
struct Selected<'a> {
    /// Names the workspace.
    scratch: &'a str,
    /// The test of `documents.rs` that runs the document.
    harness: &'a str,
    /// The folder of the document's sources.
    folder: &'a str,
    file: &'a str,
    module: &'a str,
    /// What follows the source's `module` line.
    source: &'a str,
    test: &'a str,
}

impl Selected<'_> {
    /// Whether the document's test passes with that case alone, and what it
    /// prints. With `flags` the compiler gets those and the SDK is this process's.
    /// Without, `HGL_HGRAPH_SDK` names a folder that holds none.
    fn run(&self, flags: Option<&str>) -> (bool, String) {
        let tree = scratch(&format!("document-results/{}", self.scratch));
        for folder in [
            "crates/hgl_cli",
            "docs/cheat-sheet",
            "docs/releases",
            "examples",
            "no-sdk",
            "target/debug",
        ] {
            fs::create_dir_all(tree.join(folder)).unwrap();
        }
        let hgl = hgl_test_paths::path!("CARGO_BIN_EXE_hgl");
        symlink(hgl, tree.join("target/debug/hgl")).unwrap();
        let source = format!("module {}\n{}", self.module, self.source);
        write(&tree.join(self.folder), self.file, &source);
        let start = format!("test {} ", self.test);
        let line = source.lines().position(|line| line.starts_with(&start));
        let line = line.expect("the test") + 1;
        let cases = serde_json::json!([{
            "kind": "executable",
            "selection": {"Named": {"integration": false}},
            "place": {"file": self.file, "line": line, "column": 6},
            "lines": {"start": line, "end": line},
        }]);
        let cases = write(&tree, "cases.json", &cases.to_string());
        let (variable, value) = match flags {
            Some(flags) => ("HGL_CPP_FLAGS", flags.to_owned()),
            None => ("HGL_HGRAPH_SDK", tree.join("no-sdk").display().to_string()),
        };
        let output = Command::new(std::env::current_exe().expect("the test program's path"))
            .args(["--ignored", "--exact", self.harness])
            .env("HGL_TEST_ROOT", &tree)
            .env("HGL_DOCUMENT_CASES", cases)
            .env("HGL_DOCUMENT_FILES", self.file)
            .env(
                "HGL_DOCUMENT_TESTS",
                format!("{}::{}", self.module, self.test),
            )
            .env(variable, value)
            .output()
            .expect("the test program runs");
        let printed = text(&output.stdout) + &text(&output.stderr);
        let passed = output.status.success();
        let ran = if passed { "1 passed" } else { "1 failed" };
        assert!(printed.contains(ran), "{printed}");
        (passed, printed)
    }
}

/// A source of the cheat sheet that holds what the target is to refuse.
fn not_yet<'a>(scratch: &'a str, source: &'a str, test: &'a str) -> Selected<'a> {
    Selected {
        scratch,
        harness: "documents::the_cheat_sheet_runs_as_shown",
        folder: "docs/cheat-sheet",
        file: "not_yet_run.hgl",
        module: "sheet.not_yet_run",
        source,
        test,
    }
}

/// The refusal that the cheat sheet says: the run accepts it.
#[test]
fn a_form_that_the_cheat_sheet_says_is_refused_is_accepted() {
    let (passed, printed) = not_yet("refused", REFUSED, "sets").run(None);
    assert!(passed, "{printed}");
}

/// Point 2: a module of an example can have `not_yet` in its name, and its tests
/// are to pass all the same.
#[test]
fn a_refused_test_of_an_example_is_not_accepted() {
    let example = Selected {
        scratch: "example",
        harness: "documents::the_positions_example_runs_as_shown",
        folder: "examples/positions",
        file: "venue.hgl",
        module: "examples.not_yet_paid",
        source: REFUSED,
        test: "sets",
    };
    let (passed, printed) = example.run(None);
    assert!(!passed, "accepted:\n{printed}");
    assert!(printed.contains("does not write"), "{printed}");
}

/// Point 3: a test that is not run because its program could not be built is not
/// refused for its form.
#[test]
fn a_test_that_could_not_be_built_is_not_accepted() {
    let holds = not_yet("no-build", "test holds { assert true }\n", "holds");
    let (passed, printed) = holds.run(None);
    assert!(!passed, "accepted:\n{printed}");
    assert!(printed.contains("HGL_HGRAPH_SDK names"), "{printed}");
}

/// Point 3 with the SDK: the compiler itself fails, for a header that is nowhere.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_test_that_the_compiler_fails_on_is_not_accepted() {
    if !sdk_named() {
        return;
    }
    let holds = not_yet("no-header", "test holds { assert true }\n", "holds");
    let (passed, printed) = holds.run(Some("-include hgl-no-such-header.h"));
    assert!(!passed, "accepted:\n{printed}");
    assert!(printed.contains("not run  executable"), "{printed}");
}

/// A stub `hgl` that writes `$HGL_STUB_RESULTS` to `--results-json` and exits 0,
/// so a document harness test can feed chosen JSON rows to [`super::checked::run_cases`]
/// and [`super::checked::run_sources`] without building on the SDK.
const STUB_HGL: &str = "\
#!/bin/sh
set -eu
report=\"\"
while [ \"$#\" -gt 0 ]; do
    case \"$1\" in
        --results-json)
            shift
            report=\"$1\"
            ;;
        --results-json=*)
            report=\"${1#--results-json=}\"
            ;;
    esac
    shift
done
if [ -n \"$report\" ]; then
    cp \"$HGL_STUB_RESULTS\" \"$report\"
fi
";

/// A document source with an optional `HGL_DOCUMENT_CASES` selection, run
/// against a stub `hgl` that returns chosen `--results-json` rows.
struct StubDocument<'a> {
    /// The test of `documents.rs` that runs the document.
    harness: &'a str,
    /// The folder of the document's sources.
    folder: &'a str,
    file: &'a str,
    source: &'a str,
    /// Selected cases for `HGL_DOCUMENT_CASES`, or none for a whole-document run.
    cases: Option<&'a serde_json::Value>,
}

impl StubDocument<'_> {
    /// Runs `self.harness` in a scratch tree named `tag` with a stub `hgl`
    /// that writes `rows` to `--results-json` and exits 0.
    fn run(&self, tag: &str, rows: &serde_json::Value) -> (bool, String) {
        let tree = scratch(&format!("document-results/{tag}"));
        for directory in [
            "crates/hgl_cli",
            "docs/cheat-sheet",
            "docs/releases",
            "examples",
            "no-sdk",
            "target/debug",
        ] {
            fs::create_dir_all(tree.join(directory)).unwrap();
        }
        publish_executable(
            &tree.join("target/debug/hgl"),
            STUB_HGL.as_bytes(),
            fs::Permissions::from_mode(0o755),
        );
        write(&tree.join(self.folder), self.file, self.source);
        let results = write(&tree, "stub-results.json", &rows.to_string());
        let mut command = Command::new(std::env::current_exe().expect("the test program's path"));
        command
            .args(["--ignored", "--exact", self.harness])
            .env("HGL_TEST_ROOT", &tree)
            .env("HGL_HGRAPH_SDK", tree.join("no-sdk"))
            .env("HGL_STUB_RESULTS", &results);
        match self.cases {
            Some(cases) => {
                let path = write(&tree, "cases.json", &cases.to_string());
                command.env("HGL_DOCUMENT_CASES", path);
            }
            None => {
                command.env_remove("HGL_DOCUMENT_CASES");
            }
        }
        let output = command.output().expect("the test program runs");
        let printed = text(&output.stdout) + &text(&output.stderr);
        let passed = output.status.success();
        let ran = if passed { "1 passed" } else { "1 failed" };
        assert!(printed.contains(ran), "{printed}");
        (passed, printed)
    }
}

/// TST-14, TST-15, #6083: a selected document case requires one result under
/// the module and name written in the source, not an earlier name, another
/// module, a duplicate row or an unselected row.
#[test]
fn a_document_case_rejects_misnamed_duplicate_and_unexpected_results() {
    let selected = serde_json::json!([{
        "kind": "executable",
        "selection": {"Named": {"integration": false}},
        "place": {"file": "m.hgl", "line": 2, "column": 6},
        "lines": {"start": 2, "end": 2},
    }]);
    let document = StubDocument {
        harness: "documents::the_positions_example_runs_as_shown",
        folder: "examples/positions",
        file: "m.hgl",
        source: "module m\ntest later { assert true }\ntest other { assert true }\n",
        cases: Some(&selected),
    };
    let row = |module: &str, name: &str, line: u64| {
        serde_json::json!({
            "module": module,
            "name": name,
            "place": {"file": "./m.hgl", "line": line, "column": 6},
            "kind": "executable",
            "outcome": "passed",
            "reason": null,
            "cause": null,
        })
    };

    let (passed, printed) = document.run("exact", &serde_json::json!([row("m", "later", 2)]));
    assert!(passed, "{printed}");

    let (passed, printed) = document.run("renamed", &serde_json::json!([row("m", "earlier", 2)]));
    assert!(!passed, "accepted renamed row:\n{printed}");
    assert!(printed.contains("m::later"), "{printed}");
    assert!(printed.contains("m::earlier"), "{printed}");

    let (passed, printed) = document.run(
        "wrong-module",
        &serde_json::json!([row("other", "later", 2)]),
    );
    assert!(!passed, "accepted wrong module:\n{printed}");
    assert!(printed.contains("m::later"), "{printed}");
    assert!(printed.contains("other::later"), "{printed}");

    let (passed, printed) = document.run(
        "duplicate",
        &serde_json::json!([row("m", "later", 2), row("m", "later", 2)]),
    );
    assert!(!passed, "accepted duplicate row:\n{printed}");
    assert!(
        printed.contains("unexpected or duplicate case"),
        "{printed}"
    );

    let (passed, printed) = document.run(
        "unexpected",
        &serde_json::json!([row("m", "later", 2), row("m", "other", 3)]),
    );
    assert!(!passed, "accepted unselected row:\n{printed}");
    assert!(
        printed.contains("unexpected or duplicate case"),
        "{printed}"
    );
}

/// TST-14, TST-15, #6083: a whole-document cheat-sheet run also rejects a
/// misnamed or duplicate result row.
#[test]
fn a_whole_document_run_rejects_misnamed_and_duplicate_results() {
    let document = StubDocument {
        harness: "documents::the_cheat_sheet_runs_as_shown",
        folder: "docs/cheat-sheet",
        file: "m.hgl",
        source: "module m\ntest later { assert true }\n",
        cases: None,
    };
    let row = |name: &str| {
        serde_json::json!({
            "module": "m",
            "name": name,
            "place": {"file": "./m.hgl", "line": 2, "column": 6},
            "kind": "executable",
            "outcome": "passed",
            "reason": null,
            "cause": null,
        })
    };

    let (passed, printed) = document.run("whole-exact", &serde_json::json!([row("later")]));
    assert!(passed, "{printed}");

    let (passed, printed) = document.run("whole-renamed", &serde_json::json!([row("earlier")]));
    assert!(!passed, "accepted renamed row:\n{printed}");
    assert!(printed.contains("m::later"), "{printed}");
    assert!(printed.contains("m::earlier"), "{printed}");

    let (passed, printed) = document.run(
        "whole-duplicate",
        &serde_json::json!([row("later"), row("later")]),
    );
    assert!(!passed, "accepted duplicate row:\n{printed}");
    assert!(
        printed.contains("unexpected or duplicate case"),
        "{printed}"
    );
}

/// TST-14, TST-15, #6083: a declaration-owned rejection case (`--rejections-only`)
/// also requires one result under the name written in the source.
#[test]
fn a_document_rejection_case_rejects_misnamed_and_duplicate_results() {
    let selected = serde_json::json!([{
        "kind": "rejection",
        "selection": "Always",
        "place": {"file": "m.hgl", "line": 3, "column": 1},
        "lines": {"start": 2, "end": 3},
    }]);
    let document = StubDocument {
        harness: "documents::the_positions_example_runs_as_shown",
        folder: "examples/positions",
        file: "m.hgl",
        source: "module m\n# expect-error(type, \"type.mismatch\")\nconst fn later() -> i64 => true\n",
        cases: Some(&selected),
    };
    let row = |name: &str| {
        serde_json::json!({
            "module": "m",
            "name": name,
            "place": {"file": "./m.hgl", "line": 3, "column": 1},
            "kind": "rejection",
            "outcome": "passed",
            "reason": null,
            "cause": null,
        })
    };

    let (passed, printed) = document.run("rej-exact", &serde_json::json!([row("later")]));
    assert!(passed, "{printed}");

    let (passed, printed) = document.run("rej-renamed", &serde_json::json!([row("earlier")]));
    assert!(!passed, "accepted renamed rejection row:\n{printed}");
    assert!(printed.contains("m::later"), "{printed}");
    assert!(printed.contains("m::earlier"), "{printed}");

    let (passed, printed) = document.run(
        "rej-duplicate",
        &serde_json::json!([row("later"), row("later")]),
    );
    assert!(!passed, "accepted duplicate rejection row:\n{printed}");
    assert!(
        printed.contains("unexpected or duplicate case"),
        "{printed}"
    );
}
