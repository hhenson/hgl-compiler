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

/// GEN-10b: so does an argument given to a pack that no tuple captures.
#[test]
fn a_pack_written_out_binds_before_a_default() {
    assert_locals(
        concat!(
            "const fn beside<const N: i64 = 3, ...Ts>(first: dict<str, list<f64, N>>, values: ...Ts) -> Size<N>\n",
            "    requires any T in types(Ts) { T == list<i64, N> } => Size<N>(v: 1)\n",
            "const fn f(xs: list<i64, 5>) -> i64 {\n",
            "    let a = beside({\"a\": [1.0, 2.0, 3.0, 4.0, 5.0]}, xs)\n",
            "    return 1\n",
            "}\n",
        ),
        &["xs: list<i64, 5>", "a: Size<5>"],
    );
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
