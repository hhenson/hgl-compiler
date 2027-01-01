//! The analyser against wake durations, admission guards, `ref` results
//! and window reads (TIME-4, TIME-5, TIME-8, FN-16, TYPE-11, TYPE-12,
//! ERR-14). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, module};
use hgl_analyser::hir::{Expr, ExprKind, Stmt};

/// The value the first `return` with a value of the hook of `name`
/// gives.
fn returned<'a>(checked: &'a Checked, name: &str) -> &'a Expr {
    let Some(Stmt::Hook { body, .. }) = body(checked, name)
        .statements
        .iter()
        .find(|statement| matches!(statement, Stmt::Hook { .. }))
    else {
        panic!("`{name}` has a hook");
    };
    body.iter()
        .find_map(|statement| match statement {
            Stmt::Return {
                value: Some(value), ..
            } => Some(value),
            _ => None,
        })
        .expect("the hook returns a value")
}

/// TIME-3 selects every temporal input for `valid()` and `modified()`.
/// TIME-5 forbids giving a temporal input to an endpoint operation in
/// `start`, including inside an anonymous function written there.
#[test]
fn start_rejects_implicit_temporal_inputs() {
    let checked = module(concat!(
        "fn direct(const seed: bool, a: i64, b: i64) -> bool {\n",
        "    state seen: bool = seed\n",
        "    start {\n",
        "        seen = valid()\n",
        "        seen = modified()\n",
        "    }\n",
        "    when { return seen }\n",
        "}\n",
        "fn anonymous(a: i64) -> bool {\n",
        "    state seen: bool = false\n",
        "    start { seen = (fn() => valid())() }\n",
        "    when { return seen }\n",
        "}\n",
        "fn empty_selection(a: i64) -> bool {\n",
        "    state seen: bool = false\n",
        "    start { seen = valid([]) && modified([]) }\n",
        "    when modified() && valid() { return seen && valid() && modified() }\n",
        "    stop { seen = valid() || modified() }\n",
        "}\n",
        "fn no_inputs(const seed: bool) -> bool {\n",
        "    state seen: bool = false\n",
        "    inject scheduler\n",
        "    start {\n",
        "        seen = seed && valid() && !modified()\n",
        "        schedule(scheduler, 0s)\n",
        "    }\n",
        "    when scheduled() { return seen }\n",
        "}\n",
        // GEN-10c: a pack that admits no entry gives the node no input.
        "fn zero_pack(items: ...i64{0}) -> bool {\n",
        "    state seen: bool = false\n",
        "    inject scheduler\n",
        "    start {\n",
        "        seen = valid() && !modified()\n",
        "        schedule(scheduler, 0s)\n",
        "    }\n",
        "    when scheduled() { return seen }\n",
        "}\n",
        "fn zero_type_pack<...Ts{0}>(items: ...Ts) -> bool {\n",
        "    state seen: bool = false\n",
        "    inject scheduler\n",
        "    start {\n",
        "        seen = valid() && !modified()\n",
        "        schedule(scheduler, 0s)\n",
        "    }\n",
        "    when scheduled() { return seen }\n",
        "}\n",
        "fn two_pack(items: ...i64{2}) -> bool {\n",
        "    state seen: bool = false\n",
        "    start {\n",
        "        seen = valid()\n",
        "        seen = modified()\n",
        "    }\n",
        "    when { return seen }\n",
        "}\n",
        "fn zero_pack_then_input<...Ts>(items: ...i64{0}, later: ...{Ts}{2}) -> bool {\n",
        "    state seen: bool = false\n",
        "    start {\n",
        "        seen = valid()\n",
        "        seen = modified()\n",
        "    }\n",
        "    when { return seen }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:16 phase/input.lifecycle TIME-5",
            "m.hgl:6:16 phase/input.lifecycle TIME-5",
            "m.hgl:12:29 phase/input.lifecycle TIME-5",
            "m.hgl:51:16 phase/input.lifecycle TIME-5",
            "m.hgl:52:16 phase/input.lifecycle TIME-5",
            "m.hgl:59:16 phase/input.lifecycle TIME-5",
            "m.hgl:60:16 phase/input.lifecycle TIME-5",
        ]
    );
}

/// TIME-8: "A duration that is not admitted, a negative one in `start`
/// included, rejects where the compiler sees its value, a literal or a
/// constant (UNIT-13), with `schedule.duration_bounds`, and elsewhere
/// fails the call as the program runs, with
/// `schedule.non_positive_duration`." The catalogue's row: "A wake asked
/// for with a `duration` that is not more than zero, other than a zero in
/// `start`, whose value the compiler sees (TIME-8)". A literal and a
/// constant, of the scheduler and of the alarm, in a `when`, in `start`
/// and in `stop`, and a negative one in a value function given the
/// scheduler; a duration the compiler does not see is accepted.
#[test]
fn a_duration_the_compiler_sees_rejects_with_duration_bounds() {
    let checked = module(concat!(
        "const ZERO: duration = 0s\n",
        "fn in_when(value: i64, delay: duration) -> i64 {\n",
        "    inject scheduler\n",
        "    when modified(value) {\n",
        "        schedule(scheduler, 0s)\n",
        "        schedule(scheduler, ZERO)\n",
        "        schedule(scheduler, delay)\n",
        "        return value\n",
        "    }\n",
        "}\n",
        "fn in_start(value: i64) -> i64 {\n",
        "    inject alarm\n",
        "    start {\n",
        "        schedule(alarm, 0s)\n",
        "        schedule(alarm, -1s)\n",
        "    }\n",
        "    when { return value }\n",
        "    stop { schedule(alarm, ZERO) }\n",
        "}\n",
        "const fn helper(scheduler: Scheduler) {\n",
        "    schedule(scheduler, -1us)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:29 type/schedule.duration_bounds TIME-8",
            "m.hgl:7:29 type/schedule.duration_bounds TIME-8",
            "m.hgl:16:25 type/schedule.duration_bounds TIME-8",
            "m.hgl:19:28 type/schedule.duration_bounds TIME-8",
            "m.hgl:22:25 type/schedule.duration_bounds TIME-8",
        ]
    );
}

/// TIME-4: "A guard is a test of `valid(input)` or of `modified(input)`,
/// on the input by its name, that holds where the read stands: in the
/// branch it holds for, in the right operand of the `&&` it guards, and
/// after a branch that returns ... An input is not modified without
/// being valid, so `modified` of it guards what `valid` of it does;
/// `modified(a, b)`, which holds where either is, guards neither. A saved
/// bool proves nothing." And "A `when` header that has the test alone or
/// as a top-level conjunct guards its body, `when all_valid(quote)` and
/// `when modified(a) && valid([])`." TIME-5: `stop` reads an input under
/// a guard as a `when` does. `modified()`, of every input, guards none
/// either, nor does a disjunction.
#[test]
fn a_test_of_modified_guards_the_read_of_its_input() {
    let checked = module(concat!(
        "fn latest_a(a: f64, b: f64) -> f64 {\n",
        "    when modified(a) && valid([]) { return a }\n",
        "}\n",
        "fn forward(value: i64, probe: bool) -> i64 {\n",
        "    when valid([]) {\n",
        "        if modified(value) { return value }\n",
        "        if modified(value) && value > 0 { return value }\n",
        "        if !modified(value) { return -1 }\n",
        "        return value\n",
        "    }\n",
        "}\n",
        "fn maybe(probe: bool, value: i64?) -> i64? {\n",
        "    when valid([]) {\n",
        "        if modified(value) { return value }\n",
        "        return null\n",
        "    }\n",
        "}\n",
        "fn either(a: f64, b: f64) -> f64 {\n",
        "    when modified(a, b) && valid([]) { return a }\n",
        "}\n",
        "fn unproved(a: f64, b: f64) -> f64 {\n",
        "    when valid([]) {\n",
        "        if modified(a, b) { return b }\n",
        "        if modified() { return a }\n",
        "        let seen = modified(a)\n",
        "        if seen { return a }\n",
        "        if modified(a) || modified(b) { return a }\n",
        "        return 0.0\n",
        "    }\n",
        "}\n",
        "fn stopped(a: f64) -> f64 {\n",
        "    state last: f64 = 0.0\n",
        "    when { return a }\n",
        "    stop {\n",
        "        if modified(a) { last = a }\n",
        "        last = a\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:20:47 phase/payload.unguarded TIME-4",
            "m.hgl:24:36 phase/payload.unguarded TIME-4",
            "m.hgl:25:32 phase/payload.unguarded TIME-4",
            "m.hgl:27:26 phase/payload.unguarded TIME-4",
            "m.hgl:28:48 phase/payload.unguarded TIME-4",
            "m.hgl:37:16 phase/payload.unguarded TIME-5",
        ]
    );
}

/// TIME-4, TIME-1: each path must admit the same read. A parent's
/// all_valid and a guard of the child can admit that child together.
/// TIME-7: forwarding needs ordinary admission on each path. Copying
/// the quote needs all_valid on each path.
#[test]
fn guards_on_every_path_admit_the_read() {
    let read = |before: &str, given: &str| {
        let result = if matches!(given, "quote" | "copy") {
            "Quote"
        } else {
            "i64"
        };
        module(&format!(
            "struct Quote {{\nbid: i64\nask: i64\n}}\n\
             enum Side {{ buy, sell, hold }}\n\
             fn price(value: i64, parts: list<i64, 2>, quote: Quote, retail: bool, side: Side, xs: list<i64>) -> {result} {{\n\
             when valid(retail) && valid(side) && valid(xs) {{\n{before}\nreturn {given}\n}}\n}}\n"
        ))
    };
    let both = |first: &str, second: &str| {
        format!("if retail {{ if !{first} {{ return }} }} else {{ if !{second} {{ return }} }}")
    };
    for (before, given) in [
        (both("valid(value)", "modified(value)"), "value"),
        (both("valid(parts[1])", "valid(parts[1])"), "parts[1]"),
        (both("valid(parts[1])", "all_valid(parts)"), "parts[1]"),
        (both("all_valid(parts)", "modified(parts[1])"), "parts[1]"),
        (both("valid(quote.bid)", "valid(quote.bid)"), "quote.bid"),
        (both("all_valid(quote)", "valid(quote)"), "quote"),
        (both("all_valid(quote)", "all_valid(quote)") + "\nvar copy = quote", "copy"),
        ("{ if !valid(value) { return } }".to_string(), "value"),
        ("while !valid(value) { return }".to_string(), "value"),
        (
            "switch side { case .buy: if !valid(value) { return }\n default: if !valid(value) { return } }"
                .to_string(),
            "value",
        ),
    ] {
        let checked = read(&before, given);
        assert!(checked.summary().is_empty(), "{before}: {}", checked.report);
    }
    for (before, given, rule) in [
        (
            "if retail { if !valid(value) { return } }".to_string(),
            "value",
            "TIME-4",
        ),
        (both("valid(value)", "modified(value, xs)"), "value", "TIME-4"),
        (both("valid(parts[1])", "valid(parts[0])"), "parts[1]", "TIME-1"),
        (both("valid(parts[1])", "valid(parts)"), "parts[1]", "TIME-1"),
        (both("all_valid(quote)", "valid(quote)") + "\nvar copy = quote", "copy", "TIME-1"),
        (
            "for x in xs { if !valid(value) { return } }".to_string(),
            "value",
            "TIME-4",
        ),
        (
            "let both = retail && { if !valid(value) { return }\n true }".to_string(),
            "value",
            "TIME-4",
        ),
        (
            "switch side { case .buy: if !valid(value) { return }\n case .sell: if !valid(value) { return } }"
                .to_string(),
            "value",
            "TIME-4",
        ),
    ] {
        let checked = read(&before, given);
        let summary = checked.summary();
        assert!(
            summary.len() == 1
                && summary[0].ends_with(&format!("phase/payload.unguarded {rule}")),
            "{before}: {}",
            checked.report
        );
    }
}

/// TIME-1, TIME-4, TIME-7: modified admits the named child and no
/// sibling. A modified input can pass on its delta, but that guard
/// alone admits neither a whole copy nor a read of a particular field.
#[test]
fn a_test_of_modified_guards_a_child_as_the_read_names_it() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    bid: f64\n",
        "    ask: f64\n",
        "}\n",
        "fn second(parts: list<i64, 2>, probe: bool) -> i64 {\n",
        "    when valid([]) {\n",
        "        if modified(parts[1]) { return parts[1] }\n",
        "        if modified(parts[1]) { return parts[0] }\n",
        "        if modified(parts) { return parts[1] }\n",
        "        return -1\n",
        "    }\n",
        "}\n",
        "fn bid(quote: Quote, probe: bool) -> f64 {\n",
        "    when valid([]) {\n",
        "        if modified((quote.bid)) { return quote.bid }\n",
        "        if modified(quote) { return quote.ask }\n",
        "        return 0.0\n",
        "    }\n",
        "}\n",
        "fn whole(quote: Quote, probe: bool) -> Quote {\n",
        "    when valid([]) {\n",
        "        if modified(quote) { var held = quote\n return held }\n",
        "    }\n",
        "}\n",
        "fn relay(quote: Quote, probe: bool) -> Quote {\n",
        "    when valid([]) {\n",
        "        if modified(quote) { return quote }\n",
        "    }\n",
        "}\n",
        "fn book(entries: dict<str, i64>, probe: bool) -> dict<str, i64> {\n",
        "    when valid([]) {\n",
        "        if modified(entries) { return entries }\n",
        "    }\n",
        "}\n",
        "fn items(xs: list<i64>, probe: bool) -> list<i64> {\n",
        "    when valid([]) {\n",
        "        if modified(xs) { return xs }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:40 phase/payload.unguarded TIME-1",
            "m.hgl:10:37 phase/payload.unguarded TIME-1",
            "m.hgl:17:37 phase/payload.unguarded TIME-1",
            "m.hgl:23:41 phase/payload.unguarded TIME-1",
        ]
    );
}

/// FN-16: "A `ref` result designates one endpoint whole: an assignment to
/// a part of its `out`, `out.bid = x` or `out[0] = x`, rejects.
/// Proposed: that assignment rejects with the code `binding.immutable`."
/// A field, a position, one known only when the program runs, one at
/// depth and a compound assignment are each such a part; `out =` of a
/// `ref` result designates, and a part of `out` of a result that is not
/// `ref` is assigned.
#[test]
fn a_part_of_out_of_a_ref_result_is_not_assigned() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    bid: i64\n",
        "    ask: i64\n",
        "}\n",
        "struct Book {\n",
        "    top: Quote\n",
        "}\n",
        "fn designated_bid(quote: Quote) -> ref Quote {\n",
        "    inject out\n",
        "    when all_valid(quote) {\n",
        "        out.bid = quote.bid\n",
        "    }\n",
        "}\n",
        "fn firsts(items: list<i64, 3>, at: i64) -> ref list<i64, 3> {\n",
        "    inject out\n",
        "    when all_valid(items) {\n",
        "        out[0] = items[0]\n",
        "        out[1] += 1\n",
        "        out[at] = 2\n",
        "    }\n",
        "}\n",
        "fn deep(book: Book) -> ref Book {\n",
        "    inject out\n",
        "    when all_valid(book.top) { out.top.bid = book.top.bid }\n",
        "}\n",
        "fn whole(items: list<i64, 3>) -> ref i64 {\n",
        "    inject out\n",
        "    when { out = items[0] }\n",
        "}\n",
        "fn plain(quote: Quote) -> Quote {\n",
        "    inject out\n",
        "    when all_valid(quote) { out.bid = quote.bid }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:9 name/binding.immutable FN-16",
            "m.hgl:18:9 name/binding.immutable FN-16",
            "m.hgl:19:9 name/binding.immutable FN-16",
            "m.hgl:20:9 name/binding.immutable FN-16",
            "m.hgl:25:32 name/binding.immutable FN-16",
        ]
    );
}

/// EXPR-18: "Elsewhere than in a `when` it rejects, as a write of `out`
/// does (`out.lifecycle`, TIME-7), and so does one on `out` of a `ref`
/// result, which takes a designation and no value (`binding.immutable`,
/// FN-16)." The endpoint is named and not read, so `ref.read` is not
/// reported as well (#1575).
#[test]
fn a_compound_assignment_to_out_of_a_ref_result_is_not_made() {
    let checked = module(concat!(
        "fn relay(ref target: f64) -> ref f64 {\n",
        "    inject out\n",
        "    when {\n",
        "        out += 1.0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:9 name/binding.immutable FN-16"]
    );
    assert_eq!(
        checked.findings[0].message,
        "`out` of a `ref` result takes a designation and no value, so a compound assignment does \
         not read and write it"
    );
}

/// FN-16: "A `signal` parameter is not marked either, and a mark on one
/// rejects: a signal has no payload to designate (TYPE-12) ...
/// Proposed: ... a mark on what is no node, or on a `signal` parameter,
/// with `ref.position`." TYPE-12: "A `signal` input takes no default but
/// `null`, and is not marked `ref` (FN-16)". Of a node, of a native
/// node's contract, and one that may be left out; a `signal` beside a
/// `ref` parameter of another type is accepted, and a value function's
/// mark is reported once.
#[test]
fn a_signal_parameter_is_not_marked_ref() {
    let checked = module(concat!(
        "fn counted_ticks(ref tick: signal) -> i64 {\n",
        "    state count: i64 = 0\n",
        "    when {\n",
        "        count += 1\n",
        "        return count\n",
        "    }\n",
        "}\n",
        "fn maybe_ticks(ref price: i64, ref tick: signal? = null) -> ref i64 {\n",
        "    when { return price }\n",
        "}\n",
        "native fn native_ticks(ref tick: signal) -> i64\n",
        "fn routed(ref price: i64, tick: signal) -> ref i64 {\n",
        "    when { return price }\n",
        "}\n",
        "const fn helper(ref tick: signal) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:18 function-kind/ref.position FN-16",
            "m.hgl:9:32 function-kind/ref.position FN-16",
            "m.hgl:12:24 function-kind/ref.position FN-16",
            "m.hgl:16:17 function-kind/ref.position FN-16",
            "m.hgl:16:27 type/type.not_ordinary TYPE-12",
        ]
    );
}

/// ERR-14: "A read of a child of a type with children that is checked
/// when it runs ... takes its form from its place (EXPR-5) ... and so
/// does ... a read
/// of a window's value before it is `all_valid`, T being the `list<V>` it
/// reads as (TYPE-11)." TYPE-11: "A read of it before the window is
/// `all_valid` fails with `value.unset_read`, or gives an `err` of an
/// `error` with that code where its place takes a
/// `result<list<V>, error>`". An input's window, `out`'s, a child named
/// when compiled and one known when it runs, read where a `result` is
/// returned, bound or given; a `result` of another error type is still
/// no place for it, and a window read where its list is taken is the
/// list.
#[test]
fn a_window_read_where_a_result_is_taken_is_checked() {
    let checked = module(concat!(
        "struct Held {\n",
        "    prices: rolling_window<f64, 2>\n",
        "}\n",
        "const fn code_of(outcome: result<list<i64>, error>) -> bool => is_ok(outcome)\n",
        "fn checked_readings(readings: rolling_window<i64, 3, 2>) -> result<list<i64>, error> {\n",
        "    when { return readings }\n",
        "}\n",
        "fn bound(readings: rolling_window<i64, 3, 2>) -> bool {\n",
        "    when {\n",
        "        let outcome: result<list<i64>, error> = readings\n",
        "        return code_of(readings)\n",
        "    }\n",
        "}\n",
        "fn field(held: Held) -> result<list<f64>, error> {\n",
        "    when all_valid(held) { return held.prices }\n",
        "}\n",
        "fn slot(rows: list<rolling_window<i64, 2>, 2>, at: i64) -> result<list<i64>, error> {\n",
        "    when { return rows[at] }\n",
        "}\n",
        "fn own(reading: i64) -> rolling_window<i64, 3, 2> {\n",
        "    inject out\n",
        "    state seen: bool = false\n",
        "    when {\n",
        "        let before: result<list<i64>, error> = out\n",
        "        seen = is_ok(before)\n",
        "        return reading\n",
        "    }\n",
        "}\n",
        "fn plain(readings: rolling_window<i64, 3, 2>) -> list<i64> {\n",
        "    when { return readings }\n",
        "}\n",
        "fn other_error(readings: rolling_window<i64, 3, 2>) -> result<list<i64>, str> {\n",
        "    when { return readings }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:34:19 type/type.mismatch EXPR-5"]);
    for name in ["checked_readings", "field"] {
        let read = returned(&checked, name);
        assert!(matches!(read.kind, ExprKind::CheckedWindow(_)), "{read:?}");
    }
    let read = returned(&checked, "checked_readings");
    assert_eq!(read.ty.to_string(), "result<list<i64>, error>");
    let read = returned(&checked, "slot");
    assert!(
        matches!(read.kind, ExprKind::CheckedChild { result: true, .. }),
        "{read:?}"
    );
    let read = returned(&checked, "plain");
    assert!(matches!(read.kind, ExprKind::Local(_)), "{read:?}");
}
