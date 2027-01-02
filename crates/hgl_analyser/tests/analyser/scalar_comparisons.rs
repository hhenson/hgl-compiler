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

/// The generic arguments of each instance of `name` in module `m`, which each
/// call of it is a request for.
fn instances_of(checked: &Checked, name: &str) -> Vec<String> {
    let program = &checked.program;
    common::monomorphise(program);
    let module = program.modules.iter().position(|unit| unit.path == "m");
    let module = module.expect("the module is there");
    let target = (program.modules[module].declarations.iter())
        .position(|declaration| declaration.name == name)
        .unwrap_or_else(|| panic!("`{name}` is declared"));
    let made = program
        .instances()
        .of_declaration((module, target))
        .to_vec();
    (made.into_iter())
        .map(|id| format!("{:?}", program.instance(id).key().generics))
        .collect()
}

/// The generic arguments of each instance of `told` in module `m`.
fn told_keys(checked: &Checked) -> Vec<String> {
    instances_of(checked, "told")
}

/// Checks that `text` reports nothing, that `told` (called by the module's
/// declaration) gets only `ordinary`, and that `own_told` (called by the
/// test's declaration) gets only `!ordinary` (TST-1, TST-26).
fn told_apart(text: &str, ordinary: bool) {
    let checked = case(&format!(
        "const fn own_told<const B: bool>() -> bool => B\n{text}"
    ));
    assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
    for (name, expected) in [("told", ordinary), ("own_told", !ordinary)] {
        let keys = instances_of(&checked, name);
        assert!(!keys.is_empty(), "no `{name}` instance in {text}");
        let (want, forbid) = if expected {
            ("true", "false")
        } else {
            ("false", "true")
        };
        assert!(
            keys.iter()
                .all(|key| key.contains(want) && !key.contains(forbid)),
            "`{name}` expected `{want}`, got {keys:?} in {text}"
        );
    }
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
/// type, or two collections of them, does not select itself without end. Nothing
/// tells whether it is selected, so the argument has no value (GEN-8c).
#[test]
fn a_candidate_that_compares_its_own_type_in_a_requirement_ends() {
    for (required, compared) in [
        ("K == \"a\"", "\"a\" == \"b\""),
        ("[K] == [\"a\"]", "[\"a\"] == [\"b\"]"),
        ("(K, null) == (\"a\", null)", "[\"a\"] == [\"b\"]"),
    ] {
        let checked = case(&format!(
            "const KEY: str = \"a\"
impl const fn compare_<const K: str = KEY>(lhs: str, rhs: str) -> CmpResult
    requires {required} => .equivalent
const fn calls() -> Truth<true> => flag<({compared})>()
"
        ));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/generic.argument_constant"],
            "{required}{}",
            checked.report
        );
    }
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

/// TST-26, GEN-7: a comparison that a module writes for a generic value
/// parameter has the value it has without the candidates of tests, also in an
/// instance that a test makes (#5706). The same one in a test's own function, and
/// in the module's ordinary call, has the test's (TST-1).
#[test]
fn an_instance_made_in_a_test_compares_by_the_candidate_of_its_declaration() {
    let text = "const fn told<const B: bool>() -> bool => B
const fn below<const N: i64>() -> bool => told<(N < 3)>()
const fn closed() -> bool => told<(1 < 2)>()
const fn direct(n: i64) -> bool => n < 3
";
    let test = "test scoped {
    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .greater
    assert below<2>()
    assert closed()
    assert !direct(2)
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
        keys.len() == 1 && keys[0].contains("true"),
        "the module's own value: {keys:?}"
    );

    let ordinary = "const fn open<const N: i64>() -> Truth<(N < 3)> => flag<(N < 3)>()
const fn given() -> Truth<true> => open<2>()
const fn calls() -> bool => below<2>()
";
    let checked = case(&format!("{text}{ordinary}{test}"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keys = told(&checked);
    assert!(
        keys.len() == 1 && keys[0].contains("true"),
        "one value in both: {keys:?}"
    );

    told_apart(
        &format!(
            "{text}test scoped {{
    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .greater
    const fn own<const N: i64>() -> bool => own_told<(N < 3)>()
    assert below<2>()
    assert !own<2>()
}}
"
        ),
        true,
    );
}

/// TST-1, TST-26, GEN-7 (#5825): a comparison of two scalars in a written type
/// that an instance completes is worked out by the candidates that its own
/// declaration sees: a test's for the test's own function, and not for the
/// module's. So is each of two that one type holds.
#[test]
fn an_instance_completes_a_scalar_comparison_by_its_declaration() {
    let open = |name: &str| {
        format!("const fn {name}<const N: i64>() -> Truth<(N < 3)> => flag<(N < 3)>()\n")
    };
    let text = |own: bool| {
        format!(
            "{}test scoped {{
    {GREATER}    {}    let x: Truth<{own}> = own<2>()
    let y: Truth<true> = open<2>()
    assert true
}}
",
            open("open"),
            open("own"),
        )
    };
    let checked = case(&text(false));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert!(!case(&text(true)).summary().is_empty());

    for field in ["B && (N < 3)", "(N < 3) && B"] {
        let checked = case(&format!(
            "abstract struct Base<const B: bool, const N: i64> {{ x: Truth<({field})> }}
test scoped {{
    {GREATER}    struct Child<const M: i64> : Base<(M > 7), M> {{}}
    const fn given(child: Child<2>) -> Truth<true> => child.x
    assert true
}}
"
        ));
        assert_eq!(checked.summary(), NONE, "{field}{}", checked.report);
    }
}

/// CTRL-6, TST-1 (#5758): a `switch` label of a module has the value it has
/// without the candidates of tests where a test calls the function, and a
/// test's own has theirs. The `switch` repeats no label in either.
#[test]
fn a_label_of_a_module_keeps_its_value_in_a_test() {
    let switch = |name: &str, label: &str, other: &str| {
        format!(
            "const fn {name}(x: bool) -> i64 {{
    switch x {{
        case {label}: return 10
        case {other}: return 0
    }}
}}
"
        )
    };
    let text = |own: &str| {
        format!(
            "{}test scoped {{
    {GREATER}    {own}    assert named(true) == 10
}}
",
            switch("named", "(1 < 2)", "false")
        )
    };
    let checked = case(&text(""));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // With the test's candidate the first label is `false` too.
    let own = switch("own", "(1 < 2)", "false");
    let repeated = case(&text(&own));
    assert!(
        (repeated.findings.iter()).any(|finding| finding.code == "type/switch.duplicate_label"),
        "{}",
        repeated.report
    );
    let own = switch("own", "(1 < 2)", "true");
    let checked = case(&text(&own));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// CTRL-12, GEN-19, TST-1 (#5758): an entry that a program's `getitem_` gives on
/// a struct is not worked out as a compile-time constant yet, so it reports
/// `switch.label_constant` in both views; this part of #5758 stays open.
#[test]
fn a_label_that_a_declared_getitem_gives_reports_not_constant() {
    let text = |test: &str| {
        format!(
            "struct Mark<T> {{ at: T }}
impl const fn getitem_<T>(container: Mark<T>, key: i64) -> i64 => 2
const TOP: Mark<i64> = Mark(at: 7)
const fn named(x: i64) -> i64 {{
    switch x {{
        case TOP[0]: return 10
        default: return 0
    }}
}}
{test}"
        )
    };
    let alone = case(&text(""));
    let called = case(&text(
        "test own {
    impl const fn getitem_(container: Mark<i64>, key: i64) -> i64 => 1
    assert named(2) == 10
}
",
    ));
    for checked in [&alone, &called] {
        assert!(
            !checked.findings.is_empty()
                && (checked.findings.iter())
                    .all(|finding| finding.code == "type/switch.label_constant"),
            "{}",
            checked.report
        );
    }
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

/// GEN-2d, items 7 and 8: a default that names a parameter and has no outcome
/// is reported at each name of the struct that takes it, and one that names
/// none where it is written, once.
#[test]
fn a_default_with_no_outcome_is_reported_where_the_struct_is_named() {
    let native = "native impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult\n";
    let places = |text: &str| -> Vec<String> {
        let checked = case(&format!("{native}{text}"));
        checked.summary()
    };
    assert_eq!(
        places(
            "struct Bare<const N: Tone = Tone.dark, const B: bool = N < Tone.light> { value: i64 }
const fn first(x: Bare) -> i64 => 1
const fn second(x: i64, y: Bare) -> i64 => 1
"
        ),
        [
            "m.hgl:7:19 type/generic.argument_constant GEN-8",
            "m.hgl:8:28 type/generic.argument_constant GEN-8",
        ]
    );
    assert_eq!(
        places(
            "struct Fixed<const B: bool = Tone.dark < Tone.light> { value: i64 }
const fn first(x: Fixed) -> i64 => 1
const fn second(x: Fixed) -> i64 => 1
"
        ),
        ["m.hgl:6:30 type/generic.argument_constant GEN-8"]
    );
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

/// A tuple's position with no `compare_`, so that core declares none for the
/// tuple (OPS-14), and two strings that the program's candidate has equal.
const SAME_TEXT: &str = "enum Marker { ready }
impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent
";

/// OPS-2, TYPE-14: a `null` or an empty list leaves the type of a tuple open.
#[test]
fn a_position_compares_where_the_type_of_the_tuple_is_open() {
    holds(
        SAME_TEXT,
        &[
            ("(\"a\", null) == (\"b\", null)", true),
            ("(\"a\", null) != (\"b\", null)", false),
            ("((\"a\", null), 1) == ((\"b\", null), 2)", false),
            ("[(\"a\", null)] == [(\"b\", null)]", true),
            ("[(\"a\", null)] == [(\"b\", null), (\"c\", null)]", false),
            // A dictionary at a position compares its values.
            (
                "(\"a\", null, {\"k\": 1}) == (\"b\", null, {\"k\": 1})",
                true,
            ),
            (
                "(\"a\", null, {\"k\": 1}) == (\"b\", null, {\"k\": 2})",
                false,
            ),
            (
                "(1, null, {\"k\": \"a\"}) == (1, null, {\"k\": \"b\"})",
                true,
            ),
            (
                "(1, {\"k\": (\"a\", null)}) == (1, {\"k\": (\"b\", null)})",
                true,
            ),
            (
                "(1, {\"k\": (\"a\", null)}) == (1, {\"j\": (\"a\", null)})",
                false,
            ),
            ("{\"k\": (\"a\", null)} == {\"k\": (\"b\", null)}", true),
            (
                "{\"k\": (\"a\", null)} == {\"k\": (\"b\", null), \"j\": (\"b\", null)}",
                false,
            ),
        ],
    );
    // OPS-12: core's own `==` of two numbers is that of a position too.
    holds(
        GREATER,
        &[
            ("(1, null) == (1, null)", true),
            ("(1, null) == (2, null)", false),
        ],
    );
    // OPS-14: an empty list does not say whether the tuple has an order, whose
    // answer for a number is another. It is no guess.
    let empty = "const fn c0() -> Truth<true> => flag<((1, []) == (1, []))>()\n";
    let checked = case(&format!("{GREATER}{empty}"));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:38 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
    // TST-1: a test's candidate is none for the module's own code.
    holds(
        &format!("test scoped {{\n    {GREATER}    assert 1 == 1\n}}\n"),
        &[("(1, []) == (1, [])", true), ("(1, []) == (2, [])", false)],
    );
    // An enum has no order, so neither has a tuple or a list with a member.
    holds(
        GREATER,
        &[
            ("(1, Tone.dark, []) == (1, Tone.dark, [])", true),
            ("(1, Tone.dark, []) == (2, Tone.dark, [])", false),
            ("(1, Tone.dark, []) == (1, Tone.light, [])", false),
            ("(1, [Tone.dark], []) != (1, [Tone.dark], [])", false),
            ("(1, ([], Tone.dark)) == (1, ([], Tone.dark))", true),
        ],
    );
}

/// GEN-3, OPS-2: a `requires` compares two collections whose type a `null`
/// leaves open as the operation does.
#[test]
fn a_requirement_compares_a_position_where_the_type_is_open() {
    for compared in [
        "(N, null) == (\"b\", null)",
        "[(N, null)] == [(\"b\", null)]",
    ] {
        let text = format!(
            "const fn only<const N: str>() -> bool
    requires {compared} => true
const fn calls() -> bool => only<\"a\">()
"
        );
        let checked = case(&format!("{SAME_TEXT}{text}"));
        assert_eq!(checked.summary(), NONE, "{compared}{}", checked.report);
        // With no candidate the values alone decide.
        let checked = case(&format!("enum Marker {{ ready }}\n{text}"));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["constraint/requires.unmet"],
            "{compared}{}",
            checked.report
        );
    }
}

/// TST-26, GEN-7: a position of a tuple that a module compares for a generic value
/// parameter keeps its value in an instance that a test makes.
#[test]
fn an_instance_made_in_a_test_compares_positions_without_the_tests_candidate() {
    let checked = case(
        "enum Marker { ready }
const fn told<const B: bool>() -> bool => B
const fn same<const N: str>() -> bool => told<((N, Marker.ready) == (\"b\", Marker.ready))>()
test scoped {
    impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent
    assert !same<\"a\">()
}
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keys = told_keys(&checked);
    assert!(
        !keys.is_empty() && keys.iter().all(|key| key.contains("false")),
        "{keys:?}"
    );
}

/// OPS-12, TST-1: a `compare_` of two tuples decides for an open type only where
/// its view sees it and the known positions may be of its type.
#[test]
fn a_candidate_for_another_tuple_leaves_the_positions_to_decide() {
    let open = [("(\"a\", null) == (\"b\", null)", true)];
    let pair = |ty: &str| {
        format!("impl const fn compare_(lhs: {ty}, rhs: {ty}) -> CmpResult => .equivalent\n")
    };
    holds(&format!("{SAME_TEXT}{}", pair("tuple<i64, i64>")), &open);
    holds(&format!("{SAME_TEXT}{}", pair("tuple<str, i64>")), &open);
    holds(
        &format!("{SAME_TEXT}{}", pair("tuple<str, i64?, bool>")),
        &open,
    );
    let of_test = |ty: &str| {
        format!(
            "{SAME_TEXT}test scoped {{\n    {}    assert 1 == 1\n}}\n",
            pair(ty)
        )
    };
    holds(&of_test("tuple<i64, i64>"), &open);
    holds(&of_test("tuple<str, i64?>"), &open);

    // This one may be selected, and the `null` does not say whether it is.
    let text = format!(
        "{SAME_TEXT}{}const fn calls() -> Truth<true> => flag<((\"a\", null) == (\"b\", null))>()\n",
        pair("tuple<str, i64?>")
    );
    let checked = case(&text);
    let codes: Vec<_> = (checked.findings.iter())
        .map(|found| found.code.as_str())
        .collect();
    assert!(
        codes.contains(&"type/generic.argument_constant"),
        "{}",
        checked.report
    );
}

const EQUIVALENT: &str = "impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent\n";

/// Comparisons of collections of literals, and what each comes to where two
/// `str` are equivalent. A set finds its members, and a dictionary its keys,
/// by their own equality (COLL-11).
const COLLECTIONS: [(&str, bool); 13] = [
    ("[\"a\"] == [\"b\"]", true),
    ("[\"a\"] != [\"b\"]", false),
    ("[\"a\"] == [\"b\", \"c\"]", false),
    ("(\"a\", 1) == (\"b\", 1)", true),
    ("(\"a\", 1) == (\"b\", 2)", false),
    ("[(\"a\", 1)] == [(\"b\", 1)]", true),
    ("([\"a\"], 1) == ([\"b\"], 1)", true),
    ("{1: \"a\"} == {1: \"b\"}", true),
    ("{1: \"a\"} != {1: \"b\"}", false),
    ("{1: \"a\"} == {2: \"a\"}", false),
    ("{1: [\"a\"]} == {1: [\"b\"]}", true),
    ("{\"a\": 1} == {\"b\": 1}", false),
    ("{\"a\",} == {\"b\",}", false),
];

/// OPS-2, OPS-12 (#5485, #5703): each position of a list or a tuple, and each
/// value of a dictionary, is equal as its own type's `compare_` has it.
#[test]
fn an_argument_compares_each_part_of_a_collection_by_the_declared_candidate() {
    holds(EQUIVALENT, &COLLECTIONS);
    // With no candidate the values alone decide.
    holds(
        "",
        &[
            ("[\"a\"] == [\"b\"]", false),
            ("(\"a\", 1) == (\"b\", 1)", false),
            ("{1: \"a\"} == {1: \"b\"}", false),
            ("{1: \"a\"} == {1: \"a\"}", true),
        ],
    );
    // OPS-14: a list counts a number by its order, and a dictionary by its
    // `==`, for which core's own of two numbers is the more specific.
    holds(
        GREATER,
        &[("[1] == [1]", false), ("{\"k\": 1} == {\"k\": 1}", true)],
    );
}

/// TST-1, OPS-2: a test's candidate decides the parts of a collection in the
/// test, and not in ordinary code.
#[test]
fn a_tests_candidate_compares_the_parts_of_a_collection_in_the_test_alone() {
    let mut text = String::from(
        "const fn lists() -> Truth<false> => flag<([\"a\"] == [\"b\"])>()
const fn tuples() -> Truth<false> => flag<((\"a\", 1) == (\"b\", 1))>()
const fn dictionaries() -> Truth<false> => flag<({1: \"a\"} == {1: \"b\"})>()
test scoped {
",
    );
    text += &format!("    {EQUIVALENT}");
    for (index, (comparison, value)) in COLLECTIONS.iter().enumerate() {
        text += &format!("    let c{index}: Truth<{value}> = flag<({comparison})>()\n");
    }
    text += "    assert true\n}\n";
    let checked = case(&text);
    assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
}

/// GEN-2a, GEN-5, OPS-2: a written type compares two collections by the
/// declared candidate.
#[test]
fn a_type_compares_each_part_of_a_collection_by_the_declared_candidate() {
    let mut text = EQUIVALENT.to_string();
    for (index, (comparison, value)) in COLLECTIONS.iter().enumerate() {
        text += &format!("const fn c{index}(x: Truth<({comparison})>) -> Truth<{value}> => x\n");
    }
    let checked = case(&text);
    assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
}

/// GEN-7, GEN-8c, OPS-2: a collection whose part an instance gives compares by
/// the declared candidate, as an argument.
#[test]
fn an_instance_compares_a_collection_it_completes() {
    for written in [
        "[N] == [\"a\"]",
        "(N, 1) == (\"a\", 1)",
        "{1: N} == {1: \"a\"}",
    ] {
        for (declared, expected) in [("", "false"), (EQUIVALENT, "true")] {
            let checked = case(&format!(
                "{declared}const fn told<const B: bool>() -> bool => B
const fn same<const N: str>() -> bool => told<({written})>()
const fn calls() -> bool => same<\"b\">()
"
            ));
            assert_eq!(checked.summary(), NONE, "{written}{}", checked.report);
            let keys = told_keys(&checked);
            assert_eq!(keys.len(), 1, "{declared}{written}: {keys:?}");
            assert!(keys[0].contains(expected), "{declared}{written}: {keys:?}");
        }
    }
}

/// Comparisons of collections whose parts are of a type parameter.
const OF_A_PARAMETER: [&str; 6] = [
    "[A] == [B]",
    "!([A] != [B])",
    "(A, 1) == (B, 1)",
    "{1: A} == {1: B}",
    "[(A, 1)] == [(B, 1)]",
    "{1: [A]} == {1: [B]}",
];

/// GEN-7, OPS-2: so does one whose part is of a type parameter, which the
/// instance gives with the value, as an argument and in a written type.
#[test]
fn an_instance_compares_a_collection_of_its_own_type() {
    for written in OF_A_PARAMETER {
        for (declared, value) in [("", false), (EQUIVALENT, true)] {
            let text = format!(
                "{declared}const fn told<const B: bool>() -> bool => B
const fn same<T, const A: T, const B: T>() -> bool
    requires T in {{str, bool}} => told<({written})>()
const fn calls() -> bool => same<str, \"a\", \"b\">()
const fn open<T, const A: T, const B: T>() -> Truth<({written})>
    requires T in {{str, bool}} => flag<({written})>()
const fn given() -> Truth<{value}> => open<str, \"a\", \"b\">()
const fn others() -> Truth<false> => open<bool, true, false>()
"
            );
            let checked = case(&text);
            assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
            let keys = told_keys(&checked);
            assert_eq!(keys.len(), 1, "{text}{keys:?}");
            assert!(keys[0].contains(&value.to_string()), "{text}{keys:?}");
        }
    }
}

/// GEN-7, OPS-2: an operand of a type parameter itself can be a collection,
/// which compares by its parts, or by a candidate of the whole. An empty one is
/// of the type that the instance gives, also inside another.
#[test]
fn an_instance_gives_a_collection_to_compare() {
    let whole = |outcome: &str| {
        format!(
            "impl const fn compare_(lhs: list<str>, rhs: list<str>) -> CmpResult => .{outcome}\n"
        )
    };
    for (declared, lists, tuples, empties) in [
        (String::new(), false, false, true),
        (EQUIVALENT.to_string(), true, true, true),
        (whole("equivalent"), true, false, true),
        (whole("less"), false, false, false),
    ] {
        let text = format!(
            "{declared}const fn same<T, const A: T, const B: T>() -> Truth<(A == B)>
    requires T in {{list<str>, tuple<str, i64>, list<list<str>>, str}} => flag<(A == B)>()
const fn lists() -> Truth<{lists}> => same<list<str>, [\"a\"], [\"b\"]>()
const fn tuples() -> Truth<{tuples}> => same<tuple<str, i64>, (\"a\", 1), (\"b\", 1)>()
const fn empties() -> Truth<{empties}> => same<list<str>, [], []>()
const fn nested() -> Truth<{empties}> => same<list<list<str>>, [[]], [[]]>()
"
        );
        let checked = case(&text);
        assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
    }
}

/// TST-1, TST-26, GEN-7: an instance compares the parts of a collection by the
/// candidates that the declaration which writes the comparison sees: a module's
/// by core's, also where a test makes it, and a test's by the test's.
#[test]
fn an_instance_made_in_a_test_compares_a_collection_by_its_declaration() {
    for (generics, given, written) in [
        ("const A: str", "\"b\"", "[A] == [\"a\"]"),
        (
            "T, const A: T, const B: T",
            "str, \"a\", \"b\"",
            "[A] == [B]",
        ),
    ] {
        let text = format!(
            "const fn told<const B: bool>() -> bool => B
const fn same<{generics}>() -> bool => told<({written})>()
const fn ordinary() -> bool => same<{given}>()
test scoped {{
    {EQUIVALENT}    {{own}}    assert !same<{given}>()
}}
"
        );
        let checked = case(&text.replace("{own}", ""));
        assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
        let keys = told_keys(&checked);
        assert!(keys.iter().all(|key| key.contains("false")), "{keys:?}");
        let own = format!(
            "const fn own<{generics}>() -> bool => own_told<({written})>()
    assert own<{given}>()
"
        );
        told_apart(&text.replace("{own}", &own), false);
    }
}

/// GEN-2a, GEN-7, OPS-2: so does one in a written type that an instance
/// completes.
#[test]
fn an_instance_completes_a_type_that_compares_a_collection() {
    for written in [
        "[N] == [\"a\"]",
        "(N, 1) == (\"a\", 1)",
        "{1: N} == {1: \"a\"}",
    ] {
        for (declared, value) in [("", false), (EQUIVALENT, true)] {
            let checked = case(&format!(
                "{declared}const fn open<const N: str>() -> Truth<({written})> => flag<({written})>()
const fn given() -> Truth<{value}> => open<\"b\">()
"
            ));
            assert_eq!(
                checked.summary(),
                NONE,
                "{declared}{written}{}",
                checked.report
            );
        }
    }
}

/// TST-1: an argument that a test's own declaration writes is worked out with
/// the candidates of tests, and the module's own argument without them.
#[test]
fn an_argument_a_test_declares_compares_by_the_tests_candidate() {
    for (operands, candidate, written) in [
        ("", "(lhs: i64, rhs: i64) -> CmpResult => .greater", "1 < 2"),
        (
            "struct Cell { n: i64 }\nconst ONE: Cell = Cell(n: 1)\n",
            "(lhs: Cell, rhs: Cell) -> CmpResult => .less",
            "ONE == ONE",
        ),
        (
            "",
            "(lhs: str, rhs: str) -> CmpResult => .less",
            "[\"a\"] == [\"a\"]",
        ),
    ] {
        let text = format!(
            "{operands}const fn told<const B: bool>() -> bool => B
const fn ordinary() -> bool => told<({written})>()
test scoped {{
    impl const fn compare_{candidate}
    const fn own() -> bool => own_told<({written})>()
    assert !own()
}}
"
        );
        told_apart(&text, true);
    }
}

/// TST-1, GEN-7: a written type that an instance completes compares by the
/// candidates that its own declaration sees: a test's for what the test
/// declares, and the ordinary ones for the module's, whatever other candidate
/// of a collection the module declares, including open collections (#6002).
#[test]
fn an_instance_completes_a_type_by_the_candidates_of_its_declaration() {
    let unrelated =
        "impl const fn compare_(lhs: list<i64>, rhs: list<i64>) -> CmpResult => .less\n";
    for written in [
        "[N] == [\"a\"]",
        "(N, null) == (\"a\", null)",
        "[(N, null)] == [(\"a\", null)]",
    ] {
        let open = |name: &str| {
            format!(
                "const fn {name}<const N: str>() -> Truth<({written})> => flag<({written})>()\n"
            )
        };
        for ordinary in ["", unrelated] {
            let text = format!(
                "{ordinary}{}const fn given() -> Truth<false> => open<\"b\">()
test scoped {{
    {EQUIVALENT}    {}    let x: Truth<true> = own<\"b\">()
    assert true
}}
",
                open("open"),
                open("own"),
            );
            let checked = case(&text);
            assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
        }
    }
}

/// GEN-7, OPS-2, UNIT-13: an enum member and a struct constant that an instance
/// gives a collection in a written type compare by their own candidates.
#[test]
fn an_instance_completes_a_type_that_compares_members_and_structs() {
    let checked = case(
        "enum Pool { north, south }
impl const fn compare_(lhs: Pool, rhs: Pool) -> CmpResult => .equivalent
struct Price { minor: i64 }
impl const fn compare_(lhs: Price, rhs: Price) -> CmpResult => lhs.minor <=> rhs.minor
struct Quote {
    venue: str
    price: Price
}
impl const fn compare_(lhs: Quote, rhs: Quote) -> CmpResult => lhs.price <=> rhs.price
const NORTH: Quote = Quote(venue: \"north\", price: Price(minor: 1))
const SOUTH: Quote = Quote(venue: \"south\", price: Price(minor: 1))
const DEAR: Quote = Quote(venue: \"south\", price: Price(minor: 2))
const fn pool<const P: Pool>() -> Truth<([P] == [Pool.north])> => flag<([P] == [Pool.north])>()
const fn tone<const T: Tone>() -> Truth<([T] == [Tone.dark])> => flag<([T] == [Tone.dark])>()
const fn quote<const Q: Quote>() -> Truth<([Q] == [SOUTH])> => flag<([Q] == [SOUTH])>()
const fn pools() -> Truth<true> => pool<(Pool.south)>()
const fn tones() -> Truth<false> => tone<(Tone.light)>()
const fn quotes() -> Truth<true> => quote<NORTH>()
const fn dear() -> Truth<false> => quote<DEAR>()
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TST-1, GEN-7: the type of an inherited field can hold a comparison that the
/// module wrote beside one that a test wrote. Each keeps its own candidates.
#[test]
fn a_type_with_comparisons_of_two_declarations_settles_each_by_its_own() {
    for field in ["B && ([N] == [\"a\"])", "([N] == [\"a\"]) && B"] {
        let text = format!(
            "impl const fn compare_(lhs: list<i64>, rhs: list<i64>) -> CmpResult => .less
abstract struct Base<const B: bool, const N: str> {{ x: Truth<({field})> }}
test scoped {{
    {EQUIVALENT}    struct Child<const S: str> : Base<([S] == [\"c\"]), S> {{}}
    const fn other(child: Child<\"b\">) -> Truth<false> => child.x
    const fn same(child: Child<\"a\">) -> Truth<true> => child.x
    assert true
}}
"
        );
        let checked = case(&text);
        assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
    }
}

/// UNIT-13, TST-1 (#6002): a module constant keeps its module value when read
/// as a generic argument inside a test that declares a `compare_`, or in a
/// sibling test beside it, whether written directly, computed by a `const fn`
/// call, or stored in a struct constant's field.
#[test]
fn a_tests_compare_does_not_change_a_module_constant() {
    let text = "struct Held { same: bool }
const fn eq_lists() -> bool => [\"a\"] == [\"b\"]
const SAME: bool = [\"a\"] == [\"b\"]
const SAME_CALL: bool = eq_lists()
const HELD: Held = Held(same: [\"a\"] == [\"b\"])
const fn told<const B: bool>() -> bool => B
test scoped {
    impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent
    assert !told<SAME>()
    assert !told<SAME_CALL>()
    assert !told<HELD.same>()
}
test beside {
    assert !told<SAME>()
    assert !told<SAME_CALL>()
    assert !told<HELD.same>()
}
";
    let checked = case(text);
    assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
    let keys = told_keys(&checked);
    assert!(
        !keys.is_empty() && keys.iter().all(|key| key.contains("false")),
        "{keys:?}"
    );
}

/// Checks that comparing `comparison` in a generic argument is rejected with
/// `generic.argument_constant`.
fn rejects_constant_argument(declared: &str, comparison: &str) {
    let text = format!("{declared}const fn c0() -> Truth<true> => flag<({comparison})>()\n");
    let found = codes(&text);
    assert!(
        found
            .iter()
            .any(|code| code == "type/generic.argument_constant"),
        "{text}{found:?}"
    );
}

/// OPS-2, EXPR-9, TYPE-10 (#6002): a `null` or `[]` sibling in a tuple, list
/// or dictionary does not erase the declared type of another position or copy
/// a fixed size onto `[]`, and empty typed collections keep their element types.
#[test]
fn a_null_sibling_preserves_the_declared_type_of_another_position() {
    let declared = "const L: list<str?> = [\"a\"]
const R: list<str?> = [\"b\"]
impl const fn compare_(lhs: list<str>, rhs: list<str>) -> CmpResult => .equivalent
";
    holds(
        declared,
        &[
            ("L == R", false),
            ("(L, null) == (R, null)", false),
            ("(L, null) != (R, null)", true),
            ("[(L, null)] == [(R, null)]", false),
            ("[(L, null), ([], null)] == [(R, null), ([], null)]", false),
            (
                "[(L, null), (null, null)] == [(R, null), (null, null)]",
                false,
            ),
            (
                "[(null, null), (L, null)] == [(null, null), (R, null)]",
                false,
            ),
            ("{\"k\": (L, null)} == {\"k\": (R, null)}", false),
        ],
    );
    // A whole-tuple candidate for `tuple<list<str>, i64?>` cannot take
    // `(L, null)` either, since `L` holds `str?` elements (TYPE-10, TYPE-14).
    holds(
        "const L: list<str?> = [\"a\"]
const R: list<str?> = [\"b\"]
impl const fn compare_(lhs: tuple<list<str>, i64?>, rhs: tuple<list<str>, i64?>) -> CmpResult => .equivalent
",
        &[
            ("(L, null) == (R, null)", false),
            ("[(L, null), ([], null)] == [(R, null), ([], null)]", false),
        ],
    );
    // TYPE-10, OPS-2: inferring `[]`'s element type from a fixed-size sibling
    // must not copy the fixed size onto `[]`, in either orientation.
    holds(
        "const L: list<str, 1> = [\"a\"]
impl const fn compare_(lhs: list<str, 1>, rhs: list<str, 1>) -> CmpResult => .equivalent
",
        &[
            ("(L, null) == ([], null)", false),
            ("([], null) == (L, null)", false),
        ],
    );
    // OPS-2, OPS-12: nonempty literal lists and dictionaries keep their
    // inferred type for positional selection beside a `null` sibling.
    holds(
        "impl const fn compare_(lhs: list<str>, rhs: list<str>) -> CmpResult => .equivalent\n",
        &[(r#"(["a"], null) == (["b"], null)"#, true)],
    );
    holds(
        "impl const fn compare_(lhs: dict<str, str>, rhs: dict<str, str>) -> CmpResult => .equivalent\n",
        &[(r#"({"k": "a"}, null) == ({"k": "b"}, null)"#, true)],
    );
    // OPS-2, TYPE-10, TYPE-14, EXPR-5: existing typed aggregates cannot convert
    // their elements in place (neither gaining `?` nor widening `i64` to `f64`),
    // even when empty, and a named `i64` constant cannot widen to `f64` inside
    // a literal list, while open integer and string literals still match.
    for declared in [
        "const E: list<str> = []\nimpl const fn compare_(lhs: tuple<list<i64>, i64?>, rhs: tuple<list<i64>, i64?>) -> CmpResult => .less\n",
        "const E: list<str> = []\nimpl const fn compare_(lhs: tuple<list<str?>, i64?>, rhs: tuple<list<str?>, i64?>) -> CmpResult => .less\n",
        "const E: list<i64> = [1]\nimpl const fn compare_(lhs: tuple<list<f64>, i64?>, rhs: tuple<list<f64>, i64?>) -> CmpResult => .less\n",
        "const E: dict<str, str> = {:}\nimpl const fn compare_(lhs: tuple<dict<str, i64>, i64?>, rhs: tuple<dict<str, i64>, i64?>) -> CmpResult => .less\n",
        "const E: dict<str, str> = {:}\nimpl const fn compare_(lhs: tuple<dict<str, str?>, i64?>, rhs: tuple<dict<str, str?>, i64?>) -> CmpResult => .less\n",
        "const E: tuple<str, i64> = (\"a\", 1)\nimpl const fn compare_(lhs: tuple<tuple<str?, i64>, i64?>, rhs: tuple<tuple<str?, i64>, i64?>) -> CmpResult => .less\n",
        "const E: tuple<str, i64> = (\"a\", 1)\nimpl const fn compare_(lhs: tuple<tuple<str, f64>, i64?>, rhs: tuple<tuple<str, f64>, i64?>) -> CmpResult => .less\n",
    ] {
        holds(declared, &[("(E, null) == (E, null)", true)]);
    }
    holds(
        "const E: list<i64> = []\nimpl const fn compare_(lhs: list<tuple<list<f64>, i64?>>, rhs: list<tuple<list<f64>, i64?>>) -> CmpResult => .less\n",
        &[("[([1], null), (E, null)] == [([1], null), (E, null)]", true)],
    );
    holds(
        "const I: i64 = 1\nimpl const fn compare_(lhs: tuple<list<f64>, i64?>, rhs: tuple<list<f64>, i64?>) -> CmpResult => .less\n",
        &[("([I], null) == ([I], null)", true)],
    );
    holds(
        "const I: i64 = 1\nimpl const fn compare_(lhs: tuple<list<f64?>, i64?>, rhs: tuple<list<f64?>, i64?>) -> CmpResult => .less\n",
        &[("([I, null], null) == ([I, null], null)", true)],
    );
    holds(
        "const S: str? = \"a\"\nimpl const fn compare_(lhs: tuple<list<str>, i64?>, rhs: tuple<list<str>, i64?>) -> CmpResult => .less\n",
        &[("([S], null) == ([S], null)", true)],
    );
    holds(
        "const L: list<str>? = [\"a\"]\nimpl const fn compare_(lhs: tuple<list<list<str>>, i64?>, rhs: tuple<list<list<str>>, i64?>) -> CmpResult => .less\n",
        &[("([L], null) == ([L], null)", true)],
    );
    holds(
        "const I: i64 = 1\nimpl const fn compare_(lhs: tuple<dict<str, f64>, i64?>, rhs: tuple<dict<str, f64>, i64?>) -> CmpResult => .less\n",
        &[(
            r#"({"b": I, "a": 1}, null) == ({"b": I, "a": 1}, null)"#,
            true,
        )],
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: tuple<list<f64>, i64?>, rhs: tuple<list<f64>, i64?>) -> CmpResult => .less\n",
        "([1], null) == ([1], null)",
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: tuple<list<f64?>, i64?>, rhs: tuple<list<f64?>, i64?>) -> CmpResult => .less\n",
        "([1, null], null) == ([1, null], null)",
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: list<tuple<list<f64>, i64?>>, rhs: list<tuple<list<f64>, i64?>>) -> CmpResult => .less\n",
        "[([1], null), ([], null)] == [([1], null), ([], null)]",
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: list<tuple<dict<str, f64>, i64?>>, rhs: list<tuple<dict<str, f64>, i64?>>) -> CmpResult => .less\n",
        r#"[({"k": 1}, null), ({:}, null)] == [({"k": 1}, null), ({:}, null)]"#,
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: tuple<dict<str, f64?>, i64?>, rhs: tuple<dict<str, f64?>, i64?>) -> CmpResult => .less\n",
        r#"({"b": 1, "a": null}, null) == ({"b": 1, "a": null}, null)"#,
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: tuple<tuple<str?, f64>, i64?>, rhs: tuple<tuple<str?, f64>, i64?>) -> CmpResult => .less\n",
        "((\"a\", 1), null) == ((\"a\", 1), null)",
    );
    rejects_constant_argument(
        "impl const fn compare_(lhs: tuple<list<str?>, i64?>, rhs: tuple<list<str?>, i64?>) -> CmpResult => .less\n",
        "([\"a\"], null) == ([\"a\"], null)",
    );
    // UNIT-13, OPS-2, OPS-12, TYPE-10: a declared aggregate stored by name
    // keeps its declared type and retained shape against whole candidates.
    rejects_constant_argument(
        "struct Item { n: i64 }\nconst L: list<Item> = [Item(n: 1)]\nimpl const fn compare_(lhs: tuple<list<Item>, i64?>, rhs: tuple<list<Item>, i64?>) -> CmpResult => .less\n",
        "(L, null) == (L, null)",
    );
    rejects_constant_argument(
        "struct Item { n: i64 }\nconst ITEM: Item = Item(n: 1)\nconst L: list<Item> = [ITEM]\nimpl const fn compare_(lhs: tuple<list<Item>, i64?>, rhs: tuple<list<Item>, i64?>) -> CmpResult => .less\n",
        "(L, null) == (L, null)",
    );
    holds(
        "struct Item { n: i64 }\nconst L: list<Item> = [Item(n: 1)]\nimpl const fn compare_(lhs: tuple<list<Item, 2>, i64?>, rhs: tuple<list<Item, 2>, i64?>) -> CmpResult => .less\n",
        &[("(L, null) == (L, null)", true)],
    );
    holds(
        "struct Item { n: i64 }\nconst L: list<Item> = [Item(n: 1)]\nimpl const fn compare_(lhs: tuple<list<Item?>, i64?>, rhs: tuple<list<Item?>, i64?>) -> CmpResult => .less\n",
        &[("(L, null) == (L, null)", true)],
    );
    holds(
        "struct Item { n: i64 }\nstruct Other { n: i64 }\nconst L: list<Item> = [Item(n: 1)]\nimpl const fn compare_(lhs: tuple<list<Other>, i64?>, rhs: tuple<list<Other>, i64?>) -> CmpResult => .less\n",
        &[("(L, null) == (L, null)", true)],
    );
    holds(
        "abstract struct Base { n: i64 }\nstruct Item : Base {}\nconst L: list<Item> = [Item(n: 1)]\nimpl const fn compare_(lhs: tuple<list<Base>, i64?>, rhs: tuple<list<Base>, i64?>) -> CmpResult => .less\n",
        &[("(L, null) == (L, null)", true)],
    );
    rejects_constant_argument(
        "struct Item { n: i64 }\nconst L0: list<Item> = [Item(n: 1)]\nconst L1: list<list<Item>> = [L0, L0, [Item(n: 1)]]\nconst L2: list<list<list<Item>>> = [L1, L1, [[Item(n: 1)]]]\nimpl const fn compare_(lhs: tuple<list<list<list<Item>>>, i64?>, rhs: tuple<list<list<list<Item>>>, i64?>) -> CmpResult => .less\n",
        "(L2, null) == (L2, null)",
    );
    holds(
        "struct Item { n: i64 }\nconst L0: list<Item> = [Item(n: 1)]\nconst L1: list<list<Item>> = [L0, L0, [Item(n: 1)]]\nconst L2: list<list<list<Item>>> = [L1, L1, [[Item(n: 1)]]]\nimpl const fn compare_(lhs: tuple<list<list<list<Item, 2>>>, i64?>, rhs: tuple<list<list<list<Item, 2>>>, i64?>) -> CmpResult => .less\n",
        &[("(L2, null) == (L2, null)", true)],
    );
}

/// TST-1, GEN-6f, OPS-14 (#6002): an invisible test `eq_`, an `eq_` that needs
/// an extra required argument, or a generic `eq_` whose `requires` rejects
/// `i64` cannot bypass the open-order check on `((1, []) == (1, []))`.
#[test]
fn an_unselectable_eq_does_not_bypass_the_open_order_check() {
    for extra in [
        "test other {\n    impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => true\n    assert true\n}\n",
        "impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: T) -> bool requires T == str => true\n",
    ] {
        rejects_constant_argument(&format!("{GREATER}{extra}"), "(1, []) == (1, [])");
    }
}

/// OPS-12 (#6002): a `ne_` candidate cannot be selected for a plain `==` of
/// open collections, while it still blocks `!=`.
#[test]
fn an_inequality_candidate_does_not_block_open_equality() {
    let declared =
        "impl const fn ne_(lhs: tuple<str, i64?>, rhs: tuple<str, i64?>) -> bool => true\n";
    holds(declared, &[("(\"a\", null) == (\"a\", null)", true)]);
    rejects_constant_argument(declared, "(\"a\", null) != (\"a\", null)");
}

/// TYPE-10 (#6002): a fixed-length list candidate of another length cannot take
/// an open list of a different length, so its positions still compare; one of
/// the same length still blocks.
#[test]
fn a_fixed_list_of_another_length_does_not_block_an_open_comparison() {
    for declared in [
        "impl const fn compare_(lhs: list<tuple<str, i64?>, 2>, rhs: list<tuple<str, i64?>, 2>) -> CmpResult => .equivalent\n",
        "const TWO: i64 = 2\nimpl const fn compare_(lhs: list<tuple<str, i64?>, TWO>, rhs: list<tuple<str, i64?>, TWO>) -> CmpResult => .equivalent\n",
    ] {
        holds(declared, &[("[(\"a\", null)] == [(\"a\", null)]", true)]);
        rejects_constant_argument(
            declared,
            "[(\"a\", null), (\"b\", null)] == [(\"a\", null), (\"b\", null)]",
        );
    }
}
