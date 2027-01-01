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

/// A tuple's position with no `compare_`, so that core declares none for the
/// tuple (OPS-14), and two strings that the program's candidate has equal.
const SAME_TEXT: &str = "enum Marker { ready }
impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent
";

/// OPS-2: the two strings at a position compare by the declared candidate, and
/// the tuple has the answer though its other position has no `compare_`.
#[test]
fn a_position_compares_by_the_declared_candidate() {
    holds(
        SAME_TEXT,
        &[
            ("(\"a\", Marker.ready) == (\"b\", Marker.ready)", true),
            ("(\"a\", Marker.ready) != (\"b\", Marker.ready)", false),
            ("[(\"a\", Marker.ready)] == [(\"b\", Marker.ready)]", true),
        ],
    );
}

/// GEN-7, GEN-3, TST-1: a position that an instance gives, a whole tuple that
/// it gives, and a `requires` compare by the same candidate.
#[test]
fn an_instance_compares_positions_by_the_declared_candidate() {
    let checked = case(&format!(
        "{SAME_TEXT}const fn piece<const N: str>(x: Truth<((N, Marker.ready) == (\"b\", Marker.ready))>) -> i64 => 1
const fn given_piece(x: Truth<true>) -> i64 => piece<\"a\">(x)
const fn told<const B: bool>() -> bool => B
const fn whole<const P: tuple<str, Marker>>() -> bool => told<(P == (\"b\", Marker.ready))>()
const fn given_whole() -> bool => whole<(\"a\", Marker.ready)>()
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keys = told_keys(&checked);
    assert_eq!(keys.len(), 1, "{keys:?}");
    assert!(keys[0].contains("true"), "{keys:?}");
}

/// OPS-2, TYPE-14, GEN-3: a `null` leaves the type of a tuple open, and a
/// `requires` compares two tuples as the operation does.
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
    // Two dictionaries with such a value have no answer of their own yet. They
    // are not told apart by their text.
    let direct = "const fn c0() -> Truth<true> => \
        flag<({\"k\": (\"a\", null)} == {\"k\": (\"b\", null)})>()\n";
    let checked = case(&format!("{SAME_TEXT}{direct}"));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:38 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
    let checked = case(&format!(
        "{SAME_TEXT}const fn only<const P: tuple<str, Marker>>() -> bool
    requires P == (\"b\", Marker.ready) => true
const fn calls() -> bool => only<(\"a\", Marker.ready)>()
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TST-1, GEN-7: a generic body is read once, and its instance in a test
/// compares a position by the test's candidate.
#[test]
fn an_instance_made_in_a_test_compares_positions_by_the_tests_candidate() {
    let checked = case(
        "enum Marker { ready }
const fn told<const B: bool>() -> bool => B
const fn same<const N: str>() -> bool => told<((N, Marker.ready) == (\"b\", Marker.ready))>()
test scoped {
    impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent
    assert same<\"a\">()
}
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keys = told_keys(&checked);
    assert!(
        !keys.is_empty() && keys.iter().all(|key| key.contains("true")),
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
