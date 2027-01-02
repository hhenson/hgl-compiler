//! A `switch` of a generic body whose coverage only an instance knows
//! (CTRL-6, GEN-7): what it says of the returns (FN-7, CTRL-14) and of the
//! assignments (CTRL-11) after it. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::module;

/// No lines.
const NONE: [&str; 0] = [];

/// An operator whose result is a `bool` in one instance and a connection in
/// another, so an `if` of it with no `else` settles in the instance.
const PREDICATE: &str = concat!(
    "operator predicate<T>(input: T) -> bool\n",
    "impl const fn predicate<T>(input: T) -> bool => true\n",
    "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
);

/// CTRL-6, FN-7: labels that name a generic value parameter complete a value
/// function's returns, as they complete a graph's (#3060).
#[test]
fn a_value_function_returns_through_generic_labels() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn pick<const Key: bool>(b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case Key: return x\n        case !Key: return -x\n    }\n",
        "}\n",
        "const fn side<const A: Side>(s: Side, x: i64) -> i64 {\n",
        "    switch s {\n        case A: return x\n        case .sell: return -x\n    }\n",
        "}\n",
        "const fn forward<const Key: bool>(b: bool) -> i64 => pick<Key>(b, 1)\n",
        "test t {\n",
        "    assert pick<true>(true, 5) == 5\n",
        "    assert pick<false>(true, 5) == -5\n",
        "    assert side<Side.buy>(Side.buy, 5) == 5\n",
        "    assert forward<true>(true) == 1\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-3, CTRL-6, GEN-7 I8: only a reachable default needs its own guard.
#[test]
fn generic_labels_can_make_an_unguarded_default_unreachable() {
    let price = |second: &str| {
        format!(
            "const fn price<const Key: bool>(b: bool, q: result<i64, str>) -> i64 {{\n\
                 switch b {{\n\
                     case Key: if is_err(q) {{ return 0 }}\n\
                     {second}\n\
                     default: {{}}\n\
                 }}\n\
                 return q.value\n\
             }}\n"
        )
    };
    let mut both = price("case !Key: if is_err(q) { return 1 }");
    both.push_str("const fn first() -> i64 => price<true>(true, ok(5))\n");
    both.push_str("const fn second() -> i64 => price<false>(true, ok(5))\n");
    let checked = module(&both);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let partial = module(&price(""));
    let summary = partial.summary();
    assert!(
        summary.len() == 1 && summary[0].ends_with("type/result.required_variant ERR-3"),
        "{}",
        partial.report
    );
}

/// CTRL-6, GEN-7: an arm that returns for good takes no part in the type of
/// an `if` (CTRL-10), and what follows such a `switch` is not reached.
#[test]
fn a_generic_switch_that_returns_ends_its_path() {
    let checked = module(concat!(
        "const fn value<const Key: bool>(c: bool, b: bool) -> i64 {\n",
        "    let a = if c { 5 } else {\n",
        "        switch b {\n            case Key: return 1\n            case !Key: return 2\n        }\n",
        "    }\n",
        "    return a\n",
        "}\n",
        "fn graph<const Key: bool>(const c: bool, const b: bool, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    if c {\n",
        "        switch b {\n            case Key: return x\n            case !Key: return -x\n        }\n",
        "    } else { y = x }\n",
        "    return y\n",
        "}\n",
        "const fn called() -> i64 => value<true>(true, false)\n",
        "fn wired(x: i64) -> i64 => graph<false>(true, false, x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// CTRL-11, CTRL-14: such labels leave no value out for an assignment, in a
/// value function, a graph and a hook.
#[test]
fn generic_labels_assign_in_every_kind_of_body() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn value<const Key: bool>(b: bool, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case Key: y = x\n        case !Key: y = -x\n    }\n",
        "    return y\n",
        "}\n",
        "fn graph<const Key: bool>(const b: bool, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case Key: y = x\n        case !Key: y = -x\n    }\n",
        "    return y\n",
        "}\n",
        "fn live<const Key: bool>(b: bool, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case Key: y = x\n        case !Key: y = -x\n    }\n",
        "    return y\n",
        "}\n",
        "fn hook<const Key: bool>(b: bool, x: i64) -> i64 {\n",
        "    when {\n",
        "        var y: i64\n",
        "        switch b {\n            case Key: y = x\n            case !Key: y = -x\n        }\n",
        "        return y\n",
        "    }\n",
        "}\n",
        "fn sides<const A: Side, const B: Side>(const s: Side, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    switch s {\n        case A: y = x\n        case B: return -x\n    }\n",
        "    return y\n",
        "}\n",
        "const fn use_value() -> i64 => value<true>(true, 1)\n",
        "fn use_graph(x: i64) -> i64 => graph<true>(true, x)\n",
        "fn use_live(b: bool, x: i64) -> i64 => live<false>(b, x)\n",
        "fn use_hook(b: bool, x: i64) -> i64 => hook<true>(b, x)\n",
        "fn use_sides(x: i64) -> i64 => sides<Side.buy, Side.sell>(Side.buy, x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// CTRL-6, CTRL-14: the cases of an outer `switch` that leaves no value out
/// carry what an inner one completes.
#[test]
fn an_outer_switch_carries_an_inner_generic_switch() {
    let checked = module(concat!(
        "fn nested<const Key: bool>(const flag: bool, const b: bool, x: i64) -> i64 {\n",
        "    switch flag {\n",
        "        case true: {\n",
        "            switch b {\n                case Key: return x\n                case !Key: return -x\n            }\n",
        "        }\n",
        "        case false: return 0\n",
        // CTRL-6: the unreachable default contributes no pending tail.
        "        default: {}\n",
        "    }\n",
        "}\n",
        "const fn value<const Key: bool>(flag: bool, b: bool) -> i64 {\n",
        "    switch flag {\n",
        "        case Key: switch b {\n            case Key: return 1\n            case !Key: return 2\n        }\n",
        "        case !Key: return 0\n",
        "    }\n",
        "}\n",
        "fn wired(x: i64) -> i64 => nested<true>(true, false, x)\n",
        "const fn called() -> i64 => value<true>(true, false)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7, I3: a `switch` whose selector's type an instance settles assigns
/// and returns there, inside another `switch` too (#2962).
#[test]
fn a_deferred_selector_assigns_and_returns_through_an_outer_switch() {
    let checked = module(&format!(
        "{PREDICATE}{}",
        concat!(
            "fn assigned<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { true }\n",
            "    var y: i64\n",
            "    switch side {\n        case true: y = x\n        case false: y = -x\n    }\n",
            "    return y\n",
            "}\n",
            "fn nested<T>(const input: T, const mode: i64, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { true }\n",
            "    switch mode {\n",
            "        case 0:\n",
            "            switch side {\n                case true: return x\n                case false: return -x\n            }\n",
            "        default: return x\n",
            "    }\n",
            "}\n",
            "fn direct<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { true }\n",
            "    switch side {\n        case true: return x\n        case false: return -x\n    }\n",
            "}\n",
            "fn c(x: i64) -> i64 => direct(1, x)\n",
            "fn a(x: i64) -> i64 => assigned(1, x)\n",
            "fn b(x: i64) -> i64 => nested(1, 0, x)\n",
        )
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// CTRL-6, CTRL-11, GEN-7a: with the `false` arm removed no instance gives a
/// value for it, so the declaration rejects, called or not. An implied member
/// says no type (TYPE-7), and the instance that settles it rejects.
#[test]
fn a_deferred_selector_with_an_arm_missing_rejects() {
    let checked = module(&format!(
        "{PREDICATE}{}",
        concat!(
            "enum Side { buy, sell }\n",
            "fn assigned<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { true }\n",
            "    var y: i64\n",
            "    switch side { case true: y = x }\n",
            "    return y\n",
            "}\n",
            "fn nested<T>(const input: T, const mode: i64, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { true }\n",
            "    switch mode {\n",
            "        case 0: switch side { case true: return x }\n",
            "        default: return x\n",
            "    }\n",
            "}\n",
            "fn implied<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { Side.buy }\n",
            "    var y: i64\n",
            "    switch side { case .buy: y = x }\n",
            "    return y\n",
            "}\n",
            "fn a(x: i64) -> i64 => implied(1, x)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:12 name/binding.unassigned EXPR-3",
            "m.hgl:12:4 type/return.missing FN-7",
            "m.hgl:25:24 name/binding.unassigned EXPR-3"
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, I3: a value function's selector whose candidate each instance
/// selects returns and assigns there, in an anonymous function too; an
/// instance of another type that the labels do not cover rejects.
#[test]
fn a_value_function_waits_for_a_deferred_selector() {
    let source = concat!(
        "enum Side { buy, sell }\n",
        "enum Wide { buy, sell, hold }\n",
        "operator side<T, R>(value: T) -> R\n",
        "impl const fn side<T>(value: T) -> Wide => Wide.buy\n",
        "impl const fn side(value: i64) -> Side => Side.buy\n",
        "const fn returned<T>(value: T) -> i64 {\n",
        "    let chosen = side(value)\n",
        "    switch chosen {\n        case .buy: return 1\n        case .sell: return 2@\n    }\n",
        "}\n",
        "const fn assigned<T>(value: T, flag: bool) -> i64 {\n",
        "    let chosen = side(value)\n",
        "    var y: i64\n",
        "    if flag {\n",
        "        switch chosen {\n            case .buy: y = 1\n            case .sell: y = 2@\n        }\n",
        "    } else { y = 3 }\n",
        "    return y\n",
        "}\n",
        "const fn a() -> i64 => returned(1) + assigned(1, true)\n",
        "const fn b() -> i64 => returned(\"s\")\n",
        "const fn c() -> i64 => assigned(\"s\", true)\n",
    );
    // CTRL-6, GEN-7 I3: a written empty default changes neither
    // the narrow instance's completeness nor the wide instance's error.
    for suffix in ["", " default: {}"] {
        let checked = module(&source.replace('@', suffix));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:26:24 type/return.missing FN-7",
                "m.hgl:27:24 name/binding.unassigned EXPR-3"
            ],
            "{}",
            checked.report
        );
    }
}

/// GEN-7, I3: cases that cover the provisional type of a selector need not
/// cover the one an instance gives it.
#[test]
fn an_instance_with_more_values_than_the_provisional_type_rejects() {
    let source = concat!(
        "enum Side { buy, sell }\n",
        "enum Wide { buy, sell, hold }\n",
        "operator side<T, R>(value: T) -> R\n",
        "impl const fn side<T>(value: T) -> Side => Side.buy\n",
        "impl const fn side(value: i64) -> Wide => Wide.buy\n",
        "const fn returned<T>(value: T) -> i64 {\n",
        "    let chosen = side(value)\n",
        "    switch chosen {\n        case .buy: return 1\n        case .sell: return 2@\n    }\n",
        "}\n",
        "const fn a() -> i64 => returned(\"s\")\n",
        "const fn b() -> i64 => returned(1)\n",
    );
    // CTRL-6, GEN-7 I3: a written empty default changes neither
    // the narrow instance's completeness nor the wide instance's error.
    for suffix in ["", " default: {}"] {
        let checked = module(&source.replace('@', suffix));
        assert_eq!(
            checked.summary(),
            ["m.hgl:15:24 type/return.missing FN-7"],
            "{}",
            checked.report
        );
    }
}

/// CTRL-6, FN-17c: the same holds in an anonymous function of the body.
#[test]
fn an_anonymous_function_returns_through_generic_labels() {
    let checked = module(concat!(
        "const fn apply(f: const fn(b: bool) -> i64, b: bool) -> i64 => f(b)\n",
        "const fn picked<const Key: bool>(v: bool) -> i64 => apply(fn(b) {\n",
        "    switch b {\n        case Key: return 1\n        case !Key: return 2\n    }\n",
        "}, v)\n",
        "const fn half<const Key: bool>(v: bool) -> i64 => apply(fn(b) {\n",
        "    switch b { case Key: return 1 }\n",
        "}, v)\n",
        "const fn a() -> i64 => picked<true>(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:57 type/return.missing FN-7"],
        "{}",
        checked.report
    );
}

/// GEN-7a, D1: what no instance can complete rejects where it is declared,
/// with no call: too few labels, an arm that gives nothing, an outer
/// `switch` that leaves a value out, and labels whose unworked value names
/// no generic parameter (UNIT-13, NATIVE-7).
#[test]
fn what_no_instance_completes_rejects_at_its_declaration() {
    let checked = module(concat!(
        "native const fn unknown_bool() -> bool\n",
        "const C: bool = unknown_bool()\n",
        "enum Side { buy, sell, hold }\n",
        "fn unworked<T>(u: T, const b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case true: return x\n        case C: return -x\n    }\n",
        "}\n",
        "fn beside<const Key: bool>(const b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case Key: return x\n        case C: return -x\n    }\n",
        "}\n",
        "const fn half<const Key: bool>(b: bool) -> i64 {\n",
        "    switch b { case Key: return 1 }\n",
        "}\n",
        "const fn few<const A: Side>(s: Side) -> i64 {\n",
        "    var y: i64\n",
        "    switch s {\n        case A: y = 1\n        case .sell: y = 2\n    }\n",
        "    return y\n",
        "}\n",
        "const fn gives_nothing<const Key: bool>(b: bool) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case Key: y = 1\n        case !Key: let z = 2\n    }\n",
        "    return y\n",
        "}\n",
        "fn outer<const Key: bool>(const mode: i64, const b: bool, x: i64) -> i64 {\n",
        "    switch mode {\n",
        "        case 0: switch b {\n            case Key: return x\n            case !Key: return -x\n        }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:4 type/return.missing FN-7",
            "m.hgl:11:4 type/return.missing FN-7",
            "m.hgl:17:10 type/return.missing FN-7",
            "m.hgl:26:12 name/binding.unassigned EXPR-3",
            "m.hgl:34:12 name/binding.unassigned EXPR-3",
            "m.hgl:36:4 type/return.missing FN-7"
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6, GEN-7l: two labels of one value leave the other out: the instance
/// rejects at the call that makes it, and another instance stands.
#[test]
fn an_instance_whose_labels_repeat_rejects() {
    let checked = module(concat!(
        "const fn returned<const A: bool, const B: bool>(b: bool) -> i64 {\n",
        "    switch b {\n        case A: return 1\n        case B: return 2\n    }\n",
        "}\n",
        "fn assigned<const A: bool, const B: bool>(const b: bool, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case A: y = x\n        case B: y = -x\n    }\n",
        "    return y\n",
        "}\n",
        "const fn fine() -> i64 => returned<true, false>(true)\n",
        "const fn repeats() -> i64 => returned<true, true>(true)\n",
        "fn wired(x: i64) -> i64 => assigned<false, true>(true, x)\n",
        "fn wired_twice(x: i64) -> i64 => assigned<false, false>(true, x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:17:30 type/switch.duplicate_label CTRL-6",
            "m.hgl:19:34 type/switch.duplicate_label CTRL-6"
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6, GEN-7, NATIVE-7: a label that joins a generic value parameter to a
/// constant not worked out is settled by no instance, which then rejects.
#[test]
fn an_instance_that_leaves_a_label_unworked_rejects() {
    let checked = module(concat!(
        "native const fn unknown_bool() -> bool\n",
        "const C: bool = unknown_bool()\n",
        "const fn joined<const Key: bool>(b: bool) -> i64 {\n",
        "    switch b {\n        case Key: return 1\n        case Key && C: return 2\n    }\n",
        "}\n",
        "const fn called() -> i64 => joined<true>(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:29 type/return.missing FN-7"],
        "{}",
        checked.report
    );
}

/// An operator whose candidate, and so the type it gives, each instance
/// selects: a `bool`, or an enum of three members or of two.
const PICK: &str = concat!(
    "enum Side { buy, sell }\n",
    "enum Wide { buy, sell, hold }\n",
    "operator flag<T, R>(value: T) -> R\n",
    "impl const fn flag<T>(value: T) -> bool => true\n",
    "impl const fn flag(value: i64) -> i64 => 1\n",
    "operator side<T, R>(value: T) -> R\n",
    "impl const fn side<T>(value: T) -> Wide => Wide.buy\n",
    "impl const fn side(value: i64) -> Side => Side.buy\n",
    "native const fn unknown_bool() -> bool\n",
    "const C: bool = unknown_bool()\n",
);

/// GEN-7a, D1: an explicit label says the selector's type whatever type a
/// candidate gives it, so too few of them reject at the declaration, called
/// or not, in a graph and in a value function.
#[test]
fn explicit_labels_on_a_provisional_selector_reject_at_the_declaration() {
    let returned = |body: &str| {
        format!(
            "fn returned<T>(const value: T, x: i64) -> i64 {{\n{body}}}\n\
             const fn returned_value<T>(value: T, x: i64) -> i64 {{\n{body}}}\n"
        )
    };
    let assigned = |body: &str| {
        let body = format!("    var y: i64\n{body}    return y\n");
        returned(&body)
            .replace("returned_value", "assigned_value")
            .replace("returned", "assigned")
    };
    for (of, labels) in [
        ("flag", &["true"][..]),
        ("flag", &["true", "C"]),
        ("flag", &["C"]),
        ("side", &["Wide.buy", "Wide.sell"]),
        ("side", &["Wide.buy", "(.sell)"]),
    ] {
        let switch = |arm: &str| {
            let cases: String = (labels.iter())
                .map(|label| format!("        case {label}: {arm}\n"))
                .collect();
            format!("    let chosen = {of}(value)\n    switch chosen {{\n{cases}    }}\n")
        };
        let text = format!(
            "{PICK}{}{}",
            returned(&switch("return x")),
            assigned(&switch("y = x"))
        );
        let checked = module(&text);
        let found: Vec<_> = checked
            .summary()
            .iter()
            .filter_map(|line| line.split_once(' ').map(|(_, code)| code.to_string()))
            .collect();
        assert_eq!(
            found,
            [
                "type/return.missing FN-7",
                "type/return.missing FN-7",
                "name/binding.unassigned EXPR-3",
                "name/binding.unassigned EXPR-3",
            ],
            "{labels:?}: {}",
            checked.report
        );
    }
}

/// GEN-7, I3 and TYPE-7: implied labels take the type each instance gives the
/// selector, and explicit ones that leave no value out stand with it.
#[test]
fn implied_labels_on_a_provisional_selector_wait_for_the_instance() {
    let checked = module(&format!(
        "{PICK}{}",
        concat!(
            "fn implied<T>(const value: T, x: i64) -> i64 {\n",
            "    let chosen = side(value)\n",
            "    switch chosen {\n        case .buy: return x\n        case (.sell): return -x\n    }\n",
            "}\n",
            "const fn implied_value<T>(value: T, x: i64) -> i64 {\n",
            "    let chosen = side(value)\n",
            "    var y: i64\n",
            "    switch chosen {\n        case .buy: y = x\n        case .sell: y = -x\n    }\n",
            "    return y\n",
            "}\n",
            "fn explicit<const Key: bool, T>(const value: T, x: i64) -> i64 {\n",
            "    let chosen = flag(value)\n",
            "    switch chosen {\n        case Key: return x\n        case !Key: return -x\n    }\n",
            "}\n",
            "fn a(x: i64) -> i64 => implied(1, x)\n",
            "const fn b(x: i64) -> i64 => implied_value(1, x)\n",
            "fn c(x: i64) -> i64 => explicit<true>(\"s\", x)\n",
            "fn wide(x: i64) -> i64 => implied(\"s\", x)\n",
            "const fn wide_value(x: i64) -> i64 => implied_value(\"s\", x)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:38:27 type/return.missing FN-7",
            "m.hgl:39:39 name/binding.unassigned EXPR-3"
        ],
        "{}",
        checked.report
    );
}

/// GEN-7a, D1: one explicit label says the type of a selector not known here
/// too, and an implied one beside it is no more than the member it names.
#[test]
fn an_explicit_label_beside_an_implied_one_says_the_type() {
    let checked = module(&format!(
        "{PREDICATE}{}",
        concat!(
            "enum Wide { buy, sell, hold }\n",
            "fn few<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { Wide.buy }\n",
            "    switch side {\n        case Wide.buy: return x\n        case .sell: return -x\n    }\n",
            "}\n",
            "fn all<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { Wide.buy }\n",
            "    switch side {\n        case Wide.buy: return x\n        case .sell: return -x\n        case .hold: return 0\n    }\n",
            "}\n",
            "fn a(x: i64) -> i64 => all(1, x)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:4 type/return.missing FN-7"],
        "{}",
        checked.report
    );
}

/// TYPE-18, GEN-7, NATIVE-7: a label that asks for a type an instance gives is
/// settled there: of a type parameter, of a size and of a selected result. One
/// of an unworked size names no generic parameter, and one arm covers no `bool`.
#[test]
fn type_query_labels_are_settled_by_the_instance() {
    let checked = module(concat!(
        "operator pick<T, R>(value: T) -> R\n",
        "impl const fn pick<T>(value: T) -> bool => true\n",
        "impl const fn pick(value: i64) -> i64 => 1\n",
        "native const fn unknown_size() -> i64\n",
        "const M: i64 = unknown_size()\n",
        "fn typed<T>(const input: T, const b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case type(input) == type(0): return x\n        case type(input) != type(0): return -x\n    }\n",
        "}\n",
        "const fn sized<const N: i64>(items: list<i64, N>, two: list<i64, 2>, b: bool) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case type(items) == type(two): y = 1\n        case !(type(items) == type(two)): y = 2\n    }\n",
        "    return y\n",
        "}\n",
        "fn selected<T>(const input: T, const b: bool, x: i64) -> i64 {\n",
        "    let chosen = pick(input)\n",
        "    switch b {\n        case type(chosen) == type(0): return x\n        case type(chosen) != type(0): return -x\n    }\n",
        "}\n",
        "fn typed_live(x: i64) -> i64 => typed(1, true, x)\n",
        "const fn sized_two() -> i64 => sized([1, 2], [3, 4], true)\n",
        "const fn sized_three() -> i64 => sized([1, 2, 3], [3, 4], true)\n",
        "fn selected_live(x: i64) -> i64 => selected(1, true, x)\n",
        "fn half<T>(const input: T, const b: bool, x: i64) -> i64 {\n",
        "    switch b { case type(input) == type(0): return x }\n",
        "}\n",
        "fn unworked<T>(u: T, const items: list<i64, M>, const two: list<i64, 2>, const b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case type(items) == type(two): return x\n        case type(items) != type(two): return -x\n    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:32:4 type/return.missing FN-7",
            "m.hgl:35:4 type/return.missing FN-7"
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6, CTRL-10, CTRL-14, FN-7, GEN-7: only the surviving branch
/// supplies a value. The instance with a third member still rejects.
#[test]
fn a_returning_switch_leaves_the_other_branch_to_give_the_value() {
    for (function, input, column) in [("const fn", "value", 29), ("fn", "const value", 23)] {
        let checked = module(&format!(
            "{PICK}{function} via_let<T>({input}: T, cond: bool) -> i64 {{
    let chosen = side(value)
    let a: i64 = if cond {{ 5 }} else {{
        switch chosen {{
            case .buy: return 1
            case .sell: return 2
        }}
    }}
    return a
}}
{function} via_tail<T>({input}: T, cond: bool) -> i64 {{
    let chosen = side(value)
    if cond {{
        switch chosen {{
            case .buy: return 1
            case .sell: return 2
        }}
    }} else {{ 5 }}
}}
{function} use_both() -> i64 => via_let(1, true) + via_tail(1, true)
{function} wide_a() -> i64 => via_let(true, true)
{function} wide_b() -> i64 => via_tail(true, true)
"
        ));
        assert_eq!(
            checked.summary(),
            [
                format!("m.hgl:32:{column} type/type.mismatch CTRL-10"),
                format!("m.hgl:33:{column} type/return.missing FN-7"),
            ],
            "{}",
            checked.report
        );
    }
}

/// FN-17c, GEN-7: the returns give the anonymous function its result
/// even when the selector's type must wait for an instance.
#[test]
fn a_deferred_switch_can_supply_an_inferred_result() {
    for (start, end) in [("(", ")(x)"), ("apply(", ", x)")] {
        let checked = module(&format!(
            "{PICK}const fn apply<T, R>(f: const fn(T) -> R, x: T) -> R => f(x)
const fn call<T>(x: T) -> i64 {{
    let found = {start}fn(value) {{
        let chosen = side(value)
        switch chosen {{
            case .buy: return 1
            case .sell: return 2
        }}
    }}{end}
    return found
}}
const fn called() -> i64 => call(5)
const fn wide() -> i64 => call(true)
"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:24:27 type/return.missing FN-7"],
            "{}",
            checked.report
        );
    }
}

/// CTRL-6, CTRL-12, CTRL-15, GEN-7a D1: no selector can have two concrete
/// types. A default removes the need for coverage but not type agreement.
#[test]
fn incompatible_explicit_labels_reject_without_a_call() {
    let checked = module(&format!(
        "{PREDICATE}{}",
        concat!(
            "enum Side { buy, sell }\n",
            "enum Other { buy, sell }\n",
            "enum Wide { buy, sell, hold }\n",
            "fn enums<T>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { Side.buy }\n",
            "    switch side {\n        case Side.buy: return x\n        case Other.buy: return -x\n    }\n",
            "}\n",
            "fn mixed<T, const Key: bool>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { Wide.buy }\n",
            "    switch side {\n        case Wide.buy: return x\n        case Wide.sell: return -x\n        case Key: return 0\n    }\n",
            "}\n",
            "fn fallback<T, const Key: bool>(const input: T, x: i64) -> i64 {\n",
            "    let side = if predicate(input) { Side.buy }\n",
            "    switch side {\n        case Key: return x\n        case Side.buy: return -x\n        default: return 0\n    }\n",
            "}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:14 type/type.mismatch EXPR-5",
            "m.hgl:20:14 type/type.mismatch EXPR-5",
            "m.hgl:27:14 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-12, TYPE-8, GEN-7 (#2082): a `default` leaves no value out, and says
/// nothing of the selector's type. An instance that gives it a box rejects,
/// where the selector is a local or the call itself.
#[test]
fn an_instance_whose_selector_is_a_box_rejects_beside_a_default() {
    let checked = module(concat!(
        "operator opened<T, R>(value: T) -> R\n",
        "impl const fn opened<T>(value: T) -> i64 => 1\n",
        "impl const fn opened(value: str) -> any => value\n",
        "impl const fn opened(value: bool) -> any? => value\n",
        "const fn local<T>(value: T) -> i64 {\n",
        "    let chosen = opened(value)\n",
        "    switch chosen {\n        default: return 1\n    }\n",
        "}\n",
        "const fn direct<T>(value: T) -> i64 {\n",
        "    switch opened(value) {\n        default: return 1\n    }\n",
        "}\n",
        "const fn good() -> i64 => local(1) + direct(1)\n",
        "const fn boxed_local() -> i64 => local(\"s\")\n",
        "const fn boxed_direct() -> i64 => direct(\"s\")\n",
        "const fn optional_local() -> i64 => local(true)\n",
        "const fn optional_direct() -> i64 => direct(true)\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 4, "{}", checked.report);
    for line in 18..22 {
        let place = format!("m.hgl:{line}:");
        assert!(
            summary.iter().any(|report| report.starts_with(&place)
                && report.ends_with("type/type.mismatch CTRL-12")),
            "{}",
            checked.report
        );
    }
    for ty in ["any", "any?"] {
        let message = format!("this is `{ty}`, and a `switch` selects on");
        assert!(checked.report.contains(&message), "{}", checked.report);
    }
}

/// CTRL-12, CTRL-15, TYPE-8 (#2082): a box is no selector in a value function,
/// a hook or a graph, nor where a type parameter is given one.
#[test]
fn a_box_is_no_selector_in_any_body() {
    for body in [
        "const fn f(p: any) -> i64 {\n    switch p {\n        default: return 1\n    }\n}",
        "const fn f(p: any?) -> i64 {\n    switch p {\n        default: return 1\n    }\n}",
        "fn f(const p: any, x: i64) -> i64 {\n    switch p {\n        default: return x\n    }\n}",
        "fn f(p: any, x: i64) -> i64 {\n    switch p {\n        default: return x\n    }\n}",
        "fn f(const p: any, x: i64) -> i64 {\n    when {\n        switch p {\n            default: return x\n        }\n    }\n}",
        "const fn g<T>(p: T) -> i64 {\n    switch p {\n        default: return 1\n    }\n}\nconst fn f(p: any) -> i64 => g(p)",
    ] {
        let checked = module(&format!("{body}\n"));
        assert!(
            checked
                .summary()
                .iter()
                .any(|report| report.contains("type/type.mismatch CTRL-1")),
            "{body}\n{}",
            checked.report
        );
    }
}
