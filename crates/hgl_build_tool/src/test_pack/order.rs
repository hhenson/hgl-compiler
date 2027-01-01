//! The order in which the test programs of a step start (#4677).

use std::path::Path;
use std::time::Duration;

use super::Program;

/// The long programs by their processor time, longest first, each with the
/// crate's folder and the label that Cargo prints. A long program that starts
/// last keeps one lane busy while the others stand idle. A wrong place costs
/// time only, so the list needs no change for a small difference. The step
/// names the programs that [`misplaced`] finds.
const LONGEST_FIRST: &[(&str, &str)] = &[
    ("crates/hgl_analyser", "tests/analyser/analyser_values.rs"),
    ("crates/hgl_analyser", "tests/analyser/analyser_calls.rs"),
    (
        "crates/hgl_analyser",
        "tests/analyser/analyser_generic_instances.rs",
    ),
    ("crates/hgl_analyser", "tests/analyser/analyser_generics.rs"),
    // Not measured: by its number of tests, which is near that of the one before.
    (
        "crates/hgl_analyser",
        "tests/analyser/analyser_declarations.rs",
    ),
    ("crates/hgl_hgraph", "tests/emit.rs"),
    ("crates/hgl_lower", "unittests src/lib.rs"),
    ("crates/hgl_analyser", "unittests src/lib.rs"),
    ("crates/hgl_cli", "tests/documents.rs"),
    ("crates/hgl_analyser", "tests/analyser/analyser_graphs.rs"),
    ("crates/hgl_cli", "tests/hgraph.rs"),
    ("crates/hgl_driver", "tests/shared_core.rs"),
    ("crates/hgl_cli", "tests/rejection_owners.rs"),
    ("runtime/rust", "unittests src/lib.rs"),
    ("crates/hgl_cli", "tests/project.rs"),
    ("crates/hgl_cli", "tests/prepare.rs"),
    ("crates/hgl_driver", "unittests src/lib.rs"),
    ("crates/hgl_cli", "tests/check.rs"),
    ("runtime/rust", "tests/graph/main.rs"),
    ("crates/hgl_rust", "unittests src/lib.rs"),
];

/// The program's place in the queue. One that is not listed comes after
/// those that are.
pub(super) fn place(program: &Program) -> usize {
    LONGEST_FIRST
        .iter()
        .position(|&(folder, label)| {
            program.crate_dir == Path::new(folder) && program.label == label
        })
        .unwrap_or(LONGEST_FIRST.len())
}

/// Whether the list names the program.
pub(super) fn is_listed(program: &Program) -> bool {
    place(program) < LONGEST_FIRST.len()
}

/// The programs whose measured time does not fit the list, as a note for each:
/// over 2 % of `total` and not listed, or listed and under 0.5 %. Each program
/// has its name, whether it is listed, and its processor time.
pub(super) fn misplaced<'a>(
    programs: impl Iterator<Item = (&'a str, bool, Duration)>,
    total: Duration,
) -> Vec<String> {
    programs
        .filter_map(|(name, listed, cpu)| {
            // Whole durations: a rounded share can be over a limit that it is at.
            let advice = match listed {
                false if cpu * 50 > total => "not listed",
                true if cpu * 200 < total => "listed",
                _ => return None,
            };
            let percent = 100.0 * cpu.as_secs_f64() / total.as_secs_f64();
            Some(format!(
                "LONGEST_FIRST: {name} is {advice} and took {percent:.2} % of the processor time"
            ))
        })
        .collect()
}

/// A program at a limit is left where it is.
#[test]
fn a_program_in_the_wrong_place_is_named() {
    let programs = [
        ("new and long", false, 210),
        ("new at the limit", false, 200),
        ("old and long", true, 500),
        ("old at the limit", true, 50),
        ("old and short", true, 30),
        ("new and short", false, 10),
    ];
    let notes = misplaced(
        programs
            .into_iter()
            .map(|(name, listed, ms)| (name, listed, Duration::from_millis(ms))),
        Duration::from_secs(10),
    );
    assert_eq!(
        notes,
        [
            "LONGEST_FIRST: new and long is not listed and took 2.10 % of the processor time",
            "LONGEST_FIRST: old and short is listed and took 0.30 % of the processor time",
        ]
    );
}

/// As a floating point number, the share of 70 ms in 3.5 s is over 2 %.
#[test]
fn a_share_at_the_limit_is_not_rounded_over_it() {
    let notes = |ms| {
        let program = ("new", false, Duration::from_millis(ms));
        misplaced([program].into_iter(), Duration::from_millis(3500))
    };
    assert!(notes(70).is_empty(), "{:?}", notes(70));
    assert_eq!(notes(71).len(), 1);
}

/// A renamed program would lose its place without a word.
#[test]
fn every_listed_program_has_its_source() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    for &(folder, label) in LONGEST_FIRST {
        let source = label.strip_prefix("unittests ").unwrap_or(label);
        assert!(root.join(folder).join(source).is_file(), "{folder} {label}");
    }
}
