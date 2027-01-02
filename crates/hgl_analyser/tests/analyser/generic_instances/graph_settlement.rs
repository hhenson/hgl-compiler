//! What a generic graph defers until its instance settles the types:
//! operator calls, inferred types and dependent defaults (GEN-7).

use super::{
    Argument, Callee, ConstantValue, Expr, ExprKind, LATE_PREAMBLE, NONE, Stmt, ValueCategory,
    block_tail, body, called, common, first_call, instance_called_by, late, module,
    walk_statements,
};

/// FN-3 and GEN-7: a graph checks const arguments when the candidate
/// admits the body and again when an instance selects a candidate.
#[test]
fn a_deferred_operator_call_checks_const_arguments() {
    let checked = module(concat!(
        "operator always_const<T>(value: T) -> i64\n",
        "impl const fn always_const<T>(const value: T) -> i64 => 5\n",
        "fn generic_const<T>(value: T) -> i64 => always_const(value)\n",
        "operator sometimes_const<T>(value: T) -> i64\n",
        "impl const fn sometimes_const<T>(value: T) -> i64 => 5\n",
        "impl const fn sometimes_const(const value: i64) -> i64 => value\n",
        "fn generic_runtime<T>(value: T) -> i64 => sometimes_const(value)\n",
        "fn instance_const(value: i64) -> i64 => generic_runtime(value)\n",
        "fn instance_runtime(value: str) -> i64 => generic_runtime(value)\n",
        "fn instance_already_rejected(value: i64) -> i64 => generic_const(value)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:54 phase/connection.as_constant FN-3",
            "m.hgl:9:41 phase/connection.as_constant FN-3",
        ],
        "{}",
        checked.report
    );
}

/// FN-3 and GEN-7: a call selected in an instance can change a value
/// to a connection, including when a later call reads it through a local.
#[test]
fn graph_instances_check_consumers_of_deferred_calls() {
    let checked = module(concat!(
        "operator observe<T>(value: T) -> i64\n",
        "impl const fn observe<T>(value: T) -> i64 => 5\n",
        "impl fn observe(value: i64) -> i64 { when { return value } }\n",
        "fn needs_const(const value: i64) -> i64 => value\n",
        "fn nested<T>(const value: T) -> i64 => needs_const(observe(value))\n",
        "fn via_binding<T>(const value: T) -> i64 {\n",
        "    let observed = observe(value)\n",
        "    return needs_const(observed)\n",
        "}\n",
        "fn value_instance() -> i64 => nested(\"a\")\n",
        "fn rejected_nested() -> i64 => nested(3)\n",
        "fn rejected_binding() -> i64 => via_binding(3)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:32 phase/connection.as_constant FN-3",
            "m.hgl:13:33 phase/connection.as_constant FN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, FN-3 and CTRL-15: a graph's `while` condition must remain
/// an ordinary value after the instance selects its candidates.
#[test]
fn graph_instances_check_while_conditions_after_selection() {
    let checked = module(concat!(
        "operator live_helper<T>(value: T) -> i64\n",
        "impl const fn live_helper<T>(value: T) -> i64 => 5\n",
        "impl fn live_helper(value: i64) -> i64 { when { return value } }\n",
        "fn through_loop<T>(const value: T) -> i64 {\n",
        "    var passed = 0\n",
        "    while live_helper(value) > passed { passed += 1 }\n",
        "    return passed\n",
        "}\n",
        "fn ordinary_loop() -> i64 => through_loop(\"s\")\n",
        "fn temporal_loop() -> i64 => through_loop(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:30 phase/connection.as_constant FN-3"],
        "{}",
        checked.report
    );
}

/// GEN-7, FN-3 and EXPR-7: a tuple's index whose category awaits the
/// instance's selection is checked there, with its base already known: a
/// connection is `connection.as_constant`, an ordinary value that is no
/// constant `tuple.index` (#1611).
#[test]
fn graph_instances_check_tuple_indices_after_selection() {
    let checked = module(concat!(
        "operator position<T>(value: T) -> i64\n",
        "impl const fn position<T>(value: T) -> i64 => 0\n",
        "impl fn position(value: i64) -> i64 { when { return value } }\n",
        "fn pick<T>(const input: T, pair: tuple<i64, i64>) -> i64 {\n",
        "    let i: i64 = position(input)\n",
        "    return pair[i]\n",
        "}\n",
        "fn temporal_index(pair: tuple<i64, i64>) -> i64 => pick(1, pair)\n",
        "fn ordinary_index(pair: tuple<i64, i64>) -> i64 => pick(\"s\", pair)\n",
        "fn unused<T>(const input: T, pair: tuple<i64, i64>) -> i64 => pair[position(input)]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:52 phase/connection.as_constant FN-3",
            "m.hgl:10:52 type/tuple.index EXPR-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 and CTRL-13: an inferred local follows the no-else expression's
/// type once its selected condition is an ordinary value or connection.
#[test]
fn graph_instances_settle_no_else_types_after_selection() {
    let checked = module(concat!(
        "operator predicate<T>(value: T) -> bool\n",
        "impl const fn predicate<T>(value: T) -> bool => true\n",
        "impl fn predicate(value: i64) -> bool { when { return value > 0 } }\n",
        "fn wrap<T>(const value: T) -> i64? {\n",
        "    let chosen = if predicate(value) { 1 }\n",
        "    return chosen\n",
        "}\n",
        "fn ordinary_condition() -> i64? => wrap(\"s\")\n",
        "fn temporal_condition() -> i64? => wrap(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, ty, category) in [
        ("ordinary_condition", "i64?", ValueCategory::Value),
        ("temporal_condition", "i64", ValueCategory::Connection),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let [
            Stmt::Declare {
                local,
                value: Some(conditional),
            },
            Stmt::Return {
                value: Some(returned),
                ..
            },
        ] = instance.statements.as_slice()
        else {
            panic!("the instance binds and returns the conditional");
        };
        assert_eq!(conditional.ty.to_string(), ty, "{name}");
        assert_eq!(conditional.category, category, "{name}");
        assert_eq!(instance.locals[*local].ty.to_string(), ty, "{name}");
        assert_eq!(returned.ty.to_string(), ty, "{name}");
    }
}

/// GEN-7 and CTRL-14: the chosen candidate can change an assignment's
/// category or select a branch at runtime. The first value of a `var`
/// decides its category, even when that value was deferred.
#[test]
fn graph_instances_recheck_assignments() {
    let checked = module(concat!(
        "operator live<T>(value: T) -> i64\n",
        "impl const fn live<T>(value: T) -> i64 => 5\n",
        "impl fn live(value: i64) -> i64 { when { return value } }\n",
        "fn assign<T>(const input: T) -> i64 {\n",
        "    var output = 0\n",
        "    output = live(input)\n",
        "    return output\n",
        "}\n",
        "fn initialise<T>(const input: T) -> i64 {\n",
        "    var output = live(input)\n",
        "    output = 1\n",
        "    return output\n",
        "}\n",
        "fn branch<T>(const input: T) -> i64 {\n",
        "    var output = 0\n",
        "    if live(input) > 0 { output = 1 }\n",
        "    return output\n",
        "}\n",
        "fn inner<T>(const input: T) -> i64 {\n",
        "    if live(input) > 0 {\n",
        "        var local = 1\n",
        "        local = 2\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "fn static_cases() -> i64 => assign(\"s\") + initialise(\"s\") + branch(\"s\")\n",
        "fn connected_value() -> i64 => assign(3)\n",
        "fn connected_initialiser() -> i64 => initialise(3)\n",
        "fn connected_branch() -> i64 => branch(3)\n",
        "fn connected_inner() -> i64 => inner(3)\n",
        "fn by_index<T>(const input: T) -> i64 {\n",
        "    var row = [0]\n",
        "    row[live(input)] = 1\n",
        "    return 0\n",
        "}\n",
        "fn by_switch<T>(const input: T) -> i64 {\n",
        "    var output = 0\n",
        "    switch live(input) {\n",
        "        case 1: output = 1\n",
        "    }\n",
        "    return output\n",
        "}\n",
        "fn connected_index() -> i64 => by_index(1)\n",
        "fn connected_switch() -> i64 => by_switch(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:28:32 type/binding.category CTRL-14",
            "m.hgl:29:38 type/binding.category CTRL-14",
            "m.hgl:30:33 type/binding.category CTRL-14",
            "m.hgl:44:32 type/binding.category CTRL-14",
            "m.hgl:45:33 type/binding.category CTRL-14",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, CTRL-13 and EXPR-5: a deferred conditional's settled type
/// must fit each destination, and an implicit nullable read is retained
/// in instances where that is the fit (ERR-12).
#[test]
fn graph_instances_fit_settled_types_at_destinations() {
    let checked = module(concat!(
        "operator predicate<T>(value: T) -> bool\n",
        "impl const fn predicate<T>(value: T) -> bool => true\n",
        "impl fn predicate(value: i64) -> bool { when { return value > 0 } }\n",
        "const fn takes_str(value: str) -> str => value\n",
        "const fn takes_int(value: i64) -> i64 => value\n",
        "fn wrong_return<T>(const input: T) -> str {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return chosen\n",
        "}\n",
        "fn wrong_local<T>(const input: T) -> str {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let annotated: str = chosen\n",
        "    return annotated\n",
        "}\n",
        "fn wrong_assignment<T>(const input: T) -> str {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    var assigned: str = \"s\"\n",
        "    assigned = chosen\n",
        "    return assigned\n",
        "}\n",
        "fn wrong_argument<T>(const input: T) -> str {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return takes_str(chosen)\n",
        "}\n",
        "fn right_argument<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return takes_int(chosen)\n",
        "}\n",
        "fn bad_return() -> str => wrong_return(\"s\")\n",
        "fn bad_local() -> str => wrong_local(\"s\")\n",
        "fn bad_assignment() -> str => wrong_assignment(\"s\")\n",
        "fn bad_argument() -> str => wrong_argument(\"s\")\n",
        "fn ordinary_argument() -> i64 => right_argument(\"s\")\n",
        "fn temporal_argument() -> i64 => right_argument(1)\n",
        "fn wrong_condition<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return if chosen { 2 } else { 3 }\n",
        "}\n",
        "fn bad_condition() -> i64 => wrong_condition(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:30:27 type/type.mismatch EXPR-5",
            "m.hgl:31:26 type/type.mismatch EXPR-5",
            "m.hgl:32:31 type/type.mismatch EXPR-5",
            "m.hgl:33:29 type/type.mismatch EXPR-5",
            "m.hgl:40:30 type/type.mismatch CTRL-13",
        ],
        "{}",
        checked.report
    );
    for (name, nullable_read) in [("ordinary_argument", true), ("temporal_argument", false)] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let mut reads = false;
        walk_statements(&instance.statements, &mut |expr| {
            reads |= matches!(expr.kind, ExprKind::NullRead { .. });
        });
        assert_eq!(reads, nullable_read, "{name}");
    }
}

/// TYPE-9 and GEN-2: a complete atomic payload stays wrapped, and its
/// inferred element type is carried to the binding and its read.
#[test]
fn graph_instances_propagate_settled_atomic_wrappers() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn whole<U>(value: U) -> atomic<list<U>> { when { return [value] } }\n",
        "fn wrapper<T>(const input: T) -> atomic<list<i64>> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = whole(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn admitted() -> atomic<list<i64>> => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    assert_eq!(instance.locals[2].ty.to_string(), "atomic<list<i64>>");
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the graph returns the atomic binding");
    };
    assert_eq!(value.ty, instance.locals[2].ty);
}

/// ERR-15 and EXPR-7: a result can take its struct type from a
/// deferred call. The member keeps the implicit success read.
#[test]
fn graph_instances_read_members_of_settled_results() {
    // EXPR-1/2, IDX-1, GEN-19b/e: each spelling reads Item.text.
    for read in [
        "outcome.text",
        r#"getattr_(outcome, "text")"#,
        r#"getattr_<Item, str>(outcome, "text")"#,
        r#"getattr_((outcome), "text")"#,
        r#"getattr_(name: "text", value: (outcome))"#,
    ] {
        let checked = module(
            &concat!(
                "operator predicate<T>(input: T) -> bool\n",
                "impl const fn predicate<T>(input: T) -> bool => true\n",
                "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
                "struct Item { text: str }\n",
                "const fn boxed<U>(value: U) -> result<U, error> => ok(value)\n",
                "fn wrapper<T>(const input: T) -> str {\n",
                "    let chosen = if predicate(input) { Item(text: \"text\") }\n",
                "    let outcome = boxed(chosen)\n",
                "    return READ\n",
                "}\n",
                "fn admitted() -> str => wrapper(\"s\")\n",
            )
            .replace("READ", read),
        );
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "admitted"));
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.last()
        else {
            panic!("the graph returns the projected field");
        };
        let ExprKind::Field { base, .. } = &value.kind else {
            panic!("the projection survives settlement: {:?}", value.kind);
        };
        assert!(matches!(&base.kind, ExprKind::Raised { .. }));
        assert_eq!(value.ty.to_string(), "str");
    }
}

/// TYPE-9 and EXPR-7: a field uses its atomic base's settled type.
/// Lists remain atomic and scalar fields normalize to their own type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn graph_instances_read_fields_of_settled_atomic_structs() {
    for (field_type, initial, expected) in [
        ("list<U>", "[value]", "atomic<list<i64>>"),
        ("U", "value", "i64"),
        ("U?", "value", "i64?"),
    ] {
        let checked = module(&format!(
            "operator predicate<T>(input: T) -> bool\n\
             impl const fn predicate<T>(input: T) -> bool => true\n\
             impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             struct Payload<U> {{ field: {field_type} }}\n\
             fn whole<U>(value: U) -> atomic<Payload<U>> {{\n\
                 when {{ return Payload<U>(field: {initial}) }}\n\
             }}\n\
             fn wrapper<T>(const input: T) -> {expected} {{\n\
                 let chosen = if predicate(input) {{ 1 }}\n\
                 let held = whole(chosen)\n\
                 let copied = held.field\n\
                 return copied\n\
             }}\n\
             fn admitted() -> {expected} => wrapper(1)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{field_type}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "admitted"));
        let Some(Stmt::Return {
            value: Some(read), ..
        }) = instance.statements.last()
        else {
            panic!("{field_type}: the graph returns the projected field");
        };
        assert_eq!(instance.locals[3].ty.to_string(), expected, "{field_type}");
        assert_eq!(read.ty, instance.locals[3].ty, "{field_type}");
    }
}

/// TYPE-16 and GEN-2: a delta preserves its instantiated collection
/// identity through inferred bindings and reads in the graph.
#[test]
fn graph_instances_propagate_settled_delta_wrappers() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn changes<U>(value: U) -> delta<list<U>> => delta<list<U>>(size_modified: 1)\n",
        "fn wrapper<T>(const input: T) -> delta<list<i64>> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let changed = changes(chosen)\n",
        "    let copied = changed\n",
        "    return copied\n",
        "}\n",
        "fn admitted() -> delta<list<i64>> => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    assert_eq!(instance.locals[2].ty.to_string(), "delta<list<i64>>");
    assert_eq!(instance.locals[3].ty, instance.locals[2].ty);
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the graph returns the copied delta");
    };
    assert_eq!(value.ty, instance.locals[2].ty);
}

/// TYPE-16 and GEN-7: a property uses the settled delta's payload type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn graph_instances_read_settled_delta_properties() {
    for (shape, property, expected) in [
        ("set<U>", "added", "set<i64>"),
        ("list<U>", "updated", "dict<i64, i64>"),
        ("list<U, 2>", "updated", "dict<i64, i64>"),
        ("dict<str, U>", "updated", "dict<str, i64>"),
        ("U?", "value", "i64?"),
        ("Payload<U>", "first", "i64?"),
    ] {
        let checked = module(&format!(
            "operator predicate<T>(input: T) -> bool\n\
             impl const fn predicate<T>(input: T) -> bool => true\n\
             impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             struct Payload<U> {{ first: U }}\n\
             const fn changes<U>(value: U) -> delta<{shape}> => delta<{shape}>()\n\
             fn wrapper<T>(const input: T) -> {expected} {{\n\
                 let chosen = if predicate(input) {{ 1 }}\n\
                 let changed = changes(chosen)\n\
                 let property = changed.{property}\n\
                 return property\n\
             }}\n\
             fn admitted() -> {expected} => wrapper(1)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{shape}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "admitted"));
        let Some(Stmt::Return {
            value: Some(read), ..
        }) = instance.statements.last()
        else {
            panic!("{shape}: the graph returns the projected property");
        };
        assert_eq!(
            (instance.locals[3].ty.to_string(), read.ty.to_string()),
            (expected.to_string(), expected.to_string()),
            "{shape}.{property}"
        );
    }
}

/// GEN-7, TYPE-16 and EXPR-5: a delta's named property keeps its
/// destination type when the given value becomes known.
#[test]
fn graph_instances_fit_settled_delta_properties() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "struct DeltaText {\n",
        "    count: i64\n",
        "    text: str\n",
        "}\n",
        "fn wrong_delta<T>(const input: T) -> delta<DeltaText> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return delta<DeltaText>(text: chosen, count: 2)\n",
        "}\n",
        "fn right_delta<T>(const input: T) -> delta<DeltaText> {\n",
        "    let chosen = if predicate(input) { \"ready\" }\n",
        "    return delta<DeltaText>(text: chosen, count: 2)\n",
        "}\n",
        "fn bad_delta() -> delta<DeltaText> => wrong_delta(1)\n",
        "fn plain_delta() -> delta<DeltaText> => right_delta(1)\n",
        "fn nullable_delta() -> delta<DeltaText> => right_delta(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:17:39 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    for (caller, expected) in [("plain_delta", "str"), ("nullable_delta", "str?")] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.last()
        else {
            panic!("the instance returns its delta");
        };
        let ExprKind::Delta { arguments } = &value.kind else {
            panic!("the return expression constructs a delta");
        };
        assert_eq!(arguments[0].parameter, Some(1));
        assert_eq!(arguments[0].value.ty.to_string(), expected);
        assert_eq!(arguments[1].parameter, Some(0));
    }
}

/// GEN-7 and EXPR-5: a field or entry of a previously typed aggregate
/// still has to fit when its conditional value becomes known.
#[test]
fn graph_instances_fit_aggregate_members() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "struct Label<T> { value: T }\n",
        "fn label<T>(const input: T) -> Label<str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return Label<str>(value: chosen)\n",
        "}\n",
        "fn tuple_of<T>(const input: T) -> tuple<str, i64> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return (chosen, 0)\n",
        "}\n",
        "fn list_of<T>(const input: T) -> list<str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return [chosen]\n",
        "}\n",
        "fn bad_field() -> Label<str> => label(1)\n",
        "fn bad_tuple() -> tuple<str, i64> => tuple_of(1)\n",
        "fn bad_list() -> list<str> => list_of(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:33 type/type.mismatch EXPR-5",
            "m.hgl:19:38 type/type.mismatch EXPR-5",
            "m.hgl:20:31 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, CTRL-13, CTRL-15, CTRL-16: only the selected temporal predicate
/// gives the expression a struct layout. Neither pass selects the bad arm.
#[test]
fn graph_instance_expands_a_late_struct_loop() {
    let checked = late(
        "struct Quote { bid: i64\n    ask: i64 }
fn inspect<T>(const input: T) -> i64 {
    for name in (if predicate(input) { Quote(bid: 1, ask: 2) }) {
        if name == \"missing\" { let bad: i64 = \"text\" }
    }
    return 0
}
fn run_it() -> i64 => inspect(1)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let mut names = Vec::new();
    walk_statements(&instance.statements, &mut |expr| {
        if let ExprKind::Literal(hgl_analyser::hir::Value::Str(name)) = &expr.kind {
            names.push(name.clone());
        }
    });
    assert_eq!(names, ["bid", "ask"]);
}

/// CTRL-15, CTRL-16, GEN-7: the instance checks a selected field arm
/// and both arms of a runtime guard on a fixed list element.
#[test]
fn late_loop_guards_still_check_reachable_arms() {
    for sequence in ["Quote(bid: 1)", "labels()"] {
        let checked = late(&format!(
            r#"struct Quote {{ bid: i64 }}
const fn labels() -> list<str, 2> => ["ask", "last"]
fn inspect<T>(const input: T) -> i64 {{
    for name in (if predicate(input) {{ {sequence} }}) {{
        if name == "bid" {{ let bad: i64 = "text" }}
    }}
    return 0
}}
fn run_it() -> i64 => inspect(1)
"#
        ));
        let reports = checked.summary();
        assert!(
            matches!(reports.as_slice(), [error] if error.contains("type.mismatch EXPR-5")),
            "{sequence}: {}",
            checked.report
        );
    }
}

/// GEN-7 and CTRL-15: a specialized sequence decides each loop binding's
/// category before FN-3 consumers are checked. A sequence whose members
/// change rejects, and its body adds no report.
#[test]
fn graph_instances_settle_iteration_bindings() {
    let checked = module(concat!(
        "operator items<T>(input: T) -> list<i64, 1>\n",
        "impl const fn items<T>(input: T) -> list<i64, 1> => [1]\n",
        "impl fn items(input: i64) -> list<i64, 1> { when { return [input] } }\n",
        "operator entries<T>(input: T) -> dict<str, i64>\n",
        "impl const fn entries<T>(input: T) -> dict<str, i64> => {\"key\": 1}\n",
        "impl fn entries(input: i64) -> dict<str, i64> { when { return {\"key\": input} } }\n",
        "const fn needs_const(const input: i64) -> i64 => input\n",
        "const fn needs_key(const input: str) -> str => input\n",
        "fn through_list<T>(const input: T) -> i64 {\n",
        "    for item in items(input) { needs_const(item) }\n",
        "    return 1\n",
        "}\n",
        "fn through_dict<T>(const input: T) -> i64 {\n",
        "    for key, value in entries(input) {\n",
        "        needs_key(key)\n",
        "        needs_const(value)\n",
        "    }\n",
        "    return 1\n",
        "}\n",
        "fn ordinary() -> i64 => through_list(\"s\") + through_dict(\"s\")\n",
        "fn temporal_list() -> i64 => through_list(1)\n",
        "fn temporal_dict() -> i64 => through_dict(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:22:30 phase/connection.as_constant FN-3",
            "m.hgl:23:30 type/for.sequence CTRL-15",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, EXPR-3 and CTRL-14: a value which takes several passes to
/// settle still sets the category when it is the `var`'s first value.
#[test]
fn graph_instances_wait_for_the_first_value() {
    let checked = module(concat!(
        "operator helper<T>(input: T) -> i64\n",
        "impl const fn helper<T>(input: T) -> i64 => 5\n",
        "impl fn helper(input: i64) -> i64 { when { return input } }\n",
        "fn initialised<T>(const input: T) -> i64 {\n",
        "    var output = {\n",
        "        let nested = helper(input)\n",
        "        nested\n",
        "    }\n",
        "    output = 1\n",
        "    return output\n",
        "}\n",
        "fn assigned<T>(const input: T) -> i64 {\n",
        "    var output: i64\n",
        "    output = {\n",
        "        let nested = helper(input)\n",
        "        nested\n",
        "    }\n",
        "    output = 1\n",
        "    return output\n",
        "}\n",
        "fn ordinary() -> i64 => initialised(\"s\") + assigned(\"s\")\n",
        "fn temporal_initialised() -> i64 => initialised(1)\n",
        "fn temporal_assigned() -> i64 => assigned(1)\n",
        "fn nested_first<T>(const input: T) -> i64 {\n",
        "    var output: i64\n",
        "    output = {\n",
        "        output = 1\n",
        "        helper(input)\n",
        "    }\n",
        "    return output\n",
        "}\n",
        "fn temporal_nested() -> i64 => nested_first(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:37 type/binding.category CTRL-14",
            "m.hgl:24:34 type/binding.category CTRL-14",
            "m.hgl:33:32 type/binding.category CTRL-14",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("`output` holds an ordinary value, and this is a connection"),
        "{}",
        checked.report
    );
}

/// GEN-7, CTRL-13 and EXPR-5: settled tuple elements propagate through
/// blocks and inferred local reads to the type their destination checks.
#[test]
fn graph_instances_propagate_inferred_tuple_types() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "fn good<T>(const input: T) -> tuple<tuple<i64?, i64>, i64> {\n",
        "    let pair = ((if predicate(input) { 1 }, 0), 2)\n",
        "    let alias = { pair }\n",
        "    return alias\n",
        "}\n",
        "fn bad<T>(const input: T) -> tuple<str, i64> {\n",
        "    let alias = {\n",
        "        let pair = (if predicate(input) { 1 }, 0)\n",
        "        pair\n",
        "    }\n",
        "    return alias\n",
        "}\n",
        "fn accepted() -> tuple<tuple<i64?, i64>, i64> => good(\"s\")\n",
        "fn rejected() -> tuple<str, i64> => bad(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:18:37 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    for local in instance.locals.iter().filter(|local| local.name != "input") {
        assert_eq!(local.ty.to_string(), "tuple<tuple<i64?, i64>, i64>");
    }
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the tuple");
    };
    assert_eq!(returned.ty.to_string(), "tuple<tuple<i64?, i64>, i64>");
}

/// GEN-7, CTRL-14 and FN-15: passing an outer ordinary variable to a
/// mutable parameter is an assignment in the selected branch.
#[test]
fn graph_instances_check_mutable_calls_under_temporal_selectors() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn bump(var output: i64) { output = 1 }\n",
        "fn conditional<T>(const input: T) -> i64 {\n",
        "    var output = 0\n",
        "    if predicate(input) { bump(output) }\n",
        "    return output\n",
        "}\n",
        "fn selected<T>(const input: T) -> i64 {\n",
        "    var output = 0\n",
        "    switch predicate(input) { case true: bump(output) }\n",
        "    return output\n",
        "}\n",
        "fn local_to_branch<T>(const input: T) -> i64 {\n",
        "    if predicate(input) {\n",
        "        var output = 0\n",
        "        bump(output)\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "fn ordinary() -> i64 => conditional(\"s\") + selected(\"s\")\n",
        "fn bad_if() -> i64 => conditional(1)\n",
        "fn bad_switch() -> i64 => selected(1)\n",
        "fn valid_inner() -> i64 => local_to_branch(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:24:23 type/binding.category CTRL-14",
            "m.hgl:25:27 type/binding.category CTRL-14",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 and CTRL-13: the two branches of a consumed conditional
/// agree after settlement. A dropped conditional still needs no type.
#[test]
fn graph_instances_join_deferred_branches_only_when_consumed() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "fn good<T>(const input: T) -> i64? {\n",
        "    let chosen = if true { if predicate(input) { 1 } } else { 0 }\n",
        "    return chosen\n",
        "}\n",
        "fn mismatch<T>(const input: T) -> i64? {\n",
        "    let chosen = if true { if predicate(input) { 1 } } else { \"s\" }\n",
        "    return chosen\n",
        "}\n",
        "fn dropped<T>(const input: T) -> i64 {\n",
        "    if true { if predicate(input) { 1 } } else { \"s\" }\n",
        "    return 0\n",
        "}\n",
        "fn accepted() -> i64? => good(1)\n",
        "fn rejected() -> i64? => mismatch(1)\n",
        "fn unused() -> i64 => dropped(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:18:26 type/type.mismatch CTRL-13"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    assert_eq!(instance.locals[1].ty.to_string(), "i64?");
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the conditional");
    };
    assert_eq!(returned.ty.to_string(), "i64?");
}

/// GEN-7, CTRL-13 and CTRL-10: a return supplies no branch value.
/// The other branch supplies the type after selection, in either order.
#[test]
fn graph_instances_type_the_surviving_conditional_branch() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn from_then<T>(const input: T, const flag: bool) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = if flag { chosen } else { return 0 }\n",
        "    return copied\n",
        "}\n",
        "fn from_else<T>(const input: T, const flag: bool) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = if flag {\n",
        "        return 0\n",
        "        if predicate(input) { \"discarded\" }\n",
        "    } else { chosen }\n",
        "    return copied\n",
        "}\n",
        "fn dropped<T>(const input: T, const flag: bool) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    if flag { chosen } else { return 0 }\n",
        "    return 5\n",
        "}\n",
        "fn no_value<T>(const input: T, const flag: bool) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = if flag { let held = chosen } else { return 0 }\n",
        "    return 5\n",
        "}\n",
        "fn wrong<T>(const input: T, const flag: bool) -> str {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied: str = if flag { chosen } else { return \"\" }\n",
        "    return copied\n",
        "}\n",
        "fn temporal_then() -> i64 => from_then(1, true)\n",
        "fn temporal_else() -> i64 => from_else(1, false)\n",
        "fn ordinary_then() -> i64 => from_then(\"s\", true)\n",
        "fn dropped_value() -> i64 => dropped(1, true)\n",
        "fn wrong_annotation() -> str => wrong(1, true)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:25:18 type/type.mismatch CTRL-10",
            "m.hgl:37:33 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    for (caller, expected) in [
        ("temporal_then", "i64"),
        ("temporal_else", "i64"),
        ("ordinary_then", "i64?"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let copied = instance
            .locals
            .iter()
            .find(|local| local.name == "copied")
            .expect("the copied local");
        assert_eq!(copied.ty.to_string(), expected, "{caller}");
    }
    let dropped = instance_called_by(&checked, body(&checked, "dropped_value"));
    assert!(matches!(
        &dropped.statements[1],
        Stmt::Expr(Expr {
            kind: ExprKind::If { .. },
            ty: hgl_analyser::Type::Unknown,
            ..
        })
    ));
}

/// GEN-7, EXPR-5 and EXPR-9: inferred list element types survive nested
/// lists and local reads, and constrain both entries and destinations.
#[test]
fn graph_instances_propagate_inferred_list_types() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "fn good<T>(const input: T) -> list<list<i64?>> {\n",
        "    let values = [[if predicate(input) { 1 }, null]]\n",
        "    let alias = { values }\n",
        "    return alias\n",
        "}\n",
        "fn bad_entry<T>(const input: T) -> list<i64?> {\n",
        "    let values = [if predicate(input) { 1 }, \"s\"]\n",
        "    return values\n",
        "}\n",
        "fn bad_result<T>(const input: T) -> list<str> {\n",
        "    let values = [if predicate(input) { 1 }]\n",
        "    return values\n",
        "}\n",
        "fn accepted() -> list<list<i64?>> => good(1)\n",
        "fn wrong_entry() -> list<i64?> => bad_entry(1)\n",
        "fn wrong_result() -> list<str> => bad_result(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:35 type/type.mismatch EXPR-5",
            "m.hgl:20:35 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    for local in &instance.locals[1..] {
        assert_eq!(local.ty.to_string(), "list<list<i64?>>");
    }
    walk_statements(&instance.statements, &mut |expr| {
        if matches!(expr.kind, ExprKind::Literal(hgl_analyser::hir::Value::Null)) {
            assert_eq!(expr.ty.to_string(), "i64?");
        }
    });
}

/// EXPR-5, EXPR-9 and GEN-7: an unsettled entry can change the element
/// type of an inferred list, but does not change a contextual type.
#[test]
fn graph_instances_join_pending_list_elements() {
    let checked = late(
        r#"
fn recovered<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    let forward = [1, chosen]
    let reverse = [chosen, 1]
    let copied = forward
    let explicit: list<f64, 2> = [1, chosen]
    let nullable = [1, chosen, null]
    let wrapped_null = [1, chosen, {
        let preserved = 3
        { null }
    }]
    let known_float = [1, 2.5, chosen]
    return 0.0
}

fn typed<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    let initial = if predicate(input) { 1 }
    var fixed: list<i64, 2> = [initial, 2]
    fixed = [1, chosen]
    return 0.0
}

fn nonliteral<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    let first = 1
    let rejected = [first, chosen]
    return 0.0
}

fn unused_mismatch<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    let rejected = [1, "incompatible", chosen]
    return 0.0
}

fn accepted() -> f64 => recovered(1)
fn wrong_type() -> f64 => typed(1)
fn wrong_element() -> f64 => nonliteral(1)"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:38:24 type/type.mismatch EXPR-5",
            "m.hgl:43:27 type/type.mismatch EXPR-5",
            "m.hgl:44:30 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    for (name, expected) in [
        ("forward", "list<f64, 2>"),
        ("reverse", "list<f64, 2>"),
        ("copied", "list<f64, 2>"),
        ("explicit", "list<f64, 2>"),
        ("nullable", "list<f64?, 3>"),
        ("wrapped_null", "list<f64?, 3>"),
        ("known_float", "list<f64, 3>"),
    ] {
        let local = instance
            .locals
            .iter()
            .find(|local| local.name == name)
            .unwrap();
        assert_eq!(local.ty.to_string(), expected, "{name}");
    }
    let mut lists = 0;
    walk_statements(&instance.statements, &mut |expr| {
        if let ExprKind::Sequence(entries) = &expr.kind {
            for entry in entries {
                let expected = match &entry.kind {
                    ExprKind::Literal(hgl_analyser::hir::Value::Null) => "f64?",
                    ExprKind::Block {
                        statements,
                        value: Some(tail),
                        ..
                    } => {
                        assert!(matches!(statements.as_slice(), [Stmt::Declare { .. }]));
                        let ExprKind::Block {
                            value: Some(null), ..
                        } = &tail.kind
                        else {
                            panic!("the nested block holds null");
                        };
                        assert!(matches!(
                            null.kind,
                            ExprKind::Literal(hgl_analyser::hir::Value::Null)
                        ));
                        assert_eq!(null.ty.to_string(), "f64?");
                        assert_eq!(tail.ty.to_string(), "f64?");
                        "f64?"
                    }
                    _ => "f64",
                };
                assert_eq!(entry.ty.to_string(), expected);
            }
            lists += 1;
        }
    });
    assert_eq!(lists, 6);
}

/// GEN-7, EXPR-9 and TYPE-7: an implied enum member takes the element
/// type from a sibling that settles in the instance.
#[test]
fn graph_instances_resolve_implied_members_of_inferred_lists() {
    let checked = late(
        r#"enum Side { buy, sell }

fn values<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { Side.buy }
    let observed = [chosen, .sell]
    let reverse = [(.sell), chosen]
    let wrapped = [chosen, {
        let preserved = Side.buy
        { .sell }
    }]
    return 0
}
fn bad<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { Side.buy }
    let observed = [chosen, .missing]
    return 0
}
fn temporal() -> i64 => values(3)
fn ordinary() -> i64 => values("s")
fn invalid() -> i64 => bad(3)"#,
    );
    assert_eq!(
        checked.summary(),
        // Only the instance knows the enum, and no list lacks a context (#5218).
        ["m.hgl:24:24 name/member.unknown TYPE-7"],
        "{}",
        checked.report
    );
    for (name, expected, category) in [
        ("temporal", "list<Side, 2>", ValueCategory::Connection),
        ("ordinary", "list<Side?>", ValueCategory::Value),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let mut members = Vec::new();
        let mut block = false;
        walk_statements(&instance.statements, &mut |value| {
            if let ExprKind::Sequence(entries) = &value.kind {
                assert_eq!(value.ty.to_string(), expected, "{name}");
                assert_eq!(value.category, category, "{name}");
                members.push(entries.iter().position(|entry| {
                    matches!(entry.kind, ExprKind::EnumMember { member: 1, .. })
                }));
                if let ExprKind::Block {
                    statements,
                    value: Some(tail),
                    ..
                } = &entries[1].kind
                {
                    assert!(matches!(statements.as_slice(), [Stmt::Declare { .. }]));
                    assert!(matches!(
                        &tail.kind,
                        ExprKind::Block { value: Some(member), .. }
                            if matches!(member.kind, ExprKind::EnumMember { member: 1, .. })
                    ));
                    assert_eq!(tail.ty.to_string(), "Side");
                    assert_eq!(entries[1].ty.to_string(), "Side");
                    block = true;
                }
            }
        });
        assert_eq!(members, [Some(1), Some(0), None]);
        assert!(block);
    }
}

/// EXPR-3, EXPR-5 and GEN-7: a list literal assigned to an inferred
/// variable takes the type established by its initializer.
#[test]
fn graph_instances_contextualize_a_list_assigned_after_inference() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }

fn reassigned<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    if chosen == null { return 0.0 }
    var values = [1, chosen]
    values = [3, 4]
    return values[0]
}

fn mismatched<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    if chosen == null { return 0.0 }
    var values = [1, chosen]
    let integer = 3
    values = [integer, 4]
    return values[0]
}

fn accepted() -> f64 => reassigned("s")
fn rejected() -> f64 => mismatched("s")"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:24:25 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let value = instance
        .statements
        .iter()
        .find_map(|statement| match statement {
            Stmt::Assign { value, .. } => Some(value),
            _ => None,
        })
        .expect("the graph assigns its inferred list");
    assert_eq!(value.ty.to_string(), "list<f64>");
    let ExprKind::Sequence(entries) = &value.kind else {
        panic!("the assignment still writes the list literal");
    };
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(entry.ty.to_string(), "f64");
        assert!(matches!(entry.kind, ExprKind::Widen(_)));
    }
}

/// TYPE-7, CTRL-6 and GEN-7: an implied label uses the settled selector
/// and can repeat an explicit spelling of the same enum member.
#[test]
fn graph_instances_resolve_implied_switch_labels() {
    let checked = module(
        "enum Side { buy, sell }
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn selected<T>(const input: T) -> i64 {
    let key = if predicate(input) { Side.buy }
    switch key {
        case (.buy): return 1
        case Side.sell: return 2
    }
    return 0
}
fn missing<T>(const input: T) -> i64 {
    let key = if predicate(input) { Side.buy }
    switch key { case .hold: return 1 }
    return 0
}
fn repeated<T>(const input: T) -> i64 {
    let key = if predicate(input) { Side.buy }
    switch key {
        case .buy: return 1
        case Side(\"buy\"): return 2
        case Side.sell: return 3
        case .sell: return 4
    }
    return 0
}
fn admitted() -> i64 => selected(1)
fn no_member() -> i64 => missing(1)
fn duplicates() -> i64 => repeated(1)",
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let Some(Stmt::Switch {
        selector, cases, ..
    }) = instance.statements.get(1)
    else {
        panic!("the instance switches on the settled selector");
    };
    assert_eq!(selector.ty.to_string(), "Side");
    assert_eq!(cases.len(), 2);
    for (member, case) in cases.iter().enumerate() {
        assert_eq!(
            case.value,
            Some(hgl_analyser::hir::LabelValue::Member(member))
        );
        assert!(matches!(
            case.label.kind,
            ExprKind::EnumMember { member: resolved, .. } if resolved == member
        ));
    }
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:25:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:30:26 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, EXPR-5 and EXPR-9: contextual dictionary and set entries
/// retain their destination types even when the value settled later.
#[test]
fn graph_instances_fit_dictionary_and_set_entries() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "fn wrong_value<T>(const input: T) -> dict<str, str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return {\"key\": chosen}\n",
        "}\n",
        "fn wrong_key<T>(const input: T) -> dict<str, i64> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return {chosen: 1}\n",
        "}\n",
        "fn wrong_set<T>(const input: T) -> set<str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return {chosen,}\n",
        "}\n",
        "fn right<T>(const input: T) -> dict<str, i64> {\n",
        "    let key = if predicate(input) { \"key\" }\n",
        "    let value = if predicate(input) { 1 }\n",
        "    return {key: value}\n",
        "}\n",
        "fn bad_value() -> dict<str, str> => wrong_value(1)\n",
        "fn bad_key() -> dict<str, i64> => wrong_key(1)\n",
        "fn bad_set() -> set<str> => wrong_set(1)\n",
        "fn accepted() -> dict<str, i64> => right(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:22:37 type/type.mismatch EXPR-5",
            "m.hgl:23:35 type/type.mismatch EXPR-5",
            "m.hgl:24:29 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the dictionary");
    };
    let ExprKind::Pairs(entries) = &returned.kind else {
        panic!("dictionary entries")
    };
    let [(key, value)] = entries.as_slice() else {
        panic!("one key and value")
    };
    for (entry, expected) in [(key, "str"), (value, "i64")] {
        assert_eq!(entry.ty.to_string(), expected);
        assert!(matches!(entry.kind, ExprKind::NullRead { .. }));
    }
}

/// GEN-7, EXPR-7 and ERR-12: a settled collection determines its
/// projection, and brackets read nullable bases and indices as usual.
#[test]
fn graph_instances_propagate_indexed_types_and_reads() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "fn list_item<T>(const input: T) -> i64? {\n",
        "    let values = [if predicate(input) { 1 }]\n",
        "    let item = values[0]\n",
        "    return item\n",
        "}\n",
        "fn tuple_item<T>(const input: T) -> i64? {\n",
        "    let values = (if predicate(input) { 1 }, 0)\n",
        "    return values[0]\n",
        "}\n",
        "fn nullable_base<T>(const input: T) -> i64 {\n",
        "    let values = if predicate(input) { [1] }\n",
        "    return values[0]\n",
        "}\n",
        "fn nullable_index<T>(const input: T) -> i64 {\n",
        "    let key = if predicate(input) { \"key\" }\n",
        "    let values: dict<str, i64> = {\"key\": 1}\n",
        "    return values[key]\n",
        "}\n",
        "fn wrong<T>(const input: T) -> str {\n",
        "    let values = [if predicate(input) { 1 }]\n",
        "    return values[0]\n",
        "}\n",
        "fn from_list() -> i64? => list_item(1)\n",
        "fn from_tuple() -> i64? => tuple_item(1)\n",
        "fn base() -> i64 => nullable_base(1)\n",
        "fn keyed() -> i64 => nullable_index(1)\n",
        "fn rejected() -> str => wrong(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:31:25 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    for (name, ty, reads) in [
        ("from_list", "i64?", 0),
        ("from_tuple", "i64?", 0),
        ("base", "i64", 1),
        ("keyed", "i64", 1),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let mut projections = 0;
        let mut null_reads = 0;
        walk_statements(&instance.statements, &mut |expr| match expr.kind {
            ExprKind::Index { .. } => {
                projections += 1;
                assert_eq!(expr.ty.to_string(), ty, "{name}");
            }
            ExprKind::NullRead { .. } => null_reads += 1,
            _ => {}
        });
        assert_eq!(projections, 1, "{name}");
        assert_eq!(null_reads, reads, "{name}");
    }
}

/// GEN-7, CTRL-13, ERR-12, TYPE-9: a connection may become known
/// after its guard, or only its atomic payload may need completion.
#[test]
fn graph_instances_keep_proved_connection_reads() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
const fn maybe() -> i64? => 1
fn items<U>(value: U) -> atomic<list<U>?> { when { return [value] } }

fn late<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { maybe() }
    if chosen != null {
        let copied = chosen
        return copied
    }
    return 0
}
fn guarded<T>(const input: T) -> atomic<list<i64?>> {
    let chosen = if predicate(input) { 1 }
    let values = items(chosen)
    if values != null {
        let copied = values
        return copied
    }
    return []
}
fn connection() -> i64 => late(1)
fn composite() -> atomic<list<i64?>> => guarded("s")"#,
    );
    for (name, expected) in [("connection", "i64"), ("composite", "atomic<list<i64?>>")] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let copied = instance
            .locals
            .iter()
            .find(|local| local.name == "copied")
            .unwrap();
        assert_eq!(copied.ty.to_string(), expected, "{name}");
        let mut proofs = Vec::new();
        walk_statements(&instance.statements, &mut |expr| {
            if expr.is_narrowed() {
                proofs.push(expr.ty.to_string());
            }
        });
        assert_eq!(proofs, [expected], "{name}");
    }
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7 and ERR-12: incomplete payloads settle through both a proved
/// non-null binding and a nullable read that can still fail.
#[test]
fn graph_instances_complete_nullable_payload_reads() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
const fn maybe<U>(value: U) -> list<U>? => [value]

fn guarded<T>(const input: T) -> list<i64?> {
    let chosen = if predicate(input) { 1 }
    let values = maybe(chosen)
    if values != null {
        let copied = values
        return copied
    }
    return []
}

fn indexed<T>(const input: T) -> i64? {
    let chosen = if predicate(input) { 1 }
    let values = maybe(chosen)
    let item = values[0]
    return item
}

fn from_guarded() -> list<i64?> => guarded("s")
fn from_index() -> i64? => indexed("s")"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let source = body(&checked, "indexed");
    let mut reads = 0;
    walk_statements(&source.statements, &mut |expr| {
        if matches!(expr.kind, ExprKind::NullRead { .. }) {
            assert_eq!(expr.ty.to_string(), "list<_>");
            reads += 1;
        }
    });
    assert_eq!(reads, 1, "the source index already reads its nullable base");

    for (name, consumer, expected) in [
        ("from_index", "item", "i64?"),
        ("from_guarded", "copied", "list<i64?>"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let local = |name| {
            instance
                .locals
                .iter()
                .find(|local| local.name == name)
                .unwrap()
        };
        assert_eq!(local("values").ty.to_string(), "list<i64?>?");
        assert_eq!(local(consumer).ty.to_string(), expected, "{name}");
        let mut reads = 0;
        walk_statements(&instance.statements, &mut |expr| {
            if let ExprKind::NullRead { value, raise, code } = &expr.kind {
                assert_eq!(expr.ty.to_string(), "list<i64?>");
                assert_eq!(value.ty.to_string(), "list<i64?>?");
                assert_eq!(*raise, hgl_analyser::hir::Raise::Build);
                assert_eq!(*code, "value.null");
                reads += 1;
            }
        });
        assert_eq!(reads, usize::from(name == "from_index"), "{name}");
    }
}

/// GEN-7 and EXPR-7: a deferred base must satisfy the same bracket
/// rules once the instance knows the collection it reads.
#[test]
fn graph_instances_reject_indexed_sets() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn items() -> set<i64> => {1,}\n",
        "const fn result_items() -> result<set<i64>, error> => ok(items())\n",
        "fn bad<T>(const input: T) -> i64 {\n",
        "    let values = if predicate(input) { items() }\n",
        "    let item = values[0]\n",
        "    return 0\n",
        "}\n",
        "fn bad_result<T>(const input: T) -> i64 {\n",
        "    let values = if predicate(input) { result_items() }\n",
        "    let item = values[0]\n",
        "    return 0\n",
        "}\n",
        "fn already_checked<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let item = result_items()[0]\n",
        "    return 0\n",
        "}\n",
        "fn good<T>(const input: T) -> i64 {\n",
        "    let values = if predicate(input) { [1] }\n",
        "    return values[0]\n",
        "}\n",
        "fn live_set() -> i64 => bad(1)\n",
        "fn live_result_set() -> i64 => bad_result(1)\n",
        "fn direct_once() -> i64 => already_checked(1)\n",
        "fn live_list() -> i64 => good(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:16 type/type.mismatch EXPR-7",
            "m.hgl:26:25 type/type.mismatch EXPR-7",
            "m.hgl:27:32 type/type.mismatch EXPR-7",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "live_list"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the list element");
    };
    assert_eq!(value.ty.to_string(), "i64");
    assert!(matches!(value.kind, ExprKind::Index { .. }));
}

/// EXPR-7, GEN-21, GEN-33 and GEN-7i: selection makes the list nullable
/// for an ordinary condition and a connection for a temporal one. Both
/// check the retained index at the call that supplies the missing facts.
#[test]
fn graph_instances_check_settled_fixed_list_indices() {
    for statement in [
        "let item = values[5]",
        "let item = values[-4]",
        "let item = values[END + 0]",
        "values[5] = 1",
        "let item = values[I]",
        "let item = values[I + 1]",
    ] {
        let checked = module(&format!(
            r#"const END: i64 = 3
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
fn pick<T, N, const I: i64>(const input: T, const xs: list<i64, N>) -> i64 {{
    var values = if predicate(input) {{ xs }}
    {statement}
    return 0
}}
fn ordinary(const xs: list<i64, 3>) -> i64 => pick<str, 3, 3>("s", xs)
fn temporal(const xs: list<i64, 3>) -> i64 => pick<i64, 3, 3>(1, xs)
"#
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:11:47 type/list.index EXPR-7",
                "m.hgl:12:47 type/list.index EXPR-7",
            ],
            "{statement}: {}",
            checked.report
        );
        for instance in ["pick<str, 3, 3>", "pick<i64, 3, 3>"] {
            assert!(
                checked
                    .report
                    .contains(&format!("this call makes the instance `{instance}`")),
                "{}",
                checked.report
            );
        }
    }
}

/// EXPR-7, GEN-7: check only previously unknown bounds. Negative
/// endpoints and dynamic indices are valid through either selection.
#[test]
fn graph_instances_check_settled_list_bounds_only_once() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn access<T>(const input: T, const xs: list<i64, 3>, i: i64) -> i64 {\n",
        "    let values = if predicate(input) { xs }\n",
        "    let first = values[-3]\n",
        "    let last = values[-1]\n",
        "    return values[i]\n",
        "}\n",
        "fn ordinary(const xs: list<i64, 3>) -> i64 => access(\"s\", xs, 5)\n",
        "fn temporal(const xs: list<i64, 3>) -> i64 => access(1, xs, 5)\n",
        "fn known<T>(const input: T, xs: list<i64, 3>) -> i64 {\n",
        "    let chosen = if predicate(input) { xs }\n",
        "    return xs[3]\n",
        "}\n",
        "fn source_check_once(xs: list<i64, 3>) -> i64 => known(1, xs)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:15 type/list.index EXPR-7"],
        "{}",
        checked.report
    );
}

/// GEN-7 and EXPR-7: a tuple that settles in the instance takes a
/// constant index within its bounds, and that position selects a type.
#[test]
fn graph_instances_check_settled_tuple_indices() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn folded<T>(const input: T) -> str {\n",
        "    let values = if predicate(input) { (1, \"selected\") }\n",
        "    let item = values[1 + 0]\n",
        "    return item\n",
        "}\n",
        "fn outside<T>(const input: T) -> i64 {\n",
        "    let values = if predicate(input) { (1, 2) }\n",
        "    let item = values[5]\n",
        "    return item\n",
        "}\n",
        "fn moving<T>(const input: T, const position: i64) -> i64 {\n",
        "    let values = if predicate(input) { (1, 2) }\n",
        "    return values[position]\n",
        "}\n",
        "fn known_shape<T>(const input: T) -> i64 {\n",
        "    let values = (if predicate(input) { 1 }, 2)\n",
        "    return values[5]\n",
        "}\n",
        "fn ordinary() -> str => folded(\"s\")\n",
        "fn temporal() -> str => folded(1)\n",
        "fn out_of_bounds() -> i64 => outside(1)\n",
        "fn nonconstant() -> i64 => moving(\"s\", 1)\n",
        "fn source_check_once() -> i64 => known_shape(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:19 type/tuple.index EXPR-7",
            "m.hgl:25:30 type/tuple.index EXPR-7",
            "m.hgl:26:28 type/tuple.index EXPR-7",
        ],
        "{}",
        checked.report
    );
    for (caller, category) in [
        ("ordinary", ValueCategory::Value),
        ("temporal", ValueCategory::Connection),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let mut projections = 0;
        walk_statements(&instance.statements, &mut |value| {
            let ExprKind::Index { base, index } = &value.kind else {
                return;
            };
            assert_eq!(value.ty.to_string(), "str");
            assert_eq!(value.category, category);
            assert_eq!(
                matches!(base.kind, ExprKind::NullRead { .. }),
                caller == "ordinary"
            );
            assert!(matches!(
                index.kind,
                ExprKind::Literal(hgl_analyser::hir::Value::Int(1))
            ));
            projections += 1;
        });
        assert_eq!(projections, 1);
    }
}

/// GEN-2 and GEN-7: a deferred constructor field can determine an
/// unbound type parameter. EXPR-7 projections and GEN-3 requirements
/// use that concrete struct application.
#[test]
fn graph_instances_finish_inferred_constructor_arguments() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "struct Holder<X> { value: X }\n",
        "struct OnlyNumber<X> requires X == i64 { value: X }\n",
        "fn reads<T>(const input: T) -> i64? {\n",
        "    let held = Holder(value: [if predicate(input) { 1 }])\n",
        "    let values = held.value\n",
        "    return values[0]\n",
        "}\n",
        "fn expected<T>(const input: T) -> Holder<list<i64?>> {\n",
        "    return Holder(value: [if predicate(input) { 1 }])\n",
        "}\n",
        "fn wrong_result<T>(const input: T) -> str {\n",
        "    let held = Holder(value: [if predicate(input) { 1 }])\n",
        "    return held.value[0]\n",
        "}\n",
        "fn wrong_requirement<T>(const input: T) -> i64 {\n",
        "    let held = OnlyNumber(value: [if predicate(input) { 1 }])\n",
        "    return 0\n",
        "}\n",
        "fn accepted() -> i64? => reads(\"s\")\n",
        "fn accepted_expected() -> Holder<list<i64?>> => expected(\"s\")\n",
        "fn mismatch() -> str => wrong_result(\"s\")\n",
        "fn unmet() -> i64 => wrong_requirement(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:25:25 type/type.mismatch EXPR-5",
            "m.hgl:26:22 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    assert_eq!(instance.locals[1].ty.to_string(), "Holder<list<i64?>>");
    assert_eq!(instance.locals[2].ty.to_string(), "list<i64?>");
    let expected = instance_called_by(&checked, body(&checked, "accepted_expected"));
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = expected.statements.last()
    else {
        panic!("the expected constructor is returned");
    };
    assert_eq!(returned.ty.to_string(), "Holder<list<i64?>>");
    assert!(matches!(
        returned.kind,
        ExprKind::Construct {
            infer_types: false,
            ..
        }
    ));
}

/// GEN-2e and TYPE-5: a field declared earlier settles before a later
/// one can decide its generic type, whichever is written first. The
/// fields stay in written order.
#[test]
fn inferred_struct_fields_keep_declared_order_after_settlement() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
struct Pair<U> {
    a: U
    b: U
}
struct Optional<U> {
    a: U?
    b: U
}

fn through<T>(const input: T) -> f64 {
    let pair = Pair(b: 0, a: (if predicate(input) { 2.5 }))
    let expected: Pair<f64> = Pair(b: pair.b, a: 0)
    let written = Pair<f64>(b: pair.b, a: 0)
    return pair.b
}
fn optional<T>(const input: T) -> f64 {
    let chosen = if predicate(input) { 2.5 }
    let pair = Optional(a: chosen, b: 0.0)
    return pair.a
}
fn opposite<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let pair = Pair(a: 0, b: chosen)
    return 0
}
fn fixed<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let pair = Pair<i64>(b: chosen, a: 0)
    return 0
}
fn required<T>(const input: T) -> Pair<i64> {
    let chosen = if predicate(input) { 2.5 }
    return Pair(b: chosen, a: 0)
}

fn admitted() -> f64 => through(1)
fn optional_result() -> f64 => optional("s")
fn reversed() -> i64 => opposite(1)
fn explicitly_fixed() -> i64 => fixed(1)
fn expected_fixed() -> Pair<i64> => required(1)"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:42:25 type/type.mismatch EXPR-5",
            "m.hgl:43:33 type/type.mismatch EXPR-5",
            "m.hgl:44:37 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    assert_eq!(instance.locals[1].ty.to_string(), "Pair<f64>");
    assert_eq!(instance.locals[2].ty.to_string(), "Pair<f64>");
    assert_eq!(instance.locals[3].ty.to_string(), "Pair<f64>");
    let Stmt::Declare {
        value: Some(pair), ..
    } = &instance.statements[0]
    else {
        panic!("the graph binds its inferred pair");
    };
    let ExprKind::Construct { arguments, .. } = &pair.kind else {
        panic!("the pair comes from its constructor");
    };
    assert_eq!(arguments[0].parameter, Some(1));
    assert_eq!(arguments[1].parameter, Some(0));
    assert!(matches!(arguments[0].value.kind, ExprKind::Widen(_)));
    let optional = instance_called_by(&checked, body(&checked, "optional_result"));
    assert_eq!(optional.locals[2].ty.to_string(), "Optional<f64>");
}

/// TYPE-5, TYPE-7 and EXPR-9: a newly inferred field type supplies the
/// context for its implied member or empty collection.
#[test]
fn inferred_struct_fields_read_contextual_leaves_after_settlement() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
enum Side { buy, sell }
struct Pair<U> {
    first: U
    second: U
    seen: list<U>
    tags: set<U>
    entries: dict<str, U>
    optional: U?
}
struct BarePair<U> {
    first: U
    second: U
}
fn through<T>(const input: T) -> Side {
    let chosen = if predicate(input) { Side.buy }
    let values = Pair(first: chosen, second: (.sell), seen: [], tags: {,}, entries: {:}, optional: null)
    return values.second
}
fn unknown_member<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { Side.buy }
    let values = BarePair(first: chosen, second: .hold)
    return 0
}
fn non_enum<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let values = BarePair(first: chosen, second: .sell)
    return 0
}
fn admitted() -> Side => through(1)
fn rejects_unknown() -> i64 => unknown_member(1)
fn rejects_non_enum() -> i64 => non_enum(1)"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:34:32 name/member.unknown TYPE-7",
            "m.hgl:35:33 type/enum.context_type TYPE-7",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    assert_eq!(instance.locals[2].ty.to_string(), "Pair<Side>");
    let Stmt::Declare {
        value: Some(values),
        ..
    } = &instance.statements[1]
    else {
        panic!("the graph declares the pair");
    };
    let ExprKind::Construct { arguments, .. } = &values.kind else {
        panic!("the fields belong to the constructor");
    };
    assert!(matches!(
        arguments[1].value.kind,
        ExprKind::EnumMember { member: 1, .. }
    ));
    for (slot, ty) in [(2, "list<Side>"), (3, "set<Side>")] {
        let value = &arguments[slot].value;
        assert_eq!(value.ty.to_string(), ty);
        assert!(matches!(&value.kind, ExprKind::Sequence(entries) if entries.is_empty()));
    }
    let dictionary = &arguments[4].value;
    assert_eq!(dictionary.ty.to_string(), "dict<str, Side>");
    assert!(matches!(&dictionary.kind, ExprKind::Pairs(entries) if entries.is_empty()));
    let null = &arguments[5].value;
    assert_eq!(null.ty.to_string(), "Side?");
    assert!(matches!(
        null.kind,
        ExprKind::Literal(hgl_analyser::hir::Value::Null)
    ));
}

/// CTRL-10 and TYPE-5: give a contextual block tail its inferred field
/// type while keeping the already checked statements and source ranges.
#[test]
fn inferred_struct_fields_read_contextual_block_tails() {
    let source = r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
enum Side { buy, sell }
struct Pair<U> {
    first: U
    second: U
    seen: list<U>
    optional: U?
}
fn through<T>(const input: T) -> Side {
    let chosen = if predicate(input) { Side.buy }
    let pair = Pair(first: chosen, second: {
        let saved = 42
        { .sell }
    }, seen: { [] }, optional: { null })
    return pair.second
}
fn admitted() -> Side => through(1)"#;
    let checked = module(source);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let Stmt::Declare {
        value: Some(pair), ..
    } = &instance.statements[1]
    else {
        panic!("the graph declares the pair");
    };
    assert_eq!(pair.ty.to_string(), "Pair<Side>");
    let ExprKind::Construct { arguments, .. } = &pair.kind else {
        panic!("the fields belong to a constructor");
    };
    for (slot, ty, written, blocks) in [
        (1, "Side", ".sell", 2),
        (2, "list<Side>", "[]", 1),
        (3, "Side?", "null", 1),
    ] {
        let mut tail = &arguments[slot].value;
        for depth in 0..blocks {
            assert_eq!(tail.ty.to_string(), ty);
            let ExprKind::Block {
                statements,
                value: Some(value),
                ..
            } = &tail.kind
            else {
                panic!("the field and its nested block stay in the instance");
            };
            if slot == 1 && depth == 0 {
                let [Stmt::Declare { local, .. }] = statements.as_slice() else {
                    panic!("the outer block retains its preceding declaration");
                };
                assert_eq!(instance.locals[*local].name, "saved");
            }
            tail = value;
        }
        assert_eq!(tail.ty.to_string(), ty);
        assert_eq!(
            checked.sources.file(tail.at.file).slice(tail.at.span),
            written
        );
    }
}

/// GEN-7 and CTRL-15: settled sequence types reach the iteration
/// binding and its local reads. A connected literal has a fixed count
/// (EXPR-9). A connection of an unsized list or a tuple rejects.
#[test]
fn graph_instances_settle_iteration_binding_types() {
    let checked = late(concat!(
        "fn list_loop<T>(const input: T) -> i64 {\n",
        "    for item in [if predicate(input) { 1 }] { let copied = item }\n",
        "    return 0\n",
        "}\n",
        "fn dict_loop<T>(const input: T) -> i64 {\n",
        "    let entries: dict<str, i64> = {\"key\": 1}\n",
        "    for key, value in (if predicate(input) { entries }) {\n",
        "        let copied_key = key\n",
        "        let copied_value = value\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "fn wrong<T>(const input: T) -> i64 {\n",
        "    for item in (if predicate(input) { (1, 2) }) { let copied = item }\n",
        "    return 0\n",
        "}\n",
        "fn ordinary() -> i64 => list_loop(\"s\")\n",
        "fn inferred() -> i64 => list_loop(1)\n",
        "fn keyed() -> i64 => dict_loop(\"s\")\n",
        "fn rejected() -> i64 => wrong(1)\n",
        "fn fixed_loop<T>(const input: T) -> i64 {\n",
        "    let two: list<i64, 2> = [1, 2]\n",
        "    for item in (if predicate(input) { two }) { let copied = item }\n",
        "    return 0\n",
        "}\n",
        "fn connected() -> i64 => fixed_loop(1)\n",
        "fn unsized_loop<T>(const input: T) -> i64 {\n",
        "    let entries: list<i64> = [1]\n",
        "    for item in (if predicate(input) { entries }) { let copied = item }\n",
        "    return 0\n",
        "}\n",
        "fn growing() -> i64 => unsized_loop(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:24:25 type/for.sequence CTRL-15",
            "m.hgl:36:24 type/for.sequence CTRL-15",
        ],
        "{}",
        checked.report
    );
    for (name, ty, category) in [
        ("ordinary", "i64?", ValueCategory::Value),
        ("inferred", "i64", ValueCategory::Connection),
        ("connected", "i64", ValueCategory::Connection),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        for bound in ["item", "copied"] {
            let local = instance
                .locals
                .iter()
                .find(|local| local.name == bound)
                .expect(bound);
            assert_eq!(
                (local.ty.to_string().as_str(), local.category),
                (ty, category),
                "{name}"
            );
        }
    }
    let instance = instance_called_by(&checked, body(&checked, "keyed"));
    for (name, ty) in [
        ("key", "str"),
        ("value", "i64"),
        ("copied_key", "str"),
        ("copied_value", "i64"),
    ] {
        let local = instance
            .locals
            .iter()
            .find(|local| local.name == name)
            .expect(name);
        assert_eq!(local.ty.to_string(), ty);
    }
    let Some(Stmt::For { sequence, .. }) = instance.statements.get(1) else {
        panic!("dictionary loop")
    };
    assert!(matches!(sequence.kind, ExprKind::NullRead { .. }));
}

/// GEN-5, GEN-7 and OPS-1: a symbol in a graph uses the operand type
/// recovered for its loop binding and rejects an incompatible operand.
#[test]
fn graph_instances_select_symbols_with_deferred_iteration_operands() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn sum<T>(const input: T) -> i64 {\n",
        "    var total = 0\n",
        "    for item in (if predicate(input) { [2, 3] }) { total = total + item }\n",
        "    return total\n",
        "}\n",
        "fn incompatible<T>(const input: T) -> i64 {\n",
        "    var total = 0\n",
        "    for item in (if predicate(input) { [true] }) { total = total + item }\n",
        "    return total\n",
        "}\n",
        "fn accepted() -> i64 => sum(\"s\")\n",
        "fn rejected() -> i64 => incompatible(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:25 operator/operator.no_candidate OPS-1"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    assert!(called(&checked, &instance).contains(&"add_(i64, i64)".to_string()));
}

/// GEN-5 and NUM-1: the selected operand type determines unary minus.
/// An incompatible operand still gets the ordinary OPS-1 diagnostic.
#[test]
fn graph_instances_select_unary_minus_after_types_settle() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn negative<T>(const input: T) -> i64 {\n",
        "    let x = if predicate(input) { 1 }\n",
        "    let y = -x\n",
        "    return y\n",
        "}\n",
        "fn incompatible<T>(const input: T) -> i64 {\n",
        "    let x = if predicate(input) { true }\n",
        "    return -x\n",
        "}\n",
        "fn accepted() -> i64 => negative(1)\n",
        "fn rejected() -> i64 => incompatible(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:25 operator/operator.no_candidate OPS-1"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    assert!(called(&checked, &instance).contains(&"neg_(i64)".to_string()));
}

/// EXPR-10 and EXPR-13: options survive instance selection, retain their
/// written order, and get the same checks as on a source-known symbol.
#[test]
fn graph_instances_select_configured_symbols_after_types_settle() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn close<T, const Tolerance: f64 = 0.1>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        "    return chosen =={rel: 0.0, abs: {\n",
        "        let observer = Tolerance + 0.1\n",
        "        1\n",
        "    }} 2.55\n",
        "}\n",
        "fn incompatible<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        "    return chosen =={abs: \"x\"} 2.55\n",
        "}\n",
        "fn accepted() -> bool => close(1)\n",
        "fn rejected() -> bool => incompatible(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:17:26 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("return with the specialized comparison");
    };
    let ExprKind::Call {
        callee: Callee::Candidate { .. },
        arguments,
        ..
    } = &value.kind
    else {
        panic!("comparison candidate: {:?}", value.kind);
    };
    let slots: Vec<_> = arguments
        .iter()
        .map(|argument| argument.parameter)
        .collect();
    assert_eq!(slots, [Some(2), Some(1), Some(0), Some(3)]);
    assert!(matches!(arguments[2].value.kind, ExprKind::Block { .. }));
    assert_eq!(arguments[2].value.ty.to_string(), "f64");
}

/// GEN-7, GEN-14: an unqualified operator call in an undecided run is
/// selected, and its result typed, once its argument settles.
#[test]
fn undecided_operator_is_selected_after_its_argument_settles() {
    let checked = module(concat!(
        "struct ResultRow { value: i64 }\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "operator shifted<R>(value: i64) -> R\n",
        "impl const fn shifted(value: i64) -> ResultRow => ResultRow(value: value)\n",
        "fn wrapper<T>(const input: T) -> ResultRow {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = shifted<ResultRow>(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn admitted() -> ResultRow => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let Stmt::Declare {
        value: Some(value), ..
    } = &instance.statements[1]
    else {
        panic!("the saved operator result");
    };
    let ExprKind::Call {
        callee: Callee::Candidate { .. },
        arguments,
        ..
    } = &value.kind
    else {
        panic!("the selected operator: {:?}", value.kind);
    };
    assert_eq!(arguments[0].value.ty.to_string(), "i64");
    assert_eq!(value.ty.to_string(), "ResultRow");
}

/// GEN-5 and GEN-8: a named operator uses the same written options,
/// explicit result type and admission checks after its arguments settle.
#[test]
fn graph_instances_select_named_operators_after_types_settle() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "operator shifted<T, R>(value: T) -> R\n",
        "impl const fn shifted(value: i64, amount: i64) -> i64 => value + amount\n",
        "impl const fn shifted(value: i64, amount: i64) -> f64 => value + amount + 0.5\n",
        "fn wrapper<T>(const input: T) -> f64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = shifted<i64, f64>{amount: 5}(value: chosen)\n",
        "    return copied\n",
        "}\n",
        "fn incompatible<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return add_(chosen, true)\n",
        "}\n",
        "fn admitted() -> f64 => wrapper(1)\n",
        "fn rejected() -> i64 => incompatible(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:18:25 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let Stmt::Declare {
        value: Some(value), ..
    } = &instance.statements[1]
    else {
        panic!("the saved operator result");
    };
    let ExprKind::Call {
        callee: Callee::Candidate { .. },
        arguments,
        ..
    } = &value.kind
    else {
        panic!("the selected operator: {:?}", value.kind);
    };
    assert_eq!(value.ty.to_string(), "f64");
    assert_eq!(
        arguments
            .iter()
            .map(|argument| argument.parameter)
            .collect::<Vec<_>>(),
        [Some(1), Some(0)]
    );
}

/// GEN-7 and GEN-5: a named operator waits for holes inside argument types.
#[test]
fn graph_instances_select_named_operators_with_incomplete_tuple_arguments() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "operator count_pair<U>(value: tuple<U, i64>) -> i64\n",
        "impl const fn count_pair<U>(value: tuple<U, i64>) -> i64 => 17\n",
        "fn wrapped<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return count_pair((chosen, 0))\n",
        "}\n",
        "fn integer_instance() -> i64 => wrapped(1)\n",
        "fn ordinary_instance() -> i64 => wrapped(\"text\")\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);

    for (caller, expected) in [
        ("integer_instance", "tuple<i64, i64>"),
        ("ordinary_instance", "tuple<i64?, i64>"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let Stmt::Return {
            value: Some(value), ..
        } = &instance.statements[1]
        else {
            panic!("the returned operator call");
        };
        let ExprKind::Call {
            callee: Callee::Candidate { .. },
            arguments,
            ..
        } = &value.kind
        else {
            panic!("the selected operator: {:?}", value.kind);
        };
        assert_eq!(arguments[0].value.ty.to_string(), expected);
    }
}

/// GEN-5: a contextual tuple needs no instance to reject a known bad entry.
#[test]
fn graph_declarations_still_check_inherently_contextual_operator_arguments() {
    let checked = module(concat!(
        "operator fixed_pair(value: tuple<i64, i64?>) -> i64\n",
        "impl const fn fixed_pair(value: tuple<i64, i64?>) -> i64 => 2\n",
        "fn uncalled<T>(const input: T) -> i64 => fixed_pair((true, null))\n",
        "const fn ordinary() -> i64 => fixed_pair((3, null))\n",
    ));
    let problems = checked.summary();
    assert_eq!(problems.len(), 1, "{}", checked.report);
    assert!(problems[0].contains("operator/operator.no_candidate GEN-5"));
}

/// GEN-16: the generic result place chooses among the stated calls,
/// and the replay uses the candidate evidence already supplied to it.
#[test]
fn graph_instances_use_requirements_for_deferred_named_operators() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "operator shape<A, R>(input: A) -> R\n",
        "impl const fn shape(input: i64) -> i64 => input + 1\n",
        "impl const fn shape(input: i64) -> f64 => input + 0.5\n",
        "fn wrapped<I, A, B>(const input: I) -> B requires shape(i64) -> A && shape(i64) -> B {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return shape(chosen)\n",
        "}\n",
        "fn admitted() -> f64 => wrapped<i64, i64, f64>(1)\n",
        "fn rejected() -> str => wrapped<i64, i64, str>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:25 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the graph returns the required operator's call");
    };
    assert!(matches!(
        value.kind,
        ExprKind::Call {
            callee: Callee::Candidate { .. },
            ..
        }
    ));
    assert_eq!(value.ty.to_string(), "f64");
}

/// GEN-7 and EXPR-7: a member name and base survive the source pass
/// until selection can check the field and choose its read form.
#[test]
fn graph_instances_resolve_members_of_deferred_bases() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "struct Item { value: i64 }\n",
        "fn good<T>(const input: T) -> i64 {\n",
        "    let held = if predicate(input) { Item(value: 1) }\n",
        "    return held.value\n",
        "}\n",
        "fn bad<T>(const input: T) -> i64 {\n",
        "    let held = if predicate(input) { Item(value: 1) }\n",
        "    return held.missing\n",
        "}\n",
        "fn ordinary() -> i64 => good(\"s\")\n",
        "fn connected() -> i64 => good(1)\n",
        "fn rejected() -> i64 => bad(1)\n",
        "const fn bump(var output: i64) { output = 2 }\n",
        "fn deferred_write<T>(const input: T) -> i64 {\n",
        "    var held = if predicate(input) { Item(value: 1) }\n",
        "    bump(held.value)\n",
        "    return 0\n",
        "}\n",
        "fn mutation() -> i64 => deferred_write(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:25 name/member.unknown EXPR-7",
            "m.hgl:23:25 phase/connection.as_constant FN-15",
        ],
        "{}",
        checked.report
    );
    let sources = body(&checked, "good");
    let Some(Stmt::Return {
        value: Some(source),
        ..
    }) = sources.statements.last()
    else {
        panic!("the function returns the member");
    };
    assert!(matches!(source.kind, ExprKind::DeferredMember { .. }));
    for (name, nullable, category) in [
        ("ordinary", true, ValueCategory::Value),
        ("connected", false, ValueCategory::Connection),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let Some(Stmt::Return {
            value: Some(returned),
            ..
        }) = instance.statements.last()
        else {
            panic!("the instance returns the member");
        };
        let ExprKind::Field { base, member } = &returned.kind else {
            panic!("a resolved field")
        };
        assert_eq!(*member, 0);
        assert_eq!(returned.ty.to_string(), "i64");
        assert_eq!(returned.category, category);
        assert_eq!(matches!(base.kind, ExprKind::NullRead { .. }), nullable);
    }
}

/// CTRL-16 and TYPE-14: in a pack key loop's pass, an `if` on the key
/// with no selected arm and no `else` is `null`. In an inferred field it
/// has the field's type, written directly or as a block's tail (#1645), and
/// so has the null at that tail (#1751).
#[test]
fn inferred_struct_fields_type_an_unselected_pack_pass_branch() {
    for field in [
        "if key == \"a\" { .buy }",
        "{ if key == \"a\" { .buy } }",
        "{\n            let unused = 1\n            if key == \"a\" { .buy }\n        }",
    ] {
        let checked = module(&format!(
            r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
enum Side {{ buy, sell }}
struct Pair<U> {{
    first: U?
    second: U
}}
fn through<T, ...Ps>(const input: T, items: ...{{Ps}}) -> Side {{
    let chosen = if predicate(input) {{ Side.sell }}
    for key in arg_keys(Ps) {{
        let pair = Pair(first: {field}, second: chosen)
    }}
    return Side.buy
}}
fn ordinary() -> Side => through(1, a: 1, b: 2)"#
        ));
        assert_eq!(checked.summary(), NONE, "{field}\n{}", checked.report);
        let (module, declaration, ..) = first_call(body(&checked, "ordinary"));
        common::monomorphise(&checked.program);
        let made = checked
            .program
            .instances()
            .of_declaration((module, declaration))[0];
        let instance = checked.program.instance(made);
        let mut fields = Vec::new();
        walk_statements(&instance.body().statements, &mut |value: &Expr| {
            if let ExprKind::Construct { arguments, .. } = &value.kind {
                let field = &arguments[0].value;
                let tail = block_tail(field);
                let null = matches!(tail.kind, ExprKind::Literal(hgl_analyser::hir::Value::Null));
                fields.push((field.ty.to_string(), tail.ty.to_string(), null));
            }
        });
        // The pass for `a` selects `.buy`; the pass for `b` has no arm.
        assert_eq!(
            fields,
            [
                ("Side".to_string(), "Side".to_string(), false),
                ("Side?".to_string(), "Side?".to_string(), true),
            ],
            "{field}"
        );
    }
}

/// GEN-20: a place whose base is deferred is checked when it settles:
/// `.value` of a chosen result is `binding.immutable` and no guard
/// report; a place already reported as source is reported once (#1282).
#[test]
fn graph_instances_reject_a_settled_read_only_place() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn sample() -> result<i64, error> => ok(1)\n",
        "fn deferred_write<T>(const input: T, failure: error) -> i64 {\n",
        "    var chosen = if predicate(input) { sample() }\n",
        "    chosen.value = 1\n",
        "    var held = failure\n",
        "    held.message = \"x\"\n",
        "    return 0\n",
        "}\n",
        "fn deferred_let<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { sample() }\n",
        "    chosen.value = 1\n",
        "    return 0\n",
        "}\n",
        "const fn sample_error() -> result<error, error> => ok(error(message: \"e\"))\n",
        "fn deferred_error<T>(const input: T) -> i64 {\n",
        "    var chosen = if predicate(input) { sample_error() }\n",
        "    chosen.message = \"x\"\n",
        "    return 0\n",
        "}\n",
        "fn use_it(failure: error) -> i64 => deferred_write(1, failure)\n",
        "fn use_let() -> i64 => deferred_let(1)\n",
        "fn use_error() -> i64 => deferred_error(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:5 name/binding.immutable ERR-4",
            // A `let` root is rejected once, where the place is read.
            "m.hgl:15:5 name/binding.immutable EXPR-3",
            // The settled place is reported where the instance is called.
            "m.hgl:24:37 name/binding.immutable GEN-20",
            // The root is still a `var` through the implicit read of
            // the settled result (ERR-15).
            "m.hgl:26:26 name/binding.immutable ERR-4",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2 and ERR-2: a result constructed in an inferred field keeps
/// the payload's lexical bindings while the result type settles.
#[test]
fn inferred_struct_fields_fit_tagged_payloads_in_their_scope() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
enum Side { buy, sell }
struct Pair<U> {
    first: U?
    extra: result<U, str>
    inline: result<U, str>
}
fn through<T>(const input: T) -> Side {
    let chosen = if predicate(input) { Side.buy }
    let supplied = Side.sell
    let pair = Pair(first: chosen, extra: ok({
        let copy = supplied
        copy
    }), inline: ok(.sell))
    return pair.first
}
fn ordinary() -> Side => through("s")"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "ordinary"));
    let Stmt::Declare {
        value: Some(pair), ..
    } = &instance.statements[2]
    else {
        panic!("the graph declares the pair");
    };
    let ExprKind::Construct { arguments, .. } = &pair.kind else {
        panic!("the fields belong to a constructor");
    };
    assert_eq!(arguments[1].value.ty.to_string(), "result<Side, str>");
    let ExprKind::Tagged {
        success: true,
        payload,
    } = &arguments[1].value.kind
    else {
        panic!("the extra field is a success");
    };
    assert_eq!(payload.ty.to_string(), "Side");
    let ExprKind::Tagged {
        success: true,
        payload: inline,
    } = &arguments[2].value.kind
    else {
        panic!("the inline field is a success");
    };
    assert_eq!(inline.ty.to_string(), "Side");
    let ExprKind::Block {
        statements,
        value: Some(tail),
        ..
    } = &payload.kind
    else {
        panic!("the success keeps the payload block");
    };
    let [
        Stmt::Declare {
            local,
            value: Some(initializer),
        },
    ] = statements.as_slice()
    else {
        panic!("the block keeps its declaration");
    };
    assert_eq!(instance.locals[*local].name, "copy");
    assert!(matches!(tail.kind, ExprKind::Local(copy) if copy == *local));
    assert!(matches!(initializer.kind, ExprKind::Local(supplied)
        if instance.locals[supplied].name == "supplied"));
}

/// GEN-7, EXPR-6 and ERR-12: specialization refits intrinsic boolean
/// operands without changing the expression's short-circuit structure.
#[test]
fn graph_instances_fit_settled_boolean_operands() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn logic<T>(const input: T) -> bool {\n",
        "    let flag = if predicate(input) { false }\n",
        "    return !flag && (flag || true)\n",
        "}\n",
        "fn wrong<T>(const input: T) -> bool {\n",
        "    let number = if predicate(input) { 1 }\n",
        "    return !number || number && number\n",
        "}\n",
        "fn ordinary() -> bool => logic(\"s\")\n",
        "fn connected() -> bool => logic(1)\n",
        "fn rejected() -> bool => wrong(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:26 type/type.mismatch EXPR-5"; 3],
        "{}",
        checked.report
    );
    for (name, expected) in [("ordinary", 2), ("connected", 0)] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let mut reads = 0;
        walk_statements(&instance.statements, &mut |expr| {
            if matches!(expr.kind, ExprKind::NullRead { .. }) {
                reads += 1;
                assert_eq!(expr.ty.to_string(), "bool");
            }
        });
        assert_eq!(reads, expected, "{name}");
    }
}

/// GEN-7, ERR-2 and EXPR-5: each result tag constrains its payload even
/// when the payload's type first becomes known in the instance.
#[test]
fn graph_instances_fit_settled_result_payloads() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn success<T>(const input: T) -> result<i64, str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return ok(chosen)\n",
        "}\n",
        "fn failure<T>(const input: T) -> result<i64, str> {\n",
        "    let chosen = if predicate(input) { \"problem\" }\n",
        "    return err(chosen)\n",
        "}\n",
        "fn wrong_success<T>(const input: T) -> result<str, error> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return ok(chosen)\n",
        "}\n",
        "fn wrong_failure<T>(const input: T) -> result<i64, str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return err(chosen)\n",
        "}\n",
        "fn reads_success() -> result<i64, str> => success(\"s\")\n",
        "fn reads_failure() -> result<i64, str> => failure(\"s\")\n",
        "fn bad_success() -> result<str, error> => wrong_success(1)\n",
        "fn bad_failure() -> result<i64, str> => wrong_failure(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:43 type/type.mismatch EXPR-5",
            "m.hgl:24:41 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    for (name, expected_success, ty) in [
        ("reads_success", true, "i64"),
        ("reads_failure", false, "str"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.last()
        else {
            panic!("the graph returns a result");
        };
        let ExprKind::Tagged { success, payload } = &value.kind else {
            panic!("the result is tagged");
        };
        assert_eq!(*success, expected_success);
        assert_eq!(payload.ty.to_string(), ty);
        assert!(matches!(payload.kind, ExprKind::NullRead { .. }));
    }
}

/// GEN-7 and ERR-3: a tag test checks the specialized call's result.
#[test]
fn value_instances_check_tag_tests_after_candidate_selection() {
    let checked = module(
        r#"operator parse<T>(value: T) -> result<i64, error>
impl const fn parse<T>(value: T) -> result<i64, error> => err(error(message: "generic"))
impl const fn parse(value: i64) -> i64 => value
const fn inferred<T>(v: T) -> i64 {
    let r = parse(v)
    if is_ok(r) { return r.value }
    return -1
}
const fn written<T>(v: T) -> i64 {
    let r: result<i64, error> = parse(v)
    if is_ok(r) { return r.value }
    return -1
}
const fn bad() -> i64 => inferred(3)
const fn good() -> i64 => written(3)
const fn other() -> i64 => inferred("s")"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:26 type/type.mismatch ERR-3"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("`inferred<i64>`"),
        "{}",
        checked.report
    );
}

/// GEN-2 and FN-17: delayed inference reads a callback in its original
/// scope with the instance's concrete function template.
#[test]
fn deferred_function_arguments_acquire_their_template_and_captures() {
    let checked = module(
        r#"operator live_helper<T>(value: T) -> i64
impl const fn live_helper<T>(value: T) -> i64 => 5
impl fn live_helper(value: i64) -> i64 { when { return value } }
const fn shift<U>(a: U, f: const fn(U) -> U) -> U => f(a)
fn deferred_callback<T>(const value: T) -> f64 {
    let offset = 1.0
    let chosen = if live_helper(value) > 0 { 2.5 }
    let copied = shift(chosen, fn(x) => x + offset)
    return copied
}
fn admitted() -> f64 => deferred_callback(3)"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let Stmt::Declare {
        value: Some(call), ..
    } = &instance.statements[2]
    else {
        panic!("the copied binding holds the call");
    };
    let ExprKind::Call {
        callee,
        arguments,
        lifted: true,
        ..
    } = &call.kind
    else {
        panic!("the call is lifted over the selected connection");
    };
    let Callee::Function { generics, .. } = callee else {
        panic!("the lifted call targets a function");
    };
    assert_eq!(generics[0].to_string(), "f64");
    let [data, callback, capture] = arguments.as_slice() else {
        panic!("the call keeps the data, callback and capture: {arguments:?}");
    };
    assert_eq!(data.parameter, Some(0));
    assert_eq!(callback.parameter, Some(1));
    let ExprKind::StaticCallable(target) = &callback.value.kind else {
        panic!("the function argument is known");
    };
    let Callee::Anonymous(function) = &**target else {
        panic!("the static argument is the anonymous callback");
    };
    assert_eq!(function.template.parameters[0].ty().to_string(), "f64");
    assert_eq!(
        function.template.result.as_ref().unwrap().to_string(),
        "f64"
    );
    assert_eq!(capture.parameter, Some(2));
    assert!(matches!(capture.value.kind, ExprKind::Local(local)
        if instance.locals[local].name == "offset"));
}

/// GEN-7 and ERR-4: the constructor reads a required message and keeps
/// an optional code. Both inputs must fit after instance selection.
#[test]
fn graph_instances_fit_settled_error_fields() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn text<T>(const input: T) -> error {\n",
        "    let message = if predicate(input) { \"message\" }\n",
        "    let code = if predicate(input) { \"code\" }\n",
        "    return error(message: message, code: code)\n",
        "}\n",
        "fn number<T>(const input: T) -> error {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return error(message: chosen, code: chosen)\n",
        "}\n",
        "fn accepted() -> error => text(\"s\")\n",
        "fn rejected() -> error => number(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:27 type/type.mismatch EXPR-5"; 2],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns an error");
    };
    let ExprKind::Error {
        message,
        code: Some(code),
    } = &value.kind
    else {
        panic!("the error has both fields");
    };
    assert_eq!(message.ty.to_string(), "str");
    assert!(matches!(message.kind, ExprKind::NullRead { .. }));
    assert_eq!(code.ty.to_string(), "str?");
    assert!(matches!(code.kind, ExprKind::Local(_)));
}

/// GEN-7 and ERR-3: a tag test takes a result in the concrete graph,
/// including when its operand's type was unknown at declaration time.
#[test]
fn graph_instances_check_settled_tag_tests() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn sample() -> result<i64, error> => ok(1)\n",
        "fn invalid<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return is_ok(chosen)\n",
        "}\n",
        "fn result_tag<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { sample() }\n",
        "    return is_err(chosen)\n",
        "}\n",
        "fn ordinary() -> bool => invalid(\"s\")\n",
        "fn temporal() -> bool => invalid(1)\n",
        "fn nullable_result() -> bool => result_tag(\"s\")\n",
        "fn connected_result() -> bool => result_tag(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:26 type/type.mismatch ERR-3",
            "m.hgl:15:26 type/type.mismatch ERR-3",
            "m.hgl:16:33 type/type.mismatch ERR-3",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "connected_result"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns a boolean");
    };
    let ExprKind::TagTest {
        success: false,
        value,
    } = &value.kind
    else {
        panic!("the expression tests the result's failure tag");
    };
    assert_eq!(value.ty.to_string(), "result<i64, error>");
    assert_eq!(value.category, ValueCategory::Connection);
}

/// ERR-3, GEN-7: the lexical fact survives while only the result's
/// category is unsettled. A temporal tag test still supplies no fact.
#[test]
fn graph_instances_recheck_tag_facts_when_only_the_category_settles() {
    let checked = module(concat!(
        "operator probe<T>(input: T) -> result<i64, error>\n",
        "impl const fn probe<T>(input: T) -> result<i64, error> => ok(7)\n",
        "impl fn probe(input: i64) -> result<i64, error> { when { return ok(input) } }\n",
        "fn guarded<T>(const input: T) -> i64 {\n",
        "    let outcome = probe(input)\n",
        "    if is_ok(outcome) { return outcome.value }\n",
        "    return 0\n",
        "}\n",
        "fn tagged<T>(const input: T) -> bool => is_ok(probe(input))\n",
        "fn ordinary() -> i64 => guarded(\"s\")\n",
        "fn temporal() -> i64 => guarded(1)\n",
        "fn tag_only() -> bool => tagged(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:25 type/result.required_variant ERR-3"],
        "{}",
        checked.report
    );

    let guarded = body(&checked, "guarded");
    let mut deferred = false;
    walk_statements(&guarded.statements, &mut |value| {
        if let ExprKind::DeferredMember {
            base,
            variant_proven: true,
            ..
        } = &value.kind
        {
            assert_eq!(base.ty.to_string(), "result<i64, error>");
            assert_eq!(base.category, ValueCategory::Unsettled);
            deferred = true;
        }
    });
    assert!(deferred, "the source projection records the guard");

    let ordinary = instance_called_by(&checked, body(&checked, "ordinary"));
    let mut settled = false;
    walk_statements(&ordinary.statements, &mut |value| {
        if let ExprKind::Payload {
            success: true,
            result,
        } = &value.kind
        {
            assert_eq!(value.ty.to_string(), "i64");
            assert_eq!(result.category, ValueCategory::Value);
            settled = true;
        }
    });
    assert!(
        settled,
        "the ordinary instance projects the guarded payload"
    );
}

/// ERR-12 and ERR-3: a terminating null branch refines the same binding
/// before its tag is tested in the ordinary specialization (GEN-7).
#[test]
fn graph_instances_keep_presence_before_testing_a_result_tag() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn sample() -> result<i64, error> => ok(1)\n",
        "fn guarded<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { sample() }\n",
        "    if chosen == null { return 0 }\n",
        "    if is_err(chosen) { return 0 }\n",
        "    return chosen.value\n",
        "}\n",
        "fn wrong_side<T>(const input: T) -> str {\n",
        "    let chosen = if predicate(input) { sample() }\n",
        "    if chosen == null { return \"\" }\n",
        "    if is_err(chosen) { return \"\" }\n",
        "    return chosen.error.message\n",
        "}\n",
        "fn ordinary_guarded() -> i64 => guarded(\"s\")\n",
        "fn ordinary_wrong_side() -> str => wrong_side(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:19:36 type/result.required_variant ERR-3"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "ordinary_guarded"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the success payload");
    };
    let ExprKind::Payload {
        success: true,
        result,
    } = &value.kind
    else {
        panic!("the tag fact allows a success projection");
    };
    assert_eq!(value.ty.to_string(), "i64");
    assert_eq!(result.ty.to_string(), "result<i64, error>");
    let ExprKind::Narrowed(binding) = result.kind else {
        panic!("the result is the same binding refined by its null test");
    };
    assert_eq!(
        instance.locals[binding].ty.to_string(),
        "result<i64, error>?"
    );
}

/// GEN-2 and GEN-7: a graph instance fills the missing type argument
/// without changing explicit and defaulted arguments. GEN-3 checks the
/// newly concrete call's requirement.
#[test]
fn graph_instances_complete_named_function_inference() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn retain<Tag, U, const Amount: i64 = 9>(value: U, tag: Tag) -> U => value\n",
        "const fn only_text<U>(value: U) -> U requires U in {str} => value\n",
        "fn wrap_copied<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = retain<str>(chosen, \"tag\")\n",
        "    return copied\n",
        "}\n",
        "fn constrained<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = only_text(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn accepted() -> i64 => wrap_copied(3)\n",
        "fn rejected() -> i64 => constrained(3)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:18:25 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let Some(Stmt::Return {
        value: Some(result),
        ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the value of the call");
    };
    assert_eq!(result.ty.to_string(), "i64");
    let mut generics = None;
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics: arguments,
                    ..
                },
            ..
        } = &value.kind
            && checked.program.modules[*module].declarations[*declaration].name == "retain"
        {
            generics = Some(
                arguments
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
            );
        }
    });
    assert_eq!(generics.unwrap(), ["str", "i64", "9"]);
}

/// GEN-2, EXPR-9 and ERR-2: a contextual argument does not supply the
/// missing type itself. Read it with the completed place and source facts.
#[test]
fn graph_instances_type_contextual_function_arguments() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn from_result<U>(value: U, fallback: result<U, error>) -> U => value\n",
        "const fn from_list<U>(value: U, fallback: list<U>) -> U => value\n",
        "fn wrapped<T>(const input: T, const known: result<i64, error>) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    if is_ok(known) {\n",
        "        let guarded = from_result(fallback: ok(known.value), value: chosen)\n",
        "        return guarded\n",
        "    }\n",
        "    let collected = from_list(chosen, [])\n",
        "    return collected\n",
        "}\n",
        "fn wrong<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = from_result(chosen, ok(\"bad\"))\n",
        "    return copied\n",
        "}\n",
        "fn malformed<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = from_result(chosen, ok(2, 3))\n",
        "    return copied\n",
        "}\n",
        "fn explicit<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return from_result<i64>(chosen, ok(\"bad\"))\n",
        "}\n",
        "fn admitted() -> i64 => wrapped(1, ok(2))\n",
        "fn rejected() -> i64 => wrong(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:44 type/argument.unexpected ERR-2",
            "m.hgl:28:40 type/type.mismatch EXPR-5",
            "m.hgl:31:25 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let mut calls = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    generics,
                    contextual,
                    ..
                },
            arguments,
            ..
        } = &value.kind
            && !generics.is_empty()
        {
            assert!(contextual.is_empty());
            calls.push(
                arguments
                    .iter()
                    .map(|argument| (argument.parameter, argument.value.ty.to_string()))
                    .collect::<Vec<_>>(),
            );
        }
    });
    assert_eq!(
        calls,
        [
            vec![
                (Some(1), "result<i64, error>".into()),
                (Some(0), "i64".into())
            ],
            vec![(Some(0), "i64".into()), (Some(1), "list<i64>".into())],
        ]
    );
}

/// FN-8, GEN-8 and GEN-10: late positional and named elements keep
/// capture order, while the types written for a pack still decide it.
#[test]
fn graph_instances_complete_inferred_function_type_packs() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn positional<...Ts>(items: ...Ts) -> i64 => 1\n",
        "const fn named<...Fields>(items: ...{Fields}) -> i64 => 2\n",
        "const fn fixed<U, ...Ts>(head: U, items: ...Ts) -> U => head\n",
        "fn wrapped<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let first = positional(chosen, true)\n",
        "    let second = named(flag: true, number: chosen)\n",
        "    let explicit = positional<i64, bool>(chosen, true)\n",
        "    let fixed_result = fixed(chosen, 5.0)\n",
        "    let nested = positional((chosen, true))\n",
        "    return fixed_result\n",
        "}\n",
        "fn incompatible<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return positional<f64>(chosen)\n",
        "}\n",
        "fn admitted() -> i64 => wrapped(1)\n",
        "fn rejected() -> i64 => incompatible(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:22:25 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let mut packed = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { type_packs, .. },
            arguments,
            ..
        } = &value.kind
            && let [pack] = type_packs.as_slice()
        {
            assert!(!pack.infer_from_arguments);
            let types = pack
                .types
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            let keys = arguments
                .iter()
                .filter_map(|argument| argument.pack.clone())
                .collect::<Vec<_>>();
            packed.push((types, keys, value.ty.to_string()));
        }
    });
    assert_eq!(packed.len(), 5);
    assert_eq!(packed[0].0, ["i64", "bool"]);
    assert_eq!(packed[1].0, ["bool", "i64"]);
    assert_eq!(
        packed[1].1,
        [
            hgl_analyser::hir::PackKey::Name("flag".into()),
            hgl_analyser::hir::PackKey::Name("number".into())
        ]
    );
    assert_eq!(packed[2], packed[0]);
    assert_eq!(packed[3].0, ["f64"]);
    assert_eq!(packed[3].2, "i64");
    assert_eq!(packed[4].0, ["tuple<i64, bool>"]);
}

/// GEN-10: a graph's deferred pack is checked once its elements settle.
#[test]
fn graph_instances_check_requirements_on_settled_type_packs() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn numeric<...Ts>(items: ...Ts) -> i64\n",
        "    requires each U in types(Ts) { U == i64 } => 1\n",
        "fn accepted<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return numeric(chosen)\n",
        "}\n",
        "fn rejected<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { \"text\" }\n",
        "    return numeric(chosen)\n",
        "}\n",
        "fn admitted() -> i64 => accepted(1)\n",
        "fn rejected_instance() -> i64 => rejected(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:34 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10 and GEN-16: a type pack named in a tuple parameter whose
/// member settles late in a graph is judged once the graph types it.
#[test]
fn graph_instances_check_requirements_on_settled_tuple_pack_members() {
    let checked = module(concat!(
        "operator judge<T>(a: T) -> bool\n",
        "impl const fn judge(a: str) -> bool => true\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn splat<U, ...Ps>(a: U, tag: tuple<...Ps>) -> bool\n",
        "    requires each T in types(Ps) { judge(T) -> bool } => true\n",
        "fn accepted<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { \"text\" }\n",
        "    return splat(1, (chosen, \"more\"))\n",
        "}\n",
        "fn rejected<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return splat(1, (chosen, \"more\"))\n",
        "}\n",
        "fn admitted() -> bool => accepted(1)\n",
        "fn refused() -> bool => rejected(1)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:18:25 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    // The accepted instance's call is settled: nothing is left to infer.
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let mut settled = 0;
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { type_packs, .. },
            ..
        } = &value.kind
            && let [pack] = type_packs.as_slice()
        {
            assert!(!pack.infer_from_arguments);
            assert_eq!(
                pack.types
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
                ["str", "str"]
            );
            settled += 1;
        }
    });
    assert_eq!(settled, 1);
}

/// GEN-3, GEN-10 and #1779: the program of #1909 with its pack written
/// `...Ps`. The structural `==` part checks and the `requires` are judged
/// once the graph types `chosen`.
#[test]
fn graph_instances_judge_tuple_pack_members_of_structural_requirements() {
    let checked = module(concat!(
        "operator judge<T>(a: T) -> bool\n",
        "impl const fn judge(a: str) -> bool => true\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool\n",
        "    requires eq_(U, U) -> bool && each T in types(Ps) { judge(T) -> bool } => a == b\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { (1, 1) }\n",
        "    return splat(1, 1, (chosen, 2))\n",
        "}\n",
        "fn admitted() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:13:26 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10: tuple captures that share a pack settle together; one
/// tuple's split of the pack can wait for another's.
#[test]
fn graph_instances_split_tuple_packs_from_every_tuple_equation() {
    let checked = module(&format!(
        "{LATE_PREAMBLE}{}",
        concat!(
            "const fn f<...As, ...Ps>(joined: tuple<...As, ...Ps>, left: tuple<...As>) -> bool\n",
            "    requires each T in types(Ps) { T == str } => true\n",
            "fn accepted<T>(const input: T) -> bool {\n",
            "    let chosen = if predicate(input) { \"text\" }\n",
            "    return f((1, chosen), (1,))\n",
            "}\n",
            "fn rejected<T>(const input: T) -> bool {\n",
            "    let chosen = if predicate(input) { 1 }\n",
            "    return f((1, chosen), (1,))\n",
            "}\n",
            "fn admitted() -> bool => accepted(1)\n",
            "fn refused() -> bool => rejected(1)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:25 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-12: where two tuple parameters share a pack, the first in
/// declaration order decides it, whatever order they are written in.
#[test]
fn graph_instances_bind_tuple_packs_in_declaration_order() {
    let checked = module(&format!(
        "{LATE_PREAMBLE}{}",
        concat!(
            "const fn f<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> bool => true\n",
            "fn wrapper<T>(const input: T) -> bool {\n",
            "    let first = if predicate(input) { 1 }\n",
            "    let second = if predicate(input) { \"text\" }\n",
            "    return f(b: (second,), a: (first,))\n",
            "}\n",
            "fn run_it() -> bool => wrapper(1)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    // EXPR-5, EXPR-8: `b` is read in the type `a` gives the pack, as where no
    // graph has to settle first.
    let place = "this is `str`, and this element of the tuple is `i64`";
    assert!(checked.report.contains(place), "{}", checked.report);
}

/// FN-8, GEN-10: a pack that a tuple and a value parameter share is bound
/// by the tuple, and judged once the tuple's late member settles.
#[test]
fn graph_instances_judge_a_tuple_pack_shared_with_values() {
    let checked = module(&format!(
        "{LATE_PREAMBLE}{}",
        concat!(
            "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...Ps) -> bool\n",
            "    requires each T in types(Ps) { T == str } => true\n",
            "fn accepted<T>(const input: T) -> bool {\n",
            "    let chosen = if predicate(input) { \"text\" }\n",
            "    return f((chosen, \"x\"), \"y\", \"x\")\n",
            "}\n",
            "fn rejected<T>(const input: T) -> bool {\n",
            "    let chosen = if predicate(input) { 1 }\n",
            "    return f((chosen, \"x\"), 1, \"x\")\n",
            "}\n",
            "fn admitted() -> bool => accepted(1)\n",
            "fn refused() -> bool => rejected(1)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:25 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// FN-8, GEN-2: the values that share a pack with a tuple are held to the
/// tuple's types once its late member settles, as they are where it is
/// typed already.
#[test]
fn graph_instances_hold_values_to_a_settled_tuple_pack() {
    let checked = module(&format!(
        "{LATE_PREAMBLE}{}",
        concat!(
            "const fn f<...Ps>(tag: tuple<...Ps>, xs: ...Ps) -> bool => true\n",
            "fn wrapper<T>(const input: T) -> bool {\n",
            "    let chosen = if predicate(input) { 1 }\n",
            "    return f((chosen, \"x\"), \"y\", \"x\")\n",
            "}\n",
            "fn run_it() -> bool => wrapper(1)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("the parameter `xs` is `i64`"));
}

/// GEN-10b: a binding a quantified requirement makes from the pack is
/// made on the settled pack, so a member that settles late is not skipped
/// for a later one.
#[test]
fn graph_instances_bind_from_the_settled_tuple_pack() {
    let checked = module(&format!(
        "{LATE_PREAMBLE}{}",
        concat!(
            "const fn f<U, ...Ps>(tag: tuple<...Ps>) -> bool\n",
            "    requires any T in types(Ps) { T == tuple<U, i64> } && U != str => true\n",
            "fn wrapper<T>(const input: T) -> bool {\n",
            "    let chosen = if predicate(input) { (1, 1) }\n",
            "    return f((chosen, (\"x\", 1)))\n",
            "}\n",
            "fn run_it() -> bool => wrapper(1)\n",
        )
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-13: a default that depends on the inferred type is read once a
/// graph instance supplies that type.
#[test]
fn graph_instances_check_dependent_function_defaults() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn choose<U, const Fallback: U = 1>(value: U) -> U => Fallback\n",
        "fn real<T>(const input: T) -> f64 {\n",
        "    let chosen = if predicate(input) { 2.5 }\n",
        // EXPR-1: late recovery follows the grouped callee to its declaration.
        "    let copied = (choose)(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn wrong<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { true }\n",
        "    let copied = choose(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn accepted() -> f64 => real(3)\n",
        "fn rejected() -> bool => wrong(3)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:17:26 type/type.mismatch GEN-13"],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("leaves `Fallback` to its default"));
    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let mut found = false;
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { generics, .. },
            ..
        } = &value.kind
            && let [Argument::Type(ty), Argument::Constant(fallback)] = generics.as_slice()
        {
            assert_eq!(ty.to_string(), "f64");
            assert!(matches!(fallback.value, ConstantValue::Float(1.0)));
            found = true;
        }
    });
    assert!(found);
}

/// GEN-13, TYPE-18: the default depends on the inferred parameter only
/// through a descriptor inside a constant argument of its element type.
#[test]
fn graph_instances_check_descriptor_dependent_defaults() {
    let checked = module(
        r#"operator live_helper<T>(value: T) -> i64
impl const fn live_helper<T>(value: T) -> i64 => 5
impl fn live_helper(value: i64) -> i64 { when { return value } }
struct Tag<const K: Type> { x: i64 }
const fn rows<T>() -> list<T> => []
const fn deferred<T, const Z: list<Tag<type(rows<T>())>> = []>(input: T) -> T => input
fn through<T>(const value: T) -> f64 {
    let chosen = if live_helper(value) > 0 { 2.5 }
    let copied = deferred(chosen)
    return copied
}
fn run_it() -> f64 => through(1)
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "run_it"));
    let (_, _, arguments, _) = first_call(&instance);
    let [Argument::Type(ty), Argument::Constant(default)] = arguments.as_slice() else {
        panic!("expected the settled call, got {arguments:?}");
    };
    assert_eq!(ty.to_string(), "f64");
    assert!(matches!(&default.value, ConstantValue::List(items) if items.is_empty()));
}

/// GEN-3 and GEN-13: a call completed in a graph instance must follow
/// the same downstream requirements as a call already concrete in source.
#[test]
fn graph_instances_follow_completed_function_calls_for_admission() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "struct OnlyText<U> requires U in {str} { value: U }\n",
        "struct Wrapped<U> { value: U\n proof: OnlyText<U>? }\n",
        "const fn through<U>(value: U) -> U {\n",
        "    let held = Wrapped<U>(value: value)\n",
        "    return held.value\n",
        "}\n",
        "fn wrapped<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let copied = through(chosen)\n",
        "    return copied\n",
        "}\n",
        "fn late() -> i64 => wrapped(1)\n",
        "fn direct() -> i64 => through(1)\n",
        "operator delegated<V>(value: V) -> V\n",
        "impl const fn delegated<V>(value: V) -> V => through(value)\n",
        "fn wrapped_operator<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    return delegated(chosen)\n",
        "}\n",
        "fn late_operator() -> i64 => wrapped_operator(1)\n",
        "fn direct_operator() -> i64 => delegated(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:17:21 constraint/requires.unmet GEN-3",
            "m.hgl:18:23 constraint/requires.unmet GEN-3",
            "m.hgl:25:30 constraint/requires.unmet GEN-3",
            "m.hgl:26:32 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        checked
            .report
            .matches("the `requires` of `OnlyText`")
            .count(),
        4
    );
}

/// GEN-3 and GEN-13: deferred binary and unary symbols contribute the
/// instances selected for their settled operands.
#[test]
fn graph_instances_follow_completed_symbols_for_admission() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
struct Box<U> { value: U }
struct OnlyText<U> requires U in {str} { value: U }
struct Wrapped<U> { value: U
 proof: OnlyText<U>? }
impl const fn add_<U>(lhs: Box<U>, rhs: Box<U>) -> U {
    let held = Wrapped<U>(value: lhs.value)
    return held.value
}
impl const fn neg_<U>(value: Box<U>) -> U {
    let held = Wrapped<U>(value: value.value)
    return held.value
}
fn binary<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { Box(value: 1) }
    let first = chosen + chosen
    return chosen + chosen
}
fn unary<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { Box(value: 1) }
    return -chosen
}
fn direct_binary() -> i64 {
    let chosen = Box(value: 1)
    return chosen + chosen
}
fn direct_unary() -> i64 {
    let chosen = Box(value: 1)
    return -chosen
}
fn text<T>(const input: T) -> str {
    let chosen = if predicate(input) { Box(value: "ok") }
    let positive = chosen + chosen
    let negative = -chosen
    return positive + negative
}
fn binary_rejected() -> i64 => binary(1)
fn unary_rejected() -> i64 => unary(1)
fn admitted() -> str => text("s")"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:28:12 constraint/requires.unmet GEN-3",
            "m.hgl:32:12 constraint/requires.unmet GEN-3",
            "m.hgl:40:32 constraint/requires.unmet GEN-3",
            "m.hgl:41:31 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        checked
            .report
            .matches("the `requires` of `OnlyText`")
            .count(),
        4
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let called = called(&checked, &instance);
    assert!(
        called
            .iter()
            .any(|call| call == "add_(Box<U>, Box<U>) <str>"),
        "{called:?}"
    );
    assert!(
        called.iter().any(|call| call == "neg_(Box<U>) <str>"),
        "{called:?}"
    );
}

/// GEN-7 and TYPE-7: a graph instance checks the enum operand once it
/// knows the type, and keeps the declared enum on the resulting expression.
#[test]
fn graph_instances_check_enum_constructors_after_their_operands_settle() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn side<T>(const input: T) -> Side {\n",
        "    let chosen = if predicate(input) { 0 }\n",
        "    return Side(chosen)\n",
        "}\n",
        "fn incompatible<T>(const input: T) -> Side {\n",
        "    let chosen = if predicate(input) { true }\n",
        "    return Side(chosen)\n",
        "}\n",
        "fn accepted() -> Side => side(3)\n",
        "fn rejected() -> Side => incompatible(3)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:26 type/type.mismatch TYPE-7"],
        "{}",
        checked.report
    );

    let instance = instance_called_by(&checked, body(&checked, "accepted"));
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns its constructed enum");
    };
    let ExprKind::EnumFrom {
        module,
        declaration,
        value,
    } = &returned.kind
    else {
        panic!("expected a checked enum constructor");
    };
    assert_eq!(value.ty.to_string(), "i64");
    assert!(matches!(
        &returned.ty,
        hgl_analyser::Type::Named { name, module: owner, declaration: declared, .. }
            if name == "Side" && owner == module && declared == declaration
    ));
}

/// GEN-7 and ERR-15: a result that settles in a graph instance takes
/// its nullable form beside a literal null, in either operand order.
#[test]
fn graph_instances_read_results_for_null_comparisons() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn sample() -> result<i64, error> => err(error(message: \"failed\"))\n",
        "fn missing<T>(const input: T) -> bool {\n",
        "    let samples = if predicate(input) { [sample()] }\n",
        "    let chosen = samples[0]\n",
        "    return chosen == null\n",
        "}\n",
        "fn present<T>(const input: T) -> bool {\n",
        "    let samples = if predicate(input) { [sample()] }\n",
        "    let chosen = samples[0]\n",
        "    return (null) != chosen\n",
        "}\n",
        "fn equal() -> bool => missing(\"s\")\n",
        "fn unequal() -> bool => present(\"s\")\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, null_first) in [("equal", false), ("unequal", true)] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let Some(Stmt::Return {
            value: Some(returned),
            ..
        }) = instance.statements.last()
        else {
            panic!("the instance returns its comparison");
        };
        let ExprKind::Binary { left, right, .. } = &returned.kind else {
            panic!("the null comparison stays intrinsic");
        };
        let (null, result_read) = if null_first {
            (left, right)
        } else {
            (right, left)
        };
        assert!(matches!(
            null.kind,
            ExprKind::Literal(hgl_analyser::hir::Value::Null)
        ));
        assert!(matches!(result_read.kind, ExprKind::OrNull { .. }));
        assert_eq!(result_read.ty.to_string(), "i64?");
    }
}

/// GEN-12 and EXPR-5: when the first parameter's argument has not
/// settled, a later literal cannot fix the generic type ahead of it.
#[test]
fn graph_instances_bind_generics_in_declared_argument_order() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
const fn first<U>(a: U, b: U) -> U => a
const fn with_default<U, const fallback: U = 0>(a: U, b: U) -> U => a

fn through<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let copied = first(chosen, 0)
    let named = first(b: 0, a: chosen)
    let written = first<f64>(chosen, 0)
    let expected: f64 = first(chosen, 0)
    let defaulted = with_default(chosen, 0)
    return 0
}

fn opposite<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let rejected = first(0, chosen)
    return 0
}

fn fixed<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let rejected = first<i64>(chosen, 0)
    return 0
}

fn required_output<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 2.5 }
    let rejected: i64 = first(chosen, 0)
    return 0
}

fn admitted() -> i64 => through(1)
fn reversed() -> i64 => opposite(1)
fn explicitly_fixed() -> i64 => fixed(1)
fn output_fixed() -> i64 => required_output(1)"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:37:25 type/type.mismatch EXPR-5",
            "m.hgl:38:33 type/type.mismatch EXPR-5",
            "m.hgl:39:29 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report,
    );
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    let locals = ["copied", "named", "written", "expected", "defaulted"];
    let mut checked_locals = 0;
    for statement in &instance.statements {
        let Stmt::Declare {
            local,
            value: Some(value),
        } = statement
        else {
            continue;
        };
        let local = &instance.locals[*local];
        if !locals.contains(&local.name.as_str()) {
            continue;
        }
        assert_eq!(local.ty.to_string(), "f64", "{}", local.name);
        let ExprKind::Call {
            callee: Callee::Function { generics, .. },
            arguments,
            ..
        } = &value.kind
        else {
            panic!("{} calls a value helper", local.name);
        };
        assert!(
            matches!(&generics[0], Argument::Type(ty) if ty.to_string() == "f64"),
            "{}",
            local.name
        );
        let positions: Vec<_> = arguments.iter().map(|arg| arg.parameter).collect();
        let expected = if local.name == "named" {
            [Some(1), Some(0)]
        } else {
            [Some(0), Some(1)]
        };
        assert_eq!(positions, expected);
        let literal = arguments
            .iter()
            .find(|arg| arg.parameter == Some(1))
            .unwrap();
        assert_eq!(literal.value.ty.to_string(), "f64");
        if matches!(local.name.as_str(), "copied" | "named" | "defaulted") {
            assert!(matches!(literal.value.kind, ExprKind::Widen(_)));
        }
        if local.name == "defaulted" {
            assert!(matches!(&generics[1], Argument::Constant(constant)
                if matches!(constant.value, ConstantValue::Float(0.0))));
        }
        checked_locals += 1;
    }
    assert_eq!(checked_locals, locals.len());
}

/// GEN-2 and ERR-15: specialization preserves abstract widening and
/// the argument's nullable binding ahead of the result payload fallback.
#[test]
fn graph_argument_inference_preserves_widening_and_result_fallback() {
    let checked = module(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
abstract struct Base { count: i64 }
struct Child : Base {}
const fn as_base() -> Base => Child(count: 2)
const fn first<U>(a: U, b: U) -> U => a
const fn first_result<U>(a: U, b: U) -> result<U, error> => ok(a)
const fn fallback() -> f64? => null

fn wide<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { Child(count: 1) }
    let copied = first(chosen, as_base())
    return 0
}

fn nullable<T>(const input: T) -> bool {
    let chosen = if predicate(input) { 2.5 }
    let copied: f64? = first_result(chosen, fallback())
    return copied == null
}

fn widened() -> i64 => wide(1)
fn null_allowed() -> bool => nullable("s")"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let widened = instance_called_by(&checked, body(&checked, "widened"));
    let widened_calls = called(&checked, &widened);
    assert!(
        widened_calls
            .iter()
            .any(|call| call == "first(U, U) <Base>"),
        "{widened_calls:?}"
    );
    let nullable = instance_called_by(&checked, body(&checked, "null_allowed"));
    let nullable_calls = called(&checked, &nullable);
    assert!(
        nullable_calls
            .iter()
            .any(|call| call == "first_result(U, U) <f64?>"),
        "{nullable_calls:?}"
    );
}

/// TYPE-5, EXPR-9 and GEN-7: a settled generic sibling supplies the
/// types of empty collection literals in the other constructor fields.
#[test]
fn inferred_struct_fields_settle_empty_braced_collections() {
    let checked = module(
        r#"operator positive<T>(input:T) -> bool
impl const fn positive<T>(input:T) -> bool => true
impl fn positive(input:i64) -> bool { when { return input > 0 } }
enum Side { buy, sell }
struct Book<U> {
    first: U
    tags: set<U>
    entries: dict<str, U>
}
fn select_side<T>(const input:T) -> Side {
    let chosen = if positive(input) { Side.buy }
    let book = Book(first:chosen, tags:{,}, entries:{:})
    return book.first
}
test temporal { assert eval select_side(input:1) == [.buy] }
test constant { assert eval select_side(input:"x") == [.buy] }
"#,
    );
    // CTRL-13, TYPE-14: the temporal condition supplies Side. The
    // constant condition supplies Side?, which cannot be a set key.
    assert_eq!(
        checked.summary(),
        ["m.hgl:17:24 type/nullable.key TYPE-14"],
        "{}",
        checked.report
    );
}

/// GEN-7, FN-3: the ordinary branch result settles in the instance.
/// Its nullable mark belongs to the payload of the constant connection.
#[test]
fn a_settled_ordinary_value_decides_the_atomic_payload() {
    let sheet = include_str!("../../../../../docs/cheat-sheet/language.hgl");
    let (_, excerpt) = sheet
        .split_once("# begin nullable_payload")
        .expect("fixture start");
    let (source, _) = excerpt
        .split_once("# end nullable_payload")
        .expect("fixture end");
    let checked = module(source.trim());
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        common::call_generics_in_instances(&checked, "wide", "hold"),
        [["Child?"]]
    );
}
