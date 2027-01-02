//! Runs `hgl test` the way a user would.
//!
//! The programs are written by the tests when they run, into a scratch
//! directory of their own each.

mod common;

#[allow(dead_code)]
#[path = "common/cases.rs"]
mod cases;

use common::{argument, hgl, scratch, text, write};

/// TST-12 to TST-15: match each fixture result to the runner's source
/// inventory. These fixtures are outside the core gate's suites.
fn check_rejections(root: &std::path::Path) {
    use cases::{Suite, check_results};

    let json = root.join("results.json");
    let output = hgl(&[
        "test",
        &argument(root),
        "--rejections-only",
        "--results-json",
        &argument(&json),
    ]);
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    check_results(root, &json, Suite::Rejections, &[]);
}

/// TST-1, TST-13, ERR-9: the bad result type in a private candidate
/// accounts for the rejection on its own, even with a following statement.
#[test]
fn a_named_test_rejects_an_unfinished_candidate_once() {
    let root = scratch("test_candidate_tail");
    write(
        &root,
        "m.hgl",
        r#"module m
operator label(x: i64) -> str
test candidate_rejection {
    # expect-error(parse, "syntax.expected_token")
    impl const fn label(x: i64) -> 5 => "a"
    assert true
}
"#,
    );
    for command in ["check", "test"] {
        let output = hgl(&[command, &argument(&root)]);
        assert!(output.status.success(), "{command}: {output:?}");
        assert!(
            text(&output.stdout).contains("rejection cases: 1 passed, 0 failed"),
            "{command}: {output:?}"
        );
    }
}

/// TST-14: a result under the earlier name of a case is none of the case that
/// is written, though its kind and its place are as before.
#[test]
#[should_panic(expected = "unexpected, duplicate or misnamed case")]
fn a_renamed_case_needs_a_result_of_its_own() {
    let root = scratch("test_case_name");
    let named = |name: &str| {
        let text = format!(
            "module m\ntest {name} {{\n    # expect-error(parse, \"string.unknown_escape\")\n    \
             assert \"a\\q\" == \"a\"\n}}\n"
        );
        write(&root, "m.hgl", &text);
    };
    named("earlier");
    check_rejections(&root);
    named("later");
    let json = root.join("results.json");
    cases::check_results(&root, &json, cases::Suite::Rejections, &[]);
}

/// A program of rejection cases that pass, with one test to run.
const PASSING: &str = concat!(
    "module examples.rejection\n",
    "\n",
    "# expect-error(parse, \"string.unknown_escape\")\n",
    "const fn bad_escape() -> str => \"a\\q\"\n",
    "\n",
    "test rejected {\n",
    "    # expect-error(parse, \"string.unknown_escape\")\n",
    "    assert \"a\\q\" == \"a\"\n",
    "}\n",
    "\n",
    "test survives { assert true }\n",
);

/// TST-15: "A rejection-only run is valid", and succeeds when every case
/// passes. TST-14: "Report executed/rejected counts separately".
#[test]
fn a_rejection_only_run_that_passes_exits_zero() {
    let root = scratch("passing");
    let file = write(&root, "cases.hgl", PASSING);
    let stats = root.join("body-stats");
    let output = common::hgl_with(
        &["test", &argument(&root), "--rejections-only"],
        &[("HGL_BODY_TREE_STATS", &argument(&stats))],
    );
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:4 const fn bad_escape\n",
                "passed   rejection   examples.rejection::rejected\n",
                "rejection cases: 2 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );
    // TST-13: the two independent checks share one verified body tree.
    if cfg!(debug_assertions) {
        assert_eq!(std::fs::read_to_string(stats).unwrap().lines().count(), 1);
    }
}

/// TST-15: a result at the place of a case, under another module or name, is not
/// the result of that case (#5984).
#[test]
fn a_result_under_another_name_is_not_accepted() {
    use cases::{Suite, check_results};

    let root = scratch("misnamed_result");
    write(&root, "cases.hgl", PASSING);
    check_rejections(&root);
    let report = std::fs::read(root.join("results.json")).unwrap();
    for field in ["module", "name"] {
        let mut rows: serde_json::Value = serde_json::from_slice(&report).unwrap();
        rows[0][field] = "another".into();
        let changed = root.join(format!("{field}.json"));
        std::fs::write(&changed, rows.to_string()).unwrap();
        let check = || check_results(&root, &changed, Suite::Rejections, &[]).len();
        let refused = std::panic::catch_unwind(check).unwrap_err();
        let said = refused.downcast_ref::<String>().unwrap();
        assert!(said.contains("misnamed case"), "{field}: {said}");
    }
}

/// TST-15: "Success requires every selected executable and required
/// rejection case to pass." A test is run on a target, so a run that
/// selects one and names no target does not succeed: status 2, the
/// command could not run.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_test_that_cannot_be_run_is_not_a_success() {
    let root = scratch("not_run");
    let file = write(&root, "cases.hgl", PASSING);
    let json = root.join("results.json");
    let output = hgl(&["test", &argument(&root), "--results-json", &argument(&json)]);
    assert_eq!(output.status.code(), Some(2));
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(json).unwrap()).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        serde_json::json!({
            "module": "examples.rejection", "name": "bad_escape", "kind": "rejection",
            "outcome": "passed", "reason": null, "cause": null,
            "place": {"file": file, "line": 4, "column": 1}
        })
    );
    assert_eq!(rows[1]["name"], "rejected");
    assert_eq!(rows[2]["outcome"], "not_run");
    assert_eq!(rows[2]["reason"], hgl_runner::NO_TARGET);
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:4 const fn bad_escape\n",
                "passed   rejection   examples.rejection::rejected\n",
                "not run  executable  examples.rejection::survives\n",
                "rejection cases: 2 passed, 0 failed\n",
                "executable cases: 1 not run: no target was given to run a test on\n",
            ),
            file = file
        )
    );

    // TST-14: a selector names tests; the declaration-owned case runs
    // all the same.
    let selected = hgl(&["test", &argument(&root), "--test", "rejected"]);
    assert_eq!(selected.status.code(), Some(0));
    assert_eq!(
        text(&selected.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:4 const fn bad_escape\n",
                "passed   rejection   examples.rejection::rejected\n",
                "rejection cases: 2 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );
}

/// ERR-10: `hgl test` shows the warning of a dropped graph call, which
/// lowering finds, once: with no target, and with one that has no test to run.
#[test]
fn a_dropped_call_is_warned_of_by_a_test_run() {
    let root = scratch("dropped_call");
    write(
        &root,
        "dropped.hgl",
        concat!(
            "module m\n",
            "fn unused(x: i64) -> i64 {\n",
            "    when { return x + 1 }\n",
            "}\n",
            "fn entry(x: i64) -> i64 {\n",
            "    unused(x)\n",
            "    return x\n",
            "}\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn wrong() -> i64 => \"text\"\n",
        ),
    );
    let sources = argument(&root);
    for target in [&[][..], &["--target", "hgl-rust"]] {
        let mut arguments = vec!["test", &sources];
        arguments.extend(target);
        let output = hgl(&arguments);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{target:?}: {stderr}");
        assert_eq!(
            stderr.matches("warning[statement.no_effect]").count(),
            1,
            "{target:?}: {stderr}"
        );
        assert!(stderr.contains("dropped.hgl:6:5"), "{target:?}: {stderr}");
    }
}

/// FN-17, MESH-10: `hgl test` with no target asks lowering for its warnings
/// under the command's limits. Where `asked` has no instance, what the
/// application calls through it is not known, so nothing is told of the mesh.
#[test]
fn a_test_run_warns_under_the_limits_of_the_command() {
    let root = scratch("limited_warning");
    write(
        &root,
        "prices.hgl",
        concat!(
            "module prices\n",
            "export mesh price(id: str) -> result<f64, error> => ok(1.0)\n",
        ),
    );
    write(
        &root,
        "app.hgl",
        concat!(
            "application app\n",
            "use prices::{price}\n",
            "const fn same(id: str) -> str => id\n",
            "fn asked(f: const fn(str) -> str, id: str) -> result<f64, error> => price(f(id))\n",
            "fn entry() -> result<f64, error> => asked(same, \"a\")\n",
            "eval entry()\n",
        ),
    );
    let root = argument(&root);
    let warned = |limit: &[&str]| {
        let output = hgl(&[&["test", root.as_str()], limit].concat());
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{limit:?}: {stderr}");
        stderr.contains("mesh.no_ask")
    };
    assert!(warned(&[]));
    assert!(!warned(&["--instance-size-limit", "1"]));
}

/// GEN-7 and TST-13: the making call owns its instance rejection.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_instance_rejection_matches_its_making_call_annotation() {
    let root = scratch("instance_rejection");
    write(
        &root,
        "cases.hgl",
        r#"module examples.instance_rejection
operator choose<A, B>(left: A, right: B) -> i64
impl const fn choose<A, B>(left: A, right: B) -> i64 => 3
impl const fn choose<A>(left: A, right: i64) -> i64 => 1
impl const fn choose<B>(left: i64, right: B) -> i64 => 2

const fn wrapper<A, B>(left: A, right: B) -> i64 => choose(left, right)

test rejection {
    # expect-error(operator, "operator.ambiguous")
    assert wrapper(1, 1) == 1
}
"#,
    );
    let output = hgl(&["test", &argument(&root), "--rejections-only"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
    assert_eq!(
        text(&output.stdout),
        concat!(
            "passed   rejection   examples.instance_rejection::rejection\n",
            "rejection cases: 1 passed, 0 failed\n",
            "executable cases: none selected\n",
        )
    );
}

/// TST-13: a case fails when its errors and annotations do not match one
/// to one, and the output says which. TST-14: "A rejection mismatch fails
/// that case while other valid cases continue."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_failed_case_says_what_did_not_match_and_exits_one() {
    let root = scratch("failing");
    let file = write(
        &root,
        "cases.hgl",
        concat!(
            "module m\n",
            "fn scale() {}\n",
            "# expect-error(parse, \"string.unclosed\")\n",
            "const fn wrong_code() -> str => \"a\\q\"\n",
            "# expect-error(name, \"name.duplicate\")\n",
            "fn scale() {}\n",
            "# expect-error(parse, \"string.unknown_escape\")\n",
            "const fn right() -> str => \"a\\q\"\n",
            // TST-12: only a row of the catalogue can be expected. The
            // code for this compiler's own nesting limit is no row, so
            // no annotation meets it.
            "# expect-error(parse, \"syntax.expected_token\")\n",
            "const fn deep() -> i64 => ((((((1))))))\n",
        ),
    );
    let output = hgl(&["test", &argument(&root), "--nesting-limit", "4"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "FAILED   rejection   {file}:4 const fn wrong_code\n",
                "    expected parse/string.unclosed on line 4 of {file}: not reported\n",
                "    reported parse/string.unknown_escape at {file}:4:35, not expected: ",
                "unknown escape `\\q`\n",
                "passed   rejection   {file}:6 fn scale\n",
                "passed   rejection   {file}:8 const fn right\n",
                "FAILED   rejection   {file}:10 const fn deep\n",
                "    expected parse/syntax.expected_token on line 10 of {file}: not reported\n",
                "    reported parse/syntax.nesting_limit at {file}:10:31, not expected ",
                "(a compiler-local code, which no annotation can expect): ",
                "nesting deeper than 4 levels is not read\n",
                "rejection cases: 2 passed, 2 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );
}

/// TST-14: "Invalid metadata, ambiguous boundaries, or surviving-source
/// errors prevent execution."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn invalid_metadata_and_surviving_errors_stop_the_run() {
    let root = scratch("stopped");
    let file = write(
        &root,
        "cases.hgl",
        concat!(
            "module m\n",
            "# expect-error(parse, \"no.such_code\")\n",
            "fn a() {}\n",
            "# expect-error(parse, \"string.unknown_escape\")\n",
            "\n",
            "const fn stray() -> str => \"a\\q\"\n",
        ),
    );
    let json = root.join("prevented.json");
    let output = hgl(&["test", &argument(&root), "--results-json", &argument(&json)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!json.exists());
    assert_eq!(text(&output.stdout), "no case was run\n");
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "{file}:2:1: invalid `expect-error` annotation: the diagnostic catalogue has no \
             `no.such_code` in category `parse` (TST-12)\n"
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "{file}:4:1: this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)\n"
        )),
        "{stderr}"
    );
    // The error no annotation owns is shown as `hgl check` shows it.
    assert!(
        stderr.contains("error[parse/string.unknown_escape]"),
        "{stderr}"
    );
    assert!(stderr.contains(&format!("{file}:6:30")), "{stderr}");
}

/// TST-14: "Unknown selectors reject."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_unknown_selector_stops_the_run() {
    let root = scratch("selector");
    write(&root, "cases.hgl", PASSING);
    let output = hgl(&["test", &argument(&root), "--test", "missing"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "no case was run\n");
    assert_eq!(
        text(&output.stderr),
        "hgl: no test is named `missing` (TST-14)\n"
    );
}

/// TST-15: "A run with no cases supplies no conformance evidence."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_run_with_no_cases_says_so() {
    let root = scratch("none");
    write(&root, "m.hgl", "module m\nfn f() {}\n");
    let json = root.join("empty.json");
    let output = hgl(&["test", &argument(&root), "--results-json", &argument(&json)]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(&json).unwrap(), "[]");
    assert_eq!(
        text(&output.stdout),
        "no case was selected: this run shows nothing\n"
    );

    std::fs::write(&json, "keep").unwrap();
    let retry = hgl(&["test", &argument(&root), "--results-json", &argument(&json)]);
    assert_eq!(retry.status.code(), Some(2));
    assert_eq!(std::fs::read_to_string(json).unwrap(), "keep");
}

/// TST-13, TST-14: selection keeps the whole program available to a test
/// and reports only the cases written in the selected files.
#[test]
fn test_paths_select_files_and_recursive_directories() {
    let root = scratch("test_paths");
    write(
        &root,
        "helper.hgl",
        "module selection.helper\nexport const fn answer() -> i64 => 42\n",
    );
    let directory = argument(&root.join("with a space"));
    let first = write(
        &root,
        "with a space/first.hgl",
        concat!(
            "module selection.first\n",
            "use selection.helper::{answer}\n",
            "test first { assert answer() == 42 }\n",
            "test another { assert true }\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn standalone() -> i64 => true\n",
        ),
    );
    let nested = write(
        &root,
        "with a space/nested/inner.hgl",
        "module selection.inner\ntest inner { assert true }\n",
    );
    let outside = write(
        &root,
        "other.hgl",
        concat!(
            "module selection.other\n",
            "test other { assert false }\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn outside_mismatch() -> i64 => 1\n",
        ),
    );
    let root = argument(&root);
    let run = |selectors: &[&str]| {
        let mut arguments = vec!["test", &root];
        arguments.extend_from_slice(selectors);
        hgl(&arguments)
    };

    let file = run(&["--test-path", &first]);
    let printed = text(&file.stdout);
    assert_eq!(file.status.code(), Some(2), "{}", text(&file.stderr));
    assert!(printed.contains("selection.first::first\n"), "{printed}");
    assert!(printed.contains("const fn standalone\n"), "{printed}");
    assert!(!printed.contains("selection.inner::inner"), "{printed}");
    assert!(!printed.contains("outside_mismatch"), "{printed}");

    let folder = run(&["--test-path", &directory]);
    let printed = text(&folder.stdout);
    assert_eq!(folder.status.code(), Some(2));
    assert!(printed.contains("selection.inner::inner\n"), "{printed}");
    assert!(!printed.contains("selection.other::other"), "{printed}");

    let both = run(&["--test-path", &nested, "--test-path", &outside]);
    let printed = text(&both.stdout);
    assert_eq!(both.status.code(), Some(1));
    assert!(printed.contains("selection.inner::inner\n"), "{printed}");
    assert!(printed.contains("selection.other::other\n"), "{printed}");
    assert!(printed.contains("outside_mismatch"), "{printed}");
    assert!(!printed.contains("selection.first::first"), "{printed}");

    let named = run(&["--test-path", &directory, "--test", "first"]);
    let printed = text(&named.stdout);
    assert_eq!(named.status.code(), Some(2));
    assert!(printed.contains("selection.first::first\n"), "{printed}");
    assert!(printed.contains("const fn standalone\n"), "{printed}");
    assert!(!printed.contains("selection.first::another"), "{printed}");
    assert!(!printed.contains("selection.inner::inner"), "{printed}");
}

/// A linked subtree can select a source even when an earlier root
/// supplied the same file through a different path. Only search permission
/// is needed on a directory above both roots (TST-13, hgl-ai#696).
#[cfg(unix)]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_test_path_matches_an_alternate_discovered_path() {
    use std::os::unix::fs::PermissionsExt;

    let root = scratch("linked_test_path");
    let file = write(
        &root,
        "outside/case.hgl",
        "module m\ntest linked { assert true }\n",
    );
    let directory = root.join("src");
    std::fs::create_dir(&directory).unwrap();
    std::os::unix::fs::symlink(root.join("outside"), directory.join("linked")).unwrap();
    let directory = argument(&directory);
    let permissions = std::fs::metadata(&root).unwrap().permissions();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o100)).unwrap();
    let output = hgl(&["test", &file, &directory, "--test-path", &directory]);
    std::fs::set_permissions(&root, permissions).unwrap();
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(text(&output.stderr), "");
    assert_eq!(
        text(&output.stdout),
        concat!(
            "not run  executable  m::linked\n",
            "rejection cases: 0 passed, 0 failed\n",
            "executable cases: 1 not run: no target was given to run a test on\n",
        )
    );
}

/// TST-14, TST-15: a selector's spelling leaves case counts and status
/// unchanged when the same file was reached through more than one root (#3394).
#[cfg(unix)]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_test_path_alias_selects_a_linked_duplicate_once() {
    use std::os::unix::fs::symlink;

    let root = scratch("aliased_test_path");
    let directory_case = write(
        &root,
        "outside/case.hgl",
        "module m\ntest linked_dir { assert true }\n",
    );
    let file_case = write(
        &root,
        "file.hgl",
        "module m part linked_file\ntest linked_file { assert true }\n",
    );
    let directory = root.join("src");
    let alias = root.join("alias");
    let file_link = directory.join("file.hgl");
    std::fs::create_dir(&directory).unwrap();
    symlink(root.join("outside"), directory.join("linked")).unwrap();
    symlink(&file_case, &file_link).unwrap();
    symlink(&directory, &alias).unwrap();

    let run = |selectors: &[&std::path::Path]| {
        let directory_argument = argument(&directory);
        let selectors: Vec<_> = selectors.iter().map(|path| argument(path)).collect();
        let mut args = vec!["test", &directory_case, &file_case, &directory_argument];
        for selector in &selectors {
            args.extend(["--test-path", selector]);
        }
        let output = hgl(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}{}",
            text(&output.stdout),
            text(&output.stderr)
        );
        assert_eq!(text(&output.stderr), "");
        text(&output.stdout)
    };

    let direct = run(&[&directory]);
    assert_eq!(
        direct,
        concat!(
            "not run  executable  m::linked_dir\n",
            "not run  executable  m::linked_file\n",
            "rejection cases: 0 passed, 0 failed\n",
            "executable cases: 2 not run: no target was given to run a test on\n",
        )
    );
    assert_eq!(run(&[&alias]), direct);
    assert_eq!(run(&[&alias, &directory, &alias]), direct);

    let linked = run(&[&directory.join("linked")]);
    assert!(linked.starts_with("not run  executable  m::linked_dir\n"));
    assert!(linked.contains("executable cases: 1 not run:"));
    assert_eq!(run(&[&alias.join("linked")]), linked);

    let file = run(&[&file_link]);
    assert_eq!(
        file,
        concat!(
            "not run  executable  m::linked_file\n",
            "rejection cases: 0 passed, 0 failed\n",
            "executable cases: 1 not run: no target was given to run a test on\n",
        )
    );
    let file_alias = alias.join("file.hgl");
    assert_eq!(run(&[&file_alias]), file);
    assert_eq!(run(&[&file_alias, &file_link]), file);
}

/// Following a link out of a source tree and a second link back to a
/// directory on the active path must report the loop.
#[cfg(unix)]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn linked_source_directories_report_a_loop() {
    let root = scratch("linked_source_loop");
    let directory = root.join("src");
    let nested = directory.join("nested");
    let outside = root.join("outside");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, nested.join("linked")).unwrap();
    std::os::unix::fs::symlink(&nested, outside.join("back")).unwrap();
    let output = hgl(&["check", &argument(&directory)]);
    assert_eq!(output.status.code(), Some(2));
    let message = text(&output.stderr);
    assert!(message.contains("File system loop found"), "{message}");
    assert!(message.contains("nested/linked/back"), "{message}");
}

/// A link to nothing is no `.hgl` file under a root (`docs/architecture/cli.md`),
/// whatever its name. One named as a source is said to be skipped.
#[cfg(unix)]
#[test]
fn a_link_with_no_target_is_no_source() {
    let root = scratch("linked_source_missing");
    write(
        &root,
        "src/m.hgl",
        "module m\n\nexport const fn f(x: i64) -> i64 => x\n",
    );
    let directory = root.join("src");
    let source = argument(&directory);
    let link = |name: &str| {
        std::os::unix::fs::symlink("user@host.4242:1766000000", directory.join(name)).unwrap();
    };
    link("notes.txt");
    let output = hgl(&["check", &source]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(!text(&output.stderr).contains("notes.txt"));
    link(".#m.hgl");
    let output = hgl(&["check", "--json", &source]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains(".#m.hgl: its link has no target"));
    assert!(
        text(&output.stdout).starts_with('{'),
        "{}",
        text(&output.stdout)
    );

    std::fs::remove_file(directory.join("m.hgl")).unwrap();
    let output = hgl(&["check", &source]);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("hgl: no .hgl file under"));
}

/// TST-13, TST-14, TST-17: integration-only mode selects declaration
/// cases and integration tests with their cases, within selected paths.
#[test]
fn integration_only_filters_owners_and_combines_with_test_path() {
    let root = scratch("integration_only");
    let selected = write(
        &root,
        "chosen.hgl",
        concat!(
            "module modes.chosen\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn standalone() -> i64 => true\n",
            "test ordinary { assert false }\n",
            "test ordinary_rejection {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
            "integration_test integrated { assert true }\n",
            "integration_test integrated_rejection {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
        ),
    );
    let other = write(
        &root,
        "other.hgl",
        "module modes.other\nintegration_test other { assert true }\n",
    );
    let root = argument(&root);
    let standalone = format!("passed   rejection   {selected}:3 const fn standalone\n");
    let defaults = hgl(&["test", &root]);
    let printed = text(&defaults.stdout);
    assert_eq!(
        defaults.status.code(),
        Some(2),
        "{}",
        text(&defaults.stderr)
    );
    assert!(printed.contains("ordinary_rejection\n"), "{printed}");
    assert!(!printed.contains("integrated_rejection\n"), "{printed}");
    assert!(printed.contains(&standalone), "{printed}");

    for options in [
        &["--test", "ordinary"][..],
        &["--integration"],
        &["--rejections-only"],
    ] {
        let mut args = vec!["test", &root];
        args.extend_from_slice(options);
        let output = hgl(&args);
        let printed = text(&output.stdout);
        assert!(printed.contains(&standalone), "{options:?}: {printed}");
    }

    let all = hgl(&["test", &root, "--integration-only"]);
    let printed = text(&all.stdout);
    assert_eq!(all.status.code(), Some(2));
    assert!(printed.contains("modes.other::other\n"), "{printed}");
    assert!(printed.contains("modes.chosen::integrated\n"), "{printed}");
    assert!(
        printed.contains("passed   rejection   modes.chosen::integrated_rejection\n"),
        "{printed}"
    );
    assert!(!printed.contains("ordinary"), "{printed}");
    assert!(printed.contains(&standalone), "{printed}");

    let path = hgl(&[
        "test",
        &root,
        "--integration-only",
        "--test-path",
        &selected,
    ]);
    let printed = text(&path.stdout);
    assert_eq!(path.status.code(), Some(2));
    assert!(printed.contains("modes.chosen::integrated\n"), "{printed}");
    assert!(printed.contains(&standalone), "{printed}");
    assert!(!printed.contains("modes.other::other"), "{printed}");

    let path = hgl(&["test", &root, "--integration-only", "--test-path", &other]);
    let printed = text(&path.stdout);
    assert!(printed.contains("modes.other::other\n"), "{printed}");
    assert!(!printed.contains("standalone"), "{printed}");

    let rejections = hgl(&[
        "test",
        &root,
        "--integration-only",
        "--rejections-only",
        "--test-path",
        &selected,
    ]);
    assert_eq!(rejections.status.code(), Some(0));
    let printed = text(&rejections.stdout);
    assert!(printed.contains(&standalone), "{printed}");
    assert!(
        printed.contains("passed   rejection   modes.chosen::integrated_rejection\n"),
        "{printed}"
    );
    assert!(
        printed.ends_with("rejection cases: 2 passed, 0 failed\nexecutable cases: none selected\n")
    );

    let conflict = hgl(&["test", &root, "--integration", "--integration-only"]);
    assert_eq!(conflict.status.code(), Some(2));
    assert!(text(&conflict.stderr).contains("--integration-only"));
}

/// TST-15: a valid path with no selected cases succeeds. Invalid paths
/// are usage errors, even when the native target was requested.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn empty_and_invalid_test_paths_are_reported_before_building() {
    let root = scratch("test_paths_empty");
    let source = write(
        &root,
        "src/m.hgl",
        "module m\ntest ordinary { assert true }\n",
    );
    let source_root = root.join("src");
    let empty = source_root.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let outside = write(&root, "outside.hgl", "module outside\n");
    let source_root = argument(&source_root);
    let empty = argument(&empty);
    let missing = argument(&root.join("src/missing.hgl"));
    let workspace = root.join("build");
    let kept = argument(&workspace);
    for options in [
        vec!["--test-path", &empty],
        vec!["--integration-only", "--test-path", &source],
    ] {
        let mut arguments = vec!["test", &source_root];
        arguments.extend(options);
        let output = hgl(&arguments);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            text(&output.stdout),
            concat!(
                "no case was selected: this run shows nothing\n",
                "rejection cases: 0 passed, 0 failed\n",
                "executable cases: 0 passed, 0 failed, 0 not run\n",
            )
        );
    }

    for arguments in [
        vec!["test", &empty],
        vec![
            "test",
            &empty,
            "--test-path",
            &empty,
            "--target",
            "hgraph",
            "--keep",
            &kept,
        ],
    ] {
        let output = hgl(&arguments);
        assert_eq!(output.status.code(), Some(2));
        assert!(text(&output.stderr).contains(&format!("no .hgl file under {empty}")));
        assert!(output.stdout.is_empty());
        assert!(!workspace.exists());
    }

    for invalid in [&missing, &outside] {
        let output = hgl(&[
            "test",
            &source_root,
            "--test-path",
            invalid,
            "--target",
            "hgraph",
            "--keep",
            &kept,
        ]);
        assert_eq!(output.status.code(), Some(2));
        assert!(text(&output.stderr).contains(invalid));
        assert!(output.stdout.is_empty());
        assert!(!workspace.exists());
    }
}

/// TST-13, TST-14: `hgl check` leaves each rejection owner out of the
/// program and checks its case as `hgl test` does (owner report on
/// #1940). A case whose annotations
/// are met rejects nothing, and its errors are counted as expected;
/// invalid metadata rejects.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn check_leaves_rejection_owners_out_and_checks_their_cases() {
    let root = scratch("comments");
    write(&root, "cases.hgl", PASSING);
    let checked = hgl(&["check", &argument(&root)]);
    assert_eq!(text(&checked.stderr), "");
    assert_eq!(checked.status.code(), Some(0));
    assert!(
        text(&checked.stdout).starts_with(concat!(
            "checked 1 file in 1 module: no errors\n",
            "rejection cases: 2 passed, 0 failed; 2 errors expected\n",
        )),
        "{}",
        text(&checked.stdout)
    );

    let invalid = scratch("comments_invalid");
    write(
        &invalid,
        "m.hgl",
        "module m\n# expect-error(nothing at all\nfn f() {}\n",
    );
    let checked = hgl(&["check", &argument(&invalid)]);
    assert_eq!(checked.status.code(), Some(1));
    assert!(
        text(&checked.stderr).contains("error[parse/annotation.invalid]"),
        "{}",
        text(&checked.stderr)
    );
}

/// The specification's own rejection illustration (tests-and-eval.md):
/// TYPE-11's mixed window sizes, expected as `rolling_window.size_kind`. The
/// declaration is rejected with that code on that line, so the case
/// passes; the test beside it cannot be run yet.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn the_specifications_rejection_illustration_passes() {
    let root = scratch("illustration");
    let file = write(
        &root,
        "rejection.hgl",
        concat!(
            "module examples.rejection\n",
            "\n",
            "# expect-error(type, \"rolling_window.size_kind\")\n",
            "fn invalid(value: rolling_window<f64, 5m, 3>) { when {} }\n",
            "\n",
            "test survives { assert true }\n",
        ),
    );
    let output = hgl(&["test", &argument(&root)]);
    assert_eq!(text(&output.stderr), "");
    // Status 2: a selected test could not be run.
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:4 fn invalid\n",
                "not run  executable  examples.rejection::survives\n",
                "rejection cases: 1 passed, 0 failed\n",
                "executable cases: 1 not run: no target was given to run a test on\n",
            ),
            file = file
        )
    );

    // TST-15: "A rejection-only run is valid."
    let output = hgl(&["test", &argument(&root), "--rejections-only"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:4 fn invalid\n",
                "rejection cases: 1 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );

    // A rejection the catalogue has a row for can be a case (TST-12):
    // `list.size` is one since the type-formation rows were agreed.
    let listed = scratch("illustration_listed");
    let file = write(
        &listed,
        "listed.hgl",
        concat!(
            "module examples.listed\n",
            "# expect-error(type, \"list.size\")\n",
            "fn invalid(value: list<f64, -1>) {}\n",
        ),
    );
    let output = hgl(&["test", &argument(&listed)]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:3 fn invalid\n",
                "rejection cases: 1 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );

    // And so can the chapter's own under GEN-13, "using the same
    // generic as both an element type and a list size", since the
    // generic-kind rows were agreed.
    let kinds = scratch("illustration_kinds");
    let file = write(
        &kinds,
        "kinds.hgl",
        concat!(
            "module examples.kinds\n",
            "# expect-error(type, \"generic.kind_conflict\")\n",
            "fn invalid<T>(value: T, items: list<f64, T>) {}\n",
        ),
    );
    let output = hgl(&["test", &argument(&kinds)]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:3 fn invalid\n",
                "rejection cases: 1 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );
}

/// TST-12's illustration of a documented declaration: an annotation
/// before a declaration's documentation comment applies to the line the
/// declaration begins on, so a documented one-line constant can be a
/// rejection case.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_annotation_before_documentation_applies_to_the_declaration() {
    let root = scratch("documented");
    let file = write(
        &root,
        "documented.hgl",
        concat!(
            "module examples.documented\n",
            "# expect-error(type, \"constant.failure\")\n",
            "/** A constant whose division has a zero divisor. */\n",
            "export const ZERO: i64 = 7 // 0\n",
        ),
    );
    let output = hgl(&["test", &argument(&root)]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {file}:4 const ZERO\n",
                "rejection cases: 1 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            file = file
        )
    );
}

/// TST-12, TST-13 and TST-18 to TST-21 through `hgl test --rejections-only`:
/// errors inside text blocks, unclosed comments and declaration
/// documentation comments match at their opening or declaration line, and
/// annotated `module`/`application` lines own their files regardless of
/// file-name order.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn rejections_only_matches_blocks_comments_and_owned_files() {
    let root = scratch("rejections_runner_rules");
    let blocks = write(
        &root,
        "blocks.hgl",
        concat!(
            "module examples.blocks\n",
            "# expect-error(parse, \"string.malformed_text_block\")\n",
            "const UNDER_INDENTED: str = \"\"\"\n",
            "    first\n",
            "  under\n",
            "    \"\"\"\n",
            "# expect-error(name, \"doc.unknown_key\")\n",
            "/* note */ /** Summary.\n",
            "Args:\n",
            "    typo: Input.\n",
            "*/\n",
            "fn f(value: i64) -> i64 => value\n",
            "# expect-error(parse, \"comment.unclosed\")\n",
            "# expect-error(parse, \"syntax.expected_token\")\n",
            "fn open() { /* never closed\n",
        ),
    );
    let dup_first = write(
        &root,
        "a_dup.hgl",
        concat!(
            "# expect-error(module, \"module.duplicate_part\")\n",
            "module examples.shared_part part curves\n",
            "export const STEEP: f64 = 1.0\n",
        ),
    );
    write(
        &root,
        "b_surviving.hgl",
        concat!(
            "module examples.shared_part part curves\n",
            "export const FLAT: f64 = 0.0\n",
        ),
    );
    let dup_app = write(
        &root,
        "a_app.hgl",
        concat!(
            "# expect-error(module, \"application.duplicate_path\")\n",
            "application examples.two_parts\n",
            "fn started() -> i64 => 1\n",
            "run started()\n",
        ),
    );
    write(
        &root,
        "b_part_a.hgl",
        "module examples.two_parts part a\nexport const A: i64 = 1\n",
    );
    write(
        &root,
        "c_part_b.hgl",
        "module examples.two_parts part b\nexport const B: i64 = 2\n",
    );

    let output = hgl(&["test", "--rejections-only", &argument(&root)]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {dup_app}:2 application examples.two_parts\n",
                "passed   rejection   {dup_first}:2 module examples.shared_part part curves\n",
                "passed   rejection   {blocks}:3 const UNDER_INDENTED\n",
                "passed   rejection   {blocks}:12 fn f\n",
                "passed   rejection   {blocks}:15 fn open\n",
                "rejection cases: 5 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            dup_app = dup_app,
            dup_first = dup_first,
            blocks = blocks,
        )
    );
}

/// UNIT-11, TST-13 and TST-18: when the only explicit `module core`
/// file owns a rejection case, `hgl test` still supplies mandatory Core
/// for surviving files so `use core as c` is accepted.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_owned_core_file_does_not_remove_mandatory_core_from_survivors() {
    let root = scratch("owned_core_survivors");
    let bad_core = write(
        &root,
        "bad_core.hgl",
        concat!(
            "# expect-error(parse, \"syntax.expected_token\")\n",
            "module core part",
        ),
    );
    let dup_core = write(
        &root,
        "dup_core.hgl",
        concat!(
            "# expect-error(module, \"module.duplicate_unnamed\")\n",
            "module core\n",
        ),
    );
    write(&root, "m.hgl", "module m\nuse core as c\n");

    let output = hgl(&["test", "--rejections-only", &argument(&root)]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        format!(
            concat!(
                "passed   rejection   {bad_core}:2 module core\n",
                "passed   rejection   {dup_core}:2 module core\n",
                "rejection cases: 2 passed, 0 failed\n",
                "executable cases: none selected\n",
            ),
            bad_core = bad_core,
            dup_core = dup_core,
        )
    );
}

/// The directory to keep is the target's, and means nothing without
/// one.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_host_option_needs_a_target() {
    let root = scratch("no_target");
    write(&root, "cases.hgl", PASSING);
    let output = hgl(&["test", &argument(&root), "--keep", "somewhere"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("--target"));
}

/// FN-8, GEN-10 and GEN-17: dependent call packs still enforce the callback's
/// argument matching, the pack's cardinality and the instance's requirements.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn dependent_call_packs_reject_invalid_arguments() {
    let root = scratch("dependent-pack-rejections");
    let declarations = write(
        &root,
        "demo.packdepends.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/hgraph/fixtures/full/packs/demo.packdepends.hgl"
        ),
    );
    let cases = write(
        &root,
        "demo.packdepends_rejections.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_hgraph/tests/fixtures/demo.packdepends_rejections.hgl"
        ),
    );
    check_rejections(&root);
    // TST-13: `hgl check` meets the same annotations, and reports each
    // error they expect as expected (#1940).
    let checked = hgl(&["check", "--json", &declarations, &cases]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stdout));
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| {
                entry["expected"] == true
                    && entry["code"] == "type.mismatch"
                    && entry["message"] == "`true` must be a compile-time `str` or `i64` pack key"
            }),
        "{report}"
    );
}

/// EXPR-16 and EXPR-17: ranges are loop syntax and fixed comprehensions
/// need a known extent. A connection cannot supply a range bound.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn ranges_and_list_comprehensions_reject_invalid_forms() {
    let root = scratch("range-rejections");
    let file = write(
        &root,
        "demo.range_rejections.hgl",
        hgl_test_paths::fixture!("crates/hgl_hgraph/tests/fixtures/demo.range_rejections.hgl"),
    );
    check_rejections(&root);
    let checked = hgl(&["check", "--json", &file]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stdout));
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    let expected = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| {
            entry["expected"] == true
                && entry["message"]
                    .as_str()
                    .unwrap()
                    .contains("this is `list<i64, N>`")
        })
        .count();
    assert_eq!(expected, 2, "{report}");
}

/// FN-19: concrete pack keys use the ordinary call diagnostics and
/// an operand must name a pack.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn forwarded_packs_reject_invalid_arguments() {
    let root = scratch("forwarded-pack-rejections");
    write(
        &root,
        "demo.forwarded_packs_rejections.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_hgraph/tests/fixtures/demo.forwarded_packs_rejections.hgl"
        ),
    );
    check_rejections(&root);
}

/// FN-17, FN-18 and GEN-17: reflected callbacks reject unknown
/// anonymous inputs, invalid options, and a false forwarded requirement.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn reflected_pack_followups_reject_invalid_calls() {
    let root = scratch("reflected-pack-followup-rejections");
    write(
        &root,
        "demo.reflected_pack_followups.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/hgraph/fixtures/full/places/demo.reflected_pack_followups.hgl"
        ),
    );
    check_rejections(&root);
}

/// GEN-17: a member lookup of a name missing from the bound pack reports
/// the catalogue code.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_missing_reflected_pack_member_is_reported() {
    let root = scratch("dependent-pack-member");
    let file = write(
        &root,
        "demo.packdepends_missing_member.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_hgraph/tests/fixtures/demo.packdepends_missing_member.hgl"
        ),
    );
    let output = hgl(&["check", &file, "--json"]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{stdout}");
    assert_eq!(diagnostics[0]["code"], "pack.name", "{stdout}");
    assert_eq!(diagnostics[0]["category"], "type", "{stdout}");
}

/// GEN-7, GEN-10 and GEN-18: missing existential matches and law
/// guarantees reject at the specified declaration or call.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn any_and_operator_law_rejections_are_checked() {
    let root = scratch("any_laws_rejections");
    write(
        &root,
        "demo.any_laws.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/hgraph/fixtures/operators/demo.any_laws.hgl"
        ),
    );
    check_rejections(&root);
}
