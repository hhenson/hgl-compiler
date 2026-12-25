//! Programs that the transpiler writes whole, through `hgl test`: compiled with
//! Cargo and run. No node is written yet, so their graphs wire none.

use super::*;

/// Names that Rust or the generated code has a use for, as functions,
/// parameters, locals and tests; a function, a parameter and a local that
/// nothing uses; and a statement that nothing reaches.
const NAMES: &str = "module names.all

use a.b_c as first
use a_b.c as second
use core2 as third
use hgl.engine as fourth
use tests as fifth

fn match(self: i64, Self: f64, crate: bool, const wiring: i64, const at: i64 = 2) -> i64 => self
fn at(Wire: i64, In: i64) -> i64 => In
fn wiring(value: i64) -> i64 => value
fn self(FILE: i64) -> i64 => FILE
fn None(Some: i64) -> i64 => Some
fn Ok(value: i64) -> i64 => value
fn a_(value: i64) -> i64 => value
fn _a(value: i64) -> i64 => value
fn a__b(value: i64) -> i64 => value
fn bench_common(value: i64) -> i64 => value

fn left(value: i64) -> i64 {
    return value
    let after = a_(value)
    return after
}

fn bound(value: i64, x: f64, on: bool, unread: i64) -> i64 {
    let Err = value
    var temp0 = match(None(Err), x, on, -1)
    temp0 = at(In: wiring(self(temp0)), Wire: Ok(value))
    let a_ = a_(temp0)
    let _a = _a(a_)
    let a__b = a__b(_a)
    let never = bench_common(a__b)
    for crate in 0..<3 {
        let gen = match(a__b, x, on, crate)
        temp0 = gen
    }
    for i in 7..<9 { let gen = wiring(temp0)
        temp0 = gen }
    return temp0
}

fn all(const n: i64) {
    first::quiet(n)
    second::quiet(n)
    third::quiet(n)
    fourth::quiet(n)
    fifth::quiet(n)
    for k in 0..<n { first::quiet(k) }
}

test at { eval all(3) }
test all { eval all(-9223372036854775808)
    eval all(0) }
test None { }
";

/// A module `path` with one function that can be called from another.
fn quiet(path: &str) -> String {
    format!("module {path}\n\nexport fn quiet(const n: i64) {{ }}\n")
}

/// Writes `files`, each a path and its text, runs `hgl test` on them, and gives
/// the record. The workspace is then in `w`.
fn record(directory: &Path, files: &[(&str, &str)]) -> String {
    let root = directory.join("hgl");
    fs::create_dir(&root).unwrap();
    for (path, text) in files {
        fs::write(root.join(path), text).unwrap();
    }
    let record = directory.join("record.txt");
    let status = test(
        &arguments(&root, &directory.join("w")),
        &Selection::default(),
        None,
        Some(RecordFile::create(&record, TARGET).unwrap()),
    );
    let success = format!("{:?}", ExitCode::SUCCESS);
    assert_eq!(format!("{:?}", status.unwrap()), success);
    fs::read_to_string(&record).unwrap()
}

/// LEX-1: every HGL name becomes a Rust one that compiles, with no warning, and
/// a call reaches its own function where a local has its name (UNIT-12).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn any_name_compiles_and_nothing_is_warned_of() {
    let directory = scratch();
    let record = record(
        directory.path(),
        &[
            ("names.hgl", NAMES),
            ("one.hgl", &quiet("a.b_c")),
            ("two.hgl", &quiet("a_b.c")),
            ("three.hgl", &quiet("core2")),
            ("four.hgl", &quiet("hgl.engine")),
            ("five.hgl", &quiet("tests")),
        ],
    );
    let runs = "target hgl-rust\n\
                test names.all::at\neval 52\nended\npassed\n\
                test names.all::all\neval 53\nended\neval 54\nended\npassed\n\
                test names.all::None\npassed\n";
    assert_eq!(record, runs);
    let workspace = directory.path().join("w");
    for name in [
        "a_b_1c",
        "a_1b_c",
        "core2",
        "hgl_engine_",
        "tests",
        "names_all",
    ] {
        assert!(workspace.join("crates").join(name).is_dir(), "{name}");
    }
    // Cargo says again what it said of a crate that is up to date.
    assert_eq!(built_by_hand(&workspace), "");
}
