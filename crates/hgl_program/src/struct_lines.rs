//! The structs that each struct has its fields from: itself and those
//! above it, for UNIT-7's rule that a default reads no field of its struct.
//!
//! Where it sits: a helper of the name pass (`resolve`), which says what a
//! struct writes and names its parents by. It knows no names and no types.
//!
//! A struct's *line* is itself and the structs above it, nearest first,
//! without those that write no field. Lines share their ends: a struct
//! under one parent adds itself in front of that parent's line, and one
//! that writes no field has that very line. So a chain of structs is
//! followed once, however many structs stand under it.

use std::collections::{HashMap, HashSet};

use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

/// A struct, by its module's position and its own among the declarations.
pub(crate) type StructId = (usize, usize);

/// What a struct's declaration gives to its line.
pub(crate) struct Written {
    /// Whether its own members write a field.
    pub(crate) has_fields: bool,
    /// The structs that its bases name, in order.
    pub(crate) parents: Vec<StructId>,
}

/// One struct of a line, and the place in [`StructLines::links`] of the next.
struct Link {
    structure: StructId,
    above: Option<usize>,
}

/// The lines worked out so far.
#[derive(Default)]
pub(crate) struct StructLines {
    /// The links of every line. They are in one list, and not each in a box
    /// of its own, so that dropping a long line does not recurse.
    links: Vec<Link>,
    /// Where each struct's line starts. `None` for one with no field.
    starts: HashMap<StructId, Option<usize>>,
}

impl StructLines {
    /// Works out the line of `structure`, where there is none yet. `written`
    /// is asked once for each struct that is met, over all calls.
    pub(crate) fn follow(&mut self, structure: StructId, written: impl FnMut(StructId) -> Written) {
        if !self.starts.contains_key(&structure) {
            self.work_out(structure, written);
        }
    }

    /// The line of `structure`, which [`StructLines::follow`] was given.
    pub(crate) fn line(&self, structure: StructId) -> impl Iterator<Item = StructId> {
        self.from(self.starts.get(&structure).copied().flatten())
    }

    /// The structs from the link `start` on.
    fn from(&self, start: Option<usize>) -> impl Iterator<Item = StructId> {
        std::iter::successors(start, |&at| self.links[at].above).map(|at| self.links[at].structure)
    }

    /// Works out the line of `structure` and of each struct above it that
    /// has none yet. Lists stand for the structs still to do: a chain of
    /// parents is as long as the source makes it, so nothing recurses.
    fn work_out(&mut self, structure: StructId, mut written: impl FnMut(StructId) -> Written) {
        let mut graph: DiGraph<StructId, ()> = DiGraph::new();
        let mut nodes = HashMap::from([(structure, graph.add_node(structure))]);
        // What each node's struct writes, by the node's index.
        let mut found: Vec<Written> = Vec::new();
        while found.len() < graph.node_count() {
            let node = NodeIndex::new(found.len());
            let own = written(graph[node]);
            for &parent in &own.parents {
                if self.starts.contains_key(&parent) {
                    continue;
                }
                let target = *nodes
                    .entry(parent)
                    .or_insert_with(|| graph.add_node(parent));
                graph.add_edge(node, target, ());
            }
            found.push(own);
        }
        // A component is one struct, or the structs of an inheritance cycle,
        // which TYPE-6 rejects and which have one line between them. It
        // comes after those above it, so only a parent in the same component
        // has no line here.
        for component in kosaraju_scc(&graph) {
            let above: Vec<usize> = component
                .iter()
                .flat_map(|node| &found[node.index()].parents)
                .filter_map(|parent| self.starts.get(parent).copied().flatten())
                .collect();
            let mut start = self.joined(&above);
            for &node in &component {
                if found[node.index()].has_fields {
                    start = Some(self.link(graph[node], start));
                }
            }
            for &node in &component {
                self.starts.insert(graph[node], start);
            }
        }
    }

    /// The lines that start at `starts`, one after the other, each struct
    /// where it is met first. It is the first line itself where the others
    /// add nothing to it.
    fn joined(&mut self, starts: &[usize]) -> Option<usize> {
        let &first = starts.first()?;
        let mut others: Vec<usize> = starts.iter().copied().filter(|&at| at != first).collect();
        others.dedup();
        if others.is_empty() {
            return Some(first);
        }
        let mut order: Vec<StructId> = self.from(Some(first)).collect();
        let own = order.len();
        let mut met: HashSet<StructId> = order.iter().copied().collect();
        for other in others {
            order.extend(
                self.from(Some(other))
                    .filter(|&structure| met.insert(structure)),
            );
        }
        if order.len() == own {
            return Some(first);
        }
        // From the far end, as a link names the one after it.
        let mut start = None;
        for structure in order.into_iter().rev() {
            start = Some(self.link(structure, start));
        }
        start
    }

    /// Adds a link, and gives its place.
    fn link(&mut self, structure: StructId, above: Option<usize>) -> usize {
        self.links.push(Link { structure, above });
        self.links.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::{StructLines, Written};

    fn written(has_fields: bool, parents: &[usize]) -> Written {
        Written {
            has_fields,
            parents: parents.iter().map(|&parent| (0, parent)).collect(),
        }
    }

    /// The line of `structure` among `structs`, by position.
    fn line(lines: &mut StructLines, structs: &[(bool, &[usize])], structure: usize) -> Vec<usize> {
        lines.follow((0, structure), |(_, at)| {
            written(structs[at].0, structs[at].1)
        });
        lines.line((0, structure)).map(|(_, at)| at).collect()
    }

    /// UNIT-7 (#1493): many leaves under one long chain follow it once
    /// between them, and one whose structs write no field is no part of a
    /// leaf's line.
    #[test]
    fn leaves_under_a_chain_share_it() {
        const LINKS: usize = 300;
        for fields in [false, true] {
            let mut lines = StructLines::default();
            let (mut asked, mut visited) = (0, 0);
            for leaf in LINKS..2 * LINKS {
                lines.follow((0, leaf), |(_, at)| {
                    asked += 1;
                    match at {
                        0 => written(fields, &[]),
                        // Each leaf writes a field and is under the last link.
                        at if at >= LINKS => written(true, &[LINKS - 1]),
                        at => written(fields, &[at - 1]),
                    }
                });
                visited += lines.line((0, leaf)).count();
            }
            assert_eq!(asked, 2 * LINKS);
            assert_eq!(visited, LINKS * if fields { LINKS + 1 } else { 1 });
            // One link for each struct with a field: no line is copied.
            assert_eq!(lines.links.len(), LINKS * if fields { 2 } else { 1 });
        }
    }

    /// A parent's whole line comes before the next parent's, and a struct
    /// that two parents have stands where it is met first.
    #[test]
    fn a_second_parent_adds_what_the_first_has_not() {
        let structs: [(bool, &[usize]); 6] = [
            (true, &[]),
            (true, &[0]),
            (true, &[0]),
            (true, &[1, 2]),
            // Its second parent is above its first, so it adds nothing.
            (false, &[3, 0]),
            (false, &[]),
        ];
        let mut lines = StructLines::default();
        assert_eq!(line(&mut lines, &structs, 3), [3, 1, 0, 2]);
        let links = lines.links.len();
        assert_eq!(line(&mut lines, &structs, 4), [3, 1, 0, 2]);
        assert_eq!(lines.links.len(), links);
        assert!(line(&mut lines, &structs, 5).is_empty());
    }

    /// TYPE-6 rejects a cycle: it ends, and each struct in it or under it has
    /// the fields of all of it and of what is above.
    #[test]
    fn a_cycle_ends_and_has_one_line() {
        let structs: [(bool, &[usize]); 5] = [
            (true, &[]),
            (true, &[2]),
            (true, &[1, 0]),
            (true, &[1]),
            (true, &[4]),
        ];
        let mut lines = StructLines::default();
        let mut sorted = |structure| {
            let mut line = line(&mut lines, &structs, structure);
            line.sort_unstable();
            line
        };
        assert_eq!(sorted(1), [0, 1, 2]);
        assert_eq!(sorted(2), [0, 1, 2]);
        assert_eq!(sorted(3), [0, 1, 2, 3]);
        assert_eq!(sorted(4), [4]);
    }
}
