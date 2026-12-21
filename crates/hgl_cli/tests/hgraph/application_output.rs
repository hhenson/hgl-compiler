//! RUN-1, CRUN-8, TST-16, TYPE-16, TYPE-16a on the C++ SDK: an
//! application's output is core's recording of its result, read as test
//! eval reads it (hgl-compiler#1346). `emit::application_output` checks
//! the generated types.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// The entries of hgl-compiler#1346 and a test that evals each.
const ENTRIES: &str = r#"module probe.entries

export struct Pair {
    a: i64
    b: i64
}

export fn pulse() -> i64 {
    yield 1us: 4
    yield 1us: 5
}

fn last_two(x: i64) -> rolling_window<i64, 2, 2> {
    when { return x }
}

fn last_span(x: i64) -> rolling_window<i64, 3us, 0us> {
    when { return x }
}

export fn counted() -> rolling_window<i64, 2, 2> => last_two(pulse())
export fn timed() -> rolling_window<i64, 3us, 0us> => last_span(pulse())

export fn plain() -> Pair {
    yield 1us: Pair(a: 4, b: 5)
}

export fn wrapped() -> atomic<Pair> {
    yield 1us: Pair(a: 4, b: 5)
}

fn latest_pair(x: i64) -> rolling_window<Pair, 2, 1> {
    when { return Pair(a: x, b: x + 1) }
}

export fn paired() -> rolling_window<Pair, 2, 1> => latest_pair(pulse())

fn collect(x: i64) -> rolling_window<i64, 2us, 0s> {
    when { return x }
}

fn ticks() -> dict<i64, i64> {
    yield 1us: {1: 7}
}

export fn keyed() -> dict<i64, rolling_window<i64, 2us, 0s>> => map(collect, ticks())

test same_entries {
    assert eval pulse() == [_, 4, 5]
    assert eval counted() == [_, 4, 5]
    assert eval timed() == [_, 4, 5]
    assert eval plain() == [_, Pair(a: 4, b: 5)]
    assert eval wrapped() == [_, Pair(a: 4, b: 5)]
    assert eval paired() == [_, Pair(a: 4, b: 5), Pair(a: 5, b: 6)]
    assert eval keyed() == [
        _,
        delta<dict<i64, rolling_window<i64, 2us, 0s>>>(updated: {1: 7}),
        _, _,
        delta<dict<i64, rolling_window<i64, 2us, 0s>>>(),
    ]
}
"#;

/// Each entry and what its application writes: the microsecond after the
/// epoch of each publication and its text. The run starts at the epoch's
/// first microsecond. The runtime names a dictionary of windows by the
/// list each window holds, as its C++ type has no window's sizes
/// (hgl-compiler#2038).
const OUTPUTS: [(&str, &[(u32, &str)]); 7] = [
    ("pulse", &[(2, "4"), (3, "5")]),
    ("counted", &[(2, "4"), (3, "5")]),
    ("timed", &[(2, "4"), (3, "5")]),
    ("plain", &[(2, "delta<probe.entries::Pair>(a: 4, b: 5)")]),
    ("wrapped", &[(2, "probe.entries::Pair(a: 4, b: 5)")]),
    (
        "paired",
        &[
            (2, "probe.entries::Pair(a: 4, b: 5)"),
            (3, "probe.entries::Pair(a: 5, b: 6)"),
        ],
    ),
    (
        "keyed",
        &[
            (
                2,
                "delta<dict<i64, list<i64>>>(updated: [1: 7], removed: [])",
            ),
            (5, "delta<dict<i64, list<i64>>>(updated: [], removed: [])"),
        ],
    ),
];

/// CRUN-8: each entry's application, `eval` and `run`, writes what core
/// recorded of its result, with no `store.key_type` failure: a window's
/// arrivals, including the first below a count minimum, and nothing for
/// an expiry alone (TYPE-16a, END-3); an atomic struct whole (TYPE-16);
/// a struct field by field; and a dictionary of windows its changes
/// (TYPE-11). The same entries pass test eval.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn application_output_matches_test_eval_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application_output");
    let source = root.join("src");
    write(&source, "entries.hgl", ENTRIES);
    for (entry, _) in OUTPUTS {
        write(
            &source,
            &format!("{entry}_app.hgl"),
            &format!(
                "application probe.entries.{entry}_app\n\
                 use probe.entries::{{{entry}}}\n\
                 eval {entry}()\n"
            ),
        );
    }
    let kept = root.join("build");
    let tests = hgl_in(
        &[
            "test",
            &argument(&source),
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
        ],
        &[],
        &[],
    );
    let stdout = text(&tests.stdout);
    assert_eq!(
        tests.status.code(),
        Some(0),
        "{stdout}{}",
        text(&tests.stderr)
    );
    assert!(
        stdout.contains("passed   executable  probe.entries::same_entries\n"),
        "{stdout}"
    );
    for (entry, published) in OUTPUTS {
        let path = format!("probe.entries.{entry}_app");
        let output = hgl_in(
            &[
                "run",
                &argument(&source),
                "--target",
                "hgraph",
                "--keep",
                &argument(&kept),
                "--application",
                &path,
            ],
            &[],
            &[],
        );
        let count = published.len();
        let noun = if count == 1 {
            "publication"
        } else {
            "publications"
        };
        let expected: String = published
            .iter()
            .map(|(at, value)| format!("1970-01-01T00:00:00.00000{at}Z  {value}\n"))
            .chain([format!("ran {path} on hgraph: {count} {noun}\n")])
            .collect();
        assert_eq!(
            (text(&output.stdout), output.status.code()),
            (expected, Some(0)),
            "{entry}: {}",
            text(&output.stderr)
        );
    }
}
