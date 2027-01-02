//! Struct connections in graphs as text (`graphs::structs`). The driver's
//! `generated::shapes` compiles and runs a program of them.

use std::fmt::Write as _;

use crate::tests::module;

const TYPES: &str = "module m
abstract struct Shape { name: str }
struct Round : Shape { radius: i64 }
struct Square : Shape { side: i64 }
";

/// What is written for `source` after [`TYPES`], which has four lines.
fn written(source: &str) -> (String, Vec<String>) {
    module(&format!("{TYPES}{source}"))
}

/// TIME-9a, EXPR-34.9: a parameter of the parent has the type of every struct
/// connection, and the cast and its presence are asked in Rust. A binding is
/// still there after a use.
#[test]
fn a_cast_is_asked_as_the_graph_is_built() {
    let (text, said) = written(
        "fn radius(shape: Shape) -> i64 {
    let round: Round? = shape as Round
    if round != null { return round.radius }
    return 0
}
",
    );
    assert_eq!(said, [""; 0]);
    let expected = "fn radius(wiring: &mut Wiring, shape: ::hgl_engine::StructWire) -> Wire<i64> {
    let round = shape.clone().cast(wiring, &::hgl_engine::StructType { \
                    name: \"m.Round\", open: false, parents: &[\"m.Shape\"] }, crate::at(6));
    if round.present() {
        let temp0 = round.clone().or_silent(|| ::hgl_engine::StructWire::new(\
                    &::hgl_engine::StructType { \
                    name: \"m.Round\", open: false, parents: &[\"m.Shape\"] }, \
                    [(\"name\", wiring.silent::<::hgl_engine::types::Str>().into()), \
                    (\"radius\", wiring.silent::<i64>().into()), ]));
        return temp0.field_or_silent::<i64>(\"radius\", wiring);
    }
    wiring.replay::<i64>(vec![(0, 0)])
}
";
    assert!(text.contains(expected), "{text}");
}

/// EXPR-6, EXPR-34.8, CTRL-13: tests join as Rust's conditions do, and a
/// missing `else` of a struct is a null.
#[test]
fn a_struct_test_is_a_rust_condition() {
    let (text, said) = written(
        "fn side(shape: Shape, const on: bool) -> i64 {
    if on && !(shape is Round) { return 1 }
    let kept = if on { shape }
    return 0
}
",
    );
    assert_eq!(said, [""; 0]);
    let holds = "if on && !shape.holds(wiring, &::hgl_engine::StructType { \
                 name: \"m.Round\", open: false, parents: &[\"m.Shape\"] }, crate::at(6)) {";
    assert!(text.contains(holds), "{text}");
    let chosen = "    let temp0 = if on {
        shape.clone()
    } else {
        let temp0 = ::hgl_engine::StructWire::default();
        temp0
    };
    let kept = temp0;
";
    assert!(text.contains(chosen), "{text}");
}

/// EXPR-6: a condition within another keeps its parentheses, and the whole one of
/// an `if` has none, which Rust would warn of.
#[test]
fn only_a_condition_within_another_has_parentheses() {
    let (text, said) = written(
        "fn asked(const a: bool, const b: bool, const c: bool) -> i64 {
    if (a || b) && !(b && c) { return 1 }
    if a || b && c { return 2 }
    return 0
}
",
    );
    assert_eq!(said, [""; 0]);
    assert!(text.contains("if (a || b) && !(b && c) {"), "{text}");
    assert!(text.contains("if a || (b && c) {"), "{text}");
}

/// TYPE-3, TIME-9: a struct is asked, and its silent fallback made, once for each
/// declaration and not for each way to it: here there are 2^40. So is the part
/// of a trace that no cell names.
#[test]
fn a_struct_held_many_times_over_is_written_once() {
    let mut source = "struct S0 { x: i64 }\n".to_string();
    for level in 1..=40 {
        let below = level - 1;
        let _ = writeln!(
            source,
            "struct S{level} {{\n    a: S{below}\n    b: S{below}\n}}"
        );
    }
    let path = ".a".repeat(40);
    let _ = writeln!(source, "fn read(s: S40?) -> i64 => s{path}.x");
    let _ = writeln!(source, "fn whole(s: S40) -> i64 => s{path}.x");
    source.push_str("test t { eval whole(s: [delta<S40>()]) }\n");
    let (text, said) = written(&source);
    assert_eq!(said, [""; 0]);
    let silent = "or_silent(|| { let silent0 = ::hgl_engine::StructWire::new(\
                  &::hgl_engine::StructType { name: \"m.S0\", open: false, parents: &[] }, \
                  [(\"x\", wiring.silent::<i64>().into()), ]); let silent1 = ";
    assert!(text.contains(silent), "{text}");
    let last = "[(\"a\", silent39.clone().into()), (\"b\", silent39.clone().into()), ]) });";
    assert!(text.contains(last), "{text}");
    // The input of the trace has a connection of its own (TST-5).
    for made in ["wiring.silent::<", "wiring.silent_input::<"] {
        assert_eq!(text.matches(made).count(), 1, "{made}\n{text}");
    }
}

/// TYPE-3, FN-16: counting structural slots, constructing shared struct DAGs, and projecting
/// through wide compile-time branches stay bounded (`type_slots`, `MAX_NODES`, and
/// `MAX_PARAM_PATHS`) so an 8-level 16-wide struct with a `ref` node does not blow up memory
/// or time, and still refuses a branched field through the collapsed whole-subtree path (#6050).
#[test]
fn a_wide_shared_struct_with_a_ref_node_settles_quickly() {
    let mut source = "struct S0 { x: i64 }\n".to_string();
    for level in 1..=8 {
        let below = level - 1;
        let _ = writeln!(source, "struct S{level} {{");
        for field in 0..16 {
            let _ = writeln!(source, "    f{field}: S{below}");
        }
        source.push_str("}\n");
    }
    source.push_str(
        "fn noticed(ref x: i64) -> bool { when modified(x) { return valid(x) } }\n\
         fn read(s: S8) -> bool => noticed(s.f0.f0.f0.f0.f0.f0.f0.f0.x)\n\
         fn built(x: i64) -> bool {\n    let s0 = S0(x: x)\n",
    );
    for level in 1..=8 {
        let below = level - 1;
        let fields: Vec<String> = (0..16).map(|f| format!("f{f}: s{below}")).collect();
        let _ = writeln!(source, "    let s{level} = S{level}({})", fields.join(", "));
    }
    source.push_str("    return noticed(s8.f0.f0.f0.f0.f0.f0.f0.f0.x)\n}\n");
    source.push_str("fn projected(s: S8, const i: i64) -> bool {\n");
    for level in (0..8).rev() {
        let prev = if level == 7 {
            "s".to_string()
        } else {
            format!("t{}", level + 1)
        };
        let _ = writeln!(source, "    var t{level} = {prev}.f0");
        for field in 1..16 {
            let _ = writeln!(
                source,
                "    if i == {field} {{ t{level} = {prev}.f{field} }}"
            );
        }
    }
    source.push_str("    return noticed(t0.x)\n}\n");
    let (_, said) = written(&source);
    assert_eq!(said, [""; 0]);

    let mut dirty = source;
    dirty.push_str(
        "fn projected_dirty(on: bool, a: i64, b: i64) -> bool {\n\
             let clean0 = S0(x: a)\n\
             let dirty0 = S0(x: if on { a } else { b })\n",
    );
    for level in 1..=8 {
        let below = level - 1;
        if level < 8 {
            let clean_fields: Vec<String> =
                (0..16).map(|f| format!("f{f}: clean{below}")).collect();
            let _ = writeln!(
                dirty,
                "    let clean{level} = S{level}({})",
                clean_fields.join(", ")
            );
        }
        let dirty_fields: Vec<String> = (0..15)
            .map(|f| format!("f{f}: clean{below}"))
            .chain(std::iter::once(format!("f15: dirty{below}")))
            .collect();
        let _ = writeln!(
            dirty,
            "    let dirty{level} = S{level}({})",
            dirty_fields.join(", ")
        );
    }
    dirty.push_str("    return projected(dirty8, 0)\n}\n");
    let (_, dirty_said) = written(&dirty);
    assert_eq!(dirty_said.len(), 1, "{dirty_said:?}");
    assert!(
        dirty_said[0].ends_with(": a `ref` input that is given what an `if` or a `switch` gives"),
        "{dirty_said:?}"
    );
}

/// TYPE-3, TYPE-5: a struct that value code cannot hold as a whole is named at its
/// declaration, though it can hold each field: an abstract one, and one whose fields have
/// too many parts together. `S8` has 1,023 parts, and the limit is 1,024.
#[test]
fn a_struct_is_held_as_a_whole() {
    let mut source = "abstract struct Base { xs: list<i64> }
struct Leaf : Base { n: i64 }
struct S0 { x: list<i64> }
"
    .to_string();
    for level in 1..=9 {
        let below = level - 1;
        let _ = writeln!(
            source,
            "struct S{level} {{\n    a: S{below}\n    b: S{below}\n}}"
        );
    }
    let (_, said) = written(&source);
    assert_eq!(
        said,
        [
            "5: the field `xs: list<i64>` of the struct `Base`",
            "40: the field `x: list<i64>` of the struct `S0`",
        ]
    );
}

/// TYPE-5, GEN-21c: a struct is made of its fields in the order written, and a
/// write keeps the others.
#[test]
fn a_struct_is_made_and_written_by_its_fields() {
    let (text, said) = written(
        "fn made(size: i64, title: Round) -> Shape {
    var round = Round(radius: size, name: title.name)
    round.radius = size
    return round
}
",
    );
    assert_eq!(said, [""; 0]);
    let made = "[(\"radius\", size.into()), (\"name\", temp0.into()), ]);";
    assert!(text.contains(made), "{text}");
    let name = "title.clone().field_or_silent::<::hgl_engine::types::Str>(\"name\", wiring);";
    assert!(text.contains(name), "{text}");
    let write = "round = round.clone().with_or_silent(&[\"radius\"], size, || ";
    assert!(text.contains(write), "{text}");
}

/// CEVAL-1, TIME-9a.1: a trace of a struct is one of each declared field.
#[test]
fn a_trace_of_a_struct_is_split_by_its_declared_fields() {
    let (text, said) = written(
        "fn seen(shape: Shape) -> i64 => 1
test t { eval seen(shape: [Round(name: \"a\\\"\", radius: 2), _, delta<Shape>(name: \"b\")]) }
",
    );
    assert_eq!(said, [""; 0]);
    let trace = "open: true, parents: &[] }, [(\"name\", wiring.replay::<::hgl_engine::types::Str>\
                 (vec![(0, \"a\\\"\".into()), (2, \"b\".into())]).into()), ]);";
    assert!(text.contains(trace), "{text}");
    assert!(!text.contains("radius"), "{text}");
}

/// Each struct form that is not written is named where it stands: what a node or a
/// value function takes, a test of each value, and what holds other types. A struct that
/// value code can hold, as `Row`, is named only where a connection has it. So is
/// `Prices`: as a value its window is a list (TYPE-11, TYPE-12).
#[test]
fn every_other_struct_form_is_named() {
    let (_, said) = written(
        "struct Prices { last: rolling_window<list<i64>, 2> }
struct Box<T> { value: T }
struct Row { notes: list<str> }
struct Node { next: Node? }
fn node(shape: Shape) -> Shape { when { return shape } }
const fn area(shape: Shape) -> i64 => 1
fn lifted(round: Round) -> i64 => area(round)
fn each(shape: atomic<Shape>) -> bool => shape is Round
fn boxed(value: Box<list<str>>) -> i64 => 1
fn whole() -> Shape => Round(name: \"a\", radius: 1)
fn mixed(on: bool, round: Round, square: Square) -> Shape =>
    if on { round } else { square }
fn first(rounds: list<Round>) -> Round => rounds[0]
fn joined(shape: Shape) -> Shape => shape
fn noted(row: Row) -> i64 => 1
fn priced(prices: Prices) -> i64 => 1
test traced { eval joined(shape: [Round(name: \"a\", radius: 1)]) }
test computed { eval joined(shape: [Round(name: \"a\", radius: 1 + 1)]) }
",
    );
    assert_eq!(
        said,
        [
            "8: the field `next: Node?` of the struct `Node`",
            "9: the type `Shape` of the input `shape`",
            "10: the parameter type `Shape` of `area`",
            "11: the type `Shape`",
            "12: the type `atomic<Shape>`",
            "13: the field `value: list<str>` of the struct `Box<list<str>>`",
            "16: an `if` that gives a connection of `Shape`",
            "17: the type `list<Round>`",
            "19: the field `notes: list<str>` of the struct `Row`",
            "20: the field `last: rolling_window<list<i64>, 2>` of the struct `Prices`",
            "21: the record of a result of type `Shape`",
            "22: the record of a result of type `Shape`",
        ]
    );
}

/// TYPE-3: two applications of one struct have two identities, and a parent the arguments
/// that its child gives it.
#[test]
fn a_generic_struct_is_told_apart_by_its_arguments() {
    let (text, said) = module(
        "module m
abstract struct Base<T> { value: T }
struct Packet<T> : Base<T> { n: i64 }
fn number(p: Packet<i64>) -> i64 => p.value
fn label(p: Packet<str>) -> str => p.value
fn both(a: Packet<i64>, b: Packet<str>) -> i64 {
    let text = label(b)
    return number(a)
}
fn back(x: Base<i64>) -> i64 {
    let packet = x as Packet<i64>
    if packet != null { return packet.n }
    return 0
}
",
    );
    assert_eq!(said, [""; 0]);
    let types: std::collections::BTreeSet<_> = text
        .split("StructType { name: \"")
        .skip(1)
        .filter_map(|rest| rest.split(" }").next())
        .collect();
    // `back` alone names one: the others are read by their fields.
    assert_eq!(types.len(), 1, "{types:?}");
    assert!(text.contains(".field_or_silent::<i64>(\"value\", wiring)"));
    assert!(text.contains(".field_or_silent::<::hgl_engine::types::Str>(\"value\", wiring)"));
    let (_, parents) = text.split_once("parents: &[\"").unwrap();
    assert!(parents.starts_with("m.Base "), "{parents}");
    assert!(!text.contains("parents: &[\"m.Base T"), "{text}");
}

/// UNIT-13, TYPE-3, TYPE-14 (#5962): a struct constant given to a nullable parameter is its
/// fields, so its name and the fields written out are one type, and other fields another.
#[test]
fn a_struct_constant_for_a_nullable_parameter_is_one_type() {
    let (text, said) = module(
        "module m
struct Pair {
    a: i64
    b: f64
}
abstract struct Base { value: i64 }
struct Maybe<const s: Pair?> : Base { n: i64 }
const C: Pair = Pair(a: 1, b: 2.0)
const A: Pair? = C
fn named(x: Base) -> i64 {
    let held = x as Maybe<C>
    if held != null { return held.n }
    return 0
}
fn nullable(x: Base) -> i64 {
    let held = x as Maybe<A>
    if held != null { return held.n }
    return 0
}
fn written(x: Base) -> i64 {
    let held = x as Maybe<Pair(a: 1, b: 2.0)>
    if held != null { return held.n }
    return 0
}
fn other(x: Base) -> i64 {
    let held = x as Maybe<Pair(a: 2, b: 2.0)>
    if held != null { return held.n }
    return 0
}
",
    );
    assert_eq!(said, [""; 0]);
    let types: std::collections::BTreeSet<_> = text
        .split("StructType { name: \"")
        .skip(1)
        .filter_map(|rest| rest.split(" }").next())
        .collect();
    assert_eq!(types.len(), 2, "{types:?}");
}

/// UNIT-13, TYPE-3, GEN-8 (#5962): so it is in a list, a tuple, a set and a dictionary, and in
/// an atomic field that can be null.
#[test]
fn a_struct_constant_in_a_collection_is_one_type() {
    for (slot, named, written, other) in [
        (
            "list<Pair?>",
            "[C, null]",
            "[Pair(a: 1, b: 2.0), null]",
            "[null, C]",
        ),
        (
            "tuple<Pair?, i64>",
            "(C, 1)",
            "(Pair(a: 1, b: 2.0), 1)",
            "(C, 2)",
        ),
        (
            "dict<str, Pair>",
            "{\"k\": C}",
            "{\"k\": Pair(a: 1, b: 2.0)}",
            "{\"j\": C}",
        ),
        (
            "set<Id>",
            "{ONE, Id(n: 2)}",
            "{Id(n: 2), Id(n: 1)}",
            "{ONE,}",
        ),
        (
            "Whole",
            "Whole(p: C)",
            "Whole(p: Pair(a: 1, b: 2.0))",
            "Whole(p: null)",
        ),
    ] {
        let casts: String = ["G", named, written, other]
            .iter()
            .enumerate()
            .map(|(index, value)| {
                format!(
                    "fn cast_{index}(x: Base) -> i64 {{
    let held = x as Given<{value}>
    if held != null {{ return held.n }}
    return 0
}}
"
                )
            })
            .collect();
        let (text, said) = module(&format!(
            "module m
struct Pair {{
    a: i64
    b: f64
}}
struct Id {{ n: i64 }}
struct Whole {{ p: atomic<Pair>? }}
abstract struct Base {{ value: i64 }}
struct Given<const s: {slot}> : Base {{ n: i64 }}
const C: Pair = Pair(a: 1, b: 2.0)
const ONE: Id = Id(n: 1)
const G: {slot} = {named}
{casts}"
        ));
        assert_eq!(said, [""; 0], "{slot}");
        let types: std::collections::BTreeSet<_> = text
            .split("StructType { name: \"")
            .skip(1)
            .filter_map(|rest| rest.split(" }").next())
            .collect();
        assert_eq!(types.len(), 2, "{slot}: {types:?}");
    }
}

/// TYPE-5, TYPE-14, TIME-9: a nullable and an enum are one wire each, and a list or a tuple
/// is the value of its wires, with a struct in it as the wires of its fields.
#[test]
fn a_field_has_the_wires_of_its_type() {
    let (text, said) = module(
        "module m
enum Side { buy, sell }
struct Level { price: i64 }
struct Book {
    side: Side
    note: str?
    levels: list<Level, 2>
    best: tuple<i64, bool>
}
fn price(book: Book) -> i64 => book.levels[1].price
fn best(book: Book) -> bool => book.best[1]
fn note(book: Book) -> str? => book.note
fn side(book: Book) -> Side => book.side
fn made(note: str, levels: list<Level, 2>, pair: tuple<i64, bool>, side: Side) -> Book =>
    Book(side: side, note: note, levels: levels, best: pair)
fn short(side: Side, levels: list<Level, 2>, pair: tuple<i64, bool>) -> Book =>
    Book(side: side, levels: levels, best: pair)
fn listed(one: Level) -> list<Level, 2> => [one, one]
test t { eval note(book: [Book(side: Side.buy, levels: [Level(price: 1), Level(price: 2)], best: (3, true))]) }
",
    );
    assert_eq!(said, [""; 0]);
    for part in [
        "book.clone().parts(\"levels\", || ::std::array::from_fn::<_, 2, _>",
        "[1]; ::hgl_engine::StructWire::new(",
        ".field_or_silent::<::std::option::Option<::hgl_engine::types::Str>>(\"note\", wiring)",
        ".field_or_silent::<::hgl_engine::types::Member>(\"side\", wiring)",
        "(\"levels\", (*levels).into())",
        "(\"best\", (*pair).into())",
        "levels: &[::hgl_engine::composite::Both<Wire<i64>, ()>; 2]",
        "[{ let whole = one.clone().or_silent(",
        // TYPE-5. What the constructor leaves out is null.
        "::std::option::Option<::hgl_engine::types::Str>>(vec![(0, None)])",
        "::hgl_engine::types::Member>(vec![(0, ::hgl_engine::types::Member::new(0, \"Side.buy\"))])",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// CTRL-14, TIME-9, TST-7. A silent result has no fields to unwrap.
#[test]
fn a_silent_struct_projects_a_silent_wire() {
    let (text, said) = module(
        "module m
struct Quote { bid: i64 }
fn quiet(x: i64) -> Quote { return }
fn price(x: i64) -> i64 {
    let q = quiet(x)
    return q.bid
}
test t { assert eval price([1]) == [] }
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(text.contains("q.clone().field_or_silent"), "{text}");
}
