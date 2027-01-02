//! GEN-7, GEN-10: generic graph calls replay provisional inputs,
//! dependent constants and callbacks once their places settle.

use super::{
    Argument, Body, Callee, Checked, ConstantValue, Expr, ExprKind, NONE, body, first_call,
    instance_called_by, late, late_pack_call, late_written_call, module, walk_statements,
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

/// GEN-2b (item 4), GEN-5, GEN-7: a candidate's pack waits for the entry that
/// the instance settles, and is decided by no tuple with one that has no type.
#[test]
fn an_operator_pack_takes_a_tuple_only_once_it_is_whole() {
    let operator = "operator all<...Ps>(value: tuple<...Ps>) -> bool\nimpl const fn all<...Ps>(value: tuple<...Ps>) -> bool => true";
    let good = late_pack_call(operator, "1", "all((chosen, 0))");
    assert_eq!(good.summary(), NONE, "{}", good.report);
    for entry in ["null", "[]"] {
        let bad = late_pack_call(operator, "1", &format!("all((chosen, {entry}))"));
        let codes: Vec<_> = bad.findings.iter().map(|found| &found.code[..]).collect();
        assert_eq!(codes, ["operator/operator.no_candidate"], "{}", bad.report);
    }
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
        ("dict<str, tuple<...Ps>?>", "{\"k\": null}"),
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

/// GEN-2d, GEN-13: keep both provisional defaults until the graph
/// settles U, then copy the fitted value through the forward reference.
#[test]
fn graph_instances_fit_forward_defaults_after_the_input_settles() {
    let checked = late(concat!(
        "const fn copy<U, const M: U = N, const N: U = 2>(x: U) -> U => M\n",
        "fn through<T>(const input: T) -> f64 {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        "    let copied = copy(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn run_it() -> f64 => through(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let mut found = false;
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { generics, .. },
            ..
        } = &value.kind
            && let [
                Argument::Type(ty),
                Argument::Constant(m),
                Argument::Constant(n),
            ] = generics.as_slice()
        {
            assert_eq!(ty.to_string(), "f64");
            assert!(matches!(m.value, ConstantValue::Float(2.0)));
            assert!(matches!(n.value, ConstantValue::Float(2.0)));
            found = true;
        }
    });
    assert!(found);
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
        // GEN-7a.4: the call names no generic parameter, so its result is known.
        ["m.hgl:8:12 type/type.mismatch EXPR-5"],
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

/// The same call where every type is known at the first reading.
pub(super) fn early_pack_call(declaration: &str, chosen: &str, call: &str) -> Checked {
    module(&early_pack_source(declaration, chosen, call))
}

/// The direct reading, without the module header.
fn early_pack_source(declaration: &str, chosen: &str, call: &str) -> String {
    format!(
        "{declaration}\n\
         const fn run_it() -> bool {{\n\
             let chosen = {chosen}\n\
             return {call}\n\
         }}\n"
    )
}

/// The diagnostic codes from one reading of the call, in source order.
pub(super) fn call_codes(checked: &Checked) -> Vec<String> {
    checked
        .findings
        .iter()
        .map(|finding| finding.code.clone())
        .collect()
}

/// The codes a call reports, read at once and in a graph instance.
fn both_codes(declaration: &str, chosen: &str, call: &str) -> [Vec<String>; 2] {
    // UNIT-1, UNIT-11: both modules use core. Neither imports the other.
    let early = early_pack_source(declaration, chosen, call);
    let late = super::late_pack_source(declaration, chosen, call);
    let checked = crate::common::check_broken(&[
        ("early.hgl", &format!("module early\n{early}")),
        ("late.hgl", &format!("module late\n{late}")),
    ]);
    assert_eq!(
        checked.front_end_errors, 0,
        "{declaration}\n{call} with {chosen}\n{}",
        checked.report
    );
    // Findings are already in source order within each file.
    let mut early = Vec::new();
    let mut late = Vec::new();
    // EXPR-9: some cases compare brackets with braces, and say so (#4062).
    let judged = (checked.findings.into_iter())
        .filter(|finding| finding.code != "local:warning/sequence.braces_expected");
    for finding in judged {
        match finding.at.split_once(':') {
            Some(("early.hgl", _)) => early.push(finding.code),
            Some(("late.hgl", _)) => late.push(finding.code),
            _ => panic!("unexpected finding {finding:?} for {declaration}\n{call} with {chosen}"),
        }
    }
    [early, late]
}

/// Exercise both readings even where only the graph's codes are specified.
fn check_late_codes(declaration: &str, chosen: &str, call: &str, expected: &[&str]) {
    let [_, late] = both_codes(declaration, chosen, call);
    assert_eq!(late, expected, "late: {declaration}\n{call} with {chosen}");
}

/// The types the first call of a body gives its packs.
fn pack_types(body: &Body) -> Vec<Vec<String>> {
    let mut found = None;
    walk_statements(&body.statements, &mut |value: &Expr| {
        if let ExprKind::Call {
            callee: Callee::Function { type_packs, .. },
            ..
        } = &value.kind
            && !type_packs.is_empty()
        {
            found.get_or_insert_with(|| {
                type_packs
                    .iter()
                    .map(|pack| pack.types.iter().map(ToString::to_string).collect())
                    .collect()
            });
        }
    });
    found.expect("the body calls a function with a pack")
}

/// Both readings accept the call and give the pack these whole types.
fn check_pack_types(declaration: &str, chosen: &str, call: &str, expected: &[&str]) {
    let early = early_pack_call(declaration, chosen, call);
    assert_eq!(early.summary(), NONE, "{call}\n{}", early.report);
    assert_eq!(pack_types(body(&early, "run_it")), [expected], "{call}");
    let late = late_pack_call(declaration, chosen, call);
    assert_eq!(late.summary(), NONE, "{call}\n{}", late.report);
    let instance = instance_called_by(&late, body(&late, "run_it"));
    assert_eq!(pack_types(&instance), [expected], "{call}");
}

const ONE_TUPLE: &str = "const fn f<...Ps>(a: tuple<...Ps>) -> bool => true";
const TWO_TUPLES: &str = "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool => true";
const TUPLE_AND_VALUES: &str = "const fn f<...Ps>(a: tuple<...Ps>, xs: ...Ps) -> bool => true";
const TUPLE_AND_CALLBACK: &str =
    "const fn f<...Ps>(a: tuple<...Ps>, cb: const fn(tuple<...Ps>) -> bool) -> bool => cb(a)";

/// GEN-2b (item 4), TYPE-7, TYPE-14, EXPR-9, ERR-2: an entry nothing
/// gives a type rejects beside a typed one (#2076). That is the one
/// report, before a `requires` over the open pack (GEN-3, ERR-9).
#[test]
fn partial_pack_reports_the_entry_that_lacks_context() {
    let required = "const fn f<...Ps>(a: tuple<...Ps>) -> bool requires each T in types(Ps) { T == str } => true";
    for (declaration, entry, code) in [
        (required, "null", "type/null.context_type"),
        (required, "[]", "type/sequence.context_type"),
        (required, "[null]", "type/sequence.context_type"),
        (required, ".bad", "type/enum.context_type"),
        (required, "ok(1)", "type/result.context_type"),
        (required, "(null, 2)", "type/null.context_type"),
        (ONE_TUPLE, "null", "type/null.context_type"),
        (
            "const fn f<...Ps>(a: tuple<...Ps>?) -> bool => true",
            "null",
            "type/null.context_type",
        ),
        (
            "const fn f<U, ...Ps>(a: tuple<U, ...Ps>) -> bool requires U == str => true",
            "[]",
            "type/sequence.context_type",
        ),
    ] {
        let call = format!("f((chosen, {entry}))");
        check_both_codes(declaration, &[("1", &call, &[code])]);
    }
}

/// CTRL-1, CTRL-10: so in the tail of a block and the sides of an `if`,
/// which a graph instance does not read again.
#[test]
fn partial_pack_reports_an_entry_inside_a_block_or_an_if() {
    for (call, codes) in [
        ("f((chosen, { let k = 1\n null }))", 1),
        ("f((chosen, if true { null } else { null }))", 2),
    ] {
        check_both_codes(ONE_TUPLE, &[("1", call, &vec![NULL; codes])]);
    }
    // GEN-2b, CTRL-10, TYPE-14: the other branch supplies a whole
    // tuple, whose second position cannot take null.
    check_both_codes(
        ONE_TUPLE,
        &[(
            "1",
            "f(if true { (chosen, null) } else { (2, 3) })",
            &[MISMATCH],
        )],
    );
}

/// TYPE-5: a constructor's field that captures a pack does the same.
#[test]
fn partial_pack_reports_an_entry_of_a_constructor_field() {
    let checked = module(
        "struct S<...Ps> { a: tuple<...Ps> }\nconst fn probe() -> bool {\n    let s = S(a: (1, null))\n    return true\n}\n",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:22 type/null.context_type TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-2b (item 4): parts of two arguments do not combine.
#[test]
fn partial_packs_of_two_tuples_do_not_combine() {
    check_both_codes(
        TWO_TUPLES,
        &[("1", "f((null, 1), (chosen, null))", &[NULL, NULL])],
    );
}

/// GEN-2b (item 4), GEN-12: a later whole tuple decides the pack, its
/// width included, and the earlier one is held to it.
#[test]
fn partial_pack_is_decided_by_a_later_whole_tuple() {
    check_pack_types(
        &format!("enum Side {{ buy, sell }}\n{TWO_TUPLES}"),
        "1",
        "f((chosen, .buy), (chosen, Side.sell))",
        &["i64", "Side"],
    );
    for (chosen, call) in [
        ("1", "f((chosen, null), (1, 2))"),
        ("(1, 2)", "f((null, 1), chosen)"),
        ("(1, 2, 3)", "f((null, 1), chosen)"),
    ] {
        check_both_codes(TWO_TUPLES, &[(chosen, call, &[MISMATCH])]);
    }
}

/// GEN-10, FN-8: values that share the pack decide it where the tuple
/// is not whole.
#[test]
fn partial_pack_is_decided_by_the_values_that_share_it() {
    check_pack_types(
        &format!("enum Side {{ buy, sell }}\n{TUPLE_AND_VALUES}"),
        "1",
        "f((1, .buy), chosen, Side.sell)",
        &["i64", "Side"],
    );
    check_pack_types(
        TUPLE_AND_VALUES,
        "1",
        "f((chosen, []), 1, [2])",
        &["i64", "list<i64>"],
    );
    check_both_codes(
        TUPLE_AND_VALUES,
        &[("1", "f((chosen, null), 1, 2)", &[MISMATCH])],
    );
}

/// GEN-2, FN-17: a callback's written input is whole, and decides the
/// pack beside a partial tuple or with no tuple at all.
#[test]
fn partial_pack_is_decided_by_a_callback_input() {
    check_pack_types(
        TUPLE_AND_CALLBACK,
        "1",
        "f((chosen, null), fn(t: tuple<i64, i64?>) => true)",
        &["i64", "i64?"],
    );
    check_both_codes(
        TUPLE_AND_CALLBACK,
        &[(
            "1",
            "f((1, null), fn(t: tuple<i64, i64>) => true)",
            &[MISMATCH],
        )],
    );
    let named = module(
        "const fn whole(t: tuple<i64, i64?>) -> bool => true\nconst fn f<...Ps>(cb: const fn(tuple<...Ps>) -> bool) -> bool => true\nconst fn probe() -> bool => f(whole)\n",
    );
    assert_eq!(named.summary(), NONE, "{}", named.report);
    assert_eq!(pack_types(body(&named, "probe")), [["i64", "i64?"]]);
}

const TWO_FIELDS: &str =
    "enum Side { buy, sell }\nstruct S<...Ps> { a: tuple<...Ps>\n b: tuple<...Ps> }";

/// The expression that constructs `S` from `fields`.
fn constructed(fields: &str) -> String {
    format!("{{ let s = S({fields})\n true }}")
}

/// Both readings of each call, given `chosen`, report the same `codes`.
/// EXPR-9: to compare unsized lists, choose the whole list (`[1]`).
/// Writing `[chosen]` around a graph connection fixes its length to one.
fn check_both_codes(declaration: &str, cases: &[(&str, &str, &[&str])]) {
    for (chosen, call, codes) in cases {
        let [early, late] = both_codes(declaration, chosen, call);
        assert_eq!(early, *codes, "early: {declaration}\n{call} with {chosen}");
        assert_eq!(late, *codes, "late: {declaration}\n{call} with {chosen}");
    }
}

const NULL: &str = "type/null.context_type";
const EMPTY: &str = "type/sequence.context_type";
const MISMATCH: &str = "type/type.mismatch";
const NO_CANDIDATE: &str = "operator/operator.no_candidate";

/// GEN-2b (item 4), GEN-10, TYPE-5: the fields that share a pack settle
/// together, and each is then held to it, a contextual entry included.
#[test]
fn partial_pack_of_a_constructor_settles_all_its_fields() {
    for (chosen, fields, codes) in [
        (
            "1",
            "a: (chosen, null), b: (chosen, null)",
            &[NULL, NULL][..],
        ),
        ("1", "a: (chosen, null), b: (1, 2)", &[MISMATCH]),
        ("1", "a: (chosen, 1), b: (1, null)", &[MISMATCH]),
        ("(1, 2)", "a: (1, null), b: chosen", &[MISMATCH]),
        ("(1, 2, 3)", "a: (1, null), b: chosen", &[MISMATCH]),
        ("(1, 2)", "a: (1, [null]), b: chosen", &[MISMATCH]),
        (
            "1",
            "a: (chosen, { let k = 1\n null }), b: (chosen, 1)",
            &[MISMATCH],
        ),
        (
            "1",
            "a: (chosen, .bad), b: (1, Side.buy)",
            &["name/member.unknown"],
        ),
        (
            "1",
            "a: (chosen, .bad), b: (chosen, Side.buy)",
            &["name/member.unknown"],
        ),
    ] {
        check_both_codes(TWO_FIELDS, &[(chosen, &constructed(fields), codes)]);
    }
    for (chosen, fields, expected) in [
        (
            "1",
            "a: (chosen, .buy), b: (chosen, Side.sell)",
            "S<i64, Side>",
        ),
        (
            "(1.5, Side.sell)",
            "a: (1, .buy), b: chosen",
            "S<f64, Side>",
        ),
        ("(1, 2)", "a: chosen, b: chosen", "S<i64, i64>"),
    ] {
        let late = late_pack_call(TWO_FIELDS, chosen, &constructed(fields));
        assert_eq!(late.summary(), NONE, "{fields}\n{}", late.report);
        let mut found = Vec::new();
        let instance = instance_called_by(&late, body(&late, "run_it"));
        walk_statements(&instance.statements, &mut |value: &Expr| {
            if matches!(value.kind, ExprKind::Construct { .. }) {
                found.push(value.ty.to_string());
            }
        });
        assert_eq!(found, [expected], "{fields}");
    }
}

/// CTRL-1, CTRL-13, TYPE-7: an `if` with no `else`, or one whose other branch
/// returns, has the one branch held to the settled field.
#[test]
fn partial_pack_of_a_constructor_completes_the_branch_of_an_if() {
    const UNKNOWN: &str = "name/member.unknown";
    for (entry, given, codes) in [
        ("if true { .bad }", "Side.buy", &[UNKNOWN][..]),
        (
            "if true { .bad } else { return true }",
            "Side.buy",
            &[UNKNOWN],
        ),
        (
            "if false { return true } else { .bad }",
            "Side.buy",
            &[UNKNOWN],
        ),
        (
            "if true { if true { .bad } } else { .buy }",
            "Side.buy",
            &[UNKNOWN],
        ),
        ("if true { null }", "1", &[MISMATCH]),
        ("if true { (1, null) }", "(1, 2)", &[MISMATCH]),
        ("if true { .buy }", "Side.buy", &[]),
        ("if true { .buy } else { return true }", "Side.buy", &[]),
        ("if true { [] }", "[1]", &[]),
    ] {
        let fields = format!("a: (chosen, {entry}), b: (chosen, {given})");
        check_both_codes(TWO_FIELDS, &[("1", &constructed(&fields), codes)]);
    }
}

/// TYPE-14, GEN-10: a scalar beside the pack keeps its nullable field.
#[test]
fn partial_pack_of_a_constructor_keeps_the_places_beside_it() {
    check_both_codes(
        "struct S<U, ...Ps> { u: U\n a: tuple<U?, ...Ps> }",
        &[("1", &constructed("u: chosen, a: (null, 1, null)"), &[NULL])],
    );
}

/// CTRL-1, CTRL-10, TYPE-14: a block and an `if` are held to the pack that
/// another argument decides.
#[test]
fn partial_pack_replays_a_block_and_an_if() {
    check_both_codes(
        TWO_TUPLES,
        &[
            (
                "1",
                "f((chosen, if true { null } else { null }), (1, 1))",
                &[MISMATCH, MISMATCH],
            ),
            (
                "(1, 1)",
                "f((1, if true { null } else { null }), chosen)",
                &[MISMATCH, MISMATCH],
            ),
            (
                "1",
                "f((chosen, { let k = 1\n null }), (1, 1))",
                &[MISMATCH],
            ),
            (
                "(1, 1)",
                "f((1, { let k = 1\n null }), chosen)",
                &[MISMATCH],
            ),
        ],
    );
    let sided = format!("enum Side {{ buy, sell }}\n{TWO_TUPLES}");
    for (chosen, call) in [
        (
            "1",
            "f((chosen, if true { .buy } else { .sell }), (1, Side.buy))",
        ),
        (
            "(1, Side.buy)",
            "f((1, { let k = 1\n if k == 1 { .buy } else { .sell } }), chosen)",
        ),
    ] {
        check_pack_types(&sided, chosen, call, &["i64", "Side"]);
    }
}

/// GEN-2b (item 4), FN-17: a callback between two tuples decides the pack
/// before the second does.
#[test]
fn partial_pack_is_decided_in_declared_order() {
    let declaration = "const fn whole(t: tuple<f64, list<i64>>) -> bool => true\n\
        const fn f<...Ps>(a: tuple<...Ps>, cb: const fn(tuple<...Ps>) -> bool, b: tuple<...Ps>) -> bool => true";
    for (chosen, call) in [
        ("1", "f((1, []), whole, (1, [1]))"),
        (
            "1",
            "f((1, []), fn(t: tuple<f64, list<i64>>) => true, (1, [1]))",
        ),
        ("1.5", "f((chosen, []), whole, (1, [1]))"),
    ] {
        check_pack_types(declaration, chosen, call, &["f64", "list<i64>"]);
    }
    check_both_codes(
        declaration,
        &[("1", "f((1, [1]), whole, (1, [1]))", &[MISMATCH])],
    );
}

/// GEN-2b (item 4), FN-17: the callback decides its own pack whatever
/// becomes of another, open or still to settle.
#[test]
fn partial_pack_is_decided_beside_an_unrelated_one() {
    let declaration = "const fn whole(t: tuple<f64, list<i64>>) -> bool => true\n\
        const fn f<...Qs, ...Ps>(q: tuple<...Qs>, a: tuple<...Ps>, cb: const fn(tuple<...Ps>) -> bool, b: tuple<...Ps>, r: tuple<...Qs>) -> bool => true";
    check_both_codes(
        declaration,
        &[
            ("1", "f((1, []), (1, []), whole, (1, [1]), (1, [1]))", &[]),
            (
                "1",
                "f((chosen, []), (1, []), whole, (1, [1]), (1, [1]))",
                &[],
            ),
            (
                "[1]",
                "f((1, chosen), (1, []), whole, (1, [1]), (1, [1]))",
                &[],
            ),
            (
                "1",
                "f((1, []), (1, []), whole, (true, [1]), (1, [1]))",
                &[MISMATCH],
            ),
        ],
    );
}

/// GEN-2, FN-17: a callback that names a pack an earlier tuple settled
/// still decides the other pack it names, before a later tuple does (#2100).
#[test]
fn settled_pack_leaves_a_callback_to_decide_another() {
    let declaration = "const fn whole(t: tuple<f64>, u: tuple<i64>) -> bool => true\n\
        const fn f<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<...Ps>, tuple<...Qs>) -> bool, b: tuple<...Ps>) -> bool => true";
    let call = "f((1,), whole, (1,))";
    let early = early_pack_call(declaration, "1", call);
    assert_eq!(early.summary(), NONE, "{}", early.report);
    assert_eq!(pack_types(body(&early, "run_it")), [["i64"], ["f64"]]);
    check_both_codes(
        declaration,
        &[
            ("1", call, &[]),
            ("1", "f((chosen,), whole, (1,))", &[]),
            ("1", "f((1,), whole, (true,))", &[MISMATCH]),
            ("1", "f((1.5,), whole, (1,))", &[MISMATCH]),
        ],
    );
}

/// GEN-2, GEN-10, FN-17: so does one that supplies the other pack through its
/// result, whose width is the callback's own (#2100).
#[test]
fn settled_pack_leaves_a_callback_result_to_decide_another() {
    let declaration = "const fn whole(u: tuple<i64>) -> tuple<f64, f64> => (1.5, 2.5)\n\
        const fn f<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<...Qs>) -> tuple<...Ps>, b: tuple<...Ps>) -> bool => true";
    for call in [
        "f((1,), whole, (1, 2))",
        "f((1,), fn(u) => (1.5, 2.5), (1, 2))",
        "f((1,), fn(u) => if u[0] == 1 { (1.5, 2.5) } else { (2.5, 1.5) }, (1, 2))",
    ] {
        let early = early_pack_call(declaration, "1", call);
        assert_eq!(early.summary(), NONE, "{call}\n{}", early.report);
        assert_eq!(
            pack_types(body(&early, "run_it")),
            [vec!["i64"], vec!["f64", "f64"]],
            "{call}"
        );
    }
    check_both_codes(
        declaration,
        &[
            ("1", "f((chosen,), whole, (1, 2))", &[]),
            ("1", "f((1,), whole, (1, true))", &[MISMATCH]),
        ],
    );
}

/// GEN-2, FN-17d: the types a function type fixes beside an undecided pack
/// still give a generic function its arguments, in its result and in an
/// input, and an anonymous function's value its place (#2100).
#[test]
fn undecided_pack_keeps_the_fixed_types_beside_it() {
    let declaration = "const fn made<T>(u: tuple<i64>) -> tuple<list<T>, f64> => ([], 1.5)\n\
        const fn taken<T>(t: tuple<list<T>, f64>, u: tuple<i64>) -> bool => true\n\
        const fn beside<T, ...Us>(u: tuple<...Us>) -> tuple<list<T>, f64> => ([], 1.5)\n\
        const fn f<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<...Qs>) -> tuple<list<i64>, ...Ps>, b: tuple<...Ps>) -> bool => true\n\
        const fn g<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<list<i64>, ...Ps>, tuple<...Qs>) -> bool, b: tuple<...Ps>) -> bool => true";
    for call in [
        "f((1,), made, (1,))",
        "f((1,), beside, (1,))",
        "f((1,), fn(u) => ([], 1.5), (1,))",
        "f((1,), fn(u) { return ([], 1.5) }, (1,))",
        // CTRL-10, FN-17c: the list needs its place in both branches.
        "f((1,), fn(u) => if u[0] == 1 { ([], 1.5) } else { ([], 2.5) }, (1,))",
        "f((1,), fn(u) { if u[0] == 1 { return if chosen == 1 { ([], 1.5) } else { ([], 2.5) } }\nreturn ([], 3.5) }, (1,))",
        // CTRL-6: switch cases contain separate returns.
        "f((1,), fn(u) { switch u[0] { case 1: return ([], 1.5)\ndefault: return ([], 2.5) } }, (1,))",
        "g((1,), taken, (1,))",
    ] {
        let early = early_pack_call(declaration, "1", call);
        assert_eq!(early.summary(), NONE, "{call}\n{}", early.report);
        assert_eq!(
            pack_types(body(&early, "run_it")),
            [["i64"], ["f64"]],
            "{call}"
        );
    }
    check_both_codes(
        declaration,
        &[
            ("1", "f((chosen,), made, (1,))", &[]),
            ("1", "f((1,), made, (true,))", &[MISMATCH]),
        ],
    );
}

/// GEN-10, FN-17d: a pack of the callback's own that the settled types decide
/// gives its result a width, beside a type that only the result decides (#2100).
#[test]
fn settled_pack_gives_a_callbacks_own_pack_its_width() {
    let declaration = "native const fn after<T, ...Us>(u: tuple<...Us>) -> tuple<list<T>, ...Us>\n\
        const fn f<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<...Qs>) -> tuple<list<i64>, ...Ps>, b: tuple<...Ps>) -> bool => true";
    let call = "f((1.5,), after, (1,))";
    let early = early_pack_call(declaration, "1", call);
    assert_eq!(early.summary(), NONE, "{}", early.report);
    assert_eq!(pack_types(body(&early, "run_it")), [["f64"], ["f64"]]);
}

/// GEN-3, GEN-10, FN-17d: so does one that an input can split only once
/// another has decided the pack beside it, in either order (#2100).
#[test]
fn split_input_gives_a_callbacks_own_pack_its_types() {
    let declaration = "native const fn after<T, ...Us, ...Vs>(u: tuple<...Us, ...Vs>, v: tuple<...Vs>) -> tuple<list<T>, ...Us>\n\
        native const fn before<T, ...Us, ...Vs>(v: tuple<...Vs>, u: tuple<...Us, ...Vs>) -> tuple<list<T>, ...Us>\n\
        const fn f<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<...Qs>, tuple<i64>) -> tuple<list<i64>, ...Ps>, b: tuple<...Ps>) -> bool => true\n\
        const fn g<...Qs, ...Ps>(q: tuple<...Qs>, cb: const fn(tuple<i64>, tuple<...Qs>) -> tuple<list<i64>, ...Ps>, b: tuple<...Ps>) -> bool => true";
    for call in ["f((1.5, 1), after, (1,))", "g((1.5, 1), before, (1,))"] {
        let early = early_pack_call(declaration, "1", call);
        assert_eq!(early.summary(), NONE, "{call}\n{}", early.report);
        assert_eq!(
            pack_types(body(&early, "run_it")),
            [vec!["f64", "i64"], vec!["f64"]],
            "{call}"
        );
    }
}

/// GEN-2, GEN-2b (item 4), FN-17: an input that has only a width leaves the
/// pack to the callback's result, with no later argument to decide it (#2100).
#[test]
fn callback_result_decides_a_pack_its_input_leaves_open() {
    let declaration =
        "const fn f<...Ps>(cb: const fn(tuple<...Ps>) -> tuple<...Ps>) -> bool => true";
    let early = early_pack_call(declaration, "1", "f(fn(t) => (1.5,))");
    assert_eq!(early.summary(), NONE, "{}", early.report);
    assert_eq!(pack_types(body(&early, "run_it")), [["f64"]]);
}

/// GEN-2, GEN-7, GEN-17, FN-17: the instance holds a callback to the pack
/// that a graph value settles, as the direct call does, and selects a generic
/// function or an operator by it (#2103). An operator that no candidate fits
/// has none (GEN-5).
#[test]
fn settled_pack_checks_a_named_callback() {
    let declaration = format!(
        "const fn text(t: tuple<f64, str>) -> bool => true\n\
         const fn second<T>(t: tuple<f64, T>) -> bool => true\n\
         operator judged<T>(t: T) -> bool\n\
         impl const fn judged(t: tuple<f64, f64>) -> bool => true\n\
         {TUPLE_AND_CALLBACK}"
    );
    check_both_codes(
        &declaration,
        &[
            ("1.5", "f((1.5, chosen), text)", &[MISMATCH]),
            (
                "1.5",
                "f((1.5, chosen), fn(t: tuple<f64, str>) => true)",
                &[MISMATCH],
            ),
            ("\"a\"", "f((1.5, chosen), text)", &[]),
            ("1.5", "f((1.5, chosen), second)", &[]),
            ("1.5", "f((1.5, chosen), judged)", &[]),
            ("\"a\"", "f((1.5, chosen), judged)", &[NO_CANDIDATE]),
        ],
    );
}

/// GEN-2b (item 4), FN-8: what a partial tuple says of a type is no place
/// for the values, whether they decide the pack or lack context too.
#[test]
fn partial_pack_gives_its_values_no_place() {
    check_pack_types(
        TUPLE_AND_VALUES,
        "[1]",
        "f((1, []), 1.5, chosen)",
        &["f64", "list<i64>"],
    );
    check_both_codes(
        TUPLE_AND_VALUES,
        &[
            ("1", "f((1, null), 1, null)", &[NULL, NULL]),
            ("1", "f((1, null), null, 1)", &[NULL, NULL]),
            ("1", "f((chosen, null), null, 1)", &[NULL, NULL]),
        ],
    );
}

/// TYPE-14, ERR-9: an entry beside the pack is read in its own place.
#[test]
fn partial_pack_keeps_the_places_beside_it() {
    for (declaration, call, codes) in [
        (
            "const fn f<...Ps>(a: tuple<i64?, ...Ps>) -> bool => true",
            "f((null, chosen, null))",
            &[NULL][..],
        ),
        (
            "enum Side { buy, sell }\nconst fn f<...Ps>(a: tuple<Side, ...Ps>) -> bool => true",
            "f((.bad, chosen, null))",
            &["name/member.unknown", NULL],
        ),
        (
            "const fn f<U, ...Ps>(u: U, a: tuple<U?, ...Ps>) -> bool => true",
            "f(chosen, (null, 1, null))",
            &[NULL],
        ),
        (
            "const fn f<...Ps>(a: tuple<tuple<...Ps>, tuple<...Ps>?>) -> bool => true",
            "f(((chosen, null), null))",
            &[NULL],
        ),
    ] {
        check_both_codes(declaration, &[("1", call, codes)]);
    }
}

/// GEN-2b, GEN-10: the bounds judge the width that decides the pack.
#[test]
fn partial_pack_checks_its_bounds_once_decided() {
    let declaration = "const fn f<...Ps{3}>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool => true";
    check_both_codes(
        declaration,
        &[("(1, 2, 3)", "f((null, 1), chosen)", &[MISMATCH])],
    );
    let late = late_pack_call(declaration, "(1, 2)", "f((null, 1), chosen)");
    assert_eq!(late.findings.len(), 1, "{}", late.report);
    assert_eq!(late.findings[0].code, "type/pack.cardinality");
}

/// GEN-10c: so for a constructor, once, whichever entries lack a type.
#[test]
fn partial_pack_of_a_constructor_checks_its_bounds_once_decided() {
    const ARGUMENT_COUNT: &str = "type/generic.argument_count";
    let bounded = |bounds: &str| TWO_FIELDS.replace("S<...Ps>", &format!("S<...Ps{bounds}>"));
    let three = [
        (
            "1",
            "a: (chosen, .buy), b: (chosen, Side.buy)",
            &[ARGUMENT_COUNT][..],
        ),
        (
            "(1, Side.buy)",
            "a: (1, .buy), b: chosen",
            &[ARGUMENT_COUNT],
        ),
        ("(1, 2)", "a: chosen, b: chosen", &[ARGUMENT_COUNT]),
        ("1", "a: (chosen, 1), b: (chosen, 1)", &[ARGUMENT_COUNT]),
        (
            "1",
            "a: (chosen, null), b: (chosen, 1)",
            &[ARGUMENT_COUNT, MISMATCH],
        ),
        (
            "1",
            "a: (chosen, null), b: (chosen, null)",
            &[ARGUMENT_COUNT],
        ),
        ("1", "a: (chosen, .buy, 1), b: (chosen, Side.buy, 1)", &[]),
    ];
    for (chosen, fields, codes) in three {
        check_both_codes(&bounded("{3}"), &[(chosen, &constructed(fields), codes)]);
    }
    let fields = "a: (chosen, .buy), b: (chosen, Side.buy)";
    check_both_codes(&bounded("{1:2}"), &[("1", &constructed(fields), &[])]);
    let beside = "struct S<U, ...Ps{3}> { u: U\n a: tuple<...Ps> }";
    check_both_codes(
        beside,
        &[("1", &constructed("u: chosen, a: (1, 2)"), &[ARGUMENT_COUNT])],
    );
}

/// GEN-2b (item 4), GEN-7a: a fault no instance can repair is the
/// declaration's, and what an instance can still settle is left to it.
#[test]
fn partial_pack_reports_where_it_is_declared() {
    let uninstantiated = |declaration: &str, call: &str| {
        late(&format!(
            "{declaration}\nfn wrapper<T>(const input: T) -> bool {{\n    let chosen = if predicate(input) {{ 1 }}\n    return {call}\n}}\n"
        ))
    };
    let nested = "const fn f<...Ps>(a: tuple<tuple<...Ps>, tuple<...Ps>?>) -> bool => true";
    let list = "const fn f<...Ps>(a: list<tuple<...Ps>>) -> bool => true";
    let set = "const fn f<...Ps>(a: set<tuple<...Ps>>) -> bool => true";
    let dict = "const fn f<...Ps>(a: dict<i64, tuple<...Ps>>) -> bool => true";
    let keys = "const fn f<...Ps>(a: dict<tuple<...Ps>, i64>) -> bool => true";
    let sides = "const fn f<...Ps>(a: dict<tuple<...Ps>, tuple<...Ps>>) -> bool => true";
    let fields = "struct S<...Ps> { a: dict<tuple<...Ps>, tuple<...Ps>> }";
    let sided = constructed("a: {(chosen, null): (chosen, null)}");
    let parts = "const fn f<...Ps>(a: tuple<tuple<...Ps>, i64, tuple<...Ps>>) -> bool => true";
    let list_and_tuple =
        "const fn f<...Ps>(a: list<tuple<...Ps>>, b: tuple<...Ps>) -> bool => true";
    let item = "struct Item<A> { first: A\n note: str? }\nconst fn f<...Ps>(a: tuple<...Ps>) -> bool => true";
    for (declaration, call, codes) in [
        (ONE_TUPLE, "f((chosen, null))", &[NULL][..]),
        (ONE_TUPLE, "f((chosen, []))", &[EMPTY]),
        (TWO_TUPLES, "f((chosen, null), (1, null))", &[NULL, NULL]),
        (ONE_TUPLE, "f((chosen, 1))", &[]),
        (nested, "f(((chosen, 1), null))", &[]),
        (item, "f((Item(first: chosen, note: null),))", &[]),
        (ONE_TUPLE, "f((chosen, if true { null }))", &[NULL]),
        (
            ONE_TUPLE,
            "f((chosen, if true { null } else { return true }))",
            &[NULL],
        ),
        (ONE_TUPLE, "f((chosen, if true { chosen }))", &[]),
        (list, "f([(chosen, null)])", &[NULL]),
        (list, "f([(chosen, [])])", &[EMPTY]),
        (list, "f([(chosen, null), (1, [])])", &[NULL, EMPTY]),
        (
            list_and_tuple,
            "f([(chosen, null)], (1, null))",
            &[NULL, NULL],
        ),
        (list, "f([(chosen, 1)])", &[]),
        (list, "f([(chosen, null), (chosen, 1)])", &[NULL]),
        (list, "f([(chosen, 1), (chosen, { null })])", &[NULL]),
        // GEN-7: an instance can make the first position nullable.
        (list, "f([(null, 1), (chosen, 1)])", &[]),
        (
            list_and_tuple,
            "f([(chosen, null)], (chosen, 1))",
            &[MISMATCH],
        ),
        (set, "f({(chosen, null),})", &[NULL]),
        (set, "f({(chosen, []),})", &[EMPTY]),
        (set, "f({(chosen, 1),})", &[]),
        (dict, "f({1: (chosen, null)})", &[NULL]),
        (dict, "f({1: (chosen, null), 2: (1, [])})", &[NULL, EMPTY]),
        (dict, "f({1: (chosen, null), 2: (chosen, 1)})", &[MISMATCH]),
        (keys, "f({(chosen, null): 1})", &[NULL]),
        (sides, "f({(chosen, null): (chosen, null)})", &[NULL, NULL]),
        (fields, &sided, &[NULL, NULL]),
        (sides, "f({(chosen, null): (chosen, 1)})", &[]),
        (
            parts,
            "f(((chosen, null), 1, (chosen, [])))",
            &[NULL, EMPTY],
        ),
        (parts, "f(((chosen, null), 1, (chosen, 1)))", &[NULL]),
        (parts, "f(((chosen, [1]), 1, (chosen, [])))", &[]),
    ] {
        let checked = uninstantiated(declaration, call);
        let found: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| &finding.code)
            .collect();
        assert_eq!(found, codes, "{call}\n{}", checked.report);
    }
}

/// GEN-2b, GEN-3, EXPR-9: a field of a partial tuple is read against the
/// types a later field gives the pack, as an argument of a function is.
#[test]
fn partial_pack_reads_a_field_as_an_argument() {
    let function = &format!("enum Side {{ buy, sell }}\n{TWO_TUPLES}");
    let some_if = |value: &str| format!("if true {{ {value} }}");
    let left_if = |value: &str| format!("if true {{ {value} }} else {{ return true }}");
    for (first, second, code) in [
        // CTRL-13, EXPR-9: an aggregate has no place in a scalar.
        ("[null]", "1", MISMATCH),
        // TYPE-7: the decided type names the member's enum.
        ("{1: .bad}", "{1: Side.buy}", "name/member.unknown"),
        ("[1: .bad]", "{1: Side.buy}", "name/member.unknown"),
        // ERR-2: so does it say what an `ok` or an `err` is.
        ("ok(1)", "1", "type/result.context_type"),
        ("err(1)", "1", "type/result.context_type"),
        // EXPR-9, ERR-9: the incompatible collection is reported once.
        ("[1: .buy]", "{(1, Side.buy),}", MISMATCH),
        ("{1: .buy}", "{(1, Side.buy),}", MISMATCH),
        ("{.buy,}", "[Side.buy]", EMPTY),
    ] {
        for first in [first.to_owned(), some_if(first), left_if(first)] {
            let fields = format!("a: (chosen, {first}), b: (chosen, {second})");
            let call = format!("f((chosen, {first}), (chosen, {second}))");
            check_both_codes(TWO_FIELDS, &[("1", &constructed(&fields), &[code])]);
            check_both_codes(function, &[("1", &call, &[code])]);
        }
    }
    for (first, second) in [
        ("{1: .buy}", "{1: Side.buy}"),
        ("[1: .buy]", "{1: Side.buy}"),
        ("[.buy]", "{Side.buy,}"),
        ("null", "if true { 1 }"),
    ] {
        for first in [first.to_owned(), left_if(first)] {
            let fields = format!("a: (chosen, {first}), b: (chosen, {second})");
            let call = format!("f((chosen, {first}), (chosen, {second}))");
            check_both_codes(TWO_FIELDS, &[("1", &constructed(&fields), &[])]);
            check_both_codes(function, &[("1", &call, &[])]);
        }
    }
    let kept = "a: (chosen, if true { [1: .buy] }), b: (chosen, {1: Side.buy})";
    check_both_codes(TWO_FIELDS, &[("1", &constructed(kept), &[])]);
}

/// GEN-2, GEN-12, EXPR-5, EXPR-9: a tuple with a part still to settle gives
/// a later one the places it knows, and once settled the later one is held to
/// it, a set and a dictionary as a list is.
#[test]
fn a_waiting_part_is_a_place_for_later_arguments() {
    let declared = "const fn id<V>(value: V) -> V => value\n";
    for (chosen, first, second, codes) in [
        ("[1]", "chosen", "1", &[MISMATCH][..]),
        ("1", "(1, chosen)", "chosen", &[MISMATCH]),
        ("1", "{1: chosen}", "chosen", &[MISMATCH]),
        ("[1]", "chosen", "(1, 1)", &[MISMATCH]),
        ("1", "{1: chosen}", "null", &[MISMATCH]),
        ("1", "{chosen: 1}", "null", &[MISMATCH]),
        ("1", "{chosen,}", "null", &[MISMATCH]),
        ("1", "({chosen,}, 1)", "null", &[MISMATCH]),
        ("1", "{chosen,}", "{1: chosen}", &[MISMATCH]),
        ("1", "{1: chosen}", "[1: chosen]", &[]),
        ("1", "{1: chosen}", "[1: 1]", &[]),
        ("1", "{chosen,}", "[chosen]", &[]),
        ("1", "{chosen,}", "[1]", &[]),
        ("1", "{1: chosen}", "[]", &[]),
        ("1", "(chosen, 1.5)", "(1, id(1))", &[]),
        ("1", "{1: (chosen, 1.5)}", "{1: (1, id(1))}", &[]),
    ] {
        let call = format!("f((1, {first}), (1, {second}))");
        let fields = constructed(&format!("a: (1, {first}), b: (1, {second})"));
        check_both_codes(
            &format!("{declared}{TWO_TUPLES}"),
            &[(chosen, &call, codes)],
        );
        check_both_codes(
            &format!("{declared}{TWO_FIELDS}"),
            &[(chosen, &fields, codes)],
        );
    }
    check_pack_types(ONE_TUPLE, "[1]", "f((1, chosen))", &["i64", "list<i64>"]);
    for (entry, ty) in [
        ("{chosen,}", "set<i64>"),
        ("{1: chosen}", "dict<i64, i64>"),
        ("{ {chosen: 1} }", "dict<i64, i64>"),
    ] {
        check_pack_types(ONE_TUPLE, "1", &format!("f((1, {entry}))"), &["i64", ty]);
    }
}

/// GEN-2b (item 4), EXPR-9: a part that a later tuple gave a type does not
/// make a partial tuple whole, and the entries of a set or a dictionary are
/// fitted to the pack one by one, as those of a list are.
#[test]
fn a_partial_tuple_decides_nothing_once_the_graph_settles() {
    for (chosen, first, second, codes) in [
        ("1.5", "(1, [])", "(chosen, [1])", &[][..]),
        ("1.5", "(1, [])", "({ chosen }, [1])", &[]),
        ("1.5", "(1, .buy)", "(chosen, Side.buy)", &[]),
        ("1", "([1: 1], [])", "(if true { {1: chosen} }, {1,})", &[]),
        ("1.5", "(\"x\", [])", "(chosen, [1])", &[MISMATCH]),
        ("1.5", "({1: chosen}, 1)", "({1: 1}, 1)", &[]),
        ("1.5", "({1: [chosen]}, 1)", "([1: [1]], 1)", &[]),
        ("({1: 1.5}, 1)", "chosen", "({1: 1}, 1)", &[]),
        ("({1: 1}, 1)", "chosen", "({1: if true { 1 }}, 1)", &[]),
        (
            "({1: 1}, 1)",
            "chosen",
            "({1: if true { null } else { 1 }}, 1)",
            &[MISMATCH],
        ),
    ] {
        let function = format!("enum Side {{ buy, sell }}\n{TWO_TUPLES}");
        let call = format!("f({first}, {second})");
        let fields = constructed(&format!("a: {first}, b: {second}"));
        check_both_codes(&function, &[(chosen, &call, codes)]);
        check_both_codes(TWO_FIELDS, &[(chosen, &fields, codes)]);
    }
}

/// EXPR-9, GEN-2b: the type a set or a dictionary takes once it settles holds
/// for the entries that were already known, as it does in a list.
#[test]
fn a_late_collection_is_held_to_every_entry() {
    for (chosen, first, second, codes) in [
        ("1", "{chosen,}", "[chosen, true]", &[MISMATCH][..]),
        ("1", "{chosen,}", "{chosen, true}", &[MISMATCH]),
        ("1", "{chosen, true}", "{chosen,}", &[MISMATCH]),
        ("1", "[chosen, 1]", "[chosen, true]", &[MISMATCH]),
        ("1", "{1: chosen}", "{1: chosen, true: 1}", &[MISMATCH]),
        (
            "1",
            "{1: [chosen]}",
            "{1: [chosen], 2: [\"x\"]}",
            &[MISMATCH],
        ),
        ("1", "{chosen,}", "[chosen, 1]", &[]),
        ("1", "{1: chosen}", "{1: chosen, 2: 1}", &[]),
        ("1.5", "{1: [chosen]}", "{1: [chosen], 2: [1]}", &[]),
    ] {
        let call = format!("f((1, {first}), (1, {second}))");
        let fields = constructed(&format!("a: (1, {first}), b: (1, {second})"));
        check_both_codes(TWO_TUPLES, &[(chosen, &call, codes)]);
        check_both_codes(TWO_FIELDS, &[(chosen, &fields, codes)]);
    }
    // The first entry of a list is no place for the next, as the first value
    // of a dictionary is.
    check_both_codes(
        ONE_TUPLE,
        &[("1.5", "f((1, [[chosen], [1]]))", &[MISMATCH])],
    );
    check_both_codes(ONE_TUPLE, &[("1.5", "f((1, {1: [chosen], 2: [1]}))", &[])]);
}

/// ERR-12, EXPR-5, GEN-7: a `T?` given where only the shape of the `T` is
/// known is read once the graph settles it, and not rejected before.
#[test]
fn a_nullable_waits_for_the_type_of_its_place() {
    let maybe = "const fn maybe() -> list<i64>? => [1]\n";
    for (chosen, first, second, codes) in [
        ("[1]", "chosen", "if true { [1] }", &[][..]),
        ("[1]", "chosen", "{ if true { [1] } }", &[]),
        ("[1]", "chosen", "if true { if true { [1] } }", &[]),
        ("[1]", "chosen", "if true { [] }", &[]),
        ("[1]", "chosen", "maybe()", &[]),
        ("1", "(chosen, 1)", "if true { (1, 1) }", &[]),
        ("1", "{chosen,}", "if true { {1,} }", &[]),
        ("1", "{1: [chosen]}", "{1: if true { [1] }}", &[]),
        ("[1]", "chosen", "if true { \"x\" }", &[MISMATCH]),
        ("[1]", "chosen", "if true { [\"x\"] }", &[MISMATCH]),
        (
            "[1]",
            "chosen",
            "if true { null } else { [1] }",
            &[MISMATCH],
        ),
    ] {
        let call = format!("f((1, {first}), (1, {second}))");
        let fields = constructed(&format!("a: (1, {first}), b: (1, {second})"));
        let function = format!("{maybe}{TWO_TUPLES}");
        check_both_codes(&function, &[(chosen, &call, codes)]);
        check_both_codes(&format!("{maybe}{TWO_FIELDS}"), &[(chosen, &fields, codes)]);
        // GEN-7: so where no instance is made.
        if codes.is_empty() {
            let declared = late(&format!(
                "{function}\nfn wrapper<T>(const input: T) -> bool {{\n    let chosen = if predicate(input) {{ {chosen} }}\n    return {call}\n}}\n"
            ));
            assert_eq!(declared.summary(), NONE, "{call}\n{}", declared.report);
        }
    }
}

/// EXPR-5, EXPR-9, CTRL-10: an argument read before the pack that gives it a
/// type settles is read again in that type, so every part of it is judged.
#[test]
fn a_placed_argument_is_read_in_its_settled_type() {
    for (chosen, first, second, codes) in [
        ("[1]", "chosen", "if true { [1, true] }", &[MISMATCH][..]),
        ("[1]", "chosen", "[1, true]", &[MISMATCH]),
        ("1", "{chosen,}", "if true { {1, true} }", &[MISMATCH]),
        ("1", "{chosen,}", "{1, true}", &[MISMATCH]),
        (
            "1",
            "{1: chosen}",
            "if true { {1: 1, 2: true} }",
            &[MISMATCH],
        ),
        ("1", "{1: chosen}", "{1: 1, 2: 1, 3: true}", &[MISMATCH]),
        (
            "[1]",
            "(chosen, 1)",
            "if true { ([1, true], 1) }",
            &[MISMATCH],
        ),
        (
            "[1]",
            "chosen",
            "if true { if true { [1] } else { [true] } }",
            &[MISMATCH],
        ),
        (
            "[1]",
            "chosen",
            "if true { if true { [\"x\"] } else { [1] } }",
            &[MISMATCH],
        ),
        (
            "1",
            "{chosen,}",
            "if true { if true { {1,} } else { {true,} } }",
            &[MISMATCH],
        ),
        (
            "1",
            "(chosen, 1)",
            "if true { if true { (1, 1) } else { (true, 1) } }",
            &[MISMATCH],
        ),
        (
            "[1]",
            "chosen",
            "if true { if true { [1] } else { [2] } }",
            &[],
        ),
        ("[[1.5]]", "chosen", "[[1.5], [1]]", &[]),
        // GEN-2, EXPR-9: a list of two types decides nothing, and takes the
        // type the next tuple gives the pack.
        ("[1.5]", "[chosen, [1]]", "[[1]]", &[MISMATCH]),
        ("[1.5]", "[chosen, [1]]", "[[1.5]]", &[]),
    ] {
        let call = format!("f((1, {first}), (1, {second}))");
        let fields = constructed(&format!("a: (1, {first}), b: (1, {second})"));
        check_both_codes(TWO_TUPLES, &[(chosen, &call, codes)]);
        check_both_codes(TWO_FIELDS, &[(chosen, &fields, codes)]);
    }
    // One whose entries conflict has no type, and says so.
    for entry in ["[1, true]", "if true { [1, true] }", "{1, true}"] {
        let call = format!("f(({entry}, chosen))");
        check_both_codes(ONE_TUPLE, &[("1", &call, &[MISMATCH])]);
    }
}

/// GEN-3, CTRL-10: the `requires` is judged where the branches of such an
/// argument have no type but their place's.
#[test]
fn a_placed_branch_is_held_to_the_requirement() {
    let function = "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool requires each A in types(Ps) { A == str } => true";
    for (first, second) in [
        ("[chosen]", "if true { if true { [1] } else { [2] } }"),
        ("{chosen,}", "if true { if true { {1,} } else { {2,} } }"),
        (
            "(chosen, 1)",
            "if true { if true { (1, 1) } else { (2, 1) } }",
        ),
        ("[chosen]", "if true { [1] }"),
    ] {
        let call = format!("f((1, {first}), (1, {second}))");
        check_both_codes(function, &[("1", &call, &["constraint/requires.unmet"])]);
    }
}

/// EXPR-9, TYPE-5, GEN-3: so is a constructor that holds the tuple.
#[test]
fn a_placed_constructor_is_read_in_its_settled_type() {
    const BOX: &str = "struct Box<V> { val: V }\n";
    let function =
        format!("{BOX}const fn f<...Ps>(a: tuple<...Ps>, b: Box<tuple<...Ps>>) -> bool => true");
    let fields = format!("{BOX}struct S<...Ps> {{ a: tuple<...Ps>\n b: Box<tuple<...Ps>> }}");
    let held = function.replace(
        "=> true",
        "requires each A in types(Ps) { A == str } => true",
    );
    const UNMET: &str = "constraint/requires.unmet";
    for (entry, codes, required) in [
        ("if true { [1, true] }", &[MISMATCH][..], MISMATCH),
        ("[1, true]", &[MISMATCH], MISMATCH),
        (
            "if true { if true { [1] } else { [true] } }",
            &[MISMATCH],
            MISMATCH,
        ),
        ("if true { if true { [1] } else { [2] } }", &[], UNMET),
        ("[1]", &[], UNMET),
        ("[]", &[], UNMET),
    ] {
        for value in [
            format!("Box(val: (1, {entry}))"),
            format!("{{ Box(val: (1, {entry})) }}"),
        ] {
            let call = format!("f((1, chosen), {value})");
            let built = constructed(&format!("a: (1, chosen), b: {value}"));
            check_both_codes(&function, &[("[1]", &call, codes)]);
            check_both_codes(&fields, &[("[1]", &built, codes)]);
            check_both_codes(&held, &[("[1]", &call, &[required])]);
        }
    }
}

/// CTRL-10, CTRL-13, GEN-2b: a conditional whose branches settle late decides
/// the pack with their type, alone or before another tuple.
#[test]
fn a_late_conditional_decides_the_pack() {
    for (chosen, entry, next, codes) in [
        ("[1]", "if true { chosen } else { chosen }", "[1]", &[][..]),
        ("[1.5]", "if true { chosen } else { chosen }", "[1]", &[]),
        ("[1.5]", "if true { chosen } else { [1.5] }", "[1]", &[]),
        ("[1.5]", "if true { [1.5] } else { chosen }", "[1]", &[]),
        ("[1.5]", "if true { chosen } else { [1] }", "[1]", &[]),
        ("[1.5]", "if true { chosen } else { null }", "[1]", &[]),
        ("[1.5]", "if true { null } else { chosen }", "null", &[]),
        (
            "[1.5]",
            "{ if true { if true { chosen } else { chosen } } else { chosen } }",
            "[1]",
            &[],
        ),
        (
            "1",
            "if true { (chosen, 1) } else { (chosen, 1) }",
            "(1, 1)",
            &[],
        ),
        (
            "[1]",
            "if true { chosen } else { chosen }",
            "[true]",
            &[MISMATCH],
        ),
    ] {
        let alone = format!("f((1, {entry}))");
        check_both_codes(ONE_TUPLE, &[(chosen, &alone, &[])]);
        let call = format!("f((1, {entry}), (1, {next}))");
        let fields = constructed(&format!("a: (1, {entry}), b: (1, {next})"));
        check_both_codes(TWO_TUPLES, &[(chosen, &call, codes)]);
        check_both_codes(TWO_FIELDS, &[(chosen, &fields, codes)]);
    }
    let branches = "f((1, if true { [chosen] } else { [true] }))";
    check_both_codes(ONE_TUPLE, &[("1", branches, &[MISMATCH])]);
}

/// GEN-2b, TYPE-5, EXPR-5: the construction then has that type where it is
/// used.
#[test]
fn a_late_conditional_field_gives_the_construction_its_type() {
    let declaration = "struct S<...Ps> { a: tuple<...Ps> }";
    for (chosen, entry) in [
        ("[1]", "if true { chosen } else { chosen }"),
        ("[1]", "if true { chosen } else { [1] }"),
        ("[1]", "{ if true { chosen } else { chosen } }"),
        (
            "[1]",
            "if true { if true { chosen } else { [1] } } else { chosen }",
        ),
        ("[1, 1]", "if true { chosen } else { [1, 1] }"),
        ("[1]", "chosen"),
    ] {
        for (ty, codes) in [("list<str>", &[MISMATCH][..]), ("list<i64>", &[])] {
            let used = format!("{{ let s = S(a: (1, {entry}))\n let used: {ty} = s.a[1]\n true }}");
            check_both_codes(declaration, &[(chosen, &used, codes)]);
        }
    }
}

/// GEN-2b (item 4), TYPE-5, EXPR-9, ERR-9: a constructor in an argument or a
/// field reports the entry of its own that lacks a type, and does so once.
#[test]
fn partial_pack_reports_an_entry_of_a_nested_constructor() {
    const ENUM: &str = "type/enum.context_type";
    let structs = "struct Box<V> { val: V }\nstruct In<...Ps> { t: tuple<...Ps> }\nstruct Two<V> { n: i64?\n v: V }";
    let boxed = "Box<tuple<...Ps>>";
    for (ty, value, codes) in [
        (boxed, "Box(val: (chosen, []))", &[EMPTY][..]),
        (boxed, "Box(val: (chosen, null))", &[NULL]),
        (boxed, "Box(val: (chosen, .bad))", &[ENUM]),
        (boxed, "Box(val: (chosen, Box(val: [])))", &[EMPTY]),
        (boxed, "Box(val: (chosen, 1))", &[]),
        (
            boxed,
            "{ let q = chosen\n Box(val: (q, Box(val: ([q], [])))) }",
            &[EMPTY],
        ),
        (
            boxed,
            "if true { Box(val: (chosen, [])) } else { Box(val: (1, null)) }",
            &[EMPTY, NULL],
        ),
        (
            "Box<Box<tuple<...Ps>>>",
            "Box(val: Box(val: (chosen, [])))",
            &[EMPTY],
        ),
        (
            "list<Box<tuple<...Ps>>>",
            "[Box(val: (chosen, null))]",
            &[NULL],
        ),
        ("In<...Ps>", "In(t: (chosen, null))", &[NULL]),
        ("In<...Ps>", "In(t: (chosen, 1))", &[]),
        (
            "Two<tuple<...Ps>>",
            "Two(v: (chosen, []), n: null)",
            &[EMPTY],
        ),
    ] {
        let function = format!("{structs}\nconst fn f<...Ps>(a: {ty}) -> bool => true");
        check_both_codes(&function, &[("1", &format!("f({value})"), codes)]);
        let construction = format!("{structs}\nstruct S<...Ps> {{ a: {ty} }}");
        check_both_codes(
            &construction,
            &[("1", &constructed(&format!("a: {value}")), codes)],
        );
    }
    let used = "{ let s = S(a: Box(val: (chosen, [])))\n let bad: str = s.a.val[0]\n true }";
    let late = late_pack_call(
        &format!("{structs}\nstruct S<...Ps> {{ a: {boxed} }}"),
        "1",
        used,
    );
    assert!(
        late.findings.iter().any(|finding| finding.code == EMPTY),
        "{}",
        late.report
    );
}

/// GEN-2b, GEN-7, GEN-10, FN-8: a shared value that settles late, a
/// conditional too, gives the pack the type it then has.
#[test]
fn a_late_value_decides_the_pack() {
    for (chosen, value, ty) in [
        ("[1]", "chosen", "list<i64>"),
        ("[1]", "if true { chosen } else { chosen }", "list<i64>"),
        ("[1.5]", "if true { chosen } else { [1.5] }", "list<f64>"),
        ("[1]", "{ chosen }", "list<i64>"),
        ("[[1]]", "chosen", "list<list<i64>>"),
        ("[1, null]", "chosen", "list<i64?>"),
    ] {
        let types = &["i64", ty];
        check_pack_types(
            TUPLE_AND_VALUES,
            chosen,
            &format!("f((1, []), 1, {value})"),
            types,
        );
    }
    let required = "const fn f<...Ps>(a: tuple<...Ps>, xs: ...Ps) -> bool requires each T in types(Ps) { T == str } => true";
    check_both_codes(
        required,
        &[
            (
                "[1]",
                "f((1, []), 1, chosen)",
                &["constraint/requires.unmet"],
            ),
            ("1", "f((1, []), 1, [])", &[EMPTY, EMPTY]),
        ],
    );
}

/// EXPR-9, CTRL-10, CTRL-13: branches must agree before a conditional
/// can supply an inferred value pack entry, including beside a partial tuple.
#[test]
fn value_pack_rejects_conditional_branches_of_two_types() {
    for (declaration, prefix) in [
        ("const fn f<...Ps>(xs: ...Ps) -> bool => true", "1"),
        (TUPLE_AND_VALUES, "(1, []), 1"),
    ] {
        let good = format!("f({prefix}, if true {{ [1] }} else {{ chosen }})");
        let bad = "if true { [1.5] } else { [chosen] }";
        let bare = format!("f({prefix}, {bad})");
        let block = format!("f({prefix}, {{ {bad} }})");
        check_both_codes(
            declaration,
            &[
                // In the graph only the first branch has a type at first (#5218).
                ("1", &bare, &[MISMATCH]),
                ("1", &block, &[MISMATCH]),
                ("[1]", &good, &[]),
            ],
        );
    }
}

/// EXPR-9, GEN-2b, TYPE-10: a connected entry fixes the length when
/// the graph settles. The other tuple must then have that same length.
#[test]
fn a_connected_list_decides_the_pack_with_its_length() {
    let call = "f((1, [chosen]), (1, [chosen]))";
    let early = early_pack_call(TWO_TUPLES, "1", call);
    assert_eq!(early.summary(), NONE, "{}", early.report);
    assert_eq!(pack_types(body(&early, "run_it")), [["i64", "list<i64>"]]);
    let late = late_pack_call(TWO_TUPLES, "1", call);
    assert_eq!(late.summary(), NONE, "{}", late.report);
    let instance = instance_called_by(&late, body(&late, "run_it"));
    assert_eq!(pack_types(&instance), [["i64", "list<i64, 1>"]]);

    let call = "f((1, []), 1, [chosen])";
    let [early, late] = both_codes(TUPLE_AND_VALUES, "1", call);
    assert!(early.is_empty(), "{early:?}");
    assert_eq!(late, [MISMATCH]);
}

/// GEN-2, TYPE-5: a constructor in the argument that decides the pack has
/// the type its fields give it; one after it, or one that takes a type from its
/// place, is read in the settled type.
#[test]
fn a_deciding_constructor_keeps_its_own_type() {
    let alone =
        "struct Box<V> { val: V }\nconst fn f<...Ps>(a: Box<tuple<...Ps>?>) -> bool => true";
    let after = "struct Box<V> { val: V }\nconst fn f<...Ps>(a: tuple<...Ps>, b: Box<tuple<...Ps>?>) -> bool => true";
    let placed = "f(Box(val: (chosen, if true { null } else { chosen })))";
    check_both_codes(
        alone,
        &[
            ("1", "f(Box(val: (chosen, 2)))", &[MISMATCH]),
            ("1", placed, &[]),
        ],
    );
    check_both_codes(
        after,
        &[
            ("1", "f((1, [chosen]), Box(val: (1, [chosen])))", &[]),
            ("[1]", "f((1, chosen), Box(val: (1, [])))", &[]),
        ],
    );
}

/// GEN-2b (item 4), EXPR-5, EXPR-8: a constructor at a position beside the
/// pack is read in the type written there, whichever argument decides.
#[test]
fn a_constructor_beside_the_pack_keeps_its_place() {
    for (ty, value) in [
        ("tuple<Box<f64>, ...Ps>", "(Box(val: 1), chosen)"),
        ("tuple<...Ps, Box<f64>>", "(chosen, Box(val: 1))"),
        ("tuple<Box<i64?>, ...Ps>", "(Box(val: null), chosen)"),
    ] {
        let function =
            format!("struct Box<V> {{ val: V }}\nconst fn f<...Ps>(a: {ty}) -> bool => true");
        check_pack_types(&function, "1", &format!("f({value})"), &["i64"]);
        let construction = format!("struct Box<V> {{ val: V }}\nstruct S<...Ps> {{ a: {ty} }}");
        let fields = constructed(&format!("a: {value}"));
        check_both_codes(&construction, &[("1", &fields, &[])]);
    }
    check_pack_types(
        "struct Box<V> { val: V }\nconst fn f<...Ps>(a: tuple<Box<f64>, ...Ps>, b: tuple<...Ps>) -> bool => true",
        "[1]",
        "f((Box(val: 1), []), (chosen,))",
        &["list<i64>"],
    );
}

/// GEN-2, GEN-2b (item 4), TYPE-5, TYPE-14, EXPR-9: a constructor whose place
/// names the open pack takes its type from its fields alone, so one of them
/// has no place either. Where the place is written out, it has one.
#[test]
fn a_constructor_in_an_open_place_gives_its_fields_none() {
    let written = "struct Box<V> { val: V }\nstruct S { a: Box<tuple<i64?, i64, list<i64>>> }";
    for (first, value, code) in [("i64?", "null", NULL), ("list<i64>", "[]", EMPTY)] {
        let open = format!(
            "struct Box<V> {{ val: V }}\nstruct S<...Ps> {{ a: Box<tuple<{first}, ...Ps>> }}"
        );
        let built = format!("Box(val: ({value}, chosen, [chosen]))");
        for a in [
            built.clone(),
            format!("{{ {built} }}"),
            format!("{{ let q = 1\n {built} }}"),
        ] {
            check_both_codes(&open, &[("1", &constructed(&format!("a: {a}")), &[code])]);
            for index in [1, 2] {
                let used =
                    format!("{{ let s = S(a: {a})\n let bad: str = s.a.val[{index}]\n true }}");
                check_both_codes(&open, &[("1", &used, &[code])]);
            }
        }
        let function = format!(
            "struct Box<V> {{ val: V }}\nconst fn f<...Ps>(a: Box<tuple<{first}, ...Ps>>) -> bool => true"
        );
        check_both_codes(&function, &[("1", &format!("f({built})"), &[code])]);
    }
    // The place, or the constructor itself, can write the type out.
    let open = "struct Box<V> { val: V }\nstruct S<...Ps> { a: Box<tuple<i64?, ...Ps>> }";
    let fields = "(val: (null, chosen, [chosen]))";
    let typed = format!("Box<tuple<i64?, i64, list<i64>>>{fields}");
    for (declaration, built) in [
        (written, format!("Box{fields}")),
        (open, typed.clone()),
        (open, format!("{{ let q = 1\n {typed} }}")),
    ] {
        let accepted = constructed(&format!("a: {built}"));
        check_both_codes(declaration, &[("1", &accepted, &[])]);
        for index in [1, 2] {
            let used =
                format!("{{ let s = S(a: {built})\n let bad: str = s.a.val[{index}]\n true }}");
            check_both_codes(declaration, &[("1", &used, &[MISMATCH])]);
        }
    }
}

/// CTRL-10, TYPE-14, GEN-2b: in a block with names of its own, a part beside a
/// constructor keeps the place written for it. One that names the open pack
/// gives its own fields none.
#[test]
fn a_block_keeps_the_places_beside_a_constructor() {
    for (pattern, entries, codes) in [
        (
            "Box<i64>, i64?, ...Ps",
            "Box(val: q), null, chosen",
            &[][..],
        ),
        ("Box<i64>, list<i64>, ...Ps", "Box(val: q), [], chosen", &[]),
        ("Box<i64?>, ...Ps", "Box(val: null), chosen", &[]),
        (
            "Box<tuple<...Ps>>, i64?",
            "Box(val: (chosen, q)), null",
            &[],
        ),
        (
            "Box<i64>, list<i64>, ...Ps",
            "Box(val: q), [], chosen, null",
            &[NULL],
        ),
    ] {
        let boxed = "struct Box<V> { val: V }";
        let function = format!("{boxed}\nconst fn f<...Ps>(a: tuple<{pattern}>) -> bool => true");
        let structure = format!("{boxed}\nstruct S<...Ps> {{ a: tuple<{pattern}> }}");
        let block = format!("{{ let q = 1\n ({entries}) }}");
        let built = constructed(&format!("a: {block}"));
        check_both_codes(&function, &[("1", &format!("f({block})"), codes)]);
        check_both_codes(&structure, &[("1", &built, codes)]);
    }
    for (first, value, code) in [("i64?", "null", NULL), ("list<i64>", "[]", EMPTY)] {
        let declaration = format!(
            "struct Box<V> {{ val: V }}\nstruct S<...Ps> {{ a: tuple<Box<tuple<{first}, ...Ps>>, i64> }}"
        );
        let built = format!("a: {{ let q = 1\n (Box(val: ({value}, chosen)), q) }}");
        check_both_codes(&declaration, &[("1", &constructed(&built), &[code])]);
    }
}

/// EXPR-9, CTRL-10: entries of two types reject in a block whose other parts
/// keep their places, and where another pack is spread beside the open one.
#[test]
fn a_list_of_two_types_rejects_beside_fixed_and_bound_parts() {
    let boxed = "struct Box<V> { val: V }";
    let pattern = "tuple<Box<i64>, i64?, list<tuple<...Ps>>>";
    let function = format!("{boxed}\nconst fn f<...Ps>(a: {pattern}) -> bool => true");
    let structure = format!("{boxed}\nstruct S<...Ps> {{ a: {pattern} }}");
    for (list, codes) in [
        ("[(chosen, 1.5), (chosen, 1)]", &[MISMATCH][..]),
        ("[(chosen, 1), (chosen, 1.5)]", &[MISMATCH]),
        ("[(chosen, 1.5), (chosen, 1.5)]", &[]),
    ] {
        let block = format!("{{ let q = 1\n (Box(val: q), null, {list}) }}");
        let built = constructed(&format!("a: {block}"));
        for (declaration, call) in [(&function, format!("f({block})")), (&structure, built)] {
            check_late_codes(declaration, "1", &call, codes);
        }
    }
    let spread = "const fn f<...As, ...Ps>(left: tuple<...As>, a: list<tuple<...As, ...Ps>>) -> bool => true";
    let written =
        "const fn f<...Ps>(left: tuple<bool>, a: list<tuple<bool, ...Ps>>) -> bool => true";
    for (list, codes) in [
        ("[(true, chosen, 1.5), (true, chosen, 1)]", &[MISMATCH][..]),
        ("[(true, chosen, 1.5), (true, chosen, [])]", &[MISMATCH]),
        ("[(true, chosen, 1.5), (false, chosen, 1.5)]", &[]),
    ] {
        let call = format!("f((true,), {list})");
        for declaration in [spread, written] {
            check_late_codes(declaration, "1", &call, codes);
        }
    }
    for (entry, code) in [("[]", EMPTY), ("null", NULL)] {
        let call = format!("f((true,), [(true, chosen, {entry})])");
        check_both_codes(spread, &[("1", &call, &[code])]);
        // GEN-10d: a field of two spread packs says on its own what it lacks.
        let structure =
            "struct S<...As, ...Ps> { left: tuple<...As>\n a: list<tuple<...As, ...Ps>> }";
        let built = constructed(&format!("left: (true,), a: [(true, chosen, {entry})]"));
        check_late_codes(structure, "1", &built, &[code]);
    }
}

/// GEN-2, EXPR-9: a tuple that spreads one pack alone settles it, though a
/// part beside it has no type of its own, and a list that spreads it beside
/// another pack takes its place from it, in two arguments or in one.
#[test]
fn a_pack_settled_beside_a_hole_places_the_list_that_spreads_it() {
    let apart = "const fn f<...As, ...Ps>(left: tuple<i64?, tuple<...As>>, a: list<tuple<...As, ...Ps>>) -> bool => true";
    let one = "const fn f<...As, ...Ps>(a: tuple<tuple<...As>, list<tuple<...As, ...Ps>>>) -> bool => true";
    // GEN-30: the range a tuple captures, beside a written `null` or a
    // `null` for another tuple of the pack.
    let lefts = [
        ("tuple<i64?, ...As>", "(null, chosen)"),
        ("tuple<...As, i64?>", "(chosen, null)"),
        ("tuple<tuple<...As>, tuple<...As>?>", "((chosen,), null)"),
        (
            "tuple<tuple<...As>, i64?, ...Bs>",
            "((chosen,), null, true)",
        ),
        (
            "tuple<...Bs, i64?, tuple<...As>>",
            "(true, null, (chosen,))",
        ),
    ];
    // GEN-2b.1: a width an earlier argument settles splits the tuple, so it
    // decides the other pack; the list is held to it.
    let split = "const fn f<...As, ...Ps>(left: tuple<...As>, joined: tuple<...As, ...Ps>, a: list<tuple<...Ps>>) -> bool => true";
    for (last, codes) in [("1", &[][..]), ("\"x\"", &[MISMATCH])] {
        let call =
            format!("f((chosen,), (chosen, chosen, 1.5), [(chosen, 1.5), (chosen, {last})])");
        check_late_codes(split, "1", &call, codes);
    }
    // GEN-2b: a tuple that spreads two packs binds neither, so the list
    // decides its own (proposed GEN-31.3).
    let joined = "const fn f<...As, ...Bs>(joined: tuple<i64?, ...As, ...Bs>, a: list<tuple<...As>>) -> bool => true";
    for (last, codes) in [("1", &[MISMATCH][..]), ("1.5", &[])] {
        let call = format!("f((null, chosen, 1, true), [(chosen, 1.5), (chosen, {last})])");
        check_late_codes(joined, "1", &call, codes);
    }
    for (last, codes) in [("1", &[MISMATCH][..]), ("1.5", &[])] {
        let list = format!("[(chosen, chosen, 1.5), (chosen, chosen, {last})]");
        check_both_codes(
            apart,
            &[("1", &format!("f((null, (chosen,)), {list})"), codes)],
        );
        check_both_codes(one, &[("1", &format!("f(((chosen,), {list}))"), codes)]);
        for (left, value) in lefts {
            let other = if left.contains("Bs") { "...Bs, " } else { "" };
            let declaration = format!(
                "const fn f<...As, {other}...Ps>(left: {left}, a: list<tuple<...As, ...Ps>>) -> bool => true"
            );
            check_both_codes(
                &declaration,
                &[("1", &format!("f({value}, {list})"), codes)],
            );
        }
    }
}

/// GEN-10d, TYPE-14: where a field spreads two packs in one tuple, only the
/// parts with no place say what they lack; a written `i64?` keeps its own.
#[test]
fn a_field_of_two_spread_packs_keeps_its_fixed_places() {
    let structure =
        "struct S<...As, ...Ps> { left: tuple<...As>\n a: tuple<i64?, list<tuple<...As, ...Ps>>> }";
    // GEN-30: the types written before the first spread and after the last.
    let around = |field: &str| {
        format!("struct S<...As, ...Ps> {{ left: tuple<...As>\n a: list<tuple<{field}>> }}")
    };
    let (before, after) = (around("i64?, ...As, ...Ps"), around("...As, ...Ps, i64?"));
    for (entry, codes) in [("1.5", &[][..]), ("[]", &[EMPTY]), ("null", &[NULL])] {
        let built = constructed(&format!(
            "left: (true,), a: (null, [(true, chosen, {entry})])"
        ));
        check_both_codes(structure, &[("1", &built, codes)]);
        let built = constructed(&format!(
            "left: (true,), a: [(null, true, chosen, {entry})]"
        ));
        check_both_codes(&before, &[("1", &built, codes)]);
        let built = constructed(&format!(
            "left: (true,), a: [(true, chosen, {entry}, null)]"
        ));
        check_both_codes(&after, &[("1", &built, codes)]);
    }
    // GEN-30: a width another field fixes places a type written between the
    // spreads, so literals fit it (EXPR-8); one pack spread twice has one.
    let written = around("i64?, ...As, f64, ...Ps");
    let twice = "const fn f<...Ps>(a: list<tuple<...Ps, f64, ...Ps>>) -> bool => true";
    for (last, codes) in [("chosen", &[][..]), ("\"x\"", &[MISMATCH])] {
        let built = constructed(&format!(
            "left: (true,), a: [(null, true, 1, chosen), (null, true, 1.5, {last})]"
        ));
        check_late_codes(&written, "1", &built, codes);
        let call = format!("f([(chosen, 1, chosen), (chosen, 1.5, {last})])");
        check_late_codes(twice, "1", &call, codes);
    }
    // GEN-10d: a pack spread twice in another field has one width, and a
    // position it fixes holds each entry to its type.
    let twice =
        "struct S<...As, ...Ps> { left: tuple<...As, ...As>\n a: list<tuple<i64?, ...As, ...Ps>> }";
    for (entries, codes) in [
        (
            "(true, true), a: [(null, true, chosen), (null, true, \"x\")]",
            &[MISMATCH][..],
        ),
        (
            "(true, true), a: [(null, true, chosen), (null, true, chosen)]",
            &[],
        ),
        (
            "(true,), a: [(null, true, chosen), (null, \"x\", chosen)]",
            &[MISMATCH],
        ),
        (
            "(true,), a: [(null, true, chosen), (null, false, chosen)]",
            &[],
        ),
    ] {
        let declaration = if entries.starts_with("(true, true)") {
            twice
        } else {
            before.as_str()
        };
        let built = constructed(&format!("left: {entries}"));
        check_late_codes(declaration, "1", &built, codes);
    }
    // EXPR-8: a constructor written for its position is read in its place.
    let boxed = "struct Box<V> { val: V }\nconst fn f<...Ps>(a: list<tuple<Box<f64>, ...Ps>>) -> bool => true";
    let call = "f([(Box(val: 1.5), chosen), (Box(val: 1), chosen)])";
    check_late_codes(boxed, "1.5", call, &[]);
    // EXPR-9: entries of two types between the spreads still reject.
    for (other, codes) in [("\"x\"", &[MISMATCH][..]), ("chosen", &[])] {
        let built = constructed(&format!(
            "left: (true,), a: [(null, true, chosen), (null, true, {other})]"
        ));
        check_late_codes(&before, "1", &built, codes);
    }
}

/// EXPR-5, EXPR-8, GEN-10d: a field whose construction stays open is still
/// fitted to the types another field settles and those it writes. An integer
/// literal fits an `f64`, and a value of type `i64` does not.
#[test]
fn a_field_beside_an_open_pack_fits_its_known_places() {
    let structure = "struct Box<V> { val: V }\nstruct S<...As, ...Ps> { left: tuple<...As>\n a: list<tuple<i64?, ...As, ...Ps>> }";
    for (left, first, second, codes) in [
        ("(true,)", "(true,)", "(\"x\",)", &[MISMATCH][..]),
        ("(true,)", "(true,)", "(false,)", &[]),
        ("1.5", "1.5", "chosen", &[MISMATCH]),
        ("1.5", "chosen", "1.5", &[MISMATCH]),
        ("1.5", "1.5", "1", &[]),
        ("1.5", "1.5", "-1", &[]),
        ("[1]", "[]", "[\"x\"]", &[MISMATCH]),
        ("[1]", "[]", "[2]", &[]),
        ("(1.5,)", "(1.5,)", "(chosen,)", &[MISMATCH]),
        ("(1.5,)", "(1,)", "(1.5,)", &[]),
        ("Box(val: 1)", "Box(val: 1)", "Box(val: \"x\")", &[MISMATCH]),
        ("Box(val: 1)", "Box(val: 1)", "Box(val: 2)", &[]),
    ] {
        let list = format!("[(null, {first}, chosen), (null, {second}, chosen)]");
        for list in [list.clone(), format!("{{ let q = 1\n {list} }}")] {
            let built = constructed(&format!("left: ({left},), a: {list}"));
            check_late_codes(structure, "1", &built, codes);
        }
    }
    let nested = "const fn f<...Ps>(a: list<tuple<tuple<f64>, ...Ps>>) -> bool => true";
    for (entry, codes) in [
        ("1", &[][..]),
        ("\"x\"", &[MISMATCH]),
        ("chosen", &[MISMATCH]),
    ] {
        let call = format!("f([(({entry},), chosen), ((1.5,), chosen)])");
        check_late_codes(nested, "1", &call, codes);
    }
}

/// GEN-2b.1, GEN-2b.2: each argument that settles a pack splits the tuples
/// after it, in declared order, however many come before the list.
#[test]
fn a_split_settles_the_next_one_in_declared_order() {
    let function = "const fn f<...As, ...Bs, ...Ps>(left: tuple<...As>, mid: tuple<...As, ...Bs>, joined: tuple<...Bs, ...Ps>, a: list<tuple<...Ps>>) -> bool => true";
    for (last, codes) in [("1", &[][..]), ("1.5", &[]), ("\"x\"", &[MISMATCH])] {
        let call = format!(
            "f((chosen,), (chosen, chosen), (chosen, chosen, 1.5), [(chosen, 1.5), (chosen, {last})])"
        );
        check_both_codes(function, &[("1", &call, codes)]);
    }
    // A field declared before the one that splits it settles its pack too.
    let structure = "struct S<...As, ...Bs, ...Ps> { mid: tuple<...As, ...Bs>\n left: tuple<...As>\n a: list<tuple<i64?, ...Bs, ...Ps>> }";
    for (last, codes) in [("false", &[][..]), ("\"x\"", &[MISMATCH])] {
        let built = constructed(&format!(
            "mid: (1, true), left: (1,), a: [(null, true, chosen), (null, {last}, chosen)]"
        ));
        check_late_codes(structure, "1", &built, codes);
    }
}

/// CTRL-10, TYPE-14, GEN-2b: the branches of an `if` that is not whole decide
/// the pack beside a part written for its own place.
#[test]
fn a_conditional_keeps_the_places_written_beside_the_pack() {
    for (pattern, entries, codes) in [
        (
            "Box<i64?>, Box<tuple<...Ps>>",
            "Box(val: null), Box(val: (1, chosen))",
            &[][..],
        ),
        ("i64?, list<tuple<...Ps>>", "null, [(1, [chosen])]", &[]),
        (
            "list<i64>, Box<tuple<...Ps>>",
            "[], Box(val: (1, chosen))",
            &[],
        ),
        ("i64?, list<tuple<...Ps>>", "null, [(1, chosen)]", &[]),
    ] {
        let boxed = "struct Box<V> { val: V }";
        let function = format!("{boxed}\nconst fn f<...Ps>(a: tuple<{pattern}>) -> bool => true");
        let structure = format!("{boxed}\nstruct S<...Ps> {{ a: tuple<{pattern}> }}");
        let value = format!("if true {{ ({entries}) }} else {{ ({entries}) }}");
        let built = constructed(&format!("a: {value}"));
        check_both_codes(&function, &[("1", &format!("f({value})"), codes)]);
        check_both_codes(&structure, &[("1", &built, codes)]);
    }
    let declaration = "const fn f<...Ps>(a: tuple<i64?, list<tuple<...Ps>>>) -> bool => true";
    for other in ["(null, [(1.5, [chosen])])", "(null, [(1, chosen)])"] {
        let call = format!("f(if true {{ (null, [(1, [chosen])]) }} else {{ {other} }})");
        check_both_codes(declaration, &[("1", &call, &[MISMATCH])]);
    }
}

/// EXPR-5, EXPR-8, EXPR-9: in a graph, entries of one list that differ where
/// the pattern writes a type are read in that type. They reject where they
/// give the pack two types.
#[test]
fn a_list_keeps_the_places_written_beside_the_pack() {
    for (pattern, argument, codes) in [
        (
            "list<tuple<f64, ...Ps>>",
            "[(1, chosen), (1.5, chosen)]",
            &[][..],
        ),
        (
            "list<tuple<f64, ...Ps>>",
            "[(1.5, chosen), (1, chosen)]",
            &[],
        ),
        (
            "list<tuple<...Ps, f64>>",
            "[(chosen, 1), (chosen, 1.5)]",
            &[],
        ),
        (
            "list<list<tuple<f64, ...Ps>>>",
            "[[(1, chosen)], [(1.5, chosen)]]",
            &[],
        ),
        (
            "list<tuple<f64, ...Ps>>",
            "{ let q = 1\n [(q * 1.0, chosen), (1, chosen)] }",
            &[],
        ),
        (
            "tuple<list<tuple<f64, ...Ps>>, i64?>",
            "([(1, chosen), (1.5, chosen)], null)",
            &[],
        ),
        (
            "list<tuple<f64, ...Ps>>",
            "[(1, chosen, 1.5), (1.5, chosen, 1)]",
            &[MISMATCH],
        ),
        (
            "list<tuple<f64, ...Ps>>",
            "[(1, chosen), (1.5, true)]",
            &[MISMATCH],
        ),
        (
            "list<tuple<f64, ...Ps>>",
            "[(1, chosen), (true, chosen)]",
            &[MISMATCH],
        ),
    ] {
        let function = format!("const fn f<...Ps>(a: {pattern}) -> bool => true");
        let structure = format!("struct S<...Ps> {{ a: {pattern} }}");
        let built = constructed(&format!("a: {argument}"));
        for (declaration, call) in [(function, format!("f({argument})")), (structure, built)] {
            check_late_codes(&declaration, "1", &call, codes);
        }
    }
    let structure = "struct S<...Ps> { a: list<tuple<f64, ...Ps>> }";
    for (ty, index, codes) in [
        ("f64", 0, &[][..]),
        ("i64", 1, &[]),
        ("str", 0, &[MISMATCH]),
        ("str", 1, &[MISMATCH]),
    ] {
        let used = format!(
            "{{ let s = S(a: [(1, chosen), (1.5, chosen)])\n let used: {ty} = s.a[0][{index}]\n true }}"
        );
        check_late_codes(structure, "1", &used, codes);
    }
}

/// GEN-2, TYPE-5, EXPR-5: the entries of a list say what a construction's pack
/// is beside a part that takes its type from its place, as a call's do.
#[test]
fn a_list_field_gives_the_construction_its_type() {
    for (first, value) in [("i64?", "null"), ("list<i64>", "[]")] {
        let declaration = format!("struct S<...Ps> {{ a: list<tuple<{first}, ...Ps>> }}");
        for (ty, codes) in [("str", &[MISMATCH][..]), ("i64", &[])] {
            let used = format!(
                "{{ let s = S(a: [({value}, chosen, [chosen])])\n let used: {ty} = s.a[0][1]\n true }}"
            );
            check_both_codes(&declaration, &[("1", &used, codes)]);
        }
    }
}

/// EXPR-9, GEN-2b: entries share one element type. A whole tuple
/// supplies the missing context on either side.
#[test]
fn a_list_entry_gives_those_after_it_their_type() {
    for (chosen, pattern, argument, codes) in [
        (
            "1",
            "list<tuple<...Ps>>",
            "[(1, [2]), (chosen, [])]",
            &[][..],
        ),
        ("[1]", "list<tuple<...Ps>>", "[(1, chosen), (1, [])]", &[]),
        ("1", "list<tuple<...Ps>>", "[(1, [2]), (1, [])]", &[]),
        (
            "1",
            "list<tuple<...Ps>>",
            "{ let one = 1\n [(one, [2]), (chosen, [])] }",
            &[],
        ),
        (
            "[1]",
            "list<tuple<i64?, ...Ps>>",
            "[(null, chosen), (1, [])]",
            &[],
        ),
        (
            "1",
            "tuple<list<tuple<...Ps>>, i64?>",
            "([(1, [2]), (chosen, [])], null)",
            &[],
        ),
        (
            "1",
            "tuple<list<tuple<...Ps>>, tuple<...Ps>>",
            "([(chosen, [2])], (chosen, []))",
            &[],
        ),
        (
            "1",
            "tuple<list<tuple<...Ps>>, tuple<...Ps>>",
            "([], (chosen, []))",
            &[EMPTY],
        ),
        ("1", "list<tuple<...Ps>>", "[(chosen, []), (1, [2])]", &[]),
        (
            "1",
            "list<tuple<...Ps>>",
            "[(chosen, 1.5), (chosen, 1)]",
            &[MISMATCH],
        ),
    ] {
        let function = format!("const fn f<...Ps>(a: {pattern}) -> bool => true");
        let structure = format!("struct S<...Ps> {{ a: {pattern} }}");
        let built = constructed(&format!("a: {argument}"));
        check_both_codes(&function, &[(chosen, &format!("f({argument})"), codes)]);
        check_both_codes(&structure, &[(chosen, &built, codes)]);
    }
}

/// GEN-2b (item 4): in one argument, the first part that says anything of a
/// pack decides it. What that part lacks comes neither from a later part nor
/// from another argument that is not whole, whichever of them a graph value
/// still has to settle.
#[test]
fn a_later_part_gives_an_earlier_one_nothing() {
    let nested = "tuple<list<tuple<...Ps>>, tuple<...Ps>>";
    let alone = format!("const fn f<...Ps>(a: {nested}) -> bool => true");
    let field = format!("struct S<...Ps> {{ a: {nested} }}");
    let values = format!("const fn f<...Ps>(a: {nested}, xs: ...Ps) -> bool => true");
    let before = format!("const fn f<...Ps>(b: tuple<...Ps>, a: {nested}) -> bool => true");
    let fields = format!("struct S<...Ps> {{ a: {nested}\n b: tuple<...Ps> }}");
    for (part, codes) in [
        ("([(chosen, [])], (1, [2]))", &[EMPTY][..]),
        ("([(chosen, [])], (chosen, [2]))", &[EMPTY]),
        ("([(1, [])], (chosen, [2]))", &[EMPTY]),
        ("([(chosen, null)], (1, [2]))", &[NULL]),
        ("([(1, [2])], (chosen, []))", &[]),
        ("([(chosen, [2])], (1, []))", &[]),
    ] {
        let built = constructed(&format!("a: {part}"));
        check_both_codes(&alone, &[("1", &format!("f({part})"), codes)]);
        check_both_codes(&field, &[("1", &built, codes)]);
        // Another argument that is not whole takes nothing from it either.
        let other = if codes.is_empty() { &[][..] } else { &[EMPTY] };
        let (first, last) = ([other, codes].concat(), [codes, other].concat());
        let open = constructed(&format!("a: {part}, b: (1, [])"));
        check_both_codes(&values, &[("1", &format!("f({part}, 1, [])"), &last)]);
        check_both_codes(
            &before,
            &[("1", &format!("f((chosen, []), {part})"), &first)],
        );
        check_both_codes(&fields, &[("1", &open, &last)]);
        // One that is whole decides the pack for every part, which no `null` fits.
        let held = if codes == [NULL] {
            &[MISMATCH][..]
        } else {
            &[]
        };
        let given = constructed(&format!("a: {part}, b: (1, [2])"));
        check_both_codes(&values, &[("1", &format!("f({part}, 1, [2])"), held)]);
        check_both_codes(
            &before,
            &[("1", &format!("f((chosen, [2]), {part})"), held)],
        );
        check_both_codes(&fields, &[("1", &given, held)]);
    }
}

/// GEN-2b (item 4), TYPE-14, EXPR-9: a part that says nothing of a pack, however
/// it is nested, leaves the next one to decide it. Parts count in the order
/// written, a spread among them (GEN-10d).
#[test]
fn the_first_part_that_names_a_pack_decides_it() {
    let nested = "tuple<tuple<tuple<...Ps>?, i64>, tuple<...Ps>>";
    let flat = "tuple<tuple<...Ps>?, i64, tuple<...Ps>>";
    let list = "tuple<tuple<list<tuple<...Ps>>, i64>, tuple<...Ps>>";
    let dict = "tuple<dict<i64, tuple<...Ps>?>, tuple<...Ps>>";
    let leading = "tuple<...Ps, tuple<...Ps>>";
    let trailing = "tuple<tuple<...Ps>, ...Ps>";
    for (pattern, part, codes) in [
        (nested, "((null, chosen), (1, [2]))", &[][..]),
        (nested, "((null, 1), (chosen, [2]))", &[]),
        (nested, "((if true { null }, chosen), (1, [2]))", &[]),
        (nested, "(((chosen, []), chosen), (1, [2]))", &[EMPTY]),
        (flat, "(null, chosen, (1, [2]))", &[]),
        (list, "(([], chosen), (1, [2]))", &[]),
        (list, "(([(chosen, [])], 1), (1, [2]))", &[EMPTY]),
        (dict, "({1: null}, (chosen, [2]))", &[]),
        (leading, "(chosen, [2], (chosen, []))", &[]),
        (leading, "(chosen, [2], (chosen, [2]))", &[]),
        (leading, "(chosen, [], (chosen, [2]))", &[EMPTY]),
        (trailing, "((chosen, [2]), chosen, [])", &[]),
        (trailing, "((chosen, []), chosen, [2])", &[EMPTY]),
    ] {
        let function = format!("const fn f<...Ps>(a: {pattern}, b: tuple<...Ps>) -> bool => true");
        let structure = format!("struct S<...Ps> {{ a: {pattern}\n b: tuple<...Ps> }}");
        let built = constructed(&format!("a: {part}, b: (1, [])"));
        // The `[]` of `b` takes the type `a` gives the pack, or reports too.
        let other = if codes.is_empty() { &[][..] } else { &[EMPTY] };
        let codes = [codes, other].concat();
        check_both_codes(&function, &[("1", &format!("f({part}, (1, []))"), &codes)]);
        check_both_codes(&structure, &[("1", &built, &codes)]);
    }
}

/// GEN-3: so a collection that settles late is held to the `requires`.
#[test]
fn a_settled_collection_is_held_to_the_requirement() {
    let required = "const fn f<...Ps>(a: tuple<...Ps>) -> bool requires each T in types(Ps) { T == str } => true";
    for entry in [
        "{1: chosen}",
        "{chosen,}",
        "[{chosen,}]",
        "if true { {1: chosen} }",
    ] {
        let call = format!("f((1, {entry}))");
        check_both_codes(required, &[("1", &call, &["constraint/requires.unmet"])]);
    }
}

/// GEN-2b (item 4), ERR-2, TYPE-14: a payload of `ok` or `err` that lacks a
/// type decides no pack, and says so where nothing else does.
#[test]
fn partial_pack_reports_the_payload_of_a_result() {
    let success = "struct S<...Ps> { a: result<tuple<...Ps>, error> }";
    let failure = "struct S<...Ps> { a: result<i64, tuple<...Ps>> }";
    let beside = "struct S<...Ps> { a: result<tuple<...Ps>, error>\n b: tuple<...Ps> }";
    for (declaration, fields, codes) in [
        (success, "a: ok((1, null))", &[NULL][..]),
        (success, "a: ok((chosen, null))", &[NULL]),
        (success, "a: ok((1, []))", &[EMPTY]),
        (success, "a: ok((chosen, 1))", &[]),
        (failure, "a: err((1, null))", &[NULL]),
        (beside, "a: ok((1, [])), b: (1, [2])", &[]),
        (beside, "a: ok((1, null)), b: (1, 2)", &[MISMATCH]),
    ] {
        check_both_codes(declaration, &[("1", &constructed(fields), codes)]);
    }
    check_both_codes(
        "const fn f<...Ps>(a: result<tuple<...Ps>, error>) -> bool => true",
        &[("1", "f(ok((1, null)))", &[NULL])],
    );
}

/// GEN-2b (item 4), GEN-10c: the first tuple that will be whole decides
/// the width, so a wider partial one is the tuple that does not fit.
#[test]
fn partial_pack_takes_its_width_from_the_whole_tuple() {
    const CARDINALITY: &str = "type/pack.cardinality";
    let function = format!("enum Side {{ buy, sell }}\n{TWO_TUPLES}");
    let call = "f((chosen, .buy, 1), (chosen, Side.buy))";
    let fields = constructed("a: (chosen, .buy, 1), b: (chosen, Side.buy)");
    let bounded = |declaration: &str| declaration.replacen("...Ps>", "...Ps{3}>", 1);
    for (declaration, call, codes) in [
        (function.clone(), call, &[MISMATCH][..]),
        (bounded(&function), call, &[CARDINALITY, MISMATCH]),
        (TWO_FIELDS.to_owned(), &fields, &[MISMATCH]),
        (
            bounded(TWO_FIELDS),
            &fields,
            &["type/generic.argument_count", MISMATCH],
        ),
    ] {
        check_both_codes(&declaration, &[("1", call, codes)]);
        let late = late_pack_call(&declaration, "1", call);
        assert!(!late.report.contains("`b`"), "{}", late.report);
    }
}

/// TYPE-14, EXPR-9: so for a tuple inside a list, captured or not.
#[test]
fn partial_pack_reports_an_entry_inside_a_list() {
    check_both_codes(
        "const fn f<...Ps>(a: list<tuple<...Ps>>) -> bool => true",
        &[
            ("1", "f([(chosen, null)])", &[NULL]),
            ("1", "f([(chosen, []), (1, null)])", &[EMPTY, NULL]),
            ("1", "f([({ let k = 1\n null }, 1)])", &[NULL]),
            // EXPR-9, TYPE-14 (#2102): the sibling's `i64` is no place for a null.
            ("1", "f([(1, { null }), (1, 1)])", &[NULL]),
            // GEN-7: a sibling that waits gives the null no place either.
            ("1", "f([(chosen, null), (chosen, 1)])", &[NULL]),
            ("1", "f([(chosen, 1), (chosen, { null })])", &[NULL]),
            ("1", "f([(1, 1), (chosen, if true { null })])", &[NULL]),
            ("1", "f([(chosen, (1, null)), (chosen, (1, 1))])", &[NULL]),
            // The instance settles the position before it judges this null.
            ("1", "f([(null, 1), (chosen, 1)])", &[NULL]),
            ("1", "f([(1, { [] }), (1, [1])])", &[]),
            ("1", "f([(1, 2), (true, 2)])", &[MISMATCH]),
        ],
    );
    // TYPE-14: a nullable one gives the same null its place.
    check_both_codes(
        "const fn maybe() -> i64? => 1\nconst fn f<...Ps>(a: list<tuple<...Ps>>) -> bool => true",
        &[("maybe()", "f([(null, 1), (chosen, 1)])", &[])],
    );
    // GEN-2b (item 4, #5380): a later tuple still decides the pack, and with it
    // the place of the null. So the null is not reported before that is read.
    check_both_codes(
        "const fn maybe() -> i64? => 1\nconst fn f<...Ps>(a: list<tuple<...Ps>>, b: tuple<...Ps>) -> bool => true",
        &[
            ("1", "f([(1, 1), (chosen, null)], (1, maybe()))", &[]),
            ("1", "f([(1, 1), (chosen, null)], (1, 1))", &[MISMATCH]),
        ],
    );
}

/// GEN-2b, EXPR-8, EXPR-5: a tuple written before the pack is decided has
/// its entries fitted to it one by one.
#[test]
fn a_late_pack_fits_each_entry_of_a_written_tuple() {
    let read = format!("const fn maybe() -> i64? => 1\n{TWO_TUPLES}");
    check_pack_types(&read, "1", "f((1, chosen), (maybe(), 1))", &["i64", "i64"]);
    check_pack_types(TWO_TUPLES, "(1.5, 2)", "f(chosen, (1, 2))", &["f64", "i64"]);
}

/// CTRL-13, EXPR-9: so is a branch that is a written `null`, which only a
/// `T?` holds; a value that may be absent is lifted as in a direct call.
#[test]
fn a_late_pack_holds_a_null_branch_to_its_place() {
    let maybe = "const fn maybe() -> i64? => 1\n";
    for (chosen, entry, codes) in [
        ("(1, 1)", "if true { null } else { 1 }", &[MISMATCH][..]),
        ("(1, 1)", "{ if true { null } else { 1 } }", &[MISMATCH]),
        (
            "(1, (1, 1))",
            "(if true { null } else { 1 }, 1)",
            &[MISMATCH],
        ),
        ("(1, 1)", "if true { maybe() } else { 1 }", &[]),
        ("(1, maybe())", "if true { null } else { 1 }", &[]),
    ] {
        let call = format!("f(chosen, (1, {entry}))");
        let fields = constructed(&format!("a: chosen, b: (1, {entry})"));
        check_both_codes(&format!("{maybe}{TWO_TUPLES}"), &[(chosen, &call, codes)]);
        check_both_codes(&format!("{maybe}{TWO_FIELDS}"), &[(chosen, &fields, codes)]);
    }
}

/// GEN-2, GEN-7, EXPR-5: a tuple that only waits for a graph value decides
/// the pack, so the types it has give a later argument its place.
#[test]
fn a_waiting_tuple_gives_later_arguments_their_places() {
    let declared = "struct Item<V> { value: V }\nconst fn id<V>(value: V) -> V => value\n";
    for (known, given) in [
        ("1.5", "id(1)"),
        ("[1.5]", "[id(1)]"),
        ("[1.5]", "{ [1] }"),
        ("{1: 1.5}", "{1: 1}"),
        ("Item(value: 1.5)", "Item(value: 1)"),
        ("(1.5, 1)", "if true { (1, 1) } else { (2, 2) }"),
    ] {
        let call = format!("f((chosen, {known}), (1, {given}))");
        check_both_codes(&format!("{declared}{TWO_TUPLES}"), &[("1", &call, &[])]);
        let fields = format!("a: (chosen, {known}), b: (1, {given})");
        check_both_codes(
            &format!("{declared}{TWO_FIELDS}"),
            &[("1", &constructed(&fields), &[])],
        );
    }
    check_both_codes(
        TWO_TUPLES,
        &[("1", "f((chosen, 1), (1, 1.5))", &[MISMATCH])],
    );
}

/// GEN-2b, CTRL-10, CTRL-13, EXPR-5: a block and an `if` written before the
/// pack is decided have their last values fitted to it.
#[test]
fn a_late_pack_fits_the_last_value_of_a_block() {
    for (chosen, given) in [
        ("(1, 1.5)", "{ 1 }"),
        ("(1, 1.5)", "if true { 1 }"),
        ("(1, 1.5)", "if true { 1 } else { 2 }"),
        ("(1, 1.5)", "if true { 1 } else { return true }"),
        ("(1, 1.5)", "if false { return true } else { 1 }"),
        ("(1, [1.5])", "{ [1] }"),
        ("(1, [1.5])", "if true { [1] }"),
        ("(1, (1.5, 1))", "{ (1, 1) }"),
    ] {
        let call = format!("f(chosen, (1, {given}))");
        check_both_codes(TWO_TUPLES, &[(chosen, &call, &[])]);
        let fields = format!("a: chosen, b: (1, {given})");
        check_both_codes(TWO_FIELDS, &[(chosen, &constructed(&fields), &[])]);
    }
    check_both_codes(
        TWO_TUPLES,
        &[("(1, 1.5)", "f(chosen, (1, { true }))", &[MISMATCH])],
    );
}

/// GEN-3, GEN-17a: a `requires` compares a pack's key with a constant of
/// a module, a generic value parameter or a literal, by `==`, `!=` and
/// membership in a set of them (#2271, #2211).
#[test]
fn a_requires_compares_a_pack_key_with_any_constant() {
    let header = "const C: str = \"a\"\nconst P: i64 = 0\n";
    for (condition, accepted, refused) in [
        ("any k in arg_keys(Ps) { k == C }", "a: 1, b: 2", "b: 2"),
        ("each k in arg_keys(Ps) { C != k }", "b: 2", "a: 1, b: 2"),
        ("any k in arg_keys(Ps) { k == w }", "v: 1", "a: 1"),
        ("any k in arg_keys(Ps) { w == k }", "v: 1", "a: 1"),
        ("each k in arg_keys(Ps) { k != w }", "a: 1", "v: 1"),
        ("each k in arg_keys(Ps) { k != P }", "a: 1", ""),
        (
            "each k in arg_keys(Ps) { k in {C, w, \"z\"} }",
            "a: 1, v: 2, z: 3",
            "a: 1, b: 2",
        ),
        ("each k in arg_keys(Ps) { !(k in {C, w}) }", "b: 1", "a: 1"),
    ] {
        let call = |arguments: &str| {
            module(&format!(
                "{header}const fn f<...Ps, const w: str>(named: ...{{Ps}}) -> i64\n    \
                 requires {condition} => 1\n\
                 operator op<...Ps, const w: str>(named: ...{{Ps}}) -> i64\n\
                 impl const fn op<...Ps, const w: str>(named: ...{{Ps}}) -> i64\n    \
                 requires {condition} => 1\n\
                 const fn use1() -> i64 => f{{w: \"v\"}}({arguments})\n\
                 const fn use2() -> i64 => op{{w: \"v\"}}({arguments})\n"
            ))
        };
        let checked = call(accepted);
        assert_eq!(checked.summary(), NONE, "{condition}: {}", checked.report);
        if refused.is_empty() {
            continue;
        }
        let checked = call(refused);
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:9:27 constraint/requires.unmet GEN-3",
                "m.hgl:10:27 operator/operator.no_candidate GEN-5",
            ],
            "{condition}: {}",
            checked.report
        );
        assert!(
            checked.report.contains("does not hold"),
            "{}",
            checked.report
        );
    }
}

/// GEN-2, GEN-2e, TYPE-5: a constructor in the field that decides the pack has
/// the type its own fields give it, in a graph too. In brackets it is read
/// again as the element of its place (EXPR-9), and a `T?` is in either the type
/// of the tuple or that of the struct around it (#2153).
#[test]
fn a_deciding_constructor_field_keeps_its_own_type() {
    for (place, value, codes) in [
        (
            "Box<tuple<...Ps>?>",
            "Box(val: (chosen, 2))",
            &[MISMATCH][..],
        ),
        ("Box<tuple<...Ps>>?", "Box(val: (chosen, 2))", &[]),
        (
            "Box<tuple<f64, ...Ps>>",
            "Box(val: (1, chosen))",
            &[MISMATCH],
        ),
        ("Box<tuple<f64, ...Ps>>", "Box(val: (1.0, chosen))", &[]),
        (
            "list<Box<tuple<f64, ...Ps>>>",
            "[Box(val: (1, chosen))]",
            &[],
        ),
        ("list<Box<tuple<...Ps>?>>", "[Box(val: (chosen, 2))]", &[]),
    ] {
        let boxed = "struct Box<V> { val: V }";
        let function = format!("{boxed}\nconst fn f<...Ps>(a: {place}) -> bool => true");
        let structure = format!("{boxed}\nstruct S<...Ps> {{ a: {place} }}");
        check_both_codes(&function, &[("1", &format!("f({value})"), codes)]);
        let built = constructed(&format!("a: {value}"));
        check_both_codes(&structure, &[("1", &built, codes)]);
    }
}

/// ERR-2, GEN-2b, GEN-8: the payload of a written `ok` or `err` says what the
/// pack on its side is. A pack that nothing decides rejects, of a construction
/// as of a call (#2154).
#[test]
fn a_tagged_payload_decides_the_pack_or_the_pack_rejects() {
    const UNRESOLVED: &str = "type/generic.unresolved";
    for (place, value, codes) in [
        (
            "result<Box<tuple<...Ps>>, str>",
            "ok(Box(val: (chosen, 2)))",
            &[][..],
        ),
        (
            "result<Box<tuple<...Ps>>, str>",
            "ok(Box(val: (chosen, [])))",
            &[EMPTY],
        ),
        (
            "result<Box<tuple<...Ps>>, str>",
            "err(\"x\")",
            &[UNRESOLVED],
        ),
        (
            "result<Box<tuple<f64, ...Ps>>, str>",
            "ok(Box(val: (1, chosen)))",
            &[],
        ),
        ("result<tuple<...Ps>, str>", "ok((chosen, 2))", &[]),
        ("result<tuple<...Ps>, str>", "ok((chosen, []))", &[EMPTY]),
        ("result<str, tuple<...Ps>>", "err((chosen, 2))", &[]),
        (
            "result<list<tuple<...Ps>>, str>?",
            "(ok([(chosen, 2)]))",
            &[],
        ),
    ] {
        let boxed = "struct Box<V> { val: V }";
        let function = format!("{boxed}\nconst fn f<...Ps>(a: {place}) -> bool => true");
        let structure = format!("{boxed}\nstruct S<...Ps> {{ a: {place} }}");
        check_both_codes(&function, &[("1", &format!("f({value})"), codes)]);
        let built = constructed(&format!("a: {value}"));
        check_both_codes(&structure, &[("1", &built, codes)]);
    }
}

/// GEN-10d, GEN-2e: a field settles one pack of a struct, and with it the split
/// of the tuple that spreads both. The construction then has its whole type, in
/// a graph as where every type is known at once (#2182).
#[test]
fn a_construction_of_two_packs_settles() {
    let two = "struct S<...As, ...Ps> { left: tuple<...As>\n a: list<tuple<...As, ...Ps>> }";
    let beside =
        "struct S<T, ...As, ...Ps> { t: T\n left: tuple<...As>\n a: list<tuple<...As, ...Ps>> }";
    for (declaration, fields) in [
        (two, "left: (true,), a: [(true, chosen, 1.5)]"),
        (two, "a: [(true, chosen, 1.5)], left: (true,)"),
        (beside, "t: chosen, left: (true,), a: [(true, chosen, 1.5)]"),
    ] {
        for (index, ty, codes) in [
            (0, "bool", &[][..]),
            (1, "i64", &[]),
            (1, "str", &[MISMATCH]),
            (2, "f64", &[]),
            (2, "i64", &[MISMATCH]),
        ] {
            let used =
                format!("{{ let s = S({fields})\n let used: {ty} = s.a[0][{index}]\n true }}");
            check_both_codes(declaration, &[("1", &used, codes)]);
        }
    }
    check_both_codes(
        two,
        &[(
            "1",
            &constructed("left: (true,), a: [(1.5, chosen)]"),
            &[MISMATCH],
        )],
    );
}

/// GEN-10d, TYPE-4: a construction that settles late keeps the split its fields
/// give, as a direct one does, though the types in it are the same.
#[test]
fn a_late_construction_keeps_its_inferred_split() {
    let spread = "struct S<...As, ...Ps> { left: tuple<...As>\n a: list<tuple<...As, ...Ps>> }";
    let apart = "struct S<...As, ...Ps> { left: tuple<...As>\n right: tuple<...Ps> }";
    let (one, two) = ("(true,)", "(true, 1)");
    for (declaration, fields, read, ty, codes) in [
        (
            spread,
            format!("left: {one}, a: [(true, chosen, 1.5)]"),
            "left",
            "tuple<bool>",
            &[][..],
        ),
        (
            spread,
            format!("left: {one}, a: [(true, chosen, 1.5)]"),
            "left",
            "tuple<bool, i64>",
            &[MISMATCH],
        ),
        (
            spread,
            format!("left: {two}, a: [(true, chosen, 1.5)]"),
            "left",
            "tuple<bool, i64>",
            &[],
        ),
        (
            spread,
            format!("left: {two}, a: [(true, chosen, 1.5)]"),
            "left",
            "tuple<bool>",
            &[MISMATCH],
        ),
        (
            apart,
            format!("left: {one}, right: (chosen, 1.5)"),
            "right",
            "tuple<i64, f64>",
            &[],
        ),
        (
            apart,
            format!("left: {one}, right: (chosen, 1.5)"),
            "right",
            "tuple<f64>",
            &[MISMATCH],
        ),
        (
            apart,
            "left: (true, chosen), right: ()".to_string(),
            "right",
            "tuple<>",
            &[],
        ),
        (
            apart,
            "left: (true, chosen), right: ()".to_string(),
            "left",
            "tuple<bool>",
            &[MISMATCH],
        ),
    ] {
        let used = format!("{{ let s = S({fields})\n let used: {ty} = s.{read}\n true }}");
        check_both_codes(declaration, &[("1", &used, codes)]);
    }
    // GEN-2b: a construction that takes its type from its place takes the split.
    // A wrong width is told once, in the body (ERR-9).
    let same = format!("{apart}\nconst fn same<T>(a: T, b: T) -> bool => true");
    for (right, codes) in [("(chosen, 2)", &[][..]), ("(chosen,)", &[MISMATCH])] {
        let call = format!("same(S(left: (1,), right: (1, 2)), S(left: (1,), right: {right}))");
        check_both_codes(&same, &[("1", &call, codes)]);
    }
}

/// GEN-2e, GEN-8, GEN-10d: a tuple that spreads two packs gives a width and no
/// split, so it decides neither, in a graph as in a direct call. A part that
/// lacks a type is told alone (ERR-9).
#[test]
fn a_tuple_of_two_packs_alone_decides_neither() {
    const UNRESOLVED: &str = "type/generic.unresolved";
    let plain = "struct S<...As, ...Ps> { a: tuple<...As, ...Ps> }";
    let listed = "struct S<...As, ...Ps> { a: list<tuple<...As, ...Ps>> }";
    let split = "struct S<...As, ...Ps> { left: tuple<...As>\n a: tuple<...As, ...Ps> }";
    for (declaration, fields, codes) in [
        (plain, "a: (chosen, 2)", &[UNRESOLVED][..]),
        (listed, "a: [(true, chosen)]", &[UNRESOLVED]),
        (plain, "a: (chosen, [])", &[EMPTY]),
        (split, "left: (true,), a: (true, chosen)", &[]),
        (split, "left: (), a: (true, chosen)", &[]),
    ] {
        check_both_codes(declaration, &[("1", &constructed(fields), codes)]);
    }
}

/// GEN-2b, GEN-2e: in a graph too, a constructor given to a `T` that an earlier
/// argument decided takes that struct (#2277).
#[test]
fn a_late_constructor_takes_the_struct_an_earlier_argument_decided() {
    for (declared, codes) in [
        ("i64?", &[][..]),
        ("any", &[]),
        ("i64", &[]),
        ("str", &[MISMATCH]),
    ] {
        let same = "struct Box<V> { val: V }\nconst fn same<T>(a: T, b: T) -> bool => true";
        let typed = match declared {
            "str" => "\"x\"",
            _ => "1",
        };
        let call = format!("same(Box<{declared}>(val: {typed}), Box(val: chosen))");
        check_both_codes(same, &[("1", &call, codes)]);
    }
}

/// GEN-2, GEN-10d, TYPE-5: a construction that writes its generic arguments
/// holds each field to them, also a field that settles only in a graph
/// instance. The fields say where one pack ends, and not what is in it.
#[test]
fn written_types_of_two_packs_hold_a_late_field() {
    let two = "struct S<...As, ...Ps> { left: tuple<...As>\n right: tuple<...Ps> }";
    let beside = "struct S<T, ...As, ...Ps> { one: T\n left: tuple<...As>\n right: tuple<...Ps> }";
    let omitted = "struct S<T, ...As, ...Ps, U> { one: T\n left: tuple<...As>? = null\n \
                   right: tuple<...Ps>? = null\n last: U }";
    let mut wrong = Vec::new();
    for (declaration, construction, codes) in [
        (
            two,
            "S<str, i64>(left: (chosen,), right: (2,))",
            &[MISMATCH][..],
        ),
        (
            two,
            "S<i64, str>(left: (2,), right: (chosen,))",
            &[MISMATCH],
        ),
        (two, "S<i64, i64>(left: (chosen,), right: (2,))", &[]),
        (two, "S<i64?, f64>(left: (chosen,), right: (2,))", &[]),
        (
            two,
            "S<i64, i64>(left: (chosen, 1), right: (2,))",
            &[MISMATCH],
        ),
        (
            beside,
            "S<str, i64, i64>(one: chosen, left: (1,), right: (2,))",
            &[MISMATCH],
        ),
        (
            beside,
            "S<i64, str, i64>(one: 1, left: (chosen,), right: (2,))",
            &[MISMATCH],
        ),
        (
            beside,
            "S<any, i64, i64>(one: chosen, left: (1,), right: (2,))",
            &[],
        ),
        // GEN-10d: a written type gives `Ps` one type, with both fields left out.
        (
            omitted,
            "S<str, i64, i64, i64>(one: chosen, last: 1)",
            &[MISMATCH],
        ),
        (
            omitted,
            "S<i64, i64, i64, str>(one: 1, last: chosen)",
            &[MISMATCH],
        ),
        (
            omitted,
            "S<i64, i64, i64, i64>(one: chosen, last: chosen)",
            &[],
        ),
        (
            omitted,
            "S<i64, str, i64, i64>(one: 1, left: (chosen,), last: 1)",
            &[MISMATCH],
        ),
        (
            omitted,
            "S<i64, i64, str, i64>(one: 1, right: (chosen,), last: 1)",
            &[MISMATCH],
        ),
    ] {
        let call = format!("{{ let s = {construction}\n true }}");
        let found = both_codes(declaration, "1", &call);
        if found != [codes, codes] {
            wrong.push(format!("{construction}: {found:?}"));
        }
    }
    for (context, codes) in [
        ("S<str, i64>", &[MISMATCH][..]),
        ("S<i64, i64>", &[]),
        ("S<i64?, f64>", &[]),
    ] {
        let declaration = format!("{two}\nconst fn take(s: {context}) -> bool => true");
        let found = both_codes(&declaration, "1", "take(S(left: (chosen,), right: (2,)))");
        if found != [codes, codes] {
            wrong.push(format!("{context}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// ERR-9, TYPE-5: the generic body tells a field that no instance can make
/// right, and the instance does not tell it again (#4336). A field beside it
/// that only the instance can judge is still told there.
#[test]
fn a_field_the_body_rejects_is_told_once() {
    let pack = "struct P<...As> { left: tuple<...As> }";
    let beside = "struct P<T, ...As> { one: T\n left: tuple<...As> }";
    let plain = "struct P { left: tuple<i64> }";
    let nullable = "struct P<T> { left: tuple<T>? }";
    for (declaration, construction, codes) in [
        (pack, "P<i64>(left: (chosen, 1))", &[MISMATCH][..]),
        (pack, "P<i64, str>(left: (chosen, 1))", &[MISMATCH]),
        (pack, "P<i64, i64>(left: (chosen, 1))", &[]),
        (plain, "P(left: (chosen, 1))", &[MISMATCH]),
        (plain, "P(left: (chosen,))", &[]),
        (nullable, "P<i64>(left: (chosen, 1))", &[MISMATCH]),
        (
            beside,
            "P<i64, i64>(one: chosen, left: (chosen, 1))",
            &[MISMATCH],
        ),
        (
            beside,
            "P<str, i64>(one: chosen, left: (chosen, 1))",
            &[MISMATCH, MISMATCH],
        ),
    ] {
        let used = format!("{{ let s = {construction}\n true }}");
        check_both_codes(declaration, &[("1", &used, codes)]);
    }
}

/// GEN-7 and GEN-32: the instance call keeps the written pack key as
/// the related location of the fault inside its body.
#[test]
fn a_late_tuple_pack_reports_the_excess_key() {
    let checked = late_pack_call(
        "const fn f<...Ps>(tag: tuple<...Ps>, named: ...{Ps}) -> bool => true",
        "(1, 2)",
        "f(chosen, first: 1, second: 2, excess: 3)",
    );
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "type/pack.cardinality");
    assert_eq!(finding.primary, "wrapper(1)");
    let lines: Vec<_> = checked.report.lines().collect();
    let label = lines
        .iter()
        .position(|line| {
            line.contains("this destination in the generic graph is checked for this instance")
        })
        .expect(&checked.report);
    let (_, source) = lines[label - 1].split_once("│ ").expect(&checked.report);
    let (_, underline) = lines[label].split_once("│ ").expect(&checked.report);
    let column = source.find("excess:").expect(&checked.report);
    assert_eq!(underline.find('-'), Some(column), "{}", checked.report);
    assert!(
        underline[column..].starts_with("------ "),
        "{}",
        checked.report
    );
}

/// GEN-5d, GEN-10, FN-17d. The held tuple fixes the width of the result.
#[test]
fn a_lifted_callback_infers_its_pack_from_the_held_input() {
    let checked = module(
        r#"native const fn after<T, ...Us>(u: tuple<...Us>) -> tuple<list<T>, ...Us>
fn split_with<...Ps, ...Qs>(a: atomic<tuple<...Qs>>, cb: fn(atomic<tuple<...Qs>>) -> tuple<list<i64>, ...Ps>) -> tuple<list<i64>, ...Ps> => cb(a)
fn lifted(a: atomic<tuple<i64>>) -> tuple<list<i64>, i64> => split_with(a, after)
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-10, FN-17c, CTRL-10. A name and a literal can have the same
/// tuple type. Their different spellings leave the outer width intact.
#[test]
fn callback_arms_share_the_outer_width_beside_a_nested_tuple() {
    let declaration = "const fn review<...Qs, ...Ps>(input: tuple<...Qs>, check: const fn(tuple<...Qs>) -> tuple<list<str>, ...Ps>) -> bool => true";
    for (left, right) in [("row", "(0,)"), ("(0,)", "row")] {
        let call = format!(
            "review((3,), fn(row) => if row[0] > 0 {{ ([], {left}) }} else {{ ([], {right}) }})"
        );
        let checked = early_pack_call(declaration, "1", &call);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        assert_eq!(
            pack_types(body(&checked, "run_it")),
            [["i64"], ["tuple<i64>"]]
        );
    }
}
