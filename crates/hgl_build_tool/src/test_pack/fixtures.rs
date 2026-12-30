//! Check changed test programs in the relocated pack, before any SDK runs.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use super::changed;
use crate::Result;

#[path = "../../../hgl_cli/tests/hgraph/part_equality/assembly.rs"]
mod assembly;
#[path = "../../../hgl_cli/tests/hgraph/captured_functions/assembly.rs"]
mod captures;

const CLI: &str = "crates/hgl_cli/tests/fixtures";
const EMIT: &str = "crates/hgl_hgraph/tests/fixtures";
const PARTS: &str = "crates/hgl_cli/tests/hgraph/part_equality";
const ANALYSER: &str = "crates/hgl_analyser/tests/analyser/fixtures";
const CANDIDATE: &str = "crates/hgl_parser/tests/fixtures/slices/candidate.hgl";

fn fixture(path: &Path) -> bool {
    if path.extension() != Some(OsStr::new("hgl")) {
        return false;
    }
    let mut parts = path.iter();
    match parts.next().and_then(OsStr::to_str) {
        Some("crates") => parts.nth(1) == Some(OsStr::new("tests")),
        Some("runtime") => parts.any(|part| part == "tests"),
        _ => false,
    }
}

fn programs(tree: &Path, diff: &[u8]) -> BTreeSet<PathBuf> {
    diff.split(|&byte| byte == 0)
        .map(|entry| Path::new(OsStr::from_bytes(entry)))
        .filter(|path| fixture(path) && tree.join(path).is_file())
        .map(program)
        .collect()
}

fn program(path: &Path) -> PathBuf {
    let folder = path.parent().expect("a fixture is under tests");
    // UNIT-1: the SDK runs one suite per directory. Other runners keep
    // independent programs beside one another in the same fixture store.
    if folder == Path::new(CLI)
        || folder == Path::new(EMIT)
        || folder == Path::new(ANALYSER)
        || folder == Path::new("crates/hgl_parser/tests/fixtures/slices")
        || folder == Path::new(CLI).join("demo.native_types/alone")
    {
        return path.to_owned();
    }
    if path.starts_with(Path::new(CLI).join("doc")) {
        return Path::new(CLI).join("doc");
    }
    if path.starts_with(Path::new(CLI).join("demo.native_types")) {
        return Path::new(CLI).join("demo.native_types");
    }
    folder.to_owned()
}

// The emitter's file_order test pairs each application with its library.
// The pack rejection cases use the same definitions as the SDK pack suite.
fn dependency(root: &Path) -> Option<PathBuf> {
    if root.parent()? != Path::new(EMIT) {
        return None;
    }
    match root.file_name()?.to_str()? {
        "demo.apps.live.hgl" | "demo.apps.backtest.hgl" => {
            Some(root.with_file_name("demo.apps.hgl"))
        }
        "demo.store.quotes.hgl" | "demo.store.failing.hgl" | "demo.store.unbuilt.hgl" => {
            Some(root.with_file_name("demo.store.hgl"))
        }
        "demo.packdepends_rejections.hgl" => Some(PathBuf::from(
            "crates/hgl_cli/tests/hgraph/fixtures/full/packs/demo.packdepends.hgl",
        )),
        _ => None,
    }
}

// The tokens and cases runners check these raw rejections by code. Require
// the entire report, so an unrelated error cannot satisfy either test.
fn raw_rejection(root: &Path) -> Option<&'static [(&'static str, &'static str)]> {
    if root == Path::new(CLI).join("rejected.hgl") {
        // LEX-13, UNIT-1, LEX-11, LEX-2.
        Some(&[
            ("parse", "duration.invalid"),
            ("parse", "syntax.expected_token"),
            ("parse", "duration.invalid"),
            ("parse", "date_time.invalid_field"),
            ("parse", "string.unclosed"),
        ])
    } else if root == Path::new(EMIT).join("demo.packdepends_missing_member.hgl") {
        // GEN-17.
        Some(&[("type", "pack.name")])
    } else {
        None
    }
}

fn check(command: &mut Command, root: &Path) -> Result<bool> {
    let Some(expected) = raw_rejection(root) else {
        return Ok(command.status()?.success());
    };
    let output = command.arg("--json").output()?;
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let diagnostics = report["diagnostics"]
        .as_array()
        .ok_or("missing diagnostics")?;
    if output.status.code() == Some(1)
        && diagnostics.len() == expected.len()
        && diagnostics
            .iter()
            .zip(expected)
            .all(|(entry, &(category, code))| {
                entry["category"] == category
                    && entry["code"] == code
                    && entry["severity"] == "error"
            })
    {
        return Ok(true);
    }
    eprintln!("{}: expected {expected:?}", root.display());
    for entry in diagnostics {
        let place = &entry["primary"];
        let line = place["start"]["line"]
            .as_u64()
            .ok_or("missing diagnostic line")?;
        eprintln!(
            "{}:{}: {}/{}: {}",
            place["file"],
            line + 1,
            entry["category"],
            entry["code"],
            entry["message"]
        );
    }
    Ok(false)
}

// These analyser cases compare the raw findings, including warnings,
// or build a program from a fragment before checking its annotations.
// Run the exact test that owns each expectation with the packed analyser.
fn analyser_case(root: &Path) -> Option<(&'static str, &'static str)> {
    if root.parent()? != Path::new(ANALYSER) {
        return None;
    }
    match root.file_name()?.to_str()? {
        "audit.recursive_built_const.hgl" => Some((
            "declarations",
            "declared::a_recursive_field_rejects_a_computed_constant_argument",
        )),
        "demo.expects_judged.hgl" => Some((
            "declarations",
            "expectations::the_checks_judge_what_only_a_line_leaves_to_an_instance",
        )),
        "is_tests.cycles.hgl" => Some((
            "values",
            "is_tests::a_constant_depends_on_the_selected_branch_alone",
        )),
        "is_tests.operand_proofs.hgl" => Some((
            "values",
            "is_tests::right_operands_and_switch_labels_restore_local_proofs",
        )),
        "requires_is.calls.hgl" => Some((
            "generics",
            "requires_is::the_relation_is_judged_where_the_types_are_known",
        )),
        _ => None,
    }
}

fn check_analyser(tree: &Path, suite: &str, case: &str) -> Result<bool> {
    let binary = tree.join(format!(
        "target/debug/tests/hgl_analyser-test-analyser_{suite}"
    ));
    let output = Command::new(binary)
        .current_dir(tree.join("crates/hgl_analyser"))
        .env("HGL_TEST_ROOT", tree)
        .args(["--exact", "--color=never", case])
        .output()?;
    let stdout = std::str::from_utf8(&output.stdout)?;
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    // libtest exits successfully for an unknown filter.
    Ok(output.status.success()
        && stdout
            .lines()
            .any(|line| line == format!("test {case} ... ok")))
}

fn cli(tree: &Path) -> Command {
    let mut command = Command::new(tree.join("target/debug/hgl"));
    command.current_dir(tree).arg("check");
    command
}

fn check_program(tree: &Path, root: &Path) -> Result<bool> {
    if let Some((suite, case)) = analyser_case(root) {
        return check_analyser(tree, suite, case);
    }
    let mut command = cli(tree);
    if root == Path::new(PARTS) {
        // The CLI runner inserts the annotated steps into both callback
        // forms and checks the two field orders as separate programs.
        let scratch = tempfile::tempdir_in(tree.join("target/tmp"))?;
        let source = scratch.path().join("comparisons.hgl");
        fs::write(&source, assembly::comparisons())?;
        for fields in ["forward.hgl", "reverse.hgl"] {
            if !cli(tree)
                .arg(&source)
                .arg(root.join(fields))
                .status()?
                .success()
            {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    if root == Path::new(CLI).join("probe.captured_function.hgl") {
        let scratch = tempfile::tempdir_in(tree.join("target/tmp"))?;
        let source = scratch.path().join("probe.captured_function.hgl");
        fs::write(&source, captures::capture_source())?;
        return Ok(command.arg(source).status()?.success());
    }
    if root == Path::new(CANDIDATE) {
        // The parser's slices test reads a fragment of declarations.
        let scratch = tempfile::tempdir_in(tree.join("target/tmp"))?;
        let source = scratch.path().join("candidate.hgl");
        fs::write(
            &source,
            format!("module candidate\n{}", fs::read_to_string(tree.join(root))?),
        )?;
        return Ok(command.arg(source).status()?.success());
    }
    command.arg(root);
    if let Some(library) = dependency(root) {
        command.arg(library);
    }
    check(&mut command, root)
}

/// Run the packed CLI so UNIT-1 source discovery and TST-13 rejection
/// matching use exactly the same checker as a local `hgl check`.
pub(super) fn run(tree: &Path) -> Result<u8> {
    let Some(diff) = changed::fixture_paths(tree)? else {
        println!("no base given: changed HGL fixtures were not checked");
        return Ok(0);
    };
    run_diff(tree, &diff)
}

fn run_diff(tree: &Path, diff: &[u8]) -> Result<u8> {
    let start = Instant::now();
    let programs = programs(tree, diff);
    let mut failed = false;
    for root in &programs {
        println!("Checking {}", root.display());
        failed |= !check_program(tree, root)
            .map_err(|error| format!("cannot check {}: {error}", root.display()))?;
    }
    println!(
        "Checked {} changed fixture programs in {:.2?}",
        programs.len(),
        start.elapsed()
    );
    Ok(u8::from(failed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    // A workspace pack has the real CLI. Cargo can also test just this
    // crate, in which case record the inputs to the missing executable.
    fn pack() -> Result<tempfile::TempDir> {
        let pack = tempfile::tempdir()?;
        let cli = pack.path().join("target/debug/hgl");
        fs::create_dir_all(cli.parent().unwrap())?;
        if let Some(tree) = std::env::var_os("HGL_TEST_ROOT") {
            std::os::unix::fs::symlink(Path::new(&tree).join("target/debug/hgl"), cli)?;
            return Ok(pack);
        }
        fs::write(
            &cli,
            r#"#!/bin/sh
test "$1" = check || exit 2
echo "$2" >> checked
case "$2" in
  */bad.hgl) echo "$2:2: error[type/type.mismatch]" >&2; exit 1 ;;
  */suite) test -f "$2/library.hgl" ;;
esac
"#,
        )?;
        fs::set_permissions(cli, fs::Permissions::from_mode(0o755))?;
        Ok(pack)
    }

    fn write(tree: &Path, path: &str, source: &str) -> Result<()> {
        let path = tree.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, source)?;
        Ok(())
    }

    #[test]
    fn checks_only_live_test_sources_and_keeps_siblings_together() -> Result<()> {
        let pack = pack()?;
        let tree = pack.path();
        // UNIT-1: the changed module imports an unchanged sibling.
        // TST-13: the annotated mismatch must pass the packed check.
        write(
            tree,
            "crates/hgl_cli/tests/fixtures/good.hgl",
            "module good",
        )?;
        write(
            tree,
            "crates/hgl_cli/tests/fixtures/expected.hgl",
            include_str!("../../tests/fixtures/changed/expected.hgl"),
        )?;
        write(
            tree,
            "runtime/rust/tests/suite/main.hgl",
            include_str!("../../tests/fixtures/changed/main.hgl"),
        )?;
        write(
            tree,
            "runtime/rust/tests/suite/library.hgl",
            include_str!("../../tests/fixtures/changed/library.hgl"),
        )?;
        write(tree, "crates/sample/src/tests/outside.hgl", "invalid")?;
        let diff = b"crates/hgl_cli/tests/fixtures/good.hgl\0\
                     crates/hgl_cli/tests/fixtures/expected.hgl\0\
                     crates/hgl_cli/tests/fixtures/deleted.hgl\0\
                     crates/sample/src/tests/outside.hgl\0\
                     runtime/rust/tests/suite/main.hgl\0";
        assert_eq!(run_diff(tree, diff)?, 0);
        let roots = programs(tree, diff);
        assert_eq!(
            roots,
            BTreeSet::from([
                PathBuf::from("crates/hgl_cli/tests/fixtures/expected.hgl"),
                PathBuf::from("crates/hgl_cli/tests/fixtures/good.hgl"),
                PathBuf::from("runtime/rust/tests/suite"),
            ])
        );
        Ok(())
    }

    #[test]
    fn a_refusal_fails_even_when_a_later_check_succeeds() -> Result<()> {
        let pack = pack()?;
        let tree = pack.path();
        write(
            tree,
            "crates/hgl_cli/tests/fixtures/bad.hgl",
            "module bad\nconst n: i64 = true",
        )?;
        write(
            tree,
            "crates/hgl_cli/tests/fixtures/good.hgl",
            "module good",
        )?;
        let diff =
            b"crates/hgl_cli/tests/fixtures/bad.hgl\0crates/hgl_cli/tests/fixtures/good.hgl\0";
        assert_eq!(run_diff(tree, diff)?, 1);
        if std::env::var_os("HGL_TEST_ROOT").is_none() {
            assert_eq!(fs::read_to_string(tree.join("checked"))?.lines().count(), 2);
        }
        Ok(())
    }
}
