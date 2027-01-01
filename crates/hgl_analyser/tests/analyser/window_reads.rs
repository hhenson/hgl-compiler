//! The analyser against what a window publishes and loses in a cycle:
//! its delta, the value that arrived (TYPE-16, TYPE-11), `delta_value` of
//! any endpoint taking its form from its place (ERR-14), core's
//! `removed_value` (TIME-9, END-9), and what a window's result takes
//! (TIME-7). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{body, locals, module};
use hgl_analyser::hir::{Expr, ExprKind, Node, Stmt, walk_statement_nodes};

/// TYPE-14, TYPE-11, FN-12, GEN-5: a window's omission marker does not
/// change the list of values seen by a lifted operator.
#[test]
fn len_lifts_over_omissible_windows() {
    let checked = module(
        "struct Feed { prices: rolling_window<f64, 3, 2>? }
fn required(prices: rolling_window<f64, 3, 2>) -> i64 => len(prices)
fn optional(prices: rolling_window<f64, 3, 2>?) -> i64 => len(prices)
fn field(feed: Feed) -> i64 => len(feed.prices)
fn ordinary(items: list<f64>) -> i64 => len(items)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// The value of the first `return` among the statements of the function
/// `name`, at any depth of its hooks and branches.
fn returned<'a>(checked: &'a common::Checked, name: &str) -> &'a Expr {
    let mut found = None;
    walk_statement_nodes(&body(checked, name).statements, &mut |node| {
        if let Node::Statement(Stmt::Return {
            value: Some(value), ..
        }) = node
        {
            found = found.or(Some(value));
        }
    });
    found.expect("the function returns a value")
}

/// TYPE-16's table: "`rolling_window<V, Max, Min>`: V: the value that
/// arrived; for a nullable V, `delta<V>`". TYPE-11: "A window's
/// delta (TYPE-16) is the value that arrived in the cycle, and is read
/// before the window is `all_valid` as after". TIME-7: "A result of
/// `rolling_window<V, Max, Min>` takes a V, which arrives, and nothing
/// else": a V widened as an `f64` is, and not a list or another type.
#[test]
fn a_windows_delta_is_the_value_that_arrived() {
    let checked = module(concat!(
        "const fn kinds(a: delta<rolling_window<i64, 3>>, b: delta<rolling_window<f64?, 5s>>) -> i64 {\n",
        "    return 1\n",
        "}\n",
        "fn collect(reading: i64) -> rolling_window<i64, 3> {\n",
        "    when { return reading }\n",
        "}\n",
        "fn relayed(readings: rolling_window<i64, 3>) -> rolling_window<i64, 3> {\n",
        "    inject out\n",
        "    when {\n",
        "        if valid(out) { out = delta_value(readings) }\n",
        "        return delta_value(readings)\n",
        "    }\n",
        "}\n",
        "fn arrived(readings: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    when modified(readings) { return delta_value(readings) }\n",
        "}\n",
        "fn widened(reading: i64) -> rolling_window<f64, 3> {\n",
        "    when { return 1 }\n",
        "}\n",
        // A list, and another type.
        "fn listed(reading: i64) -> rolling_window<i64, 3> {\n",
        "    when { return [reading] }\n",
        "}\n",
        "fn wrong(reading: str) -> rolling_window<i64, 3> {\n",
        "    when { return reading }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:22:19 type/type.mismatch EXPR-5",
            "m.hgl:25:19 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(locals(&checked, "kinds"), ["a: i64", "b: delta<f64?>"]);
    assert_eq!(returned(&checked, "arrived").ty.to_string(), "i64");
}

/// ERR-14: "So does `delta_value` of any endpoint (TIME-9), T being its
/// `delta<T>`: where the place expects `result<delta<T>, error>` it gives
/// `ok` of the delta, or `err` coded `value.unset_read` where the
/// endpoint has no delta in the cycle; elsewhere it gives the delta".
/// Returned, bound and given, of a scalar, a list, a child and a window,
/// it is of the result, the read held as checked (`CheckedDelta`); "for
/// every other endpoint the `result` form is `ok`, so generic code may
/// read the delta of a T it does not know in that form", as core's
/// `record` does.
#[test]
fn delta_value_takes_its_form_from_its_place() {
    let checked = module(concat!(
        "struct Book {\n    prices: rolling_window<i64, 3s, 1s>\n    last: i64\n}\n",
        "const fn code_of(outcome: result<f64, error>) -> str => \"\"\n",
        "fn scalar(price: f64) -> result<f64, error> {\n",
        "    when { return delta_value(price) }\n",
        "}\n",
        "fn listed(rows: list<i64>) -> result<delta<list<i64>>, error> {\n",
        "    when {\n",
        "        let change: result<delta<list<i64>>, error> = delta_value(rows)\n",
        "        return change\n",
        "    }\n",
        "}\n",
        "fn given(price: f64) -> str {\n",
        "    when { return code_of(delta_value(price)) }\n",
        "}\n",
        "fn timed(readings: rolling_window<i64, 3s, 1s>) -> result<i64, error> {\n",
        "    when modified(readings) { return delta_value(readings) }\n",
        "}\n",
        "fn child(book: Book) -> result<i64, error> {\n",
        "    when valid(book.prices) { return delta_value(book.prices) }\n",
        "}\n",
        "fn recorded<T>(input: T) -> list<delta<T>> {\n",
        "    cache entries: list<delta<T>> = []\n",
        "    when valid(input) && modified(input) {\n",
        "        let change: result<delta<T>, error> = delta_value(input)\n",
        "        if is_ok(change) { append(entries, change.value) }\n",
        "        return entries\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), Vec::<String>::new());
    for name in ["scalar", "timed", "child"] {
        let value = returned(&checked, name);
        assert!(
            matches!(value.kind, ExprKind::CheckedDelta(_)),
            "{name}: {:?}",
            value.kind
        );
    }
    assert_eq!(
        returned(&checked, "timed").ty.to_string(),
        "result<i64, error>"
    );
    assert_eq!(
        locals(&checked, "listed")[1],
        "change: result<delta<list<i64>>, error>"
    );
}

/// TYPE-11: A duration window's delta takes a result or nullable place.
/// A plain place rejects because an arrival may be missing at its tick.
/// A tick-count window ticks only at an arrival. Of an input, of a child and of `out`,
/// returned and bound; a window that may be left out is the window
/// under its `?` (TYPE-14). A window's VALUE read is a checked read,
/// where a `result` is taken, as before (`CheckedWindow`).
#[test]
fn a_plain_read_of_the_delta_of_a_window_of_a_duration_rejects() {
    let checked = module(concat!(
        "struct Book {\n    prices: rolling_window<i64, 3s, 1s>\n    last: i64\n}\n",
        "fn ticks(readings: rolling_window<i64, 3>) -> i64 {\n",
        "    when modified(readings) { return delta_value(readings) }\n",
        "}\n",
        "fn timed(readings: rolling_window<i64, 3s, 1s>) -> i64 {\n",
        "    when modified(readings) { return delta_value(readings) }\n",
        "}\n",
        "fn bound(readings: rolling_window<i64, 3s, 1s>? = null) -> i64 {\n",
        "    when modified(readings) {\n",
        "        let plain = delta_value(readings)\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn child(book: Book) -> i64 {\n",
        "    when valid(book.prices) { return delta_value(book.prices) }\n",
        "}\n",
        "fn values(readings: rolling_window<i64, 3s, 1s>) -> result<list<i64>, error> {\n",
        "    when { return readings }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:38 phase/payload.unguarded TYPE-11",
            "m.hgl:14:21 phase/payload.unguarded TYPE-11",
            "m.hgl:19:38 phase/payload.unguarded TYPE-11",
        ]
    );
    assert!(matches!(
        returned(&checked, "values").kind,
        ExprKind::CheckedWindow(_)
    ));
}

/// GEN-7, TIME-1 and TYPE-11: a generic hook applies the whole-read and
/// duration-delta admission checks for the endpoint type supplied.
#[test]
fn a_generic_hook_checks_admission_of_its_concrete_endpoint_reads() {
    let checked = module(
        "fn duration_window(reading: i64) -> rolling_window<i64, 3us, 1us> {
    when { return reading }
}
fn tick_window(reading: i64) -> rolling_window<i64, 3, 1> {
    when { return reading }
}
fn plain_delta<T>(value: T) -> delta<T> {
    when modified(value) {
        let plain: delta<T> = delta_value(value)
        return plain
    }
}
fn bad_delta(reading: i64) -> i64 => plain_delta(duration_window(reading))
fn good_delta(reading: i64) -> i64 => plain_delta(tick_window(reading))
fn nullable_whole<T>(probe: i64, value: T) -> bool {
    when modified(probe) && valid(value) {
        let observed: T? = value
        return observed == null
    }
}
fn bad_whole(probe: i64, pair: tuple<i64, i64>) -> bool => nullable_whole(probe, pair)
",
    );
    let summary = checked.summary();
    assert_eq!(summary.len(), 2, "{}", checked.report);
    for rule in ["TIME-1", "TYPE-11"] {
        assert!(
            summary
                .iter()
                .any(|row| row.ends_with(&format!("phase/payload.unguarded {rule}"))),
            "{}",
            checked.report
        );
    }
}

/// GEN-7q, TYPE-11, ERR-14: a dictionary child's type or window size
/// can settle only at the call. A departure alone supplies no plain delta.
#[test]
fn a_generic_child_delta_is_checked_for_the_concrete_window() {
    for (parameter, child, delta, size, call) in [
        ("T", "T", "delta<T>", "3s, 1s", "change(d)"),
        ("T", "T", "delta<T>", "3, 1", "change(d)"),
        (
            "const W: duration",
            "rolling_window<f64, W>",
            "f64",
            "3s",
            "change<3s>(d)",
        ),
        (
            "const W: i64",
            "rolling_window<f64, W>",
            "f64",
            "3",
            "change<3>(d)",
        ),
    ] {
        for place in ["V", "V?", "result<V, error>"] {
            let expected = place.replace('V', delta);
            let result = place.replace('V', "f64");
            let source = format!(
                r#"fn change<{parameter}>(d: dict<str, {child}>) -> {expected} {{
    when modified(d["a"]) {{ return delta_value(d["a"]) }}
}}
fn used(d: dict<str, rolling_window<f64, {size}>>) -> {result} => {call}
"#
            );
            let checked = module(&source);
            let summary = checked.summary();
            if size.contains('s') && place == "V" {
                assert_eq!(summary.len(), 1, "{source}{}", checked.report);
                assert!(
                    summary[0].ends_with("phase/payload.unguarded TYPE-11"),
                    "{source}{}",
                    checked.report
                );
            } else {
                assert!(summary.is_empty(), "{source}{}", checked.report);
            }
        }
    }
}

/// TYPE-11 and ERR-14: a duration window's delta in a nullable place
/// gives null where the window ticks with no arrival.
#[test]
fn a_duration_window_delta_has_a_nullable_form() {
    let checked = module(
        "struct Book { prices: rolling_window<i64, 3s, 1s> }
fn timed(readings: rolling_window<i64, 3s, 1s>) -> i64? {
    when modified(readings) { return delta_value(readings) }
}
fn child(book: Book) -> i64? {
    when {
        let prices = book.prices
        if !valid(prices) { return null }
        return delta_value(prices)
    }
}",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert!(matches!(
        &returned(&checked, "timed").kind,
        ExprKind::OrNull { result, .. } if matches!(result.kind, ExprKind::CheckedDelta(_))
    ));
    let mut nullable_child = false;
    walk_statement_nodes(&body(&checked, "child").statements, &mut |node| {
        if let Node::Expression(value) = node
            && let ExprKind::OrNull { result, .. } = &value.kind
        {
            nullable_child |= matches!(result.kind, ExprKind::CheckedDelta(_));
        }
    });
    assert!(nullable_child);
}

/// TIME-9: "The operations on an endpoint are core's native value
/// functions with such a parameter: ... `removed_value` ...
/// `removed_value` takes a window (TYPE-11), and nothing else." TYPE-11:
/// "It takes its form from its place as `delta_value` does, and gives an
/// `err` where no value left (ERR-14). A read of it whose place is not a
/// `result` rejects for every window (`payload.unguarded`)". Where the
/// place takes `result<V, error>` the place says what V is, as for any
/// call (GEN-2), and the read is of the result. Given no window, core's
/// declaration, `endpoint<rolling_window<V, Max, Min>>`, binds nothing of
/// the window's sizes (`generic.unresolved`, GEN-8).
#[test]
fn removed_value_is_read_where_a_result_is_taken() {
    let checked = module(concat!(
        "fn departure(readings: rolling_window<i64, 3s, 1s>) -> result<i64, error> {\n",
        "    when modified(readings) { return removed_value(readings) }\n",
        "}\n",
        "fn pushed_out(readings: rolling_window<f64, 2>) -> result<f64, error> {\n",
        "    when modified(readings) {\n",
        "        let left: result<f64, error> = removed_value(readings)\n",
        "        return left\n",
        "    }\n",
        "}\n",
        // A plain read, of ticks and of a duration.
        "fn ticks(readings: rolling_window<i64, 2>) -> i64 {\n",
        "    when modified(readings) { return removed_value(readings) }\n",
        "}\n",
        "fn timed(readings: rolling_window<i64, 3s>) -> i64 {\n",
        "    when modified(readings) {\n",
        "        let left = removed_value(readings)\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn scalar(price: i64) -> result<i64, error> {\n",
        "    when { return removed_value(price) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:38 phase/payload.unguarded TYPE-11",
            "m.hgl:16:20 phase/payload.unguarded TYPE-11",
            "m.hgl:21:19 type/generic.unresolved GEN-8",
        ]
    );
    let value = returned(&checked, "departure");
    assert!(
        matches!(value.kind, ExprKind::CheckedDelta(_)),
        "{:?}",
        value.kind
    );
    assert_eq!(value.ty.to_string(), "result<i64, error>");
    assert_eq!(
        locals(&checked, "pushed_out")[1],
        "left: result<f64, error>"
    );

    // ERR-14, ERR-15 (#2294): a nullable result still takes the whole read.
    let nullable = module(concat!(
        "fn departure(readings: rolling_window<i64, 3>) -> result<i64, error>? {\n",
        "    when { return removed_value(readings) }\n",
        "}\n",
    ));
    assert!(nullable.summary().is_empty(), "{}", nullable.report);
    let nullable_value = returned(&nullable, "departure");
    assert!(matches!(nullable_value.kind, ExprKind::CheckedDelta(_)));
    assert_eq!(nullable_value.ty.to_string(), "result<i64, error>");
}

/// TST-5: "Each cell is one cycle's publication": of a window, the `V`
/// that arrived, its delta (TYPE-16). TST-16: a trace given to a `const
/// fn` is "a `list<tuple<datetime, delta<T>>>`", for a window one of V. A
/// generic target's window has cells of V once its arguments are known.
#[test]
fn a_windows_cell_in_a_trace_is_a_v() {
    let checked = module(concat!(
        "fn collect(reading: i64) -> rolling_window<i64, 3> {\n",
        "    when { return reading }\n",
        "}\n",
        "fn arrived(readings: rolling_window<i64, 3>) -> i64 {\n",
        "    when modified(readings) { return delta_value(readings) }\n",
        "}\n",
        "fn counted<T, const N: i64>(values: rolling_window<T, N>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "const fn first(trace: list<tuple<datetime, i64>>) -> i64 => trace[0][1]\n",
        "test traces {\n",
        "    assert eval collect(reading: [1, 2]) == [1, 2]\n",
        "    assert eval arrived(readings: [1, _, 3]) == [1, _, 3]\n",
        "    assert eval counted<i64, 4>(values: [1, 2]) == [1, 1]\n",
        "    assert first(eval collect(reading: [1])) == 1\n",
        "    assert eval arrived(readings: [\"x\"]) == []\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:17:36 type/type.mismatch EXPR-5"]);
}

/// FN-16: "Nor does `ref` stand on a window: a `ref` parameter or a
/// `ref` result whose type is a `rolling_window` rejects ... A mark on a
/// window rejects with `ref.position` too", one that may be left out
/// among them. "`removed_value` (TYPE-11) of a window
/// that is a child of a `ref` parameter or of `out` of a `ref` result, a
/// field of a struct given by `ref`, is set aside as `delta_value` is: a
/// read of it there rejects with `ref.read`", where a `result` is taken
/// as elsewhere.
#[test]
fn a_window_is_not_marked_ref() {
    let checked = module(concat!(
        "struct Book {\n    prices: rolling_window<i64, 3>\n    last: i64\n}\n",
        "fn child(ref book: Book) -> result<i64, error> {\n",
        "    when modified(book) { return removed_value(book.prices) }\n",
        "}\n",
        "fn held(ref readings: rolling_window<i64, 3>) -> result<i64, error> {\n",
        "    when modified(readings) { return removed_value(readings) }\n",
        "}\n",
        "fn maybe(ref readings: rolling_window<i64, 3s>? = null) -> bool {\n",
        "    when { return valid(readings) }\n",
        "}\n",
        "fn chosen(readings: rolling_window<i64, 3>) -> ref rolling_window<i64, 3> {\n",
        "    when { return readings }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:48 phase/ref.read FN-16",
            "m.hgl:9:9 function-kind/ref.position FN-16",
            "m.hgl:12:10 function-kind/ref.position FN-16",
            "m.hgl:15:48 function-kind/ref.position FN-16",
        ]
    );
}

/// TYPE-11: "That of a window of a nullable V, `rolling_window<f64?,
/// 3>`, is the nullable's own delta, `delta<f64?>`, which holds what
/// arrived, a null among them ... `removed_value` of it gives the V
/// itself, null included". TIME-7: "One of a nullable V
/// takes its delta as well, `delta<f64?>(value: 1.0)` or `delta<f64?>()`,
/// as the arrival it holds". TST-5: its trace's cells are that delta, a
/// cell written `null` a published null.
#[test]
fn a_window_of_a_nullable_has_the_nullables_delta() {
    let checked = module(concat!(
        "fn collect(reading: f64?) -> rolling_window<f64?, 3> {\n",
        "    when {\n",
        "        if reading == null { return delta<f64?>() }\n",
        "        return reading\n",
        "    }\n",
        "}\n",
        "fn arrived(readings: rolling_window<f64?, 3>) -> delta<f64?> {\n",
        "    when modified(readings) { return delta_value(readings) }\n",
        "}\n",
        "fn left(readings: rolling_window<f64?, 3>) -> result<f64?, error> {\n",
        "    when modified(readings) { return removed_value(readings) }\n",
        "}\n",
        "fn plain(readings: rolling_window<f64, 3>) -> rolling_window<f64, 3> {\n",
        "    when { return delta<f64?>() }\n",
        "}\n",
        "test traces {\n",
        "    assert eval arrived(readings: [1.0, null, _]) == [1.0, null]\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:15:19 type/type.mismatch EXPR-5"]);
    assert_eq!(returned(&checked, "arrived").ty.to_string(), "delta<f64?>");
    assert_eq!(
        returned(&checked, "left").ty.to_string(),
        "result<f64?, error>"
    );
}

/// GEN-7 I9 and TYPE-16a: the instance's input decides whether the
/// delta has an optional layout and what its selected field holds.
#[test]
fn generic_nullable_delta_members_are_checked_in_the_instance() {
    let declaration = "struct Quote { bid: i64
    ask: i64 }
struct Reading { value: i64 }
fn changed<T>(value: T?) -> bool {
    when {
        let change = delta_value(value)
        let update: delta<T> = change.value
        return true
    }
}
";
    for (input, code) in [
        ("atomic<Quote>", Some("name/member.unknown")),
        ("atomic<list<i64>>", Some("name/member.unknown")),
        ("rolling_window<i64, 2>", Some("name/member.unknown")),
        ("atomic<Reading>", Some("type/type.mismatch")),
        ("Quote", None),
        ("i64", None),
    ] {
        let checked = module(&format!(
            "{declaration}fn observe(input: {input}) -> bool => changed(input)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            usize::from(code.is_some()),
            "{}",
            checked.report
        );
        if let Some(code) = code {
            let finding = &checked.findings[0];
            assert_eq!(finding.code, code, "{}", checked.report);
            assert!(finding.at.starts_with("m.hgl:12:"), "{}", checked.report);
        }
    }
    let declaration = declaration.replace("let update: delta<T>", "let update");
    let checked = module(&format!(
        "{declaration}fn observe(input: atomic<Reading>) -> bool => changed(input)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-7p, TYPE-11: each outside call receives one report with its
/// instance path and the original unguarded delta read.
#[test]
fn a_generic_endpoint_report_names_the_calls_that_make_it() {
    let checked = module(
        "fn watch<T>(x: T) -> bool {
    when modified(x) {
        let d: delta<T> = delta_value(x)
        return true
    }
}
fn relay<T>(x: T) -> bool => watch(x)
fn counted(count: i64) -> bool => relay(count)
fn observed(prices: rolling_window<f64, 3s, 2s>) -> bool => relay(prices)
fn second(prices: rolling_window<f64, 3s, 2s>) -> bool => relay(prices)
fn direct(prices: rolling_window<f64, 3s, 2s>) -> bool => watch(prices)
",
    );
    assert_eq!(checked.findings.len(), 3, "{}", checked.report);
    for (line, finding) in (10..=12).zip(&checked.findings) {
        assert_eq!(finding.code, "phase/payload.unguarded");
        assert!(finding.at.starts_with(&format!("m.hgl:{line}:")));
    }
    for (label, count) in [
        ("instance `relay<rolling_window", 2),
        ("instance `watch<rolling_window", 3),
        (
            "this endpoint read in the generic hook is checked for this instance",
            3,
        ),
    ] {
        assert_eq!(
            checked.report.matches(label).count(),
            count,
            "{}",
            checked.report
        );
    }
}
