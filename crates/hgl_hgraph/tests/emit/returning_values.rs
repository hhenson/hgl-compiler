//! A block or an `if` that returns, read as a value (CTRL-10, #1585).

use super::emit;

/// EXPR-2, ERR-5, ERR-12: what may fail before an arm that returns fails
/// first. The arm's statements stand before the whole statement, so a read
/// that may fail ahead of it leaves the function unwritten.
#[test]
fn an_arm_that_returns_is_not_evaluated_before_a_read_that_may_fail() {
    let declined = "does not write a block or an `if` that returns, as a value yet";
    for (name, function) in [
        (
            "a null read",
            "const fn f(flag: bool, x: i64?) -> i64 => x + (if flag { return 10 } else { 1 })",
        ),
        (
            "a result that is passed on",
            "const fn f(r: result<i64, error>, flag: bool) -> result<i64, error> =>
    ok(r + (if flag { return ok(10) } else { 1 }))",
        ),
        (
            "a result that must hold",
            "const fn f(r: result<i64, error>, flag: bool) -> i64 =>
    r + (if flag { return 10 } else { 1 })",
        ),
        (
            "a call",
            "const fn g(x: i64) -> i64 => [1, 2][x]
const fn f(x: i64, flag: bool) -> i64 => g(x) + (if flag { return 10 } else { 1 })",
        ),
    ] {
        let emitted = emit(&[("m.hgl", &format!("module m\n{function}\n"))]);
        let reported = &emitted.reported;
        assert!(
            reported.iter().any(|report| report.contains(declined)),
            "{name}: {reported:?}"
        );
    }
    let written = "module m
const fn f(flag: bool, x: i64?) -> i64 {
    if x == null { return 0 }
    return x + (if flag { return 10 } else { 1 })
}
";
    assert_eq!(emit(&[("m.hgl", written)]).reported, [""; 0]);
}
