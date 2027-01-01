//! Runs `hgl format` the way a user would.

mod common;

use std::fs;
use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use common::{hgl, scratch, text, write};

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
