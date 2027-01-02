//! The analyser against FN-1's reads in a constant expression: "a field
//! of, or an entry at a constant index of, a constant, a generic value
//! parameter ...", wherever a compile-time constant is needed (GEN-8,
//! GEN-19a, UNIT-13): a tuple's index, a generic value argument, a
//! list's size, a `switch` label and a `requires` (hgl-compiler#2396).

use crate::common;

use common::{Checked, body, check, module};
use hgl_analyser::hir::{Callee, ExprKind, Node, walk_statement_nodes};
use hgl_analyser::{Argument, ConstantValue};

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
        ["25 type/constant.failure"]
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
            "29 type/constant.failure",
            "30 type/constant.failure",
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
        ["28 type/constant.failure", "29 constraint/requires.unmet"]
    );
}

/// EXPR-7, FN-1: an octet of a constant `bytes` is an `i64` constant, by a
/// position from either end, of a constant, a field, an entry and a generic
/// value parameter.
#[test]
fn an_octet_of_a_constant_is_a_constant() {
    let shared = "const DATA: bytes = convert<bytes>(\"PING\")\n\
                  struct Held {\n    data: bytes\n}\n\
                  const HELD: Held = Held(data: DATA)\n\
                  const BLOCKS: list<bytes> = [DATA]\n\
                  const LAST: i64 = DATA[-1]\n\
                  const fn of<const n: i64>() -> i64 => n\n";
    assert_eq!(
        found(&format!(
            "{shared}const fn first() -> i64 => of<DATA[0]>()\n\
             const fn last() -> i64 => of<DATA[-1]>() + of<LAST>()\n\
             const fn parts() -> i64 => of<HELD.data[1]>() + of<BLOCKS[0][1]>()\n\
             const fn given<const B: bytes>() -> i64 => of<B[0]>() + of<B[-1]>()\n\
             const fn at<const I: i64>() -> i64 => of<DATA[I]>()\n\
             const fn uses() -> i64 => given<DATA>() + at<2>() + at<-2>()\n"
        )),
        [""; 0]
    );
    // An octet is an `i64` with no part of its own, at an `i64` constant.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> str => named<DATA[0]>()\n\
             const fn b() -> i64 => of<DATA[0][0]>()\n\
             const fn c() -> i64 => of<DATA[\"a\"]>()\n\
             const fn d(i: i64) -> i64 => of<DATA[i]>()\n\
             const fn e(data: bytes) -> i64 => of<data[0]>()\n"
        )),
        [
            "32 type/type.mismatch",
            "33 type/generic.argument_constant",
            "34 type/generic.argument_constant",
            "35 type/generic.argument_constant",
            "36 type/generic.argument_constant",
        ]
    );
}

/// GEN-8c, ERR-9: an octet outside a constant `bytes` fails where a generic
/// value parameter is given it, whether the constant is named, a part of
/// another, joined, or itself given, and whoever the callee is.
#[test]
fn an_octet_outside_a_constant_fails_where_it_is_given() {
    let shared = "const DATA: bytes = convert<bytes>(\"PING\")\n\
                  const PLAIN: bytes = convert(\"né\")\n\
                  const BOTH: bytes = DATA + convert<bytes>(\"!\")\n\
                  struct Held {\n    data: bytes\n}\n\
                  const HELD: Held = Held(data: convert<bytes>(\"AB\"))\n\
                  const BLOCKS: list<bytes> = [DATA, convert<bytes>(\"AB\")]\n\
                  const LAST: i64 = DATA[-1]\n\
                  const fn of<const n: i64>() -> i64 => n\n\
                  const fn only<const n: i64>() -> i64 requires n == 71 => n\n\
                  const fn left<const n: i64>() -> i64 => 1\n\
                  const fn at<const I: i64>() -> i64 => of<DATA[I]>()\n\
                  const fn first<const B: bytes>() -> i64 => of<B[0]>()\n\
                  const fn third<const B: bytes>() -> i64 => of<B[2]>()\n\
                  const fn through<const B: bytes>() -> i64 => third<B>()\n";
    assert_eq!(
        found(&format!(
            "{shared}const fn uses() -> i64 => only<DATA[3]>() + only<DATA[-1]>() + only<LAST>()\n\
             const fn parts() -> i64 => of<HELD.data[-2]>() + of<BLOCKS[1][1]>() + of<BOTH[4]>() + of<PLAIN[2]>()\n\
             const fn given() -> i64 => first<HELD.data>() + first<BLOCKS[1]>() + through<DATA>() + at<-4>()\n"
        )),
        [""; 0]
    );
    let fails = |line: usize| format!("{line} type/constant.failure");
    let reads = [
        "of<DATA[9]>()",
        "of<DATA[-5]>()",
        "left<DATA[4]>()",
        "of<DATA[4] + 1>()",
        "of<BOTH[5]>()",
        "of<PLAIN[3]>()",
        "of<HELD.data[2]>()",
        "of<BLOCKS[1][-3]>()",
        "at<4>()",
        "at<-5>()",
        "third<HELD.data>()",
        "through<BLOCKS[1]>()",
    ];
    for read in reads {
        assert_eq!(
            found(&format!("{shared}const fn uses() -> i64 => {read}\n")),
            [fails(40)],
            "{read}"
        );
    }
    // An ordinary read is of the program that runs.
    assert_eq!(
        found(&format!("{shared}const fn uses() -> i64 => DATA[9]\n")),
        [""; 0]
    );
}

/// GEN-8c, ERR-9: an octet of a part of a constant, at a position a generic
/// argument gives, is known in the instance, and fails there where the `bytes`
/// has none, whether or not the callee reads it.
#[test]
fn an_octet_of_a_part_at_a_generic_position_is_judged_in_the_instance() {
    let shared = "struct Held {\n    data: bytes\n}\n\
                  const HELD: Held = Held(data: convert<bytes>(\"AB\"))\n\
                  const BLOCKS: list<bytes> = [convert<bytes>(\"AB\")]\n\
                  const fn left<const n: i64>() -> i64 => 1\n\
                  const fn at_field<const I: i64>() -> i64 => left<HELD.data[I]>()\n\
                  const fn at_entry<const I: i64>() -> i64 => left<(BLOCKS[0])[I]>()\n\
                  const fn first_field<const I: i64>() -> i64 requires HELD.data[I] == 65 => at_field<I>()\n\
                  const fn first_entry<const I: i64>() -> i64 requires BLOCKS[0][I] == 65 => at_entry<I>()\n";
    let uses = |read: &str| found(&format!("{shared}const fn uses() -> i64 => {read}\n"));
    for name in ["field", "entry"] {
        for at in [0, -2] {
            assert_eq!(
                uses(&format!("first_{name}<{at}>()")),
                [""; 0],
                "{name} {at}"
            );
        }
        assert_eq!(uses(&format!("at_{name}<1>()")), [""; 0], "{name}");
        assert_eq!(
            uses(&format!("first_{name}<1>()")),
            ["34 constraint/requires.unmet"],
            "{name}"
        );
        for at in [2, -3] {
            assert_eq!(
                uses(&format!("at_{name}<{at}>()")),
                ["34 type/constant.failure"],
                "{name} {at}"
            );
        }
    }
}

/// The same where the generic argument says which `bytes` it is, or gives the
/// struct that has it: what declares the constant is read once the instance
/// has given that. An expression of such a read fails there too.
#[test]
fn an_octet_of_what_an_instance_gives_is_judged_in_the_instance() {
    let shared = "struct Held {\n    data: bytes\n    row: list<i64>\n}\n\
                  const HELD: Held = Held(data: convert<bytes>(\"AB\"), row: [7, 8])\n\
                  const BLOCKS: list<bytes> = [convert<bytes>(\"AB\")]\n\
                  const fn left<const n: i64>() -> i64 => 1\n\
                  const fn nth<const I: i64>() -> i64 => left<BLOCKS[I][READ]>()\n\
                  const fn both<const I: i64, const K: i64>() -> i64 => left<BLOCKS[I][K]>()\n\
                  const fn by_octet<const H: Held>() -> i64 => left<BLOCKS[H.data[0] - 65][READ]>()\n\
                  const fn negated<const H: Held>() -> i64 => left<BLOCKS[-(H.data[1] - 65)][READ]>()\n\
                  const fn no_key<const H: Held>() -> i64 => left<BLOCKS[H.data[2] - 65][READ]>()\n\
                  const fn of_struct<const H: Held>() -> i64 => left<H.data[READ]>()\n\
                  const fn of_row<const H: Held>() -> i64 => left<H.row[READ]>()\n\
                  const fn more<const H: Held>() -> i64 => left<(H.data[READ] + 1)>()\n\
                  const fn skipped<const I: i64>() -> i64 => flag<(I == 0 || BLOCKS[I][READ] == 65)>()\n\
                  const fn flag<const b: bool>() -> i64 => 1\n\
                  const fn first<const H: Held>() -> i64 requires H.data[0] == 65 => 1\n";
    let uses = |at: i64, read: &str| {
        let shared = shared.replace("READ", &at.to_string());
        found(&format!("{shared}const fn uses() -> i64 => {read}\n"))
    };
    let reads = |at: i64| {
        [
            "nth<0>()".to_owned(),
            format!("both<0, {at}>()"),
            "by_octet<HELD>()".to_owned(),
            "negated<HELD>()".to_owned(),
            "of_struct<HELD>()".to_owned(),
            "of_row<HELD>()".to_owned(),
            "more<HELD>()".to_owned(),
        ]
    };
    for at in [0, 1, -1, -2] {
        for read in reads(at) {
            assert_eq!(uses(at, &read), [""; 0], "{read} {at}");
        }
    }
    for at in [2, -3] {
        for read in reads(at) {
            assert_eq!(uses(at, &read), ["42 type/constant.failure"], "{read} {at}");
        }
        // EXPR-6: the right operand is not evaluated.
        assert_eq!(uses(at, "skipped<0>()"), [""; 0], "{at}");
    }
    assert_eq!(uses(0, "nth<1>()"), ["42 type/constant.failure"]);
    // ERR-9: the key fails, and so does the read by it.
    assert_eq!(uses(0, "no_key<HELD>()"), ["42 type/constant.failure"]);
    assert_eq!(uses(0, "first<HELD>()"), [""; 0]);
}

/// GEN-8c: so is an option that a call in a generic body gives an operator.
#[test]
fn an_option_that_reads_an_octet_is_judged_in_the_instance() {
    let shared = "const BLOCKS: list<bytes> = [convert<bytes>(\"AB\")]\n\
                  operator by<const n: i64>(v: i64) -> i64\n\
                  impl const fn by<const n: i64>(v: i64) -> i64 => 1\n\
                  const fn nth<const I: i64>() -> i64 => by(1, n: BLOCKS[I][READ])\n";
    let uses = |at: &str| {
        let shared = shared.replace("READ", at);
        found(&format!("{shared}const fn uses() -> i64 => nth<0>()\n"))
    };
    assert_eq!(uses("1"), [""; 0]);
    assert_eq!(uses("2"), ["28 type/constant.failure"]);
}

/// The same of a character and of an element, which a generic argument selects
/// from a field of a constant (EXPR-7, GEN-8c).
#[test]
fn an_entry_of_a_field_at_a_generic_position_is_judged_in_the_instance() {
    let shared = "struct Held {\n    text: str\n    row: list<i64>\n}\n\
                  const HELD: Held = Held(text: \"né\", row: [7, 8])\n\
                  const fn text<const s: str>() -> i64 => 1\n\
                  const fn number<const n: i64>() -> i64 => 1\n\
                  const fn at_text<const I: i64>() -> i64 => text<HELD.text[I]>()\n\
                  const fn at_row<const I: i64>() -> i64 => number<HELD.row[I]>()\n\
                  const fn last<const I: i64>() -> i64 requires HELD.text[I] == \"é\" && HELD.row[I] == 8 => 1\n";
    let uses = |read: &str| found(&format!("{shared}const fn uses() -> i64 => {read}\n"));
    assert_eq!(uses("last<1>() + last<-1>()"), [""; 0]);
    for name in ["text", "row"] {
        assert_eq!(uses(&format!("at_{name}<0>() + at_{name}<-2>()")), [""; 0]);
        for at in [2, -3] {
            assert_eq!(
                uses(&format!("at_{name}<{at}>()")),
                ["34 type/constant.failure"],
                "{name} {at}"
            );
        }
    }
}

/// EXPR-2, GEN-8, GEN-8c: core's `convert<T, V, O>` given its text by its
/// parameter's name, or written with each of its types, is the same constant,
/// each type in its own place. A failure is where the octet is given, whatever
/// the callee does with it.
#[test]
fn a_conversion_written_another_way_has_the_same_octets() {
    let shared = "const fn of<const n: i64>() -> i64 => n\n\
                  const fn left<const n: i64>() -> i64 => 1\n\
                  const fn only<const n: i64>() -> i64 requires n == 65 => n\n\
                  const fn second<const B: bytes>() -> i64 => left<B[1]>()\n";
    for written in [
        "convert<bytes>(value: \"A\")",
        "convert<bytes, str, bytes>(value: \"A\")",
        "convert<bytes, str, bytes>(\"A\")",
        "convert<bytes, str>(\"A\")",
    ] {
        let uses = |read: &str| {
            found(&format!(
                "{shared}const DATA: bytes = {written}\nconst fn uses() -> i64 => {read}\n"
            ))
        };
        assert_eq!(uses("only<DATA[0]>() + only<DATA[-1]>()"), [""; 0]);
        for read in ["left<DATA[1]>()", "of<DATA[-2]>()", "second<DATA>()"] {
            assert_eq!(
                uses(read),
                ["29 type/constant.failure"],
                "{written}: {read}"
            );
        }
    }
    let wrong = found(&format!(
        "{shared}const DATA: bytes = convert<bytes, bytes, str>(\"A\")\n"
    ));
    assert!(!wrong.is_empty(), "each type has its own place");
}

/// UNIT-13: a constant text has one value wherever it is read, so the
/// `bytes` made of it are stored once, by whichever name it is given. Each
/// argument is still held as the constant it was given by. Neither says
/// whether two of these are one generic value (GEN-13c, #1041).
#[test]
fn the_octets_of_a_named_text_are_kept_once() {
    let checked = module(concat!(
        "const TEXT: str = \"PING\"\n",
        "const AGAIN: str = (TEXT)\n",
        "const OTHER: str = \"PING\"\n",
        "const A: bytes = convert<bytes>(TEXT)\n",
        "const B: bytes = convert<bytes>(value: (TEXT))\n",
        "const C: bytes = convert<bytes>(AGAIN)\n",
        "const D: bytes = convert<bytes>(OTHER)\n",
        "const fn first<const DATA: bytes>() -> i64 => DATA[0]\n",
        "const fn uses() -> i64 => first<A>() + first<B>() + first<C>() + first<D>()\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let mut given = Vec::new();
    walk_statement_nodes(&body(&checked, "uses").statements, &mut |node| {
        if let Node::Expression(value) = node
            && let ExprKind::Call {
                callee: Callee::Function { generics, .. },
                ..
            } = &value.kind
            && let [Argument::Constant(constant)] = &generics[..]
            && let ConstantValue::Octets { read, octets } = &constant.value
        {
            given.push((read.clone(), octets.clone()));
        }
    });
    let [(a, first), (b, second), (c, third), (d, other)] = &given[..] else {
        panic!("four calls, each given a `bytes`: {given:?}");
    };
    assert!(first.shares(second) && first.shares(third));
    assert!(!first.shares(other), "`OTHER` is stored apart from `TEXT`");
    let named = [a, b, c, d].map(|read| match &**read {
        ConstantValue::Named {
            module,
            declaration,
            ..
        } => checked.program.modules[*module].declarations[*declaration]
            .name
            .as_str(),
        other => panic!("each is held by its name: {other:?}"),
    });
    assert_eq!(named, ["A", "B", "C", "D"]);
}

/// OPS-1, ERR-9: how long a constant `bytes` is sets no bound on which of its
/// octets are known: past 64 KiB, and where constants that each join the one
/// before to itself reach a length no program could hold.
#[test]
fn the_octets_of_a_long_constant_are_known() {
    let mut shared = "const fn left<const n: i64>() -> i64 => 1\n\
                      const fn only<const n: i64>() -> i64 requires n == 98 => n\n\
                      const B0: bytes = convert<bytes>(\"ab\")\n"
        .to_string();
    for power in 1..=50 {
        shared += &format!("const B{power}: bytes = B{0} + B{0}\n", power - 1);
    }
    let uses = |read: &str| found(&format!("{shared}const fn uses() -> i64 => {read}\n"));
    assert_eq!(
        uses("only<B16[131071]>() + only<B16[-1]>() + left<B16[-131072]>() + only<B50[-1]>()"),
        [""; 0]
    );
    for read in [
        "left<B16[131072]>()",
        "left<B16[-131073]>()",
        "left<B50[2251799813685248]>()",
    ] {
        assert_eq!(uses(read), ["77 type/constant.failure"], "{read}");
    }
}

/// UNIT-13, GEN-13c: a constant that is another is that constant, so a type
/// and an instance given either are one.
#[test]
fn a_constant_that_names_another_is_the_same_argument() {
    let shared = "const A: bytes = convert<bytes>(\"A\")\n\
                  const COPY: bytes = A\n\
                  const AGAIN: bytes = (COPY)\n\
                  const OTHER: bytes = convert<bytes>(\"B\")\n\
                  struct Tag<const B: bytes> {\n    v: i64\n}\n\
                  struct Held {\n    data: bytes\n}\n\
                  const HELD: Held = Held(data: A)\n\
                  const fn copied(tag: Tag<COPY>) -> Tag<A> => tag\n\
                  const fn repeated(tag: Tag<A>) -> Tag<AGAIN> => tag\n\
                  const fn of_part(tag: Tag<HELD.data>) -> Tag<A> => tag\n";
    assert_eq!(found(shared), [""; 0]);
    assert_eq!(
        found(&format!(
            "{shared}const fn other(tag: Tag<OTHER>) -> Tag<A> => tag\n"
        )),
        ["38 type/type.mismatch"]
    );
}

/// EXPR-7, FN-1: a part of a tuple that a call computes is a constant too,
/// of the type of its position, from either end.
#[test]
fn a_part_of_a_computed_tuple_is_a_constant() {
    let shared = "const DATA: bytes = convert<bytes>(\"PING\")\n\
                  const fn pair() -> tuple<bytes, i64> => (DATA, 0)\n\
                  const P: tuple<bytes, i64> = pair()\n\
                  const fn of<const n: i64>() -> i64 => n\n\
                  const fn uses() -> i64 => of<P[0][0]>() + of<P[-2][-1]>() + of<P[1]>() + of<P[-1]>()\n";
    assert_eq!(found(shared), [""; 0]);
    assert_eq!(
        found(&format!(
            "{shared}const fn wrong() -> str => named<P[1]>()\n\
             const fn outside() -> i64 => of<P[2]>()\n"
        )),
        ["29 type/type.mismatch", "30 type/generic.argument_constant"]
    );
}

/// What reads a parameter or a local stays no constant, a name the
/// struct does not have is no field, and an index outside the constant
/// or a key it lacks fails (EXPR-7). ERR-9, GEN-8c: the failure is a
/// `constant.failure` where the constant is required, a call's argument
/// among them.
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
        [
            "24 type/generic.argument_constant",
            "25 type/generic.argument_constant",
            "28 type/generic.argument_constant",
            "30 type/generic.argument_constant",
            "31 type/generic.argument_constant",
            "32 type/constant.failure",
            "33 type/constant.failure",
            "34 type/constant.failure",
        ]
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

/// GEN-2d, GEN-8c, ERR-9: only a taken default reads the entry.
#[test]
fn computed_index_in_a_generic_default() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const XS: list<i64> = [1, 2]
const fn read<const I: i64, const n: i64 = XS[I + 2]>() -> i64 => n
const fn divided<const I: i64, const n: i64 = 10 // I>() -> i64 => n
const fn of<const n: i64>() -> i64 => n
const fn given<const I: i64>() -> i64 => of<XS[I + 2]>()
const fn bad_read() -> i64 => read<0>() #! type/generic.argument_constant GEN-8
const fn bad_divided() -> i64 => divided<0>() #! type/generic.argument_constant GEN-8
const fn control() -> i64 => given<0>() #! type/constant.failure GEN-8
const fn good() -> i64 => read<-1>() + divided<1>() + given<-1>() + read<0, 7>()
"#,
    )]);
}

/// ERR-9, UNIT-13: an index whose evaluation fails fails the read that takes
/// it, wherever it stands (#2514).
#[test]
fn an_index_that_fails_fails_the_read() {
    assert_eq!(
        found(
            "const BAD: i64 = XS[XS[2]]\n\
             const fn a() -> i64 => sized<f64, XS[XS[2]]>(1.0)\n\
             const fn b(t: tuple<i64, str>) -> str => t[XS[XS[2]]]\n\
             const fn c(i: i64) -> i64 => sized<f64, XS[i]>(1.0)\n"
        ),
        [
            "24 type/constant.failure",
            "25 type/constant.failure",
            "26 type/constant.failure",
            "27 type/generic.argument_constant",
        ]
    );
}

/// UNIT-9: a field's default is the last one its struct is given, reading
/// the parents in list order and then the struct's own (#2514).
#[test]
fn an_inherited_default_is_the_last_parents() {
    let shared = "abstract struct Fast {\n    speed: i64 = 2\n}\n\
                  abstract struct Slow {\n    speed: i64 = 1\n}\n\
                  abstract struct Plain {\n    speed: i64\n}\n";
    for (cruise, taken) in [
        ("struct Cruise : Fast, Slow {}", 1),
        ("struct Cruise : Slow, Fast {}", 2),
        // A parent with no default removes none.
        ("struct Cruise : Fast, Slow, Plain {}", 1),
        ("struct Cruise : Fast, Slow {\n    speed = 0\n}", 0),
    ] {
        assert_eq!(
            found(&format!(
                "{shared}{cruise}\nconst c: Cruise = Cruise()\n\
                 const fn known<const n: i64>() -> i64 requires n == {taken} => n\n\
                 const fn a() -> i64 => known<c.speed>()\n"
            )),
            [""; 0],
            "{cruise}"
        );
    }
}

/// TYPE-5, GEN-2, GEN-8: a default that names its struct's generic value
/// parameter has the value the constructor gives that, or the type of its
/// place where the constructor writes none, or a child its parent (#2514).
#[test]
fn a_default_reads_the_constructors_generic_argument() {
    let shared = "struct S<const N: i64> {\n    x: i64 = N\n    y: i64 = 0\n}\n\
                  abstract struct Base<const N: i64> {\n    x: i64 = N\n}\n\
                  struct Low<const M: i64> : Base<(M + 1)> {}\n\
                  const one: S<1> = S<1>()\n\
                  const two: S<2> = {y: 1}\n\
                  const three: Low<2> = Low<2>()\n\
                  const fn same<const n: i64, const m: i64>() -> i64 requires n == m => n\n";
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => \
             same<one.x, 1>() + same<two.x, 2>() + same<three.x, 3>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a(v: i64) -> i64 {{\n    switch v {{\n        \
             case one.x: return 1\n        case 1: return 2\n        default: return 0\n    }}\n}}\n"
        )),
        ["39 type/switch.duplicate_label"]
    );
}

/// UNIT-13: a constant that names another has its value however many names
/// are between them, alone and as a part of a struct, and a cycle is still
/// one (#2514).
#[test]
fn a_chain_of_names_is_of_any_length() {
    use std::fmt::Write;
    for last in [66, 4097] {
        let mut text = String::from("const C0: i64 = 1\n");
        for link in 1..=last {
            writeln!(text, "const C{link}: i64 = C{}", link - 1)
                .expect("a String takes what is written");
        }
        writeln!(text, "const fn a(t: tuple<i64, str>) -> str => t[C{last}]")
            .expect("a String takes what is written");
        assert_eq!(found(&text), [""; 0], "{last}");
    }
    // Each default reads the one before it.
    let mut text = String::from("struct L0 {\n    v: i64 = 1\n}\nconst P0: L0 = L0()\n");
    for link in 1..=200 {
        let before = link - 1;
        writeln!(
            text,
            "struct L{link} {{\n    v: i64 = P{before}.v\n}}\nconst P{link}: L{link} = L{link}()"
        )
        .expect("a String takes what is written");
    }
    text.push_str("const fn a(t: tuple<i64, str>) -> str => t[P200.v]\n");
    assert_eq!(found(&text), [""; 0]);
    assert_eq!(
        found(
            "const A: i64 = B\nconst B: i64 = A\nconst fn a(t: tuple<i64, str>) -> str => t[A]\n"
        ),
        ["24 name/constant.cycle", "25 name/constant.cycle"]
    );
}

/// The value functions the cases of a computed argument call, and what takes
/// one.
const COMPUTED: &str = "const K: i64 = 2\n\
    const fn double(x: i64) -> i64 => x * 2\n\
    const fn over(x: i64) -> i64 => 1 // x\n\
    const fn size(x: i64, least: i64 = 1) -> i64 {\n    let twice = double(x)\n    \
    if twice < least { return least }\n    return twice\n}\n\
    const fn down(x: i64) -> i64 => if x <= 0 { 0 } else { down(x - 1) }\n\
    const fn wide<T, const n: i64>(value: T) -> list<T, n> => [for i in 0..<n: value]\n\
    const fn pick(const n: i64) -> i64 => n\n\
    const fn depth_of(const c: Settings) -> i64 => c.width\n";

/// GEN-8c, UNIT-13, and the owner's answer O1 on hgl-compiler#2233: a generic
/// value argument may be what a value function or an `if` computes of
/// constants, and is that value: `wide<f64, double(K)>` gives a `list<f64,
/// 4>` (#2414).
#[test]
fn a_generic_argument_may_be_computed() {
    // The cases start on line 36.
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> list<f64, 4> => wide<f64, double(K)>(1.0)\n\
             const fn b() -> list<f64, 1> => wide<f64, (if K > 0 {{ 1 }} else {{ 2 }})>(1.0)\n\
             const fn c() -> list<f64, 9> => wide<f64, size(least: 9, x: 1)>(1.0)\n\
             const fn d() -> list<f64, 6> => wide<f64, size(3)>(1.0)\n\
             const fn e<const m: i64>() -> i64 => sized<f64, double(m)>(1.0)\n\
             const fn f() -> list<f64, 4> => wide(1.0, n: double(K))\n\
             const fn g() -> list<f64, 0> => wide<f64, down(3)>(1.0)\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> list<f64, 5> => wide<f64, double(K)>(1.0)\n\
             const fn b(x: i64) -> i64 => sized<f64, double(x)>(1.0)\n\
             const fn c() -> i64 => sized<f64, 4 // 0>(1.0)\n\
             const fn d() -> i64 => sized<f64, over(0)>(1.0)\n\
             const fn e() -> i64 => sized<f64, down(100000)>(1.0)\n"
        )),
        [
            "36 type/type.mismatch",
            "37 type/generic.argument_constant",
            "38 type/constant.failure",
            "39 type/constant.failure",
            "40 type/generic.argument_constant",
        ]
    );
}

/// GEN-8c, UNIT-13: a call of a generic function computes a generic value
/// argument too, where it writes what each generic parameter is (#4908).
#[test]
fn a_generic_call_computes_a_generic_argument() {
    let shared = format!(
        "{COMPUTED}struct On<const on: bool> {{ v: i64 }}\n\
         const fn count<T>(n: i64) -> i64 => n\n\
         const fn call<const k: i64>(n: i64) -> i64 => n + k\n\
         const fn last<T>(xs: list<T>) -> T => xs[1]\n\
         const fn nested<T>(n: i64) -> i64 => count<T>(n) + call<3>(0)\n\
         const fn cut<T>(n: i64) -> i64 => 1 // n\n\
         const fn fall<T>(n: i64) -> i64 => if n <= 0 {{ 0 }} else {{ fall<T>(n - 1) }}\n"
    );
    // The cases start on line 43.
    assert_eq!(
        found(&format!(
            "{shared}const fn a(x: On<(K < count<i64>(3))>) -> On<true> => x\n\
             const fn b(x: On<(count<i64>(3) + K < 3)>) -> On<false> => x\n\
             const fn c() -> list<f64, 5> => wide<f64, call<2>(3)>(1.0)\n\
             const fn d() -> list<f64, 5> => wide<f64, call(3, k: K)>(1.0)\n\
             const fn e() -> list<f64, 5> => wide<f64, last<i64>([4, 5])>(1.0)\n\
             const fn f() -> list<f64, 6> => wide<f64, nested<str>(3)>(1.0)\n\
             const fn g<const m: i64>() -> i64 => sized<f64, call<m>(1)>(1.0)\n\
             const fn h() -> list<f64, 3> => wide(1.0, n: count<str>(3))\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> list<f64, 4> => wide<f64, call<2>(3)>(1.0)\n\
             const fn b(x: i64) -> i64 => sized<f64, count<i64>(x)>(1.0)\n\
             const fn c() -> i64 => sized<f64, cut<i64>(0)>(1.0)\n\
             const fn d() -> i64 => sized<f64, fall<i64>(100000)>(1.0)\n"
        )),
        [
            "43 type/type.mismatch",
            "44 type/generic.argument_constant",
            "45 type/constant.failure",
            "46 type/generic.argument_constant",
        ]
    );
}

/// GEN-8c, CTRL-10, OPS-2, UNIT-13: an `if` whose guard compares two struct
/// constants has the value of the arm that their fields select, or the
/// program's `compare_` (OPS-12), in the argument itself and in a function that
/// it calls (#5922).
#[test]
fn a_comparison_of_struct_constants_selects_an_argument() {
    let shared = format!("{COMPUTED}const WIDE: Settings = Settings(width: 5)\n");
    // The cases start on line 37.
    assert_eq!(
        found(&format!(
            "{shared}const fn of_width() -> i64 => if settings == WIDE {{ 1 }} else {{ 2 }}\n\
             const fn a() -> list<f64, 2> => wide<f64, (if settings == WIDE {{ 1 }} else {{ 2 }})>(1.0)\n\
             const fn b() -> list<f64, 1> => wide<f64, (if settings != WIDE {{ 1 }} else {{ 2 }})>(1.0)\n\
             const fn c() -> list<f64, 2> => wide(1.0, n: (if settings == WIDE {{ 1 }} else {{ 2 }}))\n\
             const fn d() -> list<f64, 3> => wide<f64, (if settings == WIDE {{ 1 }} \
             else if WIDE == WIDE {{ 3 }} else {{ 2 }})>(1.0)\n\
             const fn e() -> list<f64, 2> => wide<f64, of_width()>(1.0)\n"
        )),
        [""; 0]
    );
    // The arm that is not taken is checked as well.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> list<f64, 2> => \
             wide<f64, (if settings == WIDE {{ \"a\" }} else {{ 2 }})>(1.0)\n"
        )),
        ["37 type/type.mismatch"]
    );
    let chosen = |size: i64| {
        format!(
            "const fn a() -> list<f64, {size}> => \
             wide<f64, (if settings == WIDE {{ 1 }} else {{ 2 }})>(1.0)\n"
        )
    };
    assert_eq!(
        found(&format!("{shared}{}", chosen(1))),
        ["37 type/type.mismatch"]
    );
    let compare = |given: &str| {
        format!("impl const fn compare_(a: Settings, b: Settings) -> CmpResult => {given}\n")
    };
    assert_eq!(
        found(&format!("{shared}{}{}", compare(".equivalent"), chosen(1))),
        [""; 0]
    );
    let fails = compare("if 1 // (a.width - a.width) == 0 { .equivalent } else { .less }");
    assert_eq!(
        found(&format!("{shared}{fails}{}", chosen(1))),
        ["38 type/constant.failure"]
    );
}

/// FN-7, UNIT-13, GEN-8c: a direct call of an anonymous function in a generic
/// value argument is one of a `const fn`, and the argument is what it gives
/// (#5339). FN-14: its body sees the names around it. One that the run gives a
/// value, and a recursion without end, leave it no constant.
#[test]
fn a_direct_call_computes_a_generic_argument() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> list<f64, 4> => wide<f64, (fn(x: i64) => x + 1)(3)>(1.0)\n\
             const fn b() -> list<f64, 5> => wide<f64, (fn(x) => x + K)(3)>(1.0)\n\
             const fn c() -> list<f64, 1> => wide(1.0, n: (fn() => 1)())\n\
             const fn d() -> list<f64, 4> => wide<f64, (fn(x: i64) {{ return x + 1 }})(3)>(1.0)\n\
             const fn e() -> list<f64, 6> => wide<f64, (fn(x: i64, y: i64) -> i64 {{\n    \
             let z = x * y\n    return z\n}})(2, 3)>(1.0)\n\
             const fn f() -> list<f64, 7> => wide<f64, (fn(x: i64) => (fn(y: i64) => x + y)(4))(3)>(1.0)\n\
             const fn g<const m: i64>() -> i64 => sized<f64, (fn(x: i64) => x + m)(1)>(1.0)\n\
             const fn h() -> i64 => g<2>()\n\
             operator sizes<const n: i64>(x: f64) -> i64\n\
             impl const fn sizes<const n: i64>(x: f64) -> i64 => n\n\
             const fn i() -> i64 => sizes<(fn(x: i64) => x + 1)(3)>(1.0)\n"
        )),
        [""; 0]
    );
    // The cases start on line 36. A written type takes no such call yet.
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> list<f64, 5> => wide<f64, (fn(x: i64) => x + 1)(3)>(1.0)\n\
             const fn b(p: i64) -> i64 => sized<f64, (fn(x: i64) => x + p)(3)>(1.0)\n\
             const fn c() -> i64 => sized<f64, (fn(x: i64) => 1 // x)(0)>(1.0)\n\
             const fn d() -> i64 => sized<f64, fall(100000)>(1.0)\n\
             const fn fall(n: i64) -> i64 => if n <= 0 {{ 0 }} else {{ (fn(x: i64) => fall(x))(n - 1) }}\n\
             struct Fixed<const n: i64> {{ v: f64 }}\n\
             const fn e(f: Fixed<(fn(x: i64) => x + 1)(3)>) -> i64 => 1\n"
        )),
        [
            "36 type/type.mismatch",
            "37 type/generic.argument_constant",
            "38 type/constant.failure",
            "39 type/generic.argument_constant",
            "42 type/generic.argument_constant",
        ]
    );
}

/// FN-7, ERR-9: an argument that the typing pass reads tells what is wrong in
/// its expression, once, and not that it has no value. One with nothing wrong
/// and no value is told once too, where its type names another parameter as well.
#[test]
fn a_fault_in_a_followed_argument_is_told_as_that() {
    let shared = format!(
        "{COMPUTED}const WIDE: Settings = Settings(width: 5)\n\
         const fn same<T, const v: T>() -> T => v\n"
    );
    // The cases start on line 38.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => sized<f64, (fn(x: i64) => \"a\")(3)>(1.0)\n\
             const fn b() -> i64 => sized<f64, (fn(x: str) => 1)(3)>(1.0)\n\
             const fn c() -> i64 => sized<f64, (fn(x: i64) => x + \"a\")(3)>(1.0)\n\
             const fn d() -> i64 => sized<f64, (fn(x: i64) {{ return }})(3)>(1.0)\n\
             const fn e() -> i64 => \
             sized<f64, (if settings == WIDE {{ 1 }} else {{ double(\"a\") }})>(1.0)\n\
             const fn f() -> i64 => same<i64, (fn(x: i64) => \"a\")(3)>()\n\
             const fn g(p: i64) -> i64 => same<i64, (fn(x: i64) => x + p)(3)>()\n\
             const fn h() -> i64 => same<i64, (fn(x: i64) => x + 1)(3)>()\n"
        )),
        [
            "38 type/type.mismatch",
            "39 type/type.mismatch",
            "40 operator/operator.no_candidate",
            "41 type/type.mismatch",
            "42 type/type.mismatch",
            "43 type/type.mismatch",
            "44 type/generic.argument_constant",
        ]
    );
}

/// FN-7, UNIT-13, GEN-8c: a module constant and the default of a parameter, an
/// option or a field give such an argument as a body does, and an argument left
/// out for a parameter written `T?` is null (UNIT-8).
#[test]
fn a_followed_argument_stands_in_a_constant_and_a_default() {
    let call = "sized<f64, (fn(x: i64) => x + 1)(3)>(1.0)";
    let chosen = "sized<f64, (if settings == WIDE { 1 } else { 2 })>(1.0)";
    for value in [call, chosen] {
        assert_eq!(
            found(&format!(
                "{COMPUTED}const WIDE: Settings = Settings(width: 5)\n\
                 const C: i64 = {value}\n\
                 const fn given(n: i64 = {value}) -> i64 => n\n\
                 const fn option{{n: i64 = {value}}}(x: i64) -> i64 => x + n\n\
                 struct Sized {{\n    n: i64 = {value}\n}}\n\
                 const fn all() -> i64 => C + given() + option(1) + Sized().n\n"
            )),
            [""; 0],
            "{value}"
        );
    }
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> list<f64, 4> => wide<f64, (fn(x: i64?) -> i64 => 4)()>(1.0)\n\
             const fn b() -> i64 => sized<f64, (fn(x: i64) -> i64 => 4)()>(1.0)\n"
        ))
        .len(),
        1
    );
}

/// GEN-8c: in a followed call too, a generic value is given in braces or by
/// name before an ordinary parameter of that name, and may have a type that a
/// later one completes. GEN-14: the call may be all that a body gives (#4908).
#[test]
fn a_followed_generic_call_binds_as_an_ordinary_one() {
    let shared = format!(
        "{COMPUTED}const fn count<T>(n: i64) -> i64 => n\n\
         const fn call<const k: i64>(n: i64) -> i64 => n + k\n\
         const fn width<const xs: list<i64, N>, const N: i64>() -> i64 => N\n\
         const fn tail<T>(n: i64) -> i64 => count<T>(n)\n\
         const fn block<T>(n: i64) -> i64 {{\n    let m = n + 1\n    return tail<T>(m)\n}}\n\
         const fn fall<T>(n: i64) -> i64 => if n <= 0 {{ 1 }} else {{ fall<T>(n - 1) }}\n"
    );
    // The cases start on line 45.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> list<f64, 5> => wide<f64, call{{k: 2}}(3)>(1.0)\n\
             const fn b() -> list<f64, 2> => wide<f64, width<[1, 7], 2>()>(1.0)\n\
             const fn c() -> list<f64, 3> => wide<f64, tail<i64>(3)>(1.0)\n\
             const fn d() -> list<f64, 4> => wide<f64, block<i64>(3)>(1.0)\n\
             const fn e() -> list<f64, 1> => wide<f64, fall<i64>(3)>(1.0)\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> list<f64, 4> => wide<f64, call{{k: 2}}(3)>(1.0)\n\
             const fn b() -> list<f64, 3> => wide<f64, width<[1, 7], 2>()>(1.0)\n\
             const fn c() -> list<f64, 4> => wide<f64, tail<i64>(3)>(1.0)\n"
        )),
        [
            "45 type/type.mismatch",
            "46 type/type.mismatch",
            "47 type/type.mismatch",
        ]
    );
}

/// GEN-8c, TYPE-10: a signature whose list size calls its own function is
/// reported, and following it ends, however many such calls it writes (#4908).
#[test]
fn a_signature_that_calls_its_own_function_ends() {
    for size in ["f<[1]>()", "f<[1]>() + f<[1]>()"] {
        for declared in [
            format!("const fn f<const xs: list<i64, {size}>>() -> i64 => 1\n"),
            format!("const fn f<const xs: list<i64>>(ys: list<i64, {size}> = [1]) -> i64 => 1\n"),
        ] {
            let source = format!("{declared}const fn a() -> i64 => sized<f64, f<[1]>()>(1.0)\n");
            assert!(!found(&source).is_empty(), "{source}");
        }
    }
}

/// TYPE-10, GEN-13, GEN-8c: only the parameter itself can accept
/// any list size. A computed argument must respect the size inside Box.
#[test]
fn a_computed_call_keeps_a_boxed_list_size() {
    let shared = "struct Tag<const n: i64> { value: i64 }\n\
                  const FIXED: Box<list<i64, 2>> = Box<list<i64, 2>>(value: [1, 2])\n\
                  const fn fixed_count(x: Box<list<i64, 2>>) -> i64 => 2\n\
                  const fn growing_count(x: Box<list<i64>>) -> i64 => 3\n";
    // TYPE-10: omitted and explicit unbounded sizes agree even inside Box.
    let accepted = format!(
        "{shared}const fn ok_tag(x: Tag<fixed_count(FIXED)>) -> i64 => x.value\n\
         const GROWING: Box<list<i64>> = Box<list<i64>>(value: [1, 2])\n\
         const fn unbounded_count(x: Box<list<i64, unbounded>>) -> i64 => 3\n\
         const fn growing_tag(x: Tag<unbounded_count(GROWING)>) -> i64 => x.value\n\
         const fn same_tag(x: Tag<growing_count(GROWING)>) -> i64 => growing_tag(x)\n"
    );
    assert_eq!(found(&accepted), [""; 0]);
    let rejected =
        format!("{shared}const fn bad_tag(x: Tag<growing_count(FIXED)>) -> i64 => x.value\n");
    assert_eq!(found(&rejected), ["28 type/generic.argument_constant"]);
}

/// FN-1, UNIT-13, and the same ruling: a `const` parameter takes a call of a
/// value function, a constructor and an `if`, of constants and of the
/// enclosing function's own `const` parameters, in a value function and in a
/// hook. What reads a value of one evaluation is still refused, and what
/// fails whatever the call is made with is `constant.failure` (ERR-9, #2414).
#[test]
fn a_const_parameter_takes_what_constants_compute() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> i64 => pick(double(K))\n\
             const fn b() -> i64 => pick(if K > 0 {{ 1 }} else {{ 2 }})\n\
             const fn c() -> i64 => depth_of(Settings(width: 1))\n\
             const fn d(const n: i64) -> i64 => pick(10 // n) + pick(double(n))\n\
             fn e(tick: i64, const n: i64) -> i64 {{\n    \
             when modified(tick) {{ return pick(double(n)) + pick(double(K)) }}\n}}\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a(x: i64) -> i64 => pick(double(x))\n\
             const fn b(x: i64) -> i64 => pick(if x > 0 {{ 1 }} else {{ 2 }})\n\
             const fn c(x: i64) -> i64 => depth_of(Settings(width: x))\n\
             const fn d() -> i64 => pick(4 // 0)\n\
             const fn e() -> i64 => pick(over(0))\n\
             fn f(tick: i64) -> i64 {{\n    when modified(tick) {{ return pick(4 // 0) }}\n}}\n"
        )),
        [
            "36 type/argument.constant",
            "37 type/argument.constant",
            "38 type/argument.constant",
            "39 type/constant.failure",
            "40 type/constant.failure",
            "42 type/constant.failure",
        ]
    );
}

/// EXPR-7, ERR-9: the report of a `const` argument whose evaluation fails
/// names a read outside a text or a `bytes`, in an ordinary call and in a hook
/// (#5733).
#[test]
fn a_failed_read_of_a_text_is_among_the_reasons() {
    let checked = module(concat!(
        "const WORD: str = \"a\"\n",
        "const fn shown(const s: str) -> str => s\n",
        "const fn a() -> str => shown(WORD[1])\n",
        "fn b(tick: i64) -> str {\n    when modified(tick) { return shown(WORD[1]) }\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 type/constant.failure ERR-9",
            "m.hgl:6:40 type/constant.failure ERR-9",
        ],
        "{}",
        checked.report
    );
    for finding in &checked.findings {
        let message = &finding.message;
        assert!(
            message.starts_with("evaluating what the `const` parameter `s` is given fails: ")
                && message.contains("reads what a list, a text, a `bytes` or a dictionary"),
            "{message}"
        );
    }
}

/// FN-1, LEX-12: an operator on a part of a date and time constant is a
/// constant expression too. One whose offset is left out is worked out as the
/// program runs, and so is its failure, which is no `constant.failure`
/// (#2414).
#[test]
fn a_part_of_a_time_stands_in_a_constant_expression() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n\
             const closes: zoned_datetime = @2026-09-03T17:30+01:00[Europe/London]\n\
             const fn a() -> i64 => pick(closes.hour + 1)\n\
             const fn b() -> i64 => pick(opens.hour + 1)\n\
             const fn c() -> i64 => pick(1 // (opens.hour - 9))\n\
             fn d(tick: i64) -> i64 {{\n    \
             when modified(tick) {{ return pick(1 // (opens.hour - 9)) }}\n}}\n"
        )),
        [""; 0]
    );
    // One whose offset is written is worked out here (TYPE-2, ERR-9).
    assert_eq!(
        found(&format!(
            "{COMPUTED}const closes: zoned_datetime = @2026-09-03T17:30+01:00[Europe/London]\n\
             const fn a() -> i64 => pick(1 // (closes.hour - 17))\n\
             const fn b() -> i64 => pick(1 // (closes.hour - 16))\n"
        )),
        ["37 type/constant.failure"]
    );
    // GEN-2: a field's default may read one of the struct's own parameter.
    assert_eq!(
        found(&format!(
            "{COMPUTED}struct Dated<const D: date> {{\n    day: date = D\n    n: i64 = D.day\n}}\n\
             const LEAP: Dated<@2024-02-29> = Dated<@2024-02-29>()\n\
             const fn a() -> i64 => sized<f64, LEAP.day.day>(1.0) + sized<f64, LEAP.n>(1.0)\n\
             const fn b() -> i64 => pick(1 // (LEAP.day.day - 29))\n\
             const fn c() -> i64 => pick(1 // (LEAP.n - 29))\n"
        )),
        ["42 type/constant.failure", "43 type/constant.failure"]
    );
    // A part of what one evaluation gives is no constant.
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a(at: zoned_datetime) -> i64 => pick(at.hour + 1)\n"
        )),
        ["36 type/argument.constant"]
    );
}

/// UNIT-13, GEN-13: a constant that a value function computes is its value,
/// so an instance and a size given it are those given the value or the call
/// written in place. One whose computation fails is `constant.failure` where
/// it is declared (ERR-9), and a part of a struct it gives is known too
/// (#2414).
#[test]
fn a_computed_constant_is_its_value() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const D: i64 = double(K)\n\
             const E: i64 = double(D) + 1\n\
             const built: Settings = Settings(width: double(1))\n\
             const fn a() -> list<f64, 4> => wide<f64, D>(1.0)\n\
             const fn b(x: list<f64, D>) -> list<f64, 4> => x\n\
             const fn c() -> list<f64, 9> => wide<f64, E>(1.0)\n\
             const fn d() -> list<f64, 2> => wide<f64, built.width>(1.0)\n"
        )),
        [""; 0]
    );
    let checked = case(&format!(
        "{COMPUTED}const D: i64 = double(K)\nconst fn a() -> i64 => \
         sized<f64, D>(1.0) + sized<f64, double(K)>(1.0) + sized<f64, 4>(1.0)\n"
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let mut given = Vec::new();
    walk_statement_nodes(&body(&checked, "a").statements, &mut |node| {
        if let Node::Expression(value) = node
            && let ExprKind::Call {
                callee: Callee::Function { generics, .. },
                ..
            } = &value.kind
            && let [_, Argument::Constant(size)] = &generics[..]
        {
            given.push(size.value.key());
        }
    });
    assert_eq!(given, vec![ConstantValue::Int(4).key(); 3]);
    assert_eq!(
        found(&format!("{COMPUTED}const F: i64 = over(0)\n")),
        ["36 type/constant.failure"]
    );
}

/// GEN-8c, UNIT-8: a default that leads back to its own function is
/// `default.cycle` and nothing else, and what waits for a generic value
/// parameter is not copied without bound (#2414).
#[test]
fn following_a_call_ends() {
    assert_eq!(
        found(
            "const fn f(x: i64 = f()) -> i64 => x\nconst fn a() -> i64 => sized<f64, f()>(1.0)\n"
        ),
        ["24 name/default.cycle"]
    );
    // Each `wide` doubles its value six times over.
    let nested = |open: &str, close: &str| {
        found(&format!(
            "const fn twice(x: i64) -> i64 => x + x\n\
             const fn eight(x: i64) -> i64 => twice(twice(twice(x)))\n\
             const fn wide(x: i64) -> i64 => eight(eight(x))\n\
             const fn a<const m: i64>() -> i64 => sized<f64, {open}m{close}>(1.0)\n"
        ))
    };
    assert_eq!(nested("wide(", ")"), [""; 0]);
    assert_eq!(
        nested("wide(wide(wide(wide(", "))))"),
        ["27 type/generic.argument_constant"]
    );
}

/// ERR-9, GEN-7l: what a `const` parameter is given is judged once, where it
/// is written, or for each instance where it names a generic value parameter,
/// through a function that is followed and for an operator too (#1915).
#[test]
fn a_const_argument_is_judged_once_or_in_its_instance() {
    let shared = format!(
        "{COMPUTED}operator op(value: i64, const n: i64) -> i64\n\
         impl const fn op(value: i64, const n: i64) -> i64 => value\n\
         const fn plain<const M: i64>() -> i64 => pick(4 // M)\n\
         const fn called<const M: i64>() -> i64 => pick(over(M))\n\
         const fn chosen<const M: i64>() -> i64 => op(1, 4 // M)\n"
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => plain<2>() + called<2>() + chosen<2>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => plain<0>()\n\
             const fn b() -> i64 => called<0>()\n\
             const fn c() -> i64 => chosen<0>()\n\
             const fn d() -> i64 => op(1, 4 // 0)\n\
             const fn e<const M: i64>() -> i64 => pick(4 // 0) + pick(4 // M)\n\
             const fn f() -> i64 => e<1>() + e<2>()\n"
        )),
        [
            "41 type/constant.failure",
            "42 type/constant.failure",
            "43 type/constant.failure",
            "44 type/constant.failure",
            "45 type/constant.failure",
        ]
    );
}

/// GEN-7a, GEN-8c, CTRL-10: an `if` whose guard names a generic value
/// parameter is worked out in each instance, in place and inside a function
/// that is followed. The value the guard does not take is not evaluated, and
/// one that names a value of the run is refused, taken or not (#2414).
#[test]
fn a_conditional_waits_for_its_instance() {
    let shared = format!(
        "{COMPUTED}const fn sign(x: i64) -> i64 {{\n    \
         if x > 0 {{ return 1 }}\n    if x < 0 {{ return 2 }}\n    return 3\n}}\n\
         const fn placed<const N: i64>() -> i64 => \
         sized<f64, (if N > 0 {{ 10 // (N - 1) }} else {{ 10 // (N + 1) }})>(1.0)\n\
         const fn called<const N: i64, const M: i64>() -> i64 => \
         sized<f64, 10 // (sign(N) - M)>(1.0)\n"
    );
    // The cases start on line 43. Each value is seen by the divisor that is
    // zero for it alone.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => placed<5>() + placed<0>() + placed<-5>()\n\
             const fn b() -> i64 => called<5, 2>() + called<-5, 3>() + called<0, 1>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => placed<1>()\n\
             const fn b() -> i64 => placed<-1>()\n\
             const fn c() -> i64 => called<5, 1>()\n\
             const fn d() -> i64 => called<-5, 2>()\n\
             const fn e() -> i64 => called<0, 3>()\n\
             const fn f(x: i64) -> i64 => sized<f64, (if true {{ 4 }} else {{ x }})>(1.0)\n"
        )),
        [
            "43 type/constant.failure",
            "44 type/constant.failure",
            "45 type/constant.failure",
            "46 type/constant.failure",
            "47 type/constant.failure",
            "48 type/generic.argument_constant",
        ]
    );
}

/// FN-1, ERR-9: what a constructor or a call given to a `const` parameter
/// evaluates fails there, and a read's base is a name or another read, and
/// nothing written in place (#2414).
#[test]
fn a_const_argument_is_judged_in_its_parts() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> i64 => depth_of(Settings(width: 4 // 0))\n\
             const fn b() -> i64 => depth_of({{width: over(0)}})\n\
             const fn c() -> i64 => pick([1][0])\n\
             const fn d() -> i64 => pick(Settings(width: 1).width)\n\
             const fn e() -> i64 => pick(XS[double(0)]) + pick(outer.inner.width + 1)\n"
        )),
        [
            "36 type/constant.failure",
            "37 type/constant.failure",
            "38 type/argument.constant",
            "39 type/argument.constant",
        ]
    );
}

/// FN-1, GEN-7l, ERR-9: what a constructor, a collection or a call given to a
/// `const` parameter evaluates is judged in each instance where it names a
/// generic value parameter, though the whole is no value that is worked out
/// (#1915).
#[test]
fn a_part_of_a_const_argument_waits_for_its_instance() {
    let shared = format!(
        "{COMPUTED}const fn first(const cs: list<Settings>) -> i64 => cs[0].width\n\
         const fn field<const M: i64>() -> i64 => depth_of(Settings(width: 4 // M))\n\
         const fn entry<const M: i64>() -> i64 => first([Settings(width: over(M))])\n\
         const fn guard<const M: i64>() -> i64 => \
         depth_of(if 4 // M > 0 {{ Settings(width: 1) }} else {{ Settings(width: 2) }})\n\
         const fn taken<const M: i64>() -> i64 => \
         depth_of(if M > 0 {{ Settings(width: 1) }} else {{ Settings(width: 4 // M) }})\n"
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => field<2>() + entry<2>() + guard<2>() + taken<2>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => field<0>()\n\
             const fn b() -> i64 => entry<0>()\n\
             const fn c() -> i64 => guard<0>()\n\
             const fn d() -> i64 => taken<0>()\n\
             const fn e() -> i64 => first([Settings(width: 4 // 0)])\n"
        )),
        [
            "41 type/constant.failure",
            "42 type/constant.failure",
            "43 type/constant.failure",
            "44 type/constant.failure",
            "45 type/constant.failure",
        ]
    );
}

/// GEN-2, FN-1, ERR-9: a field whose type names a generic parameter of its
/// struct has the type the constructor or its place gives that, and what
/// fails there is reported (#1915).
#[test]
fn a_field_of_a_generic_struct_is_judged_with_its_type() {
    let shared = format!(
        "{COMPUTED}struct Held<T> {{ value: T }}\n\
         struct Many<T> {{ values: list<T> }}\n\
         const fn take(const b: Held<i64>) -> i64 => b.value\n\
         const fn row(const r: Many<i64>) -> i64 => r.values[0]\n\
         const fn any_of<T>(const v: T) -> i64 => 1\n"
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => take(Held<i64>(value: 4 // 2)) + take(Held(value: 1))\n\
             const fn b() -> i64 => row(Many<i64>(values: [4 // 2])) + any_of(Held<i64>(value: 1))\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => take(Held<i64>(value: 4 // 0))\n\
             const fn b() -> i64 => take(Held(value: 4 // 0))\n\
             const fn c() -> i64 => take({{value: 4 // 0}})\n\
             const fn d() -> i64 => row(Many<i64>(values: [4 // 0]))\n\
             const fn e() -> i64 => any_of(Held<i64>(value: 4 // 0))\n"
        )),
        [
            "41 type/constant.failure",
            "42 type/constant.failure",
            "43 type/constant.failure",
            "44 type/constant.failure",
            "45 type/constant.failure",
        ]
    );
}

/// TYPE-14, FN-1, GEN-7l, ERR-9: what is written for a nullable struct is
/// judged as what is written for the struct (#2414).
#[test]
fn a_field_of_a_nullable_struct_is_judged_with_its_type() {
    let shared = format!(
        "{COMPUTED}struct Held<T> {{ value: T }}\n\
         struct Nest {{ held: Held<i64>? }}\n\
         const fn take(const b: Held<i64>?) -> i64 => 1\n\
         const fn nest(const n: Nest?) -> i64 => 1\n\
         const fn waits<const M: i64>() -> i64 => take({{value: 4 // M}})\n"
    );
    // The cases start on line 41.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => take({{value: 4 // 2}}) + take(null) + waits<2>()\n\
             const fn b() -> i64 => nest({{held: {{value: 4 // 2}}}}) + nest({{held: null}})\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => take({{value: 4 // 0}})\n\
             const fn b() -> i64 => waits<0>()\n\
             const fn c() -> i64 => nest({{held: {{value: 4 // 0}}}})\n\
             const fn d() -> i64 => take(Held<i64>(value: 4 // 0))\n"
        )),
        [
            "41 type/constant.failure",
            "42 type/constant.failure",
            "43 type/constant.failure",
            "44 type/constant.failure",
        ]
    );
}

/// EXPR-2, GEN-7l, ERR-9: an argument and a `let`'s initializer are evaluated
/// whether or not their value is read, so an instance in which one fails is
/// rejected (#2414).
#[test]
fn what_is_evaluated_and_not_read_still_fails() {
    let shared = format!(
        "{COMPUTED}const fn ignore(x: i64) -> i64 => 1\n\
         const fn unread(x: i64) -> i64 {{\n    let unused = 4 // x\n    return 1\n}}\n\
         const fn inside(x: i64) -> i64 {{\n    if x < 5 {{\n        let unused = 4 // x\n    }}\n    \
         return 1\n}}\n\
         const fn asked(x: i64) -> i64 {{\n    if 4 // x > 0 {{ }}\n    return 1\n}}\n\
         const fn argument<const N: i64>() -> i64 => sized<f64, ignore(4 // N)>(1.0)\n\
         const fn initial<const N: i64>() -> i64 => sized<f64, unread(N)>(1.0)\n\
         const fn nested<const N: i64>() -> i64 => sized<f64, inside(N)>(1.0)\n\
         const fn guarded<const N: i64>() -> i64 => sized<f64, asked(N)>(1.0)\n"
    );
    // The cases start on line 55.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => argument<2>() + initial<2>() + nested<9>() + guarded<2>()\n\
             const fn b() -> list<f64, 1> => wide<f64, ignore(4 // 2)>(1.0)\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => argument<0>()\n\
             const fn b() -> i64 => initial<0>()\n\
             const fn c() -> i64 => nested<0>()\n\
             const fn d() -> i64 => guarded<0>()\n\
             const fn e() -> i64 => sized<f64, inside(0)>(1.0)\n"
        )),
        [
            "55 type/constant.failure",
            "56 type/constant.failure",
            "57 type/constant.failure",
            "58 type/constant.failure",
            "59 type/constant.failure",
        ]
    );
}

/// CTRL-10, EXPR-5: each value of an `if` given to a generic value parameter
/// is a value of the parameter's type, evaluated or not. One that would fail,
/// or call without end, is not evaluated (#2414).
#[test]
fn each_value_of_an_if_has_the_type_of_its_place() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn onward(x: i64) -> i64 => 1 + (if x == 0 {{ 0 }} else {{ onward(x - 1) }})\n\
             const fn a() -> i64 => sized<f64, (if true {{ 4 }} else {{ 4 // 0 }})>(1.0)\n\
             const fn b() -> i64 => sized<f64, (if true {{ 4 }} else {{ down(100000) }})>(1.0)\n\
             const fn c() -> i64 => sized<f64, onward(2)>(1.0)\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn a() -> i64 => sized<f64, (if true {{ 4 }} else {{ \"bad\" }})>(1.0)\n\
             const fn b() -> i64 => sized<f64, (if false {{ null }} else {{ 4 }})>(1.0)\n\
             const fn c() -> i64 => sized<f64, (if true {{ 4 }} else if 1 {{ 5 }} else {{ 6 }})>(1.0)\n\
             const fn d<const N: i64>() -> i64 => \
             sized<f64, (if N > 0 {{ 4 }} else {{ \"bad\" }})>(1.0)\n"
        )),
        [
            "36 type/type.mismatch",
            "37 type/type.mismatch",
            "38 type/type.mismatch",
            "39 type/type.mismatch",
        ]
    );
}

/// EXPR-2, CTRL-10, GEN-7l, ERR-9: a value of an `if` that fails where it is
/// evaluated fails there too when nothing reads it (#2414).
#[test]
fn a_failing_value_of_an_unread_if_waits_for_its_instance() {
    let shared = format!(
        "{COMPUTED}const fn ignore(x: i64) -> i64 => 1\n\
         const fn unread(b: bool) -> i64 {{\n    if b {{\n        let unused = 4 // 0\n    }}\n    \
         return 1\n}}\n\
         const fn argument<const B: bool>() -> i64 => \
         sized<f64, ignore(if B {{ 4 // 0 }} else {{ 2 }})>(1.0)\n\
         const fn other<const B: bool>() -> i64 => \
         sized<f64, ignore(if B {{ 2 }} else {{ 4 // 0 }})>(1.0)\n\
         const fn statement<const B: bool>() -> i64 => sized<f64, unread(B)>(1.0)\n"
    );
    // The cases start on line 46.
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => argument<false>() + other<true>() + statement<false>()\n"
        )),
        [""; 0]
    );
    assert_eq!(
        found(&format!(
            "{shared}const fn a() -> i64 => argument<true>()\n\
             const fn b() -> i64 => other<false>()\n\
             const fn c() -> i64 => statement<true>()\n"
        )),
        [
            "46 type/constant.failure",
            "47 type/constant.failure",
            "48 type/constant.failure",
        ]
    );
}

/// EXPR-2, CTRL-10: a call in a value of an `if` that is not evaluated is
/// held to its function's signature, whether or not the function is one that
/// is followed (#2414).
#[test]
fn a_call_that_is_not_evaluated_is_held_to_its_signature() {
    let shared = format!(
        "{COMPUTED}const fn text(x: i64) -> str => \"t\"\n\
         const fn length(s: str, by: i64 = 1) -> i64 => 3\n\
         const fn first<T>(x: T, n: i64) -> i64 => n\n\
         const fn maybe(x: i64?) -> i64 => 3\n\
         const fn real(x: f64) -> i64 => 3\n"
    );
    // The cases start on line 41.
    let place = |value: &str, name: &str| {
        format!(
            "const fn {name}() -> i64 => sized<f64, (if true {{ 4 }} else {{ {value} }})>(1.0)\n"
        )
    };
    let accepted = [
        "down(100000)",
        "double(down(100000))",
        "double(4 // 0)",
        "length(\"a\")",
        "length(by: 2, s: text(1))",
        "first<str>(\"a\", 2)",
        "first(\"a\", n: 2)",
        "maybe()",
        "maybe(null)",
        "maybe(1)",
        "real(1)",
        "depth_of(Settings(width: 1))",
    ];
    for value in accepted {
        let source = format!("{shared}{}", place(value, "a"));
        assert_eq!(found(&source), [""; 0], "{value}");
    }
    let rejected = [
        "double(\"bad\")",
        "1 + double(\"bad\")",
        "double(double(\"bad\"))",
        "double(text(1))",
        "double(null)",
        "double()",
        "double(1, 2)",
        "double(y: 1)",
        "double<i64>(1)",
        "double(Settings(width: 1))",
        "double(Box<i64>(value: 1))",
        "double([1])",
        "length(\"a\", by: \"b\")",
        "first<str>(\"a\", \"b\")",
        "first<str>(\"a\")",
        "first<str>(\"a\", 2, 3)",
        "first<str>(1, 2)",
        "depth_of(Settings(width: \"bad\"))",
        "depth_of(Box<i64>(value: 1))",
        "if double(\"bad\") > 0 { 1 } else { 2 }",
        "text(1)",
    ];
    for value in rejected {
        let source = format!("{shared}{}", place(value, "a"));
        let found = found(&source);
        assert!(
            !found.is_empty() && found.iter().all(|one| one.starts_with("41 ")),
            "{value}: {found:?}"
        );
    }
}

/// CTRL-10, EXPR-2: the same holds where an operator, a function reference
/// or a parameter whose type another gives takes the argument, and where the
/// parameter is written without a type, which a struct may give (GEN-13)
/// (#2414).
#[test]
fn a_computed_argument_is_held_to_its_place_wherever_it_is_given() {
    let shared = format!(
        "{COMPUTED}operator kept<const n: i64>(x: f64) -> i64\n\
         impl const fn kept<const n: i64>(x: f64) -> i64 => n\n\
         operator typed<T, const v: T>(x: f64) -> i64\n\
         impl const fn typed<T, const v: T>(x: f64) -> i64 => 1\n\
         const fn of<T, const v: T>(x: f64) -> i64 => 1\n\
         const fn apply(f: const fn(f64) -> i64) -> i64 => f(1.0)\n\
         const fn numeric<N>(x: f64) -> i64 requires type(N) in {{i64, f64}} => 1\n\
         const fn loose<N>(x: f64) -> i64 => 1\n\
         struct Tag<const n: i64> {{ v: i64 }}\n\
         const fn placed<N>(x: Tag<N>) -> i64 => 1\n\
         operator tagged<N>(x: Tag<N>) -> i64\n\
         impl const fn tagged<N>(x: Tag<N>) -> i64 => 1\n"
    );
    // The cases start on line 48.
    for call in [
        "kept<(VALUE)>(1.0)",
        "typed<i64, (VALUE)>(1.0)",
        "of<i64, (VALUE)>(1.0)",
        "apply(sized<f64, (VALUE)>)",
        "sized(1.0, n: (VALUE))",
        "numeric<(VALUE)>(1.0)",
        "numeric(1.0, N: (VALUE))",
        "apply(numeric<(VALUE)>)",
        "loose<(VALUE)>(1.0)",
        "placed<(VALUE)>(Tag<4>(v: 1))",
        "tagged<(VALUE)>(Tag<4>(v: 1))",
    ] {
        let source = |value: &str| {
            let call = call.replace("VALUE", &format!("if true {{ 4 }} else {{ {value} }}"));
            format!("{shared}const fn a() -> i64 => {call}\n")
        };
        assert_eq!(found(&source("double(1)")), [""; 0], "{call}");
        let found = found(&source("double(\"bad\")"));
        assert!(
            found.len() == 1 && found[0].starts_with("48 "),
            "{call}: {found:?}"
        );
    }
}

/// EXPR-2: a call nested in the values of `if`s that are not evaluated is
/// read a bounded number of times: the check ends where each level would
/// double the work of the one inside it (#2414).
#[test]
fn nested_calls_that_are_not_evaluated_are_read_in_bounded_work() {
    let nested = |inmost: &'static str| {
        let value = (0..30).fold(inmost.to_string(), |inner, _| {
            format!("if true {{ 4 }} else {{ double({inner}) }}")
        });
        format!("{COMPUTED}const fn a() -> i64 => sized<f64, ({value})>(1.0)\n")
    };
    // The stack the compiler gives the analyser, as for any nested source.
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(move || {
            assert_eq!(found(&nested("1")), [""; 0]);
            assert_eq!(found(&nested("\"bad\"")).len(), 1);
        })
        .expect("a thread starts")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

/// UNIT-8, TYPE-14: a nullable parameter that a call leaves out is null
/// (#2414).
#[test]
fn a_nullable_parameter_left_out_is_null() {
    assert_eq!(
        found(&format!(
            "{COMPUTED}const fn count(x: i64?) -> i64 => 4\n\
             const fn told(x: i64?) -> i64 => if x == null {{ 3 }} else {{ 5 }}\n\
             const fn a() -> list<f64, 4> => wide<f64, count()>(1.0)\n\
             const fn b() -> list<f64, 3> => wide<f64, told()>(1.0)\n\
             const fn c() -> list<f64, 5> => wide<f64, told(1)>(1.0)\n"
        )),
        [""; 0]
    );
}

/// GEN-3, GEN-7, TYPE-7: two generic value parameters of one enum that the
/// `requires` equates are one member, so a type of the one is a type of the
/// other in the body, as with `i64` (#2514). Without it they are two.
#[test]
fn equated_enum_parameters_are_one_member() {
    let source = |condition: &str| {
        module(&format!(
            "enum Mode {{ fast, slow }}\n\
             struct Tag<const m: Mode> {{ v: i64 }}\n\
             const fn same<const a: Mode, const b: Mode>(x: Tag<a>) -> Tag<b>{condition} => x\n"
        ))
    };
    let checked = source(" requires a == b");
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let checked = source("");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// GEN-3, GEN-7, TYPE-7: an equality with a named member makes the parameter
/// that member in the body, and no other (#2514).
#[test]
fn an_enum_parameter_equated_with_a_member_is_that_member() {
    let source = |result: &str| {
        module(&format!(
            "enum Mode {{ fast, slow }}\n\
             struct Tag<const m: Mode> {{ v: i64 }}\n\
             const fn kept<const a: Mode>(x: Tag<a>) -> Tag<{result}> \
             requires a == Mode.fast => x\n"
        ))
    };
    let checked = source("Mode.fast");
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let checked = source("Mode.slow");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// TYPE-5, LEX-9, ERR-9: a field whose label is a reserved word is judged as
/// any other is (#2414).
#[test]
fn a_reserved_word_field_of_a_const_argument_is_judged() {
    let source = |value: &str| {
        format!(
            "{COMPUTED}struct Worded {{ switch: i64 }}\n\
             const fn take(const w: Worded) -> i64 => 1\n\
             const fn a() -> i64 => take({{switch: {value}}})\n"
        )
    };
    assert_eq!(found(&source("4 // 2")), [""; 0]);
    assert_eq!(found(&source("4 // 0")), ["38 type/constant.failure"]);
}

/// ERR-9, TYPE-5: braces that construct a struct are judged in the arm an `if`
/// selects, as where they are the whole argument, and in no other arm.
#[test]
fn braces_in_the_selected_arm_of_an_if_are_judged() {
    let shared = "struct Sized {\n    width: i64\n}\n\
                  const fn wide_of(const s: Sized) -> i64 => s.width\n\
                  const fn uses() -> i64 => ";
    let uses = |given: &str| found(&format!("{shared}wide_of({given})\n"));
    let failing = uses("{width: 4 // 0}");
    assert_eq!(failing.len(), 1);
    assert!(failing[0].ends_with("type/constant.failure"), "{failing:?}");
    for selected in [
        "if true { {width: 4 // 0} } else { {width: 1} }",
        "if false { {width: 1} } else if true { {width: 4 // 0} } else { {width: 1} }",
        "if false { {width: 1} } else if false { {width: 1} } else { {width: 4 // 0} }",
        "if true { if true { {width: 4 // 0} } else { {width: 1} } } else { {width: 1} }",
    ] {
        assert_eq!(uses(selected), failing, "{selected}");
    }
    for other in [
        "if true { {width: 1} } else { {width: 4 // 0} }",
        "if false { {width: 4 // 0} } else if true { {width: 1} } else { {width: 4 // 0} }",
    ] {
        assert_eq!(uses(other), [""; 0], "{other}");
    }
}

/// ERR-9, EXPR-1, EXPR-6: grouping and a sibling that waits for the
/// caller do not hide a failure. A conditional right operand can wait.
#[test]
fn a_required_operand_fails_even_beside_a_const_input() {
    let reports = found(
        r#"const fn settings_of(const s: Settings) -> i64 => s.width
const fn take(const n: i64) -> i64 => n
const fn truth(const b: bool) -> bool => b
const fn a() -> i64 => settings_of(({width: 4 // 0}))
const fn b(const c: i64) -> i64 => take((4 // 0) + c)
const fn d(const c: i64) -> i64 => take(c + (4 // 0))
const fn e(const c: bool) -> bool => truth(c && (4 // 0 == 1))
const fn f(const c: i64) -> i64 => take(-((4 // 0) + c))
const fn g(const c: bool) -> bool => truth(!((4 // 0 == 1) || c))
const fn least() -> i64 => take(-9223372036854775808)
"#,
    );
    assert_eq!(
        reports,
        [
            "27 type/constant.failure",
            "28 type/constant.failure",
            "29 type/constant.failure",
            "31 type/constant.failure",
            "32 type/constant.failure",
        ]
    );
}

/// FN-1, GEN-16b, ERR-2: required value calls and result constructors
/// preserve the distinction between fixed and varying arguments.
#[test]
fn required_calls_and_result_tags_of_constants_are_constant() {
    common::marked(&[(
        "m.hgl",
        r#"module m
operator step<T>(x: T) -> T
const fn keep<T>(const a: T) -> T => a
const fn relay<T>(const a: T) -> T requires step(T) -> T => keep(step(a))
const fn tagged(const x: result<i64, error>) -> bool => true
const fn tag() -> bool => tagged(ok(1))
const fn varying<T>(a: T) -> T requires step(T) -> T => keep(step(a)) #! type/argument.constant FN-1
const fn dynamic(x: i64) -> bool => tagged(ok(x)) #! type/argument.constant FN-1
"#,
    )]);
}

/// GEN-2d, UNIT-8: a field default reads the supplied or defaulted value.
#[test]
fn field_defaults_see_dependent_and_defaulted_parameters() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Boxed<T, const X: T> { v: T = X }
const B: Boxed<i64, 3> = Boxed<i64, 3>()
struct Fixed<const X: i64 = 3> { v: i64 = X }
const F: Fixed = Fixed()
"#,
    )]);
}

/// GEN-3, GEN-7l: a required equality decides an if inside a generic argument.
#[test]
fn an_equality_chooses_the_size() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn pick(n: i64) -> i64 => if n == 1 { 2 } else { 3 }
const fn placed<const N: i64>(xs: list<i64, N>) -> list<i64, N> => xs
const fn relay<const N: i64>(xs: list<i64, 2>) -> list<i64, 2> requires N == 1 => placed<pick(N)>(xs)
"#,
    )]);
}

/// OPS-2, GEN-7l: a local comparison governs the extent for both forms of
/// the same struct value.
#[test]
fn a_selected_struct_comparison_decides_the_size() {
    let checked = case(
        r#"impl const fn compare_(lhs: Settings, rhs: Settings) -> CmpResult => .unordered
const fn chosen(x: Settings) -> i64 => if x == x { -1 } else { 1 }
native const fn wide<const N: i64>() -> list<i64, N>
const fn build_it<const X: Settings>() -> bool {
    let xs = wide<chosen(X)>()
    return true
}
const fn from_name() -> bool => build_it<settings>()
const fn from_inline() -> bool => build_it<Settings(width: 3, name: "z")>()
"#,
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let id = sole_specialization(&checked, "build_it");
    let instance = checked.program.instance(id);
    let mut sizes = Vec::new();
    walk_statement_nodes(&instance.body().statements, &mut |node| {
        if let Node::Expression(value) = node
            && let ExprKind::Call { callee, .. } = &value.kind
            && let [Argument::Constant(size)] = callee.generics()
        {
            sizes.push(size.value.key());
        }
    });
    assert_eq!(sizes, [ConstantValue::Int(1).key()]);
}

/// GEN-13: collect the instances made for a function in the case.
fn specializations(checked: &Checked, name: &str) -> Vec<hgl_program::instance_set::InstanceId> {
    let program = &checked.program;
    let (module, declaration) = program
        .modules
        .iter()
        .enumerate()
        .find_map(|(module, unit)| {
            unit.declarations
                .iter()
                .position(|item| item.name == name)
                .map(|declaration| (module, declaration))
        })
        .expect("function declaration");
    common::monomorphise(program);
    program
        .instances()
        .of_declaration((module, declaration))
        .to_vec()
}

/// GEN-13: both spellings ask for one instance.
fn sole_specialization(checked: &Checked, name: &str) -> hgl_program::instance_set::InstanceId {
    let instances = specializations(checked, name);
    let [id] = instances.as_slice() else {
        panic!("expected one instance of {name}");
    };
    *id
}

/// GEN-13c, UNIT-13: inherited fields distinguish constants even when
/// the declaration reader has already visited the exporting module.
#[test]
fn inherited_values_distinguish_instances_in_either_module_order() {
    // Modules are read in path order, so put the exporter on each side of m.
    for owner in ["a", "z"] {
        let declarations = format!(
            "module {owner}
export abstract struct Base {{ id: i64 }}
export struct Child: Base {{}}
export const FIRST: Child = Child(id: 1)
export const SECOND: Child = Child(id: 2)
"
        );
        let calls = format!(
            "module m
use {owner}::{{Child, FIRST, SECOND}}
const fn inspect<const X: Child>() -> i64 => X.id
const fn both() -> i64 => inspect<FIRST>() + inspect<SECOND>()
"
        );
        let checked = check(&[("types.hgl", &declarations), ("m.hgl", &calls)]);
        assert!(checked.summary().is_empty(), "{}", checked.report);
        let mut keys = specializations(&checked, "inspect")
            .into_iter()
            .map(|id| {
                checked.program.instance(id).key().generics[0]
                    .text()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(
            keys,
            [
                format!("{owner}::Child(id: 1)"),
                format!("{owner}::Child(id: 2)")
            ]
        );
    }
}

/// GEN-8c, GEN-13: keep nested and inherited fields in the same slot order
/// for named and inline arguments.
#[test]
fn struct_spelling_does_not_change_the_instance() {
    let checked = case(
        r#"abstract struct BaseSettings { inner: Settings }
struct DerivedSettings : BaseSettings { count: i64 }
const SAVED: DerivedSettings = DerivedSettings(inner: Settings(width: 3, name: "z"), count: 4)
const fn inspect<const X: DerivedSettings>() -> i64 => X.count
const fn nested_named() -> i64 => inspect<SAVED>()
const fn nested_inline() -> i64 => inspect<DerivedSettings(inner: Settings(width: 3, name: "z"), count: 4)>()
"#,
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    sole_specialization(&checked, "inspect");
}

/// EXPR-6, OPS-12: a unary wrapper must still evaluate the selected comparison.
#[test]
fn a_negated_constant_comparison_uses_the_selected_candidate() {
    let checked = case(
        r#"impl const fn compare_(lhs: Settings, rhs: Settings) -> CmpResult => .unordered
struct Truth<const B: bool> { value: i64 }
native const fn flag<const B: bool>() -> Truth<B>
const fn negated() -> Truth<true> => flag<(!(Settings(width: 3, name: "z") == Settings(width: 3, name: "z")))>()
"#,
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-44, GEN-45, OPS-12: a closed order uses the selected comparison
/// with its omitted option. A scalar comparison still uses Core's order.
#[test]
fn a_constant_order_uses_the_selected_comparison_and_its_default() {
    let checked = module(
        r#"
struct Ranked { rank: i64 }
impl const fn compare_(lhs: Ranked, rhs: Ranked, bias: i64 = 1) -> CmpResult =>
    if bias == 1 { .less } else { .greater }
struct Flag<const B: bool> { value: i64 }
native const fn read_flag<const B: bool>() -> Flag<B>
const fn ranked() -> Flag<true> => read_flag<(Ranked(rank: 2) < Ranked(rank: 1))>()
const fn scalar() -> Flag<false> => read_flag<(2 < 1)>()
"#,
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// ERR-9, GEN-7l: a selected comparison that fails has no constant
/// result and is reported when the instance needs its list extent.
#[test]
fn a_failed_struct_comparison_rejects_a_required_constant() {
    let checked = case(
        r#"impl const fn compare_(lhs: Settings, rhs: Settings) -> CmpResult =>
    if 1 // (lhs.width - rhs.width) == 0 { .equivalent } else { .unordered }
const fn extent(x: Settings) -> i64 => if x == x { 2 } else { 1 }
native const fn wide<const N: i64>() -> list<i64, N>
const fn build_it<const X: Settings>() -> bool {
    let xs = wide<extent(X)>()
    return true
}
const fn trigger() -> bool => build_it<Settings(width: 3, name: "z")>()
"#,
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "type/constant.failure"),
        "{}",
        checked.report
    );
}

/// GEN-7l, TYPE-10: the instance supplies the struct in the size guard.
#[test]
fn a_struct_comparison_decides_a_negative_size() {
    let source = |ty: &str, value: &str, extra: &str| {
        format!(
            r#"const fn chosen(x: {ty}) -> i64 => if x == x {{ -1 }} else {{ 1 }}
native const fn wide<const N: i64>() -> list<i64, N>
const fn build_it<const X: {ty}>() -> bool {{
    let xs = wide<chosen(X)>()
    return true
}}
const fn trigger() -> bool => build_it<{value}>()
{extra}
"#
        )
    };
    // GEN-43, OPS-12, GEN-5: an unrelated overload cannot change core equality.
    let unrelated = r#"struct Quote { price: i64 }
struct DifferentQuote { price: i64 }
impl const fn compare_(lhs: Quote, rhs: DifferentQuote) -> CmpResult => .equivalent"#;
    // GEN-7l, ERR-9, CTRL-10: the diagnostic read must select the same
    // arm as specialization even with another equality in scope.
    let guarded = source("Settings", "settings", unrelated);
    let fails = guarded.replace("-1", "4 // 0");
    assert_eq!(found(&fails), ["30 type/constant.failure"]);
    assert_eq!(found(&fails.replace("x == x", "x != x")), [""; 0]);
    // EXPR-9: the selected value can also repeat a dictionary key.
    let keys = guarded
        .replace(
            "native const fn wide<const N: i64>() -> list<i64, N>",
            "const fn wide<const D: dict<i64, i64>>() -> i64 => len(D)",
        )
        .replace("wide<chosen(X)>", "wide<{chosen(X): 1, -1: 2}>");
    assert_eq!(found(&keys), ["30 type/dict.duplicate_key"]);
    assert_eq!(found(&keys.replace("x == x", "x != x")), [""; 0]);
    // ERR-9: so it can where no instance is made, and is told once there too.
    let written = "const fn flags<const D: dict<bool, i64>>() -> i64 => len(D)\n\
                   const fn direct() -> i64 => flags<{(settings == settings): 1, true: 2}>()\n";
    let codes = |source: &str| -> Vec<_> {
        (found(source).iter())
            .map(|finding| finding.split(' ').nth(1).unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(codes(written), ["type/dict.duplicate_key"]);
    assert_eq!(found(&written.replace("==", "!=")), [""; 0]);
    // EXPR-9: two keys that each repeat another one are two faults.
    let twice = written.replace("true: 2", "true: 2, (settings != settings): 3, false: 4");
    assert_eq!(codes(&twice), ["type/dict.duplicate_key"; 2]);
    // EXPR-9, ERR-9: so can it repeat a set's member, which is one fault too.
    let members = keys
        .replace("dict<i64, i64>", "set<i64>")
        .replace("{chosen(X): 1, -1: 2}", "{chosen(X), -1}");
    assert_eq!(found(&members), ["30 type/set.duplicate_member"]);
    assert_eq!(found(&members.replace("x == x", "x != x")), [""; 0]);
    // ERR-9, EXPR-9: each pair of one set or dictionary has its report.
    let other = "const fn other(x: Settings) -> i64 => if x == x { -2 } else { 2 }";
    for (text, one, two, code) in [
        (
            &members,
            "{chosen(X), -1}",
            "{chosen(X), -1, other(X), -2}",
            "30 type/set.duplicate_member",
        ),
        (
            &keys,
            "{chosen(X): 1, -1: 2}",
            "{chosen(X): 1, -1: 2, other(X): 3, -2: 4}",
            "30 type/dict.duplicate_key",
        ),
    ] {
        let pairs = format!("{}{other}\n", text.replace(one, two));
        assert_eq!(found(&pairs), [code, code], "{}", case(&pairs).report);
    }
    // ERR-9, CTRL-10: another fault in the argument, the type of the value
    // that the `if` does not take, hides no failure of the instance. The key
    // that waits for `X` has the body read again there.
    let mixed = keys.replace("-1 }", "4 // 0 }").replace(
        "{chosen(X): 1, -1: 2}",
        "{kept(X): 1, 2: chosen(X), 3: (if true { 1 } else { \"bad\" })}",
    );
    let kept = "const fn kept(x: Settings) -> i64 => if x == x { -1 } else { 1 }";
    assert_eq!(
        found(&format!("{mixed}{kept}\n")),
        ["27 type/type.mismatch", "30 type/constant.failure"]
    );
    // ERR-9, EXPR-9: nor does a repeat hide the failure of another part.
    let both = keys
        .replace(
            "const D: dict<i64, i64>",
            "const D: tuple<dict<i64, i64>, i64>",
        )
        .replace("len(D)", "D[1]")
        .replace(
            "{chosen(X): 1, -1: 2}",
            "({chosen(X): 1, -1: 2}, broken(X))",
        );
    let broken = "const fn broken(x: Settings) -> i64 => if x == x { 4 // 0 } else { 1 }";
    let both = format!("{both}{broken}\n");
    assert_eq!(
        found(&both),
        ["30 type/dict.duplicate_key", "30 type/constant.failure"]
    );
    assert_eq!(
        found(&both.replace("4 // 0", "4")),
        ["30 type/dict.duplicate_key"]
    );
    let boxes = "impl const fn compare_(lhs: Box<str>, rhs: Box<str>) -> CmpResult => .equivalent";
    // GEN-2, GEN-6: a mismatched constructor supplies no applicable candidate.
    let lists = "impl const fn compare_<T>(lhs: Box<list<T>>, rhs: Box<list<T>>) -> CmpResult => .unordered";
    for (ty, value) in [
        ("Settings", "settings"),
        ("Outer", "outer"),
        ("Box<f64>", "held"),
    ] {
        for extra in ["", unrelated, boxes, lists] {
            assert_eq!(
                found(&source(ty, value, extra)),
                ["30 type/list.size"],
                "{ty} {extra}"
            );
        }
    }
    // TYPE-6: a candidate for another application of the parent cannot win.
    let child = r#"abstract struct Base<T> { value: T }
struct Child : Base<i64> {}
const CHILD: Child = Child(value: 1)
impl const fn compare_(lhs: Base<str>, rhs: Base<str>) -> CmpResult => .unordered"#;
    assert_eq!(
        found(&source("Child", "CHILD", child)),
        ["30 type/list.size"]
    );
    let custom = "impl const fn compare_(lhs: Settings, rhs: Settings) -> CmpResult => .unordered";
    assert!(found(&source("Settings", "settings", custom)).is_empty());
    // OPS-2: the outer struct delegates equality of its Settings field.
    assert!(found(&source("Outer", "outer", custom)).is_empty());
    // OPS-2, OPS-14: the enum has no compare_, so the tuple falls back
    // to structural equality and still selects the Settings comparison.
    let tuple = format!(
        r#"{custom}
enum Marker {{ ready }}
struct Record {{ pair: tuple<Settings, Marker> }}
const RECORD: Record = Record(pair: (settings, Marker.ready))"#
    );
    assert!(found(&source("Record", "RECORD", &tuple)).is_empty());
    // GEN-6: the omitted option is not a third operand.
    let scaled = "impl const fn compare_(lhs: Settings, rhs: Settings, scale: i64 = 1) -> CmpResult => .unordered";
    assert_eq!(found(&source("Settings", "settings", scaled)), [""; 0]);
    // OPS-2: a user comparison for a leaf also changes structural equality.
    let tone = r#"enum Tone { dark, light }
struct Paint { tone: Tone }
const PAINT: Paint = Paint(tone: Tone.dark)
impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult => .unordered"#;
    assert_eq!(found(&source("Paint", "PAINT", tone)), [""; 0]);
    // OPS-2: keys have their own equality. Only a dictionary's
    // values participate in selection.
    for (ty, literal) in [
        ("set<Tone>", "{Tone.dark, Tone.light}"),
        ("dict<Tone, i64>", "{Tone.dark: 1}"),
    ] {
        let keys = tone
            .replace("tone: Tone }", &format!("tone: {ty} }}"))
            .replace("tone: Tone.dark", &format!("tone: {literal}"));
        assert_eq!(
            found(&source("Paint", "PAINT", &keys)),
            ["30 type/list.size"]
        );
    }
    // TST-1: even an exact candidate in a test is invisible to trigger.
    let local = format!("test local {{\n    {custom}\n    assert true\n}}");
    assert_eq!(
        found(&source("Settings", "settings", &local)),
        ["30 type/list.size"]
    );
    // TST-26: a module function's generic value argument keeps its production
    // candidates even when called from a test; a test's own function sees the
    // test's candidate (TST-1).
    let inside = source("Settings", "settings", &local)
        .replace("const fn trigger() -> bool => build_it<settings>()", "")
        .replace("assert true", "assert build_it<settings>()");
    assert_eq!(found(&inside), ["33 type/list.size"]);
    let own_local = format!(
        "test local {{\n    {custom}\n    \
         const fn own_build<const X: Settings>() -> bool {{\n        \
         let xs = wide<chosen(X)>()\n        \
         return true\n    }}\n    \
         assert own_build<settings>()\n}}"
    );
    let own_inside = source("Settings", "settings", &own_local)
        .replace("const fn trigger() -> bool => build_it<settings>()", "");
    assert_eq!(found(&own_inside), [""; 0]);
    // NUM-5: a nested NaN compares unequal even through the same name.
    let nested = r#"struct Reading { value: f64 }
struct Sample { reading: Reading }
const READING_SAMPLE: Sample = Sample(reading: Reading(value: 0.0 / 0.0))"#;
    let nan = source("Sample", "READING_SAMPLE", nested);
    assert_eq!(found(&nan), [""; 0]);
    // OPS-12: an unrelated compare_ still leaves the core complement in place.
    let different = nan.replace("x == x", "x != x");
    assert_eq!(found(&different), ["30 type/list.size"]);
    let other = "impl const fn compare_(lhs: Settings, rhs: Settings) -> CmpResult => .equivalent";
    assert_eq!(
        found(&format!("{different}{other}\n")),
        ["30 type/list.size"]
    );
    let direct = other.replace("Settings", "Sample");
    assert_eq!(found(&format!("{different}{direct}\n")), [""; 0]);
}

/// FN-1, ERR-2, ERR-9, GEN-7l: the selected result side supplies the
/// payload type. Only the instance with a zero divisor fails.
#[test]
fn result_payloads_are_required_constants() {
    let reports = found(
        r#"const fn tagged(const r: result<i64, str>) -> bool => true
const fn failed(const r: result<str, i64>) -> bool => true
const fn a() -> bool => tagged(ok(4 // 0))
const fn b() -> bool => failed((err(4 // 0)))
const fn divide_by<const N: i64>() -> bool => tagged(ok(4 // N))
const fn good() -> bool => divide_by<2>()
const fn bad() -> bool => divide_by<0>()
"#,
    );
    assert_eq!(
        reports,
        [
            "26 type/constant.failure",
            "27 type/constant.failure",
            "30 type/constant.failure",
        ]
    );
}

/// GEN-8c, ERR-12, TST-11: raises cannot catch a required constant
/// read. Passing the optional field to an optional slot is valid.
#[test]
fn a_failed_generic_argument_rejects_even_inside_raises() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Fields { maybe: i64? }
const fn fields() -> Fields => Fields(maybe: null)
const ROW: Fields = fields()
const ABSENT: any? = ROW.maybe
const fn optional_value<const X: any?>() -> any? => X
const fn relay_value<const X: any>() -> any? => optional_value<X>()
test projected {
    assert optional_value<ABSENT>() == null
    assert raises("value.null") { relay_value<ABSENT>() } #! type/constant.failure GEN-8
}
"#,
    )]);
}

/// TYPE-9, UNIT-13 (#5324): a part read through an `atomic<...>` field, entry
/// or position is the value written for it, as it is without `atomic`.
#[test]
fn a_part_behind_an_atomic_is_its_value() {
    let shared = "struct P { v: i64 }
struct Z<const n: i64> { w: i64 }
struct Held {
    one: atomic<P>
    many: list<atomic<P>>
    numbers: atomic<list<i64>>
    named: atomic<dict<str, i64>>
    by: dict<str, atomic<P>>
    pair: tuple<atomic<P>, i64>
    maybe: atomic<P?>
    plain: atomic<i64>
}
const H: Held = Held(one: P(v: 4), many: [P(v: 4)], numbers: [4], named: {\"a\": 4},
    by: {\"a\": P(v: 4)}, pair: (P(v: 4), 4), maybe: null, plain: 4)
const K: Held = {one: {v: 4}, many: [{v: 4}], numbers: [4], named: {\"a\": 4},
    by: {\"a\": {v: 4}}, pair: ({v: 4}, 4), plain: 4}
const PART: P = H.many[0]
";
    for part in [
        "one.v",
        "many[0].v",
        "numbers[0]",
        "named[\"a\"]",
        "by[\"a\"].v",
        "pair[0].v",
        "plain",
    ] {
        for of in ["H", "K"] {
            let text = |size: i64| {
                format!(
                    "{shared}const fn place(x: Z<{of}.{part}>) -> Z<{size}> => x\n\
                     const NAMED: i64 = {of}.{part}\n\
                     const fn through(x: Z<NAMED>) -> Z<{size}> => x\n"
                )
            };
            let accepted = case(&text(4));
            assert!(
                accepted.summary().is_empty(),
                "{of}.{part}\n{}",
                accepted.report
            );
            assert_eq!(case(&text(5)).summary().len(), 2, "{of}.{part}");
        }
    }
    let whole = case(&format!(
        "{shared}const fn taken(x: Z<PART.v>) -> Z<4> => x\n"
    ));
    assert!(whole.summary().is_empty(), "{}", whole.report);
}

/// NUM-1, GEN-8c.3, CTRL-10 (#5324): an `if` of `i64`s beside an `f64` keeps
/// its type where an arm is a field or an entry, as where it is a name.
#[test]
fn an_if_over_parts_keeps_its_type_beside_an_f64() {
    let shared = "struct P { y: i64 }
struct R { y: f64 }
const PC: P = P(y: 5)
const RC: R = R(y: 0.5)
const K: i64 = 7
const fn id<const X: f64>() -> f64 => X
struct F<const X: f64> { w: i64 }
";
    for arm in ["PC.y", "XS[0]", "ROWS[0].width", "p.y"] {
        for operator in ["*", "+", "-"] {
            let text = format!(
                "{shared}const fn first<const c: bool, const f: f64, const p: P>() -> f64 => \
                 id<(f {operator} (if c {{ {arm} }} else {{ K }}))>()\n\
                 const fn second<const c: bool, const f: f64, const p: P>() -> f64 => \
                 id<((if c {{ K }} else {{ {arm} }}) {operator} f)>()\n\
                 const fn called() -> f64 => first<true, 2.0, PC>() + second<false, 2.0, PC>()\n"
            );
            let checked = case(&text);
            assert!(checked.summary().is_empty(), "{text}{}", checked.report);
        }
    }
    // The value is the one of the same operation on names.
    for (argument, value) in [
        ("(2.0 * (if true { PC.y } else { K }))", "10.0"),
        ("(2.0 * (if false { PC.y } else { K }))", "14.0"),
        ("(2.0 * (if false { 1 } else { RC.y }))", "1.0"),
    ] {
        let text =
            |value: &str| format!("{shared}const fn same(x: F<{argument}>) -> F<{value}> => x\n");
        let accepted = case(&text(value));
        assert!(
            accepted.summary().is_empty(),
            "{argument}\n{}",
            accepted.report
        );
        assert_eq!(case(&text("3.0")).summary().len(), 1, "{argument}");
    }
}

/// OPS-14, OPS-2 (#5324): an entry that a comparison of struct constants
/// selects is taken in an instance only where their type tells the comparison.
/// The entry of two that hold an abstract struct is left unread. Arithmetic over
/// it compares the structs that they hold, and not the parent's fields alone
/// (#5543).
#[test]
fn an_entry_is_not_selected_by_a_comparison_that_is_not_told() {
    let entry = "STEPS[(if at == OTHER { 1 } else { 2 })]";
    for (ty, given, other, selected) in [
        (
            "Point",
            "Point(x: 1)",
            "Point(x: 2)",
            ["20", "21"].as_slice(),
        ),
        (
            "Holds",
            "Holds(s: Round(area: 1.0, radius: 2.0))",
            "Holds(s: Square(area: 1.0, side: 2.0))",
            ["21"].as_slice(),
        ),
    ] {
        let mut values = Vec::new();
        for argument in [entry.to_string(), format!("({entry} + 1)")] {
            let checked = module(&format!(
                "struct Point {{ x: i64 }}\n\
             abstract struct Shape {{ area: f64 }}\n\
             struct Round : Shape {{ radius: f64 }}\n\
             struct Square : Shape {{ side: f64 }}\n\
             struct Holds {{ s: Shape }}\n\
             const GIVEN: {ty} = {given}\n\
             const OTHER: {ty} = {other}\n\
             const STEPS: dict<i64, i64> = {{1: 10, 2: 20}}\n\
             const fn counted<const n: i64>() -> i64 => n\n\
             const fn step<const at: {ty}>() -> i64 =>\n    \
             counted<{argument}>()\n\
             const fn called() -> i64 => step<GIVEN>()\n"
            ));
            values.extend(specializations(&checked, "counted").into_iter().map(|id| {
                let instance = checked.program.instance(id);
                instance.key().generics[0].text().unwrap().to_string()
            }));
        }
        assert_eq!(values, selected, "{ty}");
    }
}

/// OPS-2, OPS-14 (#5543): a struct held in a field of its own type is compared by
/// its `compare_`, which the fields contradict here, and so is one that is a
/// dictionary's value (COLL-11). The type of one held through a `T?` does not
/// tell, so the entry is left unread, and arithmetic over it asks that `compare_`
/// too. One in an `any` is not told.
#[test]
fn an_operation_does_not_compare_a_held_struct_by_its_fields() {
    let entry = "STEPS[(if at == OTHER { 1 } else { 2 })]";
    for (ty, [given, other], selected) in [
        (
            "Cell",
            ["Cell(n: 1, m: 1)", "Cell(n: 1, m: 2)"],
            [true, true],
        ),
        (
            "any",
            ["Cell(n: 1, m: 1)", "Cell(n: 1, m: 2)"],
            [false, false],
        ),
        (
            "Cell?",
            ["Cell(n: 1, m: 1)", "Cell(n: 1, m: 2)"],
            [false, true],
        ),
        (
            "dict<str, Cell>",
            ["{\"a\": Cell(n: 1, m: 1)}", "{\"a\": Cell(n: 1, m: 2)}"],
            [true, true],
        ),
    ] {
        let arguments = [(entry.to_string(), "10"), (format!("({entry} + 1)"), "11")];
        for ((argument, value), selected) in arguments.into_iter().zip(selected) {
            let checked = module(&format!(
                "struct Cell {{\n    n: i64\n    m: i64\n}}\n\
                 impl const fn compare_(a: Cell, b: Cell) -> CmpResult =>\n    \
                 if a.n == b.n {{ .equivalent }} else {{ .less }}\n\
                 struct Holds {{ s: {ty} }}\n\
                 const GIVEN: Holds = Holds(s: {given})\n\
                 const OTHER: Holds = Holds(s: {other})\n\
                 const STEPS: dict<i64, i64> = {{1: 10, 2: 20}}\n\
                 const fn counted<const n: i64>() -> i64 => n\n\
                 const fn step<const at: Holds>() -> i64 =>\n    \
                 counted<{argument}>()\n\
                 const fn called() -> i64 => step<GIVEN>()\n"
            ));
            let values: Vec<_> = specializations(&checked, "counted")
                .into_iter()
                .map(|id| {
                    checked.program.instance(id).key().generics[0]
                        .text()
                        .unwrap()
                })
                .collect();
            let expected: &[&str] = if selected { &[value] } else { &[] };
            assert_eq!(values, expected, "{ty} {argument}\n{}", checked.report);
            // The call that holds the comparison is made in every case.
            assert_eq!(
                specializations(&checked, "step").len(),
                1,
                "{ty} {argument}"
            );
        }
    }
}

/// GEN-8c.3, GEN-13, UNIT-13: an operation on a part of what an instance is
/// given is the constant its value is, also inside a tuple, a list or an
/// index. It names the instance that the value written out does.
#[test]
fn an_operation_within_a_constant_is_its_value_in_the_instance() {
    let mut wrong = Vec::new();
    for (ty, given, value) in [
        ("i64", "H.xs[1] + 1", "6"),
        ("tuple<i64, i64>", "(H.xs[1] + 1, 0)", "(6, 0)"),
        ("list<i64>", "[H.xs[1] + 1]", "[6]"),
        ("i64", "LONG[H.xs[1] - 4]", "20"),
        ("tuple<i64, i64>", "(LONG[H.xs[1] - 4], 0)", "(20, 0)"),
        (
            "Settings",
            "Settings(width: H.xs[1] + 1, name: \"z\")",
            "Settings(width: 6, name: \"z\")",
        ),
    ] {
        let checked = case(&format!(
            "const LONG: list<i64> = [10, 20, 30]\n\
             const fn of<const P: {ty}>() -> i64 => 1\n\
             const fn via<const H: Outer>() -> i64 => of<({given})>()\n\
             const fn uses() -> i64 => via<outer>() + of<({value})>()\n"
        ));
        if !checked.summary().is_empty() {
            wrong.push(format!("{given}: {}", checked.report));
            continue;
        }
        let made = specializations(&checked, "of").len();
        if made != 1 {
            wrong.push(format!("{given}: {made} instances"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// GEN-7l.2, GEN-8c.3, ERR-9: a constant that fails for what the instance is
/// given rejects, in a type that an operator's call writes and beside an
/// empty list that takes its type from the place.
#[test]
fn a_failure_within_an_operators_generic_argument_is_judged_in_the_instance() {
    let mut wrong = Vec::new();
    for call in [
        "by_type<list<i64, 10 // I>, i64>(1, of: null)",
        "by_pair(1, pair: ([1], 10 // I))",
        "by_pair(1, pair: ([], 10 // I))",
        "by_pair<([], 10 // I)>(1)",
    ] {
        let uses = |at: i64| {
            found(&format!(
                "operator by_type<L, T>(v: T, of: L?) -> i64\n\
                 impl const fn by_type<L, T>(v: T, of: L?) -> i64 => 1\n\
                 operator by_pair<const pair: tuple<list<i64>, i64>>(v: i64) -> i64\n\
                 impl const fn by_pair<const pair: tuple<list<i64>, i64>>(v: i64) -> i64 => 1\n\
                 const fn via<const I: i64>() -> i64 => {call}\n\
                 const fn uses() -> i64 => via<{at}>()\n"
            ))
        };
        let (good, bad) = (uses(2), uses(0));
        if !good.is_empty() || bad != ["29 type/constant.failure"] {
            wrong.push(format!("{call}: at 2 {good:?}, at 0 {bad:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// GEN-2d.2 to GEN-2d.4, GEN-3c, GEN-8c: a default reads a part of the
/// parameter it names, as it does one of a bare scalar type.
#[test]
fn a_default_reads_a_part_of_the_parameter_it_names() {
    let mut wrong = Vec::new();
    for (ty, default, given, value) in [
        ("i64", "LONG[P + 1]", "1", "30"),
        (
            "Settings",
            "LONG[P.width + 1]",
            "Settings(width: 1, name: \"z\")",
            "30",
        ),
        ("tuple<i64, i64>", "LONG[P[0] + 1]", "(1, 0)", "30"),
        ("list<i64>", "LONG[P[0] + 1]", "[1]", "30"),
        (
            "Settings",
            "P.width + 1",
            "Settings(width: 1, name: \"z\")",
            "2",
        ),
    ] {
        let checked = case(&format!(
            "const LONG: list<i64> = [10, 20, 30]\n\
             const fn read<const P: {ty}, const n: i64 = {default}>() -> i64 => n\n\
             const fn uses() -> i64 => read<{given}>()\n"
        ));
        let generics = common::call_generics(&checked, "uses", "read");
        let one = matches!(generics.as_slice(), [all] if all.get(1).is_some_and(|n| n == value));
        if !checked.summary().is_empty() || !one {
            wrong.push(format!("{ty} {default}: {generics:?} {}", checked.report));
        }
    }
    for (ty, default, given) in [
        ("bool", "if P { true } else { false }", "true"),
        ("bool", "if P { (true) } else { false }", "true"),
        ("bool", "if (P) { true } else { (false) }", "true"),
        ("Flag", "if P.on { true } else { false }", "Flag(on: true)"),
        ("Flag", "P.on", "Flag(on: true)"),
        (
            "tuple<bool, i64>",
            "if P[0] { true } else { false }",
            "(true, 1)",
        ),
    ] {
        let checked = case(&format!(
            "struct Flag {{ on: bool }}\n\
             const fn tied<const P: {ty}, const j: bool, const k: bool = {default}>() -> bool requires j == k => j\n\
             const fn passed<const Q: {ty}>() -> bool => tied(P: Q)\n\
             const fn uses() -> bool => tied(P: {given}) && passed<{given}>()\n"
        ));
        if !checked.summary().is_empty() {
            wrong.push(format!("{ty} {default}: {}", checked.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
