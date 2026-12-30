//! Project the written types of declarations using the generic packs
//! that specialize them (layer 6).

use std::cell::{Cell, RefCell};

use hgl_diagnostics::Location;

use crate::constant::ConstantSubstitution;
use crate::declared::{substitute_storage_members, weight};
use crate::hir::TypePackArgument;
use crate::program::Program;
use crate::substitution::{TypePart, expand_argument_pattern, for_each_part};
use crate::types::{
    Argument as GenericArgument, Constant, ConstantValue, Detail, GenericKind, GenericParameter,
    Type,
};

/// Generic type packs read in the scope of one specialization.
pub(crate) struct PackTypes<'p> {
    packs: Vec<(Location, &'p TypePackArgument)>,
    /// Parallel to `packs`: true where the pack was declared by position
    /// (GEN-17a, condition 5), so negative indices count from the end.
    positional: Vec<bool>,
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
            positional,
            heaviest: packs
                .iter()
                .flat_map(|pack| &pack.types)
                .map(weight)
                .max()
                .unwrap_or(1),
            sequence_weight: packs
                .iter()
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
                    // GEN-17a: the whole source supplies the keys, even
                    // when it replaces a single marker with a single type.
                    if pack.keys_forwarded {
                        pack.keys.clone_from(&given.keys);
                        pack.keys_forwarded = given.keys_forwarded;
                        pack.keys_from_arguments = given.keys_from_arguments;
                    }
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
                let mut inputs = original.prefix.iter().cloned().chain(
                    given
                        .keys
                        .iter()
                        .cloned()
                        .zip(given.types.iter().cloned())
                        .map(|(key, ty)| (Some(key), ty)),
                );
                receiving.prefix = inputs.by_ref().take(receiving.fixed).collect();
                (pack.keys, pack.types) = inputs.filter_map(|(key, ty)| Some((key?, ty))).unzip();
            } else {
                pack.keys.extend(given.keys.iter().cloned());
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
        let (ty, faults) = self.project_known(ty, map, &[]);
        faults.into_iter().next().map_or(Ok(ty), Err)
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
        self.project_in(ty, map, unresolved, false)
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
        self.project_in(ty, map, open, true)
    }

    /// [`PackTypes::project_known`]. A pack expands in a struct
    /// application's arguments as in a tuple's elements (GEN-10d).
    fn project_in(
        &self,
        ty: &Type,
        map: &[(Location, &GenericArgument)],
        unresolved: &[Location],
        template: bool,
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
                        return Some(ty.clone());
                    }
                    if pack.forwarded_from.is_some() {
                        return None;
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
        for_each_part(ty, &mut |part| match part {
            TypePart::Type(inner) | TypePart::Key(inner) => {
                self.project_pack_keys(inner, unresolved);
            }
            TypePart::Constant(constant)
                if crate::type_facts::contains_query(&constant.value, &|value| {
                    matches!(value, ConstantValue::PackKeyMembership { .. })
                }) =>
            {
                // ERR-9: what fails with these keys is kept as written, for
                // the check of the type to report.
                constant.value = constant.value.placed(
                    &|_| None,
                    &|value| match value {
                        ConstantValue::PackKeyMembership { pack, key }
                            if !unresolved.contains(pack) =>
                        {
                            self.packs
                                .iter()
                                .find(|(at, _)| at == pack)
                                .and_then(|(_, given)| {
                                    crate::constant::known_pack_membership(given, key)
                                })
                                .unwrap_or_else(|| value.clone())
                        }
                        ConstantValue::Type(ty) => {
                            let mut ty = ty.clone();
                            self.project_pack_keys(&mut ty, unresolved);
                            ConstantValue::Type(ty)
                        }
                        _ => value.clone(),
                    },
                    true,
                );
            }
            TypePart::Constant(_) => {}
        });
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

/// GEN-10: explicit bounds guarantee lengths; fixed tuple items do not.
/// A `tuple<Us>` parameter admits the empty pack (EXPR-8), so it proves
/// no lower bound of its own.
pub(crate) fn type_pack_bounds(program: &Program, at: Location) -> Option<(u64, Option<u64>)> {
    for detail in program.modules.iter().flat_map(|module| &module.details) {
        let (generics, parameters) = match detail {
            Detail::Callable(signature) => (&signature.generics, &signature.parameters[..]),
            Detail::Struct(structure) => (&structure.generics, &[][..]),
            _ => continue,
        };
        let Some(generic) = generics.iter().find(|generic| generic.at == at) else {
            continue;
        };
        let GenericKind::Pack {
            mut minimum,
            mut maximum,
        } = generic.kind
        else {
            return None;
        };
        for parameter in parameters {
            if parameter.pack.is_some()
                && matches!(parameter.ty, Type::Parameter { at: declared, .. } if declared == at)
            {
                minimum = minimum.max(parameter.pack_bounds.0);
                maximum = maximum.into_iter().chain(parameter.pack_bounds.1).min();
            }
        }
        return Some((minimum, maximum));
    }
    None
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
