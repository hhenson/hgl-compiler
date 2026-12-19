//! The counts the table holds besides the dependencies (hgl-compiler#1957): long
//! functions, the files that write a shared state's fields, and the largest cycle.

use std::collections::BTreeMap;

use petgraph::algo::tarjan_scc;
use petgraph::graph::DiGraph;

use super::model::{Crate, Kind};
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
    ("program_writers", "Program", "program"),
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
pub(crate) fn measure(
    krate: &Crate,
    facts: &Facts,
    states: &[(&'static str, &str, &str)],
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
                 update STATES in tests/layers/measure.rs"
            ));
        }
        let writers = def
            .and_then(|def| facts.writers.get(&def))
            .map_or(0, |units| units.len());
        counts.insert(count, writers as u64);
    }
    counts.insert("largest_cycle", largest_cycle(krate, facts) as u64);
    Measured { counts, problems }
}

/// The most units in one strongly connected group of the dependency graph: each
/// reaches each other by uses, whatever their layers. One unit alone is a cycle of 1.
fn largest_cycle(krate: &Crate, facts: &Facts) -> usize {
    let mut graph: DiGraph<usize, ()> = DiGraph::new();
    let nodes: Vec<_> = (0..krate.units.len()).map(|u| graph.add_node(u)).collect();
    for &(from, to) in facts.uses.keys() {
        graph.add_edge(nodes[from], nodes[to], ());
    }
    tarjan_scc(&graph).iter().map(Vec::len).max().unwrap_or(0)
}
