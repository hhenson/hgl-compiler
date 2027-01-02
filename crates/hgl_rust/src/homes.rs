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
//! circle, and else one whose functions it reaches, or one that calls it. No type ties an
//! instance to a crate: the engine has a type for each struct and enum
//! ([`crate::composites`]).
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
/// An import that no call needs holds no instance back from its own module. One that a call
/// needs is kept first, so that an instance goes to the module that uses its own. Where that
/// refuses a program, only what every plan has to have counts, and then a program is refused
/// only where functions that cannot move make the circle.
pub(crate) fn homes(imports: Vec<BTreeSet<usize>>, core: Option<usize>, stands: &[Stand]) -> Homes {
    let mut called = vec![BTreeSet::new(); imports.len()];
    for stand in stands {
        called[stand.module].extend(stand.uses.iter().map(|&used| stands[used].module));
    }
    // Core is never to use a crate of the program, so each counts as one that uses core.
    let mut least = vec![BTreeSet::new(); imports.len()];
    for ((called, least), imports) in called.iter_mut().zip(&mut least).zip(&imports) {
        called.extend(core);
        called.retain(|used| imports.contains(used));
        least.extend(core.filter(|core| imports.contains(core)));
    }
    let made = planned(called, stands);
    if made.refused.is_empty() {
        return made;
    }
    planned(least, stands)
}

/// The home of each of `stands`, where the crates use each other as in `uses` at least.
///
/// Those called have theirs first, and those that call each other have theirs together. So
/// an instance goes with one that it calls and that has left its module, and no other does.
///
/// A function that cannot move has to reach all that it calls through instances, wherever
/// these stand. So that counts before the first instance has a home, and each home is one
/// that those who call the instance can use:
///
/// ```text
/// test in b --> instance --> function in a     b uses a in every plan
///                       \--> function in b     so the instance stands in b, and not in a
/// ```
fn planned(mut uses: Vec<BTreeSet<usize>>, stands: &[Stand]) -> Homes {
    let mut graph = DiGraph::<(), ()>::new();
    let nodes: Vec<_> = stands.iter().map(|_| graph.add_node(())).collect();
    for (stand, &node) in stands.iter().zip(&nodes) {
        for &used in &stand.uses {
            graph.add_edge(node, nodes[used], ());
        }
    }
    // petgraph gives the groups that call each other, those called before their callers.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for group in kosaraju_scc(&graph) {
        let mut group: Vec<usize> = group.into_iter().map(|node| node.index()).collect();
        group.sort_unstable();
        groups.push(group);
    }
    let callers = callers(stands, &groups);
    for (stand, callers) in stands.iter().zip(&callers) {
        for &from in callers.iter().filter(|_| !stand.moves) {
            // Where this closes a circle no plan holds them all, and a call on the way is
            // refused below.
            if from != stand.module && !leads(&uses, stand.module, from) {
                uses[from].insert(stand.module);
            }
        }
    }
    let mut of: Vec<usize> = stands.iter().map(|stand| stand.module).collect();
    let mut refused = Vec::new();
    for group in &groups {
        let calls: Vec<(usize, usize)> = group
            .iter()
            .flat_map(|&place| stands[place].uses.iter().map(move |&used| (place, used)))
            .collect();
        // What the crates use of each other where the group stands at its homes in `of`: for
        // what it calls, and for those that call it.
        let called = |of: &[usize]| -> Vec<(usize, usize)> {
            let calls = calls.iter();
            calls.map(|&(place, used)| (of[place], of[used])).collect()
        };
        let needed = |of: &[usize]| {
            let mut needed = called(of);
            for &place in group {
                needed.extend(callers[place].iter().map(|&from| (from, of[place])));
            }
            needed
        };
        if admit(&mut uses, &needed(&of)).is_ok() {
            continue;
        }
        // No instance of the group has left its module yet, so these are also theirs.
        let mut homes: Vec<usize> = calls.iter().map(|&(_, used)| of[used]).collect();
        // One that calls nothing can still have to leave, and goes to a caller.
        homes.extend(group.iter().flat_map(|&place| &callers[place]));
        let mut tried = BTreeSet::new();
        let found = homes.into_iter().any(|home| {
            tried.insert(home) && {
                for &place in group.iter().filter(|&&place| stands[place].moves) {
                    of[place] = home;
                }
                admit(&mut uses, &needed(&of)).is_ok()
            }
        });
        if !found {
            for &place in group {
                of[place] = stands[place].module;
            }
            // Where only its callers cannot use it, the circle is closed by one of their own
            // calls, which comes later. So each that is refused makes the call it is named by.
            if let Err(closing) = admit(&mut uses, &called(&of)) {
                refused.push(calls[closing]);
            }
        }
    }
    Homes { of, refused }
}

/// The modules of the functions that cannot move and that call each of `stands`, itself or
/// through instances. `groups` has those that call each other, those called first.
fn callers(stands: &[Stand], groups: &[Vec<usize>]) -> Vec<BTreeSet<usize>> {
    let mut callers = vec![BTreeSet::new(); stands.len()];
    for group in groups.iter().rev() {
        let mut all = BTreeSet::new();
        for &place in group {
            all.append(&mut callers[place]);
            all.extend((!stands[place].moves).then_some(stands[place].module));
        }
        for &place in group {
            for &used in &stands[place].uses {
                if stands[place].moves {
                    callers[used].extend(&all);
                } else {
                    callers[used].insert(stands[place].module);
                }
            }
        }
        for &place in group {
            callers[place].clone_from(&all);
        }
    }
    callers
}

/// Adds to `uses` each of `needed`, a crate and one that it uses. Where one closes a circle
/// it adds nothing, and gives the place of that one.
fn admit(uses: &mut [BTreeSet<usize>], needed: &[(usize, usize)]) -> Result<(), usize> {
    let mut added: Vec<(usize, usize)> = Vec::new();
    for (place, &(from, to)) in needed.iter().enumerate() {
        if from == to || uses[from].contains(&to) {
            continue;
        }
        if leads(uses, to, from) {
            for (from, to) in added {
                uses[from].remove(&to);
            }
            return Err(place);
        }
        uses[from].insert(to);
        added.push((from, to));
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

    /// An instance of module 0 calls a function of 1 and one of 2, and a test of 2 calls it.
    /// So 2 uses 1 in every plan, and the instance stands in 2, in whichever order it calls.
    #[test]
    fn a_home_can_be_used_by_those_that_call_the_instance() {
        for calls in [[1, 2], [2, 1]] {
            let stands = [
                stand(0, true, &calls),
                stand(1, false, &[]),
                stand(2, false, &[]),
                stand(2, false, &[0]),
            ];
            let imports = vec![BTreeSet::new(), BTreeSet::from([0]), BTreeSet::from([0])];
            let made = homes(imports, None, &stands);
            assert_eq!(made.of, [2, 1, 2, 2]);
            assert_eq!(made.refused, []);
        }
    }

    /// The instance of 1 calls 1, which imports 2. But 2 has to use 1, through an instance of
    /// core. So the first goes along to where nothing makes a circle: its caller is of 3.
    #[test]
    fn a_call_that_can_move_gives_way_to_one_that_cannot() {
        let stands = [
            stand(1, true, &[1]),
            stand(2, false, &[]),
            stand(1, false, &[]),
            stand(0, true, &[2]),
            stand(2, false, &[3]),
            stand(3, false, &[0]),
        ];
        let made = found(&[&[], &[0, 2], &[0], &[0, 1]], &stands);
        assert_eq!(made.of, [2, 2, 1, 1, 2, 3]);
        assert_eq!(made.refused, []);
    }

    /// An instance that calls nothing leaves its module too, where that uses its caller's.
    #[test]
    fn an_instance_that_calls_nothing_goes_to_its_caller() {
        let stands = [
            stand(1, true, &[]),
            stand(2, false, &[0]),
            stand(1, false, &[3]),
            stand(2, false, &[]),
        ];
        let made = found(&[&[], &[0, 2], &[0]], &stands);
        assert_eq!(made.of, [2, 2, 1, 2]);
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

    /// Functions of 1 and of 2 that cannot move each reach the other module through an
    /// instance. What closes the circle is a call of theirs, and not one of the function that
    /// they reach, which calls nothing and can stand where it is.
    #[test]
    fn a_refusal_names_a_call_that_is_made() {
        let stands = [
            stand(1, false, &[]),
            stand(2, false, &[]),
            stand(0, true, &[0]),
            stand(0, true, &[1]),
            stand(1, false, &[3]),
            stand(2, false, &[2]),
        ];
        let imports = vec![BTreeSet::new(), BTreeSet::from([0]), BTreeSet::from([0])];
        for core in [None, Some(0)] {
            let made = homes(imports.clone(), core, &stands);
            assert!(!made.refused.is_empty(), "{made:?}");
            for (place, used) in &made.refused {
                assert!(stands[*place].uses.contains(used), "{made:?}");
            }
        }
    }

    /// Programs of four functions in three modules that call at most one each, a part of all
    /// that there are: a refusal names a call that is made, and the crates of all that is left
    /// make no circle.
    #[test]
    fn what_is_not_refused_makes_no_circle() {
        // Of each function: its module, whether it moves, and the one it calls, or none.
        const KINDS: usize = 3 * 2 * 5;
        for program in (0..KINDS.pow(4)).step_by(13) {
            let stands: Vec<Stand> = (0..4)
                .map(|place| {
                    let kind = program / KINDS.pow(place) % KINDS;
                    let used = kind / 6;
                    let uses = if used < 4 { vec![used] } else { Vec::new() };
                    stand(kind % 3, kind / 3 % 2 == 1, &uses)
                })
                .collect();
            let made = found(&[&[], &[0], &[0, 1]], &stands);
            let mut left_out = [false; 4];
            for &(place, used) in &made.refused {
                assert!(stands[place].uses.contains(&used), "{stands:?} {made:?}");
                left_out[place] = true;
            }
            // What reaches one that is refused is left out with it.
            for _ in 0..4 {
                for (place, stand) in stands.iter().enumerate() {
                    left_out[place] |= stand.uses.iter().any(|&used| left_out[used]);
                }
            }
            let mut uses = vec![BTreeSet::new(), BTreeSet::from([0]), BTreeSet::from([0])];
            let calls = stands
                .iter()
                .enumerate()
                .filter(|(place, _)| !left_out[*place]);
            let calls: Vec<_> = calls
                .flat_map(|(place, stand)| stand.uses.iter().map(move |&used| (place, used)))
                .map(|(place, used)| (made.of[place], made.of[used]))
                .collect();
            assert_eq!(admit(&mut uses, &calls), Ok(()), "{stands:?} {made:?}");
        }
    }
}
