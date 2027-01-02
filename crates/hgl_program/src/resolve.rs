//! Resolves the names used inside declarations (UNIT-10).
//!
//! > A name resolves to the nearest binding in scope for it: an earlier local
//! > or iteration binding of an enclosing block; a parameter of an
//! > enclosing function; a generic parameter of an enclosing declaration;
//! > a module declaration; a selective import; or the prelude.
//!
//! This pass walks every signature, body, type and constraint. Where a
//! name is bound (a `let`, a parameter) it adds the name to the scope,
//! and rejects it when an enclosing lexical scope already binds it (UNIT-12).
//! A use starts its lookup at the innermost scope and records what it finds.
//!
//! Scopes nest as the source does. A *frame* holds the bindings of one
//! level: a declaration (its generic parameters and parameters), a block,
//! the pattern of a `for`, an anonymous function. The frames in use form
//! a stack; a lookup reads it from the top.
//!
//! What a name *is* does not matter here: a type, a function and a local
//! are found the same way. Whether the thing found fits where it is used
//! is for the passes that know types.
//!
//! It reads the body store (`crate::body`, #1254): each owner's
//! descriptor and roots, its core terms in written order, and the origins
//! of those terms where a rule depends on how a name was written. It
//! publishes names and decisions in resolution order for output. Readers
//! look up bindings and decisions by owner and term (UNIT-10, GEN-14).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::nearest::{Allowance, nearest};
use hgl_diagnostics::{Among, Category, Diagnostics, Location};
use hgl_source::{FileId, Span};

use crate::RUN_CONFIG;
use crate::body::origin::Origin;
use crate::body::terms::{
    Binder, CollectionMode, CoreName, Head, Input, IterationKind, Match, NameKey, Operand, Passing,
    Policy, Predicate, Primitive, Role as InputRole, StaticChoice, TypeConstructor,
};
use crate::body::walk::{self, own};
use crate::body::{
    BodyStore, OriginId, OwnerBody, OwnerId, OwnerRole, Site, Slot, Term, TermId, TermKey,
    TokenSite, Use, WrittenForm,
};
use crate::hir::{self, Callee, EndpointOperation, ExprKind};
use crate::limits::grow_stack;
use crate::program::{
    Binding, Decision, DeclarationKind, HiddenDeclaration, ImportKind, Injectable, InterfaceKind,
    LocalKind, Module, NameUse, PreludeName, Program, WarningRead,
};
use crate::struct_lines::{StructId, StructLines, Written};
use crate::{
    BUFFER_POOL, Detail, FIELD_TYPES, INJECTABLES, RESULT_FORMS, Scalar, Type, codes, error,
    warning,
};

/// Resolves the names of every module, filling in [`Module::uses`],
/// [`Module::decisions`] and their forms by term, and adding to
/// [`Module::prelude_names`].
pub fn resolve(program: &mut Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    resolve_except(program, store, diagnostics, None);
}

/// Resolve all modules except the one with an installed core scope.
pub fn resolve_except(
    program: &mut Program,
    store: &BodyStore,
    diagnostics: &mut Diagnostics,
    resolved: Option<usize>,
) {
    for index in 0..program.modules.len() {
        if Some(index) == resolved {
            continue;
        }
        // A module is made from at least one file.
        let Some(first) = program.modules[index].files.first() else {
            continue;
        };
        // The resolver reads the whole program and so cannot change it.
        // What it finds is taken out when it is done, and written back.
        let mut resolver = Resolver::new(program, store, (index, first.file), diagnostics);
        resolver.module();
        let Resolver {
            mut uses,
            prelude,
            decisions,
            bindings,
            pack_key_loops,
            decided,
            hidden_callables,
            hidden_callable_sites,
            hidden_declarations,
            contextual_type_reports,
            default_type_reports,
            ..
        } = resolver;

        let module = &mut program.modules[index];
        // File order, then source order.
        let position: HashMap<FileId, usize> = module
            .files
            .iter()
            .enumerate()
            .map(|(position, file)| (file.file, position))
            .collect();
        uses.sort_by_key(|(_, used)| (position[&used.at.file], used.at.span.start));
        let (references, records) = uses.into_iter().unzip();
        module.references = references;
        module.uses = records;
        module.decisions = decisions;
        module.bindings = bindings;
        module.pack_key_loops = pack_key_loops;
        module.decided = decided;
        module.hidden_callables = crate::lookup::index_hidden_callables(hidden_callables);
        module.hidden_callable_sites = hidden_callable_sites;
        module.hidden_declarations = hidden_declarations;
        module.contextual_type_reports = contextual_type_reports;
        module.default_type_reports = default_type_reports;
        for name in prelude {
            if !module
                .prelude_names
                .iter()
                .any(|known| known.name == name.name)
            {
                module.prelude_names.push(name);
            }
        }
    }
}

impl Program {
    /// ERR-10: true where the function or test around `at` acknowledges the
    /// warning `code` with `@suppress_warning("code")`.
    pub fn acknowledges_warning_at(&self, at: Location, code: &str) -> bool {
        let holds = |span| holds(span, at.span);
        self.modules.iter().any(|module| {
            let in_file = |file: usize| module.files[file].file == at.file;
            let functions = module
                .declarations
                .iter()
                .filter(|declared| in_file(declared.file) && holds(declared.span))
                .filter_map(|declared| declared.owner);
            let tests = module
                .tests
                .iter()
                .filter(|test| in_file(test.file) && holds(test.span))
                .map(|test| test.owner);
            functions
                .chain(tests)
                .any(|owner| suppresses_warning(self.body_tree.owner(owner), code))
        })
    }

    /// [`Program::acknowledges_warning_at`] for a place in the body of `owner`,
    /// which is known: only the owners around it are asked.
    pub fn acknowledges_warning_in(&self, owner: OwnerId, at: Span, code: &str) -> bool {
        let store = &self.body_tree;
        std::iter::successors(Some(owner), |&owner| store.owner(owner).key.parent)
            .map(|owner| store.owner(owner))
            .any(|body| holds(body.span(), at) && suppresses_warning(body, code))
    }
}

/// Whether `inner` is within `span`.
fn holds(span: Span, inner: Span) -> bool {
    span.start <= inner.start && inner.end <= span.end
}

/// Whether an owner acknowledges a warning by its code (ERR-10): one of
/// its `@suppress_warning("code")` annotations names it.
pub fn suppresses_warning(body: &OwnerBody, code: &str) -> bool {
    warning_strings(body).any(|(_, value)| value == code)
}

/// The string of each `@suppress_warning("...")` of an owner, with what it
/// decodes to (ERR-10). One that decodes to nothing is the lexer's report.
pub fn warning_strings(body: &OwnerBody) -> impl Iterator<Item = (&TokenSite, String)> {
    body.declaration
        .annotations
        .iter()
        .map(|&annotation| body.origin(annotation))
        .filter(|annotation| annotation.form == WrittenForm::WarningAnnotation)
        .filter_map(|annotation| {
            annotation
                .tokens
                .iter()
                .map(|(_, token)| token)
                .find(|token| token.is_string())
        })
        .filter_map(|string| {
            let value = hgl_lexer::literal::decode_string(&string.text).ok()?;
            Some((string, value))
        })
}

/// UNIT-12, ERR-9: an unknown type leaves the decision to the written
/// binding and its errors, unless another reading typed it.
pub fn function_binding(ty: &Type) -> Option<bool> {
    match ty {
        Type::Unknown | Type::Hole => None,
        Type::Function(_) => Some(true),
        _ => Some(false),
    }
}

/// Warn once at each function-typed binding that hides a callable, and at
/// each other local that hides a name from outside its body (UNIT-12).
pub fn warn_hidden_callables(
    program: &Program,
    store: &BodyStore,
    errors: &[Location],
    diagnostics: &mut Diagnostics,
) {
    let code = codes::NAME_HIDES_FUNCTION;
    let instances = program.instances();
    for (module_index, module) in program.modules.iter().enumerate() {
        let mut remaining = program.hidden_callables_for(module_index);
        if remaining.is_none() && module.hidden_declarations.is_empty() {
            continue;
        }
        // Whether each local read is of a function type, by where it is
        // bound. One body can read a local more than once.
        let mut typed = HashMap::new();
        for &read in module.warning_reads.borrow().iter() {
            if let WarningRead::Binding { at, function } = read {
                *typed.entry(at).or_default() |= function;
            }
        }
        let mut report =
            |owner: Option<OwnerId>, name: &str, at: Location, ty: &Type, suppressed: bool| {
                let Some(function) = function_binding(ty) else {
                    return;
                };
                *typed.entry(at).or_default() |= function;
                let Some(remaining) = remaining.as_mut().filter(|_| function && !suppressed) else {
                    return;
                };
                let hidden = match owner {
                    Some(owner) => remaining.take(owner, name, at.span),
                    None => remaining.take_store(name, at),
                };
                if let Some(hidden) = hidden {
                    diagnostics.emit(
                        warning(
                            Category::Name,
                            code,
                            at,
                            format!(
                                "the function-typed binding `{name}` hides a function or operator"
                            ),
                            "UNIT-12",
                        )
                        .with_related(hidden, "the hidden declaration is here"),
                    );
                }
            };
        for (index, declaration) in module.declarations.iter().enumerate() {
            let Some(owner) = declaration.owner else {
                continue;
            };
            let suppressed = suppresses_warning(store.owner(owner), code);
            if let Some(Detail::Callable(signature)) = module.details.get(index) {
                for parameter in &signature.parameters {
                    report(
                        Some(owner),
                        &parameter.name,
                        parameter.at,
                        &parameter.ty,
                        suppressed || parameter.pack.is_some(),
                    );
                }
            }
            let mut local = |bound: &hir::Local| {
                report(Some(owner), &bound.name, bound.at, &bound.ty, suppressed)
            };
            if let Some(Some(body)) = module.bodies.get(index) {
                visit_body_bindings(body, &mut local);
            }
            if let Some(expected) = module.expectations.get(index) {
                visit_body_bindings(&expected.as_body(), &mut local);
            }
            for &id in instances.of_declaration((module_index, index)) {
                let instance = instances.get(id);
                visit_body_bindings(instance.body(), &mut local);
                if let Some(expected) = instance.expectations() {
                    visit_body_bindings(&expected.as_body(), &mut local);
                }
            }
            let defaults = module.defaults.get(index).into_iter().flatten().flatten();
            for written in defaults.chain(module.constants.get(index).and_then(Option::as_ref)) {
                written.locals.iter().for_each(&mut local);
                written
                    .value
                    .walk(&mut |expr| visit_anonymous_bindings(expr, &mut local));
            }
        }
        for (test, body) in module.tests.iter().zip(&module.test_bodies) {
            if let Some(body) = body {
                let suppressed = suppresses_warning(store.owner(test.owner), code);
                visit_body_bindings(body, &mut |bound| {
                    report(
                        Some(test.owner),
                        &bound.name,
                        bound.at,
                        &bound.ty,
                        suppressed,
                    );
                });
            }
        }
        if let Some(body) = &module.store_body {
            visit_body_bindings(body, &mut |bound| {
                report(None, &bound.name, bound.at, &bound.ty, false);
            });
        }
        for (bind, body) in module.binds.iter().zip(&module.bind_bodies) {
            if let Some(body) = body {
                visit_body_bindings(body, &mut |bound| {
                    report(Some(bind.owner), &bound.name, bound.at, &bound.ty, false);
                });
            }
        }
        if let (Some(statement), Some(run)) = (&module.run, &module.run_body) {
            let mut local = |bound: &hir::Local| {
                report(
                    Some(statement.owner),
                    &bound.name,
                    bound.at,
                    &bound.ty,
                    false,
                )
            };
            run.locals.iter().for_each(&mut local);
            run.call
                .walk(&mut |expr| visit_anonymous_bindings(expr, &mut local));
        }
        hidden_declarations(program, store, module, &typed, errors, diagnostics);
    }
}

/// UNIT-12: "A local that so hides a name, whichever statement declares it,
/// `let`, `var`, `state`, `cache` or `inject`, is a warning
/// (`name.hides_declaration`), whichever of the three it hides". `typed`
/// says of each local read, by where it is bound, whether it is of a
/// function type: a call of one that hides a function calls the local, which
/// is "a warning (`name.hides_function`), the one warning it then has". Of a
/// local that was not read, one in a branch no instance selects (CTRL-16) or
/// in a generic declaration nothing instantiates, its text says it
/// ([`written_as_function`]).
fn hidden_declarations(
    program: &Program,
    store: &BodyStore,
    module: &Module,
    typed: &HashMap<Location, bool>,
    errors: &[Location],
    diagnostics: &mut Diagnostics,
) {
    for found in &module.hidden_declarations {
        if suppresses_warning(store.owner(found.owner), codes::NAME_HIDES_DECLARATION) {
            continue;
        }
        if found.callable && written_as_function(program, store, found.owner, found.at, typed) {
            continue;
        }
        if !typed.contains_key(&found.at)
            && rejected_binding(store.owner(found.owner), found.at, errors)
        {
            continue;
        }
        diagnostics.emit(
            warning(
                Category::Name,
                codes::NAME_HIDES_DECLARATION,
                found.at,
                format!(
                    "`{name}` hides the `{name}` declared outside this body: a use before it, \
                     or in its own initializer, reads that one",
                    name = found.name
                ),
                "UNIT-12",
            )
            .with_related(found.hidden, "the hidden name is bound here")
            .with_note(
                "another name ends the warning; so does \
                 `@suppress_warning(\"name.hides_declaration\")` before the function",
            ),
        );
    }
}

/// Whether a declaration of `kind` is one a call names: a function, an
/// operator or a service.
fn names_callable(kind: DeclarationKind) -> bool {
    kind == DeclarationKind::Operator || kind.binding_role().is_some()
}

/// The binder of the local of an owner whose name is written at `at`.
fn local_at(body: &OwnerBody, at: Location) -> Option<&Binder> {
    body.terms.iter().find_map(|term| match term {
        Term::Bind { binder } => binder
            .name
            .as_ref()
            .is_some_and(|name| name.span == at.span)
            .then_some(&**binder),
        _ => None,
    })
}

/// Whether the local at `at`, which no typed body holds, is written as one of
/// a function type (FN-17): its initializer is an anonymous function, a
/// declared function or operator, or another binding that is one. No other
/// initializer gives a function, which is no value, and no local is written
/// with a function's type. `typed` holds every parameter of a declaration.
fn written_as_function(
    program: &Program,
    store: &BodyStore,
    owner: OwnerId,
    mut at: Location,
    typed: &HashMap<Location, bool>,
) -> bool {
    let body = store.owner(owner);
    // An initializer reads only what is bound before it (UNIT-10), so each
    // binding followed stands above the last. The bound is for a program that
    // breaks that rule.
    for _ in 0..=body.terms.len() {
        if let Some(&function) = typed.get(&at) {
            return function;
        }
        let Some(initializer) = local_at(body, at)
            .filter(|binder| binder.annotation.is_none())
            .and_then(|binder| binder.default)
        else {
            return false;
        };
        let initializer = walk::ungrouped(body, initializer);
        match body.term(initializer.term) {
            Term::Lambda { .. } => return true,
            // A name, or `helper<i64>`, a function with its generic arguments.
            Term::Ref(_)
            | Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                ..
            } => {}
            _ => return false,
        }
        match program.binding_of(owner, initializer) {
            Some(Binding::Local { at: bound, .. }) => at = *bound,
            Some(Binding::Declarations {
                module,
                declarations,
            }) => {
                let declared = &program.modules[*module].declarations;
                return declarations
                    .iter()
                    .any(|&index| names_callable(declared[index].kind));
            }
            None => return false,
        }
    }
    false
}

/// ERR-9: whether an error is reported in the statement that binds the local
/// at `at`, or in the lines the parser could not read whole. What such a
/// local is says nothing sure.
fn rejected_binding(body: &OwnerBody, at: Location, errors: &[Location]) -> bool {
    let Some(binder) = local_at(body, at) else {
        return true;
    };
    let statement = body.origin(binder.at).span;
    errors.iter().any(|error| {
        error.file == at.file
            && error.span.start < statement.end
            && statement.start < error.span.end
    })
}

fn visit_body_bindings(body: &hir::Body, visit: &mut dyn FnMut(&hir::Local)) {
    body.locals.iter().for_each(&mut *visit);
    hir::walk_statements(&body.statements, &mut |expr| {
        visit_anonymous_bindings(expr, visit);
    });
}

fn visit_anonymous_bindings(expr: &hir::Expr, visit: &mut dyn FnMut(&hir::Local)) {
    visit_anonymous(expr, &mut |function| {
        function.body.locals.iter().for_each(&mut *visit);
    });
}

/// FN-17: an expression walk leaves out callees' bodies. Visit the
/// anonymous function called or given here and any nested in its body.
pub fn visit_anonymous(expr: &hir::Expr, visit: &mut dyn FnMut(&hir::AnonymousFunction)) {
    let callee = match &expr.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        _ => return,
    };
    if let Callee::Anonymous(anonymous) = callee {
        visit(anonymous);
        hir::walk_statements(&anonymous.body.statements, &mut |inner| {
            visit_anonymous(inner, visit);
        });
    }
}

/// One level of scope.
#[derive(Default)]
struct Frame {
    /// True for the frame of an anonymous function. Looking a name up
    /// past it is a capture (FN-14).
    lambda: bool,
    /// The bindings of this level: declaration location, binder site when it
    /// hides a callable (UNIT-12), and local kind.
    bound: HashMap<String, (Location, Option<Site>, LocalKind)>,
    /// Names this block declares further down. One used before then is
    /// used before its declaration (UNIT-6).
    later: HashMap<String, Location>,
}

/// The declaration of a name a default may not read (UNIT-7): a
/// parameter of the same declaration, or a field of the same struct.
#[derive(Clone, Copy)]
struct Hidden {
    at: Location,
    what: &'static str,
}

struct Resolver<'a> {
    program: &'a Program,
    store: &'a BodyStore,
    /// The module being resolved, and its position in the program.
    module: &'a Module,
    index: usize,
    /// The file being resolved: its position in the module, and itself.
    file: usize,
    file_id: FileId,
    /// The owner whose terms are being walked: `None` before the first
    /// `enter`, so a read before it fails rather than reading owner 0.
    owner: Option<OwnerId>,
    /// True inside a test or a test helper, where the module's test
    /// scope is visible (TST-1).
    in_test: bool,
    /// The named test whose private helpers are visible in this declaration or body (TST-1).
    test_owner: Option<usize>,
    /// True where `inject run_config` has a place, and the configuration
    /// in braces after it is read (RUN-6): an application's statements
    /// before its run statement, and an integration test.
    configures: bool,
    frames: Vec<Frame>,
    /// The names a default being resolved may not read (UNIT-7). A new map
    /// for each declaration that has defaults: `clear` would keep the room of
    /// the largest one, and go over all of it each time.
    hidden: HashMap<&'a str, Hidden>,
    /// The names no binding of the adaptor being resolved takes: each
    /// interface its `serves` writes alone, each channel its body calls by
    /// its name alone, and each alias one of them is written through
    /// (SVC-43).
    held_names: Vec<HeldName>,
    /// UNIT-7: the structs that each struct met has fields from, worked out
    /// once per module (see `hide_inherited_fields`).
    struct_lines: StructLines,
    /// The name of each field that the own members of a struct of a line
    /// write, in order.
    struct_fields: HashMap<StructId, Vec<(&'a str, Location)>>,
    diagnostics: &'a mut Diagnostics,
    uses: Vec<((OwnerId, Option<TermId>), NameUse)>,
    /// What each resolved reference is bound to, by its `Ref` term.
    bindings: HashMap<TermKey, Binding>,
    /// Statement loops whose domain resolved as the GEN-17 pack form.
    pack_key_loops: HashSet<TermKey>,
    /// What each undecided `<…>` run was decided to be, by its `Select`.
    decided: HashMap<TermKey, Option<bool>>,
    /// GEN-14: publish each guard's reports when its occurrence is visited.
    guards: HashMap<TermKey, Guard>,
    /// Value-only reports wait for the GEN-14 argument kind to be known.
    contextual_type_reports: HashMap<TermKey, Vec<hgl_diagnostics::Diagnostic>>,
    default_type_reports: HashMap<TermKey, Vec<hgl_diagnostics::Diagnostic>>,
    hidden_callables: Vec<(Site, Box<str>, Span, Location)>,
    hidden_callable_sites: HashMap<TermKey, Site>,
    hidden_declarations: Vec<HiddenDeclaration>,
    prelude: Vec<PreludeName>,
    decisions: Vec<Decision>,
    /// In the second walk, of [`near_in_scope`], what it looks for. `None` as
    /// names are resolved.
    search: Option<Search<'a>>,
}

/// What [`near_in_scope`] looks for, and what it has found.
struct Search<'a> {
    /// Where the unknown names are.
    wanted: &'a HashSet<Location>,
    allowance: &'a Allowance,
    /// The binders of the owner last asked about, each by its name's place.
    binders: RefCell<(Option<OwnerId>, HashMap<Span, &'a Binder>)>,
    /// The note for each that has a near name.
    found: HashMap<Location, String>,
}

impl Search<'_> {
    /// True where the name at `at` is still to be looked for.
    fn wants(&self, at: Location) -> bool {
        self.wanted.contains(&at) && !self.found.contains_key(&at) && !self.allowance.spent()
    }
}

/// What can stand where a name is written, as far as the form around it says:
/// whether a type fits there is for the passes that know types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// An ordinary value is read: a local or a constant (UNIT-13).
    Value,
    /// The place of an assignment (EXPR-3).
    Assigned,
    /// The receiver of `.member`: a value, or an enum (TYPE-7).
    Receiver,
    /// What brackets index or slice: a value, or a pack (FN-19, EXPR-35).
    Indexed,
    /// An argument: a value, or a function or an operator (FN-17).
    Argument,
    /// A spread argument: a pack, or a value that is spread (FN-19).
    Spread,
    /// What a call calls or a construction constructs.
    Callee,
    /// A function or an operator, where nothing else can be named: `f<...>`
    /// as a value, and the callee of a constraint call.
    Function,
    /// What an `instantiate` item asks for (GEN-8).
    Instantiation,
    /// A written type with no generic arguments.
    Type {
        /// True where it is the whole type of an input, which can be a
        /// `signal` (TYPE-12).
        signal: bool,
    },
    /// A written type with generic arguments.
    AppliedType {
        /// True where it is the whole type of a parameter that can take an
        /// endpoint (TYPE-12).
        endpoint: bool,
    },
    /// A generic argument: a type or a constant (GEN-14).
    Generic,
    /// A type pack that is expanded, `...Ts` (GEN-10), or that a named pack is
    /// written of, `...{Fields}` (FN-8).
    Expansion,
    /// The type of a pack by position, `...T`: a type or a type pack (FN-8).
    PackElement {
        /// True where the pack can be one of signals.
        signal: bool,
    },
    /// A parent of a struct (TYPE-5).
    Parent,
    /// What a `bind` names (SVC-11).
    Adaptor,
    /// What an adaptor serves (SVC-10).
    Interface,
}

impl Place {
    /// The words of the language that name a type here (TYPE-1, TYPE-18).
    fn words(self) -> Vec<&'static str> {
        let whole = Scalar::ALL.into_iter().map(Scalar::as_str);
        match self {
            Place::Type { signal } | Place::PackElement { signal } => whole
                .chain(["Type", "error"])
                .chain(signal.then_some("signal"))
                .collect(),
            Place::Generic => whole.chain(["Type", "error"]).collect(),
            Place::AppliedType { endpoint } => [
                "atomic",
                "tuple",
                "list",
                "set",
                "dict",
                "rolling_window",
                "result",
                "delta",
            ]
            .into_iter()
            .chain(endpoint.then_some("endpoint"))
            .collect(),
            _ => Vec::new(),
        }
    }
}

/// For each unknown name at a place of `wanted`, the note that says which
/// name in scope there was probably meant, where one is near.
///
/// The scopes of a body are gone once it is resolved, so the modules with
/// such a name are walked once more, as [`resolve`] walked them: no program
/// without one pays for keeping them. What the second walk reports and binds
/// is dropped.
pub(crate) fn near_in_scope(
    program: &Program,
    store: &BodyStore,
    wanted: &HashSet<Location>,
    allowance: &Allowance,
) -> HashMap<Location, String> {
    let files: HashSet<FileId> = wanted.iter().map(|at| at.file).collect();
    let mut found = HashMap::new();
    for (index, module) in program.modules.iter().enumerate() {
        let Some(first) = module.files.first() else {
            continue;
        };
        if !module.files.iter().any(|file| files.contains(&file.file)) {
            continue;
        }
        let mut dropped = Diagnostics::new();
        let mut resolver = Resolver::new(program, store, (index, first.file), &mut dropped);
        resolver.search = Some(Search {
            wanted,
            allowance,
            binders: RefCell::default(),
            found: HashMap::new(),
        });
        resolver.module();
        if let Some(search) = resolver.search {
            found.extend(search.found);
        }
    }
    found
}

/// Resolution looks ahead only to choose a subtree. Earlier operands
/// must still publish their diagnostics first (UNIT-10, FN-14).
struct Guard {
    run: crate::body::OriginId,
    decision: Decision,
    prelude: Option<PreludeName>,
    reports: Vec<hgl_diagnostics::Diagnostic>,
}

// ---- Reading the store ----

/// What encloses a term, where a rule depends on it. Each is what the
/// term's written node stands directly inside, unless it says it looks
/// through parentheses.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Parent {
    /// Nothing a rule asks about.
    Other,
    /// The callee of a call, `f(x)`: the head of the application written
    /// as a call `call`. `view` is true where the call is what an `each`
    /// or an `any` iterates, through parentheses (GEN-10).
    Callee { call: TermId, view: bool },
    /// The parenthesized callee of a call, as in `(schemas)(pack)`.
    GroupedCallee,
    /// What an `each` or an `any` iterates, through parentheses.
    QuantifierDomain,
    /// A generic argument, written in `<…>`.
    GenericArgument,
    /// An entry of a keyed collection, `{k: v}`.
    KeyedEntry,
    /// The key of an entry of a keyed collection.
    KeyedKey,
    /// A spread argument, `...e`, or the initializer of a `let`, through
    /// parentheses: where a pack loop may stand (FN-19).
    PackPlace,
    /// A test's own block (TST-17).
    TestBlock,
    /// A statement of a test's block before which every statement is an
    /// `inject` (TST-17).
    LeadingStep,
}

/// The enclosing constructs a rule asks about, inherited by every term
/// inside them.
#[derive(Clone, Copy, Default)]
struct Within {
    /// Inside a `requires` clause.
    requires: bool,
    /// Inside a generic parameter's type or default.
    generic_parameter: bool,
}

/// How a reference was written, where the rules of a name depend on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// A name in an expression.
    Expression,
    /// A written type's name. `arguments` is true when generic arguments
    /// follow it.
    Type { arguments: bool },
    /// The name of `Name<…>(…)`.
    Constructor,
    /// The name of an undecided `name<…>(…)` (GEN-14).
    Undecided,
    /// The name of `f<…>` given as a value (FN-17).
    Reference,
    /// The callee of a constraint call, `comparable(T)`: `call` is it.
    ConstraintCall { call: TermId },
    /// A Boolean generic value written as a constraint.
    ConstraintValue,
    /// The name an `instantiate` item asks for.
    Instantiation,
}

/// GEN-3: a single reference can be a Boolean requirement at the
/// clause root, in a conjunction or negation, or as a quantifier body.
/// GEN-8 instantiation targets are read directly by `apply`.
fn reference_class(body: &OwnerBody, term: TermId) -> Named {
    use crate::body::walk::{self, Edge, Holder};
    let at = Use {
        term,
        at: body.term_site(term),
    };
    if type_position(body, at) {
        return Named::Type { arguments: false };
    }
    let condition = match body
        .parents
        .holder(walk::outer_term(body, term))
        .map(|(holder, _)| holder)
    {
        Some(Holder::Root(Slot::Requires)) => true,
        Some(Holder::Term {
            parent,
            edge: Edge::Input(_),
        }) => matches!(
            body.term(parent.term),
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(
                    Predicate::And | Predicate::Or | Predicate::Not
                )),
                ..
            }
        ),
        Some(Holder::Term {
            parent,
            edge: Edge::Body,
        }) => matches!(
            body.term(parent.term),
            Term::Iterate {
                collect: CollectionMode::All | CollectionMode::Any,
                ..
            }
        ),
        _ => false,
    };
    if condition {
        Named::ConstraintValue
    } else {
        Named::Expression
    }
}

/// How lookup treats a name after ordinary scope and prelude checks.
enum MissingName<'a> {
    /// Record the name and report `name.unknown` when core is present (UNIT-10).
    Unknown,
    /// Defer to the checks of a contextual language form.
    Form,
    /// Record an unbound pack-view callee and defer to its checks (GEN-10).
    PackView,
    /// Classify this statement loop as a pack loop if the name is absent (GEN-17).
    PackKeyLoop(TermKey, &'a mut bool),
}

/// How a reference was written, and where.
struct WrittenName<'p> {
    /// How.
    named: Named,
    /// Its path as written, `::` included.
    path: &'p [TokenSite],
    /// The key of its `Ref` term.
    key: TermKey,
    /// What encloses it.
    parent: Parent,
    /// The constructs around it.
    within: Within,
}

impl WrittenName<'_> {
    /// True when the path is qualified, `alias::name`.
    fn qualified(&self) -> bool {
        is_qualified(self.path)
    }

    /// The identifiers of the path, in order.
    fn identifiers(&self) -> impl Iterator<Item = &TokenSite> {
        identifiers(self.path)
    }

    /// The identifier a use is recorded at: of `alias::name` the one
    /// after the `::`, otherwise the first.
    fn name_token(&self) -> Option<&TokenSite> {
        name_token(self.path)
    }

    /// True when the name is what a call calls: `name(...)`, or a
    /// construction that writes generic arguments after its name,
    /// `name<T>(...)`.
    fn is_callee(&self) -> bool {
        match self.named {
            Named::Expression => matches!(self.parent, Parent::Callee { .. }),
            Named::Constructor | Named::Undecided => true,
            _ => false,
        }
    }
}

/// True when a path is qualified, `alias::name`.
fn is_qualified(path: &[TokenSite]) -> bool {
    path.iter().any(TokenSite::is_qualifier)
}

/// The identifiers of a path, in order.
fn identifiers(path: &[TokenSite]) -> impl Iterator<Item = &TokenSite> {
    path.iter().filter(|token| token.is_identifier())
}

/// The identifier a use of `path` is recorded at: of `alias::name` the
/// one after the `::`, otherwise the first.
fn name_token(path: &[TokenSite]) -> Option<&TokenSite> {
    let skip = usize::from(is_qualified(path));
    identifiers(path).nth(skip)
}

/// The identifiers among an origin's tokens, in order.
fn origin_identifiers(origin: &Origin) -> impl Iterator<Item = &TokenSite> {
    origin
        .tokens
        .iter()
        .map(|(_, token)| token)
        .filter(|token| token.is_identifier())
}

/// The two law predicates defined by GEN-18.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    /// The operator permits regrouping under its declared contract.
    Associative,
    /// The operator declares that its operand order may be exchanged.
    Commutative,
}

impl Law {
    /// The word a source writes for the law.
    pub fn name(self) -> &'static str {
        match self {
            Self::Associative => "associative",
            Self::Commutative => "commutative",
        }
    }
}

/// `laws::predicate` of the term `term` itself: a `Recovered` gap is none.
pub fn predicate_term(body: &OwnerBody, term: TermId) -> Option<(Law, String)> {
    let origin = body.origin(body.term_site(term));
    let (path, operands): (&[TokenSite], Vec<Use>) = match body.term(term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Call)),
            inputs,
        } => {
            if inputs
                .iter()
                .any(|input| input.role == InputRole::Operand(Operand::Result))
            {
                return None;
            }
            let callee = inputs
                .iter()
                .find(|input| input.role == InputRole::Operand(Operand::Callee))?;
            let Term::Ref(NameKey::Lexical(path)) = body.term(callee.value.term) else {
                return None;
            };
            let operands = inputs
                .iter()
                .filter(|input| input.role == InputRole::Positional)
                .map(|input| input.value)
                .collect();
            (path, operands)
        }
        // GEN-18 requires a plain call, even when EXPR-10 left empty
        // configuration braces without any input edges.
        Term::Apply {
            head: Head::Callable(callee),
            inputs,
        } if origin.form == WrittenForm::Call => {
            if origin.has_configuration || body.origin(callee.at).form != WrittenForm::Name {
                return None;
            }
            let Term::Ref(NameKey::Lexical(path)) = body.term(callee.term) else {
                return None;
            };
            let operands = inputs
                .iter()
                .map(|input| {
                    // GEN-18 takes an ordinary positional argument.
                    (input.role == InputRole::Positional
                        && body.origin(input.at).form == WrittenForm::Arg)
                        .then_some(input.value)
                })
                .collect::<Option<Vec<_>>>()?;
            (path, operands)
        }
        _ => return None,
    };
    if is_qualified(path) {
        return None;
    }
    let law = match &*identifiers(path).next()?.text {
        "associative" => Law::Associative,
        "commutative" => Law::Commutative,
        _ => return None,
    };
    let [operand] = operands.as_slice() else {
        return None;
    };
    // GEN-18: a law needs a bare parameter name.
    if !matches!(
        body.origin(operand.at).form,
        WrittenForm::Name | WrittenForm::NamedType
    ) {
        return None;
    }
    let Term::Ref(NameKey::Lexical(path)) = body.term(operand.term) else {
        return None;
    };
    if is_qualified(path) {
        return None;
    }
    Some((law, identifiers(path).next()?.text.to_string()))
}

/// TYPE-1 to TYPE-3, GEN-3: use the slot or input mode for references.
/// FN-17 callable signatures and FN-19 packs have their own readers.
/// TYPE-10's unbounded operand is an extent even on a type edge.
pub fn type_position(body: &OwnerBody, used: Use) -> bool {
    use crate::body::terms::ReadMode;
    use walk::{Edge, Holder};
    let used = own(body, used);
    let holder = body.parents.holder(walk::outer_term(body, used.term));
    body.term_site(used.term) == used.at
        && match body.term(used.term) {
            Term::Ref(NameKey::Lexical(_)) => match holder {
                Some((Holder::Root(slot), _)) => matches!(
                    slot,
                    Slot::GenericType(_)
                        | Slot::ConfigType(_)
                        | Slot::ParamType(_)
                        | Slot::Result
                        | Slot::Base(_)
                        | Slot::MemberType(_)
                        | Slot::PropertyDomain(_)
                        | Slot::Type
                ),
                Some((Holder::Term { parent, edge }, _)) => match edge {
                    Edge::Annotation | Edge::ParamAnnotation(_) | Edge::Result => true,
                    Edge::Input(i) => {
                        matches!(body.term(parent.term), Term::Apply { inputs, .. } if inputs[i].mode == ReadMode::Type)
                    }
                    // GEN-10, ERR-9: a quantifier domain and recovery's
                    // surviving children have no input mode. A bare Ts can
                    // be written as a type or as a value on these edges.
                    Edge::Domain | Edge::Surviving(_) => {
                        body.origin(used.at).form == WrittenForm::NamedType
                    }
                    _ => false,
                },
                None => false,
            },
            // A builtin callee shares its construction's site (LEX-10).
            Term::Ref(NameKey::Builtin(_)) => !matches!(
                holder,
                Some((
                    Holder::Term {
                        edge: Edge::Callee,
                        ..
                    },
                    _
                ))
            ),
            Term::Apply {
                head: Head::Primitive(Primitive::Type(constructor)),
                ..
            } => !matches!(
                constructor,
                TypeConstructor::Function(_) | TypeConstructor::Pack
            ),
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                inputs,
            } => inputs
                .first()
                .is_some_and(|callee| callee.mode == ReadMode::Type),
            _ => false,
        }
}

/// A name that no binding of an adaptor takes (SVC-43).
struct HeldName {
    /// The name, where the adaptor writes it.
    token: TokenSite,
    /// The identifiers of the whole name, `market::ticks` as written.
    path: Vec<TokenSite>,
    /// True where its `serves` writes it, and false where a channel call
    /// of its body does.
    served: bool,
}

impl HeldName {
    /// The module alias that the name is written through, if any (UNIT-2).
    fn alias(&self) -> Option<&str> {
        match self.path.as_slice() {
            [alias, _] => Some(&alias.text),
            _ => None,
        }
    }
}

/// True where an anonymous function around `term` has a parameter named
/// `name`.
fn names_a_parameter_around(body: &OwnerBody, term: TermId, name: &str) -> bool {
    body.parents.ancestors(term).any(|around| {
        matches!(body.term(around.term), Term::Lambda { params, .. }
        if params.iter().any(|parameter| {
            parameter.parameter_name().is_some_and(|own| *own.text == *name)
        }))
    })
}

/// An unqualified call that keeps its language meaning in any scope
/// (ERR-13, UNIT-10, TIME-9).
fn reserved_call(name: &str) -> bool {
    RESULT_FORMS.contains(&name) || name == "scheduled"
}

/// The parameters of a callable, its configuration parameters among
/// them, in written order (FN-5, FN-18).
fn parameters(body: &OwnerBody) -> Vec<&Binder> {
    let mut parameters: Vec<&Binder> = body
        .declaration
        .configuration
        .iter()
        .chain(&body.declaration.parameters)
        .collect();
    parameters.sort_by_key(|parameter| body.origin(parameter.at).span.start);
    parameters
}

impl<'a> Resolver<'a> {
    /// A resolver of the module at `index`, whose first file is `file_id`.
    fn new(
        program: &'a Program,
        store: &'a BodyStore,
        (index, file_id): (usize, FileId),
        diagnostics: &'a mut Diagnostics,
    ) -> Resolver<'a> {
        Resolver {
            program,
            store,
            module: &program.modules[index],
            index,
            file: 0,
            file_id,
            // No owner until `enter` points the walk at one.
            owner: None,
            in_test: false,
            test_owner: None,
            configures: false,
            frames: Vec::new(),
            hidden: HashMap::new(),
            held_names: Vec::new(),
            struct_lines: StructLines::default(),
            struct_fields: HashMap::new(),
            diagnostics,
            uses: Vec::new(),
            bindings: HashMap::new(),
            pack_key_loops: HashSet::new(),
            decided: HashMap::new(),
            guards: HashMap::new(),
            contextual_type_reports: HashMap::new(),
            default_type_reports: HashMap::new(),
            hidden_callables: Vec::new(),
            hidden_callable_sites: HashMap::new(),
            hidden_declarations: Vec::new(),
            prelude: Vec::new(),
            decisions: Vec::new(),
            search: None,
        }
    }

    // ---- Reporting ----

    fn at(&self, token: &TokenSite) -> Location {
        Location::new(self.file_id, token.span)
    }

    /// The owner being walked. Panics before the first `enter`.
    fn owner(&self) -> OwnerId {
        self.owner
            .expect("the resolver reads a term only after `enter`")
    }

    /// The owner being walked.
    fn body(&self) -> &OwnerBody {
        self.store.owner(self.owner())
    }

    /// The key of term `term` of the owner being walked.
    fn term_key(&self, term: TermId) -> TermKey {
        TermKey::new(self.owner(), term)
    }

    /// The written form of a use.
    fn form(&self, at: Use) -> WrittenForm {
        self.body().origin(at.at).form
    }

    /// The written form of the origin term `term` was made at.
    fn term_form(&self, term: TermId) -> WrittenForm {
        let body = self.body();
        body.origin(body.term_site(term)).form
    }

    /// Records a use that resolved, and gives the binding back.
    fn used(
        &mut self,
        token: &TokenSite,
        key: Option<TermKey>,
        binding: Binding,
    ) -> Option<Binding> {
        self.uses.push((
            (self.owner(), key.map(TermKey::term)),
            NameUse {
                name: token.text.to_string(),
                at: self.at(token),
                binding: binding.clone(),
                documentation_example: self
                    .test_owner
                    .is_some_and(|test| self.module.tests[test].documentation_example),
            },
        ));
        if let Some(key) = key {
            self.bindings.insert(key, binding.clone());
        }
        Some(binding)
    }

    // ---- The module ----

    /// Points the resolver at an owner in a file of the module.
    fn enter(&mut self, file: usize, owner: OwnerId, in_test: bool) {
        self.file = file;
        self.file_id = self.module.files[file].file;
        self.owner = Some(owner);
        self.in_test = in_test;
        self.test_owner = None;
        self.frames.clear();
        self.hidden = HashMap::new();
    }

    fn module(&mut self) {
        // `self.module` and `self.store` are references that outlive
        // `self`'s borrow, so the loops below may call `&mut self`
        // methods.
        let module = self.module;
        let store = self.store;
        for (index, declaration) in module.declarations.iter().enumerate() {
            // Each declaration a module lists has an owner; only a
            // stand-in for a written query has none.
            let Some(owner) = declaration.owner else {
                continue;
            };
            self.enter(declaration.file, owner, declaration.test_only);
            self.test_owner = declaration.test_owner;
            self.declaration(index);
        }
        for (index, test) in module.tests.iter().enumerate() {
            self.enter(test.file, test.owner, true);
            self.test_owner = Some(index);
            self.configures = test.integration;
            for &(slot, root) in &store.owner(test.owner).roots {
                // The test's block is a block of the test, whose leading
                // `inject`s give an integration test its configuration.
                let parent = if slot == Slot::Body {
                    Parent::TestBlock
                } else {
                    Parent::Other
                };
                self.walk(root, parent, Within::default());
            }
            self.configures = false;
        }
        // UNIT-14: the statements before the run share a block. RUN-6
        // carries its run_config binding into the run statement.
        let configuration = if let Some(first) = module.store.first() {
            self.enter(first.file, first.owner, false);
            self.configures = true;
            // UNIT-10, UNIT-14: the separate statement owners share one
            // block, including the locations of its later injections.
            let mut frame = Frame::default();
            for statement in &module.store {
                self.owner = Some(statement.owner);
                for &(_, root) in &store.owner(statement.owner).roots {
                    self.declared_step(root, &mut frame);
                }
            }
            self.frames.push(frame);
            for statement in &module.store {
                self.owner = Some(statement.owner);
                self.roots(Within::default());
            }
            self.configures = false;
            // RUN-6: "read in the statements that follow its `inject`". One
            // the application does not write hides no declaration of its own.
            self.frames
                .pop()
                .filter(|_| !module.store.iter().any(|statement| statement.supplied))
                .and_then(|mut frame| frame.bound.remove_entry(RUN_CONFIG))
        } else {
            None
        };
        if let Some(run) = &module.run {
            self.enter(run.file, run.owner, false);
            self.frames.push(Frame {
                bound: configuration.clone().into_iter().collect(),
                ..Frame::default()
            });
            // RUN-6: a configuration on an application's run statement
            // rejects (`run.configuration`), and what it holds is not read
            // (ERR-9): only the statement's call is resolved.
            for &(_, root) in &store.owner(run.owner).roots {
                self.run_form(root);
            }
            self.frames.pop();
        }
        // UNIT-14, RUN-6: an application option can see only a preceding
        // explicit configuration. Test bindings retain their own scope.
        for bind in &module.binds {
            self.enter(bind.file, bind.owner, bind.test.is_some());
            self.test_owner = bind.test;
            if bind.test.is_none()
                && let Some((name, binding)) = &configuration
            {
                let mut frame = Frame::default();
                if binding.0.span.start < bind.at.span.start {
                    frame.bound.insert(name.clone(), *binding);
                } else {
                    // UNIT-10: prefer an outer declaration to a premature read.
                    frame.later.insert(name.clone(), binding.0);
                }
                self.frames.push(frame);
            }
            self.roots(Within::default());
        }
        for &(file, owner) in &module.instantiations {
            self.enter(file, owner, false);
            self.roots(Within::default());
        }
    }

    /// Walks every root of the owner being walked, in written order.
    fn roots(&mut self, within: Within) {
        let store = self.store;
        for &(_, root) in &store.owner(self.owner()).roots {
            self.walk(root, Parent::Other, within);
        }
    }

    /// The form a run statement holds: its call, and not a
    /// configuration it writes (RUN-6).
    fn run_form(&mut self, root: Use) {
        let store = self.store;
        let body = store.owner(self.owner());
        match body.term(root.term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Run | Primitive::Eval),
                inputs,
            } => {
                for input in inputs {
                    if !matches!(input.role, InputRole::Configuration(_)) {
                        self.walk(input.value, Parent::Other, Within::default());
                    }
                }
            }
            _ => self.walk(root, Parent::Other, Within::default()),
        }
    }

    fn declaration(&mut self, declaration: usize) {
        match self.body().declaration.role {
            OwnerRole::Function
            | OwnerRole::Operator
            | OwnerRole::NativeFunction
            | OwnerRole::Interface
            | OwnerRole::Adaptor
            | OwnerRole::NativeAdaptor => {
                self.callable();
            }
            OwnerRole::Struct => self.structure(declaration),
            // An enum's values and a native type name nothing of their
            // own; what they use is in the module's scope.
            _ => self.roots(Within::default()),
        }
    }

    /// A function, an operator or a native function.
    fn callable(&mut self) {
        let store = self.store;
        let body = store.owner(self.owner());
        self.frames.push(Frame::default());
        // SVC-43: the first identifier of `market::ticks` is the alias.
        self.held_names = body
            .roots
            .iter()
            .filter(|(slot, _)| matches!(slot, Slot::Served(_)))
            .filter_map(|(_, served)| {
                let path = crate::body::walk::written_path(body, *served)?;
                let path: Vec<TokenSite> = identifiers(path).cloned().collect();
                Some(HeldName {
                    token: path.first().cloned()?,
                    path,
                    served: true,
                })
            })
            .collect();
        if body.declaration.role == OwnerRole::Adaptor {
            let called = self.called_channels(body);
            self.held_names.extend(called);
        }
        // GEN-18: a law default needs the bound function parameter.
        let (law_defaults, mut defaults): (Vec<Use>, Vec<Use>) = self
            .generic_params()
            .into_iter()
            .partition(|default| self.law_predicate(default.term).is_some());
        let parameters = parameters(body);
        // The types first: they see the generic parameters.
        for parameter in &parameters {
            if let Some(annotation) = parameter.annotation {
                self.walk(annotation, Parent::Other, Within::default());
            }
            defaults.extend(parameter.default);
        }
        if let Some(result) = body.root(Slot::Result) {
            self.walk(result, Parent::Other, Within::default());
        }
        // UNIT-7: a default is resolved "excluding the callable's formal
        // arguments".
        if !defaults.is_empty() {
            for name in parameters
                .iter()
                .filter_map(|parameter| parameter.parameter_name())
            {
                let at = self.at(name);
                self.hide(&name.text, at, "a parameter of the same declaration");
            }
        }
        for &default in &defaults {
            // A generic parameter's default is inside its parameter.
            let within = Within {
                generic_parameter: body.declaration.generics.iter().any(|generic| {
                    generic
                        .default
                        .is_some_and(|written| written.term == default.term)
                }),
                ..Within::default()
            };
            self.walk(default, Parent::Other, within);
        }
        self.hidden = HashMap::new();
        for parameter in &parameters {
            if let Some(name) = parameter.parameter_name() {
                // FN-14, FN-15: a `var` parameter names a mutable place.
                let kind = if parameter.passing == crate::body::terms::Passing::Var {
                    LocalKind::Var
                } else {
                    LocalKind::Parameter
                };
                self.bind_parameter(parameter, name, kind);
            }
        }
        for default in law_defaults {
            let within = Within {
                generic_parameter: true,
                ..Within::default()
            };
            self.walk(default, Parent::Other, within);
        }
        // FN-8: a pack's `for f` sees the callable's parameters. This is
        // separate from reading the pack's type or the parameter defaults.
        for parameter in &parameters {
            let Some(annotation) = parameter.annotation else {
                continue;
            };
            let Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::Pack)),
                inputs,
            } = body.term(annotation.term)
            else {
                continue;
            };
            // The callable, then each excluded key: a reference each,
            // made at the clause.
            for input in inputs {
                if !matches!(
                    input.role,
                    InputRole::Operand(Operand::For | Operand::Excluded)
                ) {
                    continue;
                }
                let Term::Ref(NameKey::Lexical(path)) = body.term(input.value.term) else {
                    continue;
                };
                if let Some(name) = path.first() {
                    let site = self.term_key(input.value.term);
                    self.lookup(name, Some(site));
                }
            }
        }
        // The constraints and body see the parameters.
        for &(slot, root) in &body.roots {
            match slot {
                Slot::GenericType(_)
                | Slot::GenericDefault(_)
                | Slot::ConfigType(_)
                | Slot::ConfigDefault(_)
                | Slot::ParamType(_)
                | Slot::ParamDefault(_)
                | Slot::Result => {}
                Slot::Requires | Slot::OrderCondition => {
                    let within = Within {
                        requires: true,
                        ..Within::default()
                    };
                    self.walk(root, Parent::Other, within);
                }
                // A native contract's `inject` names stand in the
                // declaration's own scope: it has no block.
                Slot::Contract => self.statements(root),
                _ => self.walk(root, Parent::Other, Within::default()),
            }
        }
        self.held_names.clear();
        self.frames.pop();
    }

    /// The names the body of an adaptor calls channels by (SVC-43): of
    /// `wire(7)` the name, and of `market::wire(7)` the alias. Each is
    /// looked up where nothing the adaptor binds hides it, so that a
    /// binding that would is found; a parameter of an anonymous function
    /// is what a call inside that function calls, and no channel.
    fn called_channels(&mut self, body: &OwnerBody) -> Vec<HeldName> {
        let roots = body
            .roots
            .iter()
            .filter(|(slot, _)| *slot == Slot::Body)
            .map(|(_, root)| *root);
        // Outside the adaptor's own scope, and with nothing reported: the
        // walk of the body reports what it finds.
        let frames = std::mem::take(&mut self.frames);
        let before = self.diagnostics.len();
        // What is not found here is looked for where the body is walked.
        let search = self.search.take();
        let mut found = Vec::new();
        for node in crate::body::walk::written(body, roots) {
            let Term::Apply {
                head: Head::Callable(callee),
                ..
            } = body.term(node.term)
            else {
                continue;
            };
            let Some(path) = crate::body::walk::written_path(body, *callee) else {
                continue;
            };
            let mut names = identifiers(path);
            let Some(first) = names.next() else {
                continue;
            };
            let binding = if is_qualified(path) {
                names
                    .next()
                    .and_then(|name| self.qualified(first, name, None))
            } else if crate::hir::ReceivingForm::of(&first.text).is_some()
                || names_a_parameter_around(body, node.term, &first.text)
            {
                // SVC-16 item 1, LEX-10: a bare receiving form calls
                // no channel by that name, whatever else binds it.
                None
            } else {
                self.lookup(first, None)
            };
            let channel = matches!(&binding, Some(Binding::Declarations { module, declarations })
            if declarations.iter().any(|&index| {
                self.program.modules[*module].declarations[index].kind
                    == DeclarationKind::Interface(InterfaceKind::Channel)
            }));
            if channel {
                found.push(HeldName {
                    token: first.clone(),
                    path: identifiers(path).cloned().collect(),
                    served: false,
                });
            }
        }
        self.diagnostics.truncate(before);
        self.frames = frames;
        self.search = search;
        found
    }

    /// Binds generic names and resolves their types. The caller walks their
    /// defaults in the same UNIT-7 scope as the declaration's other defaults.
    fn generic_params(&mut self) -> Vec<Use> {
        let store = self.store;
        let generics = &store.owner(self.owner()).declaration.generics;
        // GEN-1: "Generic scope covers the whole declaration", the
        // generic parameters themselves included. Every name is bound
        // before any type is read, so that in `<const N: T, T>` the
        // type of `N` finds the `T` written after it.
        for parameter in generics {
            if let Some(name) = parameter.parameter_name() {
                self.bind(parameter.at, name, LocalKind::GenericParameter);
            }
        }
        let within = Within {
            generic_parameter: true,
            ..Within::default()
        };
        let mut defaults = Vec::new();
        for parameter in generics {
            if let Some(annotation) = parameter.annotation {
                self.walk(annotation, Parent::Other, within);
            }
            defaults.extend(parameter.default);
        }
        defaults
    }

    fn structure(&mut self, declaration: usize) {
        let store = self.store;
        let body = store.owner(self.owner());
        self.frames.push(Frame::default());
        let mut defaults = self.generic_params();
        // UNIT-7: a default is resolved "excluding ... the struct's
        // instance fields". A field's name is the first identifier of its
        // member; `time` may be one (LEX-9) and is no name to look up.
        let fields: Vec<&TokenSite> = body
            .declaration
            .members
            .iter()
            .filter_map(|member| origin_identifiers(body.origin(member.at)).next())
            .collect();
        for &(slot, root) in &body.roots {
            match slot {
                Slot::GenericType(_) | Slot::GenericDefault(_) => {}
                Slot::MemberValue(_) => defaults.push(root),
                Slot::Requires => {
                    let within = Within {
                        requires: true,
                        ..Within::default()
                    };
                    self.walk(root, Parent::Other, within);
                }
                _ => self.walk(root, Parent::Other, Within::default()),
            }
        }
        if !defaults.is_empty() {
            for name in fields {
                let at = self.at(name);
                self.hide(&name.text, at, "a field of the same struct");
            }
            // UNIT-7: a field a parent declares is an instance field of
            // the struct too, even when the struct does not write it
            // again.
            self.hide_inherited_fields(declaration);
        }
        for default in defaults {
            let generic = body.declaration.generics.iter().any(|generic| {
                generic
                    .default
                    .is_some_and(|written| written.term == default.term)
            });
            let within = Within {
                generic_parameter: generic,
                ..Within::default()
            };
            self.walk(default, Parent::Other, within);
        }
        self.hidden = HashMap::new();
        self.frames.pop();
    }

    /// UNIT-7: a default being resolved may not read `name`, declared at
    /// `at`. The first declaration given of a name is the one a report
    /// points at.
    fn hide(&mut self, name: &'a str, at: Location, what: &'static str) {
        self.hidden.entry(name).or_insert(Hidden { at, what });
    }

    /// UNIT-7: hides the fields a struct of this module has through its
    /// parents. A parent is followed by the name written in its struct
    /// bases, resolved as the name pass resolves a written type name in
    /// the file that declares it, so a chain through other modules is
    /// followed too.
    ///
    /// The field that is hidden for a name is the first in the struct's
    /// line ([`StructLines`]): its bases in order, each with what is above
    /// it before the next. The structs under one parent share that line.
    fn hide_inherited_fields(&mut self, declaration: usize) {
        // Taken out while the closure below has the rest of the resolver.
        let mut lines = std::mem::take(&mut self.struct_lines);
        let structure = (self.index, declaration);
        lines.follow(structure, |id| {
            let fields = self.written_fields(id);
            let written = Written {
                has_fields: !fields.is_empty(),
                parents: self.parent_structs(id),
            };
            self.struct_fields.insert(id, fields);
            written
        });
        for id in lines.line(structure) {
            // The struct's own fields are hidden already, as its own.
            for &(name, at) in &self.struct_fields[&id] {
                self.hidden.entry(name).or_insert(Hidden {
                    at,
                    what: "an inherited field of the struct",
                });
            }
        }
        self.struct_lines = lines;
    }

    /// The name of each field the own members of the struct at `id` write,
    /// in order.
    fn written_fields(&self, id: StructId) -> Vec<(&'a str, Location)> {
        let (module, declaration) = id;
        let (program, store) = (self.program, self.store);
        let declared = &program.modules[module].declarations[declaration];
        let Some(owner) = declared.owner else {
            return Vec::new();
        };
        let file = program.modules[module].files[declared.file].file;
        let body = store.owner(owner);
        // A field's name is the first identifier of its member; `time`
        // may be one (LEX-9) and is no name to look up.
        body.declaration
            .members
            .iter()
            .filter_map(|member| origin_identifiers(body.origin(member.at)).next())
            .map(|name| (&*name.text, Location::new(file, name.span)))
            .collect()
    }

    /// The struct declarations a struct's written bases name.
    fn parent_structs(&self, id: (usize, usize)) -> Vec<(usize, usize)> {
        let (module, declaration) = id;
        let declared = &self.program.modules[module].declarations[declaration];
        if declared.kind != DeclarationKind::Struct {
            return Vec::new();
        }
        let Some(owner) = declared.owner else {
            return Vec::new();
        };
        let body = self.store.owner(owner);
        let generics: Vec<&str> = body
            .declaration
            .generics
            .iter()
            .filter_map(Binder::parameter_name)
            .map(|name| &*name.text)
            .collect();
        body.roots
            .iter()
            .filter(|(slot, _)| matches!(slot, Slot::Base(_)))
            .filter_map(|&(_, base)| base_path(body, base))
            .flat_map(|path| {
                self.base_structs(
                    module,
                    declared.file,
                    declared.test_owner,
                    declared.test_only,
                    &generics,
                    path,
                )
            })
            .collect()
    }

    /// The struct declarations a written base type names, resolved as
    /// UNIT-10 resolves an ordinary written type name: a generic
    /// parameter of the declaring struct first, then the file's import,
    /// the enclosing test's scope, the module, then the prelude.
    #[allow(clippy::too_many_arguments)]
    fn base_structs(
        &self,
        module: usize,
        file: usize,
        test_owner: Option<usize>,
        in_test: bool,
        generics: &[&str],
        base: &[TokenSite],
    ) -> Vec<(usize, usize)> {
        let Some(name) = name_token(base) else {
            return Vec::new();
        };
        let name = &*name.text;
        let declared = &self.program.modules[module];
        let found: Vec<(usize, usize)> = if is_qualified(base) {
            let Some(alias) = identifiers(base).next() else {
                return Vec::new();
            };
            // A generic parameter of the struct binds the qualifier.
            if generics.contains(&&*alias.text) {
                return Vec::new();
            }
            let Some(import) = declared.files[file].alias(&alias.text) else {
                return Vec::new();
            };
            let Some(target) = import.module else {
                return Vec::new();
            };
            self.public(target, name)
                .into_iter()
                .map(|declaration| (target, declaration))
                .collect()
        } else if generics.contains(&name) {
            // The struct's own generic parameter is no parent.
            Vec::new()
        } else if let Some(import) = declared.files[file].import(name) {
            if import.kind == ImportKind::Alias {
                return Vec::new();
            }
            let Some(target) = import.module else {
                return Vec::new();
            };
            self.public(target, name)
                .into_iter()
                .map(|declaration| (target, declaration))
                .collect()
        } else if let Some(bound) = test_owner
            .and_then(|test| declared.tests.get(test))
            .and_then(|test| test.scope.get(name))
        {
            bound
                .iter()
                .map(|&declaration| (module, declaration))
                .collect()
        } else if let Some(bound) = declared.scope.get(name) {
            bound
                .iter()
                .copied()
                // TST-2: production cannot name a test-only declaration.
                .filter(|&declaration| in_test || !declared.declarations[declaration].test_only)
                .map(|declaration| (module, declaration))
                .collect()
        } else if let Some(core) = self.program.core().filter(|&core| core != module) {
            self.public(core, name)
                .into_iter()
                .map(|declaration| (core, declaration))
                .collect()
        } else {
            Vec::new()
        };
        found
            .into_iter()
            .filter(|&(module, declaration)| {
                self.program.modules[module].declarations[declaration].kind
                    == DeclarationKind::Struct
            })
            .collect()
    }

    // ---- Walking ----

    /// Walks one use: binds what it declares, looks up what it uses.
    ///
    /// This function calls itself once for every level of the tree, so
    /// what it keeps on the call stack is paid for at every level. It
    /// asks for more stack first when the nesting is deep, and only
    /// chooses: the work of each kind of term is in a function of its
    /// own, whose locals are on the stack only while that term is being
    /// read. `inline(never)` on those keeps an optimising build from
    /// folding them back in.
    fn walk(&mut self, at: Use, parent: Parent, within: Within) {
        let program = self.program;
        grow_stack(&program.tuning, || self.dispatch(at, parent, within));
    }

    fn dispatch(&mut self, at: Use, parent: Parent, within: Within) {
        let store = self.store;
        let body = store.owner(self.owner());
        // Parentheses group (EXPR-1): what stands directly inside them is
        // inside them, and what looks through them still sees its place.
        let parent = if matches!(
            self.form(at),
            WrittenForm::Paren | WrittenForm::ConstraintParen
        ) {
            match parent {
                Parent::GroupedCallee | Parent::QuantifierDomain | Parent::PackPlace => parent,
                _ => Parent::Other,
            }
        } else {
            parent
        };
        let at = self.chosen(at, within);
        if body.limited_choices.contains(&at.term) {
            self.diagnostics.emit(
                crate::local_error(
                    Category::Type,
                    codes::local::CHOICE_LIMIT,
                    Location::new(self.file_id, body.origin(at.at).span),
                    "too many overlapping generic or comparison readings in one expression"
                        .to_string(),
                    "GEN-14",
                )
                .with_note("separate the expressions or put spaces around comparison operators"),
            );
            return;
        }
        match body.term(at.term) {
            Term::Atom(_) => {}
            Term::Ref(_) => self.reference(at, parent, within),
            Term::Apply { head, inputs } => self.apply(at.term, head, inputs, parent, within),
            Term::Region { .. } => {
                // CTRL-10: only a written block establishes a block scope.
                if self.term_form(at.term) == WrittenForm::Block {
                    self.block(at, parent == Parent::TestBlock, within);
                } else {
                    self.region(at, false, within);
                }
            }
            Term::Bind { binder } => self.local(binder, binder.annotation, binder.default, within),
            Term::Lambda {
                params,
                result,
                body: inner,
            } => self.function_expression(params, *result, *inner, within),
            Term::Select { subject, arms } => self.select(*subject, arms, within),
            Term::Iterate {
                kind,
                domain,
                binders,
                body: inner,
                collect,
            } => self.iterate(
                at.term, *kind, *domain, binders, *inner, *collect, parent, within,
            ),
            Term::Leave { value, .. } => {
                if let Some(value) = value {
                    self.walk(*value, Parent::Other, within);
                }
            }
            Term::Gap { surviving } => {
                for &part in surviving {
                    self.walk(part, Parent::Other, within);
                }
            }
        }
    }

    /// A reference: looked up as how it was written says.
    #[inline(never)]
    fn reference(&mut self, at: Use, parent: Parent, within: Within) {
        let term = at.term;
        if self.publish_guard(term).is_some() {
            return;
        }
        let store = self.store;
        let body = store.owner(self.owner());
        let Term::Ref(NameKey::Lexical(path)) = body.term(term) else {
            return;
        };
        // GEN-14: the comparison can reuse a type operand's term for
        // a value name. Its first parent belongs to the other reading.
        let inner = crate::body::walk::ungrouped(body, at);
        let named = if body.comparison_origin(inner.at) && inner.at != body.term_site(term) {
            Named::Expression
        } else {
            reference_class(body, term)
        };
        let key = self.term_key(term);
        self.name_use(WrittenName {
            named,
            path,
            key,
            parent,
            within,
        });
    }

    /// The name a construct writes for itself: a construction's, a
    /// reference's, a constraint call's or an instantiation's.
    fn own_name(&mut self, callee: Use, named: Named, parent: Parent, within: Within) {
        let store = self.store;
        let body = store.owner(self.owner());
        let Term::Ref(NameKey::Lexical(path)) = body.term(callee.term) else {
            // A builtin keyword, or a name the parser could not read.
            return;
        };
        let key = self.term_key(callee.term);
        self.name_use(WrittenName {
            named,
            path,
            key,
            parent,
            within,
        });
    }

    /// A use of a name: resolved, unless a default reads it as a type
    /// (UNIT-7, GEN-14).
    fn name_use(&mut self, name: WrittenName<'_>) -> Option<Binding> {
        match self.default_type_name(&name) {
            Some(binding) => binding,
            None => self.name_of(&name),
        }
    }

    /// An application: its callee or operands, each with its place.
    #[inline(never)]
    fn apply(
        &mut self,
        term: TermId,
        head: &Head,
        inputs: &[Input],
        parent: Parent,
        within: Within,
    ) {
        let form = self.term_form(term);
        match head {
            Head::Callable(callee) => {
                match form {
                    // FN-17, GEN-10: a bare callee and a grouped one have different lookup contexts.
                    WrittenForm::Call => {
                        let view = parent == Parent::QuantifierDomain;
                        let callee_parent = match self.form(*callee) {
                            WrittenForm::Name => Parent::Callee { call: term, view },
                            WrittenForm::Paren
                                if self.term_form(callee.term) == WrittenForm::Name =>
                            {
                                Parent::GroupedCallee
                            }
                            _ => Parent::Other,
                        };
                        self.walk(*callee, callee_parent, within);
                    }
                    // GEN-14, GEN-14c: even a call with no comparison
                    // inside its list can decide the enclosing closer.
                    WrittenForm::TypedConstructor | WrittenForm::UndecidedConstructor => {
                        match self.publish_guard(callee.term) {
                            // UNIT-10: an unresolved guard hides only this run.
                            Some(None) => return,
                            Some(Some(_)) => (),
                            None => {
                                let named = if form == WrittenForm::TypedConstructor {
                                    Named::Constructor
                                } else {
                                    Named::Undecided
                                };
                                self.own_name(*callee, named, parent, within)
                            }
                        }
                    }
                    // SVC-11 item 9: the adaptor is named as any
                    // declaration is.
                    WrittenForm::BindTarget => {
                        self.own_name(*callee, Named::Reference, parent, within)
                    }
                    // `delta<T>(…)`, `error(…)` and the `arg_keys`
                    // of a pack-key membership name a form, and nothing
                    // the scope binds.
                    _ => {}
                }
                self.arguments(inputs, within);
            }
            Head::Identity(_) => {
                self.inputs(inputs, within);
                // GEN-14: a written comparison may be a malformed application.
                self.check_application(term);
            }
            Head::Primitive(primitive) => match primitive {
                Primitive::Specialize => {
                    let named = if inputs
                        .first()
                        .is_some_and(|input| input.mode == crate::body::terms::ReadMode::Type)
                    {
                        Named::Type { arguments: true }
                    } else {
                        Named::Reference
                    };
                    for input in inputs {
                        match input.role {
                            InputRole::Operand(Operand::Callee) => {
                                self.own_name(input.value, named, parent, within)
                            }
                            _ => self.argument(input, within),
                        }
                    }
                }
                Primitive::Instantiate => {
                    for input in inputs {
                        match input.role {
                            InputRole::Operand(Operand::Target) => {
                                self.own_name(input.value, Named::Instantiation, parent, within)
                            }
                            _ => self.argument(input, within),
                        }
                    }
                }
                Primitive::Type(TypeConstructor::Function(_)) => {
                    self.check_function_type_names(inputs);
                    self.inputs(inputs, within);
                }
                // `Ps[arg]` in a type: both names are looked up (GEN-17).
                Primitive::Type(TypeConstructor::PackMember) => {
                    self.pack_member(term, inputs);
                }
                Primitive::Predicate(Predicate::Call) => {
                    for input in inputs {
                        match input.role {
                            InputRole::Operand(Operand::Callee) => self.own_name(
                                input.value,
                                Named::ConstraintCall { call: term },
                                parent,
                                within,
                            ),
                            _ => self.input(input, within),
                        }
                    }
                }
                // EXPR-9, TYPE-5: only a keyed brace entry may supply a field label.
                Primitive::Aggregate(_) if form == WrittenForm::Keyed => {
                    for input in inputs {
                        self.entry(input, within, |resolver, entry, within| {
                            resolver.walk(entry.value, Parent::KeyedEntry, within);
                        });
                    }
                }
                Primitive::Aggregate(_)
                    if form == WrittenForm::SequencePair && parent == Parent::KeyedEntry =>
                {
                    for input in inputs {
                        let place = match input.role {
                            InputRole::Operand(Operand::Key) => Parent::KeyedKey,
                            _ => Parent::Other,
                        };
                        self.walk(input.value, place, within);
                    }
                }
                // A pack's `for f` is read with the callable's parameters
                // bound (FN-8), not where its type is.
                Primitive::Type(TypeConstructor::Pack) => {
                    for input in inputs {
                        if !matches!(
                            input.role,
                            InputRole::Operand(Operand::For | Operand::Excluded)
                        ) {
                            self.input(input, within);
                        }
                    }
                }
                Primitive::Store => self.store(inputs, within),
                Primitive::Capability => self.inject(inputs, parent == Parent::LeadingStep, within),
                _ => self.inputs(inputs, within),
            },
        }
    }

    /// A function type has a signature's parameter names without lexical
    /// bindings. Each written name must be unique (FN-17, UNIT-5).
    fn check_function_type_names(&mut self, inputs: &[Input]) {
        use std::collections::hash_map::Entry;

        let mut names = HashMap::new();
        for input in inputs {
            let InputRole::Param(Some(name), _) = &input.role else {
                continue;
            };
            let at = self.at(name);
            match names.entry(name.text.as_ref()) {
                Entry::Vacant(entry) => {
                    entry.insert(at);
                }
                Entry::Occupied(entry) => {
                    self.diagnostics.emit(
                        error(
                            Category::Name,
                            codes::NAME_DUPLICATE,
                            at,
                            format!(
                                "`{}` is already a parameter of this function type",
                                name.text
                            ),
                            "UNIT-5",
                        )
                        .with_related(*entry.get(), "first named here"),
                    );
                }
            }
        }
    }

    /// The inputs of an application, in written order.
    fn inputs(&mut self, inputs: &[Input], within: Within) {
        for input in inputs {
            self.entry(input, within, Self::input);
        }
    }

    /// GEN-14: decide an entry at its own guard before assigning a
    /// position to each selected input. Only the chosen arm is visited.
    fn entry(&mut self, input: &Input, within: Within, visit: fn(&mut Self, &Input, Within)) {
        let term = input.value.term;
        let store = self.store;
        let body = store.owner(self.owner());
        if let Some((arms, entries)) = body.entry_choice(term)
            && let Match::Static(StaticChoice::Constructor { guard, lambdas }) = &arms[0].test
        {
            if self.undecided(term, *guard, lambdas, arms[0].at, within) == Some(false) {
                for entry in entries {
                    visit(self, entry, within);
                }
            } else {
                let constructor = Input {
                    value: arms[0].body,
                    ..input.clone()
                };
                visit(self, &constructor, within);
            }
        } else {
            visit(self, input, within);
        }
    }

    /// One input, with the place its role gives it.
    fn input(&mut self, input: &Input, within: Within) {
        let parent = match input.role {
            InputRole::Spread => Parent::PackPlace,
            _ => Parent::Other,
        };
        self.walk(input.value, parent, within);
    }

    /// The inputs of a call, a construction or a specialization, in
    /// written order: a generic input is written in its `<…>`.
    fn arguments(&mut self, inputs: &[Input], within: Within) {
        for input in inputs {
            self.entry(input, within, Self::argument);
        }
    }

    /// One input of a call, a construction or a specialization.
    fn argument(&mut self, input: &Input, within: Within) {
        if input.role == InputRole::Generic {
            self.walk(input.value, Parent::GenericArgument, within);
        } else {
            self.input(input, within);
        }
    }

    /// `Ps[arg]` in a type position (GEN-17): each name it writes is
    /// looked up, the pack's and the key's.
    fn pack_member(&mut self, term: TermId, inputs: &[Input]) {
        let store = self.store;
        let body = store.owner(self.owner());
        let origin = body.origin(body.term_site(term));
        let references: Vec<TermId> = inputs
            .iter()
            .filter(|input| matches!(body.term(input.value.term), Term::Ref(_)))
            .map(|input| input.value.term)
            .collect();
        for (position, name) in origin_identifiers(origin).enumerate() {
            let key = references
                .get(position)
                .map(|&reference| self.term_key(reference));
            self.lookup(name, key);
        }
    }

    /// `place = value` or `place op= value`: the place once, then what is
    /// written to it. A compound update reads the place it writes, one
    /// term, which is resolved once (EXPR-15).
    fn store(&mut self, inputs: &[Input], within: Within) {
        let store = self.store;
        let body = store.owner(self.owner());
        let mut place = None;
        for input in inputs {
            match input.role {
                InputRole::Operand(Operand::Place) => {
                    place = Some(input.value.term);
                    self.walk(input.value, Parent::Other, within);
                }
                InputRole::Operand(Operand::Value) => match body.term(input.value.term) {
                    // EXPR-15: visit the shared place once in a written update.
                    Term::Apply { inputs: update, .. }
                        if input.value.at == body.term_site(input.value.term)
                            && self.term_form(input.value.term) == WrittenForm::Assign =>
                    {
                        for operand in update {
                            if Some(operand.value.term) != place
                                || operand.role != InputRole::Operand(Operand::Left)
                            {
                                self.input(operand, within);
                            }
                        }
                    }
                    _ => self.walk(input.value, Parent::Other, within),
                },
                _ => self.input(input, within),
            }
        }
    }

    /// `let`, `var`, `state` or `cache`.
    #[inline(never)]
    fn local(
        &mut self,
        binder: &Binder,
        annotation: Option<Use>,
        init: Option<Use>,
        within: Within,
    ) {
        // The initialiser first: `let x = x` does not read itself
        // (UNIT-6: a local is visible after it is declared).
        if let Some(annotation) = annotation {
            self.walk(annotation, Parent::Other, within);
        }
        if let Some(init) = init {
            let parent = if binder.policy == Policy::Let {
                Parent::PackPlace
            } else {
                Parent::Other
            };
            self.walk(init, parent, within);
        }
        let kind = match binder.policy {
            Policy::Var => LocalKind::Var,
            Policy::State => LocalKind::State,
            Policy::Cache => LocalKind::Cache,
            _ => LocalKind::Let,
        };
        if let Some(name) = binder.parameter_name() {
            self.bind(binder.at, name, kind);
        }
    }

    /// `inject out, clock`, or `inject run_config{length: 3s}`: what a
    /// configuration in braces holds is read before the names are bound
    /// (RUN-6), as the value code of the statements before. Braces that
    /// are rejected, after any other capability (`inject.configuration`)
    /// or after a `run_config` where it has no place (`inject.position`),
    /// are not read (ERR-9): what they name is not looked up.
    #[inline(never)]
    fn inject(&mut self, inputs: &[Input], leads: bool, within: Within) {
        let store = self.store;
        let body = store.owner(self.owner());
        // TST-17: an integration test injects it "before its other
        // statements"; an application anywhere before its run statement.
        let placed = self.configures && (!self.in_test || leads);
        let mut names: Vec<(OriginId, &TokenSite)> = Vec::new();
        // Each configuration follows the binder of the name it was written
        // after, and is read or not by that name.
        let mut after_run_config = false;
        for input in inputs {
            if input.role != InputRole::Binder {
                if placed && after_run_config {
                    self.input(input, within);
                }
                continue;
            }
            let Term::Bind { binder, .. } = body.term(input.value.term) else {
                continue;
            };
            after_run_config = binder
                .name
                .as_ref()
                .is_some_and(|name| &*name.text == RUN_CONFIG);
            if let Some(name) = binder.name.as_ref() {
                names.push((binder.at, name));
            }
        }
        for (origin, name) in names {
            // TIME-8: "`inject` names no other."
            if !INJECTABLES.contains(&&*name.text) {
                self.diagnostics.emit(
                    error(
                        Category::Injectable,
                        codes::INJECT_UNKNOWN_CAPABILITY,
                        self.at(name),
                        format!("`{}` is not a capability", name.text),
                        "TIME-8",
                    )
                    .with_note(format!(
                        "`inject` names one of `{}`",
                        INJECTABLES.join("`, `")
                    )),
                );
            } else if &*name.text == BUFFER_POOL
                && self.program.core().is_some()
                && self.program.buffer_pool_type().is_none()
            {
                // TIME-13 is later than the pin of core. A capability with
                // no type would be of any (hgl_core#825).
                self.diagnostics.emit(
                    error(
                        Category::Injectable,
                        codes::INJECT_UNKNOWN_CAPABILITY,
                        self.at(name),
                        format!("`{BUFFER_POOL}` is not a capability yet"),
                        "TIME-8",
                    )
                    .with_note("core declares no `BufferPool`"),
                );
            }
            // It is bound all the same, so that its uses find it.
            self.bind(origin, name, LocalKind::Inject(Injectable::of(&name.text)));
        }
    }

    /// An if or switch after static GEN-14 selections have been followed.
    #[inline(never)]
    fn select(&mut self, subject: Option<Use>, arms: &[crate::body::terms::Arm], within: Within) {
        if let Some(subject) = subject {
            self.walk(subject, Parent::Other, within);
        }
        for arm in arms {
            if let Match::Boolean(test) | Match::Label(test) = &arm.test {
                self.walk(*test, Parent::Other, within);
            }
            self.walk(arm.body, Parent::Other, within);
        }
    }

    /// Follow the static selections before inspecting a call form.
    /// Keep the enclosing context, including quantifiers and pack loops.
    fn chosen(&mut self, mut at: Use, within: Within) -> Use {
        let body = self.store.owner(self.owner());
        while let Term::Select { arms, .. } = body.term(at.term)
            && let Some(Match::Static(StaticChoice::Constructor { guard, lambdas })) =
                arms.first().map(|arm| &arm.test)
        {
            // A limited domain still has a loop body. Leave the
            // diagnostic to dispatch when it walks this slot.
            if body.limited_choices.contains(&at.term) {
                break;
            }
            // UNIT-10: a split in an argument can put its selection
            // on the unresolved application itself. Reach the original
            // Apply to publish its guard without looking into its inputs.
            let slot = body.term_site(at.term);
            if self
                .guards
                .values()
                .any(|pending| pending.run == slot && pending.decision.constructor.is_none())
            {
                at = arms[0].body;
                continue;
            }
            let constructor = self.undecided(at.term, *guard, lambdas, arms[0].at, within);
            at = arms[usize::from(constructor == Some(false))].body;
        }
        at
    }

    /// Flush the guard at its written position. An unbound guard
    /// still has a decision record but no binding (UNIT-10).
    fn publish_guard(&mut self, term: TermId) -> Option<Option<bool>> {
        let guard = self.guards.remove(&self.term_key(term))?;
        if let Some(name) = guard.prelude
            && !self.prelude.iter().any(|known| known.name == name.name)
        {
            self.prelude.push(name);
        }
        for report in guard.reports {
            self.diagnostics.emit(report);
        }
        let constructor = guard.decision.constructor;
        self.decisions.push(guard.decision);
        Some(constructor)
    }

    /// `name<...>(...)` that reads two ways (GEN-14). Resolution decides
    /// once, for the selection's term: a reserved call name is the
    /// form; otherwise the name's binding decides, and an unresolved
    /// name gives no decision.
    #[inline(never)]
    fn undecided(
        &mut self,
        term: TermId,
        callee: Use,
        lambdas: &[TermId],
        run: crate::body::OriginId,
        within: Within,
    ) -> Option<bool> {
        let body = self.store.owner(self.owner());
        // FN-10, FN-14: a comma can carry the selection past an arrow.
        // Account for that function's parameters and capture boundary
        // during lookahead. The real walk checks the binders once.
        let depth = self.frames.len();
        for &lambda in lambdas.iter().rev() {
            let Term::Lambda { params, .. } = body.term(lambda) else {
                continue;
            };
            let mut frame = Frame {
                lambda: true,
                ..Frame::default()
            };
            for parameter in params {
                if let Some(name) = parameter.parameter_name()
                    && !self
                        .frames
                        .iter()
                        .any(|scope| scope.bound.contains_key(&*name.text))
                {
                    // UNIT-12: keep the same binder site as bind(). The
                    // ordinary walk records the hidden declaration once.
                    let hidden = self.hidden_callable(&name.text).map(|_| Site {
                        owner: self.owner(),
                        origin: parameter.at,
                    });
                    frame.bound.entry(name.text.to_string()).or_insert((
                        self.at(name),
                        hidden,
                        LocalKind::Parameter,
                    ));
                }
            }
            self.frames.push(frame);
        }
        let before = self.diagnostics.len();
        let known = self.prelude.len();
        let binding = self.own_name_binding(callee, within);
        let prelude = if self.prelude.len() > known {
            self.prelude.pop()
        } else {
            None
        };
        self.frames.truncate(depth);
        let reports = self.diagnostics.as_slice()[before..].to_vec();
        self.diagnostics.truncate(before);
        // ERR-13 and TIME-9: a reserved call is still the form when
        // generic arguments are written. The typing pass reports those
        // arguments; the brackets do not become a comparison.
        let form = match body.term(callee.term) {
            Term::Ref(NameKey::Lexical(path)) => {
                !is_qualified(path)
                    && identifiers(path).next().is_some_and(|name| {
                        reserved_call(&name.text)
                            || (crate::hir::ReceivingForm::of(&name.text).is_some()
                                && self.in_adaptor_body(callee.term))
                    })
            }
            _ => false,
        };
        let constructor = if form {
            Some(true)
        } else {
            binding
                .map(|binding| self.is_generic_type(&binding) || self.is_generic_callable(&binding))
        };
        let decision = Decision {
            at: Location::new(self.file_id, body.origin(run).span),
            constructor,
        };
        self.guards.insert(
            self.term_key(callee.term),
            Guard {
                run,
                decision,
                prelude,
                reports,
            },
        );
        self.decided.insert(self.term_key(term), constructor);
        constructor
    }

    /// The binding of an undecided run's name.
    fn own_name_binding(&mut self, callee: Use, within: Within) -> Option<Binding> {
        let store = self.store;
        let body = store.owner(self.owner());
        let Term::Ref(NameKey::Lexical(path)) = body.term(callee.term) else {
            return None;
        };
        let key = self.term_key(callee.term);
        self.name_use(WrittenName {
            named: Named::Undecided,
            path,
            key,
            parent: Parent::Other,
            within,
        })
    }

    /// A region: its steps, then its tail. A test's block reads its
    /// leading `inject`s as the test's configuration (TST-17).
    fn region(&mut self, at: Use, test_block: bool, within: Within) {
        let store = self.store;
        let body = store.owner(self.owner());
        let Term::Region { steps, tail } = body.term(at.term) else {
            return;
        };
        let mut leading = test_block;
        for &step in steps.iter().chain(tail) {
            let parent = if leading {
                Parent::LeadingStep
            } else {
                Parent::Other
            };
            leading &= self.is_inject(step);
            self.walk(step, parent, within);
        }
    }

    /// The statements of a region in the scope around it: a native
    /// contract's, which has no block.
    fn statements(&mut self, at: Use) {
        if matches!(self.body().term(at.term), Term::Region { .. }) {
            self.region(at, false, Within::default());
        } else {
            self.walk(at, Parent::Other, Within::default());
        }
    }

    /// True when a statement is an `inject`.
    fn is_inject(&self, step: Use) -> bool {
        matches!(
            self.body().term(step.term),
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                ..
            }
        )
    }

    /// A block: "A block's scope is the scope around it plus its own
    /// bindings" (UNIT-12).
    ///
    /// "A `switch` case has no scope of its own: its statements bind in
    /// the block around the `switch`." So what a case declares is noted
    /// here, with the block's own statements.
    fn block(&mut self, at: Use, test_block: bool, within: Within) {
        let mut frame = Frame::default();
        self.declared_later(at, &mut frame);
        self.frames.push(frame);
        self.region(at, test_block, within);
        self.frames.pop();
    }

    /// Notes the names the statements of a region declare in its block:
    /// those of its `let`, `var`, `state`, `cache` and `inject`
    /// statements, and of the same under the cases of a `switch`.
    fn declared_later(&self, at: Use, frame: &mut Frame) {
        let store = self.store;
        let body = store.owner(self.owner());
        let Term::Region { steps, tail } = body.term(at.term) else {
            return;
        };
        for &step in steps.iter().chain(tail) {
            self.declared_step(step, frame);
        }
    }

    fn declared_step(&self, step: Use, frame: &mut Frame) {
        let body = self.body();
        let names: Vec<&TokenSite> = match body.term(statement(body, step).term) {
            Term::Bind { binder, .. }
                if matches!(
                    binder.policy,
                    Policy::Let | Policy::Var | Policy::State | Policy::Cache
                ) =>
            {
                binder
                    .name
                    .iter()
                    .filter(|name| name.is_identifier())
                    .collect()
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                inputs,
            } => inputs
                .iter()
                .filter_map(|input| match body.term(input.value.term) {
                    Term::Bind { binder, .. } => binder.name.as_ref(),
                    _ => None,
                })
                .collect(),
            Term::Select {
                subject: Some(_),
                arms,
            } => {
                for arm in arms {
                    self.declared_later(arm.body, frame);
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        for name in names {
            let at = self.at(name);
            frame.later.entry(name.text.to_string()).or_insert(at);
        }
    }

    /// An iteration: a `for`, a `while`, a comprehension or a quantifier.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn iterate(
        &mut self,
        term: TermId,
        kind: IterationKind,
        domain: Use,
        binders: &[Binder],
        body: Use,
        collect: CollectionMode,
        parent: Parent,
        within: Within,
    ) {
        // GEN-10, GEN-17, FN-19: inspect the selected call, including
        // its actual argument list, before classifying the domain.
        let domain = self.chosen(domain, within);
        match (kind, collect) {
            (IterationKind::While, _) => {
                self.walk(domain, Parent::Other, within);
                self.walk(body, Parent::Other, within);
            }
            (_, CollectionMode::Nothing) => self.for_statement(term, domain, binders, body, within),
            (_, CollectionMode::List | CollectionMode::Pack) => {
                self.comprehension(term, domain, binders, body, collect, parent, within);
            }
            (_, CollectionMode::All | CollectionMode::Any) => {
                self.each_constraint(domain, binders, body, within);
            }
        }
    }

    /// `for a, b in items { ... }`: the pattern's names are bound for the
    /// body, not for `items`.
    fn for_statement(
        &mut self,
        term: TermId,
        domain: Use,
        binders: &[Binder],
        body: Use,
        within: Within,
    ) {
        let owner = self.store.owner(self.owner());
        let mut kind = LocalKind::Iteration;
        // GEN-14: a rejected list may still look like an ordinary call.
        // Dispatch reports the limit without inspecting any arguments.
        if !owner.limited_choices.contains(&domain.term)
            && let Some((callee, name, inputs)) = arg_keys_call(owner, domain, true)
        {
            // UNIT-10, UNIT-2, GEN-17: only an absent name selects the
            // pack form. Publish that decision for the typing pass.
            let loop_key = self.term_key(term);
            let mut is_pack_loop = false;
            self.lookup_name(
                name,
                Some(self.term_key(callee)),
                MissingName::PackKeyLoop(loop_key, &mut is_pack_loop),
            );
            if is_pack_loop {
                kind = LocalKind::PackIterationKey;
                self.pack_key_arguments(inputs, within);
            } else {
                self.arguments(inputs, within);
            }
        } else {
            self.walk(domain, Parent::Other, within);
        }
        self.frames.push(Frame::default());
        for binder in binders {
            if let Some(name) = &binder.name {
                self.bind(binder.at, name, kind);
            }
        }
        self.walk(body, Parent::Other, within);
        self.frames.pop();
    }

    /// A loop's name is bound only in its entry expression (EXPR-17, FN-19).
    #[allow(clippy::too_many_arguments)]
    fn comprehension(
        &mut self,
        term: TermId,
        domain: Use,
        binders: &[Binder],
        entry: Use,
        collect: CollectionMode,
        parent: Parent,
        within: Within,
    ) {
        let pack = collect == CollectionMode::Pack;
        if pack && parent != Parent::PackPlace {
            let span = self.body().origin(self.body().term_site(term)).span;
            self.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                Location::new(self.file_id, span),
                "a pack loop must be bound with `let` or spread into a call".to_string(),
                "FN-19",
            ));
        }
        let mut kind = LocalKind::Iteration;
        let owner = self.store.owner(self.owner());
        if owner.limited_choices.contains(&domain.term) {
            self.walk(domain, Parent::Other, within);
        } else if pack && let Some((_, _, inputs)) = arg_keys_call(owner, domain, true) {
            kind = LocalKind::PackIterationKey;
            self.pack_key_arguments(inputs, within);
        } else {
            if pack {
                let span = self.body().origin(domain.at).span;
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    Location::new(self.file_id, span),
                    "a pack loop needs `arg_keys` of a type pack".to_string(),
                    "FN-19",
                ));
            }
            self.walk(domain, Parent::Other, within);
        }
        self.frames.push(Frame::default());
        // EXPR-17: the names are a `for` statement's: one, or two over a
        // dictionary.
        for binder in binders {
            if let Some(name) = &binder.name {
                self.bind(binder.at, name, kind);
            }
        }
        self.walk(entry, Parent::Other, within);
        self.frames.pop();
    }

    /// GEN-17: resolve the arguments of the pack form's call, whose
    /// configuration is excluded from the argument list.
    fn pack_key_arguments(&mut self, inputs: &[Input], within: Within) {
        for input in inputs {
            if !matches!(input.role, InputRole::Configuration(_)) {
                self.entry(input, within, Self::input);
            }
        }
    }

    /// `fn(x) => ...`: "An anonymous function's scope is the scope around
    /// it plus its parameters" (FN-14).
    fn function_expression(
        &mut self,
        params: &[Binder],
        result: Option<Use>,
        body: Use,
        within: Within,
    ) {
        self.frames.push(Frame {
            lambda: true,
            ..Frame::default()
        });
        for parameter in params {
            if let Some(annotation) = parameter.annotation {
                self.walk(annotation, Parent::Other, within);
            }
        }
        if let Some(result) = result {
            self.walk(result, Parent::Other, within);
        }
        for parameter in params {
            // FN-7: what recovery skipped between parameters names none.
            if let Some(name) = parameter.parameter_name() {
                self.bind_parameter(parameter, name, LocalKind::Parameter);
            }
        }
        self.walk(body, Parent::Other, within);
        self.frames.pop();
    }

    /// `each T in types(Ts) { numeric(T) }`: `T` is bound inside the
    /// braces.
    fn each_constraint(&mut self, domain: Use, binders: &[Binder], body: Use, within: Within) {
        let mut kind = LocalKind::GenericParameter;
        // What is iterated is outside the scope of the name.
        self.walk(domain, Parent::QuantifierDomain, within);
        let owner = self.store.owner(self.owner());
        if !owner.limited_choices.contains(&domain.term) {
            if arg_keys_call(owner, domain, false).is_some() {
                kind = LocalKind::PackKey;
            }
            self.field_view_form(domain);
            self.pack_view_form(domain);
        }
        self.frames.push(Frame::default());
        if let Some(binder) = binders.first()
            && let Some(name) = binder.name.as_ref()
        {
            self.bind(binder.at, name, kind);
        }
        self.walk(body, Parent::Other, within);
        self.frames.pop();
    }

    /// GEN-10: `field_types(S)` takes one type, positional and written as
    /// its name. Anything else rejects where the view is written: no
    /// argument, more than one, a labelled one, or one that is no name,
    /// parentheses included (`field_types.form`); a name that binds no
    /// type (`type.not_a_type`).
    fn field_view_form(&mut self, call: Use) {
        let Some((view, subject)) = self.view_call(self.store, call) else {
            return;
        };
        if &*view.text != FIELD_TYPES {
            return;
        }
        let Some((reference, subject)) = subject else {
            self.diagnostics.emit(crate::error(
                Category::Type,
                codes::FIELD_TYPES_FORM,
                self.at(view),
                "`field_types` takes one type, written as its name: `field_types(S)`".to_string(),
                "GEN-10",
            ));
            return;
        };
        let name = if is_qualified(subject) {
            identifiers(subject).last()
        } else {
            identifiers(subject).next()
        };
        let Some(name) = name else {
            return;
        };
        let at = self.at(name);
        // A name nothing binds has been reported.
        let Some(binding) = crate::lookup::binding_of(&self.bindings, self.owner(), reference)
        else {
            return;
        };
        let a_type = match binding {
            Binding::Local { at: declared, kind } => {
                *kind == LocalKind::GenericParameter && !self.value_or_pack(*declared)
            }
            Binding::Declarations {
                module,
                declarations,
            } => declarations.iter().any(|&declaration| {
                matches!(
                    self.program.modules[*module].declarations[declaration].kind,
                    DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
                )
            }),
        };
        if !a_type {
            self.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_NOT_A_TYPE,
                at,
                format!("`{}` is no type, and `field_types` takes one", name.text),
                "GEN-10",
            ));
        }
    }

    /// GEN-10: the name of the view `call` writes, called bare, with its one
    /// ordinary argument where that is written as a name: `S` of
    /// `field_types(S)`, `Ts` of `types(Ts)`. Never a spread.
    fn view_call<'s>(&self, store: &'s BodyStore, call: Use) -> Option<ViewCall<'s>> {
        let body = store.owner(self.owner());
        let Term::Apply {
            head: Head::Callable(callee),
            inputs,
        } = body.term(call.term)
        else {
            return None;
        };
        // GEN-10: the view must be written as a call with a bare callee.
        if self.term_form(call.term) != WrittenForm::Call || self.form(*callee) != WrittenForm::Name
        {
            return None;
        }
        let Term::Ref(NameKey::Lexical(path)) = body.term(callee.term) else {
            return None;
        };
        let view = identifiers(path).next().filter(|_| !is_qualified(path))?;
        // UNIT-10: a name the program binds is that declaration's call.
        if crate::lookup::binding_of(&self.bindings, self.owner(), *callee).is_some() {
            return None;
        }
        let arguments: Vec<&Input> = inputs
            .iter()
            .filter(|input| !matches!(input.role, InputRole::Configuration(_)))
            .collect();
        // EXPR-1: `types((Ts))` is `types(Ts)`. `field_types` takes the
        // bare name alone.
        let written = |value: Use| match &*view.text {
            FIELD_TYPES => value,
            _ => crate::body::walk::ungrouped(body, value),
        };
        let subject = match arguments.as_slice() {
            [argument]
                if body.origin(argument.at).form == WrittenForm::Arg
                    && argument.role == InputRole::Positional
                    && self.form(written(argument.value)) == WrittenForm::Name =>
            {
                let value = written(argument.value);
                match body.term(value.term) {
                    Term::Ref(NameKey::Lexical(path)) => Some((value, path.as_slice())),
                    _ => None,
                }
            }
            _ => None,
        };
        Some((view, subject))
    }

    /// Whether an argument of `call` is one the parser found missing.
    fn has_gap(&self, call: Use) -> bool {
        let body = self.store.owner(self.owner());
        let Term::Apply { inputs, .. } = body.term(call.term) else {
            return false;
        };
        inputs
            .iter()
            .any(|input| matches!(body.term(input.value.term), Term::Gap { .. }))
    }

    /// GEN-10a, GEN-17b: `types(Ts)` and `arg_keys(Ts)` are views of a type
    /// pack. The catalogue has no code of its own for another operand: it
    /// is reported as `arg_keys` in a body reports it (GEN-17).
    fn pack_view_form(&mut self, call: Use) {
        let Some((view, subject)) = self.view_call(self.store, call) else {
            return;
        };
        let rule = match &*view.text {
            "types" => "GEN-10",
            "arg_keys" => "GEN-17",
            _ => return,
        };
        let (at, message) = match subject {
            Some((reference, path)) => {
                let Some(name) = identifiers(path).last() else {
                    return;
                };
                match crate::lookup::binding_of(&self.bindings, self.owner(), reference) {
                    // A name nothing binds has been reported.
                    None => return,
                    Some(Binding::Local {
                        at,
                        kind: LocalKind::GenericParameter,
                    }) if self.generic_policy(*at) == Some(Policy::GenericPack) => return,
                    Some(_) => (
                        self.at(name),
                        format!(
                            "`{}` needs a type pack, and `{}` is not one",
                            view.text, name.text
                        ),
                    ),
                }
            }
            // The parser has reported what the list leaves out (ERR-9).
            None if self.has_gap(call) => return,
            None => (
                self.at(view),
                format!("`{}` takes a single type pack name", view.text),
            ),
        };
        self.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            message,
            rule,
        ));
    }

    /// GEN-10, GEN-13: whether the generic parameter declared at
    /// `declared`, of the owner being walked, is declared a value, `const
    /// N: i64`, or a type pack, `...Ts`: no one type `field_types` takes.
    fn value_or_pack(&self, declared: Location) -> bool {
        matches!(
            self.generic_policy(declared),
            Some(Policy::GenericPack | Policy::GenericValue)
        )
    }

    /// How the owner being walked declares its generic parameter at
    /// `declared`; `None` for a name a quantifier binds.
    fn generic_policy(&self, declared: Location) -> Option<Policy> {
        self.body()
            .declaration
            .generics
            .iter()
            .find(|generic| {
                generic
                    .parameter_name()
                    .is_some_and(|name| name.span == declared.span)
            })
            .map(|generic| generic.policy)
    }

    // ---- Binding ----

    /// A function-typed parameter cannot take the type query's name (UNIT-12).
    fn bind_parameter(&mut self, parameter: &Binder, name: &TokenSite, kind: LocalKind) {
        if name.text.as_ref() == "type"
            && parameter.annotation.is_some_and(|annotation| {
                let body = self.body();
                matches!(
                    body.term(own(body, annotation).term),
                    Term::Apply {
                        head: Head::Primitive(Primitive::Type(TypeConstructor::Function(_))),
                        ..
                    }
                )
            })
        {
            self.diagnostics.emit(error(
                Category::Name,
                codes::NAME_DUPLICATE,
                self.at(name),
                "a function-typed parameter cannot take the type query's name `type`".to_string(),
                "UNIT-12",
            ));
        }
        self.bind(parameter.at, name, kind);
    }

    /// Adds a binding if enclosing lexical scopes leave the name free (UNIT-12).
    fn bind(&mut self, origin: OriginId, token: &TokenSite, kind: LocalKind) {
        let name = &*token.text;
        let at = self.at(token);
        let innermost = self.frames.len().saturating_sub(1);
        if let Some(frame) = self.frames.last_mut() {
            frame.later.remove(name);
        }

        // SVC-43: the name stays the interface's, or the alias's, so it
        // is not bound. A parameter of an anonymous function is: nothing
        // in there assigns an output, and its uses are not reported too.
        if let Some(held) = self
            .held_names
            .iter()
            .find(|each| *each.token.text == *name)
        {
            let written = self.at(&held.token);
            let (what, related) = if held.served {
                ("the adaptor's `serves` is written with", "served here")
            } else {
                ("the adaptor calls a channel by", "called here")
            };
            self.diagnostics.emit(
                crate::local_error(
                    Category::Name,
                    codes::local::ADAPTOR_HIDES_SERVED,
                    at,
                    format!("`{name}` hides a name {what}"),
                    "SVC-43",
                )
                .with_related(written, related)
                .with_note(format!(
                    "{} of an adaptor takes another name",
                    kind.describe()
                )),
            );
            let inner = kind == LocalKind::Parameter && self.frames.len() > 1;
            if !inner {
                return;
            }
        }

        // ERR-13: "No declaration, import alias, parameter, or local
        // takes one of them (UNIT-12)".
        if RESULT_FORMS.contains(&name) {
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    at,
                    format!("`{name}` is the name of a result form, and nothing else takes it"),
                    "ERR-13",
                )
                .with_note(format!(
                    "{} takes none of `{}`",
                    kind.describe(),
                    RESULT_FORMS.join("`, `")
                )),
            );
        }
        if matches!(name, "scheduled" | "modified" | "valid") {
            self.diagnostics.emit(error(
                Category::Name,
                codes::NAME_DUPLICATE,
                at,
                format!("`{name}` names an activation form and cannot be bound here"),
                "UNIT-12",
            ));
            return;
        }

        // A binding of an enclosing block, function or declaration.
        let enclosing = self
            .frames
            .iter()
            .enumerate()
            .rev()
            .find_map(|(depth, frame)| frame.bound.get(name).map(|found| (depth, *found)));
        if let Some((depth, (first, _, first_kind))) = enclosing {
            // UNIT-5: "Duplicate ... parameter names ... or local
            // bindings in one scope are rejected."
            let rule = if depth == innermost {
                "UNIT-5"
            } else {
                "UNIT-12"
            };
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    at,
                    format!("`{name}` is already in scope"),
                    rule,
                )
                .with_related(
                    first,
                    format!("{} of that name is here", first_kind.describe()),
                ),
            );
            // The first keeps the name.
            return;
        }

        let mut hidden_site = None;
        if let Some(test_local) = self
            .test_declarations(name)
            .and_then(|bound| bound.first())
            .map(|&index| &self.module.declarations[index])
        {
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    at,
                    format!("`{name}` is already in scope"),
                    "UNIT-12",
                )
                .with_related(test_local.at, "declared in the enclosing test"),
            );
        } else if let Some(hidden) = self.hidden_callable(name) {
            let site = Site {
                owner: self.owner(),
                origin,
            };
            hidden_site = Some(site);
            self.hidden_callables
                .push((site, name.into(), token.span, hidden));
        }
        // FN-15, UNIT-12: a var parameter is mutable like a local var,
        // but binds for the whole body and gets no local hiding warning.
        if self.body().origin(origin).form != WrittenForm::Param {
            self.note_hidden_declaration(name, at, kind, hidden_site.is_some());
        }
        if let Some(frame) = self.frames.last_mut() {
            frame
                .bound
                .insert(name.to_string(), (at, hidden_site, kind));
        }
    }

    /// Keeps a local that hides a declaration, for its warning (UNIT-12). A
    /// use can stand before a local, and not before a binding of the whole
    /// body. A name the test itself declares is a duplicate.
    fn note_hidden_declaration(
        &mut self,
        name: &str,
        at: Location,
        kind: LocalKind,
        callable: bool,
    ) {
        if matches!(
            kind,
            LocalKind::Let
                | LocalKind::Var
                | LocalKind::State
                | LocalKind::Cache
                | LocalKind::Inject(_)
        ) && self.test_declarations(name).is_none()
            && let Some(hidden) = self.hidden_declaration(name)
        {
            self.hidden_declarations.push(HiddenDeclaration {
                owner: self.owner(),
                name: name.into(),
                at,
                hidden,
                callable,
            });
        }
    }

    /// The module, import or prelude name that a local hides, by where it is
    /// bound (UNIT-12).
    fn hidden_declaration(&self, name: &str) -> Option<Location> {
        let import = self.module.files[self.file].import(name);
        match import {
            Some(import) => Some(import.at),
            None => self.module_or_prelude(name).map(|declared| declared.at),
        }
    }

    /// The declaration of the module, or else of the prelude, that `name`
    /// is where nothing nearer binds it (UNIT-10, UNIT-11).
    fn module_or_prelude(&self, name: &str) -> Option<&crate::Declaration> {
        self.module
            .lookup(name)
            .find(|declared| self.in_test || !declared.test_only)
            .or_else(|| {
                let core = self.program.core().filter(|core| *core != self.index)?;
                self.program.modules[core]
                    .lookup(name)
                    .find(|declared| declared.is_public())
            })
    }

    /// A module, import or prelude callable that an ordinary binding hides.
    fn hidden_callable(&self, name: &str) -> Option<Location> {
        let declaration = if let Some(import) = self.module.files[self.file].import(name) {
            if import.kind == ImportKind::Alias {
                return None;
            }
            self.program.modules[import.module?]
                .lookup(name)
                .find(|declared| declared.is_public())
        } else {
            self.module_or_prelude(name)
        }?;
        names_callable(declaration.kind).then_some(declaration.at)
    }

    // ---- Looking up ----

    /// UNIT-7 excludes values. A type in the same scope has its ordinary
    /// binding; GEN-14 decides which reading of a lone generic argument
    /// is used. `Some` with what the name resolved to when the rule
    /// applies; `None` when it does not, and the name is resolved as
    /// usual.
    fn default_type_name(&mut self, node: &WrittenName<'_>) -> Option<Option<Binding>> {
        let Named::Type { arguments } = node.named else {
            return None;
        };
        if self.hidden.is_empty() {
            return None;
        }
        let first = node.identifiers().next()?;
        if !node.qualified() && &*first.text == "Type"
            || self
                .frames
                .iter()
                .rev()
                .any(|frame| frame.bound.contains_key(&*first.text))
            || !self.hidden.contains_key(&*first.text)
        {
            return None;
        }
        let _ = node.name_token()?;
        let ambiguous = !arguments && node.parent == Parent::GenericArgument;
        let before = self.diagnostics.len();
        let hidden = std::mem::take(&mut self.hidden);
        let binding = self.name_of(node);
        self.hidden = hidden;
        if ambiguous {
            let reports = self.diagnostics.as_slice()[before..].to_vec();
            self.diagnostics.truncate(before);
            if !reports.is_empty() {
                self.default_type_reports.insert(node.key, reports);
            }
            if let Some(report) = self.default_name_report(first) {
                self.contextual_type_reports.insert(node.key, vec![report]);
            }
        }
        Some(binding)
    }

    /// Resolves the name a use writes: its `alias::name`, or its first
    /// identifier.
    fn name_of(&mut self, node: &WrittenName<'_>) -> Option<Binding> {
        let key = Some(node.key);
        // EXPR-9, TYPE-5: an independently expected struct consumes this
        // word as a field label. Only a dictionary reads it as a name.
        if node.parent == Parent::KeyedKey && node.named == Named::Expression && !node.qualified() {
            let name = node.path.first()?;
            let before = self.diagnostics.len();
            let binding = self.lookup(name, key);
            let reports = self.diagnostics.as_slice()[before..].to_vec();
            self.diagnostics.truncate(before);
            if !reports.is_empty() {
                self.contextual_type_reports.insert(node.key, reports);
            }
            return binding;
        }
        // TYPE-18: a written type Type always names the descriptor. A lone
        // generic argument shares value/type syntax, however: GEN-14 chooses
        // its meaning once the target slot's kind is known. Record ordinary
        // lookup now, keeping its reports for the reader's value path.
        if let Named::Type { arguments } = node.named
            && !node.qualified()
            && node
                .identifiers()
                .next()
                .is_some_and(|name| &*name.text == "Type")
        {
            if node.parent == Parent::GenericArgument && !arguments {
                let name = node.identifiers().next()?;
                let before = self.diagnostics.len();
                let binding = self.lookup_name(name, key, MissingName::Form);
                let reports = self.diagnostics.as_slice()[before..].to_vec();
                self.diagnostics.truncate(before);
                if !reports.is_empty() {
                    self.contextual_type_reports.insert(node.key, reports);
                }
                return binding;
            }
            return None;
        }
        if node.qualified() {
            let mut names = node.identifiers();
            let alias = names.next()?;
            let name = names.next()?;
            return self.qualified(alias, name, key);
        }
        let name = node.identifiers().next()?;
        // ERR-13 and UNIT-10: result forms and the TIME-9 wake selector
        // keep their meaning when called, through grouping too (EXPR-1).
        let callee = node.is_callee() || node.parent == Parent::GroupedCallee;
        if reserved_call(&name.text) && callee {
            return None;
        }
        // SVC-16 item 1, LEX-10: "As the callee of a call in an adaptor's
        // body each name is its form, whatever else binds it."
        if crate::hir::ReceivingForm::of(&name.text).is_some()
            && node.is_callee()
            && self.in_adaptor_body(node.key.term())
        {
            return None;
        }
        // GEN-17: in a requirement `arg_keys(Ps)` is a language form.
        // The argument still uses normal name resolution.
        if &*name.text == "arg_keys"
            && node.named == Named::Expression
            && node.is_callee()
            && node.within.requires
        {
            return None;
        }
        // GEN-10: `field_types(S)` after the `in` of an `each` or an
        // `any` in a requirement is a language form. Its argument still
        // uses normal name resolution.
        if &*name.text == FIELD_TYPES
            && matches!(node.parent, Parent::Callee { view: true, .. })
            && node.within.requires
        {
            return None;
        }
        // GEN-18: law predicates name a compile-time language form.
        let predicate = match (node.named, node.parent) {
            (Named::ConstraintCall { call }, _) => self.law_predicate(call),
            (Named::Expression, Parent::Callee { call, .. }) => self.law_predicate(call),
            _ => None,
        };
        if predicate.is_some() {
            if node.within.requires {
                return self.lookup_name(name, key, MissingName::Form);
            }
            if node.within.generic_parameter {
                return None;
            }
        }
        // GEN-10: `types(Ts)` is a quantifier view and `schemas(pack)` is a
        // runtime-only borrowed view. UNIT-10 resolves ordinary bindings first
        // and requires them for bare uses of either name.
        let missing = match (&*name.text, node.parent) {
            ("types", Parent::Callee { view: true, .. }) if node.within.requires => {
                MissingName::PackView
            }
            ("schemas", Parent::Callee { .. } | Parent::GroupedCallee)
                if !node.within.requires && !node.within.generic_parameter =>
            {
                MissingName::PackView
            }
            // TIME-9, UNIT-10: only a call can be an endpoint operation.
            // A bare value must have a binding, even for `scheduled`.
            (name, _) if callee && EndpointOperation::language_form(name).is_some() => {
                MissingName::Form
            }
            _ => MissingName::Unknown,
        };
        self.lookup_name(name, key, missing)
    }

    /// True where `term` of this owner is in the body of an adaptor.
    fn in_adaptor_body(&self, term: TermId) -> bool {
        let body = self.store.owner(self.owner());
        body.declaration.role == OwnerRole::Adaptor && body.parents.root(term) == Some(Slot::Body)
    }

    /// A GEN-18 predicate of one bare function parameter, `associative(f)`
    /// or `commutative(f)`, the term `term` of this owner
    /// ([`predicate_term`]). Other call forms retain
    /// ordinary name resolution.
    fn law_predicate(&self, term: TermId) -> Option<(Law, String)> {
        predicate_term(self.store.owner(self.owner()), term)
    }

    /// The declarations in this test's scope that bind a name (TST-1, FN-4).
    fn test_declarations(&self, name: &str) -> Option<&[usize]> {
        self.module
            .tests
            .get(self.test_owner?)?
            .scope
            .get(name)
            .map(Vec::as_slice)
    }

    /// UNIT-10: resolves a name to its nearest binding in scope.
    fn lookup(&mut self, token: &TokenSite, key: Option<TermKey>) -> Option<Binding> {
        self.lookup_name(token, key, MissingName::Unknown)
    }

    /// Resolve ordinary bindings before considering a contextual form.
    fn lookup_name(
        &mut self,
        token: &TokenSite,
        key: Option<TermKey>,
        missing: MissingName<'_>,
    ) -> Option<Binding> {
        let name = &*token.text;
        let at = self.at(token);

        // A local, a parameter or a generic parameter, innermost first.
        let mut captured = false;
        let mut found = None;
        for frame in self.frames.iter().rev() {
            if let Some(&(bound, hidden_site, kind)) = frame.bound.get(name) {
                found = Some((bound, hidden_site, kind, captured));
                break;
            }
            // Past the frame of an anonymous function, a binding is one
            // of the function around it.
            captured |= frame.lambda;
        }
        if let Some((bound, hidden_site, kind, captured)) = found {
            // FN-14: "From the functions and blocks around it, its body
            // uses only parameters, generic parameters, `let` locals,
            // and iteration bindings."
            if captured && !kind.capture_allowed() {
                self.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::NAME_CAPTURED,
                        at,
                        format!(
                            "an anonymous function cannot use `{name}`, {} of the function around it",
                            kind.describe()
                        ),
                        "FN-14",
                    )
                    .with_related(bound, "declared here"),
                );
            }
            if let (Some(term_key), Some(site)) = (key, hidden_site) {
                self.hidden_callable_sites.insert(term_key, site);
            }
            return self.used(token, key, Binding::Local { at: bound, kind });
        }

        if self.reject_default_name(token) {
            return None;
        }

        // A `use` of the file (UNIT-2: imports bind in their own file).
        let import = self.module.files[self.file].import(name);
        if let Some(import) = import {
            if import.kind == ImportKind::Alias {
                self.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ALIAS_UNQUALIFIED,
                        at,
                        format!("`{name}` is a module alias and names nothing by itself"),
                        "UNIT-2",
                    )
                    .with_related(import.at, "the alias is declared here")
                    .with_note(format!("write `{name}::` and the name of a declaration")),
                );
                return None;
            }
            // An import that names nothing has been reported where it
            // stands.
            let target = import.module?;
            let declarations = self.public(target, name);
            if declarations.is_empty() {
                return None;
            }
            return self.used(
                token,
                key,
                Binding::Declarations {
                    module: target,
                    declarations,
                },
            );
        }

        if let Some(bound) = self.test_declarations(name) {
            let declarations = bound.to_vec();
            return self.used(
                token,
                key,
                Binding::Declarations {
                    module: self.index,
                    declarations,
                },
            );
        }

        // A declaration of the module.
        if let Some(bound) = self.module.scope.get(name) {
            let visible: Vec<usize> = bound
                .iter()
                .copied()
                .filter(|&index| self.in_test || !self.module.declarations[index].test_only)
                .collect();
            if visible.is_empty() {
                // TST-2: "Production cannot refer to test-only
                // declarations."
                let helper = &self.module.declarations[bound[0]];
                self.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::NAME_TEST_ONLY,
                        at,
                        format!("`{name}` is declared for tests and cannot be used here"),
                        "TST-2",
                    )
                    .with_related(helper.at, "declared here, in a test context"),
                );
            }
            let declarations = if visible.is_empty() {
                bound.clone()
            } else {
                visible
            };
            return self.used(
                token,
                key,
                Binding::Declarations {
                    module: self.index,
                    declarations,
                },
            );
        }

        // Earlier statements can still see a prelude name that a later
        // local would hide when declared (UNIT-6, UNIT-12).
        if let Some(core) = self.program.core()
            && core != self.index
        {
            let declarations = self.public(core, name);
            if !declarations.is_empty() {
                return self.used(
                    token,
                    key,
                    Binding::Declarations {
                        module: core,
                        declarations,
                    },
                );
            }
        }

        // UNIT-10, LEX-10, GEN-17b: an unbound arg_keys here is a pack
        // view, so a later local cannot turn it into a premature use.
        if let MissingName::PackKeyLoop(loop_key, matched) = missing {
            self.pack_key_loops.insert(loop_key);
            *matched = true;
            return None;
        }

        // UNIT-6: "Ordinary block locals become visible after
        // declaration."
        let later = self
            .frames
            .iter()
            .rev()
            .find_map(|frame| frame.later.get(name).copied());
        if let Some(later) = later {
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_USED_BEFORE_DECLARATION,
                    at,
                    format!("`{name}` is used before it is declared"),
                    "UNIT-6",
                )
                .with_related(later, "declared here"),
            );
            return None;
        }

        if matches!(missing, MissingName::Form) {
            return None;
        }

        // The prelude does not bind it, or the program has no module
        // `core`. See `Module::prelude_names`.
        if !self.prelude.iter().any(|known| known.name == name) {
            self.prelude.push(PreludeName {
                name: name.to_string(),
                at,
            });
        }
        // UNIT-10: "A name that none of these binds rejects
        // (`name.unknown`)." The prelude is core's module (UNIT-11): a
        // program that has none is no whole program, and what its
        // prelude would bind is not known.
        if self.program.core().is_some() && matches!(missing, MissingName::Unknown) {
            self.seek_name(token, key);
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_UNKNOWN,
                    at,
                    format!("nothing binds `{name}` here"),
                    "UNIT-10",
                )
                .seeking(name, Among::Scope),
            );
        }
        None
    }

    /// UNIT-7 rejects a formal or field name in a default before looking
    /// for the same name in the enclosing scope.
    fn reject_default_name(&mut self, token: &TokenSite) -> bool {
        if let Some(report) = self.default_name_report(token) {
            self.diagnostics.emit(report);
            return true;
        }
        false
    }

    fn default_name_report(&self, token: &TokenSite) -> Option<hgl_diagnostics::Diagnostic> {
        let name = &*token.text;
        let hidden = self.hidden.get(name)?;
        Some(
            error(
                Category::Name,
                codes::DEFAULT_FORMAL_ARGUMENT,
                self.at(token),
                format!("a default cannot read `{name}`, {}", hidden.what),
                "UNIT-7",
            )
            .with_related(hidden.at, "declared here"),
        )
    }

    /// UNIT-2: "an alias qualifies a public interface with
    /// `alias::name`."
    fn qualified(
        &mut self,
        alias: &TokenSite,
        name: &TokenSite,
        key: Option<TermKey>,
    ) -> Option<Binding> {
        let bound = self
            .frames
            .iter()
            .rev()
            .find_map(|frame| frame.bound.get(&*alias.text).copied());
        if bound.is_none() && self.reject_default_name(alias) {
            return None;
        }
        let import = self.module.files[self.file].alias(&alias.text);
        let Some(import) = import else {
            self.seek_alias(alias);
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::ALIAS_UNKNOWN,
                    self.at(alias),
                    format!("`{}` is not a module alias of this file", alias.text),
                    "UNIT-2",
                )
                .with_note(format!("declare one with `use <module> as {}`", alias.text))
                .seeking(&alias.text, Among::Scope),
            );
            return None;
        };
        if let Some((at, _, kind)) = bound {
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::ALIAS_UNKNOWN,
                    self.at(alias),
                    format!("`{}` does not name a module alias here", alias.text),
                    "UNIT-2",
                )
                .with_related(at, format!("{} hides the alias", kind.describe()))
                .with_related(import.at, "the alias is declared here"),
            );
            return None;
        }
        // An alias of a module that no file declares has been reported.
        let target = import.module?;
        let module = &self.program.modules[target];
        if module.lookup(&name.text).next().is_none() {
            self.seek_export(alias, name, key, target);
            self.diagnostics.emit(
                error(
                    Category::Name,
                    codes::IMPORT_UNKNOWN_NAME,
                    self.at(name),
                    format!("module `{}` declares no `{}`", module.path, name.text),
                    "UNIT-2",
                )
                .seeking(&name.text, Among::Scope),
            );
            return None;
        }
        let declarations = self.public(target, &name.text);
        if declarations.is_empty() {
            self.diagnostics.emit(
                error(
                    Category::Module,
                    codes::IMPORT_PRIVATE,
                    self.at(name),
                    format!("`{}` is private to module `{}`", name.text, module.path),
                    "UNIT-2",
                )
                .with_note(
                    "a function, a type, a constant or an operator is private unless marked `export` (UNIT-3)",
                ),
            );
            return None;
        }
        self.used(
            name,
            key,
            Binding::Declarations {
                module: target,
                declarations,
            },
        )
    }

    /// The positions of the public declarations of `name` in module
    /// `target`.
    fn public(&self, target: usize, name: &str) -> Vec<usize> {
        let module = &self.program.modules[target];
        module
            .scope
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&index| module.declarations[index].is_public())
            .collect()
    }

    // ---- The name that was probably meant ----

    /// In the second walk, finds the name in scope that `token`, which
    /// nothing binds, is near to. `key` is the reference's term.
    fn seek_name(&mut self, token: &TokenSite, key: Option<TermKey>) {
        let at = self.at(token);
        let Some(search) = self.search.as_ref().filter(|search| search.wants(at)) else {
            return;
        };
        let place = self.place_of(key);
        let words = place.words();
        let test = self.test_owner.and_then(|test| self.module.tests.get(test));
        let core = self.program.core().filter(|core| *core != self.index);
        let core = core.map(|core| &self.program.modules[core]);
        let bound = self.frames.iter().flat_map(|frame| frame.bound.keys());
        let imports = &self.module.files[self.file].imports;
        let candidates = bound
            .chain(imports.iter().map(|import| &import.name))
            .chain(test.into_iter().flat_map(|test| test.scope.keys()))
            .chain(self.module.scope.keys())
            .chain(core.into_iter().flat_map(|core| core.scope.keys()))
            .map(String::as_str)
            .chain(words.iter().copied());
        let note = nearest(&token.text, candidates, search.allowance, |name| {
            self.standing(name, place).is_some()
        })
        .and_then(|near| self.standing(near, place));
        self.found_near(at, note);
    }

    /// In the second walk, finds the module alias of this file that `alias`,
    /// which is none, is near to (UNIT-2).
    fn seek_alias(&mut self, alias: &TokenSite) {
        let at = self.at(alias);
        let Some(search) = self.search.as_ref().filter(|search| search.wants(at)) else {
            return;
        };
        let file = &self.module.files[self.file];
        let aliases = file.imports.iter().map(|import| import.name.as_str());
        let note = nearest(&alias.text, aliases, search.allowance, |name| {
            // A local of the name hides the alias, and so does a parameter
            // that a default cannot read (UNIT-7).
            file.alias(name).is_some()
                && !self.hidden.contains_key(name)
                && !self
                    .frames
                    .iter()
                    .any(|frame| frame.bound.contains_key(name))
        })
        .and_then(|near| file.alias(near))
        .map(|import| format!("`{}` is an alias of module `{}`", import.name, import.from));
        self.found_near(at, note);
    }

    /// In the second walk, finds the export of module `target` that `name`,
    /// of `alias::name`, is near to (UNIT-2, UNIT-3).
    fn seek_export(
        &mut self,
        alias: &TokenSite,
        name: &TokenSite,
        key: Option<TermKey>,
        target: usize,
    ) {
        let at = self.at(name);
        let Some(search) = self.search.as_ref().filter(|search| search.wants(at)) else {
            return;
        };
        let place = self.place_of(key);
        let note = crate::near_names::exported(
            self.program,
            target,
            &name.text,
            search.allowance,
            |declared| self.takes(declared, place, Some(&alias.text)),
        );
        self.found_near(at, note);
    }

    /// Keeps the note for the unknown name at `at`.
    fn found_near(&mut self, at: Location, note: Option<String>) {
        if let (Some(search), Some(note)) = (&mut self.search, note) {
            search.found.insert(at, note);
        }
    }

    /// What `name` is where it is looked up now, as a note says it. `None`
    /// where it binds nothing, or nothing that can stand at `place`. The
    /// order is that of [`Resolver::lookup_name`] (UNIT-10): what a nearer
    /// binding hides is not in scope.
    fn standing(&self, name: &str, place: Place) -> Option<String> {
        let mut captured = false;
        for frame in self.frames.iter().rev() {
            if let Some(&(at, _, kind)) = frame.bound.get(name) {
                let stands =
                    (!captured || kind.capture_allowed()) && self.local_stands(at, kind, place);
                return stands
                    .then(|| format!("`{name}` is {}{}", kind.describe(), self.at_line(at)));
            }
            captured |= frame.lambda;
        }
        if self.hidden.contains_key(name) {
            return None;
        }
        if let Some(import) = self.module.files[self.file].import(name) {
            let target = import.module.filter(|_| import.kind != ImportKind::Alias)?;
            let declarations = &self.program.modules[target].declarations;
            return self
                .public(target, name)
                .iter()
                .any(|&index| self.takes(&declarations[index], place, None))
                .then(|| format!("`{name}` is imported from module `{}`", import.from));
        }
        let of_test = self.test_declarations(name);
        let of_module = || self.module.scope.get(name).map(Vec::as_slice);
        if let Some(bound) = of_test.or_else(of_module) {
            let declared = bound
                .iter()
                .map(|&index| &self.module.declarations[index])
                .find(|declared| {
                    (self.in_test || !declared.test_only) && self.takes(declared, place, None)
                })?;
            let scope = if of_test.is_some() { "test" } else { "module" };
            let line = self.at_line(declared.at);
            return Some(format!("`{name}` is declared in this {scope}{line}"));
        }
        if let Some(core) = self.program.core().filter(|core| *core != self.index) {
            let declarations = &self.program.modules[core].declarations;
            let public = self.public(core, name);
            if !public.is_empty() {
                return public
                    .iter()
                    .any(|&index| self.takes(&declarations[index], place, None))
                    .then(|| format!("`{name}` is declared in module `{}`", Program::CORE));
            }
        }
        place
            .words()
            .contains(&name)
            .then(|| format!("`{name}` is a type of the language"))
    }

    /// `, at line 8`, and the file where it is another than the one being
    /// resolved.
    fn at_line(&self, at: Location) -> String {
        let Some(line) = self.program.line_of(at) else {
            return String::new();
        };
        match self.program.source(at.file) {
            Some(file) if at.file != self.file_id => {
                format!(", at line {line} of `{}`", file.name())
            }
            _ => format!(", at line {line}"),
        }
    }

    /// True where `declared` can stand at `place`.
    fn takes(&self, declared: &crate::Declaration, place: Place, alias: Option<&str>) -> bool {
        let kind = declared.kind;
        let structure = kind == DeclarationKind::Struct;
        let constant = kind == DeclarationKind::Constant;
        let of_type = || match declared.owner {
            Some(owner) => self.store.owner(owner).declaration.generics.as_slice(),
            None => &[],
        };
        // GEN-2a: a generic struct is given all its arguments, or none where
        // each parameter has a default (GEN-2d), or where its only parameter
        // is a pack that may hold none (GEN-10).
        let bare = || {
            let of_type = of_type();
            let empty_pack = |one: &Binder| {
                let body = declared.owner.map(|owner| self.store.owner(owner));
                one.policy == Policy::GenericPack
                    && body.is_some_and(|body| walk::cardinality(body, one.cardinality).0 == 0)
            };
            let defaulted =
                |one: &Binder| one.policy == Policy::GenericValue && one.default.is_some();
            structure
                && (of_type.iter().all(defaulted) || matches!(of_type, [one] if empty_pack(one)))
                || matches!(kind, DeclarationKind::Enum | DeclarationKind::NativeType)
        };
        // SVC-10: an adaptor reads through the name of an interface that it
        // serves or of a channel that it calls.
        let in_adaptor =
            kind.interface().is_some() && self.body().declaration.role == OwnerRole::Adaptor;
        let read = || {
            let mut names = self.held_names.iter();
            in_adaptor && names.any(|held| self.held(held, declared).is_some())
        };
        // It assigns an output, where there is one, by the name that its
        // `serves` writes (SVC-10 item 4).
        let assigned = || {
            let mut names = self.held_names.iter();
            in_adaptor
                && names.any(|held| {
                    let id = (held.served && held.alias() == alias)
                        .then(|| self.held(held, declared))
                        .flatten();
                    id.is_some_and(|id| self.program.has_output(id))
                })
        };
        match place {
            Place::Value | Place::Spread | Place::Indexed => constant,
            Place::Assigned => assigned(),
            Place::Receiver => constant || kind == DeclarationKind::Enum || read(),
            Place::Argument => constant || names_callable(kind),
            Place::Callee => names_callable(kind) || structure || kind == DeclarationKind::Enum,
            Place::Function => names_callable(kind),
            Place::Instantiation => kind.instantiates(),
            Place::Type { .. } | Place::PackElement { .. } => bare(),
            Place::AppliedType { .. } => structure && !of_type().is_empty(),
            Place::Generic => constant || bare(),
            Place::Parent => structure && bare(),
            Place::Expansion => false,
            Place::Adaptor => kind.is_adaptor(),
            Place::Interface => kind.interface().is_some(),
        }
    }

    /// The module and the index of the declaration `declared`, where `held`
    /// names it (UNIT-2, UNIT-10).
    fn held(&self, held: &HeldName, declared: &crate::Declaration) -> Option<(usize, usize)> {
        let file = &self.module.files[self.file];
        let (module, name) = match held.path.as_slice() {
            [name] => {
                let own = self.module.scope.contains_key(&*name.text);
                let module = match file.import(&name.text) {
                    Some(import) => import.module,
                    None if own => Some(self.index),
                    None => self.program.core(),
                };
                (module, name)
            }
            [alias, name] => {
                let import = file.alias(&alias.text);
                (import.and_then(|import| import.module), name)
            }
            _ => return None,
        };
        let index = module?;
        let module = &self.program.modules[index];
        let mut named = module.scope.get(&*name.text)?.iter().copied();
        let declaration = named.find(|&one| module.declarations[one].at == declared.at)?;
        Some((index, declaration))
    }

    /// True where the local bound at `at` can stand at `place`.
    fn local_stands(&self, at: Location, kind: LocalKind, place: Place) -> bool {
        if kind == LocalKind::GenericParameter {
            let policy = self.generic_policy(at);
            return match place {
                Place::Value | Place::Receiver | Place::Indexed | Place::Argument => {
                    policy == Some(Policy::GenericValue)
                }
                Place::Type { .. } => {
                    !matches!(policy, Some(Policy::GenericValue | Policy::GenericPack))
                }
                Place::PackElement { .. } => policy != Some(Policy::GenericValue),
                Place::Generic => policy != Some(Policy::GenericPack),
                Place::Expansion => policy == Some(Policy::GenericPack),
                _ => false,
            };
        }
        // The key of a pack in a requirement is no value (GEN-17).
        if kind == LocalKind::PackKey {
            return false;
        }
        let binder = self.binder_at(at);
        let pack = binder.is_some_and(|binder| binder.policy == Policy::Pack);
        let function = binder.is_some_and(|binder| self.binds_function(binder));
        let out = kind == LocalKind::Inject(Injectable::Out);
        match place {
            // FN-17, FN-19: a function and a pack are no ordinary values, and
            // of what `inject` binds only `out` is read whole (TIME-7).
            Place::Value => !pack && !function && (out || kind.injected().is_none()),
            Place::Receiver => !pack && !function,
            Place::Argument => !pack,
            Place::Spread | Place::Indexed => !function && kind.injected().is_none(),
            Place::Assigned => {
                let var = binder.is_some_and(|binder| binder.passing == Passing::Var);
                out || var || matches!(kind, LocalKind::Var | LocalKind::State | LocalKind::Cache)
            }
            Place::Callee | Place::Function => function,
            _ => false,
        }
    }

    /// The binder of the parameter or local bound at `at`, in the owner being
    /// walked. An owner's binders are gathered once.
    fn binder_at(&self, at: Location) -> Option<&'a Binder> {
        let search = self.search.as_ref()?;
        let (store, owner) = (self.store, self.owner());
        let mut known = search.binders.borrow_mut();
        if known.0 != Some(owner) {
            let body = store.owner(owner);
            search.allowance.take(body.terms.len());
            let inner = body.terms.iter().flat_map(|term| match term {
                Term::Lambda { params, .. } => params.as_slice(),
                Term::Bind { binder } => std::slice::from_ref(&**binder),
                _ => &[],
            });
            let declared = &body.declaration;
            let all = (declared.configuration.iter()).chain(&declared.parameters);
            let named = (all.chain(inner))
                .filter_map(|binder| Some((binder.parameter_name()?.span, binder)));
            *known = (Some(owner), named.collect());
        }
        known.1.get(&at.span).copied()
    }

    /// FN-17: whether `binder` is written as a function: with a function type,
    /// or as an anonymous function.
    fn binds_function(&self, binder: &Binder) -> bool {
        let body = self.body();
        match (binder.annotation, binder.default) {
            (Some(written), _) => matches!(
                body.term(own(body, written).term),
                Term::Apply {
                    head: Head::Primitive(Primitive::Type(TypeConstructor::Function(_))),
                    ..
                }
            ),
            (None, Some(initializer)) => matches!(
                body.term(walk::ungrouped(body, initializer).term),
                Term::Lambda { .. }
            ),
            (None, None) => false,
        }
    }

    /// What `written`, the whole type of a parameter or of its pack's entries,
    /// can be beside an ordinary type (TYPE-12): a `signal`, an `endpoint<T>`.
    /// The last says whether the parameter is a pack. None of it where
    /// `written` is no such type.
    fn input_forms(&self, written: TermId) -> (bool, bool, bool) {
        let body = self.body();
        // `...{T}` holds the type of an entry (FN-19).
        let element = body.parents.parent(written).map(|(pack, _)| pack.term);
        let element = element.filter(|&pack| {
            matches!(
                body.term(pack),
                Term::Apply {
                    head: Head::Primitive(Primitive::Type(TypeConstructor::Pack)),
                    ..
                }
            )
        });
        let whole = |one: &&Binder| {
            one.annotation
                .is_some_and(|of| of.term == written || Some(of.term) == element)
        };
        let declared = &body.declaration;
        let mut all = (declared.configuration.iter()).chain(&declared.parameters);
        let Some(parameter) = all.find(whole) else {
            return (false, false, false);
        };
        let owner = Some(self.owner());
        let mut declarations = self.module.declarations.iter();
        let declared = declarations.find(|declared| declared.owner == owner);
        let value =
            declared.is_some_and(|declared| declared.kind.role() == Some(crate::Role::Value));
        let free = parameter.passing != Passing::Const;
        // SVC-7, SVC-10: an interface's or an adaptor's option is a value.
        let role = body.declaration.role;
        let option = parameter.policy == Policy::Configuration
            && matches!(
                role,
                OwnerRole::Interface | OwnerRole::Adaptor | OwnerRole::NativeAdaptor
            );
        let signal = !value && free && !option;
        let endpoint = value && free && role == OwnerRole::NativeFunction;
        (signal, endpoint, parameter.policy == Policy::Pack)
    }

    /// What the form around the reference `key` lets stand there.
    fn place_of(&self, key: Option<TermKey>) -> Place {
        use walk::{Edge, Holder};
        let Some(term) = key.map(TermKey::term) else {
            return Place::Value;
        };
        let body = self.body();
        let site = Use {
            term,
            at: body.term_site(term),
        };
        let typed = type_position(body, site);
        let written = if typed {
            Place::Type { signal: false }
        } else {
            Place::Value
        };
        let (parent, edge) = match body.parents.holder(walk::outer_term(body, term)) {
            Some((Holder::Root(Slot::Base(_)), _)) => return Place::Parent,
            Some((Holder::Root(Slot::Served(_)), _)) => return Place::Interface,
            Some((Holder::Root(Slot::ParamType(_) | Slot::ConfigType(_)), _)) => {
                let (signal, _, pack) = self.input_forms(term);
                return if pack {
                    Place::PackElement { signal }
                } else {
                    Place::Type { signal }
                };
            }
            Some((Holder::Term { parent, edge }, _)) => (parent, edge),
            _ => return written,
        };
        let Term::Apply { head, inputs } = body.term(parent.term) else {
            return written;
        };
        let (role, expanded) = match edge {
            // SVC-11: a `bind` names its adaptor as a call names its callee.
            Edge::Callee => {
                let target = match body.parents.parent(parent.term) {
                    Some((bind, Edge::Input(input))) => match body.term(bind.term) {
                        Term::Apply {
                            head: Head::Primitive(Primitive::Bind),
                            inputs,
                        } => inputs[input].role == InputRole::Operand(Operand::Target),
                        _ => false,
                    },
                    _ => false,
                };
                return if target {
                    Place::Adaptor
                } else {
                    Place::Callee
                };
            }
            // GEN-10: `...Ts` is an input at the expansion, whose value is at
            // the type in it.
            Edge::Input(input) => {
                let input = &inputs[input];
                (&input.role, input.at != input.value.at)
            }
            _ => return written,
        };
        match (head, role) {
            (_, InputRole::Generic) if expanded => Place::Expansion,
            (_, InputRole::Generic) => Place::Generic,
            (_, InputRole::Spread) => Place::Spread,
            (Head::Primitive(Primitive::Store), InputRole::Operand(Operand::Place)) => {
                Place::Assigned
            }
            (
                Head::Primitive(Primitive::Type(TypeConstructor::Pack)),
                InputRole::Operand(Operand::ElementType),
            ) => Place::Expansion,
            (Head::Primitive(Primitive::Specialize), InputRole::Operand(Operand::Callee)) => {
                if typed {
                    Place::AppliedType {
                        endpoint: self.input_forms(parent.term).1,
                    }
                } else {
                    Place::Function
                }
            }
            (Head::Primitive(Primitive::Instantiate), InputRole::Operand(Operand::Target)) => {
                // A `serves` is lowered as an `instantiate` item is.
                match body.parents.holder(parent.term) {
                    Some((Holder::Root(Slot::Served(_)), _)) => Place::Interface,
                    _ => Place::Instantiation,
                }
            }
            (
                Head::Primitive(Primitive::Predicate(Predicate::Call)),
                InputRole::Operand(Operand::Callee),
            ) => Place::Function,
            (Head::Identity(CoreName::GetAttr), InputRole::Operand(Operand::Base)) => {
                Place::Receiver
            }
            (
                Head::Identity(CoreName::GetItem | CoreName::Slice),
                InputRole::Operand(Operand::Base),
            ) => Place::Indexed,
            (Head::Callable(_), _) if !typed => Place::Argument,
            _ => written,
        }
    }

    // ---- Generic types (GEN-14) ----

    /// True when a binding is a generic type ([`is_generic_type`]).
    fn is_generic_type(&self, binding: &Binding) -> bool {
        is_generic_type(self.store, &self.program.modules, binding)
    }

    /// True when `binding` is a generic callable
    /// ([`is_generic_callable`]).
    fn is_generic_callable(&self, binding: &Binding) -> bool {
        is_generic_callable(self.store, &self.program.modules, binding)
    }

    /// GEN-14: reject a malformed application that the parser read as a
    /// comparison. A callable's opening `<` must touch its name (LEX-27).
    /// A type name cannot be ordered even when the `<` is spaced.
    #[inline(never)]
    fn check_application(&mut self, term: TermId) {
        // The name was resolved when the operand was walked.
        let owner = self.owner();
        let binding = |used| crate::lookup::binding_of(&self.bindings, owner, used);
        let found = malformed_application(self.store, &self.program.modules, binding, owner, term);
        let Some((name, kind)) = found else {
            return;
        };
        let at = self.at(name);
        self.diagnostics.emit(
            error(
                Category::Type,
                codes::GENERIC_INVALID_APPLICATION,
                at,
                format!(
                    "`{}` is a generic {kind}: `<` after it opens its arguments, and these \
                     are not arguments",
                    name.text
                ),
                "GEN-14",
            )
            .with_note(format!(
                "a generic {kind} is applied as `{}<...>(...)`",
                name.text
            )),
        );
    }
}

/// True when a declaration that `binding` names is one that `wanted` takes
/// and writes a generic parameter list.
fn names_generic(
    store: &BodyStore,
    modules: &[Module],
    binding: &Binding,
    wanted: impl Fn(&DeclarationKind) -> bool,
) -> bool {
    let Binding::Declarations {
        module,
        declarations,
    } = binding
    else {
        return false;
    };
    declarations.iter().any(|&index| {
        let declaration = &modules[*module].declarations[index];
        wanted(&declaration.kind)
            && declaration
                .owner
                .is_some_and(|owner| store.owner(owner).declaration.generic_list.is_some())
    })
}

/// GEN-14: true when a binding is a generic type: a struct with generic
/// parameters.
fn is_generic_type(store: &BodyStore, modules: &[Module], binding: &Binding) -> bool {
    names_generic(store, modules, binding, |kind| {
        *kind == DeclarationKind::Struct
    })
}

/// GEN-14: true when `binding` is a function or an operator with generic
/// parameters: a call may write its generic arguments (GEN-8).
fn is_generic_callable(store: &BodyStore, modules: &[Module], binding: &Binding) -> bool {
    names_generic(store, modules, binding, |kind| {
        matches!(
            kind,
            DeclarationKind::Function(_)
                | DeclarationKind::Mesh
                | DeclarationKind::Dispatch
                | DeclarationKind::NativeFunction(_)
                | DeclarationKind::Operator
                | DeclarationKind::Interface(_)
        )
    })
}

/// GEN-14: the name and the kind of the generic type or callable whose
/// malformed application the parser read as the comparison `term`. None
/// where `term` is a comparison indeed.
///
/// Only a bare name can start an application: a construction such as
/// `Box<i64>(1) < 3` is a value. A callable's opening `<` must touch its
/// name (LEX-27). A type name cannot be ordered even when the `<` is
/// spaced. `binding` gives what a reference is bound to.
///
/// The resolver reports what this finds, and the analyser asks it
/// again so as to report nothing more.
pub(crate) fn malformed_application<'s, 'b>(
    store: &'s BodyStore,
    modules: &[Module],
    binding: impl Fn(Use) -> Option<&'b Binding>,
    owner: OwnerId,
    term: TermId,
) -> Option<(&'s TokenSite, &'static str)> {
    let body = store.owner(owner);
    let operator = body.origin(body.term_site(term));
    let Term::Apply {
        head: Head::Identity(crate::body::terms::CoreName::Binary(hir::BinaryOperator::Less)),
        inputs,
        ..
    } = body.term(term)
    else {
        return None;
    };
    if operator.form != WrittenForm::Binary {
        return None;
    }
    let left = inputs
        .iter()
        .find(|input| input.role == InputRole::Operand(Operand::Left))?;
    if body.origin(left.value.at).form != WrittenForm::Name {
        return None;
    }
    let Term::Ref(NameKey::Lexical(path)) = body.term(left.value.term) else {
        return None;
    };
    let name = name_token(path)?;
    let binding = binding(left.value)?;
    if is_generic_type(store, modules, binding) {
        Some((name, "type"))
    } else if is_generic_callable(store, modules, binding)
        && operator
            .tokens
            .iter()
            .any(|(_, token)| token.is_less_than() && token.span.start == name.span.end)
    {
        Some((name, "callable"))
    } else {
        None
    }
}

/// A quantifier's view: its name, and its operand with the path it is
/// written as, where that is one bare name (GEN-10).
type ViewCall<'s> = (&'s TokenSite, Option<(Use, &'s [TokenSite])>);

/// The callee and inputs of the unqualified `arg_keys(Ps)` syntax
/// (GEN-17). A loop's domain can group the call in parentheses.
fn arg_keys_call(
    body: &OwnerBody,
    domain: Use,
    grouped: bool,
) -> Option<(TermId, &TokenSite, &[Input])> {
    let form = |at: Use| body.origin(at.at).form;
    let site = body.origin(body.term_site(domain.term)).form;
    if site != WrittenForm::Call || (!grouped && form(domain) != site) {
        return None;
    }
    let Term::Apply {
        head: Head::Callable(callee),
        inputs,
    } = body.term(domain.term)
    else {
        return None;
    };
    // GEN-17: the grouped operand must still call a bare arg_keys.
    if form(*callee) != WrittenForm::Name {
        return None;
    }

    let Term::Ref(NameKey::Lexical(path)) = body.term(callee.term) else {
        return None;
    };
    // GEN-17 uses an unqualified callee. A qualified path includes its
    // `::` token and follows UNIT-2 lookup.
    let [name] = path.as_slice() else {
        return None;
    };
    if &*name.text != "arg_keys" {
        return None;
    }
    Some((callee.term, name, inputs))
}

/// ERR-9: the statement a step stands for: the step itself, or what a
/// recovered gap holds first.
fn statement(body: &OwnerBody, step: Use) -> Use {
    match body.term(step.term) {
        Term::Gap { surviving } if body.origin(step.at).form == WrittenForm::Recovered => {
            surviving.first().copied().unwrap_or(step)
        }
        _ => step,
    }
}

/// The path of a written base type: its name, or the name it specializes.
fn base_path(body: &OwnerBody, base: Use) -> Option<&[TokenSite]> {
    match body.term(base.term) {
        Term::Ref(NameKey::Lexical(path)) => Some(path),
        Term::Apply {
            head: Head::Primitive(Primitive::Specialize),
            inputs,
        } => {
            let callee = inputs
                .iter()
                .find(|input| input.role == InputRole::Operand(Operand::Callee))?;
            match body.term(callee.value.term) {
                Term::Ref(NameKey::Lexical(path)) => Some(path),
                _ => None,
            }
        }
        _ => None,
    }
}
