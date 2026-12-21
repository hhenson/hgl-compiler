//! CTRL-15/17, EXPR-9/16/17: flow through a bounded number of composition
//! passes. Lowering visits the body once. Its two demand graphs describe
//! which incoming bindings each outgoing binding can read.

use std::collections::{BTreeSet, HashMap};

use hgl_analyser::{Scalar, Type};

use super::{DemandGraph, DemandNode};

/// A literal collection can bound the number of passes even when some
/// of its members or keys have no known identity until composition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PassCount {
    required: u64,
    optional: u64,
}

impl PassCount {
    pub(super) fn exact(required: u64) -> Self {
        Self {
            required,
            optional: 0,
        }
    }

    /// EXPR-9: distinct known keys survive. Each unknown key can add at
    /// most one member, and a nonempty literal always retains at least one.
    pub(super) fn keyed(keys: impl Iterator<Item = Option<String>>, ty: &Type) -> Self {
        let mut known = BTreeSet::new();
        let mut unknown = 0;
        for key in keys {
            if let Some(key) = key {
                known.insert(key);
            } else {
                unknown += 1;
            }
        }
        let distinct = known.len() as u64;
        let required = distinct.max(u64::from(unknown > 0));
        let mut upper = distinct + unknown;
        if matches!(ty, Type::Scalar(Scalar::Bool)) {
            upper = upper.min(2);
        }
        Self {
            required,
            optional: upper - required,
        }
    }
}

/// A private input isolates a pass from the initial binding. A copy in
/// the last pass may read a write in the previous pass instead (EXPR-3).
struct Carry {
    initial: DemandNode,
    input: DemandNode,
    output: DemandNode,
    exit: DemandNode,
}

impl DemandGraph<'_> {
    /// Connect the loop exits to the inputs and writes supplying them
    /// after any feasible pass count, independently for the two routes.
    pub(super) fn bounded_passes(
        &mut self,
        count: PassCount,
        rebound: &[usize],
        visit: impl FnOnce(&mut Self),
    ) {
        let starting: Vec<_> = rebound
            .iter()
            .map(|&local| {
                let initial = self.read(local);
                let input = self.fresh_node();
                self.bindings.writes.insert(local, input);
                (local, initial, input)
            })
            .collect();
        let refs = self.ref_edges.len();
        let values = self.value_edges.len();
        visit(self);
        if self.bindings.stopped {
            // CTRL-5/6: only the first pass can run.
            for (_, initial, input) in starting {
                self.both_edge(initial, input);
            }
            return;
        }
        let carried: Vec<_> = starting
            .into_iter()
            .map(|(local, initial, input)| {
                let output = self.read(local);
                let exit = self.fresh_node();
                self.bindings.writes.insert(local, exit);
                Carry {
                    initial,
                    input,
                    output,
                    exit,
                }
            })
            .collect();
        connect(&mut self.ref_edges, refs, &carried, count);
        connect(&mut self.value_edges, values, &carried, count);
    }
}

/// A row names the sources of one result. Private inputs stand for the
/// preceding pass's results. All other sources name actual producer sites
/// so emission can still select the port for each write.
type Sources = HashMap<DemandNode, BTreeSet<DemandNode>>;

/// Replace each private input with the sources supplied by earlier passes.
fn compose(later: &Sources, earlier: &Sources) -> Sources {
    later
        .iter()
        .map(|(&result, sources)| {
            let mut row = BTreeSet::new();
            for source in sources {
                if let Some(previous) = earlier.get(source) {
                    row.extend(previous);
                } else {
                    row.insert(*source);
                }
            }
            (result, row)
        })
        .collect()
}

// Repeated squaring needs at most 64 rounds even for an i64 range
// spanning both extremes. Nested loops do not duplicate the body.
fn repeat(mut result: Sources, mut step: Sources, mut count: u64) -> Sources {
    while count != 0 {
        if count & 1 != 0 {
            result = compose(&result, &step);
        }
        count >>= 1;
        if count != 0 {
            step = compose(&step, &step);
        }
    }
    result
}

fn connect(
    edges: &mut Vec<(DemandNode, DemandNode)>,
    start: usize,
    carried: &[Carry],
    count: PassCount,
) {
    let incoming = DemandGraph::incoming(&edges[start..]);
    let initial: HashMap<_, _> = carried.iter().map(|c| (c.input, c.initial)).collect();
    let mut step = Sources::new();
    let mut result = Sources::new();
    // A reader or return inside the loop can observe any pass. Including
    // itself in its row keeps earlier observations when composing passes.
    let sinks = [DemandNode::Reader, DemandNode::Return];
    for (key, output) in carried
        .iter()
        .map(|c| (c.input, c.output))
        .chain(sinks.map(|sink| (sink, sink)))
    {
        let mut sources = BTreeSet::from([output]);
        let reached = DemandGraph::solve_from(&incoming, output);
        sources.extend(
            reached
                .into_iter()
                .filter(|node| initial.contains_key(node)),
        );
        step.insert(key, sources);
        result.insert(key, BTreeSet::from([key]));
    }

    // EXPR-9, CTRL-15/17: an optional pass either executes or leaves
    // each binding alone. Repeating that union includes every shorter
    // run down to the required count, without admitting a zero-pass
    // exit for a nonempty collection.
    if count.optional != 0 {
        let mut optional = step.clone();
        for (&key, row) in &mut optional {
            row.insert(key);
        }
        result = repeat(result, optional, count.optional);
    }
    result = repeat(result, step, count.required);
    for (key, exit) in carried
        .iter()
        .map(|c| (c.input, c.exit))
        .chain(sinks.map(|sink| (sink, sink)))
    {
        for source in &result[&key] {
            let source = initial.get(source).copied().unwrap_or(*source);
            if source != exit {
                edges.push((source, exit));
            }
        }
    }
}
