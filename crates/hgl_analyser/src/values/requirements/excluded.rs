//! GEN-16i, condition 6: a type or a value that a membership of a
//! `requires` lists, and that every call rejects for what a function called
//! in the body, or a struct applied there, asks of an operator.

use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::tables::BranchTables;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};
use hgl_source::Span;

use super::instances::given_in;
use super::of_callee::operator_conjuncts;
use super::solving::TrialFacts;
use super::{conjoined_terms, struct_applications};
use crate::body::owner::Slot;
use crate::body::terms::{Predicate, Term};
use crate::body::{Use, walk};
use crate::hir::{self, Callee, ExprKind, Node, Stmt};
use crate::program::{Binding, LocalKind, Program};
use crate::types::{Argument, Constant, ConstantValue, Detail, GenericKind, Signature, Type};
use crate::values::fit::whole;
use crate::values::inference::mentions;
use crate::values::tables::{Tables, tables};
use crate::values::{SourceUse, Typer};
use crate::{codes, warning};

/// A declaration: its module, and its place there.
type Declared = (usize, usize);

/// One call or application a body makes: of what, and what it gives.
#[derive(Clone, PartialEq)]
struct Reached {
    /// What is called or applied.
    callee: Declared,
    /// Its generic arguments, in the terms of whoever makes it.
    generics: Vec<Argument>,
    /// Its packs.
    type_packs: Vec<hir::TypePackArgument>,
}

/// What each body calls and applies outside the passes and branches that an
/// instance may not compose (GEN-7j), read once for each declaration.
#[derive(Default)]
pub(super) struct Asked {
    of: HashMap<Declared, Rc<Vec<Reached>>>,
}

/// Warns of each type or value that a membership of `condition`, the
/// `requires` of `declared`, lists and every call rejects.
pub(super) fn warn(
    (program, asked): (&Program, &mut Asked),
    declared: Declared,
    condition: &SourceUse,
    warnings: &mut Vec<Diagnostic>,
) {
    let mut memberships = Vec::new();
    conjoined_terms(
        condition,
        &|node| node.predicate() == Some(Predicate::Membership),
        &mut memberships,
    );
    memberships.retain(|membership| {
        membership
            .predicate_pair()
            .is_some_and(|(_, set)| set.constraint_set())
    });
    if memberships.is_empty() {
        return;
    }
    let module = &program.modules[declared.0];
    let declaration = &module.declarations[declared.1];
    let Some(Detail::Callable(signature)) = module.details.get(declared.1) else {
        return;
    };
    let own: Vec<Location> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .collect();
    let faults = conjuncts_reached(program, asked, declared, &own);
    if faults.is_empty() {
        return;
    }
    let (written, calls) = tables(module);
    let selecting = std::cell::RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let mut unreported = Diagnostics::new();
    let mut typer = Typer::bare(
        program,
        module,
        declaration,
        signature,
        found,
        &mut unreported,
    );
    for membership in &memberships {
        let Some((parameter, listed)) = typer.listed(membership, signature, &own) else {
            continue;
        };
        for (node, member) in listed {
            if !typer.leaves_open(parameter, &member) {
                continue;
            }
            let rejecting = faults
                .iter()
                .filter(|fault| fault.parameter == parameter)
                .find(|fault| typer.rejects(fault, (parameter, &member), &own));
            if let Some(fault) = rejecting {
                warnings.push(report(program, declared, (&node, &member), fault));
            }
        }
    }
}

/// A conjunct that a call on the way from a body asks of one of its generic
/// parameters alone.
struct Fault {
    /// The body's parameter.
    parameter: Location,
    /// What states the conjunct, and what it is given in the body's terms.
    made: Reached,
    /// The conjunct.
    conjunct: SourceUse,
    /// The functions called on the way, from the body to what states it.
    way: Vec<Declared>,
}

/// The conjuncts that the functions called and the structs applied in the
/// body of `declared`, and in the body of each function called there, ask of
/// an operator for one of its generic parameters, `own` (GEN-7r).
fn conjuncts_reached(
    program: &Program,
    asked: &mut Asked,
    declared: Declared,
    own: &[Location],
) -> Vec<Fault> {
    // TST-1, UNIT-14: follow calls in the same scope as the membership
    // trial, before building its typing tables.
    let module = &program.modules[declared.0];
    let constants = crate::constant::Constants::default();
    constants.see(crate::TestCandidateScope::of(
        program,
        module,
        module.declarations[declared.1].test_only,
    ));
    let mut faults = Vec::new();
    let mut seen: Vec<Reached> = Vec::new();
    let mut waiting: VecDeque<(Reached, Vec<Declared>)> = asked
        .of(program, declared)
        .iter()
        .map(|made| (made.clone(), Vec::new()))
        .collect();
    while let Some((made, way)) = waiting.pop_front() {
        if seen.contains(&made) {
            continue;
        }
        seen.push(made.clone());
        // GEN-13: no more are followed for one declaration than the instances
        // it may have, and a search past that gives no warning.
        if seen.len() > program.most_instances() {
            break;
        }
        let parameters: Vec<Location> = match program.modules[made.callee.0]
            .details
            .get(made.callee.1)
        {
            Some(Detail::Callable(signature)) => signature.generics.iter().map(|g| g.at).collect(),
            Some(Detail::Struct(read)) => read.generics.iter().map(|g| g.at).collect(),
            _ => continue,
        };
        for conjunct in operator_conjuncts(program, made.callee) {
            if let Some(parameter) = one_parameter(program, &conjunct, (&parameters, &made), own) {
                faults.push(Fault {
                    parameter,
                    made: made.clone(),
                    conjunct,
                    way: way.clone(),
                });
            }
        }
        let map: Vec<(Location, &Argument)> =
            parameters.iter().copied().zip(&made.generics).collect();
        let mut on = way;
        on.push(made.callee);
        for next in asked.of(program, made.callee).iter() {
            let mut next = next.clone();
            for given in &mut next.generics {
                *given = given_in((program, &constants), given, &map, &parameters);
            }
            // One that passes on nothing of the body's asks nothing of its
            // parameters, nor does what it calls in turn.
            if next.generics.iter().any(|given| names_any(given, own)) {
                waiting.push_back((next, on.clone()));
            }
        }
    }
    faults
}

/// The one parameter of `own` that `conjunct` names with what `made` gives,
/// where it names no other and nothing that only an instance gives.
fn one_parameter(
    program: &Program,
    conjunct: &SourceUse,
    (parameters, made): (&[Location], &Reached),
    own: &[Location],
) -> Option<Location> {
    let mut named = HashSet::new();
    for read in conjunct.generic_reads(program) {
        let Some(index) = parameters.iter().position(|at| *at == read) else {
            continue;
        };
        let given = made.generics.get(index)?;
        let settled = match given {
            Argument::Type(ty) => {
                whole(ty)
                    && !ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
            }
            Argument::Constant(constant) => {
                names_any(given, own) || crate::constant::worked_out(&constant.value)
            }
            Argument::NoResult => false,
        };
        if !settled {
            return None;
        }
        named.extend(own.iter().filter(|at| names_any(given, &[**at])));
    }
    let mut named = named.into_iter();
    named.next().filter(|_| named.next().is_none())
}

/// Whether `given` names a generic parameter of `own`.
fn names_any(given: &Argument, own: &[Location]) -> bool {
    match given {
        Argument::Type(ty) => mentions(ty, own),
        Argument::Constant(constant) => constant.value.names_one_of(own),
        Argument::NoResult => false,
    }
}

impl Asked {
    /// The calls of generic functions and the applications of generic
    /// structs that every instance of `declared` makes.
    fn of(&mut self, program: &Program, declared: Declared) -> Rc<Vec<Reached>> {
        if let Some(found) = self.of.get(&declared) {
            return found.clone();
        }
        let found = Rc::new(made_always(program, declared));
        self.of.insert(declared, found.clone());
        found
    }
}

/// See [`Asked::of`].
fn made_always(program: &Program, (module, position): Declared) -> Vec<Reached> {
    let unit = &program.modules[module];
    let declaration = &unit.declarations[position];
    let Some(Some(body)) = unit.bodies.get(position) else {
        return Vec::new();
    };
    let apart = composed_by_an_instance(program, (module, position), body);
    let outside = |at: Location| {
        !apart
            .iter()
            .any(|span| span.start <= at.span.start && at.span.end <= span.end)
    };
    let mut found = Vec::new();
    crate::instance_set::walk_body_calls(body, &mut |expression| {
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    ..
                },
            ..
        } = &expression.kind
            && !generics.is_empty()
            && outside(expression.at)
        {
            found.push(Reached {
                callee: (*module, *declaration),
                generics: generics.clone(),
                type_packs: type_packs.clone(),
            });
        }
        if let ExprKind::Construct { infer_types, .. } = &expression.kind
            && outside(expression.at)
        {
            apply(program, &expression.ty, *infer_types, &mut found);
        }
    });
    let owner = declaration.typing_owner();
    let branches = crate::values::tables::unjudged_branches(program, owner);
    for (at, ty) in program.owner_types(owner, branches) {
        if outside(at) {
            apply(program, ty, false, &mut found);
        }
    }
    found
}

/// The generic structs that `ty` applies.
fn apply(program: &Program, ty: &Type, inferred: bool, found: &mut Vec<Reached>) {
    let mut applied = Vec::new();
    struct_applications(ty, &mut applied);
    for (index, (callee, generics, widths)) in applied.into_iter().enumerate() {
        let type_packs = crate::key_types::construction_packs(
            program,
            callee,
            &generics,
            widths.as_deref(),
            inferred && index == 0,
        );
        if generics.is_empty() && type_packs.is_empty() {
            continue;
        }
        let generics = if type_packs.is_empty() {
            generics
        } else {
            super::requirement_slots(program, callee, &generics, &type_packs).into_owned()
        };
        found.push(Reached {
            callee,
            generics,
            type_packs,
        });
    }
}

/// GEN-7j: where the text of a body is composed only in an instance: the
/// loops whose passes a generic argument decides, and the `if` that a test
/// of a type or of a pack's key selects.
fn composed_by_an_instance(
    program: &Program,
    (module, position): Declared,
    body: &hir::Body,
) -> Vec<Span> {
    let declaration = &program.modules[module].declarations[position];
    let owner = declaration.typing_owner();
    let mut apart = Vec::new();
    if let Some(root) = declaration.source_root(program, Slot::Body) {
        for reached in walk::reached(root.body(), [root.used]) {
            let node = root.to(Use {
                term: reached.term,
                at: root.body().term_site(reached.term),
            });
            let decided = match node.term() {
                Term::Iterate { .. } => node.iteration_domain(),
                _ => None,
            };
            let generic = |read: Use| {
                matches!(
                    program.binding_of(owner, read),
                    Some(Binding::Local {
                        kind: LocalKind::GenericParameter,
                        ..
                    })
                )
            };
            if decided.is_some_and(|by| walk::references(by.body(), by.used).any(generic)) {
                apart.push(node.span());
            }
        }
    }
    // A fixed-size list whose size names a generic value parameter.
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(position) else {
        return apart;
    };
    let own: Vec<_> = signature.generics.iter().map(|g| g.at).collect();
    let sized = |ty: &Type| {
        matches!(ty, Type::List { size: Some(size), .. }
            if size.value.names_one_of(&own) || !crate::constant::worked_out(&size.value))
            || matches!(ty, Type::Parameter { .. })
    };
    collect_deferred(body, &sized, &mut apart);
    apart
}

/// FN-14, GEN-16i: collect deferred branches and loops in nested bodies too.
fn collect_deferred(body: &hir::Body, sized: &dyn Fn(&Type) -> bool, apart: &mut Vec<Span>) {
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        Node::Statement(Stmt::For { sequence, at, .. }) if sized(&sequence.ty) => {
            apart.push(at.span);
        }
        Node::Expression(expression) => {
            // CTRL-16: the typer leaves this marker only when an instance
            // chooses a branch. A runtime guard checks both branches.
            if matches!(expression.kind, ExprKind::DeferredPackCondition) {
                apart.push(expression.at.span);
            }
            if let Some(Callee::Anonymous(function)) =
                crate::instance_set::called_or_referenced(expression)
            {
                collect_deferred(&function.body, sized, apart);
            }
            if let ExprKind::ListComprehension { sequence, .. } = &expression.kind
                && sized(&sequence.ty)
            {
                apart.push(expression.at.span);
            }
        }
        _ => {}
    });
}

impl Typer<'_> {
    /// The parameter that `membership` is of, and each type or value it
    /// lists that names no generic parameter, where it is written.
    fn listed(
        &self,
        membership: &SourceUse,
        signature: &Signature,
        own: &[Location],
    ) -> Option<(Location, Vec<(SourceUse, Argument)>)> {
        let (left, set) = membership.predicate_pair()?;
        let Some(Binding::Local { at, .. }) =
            left.named_type().then(|| self.binding(&left)).flatten()
        else {
            return None;
        };
        let generic = signature
            .generics
            .iter()
            .find(|generic| generic.at == *at)?;
        let listed = set
            .parts()
            .filter_map(|node| {
                let member = match &generic.kind {
                    GenericKind::Type | GenericKind::Plain => {
                        let ty = self.env.written_of(node.owner, node.used)?;
                        (whole(ty) && !mentions(ty, own)).then(|| Argument::Type(ty.clone()))
                    }
                    GenericKind::Value(ty) => {
                        let value: ConstantValue = self.source_constant(&node, Some(ty)).ok()?;
                        let known = crate::constant::worked_out(&value) && !value.names_one_of(own);
                        known.then(|| {
                            let text = node.text().trim().to_string();
                            Argument::Constant(Constant { text, value })
                        })
                    }
                    _ => None,
                }?;
                Some((node, member))
            })
            .collect();
        Some((generic.at, listed))
    }

    /// GEN-3b, condition 5: whether the rest of the `requires` leaves
    /// `parameter` to be `member`, alone and in one combination with what it
    /// lists for the others.
    fn leaves_open(&self, parameter: Location, member: &Argument) -> bool {
        if !self.admits_trial(&[(parameter, member.clone())]) {
            return false;
        }
        let domains = self.finite_domains();
        let memberships = domains.memberships();
        if !memberships.iter().any(|(at, _)| *at == parameter) {
            return true;
        }
        self.admitted_trials(&domains, &memberships)
            .iter()
            .any(|trial| {
                trial
                    .iter()
                    .any(|(at, given)| *at == parameter && given == member)
            })
    }

    /// Whether the conjunct of `fault` is known not to hold where
    /// `parameter` is `member`.
    fn rejects(
        &mut self,
        fault: &Fault,
        (parameter, member): (Location, &Argument),
        own: &[Location],
    ) -> bool {
        let program = self.env.program;
        let map = [(parameter, member)];
        let generics: Vec<Argument> = fault
            .made
            .generics
            .iter()
            .map(|given| given_in((program, &self.constants), given, &map, own))
            .collect();
        self.requires_for_trial(
            fault.made.callee,
            (&generics, &fault.made.type_packs),
            None,
            TrialFacts {
                part: Some(&fault.conjunct),
                ..TrialFacts::default()
            },
        )
        .is_some_and(|(_, held, _)| held == Some(false))
    }
}

/// `requires.excluded` at `node`, which lists `member`.
fn report(
    program: &Program,
    declared: Declared,
    (node, member): (&SourceUse, &Argument),
    fault: &Fault,
) -> Diagnostic {
    let name =
        |(module, declaration): Declared| &program.modules[module].declarations[declaration].name;
    let member = match member {
        Argument::Type(ty) => ty.to_string(),
        Argument::Constant(constant) => constant.text.clone(),
        Argument::NoResult => "none".to_string(),
    };
    let (body, stating) = (name(declared), name(fault.made.callee));
    let asks = fault.conjunct.text().trim();
    let mut found = warning(
        Category::Constraint,
        codes::REQUIRES_EXCLUDED,
        node.at(),
        format!(
            "`{body}` lists `{member}`, and every call with it is rejected: `{stating}` requires \
             `{asks}`, which does not hold there"
        ),
        "GEN-16i",
    )
    .with_related(fault.conjunct.at(), "what does not hold");
    if !fault.way.is_empty() {
        let way: Vec<String> = fault
            .way
            .iter()
            .chain([&fault.made.callee])
            .map(|&on| format!("`{}`", name(on)))
            .collect();
        found = found.with_note(format!("`{body}` reaches {}", way.join(", which reaches ")));
    }
    found
}
