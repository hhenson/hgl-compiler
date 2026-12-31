//! Rolling windows as text (`windows`, `nodes::lists`). The driver's
//! `generated::windows` compiles and runs programs of them.

use crate::tests::{module, written};

/// TYPE-11, END-9: the type of a connection has both bounds, a duration's in
/// microseconds. A value arrives in a window by count. A node beside the
/// written one holds a window by duration.
#[test]
fn a_node_gives_a_window() {
    let (text, said) = module(
        "module m
fn pair(x: i64) -> rolling_window<i64, 2> { when { return x } }
fn recent(x: f64) -> rolling_window<f64, 2s, 0s> { when { return x } }
",
    );
    assert_eq!(said, [""; 0]);
    let (pair, recent) = text.split_once("\nfn recent(").unwrap();
    for part in [
        "x: Wire<i64>) -> Wire<::hgl_engine::window::CountWindow<i64, 2, 2>> {",
        "type Out = ::hgl_engine::window::CountWindow<i64, 2, 2>;",
        "temp0.arrive(temp2);",
    ] {
        assert!(pair.contains(part), "{part}\n{text}");
    }
    for part in [
        "x: Wire<f64>) -> Wire<::hgl_engine::window::TimeWindow<f64, 2000000, 0>> {",
        "type Out = f64;",
        "temp0.write(temp2);",
        "wiring.time_window::<_, 2000000, 0>(temp0)",
    ] {
        assert!(recent.contains(part), "{part}\n{text}");
    }
}

/// TIME-9, EXPR-7, COLL-1, ERR-14: the engine's view of the input answers, and
/// each read that can fail has the line it is written on.
#[test]
fn a_node_reads_a_window() {
    let (text, said) = module(
        "module m
fn newest(w: rolling_window<i64, 2>) -> i64 {
    when all_valid(w) { return w[-1] }
}
fn size(w: rolling_window<i64, 2>) -> i64 { when { return len(w) } }
",
    );
    assert_eq!(said, [""; 0]);
    for part in [
        "if (w.all_valid()) {",
        "let temp3 = w.checked_window(crate::at(3))?; ",
        "temp3.get(temp5)",
        "::hgl_engine::Fault::new(\"value.index_out_of_range\", crate::at(3))",
        "i64::try_from(w.checked_window(crate::at(5))?.len())",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// What is not written of a window is named where it stands.
#[test]
fn every_other_form_of_a_window_is_named() {
    let (_, said) = written(&[(
        "m.hgl",
        "module m
fn lists(x: i64) -> rolling_window<list<i64>, 2> { when { return [x] } }
fn pair(x: i64) -> rolling_window<i64, 2> { when { return x } }
fn size(x: i64) -> i64 => len(pair(x))
const fn total(xs: list<i64>) -> i64 => len(xs)
fn sums(x: i64) -> i64 => total(pair(x))
fn latest(w: rolling_window<i64, 2>) -> i64 { when modified(w) { return delta_value(w) } }
fn own(x: i64) -> rolling_window<i64, 2, 1> {
    inject out
    when {
        out = x
        let held: list<i64> = out
        return held[0]
    }
}
fn counted(x: i64) -> rolling_window<CmpResult, 2> { when { return CmpResult.less } }
fn timed(x: i64) -> rolling_window<CmpResult, 2s, 0s> { when { return CmpResult.less } }
fn read(w: rolling_window<CmpResult, 2>) -> bool { when { return all_valid(w) } }
test given { eval latest([1]) }
test gives { eval pair([1]) }
",
    )]);
    assert_eq!(
        said,
        [
            "2: the type `rolling_window<list<i64>, 2>` of the result",
            "4: the lifted call of `len`",
            "6: the type `list<i64>`",
            "7: a `Typed` expression",
            "12: a read of the node's own window",
            "16: the type `rolling_window<CmpResult, 2>` of the result",
            "17: the type `rolling_window<CmpResult, 2s, 0s>` of the result",
            "18: the type `rolling_window<CmpResult, 2>` of the input `w`",
            "19: the type `rolling_window<i64, 2>`",
            "20: the record of a result of type `rolling_window<i64, 2>`",
        ]
    );
}
