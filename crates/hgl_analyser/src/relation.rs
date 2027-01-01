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
//! [`agree_as`] tells `Yes`, and [`types_meet_with`], which knows the forms
//! that an instance can change, tells `No`. This file adds what the place
//! knows of the parameters ([`settles`]).
//!
//! Nothing asks here yet: each comparison moves to it in a change of its own
//! (#5617).
#![cfg_attr(
    not(test),
    allow(dead_code, reason = "the callers move here one by one (#5617)")
)]

use hgl_diagnostics::Location;

use crate::constant::contains_unknown;
use crate::declared::types_meet_with;
use crate::substitution::{Agreement, EqualConstants, agree_as, known_apart};
use crate::types::{Argument, Constant, ConstantValue, FunctionParameter, FunctionType, Type};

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
        // One that would weigh too much is compared as it is written, which
        // can only leave open what the equalities decide.
        let settled = |ty: &Type| equal.settled(ty.clone()).unwrap_or_else(|_| ty.clone());
        let facts = Facts {
            equal: None,
            ..*facts
        };
        return same(&settled(left), &settled(right), &facts);
    }
    // `agree_as` takes a part that is not known for any other (ERR-9).
    let known = |ty: &Type| {
        !ty.any_part(
            &|part| matches!(part, Type::Unknown | Type::Hole),
            &|constant| contains_unknown(&constant.value),
        )
    };
    if known(left) && known(right) && agree_as(left, right, Agreement::Known) {
        Same::Yes
    } else if may_meet(left, right, facts) {
        Same::Open
    } else {
        Same::No
    }
}

/// GEN-3, UNIT-13: whether `left` and `right` are one constant.
pub(crate) fn same_constant(left: &Constant, right: &Constant, facts: &Facts<'_>) -> Same {
    if let Some(equal) = facts.equal {
        let facts = Facts {
            equal: None,
            ..*facts
        };
        return same_constant(&settled(equal, left), &settled(equal, right), &facts);
    }
    // TYPE-18: a type held as a value is compared as a type.
    if let (ConstantValue::Type(left), ConstantValue::Type(right)) = (&left.value, &right.value) {
        return same(left, right, facts);
    }
    let known = !contains_unknown(&left.value) && !contains_unknown(&right.value);
    if known && left.value.same(&right.value) == Some(true) {
        Same::Yes
    } else if constants_may_meet(left, right, facts) {
        Same::Open
    } else {
        Same::No
    }
}

/// `constant` with the simplest equal one in the place of each in it, or as it
/// is written where that would weigh too much. A window's bound stands for any
/// place that holds a constant.
fn settled(equal: &EqualConstants, constant: &Constant) -> Constant {
    let holding = Type::RollingWindow {
        value: Box::new(Type::Signal),
        maximum: constant.clone(),
        minimum: None,
    };
    match equal.settled(holding) {
        Ok(Type::RollingWindow { maximum, .. }) => maximum,
        _ => constant.clone(),
    }
}

/// Whether nothing shows that `left` and `right` differ in every instance.
fn may_meet(left: &Type, right: &Type, facts: &Facts<'_>) -> bool {
    types_meet_with(
        left,
        right,
        &|at| facts.packs.contains(&at),
        &|left, right| settles(left, right, facts),
        &|left, right| constants_may_meet(left, right, facts),
    )
}

/// [`may_meet`] of two constants.
fn constants_may_meet(left: &Constant, right: &Constant, facts: &Facts<'_>) -> bool {
    match (&left.value, &right.value) {
        (ConstantValue::Type(left), ConstantValue::Type(right)) => may_meet(left, right, facts),
        (left, right) => left
            .same(right)
            .unwrap_or_else(|| !known_apart(left, right, |at| facts.fixed.contains(at))),
    }
}

/// What the facts say of two types, before [`types_meet_with`] compares them.
/// `None` leaves them to it.
fn settles(left: &Type, right: &Type, facts: &Facts<'_>) -> Option<bool> {
    let meet = |left: &Type, right: &Type| may_meet(left, right, facts);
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
        (Type::Function(left), Type::Function(right)) => Some(functions(left, right, &meet)),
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
/// it has for [`Agreement::Known`].
fn functions(
    left: &FunctionType,
    right: &FunctionType,
    meet: &dyn Fn(&Type, &Type) -> bool,
) -> bool {
    let is_pack = |input: &FunctionParameter| {
        (input.declared()).is_some_and(|declared| declared.pack.is_some())
    };
    // An input without its type: its name, its modes and its default.
    let slot = |input: &FunctionParameter| {
        let mut slot = input.clone();
        *slot.ty_mut() = Type::Hole;
        slot
    };
    let packs = [left, right]
        .iter()
        .any(|function| function.named_pack.is_some() || function.parameters.iter().any(is_pack));
    // The inputs before any pack have their places in both.
    let inputs = (left.parameters.iter().zip(&right.parameters))
        .take_while(|(one, other)| !is_pack(one) && !is_pack(other))
        .all(|(one, other)| slot(one) == slot(other) && meet(one.ty(), other.ty()));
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
    use crate::types::{NamedKind, Parameter, Scalar, StructWidths};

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
        let declared = |ty, var| {
            let input = Parameter { var, ..input(ty) };
            Type::Function(Box::new(FunctionType {
                parameters: vec![FunctionParameter::Declared(input)],
                ..template(vec![], None)
            }))
        };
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
                (
                    declared(t.clone(), false),
                    declared(int(), false),
                    Same::Open,
                ),
                (declared(t, false), declared(int(), true), Same::No),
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
            ],
            &facts,
        );
        let n = constant(n);
        for (other, answer) in [(4, Same::Yes), (5, Same::No)] {
            let other = constant(ConstantValue::Int(other));
            assert_eq!(same_constant(&n, &other, &facts), answer);
        }
    }
}
