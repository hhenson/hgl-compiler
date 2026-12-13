//! A function's or an operator's name read as an ordinary value (FN-17).

use crate::common;

use common::module;

const NONE: [&str; 0] = [];

/// FN-17: a function is given by its name as the argument of a
/// parameter that takes a function, and is otherwise called. The issue
/// #780 cases reject where the name is written, once each.
#[test]
fn a_function_name_read_as_a_value_rejects_where_written() {
    let checked = module(concat!(
        "const fn helper2() -> i64 => 1\n",
        "const fn triple(x: i64) -> i64 => x * 3\n",
        "const fn e1(b: i64 = helper2) -> i64 => b\n",
        "const fn use1() -> i64 {\n",
        "    let held = triple\n",
        "    let shown: bool = held\n",
        "    return held(5)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:22 type/function.value FN-17",
            "m.hgl:6:16 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
    assert!(
        checked
            .report
            .contains("`triple` names a function and cannot be read as a value"),
        "{}",
        checked.report,
    );
}

/// FN-17: an operator's name, a temporal function's, and a function
/// returned, stored in a list or computed with are no values either.
#[test]
fn every_value_place_rejects_a_function_name() {
    let checked = module(concat!(
        "const fn add_one(x: i64) -> i64 => x + 1\n",
        "operator pick<T>(value: T) -> T\n",
        "impl const fn pick(value: i64) -> i64 => value\n",
        "fn twice(x: i64) -> i64 => x * 2\n",
        "const fn returned() -> i64 => add_one\n",
        "const fn summed() -> i64 => add_one + 1\n",
        "const fn listed() -> list<i64> => [add_one]\n",
        "const fn held() -> i64 {\n",
        "    let chosen = pick\n",
        "    return 1\n",
        "}\n",
        "fn composed(x: i64) -> i64 => twice\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:31 type/function.value FN-17",
            "m.hgl:7:29 type/function.value FN-17",
            "m.hgl:8:36 type/function.value FN-17",
            "m.hgl:10:18 type/function.value FN-17",
            "m.hgl:13:31 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
    assert!(
        checked
            .report
            .contains("`pick` names an operator and cannot be read as a value"),
        "{}",
        checked.report,
    );
}

/// FN-17: "in a function with a `let g = add_one`, `apply(g, 2)`, since
/// a binding holds no function (`function.argument`)". The binding
/// rejects where it is written, and the call still rejects its argument.
#[test]
fn a_binding_of_a_function_name_is_no_callback() {
    let checked = module(concat!(
        "const fn add_one(x: i64) -> i64 => x + 1\n",
        "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn bound() -> i64 {\n",
        "    let g = add_one\n",
        "    return apply(g, 2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:13 type/function.value FN-17",
            "m.hgl:6:18 type/function.argument FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17: names given to a parameter that takes a function, by position
/// or by name, with generic arguments or bare, and direct calls, are
/// accepted. So is a function named in a call this pass does not read.
#[test]
fn callable_arguments_and_calls_keep_their_reading() {
    let checked = module(concat!(
        "const fn add_one(x: i64) -> i64 => x + 1\n",
        "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "operator pick<T>(value: T) -> T\n",
        "impl const fn pick(value: i64) -> i64 => value\n",
        "const fn direct() -> i64 => add_one(2) + pick(3)\n",
        "const fn named() -> i64 => apply(add_one, 2) + apply(f: add_one, x: 2)\n",
        "const fn operator_given() -> i64 => apply(pick, 2) + apply(pick<i64>, 2)\n",
        "const fn onward(f: const fn(i64) -> i64) -> i64 => apply(f, 1)\n",
        "const fn anonymous() -> i64 => apply(fn(n) => add_one(n), 2)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-8 and FN-17: an entry of a pack declared for a function goes to
/// that function's own parameters, and one of them may take a function.
#[test]
fn a_function_forwarded_to_a_callback_parameter_is_accepted() {
    let checked = module(concat!(
        "const fn twice(x: i64) -> i64 => x * 2\n",
        "fn applied(member: i64, f: fn(i64) -> i64) -> i64 => f(member)\n",
        "const fn applied_value(member: i64, f: const fn(i64) -> i64) -> i64 => f(member)\n",
        "operator pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R\n",
        "impl const fn pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R => f(...args)\n",
        "const fn passed() -> i64 => pass(applied_value, 2, twice)\n",
        "fn mapped(items: dict<i64, i64>) -> dict<i64, i64> => map(applied, items, twice)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-8, FN-17 and FN-19 (#1425): an entry of a pack declared for a
/// callback is given as the callback's call gives it. A value of the
/// wrong type rejects where the instance's body gives it on
/// (`type.mismatch`); a function reaching a parameter that takes none
/// rejects as a function read as a value; a function of another shape
/// than the parameter's function type rejects where it is written.
#[test]
fn a_forwarded_entry_is_checked_against_the_callback_parameter_it_reaches() {
    let checked = module(concat!(
        "const fn twice(x: i64) -> i64 => x * 2\n",
        "const fn halve(x: f64) -> f64 => x / 2.0\n",
        "const fn applied_value(member: i64, apply: const fn(i64) -> i64) -> i64 => apply(member)\n",
        "operator pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R\n",
        "impl const fn pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R => f(...args)\n",
        "const fn wrong_type() -> i64 => pass(applied_value, \"s\", twice)\n",
        "const fn misplaced() -> i64 => pass(applied_value, twice, twice)\n",
        "const fn misshapen() -> i64 => pass(applied_value, 3, halve)\n",
        "const fn named() -> i64 => pass(applied_value, member: twice, apply: twice)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:33 type/type.mismatch EXPR-5",
            "m.hgl:8:52 type/function.value FN-17",
            "m.hgl:9:55 type/type.mismatch FN-17",
            "m.hgl:10:56 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
    assert!(
        checked
            .report
            .contains("this is `str`, and the parameter `member` is `i64`"),
        "{}",
        checked.report,
    );
}

/// FN-8 and FN-17 (#1425): the positive control. A function reaching the
/// callback's parameter that takes one, by position or by name, and a
/// value of the parameter's type, check clean.
#[test]
fn a_forwarded_function_reaching_a_function_parameter_is_accepted() {
    let checked = module(concat!(
        "const fn twice(x: i64) -> i64 => x * 2\n",
        "const fn scale<T>(x: T) -> T => x\n",
        "const fn applied_value(member: i64, apply: const fn(i64) -> i64) -> i64 => apply(member)\n",
        "operator pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R\n",
        "impl const fn pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R => f(...args)\n",
        "const fn positional() -> i64 => pass(applied_value, 3, twice)\n",
        "const fn named() -> i64 => pass(applied_value, member: 3, apply: twice)\n",
        // FN-17d: an explicit reference reaches the same callback slots.
        "const fn generic_positional() -> i64 => pass(applied_value, 3, scale<i64>)\n",
        // EXPR-1: grouping a callback leaves its role unchanged.
        "const fn grouped() -> i64 => pass(applied_value, 3, (scale<i64>))\n",
        "const fn grouped_named() -> i64 => pass(applied_value, member: 3, apply: ((twice)))\n",
        "const fn generic_named() -> i64 => pass(applied_value, member: 3, apply: scale<i64>)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-17 condition 7: a name written with generic arguments and no call
/// (`function_reference`, FN-17d) is written only as the argument of a
/// parameter that takes a function. Read, stored or returned anywhere
/// else, it gives one `function.value` at that use, and no parse error
/// and no `generic.invalid_application`.
#[test]
fn a_function_reference_read_as_a_value_rejects() {
    let checked = module(concat!(
        "const fn scale<T>(x: T) -> T => x\n",
        "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn widened(f: const fn(i64) -> f64, x: i64) -> f64 => f(x)\n",
        "const fn ident<T>(x: T) -> T => x\n",
        "const fn scaled() -> i64 => apply(scale<i64>, 2) + apply(f: scale<i64>, x: 2)\n",
        "const fn converted() -> f64 => widened(convert<f64>, 8)\n",
        "const fn held() -> i64 {\n",
        "    let a = convert<f64>\n",
        "    let b = scale<i64>\n",
        "    return 1\n",
        "}\n",
        "const fn returned() -> i64 => scale<i64>\n",
        "const fn listed() -> list<i64> => [scale<i64>]\n",
        "const fn ordinary() -> i64 => ident(scale<i64>)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:13 type/function.value FN-17",
            "m.hgl:10:13 type/function.value FN-17",
            "m.hgl:13:31 type/function.value FN-17",
            "m.hgl:14:36 type/function.value FN-17",
            "m.hgl:15:37 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
    assert!(
        checked
            .report
            .contains("`scale` names a function and cannot be read as a value"),
        "{}",
        checked.report,
    );
    assert!(
        checked
            .report
            .contains("`convert` names an operator and cannot be read as a value"),
        "{}",
        checked.report,
    );
}

/// FN-17d, GEN-14: where even the first comparison operand is no
/// expression, the reference reading stays and gives one
/// `function.value` at each use, with no parse error.
#[test]
fn a_reference_whose_comparison_cannot_parse_stays_a_reference() {
    let checked = module(concat!(
        "const fn scale<T>(x: T) -> T => x\n",
        "const fn minus() -> i64 => scale<i64> - 1\n",
        "const fn indexed() -> i64 => scale<i64>[0]\n",
        "const fn member() -> i64 => scale<i64>.value\n",
        "const fn branch(flag: bool) -> i64 {\n",
        "    if scale<i64> { return 1 } else { return 2 }\n",
        "}\n",
    ));
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| finding.code != "type/generic.invalid_application"),
        "{}",
        checked.report,
    );
    for line in [3, 4, 5, 7] {
        assert!(
            checked.findings.iter().any(|finding| {
                finding.code == "type/function.value"
                    && finding.at.starts_with(&format!("m.hgl:{line}:"))
            }),
            "line {line}:\n{}",
            checked.report,
        );
    }
}

/// FN-17, ERR-9: a parameter whose type failed leaves its explicit
/// reference unread, as it leaves a bare function name's use unread.
#[test]
fn a_reference_in_an_unread_call_is_left_unread() {
    let checked = module(concat!(
        "const fn scale<T>(x: T) -> T => x\n",
        "const fn take(x: Missing) -> i64 => 0\n",
        "const fn call() -> i64 => take(scale<i64>)\n",
        "const fn grouped() -> i64 => take(((scale<i64>)))\n",
        "const fn bare(x: i64) -> i64 => x\n",
        "const fn grouped_bare() -> i64 => take((bare))\n",
    ));
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| finding.code != "type/function.value"),
        "{}",
        checked.report,
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "name/name.unknown"),
        "{}",
        checked.report,
    );
}

/// GEN-14, FN-17: consume the full application and resolve an ambiguous name.
#[test]
fn attached_references_use_the_whole_application_and_its_binding() {
    let checked = module(concat!(
        "const fn pick<A, B>(x: A, y: B) -> A => x\n",
        "const fn scale<A>(x: A) -> A => x\n",
        "const fn many<T>() -> i64 => pick<T, i64> - 1\n",
        "const fn one<T>() -> i64 => scale<T> - 1\n",
        "const fn added<T>() -> i64 => 1 + scale<T> - 1\n",
        // GEN-14: a value binding keeps the comparison reading.
        "const fn compared(a: i64, b: i64, c: i64) -> bool => a<b> -c\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 type/function.value FN-17",
            "m.hgl:5:29 type/function.value FN-17",
            "m.hgl:6:35 type/function.value FN-17",
            "m.hgl:7:57 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
}

/// GEN-14, GEN-8: the comma separates comparisons when lookup finds a constant.
#[test]
fn comparison_in_a_constant_argument_keeps_value_lookup() {
    let checked = module(concat!(
        "const a: i64 = 1\n",
        "struct Tag<const P: tuple<bool, bool>> { x: i64 }\n",
        "struct Example { field: Tag<(a<2, 3> -1)> }\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-14, FN-17: lookup can keep the comma inside the reference in a call.
#[test]
fn an_applied_reference_is_one_call_operand() {
    let checked = module(concat!(
        "const fn pick<A, B>(x: A, y: B) -> A => x\n",
        "const fn take(x: i64) -> i64 => x\n",
        "const fn many<T, U>() -> i64 => take(pick<T, U> - 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:38 type/function.value FN-17"],
        "{}",
        checked.report
    );
}

/// GEN-14, FN-17: choosing a reference preserves both sides of subtraction.
#[test]
fn subtraction_checks_both_applied_references() {
    let checked = module(concat!(
        "const fn scale<A>(x: A) -> A => x\n",
        "const fn both<T>() -> i64 => scale<T> - scale<i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:30 type/function.value FN-17",
            "m.hgl:3:41 type/function.value FN-17",
        ],
        "{}",
        checked.report
    );
}
