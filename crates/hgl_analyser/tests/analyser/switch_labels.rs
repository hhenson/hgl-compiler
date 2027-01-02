//! The analyser against the rules on a `switch`'s labels: CTRL-6,
//! CTRL-12, CTRL-15 and UNIT-13. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{check, check_broken, module};
use hgl_analyser::hir::{ExprKind, Stmt};
use hgl_analyser::{Binding, LocalKind};
use hgl_diagnostics::Location;
use hgl_source::Span;

/// No lines.
const NONE: [&str; 0] = [];

/// UNIT-10: the return in a case recovered after a missing colon still
/// resolves its name to the enclosing function's parameter.
#[test]
fn missing_case_colon_preserves_parameter_resolution() {
    let text = concat!(
        "module m\n",
        "const fn pick(arg: i64) -> i64 {\n",
        "    switch 1 {\n",
        "        case 1\n",
        "            return arg\n",
        "        default: return 0\n",
        "    }\n",
        "}\n",
    );
    let checked = check_broken(&[("m.hgl", text)]);
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    let module = checked.program.module("m").expect("module m exists");
    let returned = text.rfind("arg").unwrap() as u32;
    let parameter = text.find("arg:").unwrap() as u32;
    let used = module
        .uses
        .iter()
        .find(|used| used.at.span == Span::new(returned, returned + 3))
        .expect("the returned parameter is resolved at its use");
    assert_eq!(used.name, "arg");
    assert_eq!(
        used.binding,
        Binding::Local {
            at: Location::new(used.at.file, Span::new(parameter, parameter + 3)),
            kind: LocalKind::Parameter,
        }
    );
}

/// CTRL-6, LEX-10: a later arm still owns its return after a missing colon.
#[test]
fn missing_second_colon_keeps_the_arms_separate() {
    let text = concat!(
        "module m\n",
        "const fn f(x: i64) -> i64 {\n",
        "    switch x { case 1: return 1\n",
        "        case 2\n",
        "        return 2 }\n",
        "    return 0\n",
        "}\n",
    );
    let checked = check_broken(&[("m.hgl", text)]);
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    let Stmt::Switch { cases, .. } = &common::body(&checked, "f").statements[0] else {
        panic!("expected the switch");
    };
    assert_eq!(cases.len(), 2);
    for case in cases {
        assert!(matches!(case.body.as_slice(), [Stmt::Return { .. }]));
    }
}

/// LEX-7: 2^63 is out of range without a direct unary minus, including
/// in a return recovered after a missing case colon.
#[test]
fn missing_case_colon_preserves_integer_range_check() {
    let checked = check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn pick() -> i64 {\n",
            "    switch 1 {\n",
            "        case 1\n",
            "            return 9223372036854775808\n",
            "        default: return 0\n",
            "    }\n",
            "}\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    let finding = checked
        .findings
        .iter()
        .find(|finding| finding.code == "parse/number.integer_range")
        .expect("the recovered literal is checked");
    assert_eq!(finding.rule, "LEX-7");
    assert_eq!(finding.at, "m.hgl:5:20");
    assert_eq!(finding.primary, "9223372036854775808");
}

/// CTRL-6: "Switch labels are typed source constants, compared by
/// resolved value. Duplicate values reject, including differently
/// spelled equal enum members." UNIT-13: "The constant has that one
/// value wherever it is read". A constant, of this module or another,
/// is its value, and so is a constant expression of integers.
#[test]
fn labels_are_compared_by_their_values() {
    let checked = check(&[
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use n::{FIVE}\n",
                "enum Side { buy, sell }\n",
                "const ONE: i64 = 1\n",
                "const TWO: i64 = ONE + 1\n",
                "const BUY: Side = Side.buy\n",
                "const ALSO_BUY: Side = BUY\n",
                "const fn by_constant(route: i64) -> i64 {\n",
                "    switch route {\n",
                "        case ONE: return 10\n",
                "        case 1: return 100\n",
                "        default: return 0\n",
                "    }\n",
                "}\n",
                "fn in_a_graph(route: i64, a: i64) -> i64 {\n",
                "    switch route {\n",
                "        case TWO: return a\n",
                "        case 1 + 1: return a * 2\n",
                "        default: return a\n",
                "    }\n",
                "}\n",
                "const fn by_member(side: Side) -> i64 {\n",
                "    switch side {\n",
                "        case ALSO_BUY: return 10\n",
                "        case .buy: return 100\n",
                "        default: return 0\n",
                "    }\n",
                "}\n",
                "const fn imported(route: i64) -> i64 {\n",
                "    switch route {\n",
                "        case FIVE: return 1\n",
                "        case 5: return 2\n",
                "        default: return 0\n",
                "    }\n",
                "}\n",
                "const fn apart(route: i64) -> i64 {\n",
                "    switch route {\n",
                "        case ONE: return 1\n",
                "        case TWO: return 2\n",
                "        case -1: return 3\n",
                "        default: return 0\n",
                "    }\n",
                "}\n",
            ),
        ),
        ("n.hgl", "module n\nexport const FIVE: i64 = 5\n"),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:18:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:25:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:32:14 type/switch.duplicate_label CTRL-6",
        ]
    );
}

/// CTRL-6: "Enum coverage can establish exhaustiveness", and CTRL-11:
/// a `switch` that covers its enum leaves no value out. A constant that
/// names a member covers it, so the function reaches no end with no
/// value.
#[test]
fn a_constant_label_covers_its_member() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const BUY: Side = Side.buy\n",
        "const fn quoted(side: Side) -> str {\n",
        "    switch side {\n",
        "        case BUY: return \"bid\"\n",
        "        case .sell: return \"ask\"\n",
        "    }\n",
        "}\n",
        "fn routed(side: Side, a: i64, b: i64) -> i64 {\n",
        "    switch side {\n",
        "        case BUY: return a\n",
        "        case .sell: return b\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// UNIT-13: a constant is "a compile-time constant where a generic value
/// argument (GEN-8) or a `switch` label (CTRL-12) requires one", and
/// GEN-8 says what one is: "a literal, an enum member however it is
/// written (TYPE-7) ... a constant (UNIT-13), a generic value parameter
/// in scope, or a constant expression of those. Any other rejects." A
/// `let`, a `const` parameter and a call are none; a connection is
/// `connection.as_constant` (FN-3).
#[test]
fn a_label_is_a_compile_time_constant() {
    let checked = module(concat!(
        "const fn doubled(value: i64) -> i64 => value * 2\n",
        "const fn by_let(route: i64) -> i64 {\n",
        "    let n = 1\n",
        "    switch route {\n",
        "        case n: return 1\n",
        "        default: return 0\n",
        "    }\n",
        "}\n",
        "fn by_parameter(route: i64, const n: i64) -> i64 {\n",
        "    switch route {\n",
        "        case n: return route\n",
        "        default: return route\n",
        "    }\n",
        "}\n",
        "const fn by_call(route: i64) -> i64 {\n",
        "    switch route {\n",
        "        case doubled(1): return 1\n",
        "        default: return 0\n",
        "    }\n",
        "}\n",
        "fn by_connection(route: i64, other: i64) -> i64 {\n",
        "    switch route {\n",
        "        case other: return route\n",
        "        default: return route\n",
        "    }\n",
        "}\n",
        "const fn by_generic<const k: i64>(route: i64) -> i64 {\n",
        "    switch route {\n",
        "        case k: return 1\n",
        "        case k + 1: return 2\n",
        "        case -1: return 3\n",
        "        default: return 0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:14 type/switch.label_constant CTRL-12",
            "m.hgl:12:14 type/switch.label_constant CTRL-12",
            "m.hgl:18:14 type/switch.label_constant CTRL-12",
            "m.hgl:24:14 phase/connection.as_constant FN-3",
        ]
    );
}

/// UNIT-13: "The constant has that one value wherever it is read". A
/// constant named many times over, each doubling the one before, is
/// read once each: checking it takes no time to speak of.
#[test]
fn a_constant_named_many_times_is_read_once() {
    let mut text = String::from("const C0: i64 = 1\n");
    for level in 1..=40 {
        text.push_str(&format!(
            "const C{level}: i64 = C{} + C{}\n",
            level - 1,
            level - 1
        ));
    }
    text.push_str(concat!(
        "const fn deep(route: i64) -> i64 {\n",
        "    switch route {\n",
        "        case C40: return 1\n",
        "        case 1099511627776: return 2\n",
        "        default: return 0\n",
        "    }\n",
        "}\n",
    ));
    let checked = module(&text);
    assert_eq!(
        checked.summary(),
        ["m.hgl:46:14 type/switch.duplicate_label CTRL-6"]
    );
}

/// CTRL-6, CTRL-12 and GEN-13 in a graph: the same switch, in a
/// function an `eval` over a connection makes temporal, rejects at that
/// call (GEN-7p; issue 982).
#[test]
fn an_instance_value_argument_repeating_a_graph_label_rejects() {
    let checked = module(concat!(
        "fn pick<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case Key: return choice + 1\n",
        "        case 1: return choice + 2\n",
        "        default: return choice + 3\n",
        "    }\n",
        "}\n",
        "test made { eval pick<1>([1]) }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:13 type/switch.duplicate_label CTRL-6"]
    );
}

/// CTRL-6: a generic value argument that keeps the two labels distinct
/// accepts, in a value function and in a graph (issue 982).
#[test]
fn an_instance_value_argument_that_keeps_labels_distinct_passes() {
    let checked = module(concat!(
        "const fn pick<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case Key: return 10\n",
        "        case 1: return 20\n",
        "        default: return 30\n",
        "    }\n",
        "}\n",
        "fn routed<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case Key: return choice + 1\n",
        "        case 1: return choice + 2\n",
        "        default: return choice + 3\n",
        "    }\n",
        "}\n",
        "test made { assert pick<0>(1) == 20 }\n",
        "test routed { eval routed<0>([1]) }\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// CTRL-6, CTRL-12 and GEN-13: a generic value parameter of an enum,
/// given a member, repeats another spelling of that member in the
/// instance (issue 982).
#[test]
fn an_instance_enum_argument_repeating_a_label_rejects() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn pick<const Key: Side>(choice: Side) -> i64 {\n",
        "    switch choice {\n",
        "        case Key: return 10\n",
        "        case Side.buy: return 20\n",
        "        case .sell: return 30\n",
        "    }\n",
        "}\n",
        "test made { assert pick<Side.buy>(Side.buy) == 10 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:20 type/switch.duplicate_label CTRL-6"]
    );
}

/// CTRL-6 and GEN-13: a generic value argument forwarded to a
/// declaration whose label names it is judged in the instance the
/// forwarding call makes (issue 982).
#[test]
fn a_forwarded_value_argument_repeating_a_label_rejects() {
    let checked = module(concat!(
        "const fn pick<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case Key: return 10\n",
        "        case 1: return 20\n",
        "        default: return 30\n",
        "    }\n",
        "}\n",
        "const fn relay<const N: i64>(choice: i64) -> i64 => pick<N>(choice)\n",
        "test made { assert relay<1>(1) == 10 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:20 type/switch.duplicate_label CTRL-6"]
    );
}

/// CTRL-6, GEN-8 and GEN-13: a label that is a constant expression of
/// a generic value parameter is judged by the value the instance
/// gives the parameter (issue 982), and a value that keeps it
/// distinct accepts.
#[test]
fn an_instance_argument_repeating_a_constant_expression_label_rejects() {
    let checked = module(concat!(
        "const fn pick<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case Key + 1: return 10\n",
        "        case 2: return 20\n",
        "        default: return 30\n",
        "    }\n",
        "}\n",
        "test made { assert pick<1>(1) == 10 }\n",
        "test kept { assert pick<0>(1) == 20 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:20 type/switch.duplicate_label CTRL-6"]
    );
}

/// CTRL-6, GEN-7p: one instance made through two paths reports its
/// repeated labels once at each outer call (issue 982, #1355).
#[test]
fn one_instance_made_through_two_paths_reports_at_each_call() {
    let checked = module(concat!(
        "const fn pick<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case Key: return 10\n",
        "        case 1: return 20\n",
        "        default: return 30\n",
        "    }\n",
        "}\n",
        "const fn relay<const N: i64>(choice: i64) -> i64 => pick<N>(choice)\n",
        "test made { assert pick<1>(1) == 10 }\n",
        "test relayed { assert relay<1>(1) == 10 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:20 type/switch.duplicate_label CTRL-6",
            "m.hgl:11:23 type/switch.duplicate_label CTRL-6",
        ]
    );
}

/// CTRL-6, GEN-7p, condition 3, ERR-9 (#5809): one outer call that leads to
/// the same repeated label by two routes is told of it once, with both: two
/// instances, one instance, and one that a longer route reaches later. A
/// recursion is no route of its own.
#[test]
fn a_repeated_label_reached_by_two_routes_is_reported_once() {
    let sink = |generics: &str| {
        format!(
            "const fn sink<{generics}>(x: i64) -> i64 {{\nswitch x {{\ncase K: return 1\n\
             case 0: return 2\ndefault: return 3\n}}\n}}\n"
        )
    };
    let wrapper =
        |name: &str, body: &str| format!("const fn {name}<const K: i64>(x: i64) -> i64 {body}\n");
    let two_instances =
        sink("const K: i64, U") + &wrapper("both", "=> sink<K, i64>(x) + sink<K, str>(x)");
    let left = sink("const K: i64") + &wrapper("left", "=> sink<K>(x)");
    let right = wrapper("right", "=> sink<K>(x)");
    let one_instance = format!("{left}{right}") + &wrapper("both", "=> left<K>(x) + right<K>(x)");
    let longer = format!("{left}{right}")
        + &wrapper("far", "=> right<K>(x)")
        + &wrapper("both", "=> left<K>(x) + far<K>(x)");
    let recursion = sink("const K: i64")
        + &wrapper(
            "both",
            "{\nif x > 0 { return both<K>(x - 1) }\nreturn sink<K>(x)\n}",
        );
    for (source, named) in [
        (
            two_instances,
            vec![("both<0>", 1), ("sink<0, i64>", 1), ("sink<0, str>", 1)],
        ),
        (
            one_instance,
            vec![
                ("both<0>", 1),
                ("left<0>", 1),
                ("right<0>", 1),
                ("sink<0>", 2),
            ],
        ),
        (
            longer,
            vec![
                ("both<0>", 1),
                ("left<0>", 1),
                ("far<0>", 1),
                ("right<0>", 1),
                ("sink<0>", 2),
            ],
        ),
        (recursion, vec![("both<0>", 1), ("sink<0>", 1)]),
    ] {
        let checked = module(&format!(
            "{source}const fn user(x: i64) -> i64 => both<0>(x)\n"
        ));
        let found: Vec<_> = (checked.findings.iter())
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(
            found,
            [("type/switch.duplicate_label", "both<0>(x)")],
            "{}",
            checked.report
        );
        for (instance, calls) in named {
            let made = format!("this call makes the instance `{instance}`");
            assert_eq!(
                checked.report.matches(&made).count(),
                calls,
                "{instance}: {}",
                checked.report
            );
        }
    }
}

/// CTRL-6, GEN-7p, ERR-9 (#5809): two instances under one outer call reject
/// the same written label, each for another earlier one. It is one error, which
/// names both earlier labels and both instances.
#[test]
fn a_label_that_repeats_another_in_each_instance_is_reported_once() {
    let checked = module(concat!(
        "const fn sink<const K: i64, const J: i64>(x: i64) -> i64 {\n",
        "    switch x {\n",
        "        case K: return 1\n",
        "        case J: return 2\n",
        "        case 0: return 3\n",
        "        default: return 4\n",
        "    }\n",
        "}\n",
        "const fn both<const K: i64, const J: i64>(x: i64) -> i64 => sink<K, J>(x) + sink<J, K>(x)\n",
        "const fn user(x: i64) -> i64 => both<0, 1>(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:33 type/switch.duplicate_label CTRL-6"],
        "{}",
        checked.report
    );
    let related = &checked.findings[0].related;
    for (message, count) in [
        ("first here", 2),
        ("this call makes the instance `sink<0, 1>`", 1),
        ("this call makes the instance `sink<1, 0>`", 1),
    ] {
        let found = related.iter().filter(|label| label.message == message);
        assert_eq!(found.count(), count, "{message}: {}", checked.report);
    }
}

/// CTRL-6, FN-20: an `expect` line each instance reads again does not
/// make the body read again: the repeated label is still reported once at
/// each of the two calls that make the instance (#1919, #1355).
#[test]
fn a_line_read_in_the_instance_leaves_the_labels_reported_once() {
    let checked = module(concat!(
        "const fn pick<T, const Key: i64>(choice: i64, x: T) -> i64\n",
        "    requires eq_(T, T) -> bool\n",
        "    expect x == x raises \"numeric.out_of_range\"\n",
        "{\n",
        "    switch choice {\n",
        "        case Key: return 10\n",
        "        case 1: return 20\n",
        "        default: return 30\n",
        "    }\n",
        "}\n",
        "test made {\n",
        "    assert pick<i64, 1>(1, 5) == 10\n",
        "    assert pick<i64, 1>(1, 5) == 10\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:12 type/switch.duplicate_label CTRL-6",
            "m.hgl:14:12 type/switch.duplicate_label CTRL-6",
        ]
    );
}

/// A generic label (CTRL-12) takes the call's value (GEN-13). If it
/// repeats another label, the check reports CTRL-6 once (#982) at the
/// call, with the repeated label as a note (GEN-7p, #1355).
/// Monomorphisation for a target reuses the instance without reporting
/// the fault again (GEN-7, #1040).
#[test]
fn an_instance_fault_is_not_reported_again_for_a_target() {
    let checked = module(concat!(
        "const fn pick<const Key: i64>(choice: i64) -> i64 {
",
        "    switch choice {
",
        "        case Key: return 10
",
        "        case 1: return 20
",
        "        default: return 30
",
        "    }
",
        "}
",
        "test made { assert pick<1>(1) == 10 }
",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:20 type/switch.duplicate_label CTRL-6"]
    );
    let limits = hgl_analyser::CallableLimits {
        size: 200_000,
        total: 2_000_000,
        depth: 512,
        growth: 64,
    };
    let mut emitted = hgl_diagnostics::Diagnostics::new();
    let made = hgl_analyser::monomorphise(&checked.program, limits, &mut emitted);
    assert!(emitted.is_empty(), "{emitted:?}");
    let instance = made
        .instances()
        .iter()
        .find(|made| {
            checked.program.modules[made.key.declaration.0].declarations[made.key.declaration.1]
                .name
                == "pick"
        })
        .expect("the test makes pick<1>");
    assert!(checked.program.instances().analysed(instance.id));
    assert_eq!(
        checked.program.instance(instance.id).state(),
        hgl_analyser::InstanceState::Rejected
    );
}

/// CTRL-6, GEN-8, GEN-13 and UNIT-13: a label that combines a module
/// constant with a generic value parameter is judged by the value the
/// instance gives the parameter, and a value that keeps it distinct
/// accepts (issue 982).
#[test]
fn an_instance_argument_repeating_a_module_constant_expression_label_rejects() {
    let checked = module(concat!(
        "const ONE: i64 = 1\n",
        "const TWO: i64 = ONE + 1\n",
        "const fn pick<const Key: i64>(choice: i64) -> i64 {\n",
        "    switch choice {\n",
        "        case TWO + Key: return 10\n",
        "        case 3: return 20\n",
        "        default: return 30\n",
        "    }\n",
        "}\n",
        "test made { assert pick<1>(1) == 10 }\n",
        "test kept { assert pick<0>(1) == 20 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:20 type/switch.duplicate_label CTRL-6"]
    );
}

/// CTRL-6, CTRL-12: a missing label stays unread. The first statement
/// supplies the recovery site, even when it contains a literal.
#[test]
fn a_missing_label_does_not_type_the_first_statement() {
    for value in ["1", "\"bad\""] {
        let text = format!(
            concat!(
                "module m\n",
                "const fn f(s: i64) -> i64 {{\n",
                "    var x: i64\n",
                "    switch s {{\n",
                "        case:\n",
                "            {}\n",
                "        default:\n",
                "            x = 2\n",
                "    }}\n",
                "    return x\n",
                "}}\n",
            ),
            value,
        );
        let checked = check_broken(&[("m.hgl", &text)]);
        assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
        assert_eq!(
            checked.summary(),
            ["m.hgl:6:13 type/switch.label_constant CTRL-12"]
        );

        let Stmt::Switch { cases, .. } = &common::body(&checked, "f").statements[1] else {
            panic!("expected the switch");
        };
        assert!(matches!(cases[0].label.kind, ExprKind::Unread));
    }
}
