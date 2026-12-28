//! Conditions over the struct of a connection (`wire::condition`), and the
//! leaves of a struct's trace (`simple::struct_leaves`).

use hgl_diagnostics::Diagnostics;

use super::{PASSES, declaration, program};
use crate::instances::CallableLimits;
use crate::runs::{Given, Trace};
use crate::selection::Step;
use crate::services::BodyId;
use crate::simple::{Leaf, Simple, struct_leaves};
use crate::wire::condition::{Carried, Condition};

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    depth: 16,
    growth: 16,
};

const TYPES: &str = "module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
struct Pair {
    round: Round
    n: i64 = 1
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
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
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
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program.module_index("m").unwrap();
    let test = lowered.runs.test(module, 0).unwrap();
    let planned = lowered.runs.eval(module, 0, test.statements[0]).unwrap();
    let Given::Replayed(replayed) = &planned.as_ref().unwrap().given[0] else {
        panic!("a trace")
    };
    let Trace::Cells(cells) = &replayed.trace else {
        panic!("a trace written out")
    };
    let cell = |cell: &hgl_analyser::hir::Cell| {
        let leaves = struct_leaves(&program, &replayed.ty, cell.value.as_ref()?)?;
        let leaf = |(path, leaf): &(Vec<String>, Leaf)| {
            let value = match leaf {
                Leaf::Text(text) => format!("{text:?}"),
                Leaf::Simple(Simple::Int(value)) => value.to_string(),
                Leaf::Simple(Simple::Float(value)) => format!("{value:?}"),
                Leaf::Simple(value) => format!("{value:?}"),
            };
            format!("{}={value}", path.join("."))
        };
        Some(leaves.iter().map(leaf).collect::<Vec<_>>().join(" "))
    };
    cells.iter().map(cell).collect()
}

/// TST-5, TYPE-16, EXPR-5: a whole struct gives each of its fields, and a delta
/// those it names. A default or a computed field is not written out.
#[test]
fn a_cell_of_a_struct_gives_its_leaves() {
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
        [None, None]
    );
}
