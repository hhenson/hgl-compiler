//! Which pack a name denotes (FN-19), and a slice of one declared by
//! position, `xs[1:]` (FN-19d). Part of the typing pass ([`super`]).
//!
//! A slice is the pack of the entries the walk takes, and no value: nothing is
//! called or copied. Each entry is read as the parameter pack's own, under
//! the key it has there ([`PackSlice`]), so a hook lends and admits it as it
//! does an entry of the whole pack. [`super::slice_walks`] has the walk, and
//! [`super::slice_constants`] judges the slice.

use super::constants::INTEGER;
use super::read_state::{BoundPack, PackSlice};
use super::slice_walks::{Closed, Walk};
use super::written::WrittenSlice;
use super::{Typer, Written};
use crate::constant::ConstantSubstitution;
use crate::hir::{LocalId, PackInput, PackKey};
use crate::types::{Argument, ConstantValue, Detail, GenericParameter, Pack, Parameter, Type};

impl<'a> Typer<'a> {
    /// Whether a name denotes a parameter pack or a computed pack binding.
    pub(super) fn names_pack(&self, local: LocalId) -> bool {
        self.flow.bound_packs().contains_key(&local) || self.parameter_pack(local).is_some()
    }

    /// A pack parameter is the local for that exact lexical declaration.
    pub(super) fn parameter_pack(&self, local: LocalId) -> Option<&'a Parameter> {
        let parameter = self.env.signature.parameters.get(local)?;
        (self.flow.locals()[local].at == parameter.at && parameter.pack.is_some())
            .then_some(parameter)
    }

    /// FN-19, GEN-17: substitution can erase the type pack's name from
    /// an instance parameter. Recover it only for the same lexical input.
    pub(super) fn declared_type_pack(&self, local: LocalId) -> Option<&'a GenericParameter> {
        let Detail::Callable(signature) =
            self.env.module.details.get(self.env.declaration_index()?)?
        else {
            return None;
        };
        let parameter = signature.parameters.get(local)?;
        if self.env.signature.parameters.get(local)?.at != parameter.at {
            return None;
        }
        let slot = parameter.type_pack(&signature.generics)?;
        signature.generics.get(slot)
    }

    /// The owning parameter or comprehension, through any `let` binding.
    pub(super) fn pack_origin(&self, local: LocalId) -> LocalId {
        match self.flow.bound_packs().get(&local) {
            Some(BoundPack::Alias(origin)) => *origin,
            _ => local,
        }
    }

    /// The pack `node` names, or slices, through any grouping and any slice
    /// between. `None` where it is no pack.
    pub(super) fn pack_named(&self, node: Written<'_>) -> Option<LocalId> {
        let mut root = node.ungrouped();
        while root.slices() {
            root = WrittenSlice::brackets(root)?.base.ungrouped();
        }
        self.local_use(root).filter(|&local| self.names_pack(local))
    }

    /// Whether `node` is written as a slice of a pack, whatever kind of pack.
    pub(super) fn slices_a_pack(&self, node: Written<'_>) -> bool {
        node.ungrouped().slices() && self.pack_named(node).is_some()
    }

    /// The slice of a parameter pack that `node` is: one written there, or
    /// the name of one that a `let` binds. `None` for a whole pack, and for
    /// what has no slice. Reports nothing ([`Typer::check_pack_slice`]).
    pub(super) fn sliced_pack(&self, node: Written<'_>) -> Option<PackSlice> {
        let node = node.ungrouped();
        if !node.slices() {
            let origin = self.pack_origin(self.local_use(node)?);
            return match self.flow.bound_packs().get(&origin) {
                Some(BoundPack::Slice(slice)) => Some(slice.clone()),
                _ => None,
            };
        }
        let written = WrittenSlice::brackets(node)?;
        let base = match self.sliced_pack(written.base) {
            Some(slice) => slice,
            None => self.whole_pack(written.base)?,
        };
        let walk = self.known_walk(&written);
        let extent = walk.map_or((0, base.extent.1), |walk| walk.extent(base.extent));
        let taken = base.taken.and_then(|entries| {
            let walk = walk?;
            let taken = walk.taken(i64::try_from(entries.len()).ok()?);
            let entry = |position| entries.get(usize::try_from(position).ok()?).copied();
            taken.positions().map(entry).collect()
        });
        Some(PackSlice {
            origin: base.origin,
            taken,
            extent,
        })
    }

    /// Every entry of the pack declared by position that `node` names. Its
    /// keys are known only in an instance (GEN-7).
    pub(super) fn whole_pack(&self, node: Written<'_>) -> Option<PackSlice> {
        let origin = self.pack_origin(self.local_use(node.ungrouped())?);
        if !self.sliced_parameter(origin) {
            return None;
        }
        let taken = self.env.inputs.pack_inputs.map(|inputs| {
            let entries = inputs.values.iter().enumerate();
            entries
                .filter(|(_, input)| input.parameter == origin)
                .map(|(position, _)| position)
                .collect()
        });
        let generics = &self.env.signature.generics;
        let extent = super::unification::pack_bounds(self.parameter_pack(origin)?, generics, None);
        Some(PackSlice {
            origin,
            taken,
            extent,
        })
    }

    /// The walk of the brackets `written`, where this pass or instance gives
    /// each of its parts a constant. Reports nothing.
    pub(super) fn known_walk(&self, written: &WrittenSlice<'_>) -> Option<Walk> {
        let nullable = Type::Nullable(Box::new(INTEGER.clone()));
        let constant = |part: Written<'_>, ty: &Type| {
            let read = self.read_present(part, ty).ok()?;
            Some(self.in_this_pass(&read))
        };
        let end = |part: Option<Written<'_>>| {
            let Some(part) = part else {
                return Some(None);
            };
            match constant(part, &nullable)? {
                ConstantValue::Null => Some(None),
                ConstantValue::Int(end) => Some(Some(end)),
                _ => None,
            }
        };
        let step = match written.step.map(|step| constant(step, INTEGER)) {
            None => 1,
            Some(Some(ConstantValue::Int(step))) if step != 0 => step,
            Some(_) => return None,
        };
        Some(Walk {
            begin: end(written.begin)?,
            end: end(written.end)?,
            step,
            closed: Closed::BRACKETS,
        })
    }

    /// The constant that a key a pack's pass binds, or a generic value
    /// parameter this instance is given, has in `value` (FN-19, GEN-7).
    pub(super) fn in_this_pass(&self, value: &ConstantValue) -> ConstantValue {
        value.substituted(&|at| {
            let mut given = self.env.instance().iter().chain(self.flow.bound());
            given.find_map(|(declared, given)| match given {
                Argument::Constant(given) if *declared == at => Some(given.value.clone()),
                _ => None,
            })
        })
    }

    /// The parameter pack that the entries of `node` are of: the one it
    /// slices, or the pack behind the name it is.
    pub(super) fn pack_entries_of(&self, node: Written<'_>) -> Option<LocalId> {
        match self.sliced_pack(node) {
            Some(slice) => Some(slice.origin),
            None => Some(self.pack_origin(self.local_use(node.ungrouped())?)),
        }
    }

    /// Whether `pack` is a parameter pack declared by position, the only
    /// kind that has slices (FN-19d, condition 5).
    fn sliced_parameter(&self, pack: LocalId) -> bool {
        self.parameter_pack(pack)
            .is_some_and(|parameter| parameter.pack == Some(Pack::Positional))
    }
}

impl PackSlice {
    /// The slice's entries, each its key in the slice, counted from 0, and
    /// the entry of `inputs`, the instance's, that it is. None until an
    /// instance says them.
    pub(super) fn entries<'i>(
        &self,
        inputs: &'i [PackInput],
    ) -> impl Iterator<Item = (PackKey, &'i PackInput)> {
        (self.taken.iter().flatten().enumerate())
            .map(|(place, &entry)| (PackKey::Position(place), &inputs[entry]))
    }
}
