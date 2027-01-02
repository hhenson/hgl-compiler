//! The typed tree of a `requires` clause, `Module::requires` (GEN-3): a clause
//! in, a tree out.

use hgl_analyser::ConstantValue;
use hgl_analyser::requires::{Operand, Requires};

use crate::common;

use common::{Checked, module};

/// What the functions below name.
const DECLARED: &str = "\
enum Mode { fast, slow }
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
const LIMIT: i64 = 2
operator sum_of<T>(a: T, b: T) -> T
";

fn value(of: &ConstantValue) -> String {
    match of {
        ConstantValue::Int(number) => number.to_string(),
        ConstantValue::Str(text) => format!("{text:?}"),
        ConstantValue::Parameter { name, .. } => name.clone(),
        ConstantValue::Member(member) => {
            let of = member.of.as_ref().map_or("", |_| "Mode");
            format!("{of}.{member}")
        }
        ConstantValue::Type(ty) => format!("type {ty}"),
        ConstantValue::StringSet(names) => format!("set {names:?}"),
        ConstantValue::List(values) => {
            let values: Vec<_> = values.iter().map(value).collect();
            format!("list [{}]", values.join(", "))
        }
        ConstantValue::Binary(operator, left, right) => {
            format!("({} {operator:?} {})", value(left), value(right))
        }
        other => format!("{other:?}"),
    }
}

/// The tree in one line. A comparison of values has `value` before it, and a
/// part that is not read is the text at its place in `text`.
fn shown(tree: &Requires, checked: &Checked, text: &str) -> String {
    let joined = |parts: &[Requires]| {
        let parts: Vec<_> = parts
            .iter()
            .map(|part| shown(part, checked, text))
            .collect();
        parts.join(", ")
    };
    let operand = |operand: &Operand| match operand {
        Operand::Type(ty) => ty.to_string(),
        Operand::Value(constant) => format!("value {}", value(constant)),
        Operand::Open { name, .. } => format!("open {name}"),
    };
    match tree {
        Requires::All(parts) => format!("all({})", joined(parts)),
        Requires::Any(parts) => format!("any({})", joined(parts)),
        Requires::Not(part) => format!("not({})", shown(part, checked, text)),
        Requires::SameType(left, right) => format!("{left} == {right}"),
        Requires::SameValue(left, right) => format!("value {} == {}", value(left), value(right)),
        Requires::Same(left, right) => format!("{} == {}", operand(left), operand(right)),
        Requires::OneOf(element, listed) => {
            let listed: Vec<_> = listed.iter().map(operand).collect();
            format!("{} in {{{}}}", operand(element), listed.join(", "))
        }
        Requires::Is(ty, base) => format!("{ty} is {base}"),
        Requires::Unread(site) => {
            let span = checked.program.body_tree.origin(*site).span;
            let written = &text[span.start as usize..span.end as usize];
            format!("unread `{}`", written.trim())
        }
    }
}

/// Reads each row's generic parameters and clause as a function of one module,
/// and compares the tree with the row's.
#[track_caller]
fn assert_trees(rows: &[(&str, &str, &str)]) {
    let mut text = format!("module m\n{DECLARED}");
    for (index, (generics, clause, _)) in rows.iter().enumerate() {
        text += &format!("const fn f{index}<{generics}>() -> bool requires {clause} => true\n");
    }
    let checked = common::check(&[("m.hgl", &text)]);
    assert!(!checked.rejected, "{}", checked.report);
    let m = checked.program.module("m").unwrap();
    assert_eq!(m.requires.len(), m.declarations.len());
    let tree = |index: usize| {
        let name = format!("f{index}");
        let at = (m.declarations.iter())
            .position(|declaration| declaration.name == name)
            .unwrap();
        shown(m.requires[at].as_ref().unwrap(), &checked, &text)
    };
    // Each row that differs, in one report.
    let wrong: Vec<_> = (rows.iter().enumerate())
        .map(|(index, (_, clause, expected))| (*clause, tree(index), *expected))
        .filter(|(_, tree, expected)| tree != expected)
        .collect();
    assert!(wrong.is_empty(), "(clause, tree, expected): {wrong:#?}");
}

/// GEN-3, TYPE-7, TYPE-18: equalities, and memberships of what is listed.
#[test]
fn comparisons_are_read_as_types_or_as_values() {
    assert_trees(&[
        ("T", "T == i64", "T == i64"),
        ("T", "T == list<i64>", "T == list<i64>"),
        ("T", "T != str", "not(T == str)"),
        ("T", "T in {i64, f64}", "T in {i64, f64}"),
        ("T", "T is Shape", "T is Shape"),
        // GEN-13a: a use as a type settles the kind that `is` leaves open.
        (
            "T",
            "T is Shape && T != Round",
            "all(T is Shape, not(T == Round))",
        ),
        ("const N: i64", "N == 3", "value N == 3"),
        ("const N: i64", "3 == N", "value 3 == N"),
        ("const N: i64", "N != LIMIT", "not(value N == 2)"),
        ("const N: i64", "N + 1 == 3", "value (N Add 1) == 3"),
        (
            "const N: i64",
            "N in {1, LIMIT}",
            "value N in {value 1, value 2}",
        ),
        ("const S: str", "S == \"a\"", "value S == \"a\""),
        ("const M: Mode", "M == .slow", "value M == Mode.slow"),
        (
            "const M: Mode",
            "M in {.fast, Mode.slow}",
            "value M in {value Mode.fast, value Mode.slow}",
        ),
        ("const K: Type", "K == i64", "value K == type i64"),
    ]);
}

/// EXPR-9, GEN-13: a constant beside a parameter is of the parameter's type:
/// brackets are a set where that is one.
#[test]
fn a_constant_is_read_as_the_parameters_type() {
    assert_trees(&[
        (
            "const S: set<str>",
            "S == [\"a\"]",
            "value S == set {\"a\"}",
        ),
        (
            "const S: set<str>",
            "([\"a\"]) != S",
            "not(value set {\"a\"} == S)",
        ),
        (
            "const S: set<str>",
            "S in {[\"a\"], [\"b\"]}",
            "value S in {value set {\"a\"}, value set {\"b\"}}",
        ),
        (
            "const L: list<str>",
            "L == [\"a\"]",
            "value L == list [\"a\"]",
        ),
        // OPS-2: `==` compares mixed numbers.
        ("const N: i64", "N == 1.5", "value N == Float(1.5)"),
        ("const F: f64", "F in {1}", "value F in {value Float(1.0)}"),
        // Only a call tells whether these brackets are a list.
        ("T, const S: T", "S == [\"a\"]", "unread `S == [\"a\"]`"),
    ]);
}

/// GEN-13a, TYPE-7: what only a call tells stays in the tree, the kind of a
/// parameter and the enum of a member.
#[test]
fn what_a_call_tells_is_left_open() {
    assert_trees(&[
        ("X, Y", "X == Y", "open X == open Y"),
        ("X, Y", "X != Y", "not(open X == open Y)"),
        ("X, Y", "X in {Y}", "open X in {open Y}"),
        ("X, const K: Type", "X == K", "open X == value K"),
        ("M", "M == .slow", "value M == .slow"),
        (
            "M",
            "M in {.fast, .slow}",
            "value M in {value .fast, value .slow}",
        ),
    ]);
}

/// GEN-15, EXPR-1: a run of one connective is one node, in written order, and
/// parentheses are no part of the tree.
#[test]
fn connectives_keep_the_written_order() {
    assert_trees(&[
        (
            "T, const N: i64",
            "T == i64 && N == 3 && N != 4",
            "all(T == i64, value N == 3, not(value N == 4))",
        ),
        (
            "T, const N: i64",
            "(T == i64 || T == f64) && !(N == 3)",
            "all(any(T == i64, T == f64), not(value N == 3))",
        ),
    ]);
}

/// Every other form is left where it is written, and the parts beside it are
/// read. GEN-3: category memberships of one operand joined by `||` stay one part.
#[test]
fn other_forms_are_unread() {
    assert_trees(&[
        ("T", "T in struct", "unread `T in struct`"),
        (
            "T",
            "T in struct || T in abstract struct",
            "unread `T in struct || T in abstract struct`",
        ),
        (
            "T",
            "T in struct || T == i64",
            "any(unread `T in struct`, T == i64)",
        ),
        (
            "T, U",
            "T in struct || U in enum",
            "any(unread `T in struct`, unread `U in enum`)",
        ),
        (
            "T",
            "T == i64 || T in struct || T in abstract struct",
            "any(T == i64, unread `T in struct`, unread `T in abstract struct`)",
        ),
        (
            "T",
            "T in struct || T in abstract struct || T == i64",
            "any(unread `T in struct || T in abstract struct`, T == i64)",
        ),
        ("const B: bool", "B", "unread `B`"),
        ("const N: i64", "type(N) == i64", "unread `type(N) == i64`"),
        (
            "T",
            "T in {i64} && sum_of(T, T) -> T",
            "all(T in {i64}, unread `sum_of(T, T) -> T`)",
        ),
        (
            "...Ts",
            "each T in Ts { T in {i64} }",
            "unread `each T in Ts { T in {i64} }`",
        ),
    ]);
}

/// A struct's and an operator's clause are read too, and a declaration with no
/// clause has no tree.
#[test]
fn each_declaration_has_its_own_entry() {
    let text = concat!(
        "struct Held<U> requires U == i64 { v: U }\n",
        "operator pick<T>(value: T) -> T requires T in {i64, f64}\n",
        "const fn plain() -> bool => true\n",
    );
    let checked = module(text);
    assert!(!checked.rejected, "{}", checked.report);
    let m = checked.program.module("m").unwrap();
    let trees: Vec<_> = (m.declarations.iter().zip(&m.requires))
        .map(|(declaration, tree)| {
            let tree = tree.as_ref().map(|tree| shown(tree, &checked, text));
            (declaration.name.as_str(), tree)
        })
        .collect();
    assert_eq!(
        trees,
        [
            ("Held", Some("U == i64".to_string())),
            ("pick", Some("T in {i64, f64}".to_string())),
            ("plain", None),
        ]
    );
}

/// ERR-9: a clause in error is reported as before, and its part is unread.
/// GEN-3, GEN-13: each member of a set is of the parameter's type, where `==`
/// takes mixed numbers.
#[test]
fn a_comparison_in_error_is_unread() {
    for (generic, clause) in [
        ("const N: i64", "N == \"a\""),
        ("const N: i64", "N in {1.5, 2.5}"),
        ("const N: i64", "N in {1, 2.5}"),
        ("const S: set<str>", "S == [1]"),
    ] {
        let text = format!("module m\nconst fn f<{generic}>() -> bool requires {clause} => true\n");
        let checked = common::check(&[("m.hgl", &text)]);
        assert!(checked.rejected, "{clause}");
        let m = checked.program.module("m").unwrap();
        let tree = m.requires[0].as_ref().unwrap();
        assert_eq!(shown(tree, &checked, &text), format!("unread `{clause}`"));
    }
}
