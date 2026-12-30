//! The error-code registry of each module (ERR-16).
//!
//! Where it sits: after `imports` has found which module each `use`
//! names, and before the passes that read bodies, which ask
//! [`Module::accepts_code`] whether a code a body writes is accepted.
//!
//! A module declares its own failure codes in one `errors { ... }` block.
//! This pass reads each module's blocks, rejects what ERR-16 rejects
//! (`error_code.duplicate`), and records for each module the codes it
//! declares and the codes it accepts.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::body::{BodyStore, Slot, Term, terms::Literal, walk};
use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_lexer::literal::decode_string;

use crate::program::{ErrorCode, Module, Program};
use crate::{codes, error};

/// Fills in [`Module::error_codes`] and the accepted codes of every
/// module, and rejects what ERR-16 rejects. `imports` is the graph that
/// [`crate::imports::resolve_except`] gives.
pub fn check(program: &mut Program, imports: &DiGraph<(), ()>, diagnostics: &mut Diagnostics) {
    // Each module's own registry first, so that a module's check against
    // what it imports does not depend on the order of the modules.
    let own: Vec<Vec<ErrorCode>> = program
        .modules
        .iter()
        .map(|module| registry(module, &program.body_tree, diagnostics))
        .collect();
    let inherited = inherited(imports, |module| &own[module]);
    for (index, inherited) in inherited.iter().enumerate() {
        let mut accepted: HashSet<String> =
            inherited.keys().map(|code| (*code).to_string()).collect();
        for entry in &own[index] {
            // ERR-16: "a code that a module it imports, directly or
            // through their imports, declares". The code is accepted all
            // the same: the import gives it.
            if let Some(&from) = inherited.get(entry.code.as_str()) {
                diagnostics.emit(error(
                    Category::Name,
                    codes::ERROR_CODE_DUPLICATE,
                    entry.at,
                    format!(
                        "`{}` is declared by `{}`, which this module imports",
                        entry.code, program.modules[from].path
                    ),
                    "ERR-16",
                ));
            }
            accepted.insert(entry.code.clone());
        }
        let module = &mut program.modules[index];
        module.error_codes = own[index].clone();
        module.accepted_codes = accepted;
    }
}

/// The codes of the module's first block, each once, in order. Rejects a
/// second block, a code written twice and a code of the catalogue's
/// execution codes; what is rejected is left out.
fn registry(module: &Module, store: &BodyStore, diagnostics: &mut Diagnostics) -> Vec<ErrorCode> {
    let mut declared: Vec<ErrorCode> = Vec::new();
    // The codes of `declared`.
    let mut codes_held: HashSet<String> = HashSet::new();
    for (position, &(file_index, owner)) in module.error_blocks.iter().enumerate() {
        let body = store.owner(owner);
        let file = store.files[body.key.file as usize].file;
        if position > 0 {
            // ERR-16: "A module has one block: a second, in the same file
            // or in another of its files, rejects": the later block, and
            // none of what it holds is the module's.
            diagnostics.emit(error(
                Category::Name,
                codes::ERROR_CODE_DUPLICATE,
                Location::new(file, body.origin(body.at).span),
                "a module declares its error codes in one `errors` block".to_string(),
                "ERR-16",
            ));
            continue;
        }
        for &(slot, used) in &body.roots {
            if !matches!(slot, Slot::ErrorCode(_)) {
                continue;
            }
            let used = walk::own(body, used);
            let Term::Atom(Literal::String(raw)) = body.term(used.term) else {
                continue;
            };
            // A literal the lexer could not read is reported there.
            let Ok(code) = decode_string(raw) else {
                continue;
            };
            // Point at the string literal token itself, not any attached
            // documentation comment that starts the `ErrorCode` node.
            let origin = body.origin(used.at);
            let span = origin
                .tokens
                .iter()
                .find(|(_, token)| token.is_string())
                .map_or(origin.span, |(_, token)| token.span);
            let at = Location::new(file, span);
            let why = if codes_held.contains(&code) {
                "is written twice in the block"
            } else if hgl_diagnostics::catalogue::is_execution(&code) {
                "is an execution code of the catalogue"
            } else {
                codes_held.insert(code.clone());
                declared.push(ErrorCode {
                    code,
                    file: file_index,
                    at,
                });
                continue;
            };
            diagnostics.emit(error(
                Category::Name,
                codes::ERROR_CODE_DUPLICATE,
                at,
                format!("`{code}` {why}"),
                "ERR-16",
            ));
        }
    }
    declared
}

/// The codes a module has or gives, each with a module that declares it.
type Codes<'a> = HashMap<&'a str, usize>;

/// Adds to `codes` those of `more` that it has not.
fn add<'a>(codes: &mut Codes<'a>, more: &Codes<'a>) {
    for (&code, &from) in more {
        codes.entry(code).or_insert(from);
    }
}

/// The codes each module has from the modules it imports, directly or
/// through their imports, each with a module that declares it: one the
/// module imports itself, where there is one. `registry` gives the codes a
/// module declares.
///
/// A module's codes are made from those its imports have, which are worked
/// out first, so each import is followed once. Modules that have the same
/// codes from one place share one map (`Rc`, a counted reference), and a map
/// that several imports of a module share is added to its codes once.
fn inherited<'a>(
    imports: &DiGraph<(), ()>,
    registry: impl Fn(usize) -> &'a [ErrorCode],
) -> Vec<Rc<Codes<'a>>> {
    let mut inherited: Vec<Rc<Codes<'a>>> = vec![Rc::default(); imports.node_count()];
    // What each module gives to one that has codes from it alone: its own
    // and those it inherits. Made when first asked for.
    let mut given: Vec<Option<Rc<Codes<'a>>>> = vec![None; imports.node_count()];
    // The component each module is in, once its turn has come.
    let mut component_of: Vec<Option<usize>> = vec![None; imports.node_count()];
    // A component is one module, or the modules of an import cycle, which
    // UNIT-3 rejects. `kosaraju_scc` gives a component after those it
    // imports from.
    for (position, component) in kosaraju_scc(imports).iter().enumerate() {
        for module in component {
            component_of[module.index()] = Some(position);
        }
        // What comes from outside the component is the same for all of it,
        // but for which module a code is named by.
        let mut met: HashSet<usize> = HashSet::new();
        let outside: Vec<usize> = component
            .iter()
            .flat_map(|&module| imports.neighbors(module))
            .map(NodeIndex::index)
            .filter(|&target| component_of[target] != Some(position) && met.insert(target))
            .collect();
        // The maps to add, each once however many imports share it.
        let mut shared: HashSet<*const Codes<'a>> = HashSet::new();
        let maps: Vec<Rc<Codes<'a>>> = outside
            .iter()
            .map(|&target| &inherited[target])
            .filter(|codes| !codes.is_empty() && shared.insert(Rc::as_ptr(codes)))
            .cloned()
            .collect();
        if let [module] = component.as_slice() {
            let mut declaring = outside
                .iter()
                .copied()
                .filter(|&target| !registry(target).is_empty());
            let same = match (declaring.next(), declaring.next(), maps.as_slice()) {
                (None, _, []) => Some(Rc::default()),
                (None, _, [codes]) => Some(Rc::clone(codes)),
                // One import declares codes, and no other gives any that it
                // does not give too.
                (Some(only), None, maps)
                    if maps.iter().all(|codes| Rc::ptr_eq(codes, &inherited[only])) =>
                {
                    let codes = given[only].get_or_insert_with(|| {
                        let mut codes = Codes::new();
                        for entry in registry(only) {
                            codes.entry(&entry.code).or_insert(only);
                        }
                        add(&mut codes, &inherited[only]);
                        Rc::new(codes)
                    });
                    Some(Rc::clone(codes))
                }
                _ => None,
            };
            if let Some(codes) = same {
                inherited[module.index()] = codes;
                continue;
            }
        }
        // In a cycle, the modules that it holds and those that it imports:
        // each module of it has the codes of all of them but itself.
        let reached: Vec<usize> = if component.len() > 1 {
            let members = component.iter().map(|module| module.index());
            let reached = members.chain(outside.iter().copied());
            reached
                .filter(|&other| !registry(other).is_empty())
                .collect()
        } else {
            Vec::new()
        };
        for &module in component {
            // The modules it imports itself come first, in the order written:
            // `neighbors` starts from the last.
            let mut direct: Vec<usize> = imports.neighbors(module).map(NodeIndex::index).collect();
            direct.reverse();
            let mut codes = Codes::new();
            for &other in direct.iter().chain(&reached) {
                if other == module.index() {
                    continue;
                }
                for entry in registry(other) {
                    codes.entry(&entry.code).or_insert(other);
                }
            }
            for more in &maps {
                add(&mut codes, more);
            }
            inherited[module.index()] = Rc::new(codes);
        }
    }
    inherited
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use hgl_source::{SourceMap, Span};

    use super::{DiGraph, ErrorCode, Location, inherited};

    fn registries(codes: &[&[&str]]) -> Vec<Vec<ErrorCode>> {
        let mut sources = SourceMap::new();
        let file = sources
            .add("m.hgl", "module m\n")
            .expect("the source is small");
        let entry = |code: &&str| ErrorCode {
            code: (*code).to_string(),
            file: 0,
            at: Location::new(file, Span::empty(0)),
        };
        codes
            .iter()
            .map(|module| module.iter().map(entry).collect())
            .collect()
    }

    /// ERR-16 (#1511): in a chain of modules with no codes each registry is
    /// read once for the import of it, and not once for each module above.
    #[test]
    fn a_chain_of_empty_registries_reads_each_once() {
        const MODULES: usize = 500;
        let imports = DiGraph::from_edges((1..MODULES as u32).map(|module| (module, module - 1)));
        let reads = Cell::new(0);
        let found = inherited(&imports, |_| {
            reads.set(reads.get() + 1);
            &[]
        });
        assert_eq!(found.len(), MODULES);
        assert!(found.iter().all(|codes| codes.is_empty()));
        assert_eq!(reads.get(), MODULES - 1);
    }

    /// ERR-16: modules that import one hub, beside modules that give no code,
    /// have one map between them, and so have the modules that import them. A
    /// code is still named by the module that declares it.
    #[test]
    fn relays_of_one_hub_share_its_codes() {
        const RELAYS: u32 = 8;
        // The hub 1 imports 0, and 2 is empty. The relays import both 1 and
        // 2, and each root imports every relay.
        let relays = 3..3 + RELAYS;
        let roots = 3 + RELAYS..3 + 2 * RELAYS;
        let mut edges: Vec<(u32, u32)> = vec![(1, 0)];
        edges.extend(relays.clone().flat_map(|relay| [(relay, 1), (relay, 2)]));
        for root in roots.clone() {
            edges.extend(relays.clone().map(|relay| (root, relay)));
        }
        // The last module imports one that declares a code too, so it has a
        // map of its own.
        let other = 3 + 2 * RELAYS;
        let last = other + 1;
        edges.extend(relays.clone().map(|relay| (last, relay)));
        edges.push((last, other));
        let imports = DiGraph::from_edges(edges);
        let mut codes: Vec<&[&str]> = vec![&[]; last as usize + 1];
        codes[0] = &["base", "both"];
        codes[1] = &["hub", "both"];
        codes[other as usize] = &["other"];
        let own = registries(&codes);
        let found = inherited(&imports, |module| &own[module]);
        for module in relays.chain(roots) {
            assert!(Rc::ptr_eq(&found[module as usize], &found[3]), "{module}");
        }
        assert_eq!(found[3].len(), 3);
        assert_eq!(found[3]["base"], 0);
        assert_eq!(found[3]["hub"], 1);
        assert_eq!(found[3]["both"], 1);
        let last = &found[last as usize];
        assert_eq!(last.len(), 4);
        assert_eq!(last["both"], 1);
        assert_eq!(last["other"], other as usize);
    }

    /// ERR-16: a code is given by the first import written that declares it,
    /// and else by a module below; one that two paths reach is one.
    #[test]
    fn a_diamond_names_the_module_that_declares_each_code() {
        // 3 imports 1 and then 2, which both import 0.
        let imports = DiGraph::from_edges([(1, 0), (2, 0), (3, 1), (3, 2)]);
        let own = registries(&[&["base"], &["left", "both"], &["both"], &["own"]]);
        let found = inherited(&imports, |module| &own[module]);
        let mut top: Vec<_> = found[3].iter().map(|(&code, &from)| (code, from)).collect();
        top.sort_unstable();
        assert_eq!(top, [("base", 0), ("both", 1), ("left", 1)]);
        assert!(found[0].is_empty());
    }

    /// ERR-16, UNIT-3: in an import cycle, which is rejected, a module has
    /// the codes of the others and of what they import, and not its own.
    #[test]
    fn a_cycle_ends_and_shares_its_codes() {
        // 1 and 2 import one another, 2 imports 0, and 3 imports itself.
        let imports = DiGraph::from_edges([(1, 2), (2, 1), (2, 0), (3, 3)]);
        let own = registries(&[&["base"], &["one"], &["two"], &["self"]]);
        let found = inherited(&imports, |module| &own[module]);
        let codes = |module: usize| {
            let mut codes: Vec<_> = found[module].keys().copied().collect();
            codes.sort_unstable();
            codes
        };
        assert_eq!(codes(1), ["base", "two"]);
        assert_eq!(codes(2), ["base", "one"]);
        assert!(codes(3).is_empty());
    }

    /// ERR-16, UNIT-3: in a cycle too, a code is named by the first module
    /// that a module imports itself, in the order written.
    #[test]
    fn a_direct_import_in_a_cycle_comes_first() {
        // 1 imports 2; 2 imports 1 and then 0. All three declare one code.
        let imports = DiGraph::from_edges([(1, 2), (2, 1), (2, 0)]);
        let own = registries(&[&["shared"], &["shared"], &["shared"]]);
        let found = inherited(&imports, |module| &own[module]);
        assert_eq!(found[1]["shared"], 2);
        assert_eq!(found[2]["shared"], 1);
        // And 2 imports 0 first.
        let imports = DiGraph::from_edges([(1, 2), (2, 0), (2, 1)]);
        let found = inherited(&imports, |module| &own[module]);
        assert_eq!(found[2]["shared"], 0);
    }
}
