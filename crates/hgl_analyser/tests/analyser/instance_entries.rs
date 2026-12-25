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
        let d: delta<T> = delta_value(x)
        return true
    }
}
fn inferred<T>(x: T) -> bool {
    when modified(x) {
        let d = delta_value(x)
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
