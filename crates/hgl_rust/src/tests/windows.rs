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

/// TYPE-11, TIME-7, FN-11, FN-12, END-3, TST-16. Only the unsupported
/// comparison enum is refused among these windows.
#[test]
fn windows_are_written_except_for_unsupported_elements() {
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
            "16: the type `rolling_window<CmpResult, 2>` of the result",
            "17: the type `rolling_window<CmpResult, 2s, 0s>` of the result",
            "18: the type `rolling_window<CmpResult, 2>` of the input `w`",
        ]
    );
}

/// END-3, END-9, ERR-3, ERR-14, MAP-2. A member can sample the outer window.
/// The absent change stays a result across a call.
#[test]
fn checked_changes_reach_the_value_function() {
    let source = include_str!("../../../../runtime/rust/tests/baseline/windows.hgl");
    let (text, said) = module(source);
    assert!(said.is_empty(), "{said:?}");
    for part in [
        "w.delta_value(",
        "w.removed_value(",
        ".is_ok()",
        "wiring.outer(",
        "::hgl_engine::Outcome<i64>",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// FN-12. A fixed list inside a tuple uses a row in the window and a
/// vector in ordinary code. Counting in place needs no conversion.
#[test]
fn a_lifted_list_needs_compatible_elements() {
    let (_, said) = module(
        "module m
const fn count_rows(xs: list<tuple<i64, list<i64, 2>>>) -> i64 => len(xs)
fn direct(w: rolling_window<tuple<i64, list<i64, 2>>, 2>) -> i64 => len(w)
fn lifted(w: rolling_window<tuple<i64, list<i64, 2>>, 2>) -> i64 => count_rows(w)
",
    );
    assert_eq!(said, ["4: the window element of `count_rows`"]);
}

/// TYPE-11. Each arrival is one whole snapshot, including a null.
#[test]
fn ordinary_arrivals() {
    let (text, said) = module(
        "module m
struct Quote { price: i64 }
fn maybe(x: i64) -> rolling_window<i64?, 2> { when { return if x > 0 { x } else { null } } }
fn sets(x: i64) -> rolling_window<set<i64>, 2> { when { return {x, x} } }
fn lists(x: i64) -> rolling_window<list<i64>, 2> { when { return [x] } }
fn dicts(x: i64) -> rolling_window<dict<i64, i64>, 2> { when { return {x: x} } }
fn pairs(x: i64) -> rolling_window<tuple<i64, i64>, 2> { when { return (x, x) } }
fn quotes(x: i64) -> rolling_window<Quote, 2us, 0us> { when { return Quote(price: x) } }
",
    );
    assert!(said.is_empty(), "{said:?}");
    for part in [
        "Option<i64>",
        "Vec<i64>",
        "Entries<i64, i64>",
        "Members<i64>",
        "Both<i64,",
        "update_window(Some(temp2)",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// TST-16, TYPE-14. An eval of a window of a nullable records each arrival, and a null is
/// one.
#[test]
fn an_eval_records_a_null_that_arrived() {
    for window in [
        "rolling_window<i64?, 3, 1>",
        "rolling_window<i64?, 2us, 0us>",
    ] {
        let (text, said) = module(&format!(
            "module m
fn maybe(x: i64?) -> {window} {{ when {{ return x }} }}
test arrivals {{ assert eval maybe([4, null, _, 5]) == [4, null, _, 5] }}
"
        ));
        assert_eq!(said, [""; 0], "{window}");
        // The input and the expectation have the same cells.
        let cells = "(0, Some(4)), (1, None), (3, Some(5))";
        assert_eq!(text.matches(cells).count(), 2, "{text}");
    }
}

/// TIME-7, TYPE-11. A window passed on gives its arrival, and no list is read. The
/// result of a duration without `out` is the scalar node beside the engine's own.
#[test]
fn a_window_passes_on_what_arrived() {
    for (window, publish) in [
        ("rolling_window<i64, 3, 1>", "arrive(temp2)"),
        ("rolling_window<i64?, 3, 1>", "arrive(temp2)"),
        ("rolling_window<i64, 2us, 0us>", "write(temp2)"),
        (
            "rolling_window<i64?, 2us, 0us>",
            "update_window(Some(temp2), &mut self.temp6)",
        ),
    ] {
        let source = format!(
            "module m
fn named(poke: i64, w: {window}) -> {window} {{
    when {{
        let same = w
        return same
    }}
}}
"
        );
        let (text, said) = module(&source);
        assert_eq!(said, [""; 0], "{window}");
        let part = format!("if let Some(temp2) = w.arrival().cloned() {{ temp0.{publish}; }}");
        assert!(text.contains(&part), "{part}\n{text}");
        assert!(!text.contains("w.read("), "{text}");
    }
    let (text, said) = module(
        "module m
fn assigned(w: rolling_window<i64, 2us, 0us>) -> rolling_window<i64, 2us, 0us> {
    inject out
    when { out = w }
}
",
    );
    assert_eq!(said, [""; 0]);
    let part = "w.arrival().cloned() { temp0.update_window(Some(temp2), &mut self.temp6); }";
    assert!(text.contains(part), "{text}");
}
