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
//! [`same`] is written over [`agree_as`], the walk over two types that the
//! other comparisons share. This file adds what an instance can still change
//! ([`open_forms`]), so that `No` means that no instance makes them one.
//!
//! Nothing asks here yet: each comparison moves to it in a change of its own
//! (#5617).
#![cfg_attr(
    not(test),
    allow(dead_code, reason = "the callers move here one by one (#5617)")
)]

use hgl_diagnostics::Location;

use crate::constant::contains_unknown;
use crate::substitution::{Agreement, EqualConstants, agree_as, constants_agree_as};
use crate::types::{Argument, Constant, ConstantValue, FunctionParameter, FunctionType, Type};

/// The answer of [`same`] and [`same_constant`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Same {
    /// They are one in every instance.
    Yes,
    /// They are one in no instance.
    No,
    /// An instance can decide it, or a part is not known (ERR-9).
    Open,
}

/// What the place that compares knows of the parameters in the two sides.
/// The default knows nothing: each parameter may stand for anything.
#[derive(Clone, Copy, Default)]
pub(crate) struct Facts<'a> {
    /// The parameters that stand for a type or a value of their own, which is
    /// no other one and no known one (GEN-6d, NATIVE-2).
    pub(crate) fixed: &'a [Location],
    /// The constants that a `requires` says are the same (GEN-7).
    pub(crate) equal: Option<&'a EqualConstants>,
}

/// GEN-3: whether `left` and `right` are one type.
///
/// A pack's bare name among the elements of a tuple is held as a type
/// parameter's is. Nothing in a type tells the two apart, so each open
/// parameter there counts as any number of elements.
pub(crate) fn same(left: &Type, right: &Type, facts: &Facts<'_>) -> Same {
    if let Some(equal) = facts.equal {
        let (left, right) = (equal.settled(left.clone()), equal.settled(right.clone()));
        let fixed = facts.fixed;
        return same(&left, &right, &Facts { fixed, equal: None });
    }
    // `agree_as` takes a part that is not known for any other (ERR-9).
    let known = |ty: &Type| {
        !ty.any_part(&|part| matches!(part, Type::Unknown), &|constant| {
            contains_unknown(&constant.value)
        })
    };
    if known(left) && known(right) && agree_as(left, right, Agreement::Known) {
        Same::Yes
    } else if agree_as(left, right, in_an_instance(facts.fixed)) {
        Same::Open
    } else {
        Same::No
    }
}

/// GEN-3, UNIT-13: whether `left` and `right` are one constant.
pub(crate) fn same_constant(left: &Constant, right: &Constant, facts: &Facts<'_>) -> Same {
    if let Some(equal) = facts.equal {
        let (left, right) = (settled(equal, left), settled(equal, right));
        let fixed = facts.fixed;
        return same_constant(&left, &right, &Facts { fixed, equal: None });
    }
    let known = !contains_unknown(&left.value) && !contains_unknown(&right.value);
    if known && left.value.same(&right.value) == Some(true) {
        Same::Yes
    } else if constants_agree_as(left, right, in_an_instance(facts.fixed)) {
        Same::Open
    } else {
        Same::No
    }
}

/// `constant` with the simplest equal one in the place of each in it. A
/// window's bound stands for any place that holds a constant.
fn settled(equal: &EqualConstants, constant: &Constant) -> Constant {
    let holding = Type::RollingWindow {
        value: Box::new(Type::Signal),
        maximum: constant.clone(),
        minimum: None,
    };
    match equal.settled(holding) {
        Type::RollingWindow { maximum, .. } => maximum,
        _ => constant.clone(),
    }
}

/// The comparison that holds where some instance can make one of two types.
fn in_an_instance(fixed: &[Location]) -> Agreement<'_> {
    Agreement::InAnInstance(fixed, open_forms)
}

/// Whether `left` and `right` can be one where an instance can change the
/// form of either. `None` where both keep their form, which [`agree_as`] then
/// compares part by part.
fn open_forms(left: &Type, right: &Type, fixed: &[Location]) -> Option<bool> {
    let agree = |left: &Type, right: &Type| agree_as(left, right, in_an_instance(fixed));
    if varies(left, fixed) || varies(right, fixed) {
        return Some(true);
    }
    // TYPE-16: the delta of an atomic is its payload, which is any type.
    let any_delta = |ty: &Type| matches!(ty, Type::Delta(of) if open_head(of));
    if any_delta(left) || any_delta(right) {
        return Some(true);
    }
    match (left, right) {
        (Type::Atomic(_), Type::Atomic(_)) => None,
        // TYPE-9: once its payload is known, an atomic can be that payload,
        // where the payload is its own atomic.
        (Type::Atomic(payload), other) | (other, Type::Atomic(payload)) => {
            let own = || !matches!(Type::atomic(other.clone()), Type::Atomic(_));
            Some(open_head(payload) && (open_head(other) || own()))
        }
        // TYPE-25.8: the `?` that a key's parameter brings stands outside
        // the parts.
        (keyed @ Type::Keyed(inner, _), Type::Nullable(other))
        | (Type::Nullable(other), keyed @ Type::Keyed(inner, _))
            if open_head(inner) =>
        {
            Some(agree(keyed, other))
        }
        // TYPE-10: `list<T, N>` is `list<T>` where N is `unbounded`.
        (
            Type::List {
                element,
                size: Some(size),
            },
            Type::List {
                element: other,
                size: None,
            },
        )
        | (
            Type::List {
                element: other,
                size: None,
            },
            Type::List {
                element,
                size: Some(size),
            },
        ) => {
            let own = matches!(&size.value,
                ConstantValue::Parameter { at, .. } if fixed.contains(at));
            Some(!own && size.value.key().is_none() && agree(element, other))
        }
        (Type::Tuple(left), Type::Tuple(right)) => {
            Some(sequences(left, right, &|ty| spreads(ty, fixed), &agree))
        }
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                widths: other_widths,
                ..
            },
        ) => {
            let spreads =
                |argument: &Argument| matches!(argument, Argument::Type(ty) if spreads(ty, fixed));
            // GEN-10d: what a pack spreads can change how arguments split.
            let split =
                widths == other_widths || arguments.iter().chain(other_arguments).any(spreads);
            let agree = |left: &Argument, right: &Argument| match (left, right) {
                (Argument::Type(left), Argument::Type(right)) => agree(left, right),
                (Argument::Constant(left), Argument::Constant(right)) => {
                    constants_agree_as(left, right, in_an_instance(fixed))
                }
                (left, right) => left == right,
            };
            Some(
                (module, declaration) == (other_module, other_declaration)
                    && split
                    && sequences(arguments, other_arguments, &spreads, &agree),
            )
        }
        (Type::Function(one), Type::Function(other))
            if holds_open(left, fixed) || holds_open(right, fixed) =>
        {
            Some(functions(one, other, fixed))
        }
        _ => None,
    }
}

/// Whether `ty` itself can be another type in an instance: an open parameter,
/// the member of a pack (GEN-17), a `strip_null(T)` (GEN-3d) or an expansion.
fn varies(ty: &Type, fixed: &[Location]) -> bool {
    match ty {
        Type::Parameter { at, .. } => !fixed.contains(at),
        Type::PackMember { .. } | Type::StripNull(_) | Type::Expansion { .. } => true,
        _ => false,
    }
}

/// Whether what a wrapper of `ty` comes to can wait for an instance: `ty` is a
/// type still to be given, in no more than other wrappers. A fixed parameter
/// counts too, as it says nothing of its form.
fn open_head(ty: &Type) -> bool {
    match ty {
        Type::Unknown => true,
        Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Nullable(inner)
        | Type::Keyed(inner, _) => open_head(inner),
        ty => varies(ty, &[]),
    }
}

/// Whether anything in `ty` can wait for an instance.
fn holds_open(ty: &Type, fixed: &[Location]) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Unknown) || varies(part, fixed),
        &|constant| constant.value.key().is_none(),
    )
}

/// GEN-10, GEN-30: whether an element can stand for any number of them.
fn spreads(element: &Type, fixed: &[Location]) -> bool {
    match element {
        Type::Expansion { .. } => true,
        Type::Parameter { at, .. } => !fixed.contains(at),
        _ => false,
    }
}

/// Whether two sequences can be one, where an element that `spreads` takes any
/// number of places. The elements before the first such one, and those after
/// the last, have their places.
fn sequences<E>(
    mut left: &[E],
    mut right: &[E],
    spreads: &dyn Fn(&E) -> bool,
    agree: &dyn Fn(&E, &E) -> bool,
) -> bool {
    while let ([one, others @ ..], [other, rest @ ..]) = (left, right)
        && !spreads(one)
        && !spreads(other)
    {
        if !agree(one, other) {
            return false;
        }
        (left, right) = (others, rest);
    }
    while let ([others @ .., one], [rest @ .., other]) = (left, right)
        && !spreads(one)
        && !spreads(other)
    {
        if !agree(one, other) {
            return false;
        }
        (left, right) = (others, rest);
    }
    match (left, right) {
        // Nothing is left for these to be, so each has to be empty.
        ([], rest) | (rest, []) => rest.iter().all(spreads),
        _ => true,
    }
}

/// FN-17: whether two function types, with something open in either, can be
/// one. Names and modes of inputs are not compared here: they can only make
/// the answer `No`, which the instance then gives.
fn functions(left: &FunctionType, right: &FunctionType, fixed: &[Location]) -> bool {
    let agree = |left: &Type, right: &Type| agree_as(left, right, in_an_instance(fixed));
    let packs = |input: &FunctionParameter| {
        spreads(input.ty(), fixed)
            || (input.declared()).is_some_and(|declared| declared.pack.is_some())
    };
    let inputs = left.named_pack.is_some()
        || right.named_pack.is_some()
        || sequences(
            &left.parameters,
            &right.parameters,
            &packs,
            &|left, right| agree(left.ty(), right.ty()),
        );
    let results = match (&left.result, &right.result) {
        (Some(left), Some(right)) => agree(left, right),
        (None, None) => true,
        // GEN-1: a parameter of results alone can stand for no result.
        (Some(one), None) | (None, Some(one)) => varies(one, fixed),
    };
    left.value == right.value && left.reference == right.reference && inputs && results
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;
    use crate::hir::BinaryOperator;
    use crate::substitution::Equalities;
    use crate::types::{NamedKind, Scalar};

    /// Where the parameter numbered `index` is declared.
    fn at(index: u32) -> Location {
        let file = SourceMap::new().add("m.hgl", "TUNMPs").unwrap();
        Location::new(file, Span::new(index, index + 1))
    }

    fn parameter(index: u32) -> Type {
        let name = format!("T{index}");
        Type::Parameter {
            name,
            at: at(index),
        }
    }

    fn value(index: u32) -> ConstantValue {
        let name = format!("N{index}");
        ConstantValue::Parameter {
            name,
            at: at(index),
        }
    }

    fn constant(value: ConstantValue) -> Constant {
        let text = String::new();
        Constant { text, value }
    }

    fn sum(left: ConstantValue, right: i64) -> ConstantValue {
        let right = Box::new(ConstantValue::Int(right));
        ConstantValue::Binary(BinaryOperator::Add, Box::new(left), right)
    }

    fn int() -> Type {
        Type::Scalar(Scalar::I64)
    }

    fn float() -> Type {
        Type::Scalar(Scalar::F64)
    }

    fn set(of: Type) -> Type {
        Type::Set(Box::new(of))
    }

    fn sized(size: ConstantValue) -> Type {
        Type::list(int(), Some(constant(size)))
    }

    fn tuple(elements: Vec<Type>) -> Type {
        Type::Tuple(elements)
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

    fn function(inputs: Vec<Type>, result: Option<Type>) -> Type {
        let fixed = |ty| FunctionParameter::Fixed { name: None, ty };
        Type::Function(Box::new(FunctionType {
            value: false,
            parameters: inputs.into_iter().map(fixed).collect(),
            named_pack: None,
            result,
            result_admits_none: false,
            reference: false,
        }))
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
        let list = |of: &Type| Type::list(of.clone(), None);
        check(
            &[
                (int(), int(), Same::Yes),
                (int(), float(), Same::No),
                (t.clone(), t.clone(), Same::Yes),
                (t.clone(), u.clone(), Same::Open),
                (t.clone(), int(), Same::Open),
                (list(&t), list(&int()), Same::Open),
                (list(&t), set(int()), Same::No),
                (Type::nullable(t.clone()), int(), Same::No),
                (Type::nullable(t.clone()), Type::nullable(int()), Same::Open),
                // ERR-9: a type that is not known is not known to be any.
                (Type::Unknown, int(), Same::Open),
                (Type::Unknown, Type::Unknown, Same::Open),
                (set(Type::Unknown), list(&int()), Same::No),
            ],
            &Facts::default(),
        );
    }

    /// GEN-3, TYPE-10: the constants in two types answer for them.
    #[test]
    fn sizes_have_three_answers() {
        let n = value(2);
        let boxed = |value| named(0, vec![Argument::Constant(constant(value))]);
        let other = named(1, vec![Argument::Constant(constant(n.clone()))]);
        check(
            &[
                (
                    sized(ConstantValue::Int(2)),
                    sized(ConstantValue::Int(2)),
                    Same::Yes,
                ),
                (
                    sized(ConstantValue::Int(2)),
                    sized(ConstantValue::Int(3)),
                    Same::No,
                ),
                (sized(n.clone()), sized(n.clone()), Same::Yes),
                (sized(n.clone()), sized(ConstantValue::Int(3)), Same::Open),
                (sized(n.clone()), sized(sum(n.clone(), 1)), Same::Open),
                // N can be `unbounded`, and 3 is not.
                (sized(n.clone()), Type::list(int(), None), Same::Open),
                (
                    sized(ConstantValue::Int(3)),
                    Type::list(int(), None),
                    Same::No,
                ),
                (
                    sized(ConstantValue::Unknown),
                    sized(ConstantValue::Int(3)),
                    Same::Open,
                ),
                (boxed(n.clone()), boxed(ConstantValue::Int(3)), Same::Open),
                (
                    boxed(ConstantValue::Unknown),
                    boxed(ConstantValue::Int(3)),
                    Same::Open,
                ),
                (boxed(n), other, Same::No),
            ],
            &Facts::default(),
        );
    }

    /// TYPE-9, TYPE-16, GEN-3d, GEN-17: a form that waits for its type can
    /// come to another form.
    #[test]
    fn a_form_that_waits_is_open() {
        let t = parameter(0);
        let atomic = |of: &Type| Type::Atomic(Box::new(of.clone()));
        let member = Type::PackMember {
            pack: at(4),
            name: "Ps".to_string(),
            key: constant(value(2)),
            by_position: false,
            sequence: None,
        };
        check(
            &[
                (atomic(&t), atomic(&t), Same::Yes),
                (atomic(&t), int(), Same::Open),
                (atomic(&t), atomic(&set(int())), Same::Open),
                (atomic(&t), Type::nullable(parameter(1)), Same::Open),
                // No set is its own atomic, and no atomic of a set is an i64.
                (atomic(&t), set(int()), Same::No),
                (atomic(&set(t.clone())), int(), Same::No),
                (Type::delta(t.clone()), int(), Same::Open),
                (Type::delta(t.clone()), set(int()), Same::Open),
                (Type::delta(set(t.clone())), int(), Same::No),
                (Type::StripNull(Box::new(t.clone())), int(), Same::Open),
                (member.clone(), member.clone(), Same::Yes),
                (set(member.clone()), set(int()), Same::Open),
                (set(member), Type::list(int(), None), Same::No),
                (
                    function(vec![t.clone()], None),
                    function(vec![int()], None),
                    Same::Open,
                ),
                (
                    function(vec![t.clone()], None),
                    function(vec![t.clone()], None),
                    Same::Yes,
                ),
                (
                    function(vec![int()], None),
                    function(vec![float()], None),
                    Same::No,
                ),
                (
                    function(vec![int()], Some(t.clone())),
                    function(vec![float()], Some(int())),
                    Same::No,
                ),
                // GEN-1: a result parameter can stand for no result.
                (
                    function(vec![int()], Some(t)),
                    function(vec![int()], None),
                    Same::Open,
                ),
            ],
            &Facts::default(),
        );
    }

    /// GEN-10, GEN-30: a pack takes any number of places, and the elements on
    /// both sides of it keep theirs.
    #[test]
    fn a_pack_takes_any_number_of_places() {
        let pack = Type::Expansion {
            pack: at(4),
            pattern: Box::new(set(parameter(4))),
        };
        let pair = tuple(vec![int(), float()]);
        check(
            &[
                (tuple(vec![pack.clone()]), pair.clone(), Same::Open),
                (tuple(vec![pack.clone()]), tuple(vec![]), Same::Open),
                (tuple(vec![int(), pack.clone()]), pair.clone(), Same::Open),
                (tuple(vec![float(), pack.clone()]), pair.clone(), Same::No),
                (tuple(vec![pack.clone(), int()]), pair.clone(), Same::No),
                (
                    tuple(vec![int(), pack, float(), int()]),
                    pair.clone(),
                    Same::No,
                ),
                // The bare name of a pack is held as a type parameter is.
                (tuple(vec![parameter(0)]), pair.clone(), Same::Open),
                (tuple(vec![int()]), pair, Same::No),
            ],
            &Facts::default(),
        );
    }

    /// GEN-6d, NATIVE-2: a fixed parameter is a type or a value of its own.
    #[test]
    fn a_fixed_parameter_is_no_other_type() {
        let (t, u, n, m) = (parameter(0), parameter(1), value(2), value(3));
        let fixed = [at(0), at(2)];
        let facts = Facts {
            fixed: &fixed,
            equal: None,
        };
        check(
            &[
                (t.clone(), t.clone(), Same::Yes),
                (t.clone(), int(), Same::No),
                (t.clone(), u, Same::Open),
                (tuple(vec![t.clone()]), tuple(vec![int(), int()]), Same::No),
                // Its form is not known, so neither is that of its atomic.
                (Type::atomic(t), int(), Same::Open),
                (sized(n.clone()), sized(ConstantValue::Int(3)), Same::No),
                (sized(n.clone()), Type::list(int(), None), Same::No),
                (sized(n.clone()), sized(m), Same::Open),
                (sized(n.clone()), sized(sum(n, 1)), Same::Open),
            ],
            &facts,
        );
    }

    /// GEN-3, UNIT-13: two constants by themselves.
    #[test]
    fn constants_have_three_answers() {
        let (n, m, three) = (value(2), value(3), ConstantValue::Int(3));
        let fixed = [at(2)];
        for (left, right, open, held) in [
            (three.clone(), three.clone(), Same::Yes, Same::Yes),
            (three.clone(), ConstantValue::Int(4), Same::No, Same::No),
            (n.clone(), n.clone(), Same::Yes, Same::Yes),
            (n.clone(), m, Same::Open, Same::Open),
            (n.clone(), three.clone(), Same::Open, Same::No),
            (sum(n.clone(), 1), sum(n, 1), Same::Yes, Same::Yes),
            (ConstantValue::Unknown, three, Same::Open, Same::Open),
        ] {
            let (left, right) = (constant(left), constant(right));
            for (fixed, answer) in [(&[][..], open), (&fixed[..], held)] {
                let facts = Facts { fixed, equal: None };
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
            fixed: &[],
            equal: Some(&equal),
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
