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
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "enum Wide { buy, sell, hold }\n",
        "operator side<T, R>(value: T) -> R\n",
        "impl const fn side<T>(value: T) -> Wide => Wide.buy\n",
        "impl const fn side(value: i64) -> Side => Side.buy\n",
        "const fn returned<T>(value: T) -> i64 {\n",
        "    let chosen = side(value)\n",
        "    switch chosen {\n        case .buy: return 1\n        case .sell: return 2\n    }\n",
        "}\n",
        "const fn assigned<T>(value: T, flag: bool) -> i64 {\n",
        "    let chosen = side(value)\n",
        "    var y: i64\n",
        "    if flag {\n",
        "        switch chosen {\n            case .buy: y = 1\n            case .sell: y = 2\n        }\n",
        "    } else { y = 3 }\n",
        "    return y\n",
        "}\n",
        "const fn a() -> i64 => returned(1) + assigned(1, true)\n",
        "const fn b() -> i64 => returned(\"s\")\n",
        "const fn c() -> i64 => assigned(\"s\", true)\n",
    ));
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

/// GEN-7, I3: cases that cover the provisional type of a selector need not
/// cover the one an instance gives it.
#[test]
fn an_instance_with_more_values_than_the_provisional_type_rejects() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "enum Wide { buy, sell, hold }\n",
        "operator side<T, R>(value: T) -> R\n",
        "impl const fn side<T>(value: T) -> Side => Side.buy\n",
        "impl const fn side(value: i64) -> Wide => Wide.buy\n",
        "const fn returned<T>(value: T) -> i64 {\n",
        "    let chosen = side(value)\n",
        "    switch chosen {\n        case .buy: return 1\n        case .sell: return 2\n    }\n",
        "}\n",
        "const fn a() -> i64 => returned(\"s\")\n",
        "const fn b() -> i64 => returned(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:15:24 type/return.missing FN-7"],
        "{}",
        checked.report
    );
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
/// no generic parameter (UNIT-13).
#[test]
fn what_no_instance_completes_rejects_at_its_declaration() {
    let checked = module(concat!(
        "const fn same_bool(b: bool) -> bool => b\n",
        "const C: bool = same_bool(true)\n",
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

/// CTRL-6, GEN-7: a label that joins a generic value parameter to a constant
/// not worked out is settled by no instance, which then rejects.
#[test]
fn an_instance_that_leaves_a_label_unworked_rejects() {
    let checked = module(concat!(
        "const fn same_bool(b: bool) -> bool => b\n",
        "const C: bool = same_bool(true)\n",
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
