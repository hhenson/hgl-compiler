//! GEN-4, GEN-5, TST-1: each stateful candidate of one operator, and each
//! test's stateful helper of one name, holds a state of its own, run
//! through the C++ emitter and native runtime (hgl-compiler#2220).
//! `emit::same_state` checks the registered names without an SDK.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// The issue's programs, the candidates' reader variants (ERR-15), and
/// the controls: candidates without `state`, a generic beside a concrete
/// one, and two that schedule a wake at a `datetime`. The tests share one process, so one that follows another
/// meets the states that one registered.
const TESTS: &str = r#"module probe.same_state

operator counted<T>(v: T) -> i64
impl fn counted(v: i64) -> i64 {
    state n: i64 = 0
    when { n += 1
        return n }
}
impl fn counted(v: str) -> i64 {
    state n: i64 = 0
    when { n += 10
        return n }
}
export fn both(x: i64, y: str) -> i64 => counted(x) + counted(y)

test one_graph { assert eval both(x: [1, 2], y: ["a", "b"]) == [11, 22] }
fn numbers(v: i64) -> i64 => counted(v)
fn words(v: str) -> i64 => counted(v)
test first_alone { assert eval numbers(v: [5, 5]) == [1, 2] }
test second_alone { assert eval words(v: ["a", "b"]) == [10, 20] }

fn both_read(x: i64?, y: str?) -> i64 => counted(x) + counted(y)
test readers_of_a_payload { assert eval both_read(x: [1, 2], y: ["a", "b"]) == [11, 22] }

operator sized<T>(v: T) -> i64
impl fn sized<T>(v: list<T>) -> i64 {
    state n: i64 = 0
    when { n += 1
        return n }
}
impl fn sized<T>(v: tuple<T, T>) -> i64 {
    state n: i64 = 0
    when { n += 10
        return n }
}
fn sized_list(v: list<i64>) -> i64 => sized(v)
fn sized_tuple(v: tuple<i64, i64>) -> i64 => sized(v)
test generic_list { assert eval sized_list(v: [[1], [2]]) == [1, 2] }
test generic_tuple { assert eval sized_tuple(v: [(1, 2), (3, 4)]) == [10, 20] }

operator beat<T>(const v: T) -> i64
impl fn beat(const v: i64) -> i64 { yield 1us: v }
impl fn beat(const v: str) -> i64 { yield 1us: 7 }
fn beat_number() -> i64 => beat(3)
fn beat_text() -> i64 => beat("a")
test first_source { assert eval beat_number() == [_, 3] }
test second_source { assert eval beat_text() == [_, 7] }

test helper_of_numbers {
    fn keep(v: i64) -> i64 {
        state last: i64 = 0
        when { last += v
            return last }
    }
    assert eval keep(v: [1, 2]) == [1, 3]
}
test helper_of_text {
    fn keep(v: str) -> str {
        state last: str = ""
        when { last = v
            return last }
    }
    assert eval keep(v: ["a", "b"]) == ["a", "b"]
}
test helper_of_the_same_text {
    fn keep(v: i64) -> i64 {
        state last: i64 = 0
        when { last += v
            return last }
    }
    assert eval keep(v: [1, 2]) == [1, 3]
}

operator plain<T>(v: T) -> i64
impl fn plain(v: i64) -> i64 { when { return 1 } }
impl fn plain(v: str) -> i64 { when { return 10 } }
fn plain_both(x: i64, y: str) -> i64 => plain(x) + plain(y)
test control_without_state { assert eval plain_both(x: [1], y: ["a"]) == [11] }

operator mixed<T>(v: T) -> i64
impl fn mixed<T>(v: T) -> i64 {
    state n: i64 = 0
    when { n += 1
        return n }
}
impl fn mixed(v: str) -> i64 {
    state n: i64 = 0
    when { n += 10
        return n }
}
fn mixed_both(x: i64, y: str) -> i64 => mixed(x) + mixed(y)
test control_generic_and_concrete {
    assert eval mixed_both(x: [1, 2], y: ["a", "b"]) == [11, 22]
}

operator woken<T>(v: T, const at: datetime) -> i64
impl fn woken(v: i64, const at: datetime) -> i64 {
    inject alarm
    start { schedule(alarm, at) }
    when scheduled() { return 1 }
}
impl fn woken(v: str, const at: datetime) -> i64 {
    inject alarm
    start { schedule(alarm, at) }
    when scheduled() { return 10 }
}
fn woken_both(x: i64, y: str, const at: datetime) -> i64 => woken(x, at) + woken(y, at)
test control_wakes_at_a_datetime {
    assert eval woken_both(x: [1], y: ["a"], at: @1970-01-01T00:00:00.000003Z) == [_, _, 11]
}
"#;

/// An application whose graph uses both candidates.
const APPLICATION: &str = r#"application probe.both_app

use probe.stateful::{both}

eval both()
"#;

/// The module the application runs.
const MODULE: &str = r#"module probe.stateful

operator counted<T>(v: T) -> i64
impl fn counted(v: i64) -> i64 {
    state n: i64 = 0
    when { n += 1
        return n }
}
impl fn counted(v: str) -> i64 {
    state n: i64 = 0
    when { n += 10
        return n }
}
fn numbers() -> i64 {
    yield 1us: 1
    yield 1us: 2
}
fn words() -> str {
    yield 1us: "a"
    yield 1us: "b"
}
export fn both() -> i64 => counted(numbers()) + counted(words())
"#;

/// GEN-4, GEN-5, TST-1: each case passes after those before it, whatever
/// state they registered.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn candidates_and_test_helpers_of_one_name_keep_their_own_state_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("same-state");
    let file = write(&root, "probe.same_state.hgl", TESTS);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 14 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// GEN-5, RUN-1: an application whose graph uses both candidates runs.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_of_two_stateful_candidates_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("same-state-application");
    write(&root, "stateful.hgl", MODULE);
    write(&root, "both_app.hgl", APPLICATION);
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert_eq!(
        (text(&output.stdout), output.status.code()),
        (
            "1970-01-01T00:00:00.000002Z  11\n\
             1970-01-01T00:00:00.000003Z  22\n\
             ran probe.both_app on hgraph: 2 publications\n"
                .to_string(),
            Some(0)
        ),
        "{}",
        text(&output.stderr)
    );
}
