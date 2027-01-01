//! Sources written in HGL, by the record that both targets give, in the other places of
//! one, and by what a value of one costs.

use super::*;

/// SOURCE-1 to SOURCE-4, CAP-2, CAP-3, CAP-6, CTRL-2, CTRL-17, MAP-7, TIME-7, GEN-2: state
/// and locals from one `yield` to the next, loops, a time that has passed, two values at one time, an end, a
/// failure inside, `start` and `stop`, each type of result, a source in a branch and in a
/// member of a `map`, and the clock, the log and the store in one. The test `sources_on_the_sdk` of `hgl_cli` holds hgraph to the
/// same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn sources_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/sources.hgl"),
        include_str!("../../../tests/goldens/sources.txt"),
    );
}

/// The program of `tests/goldens/scalar`, which has hand-written nodes there, with every
/// node and its source `ticks` from HGL. Its record is the same one of hgraph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_scalar_example_runs_whole() {
    let read = |path: &str| fs::read_to_string(golden().join(path)).unwrap();
    let (common, scalar) = (read("hgl/common.hgl"), read("hgl/scalar.hgl"));
    let directory = scratch();
    let made = record(
        directory.path(),
        &[("common.hgl", &common), ("scalar.hgl", &scalar)],
    );
    let expected = read("hgraph.txt").replacen("target hgraph\n", "target hgl-rust\n", 1);
    assert_eq!(made, expected);
}

/// ERR-17, SOURCE-2, SOURCE-3: what fails inside a source is named at its own line, and
/// a time that is refused at its `yield`. The test `failures_in_a_source_on_the_sdk` of
/// `hgl_cli` holds hgraph to the same file and lines.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_failure_in_a_source_names_its_line() {
    let directory = scratch();
    let file = directory.path().join("source_failures.hgl");
    let source = include_str!("../../../tests/goldens/source_failures.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, record) = recorded(&file, directory.path());
    let expected = include_str!("../../../tests/goldens/source_failures.txt");
    assert_eq!(
        record,
        expected.replacen("target hgraph\n", "target hgl-rust\n", 1)
    );
    assert_eq!(outcomes.len(), 2);
    for (outcome, what) in outcomes.iter().zip([
        ": source_failures.hgl:6: numeric.division_by_zero, in run of `late`",
        ": source_failures.hgl:10: yield.non_increasing_time, in run of `twice`",
    ]) {
        assert!(said(outcome).ends_with(what), "{}", said(outcome));
    }
}

/// CAP-2, SOURCE-1, TIME-5: what a source logs in `start`, on each side of a `yield` and in
/// `stop`. The test `sources_on_the_sdk` of `hgl_cli` holds hgraph to the same messages.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_source_logs_from_each_hook() {
    let source = include_str!("../../../tests/goldens/source_log.hgl");
    let directory = scratch();
    let keep = directory.path().join("w");
    shared_runtime::write_to(&keep);
    let made = Checked::from_source(directory.path(), source);
    let built = Workspace::open(Some(&keep), &[])
        .unwrap()
        .build(&made.output, None, Optimisation::None)
        .unwrap();
    let output = std::process::Command::new(built.executable)
        .arg(directory.path().join("results"))
        .arg("demo.source_log::told")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "1us warning tells: noted: starts\n\
         1us warning tells: noted: before the value\n\
         2us warning tells: noted: after the value\n\
         2us warning tells: noted: stops\n"
    );
}

/// The other places of a source: a loop in a loop, two blocks that bind one name, a list
/// and a struct that outlive a `yield`, a loop over a dictionary, a loop that binds what
/// nothing reads, a body that never yields, a window of its values, a source that two
/// graphs share, and names that Rust has a use for.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn sources_compile_in_the_other_places() {
    let source = "module m
struct Quote {
    bid: i64
    ask: i64
}
fn nested(const n: i64) -> i64 {
    for i in 0..<n {
        for j in 0..<2 { yield 1us: i * 10 + j }
    }
}
fn apart(const n: i64) -> i64 {
    for i in 0..<n {
        if i == 1 {
            let x = i + 100
            yield 1us: x
            yield 1us: x + 1
        } else {
            let x = i + 200
            yield 1us: x
            yield 1us: x + 1
        }
    }
}
fn kept_list() -> i64 {
    let xs = [4, 5, 6]
    yield 1us: xs[0]
    yield 1us: xs[2]
    for x in xs { yield 1us: x }
}
fn kept_quote(const by: i64) -> Quote {
    let q = Quote(bid: by, ask: by + 1)
    yield 1us: q
    yield 1us: q
}
fn ask_of(q: Quote) -> i64 { when valid(q.ask) { return q.ask } }
fn asks() -> i64 => ask_of(kept_quote(7))
fn entries() -> i64 {
    for k, v in ({1: 10}) { yield 1us: k + v }
}
fn unread() -> i64 { for k in 0..<2 { yield 1us: 9 } }
fn silent(const on: bool) -> i64 { if on { yield 1us: 1 } }
fn countdown() -> i64 {
    cache left: i64 = 2
    while {
        if left == 0 { return }
        yield 1us: left
        left -= 1
    }
}
fn samples() -> rolling_window<list<i64>, 2> {
    yield 0s: [1]
    yield 1us: [2, 3]
}
fn held(window: rolling_window<list<i64>, 2>) -> i64 {
    when all_valid(window) { return len(window) }
}
fn helds() -> i64 => held(samples())
fn again() -> i64 {
    let xs = [1, 2]
    for k in 0..<2 {
        for x in xs { yield 1us: x + k }
    }
}
fn rows() -> i64 {
    for row in [[1, 2], [3]] {
        yield 1us: len(row)
        for x in row { yield 1us: x + row[0] }
    }
}
fn arrivals() -> rolling_window<i64, 2> {
    yield 0s: 1
    yield 1us: 2
}
fn total(window: rolling_window<i64, 2>) -> i64 {
    when all_valid(window) { return window[0] + window[1] }
}
fn totals() -> i64 => total(arrivals())
fn named(const at: i64) -> i64 {
    let self = at + 1
    yield 1us: self
    yield 1us: self
}
fn shared(const n: i64) -> i64 => nested(n) + nested(n)
test results {
    assert eval nested(2) == [_, 0, 1, 10, 11]
    assert eval apart(2) == [_, 200, 201, 101, 102]
    assert eval kept_list() == [_, 4, 6, 4, 5, 6]
    assert eval asks() == [_, 8, 8]
    assert eval entries() == [_, 11]
    assert eval unread() == [_, 9, 9]
    assert eval silent(false) == []
    assert eval countdown() == [_, 2, 1]
    assert eval totals() == [_, 3]
    assert eval helds() == [_, 2]
    assert eval again() == [_, 1, 2, 2, 3]
    assert eval rows() == [_, 2, 2, 3, 1, 6]
    assert eval named(3) == [_, 4, 4]
    assert eval shared(1) == [_, 0, 2]
}
";
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// SOURCE-4, CTRL-17: the state of a source lies in its frame, and a value allocates
/// nothing. `sources_probe.rs` counts that for the generated `ticks` of the scalar example,
/// and for some that go through a list, its rows and their elements again and again.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_value_of_a_source_allocates_nothing() {
    let directory = scratch();
    let text = fs::read_to_string(golden().join("hgl/common.hgl")).unwrap();
    let source = format!(
        "{text}
export fn cycled(const n: i64) -> i64 {{
    state sent: i64 = 0
    {{
        let xs = [1, 2]
        while sent < n {{
            for x in xs {{
                sent += 1
                yield 1us: x
            }}
        }}
    }}
}}
export fn rows(const n: i64) -> i64 {{
    state sent: i64 = 0
    {{
        let table: list<list<i64>> = [[1], [2]]
        while sent < n {{
            for row in table {{
                sent += 1
                yield 1us: row[0]
            }}
        }}
    }}
}}
export fn cells(const n: i64) -> i64 {{
    state sent: i64 = 0
    {{
        let table: list<list<i64>> = [[1], [2]]
        while sent < n {{
            for row in table {{
                for x in row {{
                    sent += 1
                    yield 1us: x
                }}
            }}
        }}
    }}
}}
test smoke {{
    eval ticks(1)
    eval cycled(2)
    eval rows(2)
    eval cells(2)
}}
"
    );
    let mut output = Checked::from_source(directory.path(), &source).output;
    output.files.push(File {
        path: "program/src/alloc_count.rs".into(),
        text: include_str!("../../../../../runtime/rust/alloc_count/src/lib.rs").into(),
    });
    run_probe(
        directory.path(),
        &mut output,
        include_str!("../../../tests/goldens/sources_probe.rs"),
    );
}
