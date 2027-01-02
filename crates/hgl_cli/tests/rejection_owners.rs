//! TST-12, TST-13, TST-14: the commands that check or build a program
//! leave each rejection owner out of it and check its case, as `hgl test`
//! does (owner report on #1940).
//!
//! The programs mix a library, an application and a module of rejection
//! cases, written by each test into a scratch directory of its own.

mod common;

use common::{argument, hgl, hgl_with, scratch, text, write};
use serde_json::Value;

/// A library module with an entry for an application.
const TICKS: &str = concat!(
    "module demo.ticks\n",
    "\n",
    "export fn counted(const upto: i64, const every: duration = 1s) -> i64 {\n",
    "    cache count: i64 = 0\n",
    "    while count < upto {\n",
    "        count += 1\n",
    "        yield every: count\n",
    "    }\n",
    "}\n",
);

/// An application of the library.
const BACKTEST: &str = concat!(
    "application demo.ticks.backtest\n",
    "\n",
    "use demo.ticks::{counted}\n",
    "\n",
    "inject run_config{length: 10s}\n",
    "eval counted(upto: 3)\n",
);

/// A module of three rejection cases, each met by its annotation, and
/// one declaration that survives. It imports the library, so its cases
/// are checked beside it.
const CASES: &str = concat!(
    "module demo.cases\n",
    "\n",
    "use demo.ticks::{counted}\n",
    "\n",
    "const fn kept() -> i64 => 1\n",
    "\n",
    "# expect-error(parse, \"string.unknown_escape\")\n",
    "const fn bad_escape() -> str => \"a\\q\"\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "const fn mixed() -> i64 => \"text\"\n",
    "\n",
    "test rejected {\n",
    "    # expect-error(parse, \"string.unknown_escape\")\n",
    "    assert \"a\\q\" == \"a\"\n",
    "}\n",
);

/// A scratch tree of the library, the application and `cases`.
fn tree(test: &str, cases: &str) -> (std::path::PathBuf, String) {
    let root = scratch(test);
    write(&root, "ticks.hgl", TICKS);
    write(&root, "backtest.hgl", BACKTEST);
    let file = write(&root, "cases.hgl", cases);
    (root, file)
}

/// The report `hgl check --json` writes for `root`, and its status.
fn json(root: &std::path::Path) -> (Option<i32>, Value) {
    let output = hgl(&["check", "--json", &argument(root)]);
    let report = serde_json::from_slice(&output.stdout).expect("a JSON report");
    (output.status.code(), report)
}

/// TST-13: `hgl check` of a tree that mixes library sources and
/// rejection cases accepts it when every case's annotations are met:
/// status 0, the cases counted apart and their errors counted as
/// expected, none shown.
#[test]
fn check_accepts_a_tree_whose_cases_all_match() {
    let (root, _) = tree("check_matches", CASES);
    let output = hgl(&["check", &argument(&root)]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout).lines().take(2).collect::<Vec<_>>(),
        [
            "checked 3 files in 2 modules and 1 application: no errors",
            "rejection cases: 3 passed, 0 failed; 3 errors expected",
        ]
    );
}

/// EXPR-9, TST-13: brackets read as a set warn inside a rejection case too,
/// once each and beside its expected errors, for an owner and for a file
/// that owns one. The case passes: a warning is no error (ERR-1, #4062).
#[test]
fn check_warns_of_brackets_inside_a_case() {
    let cases = concat!(
        "module demo.cases\n",
        "const fn kept() -> set<i64> => [1, 2]\n",
        "const fn mixed() -> i64 {\n",
        "    let held: set<i64> = [3]\n",
        "    # expect-error(type, \"type.mismatch\")\n",
        "    return \"text\"\n",
        "}\n",
        "# expect-error(type, \"type.mismatch\")\n",
        "const fn plain() -> i64 => \"text\"\n",
    );
    let (root, file) = tree("check_brackets", cases);
    let owner = write(
        &root,
        "owner.hgl",
        "# expect-error(module, \"module.duplicate_unnamed\")\n\
         module demo.ticks\n\
         export const HELD: set<i64> = []\n",
    );
    let (status, report) = json(&root);
    let warnings: Vec<_> = (report["diagnostics"].as_array().unwrap().iter())
        .filter(|entry| entry["severity"] == "warning")
        .map(|entry| {
            assert_eq!(entry["code"], "sequence.braces_expected", "{entry}");
            assert_eq!(entry["expected"], false, "{entry}");
            let at = &entry["primary"];
            (
                at["file"].as_str().unwrap().to_string(),
                at["start"]["line"].as_u64().unwrap() + 1,
            )
        })
        .collect();
    assert_eq!(
        warnings,
        [(file.clone(), 2), (file, 4), (owner, 3)],
        "{report}"
    );
    assert_eq!(status, Some(0), "{report}");
}

/// EXPR-9, TST-13: a default that only the calls of rejection cases make a
/// set warns once, where it is written, outside the cases (#4062).
#[test]
fn check_warns_once_of_a_default_that_only_cases_make_a_set() {
    let cases = concat!(
        "module demo.cases\n",
        "const fn plain<T, const S: T = [\"a\"]>(like: T) -> i64 => 1\n",
        "const fn first() -> i64 {\n",
        "    let held = plain({\"k\",})\n",
        "    # expect-error(type, \"type.mismatch\")\n",
        "    return \"text\"\n",
        "}\n",
        "const fn second() -> i64 {\n",
        "    let held = plain({\"k\",})\n",
        "    # expect-error(type, \"type.mismatch\")\n",
        "    return \"text\"\n",
        "}\n",
    );
    let (root, _) = tree("check_brackets_default", cases);
    let (status, report) = json(&root);
    let lines: Vec<_> = (report["diagnostics"].as_array().unwrap().iter())
        .filter(|entry| entry["code"] == "sequence.braces_expected")
        .map(|entry| entry["primary"]["start"]["line"].as_u64().unwrap() + 1)
        .collect();
    assert_eq!(lines, [2], "{report}");
    assert_eq!(status, Some(0), "{report}");
}

/// TST-13: an expected error is in `--json` with `expected` true and the
/// identity of its case (TST-15); every other entry has `expected` false
/// and `case` null. The plugin reads both (hgl_jetbrains_plugin#256).
#[test]
fn json_flags_each_expected_error_with_its_case() {
    let (root, file) = tree("json_expected", CASES);
    let (status, report) = json(&root);
    assert_eq!(status, Some(0), "{report}");
    let entries = report["diagnostics"].as_array().unwrap();
    let flagged: Vec<(&str, &str, &str)> = entries
        .iter()
        .map(|entry| {
            assert_eq!(entry["severity"], "error", "{entry}");
            assert_eq!(entry["expected"], true, "{entry}");
            (
                entry["code"].as_str().unwrap(),
                entry["case"].as_str().unwrap(),
                entry["primary"]["file"].as_str().unwrap(),
            )
        })
        .collect();
    let bad_escape = format!("{file}:8 const fn bad_escape");
    let mixed = format!("{file}:11 const fn mixed");
    assert_eq!(
        flagged,
        [
            ("string.unknown_escape", bad_escape.as_str(), file.as_str()),
            ("type.mismatch", mixed.as_str(), file.as_str()),
            (
                "string.unknown_escape",
                "demo.cases::rejected",
                file.as_str()
            ),
        ]
    );
    // An ordinary diagnostic is not expected, and is of no case.
    let plain = scratch("json_plain");
    write(
        &plain,
        "m.hgl",
        "module m\nconst fn f() -> i64 => \"text\"\n",
    );
    let (status, report) = json(&plain);
    assert_eq!(status, Some(1));
    let entry = &report["diagnostics"][0];
    assert_eq!(entry["code"], "type.mismatch");
    assert_eq!(entry["expected"], false);
    assert_eq!(entry["case"], Value::Null);
}

/// TST-13: an annotation no error of its case meets rejects, at the
/// annotation, with the annotation's category and the local code
/// `annotation.unmet`.
#[test]
fn an_annotation_no_error_meets_rejects() {
    let unmet = CASES.replace(
        "\"a\\q\"\n\n# expect-error(type",
        "\"a\\n\"\n\n# expect-error(type",
    );
    assert_ne!(unmet, CASES);
    let (root, file) = tree("check_unmet", &unmet);
    let output = hgl(&["check", &argument(&root)]);
    assert_eq!(output.status.code(), Some(1));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("rejection cases: 2 passed, 1 failed; 2 errors expected\n"),
        "{stdout}"
    );
    let stderr = text(&output.stderr);
    assert!(
        stderr.starts_with(&format!(
            "error[parse/annotation.unmet]: this annotation expects parse/string.unknown_escape \
             on line 8, and the rejection case `{file}:8 const fn bad_escape` reports none there\n"
        )),
        "{stderr}"
    );
    assert!(stderr.contains(&format!("┌─ {file}:7:1\n")), "{stderr}");
    let (_, report) = json(&root);
    let entry = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["code"] == "annotation.unmet")
        .unwrap();
    assert_eq!(entry["catalogued"], false);
    assert_eq!(entry["expected"], false);
    assert_eq!(entry["rule"], "TST-13");
}

/// TST-13: an error inside a rejection owner that no annotation of it
/// expects rejects, as reported, with a note naming the case.
#[test]
fn an_unexpected_error_in_an_owner_rejects() {
    let unexpected = CASES.replace(
        "    assert \"a\\q\" == \"a\"\n",
        "    assert \"a\\q\" == \"a\"\n    assert 1 == \"one\"\n",
    );
    assert_ne!(unexpected, CASES);
    let (root, _) = tree("check_unexpected", &unexpected);
    let output = hgl(&["check", &argument(&root)]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(
        stderr.starts_with("error[operator/operator.no_candidate]:"),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "= reported by the rejection case `demo.cases::rejected`, and no annotation of it \
             expects this (TST-13)\n"
        ),
        "{stderr}"
    );
    assert!(
        text(&output.stdout).contains("rejection cases: 2 passed, 1 failed; 3 errors expected\n"),
        "{}",
        text(&output.stdout)
    );
}

/// TST-12, TST-14: invalid metadata, and an annotation that applies to a
/// line nothing owns, reject with the local code `annotation.invalid`;
/// no case is then checked.
#[test]
fn invalid_metadata_rejects() {
    for (test, invalid) in [
        (
            "check_invalid_form",
            "# expect-error(type \"type.mismatch\")\n",
        ),
        (
            "check_invalid_owner",
            "\n# expect-error(type, \"type.mismatch\")\n\n",
        ),
    ] {
        let cases = CASES.replace("const fn kept()", &format!("{invalid}const fn kept()"));
        let (root, file) = tree(test, &cases);
        let output = hgl(&["check", &argument(&root)]);
        assert_eq!(output.status.code(), Some(1), "{test}");
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with("error[parse/annotation.invalid]:"),
            "{test}: {stderr}"
        );
        assert!(stderr.contains(&format!("┌─ {file}:")), "{test}: {stderr}");
        assert!(stderr.contains("= rule TST-14\n"), "{test}: {stderr}");
        assert!(
            !text(&output.stdout).contains("rejection cases"),
            "{test}: {}",
            text(&output.stdout)
        );
    }
}

/// `hgl build` checks a program as `hgl check` does (TST-13): the tree
/// whose cases match gets as far as its build, which here has no SDK,
/// status 2; with an annotation no error meets it is rejected, status 1.
#[test]
fn build_leaves_matched_cases_out_and_rejects_a_failed_one() {
    let (root, _) = tree("build_matches", CASES);
    let missing = argument(&root.join("no-such-sdk"));
    let build = |root: &std::path::Path| {
        hgl_with(
            &["build", &argument(root), "--target", "hgraph"],
            &[("HGL_HGRAPH_SDK", &missing)],
        )
    };
    let output = build(&root);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert!(
        text(&output.stderr).contains("no-such-sdk"),
        "{}",
        text(&output.stderr)
    );

    let unmet = CASES.replace(
        "\"a\\q\"\n\n# expect-error(type",
        "\"a\\n\"\n\n# expect-error(type",
    );
    let (root, _) = tree("build_unmet", &unmet);
    let output = build(&root);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stderr).starts_with("error[parse/annotation.unmet]:"),
        "{}",
        text(&output.stderr)
    );
}

/// `hgl run` of `application` in the tree at `root`, with an SDK named that
/// is not there: an accepted program gets as far as its build, status 2.
fn run_without_sdk(root: &std::path::Path, application: &str) -> std::process::Output {
    let missing = argument(&root.join("no-such-sdk"));
    hgl_with(
        &[
            "run",
            &argument(root),
            "--application",
            application,
            "--target",
            "hgraph",
        ],
        &[("HGL_HGRAPH_SDK", &missing)],
    )
}

/// TST-13: one rejection case on the path does not reject an unrelated
/// application (#1940): `hgl run` gets as far as its build, which here
/// has no SDK, status 2, and does not say the program is rejected.
#[test]
fn run_is_not_stopped_by_a_matched_case_elsewhere() {
    let (root, _) = tree("run_matches", CASES);
    let output = run_without_sdk(&root, "demo.ticks.backtest");
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "");
    assert!(
        text(&output.stderr).contains("demo.ticks.backtest was not run: HGL_HGRAPH_SDK names"),
        "{}",
        text(&output.stderr)
    );
}

/// TST-13: `hgl doc` and `hgl emit` leave a rejection owner out of what
/// they write, and accept the tree.
#[test]
fn doc_and_emit_leave_owners_out() {
    let (root, _) = tree("doc_emit", CASES);
    let out = root.join("doc.json");
    let output = hgl(&[
        "doc",
        &argument(&root),
        "--format",
        "json",
        "--private",
        "--out",
        &argument(&out),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let written: String = std::fs::read_dir(&out)
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    assert!(written.contains("\"kept\""), "{written}");
    assert!(!written.contains("bad_escape"), "{written}");
    assert!(!written.contains("\"mixed\""), "{written}");

    let emitted = root.join("emitted");
    let output = hgl(&["emit", &argument(&root), "--out", &argument(&emitted)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let unit = std::fs::read_to_string(emitted.join("modules/mod-demo-cases.cpp")).unwrap();
    assert!(unit.contains("kept_hgl"), "{unit}");
    assert!(!unit.contains("bad_escape"), "{unit}");
}

/// The owner's case on #1940: the compiler's own examples hold a
/// rejection case (`generic_stats.hgl`, `mixed_currencies`), and it does
/// not reject `examples.backtest_and_live.backtest`, which gets as far
/// as its build: here no SDK, status 2.
#[test]
fn an_example_application_runs_beside_the_examples_rejection_case() {
    let examples = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples");
    let missing = argument(&scratch("examples_run").join("no-such-sdk"));
    let output = hgl_with(
        &[
            "run",
            "--application",
            "examples.backtest_and_live.backtest",
            "--target",
            "hgraph",
            "--",
            &argument(&examples),
        ],
        &[("HGL_HGRAPH_SDK", &missing)],
    );
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "");
    assert!(
        text(&output.stderr)
            .contains("examples.backtest_and_live.backtest was not run: HGL_HGRAPH_SDK names"),
        "{}",
        text(&output.stderr)
    );
}

/// Writes `files`, each a name and its text, into a scratch directory,
/// and gives `hgl check` of it: its status and its standard output.
fn check_files(test: &str, files: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let root = scratch(test);
    for (name, text) in files {
        write(&root, name, text);
    }
    let output = hgl(&["check", &argument(&root)]);
    (
        output.status.code(),
        text(&output.stdout),
        text(&output.stderr),
    )
}

/// TIME-12: a key of the global store keeps one type in the whole
/// program, and a case is checked beside every module that uses the
/// store, imported or not (TST-13).
#[test]
fn a_store_key_case_meets_another_modules_key() {
    let (status, stdout, stderr) = check_files(
        "store_key_across_modules",
        &[
            (
                "a.hgl",
                concat!(
                    "module demo.a\n\n",
                    "fn stored(reading: i64) -> i64 {\n",
                    "    inject global_state\n",
                    "    when {\n",
                    "        put(global_state, \"demo.reading\", reading)\n",
                    "        return reading\n",
                    "    }\n",
                    "}\n",
                ),
            ),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "fn stored_as_text(reading: i64) -> i64 {\n",
                    "    inject global_state\n",
                    "    when {\n",
                    "        # expect-error(injectable, \"store.key_type\")\n",
                    "        put(global_state, \"demo.reading\", \"text\")\n",
                    "        return reading\n",
                    "    }\n",
                    "}\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// GEN-4b, GEN-6: a candidate of a core operator stands for every module
/// that calls the operator, imported or not. A case whose error comes of
/// two other modules' candidates, which tie, is checked beside both
/// (TST-13).
#[test]
fn a_case_meets_other_modules_candidates_of_a_core_operator() {
    let candidate = |module: &str| {
        format!("module {module}\n\nimpl const fn add_(lhs: i64, rhs: str) -> i64 => lhs\n")
    };
    let (a, c) = (candidate("demo.a"), candidate("demo.c"));
    let (status, stdout, stderr) = check_files(
        "core_candidate_across_modules",
        &[
            ("a.hgl", &a),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "# expect-error(operator, \"operator.ambiguous\")\n",
                    "const fn uses() -> i64 => 1 + \"x\"\n",
                ),
            ),
            ("c.hgl", &c),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A case is checked beside the whole program: a module with a
/// candidate of a core operator, and the modules it imports, are with an
/// unrelated module's case (UNIT-2, GEN-4b, TST-13).
#[test]
fn a_case_meets_what_a_core_operator_candidate_imports() {
    let (status, stdout, stderr) = check_files(
        "core_candidate_imports",
        &[
            (
                "types.hgl",
                "module demo.types\n\nexport const fn one() -> i64 => 1\n",
            ),
            (
                "g.hgl",
                concat!(
                    "module demo.g\n\n",
                    "use demo.types::{one}\n\n",
                    "impl const fn add_(lhs: i64, rhs: str) -> i64 => one()\n",
                ),
            ),
            (
                "c.hgl",
                concat!(
                    "module demo.c\n\n",
                    "# expect-error(type, \"type.mismatch\")\n",
                    "const fn wrong() -> i64 => true\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A case is checked beside the whole program: `demo.a`'s candidate
/// meets `demo.b`'s call, both of `demo.types`' operator, which `demo.g`,
/// with a candidate of a core operator, imports too (UNIT-2, GEN-4b,
/// TST-13).
#[test]
fn modules_joined_through_a_global_module_meet() {
    let (status, stdout, stderr) = check_files(
        "joined_through_global",
        &[
            (
                "types.hgl",
                "module demo.types\n\nexport operator taste<T>(value: T) -> i64\n",
            ),
            (
                "g.hgl",
                concat!(
                    "module demo.g\n\n",
                    "use demo.types::{taste}\n\n",
                    "impl const fn add_(lhs: i64, rhs: str) -> i64 => lhs\n",
                ),
            ),
            (
                "a.hgl",
                concat!(
                    "module demo.a\n\n",
                    "use demo.types::{taste}\n\n",
                    "impl const fn taste(value: str) -> i64 => 1\n",
                ),
            ),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "use demo.types::{taste}\n\n",
                    "impl const fn taste(value: str) -> i64 => 2\n\n",
                    "# expect-error(operator, \"operator.ambiguous\")\n",
                    "const fn uses() -> i64 => taste(\"x\")\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A case is checked beside the whole program: here `demo.a` gives the
/// candidate that `demo.g`'s own candidate of a core operator calls, and
/// `demo.c`'s case is checked with both (GEN-4b, TST-13).
#[test]
fn a_case_meets_the_candidates_a_global_module_calls() {
    let (status, stdout, stderr) = check_files(
        "global_calls_importer",
        &[
            (
                "g.hgl",
                concat!(
                    "module demo.g\n\n",
                    "export operator helper(x: str) -> i64\n\n",
                    "impl const fn add_(lhs: i64, rhs: str) -> i64 => helper(rhs)\n",
                ),
            ),
            (
                "a.hgl",
                concat!(
                    "module demo.a\n\n",
                    "use demo.g::{helper}\n\n",
                    "impl const fn helper(x: str) -> i64 => 1\n",
                ),
            ),
            (
                "c.hgl",
                concat!(
                    "module demo.c\n\n",
                    "# expect-error(type, \"type.mismatch\")\n",
                    "const fn wrong() -> i64 => true\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A `native impl` candidate of a core operator is a candidate as an
/// `impl` one is, and meets every case (NATIVE-1, GEN-6, TST-13).
#[test]
fn a_case_meets_another_modules_native_candidate_of_a_core_operator() {
    let (status, stdout, stderr) = check_files(
        "native_core_candidate",
        &[
            (
                "a.hgl",
                "module demo.a\n\nnative impl const fn add_(lhs: i64, rhs: str) -> i64\n",
            ),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "# expect-error(operator, \"operator.ambiguous\")\n",
                    "const fn uses() -> i64 => 1 + \"x\"\n",
                ),
            ),
            (
                "c.hgl",
                "module demo.c\n\nimpl const fn add_(lhs: i64, rhs: str) -> i64 => lhs\n",
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A module with an operator, and a test whose candidate of it declares the
/// option `mode` as a generic value parameter (GEN-6, TST-1).
const TEST_CANDIDATE: &str = concat!(
    "module demo.a\n\n",
    "export operator taste<T>(value: T) -> i64\n",
    "impl const fn taste<T>(value: T) -> i64 => 0\n\n",
    "test generic_option {\n",
    "    impl const fn taste<const mode: i64 = 3>(value: i64) -> i64 => mode\n",
    "    assert true\n",
    "}\n",
);

/// GEN-6, TST-1: a module's candidate and a candidate in another
/// module's test share an option, and the case of the importing module is
/// checked beside that test (TST-13).
#[test]
fn a_case_meets_another_modules_test_candidate() {
    let (status, stdout, stderr) = check_files(
        "test_candidate_across_modules",
        &[
            ("a.hgl", TEST_CANDIDATE),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "use demo.a::{taste}\n\n",
                    "# expect-error(operator, \"impl.option_kind\")\n",
                    "impl const fn taste{mode: i64 = 4}(value: str) -> i64 => mode\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A module whose documentation example gives a candidate of its
/// operator, with plain examples beside it (SDOC-9, GEN-6).
const EXAMPLE_CANDIDATE: &str = concat!(
    "module demo.a\n\n",
    "/** One.\n\nExamples:\n    ```hgl\n    assert one() == 1\n    ```\n*/\n",
    "export const fn one() -> i64 => 1\n\n",
    "/** Two.\n\nExamples:\n    ```hgl\n    assert two() == 2\n    ```\n*/\n",
    "export const fn two() -> i64 => 2\n\n",
    "/** Tastes a value.\n\nExamples:\n    ```hgl\n",
    "    impl const fn taste<const mode: i64 = 3>(value: i64) -> i64 => mode\n",
    "    assert true\n    ```\n*/\n",
    "export operator taste<T>(value: T) -> i64\n",
    "impl const fn taste<T>(value: T) -> i64 => 0\n",
);

/// A case whose candidate shares an option with the example's
/// candidate, and gives it another kind (GEN-6).
const EXAMPLE_CANDIDATE_CASE: &str = concat!(
    "module demo.b\n\n",
    "use demo.a::{taste}\n\n",
    "# expect-error(operator, \"impl.option_kind\")\n",
    "impl const fn taste{mode: i64 = 4}(value: str) -> i64 => mode\n",
);

/// GEN-6, SDOC-9: a documentation example is a test, and another
/// module's case is checked beside one that gives a candidate, plain
/// examples with it.
#[test]
fn a_case_meets_another_modules_example_candidate() {
    let (status, stdout, stderr) = check_files(
        "example_candidate_across_modules",
        &[
            ("a.hgl", EXAMPLE_CANDIDATE),
            ("b.hgl", EXAMPLE_CANDIDATE_CASE),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// UNIT-2, UNIT-11: core may import a module, and every case meets core,
/// so it meets what core imports too (TST-13).
#[test]
fn a_case_meets_what_core_imports() {
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    assert!(
        core.is_dir(),
        "no core sources; run `git submodule update --init`"
    );
    let root = scratch("core_imports");
    let extra = write(
        &root,
        "extra.hgl",
        concat!(
            "module core part extra\n\n",
            "use demo.dep::{unique_helper}\n\n",
            "const fn extra_one() -> i64 => unique_helper()\n",
        ),
    );
    let dep = write(
        &root,
        "dep.hgl",
        "module demo.dep\n\nexport const fn unique_helper() -> i64 => 1\n",
    );
    let c = write(
        &root,
        "c.hgl",
        concat!(
            "module demo.c\n\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn wrong() -> i64 => true\n",
        ),
    );
    let output = hgl(&["check", &argument(&core), &extra, &dep, &c]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// GEN-4b, TST-13: a case is checked beside another module's tests. Its
/// candidate makes the call in `demo.a`'s test ambiguous, and so the case
/// fails, though its own annotation is met.
#[test]
fn a_case_meets_another_modules_test_that_calls_its_candidate() {
    let (status, stdout, stderr) = check_files(
        "test_calls_candidate",
        &[
            (
                "a.hgl",
                concat!(
                    "module demo.a\n\n",
                    "impl const fn add_(lhs: i64, rhs: str) -> i64 => lhs\n\n",
                    "test reads {\n",
                    "    assert (1 + \"x\") == 1\n",
                    "}\n",
                ),
            ),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "# expect-error(type, \"type.mismatch\")\n",
                    "impl const fn add_(lhs: i64, rhs: str) -> i64 => \"text\"\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(1), "{stdout}{stderr}");
    assert!(stderr.contains("operator.ambiguous"), "{stderr}");
    assert!(
        stderr.contains("reported by the rejection case"),
        "{stderr}"
    );
}

/// TIME-12, CAP-6: a generic writer of the store binds its key's type in
/// each instance, and another module's test may be the only one. A case
/// that writes the key with another type is checked beside it.
#[test]
fn a_case_meets_another_modules_test_that_instantiates_a_store_use() {
    let (status, stdout, stderr) = check_files(
        "test_instantiates_store",
        &[
            (
                "a.hgl",
                concat!(
                    "module demo.a\n\n",
                    "fn save<V>(const key: str, const value: V) {\n",
                    "    inject global_state\n",
                    "    put(global_state, key, value)\n",
                    "}\n\n",
                    "test calls { eval save(key: \"demo.k\", value: 7) }\n",
                ),
            ),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "fn stored_as_text(reading: i64) -> i64 {\n",
                    "    inject global_state\n",
                    "    when {\n",
                    "        # expect-error(injectable, \"store.key_type\")\n",
                    "        put(global_state, \"demo.k\", \"text\")\n",
                    "        return reading\n",
                    "    }\n",
                    "}\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// TIME-12, CAP-6: a module may take the store as a parameter, and
/// never name `global_state`. A case is checked beside such a module's
/// use of the key.
#[test]
fn a_case_meets_a_store_use_through_a_parameter() {
    let (status, stdout, stderr) = check_files(
        "store_through_parameter",
        &[
            (
                "a.hgl",
                concat!(
                    "module demo.a\n\n",
                    "const fn save(s: GlobalState) {\n",
                    "    put(s, \"demo.k\", 7)\n",
                    "}\n",
                ),
            ),
            (
                "b.hgl",
                concat!(
                    "module demo.b\n\n",
                    "const fn clash(s: GlobalState) {\n",
                    "    # expect-error(injectable, \"store.key_type\")\n",
                    "    put(s, \"demo.k\", \"text\")\n",
                    "}\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A case of core, given as source, is checked beside every module: here
/// it is ambiguous only with another module's candidate (UNIT-11, GEN-6).
#[test]
fn a_case_of_core_meets_every_module() {
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    assert!(
        core.is_dir(),
        "no core sources; run `git submodule update --init`"
    );
    let root = scratch("core_case");
    write(
        &root,
        "a.hgl",
        "module demo.a\n\nimpl const fn add_(lhs: i64, rhs: str) -> i64 => lhs\n",
    );
    let extra = write(
        &root,
        "extra.hgl",
        concat!(
            "module core part extra\n\n",
            "impl const fn add_(lhs: i64, rhs: str) -> i64 => lhs\n\n",
            "# expect-error(operator, \"operator.ambiguous\")\n",
            "const fn uses() -> i64 => 1 + \"x\"\n",
        ),
    );
    let a = argument(&root.join("a.hgl"));
    let output = hgl(&["check", &argument(&core), &extra, &a]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// A program whose tests alone are rejected: two test candidates of one
/// operator give their option two kinds (GEN-6, TST-1), with an unrelated
/// rejection case beside them.
const TESTS_REJECTED: &str = concat!(
    "module demo.tasting\n\n",
    "export operator taste<T>(value: T) -> i64\n",
    "impl const fn taste<T>(value: T) -> i64 => 0\n\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "const fn wrong() -> i64 => \"text\"\n\n",
    "test generic_option {\n",
    "    impl const fn taste<const mode: i64 = 3>(value: i64) -> i64 => mode\n",
    "    assert true\n",
    "}\n\n",
    "test parameter_option {\n",
    "    impl const fn taste{mode: i64 = 4}(value: i64) -> i64 => mode\n",
    "    assert true\n",
    "}\n",
);

/// An application of its own, that no module of a test's tree is part of.
const UNRELATED: &str = concat!(
    "application demo.unrelated\n\n",
    "fn started() -> i64 => 1\n\n",
    "eval started()\n",
);

/// `hgl build` of the tree at `root`, with an SDK named that is not there:
/// an accepted program gets as far as its build, status 2.
fn build_without_sdk(root: &std::path::Path) -> std::process::Output {
    let missing = argument(&root.join("no-such-sdk"));
    hgl_with(
        &["build", &argument(root), "--target", "hgraph"],
        &[("HGL_HGRAPH_SDK", &missing)],
    )
}

/// `hgl emit` of the tree at `root`, into a directory of it.
fn emit(root: &std::path::Path) -> std::process::Output {
    let out = argument(&root.join("emitted"));
    hgl(&["emit", &argument(root), "--out", &out])
}

/// TST-24, GEN-6: an error that only the candidates of tests cause rejects
/// `build` and `run` as it does `check` and `emit`, here with an application
/// that has no part of the module, and runs no case of `hgl test` (#5707).
#[test]
fn what_the_candidates_of_tests_reject_rejects_every_command() {
    let root = scratch("tests_view_rejected");
    write(&root, "tasting.hgl", TESTS_REJECTED);
    write(&root, "unrelated.hgl", UNRELATED);
    for (command, output) in [
        ("check", hgl(&["check", &argument(&root)])),
        ("emit", emit(&root)),
        ("build", build_without_sdk(&root)),
        ("run", run_without_sdk(&root, "demo.unrelated")),
    ] {
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{command}: {stderr}");
        assert_eq!(
            stderr.matches("error[operator/impl.option_kind]").count(),
            1,
            "{command}: {stderr}"
        );
    }
    let tested = hgl(&["test", &argument(&root), "--rejections-only"]);
    assert_eq!(tested.status.code(), Some(1));
    assert_eq!(text(&tested.stdout), "no case was run\n");
}

/// TST-1, TST-24: the candidates of two modules' tests are never in one
/// view, so an option may have another kind in each, and a build goes on.
#[test]
fn a_build_accepts_the_option_kinds_of_two_modules_tests() {
    let root = scratch("tests_view_accepted");
    write(&root, "a.hgl", TEST_CANDIDATE);
    write(
        &root,
        "b.hgl",
        concat!(
            "module demo.b\n\n",
            "use demo.a::{taste}\n\n",
            "test parameter_option {\n",
            "    impl const fn taste{mode: i64 = 4}(value: i64) -> i64 => mode\n",
            "    assert true\n",
            "}\n",
        ),
    );
    let built = build_without_sdk(&root);
    let stderr = text(&built.stderr);
    assert_eq!(built.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("no-such-sdk"), "{stderr}");
}

/// TST-14, TST-24: an error that a named test has with every owner left out
/// is the surviving source's for a build too, and no case is then checked:
/// the unmet annotation beside it is not reported.
#[test]
fn a_rejected_tests_view_stops_the_cases_of_a_build() {
    let root = scratch("tests_view_rejected_unmet");
    write(&root, "tasting.hgl", TESTS_REJECTED);
    write(&root, "other.hgl", UNMET);
    let built = build_without_sdk(&root);
    let stderr = text(&built.stderr);
    assert_eq!(built.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("impl.option_kind"), "{stderr}");
    assert!(!stderr.contains("annotation.unmet"), "{stderr}");
}

/// A module of one case, whose annotation no error meets.
const UNMET: &str = concat!(
    "module demo.other\n\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "const fn correct() -> i64 => 42\n",
);

/// SDOC-6, TST-13: an error that only an example causes, here at a candidate
/// outside it, rejects `check` and not a build. The build still checks its
/// cases, each by its own errors: an unmet annotation beside it rejects.
#[test]
fn a_build_checks_its_cases_beside_a_view_its_examples_reject() {
    let root = scratch("examples_view_rejected");
    write(&root, "a.hgl", EXAMPLE_CANDIDATE);
    let surviving =
        EXAMPLE_CANDIDATE_CASE.replace("# expect-error(operator, \"impl.option_kind\")\n", "");
    assert_ne!(surviving, EXAMPLE_CANDIDATE_CASE);
    write(&root, "b.hgl", &surviving);
    let checked = hgl(&["check", &argument(&root)]);
    assert_eq!(checked.status.code(), Some(1));
    assert!(
        text(&checked.stderr).contains("error[operator/impl.option_kind]"),
        "{}",
        text(&checked.stderr)
    );
    let built = build_without_sdk(&root);
    assert_eq!(built.status.code(), Some(2), "{}", text(&built.stderr));

    write(&root, "other.hgl", UNMET);
    let built = build_without_sdk(&root);
    let stderr = text(&built.stderr);
    assert_eq!(built.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("error[type/annotation.unmet]"), "{stderr}");
    assert!(!stderr.contains("impl.option_kind"), "{stderr}");
}

/// `examples.owner_breaks_example` of TST-24: the rejected candidate makes
/// the call of the operator's example ambiguous.
const OWNER_BREAKS_EXAMPLE: &str = concat!(
    "module examples.owner_breaks_example\n\n",
    "/**\nName the candidate that a call selects.\n\nExamples:\n    ~~~hgl\n",
    "    let n: i64 = 1\n",
    "    assert both(n, n) == \"first\"\n",
    "    ~~~\n*/\n",
    "operator both<A, B>(a: A, b: B) -> str\n\n",
    "impl const fn both<T>(a: T, b: any) -> str => \"first\"\n\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "impl const fn both(a: any, b: i64) -> str => 2\n",
);

/// Asserts that the tree at `root`, which has [`UNRELATED`] beside a module,
/// is rejected with `code` by the commands that read examples, and by none of
/// `emit`, `build` and `run` (TST-24, SDOC-6). Gives what each of the first
/// printed.
fn only_readers_of_examples_report(root: &std::path::Path, code: &str) -> Vec<String> {
    let out = argument(&root.join("doc.json"));
    let tree = argument(root);
    let readers = [
        vec!["check", &tree],
        vec!["doc", &tree, "--format", "json", "--out", &out],
        vec!["test", &tree, "--rejections-only"],
    ];
    let printed = readers.map(|arguments| {
        let output = hgl(&arguments);
        let printed = format!("{}{}", text(&output.stdout), text(&output.stderr));
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {printed}");
        assert!(printed.contains(code), "{arguments:?}: {printed}");
        printed
    });
    for (command, output, status) in [
        ("emit", emit(root), 0),
        ("build", build_without_sdk(root), 2),
        ("run", run_without_sdk(root, "demo.unrelated"), 2),
    ] {
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(status), "{command}: {stderr}");
        assert!(!stderr.contains(code), "{command}: {stderr}");
    }
    printed.into()
}

/// TST-24, SDOC-6: an error that a rejection owner causes in an example of
/// the surviving source is its case's for `check`, `doc` and `test`, and
/// nobody's for `emit`, `build` and `run` (#5660).
#[test]
fn an_owner_that_breaks_an_example_rejects_only_readers_of_examples() {
    let root = scratch("owner_breaks_example");
    write(&root, "module.hgl", OWNER_BREAKS_EXAMPLE);
    write(&root, "unrelated.hgl", UNRELATED);
    let printed = only_readers_of_examples_report(&root, "operator.ambiguous");
    for stderr in &printed[..2] {
        assert!(
            stderr.contains("error[operator/operator.ambiguous]"),
            "{stderr}"
        );
        assert!(
            stderr.contains("reported by the rejection case"),
            "{stderr}"
        );
    }
}

/// TST-24, SDOC-6: what the cheat sheet's row of `matched` says of its source.
/// The example's call is accepted as written, and with two integers the
/// rejected candidate makes it ambiguous (#5839).
#[test]
fn the_cheat_sheets_example_is_ambiguous_as_its_row_says() {
    let sheet = include_str!("../../../docs/cheat-sheet/tests.hgl").replace("\r\n", "\n");
    let last = "impl const fn matched<T>(a: T, b: i64) -> str => 2\n";
    let end = sheet.find(last).expect("the row's candidate") + last.len();
    let operator = sheet[..end]
        .find("operator matched<")
        .expect("its operator");
    let start = sheet[..operator].rfind("/**\n").expect("its comment");
    let shown = format!("module demo.sheet\n\n{}", &sheet[start..end]);
    let root = scratch("cheat_sheet_example");
    write(&root, "unrelated.hgl", UNRELATED);
    write(&root, "module.hgl", &shown);
    let checked = hgl(&["check", &argument(&root)]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stderr));

    let broken = shown.replace("matched(1, \"tea\")", "matched(1, 1)");
    assert_ne!(broken, shown);
    write(&root, "module.hgl", &broken);
    only_readers_of_examples_report(&root, "operator.ambiguous");
}

/// GEN-6, TST-24, SDOC-6: a conflict that an example's candidate causes is the
/// example's, though the other candidate is a named test's and the report
/// stands there (#5839).
#[test]
fn an_examples_option_kind_against_a_named_test_rejects_only_readers_of_examples() {
    let root = scratch("example_against_test");
    let module = format!(
        "{EXAMPLE_CANDIDATE}\ntest parameter_option {{\n    \
         impl const fn taste{{mode: i64 = 4}}(value: str) -> i64 => mode\n    \
         assert true\n}}\n"
    );
    write(&root, "module.hgl", &module);
    write(&root, "unrelated.hgl", UNRELATED);
    only_readers_of_examples_report(&root, "impl.option_kind");
}

/// TST-24, TST-13: an error that an owner causes in a named test that is no
/// example is its case's for every command.
#[test]
fn an_owner_that_breaks_a_named_test_rejects_every_command() {
    let root = scratch("owner_breaks_test");
    let module = format!(
        "{OWNER_BREAKS_EXAMPLE}\ntest selects {{\n    let n: i64 = 1\n    \
         assert both(n, n) == \"first\"\n}}\n"
    );
    write(&root, "module.hgl", &module);
    write(&root, "unrelated.hgl", UNRELATED);
    for (command, output, errors) in [
        // The example's call and the test's.
        ("check", hgl(&["check", &argument(&root)]), 2),
        ("emit", emit(&root), 1),
        ("build", build_without_sdk(&root), 1),
        ("run", run_without_sdk(&root, "demo.unrelated"), 1),
    ] {
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{command}: {stderr}");
        assert_eq!(
            stderr.matches("error[operator/operator.ambiguous]").count(),
            errors,
            "{command}: {stderr}"
        );
    }
}

/// SDOC-9, TST-13: a production build and `hgl emit` check each case with
/// the documentation examples, which neither builds nor writes: the
/// example's candidate meets the case's annotation.
#[test]
fn build_and_emit_check_cases_with_the_examples() {
    let root = scratch("examples_for_production");
    write(&root, "a.hgl", EXAMPLE_CANDIDATE);
    write(&root, "b.hgl", EXAMPLE_CANDIDATE_CASE);
    let missing = argument(&root.join("no-such-sdk"));
    let built = hgl_with(
        &["build", &argument(&root), "--target", "hgraph"],
        &[("HGL_HGRAPH_SDK", &missing)],
    );
    assert_eq!(built.status.code(), Some(2), "{}", text(&built.stderr));
    assert!(
        text(&built.stderr).contains("no-such-sdk"),
        "{}",
        text(&built.stderr)
    );
    let emitted = root.join("emitted");
    let output = hgl(&["emit", &argument(&root), "--out", &argument(&emitted)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
}

/// TST-23, TST-19: a case is checked beside every module of the source,
/// though no `use` connects its file to one. Here a module has the path that
/// the annotated application takes (`examples.shared_path`).
#[test]
fn a_case_meets_a_module_that_no_use_connects() {
    let (status, stdout, stderr) = check_files(
        "case_beside_an_unconnected_module",
        &[
            (
                "module.hgl",
                "module examples.shared_path\n\nexport const fn one() -> i64 => 1\n",
            ),
            (
                "application.hgl",
                concat!(
                    "# expect-error(module, \"application.duplicate_path\")\n",
                    "application examples.shared_path\n\n",
                    "fn started() -> i64 => 1\n\n",
                    "eval started()\n",
                ),
            ),
        ],
    );
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("rejection cases: 1 passed, 0 failed; 1 error expected\n"),
        "{stdout}"
    );
}

/// TST-25: a file whose annotation no error matches rejects the run of an
/// application whose program does not have that file
/// (`examples.unrelated_application`).
#[test]
fn a_failed_file_rejects_the_run_of_an_unrelated_application() {
    let root = scratch("failed_file_elsewhere");
    write(
        &root,
        "case.hgl",
        concat!(
            "module examples.unrelated_case\n\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn wrong() -> i64 => 1\n",
        ),
    );
    write(
        &root,
        "application.hgl",
        concat!(
            "application examples.unrelated_application\n\n",
            "fn started() -> i64 => 1\n\n",
            "eval started()\n",
        ),
    );
    let output = run_without_sdk(&root, "examples.unrelated_application");
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("error[type/annotation.unmet]"), "{stderr}");
}

/// TST-24, SDOC-6: an example that the analyser rejects, here an assertion
/// that is no `bool` (TST-4), rejects `hgl check` and not `hgl emit`
/// (`examples.test_outside_run`).
#[test]
fn an_example_of_the_wrong_type_rejects_check_and_not_emit() {
    let root = scratch("example_outside_run");
    write(
        &root,
        "one.hgl",
        concat!(
            "module examples.test_outside_run\n\n",
            "/**\nGive one.\n\nExamples:\n    ~~~hgl\n    assert one()\n    ~~~\n*/\n",
            "export const fn one() -> i64 => 1\n\n",
            "test fails { assert one() == 2 }\n",
        ),
    );
    let checked = hgl(&["check", &argument(&root)]);
    assert_eq!(checked.status.code(), Some(1), "{}", text(&checked.stdout));
    let stderr = text(&checked.stderr);
    // The fence is parsed, and its assertion is what rejects.
    assert!(stderr.contains("error[type/type.mismatch]"), "{stderr}");
    assert!(
        stderr.contains("an `assert` takes a `bool`, and this is `i64`"),
        "{stderr}"
    );
    let out = argument(&root.join("emitted"));
    let emitted = hgl(&["emit", &argument(&root), "--out", &out]);
    assert_eq!(emitted.status.code(), Some(0), "{}", text(&emitted.stderr));
}

/// `hgl check --json` keeps one source order, expected entries among the
/// others: a met annotation before an unmet one comes first.
#[test]
fn json_keeps_expected_entries_in_source_order() {
    let root = scratch("json_order");
    write(
        &root,
        "cases.hgl",
        concat!(
            "module demo.order\n\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn mixed() -> i64 => \"text\"\n\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn correct() -> i64 => 42\n",
        ),
    );
    let (status, report) = json(&root);
    assert_eq!(status, Some(1), "{report}");
    let codes: Vec<(&str, bool)> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["code"].as_str().unwrap(),
                entry["expected"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        codes,
        [("type.mismatch", true), ("annotation.unmet", false)],
        "{report}"
    );
}

/// A module whose documentation example the parser rejects: a helper
/// after the example's statements (SDOC-9).
const BROKEN_EXAMPLE: &str = concat!(
    "module demo.documented\n\n",
    "/** Doubles.\n\nExamples:\n    ```hgl\n",
    "    assert twice(2) == 4\n",
    "    const fn late() -> bool => true\n",
    "    ```\n*/\n",
    "export const fn twice(value: i64) -> i64 => value * 2\n",
);

/// SDOC-6, TST-13: a documentation example the parser rejects rejects
/// `hgl check`, which reads the examples, and neither a production build
/// nor `hgl emit`, which do not, with or without a rejection case beside
/// it; nor does it stop the case, whose unmet annotation still rejects.
#[test]
fn a_broken_example_rejects_check_but_not_build_emit_or_a_case() {
    let missing_sdk = |root: &std::path::Path| argument(&root.join("no-such-sdk"));
    let build = |root: &std::path::Path| {
        hgl_with(
            &["build", &argument(root), "--target", "hgraph"],
            &[("HGL_HGRAPH_SDK", &missing_sdk(root))],
        )
    };
    let emit = |root: &std::path::Path| {
        let out = argument(&root.join("emitted"));
        hgl(&["emit", &argument(root), "--out", &out])
    };
    for (name, cases) in [
        ("broken_example", None),
        ("broken_example_met", Some(CASES)),
    ] {
        let root = scratch(name);
        write(&root, "documented.hgl", BROKEN_EXAMPLE);
        if let Some(cases) = cases {
            write(&root, "ticks.hgl", TICKS);
            write(&root, "cases.hgl", cases);
        }
        let checked = hgl(&["check", &argument(&root)]);
        assert_eq!(checked.status.code(), Some(1), "{}", text(&checked.stdout));
        assert!(
            text(&checked.stderr).contains("a test helper must precede the test's statements"),
            "{}",
            text(&checked.stderr)
        );
        let built = build(&root);
        assert_eq!(built.status.code(), Some(2), "{}", text(&built.stderr));
        assert!(
            text(&built.stderr).contains("no-such-sdk"),
            "{}",
            text(&built.stderr)
        );
        let emitted = emit(&root);
        assert_eq!(emitted.status.code(), Some(0), "{}", text(&emitted.stderr));
    }

    let root = scratch("broken_example_unmet");
    write(&root, "documented.hgl", BROKEN_EXAMPLE);
    write(
        &root,
        "other.hgl",
        concat!(
            "module demo.other\n\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn correct() -> i64 => 42\n",
        ),
    );
    for output in [build(&root), emit(&root)] {
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains("error[type/annotation.unmet]"), "{stderr}");
        assert!(!stderr.contains("test helper"), "{stderr}");
    }
}

/// TST-13: a parser error in the documentation example of a rejection
/// owner is its case's, for a production build as for `hgl check`: no
/// annotation expects it, and the case fails. The example goes with its
/// owner (SDOC-9), so it is none of the surviving source's that TST-24
/// passes over.
#[test]
fn a_broken_example_of_an_owner_fails_its_case() {
    let root = scratch("broken_example_owned");
    write(
        &root,
        "owned.hgl",
        concat!(
            "module demo.owned\n\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "/** Mixed.\n\nExamples:\n    ```hgl\n",
            "    assert true\n",
            "    const fn late() -> bool => true\n",
            "    ```\n*/\n",
            "const fn mixed() -> i64 => \"text\"\n",
        ),
    );
    let missing = argument(&root.join("no-such-sdk"));
    let checked = hgl(&["check", &argument(&root)]);
    let built = hgl_with(
        &["build", &argument(&root), "--target", "hgraph"],
        &[("HGL_HGRAPH_SDK", &missing)],
    );
    for output in [checked, built] {
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(
            stderr.contains("a test helper must precede the test's statements"),
            "{stderr}"
        );
        assert!(
            stderr.contains("reported by the rejection case"),
            "{stderr}"
        );
    }
}
