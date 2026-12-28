//! The order of the passes: layer 17, the entry of the analyser
//! (`docs/architecture/analyser-layers.md`).
//!
//! ```text
//! [ParsedFile] --[body::build]--> body store --[analyse_store]--> Program
//! ```
//!
//! Each entry point builds the body store from the parser's files, then
//! [`analyse_store`] runs the passes over it in order: each reads what the
//! passes before it leave in the program and the store.

use std::sync::Arc;

use hgl_diagnostics::{Diagnostics, Location};
use hgl_source::Span;

use crate::ParsedFile;
use crate::{
    Program, assemble, body, channel_sites, cycles, declare, declared, documentation, error_codes,
    forms, imports, key_types, laws, open_calls, phases, pools, read, resolve, selections,
    services, signatures, store_keys, test_candidates, values, warnings,
};

/// Analyses a program: every file of every module it is made of.
///
/// The files may be given in any order; the result does not depend on it
/// (UNIT-1). A file whose `module` line the parser could not read belongs
/// to no module and is left out; the parser has reported it.
pub fn analyse(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    analyse_with_test_candidates(files, diagnostics, true, None).0
}

/// Analyse the same program as [`analyse`], retaining GEN-5 decisions
/// in source order. Compiler-supplied files and generic bodies are omitted.
pub fn analyse_with_selections(
    files: &[ParsedFile],
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<selections::Call>) {
    analyse_reported(files, diagnostics, values::Reports::default())
}

/// Analyse the same program as [`analyse`], and give the operator calls
/// of its bodies that another program could redirect (CORE-11), in source
/// order: see [`open_calls`]. The calls of compiler-supplied files are left
/// out. Every body is asked, a generic one too.
pub fn analyse_open_calls(
    files: &[ParsedFile],
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<open_calls::OpenCall>) {
    let (program, calls) = analyse_every_call(files, diagnostics);
    let calls = open_calls::open_calls(&program, calls);
    (program, calls)
}

/// Every operator call [`analyse_open_calls`] judges, the closed ones too:
/// what a test holds the typed bodies against.
#[doc(hidden)]
pub fn analyse_every_call(
    files: &[ParsedFile],
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<selections::Call>) {
    analyse_reported(files, diagnostics, values::Reports::of_every_call())
}

/// The program, and the calls `reports` observes in the files the compiler
/// did not supply.
fn analyse_reported(
    files: &[ParsedFile],
    diagnostics: &mut Diagnostics,
    reports: values::Reports,
) -> (Program, Vec<selections::Call>) {
    let (mut program, _) = analyse_with_test_candidates(files, diagnostics, true, Some(&reports));
    let equalities = program.instance_set.get_mut().test_equalities.take();
    let mut calls = reports.finish(equalities.as_deref());
    calls.retain(|call| {
        files
            .iter()
            .any(|file| file.file == call.call.file && !file.compiler_supplied)
    });
    (program, calls)
}

/// Analyse for a production build or run, retaining diagnostics from every body.
/// Test-view instances are kept out of the resulting production units (TST-1).
pub fn analyse_production(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    analyse_with_test_candidates(files, diagnostics, false, None).0
}

/// Analyse the surviving source and retain the unbound bodies for TST-13.
/// Whole-file cases (TST-18) still need a fresh build with that file present.
pub fn analyse_for_rejections<'a>(
    files: &'a [ParsedFile],
    diagnostics: &mut Diagnostics,
) -> (Program, RejectionChecks<'a>) {
    analyse_with_test_candidates(files, diagnostics, true, None)
}

/// The original builder output, before name resolution and GEN-14 choices.
/// Each TST-13 case starts here, never from another case's typed program.
pub struct RejectionChecks<'a> {
    store: Arc<body::BodyStore>,
    omitted: Vec<&'a [Span]>,
    rejection_owners: Vec<bool>,
}

impl RejectionChecks<'_> {
    /// Check one omitted declaration, import or test alongside the surviving
    /// source (TST-13). The location must name an entry in `ParsedFile::omit`.
    pub fn check(&self, owner: Location, diagnostics: &mut Diagnostics) {
        let index = self
            .store
            .file_index(owner.file)
            .expect("a rejection item belongs to a surviving file");
        let mut remaining = self.omitted[index].to_vec();
        let restored = remaining
            .iter()
            .rposition(|&span| span == owner.span)
            .expect("the caller omitted the rejection item");
        remaining.remove(restored);
        let mut omitted = self.omitted.clone();
        omitted[index] = &remaining;

        // The builder lowers omitted owners too. Only the import and owner
        // descriptors depend on omission. SDOC-9 also needs the span list.
        let store = if remaining.contains(&owner.span) {
            (*self.store).clone()
        } else {
            self.store.restored(index, owner.span)
        };
        analyse_store(
            &Arc::new(store),
            &omitted,
            &self.rejection_owners,
            diagnostics,
            true,
            None,
        );
    }
}

fn analyse_with_test_candidates<'a>(
    files: &'a [ParsedFile],
    diagnostics: &mut Diagnostics,
    tests: bool,
    reports: Option<&values::Reports>,
) -> (Program, RejectionChecks<'a>) {
    // UNIT-1, UNIT-11: reserve the same headers and preorder owner ids for
    // core in every program. Stable sorting preserves the caller's user
    // order. Omissions and rejection flags must follow the same headers.
    let mut files: Vec<_> = files.iter().collect();
    files.sort_by_key(|input| input.file.supplied_index().unwrap_or(usize::MAX));
    let store = body::build(&files);
    if cfg!(debug_assertions) {
        body::verify(&store, &files);
    }
    let omitted: Vec<&[Span]> = files.iter().map(|file| file.omit.as_slice()).collect();
    let rejection_owners: Vec<bool> = files.iter().map(|file| file.rejection_owner).collect();
    let program = analyse_store(
        &store,
        &omitted,
        &rejection_owners,
        diagnostics,
        tests,
        reports,
    );
    let checks = RejectionChecks {
        store,
        omitted,
        rejection_owners,
    };
    (program, checks)
}

/// The semantic passes take only builder output, including TST-13 omissions
/// and TST-20 file-owner flags.
fn analyse_store(
    store: &Arc<body::BodyStore>,
    omitted: &[&[Span]],
    rejection_owners: &[bool],
    diagnostics: &mut Diagnostics,
    tests: bool,
    reports: Option<&values::Reports>,
) -> Program {
    let mut program = assemble::assemble(store, rejection_owners, diagnostics);
    for module in &mut program.modules {
        declare::declare(module, store, omitted, diagnostics);
    }
    imports::resolve(&mut program, diagnostics);
    // ERR-16: each module's registry, once the modules it imports are known.
    error_codes::check(&mut program, diagnostics);
    let before_bodies = diagnostics.len();
    resolve::resolve(&mut program, store, diagnostics);
    let selected = body::select(&mut program);
    let store = &selected;
    forms::check(&program, store, diagnostics);
    phases::classify(&mut program, store);
    read::read(&mut program, diagnostics);
    // SVC-35: an adaptor's value parameters, typed by what it serves.
    services::settle(&mut program);
    phases::check(&program, store, diagnostics);
    let structs = declared::prepare_members(&mut program, diagnostics);
    // TYPE-18, GEN-13: resolve deferred declaration-level type arguments
    // after initial members are in place and before later checks use them.
    if values::resolve_declared_type_queries(&mut program, diagnostics) {
        declared::refresh_members(&mut program);
    }
    // SVC-35, TYPE-18: the constants a `serves` writes, once the types
    // their places and their queries have are known.
    values::settle_served_arguments(&mut program, diagnostics);
    declared::check(&mut program, &structs, diagnostics);
    signatures::check_defaults(&program, store, diagnostics);
    laws::check_requirements(&program, store, diagnostics);
    values::check_requirement_operands(&program, diagnostics);
    laws::check_properties(&program, store, diagnostics);
    signatures::check_shapes(&program, diagnostics, tests);
    values::check_candidate_contracts(&program, diagnostics, tests);
    signatures::check_parameters(&program, store, diagnostics);
    services::check(&program, store, diagnostics);
    documentation::check(&program, store, diagnostics);
    values::defer_pack_branch_reports(&mut program, diagnostics, before_bodies);
    let store_key_uses = values::check(&mut program, diagnostics, reports);
    key_types::check_instantiations(&program, values::branches_left_out, diagnostics);
    values::materialize_instantiations(&mut program, diagnostics);
    program.dispatch_tables = values::dispatch::check(&program, diagnostics);
    warnings::check(&program, store, diagnostics);
    // UNIT-13: asked of the typed program, where each call has the
    // definition it selected.
    cycles::check(&program, diagnostics);
    // SVC-13, SVC-40: asked of the typed program, where a branch and a
    // loop are what they compose.
    channel_sites::check(&program, diagnostics);
    // TIME-13: asked of the typed program, where each call has the
    // definition it selected and each place its type.
    pools::check(&program, diagnostics);
    // TIME-12: "a use of another type rejects where the two uses are in
    // one program", asked of every typed body of the program at once.
    store_keys::key_types(&program, store_key_uses, diagnostics);
    // GEN-2: the instances analysis made; the monomorphisation pass
    // makes the rest a target asks for ([`monomorphise`]).
    program.close_instances();
    // GEN-16i: asked of the typed program, where each body has said which
    // requirements state its uses.
    values::warn_unmatched(&program, diagnostics);
    key_types::warn_unstable_keys(&program, diagnostics);
    diagnostics.publish_warnings();
    if !tests {
        test_candidates::omit_test_artifacts(&mut program);
    }
    program
}
