//! A window's sizes computed from constants (TYPE-11, UNIT-13), and what
//! a window is to `all_valid` and to a read of its value (TIME-9,
//! TYPE-11, FN-12, END-9).

use crate::common;

use common::{Checked, module};
use hgl_analyser::{Detail, Type};

/// The type of the parameter `name` of the callable `function` of
/// module `m`.
fn parameter(checked: &Checked, function: &str, name: &str) -> Type {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == function)
        .expect("the declaration exists");
    let Detail::Callable(signature) = &module.details[index] else {
        panic!("{function} is a callable");
    };
    signature
        .parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .expect("the parameter exists")
        .ty
        .clone()
}

/// TYPE-11: "Its maximum and minimum have one constant kind: tick count
/// or duration ... duration maximum is positive and minimum may be zero
/// ... Minimum cannot exceed maximum. Size/kind are part of identity."
/// A size may be a constant of a module (UNIT-13) and a duration times
/// an `i64`, core's `mul_(lhs: duration, rhs: i64) -> duration`: each
/// is followed to its value, and its kind and bounds are checked.
#[test]
fn a_windows_size_computed_from_constants_is_checked() {
    let checked = module(concat!(
        "const D: duration = 5m\n",
        "const N: i64 = 3\n",
        "fn good(a: rolling_window<f64, D * 2, 30s * 2>, b: rolling_window<f64, 10m, 1m>,\n",
        "    c: rolling_window<f64, N * 2, N>, d: rolling_window<f64, 6, 3>) {}\n",
        "fn bounds(a: rolling_window<f64, 1s * 0>, b: rolling_window<f64, 2s, 1s * 3>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:34 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:6:70 type/rolling_window.size_bounds TYPE-11",
        ]
    );
    assert_eq!(
        parameter(&checked, "good", "a"),
        parameter(&checked, "good", "b")
    );
    assert_eq!(
        parameter(&checked, "good", "c"),
        parameter(&checked, "good", "d")
    );
}

/// TYPE-11: a size is a "tick count or duration". A size that names a
/// constant of a module of any other type is the wrong kind
/// (`rolling_window.size_kind`); one of either type is not, whatever
/// its value.
#[test]
fn a_windows_size_that_names_a_constant_of_another_type_is_the_wrong_kind() {
    let checked = module(concat!(
        "enum Side { buy }\n",
        "const F: f64 = 1.5\n",
        "const S: str = \"long\"\n",
        "const K: Side = .buy\n",
        "const M: i64? = 3\n",
        "const fn three() -> i64 => 3\n",
        "const T: i64 = three()\n",
        "fn wrong(a: rolling_window<f64, F>, b: rolling_window<f64, S>, c: rolling_window<f64, 5, K>,\n",
        "    d: rolling_window<f64, M>) {}\n",
        "fn called(a: rolling_window<f64, T>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:33 type/rolling_window.size_kind TYPE-11",
            "m.hgl:9:60 type/rolling_window.size_kind TYPE-11",
            "m.hgl:9:90 type/rolling_window.size_kind TYPE-11",
            "m.hgl:10:28 type/rolling_window.size_kind TYPE-11",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "a window's size is a tick count or a duration, and `F` is a constant of type `f64`",
            "a window's size is a tick count or a duration, and `S` is a constant of type `str`",
            "a window's size is a tick count or a duration, and `K` is a constant of type `Side`",
            "a window's size is a tick count or a duration, and `M` is a constant of type `i64?`",
        ]
    );
    // `T` is an `i64` computed by a call, which this pass does not
    // evaluate: its kind is not known, and nothing is reported of it.
}

/// Core's OPS-1: `*` of a "`duration` and `i64` ..., in either order",
/// `mul_(lhs: duration, rhs: i64)` and `mul_(lhs: i64, rhs: duration)`.
/// A size written either way is followed to its value (TYPE-11): its
/// bounds are checked, and it is the window of that value in identity.
#[test]
fn a_duration_times_an_integer_is_followed_in_either_order() {
    let checked = module(concat!(
        "fn zero(a: rolling_window<f64, 5m * 0>, b: rolling_window<f64, 0 * 5m>) {}\n",
        "fn over(a: rolling_window<f64, 1m, 1m * 2>, b: rolling_window<f64, 1m, 2 * 1m>) {}\n",
        "fn same(a: rolling_window<f64, 5m * 2>, b: rolling_window<f64, 2 * 5m>, c: rolling_window<f64, 10m>) {}\n",
        "fn ten(x: rolling_window<f64, 2 * 5m>) -> f64 { when { return 1.0 } }\n",
        "fn ticks(x: rolling_window<f64, 3>) -> f64 => ten(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:32 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:2:64 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:3:36 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:3:72 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:6:51 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        parameter(&checked, "same", "a"),
        parameter(&checked, "same", "c")
    );
    assert_eq!(
        parameter(&checked, "same", "b"),
        parameter(&checked, "same", "c")
    );
}

/// TIME-9: "`all_valid` takes only a type with children or a window;
/// another endpoint, a set's among them, is rejected
/// (`endpoint.argument`)". TYPE-11 and END-9: "That
/// value, read in a hook or given to a lifted helper (FN-12), is a
/// `list<V>` of the values held, oldest first". So a hook gives a
/// window's value where a `list<V>` is expected, and a graph gives a
/// window's connection to a value function's `list<V>`, which is lifted;
/// a temporal function's `list<V>` takes no window, and a window's value
/// is no window.
#[test]
fn a_window_is_all_valid_and_its_value_a_list() {
    let checked = module(concat!(
        "const fn total(values: list<i64>) -> i64 => 0\n",
        "fn collect(reading: i64) -> rolling_window<i64, 3, 2> {\n",
        "    when { return reading }\n",
        "}\n",
        "fn ready(readings: rolling_window<i64, 3, 2>) -> list<bool, 2> {\n",
        "    when valid([]) { return [valid(readings), all_valid(readings)] }\n",
        "}\n",
        "fn summed(readings: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    when all_valid(readings) {\n",
        "        let held: list<i64> = readings\n",
        "        return total(readings) + total(held)\n",
        "    }\n",
        "}\n",
        "fn lifted(reading: i64) -> i64 => total(collect(reading))\n",
        "fn listed(values: list<i64>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn not_lifted(reading: i64) -> i64 => listed(collect(reading))\n",
        "fn not_a_window(readings: rolling_window<i64, 3, 2>) -> rolling_window<i64, 4, 2> {\n",
        "    when { return readings }\n",
        "}\n",
        "fn scalar(reading: f64) -> bool {\n",
        "    when { return all_valid(reading) }\n",
        "}\n",
        // A generic helper's `T` is the window's V.
        "const fn count<T>(values: list<T>) -> i64 => 0\n",
        "fn counted(reading: i64) -> i64 => count(collect(reading))\n",
        "fn counted_by_name(reading: i64) -> i64 => count(values: collect(reading))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:46 type/type.mismatch EXPR-5",
            "m.hgl:21:19 type/type.mismatch EXPR-5",
            "m.hgl:24:29 phase/endpoint.argument TIME-9",
        ]
    );
}

/// TYPE-11 and OPS-1: a window size expression whose operator pairing has no
/// candidate (`duration // i64`, such as `6us // 2`) is diagnosed at the
/// declaration itself, rather than accepted with an unevaluated minimum.
/// Core's `floordiv_(duration, duration) -> i64` gives a tick count (`size_kind`),
/// while the valid subtraction control `4us - 1us` matches an omitted minimum on
/// a `3us` window.
#[test]
fn an_unsupported_duration_floor_division_in_a_window_minimum_is_diagnosed() {
    let invalid = module(concat!(
        "const D: duration = 6us // 2\n",
        "fn param_min(w: rolling_window<i64, 3us, 6us // 2>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "operator pick<W>(w: W) -> i64\n",
        "impl fn pick(w: rolling_window<i64, 3us, 6us // 2>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn generic_min<const M: duration>(w: rolling_window<i64, 3us, M // 2>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn duration_quotient(w: rolling_window<i64, 3us, 6us // 2us>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn list_extent(xs: list<i64, 6us // 2>) -> i64 => 0\n",
        "struct Field { w: rolling_window<i64, 3us, 6us // 2> }\n",
        "fn local_var(reading: i64) -> i64 {\n",
        "    var held: rolling_window<i64, 3us, 6us // 2>\n",
        "    return reading\n",
        "}\n",
    ));
    assert_eq!(
        invalid.summary(),
        [
            "m.hgl:2:25 operator/operator.no_candidate OPS-1",
            "m.hgl:3:46 operator/operator.no_candidate OPS-1",
            "m.hgl:7:46 operator/operator.no_candidate OPS-1",
            "m.hgl:10:65 operator/operator.no_candidate OPS-1",
            "m.hgl:13:50 type/rolling_window.size_kind TYPE-11",
            "m.hgl:16:34 operator/operator.no_candidate OPS-1",
            "m.hgl:17:48 operator/operator.no_candidate OPS-1",
            "m.hgl:19:44 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        invalid.report
    );

    let control = module(concat!(
        "fn collect(reading: i64) -> rolling_window<i64, 3us> {\n",
        "    when { return reading }\n",
        "}\n",
        "fn subtracted(w: rolling_window<i64, 3us, 4us - 1us>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn omitted(w: rolling_window<i64, 3us>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn caller(reading: i64) -> i64 => subtracted(collect(reading))\n",
    ));
    assert_eq!(control.summary(), [""; 0], "{}", control.report);
    assert_eq!(
        parameter(&control, "subtracted", "w"),
        parameter(&control, "omitted", "w")
    );
}

/// TYPE-11: "Its maximum and minimum have one constant kind: tick count
/// or duration ... A size that is a generic value parameter has its
/// declared type's kind: `i64` a tick count, `duration` a duration." A
/// graph local's size read as a live connection has its resolved type's
/// kind too, so a runtime `i64` minimum under a duration maximum is
/// rejected with the literal `1`'s report. The duration constant is the
/// control that checks cleanly.
#[test]
fn a_runtime_local_minimum_of_a_duration_window_is_rejected() {
    let local = module(concat!(
        "fn local_min(width: i64) -> i64 {\n",
        "    let local = width\n",
        "    var w: rolling_window<i64, 3us, local>\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        local.summary(),
        ["m.hgl:4:37 type/rolling_window.size_kind TYPE-11"],
        "{}",
        local.report
    );
    assert_eq!(
        local.findings[0].message,
        "a window's sizes are of one kind: the maximum is a duration and the minimum is a tick \
         count"
    );

    let literal = module(concat!(
        "fn literal_min(width: i64) -> i64 {\n",
        "    var w: rolling_window<i64, 3us, 1>\n",
        "    return 0\n",
        "}\n",
    ));
    let duration = module(concat!(
        "fn duration_min(width: i64) -> i64 {\n",
        "    var w: rolling_window<i64, 3us, 1us>\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        literal.summary(),
        ["m.hgl:3:37 type/rolling_window.size_kind TYPE-11"]
    );
    assert_eq!(literal.findings[0].message, local.findings[0].message);
    assert_eq!(duration.summary(), [""; 0], "{}", duration.report);
}

/// TYPE-11: "Its maximum and minimum have one constant kind: tick count or
/// duration." A graph local annotation's size read as a live `str`
/// connection is neither, so it is rejected (`rolling_window.size_kind`)
/// at that operand, as the maximum and as the minimum. The tick-count and
/// duration constant controls check cleanly.
#[test]
fn a_live_str_connection_window_size_is_rejected_in_either_position() {
    let invalid = module(concat!(
        "fn live_max(width: str) -> i64 {\n",
        "    let local = width\n",
        "    var w: rolling_window<i64, local>\n",
        "    return 0\n",
        "}\n",
        "fn live_min(width: str) -> i64 {\n",
        "    let local = width\n",
        "    var w: rolling_window<i64, 3, local>\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        invalid.summary(),
        [
            "m.hgl:4:32 type/rolling_window.size_kind TYPE-11",
            "m.hgl:9:35 type/rolling_window.size_kind TYPE-11",
        ],
        "{}",
        invalid.report
    );
    assert_eq!(
        invalid
            .findings
            .iter()
            .map(|finding| finding.message.as_str())
            .collect::<Vec<_>>(),
        [
            "a window's size is a tick count or a duration, and this is a string",
            "a window's size is a tick count or a duration, and this is a string",
        ]
    );

    let control = module(concat!(
        "fn tick_control(width: i64) -> i64 {\n",
        "    var w: rolling_window<i64, 3, 1>\n",
        "    return 0\n",
        "}\n",
        "fn duration_control(width: i64) -> i64 {\n",
        "    var w: rolling_window<i64, 3us, 1us>\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(control.summary(), [""; 0], "{}", control.report);
}

/// TYPE-10, TYPE-11, EXPR-5, and OPS-1: date-tenor arithmetic preserves its
/// `date` type, a size with a call in it is rejected as that alone
/// (UNIT-13), callback parameter types are checked, and a resolved operator's result type feeds TYPE-10/TYPE-11 size
/// and max/min agreement checks.
#[test]
fn resolved_size_operator_results_and_callback_and_local_calls_are_checked() {
    let checked = module(concat!(
        "struct Sized<const N: i64> { items: list<i64, N> }\n",
        "const fn six() -> duration => 6us\n",
        "const fn ticks() -> i64 => 3\n",
        "fn date_sizes(a: list<i64, @2026-01-31 + 1M>, b: rolling_window<i64, @2026-01-31 - 1M>,\n",
        "    c: Sized<@2026-01-31 + 1M>) {}\n",
        "fn local_calls() -> i64 {\n",
        "    var items: list<i64, six() // 2>\n",
        "    var held: rolling_window<i64, 3us, six() // 2>\n",
        "    var mixed: rolling_window<i64, 3us, ticks()>\n",
        "    return 0\n",
        "}\n",
        "const fn callback(f: const fn(list<i64, 6us // 2>) -> i64) -> i64 => 0\n",
        "fn callback_window(f: fn(i64) -> rolling_window<i64, 3us, 6us // 2>) -> i64 {\n",
        "    when { return 0 }\n",
        "}\n",
        "const VALID_DATE: date = @2026-01-31 + 1M\n",
        "const fn valid_extents(a: list<i64, 1 + 2>, b: Sized<3>) -> i64 => 0\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:28 type/list.size TYPE-10",
            "m.hgl:5:70 type/rolling_window.size_kind TYPE-11",
            "m.hgl:6:14 type/type.mismatch EXPR-5",
            "m.hgl:8:26 type/list.size TYPE-10",
            "m.hgl:9:40 type/rolling_window.size_kind TYPE-11",
            "m.hgl:10:41 type/rolling_window.size_kind TYPE-11",
            "m.hgl:13:45 operator/operator.no_candidate OPS-1",
            "m.hgl:14:63 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );

    // User-defined `floordiv_(duration, i64) -> str` feeds TYPE-10 and TYPE-11.
    let string_floordiv = module(concat!(
        "impl const fn floordiv_(lhs: duration, rhs: i64) -> str => \"bad\"\n",
        "fn list_bad(xs: list<i64, 6us // 2>) -> i64 => 0\n",
        "fn win_bad(w: rolling_window<i64, 3us, 6us // 2>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
    ));
    assert_eq!(
        string_floordiv.summary(),
        [
            "m.hgl:3:27 type/list.size TYPE-10",
            "m.hgl:4:40 type/rolling_window.size_kind TYPE-11",
        ],
        "{}",
        string_floordiv.report
    );

    // User-defined `floordiv_(duration, i64) -> i64` triggers max/min kind mismatch.
    let tick_floordiv = module(concat!(
        "impl const fn floordiv_(lhs: duration, rhs: i64) -> i64 => 3\n",
        "fn mismatched_min(w: rolling_window<i64, 3us, 6us // 2>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "fn mismatched_max(w: rolling_window<i64, 6us // 2, 1s>) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
    ));
    assert_eq!(
        tick_floordiv.summary(),
        [
            "m.hgl:3:47 type/rolling_window.size_kind TYPE-11",
            "m.hgl:6:52 type/rolling_window.size_kind TYPE-11",
        ],
        "{}",
        tick_floordiv.report
    );

    // User-defined `add_(date, tenor) -> i64` resolves `@2026-01-31 + 1M`
    // in the expected count context for expressions and `list` sizes, including
    // standalone `type(...)` queries and operator property domains, while
    // unoverloaded subtraction retains Core's `date` result (`list.size`).
    let date_to_count = module(concat!(
        "impl const fn add_(lhs: date, rhs: tenor) -> i64 => 3\n",
        "const fn pick<T>() -> i64 => 3\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "instantiate pick<list<i64, @2026-01-31 + 1M>>\n",
        "instantiate tagged<type(pick<list<i64, @2026-01-31 + 1M>>())>\n",
        "operator picker<T>(lhs: T, rhs: T) -> T\n",
        "    properties<list<i64, @2026-01-31 + 1M>> { associative }\n",
        "fn count_expr() -> i64 => @2026-01-31 + 1M\n",
        "fn count_param(xs: list<i64, @2026-01-31 + 1M>) -> i64 => 0\n",
        "fn count_local() -> i64 {\n",
        "    var xs: list<i64, @2026-01-31 + 1M>\n",
        "    return 0\n",
        "}\n",
        "fn still_date(xs: list<i64, @2026-01-31 - 1M>) -> i64 => 0\n",
    ));
    assert_eq!(
        date_to_count.summary(),
        ["m.hgl:15:29 type/list.size TYPE-10"],
        "{}",
        date_to_count.report
    );
}

/// GEN-8, GEN-9, TYPE-10, TYPE-11, and OPS-1: standalone `instantiate`
/// declarations (including `type(...)` query operands without executing them)
/// and operator property domains check size expressions just like calls and
/// direct parameter annotations do.
#[test]
fn standalone_instantiate_and_property_domains_check_size_expressions() {
    let checked = module(concat!(
        "const fn pick<T>() -> i64 => 3\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "operator op<T>(x: T) -> i64\n",
        "struct Wrap<T> { value: T }\n",
        "instantiate pick<rolling_window<i64, 3us, 6us // 2>>\n",
        "instantiate pick<list<i64, 6us // 2>>\n",
        "instantiate op<Wrap<rolling_window<i64, 3us, 6us // 2>>>\n",
        "fn via_call() -> i64 => pick<rolling_window<i64, 3us, 6us // 2>>()\n",
        "instantiate tagged<type(pick<list<i64, @2026-01-31 + 1M>>())>\n",
        "instantiate tagged<type(pick<list<i64, 6us // 2>>())>\n",
        "instantiate tagged<type(pick<list<i64, 3>>())>\n",
        "operator prop_date<T>(lhs: T, rhs: T) -> T\n",
        "    properties<list<i64, @2026-01-31 + 1M>> { associative }\n",
        "operator prop_div<T>(lhs: T, rhs: T) -> T\n",
        "    properties<list<i64, 6us // 2>> { associative }\n",
        "operator prop_win<T>(lhs: T, rhs: T) -> T\n",
        "    properties<rolling_window<i64, 3us, 6us // 2>> { associative }\n",
        "operator prop_lit<T>(lhs: T, rhs: T) -> T\n",
        "    properties<list<i64, 3>> { associative }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:47 operator/operator.no_candidate OPS-1",
            "m.hgl:7:32 operator/operator.no_candidate OPS-1",
            "m.hgl:8:50 operator/operator.no_candidate OPS-1",
            "m.hgl:9:59 operator/operator.no_candidate OPS-1",
            "m.hgl:10:40 type/list.size TYPE-10",
            "m.hgl:11:44 operator/operator.no_candidate OPS-1",
            "m.hgl:14:26 type/list.size TYPE-10",
            "m.hgl:16:30 operator/operator.no_candidate OPS-1",
            "m.hgl:18:16 type/type.not_ordinary GEN-9",
            "m.hgl:18:45 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-11 and FN-12: a graph-level operator whose value candidate
/// takes an unsized `list<T>` admits a window's connection in
/// composition, and the candidate is lifted over it, as an ordinary
/// value function's `list<T>` admits one (#997). The written and the
/// inferred generic bind alike: the `T` of `list<T>` is the window's
/// V. A `list<V>?` takes it too (FN-11); a temporal candidate's
/// `list<T>` takes no window; a window whose V is not the list's
/// element type admits no candidate, and the written call's
/// preliminary check reports `type.mismatch` at the argument (#975).
#[test]
fn a_value_candidate_takes_a_windows_connection_as_its_list() {
    let checked = module(concat!(
        "operator most_recent<T>(w:list<T>) -> T\n",
        "impl const fn most_recent(w:list<i64>) -> i64 => w[0]\n",
        "operator take<T>(w:list<T>) -> i64\n",
        "impl const fn take<T>(w:list<T>) -> i64 => 1\n",
        "operator temporal_list<T>(w:list<T>) -> i64\n",
        "impl fn temporal_list(w:list<i64>) -> i64 { when { return 1 } }\n",
        "operator nullable<T>(w:list<T>?) -> T\n",
        "impl const fn nullable(w:list<i64>?) -> i64 => 2\n",
        "fn inferred(w:rolling_window<i64,3,2>) -> i64 => most_recent(w)\n",
        "fn written(w:rolling_window<i64,3,2>) -> i64 => most_recent<i64>(w)\n",
        "fn binds(w:rolling_window<i64,3,2>) -> i64 => take(w)\n",
        "fn through_call(x:i64) -> i64 => most_recent(ticks(x))\n",
        "fn ticks(x:i64) -> rolling_window<i64,3,2> { when { return x } }\n",
        "fn nullable_window(w:rolling_window<i64,3,2>) -> i64 => nullable(w)\n",
        "fn wrong_written(w:rolling_window<bool,3,2>) -> i64 => most_recent<i64>(w)\n",
        "fn wrong_inferred(w:rolling_window<bool,3,2>) -> i64 => most_recent(w)\n",
        "fn temporal_no_window(w:rolling_window<i64,3,2>) -> i64 => temporal_list(w)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:56 operator/operator.no_candidate GEN-5",
            "m.hgl:17:57 operator/operator.no_candidate GEN-5",
            "m.hgl:18:60 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// TIME-7, TYPE-11: "A node publishes a V to a window, an arrival, and
/// nothing else", so a window that is a part of `out` takes a V, or a
/// nullable V's delta, and no list; a V that is a list arrives whole.
#[test]
fn an_assignment_to_a_window_in_out_takes_an_arrival() {
    let checked = module(concat!(
        "struct Quote { tag: i64\n    prices: rolling_window<f64, 3, 1> }\n",
        "fn field(x: f64) -> Quote { inject out\n    when { out.prices = x } }\n",
        "fn entry(x: f64) -> dict<i64, rolling_window<f64, 3us>> { inject out\n    when { out[1] = x } }\n",
        "fn element(x: f64) -> list<rolling_window<f64?, 3>, 2> { inject out\n    when { out[1] = null\n",
        "        out[0] = delta<f64?>(value: x) } }\n",
        "fn lists(x: f64) -> tuple<i64, rolling_window<list<f64>, 3>> { inject out\n    when { out[1] = [x] } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(concat!(
        "struct Quote { tag: i64\n    prices: rolling_window<f64, 3, 1> }\n",
        "fn field(x: f64) -> Quote { inject out\n    when { out.prices = [x] } }\n",
        "fn entry(x: f64) -> dict<i64, rolling_window<f64, 3us>> { inject out\n    when { out[1] = [x] } }\n",
        "fn position(x: f64) -> tuple<i64, rolling_window<f64, 3>> { inject out\n    when { out[1] = [x] } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:25 type/type.mismatch EXPR-5",
            "m.hgl:7:21 type/type.mismatch EXPR-5",
            "m.hgl:9:21 type/type.mismatch EXPR-5",
        ]
    );
}

/// TIME-7, TYPE-11: a window in `out` takes an arrival "and nothing
/// else", so nothing it holds is assigned. A list copied from it is.
#[test]
fn a_value_held_by_a_window_in_out_is_not_assigned() {
    let checked = module(concat!(
        "struct Bid { price: f64 }\nstruct Quote { tag: i64\n    prices: rolling_window<f64, 3, 1>\n",
        "    bids: rolling_window<Bid, 3, 1> }\n",
        "fn whole(x: f64) -> rolling_window<f64, 3us> { inject out\n    when { out[0] = x } }\n",
        "fn field(x: f64) -> Quote { inject out\n    when { out.prices[0] = x } }\n",
        "fn compound(x: f64) -> Quote { inject out\n    when { out.prices[0] += x } }\n",
        "fn deeper(x: f64) -> Quote { inject out\n    when { out.bids[0].price = x } }\n",
        "fn entry(x: f64) -> dict<str, rolling_window<f64, 3>> { inject out\n    when { out[\"a\"][0] = x } }\n",
        "fn position(x: f64) -> tuple<i64, rolling_window<f64, 3>> { inject out\n    when { out[1][0] = x } }\n",
        "fn generic<V>(x: V) -> rolling_window<V, 3> { inject out\n    when { out[0] = x } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:12 name/binding.immutable TYPE-11",
            "m.hgl:9:12 name/binding.immutable TYPE-11",
            "m.hgl:11:12 name/binding.immutable TYPE-11",
            "m.hgl:13:12 name/binding.immutable TYPE-11",
            "m.hgl:15:12 name/binding.immutable TYPE-11",
            "m.hgl:17:12 name/binding.immutable TYPE-11",
            "m.hgl:19:12 name/binding.immutable TYPE-11",
        ]
    );
    let checked = module(concat!(
        "struct Quote { tag: i64\n    prices: rolling_window<f64, 3, 1> }\n",
        "fn copied(x: f64) -> list<f64> { when { var held = [0.0]\n    held[0] = x\n    return held } }\n",
        "fn read(x: f64) -> rolling_window<f64, 3, 1> { inject out\n",
        "    when { if all_valid(out) { var held = out\n        held[0] = x }\n        out = x } }\n",
        "fn index(x: i64) -> tuple<list<i64>, rolling_window<i64, 3, 1>> { inject out\n",
        "    when { out[0][out[1][0]] = x } }\n",
        "fn element(x: f64) -> list<rolling_window<f64, 3, 1>> { inject out\n    when { out[0] = x } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0]);
}

/// TYPE-14, TYPE-16: the `?` of a window's field marks that it may be left
/// out, and changes nothing of what is published to it.
#[test]
fn an_assignment_to_a_window_that_may_be_left_out_takes_an_arrival() {
    let quote = "struct Quote { tag: i64\n    prices: rolling_window<f64, 3, 1>?\n    last: rolling_window<f64?, 3>? }\n";
    let checked = module(&format!(
        "{quote}fn field(x: f64) -> Quote {{ inject out\n    when {{ out.prices = x\n        out.last = null }} }}\n"
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(&format!(
        "{quote}{}{}",
        "fn listed(x: f64) -> Quote { inject out\n    when { out.prices = [x] } }\n",
        "fn none(x: f64) -> Quote { inject out\n    when { out.prices = null } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:25 type/type.mismatch EXPR-5",
            "m.hgl:8:25 type/type.mismatch TYPE-14",
        ]
    );
}

/// TYPE-11, GEN-7, ERR-9 (#5719): a live window size in a branch that only an
/// instance selects is held to one kind at the call, both for mixed duration
/// and tick-count sizes and for a live `str` size. The same annotation outside
/// a branch is reported once at the declaration.
#[test]
fn live_window_sizes_in_a_selected_branch_are_rejected_at_the_call() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn held<T>(x: T, width: i64) -> i64 {
    if T is i64 { var w: rolling_window<f64, 3us, width> }
    return width
}
fn use_mixed(x: i64, width: i64) -> i64 => held(x, width) #! type/rolling_window.size_kind TYPE-11
fn unselected(x: f64, width: i64) -> i64 => held(x, width)

fn held_str<T>(x: T, width: str) -> i64 {
    if T is i64 { var w: rolling_window<f64, width> }
    return 0
}
fn use_str(x: i64, width: str) -> i64 => held_str(x, width) #! type/rolling_window.size_kind TYPE-11

fn outside<T>(x: T, width: i64) -> i64 {
    var w: rolling_window<f64, 3us, width> #! type/rolling_window.size_kind TYPE-11
    return width
}
fn use_outside(x: i64, width: i64) -> i64 => outside(x, width)
"#,
    )]);
}
