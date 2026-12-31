//! The analyser against GEN-7d (D4): a generic body converts a value, or
//! matches a function type, as every type that its `requires` leaves open
//! admits, and not otherwise (GEN-3b.5, GEN-3e; hgl-compiler#4059).

use crate::common;

use common::marked;

/// The structs and callees that the cases below share.
const SHARED: &str = "\
module m
enum Side { buy, sell }
enum Way { up, down }
abstract struct Base<A> { value: A }
struct Child<T> : Base<T> { label: str }
struct Stamp<A> { a: A }
const fn stamp_of(s: Stamp<i64>) -> i64 => s.a
const fn apply_stamp<U>(s: Stamp<U>, act: const fn(Stamp<U>) -> i64) -> i64 => act(s)
const fn base_of(b: Base<i64>) -> i64 => b.value
";

#[track_caller]
fn cases(text: &str) {
    marked(&[("m.hgl", &format!("{SHARED}{text}"))]);
}

/// GEN-7d, TYPE-16 (#4823): deciding P alone does not exclude null.
/// A struct containing T is itself non-null in every instance.
#[test]
fn an_atomic_delta_needs_a_non_null_payload() {
    cases(
        "const fn bad_delta<P, T>(x: T) -> P requires P == delta<atomic<T?>> => x #! type/type.mismatch EXPR-5
const fn witness<P, T>(x: T) -> P requires P == delta<atomic<T?>> && T == i64? => x #! type/type.mismatch EXPR-5
const fn number<P, T>(x: T) -> P requires P == delta<atomic<T?>> && T == i64 => x
const fn stamped<P, T>(x: Stamp<T>) -> P requires P == delta<atomic<Stamp<T>?>> => x
const fn tag<T>(x: T) -> delta<atomic<T?>> requires T in enum => x
const fn bounded<T>(x: T) -> delta<atomic<T?>> requires T in struct => x
const fn wrap<T>(x: delta<T>) -> delta<atomic<delta<T>?>> requires T in struct => x
",
    );
}

/// GEN-7d, conditions 1 and 2, TYPE-3: an application of T is given where a
/// parent is expected as each listed type that is left admits.
#[test]
fn a_generic_child_is_given_as_the_parent_each_listed_type_has() {
    cases(
        "const fn a<T>(x: Child<T>) -> Base<i64> requires T in {i64} => x
const fn b<T>(x: Child<T>) -> Base<i64> requires T == i64 => x
const fn c<T>(x: Child<T>) -> Base<i64> requires T in {i64, str} => x #! type/type.mismatch EXPR-5
const fn d<T>(x: Child<T>) -> Base<i64> requires T in {i64, str} && T != str => x
const fn e<T>(x: Child<T>) -> Base<i64> requires T in {i64, str} && !(T in {str}) => x
const fn f<T>(x: Child<T>) -> Base<i64> requires T in {str} => x #! type/type.mismatch EXPR-5
const fn g<T>(x: Child<T>) -> Base<i64> => x #! type/type.mismatch EXPR-5
const fn h<T>(x: Child<T>) -> Base<i64> requires T in {i64} && T != i64 => x #! type/type.mismatch EXPR-5
const fn i<T>(x: Child<T>) -> i64 requires T in {i64} => base_of(x)
const fn j<T>(x: Child<T>) -> i64 requires T in {i64, str} => base_of(x) #! type/type.mismatch EXPR-5
const fn k<T>(x: Child<T>) -> i64 requires T in {i64} {
    let y: Base<i64> = x
    var z: Base<i64> = x
    z = x
    return y.value + z.value
}
const fn l<T>(x: Child<T>) -> list<Base<i64>> requires T in {i64} => [x]
const fn m<T, U>(x: Child<T>, y: Child<U>) -> Base<U> requires T == U && U in {i64, str} => x
const fn n<T, U>(x: Child<T>, y: Child<U>) -> Base<U> requires T in {i64, str} && U in {i64, str} => x #! type/type.mismatch EXPR-5
const fn o<T>(x: Child<T>) -> Base<i64>? requires T in {i64} => x
fn p<T>(x: atomic<Child<T>>) -> atomic<Base<i64>> requires T in {i64} => x
const fn q<T>(x: Child<T>) -> Base<i64> requires T is i64 => x
const fn r<T>(x: T) -> Base<i64> requires T in {Child<i64>, Base<i64>} => x
const fn s<T, U>(x: Child<T>, u: U) -> Base<i64> requires T in {i64} && U in {str} && U != str => x #! type/type.mismatch EXPR-5
",
    );
}

/// GEN-7d, GEN-3e, conditions 3 and 5: a T is the one type that `T is S`
/// states where S has no child, and each type listed is given as itself.
#[test]
fn a_t_is_given_as_the_exact_type_stated() {
    cases(
        "const fn a<T>(x: T) -> i64 requires T is i64 => x
const fn b<T>(x: T) -> Side requires T is Side => x
const fn c<T>(x: T) -> i64 requires T is str => x #! type/type.mismatch EXPR-5
const fn d<T>(x: T) -> Side requires T is Way => x #! type/type.mismatch EXPR-5
const fn e<T>(x: T) -> i64 requires T in {i64} => x
const fn f<T>(x: T) -> i64 {
    let out: i64 = x #! type/type.mismatch EXPR-5
    return out
}
const fn g<T>(x: T) -> i64 requires T == i64 {
    let out: i64 = x
    return out
}
const fn h<T>(x: T) -> i64 requires T is i64 || T == str => x #! type/type.mismatch EXPR-5
const fn i<T>(x: T) -> i64 requires !(T is i64) => x #! type/type.mismatch EXPR-5
const fn j<T>(x: T) -> i64? requires T in {i64} => x
const fn k<T>(x: list<T>) -> list<i64> requires T is i64 => x
const fn l<T>(x: list<T>) -> list<i64> requires T in {i64, str} => x #! type/type.mismatch EXPR-5
const fn m<T>(x: T) -> i64? requires T in {i64, i64?} => x
const fn n<T>(x: i64) -> T requires T is i64 => x
const fn o<T>(x: i64) -> T requires T in {i64, str} => x #! type/type.mismatch EXPR-5
const fn p<T>(x: T) -> list<i64> requires T is list<i64> => x
const fn q<T>(x: T) -> i64 requires T in {i64, str} && T is i64 => x
const fn r<T>(x: list<T>) -> list<Base<i64>> requires T is Base<i64> => x #! type/type.mismatch EXPR-5
const fn s<T>() -> T requires T is i64? => null
const fn t<T>() -> T requires T is i64 => null #! type/type.mismatch TYPE-14
const fn u<T, U>(x: U) -> T requires T == U? && U in {i64, str} => null
",
    );
}

/// GEN-7d, condition 2, FN-17: a named function is given where a function
/// type is expected as each listed type that is left admits.
#[test]
fn a_callback_matches_as_each_listed_type_does() {
    cases(
        "const fn a<T>(s: Stamp<T>) -> i64 requires T in {i64} => apply_stamp(s, stamp_of)
const fn b<T>(s: Stamp<T>) -> i64 requires T == i64 => apply_stamp(s, stamp_of)
const fn c<T>(s: Stamp<T>) -> i64 requires T is i64 => apply_stamp(s, stamp_of)
const fn d<T>(s: Stamp<T>) -> i64 requires T in {i64, str} => apply_stamp(s, stamp_of) #! type/type.mismatch FN-17
const fn e<T>(s: Stamp<T>) -> i64 requires T in {i64, str} && T != str => apply_stamp(s, stamp_of)
const fn f<T>(s: Stamp<T>) -> i64 requires T in {str} => apply_stamp(s, stamp_of) #! type/type.mismatch FN-17
const fn g<T>(s: Stamp<T>) -> i64 => apply_stamp(s, stamp_of) #! type/type.mismatch FN-17
const fn h<T>(s: Stamp<T>) -> i64 requires T in {i64} && T != i64 => apply_stamp(s, stamp_of) #! type/type.mismatch FN-17
const fn i<T>(s: Stamp<T>, act: const fn(Stamp<i64>) -> i64) -> i64 requires T in {i64} => apply_stamp(s, act)
const fn j<T>(s: Stamp<T>, act: const fn(Stamp<i64>) -> i64) -> i64 requires T in {i64, str} => apply_stamp(s, act) #! type/type.mismatch FN-17
const fn k<T>(s: Stamp<i64>, act: const fn(Stamp<T>) -> T) -> i64 requires T is i64 => apply_stamp(s, act)
",
    );
}

/// GEN-7e, I1: each instance takes the conversion or the function that its
/// own type admits.
#[test]
fn an_instance_takes_what_its_type_admits() {
    cases(
        "const fn parent<T>(x: Child<T>) -> Base<i64> requires T in {i64} => x
const fn go<T>(s: Stamp<T>) -> i64 requires T in {i64} => apply_stamp(s, stamp_of)
const fn number<T>(x: T) -> i64 requires T is i64 => x
const fn side<T>(x: T) -> Side requires T is Side => x
test t {
    assert parent(Child(value: 2, label: \"a\")).value == 2
    assert go(Stamp(a: 3)) == 3
    assert number(4) == 4
    assert side(Side.buy) == .buy
}
",
    );
}

/// GEN-3b, GEN-7d: a value parameter without a type is given as each type
/// stated for it, whichever of them does not fit.
#[test]
fn every_type_of_an_untyped_value_is_judged() {
    cases(
        "const fn a<T, N>() -> T requires T is i64 && type(N) in {i64, str} => N #! type/type.mismatch EXPR-5
const fn b<T, N>() -> T requires T is i64 && type(N) in {str, i64} => N #! type/type.mismatch EXPR-5
const fn c<T, N>() -> T requires T is i64 && type(N) in {i64} => N
",
    );
}

/// GEN-3b.5: a place whose type is a parameter has the types that are left,
/// and none where each is ruled out.
#[test]
fn a_destination_has_the_types_that_are_left() {
    cases(
        "const fn a<T>(x: i64) -> T requires T in {i64} && T != i64 => x #! type/type.mismatch EXPR-5
const fn b<T>(x: i64) -> T requires T in {i64, str} && T != str => x
const fn c<T>() -> T requires T in {i64} && T != i64 => 1 #! type/type.mismatch EXPR-5
const fn d<T>() -> T requires T in {f64, str} && T != str => 1
const fn e<T, U>(x: i64, u: U) -> T requires T == i64 && U in {str} && U != str => x #! type/type.mismatch EXPR-5
",
    );
}

/// EXPR-5, GEN-7d, condition 2: an integer literal is a value of each listed
/// type that is an `i64` or an `f64`. A value of type `i64` is no `f64`.
#[test]
fn an_integer_literal_fits_each_listed_number() {
    cases(
        "const fn a<T>() -> T requires T in {i64, f64} => 1
const fn b<T>() -> T requires T in {i64, f64} => -1
const fn c<T>(x: i64) -> T requires T in {i64, f64} => x #! type/type.mismatch EXPR-5
const fn d<T>() -> T requires T in {i64, str} => 1 #! type/type.mismatch EXPR-5
const fn e<T>() -> T requires T in {f64, f64?} => 1
const fn f<T>() -> list<T> requires T in {i64, f64} => [1, 2]
const fn g<T>() -> T requires T in {i64, f64} {
    let one: T = 1
    return one
}
const fn h<T>() -> T requires T is f64 => 1
const fn i<T>() -> T {
    let one = 1
    return one #! type/type.mismatch EXPR-5
}
test t {
    assert a<i64>() == 1
    assert a<f64>() == 1.0
}
",
    );
}

/// GEN-3e, conditions 3 to 5: an exact type written with another parameter
/// has the types that are left for that one.
#[test]
fn an_exact_type_can_name_another_parameter() {
    cases(
        "const fn a<T, U>(x: T, u: U) -> list<i64> requires U in {i64} && T is list<U> => x
const fn b<T, U>(x: T, u: U) -> list<i64> requires U in {i64, str} && T is list<U> => x #! type/type.mismatch EXPR-5
const fn c<T, U>(x: T, u: U) -> list<i64> requires U in {i64, str} && T is list<U> && U != str => x
const fn d<T, U>(x: T, u: U) -> list<U> requires U in {i64, str} && T is list<U> => x
const fn e<T, U>(x: T, u: U) -> list<i64> requires T is list<U> => x #! type/type.mismatch EXPR-5
const fn f<T, U>(x: T, u: U) -> i64 requires T is U && U is i64 => x
const fn g<T, U>(x: T, u: U) -> list<Base<i64>> requires U in {Base<i64>} && T is U => [x]
const fn h<T, U>(x: list<T>, u: U) -> list<Base<i64>> requires U in {Base<i64>} && T is U => x #! type/type.mismatch EXPR-5
const fn i<T, U>(x: T, u: U) -> list<i64> requires U == i64 && T == list<U> => x
const fn j<T, U>(x: T, u: U) -> Base<i64> requires U in {i64} && T is Child<U> => x
",
    );
}

/// GEN-3b.5, GEN-3d, GEN-3e.3: whether the type stated is an abstract struct
/// is told of what is left for the parameter that it names, as resolved.
#[test]
fn an_exact_type_is_told_by_what_is_left() {
    cases(
        "const fn a<T, U>(x: list<T>, u: U) -> list<Base<i64>> requires U in {Base<i64>?} && T is strip_null(U) => x #! type/type.mismatch EXPR-5
const fn b<T, U>(x: list<T>, u: U) -> list<i64> requires U in {i64?} && T is strip_null(U) => x
const fn c<T>(x: list<T>) -> list<Base<i64>> requires T is strip_null(Base<i64>?) => x #! type/type.mismatch EXPR-5
const fn d<T, U>(x: T, u: U) -> i64 requires U in {i64, Base<i64>} && U != Base<i64> && T is U => x
const fn e<T, U>(x: T, u: U) -> i64 requires U in {i64, Base<i64>} && T is U => x #! type/type.mismatch EXPR-5
const fn f<T, U, V>(x: T, u: U, v: V) -> i64 requires U in {i64, Base<i64>} && V in {Base<i64>} && !(U == V) && T is U => x
const fn g<T, U, V>(x: T, u: U, v: V) -> i64 requires V in {i64, Base<i64>} && V != Base<i64> && U is V && T is U => x
const fn h<T, U>(x: list<T>, u: U) -> list<Base<i64>> requires U in {i64, Base<i64>} && U != i64 && T is U => x #! type/type.mismatch EXPR-5
",
    );
}

/// GEN-3b.5, GEN-3e.3: a chain of exact types is joined link by link, so the
/// product of what is listed for each, here 4 to the 7th, is not tried.
#[test]
fn a_long_chain_of_exact_types_is_one_type() {
    let names = ["A", "B", "C", "D", "E", "F", "G"];
    let chain = |listed: &str, excluded: &str, links: usize| {
        let listed =
            names.map(|name| format!("{name} in {{{listed}}}{}", excluded.replace('_', name)));
        let linked =
            (names.windows(2).take(links)).map(|pair| format!("{} is {}", pair[0], pair[1]));
        listed
            .into_iter()
            .chain(linked)
            .collect::<Vec<_>>()
            .join(" && ")
    };
    let scalars = "i64, f64, str, bool";
    let mixed = "i64, f64, str, Base<i64>";
    let header = |name: &str| {
        format!("const fn {name}<A, B, C, D, E, F, G>(x: list<A>) -> list<G> requires")
    };
    cases(&format!(
        "{} {} => x
{} {} => x #! type/type.mismatch EXPR-5
{} {} => x
{} {} => x #! type/type.mismatch EXPR-5
",
        header("whole"),
        chain(scalars, "", 6),
        header("broken"),
        chain(scalars, "", 5),
        header("excluded"),
        chain(mixed, " && _ != Base<i64>", 6),
        header("abstract_left"),
        chain(mixed, "", 6),
    ));
}

/// GEN-7d.1–2, GEN-7e: an equality supplies a type even when its parameters
/// have no finite domain. Each concrete instance checks its own conversion.
#[test]
fn a_dependent_equality_supplies_a_type_for_results() {
    cases(
        "const fn none<P, T>(x: T) -> P requires P == T? => null
const fn same<P, T>(x: T) -> P requires P == T => x
const fn wide<P, T>(x: T) -> P requires P == T? => x
const fn one<P, T>(x: T) -> P requires P == list<T> => [x]
const fn back<P, T>(x: P, y: T) -> T? requires P == T? => x
const fn chain<P, Q, T>(x: T) -> P requires T? == Q && P == Q => x
const fn empty<P, T>(x: T) -> P requires P == list<T> => []
const fn optional_empty<P, T>(x: T) -> P? requires P == list<T> => []
const fn narrowed<P, T, U>(x: tuple<T, i64>) -> P requires P == tuple<T, U> && U in {i64, str} && !(U == str) => x
const fn mixed<P, T, U>(x: tuple<T, i64>) -> P requires P == tuple<T, U> && U in {i64, str} => x #! type/type.mismatch EXPR-5
const fn impossible<P, T>(x: T) -> P requires P == T? && !(P == T?) => null #! type/type.mismatch TYPE-14
const fn excluded_member<P, T>(x: T) -> P requires P == T? && !(P in {T?}) => null #! type/type.mismatch TYPE-14
const fn excluded_among_members<P, T>(x: T) -> P requires P == T? && !(P in {str, T?}) => null #! type/type.mismatch TYPE-14
const fn other_member<P, T, U>(x: T, y: U) -> P requires P == T? && !(P in {U?}) => null
const fn reversed<P, T>(x: T) -> P requires P == T? && T? != P => x #! type/type.mismatch EXPR-5
const fn unrelated<P, T, U>(x: T, y: U) -> P requires P == T? && !(U == T?) => null
const fn member<P, T>(x: T) -> P requires P in {T?} => x
const fn bare<P, T>(x: T) -> P requires P == T => null #! type/type.mismatch TYPE-14
const fn either<P, T>(x: T) -> P requires P == T? || P == T => null #! type/type.mismatch TYPE-14
const fn wrong<P, T, U>(x: T, y: U) -> P requires P == U? => x #! type/type.mismatch EXPR-5
const fn invariant<P, T>(x: list<T>) -> list<P> requires P == T? => x #! type/type.mismatch EXPR-5
const fn excluded<P, T>(x: T) -> P requires P == T? && T in {str} && T != str => null #! type/type.mismatch TYPE-14
test dependent_results {
    assert none<i64?, i64>(7) == null
    assert same<str, str>(\"hi\") == \"hi\"
    assert wide<i64?, i64>(7) == 7
    assert one<list<i64>, i64>(7) == [7]
    assert back<i64?, i64>(null, 7) == null
    assert chain<i64?, i64?, i64>(7) == 7
    let empty_list: list<i64> = []
    assert optional_empty<list<i64>, i64>(7) == empty_list
    assert narrowed<tuple<bool, i64>, bool, i64>((true, 7)) == (true, 7)
}
",
    );
}

/// GEN-3b.5, GEN-7d.1: each written equality of one parameter supplies a
/// type, in whichever order the condition states them (#4395).
#[test]
fn every_equality_of_a_parameter_supplies_a_type() {
    cases(
        "const fn first<P, T, U>(x: T, y: U) -> P requires P == T? && P == U? => x
const fn second<P, T, U>(x: T, y: U) -> P requires P == U? && P == T? => x
const fn both<P, T, U>(x: T, y: U) -> tuple<P, P> requires P == U? && P == T? => (x, y)
const fn third<P, T, U, V>(x: T, y: U, z: V) -> P requires P == U? && P == V? && T? == P => x
const fn alias<P, Q, T, U>(x: T, y: U) -> Q requires P == U? && P == Q && Q == T? => x
const fn nested<P, R, T, U>(x: T, y: U) -> R requires R == list<P> && P == U? && P == T? => [x]
const fn list_first<P, T, U>(x: T, y: U) -> P requires P == list<T> && P == list<U> => [x]
const fn list_second<P, T, U>(x: T, y: U) -> P requires P == list<U> && P == list<T> => [x]
const fn optional_list<P, T, U>(x: T, y: U) -> P requires P == list<U?> && P == list<T?> => [x]
const fn neither<P, T, U, V>(x: V, y: T, z: U) -> P requires P == U? && P == T? => x #! type/type.mismatch EXPR-5
test equalities {
    assert second<i64?, i64, i64>(7, 8) == 7
    assert both<i64?, i64, i64>(7, 8) == (7, 8)
    assert list_second<list<i64>, i64, i64>(7, 8) == [7]
}
",
    );
}

/// GEN-3b.5, GEN-7d: equalities that no type satisfies together leave
/// nothing, and authorize no conversion in either order (#4395).
#[test]
fn equalities_that_exclude_each_other_leave_nothing() {
    cases(
        "const fn a<P, T>(x: T) -> P requires P == T? && P == list<T> => null #! type/type.mismatch TYPE-14
const fn b<P, T>(x: T) -> P requires P == list<T> && P == T? => null #! type/type.mismatch TYPE-14
const fn c<P, T>(x: T) -> P requires P == list<T> && P == T? => [x] #! type/type.mismatch EXPR-5
const fn d<P, T>(x: T) -> P requires P == T? && P == list<i64> => null #! type/type.mismatch TYPE-14
const fn e<P, T>(x: T) -> P requires P == list<i64> && P == T? => null #! type/type.mismatch TYPE-14
const fn f<P, T>(x: T) -> P requires P == T? && !!(P != T?) => null #! type/type.mismatch TYPE-14
const fn g<P, T>(x: T) -> P requires P == T? && !(P == T? || P == str) => null #! type/type.mismatch TYPE-14
const fn h<P, T>(x: T) -> P requires P == T? && (P != T? || !(P in {T?})) => null #! type/type.mismatch TYPE-14
const fn i<P, T, U>(x: T, y: U) -> P requires P == U? && P == T? && P != T? => null #! type/type.mismatch TYPE-14
const fn j<P, T, U>(x: T, y: U) -> P requires P == T? && !(P == T? && U == str) => null
const fn k<P, T, U>(x: T, y: U) -> P requires P == T? && (P != T? || U == str) => null
const fn l<P, T>(x: T) -> P requires P == T? && P == i64? => null
const fn m<P, Q, T>(x: T) -> P requires P == T? && Q == list<T> && P == Q => null #! type/type.mismatch TYPE-14
",
    );
}

/// TYPE-3, GEN-3b.5, GEN-7d.1: equal applications have equal arguments, and
/// a condition that denies it leaves nothing (#4395).
#[test]
fn equal_applications_have_equal_arguments() {
    cases(
        "const fn a<P, T, U>(x: T, y: U) -> P requires P == list<T> && P == list<U> && T != U => [x] #! type/type.mismatch EXPR-5
const fn b<P, T, U>(x: T, y: U) -> P requires T != U && P == list<U> && P == list<T> => [x] #! type/type.mismatch EXPR-5
const fn c<P, T, U>(x: T, y: U) -> U requires P == list<T> && P == list<U> => x
const fn d<P, T, U>(x: T, y: U) -> U requires P == Stamp<T> && P == Stamp<U> => x
const fn e<P, T, U, V>(x: T, y: U, z: V) -> U requires P == tuple<T, V> && P == tuple<U, i64> => x
const fn f<P, T, U, V>(x: T, y: U, z: V) -> i64 requires P == tuple<T, V> && P == tuple<U, i64> => z
const fn g<P, T, U>(x: T, y: U) -> U requires P == T? && P == U? => x #! type/type.mismatch EXPR-5
const fn h<P, T, U>(x: T, y: U) -> P requires P == T? && P == U? && T != U => x
const fn i<P, T, U>(x: T, y: U) -> P requires P == T? && P == U? && T? != U? => x #! type/type.mismatch EXPR-5
const fn j<P, T, U>(x: T, y: U) -> P requires P == list<T> && P == list<U> && T in {i64} && U in {str} => [x] #! type/type.mismatch EXPR-5
const fn k<P, T>(x: T) -> P requires P == list<T> && P == list<i64> && T != i64 => [x] #! type/type.mismatch EXPR-5
const fn l<P, T, U>(x: T, y: U) -> P requires P == list<list<T>> && P == list<list<U>> && T != U => [[x]] #! type/type.mismatch EXPR-5
const fn m<P, T, U, V>(x: T, y: U, z: V) -> P requires P == list<T> && P == list<U> && T != V => [x]
",
    );
}

/// GEN-7d.1: the limit on what is tried counts the equalities that a
/// conversion rests on, and no others (#4395).
#[test]
fn unrelated_equalities_do_not_take_a_proof_away() {
    let names = |of: &dyn Fn(usize) -> String| (0..13).map(of).collect::<Vec<_>>();
    let declared = names(&|i| format!("P{i}, T{i}, U{i}")).join(", ");
    let taken = names(&|i| format!("t{i}: T{i}, u{i}: U{i}")).join(", ");
    let equal = names(&|i| format!("P{i} == T{i}? && P{i} == U{i}?")).join(" && ");
    cases(&format!(
        "const fn a<R, V, {declared}>(x: V, {taken}) -> R requires R == V? && {equal} => x
const fn b<R, V, {declared}>(x: V, {taken}) -> R requires {equal} && R == V? => x
const fn c<R, V, {declared}>(x: V, {taken}) -> R requires {equal} && R == T0? => x #! type/type.mismatch EXPR-5
"
    ));
}

/// TYPE-10, TYPE-11, GEN-13, GEN-3b.5: a size and a value argument are parts of a type,
/// so equal types have equal ones (#4395).
#[test]
fn equal_types_have_equal_sizes_and_value_arguments() {
    cases(
        "struct Grid<const K: i64> { cell: i64 }
struct Scale<const K: f64> { cell: i64 }
const fn a<P, T, const N: i64, const M: i64>(x: list<T, N>) -> P requires P == list<T, N> && P == list<T, M> && N != M => x #! type/type.mismatch EXPR-5
const fn b<P, T, const N: i64, const M: i64>(x: list<T, N>) -> P requires N != M && P == list<T, M> && P == list<T, N> => x #! type/type.mismatch EXPR-5
const fn c<P, T, const N: i64, const M: i64>(x: list<T, N>) -> P requires P == list<T, N> && P == list<T, M> => x
const fn d<P, T, const N: i64, const M: i64>(x: list<T, M>) -> list<T, N> requires P == list<T, N> && P == list<T, M> => x
const fn e<P, const N: i64, const M: i64>(x: Grid<N>) -> P requires P == Grid<N> && P == Grid<M> && N != M => x #! type/type.mismatch EXPR-5
const fn f<P, const N: i64, const M: i64>(x: Grid<N>) -> P requires P == Grid<N> && P == Grid<M> && !(N in {M, 7}) => x #! type/type.mismatch EXPR-5
const fn g<P, T, const N: i64>(x: list<T, N>) -> P requires P == list<T, N> && P == list<T, 2> && N != 2 => x #! type/type.mismatch EXPR-5
const fn h<P, Q, T, const N: i64>(x: list<T, N>) -> P requires P == list<T, N> && P == list<T, 2> && Q == Grid<N> && Q == Grid<3> => x #! type/type.mismatch EXPR-5
const fn i<P, T, const N: i64, const M: i64>(x: list<T, N>) -> P requires P == list<T, N> && N != M => x
const fn m<P, R, V, T, const N: i64, const M: i64>(x: V) -> R requires P == rolling_window<T, N> && P == rolling_window<T, M> && N != M && R == V? => x #! type/type.mismatch EXPR-5
const fn n<P, R, V, T, const N: i64, const M: i64>(x: V) -> R requires P == rolling_window<T, N, N> && P == rolling_window<T, M> && N == M && R == V? => x
const fn k<P, T, const N: i64, const M: i64>(x: list<T, N>) -> P requires P == list<T, N> && P == list<T, M> && N == 2 && M == 3 => x #! type/type.mismatch EXPR-5
const fn l<P, Q, T, const N: i64, const M: i64>(x: Q) -> P requires P == list<T, N> && Q == list<T, M> && N == M => x
const fn j<P, const N: f64, const M: f64>(x: Scale<N>) -> P requires P == Scale<N> && P == Scale<M> && N != M => x
",
    );
}

/// GEN-13d, GEN-3b.5: a type too large to put in place is not known, and
/// does not show that a condition fails (#4395).
#[test]
fn a_type_too_large_to_make_denies_nothing() {
    let places = vec!["i64"; 5999].join(", ");
    cases(&format!(
        "const fn a<P, T, U, V, R>(x: V, u: U) -> R requires T == tuple<U, {places}> && P == list<T> && P != str && R == V? => x
"
    ));
}

/// GEN-3b.5, GEN-7d, GEN-10: repeated names of a long constant share
/// storage and still connect both parameters for denial (#4989).
#[test]
fn repeated_long_values_still_rule_out_a_conversion() {
    let text = "x".repeat(700_000);
    let terms = vec!["S == big && big == T"; 24].join(" && ");
    cases(&format!(
        "const big: str = \"{text}\"
const fn accept<R, V, const S: str, const T: str>(x: V) -> R requires R == V? && {terms} => x
const fn deny<R, V, const S: str, const T: str>(x: V) -> R requires R == V? && {terms} && S != T => x #! type/type.mismatch EXPR-5
"
    ));
}

/// GEN-3b.5, GEN-7d: Tag holds S once. Projecting that one copy fits,
/// and the denied equality leaves no conversion evidence (#4989).
#[test]
fn a_single_long_argument_still_denies_a_conversion() {
    let text = "x".repeat(400_000);
    cases(&format!(
        "const big: str = \"{text}\"
struct Tag<const S: str> {{ v: i64 }}
const fn deny<R, V, P, const S: str>(x: V) -> R requires S == big && P == Tag<S> && P != Tag<big> && R == V? => x #! type/type.mismatch EXPR-5
"
    ));
}

/// GEN-3b.5, GEN-7d: a repeated long argument must not hide the last
/// admissible type or an empty domain in a connected group (#4989).
#[test]
fn a_shared_long_argument_preserves_trial_exclusions() {
    let text = "x".repeat(350_000);
    let linked = "P == Tag<big> && T in {i64, str} && P != T";
    cases(&format!(
        "const big: str = \"{text}\"
struct Tag<const S: str> {{ v: i64 }}
const fn deny<R, V, P, T>(x: V) -> R requires R == V? && {linked} && T != i64 && T != str => x #! type/type.mismatch EXPR-5
const fn accept<P, T>(x: i64) -> T requires {linked} && T != str => x
"
    ));
}

/// GEN-3e, GEN-7d: independent finite choices leave the same struct
/// and field available when its arguments name a long text (#4989).
#[test]
fn a_struct_with_repeated_text_keeps_its_field_across_trials() {
    let text = "x".repeat(40_000);
    cases(&format!(
        "const big: str = \"{text}\"
struct Quad<const A: str, const B: str, const C: str, const D: str> {{ value: i64 }}
const fn read_value<P, T, U>(x: P) -> i64 requires P == Quad<big, big, big, big> && T in {{i64, str}} && U in {{i64, str}} => x.value
"
    ));
}
