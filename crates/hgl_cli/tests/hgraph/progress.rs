//! The progress of a build and a test run on the SDK, off a terminal
//! (hgl-compiler#1941): a line for each phase, with its time, and the
//! summary. `tests/progress.rs` has the front end's phases and `--quiet`.

use super::{CALC, argument, common::PROGRESS, hgl_in, scratch, sdk_named, text, write};

/// The lines of `stderr` that are progress, each with its time taken
/// off, without those printed while a phase goes on, and without the
/// runtime library's, which only a toolchain's first build has.
fn phases(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|line| line.starts_with("hgl: ") && !line.contains("... "))
        .filter(|line| !line.starts_with("hgl: building the runtime library"))
        .map(|line| match line.rsplit_once(" (") {
            Some((head, _)) if line.ends_with(')') => head.to_string(),
            _ => line.split("; ").next().unwrap_or(line).to_string(),
        })
        .collect()
}

/// The number of a line's `k of N`, where both are the same; panics
/// where they are not.
fn all_of(line: &str, prefix: &str, noun: &str) -> usize {
    let counts = line
        .strip_prefix(prefix)
        .unwrap_or_else(|| panic!("{line} starts with {prefix}"));
    let (done, total) = counts.split_once(" of ").expect("k of N");
    let total = total.split(' ').next().unwrap();
    assert_eq!(done, total, "{line}");
    assert!(line.contains(noun), "{line}");
    total.parse().unwrap()
}

/// A fresh build says it read, checked, lowered and generated the
/// program, compiled every unit it generated and linked the test
/// executable; a second build reuses the first and compiles nothing.
/// A test run says how many cases it ran.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_build_shows_its_phases_off_a_terminal() {
    if !sdk_named() {
        return;
    }
    let root = scratch("progress");
    let file = write(&root, "src/calc.hgl", CALC);
    let kept = argument(&root.join("build"));
    let build = ["build", &file, "--tests", "--out", &kept];
    let plain = [(PROGRESS, "plain")];
    let built = hgl_in(&build, &plain, &[]);
    let stderr = text(&built.stderr);
    assert_eq!(built.status.code(), Some(0), "{stderr}");
    let lines = phases(&stderr);
    let [
        reading,
        checking,
        lowering,
        generating,
        compiling,
        linking,
        done,
    ] = lines.as_slice()
    else {
        panic!("seven phase lines and the summary: {stderr}");
    };
    assert_eq!(reading, "hgl: reading: 1 file, 1 module");
    assert_eq!(checking, "hgl: checking");
    assert_eq!(lowering, "hgl: lowering");
    let units = generating
        .strip_prefix("hgl: generating: ")
        .and_then(|units| units.strip_suffix(" units"))
        .and_then(|units| units.parse::<usize>().ok())
        .unwrap_or_else(|| panic!("{generating}"));
    assert_eq!(all_of(compiling, "hgl: compiling: ", "units"), units);
    assert_eq!(all_of(linking, "hgl: linking: ", "executable"), 1);
    assert_eq!(
        done,
        &format!("hgl: done: 1 file, 1 module, 0 diagnostics, {units} units compiled, 0 reused")
    );

    let again = hgl_in(&build, &plain, &[]);
    let stderr = text(&again.stderr);
    assert_eq!(
        text(&again.stdout),
        text(&built.stdout).replace("built", "reused")
    );
    assert_eq!(
        phases(&stderr),
        [
            "hgl: reading: 1 file",
            "hgl: done: 1 file, 0 diagnostics, the build reused from the cache",
        ],
        "{stderr}"
    );

    let tested = hgl_in(
        &["test", &file, "--target", "hgraph", "--keep", &kept],
        &plain,
        &[],
    );
    let stderr = text(&tested.stderr);
    let lines = phases(&stderr);
    assert!(
        lines.contains(&"hgl: testing: 2 of 2 cases".to_string()),
        "{stderr}"
    );
    let quiet = hgl_in(
        &[
            "test", &file, "--target", "hgraph", "--keep", &kept, "--quiet",
        ],
        &plain,
        &[],
    );
    assert_eq!(text(&quiet.stdout), text(&tested.stdout));
    assert!(
        !text(&quiet.stderr).contains("hgl: "),
        "{}",
        text(&quiet.stderr)
    );
}
