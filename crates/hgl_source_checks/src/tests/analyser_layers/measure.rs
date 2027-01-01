//! The counts the table holds besides the dependencies (hgl-compiler#1957): long
//! functions, the files that write a shared state's fields, and the largest cycle.

use std::collections::BTreeMap;

use petgraph::algo::tarjan_scc;
use petgraph::graph::DiGraph;

use super::model::{Crate, DefId, Kind, LOWER};
use super::table::Door;
use super::walk::Facts;

/// The counts, in the order the table lists them.
pub(crate) const COUNTS: &[&str] = &[
    "functions_over_150",
    "functions_over_400",
    "flow_writers",
    "modes_writers",
    "results_writers",
    "program_writers",
    "largest_cycle",
    "largest_cycle_without_doors",
];

/// A function is long above this many lines, from `fn` to its closing brace.
pub(crate) const LONG: usize = 150;
/// A function is very long above this many lines.
pub(crate) const VERY_LONG: usize = 400;

/// The shared states whose fields are written from many units: the count's name,
/// the type, and the unit that defines it.
pub(crate) const STATES: &[(&str, &str, &str)] = &[
    ("flow_writers", "Flow", "values/read_flow"),
    ("modes_writers", "Modes", "values/modes"),
    ("results_writers", "Results", "values/read_results"),
    ("program_writers", "Program", LOWER),
];

/// What was measured.
#[derive(Debug, Default)]
pub(crate) struct Measured {
    pub(crate) counts: BTreeMap<&'static str, u64>,
    /// Shared states that are not where the guard looks for them.
    pub(crate) problems: Vec<String>,
}

/// Measures the crate. Test code is not in it, so it is not counted.
///
/// `states` are the shared states whose writers are counted, as [`STATES`]. One that
/// is not defined in its unit is a problem: a rename must not read as a fall to 0.
/// `doors` are the calls `largest_cycle_without_doors` leaves out; one that is not
/// made is a problem too.
pub(crate) fn measure(
    krate: &Crate,
    facts: &Facts,
    states: &[(&'static str, &str, &str)],
    doors: &[Door],
) -> Measured {
    let mut problems = Vec::new();
    let mut counts: BTreeMap<&'static str, u64> = BTreeMap::new();
    let lengths: Vec<usize> = krate
        .defs
        .iter()
        .filter_map(|d| d.lines.map(|(first, last)| last - first + 1))
        .chain(facts.nested_lengths.iter().copied())
        .collect();
    counts.insert(
        "functions_over_150",
        lengths.iter().filter(|&&n| n > LONG).count() as u64,
    );
    counts.insert(
        "functions_over_400",
        lengths.iter().filter(|&&n| n > VERY_LONG).count() as u64,
    );
    for (count, name, unit) in states {
        let def = krate.defs.iter().position(|d| {
            d.kind == Kind::Struct
                && d.name == *name
                && krate.units[krate.modules[d.module].unit] == *unit
        });
        if def.is_none() {
            problems.push(format!(
                "counts: `{name}` is not a struct of unit `{unit}`, which `{count}` counts: \
                 update STATES in crates/hgl_source_checks/src/tests/analyser_layers/measure.rs"
            ));
        }
        let writers = def
            .and_then(|def| facts.writers.get(&def))
            .map_or(0, |writers| writers.len());
        counts.insert(count, writers as u64);
    }
    counts.insert("largest_cycle", largest_cycle(krate, &facts.uses) as u64);
    let closed = without_doors(krate, facts, doors, &mut problems);
    counts.insert(
        "largest_cycle_without_doors",
        largest_cycle(krate, &closed) as u64,
    );
    Measured { counts, problems }
}

/// The most units in one strongly connected group of the dependency graph: each
/// reaches each other by `uses`, whatever their layers. One unit alone is a cycle of 1.
fn largest_cycle(krate: &Crate, uses: &BTreeMap<(usize, usize), u64>) -> usize {
    let mut graph: DiGraph<usize, ()> = DiGraph::new();
    let nodes: Vec<_> = (0..krate.units.len()).map(|u| graph.add_node(u)).collect();
    for &(from, to) in uses.keys() {
        graph.add_edge(nodes[from], nodes[to], ());
    }
    tarjan_scc(&graph).iter().map(Vec::len).max().unwrap_or(0)
}

/// The uses less the calls of the doors. A dependency stays while any other use of it
/// is left, so a door hides its own call and nothing beside it.
fn without_doors(
    krate: &Crate,
    facts: &Facts,
    doors: &[Door],
    problems: &mut Vec<String>,
) -> BTreeMap<(usize, usize), u64> {
    let mut uses = facts.uses.clone();
    for door in doors {
        let mut calls = 0;
        for ((from, function, def), &n) in &facts.calls {
            let to = krate.modules[krate.defs[*def].module].unit;
            if krate.units[*from] == door.from
                && *function == door.function
                && krate.units[to] == door.to
                && matches!(krate.defs[*def].kind, Kind::Fn | Kind::Method)
                && called(krate, *def) == door.call
            {
                calls += n;
                *uses.get_mut(&(*from, to)).expect("a call is a use") -= n;
            }
        }
        if calls == 0 {
            problems.push(format!("doors: {door}: no such call: remove the door"));
        } else if calls != door.uses {
            problems.push(format!(
                "doors: {door}: {calls} uses found, the door says {}: a new use needs the architect",
                door.uses
            ));
        }
    }
    uses.retain(|_, n| *n > 0);
    uses
}

/// A definition as a door names it: `Type::method`, or its name alone.
pub(crate) fn called(krate: &Crate, def: DefId) -> String {
    let def = &krate.defs[def];
    match def.owner {
        Some(owner) => format!("{}::{}", krate.defs[owner].name, def.name),
        None => def.name.clone(),
    }
}
