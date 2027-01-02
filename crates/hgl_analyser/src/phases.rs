//! Says what the body of each temporal function describes: composition
//! or runtime (FN-2).
//!
//! > An ordinary temporal body with no node-only construct describes
//! > composition: the function is a graph. `state`, `cache`, `inject`,
//! > `start`, `when`, `stop`, or `yield` classifies that complete body
//! > as runtime: the function is a node. Classification precedes phase
//! > checking, even if the trigger occurs in an invalid nested position.
//!
//! So [`classify`] looks only at which constructs a body holds,
//! wherever it holds them, and reports nothing.
//! Native temporal implementation contracts retain their NATIVE-3 phase
//! from the `when;` marker; their contract validation stays in `forms`.
//!
//! [`check`] then holds each body to the shape its phase has (FN-2):
//!
//! > A node's body is its `state`, `cache`, and `inject` declarations
//! > and then its `start`, `when`, and `stop` hooks, and nothing else.
//!
//! What a hook or a graph admits inside is for the passes that read the
//! bodies.
//!
//! It reads the body tree (`crate::body`, slice 3 of #1254): a body's
//! constructs are the terms its roots reach, each at the origin of the
//! node it was written as, and a statement of the body itself is a step
//! of its region. An anonymous function's terms are reached through its
//! lambda (FN-14).

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use hgl_lexer::literal::decode_string;
use hgl_source::FileId;

use crate::RUN_CONFIG;
use crate::body::walk::{Written, extras, own, roots, written, written_short_of};
use crate::body::{
    BodyStore, OriginId, OwnerBody, OwnerId, OwnerRole, Policy, Slot, Term, TermId, TokenSite, Use,
    WrittenForm,
    terms::{
        CollectionMode, Head, Hook, Input, Literal, Operand, Primitive, Role as InputRole,
        TypeConstructor,
    },
};
use crate::program::{Declaration, DeclarationKind, Injectable, Module, Phase, Program, Role};
use crate::types::Detail;
use crate::{codes, error};
use hgl_program::capability::{Owner, Refusal, Verdict};

/// Fills in [`crate::Module::phases`], and which declarations are
/// sources, for the given module.
pub(crate) fn classify(module: &mut Module, store: &BodyStore) {
    module.phases = module
        .declarations
        .iter()
        .map(|declaration| phase_of(store, declaration))
        .collect();
    module.sources = module
        .declarations
        .iter()
        .map(|declaration| source(store, declaration))
        .collect();
}

/// What a temporal HGL body or native implementation contract describes.
fn phase_of(store: &BodyStore, declaration: &Declaration) -> Option<Phase> {
    let body = store.owner(declaration.owner?);
    match declaration.kind {
        kind if kind.body_role() == Some(Role::Temporal) => {}
        // SVC-10 item 2: an adaptor's body is composition whatever is in
        // it, and a construct of a node rejects there (`in_adaptor`).
        DeclarationKind::Adaptor => return Some(Phase::Graph),
        DeclarationKind::NativeImplementation(Role::Temporal)
        | DeclarationKind::NativeCandidateImplementation(Role::Temporal) => {
            // NATIVE-3: `{}` denotes a graph and `{ when; }` a node.
            // Native markers are contracts, not HGL runtime statements.
            body.root(Slot::Contract)?;
            let node = crate::forms::native_hooks(body)
                .iter()
                .any(|(kind, _)| *kind == Hook::When);
            return Some(if node { Phase::Node } else { Phase::Graph });
        }
        _ => return None,
    }
    // FN-3: "Iteration and conditionals follow the containing phase.
    // They do not alone classify a body as runtime." Only these do, in
    // any position: every construct the body's roots reach.
    //
    // FN-2: "`state`, `cache`, `start`, `when`, `stop`, `yield`, or an
    // `inject` of any capability but `global_state` classifies that
    // complete body as runtime ... A graph may inject `global_state`
    // (FN-9)."
    let runtime = own_constructs(body, roots(body)).iter().any(|construct| {
        match construct_of(body, construct.term) {
            Some(
                Construct::State
                | Construct::Cache
                | Construct::Lifecycle(_)
                | Construct::When
                | Construct::Yield,
            ) => true,
            Some(Construct::Inject) => injects_a_node_capability(body, construct.site),
            _ => false,
        }
    });
    Some(if runtime { Phase::Node } else { Phase::Graph })
}

/// The written constructs `roots` reach in a function or test's own
/// body, in written order. An anonymous function (FN-14) has a body of
/// its own, and a test's named helper (TST-1) is an owner of its own.
/// So is a named function the parser recovered inside the body, a
/// helper written after a test's statements say: the walk stops at it
/// and goes on with what follows.
fn own_constructs(body: &OwnerBody, roots: impl IntoIterator<Item = Use>) -> Vec<Written> {
    // TST-1: a named helper function is an owner of its own. The parser
    // gave the recovered one no term but a gap, so only the node's
    // written form says it is that declaration.
    written_short_of(body, roots, |_, form| form == WrittenForm::FnDecl)
        .into_iter()
        .filter(|construct| !construct.in_lambda)
        .collect()
}

/// The written constructs of a test's own body and of the declarations
/// written in it, each with the body that holds it, in written order.
/// TST-1: a test-local declaration is an owner of its own; what a local
/// constant's initializer or a local struct's field default holds is
/// the test's to judge (TST-3, RUN-6). A named helper function (TST-1)
/// and an anonymous function (FN-14) have bodies of their own.
fn test_constructs<'a>(store: &'a BodyStore, test: &'a OwnerBody) -> Vec<(&'a OwnerBody, Written)> {
    fn collect<'a>(
        store: &'a BodyStore,
        body: &'a OwnerBody,
        found: &mut Vec<(&'a OwnerBody, Written)>,
    ) {
        found.extend(
            own_constructs(body, roots(body))
                .into_iter()
                .map(|construct| (body, construct)),
        );
        for &child in &body.children {
            let child = store.owner(child);
            if !matches!(
                child.declaration.role,
                OwnerRole::Function | OwnerRole::Adaptor
            ) {
                collect(store, child, found);
            }
        }
    }
    let mut found = Vec::new();
    collect(store, test, &mut found);
    // Every owner of a file numbers its origins in the one preorder of
    // that file, so the order holds across a test and its declarations.
    found.sort_by_key(|(body, construct)| body.origin(construct.site).source_order);
    found
}

/// True for a source: a temporal function whose own body has a `yield`
/// (SOURCE-1). A `yield` in an anonymous function inside it is that
/// function's.
fn source(store: &BodyStore, declaration: &Declaration) -> bool {
    let Some(owner) = declaration.owner else {
        return false;
    };
    let body = store.owner(owner);
    own_constructs(body, roots(body))
        .iter()
        .any(|construct| construct_of(body, construct.term) == Some(Construct::Yield))
}

/// True where `declaration` is a source (SOURCE-1), for a reader that
/// holds a declaration of `program` or a stand-in for a test, a run or a
/// store statement, which has its owner's body.
pub(crate) fn is_source(program: &Program, declaration: &Declaration) -> bool {
    source(&program.body_tree, declaration)
}

/// TYPE-12, TYPE-14: whether the local itself checks its whole value type.
/// Tests and runnable examples take values outside the call of an eval or
/// run (TST-3, SDOC-9). A local inside a state or cache initializer takes
/// a value too (TIME-5, TIME-6).
pub(crate) fn holds_a_value(
    program: &Program,
    owner: OwnerId,
    around: impl Iterator<Item = Use>,
) -> bool {
    let body = program.body_tree.owner(owner);
    let mut outermost = None;
    for parent in around {
        // Walking outwards, the previous parent is this term's child.
        let child = outermost.replace(parent.term);
        let term = body.term(parent.term);
        match term {
            Term::Apply {
                head: Head::Primitive(Primitive::Hook(_)),
                ..
            } => return true,
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            } => return false,
            // TST-3, RUN-6: only the target call enters composition.
            // Configuration entries keep the surrounding value context.
            Term::Apply {
                head: Head::Primitive(Primitive::Eval | Primitive::Run),
                ..
            } if term.operand(Operand::Target).map(|input| input.value.term) == child => {
                return false;
            }
            // TST-17: only a leading run_config is read in a test.
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                inputs,
            } => {
                return program.module_of(owner).is_some_and(|module| {
                    module
                        .tests
                        .iter()
                        .any(|test| test.owner == owner && test.integration)
                }) && leading_injections(body).any(|site| site == parent.at)
                    && child.is_some_and(|term| configures_run(body, inputs, term));
            }
            Term::Bind { binder } if matches!(binder.policy, Policy::State | Policy::Cache) => {
                return true;
            }
            _ => {}
        }
    }
    outermost.and_then(|term| body.parents.root(term)) == Some(Slot::Body)
        && (matches!(body.declaration.role, OwnerRole::Test | OwnerRole::Example)
            || program.module_of(owner).is_some_and(|module| {
                module
                    .declarations
                    .iter()
                    .zip(&module.sources)
                    .any(|(declaration, source)| {
                        declaration.owner == Some(owner)
                            && (*source || declaration.kind.role() == Some(Role::Value))
                    })
            }))
}

/// A construct the phase rules name, read from the term it was lowered
/// to (body-tree design, rule 7): a storage policy, a primitive head, or
/// a `Leave`, and never how it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Construct {
    /// `state`: a `Bind` of the `state` policy (TIME-3).
    State,
    /// `cache`: a `Bind` of the `cache` policy (TIME-4).
    Cache,
    /// `inject`: a capability lookup (TIME-8).
    Inject,
    /// `start` or `stop`: a hook registration (TIME-5).
    Lifecycle(Hook),
    /// `when`: a hook registration (TIME-3).
    When,
    /// `yield`: a resumable effect (SOURCE-1).
    Yield,
    /// `return`: a `Leave` (TST-3).
    Return,
    /// `assert`, of either form (TST-3).
    Assert,
    /// The `raises(…) { … }` an `assert` is given (TST-10).
    Raises,
}

impl Construct {
    /// True for a construct only a node's body holds, one of its
    /// declarations or one of its hooks. `yield` is a source's, which has
    /// a shape of its own (SOURCE-1).
    fn is_node(self) -> bool {
        self.is_declaration() || self.is_hook()
    }

    /// `state`, `cache`, `inject`.
    fn is_declaration(self) -> bool {
        matches!(
            self,
            Construct::State | Construct::Cache | Construct::Inject
        )
    }

    /// `start`, `when`, `stop`.
    fn is_hook(self) -> bool {
        matches!(self, Construct::Lifecycle(_) | Construct::When)
    }
}

/// The construct a term is, when it is one the phase rules name. A hook
/// with no input is a native contract's marker (`when;`, NATIVE-3), which
/// `forms` validates and no body statement is.
fn construct_of(body: &OwnerBody, term: TermId) -> Option<Construct> {
    match body.term(term) {
        Term::Bind { binder } => match binder.policy {
            Policy::State => Some(Construct::State),
            Policy::Cache => Some(Construct::Cache),
            _ => None,
        },
        Term::Apply { head, inputs } => match head {
            Head::Primitive(Primitive::Capability) => Some(Construct::Inject),
            Head::Primitive(Primitive::Hook(_)) if inputs.is_empty() => None,
            Head::Primitive(Primitive::Hook(Hook::When)) => Some(Construct::When),
            Head::Primitive(Primitive::Hook(kind)) => Some(Construct::Lifecycle(*kind)),
            Head::Primitive(Primitive::Yield) => Some(Construct::Yield),
            Head::Primitive(Primitive::Assert) => Some(Construct::Assert),
            Head::Primitive(Primitive::Raises) => Some(Construct::Raises),
            _ => None,
        },
        Term::Leave { .. } => Some(Construct::Return),
        _ => None,
    }
}

/// True for a `var` local: a `Bind` of the `var` policy (SOURCE-1).
fn is_var(body: &OwnerBody, term: TermId) -> bool {
    matches!(body.term(term), Term::Bind { binder } if binder.policy == Policy::Var)
}

/// The keyword a construct begins with, and where it is written.
fn keyword(body: &OwnerBody, site: OriginId, file: FileId) -> Option<(&TokenSite, Location)> {
    let (_, token) = body.origin(site).tokens.first()?;
    Some((token, Location::new(file, token.span)))
}

/// The keyword of the node-only construct (FN-2) that `used` is, if it is
/// one, and where it is written. An `inject` of `global_state` alone is
/// none where the body is `composed`: a graph has it too (FN-9). A `yield`
/// is a source's, and [`yield_placement`] places it.
pub(crate) fn node_only(
    body: &OwnerBody,
    used: Use,
    file: FileId,
    composed: bool,
) -> Option<(&TokenSite, Location)> {
    let kind = construct_of(body, used.term).filter(|kind| kind.is_node())?;
    if composed && kind == Construct::Inject && !injects_a_node_capability(body, used.at) {
        return None;
    }
    keyword(body, used.at, file)
}

/// RUN-6, TST-17: each configuration entry belongs to the preceding
/// binder, even when another capability in the same injection is invalid.
fn configures_run(body: &OwnerBody, inputs: &[Input], child: TermId) -> bool {
    let mut run_config = false;
    for input in inputs {
        if input.role == InputRole::Binder {
            run_config = matches!(body.term(input.value.term), Term::Bind { binder }
                if binder.name.as_ref().is_some_and(|name| &*name.text == RUN_CONFIG));
        } else if input.value.term == child {
            return run_config && matches!(input.role, InputRole::Configuration(_));
        }
    }
    false
}

/// True for an `inject` of any capability that a graph has not, which is any
/// but `global_state` (FN-2).
fn injects_a_node_capability(body: &OwnerBody, site: OriginId) -> bool {
    names(body, site)
        .any(|name| Injectable::of(&name.text).verdict(Owner::Graph) != Verdict::Allowed)
}

/// The names an `inject` writes.
fn names(body: &OwnerBody, site: OriginId) -> impl Iterator<Item = &TokenSite> {
    body.origin(site)
        .tokens
        .iter()
        .map(|(_, token)| token)
        .filter(|token| token.is_identifier())
}

/// The statements of a body's block, each by the use of its own node,
/// in written order; none where the body is no block (an arrow body, or
/// none written). What the parser could not read it has reported, and is
/// left out (ERR-9).
fn statements(body: &OwnerBody) -> Option<Vec<Use>> {
    let root = own(body, body.root(Slot::Body)?);
    // CTRL-10: a body written as a block has statements, and one written
    // with `=>` has an expression; the body's term is a region either way.
    if body.origin(root.at).form != WrittenForm::Block {
        return None;
    }
    let Term::Region { steps, tail } = body.term(root.term) else {
        return None;
    };
    Some(
        steps
            .iter()
            .chain(tail)
            .map(|step| own(body, *step))
            .filter(|step| !matches!(body.term(step.term), Term::Gap { .. }))
            .collect(),
    )
}

/// Holds the body of every function of the program to the shape its
/// phase has.
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (index, declaration) in module.declarations.iter().enumerate() {
            let file = module.files[declaration.file].file;
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            // Native value implementations state their contract in the
            // body (NATIVE-3, NATIVE-5).
            let value_function = matches!(
                declaration.kind,
                DeclarationKind::Function(Role::Value)
                    | DeclarationKind::Implementation(Role::Value, _)
                    | DeclarationKind::NativeImplementation(Role::Value)
                    | DeclarationKind::NativeCandidateImplementation(Role::Value)
            );
            if value_function {
                in_value_function(declaration, body, file, diagnostics);
            }
            yield_placement(body, roots(body), file, value_function, diagnostics);
            assert_placement(body, roots(body), file, false, diagnostics);
            // NATIVE-3 contracts have their own hook/inject validation in
            // forms::hooks; their markers are no ordinary HGL node body.
            if module.phases.get(index) == Some(&Some(Phase::Node))
                && body.declaration.role != OwnerRole::NativeFunction
            {
                let outputless = matches!(
                    module.details.get(index),
                    Some(Detail::Callable(signature)) if signature.result.is_none()
                );
                node_body(
                    declaration,
                    (body, module.is_source(index)),
                    file,
                    outputless,
                    diagnostics,
                );
                in_anonymous_function(declaration, body, file, diagnostics);
            }
            if declaration.kind == DeclarationKind::Adaptor {
                in_adaptor(declaration, body, file, diagnostics);
            }
            in_function(body, file, diagnostics);
        }
        for test in &module.tests {
            let file = module.files[test.file].file;
            let body = store.owner(test.owner);
            let constructs = test_constructs(store, body);
            let owner = test_owner(body, test.integration);
            test_body(&constructs, &owner, file, module, diagnostics);
            // The test's statements: its block's.
            yield_placement(body, body.root(Slot::Body), file, false, diagnostics);
            in_test(&constructs, &owner, file, diagnostics);
            assert_placement(body, body.root(Slot::Body), file, true, diagnostics);
        }
        // TST-3, SVC-11 item 2: a test's `bind` is one of the test's own
        // statements, though it has an owner of its own.
        let binds = module.binds.iter();
        for (owner, file, own) in module
            .run
            .iter()
            .map(|run| (run.owner, run.file, false))
            .chain(module.store.iter().map(|it| (it.owner, it.file, false)))
            .chain(binds.map(|bind| (bind.owner, bind.file, bind.test.is_some())))
            // GEN-8: an `instantiate` item is no declaration.
            .chain(module.instantiations.iter().map(|it| (it.1, it.0, false)))
        {
            let body = store.owner(owner);
            let file = module.files[file].file;
            yield_placement(body, roots(body), file, false, diagnostics);
            assert_placement(body, roots(body), file, own, diagnostics);
        }
    }
}

/// SOURCE-1 reserves `yield` for a temporal source. An anonymous
/// function has its own body (FN-14) and never inherits that role, even
/// inside a source. A value function also cannot yield (FN-1, FN-2).
/// Direct yields in a source or a test keep their own phase checks.
fn yield_placement(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    file: FileId,
    value_function: bool,
    diagnostics: &mut Diagnostics,
) {
    for construct in written(body, roots) {
        if construct_of(body, construct.term) != Some(Construct::Yield) {
            continue;
        }
        let (context, rule) = if construct.in_lambda {
            ("an anonymous function", "SOURCE-1")
        } else if value_function {
            ("a value function", "FN-1")
        } else {
            continue;
        };
        if let Some((_, at)) = keyword(body, construct.site, file) {
            diagnostics.emit(error(
                Category::Phase,
                codes::YIELD_OUTSIDE_SOURCE,
                at,
                format!("`yield` belongs to a source, and this one is inside {context}"),
                rule,
            ));
        }
    }
}

/// TST-3: "A test may use either form of `assert` in its own statements,
/// including in nested control flow and in the block of `assert raises`
/// ... In any other block, `assert` rejects", at the word (TST-22). What
/// `roots` reach is the test's `own` statements, where only an anonymous
/// function's `assert` rejects, or stands outside them.
fn assert_placement(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    file: FileId,
    own: bool,
    diagnostics: &mut Diagnostics,
) {
    for construct in written(body, roots) {
        if construct_of(body, construct.term) != Some(Construct::Assert)
            || (own && !construct.in_lambda)
        {
            continue;
        }
        if let Some((_, at)) = keyword(body, construct.site, file) {
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::ASSERT_POSITION,
                    at,
                    "an `assert` is one of a test's own statements, and this one stands outside \
                     them"
                        .to_string(),
                    "TST-3",
                )
                .with_note("a helper gives a test the value, and the test asserts it"),
            );
        }
    }
}

/// Why `owner` may not inject the capability that `name` writes, where that is
/// by phase ([`Injectable::verdict`]). A name that is no capability and a
/// `run_config` out of place are reports of their own, at the name (TIME-8,
/// RUN-6).
pub(crate) fn refused_by_phase(name: &TokenSite, owner: Owner) -> Option<Refusal> {
    match Injectable::of(&name.text).verdict(owner) {
        Verdict::Refused(refusals) => refusals
            .into_iter()
            .find(|refusal| refusal.category == Category::Phase),
        Verdict::Allowed | Verdict::MakesNode => None,
    }
}

/// The one report by phase of the `inject` at `site`, however many of its
/// names `owner` may not inject.
fn inject_refusal(body: &OwnerBody, site: OriginId, owner: Owner) -> Option<Refusal> {
    names(body, site).find_map(|name| refused_by_phase(name, owner))
}

/// The report of `refusal`.
pub(crate) fn refuse(refusal: &Refusal, at: Location, message: String) -> Diagnostic {
    Diagnostic::error(refusal.category, refusal.code.clone(), at, message).with_rule(refusal.rule)
}

/// Each name that an `inject` among `constructs` may not write where it stands
/// (RUN-6): where it is, what `owner` has as the holder of its statement, and
/// the refusal. The constructs are a body's own, and not an anonymous
/// function's, which injects nothing (FN-9).
fn misplaced<'a>(
    constructs: impl IntoIterator<Item = (&'a OwnerBody, Written)>,
    owner: &dyn Fn(&OwnerBody, OriginId) -> Owner,
    file: FileId,
) -> Vec<(Location, Owner, Refusal)> {
    let position = Code::Catalogued(codes::INJECT_POSITION);
    let mut found = Vec::new();
    for (body, construct) in constructs {
        if construct_of(body, construct.term) != Some(Construct::Inject) {
            continue;
        }
        let owner = owner(body, construct.site);
        for name in names(body, construct.site) {
            if let Verdict::Refused(refusals) = Injectable::of(&name.text).verdict(owner) {
                let refusal = refusals.into_iter().find(|it| it.code == position);
                let at = Location::new(file, name.span);
                found.extend(refusal.map(|refusal| (at, owner, refusal)));
            }
        }
    }
    found
}

/// SVC-10 item 2: an adaptor's "body is composition, as a graph's is
/// (FN-2, FN-9): a node-only construct rejects there
/// (`node.in_composition`), and so does a `return`", for which, as for a
/// `yield`, the catalogue has no code. What it may inject is
/// [`Injectable::verdict`]'s to say, and where `run_config` stands another
/// rule's (`in_function`).
fn in_adaptor(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    for construct in own_constructs(body, roots(body)) {
        let Some(kind) = construct_of(body, construct.term) else {
            continue;
        };
        let refusal = match kind {
            Construct::Inject => inject_refusal(body, construct.site, Owner::Adaptor),
            Construct::Return | Construct::Yield => Some(Refusal {
                category: Category::Phase,
                code: Code::Local(codes::local::ADAPTOR_BODY),
                rule: "SVC-10",
            }),
            Construct::Assert | Construct::Raises => None,
            kind => kind.is_node().then_some(Refusal {
                category: Category::Phase,
                code: Code::Catalogued(codes::NODE_IN_COMPOSITION),
                rule: "SVC-10",
            }),
        };
        if let Some(refusal) = refusal
            && let Some((word, at)) = keyword(body, construct.site, file)
        {
            let message = format!(
                "`{}` has no place in the body of the adaptor `{}`, which is composition",
                word.text, declaration.name
            );
            diagnostics.emit(refuse(&refusal, at, message));
        }
    }
}

/// RUN-6: "An application injects `run_config`, and so does an
/// integration test (TST-17) ... A test that is no integration test
/// does not, and neither does a function: one that needs a bound of the
/// run takes it as a `const` argument." So an `inject run_config` in a
/// function's body rejects, at the name (`inject.position`).
fn in_function(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    let constructs = own_constructs(body, roots(body));
    // Every kind of function has the same answer for it, a node's.
    let constructs = constructs.into_iter().map(|construct| (body, construct));
    for (at, _, refusal) in misplaced(constructs, &|_, _| Owner::Node, file) {
        let message = "a function does not inject `run_config`: it is an application's and an \
                       integration test's";
        diagnostics.emit(
            refuse(&refusal, at, message.to_string()).with_note(
                "a function that needs a bound of the run takes it as a `const` argument",
            ),
        );
    }
}

/// TST-17: declarations have their own owners and do not interrupt
/// the leading injections in the test's block.
fn leading_injections(body: &OwnerBody) -> impl Iterator<Item = OriginId> + '_ {
    statements(body)
        .unwrap_or_default()
        .into_iter()
        .take_while(|statement| construct_of(body, statement.term) == Some(Construct::Inject))
        .map(|statement| statement.at)
}

/// What a test whose statements are `body`'s has as the holder of an `inject`,
/// by the body that holds the statement and where that is: in an integration
/// test, whether it stands before the other statements (TST-17).
fn test_owner(body: &OwnerBody, integration: bool) -> impl Fn(&OwnerBody, OriginId) -> Owner + '_ {
    let leading: Vec<_> = leading_injections(body).collect();
    move |holder, statement| match integration {
        true => Owner::IntegrationTest {
            // `std::ptr::eq`: the inject is the test's own, not a local
            // declaration's, whose origins are numbered afresh.
            leading: std::ptr::eq(holder, body) && leading.contains(&statement),
        },
        false => Owner::Test,
    }
}

/// RUN-6 and TST-17 for a test's `inject run_config`: "An integration
/// test may inject `run_config`, before its other statements", and "A
/// test that is no integration test does not". Each that has no place
/// there rejects, at the name (`inject.position`): in a test that is no
/// integration test, and in one that is, after another statement or
/// inside one, a local declaration's included (`test_constructs`).
fn in_test(
    constructs: &[(&OwnerBody, Written)],
    owner: &dyn Fn(&OwnerBody, OriginId) -> Owner,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    for (at, owner, refusal) in misplaced(constructs.iter().copied(), owner, file) {
        let message = match owner {
            Owner::IntegrationTest { .. } => {
                "an integration test injects `run_config` before its other statements"
            }
            _ => {
                "a test that is no integration test does not inject `run_config`: its evals give \
                 their configuration in braces"
            }
        };
        diagnostics.emit(
            refuse(&refusal, at, message.to_string())
                .with_note("`eval{length: 4s} target(...)` gives an eval its configuration"),
        );
    }
}

/// FN-1: "A `const fn` is a value function." It has no state and no
/// hooks: each of those in one is rejected, at its keyword. FN-9:
/// "Capabilities belong to nodes ... A value function has none. A
/// value it needs from one, the evaluation time say, is its argument",
/// so an `inject` in one is rejected as they are.
///
/// NATIVE-3: "A native const implementation stays value-level and
/// admits neither `inject` (`native.const_inject`) nor temporal
/// lifecycle hooks (`native.const_hook`)." An `inject` in one has its
/// own code; a `const fn` whose body is HGL keeps FN-9's.
fn in_value_function(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    // A native value implementation is `native const fn`.
    let native = matches!(
        declaration.kind,
        DeclarationKind::NativeImplementation(Role::Value)
            | DeclarationKind::NativeCandidateImplementation(Role::Value)
    );
    for construct in written(body, roots(body)) {
        // RUN-6 places `inject run_config` (`in_function`), and a
        // function's inject of it is that rule's alone. A native const
        // implementation stays value-level whatever it injects, so its
        // contract is judged here as well.
        let Some(kind) = construct_of(body, construct.term).filter(|kind| kind.is_node()) else {
            continue;
        };
        let owner = if native {
            Owner::NativeValue
        } else if construct.in_lambda {
            // FN-9: RUN-6 only checks the enclosing function.
            Owner::Anonymous { composed: false }
        } else {
            Owner::ValueFunction
        };
        let refusal =
            (kind == Construct::Inject).then(|| inject_refusal(body, construct.site, owner));
        // No name of it is refused by phase.
        if matches!(refusal, Some(None)) {
            continue;
        }
        let Some((word, at)) = keyword(body, construct.site, file) else {
            continue;
        };
        let diagnostic = if let Some(refusal) = refusal.flatten() {
            if native {
                let message = format!(
                    "`inject` is a node's, and `{}` is a native const implementation: it stays \
                     value-level",
                    declaration.name
                );
                diagnostics.emit(refuse(&refusal, at, message));
                continue;
            }
            let message = format!(
                "`inject` is a node's, and `{}` is a `const fn`: a value function has no \
                 capability",
                declaration.name
            );
            refuse(&refusal, at, message).with_note(
                "pass what it needs as an argument: the node reads `clock.evaluation_time` \
                 and gives it to the function",
            )
        } else {
            error(
                Category::Phase,
                codes::NODE_IN_VALUE_FUNCTION,
                at,
                format!(
                    "`{}` is a node's, and `{}` is a `const fn`: a value function has no state \
                     and no hooks",
                    word.text, declaration.name
                ),
                "FN-1",
            )
        };
        diagnostics.emit(diagnostic);
    }
}

/// An anonymous function written in a node is value code: a hook
/// "calls only value functions" (FN-3), so it can be called from
/// nowhere else. It has no state and no hooks, and no capability
/// (FN-9: "A value function has none"), as a `const fn` has none.
///
/// One written in a graph is not judged here: its kind is that of the
/// function type it is given to or of its direct call (FN-7, FN-17a),
/// which the typing pass knows ([`node_only`]).
fn in_anonymous_function(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    for construct in written(body, roots(body)) {
        let Some(kind) = construct_of(body, construct.term).filter(|kind| kind.is_node()) else {
            continue;
        };
        if !construct.in_lambda {
            continue;
        }
        let Some((word, at)) = keyword(body, construct.site, file) else {
            continue;
        };
        let (what, refusal) = if kind == Construct::Inject {
            let owner = Owner::Anonymous { composed: false };
            let Some(refusal) = inject_refusal(body, construct.site, owner) else {
                continue;
            };
            ("no capability", refusal)
        } else {
            let refusal = Refusal {
                category: Category::Phase,
                code: Code::Catalogued(codes::NODE_IN_VALUE_FUNCTION),
                rule: "FN-3",
            };
            ("no state and no hooks", refusal)
        };
        let message = format!(
            "`{}` is a node's, and this anonymous function is called from the hooks of `{}`: a \
             value function has {what}",
            word.text, declaration.name
        );
        diagnostics.emit(refuse(&refusal, at, message));
    }
}

/// The block of a named test. TST-3: "A test is a composition-phase
/// block with assertions. It cannot itself declare state/cache, inject,
/// lifecycle hooks, when, yield, or return." TST-10: "`assert
/// raises(\"code\")` requires one literal catalogued execution code."
///
/// What an anonymous function or a named helper in a test holds is that
/// function's, and not the test's own; what a local constant or struct
/// holds is the test's (`test_constructs`).
fn test_body(
    constructs: &[(&OwnerBody, Written)],
    owner: &dyn Fn(&OwnerBody, OriginId) -> Owner,
    file: FileId,
    module: &Module,
    diagnostics: &mut Diagnostics,
) {
    for &(body, construct) in constructs {
        let refusal = match construct_of(body, construct.term) {
            // TST-3: "an integration test injects `run_config`, and no
            // other capability (TST-17)". Where it has a place is reported at
            // the name (`in_test`).
            Some(Construct::Inject) => {
                inject_refusal(body, construct.site, owner(body, construct.site))
            }
            // Where an `assert` has a place is `assert_placement`'s to say.
            Some(Construct::Assert) | None => None,
            Some(Construct::Raises) => {
                raises_code(body, construct, file, module, diagnostics);
                None
            }
            Some(_) => Some(Refusal {
                category: Category::Phase,
                code: Code::Catalogued(codes::TEST_STATEMENT_PHASE),
                rule: "TST-3",
            }),
        };
        if let Some(refusal) = refusal
            && let Some((word, at)) = keyword(body, construct.site, file)
        {
            let message = format!(
                "`{}` has no place in a test: a test is a composition block with assertions",
                word.text
            );
            diagnostics.emit(
                refuse(&refusal, at, message)
                    .with_note("what a test runs is a function it names in `eval`"),
            );
        }
    }
}

/// TST-10: "`assert raises(\"code\")` requires one string literal that is
/// an accepted code of the test's module (ERR-16)". The argument is a
/// string literal, written out, whose value the module accepts.
fn raises_code(
    body: &OwnerBody,
    assertion: Written,
    file: FileId,
    module: &Module,
    diagnostics: &mut Diagnostics,
) {
    let Term::Apply { inputs, .. } = body.term(assertion.term) else {
        return;
    };
    // TST-10: a block can itself be the code argument. Exclude the
    // protected body by its role, keeping any extra arguments for recovery.
    let extras = extras(body);
    let arguments: Vec<Use> = inputs
        .iter()
        .filter(|input| matches!(input.role, InputRole::Operand(Operand::Code)))
        .map(|input| input.value)
        .chain(
            extras
                .get(&assertion.site)
                .into_iter()
                .flat_map(|rest| rest.iter().copied()),
        )
        .map(|argument| own(body, argument))
        .filter(|argument| body.origin(argument.at).is_written())
        .collect();
    let Some(first) = arguments.first() else {
        // The parser already reported a missing argument.
        return;
    };
    let code = match arguments.as_slice() {
        [literal] if matches!(body.term(literal.term), Term::Atom(Literal::String(_))) => body
            .origin(literal.at)
            .tokens
            .first()
            .filter(|(_, token)| token.is_string())
            .and_then(|(_, token)| decode_string(&token.text).ok()),
        _ => None,
    };
    if code
        .as_deref()
        .is_some_and(|code| module.accepts_code(code))
    {
        return;
    }
    let message = match &code {
        Some(code) => format!("`{code}` is no accepted code of this module"),
        None => "`raises` names one accepted code of this module, as a string literal".to_string(),
    };
    diagnostics.emit(
        error(
            Category::Type,
            codes::TEST_RAISES_CODE,
            Location::new(file, body.origin(first.at).span),
            message,
            "TST-10",
        )
        .with_note(
            "a module accepts the catalogue's execution codes, such as `value.missing_key`, \
             the codes of its `errors` block, and those of the modules it imports",
        ),
    );
}

/// The body of a source (SOURCE-1): "A temporal `fn` whose body has a
/// `yield` is a source: a node that produces its output and has no
/// temporal parameters. It injects `clock`, `logger`, and
/// `global_state`, and not `out`, `scheduler`, or `alarm` ... A source
/// with no declaration and no hook has a body of statements, `yield`
/// among them. One with an `inject`, a `cache`, a `state`, a `start`,
/// or a `stop` has its declarations, then `start`, then one block that
/// holds every `yield`, then `stop`, and nothing else; the block is
/// `{ ... }`, a `while`, or a `for` ... a source declares no `var`. A
/// source has no `when`."
fn source_body(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    let rejected = |diagnostics: &mut Diagnostics, at: Location, message: String| {
        diagnostics.emit(error(
            Category::Phase,
            codes::SOURCE_STATEMENT,
            at,
            message,
            "SOURCE-1",
        ));
    };
    let name = &declaration.name;
    let span = |site: OriginId| Location::new(file, body.origin(site).span);
    // SOURCE-1 forbids temporal inputs. A function parameter is fixed
    // at compile time (FN-17), so it supplies no input. The parameters
    // are its configuration's and then its own, as written (FN-18).
    for parameter in body
        .declaration
        .configuration
        .iter()
        .chain(&body.declaration.parameters)
    {
        let constant = parameter.passing == crate::body::terms::Passing::Const;
        let function = parameter.annotation.is_some_and(|ty| {
            matches!(
                body.term(own(body, ty).term),
                Term::Apply {
                    head: Head::Primitive(Primitive::Type(TypeConstructor::Function(_))),
                    ..
                }
            )
        });
        if !constant && !function {
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::SOURCE_INPUT,
                    span(parameter.at),
                    format!("`{name}` is a source, and has no temporal parameter"),
                    "SOURCE-1",
                )
                .with_note("a source takes its configuration as `const` parameters"),
            );
        }
    }
    let constructs = own_constructs(body, roots(body));
    let statements = statements(body);
    let in_body = |site: OriginId| {
        statements
            .as_ref()
            .is_some_and(|statements| statements.iter().any(|statement| statement.at == site))
    };
    for construct in &constructs {
        let site = construct.site;
        let kind = construct_of(body, construct.term);
        match kind {
            // "A source has no `when`", wherever it is written.
            Some(Construct::When) => {
                if let Some((_, at)) = keyword(body, site, file) {
                    diagnostics.emit(error(
                        Category::Phase,
                        codes::SOURCE_WHEN,
                        at,
                        format!("`{name}` is a source, and a source has no `when`"),
                        "SOURCE-1",
                    ));
                }
            }
            // "A source declares no `var`."
            None if is_var(body, construct.term) => {
                rejected(
                    diagnostics,
                    span(site),
                    format!(
                        "`{name}` is a source, and a source declares no `var`: what it keeps \
                         from one `yield` to the next is a `cache` or a `state`"
                    ),
                );
            }
            // It injects `clock`, `logger` and `global_state`, and no
            // other (`Injectable::verdict`). That is one report for the
            // statement, which says each name it refuses.
            Some(Construct::Inject) => {
                let refused: Vec<(&TokenSite, Refusal)> = names(body, site)
                    .filter_map(|name| Some((name, refused_by_phase(name, Owner::Source)?)))
                    .collect();
                if let Some((_, refusal)) = refused.first() {
                    let taken: Vec<String> = (refused.iter())
                        .map(|(name, _)| format!("`{}`", name.text))
                        .collect();
                    let message = format!(
                        "`{name}` is a source, and does not inject {}: it injects `clock`, \
                         `logger` and `global_state` alone",
                        taken.join(" or ")
                    );
                    diagnostics.emit(refuse(refusal, span(site), message));
                }
            }
            _ => {}
        }
        // TIME-5 has the declarations and the lifecycle hooks at the
        // level of the body, in a source as in any node.
        if kind.is_some_and(|kind| kind.is_declaration() || matches!(kind, Construct::Lifecycle(_)))
            && !in_body(site)
            && let Some((word, at)) = keyword(body, site, file)
        {
            diagnostics.emit(error(
                Category::Phase,
                codes::NODE_NESTED,
                at,
                format!(
                    "`{}` stands in a node's body itself, and not inside another block",
                    word.text
                ),
                "TIME-5",
            ));
        }
    }
    let Some(statements) = statements else {
        return;
    };
    // "A source with no declaration and no hook has a body of
    // statements, `yield` among them."
    let outside_block =
        |kind: Construct| kind.is_declaration() || matches!(kind, Construct::Lifecycle(_));
    let structured = statements
        .iter()
        .any(|statement| construct_of(body, statement.term).is_some_and(outside_block));
    if !structured {
        return;
    }
    // "Its declarations, then `start`, then one block that holds every
    // `yield`, then `stop`, and nothing else". Each statement has a
    // place in that order, and none comes before one it follows.
    #[derive(Clone, Copy, PartialEq, PartialOrd)]
    enum Place {
        Declarations,
        Start,
        Block,
        Stop,
    }
    let mut reached = Place::Declarations;
    // Where the block, `start` and `stop` were first written.
    let mut block: Option<Location> = None;
    let mut lifecycle: Vec<(Hook, Location)> = Vec::new();
    for statement in &statements {
        let at = span(statement.at);
        let kind = construct_of(body, statement.term);
        // `{ ... }` as a statement is a block in an expression statement:
        // a region the statement wraps. A statement loop collects
        // nothing.
        let is_block = match body.term(statement.term) {
            Term::Iterate {
                collect: CollectionMode::Nothing,
                ..
            } => true,
            Term::Region { .. } => {
                body.origin(statement.at).wrapped == Some(body.term_site(statement.term))
            }
            _ => false,
        };
        // SOURCE-1: neither initializers nor lifecycle hooks belong to
        // the generator block. Nested functions have their own bodies.
        if kind.is_some_and(outside_block)
            && let Some((word, _)) = keyword(body, statement.at, file)
        {
            for inner in own_constructs(body, [*statement]) {
                if construct_of(body, inner.term) == Some(Construct::Yield) {
                    rejected(
                        diagnostics,
                        span(inner.site),
                        format!(
                            "a source yields in its one block, and this `yield` is in `{}`",
                            word.text
                        ),
                    );
                }
            }
        }
        let place = if kind.is_some_and(Construct::is_declaration) {
            Place::Declarations
        } else if let Some(Construct::Lifecycle(marker)) = kind {
            let Some((word, word_at)) = keyword(body, statement.at, file) else {
                continue;
            };
            // TIME-5: "At most one start and one stop are admitted."
            match lifecycle.iter().find(|(earlier, _)| *earlier == marker) {
                Some((_, first)) => {
                    diagnostics.emit(
                        error(
                            Category::Phase,
                            codes::NODE_DUPLICATE_HOOK,
                            word_at,
                            format!("a node has one `{}`, and this is a second", word.text),
                            "TIME-5",
                        )
                        .with_related(*first, "the first"),
                    );
                    continue;
                }
                None => lifecycle.push((marker, word_at)),
            }
            if marker == Hook::Start {
                Place::Start
            } else {
                Place::Stop
            }
        } else if is_block {
            if let Some(first) = block {
                diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::SOURCE_STATEMENT,
                        at,
                        format!(
                            "`{name}` has one block that holds every `yield`, and this is a second"
                        ),
                        "SOURCE-1",
                    )
                    .with_related(first, "the first"),
                );
                continue;
            }
            block = Some(at);
            Place::Block
        } else if kind == Some(Construct::When) {
            // Reported above, as `source.when`.
            continue;
        } else {
            rejected(
                diagnostics,
                at,
                format!(
                    "`{name}` is a source with a declaration or a hook: its body is its \
                     declarations, `start`, one block that holds every `yield`, and `stop`"
                ),
            );
            continue;
        };
        if place < reached {
            if place == Place::Declarations {
                // TIME-5: "State/cache/inject declarations precede
                // executable hooks", and so the block they run around.
                if let Some((word, word_at)) = keyword(body, statement.at, file) {
                    diagnostics.emit(error(
                        Category::Phase,
                        codes::NODE_DECLARATION_ORDER,
                        word_at,
                        format!(
                            "`{}` follows a hook or the block: a source's declarations come \
                             first",
                            word.text
                        ),
                        "TIME-5",
                    ));
                }
            } else {
                rejected(
                    diagnostics,
                    at,
                    format!(
                        "`{name}` is out of order here: a source has its declarations, then \
                         `start`, then its one block, then `stop`"
                    ),
                );
            }
        } else {
            reached = place;
        }
    }
}

/// The body of a node: its declarations and then its hooks, and nothing
/// else (FN-2). `body` is the declaration's, with whether it is a
/// source.
fn node_body(
    declaration: &Declaration,
    (body, source): (&OwnerBody, bool),
    file: FileId,
    outputless: bool,
    diagnostics: &mut Diagnostics,
) {
    // A source is a node of another shape, with statements and `yield`
    // (SOURCE-1).
    if source {
        // SOURCE-1: "A source declares a result, which is what it exists
        // to publish: one with no result arrow rejects."
        if body.root(Slot::Result).is_none() {
            diagnostics.emit(error(
                Category::Phase,
                codes::SOURCE_RESULT,
                declaration.at,
                format!(
                    "`{}` is a source and must declare a result",
                    declaration.name
                ),
                "SOURCE-1",
            ));
        }
        source_body(declaration, body, file, diagnostics);
        return;
    }
    let statements = statements(body);
    // TIME-3: "A `when` nested in another block is rejected." TIME-5
    // has the declarations and the lifecycle hooks at the same level:
    // they "precede executable hooks", and "At most one start and one
    // stop are admitted."
    for construct in own_constructs(body, roots(body)) {
        let in_body = statements.as_ref().is_some_and(|statements| {
            statements
                .iter()
                .any(|statement| statement.at == construct.site)
        });
        let Some(kind) = construct_of(body, construct.term).filter(|kind| kind.is_node()) else {
            continue;
        };
        if in_body {
            continue;
        }
        let Some((word, at)) = keyword(body, construct.site, file) else {
            continue;
        };
        diagnostics.emit(error(
            Category::Phase,
            codes::NODE_NESTED,
            at,
            format!(
                "`{}` stands in a node's body itself, and not inside another block",
                word.text
            ),
            if kind == Construct::When {
                "TIME-3"
            } else {
                "TIME-5"
            },
        ));
    }
    let Some(statements) = statements else {
        return;
    };
    // The first hook, once one is met: a declaration after it is out of
    // order.
    let mut hook: Option<Location> = None;
    // Where `start` and `stop` were first written.
    let mut lifecycle: Vec<(Hook, Location)> = Vec::new();
    for statement in &statements {
        let Some(kind) = construct_of(body, statement.term).filter(|kind| kind.is_node()) else {
            // FN-2: "and nothing else: a local that every hook reads is
            // a `cache`, and work done once belongs in `start`."
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::NODE_STATEMENT,
                    Location::new(file, body.origin(statement.at).span),
                    format!(
                        "`{}` is a node, and its body holds only its declarations and its hooks",
                        declaration.name
                    ),
                    "FN-2",
                )
                .with_note(
                    "a local that every hook reads is a `cache`, and work done once belongs \
                     in `start`",
                ),
            );
            continue;
        };
        let Some((word, at)) = keyword(body, statement.at, file) else {
            continue;
        };
        if kind.is_declaration() {
            // TIME-5: "State/cache/inject declarations precede
            // executable hooks."
            if let Some(hook) = hook {
                diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::NODE_DECLARATION_ORDER,
                        at,
                        format!(
                            "`{}` follows a hook: a node's declarations come before its hooks",
                            word.text
                        ),
                        "TIME-5",
                    )
                    .with_related(hook, "the first hook"),
                );
            }
            // TIME-7: `inject out` "is rejected for outputless
            // functions."
            if kind == Construct::Inject && outputless {
                for name in names(body, statement.at).filter(|name| &*name.text == "out") {
                    out_without_result(
                        Location::new(file, name.span),
                        &declaration.name,
                        diagnostics,
                    );
                }
            }
        } else if kind.is_hook() {
            hook.get_or_insert(at);
            if let Construct::Lifecycle(marker) = kind {
                // TIME-5: "At most one start and one stop are admitted."
                match lifecycle.iter().find(|(earlier, _)| *earlier == marker) {
                    Some((_, first)) => {
                        diagnostics.emit(
                            error(
                                Category::Phase,
                                codes::NODE_DUPLICATE_HOOK,
                                at,
                                format!("a node has one `{}`, and this is a second", word.text),
                                "TIME-5",
                            )
                            .with_related(*first, "the first"),
                        );
                    }
                    None => lifecycle.push((marker, at)),
                }
            }
        }
    }
}

/// TIME-7: `out` requires a result, including in a native contract.
pub(crate) fn out_without_result(at: Location, name: &str, diagnostics: &mut Diagnostics) {
    diagnostics.emit(error(
        Category::Injectable,
        codes::INJECT_OUT_WITHOUT_RESULT,
        at,
        format!("`out` is a node's result, and `{name}` declares none"),
        "TIME-7",
    ));
}
