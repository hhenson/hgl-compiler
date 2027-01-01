//! Chooses the crate that each function is written in, its *home*. Part of the hgl-rust
//! transpiler.
//!
//! ```text
//! core:    reduce<digit> --> reduce_values<digit> --+
//! program: folded ---> reduce<digit>                +--> digit
//!
//! home of both instances: the program's crate, which can use core's and has `digit`
//! ```
//!
//! Each module of HGL is a crate, and two crates cannot use each other. A function with no
//! parameters of its own to fill calls only what its module imports, so its home is that
//! module. An instance of a generic function (GEN-2, FN-17) can call a function of a module
//! that its own does not import (GEN-16). Its home is its own module where that makes no
//! circle, and else one whose functions it reaches. No type ties an instance to a crate:
//! the engine has a type for each struct and enum ([`crate::composites`]).
//!
//! Nothing here reads the program: it is a graph of numbers, so a test can give any.

use std::collections::BTreeSet;

use petgraph::algo::kosaraju_scc;
use petgraph::graph::DiGraph;

/// A function or a test that is to have a home.
#[derive(Debug, Default)]
pub(crate) struct Stand {
    /// The module that declares it.
    pub(crate) module: usize,
    /// Whether it can stand in another crate: it is an instance.
    pub(crate) moves: bool,
    /// The places, among all that are to have a home, of those that it calls.
    pub(crate) uses: Vec<usize>,
}

/// What [`homes`] finds.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Homes {
    /// The module in whose crate each stands, by its place.
    pub(crate) of: Vec<usize>,
    /// Those that no crate can hold, each with the one it calls that would close a circle.
    pub(crate) refused: Vec<(usize, usize)>,
}

/// The home of each of `stands`. `imports` has the modules that each module imports, which
/// make no circle (UNIT-3), and the module `core` for each but core.
///
/// An import that no call needs holds no instance back from its own module. Where one that
/// stays so closes the circle for another, every import counts: then the crates use each
/// other as the modules do, and only functions that call each other can be refused.
pub(crate) fn homes(imports: Vec<BTreeSet<usize>>, core: Option<usize>, stands: &[Stand]) -> Homes {
    let mut called = vec![BTreeSet::new(); imports.len()];
    for stand in stands {
        called[stand.module].extend(stand.uses.iter().map(|&used| stands[used].module));
    }
    for (called, imports) in called.iter_mut().zip(&imports) {
        // Core is never to use a crate of the program, so each counts as one that uses core.
        called.extend(core);
        called.retain(|used| imports.contains(used));
    }
    let made = planned(called, stands);
    if made.refused.is_empty() {
        return made;
    }
    planned(imports, stands)
}

/// The home of each of `stands`, where the crates use each other as in `uses` at least.
///
/// Those called have theirs first, and those that call each other have theirs together. So
/// an instance goes with one that it calls and that has left its module, and no other does.
fn planned(mut uses: Vec<BTreeSet<usize>>, stands: &[Stand]) -> Homes {
    let mut graph = DiGraph::<(), ()>::new();
    let nodes: Vec<_> = stands.iter().map(|_| graph.add_node(())).collect();
    for (stand, &node) in stands.iter().zip(&nodes) {
        for &used in &stand.uses {
            graph.add_edge(node, nodes[used], ());
        }
    }
    let mut of: Vec<usize> = stands.iter().map(|stand| stand.module).collect();
    let mut refused = Vec::new();
    // petgraph gives the groups that call each other, those called before their callers.
    for group in kosaraju_scc(&graph) {
        let mut group: Vec<usize> = group.into_iter().map(|node| node.index()).collect();
        group.sort_unstable();
        let Err(closing) = admit(&mut uses, stands, &of, &group) else {
            continue;
        };
        // No instance of the group has left its module yet, so these are also theirs.
        let called = group.iter().flat_map(|&place| &stands[place].uses);
        let called: Vec<usize> = called.map(|&used| of[used]).collect();
        let mut tried = BTreeSet::new();
        let found = called.into_iter().any(|home| {
            tried.insert(home) && {
                for &place in group.iter().filter(|&&place| stands[place].moves) {
                    of[place] = home;
                }
                admit(&mut uses, stands, &of, &group).is_ok()
            }
        });
        if !found {
            for &place in &group {
                of[place] = stands[place].module;
            }
            refused.push(closing);
        }
    }
    Homes { of, refused }
}

/// Adds to `uses` what the crates use of each other where those of `group` stand at their
/// homes in `of`. Where that closes a circle it adds nothing, and gives the first call that
/// does: who calls, and who is called.
fn admit(
    uses: &mut [BTreeSet<usize>],
    stands: &[Stand],
    of: &[usize],
    group: &[usize],
) -> Result<(), (usize, usize)> {
    let mut added: Vec<(usize, usize)> = Vec::new();
    for &place in group {
        for &used in &stands[place].uses {
            let (from, to) = (of[place], of[used]);
            if from == to || uses[from].contains(&to) {
                continue;
            }
            if leads(uses, to, from) {
                for (from, to) in added {
                    uses[from].remove(&to);
                }
                return Err((place, used));
            }
            uses[from].insert(to);
            added.push((from, to));
        }
    }
    Ok(())
}

/// Whether the crate `from` uses the crate `to`, itself or through others.
fn leads(uses: &[BTreeSet<usize>], from: usize, to: usize) -> bool {
    let mut seen = BTreeSet::new();
    let mut waiting = vec![from];
    while let Some(next) = waiting.pop() {
        if next == to {
            return true;
        }
        if seen.insert(next) {
            waiting.extend(&uses[next]);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand(module: usize, moves: bool, uses: &[usize]) -> Stand {
        let uses = uses.to_vec();
        Stand {
            module,
            moves,
            uses,
        }
    }

    /// The homes of `stands` in modules that import those at their places in `imports`.
    fn found(imports: &[&[usize]], stands: &[Stand]) -> Homes {
        let imports = imports.iter().map(|of| of.iter().copied().collect());
        homes(imports.collect(), Some(0), stands)
    }

    /// Core is module 0, and the program module 1. The chain that ends in a function of the
    /// program moves, and an instance of core that calls core alone stays (GEN-2).
    #[test]
    fn a_chain_of_core_goes_with_the_function_that_it_calls() {
        let stands = [
            stand(1, false, &[1]),
            stand(0, true, &[2, 4]),
            stand(0, true, &[3]),
            stand(1, false, &[]),
            stand(0, true, &[5]),
            stand(0, false, &[]),
        ];
        let made = found(&[&[], &[0]], &stands);
        assert_eq!(made.of, [1, 1, 1, 1, 0, 0]);
        assert_eq!(made.refused, []);
    }

    /// Of two modules whose functions one instance calls, the home is the one that can use
    /// the other, in whichever order they are called.
    #[test]
    fn the_home_can_use_all_that_is_called() {
        for calls in [[1, 2], [2, 1]] {
            let stands = [
                stand(0, true, &calls),
                stand(1, false, &[]),
                stand(2, false, &[1]),
            ];
            let made = found(&[&[], &[0], &[0, 1]], &stands);
            assert_eq!(made.of, [2, 1, 2]);
            assert_eq!(made.refused, []);
        }
    }

    /// An instance stays where its module can use one that it does not import (GEN-16), and
    /// that use counts for those after it: the second would close the circle, and moves.
    #[test]
    fn an_instance_stays_where_that_makes_no_circle() {
        let stands = [
            stand(1, true, &[1]),
            stand(2, false, &[]),
            stand(2, true, &[0, 3]),
            stand(1, false, &[]),
        ];
        let made = found(&[&[], &[0], &[0]], &stands);
        assert_eq!(made.of, [1, 2, 1, 1]);
        assert_eq!(made.refused, []);
    }

    /// Module 2 imports module 1 and calls nothing of it, so an instance of 1 can stay and
    /// use 2. It leaves only where its crate would be in a circle otherwise: here by the last
    /// function, of 2, which calls one that has to stand in 1.
    #[test]
    fn an_import_that_no_call_needs_moves_an_instance_only_for_another() {
        let imports: [&[usize]; 3] = [&[], &[0], &[0, 1]];
        let mut stands = vec![stand(1, true, &[1]), stand(2, false, &[])];
        assert_eq!(found(&imports, &stands).of, [1, 2]);
        stands.extend([
            stand(1, false, &[]),
            stand(0, true, &[2]),
            stand(2, false, &[3]),
        ]);
        let made = found(&imports, &stands);
        assert_eq!(made.of, [2, 2, 1, 1, 2]);
        assert_eq!(made.refused, []);
    }

    /// Instances that call each other have one home, or stay where they are.
    #[test]
    fn those_that_call_each_other_stand_together() {
        let stands = [
            stand(0, true, &[1]),
            stand(0, true, &[0, 2]),
            stand(1, false, &[0]),
        ];
        let made = found(&[&[], &[0]], &stands);
        assert_eq!(made.of, [1, 1, 1]);
        assert_eq!(made.refused, []);
    }

    /// Two functions that cannot move, of modules one of which imports the other, and an
    /// instance that each of them reaches the other by: no crate can hold it. What does not
    /// reach it has its home as before.
    #[test]
    fn a_circle_of_functions_that_stay_is_refused() {
        let stands = [
            stand(0, true, &[1, 2]),
            stand(1, false, &[0]),
            stand(2, false, &[0]),
            stand(0, true, &[4]),
            stand(1, false, &[]),
        ];
        let made = found(&[&[], &[0], &[0, 1]], &stands);
        assert_eq!(made.of, [0, 1, 2, 1, 1]);
        assert_eq!(made.refused, [(0, 1)]);
    }
}
