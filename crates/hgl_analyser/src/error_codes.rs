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

use crate::body::{BodyStore, Slot, Term, terms::Literal, walk};
use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_lexer::literal::decode_string;

use crate::program::{ErrorCode, Module, Program};
use crate::{codes, error};

/// Fills in [`Module::error_codes`] and the accepted codes of every
/// module, and rejects what ERR-16 rejects.
pub(crate) fn check(program: &mut Program, diagnostics: &mut Diagnostics) {
    // Each module's own registry first, so that a module's check against
    // what it imports does not depend on the order of the modules.
    let own: Vec<Vec<ErrorCode>> = program
        .modules
        .iter()
        .map(|module| registry(module, &program.body_tree, diagnostics))
        .collect();
    for index in 0..program.modules.len() {
        let reachable = imported(&program.modules, index);
        // The module that declares each code the module's imports do.
        let mut inherited: HashMap<&str, usize> = HashMap::new();
        for &other in &reachable {
            for entry in &own[other] {
                inherited.entry(entry.code.as_str()).or_insert(other);
            }
        }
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
    for (position, (&(file_index, _), &owner)) in module
        .error_blocks
        .iter()
        .zip(&module.error_block_owners)
        .enumerate()
    {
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
            let why = if declared.iter().any(|earlier| earlier.code == code) {
                "is written twice in the block"
            } else if hgl_diagnostics::catalogue::is_execution(&code) {
                "is an execution code of the catalogue"
            } else {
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

/// The modules `index` imports, directly or through their imports, not
/// counting itself (UNIT-3 rejects a cycle; this stops at one).
fn imported(modules: &[Module], index: usize) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    let mut pending = vec![index];
    while let Some(current) = pending.pop() {
        let imports = modules[current]
            .files
            .iter()
            .flat_map(|file| &file.imports)
            .filter_map(|import| import.module);
        for next in imports {
            if next != index && !found.contains(&next) {
                found.push(next);
                pending.push(next);
            }
        }
    }
    found
}
