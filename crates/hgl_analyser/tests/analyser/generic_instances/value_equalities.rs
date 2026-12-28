//! A value equality of a `requires` that links two `any` patterns over a pack
//! which settles only in a graph instance (GEN-3c, GEN-10b).

use super::*;

/// Checks that a call of `f` with `condition` settles `N` as 2 from the
/// first list, `M` as `size` from the second, and `U`, the element type of the
/// empty list, as `bool`.
fn check_linked(condition: &str, size: i64) {
    let checked = late(&format!(
        "native const fn f<U, const N: i64, const M: i64, ...Ps>(tag: tuple<...Ps>, extra: list<U>) -> bool\n\
         requires {condition}\n\
         fn wrapper<T>(const input: T, first: list<i64, 2>, second: list<i64, {size}>) -> bool {{\n\
         let chosen = if predicate(input) {{ 1 }}\n\
         return f((chosen, first, (second, true)), [])\n\
         }}\n\
         fn run_it(first: list<i64, 2>, second: list<i64, {size}>) -> bool => wrapper(1, first, second)\n"
    ));
    assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[0], Argument::Type(ty) if ty.to_string() == "bool"),
        "{condition}\n{arguments:?}"
    );
    for (argument, size) in arguments[1..3].iter().zip([2, size]) {
        assert!(
            matches!(argument, Argument::Constant(c) if matches!(c.value, ConstantValue::Int(value) if value == size)),
            "{condition}\n{arguments:?}"
        );
    }
}

const FIRST: &str = "any T in types(Ps) { T == list<i64, N> }";
const LAST: &str = "any T in types(Ps) { T == tuple<list<i64, M>, U> }";

/// GEN-3c.3, GEN-10b: a value equality connects two witnesses;
/// only the last witness supplies the type of the empty list.
#[test]
fn settled_pack_reaches_a_place_through_a_value_equality() {
    check_linked(&format!("{FIRST} && M == N && {LAST}"), 2);
}

/// GEN-3c.3, GEN-10b, EXPR-9: a value equality with a computed side
/// connects two witnesses as one of two parameters does, with its sides and
/// the conjuncts in any order.
#[test]
fn settled_pack_reaches_a_place_through_a_computed_equality() {
    for condition in [
        format!("{FIRST} && M == N + 1 && {LAST}"),
        format!("{FIRST} && N + 1 == M && {LAST}"),
        format!("{FIRST} && (M) == (N + 1) && {LAST}"),
        format!("{LAST} && M == N + 1 && {FIRST}"),
    ] {
        check_linked(&condition, 3);
    }
}
