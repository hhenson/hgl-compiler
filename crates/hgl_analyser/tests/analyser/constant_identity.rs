//! The analyser against UNIT-13's rule of when two compile-time
//! constants are the same, sentence by sentence, and the rules that
//! point at it: EXPR-5, TYPE-3, GEN-1, GEN-3, GEN-13 and its worked
//! fragment, UNIT-9 and CTRL-6, and TYPE-16's proposed sentence on a
//! delta's keys.
//!
//! A finding is written `line code`: the line of `m.hgl`, counted from
//! the `module` line, and the catalogued code.

use crate::common;

use common::{Checked, check};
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

/// TYPE-8, GEN-8: two boxes whose contained types are not known are not equal
/// for having equal contents: typed nulls that two choices swap, and nulls
/// in a list of boxes. One parameter is one box, whatever it holds.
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
             const fn entries() -> bool => take<(XS[0] == XS[1])>()\n\
             const fn itself<const N: any>(x: Flag<(N == N)>) -> Flag<(N == N)> => x\n"
        ),
        &[
            "33 generic.argument_constant",
            "34 generic.argument_constant",
        ],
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
            "const fn s() -> delta<set<f64>> => delta<set<f64>>(added: [0.0], removed: [-0.0])\n",
            "const fn d() -> delta<dict<f64, i64>> => delta<dict<f64, i64>>(updated: [-0.0: 1], removed: [0.0])\n",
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
        "const fn n() -> delta<set<f64>> => delta<set<f64>>(added: [0.0 / 0.0], removed: [0.0 / 0.0])\n",
        &["2 key.unstable", "2 key.unstable"],
    );
}
