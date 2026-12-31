//! GEN-7c, GEN-10a: possible type views of a reflected input pack.
//! The declaration trial tests the whole requirement with one view per
//! pack. Keys and placement still wait for the instance (FN-19b).

use super::*;
use crate::values::operands::SourceOperands;

/// The equality tests that can distinguish entries of one input pack.
pub(super) struct View {
    pack: Location,
    bound: Type,
    operands: Vec<Type>,
    other: Vec<PredicateAnswer>,
}

impl View {
    /// GEN-3: direct equality, inequality and finite membership distinguish
    /// only the listed types. Leave other predicates to the general reader.
    pub(super) fn read(
        program: &Program,
        node: &SourceUse,
        predicates: &[(SourceUse, bool)],
    ) -> Option<Self> {
        let (view, name) = pack_view(node.iteration_domain()?)?;
        if view.bare_name() != Some("types") {
            return None;
        }
        let pack = declared_at(program, &name)?;
        let binder = node.quantifier_name()?;
        let at = Location::new(node.view().at().file, binder.span);
        let bound = Type::Parameter {
            at,
            name: binder.text.to_string(),
        };
        let mut operands = Vec::new();
        let mut other = Vec::new();
        for (predicate, _) in predicates {
            // The operands belong to the callee, possibly in another module.
            let written = |node: &SourceUse| Some(&program.written_of(node.owner, node.used)?.ty);
            // GEN-3: P == P, P != P and P in {P, ...} have a fixed
            // answer. They distinguish no additional class of entries.
            if let Some(answer) = identity::one_type(
                predicate,
                |operand| {
                    written(operand)
                        .filter(|ty| identity::symbolic(ty))
                        .cloned()
                },
                |left, right| same_type(left, right) == Some(true),
            ) {
                other.push((predicate.site(), Some(answer)));
                continue;
            }
            let compared = Typer::compared_element_types(predicate, at, written)?;
            operands.extend_from_slice(compared.values());
            other.push((
                predicate.site(),
                Some(predicate.predicate()? == Predicate::NotEqual),
            ));
        }
        Some(Self {
            pack,
            bound,
            operands,
            other,
        })
    }
}

/// GEN-10a: order and multiplicity cannot affect a type quantifier.
/// Try presence or absence for each distinguishable type and for the
/// remaining class. An entry of that class matches none of the operands.
pub(super) struct Trials {
    /// Answers used only when the remaining symbolic entry is compared.
    pub(super) other: Vec<PredicateAnswer>,
    /// Each selection supplies only the unknown suffix. The quantifier
    /// reader visits the original fixed inputs in every trial (GEN-17).
    pub(super) selections: Vec<Vec<hir::TypePackArgument>>,
}

/// GEN-17: callback templates can reflect the same source after
/// different fixed inputs. Choose the suffix once for all those slots.
struct Suffix {
    source: Location,
    slots: Vec<usize>,
    types: Vec<Type>,
}

/// Build the shared views for one binding of the ordinary generics.
pub(super) fn trials(
    typer: &Typer<'_>,
    callee: (usize, usize),
    (generics, packs): (&[Argument], &[hir::TypePackArgument]),
    views: &[View],
) -> Option<Trials> {
    let program = typer.env.program;
    let (parameters, condition) = required(program, callee)?;
    let map: Vec<_> = parameters.iter().map(|p| p.at).zip(generics).collect();
    let slot = |at| parameters.iter().position(|p| p.at == at);
    let mut classes: Vec<Suffix> = Vec::new();
    let mut other = Vec::new();
    for view in views {
        let parameter = slot(view.pack)?;
        let source = packs
            .iter()
            .find(|pack| pack.parameter == parameter)?
            .forwarded_from?;
        let index = classes
            .iter()
            .position(|suffix| suffix.source == source)
            .unwrap_or_else(|| {
                classes.push(Suffix {
                    source,
                    slots: Vec::new(),
                    types: vec![view.bound.clone()],
                });
                classes.len() - 1
            });
        let suffix = &mut classes[index];
        if !suffix.slots.contains(&parameter) {
            suffix.slots.push(parameter);
        }
        let types = &mut suffix.types;
        other.extend_from_slice(&view.other);
        for operand in &view.operands {
            let ty = substitute_within(operand, &map);
            let mut add = |ty: &Type| {
                if !type_tests::closed(ty) {
                    return None;
                }
                if !types.contains(ty) {
                    types.push(ty.clone());
                }
                Some(())
            };
            if type_tests::closed(&ty) {
                add(&ty)?;
            } else {
                // A comparison with an enclosing binder can see every
                // entry of its known view, one at a time.
                let Type::Parameter { at, .. } = ty else {
                    return None;
                };
                let outer = condition.operations().find(|node| {
                    node.quantifier_name()
                        .is_some_and(|name| Location::new(node.view().at().file, name.span) == at)
                })?;
                let (view, name) = pack_view(outer.iteration_domain()?)?;
                if view.bare_name() != Some("types") {
                    return None;
                }
                let source = slot(declared_at(program, &name)?)?;
                let pack = packs
                    .iter()
                    .find(|p| p.parameter == source && p.forwarded_from.is_none())?;
                for ty in &pack.types {
                    add(ty)?;
                }
            }
        }
    }
    let mut choices = Vec::new();
    for suffix in &classes {
        let subsets = suffixes(&suffix.types, typer.stated_widths(suffix.source))?;
        choices.push((suffix.slots.as_slice(), subsets));
    }
    let selections = combinations(&choices);
    if selections.len() > crate::INSTANCES {
        return None;
    }
    let selections = selections
        .into_iter()
        .map(|selection| {
            let mut views = Vec::new();
            for (slots, types) in selection {
                for &slot in slots {
                    let entries = types.iter().copied().cloned().collect();
                    views.push(hir::TypePackArgument::positional(slot, entries));
                }
            }
            views
        })
        .collect();
    Some(Trials { other, selections })
}

/// GEN-10a, GEN-17: each distinct type needs a separate suffix entry.
/// Any nonempty selection can reach the minimum by repeating a type.
/// Keep the empty selection only if the suffix itself may be empty.
fn suffixes(types: &[Type], (minimum, maximum): (u64, Option<u64>)) -> Option<Vec<Vec<&Type>>> {
    if maximum.is_some_and(|limit| limit < minimum) {
        return Some(Vec::new());
    }
    let mut subsets = vec![Vec::new()];
    for ty in types {
        // Extend only subsets from before this type, at most once each.
        for index in 0..subsets.len() {
            if maximum.is_some_and(|limit| subsets[index].len() as u64 >= limit) {
                continue;
            }
            let mut extended = subsets[index].clone();
            extended.push(ty);
            subsets.push(extended);
            if subsets.len() > crate::INSTANCES + usize::from(minimum > 0) {
                return None;
            }
        }
    }
    if minimum > 0 {
        subsets.remove(0);
    }
    Some(subsets)
}
