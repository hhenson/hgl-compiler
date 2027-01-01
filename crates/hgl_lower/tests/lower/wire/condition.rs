//! Conditions over the struct of a connection (`wire::condition`), and the
//! leaves of a struct's trace (`simple::leaves`).

use hgl_diagnostics::Diagnostics;

use crate::{LIMITS, PASSES, declaration, each_cell, program};
use hgl_lower::selection::Step;
use hgl_lower::services::BodyId;
use hgl_lower::simple::{self, Leaf, Simple};
use hgl_lower::wire::condition::{Carried, Condition};

const TYPES: &str = "module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
struct Pair {
    round: Round
    n: i64 = 1
}
enum Side { buy, sell }
struct Noted {
    bid: i64
    note: str?
    side: Side?
}
";

/// A short form of a condition: `#n` is a local, and `as` and `is` name no type.
fn text(condition: &Condition) -> String {
    fn carried(of: &Carried) -> String {
        match of {
            Carried::Local(local) => format!("#{local}"),
            Carried::Cast { of, .. } => format!("({} as)", carried(of)),
        }
    }
    match condition {
        Condition::Value(Simple::Local(local)) => format!("#{local}"),
        Condition::Value(value) => format!("{value:?}"),
        Condition::Is { of, .. } => format!("{} is", carried(of)),
        Condition::Present(of) => format!("{} there", carried(of)),
        Condition::Not(of) => format!("!({})", text(of)),
        Condition::And(both) => format!("({} && {})", text(&both[0]), text(&both[1])),
        Condition::Or(both) => format!("({} || {})", text(&both[0]), text(&both[1])),
    }
}

/// The condition of `if {condition}` in a graph over `shape` and `on`, after a
/// binding of a cast. Lowering's own checks run on it (#1042).
fn asked(condition: &str) -> Option<String> {
    let source = format!(
        "{TYPES}fn by_node(shape: Shape) -> Shape {{ when {{ return shape }} }}
fn f(shape: Shape, const on: bool, const n: i64) -> i64 {{
    let round = shape as Round
    if {condition} {{ return 1 }}
    return 0
}}
"
    );
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = hgl_lower::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program.module_index("m").unwrap();
    let f = declaration(&program.modules[module], "f");
    let graph = lowered.graphs.body(BodyId::Declared((module, f)));
    let graph = &graph.unwrap().as_ref().unwrap().graph;
    let Step::Choice(choice) = &graph.body[1].steps[0] else {
        panic!("an `if` over an ordinary value")
    };
    choice.on.condition().as_ref().map(text)
}

/// EXPR-34.8–9, TIME-9a.2: a test and a presence check ask the connection as
/// the graph is built. One of what a node gives, whose call is not lowered
/// here, is no such condition, nor is a comparison.
#[test]
fn a_struct_test_is_decided_as_the_graph_is_built() {
    for (condition, expected) in [
        ("round != null", "#3 there"),
        ("null == round", "!(#3 there)"),
        ("shape is Round", "#0 is"),
        ("(shape as Round) != null", "(#0 as) there"),
        ("on && !(shape is Round)", "(#1 && !(#0 is))"),
        ("on || shape is Square", "(#1 || #0 is)"),
        ("on", "#1"),
    ] {
        assert_eq!(asked(condition).as_deref(), Some(expected), "{condition}");
    }
    assert_eq!(asked("by_node(shape) is Round"), None);
    assert_eq!(asked("shape is Round && n > 1"), None);
}

/// The leaves of each cell of `trace`, given to a parameter of `ty`.
fn leaves(ty: &str, trace: &str) -> Vec<Option<String>> {
    let source = format!("{TYPES}fn f(x: {ty}) {{ when {{ }} }}\ntest t {{ eval f({trace}) }}\n");
    each_cell(&source, |program, ty, cell| {
        let leaves = simple::leaves(program, ty, cell.value.as_ref()?)?;
        let leaf = |(path, leaf): &(Vec<String>, Leaf)| {
            let value = match leaf {
                Leaf::Text(text) => format!("{text:?}"),
                Leaf::Simple(Simple::Int(value)) => value.to_string(),
                Leaf::Simple(Simple::Float(value)) => format!("{value:?}"),
                Leaf::Simple(value) => format!("{value:?}"),
                Leaf::Computed(_) => "computed".to_owned(),
                Leaf::Written(value) => format!("written {}", value.ty),
                Leaf::Nullable(value) => match simple::nullable_payload(value) {
                    Some(value) => format!("present {}", value.ty),
                    None => "null".to_owned(),
                },
                Leaf::LeftOut => "left out".to_owned(),
                Leaf::Lost => "lost".to_owned(),
            };
            format!("{}={value}", path.join("."))
        };
        Some(leaves.paths.iter().map(leaf).collect::<Vec<_>>().join(" "))
    })
}

/// TST-5, TYPE-16, EXPR-9: a tuple and a fixed list give each position, and the
/// delta of either those that it updates, and after them those that it takes away (TYPE-16i).
/// A null in a tuple's is no update.
#[test]
fn a_cell_of_a_tuple_or_a_list_gives_its_positions() {
    let some = |text: &str| Some(text.to_string());
    assert_eq!(
        leaves("tuple<f64, bool>", "[(1, true)]"),
        [some("0=1.0 1=Bool(true)")]
    );
    assert_eq!(
        leaves(
            "tuple<f64, bool>",
            "[(null, true), delta<tuple<f64, bool>>(updated: (2.0, null)), \
              delta<tuple<f64, bool>>(removed: {1,}), \
              delta<tuple<f64, bool>>(removed: {1,}, updated: (3.0, null))]"
        ),
        [
            some("1=Bool(true)"),
            some("0=2.0"),
            some("1=lost"),
            some("0=3.0 1=lost")
        ]
    );
    assert_eq!(
        leaves(
            "list<f64, 3>",
            "[[1.0, 2.0, 3.0], delta<list<f64, 3>>(updated: {1: 5.0}), \
              delta<list<f64, 3>>(removed: {1, 2}), \
              delta<list<f64, 3>>(removed: {1 + 1,})]"
        ),
        [
            some("0=1.0 1=2.0 2=3.0"),
            some("1=5.0"),
            some("1=lost 2=lost"),
            None
        ]
    );
    // A part that has parts itself loses each of them.
    assert_eq!(
        leaves(
            "list<tuple<f64, bool>, 2>",
            "[delta<list<tuple<f64, bool>, 2>>(removed: {1,})]"
        ),
        [some("1.0=lost 1.1=lost")]
    );
}

/// TST-5, TYPE-16, EXPR-5: a whole struct gives each of its fields, and a delta
/// those it names. A computed field is one by itself, and a default makes the whole one.
#[test]
fn a_cell_of_a_struct_gives_its_leaves() {
    // TYPE-16c. An explicit null omits just this field.
    assert_eq!(
        leaves("Round", "[delta<Round>(name: null, radius: 3.0)]"),
        [Some("radius=3.0".to_owned())]
    );
    let some = |text: &str| Some(text.to_string());
    assert_eq!(
        leaves(
            "Shape",
            "[Round(radius: 2, name: \"a\\n\"), delta<Shape>(name: \"b\"), delta<Shape>()]"
        ),
        [
            some("radius=2.0 name=\"a\\n\""),
            some("name=\"b\""),
            some("")
        ]
    );
    assert_eq!(
        leaves(
            "Pair",
            "[Pair(round: Round(name: \"a\", radius: -1.5), n: 3), \
              delta<Pair>(round: delta<Round>(radius: 1.0))]"
        ),
        [
            some("round.name=\"a\" round.radius=-1.5 n=3"),
            some("round.radius=1.0")
        ]
    );
    assert_eq!(
        leaves(
            "Pair",
            "[Pair(round: Round(name: \"a\", radius: 1.0)), delta<Pair>(n: 1 + 1)]"
        ),
        [some("=computed"), some("n=computed")]
    );
    // TYPE-16i. A name in `removed` is a field, and a null beside it is no update.
    assert_eq!(
        leaves(
            "Pair",
            "[delta<Pair>(n: 2, removed: {\"round\",}), delta<Pair>(n: null, removed: {\"n\",})]"
        ),
        [
            some("n=2 round.name=lost round.radius=lost"),
            some("n=lost")
        ]
    );
}

/// TYPE-5, TYPE-14, TYPE-16g: an optional field that a whole value leaves out is null, as one
/// written null is. In a delta null is no update.
#[test]
fn a_cell_of_a_struct_gives_its_nullable_fields() {
    let some = |text: &str| Some(text.to_string());
    assert_eq!(
        leaves(
            "Noted",
            "[Noted(bid: 1, note: \"a\", side: Side.sell), Noted(bid: 2), \
              Noted(bid: 3, note: null, side: null), \
              delta<Noted>(bid: 4, note: null), delta<Noted>(note: \"b\")]"
        ),
        [
            some("bid=1 note=present str side=present Side"),
            some("bid=2 note=left out side=left out"),
            some("bid=3 note=null side=null"),
            some("bid=4"),
            some("note=present str"),
        ]
    );
}
