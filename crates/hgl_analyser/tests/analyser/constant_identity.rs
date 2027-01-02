//! The analyser against UNIT-13's rule of when two compile-time
//! constants are the same, sentence by sentence, and the rules that
//! point at it: EXPR-5, TYPE-3, GEN-1, GEN-3, GEN-13 and its worked
//! fragment, UNIT-9 and CTRL-6, and TYPE-16's proposed sentence on a
//! delta's keys.
//!
//! A finding is written `line code`: the line of `m.hgl`, counted from
//! the `module` line, and the catalogued code.

use crate::common;

use common::{Checked, check, visit_selected, visit_selected_in_instances};
use hgl_analyser::{Argument, Detail, Type};

/// Checks one file, `m.hgl`, of module `m`. The `module` line is added,
/// so the text given starts on line 2.
fn module(text: &str) -> Checked {
    check(&[("m.hgl", &format!("module m\n{text}"))])
}

/// Each finding of `checked` as `line code`.
fn found(checked: &Checked) -> Vec<String> {
    checked
        .summary()
        .iter()
        .map(|finding| {
            let mut parts = finding.split(' ');
            let at = parts.next().unwrap_or_default();
            let code = parts.next().unwrap_or_default();
            let line = at.split(':').nth(1).unwrap_or_default();
            let code = code.rsplit('/').next().unwrap_or_default();
            format!("{line} {code}")
        })
        .collect()
}

/// Asserts what `text`, a module's declarations after `module m`, is
/// rejected for: each finding as `line code`.
fn expect(text: &str, findings: &[&str]) {
    let checked = module(text);
    assert_eq!(found(&checked), findings, "{text}\n{}", checked.report);
}

/// GEN-13's accepted declaration fragments, on lines 2 and 3.
const FRAGMENT: &str = concat!(
    "struct Scaled<const k: f64> { value: f64 }\n",
    "const fn reciprocal<const k: f64>() -> f64 => 1.0 / k\n",
);

/// The key a target names the instance or the class by, of the one
/// generic value argument of each parameter of the function `name`.
fn argument_keys(checked: &Checked, name: &str) -> Vec<Option<String>> {
    let module = checked.program.module("m").expect("the module exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the function exists");
    let Detail::Callable(signature) = &module.details[index] else {
        panic!("{name} is {:?}", module.details[index]);
    };
    signature
        .parameters
        .iter()
        .map(|parameter| match &parameter.ty {
            Type::Named { arguments, .. } => match arguments.as_slice() {
                [Argument::Constant(constant)] => constant.value.key(),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// GEN-13: "For `struct Scaled<const k: f64>`, `Scaled<1>` and
/// `Scaled<1.0>` are one type, and `Scaled<-0.0>` is not
/// `Scaled<0.0>`." Its fragment: "`Scaled<1>`, `Scaled<1.0>` and
/// `Scaled<1.00>` are one type ... Deliberate rejection: a
/// `Scaled<-0.0>` where a `Scaled<0.0>` is expected (`type.mismatch`)."
/// TYPE-3: "Generic applications are invariant by origin and complete
/// canonical arguments, a value argument by its value (UNIT-13)".
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn scaled_of_one_however_written_is_one_type_and_of_minus_zero_another() {
    let accepted = format!(
        "{FRAGMENT}const fn one(a: Scaled<1>, b: Scaled<1.0>, c: Scaled<1.00>) -> list<Scaled<1.0>, 3> => [a, b, c]\n\
         const fn first(a: Scaled<1.00>) -> Scaled<1> => a\n\
         const fn given(b: Scaled<1>) -> list<Scaled<1.0>, 3> => one(b, b, b)\n\
         const fn zeros(a: Scaled<0.0>, b: Scaled<-0.0>) -> f64 => a.value + b.value\n"
    );
    expect(&accepted, &[]);
    // One value is one key, which a target writes one class by.
    let checked = module(&accepted);
    assert_eq!(
        argument_keys(&checked, "one"),
        vec![Some("1.0".to_string()); 3]
    );
    let zeros = argument_keys(&checked, "zeros");
    assert_ne!(zeros[0], zeros[1], "{zeros:?}");
    expect(
        &format!(
            "{FRAGMENT}const fn returned(a: Scaled<-0.0>) -> Scaled<0.0> => a\n\
             const fn wants(a: Scaled<0.0>) -> f64 => a.value\n\
             const fn gives(b: Scaled<-0.0>) -> f64 => wants(b)\n\
             const fn made() -> Scaled<0.0> => Scaled<-0.0>(value: 1.0)\n\
             const fn back(a: Scaled<0.0>) -> Scaled<-0.0> => a\n"
        ),
        &[
            "4 type.mismatch",
            "6 type.mismatch",
            "7 type.mismatch",
            "8 type.mismatch",
        ],
    );
}

/// GEN-13: "`reciprocal<1>()` and `reciprocal<1.0>()` call one
/// instance. `reciprocal<0.0>()` is positive infinity and
/// `reciprocal<-0.0>()` negative infinity, whichever is called first.
/// With `requires k == 0.0` added, `reciprocal` admits both of those
/// calls (GEN-3)." GEN-3: "An equality of two constants there is the
/// `==` a program evaluates, and not their sameness (UNIT-13)".
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn requires_k_equal_to_zero_admits_both_zeros() {
    let guarded = concat!(
        "struct Scaled<const k: f64> { value: f64 }\n",
        "const fn reciprocal<const k: f64>() -> f64 requires k == 0.0 => 1.0 / k\n",
    );
    expect(
        &format!(
            "{guarded}const fn both() -> f64 => reciprocal<0.0>() + reciprocal<-0.0>()\n\
             const fn flipped() -> f64 => reciprocal<-0.0>() + reciprocal<0.0>()\n\
             const fn spelled() -> f64 => reciprocal<0>() + reciprocal<-(0.0)>() + reciprocal<0.00>()\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{guarded}const fn one() -> f64 => reciprocal<1>()\n\
             const fn nan() -> f64 => reciprocal<0.0 / 0.0>()\n"
        ),
        &["4 requires.unmet", "5 requires.unmet"],
    );
    // Without the `requires`, each of the fragment's calls is admitted.
    expect(
        &format!(
            "{FRAGMENT}const fn calls() -> list<f64, 4> => \
             [reciprocal<1>(), reciprocal<1.0>(), reciprocal<0.0>(), reciprocal<-0.0>()]\n"
        ),
        &[],
    );
}

/// UNIT-13: "Two compile-time constants are one where those values are
/// the same, however each is written: `1`, `1.0` and `1.00` as an
/// `f64`; `60s` and `1m`; the `datetime`s `@2026-09-03T09:30Z` and
/// `@2026-09-03T10:30+01:00`, one instant." And another value is
/// another constant.
#[test]
fn the_constants_unit_13_names_are_one_however_written() {
    let boxes = concat!(
        "struct FBox<const X: f64> { v: i64 }\n",
        "struct DBox<const X: duration> { v: i64 }\n",
        "struct TBox<const X: datetime> { v: i64 }\n",
    );
    expect(
        &format!(
            "{boxes}const fn f(a: FBox<1>, b: FBox<1.0>) -> FBox<1.00> => b\n\
             const fn g(a: FBox<1.00>) -> FBox<1> => a\n\
             const fn d(a: DBox<60s>) -> DBox<1m> => a\n\
             const fn t(a: TBox<@2026-09-03T09:30Z>) -> TBox<@2026-09-03T10:30+01:00> => a\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{boxes}const fn f(a: FBox<1>) -> FBox<1.01> => a\n\
             const fn d(a: DBox<60s>) -> DBox<1h> => a\n\
             const fn t(a: TBox<@2026-09-03T09:30Z>) -> TBox<@2026-09-03T09:30+01:00> => a\n"
        ),
        &["5 type.mismatch", "6 type.mismatch", "7 type.mismatch"],
    );
}

/// UNIT-13: "The same value is not `==` ...: `-0.0` and `0.0` are two
/// constants, though `-0.0 == 0.0`, and any two NaNs, `0.0 / 0.0` among
/// them, are one constant, though `==` holds for no NaN." "An equality
/// the program writes, in a `requires` as elsewhere, is the language's
/// `==` (GEN-3)": here a constant expression's.
#[test]
fn the_same_constant_is_not_the_equality_the_program_writes() {
    let shared = concat!(
        "struct Scaled<const k: f64> { value: f64 }\n",
        "struct Flag<const X: bool> { v: i64 }\n",
        "const NAN: f64 = 0.0 / 0.0\n",
        "const ZEROS: bool = -0.0 == 0.0\n",
    );
    // Any two NaNs are one constant, a negative one and one an infinity
    // gives among them; and `-0.0 == 0.0` is true however it is read.
    expect(
        &format!(
            "{shared}const fn a(x: Scaled<NAN>) -> Scaled<0.0 / 0.0> => x\n\
             const fn b(x: Scaled<-(0.0 / 0.0)>) -> Scaled<NAN> => x\n\
             const fn c(x: Scaled<(1.0 / 0.0) * 0.0>) -> Scaled<NAN> => x\n\
             const fn d(x: Flag<(-0.0 == 0.0)>, y: Flag<ZEROS>) -> list<Flag<true>, 2> => [x, y]\n\
             const fn e(x: Flag<(NAN == NAN)>, y: Flag<(0.0 / 0.0 == 0.0 / 0.0)>) -> list<Flag<false>, 2> => [x, y]\n\
             const fn f(x: Flag<(-0.0 != 0.0)>, y: Flag<(NAN != NAN)>) -> list<Flag<false>, 2> => [x, Flag<false>(v: y.v)]\n"
        ),
        &[],
    );
    // Equal by `==` and still two constants: two types.
    expect(
        &format!(
            "{shared}const fn a(x: Scaled<-0.0>) -> Scaled<0.0> => x\n\
             const fn b(x: Flag<(-0.0 == 0.0)>) -> Flag<false> => x\n\
             const fn c(x: Flag<(NAN == NAN)>) -> Flag<true> => x\n"
        ),
        &["6 type.mismatch", "7 type.mismatch", "8 type.mismatch"],
    );
}

/// TYPE-8, TYPE-14: compare presence and contained type before the payload.
#[test]
fn optional_boxes_keep_their_contents_in_constant_equality() {
    expect(
        concat!(
            "struct Flag<const X: bool> { v: i64 }\n",
            "const NONE_I: i64? = null\n",
            "const NONE_S: str? = null\n",
            "const BOX_I: any = NONE_I\n",
            "const BOX_S: any = NONE_S\n",
            "const I: any? = BOX_I\n",
            "const S: any? = BOX_S\n",
            "const ABSENT: any? = null\n",
            "const ONE_I: any? = 1\n",
            "const ONE_F: any? = 1.0\n",
            "const fn a(x: Flag<(I == ABSENT)>) -> Flag<false> => x\n",
            "const fn b(x: Flag<(I == S)>) -> Flag<false> => x\n",
            "const fn c(x: Flag<(ONE_I != ONE_F)>) -> Flag<true> => x\n",
            "const fn d(x: Flag<(I == I)>) -> Flag<true> => x\n",
            "const fn e(x: Flag<(ABSENT == null)>) -> Flag<true> => x\n",
        ),
        &[],
    );
}

/// Functions that give, forward and choose boxes, and a comparison's result
/// as a type. A case starts on line 28.
const COMPUTED_BOXES: &str = "\
struct Flag<const X: bool> { v: i64 }
const NO_I: i64? = null
const NO_S: str? = null
const fn yes() -> bool => true
const fn one() -> any => 1
const fn point() -> any => 1.0
const fn pass(x: any) -> any => x
const fn local(x: any) -> any {
    let y: any = x
    let z = y
    return z
}
const fn nested(x: any, y: any) -> any {
    let z: any = pass(y)
    return pass(x)
}
const fn lift(x: any) -> any? => x
const fn absent() -> any? => null
const fn defaulted(x: any = one()) -> any => x
const fn same(x: any, y: any) -> bool => x == y
const fn pick(first: bool) -> any {
    if first { return 1 }
    return 1.0
}
const YES: any = yes()
const TRUE: any = true
";

/// TYPE-8, UNIT-13: a box that a value function computes keeps the type it
/// holds, through its parameters, its `let`s and its result, as a literal's
/// does.
#[test]
fn a_computed_box_keeps_the_type_it_holds() {
    let holds = |declared: &str, comparison: &str, result: bool| {
        let text = format!(
            "{COMPUTED_BOXES}{declared}\n\
             const fn check(x: Flag<({comparison})>) -> Flag<{result}> => x\n"
        );
        expect(&text, &[]);
    };
    holds("", "YES == TRUE", true);
    for made in [
        "one()",
        "pass(1)",
        "pass(one())",
        "local(1)",
        "local(pass(1))",
        "nested(1, 1.0)",
        "defaulted()",
        "pick(true)",
        "if yes() { 1 } else { 1.0 }",
    ] {
        let declared = format!(
            "const A: any = {made}\nconst ALIAS: any = A\nconst I: any = 1\nconst F: any = 1.0"
        );
        holds(&declared, "A == I", true);
        holds(&declared, "ALIAS == I", true);
        holds(&declared, "A != F", true);
        holds(&declared, "ALIAS == F", false);
    }
    // Two computed boxes, and one compared inside a function.
    holds(
        "const A: any = one()\nconst B: any = point()",
        "A == B",
        false,
    );
    holds("const R: bool = same(1, one())", "R", true);
    holds("const R: bool = same(1, 1.0)", "R", false);
    holds("const R: bool = same(local(1), pass(1.0))", "R", false);
}

/// TYPE-8, TYPE-14: a computed box of a typed null differs from an absent
/// one, and from a null of another type.
#[test]
fn a_computed_optional_box_keeps_its_contents() {
    expect(
        &format!(
            "{COMPUTED_BOXES}\
             const I: any? = lift(NO_I)\n\
             const S: any? = lift(NO_S)\n\
             const BOX: any = NO_I\n\
             const LITERAL: any? = BOX\n\
             const ABSENT: any? = absent()\n\
             const fn a(x: Flag<(I == LITERAL)>) -> Flag<true> => x\n\
             const fn b(x: Flag<(I == S)>) -> Flag<false> => x\n\
             const fn c(x: Flag<(I == ABSENT)>) -> Flag<false> => x\n\
             const fn d(x: Flag<(ABSENT == null)>) -> Flag<true> => x\n"
        ),
        &[],
    );
}

/// ERR-12, UNIT-13: an absent box that a function gives fails where a
/// required one reads it, a parameter of a function that is followed too.
#[test]
fn a_computed_absent_box_fails_at_a_required_one() {
    expect(
        &format!(
            "{COMPUTED_BOXES}\
             const A: any = absent()\n\
             const B: any = pass(absent())\n\
             const C: any? = absent()\n"
        ),
        &["28 constant.failure", "29 constant.failure"],
    );
}

/// TYPE-8, GEN-7l: a choice that an instance makes between two boxes has the
/// type both hold. Where they hold two, no comparison of it is known.
#[test]
fn a_choice_of_boxes_compares_only_where_both_hold_one_type() {
    let case = |otherwise: &str| {
        let checked = module(&format!(
            "{COMPUTED_BOXES}\
             const fn take<const X: bool>() -> bool => X\n\
             const fn a<const N: i64>() -> bool =>\n\
             take<same(if N > 0 {{ 1 }} else {{ {otherwise} }}, 1.0)>()\n"
        ));
        found(&checked)
    };
    assert_eq!(case("2"), Vec::<String>::new());
    assert_eq!(case("2.0"), ["30 generic.argument_constant"]);
}

/// CTRL-10, GEN-7l, ERR-9: a failed arm contributes no payload type
/// and reports its failure only in an instance that selects it.
#[test]
fn boxed_comparisons_defer_failure_in_either_arm() {
    let shared = format!(
        "{COMPUTED_BOXES}\
         const fn take<const X: bool>() -> bool => X\n\
         const fn compare_first<const N: i64>() -> bool => take<same(if N > 0 {{ 1 }} else {{ 4 // 0 }}, 1)>()\n\
         const fn compare_second<const N: i64>() -> bool => take<same(if N > 0 {{ 4 // 0 }} else {{ 1 }}, 1)>()\n"
    );
    expect(
        &format!("{shared}const fn good() -> bool => compare_first<1>() && compare_second<0>()\n"),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn bad_first() -> bool => compare_first<0>()\n\
             const fn bad_second() -> bool => compare_second<1>()\n"
        ),
        &["31 constant.failure", "32 constant.failure"],
    );
}

/// TYPE-8, GEN-8: a choice can still swap two typed nulls. A list
/// preserves both payload types and a parameter names one box.
#[test]
fn boxes_of_unknown_types_are_equal_only_where_they_are_one() {
    expect(
        &format!(
            "{COMPUTED_BOXES}\
             const I: any = NO_I\n\
             const S: any = NO_S\n\
             const XS: list<any> = [NO_I, NO_S]\n\
             const fn take<const X: bool>() -> bool => X\n\
             const fn swapped<const N: i64>() -> bool =>\n\
             take<same(if N > 0 {{ I }} else {{ S }}, if N > 0 {{ S }} else {{ I }})>()\n\
             const fn entries(x: Flag<(XS[0] == XS[1])>) -> Flag<false> => x\n\
             const fn itself<const N: any>(x: Flag<(N == N)>) -> Flag<(N == N)> => x\n"
        ),
        &["33 generic.argument_constant"],
    );
}

/// UNIT-13: "How a constant is written is kept with it, for diagnostics
/// ... and is never compared: a constant has one value however it is
/// written." TYPE-18, FMT-5: a message names each type by its canonical
/// spelling, a constant argument by its value (`Scaled<-0.0>` for
/// `-(0.0)`, `Scaled<0.0>` for `0.00`), not by the expression that
/// supplied it. The written form is kept beside the value
/// (`Constant::text`) for one with no value known.
#[test]
fn a_message_names_a_constant_argument_by_its_value() {
    let checked = module(&format!(
        "{FRAGMENT}const fn a(x: Scaled<-(0.0)>) -> Scaled<0.00> => x\n"
    ));
    assert_eq!(found(&checked), ["4 type.mismatch"]);
    assert_eq!(
        checked.findings[0].message,
        "this is `Scaled<-0.0>`, and the function's result is `Scaled<0.0>`"
    );
}

/// FMT-5, TYPE-18 (#1638): a duration argument in a type's text is
/// written as FMT-5 writes a duration: whole numbers of each unit that
/// is not zero, the largest units first, `0s` for none and a `-` before
/// one below zero. Two durations that differ differ in text.
#[test]
fn a_duration_argument_is_written_in_its_largest_units() {
    let checked = module(concat!(
        "struct W<const N: duration> { value: f64 }\n",
        "const fn a(x: W<90m>) -> W<1s500ms> => x\n",
        "const fn b(x: W<-250ms>) -> W<0s> => x\n",
        "const fn c(x: W<1us>) -> W<25h> => x\n",
        "const fn d(x: W<5m>) -> W<6m> => x\n",
    ));
    assert_eq!(
        found(&checked),
        [
            "3 type.mismatch",
            "4 type.mismatch",
            "5 type.mismatch",
            "6 type.mismatch"
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "this is `W<1h30m>`, and the function's result is `W<1s500ms>`",
            "this is `W<-250ms>`, and the function's result is `W<0s>`",
            "this is `W<1us>`, and the function's result is `W<1d1h>`",
            "this is `W<5m>`, and the function's result is `W<6m>`",
        ]
    );
}

/// FMT-5, TYPE-18 (#909): a generic-type diagnostic writes a constant
/// argument by its canonical value, the spelling a `Type`'s conversion
/// gives, not by the expression that supplied it: `W<300s>` is
/// `W<5m>`, and `Scaled<1>` of a `const k: f64` is
/// `Scaled<1.0>`. Same-value spellings stay one type (GEN-13), with the
/// unchanged identity keys, and report nothing.
#[test]
fn generic_type_diagnostics_write_constant_arguments_canonically() {
    let checked = module(concat!(
        "struct W<const N: duration> { value: f64 }\n",
        "struct Scaled<const k: f64> { value: f64 }\n",
        // One value, however written: one type, no finding.
        "const fn same_w(x: W<5m>) -> W<300s> => x\n",
        "const fn same_scaled(x: Scaled<1>) -> Scaled<1.0> => x\n",
        // Two values: each message names the canonical text.
        "const fn a(x: W<5m>) -> W<6m> => x\n",
        "const fn b(x: Scaled<1>) -> Scaled<2.00> => x\n",
    ));
    assert_eq!(found(&checked), ["6 type.mismatch", "7 type.mismatch"]);
    assert_eq!(
        checked.findings[0].message,
        "this is `W<5m>`, and the function's result is `W<6m>`"
    );
    assert_eq!(
        checked.findings[1].message,
        "this is `Scaled<1.0>`, and the function's result is `Scaled<2.0>`"
    );
    // GEN-13: the identity keys are the value's, unchanged by display.
    assert_eq!(
        argument_keys(&checked, "same_w"),
        vec![Some("300000000us".to_string())]
    );
    assert_eq!(
        argument_keys(&checked, "same_scaled"),
        vec![Some("1.0".to_string())]
    );
}

/// GEN-1: "Repeated parameters require equivalent types or one constant
/// (UNIT-13)". A generic value parameter written in two parameters is
/// given one constant, in a value function and in a temporal one: `1`
/// and `1.00` of an `f64` are one, and so are two NaNs; `0.0` and
/// `-0.0` are two, and so are `2` and `3`.
#[test]
fn a_repeated_generic_value_parameter_is_one_constant() {
    let shared = concat!(
        "struct Scaled<const k: f64> { value: f64 }\n",
        "const NAN: f64 = 0.0 / 0.0\n",
        "const fn pair<const k: f64>(a: Scaled<k>, b: Scaled<k>) -> f64 => k\n",
        "fn both<const k: f64>(a: Scaled<k>, b: Scaled<k>) -> f64 {\n",
        "    when { return k }\n",
        "}\n",
        "const fn sized<const N: i64>(a: list<i64, N>, b: list<i64, N>) -> i64 => N\n",
    );
    expect(
        &format!(
            "{shared}const fn p(a: Scaled<1>, b: Scaled<1.00>) -> f64 => pair(a, b)\n\
             fn q(a: Scaled<1>, b: Scaled<1.00>) -> f64 => both(a, b)\n\
             const fn r(a: Scaled<NAN>, b: Scaled<0.0 / 0.0>) -> f64 => pair(a, b)\n\
             const fn s(a: list<i64, 2>, b: list<i64, 0x2>) -> i64 => sized(a, b)\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn p(a: Scaled<0.0>, b: Scaled<-0.0>) -> f64 => pair(a, b)\n\
             fn q(a: Scaled<0.0>, b: Scaled<-0.0>) -> f64 => both(a, b)\n\
             const fn s(a: list<i64, 2>, b: list<i64, 3>) -> i64 => sized(a, b)\n"
        ),
        &["9 type.mismatch", "10 type.mismatch", "11 type.mismatch"],
    );
}

/// UNIT-9: inherited defaults are not compared, so a field two parents
/// give with different literals is accepted, and left out of a
/// construction (owner ruling q-cedb9211).
#[test]
fn one_default_written_two_ways_is_one_default() {
    expect(
        concat!(
            "abstract struct Low { x: f64 = 1 }\n",
            "abstract struct High { x: f64 = 1.0 }\n",
            "struct Both : Low, High { y: i64 }\n",
            "const fn made() -> f64 => Both(y: 1).x\n",
        ),
        &[],
    );
}

/// CTRL-6: "Switch labels are typed source constants (UNIT-13), compared
/// by resolved value. Duplicate values reject, including differently
/// spelled equal enum members, and `case 1:` beside `case 0x1:`."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn case_one_beside_case_hexadecimal_one_is_a_duplicate() {
    let switch = |first: &str, second: &str| {
        format!(
            "const fn s(x: i64) -> i64 {{\n    switch x {{\n        case {first}: return 1\n        \
             case {second}: return 2\n        default: return 0\n    }}\n}}\n"
        )
    };
    expect(&switch("1", "0x1"), &["5 switch.duplicate_label"]);
    expect(&switch("0b1", "1"), &["5 switch.duplicate_label"]);
    expect(&switch("1", "0x2"), &[]);
}

/// TYPE-16, proposed: "two keys, or two members, that a delta names are
/// one where its collection takes them as one, and not by their
/// sameness as constants (UNIT-13)". As `main` has it, they are compared
/// by the language's `==`: `0.0` and `-0.0` are one key, and so one
/// overlap, and two NaNs are none. TYPE-1 also rejects `f64` keys and
/// set elements (`key.unstable`).
#[test]
fn a_deltas_keys_are_compared_by_the_languages_equality_as_proposed() {
    expect(
        concat!(
            "const fn s() -> delta<set<f64>> => delta<set<f64>>(added: {0.0,}, removed: {-0.0,})\n",
            "const fn d() -> delta<dict<f64, i64>> => delta<dict<f64, i64>>(updated: {-0.0: 1}, removed: {0.0,})\n",
        ),
        &[
            "2 key.unstable",
            "2 key.unstable",
            "2 delta.overlap",
            "3 key.unstable",
            "3 key.unstable",
            "3 delta.overlap",
        ],
    );
    expect(
        "const fn n() -> delta<set<f64>> => delta<set<f64>>(added: {0.0 / 0.0,}, removed: {0.0 / 0.0,})\n",
        &["2 key.unstable", "2 key.unstable"],
    );
}

/// TYPE-8, EXPR-7, EXPR-9: projections retain the type in each box.
#[test]
fn projected_boxes_compare_by_type_and_value() {
    let shared = concat!(
        "struct Flag<const X: bool> { v: i64 }\n",
        "const NUMS: list<any> = [1, 1.0]\n",
        "const PAIR: tuple<any, any> = (1, 1.0)\n",
    );
    expect(
        &format!(
            "{shared}const fn a(x: Flag<(NUMS[0] == NUMS[1])>) -> Flag<false> => x\n\
             const fn b(x: Flag<(PAIR[0] != PAIR[1])>) -> Flag<true> => x\n\
             const fn c(x: Flag<(NUMS[0] == PAIR[0])>) -> Flag<true> => x\n\
             const fn distinct() -> set<any> => {{NUMS[0], PAIR[1]}}\n\
             const fn distinct_keys() -> dict<any, i64> => {{NUMS[0]: 1, PAIR[1]: 2}}\n"
        ),
        &[],
    );
    expect(
        &format!("{shared}const fn duplicate() -> set<any> => {{NUMS[0], PAIR[0]}}\n"),
        &["5 set.duplicate_member"],
    );
}

/// TYPE-8, TYPE-14, GEN-5k: a nullable boxed whole keeps its type in
/// the instance key. Lifting that box into any? keeps it present.
#[test]
fn generic_boxes_keep_their_nullable_type() {
    let shared = concat!(
        "struct Tag<const N: any> { v: i64 }\n",
        "struct Maybe<const N: any?> { v: i64 }\n",
        "const NONE_I: i64? = null\n",
        "const NONE_S: str? = null\n",
        "const BOX_I: any = NONE_I\n",
        "const BOX_S: any = NONE_S\n",
        "const PRESENT_I: i64? = 7\n",
        "const PRESENT_S: str? = \"seven\"\n",
    );
    expect(
        &format!(
            "{shared}const fn a(x: Tag<NONE_I>) -> Tag<BOX_I> => x\n\
             const fn b(x: Maybe<NONE_I>) -> Maybe<null> => x\n\
             const fn c(x: Maybe<PRESENT_I>) -> Maybe<7> => x\n\
             struct Flag<const X: bool> {{ v: i64 }}\n\
             const fn check_box<const N: any>(x: Flag<(N == BOX_I)>) -> Flag<(N == BOX_I)> => x\n\
             const fn check_absent<const N: any?>(x: Flag<(N == null)>) -> Flag<(N == null)> => x\n\
             const fn d(x: Flag<false>) -> Flag<false> => check_box<NONE_S>(x)\n\
             const fn e(x: Flag<false>) -> Flag<false> => check_absent<BOX_I>(x)\n"
        ),
        &[],
    );
    for (from, to) in [
        ("Tag<NONE_I>", "Tag<NONE_S>"),
        ("Tag<PRESENT_I>", "Tag<7>"),
        ("Tag<PRESENT_S>", "Tag<\"seven\">"),
        ("Maybe<BOX_I>", "Maybe<null>"),
        ("Maybe<BOX_I>", "Maybe<BOX_S>"),
    ] {
        expect(
            &format!("{shared}const fn bad(x: {from}) -> {to} => x\n"),
            &["10 type.mismatch"],
        );
    }
}

/// TYPE-3, GEN-8: only a literal can fit its entries individually.
/// TYPE-14: an any destination supplies no context for a nested null.
#[test]
fn boxing_cannot_change_a_collection_or_type_a_bare_null() {
    expect(
        concat!(
            "const MISSING_LIST: list<any?> = [null]\n",
            "const fn take<const XS: list<any>>() -> i64 => 1\n",
            "const fn bad() -> i64 => take<MISSING_LIST>()\n",
        ),
        &["4 type.mismatch"],
    );
    expect(
        concat!(
            "const fn take<const XS: list<any>>() -> i64 => 1\n",
            "const fn bad<const XS: list<any?>>() -> i64 => take<XS>()\n",
        ),
        &["3 type.mismatch"],
    );
    expect(
        "const fn bad() -> any => {\"a\": (null, 1)}\n",
        &["2 null.context_type"],
    );
}

/// TYPE-3, TYPE-8, GEN-13: braces can box entries in a default, but a
/// named collection keeps the types of its members, keys and values.
#[test]
fn named_collection_defaults_keep_their_entry_types() {
    expect(
        concat!(
            "const NUMBERS: set<i64> = {1,}\n",
            "const INDEX: dict<i64, i64> = {1: 2}\n",
            "const MISSING: dict<str, any?> = {\"a\": null}\n",
            "const fn members<const S: set<any> = NUMBERS>() -> i64 => 1\n",
            "const fn boxed_keys<const D: dict<any, i64> = INDEX>() -> i64 => 1\n",
            "const fn values<const D: dict<str, any> = MISSING>() -> i64 => 1\n",
        ),
        &["5 type.mismatch", "6 type.mismatch", "7 type.mismatch"],
    );
    expect(
        concat!(
            "const fn members<const S: set<any> = {1,}>() -> i64 => 1\n",
            "const fn boxed_keys<const D: dict<any, i64> = {1: 2}>() -> i64 => 1\n",
            "const fn values<const D: dict<str, any> = {\"a\": 2}>() -> i64 => 1\n",
        ),
        &[],
    );
}

/// A generic function whose value takes more steps than a read may, so that a
/// constant it computes is held by its name.
const SLOW: &str = concat!(
    "const fn slow<T>(x: T?) -> T? {\n",
    "    var last = x\n",
    "    for i in 0..<100_000 { last = x }\n",
    "    return last\n",
    "}\n",
);

/// TYPE-14, EXPR-6, UNIT-13: two calls with no value here may both be absent.
/// Their payload types cannot settle the comparison before the calls run. Two
/// that are worked out are both absent, and equal.
#[test]
fn lifted_calls_have_unresolved_presence() {
    for (lifted, key) in [
        ("const fn lifted<T>(x: T?) -> T? => x\n", Some("true")),
        (SLOW.replace("slow", "lifted").as_str(), None),
    ] {
        let checked = module(&format!(
            "{lifted}{}",
            concat!(
                "struct Flag<const X: bool> { v: i64 }\n",
                "const I: i64? = lifted<i64>(null)\n",
                "const S: str? = lifted<str>(null)\n",
                "const A: any? = I\n",
                "const B: any? = S\n",
                "const fn probe(x: Flag<(A == B)>) -> i64 => x.v\n",
            )
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert_eq!(
            argument_keys(&checked, "probe"),
            [key.map(str::to_string)],
            "{lifted}"
        );
    }
}

/// GEN-2d, ERR-9: a known type difference cannot skip a failing operand.
#[test]
fn a_boxed_comparison_evaluates_its_default_operand() {
    expect(
        concat!(
            "const S: any = \"s\"\n",
            "const fn pick<const N: i64, const B: bool = ((1 // N) == S)>() -> bool => B\n",
            "const fn bad() -> bool => pick<0>()\n",
        ),
        &["4 generic.argument_constant"],
    );
}

/// GEN-2d, TYPE-8, EXPR-9: inferred payloads and dependent defaults
/// give the same instance as the corresponding explicit arguments.
#[test]
fn inferred_boxes_have_the_explicit_instance_key() {
    expect(
        concat!(
            "struct W<const A: i64 = 1, const B: any = A> { v: i64 }\n",
            "const fn defaults(x: W) -> W<1, 1> => x\n",
            "struct Tag<const N: any> { v: i64 }\n",
            "const X: any = [1, 2.0]\n",
            "const Y: any = [1, null]\n",
            "const F: list<f64> = [1.0, 2.0]\n",
            "const I: list<i64?> = [1, null]\n",
            "const EMPTY_FIRST: any = [[], [1]]\n",
            "const NESTED: list<list<i64>> = [[], [1]]\n",
            "const fn nested(x: Tag<EMPTY_FIRST>) -> Tag<NESTED> => x\n",
            "const fn floats(x: Tag<X>) -> Tag<F> => x\n",
            "const fn optional(x: Tag<Y>) -> Tag<I> => x\n",
        ),
        &[],
    );
}

fn probe_keys(text: &str) -> Vec<String> {
    let checked = module(text);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    let index = module
        .declarations
        .iter()
        .position(|d| d.name == "probe")
        .unwrap();
    let Detail::Callable(signature) = &module.details[index] else {
        panic!("expected probe's signature");
    };
    signature
        .parameters
        .iter()
        .map(|parameter| {
            let key = hgl_analyser::canonical::canonical(&checked.program, &parameter.ty).unwrap();
            let Type::Named { arguments, .. } = &parameter.ty else {
                panic!("expected a generic probe parameter");
            };
            let argument =
                hgl_analyser::instance_set::GenericArg::of(&checked.program, &arguments[0]);
            assert!(
                key.contains(&format!("<{}>", argument.text().unwrap())),
                "{key}"
            );
            key
        })
        .collect()
}

/// TYPE-8, GEN-5k: the dictionary's key type determines the identity of
/// an entry even when only the call can supply its value.
#[test]
fn deferred_entries_keep_fitted_dictionary_keys() {
    let keys = probe_keys(concat!(
        "const PRESENT_I: i64? = 7\n",
        "const SEVEN: any = 7\n",
        "const fn make_map() -> dict<any, any> => {7: 10, PRESENT_I: 20}\n",
        "const D: dict<any, any> = make_map()\n",
        "struct Tag<const N: any> { v: i64 }\n",
        "const fn probe(x: Tag<D[7]>, y: Tag<D[PRESENT_I]>, z: Tag<D[SEVEN]>) -> i64 => x.v + y.v + z.v\n",
    ));
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0], keys[2]);
    assert_ne!(keys[0], keys[1]);
}

/// GEN-5k, UNIT-13: canonical types and instance arguments use the same key for
/// a call inside either kind of aggregate: its value, or its declaration where
/// it has no value here. Either keeps the type in the box.
#[test]
fn nested_boxes_keep_declared_keys() {
    for (called, held) in [
        ("const fn slow<T>(x: T?) -> T? => x\n", "any<i64?>(7)"),
        (SLOW, "any<i64?>(m::CALLED)"),
    ] {
        let keys = probe_keys(&format!(
            "{called}{}",
            concat!(
                "const CALLED: i64? = slow<i64>(7)\n",
                "struct Batch<const XS: list<any>> { v: i64 }\n",
                "struct Pair<const XS: tuple<any, any>> { v: i64 }\n",
                "const fn probe(x: Batch<[CALLED]>, y: Pair<(CALLED, 1)>) -> i64 => x.v + y.v\n",
            )
        ));
        assert_eq!(keys.len(), 2);
        for key in keys {
            assert!(key.contains(held), "{key}");
        }
    }
}

/// UNIT-13, GEN-8c: order is immaterial even when only a declaration
/// identifies the boxed member or key. The association still matters.
#[test]
fn boxed_declarations_in_braces_have_order_independent_keys() {
    let keys = probe_keys(concat!(
        "const fn make_optional<const N: i64>() -> i64? => N\n",
        "const A: i64? = make_optional<1>()\n",
        "const B: i64? = make_optional<2>()\n",
        "struct Held<const S: set<any>> { v: i64 }\n",
        "struct Map<const D: dict<any, i64>> { v: i64 }\n",
        "const fn probe(x: Held<{A, B}>, y: Held<{B, A}>, ",
        "p: Map<{A: 1, B: 2}>, q: Map<{B: 2, A: 1}>, r: Map<{A: 2, B: 1}>) ",
        "-> i64 => x.v + y.v + p.v + q.v + r.v\n",
    ));
    assert_eq!(keys[0], keys[1]);
    assert_eq!(keys[2], keys[3]);
    assert_ne!(keys[2], keys[4]);
}

/// TYPE-8, GEN-2, GEN-5k: lifting a known box preserves the declaration
/// key. A required read in a parameter pattern still admits inference.
#[test]
fn present_boxes_survive_optional_round_trips() {
    expect(
        concat!(
            "struct Tag<const N: any> { v: i64 }\n",
            "const fn make_box<const N: i64>() -> any => N\n",
            "const fn missing() -> i64? => null\n",
            "const BOX: any = make_box<3>()\n",
            "const AGAIN: any? = BOX\n",
            "const NONE: i64? = missing()\n",
            "const WHOLE: any = NONE\n",
            "const LIFTED: any? = WHOLE\n",
            "const fn direct(x: Tag<AGAIN>) -> Tag<BOX> => x\n",
            "const fn whole(x: Tag<LIFTED>) -> Tag<WHOLE> => x\n",
            "const fn unpack<const X: any?>(x: Tag<X>) -> any? => X\n",
            "const fn inferred() -> any? => unpack(Tag<1>(v: 0))\n",
        ),
        &[],
    );
}

/// EXPR-7, GEN-5k: a call's non-nullable projections are present boxes
/// even though their values cannot be folded.
#[test]
fn projected_boxes_keep_their_instance_after_lifting() {
    expect(
        concat!(
            "struct Tag<const N: any> { v: i64 }\n",
            "struct Record { n: i64 }\n",
            "const fn numbers<const N: i64>() -> list<i64> => [N]\n",
            "const fn make_record() -> Record => Record(n: 3)\n",
            "const NS: list<i64> = numbers<3>()\n",
            "const R: Record = make_record()\n",
            "const A: any = NS[0]\n",
            "const B: any = R.n\n",
            "const OPTIONAL_A: any? = A\n",
            "const OPTIONAL_B: any? = B\n",
            "const WRAPPED: list<i64?> = [NS[0], R.n]\n",
            "const VIA_ENTRY: any? = WRAPPED[0]\n",
            "const VIA_FIELD: any? = WRAPPED[1]\n",
            "const fn entry_via_list(x: Tag<VIA_ENTRY>) -> Tag<A> => x\n",
            "const fn field_via_list(x: Tag<VIA_FIELD>) -> Tag<B> => x\n",
            "const fn item(x: Tag<OPTIONAL_A>) -> Tag<A> => x\n",
            "const fn member(x: Tag<OPTIONAL_B>) -> Tag<B> => x\n",
        ),
        &[],
    );
}

/// TYPE-8, GEN-5k, EXPR-7: a projected any needs no new read after
/// an optional container supplies the context.
#[test]
fn already_boxed_projections_keep_their_instance() {
    expect(
        concat!(
            "struct Tag<const X: any> { v: i64 }\n",
            "struct Holder { v: any }\n",
            "const fn holder() -> Holder => Holder(v: 1)\n",
            "const fn items<const N: i64>() -> list<any> => [N]\n",
            "const H: Holder = holder()\n",
            "const XS: list<any> = items<1>()\n",
            "const VIA: list<any?> = [H.v, XS[0]]\n",
            "const fn from_field(x: Tag<VIA[0]>) -> Tag<H.v> => x\n",
            "const fn from_entry(x: Tag<VIA[1]>) -> Tag<XS[0]> => x\n",
        ),
        &[],
    );
}

#[test]
fn projected_constants_use_nested_fields_defaults_and_null_paths() {
    expect(
        concat!(
            "struct Bond { id: str = \"A\"\n rate: f64 }\n",
            "struct Leg { what: Bond? = null\n side: i64 }\n",
            "const fn nested() -> set<Leg with key {.what.id}> => {Leg(what: Bond(rate: 1.0), side: 1), Leg(what: Bond(id: \"A\", rate: 2.0), side: 2)}\n",
            "const fn missing() -> dict<Leg with key {.what.id}, i64> => {Leg(side: 1): 1, Leg(what: null, side: 2): 2}\n",
            "const fn pair() -> set<tuple<str, Bond with key {.id}>> => {(\"x\", Bond(rate: 1.0)), (\"x\", Bond(rate: 2.0))}\n",
            "const fn items() -> set<list<Bond with key {.id}>> => {[Bond(rate: 1.0)], [Bond(rate: 2.0)]}\n",
        ),
        &[
            "6 set.duplicate_member",
            "7 dict.duplicate_key",
            "8 set.duplicate_member",
            "9 set.duplicate_member",
        ],
    );
}

#[test]
fn projected_deltas_and_generic_discriminators_use_collection_identity() {
    expect(
        concat!(
            "abstract struct Base { id: str }\n",
            "struct Child<T> : Base { value: T }\n",
            "const fn distinct() -> set<Base with key {type}> => {Child(id: \"A\", value: 1), Child(id: \"A\", value: \"x\")}\n",
            "struct Bond { id: str\n rate: f64 }\n",
            "const fn change() -> delta<set<Bond with key {.id}>> => delta<set<Bond with key {.id}>>(added: {Bond(id: \"A\", rate: 1.0),}, removed: {Bond(id: \"A\", rate: 2.0),})\n",
            "const fn update() -> delta<dict<Bond with key {.id}, i64>> => delta<dict<Bond with key {.id}, i64>>(updated: {Bond(id: \"A\", rate: 1.0): 1}, removed: {Bond(id: \"A\", rate: 2.0),})\n",
        ),
        &["7 delta.overlap", "8 delta.overlap"],
    );
}

/// TYPE-16h, TYPE-25, GEN-7l: a part of a key that a generic argument decides
/// is compared in each instance, and one that is no part of the key is not.
#[test]
fn projected_deltas_are_compared_in_each_instance() {
    expect(
        concat!(
            "struct Bond { id: i64\n rate: i64 }\n",
            "const fn change<const K: i64>() -> delta<set<Bond with key {.id}>> => delta<set<Bond with key {.id}>>(added: {Bond(id: K, rate: 1),}, removed: {Bond(id: 1, rate: 2),})\n",
            "const fn update<const K: i64>() -> delta<dict<Bond with key {.id}, i64>> => delta<dict<Bond with key {.id}, i64>>(updated: {Bond(id: 1, rate: 1): 1}, removed: {Bond(id: K + 1, rate: 2),})\n",
            "const fn rated<const K: i64>() -> delta<set<Bond with key {.id}>> => delta<set<Bond with key {.id}>>(added: {Bond(id: 1, rate: K),}, removed: {Bond(id: 2, rate: K),})\n",
            "const fn set_ok() -> delta<set<Bond with key {.id}>> => change<2>()\n",
            "const fn dict_ok() -> delta<dict<Bond with key {.id}, i64>> => update<1>()\n",
            "const fn rate_ok() -> delta<set<Bond with key {.id}>> => rated<1>()\n",
            "const fn set_bad() -> delta<set<Bond with key {.id}>> => change<1>()\n",
            "const fn dict_bad() -> delta<dict<Bond with key {.id}, i64>> => update<0>()\n",
        ),
        &["10 delta.overlap", "11 delta.overlap"],
    );
}

#[test]
fn projected_keys_use_implicit_null_and_applied_defaults() {
    expect(
        concat!(
            "struct Bond { id: str }\n",
            "struct Leg { what: Bond?\n side: i64 }\n",
            "const fn legs() -> set<Leg with key {.what.id}> => {Leg(side: 1), Leg(what: null, side: 2)}\n",
            "struct Tag<const N: i64> { id: i64 = N }\n",
            "const fn tags() -> set<Tag<1> with key {.id}> => {Tag<1>(), Tag<1>(id: 1)}\n",
        ),
        &["5 set.duplicate_member", "7 set.duplicate_member"],
    );
}

/// EXPR-9, TYPE-8, TYPE-25: an `any` that a key selects, or that stands beside
/// one, is compared with the type that it contains, however it was given.
#[test]
fn projected_keys_compare_what_a_box_contains() {
    let source = |body: &str| {
        format!(
            r#"module m
const NONE_I: i64? = null
const NONE_S: str? = null
const ALIAS: any = NONE_I
const ONE: any = 1
const LIST: any = [1]
const NUMS: list<any> = [1, 1.0]
struct Tag {{
    id: any
    rate: f64
}}
struct Named {{
    id: any = NONE_I
    rate: f64
}}
struct Bond {{
    id: str
    rate: f64
}}
{body}
"#
        )
    };
    let tags = |first: &str, second: &str| {
        format!(
            "const fn f() -> set<Tag with key {{.id}}> => \
             {{Tag(id: {first}, rate: 1.0), Tag(id: {second}, rate: 2.0)}}"
        )
    };
    let named = |second: &str| {
        format!(
            "const fn f() -> dict<Named with key {{.id}}, i64> => \
             {{Named(rate: 1.0): 1, Named({second}rate: 2.0): 2}}"
        )
    };
    let pairs = |first: &str, second: &str| {
        format!(
            "const fn f() -> set<tuple<any, Bond with key {{.id}}>> => \
             {{({first}, Bond(id: \"a\", rate: 1.0)), ({second}, Bond(id: \"a\", rate: 2.0))}}"
        )
    };
    for (body, repeated) in [
        (tags("NONE_I", "NONE_S"), false),
        (tags("NONE_I", "ALIAS"), true),
        (tags("ALIAS", "NONE_S"), false),
        (tags("1", "ONE"), true),
        (tags("1", "1.0"), false),
        (tags("NUMS[0]", "ONE"), true),
        (tags("NUMS[0]", "NUMS[1]"), false),
        (tags("[1]", "LIST"), true),
        (tags("[1]", "[1.0]"), false),
        (named("id: NONE_S, "), false),
        (named("id: ALIAS, "), true),
        (named(""), true),
        (pairs("NONE_I", "NONE_S"), false),
        (pairs("NONE_I", "ALIAS"), true),
        (pairs("1", "ONE"), true),
    ] {
        let checked = check(&[("m.hgl", &source(&body))]);
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        let code = if body.contains("dict<") {
            "type/dict.duplicate_key"
        } else {
            "type/set.duplicate_member"
        };
        let expected: &[&str] = if repeated { &[code] } else { &[] };
        assert_eq!(codes, expected, "{body}\n{}", checked.report);
    }
}

/// EXPR-9, TYPE-8, TYPE-25: a composite default is the same key as its value
/// written out, and each `any` in it keeps the type that it contains. So does
/// one read from a field or an entry of a constant.
#[test]
fn projected_composite_defaults_compare_what_their_boxes_contain() {
    let header = r#"const NONE_I: i64? = null
const NONE_S: str? = null
const PAIR: tuple<any, i64> = (NONE_I, 0)
struct Box { v: any }
const BOX_I: Box = Box(v: NONE_I)
const BOX_S: Box = Box(v: NONE_S)
struct Held { p: tuple<any, i64> }
const HELD_I: Held = Held(p: (NONE_I, 0))
const HELD_S: Held = Held(p: (NONE_S, 0))
const DEEP_I: tuple<tuple<any, i64>, i64> = ((NONE_I, 0), 1)
const DEEP_S: tuple<tuple<any, i64>, i64> = ((NONE_S, 0), 1)
const LIST: list<tuple<any, i64>> = [(NONE_I, 0), (NONE_S, 0)]
const BOXES: list<any> = [NONE_I, NONE_S]
const TABLE: dict<str, tuple<any, i64>> = {"i": (NONE_I, 0), "s": (NONE_S, 0)}
const NEST: tuple<dict<str, any>, i64> = ({"i": NONE_I, "s": NONE_S}, 0)
const PLACES: dict<tuple<i64, i64>, tuple<any, i64>> = {(1, 2): (NONE_I, 0), (2, 1): (NONE_S, 0)}
const MIXED: dict<any, any> = {1: NONE_I, 1.0: NONE_S}
struct Spot { x: i64
 note: str }
const S1: Spot = Spot(x: 1, note: "a")
const WHOLE: dict<Spot, any> = {S1: NONE_I, Spot(x: 1, note: "b"): NONE_S}
const PARTS: dict<Spot with key {.x}, any> = {S1: NONE_I, Spot(x: 2, note: "a"): NONE_S}
struct Pair { id: tuple<any, i64> = (NONE_I, 0) }
struct Named { id: tuple<any, i64> = PAIR }
struct Items { id: list<any> = [NONE_I, 1] }
struct Members { id: set<any> = {NONE_I, 1} }
struct Entries { id: dict<str, any> = {"a": NONE_I} }
struct Whole { id: any = PAIR }
struct Read { id: any = BOX_I.v }
struct Inner { id: Box = Box(v: NONE_I) }
struct Outcome { id: result<any, str> = ok(NONE_I) }
struct Applied<T, const N: i64> { id: tuple<any, list<T>, i64> = (NONE_I, [], N) }
struct Plain { id: set<i64> = {1, 2} }
"#;
    // The struct, the value of a second key, and whether it is the default.
    let cases = [
        ("Pair", "(NONE_I, 0)", true),
        ("Pair", "(NONE_S, 0)", false),
        ("Pair", "PAIR", true),
        ("Pair", "HELD_I.p", true),
        ("Pair", "HELD_S.p", false),
        ("Pair", "DEEP_I[0]", true),
        ("Pair", "DEEP_S[0]", false),
        // EXPR-7: a position below zero counts from the end.
        ("Pair", "DEEP_I[-2]", true),
        ("Pair", "DEEP_S[-2]", false),
        ("Pair", "LIST[0]", true),
        ("Pair", "LIST[-2]", true),
        ("Pair", "LIST[-1]", false),
        ("Pair", "TABLE[\"i\"]", true),
        ("Pair", "TABLE[\"s\"]", false),
        ("Pair", "(BOX_I.v, 0)", true),
        ("Pair", "(BOX_S.v, 0)", false),
        ("Named", "(NONE_I, 0)", true),
        ("Named", "(NONE_S, 0)", false),
        ("Items", "[NONE_I, 1]", true),
        ("Items", "[NONE_S, 1]", false),
        ("Members", "{1, NONE_I}", true),
        ("Members", "{1, NONE_S}", false),
        ("Entries", "{\"a\": NONE_I}", true),
        ("Entries", "{\"a\": NONE_S}", false),
        ("Whole", "PAIR", true),
        ("Whole", "HELD_S.p", false),
        ("Read", "NONE_I", true),
        ("Read", "BOX_S.v", false),
        ("Read", "BOXES[-2]", true),
        ("Read", "BOXES[-1]", false),
        ("Read", "NEST[-2][\"i\"]", true),
        ("Read", "NEST[-2][\"s\"]", false),
        // TYPE-25, TYPE-8: an index is compared as the dictionary's keys are.
        ("Pair", "PLACES[(1, 2)]", true),
        ("Pair", "PLACES[(2, 1)]", false),
        ("Read", "MIXED[1]", true),
        ("Read", "MIXED[1.0]", false),
        ("Read", "WHOLE[Spot(x: 1, note: \"a\")]", true),
        ("Read", "WHOLE[Spot(x: 1, note: \"b\")]", false),
        ("Read", "PARTS[Spot(x: 1, note: \"z\")]", true),
        ("Read", "PARTS[Spot(x: 2, note: \"z\")]", false),
        ("Inner", "Box(v: NONE_I)", true),
        ("Inner", "Box(v: NONE_S)", false),
        ("Outcome", "ok(NONE_I)", true),
        ("Outcome", "ok(NONE_S)", false),
        ("Applied<str, 3>", "(NONE_I, [], 3)", true),
        ("Applied<str, 3>", "(NONE_S, [], 3)", false),
        ("Applied<str, 3>", "(NONE_I, [], 4)", false),
        ("Plain", "{2, 1}", true),
        ("Plain", "{2, 3}", false),
    ];
    let mut source = header.to_string();
    // `module m` is the first line of what is checked.
    let mut expected = Vec::new();
    for (index, (of, second, repeated)) in cases.into_iter().enumerate() {
        let line = source.lines().count() + 2;
        source.push_str(&format!(
            "const fn f{index}() -> dict<{of} with key {{.id}}, i64> => \
             {{{of}(): 1, {of}(id: {second}): 2}}\n"
        ));
        if repeated {
            expected.push(format!("{line} dict.duplicate_key"));
        }
    }
    let line = source.lines().count() + 2;
    for removed in ["NONE_I", "NONE_S"] {
        source.push_str(&format!(
            "const fn change_{removed}() -> delta<set<Pair with key {{.id}}>> => \
             delta<set<Pair with key {{.id}}>>(added: {{Pair(),}}, removed: {{Pair(id: ({removed}, 0)),}})\n"
        ));
    }
    expected.push(format!("{line} delta.overlap"));
    // A default can hold keys that read defaults of their own.
    let line = source.lines().count() + 2;
    source.push_str(
        "struct Outer { keys: set<Pair with key {.id}> = {Pair(), Pair(id: (NONE_I, 0))} }\n",
    );
    expected.push(format!("{line} set.duplicate_member"));
    let expected: Vec<_> = expected.iter().map(String::as_str).collect();
    expect(&source, &expected);
}

/// UNIT-7, TYPE-5: a default of another module's struct, or of its parent, is
/// read in that module's scope with the arguments applied.
#[test]
fn projected_composite_defaults_of_an_imported_struct_are_compared() {
    let defaults = r#"module a
export const NONE_I: i64? = null
export const NONE_S: str? = null
export struct Pair { id: tuple<any, i64> = (NONE_I, 0) }
export struct Applied<T, const N: i64> { id: tuple<any, list<T>, i64> = (NONE_I, [], N) }
export struct Items<T> { id: list<T> = [] }
export struct Members<T> { id: set<T> = {,} }
export abstract struct Base<T> { id: tuple<any, list<T>> = (NONE_I, []) }
export struct Child: Base<i64> { }
"#;
    let mut source =
        "module m\nuse a::{NONE_I, NONE_S, Pair, Applied, Items, Members, Child}\n".to_string();
    let mut expected = Vec::new();
    for (index, (of, second, repeated)) in [
        ("Pair", "(NONE_I, 0)", true),
        ("Pair", "(NONE_S, 0)", false),
        ("Applied<str, 3>", "(NONE_I, [], 3)", true),
        ("Applied<str, 3>", "(NONE_S, [], 3)", false),
        ("Applied<str, 3>", "(NONE_I, [], 4)", false),
        ("Items<any>", "[]", true),
        ("Items<any>", "[1]", false),
        ("Members<any>", "{,}", true),
        ("Members<any>", "{1,}", false),
        ("Child", "(NONE_I, [])", true),
        ("Child", "(NONE_S, [])", false),
    ]
    .into_iter()
    .enumerate()
    {
        let line = source.lines().count() + 1;
        source.push_str(&format!(
            "const fn f{index}() -> dict<{of} with key {{.id}}, i64> => \
             {{{of}(): 1, {of}(id: {second}): 2}}\n"
        ));
        if repeated {
            expected.push(format!("{line} dict.duplicate_key"));
        }
    }
    let checked = check(&[("a.hgl", defaults), ("m.hgl", &source)]);
    assert_eq!(found(&checked), expected, "{source}\n{}", checked.report);
}

#[test]
fn projected_keys_preserve_unordered_collections_and_result_arms() {
    expect(
        concat!(
            "struct Bond { id: i64\n rate: i64 }\n",
            "struct Group { ids: set<i64> }\n",
            "const fn groups() -> set<Group with key {.ids}> => {Group(ids: {1, 2}), Group(ids: {2, 1})}\n",
            "const fn books() -> set<dict<str, Bond with key {.id}>> => {{\"a\": Bond(id: 1, rate: 2)}, {\"a\": Bond(id: 1, rate: 3)}}\n",
            "const fn outcomes() -> set<result<Bond with key {.id}, str>> => {ok(Bond(id: 1, rate: 2)), ok(Bond(id: 1, rate: 3))}\n",
        ),
        &[
            "5 set.duplicate_member",
            "6 set.duplicate_member",
            "7 set.duplicate_member",
        ],
    );
}

/// TYPE-25, EXPR-9, EXPR-22 and TYPE-16h.2,4 apply the same selected
/// fields to repeated dictionary keys, set members and overlapping deltas.
#[test]
fn named_keys_share_repeated_children_and_keep_the_initializer_source() {
    let mut source = String::from(
        "struct Node { id: i64\n left: Node?\n right: Node? }\nconst N0: Node = Node(id: 1 + 1, left: null, right: null)\n",
    );
    for i in 1..=30 {
        let prior = i - 1;
        source.push_str(&format!(
            "const N{i}: Node = Node(id: 1 + 1, left: N{prior}, right: N{prior})\n"
        ));
    }
    source.push_str("const fn roots() -> set<Node with key {.id}> => {N30, N0}\n");
    source.push_str(concat!(
        "const fn children() -> set<Node with key {.left}> => {N14, N14}\n",
        "const fn distinct() -> set<Node with key {.left}> => {N14, N15}\n",
        "const fn same_child() -> dict<Node with key {.left}, i64> => {N14: 1, Node(id: 3, left: N13, right: null): 2}\n",
        "const fn change() -> delta<set<Node with key {.left}>> => delta<set<Node with key {.left}>>(added: {N14,}, removed: {N15, N14})\n",
    ));
    expect(
        &source,
        &[
            "36 set.duplicate_member",
            "37 set.duplicate_member",
            "39 dict.duplicate_key",
            "40 delta.overlap",
        ],
    );
}

/// TYPE-25, EXPR-22 and TYPE-16h.2,4 compare a default set and an
/// explicit set by their members, regardless of order.
#[test]
fn folded_and_explicit_string_sets_have_one_key() {
    expect(
        concat!(
            "struct Group { ids: set<str> = {\"a\", \"b\"} }\n",
            "const fn groups() -> set<Group with key {.ids}> => {Group(), Group(ids: {\"b\", \"a\"})}\n",
            "const fn distinct() -> set<Group with key {.ids}> => {Group(), Group(ids: {\"a\", \"c\"})}\n",
            "const fn change() -> delta<set<Group with key {.ids}>> => delta<set<Group with key {.ids}>>(added: {Group(),}, removed: {Group(ids: {\"b\", \"a\"}),})\n",
        ),
        &["3 set.duplicate_member", "5 delta.overlap"],
    );
}

/// TYPE-25, EXPR-9: so is a default set of other members, and a default
/// dictionary, one inside a tuple too. TYPE-8: a member that is boxed in one
/// is compared with the type in its box.
#[test]
fn folded_and_explicit_braces_have_one_key() {
    expect(
        concat!(
            "const NONE_I: i64? = null\n",
            "const NONE_S: str? = null\n",
            "struct Group { ids: set<i64> = {2, 10, 1}\n by: dict<str, i64> = {\"b\": 1, \"a\": 2} }\n",
            "struct Boxes { of: set<any> = {1, \"a\"}\n names: set<any> = {\"a\", \"b\"}\n none: set<any> = {NONE_I,} }\n",
            "struct Pair { of: tuple<set<i64>, i64> = ({3, 4}, 1) }\n",
            "const fn a() -> set<Group with key {.ids}> => {Group(), Group(ids: {1, 2, 10})}\n",
            "const fn b() -> set<Group with key {.by}> => {Group(), Group(by: {\"a\": 2, \"b\": 1})}\n",
            "const fn c() -> set<Boxes with key {.of}> => {Boxes(), Boxes(of: {\"a\", 1})}\n",
            "const fn d() -> set<Boxes with key {.names}> => {Boxes(), Boxes(names: {\"b\", \"a\"})}\n",
            "const fn e() -> set<Boxes with key {.none}> => {Boxes(), Boxes(none: {NONE_I,})}\n",
            "const fn f() -> set<Pair with key {.of}> => {Pair(), Pair(of: ({4, 3}, 1))}\n",
            "const fn g() -> set<Group with key {.ids}> => {Group(), Group(ids: {1, 2})}\n",
            "const fn h() -> set<Group with key {.by}> => {Group(), Group(by: {\"a\": 1, \"b\": 2})}\n",
            "const fn i() -> set<Boxes with key {.of}> => {Boxes(), Boxes(of: {1.0, \"a\"})}\n",
            "const fn j() -> set<Boxes with key {.none}> => {Boxes(), Boxes(none: {NONE_S,})}\n",
        ),
        &[
            "10 set.duplicate_member",
            "11 set.duplicate_member",
            "12 set.duplicate_member",
            "13 set.duplicate_member",
            "14 set.duplicate_member",
            "15 set.duplicate_member",
        ],
    );
}

/// TYPE-25, NUM-5: the two zeros are one value in a key, however it holds
/// them: in a set, from a default or written out, alone or with another member
/// between them, and in a field, a tuple, a struct or a dictionary. TYPE-1: a
/// key takes no `set<f64>`. An `f64` in an `any` fails when the program runs.
#[test]
fn the_two_zeros_are_one_value_in_a_key() {
    let shared = concat!(
        "struct Inner { v: any }\n",
        "struct Held { of: set<any> = {-0.0, 0.0}\n far: set<any> = {-0.0, -1.0, 0.0}\n one: any = -0.0\n",
        " two: tuple<any, i64> = (-0.0, 1)\n deep: set<Inner> = {Inner(v: -0.0),}\n by: dict<str, any> = {\"a\": -0.0}\n",
        " keys: dict<any, i64> = {-0.0: 1} }\n",
    );
    for (field, value, repeated) in [
        ("of", "{0.0, -0.0}", true),
        ("of", "{-0.0,}", true),
        ("of", "{0.0,}", true),
        ("of", "{0.0, 1.0}", false),
        ("of", "{0,}", false),
        ("far", "{-1.0, -0.0}", true),
        ("far", "{-1.0, 0.0}", true),
        ("far", "{0.0,}", false),
        ("one", "0.0", true),
        ("one", "0", false),
        ("two", "(0.0, 1)", true),
        ("two", "(0.0, 2)", false),
        ("deep", "{Inner(v: 0.0),}", true),
        ("deep", "{Inner(v: 1.0),}", false),
        ("by", "{\"a\": 0.0}", true),
        ("keys", "{0.0: 1}", true),
        ("keys", "{0.0: 2}", false),
    ] {
        let source = format!(
            "{shared}const fn f() -> set<Held with key {{.{field}}}> => \
             {{Held(), Held({field}: {value})}}\n"
        );
        let expected: &[&str] = if repeated {
            &["10 set.duplicate_member"]
        } else {
            &[]
        };
        expect(&source, expected);
    }
    expect(
        concat!(
            "struct Rates { of: set<f64> = {-0.0, 0.0} }\n",
            "const fn a() -> set<Rates with key {.of}> => {Rates(), Rates(of: {0.0,})}\n",
        ),
        &["2 key.unstable", "3 key.unstable", "3 set.duplicate_member"],
    );
}

/// OPS-2, UNIT-13 (#5324): `==` of two struct constants is worked out in a
/// declared type, as that of every other type is: by the fields, at every
/// depth, and by the program's own `compare_` where it declares one.
#[test]
fn an_equality_of_struct_constants_is_worked_out_in_a_type() {
    let shared = concat!(
        "struct In { t: tuple<i64, str> }\n",
        "struct T {\n    x: i64\n    of: In = In(t: (1, \"a\"))\n    y: f64 = 0.0\n}\n",
        "struct F<const b: bool> { z: i64 = 0 }\n",
        "const A: T = T(x: 1)\n",
        "const B: T = T(x: 1, y: -0.0)\n",
        "const C: T = T(x: 2)\n",
        "const N: T = T(x: 1, y: 0.0 / 0.0)\n",
        "const LA: list<T> = [A, C]\n",
        "const LB: list<T> = [B, C]\n",
        "const LC: list<T> = [C, A]\n",
    );
    for (equality, value) in [
        ("A == A", true),
        ("A == B", true),
        ("A == C", false),
        ("A != C", true),
        ("N == N", false),
        ("LA == LB", true),
        ("LA == LC", false),
        ("A == B && A != C", true),
        ("if A == C { false } else { true }", true),
        // #5543: an equality within another is worked out first, on each side.
        ("(A == C) == true", false),
        ("true == (A == C)", false),
        ("(A == C) == (B == C)", true),
    ] {
        let text = |value: bool| {
            format!(
                "{shared}const fn taken(x: F<({equality})>) -> F<{value}> => x\n\
                 struct Has {{ f: F<({equality})> }}\n\
                 const fn field(x: Has) -> F<{value}> => x.f\n\
                 const fn local(x: F<{value}>) -> i64 {{\n    \
                 let y: F<({equality})> = x\n    return y.z\n}}\n"
            )
        };
        expect(&text(value), &[]);
        let checked = module(&text(!value));
        assert_eq!(checked.summary().len(), 3, "{equality}\n{}", checked.report);
    }
    expect(
        concat!(
            "struct M {\n    amount: i64\n    note: str\n}\n",
            "impl const fn compare_(a: M, b: M) -> CmpResult =>\n",
            "    if a.amount == b.amount { .equivalent } else { .less }\n",
            "struct F<const b: bool> { z: i64 = 0 }\n",
            "const A: M = M(amount: 1, note: \"a\")\n",
            "const B: M = M(amount: 1, note: \"b\")\n",
            "const fn same(x: F<(A == B)>) -> F<true> => x\n",
        ),
        &[],
    );
}

/// OPS-14, UNIT-13 (#5324): what the fields that the reader compares do not
/// tell is not guessed. Two constants of an abstract struct can hold two
/// structs, and the type with their comparison is then no other's.
#[test]
fn an_equality_of_abstract_constants_is_not_guessed_in_a_type() {
    let shared = concat!(
        "abstract struct Shape { area: f64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Square : Shape { side: f64 }\n",
        "struct Holds { s: Shape }\n",
        "struct F<const b: bool> { z: i64 = 0 }\n",
        "const R: Shape = Round(area: 1.0, radius: 2.0)\n",
        "const S: Shape = Square(area: 1.0, side: 2.0)\n",
        "const HR: Holds = Holds(s: R)\n",
        "const HS: Holds = Holds(s: S)\n",
    );
    for equality in ["R == S", "HR == HS", "(HR == HS) == true"] {
        expect(
            &format!("{shared}const fn taken(x: F<({equality})>) -> F<true> => x\n"),
            &["11 type.mismatch"],
        );
    }
}

/// TYPE-6, UNIT-13 (#5324): a struct whose field applies it to ever more
/// arguments has no last type to compare. Asking ends, and the program gets
/// its reports.
#[test]
fn an_equality_of_an_endless_struct_ends() {
    let checked = module(concat!(
        "struct Grow<const n: i64> { children: list<atomic<Grow<n + 1>>> }\n",
        "struct F<const b: bool> { z: i64 = 0 }\n",
        "const A: Grow<0> = Grow<0>(children: [])\n",
        "const fn same(x: F<(A == A)>) -> F<true> => x\n",
    ));
    assert!(!checked.summary().is_empty());
}

/// OPS-2, UNIT-13 (#5324): the bound is on how deep the parts nest, and not
/// on how many struct types stand beside one another.
#[test]
fn an_equality_of_a_wide_struct_is_worked_out() {
    let each = |part: &dyn Fn(usize) -> String| (0..80).map(part).collect::<Vec<_>>();
    let fields = each(&|n| format!("    f{n}: Cell<{n}>")).join("\n");
    let values = each(&|n| format!("f{n}: Cell<{n}>(v: {n})")).join(", ");
    expect(
        &format!(
            "struct Cell<const n: i64> {{ v: i64 }}\n\
             struct Wide {{\n{fields}\n}}\n\
             struct F<const b: bool> {{ z: i64 = 0 }}\n\
             const A: Wide = Wide({values})\n\
             const fn same(x: F<(A == A)>) -> F<true> => x\n"
        ),
        &[],
    );
}

/// Two equal struct constants and another one, and a struct with a `bool`
/// argument, for a comparison written in a type argument. Nine lines.
const COMPARED: &str = concat!(
    "struct T { x: i64 }\n",
    "struct F<const b: bool> { z: i64 = 0 }\n",
    "const A: T = T(x: 1)\n",
    "const B: T = T(x: 1)\n",
    "const C: T = T(x: 2)\n",
    "const fn only_true<U>(x: i64) -> i64 requires U == F<true> => x\n",
    "struct Only<U> requires U == F<true> { z: i64 = 0 }\n",
    "publish sent<T>(value: T) requires T == F<true>\n",
    "adaptor every<T> serves sent<T> requires T == F<true> { }\n",
);

/// An operator whose type parameter only the call says, with a candidate for
/// each side, declared on lines 12 and 13 after [`COMPARED`].
const PICKED: &str = concat!(
    "operator pick<U>(x: i64) -> i64\n",
    "impl const fn pick<U>(x: i64) -> i64 requires !(U == F<true>) => x\n",
    "impl const fn pick<U>(x: i64) -> i64 requires U == F<true> => x + 1\n",
);

/// The source line on which `candidate` is declared.
fn line_of(checked: &Checked, candidate: &hgl_analyser::Declaration) -> usize {
    let file = checked.sources.file(candidate.at.file);
    file.line_number(candidate.at.span.start)
}

/// OPS-2, GEN-3, GEN-5 (#5642): the candidate of a call is chosen by the
/// result of a comparison in its type argument.
#[test]
fn an_equality_in_a_calls_type_argument_chooses_the_candidate() {
    let checked = module(&format!(
        "{COMPARED}{PICKED}{}",
        concat!(
            "const fn on_true() -> i64 => pick<F<true>>(1)\n",
            "const fn on_false() -> i64 => pick<F<false>>(1)\n",
            "const fn on_equal() -> i64 => pick<F<(A == B)>>(1)\n",
            "const fn on_other() -> i64 => pick<F<(A == C)>>(1)\n",
        )
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for (function, line) in [
        ("on_true", 13),
        ("on_false", 12),
        ("on_equal", 13),
        ("on_other", 12),
    ] {
        let mut chosen = Vec::new();
        visit_selected(&checked, function, |candidate, _, _| {
            chosen.push(line_of(&checked, candidate));
        });
        assert_eq!(chosen, [line], "{function}");
    }
}

/// GEN-8, GEN-3 (#5642): a type that only the call gives is held to the
/// candidate's `requires`, also in an `instantiate`, and not replaced by it.
#[test]
fn a_type_that_only_the_call_writes_is_the_candidates() {
    let declared = concat!(
        "operator only<U>(x: i64) -> i64\n",
        "impl const fn only<U>(x: i64) -> i64 requires U == F<true> => x\n",
    );
    for (used, held) in [
        ("const fn go() -> i64 => only<F<true>>(1)\n", true),
        ("const fn go() -> i64 => only<F<(A == B)>>(1)\n", true),
        ("const fn go() -> i64 => only<F<false>>(1)\n", false),
        ("const fn go() -> i64 => only<F<(A == C)>>(1)\n", false),
        ("instantiate only<F<(A == B)>>\n", true),
        ("instantiate only<F<(A == C)>>\n", false),
    ] {
        let checked = module(&format!("{COMPARED}{declared}{used}"));
        let codes = found(&checked);
        let refused = codes.len() == 1 && codes[0].ends_with(" operator.no_candidate");
        assert!(
            if held { codes.is_empty() } else { refused },
            "{used}{}",
            checked.report
        );
    }
}

/// OPS-2, UNIT-13, GEN-3 (#5642): a comparison in a type argument is worked
/// out in every place that gives one. One that holds meets the `requires`, and
/// one that does not is refused as `F<false>` is.
#[test]
fn an_equality_in_a_type_argument_is_worked_out_in_every_place() {
    for place in [
        // A call, and a type inside its argument.
        "const fn go() -> i64 => only_true<F<IS>>(4)\n",
        concat!(
            "const fn listed<U>() -> i64 requires U == list<F<true>> => 1\n",
            "const fn go() -> i64 => listed<list<F<IS>>>()\n",
        ),
        // A request for an instance, with a type and with a value.
        "instantiate only_true<F<IS>>\n",
        concat!(
            "const fn flag<const b: bool>() -> i64 requires b == true => 1\n",
            "instantiate flag<IS>\n",
        ),
        // A struct with its arguments, constructed and as a type.
        "const fn go() -> i64 => Only<F<IS>>(z: 1).z\n",
        "const fn go(x: Only<F<IS>>) -> i64 => x.z\n",
        // What an adaptor serves, and an adaptor bound in a test.
        "adaptor one serves sent<F<IS>> { }\n",
        "test bound {\n    bind every<F<IS>>\n}\n",
        // A body that belongs to a test.
        "test called {\n    assert only_true<F<IS>>(4) == 4\n}\n",
    ] {
        let text = |is: &str| format!("{COMPARED}{}", place.replace("IS", is));
        expect(&text("(A == B)"), &[]);
        let literal = found(&module(&text("false")));
        assert!(!literal.is_empty(), "{place}");
        for finding in &literal {
            assert!(finding.ends_with(" requires.unmet"), "{place}: {finding}");
        }
        let compared = module(&text("(A == C)"));
        assert_eq!(found(&compared), literal, "{place}\n{}", compared.report);
        assert!(
            !compared.report.contains("does not work out"),
            "{place}\n{}",
            compared.report
        );
    }
}

/// OPS-2, TYPE-25, GEN-3 (#5642): the records of collection keys and of
/// structs with their arguments hold the result, and not the comparison.
#[test]
fn an_equality_is_worked_out_in_the_records_of_keys_and_structs() {
    let checked = module(&format!(
        "{COMPARED}const fn keyed(x: set<F<(A == B)>>) -> i64 => 1\n"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let module = checked.program.module("m").expect("the module exists");
    let keys = module.key_type_inputs.iter().map(|input| &input.ty);
    let keys: Vec<_> = keys.map(|ty| format!("{ty:?}")).collect();
    let structs = module.struct_applications.iter().map(|(_, used)| &used.ty);
    let structs: Vec<_> = structs.map(|ty| format!("{ty:?}")).collect();
    for records in [keys, structs] {
        assert!(
            records.iter().any(|ty| ty.contains("Bool(true)")),
            "{records:?}"
        );
        assert!(
            !records.iter().any(|ty| ty.contains("Binary(")),
            "{records:?}"
        );
    }
}

/// TST-1, OPS-2 (#5642): a comparison that a test writes is worked out with
/// the `compare_` that the test declares. An `instantiate` belongs to no
/// declaration, and the test's candidate does not change what it asks for.
#[test]
fn an_equality_in_a_type_argument_sees_the_candidates_of_its_place() {
    expect(
        concat!(
            "struct M {\n    amount: i64\n    note: str\n}\n",
            "struct F<const b: bool> { z: i64 = 0 }\n",
            "const A: M = M(amount: 1, note: \"a\")\n",
            "const B: M = M(amount: 1, note: \"b\")\n",
            "const fn only_true<U>(x: i64) -> i64 requires U == F<true> => x\n",
            "instantiate only_true<F<(A != B)>>\n",
            "test t {\n",
            "    impl const fn compare_(a: M, b: M) -> CmpResult =>\n",
            "        if a.amount == b.amount { .equivalent } else { .less }\n",
            "    assert only_true<F<(A == B)>>(4) == 4\n",
            "}\n",
        ),
        &[],
    );
}

/// Checks that `via` selects the candidate on `line` when `go` calls
/// `via<{given}>()`. `declared` precedes `via`, whose return type is `result`.
fn expect_instance_line(declared: &str, via: &str, result: &str, given: &str, line: usize) {
    let checked = module(&format!(
        "{declared}{via}\n\
         const fn go() -> {result} => via<{given}>()\n"
    ));
    assert!(checked.summary().is_empty(), "{given}\n{}", checked.report);
    let mut chosen = Vec::new();
    visit_selected_in_instances(&checked, "via", |candidate, _, _| {
        chosen.push(line_of(&checked, candidate));
    });
    assert_eq!(chosen, [line], "{given}");
}

/// GEN-7, GEN-8d (#5642): a generic body that passes its own type on says
/// nothing of the candidate. Each instance chooses its own.
#[test]
fn a_type_that_a_generic_body_passes_on_chooses_in_each_instance() {
    let declared = format!("{COMPARED}{PICKED}");
    let via = "const fn via<U>() -> i64 requires U in {F<true>, F<false>} => pick<U>(1)";
    for (given, line) in [
        ("F<true>", 13),
        ("F<false>", 12),
        ("F<(A == B)>", 13),
        ("F<(A == C)>", 12),
    ] {
        expect_instance_line(&declared, via, "i64", given, line);
    }
}

/// GEN-6, GEN-8d, GEN-23 (#5642, hgl_spec#754): a type parameter that stands
/// in no parameter and not in the result goes to a candidate by its name. A
/// candidate that declares no type parameter of that name is refused where it
/// is written, for a call and for an `instantiate` alike.
#[test]
fn a_candidate_declares_a_type_parameter_that_only_the_call_says() {
    for (candidate, refused) in [
        ("pick<U>(x: i64) -> i64 requires U == F<true>", false),
        ("pick<U>(x: i64) -> i64", false),
        // Another order, and another type parameter of its own beside it.
        ("pick<K, U>(x: i64) -> i64 requires K == U", false),
        ("pick<V>(x: i64) -> i64 requires V == F<true>", true),
        ("pick(x: i64) -> i64", true),
        ("pick<const U: i64>(x: i64) -> i64", true),
    ] {
        let declared =
            format!("{COMPARED}operator pick<U>(x: i64) -> i64\nimpl const fn {candidate} => x\n");
        let checked = module(&declared);
        let expected: &[&str] = if refused { &["12 impl.parameter"] } else { &[] };
        assert_eq!(found(&checked), expected, "{candidate}\n{}", checked.report);
        if refused {
            assert!(
                checked.report.contains("type parameter `U`"),
                "{}",
                checked.report
            );
            continue;
        }
        for used in [
            "const fn go() -> i64 => pick<F<(A == B)>>(1)\n",
            "instantiate pick<F<(A == B)>>\n",
        ] {
            expect(&format!("{declared}{used}"), &[]);
        }
    }
}

/// GEN-13a, GEN-23 (#5642): a candidate that uses the parameter as a value has
/// no type of that name. It is refused where the operator's is a type, and
/// stands for it where the operator leaves the kind open.
#[test]
fn a_value_parameter_takes_no_type_of_its_name() {
    for (operator, expected) in [
        (
            "operator pick<U>(x: i64) -> i64 requires U in enum\n",
            &["3 impl.parameter"][..],
        ),
        ("operator pick<U>(x: i64) -> i64\n", &[]),
    ] {
        expect(
            &format!(
                "{operator}impl const fn pick<U>(x: i64) -> i64 requires type(U) in {{i64}} => x\n"
            ),
            expected,
        );
    }
}

/// GEN-3c, GEN-8d (#5642, hgl_spec#754): an equality of the operator's
/// `requires` says the type that the call leaves out, and it goes to the
/// candidate by name too, before the candidate's own `requires`.
#[test]
fn an_operators_equality_gives_a_candidate_the_type_by_name() {
    for (candidate, held) in [
        ("g<T>() -> i64", true),
        ("g<T>() -> i64 requires T == i64", true),
        ("g<T>() -> i64 requires T == str", false),
    ] {
        for call in ["g()", "g<i64>()"] {
            let checked = module(&format!(
                "operator g<T>() -> i64 requires T == i64\n\
                 impl const fn {candidate} => 1\n\
                 const fn go() -> i64 => {call}\n"
            ));
            let expected: &[&str] = if held {
                &[]
            } else {
                &["4 operator.no_candidate"]
            };
            assert_eq!(
                found(&checked),
                expected,
                "{candidate}, {call}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-6, GEN-5c (#5642, hgl_spec#754): the name of a type parameter that the
/// match binds is free in a candidate. It stands in a parameter or in the
/// result, or the operator's `requires` ties it to one that does, as the `T`
/// of core's `convert<T, V, O>`.
#[test]
fn a_candidate_names_a_matched_type_parameter_as_it_likes() {
    expect(
        concat!(
            "operator same<T>(x: T) -> i64\n",
            "impl const fn same<Other>(x: Other) -> i64 => 1\n",
            "operator made<R>(x: i64) -> list<R>\n",
            "impl const fn made<Other>(x: i64) -> list<Other> => []\n",
            "operator turned<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
            "impl const fn turned<V>(value: V) -> V => value\n",
            "impl const fn turned(value: str) -> i64 => 3\n",
            "operator leading<L, T>(x: L) -> i64 requires L == list<T>\n",
            "impl const fn leading(x: list<i64>) -> i64 => 1\n",
            "const fn go() -> i64 => same<i64>(1) + turned<i64>(2) + leading([1])\n",
        ),
        &[],
    );
}

/// GEN-6h, GEN-8d (#5642): two candidates that ask for different types of a
/// parameter that only the call says do not tie. Two that take every type do,
/// and so do two that ask for the same one.
#[test]
fn candidates_for_different_written_types_do_not_tie() {
    let declared = |first: &str, second: &str| {
        module(&format!(
            "{COMPARED}operator pick<U>(x: i64) -> i64\n\
             impl const fn pick<U>(x: i64) -> i64{first} => x\n\
             impl const fn pick<U>(x: i64) -> i64{second} => x + 1\n"
        ))
    };
    let apart = declared(" requires U == F<true>", " requires U == F<false>");
    assert!(apart.summary().is_empty(), "{}", apart.report);
    let only_true = " requires U == F<true>";
    for (first, second) in [
        ("", ""),
        (only_true, only_true),
        (" requires U in {i64, str}", " requires U in {str, bool}"),
    ] {
        let tied = declared(first, second);
        assert!(!tied.rejected, "{}", tied.report);
        assert_eq!(
            found(&tied),
            ["12 operator.candidates_tie", "13 operator.candidates_tie"],
            "{first}, {second}\n{}",
            tied.report
        );
    }
}

/// GEN-6h.2, GEN-8d (#5642): the trial calls for a tie take the types that the
/// operator's own `requires` names too, and keep to what it admits.
#[test]
fn a_tie_by_a_written_type_keeps_to_the_operators_requirement() {
    let tie: &[&str] = &["12 operator.candidates_tie", "13 operator.candidates_tie"];
    for (public, first, second, expected) in [
        ("U == F<true>", "!(U == i64)", "!(U == i64)", tie),
        // The one type that both candidates take is not the operator's.
        ("!(U == i64)", "U in {i64, str}", "U in {i64, bool}", &[]),
    ] {
        let checked = module(&format!(
            "{COMPARED}operator pick<U>(x: i64) -> i64 requires {public}\n\
             impl const fn pick<U>(x: i64) -> i64 requires {first} => x\n\
             impl const fn pick<U>(x: i64) -> i64 requires {second} => x + 1\n"
        ));
        assert!(!checked.rejected, "{public}\n{}", checked.report);
        assert_eq!(found(&checked), expected, "{public}\n{}", checked.report);
    }
}

/// GEN-6h.2, GEN-8d (#5642): a type parameter that no condition reads takes
/// none of the bounded trials from one that a condition does read.
#[test]
fn unread_type_parameters_do_not_hide_a_tie() {
    for generics in ["U, A, B, C", "A, B, C, U"] {
        let checked = module(&format!(
            "{COMPARED}operator pick<{generics}>(x: i64) -> i64\n\
             impl const fn pick<{generics}>(x: i64) -> i64 requires U in {{i64, str}} => x\n\
             impl const fn pick<{generics}>(x: i64) -> i64 requires U in {{str, bool}} => x + 1\n"
        ));
        assert!(!checked.rejected, "{generics}\n{}", checked.report);
        assert_eq!(
            found(&checked),
            ["12 operator.candidates_tie", "13 operator.candidates_tie"],
            "{generics}\n{}",
            checked.report
        );
    }
}
/// An operator whose `requires` leaves `U` a choice of two types for each
/// input, with a candidate for each, declared on lines 3 and 4.
const CHOSEN: &str = concat!(
    "operator pick<U, T>(x: T) -> str requires U in {T, list<T>}\n",
    "impl const fn pick<U, T>(x: T) -> str requires U == T => \"one\"\n",
    "impl const fn pick<U, T>(x: T) -> str requires U == list<T> => \"list\"\n",
);

/// The lines of the candidates that the calls in `function` select.
fn lines_chosen(checked: &Checked, function: &str) -> Vec<usize> {
    let mut chosen = Vec::new();
    visit_selected(checked, function, |candidate, _, _| {
        chosen.push(line_of(checked, candidate));
    });
    chosen
}

/// GEN-3c, GEN-8d (#5981): a type parameter that the operator's `requires` ties
/// to an input, but leaves a choice, is the one that the call writes. No
/// candidate's own equality puts another type in its place.
#[test]
fn a_written_type_that_an_input_leaves_open_chooses_the_candidate() {
    let general = concat!(
        "operator pick<U, T>(x: T) -> str requires U in {T, list<T>}\n",
        "impl const fn pick<U, T>(x: T) -> str => \"general\"\n",
        "impl const fn pick<U, T>(x: T) -> str requires U == list<T> => \"list\"\n",
    );
    for (declared, written, line) in [
        (general, "i64", 3),
        (CHOSEN, "i64", 3),
        (CHOSEN, "list<i64>", 4),
    ] {
        let checked = module(&format!(
            "{declared}const fn go() -> str => pick<{written}, i64>(7)\n"
        ));
        assert!(!checked.rejected, "{declared}{written}\n{}", checked.report);
        assert_eq!(lines_chosen(&checked, "go"), [line], "{declared}{written}");
    }
}

/// GEN-7, GEN-8d (#5981): a generic body that passes such a type on chooses in
/// each instance.
#[test]
fn a_type_passed_on_that_an_input_leaves_open_chooses_in_each_instance() {
    let via = "const fn via<V>() -> str requires V in {i64, list<i64>} => pick<V, i64>(7)";
    for (given, line) in [("i64", 3), ("list<i64>", 4)] {
        expect_instance_line(CHOSEN, via, "str", given, line);
    }
}

/// GEN-3c, GEN-8d (#5981): one that an equality of the operator's `requires`
/// settles by an input is of that type in a candidate that declares it, whether
/// the call writes it or not.
#[test]
fn an_equality_with_an_input_gives_a_candidate_the_type_by_name() {
    for call in ["pick<list<i64>, i64>(7)", "pick(7)"] {
        expect(
            &format!(
                "operator pick<U, T>(x: T) -> str requires U == list<T>\n\
                 impl const fn pick<U, T>(x: T) -> str => \"general\"\n\
                 const fn go() -> str => {call}\n"
            ),
            &[],
        );
    }
}

/// GEN-6, GEN-23, TYPE-9, TYPE-14, TYPE-16 (#5981): a candidate declares a
/// type parameter that the operator's `requires` leaves open for an input or
/// through a collapsing form (`T?`, `strip_null(T)`, `atomic<T>`, `delta<T>`),
/// also when the result names the same parameter.
#[test]
fn a_candidate_declares_a_type_parameter_that_an_input_leaves_open() {
    let open: &[&str] = &["3 impl.parameter"];
    for (kind, condition, input, result, expected) in [
        ("const fn", "L == list<T>", "list<i64>", "i64", &[][..]),
        (
            "const fn",
            "L in {list<T>, set<T>}",
            "list<i64>",
            "i64",
            &[],
        ),
        ("const fn", "L == list<T>?", "list<i64>?", "i64", &[]),
        (
            "fn",
            "L == atomic<list<T>?>",
            "atomic<list<i64>?>",
            "i64",
            &[],
        ),
        (
            "const fn",
            "L == delta<list<T>?>",
            "delta<list<i64>?>",
            "i64",
            &[],
        ),
        (
            "const fn",
            "L == delta<tuple<T, T>>",
            "delta<tuple<i64, i64>>",
            "i64",
            &[],
        ),
        ("const fn", "T in {L, list<L>}", "list<i64>", "i64", open),
        ("const fn", "L == T?", "i64?", "i64", open),
        ("const fn", "T? == L", "i64?", "i64", open),
        ("const fn", "L == strip_null(T)", "i64", "i64", open),
        ("const fn", "L == atomic<T>", "i64", "i64", open),
        ("fn", "L == atomic<T?>", "atomic<i64?>", "i64", open),
        ("const fn", "L == delta<T>", "i64", "i64", open),
        ("const fn", "L == delta<T?>", "delta<i64?>", "i64", open),
        ("const fn", "L == T?", "i64?", "L", open),
        ("const fn", "L in {i64, T?}", "i64", "L", open),
        ("const fn", "T in {L, list<L>}", "i64", "L", open),
    ] {
        let (candidate_result, body) = match result {
            "L" => (input, "x"),
            other => (other, "1"),
        };
        expect(
            &format!(
                "operator leading<L, T>(x: L) -> {result} requires {condition}\n\
                 impl {kind} leading(x: {input}) -> {candidate_result} => {body}\n"
            ),
            expected,
        );
    }
    // Fixed prefix, suffix and function result positions still recover `T`
    // beside a pack; a position between two packs does not.
    for (source, expected) in [
        (
            "operator leading<L, T, ...Ts>(x: L, rest: ...Ts) -> i64 requires L == tuple<T, ...Ts>\n\
             impl const fn leading<K, ...Ts>(x: tuple<K, ...Ts>, rest: ...Ts) -> i64 => 1\n",
            &[][..],
        ),
        (
            "operator trailing<L, T, ...Ts>(x: L, rest: ...Ts) -> i64 requires L == tuple<...Ts, T>\n\
             impl const fn trailing<K, ...Ts>(x: tuple<...Ts, K>, rest: ...Ts) -> i64 => 1\n",
            &[],
        ),
        (
            "operator result_of<F, T, ...Ps>(f: F) -> i64 requires F == const fn(...{Ps}) -> T\n\
             impl const fn result_of<K, ...Ps>(f: const fn(...{Ps}) -> K) -> i64 => 1\n",
            &[],
        ),
        (
            "operator first_of<F, T, ...Ps>(f: F) -> i64 requires F == const fn(T, ...{Ps}) -> i64\n\
             impl const fn first_of<K, ...Ps>(f: const fn(K, ...{Ps}) -> i64) -> i64 => 1\n",
            &[],
        ),
        (
            "operator middle<L, T, ...As, ...Bs>(x: L) -> i64 requires L == tuple<...As, T, ...Bs>\n\
             impl const fn middle<K, ...As, ...Bs>(x: tuple<...As, K, ...Bs>) -> i64 => 1\n",
            open,
        ),
    ] {
        expect(source, expected);
    }
    // Deeply nested packless tuples scan each item once even when the target
    // parameter is absent from the type (32 levels would otherwise be 2^32).
    let deep = |leaf: &str| (0..32).fold(leaf.to_string(), |inner, _| format!("tuple<{inner}>"));
    let deep_t = deep("T");
    let deep_i64 = deep("i64");
    for (generics, expected) in [("<L, T>", &[][..]), ("<L, T, U>", open)] {
        let source = format!(
            "operator deep{generics}(x: L) -> i64 requires L == {deep_t}\n\
             impl const fn deep(x: {deep_i64}) -> i64 => 1\n"
        );
        let (send, receive) = std::sync::mpsc::channel();
        let text = source.clone();
        std::thread::spawn(move || send.send(found(&module(&text))));
        let got = receive
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap_or_else(|stopped| panic!("{stopped}: {source}"));
        assert_eq!(got, expected, "{source}");
    }
    // Returning `L` does not excuse ignoring a written `T` when `L = i64`
    // chooses an alternative of `L in {i64, list<T>}` that leaves `T` open.
    for (written, expected) in [
        ("i64, bool", &["4 operator.no_candidate"][..]),
        ("i64, str", &[]),
    ] {
        expect(
            &format!(
                "operator leading<L, T>(x: L) -> L requires L in {{i64, list<T>}}\n\
                 impl const fn leading<T>(x: i64) -> i64 requires T == str => x\n\
                 const fn go() -> i64 => leading<{written}>(1)\n"
            ),
            expected,
        );
    }
}

/// Checks candidate tie warnings for an operator with two candidates built
/// from `template` by filling each `(first, second)` guard pair.
fn check_tie_cases(template: impl Fn(&str, &str) -> String, cases: &[(&str, &str, bool)]) {
    let tie: &[&str] = &["3 operator.candidates_tie", "4 operator.candidates_tie"];
    for &(first, second, ties) in cases {
        let checked = module(&template(first, second));
        assert!(!checked.rejected, "{first}, {second}\n{}", checked.report);
        assert_eq!(
            found(&checked),
            if ties { tie } else { &[] },
            "{first}, {second}\n{}",
            checked.report
        );
    }
}

/// GEN-6h.2, GEN-8d, TYPE-14 (#5981): `L == T?` leaves `T` open between `i64`
/// and `i64?` for `L = i64?`, so written types select the candidate and tie
/// trials check `T`.
#[test]
fn a_collapsing_nullable_equality_leaves_its_parameter_to_the_call() {
    let declared = concat!(
        "operator leading<L, T>(x: L) -> i64 requires L == T?\n",
        "impl const fn leading<T>(x: i64?) -> i64 requires T == i64 => 1\n",
        "impl const fn leading<T>(x: i64?) -> i64 requires T == i64? => 2\n",
    );
    for (written, line) in [("i64", 3), ("i64?", 4)] {
        let checked = module(&format!(
            "{declared}const fn go() -> i64 => leading<i64?, {written}>(null)\n"
        ));
        assert!(
            checked.summary().is_empty(),
            "{written}\n{}",
            checked.report
        );
        assert_eq!(lines_chosen(&checked, "go"), [line], "{written}");
    }
    check_tie_cases(
        |first, second| {
            format!(
                "operator leading<L, T>(x: L) -> i64 requires L == T?\n\
                 impl const fn leading<T>(x: i64?) -> i64{first} => 1\n\
                 impl const fn leading<T>(x: i64?) -> i64{second} => 2\n"
            )
        },
        &[
            (" requires T == i64", " requires T == i64?", false),
            (" requires T == i64", " requires T == i64", true),
            ("", "", true),
        ],
    );
}

/// GEN-6h.2, GEN-8d (#5981): when two admitting alternatives of a membership
/// recover different types for `T` (even when `L` is also the result), tie
/// trials still try the written bindings for `T`.
#[test]
fn disagreeing_alternatives_in_a_result_membership_still_witness_a_tie() {
    check_tie_cases(
        |first, second| {
            format!(
                "operator pick<L, T>(x: L) -> L requires L in {{tuple<T, i64>, tuple<str, T>}}\n\
                 impl const fn pick<T>(x: tuple<str, i64>) -> tuple<str, i64>{first} => x\n\
                 impl const fn pick<T>(x: tuple<str, i64>) -> tuple<str, i64>{second} => x\n"
            )
        },
        &[
            ("", "", true),
            (" requires T == str", " requires T == str", true),
            (" requires T == str", " requires T == i64", false),
        ],
    );
}

/// GEN-6h.2, GEN-8d (#5981): the trial calls for a tie write the types that the
/// operator's `requires` makes of the input.
#[test]
fn candidates_for_one_type_made_of_an_input_tie() {
    check_tie_cases(
        |first, second| {
            format!(
                "operator pick<U, T>(x: T) -> i64 requires U in {{T, list<T>}}\n\
                 impl const fn pick<U, T>(x: T) -> i64 requires {first} => 1\n\
                 impl const fn pick<U, T>(x: T) -> i64 requires {second} => 2\n"
            )
        },
        &[
            ("U == list<T>", "U == list<T>", true),
            ("U == T", "U == list<T>", false),
        ],
    );
}

/// Functions that the constant reader does not follow: a loop, and a generic
/// function whose operator each instance selects.
const COMPUTED: &str = concat!(
    "const fn up_to(n: i64) -> i64 {\n",
    "    var total = 0\n",
    "    for i in 0..<n { total += i }\n",
    "    return total\n",
    "}\n",
    "const fn twice_any<T>(x: T) -> T requires T in {i64, f64} => x + x\n",
    "struct Box<const W: i64> { value: i64 }\n",
);

/// UNIT-13, TYPE-3 (#4749): "Two compile-time constants are one where those
/// values are the same, however each is written": by an operator, a function of
/// core's, a loop, a generic function or a constant computed from one of them.
/// The order of the declarations says nothing (UNIT-6).
#[test]
fn a_constant_that_only_its_typed_expression_tells_is_its_value() {
    let constants = [
        "const A: i64 = 2 + 2\n",
        "const B: i64 = twice_any(2)\n",
        "const C: i64 = up_to(4)\n",
        "const D: i64 = len([1, 2, 3, 4])\n",
        "const E: i64 = D + 1\n",
        "const F: i64 = up_to(E)\n",
    ];
    let uses = concat!(
        "const fn a() -> Box<4> => Box<A>(value: 1)\n",
        "const fn b() -> Box<4> => Box<B>(value: 1)\n",
        "const fn c() -> Box<6> => Box<C>(value: 1)\n",
        "const fn d() -> Box<4> => Box<D>(value: 1)\n",
        "const fn e() -> Box<5> => Box<E>(value: 1)\n",
        "const fn f(x: Box<F>, y: list<i64, D>) -> tuple<Box<10>, list<i64, 4>> => (x, y)\n",
    );
    let forward = constants.concat();
    let backward: String = constants.iter().rev().copied().collect();
    // GEN-5: the brackets of `D` also fit a set, which is a warning at each.
    for (text, warned) in [
        (format!("{COMPUTED}{forward}{uses}"), 12),
        (format!("{uses}{backward}{COMPUTED}"), 10),
    ] {
        expect(&text, &[&format!("{warned} operator.sequence_reading")]);
    }
    // And is no other.
    expect(
        &format!(
            "{COMPUTED}{forward}const fn c() -> Box<7> => Box<C>(value: 1)\n\
             const fn d() -> Box<5> => Box<D>(value: 1)\n"
        ),
        &[
            "12 operator.sequence_reading",
            "15 type.mismatch",
            "16 type.mismatch",
        ],
    );
}

/// UNIT-13: the value is one inside a composite too.
#[test]
fn a_computed_part_of_a_composite_is_its_value() {
    expect(
        &format!(
            "{COMPUTED}{}",
            concat!(
                "const fn totals(n: i64) -> list<i64> => [up_to(n), up_to(n + 1)]\n",
                "const LISTED: list<i64> = totals(3)\n",
                "const PAIR: tuple<i64, str> = (up_to(4), \"a\")\n",
                "struct L<const X: list<i64>> { value: i64 }\n",
                "struct P<const X: tuple<i64, str>> { value: i64 }\n",
                "const fn listed(x: L<LISTED>) -> L<[3, 6]> => x\n",
                "const fn pair(x: P<PAIR>) -> P<(6, \"a\")> => x\n",
            )
        ),
        &[],
    );
}

/// GEN-2, GEN-13 (#4749): an instance made for a computed constant and one made
/// for its value are one instance.
#[test]
fn a_computed_constant_and_its_value_make_one_instance() {
    let checked = module(&format!(
        "{COMPUTED}{}",
        concat!(
            "const C: i64 = up_to(4)\n",
            "const D: i64 = len([1, 2, 3, 4])\n",
            "const fn width<const N: i64>() -> i64 => N\n",
            "const fn sum() -> i64 => width<D>() + width<4>() + width<C>() + width<6>()\n",
        )
    ));
    assert_eq!(
        found(&checked),
        ["10 operator.sequence_reading"],
        "{}",
        checked.report
    );
    common::monomorphise(&checked.program);
    let unit = (checked.program.modules.iter())
        .position(|unit| unit.path == "m")
        .expect("the module exists");
    let width = (checked.program.modules[unit].declarations.iter())
        .position(|declaration| declaration.name == "width")
        .expect("the function exists");
    let instances = checked.program.instances();
    assert_eq!(instances.of_declaration((unit, width)).len(), 2);
}

/// UNIT-13, GEN-13 (#4749): a constant whose value takes more steps than a read
/// may keeps its name: it is itself and no other, and the report says so only
/// where the two types differ at that constant, never for an omitted offset
/// (LEX-12) or an unrelated structural mismatch.
#[test]
fn a_constant_past_the_bounds_of_a_read_keeps_its_name() {
    let text = format!(
        "{COMPUTED}{}",
        concat!(
            "const LONG: i64 = up_to(100_000)\n",
            "const fn same() -> Box<LONG> => Box<LONG>(value: 1)\n",
            "const fn other() -> Box<4> => Box<LONG>(value: 1)\n",
        )
    );
    expect(&text, &["11 type.mismatch"]);
    let checked = module(&text);
    assert!(
        (checked.report).contains("does not work out the value of `LONG`"),
        "{}",
        checked.report
    );

    // Unrelated structural mismatches and LEX-12 omitted-offset constants
    // must not carry the unvalued-constant note.
    let unrelated = module(&format!(
        "{COMPUTED}{}",
        concat!(
            "const LONG: i64 = up_to(100_000)\n",
            "const fn wrong_kind(x: Box<LONG>) -> str => x\n",
            "const fn wrong_second(x: tuple<Box<LONG>, str>) -> tuple<Box<LONG>, i64> => x\n",
            "const fn wrong_both(x: tuple<Box<LONG>, str>) -> tuple<Box<4>, i64> => x\n",
        )
    ));
    assert_eq!(
        found(&unrelated),
        ["10 type.mismatch", "11 type.mismatch", "12 type.mismatch"],
        "{}",
        unrelated.report
    );
    assert!(
        !(unrelated.report).contains("does not work out the value of `LONG`"),
        "{}",
        unrelated.report
    );

    let offset = module(concat!(
        "const Z: i64 = @2026-09-03T09:30[Europe/London].hour\n",
        "struct Box<const W: i64> { value: i64 }\n",
        "const fn other(x: Box<Z>) -> Box<9> => x\n",
    ));
    assert_eq!(found(&offset), ["4 type.mismatch"], "{}", offset.report);
    assert!(
        !(offset.report).contains("does not work out the value of `Z`"),
        "{}",
        offset.report
    );
}

/// UNIT-13, NUM-5, GEN-3 (#4749): a NaN or signed zero computed by a loop keeps
/// its canonical float identity: all NaNs are one type and one instance while
/// `==` is false; `-0.0` and `0.0` are two types while `==` is true.
#[test]
fn a_computed_nan_and_signed_zero_keep_constant_identity() {
    let shared = concat!(
        "struct Scaled<const k: f64> { value: f64 }\n",
        "struct Flag<const X: bool> { v: i64 }\n",
        "const fn make_nan() -> f64 {\n",
        "    var x = 0.0\n",
        "    for i in 0..<1 { x = 0.0 / 0.0 }\n",
        "    return x\n",
        "}\n",
        "const fn neg_zero() -> f64 {\n",
        "    var x = 0.0\n",
        "    for i in 0..<1 { x = -x }\n",
        "    return x\n",
        "}\n",
        "const NAN: f64 = make_nan()\n",
        "const NEG_ZERO: f64 = neg_zero()\n",
        "const fn reciprocal<const k: f64>() -> f64 => 1.0 / k\n",
    );
    let ok = format!(
        "{shared}{}",
        concat!(
            "const fn same_nan(x: Scaled<NAN>) -> Scaled<0.0 / 0.0> => x\n",
            "const fn zero_eq(x: Flag<(NEG_ZERO == 0.0)>) -> Flag<true> => x\n",
            "const fn nan_neq(x: Flag<(NAN == NAN)>) -> Flag<false> => x\n",
            "const fn both() -> f64 => reciprocal<NAN>() + reciprocal<0.0 / 0.0>()\n",
        )
    );
    let checked = module(&ok);
    assert!(found(&checked).is_empty(), "{}", checked.report);
    common::monomorphise(&checked.program);
    let unit = (checked.program.modules.iter())
        .position(|unit| unit.path == "m")
        .expect("the module exists");
    let reciprocal = (checked.program.modules[unit].declarations.iter())
        .position(|declaration| declaration.name == "reciprocal")
        .expect("the function exists");
    assert_eq!(
        checked
            .program
            .instances()
            .of_declaration((unit, reciprocal))
            .len(),
        1
    );

    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn wrong_zero(x: Scaled<NEG_ZERO>) -> Scaled<0.0> => x\n",
                "const fn wrong_nan_eq(x: Flag<(NAN == NAN)>) -> Flag<true> => x\n",
            )
        ),
        &["17 type.mismatch", "18 type.mismatch"],
    );
}

/// EXPR-9, UNIT-13 (#4749): a set or dictionary built from locals inside a
/// called function merges duplicates (keeping the last dictionary value), while
/// a literal with duplicate written constants is withheld, `set<str>` included.
#[test]
fn a_computed_set_or_dict_merges_locals_and_withholds_written_duplicates() {
    let shared = concat!(
        "const fn id<T>(x: T) -> T => x\n",
        "const fn make_set<T>(a: T, b: T) -> set<T> => {a, b}\n",
        "const fn make_dict<K, V>(k1: K, v1: V, k2: K, v2: V) -> dict<K, V> => {k1: v1, k2: v2}\n",
        "struct SInt<const S: set<i64>> { v: i64 }\n",
        "struct SStr<const S: set<str>> { v: i64 }\n",
        "struct DInt<const D: dict<i64, str>> { v: i64 }\n",
        "struct DStr<const D: dict<str, i64>> { v: i64 }\n",
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const S_INT: set<i64> = make_set(1, 1)\n",
                "const S_STR: set<str> = make_set(\"a\", \"a\")\n",
                "const D_INT: dict<i64, str> = make_dict(1, \"x\", 1, \"y\")\n",
                "const fn s_int(x: SInt<S_INT>) -> SInt<{1,}> => x\n",
                "const fn s_str(x: SStr<S_STR>) -> SStr<{\"a\",}> => x\n",
                "const fn d_int(x: DInt<D_INT>) -> DInt<{1: \"y\"}> => x\n",
            )
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const BAD_STR: set<str> = {id(\"a\"), \"a\"}\n",
                "const BAD_INT: set<i64> = {id(1), 1}\n",
                "const BAD_DICT: dict<str, i64> = {id(\"a\"): 1, \"a\": 2}\n",
                "const fn bad_str(x: SStr<BAD_STR>) -> SStr<{\"a\",}> => x\n",
                "const fn bad_int(x: SInt<BAD_INT>) -> SInt<{1,}> => x\n",
                "const fn bad_dict(x: DStr<BAD_DICT>) -> DStr<{\"a\": 2}> => x\n",
            )
        ),
        &["12 type.mismatch", "13 type.mismatch", "14 type.mismatch"],
    );
}

/// UNIT-13, FN-14, TST-1 (#4749): a module constant read inside a closure is
/// typed and checked on demand, and a non-generic helper called in a test
/// demands its test-only operator candidate.
#[test]
fn a_constant_read_in_a_closure_and_test_only_candidate_are_demanded() {
    expect(
        &format!(
            "{COMPUTED}{}",
            concat!(
                "const BASE: i64 = up_to(4)\n",
                "const CLOSED: i64 = (fn() => BASE)()\n",
                "const fn closed(x: Box<CLOSED>) -> Box<6> => x\n",
            )
        ),
        &[],
    );
    expect(
        &format!(
            "{COMPUTED}{}",
            concat!(
                "const BAD: i64 = \"nope\"\n",
                "const CLOSED: i64 = (fn() => BAD)()\n",
                "const fn closed(x: Box<CLOSED>) -> Box<0> => x\n",
            )
        ),
        &["9 type.mismatch", "11 type.mismatch"],
    );
    expect(
        concat!(
            "abstract struct Base { n: i64 }\n",
            "struct Tag : Base {}\n",
            "operator score<T>(t: T) -> i64\n",
            "impl const fn score(t: Base) -> i64 => t.n + 1\n",
            "const fn helper(t: Tag) -> i64 => score(t)\n",
            "fn outside(offset: i64) -> list<i64, 2> => [for i in 0..<helper(Tag(n: 1)): offset + i]\n",
            "test t {\n",
            "    impl const fn score(t: Tag) -> i64 => t.n + 3\n",
            "    let xs: list<i64, 4> = [for i in 0..<helper(Tag(n: 1)): i]\n",
            "    assert xs[3] == 3\n",
            "}\n",
        ),
        &[],
    );
}

/// UNIT-13 (#4749): a composite constant whose element is an own operator or a
/// configured operator (typed as `Unevaluated` by the source reader) is still
/// discovered and evaluated on demand.
#[test]
fn a_composite_constant_with_own_or_configured_operator_is_evaluated() {
    expect(
        concat!(
            "struct S { n: i64 }\n",
            "const A: S = S(n: 1)\n",
            "const B: S = S(n: 3)\n",
            "impl const fn add_(lhs: S, rhs: S) -> i64 => lhs.n + rhs.n\n",
            "const LISTED: list<i64> = [A + B, 1]\n",
            "const PAIR: tuple<f64, i64> = (1.0 /{zero: .nan} 0.0, 1)\n",
            "struct L<const X: list<i64>> { v: i64 }\n",
            "struct P<const X: tuple<f64, i64>> { v: i64 }\n",
            "const fn listed(x: L<LISTED>) -> L<[4, 1]> => x\n",
            "const fn pair(x: P<PAIR>) -> P<(0.0 / 0.0, 1)> => x\n",
        ),
        &[],
    );
}

/// An operator whose membership names `U` in one alternative alone (#5940).
const MEMBER: &str = "operator pick<U, T>(x: T) -> i64 requires T in {i64, list<U>}\n";

/// GEN-3c, GEN-8d (#5940): an alternative that does not name `U` says nothing
/// of it. The type that the caller writes then goes to the candidate, whose
/// `requires` is held to it, whether `T` is written or an argument gives it.
#[test]
fn an_alternative_without_the_name_leaves_it_to_the_caller() {
    for (used, held) in [
        ("const fn go() -> i64 => pick<bool, i64>(1)\n", false),
        ("const fn go() -> i64 => pick<bool>(1)\n", false),
        ("instantiate pick<bool, i64>\n", false),
        ("const fn go() -> i64 => pick<str, i64>(1)\n", true),
        ("const fn go() -> i64 => pick<str>(1)\n", true),
        ("instantiate pick<str, i64>\n", true),
    ] {
        let checked = module(&format!(
            "{MEMBER}impl const fn pick<U>(x: i64) -> i64 requires U == str => 7\n{used}"
        ));
        let expected: &[&str] = if held {
            &[]
        } else {
            &["4 operator.no_candidate"]
        };
        assert_eq!(found(&checked), expected, "{used}\n{}", checked.report);
    }
}

/// GEN-6, GEN-8d (#5940): an alternative that names `U` binds it through the
/// argument, and the candidate's name for it is free. So is a name that stands
/// in a parameter of the candidate.
#[test]
fn an_alternative_with_the_name_binds_it_through_the_argument() {
    for (candidate, arguments, value) in [
        ("pick<U>(x: list<U>)", "bool, list<bool>", "[true]"),
        ("pick<K>(x: list<K>)", "bool, list<bool>", "[true]"),
        ("pick<U>(x: U)", "bool, i64", "1"),
    ] {
        for used in [
            format!("const fn go() -> i64 => pick<{arguments}>({value})\n"),
            format!("instantiate pick<{arguments}>\n"),
        ] {
            expect(
                &format!("{MEMBER}impl const fn {candidate} -> i64 => 1\n{used}"),
                &[],
            );
        }
    }
}

/// GEN-6h, GEN-8d (#5940): the trial calls for a tie write a type for a name
/// that the admitting alternative leaves open.
#[test]
fn a_tie_takes_the_name_that_an_alternative_leaves_open() {
    for (second, expected) in [
        ("bool", &[][..]),
        (
            "str",
            &["3 operator.candidates_tie", "4 operator.candidates_tie"][..],
        ),
    ] {
        let checked = module(&format!(
            "{MEMBER}\
             impl const fn pick<U>(x: i64) -> i64 requires U == str => x\n\
             impl const fn pick<U>(x: i64) -> i64 requires U == {second} => x + 1\n"
        ));
        assert!(!checked.rejected, "{second}\n{}", checked.report);
        assert_eq!(found(&checked), expected, "{second}\n{}", checked.report);
    }
}

/// GEN-6h, GEN-8d (#5940): with `T in {i64, U}`, an `i64` leaves `U` to the
/// caller, whatever the caller writes. The trial calls for a tie write it too,
/// and a generic body that passes its own type on selects in each instance.
#[test]
fn an_alternative_that_is_the_name_itself_leaves_it_to_the_caller() {
    let declared = |second: &str| {
        format!(
            "operator pick<U, T>(x: T) -> i64 requires T in {{i64, U}}\n\
             impl const fn pick<U>(x: i64) -> i64 requires U == str => x\n\
             impl const fn pick<U>(x: i64) -> i64 requires U == {second} => x + 1\n"
        )
    };
    expect(&declared("bool"), &[]);
    expect(
        &declared("str"),
        &["3 operator.candidates_tie", "4 operator.candidates_tie"],
    );
    let via = "const fn via<W>() -> i64 requires W in {str, bool} => pick<W>(1)";
    for (given, line) in [("str", 3), ("bool", 4)] {
        expect_instance_line(&declared("bool"), via, "i64", given, line);
    }
    expect(
        &format!("{}const fn go() -> i64 => pick<f64>(1)\n", declared("bool")),
        &["5 operator.no_candidate"],
    );
}

/// GEN-6, GEN-6h, GEN-8d (#5940): an input that a trial call leaves out has the
/// type of the candidate's default, which says whether the name is left open.
#[test]
fn a_tie_reads_the_type_of_a_default_that_the_call_leaves_out() {
    let tie: &[&str] = &["3 operator.candidates_tie", "4 operator.candidates_tie"];
    for (first, second, expected) in [
        (
            "pick<U>(x: i64 = 1) -> i64 requires U == str",
            "pick<U>(x: i64 = 1) -> i64 requires U == bool",
            &[][..],
        ),
        (
            "pick<U>(x: i64 = 1) -> i64 requires U == str",
            "pick<U>(x: i64 = 1) -> i64 requires U == str",
            tie,
        ),
        // `U` is open for the first and `bool` for the second: `pick<bool>()`.
        (
            "pick(x: i64 = 1) -> i64",
            "pick(x: list<bool> = [true]) -> i64",
            tie,
        ),
        // The first takes no `bool`, which the second needs.
        (
            "pick<U>(x: i64 = 1) -> i64 requires U == str",
            "pick(x: list<bool> = [true]) -> i64",
            &[],
        ),
    ] {
        let checked = module(&format!(
            "{MEMBER}impl const fn {first} => 1\nimpl const fn {second} => 2\n"
        ));
        assert!(!checked.rejected, "{first}, {second}\n{}", checked.report);
        assert_eq!(
            found(&checked),
            expected,
            "{first}, {second}\n{}",
            checked.report
        );
    }
}

/// GEN-6h.2, GEN-8d (#5940): the call that tells the types of the defaults
/// counts toward the 64 lists of a witness. Three parameters that a condition
/// reads fill the limit, and the search asserts that it keeps to it.
#[test]
fn a_tie_search_with_a_default_keeps_to_its_limit() {
    expect(
        concat!(
            "operator pick<A, B, C>(x: i64) -> i64\n",
            "impl const fn pick<A, B, C>(x: i64 = 1) -> i64 \
             requires A == str && B == str && C == str => 1\n",
            "impl const fn pick<A, B, C>(x: i64 = 1) -> i64 \
             requires A == str && B == str && C == bool => 2\n",
        ),
        &[],
    );
}
