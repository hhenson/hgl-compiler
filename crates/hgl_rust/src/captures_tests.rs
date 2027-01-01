//! `capture`, and what is made of an `error` and a `result`, as text (`graphs::captures`,
//! `nodes::outcomes`). The driver's `generated::captures` compiles and runs programs of it.

use crate::tests::module;

/// Nodes, and `source` after them.
fn written(source: &str) -> (String, Vec<String>) {
    module(&format!(
        "module m
struct Quote {{ bid: i64 }}
fn counted(x: i64) -> i64 {{ when valid(x) {{ return 12 // x }} }}
fn above(x: i64, const low: i64) -> i64 {{ when valid(x) {{ return 12 // (x - low) }} }}
fn quoted(x: i64) -> Quote {{ when valid(x) {{ return Quote(bid: x) }} }}
fn check(x: i64) {{ when valid(x) {{ let quotient = 12 // x }} }}
{source}"
    ))
}

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// ERR-7, ERR-8, FN-3: the arguments are taken outside, and the closure wires the part.
#[test]
fn a_capture_has_a_closure_for_its_part() {
    let (text, said) = written(
        "fn caught(x: i64) -> i64 {
    let seen = capture(counted, x)
    return seen.value
}
",
    );
    assert_eq!(said, [""; 0]);
    let caught = "    let seen = {
        let member0 = x;
        wiring.capture_with_restart(const { &::hgl_engine::NodeDesc { name: \"capture\", at: crate::at(8) } }, true, |wiring| {
            let member0 = wiring.outer(member0);
            let result = crate::counted(wiring, member0);
            result
        })
    };
    if wiring.failure().is_some() {
";
    holds(&text, &[caught, "    seen.value\n"]);
}

/// ERR-7, ERR-8.4, EXPR-5: the option, a setting, a call with no result and a struct, whose
/// fields leave the part one by one.
#[test]
fn the_other_parts_of_a_capture() {
    let (text, said) = written(
        "fn once(x: i64, const low: i64) -> i64 {
    let seen = capture{restart: false}(above, x, low)
    return seen.value
}
fn sink(x: i64) -> error {
    let seen = capture(check, x)
    return seen.error
}
fn bid(x: i64) -> i64 {
    let seen = capture(quoted, x)
    return seen.value.bid
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let member2 = false;",
            "let member1: i64 = low;",
            "}, member2, |wiring| {",
            "::hgl_engine::Captured { value: (), error: wiring.capture_sink(",
            "-> Wire<::hgl_engine::CapturedError>",
            "whole.field_or_silent::<i64>(\"bid\", wiring)",
            "seen.value.first.into()",
        ],
    );
}

/// ERR-7, CTRL-7: a branch takes the connections that it reads, and leaves the other.
#[test]
fn a_branch_takes_one_connection_of_a_capture() {
    let (text, said) = written(
        "fn chosen(on: bool, x: i64) -> i64 {
    let seen = capture(counted, x)
    return if on { seen.value } else { x }
}
",
    );
    assert_eq!(said, [""; 0]);
    let taken = "let seen = ::hgl_engine::Captured { value: wiring.outer(seen.value), \
                 error: seen.error };";
    holds(&text, &[taken]);
}

/// ERR-2 to ERR-5, ERR-15, ERR-17.3: in a value function a failure is that of its result,
/// and in a node it is raised at the line that reads the value.
#[test]
fn a_result_is_made_tested_and_raised() {
    let (text, said) = written(
        "const fn checked(x: i64) -> result<i64, error> {
    if x < 0 { return err(error(message: \"low\")) }
    return ok(x)
}
const fn passed(x: i64) -> result<i64, error> {
    let y: i64 = checked(x)
    return ok(y)
}
fn strict(x: i64) -> i64 { when valid(x) { return checked(x) } }
fn whole(x: i64) -> result<i64, error> { when valid(x) { return checked(x) } }
fn said(r: result<i64, error>) -> str {
    when valid(r) {
        if is_err(r) { return r.error.message }
        return \"ok\"
    }
}
fn good(x: i64) -> bool => is_ok(whole(x))
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "::hgl_engine::Outcome::<i64>::Err(::hgl_engine::CapturedError::made(",
            "::hgl_engine::Outcome::<i64>::Ok(",
            "::hgl_engine::Outcome::Err(temp3) => return Ok(::hgl_engine::Outcome::Err(temp3))",
            ".taken(crate::at(15))?",
            ".proved_error()",
            ".message()",
            "out.write(whole.clone().is_ok())",
        ],
    );
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_captures_are_named() {
    let (_, said) = written(
        "fn latest(xs: rolling_window<i64, 2>) -> i64 { when { return len(xs) } }
fn kept(x: i64) -> rolling_window<i64, 2> { when { return x } }
fn same(ref x: i64) -> ref i64 { when { return x } }
fn windowed(xs: rolling_window<i64, 2>) -> i64 {
    let seen = capture(latest, xs)
    return seen.value
}
fn held(x: i64) -> error {
    let seen = capture(kept, x)
    return seen.error
}
fn followed(x: i64) -> error {
    let seen = capture(same, x)
    return seen.error
}
",
    );
    assert_eq!(
        said,
        [
            "9: the `ref` input `x`",
            "11: a `capture` that takes a `rolling_window<i64, 2>`",
            "15: a `capture` of a call that gives a `rolling_window<i64, 2>`",
            "19: a `capture` that gives a connection to a `ref` parameter",
        ]
    );
}
