//! Whether two types, or two constants, are one (layer 8).
//!
//! ```text
//! two types + what the place knows of them --[same]--> Yes, No or Open
//! ```
//!
//! The same question is asked in a `requires` (GEN-3), of two candidates and
//! of two uses of one parameter. It has three answers, as some of it can wait
//! for an instance: `U` beside `i64` is neither one type nor two.
//!
//! [`same`] is written over two walks that the other comparisons share:
//! [`types_meet_with`], which knows the forms that an instance can change,
//! tells `No`, and [`agree_as`] tells `Yes`. A type held as a value has its
//! identity for what it is ([`descriptors`]), which leaves out the names of a
//! function's inputs and keeps the style of a trace. This file adds that, and
//! what the place knows of the parameters ([`settles`]).
//!
//! Nothing asks here yet: each comparison moves to it in a change of its own
//! (#5617).
#![cfg_attr(
    not(test),
    allow(dead_code, reason = "the callers move here one by one (#5617)")
)]

use std::cell::RefCell;
use std::collections::HashMap;

use hgl_diagnostics::Location;

use crate::declared::types_meet_with;
use crate::substitution::{
    Agreement, EqualConstants, TypePart, agree_as, change_held_types, change_types, for_each_part,
    known_apart,
};
use crate::type_facts::contains_part;
use crate::types::{
    Argument, Constant, ConstantValue, EntryOrigin, FunctionParameter, FunctionType, NamedKind,
    Type,
};

/// The answer of [`same`] and [`same_constant`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Same {
    /// They are one in every instance.
    Yes,
    /// They are one in no instance.
    No,
    /// Neither is shown: an instance has to decide, or a part is not known
    /// (ERR-9). It does not promise an instance that makes them one. Each part
    /// is judged by itself, so what a parameter or a pack is in one place is
    /// not held against another: `tuple<T, T>` beside `tuple<i64, f64>`.
    Open,
}

/// What the place that compares knows of the parameters in the two sides.
/// The default knows nothing: each is one type or value, and may be any.
#[derive(Clone, Copy, Default)]
pub(crate) struct Facts<'a> {
    /// The parameters that stand for a type or a value of their own, which is
    /// no other one and no known one (GEN-6d, NATIVE-2).
    pub(crate) fixed: &'a [Location],
    /// The parameters that are type packs (GEN-10). A type holds the bare name
    /// of one, `...Ts`, as it holds a type parameter, so only the place knows.
    pub(crate) packs: &'a [Location],
    /// The constants that a `requires` says are the same (GEN-7).
    pub(crate) equal: Option<&'a EqualConstants>,
}

/// GEN-3: whether `left` and `right` are one type.
pub(crate) fn same(left: &Type, right: &Type, facts: &Facts<'_>) -> Same {
    if let Some(equal) = facts.equal {
        let facts = Facts {
            equal: None,
            ..*facts
        };
        let settled = |ty: &Type| equal.settled(ty.clone()).ok();
        return match (settled(left), settled(right)) {
            (Some(left), Some(right)) => same(&left, &right, &facts),
            _ => unsettled(same(left, right, &facts)),
        };
    }
    if !may_meet(left, right, facts, Reading::Plain) {
        Same::No
    } else if known(left) && known(right) && written_alike(left, right, Reading::Plain) {
        // `agree_as` takes a part that is not known for any other (ERR-9).
        Same::Yes
    } else {
        Same::Open
    }
}

/// How two types are compared.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// As the types of two places. What a function calls its inputs and how it
    /// takes them counts. A trace's style does not (TST-7).
    Plain,
    /// As two constants, which [`Type::identity`] tells apart (TYPE-18, GEN-13).
    Held,
}

/// TYPE-18, GEN-13: whether two types held as values are one constant.
fn descriptors(left: &Type, right: &Type, facts: &Facts<'_>) -> Same {
    if !reflects(left)
        && !reflects(right)
        && let (Some(one), Some(other)) = (left.identity(), right.identity())
    {
        return if one == other { Same::Yes } else { Same::No };
    }
    if !may_meet(left, right, facts, Reading::Held) {
        Same::No
    } else if known(left) && known(right) && written_alike(left, right, Reading::Held) {
        Same::Yes
    } else {
        Same::Open
    }
}

/// GEN-3, UNIT-13: whether `left` and `right` are one constant.
pub(crate) fn same_constant(left: &Constant, right: &Constant, facts: &Facts<'_>) -> Same {
    if let Some(equal) = facts.equal {
        let facts = Facts {
            equal: None,
            ..*facts
        };
        return match (settled(equal, left), settled(equal, right)) {
            (Some(left), Some(right)) => same_constant(&left, &right, &facts),
            _ => unsettled(same_constant(left, right, &facts)),
        };
    }
    if let (ConstantValue::Type(left), ConstantValue::Type(right)) = (&left.value, &right.value) {
        return descriptors(left, right, facts);
    }
    if surely_same(&left.value, &right.value) {
        Same::Yes
    } else if constants_may_meet(left, right, facts) {
        Same::Open
    } else {
        Same::No
    }
}

/// Whether two constants are one in every instance.
fn surely_same(left: &ConstantValue, right: &ConstantValue) -> bool {
    known_value(left)
        && known_value(right)
        && left.same(right) == Some(true)
        && (!(value_reflects(left) || value_reflects(right))
            || with_packs(left).same(&with_packs(right)) == Some(true))
}

/// The answer for two sides of which one would weigh too much with the equal
/// constants in place, from that for the two as they are written. Two written
/// alike are one all the same, and any other answer can rest on a constant
/// that an equality replaces.
fn unsettled(written: Same) -> Same {
    match written {
        Same::Yes => Same::Yes,
        Same::No | Same::Open => Same::Open,
    }
}

/// `constant` with the simplest equal one in the place of each in it. `None`
/// where that would weigh too much.
fn settled(equal: &EqualConstants, constant: &Constant) -> Option<Constant> {
    let value = equal.settled_constant(constant.value.clone()).ok()?;
    Some(Constant {
        text: constant.text.clone(),
        value,
    })
}

/// Whether `types` holds of a type at any depth in `ty`, or `leaves` of a
/// constant there that has no parts. [`Type::any_part`] leaves out the types
/// that its constants hold and the configuration of a function type (FN-18),
/// which are compared here as the rest is.
fn holds(
    ty: &Type,
    types: &dyn Fn(&Type) -> bool,
    leaves: &dyn Fn(&ConstantValue) -> bool,
) -> bool {
    ty.any_part(
        &|part| types(part) || configuration_holds(part, types, leaves),
        &|constant| value_holds(&constant.value, types, leaves),
    )
}

/// [`holds`] of a constant.
fn value_holds(
    value: &ConstantValue,
    types: &dyn Fn(&Type) -> bool,
    leaves: &dyn Fn(&ConstantValue) -> bool,
) -> bool {
    contains_part(
        value,
        &|part| types(part) || configuration_holds(part, types, leaves),
        leaves,
    )
}

/// [`holds`] of the configuration inputs of `ty` itself.
fn configuration_holds(
    ty: &Type,
    types: &dyn Fn(&Type) -> bool,
    leaves: &dyn Fn(&ConstantValue) -> bool,
) -> bool {
    let Type::Function(function) = ty else {
        return false;
    };
    (function.parameters.iter())
        .filter(|input| input.declared().is_some_and(|input| input.configuration))
        .any(|input| holds(input.ty(), types, leaves))
}

/// ERR-9: whether every part of `ty` is known, if only by its name.
fn known(ty: &Type) -> bool {
    !holds(ty, &unknown, &unknown_leaf)
}

/// [`known`] of a constant, and of each type that it holds.
fn known_value(value: &ConstantValue) -> bool {
    !value_holds(value, &unknown, &unknown_leaf)
}

/// ERR-9: whether a constant with no parts is not known.
fn unknown_leaf(leaf: &ConstantValue) -> bool {
    matches!(leaf, ConstantValue::Unknown)
}

/// ERR-9: whether `ty` itself stands for a type that is not known.
fn unknown(ty: &Type) -> bool {
    matches!(ty, Type::Unknown | Type::Hole)
}

/// GEN-17: whether a function type in `ty` has a pack still to be given.
fn reflects(ty: &Type) -> bool {
    holds(ty, &has_pack, &|_| false)
}

/// [`reflects`] of a constant.
fn value_reflects(value: &ConstantValue) -> bool {
    value_holds(value, &has_pack, &|_| false)
}

/// GEN-17: whether `ty` itself is a function type with a pack still to be given.
fn has_pack(ty: &Type) -> bool {
    matches!(ty, Type::Function(function) if function.named_pack.is_some())
}

/// Gives `ty`, where it is a function type with a pack still to be given, one
/// more input, whose type names that pack and is no type of a program.
/// [`Type::identity`] leaves the packs out (GEN-17), so two types that it makes
/// one are one only where they are so with this too. The pack is then compared
/// where it stands, also in a set or a dictionary, which has no order (EXPR-9).
fn show_pack(ty: &mut Type) {
    if let Type::Function(function) = ty
        && let Some(pack) = &function.named_pack
    {
        let text = format!("{:?}", pack.at);
        let value = ConstantValue::Str(text.clone());
        let ty = Type::Named {
            widths: None,
            name: pack.name.clone(),
            module: usize::MAX,
            declaration: usize::MAX,
            arguments: vec![Argument::Constant(Constant { text, value })],
            kind: NamedKind::Struct,
        };
        let input = FunctionParameter::Fixed { name: None, ty };
        function.parameters.push(input);
    }
}

/// `value` with [`show_pack`] of each type in it. An expression keeps its form:
/// worked out with the packs shown, `P == Q` would be false, and an instance can
/// make it true (GEN-7).
fn with_packs(value: &ConstantValue) -> ConstantValue {
    let mut value = value.clone();
    change_held_types(&mut value, &mut show_pack);
    value
}

/// Whether two types are written alike in all that `reading` compares.
fn written_alike(left: &Type, right: &Type, reading: Reading) -> bool {
    if reflects(left) || reflects(right) {
        let (mut left, mut right) = (left.clone(), right.clone());
        change_types(&mut left, &mut show_pack);
        change_types(&mut right, &mut show_pack);
        return inputs_alike(&left, &right, reading);
    }
    inputs_alike(left, right, reading)
}

/// [`written_alike`] of two types whose packs show ([`show_pack`]).
fn inputs_alike(left: &Type, right: &Type, reading: Reading) -> bool {
    let alike = |left: &Type, right: &Type| match reading {
        Reading::Plain => agree_as(left, right, Agreement::Known),
        Reading::Held => left == right,
    };
    alike(left, right) || {
        let (mut left, mut right, mut place) = (left.clone(), right.clone(), None);
        keep_compared(&mut left, reading, &mut place);
        keep_compared(&mut right, reading, &mut place);
        alike(&left, &right)
    }
}

/// Takes out of `ty` what `reading` does not compare and `==` does. Each
/// declared input gets the one `place`, which is that of the first one met.
fn keep_compared(ty: &mut Type, reading: Reading, place: &mut Option<Location>) {
    match ty {
        Type::Function(function) => {
            for input in &mut function.parameters {
                if reading == Reading::Held && !is_open_pack(input) {
                    let ty = std::mem::replace(input.ty_mut(), Type::Hole);
                    *input = FunctionParameter::Fixed { name: None, ty };
                } else if let FunctionParameter::Declared(declared) = input {
                    declared.at = *place.get_or_insert(declared.at);
                }
            }
        }
        Type::Trace { style, .. } if reading == Reading::Plain => *style = None,
        // TYPE-11: "Omitted minimum equals maximum."
        Type::RollingWindow {
            maximum, minimum, ..
        } if minimum.as_ref() == Some(&*maximum) => *minimum = None,
        _ => {}
    }
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(inner) | TypePart::Key(inner) => keep_compared(inner, reading, place),
        TypePart::Constant(constant) => {
            if let ConstantValue::Type(held) = &mut constant.value {
                keep_compared(held, Reading::Held, place);
            }
        }
    });
}

/// GEN-10: whether `input` is a pack that can still take any number of places.
/// One of a type that is settled stays one input, of its shape.
fn is_open_pack(input: &FunctionParameter) -> bool {
    (input.declared())
        .is_some_and(|declared| declared.pack.is_some() && declared.ty.identity().is_none())
}

/// Whether nothing shows that `left` and `right` differ in every instance.
fn may_meet(left: &Type, right: &Type, facts: &Facts<'_>, reading: Reading) -> bool {
    types_meet_with(
        left,
        right,
        &|at| facts.packs.contains(&at),
        &|left, right| settles(left, right, facts, reading),
        &|left, right| constants_may_meet(left, right, facts),
    )
}

/// [`may_meet`] of two constants.
fn constants_may_meet(left: &Constant, right: &Constant, facts: &Facts<'_>) -> bool {
    values_may_meet(&left.value, &right.value, facts, &Pairs::default())
}

/// What [`values_may_meet`] has said of two values in the constants that it
/// compares, by where the two are in memory, the lower first. Each has its place
/// for as long as the comparison borrows the constants.
type Pairs = RefCell<HashMap<(*const ConstantValue, *const ConstantValue), bool>>;

/// Whether comparing this form can repeat work from both sides of a collection.
fn worth_keeping(value: &ConstantValue) -> bool {
    matches!(
        value,
        ConstantValue::Set(..) | ConstantValue::Dict(..) | ConstantValue::Type(_)
    )
}

/// [`constants_may_meet`] of their values. TYPE-18, GEN-13: a type in a
/// constant is compared as one by itself is, so a pack that an identity leaves
/// out (GEN-17) opens the place where it stands and no other.
///
/// The members of two collections are asked of from both sides, so what is said
/// of two unordered collections or types is kept in `pairs`: each level of
/// nested ones would double the work. Scalars and entry tuples are judged again
/// instead, so a large set or dictionary of distinct scalars retains no failed
/// pairings.
fn values_may_meet(
    left: &ConstantValue,
    right: &ConstantValue,
    facts: &Facts<'_>,
    pairs: &Pairs,
) -> bool {
    let meet = |left: &ConstantValue, right: &ConstantValue| {
        if !(worth_keeping(left) && worth_keeping(right)) {
            return values_may_meet(left, right, facts, pairs);
        }
        let (one, other) = (std::ptr::from_ref(left), std::ptr::from_ref(right));
        let pair = (one.min(other), one.max(other));
        if let Some(answer) = pairs.borrow().get(&pair).copied() {
            return answer;
        }
        let answer = values_may_meet(left, right, facts, pairs);
        pairs.borrow_mut().insert(pair, answer);
        answer
    };
    let types_meet = |left: &Type, right: &Type| descriptors(left, right, facts) != Same::No;
    match (left, right) {
        (ConstantValue::Type(left), ConstantValue::Type(right)) => types_meet(left, right),
        (ConstantValue::List(left), ConstantValue::List(right))
        | (ConstantValue::Tuple(left), ConstantValue::Tuple(right)) => {
            left.len() == right.len()
                && (left.iter().zip(right)).all(|(left, right)| meet(left, right))
        }
        (ConstantValue::Struct(ty, left), ConstantValue::Struct(other, right)) => {
            types_meet(ty, other)
                && left.len() == right.len()
                && (left.iter().zip(right))
                    .all(|((name, left), (other, right))| name == other && meet(left, right))
        }
        (ConstantValue::Set(ones, at), ConstantValue::Set(others, other_at))
        | (ConstantValue::Dict(ones, at), ConstantValue::Dict(others, other_at)) => {
            // EXPR-9: members written in a body can still come to one. In any
            // other collection that leaves no value, so it keeps its length.
            let keeps_length = |at: &[EntryOrigin]| !at.iter().any(|origin| origin.local);
            let entries = matches!(left, ConstantValue::Dict(..));
            (!keeps_length(at) || ones.len() <= others.len())
                && (!keeps_length(other_at) || others.len() <= ones.len())
                && partnered((ones, at), (others, other_at), entries, &meet)
                && partnered((others, other_at), (ones, at), entries, &meet)
        }
        // TYPE-14: what is not told of two boxes can be that both are absent.
        (ConstantValue::Boxed(ty, one, _), ConstantValue::Boxed(other_ty, other, _))
            if left.same(right) == Some(false) =>
        {
            types_meet(ty, other_ty) && meet(one, other)
        }
        (left, right) => left
            .same(right)
            .unwrap_or_else(|| !known_apart(left, right, |at| facts.fixed.contains(at))),
    }
}

/// EXPR-9: whether each of `ones` has one of `others` that it can be. Each side
/// is the members of a set, or with `entries` those of a dictionary, and where
/// they are written. Two that come to one still leave that one, so each counts.
/// Only the value of an entry can be lost, to a later entry of its key where one
/// is written in a body. So an entry that can be lost counts by its key alone,
/// and one that surely is lost gives no other entry its value.
fn partnered(
    (ones, at): (&[ConstantValue], &[EntryOrigin]),
    (others, other_at): (&[ConstantValue], &[EntryOrigin]),
    entries: bool,
    meet: &dyn Fn(&ConstantValue, &ConstantValue) -> bool,
) -> bool {
    let replaces = |at: &[EntryOrigin]| entries && at.iter().any(|origin| origin.local);
    let start = |at: &[EntryOrigin], index: usize| at.get(index).map(|at| at.at.span.start);
    let (can_be_lost, others_lost) = (replaces(at), replaces(other_at));
    // The entries that stand when the last one is written.
    let kept: Vec<&ConstantValue> = (others.iter().enumerate())
        .filter(|&(index, one)| {
            !(others_lost
                && others.iter().enumerate().any(|(later, other)| {
                    start(other_at, later) > start(other_at, index)
                        && of_keys(one, other, &surely_same).unwrap_or(false)
                }))
        })
        .map(|(_, one)| one)
        .collect();
    let keys_meet =
        |one: &ConstantValue, other: &ConstantValue| of_keys(one, other, meet).unwrap_or(true);
    ones.iter().enumerate().all(|(index, one)| {
        let lost = can_be_lost
            && ones.iter().enumerate().any(|(later, other)| {
                later != index && start(at, later) >= start(at, index) && keys_meet(one, other)
            });
        if lost {
            others.iter().any(|other| keys_meet(one, other))
        } else {
            kept.iter().any(|other| meet(one, other))
        }
    })
}

/// What `test` says of the keys of two entries of a dictionary, each a tuple of
/// its key and its value. `None` where one has no key.
fn of_keys(
    one: &ConstantValue,
    other: &ConstantValue,
    test: &dyn Fn(&ConstantValue, &ConstantValue) -> bool,
) -> Option<bool> {
    let (ConstantValue::Tuple(one), ConstantValue::Tuple(other)) = (one, other) else {
        return None;
    };
    Some(test(one.first()?, other.first()?))
}

/// What the facts say of two types, before [`types_meet_with`] compares them.
/// `None` leaves them to it.
fn settles(left: &Type, right: &Type, facts: &Facts<'_>, reading: Reading) -> Option<bool> {
    let meet = |left: &Type, right: &Type| may_meet(left, right, facts, reading);
    let fixed = |at: &Location| facts.fixed.contains(at);
    // What is formed of a fixed parameter is formed of nothing else.
    match (head(left, facts), head(right, facts)) {
        (Head::Fixed(one), Head::Fixed(other)) if one != other => return Some(false),
        (Head::Fixed(_), Head::Known) | (Head::Known, Head::Fixed(_)) => return Some(false),
        _ => {}
    }
    let spreads = |ty: &Type| match ty {
        Type::Expansion { .. } => true,
        Type::Parameter { at, .. } => facts.packs.contains(at),
        _ => false,
    };
    match (left, right) {
        (own @ Type::Parameter { at, .. }, other) | (other, own @ Type::Parameter { at, .. })
            if fixed(at) =>
        {
            match other {
                Type::Nullable(_) | Type::Keyed(..) => Some(false),
                // TYPE-9: the atomic of a type can be that type.
                Type::Atomic(payload) => Some(meet(own, payload)),
                _ => None,
            }
        }
        // TYPE-25.8: the `?` that a key's parameter brings stands outside
        // the parts.
        (keyed @ Type::Keyed(..), Type::Nullable(other))
        | (Type::Nullable(other), keyed @ Type::Keyed(..))
            if matches!(head(keyed, facts), Head::Open) =>
        {
            Some(meet(keyed, other))
        }
        // TYPE-10: a fixed size is not `unbounded`.
        (
            Type::List {
                size: Some(size), ..
            },
            Type::List { size: None, .. },
        )
        | (
            Type::List { size: None, .. },
            Type::List {
                size: Some(size), ..
            },
        ) if matches!(&size.value, ConstantValue::Parameter { at, .. } if fixed(at)) => Some(false),
        (Type::Tuple(left), Type::Tuple(right)) if left.iter().chain(right).any(spreads) => {
            let meet = |left: &Type, right: &Type| meet(element(left), element(right));
            Some(sequences(left, right, &spreads, &meet))
        }
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                ..
            },
        ) => {
            let spreads =
                |argument: &Argument| matches!(argument, Argument::Type(ty) if spreads(ty));
            // GEN-10d: only what a pack spreads can change the widths.
            if !arguments.iter().chain(other_arguments).any(spreads) {
                return None;
            }
            let meet = |left: &Argument, right: &Argument| match (left, right) {
                (Argument::Type(left), Argument::Type(right)) => {
                    meet(element(left), element(right))
                }
                (Argument::Constant(left), Argument::Constant(right)) => {
                    constants_may_meet(left, right, facts)
                }
                (left, right) => left == right,
            };
            Some(
                (module, declaration) == (other_module, other_declaration)
                    && sequences(arguments, other_arguments, &spreads, &meet),
            )
        }
        // TYPE-18: the style is a part of a trace's identity.
        (Type::Trace { style, .. }, Type::Trace { style: other, .. })
            if reading == Reading::Held && style != other =>
        {
            Some(false)
        }
        (Type::Function(left), Type::Function(right)) => {
            Some(functions(left, right, reading, &meet))
        }
        _ => None,
    }
}

/// What decides the form of a type: the type inside its wrappers, `T` in
/// `atomic<T?>`.
enum Head {
    /// A fixed parameter, by where it is declared.
    Fixed(Location),
    /// A type that an instance gives, or that is not known.
    Open,
    /// A type whose form is written.
    Known,
}

/// The [`Head`] of `ty`. Each wrapper here can come to its payload, or to
/// another wrapper of it (TYPE-9, TYPE-14, TYPE-16, GEN-3d).
fn head(ty: &Type, facts: &Facts<'_>) -> Head {
    match ty {
        Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner) => head(inner, facts),
        Type::Parameter { at, .. } if facts.fixed.contains(at) => Head::Fixed(*at),
        Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Expansion { .. }
        | Type::Unknown
        | Type::Hole => Head::Open,
        _ => Head::Known,
    }
}

/// GEN-30: what each type that an element stands for has to be: the pattern of
/// an expansion, with its pack for the one type of that place.
fn element(ty: &Type) -> &Type {
    match ty {
        Type::Expansion { pattern, .. } => pattern,
        ty => ty,
    }
}

/// Whether two sequences can be one, where an element that `spreads` takes any
/// number of places (GEN-10). The elements before the first such one, and
/// those after the last, have their places, and each of those that a lone one
/// takes has to be one of its types.
fn sequences<E>(
    mut left: &[E],
    mut right: &[E],
    spreads: &dyn Fn(&E) -> bool,
    meet: &dyn Fn(&E, &E) -> bool,
) -> bool {
    while let ([one, others @ ..], [other, rest @ ..]) = (left, right)
        && !spreads(one)
        && !spreads(other)
    {
        if !meet(one, other) {
            return false;
        }
        (left, right) = (others, rest);
    }
    while let ([others @ .., one], [rest @ .., other]) = (left, right)
        && !spreads(one)
        && !spreads(other)
    {
        if !meet(one, other) {
            return false;
        }
        (left, right) = (others, rest);
    }
    match (left, right) {
        // Nothing is left for these to be, so each has to be empty.
        ([], rest) | (rest, []) => rest.iter().all(spreads),
        ([one], others) | (others, [one]) if spreads(one) && !others.iter().any(spreads) => {
            others.iter().all(|other| meet(one, other))
        }
        _ => true,
    }
}

/// FN-17: whether two function types can be one. No instance changes more of
/// one than its types and what its packs hold, so the rest has to be equal, as
/// it has for [`Agreement::Known`]. Of an input, a type held as a value keeps
/// its type alone.
fn functions(
    left: &FunctionType,
    right: &FunctionType,
    reading: Reading,
    meet: &dyn Fn(&Type, &Type) -> bool,
) -> bool {
    // Two inputs without their types: the name, the modes, the default and the
    // shape of a pack. Where each is declared says nothing of the type.
    let same_slot = |one: &FunctionParameter, other: &FunctionParameter| {
        if reading == Reading::Held {
            return true;
        }
        let (mut one, mut other) = (one.clone(), other.clone());
        *one.ty_mut() = Type::Hole;
        *other.ty_mut() = Type::Hole;
        if let (FunctionParameter::Declared(one), FunctionParameter::Declared(other)) =
            (&mut one, &other)
        {
            one.at = other.at;
        }
        one == other
    };
    let packs = [left, right].iter().any(|function| {
        function.named_pack.is_some() || function.parameters.iter().any(is_open_pack)
    });
    // The inputs before any pack have their places in both.
    let inputs = (left.parameters.iter().zip(&right.parameters))
        .take_while(|(one, other)| !is_open_pack(one) && !is_open_pack(other))
        .all(|(one, other)| same_slot(one, other) && meet(one.ty(), other.ty()));
    let results = match (&left.result, &right.result) {
        (Some(left), Some(right)) => meet(left, right),
        (None, None) => true,
        // GEN-1: only a parameter of results alone can stand for no result.
        (Some(_), None) => left.result_admits_none,
        (None, Some(_)) => right.result_admits_none,
    };
    left.value == right.value
        && left.reference == right.reference
        && (packs || left.parameters.len() == right.parameters.len())
        && inputs
        && results
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::BinaryOperator;
    use crate::substitution::Equalities;
    use crate::tests::parts::{at, constant, input, int, parameter, value};
    use crate::types::{Pack, Parameter, ReflectedPack, Scalar, StructWidths, TraceStyle};

    fn sum(left: ConstantValue, right: i64) -> ConstantValue {
        let right = Box::new(ConstantValue::Int(right));
        ConstantValue::Binary(BinaryOperator::Add, Box::new(left), right)
    }

    fn float() -> Type {
        Type::Scalar(Scalar::F64)
    }

    fn set(of: Type) -> Type {
        Type::Set(Box::new(of))
    }

    fn atomic(of: Type) -> Type {
        Type::Atomic(Box::new(of))
    }

    fn list() -> Type {
        Type::list(int(), None)
    }

    fn sized(size: ConstantValue) -> Type {
        Type::list(int(), Some(constant(size)))
    }

    fn tuple(elements: Vec<Type>) -> Type {
        Type::Tuple(elements)
    }

    /// `type(ty)`, a type held as a value.
    fn held(ty: Type) -> ConstantValue {
        ConstantValue::Type(Box::new(ty))
    }

    /// `Box<arguments>`, of the struct numbered `declaration`.
    fn named(declaration: usize, arguments: Vec<Argument>) -> Type {
        Type::Named {
            widths: None,
            name: "Box".to_string(),
            module: 0,
            declaration,
            arguments,
            kind: NamedKind::Struct,
        }
    }

    /// `Box<types>`.
    fn boxed(types: Vec<Type>) -> Type {
        named(0, types.into_iter().map(Argument::Type).collect())
    }

    /// `Box<value>`.
    fn tagged(value: ConstantValue) -> Type {
        named(0, vec![Argument::Constant(constant(value))])
    }

    fn template(inputs: Vec<Type>, result: Option<Type>) -> FunctionType {
        let fixed = |ty| FunctionParameter::Fixed { name: None, ty };
        FunctionType {
            value: false,
            parameters: inputs.into_iter().map(fixed).collect(),
            named_pack: None,
            result,
            result_admits_none: false,
            reference: false,
        }
    }

    /// `fn(...{Ps})`, of the pack declared at `pack`.
    fn reflecting(pack: u32) -> Type {
        Type::Function(Box::new(FunctionType {
            named_pack: Some(ReflectedPack {
                at: at(pack),
                name: "Ps".to_string(),
                bounds: (0, None),
            }),
            ..template(vec![], None)
        }))
    }

    fn function(inputs: Vec<Type>, result: Option<Type>) -> Type {
        Type::Function(Box::new(template(inputs, result)))
    }

    /// Each row in both orders, as the relation has no side.
    fn check(rows: &[(Type, Type, Same)], facts: &Facts<'_>) {
        for (left, right, answer) in rows {
            assert_eq!(same(left, right, facts), *answer, "{left:?} and {right:?}");
            assert_eq!(same(right, left, facts), *answer, "{right:?} and {left:?}");
        }
    }

    /// A constant that holds one type.
    type Holding = fn(Type) -> ConstantValue;

    /// `[type(ty)]`.
    fn listed(ty: Type) -> ConstantValue {
        ConstantValue::List(vec![held(ty)])
    }

    /// `{type(ty)}`.
    fn braced(ty: Type) -> ConstantValue {
        ConstantValue::Set(vec![held(ty)], Vec::new())
    }

    /// Each row of types held as `holding` has them, by themselves and as an
    /// argument, in both orders.
    fn check_held(rows: &[(Type, Type, Same)], holding: &[Holding], facts: &Facts<'_>) {
        for (left, right, answer) in rows {
            for holding in holding {
                let (left, right) = (holding(left.clone()), holding(right.clone()));
                let row = (tagged(left.clone()), tagged(right.clone()), *answer);
                check(&[row], facts);
                let (left, right) = (constant(left), constant(right));
                for (one, other) in [(&left, &right), (&right, &left)] {
                    let given = same_constant(one, other, facts);
                    assert_eq!(given, *answer, "{one:?} and {other:?}");
                }
            }
        }
    }

    /// GEN-3: what is written in full is one type or two, and a parameter
    /// leaves open only what it can change.
    #[test]
    fn types_have_three_answers() {
        let (t, u) = (parameter(0), parameter(1));
        let list_of = |of: &Type| Type::list(of.clone(), None);
        let pair = tuple(vec![int(), float()]);
        check(
            &[
                (int(), int(), Same::Yes),
                (int(), float(), Same::No),
                (t.clone(), t.clone(), Same::Yes),
                (t.clone(), u.clone(), Same::Open),
                (t.clone(), int(), Same::Open),
                (list_of(&t), list(), Same::Open),
                (list_of(&t), set(int()), Same::No),
                (Type::nullable(t.clone()), int(), Same::No),
                (Type::nullable(t.clone()), Type::nullable(int()), Same::Open),
                (tuple(vec![int()]), pair.clone(), Same::No),
                // A type parameter is one element.
                (tuple(vec![t.clone()]), pair.clone(), Same::No),
                (tuple(vec![t.clone(), int()]), pair.clone(), Same::No),
                // Each part by itself: no T is both.
                (tuple(vec![t.clone(), t]), pair, Same::Open),
                // ERR-9: a type that is not known is not known to be any.
                (Type::Unknown, int(), Same::Open),
                (Type::Unknown, Type::Unknown, Same::Open),
                (Type::Hole, Type::Hole, Same::Open),
                (Type::Unknown, atomic(set(int())), Same::Open),
                (set(Type::Unknown), list(), Same::No),
            ],
            &Facts::default(),
        );
    }

    /// GEN-3, TYPE-10, TYPE-18: the constants in two types answer for them.
    #[test]
    fn constants_in_types_have_three_answers() {
        let (n, two, three) = (value(2), ConstantValue::Int(2), ConstantValue::Int(3));
        let other = named(1, vec![Argument::Constant(constant(n.clone()))]);
        let t = parameter(0);
        check(
            &[
                (sized(two.clone()), sized(two.clone()), Same::Yes),
                (sized(two), sized(three.clone()), Same::No),
                (sized(n.clone()), sized(n.clone()), Same::Yes),
                (sized(n.clone()), sized(three.clone()), Same::Open),
                (sized(n.clone()), sized(sum(n.clone(), 1)), Same::Open),
                // N can be `unbounded`, and 3 is not.
                (sized(n.clone()), list(), Same::Open),
                (sized(three.clone()), list(), Same::No),
                (
                    sized(ConstantValue::Unknown),
                    sized(three.clone()),
                    Same::Open,
                ),
                (tagged(n.clone()), tagged(three.clone()), Same::Open),
                (tagged(ConstantValue::Unknown), tagged(three), Same::Open),
                (tagged(n), other, Same::No),
                (tagged(held(t.clone())), tagged(held(int())), Same::Open),
                (tagged(held(set(t))), tagged(held(list())), Same::No),
            ],
            &Facts::default(),
        );
    }

    /// TYPE-9, TYPE-16, GEN-3d, GEN-17: a form that waits for its type can
    /// come to another form, and only to one that the rules give it.
    #[test]
    fn a_form_that_waits_is_open() {
        let t = parameter(0);
        let nullable = Type::nullable(t.clone());
        let member = Type::PackMember {
            pack: at(4),
            name: "Ps".to_string(),
            key: constant(value(2)),
            by_position: false,
            sequence: None,
        };
        check(
            &[
                (atomic(t.clone()), atomic(t.clone()), Same::Yes),
                (atomic(t.clone()), int(), Same::Open),
                (atomic(t.clone()), atomic(set(int())), Same::Open),
                (atomic(t.clone()), Type::nullable(parameter(1)), Same::Open),
                // No set is its own atomic, and no atomic of a set is an i64.
                (atomic(t.clone()), set(int()), Same::No),
                (atomic(set(t.clone())), int(), Same::No),
                // The atomic of a nullable keeps its `?`.
                (atomic(nullable.clone()), int(), Same::No),
                (atomic(nullable), Type::nullable(int()), Same::Open),
                (Type::delta(t.clone()), int(), Same::Open),
                (Type::delta(t.clone()), set(int()), Same::Open),
                (Type::delta(set(t.clone())), int(), Same::No),
                (Type::StripNull(Box::new(t)), int(), Same::Open),
                (member.clone(), member.clone(), Same::Yes),
                (set(member.clone()), set(int()), Same::Open),
                (set(member), list(), Same::No),
            ],
            &Facts::default(),
        );
    }

    /// FN-17, GEN-1: an instance changes the types of a function type, and not
    /// how many inputs it has or how each is passed.
    #[test]
    fn functions_have_three_answers() {
        let t = parameter(0);
        let admitting = Type::Function(Box::new(FunctionType {
            result_admits_none: true,
            ..template(vec![int()], Some(t.clone()))
        }));
        let taking = |input| {
            Type::Function(Box::new(FunctionType {
                parameters: vec![FunctionParameter::Declared(input)],
                ..template(vec![], None)
            }))
        };
        let declared = |ty: &Type| taking(input(ty.clone()));
        // The same input of another declaration.
        let elsewhere = |ty: &Type| {
            taking(Parameter {
                at: at(6),
                ..input(ty.clone())
            })
        };
        let var = taking(Parameter {
            var: true,
            ..input(int())
        });
        let pack = taking(Parameter {
            pack: Some(Pack::Positional),
            ..input(int())
        });
        let one = |ty: &Type| function(vec![ty.clone()], None);
        let giving = |ty: &Type| function(vec![int()], Some(ty.clone()));
        check(
            &[
                (one(&t), one(&t), Same::Yes),
                (one(&t), one(&int()), Same::Open),
                (one(&int()), one(&float()), Same::No),
                (one(&t), function(vec![int(), float()], None), Same::No),
                (giving(&t), giving(&int()), Same::Open),
                (giving(&t), function(vec![float()], Some(int())), Same::No),
                // Only a parameter of results alone can stand for no result.
                (giving(&t), one(&int()), Same::No),
                (admitting, one(&int()), Same::Open),
                (declared(&t), declared(&int()), Same::Open),
                (declared(&t), elsewhere(&int()), Same::Open),
                (declared(&t), elsewhere(&t), Same::Yes),
                (declared(&int()), elsewhere(&int()), Same::Yes),
                (declared(&t), var, Same::No),
                (declared(&int()), pack, Same::No),
            ],
            &Facts::default(),
        );
    }

    /// GEN-10, GEN-30: a pack takes any number of places, each with a type of
    /// its pattern, and the elements on both sides of it keep theirs.
    #[test]
    fn a_pack_takes_any_number_of_places() {
        let bare = parameter(4);
        let expanded = |pattern| Type::Expansion {
            pack: at(4),
            pattern: Box::new(pattern),
        };
        let (any, sets) = (expanded(bare.clone()), expanded(set(bare.clone())));
        let pair = tuple(vec![int(), float()]);
        let split = |last| Type::Named {
            widths: Some(StructWidths::inferred(0, Box::new([1, last]))),
            name: "Box".to_string(),
            module: 0,
            declaration: 0,
            arguments: vec![Argument::Type(int()), Argument::Type(parameter(0))],
            kind: NamedKind::Struct,
        };
        let facts = Facts {
            packs: &[at(4)],
            ..Facts::default()
        };
        check(
            &[
                (tuple(vec![any.clone()]), pair.clone(), Same::Open),
                (tuple(vec![bare.clone()]), pair.clone(), Same::Open),
                (tuple(vec![any.clone()]), tuple(vec![]), Same::Open),
                (tuple(vec![int(), any.clone()]), pair.clone(), Same::Open),
                (tuple(vec![float(), any.clone()]), pair.clone(), Same::No),
                (tuple(vec![any.clone(), int()]), pair.clone(), Same::No),
                (
                    tuple(vec![int(), any.clone(), float(), int()]),
                    pair.clone(),
                    Same::No,
                ),
                (tuple(vec![sets.clone()]), pair.clone(), Same::No),
                (
                    tuple(vec![sets]),
                    tuple(vec![set(int()), set(float())]),
                    Same::Open,
                ),
                // Each part by itself: a pack written twice has no odd count.
                (
                    tuple(vec![any.clone(), any]),
                    tuple(vec![int()]),
                    Same::Open,
                ),
                (boxed(vec![bare]), boxed(vec![int(), float()]), Same::Open),
                // No pack stands here, so each argument has its place.
                (
                    boxed(vec![parameter(0), int(), parameter(1)]),
                    boxed(vec![float(), float(), float()]),
                    Same::No,
                ),
                (split(1), split(2), Same::No),
            ],
            &facts,
        );
    }

    /// GEN-6d, NATIVE-2: a fixed parameter is a type or a value of its own,
    /// and so is what is formed of it.
    #[test]
    fn a_fixed_parameter_is_no_other_type() {
        let (t, u, n, m) = (parameter(0), parameter(1), value(2), value(3));
        let facts = Facts {
            fixed: &[at(0), at(2), at(5)],
            ..Facts::default()
        };
        check(
            &[
                (t.clone(), t.clone(), Same::Yes),
                (t.clone(), int(), Same::No),
                (t.clone(), parameter(5), Same::No),
                (t.clone(), u.clone(), Same::Open),
                (t.clone(), Type::nullable(u.clone()), Same::No),
                (t.clone(), atomic(u), Same::Open),
                (atomic(t.clone()), int(), Same::No),
                (atomic(t.clone()), t.clone(), Same::Open),
                (Type::delta(t.clone()), int(), Same::No),
                (tagged(held(t.clone())), tagged(held(int())), Same::No),
                (tuple(vec![t]), tuple(vec![int()]), Same::No),
                (sized(n.clone()), sized(ConstantValue::Int(3)), Same::No),
                (sized(n.clone()), list(), Same::No),
                (sized(n.clone()), sized(m), Same::Open),
                (sized(n.clone()), sized(sum(n, 1)), Same::Open),
            ],
            &facts,
        );
    }

    /// GEN-3, UNIT-13, TYPE-18: two constants by themselves.
    #[test]
    fn constants_have_three_answers() {
        let (n, m, three) = (value(2), value(3), ConstantValue::Int(3));
        let t = parameter(0);
        let fixed = [at(0), at(2)];
        for (left, right, open, own) in [
            (three.clone(), three.clone(), Same::Yes, Same::Yes),
            (three.clone(), ConstantValue::Int(4), Same::No, Same::No),
            (n.clone(), n.clone(), Same::Yes, Same::Yes),
            (n.clone(), m, Same::Open, Same::Open),
            (n.clone(), three.clone(), Same::Open, Same::No),
            (sum(n.clone(), 1), sum(n, 1), Same::Yes, Same::Yes),
            (ConstantValue::Unknown, three, Same::Open, Same::Open),
            (held(t.clone()), held(t.clone()), Same::Yes, Same::Yes),
            (held(t.clone()), held(int()), Same::Open, Same::No),
            (held(set(t)), held(list()), Same::No, Same::No),
        ] {
            let (left, right) = (constant(left), constant(right));
            for (fixed, answer) in [(&[][..], open), (&fixed[..], own)] {
                let facts = Facts {
                    fixed,
                    ..Facts::default()
                };
                let given = same_constant(&left, &right, &facts);
                assert_eq!(given, answer, "{left:?} and {right:?}");
                let given = same_constant(&right, &left, &facts);
                assert_eq!(given, answer, "{right:?} and {left:?}");
            }
        }
    }

    /// GEN-7: what a `requires` says of two constants holds in a type too.
    #[test]
    fn equal_constants_decide() {
        let (n, m) = (value(2), value(3));
        let point = |x| ConstantValue::Struct(Box::new(named(1, vec![])), vec![("x".into(), x)]);
        let mut read = Equalities::new();
        read.add(n.clone(), sum(m.clone(), 1), 10);
        read.add(m.clone(), ConstantValue::Int(3), 10);
        let equal = read.follow();
        let facts = Facts {
            equal: Some(&equal),
            ..Facts::default()
        };
        check(
            &[
                (sized(n.clone()), sized(sum(m, 1)), Same::Yes),
                (sized(n.clone()), sized(ConstantValue::Int(4)), Same::Yes),
                (sized(n.clone()), sized(ConstantValue::Int(5)), Same::No),
                (sized(n.clone()), sized(value(1)), Same::Open),
                // UNIT-13: in a field of a struct constant too.
                (
                    tagged(point(n.clone())),
                    tagged(point(ConstantValue::Int(4))),
                    Same::Yes,
                ),
                (
                    tagged(point(n.clone())),
                    tagged(point(ConstantValue::Int(5))),
                    Same::No,
                ),
            ],
            &facts,
        );
        let n = constant(n);
        for (other, answer) in [(4, Same::Yes), (5, Same::No)] {
            let other = constant(ConstantValue::Int(other));
            assert_eq!(same_constant(&n, &other, &facts), answer);
        }
    }

    /// GEN-7, GEN-10: where the equal constants would make a side too heavy,
    /// the sides as they are written do not show that they differ.
    #[test]
    fn a_refused_equality_leaves_the_answer_open() {
        let (xs, n) = (value(5), value(2));
        let mut read = Equalities::new();
        let known = ConstantValue::List(vec![ConstantValue::Int(1); 100]);
        read.add(xs.clone(), known, 300);
        read.add(n.clone(), ConstantValue::Int(2), 10);
        let equal = read.follow();
        let facts = Facts {
            fixed: &[at(2)],
            equal: Some(&equal),
            ..Facts::default()
        };
        let heavy = |size| {
            let mut elements = vec![tagged(xs.clone()); 120];
            elements.push(sized(size));
            tuple(elements)
        };
        let (left, right) = (heavy(n), heavy(ConstantValue::Int(2)));
        check(
            &[
                (left.clone(), right.clone(), Same::Open),
                (left.clone(), left.clone(), Same::Yes),
            ],
            &facts,
        );
        let (left, right) = (constant(held(left)), constant(held(right)));
        assert_eq!(same_constant(&left, &right, &facts), Same::Open);
        assert_eq!(same_constant(&left, &left, &facts), Same::Yes);
    }

    fn trace(of: Type, style: Option<TraceStyle>) -> Type {
        Type::Trace {
            cell: Box::new(of),
            style,
        }
    }

    /// TST-7: the style of a trace is no part of the type of a place.
    #[test]
    fn a_trace_is_of_its_cell() {
        let dense = trace(int(), Some(TraceStyle::Dense));
        let timed = trace(int(), Some(TraceStyle::Timed(Scalar::Duration)));
        let taking = |ty: &Type| function(vec![ty.clone()], None);
        check(
            &[
                (dense.clone(), timed.clone(), Same::Yes),
                (dense.clone(), trace(int(), None), Same::Yes),
                (taking(&dense), taking(&timed), Same::Yes),
                (dense.clone(), trace(float(), None), Same::No),
                (dense, trace(parameter(0), None), Same::Open),
            ],
            &Facts::default(),
        );
    }

    /// TYPE-18, GEN-13: a type held as a value is what its identity says, by
    /// itself and as an argument. The same two can be other types of a place.
    #[test]
    fn a_held_type_is_its_identity() {
        let called = |name: &str, ty: Type| {
            Type::Function(Box::new(FunctionType {
                parameters: vec![FunctionParameter::Declared(Parameter {
                    name: name.to_string(),
                    ..input(ty)
                })],
                ..template(vec![], None)
            }))
        };
        let t = parameter(0);
        let dense = |of: &Type| trace(of.clone(), Some(TraceStyle::Dense));
        let timed = |of: &Type| trace(of.clone(), Some(TraceStyle::Timed(Scalar::Duration)));
        let (x, y) = (called("x", int()), called("y", int()));
        let facts = Facts::default();
        check(&[(x.clone(), y.clone(), Same::No)], &facts);
        for (left, right, answer) in [
            (x.clone(), y.clone(), Same::Yes),
            (x, called("y", float()), Same::No),
            (called("x", t.clone()), y, Same::Open),
            (called("x", t.clone()), called("y", t.clone()), Same::Yes),
            (dense(&int()), dense(&int()), Same::Yes),
            (dense(&int()), timed(&int()), Same::No),
            (dense(&t), timed(&t), Same::No),
            (dense(&t), dense(&int()), Same::Open),
        ] {
            let (left, right) = (held(left), held(right));
            let arguments = (tagged(left.clone()), tagged(right.clone()), answer);
            check(&[arguments], &facts);
            let given = same_constant(&constant(left), &constant(right), &facts);
            assert_eq!(given, answer);
        }
    }

    /// ERR-9: a type that is not known leaves a constant open wherever in it
    /// that type stands.
    #[test]
    fn a_hole_in_a_constant_is_open() {
        let list = |ty| ConstantValue::List(vec![held(ty)]);
        let query = |ty| ConstantValue::InstanceTypeQuery {
            at: at(3),
            bindings: vec![(at(0), Argument::Type(ty))],
        };
        let member = |ty| ConstantValue::PackKeyMembership {
            pack: at(4),
            key: Box::new(held(ty)),
            sequence: None,
        };
        for (whole, holed) in [
            (list(int()), list(Type::Hole)),
            (query(int()), query(Type::Hole)),
            (member(int()), member(Type::Hole)),
        ] {
            let (whole, holed) = (tagged(whole), tagged(holed));
            check(
                &[
                    (whole.clone(), whole, Same::Yes),
                    (holed.clone(), holed, Same::Open),
                ],
                &Facts::default(),
            );
        }
    }

    /// ERR-9, FN-18: the configuration of a callback is a part of its type,
    /// so one that is not known leaves the type open.
    #[test]
    fn a_hole_in_a_configuration_input_is_open() {
        let taking = |ty| {
            Type::Function(Box::new(FunctionType {
                parameters: vec![FunctionParameter::Declared(Parameter {
                    configuration: true,
                    ..input(ty)
                })],
                ..template(vec![], None)
            }))
        };
        let rows = [
            (taking(int()), taking(int()), Same::Yes),
            (taking(Type::Hole), taking(Type::Hole), Same::Open),
            (taking(set(Type::Hole)), taking(set(Type::Hole)), Same::Open),
        ];
        check(&rows, &Facts::default());
        check_held(&rows, &[held, listed], &Facts::default());
    }

    /// GEN-17, TYPE-18: a pack still to be given can add inputs to a function
    /// type, wherever in a constant that type is held.
    #[test]
    fn a_reflected_pack_in_a_constant_is_open() {
        check_held(
            &[
                (reflecting(4), reflecting(4), Same::Yes),
                (reflecting(4), reflecting(5), Same::Open),
                (reflecting(4), function(vec![], None), Same::Open),
                (reflecting(4), function(vec![int()], None), Same::Open),
                // No pack gives a function a result.
                (reflecting(4), function(vec![], Some(int())), Same::No),
                (
                    tagged(held(reflecting(4))),
                    tagged(held(function(vec![], None))),
                    Same::Open,
                ),
            ],
            &[held, listed, braced],
            &Facts::default(),
        );
    }

    /// GEN-17, EXPR-9: a pack still to be given opens its own place in a
    /// constant, and hides no other difference.
    #[test]
    fn a_reflected_pack_hides_no_other_difference() {
        let (pack, one) = (held(reflecting(4)), held(function(vec![int()], None)));
        let int_of = ConstantValue::Int;
        let set = |members: &[ConstantValue]| ConstantValue::Set(members.to_vec(), Vec::new());
        let local = |members: &[ConstantValue]| {
            let origin = EntryOrigin {
                at: at(6),
                local: true,
            };
            ConstantValue::Set(members.to_vec(), vec![origin; members.len()])
        };
        let float = Type::Scalar(Scalar::F64);
        let pair = |key, value| ConstantValue::Tuple(vec![int_of(key), int_of(value)]);
        // A dictionary written in a body, its entries in source order. A value
        // of 0 stands for one that waits for a parameter.
        let writes = |entries: &[(i64, i64)]| {
            let origins = (0..entries.len()).map(|index| EntryOrigin {
                at: at(u32::try_from(index).unwrap()),
                local: true,
            });
            let entries = entries.iter().map(|&(key, written)| match written {
                0 => ConstantValue::Tuple(vec![int_of(key), value(0)]),
                _ => pair(key, written),
            });
            ConstantValue::Dict(entries.collect(), origins.collect())
        };
        let entry = |key, value: &ConstantValue| {
            let entry = ConstantValue::Tuple(vec![int_of(key), value.clone()]);
            ConstantValue::Dict(vec![entry], Vec::new())
        };
        let boxed = |ty, value: &ConstantValue| {
            ConstantValue::Boxed(Box::new(ty), Box::new(value.clone()), false)
        };
        let both = [pack.clone(), one.clone()];
        for (left, right, answer) in [
            (set(&both[..1]), set(&[]), Same::No),
            (set(&both), set(&both[1..]), Same::No),
            (set(&both[..1]), int_of(1), Same::No),
            (
                set(&[pack.clone(), int_of(1)]),
                set(&[one.clone(), int_of(2)]),
                Same::No,
            ),
            (
                set(&[pack.clone(), int_of(1)]),
                set(&[one.clone(), int_of(1)]),
                Same::Open,
            ),
            // Members written in a body can come to one, and none is lost.
            (local(&both), local(&both[1..]), Same::Open),
            (local(&both), set(&both[1..]), Same::Open),
            (local(&both[..1]), set(&both), Same::No),
            (local(&both), local(&[]), Same::No),
            (
                local(&[pack.clone(), held(int())]),
                local(&[one.clone(), held(float)]),
                Same::No,
            ),
            (
                local(&[pack.clone(), held(int())]),
                local(&[one.clone(), held(int()), held(int())]),
                Same::Open,
            ),
            (local(&[int_of(1)]), local(&[int_of(2)]), Same::No),
            (
                local(&[value(1), int_of(1)]),
                local(&[int_of(1)]),
                Same::Open,
            ),
            (local(&[pair(1, 1)]), local(&[pair(1, 2)]), Same::No),
            (
                local(&[pair(1, 1), pair(1, 2)]),
                local(&[pair(1, 2)]),
                Same::No,
            ),
            // The last entry of a key gives its value.
            (writes(&[(1, 1), (1, 2)]), writes(&[(1, 2)]), Same::Open),
            (writes(&[(1, 2), (1, 1)]), writes(&[(1, 2)]), Same::No),
            (writes(&[(1, 1), (2, 1)]), writes(&[(1, 1)]), Same::No),
            // One that is surely replaced gives no other entry its value.
            (
                writes(&[(1, 0), (1, 1), (1, 2)]),
                writes(&[(1, 0), (1, 2), (1, 1)]),
                Same::No,
            ),
            (writes(&[(1, 0), (1, 1)]), writes(&[(1, 0)]), Same::Open),
            (entry(1, &pack), entry(1, &one), Same::Open),
            (entry(1, &pack), entry(2, &one), Same::No),
            (
                boxed(Type::TypeValue, &pack),
                boxed(Type::TypeValue, &one),
                Same::Open,
            ),
            (boxed(Type::TypeValue, &pack), boxed(int(), &one), Same::No),
        ] {
            let (left, right) = (constant(left), constant(right));
            for (left, right) in [(&left, &right), (&right, &left)] {
                let given = same_constant(left, right, &Facts::default());
                assert_eq!(given, answer, "{left:?} and {right:?}");
            }
        }
    }

    /// GEN-17, EXPR-9: a pack still to be given is compared at its own key,
    /// in whichever order the entries stand.
    #[test]
    fn a_reflected_pack_stays_at_its_key() {
        let (x, y) = (value(0), value(1));
        let dictionary = |entries: [(&ConstantValue, u32); 2]| {
            let entries = entries
                .map(|(key, pack)| ConstantValue::Tuple(vec![key.clone(), held(reflecting(pack))]));
            ConstantValue::Dict(entries.into(), Vec::new())
        };
        let first = dictionary([(&x, 4), (&y, 5)]);
        for (other, answer) in [
            (dictionary([(&x, 4), (&y, 5)]), Same::Yes),
            (dictionary([(&y, 5), (&x, 4)]), Same::Yes),
            (dictionary([(&y, 4), (&x, 5)]), Same::Open),
            (dictionary([(&x, 5), (&y, 4)]), Same::Open),
        ] {
            let nested = |value: &ConstantValue| held(tagged(value.clone()));
            for (left, right) in [
                (first.clone(), other.clone()),
                (nested(&first), nested(&other)),
            ] {
                let row = (tagged(left.clone()), tagged(right.clone()), answer);
                check(&[row], &Facts::default());
                let (left, right) = (constant(left), constant(right));
                for (left, right) in [(&left, &right), (&right, &left)] {
                    let given = same_constant(left, right, &Facts::default());
                    assert_eq!(given, answer, "{left:?} and {right:?}");
                }
            }
        }
    }

    /// GEN-7, GEN-17: whether two packs are one waits for an instance, so a
    /// comparison of them is not worked out, and two such are one only where
    /// they are of the same packs.
    #[test]
    fn a_comparison_of_reflected_packs_waits() {
        let compared = |left, right| {
            let (left, right) = (held(reflecting(left)), held(reflecting(right)));
            ConstantValue::Binary(BinaryOperator::Equal, Box::new(left), Box::new(right))
        };
        for (left, right, answer) in [
            (compared(4, 5), compared(4, 5), Same::Yes),
            (compared(4, 5), compared(4, 6), Same::Open),
        ] {
            let row = (tagged(left.clone()), tagged(right.clone()), answer);
            check(&[row], &Facts::default());
            let (left, right) = (constant(left), constant(right));
            for (left, right) in [(&left, &right), (&right, &left)] {
                let given = same_constant(left, right, &Facts::default());
                assert_eq!(given, answer, "{left:?} and {right:?}");
            }
        }
    }

    /// EXPR-9, ERR-9: two nested dictionaries are compared in a time that does
    /// not double with each level.
    #[test]
    fn nested_dictionaries_are_compared_once() {
        let nested = |inner: ConstantValue| {
            let value = (0..35).fold(inner, |value, _| {
                let entry = ConstantValue::Tuple(vec![ConstantValue::Int(1), value]);
                ConstantValue::Dict(vec![entry], Vec::new())
            });
            constant(value)
        };
        let (unknown, three) = (ConstantValue::Unknown, ConstantValue::Int(3));
        for (left, right, answer) in [
            (unknown.clone(), unknown.clone(), Same::Open),
            (unknown, three.clone(), Same::Open),
            (value(2), value(2), Same::Yes),
            (value(2), value(3), Same::Open),
            (three.clone(), three.clone(), Same::Yes),
            (three, ConstantValue::Int(4), Same::No),
        ] {
            let (left, right) = (nested(left), nested(right));
            for (left, right) in [(&left, &right), (&right, &left)] {
                assert_eq!(same_constant(left, right, &Facts::default()), answer);
            }
        }
    }

    /// EXPR-9: a failed search among scalar set members or dictionary entries
    /// retains no pair answers.
    #[test]
    fn a_search_of_distinct_scalars_keeps_no_pairs() {
        let members = |last| {
            let mut values: Vec<_> = (0..1_000).map(ConstantValue::Int).collect();
            *values.last_mut().unwrap() = ConstantValue::Int(last);
            ConstantValue::Set(values, Vec::new())
        };
        let (left, right) = (members(-1), members(-2));
        let pairs = Pairs::default();
        assert!(!values_may_meet(&left, &right, &Facts::default(), &pairs));
        assert!(pairs.borrow().is_empty());

        let entries = |last| {
            let mut values: Vec<_> = (0..1_000)
                .map(|i| ConstantValue::Tuple(vec![ConstantValue::Int(i), ConstantValue::Int(i)]))
                .collect();
            *values.last_mut().unwrap() =
                ConstantValue::Tuple(vec![ConstantValue::Int(last), ConstantValue::Int(last)]);
            ConstantValue::Dict(values, Vec::new())
        };
        let (left, right) = (entries(-1), entries(-2));
        let pairs = Pairs::default();
        assert!(!values_may_meet(&left, &right, &Facts::default(), &pairs));
        assert!(pairs.borrow().is_empty());
    }

    /// ERR-9: a size that is not known is not equal to itself, and a type that
    /// is formed again with one is compared all the same.
    #[test]
    fn a_held_atomic_of_an_unknown_size_is_open() {
        let unsized_list = || sized(ConstantValue::Unknown);
        check_held(
            &[
                (atomic(unsized_list()), atomic(unsized_list()), Same::Open),
                (atomic(unsized_list()), atomic(list()), Same::Open),
                (
                    Type::delta(unsized_list()),
                    Type::delta(unsized_list()),
                    Same::Open,
                ),
            ],
            &[held, listed, braced],
            &Facts::default(),
        );
    }

    /// TYPE-18, GEN-13: a type inside a composite constant is compared as one
    /// by itself is.
    #[test]
    fn a_type_in_a_composite_constant_has_three_answers() {
        let paired = |ty| ConstantValue::Tuple(vec![ConstantValue::Int(1), held(ty)]);
        let field = |ty| {
            let of = Box::new(named(1, vec![]));
            ConstantValue::Struct(of, vec![("kind".to_string(), held(ty))])
        };
        let holding: &[Holding] = &[held, listed, braced, paired, field];
        let t = parameter(0);
        check_held(
            &[
                (set(t.clone()), list(), Same::No),
                (set(t.clone()), set(int()), Same::Open),
                (set(t.clone()), set(t.clone()), Same::Yes),
                (t.clone(), int(), Same::Open),
            ],
            holding,
            &Facts::default(),
        );
        let facts = Facts {
            fixed: &[at(0)],
            ..Facts::default()
        };
        check_held(&[(t, int(), Same::No)], holding, &facts);
        let one = constant(listed(int()));
        let two = constant(ConstantValue::List(vec![held(int()), held(int())]));
        assert_eq!(same_constant(&one, &two, &Facts::default()), Same::No);
    }
}
