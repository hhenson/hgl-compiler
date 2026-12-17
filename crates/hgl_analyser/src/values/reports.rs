//! Observations of GEN-5 during typing. A later read can settle an open
//! call or read its payload. Keep those observations append-only so that
//! Results can undo them and a cached reading can replay them (#1039).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::{Typer, Written};
use crate::declared::mentions;
use crate::hir::TypePackArgument;
use crate::types::Argument as Binding;
use crate::{
    Declaration, DeclarationKind, Module, OperatorRef, TestCandidateScope, Type, selections::*,
};

/// The requested output and the decision made with that request.
type Decision = (Option<Requested>, Outcome);

#[derive(Clone)]
pub(super) enum Event {
    /// Open a written site even when checking exits before admission (ERR-9).
    Site(Rc<Call>),
    /// The decision for the name or symbol at this location.
    Decision(Location, Option<TestCandidateScope>, Rc<Decision>),
    /// GEN-7: this default's call depends on an enclosing parameter.
    PerInstance(Location),
    /// GEN-7: this expression will receive a result request at specialization.
    OpenPlace(Location),
    /// An implicit result read at a whole expression (ERR-12, ERR-15).
    Read(Location, Read),
    /// A comparison called by a default at this operator token (OPS-12).
    Comparison(Location, Rc<(Identity, bool, Selected)>),
}

/// OPS-12: the equality checked in each concrete inequality default
/// for a particular module's visible candidates (TST-1).
#[derive(Clone, Debug, Default)]
pub(crate) struct TestEqualities(HashMap<(TestCandidateScope, Location), Decision>);

impl TestEqualities {
    pub(super) fn record(&mut self, scope: TestCandidateScope, reports: Reports) {
        for call in reports.finish(None) {
            if direct_equality(&call) {
                self.0.insert(
                    (scope, call.enclosing.identity.at),
                    (call.requested, call.outcome),
                );
            }
        }
    }
}

fn direct_equality(call: &Call) -> bool {
    call.enclosing.kind == Kind::Candidate
        && call.enclosing.part == Part::Body
        && call.enclosing.identity.module == crate::Program::CORE
        && call.enclosing.identity.name == "ne_"
        && call.operator.module == crate::Program::CORE
        && call.operator.name == "eq_"
}

/// GEN-4, GEN-8: the resolved members of each complete output set
/// and the generic slot each member names before substitution.
#[derive(Default)]
pub(super) struct ResultOrigins {
    sets: Vec<Vec<(Type, Option<usize>)>>,
}

impl ResultOrigins {
    pub(super) fn record(&mut self, types: &[Type], slots: Vec<Option<usize>>) {
        self.sets.push(types.iter().cloned().zip(slots).collect());
    }

    /// Only surviving results matter. For each one, at least one
    /// conjunct must require a written destination. All ways of giving
    /// that result in that conjunct must agree, even for equal bindings
    /// of distinct parameters. A literal or inferred slot gives no proof.
    pub(super) fn destination<'a>(
        &self,
        fixed: &'a [Option<Binding>],
        among: Option<&[Type]>,
    ) -> Option<&'a Type> {
        fn same<'a>(mut choices: impl Iterator<Item = Option<&'a Type>>) -> Option<&'a Type> {
            let first = choices.next().flatten()?;
            choices.all(|choice| choice == Some(first)).then_some(first)
        }

        let supplied = |slot: Option<usize>| match fixed.get(slot?)?.as_ref()? {
            Binding::Type(ty) => Some(ty),
            _ => None,
        };
        same(among?.iter().map(|result| {
            self.sets.iter().find_map(|set| {
                same(
                    set.iter()
                        .filter(|(ty, _)| ty == result)
                        .map(|(_, slot)| supplied(*slot)),
                )
            })
        }))
    }
}

/// Optional selection output shared by the lexical body readers.
#[derive(Default)]
pub(crate) struct Reports(RefCell<Vec<Event>>);

impl Reports {
    pub(super) fn len(&self) -> usize {
        self.0.borrow().len()
    }

    pub(super) fn truncate(&self, len: usize) {
        self.0.borrow_mut().truncate(len);
    }

    pub(super) fn since(&self, start: usize) -> Box<[Event]> {
        self.0.borrow()[start..].into()
    }

    pub(super) fn replay(&self, reports: &[Event]) {
        self.0.borrow_mut().extend_from_slice(reports);
    }

    pub(super) fn push(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }

    /// GEN-7, EXPR-8, EXPR-9: the lexical reader erases a generic
    /// expectation. Follow the written entries that will receive it on
    /// specialization, keeping closed positions in the same literal.
    fn default_place(&self, written: Written<'_>, place: &Type, own: &[Location]) {
        if !mentions(place, own) {
            return;
        }
        let node = written.ungrouped();
        let place = super::fit::not_null(Some(place)).unwrap_or(place);
        // ERR-2: the tag passes only its chosen side to the payload.
        if let Some((success, payload)) = node.tagged_payload() {
            let side = match place {
                Type::Result { value, error } => {
                    super::results::tagged_side(success, value, error).0
                }
                Type::Parameter { .. } | Type::PackMember { .. } => place,
                _ => return,
            };
            self.default_place(payload, side, own);
        } else if node.aggregate().is_some() {
            match place {
                Type::List { element, .. } | Type::Set(element) => {
                    for entry in node.entries() {
                        self.default_place(entry, element, own);
                    }
                }
                Type::Tuple(types) => {
                    for (entry, ty) in node.entries().zip(types) {
                        self.default_place(entry, ty, own);
                    }
                }
                Type::Dict { key, value } => {
                    for pair in node.entries().filter(|entry| entry.pair()) {
                        for (entry, ty) in pair.entries().zip([key, value]) {
                            self.default_place(entry, ty, own);
                        }
                    }
                }
                // The whole aggregate shape is still open.
                Type::Parameter { .. } | Type::PackMember { .. } => {
                    for entry in node.entries() {
                        self.default_place(entry, place, own);
                    }
                }
                _ => {}
            }
        } else {
            match node.term() {
                // EXPR-17: the collected expression takes the element
                // request. The iteration domain has its own context.
                crate::body::Term::Iterate {
                    collect: crate::body::terms::CollectionMode::List,
                    ..
                } => {
                    if let Some(entry) = node.retain().iteration_body() {
                        match place {
                            Type::List { element, .. } => {
                                self.default_place(entry.view(), element, own)
                            }
                            Type::Parameter { .. } | Type::PackMember { .. } => {
                                self.default_place(entry.view(), place, own)
                            }
                            _ => {}
                        }
                    }
                }
                // CTRL-10: only the branch results receive the request.
                crate::body::Term::Region { .. } => {
                    if let Some(tail) = node.retain().tail() {
                        self.default_place(tail.view(), place, own);
                    }
                }
                crate::body::Term::Select { .. } => {
                    for branch in [true, false]
                        .into_iter()
                        .filter_map(|yes| node.retain().branch(yes))
                    {
                        self.default_place(branch.view(), place, own);
                    }
                }
                _ => self.push(Event::OpenPlace(node.at())),
            }
        }
    }

    /// Join each committed decision to its source site. The last reading
    /// stands where a graph settled the same operator more than once.
    pub(crate) fn finish(self, equalities: Option<&TestEqualities>) -> Vec<Call> {
        let mut scopes = HashMap::new();
        let mut records = Vec::<Call>::new();
        let mut sites = HashMap::new();
        let mut expressions = HashMap::new();
        let mut implied = HashMap::new();
        let mut per_instance = std::collections::HashSet::new();
        for event in self.0.into_inner() {
            match event {
                Event::Site(site) => {
                    let site = Rc::unwrap_or_clone(site);
                    let index = *sites
                        .entry((site.operator_at, site.origin))
                        .or_insert(records.len());
                    if site.origin == Origin::Written {
                        expressions.insert(site.call, index);
                    }
                    if index == records.len() {
                        records.push(site);
                    } else {
                        records[index] = site;
                    }
                }
                Event::Decision(at, scope, decision) => {
                    if let Some(&i) = sites.get(&(at, Origin::Written)) {
                        if let Some(scope) = scope {
                            scopes.insert(at, scope);
                        }
                        (records[i].requested, records[i].outcome) = Rc::unwrap_or_clone(decision);
                    }
                }
                Event::PerInstance(at) => {
                    per_instance.insert(at);
                }
                Event::OpenPlace(at) => {
                    if let Some(&i) = expressions.get(&at)
                        && !matches!(records[i].requested, Some(Requested { written: true, .. }))
                    {
                        per_instance.insert(records[i].operator_at);
                    }
                }
                Event::Read(at, read) => {
                    if let Some(&i) = expressions.get(&at)
                        && let Outcome::Selected(selected) = &mut records[i].outcome
                    {
                        selected.result.reads.push(read);
                    }
                }
                Event::Comparison(at, comparison) => {
                    if let Some(&i) = sites.get(&(at, Origin::Written)) {
                        let (operator, exported, selected) = Rc::unwrap_or_clone(comparison);
                        let parent = &records[i];
                        if let Outcome::Selected(outer) = &parent.outcome {
                            let requested = selected
                                .result
                                .given
                                .clone()
                                .map(|ty| Requested { ty, written: false });
                            implied.insert(
                                (at, operator.at),
                                implied_comparison(
                                    parent,
                                    outer,
                                    operator,
                                    exported,
                                    (requested, Outcome::Selected(Box::new(selected))),
                                ),
                            );
                        }
                    }
                }
            }
        }
        // OPS-12: concrete inequality defaults call equality directly.
        // Reuse the call checked in core before filtering supplied files.
        // Its enclosing declaration identifies the exact selected default.
        let direct: HashMap<_, _> = records
            .iter()
            .filter(|call| direct_equality(call))
            .map(|call| (call.enclosing.identity.at, call))
            .collect();
        for parent in &records {
            if let Outcome::Selected(outer) = &parent.outcome
                && let Some(call) = direct.get(&outer.candidate.identity.at)
            {
                // TST-1: a test may add candidates even to a core call.
                // Never infer a test decision from the production body.
                let decision = match scopes.get(&parent.operator_at) {
                    None => (call.requested.clone(), call.outcome.clone()),
                    Some(scope) => equalities
                        .and_then(|checked| checked.0.get(&(*scope, outer.candidate.identity.at)))
                        .cloned()
                        .unwrap_or((
                            None,
                            Outcome::NotJudged {
                                reason: "The default was not checked in this test scope.",
                            },
                        )),
                };
                implied.insert(
                    (parent.operator_at, call.operator.at),
                    implied_comparison(
                        parent,
                        outer,
                        call.operator.clone(),
                        call.exported,
                        decision,
                    ),
                );
            }
        }
        records.extend(implied.into_values());
        records.retain(|record| !per_instance.contains(&record.operator_at));
        records.sort_by_key(|call| {
            (
                call.call.file,
                call.call.span,
                call.origin != Origin::Written,
                call.operator.at.file,
                call.operator.at.span,
            )
        });
        records
    }
}

/// OPS-12: attribute the comparison to the trigger and its operands.
/// The default supplies any options omitted at the written site.
fn implied_comparison(
    parent: &Call,
    outer: &Selected,
    operator: Identity,
    exported: bool,
    (requested, mut outcome): Decision,
) -> Call {
    if let Outcome::Selected(selected) = &mut outcome {
        for (parameter, source) in selected.parameters.iter_mut().zip(&outer.parameters) {
            for (argument, value) in parameter.arguments.iter_mut().zip(&source.arguments) {
                argument.at = value.at;
            }
        }
    }
    Call {
        call: parent.call,
        operator_at: parent.operator_at,
        enclosing: parent.enclosing.clone(),
        form: Form::Named,
        origin: Origin::Implied("OPS-12"),
        operator,
        exported,
        setting: Setting::ValueBody,
        requested,
        outcome,
    }
}

pub(super) fn identity(module: &Module, declaration: &Declaration) -> Identity {
    Identity {
        module: module.path.clone(),
        test: declaration.test_owner.map(|i| module.tests[i].name.clone()),
        name: declaration.name.clone(),
        at: declaration.at,
    }
}

impl<'a> Typer<'a> {
    pub(super) fn report_calls(mut self, reports: Option<&'a Reports>, part: Part) -> Self {
        // GEN-6, GEN-7: independent defaults are decided once at their
        // declaration. Generic bodies still await their instances.
        if self.env.signature.generics.is_empty() || part == Part::Default {
            self.results.reports = reports;
            self.results.part = part;
        }
        self
    }

    /// UNIT-8, GEN-7: the lexical read drops a generic expectation
    /// as a whole. Aggregates and tagged results can still contain
    /// closed positions. Read their selections with the declared context in a
    /// private reader, leaving the default's diagnostics and HIR alone.
    pub(super) fn default_expression(
        &mut self,
        written: Written<'_>,
        expected: &Type,
        declared: &Type,
    ) -> crate::hir::Expr {
        let Some(reports) = self
            .results
            .reports
            .filter(|_| !self.env.signature.generics.is_empty())
        else {
            return self.expression_use(written, Some(expected));
        };
        let own = self.env.generic_locations();
        if !mentions(declared, &own) {
            return self.expression_use(written, Some(expected));
        }
        let contextual = matches!(expected, Type::Unknown)
            && declared.any_part(
                &|ty| {
                    matches!(
                        ty,
                        Type::Tuple(_)
                            | Type::Dict { .. }
                            | Type::List { size: Some(_), .. }
                            | Type::Result { .. }
                    )
                },
                &|_| false,
            );
        let value = if contextual {
            self.results.reports = None;
            let value = self.expression_use(written, Some(expected));
            self.results.reports = Some(reports);
            self.report_default_slots(reports, written, declared, &own);
            value
        } else {
            self.expression_use(written, Some(expected))
        };
        reports.default_place(written, declared, &own);
        value
    }

    // Give the ordinary literal reader the closed slots without
    // introducing provisional requests in their open siblings.
    fn report_default_slots(
        &self,
        reports: &Reports,
        written: Written<'_>,
        declared: &Type,
        own: &[Location],
    ) {
        let selecting = RefCell::default();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let mut reader = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics)
            .report_calls(Some(reports), Part::Default);
        reader.modes = self.modes.clone();
        reader.modes.reporting_default_slots = true;
        let unknown = Binding::Type(Type::Unknown);
        let map: Vec<_> = own.iter().map(|&at| (at, &unknown)).collect();
        let context = crate::substitute_within(declared, &map);
        reader.expression_use(written, Some(&context));
    }

    fn enclosing(&self) -> Enclosing {
        let module = self.env.module;
        let owner = self.env.declaration;
        let mut name = identity(module, owner);
        let kind = if self.env.testing()
            || module
                .tests
                .iter()
                .any(|test| Some(test.owner) == owner.owner)
        {
            Kind::Test
        } else if self.env.applying()
            || module
                .run
                .as_ref()
                .is_some_and(|run| Some(run.owner) == owner.owner)
        {
            name.name.clone_from(&module.path);
            name.at = module.application_at().unwrap_or(owner.at);
            Kind::Application
        } else {
            match owner.kind {
                DeclarationKind::Constant => Kind::Constant,
                DeclarationKind::Struct => Kind::Struct,
                DeclarationKind::Operator => Kind::Operator,
                kind if kind.candidate().is_some() => Kind::Candidate,
                _ => Kind::Function,
            }
        };
        let callable = matches!(kind, Kind::Function | Kind::Candidate | Kind::Operator);
        Enclosing {
            identity: name,
            kind,
            role: callable.then(|| owner.kind.role()).flatten(),
            part: self.results.part,
            signature: callable.then(|| self.env.signature.clone()),
        }
    }

    /// GEN-7: a call relying on an enclosing generic parameter or
    /// requirement has no single lexical decision.
    pub(super) fn report_per_instance(&self, at: Location) {
        if let Some(reports) = self.results.reports {
            reports.push(Event::PerInstance(at));
        }
    }

    /// GEN-7, GEN-8: written arguments can forward a parameter even
    /// when the operands and the receiving template are concrete.
    pub(super) fn report_bindings(
        &self,
        at: Location,
        fixed: &[Option<Binding>],
        pack: Option<&TypePackArgument>,
    ) {
        if self.results.reports.is_none() || self.env.signature.generics.is_empty() {
            return;
        }
        let own = self.env.generic_locations();
        if fixed.iter().flatten().any(|binding| match binding {
            Binding::Type(ty) => mentions(ty, &own),
            Binding::Constant(c) => c.value.names_one_of(&own),
            Binding::NoResult => false,
        }) || pack.is_some_and(|pack| {
            pack.types.iter().any(|ty| mentions(ty, &own))
                || pack.forwarded_from.is_some_and(|at| own.contains(&at))
        }) {
            self.report_per_instance(at);
        }
    }

    pub(super) fn report_site(
        &self,
        operator: OperatorRef,
        call: Location,
        at: Location,
        form: Form,
        expected: Option<&Type>,
    ) {
        if let Some(reports) = self.results.reports {
            reports.push(Event::Site(Rc::new(
                self.report_header(operator, call, at, form, expected),
            )));
        }
    }

    pub(super) fn report_header(
        &self,
        operator: OperatorRef,
        call: Location,
        operator_at: Location,
        form: Form,
        expected: Option<&Type>,
    ) -> Call {
        let module = &self.env.program.modules[operator.module];
        let declaration = &module.declarations[operator.declaration];
        Call {
            call,
            operator_at,
            enclosing: self.enclosing(),
            form,
            origin: Origin::Written,
            operator: identity(module, declaration),
            exported: declaration.exported,
            setting: if self.modes.graph {
                Setting::Composition
            } else if self.modes.value_code {
                Setting::ValueCode
            } else {
                Setting::ValueBody
            },
            requested: expected
                .filter(|ty| super::fit::whole(ty))
                .map(|ty| Requested {
                    ty: ty.clone(),
                    written: false,
                }),
            outcome: Outcome::NotJudged {
                reason: "The inputs or output did not settle candidate selection.",
            },
        }
    }
}
