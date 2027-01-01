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

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use hgl_diagnostics::nearest::Allowance;
use hgl_diagnostics::{Category, Diagnostics, Location, Severity};
use hgl_program::lookup::CoreScope;
use hgl_source::Span;

use crate::ParsedFile;
use crate::rejection_cases::{ModuleTests, ProgramKeys, Surviving};
use crate::{
    Program, assemble, body, channel_sites, cycles, declare, declared, documentation, error_codes,
    expected_calls, forms, imports, laws, near_names, open_calls, phases, pools, read, resolve,
    return_labels, selections, services, signatures, store_keys, test_candidates, trace_order,
    values, warnings,
};

/// What an analysis is made for: whose candidates it sees (TST-1), and
/// whether its warnings are wanted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    /// A production build: every error of the tests' view (TST-24), no
    /// warning of a tie with a test's candidate, and no test in the program.
    Production,
    /// The tests' view, all diagnostics.
    Tests,
    /// The tests' view, for its errors only: the search for ties, which
    /// can only warn (GEN-6h), is left out. The runner still reports the
    /// warnings of brackets (EXPR-9).
    TestErrors,
}

/// What a caller asks of an analysis.
#[derive(Clone, Copy)]
struct Asked<'a> {
    view: View,
    /// Where the calls that the bodies make are observed.
    reports: Option<&'a values::Reports>,
    /// For a rejection case, the surviving source beside it: a body that the
    /// case cannot change is left unread ([`Surviving::left_out`]).
    surviving: Option<&'a Surviving>,
    /// For the modules alone, where to put what their tests need.
    needed: Option<&'a RefCell<cycles::Needed>>,
    /// Beside `surviving`: a place in the one function or test whose body is
    /// not what it is there (CTRL-6).
    replaced: Option<Location>,
    /// What the search for near names may still cost, where this is one of
    /// several readings of a program.
    allowance: Option<&'a Allowance>,
}

impl From<View> for Asked<'_> {
    fn from(view: View) -> Self {
        Self {
            view,
            reports: None,
            surviving: None,
            needed: None,
            replaced: None,
            allowance: None,
        }
    }
}

/// The bundled core resolved alone, kept from one analysis to the next
/// (UNIT-11). Its owner decides how long: whoever analyses several programs
/// gives each analysis the same one.
///
/// The first analysis of a program with the unchanged bundle fills it. It
/// changes no result: a program that brings another core, or a part of it
/// changed, is analysed without it.
#[derive(Default)]
pub struct Kept {
    /// `None` inside: the bundle cannot be resolved alone, and that is not
    /// tried again.
    core: OnceLock<Option<ResolvedCore>>,
}

impl Kept {
    /// One that keeps nothing yet. It is `const`, so a static can hold one.
    pub const fn new() -> Self {
        Self {
            core: OnceLock::new(),
        }
    }
}

/// Analyses a program: every file of every module it is made of.
///
/// The files may be given in any order; the result does not depend on it
/// (UNIT-1). A file whose `module` line the parser could not read belongs
/// to no module and is left out; the parser has reported it.
///
/// It keeps nothing for a later analysis: see [`analyse_with`].
pub fn analyse(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    analyse_with(files, &Kept::new(), diagnostics)
}

/// [`analyse`], with the core that earlier analyses left in `kept`.
pub fn analyse_with(files: &[ParsedFile], kept: &Kept, diagnostics: &mut Diagnostics) -> Program {
    analyse_in(files, kept, diagnostics, View::Tests.into()).0
}

/// Analyse the same program as [`analyse`], retaining GEN-5 decisions
/// in source order. Compiler-supplied files and generic bodies are omitted.
pub fn analyse_with_selections(
    files: &[ParsedFile],
    kept: &Kept,
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<selections::Call>) {
    analyse_reported(files, kept, diagnostics, values::Reports::default())
}

/// Analyse the same program as [`analyse`], and give the operator calls
/// of its bodies that another program could redirect (CORE-11), in source
/// order: see [`open_calls`]. The calls of compiler-supplied files are left
/// out. Every body is asked, a generic one too.
pub fn analyse_open_calls(
    files: &[ParsedFile],
    kept: &Kept,
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<open_calls::OpenCall>) {
    let (program, calls) = analyse_every_call(files, kept, diagnostics);
    let calls = open_calls::open_calls(&program, calls);
    (program, calls)
}

/// Every operator call [`analyse_open_calls`] judges, the closed ones too:
/// what a test holds the typed bodies against.
#[doc(hidden)]
pub fn analyse_every_call(
    files: &[ParsedFile],
    kept: &Kept,
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<selections::Call>) {
    analyse_reported(files, kept, diagnostics, values::Reports::of_every_call())
}

/// The program, and the calls `reports` observes in the files the compiler
/// did not supply.
fn analyse_reported(
    files: &[ParsedFile],
    kept: &Kept,
    diagnostics: &mut Diagnostics,
    reports: values::Reports,
) -> (Program, Vec<selections::Call>) {
    let asked = Asked {
        reports: Some(&reports),
        ..View::Tests.into()
    };
    let (mut program, _) = analyse_in(files, kept, diagnostics, asked);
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
pub fn analyse_production(
    files: &[ParsedFile],
    kept: &Kept,
    diagnostics: &mut Diagnostics,
) -> Program {
    analyse_in(files, kept, diagnostics, View::Production.into()).0
}

/// Analyse the surviving source and retain the unbound bodies for TST-13.
/// A whole-file case (TST-18) still needs a fresh build with that file present:
/// [`RejectionChecks::check_file_errors`].
pub fn analyse_for_rejections<'a>(
    files: &'a [ParsedFile],
    kept: &'a Kept,
    diagnostics: &mut Diagnostics,
) -> (Program, RejectionChecks<'a>) {
    analyse_in(files, kept, diagnostics, View::Tests.into())
}

/// The original builder output, before name resolution and GEN-14 choices.
/// Each TST-13 case starts here, never from another case's typed program.
pub struct RejectionChecks<'a> {
    store: Arc<body::BodyStore>,
    /// For a case that is a whole file, whose program is analysed afresh.
    kept: &'a Kept,
    core: Option<&'a ResolvedCore>,
    omitted: Vec<&'a [Span]>,
    rejection_owners: Vec<bool>,
    surviving: Surviving,
}

impl RejectionChecks<'_> {
    /// Check one omitted declaration, import or test alongside the surviving
    /// source (TST-13). The location must name an entry in `ParsedFile::omit`.
    /// Reports all diagnostics of a fresh analysis, in its order.
    pub fn check(&self, owner: Location, diagnostics: &mut Diagnostics) {
        self.check_in(View::Tests.into(), owner, diagnostics);
    }

    /// The errors of [`RejectionChecks::check`], the same ones in the same
    /// order: a case is judged by its errors (TST-13). The surviving bodies
    /// that the item cannot change are left unread, so a case costs about
    /// what its item does. The warnings that come with the errors are not all
    /// there. Gives whether the case was read whole in the end.
    pub fn check_errors(&self, owner: Location, diagnostics: &mut Diagnostics) -> bool {
        self.errors_in(View::TestErrors.into(), diagnostics, |asked, found| {
            self.check_in(asked, owner, found)
        })
    }

    /// The errors of [`analyse`] for a rejection case that is a whole file
    /// (TST-18), as [`RejectionChecks::check_errors`] gives an item's. `files`
    /// are the surviving source with that file put back.
    pub fn check_file_errors(&self, files: &[ParsedFile], diagnostics: &mut Diagnostics) -> bool {
        self.errors_in(View::TestErrors.into(), diagnostics, |asked, found| {
            let (program, checks) = analyse_in(files, self.kept, found, asked);
            (program, checks.surviving.into_program_keys())
        })
    }

    /// Runs the check of a case with the bodies it cannot change left unread,
    /// and once more with all of them where a store key it uses may have
    /// another type in one of those (TIME-12). `whole` asks for that second
    /// check. Gives whether all were read.
    fn errors_in(
        &self,
        whole: Asked<'_>,
        diagnostics: &mut Diagnostics,
        check: impl Fn(Asked<'_>, &mut Diagnostics) -> (Program, ProgramKeys),
    ) -> bool {
        let asked = Asked {
            surviving: Some(&self.surviving),
            ..whole
        };
        let mut found = diagnostics.clone();
        let (program, keys) = check(asked, &mut found);
        let mut views = std::iter::once(&program).chain(&program.application_views);
        let all_read = views.all(|view| view.left_out.is_empty());
        if all_read || self.surviving.agrees(&keys) {
            *diagnostics = found;
            return all_read;
        }
        check(whole, diagnostics);
        true
    }

    fn check_in(
        &self,
        asked: Asked<'_>,
        owner: Location,
        diagnostics: &mut Diagnostics,
    ) -> (Program, ProgramKeys) {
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
            self.core.filter(|_| owner.file.supplied_index().is_none()),
            diagnostics,
            asked,
        )
    }
}

/// CTRL-6: `return case default:` takes the value, and is warned of where the
/// program would be accepted too with the `return` ended before the name.
/// Each is judged alone, by the errors of that whole program. Its function is
/// then to the rest what the item of a rejection case is, so the bodies it
/// cannot change are left unread ([`RejectionChecks::errors_in`]).
fn warn_return_labels(
    files: &[ParsedFile],
    program: &Program,
    checks: &RejectionChecks<'_>,
    view: View,
    diagnostics: &mut Diagnostics,
) {
    // A program with an error is accepted in neither reading.
    if view == View::TestErrors || diagnostics.has_errors() {
        return;
    }
    let errors_only = match view {
        View::Production => View::Production,
        View::Tests | View::TestErrors => View::TestErrors,
    };
    return_labels::warn(program, diagnostics, |name| {
        let store = Arc::new(checks.store.with_return_ended(files, name));
        let asked = Asked {
            replaced: Some(name),
            ..errors_only.into()
        };
        let mut found = Diagnostics::new();
        checks.errors_in(asked, &mut found, |asked, found| {
            analyse_store(
                &store,
                &checks.omitted,
                &checks.rejection_owners,
                checks.core,
                found,
                asked,
            )
        });
        !found.has_errors()
    });
}

fn analyse_in<'a>(
    files: &'a [ParsedFile],
    kept: &'a Kept,
    diagnostics: &mut Diagnostics,
    asked: Asked<'_>,
) -> (Program, RejectionChecks<'a>) {
    let given = files;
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
    let count = crate::CORE_FILES.len();
    let core = files.get(..count).and_then(|prefix| {
        if !prefix
            .iter()
            .enumerate()
            .all(|(i, file)| file.shares_core_at(i))
            || files[count..]
                .iter()
                .any(|file| file.file.supplied_index().is_some())
        {
            return None;
        }
        kept.core
            .get_or_init(|| ResolvedCore::build(&body::build(prefix), &omitted[..count]))
            .as_ref()
            .filter(|core| core.matches(&store))
    });
    let (program, keys) = analyse_store(
        &store,
        &omitted,
        &rejection_owners,
        core,
        diagnostics,
        asked,
    );
    let surviving = Surviving::of(&program, keys, !diagnostics.has_errors());
    let checks = RejectionChecks {
        store,
        kept,
        core,
        omitted,
        rejection_owners,
        surviving,
    };
    warn_return_labels(given, &program, &checks, asked.view, diagnostics);
    (program, checks)
}

/// UNIT-11: only the silent, import-free prefix can be resolved alone.
/// The selected owners are separate from the unbound TST-13 store.
struct ResolvedCore {
    scope: CoreScope,
    ties: values::CoreTies,
    selected: Arc<body::BodyStore>,
}

impl ResolvedCore {
    fn build(store: &Arc<body::BodyStore>, omitted: &[&[Span]]) -> Option<Self> {
        let mut diagnostics = Diagnostics::new();
        let (mut program, _) = resolve_store(store, omitted, &[], None, &mut diagnostics);
        diagnostics.publish_warnings();
        if !diagnostics.is_empty() || program.modules.len() != 1 || program.core() != Some(0) {
            return None;
        }
        let module = &program.modules[0];
        if module.files.len() != store.files.len() {
            return None;
        }
        let ties = values::CoreTies::build(&program);
        Some(Self {
            scope: CoreScope::freeze(program.modules.pop()?)?,
            ties,
            selected: program.body_tree,
        })
    }

    // Each CoreInput owns a distinct source Arc. Even another parse of
    // identical text can have different omissions or GEN-14 alternatives.
    fn matches(&self, store: &body::BodyStore) -> bool {
        self.selected
            .files
            .iter()
            .zip(&store.files)
            .all(|(base, current)| Arc::ptr_eq(&base.source, &current.source))
    }

    // TST-18/20: never install the scope into a merged module or either
    // of two colliding modules, including a restored application.
    fn position(&self, program: &Program) -> Option<usize> {
        let index = program.core()?;
        let module = &program.modules[index];
        (!module.application
            && module.files.len() == self.selected.files.len()
            && module
                .files
                .iter()
                .all(|file| file.header < self.selected.files.len())
            && program
                .modules
                .iter()
                .filter(|m| m.path == Program::CORE)
                .count()
                == 1)
            .then_some(index)
    }
}

/// Run the same passes for the isolated bundle and a complete program.
/// The import graph and ERR-16 registries always see the entire input.
fn resolve_store(
    store: &Arc<body::BodyStore>,
    omitted: &[&[Span]],
    rejection_owners: &[bool],
    core: Option<&ResolvedCore>,
    diagnostics: &mut Diagnostics,
) -> (Program, usize) {
    let mut program = assemble::assemble(store, rejection_owners, diagnostics);
    program.comparisons.compare = Some(values::part_equalities::compare_constants);
    let installed = core.and_then(|core| core.position(&program).map(|index| (index, core)));
    let resolved = installed.map(|(index, _)| index);
    for (index, module) in program.modules.iter_mut().enumerate() {
        if let Some((_, core)) = installed.filter(|(i, _)| *i == index) {
            core.scope.install(module, index);
        } else {
            declare::declare(module, store, omitted, diagnostics);
        }
    }
    let graph = imports::resolve_except(&mut program, diagnostics, resolved);
    error_codes::check(&mut program, &graph, diagnostics);
    let before_bodies = diagnostics.len();
    resolve::resolve_except(&mut program, store, diagnostics, resolved);
    let prefix = installed.map_or(&[][..], |(_, core)| core.selected.owners.as_slice());
    let selected = body::select_after(&mut program, prefix);
    for (index, module) in program.modules.iter_mut().enumerate() {
        if Some(index) != resolved {
            forms::check(module, &selected, diagnostics);
            phases::classify(module, &selected);
        }
    }
    (program, before_bodies)
}

/// TYPE-12, TYPE-14: whether `Typer::ordinary_local` reports the whole
/// annotation containing `input` when it checks the body.
fn reported_by_its_local(program: &Program, input: &read::OrdinaryInput) -> bool {
    use body::terms::Term;

    if input.rule != "TYPE-14" {
        return false;
    }
    let store = &program.body_tree;
    let body = store.owner(input.owner);
    let mut inner = store.annotation_key(input.owner, input.used).term();
    let mut around = body.parents.ancestors(inner);
    let binder = loop {
        let Some(parent) = around.next() else {
            return false;
        };
        if let Term::Bind { binder } = body.term(parent.term) {
            break binder;
        }
        inner = parent.term;
    };
    // The initializer's own types are no part of the annotation.
    let Some(annotation) = binder.annotation.filter(|written| written.term == inner) else {
        return false;
    };
    let kept = matches!(binder.policy, body::Policy::State | body::Policy::Cache);
    (kept || phases::holds_a_value(program, input.owner, around))
        && program
            .written_of(input.owner, annotation)
            .is_some_and(|written| {
                !matches!(values::struct_with_a_window(program, &written.ty), Ok(None))
            })
}

/// Checks ordinary positions once inherited fields and declaration-level
/// type queries have been resolved (TYPE-12).
fn check_ordinary_inputs(
    program: &Program,
    inputs: Vec<read::OrdinaryInput>,
    diagnostics: &mut Diagnostics,
) {
    let store = &program.body_tree;
    let mut enclosing_invalid_nullable = HashSet::new();
    let mut reported = HashSet::new();
    // The reader queues named types after reading their arguments, so a
    // malformed nullable argument is reported before its enclosing type.
    for input in inputs {
        let key = store.annotation_key(input.owner, input.used);
        if enclosing_invalid_nullable.contains(&key) {
            continue;
        }
        let ty = program
            .written_of(input.owner, input.used)
            .map_or(&input.ty, |written| &written.ty);
        let invalid = if values::connection_in_ordinary(program, ty) {
            true
        } else {
            match values::written_struct_with_a_window(program, ty) {
                Ok(window) => window.is_some(),
                Err(_) => {
                    if !reported_by_its_local(program, &input)
                        && reported.insert((input.at, "GEN-13"))
                    {
                        diagnostics.emit(crate::key_types::storage_limit(input.at));
                    }
                    continue;
                }
            }
        };
        if invalid
            && !reported_by_its_local(program, &input)
            && reported.insert((input.at, input.rule))
        {
            if input.rule == "TYPE-14" {
                let body = store.owner(input.owner);
                for parent in body.parents.ancestors(key.term()) {
                    let parent = body::TermKey::new(input.owner, parent.term);
                    if !enclosing_invalid_nullable.insert(parent) {
                        break;
                    }
                }
            }
            diagnostics.emit(crate::error(
                Category::Type,
                crate::codes::TYPE_NOT_ORDINARY,
                input.at,
                format!(
                    "`{ty}` is not an ordinary value type, and {} is one",
                    input.what
                ),
                input.rule,
            ));
        }
    }
}

/// Read declarations up to the point where GEN-6 can judge a call.
fn prepare_signatures(program: &mut Program, diagnostics: &mut Diagnostics) {
    let selected = program.body_tree.clone();
    let store = &selected;
    let indexed = read::index(program, diagnostics);
    let ordinary_inputs = read::complete(program, &indexed, diagnostics);
    // SVC-35: an adaptor's value parameters, typed by what it serves.
    services::settle(program);
    phases::check(program, store, diagnostics);
    let structs = declared::prepare_members(program, diagnostics);
    // TYPE-18, GEN-13: resolve deferred declaration-level type arguments
    // after initial members are in place and before later checks use them.
    let resolved = values::resolve_declared_type_queries(program, diagnostics);
    // UNIT-13: a struct constant named in a type is its fields, as at a call.
    if read::normalize_struct_arguments(program) || resolved {
        declared::refresh_members(program);
    }
    // OPS-2, UNIT-13: a type whose argument compares two struct constants.
    if values::settle_declared_comparisons(program) {
        declared::refresh_members(program);
    }
    // SVC-35, TYPE-18: the constants a `serves` writes, once the types
    // their places and their queries have are known.
    values::settle_served_arguments(program, diagnostics);
    declared::check(program, &structs, diagnostics);
    check_ordinary_inputs(program, ordinary_inputs, diagnostics);
    values::check_omission_limits(program, diagnostics);
    signatures::check_defaults(program, store, diagnostics);
    laws::check_requirements(program, store, diagnostics);
    values::check_requirement_operands(program, diagnostics);
    laws::check_properties(program, store, diagnostics);
    signatures::check_shapes(program, diagnostics);
    signatures::check_parameters(program, store, values::native_relation, diagnostics);
    // GEN-3: once the types and constants in the clauses are settled.
    let requires = signatures::read_requires(program);
    program.keep_requires(requires);
}

/// The semantic passes take only builder output, including TST-13 omissions
/// and TST-20 file-owner flags. Gives the types of each store key too (TIME-12).
fn analyse_store(
    store: &Arc<body::BodyStore>,
    omitted: &[&[Span]],
    rejection_owners: &[bool],
    core: Option<&ResolvedCore>,
    diagnostics: &mut Diagnostics,
    asked: Asked<'_>,
) -> (Program, ProgramKeys) {
    let unbound = store;
    let own_allowance = Allowance::default();
    let view = asked.view;
    let tests = view != View::Production;
    let (mut program, before_bodies) =
        resolve_store(store, omitted, rejection_owners, core, diagnostics);
    let selected = program.body_tree.clone();
    let store = &selected;
    prepare_signatures(&mut program, diagnostics);
    if let Some(surviving) = asked.surviving {
        program.left_out = surviving.left_out(&program, asked.replaced);
    }
    values::check_candidate_contracts(&program, diagnostics);
    if view != View::TestErrors {
        // UNIT-11: core alone, merged modules and restored collisions get
        // the full search.
        let ties = core
            .filter(|_| program.modules.len() > 1)
            .filter(|core| core.position(&program).is_some())
            .map(|core| &core.ties);
        values::warn_ties(&program, diagnostics, tests, ties);
    }
    services::check(&program, store, diagnostics);
    documentation::check(&program, store, diagnostics);
    values::defer_pack_branch_reports(&mut program, diagnostics, before_bodies);
    let headers = values::check(&mut program, diagnostics, asked.reports);
    let (mut store_key_uses, separate) = values::instance_checks::check(&mut program, diagnostics);
    let requests = values::materialize_instantiations(&mut program, diagnostics);
    values::instance_checks::check_requests(&program, requests, &mut store_key_uses, diagnostics);
    program.dispatch_tables = values::dispatch::check(&program, diagnostics);
    warnings::check(&program, store, diagnostics);
    // UNIT-13: asked of the typed program, where each call has the
    // definition it selected.
    cycles::check(&program, &headers, diagnostics);
    if let Some(needed) = asked.needed {
        needed.replace(cycles::Needed::of(&program, &headers));
    }
    // SVC-13, SVC-40: asked of the typed program, where a branch and a
    // loop are what they compose.
    channel_sites::check(&program, diagnostics);
    // TIME-13: asked of the typed program, where each call has the
    // definition it selected and each place its type.
    pools::check(&program, diagnostics);
    trace_order::check(&program, diagnostics);
    // TIME-12: "a use of another type rejects where the two uses are in
    // one program", asked of every typed body of the program at once.
    let types = store_keys::key_types(&program, store_key_uses, diagnostics);
    let mut keys = vec![(None, types)];
    // FN-20: asked of the typed program, where each call has the
    // definition it selected and each `expect` line is read.
    expected_calls::check(&program, diagnostics);
    // UNIT-14: the modules' tests see no application's candidate, and a
    // module's constant is read once, in the ordinary view. A production
    // build judges them too (TST-1).
    let module_tests = ModuleTests::of(&program);
    let alone = (module_tests.as_ref())
        .is_some_and(|tests| values::unlike_released(&program, &tests.reached));
    // GEN-2: the instances analysis made; the monomorphisation pass
    // makes the rest a target asks for ([`monomorphise`]).
    program.close_instances();
    // GEN-16i: asked of the typed program, where each body has said which
    // requirements state its uses.
    values::warn_unmatched(&program, diagnostics);
    crate::key_types::warn_unstable_keys(&program, diagnostics);
    diagnostics.publish_warnings();
    // Every report of this analysis is made. The names are looked for in the
    // store they were resolved in, before the test declarations go. Of a program
    // only supposed (CTRL-6) nobody reads the reports.
    if separate || alone {
        // Independent readings replace these below.
        diagnostics.truncate(before_bodies);
    }
    let allowance = asked.allowance.unwrap_or(&own_allowance);
    if asked.replaced.is_none() {
        near_names::suggest(&program, unbound, allowance, diagnostics);
    }
    if !tests {
        test_candidates::omit_test_artifacts(&mut program);
    }
    if separate || alone {
        // UNIT-14, GEN-5: retain common assembly and import reports, including
        // collisions between applications. A size, generic argument or label
        // may already have been judged against the first application's value.
        // Those reports are gone: the ones from independent readings follow.
        let apart = Apart {
            unbound,
            asked: Asked {
                reports: None,
                needed: None,
                allowance: Some(allowance),
                ..asked
            },
            analyse: &|single, asked, local| {
                let store = Arc::new(single);
                analyse_store(&store, omitted, rejection_owners, core, local, asked)
            },
        };
        keys = apart.read(&mut program, module_tests.as_ref(), alone, diagnostics);
        if !tests {
            // A production build writes no test, and has views of its own
            // only where its applications need them.
            if alone {
                program.application_views.remove(0);
            }
            if !separate {
                program.application_views.clear();
            }
        }
    }
    (program, keys)
}

/// Analyses the program of a store, for what is asked of it.
type Analyse<'a> =
    dyn Fn(body::BodyStore, Asked<'_>, &mut Diagnostics) -> (Program, ProgramKeys) + 'a;

/// UNIT-14: the readings of a program for each of its applications, and for
/// its modules alone.
struct Apart<'a> {
    unbound: &'a body::BodyStore,
    /// What is asked of each reading.
    asked: Asked<'a>,
    analyse: &'a Analyse<'a>,
}

impl Apart<'_> {
    /// Reads `program` once for each application, and first for the modules
    /// alone where `alone` says that their tests need it. The tests are read
    /// once: there, or else with the first application. Gives the store keys of
    /// each reading, in the order of the views.
    fn read(
        &self,
        program: &mut Program,
        tests: Option<&ModuleTests>,
        alone: bool,
        diagnostics: &mut Diagnostics,
    ) -> ProgramKeys {
        let mut keys = ProgramKeys::new();
        let applications: Vec<_> = (program.modules.iter())
            .filter(|unit| unit.application)
            .map(|unit| (unit.files[0].header, unit.files[0].file))
            .collect();
        for (index, &(header, file)) in applications.iter().enumerate() {
            let mut single = self.unbound.clone();
            single.keep_application(Some(header));
            if alone || index > 0 {
                for owner in tests.into_iter().flat_map(ModuleTests::owners) {
                    single.omit(owner);
                }
            }
            let mut local = Diagnostics::new();
            let (typed, its_keys) = (self.analyse)(single, self.asked, &mut local);
            keys.extend(its_keys.into_iter().map(|(_, types)| (Some(file), types)));
            diagnostics.extend(local.as_slice().iter().cloned());
            program.application_views.push(typed);
        }
        if let Some(tests) = tests {
            if alone {
                let (typed, mut first) = self.modules_alone(tests, diagnostics);
                first.append(&mut keys);
                keys = first;
                // First, as the modules' tests are taken from the first view.
                program.application_views.insert(0, typed);
            }
            // TIME-12: the tests are in the first reading alone.
            if let Some(((_, first), others)) = keys.split_first_mut() {
                let is_test = |at| tests.are_at(at);
                for (_, read) in others {
                    read.check_tests(first, &is_test, program, diagnostics);
                }
            }
        }
        keys
    }

    /// The program of the modules with no application, which `tests`, the
    /// modules' own, are run in. Reports what is in error in what those need.
    ///
    /// A module can leave an operator for each application to implement.
    /// Without one, a declaration that calls it is in error. That is no error
    /// of a program whose tests do not evaluate the call
    /// ([`cycles::Needed`]), so the declaration is left out here.
    ///
    /// Where a body is replaced (CTRL-6), a surviving test can call it. What
    /// that test needs is in its own body, so every body is read here then.
    fn modules_alone(
        &self,
        tests: &ModuleTests,
        diagnostics: &mut Diagnostics,
    ) -> (Program, ProgramKeys) {
        let mut modules = self.unbound.clone();
        modules.keep_application(None);
        let mut left_out = HashSet::new();
        loop {
            let mut local = Diagnostics::new();
            let needed = RefCell::default();
            let asked = Asked {
                needed: Some(&needed),
                surviving: (self.asked.surviving).filter(|_| self.asked.replaced.is_none()),
                ..self.asked
            };
            let (mut typed, keys) = (self.analyse)(modules.clone(), asked, &mut local);
            let needed = needed.into_inner();
            let errors = || {
                let all = local.as_slice().iter();
                all.filter(|report| report.severity == Severity::Error)
            };
            // What the tests select is told with every candidate in place.
            if !errors().any(|report| tests.holds(report, &needed)) {
                let more: Vec<_> = errors()
                    .flat_map(|report| tests.unneeded(report, &needed))
                    .filter(|&owner| left_out.insert(owner))
                    .collect();
                if !more.is_empty() {
                    for owner in more {
                        modules.omit(owner);
                    }
                    continue;
                }
            }
            for report in local.as_slice() {
                if report.severity != Severity::Error {
                    diagnostics.emit(report.clone());
                } else if !values::told(report, diagnostics)
                    // An import of what is left out names nothing here.
                    && (tests.holds(report, &needed)
                        || left_out.is_empty() && tests.in_no_declaration(report))
                {
                    let note = "with the candidates of the modules alone, which their tests see";
                    diagnostics.emit(report.clone().with_note(note));
                }
            }
            // A value in error that no test evaluates is none to a target.
            let in_error = |value: Location| {
                needed.in_unread_value(value)
                    && errors().any(|report| {
                        let at = report.primary;
                        value.file == at.file
                            && value.span.start <= at.span.start
                            && at.span.end <= value.span.end
                    })
            };
            for module in &mut typed.modules {
                let defaults = module.defaults.iter_mut().flatten();
                for value in module.constants.iter_mut().chain(defaults) {
                    value.take_if(|value| in_error(value.value.at));
                }
            }
            return (typed, keys);
        }
    }
}

/// GEN-6h, UNIT-11: the fast path relies on this exact embedded bundle.
/// Use the ordinary signature passes and search every eligible pair.
#[test]
fn embedded_core_has_no_ties() {
    use hgl_driver::source::CoreBase;

    let mut sources = hgl_source::SourceMap::new();
    let files = CoreBase::shared().unwrap().attach(&mut sources);
    assert_eq!(files.len(), crate::CORE_FILES.len());
    assert!(files.iter().enumerate().all(|(i, f)| f.shares_core_at(i)));
    let store = body::build(&files);
    let omitted: Vec<_> = files.iter().map(|file| file.omit.as_slice()).collect();
    let mut diagnostics = Diagnostics::new();
    let (mut program, _) = resolve_store(&store, &omitted, &[], None, &mut diagnostics);
    assert_eq!(program.modules.len(), 1);
    assert_eq!(program.core(), Some(0));
    let dependencies = values::CoreTies::build(&program);
    prepare_signatures(&mut program, &mut diagnostics);
    dependencies.assert_no_ties(&program, &diagnostics);
}

/// GEN-6h, UNIT-11: an unrelated enum cannot extend the written sets
/// in the public requirements of schedule or convert.
#[test]
fn unrelated_enum_preserves_core_set_bounds() {
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    let text = b"module m\nenum Side { buy, sell }\n";
    let inputs = ProgramSources {
        files: vec![("m.hgl".into(), text.to_vec())],
        trees: Default::default(),
    };
    let files = parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared)
        .unwrap()
        .files;
    values::take_core_searches();
    let mut diagnostics = Diagnostics::new();
    analyse(&files, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    let searched = values::take_core_searches();
    assert!(!searched.iter().any(|name| name == "schedule"));
    assert!(!searched.iter().any(|name| name == "convert"));
}

/// UNIT-11, TST-13: exercise the kept core itself. Output equality
/// alone would also pass if every check took the fallback.
#[test]
fn resolved_core_requires_all_unchanged_inputs() {
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    let inputs = ProgramSources {
        files: vec![("m.hgl".into(), b"module m\nfn one() -> i64 => 1\n".to_vec())],
        trees: Default::default(),
    };
    let mut files =
        parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared)
            .unwrap()
            .files;
    let kept = Kept::new();
    values::take_core_searches();
    let (mut first, checks) = analyse_for_rejections(&files, &kept, &mut Diagnostics::new());
    assert!(values::take_core_searches().is_empty());
    let frozen = checks.core.expect("silent core resolved in isolation");
    let index = frozen.position(&first).unwrap();
    first.modules[index].scope.clear();
    drop(first);
    drop(checks);

    let (second, checks) = analyse_for_rejections(&files, &kept, &mut Diagnostics::new());
    assert_eq!(values::take_core_searches().len(), 0);
    assert!(std::ptr::eq(frozen, checks.core.unwrap()));
    assert!(!second.modules[index].scope.is_empty());
    // Another owner's core is its own: nothing is kept beside the value.
    let other = Kept::new();
    let (_, apart) = analyse_for_rejections(&files, &other, &mut Diagnostics::new());
    assert!(!std::ptr::eq(frozen, apart.core.unwrap()));
    drop(apart);
    values::take_core_searches();
    // The same semantic passes against the same unbound store, with just
    // scope reuse disabled, search Core again and find the same scope.
    let (fresh, _) = analyse_store(
        &checks.store,
        &checks.omitted,
        &checks.rejection_owners,
        None,
        &mut Diagnostics::new(),
        View::Tests.into(),
    );
    let searched = values::take_core_searches();
    assert!(searched.iter().any(|name| name == "schedule"));
    assert!(searched.iter().any(|name| name == "convert"));
    assert_eq!(second.modules[index].scope, fresh.modules[index].scope);
    drop(second);
    drop(fresh);
    drop(checks);

    // A changed omission on just one part invalidates the whole scope.
    files[1].omit.push(Span::empty(0));
    let (_, checks) = analyse_for_rejections(&files, &kept, &mut Diagnostics::new());
    assert!(checks.core.is_none());
}

/// GEN-6h, GEN-16, TST-1: an enum and a test candidate each enable a
/// different warning. A direct extension creates another tie (UNIT-11).
#[test]
fn core_ties_follow_witnesses_and_requirements() {
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    let core = b"module core\n\
        export operator helper<T>(value: T) -> i64\n\
        export operator choose<A, B>(a: A, b: B) -> i64\n\
        impl const fn choose<T>(a: i64, b: T) -> i64 requires helper(T) -> i64 => 1\n\
        impl const fn choose<T>(a: T, b: i64) -> i64 requires helper(T) -> i64 => 2\n\
        export operator pick<T>(x: i64) -> i64 requires T in enum\n\
        impl const fn pick(x: i64) -> i64 => 0\n\
        impl const fn pick(x: i64) -> i64 => 1\n\
        export operator narrow<A, B>(a: A, b: B) -> i64\n\
        impl const fn narrow<B>(a: i64, b: B) -> i64 => 1\n\
        export operator amb<A, B>(a: A, b: B) -> i64\n\
        impl const fn amb<B>(a: i64, b: B) -> i64 => 1\n\
        impl const fn amb<B>(a: str, b: B) -> i64 => 2\n";
    let user = b"module aaa\n\
        impl const fn narrow<A>(a: A, b: i64) -> i64 => 3\n\
        enum Side { buy, sell }\n\
        test local {\n\
        impl const fn helper(value: i64) -> i64 => value\n\
        assert true\n}\n";
    let unrelated = b"module bbb\n\
        operator other<T>(value: T) -> i64\n\
        test separate {\n\
        impl const fn other(value: i64) -> i64 => value\n\
        assert true\n}\n";
    let inputs = ProgramSources {
        files: vec![
            ("core.hgl".into(), core.to_vec()),
            ("aaa.hgl".into(), user.to_vec()),
            ("bbb.hgl".into(), unrelated.to_vec()),
        ],
        trees: Default::default(),
    };
    let files = parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared)
        .unwrap()
        .files;
    let frozen = ResolvedCore::build(&body::build(&files[..1]), &[&[]]).unwrap();
    let store = body::build(&files);
    let check = |cache| {
        let mut diagnostics = Diagnostics::new();
        values::take_core_searches();
        analyse_store(
            &store,
            &[&[], &[], &[]],
            &[false, false, false],
            cache,
            &mut diagnostics,
            View::Tests.into(),
        );
        (diagnostics, values::take_core_searches())
    };
    let (fresh, full) = check(None);
    let (cached, searched) = check(Some(&frozen));
    assert_eq!(cached.as_slice(), fresh.as_slice());
    let tie = hgl_diagnostics::Code::Catalogued(crate::codes::OPERATOR_CANDIDATES_TIE);
    assert_eq!(
        cached.as_slice().iter().filter(|d| d.code == tie).count(),
        6
    );
    assert!(full.iter().any(|name| name == "amb"));
    assert!(!searched.iter().any(|name| name == "amb"));
    // Only aaa's test supplies helper. Both other views reuse core.
    assert_eq!(full.iter().filter(|name| *name == "choose").count(), 3);
    let choices = searched.iter().filter(|name| *name == "choose").count();
    assert_eq!(choices, 1);
    assert!(searched.iter().any(|name| name == "pick"));
    assert!(searched.iter().any(|name| name == "narrow"));
}
