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

/// GEN-3, OPS-2: a `requires` compares two collections as the operation does.
#[test]
fn a_requirement_compares_each_part_of_a_collection() {
    for (parameter, compared, given) in [
        (
            "const P: tuple<str, Marker>",
            "P == (\"b\", Marker.ready)",
            "(\"a\", Marker.ready)",
        ),
        ("const N: str", "[N] == [\"b\"]", "\"a\""),
        ("const N: str", "(N, null) == (\"b\", null)", "\"a\""),
        // A constraint does not begin with a brace, so a parameter gives each.
        (
            "const D: dict<i64, str>, const E: dict<i64, str>",
            "D == E",
            "{1: \"a\"}, {1: \"b\"}",
        ),
    ] {
        let text = format!(
            "const fn only<{parameter}>() -> bool
    requires {compared} => true
const fn calls() -> bool => only<{given}>()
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

/// GEN-3, GEN-5: a candidate whose own `requires` compares collections of its
/// type does not select itself without end.
#[test]
fn a_candidate_that_compares_a_collection_of_its_type_in_a_requirement_ends() {
    for compared in ["[K] == [\"a\"]", "(K, null) == (\"a\", null)"] {
        let checked = case(&format!(
            "const KEY: str = \"a\"
impl const fn compare_<const K: str = KEY>(lhs: str, rhs: str) -> CmpResult
    requires {compared} => .equivalent
const fn calls() -> Truth<true> => flag<([\"a\"] == [\"b\"])>()
"
        ));
        assert!(!checked.report.contains("panicked"), "{}", checked.report);
    }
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
    const fn own() -> bool => told<({written})>()
    assert !own()
}}
"
        );
        let checked = case(&text);
        assert_eq!(checked.summary(), NONE, "{text}{}", checked.report);
        let keys = told_keys(&checked);
        for value in ["true", "false"] {
            assert!(
                keys.iter().any(|key| key.contains(value)),
                "{value}: {text}{keys:?}"
            );
        }
    }
}

/// TST-1, GEN-7: a written type that an instance completes compares by the
/// candidates that its own declaration sees: a test's for what the test
/// declares, and the ordinary ones for the module's, whatever other candidate
/// of a collection the module declares.
#[test]
fn an_instance_completes_a_type_by_the_candidates_of_its_declaration() {
    let unrelated =
        "impl const fn compare_(lhs: list<i64>, rhs: list<i64>) -> CmpResult => .less\n";
    let written = "[N] == [\"a\"]";
    let open = |name: &str| {
        format!("const fn {name}<const N: str>() -> Truth<({written})> => flag<({written})>()\n")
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
