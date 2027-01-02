//! What the analyser records on the typed program of each expression,
//! a connection or an ordinary value (FN-3), and of each call, whether
//! it is lifted (FN-6), for the stages after it. Each test cites its
//! rule.

use crate::common;

use common::{Checked, body, module};
use hgl_analyser::hir::{Body, Callee, ExprKind, ValueCategory, walk_statements};

/// No lines.
const NONE: [&str; 0] = [];

/// Each expression of `body`, an outer one before those it holds, as
/// its source text and what the analyser recorded of it: `connection`,
/// `value` or `unsettled`, and `lifted` after a call that is.
fn recorded(checked: &Checked, body: &Body) -> Vec<String> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |expression| {
        let text = checked
            .sources
            .file(expression.at.file)
            .slice(expression.at.span);
        let category = match expression.category {
            ValueCategory::Connection => "connection",
            ValueCategory::Value => "value",
            ValueCategory::Unsettled => "unsettled",
        };
        let lifted = if expression.is_lifted() {
            " lifted"
        } else {
            ""
        };
        found.push(format!("{text}: {category}{lifted}"));
    });
    found
}

/// The body of the instance that the first call of a function in the
/// body of `caller` asks for.
fn instance_called_by(checked: &Checked, caller: &str) -> Body {
    let mut call = None;
    walk_statements(&body(checked, caller).statements, &mut |expression| {
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    requirements,
                    ..
                },
            ..
        } = &expression.kind
        {
            call.get_or_insert((
                *module,
                *declaration,
                generics.clone(),
                requirements.clone(),
            ));
        }
    });
    let (module, declaration, generics, requirements) = call.expect("the caller calls a function");
    let (_, instance) = crate::common::instance(
        &checked.program,
        (module, declaration),
        &generics,
        &requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .expect("the function has a body");
    instance
}

/// FN-3: "There a temporal parameter, and the result of a temporal or
/// lifted call, is a connection: the argument of a call, the operand of
/// a symbol, a condition, a bound local, or what is returned." The
/// generics chapter: "Boolean forms `&&`, `||`, and `!` bind `and_`,
/// `or_`, and `not_` respectively", and FN-6: "A selected value helper,
/// a `const fn` or a value candidate of an operator, with temporal
/// arguments in composition is lifted ... All-scalar calls execute
/// directly". So `a && b` and `!a` of connections are connections, and
/// so is what a `const fn` given `!a` gives, which is lifted
/// (compiler issue 270).
#[test]
fn what_each_expression_of_a_graph_is_is_recorded() {
    let checked = module(concat!(
        "const fn neg(flag: bool) -> bool => flag\n",
        "fn both(a: bool, b: bool) -> bool => a && b\n",
        "fn negated(a: bool, const k: bool) -> bool => neg(!a) || neg(k)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        recorded(&checked, body(&checked, "both")),
        [
            "a && b: connection lifted",
            "a: connection",
            "b: connection"
        ]
    );
    assert_eq!(
        recorded(&checked, body(&checked, "negated")),
        [
            "neg(!a) || neg(k): connection lifted",
            "neg(!a): connection lifted",
            "!a: connection lifted",
            "a: connection",
            "neg(k): value",
            "k: value",
        ]
    );
}

/// EXPR-6: scalar Boolean forms inside graphs keep their first reading
/// when no flow facts change, including under explicit grouping.
#[test]
fn nested_scalar_boolean_forms_fit_the_reading_budget() {
    let expression = (0..20).fold("value".to_string(), |inside, _| {
        format!("({inside} || false)")
    });
    let checked = module(&format!(
        "fn nested(const value: bool) -> bool => {expression}\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-6: a nullable guard does not make a nested scalar operand
/// depend on it when that operand uses different bindings.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn nested_nullable_guards_fit_the_reading_budget() {
    // As below: the levels go past the default Rust test thread's stack.
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(|| {
            let parameters = (0..24)
                .map(|index| format!("const a{index}: i64?"))
                .collect::<Vec<_>>()
                .join(", ");
            for mixed in [false, true] {
                let expression = (0..24).rev().fold("true".to_string(), |inside, index| {
                    if mixed && index % 2 == 1 {
                        format!("(a{index} == null || {inside})")
                    } else {
                        format!("(a{index} != null && {inside})")
                    }
                });
                let checked = module(&format!(
                    "fn nested({parameters}) -> bool => {expression}\n"
                ));
                assert_eq!(checked.summary(), NONE, "{}", checked.report);
            }
        })
        .expect("the analysis thread starts")
        .join()
        .expect("nested guards check");
}

/// EXPR-6 and ERR-12: each nested level uses the binding its guard refines.
/// Probing the graph's categories must not recursively replay scalar flow.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn nested_scalar_guarded_reads_fit_the_reading_budget() {
    // Match the analyser stack used by `hgl`; these 24 levels contain
    // two connectives apiece, beyond the default Rust test thread's stack.
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(|| {
            let parameters = (0..24)
                .map(|index| format!("const a{index}: i64?"))
                .collect::<Vec<_>>()
                .join(", ");
            for shape in 0..3 {
                let mut expression = if shape == 1 {
                    (0..24)
                        .map(|index| format!("positive(a{index})"))
                        .collect::<Vec<_>>()
                        .join(" && ")
                } else {
                    "true".to_string()
                };
                for index in (0..24).rev() {
                    expression = match shape {
                        1 => format!("a{index} != null && ({expression})"),
                        2 if index % 2 == 1 => {
                            format!("a{index} == null || (positive(a{index}) && ({expression}))")
                        }
                        _ => format!("a{index} != null && (positive(a{index}) && ({expression}))"),
                    };
                }
                let checked = module(&format!(
                    "const fn positive(value: i64) -> bool => value > 0\n\
                     fn nested({parameters}) -> bool => {expression}\n"
                ));
                assert_eq!(checked.summary(), NONE, "{}", checked.report);
            }
        })
        .expect("the analysis thread starts")
        .join()
        .expect("nested guarded reads check");
}

/// FN-3, FN-6 and EXPR-6: an outer connection retains its category while a
/// scalar subtree refines its own binding; value code keeps short-circuit flow.
#[test]
fn scalar_guarded_subtrees_keep_their_flow_inside_temporal_logic() {
    let checked = module(concat!(
        "const fn positive(value: i64) -> bool => value > 0\n",
        "const fn as_value(value: i64?) -> bool => value != null && positive(value)\n",
        "fn as_scalar(const value: i64?) -> bool => value != null && positive(value)\n",
        "fn mixed(tick: bool, const value: i64?) -> bool => \
         tick && (value != null && positive(value))\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert!(recorded(&checked, body(&checked, "mixed"))[0].ends_with(": connection lifted"));
    assert!(recorded(&checked, body(&checked, "as_scalar"))[0].ends_with(": value"));
}

/// EXPR-6, ERR-3/12 and FN-6: a scalar negation keeps its operand's
/// category while an outer connective learns its short-circuit facts.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn negated_scalar_calls_keep_short_circuit_presence_facts() {
    for expression in [
        "a == null || !positive(a)",
        "a != null && !positive(a)",
        "a == null || !!positive(a)",
        "!(a != null && !positive(a))",
        "a == null || !(positive(a) && positive(a))",
    ] {
        for (phase, parameter) in [("const fn", "a: i64?"), ("fn", "const a: i64?")] {
            let checked = module(&format!(
                "const fn positive<T>(value: T) -> bool requires T in {{i64}} => value > 0\n\
                 {phase} guarded({parameter}) -> bool => {expression}\n"
            ));
            assert_eq!(checked.summary(), NONE, "{expression}: {}", checked.report);
            assert!(
                recorded(&checked, body(&checked, "guarded"))[0].ends_with(": value"),
                "{expression}: scalar arguments remain values"
            );
        }
        let checked = module(&format!(
            "const fn positive<T>(value: T) -> bool requires T in {{i64}} => value > 0\n\
             fn mixed(tick: bool, const a: i64?) -> bool => tick || ({expression})\n"
        ));
        assert_eq!(checked.summary(), NONE, "{expression}: {}", checked.report);
        assert!(recorded(&checked, body(&checked, "mixed"))[0].ends_with(": connection lifted"));
    }
}

/// ERR-12 and FN-3/6: scalar facts do not protect the wrong binding,
/// the wrong branch, an earlier read, or a separate temporal argument.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn negated_calls_still_require_their_own_presence_fact() {
    for (parameters, expression) in [
        ("const a: i64?", "a == null && !positive(a)"),
        ("const a: i64?", "a != null || !positive(a)"),
        ("const a: i64?", "!positive(a) || a == null"),
        ("const a: i64?, const b: i64?", "a == null || !positive(b)"),
        ("a: i64?", "a == null || !positive(a)"),
    ] {
        let checked = module(&format!(
            "const fn positive<T>(value: T) -> bool requires T in {{i64}} => value > 0\n\
             fn guarded({parameters}) -> bool => {expression}\n"
        ));
        assert!(
            checked.findings.iter().any(|finding| {
                finding.code == "constraint/requires.unmet" && finding.rule == "GEN-3"
            }),
            "{expression}: {}",
            checked.report
        );
    }
}

/// FN-6: a value helper "with temporal arguments in composition is
/// lifted ... All-scalar calls execute directly and invent no source
/// timing". A temporal function's call is the node or the graph itself,
/// and a hook calls value functions as a value function does (FN-3: "In
/// a hook a temporal parameter that is not `ref` (FN-16) is a value of
/// its declared type"), so neither is lifted. In a value function
/// nothing is a connection.
#[test]
fn which_calls_are_lifted_is_recorded() {
    let checked = module(concat!(
        "const fn scale(value: f64, factor: f64 = 2.0) -> f64 => value * factor\n",
        "fn scaled(value: f64) -> f64 => scale(value)\n",
        "fn fixed(const value: f64) -> f64 => scale(value)\n",
        "fn passed(value: f64) -> f64 => scaled(value)\n",
        "fn read(value: f64) -> f64 {\n",
        "    when { return scale(value) }\n",
        "}\n",
        "const fn twice(value: f64) -> f64 => scale(value)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let lines = |name: &str| recorded(&checked, body(&checked, name));
    assert_eq!(
        lines("scaled"),
        ["scale(value): connection lifted", "value: connection"]
    );
    assert_eq!(lines("fixed"), ["scale(value): value", "value: value"]);
    assert_eq!(
        lines("passed"),
        ["scaled(value): connection", "value: connection"]
    );
    assert_eq!(lines("read"), ["scale(value): value", "value: value"]);
    assert_eq!(lines("twice"), ["scale(value): value", "value: value"]);
}

/// GEN-16: an instance's body has "each operation the declaration
/// requires as the call of the candidate that answers it", and GEN-7:
/// in the generic body which candidate that is, a temporal or a value
/// one (GEN-5), is not known, so what `add_(k, k)` gives is not settled
/// there. The instance records it: core's value candidate of `add_` for
/// two `i64` given two ordinary values is called while the graph is
/// built, and given a connection is lifted (FN-6). EXPR-3:
/// "Initialization fixes a binding's value/connection category", so
/// `s` is an ordinary value in the instance.
#[test]
fn an_instance_records_what_its_candidates_give() {
    let checked = module(concat!(
        "fn total<T>(const k: T, x: T) -> T requires add_(T, T) -> T {\n",
        "    let s = add_(k, k)\n",
        "    return add_(s, x)\n",
        "}\n",
        "fn used(x: i64) -> i64 => total(2, x)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let generic = body(&checked, "total");
    assert_eq!(
        generic
            .locals
            .iter()
            .map(|local| local.category)
            .collect::<Vec<_>>(),
        [
            ValueCategory::Value,
            ValueCategory::Connection,
            ValueCategory::Unsettled
        ]
    );
    assert_eq!(
        recorded(&checked, generic),
        [
            "add_(k, k): unsettled",
            "k: value",
            "k: value",
            "add_(s, x): connection",
            "s: unsettled",
            "x: connection",
        ]
    );
    let instance = instance_called_by(&checked, "used");
    assert_eq!(instance.locals[2].category, ValueCategory::Value);
    assert_eq!(
        recorded(&checked, &instance),
        [
            "add_(k, k): value",
            "k: value",
            "k: value",
            "add_(s, x): connection lifted",
            "s: value",
            "x: connection",
        ]
    );
}

/// EXPR-3: "Initialization fixes a binding's value/connection
/// category", and a block's value is the one it ends in (CTRL-10). A
/// local that the value of another declares is settled first in the
/// instance, and the other with it: `s` is what `t` is, an ordinary
/// value once core's value candidate of `add_` answers the requirement.
#[test]
fn an_instance_settles_a_local_that_a_value_declares() {
    let checked = module(concat!(
        "fn total<T>(const k: T, x: T) -> T requires add_(T, T) -> T {\n",
        "    let s = {\n",
        "        let t = add_(k, k)\n",
        "        t\n",
        "    }\n",
        "    return add_(s, x)\n",
        "}\n",
        "fn used(x: i64) -> i64 => total(2, x)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let instance = instance_called_by(&checked, "used");
    let categories: Vec<(&str, ValueCategory)> = instance
        .locals
        .iter()
        .map(|local| (local.name.as_str(), local.category))
        .collect();
    assert_eq!(
        categories,
        [
            ("k", ValueCategory::Value),
            ("x", ValueCategory::Connection),
            ("t", ValueCategory::Value),
            ("s", ValueCategory::Value),
        ]
    );
    let calls: Vec<String> = recorded(&checked, &instance)
        .into_iter()
        .filter(|line| line.starts_with("add_"))
        .collect();
    assert_eq!(
        calls,
        ["add_(k, k): value", "add_(s, x): connection lifted"]
    );
}

/// EXPR-17, TYPE-10: the connection keeps the pass count for inference.
/// Ordinary entries take a fixed size only in a place that asks for it.
#[test]
fn ordinary_iterables_keep_values_and_size_connections() {
    let checked = module(concat!(
        "const fn fixed_items() -> list<i64, 2> => [10, 20]\n",
        "const S: set<i64> = {1, 2}\n",
        "const D: dict<str, i64> = {\"a\": 1, \"b\": 2}\n",
        "fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]\n",
        "fn shifted(offset: i64) -> i64 {\n",
        "    let plain = [for item in fixed_items(): item * 2]\n",
        "    let fixed: list<i64, 2> = [for item in S: item]\n",
        "    let shifted_entries = [for key, value in D: value + offset]\n",
        "    return first_fixed([for item in fixed_items(): item + offset])\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let graph = body(&checked, "shifted");
    let mut results = Vec::new();
    let mut sizes = Vec::new();
    walk_statements(&graph.statements, &mut |expr| match &expr.kind {
        ExprKind::ListComprehension { names, .. } => {
            for &name in names {
                assert_eq!(graph.locals[name].category, ValueCategory::Value);
            }
            results.push((expr.ty.to_string(), expr.category));
        }
        ExprKind::Call {
            callee: Callee::Function { generics, .. },
            ..
        } => {
            for argument in generics {
                if let hgl_analyser::Argument::Constant(size) = argument {
                    sizes.push(size.value.clone());
                }
            }
        }
        _ => {}
    });
    assert_eq!(
        results,
        [
            ("list<i64>".into(), ValueCategory::Value),
            ("list<i64, 2>".into(), ValueCategory::Value),
            ("list<i64, 2>".into(), ValueCategory::Connection),
            ("list<i64, 2>".into(), ValueCategory::Connection),
        ]
    );
    assert!(matches!(
        sizes.as_slice(),
        [hgl_analyser::ConstantValue::Int(2)]
    ));
}

/// GEN-8c.3, EXPR-17: a constant call supplies a fixed pass count.
#[test]
fn a_constant_collection_call_has_a_count() {
    let checked = module(concat!(
        "const fn items() -> list<i64> => [1, 2]\n",
        // FN-18, GEN-8c.3: named configuration leaves position zero free.
        "const fn configured{n: i64}() -> list<i64> => [n, 2]\n",
        "fn shifted(x: i64) -> list<i64, 2> => [for v in configured{n: 1}(): x + v]\n",
        "const fn mixed{both: bool = true}(x: i64) -> list<i64> =>\n",
        "    if both { [x, 2] } else { [x] }\n",
        "const SHORT: list<i64> = mixed{both: false}(1)\n",
        "const fn single() -> list<i64, 1> => [for v in SHORT: v]\n",
        "const fn defaulted() -> list<i64, 2> => [for v in mixed(x: 1): v]\n",
        "const L: list<i64> = items()\n",
        "const fn copy() -> list<i64, 2> => [for n in items(): n]\n",
        "const fn copied() -> list<i64, 2> => [for n in L: n]\n",
        "fn named(x: i64) -> list<i64, 2> => [for n in L: x + n]\n",
        "fn plus(x: i64) -> list<i64, 2> => [for n in items(): x + n]\n",
        "const fn some_keys(x: i64) -> set<i64> => {x, 3}\n",
        "fn over_keys(x: i64) -> list<i64, 2> => [for n in some_keys(1): x + n]\n",
        "const fn pairs() -> dict<str, i64> => {\"a\": 1, \"b\": 2}\n",
        "fn over_pairs(x: i64) -> list<i64, 2> => [for k, n in pairs(): x + n]\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-17, TYPE-10: over a `const` parameter of `list<T>`, `set<T>` or
/// `dict<K, V>`, or a nonconstant call that gives one, the count
/// is known only when the graph is built. The connected result is
/// `list<T>` with no size; ordinary entries give the ordinary `list<T>`.
/// A place that takes `list<T, N>` rejects with `type.mismatch` (#1637).
/// Over a connection of `list<T>` the loop rejects (CTRL-15).
#[test]
fn composition_loops_counted_when_built_give_unsized_lists() {
    let checked = module(concat!(
        "fn shifted_unsized(const xs: list<i64>, offset: i64) -> list<i64> =>\n",
        "    [for x in xs: x + offset]\n",
        "fn over_set(const xs: set<i64>, offset: i64) -> list<i64> => [for x in xs: x + offset]\n",
        "fn over_dict(const prices: dict<str, i64>, offset: i64) -> list<i64> =>\n",
        "    [for name, price in prices: price + offset]\n",
        "const fn items(x: i64) -> list<i64> => [x, 2]\n",
        "fn over_call(const n: i64, offset: i64) -> list<i64> => [for x in items(n): x + offset]\n",
        "fn ordinary(const xs: list<i64>) -> list<i64> => [for x in xs: x * 2]\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (function, category) in [
        ("shifted_unsized", ValueCategory::Connection),
        ("over_set", ValueCategory::Connection),
        ("over_dict", ValueCategory::Connection),
        ("over_call", ValueCategory::Connection),
        ("ordinary", ValueCategory::Value),
    ] {
        let graph = body(&checked, function);
        let mut results = Vec::new();
        walk_statements(&graph.statements, &mut |expr| {
            if let ExprKind::ListComprehension { names, .. } = &expr.kind {
                for &name in names {
                    assert_eq!(graph.locals[name].category, ValueCategory::Value);
                }
                results.push((expr.ty.to_string(), expr.category));
            }
        });
        assert_eq!(results, [("list<i64>".into(), category)], "{function}");
    }

    let rejected = module(concat!(
        "fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]\n",
        "fn argument(const xs: list<i64>, offset: i64) -> i64 =>\n",
        "    first_fixed([for x in xs: x + offset])\n",
        "fn sized(const xs: list<i64>, offset: i64) -> list<i64, 2> => [for x in xs: x + offset]\n",
        "fn growing_list(values: list<i64>) -> list<i64, 4> => [for item in values: item]\n",
    ));
    assert_eq!(
        rejected
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("[for x in xs: x + offset]", "type/type.mismatch"),
            ("[for x in xs: x + offset]", "type/type.mismatch"),
            ("values", "type/for.sequence"),
        ],
        "{}",
        rejected.report
    );
    assert!(
        rejected
            .report
            .contains("this is `list<i64>`, and the parameter `items` is `list<i64, N>`"),
        "{}",
        rejected.report
    );
    assert!(
        rejected
            .report
            .contains("this is `list<i64>`, and the function's result is `list<i64, 2>`"),
        "{}",
        rejected.report
    );
}

/// The comprehension results of an instance, as type and category.
fn comprehension_results(graph: &Body) -> Vec<(String, ValueCategory)> {
    let mut results = Vec::new();
    walk_statements(&graph.statements, &mut |expr| {
        if let ExprKind::ListComprehension { .. } = &expr.kind {
            results.push((expr.ty.to_string(), expr.category));
        }
    });
    results
}

/// EXPR-16, EXPR-17, GEN-8c (#2605): a range with a bound that is no
/// compile-time constant, a local or a `const` parameter among them, has a
/// count known only when the graph is built, so the loop gives `list<T>`.
/// A generic value parameter, module constant or call on constants keeps
/// the count. The tuple index also needs a constant in each pass (CTRL-16).
#[test]
fn composition_ranges_counted_when_built_give_unsized_lists() {
    let checked = module(concat!(
        "const fn two() -> i64 => 2\n",
        "const K: i64 = 2\n",
        "fn ladder(offset: i64, const n: i64) -> list<i64> => [for i in 0..<n: offset + i]\n",
        "fn lower(offset: i64, const n: i64) -> list<i64> => [for i in n..<9: offset + i]\n",
        "fn local(offset: i64) -> list<i64> {\n",
        "    let n = 3\n",
        "    return [for i in 0..<n: offset + i]\n",
        "}\n",
        "fn called(offset: i64) -> list<i64, 2> => [for i in 0..<two(): offset + i]\n",
        "const fn echo(n: i64) -> i64 => n\n",
        "fn dynamic(x: i64, const n: i64) -> list<i64> => [for i in 0..<echo(n): x + i]\n",
        "fn positions(p: tuple<i64, i64>) -> list<i64, 2> => [for i in 0..<two(): p[i]]\n",
        "fn ordinary(x: i64) -> i64 {\n",
        "    let n = 3\n",
        "    let _xs = [for i in 0..<n: i]\n",
        "    return x\n",
        "}\n",
        "fn nested(x: i64, const n: i64) -> i64 {\n",
        "    for i in 0..<n { let _row = [for j in 0..<i: x + j] }\n",
        "    return x\n",
        "}\n",
        "fn named(offset: i64) -> list<i64, 2> => [for i in 0..<K: offset + i]\n",
        "fn fitted<const N: i64>(offset: i64) -> list<i64, N> => [for i in 0..<N: offset + i]\n",
        "fn at_two(offset: i64) -> list<i64, 2> => fitted<2>(offset)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (function, ty, category) in [
        ("ladder", "list<i64>", ValueCategory::Connection),
        ("lower", "list<i64>", ValueCategory::Connection),
        ("local", "list<i64>", ValueCategory::Connection),
        ("called", "list<i64, 2>", ValueCategory::Connection),
        ("dynamic", "list<i64>", ValueCategory::Connection),
        ("ordinary", "list<i64>", ValueCategory::Value),
        ("nested", "list<i64>", ValueCategory::Connection),
        ("named", "list<i64, 2>", ValueCategory::Connection),
    ] {
        assert_eq!(
            comprehension_results(body(&checked, function)),
            [(ty.to_string(), category)],
            "{function}"
        );
    }
}

/// EXPR-16, EXPR-17, TYPE-10, CTRL-16 (#2605): a place that takes
/// `list<T, N>` rejects a range counted when the graph is built, whatever
/// the initializer of its bound. A connection is no bound (FN-3). The name
/// of a pass over a compile-time range is a constant, so a range that it
/// bounds has a known count in each pass (#1277).
#[test]
fn a_range_counted_when_built_has_no_size_and_an_ordinary_name() {
    let checked = module(concat!(
        "fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]\n",
        "fn argument(offset: i64) -> i64 {\n",
        "    let n = 3\n",
        "    return first_fixed([for i in 0..<n: i + offset])\n",
        "}\n",
        "fn sized(offset: i64, const n: i64) -> list<i64, 3> => [for i in 0..<n: offset + i]\n",
        "fn live(x: i64, n: i64) -> list<i64> => [for i in 0..<n: x + i]\n",
        "fn inner(x: i64) -> i64 {\n",
        "    for i in 0..<3 { let _row = [for j in 0..<i: x + j] }\n",
        "    return x\n",
        "}\n",
        "fn packed<...Ps, ...As>(const n: i64, f: const fn(...{Ps}) -> f64, args: ...{As for f}) -> f64 {\n",
        "    var out = 0.0\n",
        "    for i in 0..<n {\n",
        "        out = f(...{for key in arg_keys(Ps): if i == 0 { args[key] } else { 1.0 }})\n",
        "    }\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("[for i in 0..<n: i + offset]", "type/type.mismatch"),
            ("[for i in 0..<n: offset + i]", "type/type.mismatch"),
            ("n", "phase/connection.as_constant"),
            ("i == 0", "type/type.mismatch"),
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, EXPR-17, ERR-12: an iterable that awaits selection is counted
/// in the instance. A call that selects a value candidate gives a count
/// known only when the graph is built, so `list<T>`; a temporal candidate
/// gives a changing-list connection, which rejects (`for.sequence`).
/// A nullable iterable is read as its list, and a fixed result then
/// rejects the settled `list<T>` (TYPE-10, #1637).
#[test]
fn composition_loops_counted_when_built_settle_in_the_instance() {
    let checked = module(concat!(
        "operator items<T>(value: T) -> list<i64>\n",
        "impl const fn items<T>(value: T) -> list<i64> => [10, 20]\n",
        "impl fn items(value: i64) -> list<i64> {\n",
        "    when { return [value, value + 1] }\n",
        "}\n",
        "operator appears<T>(value: T) -> bool\n",
        "impl const fn appears<T>(value: T) -> bool => true\n",
        "impl fn appears(value: i64) -> bool {\n",
        "    when { return value > 0 }\n",
        "}\n",
        "fn selected<T>(const seed: T, offset: i64) -> list<i64> =>\n",
        "    [for x in items(seed): x + offset]\n",
        "fn ordinary_entries<T>(const seed: T) -> list<i64> => [for x in items(seed): x + 1]\n",
        "fn late<T>(const seed: T, const xs: list<i64>, offset: i64) -> list<i64> {\n",
        "    let shifted = [for x in (if appears(seed) { xs }): x + offset]\n",
        "    return shifted\n",
        "}\n",
        "fn late_sized<T>(const seed: T, const xs: list<i64>, offset: i64) -> list<i64, 2> {\n",
        "    let shifted = [for x in (if appears(seed) { xs }): x + offset]\n",
        "    return shifted\n",
        "}\n",
        "fn live<T>(seed: T, offset: i64) -> list<i64> => [for x in items(seed): x + offset]\n",
        "fn a(offset: i64) -> list<i64> => selected(seed: \"ordinary\", offset: offset)\n",
        "fn b() -> list<i64> => ordinary_entries(seed: \"ordinary\")\n",
        "fn c(const xs: list<i64>, offset: i64) -> list<i64> =>\n",
        "    late(seed: \"ordinary\", xs: xs, offset: offset)\n",
        "fn d(const xs: list<i64>, offset: i64) -> list<i64, 2> =>\n",
        "    late_sized(seed: \"ordinary\", xs: xs, offset: offset)\n",
        "fn e(seed: i64, offset: i64) -> list<i64> => live(seed: seed, offset: offset)\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("items(seed)", "type/for.sequence"),
            (
                "late_sized(seed: \"ordinary\", xs: xs, offset: offset)",
                "type/type.mismatch"
            ),
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("this is `list<i64>`, and the function's result is `list<i64, 2>`"),
        "{}",
        checked.report
    );
    for (caller, category) in [
        ("a", ValueCategory::Connection),
        ("b", ValueCategory::Value),
        ("c", ValueCategory::Connection),
    ] {
        assert_eq!(
            comprehension_results(&instance_called_by(&checked, caller)),
            [("list<i64>".to_string(), category)],
            "{caller}"
        );
    }
}

/// EXPR-17, CTRL-12: once a deferred collection settles in the instance,
/// the number of names must fit it: one over a list or a set, two over a
/// dictionary (`type.mismatch`). GEN-7 I3: a fixed result over an
/// iterable that awaits selection is fitted only in the instance, so a
/// temporal candidate reports `for.sequence` alone at the call and an
/// ordinary one `type.mismatch` (TYPE-10), returned directly or bound,
/// and with a connected entry, which settles the category but not the size.
#[test]
fn deferred_composition_loops_check_names_and_fit_in_the_instance() {
    let checked = module(concat!(
        "operator appears<T>(value: T) -> bool\n",
        "impl const fn appears<T>(value: T) -> bool => true\n",
        "impl fn appears(value: i64) -> bool {\n",
        "    when { return value > 0 }\n",
        "}\n",
        "operator items<T>(value: T) -> list<i64>\n",
        "impl const fn items<T>(value: T) -> list<i64> => [10, 20]\n",
        "impl fn items(value: i64) -> list<i64> {\n",
        "    when { return [value, value + 1] }\n",
        "}\n",
        "fn list_two<T>(const seed: T, const xs: list<i64>, o: i64) -> list<i64> =>\n",
        "    [for x, y in (if appears(seed) { xs }): o]\n",
        "fn set_two<T>(const seed: T, const xs: set<i64>, o: i64) -> list<i64> =>\n",
        "    [for x, y in (if appears(seed) { xs }): o]\n",
        "fn dict_one<T>(const seed: T, const xs: dict<str, i64>, o: i64) -> list<i64> =>\n",
        "    [for x in (if appears(seed) { xs }): o]\n",
        "fn list_one<T>(const seed: T, const xs: list<i64>, o: i64) -> list<i64> =>\n",
        "    [for x in (if appears(seed) { xs }): x + o]\n",
        "fn dict_two<T>(const seed: T, const xs: dict<str, i64>, o: i64) -> list<i64> =>\n",
        "    [for k, v in (if appears(seed) { xs }): v + o]\n",
        "fn direct<T>(const seed: T, o: i64) -> list<i64, 2> => [for x in items(seed): x + 1]\n",
        "fn bound<T>(const seed: T, o: i64) -> list<i64, 2> {\n",
        "    let got = [for x in items(seed): x + 1]\n",
        "    return got\n",
        "}\n",
        "fn connected<T>(const seed: T, o: i64) -> list<i64, 2> {\n",
        "    let got = [for x in items(seed): x + o]\n",
        "    return got\n",
        "}\n",
        "fn a(const xs: list<i64>, o: i64) -> list<i64> => list_two(seed: \"s\", xs: xs, o: o)\n",
        "fn b(const xs: set<i64>, o: i64) -> list<i64> => set_two(seed: \"s\", xs: xs, o: o)\n",
        "fn c(const xs: dict<str, i64>, o: i64) -> list<i64> => dict_one(seed: \"s\", xs: xs, o: o)\n",
        "fn d(const xs: list<i64>, o: i64) -> list<i64> => list_one(seed: \"s\", xs: xs, o: o)\n",
        "fn e(const xs: dict<str, i64>, o: i64) -> list<i64> => dict_two(seed: \"s\", xs: xs, o: o)\n",
        "fn f(o: i64) -> list<i64, 2> => direct(seed: 1, o: o)\n",
        "fn g(o: i64) -> list<i64, 2> => direct(seed: \"s\", o: o)\n",
        "fn h(o: i64) -> list<i64, 2> => bound(seed: 1, o: o)\n",
        "fn i(o: i64) -> list<i64, 2> => bound(seed: \"s\", o: o)\n",
        "fn j(o: i64) -> list<i64, 2> => connected(seed: 1, o: o)\n",
        "fn k(o: i64) -> list<i64, 2> => connected(seed: \"s\", o: o)\n",
    ));
    let found: Vec<_> = checked
        .findings
        .iter()
        .map(|f| (f.primary.as_str(), f.code.as_str(), f.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "list_two(seed: \"s\", xs: xs, o: o)",
                "type/type.mismatch",
                "this is `list<i64>`, and `for` with two names loops over a dictionary"
            ),
            (
                "set_two(seed: \"s\", xs: xs, o: o)",
                "type/type.mismatch",
                "this is `set<i64>`, and `for` with two names loops over a dictionary"
            ),
            (
                "dict_one(seed: \"s\", xs: xs, o: o)",
                "type/type.mismatch",
                "this is `dict<str, i64>`, and `for` with one name loops over a list or a set"
            ),
            (
                "direct(seed: 1, o: o)",
                "type/for.sequence",
                "this is a connection of `list<i64>`, whose members are not fixed where the \
                 graph is built, and a graph's loop is unrolled there"
            ),
            (
                "direct(seed: \"s\", o: o)",
                "type/type.mismatch",
                "this is `list<i64>`, and the expected list type is `list<i64, 2>`"
            ),
            (
                "bound(seed: 1, o: o)",
                "type/for.sequence",
                "this is a connection of `list<i64>`, whose members are not fixed where the \
                 graph is built, and a graph's loop is unrolled there"
            ),
            (
                "bound(seed: \"s\", o: o)",
                "type/type.mismatch",
                "this is `list<i64>`, and the function's result is `list<i64, 2>`"
            ),
            (
                "connected(seed: 1, o: o)",
                "type/for.sequence",
                "this is a connection of `list<i64>`, whose members are not fixed where the \
                 graph is built, and a graph's loop is unrolled there"
            ),
            (
                "connected(seed: \"s\", o: o)",
                "type/type.mismatch",
                "this is `list<i64>`, and the function's result is `list<i64, 2>`"
            ),
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 I6, EXPR-17: a generic list supplies its count even outside
/// a test's candidate scope. Its elements are ordinary in each instance.
#[test]
fn a_generic_collection_sizes_each_composition_loop_instance() {
    let checked = module(concat!(
        "fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]\n",
        "fn shifted<const xs: list<i64>>(offset: i64) -> i64 {\n",
        "    let items = [for item in xs: item + offset]\n",
        "    return first_fixed(items)\n",
        "}\n",
        "fn two(x: i64) -> i64 => shifted<[1, 2]>(x)\n",
        "fn three(x: i64) -> i64 => shifted<[1, 2, 3]>(x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (caller, ty) in [("two", "list<i64, 2>"), ("three", "list<i64, 3>")] {
        let graph = instance_called_by(&checked, caller);
        let local = |name: &str| {
            graph
                .locals
                .iter()
                .find(|local| local.name == name)
                .unwrap()
        };
        assert_eq!(local("item").category, ValueCategory::Value);
        assert_eq!(local("items").category, ValueCategory::Connection);
        assert_eq!(local("items").ty.to_string(), ty);
    }
}

/// EXPR-9, UNIT-13, EXPR-17: only known member and key identities
/// justify counting the written entries. A list keeps both positions. The
/// compiler gives no value to a call of more steps than a read may take.
#[test]
fn a_module_collection_counts_positions_or_distinct_keys() {
    let checked = module(
        r#"
const fn one<T>(x: T) -> T {
    var last = x
    for i in 0..<100_000 { last = x }
    return last
}
const fn k<T>(x: T) -> T => one(x)
const ONE: i64 = one(1)
const S: set<i64> = {one(1), 1}
const ALIAS: set<i64> = S
const INDIRECT: set<i64> = {ONE, 1}
const D: dict<str, i64> = {k("a"): 1, "a": 2}
const L: list<i64> = [one(1), 1]
const DISTINCT: set<i64> = {1, 2}
const KNOWN: set<i64> = DISTINCT
fn shifted(x: i64) -> list<i64, 2> => [for item in L: item + x]
fn known(x: i64) -> list<i64, 2> => [for item in KNOWN: item + x]
fn members(x: i64) -> list<i64, 2> => [for item in ALIAS: item + x]
fn indirect(x: i64) -> list<i64, 2> => [for item in INDIRECT: item + x]
fn pairs(x: i64) -> list<i64, 2> => [for key, item in D: item + x]
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("ALIAS", "type/list.size"),
            ("INDIRECT", "type/list.size"),
            ("D", "type/list.size")
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 I6, EXPR-17, TYPE-10: a generic argument held by name has
/// to supply the instance's count before it can meet a fixed destination.
#[test]
fn a_named_argument_cannot_defer_the_instances_size_check() {
    let checked = module(
        r#"
const D: dict<str, i64> = {"a": 1, "b": 2}
const fn make<T>(x: T) -> list<T> => [x, x]
const fn slow<T>(x: T) -> list<T> {
    var last = [x]
    for i in 0..<100_000 { last = [x, x] }
    return last
}
const L: list<i64> = make(10)
const S: list<i64> = slow(10)
fn pairs<const d: dict<str, i64>>(x: i64) -> list<i64, 2> => [for k, v in d: v + x]
fn triple<const d: dict<str, i64>>(x: i64) -> list<i64, 3> => [for k, v in d: v + x]
fn items<const xs: list<i64>>(x: i64) -> list<i64, 3> => [for v in xs: v + x]
fn fits(x: i64) -> list<i64, 2> => pairs<D>(x)
fn wrong(x: i64) -> list<i64, 3> => triple<D>(x)
fn computed(x: i64) -> list<i64, 3> => items<L>(x)
fn unknown(x: i64) -> list<i64, 3> => items<S>(x)
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("triple<D>(x)", "type/type.mismatch"),
            ("items<L>(x)", "type/type.mismatch"),
            ("items<S>(x)", "type/list.size")
        ],
        "{}",
        checked.report
    );
}

/// GEN-8c, EXPR-17: a runtime const parameter does not prove a
/// constant literal, including inside another collection or a generic.
/// Its count is known only when the graph is built, so the loop gives
/// `list<T>`, which the fixed result rejects (TYPE-10, #1637).
/// EXPR-9 distinguishes a block `{a}` from a singleton set `{a,}`.
#[test]
fn graph_build_values_do_not_supply_constant_pass_counts() {
    let checked = module(
        r#"
fn nested(const a: i64, x: i64) -> list<i64, 2> => [for v in [{a}, {2}]: x]
fn pairs(const a: i64, x: i64) -> list<i64, 2> => [for k, v in {"a": {a}, "b": {2}}: x]
fn sets(const a: i64, x: i64) -> list<i64, 2> => [for v in [{a,}, {2,}]: x]
fn values(const a: i64, x: i64) -> list<i64, 2> => [for k, v in {"a": {a,}, "b": {2,}}: x]
fn by_type<T>(const a: T, x: i64) -> list<i64, 2> {
    let items = [for item in [a, a]: x]
    return items
}
fn outer(const n: i64, x: i64) -> list<i64, 2> => by_type(n, x)
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("[for v in [{a}, {2}]: x]", "type/type.mismatch"),
            (
                r#"[for k, v in {"a": {a}, "b": {2}}: x]"#,
                "type/type.mismatch"
            ),
            ("[for v in [{a,}, {2,}]: x]", "type/type.mismatch"),
            (
                r#"[for k, v in {"a": {a,}, "b": {2,}}: x]"#,
                "type/type.mismatch"
            ),
            ("items", "type/type.mismatch")
        ],
        "{}",
        checked.report
    );
}

/// EXPR-17, EXPR-9, GEN-7 I6: a generic key can coincide with another
/// key only in some instances. TYPE-10 still checks each result size.
#[test]
fn composition_checks_literal_keys_in_the_instance_that_supplies_them() {
    let checked = module(
        r#"
fn f<const n: i64>(x: i64) -> list<i64, 2> => [for k, v in {n: 10, 20: 20}: v + x]
fn s<const n: i64>(x: i64) -> list<i64, 2> => [for v in {n + 1, 20}: v + x]
fn triple<const n: i64>(x: i64) -> list<i64, 3> => [for k, v in {n: 10, 20: 20}: v + x]
fn good(x: i64) -> list<i64, 2> => f<1>(x)
fn distinct(x: i64) -> list<i64, 2> => s<1>(x)
fn clash(x: i64) -> list<i64, 2> => f<20>(x)
fn repeated(x: i64) -> list<i64, 2> => s<19>(x)
fn wrong(x: i64) -> list<i64, 3> => triple<1>(x)
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("f<20>(x)", "type/dict.duplicate_key"),
            ("s<19>(x)", "type/set.duplicate_member"),
            ("triple<1>(x)", "type/type.mismatch")
        ],
        "{}",
        checked.report
    );
}

/// EXPR-17, GEN-8c: a generic key cannot make a literal with a key
/// known only when building the graph a compile-time constant: the loop
/// gives `list<T>`, which the fixed result rejects (TYPE-10, #1637).
#[test]
fn literal_members_and_keys_must_be_compile_time_constants() {
    let checked = module(
        r#"
fn mixed<const n: i64>(const a: i64, x: i64) -> list<i64, 2> => [for k, v in {n: 10, a: 20}: v + x]
fn runtime(const a: i64, x: i64) -> list<i64, 2> => [for i in {10, a}: i + x]
fn wrong(x: i64) -> list<i64, 3> => [for i in {10, 20}: i + x]
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| (f.primary.as_str(), f.code.as_str()))
            .collect::<Vec<_>>(),
        [
            ("[for k, v in {n: 10, a: 20}: v + x]", "type/type.mismatch"),
            ("[for i in {10, a}: i + x]", "type/type.mismatch"),
            ("[for i in {10, 20}: i + x]", "type/type.mismatch")
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("this is `list<i64>`, and the function's result is `list<i64, 2>`"),
        "{}",
        checked.report
    );
}

/// ERR-12, EXPR-6: a graph's test of a var does not refine the read
/// after an operand rebinds it. Lowering needs the contextual read.
#[test]
fn a_rebound_connection_keeps_its_nullable_read() {
    let checked = module(
        r#"fn step(c: i64, a: i64?, b: i64?) -> tuple<bool, i64?> {
    var x: i64? = a
    let fine = x != null && ({
        x = b
        c > 0
    }) && x > 3
    return (fine, x)
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let body = body(&checked, "step");
    let x = body
        .locals
        .iter()
        .position(|local| local.name == "x")
        .unwrap();
    let mut reads = 0;
    walk_statements(&body.statements, &mut |expr| {
        assert!(!matches!(expr.kind, ExprKind::Narrowed(id) if id == x));
        if let ExprKind::NullRead { value, .. } = &expr.kind
            && value.local_read() == Some(x)
        {
            assert!(value.is_connection());
            reads += 1;
        }
    });
    assert_eq!(reads, 1);
}
