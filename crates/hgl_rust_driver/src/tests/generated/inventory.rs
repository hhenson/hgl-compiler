//! The one list of the programs in HGL that have a record of hgraph. The tests that build
//! a program with Cargo take it and its record from here, by the name of the record. So
//! does the check that needs no Cargo: the target writes every test of each (#5637).

use std::collections::BTreeSet;

use walkdir::WalkDir;

use super::*;

/// A program and hgraph's record of it.
pub(super) struct Fixture {
    /// The record, from `tests/goldens`. It names the fixture.
    record: &'static str,
    /// The program, from the folder of this crate: a file, or a folder of files.
    program: &'static str,
    /// Each file of a folder, and none where the program is a file.
    files: &'static [&'static str],
}

const fn fixture(record: &'static str, program: &'static str) -> Fixture {
    folder(record, program, &[])
}

const fn folder(
    record: &'static str,
    program: &'static str,
    files: &'static [&'static str],
) -> Fixture {
    Fixture {
        record,
        program,
        files,
    }
}

/// Each of them. `READERS` of `hgl_build_tool` starts the check without Cargo for a change
/// of one, so it lists the programs that are not in `tests/goldens` too.
const FIXTURES: &[Fixture] = &[
    folder(
        "arithmetic/hgraph.txt",
        "tests/goldens/arithmetic/hgl",
        &["arithmetic.hgl", "reals.hgl"],
    ),
    fixture(
        "assertions/hgraph.txt",
        "tests/goldens/assertions/assertions.hgl",
    ),
    fixture("branch_parts.txt", "tests/goldens/branch_parts.hgl"),
    fixture("branches.txt", "tests/goldens/branches.hgl"),
    fixture("capabilities.txt", "tests/goldens/capabilities.hgl"),
    fixture(
        "captures/captures.txt",
        "tests/goldens/captures/captures.hgl",
    ),
    fixture("changes.txt", "tests/goldens/changes.hgl"),
    fixture("composites.txt", "tests/goldens/composites.hgl"),
    fixture("deltas/deltas.txt", "tests/goldens/deltas/deltas.hgl"),
    fixture("desk.txt", "tests/goldens/desk.hgl"),
    fixture("entries.txt", "tests/goldens/entries.hgl"),
    fixture("format/format.txt", "tests/goldens/format/format.hgl"),
    fixture(
        "hooks/hooks.txt",
        "../hgl_cli/tests/hgraph/fixtures/values/demo.hooks.hgl",
    ),
    fixture("keyed.txt", "tests/goldens/keyed.hgl"),
    fixture("lists.txt", "tests/goldens/lists.hgl"),
    fixture("map_forms.txt", "tests/goldens/map_forms.hgl"),
    fixture("map_lists.txt", "tests/goldens/map_lists.hgl"),
    fixture("maps.txt", "tests/goldens/maps.hgl"),
    fixture("nodes/hgraph.txt", "tests/goldens/nodes/nodes.hgl"),
    fixture("nullables.txt", "tests/goldens/nullables.hgl"),
    fixture("ordinary.txt", "tests/goldens/ordinary.hgl"),
    fixture("places.txt", "tests/goldens/places.hgl"),
    fixture(
        "recordings/hgraph.txt",
        "tests/goldens/recordings/recordings.hgl",
    ),
    fixture("reductions.txt", "tests/goldens/reductions.hgl"),
    fixture(
        "references/references.txt",
        "tests/goldens/references/references.hgl",
    ),
    fixture("results.txt", "tests/goldens/results.hgl"),
    folder(
        "scalar/hgraph.txt",
        "tests/goldens/scalar/hgl",
        &["common.hgl", "scalar.hgl"],
    ),
    fixture("signals/signals.txt", "tests/goldens/signals/signals.hgl"),
    fixture("sinks/hgraph.txt", "tests/goldens/sinks/sinks.hgl"),
    fixture("source_failures.txt", "tests/goldens/source_failures.hgl"),
    fixture("sources.txt", "tests/goldens/sources.hgl"),
    fixture("statements.txt", "tests/goldens/statements.hgl"),
    fixture(
        "temporal_records/hgraph.txt",
        "tests/goldens/temporal_records/temporal_records.hgl",
    ),
    folder(
        "traces/hgraph.txt",
        "tests/goldens/traces/hgl",
        &["traces.hgl"],
    ),
    fixture(
        "whole_reads/hgraph.txt",
        "../hgl_cli/tests/hgraph/fixtures/validity/demo.dictionary_whole_reads.hgl",
    ),
    fixture("windows.txt", "tests/goldens/windows.hgl"),
];

/// The fixture with this record.
pub(super) fn of(record: &str) -> &'static Fixture {
    FIXTURES
        .iter()
        .find(|fixture| fixture.record == record)
        .unwrap_or_else(|| panic!("{record} is not in FIXTURES"))
}

fn goldens() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("tests/goldens")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

impl Fixture {
    /// Where the program lies.
    pub(super) fn program(&self) -> PathBuf {
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join(self.program)
    }

    /// The text of a program of one file.
    pub(super) fn source(&self) -> String {
        read(&self.program())
    }

    /// Each file of a program that is a folder, with its text.
    pub(super) fn files(&self) -> Vec<(&'static str, String)> {
        let folder = self.program();
        let files = self.files.iter();
        files
            .map(|&name| (name, read(&folder.join(name))))
            .collect()
    }

    /// What hgraph recorded, as the record of this target has it.
    pub(super) fn expected(&self) -> String {
        let record = read(&goldens().join(self.record));
        record.replacen("target hgraph\n", "target hgl-rust\n", 1)
    }
}

/// The files below `folder` with this extension. `WalkDir` follows no link, and gives an
/// error for what it cannot read.
fn files_in(folder: &Path, extension: &str) -> BTreeSet<PathBuf> {
    WalkDir::new(folder)
        .into_iter()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|path| path.extension().is_some_and(|of| of == extension))
        .collect()
}

/// Where `listed` and the files that are there differ.
fn compare(listed: &BTreeSet<PathBuf>, there: &BTreeSet<PathBuf>, problems: &mut Vec<String>) {
    for path in there.symmetric_difference(listed) {
        let what = if listed.contains(path) {
            "FIXTURES lists this file, which is not there"
        } else {
            "FIXTURES does not list this file"
        };
        problems.push(format!("{}: {what}", path.display()));
    }
}

/// Where [`FIXTURES`] does not fit the files.
fn listing_problems() -> Vec<String> {
    let mut problems = Vec::new();
    let goldens = goldens();
    let listed = FIXTURES.iter().map(|fixture| goldens.join(fixture.record));
    let listed: BTreeSet<_> = listed.collect();
    if listed.len() != FIXTURES.len() {
        problems.push("FIXTURES names a record twice".to_owned());
    }
    compare(&listed, &files_in(&goldens, "txt"), &mut problems);
    for fixture in FIXTURES {
        let program = fixture.program();
        if fixture.files.is_empty() {
            if !program.is_file() {
                problems.push(format!("{}: no such program", program.display()));
            }
        } else if program.is_dir() {
            let listed = fixture.files.iter().map(|name| program.join(name));
            compare(&listed.collect(), &files_in(&program, "hgl"), &mut problems);
        } else {
            problems.push(format!("{}: no such folder", program.display()));
        }
    }
    problems
}

/// A check of a hand-kept list, which `list_checks.rs` of `hgl_build_tool` names: each
/// record is listed, and each record, program and file of a program that is listed is there.
#[test]
fn the_listed_fixtures_are_those_there() {
    let problems = listing_problems();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Each listed program checks, and the target writes each of its tests. The tests that
/// build them need Cargo and run on main alone (#5400). This one runs with a change that
/// breaks a program, moves it or takes it or a file of it away.
#[test]
fn the_record_fixtures_are_written_whole() {
    let mut problems = listing_problems();
    // hgraph runs the program of `windows::a_window_passes_on_what_arrived` too, but no
    // record of it is kept.
    let windows = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_cli/tests/hgraph/fixtures/outputs/demo.passed_windows.hgl");
    if !windows.is_file() {
        problems.push(format!("{}: no such program", windows.display()));
    }
    for program in FIXTURES.iter().map(Fixture::program).chain([windows]) {
        match unwritten(&program) {
            Ok(tests) => problems.extend(tests.into_iter().map(|(_, reason)| reason)),
            Err(text) => problems.push(text),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
