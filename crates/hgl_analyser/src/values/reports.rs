//! Observations of GEN-5 during typing. A later read can settle an open
//! call or read its payload. Keep those observations append-only so that
//! Results can undo them and a cached reading can replay them (#1039).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::Typer;
use crate::{Declaration, DeclarationKind, Module, OperatorRef, Type, selections::*};

#[derive(Clone)]
pub(super) enum Event {
    /// Open a written site even when checking exits before admission (ERR-9).
    Site(Rc<Call>),
    /// The decision for the name or symbol at this location.
    Decision(Location, Rc<(Option<Requested>, Outcome)>),
    /// An implicit result read at a whole expression (ERR-12, ERR-15).
    Read(Location, Read),
    /// A comparison called by a default at this operator token (OPS-12).
    Comparison(Location, Rc<(Identity, bool, Selected)>),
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

    /// Join each committed decision to its source site. The last reading
    /// stands where a graph settled the same operator more than once.
    pub(crate) fn finish(self) -> Vec<Call> {
        let mut records = Vec::<Call>::new();
        let mut sites = HashMap::new();
        let mut expressions = HashMap::new();
        let mut implied = HashMap::new();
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
                Event::Decision(at, decision) => {
                    if let Some(&i) = sites.get(&(at, Origin::Written)) {
                        (records[i].requested, records[i].outcome) = Rc::unwrap_or_clone(decision);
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
                        let (operator, exported, mut selected) = Rc::unwrap_or_clone(comparison);
                        let parent = &records[i];
                        if let Outcome::Selected(outer) = &parent.outcome {
                            for (parameter, source) in
                                selected.parameters.iter_mut().zip(&outer.parameters)
                            {
                                for (argument, value) in
                                    parameter.arguments.iter_mut().zip(&source.arguments)
                                {
                                    argument.at = value.at;
                                }
                            }
                        }
                        let requested = selected
                            .result
                            .given
                            .clone()
                            .map(|ty| Requested { ty, written: false });
                        implied.insert(
                            (at, operator.at),
                            Call {
                                call: parent.call,
                                operator_at: at,
                                enclosing: parent.enclosing.clone(),
                                form: Form::Named,
                                origin: Origin::Implied("OPS-12"),
                                operator,
                                exported,
                                setting: Setting::ValueBody,
                                requested,
                                outcome: Outcome::Selected(Box::new(selected)),
                            },
                        );
                    }
                }
            }
        }
        records.extend(implied.into_values());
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
        if self.env.signature.generics.is_empty() {
            self.results.reports = reports;
            self.results.part = part;
        }
        self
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
