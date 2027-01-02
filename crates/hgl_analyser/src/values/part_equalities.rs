//! The equality of each part of a value that core's structural `==`
//! compares (OPS-2), recorded for the transpiler, and the same check of
//! the calls a kept callback makes. Part of the typing pass ([`super`]).
//!
//! OPS-2: "Two lists, and two tuples, are equal when they are of one
//! length and each position is equal ... A field, a position, and a
//! value is equal as `==` of its own type has it, at every depth: by the
//! candidate selected for that type, a `compare_` or a more specific
//! `eq_` where it has one, and this structural one again where it has
//! neither." Core's native `eq_<T>`, which `==` selects for a type with
//! no `compare_`, is that structural one. Where it is answered for a
//! type, the candidate `==` selects for each part's type is selected
//! here and recorded with the program ([`Program::equality`]): a target
//! that writes the structural comparison calls it.
//!
//! What `==` selects for a type is what core's `ne_<T>`, "the complement
//! of `==`" (OPS-12), is answered with for it: its one requirement is
//! `eq_(T, T) -> bool`. Where that is the structural candidate again, its
//! own answering records the parts of that part, and so on at every
//! depth. A type met again, as a struct that holds a list of itself, is
//! recorded once.

use crate::constant::{Comparison, ComparisonSelection, ComparisonSelections};
use crate::hir::{
    self, Answer, BinaryOperator, Callee, Expr, ExprKind, Form, TypePackArgument, Value,
    ValueCategory,
};
use crate::instance_set::{TypeKey, called_or_referenced, walk_body_calls};
use crate::layout_queries::LayoutChecks;
use crate::pack_types::type_pack_bounds;
use easy_ext::ext;
use hgl_diagnostics::{Category, Diagnostic, Location};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::program::{CollectionComparison, Equality, OperatorRef};
use crate::test_candidates::operator_candidates;
use crate::types::{Argument, Detail, Pack, Parameter, Signature, Type};
use crate::{DeclarationKind, PartEquality, Program, Role, TestCandidateScope, codes, error};

use super::fit::whole;
use super::{ConstantExpressions, Env, Typer};

#[cfg(test)]
thread_local! {
    /// How many comparisons of constants were selected, and how many programs
    /// were copied for an equality, on this test thread.
    pub(crate) static SELECTIONS: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
}

/// Equality lookup for values whose boxing did not select a candidate.
/// Reuses recorded answers and runs missing selections on a private copy
/// so the solver can record parts without changing the analysed program.
pub struct EqualityLookup<'p> {
    program: &'p Program,
    isolated: std::cell::OnceCell<Program>,
}

impl<'p> EqualityLookup<'p> {
    /// Create a lookup, copying the program only if an answer is missing.
    pub fn new(program: &'p Program) -> Self {
        Self {
            program,
            isolated: Default::default(),
        }
    }

    /// OPS-2, OPS-12, GEN-5: only a core selection permits ordinary
    /// equality. A tie cannot fall back to structural equality either.
    pub fn needs_equality_check(&self, ty: &Type, scope: Option<TestCandidateScope>) -> bool {
        if self.program.equality(ty, scope).is_some() || complement(self.program).is_none() {
            return needs_equality_check(self.program, ty, scope);
        }
        needs_equality_check(self.private_program(), ty, scope)
    }

    /// One copy serves every selection of this lookup.
    fn private_program(&self) -> &Program {
        self.isolated.get_or_init(|| {
            #[cfg(test)]
            SELECTIONS.set({
                let [selected, copied] = SELECTIONS.get();
                [selected, copied + 1]
            });
            let mut isolated = self.program.clone();
            // Layout queries normally share a cache across program clones.
            // A synthetic read must keep any new identities private too.
            isolated.layout_queries = Default::default();
            if let Some(known) = self.program.layout_queries.0.get() {
                *isolated.layout_queries.table().write().unwrap() = known.read().unwrap().clone();
            }
            isolated
        })
    }
}

/// [`EqualityLookup::needs_equality_check`], with a missing answer recorded
/// in `program` itself.
fn needs_equality_check(program: &Program, ty: &Type, scope: Option<TestCandidateScope>) -> bool {
    if program.equality(ty, scope).is_none() {
        let Some(complement) = complement(program) else {
            return false;
        };
        probe(program, complement, scope, |typer| {
            typer.note_equality(ty.clone());
        });
        if program.equality(ty, scope).is_none() {
            return false;
        }
    }
    matches!(
        equality_for(program, ty, scope, true),
        PartEquality::Declared(_) | PartEquality::Unselected
    )
}

/// What `read` finds as core's declaration `asking` reads it with the
/// candidates of `scope`. Its reports are dropped.
fn probe<R>(
    program: &Program,
    asking: (usize, usize),
    scope: Option<TestCandidateScope>,
    read: impl FnOnce(&mut Typer<'_>) -> R,
) -> R {
    let unit = &program.modules[asking.0];
    let readers = super::tables::BareReaders::new(program, unit);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let mut typer = readers.scoped_reader(&unit.declarations[asking.1], scope, &mut diagnostics);
    let mark = typer.mark();
    let found = read(&mut typer);
    typer.take_back(mark, false);
    found
}

/// GEN-7l, OPS-2, OPS-12: folding may use ordinary equality only when
/// the caller selects core at every comparison reached from the root.
/// Follow structural parts once, excluding set members and dictionary keys.
fn core_equality(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    operator: BinaryOperator,
) -> bool {
    // OPS-12: check the outer != separately from the equality it requires.
    if operator == BinaryOperator::NotEqual
        && !complement(program).is_some_and(|asking| {
            probe(program, asking, scope, |typer| {
                typer.selects_complement(ty, asking)
            })
        })
    {
        return false;
    }
    let mut pending = vec![ty.clone()];
    let mut seen = Vec::new();
    while let Some(part) = pending.pop() {
        if seen.contains(&part) {
            continue;
        }
        if needs_equality_check(program, &part, scope) {
            return false;
        }
        match part_equality(program, &part, scope) {
            PartEquality::Structural => pending.extend(parts(program, &part)),
            PartEquality::Plain => {}
            PartEquality::Declared(_) | PartEquality::Unselected => return false,
        }
        seen.push(part);
    }
    true
}

/// OPS-12, GEN-7l: use the same scoped answers as ordinary comparisons.
/// The program keeps each selection, so a later comparison of the type
/// only evaluates its operands.
pub(crate) fn compare_constants(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    operator: BinaryOperator,
    operands: [&crate::ConstantValue; 2],
    selections: &ComparisonSelections,
) -> Comparison {
    // TYPE-9, OPS-14: a part is ordered as the value it holds.
    let held;
    let ty = if operator == BinaryOperator::Compare {
        held = super::held::held_type(program, ty);
        &held
    } else {
        ty
    };
    let cached = selections
        .answers
        .borrow()
        .iter()
        .find(|(of, op, _)| of == ty && *op == operator)
        .map(|(_, _, selected)| selected.clone());
    let was_cached = cached.is_some();
    let selected = cached.unwrap_or_else(|| {
        let key = TypeKey::of(program, ty);
        let kept = program.comparisons.selected(scope, operator, (&key, ty));
        let selected = kept.or_else(|| {
            let selected = Arc::new(select_comparison(program, ty, scope, operator)?);
            (program.comparisons).keep(scope, operator, (&key, ty), &selected);
            Some(selected)
        });
        // A later reading can still find a candidate: this is not kept.
        let selected = selected.or_else(|| {
            let ordered = (operator == BinaryOperator::Compare)
                .then(|| (program.comparisons.has_order?)(program, ty, scope))??;
            Some(Arc::new(if ordered {
                ComparisonSelection::Ordered
            } else {
                ComparisonSelection::NoOrder
            }))
        });
        selections
            .answers
            .borrow_mut()
            .push((ty.clone(), operator, selected.clone()));
        selected
    });
    if *ty == Type::Scalar(crate::Scalar::I64) && operator == BinaryOperator::NotEqual {
        eprintln!("COMPARISON_DEBUG scope={scope:?}, cached={was_cached}, selected={selected:#?}");
    }
    match selected.as_deref() {
        Some(ComparisonSelection::Structural) => Comparison::Structural,
        Some(ComparisonSelection::Ordered) => Comparison::Ordered,
        Some(ComparisonSelection::NoOrder) => Comparison::NoOrder,
        Some(ComparisonSelection::Selected(compare, at)) => {
            let of_core = matches!(compare, Answer::Candidate { module, .. }
                if Some(*module) == program.core());
            evaluate_comparison(program, (compare, *at), ty, scope, operator, operands).unwrap_or(
                if of_core && operator == BinaryOperator::Compare {
                    Comparison::Ordered
                } else {
                    Comparison::Deferred
                },
            )
        }
        None => Comparison::Deferred,
    }
}

/// Resolve the candidate once, before evaluating any operand pairs. The
/// solver's records are taken back: no reading of the program asked for them.
fn select_comparison(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    operator: BinaryOperator,
) -> Option<ComparisonSelection> {
    #[cfg(test)]
    SELECTIONS.set({
        let [selected, copied] = SELECTIONS.get();
        [selected + 1, copied]
    });
    let _apart = program.read_apart();
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    // OPS-14: core compares two values typed as an abstract struct by the
    // order of their fields, which a program can declare.
    let core = equality
        && super::requirements::abstract_struct(program, ty) != Some(true)
        && core_equality(program, ty, scope, operator);
    if *ty == Type::Scalar(crate::Scalar::I64) && operator == BinaryOperator::NotEqual {
        eprintln!("SELECT_DEBUG scope={scope:?}, core={core}");
    }
    if core {
        return Some(ComparisonSelection::Structural);
    }
    let name = if operator == BinaryOperator::Compare {
        "lt_"
    } else {
        operator.identity()
    };
    let asking = if equality {
        complement(program)?
    } else {
        core_candidate(program, name, |kind| {
            matches!(kind, DeclarationKind::Implementation(Role::Value, _))
        })?
    };
    let answer = probe(program, asking, scope, |typer| {
        // OPS-12: core's `ne_` negates `eq_` only where it is selected
        // itself, and not a `ne_` that a program declares.
        let admitted = matches!(operator, BinaryOperator::Equal | BinaryOperator::Compare)
            || typer.selects_comparison(ty, asking, name);
        admitted.then(|| typer.equality_answer(asking, ty))
    })?;
    if *ty == Type::Scalar(crate::Scalar::I64) && operator == BinaryOperator::NotEqual {
        eprintln!("SELECT_DEBUG scope={scope:?}, answer={answer:#?}");
    }
    let compare = if equality {
        if matches!(&answer, Answer::Candidate { module, declaration, .. }
            if structural_equality(program) == Some((*module, *declaration)))
        {
            return Some(ComparisonSelection::Structural);
        }
        // OPS-12: only core's own `eq_` is the outcome of the `compare_` it
        // requires. One that a program declares can require a `compare_` and
        // answer otherwise, so it has no value here (GEN-8c).
        match &answer {
            Answer::Candidate {
                module,
                requirements,
                ..
            } if Some(*module) == program.core() && requirements.len() == 1 => &requirements[0],
            _ => return None,
        }
    } else {
        &answer
    };
    if equality && compares_parts(program, compare, ty) {
        return Some(ComparisonSelection::Ordered);
    }
    // OPS-12: core's own order of two scalars, which the reader has.
    if operator != BinaryOperator::Compare
        && matches!(ty, Type::Scalar(_))
        && matches!(compare, Answer::Candidate { module, .. } if Some(*module) == program.core())
    {
        return Some(ComparisonSelection::Structural);
    }
    // No candidate yet: a later reading can still find one, so this is no
    // selection to keep.
    if !matches!(compare, Answer::Candidate { .. }) {
        return None;
    }
    let at = program.modules[asking.0].declarations[asking.1].at;
    Some(ComparisonSelection::Selected(compare.clone(), at))
}

/// OPS-12, OPS-14: whether `compare`, selected for `==` of two values of `ty`,
/// is core's own `compare_` of a composite: two are then equal where their
/// parts are equivalent ([`Comparison::Ordered`]). That needs no body of core,
/// which is not typed yet where a constant is first read. A set finds its
/// members by key (COLL-11), and is none.
fn compares_parts(program: &Program, compare: &Answer, ty: &Type) -> bool {
    let composite = matches!(
        crate::constant::non_null(ty),
        Type::List { .. }
            | Type::Tuple(_)
            | Type::Dict { .. }
            | Type::Named {
                kind: crate::types::NamedKind::Struct,
                ..
            }
    );
    composite
        && matches!(compare, Answer::Candidate { operator, module, .. }
            if Some(*module) == program.core()
                && program.modules[operator.0].declarations[operator.1].name == "compare_")
}

/// Evaluate a pair with a previously selected comparison candidate.
fn evaluate_comparison(
    program: &Program,
    (compare, at): (&Answer, Location),
    ty: &Type,
    scope: Option<TestCandidateScope>,
    operator: BinaryOperator,
    operands: [&crate::ConstantValue; 2],
) -> Option<Comparison> {
    use crate::known_constants::{Counter, Outcome, Reader, comparison_call};
    if scope.is_some_and(|view| selects_otherwise(program, compare, view)) {
        return None;
    }
    let [left, right] = operands.map(|value| {
        Some(Expr::unsettled(
            program.constant(value, ty, at)?,
            ty.clone(),
            at,
        ))
    });
    let call = comparison_call(program, compare, [left?, right?], (scope, at))?;
    let calls = super::pack_entries::GuardCalls(program);
    let outcome = Reader::new(program).constant_outcome(&calls, &call);
    let outcome = match outcome {
        Ok(member) => member.to_string(),
        Err(Outcome::RuntimeInput(_) | Outcome::Provider(_) | Outcome::Failed(_)) => {
            return Some(Comparison::Failed);
        }
        Err(Outcome::Limit {
            counter: Counter::Steps | Counter::Depth,
            ..
        }) => return None,
        // A text too long to copy is still compared below.
        Err(_) => {
            let Answer::Candidate {
                operator,
                module,
                declaration,
                generics,
                ..
            } = compare
            else {
                return None;
            };
            if !generics.is_empty() || Some(*module) == program.core() {
                return None;
            }
            match crate::constant::selected_comparison(
                program,
                scope,
                (*module, *declaration),
                *operator,
                ty,
                operands,
            ) {
                Ok(crate::ConstantValue::Member(member)) => member.name,
                Err(crate::constant::Fault::Failed) => return Some(Comparison::Failed),
                _ => return None,
            }
        }
    };
    if operator == BinaryOperator::Compare {
        let Type::Named {
            module,
            declaration,
            ..
        } = call.ty
        else {
            return None;
        };
        let member = crate::constant::enum_values(program, (module, declaration))?
                .into_iter()
                .find(|value| matches!(value, crate::ConstantValue::Member(member) if member.name == outcome))?;
        return Some(Comparison::Value(member));
    }
    let value = crate::known_constants::comparison_truth(operator, &outcome)?;
    Some(Comparison::Value(crate::ConstantValue::Bool(value)))
}

/// GEN-5, TST-1, UNIT-14: whether a body that `compare` runs may select
/// another candidate in `view` than where it is declared, which is how it was
/// read. The program runs it as `view` has it, so that reading tells no value.
fn selects_otherwise(program: &Program, compare: &Answer, view: TestCandidateScope) -> bool {
    let _apart = program.read_apart();
    let mut seen = Vec::new();
    let mut waiting = Vec::new();
    answer_bodies(std::slice::from_ref(compare), &mut waiting);
    while let Some(id) = waiting.pop() {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let unit = &program.modules[id.0];
        let read = TestCandidateScope::of(program, unit, unit.declarations[id.1].test_only);
        let mut varies = false;
        let mut visit = |value: &Expr| {
            let Some(callee) = called_or_referenced(value) else {
                return;
            };
            waiting.extend(callee.declaration());
            answer_bodies(callee.requirements(), &mut waiting);
            let views = [read, Some(view)];
            let differs = read != Some(view);
            varies |= differs && call_varies(program, (value, callee), views);
            // GEN-10: what a call requires of every member of a pack is
            // answered apart from its other requirements.
            let Some(members) = super::pack_entries::member_answers(program, callee) else {
                // Which candidate takes each member is for an instance to say.
                varies |= differs && matches!(callee, Callee::Candidate { .. });
                return;
            };
            answer_bodies(&members, &mut waiting);
            varies |= differs && answers_vary(program, &members, views);
        };
        if let Some(Some(body)) = unit.bodies.get(id.1) {
            walk_body_calls(body, &mut visit);
        }
        if let Some(lines) = unit.expectations.get(id.1) {
            walk_body_calls(&lines.as_body(), &mut visit);
        }
        for default in unit.defaults.get(id.1).into_iter().flatten().flatten() {
            walk_body_calls(&default.clone().into_body(), &mut visit);
        }
        if varies {
            return true;
        }
    }
    false
}

/// The candidates of `answers` and of what answers their own requirements.
fn answer_bodies(answers: &[Answer], found: &mut Vec<(usize, usize)>) {
    for answer in answers {
        if let Answer::Candidate {
            module,
            declaration,
            requirements,
            ..
        } = answer
        {
            found.push((*module, *declaration));
            answer_bodies(requirements, found);
        }
    }
}

/// Whether the call `value` of `callee`, or an answer to a requirement of it,
/// may select otherwise in the second of `views` than in the first.
fn call_varies(
    program: &Program,
    (value, callee): (&Expr, &Callee),
    views: [Option<TestCandidateScope>; 2],
) -> bool {
    if answers_vary(program, callee.requirements(), views) {
        return true;
    }
    let Callee::Candidate {
        operator,
        module,
        declaration,
        generics,
        ..
    } = callee
    else {
        return false;
    };
    let given = match &value.kind {
        ExprKind::Call {
            arguments, braced, ..
        } => Given::Written(arguments, braced),
        _ => Given::Taken(&|_| None),
    };
    let selected = (*operator, (*module, *declaration), generics.as_slice());
    selection_varies(program, selected, given, views)
}

/// [`call_varies`] for what answers a requirement, at any depth.
fn answers_vary(
    program: &Program,
    answers: &[Answer],
    views: [Option<TestCandidateScope>; 2],
) -> bool {
    answers.iter().any(|answer| {
        let Answer::Candidate {
            operator,
            module,
            declaration,
            generics,
            requirements,
            ..
        } = answer
        else {
            return false;
        };
        let taken = |slot: usize| match &program.modules[*module].details[*declaration] {
            Detail::Callable(signature) => {
                let taken = &signature.parameters.get(slot)?.ty;
                // GEN-2: a parameter of the type `T` takes what `T` stands for.
                let bound = signature.generics.iter().zip(generics).find(
                    |(generic, _)| matches!(taken, Type::Parameter { at, .. } if *at == generic.at),
                );
                match bound {
                    Some((_, Argument::Type(ty))) => Some(ty),
                    _ => Some(taken),
                }
            }
            _ => None,
        };
        let given = Given::Taken(&taken);
        let selected = (*operator, (*module, *declaration), generics.as_slice());
        selection_varies(program, selected, given, views)
            || answers_vary(program, requirements, views)
    })
}

/// What a use of an operator gives the candidate selected for it.
#[derive(Clone, Copy)]
enum Given<'g, 't> {
    /// The arguments of a call, and where those written in braces are.
    Written(&'t [hir::Argument], &'t [Location]),
    /// Arguments that are not kept, as those of a requirement: the type that each
    /// parameter takes, by its index, where it is known. Any option may be given.
    Taken(&'g dyn Fn(usize) -> Option<&'t Type>),
}

impl<'t> Given<'_, 't> {
    /// The type given to the parameter at `slot`, where it is known.
    fn ty(self, slot: usize) -> Option<&'t Type> {
        match self {
            Self::Written(arguments, _) => (arguments.iter())
                .find(|argument| argument.parameter == Some(slot))
                .map(|argument| &argument.value.ty),
            Self::Taken(taken) => taken(slot),
        }
    }
}

/// Whether the second of `views` lacks the candidate that the first selected
/// for operands of the types `given`, or has one more that may take them.
fn selection_varies(
    program: &Program,
    (operator, candidate, generics): ((usize, usize), (usize, usize), &[Argument]),
    given: Given,
    [read, view]: [Option<TestCandidateScope>; 2],
) -> bool {
    // OPS-2: the structural `==` selects again for each part.
    if structural_equality(program) == Some(candidate) {
        let same = matches!(generics, [Argument::Type(ty)]
            if !ty.any_part(&undecided, &|_| false)
                && core_equality(program, ty, view, BinaryOperator::Equal));
        if !same {
            return true;
        }
    }
    let sees = |view, (module, declaration): (usize, usize)| {
        let declared = &program.modules[module].declarations[declaration];
        TestCandidateScope::sees(program, view, module, declared)
    };
    let operator = OperatorRef {
        module: operator.0,
        declaration: operator.1,
    };
    !sees(view, candidate)
        || operator_candidates(program, operator, false).any(|(module, declaration, _)| {
            let other = (module, declaration);
            other != candidate
                && sees(view, other)
                && !sees(read, other)
                && may_take_call(program, operator, [candidate, other], given)
        })
}

/// GEN-6f: whether the candidate `other` of `operator` may take the call that
/// selected `candidate` with the arguments `given`: none of them is of a type it
/// does not take, and it needs none that the call does not give.
fn may_take_call(
    program: &Program,
    operator: OperatorRef,
    [candidate, other]: [(usize, usize); 2],
    given: Given,
) -> bool {
    let signature = |id: (usize, usize)| match &program.modules[id.0].details[id.1] {
        Detail::Callable(signature) => Some(signature),
        _ => None,
    };
    let operator = (operator.module, operator.declaration);
    let (Some(public), Some(selected), Some(taking)) =
        (signature(operator), signature(candidate), signature(other))
    else {
        return false;
    };
    // GEN-4, FN-18: the operator's parameters stand in its order, whatever
    // options each candidate adds. Any other input goes by its name.
    let paired: Vec<_> = (public.candidate_parameters(selected))
        .zip(public.candidate_parameters(taking))
        .collect();
    let further = |slot: &usize| !paired.iter().any(|(own, _)| *own == Some(*slot));
    let mut operands = paired.iter().filter_map(|(from, to)| from.zip(*to));
    if !operands.all(|(from, to)| {
        (given.ty(from)).is_none_or(|ty| may_take(program, &taking.parameters[to].ty, ty))
    }) {
        return false;
    }
    let Some(of) = program.modules[other.0].declarations[other.1].owner else {
        return true;
    };
    let takes_with = |names: &[&str]| {
        let body = program.body_tree.owner(of);
        crate::constant::takes_with(program, operator, (of, body), names)
    };
    // A call names an option only where the candidate it selects, or the
    // operator, declares it. Whether it gives a generic one is not known here.
    let mut names: Vec<&str> = (public.parameters.iter().map(|own| own.name.as_str()))
        .chain((public.generics.iter().chain(&selected.generics)).map(|own| own.name.as_str()))
        .collect();
    let packed = public.parameters.iter().any(|own| own.pack.is_some());
    let (Given::Written(arguments, braced), false) = (given, packed) else {
        // Each option may be given, and by position to a parameter of any name.
        let options = (selected.parameters.iter().enumerate()).filter(|(slot, _)| further(slot));
        let options: Vec<_> = options.map(|(_, option)| option).collect();
        let placed = options.iter().any(|option| !option.configuration);
        let others = (taking.parameters.iter()).filter(|own| placed && !own.configuration);
        names.extend((options.into_iter().chain(others)).map(|own| own.name.as_str()));
        return takes_with(&names);
    };
    let extra: Vec<(usize, &hir::Argument)> = (arguments.iter())
        .filter_map(|argument| Some((argument.parameter?, argument)))
        .filter(|(slot, _)| further(slot))
        .collect();
    let fixed = public.positional_parameters().count();
    let in_braces = |argument: &hir::Argument| braced.contains(&argument.value.at);
    // FN-8: the typed call does not keep which arguments had a name, but those
    // without come first. So each split of those that may have had none is tried.
    let unnamed: Vec<&hir::Argument> = (selected.positional_parameters().skip(fixed))
        .map_while(|(slot, _)| {
            let (_, argument) = extra.iter().find(|(from, _)| *from == slot)?;
            (!in_braces(argument)).then_some(*argument)
        })
        .collect();
    let paired: Vec<usize> = paired.iter().filter_map(|(_, to)| *to).collect();
    let places = Places {
        taking,
        operands: &paired,
        fixed,
    };
    (0..=unnamed.len()).any(|count| {
        let positional = (unnamed[..count].iter().copied()).chain(
            (extra.iter().map(|(_, argument)| *argument))
                .filter(|argument| matches!(argument.pack, Some(hir::PackKey::Position(_)))),
        );
        let mut bound: Vec<(Option<usize>, &hir::Argument)> = (positional.enumerate())
            .map(|(position, argument)| (places.at(position), argument))
            .collect();
        for &(slot, argument) in &extra {
            let name = match &argument.pack {
                Some(hir::PackKey::Position(_)) => continue,
                Some(hir::PackKey::Name(name)) => name,
                None if unnamed[..count]
                    .iter()
                    .any(|one| std::ptr::eq(*one, argument)) =>
                {
                    continue;
                }
                None => &selected.parameters[slot].name,
            };
            bound.push((places.named(name, in_braces(argument)), argument));
        }
        // GEN-6f.2: each argument has a parameter of its own, or stands in a pack.
        let mut names = names.clone();
        // How many arguments each slot takes. A call that still has a spread to
        // expand selects no candidate, so each argument here is one entry (FN-19).
        let mut filled: BTreeMap<usize, u64> = BTreeMap::new();
        for (to, argument) in bound {
            let Some(to) = to else { return false };
            if !may_take(program, &taking.parameters[to].ty, &argument.value.ty) {
                return false;
            }
            *filled.entry(to).or_default() += 1;
        }
        for (to, count) in filled {
            let parameter = &taking.parameters[to];
            if !may_hold(program, parameter, count) {
                return false;
            }
            names.push(&parameter.name);
        }
        takes_with(&names)
    })
}

/// FN-8, FN-19: whether `parameter` takes `count` arguments: one, or for a pack a
/// number within its own bounds and those of the type pack it takes its types from.
fn may_hold(program: &Program, parameter: &Parameter, count: u64) -> bool {
    if parameter.pack.is_none() {
        return count == 1;
    }
    let of_types = match &parameter.ty {
        Type::Parameter { at, .. } => type_pack_bounds(program, *at),
        _ => None,
    };
    (of_types.into_iter().chain([parameter.pack_bounds]))
        .all(|(least, most)| least <= count && most.is_none_or(|most| count <= most))
}

/// Where a candidate takes the arguments that a call gives beyond the operands of
/// its operator.
struct Places<'p> {
    /// The candidate.
    taking: &'p Signature,
    /// Its parameters that stand for the operator's.
    operands: &'p [usize],
    /// How many of the operator's are given by position.
    fixed: usize,
}

impl Places<'_> {
    /// FN-8: the parameter of the argument without a name at `position`, counted
    /// after the operands. A positional pack takes those that the other parameters
    /// leave, and a named one takes none.
    fn at(&self, position: usize) -> Option<usize> {
        let mut further = self.taking.positional_parameters().skip(self.fixed);
        let parameters = &self.taking.parameters;
        (further.nth(position).map(|(slot, _)| slot))
            .or_else(|| (parameters.iter()).position(|own| own.pack == Some(Pack::Positional)))
    }

    /// FN-18, EXPR-10: the parameter of the argument `name`. Only one written in
    /// braces is for a brace parameter, which it names first.
    fn named(&self, name: &str, in_braces: bool) -> Option<usize> {
        let parameters = &self.taking.parameters;
        let find = |configuration: bool| {
            (0..parameters.len()).find(|slot| {
                let own = &parameters[*slot];
                own.configuration == configuration
                    && own.pack.is_none()
                    && own.name == name
                    && !self.operands.contains(slot)
            })
        };
        (in_braces.then(|| find(true)).flatten())
            .or_else(|| find(false))
            .or_else(|| (parameters.iter()).position(|own| own.pack == Some(Pack::Named)))
    }
}

/// Whether a parameter of the type `taken` may take a value of `given`. One
/// that takes it by a conversion is less specific than what was selected.
fn may_take(program: &Program, taken: &Type, given: &Type) -> bool {
    use crate::constant::non_null;
    let (taken, given) = (non_null(taken), non_null(given));
    if undecided(taken) || undecided(given) {
        return true;
    }
    match (taken, given) {
        (Type::Scalar(taken), Type::Scalar(given)) => taken == given,
        (
            Type::Named {
                module,
                declaration,
                ..
            },
            Type::Named {
                module: of,
                declaration: given,
                ..
            },
        ) => {
            (module, declaration) == (of, given)
                || super::requirements::abstract_struct(program, taken) == Some(true)
        }
        _ => std::mem::discriminant(taken) == std::mem::discriminant(given),
    }
}

/// Whether `ty` is known only where an instance gives it, or not at all.
fn undecided(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown | Type::Hole
    )
}

/// The equality of each part of a value.
#[ext(PartEqualities)]
impl Program {
    /// How `==` compares two values of the part's type `ty`, with the
    /// candidates of `test_candidates` in view (OPS-2, TST-1): see
    /// [`PartEquality`].
    pub fn part_equality(
        &self,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> PartEquality {
        part_equality(self, ty, test_candidates)
    }

    /// The call of a part's equality `answer` ([`PartEquality::Declared`])
    /// for two values of `ty`, at `at`, as the analyser would have written
    /// it with the candidates of `test_candidates` in view (TST-1): of the
    /// candidate the program declares, or, for core's default `==`, of the
    /// `compare_` it reads (OPS-12). Its arguments are unread values of
    /// `ty`. A stage after the analyser finds the call's instance by it.
    pub fn part_call(
        &self,
        answer: &Answer,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
        at: Location,
    ) -> Option<crate::hir::Expr> {
        part_call(self, answer, ty, test_candidates, at)
    }

    /// OPS-2, OPS-12, OPS-14: for a plain abstract part, keep core's
    /// default `eq_` as a call. Its instance registers the parent comparison
    /// and selects candidates for the fields of each possible held struct.
    pub fn parent_equality_call(
        &self,
        ty: &Type,
        scope: Option<TestCandidateScope>,
        at: Location,
    ) -> Option<Expr> {
        if super::requirements::abstract_struct(self, ty) != Some(true) {
            return None;
        }
        candidate_call(&self.equality(ty, scope)?, ty, scope, at)
    }

    /// The calls of core's default equality for abstract parts and each equality a program
    /// declares that `==` of two values of `ty` reaches through its
    /// parts at any depth, with the candidates of `test_candidates` in
    /// view (OPS-2).
    pub fn part_calls(
        &self,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
        at: Location,
    ) -> Vec<crate::hir::Expr> {
        part_calls(self, ty, test_candidates, at).equality_calls
    }

    /// OPS-2: the types of the parts of a value of `ty` that core's
    /// structural `==` compares, each by its own type's `==`: a tuple's
    /// positions, a nullable's payload, a result's value and error, a
    /// list's element, a dictionary's value and a concrete struct's
    /// fields. An empty vector for any other type.
    pub fn equality_parts(&self, ty: &Type) -> Vec<Type> {
        parts(self, ty)
    }

    /// OPS-2, TYPE-9: structural equality reads a field as an ordinary
    /// value. An atomic field contributes its payload to the comparison.
    pub fn equality_field_type(&self, field: &Type) -> Type {
        super::held::held_type(self, field)
    }

    /// Core's native `eq_<T>(lhs: T, rhs: T) requires !compare_(T, T)`,
    /// OPS-2's structural `==`, as its module and declaration.
    pub fn structural_equality(&self) -> Option<(usize, usize)> {
        structural_equality(self)
    }
}

impl Env<'_> {
    /// OPS-2, GEN-7 (I1), GEN-13: the instance decides a part's equality
    /// for a value argument such as `Tag<N>` or `Tag<N + 1>` just as for
    /// a type parameter or a pack member.
    pub(super) fn dependent_part(&self, ty: &Type) -> bool {
        ty.any_part(
            &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
            &|constant| {
                self.signature
                    .generics
                    .iter()
                    .any(|generic| constant.value.names_one_of(&[generic.at]))
            },
        )
    }
}

impl Typer<'_> {
    /// Where `(module, declaration)` is core's structural `eq_<T>` and
    /// `generics` gives it a whole type, record what `==` selects for
    /// the type of each of that type's parts (module docs).
    pub(in crate::values) fn note_parts(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
    ) {
        let program = self.env.program;
        if structural_equality(program) != Some((module, declaration)) {
            return;
        }
        let [Argument::Type(ty)] = generics else {
            return;
        };
        if !whole(ty) {
            return;
        }
        let parts = parts(program, ty);
        if parts.iter().any(|part| self.env.dependent_part(part)) {
            // GEN-7 (I1), GEN-16: the equality of a part that names a
            // generic parameter is selected with the instance's arguments,
            // so each instance reads this answer again, to record and
            // check the parts it then has.
            program.defer_body_to_instances(
                self.env.declaration.typing_owner(),
                crate::obligations::Entry::Select,
                self.env.declaration.at,
            );
        }
        for part in parts {
            self.note_equality(part);
        }
    }

    /// Record what `==` selects for two values of `ty` (OPS-2, OPS-12),
    /// once for `ty` and the test candidates in view (TST-1).
    pub(in crate::values) fn note_equality(&mut self, ty: Type) {
        let program = self.env.program;
        // GEN-7, GEN-16: a type that names a generic parameter has the
        // equality its declaration's requirements state; what answers
        // it is known, and recorded, where its instance is read.
        if !whole(&ty) || self.env.dependent_part(&ty) {
            return;
        }
        let Some(complement) = complement(program) else {
            return;
        };
        let scope = self.env.test_candidates;
        if !program.enter_equality(&ty, scope) {
            return;
        }
        let failures = crate::declared::size_failures();
        let answer = self.equality_answer(complement, &ty);
        // OPS-14. Dictionary comparison uses == for each value. Record it
        // after reserving the dictionary above so recursive fields stop.
        if let Type::Dict { value, .. } = &ty
            && core_dictionary(program, &answer)
        {
            self.note_equality((**value).clone());
        }
        let collection_comparison = if matches!(ty, Type::List { .. } | Type::Tuple(_)) {
            self.collection_comparison(&answer)
        } else {
            CollectionComparison::Plain
        };
        program.answer_equality(Equality {
            ty,
            test_candidates: scope,
            answer,
            collection_comparison,
            past_size: crate::declared::size_failures() > failures,
        });
    }

    /// OPS-14, GEN-16: core's tuple `compare_` already records each member
    /// answer in `requirements`. Follow those answers once, even for nested tuples.
    fn collection_comparison(&self, answer: &Answer) -> CollectionComparison {
        let mut comparison = CollectionComparison::Plain;
        let program = self.env.program;
        let structural = structural_equality(program);
        let mut pending = vec![answer];
        while let Some(next) = pending.pop() {
            let Answer::Candidate {
                module,
                declaration,
                generics,
                requirements,
                ..
            } = next
            else {
                continue;
            };
            let callee = (*module, *declaration);
            if Some(*module) != program.core() {
                return CollectionComparison::Declared;
            }
            if Some(callee) == structural
                || matches!(generics.as_slice(), [Argument::Type(ty)]
                    if super::requirements::abstract_struct(program, ty) == Some(true))
            {
                // A sibling tuple member can still select a program candidate.
                comparison = CollectionComparison::Core;
            }
            pending.extend(requirements);
        }
        comparison
    }

    /// Answer core's equality requirement for two values of one type.
    fn equality_answer(&mut self, (module, declaration): (usize, usize), ty: &Type) -> Answer {
        self.independent_selection(|typer| {
            typer
                .answers(module, declaration, &[Argument::Type(ty.clone())])
                .into_iter()
                .next()
                .unwrap_or(Answer::Unread)
        })
    }

    /// OPS-2, GEN-7: reports the errors of the one failed callback trial
    /// of a call, and records once the parts among them as the
    /// declaration's reports, which the trial's `take_back` dropped
    /// ([`Typer::take_back`]).
    pub(in crate::values) fn report_failure(&mut self, failure: super::candidates::Failure) {
        for part in failure.parts {
            self.env.program.record_reported_part(part);
        }
        for diagnostic in failure.diagnostics {
            self.results.diagnostics.emit(diagnostic);
        }
    }

    /// OPS-2, GEN-5: `==` of two values of `compared`, read at `at`,
    /// compares each part by what `==` selects for the part's type. A
    /// part, at any depth, for which no one candidate is selected, none
    /// or two that tie, is reported there, `operator.no_candidate`: the
    /// comparison has no equality for it.
    pub(in crate::values) fn check_parts(&mut self, compared: &Type, at: Location) {
        self.check_roots(std::slice::from_ref(compared), at);
    }

    /// [`Typer::check_parts`] of each type in `roots`, the types one call
    /// compares structurally, in one walk: a part two of them hold, as
    /// the `Grade` of `tuple<Grade, i64>` and of `tuple<Grade, Grade>`,
    /// is reported once, naming the first that holds it. A part, by its
    /// type, already reported at `at` is not reported again, as where a
    /// field loop reads its body for two fields of one type (CTRL-12,
    /// #1789); another type there is, a same-named one of another module
    /// included (UNIT-4).
    fn check_roots(&mut self, roots: &[Type], at: Location) {
        let program = self.env.program;
        // Shared across the roots: each type is walked once, and each
        // unselected part is found once.
        let mut walk = PartWalk::default();
        for compared in roots {
            let before = walk.found.len();
            self.unselected_parts(compared, &mut walk);
            for part in &walk.found[before..] {
                // GEN-7: a part the declaration reported at this site where
                // it was read is not reported again by each instance.
                let owner = self.env.declaration.typing_owner();
                let key = (owner, at, part.clone());
                let declaration = self.env.instance().is_empty();
                if !declaration && program.reported_parts.borrow().contains(&key) {
                    continue;
                }
                let report = part_report(program, compared, part, at);
                if self.part_reported(&report) {
                    continue;
                }
                if declaration {
                    program.record_reported_part(key);
                }
                self.results.diagnostics.emit(report);
            }
        }
        // GEN-13d: a declared equality that keeps reaching a new type is
        // rejected at the comparison that makes the first of them.
        if let Some(callee) = walk.past {
            super::requirements::past_part_nesting(at, callee, program, self.results.diagnostics);
        }
    }

    /// True where the sink holds a report of the part `report` reports,
    /// at its site, whatever type held it: of the part's type, as its
    /// related places and its note tell it ([`part_report`]).
    fn part_reported(&self, report: &Diagnostic) -> bool {
        let Some(clause) = report
            .message
            .split_once(" compares ")
            .map(|(_, clause)| clause)
        else {
            return false;
        };
        self.results.diagnostics.as_slice().iter().any(|other| {
            other.primary == report.primary
                && is_part_report(other)
                && other.related == report.related
                && other.notes == report.notes
                && other.message.ends_with(clause)
        })
    }

    /// Where `(module, declaration)` is core's structural `eq_<T>`, with
    /// a whole `T` in `generics`, check its parts ([`Typer::check_parts`]).
    /// Where it is another candidate, as core's `ne_<T>` (OPS-12) or a
    /// program's `same<T>(a: T, b: T) requires eq_(T, T) -> bool`, check
    /// the structural `eq_<T>` that answers its `requirements`, at any
    /// depth: that comparison is made for this call, which is where its
    /// types are known (OPS-2, GEN-5, GEN-16). A candidate with
    /// `type_packs` has its requirements answered with them, those it
    /// states of every pack member included (GEN-10,
    /// [`Typer::pack_answers`]).
    pub(in crate::values) fn check_structural(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
        requirements: &[Answer],
        at: Location,
    ) {
        let program = self.env.program;
        if structural_equality(program) == Some((module, declaration)) {
            if let [Argument::Type(ty)] = generics
                && whole(ty)
            {
                self.check_parts(ty, at);
            }
        } else if type_packs.is_empty() {
            self.check_answers(requirements, at);
        } else {
            let answers = self.pack_answers((module, declaration), generics, type_packs);
            self.check_answers(&answers, at);
        }
    }

    /// True where a structural `==` answers one of `answers`, at any
    /// depth: a call with them compares some type part by part.
    pub(in crate::values) fn compares_structurally(&mut self, answers: &[Answer]) -> bool {
        !self.structural_roots(answers).is_empty()
    }

    /// [`Typer::check_structural`] of each candidate in `answers`, the
    /// answers of a call's requirements, at the call `at`, in one walk
    /// ([`Typer::check_roots`]): a part that two requirements' answers
    /// reach, through one compared type, as `eq_(U, U)` and a
    /// `judge(U, U)` that requires it again, or through two, as
    /// `eq_(A, A)` and `eq_(B, B)`, is reported once.
    pub(in crate::values) fn check_answers(&mut self, answers: &[Answer], at: Location) {
        let roots = self.structural_roots(answers);
        self.check_roots(&roots, at);
    }

    /// `ty`, or its parts at any depth that its structural `==` compares, for
    /// which `==` selects no one candidate (OPS-2).
    pub(super) fn unselected_equalities(&mut self, ty: &Type) -> Vec<Type> {
        self.note_equality(ty.clone());
        match part_equality(self.env.program, ty, self.env.test_candidates) {
            PartEquality::Unselected => vec![ty.clone()],
            PartEquality::Structural => {
                let mut walk = PartWalk::default();
                self.unselected_parts(ty, &mut walk);
                walk.found
            }
            PartEquality::Declared(_) | PartEquality::Plain => Vec::new(),
        }
    }

    /// The parts of `compared`, at any depth, whose `==` selects no one
    /// candidate, each once, in `walk.found`. `walk.seen` holds the types
    /// already looked at: each is looked at once, however many places hold
    /// it, and a type that holds itself ends the walk. A part's declared
    /// equality reaches the parts of each structural `==` that answers its
    /// requirements, a type pack's members' included
    /// ([`Typer::structural_roots`]). GEN-13d: one declared equality is
    /// walked into no more than [`REQUIRING`] times at once, as a
    /// requirement is tested, and none [`GROWING`] times over through a
    /// part each heavier than the last, nor through one heavier than a
    /// type may be (`declared::WEIGHT`), nor to a part whose answer met
    /// that bound: past it, as where each type it
    /// reaches is a new and larger one, `walk.past` names it and the whole
    /// walk ends, before a type that doubles at each step is built.
    ///
    /// [`REQUIRING`]: super::requirement_solver::REQUIRING
    fn unselected_parts(&mut self, compared: &Type, walk: &mut PartWalk) {
        if walk.past.is_some() || walk.seen.contains(compared) {
            return;
        }
        walk.seen.push(compared.clone());
        let program = self.env.program;
        for part in parts(program, compared) {
            if self.env.dependent_part(&part) {
                // Judged where the instance is read (GEN-7, GEN-16).
                continue;
            }
            match part_equality(program, &part, self.env.test_candidates) {
                // GEN-13d: a part reached through a declared equality whose
                // answer met the weight bound is past what is followed, not
                // one no candidate takes: the equality that reached it
                // keeps growing.
                PartEquality::Unselected
                    if !walk.path.active.is_empty()
                        && program.equality_past_size(&part, self.env.test_candidates) =>
                {
                    walk.past = walk.path.active.last().map(|(callee, _)| *callee);
                    return;
                }
                PartEquality::Unselected if whole(&part) && !walk.found.contains(&part) => {
                    walk.found.push(part);
                }
                PartEquality::Structural => self.unselected_parts(&part, walk),
                // GEN-16: a declared equality's requirements may be answered
                // by the structural `==` of another type, whose parts this
                // comparison compares as well: those it states of a type
                // pack's members too (GEN-10).
                PartEquality::Declared(Answer::Candidate {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    requirements,
                    ..
                }) => {
                    let callee = (module, declaration);
                    if !walk.path.enter(callee, &part) {
                        walk.past = Some(callee);
                        return;
                    }
                    let answers = if type_packs.is_empty() {
                        requirements
                    } else {
                        self.pack_answers(callee, &generics, &type_packs)
                    };
                    for compared in self.structural_roots(&answers) {
                        self.unselected_parts(&compared, walk);
                    }
                    walk.path.active.pop();
                }
                _ => {}
            }
        }
    }

    /// The types `T` of each structural `eq_<T>` among `answers` and the
    /// answers of their candidates' requirements, at any depth
    /// ([`structural_answers`]). A candidate with a type pack has its
    /// requirements answered with the pack here, for this check alone,
    /// those over the pack's members included ([`Typer::pack_answers`]).
    /// GEN-13: a candidate met again on the way, with the same arguments,
    /// ends the walk there, and one declaration is walked into no more
    /// than [`REQUIRING`] times at once, as a requirement is tested.
    ///
    /// [`REQUIRING`]: super::requirement_solver::REQUIRING
    fn structural_roots(&mut self, answers: &[Answer]) -> Vec<Type> {
        let mut found = Vec::new();
        self.walk_structural(answers, &mut Vec::new(), &mut found);
        found
    }

    /// One level of [`Typer::structural_roots`]: `walking` holds each
    /// candidate the walk is within.
    fn walk_structural(
        &mut self,
        answers: &[Answer],
        walking: &mut Vec<WalkedCandidate>,
        found: &mut Vec<Type>,
    ) {
        let program = self.env.program;
        for answer in answers {
            let Answer::Candidate {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } = answer
            else {
                continue;
            };
            let callee = (*module, *declaration);
            if structural_equality(program) == Some(callee) {
                found.extend(structural_answers(program, std::slice::from_ref(answer)));
                continue;
            }
            let instances = walking.iter().filter(|walked| walked.0 == callee).count();
            if instances >= super::requirement_solver::REQUIRING
                || walking.iter().any(|walked| {
                    walked.0 == callee && walked.1 == *generics && walked.2 == *type_packs
                })
            {
                continue;
            }
            walking.push((callee, generics.clone(), type_packs.clone()));
            if type_packs.is_empty() {
                self.walk_structural(requirements, walking, found);
            } else {
                let answered = self.pack_answers(callee, generics, type_packs);
                self.walk_structural(&answered, walking, found);
            }
            walking.pop();
        }
    }
}

/// What [`Typer::unselected_parts`] carries through one walk of the
/// parts of the types one call compares.
#[derive(Default)]
struct PartWalk {
    /// The types already looked at, each looked at once.
    seen: Vec<Type>,
    /// The parts found with no one `==`, each once.
    found: Vec<Type>,
    /// The declared equalities the walk is within (GEN-13d).
    path: EqualityPath,
    /// The declared equality the walk went past the bound in, if any.
    past: Option<(usize, usize)>,
}

/// How many declared parts of one equality, each heavier than the last,
/// the walk follows before it takes the types to grow without end
/// (GEN-13d): a type that is reached again smaller ends the walk where it
/// repeats, so only one that keeps growing goes on.
pub(super) const GROWING: usize = 8;

/// GEN-13d: bounds on the current path through equality requirements
/// or through the concrete descendants compared by an abstract type.
#[derive(Clone, Default)]
pub struct EqualityPath {
    active: Vec<((usize, usize), usize)>,
}

impl EqualityPath {
    /// Enter an application on this path if it stays within the bounds.
    /// Clone the path for siblings so independent applications do not count.
    pub fn enter(&mut self, owner: (usize, usize), ty: &Type) -> bool {
        let weight = crate::declared::weight(ty);
        if self.keeps_growing(owner, weight) {
            return false;
        }
        self.active.push((owner, weight));
        true
    }

    /// True where reaching `callee` through a part of `weight` is past a
    /// bound (GEN-13d): the part is heavier than a type may be, `callee`
    /// is walked into [`REQUIRING`] times at once, or the last
    /// [`GROWING`] parts that reached it, this one included, each weighed
    /// more than the one before.
    ///
    /// [`REQUIRING`]: super::requirement_solver::REQUIRING
    fn keeps_growing(&self, callee: (usize, usize), weight: usize) -> bool {
        let reached: Vec<usize> = self
            .active
            .iter()
            .filter(|(active, _)| *active == callee)
            .map(|(_, weight)| *weight)
            .collect();
        let recent = &reached[reached.len().saturating_sub(GROWING - 1)..];
        weight > crate::declared::WEIGHT
            || reached.len() >= super::requirement_solver::REQUIRING
            || (recent.len() == GROWING - 1
                && recent.iter().chain([&weight]).is_sorted_by(|a, b| a < b))
    }
}

/// A candidate [`Typer::walk_structural`] is within, by its declaration,
/// generic arguments and type packs.
type WalkedCandidate = ((usize, usize), Vec<Argument>, Vec<TypePackArgument>);

/// The rules cited by the report of a part with no one `==`
/// ([`Typer::check_parts`]).
const PART_RULE: &str = "OPS-2, GEN-5";

/// The report that `==` of `compared`, at `at`, compares `part` by an
/// `==` that selects no one candidate. Two types can be shown alike, as
/// `Grade` of two modules (UNIT-4): the report names, as related
/// places, the declaration of each named type in `part`, and, where two
/// named types in it are shown alike, notes `part` with each named type
/// written with its module's path, so that it is told by its type, by a
/// reader and by [`Typer::part_reported`].
fn part_report(program: &Program, compared: &Type, part: &Type, at: Location) -> Diagnostic {
    let mut report = error(
        Category::Operator,
        codes::OPERATOR_NO_CANDIDATE,
        at,
        format!(
            "`==` of `{compared}` compares its part of `{part}` by `==`, which selects no one candidate"
        ),
        PART_RULE,
    );
    // `any_part` takes a shared closure: the `RefCell` lets it collect.
    let named = std::cell::RefCell::new(Vec::new());
    part.any_part(
        &|ty| {
            if let Type::Named {
                name,
                module,
                declaration,
                ..
            } = ty
            {
                let mut named = named.borrow_mut();
                if !named
                    .iter()
                    .any(|(m, d, _)| (m, d) == (module, declaration))
                {
                    named.push((*module, *declaration, name.clone()));
                }
            }
            false
        },
        &|_| false,
    );
    let named = named.into_inner();
    for (module, declaration, name) in &named {
        let declared = program.modules[*module].declarations[*declaration].at;
        report = report.with_related(declared, format!("`{name}` is declared here"));
    }
    let alike = named
        .iter()
        .enumerate()
        .any(|(index, (_, _, name))| named[..index].iter().any(|(_, _, other)| other == name));
    if alike {
        let mut qualified = part.clone();
        qualify(program, &mut qualified);
        report = report.with_note(format!("the part's type is `{qualified}`"));
    }
    report
}

/// Writes each named type in `ty`, at any depth, with its module's path,
/// and its test's where it is a test's (UNIT-4, TST-1), as
/// [`part_report`] notes a part: `first::Grade`.
fn qualify(program: &Program, ty: &mut Type) {
    let inner = |ty: &mut Type| qualify(program, ty);
    match ty {
        Type::Named {
            name,
            module,
            declaration,
            arguments,
            ..
        } => {
            let unit = &program.modules[*module];
            let owner = unit.declarations[*declaration].test_owner;
            *name = unit.qualified_declaration_name(name, owner);
            for argument in arguments {
                if let Argument::Type(argument) = argument {
                    inner(argument);
                }
            }
        }
        Type::Tuple(elements) => elements.iter_mut().for_each(inner),
        Type::List { element: one, .. }
        | Type::Set(one)
        | Type::Endpoint(one)
        | Type::Atomic(one)
        | Type::Delta(one)
        | Type::Trace { cell: one, .. }
        | Type::Nullable(one)
        | Type::Keyed(one, _)
        | Type::StripNull(one)
        | Type::RollingWindow { value: one, .. } => inner(one),
        Type::Dict { key, value } => {
            inner(key);
            inner(value);
        }
        Type::Result { value, error } => {
            inner(value);
            inner(error);
        }
        // A function's type is not compared part by part.
        _ => {}
    }
}

/// True where `report` is the report of a part with no one `==`
/// ([`Typer::check_parts`]), not another rejection.
pub(in crate::values) fn is_part_report(report: &Diagnostic) -> bool {
    report.code == hgl_diagnostics::Code::Catalogued(codes::OPERATOR_NO_CANDIDATE)
        && report.rule == Some(PART_RULE)
}

/// The types `T` of each structural `eq_<T>` among `answers` and the
/// answers of their candidates' requirements, at any depth.
fn structural_answers(program: &Program, answers: &[Answer]) -> Vec<Type> {
    let mut found = Vec::new();
    for answer in answers {
        let Answer::Candidate {
            module,
            declaration,
            generics,
            requirements,
            ..
        } = answer
        else {
            continue;
        };
        if structural_equality(program) == Some((*module, *declaration)) {
            if let [Argument::Type(ty)] = generics.as_slice()
                && whole(ty)
            {
                found.push(ty.clone());
            }
        } else {
            found.extend(structural_answers(program, requirements));
        }
    }
    found
}

/// How `==` compares two values of the part's type `ty` (OPS-2), as
/// recorded with `scope`'s test candidates in view: [`PartEquality`].
pub(crate) fn part_equality(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
) -> PartEquality {
    equality_for(program, ty, scope, false)
}

/// TYPE-8, OPS-14: a box checks held structs and their fields separately.
/// Typed comparisons still need the call that compares those structs.
fn equality_for(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    boxing: bool,
) -> PartEquality {
    let recorded = program.equalities.borrow();
    let Some(equality) = recorded
        .iter()
        .find(|e| e.ty == *ty && e.test_candidates == scope)
    else {
        return PartEquality::Unselected;
    };
    let Answer::Candidate {
        module,
        declaration,
        requirements,
        ..
    } = &equality.answer
    else {
        return PartEquality::Unselected;
    };
    if structural_equality(program) == Some((*module, *declaration))
        || (matches!(ty, Type::Dict { .. }) && core_dictionary(program, &equality.answer))
    {
        PartEquality::Structural
    } else if of_core(program, *module, requirements)
        && match equality.collection_comparison {
            CollectionComparison::Plain => true,
            CollectionComparison::Core => boxing,
            CollectionComparison::Declared => false,
        }
    {
        PartEquality::Plain
    } else {
        PartEquality::Declared(equality.answer.clone())
    }
}

/// OPS-12, OPS-14. Walk a dictionary's values only when core supplies
/// both the default equality and its comparison. Either can be overridden.
fn core_dictionary(program: &Program, answer: &Answer) -> bool {
    matches!(answer, Answer::Candidate { module, requirements, .. }
        if Some(*module) == program.core()
            && matches!(requirements.as_slice(), [Answer::Candidate { module: order, .. }]
                if order == module))
}

/// True where the candidate is core's, and so is each that answers its
/// requirements.
pub(in crate::values) fn of_core(
    program: &Program,
    module: usize,
    requirements: &[Answer],
) -> bool {
    Some(module) == program.core()
        && requirements.iter().all(|answer| match answer {
            Answer::Candidate {
                module,
                requirements,
                ..
            } => of_core(program, *module, requirements),
            Answer::Stated(_) | Answer::Unread => true,
        })
}

/// The call of the part's equality `answer` for two values of `ty`
/// ([`Program::part_call`]): of the candidate a program declares, or of
/// the `compare_` that core's default `==` reads (OPS-12).
pub(crate) fn part_call(
    program: &Program,
    answer: &Answer,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    at: Location,
) -> Option<Expr> {
    let Answer::Candidate {
        module,
        requirements,
        ..
    } = answer
    else {
        return None;
    };
    let called = if Some(*module) == program.core() {
        match requirements.as_slice() {
            [compare @ Answer::Candidate { .. }] => compare,
            _ => return None,
        }
    } else {
        answer
    };
    candidate_call(called, ty, scope, at)
}

/// Build the selected call with two unread operands for instance lookup.
fn candidate_call(
    called: &Answer,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    at: Location,
) -> Option<Expr> {
    let Answer::Candidate {
        operator,
        module,
        declaration,
        generics,
        type_packs,
        defaulted,
        operator_defaulted,
        requirements,
    } = called
    else {
        return None;
    };
    // The two values compared, read where the comparison is.
    let value = || Expr {
        kind: ExprKind::Unread,
        ty: ty.clone(),
        at,
        category: ValueCategory::Value,
        widened: false,
    };
    let (lhs, rhs) = (value(), value());
    let argument = |position: usize, value: Expr| hir::Argument {
        parameter: Some(position),
        pack: None,
        value,
    };
    Some(Expr {
        kind: ExprKind::Call {
            callee: Callee::Candidate {
                operator: *operator,
                operator_generics: Vec::new(),
                operator_type_packs: Vec::new(),
                module: *module,
                declaration: *declaration,
                generics: generics.clone(),
                type_packs: type_packs.clone(),
                defaulted: defaulted.clone(),
                operator_defaulted: operator_defaulted.clone(),
                requirements: requirements.clone(),
                test_candidates: scope,
            },
            arguments: vec![argument(0, lhs), argument(1, rhs)],
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        },
        ty: Type::Unknown,
        at,
        category: ValueCategory::Value,
        widened: false,
    })
}

/// OPS-2, OPS-14: core's parent calls request instances even when no
/// field needs a program candidate. Keep those dependencies separate.
#[derive(Default)]
pub(super) struct PartCalls {
    /// All calls needed by the instance pass.
    equality_calls: Vec<Expr>,
    /// Whether any call uses a candidate the program declares.
    pub(super) declared: bool,
    /// Abstract parts whose held fields may need such a candidate.
    pub(super) parents: Vec<Type>,
}

/// The calls of each part equality that `==` of two values of `ty`
/// reaches through its parts ([`Program::part_calls`]).
pub(super) fn part_calls(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    at: Location,
) -> PartCalls {
    // `seen` holds the types already walked, each walked once.
    fn walk(
        program: &Program,
        ty: &Type,
        (scope, at): (Option<TestCandidateScope>, Location),
        seen: &mut Vec<Type>,
        found: &mut PartCalls,
    ) {
        if seen.contains(ty) {
            return;
        }
        seen.push(ty.clone());
        for part in parts(program, ty) {
            match part_equality(program, &part, scope) {
                PartEquality::Declared(answer) if !seen.contains(&part) => {
                    seen.push(part.clone());
                    if let Some(call) = part_call(program, &answer, &part, scope, at) {
                        found.declared = true;
                        found.equality_calls.push(call);
                    }
                }
                PartEquality::Plain if !seen.contains(&part) => {
                    seen.push(part.clone());
                    if let Some(call) = program.parent_equality_call(&part, scope, at) {
                        found.parents.push(part);
                        found.equality_calls.push(call);
                    }
                }
                PartEquality::Structural => walk(program, &part, (scope, at), seen, found),
                PartEquality::Declared(_) | PartEquality::Plain | PartEquality::Unselected => {}
            }
        }
    }
    let mut found = PartCalls::default();
    walk(program, ty, (scope, at), &mut Vec::new(), &mut found);
    found
}

/// The type a comparison compares part by part, with the test
/// candidates in view where it is read (OPS-2, TST-1): the `T` of a call
/// of core's structural `eq_<T>`, or the `T?` of `==` or `!=` of a `T?`.
pub(crate) fn compared_by_parts(
    program: &Program,
    value: &Expr,
) -> Option<(Type, Option<TestCandidateScope>)> {
    match &value.kind {
        ExprKind::Call {
            callee:
                callee @ Callee::Candidate {
                    module,
                    declaration,
                    generics,
                    ..
                },
            ..
        } if program.structural_equality() == Some((*module, *declaration)) => {
            match generics.as_slice() {
                [Argument::Type(compared)] => Some((compared.clone(), callee.test_candidates())),
                _ => None,
            }
        }
        ExprKind::Binary {
            operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
            left,
            right,
            test_candidates,
        } if ![left, right]
            .into_iter()
            .any(|operand| matches!(operand.kind, ExprKind::Literal(Value::Null))) =>
        {
            // A test against `null` compares no payloads (TYPE-14).
            [&left.ty, &right.ty]
                .into_iter()
                .find(|ty| matches!(ty, Type::Nullable(_)))
                .map(|compared| (compared.clone(), *test_candidates))
        }
        _ => None,
    }
}

/// The parts of a value of `ty` that core's structural `==` compares,
/// each by its own type's `==` (OPS-2): a tuple's positions, a
/// nullable's payload, a result's value and error (ERR-2), a list's
/// element, a dictionary's value and a concrete struct's fields. A set's members are its keys, and a value
/// typed as an abstract struct is compared by core's `compare_`
/// (OPS-14): neither has parts here.
pub(crate) fn parts(program: &Program, ty: &Type) -> Vec<Type> {
    match ty {
        Type::Tuple(positions) => positions.clone(),
        Type::Nullable(payload) => vec![(**payload).clone()],
        Type::Result { value, error } => vec![(**value).clone(), (**error).clone()],
        Type::List { element, .. } => vec![(**element).clone()],
        Type::Dict { value, .. } => vec![(**value).clone()],
        Type::Named {
            module,
            declaration,
            ..
        } if !abstract_struct(program, (*module, *declaration)) => program
            .field_types(ty)
            .unwrap_or_default()
            .iter()
            .map(|field| program.equality_field_type(field))
            .collect(),
        _ => Vec::new(),
    }
}

/// True where the struct `(module, declaration)` is one another inherits
/// from: an abstract struct (TYPE-6).
fn abstract_struct(program: &Program, (module, declaration): (usize, usize)) -> bool {
    program.modules.iter().any(|unit| {
        unit.details.iter().any(|detail| {
            matches!(detail, Detail::Struct(read) if read.parents.iter().any(|parent| matches!(
                parent,
                Type::Named { module: m, declaration: d, .. } if *m == module && *d == declaration
            )))
        })
    })
}

/// Core's native `eq_<T>(lhs: T, rhs: T) requires !compare_(T, T)`: the
/// structural `==` of OPS-2.
pub(crate) fn structural_equality(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "eq_", |kind| {
        matches!(kind, DeclarationKind::NativeCandidate(Role::Value, _))
    })
}

/// Core's `ne_<T>(lhs: T, rhs: T) requires eq_(T, T) -> bool` (OPS-12).
pub(super) fn complement(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "ne_", |kind| {
        matches!(kind, DeclarationKind::Implementation(Role::Value, _))
    })
}

/// Core's candidate named `name`, of a kind `kind` admits, with one
/// generic parameter.
pub(super) fn core_candidate(
    program: &Program,
    name: &str,
    kind: impl Fn(DeclarationKind) -> bool,
) -> Option<(usize, usize)> {
    let core = program.core()?;
    let unit = &program.modules[core];
    unit.declarations
        .iter()
        .enumerate()
        .find(|(index, declared)| {
            declared.name == name
                && kind(declared.kind)
                && matches!(
                    unit.details.get(*index),
                    Some(Detail::Callable(signature)) if signature.generics.len() == 1
                )
        })
        .map(|(index, _)| (core, index))
}

/// What a kept lambda's body holds that waits for a part check
/// ([`Typer::body_callbacks`]).
enum Kept {
    /// A function given as a value.
    Callback(Box<Expr>),
    /// A direct call at `at`: only its callee, as its reading made it.
    Call {
        /// Where the call is written.
        at: Location,
        /// The function or operator candidate it selected.
        callee: Box<Callee>,
        /// The types of its arguments, which tell its reading from
        /// another of the site (CTRL-12).
        arguments: Vec<Type>,
    },
    /// `==` or `!=` at `at` of a nullable operand: the nullable operand
    /// types, whose payloads are compared (OPS-2).
    Comparison {
        /// Where the comparison is written.
        at: Location,
        /// The nullable operand types, each once.
        nullable: Vec<Type>,
    },
}

/// True where `value` is the literal `null`: a test of presence asks no
/// part's equality (OPS-2).
fn is_null_value(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Literal(Value::Null))
}

/// True where `inner` lies within `outer`, as a grouped callback's name
/// does within its parentheses.
fn within(inner: Location, outer: Location) -> bool {
    inner.file == outer.file
        && outer.span.start <= inner.span.start
        && inner.span.end <= outer.span.end
}

impl<'a> Typer<'a> {
    /// OPS-2, GEN-16: the part check of a call of `callee` at `at`, with
    /// `generics`, whose requirements `requirements` answer: each
    /// structural `==` that answers one has an equality for each part.
    /// Not for a call rejected, its report left out as a repeat or not:
    /// no part is reported beside the rejection, one its answers'
    /// candidates reach included (GEN-3, ERR-9).
    pub(super) fn check_call_parts(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, arguments): (&[Argument], &[Type]),
        requirements: &[hir::Answer],
    ) {
        if !super::requirements::rejected_reading(
            self.env.program,
            (callee, at),
            (generics, &[]),
            arguments,
            self.results.diagnostics,
        ) {
            self.check_answers(requirements, at);
        }
    }

    /// OPS-2, GEN-10, GEN-16: the part check of a call of `callee` with
    /// a type pack, at `at`, with `generics` and `type_packs` settled and
    /// its `requires` judged: its scalar requirements and those it states
    /// of every member of a pack are answered for this check alone
    /// ([`Typer::member_answers`]), and each structural `==` that
    /// answers one has an equality for each part (#1779). Not for a call
    /// rejected, its report left out as a repeat or not (GEN-3, ERR-9).
    pub(super) fn check_pack_call_parts(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        arguments: &[Type],
    ) {
        if super::requirements::rejected_reading(
            self.env.program,
            (callee, at),
            (generics, type_packs),
            arguments,
            self.results.diagnostics,
        ) {
            return;
        }
        let answers = self.pack_answers(callee, generics, type_packs);
        self.check_answers(&answers, at);
    }

    /// OPS-2, GEN-5, GEN-16: the part check of a callback read while it
    /// waited: on trial ([`Typer::ranking_callback`]) and kept for the
    /// selected candidate, or against a reflected template before the
    /// call's shared packs settled (GEN-17). As its reading would have
    /// made it: the structural `==` that answers a requirement of the
    /// function the callback names, or that the operator selects, has an
    /// equality for each part. A kept callback fits its template; its
    /// `requires` is tested first where its reading did not test it
    /// (`check_function_callback`).
    pub(super) fn check_selected_callback(&mut self, value: &Expr) {
        if self.modes.defer_parts() {
            return;
        }
        let ExprKind::StaticCallable(callee) = &value.kind else {
            return;
        };
        match callee.as_ref() {
            Callee::Function {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => self.check_function_callback(
                (*module, *declaration),
                (generics, type_packs, requirements),
                false,
                value.at,
            ),
            Callee::Candidate {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => self.check_structural(
                (*module, *declaration),
                (generics, type_packs),
                requirements,
                value.at,
            ),
            // FN-17: a lambda read while its check waited, kept as it
            // was read, has its body's callbacks checked now, each
            // reading as a fixed receiver checks it ([`Typer::replays`]).
            Callee::Anonymous(function) => {
                for read in self.body_callbacks(value.at, &function.body.statements) {
                    let before = self.results.diagnostics.len();
                    match read {
                        Kept::Call {
                            at,
                            callee,
                            arguments,
                        } => self.check_direct_call(at, &callee, &arguments),
                        Kept::Comparison { at, nullable } => {
                            // OPS-2: the payload of each nullable operand,
                            // as the reading's pairing checks it.
                            let site = self.symbol_tokens.get(&at).copied().unwrap_or(at);
                            for ty in nullable {
                                self.check_parts(&ty, site);
                            }
                        }
                        Kept::Callback(callback) => {
                            if self.replays(&callback) {
                                self.check_selected_callback(&callback);
                            }
                        }
                    }
                    self.drop_repeated_reports(before);
                }
            }
            _ => {}
        }
    }

    /// OPS-2, GEN-5, FN-17: the part check of the direct call at `at`,
    /// of `callee`, kept in a lambda read while part checks waited, as
    /// its reading with the checks on makes it
    /// ([`Typer::check_pack_call_parts`], [`Typer::check_structural`]): a
    /// function's requirements, a type pack's included, and an operator's
    /// selected candidate, a written `==` among them, at its symbol.
    /// Not for a call that reading rejected, by its `requires` or by its
    /// arguments not fitting: each reading of a site, as a field loop's for
    /// each field, is judged by what it gave the callee, as it recorded
    /// ([`rejected_reading`], GEN-3, ERR-9, CTRL-12).
    ///
    /// [`rejected_reading`]: super::requirements::rejected_reading
    fn check_direct_call(&mut self, at: Location, callee: &Callee, arguments: &[Type]) {
        match callee {
            Callee::Function {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                defer_pack_members,
                ..
            } => {
                if type_packs.is_empty() {
                    self.check_call_parts(
                        at,
                        (*module, *declaration),
                        (generics, arguments),
                        requirements,
                    );
                } else if !defer_pack_members
                    && type_packs.iter().all(|pack| !pack.infer_from_arguments)
                {
                    self.check_pack_call_parts(
                        at,
                        (*module, *declaration),
                        (generics, type_packs),
                        arguments,
                    );
                }
            }
            Callee::Candidate {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => {
                // LEX-21: the operator token its reading reported at.
                let site = self.symbol_tokens.get(&at).copied().unwrap_or(at);
                self.check_structural(
                    (*module, *declaration),
                    (generics, type_packs),
                    requirements,
                    site,
                );
            }
            _ => {}
        }
    }

    /// FN-17: whether a kept lambda's body `callback` is checked again.
    /// A reading keeps no callback it rejected, by an error at it or by
    /// its packs (GEN-10, GEN-17): each reading, as a field loop's for
    /// each field, keeps its own (CTRL-12, #1786). A part already
    /// reported at the site is not reported again
    /// ([`Typer::check_parts`]). A `requires.unmet` is of the reading
    /// whose callee and arguments it rejected (GEN-3), and is reported
    /// once at a site: the callback is not checked again where its own
    /// reading was so rejected, at its name within a grouped callback
    /// `(same)` included (ERR-9).
    fn replays(&self, callback: &Expr) -> bool {
        let reports = self.results.diagnostics.as_slice();
        let unmet = hgl_diagnostics::Code::Catalogued(codes::REQUIRES_UNMET);
        let ExprKind::StaticCallable(callee) = &callback.kind else {
            return false;
        };
        let Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            ..
        } = callee.as_ref()
        else {
            return true;
        };
        !reports.iter().any(|report| {
            report.code == unmet
                && within(report.primary, callback.at)
                && super::requirements::rejected_instance(
                    self.env.program,
                    ((*module, *declaration), report.primary),
                    (generics, type_packs),
                    self.results.diagnostics,
                )
        })
    }

    /// Drops each report made since `before` that repeats one the sink
    /// holds; a part's report is judged by its type where it is made
    /// ([`Typer::check_parts`]).
    fn drop_repeated_reports(&mut self, before: usize) {
        self.results.retract_diagnostics(before, |report, earlier| {
            !super::part_equalities::is_part_report(report) && earlier.contains(report)
        });
    }

    /// The functions given as values in the lambda written at `lambda`
    /// with `statements` for its body, and the direct calls and
    /// comparisons that wait for their part checks: those its body keeps,
    /// and those in each reading kept within it while part checks waited
    /// ([`Typer::keep_deferred_body`]), wherever its own site went: a
    /// direct anonymous call's body (FN-10), every typed reading of it,
    /// as a field loop's for each field (CTRL-12), and a `type(...)`
    /// query's operand (TYPE-18), a folded guard's included (CTRL-16).
    /// The readings are taken; each is checked as its reading made it
    /// ([`Typer::check_selected_callback`]). A call or a comparison keeps
    /// its callee or its operand types alone, not the expression with
    /// all it holds: calls nested in calls are not kept again by each
    /// that holds them.
    fn body_callbacks(&mut self, lambda: Location, statements: &[crate::hir::Stmt]) -> Vec<Kept> {
        let mut callbacks = Vec::new();
        let mut collect = |expression: &Expr| match &expression.kind {
            ExprKind::Call {
                callee: callee @ (Callee::Function { .. } | Callee::Candidate { .. }),
                arguments,
                ..
            } => callbacks.push(Kept::Call {
                at: expression.at,
                callee: Box::new(callee.clone()),
                arguments: arguments
                    .iter()
                    .map(|argument| argument.value.ty.clone())
                    .collect(),
            }),
            ExprKind::Binary {
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                left,
                right,
                ..
            } if !is_null_value(left) && !is_null_value(right) => {
                let nullable: Vec<Type> = [&left.ty, &right.ty]
                    .into_iter()
                    .filter(|ty| matches!(ty, Type::Nullable(_)) && whole(ty))
                    .fold(Vec::new(), |mut found, ty| {
                        if !found.contains(ty) {
                            found.push(ty.clone());
                        }
                        found
                    });
                if !nullable.is_empty() {
                    callbacks.push(Kept::Comparison {
                        at: expression.at,
                        nullable,
                    });
                }
            }
            ExprKind::StaticCallable(_) => {
                callbacks.push(Kept::Callback(Box::new(expression.clone())));
            }
            _ => {}
        };
        crate::hir::walk_statements(statements, &mut collect);
        let mut sites: Vec<Location> = Vec::new();
        for (at, _) in &self.deferred_bodies {
            let within = at.file == lambda.file
                && lambda.span.start <= at.span.start
                && at.span.end <= lambda.span.end;
            if within && !sites.contains(at) {
                sites.push(*at);
            }
        }
        for at in sites {
            let taken = self.deferred_bodies(at);
            self.deferred_bodies.push((at, None));
            for body in taken {
                crate::hir::walk_statements(&body, &mut collect);
            }
        }
        callbacks
    }

    /// OPS-2, GEN-16: the part check of the function `(module,
    /// declaration)` given as a callback at `at`, specialized with
    /// `generics` and `type_packs`, whose requirements `requirements`
    /// answer. Not while it waits ([`Modes::defer_parts`]).
    ///
    /// GEN-3: where a structural `==` is reached and the callback's
    /// `requires` was not `tested` where it was read, as where its
    /// template's result was still open, it is tested first: one that
    /// does not hold is that report, with no part reported beside it,
    /// and so is one rejected where it was read.
    /// GEN-10: beside a type pack, the scalar requirements and those over
    /// the pack's members are answered for this check alone (#1779).
    ///
    /// [`Modes::defer_parts`]: super::Modes::defer_parts
    pub(super) fn check_function_callback(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs, requirements): (&[Argument], &[TypePackArgument], &[Answer]),
        tested: bool,
        at: Location,
    ) {
        if self.modes.defer_parts() {
            return;
        }
        let packed;
        let answers = if type_packs.is_empty() {
            requirements
        } else {
            packed = self.pack_answers((module, declaration), generics, type_packs);
            &packed
        };
        if !self.compares_structurally(answers) {
            return;
        }
        if !tested {
            let reported = self.results.diagnostics.len();
            self.given_on_requires_met(at, (module, declaration), (generics, type_packs), &[]);
            if self.results.diagnostics.len() != reported {
                return;
            }
        }
        // GEN-3: a reading whose `requires` does not hold is rejected,
        // though its report, a repeat of one at this site, as a field
        // loop's for another field, is left out (ERR-9): no part is
        // reported beside it (CTRL-12, #1786).
        if super::requirements::rejected_instance(
            self.env.program,
            ((module, declaration), at),
            (generics, type_packs),
            self.results.diagnostics,
        ) {
            return;
        }
        self.check_answers(answers, at);
    }
}
