//! GEN-3, GEN-7: intersect listed operator results in the caller’s binding.

use super::RequirementSource;
use crate::declared::substitute_within;
use crate::program::{OperatorRef, Program};
use crate::type_values::TypeStorageLimit;
use crate::types::{Argument, Signature, Type};
use crate::values::fit::{placed, whole};
use crate::values::held::listed_output;
use crate::values::operands::SourceOperands;
use crate::values::reports::ResultOrigins;
use crate::values::requests::output_parameter;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// GEN-3, GEN-5c.5: keep the order of the first complete listing. With
/// no complete listing the result is unrestricted. An empty intersection
/// admits no result.
pub(in crate::values) fn intersect_results(
    sets: impl Iterator<Item = Vec<Type>>,
) -> Option<Vec<Type>> {
    sets.reduce(|mut common, set| {
        common.retain(|ty| set.contains(ty));
        common
    })
}

/// GEN-3, GEN-7: substitution can make symbolic alternatives equal.
/// An exhausted walk cannot establish an intersection (GEN-13).
pub(in crate::values) fn projected_results(
    program: &Program,
    sets: &[Vec<Type>],
    project: &impl Fn(&Type) -> Type,
) -> Result<Option<Vec<Type>>, TypeStorageLimit> {
    let mut projected = Vec::new();
    for set in sets {
        let mut types = Vec::new();
        for written in set {
            if let Some(ty) = listed_output(program, written, project)? {
                types.push(ty);
            }
        }
        projected.push(types);
    }
    Ok(intersect_results(projected.into_iter()))
}

/// GEN-7, GEN-10d, TYPE-9: the same flat arguments can put either i64 or
/// an atomic list in V. Only the latter creates a nested atomic field.
#[test]
fn replay_checks_each_inferred_split_of_a_listed_struct() {
    use crate::types::{Detail, NamedKind, Scalar, StructWidths};

    let program = crate::tests::analyse_callback(
        "module m\nstruct S<...As, V, ...Ps> {\n\
         left: tuple<...As>\nitem: atomic<V>\nright: tuple<...Ps>\n}\n",
    );
    let Detail::Struct(read) = &program.modules[0].details[0] else {
        panic!("expected S")
    };
    let at = read.generics[1].at;
    let parameter = Type::Parameter {
        name: "V".into(),
        at,
    };
    let split = |left, right| Type::Named {
        module: 0,
        declaration: 0,
        name: "S".into(),
        kind: NamedKind::Struct,
        widths: Some(StructWidths::inferred(0, Box::new([left, 1, right]))),
        arguments: vec![
            Argument::Type(Type::Scalar(Scalar::Bool)),
            Argument::Type(Type::Scalar(Scalar::I64)),
            Argument::Type(Type::atomic(Type::list(Type::Scalar(Scalar::I64), None))),
            Argument::Type(Type::Scalar(Scalar::Str)),
        ],
    };
    let valid = split(1, 2);
    let invalid = split(2, 1);
    let replay = |ty| {
        let argument = Argument::Type(ty);
        projected_results(&program, &[vec![parameter.clone()]], &|part| {
            substitute_within(part, &[(at, &argument)])
        })
        .unwrap()
    };
    assert_eq!(replay(valid.clone()), Some(vec![valid.clone()]));
    for pair in [[&valid, &invalid], [&invalid, &valid]] {
        assert_eq!(
            replay(Type::Tuple(pair.into_iter().cloned().collect())),
            Some(vec![])
        );
    }
}

impl Typer<'_> {
    /// The written and substituted result. An unknown member leaves the
    /// set incomplete. A known non-type leaves only the written type
    /// and is skipped (GEN-1a.3).
    pub(in crate::values) fn listed_type(
        &self,
        member: &SourceUse,
        map: &[(Location, &Argument)],
        own: &[Location],
    ) -> Result<Option<(&Type, Option<Type>)>, TypeStorageLimit> {
        if !member.source_type() {
            return Ok(None);
        }
        let Some(source) = self.env.program.written_of(member.owner, member.used) else {
            return Ok(None);
        };
        let written = &source.ty;
        let ty = listed_output(self.env.program, written, &|part| {
            placed(substitute_within(part, map), own)
        })?;
        if ty.as_ref().is_some_and(|ty| !whole(ty)) {
            return Ok(None);
        }
        Ok(Some((written, ty)))
    }

    /// The types an operator's requirement admits for its result, with
    /// the call's generic arguments `map` in place: for `operator
    /// convert<T, V, O>(value: V) -> O requires O in {T, result<T,
    /// error>}` called as `convert<f64>(count)`, an `f64` and a
    /// `result<f64, error>`. `None` when the operator states none, or
    /// one of them still names a generic parameter.
    ///
    /// The requirement is read where it is `O in {types}` for the bare
    /// parameter `O` the result is, alone or joined to others by `&&`:
    /// where several are so joined, the result is in every set.
    pub(in crate::values) fn result_intersection(
        &self,
        operator: OperatorRef,
        public: &Signature,
        map: &[(Location, &Argument)],
        own: &[Location],
        origins: Option<&mut ResultOrigins>,
    ) -> Result<Option<Vec<Type>>, TypeStorageLimit> {
        let sets = self.listed_sets(operator, public, map, own, origins)?;
        Ok(intersect_results(sets.into_iter()))
    }

    /// GEN-7: retain separate memberships for replay. Two alternatives
    /// that differ here can become equal once a caller's types are known.
    pub(in crate::values) fn listed_sets(
        &self,
        operator: OperatorRef,
        public: &Signature,
        map: &[(Location, &Argument)],
        own: &[Location],
        mut origins: Option<&mut ResultOrigins>,
    ) -> Result<Vec<Vec<Type>>, TypeStorageLimit> {
        let sets = self
            .result_memberships(operator, public)
            .unwrap_or_default();
        // An incomplete set contributes neither types nor origins.
        let mut complete = Vec::new();
        'sets: for set in &sets {
            let mut types = Vec::new();
            let mut slots = Vec::new();
            for member in set.parts() {
                let Some((written, ty)) = self.listed_type(&member, map, own)? else {
                    continue 'sets;
                };
                let Some(ty) = ty else { continue };
                if origins.is_some() {
                    slots.push(output_parameter(public, written));
                }
                types.push(ty);
            }
            if let Some(origins) = origins.as_deref_mut() {
                origins.record(&types, slots);
            }
            complete.push(types);
        }
        Ok(complete)
    }
}
