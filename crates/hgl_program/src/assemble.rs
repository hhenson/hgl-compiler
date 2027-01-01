//! Groups files into modules (UNIT-1).
//!
//! > A file names one module and optionally one part. An assembled module
//! > has one declaration scope, at most one unnamed file, and unique part
//! > names.
//!
//! It reads each file's header in the body store (`crate::body`): its
//! module or application line, its path and its part name.

use std::collections::BTreeMap;
use std::sync::Arc;

use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::body::{BodyStore, WrittenForm};
use crate::program::{Module, ModuleFile, Program};
use crate::{codes, error};

/// A file on its way into a module.
struct Entry {
    file: ModuleFile,
    /// Where its part name is written, when it has one.
    part_at: Option<Location>,
    /// True for the file of an application (UNIT-14).
    application: bool,
    /// True when `part` was written with no part name following it.
    missing_part: bool,
    /// True when this file owns a rejection case checked alongside the
    /// surviving source (TST-18, TST-20).
    rejection_owner: bool,
}

/// Groups headers into modules and retains the store for instance reads.
pub fn assemble(
    store: &Arc<BodyStore>,
    rejection_owners: &[bool],
    diagnostics: &mut Diagnostics,
) -> Program {
    // A `BTreeMap` keeps its keys in order, so the modules come out in
    // order of path whatever order the files came in.
    let mut by_path: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for (index, header) in store.files.iter().enumerate() {
        sources.insert(header.file, header.source.clone());
        // UNIT-1, UNIT-14: only source files contribute module or application headers.
        if header.origin(header.root).form != WrittenForm::SourceFile {
            continue;
        }
        // A file with no module line, or none the parser could read, is
        // in no module. The parser has reported it (UNIT-1). UNIT-14:
        // an application's file is headed `application name`, and has
        // no parts.
        let Some(line) = &header.module else {
            continue;
        };
        let Some(path_at) = line.path_at else {
            continue;
        };
        let dotted = line
            .path
            .iter()
            .filter(|word| word.is_identifier())
            .map(|word| &*word.text)
            .collect::<Vec<_>>()
            .join(".");
        if dotted.is_empty() {
            continue;
        }
        let path_at = Location::new(header.file, header.origin(path_at).span);
        by_path.entry(dotted).or_default().push(Entry {
            part_at: line
                .part
                .as_ref()
                .map(|token| Location::new(header.file, token.span)),
            file: ModuleFile {
                file: header.file,
                part: line.part.as_ref().map(|token| token.text.to_string()),
                imports: Vec::new(),
                import_indices: Default::default(),
                path_at,
                header: index,
            },
            application: line.application,
            missing_part: line.missing_part,
            rejection_owner: rejection_owners.get(index).copied().unwrap_or(false),
        });
    }

    let mut program = Program {
        body_tree: Arc::clone(store),
        sources,
        module_by_header: vec![None; store.files.len()],
        ..Program::default()
    };
    for (path, mut entries) in by_path {
        // The unnamed file first, then the parts by name: `None` sorts
        // before `Some`. Within one part name (or unnamed files), surviving
        // files come before any file that owns a rejection case (`false`
        // before `true`), so a duplicate is reported in the owner's file
        // and in no surviving file (TST-20). The sort is stable, so files
        // that tie keep the order they were given in.
        entries.sort_by(|left, right| {
            left.file
                .part
                .cmp(&right.file.part)
                .then(left.rejection_owner.cmp(&right.rejection_owner))
        });
        let mut colliding_owners: Vec<Entry> = Vec::new();
        if entries.len() > 1 && entries.iter().any(|entry| entry.application) {
            if entries.iter().any(|entry| entry.rejection_owner)
                && entries.iter().any(|entry| !entry.rejection_owner)
            {
                // TST-20: report the collision once in each owner's file,
                // never in a surviving file, however many surviving files
                // hold the path. Keep the surviving files as the primary
                // unit so nothing outside the owner is disturbed, and check
                // each colliding owner as its own unit below so its
                // declarations and run count are still diagnosed (TST-18).
                let (owners, surviving): (Vec<_>, Vec<_>) =
                    entries.into_iter().partition(|entry| entry.rejection_owner);
                for owner in &owners {
                    diagnostics.emit(
                        error(
                            Category::Module,
                            codes::APPLICATION_DUPLICATE_PATH,
                            owner.file.path_at,
                            format!("`{path}` is the path of an application, and of this file too"),
                            "UNIT-14",
                        )
                        .with_related(surviving[0].file.path_at, "the other is here"),
                    );
                }
                entries = surviving;
                colliding_owners = owners;
                if entries.len() > 1 && entries.iter().any(|entry| entry.application) {
                    report_application_duplicates(&path, &mut entries, diagnostics);
                } else {
                    check_parts(&path, &entries, diagnostics);
                }
            } else {
                report_application_duplicates(&path, &mut entries, diagnostics);
            }
        } else {
            check_parts(&path, &entries, diagnostics);
        }
        push_module(&mut program, path.clone(), entries);
        for owner in colliding_owners {
            push_module(&mut program, path.clone(), vec![owner]);
        }
    }
    program
}

/// Appends one assembled module or application unit to `program`.
fn push_module(program: &mut Program, path: String, entries: Vec<Entry>) {
    let module_index = program.modules.len();
    for entry in &entries {
        program.module_by_header[entry.file.header] = Some(module_index);
    }
    let application = entries.first().is_some_and(|entry| entry.application);
    let files = entries.into_iter().map(|entry| entry.file).collect();
    (program.modules).push(new_module(path, application, files));
}

/// A module of `files` with nothing read of them yet: each later pass fills
/// its own tables. A test that builds its program by hand starts from it too.
pub fn new_module(path: String, application: bool, files: Vec<ModuleFile>) -> Module {
    Module {
        path,
        application,
        files,
        declarations: Vec::new(),
        tests: Vec::new(),
        prelude_names: Vec::new(),
        uses: Vec::new(),
        contextual_type_reports: Default::default(),
        default_type_reports: Default::default(),
        paired_default_names: Default::default(),
        pass_types: Default::default(),
        field_name_arguments: Default::default(),
        folded_structs: Default::default(),
        hidden_callables: Default::default(),
        hidden_callable_sites: Default::default(),
        hidden_declarations: Default::default(),
        decisions: Vec::new(),
        bindings: Default::default(),
        pack_key_loops: Default::default(),
        decided: Default::default(),
        details: Vec::new(),
        dependent_packs: Default::default(),
        requires: Vec::new(),
        bodies: Vec::new(),
        test_bodies: Vec::new(),
        constants: Vec::new(),
        run: None,
        run_body: None,
        store: Vec::new(),
        store_body: None,
        binds: Vec::new(),
        bind_bodies: Vec::new(),
        defaults: Vec::new(),
        expectations: Vec::new(),
        phases: Vec::new(),
        sources: Vec::new(),
        written: Vec::new(),
        references: Vec::new(),
        annotation_keys: Vec::new(),
        annotation_slots: Default::default(),
        application_keys: Vec::new(),
        delta_inputs: Vec::new(),
        key_type_inputs: Vec::new(),
        struct_applications: Vec::new(),
        instantiation_checks: Vec::new(),
        served: Vec::new(),
        instantiation_requests: Vec::new(),
        call_arguments: Vec::new(),
        scope: Default::default(),
        instantiations: Vec::new(),
        error_blocks: Vec::new(),
        error_codes: Vec::new(),
        accepted_codes: Default::default(),
        selecting: Vec::new(),
        expect_selecting: Vec::new(),
        default_selecting: Vec::new(),
        direct_anonymous: Vec::new(),
        warning_reads: Default::default(),
        graph_return_checks: Vec::new(),
    }
}

/// UNIT-14: "An application's path is no module's and no other
/// application's." Every file of the path but its first is reported and
/// left out: the unit is its first file, and what the others hold is no
/// part of it.
fn report_application_duplicates(
    path: &str,
    entries: &mut Vec<Entry>,
    diagnostics: &mut Diagnostics,
) {
    for later in &entries[1..] {
        diagnostics.emit(
            error(
                Category::Module,
                codes::APPLICATION_DUPLICATE_PATH,
                later.file.path_at,
                format!("`{path}` is the path of an application, and of this file too"),
                "UNIT-14",
            )
            .with_related(entries[0].file.path_at, "the other is here"),
        );
    }
    entries.truncate(1);
}

/// UNIT-1: at most one unnamed file, and unique part names. `entries` is
/// sorted, so files that clash are next to one another.
fn check_parts(path: &str, entries: &[Entry], diagnostics: &mut Diagnostics) {
    // A header written `module p part` with no part name already failed
    // parsing (`syntax.expected_token`) and is not an unnamed file.
    let named_or_unnamed: Vec<&Entry> =
        entries.iter().filter(|entry| !entry.missing_part).collect();
    // `windows(2)` gives each pair of neighbours.
    for pair in named_or_unnamed.windows(2) {
        let (first, later) = (pair[0], pair[1]);
        if first.file.part != later.file.part {
            continue;
        }
        let diagnostic = match (&later.file.part, later.part_at) {
            (Some(part), Some(part_at)) => error(
                Category::Module,
                codes::MODULE_DUPLICATE_PART,
                part_at,
                format!("module `{path}` has two parts named `{part}`"),
                "UNIT-1",
            )
            .with_related(
                first.part_at.unwrap_or(first.file.path_at),
                "the other is here",
            ),
            _ => error(
                Category::Module,
                codes::MODULE_DUPLICATE_UNNAMED,
                later.file.path_at,
                format!("module `{path}` has two unnamed files"),
                "UNIT-1",
            )
            .with_related(first.file.path_at, "the other is here")
            .with_note(format!(
                "name all but one of a module's files: `module {path} part <name>`"
            )),
        };
        diagnostics.emit(diagnostic);
    }
}
