//! GEN-7: what only an instance decides is judged in it, and rejects at
//! the call outside every generic body that makes it (GEN-7p). The
//! entries are GEN-7's I3 and I8 to I11.

use crate::common;

use common::module;

/// Each finding of `text` as `line:column code`, the lines those of
/// `text` itself.
fn findings(text: &str) -> Vec<String> {
    let checked = module(text);
    checked
        .findings
        .iter()
        .map(|finding| {
            let at = finding.at.to_string();
            let mut parts = at.rsplitn(3, ':');
            let column = parts.next().unwrap();
            let line: usize = parts.next().unwrap().parse().unwrap();
            format!("{}:{column} {}", line - 1, finding.code)
        })
        .collect()
}

/// GEN-7 I9, TYPE-16: a `signal` has no delta. A read or a written
/// `delta<T>` rejects in the instance that binds T to one (#1276).
#[test]
fn a_delta_of_a_signal_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
fn written<T>(x: T) -> bool {
    when modified(x) {
        let change: delta<T> = delta_value(x)
        return true
    }
}
fn inferred<T>(x: T) -> bool {
    when modified(x) {
        let change = delta_value(x)
        return true
    }
}
fn relay<T>(x: T) -> bool => inferred(x)
fn count(n: i64) -> bool => written(n)
fn a(tick: signal) -> bool => written(tick)
fn b(tick: signal) -> bool => inferred(tick)
fn c(tick: signal) -> bool => relay(tick)
fn d(tick: signal? = null) -> bool => inferred(tick)
"
        ),
        [
            "15:31 shape/delta.unsupported_shape",
            "16:31 shape/delta.unsupported_shape",
            "17:31 shape/delta.unsupported_shape",
            "18:39 shape/delta.unsupported_shape",
        ]
    );
}

/// GEN-7 I10, GEN-10, GEN-14: `Pair<...Ts>` takes as many types as the
/// instance's pack has, wherever it is written (#1291).
#[test]
fn a_pack_of_another_length_than_the_struct_takes_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { n: i64
    a: A? = null
    b: B? = null }
const fn local<...Ts>(xs: tuple<...Ts>) -> bool {
    let p: Pair<...Ts>? = null
    return true
}
const fn mixed<...Ts>(xs: tuple<...Ts>) -> bool {
    let p: Pair<bool, ...Ts>? = null
    return true
}
const fn made<...Ts{1:2}>(xs: tuple<...Ts>) -> bool => Pair<...Ts>(n: 1).n == 1
const fn held<P>() -> bool => true
const fn given<...Ts>(xs: tuple<...Ts>) -> bool => held<list<Pair<...Ts>>>()
const fn relay<...Us>(xs: tuple<...Us>) -> bool => local(xs)
const GOOD: bool = local((1, 2)) && mixed((1,)) && made((1, 2)) && given((1, 2))
const A: bool = local((1,))
const B: bool = local((1, 2, 3))
const C: bool = mixed((1, 2))
const D: bool = made((1,))
const E: bool = given((1,))
const F: bool = relay((1,))
"
        ),
        [
            "17:17 type/generic.argument_count",
            "18:17 type/generic.argument_count",
            "19:17 type/generic.argument_count",
            "20:17 type/generic.argument_count",
            "21:17 type/generic.argument_count",
            "22:17 type/generic.argument_count",
        ]
    );
}

/// GEN-7 I11, TYPE-12: an instance that binds T to `signal` may give it
/// to an input, and make no other type of it: no entry, no field's type,
/// no written part and no local (#1329).
#[test]
fn a_signal_within_another_type_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
fn entry<T>(x: T, bid: f64) -> f64 => (x, bid)[1]
fn field<T>(x: T, bid: f64) -> f64 {
    let b = Box(value: x)
    return bid
}
fn typed<T>(x: T, bid: f64) -> f64 {
    let p: tuple<T, f64> = (x, bid)
    return bid
}
fn local<T>(x: T, bid: f64) -> f64 {
    let y: T = x
    return bid
}
fn whole<T>(x: T, bid: f64) -> f64 => bid
fn good(tick: signal, bid: f64) -> f64 => entry(bid, bid) + whole(tick, bid)
fn f1(tick: signal, bid: f64) -> f64 => entry(tick, bid)
fn f2(tick: signal, bid: f64) -> f64 => field(tick, bid)
fn f3(tick: signal, bid: f64) -> f64 => typed(tick, bid)
fn f4(tick: signal, bid: f64) -> f64 => local(tick, bid)
fn n1(bid: f64, tick: signal? = null) -> f64 => entry(tick, bid)
fn n2(bid: f64, tick: signal? = null) -> f64 => field(tick, bid)
fn n3(bid: f64, tick: signal? = null) -> f64 => typed(tick, bid)
fn n4(bid: f64, tick: signal? = null) -> f64 => local(tick, bid)
"
        ),
        [
            "17:41 type/signal.position",
            "18:41 type/signal.position",
            "19:41 type/signal.position",
            "20:41 type/signal.position",
            "21:49 type/signal.position",
            "22:49 type/signal.position",
            "23:49 type/signal.position",
            "24:49 type/signal.position",
        ]
    );
}

/// TYPE-12: a `signal` is no result, no part of another type and no const
/// value, so an instance whose signature gives it such a place rejects at
/// the call. A whole input is one, and so is an input of a function type
/// (FN-17) (#3113).
#[test]
fn a_signal_in_a_signature_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
fn on(t: signal) -> bool { when modified(t) { return true } }
fn silent<T>(x: T) -> T { when valid(x) { return } }
fn listed<T>(x: T) -> list<T> => []
fn option<T>(x: T, y: list<T>? = null) -> i64 => 1
fn configured<T>{y: list<T>? = null}(x: T) -> i64 => 1
fn fixed<T>(x: T, const y: T? = null) -> i64 => 1
fn whole<T>(x: T, y: T? = null) -> i64 => 1
fn applied<T>(x: T, given: fn(T) -> bool) -> bool => given(x)
fn relay<T>(x: T) -> i64 => option(x)
fn good(tick: signal, n: i64) -> bool => applied(tick, on) && whole(tick) > 0 && option(n) > 0
fn a(tick: signal) -> bool => on(silent(tick))
fn b(tick: signal) -> bool => on(listed(tick))
fn c(tick: signal) -> i64 => option(tick)
fn d(tick: signal) -> i64 => configured(tick)
fn e(tick: signal) -> i64 => fixed(tick)
fn f1(tick: signal? = null) -> i64 => option(tick)
fn g(tick: signal) -> i64 => relay(tick)
"
        ),
        [
            "11:34 type/signal.position",
            "12:34 type/signal.position",
            "13:30 type/signal.position",
            "14:30 type/signal.position",
            "15:30 type/type.not_ordinary",
            "16:39 type/signal.position",
            "17:30 type/signal.position",
        ]
    );
}

/// GEN-7 I11, GEN-10, TYPE-12: a type pack that holds a `signal` binds it as
/// a type parameter does, in the body and in the signature, and one fault is
/// told once for a call (ERR-9) (#3113).
#[test]
fn a_signal_in_a_type_pack_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
fn on(t: signal) -> bool { when modified(t) { return true } }
fn local<...Ts>(xs: ...Ts) -> f64 {
    let held: tuple<...Ts>? = null
    return 1.0
}
fn both<...Ts{1:*}>(xs: ...Ts) -> f64 {
    let held: tuple<...Ts>? = null
    let pair = (xs[0], 1.0)
    return pair[1]
}
fn result_<...Ts>(xs: ...Ts) -> tuple<...Ts>? => null
fn relay<...Ts>(xs: ...Ts) -> f64 => local(...xs)
fn whole<...Ts>(xs: ...Ts) -> f64 => 1.0
fn good(tick: signal, n: i64) -> f64 => whole(tick, n) + local(n, n) + both(n)
fn a(tick: signal) -> f64 => local(tick)
fn b(tick: signal, n: i64) -> f64 => local(n, tick)
fn c(tick: signal) -> f64 => both(tick)
fn d(tick: signal) -> bool => on(result_(tick))
fn e(tick: signal) -> f64 => relay(tick)
fn f1(tick: signal? = null) -> f64 => local(tick)
"
        ),
        [
            "15:30 type/signal.position",
            "16:38 type/signal.position",
            "17:30 type/signal.position",
            "18:34 type/type.not_ordinary",
            "19:30 type/signal.position",
            "20:39 type/signal.position",
        ]
    );
}

/// FN-16, TYPE-11, TYPE-12: a node cannot mark a signal input or a window
/// input or result as `ref`. GEN-7p, GEN-10, GEN-17: the outer call supplies
/// the type or the member selected by the key, even when only an inferred
/// pack passes the type on. Its entry can itself be a member of the
/// caller's pack (GEN-1a, GEN-17b, #3193).
#[test]
fn a_ref_mark_rejects_at_the_call_that_supplies_a_signal_or_window() {
    assert_eq!(
        findings(
            "\
fn mark<T>(ref x: T) -> i64 { when valid(x) { return 1 } }
fn optional<T>(x: T, ref y: T? = null) -> i64 { when valid(x) { return 1 } }
fn keyed<const K: i64, ...Ts>(ref x: Ts[K], xs: ...Ts) -> i64 { when valid(x) { return 1 } }
fn forward<T>(x: T) -> ref T { when valid(x) { return x } }
fn relay<T>(x: T) -> i64 => mark(x)
fn good(t: signal, w: rolling_window<f64, 3>, n: i64) -> i64 =>
    mark(n) + optional(n) + keyed<1>(n, t, n, w) + forward(n)
fn a(t: signal) -> i64 => mark(t)
fn b(t: signal) -> i64 => optional(t)
fn c(t: signal) -> i64 => keyed<0>(t, t, 1)
fn d(t: signal? = null) -> i64 => relay(t)
fn e(w: rolling_window<f64, 3>) -> i64 => mark(w)
fn f(w: rolling_window<f64, 3>) -> i64 => optional(w)
fn g(w: rolling_window<f64, 3>) -> i64 => keyed<1>(w, 1, w)
fn h(w: rolling_window<f64, 3>) -> f64 => forward(w)[0]
fn i(w: rolling_window<f64, 3>) -> i64 => relay(w)
fn relay_key<T>(x: T) -> i64 => keyed<0>(x, x)
fn good_key(n: i64) -> i64 => relay_key(n)
fn j(w: rolling_window<f64, 3>) -> i64 => relay_key(w)
fn relay_member<const K: i64, ...Us>(x: Us[K], ys: ...Us) -> i64 => keyed<0>(x, x)
fn good_member(n: i64) -> i64 => relay_member<0>(n, n)
fn k(w: rolling_window<f64, 3>) -> i64 => relay_member<0>(w, w)
fn mixed(w: rolling_window<f64, 3>, n: i64) -> i64 => relay_member<1>(n, w, n)
fn l(w: rolling_window<f64, 3>) -> i64 => relay_member<1>(w, 1, w)
"
        ),
        [
            "8:27 function-kind/ref.position",
            "9:27 function-kind/ref.position",
            "10:27 function-kind/ref.position",
            "11:35 function-kind/ref.position",
            "12:43 function-kind/ref.position",
            "13:43 function-kind/ref.position",
            "14:43 function-kind/ref.position",
            "15:43 function-kind/ref.position",
            "16:43 function-kind/ref.position",
            "19:43 function-kind/ref.position",
            "22:43 function-kind/ref.position",
            "24:43 function-kind/ref.position",
        ]
    );
}

/// GEN-10c: "An application that gives another number rejects", in a field
/// of a struct whose pack is given to it, at any depth, where the type is
/// written (#3113).
#[test]
fn a_struct_that_spreads_its_pack_counts_it_where_it_is_applied() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B> }
struct Duo<...Us> { both: Pair<...Us> }
struct Outer<...Ts> { pair: Pair<...Ts>? = null }
struct Deep<...Ts> { held: list<Duo<...Ts>> }
struct Wide<T> { held: Duo<T> }
struct Tail<...Ts, const n: i64> { pair: Pair<...Ts>
    sized: list<i64, n> }
struct Again<...Ts> { pair: Pair<...Ts>
    next: atomic<list<Again<...Ts>>> }
const fn good(a: Duo<i64, str>, b: Outer<i64, i64>, c: Deep<i64, str>) -> bool => true
const fn fine(a: Tail<i64, str, 3>, b: Again<i64, str>) -> bool => true
const fn a(x: Duo<i64>) -> i64 => 1
const fn b() -> Outer<i64>? => null
const fn c(x: list<Deep<i64>>) -> i64 => 1
const fn d(x: Wide<i64>) -> i64 => 1
const fn e(x: Tail<i64, 3>) -> i64 => 1
const fn f(x: Duo<i64, i64, i64>) -> i64 => 1
const fn g(x: Again<i64>) -> i64 => 1
const fn h() -> bool => Outer<i64>().pair == null
struct Holds { duo: Duo<i64> }
"
        ),
        [
            "12:15 type/generic.argument_count",
            "13:17 type/generic.argument_count",
            "14:15 type/generic.argument_count",
            "15:15 type/generic.argument_count",
            "16:15 type/generic.argument_count",
            "17:15 type/generic.argument_count",
            "18:15 type/generic.argument_count",
            "19:25 type/generic.argument_count",
            "20:21 type/generic.argument_count",
        ]
    );
}

/// GEN-10c: so in the signature of a function, and through the fields of a
/// struct a signature or a body applies (GEN-7 I10) (#3113).
#[test]
fn a_pack_spread_in_a_signature_is_counted_at_the_call() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B> }
struct Duo<...Us> { both: Pair<...Us>? = null }
struct Wide<T> { held: Duo<T>? = null }
const fn given<...Ts>(xs: tuple<...Ts>) -> Pair<...Ts>? => null
const fn taken<...Ts>(xs: tuple<...Ts>, p: Pair<...Ts>? = null) -> bool => true
const fn local<...Ts>(xs: tuple<...Ts>) -> bool {
    let p: Duo<...Ts>? = null
    return true
}
const fn made<...Ts>(xs: tuple<...Ts>) -> bool => Duo<...Ts>().both == null
const fn single<T>(x: T) -> bool {
    let p: Wide<T>? = null
    return true
}
const fn relay<...Ts>(xs: tuple<...Ts>) -> bool => taken(xs)
const GOOD: bool = given((1, 2)) == null && taken((1, 2)) && local((1, 2)) && made((1, 2))
const A: bool = given((1,)) == null
const B: bool = taken((1,))
const C: bool = local((1,))
const D: bool = made((1,))
const E: bool = single(1)
const F: bool = relay((1, 2, 3))
"
        ),
        [
            "17:17 type/generic.argument_count",
            "18:17 type/generic.argument_count",
            "19:17 type/generic.argument_count",
            "20:17 type/generic.argument_count",
            "21:17 type/generic.argument_count",
            "22:17 type/generic.argument_count",
        ]
    );
}

/// UNIT-8, GEN-10c, GEN-7 I10: a default that spreads a pack is counted for
/// the call or the construction that leaves it out, through a generic body
/// too, and not for one that gives it (#3113).
#[test]
fn a_pack_spread_in_a_default_is_counted_where_it_is_left_out() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B>? = null }
struct Duo<...Us> { both: Pair<...Us>? = null }
const fn unit<T>() -> i64 => 1
const fn named<...Ts>(xs: tuple<...Ts>, n: i64 = unit<Pair<...Ts>>()) -> i64 => n
const fn nested<...Ts>(xs: tuple<...Ts>, n: i64 = unit<list<Duo<...Ts>>>()) -> i64 => n
const fn configured<...Ts>{n: i64 = unit<Pair<...Ts>>()}(xs: tuple<...Ts>) -> i64 => n
const fn made<...Ts>(xs: tuple<...Ts>, n: bool = Duo<...Ts>().both == null) -> bool => n
struct Holds<...Ts> { xs: tuple<...Ts>
    n: i64 = unit<Pair<...Ts>>() }
const fn relay<...Ts>(xs: tuple<...Ts>) -> i64 => named(xs)
const GOOD: i64 = named((1, 2)) + nested((1, 2)) + configured((1, 2)) + relay((1, 2))
const FINE: bool = made((1, 2)) && Holds(xs: (1, 2)).n == 1 && made((1,), true)
const GIVEN: i64 = named((1,), 2) + nested((1,), 2) + configured{n: 2}((1,))
const FIELD: i64 = Holds(xs: (1,), n: 2).n
const A: i64 = named((1,))
const B: i64 = nested((1,))
const C: i64 = configured((1,))
const D: bool = made((1,))
const E: i64 = Holds(xs: (1,)).n
const F: i64 = relay((1, 2, 3))
"
        ),
        [
            "15:16 type/generic.argument_count",
            "16:16 type/generic.argument_count",
            "17:16 type/generic.argument_count",
            "18:17 type/generic.argument_count",
            "19:16 type/generic.argument_count",
            "20:16 type/generic.argument_count",
        ]
    );
}

/// CTRL-16, UNIT-8, GEN-10c: an arm of a default that a pack's key leaves out
/// is no part of it, so what it spreads is not counted (#3113).
#[test]
fn a_pack_spread_in_an_arm_of_a_default_is_counted_where_it_is_selected() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B>? = null }
const SECOND: i64 = 1
const fn unit<T>() -> i64 => 1
const fn chosen<...Ts>(xs: tuple<...Ts>, n: i64 = if SECOND in arg_keys(Ts) { unit<Pair<...Ts>>() } else { 0 }) -> i64 => n
const GOOD: i64 = chosen((1,)) + chosen((1, 2))
const A: i64 = chosen((1, 2, 3))
"
        ),
        ["6:16 type/generic.argument_count"]
    );
}

/// CTRL-12, EXPR-17, UNIT-8, GEN-10c: what a loop in a field's default is over
/// is read before any pass, and its body in each ordinary pass, so a pack
/// spread in either is counted, with a local in a range's bound too. A loop
/// known to have no pass composes no body (#3113).
#[test]
fn a_pack_spread_in_a_loop_of_a_fields_default_is_counted() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B>? = null }
const fn unit<T>() -> i64 => 1
const fn items<T>() -> list<i64> => [1, 2]
struct Over<...Ts> { xs: tuple<...Ts>
    n: list<i64> = [for i in items<Pair<...Ts>>(): i] }
struct Entry<...Ts> { xs: tuple<...Ts>
    n: list<i64> = [for i in [1, 2]: i + unit<Pair<...Ts>>()] }
struct Stepped<...Ts> { xs: tuple<...Ts>
    n: i64 = {
        var total = 0
        for i in items<Pair<...Ts>>() { total += i }
        total
    } }
struct Body<...Ts> { xs: tuple<...Ts>
    n: i64 = {
        var total = 0
        for i in items<i64>() { total += unit<Pair<...Ts>>() }
        total
    } }
struct Never<...Ts> { xs: tuple<...Ts>
    n: list<i64> = [for i in 0..<0: i + unit<Pair<...Ts>>()] }
const NONE: i64 = 0
struct Skipped<...Ts> { xs: tuple<...Ts>
    n: i64 = {
        var total = 0
        for i in 0..<NONE { total += unit<Pair<...Ts>>() }
        total
    } }
struct Bounded<...Ts> { xs: tuple<...Ts>
    n: i64 = {
        let end = 2
        var total = 0
        for i in 0..<end { total += unit<Pair<...Ts>>() }
        total
    } }
const fn good() -> i64 => Over(xs: (1, 2)).n[0] + Entry(xs: (1, 2)).n[0] + Stepped(xs: (1, 2)).n + Body(xs: (1, 2)).n + Bounded(xs: (1, 2)).n
const fn given() -> i64 => Over(xs: (1,), n: [2]).n[0] + Body(xs: (1,), n: 2).n
const fn no_pass() -> list<i64> => Never(xs: (1,)).n
const fn no_step() -> i64 => Skipped(xs: (1,)).n
const fn a() -> list<i64> => Over(xs: (1,)).n
const fn b() -> list<i64> => Entry(xs: (1,)).n
const fn c() -> i64 => Stepped(xs: (1,)).n
const fn d() -> i64 => Body(xs: (1,)).n
const fn e() -> i64 => Bounded(xs: (1,)).n
"
        ),
        [
            "40:30 type/generic.argument_count",
            "41:30 type/generic.argument_count",
            "42:24 type/generic.argument_count",
            "43:24 type/generic.argument_count",
            "44:24 type/generic.argument_count",
        ]
    );
}

/// UNIT-8, TYPE-12, GEN-7 I11: a default that puts a `signal` within another
/// type rejects the call that leaves it out, and not one that gives it
/// (#3113).
#[test]
fn a_signal_in_a_default_rejects_where_it_is_left_out() {
    assert_eq!(
        findings(
            "\
const fn unit<T>() -> i64 => 1
fn held<T>(x: T, const n: i64 = unit<list<T>>()) -> i64 => 1
fn packed<...Ts>{n: i64 = unit<tuple<...Ts>>()}(xs: ...Ts) -> i64 => 1
fn relay<T>(x: T) -> i64 => held(x)
fn good(n: i64) -> i64 => held(n) + packed(n) + relay(n)
fn given(tick: signal) -> i64 => held(tick, 2) + packed{n: 2}(tick)
fn a(tick: signal) -> i64 => held(tick)
fn b(tick: signal) -> i64 => packed(tick)
fn c(tick: signal) -> i64 => relay(tick)
"
        ),
        [
            "7:30 type/signal.position",
            "8:30 type/signal.position",
            "9:30 type/signal.position",
        ]
    );
}

/// FN-1, TYPE-12: a value function takes no `signal`, though its body never
/// reads the input (#3113).
#[test]
fn a_signal_given_to_a_value_function_that_ignores_it_rejects() {
    assert_eq!(
        findings(
            "\
const fn ignore<T>(x: T) -> i64 => 1
fn good(n: i64) -> bool => ignore(n) > 0
fn a(tick: signal) -> bool => ignore(tick) > 0
"
        ),
        ["3:31 type/type.not_ordinary"]
    );
}

/// GEN-10c, GEN-7 I10: a pack that holds nothing gives no arguments, which
/// is a number like another: in a body, in a signature, through a field, and
/// where a struct whose only parameter is a pack is named bare (#3113).
#[test]
fn a_struct_given_an_empty_pack_is_counted() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B> }
struct Duo<...Us> { both: Pair<...Us>? = null }
struct Any<...Us> { held: tuple<...Us>? = null }
struct Plain { duo: Any? = null }
struct Cells<...Us> { cells: tuple<...Us>
    both: Pair<...Us>? = null }
const fn local<...Ts>(xs: tuple<...Ts>) -> bool {
    let p: Pair<...Ts>? = null
    return true
}
const fn given<...Ts>(xs: tuple<...Ts>) -> Pair<...Ts>? => null
const fn deep<...Ts>(xs: tuple<...Ts>) -> bool {
    let p: Duo<...Ts>? = null
    return true
}
const fn empty<...Ts>(xs: tuple<...Ts>) -> bool {
    let p: Any<...Ts>? = null
    return true
}
const GOOD: bool = local((1, 2)) && deep((1, 2)) && empty(()) && bare().held == null
const fn bare() -> Any => Any()
const fn good(x: Any, y: Plain) -> bool => given((1, 2)) == null
const A: bool = local(())
const B: bool = given(()) == null
const C: bool = deep(())
const fn d(x: Duo) -> i64 => 1
const fn e() -> bool => Cells(cells: ()).both == null
const fn g() -> Duo => Duo()
const fn f(x: list<Duo>) -> i64 => 1
"
        ),
        [
            "23:17 type/generic.argument_count",
            "24:17 type/generic.argument_count",
            "25:17 type/generic.argument_count",
            "26:15 type/generic.argument_count",
            "27:25 type/generic.argument_count",
            "28:17 type/generic.argument_count",
            "28:24 type/generic.argument_count",
            "29:15 type/generic.argument_count",
        ]
    );
}

/// GEN-17, GEN-7 I11, TYPE-12: a pack's member whose key is a generic value
/// parameter is the member the instance's key names (#3113).
#[test]
fn a_signal_a_generic_key_names_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
fn on(t: signal) -> bool { when modified(t) { return true } }
fn pick<const K: i64, ...Ts>{y: list<Ts[K]>? = null}(xs: ...Ts) -> i64 => 1
fn result_<const K: i64, ...Ts>(xs: ...Ts) -> Ts[K] { when valid(xs[0]) { return } }
fn named<const K: str, ...Fs>{y: list<Fs[K]>? = null}(xs: ...{Fs}) -> i64 => 1
fn whole<const K: i64, ...Ts>{y: Ts[K]? = null}(xs: ...Ts) -> i64 => 1
fn relay<const K: i64, ...Ts>(xs: ...Ts) -> i64 => pick<K>(...xs)
fn good(tick: signal) -> i64 => pick<1>(tick, 1) + whole<0>(tick, 1) + relay<1>(tick, 1)
fn fine(tick: signal) -> i64 => named<\"b\">(a: tick, b: 1)
fn also(tick: signal) -> bool => on(result_<1>(tick, 1))
fn a(tick: signal) -> i64 => pick<0>(tick, 1)
fn b(tick: signal) -> bool => on(result_<0>(tick, 1))
fn c(tick: signal) -> i64 => named<\"a\">(a: tick, b: 1)
fn d(tick: signal) -> i64 => relay<0>(tick, 1)
"
        ),
        [
            "10:30 type/signal.position",
            "11:34 type/signal.position",
            "12:30 type/signal.position",
            "13:30 type/signal.position",
        ]
    );
}

/// ERR-9: an application already refused, for how many arguments it gives
/// or for one that is no type, is not judged by its fields (#3113).
#[test]
fn a_refused_application_is_not_judged_by_its_fields() {
    assert_eq!(
        findings(
            "\
struct Pair<A, B> { both: tuple<A, B> }
struct Many<...Us{2:*}> { both: Pair<...Us> }
struct Duo<...Us> { both: Pair<...Us> }
const fn a(x: Many<i64>) -> i64 => 1
const fn b(x: Duo<1, 2>) -> i64 => 1
"
        ),
        [
            "4:15 type/generic.argument_count",
            "5:19 type/generic.argument_kind",
            "5:22 type/generic.argument_kind",
        ]
    );
}

/// GEN-7 I9: a member read of a parameter `requires S in struct` is read
/// in each instance, as `getattr_(p, "x")` is (#1452).
#[test]
fn a_member_an_instances_struct_lacks_rejects_at_the_call() {
    assert_eq!(
        findings(
            "\
struct Point { x: f64 }
struct Flat { z: f64 }
const fn by_member<S>(p: S) -> f64 requires S in struct => p.x
const fn fine(p: Point) -> f64 => by_member(p)
const fn missing(f: Flat) -> f64 => by_member(f)
"
        ),
        ["5:37 name/member.unknown"]
    );
}

/// The declarations the instances of I3 use: `chosen` is an `i64?` only
/// once the temporal candidate of `predicate` is selected.
const SELECTED: &str = "\
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
operator plus<T>(a: T, b: T) -> T properties<i64> { associative }
impl const fn plus(a: i64, b: i64) -> i64 => a + b
";

/// GEN-7 I3, GEN-3, GEN-18: a call whose argument's type the instance's
/// selection settles is held to the callee's `requires` there (#2765).
#[test]
fn a_selected_argument_is_held_to_the_callees_requires_in_the_instance() {
    let found = findings(&format!(
        "{SELECTED}\
const fn only<U>(v: U) -> U requires U in {{str, bool}} => v
const fn law<U>(f: const fn(U, U) -> U, v: U) -> U requires commutative(f) => v
const fn good<U>(v: U) -> U requires U in {{i64, bool}} => v
fn refused<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ 1 }}
    let kept: i64 = only(chosen)
    return kept
}}
fn unlawful<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ 1 }}
    return law(plus, chosen)
}}
fn taken<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ 1 }}
    return good(chosen)
}}
fn a() -> i64 => refused(3)
fn b() -> i64 => unlawful(3)
fn c() -> i64 => taken(3)
"
    ));
    assert_eq!(
        found,
        [
            "22:18 constraint/requires.unmet",
            "23:18 constraint/requires.unmet"
        ]
    );
}

/// GEN-7 D2, GEN-3d: a membership whose `strip_null(U)` nothing resolves
/// leaves open what T may be, so it proves nothing of a callee's
/// `requires`; one written out in full does (#2770).
#[test]
fn an_unresolved_strip_null_in_a_membership_proves_no_requires() {
    assert_eq!(
        findings(
            "\
const fn inner<T>(x: T) -> i64 requires T == f64 => 1
const fn open<T, U>(x: T, u: U) -> i64
    requires T in {i64, f64} && T in {strip_null(U), f64} => inner(x)
const fn told<T, U>(x: T, u: U) -> i64
    requires T in {i64, f64} && T in {f64, str} => inner(x)
"
        ),
        ["3:62 constraint/requires.unmet"]
    );
}

/// EXPR-5, GEN-13a, GEN-7 D1: a value parameter passed on to a marked
/// slot fits it by its mark, size and generic arguments included, or by
/// every type its `requires` states, whatever the callee's `requires`
/// says; in a call, a function reference, a signature and a field
/// (#1699).
#[test]
fn a_forwarded_value_parameter_fits_its_slot_where_it_is_declared() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
struct Only<const M: i64> { x: i64 }
const fn take<const M: i64>() -> i64 => M + 1
const fn two<const M: list<i64, 2>>() -> i64 => M[1]
const fn boxed<const M: Box<i64>>() -> bool => true
const fn asked<const M: i64, Q>() -> bool requires Q == i64 => true
const fn given(f: const fn() -> i64) -> i64 => f()
const fn listed<N>() -> i64 requires type(N) in {i64, str} => take<N>()
const fn open<const N: list<i64>>() -> i64 => two<N>()
const fn other<const N: Box<str>>() -> bool => boxed<N>()
const fn asks<N, Q>() -> bool requires Q == i64 && type(N) == str => asked<N, Q>()
const fn reference<N>() -> i64 requires type(N) == str => given(take<N>)
const fn written<N>(x: Only<N>) -> bool requires type(N) == str => true
struct Outer<N> requires type(N) == str { inner: Only<N> }
const fn marked<const N: str>() -> i64 => take<N>()
const fn bare<N>() -> i64 => take<N>()
"
        ),
        [
            "8:68 type/type.mismatch",
            "9:51 type/type.mismatch",
            "10:54 type/type.mismatch",
            "11:76 type/type.mismatch",
            "12:70 type/type.mismatch",
            "13:29 type/type.mismatch",
            "14:55 type/type.mismatch",
            "15:48 type/type.mismatch",
            "16:35 type/generic.argument_kind",
        ]
    );
}

/// EXPR-5, GEN-13a: a forwarded value parameter whose type is the slot's,
/// or its payload's, is accepted; so is a sized list where any size is
/// taken (TYPE-10), and one whose size the call gives.
#[test]
fn a_forwarded_value_parameter_that_fits_is_accepted() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
struct Only<const M: i64> { x: i64 }
const fn take<const M: i64>() -> i64 => M + 1
const fn perhaps<const M: i64?>() -> i64 => 1
const fn anysize<const M: list<i64>>() -> i64 => 1
const fn sized<const K: i64, const M: list<i64, K>>() -> i64 => 1
const fn boxed<const M: Box<i64>>() -> bool => true
const fn a<const N: i64>() -> i64 => take<N>() + perhaps<N>()
const fn b<N>() -> i64 requires type(N) == i64 => take<N>() + perhaps<N>()
const fn c<const N: list<i64, 2>>() -> i64 => anysize<N>() + sized<2, N>()
const fn d<const K: i64, const N: list<i64, K>>() -> i64 => sized<K, N>()
const fn e<const N: Box<i64>>() -> bool => boxed<N>()
struct Outer<N> requires type(N) == i64 { inner: Only<N> }
"
        ),
        [] as [&str; 0]
    );
}

/// GEN-10, GEN-13a, EXPR-5: a forwarded value fits the slot after its
/// pack expands, whether the call writes the pack or infers it.
#[test]
fn a_forwarded_value_parameter_fits_a_slot_that_spreads_a_pack() {
    assert_eq!(
        findings(
            "\
struct Many<...Ts> { items: tuple<...Ts> }
const fn take<const M: tuple<...Ts>, ...Ts>(xs: tuple<...Ts>) -> bool => true
const fn many<const M: Many<...Ts>, ...Ts>(xs: tuple<...Ts>) -> bool => true
const fn a<const N: tuple<i64, str>>() -> bool => take<N, i64, str>((1, \"a\"))
const fn b<const N: tuple<i64, str>>() -> bool => take<N>((1, \"a\"))
const fn c<const N: Many<i64, str>>() -> bool => many<N, i64, str>((1, \"a\"))
const fn d<const N: Many<i64, str>>() -> bool => many<N>((1, \"a\"))
const fn empty<const N: tuple<>>() -> bool => take<N>(())
const fn wrong_tuple<const N: tuple<str, i64>>() -> bool => take<N, i64, str>((1, \"a\"))
const fn wrong_struct<const N: Many<str, i64>>() -> bool => many<N>((1, \"a\"))
"
        ),
        ["9:66 type/type.mismatch", "10:66 type/type.mismatch"]
    );
}

/// GEN-10, GEN-13a, EXPR-5: a caller's pack may be open while the
/// fixed positions of its forwarded constant already agree or disagree.
#[test]
fn a_forwarded_tuple_value_is_checked_at_fixed_pack_positions() {
    let checked = findings(
        "\
const fn take<const M: tuple<i64, ...Ps>, ...Ps>(tag: tuple<...Ps>) -> bool => true
const fn good<const N: tuple<i64, ...Us>, ...Us>(tag: tuple<...Us>) -> bool => take<N, ...Us>(tag)
const fn bad<const N: tuple<str, ...Us>, ...Us>(tag: tuple<...Us>) -> bool => take<N, ...Us>(tag)
const fn short<const N: tuple<...Us>, ...Us>(tag: tuple<...Us>) -> bool => take<N, ...Us>(tag)
const fn scalar<const N: str, ...Us>(tag: tuple<...Us>) -> bool => take<N>(tag)
const MATCHING: tuple<i64, str> = (1, \"x\")
const SAVED: tuple<str, str> = (\"a\", \"x\")
const fn matching<...Us{1}>(tag: tuple<...Us>) -> bool => take<MATCHING, ...Us>(tag)
const fn mismatched<...Us{1}>(tag: tuple<...Us>) -> bool => take<SAVED, ...Us>(tag)
",
    );
    assert_eq!(checked.len(), 4, "{checked:?}");
    for (diagnostic, line) in checked.iter().zip([3, 4, 5, 9]) {
        assert!(
            diagnostic.starts_with(&format!("{line}:"))
                && diagnostic.ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-7, GEN-8, GEN-10, GEN-13a, EXPR-5: these declarations have no
/// callers. Only the positions taken by an open splice can wait.
#[test]
fn open_packs_do_not_hide_wrong_constant_arguments() {
    let checked = findings(
        r#"struct Many<...Ts> { items: tuple<...Ts> }
struct Other { x: i64 }
const fn many<const M: Many<...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn head<const M: Many<i64, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn take<const M: tuple<i64, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn scalar<const N: i64, ...Us>(xs: tuple<...Us>) -> bool => many<N>(xs)
const fn other<const N: Other, ...Us>(xs: tuple<...Us>) -> bool => many<N, ...Us>(xs)
const fn prefix<const N: Many<str, ...Us>, ...Us>(xs: tuple<...Us>) -> bool => head<N, ...Us>(xs)
const fn nested<const N: tuple<list<tuple<...Us>>, ...Us>, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
const fn literal<...Us>(xs: tuple<...Us>) -> bool => take<"wrong", ...Us>(xs)
const fn pair<...Us{1}>(xs: tuple<...Us>) -> bool => take<("wrong", "x"), ...Us>(xs)
const fn expression<...Us>(xs: tuple<...Us>) -> bool => take<(1 + 2), ...Us>(xs)
const fn good<const N: Many<i64, ...Us>, ...Us>(xs: tuple<...Us>) -> bool => head<N, ...Us>(xs)
const fn possible<const N: Many<i64, str>, ...Us>(xs: tuple<...Us>) -> bool => many<N, ...Us>(xs)
"#,
    );
    assert_eq!(checked.len(), 7, "{checked:?}");
    for (diagnostic, line) in checked.iter().zip(6..=12) {
        assert!(
            diagnostic.starts_with(&format!("{line}:"))
                && diagnostic.ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-7, GEN-10, GEN-13a, TYPE-3, TYPE-10: an existing aggregate
/// keeps its fixed arguments, extents and element types beside a splice.
#[test]
fn forwarded_pack_values_keep_fixed_aggregate_parts() {
    for (given, wanted) in [
        ("Slot<1, ...Us>", "Slot<2, ...Ps>"),
        ("Many<i64, ...Us>", "Many<i64?, ...Ps>"),
        ("list<tuple<...Us>, 2>", "list<tuple<...Ps>, 3>"),
        ("list<tuple<...Us>>", "list<tuple<...Ps>, 3>"),
        ("set<tuple<str, ...Us>>", "set<tuple<i64, ...Ps>>"),
        ("set<list<tuple<...Us>, 2>>", "set<list<tuple<...Ps>>>"),
        (
            "dict<str, list<tuple<...Us>, 2>>",
            "dict<str, list<tuple<...Ps>>>",
        ),
        ("Many<list<i64, 2>, ...Us>", "Many<list<i64>, ...Ps>"),
        (
            "set<tuple<list<i64, 2>, ...Us>>",
            "set<tuple<list<i64>, ...Ps>>",
        ),
        (
            "dict<str, tuple<str, ...Us>>",
            "dict<str, tuple<i64, ...Ps>>",
        ),
    ] {
        let checked = findings(&format!(
            "struct Slot<const K: i64, ...Ts> {{ items: tuple<...Ts> }}
struct Many<...Ts> {{ items: tuple<...Ts> }}
const fn take<const M: {wanted}, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const N: {given}, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
"
        ));
        assert_eq!(checked.len(), 1, "{given}: {checked:?}");
        assert!(
            checked[0].starts_with("4:") && checked[0].ends_with(" type/type.mismatch"),
            "{given}: {checked:?}"
        );
    }
}

/// TYPE-10, GEN-10: a whole fixed list can fill a growing list slot
/// even when the elements contain an open pack.
#[test]
fn a_forwarded_whole_list_can_drop_its_extent() {
    let checked = module(
        "const fn take<const M: list<tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const N: list<tuple<...Us>, 2>, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// EXPR-5: a mismatch at the whole tuple describes both whole types.
#[test]
fn a_pack_literal_mismatch_describes_the_whole_argument() {
    let checked = module(
        r#"const fn take<const M: tuple<i64, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<...Us{1}>(xs: tuple<...Us>) -> bool => take<("wrong", "x"), ...Us>(xs)
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let message = &checked.findings[0].message;
    assert!(
        message.contains("`tuple<str, str>`") && message.contains("parameter `M` is `tuple<i64,"),
        "{message}"
    );
}

/// TYPE-1, TYPE-7: an enum is a stable key with an implied spelling.
/// EXPR-5, EXPR-9, GEN-10: fitting the keys can reveal a duplicate
/// while the caller's pack still determines the dictionary values.
#[test]
fn dictionary_keys_are_compared_after_fitting_beside_an_open_pack() {
    let checked = module(
        r#"enum Key { a, b }
const fn take<const M: dict<Key, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn good<...Us{1}>(xs: tuple<...Us>) -> bool => take(xs, M: {.a: ("x",), Key.b: ("y",)})
const fn bad<...Us{1}>(xs: tuple<...Us>) -> bool => take(xs, M: {.a: ("x",), Key.a: ("y",)})
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let duplicate = &checked.findings[0];
    assert_eq!(duplicate.code, "type/dict.duplicate_key");
    assert_eq!(duplicate.primary, "Key.a");
    assert!(duplicate.at.starts_with("m.hgl:5:"), "{}", checked.report);
}

/// GEN-7, GEN-10, GEN-13a, EXPR-9: a fixed dictionary destination
/// checks the arguments of both open and concrete struct keys.
#[test]
fn open_dictionary_keys_are_checked_against_fixed_destinations() {
    let checked = findings(
        "struct Many<...Ts> { items: tuple<...Ts> }
const fn take<const M: dict<tuple<i64, str>, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const K: tuple<...Us>, ...Us{2}>(xs: tuple<...Us>) -> bool => take(xs, M: {K: K})
const fn many<const M: dict<Many<i64, str>, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn bad<const K: Many<str, ...Us>, ...Us{1}>(xs: tuple<...Us>) -> bool => many(xs, M: {K: (1,)})
const fn concrete<const K: Many<str, str>, ...Us{1}>(xs: tuple<...Us>) -> bool => many(xs, M: {K: (1,)})
const fn good<const K: Many<i64, str>, ...Us{1}>(xs: tuple<...Us>) -> bool => many(xs, M: {K: (1,)})
",
    );
    assert_eq!(checked.len(), 2, "{checked:?}");
    for (diagnostic, line) in checked.iter().zip([5, 6]) {
        assert!(
            diagnostic.starts_with(&format!("{line}:"))
                && diagnostic.ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-8, ERR-9: a bare generic key must not hide evaluation failure
/// or cause a second diagnostic when the open pack is checked.
#[test]
fn a_dependent_dictionary_reports_failed_entries_once() {
    let checked = findings(
        "const fn take<const M: dict<i64, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const K: i64, ...Us{1}>(xs: tuple<...Us>) -> bool => take(xs, M: {K: (1 // 0,)})
",
    );
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert!(
        checked[0].starts_with("2:") && checked[0].ends_with(" type/constant.failure"),
        "{checked:?}"
    );
}

/// TYPE-1, TYPE-7, EXPR-9: a key waiting on a pack leaves the other keys
/// subject to the same duplicate check after conversion.
#[test]
fn an_open_dictionary_key_does_not_hide_settled_duplicates() {
    let checked = module(
        "enum Key { a, b }
const fn take<const M: dict<tuple<Key>, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const K: tuple<...Us>, ...Us{1}>(xs: tuple<...Us>) -> bool => take(xs, M: {(.a,): K, K: K, (Key.a,): K})
",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/dict.duplicate_key");
    assert_eq!(checked.findings[0].primary, "(Key.a,)");
}

/// GEN-10, EXPR-5, TYPE-7, TYPE-10, TYPE-14: keep each literal entry
/// until its own destination is known, including through list brackets.
#[test]
fn known_literal_positions_receive_their_context_beside_a_splice() {
    let checked = findings(
        r#"enum Color { red, green }
struct Many<...Ts> { items: tuple<...Ts> }
const fn rows<const M: list<tuple<f64, ...Ps>, 1>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn paint<const M: tuple<Color, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn take<const M: tuple<Many<...Ps>, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn good<...Us{1}>(xs: tuple<...Us>) -> bool => rows(xs, M: [(1, "x")])
const fn short<...Us{1}>(xs: tuple<...Us>) -> bool => rows(xs, M: [])
const fn long<...Us{1}>(xs: tuple<...Us>) -> bool => rows(xs, M: [(1, "x"), (2, "y")])
const fn absent<...Us{1}>(xs: tuple<...Us>) -> bool => take<(null, "x"), ...Us>(xs)
const fn bad<...Us{1}>(xs: tuple<...Us>) -> bool => paint<(.missing, "x"), ...Us>(xs)
const fn valid_color<...Us{1}>(xs: tuple<...Us>) -> bool => paint<(.red, "x"), ...Us>(xs)
"#,
    );
    assert_eq!(checked.len(), 4, "{checked:?}");
    for (diagnostic, line) in checked.iter().zip(7..=10) {
        let code = if line == 10 {
            "name/member.unknown"
        } else {
            "type/type.mismatch"
        };
        assert!(
            diagnostic.starts_with(&format!("{line}:")) && diagnostic.ends_with(code),
            "{checked:?}"
        );
    }
}

/// GEN-10: matching singleton wrappers must not multiply the work
/// of comparing the innermost open pack at each level.
#[test]
fn nested_singleton_tuples_compare_the_forwarded_pack_once() {
    let nested = |pack| format!("{}tuple<...{pack}>{}", "tuple<".repeat(15), ">".repeat(15));
    let checked = findings(&format!(
        "const fn take<const M: {}, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const N: {}, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
",
        nested("Ps"),
        nested("Us")
    ));
    assert!(checked.is_empty(), "{checked:?}");
}

/// GEN-8, ERR-9: even before the tuple pack settles, a named argument
/// must be constant and evaluate successfully. Report each fault once.
#[test]
fn named_constants_are_checked_before_pack_instantiation() {
    let checked = findings(
        "const fn take<const M: tuple<i64, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn local<...Us>(xs: tuple<...Us>) -> bool => take(xs, M: xs)
const fn fails<...Us>(xs: tuple<...Us>) -> bool => take(xs, M: 1 // 0)
",
    );
    assert_eq!(checked.len(), 2, "{checked:?}");
    assert!(
        checked[0].ends_with(" type/generic.argument_constant"),
        "{checked:?}"
    );
    assert!(
        checked[1].ends_with(" type/constant.failure"),
        "{checked:?}"
    );
}

/// GEN-10, EXPR-5: two occurrences of a pack have the same width as
/// one only where the pack can be empty.
#[test]
fn forwarded_tuple_widths_count_repeated_splices_of_the_same_pack() {
    let checked = findings(
        "\
const fn take<const M: tuple<...Ps>, ...Ps>(tag: tuple<...Ps>) -> bool => true
const fn nonempty<const N: tuple<...Us, ...Us>, ...Us{1:*}>(tag: tuple<...Us>) -> bool => take<N, ...Us>(tag)
const fn may_be_empty<const N: tuple<...Us, ...Us>, ...Us>(tag: tuple<...Us>) -> bool => take<N, ...Us>(tag)
const fn take_one<const M: tuple<i64, ...Ps>, ...Ps>(tag: tuple<...Ps>) -> bool => true
const fn odd_width<const N: tuple<...Us, ...Us, ...Us>, ...Us>(tag: tuple<...Us>) -> bool => take_one<N, ...Us>(tag)
",
    );
    assert_eq!(checked.len(), 2, "{checked:?}");
    for (diagnostic, line) in checked.iter().zip([2, 5]) {
        assert!(
            diagnostic.starts_with(&format!("{line}:"))
                && diagnostic.ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-10, TYPE-10: where prefixes meet suffixes, a fixed list fits
/// a growing slot. The opposite conversion fails at every possible length.
#[test]
fn crossing_pack_positions_keep_the_list_conversion_direction() {
    for (given, wanted) in [
        ("...Us, G, G", "W, W, ...Ps"),
        ("G, G, ...Us", "...Ps, W, W"),
    ] {
        let lists = |pattern: &str, slot: char, pack: &str, size: &str| {
            pattern.replace(slot, &format!("list<tuple<...{pack}>{size}>"))
        };
        let checked = findings(&format!(
            "const fn fixed<const M: tuple<{}>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn growing<const M: tuple<{}>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn bad<const N: tuple<{}>, ...Us{{0:1}}>(xs: tuple<...Us>) -> bool => fixed<N, ...Us>(xs)
const fn good<const N: tuple<{}>, ...Us{{0:1}}>(xs: tuple<...Us>) -> bool => growing<N, ...Us>(xs)
",
            lists(wanted, 'W', "Ps", ", 2"),
            lists(wanted, 'W', "Ps", ""),
            lists(given, 'G', "Us", ""),
            lists(given, 'G', "Us", ", 2"),
        ));
        assert_eq!(checked.len(), 1, "{checked:?}");
        assert!(
            checked[0].starts_with("3:") && checked[0].ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-7, GEN-10: every use of Us in one constant must have one
/// width, whether the constant is forwarded or written as a literal.
#[test]
fn sibling_tuples_share_the_required_pack_width() {
    let checked = findings(
        r#"const fn take<const M: tuple<tuple<...Ps>, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn bad<const N: tuple<tuple<i64>, tuple<i64, str>>, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
const fn literal<...Us>(xs: tuple<...Us>) -> bool => take<((1, "x"), (1,)), ...Us>(xs)
const fn good<const N: tuple<tuple<i64>, tuple<i64>>, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
const fn matching<...Us>(xs: tuple<...Us>) -> bool => take<((1,), (2,)), ...Us>(xs)
"#,
    );
    assert_eq!(checked.len(), 2, "{checked:?}");
    for (diagnostic, line) in checked.iter().zip([2, 3]) {
        assert!(
            diagnostic.starts_with(&format!("{line}:"))
                && diagnostic.ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-7, GEN-10: the nested tuple meets the first slot only at
/// width zero. It cannot independently choose width one to fit.
#[test]
fn a_crossing_fixes_the_width_inside_its_nested_tuple() {
    let checked = findings(
        "const fn take<const M: tuple<tuple<...Ps>, i64, ...Ps>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn bad<const N: tuple<...Us, tuple<i64>, i64>, ...Us{0:1}>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
const fn good<const N: tuple<...Us, tuple<>, i64>, ...Us{0:1}>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
",
    );
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert!(
        checked[0].starts_with("2:") && checked[0].ends_with(" type/type.mismatch"),
        "{checked:?}"
    );
}

/// GEN-7, GEN-10: the short sibling excludes width zero and the long
/// one excludes width one, even though their total lengths differ.
#[test]
fn sibling_crossings_exclude_pack_widths_in_either_order() {
    let short = ("tuple<...Us, str>", "tuple<i64, ...Ps>");
    let long = ("tuple<...Us, i64, str>", "tuple<i64, str, ...Ps>");
    for ((a, x), (b, y)) in [(short, long), (long, short)] {
        let checked = findings(&format!(
            "const fn take<const M: tuple<{x}, {y}>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn relay<const N: tuple<{a}, {b}>, ...Us{{0:1}}>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
",
        ));
        assert_eq!(checked.len(), 1, "{checked:?}");
        assert!(
            checked[0].starts_with("2:") && checked[0].ends_with(" type/type.mismatch"),
            "{checked:?}"
        );
    }
}

/// GEN-10: the crossing rules out only the interior width one.
/// The second sibling requires that width or a surviving endpoint.
#[test]
fn a_later_tuple_cannot_require_an_excluded_interior_width() {
    let checked = findings(
        "const fn take<const M: tuple<tuple<i64, str, ...Ps>, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn bad<const N: tuple<tuple<...Us, i64, str>, tuple<i64>>, ...Us{0:2}>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
const fn good<const N: tuple<tuple<...Us, i64, str>, tuple<i64, str>>, ...Us{0:2}>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
",
    );
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert!(
        checked[0].starts_with("2:") && checked[0].ends_with(" type/type.mismatch"),
        "{checked:?}"
    );
}

/// GEN-10: the second tuple fixes whether opposite ends of the first
/// meet. Its empty pack makes str and i64 occupy the same position.
#[test]
fn later_siblings_can_force_a_crossing_in_an_earlier_tuple() {
    let checked = findings(
        "const fn take<const M: tuple<tuple<i64, ...Ps>, tuple<...Ps>>, ...Ps>(xs: tuple<...Ps>) -> bool => true
const fn bad<const N: tuple<tuple<...Us, str>, tuple<>>, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
const fn good<const N: tuple<tuple<...Us, i64>, tuple<i64>>, ...Us>(xs: tuple<...Us>) -> bool => take<N, ...Us>(xs)
",
    );
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert!(
        checked[0].starts_with("2:") && checked[0].ends_with(" type/type.mismatch"),
        "{checked:?}"
    );
}

/// GEN-10, EXPR-5: an integer literal can take the type of a fixed
/// tuple position once the forwarded pack is instantiated.
#[test]
fn a_literal_takes_the_type_of_a_fixed_position_beside_a_forwarded_pack() {
    let checked = module(
        "\
const fn take<const M: tuple<f64, ...Ps>, ...Ps>(tag: tuple<...Ps>) -> bool => true
const fn wrapper<...Us{1}>(tag: tuple<...Us>) -> bool => take<(1, \"x\"), ...Us>(tag)
const fn run_it() -> bool => wrapper<str>((\"x\",))
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-7, GEN-10, GEN-13a, EXPR-5: a value that depends only on the
/// late tuple pack is held to the pack when the graph settles it.
#[test]
fn a_forwarded_tuple_value_is_checked_when_graph_replay_settles_its_pack() {
    let source = |first| {
        format!(
            "\
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
const fn take<const M: tuple<...Ps>, ...Ps>(tag: tuple<...Ps>) -> bool => true
fn wrapper<T, const N: tuple<{first}, str>>(const input: T) -> bool {{
    let chosen = if predicate(input) {{ 1 }}
    return take<N>((chosen, \"x\"))
}}
fn run_it() -> bool => wrapper<i64, ({}, \"x\")>(1)
",
            if first == "i64" { "1" } else { "\"a\"" },
        )
    };
    assert_eq!(findings(&source("i64")), [] as [&str; 0]);
    let refused = findings(&source("str"));
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].ends_with(" type/type.mismatch"), "{refused:?}");
}

/// EXPR-5, GEN-13a, GEN-10: a slot of a struct's type is held the same
/// way in a field, a parameter, a result, a local, a construction and a
/// written generic argument (#1699).
#[test]
fn a_forwarded_struct_value_fits_the_slot_of_a_written_struct() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
struct Only<const M: Box<i64>> { x: i64 }
struct Outer<const N: Box<str>> { inner: Only<N> }
const fn given<const N: Box<str>>(x: Only<N>) -> bool => true
const fn result_<const N: Box<str>>() -> Only<N>? => null
const fn local<const N: Box<str>>() -> bool {
    let p: Only<N>? = null
    return true
}
const fn made<const N: Box<str>>() -> i64 => Only<N>(x: 1).x
const fn held<P>() -> bool => true
const fn nested<const N: Box<str>>() -> bool => held<list<Only<N>>>()
struct Good<const N: Box<i64>> { inner: Only<N> }
const fn fine<const N: Box<i64>>(x: Only<N>) -> i64 => Only<N>(x: 1).x
const fn stated<T, const N: Box<T>>(x: Only<N>) -> bool requires T == i64 => true
"
        ),
        [
            "3:47 type/type.mismatch",
            "4:43 type/type.mismatch",
            "5:47 type/type.mismatch",
            "7:17 type/type.mismatch",
            "10:51 type/type.mismatch",
            "12:64 type/type.mismatch",
        ]
    );
}

/// GEN-8, TYPE-3, TYPE-14: standalone requests use the same signature
/// as calls. A nullable alias retains its declared type.
#[test]
fn a_struct_constant_is_checked_at_the_written_argument() {
    let shared = "\
abstract struct Base { id: i64 }
struct S: Base { w: i64 }
struct Other { w: i64 }
const F: S = S(id: 1, w: 2)
const G: Other = Other(w: 1)
const M: S? = F
const fn take<const V: S>() -> i64 => 1
const fn parent<const V: Base>() -> i64 => V.id
instantiate parent<F>
";
    assert!(findings(shared).is_empty());
    // FN-4, GEN-8: only the accepting role survives each request.
    // The other role's deferred struct mismatch stays in its trial.
    let paired = module(&format!(
        "{shared}const fn choose<const V: S>(x: i64) -> i64 => x
fn choose<const V: Other>(x: i64) -> i64 => x
instantiate choose<F>, choose<G>
"
    ));
    assert!(paired.findings.is_empty(), "{}", paired.report);
    assert_eq!(
        findings(&format!("{shared}instantiate take<G>\n")),
        ["10:18 type/type.mismatch"]
    );
    assert_eq!(
        findings(&format!("{shared}const fn bad() -> i64 => take<M>()\n")),
        ["10:31 type/type.mismatch"]
    );
}

/// TYPE-14, EXPR-5: a constant declared nullable is no value of a required
/// slot, also where the type applies a struct and the constant it is read
/// from would fit.
#[test]
fn a_nullable_constant_of_an_applied_struct_keeps_its_declared_type() {
    let shared = "\
struct Box<T> { v: T }
const F: Box<i64> = Box<i64>(v: 1)
const M: Box<i64>? = F
const K: Box<i64>? = M
struct Hold<const V: Box<i64>> { x: i64 }
const fn take<const V: Box<i64>>() -> i64 => V.v
const fn maybe<const V: Box<i64>?>() -> i64 => 1
const fn good(x: Hold<F>) -> i64 => take<F>() + maybe<F>() + maybe<M>()
";
    assert_eq!(findings(shared), [] as [&str; 0]);
    for nullable in ["M", "K"] {
        assert_eq!(
            findings(&format!(
                "{shared}const fn bad() -> i64 => take<{nullable}>()\n"
            )),
            ["9:31 type/type.mismatch"]
        );
        assert_eq!(
            findings(&format!(
                "{shared}const fn bad(x: Hold<{nullable}>) -> i64 => x.x\n"
            )),
            ["9:22 type/type.mismatch"]
        );
    }
}

/// GEN-8, EXPR-5, TYPE-3: a constant declared with a parent's type and given
/// a child is a value of the parent, also where the type applies a struct. It
/// is refused where the child is required, whatever it holds.
#[test]
fn a_constant_of_a_parents_type_is_no_value_of_the_child() {
    let shared = "\
abstract struct Base<T> { v: T }
struct Child: Base<i64> { x: i64 }
const F: Child = Child(v: 1, x: 2)
const M: Base<i64>? = F
const R: Base<i64> = F
const K: Base<i64>? = M
const fn narrow<const V: Child?>() -> i64 => 1
const fn child<const V: Child>() -> i64 => V.x
const fn base<const V: Base<i64>>() -> i64 => V.v
const fn maybe<const V: Base<i64>?>() -> i64 => 1
struct Hold<const V: Child?> { x: i64 }
const fn good(x: Hold<F>) -> i64 => narrow<F>() + child<F>() + base<F>() + base<R>() + maybe<R>()
const fn also() -> i64 => maybe<F>() + maybe<M>() + maybe<K>()
";
    assert_eq!(findings(shared), [] as [&str; 0]);
    for (bad, at) in [
        ("const fn bad() -> i64 => narrow<M>()", 33),
        ("const fn bad() -> i64 => narrow<K>()", 33),
        ("const fn bad() -> i64 => narrow<R>()", 33),
        ("const fn bad() -> i64 => child<R>()", 32),
        ("const fn bad() -> i64 => base<M>()", 31),
        ("const fn bad(x: Hold<M>) -> i64 => x.x", 22),
        ("instantiate narrow<M>", 20),
    ] {
        assert_eq!(
            findings(&format!("{shared}{bad}\n")),
            [format!("14:{at} type/type.mismatch")],
            "{bad}"
        );
    }
}

/// GEN-8, EXPR-5: a struct applied inside a type that a request writes is
/// checked at its own argument, once for each time it is written.
#[test]
fn a_request_checks_the_structs_its_types_apply() {
    let shared = "\
struct S { w: i64 }
struct Other { w: i64 }
const F: S = S(w: 1)
const G: Other = Other(w: 1)
struct Hold<const V: S> { x: i64 }
const fn wrap<T>() -> i64 => 1
const fn two<T, U>() -> i64 => 1
instantiate wrap<Hold<F>>
";
    assert_eq!(findings(shared), [] as [&str; 0]);
    assert_eq!(
        findings(&format!("{shared}instantiate wrap<Hold<G>>\n")),
        ["9:23 type/type.mismatch"]
    );
    assert_eq!(
        findings(&format!("{shared}instantiate wrap<list<Hold<G>>>\n")),
        ["9:28 type/type.mismatch"]
    );
    assert_eq!(
        findings(&format!("{shared}instantiate two<Hold<G>, Hold<G>>\n")),
        ["9:22 type/type.mismatch", "9:31 type/type.mismatch"]
    );
}

/// GEN-8, GEN-10c: fixed values after a pack and repeated arguments
/// each have their own type check and diagnostic span.
#[test]
fn fixed_struct_arguments_keep_their_own_locations() {
    let shared = "\
struct S { w: i64 }
struct Other { w: i64 }
const F: S = S(w: 1)
const G: Other = Other(w: 1)
";
    assert_eq!(
        findings(&format!(
            "{shared}struct Hold<...Ts, const V: S> {{ x: i64 }}
struct Good {{ x: Hold<i64, str, F> }}
struct Bad {{ x: Hold<i64, G> }}
"
        )),
        ["7:27 type/type.mismatch"]
    );
    assert_eq!(
        findings(&format!(
            "{shared}struct Hold<const A: S, const B: S> {{ x: i64 }}
struct Bad {{ x: Hold<G, G> }}
"
        )),
        ["6:22 type/type.mismatch", "6:25 type/type.mismatch"]
    );
    assert_eq!(
        findings(&format!(
            "{shared}struct Hold<const V: S> {{ x: i64 }}
struct Bad {{ x: tuple<Hold<G>, Hold<G>> }}
"
        )),
        ["6:28 type/type.mismatch", "6:37 type/type.mismatch"]
    );
}

/// GEN-7a, GEN-13a, EXPR-5: admitting a payload or forgetting a list
/// size still requires the inner type to fit for every allowed T (#3007).
#[test]
fn widening_a_forwarded_value_still_checks_its_inner_type() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
struct OnlyOpt<const M: Box<i64>?> { x: i64 }
struct BadOpt<T, const N: Box<T>> { inner: OnlyOpt<N> }
struct OnlyList<const M: list<i64>> { x: i64 }
struct BadList<T, const N: list<T, 2>> { inner: OnlyList<N> }
struct GoodOpt<T, const N: Box<T>> requires T == i64 { inner: OnlyOpt<N> }
struct GoodList<T, const N: list<T, 2>> requires T == i64 { inner: OnlyList<N> }
"
        ),
        ["3:52 type/type.mismatch", "5:58 type/type.mismatch"]
    );
}

/// GEN-7a, TYPE-3: a set keeps its element type. A caller's equality
/// can establish it before the set is passed on (#3007).
#[test]
fn a_forwarded_set_uses_the_callers_element_type_equality() {
    assert_eq!(
        findings(
            "\
const fn take<const M: list<tuple<set<i64>, str>>>() -> bool => true
const fn relay<T, const N: list<tuple<set<T>, str>>>() -> bool requires T == i64 => take<N>()
"
        ),
        [] as [&str; 0]
    );
    for destination in ["set<i64>", "set<i64>?"] {
        let source = format!(
            "\
const fn take<const M: {destination}>() -> bool => true
const fn relay<T, const N: set<T>>() -> bool requires T == i64 => take<N>()
const fn bad<T, const N: set<T>>() -> bool => take<N>()
const fn wrong<const N: set<str>>() -> bool => take<N>()
"
        );
        assert_eq!(
            findings(&source),
            ["3:52 type/type.mismatch", "4:53 type/type.mismatch"],
            "{destination}"
        );
    }
    assert_eq!(
        findings(
            "\
const fn take<const M: set<tuple<i64, str>>>() -> bool => true
const fn relay<T, const N: set<tuple<T, str>>>() -> bool requires T == i64 => take<N>()
const fn bad<T, const N: set<tuple<T, str>>>() -> bool => take<N>()
const fn wrong<T, const N: set<tuple<T, bool>>>() -> bool requires T == i64 => take<N>()
"
        ),
        ["3:64 type/type.mismatch", "4:85 type/type.mismatch"]
    );
}

/// EXPR-5, GEN-13a: in a dictionary, a set, a result and a struct a
/// parameter the call still infers may be any type, and one the caller's
/// `requires` settles is that type (GEN-7 D1).
#[test]
fn a_forwarded_value_whose_type_the_call_or_the_requires_settles_is_accepted() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
const fn a<const M: dict<str, T>, T>(x: T) -> bool => true
const fn b<const M: Box<T>, T>(x: T) -> bool => true
const fn c<const M: dict<str, i64>>() -> bool => true
const fn d<const M: result<i64, error>>() -> bool => true
const fn e<const M: set<Box<i64>>>() -> bool => true
const fn f<const M: Box<i64>>() -> bool => true
const fn g<const M: list<i64, 2>>() -> bool => true
const fn h<T, const M: Box<T>>() -> bool => true
const fn i<const M: list<i64, K>, const K: i64>(xs: list<i64, K>) -> i64 => 1
const fn a2<const N: dict<str, i64>>() -> bool => a<N>(1)
const fn b2<const N: Box<i64>>() -> bool => b<N>(1)
const fn c2<T, const N: dict<str, T>>() -> bool requires T == i64 => c<N>()
const fn d2<T, const N: result<T, error>>() -> bool requires T == i64 => d<N>()
const fn e2<T, const N: set<Box<T>>>() -> bool requires T == i64 => e<N>()
const fn f2<T, const N: Box<T>>() -> bool requires T in {i64} => f<N>()
const fn f3<A, B, const N: Box<A>>() -> bool requires A == B && B == i64 => f<N>()
const fn g2<const K: i64, const N: list<i64, K>>() -> bool requires K == 2 => g<N>()
const fn h2<T, const N: Box<T>>() -> bool => h<T, N>()
const fn i2<const N: list<i64>>() -> i64 => i<N>([1])
struct Fixed<T, const X: T> { v: i64 }
const fn j<T, const K: str>(x: Fixed<T, K>) -> i64 => 1
"
        ),
        [] as [&str; 0]
    );
}

/// EXPR-5, GEN-7 D1: what the declaration does not say to fit is refused
/// where it is declared, once.
#[test]
fn a_forwarded_value_not_known_to_fit_rejects_where_it_is_declared() {
    assert_eq!(
        findings(
            "\
struct Box<T> { value: T }
const fn box_<const M: Box<i64>>() -> bool => true
const fn two<const M: list<i64, 2>>() -> bool => true
const fn sized<const K: i64, const M: list<i64, K>>() -> bool => true
const fn same<T, const M: Box<T>>() -> bool => true
const fn deep<const M: dict<str, list<i64>>>() -> bool => true
const fn a<T, const N: Box<T>>() -> bool => box_<N>()
const fn b<T, const N: Box<T>>() -> bool requires T in {i64, str} => box_<N>()
const fn c<const K: i64, const N: list<i64, K>>() -> bool => two<N>()
const fn d<const K: i64, const N: list<i64>>() -> bool => sized<K, N>()
const fn e<T, U, const N: Box<T>>() -> bool => same<U, N>()
const fn f<const N: dict<str, list<str>>>() -> bool => deep<N>()
"
        ),
        [
            "7:50 type/type.mismatch",
            "8:75 type/type.mismatch",
            "9:66 type/type.mismatch",
            "10:68 type/type.mismatch",
            "11:56 type/type.mismatch",
            "12:61 type/type.mismatch",
        ]
    );
}

/// GEN-10: a slot whose type spreads a pack is not judged as one of the
/// pack's first type or of none (#1699): only a report `main` had stands.
#[test]
fn a_slot_that_spreads_a_pack_is_not_judged_by_its_first_type() {
    let checked = module(
        "\
struct Many<...Ts> { items: tuple<...Ts> }
const fn many<const M: Many<...Ts>, ...Ts>(xs: tuple<...Ts>) -> bool => true
const fn written<const N: Many<i64, str>>() -> bool => many<N, i64, str>((1, \"a\"))
const fn inferred<const N: Many<i64, str>>() -> bool => many<N>((1, \"a\"))
",
    );
    assert!(
        !checked.report.contains("`M` of `many`"),
        "{}",
        checked.report
    );
}

/// TYPE-3, GEN-8, EXPR-5: so is one declared with a plain parent's type, whose
/// value the declaration reader keeps before it knows what inherits.
#[test]
fn a_constant_of_a_plain_parents_type_is_no_value_of_the_child() {
    let shared = "\
abstract struct Root { r: i64 }
abstract struct Base: Root { id: i64 }
struct Child: Base { x: i64 }
const F: Child = Child(r: 0, id: 1, x: 2)
const M: Base = F
const N: Base? = F
const K: Root = M
const C: Child? = F
const R: Base = C
const fn child<const V: Child>() -> i64 => V.x
const fn narrow<const V: Child?>() -> i64 => 1
const fn base<const V: Base>() -> i64 => V.id
const fn maybe<const V: Base?>() -> i64 => 1
const fn root<const V: Root>() -> i64 => V.r
instantiate child<F>, base<F>, base<M>, maybe<M>, maybe<N>, root<M>, root<K>, base<R>
const fn good() -> i64 => base<M>() + maybe<N>() + root<K>()
";
    assert_eq!(findings(shared), [] as [&str; 0]);
    for (bad, at) in [
        ("instantiate child<M>", 19),
        ("instantiate child<R>", 19),
        ("instantiate narrow<N>", 20),
        ("instantiate narrow<M>", 20),
        ("instantiate base<N>", 18),
        ("instantiate base<K>", 18),
        ("const fn bad() -> i64 => child<M>()", 32),
    ] {
        assert_eq!(
            findings(&format!("{shared}{bad}\n")),
            [format!("17:{at} type/type.mismatch")],
            "{bad}"
        );
    }
}

/// ERR-9: a constant given an unrelated struct is reported where it is
/// declared, and its use as an argument says nothing more.
#[test]
fn an_unrelated_struct_constant_is_reported_once() {
    let shared = "\
abstract struct Base { id: i64 }
struct Child: Base { x: i64 }
struct Other { y: i64 }
const F: Other = Other(y: 1)
const fn base<const V: Base>() -> i64 => V.id
const fn maybe<const V: Base?>() -> i64 => 1
";
    for (bad, used, at) in [
        ("const M: Base = F", "base", 17),
        ("const M: Base? = F", "maybe", 18),
    ] {
        assert_eq!(
            findings(&format!("{shared}{bad}\ninstantiate {used}<M>\n")),
            [format!("7:{at} type/type.mismatch")],
            "{bad}"
        );
        // So do a call, and a constant that names the one at fault.
        assert_eq!(
            findings(&format!(
                "{shared}{bad}\nconst fn call() -> i64 => {used}<M>()\n"
            )),
            [format!("7:{at} type/type.mismatch")],
            "{bad}"
        );
        assert_eq!(
            findings(&format!(
                "{shared}{bad}\nconst N: Base? = M\ninstantiate maybe<N>\n"
            )),
            [format!("7:{at} type/type.mismatch")],
            "{bad}"
        );
    }
}
