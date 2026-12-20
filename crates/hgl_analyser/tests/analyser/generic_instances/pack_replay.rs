//! GEN-7, GEN-10: generic graph calls replay provisional inputs,
//! dependent constants and callbacks once their places settle.

use super::{
    Argument, Checked, ConstantValue, NONE, body, first_call, instance_called_by, late,
    late_pack_call, late_written_call,
};

/// GEN-2b, TYPE-5: each nested constructor received a provisional
/// type from its place, so neither gets an independent field pass.
#[test]
fn settled_pack_infers_through_two_provisional_constructors() {
    let declaration = "struct Item<A> { first: A\n note: str? }\nconst fn f<U, ...Ps>(a: tuple<Item<Item<U>>, ...Ps>, b: tuple<...Ps>) -> bool requires U != i64 => true";
    let call = "f((Item(first: Item(first: chosen, note: null), note: null), 1), (1,))";
    let good = late_pack_call(declaration, "\"ok\"", call);
    assert_eq!(good.summary(), NONE, "{}", good.report);
    let bad = late_pack_call(declaration, "1", call);
    assert_eq!(
        bad.summary(),
        ["m.hgl:12:24 constraint/requires.unmet GEN-3"],
        "{}",
        bad.report
    );
}

/// GEN-2b, GEN-3, TYPE-5: the first field determines U even though
/// the second needs a sibling parameter to supply its pack.
fn paired_fields(chosen: &str, ty: &str, value: &str) -> Checked {
    late(&format!(
        "struct Pair<A, B> {{ first: A\n second: B }}\n\
         const fn f<U, ...Ps, ...As>(a: tuple<Pair<U, {ty}>, ...As>, b: tuple<...Ps>, c: tuple<...As>) -> bool requires U != i64 => true\n\
         fn wrapper<T>(const input: T) -> bool {{\n\
             let m: i64? = 1\n\
             let chosen = if predicate(input) {{ {chosen} }}\n\
             let late_m = if predicate(input) {{ m }}\n\
             return f((Pair(first: chosen, second: {value}), 1), (late_m,), (1,))\n\
         }}\n\
         fn run_it() -> bool => wrapper(1)\n"
    ))
}

/// TYPE-5, EXPR-9, ERR-2: a contextual field cannot erase a useful one.
#[test]
fn settled_pack_keeps_fields_beside_contextual_aggregates() {
    for (ty, value) in [
        ("list<tuple<...Ps>?>", "[null]"),
        ("list<tuple<...Ps>?>", "[]"),
        ("dict<str, tuple<...Ps>?>", "[\"k\": null]"),
        ("result<tuple<...Ps>?, error>", "ok(null)"),
    ] {
        let good = paired_fields("\"ok\"", ty, value);
        assert_eq!(good.summary(), NONE, "{value}\n{}", good.report);
        let bad = paired_fields("1", ty, value);
        assert_eq!(
            bad.summary(),
            ["m.hgl:14:24 constraint/requires.unmet GEN-3"],
            "{value}\n{}",
            bad.report
        );
    }
}

/// GEN-2d, GEN-3c.3: a default can unlock the value equality even
/// when no type pack needs further inference.
#[test]
fn settled_pack_rechecks_an_equality_after_an_ordinary_default() {
    for (generics, tag, arguments) in [(", ...Ps", "tag: tuple<...Ps>, ", "(1,), "), ("", "", "")] {
        let signature = format!(
            "const fn f<U, const x: U = 0, const y: U{generics}>({tag}a: U) -> U requires y == x && U != i64 => y"
        );
        let checked = late_written_call(&signature, "1", &format!("f({arguments}chosen)"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:24 constraint/requires.unmet GEN-3"],
            "{signature}\n{}",
            checked.report
        );
    }
}

/// GEN-13, EXPR-5: after the defaulted member is copied by equality,
/// the call has a concrete result that cannot be used as an i64.
#[test]
fn settled_pack_checks_a_result_after_copying_an_enum_default() {
    let checked = late(concat!(
        "enum Side { buy, sell }\n",
        "const fn f<U, const x: U = .buy, const y: U, ...Ps>(tag: tuple<...Ps>, a: U) -> U requires y == x => y\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { Side.sell }\n",
        "    let out = f((1,), chosen)\n",
        "    let bad: i64 = out\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-13: a list literal supplies no size of its own.
fn sized_literal(given: &str, copy: bool) -> Checked {
    let (extra, equality, result) = if copy {
        (", const y: list<U, N>", " && y == x", "y")
    } else {
        ("", "", "x")
    };
    late_written_call(
        &format!(
            "const fn f<U, const N: i64 = 2, const x: list<U, N>{extra}, ...Ps>(tag: tuple<...Ps>) -> list<U, N> requires any T in types(Ps) {{ T == U }}{equality} => {result}"
        ),
        "1",
        &format!("f((chosen,), x: {given})"),
    )
}

/// GEN-13, TYPE-10: fit every literal after the size default applies.
#[test]
fn settled_pack_rejects_literals_that_miss_the_size_default() {
    for given in ["[]", "[10, 20, 30]"] {
        let checked = sized_literal(given, false);
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:24 type/type.mismatch TYPE-10"],
            "{given}\n{}",
            checked.report
        );
    }
}

/// GEN-3c.3, GEN-13: both the source and the copy must be evaluated.
fn check_sized_literal(copy: bool) {
    let checked = sized_literal("[10, 20]", copy);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    for argument in &arguments[2..arguments.len() - 1] {
        assert!(
            matches!(argument, Argument::Constant(c) if matches!(&c.value, ConstantValue::List(entries)
            if matches!(entries.as_slice(), [ConstantValue::Int(10), ConstantValue::Int(20)]))),
            "{arguments:?}"
        );
    }
}

/// GEN-13, TYPE-10: the fitted list is ready for emission.
#[test]
fn settled_pack_evaluates_a_list_after_its_size_defaults() {
    check_sized_literal(false);
}

/// GEN-3c.3: a dependent value equality receives the fitted list.
#[test]
fn settled_pack_propagates_a_list_after_its_size_defaults() {
    check_sized_literal(true);
}

/// GEN-10, GEN-13: explicit pack entries cannot occupy later value slots.
#[test]
fn settled_pack_distinguishes_explicit_types_from_a_default_after_the_pack() {
    for call in [
        "f<i64, i64, i64>(chosen, null, 1, 2, 3)",
        "f<i64>(chosen, null, 1)",
    ] {
        let checked = late_written_call(
            "const fn f<...Ps, U, const fallback: U = 0>(a: U, b: U?, xs: ...Ps) -> U => fallback",
            "\"x\"",
            call,
        );
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:24 type/type.mismatch GEN-13"],
            "{call}\n{}",
            checked.report
        );
    }
}

/// FN-17, GEN-10b, EXPR-5: a witness can leave U for a written
/// constant to decide. Its callback and the result still need fitting.
#[test]
fn settled_pack_completes_a_callback_from_a_written_fallback() {
    let program = concat!(
        "const fn f<U, const x: U, ...Ps>(cb: const fn(U) -> U, xs: ...Ps) -> U requires any T in types(Ps) { T in {i64, tuple<U, i64>} } => cb(x)\n",
        "fn g<T>(const input: T) -> str {\n",
        "    let out = f(fn(v) => v + 1, 99, x: 1)\n",
        "    return out\n",
        "}\n",
        "fn run_it() -> str => g(1)\n",
    );
    let good = late(&program.replace("-> str", "-> i64"));
    assert_eq!(good.summary(), NONE, "{}", good.report);
    let instance = instance_called_by(&good, body(&good, "run_it"));
    let (_, _, generics, _) = first_call(&instance);
    assert!(
        matches!(&generics[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Int(1))),
        "{generics:?}"
    );
    let checked = late(program);
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:23 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// FN-17, OPS-2: a tuple pack supplies the callback parameter's type.
#[test]
fn settled_pack_checks_the_body_of_an_unannotated_callback() {
    let signature = "const fn f<...Ps>(tag: tuple<...Ps>, cb: const fn(tuple<...Ps>) -> bool) -> bool => cb(tag)";
    let bad = late_pack_call(signature, "1", "f((chosen,), fn(t) => t[0] == \"bad\")");
    assert_eq!(
        bad.summary(),
        ["m.hgl:10:24 operator/operator.no_candidate OPS-2"],
        "{}",
        bad.report
    );
    let good = late_pack_call(signature, "1", "f((chosen,), fn(t) => t[0] == 1)");
    assert_eq!(good.summary(), NONE, "{}", good.report);
}

/// GEN-2, GEN-10b, EXPR-9: a reserved witness for U does not stop
/// an independent V from providing an empty list's element type.
#[test]
fn settled_pack_uses_independent_parts_of_written_constants() {
    let checked = late_written_call(
        "const fn f<U, V, const x: tuple<U, V>, ...Ps>(tag: tuple<...Ps>, extra: list<V>) -> i64 requires any T in types(Ps) { T == U } => 1",
        "1",
        "f((chosen,), [], x: (1, 2))",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
