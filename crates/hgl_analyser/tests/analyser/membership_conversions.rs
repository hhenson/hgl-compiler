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
