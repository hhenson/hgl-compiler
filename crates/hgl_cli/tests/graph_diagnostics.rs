//! Check the locations and order of graph diagnostics from `hgl emit`.

mod common;

use common::{argument, hgl, scratch, text, write};

/// TYPE-14: both struct views are refused. MAP-6: an unsupported positional
/// map is reported at the call, before trying to bind its argument pack.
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
    ] {
        let message = messages.next().expect(&errors);
        assert!(
            message.contains(reason) && message.contains(place),
            "{errors}"
        );
    }
    assert!(messages.next().is_none(), "{errors}");
}
