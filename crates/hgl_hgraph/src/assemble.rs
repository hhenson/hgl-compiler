//! Puts the pieces `emit` wrote into the target's files: for each
//! module a header of its declarations, a types header of the types it
//! declares where it declares one, and units of its definitions and
//! tests. It also writes an entry unit for each module with a runnable
//! test and for each runnable application (UNIT-14). Part of the
//! transpiler, the last stage.
//!
//! C++ is compiled a unit at a time and whole, so a piece is written
//! only where it is *clear*: neither it nor any piece it names, through
//! the pieces those name, has a form that is not written. A test that
//! is not clear is listed with the first such form, which
//! `hgl_lower::pieces::blocked` finds as it finds it for the hgraph
//! target. Every clear project declaration is a root. Bundled core,
//! library declarations and generic instances follow the same transitive
//! uses as the code that needs them.

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::{DeclarationKind, Program, Type};
use hgl_diagnostics::{Diagnostic, Location};
use hgl_lower::pieces::{Found, Reach, Used, blocked};

use crate::emit::provider::{Natives, Provider};
use crate::emit::{
    APPLICATION, Piece, RESTORE, Written, description_constant, module_namespace, restore_after,
    test_identifier, test_namespace,
};
use crate::{
    Application, Entries, Executable, File, GENERATED_HEADER, Native, Output, Test, Unit,
    application_path, entry_path, header_name, path_stem, provider_check_path, provider_stem,
    runtime, test_stem, types_header_name,
};

/// What blocks each piece of one module: the first form each needs that
/// is not written, or `None` for one that is clear.
struct Blocks {
    /// For each declaration, in the order declared.
    declarations: Vec<Option<Diagnostic>>,
    /// For each named test, in the order declared.
    tests: Vec<Option<Diagnostic>>,
    /// For an application's run statement.
    application: Option<Diagnostic>,
    /// For each instance of a generic declaration, in the order of
    /// [`Written::instances`].
    instances: Vec<Option<Diagnostic>>,
    /// For each explicit instantiation in the requesting module (GEN-8).
    requests: Vec<Option<Diagnostic>>,
}

/// UNIT-11, LIB-10 to LIB-12: use the file's origin, even for a
/// project building core or a library under its own name.
fn project_root(at: Location, library: &dyn Fn(Location) -> bool) -> bool {
    at.file.supplied_index().is_none() && !library(at)
}

/// TST-1, TST-14, UNIT-14, GEN-8: a shared constant or helper can be
/// reached under different candidates and with different concrete leaves.
/// Block only the root whose view would lose a selection.
pub(crate) fn check_entry_boxes(
    program: &Program,
    written: &mut [Written],
    equality: &crate::emit::equality::Boxes<'_>,
    library: &dyn Fn(Location) -> bool,
    diagnostics: &mut hgl_diagnostics::Diagnostics,
) {
    enum Root {
        Test(usize),
        Application,
        Declaration(usize),
        Request(usize),
    }

    let shared = hgl_analyser::TestCandidateScope::shared(program);
    let check_declarations = equality.needs_root_check(written);
    for (index, unit) in program.modules.iter().enumerate() {
        let pieces = &*written;
        let module = &pieces[index];
        let mut refusals = Vec::new();
        let production = if unit.application {
            hgl_analyser::TestCandidateScope::of(program, unit, false)
        } else {
            shared
        };
        let tests = hgl_analyser::TestCandidateScope::of(program, unit, true);
        let mut check = |kind: Root, root: &Piece| {
            if root.reach.broken.is_some() {
                return;
            }
            let (scope, test) = match kind {
                Root::Test(test) => (tests, Some(test)),
                _ => (production, None),
            };
            // GEN-2: follow the selected definitions, including constants.
            // GEN-8: an explicit request uses its instance just like a call.
            let mut reached = BTreeSet::new();
            follow_uses(
                root.reach.uses.iter().cloned().collect(),
                &mut reached,
                |used| selected_piece(pieces, used).map(|piece| &piece.reach),
            );
            // A constructor and the conversion to any can be in different
            // helpers. Gather the entry's leaves before checking either.
            let selected: Vec<_> = std::iter::once(root)
                .chain(
                    reached
                        .iter()
                        .filter_map(|used| selected_piece(pieces, used))
                        .filter(|piece| !std::ptr::eq(*piece, root)),
                )
                .collect();
            let constructed: Vec<_> = selected
                .iter()
                .flat_map(|piece| piece.constructed_leaves.values())
                .collect();
            let view = crate::emit::equality::View {
                scope,
                module: index,
                test,
                reached: Some(&reached),
                constructed: &constructed,
            };
            if let Some(report) = selected
                .iter()
                .find_map(|piece| equality.refusal(piece, view))
            {
                refusals.push((kind, report));
            }
        };
        for (test, root) in module.tests.iter().enumerate() {
            check(Root::Test(test), root);
        }
        if let Some(root) = &module.application {
            check(Root::Application, root);
        }
        // Shared definitions already saw module candidates at emission.
        // A selected definition can supply additional concrete leaves.
        if check_declarations || unit.application {
            for (of, declared) in unit.declarations.iter().enumerate() {
                if !declared.test_only && project_root(declared.at, library) {
                    check(Root::Declaration(of), &module.declarations[of]);
                }
            }
            for (position, request) in module.requests.iter().enumerate() {
                check(Root::Request(position), request);
            }
        }
        for (kind, report) in refusals {
            let module = &mut written[index];
            let root = match kind {
                Root::Test(test) => &mut module.tests[test],
                Root::Application => module.application.as_mut().expect("application entry"),
                Root::Declaration(of) => &mut module.declarations[of],
                Root::Request(position) => &mut module.requests[position],
            };
            root.reach.broken = Some(report.clone());
            if !diagnostics.as_slice().contains(&report) {
                diagnostics.emit(report);
            }
        }
    }
}

/// The target's output for `program`, whose modules were written as
/// `written`, and the form that blocks each piece of a module other
/// than core's that is blocked by a piece it names: core's pieces are
/// reported where the program reaches them.
pub(crate) fn output(
    program: &Program,
    suffix: &str,
    written: &[Written],
    natives: Natives,
    entries: Entries<'_>,
    debugger: bool,
    library: &dyn Fn(Location) -> bool,
) -> (Output, Vec<Diagnostic>) {
    let include_tests = matches!(entries, Entries::All | Entries::Named(_));
    let core = program.core();
    // GEN-2, TST-1: a selected instance replaces the ordinary body.
    // Its declaration is still needed for the file inventory below.
    let selected = |used: &Used| -> Vec<&Reach> {
        selected_piece(written, used)
            .into_iter()
            .map(|piece| &piece.reach)
            .collect()
    };
    let mut found = Found::new();
    let mut blocked = |piece: &Piece| blocked(selected, &mut found, &piece.reach);
    // TST-14: keep an independent outcome for each case. A target
    // failure in one test's dependency graph does not block the others.
    let blocks: Vec<Blocks> = written
        .iter()
        .map(|module| Blocks {
            declarations: module.declarations.iter().map(&mut blocked).collect(),
            tests: module.tests.iter().map(&mut blocked).collect(),
            application: module.application.as_ref().and_then(&mut blocked),
            requests: module.requests.iter().map(&mut blocked).collect(),
            instances: module
                .instances
                .iter()
                .map(|(_, _, piece)| blocked(piece))
                .collect(),
        })
        .collect();
    // TST-2: an application and a test built together may use different
    // instances of a declaration. Classify the instances reached by ordinary
    // declarations and applications before adding the test roots.
    let split_tests = include_tests
        && written
            .iter()
            .zip(&blocks)
            .any(|(module, blocked)| module.application.is_some() && blocked.application.is_none());
    let mut production = Vec::new();
    let mut testing = Vec::new();
    for (index, (module, blocked)) in written.iter().zip(&blocks).enumerate() {
        for (declaration, block) in blocked.declarations.iter().enumerate() {
            let declared = &program.modules[index].declarations[declaration];
            if block.is_some()
                || (!include_tests && declared.test_only)
                || !project_root(declared.at, library)
            {
                continue;
            }
            let roots = if split_tests && declared.test_only {
                &mut testing
            } else {
                &mut production
            };
            roots.push((index, declaration, None));
        }
        if let Some(piece) = &module.application
            && blocked.application.is_none()
        {
            production.extend(piece.reach.uses.iter().cloned());
        }
        // GEN-8: clear instances explicitly requested by `instantiate`
        // survive as production roots without requiring a call or export.
        for (request, block) in module.requests.iter().zip(&blocked.requests) {
            if block.is_none() {
                production.extend(request.reach.uses.iter().cloned());
            }
        }
        if include_tests {
            for (piece, blocked) in module.tests.iter().zip(&blocked.tests) {
                if blocked.is_none() {
                    testing.extend(piece.reach.uses.iter().cloned());
                }
            }
        }
    }
    // TYPE-3, TYPE-14: registration runs from a parent to its concrete
    // leaves, opposite to the C++ layout dependency. Keep these edges
    // out of blocking and header ordering, where they would create cycles.
    let mut registrations = BTreeMap::<Used, Reach>::new();
    let mut test_registrations = BTreeMap::<Used, Reach>::new();
    for (module, contents) in written.iter().enumerate() {
        for (index, piece) in contents.declarations.iter().enumerate() {
            if let Some(layout) = &piece.layout
                && blocks[module].declarations[index].is_none()
                && (include_tests || !program.modules[module].declarations[index].test_only)
            {
                let edges = if split_tests && program.modules[module].declarations[index].test_only
                {
                    &mut test_registrations
                } else {
                    &mut registrations
                };
                for &(owner, parent) in &layout.registration_parents {
                    edges
                        .entry((owner, parent, None))
                        .or_default()
                        .uses
                        .insert((module, index, None));
                }
            }
        }
    }
    let dependencies_of = |used: &Used| {
        let mut found: Vec<_> = used_pieces(written, used)
            .map(|piece| &piece.reach)
            .collect();
        found.extend(registrations.get(used));
        found
    };
    let mut reached = BTreeSet::new();
    follow_uses(production, &mut reached, dependencies_of);
    let production_reached = split_tests.then(|| reached.clone());
    // TST-2: a test leaf may depend on ordinary library definitions.
    // Follow its edges only after fixing the production inventory. Parents
    // already visited by production will not be visited again.
    for (parent, children) in &test_registrations {
        if reached.contains(parent) {
            testing.extend(children.uses.iter().cloned());
        }
    }
    let test_dependencies = |used: &Used| {
        let mut found = dependencies_of(used);
        found.extend(test_registrations.get(used));
        found
    };
    follow_uses(testing, &mut reached, test_dependencies);
    let test_only = |used: &Used| {
        ((!include_tests || split_tests) && program.modules[used.0].declarations[used.1].test_only)
            || production_reached
                .as_ref()
                .is_some_and(|production| !production.contains(used))
    };
    let generic_leaves: Vec<_> = reached
        .iter()
        .filter(|(module, index, suffix)| {
            suffix.is_none()
                && blocks[*module].declarations[*index].is_none()
                && written[*module].declarations[*index]
                    .layout
                    .as_ref()
                    .is_some_and(|layout| layout.generic_leaf)
        })
        .collect();
    let mut files = Vec::new();
    let mut units = Vec::new();
    let mut units_of = BTreeMap::new();
    let mut placement = Placement::default();
    let mut dependencies = BTreeMap::new();
    let mut providers = Vec::new();
    let mut provider_of = BTreeMap::new();
    for (module, placed) in natives.providers {
        provider_of.insert(module, providers.len());
        providers.push(Native {
            stem: provider_stem(&placed.provider.module),
            check: provider_check_path(&placed.provider.module),
            root: placed.root,
            provider: placed.provider,
        });
    }
    // NATIVE-7: the modules whose providers each object calls.
    let mut called: BTreeMap<UnitOwner, BTreeSet<usize>> = BTreeMap::new();
    // For each test of each module, where its statements start in the
    // unit that holds the test.
    let mut test_lines: Vec<Vec<Vec<(usize, Location)>>> = written
        .iter()
        .map(|module| vec![Vec::new(); module.tests.len()])
        .collect();
    for (index, module) in written.iter().enumerate() {
        let declared = &program.modules[index];
        let path = &declared.path;
        // A type's declaration is in the header alone; each other piece
        // that is clear has its definition in the unit.
        let defined: Vec<(Used, bool, &Piece)> = module
            .declarations
            .iter()
            .zip(&blocks[index].declarations)
            .enumerate()
            .map(|(of, (piece, blocked))| ((index, of, None), piece, blocked))
            .chain(module.instances.iter().zip(&blocks[index].instances).map(
                |((of, suffix, piece), blocked)| {
                    ((index, *of, Some(suffix.clone())), piece, blocked)
                },
            ))
            .filter(|(used, _, _)| reached.contains(used))
            .map(|(used, piece, blocked)| (test_only(&used), used, piece, blocked))
            .filter(|(test_only, _, piece, blocked)| {
                (include_tests || !test_only)
                    && blocked.is_none()
                    && !(piece.text.is_empty()
                        && piece.native_traits.is_empty()
                        && piece.declaration.is_empty()
                        && piece.layout.is_none())
            })
            .map(|(test_only, used, piece, _)| (used, test_only, piece))
            .collect();
        let tests: Vec<(usize, &Piece)> = module
            .tests
            .iter()
            .enumerate()
            .filter(|(test, _)| include_tests && blocks[index].tests[*test].is_none())
            .collect();
        // An application's run statement, where it is clear (UNIT-14).
        let application = module
            .application
            .as_ref()
            .filter(|_| blocks[index].application.is_none());
        if defined.is_empty() && tests.is_empty() && application.is_none() {
            continue;
        }
        // The module's types are in a header of their own, which its
        // header includes; its other declarations are in its header. A native
        // type has a part in each.
        let pieces = || defined.iter().map(|(_, _, piece)| *piece);
        let typed: Vec<&Piece> = pieces()
            .filter(|piece| piece.is_type || !piece.native_traits.is_empty())
            .collect();
        let functions: Vec<&Piece> = pieces().filter(|piece| !piece.is_type).collect();
        // The modules whose enums and structs its declarations name: its
        // header includes their types headers, and no other module's
        // header. An instance is written in its declaration's module
        // (GEN-2), and may name a type of a module that imports that one;
        // a types header includes only the types headers of the modules
        // its own types name, which its module imports (UNIT-3: "Import
        // cycles are rejected"), so no two headers include each other.
        let mut named: BTreeSet<usize> = functions
            .iter()
            .flat_map(|piece| piece.types.iter().map(|(module, _)| *module))
            .filter(|&module| module != index)
            .collect();
        // TYPE-3, TYPE-14: a nullable or silent endpoint need never
        // construct a leaf. Register its concrete specializations before
        // wiring, outside the types header to avoid cyclic includes.
        let consumers = || {
            pieces()
                .chain(tests.iter().map(|(_, piece)| *piece))
                .chain(application)
        };
        // A field includes only the parent's types header. Its module
        // header may never be read, so carry registrations to the consumer
        // through nested layouts, even when they live in another part.
        let mut header_providers = BTreeSet::new();
        if !registrations.is_empty() {
            let roots = defined
                .iter()
                .filter(|(_, _, piece)| piece.layout.is_some())
                .map(|(used, _, _)| used.clone())
                .chain(consumers().flat_map(|piece| piece.reach.uses.iter().cloned()))
                .collect();
            let layouts = reached_layouts(written, roots, &registrations);
            named.extend(registration_modules(
                written,
                index,
                &layouts,
                &registrations,
                &mut header_providers,
            ));
        }
        for piece in consumers() {
            // TYPE-9, TST-5: an alias in the common header can name a
            // foreign type used only by a test recorder or an application.
            if !piece.schema_aliases.is_empty() {
                named.extend(piece.types.iter().map(|(module, _)| *module));
            }
        }
        // TST-2: both the applied parent and the leaf must be reachable
        // in production for the registration to go in the shared header.
        let production_consumers = defined
            .iter()
            .filter(|(_, testing, _)| !testing)
            .map(|(_, _, piece)| *piece)
            .chain(
                tests
                    .iter()
                    .filter(|_| !split_tests)
                    .map(|(_, piece)| *piece),
            )
            .chain(application);
        // TYPE-3, TYPE-4, TYPE-14: a null field can hide an applied parent
        // inside a struct of another module. That module's header may never
        // be read, so look through the layouts that the consumers reach.
        let hidden = if generic_leaves.is_empty() {
            BTreeSet::new()
        } else {
            let roots = production_consumers
                .clone()
                .flat_map(|piece| piece.reach.uses.iter().cloned())
                .collect();
            reached_layouts(written, roots, &registrations)
        };
        let hidden = hidden
            .iter()
            .map(|used| &written[used.0].declarations[used.1])
            .filter(|piece| piece.layout.is_some());
        let mut leaf_roots = BTreeSet::new();
        let leaves = applied_leaves(
            program,
            written,
            production_consumers.chain(hidden),
            generic_leaves
                .iter()
                .copied()
                .filter(|used| !test_only(used)),
            &BTreeSet::new(),
            &mut named,
            &mut leaf_roots,
        );
        registration_providers(
            written,
            leaf_roots.into_iter().collect(),
            &mut header_providers,
        );
        // An importing unit can include this header even when the module
        // has no production object of its own.
        if !header_providers.is_empty() {
            called
                .entry(UnitOwner {
                    module: index,
                    tests_only: false,
                })
                .or_default()
                .extend(header_providers.iter().copied());
        }

        let mut header = format!(
            "{GENERATED_HEADER}\n#pragma once\n\n#include <{}>\n",
            runtime::HEADER
        );
        if !typed.is_empty() {
            header.push_str(&format!(
                "#include \"{}\"\n",
                types_header_name(path, suffix)
            ));
            let types = format!("modules/{}", types_header_name(path, suffix));
            let native = provider_of.get(&index).map(|&own| &providers[own]);
            files.push(File {
                text: restored(types_header(program, index, &typed, native, suffix), &types),
                path: types,
            });
        }
        named.remove(&index);
        append_type_includes(&mut header, program, suffix, &named);
        let namespace = module_namespace(path);
        // TYPE-9: declare each surviving schema once before its first use.
        let aliases: BTreeMap<_, _> = consumers()
            .flat_map(|piece| &piece.schema_aliases)
            .collect();
        if !aliases.is_empty() {
            let declared = namespace.trim_start_matches("::");
            header.push_str(&format!("\nnamespace {declared}\n{{\n"));
            for (index, schema) in aliases {
                header.push_str(&format!("using schema_{index}_ = {schema};\n"));
            }
            header.push_str(&format!("}}  // namespace {declared}\n"));
        }
        append_applied_leaves(&mut header, &namespace, &leaves);
        header.push_str(&declarations(
            namespace.trim_start_matches("::"),
            &functions,
        ));
        let module_header = format!("modules/{}", header_name(path, suffix));
        files.push(File {
            text: restored(header, &module_header),
            path: module_header.clone(),
        });

        // UNIT-1, GEN-2: a definition, including a generic instance,
        // belongs to its declaration's file. Keep the TST-2 views
        // separate and in the analyser's file order within each view.
        let mut by_file = BTreeMap::<(bool, usize), UnitPieces>::new();
        // Keep the includes and namespace of a single-file module
        // byte-for-byte, but never count headers as pieces to split.
        let mut header_only = BTreeMap::<bool, Vec<&Piece>>::new();
        for (used, test_only, piece) in defined {
            let file = declared.declarations[used.1].file;
            if piece.text.is_empty() {
                if declared.files.len() == 1 {
                    header_only.entry(test_only).or_default().push(piece);
                }
                continue;
            }
            by_file
                .entry((test_only, file))
                .or_default()
                .definitions
                .push((used, piece));
        }
        for (test, piece) in tests {
            let file = declared.tests[test].file;
            by_file
                .entry((split_tests, file))
                .or_default()
                .tests
                .push((test, piece));
        }
        if let Some(piece) = application {
            // UNIT-14: an application has exactly one file.
            by_file.entry((false, 0)).or_default().application = Some(piece);
        }
        // TST-2, TYPE-14: a test can need an applied parent hidden inside
        // an imported layout or called definition. Start from emitted
        // test units so a header-only declaration never leaves an orphan.
        let test_consumers = || {
            by_file
                .iter()
                .filter(|((testing, _), _)| *testing)
                .flat_map(|(_, content)| content.pieces())
        };
        let mut test_header = None;
        let mut test_providers = BTreeSet::new();
        if !generic_leaves.is_empty() && test_consumers().next().is_some() {
            let mut used = BTreeSet::new();
            let roots = test_consumers()
                .flat_map(|piece| piece.reach.uses.iter().cloned())
                .collect();
            follow_uses(roots, &mut used, test_dependencies);
            let mut test_named = BTreeSet::new();
            let mut test_leaf_roots = BTreeSet::new();
            let test_leaves = applied_leaves(
                program,
                written,
                test_consumers().chain(used.iter().flat_map(|used| used_pieces(written, used))),
                generic_leaves.iter().copied(),
                &leaves,
                &mut test_named,
                &mut test_leaf_roots,
            );
            if !test_leaves.is_empty() {
                registration_providers(
                    written,
                    test_leaf_roots.into_iter().collect(),
                    &mut test_providers,
                );
                let name = format!("{}{suffix}.h", path_stem("test-leaves-", path));
                let header_path = format!("modules/{name}");
                let mut header = format!("{GENERATED_HEADER}\n#pragma once\n\n");
                test_named.remove(&index);
                append_type_includes(&mut header, program, suffix, &test_named);
                append_applied_leaves(&mut header, &test_namespace(path), &test_leaves);
                files.push(File {
                    text: restored(header, &header_path),
                    path: header_path,
                });
                test_header = Some(name);
            }
        }
        for ((tests_only, file), content) in by_file {
            let owner = UnitOwner {
                module: index,
                tests_only,
            };
            let headers = header_only.remove(&tests_only).unwrap_or_default();
            let own: BTreeSet<usize> = content
                .pieces()
                .chain(headers.iter().copied())
                .flat_map(|piece| piece.natives.iter().copied())
                .collect();
            let required = called.entry(owner).or_default();
            required.extend(own.iter().copied());
            required.extend(header_providers.iter().copied());
            if tests_only {
                required.extend(test_providers.iter().copied());
            }
            let own: Vec<&Native> = own
                .iter()
                .filter_map(|module| provider_of.get(module))
                .map(|&provider| &providers[provider])
                .collect();
            let mut calls: BTreeSet<_> = content
                .pieces()
                .chain(headers.iter().copied())
                .flat_map(|piece| {
                    piece
                        .reach
                        .uses
                        .iter()
                        .map(|used| UnitOwner {
                            module: used.0,
                            tests_only: test_only(used),
                        })
                        .chain(piece.types.iter().map(|(module, declaration)| UnitOwner {
                            module: *module,
                            tests_only: test_only(&(*module, *declaration, None)),
                        }))
                })
                .filter(|used| *used != owner)
                .collect();
            // TST-2, TYPE-14: a test leaf may have no object of its own.
            // Include its module (and hence its type registration) only
            // in test units, even when a production call hides the parent.
            if tests_only && !test_registrations.is_empty() {
                let roots = content
                    .pieces()
                    .chain(headers.iter().copied())
                    .flat_map(|piece| piece.reach.uses.iter().cloned())
                    .collect();
                let mut used = BTreeSet::new();
                follow_uses(roots, &mut used, test_dependencies);
                let modules =
                    registration_modules(written, index, &used, &test_registrations, required);
                for module in modules {
                    calls.insert(UnitOwner {
                        module,
                        tests_only: true,
                    });
                }
            }
            let included: BTreeSet<_> = calls
                .iter()
                .map(|used| used.module)
                .filter(|&used| used != index)
                .collect();
            dependencies
                .entry(owner)
                .or_insert_with(BTreeSet::new)
                .extend(calls);
            let prefix = if tests_only { "test-mod-" } else { "mod-" };
            let mut stem = path_stem(prefix, path);
            stem.push_str(suffix);
            // A dot never occurs in a module stem. Keep the old name
            // even for a single file with a part name (UNIT-1).
            if declared.files.len() > 1
                && let Some(part) = &declared.files[file].part
            {
                stem.push_str(&path_stem(".part-", part));
            }
            let render = |chunk: &UnitPieces<'_>| {
                unit_text(
                    (program, suffix),
                    index,
                    chunk,
                    &headers,
                    included
                        .iter()
                        .map(|&module| header_name(&program.modules[module].path, suffix))
                        .chain(test_header.iter().filter(|_| tests_only).cloned()),
                    &own,
                    &mut test_lines[index],
                )
            };
            for (file, chunk) in content.files(&stem, render) {
                if matches!(entries, Entries::Named(_) | Entries::Application(_)) {
                    placement.record(index, units.len(), chunk);
                }
                units_of
                    .entry(owner)
                    .or_insert_with(Vec::new)
                    .push(units.len());
                units.push(Unit {
                    module: path.clone(),
                    test_only: tests_only,
                    source: file.path.clone(),
                    header: module_header.clone(),
                    includes_core: suffix.is_empty()
                        && core.is_some_and(|core| core == index || included.contains(&core)),
                });
                files.push(file);
            }
        }
    }

    files.extend(providers.iter().map(provider_check));
    // The providers an executable links: its units' modules' own, and those
    // the units call.
    let linked = |owners: &BTreeSet<UnitOwner>| -> Vec<usize> {
        // RUN-1, NATIVE-7: a debug link keeps even unwired definitions.
        // Supply every provider so their native references resolve.
        if debugger {
            return (0..providers.len()).collect();
        }
        let modules: BTreeSet<usize> = owners
            .iter()
            .flat_map(|owner| {
                let calls = called.get(owner).into_iter().flatten().copied();
                calls.chain([owner.module])
            })
            .collect();
        modules
            .iter()
            .filter_map(|module| provider_of.get(module).copied())
            .collect()
    };

    // One executable for each module with a runnable test. Full entries
    // link whole modules. A named entry can narrow this to its definitions.
    let mut executables = Vec::new();
    let mut tests = Vec::new();
    for (index, module) in written.iter().enumerate().filter(|_| include_tests) {
        let declared = &program.modules[index];
        let clear: Vec<(usize, &Piece)> = module
            .tests
            .iter()
            .enumerate()
            .filter(|(test, _)| blocks[index].tests[*test].is_none())
            .collect();
        let executable = (!clear.is_empty()).then_some(executables.len());
        for (position, test) in declared.tests.iter().enumerate() {
            let blocked = blocks[index].tests[position].clone();
            tests.push(Test {
                module: declared.path.clone(),
                name: test.name.clone(),
                integration: test.integration,
                // A duration literal is never negative (LEX-7).
                timeout: test
                    .timeout
                    .map(|micros| std::time::Duration::from_micros(micros.unsigned_abs())),
                executable: executable.filter(|_| blocked.is_none()),
                blocked,
                statements: std::mem::take(&mut test_lines[index][position]),
            });
        }
        if clear.is_empty() {
            continue;
        }
        let roots = [
            UnitOwner {
                module: index,
                tests_only: false,
            },
            UnitOwner {
                module: index,
                tests_only: split_tests,
            },
        ];
        let owners = link_owners(roots.to_vec(), &dependencies);
        // TST-15: narrow registration without losing the full inventory
        // and statement maps above, even for tests sharing an object.
        let mut registered = clear;
        let mut linked_units = link_units(&owners, &units_of);
        if let Entries::Named(names) = entries {
            let selected: Vec<_> = registered
                .iter()
                .copied()
                .filter(|(test, _)| {
                    names.contains(&format!(
                        "{}::{}",
                        declared.path, declared.tests[*test].name
                    ))
                })
                .collect();
            if !selected.is_empty() {
                linked_units = placement.link(
                    selected
                        .iter()
                        .map(|(test, piece)| (placement.tests[&(index, *test)], *piece)),
                );
                registered = selected;
            }
        }
        let source = entry_path(&declared.path);
        files.push(File {
            path: source.clone(),
            text: entry(program, index, &registered),
        });
        executables.push(Executable {
            module: declared.path.clone(),
            source,
            stem: test_stem(&declared.path),
            units: linked_units,
            providers: linked(&owners),
        });
    }

    // UNIT-14: each application, with what stops it being run, and for
    // one that can be run its entry unit and the units its executable is
    // linked from, as a module's tests' are.
    let mut applications = Vec::new();
    for (index, module) in written.iter().enumerate() {
        let Some(run) = &module.application else {
            continue;
        };
        let declared = &program.modules[index];
        let blocked = blocks[index].application.clone();
        let mut application = Application {
            path: declared.path.clone(),
            real_time: declared.run_body.as_ref().is_some_and(|run| run.real_time),
            blocked,
            source: None,
            units: Vec::new(),
            providers: Vec::new(),
        };
        if application.blocked.is_none() {
            files.push(File {
                path: application_path(&declared.path),
                text: application_entry(program, index),
            });
            application.source = Some(application_path(&declared.path));
            let owners = link_owners(
                vec![UnitOwner {
                    module: index,
                    tests_only: false,
                }],
                &dependencies,
            );
            application.units = match entries {
                Entries::Application(path) if path == declared.path => {
                    placement.link([(placement.applications[&index], run)])
                }
                _ => link_units(&owners, &units_of),
            };
            application.providers = linked(&owners);
        }
        applications.push(application);
    }

    // What blocks each piece of the program's own modules that is
    // blocked by another piece.
    let mut blocking = Vec::new();
    for (index, module) in written.iter().enumerate() {
        if Some(index) == core {
            continue;
        }
        let pieces = module
            .declarations
            .iter()
            .zip(&blocks[index].declarations)
            .chain(
                module
                    .tests
                    .iter()
                    .zip(&blocks[index].tests)
                    .filter(|_| include_tests),
            )
            .chain(module.application.iter().zip([&blocks[index].application]))
            .chain(
                module
                    .instances
                    .iter()
                    .map(|(_, _, piece)| piece)
                    .zip(&blocks[index].instances),
            );
        for (piece, blocked) in pieces {
            if let (None, Some(diagnostic)) = (&piece.reach.broken, blocked) {
                blocking.push(diagnostic.clone());
            }
        }
    }

    let output = Output {
        files,
        units,
        executables,
        tests,
        applications,
        providers,
    };
    (output, blocking)
}

/// Bound translation units to keep individual C++ compiles small.
/// One indivisible piece can exceed the bound.
const UNIT_BYTES: usize = 128 * 1024;

/// All objects of one module and view are linked together.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct UnitOwner {
    module: usize,
    tests_only: bool,
}

/// Each kind of piece written into one translation unit.
#[derive(Default)]
struct UnitPieces<'a> {
    definitions: Vec<(Used, &'a Piece)>,
    tests: Vec<(usize, &'a Piece)>,
    application: Option<&'a Piece>,
}

impl<'a> UnitPieces<'a> {
    /// Measure the complete file, including its own #line restores.
    /// Render each half anew for local test lines. The stack visits
    /// the left half first so file numbers follow the piece order.
    fn files(self, stem: &str, mut render: impl FnMut(&Self) -> String) -> Vec<(File, Self)> {
        let mut files = Vec::new();
        let mut pending = vec![self];
        while let Some(mut chunk) = pending.pop() {
            let path = if files.is_empty() {
                format!("modules/{stem}.cpp")
            } else {
                format!("modules/{stem}.{}.cpp", files.len() + 1)
            };
            let text = restored(render(&chunk), &path);
            if text.len() > UNIT_BYTES
                && let Some(rest) = chunk.bisect()
            {
                pending.push(rest);
                pending.push(chunk);
            } else {
                files.push((File { path, text }, chunk));
            }
        }
        files
    }

    /// Leave the first half here and return the second, preserving
    /// definition, test and run statement order. A single piece stays whole.
    fn bisect(&mut self) -> Option<Self> {
        let count =
            self.definitions.len() + self.tests.len() + usize::from(self.application.is_some());
        if count < 2 {
            return None;
        }
        let middle = count / 2;
        let definitions = middle.min(self.definitions.len());
        Some(Self {
            definitions: self.definitions.split_off(definitions),
            tests: self.tests.split_off(middle - definitions),
            application: self.application.take(),
        })
    }

    fn pieces(&self) -> impl Iterator<Item = &'a Piece> + '_ {
        self.definitions
            .iter()
            .map(|(_, piece)| *piece)
            .chain(self.tests.iter().map(|(_, piece)| *piece))
            .chain(self.application)
    }
}

/// #3790: only the final split tells us which object holds a definition.
/// Keep generic instances separate even when they share a declaration
/// (GEN-2), and distinguish test roots from declarations (TST-2).
#[derive(Default)]
struct Placement<'a> {
    definitions: BTreeMap<Used, (usize, &'a Piece)>,
    tests: BTreeMap<(usize, usize), usize>,
    applications: BTreeMap<usize, usize>,
}

impl<'a> Placement<'a> {
    fn record(&mut self, module: usize, unit: usize, chunk: UnitPieces<'a>) {
        for (used, piece) in chunk.definitions {
            self.definitions.insert(used, (unit, piece));
        }
        for (test, _) in chunk.tests {
            self.tests.insert((module, test), unit);
        }
        if chunk.application.is_some() {
            self.applications.insert(module, unit);
        }
    }

    /// Follow calls from definitions, never from their neighbours in a
    /// shared object. The linker discards those unused sections (#3789).
    fn link(&self, roots: impl IntoIterator<Item = (usize, &'a Piece)>) -> Vec<usize> {
        let mut units = BTreeSet::new();
        let mut pending = Vec::new();
        for (unit, piece) in roots {
            units.insert(unit);
            pending.extend(piece.reach.uses.iter().cloned());
        }
        // TST-1, GEN-2: a test-specific instance replaces the ordinary
        // body for this call. Only that exact definition is needed.
        let mut reached = BTreeSet::new();
        follow_uses(pending, &mut reached, |used| {
            self.definitions.get(used).map(|(_, piece)| &piece.reach)
        });
        units.extend(
            reached
                .iter()
                .filter_map(|used| self.definitions.get(used).map(|(unit, _)| *unit)),
        );
        units.into_iter().collect()
    }
}

/// GEN-2: the one definition called by this use.
fn selected_piece<'a>(written: &'a [Written], used: &Used) -> Option<&'a Piece> {
    let (module, declaration, instance) = used;
    let module = written.get(*module)?;
    match instance {
        None => module.declarations.get(*declaration),
        Some(suffix) => module
            .instances
            .iter()
            .find(|(of, named, _)| of == declaration && named == suffix)
            .map(|(_, _, piece)| piece),
    }
}

/// The declaration and, for an instance use, its specialized definition.
fn used_pieces<'a>(
    written: &'a [Written],
    used: &Used,
) -> impl Iterator<Item = &'a Piece> + use<'a> {
    let declaration = written
        .get(used.0)
        .and_then(|module| module.declarations.get(used.1));
    let instance = used.2.as_ref().and_then(|_| selected_piece(written, used));
    declaration.into_iter().chain(instance)
}

/// The lookup returns both declaration and instance for the full inventory,
/// or just the placed definition for a selected link.
fn follow_uses<'a, R: IntoIterator<Item = &'a Reach>>(
    mut pending: Vec<Used>,
    reached: &mut BTreeSet<Used>,
    pieces: impl Fn(&Used) -> R,
) {
    while let Some(used) = pending.pop() {
        if !reached.contains(&used) {
            for reach in pieces(&used) {
                pending.extend(reach.uses.iter().cloned());
            }
            reached.insert(used);
        }
    }
}

/// The declarations reached from `roots` through the fields of structs, and
/// from a parent to the leaves that `registrations` has for it. A function
/// is reached but not followed: its module's header has what it needs.
fn reached_layouts(
    written: &[Written],
    roots: Vec<Used>,
    registrations: &BTreeMap<Used, Reach>,
) -> BTreeSet<Used> {
    let mut layouts = BTreeSet::new();
    follow_uses(roots, &mut layouts, |used| {
        let piece = &written[used.0].declarations[used.1];
        piece
            .layout
            .as_ref()
            .map(|_| &piece.reach)
            .into_iter()
            .chain(registrations.get(used))
    });
    layouts
}

/// The generic leaf specializations of these consumers' applied parents.
/// A test header can reuse the registrations already in its module header.
fn applied_leaves<'a>(
    program: &Program,
    written: &[Written],
    consumers: impl IntoIterator<Item = &'a Piece>,
    candidates: impl Iterator<Item = &'a Used> + Clone,
    shared: &BTreeSet<String>,
    named: &mut BTreeSet<usize>,
    roots: &mut BTreeSet<Used>,
) -> BTreeSet<String> {
    let mut leaves = BTreeSet::new();
    for piece in consumers {
        for parent in piece.applied_parents.values() {
            for used in candidates.clone() {
                let owner = (used.0, used.1);
                if let Some(leaf) = crate::emit::specialized_leaf(program, owner, parent)
                    && !shared.contains(&leaf)
                {
                    leaves.insert(leaf);
                    roots.insert(used.clone());
                    named.insert(owner.0);
                    named.extend(piece.types.iter().map(|(module, _)| *module));
                    // GEN-13: a constant argument can spell an enum from
                    // the originating piece's own module.
                    named.extend(
                        piece
                            .reach
                            .uses
                            .iter()
                            .filter_map(|(module, declaration, _)| {
                                (program.modules[*module].declarations[*declaration].kind
                                    == DeclarationKind::Enum
                                    && written[*module].declarations[*declaration].is_type)
                                    .then_some(*module)
                            }),
                    );
                    // NATIVE-7: substitution can introduce native fields
                    // through an argument the leaf template never names.
                    hgl_lower::types::walk_types(parent, &mut |ty| {
                        if let Type::Named {
                            module,
                            declaration,
                            ..
                        } = ty
                        {
                            let piece = &written[*module].declarations[*declaration];
                            if piece.is_type || !piece.native_traits.is_empty() {
                                named.insert(*module);
                                roots.insert((*module, *declaration, None));
                            }
                        }
                    });
                }
            }
        }
    }
    leaves
}

/// Include the type definitions needed by a header.
fn append_type_includes(
    header: &mut String,
    program: &Program,
    suffix: &str,
    named: &BTreeSet<usize>,
) {
    for &module in named {
        header.push_str(&format!(
            "#include \"{}\"\n",
            types_header_name(&program.modules[module].path, suffix)
        ));
    }
}

/// Emit the initializers that register the applied leaves before wiring.
fn append_applied_leaves(header: &mut String, namespace: &str, leaves: &BTreeSet<String>) {
    if !leaves.is_empty() {
        let declared = namespace.trim_start_matches("::");
        header.push_str(&format!("\nnamespace {declared}\n{{\n"));
        for (slot, leaf) in leaves.iter().enumerate() {
            header.push_str(&format!(
                "inline const auto* const applied_leaf_{slot}_ = ::hgraph::value_schema_descriptor<{leaf}>::value_meta();\n"
            ));
        }
        header.push_str(&format!("}}  // namespace {declared}\n"));
    }
}

/// Foreign type headers with concrete leaf registrations for these parents.
fn registration_modules(
    written: &[Written],
    index: usize,
    parents: &BTreeSet<Used>,
    registrations: &BTreeMap<Used, Reach>,
    providers: &mut BTreeSet<usize>,
) -> BTreeSet<usize> {
    let mut modules = BTreeSet::new();
    let mut leaves = Vec::new();
    for children in parents.iter().filter_map(|used| registrations.get(used)) {
        for &(module, child, _) in &children.uses {
            if written[module].declarations[child]
                .layout
                .as_ref()
                .is_some_and(|layout| !layout.registration.is_empty())
            {
                leaves.push((module, child, None));
                if module != index {
                    modules.insert(module);
                }
            }
        }
    }
    registration_providers(written, leaves, providers);
    modules
}

/// NATIVE-7: inline metadata calls the providers of native fields even
/// when the leaf has no object file. Follow only the registered layouts.
fn registration_providers(written: &[Written], leaves: Vec<Used>, providers: &mut BTreeSet<usize>) {
    let mut fields = BTreeSet::new();
    follow_uses(leaves, &mut fields, |used| {
        let piece = &written[used.0].declarations[used.1];
        piece.layout.as_ref().map(|_| &piece.reach)
    });
    for (module, declaration, _) in fields {
        providers.extend(&written[module].declarations[declaration].natives);
    }
}

/// Follow the whole objects an executable links.
fn link_owners(
    mut pending: Vec<UnitOwner>,
    dependencies: &BTreeMap<UnitOwner, BTreeSet<UnitOwner>>,
) -> BTreeSet<UnitOwner> {
    let mut reached = BTreeSet::new();
    while let Some(unit) = pending.pop() {
        if reached.insert(unit)
            && let Some(calls) = dependencies.get(&unit)
        {
            pending.extend(calls);
        }
    }
    reached
}

/// The units of `owners`, in stable module order.
fn link_units(
    owners: &BTreeSet<UnitOwner>,
    units_of: &BTreeMap<UnitOwner, Vec<usize>>,
) -> Vec<usize> {
    owners
        .iter()
        .filter_map(|unit| units_of.get(unit))
        .flatten()
        .copied()
        .collect()
}

/// Includes the author's own header of a provider (LIB-15f). What it
/// declares is repeated, so a unit that includes it is compiled again when a
/// declaration changes, whatever the times of the files are.
fn provider_include(native: &Native) -> String {
    let Provider {
        module, functions, ..
    } = &native.provider;
    let mut text = format!("// The provider of module {module}, which declares:\n");
    let declared: Vec<&String> = functions.iter().flat_map(|it| &it.declared).collect();
    for line in declared.iter().flat_map(|part| part.lines()) {
        text.push_str(format!("//   {line}").trim_end());
        text.push('\n');
    }
    text.push_str(&format!("#include \"{}\"\n", native.header()));
    text
}

/// The generated unit that checks a provider's source.
fn provider_check(native: &Native) -> File {
    let Provider {
        module,
        namespace,
        functions,
        ..
    } = &native.provider;
    let mut text = format!(
        "{GENERATED_HEADER}\n// The address of each function the provider of module {module} \
         defines: this\n// object needs what the provider's has to define.\n{}\nnamespace\n{{\n",
        provider_include(native)
    );
    let defined = functions.iter().flat_map(|function| &function.defined);
    for (index, function) in defined.enumerate() {
        text.push_str(&format!(
            "[[gnu::used]] auto* const needed_{index}_ = &::{namespace}::{};\n",
            function.name
        ));
    }
    text.push_str("}\n");
    File {
        path: native.check.clone(),
        text,
    }
}

/// Write definitions and keep statement offsets relative to the object
/// that now holds the test (TST-15).
fn unit_text(
    (program, suffix): (&Program, &str),
    index: usize,
    content: &UnitPieces<'_>,
    headers: &[&Piece],
    included: impl IntoIterator<Item = String>,
    natives: &[&Native],
    test_lines: &mut [Vec<(usize, Location)>],
) -> String {
    let path = &program.modules[index].path;
    let mut unit = format!(
        "{GENERATED_HEADER}\n#include \"{}\"\n",
        header_name(path, suffix)
    );
    // TST-2, TST-3: the test bodies use the host's assertions and statement markers.
    if !content.tests.is_empty() {
        unit.push_str(&format!("#include <{}>\n", runtime::TEST_HEADER));
    }
    // ERR-8: the SDK exposes fixed children only in its full wiring API.
    if content
        .pieces()
        .chain(headers.iter().copied())
        .any(|piece| piece.capture)
    {
        unit.push_str("#include <hgraph/types/subgraph_wiring.h>\n");
    } else if content.pieces().any(|piece| piece.stop_readers) {
        // MAP-7: only the call site knows the private key and book schemas.
        // The capture header above already includes this resolver.
        unit.push_str("#include <hgraph/types/graph_wiring.h>\n");
    }
    if content
        .pieces()
        .chain(headers.iter().copied())
        .any(|piece| piece.formatting)
    {
        unit.push_str("#include <hglrt/formatting.h>\n");
    }
    if content
        .pieces()
        .chain(headers.iter().copied())
        .any(|piece| piece.services)
    {
        unit.push_str("#include <hglrt/services.h>\n");
    }
    if content
        .pieces()
        .chain(headers.iter().copied())
        .any(|piece| piece.channels)
    {
        unit.push_str("#include <hglrt/channel_calls.h>\n");
    }
    for name in included {
        unit.push_str(&format!("#include \"{name}\"\n"));
    }
    for native in natives {
        unit.push_str(&provider_include(native));
    }
    // NATIVE-7: each type a call describes, once for the unit. One can name
    // another that comes after it, or itself, so all are declared first.
    let descriptions: BTreeMap<_, _> = content
        .pieces()
        .flat_map(|piece| &piece.descriptions)
        .collect();
    if !descriptions.is_empty() {
        unit.push_str("\nnamespace\n{\n");
        for index in descriptions.keys() {
            unit.push_str(&format!(
                "extern const ::{}::description {};\n",
                runtime::NAMESPACE,
                description_constant(**index)
            ));
        }
        for definition in descriptions.values() {
            unit.push_str(definition);
        }
        unit.push_str("}  // namespace\n");
    }
    if !content.definitions.is_empty() || !headers.is_empty() {
        let namespace = module_namespace(path);
        let declared = namespace.trim_start_matches("::");
        unit.push_str(&format!("\nnamespace {declared}\n{{\n"));
        for (_, piece) in &content.definitions {
            unit.push('\n');
            unit.push_str(&piece.text);
            restore_after(&mut unit, &piece.text);
        }
        unit.push_str(&format!("\n}}  // namespace {declared}\n"));
    }
    if !content.tests.is_empty() {
        let namespace = test_namespace(path);
        let declared = namespace.trim_start_matches("::");
        unit.push_str(&format!("\nnamespace {declared}\n{{\n"));
        let mut first = unit.matches('\n').count() + 2;
        for (test, piece) in &content.tests {
            unit.push('\n');
            test_lines[*test] = piece
                .statements
                .iter()
                .map(|(line, at)| (first + line, *at))
                .collect();
            unit.push_str(&piece.text);
            first += piece.text.matches('\n').count() + 1;
        }
        unit.push_str(&format!("\n}}  // namespace {declared}\n"));
    }
    if let Some(piece) = content.application {
        let namespace = module_namespace(path);
        let declared = namespace.trim_start_matches("::");
        unit.push_str(&format!("\nnamespace {declared}\n{{\n\n{}", piece.text));
        restore_after(&mut unit, &piece.text);
        unit.push_str(&format!("\n}}  // namespace {declared}\n"));
    }
    // TIME-9a.1: beside the code that makes each struct, so an executable that
    // can make one has it, whichever module wires it.
    let constants: BTreeSet<&str> = content
        .pieces()
        .flat_map(|piece| piece.constants.schemas())
        .collect();
    if !constants.is_empty() {
        unit.push_str("\nnamespace\n{\n");
        for (slot, schema) in constants.iter().enumerate() {
            unit.push_str(&format!(
                "[[maybe_unused]] const bool struct_constant_{slot}_ = ::{}::register_constant<{schema}>();\n",
                runtime::NAMESPACE
            ));
        }
        unit.push_str("}  // namespace\n");
    }
    unit
}

/// The types header of module `index`, of the pieces `typed` that
/// declare its types (`emit::Layout`): the types headers of the modules
/// whose types they name; the header of its provider, `native`, and what
/// each native type of it tells the runtime library (NATIVE-6), which a
/// struct that holds one asks; the enums, which a struct's generic parameter
/// may be of, and each struct declared; what each struct inherits from;
/// the structs, each after those it holds, as C++ needs a struct defined
/// before a struct that holds it, though a type may name one declared
/// after it (UNIT-6); and what each struct tells the runtime library.
fn types_header(
    program: &Program,
    index: usize,
    typed: &[&Piece],
    native: Option<&Native>,
    suffix: &str,
) -> String {
    let path = &program.modules[index].path;
    let namespace = module_namespace(path);
    let declared = namespace.trim_start_matches("::");
    let mut text = format!(
        "{GENERATED_HEADER}\n#pragma once\n\n#include <{}>\n",
        runtime::HEADER
    );
    let named: BTreeSet<usize> = typed
        .iter()
        .flat_map(|piece| piece.types.iter().map(|(module, _)| *module))
        .filter(|&module| module != index)
        .collect();
    for &module in &named {
        text.push_str(&format!(
            "#include \"{}\"\n",
            types_header_name(&program.modules[module].path, suffix)
        ));
    }
    let traits: Vec<&str> = typed
        .iter()
        .map(|piece| piece.native_traits.as_str())
        .filter(|traits| !traits.is_empty())
        .collect();
    if let Some(native) = native.filter(|_| !traits.is_empty()) {
        text.push_str(&provider_include(native));
        text.push_str(&format!("\n{}", traits.join("\n")));
    }
    // The structs, each after those it holds; the order declared
    // otherwise. A struct that holds itself does so through a field
    // written indirectly (TYPE-6, `hglrt::recursive`), so an order is
    // still found.
    let structs: Vec<&crate::emit::Layout> = typed
        .iter()
        .filter_map(|piece| piece.layout.as_deref())
        .collect();
    let mut ordered: Vec<&crate::emit::Layout> = Vec::new();
    // `visiting` holds the structs whose dependencies are being placed: one
    // met again there is not followed, so that no order is looked for
    // without end.
    fn visit<'l>(
        layout: &'l crate::emit::Layout,
        structs: &[&'l crate::emit::Layout],
        ordered: &mut Vec<&'l crate::emit::Layout>,
        visiting: &mut Vec<usize>,
    ) {
        if visiting.contains(&layout.declaration)
            || ordered
                .iter()
                .any(|done| done.declaration == layout.declaration)
        {
            return;
        }
        visiting.push(layout.declaration);
        for held in &layout.holds {
            if let Some(first) = structs.iter().find(|other| other.declaration == *held) {
                visit(first, structs, ordered, visiting);
            }
        }
        visiting.pop();
        if !ordered
            .iter()
            .any(|done| done.declaration == layout.declaration)
        {
            ordered.push(layout);
        }
    }
    for layout in &structs {
        visit(layout, &structs, &mut ordered, &mut Vec::new());
    }
    let within =
        |body: String| format!("\nnamespace {declared}\n{{\n{body}\n}}  // namespace {declared}\n");
    // The enums first: a struct's generic parameter may be of one, which
    // its forward declaration names.
    let enums: Vec<String> = typed
        .iter()
        .filter(|piece| piece.is_type && piece.layout.is_none() && !piece.declaration.is_empty())
        .map(|piece| piece.declaration.clone())
        .collect();
    let mut first = format!("\n{}", enums.join("\n"));
    if !ordered.is_empty() {
        let forward: String = ordered
            .iter()
            .map(|layout| layout.forward.as_str())
            .collect();
        let deltas: String = ordered
            .iter()
            .map(|layout| layout.delta_forward.as_str())
            .collect();
        if !enums.is_empty() {
            first.push('\n');
        }
        first.push_str(&format!(
            "{forward}namespace d_\n{{\n{deltas}}}  // namespace d_"
        ));
    }
    text.push_str(&within(first));
    if !ordered.is_empty() {
        let parents: String = ordered
            .iter()
            .map(|layout| layout.parents.as_str())
            .collect();
        if !parents.is_empty() {
            text.push('\n');
            text.push_str(&parents);
        }
        let definitions: Vec<String> = ordered
            .iter()
            .map(|layout| layout.definition.clone())
            .collect();
        text.push_str(&within(format!("\n{}", definitions.join("\n"))));
    }
    if !ordered.is_empty() {
        text.push('\n');
        for layout in &ordered {
            text.push_str(&layout.traits);
        }
        let registrations: String = ordered
            .iter()
            .map(|layout| layout.registration.as_str())
            .collect();
        if !registrations.is_empty() {
            text.push_str(&within(registrations));
        }
    }
    text
}

/// The declarations of `pieces`, in the namespace `namespace`, the
/// types' first: a function may name a type declared after it (UNIT-6).
/// Nothing where none declares anything.
fn declarations(namespace: &str, pieces: &[&Piece]) -> String {
    if pieces.iter().all(|piece| piece.declaration.is_empty()) {
        return String::new();
    }
    let mut text = format!("\nnamespace {namespace}\n{{\n");
    let types = pieces.iter().filter(|piece| piece.is_type);
    let rest = pieces.iter().filter(|piece| !piece.is_type);
    for piece in types.chain(rest) {
        if !piece.declaration.is_empty() {
            text.push('\n');
            text.push_str(&piece.declaration);
        }
    }
    text.push_str(&format!("\n}}  // namespace {namespace}\n"));
    text
}

/// The entry unit of module `index`'s tests: their declarations, a
/// registration of each with the runtime library's test host by its
/// identity (TST-15), and a `main` that runs those its command line
/// names. `clear` is each test that can be run, with its position among
/// the module's tests. The registrations are in the entry unit, and in
/// no module's unit, so that an executable linked with another
/// module's unit runs only its own module's tests.
fn entry(program: &Program, index: usize, clear: &[(usize, &Piece)]) -> String {
    let module = &program.modules[index];
    let tested = test_namespace(&module.path);
    let declared = tested.trim_start_matches("::");
    let mut text = format!("{GENERATED_HEADER}\n#include <{}>\n", runtime::HOST_HEADER);
    text.push_str(&format!("\nnamespace {declared}\n{{\n"));
    for (test, _) in clear {
        let name = test_identifier(&module.tests[*test], *test);
        text.push_str(&format!("void {name}();\n"));
    }
    text.push_str(&format!("}}  // namespace {declared}\n"));
    text.push_str("\nnamespace\n{\n// Each test, by its identity, `module.path::name` (TST-15).\n");
    let registration = crate::emit::testing("Registration");
    for (position, (index, _)) in clear.iter().enumerate() {
        let test = &module.tests[*index];
        let identity = crate::emit::string(&format!("{}::{}", module.path, test.name));
        let name = test_identifier(test, *index);
        text.push_str(&format!(
            "const {registration} test_{position}_{{{identity}, &{tested}::{name}}};\n"
        ));
    }
    text.push_str("}  // namespace\n");
    text.push_str(&format!(
        "\nint main(int argc, char **argv)\n{{\n    return {}(argc, argv);\n}}\n",
        crate::emit::testing("main")
    ));
    text
}

/// The entry unit of application `index` (UNIT-14): the declaration of the
/// function its run statement is written as, and a `main` that is the
/// runtime library's host of it, which runs it once in the mode its word
/// says (RUN-3) and records what became of the run. It includes the host's
/// light header alone, as a test's entry unit does.
fn application_entry(program: &Program, index: usize) -> String {
    let module = &program.modules[index];
    let namespace = module_namespace(&module.path);
    let declared = namespace.trim_start_matches("::");
    let real_time = module.run_body.as_ref().is_some_and(|run| run.real_time);
    let (word, mode) = if real_time {
        ("run", "in real time")
    } else {
        ("eval", "a simulation")
    };
    let library = runtime::NAMESPACE;
    format!(
        "{GENERATED_HEADER}\n#include <{}>\n\nnamespace {declared}\n{{\n\
         ::{library}::application::Output {APPLICATION}();\n}}  // namespace {declared}\n\n\
         // The run statement of `{}` is `{word}`: {mode} (RUN-3).\n\
         int main(int argc, char **argv)\n{{\n    \
         ::{library}::application::main(argc, argv, {real_time}, &{namespace}::{APPLICATION});\n}}\n",
        runtime::APPLICATION_HOST_HEADER,
        module.path,
    )
}

/// `text`, the file at `path`, with each [`RESTORE`] line made the
/// directive that numbers the line after it as the file's own: a test's
/// statements are told to the test host by their lines in the file, and a
/// failure elsewhere names them.
fn restored(text: String, path: &str) -> String {
    if !text.contains(RESTORE) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    for (number, line) in text.split_inclusive('\n').enumerate() {
        if line.trim() == RESTORE {
            // `number` counts from 0: this line is `number + 1`, and the
            // next one `number + 2`.
            out.push_str(&format!(
                "#line {} {}\n",
                number + 2,
                crate::emit::string(path)
            ));
        } else {
            out.push_str(line);
        }
    }
    out
}
