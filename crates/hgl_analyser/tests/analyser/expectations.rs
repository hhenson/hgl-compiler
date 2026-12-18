//! The analyser against FN-20, a declaration's `expect` lines, checked
//! where the declaration is. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`. What a
//! call of a declaration with lines does is for later stages (#1332,
//! #1333), and is not checked here.

use crate::common;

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
        .filter(|(_, lines)| !lines.is_empty())
        .map(|(declaration, lines)| {
            let codes = lines.iter().map(|line| line.code.as_str()).collect();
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
