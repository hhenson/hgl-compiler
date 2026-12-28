//! The analyser against the rules on the generic arguments that a call or a
//! construction leaves out: what its `requires` binds, before any default,
//! and what is then left unresolved (GEN-2d, GEN-3c, GEN-10b). Each test
//! cites its rule.
//!
//! `Size<N>` as a result shows the constant a call takes for `N`.

use crate::common;

use common::{locals, module};

/// The declarations every program here shares, on lines 2 to 6.
const SHARED: &str = concat!(
    "struct Size<const N: i64> { v: i64 }\n",
    "struct Row { cells: list<i64, 5> }\n",
    "abstract struct Base { wide: list<f64, 7> }\n",
    "struct Child : Base { cells: list<i64, 5> }\n",
    "struct Empty {}\n",
);

/// Checks `declarations` with the shared ones, and that the locals of `f`
/// are `wanted` and nothing is reported.
#[track_caller]
fn assert_locals(declarations: &str, wanted: &[&str]) {
    let checked = module(&format!("{SHARED}{declarations}"));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(locals(&checked, "f"), wanted);
}

/// Checks `declarations`, which start on line 7, for `wanted`.
#[track_caller]
fn assert_reports(declarations: &str, wanted: &[&str]) {
    let checked = module(&format!("{SHARED}{declarations}"));
    assert_eq!(checked.summary(), wanted, "{}", checked.report);
}

/// GEN-2d, GEN-3c: an equality of types, or a positive `any` over a pack,
/// binds a parameter before its default is taken (#1297), a pack that a
/// tuple captures included (#2014).
#[test]
fn a_type_equality_or_an_any_binds_before_a_default() {
    assert_locals(
        concat!(
            "struct Box<const N: i64> { v: i64 }\n",
            "const fn bare<S, const N: i64>(value: S) -> Size<N> requires S == list<i64, N> => Size<N>(v: 1)\n",
            "const fn width<S, const N: i64 = 3>(value: S) -> Size<N> requires S == list<i64, N> => Size<N>(v: 1)\n",
            "const fn boxed<S, const N: i64 = 3>(value: S) -> Size<N> requires S == Box<N> => Size<N>(v: 1)\n",
            "const fn equal<...Ts, const N: i64 = 3>(values: ...Ts) -> Size<N>\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn member<...Ts, const N: i64 = 3>(values: ...Ts) -> Size<N>\n",
            "    requires any T in types(Ts) { T in {list<i64, N>, list<f64, N>} } => Size<N>(v: 1)\n",
            "const fn tagged<const N: i64 = 3, ...Ps>(tag: tuple<...Ps>) -> Size<N>\n",
            "    requires any T in types(Ps) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn f(xs: list<i64, 5>, ws: list<f64, 7>, three: list<i64, 3>) -> i64 {\n",
            "    let a = bare(xs)\n",
            "    let b = width(xs)\n",
            "    let c = width(three)\n",
            "    let d = boxed(Box<5>(v: 1))\n",
            "    let e = equal(ws, xs)\n",
            "    let g = member(ws, xs)\n",
            "    let h = tagged((ws, xs))\n",
            "    let i = width<list<i64, 5>, 5>(xs)\n",
            "    let j: Size<5> = width(xs)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "xs: list<i64, 5>",
            "ws: list<f64, 7>",
            "three: list<i64, 3>",
            "a: Size<5>",
            "b: Size<5>",
            "c: Size<3>",
            "d: Size<5>",
            "e: Size<5>",
            "g: Size<7>",
            "h: Size<5>",
            "i: Size<5>",
            "j: Size<5>",
        ],
    );
}

/// GEN-2d: the argument of a parameter whose type names `N` takes the size
/// an `any` binds, not the default's, and a `null` one with it.
#[test]
fn an_argument_is_fitted_to_what_an_any_binds() {
    assert_locals(
        concat!(
            "const fn beside<const N: i64 = 3, ...Ts>(first: list<f64, N>?, values: ...Ts) -> list<f64, N>?\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => first\n",
            "const fn f(xs: list<i64, 5>) -> i64 {\n",
            "    let a = beside(null, xs)\n",
            "    return 1\n",
            "}\n",
        ),
        &["xs: list<i64, 5>", "a: list<f64, 5>?"],
    );
}

/// GEN-2d, GEN-3: what the call writes, or its place expects, still decides
/// first, and the `requires` then tests it.
#[test]
fn what_a_call_says_is_tested_and_not_replaced() {
    assert_reports(
        concat!(
            "const fn width<S, const N: i64 = 3>(value: S) -> Size<N> requires S == list<i64, N> => Size<N>(v: 1)\n",
            "const fn written(xs: list<i64, 5>) -> i64 => width<list<i64, 5>, 4>(xs).v\n",
            "const fn named(xs: list<i64, 5>) -> i64 => width(xs, N: 4).v\n",
            "const fn placed(xs: list<i64, 5>) -> i64 {\n",
            "    let size: Size<4> = width(xs)\n",
            "    return size.v\n",
            "}\n",
        ),
        &[
            "m.hgl:8:46 constraint/requires.unmet GEN-3",
            "m.hgl:9:44 constraint/requires.unmet GEN-3",
            "m.hgl:11:25 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-2d: where nothing binds a parameter it takes its default. GEN-3c: a
/// disjunction and a negation bind nothing.
#[test]
fn a_default_is_taken_where_nothing_binds() {
    assert_locals(
        concat!(
            "const fn either<S, const N: i64 = 3>(value: S) -> Size<N>\n",
            "    requires S == i64 || S == list<i64, N> => Size<N>(v: 1)\n",
            "const fn negated<S, const N: i64 = 3>(value: S) -> Size<N>\n",
            "    requires !(S == list<i64, N>) => Size<N>(v: 1)\n",
            "const fn f(xs: list<i64, 5>) -> i64 {\n",
            "    let a = either(1)\n",
            "    let b = negated(xs)\n",
            "    return 1\n",
            "}\n",
        ),
        &["xs: list<i64, 5>", "a: Size<3>", "b: Size<3>"],
    );
}

/// GEN-2d, conditions 3 to 5: a default that names a parameter is of what
/// that one takes, and the `requires` binds from the defaults last (#1119).
/// The order of the parameters decides nothing.
#[test]
fn an_equality_reads_a_dependent_default_as_the_call_resolves_it() {
    assert_locals(
        concat!(
            "const fn grown<const N: i64 = 2, const M: i64 = N, const K: i64>() -> Size<K>\n",
            "    requires K == M && N == 3 => Size<K>(v: 1)\n",
            "const fn turned<const K: i64, const M: i64 = N, const N: i64 = 2>() -> Size<K>\n",
            "    requires N == 3 && K == M => Size<K>(v: 1)\n",
            "const fn chained<const A: i64 = B + 1, const B: i64, const C: i64 = 4>() -> Size<A>\n",
            "    requires B == C + 1 => Size<A>(v: 1)\n",
            "const fn f() -> i64 {\n",
            "    let a = grown()\n",
            "    let b = turned()\n",
            "    let c = grown<3, 5>()\n",
            "    let d = chained()\n",
            "    return 1\n",
            "}\n",
        ),
        &["a: Size<3>", "b: Size<3>", "c: Size<5>", "d: Size<6>"],
    );
}

/// GEN-2d, condition 2: the defaults are taken together, so an equality
/// takes neither side's from the other's.
#[test]
fn an_equality_of_two_defaults_only_tests() {
    assert_reports(
        concat!(
            "const fn both<const n: i64 = 2, const m: i64 = 3>() -> i64 requires n == m => n\n",
            "const fn next<const n: i64 = 2, const m: i64 = 3>() -> i64 requires n == m + 1 => n\n",
            "const fn first() -> i64 => both()\n",
            "const fn second() -> i64 => next()\n",
        ),
        &[
            "m.hgl:9:28 constraint/requires.unmet GEN-3",
            "m.hgl:10:29 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-10b, GEN-10f: an `any` over a struct's fields binds as one over a
/// pack does, a parent's fields first (#1299), for a function and for a
/// candidate, whichever conjunct resolves the struct.
#[test]
fn an_any_over_a_structs_fields_binds() {
    assert_locals(
        concat!(
            "struct Book { levels: dict<str, i64> }\n",
            "struct Key<K> { k: K? }\n",
            "const fn member<S, const N: i64>(value: S) -> Size<N>\n",
            "    requires any T in field_types(S) { T in {list<i64, N>, list<f64, N>} } => Size<N>(v: 1)\n",
            "const fn equal<S, const N: i64>(value: S) -> Size<N>\n",
            "    requires any T in field_types(S) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn filled<S, const N: i64 = 3>(value: S) -> Size<N>\n",
            "    requires any T in field_types(S) { T in {list<i64, N>, list<f64, N>} } => Size<N>(v: 1)\n",
            "const fn free<S, K>(value: S) -> Key<K>\n",
            "    requires any T in field_types(S) { T == dict<K, i64> } => Key<K>(k: null)\n",
            "const fn later<S, const N: i64>() -> Size<N>\n",
            "    requires any T in field_types(S) { T == list<i64, N> } && S == Row => Size<N>(v: 1)\n",
            "const fn named<const N: i64>() -> Size<N>\n",
            "    requires any T in field_types(Row) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "operator op<S>(value: S) -> i64\n",
            "impl const fn op<S, const N: i64>(value: S) -> i64\n",
            "    requires any T in field_types(S) { T == list<i64, N> } => N\n",
            "const fn f(row: Row, child: Child, book: Book) -> i64 {\n",
            "    let a = member(row)\n",
            "    let b = equal(row)\n",
            "    let c = filled(row)\n",
            "    let d = member(child)\n",
            "    let e = equal(child)\n",
            "    let g = free(book)\n",
            "    let h = later()\n",
            "    let i = named()\n",
            "    let j = op(row)\n",
            "    return j\n",
            "}\n",
        ),
        &[
            "row: Row",
            "child: Child",
            "book: Book",
            "a: Size<5>",
            "b: Size<5>",
            "c: Size<5>",
            "d: Size<7>",
            "e: Size<5>",
            "g: Key<str>",
            "h: Size<5>",
            "i: Size<5>",
            "j: i64",
        ],
    );
}

/// GEN-10f, GEN-3: over a type that is no struct, and over a struct with no
/// field, an `any` does not hold and binds nothing. One under a negation or
/// in a disjunction binds nothing, and one tests a generic already resolved.
#[test]
fn an_any_over_fields_that_does_not_hold_binds_nothing() {
    assert_reports(
        concat!(
            "const fn equal<S, const N: i64>(value: S) -> i64\n",
            "    requires any T in field_types(S) { T == list<i64, N> } => N\n",
            "const fn either<S, const N: i64>(value: S) -> i64\n",
            "    requires S == i64 || any T in field_types(S) { T == list<i64, N> } => N\n",
            "const fn negated<S, const N: i64>(value: S) -> i64\n",
            "    requires !(any T in field_types(S) { T == list<i64, N> }) => N\n",
            "operator op<S>(value: S) -> i64\n",
            "impl const fn op<S, const N: i64>(value: S) -> i64\n",
            "    requires any T in field_types(S) { T == list<i64, N> } => N\n",
            "const fn a(row: Row) -> i64 => equal(1)\n",
            "const fn b(row: Row) -> i64 => equal(Empty())\n",
            "const fn c(row: Row) -> i64 => equal<Row, 4>(row)\n",
            "const fn d(row: Row) -> i64 => either(row)\n",
            "const fn e(row: Row) -> i64 => negated(row)\n",
            "const fn g(row: Row) -> i64 => op(Empty())\n",
        ),
        &[
            "m.hgl:16:32 constraint/requires.unmet GEN-3",
            "m.hgl:17:32 constraint/requires.unmet GEN-3",
            "m.hgl:18:32 constraint/requires.unmet GEN-3",
            "m.hgl:19:32 type/generic.unresolved GEN-8",
            "m.hgl:20:32 type/generic.unresolved GEN-8",
            "m.hgl:21:32 operator/operator.no_candidate GEN-5",
        ],
    );
}

/// GEN-2d, GEN-2e, GEN-3c: a construction that writes no argument resolves
/// them in a call's order: the type expected and the fields, what its
/// `requires` binds, and then the defaults (#1117).
#[test]
fn a_construction_takes_what_its_requires_binds() {
    assert_locals(
        concat!(
            "struct Pinned<const N: i64> requires N == 3 { v: i64 }\n",
            "struct Moved<const N: i64 = 4> requires N == 3 { v: i64 }\n",
            "struct Plain<const N: i64 = 4> { v: i64 }\n",
            "struct Hold<S, const N: i64 = 3> requires S == list<i64, N> { value: S }\n",
            "struct Next<const N: i64, const M: i64> requires M == N + 1 { cells: list<i64, N> }\n",
            "struct Cell<T> requires T == i64 { value: T? }\n",
            "struct Seen<S, const N: i64> requires any T in field_types(S) { T == list<i64, N> } { value: S }\n",
            "const fn f(xs: list<i64, 5>, row: Row) -> i64 {\n",
            "    let a = Pinned(v: 1)\n",
            "    let b: Pinned<3> = a\n",
            "    let c = Moved(v: 1)\n",
            "    let d = Plain(v: 1)\n",
            "    let e = Hold(value: xs)\n",
            "    let g = Next(cells: xs)\n",
            "    let h = Cell(value: null)\n",
            "    let i = Seen(value: row)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "xs: list<i64, 5>",
            "row: Row",
            "a: Pinned<3>",
            "b: Pinned<3>",
            "c: Moved<3>",
            "d: Plain<4>",
            "e: Hold<list<i64, 5>, 5>",
            "g: Next<5, 6>",
            "h: Cell<i64>",
            "i: Seen<Row, 5>",
        ],
    );
}

/// GEN-2: a construction that leaves a parameter unresolved is reported
/// once, at the struct's name, as a call is, and what follows from it is not
/// (ERR-9). The place decides it where it can.
#[test]
fn a_construction_that_leaves_a_parameter_unresolved_is_reported() {
    assert_reports(
        concat!(
            "struct Maybe<T> { value: T? }\n",
            "const fn takes(b: Maybe<str>) -> i64 => 1\n",
            "const fn value() -> i64 {\n",
            "    let b = Size(v: 1)\n",
            "    let c: Size<3> = b\n",
            "    return 1\n",
            "}\n",
            "const fn ty() -> i64 {\n",
            "    let b = Maybe(value: null)\n",
            "    let c: Maybe<i64> = b\n",
            "    return takes(b)\n",
            "}\n",
            "fn wired(x: i64) -> i64 {\n",
            "    let b = Maybe(value: null)\n",
            "    return x\n",
            "}\n",
            "const fn placed() -> Maybe<str> {\n",
            "    let b: Maybe<str> = Maybe(value: null)\n",
            "    let c: list<Maybe<str>> = [Maybe(value: null)]\n",
            "    let d = takes(Maybe(value: null))\n",
            "    return Maybe(value: null)\n",
            "}\n",
        ),
        &[
            "m.hgl:10:13 type/generic.unresolved GEN-2",
            "m.hgl:15:13 type/generic.unresolved GEN-2",
            "m.hgl:20:13 type/generic.unresolved GEN-2",
        ],
    );
}

/// GEN-3c, GEN-7, NUM-5: `M == 0.0` admits `-0.0` too, so a body is judged
/// for both zeros, as it is for a membership (#1153). Any other constant is
/// the one the parameter is.
#[test]
fn an_equality_with_a_zero_admits_both_zeros() {
    let checked = module(&format!(
        "{SHARED}{}",
        concat!(
            "const fn positive<const N: f64>(x: i64) -> i64 requires N == 1.0 / 0.0 => x\n",
            "const fn zero<const N: f64>(x: i64) -> i64 requires N == 0.0 => x\n",
            "operator op(x: i64) -> i64\n",
            "impl const fn op<const k: f64>(x: i64) -> i64 requires k == 0.0 => x\n",
            "impl const fn op<const k: f64>(x: i64) -> i64 requires k == 1.0 => x + 1\n",
            "const fn same<const M: f64>(x: i64) -> i64 requires M == 0.0 => zero<M>(x)\n",
            "const fn option<const M: f64>(x: i64) -> i64 requires M == 0.0 => op(x, k: M)\n",
            "const fn one<const M: f64>(x: i64) -> i64 requires M == 1.0 => positive<1.0 / (M - 1.0)>(x)\n",
            "const fn used() -> i64 => same<-0.0>(1) + same<0.0>(1) + same(1) + option<-0.0>(1) + one(1)\n",
            "const fn direct<const M: f64>(x: i64) -> i64 requires M == 0.0 => positive<1.0 / M>(x)\n",
            "const fn turned<const M: f64>(x: i64) -> i64 requires -0.0 == M => positive<1.0 / M>(x)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:67 constraint/requires.unmet GEN-7",
            "m.hgl:17:68 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        checked.report.matches("for `M` = `-0.0`").count(),
        2,
        "{}",
        checked.report
    );
}

/// GEN-10b, ERR-9: a construction whose `requires` has an `any` known to be
/// false is refused for that, and not for the parameter it leaves
/// unresolved, as a call is.
#[test]
fn a_construction_whose_any_is_false_is_unmet() {
    assert_reports(
        concat!(
            "struct Other { x: i64 }\n",
            "struct Seen<S, const N: i64> requires any T in field_types(S) { T == list<i64, N> } { value: S }\n",
            "const fn number() -> i64 {\n",
            "    let a = Seen(value: 1)\n",
            "    let b = Seen(value: Empty())\n",
            "    let c = Seen(value: Other(x: 1))\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "m.hgl:10:13 constraint/requires.unmet GEN-3",
            "m.hgl:11:13 constraint/requires.unmet GEN-3",
            "m.hgl:12:13 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-2d, GEN-18: a law default is known from the function given. What the
/// `requires` binds from it, and a default that names that, or names the law
/// default itself, follow.
#[test]
fn a_law_default_completes_a_binding_and_a_dependent_default() {
    assert_locals(
        concat!(
            "struct Tag<const B: bool> { v: i64 }\n",
            "operator plus<T>(a: T, b: T) -> T properties<i64> { associative, commutative }\n",
            "impl const fn plus(a: i64, b: i64) -> i64 => a + b\n",
            "const fn bound<const assoc: bool = associative(op), const K: bool, const M: bool = K>(\n",
            "    op: const fn(i64, i64) -> i64\n",
            ") -> Tag<M> requires K == assoc => Tag<M>(v: 1)\n",
            "const fn through<const assoc: bool = associative(op), const X: bool = assoc, const K: bool>(\n",
            "    op: const fn(i64, i64) -> i64\n",
            ") -> Tag<K> requires K == X => Tag<K>(v: 1)\n",
            "const fn f() -> i64 {\n",
            "    let a = bound(plus)\n",
            "    let b = through(plus)\n",
            "    return 1\n",
            "}\n",
        ),
        &["a: Tag<true>", "b: Tag<true>"],
    );
}

/// GEN-12, GEN-2d: an argument that the instance settles holds back only the
/// binding of what it may decide. `N` is bound beside it before its default,
/// and the list written out is fitted to 5.
#[test]
fn a_late_argument_holds_back_no_other_binding() {
    assert_reports(
        concat!(
            "operator predicate<T>(input: T) -> bool\n",
            "impl const fn predicate<T>(input: T) -> bool => true\n",
            "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
            "const fn g<U, S, const N: i64 = 3>(extra: result<U, str>, xs: S, ys: dict<str, list<f64, N>>) -> i64\n",
            "    requires U == str && S == list<i64, N> => N\n",
            "fn wrapper<T>(const input: T, xs: list<i64, 5>) -> i64 {\n",
            "    let chosen = if predicate(input) { \"a\" }\n",
            "    return g(ok(chosen), xs, {\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]})\n",
            "}\n",
            "fn run_it(xs: list<i64, 5>) -> i64 => wrapper(1, xs)\n",
        ),
        &[],
    );
}

/// GEN-10b, GEN-2b: a pack that a tuple decides binds before a default where
/// an argument given to the pack has no type of its own.
#[test]
fn a_tuple_decides_the_pack_of_an_argument_without_a_type() {
    assert_locals(
        concat!(
            "const fn beside<const N: i64 = 3, ...Ts>(tag: tuple<...Ts>, first: list<f64, N>?, values: ...Ts) -> list<f64, N>?\n",
            "    requires any T in types(Ts) { T == list<i64, N>? } => first\n",
            "const fn listed<const N: i64 = 3, ...Ts>(tag: tuple<...Ts>, first: dict<str, list<f64, N>>, values: ...Ts) -> Size<N>\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn sized<const N: i64 = 3, ...Ts>(tag: tuple<...Ts>, first: Size<N>, values: ...Ts) -> Size<N>\n",
            "    requires any T in types(Ts) { T == list<i64, N>? } => first\n",
            "const fn f(tag: tuple<list<i64, 5>?>, xs: list<i64, 5>) -> i64 {\n",
            "    let a = beside(tag, null, null)\n",
            "    let b = beside(tag, [1.0, 2.0, 3.0, 4.0, 5.0], null)\n",
            "    let c = listed((xs,), {\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, [1, 2, 3, 4, 5])\n",
            "    let d = sized(tag, Size(v: 1), null)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "tag: tuple<list<i64, 5>?>",
            "xs: list<i64, 5>",
            "a: list<f64, 5>?",
            "b: list<f64, 5>?",
            "c: Size<5>",
            "d: Size<5>",
        ],
    );
}

/// GEN-2d, GEN-10b, TYPE-10: probe the pack before placing the sized
/// argument, whether or not the size parameter declares a default.
#[test]
fn a_pack_written_out_binds_before_a_default() {
    for suffix in ["", " = 3"] {
        assert_locals(
            &format!(
                "const fn beside<const N: i64{suffix}, ...Ts>(first: dict<str, list<f64, N>>, values: ...Ts) -> Size<N>\n\
                 requires any T in types(Ts) {{ T == list<i64, N> }} => Size<N>(v: 1)\n\
                 const fn f(xs: list<i64, 5>) -> i64 {{\n\
                     let a = beside({{\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}}, xs)\n\
                     return 1\n\
                 }}\n"
            ),
            &["xs: list<i64, 5>", "a: Size<5>"],
        );
    }
}

/// GEN-10b, FN-8: so does an endpoint given to one.
#[test]
fn an_endpoint_given_to_a_pack_binds_before_a_default() {
    assert_reports(
        concat!(
            "native const fn inspect<const N: i64 = 3, ...As>(first: dict<str, list<f64, N>>, args: ...endpoint<As>) -> i64\n",
            "    requires any T in types(As) { T == list<i64, N> }\n",
            "fn read(xs: list<i64, 5>) -> i64 {\n",
            "    when valid([]) { return inspect({\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, xs) }\n",
            "}\n",
        ),
        &[],
    );
}

/// GEN-10b, TST-5: so does a trace given to one in an `eval`, by the type
/// whose publications it holds.
#[test]
fn a_trace_given_to_a_pack_binds_before_a_default() {
    assert_reports(
        concat!(
            "fn sized<const N: i64 = 3, ...Ts>(first: list<i64, N>, values: ...Ts) -> list<i64, N>\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => first\n",
            "test traces {\n",
            "    let xs: list<i64, 5> = [1, 2, 3, 4, 5]\n",
            "    assert eval sized([[1, 2, 3, 4, 5]], [xs]) == [xs]\n",
            "}\n",
        ),
        &[],
    );
}

/// GEN-10b, TST-16: "A trace given to a `const fn` is an ordinary value
/// there", the list of its publications: an `any` binds from that type, and
/// not from what the trace is of.
#[test]
fn a_trace_given_to_a_const_fns_pack_binds_as_its_publications() {
    assert_reports(
        concat!(
            "fn pass(xs: list<i64, 5>) -> list<i64, 5> => xs\n",
            "const fn published<const N: i64 = 3, ...Ts>(first: dict<str, list<f64, N>>, values: ...Ts) -> i64\n",
            "    requires any T in types(Ts) { T == list<tuple<datetime, delta<list<i64, N>>>> } => N\n",
            "const fn carried<const N: i64 = 3, ...Ts>(first: dict<str, list<f64, N>>, values: ...Ts) -> i64\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => N\n",
            "test traces {\n",
            "    let xs: list<i64, 5> = [1, 2, 3, 4, 5]\n",
            "    let seen = eval pass([xs])\n",
            "    assert published({\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, seen) == 5\n",
            "    assert carried({\"a\": [1.0, 2.0, 3.0]}, seen) == 3\n",
            "}\n",
        ),
        &["m.hgl:16:12 constraint/requires.unmet GEN-3"],
    );
}

/// GEN-10b.5: all three first entries win even though the product has
/// 4096 assignments. A search cutoff used to leave C unresolved.
#[test]
fn independent_witnesses_each_choose_the_first_pack_entry() {
    for (count, extra, expected) in [
        (
            16,
            "",
            "chosen: tuple<list<Size<1>>, list<Size<1>>, list<Size<1>>>",
        ),
        // Only the group for B needs to skip its first offer.
        (
            7,
            " && B != Size<1>",
            "chosen: tuple<list<Size<1>>, list<Size<2>>, list<Size<1>>>",
        ),
    ] {
        let arguments = (1..=count)
            .map(|size| format!("Size<{size}>(v: 1)"))
            .collect::<Vec<_>>()
            .join(", ");
        assert_locals(
            &format!(
                "const fn pick<A, B, C, ...Ts>(xs: ...Ts) -> tuple<list<A>, list<B>, list<C>>\n\
             requires any X in types(Ts) {{ X == A }} && any Y in types(Ts) {{ Y == B }} && any Z in types(Ts) {{ Z == C }}{extra} => ([], [], [])\n\
             const fn f() -> i64 {{\n\
                 let chosen = pick({arguments})\n\
                 return 1\n\
             }}\n"
            ),
            &[expected],
        );
    }
}

/// GEN-3c.3, GEN-10b.1, GEN-16: a named operator must admit the trial
/// before the pack entry can win by its position.
#[test]
fn a_named_requirement_rules_out_an_earlier_witness() {
    assert_locals(
        concat!(
            "operator supported(x: i64) -> i64\n",
            "impl const fn supported(x: i64) -> i64 => x\n",
            // GEN-16i: this requirement only filters the witness trials.
            "@suppress_warning(\"requires.unused\")\n",
            "const fn pick<K, ...Ts>(xs: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T == list<K> } && supported(K) -> K => []\n",
            "const fn f(names: list<str>, sizes: list<i64>) -> i64 {\n",
            "    let chosen = pick(names, sizes)\n",
            "    return 1\n",
            "}\n",
        ),
        &["names: list<str>", "sizes: list<i64>", "chosen: list<i64>"],
    );
}

/// EXPR-9, GEN-10b, ERR-9: resolving the place of a dictionary during
/// inference must not report its duplicate key again at placement.
#[test]
fn a_dictionary_with_a_pack_witness_reports_a_duplicate_key_once() {
    assert_reports(
        concat!(
            "const fn entries<K, V, ...Ts>(values: dict<K, V>, rest: ...Ts) -> i64\n",
            "    requires any T in types(Ts) { T == V } => 1\n",
            "const fn again() -> i64 => entries([\"a\": 1, \"a\": 2], 1)\n",
        ),
        &["m.hgl:9:45 type/dict.duplicate_key EXPR-9"],
    );
}

/// GEN-2d, GEN-10b, GEN-17: callback-reflected packs and packs with a
/// contextual sibling bind before defaults are placed, so `[]` is typed with
/// the `any`-bound size in HIR rather than a withdrawn default (#3171).
#[test]
fn reflected_and_partially_contextual_packs_place_under_any_bound_generics() {
    let checked = module(&format!(
        "{SHARED}{}",
        concat!(
            "const fn take_xs(xs: list<i64, 5>) -> i64 => 1\n",
            "const fn take_two(xs: list<i64, 5>, opt: i64?) -> i64 => 1\n",
            "const fn beside_cb<const N: i64 = 3, ...Ps>(\n",
            "    g: const fn(...{Ps}) -> i64,\n",
            "    first: dict<str, list<f64, N>>,\n",
            ") -> dict<str, list<f64, N>>\n",
            "    requires any T in types(Ps) { T == list<i64, N> } => first\n",
            "const fn beside_cb_i64<const N: i64 = 3, ...Ps>(\n",
            "    g: const fn(...{Ps}) -> i64,\n",
            "    first: dict<str, list<f64, N>>,\n",
            ") -> i64\n",
            "    requires any T in types(Ps) { T == list<i64, N> } => N\n",
            "const fn beside_tuple<const N: i64 = 3, ...Ts>(\n",
            "    tag: tuple<...Ts>,\n",
            "    first: dict<str, list<f64, N>>,\n",
            "    values: ...Ts,\n",
            ") -> dict<str, list<f64, N>>\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => first\n",
            "const fn f(xs: list<i64, 5>, opt: i64?) -> i64 {\n",
            "    let a = beside_cb(take_xs, {\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]})\n",
            "    let b = beside_tuple((xs, opt), {\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, xs, null)\n",
            "    let c: i64 = beside_cb_i64(take_xs, [])\n",
            "    return c\n",
            "}\n",
        )
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(
        locals(&checked, "f"),
        &[
            "xs: list<i64, 5>",
            "opt: i64?",
            "a: dict<str, list<f64, 5>>",
            "b: dict<str, list<f64, 5>>",
            "c: i64",
        ]
    );
    let unit = &checked.modules()[0];
    let f_index = unit
        .declarations
        .iter()
        .position(|d| d.name == "f")
        .expect("f declaration");
    let body = unit.bodies[f_index].as_ref().expect("f body");
    let hgl_analyser::hir::Stmt::Declare {
        value: Some(call_expr),
        ..
    } = &body.statements[2]
    else {
        panic!("expected `let c = beside_cb(take_xs, [])`");
    };
    let hgl_analyser::hir::ExprKind::Call { arguments, .. } = &call_expr.kind else {
        panic!("expected Call for `beside_cb`");
    };
    assert_eq!(
        arguments[1].value.ty.to_string(),
        "dict<str, list<f64, 5>>",
        "empty literal argument must carry the `any`-bound size 5 in HIR, not premature default 3"
    );

    assert_reports(
        concat!(
            "const fn beside_null<const N: i64 = 3, ...Ts>(\n",
            "    first: dict<str, list<f64, N>>,\n",
            "    values: ...Ts,\n",
            ") -> dict<str, list<f64, N>>\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => first\n",
            "const fn bad(xs: list<i64, 5>) -> dict<str, list<f64, 5>> =>\n",
            "    beside_null({\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, xs, null)\n",
        ),
        &["m.hgl:13:5 type/generic.unresolved GEN-8"],
    );
}

/// GEN-3c, GEN-10b: a positive `any` binds only a witness with which every
/// sibling conjunct holds, in either `&&` order (#3171, #2415).
#[test]
fn an_any_takes_a_witness_that_satisfies_every_conjunct_in_either_order() {
    assert_locals(
        concat!(
            "struct Two {\n",
            "    a: list<i64, 3>\n",
            "    b: list<i64, 5>\n",
            "}\n",
            "const fn pick_a<S, const N: i64 = 9>(s: S) -> Size<N>\n",
            "    requires any T in field_types(S) { T == list<i64, N> } && N == 5 => Size<N>(v: 1)\n",
            "const fn pick_b<S, const N: i64 = 9>(s: S) -> Size<N>\n",
            "    requires N == 5 && any T in field_types(S) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn pick_ne_a<S, const N: i64 = 9>(s: S) -> Size<N>\n",
            "    requires any T in field_types(S) { T == list<i64, N> } && N != 3 => Size<N>(v: 1)\n",
            "const fn pick_ne_b<S, const N: i64 = 9>(s: S) -> Size<N>\n",
            "    requires N != 3 && any T in field_types(S) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn whole_key<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T == list<K> } && K == i64 => []\n",
            "const fn key_whole<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires K == i64 && any T in types(Ts) { T == list<K> } => []\n",
            "const fn stamp_a<K, ...Xs>(entries: ...Xs) -> list<K>\n",
            "    requires any X in types(Xs) { X in {dict<K, str>, dict<i64, K>} } && K == str => []\n",
            "const fn stamp_b<K, ...Xs>(entries: ...Xs) -> list<K>\n",
            "    requires K == str && any X in types(Xs) { X in {dict<K, str>, dict<i64, K>} } => []\n",
            "const fn stamp_set_a<K, ...Xs>(entries: ...Xs) -> list<K>\n",
            "    requires any X in types(Xs) { X in {dict<K, str>, dict<i64, K>} } && K in {str, f64} => []\n",
            "const fn stamp_set_b<K, ...Xs>(entries: ...Xs) -> list<K>\n",
            "    requires K in {str, f64} && any X in types(Xs) { X in {dict<K, str>, dict<i64, K>} } => []\n",
            "const fn f(two: Two, names: list<str>, sizes: list<i64>, manifest: dict<i64, str>, routes: dict<str, str>) -> i64 {\n",
            "    let a = pick_a(two)\n",
            "    let b = pick_b(two)\n",
            "    let ga = pick_ne_a(two)\n",
            "    let gb = pick_ne_b(two)\n",
            "    let wk = whole_key(names, sizes)\n",
            "    let kw = key_whole(names, sizes)\n",
            "    let sa = stamp_a(false, manifest, routes)\n",
            "    let sb = stamp_b(false, manifest, routes)\n",
            "    let ssa = stamp_set_a(false, manifest, routes)\n",
            "    let ssb = stamp_set_b(false, manifest, routes)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "two: Two",
            "names: list<str>",
            "sizes: list<i64>",
            "manifest: dict<i64, str>",
            "routes: dict<str, str>",
            "a: Size<5>",
            "b: Size<5>",
            "ga: Size<5>",
            "gb: Size<5>",
            "wk: list<i64>",
            "kw: list<i64>",
            "sa: list<str>",
            "sb: list<str>",
            "ssa: list<str>",
            "ssb: list<str>",
        ],
    );

    assert_reports(
        concat!(
            "const fn real_set_a<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T == list<K> } && K in {f64, bool} => []\n",
            "const fn real_set_b<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires K in {f64, bool} && any T in types(Ts) { T == list<K> } => []\n",
            "const fn bad(names: list<str>, sizes: list<i64>) -> i64 {\n",
            "    let a = real_set_a(names, sizes)\n",
            "    let b = real_set_b(names, sizes)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "m.hgl:12:13 constraint/requires.unmet GEN-3",
            "m.hgl:13:13 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-3c, GEN-10b condition 5: multiple `any` conjuncts select the binding
/// ranked first by every `any`, and leave disagreeing generics unresolved.
#[test]
fn multiple_anys_agree_or_leave_disagreeing_generics_unresolved() {
    assert_locals(
        concat!(
            "const fn paired_a<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == dict<K, str> } => []\n",
            "const fn paired_b<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires any U in types(Ts) { U == dict<K, str> } && any T in types(Ts) { T == list<K> } => []\n",
            "const fn joined<K, J, ...Ts>(items: ...Ts) -> tuple<K, J>\n",
            "    requires any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == set<J> } && K == J\n",
            "{\n",
            "    let ks: list<K> = []\n",
            "    let js: list<J> = []\n",
            "    return (ks[0], js[0])\n",
            "}\n",
            "const fn halves_a<K, J, ...Ts>(items: ...Ts) -> tuple<list<K>, list<J>>\n",
            "    requires any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == set<J> } => ([], [])\n",
            "const fn halves_b<K, J, ...Ts>(items: ...Ts) -> tuple<list<K>, list<J>>\n",
            "    requires any U in types(Ts) { U == set<J> } && any T in types(Ts) { T == list<K> } => ([], [])\n",
            "const fn f(\n",
            "    names: list<str>,\n",
            "    sizes: list<i64>,\n",
            "    manifest: dict<i64, str>,\n",
            "    routes: dict<str, str>,\n",
            "    wholes: set<i64>,\n",
            "    texts: set<str>,\n",
            ") -> i64 {\n",
            "    let p1 = paired_a(names, sizes, manifest)\n",
            "    let p2 = paired_b(names, sizes, manifest)\n",
            "    let p3 = paired_a(names, sizes, routes, manifest)\n",
            "    let p4 = paired_b(names, sizes, routes, manifest)\n",
            "    let p5 = paired_a<str>(names, sizes, manifest, routes)\n",
            "    let j1 = joined<str, str>(names, sizes, wholes, texts)\n",
            "    let j2 = joined(names, sizes, texts, wholes)\n",
            "    let h1 = halves_a(names, sizes, wholes, texts)\n",
            "    let h2 = halves_b(names, sizes, wholes, texts)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "names: list<str>",
            "sizes: list<i64>",
            "manifest: dict<i64, str>",
            "routes: dict<str, str>",
            "wholes: set<i64>",
            "texts: set<str>",
            "p1: list<i64>",
            "p2: list<i64>",
            "p3: list<str>",
            "p4: list<str>",
            "p5: list<str>",
            "j1: tuple<str, str>",
            "j2: tuple<str, str>",
            "h1: tuple<list<str>, list<i64>>",
            "h2: tuple<list<str>, list<i64>>",
        ],
    );

    assert_reports(
        concat!(
            "const fn paired_a<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == dict<K, str> } => []\n",
            "const fn paired_b<K, ...Ts>(items: ...Ts) -> list<K>\n",
            "    requires any U in types(Ts) { U == dict<K, str> } && any T in types(Ts) { T == list<K> } => []\n",
            "const fn joined_a<K, J, ...Ts>(items: ...Ts) -> i64\n",
            "    requires any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == set<J> } && K == J => 1\n",
            "const fn joined_b<K, J, ...Ts>(items: ...Ts) -> i64\n",
            "    requires any U in types(Ts) { U == set<J> } && any T in types(Ts) { T == list<K> } && K == J => 1\n",
            "const fn bad(\n",
            "    names: list<str>,\n",
            "    sizes: list<i64>,\n",
            "    manifest: dict<i64, str>,\n",
            "    routes: dict<str, str>,\n",
            "    wholes: set<i64>,\n",
            "    texts: set<str>,\n",
            ") -> i64 {\n",
            "    let a = paired_a(names, sizes, manifest, routes)\n",
            "    let b = paired_b(names, sizes, manifest, routes)\n",
            "    let c = joined_a(names, sizes, wholes, texts)\n",
            "    let d = joined_b(names, sizes, wholes, texts)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "m.hgl:23:13 type/generic.unresolved GEN-8",
            "m.hgl:24:13 type/generic.unresolved GEN-8",
            "m.hgl:25:13 type/generic.unresolved GEN-8",
            "m.hgl:26:13 type/generic.unresolved GEN-8",
        ],
    );
}

/// GEN-2d, GEN-3c, GEN-6e, GEN-6f, GEN-8: operator declarations, operator
/// candidates, and `instantiate` requests settle `requires` equalities from
/// known generic parameters before defaults, take out-of-order defaults to a
/// fixed point, and re-run `requires` after defaults, while preserving GEN-6e
/// constant option discriminators on candidates (#3171).
#[test]
fn operator_candidates_and_instantiate_requests_settle_omitted_generics() {
    let checked = module(&format!(
        "{SHARED}{}",
        concat!(
            "operator op_order<T>(x: T) -> Size<5>\n",
            "impl const fn op_order<T, const M: i64 = N, const N: i64 = 5>(x: T) -> Size<M> => Size<M>(v: 1)\n",
            "operator op_param_eq<T, const A: i64 = 3>(x: T) -> Size<3>\n",
            "impl const fn op_param_eq<T, const A: i64 = 3, const N: i64 = 4>(x: T) -> Size<N> requires N == A => Size<N>(v: 1)\n",
            "operator op_type_eq<S>(x: S) -> Size<5>\n",
            "impl const fn op_type_eq<S, const N: i64 = 4>(x: S) -> Size<N> requires S == list<i64, N> => Size<N>(v: 1)\n",
            "operator op_after<T>(x: T) -> Size<4>\n",
            "impl const fn op_after<T, const N: i64 = 3, const M: i64>(x: T) -> Size<M> requires M == N + 1 => Size<M>(v: 1)\n",
            "operator pub_eq<T, const N: i64 = 4>(x: T) -> Size<N> requires N == 3\n",
            "impl const fn pub_eq<T, const N: i64>(x: T) -> Size<N> => Size<N>(v: 1)\n",
            "operator pub_order<T, const M: i64 = N, const N: i64 = 5>(x: T) -> Size<M>\n",
            "impl const fn pub_order<T, const M: i64, const N: i64>(x: T) -> Size<M> => Size<M>(v: 1)\n",
            "operator pub_after<T, const N: i64 = 3, const M: i64>(x: T) -> Size<M> requires M == N + 1\n",
            "impl const fn pub_after<T, const N: i64, const M: i64>(x: T) -> Size<M> => Size<M>(v: 1)\n",
            "instantiate op_order<i64>, op_param_eq<i64>, op_after<i64>, pub_eq<i64>, pub_order<i64>, pub_after<i64>\n",
            "const fn f(xs: list<i64, 5>) -> i64 {\n",
            "    let a = op_order(1)\n",
            "    let b = op_param_eq(1)\n",
            "    let bt = op_type_eq(xs)\n",
            "    let c = op_after(1)\n",
            "    let pe = pub_eq(1)\n",
            "    let d = pub_order(1)\n",
            "    let e = pub_after(1)\n",
            "    return 1\n",
            "}\n",
        )
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(
        locals(&checked, "f"),
        &[
            "xs: list<i64, 5>",
            "a: Size<5>",
            "b: Size<3>",
            "bt: Size<5>",
            "c: Size<4>",
            "pe: Size<3>",
            "d: Size<5>",
            "e: Size<4>",
        ]
    );
    let materialized: Vec<Vec<String>> = checked.modules()[0]
        .instantiation_requests
        .iter()
        .map(|req| {
            req.generics
                .iter()
                .map(|arg| match arg {
                    hgl_analyser::Argument::Constant(c) => format!("{:?}", c.value),
                    hgl_analyser::Argument::Type(ty) => ty.to_string(),
                    hgl_analyser::Argument::NoResult => "none".to_string(),
                })
                .collect()
        })
        .collect();
    assert_eq!(
        materialized,
        vec![
            vec!["i64", "Int(5)", "Int(5)"],
            vec!["i64", "Int(3)", "Int(3)"],
            vec!["i64", "Int(3)", "Int(4)"],
            vec!["i64", "Int(3)"],
            vec!["i64", "Int(5)", "Int(5)"],
            vec!["i64", "Int(3)", "Int(4)"],
        ]
    );

    // GEN-6e, GEN-6f: a candidate-only generic value option compared with a
    // standalone constant (`requires N == 3`) discriminates by the option's
    // value/default rather than overriding `N = 4` when omitted.
    assert_reports(
        concat!(
            "operator op_opt(x: i64) -> i64\n",
            "impl const fn op_opt<const N: i64 = 4>(x: i64) -> i64 requires N == 3 => N\n",
            "const fn bad() -> i64 => op_opt(1)\n",
        ),
        &["m.hgl:9:26 operator/operator.no_candidate GEN-5"],
    );
}

/// GEN-2, GEN-7: recursive calls pass the enclosing size on as data,
/// even when it shares the declaration site of the omitted parameter.
#[test]
fn recursive_arguments_supply_their_own_size() {
    assert_reports(
        concat!(
            "const fn count<const N: i64>(xs: list<i64, N>, finished: bool) -> i64 {\n",
            "    if finished { return N }\n",
            "    return count(xs, true)\n",
            "}\n",
            "const fn size_of<const N: i64 = 3>(xs: Size<N>, finished: bool) -> i64 {\n",
            "    if finished { return N }\n",
            "    return size_of(xs, true)\n",
            "}\n",
            "const fn use_sizes(xs: list<i64, 5>, s: Size<5>) -> i64 => count(xs, false) + size_of(s, false)\n",
        ),
        &[],
    );
}

/// GEN-10b.2: a plain alternative prevents this membership from binding K,
/// even when the first pack entry fits the alternative that names it.
#[test]
fn a_plain_alternative_leaves_the_witness_unresolved() {
    assert_reports(
        concat!(
            "const fn pick<K, ...Ts>(values: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T in {i64, list<K>} } => []\n",
            "const fn f(names: list<str>) -> i64 {\n",
            "    let chosen = pick(names, 1)\n",
            "    return 1\n",
            "}\n",
        ),
        &["m.hgl:10:18 type/generic.unresolved GEN-8"],
    );
}

/// GEN-10b.2,5: where both alternatives name K, the first matching
/// entry decides, then the first matching alternative of that entry.
#[test]
fn a_witness_is_ranked_without_extending_it() {
    assert_locals(
        concat!(
            "const fn pick<K, ...Ts>(values: ...Ts) -> list<K>\n",
            "    requires any T in types(Ts) { T in {list<K>, K} } => []\n",
            "const fn f(names: list<str>) -> i64 {\n",
            "    let chosen = pick(names, 1)\n",
            "    let reversed = pick(1, names)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "names: list<str>",
            "chosen: list<str>",
            "reversed: list<i64>",
        ],
    );
}

/// GEN-2d.2, GEN-2d.7: a failed public default is still required by an
/// instantiate request when the result and the candidate omit it.
#[test]
fn a_public_equality_does_not_replace_a_failed_default() {
    assert_reports(
        concat!(
            "operator choose<T, const a: i64 = 0, const b: i64 = 10 // a>(x: T) -> T requires b == a + 1\n",
            "impl const fn choose<T>(x: T) -> T => x\n",
            "instantiate choose<i64>\n",
        ),
        &["m.hgl:9:13 type/generic.argument_constant GEN-8"],
    );
}

/// GEN-10b, TYPE-10: null leaves the pack incomplete. The field of size
/// five still gives the dictionary its place before the pack is rejected.
#[test]
fn an_incomplete_pack_does_not_prune_a_field_witness() {
    assert_reports(
        concat!(
            "struct Two {\n    a: list<i64, 3>\n    b: list<i64, 5>\n}\n",
            "const fn take<S, const N: i64 = 3, ...Ts>(s: S, d: dict<str, list<f64, N>>, xs: ...Ts) -> i64\n",
            "    requires any T in types(Ts) { T == list<i64, N> }\n",
            "          && any U in field_types(S) { U == list<i64, N> } && N != 3 => N\n",
            "const fn bad(s: Two, xs: list<i64, 3>) -> i64 =>\n",
            "    take(s, {\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, xs, null)\n",
        ),
        &["m.hgl:15:5 type/generic.unresolved GEN-8"],
    );
}

/// GEN-2d, GEN-13, EXPR-5: both defaults must carry the converted value
/// in HIR, including the one that reads a later parameter.
#[test]
fn a_forward_default_copies_the_fitted_constant() {
    use hgl_analyser::hir::{Callee, ExprKind, walk_statements};
    use hgl_analyser::{Argument, ConstantValue};
    let checked = module(concat!(
        "const fn copy<T, const M: T = N, const N: T = 2>(x: T) -> T => M\n",
        "const fn caller() -> f64 => copy(1.0)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let mut seen = false;
    walk_statements(&common::body(&checked, "caller").statements, &mut |expr| {
        if let ExprKind::Call {
            callee: Callee::Function { generics, .. },
            ..
        } = &expr.kind
        {
            let [_, Argument::Constant(m), Argument::Constant(n)] = generics.as_slice() else {
                panic!("expected two defaults: {generics:?}");
            };
            assert!(matches!(m.value, ConstantValue::Float(2.0)));
            assert!(matches!(n.value, ConstantValue::Float(2.0)));
            seen = true;
        }
    });
    assert!(seen);
}

/// GEN-3c, GEN-10b.3: a skipped strip_null alternative could hold if K
/// were supplied. Refuting the set witness does not refute the requirement.
#[test]
fn a_skipped_membership_alternative_leaves_the_generic_open() {
    assert_reports(
        concat!(
            "const fn pick<K, ...Ts>(values: ...Ts) -> i64\n",
            "    requires any T in types(Ts) { T in {list<strip_null(K)>, set<K>} } && K in {f64?, bool?} => 1\n",
            "const fn f(nums: list<f64>, names: set<str>) -> i64 {\n",
            "    let given = pick<f64?>(nums, names)\n",
            "    let missing = pick(nums, names)\n",
            "    return given\n",
            "}\n",
        ),
        &["m.hgl:11:19 type/generic.unresolved GEN-8"],
    );
}

/// GEN-3c, GEN-10b.1, GEN-17a: key zero loses to the common list size.
#[test]
fn keys_and_types_offer_the_same_slot() {
    assert_locals(
        "const fn pick<const N: i64, ...Ts>(xs: ...Ts) -> Size<N>
            requires any T in types(Ts) { T == list<i64, N> } && any p in arg_keys(Ts) { N == p } => Size<N>(v: 1)
         const fn reverse<const N: i64, ...Ts>(xs: ...Ts) -> Size<N>
            requires any p in arg_keys(Ts) { N == p } && any T in types(Ts) { T == list<i64, N> } => Size<N>(v: 1)
         const fn f(xs: list<i64, 1>) -> i64 {
             let a = pick(xs, 7)
             let b = reverse(xs, 7)
             return 1
         }",
        &["xs: list<i64, 1>", "a: Size<1>", "b: Size<1>"],
    );
}

/// GEN-10b.5: a filter on A does not require enumerating 16^8 tuples.
#[test]
fn independent_witnesses_with_a_filter() {
    let arguments = (1..=16)
        .map(|n| format!("Size<{n}>(v: 1)"))
        .collect::<Vec<_>>()
        .join(", ");
    let conditions = ('A'..='H')
        .map(|name| format!("any X in types(Ts) {{ X == {name} }}"))
        .collect::<Vec<_>>()
        .join(" && ");
    // The second filter connects all eight slots. Their first ranks
    // still agree, so no later combination can win (GEN-10b.5).
    for extra in ["", " && (A == B || C == D || E == F || G == H)"] {
        assert_locals(
            &format!(
                "const fn pick<A, B, C, D, E, F, G, H, ...Ts>(xs: ...Ts) -> tuple<list<A>, list<H>>
            requires {conditions} && !(A == Size<17>){extra} => ([], [])
         const fn f() -> i64 {{
             let a = pick({arguments})
             return 1
         }}"
            ),
            &["a: tuple<list<Size<1>>, list<Size<1>>>"],
        );
    }
}

/// GEN-8d, GEN-5: the reflected pack binds N before its default.
/// Admission must use that same value for the public guard.
#[test]
fn a_public_default_waits_for_callback_reflection() {
    for guard in ["", " && !(N == 3)"] {
        assert_locals(
            &format!("operator width<...Ps, const N: i64 = 3>(callback: const fn(...{{Ps}}) -> i64) -> i64
                requires any T in types(Ps) {{ T == list<i64, N> }}{guard}
             impl const fn width<...Ps, const N: i64>(callback: const fn(...{{Ps}}) -> i64) -> i64
                requires any T in types(Ps) {{ T == list<i64, N> }} => N
             const fn five(xs: list<i64, 5>) -> i64 => 1
             const fn f() -> i64 {{
                 let a = width(five)
                 return a
             }}"),
            &["a: i64"],
        );
    }
}

/// GEN-2d, GEN-3c: candidate c completes public d on the second exchange.
#[test]
fn instantiate_alternates_public_and_candidate_equalities() {
    let checked = module(
        "operator step<T, const a: i64 = 1, const b: i64, const c: i64, const d: i64>(x: T) -> i64
            requires b == a + 1 && d == c + 1
         impl const fn step<T, const a: i64, const b: i64, const c: i64, const d: i64>(x: T) -> i64
            requires c == b + 1 => d
         instantiate step<i64>",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let requests = &checked.modules()[0].instantiation_requests;
    assert_eq!(requests.len(), 1);
    assert!(
        matches!(&requests[0].generics[4], hgl_analyser::Argument::Constant(c) if matches!(c.value, hgl_analyser::ConstantValue::Int(4)))
    );
}

/// GEN-3c.3, GEN-10b.5: keys prefer 1 and types prefer 2. Neither wins.
#[test]
fn keys_and_types_can_rank_witnesses_differently() {
    assert_reports(
        "const fn pick<const N: i64, ...Ts>(xs: ...Ts) -> i64
            requires any T in types(Ts) { T == list<i64, N> } && any p in arg_keys(Ts) { N == p } => N
         const fn f(x: list<i64, 2>, y: list<i64, 1>) -> i64 => pick(x, y, 7)",
        &["m.hgl:9:65 type/generic.unresolved GEN-8"],
    );
}

/// GEN-34 (proposed): a membership that gives alternatives supplies the
/// type nothing else has resolved, the most specific one that fits first,
/// whatever the order written.
#[test]
fn a_membership_of_alternatives_supplies_an_unresolved_type() {
    let ap = |set: &str| format!("const fn ap<A, P>(a: A) -> list<P> requires A in {set} => []\n");
    let either = [ap("{P, list<P, 2>}"), ap("{list<P, 2>, P}")];
    let mut cases = Vec::new();
    for ap in &either {
        // Condition 2: a structure before the bare variable, which alone
        // fits an `i64`.
        cases.push((ap.clone(), "ap(pair)", "list<i64>"));
        cases.push((ap.clone(), "ap(1)", "list<i64>"));
    }
    cases.extend([
        (
            "const fn ap<A, P, const N: i64>(a: A) -> list<P> requires A in {P, list<P, N>} && A == list<P, N> => []\n".into(),
            "ap(pair)",
            "list<i64>",
        ),
        (ap("{list<P, 2>}"), "ap(pair)", "list<i64>"),
        (ap("{dict<P, str>, dict<i64, P>}"), "ap(words)", "list<str>"),
        // GEN-3c: the equality binds `Q`, whichever is written first, and
        // the alternative then names one unresolved generic.
        (
            "const fn ap<A, P, Q>(a: A) -> list<P> requires A in {P, dict<P, Q>} && Q == str => []\n".into(),
            "ap(words)",
            "list<str>",
        ),
        (
            "const fn ap<A, P, Q>(a: A) -> list<P> requires Q == str && A in {P, dict<P, Q>} => []\n".into(),
            "ap(words)",
            "list<str>",
        ),
        // Condition 4: a stated `P` excludes the more specific choice.
        (
            ap("{P, list<P, 2>} && P == list<i64, 2>"),
            "ap(pair)",
            "list<list<i64, 2>>",
        ),
        // GEN-34.3–4: a sibling that tests P can rule out the member.
        (
            ap("{P, list<P, 2>} && P in {list<i64, 2>}"),
            "ap(pair)",
            "list<list<i64, 2>>",
        ),
        // GEN-34.5: only the second membership supplies P.
        (
            "const fn ap<A, B, P>(a: A, b: B) -> list<P> requires A in {P, i64} && B in {P} => []\n".into(),
            "ap(1, pair)",
            "list<list<i64, 2>>",
        ),
        // Conditions 1 and 3: the body of an `each`, with one `P` for
        // every entry of the pack.
        (
            "const fn ap<...As, P>(a: ...As) -> list<P> requires each T in types(As) { T in {list<P, 2>, P} } => []\n".into(),
            "ap(pair, 1)",
            "list<i64>",
        ),
        (
            "const fn ap<...As, P>(a: ...{As}) -> list<P> requires each k in arg_keys(As) { As[k] in {list<P, 2>, P} } => []\n".into(),
            "ap(x: pair, y: 1)",
            "list<i64>",
        ),
        // The more specific choice for `a` contradicts `b`.
        (
            "const fn ap<A, B, P>(a: A, b: B) -> list<P> requires A in {P, list<P, 2>} && B in {P, list<P, 3>} => []\n".into(),
            "ap(pair, pair)",
            "list<list<i64, 2>>",
        ),
        (
            "operator ap<A, R>(a: A) -> R\nimpl const fn ap<A, P>(a: A) -> list<P> requires A in {P, list<P, 2>} => []\n".into(),
            "ap(pair)",
            "list<i64>",
        ),
    ]);
    for (declaration, call, result) in &cases {
        let source = format!(
            "{declaration}const fn t(pair: list<i64, 2>, words: dict<str, str>) -> i64 {{\n    let made = {call}\n    let typed: {result} = made\n    return 1\n}}\n"
        );
        let checked = module(&source);
        assert!(checked.summary().is_empty(), "{source}\n{}", checked.report);
    }
    // The place decides before an alternative does.
    let checked = module(&format!(
        "{}const fn t(pair: list<i64, 2>) -> i64 {{\n    let whole: list<list<i64, 2>> = ap(pair)\n    return 1\n}}\n",
        either[0]
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let checked = module(
        "fn ap<A, P>(a: A) -> list<P> requires A in {P, list<P, 2>} { return [] }\nfn t(pair: list<i64, 2>) -> list<i64> {\n    let made = ap(pair)\n    return made\n}\n",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-3c, GEN-34.4: only the whole pair lets the equality bind N.
/// Neither the rejected type nor its tentative size escapes the trial.
#[test]
fn membership_checks_the_equalities_each_choice_unlocks() {
    for condition in [
        "A in {P, list<P, 2>} && B == list<P, N>",
        "B == list<P, N> && A in {list<P, 2>, P}",
    ] {
        assert_locals(
            &format!(
                "const fn ap<A, B, P, const N: i64>(a: A, b: B) -> list<P, N>? requires {condition} => null\n\
                 const fn f(pair: list<i64, 2>, rows: list<list<i64, 2>, 3>) -> i64 {{\n    let made = ap(pair, rows)\n    return 1\n}}\n"
            ),
            &[
                "pair: list<i64, 2>",
                "rows: list<list<i64, 2>, 3>",
                "made: list<list<i64, 2>, 3>?",
            ],
        );
    }
}

/// GEN-34 (proposed), conditions 1, 5 and 7: alternatives that differ and
/// are not one more specific than the other, a negated or disjoined
/// membership, and one no `P` satisfies supply no type.
#[test]
fn a_membership_without_one_best_alternative_supplies_no_type() {
    for (declaration, call) in [
        (
            "const fn ap<A, P>(a: A) -> list<P> requires A in {P, i64} => []",
            "ap(1)",
        ),
        (
            "const fn ap<A, P>(a: A) -> list<P> requires A in {i64, P} => []",
            "ap(1)",
        ),
        (
            "const fn ap<A, P, const N: i64>(a: A) -> list<P> requires A in {P, list<P, N>} => []",
            "ap(pair)",
        ),
        (
            "const fn ap<A, P>(a: A) -> list<P> requires A in {dict<P, str>, dict<i64, P>} => []",
            "ap(words)",
        ),
        (
            "const fn ap<A, P>(a: A) -> list<P> requires A in {dict<i64, P>, dict<P, str>} => []",
            "ap(words)",
        ),
        (
            "const fn ap<A, P>(a: A) -> list<P> requires !(A in {P, list<P, 2>}) => []",
            "ap(1)",
        ),
        (
            "const fn ap<A, P>(a: A) -> list<P> requires A in {P, list<P, 2>} || A == i64 => []",
            "ap(1)",
        ),
        (
            "const fn ap<...As, P>(a: ...As) -> list<P> requires each T in types(As) { T in {list<P, 2>, P} } => []",
            "ap(1, \"a\")",
        ),
        // GEN-3c: nor does an alternative that names two unresolved.
        (
            "const fn ap<A, P, Q>(a: A) -> list<P> requires A in {dict<P, Q>} => []",
            "ap(words)",
        ),
    ] {
        let source = format!(
            "{declaration}\nconst fn t(pair: list<i64, 2>, words: dict<i64, str>) -> i64 {{\n    let made = {call}\n    return 1\n}}\n"
        );
        let checked = module(&source);
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-34 (proposed), condition 7: the report of such a call names the
/// generic and the alternatives that fit equally, of a function and of a
/// candidate.
#[test]
fn a_tie_of_alternatives_is_named_in_the_report() {
    let ap = "const fn ap<A, P>(a: A) -> list<P> requires A in {dict<P, str>, dict<i64, P>} => []";
    let pack = "const fn ap<...As, P>(a: ...As) -> list<P> requires each T in types(As) { T in {dict<P, str>, dict<i64, P>} } => []";
    let operator = format!("operator ap<A, R>(a: A) -> R\nimpl {ap}");
    let public = "operator ap<A, P>(a: A) -> list<P> requires A in {dict<P, str>, dict<i64, P>}\nimpl const fn ap<A, Q>(a: A) -> list<Q> => []";
    for (declaration, code) in [
        (public, "operator/operator.no_candidate"),
        (ap, "type/generic.unresolved"),
        (pack, "type/generic.unresolved"),
        (operator.as_str(), "operator/operator.no_candidate"),
    ] {
        let checked = module(&format!(
            "{declaration}\nconst fn t(words: dict<i64, str>) -> i64 {{\n    let made = ap(words)\n    return 1\n}}\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, [code], "{declaration}\n{}", checked.report);
        assert!(
            checked.report.contains(
                "alternatives for `P`, and `dict<P, str>` and `dict<i64, P>` fit equally"
            ),
            "{}",
            checked.report
        );
    }
    // Nothing ties where no alternative fits.
    let checked = module(&format!(
        "{ap}\nconst fn t() -> i64 {{\n    let made = ap(1)\n    return 1\n}}\n"
    ));
    assert!(
        !checked.report.contains("fit equally"),
        "{}",
        checked.report
    );
}
