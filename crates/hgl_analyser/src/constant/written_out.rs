//! Values written out in a constant: an enum's constructed member, a list,
//! a tuple, a set and a dictionary (part of the constant reader, layer 5).
//!
//! The reader, [`value`], finds which form an expression is and calls the
//! function here for it. Each reads the parts through the reader again, with
//! the type that the place expects of a part (EXPR-5), and gives one constant
//! of them (TYPE-7, EXPR-9, FN-8).

use super::{
    At, Fault, Keyed, Open, Scope, Typed, Written, bound, differ, enum_of, enum_type, fit,
    member_of, members, names_enum, operand, partly_unknown, placed_value, unknown, value,
    written_inputs,
};
use crate::body::terms::{Head, Input, Operand};
use crate::body::{Term, WrittenForm, walk};
use crate::program::{Binding, LocalKind};
use crate::types::{ConstantValue, EntryOrigin, Scalar, Type};
use hgl_diagnostics::Location;
use std::collections::BTreeMap;

/// `Mode(1)`, `Mode("slow")`. TYPE-7: "A call of the enum's name
/// constructs a member. It takes one argument, by position, that is an
/// `i64` or a `str` ... `Side(1)` is the member whose number is 1, and
/// `Side("buy")` the member of that exact name. Construction is
/// checked: a constant that is no member's number or name rejects." A
/// call of anything else is no constant.
pub(super) fn constructed_member(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let Term::Apply {
        head: Head::Callable(callee),
        inputs,
    } = at.term()
    else {
        return Err(Fault::Reported);
    };
    let callee = at.to(*callee);
    if callee.missing() {
        return Err(Fault::Reported);
    }
    // A name nothing binds has been reported, or is left for the
    // prelude (UNIT-11).
    if callee.form() == WrittenForm::Name && bound(callee, scope).is_none() {
        return Err(Fault::Reported);
    }
    let Some(of) = names_enum(callee, scope) else {
        return Err(Fault::NotConstant);
    };
    let ty = enum_type(scope.program, of);
    // The written arguments: each an `Arg` of the call's list.
    let arguments: Vec<&Input> = inputs
        .iter()
        .filter(|input| at.body.origin(input.at).form == WrittenForm::Arg)
        .collect();
    // One argument with no name: anything else is reported where the
    // construction is typed.
    let ([argument], false) = (
        arguments.as_slice(),
        arguments.iter().any(|argument| {
            at.body
                .origin(argument.at)
                .tokens
                .iter()
                .any(|(_, token)| token.is_colon())
        }),
    ) else {
        return Err(Fault::Reported);
    };
    let given = at.to(argument.value);
    if given.missing() {
        return Err(Fault::Reported);
    }
    let given = value(given, None, scope)?;
    // TYPE-7, ERR-12: a nullable number or name constructs the same
    // member as its payload. A known null fails the read.
    let input = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::Str));
    if let Some(known) = &given.ty
        && !unknown(known)
        && !input(known)
    {
        if !matches!(known, Type::Nullable(payload) if input(payload)) {
            return Ok(Typed::unevaluated(Some(ty)));
        }
        if matches!(given.value, ConstantValue::Null) {
            return Ok(Typed {
                failed: true,
                ..Typed::unevaluated(Some(ty))
            });
        }
    }
    let given = given.value;
    let Some(members) = members(scope.program, of) else {
        return Ok(Typed::unevaluated(Some(ty)));
    };
    let member = match given {
        // A member whose number is not known says nothing sure of which
        // numbers the enum has.
        ConstantValue::Int(number) if members.iter().all(|member| member.value.is_some()) => {
            members
                .iter()
                .find(|member| member.value == Some(number))
                .ok_or_else(|| Fault::NoMember(format!("numbered {number}"), None))?
        }
        ConstantValue::Str(name) => members
            .iter()
            .find(|member| member.name == name)
            .ok_or_else(|| Fault::NoMember(format!("named `{name}`"), Some(name.clone())))?,
        // Of a generic value parameter: which member is known once it
        // is given a value.
        given @ (ConstantValue::Parameter { .. }
        | ConstantValue::Unary(..)
        | ConstantValue::Binary(..)
        | ConstantValue::Choice(..)
        | ConstantValue::Field(..)
        | ConstantValue::Entry(..)
        | ConstantValue::Constructed { .. }) => {
            return Ok(Typed::of(
                ConstantValue::Constructed {
                    of: enum_of(scope.program, of),
                    members: members
                        .iter()
                        .map(|member| (member.name.clone(), member.value))
                        .collect(),
                    from: Box::new(given),
                },
                Some(ty),
            ));
        }
        ConstantValue::Int(_)
        | ConstantValue::Named { .. }
        | ConstantValue::Unevaluated
        | ConstantValue::Unknown => return Ok(Typed::unevaluated(Some(ty))),
        // Of another type: reported where the construction is typed.
        _ => return Err(Fault::Reported),
    };
    Ok(Typed::of(
        member_of(enum_of(scope.program, of), &member.name),
        Some(ty),
    ))
}

/// EXPR-9: the first entry that supplies a type fixes the element type,
/// with numeric widening and the nullable form for a literal null.
pub(crate) fn sequence_element(known: &[&Type], has_null: bool) -> Option<Type> {
    let first = *known.first()?;
    let numbers = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64));
    let ty = if known.iter().all(|ty| numbers(ty))
        && known.iter().any(|ty| **ty == Type::Scalar(Scalar::F64))
    {
        Type::Scalar(Scalar::F64)
    } else {
        first.clone()
    };
    Some(if has_null && !matches!(ty, Type::Nullable(_)) {
        Type::Nullable(Box::new(ty))
    } else {
        ty
    })
}

/// `[a, b]`: a list of constants, or a string set in a place for one.
pub(super) fn sequence(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    if let Some(met) = &scope.constants.brackets
        && let Some(ty @ (Type::Set(_) | Type::Dict { .. })) = expected
        && scope.constants.following.borrow().is_empty()
    {
        met.borrow_mut().push((at.owner, at.used, ty.clone()));
    }
    // #4064: a declaration's own brackets, and not those of a constant it
    // names, are held for a dictionary as they read.
    let held = matches!(expected, Some(Type::Dict { .. }))
        && scope.constants.defer_type_queries
        && scope.constants.following.borrow().is_empty();
    let element = match expected {
        Some(Type::List { element, .. }) => Some(&**element),
        Some(ty @ Type::Set(element)) if **element == Type::Scalar(Scalar::Str) => {
            return string_set(at, ty, scope);
        }
        // Other sets and dictionaries are not worked out in brackets.
        Some(Type::Set(_) | Type::Dict { .. }) if !held => return Ok(Typed::unevaluated(None)),
        _ => None,
    };
    let mut values = Vec::new();
    let mut parts = Vec::new();
    let mut failed = false;
    let mut needs_offset = false;
    let mut mistyped = false;
    for entry in written_inputs(at) {
        let read = placed_value(at.to(entry.value), element, scope)?;
        failed |= read.failed;
        needs_offset |= read.needs_offset;
        mistyped |= read.mistyped
            || parts
                .first()
                .is_some_and(|first: &Typed| differ(&first.ty, &read.ty));
        values.push(match element {
            Some(element) => fit(read, Some(element), scope.program)?,
            None => {
                let value = read.value.clone();
                parts.push(read);
                value
            }
        });
    }
    // EXPR-9, TYPE-8: infer before recording a whole list as an any.
    // Keep the original parts for a later contextual fit (EXPR-5).
    let element = element.cloned().or_else(|| {
        let mut known = Vec::new();
        let mut has_null = false;
        for part in &parts {
            match part.ty() {
                // EXPR-9: [] needs a sibling's type. Do not let its
                // provisional list<Unknown> determine the outer box.
                Some(ty) if partly_unknown(ty) => continue,
                Some(ty) => known.push(ty),
                None if matches!(part.value, ConstantValue::Null) => has_null = true,
                None => return None,
            }
        }
        let inferred = sequence_element(&known, has_null)?;
        if known.len() == parts.len() && known.iter().all(|ty| **ty == inferred) {
            return Some(inferred);
        }
        values = parts
            .iter()
            .cloned()
            .map(|part| fit(part, Some(&inferred), scope.program))
            .collect::<Result<_, _>>()
            .ok()?;
        Some(inferred)
    });
    Ok(Typed {
        parts,
        needs_offset,
        failed,
        open: if held { Open::Brackets } else { Open::No },
        mistyped,
        ..Typed::of(
            ConstantValue::List(values),
            Some(Type::List {
                element: Box::new(element.unwrap_or(Type::Unknown)),
                size: None,
            }),
        )
    })
}

/// EXPR-9, UNIT-13: following a call gives an ordinary parameter or
/// local a value, but does not make a read of it a written constant.
fn reads_local(at: At, scope: &Scope) -> bool {
    scope.constants.followed.is_some()
        && walk::references(at.body, at.used).any(|used| {
            matches!(
                scope.program.binding_of(at.owner, used),
                Some(Binding::Local {
                    kind: LocalKind::Parameter | LocalKind::Let | LocalKind::Var,
                    ..
                })
            )
        })
}

/// EXPR-9: the set `{1, 2}` or the dictionary `{"a": 1}`, as `kind` says,
/// with each entry read as a value of what `expected` says of it. Every
/// entry is read: what is wrong with the first that is not right is the
/// fault.
pub(super) fn braced(
    at: At,
    kind: Keyed,
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    // A place of another type says nothing of the entries: `fit` rejects.
    let expected = expected.filter(|ty| matches!(ty, Type::Set(_) | Type::Dict { .. }));
    let sides = match expected {
        Some(Type::Set(element)) => [Some(&**element), None],
        Some(Type::Dict { key, value }) => [Some(&**key), Some(&**value)],
        _ => [None, None],
    };
    let mut written = Written::default();
    let mut fault = None;
    let mut entries = Vec::new();
    let mut mistyped = false;
    let mut needs_offset = false;
    let mut firsts = [None, None];
    for entry in written_inputs(at) {
        let entry = at.to(entry.value);
        let used = match kind {
            Keyed::Member => vec![entry.used],
            Keyed::Key => [Operand::Key, Operand::Value]
                .into_iter()
                .filter_map(|side| Some(operand(entry, side)?.value))
                .collect(),
        };
        let mut read = Vec::new();
        for (index, (used, expected)) in used.into_iter().zip(sides).enumerate() {
            let side = value(at.to(used), expected, scope).and_then(|side| {
                needs_offset |= side.needs_offset;
                mistyped |= side.mistyped || differ(&firsts[index], &side.ty);
                firsts[index].get_or_insert_with(|| side.ty.clone().unwrap_or(Type::Unknown));
                // With no type expected, the entry is given one later. That
                // may be a box, which tells two of different types apart.
                let Some(expected) = expected else {
                    return Ok((side.ty().and_then(Type::identity), side));
                };
                // TYPE-8: the fitted constant carries its own box tag.
                let failed = side.failed;
                let mut value = fit(side, Some(expected), scope.program)?;
                if holds_brackets(&value, expected) {
                    value = ConstantValue::Unevaluated;
                }
                let side = Typed {
                    failed,
                    ..Typed::of(value, Some(expected.clone()))
                };
                Ok((None, side))
            });
            match side {
                Ok((contained, side)) => {
                    let span = at.body.origin(at.to(used).own().used.at).span;
                    let again = Location::new(scope.file, span);
                    let local = index == 0 && reads_local(at.to(used), scope);
                    if index == 0
                        && !local
                        && let Some(first) = written.repeats(contained, &side.value, again)
                    {
                        fault.get_or_insert(Fault::Duplicate { kind, first, again });
                    }
                    read.push(Typed {
                        place: Some(EntryOrigin { at: again, local }),
                        ..side
                    });
                }
                Err(why) => {
                    fault.get_or_insert(why);
                }
            }
        }
        entries.push(read);
    }
    if let Some(fault) = fault {
        return Err(fault);
    }
    let failed = entries.iter().flatten().any(|side| side.failed);
    // The one type of the entries on one side, where they have one.
    let common = |side: usize| {
        let mut types = entries.iter().map(|entry| entry.get(side)?.ty.clone());
        let first = types.next()??;
        types.all(|ty| ty.as_ref() == Some(&first)).then_some(first)
    };
    let of = |side: usize| Box::new(common(side).unwrap_or(Type::Unknown));
    let ty = expected.cloned().unwrap_or_else(|| match kind {
        Keyed::Member => Type::Set(of(0)),
        Keyed::Key => Type::Dict {
            key: of(0),
            value: of(1),
        },
    });
    let parts: Vec<Typed> = match kind {
        Keyed::Member => entries.into_iter().flatten().collect(),
        Keyed::Key => entries.into_iter().map(pair).collect(),
    };
    let values = parts.iter().map(|part| part.value.clone()).collect();
    let places = parts.iter().filter_map(|part| part.place).collect();
    // EXPR-9, TYPE-8: Written checked the source types as well as the
    // values. Until fitting, two distinct typed nulls both read as Null.
    // Recheck in refitted once the destination type is known.
    let value = kind.collection(values, places, sides[0]);
    Ok(Typed {
        needs_offset,
        parts: if expected.is_none() {
            parts
        } else {
            Vec::new()
        },
        failed,
        mistyped,
        ..Typed::of(value, Some(ty))
    })
}

/// True where `value`, read for a place of type `of`, holds brackets for a
/// dictionary as they read ([`Open::Brackets`]). They are no dictionary, so
/// braces that hold them are not worked out (#4064).
fn holds_brackets(value: &ConstantValue, of: &Type) -> bool {
    match (value, of) {
        (_, Type::Nullable(inner)) => holds_brackets(value, inner),
        (ConstantValue::List(_), Type::Dict { .. }) => true,
        (ConstantValue::List(values), Type::List { element, .. }) => {
            values.iter().any(|value| holds_brackets(value, element))
        }
        (ConstantValue::Tuple(values), Type::Tuple(elements)) => {
            (values.iter().zip(elements)).any(|(value, element)| holds_brackets(value, element))
        }
        _ => false,
    }
}

/// The key and the value of a dictionary's entry, as the tuple a
/// [`ConstantValue::Dict`] holds it as.
fn pair(sides: Vec<Typed>) -> Typed {
    let types = sides.iter();
    let types = types.map(|side| side.ty.clone().unwrap_or(Type::Unknown));
    let ty = Type::Tuple(types.collect());
    let value = ConstantValue::Tuple(sides.iter().map(|side| side.value.clone()).collect());
    Typed {
        place: sides.first().and_then(|key| key.place),
        parts: sides,
        ..Typed::of(value, Some(ty))
    }
}

/// True where the braces `at` may name the fields of a struct,
/// `{width: 3}` (TYPE-5): a key is a plain name.
pub(super) fn names_fields(at: At) -> bool {
    written_inputs(at).into_iter().any(|entry| {
        operand(at.to(entry.value), Operand::Key)
            .is_none_or(|key| walk::name(at.body, key.value).is_some())
    })
}

/// FN-8: a written `set<str>` gives the names its members hold. EXPR-9
/// rejects repeated constants even where another member is not worked
/// out. Keep the source location for a repeated member and store only
/// the string values for a complete set (UNIT-13).
fn string_set(at: At, ty: &Type, scope: &Scope) -> Result<Typed, Fault> {
    let element = Type::Scalar(Scalar::Str);
    let mut names = BTreeMap::new();
    let mut fault = None;
    let mut known = true;
    let mut failed = false;
    for entry in written_inputs(at) {
        let entry = at.to(entry.value);
        if entry.form() == WrittenForm::SequencePair {
            return Ok(Typed::unevaluated(None));
        }
        let read = value(entry, Some(&element), scope).and_then(|read| {
            failed |= read.failed;
            fit(read, Some(&element), scope.program)
        });
        match read {
            Ok(ConstantValue::Str(name)) => {
                let again = Location::new(scope.file, at.body.origin(entry.used.at).span);
                if let Some(first) = names.insert(name, again) {
                    return Err(Fault::Duplicate {
                        kind: Keyed::Member,
                        first,
                        again,
                    });
                }
            }
            Ok(_) => known = false,
            Err(why) => {
                fault.get_or_insert(why);
            }
        }
    }
    if let Some(fault) = fault {
        return Err(fault);
    }
    let value = if known {
        ConstantValue::StringSet(names.into_keys().collect())
    } else {
        ConstantValue::Unevaluated
    };
    Ok(Typed {
        failed,
        ..Typed::of(value, Some(ty.clone()))
    })
}

/// `(a, b)`: a tuple of constants.
pub(super) fn tuple(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let entries: Vec<At> = written_inputs(at)
        .into_iter()
        .map(|input| at.to(input.value))
        .collect();
    let elements = match expected {
        Some(Type::Tuple(elements)) if elements.len() == entries.len() => Some(elements),
        _ => None,
    };
    let mut values = Vec::new();
    let mut types = Vec::new();
    let mut parts = Vec::new();
    let mut failed = false;
    let mut needs_offset = false;
    let mut mistyped = false;
    for (index, entry) in entries.iter().enumerate() {
        let element = elements.map(|elements| &elements[index]);
        let read = placed_value(*entry, element, scope)?;
        failed |= read.failed;
        needs_offset |= read.needs_offset;
        mistyped |= read.mistyped;
        types.push(read.ty.clone());
        if element.is_none() {
            parts.push(read.clone());
        }
        values.push(fit(read, element, scope.program)?);
    }
    // A tuple is one of its length whatever its elements' types.
    let ty = match elements {
        Some(elements) => Type::Tuple(elements.clone()),
        None => Type::Tuple(
            types
                .into_iter()
                .map(|ty| ty.unwrap_or(Type::Unknown))
                .collect(),
        ),
    };
    Ok(Typed {
        parts,
        needs_offset,
        failed,
        mistyped,
        ..Typed::of(ConstantValue::Tuple(values), Some(ty))
    })
}
