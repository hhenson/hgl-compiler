//! The analyser against FN-20, a declaration's `expect` lines, checked
//! where the declaration is. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`. A call that
//! constants make false is `expected_calls`'s; what a line does as the
//! program runs is the targets' (#1332).

use crate::common;
use hgl_analyser::Obligations;

use common::check;

/// No lines.
const NONE: [&str; 0] = [];

/// The module of FN-20's accepted declaration fragments, with the block
/// of codes it declares (ERR-16).
const FRAGMENT: &str = r#"module examples.expects

errors { "order.floor", "order.price", "order.lot" }

const fn rounded{places: i64 = 2}(value: f64) -> f64
    expect places >= 0 raises "numeric.out_of_range"
    expect places <= 15 raises "numeric.out_of_range"
{
    return value
}

fn clipped(price: f64, floor: f64, const scale: f64 = 1.0) -> f64
    expect scale > 0.0 raises "numeric.out_of_range"
    expect floor >= 0.0 raises "order.floor"
    expect price >= 0.0 raises "order.price"
{
    when modified(price) {
        if price < floor { return floor * scale }
        return price * scale
    }
}

fn floored(price: f64, floor: f64?) -> f64
    expect floor != null raises "order.floor"
{
    when modified(price) && valid(price) { return price }
}

const fn stepped(step: i64) -> result<i64, error>
    expect step > 0 raises "numeric.out_of_range"
{
    return ok(step)
}

native const fn allowed(lot: i64) -> bool

const fn sized(lot: i64) -> i64
    expect lot > 0 raises "numeric.out_of_range"
    expect allowed(lot) raises "order.lot"
{
    return lot
}
"#;

/// `module m` with the codes of FN-20's module, then `rest`.
fn module(rest: &str) -> String {
    format!("module m\nerrors {{ \"order.floor\", \"order.price\", \"order.lot\" }}\n{rest}")
}

/// Each finding of the checks as `file:line:column category/code`.
fn codes(checked: &common::Checked) -> Vec<String> {
    checked
        .judged()
        .iter()
        .map(|found| found.rsplit_once(' ').expect("a rule").0.to_string())
        .collect()
}

/// FN-20: the accepted fragments check, in a module that "declares
/// `errors { "order.floor", "order.price", "order.lot" }`", and each line
/// is kept, in the order written, with its code.
#[test]
fn the_accepted_fragments_check() {
    let checked = check(&[("expects.hgl", FRAGMENT)]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked
        .program
        .modules
        .iter()
        .find(|module| module.path == "examples.expects")
        .expect("the module");
    let lines: Vec<(&str, Vec<&str>)> = module
        .declarations
        .iter()
        .zip(&module.expectations)
        .filter(|(_, expectations)| !expectations.lines.is_empty())
        .map(|(declaration, expectations)| {
            let codes = expectations
                .lines
                .iter()
                .map(|line| line.code.as_str())
                .collect();
            (declaration.name.as_str(), codes)
        })
        .collect();
    assert_eq!(
        lines,
        [
            (
                "rounded",
                vec!["numeric.out_of_range", "numeric.out_of_range"]
            ),
            (
                "clipped",
                vec!["numeric.out_of_range", "order.floor", "order.price"]
            ),
            ("floored", vec!["order.floor"]),
            ("stepped", vec!["numeric.out_of_range"]),
            ("sized", vec!["numeric.out_of_range", "order.lot"]),
        ]
    );
}

/// FN-20: "The condition is a `bool` expression of the declaration's
/// parameters, its configuration and its generic value parameters, of
/// constants, and of calls of value functions and operators on them."
/// An `impl` candidate states lines as a function does.
#[test]
fn a_condition_reads_the_declarations_scope() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const limit: i64 = 3\n",
            "const fn small(x: i64) -> bool => x < limit\n",
            "const fn f<const N: i64>{step: i64 = 1}(x: i64) -> i64\n",
            "    expect N > 0 && step > 0 && small(x) raises \"order.lot\"\n",
            "=> x * N\n",
            "operator bump(x: i64) -> i64\n",
            "impl const fn bump(x: i64) -> i64\n",
            "    expect x + 1 > 0 raises \"order.lot\"\n",
            "=> x + 1\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20: the condition is a `bool`, and what it names is the
/// declaration's: a local of the body is not in its scope.
#[test]
fn a_condition_is_a_bool_of_the_declaration() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn f(places: i64) -> i64\n",
            "    expect places raises \"order.lot\"\n",
            "    expect later > 0 raises \"order.lot\"\n",
            "{\n",
            "    let later = 1\n",
            "    return places + later\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:12 type/type.mismatch CTRL-10",
            "m.hgl:5:12 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// FN-20: "The code is a string literal that is an accepted code of the
/// module (`error_code.unknown`, ERR-16)": the catalogue's execution
/// codes and the module's registry.
#[test]
fn the_code_a_line_lists_is_accepted() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn f(x: i64) -> i64\n",
            "    expect x > 0 raises \"numeric.out_of_range\"\n",
            "    expect x > 1 raises \"order.lot\"\n",
            "    expect x > 2 raises \"order.lott\"\n",
            "=> x\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:25 name/error_code.unknown FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20: "A graph's are checked where the graph is built, and a
/// condition there reads only what is fixed then (FN-1): a connection
/// rejects (`connection.as_constant`)."
#[test]
fn a_graphs_condition_reads_no_connection() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn g(price: f64, const n: i64) -> f64\n",
            "    expect n > 0 raises \"order.price\"\n",
            "    expect price > 0.0 raises \"order.price\"\n",
            "{\n",
            "    return price\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:12 phase/connection.as_constant FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20's deliberate rejections in a node: "`expect valid(floor) raises
/// "order.floor"` in `clipped`, an endpoint operation given a parameter
/// of a condition (`endpoint.argument`); `expect low >= 0.0 raises
/// "order.floor"` in a node whose parameter is `ref low: f64`, a read of
/// a `ref` parameter (`ref.read`), and `expect delta_value(low) >= 0.0
/// raises "order.floor"` there, an endpoint operation in a condition too
/// (`endpoint.argument`)". A child of a `ref` parameter is read too.
#[test]
fn a_nodes_condition_is_no_hook() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn clipped(price: f64, floor: f64) -> f64\n",
            "    expect valid(floor) raises \"order.floor\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
            "fn lowered(price: f64, ref low: f64, ref lows: list<f64, 2>) -> f64\n",
            "    expect low >= 0.0 raises \"order.floor\"\n",
            "    expect delta_value(low) >= 0.0 raises \"order.floor\"\n",
            "    expect lows[0] >= 0.0 raises \"order.floor\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:18 phase/endpoint.argument TIME-9",
            "m.hgl:9:12 phase/ref.read FN-16",
            "m.hgl:10:24 phase/endpoint.argument TIME-9",
            "m.hgl:11:12 phase/ref.read FN-16",
        ],
        "{}",
        checked.report
    );
}

/// FN-20: a value function "that gives a `result<U, E>` of another E
/// takes no `expect`: the line rejects where it is declared
/// (`result.propagation_type`)", FN-20's deliberate rejection
/// `parse_step`. One that gives a `result<U, error>` takes one.
#[test]
fn a_result_of_another_failure_takes_no_expect() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn parse_step(places: i64, text: str) -> result<i64, str>\n",
            "    expect places >= 0 raises \"numeric.out_of_range\"\n",
            "{\n",
            "    return ok(places)\n",
            "}\n",
            "const fn stepped(step: i64) -> result<i64, error>\n",
            "    expect step > 0 raises \"numeric.out_of_range\"\n",
            "=> ok(step)\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:5 type/result.propagation_type FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20: a graph's condition "reads only what is fixed then": a
/// connection read anywhere in it rejects, by a statement of a block
/// whose value is an ordinary `bool` too (r22).
#[test]
fn a_graphs_condition_reads_no_connection_in_a_statement() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn g(price: f64, const n: i64) -> f64\n",
            "    expect {\n",
            "        let ignored = price\n",
            "        n > 0\n",
            "    } raises \"order.price\"\n",
            "{\n",
            "    return price\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:23 phase/connection.as_constant FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20: "a temporal input is read as the argument of a lifted function
/// is (FN-12)": a node's window is its list of values there, as in a
/// hook (TYPE-11).
#[test]
fn a_nodes_condition_reads_a_window_as_its_values() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn filled(xs: list<i64>) -> bool => true\n",
            "fn w(samples: rolling_window<i64, 3>, tick: signal) -> i64\n",
            "    expect filled(samples) raises \"order.lot\"\n",
            "{\n",
            "    when modified(tick) { return 1 }\n",
            "}\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20, TYPE-12: a node's condition reads its inputs' values, and a
/// `signal` has none, in a statement of a block too.
#[test]
fn a_nodes_condition_reads_no_signal_payload() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn s(price: f64, tick: signal) -> f64\n",
            "    expect {\n",
            "        let ignored = tick\n",
            "        true\n",
            "    } raises \"order.price\"\n",
            "{\n",
            "    when modified(tick) { return price }\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:23 type/type.not_ordinary TYPE-12"],
        "{}",
        checked.report
    );
}

/// FN-20, TYPE-18: `type(low)` of a `ref low` reads nothing of it, and is
/// no `ref.read`; a read of `low` beside it is.
#[test]
fn a_type_query_of_a_ref_parameter_reads_nothing() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn r(price: f64, ref low: f64) -> f64\n",
            "    expect type(low) == type(0.0) raises \"order.floor\"\n",
            "    expect type(low) == type(0.0) && low > 0.0 raises \"order.floor\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:38 phase/ref.read FN-16"],
        "{}",
        checked.report
    );
}

/// FN-20: a failure that is no `error` takes no line, `any` among them
/// (TYPE-8). One a generic parameter stands for is judged in an instance
/// (#1333).
#[test]
fn a_result_of_any_takes_no_expect() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn a(x: i64) -> result<i64, any>\n",
            "    expect true raises \"order.lot\"\n",
            "=> ok(1)\n",
            "const fn b<E>(x: i64) -> result<i64, E>\n",
            "    expect true raises \"order.lot\"\n",
            "=> ok(1)\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:5 type/result.propagation_type FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20: a condition's own bindings are kept with its lines, after the
/// parameters, so each local its condition reads has a place.
#[test]
fn a_conditions_bindings_are_kept_with_its_lines() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn b(x: i64) -> i64\n",
            "    expect {\n",
            "        let saved = x\n",
            "        saved > 0\n",
            "    } raises \"order.lot\"\n",
            "=> x\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked
        .program
        .modules
        .iter()
        .find(|module| module.path == "m")
        .expect("the module");
    let position = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "b")
        .expect("b");
    let expectations = &module.expectations[position];
    let names: Vec<&str> = expectations
        .locals
        .iter()
        .map(|local| local.name.as_str())
        .collect();
    assert_eq!(names, ["x", "saved"]);
    let mut read = Vec::new();
    expectations.lines[0].condition.walk(&mut |part| {
        if let hgl_analyser::hir::ExprKind::Local(local) = part.kind {
            read.push(local);
        }
    });
    assert!(!read.is_empty());
    assert!(read.iter().all(|&local| local < expectations.locals.len()));
}

/// FN-20: a line's message is `expect` and the condition as written. The
/// analyser gives that text, grouping kept (EXPR-1), so the emitter
/// reads no source for it.
#[test]
fn a_line_keeps_its_condition_as_written() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn g(x: i64) -> i64\n",
            "    expect (x  >  0) raises \"order.lot\"\n",
            "=> x\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked
        .program
        .modules
        .iter()
        .find(|module| module.path == "m")
        .expect("the module");
    let position = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "g")
        .expect("g");
    let lines = &module.expectations[position].lines;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].written, "(x  >  0)");
}

/// FN-20: a graph's condition "reads only what is fixed then" and may
/// call value functions: a temporal call a statement makes is a
/// connection, bound to a local no one reads too (r22, round 2).
#[test]
fn a_graphs_condition_makes_no_connection_in_a_statement() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn source(x: i64) -> i64\n",
            "{\n",
            "    when modified(x) { return x }\n",
            "}\n",
            "const fn small(x: i64) -> bool => x < 10\n",
            "fn g(price: i64, const n: i64) -> i64\n",
            "    expect small(n) raises \"order.price\"\n",
            "    expect {\n",
            "        let ignored = source(1)\n",
            "        true\n",
            "    } raises \"order.price\"\n",
            "{\n",
            "    return price\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:23 phase/connection.as_constant FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20: a failure built of a generic parameter, `list<T>`, is no
/// `error` in any instance, and takes no line where declared (r22,
/// round 2). One that is the parameter, or `delta<T>`, which TYPE-16
/// makes `error` where T is (r22, round 3), is judged in an instance.
#[test]
fn a_result_of_a_failure_built_of_a_parameter_takes_no_expect() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn f<T>(x: T) -> result<i64, list<T>>\n",
            "    expect true raises \"numeric.out_of_range\"\n",
            "=> ok(1)\n",
            "const fn h<T>(x: T) -> result<i64, T>\n",
            "    expect true raises \"numeric.out_of_range\"\n",
            "=> ok(1)\n",
            "const fn d<T>(x: T) -> result<i64, delta<T>>\n",
            "    expect true raises \"numeric.out_of_range\"\n",
            "=> ok(1)\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:5 type/result.propagation_type FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20: a graph's condition reads no connection, in the body of a
/// function it calls where it writes it too, whose result is a literal
/// (r6). A cold `type(...)` operand there reads nothing (TYPE-18).
#[test]
fn a_graphs_condition_reads_no_connection_in_a_function_it_calls() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "fn g(price: i64) -> i64\n",
            "    expect (fn() -> bool {\n",
            "        let ignored = price\n",
            "        return true\n",
            "    })() raises \"numeric.out_of_range\"\n",
            "    expect (fn() -> bool {\n",
            "        let kind = type(price)\n",
            "        return true\n",
            "    })() raises \"numeric.out_of_range\"\n",
            "=> price\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:23 phase/connection.as_constant FN-20"],
        "{}",
        checked.report
    );
}

/// FN-20, CTRL-10: "The condition is a `bool` expression": an `any` is a boxed
/// value, no `bool` (TYPE-8), and rejects (r6); a type not known is
/// reported once, where it is written.
#[test]
fn a_condition_of_any_is_no_bool() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn f(x: any) -> i64\n",
            "    expect x raises \"numeric.out_of_range\"\n",
            "    expect if x { true } else { false } raises \"order.lot\"\n",
            "    expect {\n",
            "        while x { }\n",
            "        true\n",
            "    } raises \"order.lot\"\n",
            "=> 1\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:12 type/type.mismatch FN-20",
            "m.hgl:5:15 type/type.mismatch CTRL-10",
            "m.hgl:7:15 type/type.mismatch CTRL-10",
        ],
        "{}",
        checked.report
    );
}

/// FN-20, UNIT-8: a call checks the callee's lines, so a default that
/// calls a function whose condition needs the default depends on itself
/// (`default.cycle`, r6); one whose condition supplies the argument does
/// not.
#[test]
fn a_condition_is_part_of_what_a_call_reads() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn f(x: bool = g()) -> bool => x\n",
            "const fn g() -> bool\n",
            "    expect f() raises \"numeric.out_of_range\"\n",
            "=> true\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:22 name/default.cycle UNIT-8"],
        "{}",
        checked.report
    );
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn f(x: bool = g()) -> bool => x\n",
            "const fn g() -> bool\n",
            "    expect f(true) raises \"numeric.out_of_range\"\n",
            "=> true\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20, UNIT-8: a condition that invokes an anonymous function
/// directly reads what its body reads, so a default reached through it
/// depends on itself (`default.cycle`, #1869); supplying the argument
/// breaks the cycle.
#[test]
fn a_conditions_direct_anonymous_call_is_part_of_what_a_call_reads() {
    let source = |argument: &str| {
        module(&format!(
            concat!(
                "const fn f(x: bool = g()) -> bool => x\n",
                "const fn g() -> bool\n",
                "    expect (fn() -> bool => f({}))() raises \"numeric.out_of_range\"\n",
                "=> true\n",
            ),
            argument
        ))
    };
    let checked = check(&[("m.hgl", &source(""))]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:22 name/default.cycle UNIT-8"],
        "{}",
        checked.report
    );
    let checked = check(&[("m.hgl", &source("true"))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20, FN-17, UNIT-8: a callable parameter invoked only by a condition
/// is invoked by a call, so the function a caller supplies is read
/// (`default.cycle`, #1869); one no condition or body invokes is not.
#[test]
fn a_callback_a_condition_invokes_is_part_of_what_a_call_reads() {
    let source = |condition: &str, argument: &str| {
        module(&format!(
            concat!(
                "const fn first(x: bool = apply(again)) -> bool => x\n",
                "const fn apply(test_fn: const fn(i64) -> bool) -> bool\n",
                "    expect {} raises \"numeric.out_of_range\"\n",
                "=> true\n",
                "const fn again(n: i64) -> bool => first({})\n",
            ),
            condition, argument
        ))
    };
    // The condition invokes it, or a function the condition invokes
    // directly does.
    for invokes in ["test_fn(1)", "(fn() -> bool => test_fn(1))()"] {
        let checked = check(&[("m.hgl", &source(invokes, ""))]);
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:26 name/default.cycle UNIT-8"],
            "{invokes}: {}",
            checked.report
        );
        let checked = check(&[("m.hgl", &source(invokes, "true"))]);
        assert_eq!(checked.summary(), NONE, "{invokes}: {}", checked.report);
    }
    let checked = check(&[("m.hgl", &source("true", ""))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20, FMT-4: a condition's `format` whose pattern is a constant the
/// first reading could not yet work out is checked when it can be, as a
/// body's is (r6).
#[test]
fn a_conditions_format_is_checked_once_its_pattern_is_known() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn pat(s: str) -> str => s\n",
            "const P: str = pat(\"{:x}\")\n",
            "const fn f() -> i64\n",
            "    expect format(P, 1.5) == \"\" raises \"numeric.out_of_range\"\n",
            "=> 1\n",
        )),
    )]);
    let summary = checked.summary();
    assert!(
        summary
            .iter()
            .any(|found| found.contains("format.specifier")),
        "{}",
        checked.report
    );
}

/// FMT-3, FMT-4, FN-20: a `format` in a directly invoked anonymous
/// function, in a body or a condition, whose pattern is a constant the
/// first reading could not yet work out is checked when it can be
/// (#1870); an argument the pattern fits passes.
#[test]
fn a_direct_anonymous_calls_format_is_checked_once_its_pattern_is_known() {
    let source = |value: &str| {
        module(&format!(
            concat!(
                "const fn pat(s: str) -> str => s\n",
                "const P: str = pat(\"{{:x}}\")\n",
                "const fn direct() -> bool => (fn() -> bool => format(P, {v}) == \"\")()\n",
                "const fn guarded() -> bool\n",
                "    expect (fn() -> bool => format(P, {v}) == \"\")() raises \"numeric.out_of_range\"\n",
                "=> true\n",
            ),
            v = value
        ))
    };
    let checked = check(&[("m.hgl", &source("1.5"))]);
    let found: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|found| found.contains("format.specifier"))
        .collect();
    assert_eq!(found.len(), 2, "{}", checked.report);
    assert!(found[0].starts_with("m.hgl:5:"), "{}", checked.report);
    assert!(found[1].starts_with("m.hgl:7:"), "{}", checked.report);
    let checked = check(&[("m.hgl", &source("1"))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FMT-4, CTRL-12: each reading of a directly invoked anonymous function
/// is checked, so a field loop's `f64` pass is reported after its `i64`
/// pass passed (#1870).
#[test]
fn each_reading_of_a_direct_anonymous_call_is_checked() {
    let source = |bad: &str| {
        module(&format!(
            concat!(
                "struct Pair {{\n    ok: i64 = 0\n    bad: {}\n}}\n",
                "const fn pat(s: str) -> str => s\n",
                "const P: str = pat(\"{{:x}}\")\n",
                "const fn show(pair: Pair) -> str {{\n",
                "    var out: str = \"\"\n",
                "    for name, field in pair {{\n",
                "        out = (fn() -> str => format(P, field))()\n",
                "    }}\n",
                "    return out\n",
                "}}\n",
            ),
            bad
        ))
    };
    let checked = check(&[("m.hgl", &source("f64 = 1.5"))]);
    let found: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|found| found.contains("format.specifier"))
        .collect();
    assert_eq!(found.len(), 1, "{}", checked.report);
    assert!(found[0].starts_with("m.hgl:12:"), "{}", checked.report);
    let checked = check(&[("m.hgl", &source("i64 = 1"))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FMT-4, TST-3: a test's directly invoked anonymous function keeps its
/// body, so its late pattern is checked (#1870).
#[test]
fn a_tests_direct_anonymous_calls_format_is_checked_once_its_pattern_is_known() {
    let source = |value: &str| {
        module(&format!(
            concat!(
                "const fn pat(s: str) -> str => s\n",
                "const P: str = pat(\"{{:x}}\")\n",
                "test t {{\n",
                "    assert (fn() -> str => format(P, {}))() != \"\"\n",
                "}}\n",
            ),
            value
        ))
    };
    let checked = check(&[("m.hgl", &source("1.5"))]);
    let found: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|found| found.contains("format.specifier"))
        .collect();
    assert_eq!(found.len(), 1, "{}", checked.report);
    assert!(found[0].starts_with("m.hgl:6:"), "{}", checked.report);
    let checked = check(&[("m.hgl", &source("1"))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FMT-4, FN-19: a directly invoked anonymous function that waits for
/// pack inputs keeps its body too, so its late pattern is checked in a
/// function nothing calls (#1870).
#[test]
fn a_pack_direct_anonymous_calls_format_is_checked_once_its_pattern_is_known() {
    let source = |value: &str| {
        module(&format!(
            concat!(
                "const fn pat(s: str) -> str => s\n",
                "const P: str = pat(\"{{:x}}\")\n",
                "const fn sink<...Ps>(args: ...Ps) -> i64 => 0\n",
                "const fn wrap<...Ps>(args: ...Ps) -> str => (fn() -> str {{\n",
                "    let ignored = sink(...args)\n",
                "    return format(P, {})\n",
                "}})()\n",
            ),
            value
        ))
    };
    let checked = check(&[("m.hgl", &source("1.5"))]);
    let found: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|found| found.contains("format.specifier"))
        .collect();
    assert_eq!(found.len(), 1, "{}", checked.report);
    assert!(found[0].starts_with("m.hgl:8:"), "{}", checked.report);
    let checked = check(&[("m.hgl", &source("1"))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20, FMT-4: a `const` parameter only a line reads as its pattern
/// is a compile-time input, so a specifier the instance's type does not
/// admit is reported at the call that makes the instance (#1883).
#[test]
fn a_pattern_only_a_line_reads_is_checked_in_its_instance() {
    let source = |pattern: &str| {
        module(&format!(
            concat!(
                "const fn shown<T>(const p: str, x: T) -> T\n",
                "    expect format(p, x) != \"\" raises \"order.floor\"\n",
                "=> x\n",
                "test t {{\n",
                "    assert shown(\"{}\", 4) == 4\n",
                "}}\n",
            ),
            pattern
        ))
    };
    let checked = check(&[("m.hgl", &source("{:q}"))]);
    let found: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|found| found.contains("format.specifier"))
        .collect();
    assert_eq!(found.len(), 1, "{}", checked.report);
    assert!(found[0].starts_with("m.hgl:7:"), "{}", checked.report);
    let checked = check(&[("m.hgl", &source("{}"))]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20: "`expect` begins a clause ... `raises` and the code the line
/// lists" are required. A line that writes no `raises`, or no code, is
/// the parser's `syntax.expected_token` alone: the analyser reads the
/// missing code as a gap, and panics no check (#1898).
#[test]
fn a_line_with_no_raises_is_the_parsers_report() {
    for line in [
        "expect x > 0",
        "expect x > 0 raises",
        "expect",
        "expect raises \"order.lot\"",
    ] {
        let checked = common::check_broken(&[(
            "m.hgl",
            &module(&format!(
                "const fn shown(x: i64) -> i64\n    {line}\n=> x\n"
            )),
        )]);
        assert!(checked.findings.is_empty(), "{line}: {}", checked.report);
        assert_eq!(
            checked
                .front_end_findings
                .iter()
                .map(|found| found.code.as_str())
                .collect::<Vec<_>>(),
            ["parse/syntax.expected_token"],
            "{line}: {}",
            checked.report
        );
    }
}

/// FN-20, TIME-9: "A condition is no hook", so a node's condition borrows
/// no endpoint: a spread of an input pack given to an `endpoint<T>`
/// parameter is `endpoint.argument` in the instance, at the call that
/// makes it, as a named input given there is.
#[test]
fn a_nodes_condition_borrows_no_spread_endpoint() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "native const fn held(input: endpoint<rolling_window<i64, 2, 1>>) -> bool\n",
            "fn checked(tick: i64, items: ...rolling_window<i64, 2, 1>) -> bool\n",
            "    expect held(...items) raises \"order.lot\"\n",
            "{\n",
            "    when modified(tick) { return true }\n",
            "}\n",
            "fn made(tick: i64, w: rolling_window<i64, 2, 1>) -> bool => checked(tick, w)\n",
        )),
    )]);
    assert_eq!(
        checked.judged(),
        ["m.hgl:9:61 phase/endpoint.argument TIME-9"],
        "{}",
        checked.report
    );
}

/// FN-20, GEN-7 I3: "In the instance the call is of the type its
/// selected candidate gives", and a line's use of it is checked there.
/// `hgl check` reads the line in each instance its checks make: `==` of
/// the `Total` `add_` gives and a `Money` rejects at each call outside
/// every instance that makes it, directly and through a relay (GEN-7p),
/// the failing expression related (#1882).
#[test]
fn a_line_is_judged_in_its_instance_by_the_checks() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "struct Money { cents: i64 }\n",
            "struct Total { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> value\n",
            "const fn relayed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "=> summed(value, zero)\n",
            "test reaches_it { assert summed(Money(cents: 1), Money(cents: 0)).cents == 1 }\n",
            "test relays_it {\n",
            "    assert relayed(Money(cents: 1), Money(cents: 0)).cents == 1\n",
            "    assert relayed(Money(cents: 2), Money(cents: 0)).cents == 2\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:13:26 operator/operator.no_candidate OPS-2",
            "m.hgl:15:12 operator/operator.no_candidate OPS-2",
            "m.hgl:16:12 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("the instance's body rejects here")
            && checked
                .report
                .contains("this call makes the instance `summed<Money>`"),
        "{}",
        checked.report
    );
    // The same line with a requirement that states `Money`, the type
    // the candidate gives: every instance reads it.
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "struct Money { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Money => Money(cents: lhs.cents + rhs.cents)\n",
            "impl const fn eq_(lhs: Money, rhs: Money) -> bool => lhs.cents == rhs.cents\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> value\n",
            "test reaches_it { assert summed(Money(cents: 1), Money(cents: 0)).cents == 1 }\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-20, FN-7, GEN-7 I3: a directly invoked anonymous function in a
/// line is read with the line, and its use of a requirement's result is
/// judged in the instance as the line's own is (#1919, r4 finding 1).
#[test]
fn a_lines_anonymous_function_is_judged_in_its_instance() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "struct Money { cents: i64 }\n",
            "struct Total { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect (fn() -> bool => value + zero == value)() raises \"order.floor\"\n",
            "=> value\n",
            "test reaches_it { assert summed(Money(cents: 1), Money(cents: 0)).cents == 1 }\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:26 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
}

/// FN-20, FN-15, GEN-7 I2: a line's call that a generic candidate
/// admits where the declaration is, and that gives no result, selects
/// in the instance; there `touch(var x: i64)` asks a place of the call,
/// and a parameter is none (#1919, r4 finding 2).
#[test]
fn a_lines_resultless_selection_is_judged_in_its_instance() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "operator touch<T>(x: T)\n",
            "impl const fn touch(var x: i64) { x = x + 1 }\n",
            "impl const fn touch<U>(x: U) {}\n",
            "const fn guard<T>(value: T) -> T\n",
            "    expect {\n",
            "        touch(value)\n",
            "        true\n",
            "    } raises \"order.floor\"\n",
            "=> value\n",
            "test t { assert guard(1) == 1 }\n",
        )),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:17 name/binding.immutable FN-15"],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("this call makes the instance `guard<i64>`"),
        "{}",
        checked.report
    );
    // GEN-7: the line leaves the selection and what the candidate asks
    // to the instances (I1, I2), and no use of a result (I3): `touch`
    // declares none.
    assert_eq!(line_entries(&checked, "guard"), ["I1", "I2"]);
}

/// GEN-7's entries an `expect` line of `name` in module `m` leaves to its
/// instances, by GEN-7's names ([`hgl_analyser::obligations::Need::Lines`]).
fn line_entries(checked: &common::Checked, name: &str) -> Vec<&'static str> {
    let module = checked
        .program
        .modules
        .iter()
        .position(|module| module.path == "m")
        .expect("the module");
    let declaration = checked.program.modules[module]
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration");
    checked
        .program
        .obligations((module, declaration))
        .iter()
        .filter(|obligation| obligation.need == hgl_analyser::obligations::Need::Lines)
        .map(|obligation| obligation.entry.name())
        .collect()
}

/// GEN-7: what a line leaves to its instances follows the called
/// operator's signature, not how the call is admitted. A call of an
/// operator that declares no result leaves I1 and I2, whether a
/// membership admits it or a requirement does; a requirement written with
/// no `->` of an operator that declares one, `add_`, leaves I3 too
/// (#1919, Astra r6).
#[test]
fn a_lines_entries_follow_the_operators_signature() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "operator touch<T>(x: T)\n",
            "impl const fn touch(x: i64) {}\n",
            "impl const fn touch(x: f64) {}\n",
            "const fn member<T>(value: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect {\n",
            "        touch(value)\n",
            "        true\n",
            "    } raises \"order.floor\"\n",
            "=> value\n",
            "const fn required<T>(value: T) -> T\n",
            "    requires touch(T)\n",
            "    expect {\n",
            "        touch(value)\n",
            "        true\n",
            "    } raises \"order.floor\"\n",
            "=> value\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> value\n",
            "test t {\n",
            "    assert member(1) == 1\n",
            "    assert required(1.5) == 1.5\n",
            "    assert summed(1, 0) == 1\n",
            "}\n",
        )),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(line_entries(&checked, "member"), ["I1", "I2"]);
    assert_eq!(line_entries(&checked, "required"), ["I1", "I2"]);
    assert_eq!(line_entries(&checked, "summed"), ["I1", "I2", "I3"]);
}

/// FN-20, GEN-7p: a generic graph's and a generic node's line is judged
/// in the instance, and its fault is told at each call outside every
/// instance that makes it, the calls between them named, as a value
/// function's is: a line is no destination of the graph and no read of
/// a hook (#1919, r4 finding 3).
#[test]
fn a_graphs_and_a_nodes_line_fault_keeps_its_making_calls() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "struct Money { cents: i64 }\n",
            "struct Total { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "fn scaled<T>(price: T, const value: T, const zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> price\n",
            "fn relayed<T>(price: T, const value: T, const zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "=> scaled(price, value, zero)\n",
            "fn floored<T>(price: T, floor: T) -> T\n",
            "    requires add_(T, T) && T in struct\n",
            "    expect floor + floor == price raises \"order.floor\"\n",
            "{\n",
            "    when all_valid(price) { return price }\n",
            "}\n",
            "test t {\n",
            "    assert eval relayed(price: [Money(cents: 1)], value: Money(cents: 1), zero: Money(cents: 0)) == [Money(cents: 1)]\n",
            "    assert eval floored(price: [Money(cents: 1)], floor: [Money(cents: 0)]) == [Money(cents: 1)]\n",
            "}\n",
        )),
    )]);
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:20:12 operator/operator.no_candidate OPS-2",
            "m.hgl:21:12 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
    for told in [
        "this call makes the instance `scaled<Money>`",
        "this call makes the instance `relayed<Money>`",
        "this call makes the instance `floored<Money>`",
    ] {
        assert!(checked.report.contains(told), "{}", checked.report);
    }
    for label in [
        "this destination in the generic graph is checked for this instance",
        "this endpoint read in the generic hook is checked for this instance",
    ] {
        assert!(!checked.report.contains(label), "{}", checked.report);
    }
}

/// FN-20, GEN-7p: a fault of an instance two calls outside every instance
/// make through one shared relay is reported at each of them, the failing
/// expression and the relay's call related. Only the lines of `guard` ask
/// for `summed<Money>`, and the checks tell it there (#1901, #1915).
#[test]
fn a_shared_relay_tells_each_outside_call() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "errors { \"order.floor\" }\n",
            "struct Money { cents: i64 }\n",
            "struct Total { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> value\n",
            "const fn relayed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "=> summed(value, zero)\n",
            "const fn guard(x: Money) -> Money\n",
            "    expect relayed(x, x).cents >= 0 raises \"order.floor\"\n",
            "    expect relayed(x, x).cents >= 1 raises \"order.floor\"\n",
            "=> x\n",
            "test guards_it {\n",
            "    assert guard(Money(cents: 1)).cents == 1\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:14:12 operator/operator.no_candidate OPS-2",
            "m.hgl:15:12 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
    for label in [
        "the instance's body rejects here",
        "this call makes the instance `summed<Money>`",
        "this call makes the instance `relayed<Money>`",
    ] {
        assert_eq!(
            checked.report.matches(label).count(),
            2,
            "{label}: {}",
            checked.report
        );
    }
}

/// FN-20: each line is read once, in the order written, with its own
/// code, however many a declaration writes (r6).
#[test]
fn many_lines_are_read_in_order() {
    let lines: String = (0..200)
        .map(|line| {
            let code = if line % 2 == 0 {
                "order.lot"
            } else {
                "order.floor"
            };
            format!("    expect x > {line} raises \"{code}\"\n")
        })
        .collect();
    let checked = check(&[(
        "m.hgl",
        &module(&format!("const fn b(x: i64) -> i64\n{lines}=> x\n")),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked
        .program
        .modules
        .iter()
        .find(|module| module.path == "m")
        .expect("the module");
    let position = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "b")
        .expect("b");
    let read = &module.expectations[position].lines;
    assert_eq!(read.len(), 200);
    for (line, expectation) in read.iter().enumerate() {
        let code = if line % 2 == 0 {
            "order.lot"
        } else {
            "order.floor"
        };
        assert_eq!(expectation.code, code, "line {line}");
    }
    assert!(
        read.windows(2)
            .all(|pair| pair[0].at.span.start < pair[1].at.span.start)
    );
}

/// FN-20, FN-17, FN-19: an instance's `expect` lines are placed with the
/// instance's own pack entries, though its body reads none: an anonymous
/// function written in a line carries them (`specialization.pack_inputs`),
/// so two instances that differ only in a named entry's key give the
/// function each its own entry (#1883).
#[test]
fn an_instance_places_its_lines_with_its_pack_entries() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "errors { \"order.floor\" }\n",
            "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn score(a: i64 = 0, b: i64 = 0) -> i64 => a\n",
            "const fn check_named<...Fs>(first: i64, rest: ...{Fs}) -> i64\n",
            "    expect apply(fn(x) => x + score(...rest), first) > 0 raises \"order.floor\"\n",
            "=> first\n",
            "test reaches_both {\n",
            "    assert check_named(1, a: 5) == 1\n",
            "    assert check_named(1, b: 5) == 1\n",
            "}\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE);
    let limits = hgl_analyser::CallableLimits {
        size: 200_000,
        total: 2_000_000,
        depth: 512,
        growth: 64,
    };
    let mut emitted = hgl_diagnostics::Diagnostics::new();
    let made = hgl_analyser::monomorphise(&checked.program, limits, &mut emitted);
    assert!(emitted.is_empty(), "{emitted:?}");
    let mut keys: Vec<String> = made
        .instances()
        .iter()
        .filter(|made| {
            let (module, declaration) = made.key.declaration;
            checked.program.modules[module].declarations[declaration].name == "check_named"
        })
        .map(|made| {
            let lines = made.expectations.as_ref().expect("the lines are placed");
            let mut entries = Vec::new();
            for line in &lines.lines {
                hgl_analyser::hir::walk_statements(
                    &[hgl_analyser::hir::Stmt::Expr(line.condition.clone())],
                    &mut |expression| {
                        // The function `apply` is given.
                        if let hgl_analyser::hir::ExprKind::StaticCallable(callee) =
                            &expression.kind
                            && let hgl_analyser::hir::Callee::Anonymous(function) = &**callee
                        {
                            entries.extend(
                                function
                                    .specialization
                                    .pack_inputs
                                    .iter()
                                    .map(|entry| format!("{:?}", entry.key)),
                            );
                        }
                    },
                );
            }
            entries.join(",")
        })
        .collect();
    keys.sort();
    assert_eq!(keys, ["Name(\"a\")", "Name(\"b\")"]);
}

/// Analyses `text` as a file with its runnable examples (SDOC-9), read
/// by `common::clean_file`, with core.
fn analyse_clean(text: &str) -> (hgl_analyser::Program, hgl_diagnostics::Diagnostics) {
    let mut files = vec![common::clean_file("m.hgl", text).expect("the file parses cleanly")];
    for (name, core) in hgl_analyser::CORE_FILES {
        let mut file = common::clean_file(name, core).expect("core parses cleanly");
        file.compiler_supplied = true;
        files.push(file);
    }
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let program = hgl_analyser::analyse(&files, &mut diagnostics);
    (program, diagnostics)
}

/// The written text of each line of declaration `name` in module `m`.
fn written_of(program: &hgl_analyser::Program, name: &str) -> Vec<String> {
    let module = program
        .modules
        .iter()
        .find(|module| module.path == "m")
        .expect("the module");
    let position = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect(name);
    module.expectations[position]
        .lines
        .iter()
        .map(|line| line.written.clone())
        .collect()
}

/// SDOC-9, TST-3, TYPE-12, TYPE-14: a runnable example checks the
/// local as a test does, without a second report for its nullable type.
#[test]
fn an_example_reports_a_non_ordinary_local_once() {
    let (_, diagnostics) = analyse_clean(
        r#"module m
struct Recent { w: rolling_window<i64, 3> }
/**
Examples:
    > ~~~hgl
    > let v: Recent? = null
    > assert true
    > ~~~
*/
export const fn helper() -> i64 => 1
"#,
    );
    let [finding] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert_eq!(finding.code.as_str(), "type.not_ordinary");
    assert_eq!(finding.rule, Some("TYPE-12"));
}

/// SDOC-9, FN-20, EXPR-1: a line in a runnable example keeps its condition
/// as the parser reads it. The comment's `>` margin is spaces in that
/// spelling, and the grouping written around the condition is kept.
#[test]
fn an_example_line_keeps_its_condition_as_the_parser_reads_it() {
    let text = concat!(
        "module m\nerrors { \"order.lot\" }\n",
        "/**\nExamples:\n",
        "    > ~~~hgl\n",
        "    > const fn checked(x: i64) -> i64\n",
        "    >     expect (x\n",
        "    >         > 0) raises \"order.lot\"\n",
        "    > => x\n",
        "    > assert checked(1) == 1\n",
        "    > ~~~\n*/\n",
        "export const fn helper() -> i64 => 1\n",
    );
    let (program, diagnostics) = analyse_clean(text);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(written_of(&program, "checked"), ["(x\n              > 0)"]);
}

/// SDOC-9, FN-20: a multi-byte character before a line's condition does not
/// move the text it keeps. The condition is read from the spelling the
/// parser saw, not from the file's bytes.
#[test]
fn an_example_line_keeps_multibyte_text_in_its_condition() {
    let text = concat!(
        "module m\nerrors { \"order.lot\" }\n",
        "/**\nExamples:\n",
        "    > ~~~hgl\n",
        "    > const fn checked(s: str) -> i64\n",
        "    >     expect s != \"é\" &&\n",
        "    >         s != \"ü\" raises \"order.lot\"\n",
        "    > => 1\n",
        "    > assert checked(\"a\") == 1\n",
        "    > ~~~\n*/\n",
        "export const fn helper() -> i64 => 1\n",
    );
    let (program, diagnostics) = analyse_clean(text);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        written_of(&program, "checked"),
        ["s != \"é\" &&\n              s != \"ü\""]
    );
}

/// FN-20: a line that wrote no condition keeps no text (its `written` is
/// empty), not the declaration's name. The file is broken, so the lexer
/// and parser report it.
#[test]
fn a_line_with_no_condition_keeps_no_text() {
    let checked = common::check_broken(&[(
        "m.hgl",
        &module(concat!(
            "const fn g(x: i64) -> i64\n",
            "    expect raises \"order.lot\"\n",
            "=> x\n",
        )),
    )]);
    assert!(checked.front_end_errors > 0, "{}", checked.report);
    assert_eq!(written_of(&checked.program, "g"), [""]);
}

/// FN-20 and TIME-9: a node's condition cannot ask whether its wake is due.
#[test]
fn a_nodes_condition_cannot_read_its_schedule() {
    for (declaration, service, argument) in [
        ("fn", "scheduler", ""),
        ("fn", "alarm", ""),
        ("fn", "scheduler", "\"a\""),
        ("impl fn", "scheduler", ""),
    ] {
        let operator = if declaration == "impl fn" {
            "operator sample<T>(x: T) -> T\n"
        } else {
            ""
        };
        let checked = check(&[(
            "m.hgl",
            &module(&format!(
                "{operator}{declaration} sample(x: i64) -> i64\n\
                 expect !scheduled({argument}) raises \"order.floor\"\n\
                 {{\n\
                     inject {service}\n\
                     when modified(x) {{ return x }}\n\
                 }}\n"
            )),
        )]);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "phase/endpoint.argument");
        assert_eq!(
            checked.findings[0].primary,
            format!("scheduled({argument})")
        );
    }
}

/// FN-20, GEN-7: a call an `expect` line makes makes its instance as a call
/// of the body does, so a fault in it is told at the line's call, in a
/// declaration that is not generic and through a generic one (#1915).
#[test]
fn the_checks_follow_the_calls_of_a_line() {
    let shared = concat!(
        "struct Money { cents: i64 }\n",
        "struct Total { cents: i64 }\n",
        "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
        "const fn summed<T>(value: T, zero: T) -> T\n",
        "    requires add_(T, T)\n",
        "=> {\n",
        "    let s = value + zero == value\n",
        "    value\n",
        "}\n",
    );
    let checked = check(&[(
        "m.hgl",
        &module(&format!(
            "{shared}{}",
            concat!(
                "const fn guard(x: Money) -> Money\n",
                "    expect summed(x, x).cents >= 0 raises \"order.floor\"\n",
                "=> x\n",
                "test t { assert guard(Money(cents: 1)).cents == 1 }\n",
            )
        )),
    )]);
    assert_eq!(
        checked.judged(),
        ["m.hgl:13:12 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
    // The line's own generic argument makes the instance, once for each
    // call outside every generic body.
    let checked = check(&[(
        "m.hgl",
        &module(&format!(
            "{shared}{}",
            concat!(
                "const fn guard<T>(x: T) -> T\n",
                "    requires add_(T, T)\n",
                "    expect {\n",
                "        let held = summed(x, x)\n",
                "        true\n",
                "    } raises \"order.floor\"\n",
                "=> x\n",
                "test good { assert guard(1) == 1 }\n",
                "test bad { assert guard(Money(cents: 1)).cents == 1 }\n",
            )
        )),
    )]);
    assert_eq!(
        checked.judged(),
        ["m.hgl:20:19 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
}

/// The program the hgraph target's `expectations` tests decline, with two
/// instances that only their lines reject.
const JUDGED: &str = include_str!("fixtures/demo.expects_judged.hgl");

/// FN-20, GEN-7: what only a line leaves to an instance is judged there by
/// the checks, at the call that makes it: a generic failure that is no
/// `error` (`result.propagation_type`), and two labels one value gives
/// (CTRL-6). An instance that meets them is accepted (#1915).
#[test]
fn the_checks_judge_what_only_a_line_leaves_to_an_instance() {
    let checked = check(&[("m.hgl", JUDGED)]);
    assert_eq!(
        codes(&checked),
        [
            "m.hgl:17:18 type/result.propagation_type",
            "m.hgl:20:12 type/switch.duplicate_label",
        ],
        "{}",
        checked.report
    );
    let (declarations, _) = JUDGED.split_once("test ").expect("the tests");
    let accepted = format!(
        "{declarations}{}",
        concat!(
            "test good_result { assert is_ok(guarded(1, error(message: \"x\"))) }\n",
            "test good_labels { assert picked<1, 2>(1) == 1 }\n",
        )
    );
    let checked = check(&[("m.hgl", &accepted)]);
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// FN-20, FMT-3, GEN-21: a pattern and an index that a generic value gives are
/// a line's alone here, and each instance judges its own (#1915).
#[test]
fn a_lines_pattern_and_index_are_judged_in_each_instance() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "const fn shown<const P: str, T>(x: T) -> T\n",
            "    expect format(P, x) != \"\" raises \"order.floor\"\n",
            "=> x\n",
            "const fn entry<const I: i64>(xs: list<i64, 2>) -> i64\n",
            "    expect xs[I] > 0 raises \"order.floor\"\n",
            "=> 0\n",
            "test good { assert shown<\"{}\">(1) == 1 && entry<1>([1, 2]) == 0 }\n",
            "test bad_pattern { assert shown<\"{:q}\">(1) == 1 }\n",
            "test bad_index { assert entry<2>([1, 2]) == 0 }\n",
        )),
    )]);
    assert_eq!(
        codes(&checked),
        [
            "m.hgl:10:27 type/format.specifier",
            "m.hgl:11:25 type/list.index",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7a, condition 4, FN-20: a call in a line that takes nothing of the
/// generic parameters is judged where it is written, though no call makes an
/// instance and another call of the same condition selects in each (#1915).
#[test]
fn an_independent_call_of_a_line_is_judged_where_it_is_written() {
    let checked = check(&[(
        "m.hgl",
        &module(concat!(
            "struct Money { cents: i64 }\n",
            "struct Total { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "=> {\n",
            "    let s = value + zero == value\n",
            "    value\n",
            "}\n",
            "const fn guard<T>(x: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect {\n",
            "        let held = summed(Money(cents: 1), Money(cents: 2))\n",
            "        x + x == x\n",
            "    } raises \"order.floor\"\n",
            "=> x\n",
        )),
    )]);
    assert_eq!(
        checked.judged(),
        ["m.hgl:15:20 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
}

/// FN-20, TIME-12: a generic helper that only a condition calls uses a key
/// of the store with the instance's type, and is compared with the key's
/// other uses (#1915, from the review of #2419).
#[test]
fn a_store_key_behind_a_line_has_one_type() {
    let source = |second: &str| {
        module(&format!(
            "{}{second}}}\n",
            concat!(
                "const fn read<T>(s: GlobalState) -> T => get<T>(s, \"k\")\n",
                "const fn held<T>(s: GlobalState, x: T) -> T\n",
                "    expect {\n",
                "        let r = read<T>(s)\n",
                "        true\n",
                "    } raises \"numeric.out_of_range\"\n",
                "    => x\n",
                "const fn f(s: GlobalState) {\n",
                "    let a = held(s, 1)\n",
            )
        ))
    };
    let checked = check(&[("m.hgl", &source("    let b = held(s, \"a\")\n"))]);
    assert_eq!(
        checked.judged(),
        ["m.hgl:12:13 injectable/store.key_type TIME-12"],
        "{}",
        checked.report
    );
    let checked = check(&[("m.hgl", &source("    let b = held(s, 2)\n"))]);
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// FN-20: a condition gives a bool, and its parameters are read-only.
#[test]
fn expectation_blocks_must_give_a_bool_and_cannot_assign_parameters() {
    let checked = check(&[(
        "m.hgl",
        &module(
            r#"const fn no_bool(x: i64) -> i64
    expect { return 5 } raises "order.floor"
    expect x > 0 raises "order.floor"
{
    return x
}

const fn assigns(var x: i64) -> i64
    expect {
        x = 3
        x > 0
    } raises "order.floor"
{
    return x
}

const fn control(var x: i64) -> i64
    expect {
        let y = x + 1
        y > 0
    } raises "order.floor"
{
    x = 3
    return x
}

const fn early_return(x: i64) -> i64
    expect {
        if x < 0 { return 5 }
        x > 0
    } raises "order.floor"
{
    return x
}
"#,
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:14 type/type.mismatch FN-20",
            "m.hgl:12:9 name/binding.immutable EXPR-3",
            "m.hgl:31:20 type/type.mismatch FN-20",
        ],
        "{}",
        checked.report,
    );
}
