//! The selections that the instances of a graph can make of one call, where
//! only an instance says which of its arguments are connections (GEN-7e).

use super::*;
use std::rc::Rc;

/// How many arguments are each supposed a value and a connection on their
/// own. Any further ones are supposed the same as the last of these.
const APART: usize = 3;

/// What a call selects under one supposition: its candidate, where the
/// declaration names one, and the type it gives.
type Selects = (Option<(usize, usize)>, Type);

impl<'a> Typer<'a> {
    /// GEN-7e, GEN-5c, GEN-5d: the type of a call whose selection the
    /// declaration leaves to its instances, since an argument that is a
    /// connection in some of them only decides whether a candidate admits it.
    /// A type that the selections do not share is open, `Type::Hole`.
    ///
    /// `None` where the declaration selects: no argument waits, every
    /// supposition selects a candidate that gives the same type, or none
    /// selects one, which is reported here (GEN-7b).
    pub(in crate::values) fn instances_select(
        &mut self,
        (operator, candidates): (OperatorRef, &[Candidate<'a>]),
        given: &[Given],
        (wanted, requested, generics): (&Wanted, Option<&Type>, &[Argument]),
        (result_sets, type_packs): (&[Vec<Type>], &[hir::TypePackArgument]),
        (form, at, name): (Form, Location, Location),
        pending_default: Option<&ReflectedCall>,
    ) -> Option<Type> {
        let suppositions = self.suppositions(candidates, given, wanted);
        if suppositions.is_empty() {
            return None;
        }
        let tried = suppositions.len();
        let mut accepted: Vec<Selects> = Vec::with_capacity(tried);
        for supposed in suppositions {
            let selects = self.trial(|typer| {
                typer.with_position(Modes::SUPPOSED, Some(supposed), |typer| {
                    let cycles = typer.solver.cycles();
                    let ((((mut selected, untold), _), _), _) = typer.with_call_requirements(
                        operator,
                        given,
                        wanted,
                        name,
                        |typer, frame| {
                            typer.admitted_with_function_errors(
                                operator,
                                candidates,
                                given,
                                wanted,
                                pending_default,
                                frame,
                            )
                        },
                    );
                    if typer.solver.cycles() > cycles {
                        return None;
                    }
                    let provisional = (selected.len() == 1).then(|| &mut selected[0]);
                    match typer.select_per_instance(
                        operator,
                        given,
                        (wanted, requested, generics),
                        (result_sets, type_packs),
                        (form, at, name),
                        (untold, provisional),
                    ) {
                        Settled::Deferred(ty) => return Some((None, ty)),
                        Settled::Rejected(_) => return None,
                        Settled::Elsewhere if untold => return None,
                        Settled::Elsewhere | Settled::Provisional => {}
                    }
                    let [chosen] = &selected[..] else {
                        return None;
                    };
                    if typer.selection_fault(chosen, name).is_some() {
                        return None;
                    }
                    Some((Some((chosen.module, chosen.declaration)), chosen.gives()))
                })
            });
            accepted.extend(selects.value);
        }
        let (candidate, ty) = accepted.first()?;
        let one_type = accepted.iter().all(|(_, other)| other == ty);
        if one_type && accepted.len() == tried {
            if accepted.iter().any(|(other, _)| other != candidate) {
                self.results.defer_type_fit();
            }
            return None;
        }
        self.results.defer_type_fit();
        self.report_per_instance(name);
        Some(if one_type { ty.clone() } else { Type::Hole })
    }

    /// Each way the instances can make the arguments that wait connections or
    /// ordinary values. Two reads of one local are the same in all. Empty
    /// where none waits, or where no type here is taken otherwise of a
    /// connection (ERR-15).
    fn suppositions(
        &self,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
    ) -> Vec<Rc<[(Location, ValueCategory)]>> {
        let local = |value: &Expr| match value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(local),
            _ => None,
        };
        let waiting: Vec<&Expr> = (given.iter())
            .filter(|given| !given.by_function && self.category_waits(&given.value))
            .map(|given| &given.value)
            .collect();
        let result = |ty: &Type| matches!(ty, Type::Result { .. });
        let read = |ty: &Type| result(ty) || matches!(ty, Type::Nullable(_));
        let place = wanted.lifted.as_ref().map(|lifted| &lifted.place);
        let matters = waiting.iter().any(|value| read(&value.ty))
            || wanted.place.into_iter().chain(place).any(read)
            || candidates.iter().any(|(_, _, signature)| {
                signature.result.as_ref().is_some_and(read)
                    || (signature.parameters.iter()).any(|parameter| result(&parameter.ty))
            });
        if waiting.is_empty() || !matters {
            return Vec::new();
        }
        // The argument each one is supposed the same as, by its number.
        let mut apart: Vec<&Expr> = Vec::new();
        let numbered: Vec<(Location, usize)> = waiting
            .into_iter()
            .map(|value| {
                let same = apart.iter().position(|other| {
                    other.at == value.at || local(value).is_some() && local(other) == local(value)
                });
                let number = same.unwrap_or_else(|| {
                    apart.push(value);
                    apart.len() - 1
                });
                (value.at, number.min(APART - 1))
            })
            .collect();
        (0..1_usize << apart.len().min(APART))
            .map(|connected| {
                (numbered.iter())
                    .map(|&(at, number)| {
                        let category = if (connected >> number) & 1 == 1 {
                            ValueCategory::Connection
                        } else {
                            ValueCategory::Value
                        };
                        (at, category)
                    })
                    .collect()
            })
            .collect()
    }
}
