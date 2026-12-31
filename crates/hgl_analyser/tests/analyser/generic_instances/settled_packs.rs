//! Calls with type packs whose members settle late in a graph instance,
//! and the helpers that build such programs (GEN-2b, GEN-7, GEN-10).

use super::{
    Argument, Callee, Checked, ConstantValue, ExprKind, NONE, body, common, first_call,
    instance_called_by, module, walk_statements,
};

pub(super) const LATE_PREAMBLE: &str = concat!(
    "operator predicate<T>(input: T) -> bool\n",
    "impl const fn predicate<T>(input: T) -> bool => true\n",
    "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
);

/// Checks a program built from `LATE_PREAMBLE` and `rest`.
pub(super) fn late(rest: &str) -> common::Checked {
    module(&format!("{LATE_PREAMBLE}{rest}"))
}

/// Check a call whose argument comes from a generic graph (GEN-7).
pub(super) fn late_pack_call(declaration: &str, chosen: &str, call: &str) -> Checked {
    module(&late_pack_source(declaration, chosen, call))
}

/// The graph reading, also used beside a direct call in pack replay tests.
pub(super) fn late_pack_source(declaration: &str, chosen: &str, call: &str) -> String {
    late_graph_source(declaration, chosen, "bool", &format!("return {call}"))
}

/// GEN-7: check a graph with arbitrary statements and result type.
pub(super) fn late_graph_body(
    declaration: &str,
    chosen: &str,
    result: &str,
    statements: &str,
) -> Checked {
    module(&late_graph_source(declaration, chosen, result, statements))
}

/// GEN-7, CTRL-13: select the temporal condition in wrapper<i64>.
fn late_graph_source(declaration: &str, chosen: &str, result: &str, statements: &str) -> String {
    format!(
        "{LATE_PREAMBLE}{declaration}\n\
         fn wrapper<T>(const input: T) -> {result} {{\n\
             let chosen = if predicate(input) {{ {chosen} }}\n\
             {statements}\n\
         }}\n\
         fn run_it() -> {result} => wrapper(1)\n"
    )
}

/// GEN-13: the tuple pack is already known when a contextual null
/// waits for the same type as the fallback.
fn pack_with_default(chosen: &str, call: &str) -> Checked {
    late(&format!(
        "const fn with_default<U, const fallback: U = 0, ...Ps>(tag: tuple<...Ps>, a: U, b: U?) -> U => fallback\n\
         fn wrapper<T>(const input: T) -> bool {{\n\
             let chosen = if predicate(input) {{ {chosen} }}\n\
             let copied = {call}\n\
             return true\n\
         }}\n\
         fn run_it() -> bool => wrapper(1)\n"
    ))
}

/// GEN-13: a contextual argument cannot hide an invalid default.
#[test]
fn settled_pack_checks_a_dependent_default_beside_null() {
    let checked = pack_with_default("\"x\"", "with_default((1,), chosen, null)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 type/type.mismatch GEN-13"],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("leaves `fallback` to its default"));
}

/// GEN-13, EXPR-5: the default must become a constant of the settled type.
#[test]
fn settled_pack_reads_the_dependent_default_as_a_float() {
    let checked = pack_with_default("2.5", "with_default((1,), chosen, null)");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    let [Argument::Type(ty), Argument::Constant(fallback), _] = arguments.as_slice() else {
        panic!("expected the settled call, got {arguments:?}");
    };
    assert_eq!(ty.to_string(), "f64");
    assert!(
        matches!(fallback.value, ConstantValue::Float(0.0)),
        "{fallback:?}"
    );
}

/// GEN-13: a written value must not be replaced by the omitted default.
#[test]
fn settled_pack_keeps_a_written_fallback_beside_null() {
    let checked = pack_with_default("2.5", "with_default((1,), chosen, null, fallback: 3.5)");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Float(3.5))),
        "{arguments:?}"
    );
}

/// GEN-2d, GEN-13: checking the fallback again must preserve the
/// length inferred from the list, even though N also has a default.
#[test]
fn settled_pack_keeps_inferred_values_when_rechecking_a_default() {
    let checked = late(concat!(
        "const fn f<U, const fallback: U = 0, const N: i64 = 3, ...Ps>(tag: tuple<...Ps>, a: U, pair: list<i64, N>, b: U?) -> U => fallback\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        "    let copied = f((1,), chosen, pair, null)\n",
        "    return true\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[2], Argument::Constant(c) if matches!(c.value, ConstantValue::Int(2))),
        "{arguments:?}"
    );
}

/// GEN-7, GEN-10, TYPE-14: a non-generic graph has no instance
/// that could replay the null beside the named value pack.
#[test]
fn settled_pack_retains_no_context_in_a_non_generic_graph() {
    let checked = module(concat!(
        "const fn f<...Ps>(tag: tuple<...Ps>?, xs: ...{Ps}) -> bool => true\n",
        "fn run_it() -> bool => f(null, item: 1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut calls = 0;
    walk_statements(&body(&checked, "run_it").statements, &mut |value| {
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    contextual,
                    type_packs,
                    ..
                },
            ..
        } = &value.kind
            && !type_packs.is_empty()
        {
            assert!(contextual.is_empty(), "{contextual:?}");
            calls += 1;
        }
    });
    assert_eq!(calls, 1);
}

/// GEN-2b, TYPE-14: the first tuple gives the second its element types.
#[test]
fn settled_pack_checks_a_contextual_tuple_member() {
    let checked = late_pack_call(
        "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool => true",
        "1",
        "f((chosen, 1), (null, 1))",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/type.mismatch TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10, EXPR-9: contextual leaves inside a collection
/// cannot prevent the late pack from being judged.
#[test]
fn settled_pack_replays_nested_collections() {
    for (ty, literal) in [
        ("list<tuple<...Ps>?>", "[null]"),
        ("list<list<tuple<...Ps>>>", "[[]]"),
        ("dict<str, tuple<...Ps>?>", "{\"k\": null}"),
    ] {
        let declaration = format!(
            "const fn f<...Ps>(tag: tuple<...Ps>, extra: {ty}) -> bool requires each T in types(Ps) {{ T == str }} => true"
        );
        let checked = late_pack_call(&declaration, "1", &format!("f((chosen,), {literal})"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
            "{literal}\n{}",
            checked.report
        );
        let checked = late_pack_call(&declaration, "(\"a\",)", &format!("f(chosen, {literal})"));
        assert_eq!(checked.summary(), NONE, "{literal}\n{}", checked.report);
    }
}

/// GEN-3, GEN-10b: an implied enum member inside a list needs the witness.
#[test]
fn settled_pack_replays_an_implied_member_in_a_list() {
    let declaration = "enum Side { buy, sell }\nnative const fn f<U, ...Ps>(tag: tuple<...Ps>, extra: list<U>) -> bool requires any T in types(Ps) { T == tuple<U, i64> }";
    let checked = late_pack_call(declaration, "(Side.buy, 1)", "f((chosen,), [.buy])");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let checked = late_pack_call(declaration, "1", "f((chosen,), [.buy])");
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, TYPE-5: a constructor with a contextual field can wait.
#[test]
fn settled_pack_replays_a_contextual_constructor() {
    let declaration = "struct Boxed<X> { value: X }\nconst fn f<...Ps>(tag: tuple<...Ps>, extra: Boxed<tuple<...Ps>?>) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "1", "f((chosen,), Boxed(value: null))");
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10, FN-8: a list of nulls contributes no tuple capture.
#[test]
fn settled_pack_uses_values_beside_a_contextual_list() {
    let declaration = "const fn f<...Ps>(tags: list<tuple<...Ps>?>, xs: ...{Ps}) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "1", "f([null], item: chosen)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-12: a composite can decide U while waiting for Ps.
#[test]
fn settled_pack_keeps_evidence_beside_a_contextual_leaf() {
    let declaration = "const fn f<U, ...Ps>(tag: tuple<...Ps>, extra: tuple<U, tuple<...Ps>?>) -> bool requires U == str => true";
    let checked = late_pack_call(declaration, "1", "f((chosen,), (chosen, null))");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-12, GEN-3: a later concrete tuple cannot decide the earlier pack.
#[test]
fn settled_pack_judges_the_first_whole_tuple() {
    let checked = late_pack_call(
        "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool requires each T in types(Ps) { T == str } => true",
        "(1,)",
        "f(chosen, (1,))",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-12: the earlier parameter wins even if it is written last.
#[test]
fn settled_pack_fits_the_second_tuple_to_the_first() {
    let checked = late_pack_call(
        "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool => true",
        "(1,)",
        "f(b: (\"x\",), a: chosen)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("this element of the tuple is `i64`"),
        "{}",
        checked.report
    );
}

/// GEN-13, TYPE-10: a written constant must fit the witnessed length.
#[test]
fn settled_pack_checks_a_written_dependent_list() {
    let checked = late(concat!(
        "const fn f<const N: i64, const xs: list<i64, N> = [], ...Ps>(tag: tuple<...Ps>) -> bool requires any T in types(Ps) { T == list<i64, N> } => true\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, pair), xs: [1, 2, 3])\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:42 type/type.mismatch TYPE-10"],
        "{}",
        checked.report
    );
}

/// GEN-13, TYPE-14: a written null is checked at the inferred type.
#[test]
fn settled_pack_checks_a_written_dependent_null() {
    let checked = pack_with_default("2.5", "with_default((1,), chosen, null, fallback: null)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 type/type.mismatch TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-8, GEN-13: the explicit prefix leaves the dependent default open.
#[test]
fn settled_pack_recovers_a_default_after_explicit_types() {
    let checked = late(concat!(
        "const fn f<K, U, const fallback: U = 0, ...Ps>(tag: tuple<...Ps>, a: U, b: U?) -> U => fallback\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { \"x\" }\n",
        "    let copied = f<i64>((1,), chosen, null)\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 type/type.mismatch GEN-13"],
        "{}",
        checked.report
    );
}

/// GEN-3, EXPR-9: an unrelated equality or a comparison cannot bind U.
#[test]
fn settled_pack_requires_a_binding_path_to_the_empty_list() {
    for (params, condition) in [("U", "U != i64"), ("U, V", "U == V")] {
        let declaration = format!(
            "const fn f<{params}, ...Ps>(tags: list<U>, xs: ...Ps) -> bool requires {condition} => true"
        );
        let checked = late_pack_call(&declaration, "1", "f([], 1)");
        assert_eq!(
            checked.summary(),
            ["m.hgl:8:10 type/sequence.context_type EXPR-9"],
            "{condition}\n{}",
            checked.report
        );
    }
}

/// GEN-8, GEN-2d: only the unresolved type needs a caller-supplied value.
#[test]
fn settled_pack_names_only_the_missing_input() {
    let checked = late(concat!(
        "const fn f<U, const fallback: U = 0, ...Ps>(tag: tuple<...Ps>) -> U => fallback\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = f((chosen,))\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("leaves `U` unresolved"),
        "{}",
        checked.report
    );
}

/// GEN-8, GEN-13: a generic prefix and a named dependent value
/// on the same call both survive settlement.
#[test]
fn settled_pack_recovers_written_values_after_explicit_types() {
    let checked = late(concat!(
        "const fn f<K, U, const fallback: U = 0, ...Ps>(tag: tuple<...Ps>, a: U, b: U?) -> U => fallback\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        "    let copied = f<i64>((1,), chosen, null, fallback: null)\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 type/type.mismatch TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-10, EXPR-8: a nested tuple can be the only source of a
/// pack when a sibling position needs that same pack.
#[test]
fn settled_pack_keeps_a_nested_tuple_beside_null() {
    let checked = late_pack_call(
        "const fn f<...Ps>(arg: tuple<tuple<...Ps>, tuple<...Ps>?>) -> bool requires each T in types(Ps) { T == str } => true",
        "(1,)",
        "f((chosen, null))",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10, ERR-2: the payload of a result tag waits for its pack.
#[test]
fn settled_pack_judges_the_call_beside_a_result_tag() {
    let declaration = "const fn f<...Ps>(tag: tuple<...Ps>, extra: result<tuple<...Ps>?, error>) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "1", "f((chosen,), ok(null))");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// EXPR-9: nesting alone does not give a list an element type.
#[test]
fn settled_pack_keeps_the_error_for_an_untyped_nested_list() {
    for (ty, leaf, column) in [
        ("list<tuple<...Ps>?>", "[null]", 10),
        ("list<list<tuple<...Ps>>>", "[[]]", 11),
    ] {
        let declaration = format!("const fn f<...Ps>(arg: {ty}) -> bool => true");
        let checked = late_pack_call(&declaration, "1", &format!("f({leaf})"));
        assert_eq!(
            checked.summary(),
            [format!(
                "m.hgl:8:{column} type/sequence.context_type EXPR-9"
            )],
            "{leaf}\n{}",
            checked.report
        );
    }
}

/// GEN-10b: a witness can supply the last unknown in a second equality.
#[test]
fn settled_pack_follows_binding_paths_to_a_contextual_type() {
    for (params, condition) in [
        (
            "U, V",
            "U == V && any T in types(Ps) { T == tuple<V, i64> }",
        ),
        ("U", "any T in types(Ps) { T in {tuple<U, i64>} }"),
    ] {
        let declaration = format!(
            "native const fn f<{params}, ...Ps>(tags: list<U>, xs: ...Ps) -> bool requires {condition}"
        );
        let checked = late_pack_call(&declaration, "(1, 1)", "f([], chosen)");
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
}

/// GEN-10, FN-8: an actual tuple still decides the pack when a
/// nullable sibling of that tuple needs context.
#[test]
fn settled_pack_uses_a_nested_tuple_before_values() {
    let checked = late_pack_call(
        "const fn f<...Ps>(tag: tuple<tuple<...Ps>, tuple<...Ps>?>, xs: ...Ps) -> bool => true",
        "(1,)",
        "f((chosen, null), \"x\")",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("the parameter `xs` is `i64`"),
        "{}",
        checked.report
    );
}

/// GEN-10b, EXPR-9: a comparison in an any cannot bind a generic.
#[test]
fn settled_pack_does_not_infer_from_a_nonbinding_any() {
    let checked = late_pack_call(
        "native const fn f<U, ...Ps>(tags: list<U>, xs: ...Ps) -> bool requires any T in types(Ps) { T != U }",
        "1",
        "f([], 1)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:10 type/sequence.context_type EXPR-9"],
        "{}",
        checked.report
    );
}

/// GEN-2b, TYPE-14: an earlier contextual tuple leaves room for
/// a later whole tuple to supply the types.
#[test]
fn settled_pack_fits_a_contextual_tuple_before_a_whole_tuple() {
    let checked = late_pack_call(
        "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool => true",
        "(1, 1)",
        "f((null, 1), chosen)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/type.mismatch TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-10, TYPE-14: the right argument supplies the width
/// and context for null. The left pack still supplies evidence.
#[test]
fn settled_pack_splits_a_tuple_with_a_contextual_suffix() {
    for (chosen, right, expected) in [
        (
            "1",
            "maybe",
            &["m.hgl:11:24 constraint/requires.unmet GEN-3"][..],
        ),
        (
            "\"a\"",
            "1",
            &["m.hgl:11:24 type/type.mismatch TYPE-14"][..],
        ),
        ("\"a\"", "maybe", &NONE[..]),
    ] {
        let checked = late(&format!(
            "const fn f<...As, ...Ps>(joined: tuple<...As, ...Ps>, right: tuple<...Ps>) -> bool requires each T in types(As) {{ T == str }} => true\n\
             fn wrapper<T>(const input: T) -> bool {{\n\
                 let maybe: str? = \"a\"\n\
                 let chosen = if predicate(input) {{ {chosen} }}\n\
                 return f((chosen, null), ({right},))\n\
             }}\n\
             fn run_it() -> bool => wrapper(1)\n"
        ));
        assert_eq!(
            checked.summary(),
            expected,
            "{chosen}, {right}\n{}",
            checked.report
        );
    }
}

/// GEN-2b, GEN-3: a scalar preceding a contextual expansion has
/// independent evidence, even when the pack itself settles later.
#[test]
fn settled_pack_keeps_the_scalar_before_a_contextual_suffix() {
    for (chosen, expected) in [
        ("\"a\"", &NONE[..]),
        ("1", &["m.hgl:12:24 constraint/requires.unmet GEN-3"][..]),
    ] {
        let checked = late(&format!(
            "const fn f<U, ...Ps>(a: tuple<U, ...Ps>, b: tuple<...Ps>) -> bool requires U != i64 => true\n\
             fn wrapper<T>(const input: T) -> bool {{\n\
                 let maybe: i64? = 1\n\
                 let chosen = if predicate(input) {{ {chosen} }}\n\
                 let late_m = if predicate(input) {{ maybe }}\n\
                 return f((chosen, null), (late_m,))\n\
             }}\n\
             fn run_it() -> bool => wrapper(1)\n"
        ));
        assert_eq!(checked.summary(), expected, "{chosen}\n{}", checked.report);
    }
}

/// TYPE-5, GEN-3, GEN-10: a contextual field does not erase the
/// field that determines the type of the captured struct.
#[test]
fn settled_pack_recovers_a_constructor_inside_an_expansion() {
    let declaration = "struct Item<A> { first: A\n note: str? }\nconst fn f<...Ps>(a: tuple<...Ps>) -> bool requires each T in types(Ps) { T == Item<str> } => true";
    let call = "f((Item(first: chosen, note: null),))";
    let bad = late_pack_call(declaration, "1", call);
    assert_eq!(
        bad.summary(),
        ["m.hgl:12:24 constraint/requires.unmet GEN-3"],
        "{}",
        bad.report
    );
    let good = late_pack_call(declaration, "\"text\"", call);
    assert_eq!(good.summary(), NONE, "{}", good.report);
}

/// GEN-2b, EXPR-9, TYPE-14: a bare parameter receives the dictionary
/// type from its entries before the requirement is tested.
#[test]
fn settled_pack_recovers_an_unplaced_dictionary() {
    let checked = late_pack_call(
        "const fn f<U, ...Ps>(tag: tuple<...Ps>, extra: U) -> bool requires U == dict<str, str?> => true",
        "\"x\"",
        "f((chosen,), [\"a\": chosen, \"b\": null])",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/type.mismatch TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-7, GEN-2b: the child of an aggregate can settle a graph
/// pass before the aggregate itself acquires its type.
#[test]
fn settled_pack_waits_for_a_list_or_constructor_above_a_local() {
    for expression in ["[chosen]", "Boxed(value: chosen)", "[Boxed(value: chosen)]"] {
        let checked = late_pack_call(
            "struct Boxed<T> { value: T }\nconst fn f<U, ...Ps>(tag: tuple<...Ps>, extra: tuple<U, tuple<...Ps>?>) -> bool requires U != str => true",
            "1",
            &format!("f((1,), ({expression}, null))"),
        );
        assert_eq!(checked.summary(), NONE, "{expression}\n{}", checked.report);
    }
}

/// GEN-13: exercise the same call with an ordinary input, a tuple
/// capture or a variadic input supplying a written value's type.
pub(super) fn late_written_call(signature: &str, chosen: &str, call: &str) -> Checked {
    late(&format!(
        "enum Side {{ buy, sell }}\n\
         {signature}\n\
         fn wrapper<T>(const input: T) -> bool {{\n\
             let chosen = if predicate(input) {{ {chosen} }}\n\
             let copied = {call}\n\
             return true\n\
         }}\n\
         fn run_it() -> bool => wrapper(1)\n"
    ))
}

/// GEN-2b, GEN-12, GEN-13: a written value takes the type an earlier
/// argument decides, including EXPR-5 numeric widening.
#[test]
fn settled_pack_gives_a_late_ordinary_input_priority_over_a_written_value() {
    let checked = late_written_call(
        "const fn f<U, const x: U, ...Ps>(tag: tuple<...Ps>, a: U) -> U => x",
        "2.5",
        "f((1,), chosen, x: 1)",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Float(1.0))),
        "{arguments:?}"
    );
}

/// GEN-2b, GEN-13a: replay fits a generic value placed in a result struct.
#[test]
fn settled_pack_refits_a_value_placed_in_a_struct() {
    let checked = late_written_call(
        "struct Held<T, const n: T> { v: T }\nconst fn f<U, x, ...Ps>(tag: tuple<...Ps>, a: U) -> Held<U, x> => Held<U, x>(v: a)",
        "2.5",
        "f((1,), chosen, x: 1)",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Float(1.0))),
        "{arguments:?}"
    );
}

/// GEN-10b, GEN-13: a variadic witness decides the type of the
/// written constant and the default that copies it.
#[test]
fn settled_pack_fits_a_written_constant_from_a_variadic_witness() {
    let signature = "const fn f<U, const x: U = 0, const y: U = x, ...Ps>(xs: ...Ps) -> U requires any T in types(Ps) { T == tuple<U, i64> } => y";
    for (chosen, given) in [("(2.5, 1)", "1"), ("(Side.buy, 1)", ".buy")] {
        let checked = late_written_call(signature, chosen, &format!("f(chosen, x: {given})"));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "run_it"));
        let (_, _, arguments, _) = first_call(&instance);
        for arg in &arguments[1..3] {
            match arg {
                Argument::Constant(c)
                    if given == "1" && matches!(c.value, ConstantValue::Float(1.0)) => {}
                Argument::Constant(c)
                    if given == ".buy"
                        && matches!(&c.value, ConstantValue::Member(m) if m.name == "buy" && m.of.is_some()) =>
                    {}
                _ => panic!("expected the fitted {given}, got {arguments:?}"),
            }
        }
    }
}

/// GEN-10b, EXPR-5, ERR-9: the bad written value receives the report.
#[test]
fn settled_pack_checks_a_written_constant_from_a_variadic_witness() {
    let checked = late_written_call(
        "const fn f<U, const x: U = 0, const y: U = x, ...Ps>(xs: ...Ps) -> U requires any T in types(Ps) { T == tuple<U, i64> } => y",
        "(Side.buy, 1)",
        "f(chosen, x: \"bad\")",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// GEN-3c.3, TYPE-7: both sides of an equality must retain the
/// enum identity, even when the copied value has no default.
#[test]
fn settled_pack_replaces_both_provisional_members_of_an_equality() {
    for (parameters, requirement, chosen, call) in [
        (
            "tag: tuple<...Ps>, a: U, b: U?",
            "",
            "Side.sell",
            "f((1,), chosen, null, x: .buy)",
        ),
        (
            "tag: tuple<...Ps>, a: U",
            "",
            "Side.sell",
            "f((1,), chosen, x: .buy)",
        ),
        (
            "xs: ...Ps",
            "any T in types(Ps) { T == tuple<U, i64> } && ",
            "(Side.sell, 1)",
            "f(chosen, x: .buy)",
        ),
    ] {
        let signature = format!(
            "const fn f<U, const x: U, const y: U, ...Ps>({parameters}) -> U requires {requirement}y == x => y"
        );
        let checked = late_written_call(&signature, chosen, call);
        assert_eq!(checked.summary(), NONE, "{call}\n{}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "run_it"));
        let (_, _, arguments, _) = first_call(&instance);
        for arg in &arguments[1..3] {
            assert!(
                matches!(arg, Argument::Constant(c) if matches!(&c.value, ConstantValue::Member(m) if m.name == "buy" && m.of.is_some())),
                "{call}: {arguments:?}"
            );
        }
    }
}

/// GEN-2d, GEN-13: the first alternative satisfies the existential
/// without supplying U. The written list supplies both U and N.
#[test]
fn settled_pack_infers_a_size_from_a_written_list_before_defaulting() {
    let checked = late_written_call(
        "const PAIR: list<i64, 2> = [10, 20]\nconst fn f<U, const N: i64 = 3, const x: list<U, N>, ...Ps>(tag: tuple<...Ps>) -> i64 requires any T in types(Ps) { T in {i64, list<U>} } => N",
        "1",
        "f((chosen,), x: PAIR)",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Int(2))),
        "{arguments:?}"
    );
}

/// GEN-2b, TYPE-5: field evidence can come from another provisional
/// constructor inside the pack entry.
#[test]
fn settled_pack_recovers_nested_constructor_evidence() {
    let declaration = "struct Item<A> { first: A\n note: str? }\nconst fn f<...Ps>(a: tuple<...Ps>) -> bool requires each T in types(Ps) { T == Item<Item<str>> } => true";
    let call = "f((Item(first: Item(first: chosen, note: null), note: null),))";
    let checked = late_pack_call(declaration, "1", call);
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-13: a written constant can still decide the size
/// when an ordinary argument supplies the late element type.
#[test]
fn settled_pack_fits_a_sized_constant_after_an_ordinary_input() {
    let checked = late_written_call(
        "const PAIR: list<i64, 2> = [10, 20]\nconst fn f<U, const N: i64 = 3, const x: list<U, N>, ...Ps>(tag: tuple<...Ps>, a: U) -> i64 => N",
        "1",
        "f((1,), chosen, x: PAIR)",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Int(2))),
        "{arguments:?}"
    );
}

/// GEN-2, TYPE-5, ERR-2, EXPR-9: infer a generic from a field, key or selected payload.
#[test]
fn settled_pack_infers_from_contextual_children() {
    for (ty, value) in [
        (
            "Pair<U, tuple<...Ps>?>",
            "Pair(first: chosen, second: null)",
        ),
        ("dict<U, tuple<...Ps>?>", "{chosen: null}"),
        ("result<U, tuple<...Ps>>", "ok(chosen)"),
        ("result<tuple<...Ps>, U>", "err(chosen)"),
        ("set<tuple<U, tuple<...Ps>?>>", "{(chosen, null),}"),
    ] {
        let declaration = format!(
            "struct Pair<A, B> {{ first: A\nsecond: B }}\nconst fn f<U, ...Ps>(tag: tuple<...Ps>, extra: {ty}) -> bool requires U == str => true"
        );
        let call = format!("f((chosen,), {value})");
        let checked = late_pack_call(&declaration, "\"a\"", &call);
        assert_eq!(checked.summary(), NONE, "{call}\n{}", checked.report);
        let checked = late_pack_call(&declaration, "1", &call);
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:24 constraint/requires.unmet GEN-3"],
            "{call}\n{}",
            checked.report
        );
    }
}

/// GEN-10, ERR-2 and EXPR-9: a contextual aggregate can be the
/// only source of a late tuple.
#[test]
fn settled_pack_finds_a_tuple_in_the_selected_result_side() {
    let declaration = "const fn f<...Ps>(extra: result<tuple<...Ps>, error>) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "(1,)", "f(ok(chosen))");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    let checked = late_pack_call(declaration, "(\"x\",)", "f(ok(chosen))");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-10, EXPR-9: one dictionary value supplies the tuple for another.
#[test]
fn settled_pack_finds_a_tuple_in_a_dictionary_entry() {
    let declaration = "const fn f<...Ps>(extra: dict<str, tuple<...Ps>?>) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "(1,)", "f({\"a\": chosen, \"b\": null})");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-10: an equation inside a contextual tuple can wait
/// for a sibling parameter to tell it the first pack's width.
#[test]
fn settled_pack_revisits_a_split_inside_a_contextual_tuple() {
    let declaration = "const fn f<...As, ...Ps>(arg: tuple<tuple<...As, ...Ps>, tuple<...Ps>?>, left: tuple<...As>) -> bool requires each T in types(Ps) { T == str } => true";
    for (chosen, call) in [
        ("1", "f(((1, chosen), null), (chosen,))"),
        ("(1, 2)", "f((chosen, null), (1,))"),
    ] {
        let checked = late_pack_call(declaration, chosen, call);
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
            "{call}\n{}",
            checked.report
        );
    }
}

/// GEN-7, GEN-2: the expression above a settled local may still be
/// waiting for its own type on the next graph pass.
#[test]
fn settled_pack_waits_for_nested_graph_expressions() {
    let declaration = "struct Boxed { value: i64 }\nconst fn f<U, ...Ps>(tag: tuple<...Ps>, extra: tuple<U, tuple<...Ps>?>) -> bool requires U == i64 => true";
    for (chosen, expression) in [
        ("Boxed(value: 1)", "chosen.value"),
        ("[1]", "chosen[0]"),
        ("1", "chosen + 1"),
        ("1", "-chosen"),
    ] {
        let call = format!("f((1,), ({expression}, null))");
        let checked = late_pack_call(declaration, chosen, &call);
        assert_eq!(checked.summary(), NONE, "{call}\n{}", checked.report);
    }
}

/// GEN-13, GEN-3c.3: the written constant must be fitted before y
/// can read it through an equality or a dependent default.
fn dependent_pack_value(generics: &str, equality: &str, chosen: &str, given: &str) -> Checked {
    late(&format!(
        "enum Side {{ buy, sell }}\n\
         const fn f<U, {generics}, ...Ps>(tag: tuple<...Ps>) -> U requires any T in types(Ps) {{ T == tuple<U, i64> }}{equality} => y\n\
         fn wrapper<T>(const input: T) -> bool {{\n\
             let chosen = if predicate(input) {{ ({chosen}, 1) }}\n\
             let copied = f((chosen,), x: {given})\n\
             return true\n\
         }}\n\
         fn run_it() -> bool => wrapper(1)\n"
    ))
}

/// GEN-3c.3, TYPE-7: a concrete member can bind another constant.
#[test]
fn settled_pack_binds_an_equality_from_a_written_member() {
    let checked = dependent_pack_value("const x: U, const y: U", " && y == x", "Side.buy", ".buy");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[2], Argument::Constant(c) if matches!(&c.value, ConstantValue::Member(member) if member.name == "buy" && member.of.is_some())),
        "{arguments:?}"
    );
}

/// ERR-9, GEN-13: a bad written value is diagnosed before any missing binding.
#[test]
fn settled_pack_reports_the_bad_value_before_its_dependent() {
    let checked = dependent_pack_value(
        "const x: U, const y: U",
        " && y == x",
        "Side.buy",
        "\"bad\"",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-13: a default receives the written argument as a
/// value of its resolved type, including a widened numeric literal.
#[test]
fn settled_pack_specializes_a_default_after_the_written_value() {
    for (default, chosen, given) in [("0", "2.5", "1"), (".sell", "Side.buy", ".buy")] {
        let generics = format!("const x: U = {default}, const y: U = x");
        let checked = dependent_pack_value(&generics, "", chosen, given);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "run_it"));
        let (_, _, arguments, _) = first_call(&instance);
        let [_, Argument::Constant(x), Argument::Constant(y), _] = arguments.as_slice() else {
            panic!("expected both constants, got {arguments:?}");
        };
        for constant in [x, y] {
            match &constant.value {
                ConstantValue::Float(1.0) if given == "1" => {}
                ConstantValue::Member(member)
                    if given == ".buy" && member.name == "buy" && member.of.is_some() => {}
                _ => panic!("expected the fitted {given}, got {arguments:?}"),
            }
        }
    }
}

/// GEN-2d, GEN-10b, GEN-13: a default can unlock the witness that
/// gives a written member its type before the next equality.
#[test]
fn settled_pack_revisits_a_written_value_after_a_default() {
    let checked = late(concat!(
        "enum Side { buy, sell }\n",
        "const fn f<U, const N: i64 = 2, const x: U, const y: U, ...Ps>(tag: tuple<...Ps>) -> U\n",
        "    requires any T in types(Ps) { T == tuple<list<i64, N>, U> } && y == x => y\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = f((chosen, (pair, Side.sell)), x: .buy)\n",
        "    return true\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    for arg in &arguments[2..4] {
        assert!(
            matches!(arg, Argument::Constant(c) if matches!(&c.value, ConstantValue::Member(member) if member.name == "buy" && member.of.is_some())),
            "{arguments:?}"
        );
    }
}

/// GEN-2d, GEN-13: arguments take precedence over a dependent default.
#[test]
fn settled_pack_preserves_a_value_inferred_from_a_struct() {
    let checked = late(concat!(
        "struct Hold<T, const V: T> { value: T }\n",
        "const fn f<U, const V: U = 0, ...Ps>(a: U, b: Hold<U, V>, tag: tuple<...Ps>, c: U?) -> U => V\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        "    let copied = f(chosen, Hold<f64, 2.5>(value: 1.0), (1,), null)\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    assert!(
        matches!(&arguments[1], Argument::Constant(c) if matches!(c.value, ConstantValue::Float(2.5))),
        "{arguments:?}"
    );
}

/// EXPR-9, GEN-10b: a membership tests its left operand, never binds it.
#[test]
fn settled_pack_does_not_bind_the_subject_of_membership() {
    let checked = late_pack_call(
        "const fn f<U, ...Ps>(tags: list<U>, xs: ...Ps) -> bool requires any T in types(Ps) { U in {i64, str} } => true",
        "1",
        "f([], 1)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:10 type/sequence.context_type EXPR-9"],
        "{}",
        checked.report
    );
}

/// FN-8, TYPE-14: contextual entries take the individual types of a
/// shared pack, whether the entire tuple or just one member settles late.
#[test]
fn settled_pack_rejects_null_at_a_non_nullable_entry() {
    let declaration = "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...Ps) -> bool requires each T in types(Ps) { T == str } => true";
    for (chosen, call) in [
        ("(1, \"x\")", "f(chosen, null, \"x\")"),
        ("1", "f((chosen,), null)"),
    ] {
        let checked = late_pack_call(declaration, chosen, call);
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:24 type/type.mismatch TYPE-14"],
            "{call}\n{}",
            checked.report
        );
    }
}

/// FN-8, TYPE-14, GEN-10: reading a named pack entry cannot strand
/// a later contextual argument in written order.
#[test]
fn settled_pack_reads_named_null_and_the_following_argument() {
    let checked = late(concat!(
        "const fn f<...Ps>(tag: tuple<...Ps>, extra: tuple<...Ps>?, xs: ...{Ps}) -> bool => true\n",
        "fn wrapper<T>(const input: T, const x: i64?) -> bool {\n",
        "    let chosen = if predicate(input) { (x, 1) }\n",
        "    return f(a: null, tag: chosen, extra: null, b: 1)\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1, null)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let mut types = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { type_packs, .. },
            arguments,
            ..
        } = &value.kind
            && !type_packs.is_empty()
        {
            types.extend(
                arguments
                    .iter()
                    .map(|argument| argument.value.ty.to_string()),
            );
        }
    });
    assert_eq!(
        types,
        ["i64?", "tuple<i64?, i64>", "tuple<i64?, i64>?", "i64"]
    );
}

/// GEN-3, EXPR-9: contextual collections wait for the tuple capture.
#[test]
fn settled_pack_judges_requirements_beside_empty_collections() {
    for (ty, leaf) in [
        ("list<tuple<...Ps>>", "[]"),
        ("dict<str, tuple<...Ps>>", "{:}"),
    ] {
        let declaration = format!(
            "const fn f<...Ps>(tag: tuple<...Ps>, extra: {ty}) -> bool requires each T in types(Ps) {{ T == str }} => true"
        );
        let checked = late_pack_call(&declaration, "1", &format!("f((chosen,), {leaf})"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
            "{leaf}\n{}",
            checked.report
        );
    }
}

/// GEN-10b, EXPR-9, TYPE-7: the only type for a leaf can come from an any.
#[test]
fn settled_pack_reads_leaves_after_the_witness_binds() {
    for (ty, leaf) in [("list<U>", "[]"), ("set<U>", "{,}"), ("U", ".buy")] {
        let declaration = format!(
            "enum Side {{ buy, sell }}\nnative const fn f<U, ...Ps>(tag: tuple<...Ps>, extra: {ty}) -> bool requires any T in types(Ps) {{ T == tuple<U, i64> }}"
        );
        let call = format!("f((chosen,), {leaf})");
        let checked = late_pack_call(&declaration, "1", &call);
        assert_eq!(
            checked.summary(),
            ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
            "{leaf}\n{}",
            checked.report
        );
        let checked = late_pack_call(&declaration, "(Side.buy, 1)", &call);
        assert_eq!(checked.summary(), NONE, "{leaf}\n{}", checked.report);
    }
}

/// GEN-10, FN-8, EXPR-9: an empty sequence gives no tuple evidence.
/// The named values supply the pack that gives the sequence its place.
#[test]
fn settled_pack_uses_values_beside_an_empty_sequence() {
    let declaration = "const fn f<...Ps>(tags: list<tuple<...Ps>>, xs: ...{Ps}) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "1", "f([], item: chosen)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// EXPR-9: no late input can give the empty list a type here.
#[test]
fn settled_pack_keeps_the_error_for_an_empty_sequence_alone() {
    let checked = late_pack_call(
        "const fn f<...Ps>(tags: list<tuple<...Ps>>) -> bool => true",
        "1",
        "f([])",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:10 type/sequence.context_type EXPR-9"],
        "{}",
        checked.report
    );
}

/// GEN-8, EXPR-9: one entry cannot give another its type.
#[test]
fn settled_pack_keeps_the_error_for_an_untyped_value_entry() {
    let checked = late_pack_call(
        "const fn f<...Ps>(xs: ...Ps) -> bool => true",
        "1",
        "f(1, [])",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:13 type/sequence.context_type EXPR-9"],
        "{}",
        checked.report
    );
}

/// EXPR-9: an unrelated pack gives the empty list no element type.
#[test]
fn settled_pack_does_not_hide_an_unrelated_empty_argument() {
    for requirement in [
        "",
        " requires each T in types(Ps) { T == i64 }",
        " requires any T in types(Ps) { T == i64 }",
    ] {
        let checked = late_pack_call(
            &format!("const fn f<U, ...Ps>(tags: list<U>, xs: ...Ps) -> bool{requirement} => true"),
            "1",
            "f([], 1)",
        );
        assert_eq!(
            checked.summary(),
            ["m.hgl:8:10 type/sequence.context_type EXPR-9"],
            "{requirement}\n{}",
            checked.report
        );
    }
}

/// GEN-10b, GEN-7a (D1), ERR-9: if known values supply no witness for the
/// contextual argument, the requirement rejects the call where it is written.
#[test]
fn settled_pack_checks_the_witness_from_an_already_typed_value() {
    let checked = late_pack_call(
        "native const fn f<U, ...Ps>(tags: list<U>, xs: ...Ps) -> bool requires any T in types(Ps) { T == tuple<U, i64> }",
        "1",
        "f([], 1)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:8 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, FN-8, GEN-7a (D1): the value arguments may already be typed.
#[test]
fn settled_pack_checks_a_known_value_beside_an_empty_argument() {
    let checked = late_pack_call(
        "const fn f<...Ps>(tags: list<tuple<...Ps>>, xs: ...{Ps}) -> bool requires each T in types(Ps) { T == str } => true",
        "1",
        "f([], item: 1)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:8 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10, EXPR-9: an empty packed value takes its place from a
/// tuple capture, and is not itself evidence for that capture.
#[test]
fn settled_pack_replays_a_contextual_sequence_in_a_value_pack() {
    let declaration = "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...Ps) -> bool => true";
    for (chosen, call) in [("1", "f((chosen,), [])"), ("(1, 2)", "f(chosen, [], 2)")] {
        let checked = late_pack_call(declaration, chosen, call);
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:24 type/type.mismatch EXPR-5"],
            "{call}\n{}",
            checked.report
        );
    }
}

/// GEN-2d, GEN-3c.3: the default of N binds K, which supplies M's default.
#[test]
fn settled_pack_retries_a_default_after_an_equality() {
    let checked = late_pack_call(
        "native const fn f<const N: i64 = 3, const K: i64, const M: i64 = K, ...Ps>(tag: tuple<...Ps>) -> bool requires K == N && each T in types(Ps) { T == i64 }",
        "1",
        "f((chosen,))",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2d, GEN-10b: the default of N enables the any to bind M before
/// the dependent default of K can be evaluated.
#[test]
fn settled_pack_retries_a_default_after_a_quantifier() {
    let checked = late(concat!(
        "native const fn f<const N: i64 = 2, const M: i64, const K: i64 = M, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "    requires any T in types(Ps) { T == tuple<list<i64, N>, list<i64, M>> }\n",
        "fn wrapper<T>(const input: T, a: list<i64, 2>, b: list<i64, 3>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, (a, b)))\n",
        "}\n",
        "fn run_it(a: list<i64, 2>, b: list<i64, 3>) -> bool => wrapper(1, a, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, GEN-10, TYPE-14: null waits for a sibling tuple's capture.
#[test]
fn settled_pack_fits_a_null_sibling_after_the_tuple() {
    let checked = late_pack_call(
        "const fn f<...Ps>(tag: tuple<...Ps>, extra: tuple<...Ps>? = null) -> bool requires each T in types(Ps) { T == str } => true",
        "1",
        "f((chosen,), null)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10b, TYPE-14: a null fallback takes its type from the witness.
#[test]
fn settled_pack_fits_a_null_after_a_quantified_binding() {
    let declaration = "native const fn f<U, ...Ps>(tag: tuple<...Ps>, fallback: U?) -> bool requires any T in types(Ps) { T == tuple<U, i64> }";
    let checked = late_pack_call(declaration, "1", "f((chosen,), null)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    let checked = late_pack_call(declaration, "(1, 1)", "f((chosen,), null)");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let mut fallbacks = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { type_packs, .. },
            arguments,
            ..
        } = &value.kind
            && !type_packs.is_empty()
        {
            fallbacks.push(arguments[1].value.ty.to_string());
        }
    });
    assert_eq!(fallbacks, ["i64?"]);
}

/// GEN-2, FN-8: null gives no tuple evidence for the named value pack.
#[test]
fn settled_pack_uses_values_beside_an_explicit_null_tuple() {
    let checked = late_pack_call(
        "const fn f<...Ps>(tag: tuple<...Ps>? = null, xs: ...{Ps}) -> bool requires each T in types(Ps) { T == str } => true",
        "1",
        "f(null, item: chosen)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10: a tuple with no provisional width supplies the entire pack.
#[test]
fn settled_pack_captures_a_late_whole_tuple() {
    let declaration = "const fn f<...Ps>(tag: tuple<...Ps>) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "(\"a\", \"b\")", "f(chosen)");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let checked = late_pack_call(declaration, "(1, 2)", "f(chosen)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10: the first known width is held to the pack's cardinality.
#[test]
fn settled_pack_checks_the_width_of_a_late_whole_tuple() {
    let checked = late_pack_call(
        "const fn f<...Ps{1}>(tag: tuple<...Ps>) -> bool => true",
        "(1, 2)",
        "f(chosen)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/pack.cardinality GEN-10"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10: the tuple that decides a partition can itself arrive late.
#[test]
fn settled_pack_splits_a_tuple_after_a_whole_sibling_settles() {
    let checked = late_pack_call(
        "const fn f<...As, ...Ps>(joined: tuple<...As, ...Ps>, left: tuple<...As>) -> bool requires each T in types(Ps) { T == str } => true",
        "(1,)",
        "f((1, 2), chosen)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10: the late tuple can be nested in a named type.
#[test]
fn settled_pack_captures_a_tuple_in_a_struct() {
    let declaration = "struct Boxed<X> { value: X }\nconst fn f<...Ps>(b: Boxed<tuple<...Ps>>) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "\"a\"", "f(Boxed(value: (chosen, \"x\")))");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let checked = late_pack_call(declaration, "1", "f(Boxed(value: (chosen, \"x\")))");
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-8: both widths can be known before the scalar between them.
#[test]
fn settled_pack_revisits_a_scalar_between_decided_packs() {
    let declaration = "native const fn f<U, ...As, ...Ps>(joined: tuple<...As, U, ...Ps>, left: tuple<...As>, right: tuple<...Ps>) -> bool requires U != str";
    for call in [
        "f((1, chosen, 2), (chosen,), (chosen,))",
        "f((1, 1, 2), (1,), (1,))",
    ] {
        let checked = late_pack_call(declaration, "1", call);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// FN-8, GEN-10: known values cannot hide the late tuple that decides
/// their pack or supply a different number of entries.
#[test]
fn settled_pack_judges_a_whole_tuple_shared_with_values() {
    let declaration = "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...Ps) -> bool requires each T in types(Ps) { T == str } => true";
    let checked = late_pack_call(declaration, "(1, 2)", "f(chosen, 1, 2)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    let checked = late_pack_call(declaration, "(\"a\", \"b\")", "f(chosen, \"x\")");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/pack.cardinality GEN-10"],
        "{}",
        checked.report
    );
    let named = "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...{Ps}) -> bool requires any k in arg_keys(Ps) { k == \"first\" } => true";
    let checked = late_pack_call(named, "(1, 2)", "f(chosen, first: 1, second: 2)");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let checked = late_pack_call(named, "(1, 2)", "f(chosen, other: 1, second: 2)");
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-10: the split decided by the result binds both U and Ps.
#[test]
fn settled_pack_keeps_the_scalar_from_the_same_tuple_split() {
    let checked = late(concat!(
        "native const fn f<U, ...As, ...Ps>(x: tuple<...As, U, ...Ps>) -> tuple<...As>\n",
        "    requires each T in types(Ps) { T == i64 }\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let x: tuple<i64> = f((1, chosen, chosen))\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8: even without a requirement the tuple can delay judgement of N.
#[test]
fn settled_pack_reports_an_unbound_const_without_requirements() {
    let checked = late(concat!(
        "native const fn g<const N: i64, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return g((chosen,))\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
}

/// GEN-10b, ERR-9: the only witness may settle late. Only a failed match
/// rejects the call, with the requirement as the sole diagnostic.
#[test]
fn settled_pack_waits_for_the_only_witness_in_value_arguments() {
    let checked = late(concat!(
        "native const fn f<U, ...Ps>(xs: ...Ps) -> bool\n",
        "    requires any T in types(Ps) { T == tuple<U, i64> }\n",
        "fn accepted<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { (1, 1) }\n",
        "    return f(chosen)\n",
        "}\n",
        "fn rejected<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f(chosen)\n",
        "}\n",
        "fn admitted() -> bool => accepted(1)\n",
        "fn refused() -> bool => rejected(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:25 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10b, GEN-3c.3: N from the settled pack supplies M by equality.
#[test]
fn settled_pack_propagates_a_const_binding_through_value_equality() {
    let checked = late(concat!(
        "native const fn f<const N: i64, const M: i64, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "    requires any T in types(Ps) { T == list<i64, N> } && M == N\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, pair))\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2d, GEN-10b: a pack binding takes precedence over a default.
/// A dependent default reads the binding the call actually took.
#[test]
fn settled_pack_binds_before_dependent_defaults() {
    let checked = late(concat!(
        "native const fn f<const N: i64 = 3, const M: i64 = N, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "    requires any T in types(Ps) { T == list<i64, N> }\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, pair))\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let mut settled = 0;
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    generics,
                    type_packs,
                    ..
                },
            ..
        } = &value.kind
            && let [pack] = type_packs.as_slice()
        {
            assert!(!pack.infer_from_arguments);
            for argument in &generics[..2] {
                assert!(
                    matches!(argument, Argument::Constant(c) if matches!(c.value, ConstantValue::Int(2))),
                    "{argument:?}"
                );
            }
            settled += 1;
        }
    });
    assert_eq!(settled, 1);
}

/// GEN-3c.3: a value equality can unlock a second binding by an any.
#[test]
fn settled_pack_revisits_quantifiers_after_a_value_equality() {
    let checked = late(concat!(
        "native const fn f<U, const N: i64, const M: i64, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "    requires any T in types(Ps) { T == list<i64, N> } && M == N\n",
        "        && any T in types(Ps) { T == tuple<list<i64, M>, U> }\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, pair, (pair, true)))\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, GEN-3: a pack the expected result fixes is kept when the call
/// settles, so the other tuple equation splits and the `requires` is judged.
#[test]
fn graph_instances_keep_the_sibling_pack_the_place_fixed() {
    let checked = late(concat!(
        "native const fn f<...As, ...Ps>(joined: tuple<...As, ...Ps>) -> tuple<...As>\n",
        "    requires each T in types(Ps) { T == str }\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let x: tuple<i64> = f((1, chosen))\n",
        "    return true\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// UNIT-8, FN-8: an omitted tuple supplies no pack, so the values that
/// are given settle it.
#[test]
fn graph_instances_settle_a_value_pack_when_the_tuple_is_omitted() {
    let checked = late(concat!(
        "const fn f<...Ps>(tag: tuple<...Ps>? = null, xs: ...{Ps}) -> bool\n",
        "    requires each T in types(Ps) { T == str } => true\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f(item: chosen)\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// FN-12, TYPE-11: a value that shares a pack with a tuple is fitted as an
/// ordinary read fits it, so a rolling window is read as its list.
#[test]
fn graph_instances_lift_values_that_share_a_settled_tuple_pack() {
    let checked = late(concat!(
        "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...Ps) -> bool => true\n",
        "fn wrapper<T>(const input: T, ys: list<i64>, w: rolling_window<i64, 3>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, ys), 1, w)\n",
        "}\n",
        "fn run_it(ys: list<i64>, w: rolling_window<i64, 3>) -> bool => wrapper(1, ys, w)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8, GEN-10b: a const generic a requirement binds waits for the
/// settled pack, and one nothing can bind is still reported.
#[test]
fn graph_instances_bind_const_generics_from_the_settled_tuple_pack() {
    let checked = late(concat!(
        "native const fn f<const N: i64, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "    requires any T in types(Ps) { T == list<i64, N> }\n",
        "native const fn g<const N: i64, ...Ps>(xs: ...Ps) -> bool\n",
        "fn wrapper<T>(const input: T, pair: list<i64, 2>) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen, pair))\n",
        "}\n",
        "fn lost<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return g(chosen)\n",
        "}\n",
        "fn run_it(pair: list<i64, 2>) -> bool => wrapper(1, pair)\n",
        "fn gone() -> bool => lost(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:14:12 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
}

/// GEN-3, ERR-9: a shape no member can match is `requires.unmet`, not an
/// unresolved generic, once the pack settles.
#[test]
fn graph_instances_reject_a_requirement_before_an_unresolved_generic() {
    let checked = late(concat!(
        "native const fn f<U, ...Ps>(tag: tuple<...Ps>) -> bool\n",
        "    requires any T in types(Ps) { T == list<U> }\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return f((chosen,))\n",
        "}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}
