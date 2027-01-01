//! The analyser against what a compile-time constant is. UNIT-13: "A
//! compile-time constant (GEN-8), a literal or a constant among them, is
//! one value of the type its place gives it (EXPR-5) ... Two
//! compile-time constants are one where those values are the same,
//! however each is written" (and CTRL-6, TYPE-2, TYPE-7, TYPE-17). Each
//! line of the two tables of hhenson/hgl-compiler#211, which found where
//! the compiler did not, is here twice: the program that must be
//! rejected, and the one beside it that must not.
//!
//! A finding is written `line code`: the line of `m.hgl`, counted from
//! the `module` line, and the catalogued code.

use crate::common;

use common::{Checked, check};
use hgl_analyser::hir::{Callee, Expr, ExprKind, Stmt, Value, walk_statements};
use hgl_analyser::{Argument, ConstantValue, Detail, Type};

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
    assert_eq!(found(&checked), findings, "{}\n{text}", checked.report);
}

/// [`expect`] of `text`, which gives brackets to `len`: the warning that a set
/// fits too is left out (GEN-5).
fn expect_of_lengths(text: &str, findings: &[&str]) {
    let checked = module(text);
    let mut given = found(&checked);
    given.retain(|finding| !finding.ends_with(" operator.sequence_reading"));
    assert_eq!(given, findings, "{}\n{text}", checked.report);
}

/// [`expect`] of `text`, whose list has its size on `line`: `body`, what the
/// function that gives the size is rejected for, and then that size.
fn expect_size_rejected(text: &str, body: &[&str], line: usize) {
    let size = format!("{line} list.size");
    let findings: Vec<&str> = body.iter().copied().chain([size.as_str()]).collect();
    expect(text, &findings);
}

/// The declarations the cases below share: line 2 to line 15.
const SHARED: &str = concat!(
    "enum Mode { fast, slow }\n",
    "enum Shade { slow, dark }\n",
    "const ONE: i64 = 1\n",
    "const ZERO: i64 = 0\n",
    "const HALF: f64 = 0.5\n",
    "struct Tagged<const t: Mode> { v: i64 }\n",
    "struct IBox<const X: i64> { v: i64 }\n",
    "struct FBox<const X: f64> { v: i64 }\n",
    "struct SBox<const X: str> { v: i64 }\n",
    "struct DBox<const X: duration> { v: i64 }\n",
    "struct TBox<const X: tenor> { v: i64 }\n",
    "const fn real<const scale: f64>(value: i64) -> i64 requires scale == 1.0 => value\n",
    "const fn moded<const mode: Mode>(value: i64) -> i64 requires mode == Mode.fast => value\n",
    "const fn mk<const mode: Mode>() -> Tagged<mode> => Tagged<mode>(v: 1)\n",
);

/// The shared declarations, then `case` from line 16.
fn with_shared(case: &str) -> String {
    format!("{SHARED}{case}")
}

/// Issue 211, "Wrongly accepted", first line. GEN-8: a generic value
/// argument is a compile-time constant, and TYPE-3: "Generic
/// applications are invariant by origin and complete canonical
/// arguments": two applications whose constants differ in value are two
/// types, and a constant of another type than its parameter's is none of
/// its values (EXPR-5, `type.mismatch`).
#[test]
fn a_generic_value_argument_is_compared_by_its_value() {
    expect(
        &with_shared(concat!(
            "const fn a(t: Tagged<.slow>) -> Tagged<.fast> => t\n",
            "const fn b(t: FBox<2.0>) -> FBox<1.0> => t\n",
            "const fn c(t: IBox<\"a\">) -> IBox<2> => t\n",
            "const fn d(t: Tagged<Shade.slow>) -> i64 => 1\n",
        )),
        &[
            "16 type.mismatch",
            "17 type.mismatch",
            "18 type.mismatch",
            "19 type.mismatch",
        ],
    );
    expect(
        &with_shared(concat!(
            "const fn a(t: Tagged<.slow>) -> Tagged<Mode.slow> => t\n",
            "const fn b(t: FBox<1.00>) -> FBox<1.0> => t\n",
            "const fn c(t: IBox<0x2>) -> IBox<2> => t\n",
            "const fn d(t: Tagged<(Mode.slow)>) -> Tagged<Mode(1)> => t\n",
        )),
        &[],
    );
}

/// Issue 211: "A value in parentheses is not read". EXPR-1:
/// "Parentheses select grouping". GEN-3: a call "whose `requires` does
/// not hold with the generic arguments the call resolves is rejected".
#[test]
fn a_value_in_parentheses_is_the_value() {
    let shared = concat!(
        "struct Box<const X: f64> { v: i64 }\n",
        "const fn real<const X: f64>(given: Box<X>) -> i64 requires X == 1.0 => 1\n",
    );
    expect(
        &format!("{shared}const fn r(given: Box<(2.0)>) -> i64 => real(given)\n"),
        &["4 requires.unmet"],
    );
    expect(
        &format!("{shared}const fn r(given: Box<(1.0)>) -> i64 => real(given)\n"),
        &[],
    );
}

/// Issue 211: "An enum member written with its enum". TYPE-7: an enum
/// member is one however it is written; GEN-6: "A call admits the
/// candidate only where that holds for the parameter's value".
#[test]
fn a_member_written_with_its_enum_is_that_member() {
    expect(
        &with_shared("const fn a() -> i64 => moded<.slow>(1)\n"),
        &["16 requires.unmet"],
    );
    expect(
        &with_shared("const fn a() -> i64 => moded<.fast>(1)\n"),
        &[],
    );
}

/// Issue 211: "Tenors are not compared". TYPE-17: "Two tenors are equal
/// when they are of the same form and their counts are equal, however
/// each was written: `1Y` is `12M`".
#[test]
fn tenors_are_compared_by_their_counts() {
    expect(
        &with_shared("const fn a(t: TBox<1Y>) -> TBox<2Y> => t\n"),
        &["16 type.mismatch"],
    );
    expect(
        &with_shared("const fn a(t: TBox<1Y>) -> TBox<12M> => t\n"),
        &[],
    );
}

/// Issue 211: "One duration written two ways". TYPE-16: "A delta that
/// names one member, key or position both as added or updated and as
/// removed is malformed. A constant one is rejected (`delta.overlap`)."
#[test]
fn one_duration_written_two_ways_is_one_key() {
    expect(
        "const fn d() -> delta<set<duration>> => delta<set<duration>>(added: {60s,}, removed: {1m,})\n",
        &["2 delta.overlap"],
    );
    expect(
        "const fn d() -> delta<set<duration>> => delta<set<duration>>(added: {61s,}, removed: {1m,})\n",
        &[],
    );
}

/// Issue 211: "A default of another type or another enum". GEN-13: the
/// default of `const N: V` is a V; TYPE-7: a member of another enum is
/// no value of this one.
#[test]
fn a_default_of_another_type_is_rejected() {
    expect(
        &with_shared(concat!(
            "const fn a<const n: i64 = 1Y>(v: i64) -> i64 => v\n",
            "const fn b<const mode: Mode = Shade.slow>(v: i64) -> i64 => v\n",
            "const fn c<const mode: Mode = Shade(0)>(v: i64) -> i64 => v\n",
            "const fn d<const n: i64 = @2024-01-01>(v: i64) -> i64 => v\n",
        )),
        &[
            "16 type.mismatch",
            "17 type.mismatch",
            "18 type.mismatch",
            "19 type.mismatch",
        ],
    );
    expect(
        &with_shared(concat!(
            "const fn a<const n: i64 = 12>(v: i64) -> i64 => v\n",
            "const fn b<const mode: Mode = Mode.slow>(v: i64) -> i64 => v\n",
            "const fn c<const mode: Mode = Mode(0)>(v: i64) -> i64 => v\n",
            "const fn d<const n: f64 = 1 + 1>(v: i64) -> i64 => v\n",
        )),
        &[],
    );
}

/// Issue 211: "A constant the compiler cannot value is taken as known".
/// GEN-8: "a constant expression of those" is a compile-time constant:
/// `3.0 - 1.0` is 2.0 (NUM-1), and `Mode(ONE)` the member numbered 1
/// (TYPE-7). One this compiler does not work out, a symbol given
/// configuration, is rejected as no constant it has the value of, and
/// is never taken as the same as another.
#[test]
fn a_constant_not_valued_is_not_known() {
    expect(
        &with_shared(concat!(
            "const fn a() -> i64 => real<3.0 - 1.0>(1)\n",
            "const fn b() -> i64 => moded<Mode(ONE)>(1)\n",
            "const fn c() -> i64 => real<-{twice: true} 2.0>(1)\n",
        )),
        &[
            "16 requires.unmet",
            "17 requires.unmet",
            "18 generic.argument_constant",
        ],
    );
    expect(
        &with_shared(concat!(
            "const fn a() -> i64 => real<3.0 - 2.0>(1)\n",
            "const fn b() -> i64 => moded<Mode(ZERO)>(1)\n",
            "const fn c() -> i64 => real<-(-1.0)>(1)\n",
        )),
        &[],
    );
}

/// Issue 211: "An `f64` constant of one module against the same name in
/// another". UNIT-13: "The constant has that one value wherever it is
/// read": `a::C` and `b::C` are two constants, of two values.
#[test]
fn a_constant_of_another_module_is_its_own_value() {
    let files = |use_line: &str| {
        check(&[
            (
                "m.hgl",
                &format!(
                    "module m\nuse n as a\nuse o as b\nstruct FBox<const X: f64> {{ v: i64 }}\n\
                     const fn need<T>(x: T) -> i64 requires T == FBox<a::C> => 1\n{use_line}"
                ),
            ),
            ("n.hgl", "module n\nexport const C: f64 = 1.5\n"),
            ("o.hgl", "module o\nexport const C: f64 = 2.5\n"),
        ])
    };
    let rejected = files("const fn uses(v: FBox<b::C>) -> i64 => need(v)\n");
    assert_eq!(
        found(&rejected),
        ["6 requires.unmet"],
        "{}",
        rejected.report
    );
    let accepted = files("const fn uses(v: FBox<1.5>) -> i64 => need(v)\n");
    assert_eq!(found(&accepted), [""; 0], "{}", accepted.report);
}

/// Issue 211, "Wrongly rejected, or unstable": "A member or a constant
/// named in a default, or after the callee's name, compares unequal".
/// GEN-8: a call gives a generic value parameter by name, or after the
/// callee's name, the same value either way.
#[test]
fn a_member_given_either_way_is_one_value() {
    let need = "const fn need<T>(x: T) -> i64 requires T == Tagged<.slow> => 1\n";
    expect(
        &with_shared(&format!(
            "{need}const fn a() -> i64 => need(mk(mode: .fast))\n\
             const fn b() -> i64 => need(mk<Mode.fast>())\n"
        )),
        &["17 requires.unmet", "18 requires.unmet"],
    );
    expect(
        &with_shared(&format!(
            "{need}const fn a() -> i64 => need(mk(mode: .slow))\n\
             const fn b() -> i64 => need(mk<Mode.slow>())\n\
             const fn c() -> i64 => need(mk(mode: Mode(\"slow\")))\n"
        )),
        &[],
    );
}

/// Issue 211: "A comment inside a constant changes the result". LEX: a
/// comment is no token, and a constant is its value: `- /* c */ 1.0` is
/// `-1.0` wherever it is written.
#[test]
fn a_comment_inside_a_constant_changes_nothing() {
    let need = "const fn need<T>(x: T) -> i64 requires T == FBox<-1.0> => 1\n";
    expect(
        &with_shared(&format!(
            "{need}const fn a(given: FBox<- /* c */ 2.0>) -> i64 => need(given)\n\
             const fn b() -> i64 => need(mk_real(X: - /* c */ 2.0))\n\
             const fn mk_real<const X: f64>() -> FBox<X> => FBox<X>(v: 1)\n"
        )),
        &["17 requires.unmet", "18 requires.unmet"],
    );
    expect(
        &with_shared(&format!(
            "{need}const fn a(given: FBox<- /* c */ 1.0>) -> i64 => need(given)\n\
             const fn b() -> i64 => need(mk_real(X: - /* c */ 1.0))\n\
             const fn mk_real<const X: f64>() -> FBox<X> => FBox<X>(v: 1)\n"
        )),
        &[],
    );
}

/// Issue 211: "One value written two ways": `1.0` and `1.00`, `"\u{61}"`
/// and `"a"` (LEX-2: a string is its characters).
#[test]
fn one_value_written_two_ways_is_one_value() {
    let need = concat!(
        "const fn f<T>(x: T) -> i64 requires T == FBox<1.0> => 1\n",
        "const fn s<T>(x: T) -> i64 requires T == SBox<\"a\"> => 1\n",
    );
    expect(
        &with_shared(&format!(
            "{need}const fn a(given: FBox<1.01>) -> i64 => f(given)\n\
             const fn b(given: SBox<\"\\u{{62}}\">) -> i64 => s(given)\n"
        )),
        &["18 requires.unmet", "19 requires.unmet"],
    );
    expect(
        &with_shared(&format!(
            "{need}const fn a(given: FBox<1.00>) -> i64 => f(given)\n\
             const fn b(given: SBox<\"\\u{{61}}\">) -> i64 => s(given)\n"
        )),
        &[],
    );
}

/// UNIT-13: "A compile-time constant ... is one value of the type its
/// place gives it (EXPR-5): `1` where an `f64` is expected is `1.0`. Two
/// compile-time constants are one where those values are the same".
/// EXPR-5: "An integer literal is an `f64` where one is expected", so
/// `FBox<1>` is `FBox<1.0>`; an `i64` constant is not converted by its
/// place, and is no `f64`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_integer_literal_where_a_float_is_expected_is_the_float() {
    expect(
        &with_shared(concat!(
            "const fn a(given: FBox<1>) -> FBox<1.0> => given\n",
            "const fn b() -> i64 => real<1>(1)\n",
            "const fn c() -> i64 => real(1, scale: 1)\n",
        )),
        &[],
    );
    expect(
        &with_shared(concat!(
            "const fn a(given: FBox<2>) -> FBox<1.0> => given\n",
            "const fn b() -> i64 => real<2>(1)\n",
            "const fn c(given: FBox<ONE>) -> i64 => 1\n",
        )),
        &["16 type.mismatch", "17 requires.unmet", "18 type.mismatch"],
    );
    // One value, so one key: the target writes one instance for both.
    let checked = module(&with_shared(
        "const fn a(x: FBox<1>, y: FBox<1.0>, z: FBox<1.00>) -> i64 => 1\n",
    ));
    let keys: Vec<Option<String>> = parameter_types(&checked, "a")
        .iter()
        .map(|ty| match ty {
            Type::Named { arguments, .. } => match arguments.as_slice() {
                [Argument::Constant(constant)] => constant.value.key(),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(keys, vec![Some("1.0".to_string()); 3]);
}

/// UNIT-13: "How a constant is written is kept with it ... and is never
/// compared": a constant keeps how it is written beside its value.
/// TYPE-18, FMT-5: a message names a type by its canonical spelling, a
/// float argument by its value, `FBox<1.0>` for `1.00`.
#[test]
fn a_constant_keeps_how_it_is_written() {
    let checked = module(&with_shared(
        "const fn a(given: FBox<1.00>) -> FBox<2.0> => given\n",
    ));
    assert_eq!(found(&checked), ["16 type.mismatch"]);
    assert_eq!(
        checked.findings[0].message,
        "this is `FBox<1.0>`, and the function's result is `FBox<2.0>`"
    );
    let types = parameter_types(&checked, "a");
    let Type::Named { arguments, .. } = &types[0] else {
        panic!("{types:?}");
    };
    let [Argument::Constant(constant)] = arguments.as_slice() else {
        panic!("{arguments:?}");
    };
    assert_eq!(constant.text, "1.00");
    assert!(matches!(constant.value, ConstantValue::Float(value) if value == 1.0));
}

/// TYPE-2: a `datetime` is a "UTC-instant", and UNIT-13: two are one
/// constant as one instant, "the `datetime`s `@2026-09-03T09:30Z` and
/// `@2026-09-03T10:30+01:00`, one instant". A `zoned_datetime` is an
/// instant in a named zone: "Same-instant zoned values need not be
/// equal; zone aliases are distinct names".
#[test]
fn a_datetime_is_its_instant_and_a_zoned_one_its_zone_too() {
    let shared = concat!(
        "const fn at<const t: datetime>(v: i64) -> i64 requires t == @2024-01-01T00:00Z => v\n",
        "const fn zoned<const t: zoned_datetime>(v: i64) -> i64\n",
        "    requires t == @2024-01-01T01:00+01:00[Europe/Paris] => v\n",
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => at<@2024-01-01T01:00+01:00>(1)\n\
             const fn b() -> i64 => zoned<@2024-01-01T00:00+00:00[Europe/Paris]>(1)\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => at<@2024-01-01T01:00Z>(1)\n\
             const fn b() -> i64 => zoned<@2024-01-01T01:00+01:00[Europe/Berlin]>(1)\n"
        ),
        &["5 requires.unmet", "6 requires.unmet"],
    );
}

/// CTRL-6: "Switch labels are typed source constants, compared by
/// resolved value. Duplicate values reject, including differently
/// spelled equal enum members."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn labels_are_compared_by_value_however_written() {
    let switch = |labels: [&str; 2], selector: &str| {
        format!(
            "{SHARED}const SLOW: Mode = Mode(1)\n\
             const fn s(x: {selector}) -> i64 {{\n    switch x {{\n        case {}: return 1\n        \
             case {}: return 2\n        default: return 0\n    }}\n}}\n",
            labels[0], labels[1]
        )
    };
    for (labels, selector) in [
        (["Mode(ONE)", ".slow"], "Mode"),
        (["SLOW", "Mode.slow"], "Mode"),
        (
            ["-9223372036854775808", "-(9223372036854775807) - 1"],
            "i64",
        ),
        (["\"a\"", "\"\\u{61}\""], "str"),
        (["!false", "true"], "bool"),
    ] {
        expect(&switch(labels, selector), &["20 switch.duplicate_label"]);
    }
    for (labels, selector) in [
        (["Mode(ZERO)", ".slow"], "Mode"),
        (["ONE + 1", "1"], "i64"),
        (["\"a\"", "\"\\u{62}\""], "str"),
    ] {
        expect(&switch(labels, selector), &[]);
    }
}

/// Every spelling of one value of a type is that value, and so one
/// constant: `Box<first>` is `Box<second>` for each two (GEN-8, EXPR-5,
/// LEX-2, LEX-7, LEX-22, LEX-23, TYPE-2, TYPE-7, TYPE-17, NUM-1). A
/// spelling of another value is another type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn every_spelling_of_one_value_is_one_constant() {
    let spellings: [(&str, &[&str], &str); 9] = [
        (
            "i64",
            &[
                "16",
                "0x10",
                "0b1_0000",
                "1_6",
                "(16)",
                "8 + 8",
                "2 * 8",
                "-(-16)",
                "SIXTEEN",
                "33 // 2",
                "-16 % 32",
                "TWICE * 8",
            ],
            "17",
        ),
        (
            "f64",
            &[
                "1.0",
                "1.00",
                "1e0",
                "1",
                "(1.0)",
                "0.5 + 0.5",
                "2.0 / 2.0",
                "-(-1.0)",
                "HALF + HALF",
                "10.0e-1",
                "4 / 4",
            ],
            "1.5",
        ),
        (
            "str",
            &["\"a\"", "\"\\u{61}\"", "(\"a\")", "LETTER", "\"\" + \"a\""],
            "\"b\"",
        ),
        (
            "bool",
            &[
                "true",
                "(true)",
                "!false",
                "YES",
                "1 < 2",
                "\"a\" < \"b\"",
                "false < true",
            ],
            "false",
        ),
        (
            "duration",
            &[
                "60s",
                "1m",
                "60_000ms",
                "30s + 30s",
                "2 * 30s",
                "30s * 2",
                "MINUTE",
            ],
            "61s",
        ),
        (
            "tenor",
            &["1Y", "12M", "(1Y)", "6M + 6M", "2 * 6M", "-(-1Y)"],
            "13M",
        ),
        (
            "Mode",
            &[
                ".slow",
                "Mode.slow",
                "(Mode.slow)",
                "Mode(1)",
                "Mode(\"slow\")",
                "SLOW",
                "Mode(ONE)",
            ],
            ".fast",
        ),
        (
            "datetime",
            &[
                "@2024-01-01T00:00Z",
                "@2024-01-01T00:00:00Z",
                "@2024-01-01T01:00+01:00",
                "@2023-12-31T23:00-01:00",
                "(@2024-01-01T00:00Z)",
            ],
            "@2024-01-01T00:01Z",
        ),
        (
            "date",
            &["@2024-01-01", "(@2024-01-01)", "NEW_YEAR"],
            "@2024-01-02",
        ),
    ];
    let constants = concat!(
        "enum Mode { fast, slow }\n",
        "const ONE: i64 = 1\n",
        "const SIXTEEN: i64 = 16\n",
        "const TWICE: i64 = 2\n",
        "const HALF: f64 = 0.5\n",
        "const LETTER: str = \"a\"\n",
        "const YES: bool = true\n",
        "const MINUTE: duration = 1m\n",
        "const SLOW: Mode = .slow\n",
        "const NEW_YEAR: date = @2024-01-01\n",
    );
    for (ty, written, other) in spellings {
        let mut text = format!("{constants}struct Box<const X: {ty}> {{ v: i64 }}\n");
        for (index, first) in written.iter().enumerate() {
            for second in written {
                text.push_str(&format!(
                    "const fn same_{index}_{}(given: Box<{first}>) -> Box<{second}> => given\n",
                    text.lines().count()
                ));
            }
        }
        expect(&text, &[]);
        let differs = format!(
            "{constants}struct Box<const X: {ty}> {{ v: i64 }}\n\
             const fn other(given: Box<{}>) -> Box<{other}> => given\n",
            written[0]
        );
        expect(&differs, &["13 type.mismatch"]);
    }
}

/// GEN-13: a generic value parameter read as a value is, in an
/// instance, the constant the call gives it, a list, a string set or a tuple among
/// them: each element as the value it is of the element's type (EXPR-5:
/// the `1` of a `tuple<f64, str>` is `1.0`).
#[test]
fn a_composite_constant_is_its_elements_in_an_instance() {
    let checked = module(concat!(
        "struct Amount<const C: str> { minor: i64 }\n",
        "const FEE: Amount<\"GBP\"> = Amount<\"GBP\">(minor: 25)\n",
        "const fn fee<const X: Amount<\"GBP\">>() -> Amount<\"GBP\"> => X\n",
        "const fn inline_fee() -> Amount<\"GBP\"> => fee<Amount<\"GBP\">(minor: 25)>()\n",
        "const fn named_fee() -> Amount<\"GBP\"> => fee<FEE>()\n",
        "struct Bill { fee: Amount<\"GBP\"> }\n",
        "const fn take<const B: Bill>() -> Bill => B\n",
        "const fn billed() -> Bill => take<Bill(fee: FEE)>()\n",
        "const fn values<const X: list<i64>>() -> list<i64> => X\n",
        "const fn pair<const P: tuple<f64, str>>() -> tuple<f64, str> => P\n",
        "const fn listed() -> list<i64> => values<[1, 0x2]>()\n",
        "const fn paired() -> tuple<f64, str> => pair<(1, \"\\u{61}\")>()\n",
        "const excluded: set<str> = {\"key\", \"index\"}\n",
        "const fn names<const N: set<str> = {\"key\", \"index\"}>() -> set<str> => N\n",
        "const fn by_default() -> set<str> => names()\n",
        "const fn by_configuration() -> set<str> => names{N: {\"index\", \"key\"}}()\n",
        "const fn by_name() -> set<str> => names{N: excluded}()\n",
        "const fn empty() -> set<str> => names{N: {,}}()\n",
    ));
    assert_eq!(found(&checked), [""; 0], "{}", checked.report);
    let returned = |name: &str| -> ExprKind {
        let module = checked.program.module("m").expect("the module exists");
        let index = module
            .declarations
            .iter()
            .position(|declaration| declaration.name == name)
            .expect("the function exists");
        let body = module.bodies[index].as_ref().expect("a body");
        let mut called = None;
        walk_statements(&body.statements, &mut |value: &Expr| {
            if let ExprKind::Call {
                callee:
                    Callee::Function {
                        module,
                        declaration,
                        generics,
                        requirements,
                        ..
                    },
                ..
            } = &value.kind
            {
                called.get_or_insert((
                    *module,
                    *declaration,
                    generics.clone(),
                    requirements.clone(),
                ));
            }
        });
        let (module, declaration, generics, requirements) = called.expect("a call");
        // GEN-13, UNIT-13: a named field leaves the call key whole.
        if name == "billed" {
            let key = hgl_analyser::instance_set::GenericArg::of(&checked.program, &generics[0]);
            assert_eq!(key.text().as_deref(), Some("m::Bill(fee: m::FEE)"));
        }
        let (_, instance) = crate::common::instance(
            &checked.program,
            (module, declaration),
            &generics,
            &requirements,
            hgl_analyser::InstanceInputs::default(),
        )
        .expect("the callee has a body");
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.first()
        else {
            panic!("a return with a value");
        };
        value.kind.clone()
    };
    // GEN-13, TYPE-5: both arguments materialize in the instance.
    let inline = returned("inline_fee");
    assert_eq!(returned("named_fee"), inline);
    let ExprKind::Construct { arguments, .. } = inline else {
        panic!("the inline fee must construct an amount");
    };
    assert_eq!(arguments.len(), 1);
    assert_eq!(arguments[0].parameter, Some(0));
    assert_eq!(arguments[0].value.kind, ExprKind::Literal(Value::Int(25)));
    let ExprKind::Construct { arguments, .. } = returned("billed") else {
        panic!("the bill must construct its named fee");
    };
    assert!(matches!(arguments[0].value.kind, ExprKind::Constant { .. }));
    let literals = |kind: ExprKind| -> Vec<ExprKind> {
        match kind {
            ExprKind::Sequence(entries) | ExprKind::Tuple(entries) => {
                entries.into_iter().map(|entry| entry.kind).collect()
            }
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        literals(returned("listed")),
        [
            ExprKind::Literal(Value::Int(1)),
            ExprKind::Literal(Value::Int(2))
        ]
    );
    assert_eq!(
        literals(returned("paired")),
        [
            ExprKind::Literal(Value::Float(1.0)),
            ExprKind::Literal(Value::Str("a".to_string()))
        ]
    );
    for name in ["by_default", "by_configuration", "by_name"] {
        assert_eq!(
            literals(returned(name)),
            [
                ExprKind::Literal(Value::Str("index".to_string())),
                ExprKind::Literal(Value::Str("key".to_string())),
            ]
        );
    }
    assert!(literals(returned("empty")).is_empty());
}

/// GEN-8 and UNIT-13: the same members in different written orders
/// give one constant, hence one type (TYPE-3).
#[test]
fn a_string_set_is_identified_by_its_members() {
    let checked = module(concat!(
        "struct Tagged<const N: set<str>> { marker: i64 }\n",
        "const fn same(names: Tagged<{\"key\", \"index\"}>) -> Tagged<{\"index\", \"key\"}> => names\n",
        "const fn different(names: Tagged<{\"key\", \"index\"}>) -> Tagged<{\"key\",}> => names\n",
    ));
    assert_eq!(found(&checked), ["4 type.mismatch"], "{}", checked.report);
}

/// EXPR-9, EXPR-22, ERR-9: repeated constant strings reject once at the
/// later member, including in a default or an explicit operator configuration.
#[test]
fn a_string_set_rejects_repeated_constant_members() {
    let checked = module(concat!(
        "operator choose<const N: set<str> = {\"default\",}>() -> i64\n",
        "impl const fn choose<const N: set<str>>() -> i64 => 11\n",
        "const fn duplicate_override() -> i64 => choose{N: {\"key\", \"\\u{6b}ey\"}}()\n",
        "const fn duplicate_fallback<const N: set<str> = {\"key\", \"key\"}>() -> i64 => 0\n",
        "const repeated: set<str> = {\"key\", \"key\"}\n",
        "const fn literal_with_runtime(name: str) -> set<str> => {\"key\", name, \"key\"}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:59 type/set.duplicate_member EXPR-9",
            "m.hgl:5:57 type/set.duplicate_member EXPR-9",
            "m.hgl:6:36 type/set.duplicate_member EXPR-9",
            "m.hgl:7:71 type/set.duplicate_member EXPR-9",
        ],
        "{}",
        checked.report
    );
}

/// A list and a tuple constant are their elements (GEN-8: "a constant
/// expression of those"), each read as a value of the element's type,
/// under a `?` too (TYPE-14, EXPR-5): `[1]` where a `list<f64>?` is
/// expected is `[1.0]`. A generic value parameter among the elements is
/// given its value where the declaration is called (GEN-2), and says
/// what it is where an argument's type gives it one.
#[test]
fn a_composite_constant_is_compared_element_by_element() {
    let shared = concat!(
        "struct Box<const X: list<i64>> { v: i64 }\n",
        "struct NBox<const X: list<f64>?> { v: i64 }\n",
        "struct TBox<const X: tuple<f64, i64>?> { v: i64 }\n",
        "const fn mk<const N: i64>() -> Box<[N]> => Box<[N]>(v: 1)\n",
        "const fn take<const N: i64>(given: Box<[N, 1]>) -> i64 requires N == 5 => N\n",
    );
    expect(
        &format!(
            "{shared}const fn a() -> Box<[2]> => mk<2>()\n\
             const fn c(x: NBox<[1]>) -> NBox<[1.0]> => x\n\
             const fn e(x: TBox<(1, 2)>) -> TBox<(1.0, 0x2)> => x\n\
             const fn f() -> i64 => take(Box<[5, 1]>(v: 1))\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> Box<[3]> => mk<2>()\n\
             const fn c(x: NBox<null>) -> NBox<[1.0]> => x\n\
             const fn e(x: TBox<(1, 2)>) -> TBox<(2, 1)> => x\n\
             const fn f() -> i64 => take(Box<[4, 1]>(v: 1))\n"
        ),
        &[
            "7 type.mismatch",
            "8 type.mismatch",
            "9 type.mismatch",
            "10 requires.unmet",
        ],
    );
}

/// TYPE-7: a member constructed from a generic value parameter,
/// `Side(N)`, is the member the number given names, once it is given
/// one. TYPE-10: "Size participates in identity": a list constant of
/// another length than the size expected is of another type.
#[test]
fn a_constructed_member_and_a_sized_list_are_held_to_their_types() {
    let shared = concat!(
        "enum Side { buy, sell }\n",
        "struct Tagged<const s: Side> { v: i64 }\n",
        "struct Sized<const X: list<i64, 2>> { v: i64 }\n",
        "const fn mk<const N: i64>() -> Tagged<Side(N)> => Tagged<Side(N)>(v: 1)\n",
    );
    expect(
        &format!(
            "{shared}const fn a() -> Tagged<.sell> => mk<1>()\n\
             const fn c(x: Sized<[1, 2]>) -> i64 => 1\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> Tagged<.buy> => mk<1>()\n\
             const fn c(x: Sized<[1, 2, 3]>) -> i64 => 1\n"
        ),
        &["6 type.mismatch", "7 type.mismatch"],
    );
}

/// NUM-1, NUM-2: a typed i64 keeps its low bits through mixed arithmetic.
#[test]
fn mixed_arithmetic_rounds_only_the_result() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const N: i64 = 9007199254740993\n",
            "const fn diff(n: i64) -> f64 => n - 9007199254740992.0\n",
            "const RAW: f64 = 9007199254740993 - 9007199254740992.0\n",
            "const fn raw(x: FBox<RAW>) -> FBox<1.0> => x\n",
            "const fn a(x: FBox<diff(N)>) -> FBox<1.0> => x\n",
            "const fn b(x: FBox<9007199254740992.0 - N>) -> FBox<-1.0> => x\n",
            "const fn c(x: FBox<N + 1.0>) -> FBox<9007199254740994.0> => x\n",
            "const fn d(x: FBox<1.0 + N>) -> FBox<9007199254740994.0> => x\n",
            "const fn e(x: FBox<N * 3.0>) -> FBox<27021597764222980.0> => x\n",
            "const fn f(x: FBox<3.0 * N>) -> FBox<27021597764222980.0> => x\n",
            "const fn g(x: FBox<N / 3.0>) -> FBox<3002399751580331.0> => x\n",
            "const fn h(x: FBox<9007199254740992.0 / N>) -> FBox<0.9999999999999999> => x\n",
        ),
        &[],
    );
}

/// NUM-2, EXPR-1, GEN-5h, CTRL-10: grouping and an if with integer
/// arms preserve the mixed candidate. A floating arm requires f64.
#[test]
fn mixed_arithmetic_keeps_grouped_and_conditional_integers() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const X: f64 = (-9007199254740993) + 9007199254740992.0\n",
            "const fn grouped(x: FBox<X>) -> FBox<-1.0> => x\n",
            "const fn d(b: bool) -> f64 => ",
            "(if b { 9007199254740993 } else { 0 }) - 9007199254740992.0\n",
            "const fn chosen(x: FBox<d(true)>) -> FBox<1.0> => x\n",
            "const fn reverse(b: bool) -> f64 => ",
            "9007199254740992.0 + (if b { 0 } else { (-(9007199254740993)) })\n",
            "const fn other(x: FBox<reverse(false)>) -> FBox<-1.0> => x\n",
            "const fn widened(b: bool) -> f64 => ",
            "(if b { 9007199254740993 } else { 0.0 }) - 9007199254740992.0\n",
            "const fn floating(x: FBox<widened(true)>) -> FBox<0.0> => x\n",
        ),
        &[],
    );
}

/// CTRL-10, GEN-5h, NUM-2: a typed arm settles the literal's type even
/// when the guard selects the literal. Check both choices and both types.
#[test]
fn mixed_conditionals_use_the_declared_arm_type() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const fn d(b: bool, n: i64) -> f64 => ",
            "(if b { 9007199254740993 } else { n }) - 9007199254740992.0\n",
            "const fn literal(x: FBox<d(true, 0)>) -> FBox<1.0> => x\n",
            "const fn named(x: FBox<d(false, 9007199254740995)>) -> FBox<3.0> => x\n",
            "const fn r(b: bool, n: f64) -> f64 => ",
            "9007199254740992.0 - (if b { n } else { 9007199254740993 })\n",
            "const fn real(x: FBox<r(true, 9007199254740994.0)>) -> FBox<-2.0> => x\n",
            "const fn rounded(x: FBox<r(false, 0.0)>) -> FBox<0.0> => x\n",
        ),
        &[],
    );
}

/// CTRL-10, EXPR-3, NUM-2: compound expressions and block locals give
/// the other arm its type even when their branch does not run.
#[test]
fn mixed_arithmetic_uses_compound_and_local_arm_types() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const fn d(b: bool, n: i64) -> f64 => ",
            "(if b { 9007199254740993 } else { n + n }) - 9007199254740992.0\n",
            "const fn a(x: FBox<d(true, 0)>) -> FBox<1.0> => x\n",
            "const fn c(x: FBox<d(false, 4503599627370497)>) -> FBox<2.0> => x\n",
            "const fn local(b: bool, n: i64) -> f64 => 9007199254740992.0 - (if b {\n",
            "    let first: i64 = n\n",
            "    let next = first + first\n",
            "    next\n",
            "} else { 9007199254740993 })\n",
            "const fn e(x: FBox<local(false, 0)>) -> FBox<-1.0> => x\n",
            "const fn g(x: FBox<local(true, 4503599627370497)>) -> FBox<-2.0> => x\n",
        ),
        &[],
    );
}

/// GEN-5h, GEN-7, NUM-2: both literal arms take the floating context
/// before substitution, while the Boolean guard stays symbolic.
#[test]
fn mixed_arithmetic_specializes_a_deferred_choice() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const fn f(b: bool, n: i64) -> f64 => (if b { 1 } else { 2 }) + (n + n)\n",
            "const fn make<const B: bool>() -> FBox<f(B, 1)> => FBox<f(B, 1)>(v: 0)\n",
            "const fn yes() -> FBox<3.0> => make<true>()\n",
            "const fn no() -> FBox<4.0> => make<false>()\n",
        ),
        &[],
    );
}

/// CTRL-10, NUM-1, NUM-2: a floating arm fixes the numerator's type.
/// With two integer arms the quotient alone is rounded.
#[test]
fn division_respects_the_conditional_operand_type() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const fn real(b: bool) -> f64 => (if b { 9007199254740993 } else { 0.0 }) / 3.0\n",
            "const fn whole(b: bool) -> f64 => (if b { 9007199254740993 } else { 0 }) / 3.0\n",
            "const fn a(x: FBox<real(true)>) -> FBox<3002399751580330.5> => x\n",
            "const fn c(x: FBox<whole(true)>) -> FBox<3002399751580331.0> => x\n",
        ),
        &[],
    );
}

/// CTRL-10, OPS-1, NUM-2: duration floor division fixes an integer
/// arm, while true division fixes a floating arm. Check both selections
/// and the type retained by an inferred duration local.
#[test]
fn duration_quotients_set_the_conditional_operand_type() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const fn counts(b: bool, a: duration, c: duration) -> f64 => ",
            "(if b { 9007199254740993 } else { a // c }) - 9007199254740992.0\n",
            "const fn ratios(b: bool, a: duration, c: duration) -> f64 => ",
            "(if b { 9007199254740993 } else { a / c }) / 3.0\n",
            "const fn local(b: bool, a: duration, c: duration) -> f64 => ",
            "(if b { 9007199254740993 } else {\n",
            "    let span = a + 1s\n",
            "    span // c\n",
            "}) - 9007199254740992.0\n",
            "const fn first(x: FBox<counts(true, 6s, 2s)>) -> FBox<1.0> => x\n",
            "const fn second(x: FBox<counts(false, 6s, 2s)>) -> FBox<-9007199254740989.0> => x\n",
            "const fn third(x: FBox<ratios(true, 6s, 2s)>) -> FBox<3002399751580330.5> => x\n",
            "const fn fourth(x: FBox<ratios(false, 6s, 2s)>) -> FBox<1.0> => x\n",
            "const fn fifth(x: FBox<local(true, 5s, 2s)>) -> FBox<1.0> => x\n",
            "const fn sixth(x: FBox<local(false, 5s, 2s)>) -> FBox<-9007199254740989.0> => x\n",
        ),
        &[],
    );
}

/// CTRL-10, UNIT-13, NUM-2: replaying each guard would turn 13 calls
/// into 8191 and exhaust the reader's budget for one required constant.
#[test]
fn mixed_conditionals_evaluate_each_guard_once() {
    use std::fmt::Write;
    let mut source = String::from("const fn f0() -> f64 => 0.0\n");
    for level in 1..=12 {
        writeln!(
            source,
            "const fn f{level}() -> f64 => (if f{}() == 0.0 {{ 1 }} else {{ 0 }}) + 0.0",
            level - 1
        )
        .unwrap();
    }
    source.push_str(concat!(
        "struct FBox<const X: f64> { v: i64 }\n",
        "const fn result_of_calls(x: FBox<f12()>) -> FBox<0.0> => x\n",
    ));
    expect(&source, &[]);
}

/// NUM-2, GEN-5h, GEN-7: specialize the exact mixed expression in a
/// result type once the floating parameter has a value.
#[test]
fn mixed_arithmetic_preserves_the_literal_until_specialization() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const fn diff<const X: f64>() -> FBox<9007199254740993 - X> => ",
            "FBox<9007199254740993 - X>(v: 1)\n",
            "const fn one() -> FBox<1.0> => diff<9007199254740992.0>()\n",
            "const fn minus_one() -> FBox<-1.0> => diff<9007199254740994.0>()\n",
        ),
        &[],
    );
}

/// NUM-1, NUM-3: `/` of two `i64` is an `f64` already, so where an
/// `f64` is expected its literals are not widened (GEN-5), and the
/// quotient is rounded once. NUM-2: "Mixed numeric comparison must not
/// first round an i64 operand to f64". A constant has the value its
/// expression has when the program runs.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn integer_division_and_mixed_comparison_are_exact() {
    let shared = concat!(
        "struct FBox<const X: f64> { v: i64 }\n",
        "struct BBox<const B: bool> { v: i64 }\n",
        "const QUOTIENT: f64 = 9007199254740993 / 3\n",
    );
    expect(
        &format!(
            "{shared}const fn a(x: FBox<9007199254740993 / 3>) -> FBox<3002399751580331.0> => x\n\
             const fn b(x: BBox<9007199254740993 == 9007199254740992.0>) -> BBox<false> => x\n\
             const fn c(x: FBox<QUOTIENT>) -> FBox<3002399751580331.0> => x\n"
        ),
        &[],
    );
    // `//` and `%` of two `i64` give an `i64`: where an `f64` is
    // expected their literals are `f64`s (GEN-5).
    expect(
        &format!(
            "{shared}const fn d(x: FBox<9007199254740993 // 1>) -> FBox<9007199254740992.0> => x\n\
                  const fn e(x: FBox<-7 % 2>) -> FBox<1.0> => x\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a(x: FBox<9007199254740993 / 3>) -> FBox<3002399751580330.5> => x\n\
             const fn b(x: BBox<9007199254740993 == 9007199254740992.0>) -> BBox<true> => x\n"
        ),
        &["5 type.mismatch", "6 type.mismatch"],
    );
}

/// TYPE-10, TIME-2 and CTRL-13: a graph's local fixed extent cannot
/// take a connection. Type-only queries and ordinary construction-time
/// values retain their existing behavior.
#[test]
fn a_graph_locals_list_size_cannot_be_a_connection() {
    expect(
        concat!(
            "fn direct(size: i64) -> i64 {\n",
            "    var held: list<i64, size>\n",
            "    return 0\n",
            "}\n",
            "fn computed(size: i64) -> i64 {\n",
            "    let held: list<i64, size + 1> = [1, 2]\n",
            "    return 0\n",
            "}\n",
            "fn nested(size: i64) -> i64 {\n",
            "    var held: tuple<str, list<i64, size>>\n",
            "    return 0\n",
            "}\n",
            "fn aliased(size: i64) -> i64 {\n",
            "    let extent = size + 1\n",
            "    var held: list<i64, (extent)>\n",
            "    return 0\n",
            "}\n",
            "fn branched(size: i64) -> i64 {\n",
            "    var held: list<i64, if false { size } else { 2 }>\n",
            "    return 0\n",
            "}\n",
        ),
        &[
            "3 list.size",
            "7 list.size",
            "11 list.size",
            "16 list.size",
            "20 list.size",
        ],
    );
    expect(
        concat!(
            "const LENGTH: i64 = 2\n",
            "const LENGTHS: dict<Type, i64> = {type(0): 2, type(\"a\"): 1}\n",
            "fn sized<const N: i64>(const configured: i64, input: i64) -> i64 {\n",
            "    let fixed: list<i64, LENGTH> = [4, 5]\n",
            "    var generic: list<i64, N>\n",
            "    var ordinary: list<i64, configured>\n",
            "    var typed: list<i64, LENGTHS[type(input)]>\n",
            "    return input + fixed[0]\n",
            "}\n",
        ),
        &[],
    );
}

/// TYPE-10 and TIME-2: a local given an immediate call and named as a size
/// also reads the call's lexical captures. A body that is only formed
/// contributes no read.
#[test]
fn a_local_list_size_checks_immediate_anonymous_captures() {
    expect(
        concat!(
            "fn captured(input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) => input + x)(3)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn passed(input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) => x + 3)(input)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn nested(input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) => (fn(y: i64) => input + y)(x))(3)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn local(input: i64) -> i64 {\n",
            "    let length = (fn(x: i64) => input + x)(3)\n",
            "    var held: list<i64, length>\n",
            "    return input\n",
            "}\n",
            "fn selected(input: i64) -> i64 {\n",
            "    let length = (fn(flag: bool) => if flag { input } else { 3 })(true)\n",
            "    var held: list<i64, length>\n",
            "    return input\n",
            "}\n",
            "fn live_choice(input: bool) -> i64 {\n",
            "    let length = (fn() -> i64 {\n",
            "        if input { return 3 }\n",
            "        return 4\n",
            "    })()\n",
            "    var held: list<i64, length>\n",
            "    return 0\n",
            "}\n",
        ),
        &[
            "4 list.size",
            "9 list.size",
            "14 list.size",
            "19 list.size",
            "24 list.size",
            "32 list.size",
        ],
    );
    expect(
        concat!(
            "fn ordinary(input: i64) -> i64 {\n",
            "    let ordinary_call = (fn(x: i64) => input + x)(3)\n",
            "    let count: i64 = 4\n",
            "    let width = (fn(x: i64) => count + x)(3)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn unused(input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) -> i64 {\n",
            "        let kept = (fn(y: i64) => (fn(z: i64) => input + z)(y))(x)\n",
            "        return x + 3\n",
            "    })(3)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn cold(input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) => if type((fn(y: i64) => input + y)(x)) == type(0) { 2 } else { 1 })(3)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn cold_branch(input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) => if false { input + x } else { 3 })(2)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn cold_return(input: i64) -> i64 {\n",
            "    let length = (fn(flag: bool) -> i64 {\n",
            "        if flag { return input }\n",
            "        return 3\n",
            "    })(false)\n",
            "    var held: list<i64, length>\n",
            "    return input\n",
            "}\n",
            "fn cold_local(input: i64) -> i64 {\n",
            "    let length = (fn(x: i64) -> i64 {\n",
            "        let flag = false\n",
            "        let selected = if flag { input + x } else { 3 }\n",
            "        return selected\n",
            "    })(2)\n",
            "    var held: list<i64, length>\n",
            "    return input\n",
            "}\n",
            "fn after_return(input: i64) -> i64 {\n",
            "    let length = (fn(flag: bool) -> i64 {\n",
            "        if flag { return 3 }\n",
            "        return input\n",
            "    })(true)\n",
            "    var held: list<i64, length>\n",
            "    return input\n",
            "}\n",
            "fn graph_result(input: i64) -> i64 {\n",
            "    let output = (fn(x: i64) => input + x)(3)\n",
            "    return output\n",
            "}\n",
        ),
        &[],
    );
}

/// EXPR-6, EXPR-13, EXPR-20, TYPE-10: a known left operand cannot
/// hide a live input read or a write in a configured call.
#[test]
fn a_configured_link_in_an_immediate_call_reads_every_argument() {
    let inline = |body| {
        format!(
            "impl const fn and_{{flip: bool}}(lhs: bool, rhs: bool) -> bool => lhs && rhs\n\
             impl const fn or_{{flip: bool}}(lhs: bool, rhs: bool) -> bool => lhs || rhs\n\
             fn measured(input: bool, live: i64) -> i64 {{\n\
             let width = (fn() -> i64 {{ {body} }})()\n\
             var held: list<i64, width>\n\
             return live\n}}\n"
        )
    };
    // CTRL-14: `n` holds an ordinary value, so the write of `live` rejects.
    let write: &[&str] = &["6 binding.category"];
    let cases: [(&str, &[&str]); 4] = [
        ("if false &&{flip: true} input { return 3 }\nreturn 4", &[]),
        ("if true ||{flip: false} input { return 3 }\nreturn 4", &[]),
        (
            "var n = 4\nlet b = false &&{flip: { n = live\ntrue }} true\nreturn n",
            write,
        ),
        (
            "var n = 4\nlet b = true ||{flip: false} { n = live\ntrue }\nreturn n",
            write,
        ),
    ];
    for (body, findings) in cases {
        expect_size_rejected(&inline(body), findings, 5 + body.lines().count());
    }
    for body in [
        "if false && input { return 3 }\nreturn 4",
        "if true || input { return 3 }\nreturn 4",
    ] {
        expect(&inline(body), &[]);
    }
}

/// TYPE-10, EXPR-3 and FN-17: the immediate call preserves the category
/// of a reached supplied callback, including through a local binding.
#[test]
fn a_local_list_size_checks_immediately_invoked_supplied_callbacks() {
    expect(
        concat!(
            "fn work(f: const fn(i64) -> i64, input: i64) -> i64 {\n",
            "    let length = (fn(x: i64) => f(x))(3)\n",
            "    var held: list<i64, length>\n",
            "    return input\n",
            "}\n",
            "fn cold(f: const fn(i64) -> i64, input: i64) -> i64 {\n",
            "    let width = (fn(x: i64) => if false { f(x) } else { 3 })(2)\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
            "fn live(n: i64) -> i64 => work(fn(x) => x + n, n)\n",
            "fn capture_free(n: i64) -> i64 => work(fn(x) => x + 1, n)\n",
            "fn unused(n: i64) -> i64 => cold(fn(x) => x + n, n)\n",
        ),
        &["12 list.size"],
    );
}

/// CTRL-13, CTRL-15 and TYPE-10: a live selection can choose the result
/// of an immediate call even where each return gives an ordinary value.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_checks_the_reached_return_of_an_immediate_call() {
    let inline = |body| {
        format!(
            "fn measured(input: i64, const fixed: i64) -> i64 {{\n\
             let width = (fn(k: i64) -> i64 {{ {body} }})(2)\n\
             var held: list<i64, width>\n\
             return input\n}}\n"
        )
    };
    // CTRL-15, EXPR-16: a loop's condition and a range's bounds are no
    // connection.
    let bound: &[&str] = &["3 connection.as_constant"];
    let cases: [(&str, &[&str]); 6] = [
        ("switch input { case 0: return 3\ndefault: return 4 }", &[]),
        ("if input > 0 { return 3 }\nreturn 4", &[]),
        ("while input > 0 { return 3 }\nreturn 4", bound),
        (
            "switch fixed { case 0: return 3\ndefault: return input }",
            &[],
        ),
        ("for i in 0..<input { return 3 }\nreturn 4", bound),
        ("for i in input..<4 { return 3 }\nreturn 4", bound),
    ];
    for (body, findings) in cases {
        expect_size_rejected(&inline(body), findings, 3 + body.lines().count());
    }
    for body in [
        "switch fixed { case 0: return 3\ndefault: return 4 }",
        "let selector = k\nswitch selector { case 0: return input\ndefault: return 3 }",
        "switch k { case 0: return 3\ndefault: return 4 }\nreturn input",
        "if false { return input }\nreturn 4",
        "while false { return input }\nreturn 4",
        "while true { return 3 }\nreturn input",
        "for i in 0..<0 { return input }\nreturn 4",
        "for i in 0..<fixed { return 3 }\nreturn 4",
        "for i in 0..<k { return 3 }\nreturn input",
    ] {
        expect(&inline(body), &[]);
    }
    expect(
        concat!(
            "fn measured(input: i64) -> i64 {\n",
            "    let width = (fn() -> i64 {\n",
            "        switch input { case 0: return 3\n",
            "                       default: return 4 }\n",
            "    })()\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
        ),
        &["7 list.size"],
    );
    expect(
        concat!(
            "fn measured(input: i64) -> i64 {\n",
            "    let width = (fn() -> i64 {\n",
            "        for i in 0..<input { return 3 }\n",
            "        return 4\n",
            "    })()\n",
            "    var held: list<i64, width>\n",
            "    return input\n",
            "}\n",
        ),
        &["4 connection.as_constant", "7 list.size"],
    );
}

/// EXPR-16 and TYPE-10: fixed range bindings decide which returns are
/// reached, including nested bounds and the first return in range order.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_uses_reached_fixed_range_values() {
    let program = |body: &str| {
        format!(
            "fn measured(input: i64) -> i64 {{\n\
                 let width = (fn() -> i64 {{\n\
                     {body}\n\
                     return 3\n\
                 }})()\n\
                 var held: list<i64, width>\n\
                 return input\n\
             }}\n"
        )
    };
    for body in [
        "for n in 2..<4 { if n == 4 { return input } }",
        "for n in 4..<4 { return input }",
        "for n in 4..<2 { return input }",
        "for n in 2..<4 { let m = n + 1\nif m == 5 { return input } }",
        "for n in 2..<4 { for m in n..<(n + 2) { if m == n + 2 { return input } } }",
        "for n in 2..<4 { return if n == 4 { input } else { 3 } }",
        "for n in 2..<4 { if n == 2 { return 3 }\nif n == 3 { return input } }",
        "for n in 0..<100 { for m in 0..<3 { if n == 100 && m == 2 { return input } } }",
        "for n in 0..<1000000000000 { if n == 1000000000000 { return input } }",
        "for n in 0..<1000000000000 { if n == 0 { return 3 }\nif n == 1 { return input } }",
        "for n in 10..<150 { if n == 11 { return 3 }\nif n == 12 { return input } }",
        "for n in 10..<210 { if n == 160 { return 3 }\nif n == 161 { return input } }",
        "for n in 10..<210 { let index = n\nif index == 160 { return 3 }\nif index == 161 { return input } }",
        "for n in 10..<1000000000000 { if n == 999999999998 { return 3 }\nif n == 999999999999 { return input } }",
        "for n in 10..<210 { switch n { case 160: return 3\ncase 161: return input } }",
        "for n in 10..<210 { let index = n\nswitch index { case 161: return input\ncase 160: return 3 } }",
        "for n in 2..<4 { if 4 <= n || n < 2 || n > 3 || 2 > n || n >= 4 || n != n { return input } }",
        "for n in 0..<1000000000000 { for m in 2..<4 { if 1000000000000 <= n { return input } } }",
        "for n in 0..<1000000000000 { if 999999999999 < n || 0 > n || 1000000000000 <= n || n >= 1000000000000 || n != n { return input } }",
        "for n in 10..<1000000000000 { if n <= 999999999998 { return 3 }\nif n <= 999999999999 { return input } }",
    ] {
        expect(&program(body), &[]);
    }
    for body in [
        "for n in 2..<4 { if n == 3 { return input } }",
        "for n in 2..<4 { if n != 2 { return input } }",
        "for n in 2..<4 { if n <= 2 { return input } }",
        "for n in 2..<4 { if n =={abs: 1.0} 4 { return input } }",
        "for n in 2..<4 { let m = n + 1\nif m == 4 { return input } }",
        "for n in 2..<4 { for m in n..<(n + 2) { if m == n + 1 { return input } } }",
        "for n in 2..<4 { return if n == 2 { input } else { 3 } }",
        "for n in 0..<100 { for m in 0..<3 { if n == 99 && m == 2 { return input } } }",
        "for n in 0..<1000000000000 { if n == 999999999999 { return input } }",
        "for n in 0..<1000000000000 { if n == 500000000000 { return input } }",
        "for n in 0..<1000000000000 { if 999999999999 <= n { return input } }",
        "for n in 0..<1000000000000 { if n < 1 { return input } }",
        "for n in 0..<1000000000000 { if n > 999999999998 { return input } }",
        "for n in 0..<1000000000000 { if n >= 999999999999 { return input } }",
        "for n in 0..<1000000000000 { if n != 0 { return input } }",
        "for n in 0..<1000000000000 { if 1000000000000 =={abs: 1.0} n { return input } }",
        "for n in 10..<150 { if n == 13 { return 3 }\nif n == 12 { return input } }",
        "for n in 10..<210 { if n == 162 { return 3 }\nif n == 161 { return input } }",
        "for n in 10..<210 { let index = n\nif index == 162 { return 3 }\nif index == 161 { return input } }",
        "for n in 10..<1000000000000 { if n == 999999999999 { return 3 }\nif n == 999999999998 { return input } }",
        "for n in 10..<210 { switch n { case 161: return input\ncase 162: return 3 } }",
        "for n in 10..<210 { let index = n\nswitch index { case 161: return input\ncase 162: return 3 } }",
    ] {
        let line = 6 + body.lines().count();
        expect(&program(body), &[&format!("{line} list.size")]);
    }
}

/// EXPR-16, ERR-12 and TYPE-10: a copy of a fixed range binding through a
/// nullable that a null test proved present keeps the binding's bounds, as
/// a direct copy does, past the passes a range is walked for.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_keeps_the_bounds_of_a_range_copied_through_a_nullable() {
    let program = |body: &str| {
        format!(
            "fn measured(input: i64) -> i64 {{\n\
                 let width = (fn() -> i64 {{\n\
                     {body}\n\
                     return 3\n\
                 }})()\n\
                 var held: list<i64, width>\n\
                 return input\n\
             }}\n"
        )
    };
    let copied = |last: i64| {
        format!(
            "for n in 0..<130 {{ let opt: i64? = n\nif opt != null {{ let index = opt\nif index == {last} {{ return input }} }} }}"
        )
    };
    // The bound is `130`, so no pass has `index == 130`.
    expect(&program(&copied(130)), &[]);
    // `129` is the last pass's.
    let body = copied(129);
    let line = 6 + body.lines().count();
    expect(&program(&body), &[&format!("{line} list.size")]);
}

/// EXPR-16, GEN-5, OPS-12 and TYPE-10: a program-supplied comparison candidate
/// overrides Core's ordering, so the range proof does not assume built-in bounds.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_respects_user_comparison_candidates() {
    let program = |candidate: &str, body: &str| {
        format!(
            "{candidate}\n\
             fn measured(input: i64) -> i64 {{\n\
                 let width = (fn() -> i64 {{\n\
                     {body}\n\
                     return 3\n\
                 }})()\n\
                 var held: list<i64, width>\n\
                 return input\n\
             }}\n"
        )
    };
    for (candidate, body) in [
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 0..<1000000000000 { if 1000000000000 <= n { return input } }",
        ),
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool => false",
            "for n in 0..<1000000000000 { if n <= 999999999999 { return 3 }\nreturn input }",
        ),
        (
            "impl const fn lt_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 2..<4 { if n < 2 { return input } }",
        ),
        (
            "impl const fn gt_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 0..<1000000000000 { if n > 1000000000000 { return input } }",
        ),
        (
            "impl const fn ge_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 0..<1000000000000 { if n >= 1000000000000 { return input } }",
        ),
    ] {
        let line = 7 + body.lines().count();
        expect(&program(candidate, body), &[&format!("{line} list.size")]);
    }
}

/// GEN-43, OPS-12, EXPR-16 and TYPE-10: core's closed comparisons
/// follow compare_ even when a core part writes another body.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_uses_closed_comparisons_across_core_parts() {
    for (part_decl, body) in [
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 2..<4 { if 4 <= n { return input } }",
        ),
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 0..<1000000000000 { if 1000000000000 <= n { return input } }",
        ),
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool => lhs > rhs",
            "for n in 2..<4 { if 4 <= n { return input } }",
        ),
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool => false",
            "for n in 0..<1000000000000 { if n <= 999999999999 { return 3 }\nreturn input }",
        ),
        (
            "impl const fn lt_(lhs: i64, rhs: i64) -> bool => true",
            "for n in 2..<4 { if n < 2 { return input } }",
        ),
        (
            "impl const fn le_(lhs: i64, rhs: i64) -> bool =>\n\
             compare_(lhs, rhs) == CmpResult.greater",
            "for n in 2..<4 { if 4 <= n { return input } }",
        ),
    ] {
        let mut files = hgl_analyser::CORE_FILES.to_vec();
        let core_part = format!("module core part reviewer_order\n{part_decl}\n");
        let caller = format!(
            "module m\n\
             fn measured(input: i64) -> i64 {{\n\
                 let width = (fn() -> i64 {{\n\
                     {body}\n\
                     return 3\n\
                 }})()\n\
                 var held: list<i64, width>\n\
                 return input\n\
             }}\n"
        );
        files.push(("reviewer_order.hgl", &core_part));
        files.push(("m.hgl", &caller));
        let checked = check(&files);
        let findings: Vec<_> = found(&checked);
        assert!(
            findings.is_empty(),
            "{core_part}\n{caller}\n{}",
            checked.report
        );
    }
}

/// OPS-12, EXPR-16 and TYPE-10: the defaults on the selected closed
/// comparison determine the tolerance, independently of its body.
#[test]
fn a_local_list_size_checks_omitted_inner_comparison_defaults() {
    let caller = "module m\n\
                  fn measured(input: i64) -> i64 {\n\
                      let width = (fn() -> i64 {\n\
                          for n in 2..<4 {\n\
                              if n != 4 { return 3 }\n\
                              return input\n\
                          }\n\
                          return 3\n\
                      })()\n\
                      var held: list<i64, width>\n\
                      return input\n\
                  }\n";
    let exact = check(&[("m.hgl", caller)]);
    assert_eq!(found(&exact), Vec::<String>::new(), "{}", exact.report);

    // OPS-12: omitting the options inside ne_ cannot change its own
    // defaults, even when eq_ has different defaults.
    let original = "impl const fn ne_{abs: f64 = 0.0, rel: f64 = 0.0}(lhs: i64, rhs: i64) -> bool";
    let inner = original.replace("ne_", "eq_");
    let body = format!("{original} =>\n    !eq_{{abs: abs, rel: rel}}(lhs, rhs)");
    let mut patched_core: Vec<_> = hgl_analyser::CORE_FILES
        .iter()
        .map(|&(name, text)| (name, text.replace("\r\n", "\n")))
        .collect();
    let patch = |files: &mut [(&str, String)], before: &str, after: &str| {
        let (_, core) = files
            .iter_mut()
            .find(|(_, text)| text.contains(before))
            .unwrap();
        *core = core.replace(before, after);
    };
    patch(
        &mut patched_core,
        &inner,
        &inner.replace("abs: f64 = 0.0", "abs: f64 = 2.0"),
    );
    patch(
        &mut patched_core,
        &body,
        &format!("{original} => !eq_(lhs, rhs)"),
    );
    patched_core.push(("m.hgl", caller.to_string()));
    let inspect = |sources: &[(&str, String)]| {
        let files: Vec<_> = sources
            .iter()
            .map(|(name, text)| (*name, text.as_str()))
            .collect();
        check(&files)
    };
    let exact = inspect(&patched_core);
    assert!(found(&exact).is_empty(), "{}", exact.report);

    // The same tolerance on the selected comparison reaches input.
    patch(
        &mut patched_core,
        original,
        &original.replace("abs: f64 = 0.0", "abs: f64 = 2.0"),
    );
    let checked = inspect(&patched_core);
    assert_eq!(found(&checked), ["10 list.size"], "{}", checked.report);
}

/// EXPR-16 and TYPE-10: an immediate call inside a fixed iteration reads
/// the enclosing bindings from the pass in which it is reached.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_checks_nested_calls_with_reached_range_bindings() {
    let program = |body: &str| {
        format!(
            "fn measured(tick: i64) -> i64 {{\n\
                 let span = (fn() -> i64 {{\n\
                     for idx in 7..<9 {{\n\
                         {body}\n\
                     }}\n\
                     return 2\n\
                 }})()\n\
                 var row: list<i64, span>\n\
                 return tick\n\
             }}\n"
        )
    };
    for selected in [11, 7] {
        let branch = format!("if idx == {selected} {{ return tick }}\nreturn 6");
        let nested = format!("return (fn() -> i64 {{ {branch} }})()");
        let through_parameter = format!(
            "return (fn(n: i64) -> i64 {{\n\
                 let key = n\n\
                 return (fn() -> i64 {{ if key == {selected} {{ return tick }}\nreturn 6 }})()\n\
             }})(idx)"
        );
        for body in [branch, nested, through_parameter] {
            if selected == 11 {
                expect(&program(&body), &[]);
            } else {
                let extent = body.lines().count() + 8;
                expect(&program(&body), &[&format!("{extent} list.size")]);
            }
        }
    }
}

/// CTRL-13, CTRL-15 and TYPE-10: an initializer's reached category is
/// what a later capture or loop binding reads at a fixed range step.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_uses_the_reached_category_of_an_initializer() {
    let program = |body: &str, step: u32| {
        format!(
            "fn measured(input: i64) -> i64 {{\n\
                 let width = (fn() -> i64 {{\n\
                     for step in 3..<5 {{ {} }}\n\
                     return 5\n\
                 }})()\n\
                 var held: list<i64, width>\n\
                 return input\n\
             }}\n",
            body.replace("STEP", &step.to_string()),
        )
    };
    for body in [
        "let width = if step == STEP { input } else { 6 }\nreturn width",
        "let width = if step == STEP { input } else { 6 }\nlet other = width\nreturn other",
        "let items: list<i64, 1> = if step == STEP { [input] } else { [6] }\nfor item in items { return item }",
    ] {
        expect(&program(body, 9), &[]);
        let line = 6 + body.lines().count();
        expect(&program(body, 3), &[&format!("{line} list.size")]);
    }

    let body = "let items: list<i64, 1> = if step == 4 { [input] } else { [6] }\n\
                for item in items { if step == STEP { return item } }";
    expect(&program(body, 3), &[]);
    expect(&program(body, 4), &["8 list.size"]);
}

/// EXPR-3, CTRL-14 and TYPE-10: a reached write can supply a later
/// return, including across passes of a loop or via a live case.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_checks_reached_writes_to_the_returned_binding() {
    let inline = |body| {
        format!(
            "fn measured(input: i64, const fixed: i64) -> i64 {{\n\
             let width = (fn() -> i64 {{ var n = 3\n{body} }})()\n\
             var held: list<i64, width>\n\
             return input\n}}\n"
        )
    };
    // CTRL-14: `n` and `m` hold ordinary values, so a connection assigned to
    // one rejects, and so does a value assigned in a branch that a
    // connection selects. CTRL-15: a loop's condition is no connection.
    let cases: [(&str, &[&str]); 5] = [
        ("n = input + 2\nreturn n", &["4 binding.category"]),
        ("if input > 0 { n = 4 }\nreturn n", &["4 binding.category"]),
        (
            "switch input { case 0: n = 4\ndefault: n = 5 }\nreturn n",
            &["4 binding.category", "5 binding.category"],
        ),
        (
            "while input > n { n += 1 }\nreturn n",
            &["4 connection.as_constant"],
        ),
        (
            "var m = 3\nvar i = 0\nwhile i < 2 { n = m\nm = input\ni += 1 }\nreturn n",
            &["7 binding.category"],
        ),
    ];
    for (body, findings) in cases {
        expect_size_rejected(&inline(body), findings, 4 + body.lines().count());
    }
    let cases: [(&str, &[&str]); 5] = [
        ("n = fixed + 2\nreturn n", &[]),
        ("n = input\nreturn 3", &["4 binding.category"]),
        (
            "switch fixed { case 0: n = 4\ndefault: n = 5 }\nreturn n",
            &[],
        ),
        (
            "while false { n = input }\nreturn n",
            &["4 binding.category"],
        ),
        (
            "var m = 3\nvar i = 0\nwhile i < 2 { n = m\nm = fixed\ni += 1 }\nreturn n",
            &[],
        ),
    ];
    for (body, findings) in cases {
        expect(&inline(body), findings);
    }
}

/// CTRL-15 and UNIT-13: a module constant or checked arithmetic selects
/// one switch case just as its literal does, including through a local.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_uses_the_resolved_value_of_a_switch_selector() {
    let program = |selector: &str, label: &str, argument: &str| {
        format!(
            "const INDEX: i64 = 7\n\
             const SIDE: str = \"west\"\n\
             fn measured(input: i64) -> i64 {{\n\
                 let count = (fn(k: i64) -> i64 {{\n\
                     switch {selector} {{ case {label}: return 3\n\
                                         default: return input }}\n\
                 }})({argument})\n\
                 var held: list<i64, count>\n\
                 return input\n\
             }}\n"
        )
    };
    for (selector, label, argument) in [
        ("INDEX", "7", "0"),
        ("INDEX - 1", "6", "0"),
        ("1 + 2", "3", "0"),
        ("k + INDEX", "9", "1 + 1"),
        ("SIDE", "\"west\"", "0"),
        ("SIDE + \"erly\"", "\"westerly\"", "0"),
    ] {
        expect(&program(selector, label, argument), &[]);
    }
    expect(&program("INDEX - 1", "7", "0"), &["9 list.size"]);

    let aliases = |initializer: &str, selector: &str| {
        format!(
            "const INDEX: i64 = 7\n\
             fn measured(input: i64) -> i64 {{\n\
                 let configured = {initializer}\n\
                 let selected = configured\n\
                 let count = (fn(key: i64) -> i64 {{\n\
                     switch {selector} {{ case 7: return 3\n\
                                         default: return input }}\n\
                 }})(selected)\n\
                 var held: list<i64, count>\n\
                 return input\n\
             }}\n"
        )
    };
    for initializer in ["INDEX", "7", "INDEX + 0"] {
        expect(&aliases(initializer, "key"), &[]);
        expect(&aliases(initializer, "selected"), &[]);
    }
    expect(&aliases("INDEX - 1", "key"), &["10 list.size"]);
    expect(&aliases("input", "key"), &["10 list.size"]);
}

/// CTRL-10, CTRL-15 and EXPR-7: an immutable block value or a known
/// ordinary dictionary entry can select the reached case.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_list_size_resolves_ordinary_block_and_dictionary_selectors() {
    let selector = |before: &str, value: &str| {
        format!(
            "const NUMBER: i64 = 8\n\
             const WORDS: dict<str, i64> = {{\"primary\": 8, \"secondary\": 9}}\n\
             const NUMBERS: dict<i64, i64> = {{0: 8, 1: 9}}\n\
             fn measured(input: i64) -> i64 {{\n\
                 let first = {before}\n\
                 let second = first + 1\n\
                 let width = (fn() -> i64 {{\n\
                     switch {value} {{ case 7: return 3\n\
                                      default: return input }}\n\
                 }})()\n\
                 var held: list<i64, width>\n\
                 return input\n\
             }}\n"
        )
    };
    for value in [
        "NUMBER - 2",
        "{ let item = NUMBER - 2\nitem }",
        "WORDS[\"primary\"] - 2",
        "NUMBERS[0] - 2",
    ] {
        expect(&selector(value, "second"), &[]);
    }
    expect(
        &selector("WORDS[\"secondary\"] - 2", "second"),
        &["12 list.size"],
    );
    expect(&selector("NUMBERS[input] - 2", "second"), &["12 list.size"]);
}

/// TYPE-10 and FN-17: a static callback can still capture a connection.
/// Report the instance that supplies the live callback and keep the
/// capture-free and ordinary named callbacks admissible.
#[test]
fn a_local_list_size_rechecks_static_callback_captures() {
    expect(
        concat!(
            "const fn count(x: i64) -> i64 => x + 1\n",
            "fn relay(f: const fn(i64) -> i64, input: i64) -> i64 {\n",
            "    let width = f(2)\n",
            "    var held: tuple<str, list<i64, width>>\n",
            "    return input\n",
            "}\n",
            "fn forwarded(f: const fn(i64) -> i64, n: i64) -> i64 => relay(f, n)\n",
            "fn captured(n: i64) -> i64 => forwarded(fn(x) => x + n, n)\n",
            "fn direct(n: i64) -> i64 => relay(fn(x) => x + n, n)\n",
            "fn named(n: i64) -> i64 => relay(count, n)\n",
            "fn capture_free(n: i64) -> i64 => relay(fn(x) => x + 1, n)\n",
        ),
        &["9 list.size", "10 list.size"],
    );
}

/// TYPE-10 and GEN-7: the same extent can take its category from the
/// operator candidate chosen for the concretely supplied type.
#[test]
fn a_local_list_size_rechecks_the_selected_operator_category() {
    expect(
        concat!(
            "operator length_of<T>(x: T) -> i64\n",
            "impl const fn length_of(x: i64) -> i64 => 2\n",
            "impl fn length_of(x: str) -> i64 { when modified(x) { return 3 } }\n",
            "fn relay<T>(const x: T, n: i64) -> i64 requires T in {i64, str} {\n",
            "    let width = length_of(x)\n",
            "    var held: list<i64, width>\n",
            "    return n\n",
            "}\n",
            "fn dynamic(n: i64) -> i64 => relay(\"q\", n)\n",
            "fn ordinary(n: i64) -> i64 => relay(1, n)\n",
        ),
        &["10 list.size"],
    );
}

/// A constant's type may name a constant, as a list's size: the one
/// reader follows it with the constants it is following, so that one
/// whose type names itself is `constant.cycle` and ends (UNIT-13). A
/// list an operator's option is given is read as a value of the type
/// the candidate declares (GEN-6, EXPR-5): `[1]` of a `list<f64>` is
/// `[1.0]`. OPS-2: "`==` and `!=` compare two values of one type", so
/// `1m == 60` is no constant this compiler works out.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_constant_in_a_type_an_option_and_an_equality_are_read_in_context() {
    let checked = module("const A: list<i64, A> = []\n");
    assert!(
        found(&checked).contains(&"2 constant.cycle".to_string()),
        "{}",
        checked.report
    );
    let shared = concat!(
        "const B: list<i64, C> = [1]\n",
        "const C: i64 = 1\n",
        "struct Sized<const X: list<i64, 1>> { v: i64 }\n",
        "struct BBox<const F: bool> { v: i64 }\n",
        "operator pick(value: i64) -> i64\n",
        "impl const fn pick<const X: list<f64> = [2.0]>(value: i64) -> i64 requires X == [1.0] => value\n",
        "const fn s(x: Sized<B>) -> i64 => 1\n",
    );
    expect(
        &format!("{shared}const fn a() -> i64 => pick(1, X: [1])\n"),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => pick(1, X: [2])\n\
             const fn b(x: BBox<1m == 60>) -> i64 => 1\n"
        ),
        &["9 operator.no_candidate", "10 generic.argument_constant"],
    );
}

/// TYPE-14: a constant of a `T?` that is no null is a value of a place
/// of that `T?`, and of no place of a `T`. "It does not make null an
/// admitted value of unqualified T": core's `+`, `-`, `<` take no
/// `T?` operand, and an operation on one is worked out to nothing. `==`
/// and `!=` compare two of a `T?`, `null` with a `T` among them.
#[test]
fn a_nullable_constant_is_a_value_of_its_nullable_type() {
    let shared = concat!(
        "const A: i64? = 1\n",
        "struct Box<const X: i64?> { v: i64 }\n",
        "struct IBox<const X: i64> { v: i64 }\n",
        "struct Flag<const X: bool> { v: i64 }\n",
    );
    expect(
        &format!(
            "{shared}const fn a(x: Box<A>) -> Box<1> => x\n\
             const fn b(x: Flag<(A == 1)>, y: Flag<(A != null)>) -> Flag<true> => y\n\
             const fn c(x: Flag<(1 == null)>) -> Flag<false> => x\n\
             const fn d<const N: i64?>(x: Flag<(N == null)>) -> Flag<(N == null)> => x\n\
             const fn e(x: Flag<true>) -> Flag<true> => d<null>(x)\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a(x: IBox<A>) -> i64 => 1\n\
             const fn b(x: IBox<(1 + A)>) -> IBox<2> => x\n\
             const fn c(x: Box<(-A)>) -> i64 => 1\n\
             const fn d(x: Flag<(A < 2)>) -> i64 => 1\n\
             const fn e<const N: i64?>(x: Flag<(N == null)>) -> Flag<(N == null)> => x\n\
             const fn f(x: Flag<true>) -> Flag<true> => e<1>(x)\n"
        ),
        &[
            "6 type.mismatch",
            "7 generic.argument_constant",
            "8 generic.argument_constant",
            "9 generic.argument_constant",
            "11 type.mismatch",
            "11 type.mismatch",
        ],
    );
}

/// TYPE-5, LEX-9, UNIT-13, GEN-8c: a supplied reserved-word field keeps
/// its value when read as a constant generic argument.
#[test]
fn keyed_keyword_fields_keep_their_constant_values() {
    expect(
        concat!(
            "struct Limits {\n",
            "    if: i64 = 99\n",
            "    return: i64?\n",
            "    max: i64\n",
            "}\n",
            "const C: Limits = {if: 1, return: 7, max: 2}\n",
            "struct IntBox<const N: i64> { v: i64 }\n",
            "struct OptBox<const N: i64?> { v: i64 }\n",
            "const fn first(x: IntBox<C.if>) -> IntBox<1> => x\n",
            "const fn second(x: OptBox<C.return>) -> OptBox<7> => x\n",
            "const fn third(x: IntBox<C.max>) -> IntBox<2> => x\n",
        ),
        &[],
    );
}

/// GEN-6: "An option the call omits takes its candidate's default",
/// read as a value of the option's type (EXPR-5): integer literals past
/// 2^53 joined by `+` where an `f64` is expected are `f64` arithmetic.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_candidates_default_is_read_as_its_options_type() {
    expect(
        concat!(
            "operator scaled(value: i64) -> i64\n",
            "impl const fn scaled<const X: f64 = 9007199254740993 + 0>(value: i64) -> i64 => value\n",
            "const fn uses() -> i64 => scaled(1)\n",
        ),
        &[],
    );
    // An option the call gives is read as a value of the type the
    // candidate declares, in the same way: `X: 2` of an `f64` is `2.0`.
    let given = |option: &str| {
        format!(
            "operator picked(value: i64) -> i64\n\
             impl const fn picked<const X: f64>(value: i64) -> i64 requires X == 2.0 => value\n\
             const fn uses() -> i64 => picked(1, X: {option})\n"
        )
    };
    expect(&given("2"), &[]);
    expect(&given("3"), &["4 operator.no_candidate"]);
}

/// TYPE-7: "Enum members are distinct typed constants": a member is one
/// of its enum, kept with it where its place's type says nothing of the
/// enum, `any`. There `.member` names none: "With no enum type
/// expected, `.member` rejects".
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_member_keeps_its_enum() {
    let shared = concat!(
        "enum A { x }\n",
        "enum B { x }\n",
        "struct Box<const X: any> { v: i64 }\n",
    );
    expect(
        &format!("{shared}const fn a(b: Box<A.x>) -> Box<A(0)> => b\n"),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a(b: Box<A.x>) -> Box<B.x> => b\n\
             const fn d(b: Box<.x>) -> i64 => 1\n\
             const fn e(b: Box<[.x]>) -> i64 => 1\n\
             const fn f(b: Box<(1, .x)>) -> i64 => 1\n"
        ),
        &[
            "5 type.mismatch",
            "6 enum.context_type",
            "7 enum.context_type",
            "8 enum.context_type",
        ],
    );
    let checked = module(&format!(
        "{shared}const fn a(x: Box<A.x>, y: Box<B.x>) -> i64 => 1\n"
    ));
    let keys: Vec<Option<String>> = parameter_types(&checked, "a")
        .iter()
        .map(|ty| match ty {
            Type::Named { arguments, .. } => match arguments.as_slice() {
                [Argument::Constant(constant)] => constant.value.key(),
                _ => None,
            },
            _ => None,
        })
        .collect();
    // TYPE-8: the key records the box's type and its qualified member.
    assert_ne!(keys[0], keys[1]);
    for (key, member) in keys.iter().zip(["m::A.x", "m::B.x"]) {
        let key = key.as_ref().unwrap();
        assert!(
            key.starts_with("any<") && key.ends_with(&format!(">({member})")),
            "{key}"
        );
    }
}

/// Siblings of the member's enum and the list's size: a member
/// constructed from a generic value parameter is of its enum too, and a
/// named list constant is held to the size its place expects, under a
/// `?` too, and at any depth (TYPE-7, TYPE-10).
#[test]
fn a_constructed_members_enum_and_a_named_lists_size_count() {
    let shared = concat!(
        "enum A { x }\n",
        "enum B { x }\n",
        "struct Box<const X: any> { v: i64 }\n",
        "struct Sized<const X: list<i64, 3>?> { v: i64 }\n",
        "const TWO: list<i64, 2>? = [1, 2]\n",
        "const THREE: list<i64, 3>? = [1, 2, 3]\n",
        "const NESTED: list<list<i64>> = [[1, 2]]\n",
        "struct Deep<const X: list<list<i64, 3>>> { v: i64 }\n",
        "struct Pairs<const X: list<tuple<i64, list<i64, 2>>>> { v: i64 }\n",
        "const PAIRS: list<tuple<i64, list<i64>>> = [(1, [1, 2])]\n",
        "const SHORT: list<i64>? = [1, 2]\n",
    );
    expect(
        &format!(
            "{shared}const fn f<const N: i64>(b: Box<A(N)>) -> Box<A(N)> => b\n\
             const fn g(s: Sized<THREE>) -> i64 => 1\n\
             const fn h(s: Pairs<PAIRS>) -> i64 => 1\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn f<const N: i64>(b: Box<A(N)>) -> Box<B(N)> => b\n\
             const fn g(s: Sized<TWO>) -> i64 => 1\n\
             const fn h(s: Deep<NESTED>) -> i64 => 1\n\
             const fn short(s: Sized<SHORT>) -> i64 => 1\n"
        ),
        &[
            "13 type.mismatch",
            "14 type.mismatch",
            "15 type.mismatch",
            "16 type.mismatch",
        ],
    );
    // TYPE-10, UNIT-13: sharing a struct by name keeps list lengths,
    // including a later row whose length differs from the first.
    let rows = concat!(
        "struct S { n: i64 }\n",
        "const ROWS: list<S> = [S(n: 1)]\n",
        "const GRID: list<list<S>> = [[S(n: 2), S(n: 3)], ROWS]\n",
        "struct Sized<const X: list<S, 2>> { v: i64 }\n",
        "struct Deep<const X: list<list<S, 2>>> { v: i64 }\n",
        "struct Single<const X: list<S, 1>> { v: i64 }\n",
    );
    expect(
        &format!(
            "{rows}const fn good(s: Single<ROWS>) -> i64 => 1\n\
             const fn short(s: Sized<ROWS>) -> i64 => 1\n\
             const fn uneven(s: Deep<GRID>) -> i64 => 1\n"
        ),
        &["9 type.mismatch", "10 type.mismatch"],
    );
}

/// A list or a tuple whose elements' types are not known keeps its
/// shape: `[]` is no `i64` (EXPR-5). An equality of two types is no
/// constant `false`: OPS-2, "`==` and `!=` compare two values of one
/// type", and two enums' members are of two (TYPE-7). An implied
/// member, alone or in a list or a tuple, is of the enum of the value
/// beside it, and is no member of none. A comparison of lists or tuples
/// holding a generic value parameter is worked out once it is given.
#[test]
fn a_collections_shape_and_an_equalitys_operands_count() {
    let shared = concat!(
        "enum A { x, y }\n",
        "enum B { x }\n",
        "struct IBox<const X: i64> { v: i64 }\n",
        "struct LBox<const X: list<i64>> { v: i64 }\n",
        "struct Flag<const X: bool> { v: i64 }\n",
    );
    expect(
        &format!(
            "{shared}const fn f(x: LBox<[]>, y: Flag<(A.x == A.x)>, z: Flag<([A.x] != [A.x])>) -> i64 => 1\n\
             const fn g(x: Flag<(1 == 1.0)>, y: Flag<(A.x != .y)>) -> Flag<true> => x\n\
             const fn h<const M: A>(x: Flag<(M == .x)>) -> i64 => 1\n\
             const fn m<const N: i64>(x: Flag<(N == 1.0)>, y: Flag<(N != null)>) -> i64 => 1\n\
             const fn i(x: Flag<([A.x] == [.x])>, y: Flag<((.y, 1) != (A.x, 1))>) -> Flag<true> => y\n\
             const fn j<const N: i64>(x: Flag<([N] == [1])>) -> Flag<([N] == [1])> => x\n\
             const fn k(x: Flag<true>, y: Flag<false>) -> Flag<false> => j<2>(y)\n\
             const fn l(x: Flag<true>) -> Flag<true> => j<1>(x)\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn f(x: IBox<[]>) -> i64 => 1\n\
             const fn g(x: IBox<[1, \"a\"]>) -> i64 => 1\n\
             const fn h(x: IBox<(1, [])>) -> i64 => 1\n\
             const fn i(x: Flag<(A.x == B.x)>) -> i64 => 1\n\
             const fn j(x: Flag<([A.x] != [B.x])>) -> i64 => 1\n\
             const fn k(x: Flag<(.x == .x)>) -> i64 => 1\n\
             const fn l(x: Flag<(A.x == .z)>) -> i64 => 1\n\
             const fn m(x: Flag<(.y != A.x)>) -> Flag<false> => x\n\
             const fn n(x: Flag<([.x] == [.x])>) -> i64 => 1\n\
             const fn o(x: Flag<([.x] != [])>) -> i64 => 1\n\
             const fn p(x: Flag<([A.x] == [.z])>) -> i64 => 1\n\
             const fn q<const N: i64>(x: Flag<((N, 1) == (1, 1))>) -> Flag<((N, 1) == (1, 1))> => x\n\
             const fn r(x: Flag<true>) -> Flag<true> => q<2>(x)\n\
             const fn s<const N: i64>(x: Flag<(N == \"a\")>) -> i64 => 1\n\
             const fn t<const M: A>(x: Flag<(M == B.x)>) -> i64 => 1\n"
        ),
        &[
            "7 type.mismatch",
            "8 type.mismatch",
            "9 type.mismatch",
            "10 generic.argument_constant",
            "11 generic.argument_constant",
            "12 generic.argument_constant",
            "13 generic.argument_constant",
            "14 type.mismatch",
            "15 generic.argument_constant",
            "16 generic.argument_constant",
            "17 generic.argument_constant",
            "19 type.mismatch",
            "19 type.mismatch",
            "20 generic.argument_constant",
            "21 generic.argument_constant",
        ],
    );
}

/// EXPR-6: "Boolean connectives short-circuit left to right": the
/// right operand of `false &&` and of `true ||` is not needed where it
/// is a parameter not yet given its value, or fails when it is
/// evaluated, `1 // 0 == 0`. "The operands of `&&`, `||`, and `!` are
/// bools", that one too. One otherwise not worked out leaves the
/// connective not worked out: it may be of no type, `1 + "a"`.
#[test]
fn a_boolean_connective_short_circuits() {
    let shared = "struct Flag<const X: bool> { v: i64 }\n";
    expect(
        &format!(
            "{shared}const fn a<const N: bool>(x: Flag<(false && N)>) -> Flag<false> => x\n\
             const fn b<const N: bool>(x: Flag<(true || N)>) -> Flag<true> => x\n\
             const fn c(x: Flag<(false && (1 // 0 == 0))>) -> Flag<false> => x\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a(x: Flag<(false && (1 + \"a\" == 0))>) -> i64 => 1\n\
             const fn b(x: Flag<(false && 1)>) -> i64 => 1\n\
             const fn c(x: Flag<(false && (1 // 0))>) -> i64 => 1\n\
             const fn d(x: Flag<(true || \"a\")>) -> i64 => 1\n\
             const fn e<const N: i64>(x: Flag<(false && N)>) -> i64 => 1\n"
        ),
        &[
            "3 generic.argument_constant",
            "4 generic.argument_constant",
            "5 generic.argument_constant",
            "6 generic.argument_constant",
            "7 generic.argument_constant",
        ],
    );
}

/// OPS-10, ERR-9: displacing a date starts at midnight. A known result
/// outside the civil datetime range fails at the constant declaration.
#[test]
fn a_date_displacement_is_checked_at_midnight() {
    expect(
        "const FIRST: civil_datetime = @0001-01-01 - 0us\n\
         const LAST: civil_datetime = 1us + @9999-12-31\n\
         const fn take<const at: civil_datetime>() -> bool requires at == @0001-01-01T00:00 => true\n\
         const fn at_midnight() -> bool => take<FIRST>()\n\
         const fn take_last<const at: civil_datetime>() -> bool \
         requires at == @9999-12-31T00:00:00.000001 => true\n\
         const fn one_microsecond_later() -> bool => take_last<LAST>()\n\
         const BAD: civil_datetime = @0001-01-01 - 1us\n\
         const LATE: civil_datetime = @9999-12-31 + 1d\n",
        &["8 constant.failure", "9 constant.failure"],
    );
}

/// OPS-5, EXPR-20, ERR-9: a configured Boolean link evaluates both
/// operands, while EXPR-6 lets the plain link skip its right operand.
#[test]
fn a_configured_boolean_link_keeps_operand_failures() {
    expect(
        "impl const fn or_{strict: bool}(lhs: bool, rhs: bool) -> bool => lhs\n\
         const OK: bool = true || (1 // 0 > 0)\n\
         const BAD: bool = true ||{strict: true} (1 // 0 > 0)\n\
         const LEFT: bool = (1 // 0 > 0) ||{strict: true} true\n",
        &["4 constant.failure", "5 constant.failure"],
    );
}

/// TYPE-7, ERR-12: a constructor takes an `i64` or `str`, reading a
/// nullable argument's payload. An enum member number requires an `i64`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_enum_construction_takes_an_integer_or_a_string() {
    let shared = concat!(
        "enum Mode { fast, slow }\n",
        "const A: i64? = 0\n",
        "const B: i64 = 1\n",
        "struct Box<const X: Mode> { v: i64 }\n",
    );
    expect(
        &format!(
            "{shared}const fn a(x: Box<Mode(B)>, y: Box<Mode(\"slow\")>) -> Box<Mode.slow> => y\n\
             const fn b(x: Box<Mode(1 + 0)>) -> Box<Mode.slow> => x\n\
             const fn c<const N: i64>(x: Box<Mode(N)>) -> Box<Mode(N)> => x\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a(x: Box<Mode(A)>) -> Box<Mode.fast> => x\n\
             const fn c<const N: i64?>(x: Box<Mode(N)>) -> Box<Mode(N)> => x\n"
        ),
        &[],
    );
    expect(
        &format!("{shared}const fn b(x: Box<Mode(1.0)>) -> i64 => 1\n"),
        &["6 generic.argument_constant"],
    );
    // An enum member's number is an `i64`, and no `i64?`.
    expect(
        &format!("{shared}enum E {{ a = A, b = B }}\n"),
        &["6 enum.value"],
    );
    expect(&format!("{shared}enum E {{ a = B, b = 2 }}\n"), &[]);
}

// ---- The review of #218 ----

/// GEN-7: a generic body "is judged once, where it is declared, by what
/// its `requires` states, and never again for the generic arguments a
/// call of it gives" (hhenson/hgl_spec#144: so is a call in it of another
/// generic function). A call that passes on a generic value parameter of
/// its own, `one_only<Y>`, holds where the body states enough: `requires
/// Y == 1.0` binds `Y` (GEN-3), and a membership whose every member makes
/// the callee's `requires` hold, at any depth, in a value function, a
/// graph, an operator's candidate and one a named operator requirement is
/// answered by, of a type as of a value. A call of the body is then held
/// to the body's own `requires` (GEN-3: "A call of a function whose
/// `requires` does not hold with the generic arguments the call resolves
/// is rejected"). A struct a type the body writes applies is told for
/// each instance. Where the body states nothing, or a membership with a
/// member the callee does not admit, it rejects where it is declared.
/// "Not told" is never "holds": a constant this compiler does not work
/// out, by a generic function's call, is rejected.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requires_is_told_where_a_passed_on_parameter_is_given() {
    let shared = concat!(
        "const fn one_only<const X: f64>(v: f64) -> f64 requires X == 1.0 => v * X\n",
        "const fn outer<const Y: f64>(v: f64) -> f64 requires Y == 1.0 => one_only<Y>(v)\n",
        "const fn outer2<const Z: f64>(v: f64) -> f64 requires Z == 1.0 => outer<Z>(v)\n",
        "fn temporal_outer<const Y: f64>(v: f64) -> f64 requires Y == 1.0 => one_only<Y>(v)\n",
        "const fn int_only<const X: i64>(v: i64) -> i64 requires X == 1 => v * X\n",
        "const fn int_outer<const Y: i64>(v: i64) -> i64 requires Y in {1} => int_only<Y>(v)\n",
        "const fn two<T>(x: T) -> T => x\n",
        "const C: f64 = two(2.0)\n",
        "struct FBox<const X: f64> { v: i64 }\n",
        "const fn not_two<T>(x: T) -> i64 requires !(T == FBox<2.0>) => 1\n",
        "const fn wrap<const X: f64>(fb: FBox<X>) -> i64 requires X in {1.0, 3.0} => not_two(fb)\n",
    );
    expect(
        &format!(
            "{shared}const fn a() -> f64 => outer<1.0>(5.0) + outer2<1.0>(5.0)\n\
             fn b(v: f64) -> f64 => temporal_outer<1.0>(v)\n\
             const fn c() -> i64 => int_outer<1>(5) + wrap(FBox<1.0>(v: 1))\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> f64 => outer<2.0>(5.0)\n\
             const fn b() -> f64 => outer2<2.0>(5.0)\n\
             fn c(v: f64) -> f64 => temporal_outer<2.0>(v)\n\
             const fn d() -> i64 => int_outer<2>(5)\n\
             const fn e() -> f64 => one_only<C>(1.0)\n\
             const fn f() -> i64 => wrap(FBox<2.0>(v: 1))\n\
             const fn only_two<T>(x: T) -> i64 requires T == FBox<2.0> => 1\n\
             const fn g() -> i64 => only_two(FBox<C>(v: 1))\n\
             operator unwrap<T>(boxed: T) -> i64\n\
             impl const fn unwrap<const X: f64>(boxed: FBox<X>) -> i64 requires X == 2.0 => only_two(boxed)\n\
             const fn h() -> i64 => unwrap(FBox<1.0>(v: 1))\n\
             const fn k() -> i64 => unwrap(FBox<2.0>(v: 1))\n\
             struct Only<T> requires T == FBox<2.0> {{ v: i64 }}\n\
             struct Outer<const X: f64> {{ held: Only<FBox<X>>? }}\n\
             const fn m() -> Outer<1.0> => Outer<1.0>(held: null)\n\
             const fn n() -> Outer<2.0> => Outer<2.0>(held: null)\n\
             const fn relay<T>(x: T) -> i64 requires unwrap(T) -> i64 => unwrap(x)\n\
             const fn o() -> i64 => relay(FBox<1.0>(v: 1))\n\
             const fn p() -> i64 => relay(FBox<2.0>(v: 1))\n"
        ),
        &[
            "13 requires.unmet",
            "14 requires.unmet",
            "15 requires.unmet",
            "16 requires.unmet",
            "17 requires.unmet",
            "18 requires.unmet",
            "20 requires.unmet",
            // No candidate of `unwrap` is for `FBox<1.0>` (GEN-6).
            "23 operator.no_candidate",
            // The result's type and the construction each apply it.
            "27 requires.unmet",
            "27 requires.unmet",
            "30 requires.unmet",
        ],
    );
    // Rejected where they are declared: nothing stated, a member the
    // callee does not admit, in a value function and a graph, and a
    // candidate that states nothing.
    expect(
        &format!(
            "{shared}const fn bare<const Y: f64>(v: f64) -> f64 => one_only<Y>(v)\n\
             const fn wider<const Y: f64>(v: f64) -> f64 requires Y in {{1.0, 2.0}} => one_only<Y>(v)\n\
             fn temporal_bare<const Y: f64>(v: f64) -> f64 => one_only<Y>(v)\n\
             const fn wrapped<const X: f64>(fb: FBox<X>) -> i64 => not_two(fb)\n"
        ),
        &[
            "13 requires.unmet",
            "14 requires.unmet",
            "15 requires.unmet",
            "16 requires.unmet",
        ],
    );
}

/// GEN-13: "Where the instances of one declaration never end when the
/// program is compiled, the program rejects ... an implementation has a
/// bound on the instances of one declaration, and rejects the program
/// where they pass it" (`generic.instance_limit`, proposed). Every body
/// that passes its generic parameters on is followed, each instance once,
/// and no further than this compiler follows: two calls of itself at each
/// level, with new arguments each time, make instances without end. A
/// call in a generic body of another generic function is judged where
/// the body is declared, by what the body states (GEN-7;
/// hhenson/hgl_spec#144): `grow` states nothing of `N` that makes `need`'s
/// `requires` hold, and is rejected there.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn the_instances_a_call_makes_are_followed_within_a_bound() {
    let shared = concat!(
        "const fn need<const N: i64>(v: i64) -> i64 requires N in {1, 2, 3} => v\n",
        "const fn free<const N: i64>(v: i64) -> i64 => free<N * 2>(v) + free<N * 2 + 1>(v)\n",
        "const fn every<const N: i64>(v: i64) -> i64 requires N == N => v\n",
        "const fn spin<const N: i64>(v: i64) -> i64 => every<N>(v) + spin<N * 2>(v) + spin<N * 2 + 1>(v)\n",
    );
    expect(
        &format!("{shared}const fn a() -> i64 => free<1>(1)\n"),
        &["6 generic.instance_limit"],
    );
    // An instance whose arguments grow is followed no further than they
    // may be held: `S + S` doubles a string at each level.
    expect(
        &format!(
            "{shared}const fn same_text<const S: str>(v: i64) -> i64 requires S == S => v\n\
             const fn doubled<const S: str>(v: i64) -> i64 => same_text<S>(v) + doubled<S + S>(v)\n\
             const fn a() -> i64 => doubled<\"x\">(1)\n"
        ),
        &["8 generic.instance_limit"],
    );
    // One instance made from many calls is followed once: four thousand
    // and more calls of `wrap<1>` are one instance of it, whose
    // `requires` holds.
    let calls: String = (0..4100)
        .map(|index| format!("const fn c{index}() -> i64 => wrap<1>(1)\n"))
        .collect();
    expect(
        &format!(
            "{shared}const fn wrap<const N: i64>(v: i64) -> i64 requires N == 1 => need<N>(v)\n{calls}"
        ),
        &[],
    );
    // A `requires` beside a constant not worked out is told by what the
    // body binds: `B` settles it whatever `C` is.
    expect(
        &format!(
            "{shared}const fn two() -> f64 => 2.0\n\
             const C: f64 = two()\n\
             const fn either<const A: f64, const B: f64>(v: i64) -> i64 requires A == 1.0 || B == 2.0 => v\n\
             const fn pass<const X: f64>(v: i64) -> i64 requires X == 2.0 => either<C, X>(v)\n\
             const fn a() -> i64 => pass<2.0>(1)\n\
             const fn b() -> i64 => pass<3.0>(1)\n"
        ),
        &["11 requires.unmet"],
    );
    expect(
        &format!(
            "{shared}const fn grow<const N: i64>(v: i64) -> i64 => need<N>(v) + grow<N * 2>(v) + grow<N * 2 + 1>(v)\n\
             const fn a() -> i64 => grow<1>(1)\n\
             const fn b() -> i64 => spin<1>(1)\n"
        ),
        &[
            "6 requires.unmet",
            "7 generic.instance_limit",
            "8 generic.instance_limit",
        ],
    );
}

/// GEN-3: a `requires` "may use type/category membership, equalities,
/// the membership of a constant in a set of constants": of two generic
/// value parameters too, `N == M` and `N in {M, 5}`, each told by the one
/// comparison. "under negation/disjunction it only tests
/// already-resolved data": a type equality has the same three answers as
/// a constant's: `!(T == FBox<2.0>)` is not told of an `FBox<X>` while
/// `X` is not given, and a body that calls `not_two` so states what
/// tells it, `requires X in {1.0, 3.0}` (GEN-7; see
/// `a_requires_is_told_where_a_passed_on_parameter_is_given`).
#[test]
fn a_requires_compares_two_options_and_a_type_in_three_answers() {
    let shared = concat!(
        "enum Mode { fast, slow }\n",
        "struct FBox<const X: f64> { v: i64 }\n",
        "const fn same_size<const N: i64, const M: i64>(v: i64) -> i64 requires N == M => v\n",
        "const fn modes<const A: Mode, const B: Mode>(v: i64) -> i64 requires A == B => v\n",
        "const fn within<const N: i64, const M: i64>(v: i64) -> i64 requires N in {M, 5} => v\n",
        "const fn not_two<T>(x: T) -> i64 requires !(T == FBox<2.0>) => 1\n",
        "const fn outer<const X: f64>(fb: FBox<X>) -> i64 requires X in {1.0, 3.0} => not_two(fb)\n",
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => same_size<1, 1>(1) + modes<.fast, .fast>(1)\n\
             const fn b() -> i64 => within<5, 2>(1) + within<2, 2>(1)\n\
             const fn c() -> i64 => outer(FBox<1.0>(v: 1)) + not_two(FBox<1.0>(v: 1))\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => same_size<1, 2>(1)\n\
             const fn b() -> i64 => modes<.fast, .slow>(1)\n\
             const fn c() -> i64 => within<1, 2>(1)\n\
             const fn e() -> i64 => not_two(FBox<2.0>(v: 1))\n"
        ),
        &[
            "9 requires.unmet",
            "10 requires.unmet",
            "11 requires.unmet",
            "12 requires.unmet",
        ],
    );
}

/// UNIT-13: "The same value is not `==` ...: `-0.0` and `0.0` are two
/// constants, though `-0.0 == 0.0`, and any two NaNs, `0.0 / 0.0` among
/// them, are one constant, though `==` holds for no NaN." GEN-3: "with
/// `const k: f64`, `requires k == 0.0` holds where `k` is `-0.0`".
/// NUM-3's true division "defaults to the `ieee` zero policy ... zero
/// divided by zero produces NaN", which is a constant.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_constant_is_its_value_and_a_comparison_the_languages() {
    let shared = concat!(
        "struct Scaled<const X: f64> { v: i64 }\n",
        "const fn z<const X: f64>(v: f64) -> f64 requires X == 0.0 => v\n",
    );
    expect(
        &format!(
            "{shared}const fn a(x: Scaled<0.0>) -> Scaled<0.00> => x\n\
             const fn b(x: Scaled<-0.0>) -> Scaled<-(0.0)> => x\n\
             const fn c() -> f64 => z<-0.0>(1.0) + z<0.0>(1.0)\n\
             const NAN: f64 = 0.0 / 0.0\n\
             const fn d(t: Scaled<NAN>) -> Scaled<0.0 / 0.0> => t\n"
        ),
        &[],
    );
    // NUM-5: "NaN is neither equal nor close to any value, including
    // itself", and an ordering of one is false: a comparison the program
    // makes of a NaN constant is the language's.
    expect(
        &format!(
            "{shared}struct Flag<const X: bool> {{ v: i64 }}\n\
             const NAN: f64 = 0.0 / 0.0\n\
             const fn a(x: Flag<(0 == NAN)>, y: Flag<(NAN == NAN)>) -> Flag<false> => x\n\
             const fn b(x: Flag<(NAN < 1.0)>, y: Flag<(1 >= NAN)>) -> Flag<false> => y\n\
             const fn c(x: Flag<(NAN != NAN)>, y: Flag<(0 != NAN)>) -> Flag<true> => y\n\
             const fn d(x: Flag<(0 == NAN)>) -> Flag<true> => x\n"
        ),
        &["9 type.mismatch"],
    );
    expect(
        &format!(
            "{shared}const fn a(x: Scaled<-0.0>) -> Scaled<0.0> => x\n\
             const fn b(x: Scaled<0.0>) -> Scaled<-0.0> => x\n"
        ),
        &["4 type.mismatch", "5 type.mismatch"],
    );
}

/// TYPE-7: "With no enum type expected, `.member` rejects", and a member
/// its enum does not have is no value of it. GEN-13: a generic value
/// parameter's default is a value of the type the call gives the
/// parameter: `.slow`, the default of a `const X: T`, is held to each
/// call's and each construction's `T`.
#[test]
fn an_implied_member_default_is_held_to_the_type_given() {
    let shared = concat!(
        "enum Mode { fast, slow }\n",
        "const fn pick<T, const X: T = .slow>(v: T) -> T => X\n",
        "const fn missing<T, const X: T = .medium>(v: T) -> T => X\n",
        "struct TB<T, const X: T = .slow> { v: T }\n",
    );
    expect(
        &format!(
            "{shared}const fn a() -> Mode => pick(Mode.fast)\n\
             const fn b(v: Mode) -> Mode => TB(v: v).v\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => pick(1)\n\
             const fn b() -> Mode => missing(Mode.fast)\n\
             const fn c(v: i64) -> i64 => TB(v: v).v\n"
        ),
        &["6 type.mismatch", "7 type.mismatch", "8 type.mismatch"],
    );
}

/// UNIT-13: "a failure in evaluating it is a required-constant failure
/// (ERR-9)", and ERR-9: "Required constant failures reject where
/// specified": a constant whose `i64` arithmetic leaves the `i64`s
/// (NUM-2) or divides by zero under `.fail` (NUM-12) is rejected where
/// it is declared, and its uses say nothing more. A constant this
/// compiler does not work out is not taken as known where a generic
/// value argument needs it (GEN-8), as the same expression written in
/// place is not. A sum of any length the parser builds a tree for is
/// worked out.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_constant_that_fails_is_rejected_where_it_is_declared() {
    let shared = concat!(
        "struct IBox<const X: i64> { v: i64 }\n",
        "struct FBox<const X: f64> { v: i64 }\n",
    );
    let forty = vec!["1"; 40].join(" + ");
    let four_hundred = vec!["1"; 400].join(" + ");
    expect(
        &format!(
            "{shared}const FORTY: i64 = {forty}\n\
             const fn b(t: IBox<FORTY>) -> IBox<40> => t\n\
             const fn c(t: list<i64, FORTY>) -> list<i64, 40> => t\n\
             const MANY: i64 = {four_hundred}\n\
             const fn d(t: IBox<MANY>) -> IBox<400> => t\n"
        ),
        &[],
    );
    // EXPR-6: "Boolean connectives short-circuit left to right": the
    // right operand of `false &&` and of `true ||` is not evaluated, so
    // its failure is none, and the connective is the left operand.
    expect(
        &format!(
            "{shared}struct Flag<const X: bool> {{ v: i64 }}\n\
             const NO: bool = false && (1 // 0 == 0)\n\
             const YES: bool = true || (9223372036854775807 + 1 > 0)\n\
             const fn a(x: Flag<NO>, y: Flag<YES>) -> Flag<false> => x\n\
             const fn b(y: Flag<YES>) -> Flag<true> => y\n"
        ),
        &[],
    );
    let failed = module(&format!(
        "{shared}const BIG: i64 = 9223372036854775807 + 1\n\
         const DIV: i64 = 1 // 0\n\
         const fn a(t: IBox<BIG>) -> IBox<BIG> => t\n\
         const fn b(t: IBox<DIV>) -> i64 => 1\n"
    ));
    assert_eq!(
        failed.summary(),
        [
            "m.hgl:4:18 type/constant.failure UNIT-13",
            "m.hgl:5:18 type/constant.failure UNIT-13",
        ]
    );
    expect(
        &format!(
            "{shared}const LATER: datetime = @2024-01-01T00:00Z + 1s\n\
             struct TBox<const X: datetime> {{ v: i64 }}\n\
             const fn a(t: TBox<LATER>) -> i64 => 1\n"
        ),
        &["6 generic.argument_constant"],
    );
}

/// GEN-8, EXPR-5: a written constant keeps its declared struct identity
/// on either side of the argument, in a function and a type application.
#[test]
fn a_written_struct_value_must_fit_its_generic_parameter() {
    let shared = concat!(
        "struct S { w: i64 }\n",
        "struct Other { w: i64 }\n",
        "const F: S = S(w: 1)\n",
        "const G: Other = Other(w: 1)\n",
        "const K: i64 = 3\n",
        "const XS: list<str> = [\"x\"]\n",
        "struct B<const s: S> { v: i64 }\n",
        "const fn b<const s: S>() -> i64 => s.w\n",
        "const fn n<const s: i64>() -> i64 => s\n",
        "const fn p(const s: S) -> i64 => s.w\n",
        "const fn pi(const s: i64) -> i64 => s\n",
        "const fn ints<const s: list<i64>>() -> i64 => 1\n",
        "const fn pair<const s: tuple<i64, str>>() -> i64 => 1\n",
    );
    expect(
        &format!("{shared}const fn good(x: B<F>) -> i64 => b<F>() + n<K>() + p(F) + pi(K)\n"),
        &[],
    );
    for expression in ["b<3>()", "b<K>()", "b<G>()", "n<F>()"] {
        let checked = module(&format!("{shared}const fn bad() -> i64 => {expression}\n"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:15:28 type/type.mismatch EXPR-5"],
            "{}",
            checked.report
        );
    }
    for expression in ["p(K)", "p(G)", "pi(F)", "ints<XS>()", "pair<XS>()"] {
        expect(
            &format!("{shared}const fn bad() -> i64 => {expression}\n"),
            &["15 type.mismatch"],
        );
    }
    expect(
        &format!("{shared}const fn bad(x: B<3>) -> i64 => x.v\n"),
        &["15 type.mismatch"],
    );
}

/// TYPE-3, GEN-8: a struct constant can stand for its parent. The
/// corresponding list types remain distinct.
#[test]
fn a_struct_argument_can_inherit_the_expected_type() {
    let shared = concat!(
        "abstract struct Base { id: i64 }\n",
        "struct Child: Base { x: i64 }\n",
        "const C: Child = Child(id: 1, x: 2)\n",
        "const fn take<const V: Base>() -> i64 => V.id\n",
        "const fn good() -> i64 => take<C>()\n",
    );
    expect(shared, &[]);
    expect(
        &format!(
            "{shared}const CS: list<Child> = [C]\n\
             const fn many<const VS: list<Base>>() -> i64 => 1\n\
             const fn bad() -> i64 => many<CS>()\n"
        ),
        &["9 type.mismatch"],
    );
}

/// TYPE-3, GEN-8: a value parameter of a child's type can be passed on
/// where its parent is expected, in a call and in a type. An unrelated
/// struct, a parent for its child, a nullable for a required value and a
/// list of children are refused where they are passed on.
#[test]
fn a_forwarded_struct_parameter_can_inherit_the_expected_type() {
    let shared = concat!(
        "abstract struct Base { id: i64 }\n",
        "struct Child: Base { x: i64 }\n",
        "struct Other { x: i64 }\n",
        "const C: Child = Child(id: 1, x: 2)\n",
        "struct Hold<const V: Base> { x: i64 }\n",
        "const fn take<const V: Base>() -> i64 => V.id\n",
        "const fn maybe<const V: Base?>() -> i64 => 1\n",
        "const fn narrow<const V: Child>() -> i64 => V.x\n",
        "const fn many<const VS: list<Base>>() -> i64 => 1\n",
        "const fn relay<const N: Child>() -> i64 => take<N>() + maybe<N>()\n",
        "const fn held<const N: Child>(h: Hold<N>) -> i64 => h.x\n",
        "const fn entry() -> i64 => relay<C>()\n",
    );
    expect(shared, &[]);
    for bad in [
        "const fn bad<const N: Other>() -> i64 => take<N>()",
        "const fn bad<const N: Other>() -> i64 => maybe<N>()",
        "const fn bad<const N: Child?>() -> i64 => take<N>()",
        "const fn bad<const N: Base>() -> i64 => narrow<N>()",
        "const fn bad<const NS: list<Child>>() -> i64 => many<NS>()",
        "const fn bad<const N: Other>(h: Hold<N>) -> i64 => h.x",
    ] {
        expect(&format!("{shared}{bad}\n"), &["14 type.mismatch"]);
    }
}

/// GEN-8, EXPR-5, TYPE-3: applied struct arguments are invariant even
/// when both constants name the same declaration.
#[test]
fn a_concrete_struct_argument_keeps_its_type_arguments() {
    let shared = concat!(
        "struct Box<T> { v: T }\n",
        "struct Hold<const V: Box<i64>> { x: i64 }\n",
        "const ONE: Box<i64> = Box<i64>(v: 1)\n",
        "const TEXT: Box<str> = Box<str>(v: \"x\")\n",
        "const fn take<const V: Box<i64>>() -> i64 => V.v\n",
        "const fn good(x: Hold<ONE>) -> i64 => take<ONE>()\n",
    );
    expect(shared, &[]);
    for argument in ["3", "TEXT", "null"] {
        let checked = module(&format!(
            "{shared}const fn bad(x: Hold<{argument}>) -> i64 => 1\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:8:22 type/type.mismatch EXPR-5"],
            "{}",
            checked.report
        );
        expect(
            &format!("{shared}const fn bad() -> i64 => take<{argument}>()\n"),
            &["8 type.mismatch"],
        );
    }
    expect(
        concat!(
            "struct Tag<const N: i64> { v: i64 }\n",
            "struct Hold<const V: Tag<2>> { x: i64 }\n",
            "const TWO: Tag<1 + 1> = Tag<2>(v: 1)\n",
            "const fn good(x: Hold<TWO>) -> i64 => x.x\n",
        ),
        &[],
    );
}

/// GEN-2d.2–4: a positive equality can replace a default, break a
/// dependency cycle, or bind a remaining slot after defaults are taken.
#[test]
fn bare_structs_bind_equalities_before_and_after_defaults() {
    expect(
        concat!(
            "struct W<const A: i64 = B, const B: i64 = 2> requires B == 3 { v: i64 }\n",
            "struct Ring<const A: i64 = B, const B: i64 = A> requires 3 == A { v: i64 }\n",
            "struct Late<const A: i64 = A, const B: i64 = 2> requires A == B + 1 { v: i64 }\n",
            "const fn first(w: W) -> W<3, 3> => w\n",
            "const fn second(w: Ring) -> Ring<3, 3> => w\n",
            "const fn third(w: Late) -> Late<3, 2> => w\n",
        ),
        &[],
    );
}

/// GEN-2d.2, GEN-3c, GEN-10b: a positive `any` over a struct's fields binds
/// a list size before the defaults are taken. The first field that fits
/// decides where nothing stands beside the `any`. A negation and a
/// disjunction bind nothing.
#[test]
fn bare_structs_bind_a_list_size_from_a_field_before_defaults() {
    let shared = concat!(
        "struct Row {\n    name: str\n    marks: list<i64, 5>\n}\n",
        "struct Two {\n    long: list<i64, 7>\n    short: list<i64, 5>\n}\n",
        "struct Box<T> { v: T }\n",
        "struct Mixed {\n    held: Box<i64>\n    texts: list<str, 3>\n    marks: list<i64, 5>\n}\n",
    );
    for (parameters, requires, bound) in [
        (
            "const N: i64 = 2",
            "any T in field_types(Row) { T == list<i64, N> }",
            "5",
        ),
        (
            "const N: i64 = 2",
            "any T in field_types(Row) { list<i64, N> == T }",
            "5",
        ),
        (
            "const N: i64 = 2",
            "any T in field_types(Mixed) { T == list<i64, N> }",
            "5",
        ),
        (
            "const N: i64 = 2",
            "any T in field_types(Two) { T == list<i64, N> }",
            "7",
        ),
        (
            "const N: i64 = 2",
            "any T in field_types(Two) { T == list<i64, N> } && N == 5",
            "5",
        ),
        (
            "const N: i64 = 2, const M: i64 = N + 1",
            "any T in field_types(Row) { T == list<i64, N> }",
            "5, 6",
        ),
        (
            "const N: i64 = 2",
            "!any T in field_types(Row) { T == list<i64, N> }",
            "2",
        ),
        (
            "const N: i64 = 2",
            "any T in field_types(Row) { T == list<i64, N> } || N == 2",
            "2",
        ),
    ] {
        expect(
            &format!(
                "{shared}struct W<{parameters}> requires {requires} {{ v: i64 }}\n\
                 const fn read(w: W) -> W<{bound}> => w\n"
            ),
            &[],
        );
    }
}

/// GEN-3c.1, GEN-10b.3: a positive `any` over fields binds one size, once
/// every other that its type names is resolved. While two are open it binds
/// neither, and the `requires` is held to the defaults. A size named twice
/// is one.
#[test]
fn a_field_binds_one_unresolved_size_of_a_bare_struct() {
    let any = |ty: &str, row: &str| format!("any T in field_types({row}) {{ T == {ty} }}");
    let shared = concat!(
        "struct Nest { grid: list<list<i64, 5>, 7> }\n",
        "struct Square { grid: list<list<i64, 5>, 5> }\n",
    );
    let two = any("list<list<i64, N>, M>", "Nest");
    let sizes = "const N: i64 = 2, const M: i64 = 3";
    for (parameters, requires, bound) in [
        (sizes, format!("{two} && M == 7"), "5, 7"),
        (sizes, format!("M == 7 && {two}"), "5, 7"),
        (sizes, format!("{two} && N == 5"), "5, 7"),
        (
            "const N: i64 = 2",
            any("list<list<i64, N>, N>", "Square"),
            "5",
        ),
    ] {
        expect(
            &format!(
                "{shared}struct W<{parameters}> requires {requires} {{ v: i64 }}\n\
                 const fn read(w: W) -> W<{bound}> => w\n"
            ),
            &[],
        );
    }
    for (parameters, requires) in [
        (sizes, two),
        ("const N: i64 = 2", any("list<list<i64, N>, N>", "Nest")),
    ] {
        expect(
            &format!(
                "{shared}struct W<{parameters}> requires {requires} {{ v: i64 }}\n\
                 const fn read(w: W) -> i64 => w.v\n"
            ),
            &["5 requires.unmet"],
        );
    }
}

/// GEN-2d, GEN-8: defaults depend on bindings in either direction.
/// A chain resolves to the same arguments in a bare type and a call.
#[test]
fn generic_defaults_can_name_later_parameters() {
    expect(
        concat!(
            "struct W<const A: i64 = B + 1, const B: i64 = C, const C: i64 = 2> { v: i64 }\n",
            "const fn read(w: W) -> W<3, 2, 2> => w\n",
            "const fn make<const A: i64 = B + 1, const B: i64 = 2>() -> W<A, B, B> =>\n",
            "    W<A, B, B>(v: A)\n",
            "const fn use_it() -> i64 {\n",
            "    let w = make()\n",
            "    return read(w).v\n",
            "}\n",
        ),
        &[],
    );
    expect(
        concat!(
            "struct Loop<const A: i64 = B, const B: i64 = A> { v: i64 }\n",
            "const fn bad(x: Loop) -> i64 => 1\n",
        ),
        &["3 generic.unresolved"],
    );
}

/// GEN-7c, GEN-3: the wrapper must establish the callee's equality
/// even when the only occurrence of its parameter is a written argument.
#[test]
fn a_written_type_argument_must_establish_the_callees_requirement() {
    expect(
        concat!(
            "const fn g<T>() -> i64 requires T == i64 => 1\n",
            "const fn w<T>() -> i64 => g<T>()\n",
            "const fn bad() -> i64 => w<str>()\n",
        ),
        &["3 requires.unmet"],
    );
    expect(
        concat!(
            "const fn g<T>() -> i64 requires T == i64 => 1\n",
            "const fn w<T>() -> i64 requires T == i64 => g<T>()\n",
            "const fn good() -> i64 => w<i64>()\n",
            "const fn bad() -> i64 => w<str>()\n",
        ),
        &["5 requires.unmet"],
    );
}

/// GEN-8: "A call rejects when it leaves a generic parameter
/// unresolved": a default that names its own parameter gives it no
/// value. A default that names a parameter before its own is of what
/// that one takes, in a call and in a struct written with no arguments,
/// which takes its defaults (GEN-2): `W2` is `W2<1, 1>`.
#[test]
fn a_default_that_names_its_own_parameter_gives_no_value() {
    let shared = concat!(
        "struct IBox<const X: i64> { v: i64 }\n",
        "const fn sized<const N: i64 = N>(v: i64) -> i64 => N + v\n",
        "struct Selfish<const X: i64 = X> { v: i64 }\n",
        "struct W2<const A: i64 = 1, const B: i64 = A> { v: i64 }\n",
        "const fn d<const N: i64 = 1, const M: i64 = N>(v: i64) -> IBox<M> => IBox<M>(v: v)\n",
        "const fn rec<const N: i64, const M: i64 = N>(v: i64) -> i64 => rec<N>(v) + M\n",
    );
    expect(
        &format!(
            "{shared}const fn a(w: W2) -> W2<1, 1> => w\n\
             const fn b() -> i64 => sized<1>(2)\n\
             const fn c() -> i64 {{\n    let one = d(1)\n    let three = d<3>(1)\n    \
             let x: IBox<1> = one\n    let y: IBox<3> = three\n    return 1\n}}\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => sized(1)\n\
             const fn b(s: Selfish) -> i64 => 1\n\
             const fn c() -> i64 {{\n    let one = d(1)\n    let x: IBox<2> = one\n    return 1\n}}\n"
        ),
        &[
            "8 generic.unresolved",
            "9 generic.unresolved",
            "12 type.mismatch",
        ],
    );
}

/// What the braces of the cases below are given to: line 2 to line 16.
const BRACED: &str = concat!(
    "const PRICES: dict<str, i64> = {\"a\": 1}\n",
    "const LEVELS: set<i64> = {2, 1}\n",
    "const ROW: list<i64> = [1]\n",
    "struct Book<const D: dict<str, i64>> { v: i64 }\n",
    "struct Bag<const S: set<i64>> { v: i64 }\n",
    "const fn book<const D: dict<str, i64>>() -> i64 => D[\"a\"]\n",
    "const fn bag<const S: set<i64>>() -> i64 => len(S)\n",
    "const fn typed<T, const D: dict<str, T>>(x: T) -> i64 => 1\n",
    "const fn typed_bag<T, const S: set<T>>(x: T) -> i64 => 1\n",
    "const fn names<const S: set<str>>() -> i64 => len(S)\n",
    "const fn nested<const D: dict<str, set<i64>>>() -> i64 => len(D)\n",
    "fn graph_book<const D: dict<str, i64>>(x: i64) -> i64 => x + D[\"a\"]\n",
    "fn graph_bag<const S: set<i64>>(x: i64) -> i64 => x + len(S)\n",
    "const fn book_of<const N: i64>() -> i64 => book<{\"a\": N}>()\n",
    "const fn bag_of<const N: i64>() -> i64 => bag<{N, 2}>()\n",
);

/// EXPR-9, GEN-8c: a dictionary and a set in braces is a constant wherever
/// a generic argument is written: after the name of a function, a graph and
/// a struct, and by name (#2266). UNIT-13: two that hold the same are one
/// constant, in whichever order they are written.
#[test]
fn braces_give_a_generic_value_parameter_a_set_or_a_dictionary() {
    expect(
        &format!(
            "{BRACED}{}",
            concat!(
                "const fn a() -> i64 => book<{\"a\": 1, \"b\": 2}>() + book(D: {\"a\": 1})\n",
                "const fn b() -> i64 => book<{:}>() + book<PRICES>()\n",
                "const fn c() -> i64 => bag<{1, 2}>() + bag<{1,}>() + bag<{,}>() + bag<LEVELS>()\n",
                "const fn d() -> i64 => bag(S: {1, 2}) + bag(S: {,}) + bag(S: LEVELS)\n",
                "const fn e() -> i64 => names<{\"a\", \"b\"}>() + names<{,}>()\n",
                "const fn f() -> i64 => typed<i64, {\"a\": 1}>(1) + typed(1.0, D: {\"a\": 1})\n",
                "const fn g() -> i64 => typed_bag<i64, {1, 2}>(1) + typed_bag(1, S: {1, 2})\n",
                "const fn h() -> i64 => nested<{\"a\": {1, 2}, \"b\": {,}}>()\n",
                "fn i(x: i64) -> i64 => graph_book<{\"a\": 1}>(x) + graph_book(x, D: {\"a\": 1})\n",
                "fn j(x: i64) -> i64 => graph_bag<{1, 2}>(x) + graph_bag(x, S: {1, 2})\n",
                "const fn k(x: Book<{\"a\": 1, \"b\": 2}>) -> Book<{\"b\": 2, \"a\": 1}> => x\n",
                "const fn l(x: Book<PRICES>) -> Book<{\"a\": 1}> => x\n",
                "const fn m(x: Bag<LEVELS>) -> Bag<{1, 2}> => x\n",
                "const fn n() -> i64 => book_of<4>() + bag_of<1>()\n",
            )
        ),
        &[],
    );
}

/// TYPE-8, EXPR-9: two boxes are one constant only where what they contain has
/// one type. Typed nulls stay distinct, but an alias repeats its source.
#[test]
fn boxes_in_braces_are_told_apart_by_the_type_they_contain() {
    let shared = concat!(
        "const NONE_I: i64? = null\n",
        "const NONE_S: str? = null\n",
        "const ALIAS: any = NONE_I\n",
        "const fn bag<const S: set<any>>() -> i64 => 1\n",
        "const fn open<T, const S: set<T>>(x: T) -> i64 => 1\n",
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const BOXES: set<any> = {NONE_I, NONE_S}\n",
                "const fn a() -> i64 => bag<{1, \"a\"}>() + bag(S: {1, 1.0})\n",
                "const fn b(x: any) -> i64 => open(x, S: {1, \"a\"})\n",
            )
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => bag<{NONE_I, NONE_S}>()\n",
                "const fn b() -> i64 => bag<{NONE_I, ALIAS}>()\n",
                "const fn c(x: any) -> i64 => open(x, S: {NONE_I, ALIAS})\n",
                "const fn d(x: any) -> i64 => open(x, S: {NONE_I, NONE_S})\n",
            )
        ),
        &["8 set.duplicate_member", "9 set.duplicate_member"],
    );
}

/// TYPE-8, UNIT-13: the payload type survives in a member, a key, a
/// dictionary value and a nested collection, including after inference.
#[test]
fn boxes_in_braces_keep_their_payload_types() {
    let shared = concat!(
        "const NONE_I: i64? = null\n",
        "const SOME_I: i64? = 1\n",
        "const BOX: any = NONE_I\n",
        "const ONE: any = 1\n",
        "const ROW: list<any> = [NONE_I]\n",
        "enum Side { buy, sell }\n",
        "const fn bag<const S: set<any>>() -> i64 => 1\n",
        "const fn book<const D: dict<str, any>>() -> i64 => 1\n",
        "const fn keyed<const D: dict<any, i64>>() -> i64 => 1\n",
        "const fn rows<const D: dict<str, list<any>>>() -> i64 => 1\n",
        "const fn pairs<const S: set<tuple<any, i64>>>() -> i64 => 1\n",
        "const fn open<T, const D: dict<str, T>>(x: T) -> i64 => 1\n",
        "struct Held<const S: set<any>> { v: i64 }\n",
        "const fn members<T, const S: set<T>>(x: T) -> i64 => 1\n",
        "const fn lists<T, const L: list<set<T>>>(x: T) -> i64 => 1\n",
        "const NAMED: set<any> = {NONE_I,}\n",
        "const SOME_S: str? = \"a\"\n",
    );
    let told = concat!(
        "bag<{1, 1.0, \"a\", true, Side.buy}>() + bag<{ONE,}>() + bag<{[1], (1, \"a\")}>()",
        " + book<{\"a\": 1, \"b\": ONE}>() + keyed<{1: 1, \"a\": 2}>()",
        " + rows<{\"a\": [1, \"b\"], \"b\": []}>() + pairs<{(1, 1), (\"a\", 1)}>()",
        " + open(x, D: {\"a\": 1})",
    );
    let inferred = concat!(
        "members(x, S: {1, \"a\"}) + lists(x, L: [{1,}])",
        " + members(y, S: {NONE_I,}) + members(z, S: {\"a\",})",
    );
    expect(
        &format!(
            "{shared}const fn a(x: any) -> i64 => {told}\n\
             const fn e(x: any, y: i64, z: str) -> i64 => {inferred}\n\
             const fn b<const N: i64>() -> i64 => bag<{{N, \"a\"}}>()\n\
             const fn c() -> i64 => b<3>()\n\
             const fn d(x: Held<{{1,}}>) -> Held<{{ONE,}}> => x\n"
        ),
        &[],
    );
    // Brackets by name are read as before, with the warning: #4064 has them.
    for call in [
        "members(y, S: [1])",
        "members(z, S: [\"a\"])",
        "open(y, D: [\"a\": 1])",
        "lists(y, L: [{1,}, [2]])",
    ] {
        expect(
            &format!("{shared}const fn a(y: i64, z: str) -> i64 => {call}\n"),
            &["19 sequence.braces_expected"],
        );
    }
    for call in [
        "bag<{NONE_I,}>()",
        "bag<{SOME_I,}>()",
        "bag<{BOX,}>()",
        "bag<NAMED>()",
        "bag(S: {NONE_I,})",
        "book<{\"a\": NONE_I}>()",
        "keyed<{NONE_I: 1}>()",
        "rows<{\"a\": [NONE_I]}>()",
        "rows<{\"a\": ROW}>()",
        "pairs<{(NONE_I, 1),}>()",
        "open(x, D: {\"a\": NONE_I})",
        "open(x, D: {\"a\": BOX})",
        "members(x, S: {NONE_I,})",
        "lists(x, L: [{NONE_I,}])",
        "lists(x, L: [{1,}, {NONE_I,}])",
        "bag<{SOME_S,}>()",
        "members(x, S: {SOME_S,})",
        "members(x, S: {SOME_S, \"b\"})",
        "lists(x, L: [{SOME_S,}])",
        "open(x, D: {\"a\": SOME_S})",
    ] {
        expect(
            &format!("{shared}const fn a(x: any) -> i64 => {call}\n"),
            &[],
        );
    }
    expect(
        &format!("{shared}const fn a(x: Held<{{NONE_I,}}>) -> Held<NAMED> => x\n"),
        &[],
    );
    expect(
        &format!("{shared}const fn a(x: Held<{{SOME_I,}}>) -> Held<{{ONE,}}> => x\n"),
        &["19 type.mismatch"],
    );
}

/// GEN-7, D1: what the `requires` equates is one in braces too, as it is in
/// a list: `Bag<{N, 9}>` is a `Bag<{M, 9}>` under `N == M`.
#[test]
fn equal_parameters_are_one_in_braces() {
    let source = |requires: &str| {
        [
            "struct Row<const L: list<i64>> { v: i64 }",
            "struct Bag<const S: set<i64>> { v: i64 }",
            "struct Book<const D: dict<i64, i64>> { v: i64 }",
            &format!("const fn a<const N: i64, const M: i64>(x: Row<[N, 9]>) -> Row<[M, 9]>{requires} => x"),
            &format!("const fn b<const N: i64, const M: i64>(x: Bag<{{N, 9}}>) -> Bag<{{M, 9}}>{requires} => x"),
            &format!(
                "const fn c<const N: i64, const M: i64>(x: Book<{{N: 1, 9: M}}>) -> Book<{{M: 1, 9: N}}>{requires} => x"
            ),
            "",
        ]
        .join("\n")
    };
    expect(&source(" requires N == M"), &[]);
    expect(
        &source(""),
        &["5 type.mismatch", "6 type.mismatch", "7 type.mismatch"],
    );
}

/// EXPR-5, EXPR-9: each entry is held to the parameter's type, and no
/// member or key is repeated, in every place of the test above (#2266).
#[test]
fn braces_for_a_generic_value_parameter_are_held_to_its_type() {
    let mismatch = "type.mismatch";
    let cases = [
        ("book<{\"a\": \"b\"}>()", mismatch),
        ("book(D: {\"a\": \"b\"})", mismatch),
        ("book<{1: 1}>()", mismatch),
        ("book<{1, 2}>()", mismatch),
        ("book<{,}>()", mismatch),
        ("book<ROW>()", mismatch),
        ("typed<i64, {\"a\": \"b\"}>(1)", mismatch),
        ("nested<{\"a\": {\"x\", \"y\"}}>()", mismatch),
        ("bag<{\"x\", \"y\"}>()", mismatch),
        ("bag<{\"x\",}>()", mismatch),
        ("bag<{\"a\": 1}>()", mismatch),
        ("bag<{:}>()", mismatch),
        ("bag<ROW>()", mismatch),
        ("bag_of<{1, 2}>()", mismatch),
        ("bag_of<{\"a\": 1}>()", "generic.argument_constant"),
        ("typed_bag<i64, {\"x\", \"y\"}>(1)", mismatch),
        ("book<{\"a\": 1, \"a\": 2}>()", "dict.duplicate_key"),
        ("book(D: {\"a\": 1, \"a\": 2})", "dict.duplicate_key"),
        ("bag<{1, 1}>()", "set.duplicate_member"),
        ("bag(S: {1, 1})", "set.duplicate_member"),
        ("names<{\"a\", \"a\"}>()", "set.duplicate_member"),
        ("book<{\"a\": 1 // 0}>()", "constant.failure"),
        ("book<{\"a\": n}>()", "generic.argument_constant"),
        ("bag<{n, 1}>()", "generic.argument_constant"),
        // GEN-7l: the caller gives a member that repeats another.
        ("bag_of<2>()", "set.duplicate_member"),
        // CTRL-10: braces round one expression are a block, no set.
        ("bag<{1}>()", "generic.argument_constant"),
    ];
    let mut text = BRACED.to_string();
    let mut wanted = Vec::new();
    for (index, (call, code)) in cases.iter().enumerate() {
        text += &format!("const fn case{index}(n: i64) -> i64 => {call}\n");
        wanted.push(format!("{} {code}", 17 + index));
    }
    let places = [
        (
            "fn a(x: i64) -> i64 => graph_book<{\"a\": \"b\"}>(x)\n",
            mismatch,
        ),
        (
            "fn b(x: i64) -> i64 => graph_book(x, D: {\"a\": \"b\"})\n",
            mismatch,
        ),
        (
            "fn c(x: i64) -> i64 => graph_bag<{\"x\", 1}>(x)\n",
            mismatch,
        ),
        (
            "fn d(x: i64) -> i64 => graph_bag(x, S: {\"x\", 1})\n",
            mismatch,
        ),
        (
            "const fn e(x: Book<{\"a\": \"b\"}>) -> i64 => 1\n",
            mismatch,
        ),
        ("const fn f(x: Bag<{\"x\", 1}>) -> i64 => 1\n", mismatch),
        (
            "const fn g(x: Book<{\"a\": 1}>) -> Book<{\"a\": 2}> => x\n",
            mismatch,
        ),
    ];
    for (line, (written, code)) in (17 + cases.len()..).zip(places) {
        text += written;
        wanted.push(format!("{line} {code}"));
    }
    let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
    expect(&text, &wanted);
}

/// EXPR-5, #4064: brackets where a dictionary is expected are held as they
/// read until EXPR-9 leaves them to lists, and say nothing of what is beside
/// them: a list there is read in its own type. By name they are no value.
#[test]
fn brackets_for_a_dictionary_are_held_where_they_are_written() {
    let shared = concat!(
        "struct Row<const R: tuple<list<f64>, dict<str, i64>>> { v: i64 }\n",
        "const fn book<const D: dict<str, i64>>() -> i64 => 1\n",
        "const fn rows<const R: list<dict<str, i64>>>() -> i64 => 1\n",
        "const fn books<const D: dict<str, dict<str, i64>>>() -> i64 => D[\"x\"][\"a\"]\n",
        "const fn many<const D: dict<str, list<dict<str, i64>>>>() -> i64 => 1\n",
        "const fn pair<const P: tuple<dict<str, i64>, dict<str, i64>>>() -> i64 => 1\n",
        "const fn modes<const R: tuple<list<bool>, dict<str, i64>>>() -> i64 => 1\n",
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => book<[\"a\": 1]>() + rows<[[\"a\": 1]]>()\n",
                "const fn b() -> i64 => pair<([\"a\": 1], {\"a\": 1})>()\n",
                "const fn c(x: Row<([1], [\"a\": 1])>) -> Row<([1.0], [\"a\": 1])> => x\n",
            )
        ),
        &[
            "9 sequence.braces_expected",
            "9 sequence.braces_expected",
            "10 sequence.braces_expected",
            "11 sequence.braces_expected",
            "11 sequence.braces_expected",
        ],
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => modes<([1], [\"a\": 1])>()\n",
                "const fn b() -> i64 => modes<([1], {\"a\": 1})>()\n",
                "const fn c() -> i64 => book(D: [\"a\": 1])\n",
                // Braces hold no brackets for a dictionary: what they hold is
                // a value of its type.
                "const fn d() -> i64 => books<{\"x\": [\"a\": 1], \"y\": {\"a\": 1}}>()\n",
                "const fn e() -> i64 => books(D: {\"x\": [\"a\": 1]})\n",
                "const fn f() -> i64 => many<{\"x\": [[\"a\": 1]]}>()\n",
            )
        ),
        &[
            // What is wrong with the first part ends the reading of the tuple.
            "9 type.mismatch",
            "10 type.mismatch",
            "11 generic.argument_constant",
            "11 sequence.braces_expected",
            "12 generic.argument_constant",
            "12 sequence.braces_expected",
            "13 generic.argument_constant",
            "13 sequence.braces_expected",
            "14 generic.argument_constant",
            "14 sequence.braces_expected",
        ],
    );
}

/// EXPR-5: an empty set declared with one type of member is no set of
/// another, and `{,}`, which says none, is of its place's.
#[test]
fn a_named_empty_set_keeps_its_type() {
    let shared = concat!(
        "const NONE: set<i64> = {,}\n",
        "const UNNAMED: set<str> = {,}\n",
        "struct Names<const S: set<str>> { v: i64 }\n",
        "const fn names<const S: set<str>>() -> i64 => 1\n",
        "const fn bag<const S: set<i64>>() -> i64 => 1\n",
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => bag<NONE>() + bag(S: NONE) + bag<{,}>()\n",
                "const fn b(x: Names<UNNAMED>) -> Names<{,}> => x\n",
            )
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => names<NONE>()\n",
                "const fn b() -> i64 => names(S: NONE)\n",
                "const fn c(x: Names<NONE>) -> i64 => 1\n",
                "const fn d() -> i64 => bag<UNNAMED>()\n",
            )
        ),
        &[
            "7 type.mismatch",
            "8 type.mismatch",
            "9 type.mismatch",
            "10 type.mismatch",
        ],
    );
}

/// EXPR-5: a constant that is a list by its own type is no set and no
/// dictionary, the empty one too.
#[test]
fn a_named_empty_list_is_no_set_and_no_dictionary() {
    expect(
        concat!(
            "const NONE: list<i64> = []\n",
            "const fn book<const D: dict<str, i64>>() -> i64 => 1\n",
            "const fn bag<const S: set<i64>>() -> i64 => 1\n",
            "const fn a() -> i64 => book<NONE>()\n",
            "const fn b() -> i64 => book(D: NONE)\n",
            "const fn c() -> i64 => bag<NONE>()\n",
            "const fn d() -> i64 => bag(S: NONE)\n",
        ),
        &[
            "5 type.mismatch",
            "6 type.mismatch",
            "7 type.mismatch",
            "8 type.mismatch",
        ],
    );
}

/// What [`REPEATING`] declares takes a parameter that may make two members
/// or two keys one: line 2 to line 13.
const REPEATING: &str = concat!(
    "const fn pairs<const S: set<tuple<i64, i64>>>() -> i64 => len(S)\n",
    "const fn bag<const S: set<i64>>() -> i64 => len(S)\n",
    "const fn book<const D: dict<str, i64>>() -> i64 => len(D)\n",
    "const fn pairs_of<const N: i64>() -> i64 => pairs<{(N, 1), (N, 2)}>()\n",
    "const fn pairs_to<const N: i64>() -> i64 => pairs<{(1, N), (1, 2)}>()\n",
    "const fn bag_of<const N: i64>() -> i64 => bag<{N, 2}>()\n",
    "const fn bag_by_name<const N: i64>() -> i64 => bag(S: {3, N})\n",
    "const fn book_of<const K: str>() -> i64 => book<{\"b\": 1, K: 2}>()\n",
    "const fn deep<const N: i64>() -> i64 => bag_of<(N + 1)>()\n",
    "struct Left<const N: i64 = 2, const S: set<i64> = {N, 2}> { v: i64 }\n",
    "const fn left<const N: i64, const S: set<i64> = {N, 2}>() -> i64 => len(S)\n",
    "const fn both<const N: i64, const M: i64>() -> i64 => bag<{3, N, M}>()\n",
);

/// EXPR-9: two members of a set are the same only as a whole, and two
/// entries of a dictionary by their keys.
#[test]
fn members_that_share_a_part_are_not_the_same() {
    expect(
        &format!(
            "{REPEATING}{}",
            concat!(
                "const fn a() -> i64 => pairs_of<1>() + pairs_to<1>()\n",
                "const fn b() -> i64 => bag_of<1>() + bag_by_name<2>() + deep<2>()\n",
                "const fn c() -> i64 => book_of<\"a\">() + left<1>()\n",
            )
        ),
        &[],
    );
}

/// EXPR-9, GEN-2d: a default that a candidate of an operator takes, its own
/// or the operator's, and that repeats a member or a key for the call is
/// reported, in an instance and at a request too.
#[test]
fn a_repeat_in_the_default_of_a_candidate_is_reported() {
    let shared = concat!(
        "operator own<const N: i64>(x: i64) -> i64\n",
        "impl const fn own<const N: i64, const S: set<i64> = {N, 2}>(x: i64) -> i64 => x + len(S)\n",
        "operator theirs<const N: i64, const S: set<i64> = {N, 2}>(x: i64) -> i64\n",
        "impl const fn theirs<const N: i64, const S: set<i64>>(x: i64) -> i64 => x + len(S)\n",
        "operator dropped<const N: i64, const D: dict<i64, i64> = {N: 1, 2: 1}>(x: i64) -> i64\n",
        "impl const fn dropped<const D: dict<i64, i64>>(x: i64) -> i64 => x + len(D)\n",
        "const fn within<const M: i64>() -> i64 => own<M>(1)\n",
    );
    let calls = |n: i64| {
        format!(
            "{shared}const fn a() -> i64 => own<{n}>(1)\n\
             const fn b() -> i64 => theirs<{n}>(1)\n\
             const fn c() -> i64 => dropped<{n}>(1)\n\
             const fn d() -> i64 => within<{n}>()\n\
             const fn e() -> i64 => theirs<{n}, {{5,}}>(1)\n\
             instantiate own<{n}>\n"
        )
    };
    expect(&calls(1), &[]);
    expect(
        &calls(2),
        &[
            "9 set.duplicate_member",
            "10 set.duplicate_member",
            "11 dict.duplicate_key",
            "12 set.duplicate_member",
            "14 set.duplicate_member",
        ],
    );
}

/// EXPR-5, EXPR-9, GEN-2d: `1` and `1.0` are two members of a default until
/// the call says that its type is `f64`: the call is rejected for the
/// repeat, once, for a function, a graph, a struct and a candidate.
#[test]
fn a_default_that_repeats_in_the_type_of_the_call_is_reported() {
    let source = |second: &str| {
        let set = format!("{{1, {second}}}");
        [
            format!("const fn bag<T, const S: set<T> = {set}>(x: T) -> i64 => 1"),
            format!(
                "const fn book<T, const D: dict<tuple<T, i64>, i64> = \
                 {{(1, 2): 1, ({second}, 2): 1}}>(x: T) -> i64 => 1"
            ),
            format!("fn wired<T, const S: set<T> = {set}>(x: T) -> i64 => 1"),
            "operator own<T>(x: T) -> i64".to_string(),
            format!("impl const fn own<T, const S: set<T> = {set}>(x: T) -> i64 => 1"),
            format!("operator theirs<T, const S: set<T> = {set}>(x: T) -> i64"),
            "impl const fn theirs<T, const S: set<T>>(x: T) -> i64 => 1".to_string(),
            format!("operator dropped<T, const S: set<T> = {set}>(x: T) -> i64"),
            "impl const fn dropped<T>(x: T) -> i64 => 1".to_string(),
            "const fn within<T>(x: T) -> i64 => own(x)".to_string(),
            "const fn a() -> i64 => bag(1.0)".to_string(),
            "const fn b() -> i64 => book(1.0)".to_string(),
            "fn c(x: f64) -> i64 => wired(x)".to_string(),
            "const fn d() -> i64 => own(1.0)".to_string(),
            "const fn e() -> i64 => theirs(1.0)".to_string(),
            "const fn f() -> i64 => dropped(1.0)".to_string(),
            "const fn g() -> i64 => within(1.0)".to_string(),
            "const fn h() -> i64 => bag(1.0, S: {3,}) + theirs(1.0, S: {3,})".to_string(),
            "instantiate own<f64>".to_string(),
            format!("struct Names<T, const S: set<T> = {set}> {{ v: T }}"),
            "const fn i() -> f64 => Names(v: 1.0).v".to_string(),
            String::new(),
        ]
        .join("\n")
    };
    expect(&source("2.0"), &[]);
    expect(
        &source("1.0"),
        &[
            "12 set.duplicate_member",
            "13 dict.duplicate_key",
            "14 set.duplicate_member",
            "15 set.duplicate_member",
            "16 set.duplicate_member",
            "17 set.duplicate_member",
            "18 set.duplicate_member",
            "20 set.duplicate_member",
            "22 set.duplicate_member",
        ],
    );
    let checked = module(&source("1.0"));
    for place in [
        "first written here",
        "this is the same constant as an earlier one",
    ] {
        assert!(checked.report.contains(place), "{}", checked.report);
    }
}

/// EXPR-9, GEN-7l: a member or a key that repeats another with what the
/// caller gives is reported as that at the call, with where both are
/// written.
#[test]
fn a_repeat_the_caller_makes_is_reported_with_both_places() {
    let cases = [
        (
            "pairs_to<2>()",
            "set.duplicate_member",
            6,
            "(1, N)",
            "(1, 2)",
        ),
        ("bag_of<2>()", "set.duplicate_member", 7, "N, 2}", "2}"),
        ("bag_by_name<3>()", "set.duplicate_member", 8, "3, N", "N}"),
        (
            "book_of<\"b\">()",
            "dict.duplicate_key",
            9,
            "\"b\": 1",
            "K: 2",
        ),
        ("deep<1>()", "set.duplicate_member", 7, "N, 2}", "2}"),
        ("left<2>()", "set.duplicate_member", 12, "N, 2}", "2}"),
        ("both<3, 3>()", "set.duplicate_member", 13, "3, N", "N, M"),
    ];
    for (call, code, line, first, again) in cases {
        let text = format!("{REPEATING}const fn a() -> i64 => {call}\n");
        let checked = module(&text);
        assert_eq!(
            found(&checked),
            [format!("14 {code}")],
            "{}",
            checked.report
        );
        let written = text.lines().nth(line - 2).expect("the line is there");
        // The column a label of the report stands in.
        let row = |text: &str| {
            let rows = &mut checked.report.lines();
            let row = rows.find(|row| row.contains(text));
            let row = row.unwrap_or_else(|| panic!("no {text}: {}", checked.report));
            let before = row.split(text).next().unwrap_or_default();
            let label = before.trim_end_matches(' ');
            let start = if label.ends_with('-') {
                label.trim_end_matches('-')
            } else {
                before
            };
            start.chars().count()
        };
        let gutter = row(written);
        // The literal of a call that takes it by name is read again in the
        // instance.
        let again_message = if call.starts_with("bag_by_name") {
            "the instance's body rejects here"
        } else {
            "this is the same constant as an earlier one"
        };
        for (part, message) in [(first, "first written here"), (again, again_message)] {
            let column = written.find(part).expect("the part is there");
            assert_eq!(row(message) - gutter, column, "{call}: {}", checked.report);
        }
    }
    // The default of a struct's parameter, with an earlier one's.
    expect(
        &format!("{REPEATING}const fn a(x: Left) -> i64 => 1\n"),
        &["14 set.duplicate_member"],
    );
    // GEN-2d, GEN-3c: a default may name a later parameter, and an equality
    // may give the value that makes the repeat.
    let shared = concat!(
        "struct Later<const S: set<i64> = {N, 2}, const N: i64 = M, const M: i64 = 2> { v: i64 }\n",
        "struct Tied<const S: set<i64> = {N, 2}, const N: i64 = 1> requires N == 2 { v: i64 }\n",
        "struct Apart<const S: set<i64> = {N, 2}, const N: i64 = M, const M: i64 = 1> { v: i64 }\n",
        "struct Kept<const S: set<i64> = {N, 2}, const N: i64 = 2> requires N == 1 { v: i64 }\n",
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a(x: Later) -> i64 => 1\n",
                "const fn b(x: Tied) -> i64 => 1\n",
                "const fn c(x: Apart) -> Apart<{1, 2}, 1, 1> => x\n",
                "const fn d(x: Kept) -> Kept<{1, 2}, 1> => x\n",
            )
        ),
        &["6 set.duplicate_member", "7 set.duplicate_member"],
    );
}

/// EXPR-5, EXPR-9: braces read before the type of their place is known are
/// held to EXPR-9 in that type: `1` and `1.0` are one `f64`. UNIT-13: the
/// empty set is one constant whenever its type is known.
#[test]
fn braces_given_a_type_later_repeat_nothing_in_it() {
    let shared = concat!(
        "const fn floats<T, const S: set<T>>(x: T) -> i64 => 1\n",
        "const fn table<T, const D: dict<tuple<T, i64>, i64>>(x: T) -> i64 => 1\n",
        "struct Names<T, const S: set<T>> { v: T }\n",
        "const NONE: set<str> = {,}\n",
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => floats(1.0, S: {1, 2.0}) + floats(\"a\", S: {,})\n",
                "const fn b() -> i64 => table(1.0, D: {(1, 1): 1, (1.0, 2): 1})\n",
                "const fn c(x: Names<str, {,}>) -> Names<str, NONE> => x\n",
            )
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}{}",
            concat!(
                "const fn a() -> i64 => floats(1.0, S: {1, 1.0})\n",
                "const fn b() -> i64 => table(1.0, D: {(1, 2): 1, (1.0, 2): 1})\n",
                "const fn c() -> i64 => floats<f64, {1, 1.0}>(1.0)\n",
            )
        ),
        &[
            "6 set.duplicate_member",
            "7 dict.duplicate_key",
            "8 set.duplicate_member",
        ],
    );
}

/// The types of the parameters of the function `name` of `m`.
fn parameter_types(checked: &Checked, name: &str) -> Vec<Type> {
    let module = checked.program.module("m").expect("the module exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the function exists");
    match &module.details[index] {
        Detail::Callable(signature) => signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.clone())
            .collect(),
        other => panic!("{name} is {other:?}"),
    }
}

/// EXPR-9, UNIT-13: a local or parameter can equal a written constant
/// during evaluation. Check the resulting values by their type identity.
#[test]
fn evaluated_entries_keep_one_member_and_the_last_value() {
    expect(
        "const fn members(x: i64) -> set<i64> => {x, 1}
const fn entries(x: i64) -> dict<i64, i64> {
    let k = x
    return {k: 7, 1: 9}
}
const S: set<i64> = members(1)
const D: dict<i64, i64> = entries(1)
struct Bag<const V: set<i64>> { n: i64 }
struct Book<const V: dict<i64, i64>> { n: i64 }
const fn single(v: Bag<S>) -> Bag<{1,}> => v
const fn last(v: Book<D>) -> Book<{1: 9}> => v
",
        &[],
    );
}

/// EXPR-9, UNIT-13: the bytes held by DATA are settled even though
/// their value has no textual key. The dictionary has one entry.
#[test]
fn a_repeated_local_key_with_bytes_keeps_one_entry() {
    expect(
        r#"const DATA: bytes = convert<bytes>("PING")
const fn entries(x: i64) -> dict<i64, bytes> => {x: DATA, 1: DATA}
const D: dict<i64, bytes> = entries(1)
struct Book<const V: dict<i64, bytes>> { n: i64 }
const fn single(v: Book<D>) -> Book<{1: DATA}> => v
"#,
        &[],
    );
}

/// EXPR-9, TYPE-1: the same pairs in opposite write orders produce
/// different dictionaries. Neither member repeats the other.
/// UNIT-13, GEN-7a, GEN-8c: make and take agree on the same writes.
#[test]
fn a_set_distinguishes_the_last_writes_of_symbolic_dictionaries() {
    expect(
        "const fn f(x: i64) -> dict<i64, i64> => {x: 7, x: 9}
const fn g(x: i64) -> dict<i64, i64> => {x: 9, x: 7}
struct Book<const V: dict<i64, i64>> { n: i64 }
const fn make<const V: dict<i64, i64>>() -> Book<V> => Book<V>(n: 1)
const fn take<const V: dict<i64, i64>>(v: Book<V>) -> i64 => v.n
const fn keep<const M: i64>() -> i64 => take<f(M)>(make<f(M)>())
const fn count_books<const S: set<dict<i64, i64>>>() -> i64 => len(S)
const fn both<const M: i64>() -> i64 => count_books<{f(M), g(M)}>()
const fn used() -> i64 => both<1>() + keep<1>()
",
        &[],
    );
}

/// EXPR-9, UNIT-13, GEN-7a, GEN-8c: member order cannot change a set,
/// whether the instance makes the two members coincide or keeps both.
#[test]
fn pending_sets_match_in_either_order() {
    expect(
        "const fn a(x: i64) -> set<i64> => {x, 1}
const fn b(x: i64) -> set<i64> => {1, x}
struct Bag<const S: set<i64>> { n: i64 }
const fn make<const S: set<i64>>() -> Bag<S> => Bag<S>(n: 1)
const fn take<const S: set<i64>>(v: Bag<S>) -> i64 => v.n
const fn keep<const M: i64>() -> i64 => take<a(M)>(make<b(M)>())
const fn used() -> i64 => keep<1>() + keep<2>()
",
        &[],
    );
}

/// EXPR-9, GEN-7l: a parameter is still a parameter when the caller
/// supplies its value only at instantiation. Both arms can repeat a value.
#[test]
fn local_entries_collapse_after_substitution() {
    expect(
        "const fn pair(x: i64) -> set<i64> => {x, 1}
const fn trio(x: i64) -> set<i64> => {x, 2, 3}
const fn entries(x: i64) -> dict<i64, i64> => {1: 9, x: 7}
const fn bag<const S: set<i64>>() -> i64 => len(S)
const fn book<const D: dict<i64, i64>>() -> i64 => len(D)
const fn called<const M: i64>() -> i64 => bag<pair(M)>()
const fn either<const N: i64, const M: i64>() -> i64 =>
    bag<(if N > 0 { pair(M) } else { trio(M) })>()
const fn half<const N: i64>() -> i64 => either<N, 1>()
const fn keyed<const M: i64>() -> i64 => book<entries(M)>()
const fn use_sets() -> i64 => called<1>() + either<1, 1>() + either<0, 3>() + half<1>()
const fn use_keys() -> i64 => keyed<1>() + keyed<2>()
",
        &[],
    );
}

/// EXPR-2, EXPR-9, ERR-9, GEN-7l: the second value wins but both
/// must evaluate. Even before substitution both keys are the same x.
#[test]
fn an_overwritten_value_still_evaluates_in_each_instance() {
    expect(
        "const fn entries(x: i64) -> dict<i64, i64> => {x: 1 // x, x: 9}
const fn book<const D: dict<i64, i64>>() -> i64 => len(D)
const fn keyed<const M: i64>() -> i64 => book<entries(M)>()
const fn good() -> i64 => keyed<1>()
const fn bad() -> i64 => keyed<0>()
",
        &["6 constant.failure"],
    );
    // TYPE-5: the key is already known. Only the field still needs M.
    expect(
        "struct Item { n: i64 }
const fn entries(x: i64, y: i64) -> dict<i64, Item> => {x: Item(n: 1 // y), x: Item(n: 9)}
const fn book<const D: dict<i64, Item>>() -> i64 => len(D)
const fn keyed<const M: i64>() -> i64 => book<entries(1, M)>()
const fn good() -> i64 => keyed<1>()
const fn bad() -> i64 => keyed<0>()
",
        &["7 constant.failure"],
    );
}

/// UNIT-13, GEN-8c, EXPR-9: braces hold what a value function computes, and a
/// function or an `if` gives them. An instance in which two members are then
/// the same is rejected, also where nothing reads the set (EXPR-2), and one
/// whose guard does not take those braces is not (CTRL-10).
#[test]
fn computed_braces_are_checked_in_each_instance() {
    let shared = "const fn double(x: i64) -> i64 => x * 2\n\
         const fn pair(x: i64) -> set<i64> => {x, 1}\n\
         const fn trio(x: i64) -> set<i64> => {x, 2, 3}\n\
         const fn ignore(x: set<i64>) -> i64 => 1\n\
         const fn bag<const S: set<i64>>() -> i64 => len(S)\n\
         const fn book<const D: dict<i64, i64>>() -> i64 => len(D)\n\
         const fn size<const N: i64>() -> i64 => N\n\
         const fn called<const M: i64>() -> i64 => bag<{M, 1}>()\n\
         const fn inside<const M: i64>() -> i64 => bag<{double(M), 2}>()\n\
         const fn keyed<const M: i64>() -> i64 => book<{double(M): 1, 2: 1}>()\n\
         const fn either<const N: i64, const M: i64>() -> i64 => \
         bag<(if N > 0 { {M, 1} } else { {M, 2, 3} })>()\n\
         const fn half<const N: i64>() -> i64 => either<N, 1>()\n\
         const fn unread<const M: i64>() -> i64 => size<ignore({M, 1})>()\n";
    // EXPR-9: pair and trio read ordinary parameters. Their repeated
    // values collapse even when a constant expression calls them. The
    // braces in called and either read generic constants instead.
    // The cases start on line 15.
    expect(
        &format!(
            "{shared}const fn a() -> i64 => called<2>() + inside<2>() + keyed<2>() + unread<2>()\n\
             const fn b() -> i64 => either<1, 3>() + either<0, 1>() + half<0>()\n\
             const fn c() -> i64 => bag<pair(2)>() + bag<trio(3)>() + bag<{{double(1), 1}}>()\n\
             const fn d() -> i64 => bag<(if true {{ {{1, 2}} }} else {{ {{3,}} }})>()\n"
        ),
        &[],
    );
    // EXPR-9: pair's ordinary parameter can coincide with 1 in each position.
    for declaration in [
        "const fn h() -> i64 => bag<pair(1)>()",
        "const fn j() -> i64 => size<ignore(pair(1))>()",
        "const P: set<i64> = pair(1)",
    ] {
        expect(&format!("{shared}{declaration}\n"), &[]);
    }
    // Check each rejection on its own so an error in one declaration cannot
    // hide the report of another generic instance or constant initializer.
    let mut mismatches = Vec::new();
    let mut reports = Vec::new();
    for (declaration, code) in [
        ("const fn a() -> i64 => called<1>()", "set.duplicate_member"),
        ("const fn b() -> i64 => inside<1>()", "set.duplicate_member"),
        ("const fn c() -> i64 => keyed<1>()", "dict.duplicate_key"),
        (
            "const fn d() -> i64 => either<1, 1>()",
            "set.duplicate_member",
        ),
        (
            "const fn e() -> i64 => either<0, 3>()",
            "set.duplicate_member",
        ),
        ("const fn f() -> i64 => half<1>()", "set.duplicate_member"),
        // GEN-7l, EXPR-2, EXPR-9: ignore still evaluates {M, 1}.
        ("const fn g() -> i64 => unread<1>()", "set.duplicate_member"),
        (
            "const fn i() -> i64 => bag<{double(1), 2}>()",
            "set.duplicate_member",
        ),
        // ERR-9: the written constants repeat even though ignore discards the set.
        (
            "const fn l() -> i64 => size<ignore({1, 1})>()",
            "constant.failure",
        ),
    ] {
        let source = format!("module m\n{shared}{declaration}\n");
        let checked = common::check_broken(&[("m.hgl", &source)]);
        let actual = found(&checked);
        let expected = [format!("15 {code}")];
        if checked.front_end_errors != 0 || actual != expected {
            mismatches.push(format!(
                "{declaration}\n  expected {expected:?}, found {actual:?}, {} front-end errors",
                checked.front_end_errors
            ));
            reports.push(format!("{declaration}\n{}", checked.report));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{}\n\n{}",
        mismatches.join("\n"),
        reports.join("\n")
    );
}

/// GEN-8c, GEN-7l, CTRL-10, EXPR-9: each spelling checks the selected
/// set, including when only an earlier let can decide which one it is.
#[test]
fn generic_set_duplicates_follow_the_lexical_guard() {
    for call in [
        "bag(S: if N > 0 { {M, 1} } else { {M, 2, 3} })",
        "bag{S: if N > 0 { {M, 1} } else { {M, 2, 3} }}()",
        "bag<(if true { let take = N > 0\nif take { {M, 1} } else { {M, 2, 3} } } else { {4,} })>()",
    ] {
        check_generic_set_arms("const fn bag<const S: set<i64>>() -> i64 => len(S)", call);
    }
}

/// GEN-8c, CTRL-10, GEN-7l, EXPR-9: operator ranking reads the public
/// argument again and must follow the same arm as the initial read.
#[test]
fn operator_generic_set_duplicates_follow_the_selected_arm() {
    let bag = "operator bag<const S: set<i64>>(x: i64) -> i64\n\
               impl const fn bag<const S: set<i64>>(x: i64) -> i64 => x + len(S)";
    for call in [
        "bag<(if N > 0 { {M, 1} } else { {M, 2, 3} })>(0)",
        "bag(0, S: if N > 0 { {M, 1} } else { {M, 2, 3} })",
        "bag{S: if N > 0 { {M, 1} } else { {M, 2, 3} }}(0)",
    ] {
        check_generic_set_arms(bag, call);
    }
}

/// GEN-8c, GEN-7l, EXPR-2, EXPR-9, ERR-9: even a discarded argument
/// evaluates its set. Report the repeated member once at the instance.
#[test]
fn discarded_sets_in_named_generic_arguments() {
    for call in [
        "measure(0, N: ignore({M, 1}))",
        "measure{N: ignore({M, 1})}(0)",
    ] {
        for declaration in [
            "const fn measure<const N: i64>(x: i64) -> i64 => x + N",
            "operator measure<const N: i64>(x: i64) -> i64\n\
             impl const fn measure<const N: i64>(x: i64) -> i64 => x + N",
        ] {
            let shared = format!(
                "const fn ignore(x: set<i64>) -> i64 => 1\n{declaration}\n\
                 const fn wrap<const M: i64>() -> i64 => {call}\n"
            );
            let line = shared.lines().count() + 2;
            expect(
                &format!("{shared}const fn ok_case() -> i64 => wrap<2>()\n"),
                &[],
            );
            expect(
                &format!("{shared}const fn bad_case() -> i64 => wrap<1>()\n"),
                &[&format!("{line} set.duplicate_member")],
            );
        }
    }
}

/// EXPR-9: each arm repeats a member for just one of the two values of M.
fn check_generic_set_arms(bag: &str, call: &str) {
    let shared = format!("{bag}\nconst fn either<const N: i64, const M: i64>() -> i64 => {call}\n");
    let first = shared.lines().count() + 2;
    expect(
        &format!("{shared}const fn ok_cases() -> i64 => either<1, 3>() + either<0, 1>()\n"),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn yes() -> i64 => either<1, 1>()\n\
                 const fn no() -> i64 => either<0, 3>()\n"
        ),
        &[
            &format!("{first} set.duplicate_member"),
            &format!("{} set.duplicate_member", first + 1),
        ],
    );
}

/// EXPR-6, EXPR-9, GEN-7l: the enclosing arm runs in both instances.
/// Only a reached right operand can repeat the indexed constant.
#[test]
fn generic_set_duplicates_follow_boolean_short_circuiting() {
    for guard in ["N > 0 &&", "N == 0 ||"] {
        let shared = format!(
            r#"const ROW: list<str> = ["x", "y"]
const fn flag<const B: bool>() -> i64 => 1
const fn decide<const N: i64, const I: i64>() -> i64 => flag<(if true {{ {guard} ({{ROW[I], "x"}} == {{"x",}}) }} else {{ false }})>()
"#
        );
        expect(
            &format!("{shared}const fn skipped() -> i64 => decide<0, 0>()\n"),
            &[],
        );
        expect(
            &format!("{shared}const fn reached() -> i64 => decide<1, 0>()\n"),
            &["5 set.duplicate_member"],
        );
    }
}

/// EXPR-9, ERR-9, GEN-8c: a member or a key that an instance reads from a
/// module's constant, an entry, a field of one or arithmetic of them, repeats
/// another as one written in place does. A comparison of such braces fails, and
/// is not worked out of what is left of them; one whose guard skips them holds.
#[test]
fn late_reads_in_braces_are_checked_in_each_instance() {
    let shared = "struct Held { text: str }\n\
         const ROW: list<str> = [\"x\", \"y\"]\n\
         const HELD: list<Held> = [Held(text: \"x\"), Held(text: \"y\")]\n\
         const NUMS: list<i64> = [1, 2]\n\
         const fn tags<const S: set<str>>() -> i64 => len(S)\n\
         const fn bag<const S: set<i64>>() -> i64 => len(S)\n\
         const fn book<const D: dict<str, i64>>() -> i64 => len(D)\n\
         const fn flag<const B: bool>() -> i64 => 1\n\
         const fn one(x: str) -> bool => {x, \"x\"} == {\"x\",}\n\
         const fn entry<const I: i64>() -> i64 => tags<{ROW[I], \"x\"}>()\n\
         const fn field<const I: i64>() -> i64 => tags<{HELD[I].text, \"x\"}>()\n\
         const fn sum<const I: i64>() -> i64 => bag<{NUMS[I] + 1, 2}>()\n\
         const fn key<const I: i64>() -> i64 => book<{ROW[I]: 1, \"x\": 2}>()\n\
         const fn told<const I: i64>() -> i64 => flag<({ROW[I], \"x\"} == {\"x\",})>()\n\
         const fn piece<const I: i64>() -> i64 => flag<({HELD[I].text, \"x\"} == {\"x\",})>()\n\
         const fn skip<const N: i64, const I: i64>() -> i64 => \
         flag<(if N > 0 { {ROW[I], \"x\"} == {\"x\",} } else { false })>()\n\
         const fn near<const N: i64>() -> i64 => skip<N, 0>()\n\
         const fn far<const N: i64>() -> i64 => near<N>()\n";
    // EXPR-9: one reads an ordinary parameter. The direct comparisons
    // above read constants, even where the index is supplied later.
    // The cases start on line 20.
    expect(
        &format!(
            "{shared}const fn a() -> i64 => entry<1>() + field<1>() + sum<1>() + key<1>()\n\
             const fn b() -> i64 => told<1>() + piece<1>() + skip<1, 1>()\n\
             const fn c() -> i64 => skip<0, 0>() + near<0>() + far<0>()\n\
             const fn via<const I: i64>() -> i64 => flag<one(ROW[I])>() + flag<one(HELD[I].text)>()\n\
             const fn d() -> i64 => via<0>()\n"
        ),
        &[],
    );
    expect(
        &format!(
            "{shared}const fn a() -> i64 => entry<0>()\n\
             const fn b() -> i64 => field<0>()\n\
             const fn c() -> i64 => sum<0>()\n\
             const fn d() -> i64 => key<0>()\n\
             const fn e() -> i64 => told<0>()\n\
             const fn f() -> i64 => piece<0>()\n\
             const fn g() -> i64 => skip<1, 0>()\n\
             const fn h() -> i64 => far<1>()\n"
        ),
        &[
            "20 set.duplicate_member",
            "21 set.duplicate_member",
            "22 set.duplicate_member",
            "23 dict.duplicate_key",
            "24 set.duplicate_member",
            "25 set.duplicate_member",
            "26 set.duplicate_member",
            "27 set.duplicate_member",
        ],
    );
}

/// CTRL-6, FN-14, TYPE-10: a covered default cannot make a width live.
#[test]
fn an_unreachable_connection_return_leaves_the_width_ordinary() {
    expect(
        "fn measured(input: i64, const fixed: i64) -> i64 {
    let width = (fn(k: i64) -> i64 {
        switch fixed > 0 {
            case true: return 3
            case false: return 4
            default: return input
        }
    })(2)
    var held: list<i64, width>
    return input
}
",
        &[],
    );
}

/// GEN-8c, UNIT-13, EXPR-9: compare the fitted results of calls. A
/// parameter passed to the same function keeps the key dynamic.
#[test]
fn calls_in_constant_keys_and_members() {
    expect(
        concat!(
            "const fn one() -> i64 => 1\n",
            "const fn echo(n: i64) -> i64 => n\n",
            "const fn book() -> dict<i64, i64> => {one(): 7, 1: 9}\n",
            "const fn bag() -> set<i64> => {1, echo(1)}\n",
            "const fn live(n: i64) -> dict<i64, i64> => {echo(n): 7, 1: 9}\n",
        ),
        &["4 dict.duplicate_key", "5 set.duplicate_member"],
    );
}

/// EXPR-7, GEN-33, EXPR-35, GEN-8c: calls select tuple positions and
/// slices and expose a fixed list's bad index and a zero step.
#[test]
fn calls_in_positions_and_slices() {
    expect(
        concat!(
            "const fn zero() -> i64 => 0\n",
            "const fn one() -> i64 => 1\n",
            "const fn past(xs: list<i64, 1>) -> i64 => xs[one()]\n",
            "const fn first(p: tuple<i64, str>) -> i64 => p[zero()]\n",
            "const fn bad(s: str) -> str => s[::zero()]\n",
            "const fn head(p: tuple<i64, str>) -> tuple<i64> => p[:one()]\n",
            "const fn echo(n: i64) -> i64 => n\n",
            "const fn live(s: str, n: i64) -> str => s[::echo(n)]\n",
        ),
        &["4 list.index", "6 slice.step"],
    );
}

/// LEX-12, EXPR-7: even a discarded list argument needs its zone lookup.
/// A tuple requires a constant position, while the list checks it at runtime.
#[test]
fn a_call_cannot_hide_a_nested_zone_lookup() {
    expect(
        concat!(
            "const fn pos(xs: list<zoned_datetime>) -> i64 => 1\n",
            "const fn pair(t: tuple<i64, i64>) -> i64 => ",
            "t[pos([@2026-09-03T09:30[Europe/London]])]\n",
            "const fn single(t: list<i64, 1>) -> i64 => ",
            "t[pos([@2026-09-03T09:30[Europe/London]])]\n",
            "const fn explicit(t: list<i64, 1>) -> i64 => ",
            "t[pos([@2026-09-03T09:30+01:00[Europe/London]])]\n",
        ),
        &["3 tuple.index", "5 list.index"],
    );
}

/// ERR-9, EXPR-7, EXPR-35: only required positions reject the failed call.
#[test]
fn failed_calls_in_required_positions() {
    // LEX-9 reserves `part`, so name the tuple slice `prefix`.
    let checked = module(concat!(
        "const fn div(n: i64) -> i64 => 1 // n\n",
        "const fn at(t: tuple<i64, str>) -> i64 => t[div(0)]\n",
        "const fn prefix(t: tuple<i64, str>) -> tuple<i64> => t[:div(0)]\n",
        "const fn item(xs: list<i64, 1>) -> i64 => xs[div(0)]\n",
        "const fn step(s: str) -> str => s[::div(0)]\n",
    ));
    assert_eq!(
        found(&checked),
        ["3 constant.failure", "4 constant.failure"]
    );
    for finding in &checked.findings {
        assert_eq!(finding.rule, "ERR-9");
        assert_eq!(finding.primary, "div(0)");
    }
}

/// GEN-8, TYPE-5, UNIT-13: the field key names no module constant.
#[test]
fn struct_values_in_generic_calls() {
    let shared = concat!(
        "struct Limits { lot: i64 }\n",
        "const fn get_lot<const L: Limits>() -> i64 => L.lot\n",
        "const lot: i64 = get_lot<{lot: 5}>()\n",
        "struct Boxv<T> { v: T }\n",
        "const TEXT: Boxv<str> = Boxv<str>(v: \"x\")\n",
        "const TEXTS: list<Boxv<str>> = [TEXT]\n",
        "const fn take_box<const V: Boxv<i64>>() -> i64 => V.v\n",
        "const fn boxes<const V: list<Boxv<i64>>>() -> i64 => 0\n",
        "const fn ints<const V: list<i64>>() -> i64 => 0\n",
        "const fn good() -> i64 => take_box<Boxv<i64>(v: 1)>()\n",
    );
    expect(shared, &[]);
    // GEN-8, EXPR-5: retain the applied type through a collection.
    for call in [
        "boxes<[3]>()",
        "boxes<TEXTS>()",
        "boxes<[TEXT]>()",
        "ints<[TEXT]>()",
        "ints<[Boxv<i64>(v: 1)]>()",
        "take_box<Boxv<i64>(v: \"x\")>()",
        "take_box<Limits(lot: 1)>()",
        "take_box<Boxv<str>(v: \"x\")>()",
    ] {
        expect(
            &format!("{shared}const fn bad() -> i64 => {call}\n"),
            &["12 type.mismatch"],
        );
    }
}

/// GEN-8, EXPR-5: the earlier currency supplies the list element's type.
#[test]
fn an_applied_element_keeps_a_value_parameter_until_substitution() {
    let shared = concat!(
        "struct Amount<const C: str> { minor: i64 }\n",
        "const fn take<const C: str, const xs: list<Amount<C>>>() -> i64 => 1\n",
        "const fn good() -> i64 => take<\"GBP\", [Amount<\"GBP\">(minor: 3)]>()\n",
    );
    expect(shared, &[]);
    for item in ["3", "Amount<\"EUR\">(minor: 3)"] {
        expect(
            &format!("{shared}const fn bad() -> i64 => take<\"GBP\", [{item}]>()\n"),
            &["5 type.mismatch"],
        );
    }
}

/// ERR-9: a failed field fails the entire required constant.
#[test]
fn a_failed_field_is_a_constant_failure() {
    let shared = concat!(
        "struct Boxv<T> { v: T }\n",
        "const fn take<const X: Boxv<i64>>() -> i64 => X.v\n",
        "const fn read_box(const x: Boxv<i64>) -> i64 => x.v\n",
    );
    for call in [
        "take<Boxv<i64>(v: 4 // 0)>()",
        "read_box(Boxv<i64>(v: 4 // 0))",
    ] {
        expect(
            &format!("{shared}const fn bad() -> i64 => {call}\n"),
            &["5 constant.failure"],
        );
    }
}

/// GEN-5h, NUM-2, UNIT-13: an operation inside another is asked for no type,
/// so its integer literals stay `i64` beside an `f64`, and a generic argument
/// has the value that the constant has when it is read.
#[test]
fn an_integer_operation_beside_a_float_keeps_its_integers() {
    expect(
        concat!(
            "struct FBox<const X: f64> { v: i64 }\n",
            "const TICKS: f64 = 1e-9\n",
            "const D: f64 = (1735689600000000001 - 1735689600000000000) * TICKS\n",
            "const fn d(x: FBox<D>) -> FBox<1e-9> => x\n",
            "const E: f64 = (1735689600000000001 - 1735689600000000000) // 0.5\n",
            "const fn e(x: FBox<E>) -> FBox<2.0> => x\n",
            "const F: f64 = 3.0 % (9007199254740993 - 9007199254740991)\n",
            "const fn f(x: FBox<F>) -> FBox<1.0> => x\n",
            "const G: f64 = -(9007199254740993 - 9007199254740992) + 0.5\n",
            "const fn g(x: FBox<G>) -> FBox<-0.5> => x\n",
            "const H: f64 = 9007199254740993 - 9007199254740992 + 1\n",
            "const fn h(x: FBox<H>) -> FBox<2.0> => x\n",
            "const I: f64 = 1 + (9007199254740993 - 9007199254740992)\n",
            "const fn i(x: FBox<I>) -> FBox<2.0> => x\n",
            "const J: f64 = 1 // 2\n",
            "const fn j(x: FBox<J>) -> FBox<0.0> => x\n",
        ),
        &[],
    );
}

/// UNIT-13, ERR-9, NUM-12: two `i64` divided by zero fail beside an `f64`
/// too.
#[test]
fn an_integer_division_by_zero_beside_a_float_fails() {
    expect(
        concat!(
            "const TICKS: f64 = 1e-9\n",
            "const A: f64 = (1 // 0) * TICKS\n",
            "const B: f64 = TICKS + 1 % 0\n",
            "const C: f64 = (1 // 0) // TICKS\n",
            "const D: f64 = 1.0 // 0\n",
        ),
        &[
            "3 constant.failure",
            "4 constant.failure",
            "5 constant.failure",
        ],
    );
}

/// UNIT-13, ERR-9, EXPR-2: the whole operand of a read of a part, and of
/// `len`, is evaluated, so an entry that is not read can fail the constant.
#[test]
fn an_unread_part_that_fails_is_a_constant_failure() {
    let shared = concat!(
        "struct P {\n    a: i64\n    b: i64\n    c: i64 = 3\n}\n",
        "struct Box<T> { value: T }\n",
        "struct Pair<T> {\n    a: T\n    b: T\n}\n",
    );
    for failing in [
        "[1 // 0, 7][-1]",
        "(1 // 0, 7)[1]",
        "P(a: 1 // 0, b: 7, c: 1).b",
        "P(a: 1 // 0, b: 7).b",
        "{1: 1 // 0, 2: 7}[2]",
        "[[1 // 0], [7]][1][0]",
        "[7, 8][1 // 0]",
        "len([1, 1 // 0])",
        "1 + len([[1], [1 // 0]])",
        // A `len` is not worked out here. What stands beside it still fails.
        "len([len([1, 2]) + (1 // 0)])",
        "len([1 // 0 + len([1, 2])])",
        "len([2 * len([1]) + 1 + (1 // 0)])",
        "[1 // 0, 7][len([7])]",
        "[7, 8][len([7]) + 1 // 0]",
        "len<list<i64>>([1, 1 // 0])",
        "Box(value: 1 // 0).value",
        "Box(value: [1 // 0, 7]).value[1]",
        "Pair(a: 1 // 0, b: 7).b",
        "len((1 // 0, [7])[1:][0])",
    ] {
        expect_of_lengths(
            &format!("{shared}const X: i64 = {failing}\n"),
            &["12 constant.failure"],
        );
    }
    for sound in [
        "[1 // 1, 7][-1]",
        "P(a: 1, b: 7).b",
        "{1: 1, 2: 7}[2]",
        "len([1, 2])",
        "len([len([1, 2]) + 1 // 1])",
        "[3, 7][len([7])]",
        "len<list<i64>>([1, 2])",
        "Box(value: 1 // 1).value",
    ] {
        expect_of_lengths(&format!("{shared}const X: i64 = {sound}\n"), &[]);
    }
    // EXPR-35: a slice evaluates its whole operand, and its ends.
    for (ty, failing) in [
        ("tuple<i64>", "(1 // 0, 7)[1:]"),
        ("tuple<i64>", "(7, 8)[1:(2 + 1 // 0)]"),
        ("tuple<i64>", "slice((1 // 0, 7), 1)"),
        ("list<i64>", "slice([1 // 0, 7], 1)"),
        ("list<i64>", "slice(begin: 1, sequence: [1 // 0, 7])"),
    ] {
        let checked = module(&format!("const X: {ty} = {failing}\n"));
        let given = found(&checked);
        assert!(
            given.contains(&"2 constant.failure".to_string()),
            "{}",
            checked.report
        );
    }
    // GEN-8, EXPR-5: `f64` elements divide by zero under `.ieee` (NUM-12), by
    // the type that the call or the constructor writes.
    expect_of_lengths(
        "struct Pair<T> {\n    a: T\n    b: T\n}\n\
         const X: i64 = len<list<f64>>([1.0, 1 // 0])\n\
         const Y: f64 = Pair<f64>(a: 1.0, b: 1 // 0).a\n",
        &[],
    );
    // EXPR-6: what a connective skips is not evaluated.
    expect_of_lengths(
        "const X: bool = false && [1 // 0, 7][1] == 7\n\
         const Y: bool = true || len([1 // 0]) == 1\n\
         const Z: i64 = len([len([7]) == 1 || 1 // 0 == 1])\n",
        &[],
    );
}

/// UNIT-13, ERR-9, EXPR-2: a function that an operand calls is followed, and
/// what its body reads is judged there, however deep the calls nest.
#[test]
fn an_unread_part_in_a_called_function_is_a_constant_failure() {
    expect_of_lengths(
        "const fn bad() -> i64 => [1 // 0, 7][1]\n\
         const X: i64 = len([bad()])\n",
        &["3 constant.failure"],
    );
    let deep = |last: &str| {
        format!(
            "const fn deep(n: i64) -> i64 => if n == 0 {{ [{last}, 7][1] }} \
             else {{ len([deep(n - 1)]) }}\n\
             const X: i64 = len([deep(3)])\n"
        )
    };
    expect_of_lengths(&deep("1 // 0"), &["3 constant.failure"]);
    expect_of_lengths(&deep("1 // 1"), &[]);
    // Following a function ends at a limit, and then nothing is said.
    expect_of_lengths(
        "const fn far(n: i64) -> i64 => if n > 1000000 { 0 } else { len([far(n + 1)]) }\n\
         const X: i64 = len([far(0)])\n",
        &[],
    );
}

/// EXPR-6, EXPR-20, ERR-9: after an operand that is not worked out, each that
/// a chain must evaluate is judged. Only a plain connective skips one.
#[test]
fn a_chain_judges_each_mandatory_operand() {
    let shared = "impl const fn or_{strict: bool}(lhs: bool, rhs: bool) -> bool => lhs\n";
    let long = format!("len([len([7]){} + 1 // 0])", " + 1".repeat(100));
    for failing in [
        "len([true ||{strict: true} (len([7]) + 1 // 0 > 0)])",
        "len([(len([7]) == 1 || true) == (1 // 0 == 1)])",
        "len([(true || len([7]) == 1) && 1 // 0 == 1])",
        long.as_str(),
    ] {
        expect_of_lengths(
            &format!("{shared}const X: i64 = {failing}\n"),
            &["3 constant.failure"],
        );
    }
    for sound in [
        "len([true || (len([7]) + 1 // 0 > 0)])",
        "len([(false && len([7]) == 1) && 1 // 0 == 1])",
    ] {
        expect_of_lengths(&format!("{shared}const X: i64 = {sound}\n"), &[]);
    }
}

/// GEN-2, EXPR-5, NUM-12: only a field of the same type parameter can make an
/// integer literal an `f64`, and a type that is open in a size alone says what
/// its elements are.
#[test]
fn a_field_fails_as_the_type_its_own_parameter_takes() {
    let shared = concat!(
        "struct Two<T, U> {\n    a: T\n    b: U\n}\n",
        "struct Sized<const N: i64> { v: list<f64, N> }\n",
    );
    expect(
        &format!("{shared}const X: f64 = Two(a: 1 // 0, b: 1.0).b\n"),
        &["7 constant.failure"],
    );
    expect(
        &format!("{shared}const X: f64 = Sized(v: [1.0, 1 // 0]).v[0]\n"),
        &[],
    );
    // TYPE-4: a parent's parameter is what the struct below gives it.
    let shared = concat!(
        "abstract struct Parent { id: i64 }\n",
        "struct Child<T, U>: Parent {\n    a: T\n    b: U\n}\n",
        "abstract struct Base<V> { a: list<V> }\n",
        "struct Kid<T, U>: Base<T> { b: U }\n",
    );
    for failing in [
        "Child(id: 0, a: 1 // 0, b: 1.0).b",
        "Kid(a: [1 // 0], b: 1.0).b",
    ] {
        expect(
            &format!("{shared}const X: f64 = {failing}\n"),
            &["9 constant.failure"],
        );
    }
    // Each part of a type that is open in part is judged as its own type.
    let shared = "struct Hold<T> {\n    v: tuple<T, f64>\n    keep: i64\n}\n";
    for (given, findings) in [
        ("(7, (1 // 0) * 0.5)", &["6 constant.failure"][..]),
        ("(1 // 0, 0.5)", &["6 constant.failure"][..]),
        ("(7, 1 // 0)", &[][..]),
        // CTRL-10: the arm that is taken is given the type of the place.
        (
            "if true { (7, (1 // 0) * 0.5) } else { (7, 0.5) }",
            &["6 constant.failure"][..],
        ),
        (
            "if false { (7, 0.5) } else if true { (7, (1 // 0) * 0.5) } else { (7, 0.5) }",
            &["6 constant.failure"][..],
        ),
        (
            "if 1 // 0 == 1 { (7, 0.5) } else { (7, 1.5) }",
            &["6 constant.failure"][..],
        ),
        ("if true { (7, 1 // 0) } else { (7, 0.5) }", &[][..]),
        ("if true { (7, 0.5) } else { (7, (1 // 0) * 0.5) }", &[][..]),
    ] {
        expect(
            &format!("{shared}const X: i64 = Hold(v: {given}, keep: 1).keep\n"),
            findings,
        );
    }
}

/// CTRL-10, ERR-9: a guard that fails is evaluated once. `d` makes 2801 calls,
/// which fit in the limit of 4096 once and not twice.
#[test]
fn a_costly_guard_that_fails_is_not_evaluated_again() {
    let seven = |name: &str| vec![format!("{name}()"); 7].join(" + ");
    let shared = format!(
        "struct Hold<T> {{\n    v: tuple<T, f64>\n    keep: i64\n}}\n\
         const fn z() -> i64 => 0\n\
         const fn a() -> i64 => {}\n\
         const fn b() -> i64 => {}\n\
         const fn c() -> i64 => {}\n\
         const fn d() -> i64 => {}\n",
        seven("z"),
        seven("a"),
        seven("b"),
        seven("c"),
    );
    for (guard, findings) in [
        ("d() + (1 // 0) == 0", &["11 constant.failure"][..]),
        ("d() == 0", &[][..]),
    ] {
        expect(
            &format!(
                "{shared}const X: i64 = \
                 Hold(v: if {guard} {{ (7, 0.5) }} else {{ (7, 1.5) }}, keep: 1).keep\n"
            ),
            findings,
        );
    }
}

/// TYPE-4, UNIT-13: what a parent's parameters are given is read once for each
/// parent, though each argument names what the next gives.
#[test]
fn a_chain_of_generic_parents_keeps_the_work_linear() {
    let mut source = String::from(
        "abstract struct P0<T, U> {\n    id: i64\n    t: T? = null\n    u: U? = null\n}\n",
    );
    for i in 1..=24 {
        let prior = i - 1;
        source.push_str(&format!(
            "abstract struct P{i}<T, U>: P{prior}<list<T>, list<U>> {{ n{i}: i64 }}\n"
        ));
    }
    let fields: String = (1..=24).map(|i| format!("n{i}: 1, ")).collect();
    source.push_str(&format!(
        "struct Last<T, U>: P24<T, U> {{\n    a: T\n    b: U\n}}\n\
         const X: f64 = Last(id: 0, {fields}a: 1 // 0, b: 1.0).b\n"
    ));
    expect(&source, &["35 constant.failure"]);
}

/// GEN-8, ERR-9: a call that writes its generic arguments is followed, and
/// what its body reads is judged as in any other.
#[test]
fn an_unread_part_in_a_generic_function_is_a_constant_failure() {
    expect_of_lengths(
        "const fn pick<T>(x: T) -> i64 => [1 // 0, 7][1]\n\
         const X: i64 = len([pick<i64>(3)])\n",
        &["3 constant.failure"],
    );
}

/// UNIT-13: retaining the shared name keeps the constant graph linear.
#[test]
fn repeated_struct_fields_share_a_named_constant() {
    let mut source = String::from("struct S0 { n: i64 }\nconst V0: S0 = S0(n: 1)\n");
    for i in 1..=24 {
        let prior = i - 1;
        source.push_str(&format!(
            "struct S{i} {{ left: S{prior}\nright: S{prior} }}\n\
             const V{i}: S{i} = S{i}(left: V{prior}, right: V{prior})\n"
        ));
    }
    source.push_str(
        "const fn take<const X: S24>() -> i64 => 1\nconst fn use_tree() -> i64 => take<V24>()\n",
    );
    expect(&source, &[]);
}

/// UNIT-13, TYPE-8: boxing a struct still shares each prior declaration.
#[test]
fn boxed_struct_fields_share_a_named_constant() {
    let mut source = String::from("struct Pair { left: any\nright: any }\nconst V0: any = 1\n");
    for i in 1..=24 {
        let prior = i - 1;
        source.push_str(&format!(
            "const V{i}: any = Pair(left: V{prior}, right: V{prior})\n"
        ));
    }
    source.push_str(
        "const fn take<const X: any>() -> any => X\nconst fn use_tree() -> any => take<V24>()\n",
    );
    expect(&source, &[]);
}
