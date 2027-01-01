//! What the parameters of a declaration stand for at one use, and the one way
//! to put it in their place (layer 6).
//!
//! ```text
//! a declared type, constant or signature --[Bindings::apply]--> the same for
//!                                                               this use
//! ```
//!
//! [`crate::substitution`] and [`PackTypes`] do the work. A caller of those
//! chooses the function that reads packs, or the one that answers a `type(e)`,
//! and gets [`Type::Unknown`] where the result would weigh too much, which
//! then fits any type. Here the use says once what it knows, and a result past
//! the bound is an `Err` (GEN-13d).
//!
//! Nothing applies here yet: each caller moves to it in a change of its own
//! (#5617).
#![cfg_attr(
    not(test),
    allow(dead_code, reason = "the callers move here one by one (#5617)")
)]

use hgl_diagnostics::Location;

use crate::pack_types::{PackTypes, project_signature};
use crate::program::Program;
use crate::substitution::{
    EqualConstants, Specialization, WEIGHT, bind_result, constant_weight, note_size_failure,
    size_failures,
};
use crate::types::{Argument, Constant, ConstantValue, Signature, Type};

/// An application past the weight that a type may have (GEN-10, GEN-13d).
/// What it would give is not known, and is not to be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooLarge;

/// What the parameters of a declaration stand for at one use.
///
/// `'a` is how long what it borrows lives: it is made for a use, and keeps
/// nothing.
#[derive(Clone, Copy)]
pub(crate) struct Bindings<'a> {
    /// Each parameter that has an argument, by where it is declared.
    arguments: &'a [(Location, &'a Argument)],
    /// The types of each pack (GEN-10, GEN-17).
    packs: Option<&'a PackTypes<'a>>,
    /// The constants that a `requires` says are the same (GEN-7).
    equal: Option<&'a EqualConstants>,
    /// The program that answers a `type(e)` in an instance (TYPE-18).
    program: Option<&'a Program>,
}

impl<'a> Bindings<'a> {
    /// The arguments of a use, with no packs. A `type(e)` keeps waiting.
    pub(crate) fn of(arguments: &'a [(Location, &'a Argument)]) -> Self {
        Self {
            arguments,
            packs: None,
            equal: None,
            program: None,
        }
    }

    /// With the types of its packs (GEN-10, GEN-17).
    pub(crate) fn with_packs(self, packs: &'a PackTypes<'a>) -> Self {
        // `..self` takes each field that is not written from `self`.
        Self {
            packs: Some(packs),
            ..self
        }
    }

    /// With the simplest of the constants that `equal` says are the same in
    /// the place of each in a result (GEN-7).
    pub(crate) fn with_equal(self, equal: &'a EqualConstants) -> Self {
        Self {
            equal: Some(equal),
            ..self
        }
    }

    /// As an instance of `program` has it: a `type(e)` that the arguments
    /// settle is answered (TYPE-18).
    pub(crate) fn in_instance(self, program: &'a Program) -> Self {
        Self {
            program: Some(program),
            ..self
        }
    }

    /// `ty` with the arguments in place. It is [`Type::Unknown`] where a pack
    /// has no member that it names, which is reported where it is written.
    pub(crate) fn apply(&self, ty: &Type) -> Result<Type, TooLarge> {
        self.bounded(|packs| self.place(ty, packs))
    }

    /// A generic argument with the arguments in place. The parameter that
    /// takes it can stand in a key, so a type keeps the key's parts that
    /// [`Bindings::apply`] leaves out (TYPE-25.7).
    pub(crate) fn apply_argument(&self, argument: &Argument) -> Result<Argument, TooLarge> {
        self.bounded(|packs| match argument {
            Argument::Type(ty) => {
                Argument::Type(packs.place_argument(ty, self.arguments, |ty| self.place(ty, packs)))
            }
            Argument::Constant(constant) => {
                Argument::Constant(self.place_constant(constant.clone(), packs))
            }
            Argument::NoResult => Argument::NoResult,
        })
    }

    /// `value` with the arguments in place, and what an operation then comes
    /// to worked out: `N + 1` with 2 for `N` is 3 (GEN-13). It is bounded as
    /// it is in a type.
    pub(crate) fn apply_constant(&self, value: &ConstantValue) -> Result<ConstantValue, TooLarge> {
        let constant = Constant {
            text: String::new(),
            value: value.clone(),
        };
        self.bounded(|packs| self.place_constant(constant, packs).value)
    }

    /// `signature` as this use has it. Its parameters have their arguments, so
    /// it has no generic ones, and no result where the use gives none (GEN-1).
    pub(crate) fn apply_signature(&self, signature: &Signature) -> Result<Signature, TooLarge> {
        let result = bind_result(signature.result.as_ref(), self.arguments);
        self.bounded(|packs| project_signature(signature, result, |ty| self.place(ty, packs)))
    }

    /// What `work` gives, with the packs of this use, or `Err` where a type
    /// was refused for its weight on the way. The functions below it give an
    /// unknown type there and count it ([`size_failures`]).
    fn bounded<T>(&self, work: impl FnOnce(&PackTypes<'_>) -> T) -> Result<T, TooLarge> {
        let before = size_failures();
        let given = match self.packs {
            Some(packs) => work(packs),
            None => work(&PackTypes::new(&[], &[])),
        };
        if size_failures() == before {
            Ok(given)
        } else {
            Err(TooLarge)
        }
    }

    /// The one order of the steps: arguments and packs, then the `type(e)`
    /// that they settle, then the equal constants.
    fn place(&self, ty: &Type, packs: &PackTypes<'_>) -> Type {
        let ty = self.projected(ty, packs);
        match self.equal {
            // Counted as the steps before it count theirs, for `bounded`.
            Some(equal) => equal.settled(ty).unwrap_or_else(|_| {
                note_size_failure();
                Type::Unknown
            }),
            None => ty,
        }
    }

    /// The steps of [`Bindings::place`] before the last. An equal constant
    /// already settles the key of a pack's member here: what a later step
    /// gives can name a pack of the place of the use, which is not this one.
    fn projected(&self, ty: &Type, packs: &PackTypes<'_>) -> Type {
        let ty = packs.project_equal(ty, self.arguments, self.equal);
        let ty = ty.unwrap_or(Type::Unknown);
        match self.program {
            Some(program) => program.resolve_instance_type(ty),
            None => ty,
        }
    }

    /// [`Bindings::place`] of a constant. A window's bound stands for any
    /// place in a type that holds one. Its weight is no part of the type's, so
    /// it is taken here (GEN-13d): before a type that is given is copied, first
    /// at least and then in the form that the constant takes, and again after,
    /// when each `type(e)` is answered.
    fn place_constant(&self, constant: Constant, packs: &PackTypes<'_>) -> Constant {
        let refused = |text| {
            note_size_failure();
            Constant {
                text,
                value: ConstantValue::Unknown,
            }
        };
        let text = constant.text.clone();
        if packs.constant_weight(&constant.value, self.arguments) > WEIGHT {
            return refused(text);
        }
        let holding = Type::RollingWindow {
            value: Box::new(Type::Signal),
            maximum: constant,
            minimum: None,
        };
        let weighs = packs.projected_bound_weight(&holding, self.arguments, self.equal);
        if weighs.is_some_and(|weighs| weighs > WEIGHT) {
            return refused(text);
        }
        let Type::RollingWindow { maximum, .. } = self.projected(&holding, packs) else {
            // No member that it names, or too much weight, which is counted.
            return Constant {
                text,
                value: ConstantValue::Unknown,
            };
        };
        if constant_weight(&maximum.value) > WEIGHT {
            return refused(maximum.text);
        }
        let Some(equal) = self.equal else {
            return maximum;
        };
        match equal.settled_constant(maximum.value) {
            Ok(value) => Constant {
                text: maximum.text,
                value,
            },
            Err(_) => refused(maximum.text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::{BinaryOperator, TypePackArgument};
    use crate::pack_types::MEMBER_COPIES;
    use crate::substitution::Equalities;
    use crate::tests::parts::{at, constant, input, int, parameter, value};
    use crate::tests::read_with_core;
    use crate::types::{Detail, GenericKind, GenericParameter, NamedKind, Scalar};

    fn next(value: ConstantValue) -> ConstantValue {
        let one = Box::new(ConstantValue::Int(1));
        ConstantValue::Binary(BinaryOperator::Add, Box::new(value), one)
    }

    fn sized(size: ConstantValue) -> Type {
        Type::list(parameter(0), Some(constant(size)))
    }

    /// GEN-2, GEN-13: a type and a constant take what their parameters stand
    /// for, and a parameter with no argument stays.
    #[test]
    fn arguments_take_the_place_of_parameters() {
        let (given, two) = (
            Argument::Type(int()),
            Argument::Constant(constant(ConstantValue::Int(2))),
        );
        let arguments = [(at(0), &given), (at(1), &two)];
        let bindings = Bindings::of(&arguments);
        let three = Type::list(int(), Some(constant(ConstantValue::Int(3))));
        for (ty, applied) in [
            (parameter(0), int()),
            (sized(next(value(1))), three),
            (parameter(2), parameter(2)),
        ] {
            assert_eq!(bindings.apply(&ty), Ok(applied));
        }
        let applied = bindings.apply_constant(&next(value(1))).unwrap();
        assert_eq!(constant(applied), constant(ConstantValue::Int(3)));
        // The constant given comes with the text that the use wrote.
        let written = Constant {
            text: "N".to_string(),
            value: value(1),
        };
        let Ok(Argument::Constant(applied)) = bindings.apply_argument(&Argument::Constant(written))
        else {
            panic!("a constant stays a constant");
        };
        assert_eq!(applied.text, "given");
        assert_eq!(applied, constant(ConstantValue::Int(2)));
        assert_eq!(
            bindings.apply_argument(&Argument::NoResult),
            Ok(Argument::NoResult)
        );
    }

    /// GEN-10, GEN-13d: a result past the bound is an error, in each form, and
    /// says nothing of the next one.
    #[test]
    fn a_result_past_the_bound_is_an_error() {
        let heavy = Argument::Type(Type::Tuple(vec![int(); 6_000]));
        let arguments = [(at(0), &heavy)];
        let bindings = Bindings::of(&arguments);
        let twice = Type::Tuple(vec![parameter(0), parameter(0)]);
        assert_eq!(bindings.apply(&twice), Err(TooLarge));
        assert_eq!(
            bindings.apply_argument(&Argument::Type(twice.clone())),
            Err(TooLarge)
        );
        let held = ConstantValue::Type(Box::new(twice.clone()));
        assert!(bindings.apply_constant(&held).is_err());
        let signature = Signature {
            generics: Vec::new(),
            parameters: Vec::new(),
            result: Some(twice),
            reference: false,
        };
        assert_eq!(bindings.apply_signature(&signature).err(), Some(TooLarge));
        assert_eq!(bindings.apply(&int()), Ok(int()));
    }

    /// GEN-10, GEN-13d: a type held as a value is bounded as it is by itself,
    /// and a constant by all that it holds.
    #[test]
    fn a_held_type_past_the_bound_is_an_error() {
        let heavy = Argument::Type(Type::Tuple(vec![int(); 4_000]));
        let arguments = [(at(0), &heavy)];
        let bindings = Bindings::of(&arguments);
        let held = |ty| ConstantValue::Type(Box::new(ty));
        let times = |count| Type::Tuple(vec![parameter(0); count]);
        let listed = |count| ConstantValue::List(vec![held(parameter(0)); count]);
        assert_eq!(bindings.apply(&times(3)), Err(TooLarge));
        for (value, fits) in [
            (held(times(1)), true),
            (held(times(2)), true),
            (held(times(3)), false),
            (listed(2), true),
            (listed(3), false),
            // Each tuple counts once, and what it holds once.
            (ConstantValue::List(vec![held(times(1)); 2]), true),
            (ConstantValue::List(vec![held(times(1)); 3]), false),
            // In the constant of a type that a constant holds.
            (held(tag(&held(times(2)))), true),
            (held(tag(&held(times(3)))), false),
        ] {
            assert_eq!(bindings.apply_constant(&value).is_ok(), fits);
            let argument = Argument::Constant(constant(value));
            assert_eq!(bindings.apply_argument(&argument).is_ok(), fits);
        }
    }

    /// GEN-10, GEN-13d, GEN-17: a pack counts in a constant where it stands
    /// there, whole or by a member, and nowhere else.
    #[test]
    fn a_pack_counts_where_a_constant_names_it() {
        let generics = [pack_parameter()];
        let heavy = Type::Tuple(vec![int(); 4_000]);
        let packs = [TypePackArgument::positional(0, vec![heavy])];
        let packs = PackTypes::new(&generics, &packs);
        let bindings = Bindings::of(&[]).with_packs(&packs);
        let held = |ty: Type| ConstantValue::Type(Box::new(ty));
        let times = |ty: Type, count| ConstantValue::List(vec![held(ty); count]);
        // Beside a tuple of `count` integers, in a list of 4,005 and `count`:
        // the list, two held types, and two tuples with what they hold.
        let beside = |count| {
            let wide = Type::Tuple(vec![int(); count]);
            ConstantValue::List(vec![held(member(ConstantValue::Int(0))), held(wide)])
        };
        let first = || member(ConstantValue::Int(0));
        for (value, fits) in [
            (times(Type::Tuple(vec![int(), int()]), 3), true),
            (times(Type::Tuple(vec![parameter(3)]), 2), true),
            (times(Type::Tuple(vec![parameter(3)]), 3), false),
            (times(first(), 2), true),
            (times(first(), 3), false),
            (times(first(), 4_999), false),
            (beside(WEIGHT - 4_005), true),
            (beside(WEIGHT - 4_004), false),
            (times(Type::Tuple(vec![first(), first()]), 2), false),
        ] {
            MEMBER_COPIES.set(0);
            assert_eq!(bindings.apply_constant(&value).is_ok(), fits);
            // TYPE-18: what is refused is refused before a member is copied.
            assert!(fits || MEMBER_COPIES.get() == 0);
        }
        // GEN-7: so is one whose key an equality settles.
        let mut read = Equalities::new();
        read.add(value(2), ConstantValue::Int(0), 10);
        let equal = read.follow();
        let bindings = bindings.with_equal(&equal);
        for (count, fits) in [(2, true), (4_999, false)] {
            MEMBER_COPIES.set(0);
            let listed = times(member(value(2)), count);
            assert_eq!(bindings.apply_constant(&listed).is_ok(), fits);
            assert!(fits || MEMBER_COPIES.get() == 0);
        }
    }

    /// GEN-13d, TYPE-9, TYPE-14, TYPE-16: a wrapper that comes to nothing does
    /// not count, whether an argument or a pack's member brings what it holds.
    #[test]
    fn a_constant_counts_in_the_form_it_takes() {
        let tuple = |count| Type::Tuple(vec![int(); count]);
        let nullable = |ty| Type::Nullable(Box::new(ty));
        let atomic = |ty| Type::Atomic(Box::new(ty));
        let delta = |ty| Type::Delta(Box::new(ty));
        let held = |ty: Type| ConstantValue::Type(Box::new(ty));
        let first = || member(ConstantValue::Int(0));
        let generics = [pack_parameter()];
        // What is given, what is written of it, and the weight of the result.
        for (given, of_argument, of_member, weighs) in [
            (
                nullable(tuple(4_000)),
                nullable(parameter(0)),
                nullable(first()),
                4_002,
            ),
            (
                atomic(tuple(4_000)),
                atomic(parameter(0)),
                atomic(first()),
                4_002,
            ),
            (
                atomic(tuple(4_000)),
                delta(parameter(0)),
                delta(first()),
                4_001,
            ),
        ] {
            let packs = [TypePackArgument::positional(0, vec![given.clone()])];
            let packs = PackTypes::new(&generics, &packs);
            let given = Argument::Type(given);
            let arguments = [(at(0), &given)];
            let bindings = Bindings::of(&arguments).with_packs(&packs);
            for written in [of_argument, of_member] {
                // The list, two held types and the other tuple weigh four more.
                let room = WEIGHT - weighs - 4;
                for (count, fits) in [(room, true), (room + 1, false)] {
                    let listed =
                        ConstantValue::List(vec![held(written.clone()), held(tuple(count))]);
                    MEMBER_COPIES.set(0);
                    assert_eq!(bindings.apply_constant(&listed).is_ok(), fits);
                    assert!(fits || MEMBER_COPIES.get() == 0);
                }
            }
        }
    }

    /// GEN-13d, TYPE-18: the wrappers inside a type that is given stay, so they
    /// count before it is copied. A member whose key is not known counts once.
    #[test]
    fn what_a_given_type_keeps_counts_before_it_is_copied() {
        let generics = [pack_parameter()];
        let nullable = Type::Tuple(vec![Type::Nullable(Box::new(int())); 2_400]);
        let types = vec![nullable.clone(), int(), int(), int()];
        let packs = [TypePackArgument::positional(0, types)];
        let packs = PackTypes::new(&generics, &packs);
        let given = Argument::Type(nullable);
        let arguments = [(at(0), &given)];
        let bindings = Bindings::of(&arguments).with_packs(&packs);
        let held = |ty: Type| ConstantValue::Type(Box::new(ty));
        for written in [parameter(0), member(ConstantValue::Int(0))] {
            for (count, fits) in [(2, true), (3, false), (4, false)] {
                MEMBER_COPIES.set(0);
                let listed = ConstantValue::List(vec![held(written.clone()); count]);
                assert_eq!(bindings.apply_constant(&listed).is_ok(), fits);
                assert!(fits || MEMBER_COPIES.get() == 0);
            }
        }
        // TYPE-25.7: a key keeps the key parts inside it, and no other place.
        let bond = Type::Named {
            widths: None,
            name: "Bond".to_string(),
            module: 0,
            declaration: 1,
            arguments: Vec::new(),
            kind: NamedKind::Struct,
        };
        let parts = Type::Tuple(vec![
            Type::Keyed(Box::new(bond), vec![".id".to_string()]);
            2_400
        ]);
        let types = [TypePackArgument::positional(0, vec![parts.clone()])];
        let keys = PackTypes::new(&generics, &types);
        let given = Argument::Type(parts);
        let arguments = [(at(0), &given)];
        let keyed = Bindings::of(&arguments).with_packs(&keys);
        let set = |ty| Type::Set(Box::new(ty));
        for written in [parameter(0), member(ConstantValue::Int(0))] {
            for (ty, count, fits) in [
                (set(written.clone()), 2, true),
                (set(written.clone()), 3, false),
                (set(written.clone()), 4, false),
                (written.clone(), 4, true),
                (written.clone(), 5, false),
                (
                    Type::Tuple(vec![set(written.clone()), written.clone()]),
                    1,
                    true,
                ),
                (Type::Tuple(vec![set(written.clone()), written]), 2, false),
            ] {
                MEMBER_COPIES.set(0);
                let listed = ConstantValue::List(vec![held(ty); count]);
                assert_eq!(keyed.apply_constant(&listed).is_ok(), fits);
                assert!(fits || MEMBER_COPIES.get() == 0);
            }
        }
        // `tuple<...tuple<Ps[N]>>`, once for each of four types.
        let pattern = Type::Tuple(vec![member(value(2))]);
        let spread = Type::Expansion {
            pack: at(3),
            pattern: Box::new(pattern.clone()),
        };
        let applied = bindings.apply_constant(&held(Type::Tuple(vec![spread])));
        let four = held(Type::Tuple(vec![pattern; 4]));
        assert_eq!(applied.map(constant), Ok(constant(four)));
    }

    /// `Tag<value>`.
    fn tag(value: &ConstantValue) -> Type {
        Type::Named {
            widths: None,
            name: "Tag".to_string(),
            module: 0,
            declaration: 0,
            arguments: vec![Argument::Constant(constant(value.clone()))],
            kind: NamedKind::Struct,
        }
    }

    /// `...Ps`, declared at 3.
    fn pack_parameter() -> GenericParameter {
        GenericParameter {
            name: "Ps".to_string(),
            at: at(3),
            kind: GenericKind::Pack {
                minimum: 0,
                maximum: None,
            },
            inferred_list_size: false,
            stated_types: None,
            result_only: false,
            keyed_by_name: false,
        }
    }

    /// `Ps[key]`.
    fn member(key: ConstantValue) -> Type {
        Type::PackMember {
            pack: at(3),
            name: "Ps".to_string(),
            key: constant(key),
            by_position: false,
            sequence: None,
        }
    }

    /// GEN-10, GEN-17: a pack spreads in a tuple and gives its members. A
    /// member that it does not have is not known, and is not past the bound.
    #[test]
    fn packs_spread_and_give_their_members() {
        let generics = [pack_parameter()];
        let types = vec![int(), Type::Scalar(Scalar::F64)];
        let packs = [TypePackArgument::positional(0, types.clone())];
        let packs = PackTypes::new(&generics, &packs);
        let bindings = Bindings::of(&[]).with_packs(&packs);
        for (ty, applied) in [
            (Type::Tuple(vec![parameter(3)]), Type::Tuple(types.clone())),
            (member(ConstantValue::Int(1)), types[1].clone()),
            (member(ConstantValue::Int(5)), Type::Unknown),
        ] {
            assert_eq!(bindings.apply(&ty), Ok(applied));
        }
    }

    /// GEN-7, GEN-17: a key that an equality settles gives its member, as the
    /// key itself does.
    #[test]
    fn an_equal_constant_gives_the_member_of_a_pack() {
        let generics = [pack_parameter()];
        let float = Type::Scalar(Scalar::F64);
        let packs = [TypePackArgument::positional(0, vec![int(), float.clone()])];
        let packs = PackTypes::new(&generics, &packs);
        for (key, given) in [(1, float), (5, Type::Unknown)] {
            let mut read = Equalities::new();
            read.add(value(2), ConstantValue::Int(key), 10);
            let equal = read.follow();
            let bindings = Bindings::of(&[]).with_packs(&packs).with_equal(&equal);
            assert_eq!(bindings.apply(&member(value(2))), Ok(given));
            // One that the pack does not have leaves the whole type unknown.
            let set = |ty| Type::Set(Box::new(ty));
            let written = bindings.apply(&set(member(ConstantValue::Int(key))));
            assert_eq!(bindings.apply(&set(member(value(2)))), written);
            // Another key still waits.
            assert_eq!(bindings.apply(&member(value(1))), Ok(member(value(1))));
        }
    }

    /// TYPE-25.7: an argument keeps the parts of a key, and a type outside a
    /// key does not.
    #[test]
    fn an_argument_keeps_the_parts_of_a_key() {
        let keyed = Type::Keyed(Box::new(int()), vec!["id".to_string()]);
        let given = Argument::Type(keyed);
        let arguments = [(at(0), &given)];
        let bindings = Bindings::of(&arguments);
        assert_eq!(bindings.apply(&parameter(0)), Ok(int()));
        let applied = bindings.apply_argument(&Argument::Type(parameter(0)));
        assert_eq!(applied, Ok(given.clone()));
    }

    /// GEN-1, GEN-2: a signature takes its arguments whole, and has no result
    /// where the use gives none.
    #[test]
    fn a_signature_takes_its_arguments() {
        let signature = Signature {
            generics: Vec::new(),
            parameters: vec![input(parameter(0))],
            result: Some(parameter(2)),
            reference: false,
        };
        let given = Argument::Type(int());
        for (result, expected) in [(&given, Some(int())), (&Argument::NoResult, None)] {
            let arguments = [(at(0), &given), (at(2), result)];
            let applied = Bindings::of(&arguments).apply_signature(&signature);
            let applied = applied.unwrap();
            assert_eq!(applied.parameters[0].ty, int());
            assert_eq!(applied.result, expected);
        }
    }

    /// GEN-7: a result has the simplest of the constants that are the same.
    #[test]
    fn equal_constants_are_placed_last() {
        let mut read = Equalities::new();
        read.add(value(2), next(value(1)), 10);
        let equal = read.follow();
        let given = Argument::Constant(constant(next(value(1))));
        let arguments = [(at(4), &given)];
        let bindings = Bindings::of(&arguments).with_equal(&equal);
        assert_eq!(bindings.apply(&sized(value(4))), Ok(sized(value(2))));
    }

    /// `Point(x: value)`.
    fn point(value: ConstantValue) -> ConstantValue {
        let of = Type::Named {
            widths: None,
            name: "Point".to_string(),
            module: 0,
            declaration: 1,
            arguments: Vec::new(),
            kind: NamedKind::Struct,
        };
        ConstantValue::Struct(Box::new(of), vec![("x".to_string(), value)])
    }

    /// GEN-7, UNIT-13: an equal constant takes its place in a field of a
    /// struct constant too, as it does in an element of a list.
    #[test]
    fn an_equal_constant_is_placed_in_a_struct_constant() {
        let mut read = Equalities::new();
        read.add(value(2), ConstantValue::Int(2), 10);
        let equal = read.follow();
        let bindings = Bindings::of(&[]).with_equal(&equal);
        let listed = |value| ConstantValue::List(vec![value]);
        let two = || ConstantValue::Int(2);
        for (written, placed) in [
            (listed(value(2)), listed(two())),
            (point(value(2)), point(two())),
            (point(next(value(2))), point(ConstantValue::Int(3))),
            (listed(point(value(2))), listed(point(two()))),
            (point(value(1)), point(value(1))),
        ] {
            let applied = bindings.apply_constant(&written).unwrap();
            assert_eq!(constant(applied), constant(placed));
        }
    }

    /// GEN-7, GEN-10: an equality that puts a constant in a part of itself has
    /// no simplest form. It is refused, and not read for ever.
    #[test]
    fn an_equal_constant_that_holds_itself_is_an_error() {
        let own = next(value(2));
        let mut read = Equalities::new();
        read.add(own.clone(), point(own.clone()), 10);
        let equal = read.follow();
        let bindings = Bindings::of(&[]).with_equal(&equal);
        assert!(bindings.apply_constant(&own).is_err());
        assert!(bindings.apply_constant(&value(2)).is_ok());
    }

    /// GEN-7, GEN-10: an equal constant that makes a result too heavy is an
    /// error too, and the type does not come back as it was written.
    #[test]
    fn an_equal_constant_past_the_bound_is_an_error() {
        let known = ConstantValue::List(vec![ConstantValue::Int(1); 100]);
        let mut read = Equalities::new();
        read.add(value(2), known.clone(), 300);
        let equal = read.follow();
        let bindings = Bindings::of(&[]).with_equal(&equal);
        // Each `Tag` weighs 102: one for itself, and 101 for its list.
        let holding = |count: usize, value: &ConstantValue| Type::Tuple(vec![tag(value); count]);
        let placed = bindings.apply(&holding(98, &value(2)));
        assert_eq!(placed, Ok(holding(98, &known)));
        assert_eq!(bindings.apply(&holding(99, &value(2))), Err(TooLarge));
    }

    /// TYPE-18: a `type(e)` takes the arguments, and waits while one of them
    /// is still open, in an instance too.
    #[test]
    fn a_type_query_takes_the_arguments() {
        let query = |ty: Type| ConstantValue::InstanceTypeQuery {
            at: at(4),
            bindings: vec![(at(0), Argument::Type(ty))],
        };
        let program = Program::default();
        let given = Argument::Type(parameter(2));
        let arguments = [(at(0), &given)];
        let bindings = Bindings::of(&arguments);
        for bindings in [bindings, bindings.in_instance(&program)] {
            let applied = bindings.apply_constant(&query(parameter(0))).unwrap();
            assert_eq!(constant(applied), constant(query(parameter(2))));
        }
    }

    /// TYPE-18: in an instance, a `type(e)` that the arguments settle is
    /// answered. Elsewhere it still waits with them.
    #[test]
    fn a_settled_type_query_is_answered_in_an_instance() {
        // Which `descriptor` is called waits for T, so the query does.
        let text = r#"struct Tag<const K: Type> { rank: i64 }
const fn values<T>() -> list<T> => []
operator descriptor<I, O>(input: I) -> O
impl const fn descriptor(input: list<i64>) -> bool => true
impl const fn descriptor(input: list<str>) -> str => ""
const fn probe<T>(v: T, a: Tag<type(descriptor(values<T>()))>) -> i64
    requires T in {i64, str} => 1
"#;
        read_with_core(
            text,
            || (),
            |program, diagnostics| {
                assert!(!diagnostics.has_errors(), "{diagnostics:?}");
                let module = program.module("m").unwrap();
                let Detail::Callable(signature) = &module.details[module.scope["probe"][0]] else {
                    panic!("probe is a function");
                };
                let written = &signature.parameters[1].ty;
                // The `K` of a `Tag<K>`.
                let kind = |ty: &Type| match ty {
                    Type::Named { arguments, .. } => match &arguments[..] {
                        [Argument::Constant(constant)] => constant.value.clone(),
                        _ => panic!("a tag has one constant"),
                    },
                    _ => panic!("{ty:?} is no tag"),
                };
                let waits = |value| matches!(value, ConstantValue::InstanceTypeQuery { .. });
                assert!(waits(kind(written)));
                for (given, answer) in [
                    (int(), Scalar::Bool),
                    (Type::Scalar(Scalar::Str), Scalar::Str),
                ] {
                    let given = Argument::Type(given);
                    let arguments = [(signature.generics[0].at, &given)];
                    let bindings = Bindings::of(&arguments);
                    assert!(waits(kind(&bindings.apply(written).unwrap())));
                    let answer = ConstantValue::Type(Box::new(Type::Scalar(answer)));
                    let bindings = bindings.in_instance(program);
                    let applied = kind(&bindings.apply(written).unwrap());
                    assert_eq!(constant(applied), constant(answer.clone()));
                    let applied = bindings.apply_constant(&kind(written)).unwrap();
                    assert_eq!(constant(applied), constant(answer));
                }
            },
        );
    }
}
