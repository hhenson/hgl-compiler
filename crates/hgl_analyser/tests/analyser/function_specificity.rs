//! GEN-5 and GEN-12: two candidates whose callback parameters are both
//! function types with a result are ranked part by part (#851).

use crate::common;

use common::{module, selected};

/// GEN-5: "Concrete types outrank variables". GEN-12: "Compare
/// structural specificity component by component". `fn(i64) -> R` is
/// compared with `fn(T) -> R` by its parameters and result, so the
/// candidate concrete in the callback's input and in `a` is selected for
/// a named and an anonymous callback alike.
#[test]
fn function_types_with_results_are_compared_part_by_part() {
    let checked = module(concat!(
        "fn plus_one(value: i64) -> i64 => value + 1\n",
        "operator m12<T, R>(f: fn(T) -> R, a: T) -> R\n",
        "impl fn m12<R>(f: fn(i64) -> R, a: i64) -> R => f(a + 100)\n",
        "impl fn m12<T, R>(f: fn(T) -> R, a: T) -> R => f(a)\n",
        "fn p1(a: i64) { m12(plus_one, a) }\n",
        "fn p3(a: i64) { m12(fn(x) -> i64 => x + 1, a) }\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let concrete = "m12(fn(i64) -> R, i64)";
    assert_eq!(selected(&checked, "p1"), [concrete]);
    assert_eq!(selected(&checked, "p3"), [concrete]);
}

/// GEN-5's anonymous-function sentence ranks `fn(i64) -> R` above
/// `fn(i64)` for a callback whose result is unwritten; GEN-12 ranks it
/// above `fn(T) -> R` for its concrete parts. Two callbacks whose values
/// are kept are compared the same way.
#[test]
fn a_concrete_valued_callback_outranks_a_void_and_a_generic_one() {
    let checked = module(concat!(
        "operator m12<T, R>(f: fn(T) -> R, a: T) -> R\n",
        "impl fn m12<R>(f: fn(i64) -> R, a: i64) -> R => f(a + 100)\n",
        "impl fn m12(f: fn(i64), a: i64) => f(a)\n",
        "impl fn m12<T, R>(f: fn(T) -> R, a: T) -> R => f(a)\n",
        "operator two<T, R>(f: fn(T) -> R, g: fn(T) -> R, a: T) -> R\n",
        "impl fn two<R>(f: fn(i64) -> R, g: fn(i64) -> R, a: i64) -> R => g(a + 100)\n",
        "impl fn two<T, R>(f: fn(T) -> R, g: fn(T) -> R, a: T) -> R => f(a)\n",
        "fn p2(a: i64) { m12(fn(x) => x + 1, a) }\n",
        "fn p4(a: i64) { two(fn(x) => x + 1, fn(y) => y * 2, a) }\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "p2"), ["m12(fn(i64) -> R, i64)"]);
    assert_eq!(
        selected(&checked, "p4"),
        ["two(fn(i64) -> R, fn(i64) -> R, i64)"]
    );
}
