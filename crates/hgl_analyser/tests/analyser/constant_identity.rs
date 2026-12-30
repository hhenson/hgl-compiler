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

/// TYPE-14, EXPR-6: the two calls may both be absent. Their payload
/// types cannot settle the comparison before the calls run.
#[test]
fn lifted_calls_have_unresolved_presence() {
    let checked = module(concat!(
        "struct Flag<const X: bool> { v: i64 }\n",
        "const fn number() -> i64? => null\n",
        "const fn text_value() -> str? => null\n",
        "const I: i64? = number()\n",
        "const S: str? = text_value()\n",
        "const A: any? = I\n",
        "const B: any? = S\n",
        "const fn probe(x: Flag<(A == B)>) -> i64 => x.v\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(argument_keys(&checked, "probe"), [None]);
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

/// GEN-5k, UNIT-13: canonical types and instance arguments use the same
/// declaration for a call inside either kind of aggregate.
#[test]
fn nested_boxes_keep_declared_keys() {
    let checked = module(concat!(
        "const fn make_optional() -> i64? => 7\n",
        "const CALLED: i64? = make_optional()\n",
        "struct Batch<const XS: list<any>> { v: i64 }\n",
        "struct Pair<const XS: tuple<any, any>> { v: i64 }\n",
        "const fn probe(x: Batch<[CALLED]>, y: Pair<(CALLED, 1)>) -> i64 => x.v + y.v\n",
    ));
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
    assert_eq!(signature.parameters.len(), 2);
    for parameter in &signature.parameters {
        let key = hgl_analyser::canonical::canonical(&checked.program, &parameter.ty).unwrap();
        assert!(key.contains("any<i64?>(m::CALLED)"), "{key}");
    }
}

/// TYPE-8, GEN-2, GEN-5k: lifting a known box preserves the declaration
/// key. A required read in a parameter pattern still admits inference.
#[test]
fn present_boxes_survive_optional_round_trips() {
    expect(
        concat!(
            "struct Tag<const N: any> { v: i64 }\n",
            "const fn make_box() -> any => 3\n",
            "const fn missing() -> i64? => null\n",
            "const BOX: any = make_box()\n",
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
            "const fn numbers() -> list<i64> => [3]\n",
            "const fn make_record() -> Record => Record(n: 3)\n",
            "const NS: list<i64> = numbers()\n",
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
            "const fn items() -> list<any> => [1]\n",
            "const H: Holder = holder()\n",
            "const XS: list<any> = items()\n",
            "const VIA: list<any?> = [H.v, XS[0]]\n",
            "const fn from_field(x: Tag<VIA[0]>) -> Tag<H.v> => x\n",
            "const fn from_entry(x: Tag<VIA[1]>) -> Tag<XS[0]> => x\n",
        ),
        &[],
    );
}
