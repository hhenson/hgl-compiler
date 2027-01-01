//! Constant comparisons of two scalars, and of two members of an enum, by the
//! `compare_` that is selected in scope (GEN-5, OPS-12, hgl-compiler#5429).

use crate::common;

use common::{Checked, check};

const NONE: [&str; 0] = [];

/// A call whose result type says what its generic argument came to. A case
/// starts on line 5.
const SHARED: &str = "module m
struct Truth<const B: bool> { value: i64 }
native const fn flag<const B: bool>() -> Truth<B>
enum Tone { dark, light }
";

const GREATER: &str = "impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .greater\n";

fn case(text: &str) -> Checked {
    check(&[("m.hgl", &format!("{SHARED}{text}"))])
}

/// Checks that each comparison comes to the value beside it.
fn holds(declared: &str, cases: &[(&str, bool)]) {
    let mut text = declared.to_string();
    for (index, (comparison, value)) in cases.iter().enumerate() {
        text += &format!("const fn c{index}() -> Truth<{value}> => flag<({comparison})>()\n");
    }
    let checked = case(&text);
    assert_eq!(checked.summary(), NONE, "{declared}{}", checked.report);
}

/// The generic arguments of each instance of `told` of module `m`, which each
/// call of it is a request for.
fn told_keys(checked: &Checked) -> Vec<String> {
    let program = &checked.program;
    common::monomorphise(program);
    let module = program.modules.iter().position(|unit| unit.path == "m");
    let module = module.expect("the module is there");
    let told = (program.modules[module].declarations.iter())
        .position(|declaration| declaration.name == "told")
        .expect("`told` is declared");
    let made = program.instances().of_declaration((module, told)).to_vec();
    (made.into_iter())
        .map(|id| format!("{:?}", program.instance(id).key().generics))
        .collect()
}

/// OPS-12: the outcome of the selected `compare_` decides each comparison.
#[test]
fn an_argument_compares_scalars_by_the_declared_candidate() {
    holds(
        GREATER,
        &[
            ("1 < 2", false),
            ("1 <= 2", false),
            ("2 > 2", true),
            ("1 >= 2", true),
            ("!(1 < 2)", true),
            ("1 < 2 || 2 > 2", true),
            // Core's own `==` of two numbers is the more specific.
            ("1 == 1", true),
            ("1 != 1", false),
            // No candidate takes these.
            ("1.0 < 2.0", true),
            ("1 < 2.0", true),
            ("\"a\" < \"b\"", true),
        ],
    );
    holds(
        "impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent\n",
        &[
            ("\"a\" == \"b\"", true),
            ("\"a\" != \"b\"", false),
            ("\"a\" < \"b\"", false),
            ("\"b\" <= \"a\"", true),
            ("1 < 2", true),
        ],
    );
    holds(
        "impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult => .less\n",
        &[
            ("Tone.dark < Tone.dark", true),
            ("Tone.dark == Tone.dark", false),
            ("Tone.light != Tone.light", true),
        ],
    );
}

/// GEN-5: a candidate of another type leaves core's order in place, a generic
/// struct's included.
#[test]
fn an_unrelated_candidate_keeps_cores_order() {
    holds(
        "struct Money { amount: i64 }
struct Part<T> { value: T }
impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult => rhs.amount <=> lhs.amount
impl const fn compare_<T>(lhs: Part<T>, rhs: Part<T>) -> CmpResult
    requires compare_(T, T) -> CmpResult => rhs.value <=> lhs.value
",
        &[("1 < 2", true), ("\"a\" == \"b\"", false)],
    );
}

/// UNIT-13, CTRL-10: a constant, a called value function and its guard compare
/// by the same candidate.
#[test]
fn a_constant_and_a_called_function_compare_by_the_declared_candidate() {
    holds(
        &format!(
            "{GREATER}const LESS: bool = 1 < 2
const fn less(a: i64, b: i64) -> bool => a < b
const fn pick(n: i64) -> i64 => if n < 3 {{ 1 }} else {{ 2 }}
"
        ),
        &[
            ("LESS", false),
            ("less(1, 2)", false),
            ("pick(1) == 2", true),
        ],
    );
}

/// GEN-7, GEN-8c: the comparison waits for the value that an instance gives.
#[test]
fn an_instance_compares_its_arguments_by_the_declared_candidate() {
    let text = "const fn told<const B: bool>() -> bool => B
const fn below<const N: i64>() -> bool => told<(N < 3)>()
const fn calls() -> bool => below<2>()
";
    for (declared, expected) in [("", "true"), (GREATER, "false")] {
        let checked = case(&format!("{declared}{text}"));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let keys = told_keys(&checked);
        assert_eq!(keys.len(), 1, "{declared}: {keys:?}");
        assert!(keys[0].contains(expected), "{declared}: {keys:?}");
    }
}

/// GEN-3: a `requires` compares by the candidate that the operation selects.
#[test]
fn a_requirement_compares_by_the_declared_candidate() {
    let text = "const fn only<const N: str>() -> bool requires N == \"a\" => true
const fn calls() -> bool => only<\"b\">()
";
    let checked = case(text);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let same = "impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent\n";
    let checked = case(&format!("{same}{text}"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let none = same.replace(".equivalent", ".unordered");
    let checked = case(&format!(
        "{none}{}",
        text.replace("only<\"b\">", "only<\"a\">")
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
}

/// GEN-3, GEN-5: a candidate whose own `requires` compares two values of its
/// type does not select itself without end.
#[test]
fn a_candidate_that_compares_its_own_type_in_a_requirement_ends() {
    let checked = case(
        "const KEY: str = \"a\"
impl const fn compare_<const K: str = KEY>(lhs: str, rhs: str) -> CmpResult
    requires K == \"a\" => .equivalent
const fn calls() -> Truth<true> => flag<(\"a\" == \"b\")>()
",
    );
    assert!(!checked.report.contains("panicked"), "{}", checked.report);
}

/// GEN-2a, TYPE-10: a type compares by the candidate that is selected, once an
/// instance supplies an operand too.
#[test]
fn a_type_compares_by_the_declared_candidate() {
    let checked = case(&format!(
        "{GREATER}const fn less(a: i64, b: i64) -> bool => a < b
const fn pick(n: i64) -> bool => if n < 3 {{ true }} else {{ false }}
const fn closed(x: Truth<(1 < 2)>) -> Truth<false> => x
const fn called(x: Truth<less(1, 2)>) -> Truth<false> => x
const fn picked(x: Truth<pick(1)>) -> Truth<false> => x
const fn open<const N: i64>() -> Truth<(N < 3)> => flag<(N < 3)>()
const fn given() -> Truth<false> => open<2>()
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TST-1: a test's candidate counts in the test, and in no other reading.
#[test]
fn a_tests_candidate_compares_in_the_test_alone() {
    let checked = case(
        "const fn ordinary() -> Truth<true> => flag<(1 < 2)>()
test scoped {
    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .greater
    let less: Truth<false> = flag<(1 < 2)>()
    let more: Truth<true> = flag<(1 > 2)>()
    assert true
}
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-9: a selected comparison that fails has no value.
#[test]
fn a_failed_comparison_rejects_the_argument() {
    let checked = case(
        "impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult =>
    if 1 // (lhs - rhs) == 0 { .less } else { .greater }
const fn calls() -> bool {
    let read = flag<(1 < 1)>()
    return true
}
",
    );
    assert!(
        (checked.findings.iter()).any(|finding| finding.code == "type/constant.failure"),
        "{}",
        checked.report
    );
}

/// TST-1, GEN-7: a generic body is read once, and its instance in a test
/// compares by the test's candidate. Ordinary code keeps its answer and its
/// types.
#[test]
fn an_instance_made_in_a_test_compares_by_the_tests_candidate() {
    let text = "const fn told<const B: bool>() -> bool => B
const fn below<const N: i64>() -> bool => told<(N < 3)>()
";
    let test = "test scoped {
    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .greater
    assert !below<2>()
}
";
    let told = |checked: &Checked| {
        let mut keys = told_keys(checked);
        keys.sort();
        keys.dedup();
        keys
    };
    let checked = case(&format!("{text}{test}"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keys = told(&checked);
    assert!(
        keys.len() == 1 && keys[0].contains("false"),
        "only the test makes an instance: {keys:?}"
    );

    let ordinary = "const fn open<const N: i64>() -> Truth<(N < 3)> => flag<(N < 3)>()
const fn given() -> Truth<true> => open<2>()
const fn calls() -> bool => below<2>()
";
    let checked = case(&format!("{text}{ordinary}{test}"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keys = told(&checked);
    assert!(
        keys.iter().any(|key| key.contains("true")) && keys.iter().any(|key| key.contains("false")),
        "one for each view: {keys:?}"
    );
}

/// EXPR-6: the outcome of a comparison on the left decides whether the right
/// operand, which fails, is evaluated, in a written type and at a call.
#[test]
fn a_comparison_on_the_left_skips_a_failing_operand() {
    let cases = [
        ("(1 < 2) && (1 // 0 == 0)", false),
        ("(1 > 2) || (1 // 0 == 0)", true),
    ];
    holds(GREATER, &cases);
    for (written, value) in cases {
        let checked = case(&format!(
            "{GREATER}const fn typed(x: Truth<({written})>) -> Truth<{value}> => x\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
    // The other outcome evaluates it.
    for written in ["(1 > 2) && (1 // 0 == 0)", "(1 < 2) || (1 // 0 == 0)"] {
        for text in [
            format!("const fn typed(x: Truth<({written})>) -> i64 => 1\n"),
            format!(
                "const fn called() -> i64 {{\n    let x = flag<({written})>()\n    return 1\n}}\n"
            ),
        ] {
            let checked = case(&format!("{GREATER}{text}"));
            assert!(
                (checked.findings.iter()).any(|finding| finding.code == "type/constant.failure"),
                "{text}{}",
                checked.report
            );
        }
    }
}

/// EXPR-6, GEN-7l: where an instance supplies an operand of the comparison, the
/// instance decides whether the operand that fails is evaluated.
#[test]
fn an_instance_decides_whether_a_failing_operand_is_skipped() {
    let both = "(N < 2) && (1 // 0 == 0)";
    let either = "(N < 2) || (1 // 0 == 0)";
    let body = |written: &str| {
        format!(
            "const fn told<const B: bool>() -> bool => B
const fn body<const N: i64>() -> bool => told<({written})>()
const fn calls() -> bool => body<1>()
"
        )
    };
    // `1 < 2` holds by core's order, and does not by the declared candidate.
    for (declared, skipped, value, reached) in
        [("", either, true, both), (GREATER, both, false, either)]
    {
        let typed = format!(
            "const fn typed<const N: i64>(x: Truth<({skipped})>) -> i64 => 1
const fn calls(x: Truth<{value}>) -> i64 => typed<1>(x)
"
        );
        for text in [typed, body(skipped)] {
            let checked = case(&format!("{declared}{text}"));
            assert_eq!(
                checked.summary(),
                NONE,
                "{declared}{text}{}",
                checked.report
            );
        }
        let checked = case(&format!("{declared}{}", body(reached)));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/constant.failure"],
            "{declared}{reached}{}",
            checked.report
        );
    }
    // A written type whose operand fails is the type of no argument.
    for value in [true, false] {
        let checked = case(&format!(
            "{GREATER}const fn typed<const N: i64>(x: Truth<({either})>) -> i64 => 1
const fn calls(x: Truth<{value}>) -> i64 => typed<1>(x)
"
        ));
        assert!(!checked.findings.is_empty(), "{value}: {}", checked.report);
    }
}

/// CTRL-10: an `if` of two Boolean literals takes its value from the outcome.
#[test]
fn a_conditional_of_literals_follows_the_declared_candidate() {
    holds(
        GREATER,
        &[
            ("if 1 < 2 { true } else { false }", false),
            ("if 1 < 2 { false } else { true }", true),
        ],
    );
}

/// GEN-8c: a selected `compare_` that the compiler does not evaluate gives no
/// constant, in a written type and at a call. Core's order is not taken for it.
#[test]
fn a_comparison_with_no_known_outcome_is_no_constant() {
    let native = "native impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult\n";
    for text in [
        "const fn typed(x: Truth<(1 < 2)>) -> i64 => 1\n",
        "const fn called() -> i64 {\n    let x = flag<(1 < 2)>()\n    return 1\n}\n",
    ] {
        let checked = case(&format!("{native}{text}"));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/generic.argument_constant"],
            "{text}{}",
            checked.report
        );
    }
}

/// The codes that `text` is rejected with.
fn codes(text: &str) -> Vec<String> {
    let checked = case(text);
    (checked.findings.iter())
        .map(|finding| finding.code.clone())
        .collect()
}

/// GEN-8c, GEN-2d.7, OPS-12: nor does one that reaches the parameter through
/// another parameter or a default. The comparison is of a type of the
/// program's own.
#[test]
fn a_comparison_with_no_outcome_is_none_through_a_parameter_or_a_default() {
    let native = "native impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult
const fn told<const B: bool>() -> bool => B
const fn defaulted<const N: Tone, const B: bool = N < Tone.light>() -> bool => B
";
    let rejected = [
        "const fn indirect<const N: Tone>() -> bool => told<(N < Tone.light)>()
const fn calls() -> bool => indirect<Tone.dark>()
",
        "const fn calls() -> bool => defaulted<Tone.dark>()\n",
        "const fn outer<const N: Tone>() -> bool => defaulted<N>()
const fn calls() -> bool => outer<Tone.dark>()
",
        "struct Toned<const N: Tone = Tone.dark, const B: bool = N < Tone.light> { value: i64 }
const fn calls() -> i64 => Toned(value: 1).value
",
        "struct Bare<const N: Tone = Tone.dark, const B: bool = N < Tone.light> { value: i64 }
const fn calls(x: Bare) -> i64 => 1
",
        "operator toned<const N: Tone>(x: i64) -> bool
impl const fn toned<const N: Tone, const B: bool = N < Tone.light>(x: i64) -> bool => B
const fn calls() -> bool => toned(1, N: Tone.dark)
",
        // GEN-6g: the operator alone declares the parameter.
        "operator toned<const N: Tone, const B: bool = N < Tone.light>(x: i64) -> bool
impl const fn toned<const N: Tone>(x: i64) -> bool => true
const fn calls() -> bool => toned(1, N: Tone.dark)
",
        // UNIT-8: the call decides the type that the default is judged in.
        "const fn typed<T, const B: T = Tone.dark < Tone.light>() -> T => B
const fn calls() -> bool => typed<bool>()
",
        "operator own<T>(x: T) -> T
impl const fn own<T, const B: T = Tone.dark < Tone.light>(x: T) -> T => B
const fn calls() -> bool => own(true)
",
        "operator theirs<T, const B: T = Tone.dark < Tone.light>(x: T) -> T
impl const fn theirs<T, const B: T>(x: T) -> T => B
const fn calls() -> bool => theirs(true)
",
        // GEN-2d.8: one that no call decides is reported where it is declared.
        "const fn fixed<const B: bool = Tone.dark < Tone.light>() -> bool => B
const fn calls() -> bool => fixed()
",
    ];
    let other: Vec<_> = (rejected.iter())
        .map(|text| (text, codes(&format!("{native}{text}"))))
        .filter(|(_, codes)| *codes != ["type/generic.argument_constant"])
        .collect();
    assert!(other.is_empty(), "{other:#?}");
    // EXPR-6: `true ||` does not evaluate the comparison.
    let skipped = format!(
        "{native}const fn either<const S: bool, const N: Tone, const B: bool = S || N < Tone.light>() -> bool => B
const fn calls() -> bool => either<true, Tone.dark>()
"
    );
    assert_eq!(codes(&skipped), NONE, "{skipped}");
}

/// EXPR-6, GEN-7l: where a parameter of the enclosing function decides whether
/// the comparison is evaluated, each instance judges it.
#[test]
fn an_instance_decides_whether_a_comparison_with_no_outcome_is_skipped() {
    let compares = "S || (Tone.dark < Tone.light)";
    let bodies = [
        // The candidate's own default.
        format!(
            "operator toned<const S: bool>(x: i64) -> bool
impl const fn toned<const S: bool, const B: bool = {compares}>(x: i64) -> bool => B
const fn outer<const Skip: bool>() -> bool => toned(1, S: Skip)
"
        ),
        // The operator's, which the candidate does not declare.
        format!(
            "operator toned<const S: bool, const B: bool = {compares}>(x: i64) -> bool
impl const fn toned<const S: bool>(x: i64) -> bool => true
const fn outer<const Skip: bool>() -> bool => toned(1, S: Skip)
"
        ),
        // A function's.
        format!(
            "const fn either<const S: bool, const B: bool = {compares}>() -> bool => B
const fn outer<const Skip: bool>() -> bool => either<Skip>()
"
        ),
    ];
    let mut other = Vec::new();
    for body in &bodies {
        for (skip, expected) in [("true", ""), ("false", "type/generic.argument_constant")] {
            let found = codes(&format!(
                "native impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult
{body}const fn calls() -> bool => outer<{skip}>()
"
            ));
            if found.join(" ") != expected {
                other.push((body, skip, expected, found));
            }
        }
    }
    assert!(other.is_empty(), "{other:#?}");
}

/// GEN-2d, OPS-12: the defaults of a struct named bare, and what its `requires`
/// equates, compare by the declared candidate in whatever order the parameters
/// stand.
#[test]
fn a_bare_struct_takes_a_scoped_comparison_from_a_default_or_an_equality() {
    for (declared, applied) in [
        (
            "<const B: bool = N < Tone.light, const N: Tone = Tone.dark>",
            "<false, Tone.dark>",
        ),
        (
            "<const C: bool = !B, const B: bool = N < Tone.light, const N: Tone = Tone.dark>",
            "<true, false, Tone.dark>",
        ),
        // The equality binds B before any default is taken.
        (
            "<const B: bool = true> requires B == (Tone.dark < Tone.light)",
            "<false>",
        ),
        // B and C wait for each other, and the equality for N.
        (
            "<const B: bool = C, const C: bool = B, const N: Tone = Tone.dark> \
             requires B == (N < Tone.light)",
            "<false, false, Tone.dark>",
        ),
    ] {
        let text = format!(
            "impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult => .greater
struct Bare{declared} {{ value: i64 }}
const fn keep(x: Bare) -> Bare{applied} => x
const fn held(x: Bare{applied}) -> i64 {{
    let y: Bare = x
    return y.value
}}
"
        );
        let checked = case(&text);
        assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
    }
}

/// GEN-7l, ERR-9, OPS-12: the declared candidate decides which entry a size
/// reads, and the size fails with the one it takes, or where there is none
/// (EXPR-7). A size admits no `if` (UNIT-13), so a dictionary selects here.
#[test]
fn a_size_that_a_scoped_comparison_selects_reports_its_failure() {
    let size = "PRESENT[N > Tone.light]";
    let window = |size: &str| {
        format!(
            "struct Recent<const N: Tone> {{ ticks: rolling_window<i64, {size}> }}
fn calls(x: Recent<Tone.dark>) {{}}
"
        )
    };
    let other: Vec<_> = [
        format!(
            "native const fn sized<const N: Tone>() -> list<i64, {size}>
const fn calls() -> i64 {{
    let x = sized<Tone.dark>()
    return 1
}}
"
        ),
        format!(
            "struct Row<const N: Tone> {{ items: list<i64, {size}> }}
fn calls(x: Row<Tone.dark>) {{}}
"
        ),
        window(size),
        window("(1 // WIDTHS[N > Tone.light])"),
    ]
    .iter()
    .flat_map(|text| {
        [("less", ""), ("greater", "type/constant.failure")].map(|(outcome, expected)| {
            let found = codes(&format!(
                "const WIDTHS: dict<bool, i64> = {{true: 0, false: 1}}
const PRESENT: dict<bool, i64> = {{false: 1}}
impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult => .{outcome}
{text}"
            ));
            (outcome, text.clone(), expected, found.join(" "))
        })
    })
    .filter(|(_, _, expected, found)| found != expected)
    .collect();
    assert!(other.is_empty(), "{other:#?}");
}
