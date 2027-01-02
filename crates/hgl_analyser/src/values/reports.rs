//! Observations of GEN-5 during typing. A later read can settle an open
//! call or read its payload. Keep those observations append-only so that
//! Results can undo them and a cached reading can replay them (#1039).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::call_terms::CallKeys;
use super::candidates::Given;
use super::fit::open_slot;
use super::read_results::{Event, Reports};
use super::{Typer, Written};
use crate::declared::{mentions, substitute_within};
use crate::hir::TypePackArgument;
use crate::instance_set::Decision;
pub(crate) use crate::instance_set::TestEqualities;
use crate::types::{Argument as Binding, GenericKind};
use crate::{
    Declaration, DeclarationKind, Module, OperatorRef, TestCandidateScope, Type, selections::*,
};

/// The equality that each concrete inequality default called in a reading for
/// the candidates of `scope` ([`TestEqualities`]).
pub(super) fn direct_equalities(
    scope: TestCandidateScope,
    reports: Reports,
) -> impl Iterator<Item = ((TestCandidateScope, Location), Decision)> {
    (reports.finish(None).into_iter())
        .filter(direct_equality)
        .map(move |call| {
            let at = (scope, call.enclosing.identity.at);
            (at, (call.requested, call.outcome))
        })
}

/// Why a call whose selection no reading has completed is not judged.
const UNJUDGED: &str = "The inputs or output did not settle candidate selection.";

/// GEN-7: whether a known binding depends on a parameter declared at `own`.
fn names_generic(bindings: &[Option<Binding>], own: &[Location]) -> bool {
    bindings.iter().flatten().any(|binding| match binding {
        Binding::Type(ty) => mentions(ty, own),
        Binding::Constant(c) => c.value.names_one_of(own),
        Binding::NoResult => false,
    })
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

    /// GEN-8, FN-17: a written argument can determine the result inside
    /// a type constructor. All the result's variables must be supplied,
    /// and writing an unrelated input cannot make a fixed result written.
    pub(super) fn written<'a>(
        &self,
        public: &crate::Signature,
        fixed: &'a [Option<Binding>],
        result: Option<&'a Type>,
        among: Option<&[Type]>,
    ) -> Option<&'a Type> {
        let pattern = public.result.as_ref()?;
        let mut supplied = false;
        for (parameter, binding) in public.generics.iter().zip(fixed) {
            if mentions(pattern, &[parameter.at]) {
                if binding.is_none() {
                    return self.destination(fixed, among);
                }
                supplied = true;
            }
        }
        if supplied {
            result
        } else {
            self.destination(fixed, among)
        }
    }

    /// Only surviving results matter. For each one, at least one
    /// conjunct must require a written destination. All ways of giving
    /// that result in that conjunct must agree, even for equal bindings
    /// of distinct parameters. A literal or inferred slot gives no proof.
    fn destination<'a>(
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

/// EXPR-8/9, EXPR-17, ERR-2: when even the outer shape awaits
/// specialization, propagate the symbolic parameter to each payload.
/// These private contexts are only dependency markers, never HIR types
/// returned by the analyser.
pub(super) fn open_shape(node: Written<'_>, expected: Option<&Type>) -> Option<Type> {
    use crate::body::{
        Term,
        terms::{Aggregate, CollectionMode},
    };
    let parameter @ (Type::Parameter { .. } | Type::PackMember { .. }) =
        super::fit::not_null(expected)?
    else {
        return None;
    };
    let slot = || Box::new(parameter.clone());
    match node.aggregate() {
        Some(Aggregate::Product) => {
            Some(Type::Tuple(vec![parameter.clone(); node.entries().count()]))
        }
        Some(Aggregate::Braces) if !node.keyed() => Some(Type::Set(slot())),
        Some(_) if node.keyed() || node.entries().any(Written::pair) => Some(Type::Dict {
            key: slot(),
            value: slot(),
        }),
        Some(Aggregate::Sequence) => Some(Type::list(parameter.clone(), None)),
        _ if matches!(
            node.term(),
            Term::Iterate {
                collect: CollectionMode::List,
                ..
            }
        ) =>
        {
            Some(Type::list(parameter.clone(), None))
        }
        _ if node.tagged_payload().is_some() => Some(Type::Result {
            value: slot(),
            error: slot(),
        }),
        _ => None,
    }
}

impl Reports {
    /// Makes each call observed since `start` one of the cases of that call,
    /// which is read again for the others: a pass (CTRL-12) or a law's domain
    /// (GEN-9). A call that has cases of its own there keeps them.
    pub(super) fn list_cases(&self, start: usize) {
        let seen = self.since(start);
        let mut listed = std::collections::HashSet::new();
        // The last reading of a site stands, as in `finish`.
        for (index, event) in seen.iter().enumerate().rev() {
            let Event::Site(site) = event else {
                continue;
            };
            let (at, origin) = (site.operator_at, site.origin);
            if !listed.insert((at, origin)) {
                continue;
            }
            let mut case = Case {
                basis: None,
                requested: site.requested.clone(),
                outcome: site.outcome.clone(),
            };
            let mut has_cases = false;
            for event in &seen[index + 1..] {
                match event {
                    Event::Decision(site, _, decision)
                        if *site == at && origin == Origin::Written =>
                    {
                        (case.requested, case.outcome) = (**decision).clone();
                    }
                    Event::Basis(site, basis) if *site == at && origin == Origin::Written => {
                        case.basis = Some(*basis);
                    }
                    Event::Member(site, of, _) => has_cases |= (*site, *of) == (at, origin),
                    _ => {}
                }
            }
            if !has_cases {
                self.push(Event::Member(at, origin, Rc::new(case)));
            }
        }
    }

    /// Join each committed decision to its source site. The last reading
    /// stands where a graph settled the same operator more than once.
    pub(crate) fn finish(self, equalities: Option<&TestEqualities>) -> Vec<Call> {
        let every_call = self.every_call();
        let mut bases = HashMap::new();
        let mut members: HashMap<(Location, Origin), Vec<Case>> = HashMap::new();
        let mut scopes = HashMap::new();
        let mut records = Vec::<Call>::new();
        let mut sites = HashMap::new();
        let mut expressions = HashMap::new();
        let mut implied = HashMap::new();
        let mut pending_places = Vec::new();
        let mut per_instance = std::collections::HashSet::new();
        for event in self.into_events() {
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
                Event::Member(at, origin, case) => {
                    members
                        .entry((at, origin))
                        .or_default()
                        .push(Rc::unwrap_or_clone(case));
                }
                Event::Basis(at, basis) => {
                    bases.insert(at, basis);
                }
                Event::PerInstance(at) => {
                    per_instance.insert(at);
                }
                Event::OpenPlace(at) => pending_places.push(at),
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
        for at in pending_places {
            if let Some(&i) = sites.get(&(at, Origin::Written))
                && !matches!(records[i].requested, Some(Requested { written: true, .. }))
            {
                per_instance.insert(at);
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
        if every_call {
            settle_cases(&mut records, &bases, members);
        } else {
            records.retain(|record| !per_instance.contains(&record.operator_at));
        }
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

/// GEN-7: what settles each of `records` that is not decided once, and its
/// cases. An implied call has no basis of its own.
fn settle_cases(
    records: &mut [Call],
    bases: &HashMap<Location, Basis>,
    mut members: HashMap<(Location, Origin), Vec<Case>>,
) {
    for record in records {
        let site = (record.operator_at, record.origin);
        record.members = members.remove(&site).unwrap_or_default();
        record.basis = if !record.members.is_empty() {
            Some(Basis::Listed)
        } else if record.origin == Origin::Written {
            bases.get(&record.operator_at).copied()
        } else {
            None
        };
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
        basis: None,
        members: Vec::new(),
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
        // declaration. Generic bodies still await their instances, but
        // for `crate::open_calls`, which asks of every instance at once.
        if self.env.signature.generics.is_empty()
            || part == Part::Default
            || reports.is_some_and(Reports::every_call)
        {
            self.results.observe(reports, part);
        }
        self
    }

    /// Whether [`crate::open_calls`] asks for every call of this read.
    pub(super) fn observes_every_call(&self) -> bool {
        self.results.reports().is_some_and(Reports::every_call)
    }

    /// GEN-7: how the generic body read here settles the call at `at`.
    pub(super) fn report_basis(&self, at: Location, basis: Basis) {
        if let Some(reports) = self.results.reports() {
            reports.push(Event::Basis(at, basis));
        }
    }

    /// One of the cases of a [`Basis::Listed`] call, and its decision.
    pub(super) fn report_member(
        &self,
        at: Location,
        basis: Option<Basis>,
        (requested, outcome): Decision,
    ) {
        if let Some(reports) = self.results.reports() {
            let case = Case {
                basis,
                requested,
                outcome,
            };
            reports.push(Event::Member(at, Origin::Written, Rc::new(case)));
        }
    }

    /// What `read` observes in a private reader with the locals in scope
    /// here. Nothing else of it stays: no diagnostic, nothing it wrote in
    /// the program ([`crate::Program::read_apart`]), and none of the rereads
    /// and witness paths the body's own readings are allowed (EXPR-5,
    /// GEN-10b).
    pub(super) fn observed_apart(&self, read: impl FnOnce(&mut Typer<'_>)) -> Box<[Event]> {
        let Some(reports) = self.results.reports() else {
            return Box::default();
        };
        let _apart = self.env.program.read_apart();
        let selecting = RefCell::default();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let mut reader = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics)
            .report_calls(Some(reports), self.results.part());
        reader.flow = self.flow.clone();
        reader.modes = self.modes.clone();
        let start = reports.len();
        let mark = reader.mark();
        read(&mut reader);
        let seen = reports.since(start);
        reader.take_back(mark, false);
        seen
    }

    /// Reads one case of the call at `at` apart, and keeps what is decided
    /// for it. `occurs` is whether an instance is known to have the case.
    pub(super) fn report_case(
        &self,
        at: Location,
        occurs: bool,
        read: impl FnOnce(&mut Typer<'_>),
    ) {
        let seen = self.observed_apart(read);
        let decided = seen.iter().rev().find_map(|event| match event {
            Event::Decision(site, _, decision) if *site == at => Some((**decision).clone()),
            _ => None,
        });
        let unjudged = Outcome::NotJudged {
            reason: "The inputs or output did not settle candidate selection.",
        };
        let basis = (!occurs).then_some(Basis::Supposed);
        self.report_member(at, basis, decided.unwrap_or((None, unjudged)));
    }

    /// [`Typer::take_back`], but the calls observed since `mark` stay where
    /// [`crate::open_calls`] asks for them: no instance has read them yet.
    pub(super) fn take_back_observed(&mut self, mark: super::typer::Mark) {
        let seen = self
            .results
            .reports()
            .filter(|reports| reports.every_call())
            .map(|reports| (reports, reports.since(mark.results.reports)));
        self.take_back(mark, false);
        if let Some((reports, seen)) = seen {
            reports.replay(&seen);
        }
    }

    /// `x += y` is the call of `+` (EXPR-6). The ordinary report has no site
    /// for it.
    pub(super) fn report_compound_site(
        &self,
        operator: Option<OperatorRef>,
        call: Location,
        at: Location,
    ) {
        if let Some(operator) = operator
            && self.observes_every_call()
        {
            self.report_site(operator, call, at, Form::Binary, None);
        }
    }

    /// UNIT-8, GEN-7: the lexical read erases a generic expectation.
    /// Keep its HIR and diagnostics. In a private reader, let ordinary
    /// GEN-2 inference carry the declared type through function inputs,
    /// constructor fields and literal entries to each operator site.
    pub(super) fn default_expression(
        &mut self,
        written: Written<'_>,
        expected: &Type,
        declared: &Type,
    ) -> crate::hir::Expr {
        let Some(reports) = self
            .results
            .reports()
            .filter(|_| !self.env.signature.generics.is_empty())
        else {
            return self.expression_use(written, Some(expected));
        };
        if !matches!(expected, Type::Unknown | Type::Hole)
            || !mentions(declared, &self.env.generic_locations())
        {
            return self.expression_use(written, Some(expected));
        }
        let part = self.results.part();
        self.results.observe(None, part);
        let value = self.expression_use(written, Some(expected));
        self.results.observe(Some(reports), part);
        self.report_default_slots(reports, written, declared);
        value
    }

    // Keep the private reader off the stack of an ordinary default.
    fn report_default_slots(&self, reports: &Reports, written: Written<'_>, declared: &Type) {
        let _apart = self.env.program.read_apart();
        let selecting = RefCell::default();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let mut reader = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics)
            .report_calls(Some(reports), Part::Default);
        reader.modes = self.modes.clone();
        reader.modes.enter_default_slots();
        reader.expression_use(written, Some(declared));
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
                DeclarationKind::Enum => Kind::Enum,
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
            part: self.results.part(),
            signature: callable.then(|| self.env.signature.clone()),
        }
    }

    /// GEN-7: a call relying on an enclosing generic parameter or
    /// requirement has no single lexical decision.
    pub(super) fn report_per_instance(&self, at: Location) {
        if let Some(reports) = self.results.reports() {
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
        if self.results.reports().is_none() || self.env.signature.generics.is_empty() {
            return;
        }
        let own = self.env.generic_locations();
        if names_generic(fixed, &own)
            || pack.is_some_and(|pack| {
                pack.types.iter().any(|ty| mentions(ty, &own))
                    || pack.forwarded_from.is_some_and(|at| own.contains(&at))
            })
        {
            self.report_per_instance(at);
        }
    }

    /// GEN-7: a symbolic request leaves the site open unless GEN-8
    /// supplies an independent written destination.
    pub(super) fn report_site(
        &self,
        operator: OperatorRef,
        call: Location,
        at: Location,
        form: Form,
        expected: Option<&Type>,
    ) {
        if let Some(reports) = self.results.reports() {
            reports.push(Event::Site(Rc::new(
                self.report_header(operator, call, at, form, expected),
            )));
            if self.modes.reporting_default_slots()
                && expected.is_some_and(|ty| mentions(ty, &self.env.generic_locations()))
            {
                reports.push(Event::OpenPlace(at));
            }
        }
    }

    /// GEN-8, FN-17: the operator reference at `at` writes the output
    /// `written`, and is rejected before a candidate of it is judged.
    pub(super) fn report_written_request(&self, at: Location, written: &Type) {
        if let Some(reports) = self.results.reports()
            && super::fit::whole(written)
        {
            let requested = Requested {
                ty: written.clone(),
                written: true,
            };
            let outcome = Outcome::NotJudged { reason: UNJUDGED };
            reports.push(Event::Decision(
                at,
                self.env.test_candidates,
                Rc::new((Some(requested), outcome)),
            ));
        }
    }

    /// GEN-2, GEN-7: an open component cannot decide its own call.
    /// Keep compound contexts for operand inference so their closed
    /// components still reach the corresponding inputs.
    pub(super) fn default_operator_place<'t>(
        &self,
        operator: OperatorRef,
        public: &crate::Signature,
        fixed: &[Option<Binding>],
        expected: &'t Type,
    ) -> Option<&'t Type> {
        if !mentions(expected, &self.env.generic_locations()) {
            return Some(expected);
        }
        if open_slot(expected) {
            return None;
        }
        // GEN-8: a membership can already determine the destination.
        // Do not let a symbolic context bind its result parameter first.
        if fixed.iter().any(Option::is_some)
            && matches!(public.result, Some(Type::Parameter { .. }))
        {
            let own: Vec<_> = public.generics.iter().map(|g| g.at).collect();
            let map: Vec<_> = own
                .iter()
                .zip(fixed)
                .filter_map(|(&at, arg)| Some((at, arg.as_ref()?)))
                .collect();
            let mut origins = ResultOrigins::default();
            let listed = self.result_intersection(operator, public, &map, &own, Some(&mut origins));
            if let Ok(among) = listed
                && origins.destination(fixed, among.as_deref()).is_some()
            {
                return None;
            }
        }
        Some(expected)
    }

    /// GEN-2, GEN-7: keep what a symbolic request, `found`, says of each
    /// input of the operator. No candidate may fit before specialization, as
    /// for a fallible call whose success type is open. The operand is then
    /// read again in this place, where its closed parts still ask for their
    /// own types and its open parts leave their calls to the instances.
    pub(super) fn note_symbolic_places(
        &self,
        public: &crate::Signature,
        found: &[Option<Binding>],
        given: &mut [Given],
    ) {
        if !self.modes.reporting_default_slots()
            || !names_generic(found, &self.env.generic_locations())
        {
            return;
        }
        let packs: Vec<_> = public
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|generic| generic.at)
            .collect();
        let map = super::inference::partial_bindings(&public.generics, found);
        for argument in given.iter_mut().filter(|argument| argument.retried) {
            let Some(slot) = argument.key.public_parameter(public) else {
                continue;
            };
            let parameter = &public.parameters[slot];
            // GEN-10: the request does not say which entry of a pack this is.
            if parameter.pack.is_none() && !mentions(&parameter.ty, &packs) {
                argument.symbolic_place = Some(substitute_within(&parameter.ty, &map));
            }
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
            setting: if self.modes.graph() {
                Setting::Composition
            } else if self.modes.value_code() {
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
            outcome: Outcome::NotJudged { reason: UNJUDGED },
            basis: None,
            members: Vec::new(),
        }
    }
}

/// GEN-8: report the generic parameters a call leaves unresolved.
pub(super) fn unresolved_call<'n>(
    name: &str,
    at: Location,
    unresolved: impl IntoIterator<Item = &'n str>,
) -> hgl_diagnostics::Diagnostic {
    let names: Vec<_> = unresolved
        .into_iter()
        .map(|name| format!("`{name}`"))
        .collect();
    crate::error(
        hgl_diagnostics::Category::Type,
        crate::codes::GENERIC_UNRESOLVED,
        at,
        format!(
            "this call of `{name}` leaves {} unresolved: no argument and no expected type says what it is",
            names.join(", ")
        ),
        "GEN-8",
    )
}

/// GEN-8: true where both reports are of [`unresolved_call`] and name the same
/// parameters. The callee's name is left out: a call through an alias has the
/// alias where the body is declared, and the declared name in an instance.
pub(super) fn same_unresolved(
    left: &hgl_diagnostics::Diagnostic,
    right: &hgl_diagnostics::Diagnostic,
) -> bool {
    let parameters = |report: &hgl_diagnostics::Diagnostic| {
        (report.code.as_str() == crate::codes::GENERIC_UNRESOLVED && report.rule == Some("GEN-8"))
            .then(|| report.message.split_once("` leaves "))
            .flatten()
            .map(|(_, parameters)| parameters.to_string())
    };
    parameters(left).is_some_and(|left| parameters(right) == Some(left))
}
