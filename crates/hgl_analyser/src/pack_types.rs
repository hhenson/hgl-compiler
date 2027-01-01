//! Project the written types of declarations using the generic packs
//! that specialize them (layer 6).

use std::cell::{Cell, RefCell};

use hgl_diagnostics::Location;
use hgl_source::Span;

pub(crate) use crate::declared::type_pack_bounds;
use crate::declared::{substitute_storage_members, weight};
use crate::hir::{PackKey, ReflectedInputs, TypePackArgument, resolve_index};
use crate::program::Program;
use crate::substitution::{
    EqualConstants, Replacement, Specialization, TypePart, expand_argument_pattern, for_each_part,
    place_pack_keys, projected_constant_weight, substituted_constant_weight,
};
use crate::types::{
    Argument as GenericArgument, Constant, ConstantValue, Detail, GenericParameter, NamedKind,
    PackPositions, Parameter, Signature, Type,
};

/// GEN-17a: whether the positions in `keys` count the names before them, as
/// those of inputs that a function type does not name do. Only for a pack
/// that values or a tuple captured, which has no record of its reflection:
/// the keys `a, 1` prove it, and `0` after a name that was taken does not.
fn counts_names(keys: &[PackKey]) -> bool {
    keys.iter()
        .enumerate()
        .skip_while(|(_, key)| matches!(key, PackKey::Position(_)))
        .any(|(index, key)| *key == PackKey::Position(index))
}

/// The position after the last one in `keys`, 0 where all are names.
fn next_position(keys: &[PackKey]) -> usize {
    let positions = keys.iter().filter_map(|key| match key {
        PackKey::Position(position) => Some(position + 1),
        PackKey::Name(_) => None,
    });
    positions.max().unwrap_or(0)
}

#[cfg(test)]
thread_local! {
    /// How many members of packs a projection has copied.
    pub(crate) static MEMBER_COPIES: Cell<usize> = const { Cell::new(0) };
}

/// Small types that are projected in the place of those that a use gives, to
/// weigh what the projection makes before a given type is copied (GEN-13d).
#[derive(Default)]
struct StandIns {
    /// How much of a type the marker in each stand-in counts for. A marker is
    /// a parameter that is declared nowhere.
    weights: Vec<Replacement>,
}

impl StandIns {
    /// What stands for `ty`, given for the parameter declared at `at`. It keeps
    /// what decides the form that a type around it takes: the wrappers outside,
    /// which can merge with those (TYPE-9, TYPE-14, TYPE-16), and the kind of
    /// what they hold. Where `ty` loses key parts outside a key, so does the
    /// stand-in, and it weighs what `ty` does in either place (TYPE-25.7).
    fn of(&mut self, ty: &Type, at: Location) -> Type {
        match ty {
            Type::Nullable(inner) => Type::Nullable(Box::new(self.of(inner, at))),
            Type::Atomic(inner) => Type::Atomic(Box::new(self.of(inner, at))),
            Type::Delta(inner) => Type::Delta(Box::new(self.of(inner, at))),
            Type::StripNull(inner) => Type::StripNull(Box::new(self.of(inner, at))),
            Type::Keyed(inner, parts) => Type::Keyed(Box::new(self.of(inner, at)), parts.clone()),
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => Type::RollingWindow {
                value: Box::new(self.of(value, at)),
                maximum: maximum.clone(),
                minimum: minimum.clone(),
            },
            // The place of a pack among others is read from these.
            Type::Parameter { .. } | Type::Expansion { .. } | Type::PackMember { .. } => ty.clone(),
            small if weight(small) == 1 => small.clone(),
            Type::Tuple(_) => Type::Tuple(vec![self.marker(ty, 1, at)]),
            // Each of these is its own atomic and its own delta.
            Type::Result { .. }
            | Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            } => Type::Result {
                value: Box::new(self.marker(ty, 2, at)),
                error: Box::new(Type::Error),
            },
            // A list loses the key parts of its element, as a set does not.
            _ => Type::list(self.marker(ty, 1, at), None),
        }
    }

    /// The marker for `ty` in a stand-in whose other parts weigh `beside`. One
    /// key's parts around it stand for all those that `ty` can lose.
    fn marker(&mut self, ty: &Type, beside: usize, at: Location) -> Type {
        let number = u32::try_from(self.weights.len()).unwrap_or(u32::MAX);
        // No name has an empty span, so no parameter is declared here.
        let at = Location::new(at.file, Span::empty(number));
        let (in_key, lost) = (weight(ty).saturating_sub(beside), key_parts(ty));
        self.weights.push(Replacement {
            at,
            weight: in_key.saturating_sub(lost),
            in_key: (lost != 0).then_some(in_key),
        });
        let marker = Type::Parameter {
            name: String::new(),
            at,
        };
        if lost == 0 {
            marker
        } else {
            Type::Keyed(Box::new(marker), Vec::new())
        }
    }

    /// `pack` with a stand-in for each of its types. The fixed inputs before a
    /// reflected pack are in no type that is projected.
    fn of_pack(&mut self, pack: &TypePackArgument, at: Location) -> TypePackArgument {
        TypePackArgument {
            parameter: pack.parameter,
            types: pack.types.iter().map(|ty| self.of(ty, at)).collect(),
            infer_from_arguments: pack.infer_from_arguments,
            bounds_judged: pack.bounds_judged,
            forwarded_from: pack.forwarded_from,
            tuple_sources: pack.tuple_sources.clone(),
            reflected: pack.reflected.as_ref().map(|inputs| ReflectedInputs {
                fixed: inputs.fixed,
                prefix: Vec::new(),
                numbered_by_place: inputs.numbered_by_place,
                forwarded: inputs.forwarded.clone(),
            }),
            keys: pack.keys.clone(),
            keys_from_arguments: pack.keys_from_arguments,
            key_source: pack.key_source,
            pending_keys: pack.pending_keys.clone(),
        }
    }
}

/// TYPE-25.7: how many keys with parts [`Type::without_key_parts`] takes off
/// in `ty`.
fn key_parts(ty: &Type) -> usize {
    match ty {
        Type::Keyed(inner, _) => 1 + key_parts(inner),
        Type::Tuple(elements) => elements.iter().map(key_parts).sum(),
        Type::List { element: inner, .. }
        | Type::Nullable(inner)
        | Type::Dict { value: inner, .. } => key_parts(inner),
        Type::Result { value, error } => key_parts(value) + key_parts(error),
        _ => 0,
    }
}

/// Generic type packs read in the scope of one specialization.
pub(crate) struct PackTypes<'p> {
    packs: Vec<(Location, &'p TypePackArgument)>,
    /// Parallel to `packs`: true where the pack was declared by position
    /// (GEN-17a, condition 5), so negative indices count from the end.
    positional: Vec<bool>,
    /// GEN-10d: a length trial can supply the ordered types of a named
    /// pack before it knows the keys used for member lookup.
    sequences: &'p [TypePackArgument],
    heaviest: usize,
    sequence_weight: usize,
}

impl<'p> PackTypes<'p> {
    /// The lexical declaration and concrete pack of each generic slot.
    pub(crate) fn bindings(&self) -> &[(Location, &'p TypePackArgument)] {
        &self.packs
    }

    /// Match resolved packs to their declarations, by generic slot.
    pub(crate) fn new(generics: &[GenericParameter], packs: &'p [TypePackArgument]) -> Self {
        Self::with_sequences(generics, packs, &[])
    }

    /// GEN-10d, GEN-17a: use the trial's sequences for expansions and
    /// the original packs for lookups by key.
    pub(crate) fn with_sequences(
        generics: &[GenericParameter],
        packs: &'p [TypePackArgument],
        sequences: &'p [TypePackArgument],
    ) -> Self {
        let mut bound = Vec::new();
        let mut positional = Vec::new();
        for pack in packs {
            if let Some(generic) = generics.get(pack.parameter) {
                bound.push((generic.at, pack));
                positional.push(!generic.keyed_by_name);
            }
        }
        Self {
            packs: bound,
            sequences,
            positional,
            heaviest: packs
                .iter()
                .flat_map(|pack| &pack.types)
                .map(weight)
                .max()
                .unwrap_or(1),
            sequence_weight: packs
                .iter()
                .chain(sequences)
                .map(|pack| {
                    pack.types
                        .iter()
                        .fold(1usize, |sum, ty| sum.saturating_add(weight(ty)))
                })
                .max()
                .unwrap_or(1),
        }
    }

    /// Put the enclosing compile-time inputs into a passed-on pack (GEN-17).
    pub(crate) fn place_forwarded(&self, pack: &mut TypePackArgument) {
        // GEN-17a: an equality can settle the types before the caller
        // supplies the keys. Do not append those types a second time.
        if let Some(source) = pack.key_source
            && let Some((_, given)) = self.packs.iter().find(|(at, _)| *at == source)
            && (given.forwarded_from.is_none() || !given.tuple_sources.is_empty())
        {
            pack.keys.clone_from(&given.keys);
            pack.key_source = given.key_source;
            pack.pending_keys.clone_from(&given.pending_keys);
            pack.keys_from_arguments = given.keys_from_arguments;
        }
        if !pack.tuple_sources.is_empty() {
            let sources = std::mem::take(&mut pack.tuple_sources);
            let mut unresolved = Vec::new();
            let mut types = Vec::new();
            for ty in std::mem::take(&mut pack.types) {
                // GEN-30: `...list<Us>` takes the pattern for each of the
                // types the source supplies.
                let (source, pattern) = match &ty {
                    Type::Parameter { at, .. } if sources.contains(at) => (Some(*at), None),
                    Type::Expansion { pack: at, pattern } if sources.contains(at) => {
                        (Some(*at), Some(pattern.as_ref().clone()))
                    }
                    _ => (None, None),
                };
                let supplied = source.and_then(|source| {
                    self.packs
                        .iter()
                        .find(|(at, _)| *at == source)
                        .map(|(_, given)| *given)
                });
                if let Some(given) = supplied
                    && (given.forwarded_from.is_none() || !given.tuple_sources.is_empty())
                {
                    match (&pattern, source) {
                        (Some(pattern), Some(source)) => types.extend(
                            given
                                .types
                                .iter()
                                .map(|each| expand_argument_pattern(pattern, source, each)),
                        ),
                        _ => types.extend(given.types.iter().cloned()),
                    }
                    for source in &given.tuple_sources {
                        if !unresolved.contains(source) {
                            unresolved.push(*source);
                        }
                    }
                } else {
                    if let Some(source) = source
                        && !unresolved.contains(&source)
                    {
                        unresolved.push(source);
                    }
                    types.push(ty);
                }
            }
            // GEN-32 (proposed): keys a named pack took from the call keep
            // their names once the source gives as many types.
            if !pack.keys_from_arguments && pack.keys.len() != types.len() {
                pack.keys = (0..types.len())
                    .map(crate::hir::PackKey::Position)
                    .collect();
            }
            pack.types = types;
            pack.forwarded_from = unresolved.first().copied();
            pack.tuple_sources = unresolved;
            return;
        }
        let Some(source) = pack.forwarded_from else {
            return;
        };
        if let Some((_, given)) = self.packs.iter().find(|(at, _)| *at == source) {
            if let (Some(receiving), Some(original)) = (&mut pack.reflected, &given.reflected) {
                // The original fixed inputs and the reflected suffix are
                // one sequence. GEN-17 takes the suffix left by this template.
                // GEN-17a: number what is left as a direct reflection does,
                // after the fixed inputs are taken. An input with no name
                // has its place among all that are left. An entry of the
                // function's own pack has its place among those entries.
                let by_place = original.numbered_by_place;
                let suffix = given.keys.iter().map(|key| match key {
                    PackKey::Position(_) if by_place => None,
                    key => Some(key.clone()),
                });
                let mut inputs = (original.prefix.iter().cloned())
                    .chain(suffix.zip(given.types.iter().cloned()));
                receiving.numbered_by_place = by_place;
                receiving.prefix = inputs.by_ref().take(receiving.fixed).collect();
                let mut entries = 0;
                (pack.keys, pack.types) = inputs
                    .enumerate()
                    .map(|(place, (key, ty))| {
                        let key = match key {
                            Some(name @ PackKey::Name(_)) => name,
                            _ if by_place => PackKey::Position(place),
                            _ => {
                                entries += 1;
                                PackKey::Position(entries - 1)
                            }
                        };
                        (key, ty)
                    })
                    .unzip();
            } else {
                if let Some(receiving) = &mut pack.reflected {
                    receiving.numbered_by_place |= counts_names(&given.keys);
                }
                // GEN-17a: two entries never have one position.
                let before = next_position(&pack.keys);
                pack.keys.extend(given.keys.iter().map(|key| match key {
                    PackKey::Position(position) => PackKey::Position(position + before),
                    name @ PackKey::Name(_) => name.clone(),
                }));
                pack.types.extend(given.types.iter().cloned());
            }
            pack.forwarded_from = given.forwarded_from;
        }
    }

    /// Specialize a written type, including its GEN-17 member types. A
    /// type pack expands in a struct application's arguments, as in
    /// `Packed<bool, ...Ts, A>`, as it does in a tuple's elements (GEN-10d).
    pub(crate) fn project(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
    ) -> Result<Type, MemberFault> {
        self.project_equal(ty, map, None)
    }

    /// [`PackTypes::project`], where `equal` settles the key of a member that
    /// `ty` names: `Ps[N]` under `requires N == 1` is `Ps[1]` (GEN-7, GEN-17).
    /// Only the key of a member that is looked up is replaced.
    pub(crate) fn project_equal(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
        equal: Option<&EqualConstants>,
    ) -> Result<Type, MemberFault> {
        let (ty, faults) = self.project_in(ty, map, &[], false, equal);
        faults.into_iter().next().map_or(Ok(ty), Err)
    }

    /// GEN-10, GEN-13d, TYPE-18: how much the bound of the window `holding`
    /// weighs as [`PackTypes::project_equal`] gives it. No argument and no type
    /// of a pack is copied: a stand-in of each is projected, which is small and
    /// takes the same form. `None` where the projection gives no window.
    pub(crate) fn projected_bound_weight(
        &self,
        holding: &Type,
        map: &[(Location, &GenericArgument)],
        equal: Option<&EqualConstants>,
    ) -> Option<usize> {
        #[cfg(test)]
        let copies = MEMBER_COPIES.get();
        let mut stand_ins = StandIns::default();
        let packs: Vec<_> = (self.packs.iter())
            .map(|(at, pack)| stand_ins.of_pack(pack, *at))
            .collect();
        // The declaration only says which file the markers are in.
        let sequences: Vec<_> = (self.packs.first().into_iter())
            .flat_map(|(at, _)| self.sequences.iter().map(move |pack| (*at, pack)))
            .map(|(at, pack)| stand_ins.of_pack(pack, at))
            .collect();
        let arguments: Vec<_> = (map.iter())
            .map(|(at, argument)| match argument {
                GenericArgument::Type(ty) => Some(GenericArgument::Type(stand_ins.of(ty, *at))),
                GenericArgument::Constant(_) | GenericArgument::NoResult => None,
            })
            .collect();
        let map: Vec<_> = (map.iter().zip(&arguments))
            .map(|((at, argument), stand_in)| (*at, stand_in.as_ref().unwrap_or(*argument)))
            .collect();
        let light = PackTypes {
            packs: (self.packs.iter().zip(&packs))
                .map(|((at, _), pack)| (*at, pack))
                .collect(),
            positional: self.positional.clone(),
            sequences: &sequences,
            heaviest: self.heaviest,
            sequence_weight: self.sequence_weight,
        };
        let (projected, _) = light.project_in(holding, &map, &[], false, equal);
        // A stand-in is no copy of a member.
        #[cfg(test)]
        MEMBER_COPIES.set(copies);
        match projected {
            Type::RollingWindow { maximum, .. } => Some(projected_constant_weight(
                &maximum.value,
                false,
                &stand_ins.weights,
            )),
            _ => None,
        }
    }

    /// GEN-10, GEN-13d: how much `value` weighs with `map` and the packs in
    /// place, before that is made ([`substituted_constant_weight`]).
    pub(crate) fn constant_weight(
        &self,
        value: &ConstantValue,
        map: &[(Location, &GenericArgument)],
    ) -> usize {
        substituted_constant_weight(value, map, &|at| {
            let (_, pack) = self.packs.iter().find(|(declared, _)| *declared == at)?;
            let mut views = self.sequences.iter();
            let view = views.find(|view| view.parameter == pack.parameter);
            Some(view.unwrap_or(pack).expanded_types())
        })
    }

    /// `ty` as an instance has it, the arguments of `map` and the packs in
    /// place: `Unknown` where a pack has no such member.
    pub(crate) fn project_in_instance(
        &self,
        program: &Program,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
    ) -> Type {
        program.resolve_instance_type(self.project(ty, map).unwrap_or(Type::Unknown))
    }

    /// `signature` as its instance for `generics` has it, `map` giving each
    /// by the place of its parameter (GEN-2). The instance is read with it,
    /// and a call that passes the function on selects by it (FN-17, GEN-7).
    pub(crate) fn signature_in_instance(
        &self,
        program: &Program,
        signature: &Signature,
        generics: &[GenericArgument],
        map: &[(Location, &GenericArgument)],
    ) -> Signature {
        project_signature(signature, signature.result_at_call(generics), |ty| {
            self.project_in_instance(program, ty, map)
        })
    }

    /// TYPE-25.7: `ty`, a generic argument or a type of a pack, as `place`
    /// gives it. The parameter that takes it can stand in a key, so it keeps
    /// the parts that an argument in `map` or a pack of the instance brings.
    pub(crate) fn place_argument(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
        place: impl FnOnce(&Type) -> Type,
    ) -> Type {
        if !self.brings_key_parts(map) {
            return place(ty);
        }
        match place(&Type::Set(Box::new(ty.clone()))) {
            Type::Set(argument) => *argument,
            _ => Type::Unknown,
        }
    }

    /// TYPE-25.7: whether an argument in `map` or a pack has the parts of a key.
    pub(crate) fn brings_key_parts(&self, map: &[(Location, &GenericArgument)]) -> bool {
        let keyed = |ty: &Type| ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false);
        map.iter()
            .any(|(_, argument)| matches!(argument, GenericArgument::Type(ty) if keyed(ty)))
            || (self.packs.iter())
                .flat_map(|(_, pack)| pack.types_with_prefix())
                .any(keyed)
    }

    /// Specialize a written type as [`PackTypes::project`] does, with
    /// each member its pack has not left unknown, and every such fault,
    /// in written order (GEN-17). A member of a pack in `unresolved` is
    /// unknown too, and a type that spreads one is not known at all.
    pub(crate) fn project_known(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
        unresolved: &[Location],
    ) -> (Type, Vec<MemberFault>) {
        self.project_in(ty, map, unresolved, false, None)
    }

    /// GEN-10, GEN-17b, FN-17b: an open pack leaves its members
    /// unknown but its expansion written in place. A tuple containing
    /// the expansion is still a tuple when checking a callback.
    pub(crate) fn project_template(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
        open: &[Location],
    ) -> (Type, Vec<MemberFault>) {
        self.project_in(ty, map, open, true, None)
    }

    /// [`PackTypes::project_known`]. A pack expands in a struct
    /// application's arguments as in a tuple's elements (GEN-10d).
    fn project_in(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
        unresolved: &[Location],
        template: bool,
        equal: Option<&EqualConstants>,
    ) -> (Type, Vec<MemberFault>) {
        let faults = RefCell::new(Vec::new());
        let member = |at, name: &str, key: &Constant, by_position: bool| {
            if unresolved.contains(&at) {
                return Some(Type::Unknown);
            }
            let (index, (_, pack)) = self
                .packs
                .iter()
                .enumerate()
                .find(|(_, (declared, _))| *declared == at)?;
            let settled = equal
                .and_then(|equal| equal.settled_constant(key.value.clone()).ok())
                .map(|value| Constant {
                    text: key.text.clone(),
                    value,
                });
            let key = settled.as_ref().unwrap_or(key);
            let fault_here = match &key.value {
                ConstantValue::Str(_) | ConstantValue::Int(_) => {
                    let found = if by_position {
                        let negative = matches!(key.value, ConstantValue::Int(pos) if pos < 0);
                        if negative && pack.forwarded_from.is_some() {
                            None
                        } else {
                            pack.positional_element(&key.value)
                        }
                    } else {
                        let positional = self.positional[index] && pack.forwarded_from.is_none();
                        pack.member_at(&key.value, positional)
                    };
                    if let Some(ty) = found {
                        #[cfg(test)]
                        MEMBER_COPIES.set(MEMBER_COPIES.get() + 1);
                        return Some(ty.clone());
                    }
                    if pack.forwarded_from.is_some() {
                        return None;
                    }
                    // GEN-17a/b: defer only if the instance could supply
                    // this key. A stated tuple already fixes the width.
                    if !by_position && pack.keys_pending() {
                        let asked = match key.value {
                            ConstantValue::Int(i) if self.positional[index] => {
                                resolve_index(i, pack.types.len()).map(PackKey::Position)
                            }
                            _ => PackKey::from_constant(&key.value),
                        };
                        if asked.is_some_and(|key| pack.pending_membership(&key) != Some(false)) {
                            return None;
                        }
                    }
                    MemberFault::Missing {
                        pack: name.to_string(),
                        key: key.clone(),
                    }
                }
                ConstantValue::Unknown
                | ConstantValue::Unevaluated
                | ConstantValue::Parameter { .. }
                | ConstantValue::Named { .. }
                | ConstantValue::Octets { .. }
                | ConstantValue::Constructed { .. }
                | ConstantValue::Field(..)
                | ConstantValue::Entry(..)
                | ConstantValue::Unary(..)
                | ConstantValue::Binary(..)
                | ConstantValue::Choice(..) => {
                    // FN-17d: the template may still supply a size used
                    // as a key, even when the pack is already complete.
                    return template.then_some(Type::Unknown);
                }
                _ => MemberFault::KeyKind { key: key.clone() },
            };
            faults.borrow_mut().push(fault_here);
            Some(Type::Unknown)
        };
        let untold_sequence = Cell::new(false);
        let sequence = |at| {
            if !template && unresolved.contains(&at) {
                untold_sequence.set(true);
                return Some(Vec::new());
            }
            let (_, pack) = self.packs.iter().find(|(declared, _)| *declared == at)?;
            if let Some(sequence) = self
                .sequences
                .iter()
                .find(|view| view.parameter == pack.parameter)
            {
                return Some(sequence.expanded_types());
            }
            if pack.forwarded_from.is_some() && !pack.holds_its_source() {
                // GEN-17: the pack a callback reflects is its types and then
                // the pack the callback forwards, which stands as its own
                // expansion, so the result still names it.
                if let (Some(source), Some(name)) = (
                    pack.forwarded_from,
                    pack.reflected
                        .as_ref()
                        .and_then(|reflected| reflected.forwarded.clone()),
                ) {
                    let mut types = pack.types.clone();
                    types.push(Type::Expansion {
                        pack: source,
                        pattern: Box::new(Type::Parameter { name, at: source }),
                    });
                    return Some(types);
                }
                // A tuple whose suffix is not yet supplied has no arity.
                // Keep the entire type unresolved.
                untold_sequence.set(true);
                return Some(Vec::new());
            }
            Some(pack.expanded_types())
        };
        // Only a tuple expansion spends the sequence's combined weight;
        // a lookup of one reflected member keeps its existing bound.
        let expands = ty.any_part(
            &|part| {
                self.packs
                    .iter()
                    .any(|(bound, _)| crate::declared::spreads(part, *bound))
            },
            &|_| false,
        );
        let bound = if expands {
            self.heaviest.max(self.sequence_weight)
        } else {
            self.heaviest
        };
        let mut ty =
            substitute_storage_members(ty, map, &member, &sequence, bound).unwrap_or(Type::Unknown);
        if !self.packs.is_empty() {
            self.project_pack_keys(&mut ty, unresolved);
        }
        let ty = if untold_sequence.get() {
            Type::Unknown
        } else {
            ty
        };
        (ty, faults.into_inner())
    }

    /// GEN-17: give each open membership the keys of its concrete pack.
    fn project_pack_keys(&self, ty: &mut Type, unresolved: &[Location]) {
        let given = |pack: Location| {
            if unresolved.contains(&pack) {
                return None;
            }
            let (_, given) = self.packs.iter().find(|(at, _)| *at == pack)?;
            Some(*given)
        };
        place_pack_keys(
            ty,
            &|pack, key| crate::constant::known_pack_membership(given(pack)?, key),
            &|pack| {
                let given = given(pack)?;
                (given.forwarded_from.is_none() && !given.infer_from_arguments)
                    .then(|| PackPositions::known(given.types.len()))
            },
        );
    }
}

/// `signature` with each type as `project` gives it, and no generic parameter
/// left. `result` is what the use takes of its result, which can be none
/// (GEN-1).
pub(crate) fn project_signature(
    signature: &Signature,
    result: Option<&Type>,
    project: impl Fn(&Type) -> Type,
) -> Signature {
    Signature {
        generics: Vec::new(),
        parameters: signature
            .parameters
            .iter()
            .map(|parameter| Parameter {
                ty: project(&parameter.ty),
                ..parameter.clone()
            })
            .collect(),
        result: result.map(project),
        reference: signature.reference,
    }
}

/// A compile-time pack member lookup failed (GEN-17).
#[derive(Debug)]
pub(crate) enum MemberFault {
    /// The known pack has no member under this key.
    Missing {
        /// The pack's declared name.
        pack: String,
        /// The requested key.
        key: Constant,
    },
    /// The constant has neither of the permitted key types.
    KeyKind {
        /// The constant given as a key.
        key: Constant,
    },
}

/// The name of the pack declared at `at` as `pattern`, a pattern of its
/// expansion, writes it (GEN-30).
pub(crate) fn pack_name(pattern: &Type, at: Location) -> Option<String> {
    // `any_part` only answers yes or no; the cell keeps the name it saw.
    let name = std::cell::RefCell::new(None);
    pattern.any_part(
        &|part| match part {
            Type::Parameter {
                at: declared,
                name: written,
            } if *declared == at => {
                *name.borrow_mut() = Some(written.clone());
                true
            }
            _ => false,
        },
        &|_| false,
    );
    name.into_inner()
}

/// GEN-17a: whether the type pack declared at `at` can carry named entries
/// (`...{As}` or a reflected `fn(...{Ps})`).
pub(crate) fn pack_is_keyed_by_name(program: &Program, at: Location) -> bool {
    for detail in program.modules.iter().flat_map(|module| &module.details) {
        let Detail::Callable(signature) = detail else {
            continue;
        };
        if let Some(generic) = signature.generics.iter().find(|generic| generic.at == at) {
            return generic.keyed_by_name;
        }
    }
    false
}

/// Normalize pack members in an argument using each pack's key mode
/// and its length when fixed (GEN-17a).
pub(crate) fn normalize_argument_pack_members(
    argument: &mut GenericArgument,
    lookup: &dyn Fn(Location) -> Option<(bool, Option<usize>)>,
) {
    match argument {
        GenericArgument::Type(ty) => normalize_type_pack_members(ty, lookup),
        GenericArgument::Constant(constant) => {
            normalize_constant_pack_members(&mut constant.value, lookup);
        }
        GenericArgument::NoResult => {}
    }
}

fn normalize_constant_pack_members(
    value: &mut ConstantValue,
    lookup: &dyn Fn(Location) -> Option<(bool, Option<usize>)>,
) {
    if let ConstantValue::Type(inner) = value {
        normalize_type_pack_members(inner, lookup);
    }
}

/// Canonicalizes `Type::PackMember` nodes inside `ty`:
/// - On a positional type pack (`!keyed_by_name`), `by_position` is canonically `false`
///   so `t[k]` on `tuple<...Ts>` and written `Ts[k]` compare equal (EXPR-7, GEN-10, GEN-17a).
/// - When negative indexing applies (`by_position || !keyed_by_name`) and the pack has an
///   exact fixed length `len`, an in-range negative integer key `k < 0` normalizes to
///   `len + k` while keeping its written `text` for diagnostics.
pub(crate) fn normalize_type_pack_members(
    ty: &mut Type,
    lookup: &dyn Fn(Location) -> Option<(bool, Option<usize>)>,
) {
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(inner) | TypePart::Key(inner) => normalize_type_pack_members(inner, lookup),
        TypePart::Constant(constant) => {
            normalize_constant_pack_members(&mut constant.value, lookup);
        }
    });
    if let Type::PackMember {
        pack,
        key,
        by_position,
        sequence: None,
        ..
    } = ty
        && let Some((keyed_by_name, fixed_len)) = lookup(*pack)
    {
        if !keyed_by_name {
            *by_position = false;
        }
        if (*by_position || !keyed_by_name)
            && let Some(len) = fixed_len
            && let ConstantValue::Int(index) = key.value
            && index < 0
            && let Some(resolved) = crate::hir::resolve_index(index, len)
            && let Ok(resolved) = i64::try_from(resolved)
        {
            key.value = ConstantValue::Int(resolved);
        }
    }
}
