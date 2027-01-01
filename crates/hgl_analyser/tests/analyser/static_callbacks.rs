//! A function given as an argument, judged by the function type it is given
//! to (FN-9, FN-17, FN-18, GEN-2, GEN-3).

use crate::common;

use common::{marked, module};

/// FN-9, FN-17: an anonymous function given where a `const fn` is expected
/// injects none, however deep it is nested in a test's callbacks, in an
/// eval's target or in a direct value call. Each is reported once.
#[test]
fn a_nested_value_callback_of_a_test_injects_none() {
    let checked = module(
        "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
test nested { assert eval run_now(fn(v) { return apply(fn(w) { inject logger
return w }, v) }, [3]) == [3] }
test direct { assert apply(fn(w) { inject logger
return w }, 3) == 3 }
const fn held(x: i64) -> i64 => apply(fn(w) { inject logger
return w }, x)
test plain { assert eval run_now(fn(v) { return apply(fn(w) => w, v) }, [3]) == [3] }",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:64 phase/node.in_value_function FN-9",
            "m.hgl:6:36 phase/node.in_value_function FN-9",
            "m.hgl:8:47 phase/node.in_value_function FN-9",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17d, condition 4: where the call leaves an input of the function type
/// open, nothing is guessed, for an operator, an anonymous function and a
/// generic function alike, in an operand and in a generic body too.
#[test]
fn a_function_type_nothing_decides_is_unresolved() {
    let checked = module(
        "const fn gid<T>(x: T) -> T => x
const fn any_p<P, R>(f: const fn(P) -> R) -> i64 => 1
const fn show<P, R>(f: const fn(P) -> R) -> list<P> => []
fn wired<P, R>(f: fn(P) -> R, n: i64) -> i64 => n
const fn op_given() -> i64 => any_p(neg_)
const fn anon_given() -> i64 => any_p(fn(x) => x)
const fn generic_given() -> i64 => any_p(gid)
const fn operand() -> bool => any_p(neg_) == 1
const fn guessed() -> bool => show(neg_) == [true]
fn in_graph(n: i64) -> i64 => wired(neg_, n)
const fn in_generic<T>(x: T) -> i64 => any_p(fn(y) => y)
const fn own_error() -> i64 => any_p(fn(x) => nope)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:37 type/generic.unresolved FN-17",
            "m.hgl:7:39 type/generic.unresolved FN-17",
            "m.hgl:8:42 type/generic.unresolved FN-17",
            "m.hgl:9:37 type/generic.unresolved FN-17",
            "m.hgl:10:36 type/generic.unresolved FN-17",
            "m.hgl:11:37 type/generic.unresolved FN-17",
            "m.hgl:12:46 type/generic.unresolved FN-17",
            "m.hgl:13:47 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report,
    );
}

/// GEN-2, FN-17c: what the call writes, its other arguments, or the function
/// itself decides is no guess, and a result alone may stay the function's.
#[test]
fn a_function_type_the_call_decides_is_accepted() {
    let checked = module(
        "const fn any_p<P, R>(f: const fn(P) -> R) -> i64 => 1
const fn visited<R>(f: const fn(i64) -> R, x: i64) -> i64 {
    f(x)
    return x
}
const fn record(x: i64) { }
const fn ap<P, R>(f: const fn(P) -> R, x: P) -> R => f(x)
const fn body<T>(x: T) -> T requires T in {i64, f64} => ap(neg_, x)
const fn none() -> i64 => visited(record, 2)
const fn anonymous_none() -> i64 => visited(fn(x) => record(x), 2)
const fn later() -> i64 => ap(neg_, 2)
const fn anonymous_later() -> i64 => ap(fn(x) => x + 1, 2)
const fn typed() -> i64 => any_p(fn(x: i64) => x)
const fn written() -> i64 => any_p<i64, i64>(neg_)
const fn instance() -> i64 => body(2)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-2: a candidate's callbacks bind its parameters in the order it
/// declares them, whatever order the call names them in.
#[test]
fn named_callbacks_bind_in_declared_order() {
    let checked = module(
        "operator chain<A, B, C, D, E>(f: const fn(A) -> B, g: const fn(C) -> D, x: E) -> D
impl const fn chain<P, R, S>(f: const fn(P) -> R, g: const fn(R) -> S, x: P) -> S => g(f(x))
const fn positional() -> i64 => chain(neg_, neg_, 1)
const fn named() -> i64 => chain(g: neg_, f: neg_, x: 1)
const fn mixed() -> i64 => chain(x: 1, g: neg_, f: neg_)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-3, GEN-10: a later input of the function type settles the pack an
/// earlier tuple could not split; a split nothing decides stays open.
#[test]
fn a_later_input_settles_an_earlier_tuple_of_packs() {
    let checked = module(
        "const fn f<...As, ...Bs>(joined: tuple<...As, ...Bs>, left: tuple<...As>) -> bool => true
const fn g<...As, ...Bs>(joined: tuple<...As, ...Bs>) -> bool => true
const fn pair(callback: const fn(tuple<i64, str>, tuple<i64>) -> bool) -> bool => callback((1, \"a\"), (1,))
const fn other(callback: const fn(tuple<i64, str>, tuple<str>) -> bool) -> bool => true
const fn one(callback: const fn(tuple<i64, str>) -> bool) -> bool => true
const fn settled() -> bool => pair(f)
const fn mismatched() -> bool => other(f)
const fn open() -> bool => one(g)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:40 type/type.mismatch FN-17",
            "m.hgl:9:32 type/generic.unresolved FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17c, condition 2: `fn(i64) -> R`, whose R admits none, takes an
/// operator whose candidate gives none, bare and with its arguments written.
/// Where R needs a type, or the call's place gives one, it does not fit.
#[test]
fn a_result_that_admits_none_takes_an_operator_that_gives_none() {
    let checked = module(
        "operator rec_op<T>(value: T)
impl fn rec_op(value: i64) { when { write(format(\"{}\\n\", value), Stream.out) } }
operator doubled<T>(value: T) -> T
impl fn doubled(value: i64) -> i64 => value + value
fn through<R>(f: fn(i64) -> R, a: i64) -> R => f(a)
fn listed<R>(f: fn(i64) -> R, a: i64) -> list<R, 1> => [f(a)]
fn reflects<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64 => 1
fn bare(count: i64) { through(rec_op, count) }
fn written(count: i64) { through(rec_op<i64>, count) }
fn gives(count: i64) -> i64 => through(doubled, count)
fn gives_written(count: i64) -> i64 => through(doubled<i64>, count)
fn reflected(count: i64) -> i64 => reflects(rec_op, count)
fn placed(count: i64) -> i64 => through(rec_op, count)
fn needs_type(count: i64) { listed(rec_op, count) }
fn needs_type_written(count: i64) { listed(rec_op<i64>, count) }",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:41 operator/operator.no_candidate FN-17",
            "m.hgl:15:36 operator/operator.no_candidate FN-17",
            "m.hgl:16:44 type/type.mismatch FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17, FN-18, FMT-4: a function given as an argument makes the instance
/// its configuration's defaults give, and is checked where it is given: a
/// function, a generic one, an operator's candidate, and one a call relays.
#[test]
fn a_given_functions_default_option_is_checked_where_it_is_given() {
    let checked = module(
        "const fn show{const p: str = \"{:x}\"}(v: f64) -> str => format(p, v)
const fn good{const p: str = \"{:.1f}\"}(v: f64) -> str => format(p, v)
const fn each<T>{const p: str = \"{:x}\"}(v: T) -> str => format(p, v)
operator op(v: f64) -> str
impl const fn op{const p: str = \"{:x}\"}(v: f64) -> str => format(p, v)
const fn apply(f: const fn(f64) -> str, v: f64) -> str => f(v)
const fn whole(f: const fn(i64) -> str, v: i64) -> str => f(v)
const fn relay(f: const fn(f64) -> str, v: f64) -> str => apply(f, v)
const fn fits() -> str => apply(good, 1.5)
const fn fits_each() -> str => whole(each, 10)
const fn given() -> str => apply(show, 1.5)
const fn given_each() -> str => apply(each, 1.5)
const fn relayed() -> str => relay(show, 1.5)
const fn selected() -> str => apply(op, 1.5)
fn lifted(x: f64) -> str => apply(show, x)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:34 type/format.specifier FMT-4",
            "m.hgl:13:39 type/format.specifier FMT-4",
            "m.hgl:14:36 type/format.specifier FMT-4",
            "m.hgl:15:37 type/format.specifier FMT-4",
            "m.hgl:16:35 type/format.specifier FMT-4",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17, FN-18, FMT-4: the default option of a function given as an argument
/// is checked in a pack-taking function it forwards the option to, though
/// nothing calls the function given. A good default is not reported, and one
/// that is called too is reported once.
#[test]
fn a_given_functions_default_option_reaches_a_pack_it_forwards_to() {
    let checked = module(
        "const fn fmt_pack<...As>(const p: str, xs: ...As) -> str => format(p, ...xs)
const fn show{const p: str = \"{:x}\"}(v: f64) -> str => fmt_pack(p, v)
const fn each<T>{const p: str = \"{:x}\"}(v: T) -> str => fmt_pack(p, v)
const fn good{const p: str = \"{:.1f}\"}(v: f64) -> str => fmt_pack(p, v)
const fn hold(f: const fn(f64) -> str) -> i64 => 1
const fn apply(f: const fn(f64) -> str, v: f64) -> str => f(v)
const fn held() -> i64 => hold(show)
const fn held_each() -> i64 => hold(each)
const fn applied() -> str => apply(show, 1.5)
const fn fits() -> i64 => hold(good)
const fn fits_applied() -> str => apply(good, 1.5)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:32 type/format.specifier FMT-4",
            "m.hgl:9:37 type/format.specifier FMT-4",
            "m.hgl:10:36 type/format.specifier FMT-4",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17, GEN-5, GEN-7 D2 (#1292): an operator given where none of its
/// candidates fits the function type has no candidate, in a plain body and in
/// one that relays its own type. What the `requires` settles is still taken,
/// and a function that does not fit is still a mismatch.
#[test]
fn an_operator_given_with_no_fitting_candidate_has_none() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
operator twice<T>(x: T) -> T
impl const fn twice(x: i64) -> i64 => x * 2
const fn apply<T>(x: T, f: const fn(T) -> T) -> T => f(x)
const fn fixed(x: i64, f: const fn(i64) -> i64) -> i64 => f(x)
const fn halved(x: f64) -> f64 => x / 2.0
const fn plain(x: str) -> str => apply(x, twice) #! operator/operator.no_candidate FN-17
const fn relay<T>(x: T) -> T => apply(x, twice) #! operator/operator.no_candidate FN-17
const fn listed<T>(x: T) -> T requires T in {i64, str} => apply(x, twice) #! operator/operator.no_candidate FN-17
const fn member<T>(x: T) -> T requires T in {i64} => apply(x, twice)
const fn stated<T>(x: T) -> T requires twice(T) -> T => apply(x, twice)
const fn used(x: i64) -> i64 => apply(x, twice) + member(x) + stated(x)
const fn ordinary(x: i64) -> i64 => fixed(x, halved) #! type/type.mismatch FN-17
"#,
    )]);
    for finding in &checked.findings {
        let given = if finding.rule == "FN-17" && finding.code.starts_with("operator/") {
            "twice"
        } else {
            "halved"
        };
        assert_eq!(finding.primary, given, "{}", checked.report);
    }
    assert!(
        checked
            .report
            .contains("no candidate of operator `twice` fits the function type"),
        "{}",
        checked.report
    );
}

/// FN-17, GEN-5: a bare operator that does not fit a candidate's function
/// type leaves that candidate out of the outer call, and is no report of its
/// own there.
#[test]
fn an_unfit_operator_argument_is_no_match_of_the_outer_call() {
    marked(&[(
        "m.hgl",
        r#"module m
operator twice<T>(x: T) -> T
impl const fn twice(x: i64) -> i64 => x * 2
operator pick<T>(f: const fn(T) -> T) -> i64
impl const fn pick(f: const fn(str) -> str) -> i64 => 1
operator pick_any<T>(f: const fn(T) -> T) -> i64
impl const fn pick_any(f: const fn(str) -> str) -> i64 => 1
impl const fn pick_any(f: const fn(i64) -> i64) -> i64 => 2
const fn none() -> i64 => pick(twice) #! operator/operator.no_candidate GEN-5
const fn one() -> i64 => pick_any(twice)
"#,
    )]);
}
