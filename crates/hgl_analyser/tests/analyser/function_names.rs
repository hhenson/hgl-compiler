//! A function's or an operator's name read as an ordinary value (FN-17).

use crate::common;

use common::{check_broken, module};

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

/// FN-7, FN-17: an anonymous function has "their accepting form" for its
/// context and "is no value", so each place that takes an ordinary value
/// rejects one, once, where it is written (#2305).
#[test]
fn every_value_place_rejects_an_anonymous_function() {
    let checked = module(concat!(
        "struct P { x: i64 }\n",
        "const fn taken(x: i64) -> i64 => x\n",
        "const fn same<T>(x: T) -> T => x\n",
        "const fn returned() -> i64 => fn(z: i64) -> i64 => z\n",
        "const fn written() -> i64 { return fn(z: i64) -> i64 => z }\n",
        "fn composed(v: i64) -> i64 => fn(z: i64) -> i64 => z\n",
        "const fn given() -> i64 => taken(fn(z: i64) -> i64 => z)\n",
        "const fn generic() -> i64 => same(fn(z: i64) -> i64 => z)\n",
        "const fn field() -> P => P(x: fn(z: i64) -> i64 => z)\n",
        "const fn listed() -> list<i64> => [fn(z: i64) -> i64 => z]\n",
        "const fn paired() -> tuple<i64, i64> => (1, fn(z: i64) -> i64 => z)\n",
        "const fn summed() -> i64 => (fn(z: i64) -> i64 => z) + 1\n",
        "const fn compared() -> bool => 1 == (fn(z: i64) -> i64 => z)\n",
        "const fn chosen() -> i64 { if (fn(z: i64) -> i64 => z) { return 1 }\n return 2 }\n",
        "const fn annotated() -> i64 {\n",
        "    let g: i64 = fn(z: i64) -> i64 => z\n",
        "    return g\n",
        "}\n",
        "const fn assigned() -> i64 {\n",
        "    var g = 1\n",
        "    g = fn(z: i64) -> i64 => z\n",
        "    return g\n",
        "}\n",
        "const F: i64 = fn(z: i64) -> i64 => z\n",
        "const fn defaulted(b: i64 = fn(z: i64) -> i64 => z) -> i64 => b\n",
        "const fn curried() -> i64 => (fn(a: i64) => fn(b: i64) => a + b)(1)(2)\n",
        "const fn alone() -> i64 {\n",
        "    fn(z: i64) -> i64 => z\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:31 type/function.value FN-17",
            "m.hgl:6:36 type/function.value FN-17",
            "m.hgl:7:31 type/function.value FN-17",
            "m.hgl:8:34 type/function.value FN-17",
            "m.hgl:9:35 type/function.value FN-17",
            "m.hgl:10:31 type/function.value FN-17",
            "m.hgl:11:36 type/function.value FN-17",
            "m.hgl:12:45 type/function.value FN-17",
            "m.hgl:13:30 type/function.value FN-17",
            "m.hgl:14:38 type/function.value FN-17",
            "m.hgl:15:32 type/function.value FN-17",
            "m.hgl:18:18 type/function.value FN-17",
            "m.hgl:23:9 type/function.value FN-17",
            "m.hgl:26:16 type/function.value FN-17",
            "m.hgl:27:29 type/function.value FN-17",
            "m.hgl:28:45 type/function.value FN-17",
            "m.hgl:30:5 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-7, FN-17: a `let` or a `var` with no written type gives an
/// anonymous function no context, so it is no accepting form and holds
/// none, in a value function, a graph, a node and a test alike. The one
/// report is at the function: a later use of the local, as a value or in
/// a call of any arguments, adds none (ERR-9, #2305, #2445).
#[test]
fn a_local_with_no_type_holds_no_anonymous_function() {
    for keyword in ["let", "var"] {
        // The first is the issue's own function: a call of the wrong arguments.
        for place in [
            "const fn called() -> str {\nHELD\nreturn next(\"a\", 3) }\n",
            "const fn given() -> i64 {\nHELD\nreturn next }\n",
            "const fn summed() -> i64 {\nHELD\nreturn next + 1 }\n",
            "const fn unused() -> i64 {\nHELD\nreturn 1 }\n",
            "fn graph(x: i64) -> i64 {\nHELD\nreturn next(x) }\n",
            "fn node(x: i64) -> i64 { when {\nHELD\nreturn next(x) } }\n",
            "test held {\nHELD\nassert next(1) == 1 }\n",
        ] {
            for function in ["fn(z: i64) -> i64 => z", "(fn(z: i64) -> i64 => z)"] {
                let program = place.replace("HELD", &format!("{keyword} next = {function}"));
                let checked = module(&program);
                let at = 12 + usize::from(function.starts_with('('));
                assert_eq!(
                    checked.summary(),
                    [format!("m.hgl:3:{at} type/function.value FN-17")],
                    "{program}\n{}",
                    checked.report,
                );
            }
        }
    }
    // What a direct call gives is a value, which a local holds.
    let checked = module(concat!(
        "const fn bound() -> i64 {\n",
        "    let n = (fn(z: i64) -> i64 => z)(1)\n",
        "    var m = (fn(z: i64) -> i64 => z)(n)\n",
        "    m += 1\n",
        "    return m\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-7, FN-17, ERR-9: a call inside a function that a local cannot hold
/// is not followed into the instances it makes: a pattern its instance
/// would refuse (FMT-4, #750) and instances without end (GEN-13d, #2282)
/// add no report to the one at the function.
#[test]
fn a_function_no_local_holds_makes_no_instances() {
    for keyword in ["let", "var"] {
        let checked = module(&format!(
            "const fn showf(const p: str, v: f64) -> str => format(p, v)\n\
             test bound {{\n\
             {keyword} f = fn(v: f64) -> str => showf(\"{{:x}}\", v)\n\
             assert f(1.5) == \"\"\n\
             }}\n",
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:9 type/function.value FN-17"],
            "{}",
            checked.report,
        );
        let checked = module(&format!(
            "const fn climb<const N: i64>(x: i64) -> i64 {{\n\
             {keyword} next = fn(y: i64) => climb<N + 1>(y)\n\
             return if x <= 0 {{ N }} else {{ next(x - 1) }}\n\
             }}\n\
             test endless {{ assert climb<0>(3) == 3 }}\n",
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:12 type/function.value FN-17"],
            "{}",
            checked.report,
        );
    }
}

/// TIME-5, TIME-6, FN-17: a `state` and a `cache` hold values too.
#[test]
fn a_state_and_a_cache_hold_no_anonymous_function() {
    let checked = module(concat!(
        "fn node(x: i64) -> i64 {\n",
        "    state kept = fn(z: i64) -> i64 => z\n",
        "    cache seen = fn(z: i64) -> i64 => z\n",
        "    when { return x }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:18 type/function.value FN-17",
            "m.hgl:4:18 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-10, ERR-9: an operand with no parentheses is the parser's to report,
/// and the analyser adds nothing. The value of a compound assignment and
/// an index are whole values, which only the analyser rejects (#2305).
#[test]
fn a_bare_anonymous_operand_is_reported_once() {
    let checked = check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn right() -> i64 => 1 + fn(x) => x\n",
            "const fn prefix() -> i64 => -fn(x) => x\n",
            "const fn left() -> i64 => fn(x) { return x } + 1\n",
            "const fn member() -> i64 => fn(x) { return x }.y\n",
            "const fn base() -> i64 => fn(x) { return x }[0]\n",
            "const fn bound() -> i64 {\n",
            "    for i in 0..<fn(x) => x { }\n",
            "    return 1\n",
            "}\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(checked.front_end_findings.len(), 6, "{}", checked.report);
    let checked = module(concat!(
        "const fn compound() -> i64 {\n",
        "    var g = 1\n",
        "    g += fn(z: i64) -> i64 => z\n",
        "    return g\n",
        "}\n",
        "const fn index(xs: list<i64>) -> i64 => xs[fn(z: i64) -> i64 => z]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:10 type/function.value FN-17",
            "m.hgl:7:44 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-7, FN-17: the forms that accept an anonymous function keep it: an
/// argument for a parameter of a function type, by position or by name,
/// a pack that reaches one, and the direct call.
#[test]
fn accepting_forms_keep_an_anonymous_function() {
    let checked = module(concat!(
        "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn mapped<T, R>(f: const fn(T) -> R, x: T) -> R => f(x)\n",
        "operator picked<T, R>(f: const fn(T) -> R, x: T) -> R\n",
        "impl const fn picked<T, R>(f: const fn(T) -> R, x: T) -> R => f(x)\n",
        "const fn direct() -> i64 => (fn(x: i64) -> i64 => x + 1)(7)\n",
        "const fn position() -> i64 => apply(fn(x) => x + 1, 7)\n",
        "const fn name() -> i64 => apply(x: 7, f: (fn(x) => x + 1))\n",
        "const fn generic() -> i64 => mapped(fn(x) => x + 1, 7)\n",
        "const fn operated() -> i64 => picked(fn(x) => x + 1, 7)\n",
        "const fn nested() -> i64 => apply(fn(x) => apply(fn(y) => y + x, 1), 7)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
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
        "const fn returned() -> i64 => scale<i64>\n\n",
        "const fn listed() -> list<i64> => [scale<i64>]\n",
        "const fn ordinary() -> i64 => ident(scale<i64>)\n",
        "const fn grouped() -> i64 => apply((scale<i64>), 2)\n",
        "const fn plus() -> i64 => scale<i64> + 1\n",
        "const fn eq() -> bool => scale<i64> == scale<i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:13 type/function.value FN-17",
            "m.hgl:10:13 type/function.value FN-17",
            "m.hgl:13:31 type/function.value FN-17",
            "m.hgl:15:36 type/function.value FN-17",
            "m.hgl:16:37 type/function.value FN-17",
            "m.hgl:18:27 type/function.value FN-17",
            "m.hgl:19:26 type/function.value FN-17",
            "m.hgl:19:40 type/function.value FN-17",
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

/// FN-17, GEN-14c: a reference cannot take a surrounding list's closer.
/// A sequence, negation or required operand on the next line keeps
/// the comparison reading (LEX-5, EXPR-1).
#[test]
fn references_leave_comparisons_and_angle_lists_intact() {
    let checked = module(concat!(
        "const limit: i64 = 2\n",
        "struct Gate<const B: bool> { n: i64 }\n",
        "struct Holder { g: Gate<1 + limit<4> }\n",
        "struct Nested { g: list<Gate<1 + limit<4>> }\n",
        "struct Pair { g: tuple<Gate<1 + limit<4>, i64> }\n",
        "struct Tag<const P: tuple<bool, bool>> { x: i64 }\n",
        "struct Example { field: Tag<(limit<2, 3> -1)> }\n",
        "const fn pair(a: i64) -> tuple<bool, bool> => (a<2, 3> [1, 2][0])\n",
        "const fn spaced(a: i64, b: i64) -> bool => a<2 && b> [1][0]\n",
        "const fn attached(a: i64, b: i64) -> bool => a<2 && b>[1, 2][0]\n",
        "const fn continued(a: i64, b: i64) -> bool => a<2 && b>\n    3\n",
        "const fn block(a: i64, b: i64, c: i64) -> bool {\n",
        "    let h = a<2 && b>\n        c\n    return h\n}\n",
        // LEX-5: parentheses suppress even blank-line separation.
        "const fn grouped(a: i64, b: i64) -> bool => (a<2 && b>\n\n    3)\n",
        "const fn indexed(a: i64, b: i64) -> bool => a<2 && b>\n    [3][0]\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-17 and FN-17e: function arguments cannot carry options, and
/// a fixed unnamed input is identified by position.
#[test]
fn function_argument_diagnostics_point_to_the_supplied_argument() {
    for (source, code, primary, message) in [
        (
            concat!(
                "const fn cfg{n: i64}(x: i64) -> i64 => x + n\n",
                "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
                "const fn given() -> i64 => ap(cfg{n: 2}, 1)",
            ),
            "type/function.argument",
            "cfg{n: 2}",
            "neither a service nor a mesh",
        ),
        (
            "const fn ap(f: const fn(i64) -> i64) -> i64 => f(\"a\")",
            "type/type.mismatch",
            "\"a\"",
            "argument 1",
        ),
    ] {
        let checked = module(source);
        let [finding] = checked.findings.as_slice() else {
            panic!("{}", checked.report);
        };
        assert_eq!(finding.code, code);
        assert_eq!(finding.primary, primary);
        assert!(finding.message.contains(message), "{}", checked.report);
    }
}
