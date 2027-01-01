//! A block or an `if` that returns, read as a value (CTRL-10, #1585).

use super::emit;

/// CTRL-5, ERR-10 (#3017, #4069): the program is accepted. The target
/// refuses the wiring-time `if` whose `return`, in the argument of a
/// discarded call, leaves the graph.
#[test]
fn a_return_in_the_argument_of_a_discarded_call_is_refused() {
    let emitted = super::emit_with(
        &[(
            "m.hgl",
            "module m
fn charge(x: i64) -> i64 { when { return x + 1 } }
fn stopped(x: i64, const early: bool) -> i64 {
    charge(if early { return 0 } else { x })
    return x
}
test discarded_call_can_return_from_the_graph {
    assert eval stopped(x: [8], early: true) == [0]
    assert eval stopped(x: [8], early: false) == [8]
}
",
        )],
        &hgl_hgraph::runtime::provides,
    );
    let reason = "m.hgl:4:12 the hgraph target does not write a `return` in an `if` whose value is used here yet";
    assert_eq!(emitted.reported, [reason]);
    assert_eq!(
        emitted
            .blocked("discarded_call_can_return_from_the_graph")
            .as_deref(),
        Some(reason)
    );
}

/// CTRL-5, CTRL-10, EXPR-17 (#3833): a comprehension pass cannot
/// take a return meant for the graph, even when both give the same type.
#[test]
fn a_return_from_a_comprehension_names_the_enclosing_graph() {
    let emitted = super::emit_with(
        &[(
            "m.hgl",
            r"module m
fn collected(halt: bool, items: list<i64, 2>, ys: list<i64, 2>) -> list<i64, 2> {
    let zs = [for item in items: {
        if halt { return ys }
        item
    }]
    return [zs[0] + 1, zs[1] + 1]
}
test early {
    assert eval collected([true, false], [[10, 11], [20, 21]], [[99, 98], [99, 98]]) == [[99, 98], [21, 22]]
}
",
        )],
        &hgl_hgraph::runtime::provides,
    );
    let reason = emitted.blocked("early").expect("no pass continuation");
    assert!(
        reason.contains("a `return` from the enclosing graph in a list comprehension"),
        "{reason}"
    );
}

/// CTRL-5, EXPR-17 (#3833): at zero extent only the source runs.
#[test]
fn an_empty_comprehension_checks_only_the_source_for_returns() {
    let text = super::module(
        "module m
fn empty(xs: list<i64, 0>, const gate: bool) -> list<i64, 0> {
    return [for v in xs: {
        if gate { return xs }
        v
    }]
}
",
    );
    assert!(text.contains("::element_port("), "{text}");
    assert!(!text.contains(".push_back("), "{text}");
}

/// EXPR-17, CTRL-5 (#3833): a nested empty comprehension skips its entry
/// both as an iterable and inside a pass. Its own iterable still runs.
#[test]
fn nested_empty_comprehensions_skip_only_the_entry() {
    let text = super::module(
        "module m
fn nested(xs: list<i64, 0>, const gate: bool) -> list<i64, 0> {
    return [for v in [for w in xs: {
        if gate { return xs }
        w
    }]: v]
}
fn nested_entry(xs: list<i64, 0>, const gate: bool) -> list<list<i64, 0>, 1> {
    return [for i in 0..<1: [for w in xs: {
        if gate { return [xs] }
        w
    }]]
}
",
    );
    assert!(!text.contains("if (gate_hgl)"), "{text}");
    assert_eq!(text.matches(".push_back(").count(), 1, "{text}");
}

/// EXPR-17, CTRL-5 (#3833): even an empty comprehension evaluates
/// its source, including the source of a nested comprehension.
#[test]
fn empty_comprehensions_still_report_returns_in_the_source() {
    for source in [
        "module m
fn source(xs: list<i64, 0>, const gate: bool) -> list<i64, 0> {
    return [for v in {
        if gate { return xs }
        xs
    }: v]
}
",
        "module m
fn nested_source(xs: list<i64, 0>, const gate: bool) -> list<i64, 0> {
    return [for v in [for w in {
        if gate { return xs }
        xs
    }: w]: v]
}
",
    ] {
        let emitted = emit(&[("m.hgl", source)]);
        assert!(
            emitted.reported.iter().any(|report| report
                .contains("a `return` from the enclosing graph in a list comprehension")),
            "{source}\n{:?}",
            emitted.reported
        );
    }
}

/// CTRL-5, EXPR-2: a block nested in a call has no statement continuation.
/// A return in a nested tail must not escape through its outer block either.
#[test]
fn an_unsupported_returning_operand_is_refused_before_wiring() {
    let emitted = emit(&[(
        "m.hgl",
        r"module m
fn echo(x: i64) -> i64 => x
fn nested(cond: bool, x: i64) -> i64 {
    return echo({
        let v = x
        {
            if cond { return x }
            v
        }
    }) + 1
}
",
    )]);
    assert!(
        emitted
            .reported
            .iter()
            .any(|report| report.contains("a `return` in a connection block")),
        "{:?}",
        emitted.reported
    );
}

/// EXPR-2, ERR-5, ERR-12: what may fail before an arm that returns fails
/// first. The arm's statements stand before the whole statement, so a read
/// that may fail ahead of it leaves the function unwritten.
#[test]
fn an_arm_that_returns_is_not_evaluated_before_a_read_that_may_fail() {
    let declined = "does not write a block or an `if` that returns, as a value yet";
    for (name, function) in [
        (
            "a null read",
            "const fn f(flag: bool, x: i64?) -> i64 => x + (if flag { return 10 } else { 1 })",
        ),
        (
            "a result that is passed on",
            "const fn f(r: result<i64, error>, flag: bool) -> result<i64, error> =>
    ok(r + (if flag { return ok(10) } else { 1 }))",
        ),
        (
            "a result that must hold",
            "const fn f(r: result<i64, error>, flag: bool) -> i64 =>
    r + (if flag { return 10 } else { 1 })",
        ),
        (
            "a call",
            "const fn g(x: i64) -> i64 => [1, 2][x]
const fn f(x: i64, flag: bool) -> i64 => g(x) + (if flag { return 10 } else { 1 })",
        ),
        (
            "a time zone (LEX-12)",
            "const fn f(flag: bool) -> tuple<timezone, i64> =>
    (@[No/Zone], if flag { return (@[UTC], 1) } else { 2 })",
        ),
        (
            "a time in a zone (LEX-12)",
            "const fn f(flag: bool) -> tuple<zoned_time, i64> =>
    (@09:30[No/Zone], if flag { return (@09:30[UTC], 1) } else { 2 })",
        ),
        (
            "an offset and a zone (LEX-12)",
            "const fn f(flag: bool, z: zoned_datetime) -> tuple<zoned_datetime, i64> =>
    (@2026-09-03T09:30+05:00[Europe/London], if flag { return (z, 1) } else { 2 })",
        ),
        (
            "a constant that names a zone (LEX-12, UNIT-13)",
            "const ZONE: timezone = @[No/Zone]
const fn f(flag: bool) -> tuple<timezone, i64> =>
    (ZONE, if flag { return (@[UTC], 1) } else { 2 })",
        ),
        (
            "the default of a field left out (TYPE-5)",
            "const fn boom() -> i64 => [1][5]
struct S { a: i64 = boom()
    b: i64 }
const fn f(flag: bool) -> i64 => S(b: 1).b + (if flag { return 10 } else { 2 })",
        ),
        (
            "a set of `any` (TYPE-1)",
            "const fn f(x: any, flag: bool) -> tuple<set<any>, i64> =>
    ({x,}, if flag { return ({,}, 10) } else { 2 })",
        ),
        (
            "a dictionary keyed by `any` (TYPE-1)",
            "const fn f(x: any, flag: bool) -> tuple<dict<any, i64>, i64> =>
    ({x: 1}, if flag { return ({:}, 10) } else { 2 })",
        ),
        (
            "an `==` the program declares (OPS-2)",
            "struct P { n: i64 }
impl const fn eq_(lhs: P, rhs: P) -> bool => [true][lhs.n]
const fn f(b: P, flag: bool, a: P?) -> tuple<bool, i64> =>
    (a == b, if flag { return (false, 10) } else { 2 })",
        ),
        (
            "`is_active` before `passivate` (END-5)",
            "fn f(a: i64, flag: bool) -> tuple<bool, i64> {
    when { return (is_active(a), if flag { return (false, 10) } else { passivate(a)
        1 }) }
}",
        ),
        (
            "`valid(out)` before a write of `out` (TIME-7)",
            "fn f(x: i64, flag: bool) -> i64 {
    inject out
    when {
        let seen = (valid(out), if flag { return 10 } else { out = 5
            1 })
        return seen[1]
    }
}",
        ),
    ] {
        let emitted = emit(&[("m.hgl", &format!("module m\n{function}\n"))]);
        let reported = &emitted.reported;
        assert!(
            reported.iter().any(|report| report.contains(declined)),
            "{name}: {reported:?}"
        );
    }
    for (name, function) in [
        (
            "a binding a test has proved",
            "const fn f(flag: bool, x: i64?) -> i64 {
    if x == null { return 0 }
    return x + (if flag { return 10 } else { 1 })
}",
        ),
        (
            "values that cannot fail",
            "enum Side { buy, sell }
const LIMIT: i64 = 3
struct P { n: i64 }
const fn f(flag: bool, p: P, x: i64?) -> tuple<date, Side, i64, i64, bool, list<i64>, i64> =>
    (@2026-09-03, Side.buy, LIMIT, p.n, x == null && !flag, [1, 2],
        if flag { return (@2026-09-04, Side.sell, 0, 0, false, [], 1) } else { 2 })",
        ),
        (
            "a `const` parameter of a node",
            "fn f(const by: i64, x: i64) -> i64 {
    when { return by + (if x < 0 { return 0 } else { x }) }
}",
        ),
    ] {
        let emitted = emit(&[("m.hgl", &format!("module m\n{function}\n"))]);
        assert_eq!(emitted.reported, [""; 0], "{name}");
    }
}

/// EXPR-2, CTRL-10 (#3078): a block or an `if` that runs statements and does
/// not return is a lambda called in its place. An arm that returns after it
/// would stand before the whole statement, ahead of what the block raises or
/// assigns, so it leaves the function unwritten.
#[test]
fn an_arm_that_returns_is_not_evaluated_before_a_block_that_runs_statements() {
    let declined = "does not write a block or an `if` that returns, as a value yet";
    for (name, function) in [
        (
            "wrong_failure",
            "errors { \"m.boom\" }
const fn boom(fine: bool) -> i64
    expect fine raises \"m.boom\"
=> 1
const fn wrong_failure(flag: bool) -> i64 =>
    ({
        let a = boom(!flag)
        a
    }) + (if flag { return 10 } else { 1 })",
        ),
        (
            "wrong_mutation",
            "const fn wrong_mutation(flag: bool) -> i64 {
    var x = 1
    return ({
        x = 20
        x
    }) + (if flag { return x } else { 1 })
}",
        ),
        (
            "an `if` whose arm runs statements",
            "const fn f(flag: bool, other: bool) -> i64 {
    var x = 1
    return (if other {
        x = 20
        x
    } else { 2 }) + (if flag { return x } else { 1 })
}",
        ),
        (
            "an entry of a tuple",
            "const fn f(flag: bool) -> tuple<i64, i64> {
    var x = 1
    return ({
        x = 20
        x
    }, if flag { return (0, x) } else { 1 })
}",
        ),
    ] {
        let emitted = emit(&[("m.hgl", &format!("module m\n{function}\n"))]);
        let [report] = emitted.reported.as_slice() else {
            panic!("{name}: {:?}", emitted.reported);
        };
        assert!(report.contains(declined), "{name}: {report}");
    }
}

/// CTRL-10, TIME-7 (#3556). A branch that gives a value in a lambda
/// still cannot write the whole output from inside it.
#[test]
fn a_whole_write_inside_a_value_lambda_stays_unwritten() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
fn body(x: i64, flag: bool) -> i64 {
    inject out
    when {
        let y = if flag {
            out = x
            x
        } else { 0 }
        return y
    }
}
",
    )]);
    let [report] = emitted.reported.as_slice() else {
        panic!("{:?}", emitted.reported)
    };
    assert!(
        report.contains("does not write this assignment to `out` yet"),
        "{report}"
    );
}

/// ERR-5, ERR-12, FN-20. Only the value function giving a result
/// propagates. Its guard shares the body's catch.
#[test]
fn payload_failure_belongs_to_the_enclosing_body() {
    let text = super::module(
        "module m
const fn passing(r: result<i64, error>, x: i64?) -> result<i64, error>
    expect x > 0 raises \"numeric.out_of_range\"
{
    let y: i64 = r
    return ok(y)
}
fn checked(r: result<i64, error>, x: i64?) -> i64 {
    when {
        let n: i64 = x
        let y: i64 = r
        return n + y
    }
}
",
    );
    for operation in [
        "propagate_non_null<",
        "propagate(",
        "require_non_null<",
        "require_result(",
        "catch (const ::hglrt::return_error<",
    ] {
        assert_eq!(text.matches(operation).count(), 1, "{operation} in {text}");
    }
}

/// CTRL-10 (#2290): an `if` with no `else` gives null where its condition does
/// not hold, also at the end of a chain, inside an arm and at a block's end.
#[test]
fn a_value_with_a_path_that_gives_none_is_null_there() {
    for (name, function) in [
        (
            "a chain",
            "const fn f(tier: i64) -> i64? {
    if tier == 1 { 10 } else if tier == 2 { 20 }
}",
        ),
        (
            "a chain in a binding",
            "const fn f(tier: i64) -> i64? {
    let x: i64? = if tier == 1 { 10 } else if tier == 2 { 20 }
    return x
}",
        ),
        (
            "an inner `if`",
            "const fn f(open: bool, low: bool) -> i64? {
    if open { if low { 10 } } else { 20 }
}",
        ),
        (
            "a block's end",
            "const fn f(open: bool) -> i64? {
    return ({
        let x = 10
        if open { x }
    })
}",
        ),
        (
            "a node",
            "fn f(tier: i64) -> bool {
    when {
        let x: i64? = if tier == 1 { 10 } else if tier == 2 { 20 }
        return x == null
    }
}",
        ),
    ] {
        let source = format!("module m\n{function}\n");
        // `module` fails where anything is reported.
        let text = super::module(&source);
        assert!(text.contains("return ::std::nullopt;"), "{name}: {text}");
    }
}

/// EXPR-2, CTRL-10 (#2290): the chain of the fixture whose conditions run
/// statements is written in one lambda, null after the last condition.
#[test]
fn a_chain_whose_conditions_run_statements_is_null_after_the_last() {
    let emitted = super::emit_with(
        &[(
            "demo.returning_values.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/values/demo.returning_values.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, [""; 0]);
    let text: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/") && file.path.ends_with(".cpp"))
        .map(|file| file.text.as_str())
        .collect();
    let (_, body) = text
        .split_once("[[maybe_unused]] ::hgraph::Bool first_hgl, [[maybe_unused]] ::hgraph::Bool second_hgl)\n{")
        .unwrap_or_else(|| panic!("no `conditions`: {text}"));
    let (body, _) = body.split_once("\n}\n").expect("its end");
    let at = |part: &str| {
        assert_eq!(body.matches(part).count(), 1, "{part}: {body}");
        body.find(part).unwrap()
    };
    assert!(at("return first_hgl;") < at("return second_hgl;"));
    assert!(at("return second_hgl;") < at("return ::std::nullopt;"));
}

/// The lines of the C++ for `function` that give the text `dead`, the
/// unreachable tail of a block, to the place the block's value goes to.
fn dead_tails_given(function: &str) -> Vec<String> {
    dead_tails(&super::module(&format!("module m\n{function}\n")))
}

fn dead_tails(written: &str) -> Vec<String> {
    written
        .lines()
        .filter(|line| line.contains("\"dead\""))
        .filter(|line| line.contains(".emplace(") || line.contains("return "))
        .map(|line| line.trim().to_string())
        .collect()
}

/// CTRL-5, CTRL-6, CTRL-10: a `switch` that returns for every value leaves
/// the hook, so the tail after it is no value of the block (#4159).
#[test]
fn a_dead_tail_after_a_switch_in_a_hook_gives_no_value() {
    let emitted = super::emit_with(
        &[(
            "demo.returning_values.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/values/demo.returning_values.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, [""; 0]);
    let written = emitted.module_cpp("demo-returning_values");
    assert!(written.contains("switch_or_null_with_dead_tail"));
    assert_eq!(dead_tails(&written), [""; 0]);
}

/// CTRL-5, CTRL-6, CTRL-10: the same where the other branch gives the
/// value that a `let` holds (#4159).
#[test]
fn a_dead_tail_after_a_switch_in_a_hook_is_not_bound() {
    let given = dead_tails_given(
        "fn f(flag: bool, n: i64) -> i64 {
    when {
        let kept = if flag {
            switch flag {
                case true: return 1
                case false: return 2
            }
            \"dead\"
        } else { n }
        return kept
    }
}",
    );
    assert_eq!(given, [""; 0]);
}

/// CTRL-5, CTRL-6, CTRL-10: the same in a value function (#4159).
#[test]
fn a_dead_tail_after_a_switch_in_a_value_function_is_not_bound() {
    let given = dead_tails_given(
        "const fn f(flag: bool, n: i64) -> i64 {
    let kept = if flag {
        switch flag {
            case true: return 1
            case false: return 2
        }
        \"dead\"
    } else { n }
    return kept
}",
    );
    assert_eq!(given, [""; 0]);
}

/// FN-16, CTRL-5, CTRL-6: the same where the `switch` returns designations
/// of a `ref` result (#4159).
#[test]
fn a_dead_tail_after_a_switch_of_designations_is_not_bound() {
    let given = dead_tails_given(
        "fn pick(flag: bool, a: i64, b: i64) -> ref i64 {
    when {
        let kept = if flag {
            switch flag {
                case true: return a
                case false: return b
            }
            \"dead\"
        } else { 1 }
        if kept == 1 { return a }
        return b
    }
}",
    );
    assert_eq!(given, [""; 0]);
}

/// CTRL-5, CTRL-6, CTRL-10: the same inside a case of a `switch` statement
/// of the hook (#4159).
#[test]
fn a_dead_tail_after_a_switch_in_a_case_is_not_bound() {
    let given = dead_tails_given(
        "fn f(flag: bool, n: i64) -> i64 {
    when {
        switch n {
            case 0: {
                let kept = if flag {
                    switch flag {
                        case true: return 1
                        case false: return 2
                    }
                    \"dead\"
                } else { n }
                return kept
            }
            default: return 3
        }
    }
}",
    );
    assert_eq!(given, [""; 0]);
}
