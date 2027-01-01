//! What a piece of a program reaches, and what blocks it. Part of
//! lowering: a transpiler writes a program a piece at a time, each
//! declaration, instance, test and run statement, records in each the
//! first form it does not write and what the piece names, and asks
//! [`blocked`] whether a test or an application reaches a form left out.

use std::collections::{BTreeSet, HashMap};

use hgl_diagnostics::Diagnostic;

use crate::work::{Work, note};

/// What a piece names: a declaration, as the position of its module in
/// the program and its position in that module, and for a declaration
/// that is written by instance, the suffix of the instance named.
pub type Used = (usize, usize, Option<String>);

/// What one piece of a program reaches: the first form in it that the
/// target does not write yet, and the declarations it names, through
/// which it reaches theirs ([`blocked`]).
#[derive(Default)]
pub struct Reach {
    /// The first form in it that the target does not write yet. A piece
    /// with one is left out of the file.
    pub broken: Option<Diagnostic>,
    /// The functions and the types it names.
    pub uses: BTreeSet<Used>,
}

/// What [`blocked`] has found a function or an instance needs, by what
/// names it: the first form it reaches that the target did not write,
/// or none. Each is found once, however many pieces reach it: a chain of
/// as many instances as one call makes (`hgl_analyser::INSTANCES`) is
/// looked through once, and not once for each of its links.
pub type Found = HashMap<Used, Option<Diagnostic>>;

/// The first form `test` needs that the target did not write: one of
/// its own, or of a function it reaches through the functions it
/// names. `pieces` gives what each piece a function or an instance is
/// written as reaches, by what names it: the declaration's own piece,
/// and the instance's (GEN-2). A test or an application that reaches a
/// form the target does not write cannot be run.
///
/// The functions are looked through depth first, in the order each
/// piece names them, each once: a function may be reached twice, or
/// reach itself. What is found of each is kept in `found` where it does
/// not hang on the path it was reached by. Functions that reach each other
/// are settled together, once all they name is looked through: none of them
/// reaches a form left out. Of those on the path to the form found, the last
/// is kept, and each before it, up to the first that reaches back past itself.
pub fn blocked<'p>(
    pieces: impl Fn(&Used) -> Vec<&'p Reach>,
    found: &mut Found,
    test: &Reach,
) -> Option<Diagnostic> {
    if let Some(diagnostic) = &test.broken {
        return Some(diagnostic.clone());
    }
    let mut path = vec![Look::at(0, test.uses.iter().cloned().collect())];
    // Each function met that is not settled yet, in the order met, and its
    // place there. Tarjan's algorithm: one that reaches no place before its
    // own is the first of a group that reach each other, and the group is
    // all that was met from it on.
    let mut open: Vec<Used> = Vec::new();
    let mut places: HashMap<Used, usize> = HashMap::new();
    let result = loop {
        let Some(look) = path.last_mut() else {
            break None;
        };
        let Some(used) = look.uses.get(look.next).cloned() else {
            let (place, lowest) = (look.place, look.lowest);
            path.pop();
            // The last on the path is `test` itself, which has no place.
            let Some(before) = path.last_mut() else {
                continue;
            };
            if lowest < place {
                before.lowest = before.lowest.min(lowest);
                continue;
            }
            // What finds nothing passed nothing that does: each it passed
            // finds nothing, however it is reached.
            for used in open.drain(place..) {
                places.remove(&used);
                found.insert(used, None);
            }
            continue;
        };
        look.next += 1;
        match found.get(&used) {
            Some(Some(diagnostic)) => break Some(diagnostic.clone()),
            Some(None) => continue,
            None => {}
        }
        note(Work::PieceProbe);
        if let Some(&place) = places.get(&used) {
            look.lowest = look.lowest.min(place);
            continue;
        }
        let place = open.len();
        places.insert(used.clone(), place);
        open.push(used.clone());
        let pieces = pieces(&used);
        // The declaration's piece is looked at before the instance's,
        // and what the instance names before what the declaration does.
        if let Some(diagnostic) = pieces.iter().find_map(|piece| piece.broken.clone()) {
            path.push(Look::at(place, Vec::new()));
            break Some(diagnostic);
        }
        let names: Vec<Used> = pieces
            .iter()
            .rev()
            .flat_map(|piece| piece.uses.iter().cloned())
            .collect();
        path.push(Look::at(place, names));
    };
    if result.is_some() {
        // The path without `test`, the form found first. One that reaches
        // back past itself finds what it does only on this path, and so may
        // each that reaches it.
        for look in path.iter().skip(1).rev() {
            if look.lowest < look.place {
                break;
            }
            found.insert(open[look.place].clone(), result.clone());
        }
    }
    result
}

/// A function on the path of [`blocked`], or the test the path starts from.
struct Look {
    /// Its place among the functions that are not settled. Zero for the
    /// test, which is none of them.
    place: usize,
    /// The first place that it names, or one it has looked through does.
    lowest: usize,
    /// What it names.
    uses: Vec<Used>,
    /// How many of those have been looked through.
    next: usize,
}

impl Look {
    fn at(place: usize, uses: Vec<Used>) -> Look {
        Look {
            place,
            lowest: place,
            uses,
            next: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use hgl_diagnostics::{Category, Code, Location};

    use super::*;
    use crate::work::counted;

    fn used(place: usize) -> Used {
        (0, place, None)
    }

    /// One that names the pieces at `names`.
    fn naming(names: &[usize]) -> Reach {
        Reach {
            broken: None,
            uses: names.iter().copied().map(used).collect(),
        }
    }

    /// Pieces of which each names those at its places in `edges`, and those
    /// at `broken` are left out.
    fn pieces(edges: &[Vec<usize>], broken: &[usize]) -> Vec<Reach> {
        // Only the messages tell the diagnostics apart.
        let program = crate::tests::program(&[("m.hgl", "module m\n\nfn one() -> i64 { 1 }\n")]);
        let module = program.module_index("m").expect("the fixture");
        let at: Location = program.modules[module].declarations[0].at;
        let mut all: Vec<Reach> = edges.iter().map(|names| naming(names)).collect();
        for &place in broken {
            let code = Code::Local(crate::codes::local::COMPILER_FAULT);
            let message = format!("piece {place}");
            all[place].broken = Some(Diagnostic::error(Category::Build, code, at, message));
        }
        all
    }

    /// A leaf that each link of a chain names before the next one. With
    /// `back`, the last link names the first.
    #[test]
    fn a_finished_leaf_is_not_looked_for_again() {
        for back in [false, true] {
            for links in [32, 64] {
                let mut edges = vec![Vec::new()];
                edges.extend((1..links).map(|link| vec![0, link + 1]));
                edges.push(if back { vec![0, 1] } else { vec![0] });
                let all = pieces(&edges, &[]);
                let look = |used: &Used| vec![&all[used.1]];
                let mut found = Found::new();
                let (result, probes) = counted(Work::PieceProbe, || {
                    blocked(look, &mut found, &naming(&[1]))
                });
                assert_eq!(result, None);
                assert_eq!(found.len(), links + 1);
                assert!(found.values().all(Option::is_none));
                // The leaf and each link once, and the edge back.
                assert_eq!(probes, links + 1 + usize::from(back));
            }
        }
    }

    /// A chain whose end names a function that names itself, and then one
    /// that is left out: the cycle is done with before the refusal.
    #[test]
    fn a_settled_cycle_keeps_what_the_chain_reaches() {
        for links in [32, 64] {
            // The cycle is piece 0, and the one left out the last.
            let left_out = links + 1;
            let mut edges = vec![vec![0]];
            edges.extend((1..links).map(|link| vec![link + 1]));
            edges.push(vec![0, left_out]);
            edges.push(Vec::new());
            let all = pieces(&edges, &[left_out]);
            let looked = Cell::new(0);
            let look = |used: &Used| {
                looked.set(looked.get() + 1);
                vec![&all[used.1]]
            };
            let mut found = Found::new();
            for link in &all[1..=links] {
                let result = blocked(look, &mut found, link).expect("a refusal");
                assert_eq!(result.message, format!("piece {left_out}"));
            }
            assert!(looked.get() <= links + 1, "{}", looked.get());
        }
    }

    /// X names Y and then P, and Y names X and then Q: which of P and Q is
    /// found first hangs on where the look starts.
    #[test]
    fn what_hangs_on_the_path_is_not_kept() {
        let (x, y, p, q) = (0, 1, 2, 3);
        let edges = [vec![y, p], vec![x, q], Vec::new(), Vec::new()];
        let all = pieces(&edges, &[p, q]);
        let look = |used: &Used| vec![&all[used.1]];
        for order in [[x, y], [y, x]] {
            let mut found = Found::new();
            for start in order.into_iter().chain(order) {
                let result = blocked(look, &mut found, &naming(&[start])).expect("a refusal");
                let first = if start == x { q } else { p };
                assert_eq!(result.message, format!("piece {first}"));
            }
        }
    }
}
