//! The analyser against FN-1's reads in a constant expression: "a field
//! of, or an entry at a constant index of, a constant, a generic value
//! parameter ...", wherever a compile-time constant is needed (GEN-8,
//! GEN-19a, UNIT-13): a tuple's index, a generic value argument, a
//! list's size, a `switch` label and a `requires` (hgl-compiler#2396).

use crate::common;

use common::{Checked, check};

/// The constants the cases read. A case starts on line 24.
const SHARED: &str = "module m
struct Settings {
    width: i64
    name: str = \"z\"
}
struct Outer {
    inner: Settings
    xs: list<i64>
}
struct Box<T> {
    value: T
}
const fn make() -> Settings => Settings(width: 3)
const settings: Settings = Settings(width: 3)
const made: Settings = make()
const outer: Outer = Outer(inner: {width: 1}, xs: [4, 5])
const XS: list<i64> = [1, 0]
const PAIR: tuple<i64, str> = (1, \"a\")
const TABLE: dict<str, i64> = {\"a\": 1, \"b\": 0}
const ROWS: list<Settings> = [Settings(width: 1), settings]
const held: Box<f64> = Box<f64>(value: 1)
const fn sized<T, const n: i64>(x: T) -> i64 => n
const fn named<const n: str>() -> str => n
";

fn case(text: &str) -> Checked {
    check(&[("m.hgl", &format!("{SHARED}{text}"))])
}

/// Each finding of `text` as `line category/code`.
fn found(text: &str) -> Vec<String> {
    case(text)
        .summary()
        .iter()
        .map(|finding| {
            let (at, rest) = finding.split_once(' ').unwrap_or_default();
            let line = at.split(':').nth(1).unwrap_or_default();
            let code = rest.split(' ').next().unwrap_or_default();
            format!("{line} {code}")
        })
        .collect()
}

/// Every form of the read whose value is 1, where an `i64` is needed.
const ONES: [&str; 7] = [
    "XS[0]",
    "XS[-2]",
    "PAIR[0]",
    "TABLE[\"a\"]",
    "outer.inner.width",
    "(ROWS[0]).width",
    "ROWS[XS[1]].width",
];

#[test]
fn a_part_of_a_constant_is_its_value_in_every_constant_place() {
    for one in ONES {
        // The accepted uses hold only for 1, and each rejected one for
        // any other value: the value is known, and not only admitted.
        let accepted = format!(
            "const fn index(t: tuple<i64, str>) -> str => t[{one}]\n\
             const fn argument() -> i64 => sized<f64, {one}>(1.0)\n\
             const fn by_name() -> i64 => sized(1.0, n: {one})\n\
             const fn row(r: list<f64, {one}>) -> i64 => 1\n\
             const fn size() -> i64 => row([1.0])\n\
             const NAMED: i64 = {one}\n\
             const fn through(t: tuple<i64, str>) -> str => t[NAMED]\n\
             const fn only<const n: i64>() -> i64 requires n == {one} => n\n\
             const fn told() -> i64 => only<1>()\n"
        );
        assert_eq!(
            found(&accepted),
            [""; 0],
            "{one}\n{}",
            case(&accepted).report
        );
        let rejected = format!(
            "const fn index(t: tuple<i64, str>) -> i64 => t[{one}]\n\
             const fn row(r: list<f64, {one}>) -> i64 => 1\n\
             const fn size() -> i64 => row([1.0, 2.0])\n\
             const NAMED: i64 = {one}\n\
             const fn through(t: tuple<i64, str>) -> i64 => t[NAMED]\n\
             const fn only<const n: i64>() -> i64 requires n == {one} => n\n\
             const fn told() -> i64 => only<2>()\n\
             const fn label(x: i64) -> i64 {{\n\
             \x20   switch x {{\n\
             \x20       case {one}: return 1\n\
             \x20       case 1: return 2\n\
             \x20       default: return 3\n\
             \x20   }}\n\
             }}\n"
        );
        assert_eq!(
            found(&rejected),
            [
                "24 type/type.mismatch",
                "26 type/type.mismatch",
                "28 type/type.mismatch",
                "30 constraint/requires.unmet",
                "34 type/switch.duplicate_label",
            ],
            "{one}\n{}",
            case(&rejected).report
        );
    }
}

/// EXPR-5: a part is a value of the type its field or entry is declared
/// with, not of what is written for it.
#[test]
fn a_part_of_a_constant_has_its_declared_type() {
    assert_eq!(
        found(
            "const fn ratio<const r: f64>() -> f64 => r\n\
             const fn given() -> f64 => ratio<held.value>()\n\
             const fn default() -> str => named<settings.name>()\n\
             const fn inner<const s: Settings>() -> i64 => s.width\n\
             const fn whole() -> i64 => inner<outer.inner>() + inner<ROWS[0]>()\n"
        ),
        [""; 0]
    );
    assert_eq!(
        found(
            "const fn a() -> i64 => sized<f64, held.value>(1.0)\n\
             const fn b() -> i64 => sized<f64, settings.name>(1.0)\n\
             const fn c() -> i64 => sized<f64, PAIR[1]>(1.0)\n"
        ),
        [
            "24 type/type.mismatch",
            "25 type/type.mismatch",
            "26 type/type.mismatch"
        ]
    );
}

/// TYPE-4, TYPE-5: a field left out has the default a struct below gives
/// it, and an optional one with none is null.
#[test]
fn a_field_left_out_is_its_default() {
    let shared = "abstract struct Base {\n    width: i64 = 2\n}\n\
                  struct Child : Base {\n    width = 1\n    note: i64?\n}\n\
                  const child: Child = Child()\n";
    assert_eq!(
        found(&format!(
            "{shared}const fn a(t: tuple<i64, str>) -> str => t[child.width]\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a(t: tuple<i64, str>) -> i64 => t[child.width]\n\
             const fn b() -> i64 => sized<f64, child.note>(1.0)\n"
        )),
        ["32 type/type.mismatch", "33 type/type.mismatch"]
    );
}

/// A part of a generic value parameter is worked out in each instance,
/// and one of a constant that a call computes is a constant not valued.
#[test]
fn a_part_not_known_yet_is_held_as_it_is() {
    assert_eq!(
        found(
            "const fn first<const xs: list<i64>>() -> i64 => sized<f64, xs[0]>(1.0)\n\
             const fn at<const i: i64>() -> i64 => sized<f64, XS[i]>(1.0)\n\
             const fn wide<const s: Settings>() -> i64 => sized<f64, s.width>(1.0)\n\
             const fn uses() -> i64 => first<XS>() + at<1>() + wide<settings>()\n\
             const fn called() -> i64 => sized<f64, made.width>(1.0)\n"
        ),
        [""; 0]
    );
    // EXPR-7: an index outside the list fails in the instance it is
    // given to.
    assert_eq!(
        found(
            "const fn at<const i: i64>() -> i64 => sized<f64, XS[i]>(1.0)\n\
             const fn uses() -> i64 => at<2>()\n"
        ),
        ["25 type/generic.argument_constant"]
    );
    // GEN-3: a value not worked out is not taken as known.
    assert_eq!(
        found(
            "const fn only<const n: i64>() -> i64 requires n == made.width => n\n\
             const fn uses() -> i64 => only<4>()\n"
        ),
        ["25 constraint/requires.unmet"]
    );
}

/// EXPR-7, UNIT-13: a character of a `str` that a struct or a dictionary
/// holds is its value in a constant expression, and an index outside that
/// `str` fails where the constant is required (ERR-9).
#[test]
fn a_character_of_a_part_is_its_value() {
    let shared = "struct Named {\n    name: str\n    other: str = \"xé\"\n}\n\
                  const ACUTE: str = \"é\"\n\
                  const S: Named = Named(name: \"né\")\n\
                  const D: dict<str, str> = {\"a\": \"né\", \"b\": \"n\" + ACUTE}\n\
                  const B: Box<str> = Box<str>(value: \"né\")\n\
                  const R: list<Named> = [S, Named(name: ACUTE)]\n\
                  const fn only<const L: str>() -> str requires L == \"é\" => L\n";
    // Each read is of the last of two characters, and then of the first.
    for text in [
        "S.name",
        "S.other",
        "D[\"a\"]",
        "D[\"b\"]",
        "B.value",
        "R[0].name",
    ] {
        assert_eq!(
            found(&format!(
                "{shared}const fn last() -> str => only<{text}[-1]>()\n\
                 const fn by_place() -> str => only<{text}[1]>()\n\
                 const fn again() -> str => only<{text}[-1][0]>()\n\
                 const LAST: str = {text}[-1]\n\
                 const fn named_last() -> str => only<LAST>()\n\
                 const fn first() -> str => only<{text}[0]>()\n\
                 const ABOVE: str = {text}[2]\n\
                 const BELOW: str = {text}[-3]\n\
                 const TWICE: str = {text}[-1][1]\n"
            )),
            [
                "39 constraint/requires.unmet",
                "40 type/constant.failure",
                "41 type/constant.failure",
                "42 type/constant.failure",
            ],
            "{text}"
        );
    }
}

/// EXPR-7, GEN-8: a constant `str` read at a generic value parameter is
/// held as the read it is, worked out in each instance, and fails in the
/// one whose index is outside it.
#[test]
fn a_character_at_a_parameter_is_held_as_it_is() {
    let shared = "const NAME: str = \"né\"\n\
                  const fn at<const I: i64>() -> str => named<NAME[I]>()\n\
                  const fn acute<const I: i64>() -> str requires NAME[I] == \"é\" => \"\"\n\
                  const fn through<const I: i64>() -> str => at<I>()\n";
    assert_eq!(
        found(&format!(
            "{shared}const fn uses() -> str => at<1>() + at<-2>() + acute<-1>() + through<1>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn unmet() -> str => acute<0>()\n\
             const fn above() -> str => at<2>()\n\
             const fn below() -> str => through<-3>()\n"
        )),
        [
            "28 constraint/requires.unmet",
            "29 type/generic.argument_constant",
            "30 type/generic.argument_constant",
        ]
    );
}

/// GEN-8: the text may be given before the index. The read stays held
/// while the index is not known, and its failure is found when it is.
#[test]
fn a_character_is_held_until_its_text_and_its_index_are_given() {
    let shared = "const NAME: str = \"né\"\n\
                  const fn both<const S: str, const I: i64>() -> str => named<S[I]>()\n\
                  const fn half<const I: i64>() -> str => both<NAME, I>()\n\
                  const fn acute<const S: str, const I: i64>() -> str requires S[I] == \"é\" => S\n";
    assert_eq!(
        found(&format!(
            "{shared}const fn uses() -> str => half<1>() + half<-2>() + acute<NAME, -1>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn above() -> str => half<2>()\n\
             const fn unmet() -> str => acute<NAME, 0>()\n"
        )),
        [
            "28 type/generic.argument_constant",
            "29 constraint/requires.unmet"
        ]
    );
}

/// What reads a parameter or a local stays no constant, a name the
/// struct does not have is no field, and an index outside the constant
/// or a key it lacks fails (EXPR-7). ERR-9: the failure is the call's
/// where a call gives the constant (GEN-8c), and otherwise
/// `constant.failure` where the constant is required.
#[test]
fn a_read_that_is_no_constant_or_fails_is_rejected() {
    assert_eq!(
        found(
            "const fn a(p: Settings) -> i64 => sized<f64, p.width>(1.0)\n\
             const fn b(const p: Settings) -> i64 => sized<f64, p.width>(1.0)\n\
             const fn c() -> i64 {\n    let p = XS\n    return sized<f64, p[0]>(1.0)\n}\n\
             const fn d(i: i64) -> i64 => sized<f64, XS[i]>(1.0)\n\
             const fn e() -> i64 => sized<f64, settings.missing>(1.0)\n\
             const fn f() -> i64 => sized<f64, XS[2]>(1.0)\n\
             const fn g() -> i64 => sized<f64, XS[-3]>(1.0)\n\
             const fn h() -> i64 => sized<f64, TABLE[\"c\"]>(1.0)\n"
        ),
        [24, 25, 28, 30, 31, 32, 33, 34]
            .map(|line| format!("{line} type/generic.argument_constant"))
    );
    assert_eq!(
        found(
            "const fn a(t: tuple<i64, str>) -> str => t[XS[2]]\n\
             const fn b(t: tuple<i64, str>) -> str => t[settings.width]\n\
             const OUTSIDE: i64 = XS[2]\n\
             const LACKED: i64 = TABLE[\"c\"]\n\
             const fn c(t: tuple<i64, str>) -> str => t[OUTSIDE]\n\
             const fn d(t: tuple<i64, str>) -> str => t[1 // 0]\n\
             const fn e(x: i64) -> i64 {\n    switch x {\n        case XS[2]: return 1\n\
             case 1 // 0: return 2\n        case OUTSIDE: return 3\n\
             default: return 0\n    }\n}\n"
        ),
        [
            "24 type/constant.failure",
            "25 type/tuple.index",
            "26 type/constant.failure",
            "27 type/constant.failure",
            "29 type/constant.failure",
            "32 type/constant.failure",
            "33 type/constant.failure"
        ]
    );
}

/// A constant that reads one before it twice is worked out once, and a
/// default that reads itself ends.
#[test]
fn a_chain_of_parts_ends() {
    use std::fmt::Write;
    let mut text = String::from("struct Link {\n    v: i64\n}\nconst C0: Link = Link(v: 1)\n");
    for link in 1..200 {
        let before = link - 1;
        writeln!(
            text,
            "const C{link}: Link = Link(v: C{before}.v + C{before}.v - 1)"
        )
        .expect("a String takes what is written");
    }
    text.push_str("const fn a(t: tuple<i64, str>) -> str => t[C199.v]\n");
    assert_eq!(found(&text), [""; 0]);
    assert_eq!(
        found(
            "struct Loop {\n    v: i64 = LOOP.v + LOOP.v\n}\nconst LOOP: Loop = Loop()\n\
             const fn a() -> i64 => sized<f64, LOOP.v>(1.0)\n"
        ),
        ["27 name/constant.cycle"]
    );
}
