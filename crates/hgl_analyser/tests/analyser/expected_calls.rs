//! The analyser against FN-20 where a call is compiled: a call whose
//! constants make an `expect` line false rejects, with the code the line
//! lists. Each test cites its rule.

use crate::common;

use common::check;

/// No findings.
const NONE: [&str; 0] = [];

/// The declarations of FN-20's accepted fragments, seventeen lines and more,
/// so that a call in a test's own text is found by what it writes.
const FRAGMENT: &str = r#"module m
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
fn braced{floor: f64?}(price: f64) -> f64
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

/// What is found in FN-20's fragment with `rest` after it: for each finding
/// the line it is at, counted from the first of `rest`, its code, and the
/// source it underlines.
fn found(rest: &str) -> Vec<String> {
    let checked = check(&[("m.hgl", &format!("{FRAGMENT}{rest}"))]);
    let before = FRAGMENT.lines().count();
    checked
        .findings
        .iter()
        .map(|finding| {
            let line: usize = finding.at.split(':').nth(1).unwrap().parse().unwrap();
            let at = line as isize - before as isize;
            format!("{at} {} {}", finding.code, finding.primary)
        })
        .collect()
}

/// [`found`] on a thread with the stack that `hgl` analyses on. It is for a
/// test whose recursion is read to the reader's depth: a test's own thread has
/// 2 MiB, which an unoptimised build can use up before that.
fn found_deep(rest: &'static str) -> Vec<String> {
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(move || found(rest))
        .expect("a thread starts")
        .join()
        .expect("the analyser fits the stack")
}

/// FN-20's table: each row whose observation is a rejection where the call
/// is compiled, in one graph or function each.
#[test]
fn each_row_that_rejects_where_compiled() {
    for (call, code) in [
        (
            "fn f(x: f64) -> f64 => rounded{places: -1}(x)",
            "numeric.out_of_range",
        ),
        (
            "fn f(x: f64) -> f64 => rounded{places: 16}(x)",
            "numeric.out_of_range",
        ),
        (
            "const fn f(x: f64) -> f64 => rounded{places: 16}(x)",
            "numeric.out_of_range",
        ),
        (
            "fn f(price: f64, floor: f64) -> f64 => clipped(price, floor, scale: 0.0)",
            "numeric.out_of_range",
        ),
        (
            "fn f(price: f64) -> f64 => clipped(price, -1.0)",
            "order.floor",
        ),
        (
            "fn f(price: f64) -> f64 => floored(price, null)",
            "order.floor",
        ),
        (
            "const fn f() -> result<i64, error> => stepped(0)",
            "numeric.out_of_range",
        ),
        ("const fn f() -> i64 => sized(0)", "numeric.out_of_range"),
    ] {
        let written = call.split_once("=> ").unwrap().1;
        assert_eq!(
            found(&format!("{call}\n")),
            [format!("1 constraint/{code} {written}")],
            "{call}"
        );
    }
}

/// FN-20's table: each row that compiles, and the calls beside them whose
/// constants meet each line.
#[test]
fn each_row_that_compiles() {
    for call in [
        "const fn f(x: f64, n: i64) -> f64 => rounded{places: n}(x)",
        "fn f(x: f64, const n: i64) -> f64 => rounded{places: n}(x)",
        "fn f(x: f64) -> f64 => rounded(x)",
        "fn f(x: f64) -> f64 => rounded{places: 15}(x)",
        "fn f(price: f64, floor: f64, const n: f64) -> f64 => clipped(price, floor, scale: n)",
        "fn f(price: f64, floor: f64) -> f64 => clipped(price, floor)",
        "fn f(price: f64) -> f64 => floored(price)",
        "fn f(price: f64) -> f64 => floored(price, 1.0)",
        "const fn f(n: i64) -> result<i64, error> => stepped(n)",
        "const fn f() -> i64 => sized(5)",
    ] {
        assert_eq!(found(&format!("{call}\n")), NONE, "{call}");
    }
}

/// FN-18, FN-20, UNIT-8. A missing braced input never publishes. A written
/// null supplies an ordinary value that the condition can reject.
#[test]
fn braced_inputs_distinguish_omission_from_null() {
    assert_eq!(found("fn f(x: f64) -> f64 => braced(x)\n"), NONE);
    assert_eq!(
        found("fn f(x: f64) -> f64 => braced{floor: null}(x)\n"),
        ["1 constraint/order.floor braced{floor: null}(x)"]
    );
}

/// FN-20: the "report gives the condition as written and names the line of
/// the declaration that states it, which tells two lines of one code apart".
#[test]
fn the_report_tells_two_lines_of_one_code_apart() {
    for (places, condition, line) in [("-1", "places >= 0", 4), ("16", "places <= 15", 5)] {
        let text = format!("{FRAGMENT}fn f(x: f64) -> f64 => rounded{{places: {places}}}(x)\n");
        let checked = check(&[("m.hgl", &text)]);
        assert!(
            checked.findings[0].message.contains(condition),
            "{}",
            checked.report
        );
        let place = format!("{line} │     expect {condition} raises");
        assert!(checked.report.contains(&place), "{}", checked.report);
    }
}

/// FN-20: a constant is GEN-8's: a module constant, one worked out of
/// others, a conditional, and what a value function gives. A local is none.
#[test]
fn a_constant_is_a_compile_time_constant() {
    let constants = "const LOW: i64 = 3\nconst fn less(n: i64) -> i64 => n - 4\n";
    for (step, rejects) in [
        ("LOW - 3", true),
        ("LOW", false),
        ("less(LOW)", true),
        ("if LOW > 2 { 0 } else { 1 }", true),
    ] {
        let source = format!("{constants}const fn f() -> result<i64, error> => stepped({step})\n");
        assert_eq!(!found(&source).is_empty(), rejects, "{step}");
    }
    let local = "const fn f() -> result<i64, error> {\n    let n = 0\n    return stepped(n)\n}\n";
    assert_eq!(found(local), NONE);
}

/// FN-20: "the first line, in the order written, whose condition is false",
/// one rejection for one call.
#[test]
fn the_first_false_line_rejects() {
    let source = concat!(
        "const fn pair(a: i64, b: i64) -> i64\n",
        "    expect a > 0 raises \"order.lot\"\n",
        "    expect b > 0 raises \"order.price\"\n",
        "=> a + b\n",
        "const fn f(n: i64) -> i64 => pair(0, 0) + pair(n, 0)\n",
    );
    assert_eq!(
        found(source),
        [
            "5 constraint/order.lot pair(0, 0)",
            "5 constraint/order.price pair(n, 0)",
        ]
    );
}

/// UNIT-13, FN-20: the condition is evaluated "as a constant's expression
/// is": the value functions it calls run, with their locals, loops and early
/// returns, and their own lines.
#[test]
fn a_condition_runs_the_functions_it_calls() {
    let functions = concat!(
        "const fn total(n: i64) -> i64 {\n",
        "    var sum = 0\n",
        "    for i in 0..<n { sum += i }\n",
        "    if sum > 100 { return 100 }\n",
        "    return sum\n",
        "}\n",
        "const fn half(n: i64) -> i64\n",
        "    expect n % 2 == 0 raises \"order.lot\"\n",
        "=> n // 2\n",
        "const fn bounded(n: i64) -> i64\n",
        "    expect total(n) < 6 raises \"order.lot\"\n",
        "=> n\n",
        "const fn halved(n: i64) -> i64\n",
        "    expect half(n) > 1 raises \"order.price\"\n",
        "=> n\n",
    );
    for (call, code) in [
        ("bounded(3)", None),
        ("bounded(4)", Some("order.lot")),
        ("bounded(40)", Some("order.lot")),
        ("halved(4)", None),
        ("halved(2)", Some("order.price")),
        // ERR-9: `half(3)` fails, so the condition has no value.
        ("halved(3)", None),
    ] {
        let source = format!("{functions}const fn f() -> i64 => {call}\n");
        let expected: Vec<_> = code
            .map(|code| format!("16 constraint/{code} {call}"))
            .into_iter()
            .collect();
        assert_eq!(found(&source), expected, "{call}");
    }
}

/// FN-20, ERR-9: "A condition whose evaluation fails there rejects nothing".
#[test]
fn a_condition_that_fails_rejects_nothing() {
    let source = concat!(
        "const fn shared(n: i64) -> i64\n",
        "    expect 10 // n > 2 raises \"order.lot\"\n",
        "=> n\n",
        "const fn f() -> i64 => shared(0) + shared(5) + shared(2)\n",
    );
    assert_eq!(found(source), ["4 constraint/order.lot shared(5)"]);
}

/// FN-20, NATIVE-7: a condition that needs a provider "itself or through a
/// function it calls" is evaluated nowhere, one that need not reach the
/// native among them; the lines after it still are.
#[test]
fn a_condition_that_needs_a_provider_is_evaluated_nowhere() {
    let source = concat!(
        "const fn permitted(lot: i64) -> bool => lot > 0 && allowed(lot)\n",
        "const fn through(lot: i64) -> i64\n",
        "    expect permitted(lot) raises \"order.lot\"\n",
        "=> lot\n",
        "const fn skipped(lot: i64) -> i64\n",
        "    expect lot > 0 && allowed(lot) raises \"order.lot\"\n",
        "    expect lot != 0 raises \"order.price\"\n",
        "=> lot\n",
        "const fn f() -> i64 => through(0) + skipped(-1) + skipped(0)\n",
    );
    assert_eq!(found(source), ["9 constraint/order.price skipped(0)"]);
}

/// FN-20: a condition is evaluated where the call gives a constant "for
/// every parameter a condition reads", one an `&&` would skip among them.
#[test]
fn a_condition_that_reads_no_constant_is_left_to_the_run() {
    let source = concat!(
        "const fn both(a: i64, b: i64) -> i64\n",
        "    expect a > 0 && b > 0 raises \"order.lot\"\n",
        "=> a + b\n",
        "const fn f(n: i64) -> i64 => both(0, n)\n",
    );
    assert_eq!(found(source), NONE);
}

/// FN-20, FN-17: "A call of a function that a parameter holds is checked as
/// the program runs only."
#[test]
fn a_call_of_a_function_a_parameter_holds_is_not_judged() {
    let source = concat!(
        "const fn apply(f: const fn(i64) -> i64) -> i64 => f(0)\n",
        "const fn plain(lot: i64) -> i64\n",
        "    expect lot > 0 raises \"order.lot\"\n",
        "=> lot\n",
        "const fn g() -> i64 => apply(plain)\n",
    );
    assert_eq!(found(source), NONE);
}

/// GEN-7 D1: "where the body is declared, with no call of it needed, if the
/// callee is fixed there and no constant the condition reads names a generic
/// parameter". A call of the declaration tells it no second time (ERR-9).
#[test]
fn a_generic_body_is_judged_where_it_is_declared() {
    let bad = "const fn bad<T>(x: T) -> f64 => rounded{places: -1}(1.0)\n";
    let expected = ["1 constraint/numeric.out_of_range rounded{places: -1}(1.0)"];
    assert_eq!(found(bad), expected);
    assert_eq!(
        found(&format!("{bad}const fn f() -> f64 => bad(1)\n")),
        expected
    );
}

/// GEN-7 I8: "else in each instance ... of a constant that a generic
/// parameter gives", at the call that makes it.
#[test]
fn a_generic_value_is_judged_in_each_instance() {
    let source = concat!(
        "const fn tidy<const P: i64>(value: f64) -> f64 => rounded{places: P}(value)\n",
        "const fn relay<const Q: i64>(value: f64) -> f64 => tidy<Q * 2>(value)\n",
        "const fn a(x: f64) -> f64 => tidy<2>(x)\n",
        "const fn b(x: f64) -> f64 => tidy<16>(x)\n",
        "const fn c(x: f64) -> f64 => relay<7>(x) + relay<8>(x)\n",
        "const fn d<T>(x: T) -> f64 => tidy<17>(1.0)\n",
    );
    assert_eq!(
        found(source),
        [
            "4 constraint/numeric.out_of_range tidy<16>(x)",
            "5 constraint/numeric.out_of_range relay<8>(x)",
            "6 constraint/numeric.out_of_range tidy<17>(1.0)",
        ]
    );
}

/// GEN-7 I2: "in each instance, of the candidate the instance selects"; and a
/// call of an operator, by name or by symbol, is judged as its candidate's.
#[test]
fn the_candidate_selected_states_the_lines() {
    let source = concat!(
        "operator scaled<T>(value: T, by: i64) -> T\n",
        "impl const fn scaled(value: i64, by: i64) -> i64\n",
        "    expect by > 0 raises \"order.lot\"\n",
        "=> value * by\n",
        "impl const fn scaled(value: f64, by: i64) -> f64 => value\n",
        "const fn either<T>(value: T) -> T requires scaled(T, i64) -> T => scaled(value, 0)\n",
        "const fn f() -> i64 => scaled(1, 0)\n",
        "const fn g() -> f64 => scaled(1.0, 0)\n",
        "const fn h() -> i64 => either(1)\n",
        "const fn i() -> f64 => either(1.0)\n",
        "struct Lot { n: i64 }\n",
        "impl const fn mul_(lhs: Lot, rhs: i64) -> Lot\n",
        "    expect rhs > 0 raises \"order.price\"\n",
        "=> Lot(n: lhs.n * rhs)\n",
        "const fn j(lot: Lot) -> Lot => lot * 0\n",
    );
    assert_eq!(
        found(source),
        [
            "7 constraint/order.lot scaled(1, 0)",
            "9 constraint/order.lot either(1)",
            "15 constraint/order.price lot * 0",
        ]
    );
}

/// FN-20: a call is judged wherever it is written: in a constant, a default,
/// a test and the call an `eval` takes, and in an anonymous function.
#[test]
fn a_call_is_judged_wherever_it_is_written() {
    let source = concat!(
        "const fn lot(n: i64) -> i64\n",
        "    expect n > 0 raises \"order.lot\"\n",
        "=> n\n",
        "const C: i64 = lot(0)\n",
        "const fn d(n: i64 = lot(-1)) -> i64 => n\n",
        "const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "const fn e() -> i64 => apply(fn(x) => x + lot(-2))\n",
        "test t {\n",
        "    assert lot(-3) == 1\n",
        "    assert eval clipped(price: [1.0], floor: [1.0], scale: 0.0) == [1.0]\n",
        "}\n",
    );
    assert_eq!(
        found(source),
        [
            "4 constraint/order.lot lot(0)",
            "5 constraint/order.lot lot(-1)",
            "7 constraint/order.lot lot(-2)",
            "9 constraint/order.lot lot(-3)",
            "10 constraint/numeric.out_of_range eval clipped(price: [1.0], floor: [1.0], scale: 0.0)",
        ]
    );
}

/// FN-20: enum members, strings and lists are constants a line can read.
#[test]
fn a_line_reads_constants_of_other_types() {
    let source = concat!(
        "enum Side { none, buy }\n",
        "const fn sent(side: Side, name: str, sizes: list<i64>) -> i64\n",
        "    expect side != Side.none raises \"order.lot\"\n",
        "    expect len(name) > 0 raises \"order.price\"\n",
        "    expect len(sizes) < 3 raises \"order.floor\"\n",
        "=> 1\n",
        "const fn a() -> i64 => sent(Side.none, \"\", [])\n",
        "const fn b() -> i64 => sent(.buy, \"\", [])\n",
        "const fn c() -> i64 => sent(.buy, \"x\", [1, 2, 3])\n",
        "const fn d() -> i64 => sent(.buy, \"x\", [1, 2])\n",
    );
    assert_eq!(
        found(source),
        [
            "7 constraint/order.lot sent(Side.none, \"\", [])",
            "8 constraint/order.price sent(.buy, \"\", [])",
            "9 constraint/order.floor sent(.buy, \"x\", [1, 2, 3])",
        ]
    );
}

/// LEX-12, UNIT-13: a line that reads a zone, whose check and whose offset
/// are the run's provider's, is evaluated nowhere where the call is compiled;
/// a condition with no parameter is otherwise evaluated for each call.
#[test]
fn a_line_that_reads_a_zone_is_left_to_the_run() {
    let source = concat!(
        "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
        "const fn guarded(n: i64) -> i64\n",
        "    expect opens == @2026-09-03T10:30[Europe/London] raises \"order.lot\"\n",
        "=> n\n",
        "const fn closed(n: i64) -> i64\n",
        "    expect 1 > 2 raises \"order.price\"\n",
        "=> n\n",
        "const fn f(n: i64) -> i64 => guarded(1) + closed(n)\n",
    );
    assert_eq!(found(source), ["8 constraint/order.price closed(n)"]);
}

/// FN-20, TYPE-12, UNIT-8: a `null` is judged by the type the input has at
/// the call: of an ordinary `V?` it is a constant, a `V?` of a generic
/// parameter, a struct with an `atomic` field and a `delta` of any type among
/// them; of any other it leaves the input out.
#[test]
fn a_null_is_judged_by_the_type_the_input_has() {
    let types = "struct Tree { children: atomic<list<Tree>> }
";
    for (generic, ty, call, rejects) in [
        ("<T>", "T?", "held<f64>(price, null)", true),
        ("", "Tree?", "held(price, null)", true),
        (
            "",
            "delta<rolling_window<f64, 5>>?",
            "held(price, null)",
            true,
        ),
        ("", "atomic<list<i64>?>?", "held(price, null)", false),
    ] {
        let source = format!(
            "{types}fn held{generic}(price: f64, w: {ty}) -> f64\n    \
             expect w != null raises \"order.floor\"\n\
             {{\n    when modified(price) && valid(price) {{ return price }}\n}}\n\
             fn f(price: f64) -> f64 => {call}\n"
        );
        let expected: Vec<_> = rejects
            .then(|| format!("7 constraint/order.floor {call}"))
            .into_iter()
            .collect();
        assert_eq!(found(&source), expected, "{ty}");
    }
}

/// UNIT-13, GEN-8c, FN-20: an argument is a constant by what it writes and not
/// by what its evaluation reaches: one that names a parameter, a local or a
/// connection, or needs a provider, is none though the value skips it.
#[test]
fn an_argument_that_reads_no_constant_is_none() {
    for function in [
        "const fn f(x: i64) -> result<i64, error> => stepped(if false { x } else { 0 })",
        "const fn f() -> result<i64, error> => stepped({\n    let a = 0\n    a\n})",
        "const fn f() -> result<i64, error> => stepped(if false && allowed(1) { 1 } else { 0 })",
        "fn f(price: f64) -> f64 => clipped(price, if false { price } else { -1.0 })",
    ] {
        assert_eq!(found(&format!("{function}\n")), NONE, "{function}");
    }
}

/// EXPR-2: arguments are evaluated in the order written, named ones too.
#[test]
fn arguments_are_evaluated_in_the_order_written() {
    let source = concat!(
        "const fn less(a: i64, b: i64) -> i64 => a - b\n",
        "const fn swapped(n: i64) -> i64 {\n",
        "    var x = n\n",
        "    return less(b: ({\n",
        "        x = 5\n",
        "        x\n",
        "    }), a: x)\n",
        "}\n",
        "const fn zero(n: i64) -> i64\n",
        "    expect swapped(n) == 0 raises \"order.lot\"\n",
        "=> n\n",
        "const fn other(n: i64) -> i64\n",
        "    expect swapped(n) != 0 raises \"order.price\"\n",
        "=> n\n",
        "const fn f() -> i64 => zero(1) + other(1)\n",
    );
    assert_eq!(found(source), ["15 constraint/order.price other(1)"]);
}

/// GEN-7j, CTRL-16: a branch that a test of a type selects is judged in the
/// instance that selects it, and in no other.
#[test]
fn a_branch_a_type_selects_is_judged_in_its_instance() {
    let source = concat!(
        "const fn by_type<T>(x: T) -> f64 {\n",
        "    if T is i64 { return rounded{places: -1}(1.0) }\n",
        "    return 1.0\n",
        "}\n",
        "const fn f() -> f64 => by_type(1)\n",
        "const fn g() -> f64 => by_type(1.0)\n",
    );
    assert_eq!(
        found(source),
        ["5 constraint/numeric.out_of_range by_type(1)"]
    );
}

/// FN-7, GEN-7: a call in an anonymous function that is called where it is
/// written is judged as one beside it is, in a generic body too.
#[test]
fn a_direct_anonymous_call_is_judged_in_its_instance() {
    let source = concat!(
        "const fn tidy<const P: i64>(x: f64) -> f64 => (fn(v: f64) -> f64 => rounded{places: P}(v))(x)\n",
        "const fn a() -> f64 => tidy<16>(1.0)\n",
        "const fn b() -> f64 => tidy<2>(1.0)\n",
        "const fn c(x: f64) -> f64 => (fn(v: f64) -> f64 => rounded{places: -1}(v))(x)\n",
        "operator scaled<T>(value: T, by: i64) -> T\n",
        "impl const fn scaled(value: i64, by: i64) -> i64\n",
        "    expect by > 0 raises \"order.lot\"\n",
        "=> value * by\n",
        "impl const fn scaled(value: f64, by: i64) -> f64 => value\n",
        "const fn either<T>(value: T) -> T requires T in {i64, f64} => (fn(v: T) -> T => scaled(v, 0))(value)\n",
        "const fn d() -> f64 => either(1.0)\n",
        "const fn e() -> i64 => either(1)\n",
    );
    assert_eq!(
        found(source),
        [
            "2 constraint/numeric.out_of_range tidy<16>(1.0)",
            "4 constraint/numeric.out_of_range rounded{places: -1}(v)",
            "12 constraint/order.lot either(1)",
        ]
    );
}

/// GEN-7 I2: a function whose own line or default calls what each instance
/// selects has no value a condition can take from its declaration.
#[test]
fn a_condition_takes_no_provisional_candidate() {
    let source = concat!(
        "operator scaled<T>(value: T) -> i64\n",
        "impl const fn scaled(value: i64) -> i64 => 1\n",
        "impl const fn scaled(value: f64) -> i64 => 0\n",
        "const fn lined<T>(value: T) -> i64 requires T in {i64, f64}\n",
        "    expect scaled(value) == 1 raises \"order.lot\"\n",
        "=> 0\n",
        "const fn asked(n: f64) -> f64\n",
        "    expect lined(n) == 1 raises \"order.price\"\n",
        "=> n\n",
        "const fn f() -> f64 => asked(1.0)\n",
    );
    assert_eq!(found(source), NONE);
}

/// ERR-9: a line whose code is reported where it is declared rejects no call.
#[test]
fn a_line_with_no_accepted_code_rejects_no_call() {
    for code in ["order.other", ""] {
        let source = format!(
            "const fn lot(n: i64) -> i64\n    expect n > 0 raises \"{code}\"\n=> n\n\
             const fn f() -> i64 => lot(0)\n"
        );
        let told = format!("2 name/error_code.unknown \"{code}\"");
        assert_eq!(found(&source), [told]);
    }
}

/// UNIT-8, GEN-7 I8: a default that a generic argument makes concrete is
/// judged at the call that leaves the argument out, in a body, in an instance
/// and in a constructor (TYPE-5); one a call gives an argument for is not.
#[test]
fn a_default_is_judged_where_a_call_leaves_it_out() {
    let source = concat!(
        "const fn tidy<const P: i64>(value: f64 = rounded{places: P}(1.0)) -> f64 => value\n",
        "const fn relay<const Q: i64>() -> f64 => tidy<Q>()\n",
        "struct Kept<const P: i64> { value: f64 = rounded{places: P}(1.0) }\n",
        "const fn a() -> f64 => tidy<2>()\n",
        "const fn b() -> f64 => tidy<16>()\n",
        "const fn c() -> f64 => tidy<16>(2.0)\n",
        "const fn d() -> f64 => relay<17>()\n",
        "const fn e() -> f64 => Kept<16>().value\n",
        "const fn g() -> f64 => Kept<16>(value: 1.0).value\n",
    );
    assert_eq!(
        found(source),
        [
            "5 constraint/numeric.out_of_range tidy<16>()",
            "7 constraint/numeric.out_of_range relay<17>()",
            "8 constraint/numeric.out_of_range Kept<16>()",
        ]
    );
}

/// UNIT-8, GEN-6: a function that a condition calls takes the default it
/// leaves out, one its operator owns or a generic argument decides among
/// them, and is run as its instance has it (GEN-7).
#[test]
fn a_condition_takes_the_defaults_its_calls_leave_out() {
    let source = concat!(
        "operator score{by: i64 = 3}(value: i64) -> i64\n",
        "impl const fn score{by: i64}(value: i64) -> i64 => value * by\n",
        "const fn plus<const P: i64>(value: i64, more: i64 = P + 1) -> i64 => value + more\n",
        "operator kind<T>(value: T) -> i64\n",
        "impl const fn kind(value: i64) -> i64 => 1\n",
        "impl const fn kind(value: f64) -> i64 => 2\n",
        "const fn kinds<T>(value: T) -> i64 requires T in {i64, f64} => kind(value)\n",
        "const fn a(n: i64) -> i64 expect score(n) > 5 raises \"order.lot\" => n\n",
        "const fn b(n: i64) -> i64 expect plus<2>(n) > 5 raises \"order.lot\" => n\n",
        "const fn c(n: f64) -> f64 expect kinds(n) == 1 raises \"order.lot\" => n\n",
        "const fn f() -> i64 => a(1) + a(2) + b(2) + b(3)\n",
        "const fn g() -> f64 => c(1.0)\n",
    );
    assert_eq!(
        found(source),
        [
            "11 constraint/order.lot a(1)",
            "11 constraint/order.lot b(2)",
            "12 constraint/order.lot c(1.0)",
        ]
    );
}

/// FN-20: "the first line, in the order written, whose condition is false":
/// where this compiler does not work out a line, no later one speaks for it.
/// UNIT-13, COLL-1, CTRL-6: a recursion that ends is run, `len` counts
/// characters, and a `switch` is run. One past the reader's depth is not.
#[test]
fn a_line_not_worked_out_ends_the_search() {
    let source = concat!(
        "const fn count(n: i64) -> i64 {\n",
        "    if n <= 0 { return 0 }\n",
        "    return 1 + count(n - 1)\n",
        "}\n",
        "const fn ranked(n: i64) -> i64 {\n",
        "    switch n {\n",
        "        case 1:\n",
        "            return 10\n",
        "        default:\n",
        "            return 0\n",
        "    }\n",
        "}\n",
        "const fn deep(n: i64) -> i64\n",
        "    expect count(n) > 5 raises \"order.lot\"\n",
        "    expect n > 5 raises \"order.price\"\n",
        "=> n\n",
        "const fn short(name: str) -> str\n",
        "    expect len(name) < 2 raises \"order.lot\"\n",
        "    expect name == \"\" raises \"order.price\"\n",
        "=> name\n",
        "const fn rank(n: i64) -> i64\n",
        "    expect ranked(n) > 5 raises \"order.lot\"\n",
        "    expect n > 5 raises \"order.price\"\n",
        "=> n\n",
        "const fn a() -> i64 => deep(1) + deep(6) + deep(1000)\n",
        "const fn b() -> str => short(\"\u{65e5}\u{672c}\")\n",
        "const fn c() -> i64 => rank(1) + rank(2)\n",
    );
    assert_eq!(
        found_deep(source),
        [
            "25 constraint/order.lot deep(1)",
            "26 constraint/order.lot short(\"\u{65e5}\u{672c}\")",
            "27 constraint/order.price rank(1)",
            "27 constraint/order.lot rank(2)",
        ]
    );
}

/// NATIVE-7: a condition needs a provider through what it calls: not through
/// a default the call gives an argument for, nor a function only named.
#[test]
fn a_provider_is_needed_by_what_is_called() {
    let source = concat!(
        "native const fn preset() -> i64\n",
        "const fn helper(n: i64 = preset()) -> i64 => n\n",
        "const fn ignored(by: const fn(i64) -> bool, n: i64) -> i64 => n\n",
        "const fn applied(by: const fn(i64) -> bool, n: i64) -> bool => n > 0 && by(n)\n",
        "const fn a(n: i64) -> i64 expect helper(n) > 0 raises \"order.lot\" => n\n",
        "const fn b(n: i64) -> i64 expect n > 0 && helper() > 0 raises \"order.lot\" => n\n",
        "const fn c(n: i64) -> i64 expect ignored(allowed, n) > 0 raises \"order.lot\" => n\n",
        "const fn d(n: i64) -> i64 expect applied(allowed, n) raises \"order.lot\" => n\n",
        "const fn f() -> i64 => a(0) + b(0) + c(0) + d(0)\n",
    );
    assert_eq!(
        found(source),
        ["9 constraint/order.lot a(0)", "9 constraint/order.lot c(0)"]
    );
}

/// CTRL-6, ERR-9: a `switch` that selects no case and has no `default` fails
/// (`switch.unmatched`), so what follows it gives the condition no value.
#[test]
fn a_switch_that_selects_nothing_fails() {
    let source = concat!(
        "const fn only(n: i64) -> i64 {\n",
        "    switch n {\n",
        "        case 1:\n",
        "            return 1\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "const fn lot(n: i64) -> i64\n",
        "    expect only(n) > 0 raises \"order.lot\"\n",
        "    expect n < 9 raises \"order.price\"\n",
        "=> n\n",
        "const fn f() -> i64 => lot(1) + lot(2) + lot(9)\n",
    );
    assert_eq!(found(source), ["12 constraint/order.price lot(9)"]);
}

/// NATIVE-7, TYPE-5, GEN-7: a provider asked by the default of a field left
/// out, or by the default that one application of two selects, leaves the
/// line without a value, in a part that its evaluation skips too.
#[test]
fn a_provider_is_found_in_the_defaults_left_out() {
    let source = concat!(
        "struct Kept { fine: bool = allowed(1) }\n",
        "const fn asks<T>() -> bool => if T is f64 { allowed(1) } else { true }\n",
        "const fn chosen<T>(value: T, fine: bool = asks<T>()) -> bool => fine\n",
        "const fn a(n: i64) -> i64 expect n > 0 && Kept().fine raises \"order.lot\" => n\n",
        "const fn b(n: i64) -> i64 expect n > 0 && Kept(fine: true).fine raises \"order.lot\" => n\n",
        "const fn c(n: i64) -> i64\n",
        "    expect n > 0 && chosen(1) && chosen(1.0) raises \"order.lot\"\n",
        "=> n\n",
        "const fn d(n: i64) -> i64 expect n > 0 && chosen(1) raises \"order.lot\" => n\n",
        "const fn f() -> i64 => a(0) + b(0) + c(0) + d(0)\n",
    );
    assert_eq!(
        found(source),
        [
            "10 constraint/order.lot b(0)",
            "10 constraint/order.lot d(0)"
        ]
    );
}

/// FN-20, NATIVE-7: a line that asks a provider has no value here whatever
/// else of it is not worked out, so the line after it is judged.
#[test]
fn a_provider_passes_a_line_whose_argument_is_not_worked_out() {
    let source = concat!(
        "const fn count(n: i64) -> i64 {\n",
        "    if n <= 0 { return 0 }\n",
        "    return 1 + count(n - 1)\n",
        "}\n",
        "const fn lot(n: i64, size: i64) -> i64\n",
        "    expect allowed(n) raises \"order.lot\"\n",
        "    expect size > 0 raises \"order.price\"\n",
        "=> n\n",
        "const fn f() -> i64 => lot(count(1000), 0)\n",
    );
    assert_eq!(
        found_deep(source),
        ["9 constraint/order.price lot(count(1000), 0)"]
    );
}

/// FN-20, UNIT-13: exhausting the first line's steps stops the search.
/// With enough steps the same second line rejects at the making call.
#[test]
fn an_exhausted_condition_stops_before_the_next_code() {
    let source = r#"const fn counted(n: i64) -> bool {
    var count = 0
    for i in 0..<n { count += i }
    return count >= 0
}
const fn bounded(n: i64) -> i64
    expect counted(n) raises "order.lot"
    expect false raises "order.price"
=> n
const fn f() -> i64 => bounded(70000) + bounded(1)
"#;
    assert_eq!(found(source), ["10 constraint/order.price bounded(1)"]);
}

/// FN-20, UNIT-13: a line that copies more text than a root may stops the
/// search as one that spends its steps does, though the argument alone fits.
#[test]
fn a_condition_that_copies_too_much_text_stops_before_the_next_code() {
    let long = "a".repeat(40_000);
    let source = format!(
        "const fn bounded(text: str) -> i64\n    \
             expect text == text raises \"order.lot\"\n    \
             expect false raises \"order.price\"\n\
         => 1\n\
         const fn f() -> i64 => bounded(\"{long}\") + bounded(\"a\")\n"
    );
    assert_eq!(found(&source), ["5 constraint/order.price bounded(\"a\")"]);
}

/// UNIT-13, FN-20: functions that call each other run until they end, a
/// generic one as its instance has it (GEN-7), with their own lines: one that
/// is false on the way fails the condition (ERR-9). One that never ends
/// stops at the reader's bounds, and no later line speaks for it.
#[test]
fn a_condition_runs_a_recursion() {
    let source = concat!(
        "const fn even(n: i64) -> bool => if n == 0 { true } else { odd(n - 1) }\n",
        "const fn odd(n: i64) -> bool => if n == 0 { false } else { even(n - 1) }\n",
        "const fn times<T>(value: T, n: i64) -> i64 => if n <= 0 { 0 } else { 1 + times(value, n - 1) }\n",
        "const fn down(n: i64) -> i64\n",
        "    expect n != 2 raises \"order.floor\"\n",
        "=> if n <= 0 { 0 } else { down(n - 1) }\n",
        "const fn endless(n: i64) -> i64 => endless(n + 1)\n",
        "const fn a(n: i64) -> i64 expect even(n) raises \"order.lot\" => n\n",
        "const fn b(n: i64) -> i64 expect times(true, n) > 2 raises \"order.lot\" => n\n",
        "const fn c(n: i64) -> i64\n",
        "    expect down(n) > 0 raises \"order.lot\"\n",
        "    expect n < 0 raises \"order.price\"\n",
        "=> n\n",
        "const fn d(n: i64) -> i64\n",
        "    expect endless(n) > 0 raises \"order.lot\"\n",
        "    expect n < 0 raises \"order.price\"\n",
        "=> n\n",
        "const fn f() -> i64 => a(3) + a(4) + b(2) + b(3)\n",
        "const fn g() -> i64 => c(1) + c(3) + d(1)\n",
    );
    assert_eq!(
        found_deep(source),
        [
            "18 constraint/order.lot a(3)",
            "18 constraint/order.lot b(2)",
            "19 constraint/order.lot c(1)",
            "19 constraint/order.price c(3)",
        ]
    );
}

/// GEN-13: the instances a condition's calls ask for may never end, in a part
/// no evaluation reaches; the check does.
#[test]
fn a_condition_whose_instances_never_end_is_left_to_the_run() {
    let source = concat!(
        "const fn grown<const N: i64>(n: i64) -> bool =>\n",
        "    if n > 100 { grown<N + 1>(n) } else { n > 0 }\n",
        "const fn lot(n: i64) -> i64\n",
        "    expect grown<0>(n) raises \"order.lot\"\n",
        "=> n\n",
        "const fn f() -> i64 => lot(0)\n",
    );
    let found = found(source);
    assert!(
        !found.iter().any(|told| told.contains("order.lot")),
        "{found:?}"
    );
}

/// TYPE-8, FN-20 compare the type in each box before comparing values.
#[test]
fn boxed_constant_types() {
    assert_eq!(
        found(
            r#"const fn must_equal(a: any, b: any) -> i64
    expect a == b raises "order.lot"
=> 1
const fn must_differ(a: any, b: any) -> i64
    expect a != b raises "order.price"
=> 1
const fn silent_accept() -> i64 => must_equal(1, 1.0)
const fn false_reject() -> i64 => must_differ(1, 1.0)
const fn same() -> i64 => must_equal(1, 1) + must_differ(1.0, 1.0)
const fn reverse() -> i64 => must_equal(1.0, 1)
const INT_BOX: any = 1
const FLOAT_BOX: any = 1.0
const fn named() -> i64 => must_equal(INT_BOX, FLOAT_BOX)
const fn numeric(a: i64, b: f64) -> i64
    expect a == b raises "order.price"
=> 1
const fn unboxed() -> i64 => numeric(1, 1.0)
"#
        ),
        [
            "7 constraint/order.lot must_equal(1, 1.0)",
            "9 constraint/order.price must_differ(1.0, 1.0)",
            "10 constraint/order.lot must_equal(1.0, 1)",
            "13 constraint/order.lot must_equal(INT_BOX, FLOAT_BOX)"
        ]
    );
}

/// FN-20, NATIVE-7 skip a line reading an open capture or callback.
#[test]
fn later_lines_after_callable_reads() {
    assert_eq!(
        found(
            r#"const fn via_lambda(a: i64, b: i64) -> i64
    expect (fn() -> bool => a > 0)() raises "order.lot"
    expect b > 0 raises "order.price"
=> a + b
const fn via_callback(by: const fn(i64) -> bool, lot: i64) -> i64
    expect by(1) raises "order.lot"
    expect lot > 0 raises "order.price"
=> lot
const fn unchecked(n: i64, cb: const fn(i64) -> bool) -> i64 =>
    via_lambda(n, 0) + via_callback(cb, 0) + via_callback(allowed, 0)
"#
        ),
        [
            "10 constraint/order.price via_lambda(n, 0)",
            "10 constraint/order.price via_callback(cb, 0)",
            "10 constraint/order.price via_callback(allowed, 0)"
        ]
    );
}

/// FN-20, NATIVE-7: forwarding a native callback asks its provider only
/// where the receiving helper calls it. A nested function can call it too.
#[test]
fn supplied_callbacks_follow_their_uses() {
    assert_eq!(
        found(
            r#"const fn ignored(by: const fn(i64) -> bool) -> bool => false
const fn applied(by: const fn(i64) -> bool) -> bool => by(1)
const fn test_ignore(by: const fn(i64) -> bool) -> i64
    expect ignored(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn test_apply(by: const fn(i64) -> bool) -> i64
    expect applied(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn nested(by: const fn(i64) -> bool) -> i64
    expect (fn() -> bool => by(1))() raises "order.lot"
    expect false raises "order.price"
=> 1
const fn use_all(cb: const fn(i64) -> bool) -> i64 =>
    test_ignore(allowed) + test_apply(allowed) + nested(allowed) + nested(cb)
"#
        ),
        [
            "16 constraint/order.lot test_ignore(allowed)",
            "16 constraint/order.price test_apply(allowed)",
            "16 constraint/order.price nested(allowed)",
            "16 constraint/order.price nested(cb)"
        ]
    );
}

/// FN-20, NATIVE-7: a native handed from helper to helper asks its provider
/// only where the last one calls it: as it is, in a lambda, and through a
/// helper that hands it to itself (FN-17).
#[test]
fn forwarded_callbacks_follow_their_uses() {
    assert_eq!(
        found(
            r#"const fn ignored(by: const fn(i64) -> bool) -> bool => false
const fn applied(by: const fn(i64) -> bool) -> bool => by(1)
const fn relay(by: const fn(i64) -> bool) -> bool => ignored(by)
const fn relay_call(by: const fn(i64) -> bool) -> bool => applied(by)
const fn wrapped(by: const fn(i64) -> bool) -> bool => ignored(fn(x: i64) -> bool => by(x))
const fn wrapped_call(by: const fn(i64) -> bool) -> bool => applied(fn(x: i64) -> bool => by(x))
const fn again(by: const fn(i64) -> bool, n: i64) -> bool => if n <= 0 { false } else { again(by, n - 1) }
const fn again_call(by: const fn(i64) -> bool, n: i64) -> bool => if n <= 0 { by(n) } else { again_call(by, n - 1) }
const fn checked(by: const fn(i64) -> bool) -> i64
    expect relay(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn checked_call(by: const fn(i64) -> bool) -> i64
    expect relay_call(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn lambda_call(by: const fn(i64) -> bool) -> i64
    expect wrapped_call(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn repeated(by: const fn(i64) -> bool) -> i64
    expect again(by, 2) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn repeated_call(by: const fn(i64) -> bool) -> i64
    expect again_call(by, 2) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn both(by: const fn(i64) -> bool) -> i64
    expect relay(by) || relay_call(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn lambda(by: const fn(i64) -> bool) -> i64
    expect wrapped(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn a() -> i64 => checked(allowed) + checked_call(allowed)
const fn b() -> i64 => lambda(allowed) + lambda_call(allowed) + both(allowed)
const fn c() -> i64 => repeated(allowed) + repeated_call(allowed)
"#
        ),
        [
            "37 constraint/order.lot checked(allowed)",
            "37 constraint/order.price checked_call(allowed)",
            "38 constraint/order.lot lambda(allowed)",
            "38 constraint/order.price lambda_call(allowed)",
            "38 constraint/order.price both(allowed)",
            "39 constraint/order.lot repeated(allowed)",
            "39 constraint/order.price repeated_call(allowed)",
        ]
    );
}

/// FN-14, FN-17, FN-20: a lambda that is called names the function
/// parameters of where it is written, at any slot of theirs, and not those of
/// its caller nor its own inputs. A native it only hands on is not asked
/// (NATIVE-7).
#[test]
fn a_called_lambda_keeps_the_functions_around_it() {
    assert_eq!(
        found(
            r#"const fn ignored(by: const fn(i64) -> bool) -> bool => false
const fn applied(by: const fn(i64) -> bool) -> bool => by(1)
const fn is_under(x: i64) -> bool => x < 0
const fn relay_late(n: i64, by: const fn(i64) -> bool) -> bool => applied(fn(x: i64) -> bool => ignored(by))
const fn relay_first(by: const fn(i64) -> bool) -> bool => applied(fn(x: i64) -> bool => by(x))
const fn relay_twice(by: const fn(i64) -> bool) -> bool => relay_first(fn(x: i64) -> bool => by(x))
const fn late(by: const fn(i64) -> bool) -> i64
    expect relay_late(0, by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn first(by: const fn(i64) -> bool) -> i64
    expect relay_first(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn nested(by: const fn(i64) -> bool) -> i64
    expect relay_twice(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn a() -> i64 => late(allowed) + late(is_under)
const fn b() -> i64 => first(is_under) + first(allowed)
const fn c() -> i64 => nested(is_under) + nested(allowed)
"#
        ),
        [
            "19 constraint/order.lot late(allowed)",
            "19 constraint/order.lot late(is_under)",
            "20 constraint/order.lot first(is_under)",
            "20 constraint/order.price first(allowed)",
            "21 constraint/order.lot nested(is_under)",
            "21 constraint/order.price nested(allowed)",
        ]
    );
}

/// FN-20, TYPE-8, TYPE-14 distinguish absent boxes and generic payloads.
#[test]
fn boxed_optional_and_generic_values() {
    let source = r#"const OPT: i64? = null
const fn absent(a: any?) -> i64
    expect a == null raises "order.lot"
=> 1
const fn present(a: any?) -> i64
    expect a != null raises "order.price"
=> 1
const fn same_as<const N: any>(a: any) -> i64
    expect a == N raises "order.lot"
=> 1
const fn both<const M: any, const N: any>() -> i64
    expect M == N raises "order.price"
=> 1
const fn optional() -> i64 => absent(OPT) + present(OPT)
const fn one() -> i64 => same_as<1>(1) + same_as<1>(1.0)
const fn two() -> i64 => both<1, 1.0>() + both<1, 1>()
const SOME: i64? = 1
const fn payload(a: any?, b: any?) -> i64
    expect a == b raises "order.lot"
=> 1
const fn values() -> i64 => payload(SOME, 1) + payload(SOME, 1.0)
const TEXT: str? = null
const fn nullable() -> i64 => both<OPT, OPT>() + both<OPT, TEXT>() + both<SOME, 1>()
"#;
    assert_eq!(
        found(source),
        [
            "14 constraint/order.price present(OPT)",
            "15 constraint/order.lot same_as<1>(1.0)",
            "16 constraint/order.price both<1, 1.0>()",
            "21 constraint/order.lot payload(SOME, 1.0)",
            "23 constraint/order.price both<OPT, TEXT>()",
            "23 constraint/order.price both<SOME, 1>()",
        ]
    );
}

/// FN-20, NATIVE-7: a callback's captures and supplied arguments determine
/// whether its condition has a compile-time value.
#[test]
fn callback_arguments_and_defaults() {
    let source = r#"const fn via_callback(by: const fn(i64) -> bool, lot: i64) -> i64
    expect by(1) raises "order.lot"
    expect lot > 0 raises "order.price"
=> lot
const fn lambdas(n: i64, cb: const fn(i64) -> bool) -> i64 =>
    via_callback(fn(x: i64) -> bool => n > 0, 0) +
    via_callback(fn(x: i64) -> bool => cb(x), 0) +
    via_callback(fn(x: i64) -> bool => allowed(x), 0)
native const fn native_val() -> i64
const fn check(x: i64, y: i64 = native_val()) -> bool => false
const fn supplied(by: const fn(i64, i64) -> bool) -> i64
    expect by(1, 2) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn apply(f: const fn(i64) -> bool) -> bool => f(1)
const fn higher(by: const fn(i64) -> bool) -> i64
    expect by(1) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn test_calls() -> i64 => supplied(check) + higher(fn(x: i64) -> bool => apply(allowed))
const fn closed() -> i64 => higher(fn(x: i64) -> bool => x < 0)
"#;
    assert_eq!(
        found(source),
        [
            "6 constraint/order.price via_callback(fn(x: i64) -> bool => n > 0, 0)",
            "7 constraint/order.price via_callback(fn(x: i64) -> bool => cb(x), 0)",
            "8 constraint/order.price via_callback(fn(x: i64) -> bool => allowed(x), 0)",
            "20 constraint/order.lot supplied(check)",
            "20 constraint/order.price higher(fn(x: i64) -> bool => apply(allowed))",
            "21 constraint/order.lot higher(fn(x: i64) -> bool => x < 0)",
        ]
    );
}

/// FN-17, FN-18, FN-20: callback positions omit configuration. Only
/// defaults the call actually uses can ask a provider (NATIVE-7, UNIT-8).
#[test]
fn configured_callbacks() {
    let source = r#"native const fn native_val() -> i64
const fn below{limit: i64 = 10}(x: i64 = 20) -> bool => x < limit
const fn above{limit: i64 = 10}(x: i64 = 5) -> bool => x < limit
const fn needs{limit: i64 = native_val()}(x: i64) -> bool => x < limit
const fn skips{limit: i64 = 10}(x: i64 = native_val()) -> bool => false
const fn checked(by: const fn(i64) -> bool, n: i64) -> i64
    expect by(n) raises "order.lot"
    expect n > 0 raises "order.price"
=> n
const fn calls() -> i64 =>
    checked(below, 5) + checked(above, 20) + checked(needs, 0) + checked(skips, 0)
const fn apply(by: const fn(i64) -> bool) -> bool => by(5)
const fn relay(by: const fn(i64) -> bool) -> i64
    expect apply(by) raises "order.lot"
    expect false raises "order.price"
=> 1
const fn passed() -> i64 => relay(skips) + relay(needs)
"#;
    assert_eq!(
        found(source),
        [
            "11 constraint/order.lot checked(above, 20)",
            "11 constraint/order.price checked(needs, 0)",
            "11 constraint/order.lot checked(skips, 0)",
            "17 constraint/order.lot relay(skips)",
            "17 constraint/order.price relay(needs)",
        ]
    );
}

/// COLL-1, TYPE-8, FN-20: len returns an i64 even through a callback.
#[test]
fn length_callback() {
    let source = r#"const fn measured(by: const fn(str) -> i64, expected: any) -> i64
    expect by("abc") == expected raises "order.lot"
=> 1
const fn calls() -> i64 => measured(len, 3) + measured(len, 3.0)
"#;
    assert_eq!(found(source), ["4 constraint/order.lot measured(len, 3.0)"]);
}

/// FN-20, UNIT-13, CTRL-12: bind both names and stop at the first false line.
/// CTRL-17, FN-15: rebind a local copy. The caller gives a read-only parameter.
#[test]
fn a_condition_loops_over_dictionary_entries() {
    let source = r#"const fn total(input: dict<str, i64>) -> i64 {
    var book = input
    var sum = 0
    for name, size in book {
        book = {"other": 99}
        if name == "a" { sum += size }
        sum += size
    }
    return sum
}
const fn first(n: i64, book: dict<str, i64>) -> i64
    expect total(book) >= n raises "order.lot"
    expect n < 0 raises "order.price"
=> n
const fn a() -> i64 => first(1, {"a": 0})
const fn b() -> i64 => first(5, {"a": 2, "b": 1})
const fn c() -> i64 => first(1, {:})
const fn d(book: dict<str, i64>) -> i64 => first(1, book)
"#;
    assert_eq!(
        found_deep(source),
        [
            r#"15 constraint/order.lot first(1, {"a": 0})"#,
            r#"16 constraint/order.price first(5, {"a": 2, "b": 1})"#,
            "17 constraint/order.lot first(1, {:})",
            "18 constraint/order.price first(1, book)",
        ]
    );
}

/// FN-20, EXPR-9, CTRL-12, COLL-1: keys that coincide only at the call
/// give one pass and count once. The last dictionary value wins.
#[test]
fn a_condition_counts_distinct_members_and_keys() {
    let source = r#"const fn sum(items: set<i64>) -> i64 {
    var value = 0
    for item in items { value += item }
    return value
}
const fn last(book: dict<i64, i64>) -> i64 {
    for key, value in book { return key + value }
    return 0
}
const fn sized_book(n: i64) -> i64
    expect len({n, 2}) == 1 raises "order.floor"
    expect sum({n, 2}) == 2 raises "order.floor"
    expect len({n: 3, 2: 4}) == 1 raises "order.floor"
    expect last({n: 3, 2: 4}) != 6 raises "order.lot"
=> n
const fn positive(items: set<i64>) -> i64
    expect sum(items) > 0 raises "order.price"
=> 0
const fn a() -> i64 => sized_book(2) + sized_book(3)
const fn b() -> i64 => positive({-2, 1}) + positive({,}) + positive({1,})
"#;
    assert_eq!(
        found_deep(source),
        [
            "19 constraint/order.lot sized_book(2)",
            "19 constraint/order.floor sized_book(3)",
            "20 constraint/order.price positive({-2, 1})",
            "20 constraint/order.price positive({,})",
        ]
    );
}

/// FN-20, TYPE-8: equal contents in different boxes are distinct keys,
/// including when a box is a field of a key.
#[test]
fn boxed_keys_keep_their_payload_types() {
    let source = r#"const NUMBERS: list<i64> = []
const WORDS: list<str> = []
struct Wrapped { item: any }
const fn members(a: any, b: any) -> set<any> => {a, b}
const fn entries(a: any, b: any) -> dict<Wrapped, i64> =>
    {Wrapped(item: a): 1, Wrapped(item: b): 2}
const fn distinct(a: any, b: any) -> i64
    expect len(members(a, b)) == 2 raises "order.lot"
    expect len(entries(a, b)) == 2 raises "order.floor"
    expect false raises "order.price"
=> 1
const fn check_boxes() -> i64 => distinct(NUMBERS, WORDS) + distinct(NUMBERS, NUMBERS)
"#;
    assert_eq!(
        found_deep(source),
        [
            "12 constraint/order.price distinct(NUMBERS, WORDS)",
            "12 constraint/order.lot distinct(NUMBERS, NUMBERS)",
        ]
    );
}

/// TYPE-1, FN-20, ERR-9: inserting an unstable box fails the evaluation
/// of that line. It cannot hide a later false line.
#[test]
fn unstable_boxed_keys_fail_at_insertion() {
    let source = r#"const fn bad_set(x: any) -> i64
    expect len({x,}) == 0 raises "order.lot"
    expect false raises "order.price"
=> 1
const fn bad_dict(x: any) -> i64
    expect len({x: 1}) == 0 raises "order.floor"
    expect false raises "order.price"
=> 1
const FLOATS: list<f64> = []
const fn check_set() -> i64 => bad_set(1.0) + bad_set(1)
const fn check_dict() -> i64 => bad_dict(1.0) + bad_dict(FLOATS)
"#;
    assert_eq!(
        found_deep(source),
        [
            "10 constraint/order.price bad_set(1.0)",
            "10 constraint/order.lot bad_set(1)",
            "11 constraint/order.price bad_dict(1.0)",
            "11 constraint/order.price bad_dict(FLOATS)",
        ]
    );
}

/// TYPE-25, FN-20: the id alone distinguishes items. Until the reader
/// projects nested keys it must leave this comparison to the run.
#[test]
fn a_projected_collection_inside_a_key_is_not_compared_by_all_fields() {
    let source = r#"struct Item {
    id: i64
    quantity: i64
}
struct Bucket { items: set<Item with key {.id}> }
const fn same(a: Bucket, b: Bucket) -> i64
    expect len({a, b}) == 1 raises "order.lot"
=> 1
const fn trial() -> i64 => same(
    Bucket(items: {Item(id: 1, quantity: 2),}),
    Bucket(items: {Item(id: 1, quantity: 3),})
)
"#;
    assert_eq!(found_deep(source), NONE);
}

/// FN-20, EXPR-7, TYPE-8: the index and the stored key box the same
/// values. Only a missing key or a true condition reaches the second line.
#[test]
fn dictionary_lookup_boxes_the_index_like_the_key() {
    let source = r#"struct Wrapped { item: any }
const fn nested(book: dict<Wrapped, i64>) -> i64
    expect book[Wrapped(item: 1)] > 0 raises "order.lot"
    expect false raises "order.price"
=> 1
const fn direct(book: dict<any, i64>, key: any) -> i64
    expect book[key] > 0 raises "order.floor"
    expect false raises "order.price"
=> 1
const fn a() -> i64 => nested({Wrapped(item: 1): 0})
const fn b() -> i64 => direct({1: 0}, 1)
const fn c() -> i64 => direct({1: 0}, "1")
const fn d() -> i64 => nested({Wrapped(item: 1): 2})
"#;
    assert_eq!(
        found_deep(source),
        [
            "10 constraint/order.lot nested({Wrapped(item: 1): 0})",
            "11 constraint/order.floor direct({1: 0}, 1)",
            r#"12 constraint/order.price direct({1: 0}, "1")"#,
            "13 constraint/order.price nested({Wrapped(item: 1): 2})",
        ]
    );
}

/// TYPE-1, GEN-2, FN-20: the two batches have the same fields and
/// declaration. Their concrete type arguments distinguish the keys.
#[test]
fn abstract_keys_keep_the_concrete_struct_arguments() {
    let source = r#"abstract struct Base {}
struct Batch<T> : Base { items: list<T> }
const fn batches(a: Base, b: Base) -> set<Base> => {a, b}
const fn distinct(a: Base, b: Base) -> i64
    expect len(batches(a, b)) == 2 raises "order.lot"
    expect false raises "order.price"
=> 1
const NUMBERS: Batch<i64> = Batch<i64>(items: [])
const WORDS: Batch<str> = Batch<str>(items: [])
const fn trial() -> i64 => distinct(NUMBERS, WORDS) + distinct(NUMBERS, NUMBERS)
"#;
    assert_eq!(
        found_deep(source),
        [
            "10 constraint/order.price distinct(NUMBERS, WORDS)",
            "10 constraint/order.lot distinct(NUMBERS, NUMBERS)",
        ]
    );
}

/// TYPE-3, GEN-13, FN-20: a line reads the field of a child given for its
/// parent by the field's name. `Solid` has `area` second, `Shape` first (#5750).
#[test]
fn a_line_reads_the_field_of_a_child_given_for_its_parent() {
    let source = r#"abstract struct Priced { price: f64 }
abstract struct Shape { area: f64 }
struct Solid : Priced, Shape { depth: f64 }
const FLAT: Solid = Solid(price: 1.0, area: 0.0, depth: 1.0)
const FULL: Solid = Solid(price: 0.0, area: 1.0, depth: 1.0)
const fn area<const s: Shape>() -> f64
    expect s.area > 0.0 raises "order.lot"
=> s.area
const fn flat() -> f64 => area<FLAT>()
const fn full() -> f64 => area<FULL>()
"#;
    assert_eq!(found(source), ["9 constraint/order.lot area<FLAT>()"]);
}
