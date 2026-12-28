//! A value equality of a `requires` that links two `any` patterns over a pack
//! which settles only in a graph instance (GEN-3c, GEN-10b).

use super::*;

/// GEN-3c.3, GEN-10b: a value equality connects two witnesses;
/// only the last witness supplies the type of the empty list.
#[test]
fn settled_pack_reaches_a_place_through_a_value_equality() {
    let checked = late(concat!(
        "native const fn f<U, const N: i64, const M: i64, ...Ps>(tag: tuple<...Ps>, extra: list<U>) -> bool\n",
        "    requires any T in types(Ps) { T == list<i64, N> } && M == N\n",
        "        && any T in types(Ps) { T == tuple<list<i64, M>, U> }\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, pair, (pair, true)), [])\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[0], Argument::Type(ty) if ty.to_string() == "bool"),
        "{arguments:?}"
    );
}

/// GEN-3c.3, GEN-10b, EXPR-9: a value equality with a computed side
/// connects two witnesses as one of two parameters does, with its sides and
/// the conjuncts in any order.
#[test]
fn settled_pack_reaches_a_place_through_a_computed_equality() {
    let first = "any T in types(Ps) { T == list<i64, N> }";
    let last = "any T in types(Ps) { T == tuple<list<i64, M>, U> }";
    for condition in [
        format!("{first} && M == N + 1 && {last}"),
        format!("{first} && N + 1 == M && {last}"),
        format!("{first} && (M) == (N + 1) && {last}"),
        format!("{last} && M == N + 1 && {first}"),
    ] {
        let mut source = format!(
            "native const fn f<U, const N: i64, const M: i64, ...Ps>(tag: tuple<...Ps>, extra: list<U>) -> bool requires {condition}\n"
        );
        source.push_str(concat!(
            "fn wrapper<T>(const input: T, pair: list<i64, 2>, triple: list<i64, 3>) -> bool {\n",
            "    let chosen = if predicate(input) { 1 }\n",
            "    return f((chosen, pair, (triple, true)), [])\n",
            "}\n",
            "fn run_it(pair: list<i64, 2>, triple: list<i64, 3>) -> bool => wrapper(1, pair, triple)\n",
        ));
        let checked = late(&source);
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "run_it"));
        let (_, _, arguments, _) = first_call(&instance);
        assert!(
            matches!(&arguments[0], Argument::Type(ty) if ty.to_string() == "bool"),
            "{condition}\n{arguments:?}"
        );
        for (argument, size) in arguments[1..3].iter().zip([2, 3]) {
            assert!(
                matches!(argument, Argument::Constant(c) if matches!(c.value, ConstantValue::Int(value) if value == size)),
                "{condition}\n{arguments:?}"
            );
        }
    }
}
