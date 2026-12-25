//! The keys of a type pack that a call gives, where part of it is a pack of
//! the generic body the call is written in (GEN-7c, GEN-10a, GEN-17). That
//! pack stands as one entry, whatever number of types an instance gives it, so
//! an entry's place in the list is not its key.

use super::identity::types_may_meet;
use super::{ConstraintKey, strip_null_where_resolved};
use crate::declared::{
    expand_pattern, names_parameter, substitute_storage, substitute_with_members,
};
use crate::hir::{PackKey, TypePackArgument};
use crate::pack_types::PackTypes;
use crate::program::Program;
use crate::types::{Argument, Constant, ConstantValue, Type};
use crate::values::fit::{parents_above, whole};
use crate::values::inference::mentions;
use crate::values::pack_lengths::{keyed_by_name, pack_lengths};
use crate::values::read_state::{PackEntry, PassName, Place};
use hgl_diagnostics::Location;
use std::cell::{Cell, RefCell};

/// One pass of a quantifier over `arg_keys(Ps)`.
pub(super) struct Pass {
    /// The position in the pack of the entry that has the type of this key.
    pub(super) entry: usize,
    /// The key, `None` where instances differ in it.
    pub(super) key: Option<PackKey>,
    /// Whether every instance has this key.
    pub(super) exists: bool,
    /// See [`PackEntry::same`].
    pub(super) same: Option<Place>,
}

/// The constant that `key` is. `None` for a position no `i64` holds.
pub(super) fn value(key: &PackKey) -> Option<ConstantValue> {
    Some(match key {
        PackKey::Name(name) => ConstantValue::Str(name.clone()),
        PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
    })
}

/// Whether every key of `pack` is a position.
fn positional(pack: &TypePackArgument) -> bool {
    let mut keys = pack.keys.iter();
    keys.all(|key| matches!(key, PackKey::Position(_)))
}

/// Whether a pack of the caller's is among the types of `pack`.
fn forwards(pack: &TypePackArgument) -> bool {
    !pack.tuple_sources.is_empty() || pack.forwarded_from.is_some()
}

/// The fewest and the most types that `ty`, an entry of `pack`, stands for.
fn lengths(program: &Program, pack: &TypePackArgument, ty: &Type) -> (u64, Option<u64>) {
    pack.element_source(ty).0.map_or((1, Some(1)), |at| {
        pack_lengths(program, at).unwrap_or((0, None))
    })
}

/// The passes over the keys of `pack`, in its order: those that the bounds
/// guarantee, those that a small upper bound admits, and else one for the rest.
/// `at` is where the callee declares the pack.
pub(super) fn passes(program: &Program, at: Location, pack: &TypePackArgument) -> Vec<Pass> {
    // GEN-32 (proposed): the keys that named arguments gave the pack are as
    // many as its types, though one entry stands for several of those.
    if !positional(pack) {
        let written = pack.keys.iter().enumerate();
        return written
            .map(|(entry, key)| Pass {
                entry,
                key: Some(key.clone()),
                exists: true,
                same: None,
            })
            .collect();
    }
    let told = |count: u64| usize::try_from(count).is_ok_and(|count| count <= crate::INSTANCES);
    let named = keyed_by_name(program, at);
    // The position of the next entry, until a pack of no one length moves it.
    let mut next = Some(0usize);
    let mut passes = Vec::new();
    for (entry, ty) in pack.types.iter().enumerate().take(pack.keys.len()) {
        let (minimum, maximum) = lengths(program, pack, ty);
        let mut pass = |known: bool, exists| {
            let key = next.filter(|_| known).map(PackKey::Position);
            next = next.and_then(|at| at.checked_add(1));
            passes.push(Pass {
                entry,
                key,
                exists,
                same: None,
            });
        };
        // GEN-17: a pack of named inputs passed on has their names for keys,
        // and each instance has its own.
        if named && pack.element_source(ty).0.is_some() {
            pass(false, minimum > 0);
            next = None;
            continue;
        }
        // Past the limit on instances the guaranteed keys stand as one.
        for _ in 0..if told(minimum) { minimum } else { 0 } {
            pass(true, true);
        }
        if told(minimum) && maximum == Some(minimum) {
            continue;
        }
        match maximum.filter(|most| told(*most)) {
            Some(most) => (minimum..most).for_each(|_| pass(true, false)),
            None => pass(false, !told(minimum)),
        }
        next = None;
    }
    passes
}

/// The entry of `pack`, whose keys are positions, that has the key `position`
/// in every instance, and which of the types it stands for that is.
fn entry_at(program: &Program, pack: &TypePackArgument, position: u64) -> Option<(usize, u64)> {
    let mut remaining = position;
    for (entry, ty) in pack.types.iter().enumerate() {
        let (minimum, maximum) = lengths(program, pack, ty);
        if remaining < minimum {
            return Some((entry, remaining));
        }
        if maximum != Some(minimum) {
            return None;
        }
        remaining -= minimum;
    }
    None
}

/// How many types a list of entries stands for: so many, and those of the
/// caller's packs in it.
struct Count {
    fixed: u64,
    sources: Vec<Location>,
}

impl Count {
    fn of(pack: &TypePackArgument, types: &[Type]) -> Self {
        let sources: Vec<_> = (types.iter())
            .filter_map(|ty| pack.element_source(ty).0)
            .collect();
        Self {
            fixed: (types.len() - sources.len()) as u64,
            sources,
        }
    }

    /// How many types a tuple or a struct has, `None` for any other type.
    /// GEN-10d: a pack's marker or its expansion there spreads the pack.
    fn within(program: &Program, ty: &Type) -> Option<Self> {
        let parts: Vec<_> = match ty {
            Type::Tuple(elements) => elements.iter().map(Some).collect(),
            Type::Named { arguments, .. } => (arguments.iter())
                .map(|argument| match argument {
                    Argument::Type(ty) => Some(ty),
                    Argument::Constant(_) | Argument::NoResult => None,
                })
                .collect(),
            _ => return None,
        };
        let spread = |part: &Option<&Type>| match part {
            Some(Type::Expansion { pack, .. }) => Some(*pack),
            Some(Type::Parameter { at, .. }) => Some(*at).filter(|at| program.is_type_pack(*at)),
            _ => None,
        };
        let sources: Vec<_> = parts.iter().filter_map(spread).collect();
        Some(Self {
            fixed: (parts.len() - sources.len()) as u64,
            sources,
        })
    }

    /// Whether this is no less than `other` in every instance.
    fn covers(&self, program: &Program, other: &Self) -> bool {
        self.covers_where(program, other, &[])
    }

    /// [`Count::covers`] of the instances where each pack at one of `nonempty`
    /// has a type.
    fn covers_where(&self, program: &Program, other: &Self, nonempty: &[Location]) -> bool {
        let bounds = |at: &Location| {
            let (minimum, maximum) = pack_lengths(program, *at).unwrap_or((0, None));
            (minimum.max(u64::from(nonempty.contains(at))), maximum)
        };
        let mut most = Some(other.fixed);
        let mut own = self.sources.clone();
        for source in &other.sources {
            // A pack that both hold has one length in an instance.
            if let Some(shared) = own.iter().position(|at| at == source) {
                own.swap_remove(shared);
            } else {
                most = most
                    .zip(bounds(source).1)
                    .and_then(|(sum, of)| sum.checked_add(of));
            }
        }
        let fewest = (own.iter()).fold(self.fixed, |sum, at| sum.saturating_add(bounds(at).0));
        most.is_some_and(|most| fewest >= most)
    }
}

/// Which type of a caller's pack a name or a member stands for. Its marker,
/// one type for all of them, does not say.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Element {
    /// Where the caller declares the pack.
    pub(super) source: Location,
    pub(super) place: Place,
}

/// A type that instances differ in, and one type in each. A bare
/// `Type::Unknown` among a struct's arguments leaves open how many there are.
fn open() -> Type {
    Type::StripNull(Box::new(Type::Unknown))
}

/// What `Ps[key]` is in the pack that the call gives `Ps`.
enum Member {
    /// This entry, and which of the types the entry stands for.
    Entry(usize, Place),
    /// In every instance, of an entry that instances differ in.
    Open,
    /// Not in every instance, as far as is known.
    Untold,
    /// What [`TypePackArgument::member`] finds.
    Written,
}

/// The type that stands for a `Ps[key]`: from its pack, that pack's name, the
/// key as it is written and the entry, `None` where instances differ in it.
type EntryType<'a> = dyn Fn(Location, &str, &str, Option<usize>) -> Option<Type> + 'a;

/// The packs and the names that a written type of the callee is read with.
/// `map` is what the call gives, and `keys` the names the quantifiers bind.
pub(super) struct Reading<'r> {
    pub(super) program: &'r Program,
    pub(super) packs: &'r [(Location, &'r TypePackArgument)],
    pub(super) map: &'r [(Location, &'r Argument)],
    pub(super) keys: &'r [ConstraintKey<'r>],
}

impl Reading<'_> {
    fn pack(&self, at: Location) -> Option<&TypePackArgument> {
        self.packs
            .iter()
            .find(|(of, _)| *of == at)
            .map(|(_, pack)| *pack)
    }

    /// The names of the keys that instances differ in.
    fn untold(&self) -> Vec<Location> {
        (self.keys.iter())
            .filter(|key| matches!(key.value(), Some(ConstantValue::Unknown)))
            .map(|key| key.at)
            .collect()
    }

    /// The pass that the quantifier with its name bound at `name` is on.
    fn pass(&self, name: Location) -> Option<&PackEntry> {
        let key = self.keys.iter().rev().find(|key| key.at == name)?;
        key.entry.as_ref()
    }

    /// Whether the keys of the pack at `at` are its positions.
    fn counted(&self, at: Location) -> bool {
        self.pack(at).is_some_and(positional) && !keyed_by_name(self.program, at)
    }

    /// GEN-17: `key in arg_keys(Ps)`, `key` the one that the quantifier of
    /// `name` binds, if any does. `None` where instances differ in it.
    pub(super) fn holds(
        &self,
        at: Location,
        key: &ConstantValue,
        name: Option<Location>,
    ) -> Option<bool> {
        let pack = self.pack(at)?;
        let pass = (name.and_then(|name| self.pass(name)))
            .filter(|pass| matches!(pass.stands_for, PassName::Key(_)));
        if pass.is_some_and(|pass| pass.pack == at) {
            return Some(true);
        }
        let known = matches!(key, ConstantValue::Int(_) | ConstantValue::Str(_));
        if known && (!positional(pack) || !forwards(pack)) {
            return Some(pack.member(key).is_some());
        }
        if !self.counted(at) {
            return None;
        }
        let all = Count::of(pack, &pack.types);
        let exactly = |fixed| Count {
            fixed,
            sources: Vec::new(),
        };
        match key {
            ConstantValue::Str(_) => return Some(false),
            ConstantValue::Int(position) => {
                let Ok(position) = u64::try_from(*position) else {
                    return Some(false);
                };
                if all.covers(self.program, &exactly(position.saturating_add(1))) {
                    return Some(true);
                }
                if exactly(position).covers(self.program, &all) {
                    return Some(false);
                }
            }
            _ => {}
        }
        // The key is no less than the types before the entry of its pass, and
        // less than those with it.
        let pass = pass.filter(|pass| self.counted(pass.pack))?;
        let over = self.pack(pass.pack)?;
        let before = Count::of(over, over.types.get(..pass.position)?);
        let through = Count::of(over, over.types.get(..=pass.position)?);
        if all.covers(self.program, &through) {
            Some(true)
        } else {
            before.covers(self.program, &all).then_some(false)
        }
    }

    /// The entry of the pass that binds `name` to a key, where the pack at
    /// `at` has it too: the pack iterated, and one that a call gives the same
    /// types as far as that entry, `inner(x, x)`.
    fn passed(&self, name: Location, at: Location) -> Option<&PackEntry> {
        let pass = self.pass(name)?;
        if !matches!(pass.stands_for, PassName::Key(_)) {
            return None;
        }
        let (pack, over, upto) = (self.pack(at)?, self.pack(pass.pack)?, ..=pass.position);
        let alike = pass.pack == at
            || pack.types.get(upto) == over.types.get(upto)
                && pack.keys.get(upto) == over.keys.get(upto)
                && keyed_by_name(self.program, at) == keyed_by_name(self.program, pass.pack);
        alike.then_some(pass)
    }

    fn member(&self, at: Location, key: &ConstantValue) -> Member {
        let untold = || key.names_one_of(&self.untold());
        let name = match key {
            ConstantValue::Parameter { at, .. } => Some(*at),
            _ => None,
        };
        // A key of no one value, that this pack has all the same.
        let given = || match self.holds(at, &ConstantValue::Unknown, name) {
            Some(true) => Member::Open,
            _ => Member::Untold,
        };
        let Some(pack) = self.pack(at) else {
            return Member::Written;
        };
        if !forwards(pack) {
            return if untold() { given() } else { Member::Written };
        }
        let value = key.substituted(&|name| {
            let bound = self.keys.iter().rev().find(|key| key.at == name);
            if let Some(bound) = bound {
                return bound.value().cloned();
            }
            match self.map.iter().rev().find(|(at, _)| *at == name)?.1 {
                Argument::Constant(constant) => Some(constant.value.clone()),
                _ => None,
            }
        });
        let position = match value {
            ConstantValue::Int(position) => u64::try_from(position).ok(),
            _ => None,
        };
        if let Some(name) = name
            && let Some(pass) = self.passed(name, at)
        {
            // A key is known only where each entry before it has one length.
            let before = (pack.types.iter().take(pass.position)).fold(0u64, |sum, ty| {
                sum.saturating_add(lengths(self.program, pack, ty).0)
            });
            let place = pass.same.unwrap_or_else(|| {
                (position.filter(|_| self.counted(at)))
                    .and_then(|position| position.checked_sub(before))
                    .map_or(Place::Pass(name), Place::At)
            });
            return Member::Entry(pass.position, place);
        }
        if untold() {
            return given();
        }
        if !positional(pack) {
            return Member::Written;
        }
        if !self.counted(at) {
            return Member::Untold;
        }
        match (&value, position) {
            (ConstantValue::Int(_), Some(position)) => {
                match (entry_at(self.program, pack, position), name) {
                    (Some((entry, of)), _) => Member::Entry(entry, Place::At(of)),
                    (None, name) if self.holds(at, &value, name) == Some(true) => Member::Open,
                    _ => Member::Untold,
                }
            }
            _ => Member::Written,
        }
    }

    /// The type of a caller's pack that a pass over `pack` is of.
    pub(super) fn element(&self, pass: &PackEntry) -> Option<Element> {
        let pack = self.pack(pass.pack)?;
        let source = pack.element_source(pack.types.get(pass.position)?).0?;
        let place = match &pass.stands_for {
            PassName::Key(_) => {
                let key = ConstantValue::Parameter {
                    name: String::new(),
                    at: pass.name,
                };
                match self.member(pass.pack, &key) {
                    Member::Entry(_, place) => place,
                    _ => return None,
                }
            }
            PassName::Type => pass.same.unwrap_or_else(|| {
                match pack_lengths(self.program, source).and_then(|(_, most)| most) {
                    // One for all the types of a marker.
                    Some(0 | 1) => Place::At(0),
                    _ => Place::Pass(pass.name),
                }
            }),
        };
        Some(Element { source, place })
    }

    /// GEN-10a: the types of the pack at `at` that an enclosing pass is of,
    /// each with its entry. A quantifier over the pack comes to those in each
    /// instance, where a marker alone does not say that it has a type.
    pub(super) fn met(&self, at: Location) -> Vec<(usize, Place)> {
        let passes = self.keys.iter().filter_map(|key| key.entry.as_ref());
        let elements: Vec<_> = passes.filter_map(|pass| self.element(pass)).collect();
        let Some(pack) = self.pack(at) else {
            return Vec::new();
        };
        let mut met = Vec::new();
        for (entry, ty) in pack.types.iter().enumerate() {
            for one in &elements {
                if pack.element_source(ty).0 == Some(one.source)
                    && !met.contains(&(entry, one.place))
                {
                    met.push((entry, one.place));
                }
            }
        }
        met
    }

    /// `ty`, written in the callee, with each `Ps[key]` of a pack that holds
    /// one of the caller's naming its entry by that entry's place in the list,
    /// as [`TypePackArgument::member`] seeks it. `None` where a member or a
    /// key in it is not told.
    pub(super) fn entered(&self, ty: &Type) -> Option<Type> {
        self.placed(ty, &|at, name, text, entry| {
            let Some(entry) = entry else {
                return Some(Type::Unknown);
            };
            Some(Type::PackMember {
                pack: at,
                name: name.to_string(),
                key: Constant {
                    text: text.to_string(),
                    value: value(self.pack(at)?.keys.get(entry)?)?,
                },
            })
        })
    }

    /// [`Reading::entered`], with `of_entry` giving the type for a `Ps[key]`.
    fn placed(&self, ty: &Type, of_entry: &EntryType<'_>) -> Option<Type> {
        let untold = self.untold();
        if untold.is_empty() && !self.packs.iter().any(|(_, pack)| forwards(pack)) {
            return Some(ty.clone());
        }
        // The lookup is a shared closure: the cell lets it say so.
        let lost = Cell::new(false);
        let member = |at, name: &str, key: &Constant| match self.member(at, &key.value) {
            Member::Entry(entry, _) => of_entry(at, name, &key.text, Some(entry)),
            Member::Open => of_entry(at, name, &key.text, None),
            Member::Untold => {
                lost.set(true);
                None
            }
            Member::Written => None,
        };
        let ty = substitute_with_members(ty, &[], &member, 1);
        (!lost.get() && !mentions(&ty, &untold)).then_some(ty)
    }

    /// `ty`, written in the callee, with [`open`] for each type of a
    /// caller's pack that it names: the marker, one type for all of them, also
    /// stands for the whole pack in a tuple. A pack of one length is spread as
    /// so many types. `None` where `ty` is not told, or is no type.
    fn opened(&self, types: &PackTypes<'_>, ty: &Type) -> Option<Type> {
        let of_entry = |at, entry| {
            let pack = self.pack(at)?;
            let ty = pack.types.get(entry)?;
            Some(match pack.element_source(ty) {
                (Some(source), pattern) => expand_pattern(pattern, source, &open()),
                (None, ty) => ty.clone(),
            })
        };
        let is_value = |at: Location| {
            let mut given = self.map.iter();
            given.any(|(of, given)| *of == at && matches!(given, Argument::Constant(_)))
        };
        if ty.any_part(
            &|part| matches!(part, Type::Parameter { at, .. } if is_value(*at)),
            &|_| false,
        ) {
            return None;
        }
        let ty = self.placed(ty, &|at, _, _, entry| {
            entry.map_or_else(|| Some(open()), |entry| of_entry(at, entry))
        })?;
        let names: Vec<(Location, Argument)> = (self.keys.iter())
            .map(|key| {
                let pass = key.entry.as_ref();
                let one = pass
                    .filter(|pass| pass.stands_for == PassName::Type)
                    .and_then(|pass| of_entry(pass.pack, pass.position));
                (
                    key.at,
                    one.map_or_else(|| key.argument.clone(), Argument::Type),
                )
            })
            .collect();
        let mut map = self.map.to_vec();
        map.extend(names.iter().map(|(at, given)| (*at, given)));
        let ty = strip_null_where_resolved(types.project(&ty, &map).ok()?);
        let of_one_length = |at| {
            let (minimum, maximum) = pack_lengths(self.program, at)?;
            let count = usize::try_from(minimum).ok()?;
            (maximum == Some(minimum) && count <= crate::INSTANCES).then(|| vec![open(); count])
        };
        Some(substitute_storage(&ty, &[], &|_, _, _| None, &of_one_length, 1).unwrap_or(ty))
    }

    /// GEN-7c: whether two types written in the callee that are read as two,
    /// or, with `inherits`, the left as no struct that inherits from the right,
    /// are so in every instance. TYPE-9, TYPE-16: `atomic<T>` can be a T, and
    /// GEN-10d: a pack spread in a tuple or a struct is any number of types.
    pub(super) fn apart(
        &self,
        types: &PackTypes<'_>,
        (left, right): (&Type, &Type),
        inherits: bool,
    ) -> bool {
        let (Some(left), Some(right)) = (self.opened(types, left), self.opened(types, right))
        else {
            return true;
        };
        // Two types known whole are told apart by what they are.
        let known = |ty: &Type| whole(ty) && !names_parameter(ty);
        if known(&left) && known(&right) {
            return true;
        }
        let is_pack = |at| self.program.is_type_pack(at);
        let may_meet = |left: &Type| {
            types_may_meet(left, &right, &is_pack) && !self.differ_in_length(left, &right)
        };
        let mut meet = may_meet(&left);
        if inherits && !meet {
            parents_above(self.program, &left, &mut |above| {
                meet = above.is_none_or(&may_meet);
                !meet
            });
        }
        !meet
    }

    /// Whether two tuples, or two applications of one struct, have not as many
    /// types as each other in any instance that the enclosing passes are of.
    fn differ_in_length(&self, left: &Type, right: &Type) -> bool {
        let counts = Count::within(self.program, left).zip(Count::within(self.program, right));
        let Some((left, right)) = counts else {
            return false;
        };
        // GEN-10a: a pass over a pack is of one of its types.
        let nonempty: Vec<_> = (self.keys.iter())
            .filter_map(|key| {
                let pass = key.entry.as_ref()?;
                let pack = self.pack(pass.pack)?;
                pack.element_source(pack.types.get(pass.position)?).0
            })
            .collect();
        let longer = |one: &Count, other: &Count| {
            let more = Count {
                fixed: other.fixed.saturating_add(1),
                sources: other.sources.clone(),
            };
            one.covers_where(self.program, &more, &nonempty)
        };
        longer(&left, &right) || longer(&right, &left)
    }

    /// The elements of the caller's packs that `ty`, written in the callee,
    /// names, in the order it names them.
    fn elements(&self, ty: &Type) -> Vec<Element> {
        let found = RefCell::new(Vec::new());
        ty.any_part(
            &|part| {
                let one = match part {
                    Type::PackMember { pack, key, .. } => match self.member(*pack, &key.value) {
                        Member::Entry(entry, place) => (self.pack(*pack))
                            .and_then(|pack| pack.element_source(pack.types.get(entry)?).0)
                            .map(|source| Element { source, place }),
                        Member::Open | Member::Untold | Member::Written => None,
                    },
                    Type::Parameter { at, .. } => (self.pass(*at))
                        .filter(|pass| pass.stands_for == PassName::Type)
                        .and_then(|pass| self.element(pass)),
                    _ => None,
                };
                found.borrow_mut().extend(one);
                false
            },
            &|_| false,
        );
        found.into_inner()
    }

    /// Whether what is read of `left` and `right`, written in the callee, as
    /// one type is so in every instance. `T` and `S` of two quantifiers over
    /// one pack are read as its marker, and a marker in a tuple as one element.
    pub(super) fn one(&self, left: &Type, right: &Type) -> bool {
        let bare = |ty: &Type| matches!(ty, Type::Parameter { .. } | Type::PackMember { .. });
        let (of_left, of_right) = (self.elements(left), self.elements(right));
        of_left == of_right
            || match (of_left.is_empty(), of_right.is_empty()) {
                (true, _) => bare(right),
                (_, true) => bare(left),
                _ => false,
            }
    }
}
