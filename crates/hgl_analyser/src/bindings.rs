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

use crate::pack_types::PackTypes;
use crate::program::Program;
use crate::substitution::{EqualConstants, Specialization, bind_result, size_failures};
use crate::types::{Argument, Constant, ConstantValue, Parameter, Signature, Type};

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
        self.bounded(|packs| Signature {
            generics: Vec::new(),
            parameters: (signature.parameters.iter())
                .map(|parameter| Parameter {
                    ty: self.place(&parameter.ty, packs),
                    ..parameter.clone()
                })
                .collect(),
            result: bind_result(signature.result.as_ref(), self.arguments)
                .map(|ty| self.place(ty, packs)),
            reference: signature.reference,
        })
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
        let ty = match self.program {
            Some(program) => packs.project_in_instance(program, ty, self.arguments),
            None => packs.project(ty, self.arguments).unwrap_or(Type::Unknown),
        };
        match self.equal {
            Some(equal) => equal.settled(ty),
            None => ty,
        }
    }

    /// [`Bindings::place`] of a constant. A window's bound stands for any
    /// place in a type that holds one.
    fn place_constant(&self, constant: Constant, packs: &PackTypes<'_>) -> Constant {
        let text = constant.text.clone();
        let holding = Type::RollingWindow {
            value: Box::new(Type::Signal),
            maximum: constant,
            minimum: None,
        };
        match self.place(&holding, packs) {
            Type::RollingWindow { maximum, .. } => maximum,
            _ => Constant {
                text,
                value: ConstantValue::Unknown,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;
    use crate::hir::{BinaryOperator, TypePackArgument};
    use crate::substitution::Equalities;
    use crate::types::{GenericKind, GenericParameter, Scalar};

    /// Where the parameter numbered `index` is declared.
    fn at(index: u32) -> Location {
        let file = SourceMap::new().add("m.hgl", "TNMPs").unwrap();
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
        let text = "given".to_string();
        Constant { text, value }
    }

    fn next(value: ConstantValue) -> ConstantValue {
        let one = Box::new(ConstantValue::Int(1));
        ConstantValue::Binary(BinaryOperator::Add, Box::new(value), one)
    }

    fn int() -> Type {
        Type::Scalar(Scalar::I64)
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

    /// GEN-10, GEN-17: a pack spreads in a tuple and gives its members. A
    /// member that it does not have is not known, and is not past the bound.
    #[test]
    fn packs_spread_and_give_their_members() {
        let generics = [GenericParameter {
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
        }];
        let types = vec![int(), Type::Scalar(Scalar::F64)];
        let packs = [TypePackArgument::positional(0, types.clone())];
        let packs = PackTypes::new(&generics, &packs);
        let bindings = Bindings::of(&[]).with_packs(&packs);
        let member = |position| Type::PackMember {
            pack: at(3),
            name: "Ps".to_string(),
            key: constant(ConstantValue::Int(position)),
            by_position: false,
            sequence: None,
        };
        for (ty, applied) in [
            (Type::Tuple(vec![parameter(3)]), Type::Tuple(types.clone())),
            (member(1), types[1].clone()),
            (member(5), Type::Unknown),
        ] {
            assert_eq!(bindings.apply(&ty), Ok(applied));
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
            parameters: vec![Parameter {
                name: "value".to_string(),
                at: at(4),
                configuration: false,
                constant: false,
                var: false,
                reference: false,
                ty: parameter(0),
                pack: None,
                pack_bounds: (0, None),
                has_default: false,
            }],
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
}
