//! Runs `hgl format` the way a user would.

mod common;

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use common::{hgl, scratch, text, workspace, write};

const UGLY: &str = "module m\nconst fn f( a:i64 )->i64 {\nreturn a+1\n}\n";
const NEAT: &str = "module m\nconst fn f(a: i64) -> i64 {\n    return a + 1\n}\n";
const BROKEN: &str = "module m\nconst fn f( => 1\n";

/// Runs `hgl format --stdin` with `arguments` on `input`.
fn piped(arguments: &[&str], input: &str) -> Output {
    let mut child = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["format", "--stdin"])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the hgl binary runs");
    let mut stdin = child.stdin.take().expect("a pipe");
    stdin.write_all(input.as_bytes()).expect("hgl reads it");
    // Dropped, the pipe closes, and the input ends.
    drop(stdin);
    child.wait_with_output().expect("hgl ends")
}

#[test]
fn files_are_formatted_in_place_and_a_rejected_one_is_not_touched() {
    let directory = scratch("in_place");
    let ugly = write(&directory, "ugly.hgl", UGLY);
    let neat = write(&directory, "in/neat.hgl", NEAT);
    let broken = write(&directory, "broken.hgl", BROKEN);
    let root = directory.display().to_string();

    let output = hgl(&["format", &root]);
    assert_eq!(output.status.code(), Some(1), "the syntax error");
    assert_eq!(text(&output.stdout), format!("{ugly}\n"));
    assert!(text(&output.stderr).contains("broken.hgl"));
    assert_eq!(fs::read_to_string(&ugly).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&neat).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&broken).unwrap(), BROKEN);

    let output = hgl(&["format", &ugly, &neat]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "", "nothing changes");
}

#[test]
fn check_names_the_files_and_writes_nothing() {
    let directory = scratch("check");
    let ugly = write(&directory, "ugly.hgl", UGLY);
    let neat = write(&directory, "neat.hgl", NEAT);
    let broken = write(&directory, "broken.hgl", BROKEN);

    let output = hgl(&["format", "--check", &ugly, &neat]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        format!("would change: {ugly}\n1 file would change, 1 has the layout\n")
    );
    assert_eq!(fs::read_to_string(&ugly).unwrap(), UGLY);

    assert_eq!(hgl(&["format", "--check", &neat]).status.code(), Some(0));
    assert_eq!(hgl(&["format", "--check", &broken]).status.code(), Some(1));
}

#[test]
fn standard_input_goes_to_standard_output() {
    let output = piped(&["--width", "80"], UGLY);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), NEAT);

    // The width breaks a line, and joins it again.
    let long = "module m\nconst A: list<i64> = [100000, 200000, 300000]\n";
    let broken = "module m\nconst A: list<i64> = [\n    100000, 200000, 300000\n]\n";
    assert_eq!(text(&piped(&["--width", "40"], long).stdout), broken);
    assert_eq!(text(&piped(&[], broken).stdout), long);

    // What has the layout is written all the same.
    assert_eq!(text(&piped(&[], NEAT).stdout), NEAT);

    let output = piped(&["--name", "given.hgl"], BROKEN);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("given.hgl"));

    let output = piped(&["--check"], UGLY);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(piped(&["--check"], NEAT).status.code(), Some(0));
}

#[test]
fn arguments_that_do_not_fit_are_refused() {
    for arguments in [
        &["format"][..],
        &["format", "--name", "a.hgl", "b.hgl"],
        &["format", "--stdin", "b.hgl"],
        &["format", "--width", "39", "b.hgl"],
        &["format", "--width", "401", "b.hgl"],
        &["format", "no/such/file.hgl"],
    ] {
        assert_eq!(hgl(arguments).status.code(), Some(2), "{arguments:?}");
    }
}

/// Runs `hgl format` with `arguments` in `directory`, and expects `status`.
fn inside(directory: &Path, arguments: &[&str], status: i32) -> Output {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(directory)
        .arg("format")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("the hgl binary runs");
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    output
}

const LONG: &str = "module m\nconst A: list<i64> = [100000, 200000, 300000]\n";
const SHORT: &str = "module m\nconst A: list<i64> = [\n    100000, 200000, 300000\n]\n";

#[test]
fn with_no_path_the_projects_sources_and_tests_are_formatted_to_its_width() {
    let directory = scratch("project");
    let manifest = "source = ['src']\ntests = ['cases']\n[format]\nwidth = 40\n";
    write(&directory, "hgl.toml", manifest);
    let source = write(&directory, "src/a.hgl", LONG);
    let case = write(&directory, "cases/b.hgl", LONG);
    let other = write(&directory, "other/c.hgl", LONG);

    // Found from a directory below the manifest too.
    let output = inside(&directory.join("other"), &["--check"], 1);
    assert!(text(&output.stdout).contains("2 files would change, 0 have the layout"));
    inside(&directory, &[], 0);
    assert_eq!(fs::read_to_string(&source).unwrap(), SHORT);
    assert_eq!(fs::read_to_string(&case).unwrap(), SHORT);
    assert_eq!(fs::read_to_string(&other).unwrap(), LONG, "no root has it");

    // `--width` replaces the setting for one run.
    inside(&directory, &["--width", "120"], 0);
    assert_eq!(fs::read_to_string(&source).unwrap(), LONG);
}

#[test]
fn a_file_has_the_width_of_the_nearest_manifest() {
    let directory = scratch("nearest");
    write(&directory, "hgl.toml", "[format]\nwidth = 40\n");
    write(&directory, "inner/hgl.toml", "");
    let outer = write(&directory, "a.hgl", LONG);
    let inner = write(&directory, "inner/b.hgl", LONG);

    let output = hgl(&["format", &directory.display().to_string()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(fs::read_to_string(&outer).unwrap(), SHORT);
    assert_eq!(fs::read_to_string(&inner).unwrap(), LONG);

    // `--name` finds the manifest of the text on standard input.
    assert_eq!(text(&piped(&["--name", &outer], LONG).stdout), SHORT);
    assert_eq!(text(&piped(&["--name", &inner], LONG).stdout), LONG);
    let absent = directory.join("absent/c.hgl").display().to_string();
    assert_eq!(text(&piped(&["--name", &absent], LONG).stdout), LONG);
}

#[test]
fn a_wrong_width_is_an_error_at_its_key() {
    let directory = scratch("wrong_width");
    let manifest = "source = ['.']\n[format]\nwidth = 39\n";
    write(&directory, "hgl.toml", manifest);
    let first = write(&directory, "a.hgl", UGLY);
    write(&directory, "b.hgl", UGLY);
    let reason = "`format.width`: must be a whole number from 40 to 400";

    for arguments in [&[][..], &["."], &["--stdin"]] {
        let output = inside(&directory, arguments, 2);
        let errors = text(&output.stderr);
        assert_eq!(errors.matches(reason).count(), 1, "said once: {errors}");
    }
    assert_eq!(fs::read_to_string(&first).unwrap(), UGLY);
    // With a width given, no manifest is asked for one.
    inside(&directory, &["--width", "80", "."], 0);
    assert_eq!(fs::read_to_string(&first).unwrap(), NEAT);
}

/// The repository's own HGL that is kept in the layout. The fixtures are not:
/// Rust tests name their lines (`docs/design/formatter.md`). A failure shows
/// what `hgl format examples` would change.
#[test]
fn the_examples_have_the_layout() {
    let examples = workspace().join("examples").display().to_string();
    let output = hgl(&["format", "--check", &examples]);
    if output.status.success() {
        return;
    }
    let directory = scratch("examples");
    let listed = text(&output.stdout);
    let mut changes = String::new();
    for path in listed
        .lines()
        .filter_map(|line| line.strip_prefix("would change: "))
    {
        let before = fs::read_to_string(path).unwrap();
        let after = text(&piped(&["--name", path], &before).stdout);
        let after = write(&directory, "after.hgl", &after);
        // Windows has no `diff`; there the names have to do.
        match Command::new("diff").args(["-u", path, &after]).output() {
            Ok(diff) => changes += &String::from_utf8_lossy(&diff.stdout),
            Err(error) => changes += &format!("no diff of {path}: {error}\n"),
        }
    }
    panic!(
        "run `hgl format examples`\n{listed}{}\n{changes}",
        text(&output.stderr)
    );
}
