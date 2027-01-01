//! How a braced operand obtains a known struct schema under TYPE-5,
//! independently of the list/set choice of a nested bracket (EXPR-9).

use crate::values::call_terms::{CallKeys, Place, Wanted};
use crate::values::operands::SourceOperands;
use std::collections::HashMap;

use super::Written;
use crate::body::Term;
use crate::body::terms::{Aggregate, CollectionMode, Operand};
use crate::body::walk;

use super::Typer;
use super::candidates::{Given, GivenOperands, bound};

use super::fit::{not_null, open, whole};
use crate::declared::substitute_within;
use crate::hir::{Expr, ExprKind, Node};

use crate::program::{OperatorRef, Role};
use crate::types::{Detail, NamedKind, Type};

/// A brace literal's reading with nothing expected of it, for a candidate
/// whose place stays generic ([`Typer::candidate_brace_schema`]).
pub(super) enum AsWritten {
    /// Not made, and no candidate has asked for it.
    Unasked,
    /// A candidate needs it: the caller makes it where the literal is written
    /// and asks for the schema again.
    Asked,
    /// Made. Boxed, as it is far larger than the other two.
    Read(Box<Given>),
}

impl Typer<'_> {
    /// EXPR-19, TYPE-5: both spellings take a schema only when the other
    /// arguments determine a common parameter type across viable candidates.
    ///
    /// A candidate whose place stays generic gives no schema. Where it takes
    /// the literal as written, as `set<T>` takes `{,}`, the literal is left
    /// to selection, which reads it for each candidate (EXPR-9). `written`
    /// is that reading; where a candidate needs it and it is not made, this
    /// says so there and gives no schema.
    ///
    /// The effects of reading `given` must stand: a value names the locals
    /// of its own blocks, and its category is theirs (FN-3).
    pub(super) fn candidate_brace_schema(
        &mut self,
        operator: OperatorRef,
        given: &mut [Given],
        target: usize,
        result: Option<&Type>,
        written: &mut AsWritten,
    ) -> Option<Type> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        let settled = |argument: &Given| whole(argument.ty()) && !open(argument.ty());
        let mut known = false;
        for (at, argument) in given.iter().enumerate() {
            if at == target || argument.key.public_parameter(public).is_none() {
                continue;
            }
            if settled(argument) {
                known = true;
            } else if !argument.by_place {
                return None;
            }
        }
        if !known {
            return None;
        }
        let mut common = None;
        let wanted = Wanted {
            named_spread: None,
            said: None,
            place: result,
            among: None,
            explicit_result: false,
            lifted: None,
            callback: None,
        };
        for candidate_info @ (module, index, candidate) in self.value_candidates(operator) {
            let Some(places) = bound(candidate, public, given.iter(), None) else {
                continue;
            };
            let Some(needed) = places[target].parameter() else {
                continue;
            };
            let declaration = &self.env.program.modules[module].declarations[index];
            let value_candidate = declaration.kind.role() == Some(Role::Value);
            // GEN-2b: infer from known arguments in declaration order.
            let mut evidence: Vec<_> = given
                .iter()
                .zip(&places)
                .enumerate()
                .filter_map(|(at, (argument, place))| match place {
                    Place::Parameter(slot) if at != target && settled(argument) => {
                        let held = self.held_candidate_input(argument, value_candidate);
                        Some((*slot, argument, held))
                    }
                    _ => None,
                })
                .collect();
            evidence.sort_by_key(|(slot, ..)| *slot);
            let mut found = vec![None; candidate.generics.len()];
            for (slot, argument, held) in &evidence {
                let pattern = &candidate.parameters[*slot].ty;
                let actual = held.as_ref().unwrap_or(argument.ty());
                super::unification::infer(pattern, actual, &candidate.generics, &mut found);
            }
            let bindings: Vec<_> = candidate
                .generics
                .iter()
                .zip(&found)
                .filter_map(|(slot, value)| Some((slot.at, value.as_ref()?)))
                .collect();
            let in_place =
                |slot: usize| substitute_within(&candidate.parameters[slot].ty, &bindings);
            if evidence.iter().any(|(slot, argument, held)| {
                let actual = held.as_ref().unwrap_or(argument.ty());
                !argument.by_place && !self.admits(&in_place(*slot), actual)
            }) {
                continue;
            }
            let ty = in_place(needed);
            // EXPR-9, TYPE-5: reject incompatible brackets before a concrete
            // place can compete or a generic one can spend a read (EXPR-5).
            if !super::candidates::form_admits(given[target].node.as_ref()?, &ty) {
                continue;
            }
            let missing: Vec<_> = candidate
                .generics
                .iter()
                .zip(&found)
                .filter_map(|(slot, v)| v.is_none().then_some(slot.at))
                .collect();
            if !whole(&ty) || open(&ty) {
                return None;
            }
            let generic = super::inference::mentions(&ty, &missing);
            let unread = if generic {
                let AsWritten::Read(literal) = written else {
                    *written = AsWritten::Asked;
                    return None;
                };
                Some(std::mem::replace(&mut given[target], (**literal).clone()))
            } else {
                // Test the shape without reading any field names. The ordinary
                // matcher excludes unmet requirements and missing options.
                given[target].value.ty = ty.clone();
                None
            };
            let mark = self.mark();
            let (admitted, _) = self.admitted(operator, &[candidate_info], given, &wanted, None);
            self.take_back(mark, false);
            if let Some(unread) = unread {
                given[target] = unread;
            }
            if admitted.is_empty() {
                continue;
            }
            if generic {
                return None;
            }
            if common.as_ref().is_some_and(|old| old != &ty) {
                return None;
            }
            common = Some(ty);
        }
        common
    }
}

/// TYPE-5 and EXPR-9: a brace literal can take its type from the operand
/// position, including inside a sequence, tuple, or branch value.
pub(super) fn contains_braced_literal(node: Written<'_>) -> bool {
    contains_collection(node, |part| part.aggregate() == Some(Aggregate::Braces))
}

/// EXPR-9: true if `node` writes a sequence that may take its collection
/// from an enclosing context.
pub(super) fn contains_sequence(node: Written<'_>) -> bool {
    contains_collection(node, |part| part.aggregate() == Some(Aggregate::Sequence))
}

/// TYPE-5: only a known schema can turn the names in `{field: value}`
/// into struct fields. A candidate may refine collection elements, but
/// cannot change whether an enclosed keyed literal was a construction.
pub(super) fn keeps_struct_fields(node: Written<'_>, public: &Expr, candidate: &Expr) -> bool {
    let mut schemas: HashMap<_, _> = walk::written(node.body(), [node.used])
        .into_iter()
        .filter_map(|part| node.body().use_at(part.site))
        .map(|part| node.to(part))
        .filter(|part| part.keyed())
        .map(|part| (part.span(), None))
        .collect();
    if schemas.is_empty() {
        return true;
    }
    public.walk_nodes(&mut |node| {
        if let Node::Expression(read) = node
            && matches!(read.kind, ExprKind::Construct { .. })
            && let Some(slot) = schemas.get_mut(&read.at.span)
        {
            *slot = Some(&read.ty);
        }
    });
    let mut matches = true;
    candidate.walk(&mut |read| {
        if matches!(read.kind, ExprKind::Construct { .. })
            && let Some(schema) = schemas.remove(&read.at.span)
        {
            matches &= schema.is_some_and(|known| crate::declared::agree(known, &read.ty));
        }
    });
    matches && schemas.values().all(Option::is_none)
}

/// A bracket literal in a contextual position does not determine its own
/// collection type independently of candidate matching (EXPR-9).
fn contains_bracket_literal(node: Written<'_>) -> bool {
    contains_collection(node, |part| part.aggregate() == Some(Aggregate::Sequence))
}

/// Sibling evidence for TYPE-5. A shared bracket acquires its outer kind
/// from a declared parameter, or can still be a list or a set under GEN-5.
pub(super) fn bracket_evidence(node: Written<'_>, pattern: &Type, actual: &Type) -> Option<Type> {
    if !contains_bracket_literal(node) {
        return Some(actual.clone());
    }
    let node = node.ungrouped();
    match (
        node.aggregate(),
        not_null(Some(pattern))?,
        not_null(Some(actual))?,
    ) {
        (
            Some(Aggregate::Sequence | Aggregate::Braces),
            pattern @ (Type::List { element, .. } | Type::Set(element)),
            Type::List {
                element: actual, ..
            }
            | Type::Set(actual),
        ) => {
            if node.keyed()
                || node.aggregate() == Some(Aggregate::Braces) && !matches!(pattern, Type::Set(_))
            {
                return None;
            }
            let read = common_evidence(node.entries(), element, actual)?;
            match pattern {
                Type::Set(_) => Some(Type::Set(Box::new(read))),
                Type::List { size, .. } => Some(Type::List {
                    element: Box::new(read),
                    size: size.clone(),
                }),
                _ => unreachable!(),
            }
        }
        (
            Some(Aggregate::Sequence | Aggregate::Braces),
            Type::Dict { key, value },
            Type::Dict {
                key: actual_key,
                value: actual_value,
            },
        ) => {
            if node.aggregate() == Some(Aggregate::Braces) && !node.keyed() {
                return None;
            }
            let column = |which| {
                node.entries()
                    .filter_map(move |pair| pair.entries().nth(which))
            };
            let k = common_evidence(column(0), key, actual_key)?;
            let v = common_evidence(column(1), value, actual_value)?;
            Some(Type::Dict {
                key: Box::new(k),
                value: Box::new(v),
            })
        }
        (Some(Aggregate::Product), Type::Tuple(written), Type::Tuple(elements))
            if written.len() == elements.len() =>
        {
            Some(Type::Tuple(
                node.entries()
                    .zip(written)
                    .zip(elements)
                    .map(|((entry, pattern), actual)| bracket_evidence(entry, pattern, actual))
                    .collect::<Option<_>>()?,
            ))
        }
        _ => None,
    }
}

/// All occurrences of a shared element or column must give the same reading.
fn common_evidence<'a>(
    entries: impl Iterator<Item = Written<'a>>,
    pattern: &Type,
    actual: &Type,
) -> Option<Type> {
    let mut entries = entries.map(|entry| bracket_evidence(entry, pattern, actual));
    let first = entries.next().unwrap_or_else(|| Some(actual.clone()))?;
    entries
        .all(|entry| entry.as_ref() == Some(&first))
        .then_some(first)
}

/// TYPE-5: candidate evidence is only needed where a key could be a field.
/// A quoted dictionary key, for example, already has its own reading.
pub(super) fn contains_field_literal(node: Written<'_>) -> bool {
    contains_collection(node, field_literal)
}

fn field_literal(node: Written<'_>) -> bool {
    node.keyed()
        && node
            .entries()
            .filter_map(|entry| entry.operand(Operand::Key))
            .any(|key| key.retain().field_name().is_some())
}

/// TYPE-5, EXPR-9: follow the expected type to the actual field literal.
/// A set of structs gives no schema to the keys of a dictionary.
pub(super) fn supplies_field_schema(node: Written<'_>, ty: &Type) -> bool {
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    match (node.aggregate(), ty) {
        (
            Some(Aggregate::Braces),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            },
        ) => field_literal(node),
        (Some(Aggregate::Product), Type::Tuple(types)) => node
            .entries()
            .zip(types)
            .any(|(entry, ty)| supplies_field_schema(entry, ty)),
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => {
            node.entries().filter(|entry| entry.pair()).any(|pair| {
                pair.entries()
                    .zip([key.as_ref(), value.as_ref()])
                    .any(|(part, ty)| supplies_field_schema(part, ty))
            })
        }
        (Some(Aggregate::Sequence), Type::List { element, .. })
        | (Some(Aggregate::Sequence | Aggregate::Braces), Type::Set(element))
            if !node.keyed() =>
        {
            node.entries()
                .any(|entry| supplies_field_schema(entry, element))
        }
        (None, _) => {
            let mut found = false;
            contextual_parts(node, ty, |part, expected| {
                found |= supplies_field_schema(part, expected);
            });
            found
        }
        _ => false,
    }
}

/// TYPE-5: whether `ty` gives every `{field: value}` in `node` its whole struct.
/// What stands beside them can still be open.
pub(super) fn settles_field_schemas(node: Written<'_>, ty: &Type) -> bool {
    if !contains_field_literal(node) {
        return true;
    }
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    match (node.aggregate(), ty) {
        (
            Some(Aggregate::Braces),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            },
        ) => field_literal(node) && whole(ty),
        (Some(Aggregate::Product), Type::Tuple(types)) => {
            node.entries().count() == types.len()
                && node
                    .entries()
                    .zip(types)
                    .all(|(entry, ty)| settles_field_schemas(entry, ty))
        }
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => {
            node.entries().all(|pair| {
                pair.entries()
                    .zip([key.as_ref(), value.as_ref()])
                    .all(|(part, ty)| settles_field_schemas(part, ty))
            })
        }
        (Some(Aggregate::Sequence), Type::List { element, .. })
        | (Some(Aggregate::Sequence | Aggregate::Braces), Type::Set(element))
            if !node.keyed() =>
        {
            node.entries()
                .all(|entry| settles_field_schemas(entry, element))
        }
        (None, _) => {
            let (mut met, mut settled) = (false, true);
            contextual_parts(node, ty, |part, expected| {
                met = true;
                settled &= settles_field_schemas(part, expected);
            });
            met && settled
        }
        _ => false,
    }
}

/// ERR-2, CTRL-10, EXPR-17: pass the expected type to a tag's payload,
/// a branch or block tail, or the element produced by a comprehension.
pub(super) fn contextual_parts<'a>(
    node: Written<'a>,
    ty: &Type,
    mut visit: impl FnMut(Written<'a>, &Type),
) {
    if let Type::Result { value, error } = ty
        && let Some((success, payload)) = node.tagged_payload()
    {
        visit(payload, super::forms::tagged_side(success, value, error).0);
    }
    let expected = if let Term::Iterate {
        collect: CollectionMode::List,
        ..
    } = node.term()
    {
        let Type::List { element, .. } = ty else {
            return;
        };
        element.as_ref()
    } else {
        ty
    };
    for part in node.contextual_values() {
        visit(part, expected);
    }
}

fn contains_collection(node: Written<'_>, sought: fn(Written<'_>) -> bool) -> bool {
    let node = node.ungrouped();
    if node.aggregate().is_some() {
        return sought(node) || node.entries().any(|part| contains_collection(part, sought));
    }
    node.tagged_payload()
        .is_some_and(|(_, payload)| contains_collection(payload, sought))
        || node
            .contextual_values()
            .any(|value| contains_collection(value, sought))
}
