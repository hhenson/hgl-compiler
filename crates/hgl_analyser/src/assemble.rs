//! Groups files into modules (UNIT-1).
//!
//! > A file names one module and optionally one part. An assembled module
//! > has one declaration scope, at most one unnamed file, and unique part
//! > names.
//!
//! It reads each file's header in the body store (`crate::body`): its
//! module or application line, its path and its part name.

use std::collections::BTreeMap;

use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::body::{BodyStore, Bridge, WrittenForm};
use crate::program::{Module, ModuleFile, Program};
use crate::{codes, error};

/// A file on its way into a module.
struct Entry {
    file: ModuleFile,
    /// Where the file's module path is written.
    path_at: Location,
    /// Where its part name is written, when it has one.
    part_at: Option<Location>,
    /// The position of the file's header in the store.
    header: usize,
    /// True for the file of an application (UNIT-14).
    application: bool,
}

/// Builds the program's modules, each with its files and nothing else
/// yet, and for each module the positions of its files' headers in the
/// store, in the same order.
pub(crate) fn assemble(
    store: &BodyStore,
    bridge: &Bridge,
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<Vec<usize>>) {
    // A `BTreeMap` keeps its keys in order, so the modules come out in
    // order of path whatever order the files came in.
    let mut by_path: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for (index, header) in store.files.iter().enumerate() {
        sources.insert(header.file, header.source.clone());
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
        let Some(syntax) = bridge.file_handle(index) else {
            continue;
        };
        by_path.entry(dotted).or_default().push(Entry {
            path_at: Location::new(header.file, header.origin(path_at).span),
            part_at: line
                .part
                .as_ref()
                .map(|token| Location::new(header.file, token.span)),
            file: ModuleFile {
                file: header.file,
                part: line.part.as_ref().map(|token| token.text.to_string()),
                imports: Vec::new(),
                syntax,
                header: index,
            },
            header: index,
            application: line.application,
        });
    }

    let mut program = Program {
        sources,
        module_by_header: vec![None; store.files.len()],
        ..Program::default()
    };
    let mut module_files = Vec::new();
    for (path, mut entries) in by_path {
        // The unnamed file first, then the parts by name: `None` sorts
        // before `Some`. The sort is stable, so files that tie keep the
        // order they were given in; they are the ones reported below.
        entries.sort_by(|left, right| left.file.part.cmp(&right.file.part));
        if entries.len() > 1 && entries.iter().any(|entry| entry.application) {
            // UNIT-14: "An application's path is no module's and no
            // other application's." Every file of the path but its
            // first is reported and left out: the unit is its first
            // file, and what the others hold is no part of it.
            for later in &entries[1..] {
                diagnostics.emit(
                    error(
                        Category::Module,
                        codes::APPLICATION_DUPLICATE_PATH,
                        later.path_at,
                        format!("`{path}` is the path of an application, and of this file too"),
                        "UNIT-14",
                    )
                    .with_related(entries[0].path_at, "the other is here"),
                );
            }
            entries.truncate(1);
        } else {
            check_parts(&path, &entries, diagnostics);
        }
        for entry in &entries {
            program.module_by_header[entry.header] = Some(program.modules.len());
        }
        module_files.push(entries.iter().map(|entry| entry.header).collect());
        let application = entries.first().is_some_and(|entry| entry.application);
        program.modules.push(Module {
            path,
            application,
            files: entries.into_iter().map(|entry| entry.file).collect(),
            declarations: Vec::new(),
            tests: Vec::new(),
            prelude_names: Vec::new(),
            uses: Vec::new(),
            contextual_type_reports: Default::default(),
            default_type_reports: Default::default(),
            paired_default_names: Default::default(),
            field_name_arguments: Default::default(),
            hidden_callables: Default::default(),
            decisions: Vec::new(),
            bindings: Default::default(),
            pack_key_loops: Default::default(),
            decided: Default::default(),
            details: Vec::new(),
            dependent_packs: Default::default(),
            bodies: Vec::new(),
            test_bodies: Vec::new(),
            constants: Vec::new(),
            run: None,
            run_body: None,
            store: Vec::new(),
            store_body: None,
            defaults: Vec::new(),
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
            instantiation_requests: Vec::new(),
            call_arguments: Vec::new(),
            scope: Default::default(),
            instantiations: Vec::new(),
            instantiation_owners: Vec::new(),
            error_blocks: Vec::new(),
            error_block_owners: Vec::new(),
            error_codes: Vec::new(),
            accepted_codes: Default::default(),
            selecting: Vec::new(),
            direct_anonymous: Vec::new(),
            graph_return_checks: Vec::new(),
        });
    }
    (program, module_files)
}

/// UNIT-1: at most one unnamed file, and unique part names. `entries` is
/// sorted, so files that clash are next to one another.
fn check_parts(path: &str, entries: &[Entry], diagnostics: &mut Diagnostics) {
    // `windows(2)` gives each pair of neighbours.
    for pair in entries.windows(2) {
        let (first, later) = (&pair[0], &pair[1]);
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
            .with_related(first.part_at.unwrap_or(first.path_at), "the other is here"),
            _ => error(
                Category::Module,
                codes::MODULE_DUPLICATE_UNNAMED,
                later.path_at,
                format!("module `{path}` has two unnamed files"),
                "UNIT-1",
            )
            .with_related(first.path_at, "the other is here")
            .with_note(format!(
                "name all but one of a module's files: `module {path} part <name>`"
            )),
        };
        diagnostics.emit(diagnostic);
    }
}
