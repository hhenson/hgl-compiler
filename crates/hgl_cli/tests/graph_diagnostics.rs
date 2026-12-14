//! Check graph argument order in the code and diagnostics from `hgl emit`.

mod common;

use common::{argument, hgl, scratch, text, write};

/// EXPR-2, CTRL-7, CTRL-14: the second written argument can capture the
/// first one's binding even when their parameter order is reversed.
#[test]
fn a_later_argument_captures_a_connection_bound_by_both_arms() {
    let directory = scratch("bindings");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn pair(a: i64, b: i64) -> i64 => a + b
fn choose(flag: bool, n: i64, k: i64) -> i64 {
    var x: i64
    return pair(b: if flag { x = n
        n } else { x = k
        k }, a: if flag { x } else { k })
}
",
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-m.cpp")).unwrap();
    assert!(code.contains("::wire_(wiring_, flag_hgl, k_hgl, x_hgl)"));
    assert!(code.contains("inputs_{k_hgl.erased(), x_hgl.erased()}"));
    assert_eq!(
        code.lines()
            .filter(|line| line.contains(" compose(") && line.contains(" x_hgl)"))
            .count(),
        2
    );
}

/// TYPE-14: both struct views are refused. MAP-6: an unsupported positional
/// map is reported at the call, before trying to bind its argument pack.
/// CTRL-5: a refused selection keeps its place between sibling views.
/// NATIVE-7: an unavailable candidate is diagnosed before its arguments.
#[test]
fn graph_calls_report_each_refused_view_and_the_unwired_native() {
    let directory = scratch("calls");
    let source = write(
        &directory,
        "m.hgl",
        "module m
struct Quote { amount: i64 }
fn take(p: Quote?, q: Quote?) -> Quote? => p
fn widen(p: Quote, q: Quote) -> Quote? => take(p, q)
const fn add(a: i64, b: i64) -> i64 => a + b
fn both(xs: list<i64>, ys: list<i64>) -> list<i64> => map(add, xs, ys)
fn middle(p: Quote?, n: i64 = 0, q: Quote?) -> i64 => n
fn mixed(p: Quote, flag: bool, n: i64, q: Quote) -> i64 {
    return middle(p, if flag { return n } else { n }, q)
}
operator tripled<T>(value: T) -> T
native impl fn tripled(value: i64) -> i64
fn chosen(flag: bool, n: i64) -> i64 {
    return tripled(if flag { return n } else { n })
}
",
    );
    let output = hgl(&["emit", &source, "--out", &argument(&directory.join("out"))]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let view = "a connection of `Quote` where `Quote?` is expected";
    let mut messages = errors.split("error[build/target.unsupported]").skip(1);
    for (reason, place) in [
        (view, "m.hgl:4:48"),
        (view, "m.hgl:4:51"),
        ("this call of connections", "m.hgl:6:55"),
        (view, "m.hgl:9:19"),
        ("a `return` in an `if` over a connection", "m.hgl:9:22"),
        (view, "m.hgl:9:55"),
        ("this call of connections", "m.hgl:14:12"),
    ] {
        let message = messages.next().expect(&errors);
        assert!(
            message.contains(reason) && message.contains(place),
            "{errors}"
        );
    }
    assert!(messages.next().is_none(), "{errors}");
}

/// ERR-7, ERR-12: a graph reads the first nullable port inside the
/// boundary. Its reader is named before the next child input (#1656).
#[test]
fn a_captured_reader_precedes_the_next_input() {
    let directory = scratch("capture_read");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn twice(n: i64, k: i64) -> i64 => n + k
fn bounded(k: i64, n: i64?) -> i64 => capture(twice, n, k).value
",
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-m.cpp")).unwrap();
    assert!(
        code.contains(
            "twice_hgl(wiring_, ::hgraph::wire<read_01_>(wiring_, input_00_), input_02_)"
        )
    );
}
