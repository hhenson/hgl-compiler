//! Resolves what `use` lines name, and the operators of `impl fn`.
//!
//! This pass runs after every module's scope is built, because an import
//! reads another module's scope.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use hgl_diagnostics::{Among, Category, Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::program::{DeclarationKind, ImportKind, Module, OperatorRef, PreludeName, Program};
use crate::{RESULT_FORMS, codes, error};

/// Resolves the imports of every module and reports what is wrong with
/// them, then finds the operator of each `impl fn`.
pub fn resolve(program: &mut Program, diagnostics: &mut Diagnostics) {
    resolve_except(program, diagnostics, None);
}

/// Rebuild the import graph for the whole program, and give it to the
/// passes after this one. An installed core scope has no imports and
/// already binds its own operators (GEN-4).
pub fn resolve_except(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
    resolved: Option<usize>,
) -> DiGraph<(), ()> {
    find_modules(program, diagnostics);
    for index in 0..program.modules.len() {
        if Some(index) == resolved {
            continue;
        }
        check_imported_names(program, index, diagnostics);
        check_names_in_files(&program.modules[index], diagnostics);
        let import_conflicts =
            check_declarations_against_imports(&program.modules[index], diagnostics);
        check_names_against_prelude(program, index, diagnostics);
        crate::declare::bind_test_declarations(program, index, &import_conflicts, diagnostics);
        bind_implementations(program, index, diagnostics);
    }
    let graph = import_graph(program);
    check_cycles(program, &graph, diagnostics);
    graph
}

/// UNIT-2: finds the module each import names. One that no file declares
/// is reported once for its `use` line.
fn find_modules(program: &mut Program, diagnostics: &mut Diagnostics) {
    // Looked up before the loop below, which changes the modules and so
    // cannot also read them. Keep the first module for each path: when a
    // colliding rejection-case file owner shares a path with a surviving
    // unit, the surviving unit comes first (TST-20).
    let mut positions: HashMap<String, usize> = HashMap::new();
    for (index, module) in program.modules.iter().enumerate() {
        positions.entry(module.path.clone()).or_insert(index);
    }
    // UNIT-14: "no `use` names" an application.
    let applications: HashSet<usize> = program
        .modules
        .iter()
        .enumerate()
        .filter(|(_, module)| module.application)
        .map(|(index, _)| index)
        .collect();
    // The `use` lines already reported, by where their path is written.
    let mut reported: HashSet<Location> = HashSet::new();
    for module in &mut program.modules {
        for file in &mut module.files {
            for import in &mut file.imports {
                import.module = positions.get(&import.from).copied();
                // An application is imported from as no module is: the
                // names of the line are bound to nothing.
                if import
                    .module
                    .is_some_and(|found| applications.contains(&found))
                {
                    import.module = None;
                    if reported.insert(import.from_at) {
                        diagnostics.emit(
                            error(
                                Category::Module,
                                codes::APPLICATION_IMPORT,
                                import.from_at,
                                format!("`{}` is an application, and is not imported", import.from),
                                "UNIT-14",
                            )
                            .with_note("an application's declarations are private to it"),
                        );
                    }
                    continue;
                }
                // `insert` is true the first time a value is added.
                if import.module.is_none() && reported.insert(import.from_at) {
                    diagnostics.emit(
                        error(
                            Category::Module,
                            codes::IMPORT_UNKNOWN_MODULE,
                            import.from_at,
                            format!("no source file declares module `{}`", import.from),
                            "UNIT-2",
                        )
                        .with_note(
                            "a module is found by its `module` line, in the source roots given",
                        )
                        .seeking(&import.from, Among::Modules),
                    );
                }
            }
        }
    }
}

/// UNIT-2, UNIT-3: a selective import names a public declaration of its
/// module.
fn check_imported_names(program: &Program, index: usize, diagnostics: &mut Diagnostics) {
    for file in &program.modules[index].files {
        for import in &file.imports {
            if import.kind != ImportKind::Selective {
                continue;
            }
            // An unknown module has been reported; its names are not.
            let Some(target) = import.module else {
                continue;
            };
            let exports = Among::Exports(target);
            let target = &program.modules[target];
            let mut declared = target.lookup(&import.name).peekable();
            if declared.peek().is_none() {
                diagnostics.emit(
                    error(
                        Category::Name,
                        codes::IMPORT_UNKNOWN_NAME,
                        import.at,
                        format!("module `{}` declares no `{}`", target.path, import.name),
                        "UNIT-2",
                    )
                    .seeking(&import.name, exports),
                );
            } else if let Some(private) = declared.find(|declaration| !declaration.is_public())
                // Of a temporal and value pair, one exported is enough:
                // the import binds the public declarations of the name.
                && !target.lookup(&import.name).any(|declaration| declaration.is_public())
            {
                let note = if private.test_only {
                    "it is declared for the module's tests (TST-2)"
                } else {
                    "a function, a type, a constant or an operator is private unless marked `export` (UNIT-3)"
                };
                diagnostics.emit(
                    error(
                        Category::Module,
                        codes::IMPORT_PRIVATE,
                        import.at,
                        format!("`{}` is private to module `{}`", import.name, target.path),
                        "UNIT-2",
                    )
                    .with_related(private.at, "declared here")
                    .with_note(note),
                );
            }
        }
    }
}

/// UNIT-12: within a file, a `use` binds no name another `use` has
/// bound.
fn check_names_in_files(module: &Module, diagnostics: &mut Diagnostics) {
    for file in &module.files {
        let mut first: HashMap<&str, Location> = HashMap::new();
        for import in &file.imports {
            // UNIT-15: an alias cannot take the name of the activation form.
            if import.kind == ImportKind::Alias && import.name == "scheduled" {
                diagnostics.emit(error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    import.at,
                    "the alias `scheduled` takes the name of an activation form".to_string(),
                    "UNIT-15",
                ));
            }
            match first.get(import.name.as_str()) {
                Some(&earlier) => {
                    diagnostics.emit(
                        error(
                            Category::Name,
                            codes::NAME_DUPLICATE,
                            import.at,
                            format!("`{}` is imported twice in this file", import.name),
                            "UNIT-12",
                        )
                        .with_related(earlier, "first imported here"),
                    );
                }
                None => {
                    first.insert(&import.name, import.at);
                }
            }
        }
    }
}

/// UNIT-12: "A declaration takes no name its module imports", in any of
/// the module's files. The declaration is the one reported, wherever the
/// import stands. Returns the conflicting named-test declarations, which
/// are not reported again as their test's scope is made (ERR-9).
fn check_declarations_against_imports(
    module: &Module,
    diagnostics: &mut Diagnostics,
) -> HashSet<usize> {
    // Each imported name, with the first place it is imported.
    let mut imported: HashMap<&str, Location> = HashMap::new();
    for file in &module.files {
        for import in &file.imports {
            imported.entry(&import.name).or_insert(import.at);
        }
    }
    let mut test_conflicts = HashSet::new();
    for (position, declaration) in module.declarations.iter().enumerate() {
        if !declaration.kind.binds_name() {
            continue;
        }
        let Some(&import) = imported.get(declaration.name.as_str()) else {
            continue;
        };
        if declaration.test_owner.is_some() {
            test_conflicts.insert(position);
        }
        let rule = if declaration.test_only {
            "TST-2"
        } else {
            "UNIT-12"
        };
        diagnostics.emit(
            error(
                Category::Name,
                codes::NAME_DUPLICATE,
                declaration.at,
                format!(
                    "`{}` is declared in module `{}`, which imports that name",
                    declaration.name, module.path
                ),
                rule,
            )
            .with_related(import, "imported here"),
        );
    }
    test_conflicts
}

/// UNIT-12: "outside core's mandatory module neither a declaration nor
/// an import alias takes a prelude name."
fn check_names_against_prelude(program: &Program, index: usize, diagnostics: &mut Diagnostics) {
    check_names_against_result_forms(&program.modules[index], diagnostics);
    let Some(core) = program.core().filter(|core| *core != index) else {
        return;
    };
    let core = &program.modules[core];
    // The public declaration of core that has `name`, when one has.
    let prelude = |name: &str| {
        core.lookup(name)
            .find(|declaration| declaration.is_public())
    };
    let module = &program.modules[index];
    for declaration in &module.declarations {
        if declaration.test_owner.is_some() || !declaration.kind.binds_name() {
            continue;
        }
        if let Some(bound) = prelude(&declaration.name) {
            diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    declaration.at,
                    format!(
                        "`{}` is declared in module `{}`, and the prelude binds that name",
                        declaration.name, module.path
                    ),
                    "UNIT-12",
                )
                .with_related(bound.at, "declared here, in core's module"),
            );
        }
    }
    for file in &module.files {
        for import in &file.imports {
            if import.kind != ImportKind::Alias {
                continue;
            }
            if let Some(bound) = prelude(&import.name) {
                diagnostics.emit(
                    error(
                        Category::Name,
                        codes::NAME_DUPLICATE,
                        import.at,
                        format!("the alias `{}` takes a name the prelude binds", import.name),
                        "UNIT-12",
                    )
                    .with_related(bound.at, "declared here, in core's module"),
                );
            }
        }
    }
}

/// ERR-13: "`ok`, `err`, `is_ok`, `is_err`, and `capture` are
/// contextual names ... No declaration, import alias, parameter, or
/// local takes one of them (UNIT-12)". Core's module is held to it as
/// any other is.
fn check_names_against_result_forms(module: &Module, diagnostics: &mut Diagnostics) {
    let mut report = |at: Location, name: &str, what: &str| {
        diagnostics.emit(
            error(
                Category::Name,
                codes::NAME_DUPLICATE,
                at,
                format!("`{name}` is the name of a result form, and nothing else takes it"),
                "ERR-13",
            )
            .with_note(format!(
                "{what} takes none of `{}`",
                RESULT_FORMS.join("`, `")
            )),
        );
    };
    for declaration in &module.declarations {
        if declaration.kind.binds_name() && RESULT_FORMS.contains(&declaration.name.as_str()) {
            report(declaration.at, &declaration.name, "a declaration");
        }
    }
    for file in &module.files {
        for import in &file.imports {
            if import.kind == ImportKind::Alias && RESULT_FORMS.contains(&import.name.as_str()) {
                report(import.at, &import.name, "an import alias");
            }
        }
    }
}

/// GEN-4: a candidate "binds that operator through local declaration,
/// selective import, or the prelude. No matching operator is a
/// declaration error." A private operator takes candidates only in its own
/// module (GEN-4, UNIT-3). A native candidate (NATIVE-1) binds the same way.
fn bind_implementations(program: &mut Program, index: usize, diagnostics: &mut Diagnostics) {
    // What is found is gathered first and written back after: the search
    // reads other modules, so it cannot change this one as it goes.
    let mut found: Vec<(usize, OperatorRef)> = Vec::new();
    let mut prelude: Vec<PreludeName> = Vec::new();
    let module = &program.modules[index];
    for (position, implementation) in module.declarations.iter().enumerate() {
        if implementation.kind.candidate().is_none() {
            continue;
        }
        // TST-1: an unnamed test context cannot introduce a candidate.
        if implementation.test_only && implementation.test_owner.is_none() {
            continue;
        }
        let name = implementation.name.as_str();
        let exported_operator = |module: &Module| {
            module
                .scope
                .get(name)
                .into_iter()
                .flatten()
                .copied()
                .find(|&other| {
                    let declaration = &module.declarations[other];
                    declaration.kind.takes_candidate(implementation.kind) && declaration.is_public()
                })
        };

        // A declaration private to this test or one in the module itself (TST-1).
        let local = implementation
            .test_owner
            .and_then(|test| module.tests[test].scope.get(name))
            .or_else(|| module.scope.get(name));
        if let Some(declaration) = local.into_iter().flatten().copied().find(|&declaration| {
            module.declarations[declaration]
                .kind
                .takes_candidate(implementation.kind)
        }) {
            found.push((
                position,
                OperatorRef {
                    module: index,
                    declaration,
                },
            ));
            continue;
        }
        if let Some(other) = local
            .and_then(|declarations| declarations.first())
            .map(|&declaration| &module.declarations[declaration])
        {
            diagnostics.emit(
                error(
                    Category::Operator,
                    codes::IMPL_UNKNOWN_OPERATOR,
                    implementation.at,
                    format!("`{name}` is not an operator, so nothing can implement it"),
                    "GEN-4",
                )
                .with_related(
                    other.at,
                    format!("declared here, as a {}", other.kind.describe()),
                ),
            );
            continue;
        }

        // A selective import of the implementation's own file (UNIT-2).
        let import = module.files[implementation.file].import(name);
        if let Some(import) = import {
            // An import that names nothing has been reported.
            let Some(target) = import.module else {
                continue;
            };
            if import.kind == ImportKind::Selective
                && let Some(declaration) = exported_operator(&program.modules[target])
            {
                found.push((
                    position,
                    OperatorRef {
                        module: target,
                        declaration,
                    },
                ));
            } else if import.kind == ImportKind::Alias
                || program.modules[target].lookup(name).next().is_some()
            {
                diagnostics.emit(
                    error(
                        Category::Operator,
                        codes::IMPL_UNKNOWN_OPERATOR,
                        implementation.at,
                        format!("this import binds no operator named `{name}`"),
                        "GEN-4",
                    )
                    .with_related(import.at, "imported here"),
                );
            }
            continue;
        }

        // The prelude: an exported operator of core's mandatory module (UNIT-11).
        if let Some(core) = program.core()
            && core != index
        {
            if let Some(declaration) = exported_operator(&program.modules[core]) {
                found.push((
                    position,
                    OperatorRef {
                        module: core,
                        declaration,
                    },
                ));
                continue;
            }
            // A name the prelude binds to something else names no
            // operator: "No matching operator is a declaration error."
            let other = program.modules[core]
                .lookup(name)
                .find(|declaration| declaration.is_public());
            if let Some(other) = other {
                diagnostics.emit(
                    error(
                        Category::Operator,
                        codes::IMPL_UNKNOWN_OPERATOR,
                        implementation.at,
                        format!("`{name}` is not an operator, so nothing can implement it"),
                        "GEN-4",
                    )
                    .with_related(
                        other.at,
                        format!(
                            "the prelude binds it: declared here, as a {}",
                            other.kind.describe()
                        ),
                    ),
                );
                continue;
            }
        }

        // Nothing binds it, or the program has no module `core`. See
        // `Module::prelude_names`.
        prelude.push(PreludeName {
            name: name.to_string(),
            at: implementation.at,
        });
        // GEN-4: "No matching operator is a declaration error." With
        // core in the program every operator there is is known.
        if program.core().is_some() {
            diagnostics.emit(error(
                Category::Operator,
                codes::IMPL_UNKNOWN_OPERATOR,
                implementation.at,
                format!("nothing declares an operator `{name}`, so nothing can implement it"),
                "GEN-4",
            ));
        }
    }

    let module = &mut program.modules[index];
    for (position, operator) in found {
        let kind = &mut module.declarations[position].kind;
        *kind = match *kind {
            DeclarationKind::Implementation(role, _) => {
                DeclarationKind::Implementation(role, Some(operator))
            }
            DeclarationKind::NativeCandidate(role, _) => {
                DeclarationKind::NativeCandidate(role, Some(operator))
            }
            other => other,
        };
    }
    module.prelude_names.extend(prelude);
}

/// The imports of `program`: a node for each module and an edge for each
/// module another imports, in the order first written. `petgraph` numbers
/// nodes in the order they are added, so node `n` is module `n`.
pub(crate) fn import_graph(program: &Program) -> DiGraph<(), ()> {
    let mut graph: DiGraph<(), ()> = DiGraph::new();
    for _ in &program.modules {
        graph.add_node(());
    }
    for (index, module) in program.modules.iter().enumerate() {
        // One edge however often the module is imported.
        let imports = module.files.iter().flat_map(|file| &file.imports);
        for target in first_seen(imports.filter_map(|import| import.module)) {
            graph.add_edge(NodeIndex::new(index), NodeIndex::new(target), ());
        }
    }
    graph
}

/// Each of `items` once, where it is first met. For the edges of a graph:
/// `update_edge` would look through the earlier edges of a node for each.
pub fn first_seen<T: Copy + Eq + Hash>(
    items: impl IntoIterator<Item = T>,
) -> impl Iterator<Item = T> {
    let mut met = HashSet::new();
    items.into_iter().filter(move |&item| met.insert(item))
}

/// UNIT-3: "Import cycles are rejected."
///
/// Each group of modules that import one another is reported once, at
/// an import that the order of the files cannot change: the first import
/// into the group in the group's first module by path.
fn check_cycles(program: &Program, graph: &DiGraph<(), ()>, diagnostics: &mut Diagnostics) {
    // A strongly connected component is a largest set of nodes that all
    // reach one another: here, modules in a cycle of imports. A module
    // in no cycle is a component of its own, unless it imports itself.
    for component in kosaraju_scc(graph) {
        let mut members: Vec<usize> = component.iter().map(|node| node.index()).collect();
        members.sort_unstable();
        let first = members[0];
        if members.len() == 1 && !graph.contains_edge(NodeIndex::new(first), NodeIndex::new(first))
        {
            continue;
        }
        let module = &program.modules[first];
        let import = module
            .files
            .iter()
            .flat_map(|file| &file.imports)
            .find(|import| {
                import
                    .module
                    .is_some_and(|target| members.contains(&target))
            });
        // The component has an edge out of every member, so the import
        // is there; `let ... else` keeps this from being a panic if not.
        let Some(import) = import else {
            continue;
        };
        let names: Vec<String> = members
            .iter()
            .map(|&member| format!("`{}`", program.modules[member].path))
            .collect();
        let message = match names.as_slice() {
            [only] => format!("module {only} imports itself"),
            // `[rest @ .., last]` splits the list into all but the last,
            // and the last.
            [rest @ .., last] => {
                format!("modules {} and {last} import one another", rest.join(", "))
            }
            [] => continue,
        };
        diagnostics.emit(error(
            Category::Module,
            codes::IMPORT_CYCLE,
            import.from_at,
            message,
            "UNIT-3",
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::hash::{Hash, Hasher};

    use hgl_diagnostics::Diagnostics;
    use hgl_source::{SourceMap, Span};
    use petgraph::visit::EdgeRef;

    use super::{find_modules, first_seen, import_graph};
    use crate::body::{build, test_inputs::parsed};

    /// An item that counts the comparisons made with it.
    #[derive(Clone, Copy)]
    struct Counted<'a>(usize, &'a Cell<usize>);
    impl PartialEq for Counted<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.1.set(self.1.get() + 1);
            self.0 == other.0
        }
    }
    impl Eq for Counted<'_> {}
    impl Hash for Counted<'_> {
        fn hash<H: Hasher>(&self, state: &mut H) {
            self.0.hash(state);
        }
    }

    /// Items are told apart by few comparisons, and keep their first order.
    #[test]
    fn many_items_are_compared_with_few_others() {
        const ITEMS: usize = 1000;
        let examined = Cell::new(0);
        // Each item twice: from the last to the first, and back.
        let items = (0..ITEMS).rev().chain(0..ITEMS);
        let found: Vec<usize> = first_seen(items.map(|item| Counted(item, &examined)))
            .map(|item| item.0)
            .collect();
        assert!(found.into_iter().eq((0..ITEMS).rev()));
        // A search would make about a million comparisons.
        assert!(examined.get() <= 8 * ITEMS, "{}", examined.get());
    }

    /// UNIT-2: look up each imported wrapper target in its own file.
    #[test]
    fn selective_imports_keep_their_first_binding_and_written_order() {
        use std::fmt::Write as _;
        // A separator avoids primitive keywords such as f64.
        let names: Vec<_> = (1..=200).map(|i| format!("f_{i}")).collect();
        let mut exported = String::from("module b\n");
        let mut consumer = format!(
            "module a\nuse b::{{{}}}\nuse b::{{f_1}}\n",
            names.join(", ")
        );
        for name in &names {
            writeln!(exported, "export const fn {name}() -> i64 => 42").unwrap();
            writeln!(consumer, "const fn wrap_{name}() -> i64 => {name}()").unwrap();
        }
        let mut sources = SourceMap::new();
        let files = [
            parsed(&mut sources, "a.hgl", &consumer),
            parsed(&mut sources, "b.hgl", &exported),
        ];
        let store = build(&files);
        let mut diagnostics = Diagnostics::new();
        let mut program = crate::assemble::assemble(&store, &[], &mut diagnostics);
        for module in &mut program.modules {
            crate::declare::declare(module, &store, &[&[], &[]], &mut diagnostics);
        }
        super::resolve(&mut program, &mut diagnostics);
        crate::program::IMPORT_CANDIDATES.set(0);
        crate::resolve::resolve(&mut program, &store, &mut diagnostics);
        // Count only resolution, before the direct lookups below. Each
        // wrapper must use the index. A list search would visit 20,100 entries.
        let examined = crate::program::IMPORT_CANDIDATES.get();
        assert!(
            (names.len()..=4 * names.len()).contains(&examined),
            "{examined}"
        );
        let module = &program.modules[0];
        let calls = module
            .resolved_names()
            .filter(|(_, _, used)| {
                matches!(
                    used.binding,
                    crate::program::Binding::Declarations { module: 1, .. }
                )
            })
            .map(|(_, _, used)| &used.name);
        assert!(calls.eq(&names));
        let file = &module.files[0];
        assert_eq!(file.imports.len(), 201);
        for (index, name) in names.iter().enumerate() {
            assert!(std::ptr::eq(
                file.import(name).unwrap(),
                &file.imports[index]
            ));
        }
    }

    /// UNIT-2, UNIT-3: a module that is imported often is one edge, and the
    /// edges are in the order first written.
    #[test]
    fn an_import_graph_has_one_edge_for_each_module_in_written_order() {
        let mut sources = SourceMap::new();
        let files = [
            (
                "a.hgl",
                "module a\nuse d as last\nuse b as next\nuse d::{one, two}\nuse c as other\nuse b::{three}\n",
            ),
            ("b.hgl", "module b\nuse d as last\n"),
            ("c.hgl", "module c\n"),
            ("d.hgl", "module d\n"),
        ]
        .map(|(name, text)| parsed(&mut sources, name, text));
        let mut diagnostics = Diagnostics::new();
        let store = build(&files);
        // One list for each file, as the pipeline gives them (TST-13).
        let omitted: Vec<&[Span]> = files.iter().map(|file| file.omit.as_slice()).collect();
        let mut program = crate::assemble::assemble(&store, &[], &mut diagnostics);
        for module in &mut program.modules {
            crate::declare::declare(module, &store, &omitted, &mut diagnostics);
        }
        find_modules(&mut program, &mut diagnostics);
        let paths: Vec<&str> = program.modules.iter().map(|unit| &*unit.path).collect();
        assert_eq!(paths, ["a", "b", "c", "d"]);
        let graph = import_graph(&program);
        assert_eq!(graph.node_count(), 4);
        // `edge_references` gives them in the order they were added.
        let edges: Vec<_> = graph
            .edge_references()
            .map(|edge| (edge.source().index(), edge.target().index()))
            .collect();
        assert_eq!(edges, [(0, 3), (0, 1), (0, 2), (1, 3)]);
    }
}
