//! Runs `hgl emit` the way a user would.

mod common;

use std::fs;

use common::{argument, hgl, scratch, text, write};

/// Without a named target, an accepted program is written for hgraph:
/// a header and unit for the project and an entry unit for its tests.
/// UNIT-11: nothing needs a definition from the prelude.
#[test]
fn an_accepted_program_is_written() {
    let directory = scratch("written");
    let source = write(
        &directory,
        "demo.hgl",
        concat!(
            "module demo.pass\n",
            "const fn yes() -> bool => true\n",
            "test holds {\n",
            "    assert yes()\n",
            "}\n",
        ),
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), common::emit_summary(&out));
    assert_eq!(fs::read_dir(out.join("modules")).unwrap().count(), 2);
    for file in [
        "modules/mod-demo-pass.h",
        "modules/mod-demo-pass.cpp",
        "tests/test-demo-pass.cpp",
    ] {
        assert!(out.join(file).is_file(), "{file}");
    }
}

/// CTRL-5: what is written for a target depends on the command's limit, which
/// may be lowered or raised past the default of 128.
#[test]
fn a_program_is_written_under_the_limits_of_the_command() {
    let directory = scratch("limits");
    let emitted = |passes: usize, limit: &[&str]| {
        let source = write(
            &directory,
            "demo.hgl",
            &format!(
                "module demo\nfn found(key: bool) -> i64 {{\n    \
                 for item in 0..<{passes} {{ if key {{ return item }} }}\n    \
                 return -1\n}}\n"
            ),
        );
        let out = directory.join("out");
        let to = argument(&out);
        let output = hgl(&[&["emit", source.as_str(), "--out", to.as_str()], limit].concat());
        let written = out.exists();
        let status = output.status.code();
        let stderr = text(&output.stderr);
        assert_eq!(status, Some(i32::from(!written)), "{limit:?}: {stderr}");
        if written {
            fs::remove_dir_all(&out).unwrap();
        }
        written
    };
    assert!(emitted(2, &[]));
    assert!(!emitted(2, &["--returning-passes-limit", "1"]));
    assert!(!emitted(129, &[]));
    assert!(emitted(129, &["--returning-passes-limit", "129"]));
}

/// UNIT-11, TIME-5: an uncalled project node still has its hook, with
/// no generated core header or translation unit.
#[test]
fn an_isolated_node_needs_no_core() {
    let root = scratch("isolated-node");
    let file = write(
        &root,
        "one.hgl",
        "module one\nfn echo(x: i64) -> i64 {\n    when { return x } }\n",
    );
    let out = root.join("out");
    let result = hgl(&["emit", &file, "--out", &argument(&out)]);
    assert!(result.status.success(), "{}", text(&result.stderr));
    let modules = out.join("modules");
    assert_eq!(fs::read_dir(&modules).unwrap().count(), 2);
    let unit = fs::read_to_string(modules.join("mod-one.cpp")).unwrap();
    assert!(
        unit.contains("echo_hgl") && unit.contains("eval("),
        "{unit}"
    );
    assert!(!unit.contains("mod-core"));
}

/// UNIT-11: building Core as source must check and emit its unused code.
#[test]
fn explicit_core_keeps_uncalled_declarations() {
    let root = scratch("explicit-core");
    let file = write(
        &root,
        "core.hgl",
        "module core\nconst fn uncalled() -> bool => true\n",
    );
    let out = root.join("out");
    let result = hgl(&["emit", &file, "--out", &argument(&out)]);
    assert!(result.status.success(), "{}", text(&result.stderr));
    for path in ["modules/mod-core.h", "modules/mod-core.cpp"] {
        let source = fs::read_to_string(out.join(path)).unwrap();
        assert!(source.contains("uncalled_hgl("), "{source}");
    }
}

/// GEN-2, GEN-5. A nested operator call takes its result from the fixed
/// input of the candidate its caller selects, so the program is written
/// and the nested call names the `i64` candidate.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_nested_operator_result_is_written_from_a_fixed_input() {
    let directory = scratch("nested_requested");
    let source = write(
        &directory,
        "nested.hgl",
        concat!(
            "module audit.nested_requested_decl\n",
            "operator chosen<R>() -> R\n",
            "impl const fn chosen() -> i64 => 7\n",
            "impl const fn chosen() -> f64 => 8.0\n",
            "operator receive<T>(x: T) -> i64\n",
            "impl const fn receive(x: i64) -> i64 => x + 2\n",
            "const fn wrapper() -> i64 => receive(chosen())\n",
            "test requested { assert wrapper() == 9 }\n",
        ),
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(
        out.join("modules/mod-audit-nested_requested_decl.cpp")
            .is_file()
    );
}

/// UNIT-1, UNIT-2. The native emitter writes every file of two modules
/// whose paths differ only in case, on Windows too.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn case_distinct_modules_have_distinct_files() {
    let fixtures = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_hgraph/tests/fixtures/module-stems/case");
    let out = scratch("case_distinct_modules").join("out");
    let output = hgl(&[
        "emit",
        "--target",
        "hgraph",
        "--out",
        &argument(&out),
        &argument(&fixtures),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let modules = [
        "mod-tm-+pricing-+app.cpp",
        "mod-tm-+pricing-+app.h",
        "mod-tm-pricing-app.cpp",
        "mod-tm-pricing-app.h",
        "type-tm-+pricing-+app.h",
        "type-tm-pricing-app.h",
    ];
    let tests = ["test-tm-+pricing-+app.cpp", "test-tm-pricing-app.cpp"];
    for (directory, expected) in [("modules", modules.as_slice()), ("tests", tests.as_slice())] {
        let mut found: Vec<_> = fs::read_dir(out.join(directory))
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                assert!(entry.file_type().unwrap().is_file());
                entry.file_name().into_string().unwrap()
            })
            .collect();
        found.sort();
        assert_eq!(found, expected, "{directory}");
    }
    for (entry, identity) in tests
        .into_iter()
        .zip(["tm.Pricing.App::upper_price", "tm.pricing.app::lower_price"])
    {
        let text = fs::read_to_string(out.join("tests").join(entry)).unwrap();
        assert!(text.contains(identity), "{entry}");
    }
}

/// A rejected program, and one the target does not write all of, write
/// nothing and exit with 1.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn nothing_is_written_for_what_cannot_be() {
    let directory = scratch("not_written");
    let rejected = directory.join("rejected.hgl");
    fs::write(
        &rejected,
        "module rejected\nconst fn f() -> i64 => \"text\"\n",
    )
    .unwrap();
    let out = directory.join("out");
    let output = hgl(&[
        "emit",
        rejected.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "nothing written: the program is rejected\n"
    );
    assert!(text(&output.stderr).contains("error[type/type.mismatch]"));
    assert!(!out.exists());

    // A set of dictionaries is not written yet.
    let unwritten = write(
        &directory,
        "unwritten.hgl",
        concat!(
            "module unwritten\n",
            "fn pass(value: set<dict<i64, bool>>) -> set<dict<i64, bool>> {\n",
            "    when { return value }\n",
            "}\n",
        ),
    );
    let output = hgl(&["emit", &unwritten, "--out", out.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "nothing written: the hgraph target does not write all of the program yet\n"
    );
    assert!(
        text(&output.stderr).contains(
            "error[build/target.unsupported]: the hgraph target does not write a temporal value of `set<dict<i64, bool>>` yet"
        ),
        "{}",
        text(&output.stderr)
    );
    assert!(!out.exists());
}

/// The old target name `cpp` is a usage error with status 2. The error
/// lists the visible target, `hgraph`, and nothing is written.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn the_cpp_target_name_is_refused() {
    let directory = scratch("other_target");
    let source = write(&directory, "demo.hgl", "module demo\n");
    let out = directory.join("out");
    let written_to = argument(&out);
    for arguments in [
        vec!["emit", &source, "--target", "cpp", "--out", &written_to],
        vec!["test", &source, "--target", "cpp"],
        vec!["run", &source, "--target", "cpp"],
    ] {
        let output = hgl(&arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_eq!(text(&output.stdout), "", "{arguments:?}");
        let said = text(&output.stderr);
        assert!(
            said.starts_with("error: invalid value 'cpp' for '--target <TARGET>'\n"),
            "{said}"
        );
        assert!(said.contains("[possible values: hgraph]"), "{said}");
    }
    assert!(!out.exists());
}
