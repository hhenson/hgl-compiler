//! One type pack that a call's function arguments and its tuple both name:
//! `f: const fn(...{Ps}) -> R` and `given: tuple<...Ps>` (GEN-17, GEN-10),
//! or that callbacks share with other callbacks or positional and named values.
//! Part of the typing pass ([`super`]).
//!
//! A tuple that captures its pack only in part, as `(1, null)` does,
//! decides nothing (GEN-2b, item 4): the end of this file finds what else
//! does, and which packs are left with no source.
//!
//! The first source in declared parameter order binds the pack whole, and
//! each later one is held to it (GEN-2, FN-17). A source the call wrote
//! before any of them, a written pack or a result place, comes first.

use crate::constant::{Fault, Refused, Typed};
use crate::declared::MemberTypes;
use crate::values::call_terms::CallKeys;
use crate::values::candidates::GivenOperands;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use hgl_diagnostics::{Category, Code, Diagnostic, Location, Severity};

use super::call_terms::Place;
use super::candidates::{Given, typed_by_place};
use super::dependent_packs::{PackTypes, names_pack, reflected_bounds};
use super::fit::{
    PackFacts, abstract_construction, accepts_float, is_integer_literal, not_null, nullable, whole,
};
use super::forms::tagged_side;
use super::inference::{
    has_tuple_equation, infer_complete, revisit_tuple_inputs, tuple_pack_bindings,
};
use super::lifting::{contextual_tail_use, contextual_type_is_pending, fill_type, walk_settling};
use super::operands::{
    branch_has_tail, branch_needs_context, constant_text, has_ordered_block, takes_its_type,
    ungrouped,
};
use super::slots::{Assigned, Slot, Takes};
use super::unification::{expanded_pack, infer, tuple_pack_cardinality, type_pack};
use super::{SourceUse, Typer, Written};
use crate::body::terms::{Aggregate, Term};
use crate::declared::{mentions, substitute_with_packs, substitute_within};
use crate::hir::{
    self, Callee, Expr, ExprKind, IfInference, PackKey, TypePackArgument, Value, ValueCategory,
};
use crate::program::{Program, Role};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FunctionParameter, FunctionType, GenericKind,
    GenericParameter, Signature, StructType, Type,
};
use crate::{codes, error};

/// What a call gave one pack, as the parameters and arguments say it.
pub(super) struct SharedPack<'a> {
    /// The generic parameters of the callee.
    pub(super) generics: &'a [GenericParameter],
    /// The type each parameter is written as.
    pub(super) patterns: &'a [&'a Type],
    /// The parameter, written type and given type of each tuple equation.
    pub(super) tuples: Vec<(usize, &'a Type, &'a Type)>,
    /// The arguments, each with its parameter.
    pub(super) assigned: &'a [Assigned],
    /// The reading each argument has so far.
    pub(super) values: &'a [Option<Expr>],
    /// What each function argument reflected, in declared order.
    pub(super) reflections: &'a [TypePackArgument],
    /// The width each other pack of the call settled on.
    pub(super) widths: Vec<(Location, usize)>,
    /// Whether the call wrote each generic parameter, or its place gave
    /// it, before any argument was read (GEN-2b.1).
    pub(super) placed: &'a [bool],
}

/// The widths that meet both bounds (GEN-10).
fn intersect(left: (u64, Option<u64>), right: (u64, Option<u64>)) -> (u64, Option<u64>) {
    (left.0.max(right.0), left.1.into_iter().chain(right.1).min())
}

/// GEN-10c, GEN-17: every callback that reflects this pack constrains
/// its one width, wherever a declaration writes the bounds.
pub(super) fn reflected_widths(
    signature: &Signature,
    pack: Location,
    declared: (u64, Option<u64>),
) -> (u64, Option<u64>) {
    signature
        .parameters
        .iter()
        .filter_map(|parameter| {
            let Type::Function(function) = &parameter.ty else {
                return None;
            };
            let named = function.named_pack.as_ref()?;
            (named.at == pack).then_some(named.bounds)
        })
        .fold(declared, intersect)
}

/// What the accepted callbacks contribute before value arguments are fitted.
pub(super) enum Reflections {
    /// The first complete binding and whether its width has been checked.
    Bound(TypePackArgument, bool),
    /// Only these prefixes may supply types to the value arguments.
    Open(Vec<TypePackArgument>),
}

/// GEN-10: a concrete callback already checked this generic width.
fn concrete_checked(shared: &SharedPack<'_>, parameter: usize, width: u64) -> bool {
    shared.reflections.iter().any(|pack| {
        pack.parameter == parameter
            && pack.reflected.is_some()
            && pack.forwarded_from.is_none()
            && pack.types.len() as u64 == width
    })
}

/// A function argument whose type reflects the pack.
struct Callback<'a> {
    /// Its parameter.
    slot: usize,
    /// Where its argument is written.
    at: Location,
    /// GEN-17a: the naming reflection before a tuple equality adds types.
    original: &'a TypePackArgument,
    /// GEN-17a: only the first naming callback can pass its keys on.
    key_source: Option<Location>,
    /// What it reflected, when it read as a function.
    reflected: Option<Cow<'a, TypePackArgument>>,
    /// The lengths the pack can have for it, its forwarded pack included.
    range: (u64, Option<u64>),
    /// The caller proves the entire forwarded tail, possibly empty.
    known_tail: bool,
}

impl Callback<'_> {
    /// The receiver's function type, before applying the generic bound.
    fn template<'a>(&self, shared: &'a SharedPack<'_>) -> Option<&'a crate::ReflectedPack> {
        let Type::Function(function) = shared.patterns[self.slot] else {
            return None;
        };
        function.named_pack.as_ref()
    }

    /// The types it reflected, when the call settles all of them.
    fn exact(&self) -> Option<&TypePackArgument> {
        self.reflected.as_deref().filter(|reflected| {
            (reflected.forwarded_from.is_none() || self.known_tail)
                && reflected.types.iter().all(whole)
        })
    }

    /// What it binds the pack to, names included, when it settles all of it.
    fn bound(&self) -> Option<TypePackArgument> {
        self.exact().map(|reflected| {
            let mut bound = reflected.clone();
            if self.known_tail {
                bound.key_source = self.key_source.filter(|_| !bound.types.is_empty());
                bound.forwarded_from = None;
                bound.tuple_sources.clear();
            }
            bound
        })
    }
}

/// EXPR-7: only a direct projection at this position proves the member.
fn projects(ty: &Type, source: Location, index: usize) -> bool {
    matches!(ty, Type::PackMember {
        pack,
        key: Constant { value: ConstantValue::Int(position), .. },
        by_position: true,
        sequence: None,
        ..
    } if *pack == source && usize::try_from(*position) == Ok(index))
}

/// GEN-7a.1, GEN-17a, EXPR-7: a rebuilt tail carries the pack's stated
/// types even after fixed inputs. Only a whole pack forwards its keys.
/// Use the caller's width before applying any receiver bounds.
fn restore_projected_pack(
    capture: &mut TypePackArgument,
    source: Option<Location>,
    prefix: usize,
    range: (u64, Option<u64>),
) {
    let Some(source) = source else { return };
    let Some(Type::PackMember { name, .. }) = capture.types.get(prefix) else {
        return;
    };
    let count = capture.types.len() as u64;
    if range != (count, Some(count))
        || !capture.types[prefix..]
            .iter()
            .enumerate()
            .all(|(i, ty)| projects(ty, source, i))
    {
        return;
    }
    capture.types[prefix] = Type::Parameter {
        at: source,
        name: name.clone(),
    };
    capture.types.truncate(prefix + 1);
    capture.keys.truncate(prefix + 1);
    capture.mark_sources(|ty| match ty {
        Type::Parameter { at, .. } if *at == source => Some(source),
        _ => None,
    });
}

/// GEN-10d: a disagreement at a fixed position differs from exhausting
/// all remaining lengths when counting from opposite ends.
enum ShapeConflict {
    Types,
    Length,
}

/// What one source says of the pack: the types it settles at a position
/// counted from the start or from the end, and the lengths it admits. A
/// forwarded pack of one width moves the positions after it by that width;
/// one of several widths ends those counted from the start and begins those
/// counted from the end (GEN-10).
struct Shape {
    /// Each type settled at a position from the start, in order.
    front: Vec<(u64, Type)>,
    /// Each type settled at a position from the end, the last at 0, in
    /// order from the end.
    back: Vec<(u64, Type)>,
    range: (u64, Option<u64>),
    /// GEN-7a.1: only one bare trailing splice can match a callback.
    /// Record its prefix length and declaration, even for a fixed width.
    tail: Option<(usize, Location)>,
    /// The caller must prove the width before an operator narrows it.
    fixed_width: bool,
    open: bool,
}

impl Shape {
    /// GEN-17, GEN-7a.1: check earlier callbacks for this pack before blaming a later
    /// tuple. An earlier callback with no open tail has already bound the pack.
    fn bound_by_earlier(
        &self,
        index: usize,
        seen: &[(usize, Shape)],
    ) -> Result<bool, PackConflict> {
        let mut bound = false;
        for (_, earlier) in seen.iter().filter(|(parameter, _)| *parameter == index) {
            if !earlier.same_tail(self) || !earlier.meets(self, crate::declared::agree) {
                return Err(PackConflict::Candidate);
            }
            bound |= !earlier.open;
        }
        Ok(bound)
    }

    /// A list of types written out, with no forwarded pack.
    fn written(types: &[Type]) -> Shape {
        let count = types.len() as u64;
        Shape {
            front: (0..).zip(types.iter().cloned()).collect(),
            back: (0..).zip(types.iter().rev().cloned()).collect(),
            range: (count, Some(count)),
            tail: None,
            fixed_width: true,
            open: false,
        }
    }

    /// GEN-7a.1: a shared unknown tail must start at the same input.
    fn same_tail(&self, other: &Shape) -> bool {
        let (open, closed) = match (self.open, other.open) {
            (false, false) => return true,
            (true, true) => return self.tail.is_some() && self.tail == other.tail,
            (true, false) => (self, other),
            (false, true) => (other, self),
        };
        open.tail_mismatch(closed.front.iter().map(|(_, ty)| Cow::Borrowed(ty)))
            .is_none()
    }

    /// GEN-7a.1, EXPR-7: a written tuple or value list proves a fixed
    /// tail only by giving its own members in order. Widths were checked
    /// before comparing entries. Return the first unproved position.
    fn tail_mismatch<'a>(&self, values: impl Iterator<Item = Cow<'a, Type>>) -> Option<usize> {
        let Some((prefix, source)) = self.tail else {
            return Some(0);
        };
        if !self.fixed_width {
            return Some(prefix);
        }
        values.skip(prefix).enumerate().find_map(|(index, ty)| {
            (!projects(ty.as_ref(), source, index)).then_some(prefix + index)
        })
    }

    /// Every type and the length are settled.
    fn exact(&self) -> bool {
        !self.open && self.front.iter().all(|(_, ty)| whole(ty))
    }

    /// GEN-10: at a known length, the suffix can settle a position
    /// that a variable-width splice hides from the front.
    fn known(&self, position: u64, length: u64) -> Option<&Type> {
        at(&self.front, position).or_else(|| {
            let offset = length.checked_sub(position.checked_add(1)?)?;
            at(&self.back, offset)
        })
    }

    /// GEN-10d: two sources considered on their own.
    fn meets(&self, other: &Shape, agrees: impl Fn(&Type, &Type) -> bool) -> bool {
        let mut lengths = Lengths::default();
        lengths.include(self.range)
            && lengths.include(other.range)
            && self.constrain(other, agrees, &mut lengths).is_ok()
    }

    /// GEN-10d, FN-17b: keep every exclusion for subsequent sources.
    /// Only visit settled positions, even for enormous fixed widths.
    fn constrain(
        &self,
        other: &Shape,
        agrees: impl Fn(&Type, &Type) -> bool,
        lengths: &mut Lengths,
    ) -> Result<(), ShapeConflict> {
        if !self.aligned(other, &agrees) {
            return Err(ShapeConflict::Types);
        }
        self.crossings(other, |a, b, _| agrees(a, b), lengths)
    }

    /// GEN-10: positions counted from the same end agree at every
    /// possible length, so they can constrain the rest of the argument.
    fn aligned(&self, other: &Shape, mut agrees: impl FnMut(&Type, &Type) -> bool) -> bool {
        let mut agree = |left: &[(u64, Type)], right: &[(u64, Type)]| {
            left.iter().all(|(position, ty)| {
                at(right, *position)
                    .is_none_or(|other| !whole(ty) || !whole(other) || agrees(ty, other))
            })
        };
        agree(&self.front, &other.front) && agree(&self.back, &other.back)
    }

    /// GEN-10d: positions counted from opposite ends meet at just one
    /// length. Keep the supplied type first for directional fits (TYPE-10).
    fn crossings(
        &self,
        other: &Shape,
        agrees: impl Fn(&Type, &Type, u64) -> bool,
        lengths: &mut Lengths,
    ) -> Result<(), ShapeConflict> {
        for (front, back, reversed) in [
            (&self.front, &other.back, false),
            (&other.front, &self.back, true),
        ] {
            let same = |left: &Type, right: &Type, length| {
                !whole(left)
                    || !whole(right)
                    || if reversed {
                        agrees(right, left, length)
                    } else {
                        agrees(left, right, length)
                    }
            };
            for (position, left) in front {
                // With a single length, look up the opposite index directly.
                let (low, high) = lengths.range;
                if high == Some(low) {
                    if let Some(offset) = low.checked_sub(*position).and_then(|n| n.checked_sub(1))
                        && let Some(right) = at(back, offset)
                        && !same(left, right, low)
                    {
                        return Err(ShapeConflict::Length);
                    }
                    continue;
                }
                for (from_end, right) in back {
                    if let Some(length) = position
                        .checked_add(*from_end)
                        .and_then(|n| n.checked_add(1))
                        && lengths.contains(length)
                        && !same(left, right, length)
                    {
                        lengths.excluded.insert(length);
                    }
                }
            }
        }
        lengths.trim().then_some(()).ok_or(ShapeConflict::Length)
    }

    /// How the source reads in a message.
    fn describe(&self) -> String {
        let list = |types: &[&Type]| {
            types
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let prefix = run(&self.front);
        if !self.open && prefix.is_empty() {
            return "the empty pack".to_string();
        }
        if !self.open {
            return format!("`{}`", list(&prefix));
        }
        let (low, high) = self.range;
        let lengths = match high {
            Some(high) if high < low => {
                return "a forwarded pack whose bounds admit no length".to_string();
            }
            Some(high) if high == low => format!("{low}"),
            Some(high) => format!("{low} to {high}"),
            None => format!("at least {low}"),
        };
        let mut suffix = run(&self.back);
        suffix.reverse();
        let leading = if prefix.is_empty() {
            String::new()
        } else {
            format!(", led by `{}`", list(&prefix))
        };
        let ending = if suffix.is_empty() {
            String::new()
        } else {
            format!(" and ending in `{}`", list(&suffix))
        };
        // A type between forwarded packs, at the index it has from the
        // start. Where the length is not settled, one after a pack of
        // several widths has an index only from the end.
        let from_end = if high == Some(low) {
            &[][..]
        } else {
            &self.back[suffix.len()..]
        };
        // Where the length is settled, a position the end already names is
        // not told twice.
        let covered = match high {
            Some(high) if high == low => low.saturating_sub(suffix.len() as u64),
            _ => u64::MAX,
        };
        let between =
            self.front[prefix.len()..]
                .iter()
                .filter(|(position, _)| *position < covered)
                .map(|(position, ty)| format!(", with `{ty}` at index {position}"))
                .chain(from_end.iter().map(|(from_end, ty)| {
                    format!(", with `{ty}` at index {from_end} from the end")
                }))
                .collect::<String>();
        format!("a forwarded pack of {lengths} types{leading}{between}{ending}")
    }
}

/// The types settled at the very start, or the very end, of a pack.
fn run(settled: &[(u64, Type)]) -> Vec<&Type> {
    settled
        .iter()
        .zip(0..)
        .take_while(|((position, _), index)| position == index)
        .map(|((_, ty), _)| ty)
        .collect()
}

/// The type `settled` gives `position`, when it gives one.
fn at(settled: &[(u64, Type)], position: u64) -> Option<&Type> {
    settled
        .binary_search_by_key(&position, |(settled, _)| *settled)
        .ok()
        .map(|index| &settled[index].1)
}

/// GEN-10: a sequence with one remaining variable has length
/// `fixed + copies * width`. Its crossings can constrain that pack.
struct SpliceLength {
    index: usize,
    fixed: u64,
    copies: u64,
}

impl SpliceLength {
    fn of(types: &[Type], enclosing: &[GenericParameter], widths: &[Lengths]) -> Option<Self> {
        let mut fixed = 0u64;
        let mut pack = None;
        let mut copies = 0;
        for ty in types {
            if let Some(index) = expanded_pack(ty, enclosing) {
                if let Some(width) = widths[index].single() {
                    fixed = fixed.checked_add(width)?;
                } else {
                    if pack.replace(index).is_some_and(|other| other != index) {
                        return None;
                    }
                    copies += 1;
                }
            } else {
                fixed = fixed.checked_add(1)?;
            }
        }
        Some(Self {
            index: pack?,
            fixed,
            copies,
        })
    }

    fn width(&self, length: u64) -> Option<u64> {
        let remaining = length.checked_sub(self.fixed)?;
        remaining
            .is_multiple_of(self.copies)
            .then(|| remaining / self.copies)
    }
}

/// GEN-10d: a crossing can exclude an interior length that a later
/// source requires. Keep the holes as well as the surviving endpoints.
#[derive(Default, Clone, PartialEq)]
struct Lengths {
    range: (u64, Option<u64>),
    excluded: HashSet<u64>,
}

impl Lengths {
    fn single(&self) -> Option<u64> {
        self.range.1.filter(|&high| high == self.range.0)
    }

    fn contains(&self, length: u64) -> bool {
        length >= self.range.0 && self.range.1.is_none_or(|high| length <= high)
    }

    fn include(&mut self, range: (u64, Option<u64>)) -> bool {
        self.range = intersect(self.range, range);
        self.trim()
    }

    fn trim(&mut self) -> bool {
        let (low, high) = &mut self.range;
        while self.excluded.contains(low) {
            let Some(next) = low.checked_add(1) else {
                return false;
            };
            *low = next;
        }
        if let Some(high) = high {
            while self.excluded.contains(high) {
                let Some(next) = high.checked_sub(1) else {
                    return false;
                };
                *high = next;
            }
            return *low <= *high;
        }
        true
    }
}

/// An argument that says what the pack is, in declared order.
struct Source {
    /// Its parameter; a source written before the arguments has none.
    order: Option<usize>,
    /// Where it is written; none for a source the call wrote earlier.
    at: Option<Location>,
    /// It is the tuple.
    tuple: bool,
    /// A tuple with a splice keeps its symbolic type for argument fitting.
    symbolic: bool,
    shape: Shape,
}

impl Typer<'_> {
    /// Hold the tuple capture `pack` and every function argument that
    /// reflects the same pack to one another (GEN-2, GEN-17, GEN-10). The
    /// first source in declared order binds the pack and the rest are held
    /// to it, each reported once at its own argument. Gives the pack the
    /// call settles, and whether it has been held to its declared bound.
    pub(super) fn settle_shared_pack(
        &mut self,
        list: &SourceUse,
        shared: &SharedPack<'_>,
        pack: TypePackArgument,
    ) -> (TypePackArgument, bool) {
        let generic = &shared.generics[pack.parameter];
        let mut callbacks = self.callbacks_of(shared, generic.at, pack.parameter);
        // GEN-10, ERR-9: an impossible callback gives a tuple neither
        // a place nor a width. Report it before comparing the sources.
        let mut rejected = false;
        callbacks.retain(|callback| {
            let Some(reflection) = callback.reflected.as_deref() else {
                return false;
            };
            if reflection.forwarded_from.is_none() {
                return true;
            }
            let Some(template) = callback.template(shared) else {
                return true;
            };
            let bounds = reflected_bounds(template, generic);
            let range = intersect(callback.range, bounds);
            if range.1.is_some_and(|high| high < range.0) {
                let (low, high) = intersect(callback.range, template.bounds);
                if high.is_some_and(|high| high < low)
                    || !callback.known_tail
                    || !concrete_checked(shared, pack.parameter, callback.range.0)
                {
                    self.impossible_callback(callback.at, &generic.name);
                }
                rejected = true;
                return false;
            }
            true
        });
        let (pack, mut held, settled) = self.settle_sources(shared, pack, &callbacks);
        // GEN-10: a function that forwards a pack of its own reflected no
        // count, so the width the call settled is held to the bounds here,
        // the function type's own among them, once. A forwarded tuple whose
        // packs each have one width settles one width too (GEN-10c.2).
        // The width is what every source that was not reported admits
        // together: a tuple of several widths and a function that forwards
        // a pack of its own settle one between them, and a source that
        // disagreed has said so and gives none.
        let width = if pack.forwarded_from.is_none() {
            Some(pack.types.len() as u64)
        } else {
            let range = settled
                .as_ref()
                .map(|lengths| lengths.range)
                .unwrap_or_else(|| self.call_pack_widths(&pack));
            match range {
                (low, Some(high)) if low == high => Some(low),
                _ => None,
            }
        };
        if let Some(width) = width {
            held |= self.hold_callback_width(list, shared, pack.parameter, &callbacks, width);
        } else if let Some(mut range) = settled {
            // An open tuple can still rule out every width that the
            // template admits, even though no single width was settled.
            for callback in &callbacks {
                let Some(template) = callback.template(shared) else {
                    continue;
                };
                if !range.include(reflected_bounds(template, generic)) {
                    self.impossible_callback(callback.at, &generic.name);
                    rejected = true;
                    break;
                }
            }
        }
        (pack, held || rejected)
    }

    /// GEN-10: a concrete callback has already checked the generic's
    /// bound at its own argument. Each forwarding callback also has
    /// its own template bound, including one with an empty tail.
    fn hold_callback_width(
        &mut self,
        list: &SourceUse,
        shared: &SharedPack<'_>,
        parameter: usize,
        callbacks: &[Callback<'_>],
        width: u64,
    ) -> bool {
        let generic = &shared.generics[parameter];
        // A concrete callback checked the count even if a different
        // input type subsequently ruled it out as a binding.
        let mut held = concrete_checked(shared, parameter, width);
        for callback in callbacks {
            let Some(reflected) = callback.reflected.as_deref() else {
                continue;
            };
            if reflected.forwarded_from.is_none() {
                continue;
            }
            let Some(reflects) = callback.template(shared) else {
                continue;
            };
            let bounds = if held {
                reflects.bounds
            } else {
                reflected_bounds(reflects, generic)
            };
            held = true;
            self.check_pack_width(list, &generic.name, bounds, width, |_| callback.at);
        }
        held
    }

    /// Settle the pack from its sources, and say whether a reflection that
    /// read the pack's width has held it to its declared bound. Also gives
    /// the lengths every source not reported admits together, when there
    /// were sources to read.
    fn settle_sources(
        &mut self,
        shared: &SharedPack<'_>,
        pack: TypePackArgument,
        callbacks: &[Callback<'_>],
    ) -> (TypePackArgument, bool, Option<Lengths>) {
        let at = shared.generics[pack.parameter].at;
        let name = shared.generics[pack.parameter].name.clone();
        if callbacks.is_empty() {
            return (pack, false, None);
        }
        // A splice no length can fill takes no place in the tuple (GEN-10).
        let pack = self.without_empty_splices(pack);
        let evidence: Vec<_> = shared
            .tuples
            .iter()
            .filter(|(_, pattern, _)| mentions(pattern, &[at]))
            .collect();
        // GEN-2b.1: a pack that the call wrote, or that its place gave, is
        // decided before any tuple, though one was read to decide another
        // generic (#1770).
        let (mut pack, tuple) = if shared.placed[pack.parameter] {
            (pack, None)
        } else {
            let tuple = evidence.iter().map(|(slot, ..)| *slot).min();
            self.first_whole_tuple(shared, &evidence, pack, tuple)
        };
        if let Some(slot) = tuple {
            let written = (shared.assigned.iter()).find(|entry| entry.slot == Some(slot));
            for callback in callbacks {
                if let Some(written) = written {
                    self.restore_deferred_entries(
                        &mut pack,
                        shared.generics,
                        (shared.patterns[slot], &written.value),
                        callback.original.forwarded_from,
                        callback.original.types.len(),
                        callback.range,
                    );
                }
                restore_projected_pack(
                    &mut pack,
                    callback.original.forwarded_from,
                    callback.original.types.len(),
                    callback.range,
                );
            }
        }
        pack.key_source = match pack.types.as_slice() {
            [Type::Parameter { at, .. }] => callbacks
                .first()
                .and_then(|callback| callback.key_source)
                .filter(|source| source == at),
            _ => None,
        };
        let lead = callbacks.iter().find(|callback| callback.exact().is_some());
        let tuple_first = match (tuple, lead) {
            (Some(tuple), Some(lead)) => tuple < lead.slot,
            _ => true,
        };
        // Functions forwarding a pack settle their own leading types, and a
        // tuple after them is fitted to those types (EXPR-5), whether or not
        // a concrete function follows. A pack the call wrote, or a result
        // place gave, has no tuple to fit.
        // EXPR-5, GEN-2: restoring a projected suffix leaves the written
        // prefix contextual even when an equality settles the callback.
        // A tuple passed by name keeps its own fixed types.
        let contextual_prefix = pack.forwarded_from.is_some()
            && shared
                .assigned
                .iter()
                .any(|entry| entry.slot == tuple && typed_by_place(&entry.value));
        let leading: Vec<&TypePackArgument> = match tuple {
            Some(tuple) if tuple_first || contextual_prefix => callbacks
                .iter()
                .filter(|callback| callback.slot < tuple)
                .filter_map(|callback| callback.reflected.as_deref())
                .collect(),
            _ => Vec::new(),
        };
        self.fit_leading(&mut pack, &leading);
        let sources = self.sources_of(shared, callbacks, &pack, tuple);
        let (_, lengths) = self.hold_sources(&sources, &name);
        let range = Some(lengths);
        let complete = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        if complete && tuple_first {
            // The tuple binds the pack; a function that matches gives it
            // its names.
            let equal = callbacks.iter().filter_map(Callback::bound).find(|bound| {
                bound
                    .types
                    .iter()
                    .map(|ty| self.without_empty_splices_in(ty))
                    .eq(pack.types.iter().cloned())
            });
            let bounded = callbacks.iter().filter_map(Callback::exact).any(|exact| {
                exact.forwarded_from.is_none() && exact.types.len() == pack.types.len()
            });
            let bound = equal.map_or(pack, |bound| self.without_nested_splices(bound));
            return (bound, bounded, range);
        }
        // GEN-7a.1, GEN-17a: a stated tuple equal to the naming
        // callback's inputs takes its concrete keys in either order.
        if pack.forwarded_from.is_some() {
            if let Some(callback) = callbacks.first()
                && let Some(bound) = callback.bound()
                && let Some(types) = self.known_tuple_entries(&pack.types)
            {
                let bound = self.without_nested_splices(bound);
                if bound.types == types {
                    // GEN-10: even an empty forwarded tail leaves the
                    // width check to the call. Its fixed keys still count.
                    return (bound, !callback.known_tail, range);
                }
            }
            return (pack, false, range);
        }
        match lead.and_then(|callback| callback.bound().map(|bound| (callback, bound))) {
            // A function that forwards a pack read no count.
            Some((callback, bound)) => (
                self.without_nested_splices(bound),
                !callback.known_tail,
                range,
            ),
            None => (pack, false, range),
        }
    }

    /// GEN-7a.1, GEN-17a: [`restore_projected_pack`] for a tuple written with
    /// entries of a value pack, `(rest[0],)`, whose types only an instance
    /// gives (FN-19). Where each stands says which member it is. A capture
    /// that they do not prove whole stays as it was. In an instance the
    /// callback has its types, and there is nothing to restore (GEN-7e).
    fn restore_deferred_entries(
        &self,
        capture: &mut TypePackArgument,
        generics: &[GenericParameter],
        (pattern, node): (&Type, &SourceUse),
        source: Option<Location>,
        prefix: usize,
        range: (u64, Option<u64>),
    ) {
        if !capture.types.iter().any(Type::is_untold)
            || source.is_none_or(|source| self.instance_pack(source).is_some())
        {
            return;
        }
        let Type::Tuple(wanted) = pattern else { return };
        let node = node.ungrouped();
        if !matches!(node.view().aggregate(), Some(Aggregate::Product)) {
            return;
        }
        let marker = wanted.iter().position(|ty| {
            matches!(ty, Type::Parameter { .. })
                && expanded_pack(ty, generics) == Some(capture.parameter)
        });
        let entries = written_entries(&node);
        let Some(span) = marker
            .and_then(|index| expansion(wanted, index, entries.len(), generics))
            .filter(|span| span.len() == capture.types.len())
        else {
            return;
        };
        let mut restored = capture.clone();
        for (ty, entry) in restored.types.iter_mut().zip(&entries[span]) {
            if ty.is_untold()
                && let Some(member) = self.type_pack_member(entry)
            {
                *ty = member;
            }
        }
        restore_projected_pack(&mut restored, source, prefix, range);
        if restored.forwarded_from.is_some() {
            *capture = restored;
        }
    }

    /// GEN-17a. Passing the caller's naming callback with the same
    /// fixed prefix preserves the names of its whole remaining pack.
    fn callback_forwards_keys(
        &self,
        source: Location,
        reflected: &TypePackArgument,
        given: Option<&Expr>,
    ) -> bool {
        let own = &self.env.signature.parameters;
        let Some(named) = names_pack(own.iter().map(|own| &own.ty), source) else {
            return false;
        };
        // GEN-7e: an instance has the keys themselves, so none are to come.
        if self.instance_pack(source).is_some() {
            return false;
        }
        let whole = reflected.types.is_empty()
            && reflected.forwarded_from == Some(source)
            && (reflected.reflected.as_ref())
                .is_some_and(|inputs| inputs.prefix.len() == inputs.fixed);
        let passed = given.is_some_and(|value| {
            matches!(&value.kind, ExprKind::StaticCallable(callee)
                if matches!(**callee, Callee::Parameter { parameter, .. } if parameter == named))
        });
        whole && passed && !own[named].has_default
    }

    /// GEN-10: no count of the other arguments can satisfy this callback.
    fn impossible_callback(&mut self, at: Location, name: &str) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::PACK_CARDINALITY,
            at,
            format!("the forwarded bounds for pack `{name}` admit no length"),
            "GEN-10",
        ));
    }

    /// GEN-2, GEN-17: keep the first complete binding even if another
    /// argument disagrees. A rejected callback supplies neither a binding
    /// nor a place for a later value (ERR-9).
    pub(super) fn settle_reflections(
        &mut self,
        list: &SourceUse,
        shared: &SharedPack<'_>,
        parameter: usize,
        slots: &[Slot<'_>],
        computed: bool,
    ) -> Reflections {
        let generic = &shared.generics[parameter];
        let mut callbacks = self.callbacks_of(shared, generic.at, parameter);
        // GEN-10: the caller and its own function type can already
        // disagree, before any other argument constrains the pack.
        callbacks.retain(|callback| {
            if callback.reflected.is_some()
                && callback.range.1.is_some_and(|high| high < callback.range.0)
            {
                self.impossible_callback(callback.at, &generic.name);
                return false;
            }
            callback.reflected.is_some()
        });
        let sources = self.callback_sources(&callbacks);
        let (reported, lengths) = self.hold_sources(&sources, &generic.name);
        callbacks.retain(|callback| !reported.contains(&callback.at));
        if let Some(pack) = callbacks.iter().find_map(Callback::bound) {
            let pack = self.without_nested_splices(pack);
            let held = self.hold_callback_width(
                list,
                shared,
                parameter,
                &callbacks,
                pack.types.len() as u64,
            );
            return Reflections::Bound(pack, held);
        }

        // FN-8, GEN-10: each value slot supplies a width. Assignment
        // already checked the generic's bound on those values.
        let mut range = lengths.range;
        for callback in &callbacks {
            let Some(template) = callback.template(shared) else {
                continue;
            };
            let bounds = reflected_bounds(template, generic);
            let (low, high) = intersect(range, bounds);
            // The callbacks must admit a width before any values can
            // supply it. Never check the values against an empty range.
            if let Some(high) = high
                && high < low
            {
                let count = range.0.max(high);
                self.check_pack_width(list, &generic.name, bounds, count, |excess| {
                    // The callback supplying the excess input may differ
                    // from the one whose template limits the count.
                    callbacks
                        .iter()
                        .find(|source| source.range.0 > excess as u64)
                        .map_or(callback.at, |source| source.at)
                });
                return Reflections::Open(Vec::new());
            }
            // Assignment already checked the generic on the values.
            range = intersect(range, template.bounds);
        }
        for (slot, input) in slots.iter().enumerate() {
            if input.type_pack == Some(parameter) {
                let given: Vec<_> = shared
                    .assigned
                    .iter()
                    .filter(|entry| entry.slot == Some(slot))
                    .map(|entry| entry.value.at())
                    .collect();
                self.check_value_pack_count(list, &generic.name, range, &given, computed);
                // GEN-7a.1, EXPR-7: inspect the actual projections. A
                // computed spread waits for GEN-7j.
                let count = given.len() as u64;
                if !computed
                    && list.spreads().next().is_none()
                    && reported.is_empty()
                    && count >= range.0
                    && range.1.is_none_or(|high| count <= high)
                    && let Some(source) = sources.iter().find(|s| s.shape.open)
                    && let Some(callback) = source.at
                {
                    let mut values: Vec<_> = shared
                        .assigned
                        .iter()
                        .zip(shared.values)
                        .filter(|(entry, _)| entry.slot == Some(slot))
                        .collect();
                    // FN-8b, GEN-17a: each value stands at the input of the
                    // first callback that it names.
                    if let Some(reflected) = callbacks
                        .first()
                        .and_then(|naming| naming.reflected.as_deref())
                    {
                        let names = values.iter().map(|(entry, _)| entry.name_text());
                        let entries = entries_by_name(&reflected.keys, names);
                        values = in_entry_order(entries, values);
                    }
                    let given: Vec<_> = values.iter().map(|(entry, _)| entry.value.at()).collect();
                    let values = values.into_iter().map(|(entry, value)| {
                        if let Some(value) = value {
                            return self
                                .deferred_entry_type(&entry.value, value)
                                .map_or(Cow::Borrowed(&value.ty), Cow::Owned);
                        }
                        // Pack arguments can still be waiting for their place.
                        if takes_its_type(&entry.value) || !self.may_reread() {
                            return Cow::Owned(Type::Unknown);
                        }
                        let mark = self.mark();
                        let value = self.read_source(&entry.value, None);
                        let entry = self.deferred_entry_type(&entry.value, &value);
                        self.take_back(mark, false);
                        Cow::Owned(entry.unwrap_or(value.ty))
                    });
                    let Some(index) = source.shape.tail_mismatch(values) else {
                        continue;
                    };
                    let at = if source.order < Some(slot) {
                        given.get(index).copied().unwrap_or(callback)
                    } else {
                        callback
                    };
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        at,
                        format!(
                            "the values are not known to match the forwarded pack `{}`",
                            generic.name
                        ),
                        "GEN-7a",
                    ));
                }
            }
        }
        Reflections::Open(
            callbacks
                .into_iter()
                .filter_map(|callback| callback.reflected.map(Cow::into_owned))
                .map(|pack| self.without_nested_splices(pack))
                .collect(),
        )
    }

    /// The types functions settle before their own forwarded packs take the
    /// place of the tuple's at those positions, the first function to settle
    /// a position deciding it. Only the types before the tuple's first
    /// forwarded pack have a position the call knows.
    fn fit_leading(&self, pack: &mut TypePackArgument, leading: &[&TypePackArgument]) {
        let known = pack
            .types
            .iter()
            .position(|ty| self.is_pack_marker(ty))
            .unwrap_or(pack.types.len());
        let mut claimed = vec![false; known];
        for reflected in leading {
            for (position, settled) in reflected.types.iter().enumerate().take(known) {
                if !claimed[position] && whole(settled) {
                    pack.types[position] = self.without_empty_splices_in(settled);
                    claimed[position] = true;
                }
            }
        }
    }

    /// The pack with the empty splices of the tuples in its types left out,
    /// the types and names it has otherwise kept (GEN-10).
    fn without_nested_splices(&self, mut pack: TypePackArgument) -> TypePackArgument {
        for ty in &mut pack.types {
            *ty = self.without_empty_splices_in(ty);
        }
        pack
    }

    /// The pack without its empty splices, those of the tuples in its types
    /// included. A pack that forwards no other is then a plain one.
    fn without_empty_splices(&self, mut pack: TypePackArgument) -> TypePackArgument {
        for ty in &mut pack.types {
            if matches!(ty, Type::Tuple(_)) {
                *ty = self.without_empty_splices_in(ty);
            }
        }
        let keep: Vec<bool> = pack
            .types
            .iter()
            .map(|ty| !self.is_empty_splice(ty))
            .collect();
        if keep.iter().all(|keep| *keep) {
            return pack;
        }
        let mut index = 0;
        pack.types.retain(|_| {
            index += 1;
            keep[index - 1]
        });
        let mut index = 0;
        let mut position = 0;
        pack.keys.retain_mut(|key| {
            index += 1;
            if !keep.get(index - 1).copied().unwrap_or(true) {
                return false;
            }
            if matches!(key, PackKey::Position(_)) {
                *key = PackKey::Position(position);
            }
            position += 1;
            true
        });
        pack.tuple_sources.retain(|source| {
            pack.types
                .iter()
                .any(|ty| matches!(ty, Type::Parameter { at, .. } if at == source))
        });
        pack.forwarded_from = pack.tuple_sources.first().copied();
        pack
    }

    /// The first tuple the call gives that is whole binds the pack, where
    /// an earlier one still left types open (GEN-2). Gives the pack, and the
    /// parameter of the tuple it came from.
    fn first_whole_tuple(
        &self,
        shared: &SharedPack<'_>,
        evidence: &[&(usize, &Type, &Type)],
        pack: TypePackArgument,
        tuple: Option<usize>,
    ) -> (TypePackArgument, Option<usize>) {
        if pack.forwarded_from.is_some() || pack.types.iter().all(whole) {
            return (pack, tuple);
        }
        evidence
            .iter()
            .find_map(|(slot, pattern, actual)| {
                let tuple = self.whole_capture(shared, pattern, actual, pack.parameter)?;
                // A splice no length can fill takes no place there either.
                Some((self.without_empty_splices(tuple), Some(*slot)))
            })
            .unwrap_or((pack, tuple))
    }

    /// GEN-2b.4, GEN-10: the pack at `parameter` as `actual`, given to a
    /// place of type `pattern`, captures it at any depth and however often
    /// `pattern` writes it. `None` where a part that names the pack is not
    /// whole. The packs beside it have the widths the call settled.
    fn whole_capture(
        &self,
        shared: &SharedPack<'_>,
        pattern: &Type,
        actual: &Type,
        parameter: usize,
    ) -> Option<TypePackArgument> {
        let generics = shared.generics;
        let at = generics[parameter].at;
        let pattern = bind_packs(pattern, generics, &|index| {
            let own = generics[index].at;
            let (_, width) = shared.widths.iter().find(|(pack, _)| *pack == own)?;
            (own != at).then(|| vec![Type::Unknown; *width])
        });
        if !supplies_pack(&pattern, actual, at, generics).whole {
            return None;
        }
        let mut found = vec![None; generics.len()];
        infer(&pattern, actual, generics, &mut found);
        tuple_pack_bindings(generics, &mut found, &self.env.signature.generics)
            .into_iter()
            .find(|pack| pack.parameter == parameter)
            .filter(|pack| pack.types.iter().all(whole))
    }

    /// What each argument that names the pack says of it, in declared order.
    fn sources_of(
        &self,
        shared: &SharedPack<'_>,
        callbacks: &[Callback<'_>],
        pack: &TypePackArgument,
        tuple: Option<usize>,
    ) -> Vec<Source> {
        let tuple_at = tuple.and_then(|slot| {
            shared
                .assigned
                .iter()
                .find(|entry| entry.slot == Some(slot))
                .map(|entry| entry.value.at())
        });
        let mut sources = vec![Source {
            order: tuple,
            at: tuple_at,
            tuple: true,
            symbolic: pack.forwarded_from.is_some(),
            shape: self.tuple_shape(pack),
        }];
        sources.extend(self.callback_sources(callbacks));
        sources.sort_by_key(|source| source.order);
        sources
    }

    /// GEN-7a.1, GEN-3c: only positive type equalities give the body
    /// the entries of a caller pack. Keep the original HIR for instances.
    pub(super) fn stated_entries(&self, source: Location) -> Option<Vec<Type>> {
        if self.stated_widths(source) == (0, Some(0)) {
            return Some(Vec::new());
        }
        let generics = &self.env.signature.generics;
        let index = generics.iter().position(|g| g.at == source)?;
        let mut found = vec![None; generics.len()];
        super::quantifiers::bind_type_equalities(
            (self.env.program, None),
            self.env.declaration,
            generics,
            &[],
            &[],
            &mut found,
        );
        if let Some(Argument::Type(Type::Tuple(types))) = found[index].take() {
            return Some(types);
        }
        // In tuple<...Us> == tuple<T>, T is symbolic, not a second
        // inference variable to solve at this call (GEN-7a.1).
        self.stated_tuple_packs(&[source])
            .into_iter()
            .next()
            .map(|pack| pack.types)
    }
}

impl PackFacts for Typer<'_> {
    /// GEN-7a.1, GEN-10: expand only entries established in the declaration.
    fn known_tuple_entries(&self, types: &[Type]) -> Option<Vec<Type>> {
        let mut expanded = Vec::new();
        let mut start = 0;
        for (i, ty) in types.iter().enumerate() {
            if let Type::Parameter { at, .. } = ty
                && self.is_pack_marker(ty)
                && let Some(entries) = self.stated_entries(*at)
            {
                expanded.extend_from_slice(&types[start..i]);
                expanded.extend(entries);
                start = i + 1;
            }
        }
        if start == 0 {
            return None;
        }
        expanded.extend_from_slice(&types[start..]);
        Some(expanded)
    }

    /// GEN-7a.1, EXPR-7: a tuple literal rebuilding a fixed tail has
    /// one place per projection. Never allocate from a declared bound
    /// alone, since a pack can be much larger than the written tuple.
    fn projected_places(&self, types: &[Type], count: usize) -> Option<Vec<Type>> {
        let (tail @ Type::Parameter { at, name }, prefix) = types.split_last()? else {
            return None;
        };
        if !self.is_pack_marker(tail)
            || prefix
                .iter()
                .any(|ty| self.is_pack_marker(ty) || matches!(ty, Type::Expansion { .. }))
        {
            return None;
        }
        let width = count.checked_sub(prefix.len())? as u64;
        if self.stated_widths(*at) != (width, Some(width)) {
            return None;
        }
        let by_position = super::pack_lengths::keyed_by_name(self.env.program, *at);
        let mut places = prefix.to_vec();
        for index in 0..i64::try_from(width).ok()? {
            places.push(super::pack_lengths::indexed_member(
                (*at, name.clone()),
                index,
                by_position,
                None,
            ));
        }
        Some(places)
    }

    /// EXPR-7, GEN-7a.1: a positional projection of a stated sequence
    /// has the type at that position, independently of callback names.
    fn stated_projection(&self, ty: &Type) -> Option<Type> {
        let Type::PackMember {
            pack,
            key:
                Constant {
                    value: ConstantValue::Int(index),
                    ..
                },
            by_position,
            sequence: None,
            ..
        } = ty
        else {
            return None;
        };
        // EXPR-7, GEN-17a: positional packs canonicalize both forms
        // to false. Only a named pack distinguishes a key from an offset.
        if !*by_position && super::pack_lengths::keyed_by_name(self.env.program, *pack) {
            return None;
        }
        let entries = self.stated_entries(*pack)?;
        let position = crate::hir::resolve_index(*index, entries.len())?;
        Some(entries[position].clone())
    }
}

impl Typer<'_> {
    /// Known positions and widths in a tuple capture (GEN-10).
    fn tuple_shape(&self, pack: &TypePackArgument) -> Shape {
        self.tuple_shape_with_widths(pack, &[])
    }

    /// GEN-10: a sibling tuple can fix a splice width without fixing its types.
    fn tuple_shape_with_widths(&self, pack: &TypePackArgument, widths: &[Lengths]) -> Shape {
        let normalized;
        let pack = if let Some(types) = self.known_tuple_entries(&pack.types) {
            normalized = TypePackArgument::positional(pack.parameter, types);
            &normalized
        } else {
            pack
        };
        let splice = |ty: &Type| self.is_pack_marker(ty) || matches!(ty, Type::Expansion { .. });
        let enclosing = &self.env.signature.generics;
        // Only a pack stands for several types; an ordinary parameter is
        // one. A pack of one width moves the types after it by that width,
        // and one of several ends what is settled from that side.
        let width = |ty: &Type| -> Option<u64> {
            if !splice(ty) {
                return Some(1);
            }
            if let Some(index) = expanded_pack(ty, enclosing)
                && let Some(count) = widths.get(index).and_then(Lengths::single)
            {
                return Some(count);
            }
            let sequence = TypePackArgument::positional(0, vec![ty.clone()]);
            match tuple_pack_cardinality(&sequence, enclosing, self.env.program) {
                (low, Some(high)) if low == high => Some(low),
                _ => None,
            }
        };
        let settled = |types: &mut dyn Iterator<Item = &Type>| {
            let mut found = Vec::new();
            let mut position = 0u64;
            for ty in types {
                // A position that cannot be counted past is not told; the
                // widths so far already fill a pack of any length.
                if position == u64::MAX {
                    break;
                }
                if !splice(ty) {
                    found.push((position, ty.clone()));
                }
                let Some(width) = width(ty) else {
                    break;
                };
                let Some(next) = position.checked_add(width) else {
                    break;
                };
                position = next;
            }
            found
        };
        let mut range = self.call_pack_widths(pack);
        if !widths.is_empty()
            && let Some(total) = pack
                .types
                .iter()
                .try_fold(0u64, |n, ty| n.checked_add(width(ty)?))
        {
            range = intersect(range, (total, Some(total)));
        }
        Shape {
            front: settled(&mut pack.types.iter()),
            back: settled(&mut pack.types.iter().rev()),
            range,
            fixed_width: range.1 == Some(range.0),
            tail: match pack.types.split_last() {
                Some((ty @ Type::Parameter { at, .. }, prefix))
                    if self.is_pack_marker(ty) && !prefix.iter().any(splice) =>
                {
                    Some((prefix.len(), *at))
                }
                _ => None,
            },
            open: pack.types.iter().any(splice),
        }
    }

    /// GEN-10: keep a written splice in the declaration and expand it
    /// when the caller's instance supplies its sequence.
    pub(super) fn written_type_pack(&self, index: usize, types: Vec<Type>) -> TypePackArgument {
        let mut written = TypePackArgument::positional(index, types);
        let enclosing = &self.env.signature.generics;
        written.mark_sources(|ty| Some(enclosing[expanded_pack(ty, enclosing)?].at));
        if let Some(packs) = self.env.inputs.type_packs {
            packs.place_forwarded(&mut written);
        } else if !written.tuple_sources.is_empty() {
            let packs = self.stated_tuple_packs(&written.tuple_sources);
            PackTypes::new(enclosing, &packs).place_forwarded(&mut written);
        }
        written
    }

    /// GEN-29a.4, GEN-7a.1: a positive tuple equality states entries
    /// directly, including ordinary parameters of the enclosing body.
    fn stated_tuple_packs(&self, sources: &[Location]) -> Vec<TypePackArgument> {
        let enclosing = &self.env.signature.generics;
        let mut packs = Vec::new();
        if let Some(condition) = self.env.declaration.stated_condition(self.env.program) {
            let mut equalities = Vec::new();
            super::requirements::conjoined_terms(
                &condition,
                &|term| term.predicate() == Some(crate::body::terms::Predicate::Equal),
                &mut equalities,
            );
            for equality in equalities {
                let Some((a, b)) = equality.predicate_pair() else {
                    continue;
                };
                for (lhs, rhs) in [(&a, &b), (&b, &a)] {
                    let Some(Type::Tuple(left)) = self.env.written_of(lhs.owner, lhs.used) else {
                        continue;
                    };
                    let [Type::Parameter { at, .. }] = left.as_slice() else {
                        continue;
                    };
                    if !sources.contains(at) {
                        continue;
                    }
                    let Some(Type::Tuple(types)) = self.env.written_of(rhs.owner, rhs.used) else {
                        continue;
                    };
                    if types
                        .iter()
                        .any(|ty| expanded_pack(ty, enclosing).is_some())
                    {
                        continue;
                    }
                    if let Some(slot) = enclosing.iter().position(|g| g.at == *at) {
                        packs.push(TypePackArgument::positional(slot, types.clone()));
                    }
                }
            }
        }
        packs
    }

    /// GEN-32. A symbolic splice stands for a sequence of argument places.
    /// Keep the marker in the tuple while fitting each supplied entry.
    pub(super) fn tuple_argument_type(
        &self,
        signature: &Signature,
        packs: &[TypePackArgument],
        place: Place,
    ) -> Option<Type> {
        let Place::Pack(slot, position) = place else {
            return None;
        };
        let generic = type_pack(&signature.parameters[slot], &signature.generics)?;
        let pack = packs.iter().find(|pack| pack.parameter == generic)?;
        if pack.tuple_sources.is_empty() {
            return None;
        }
        let position = i64::try_from(position).ok()?;
        super::pack_lengths::tuple_element(self.env.program, &pack.types, position)
    }

    fn symbolic_type(&self, ty: &Type) -> bool {
        ty.any_part(
            &|part| self.is_pack_marker(part) || matches!(part, Type::Expansion { .. }),
            &|_| false,
        )
    }

    /// GEN-7, GEN-8, GEN-10: check what the declaration already settles.
    /// Preserve the source constant for the instance to fit again.
    pub(super) fn symbolic_pack_value(
        &mut self,
        node: &SourceUse,
        expected: &Type,
        name: &str,
    ) -> Option<Constant> {
        if !self.symbolic_type(expected) {
            return None;
        }
        let read = self
            .dependent_dictionary(node, expected)
            .unwrap_or_else(|| match self.typed_value(node.view(), None) {
                Err(Fault::NotConstant) => self.computed_value(node.view(), None),
                read => read,
            });
        // ERR-9: named_generics or the explicit argument reader may
        // already have reported a failure before the pack was inferred.
        let reported = self.results.diagnostics.as_slice().iter().any(|report| {
            report.primary == node.at()
                && matches!(
                    report.code.as_str(),
                    codes::GENERIC_ARGUMENT_CONSTANT
                        | codes::CONSTANT_FAILURE
                        | codes::TYPE_MISMATCH
                )
        });
        if !reported {
            let place = format!("the generic value parameter `{name}`");
            let refusal = |why: Refused| why.report(node.at(), &format!("`{name}`"));
            let report =
                match &read {
                    Err(Fault::NotConstant) => Some(refusal(Refused::NoConstant(
                        "the compiler does not know its value here",
                    ))),
                    Ok(value) if value.evaluation_failed() => Some(refusal(Refused::Fails)),
                    Ok(value) => {
                        self.symbolic_value_fault(value, expected)
                            .and_then(|(fault, target)| {
                                // EXPR-5: the location and parameter name refer to
                                // the whole argument, even if one entry failed.
                                if matches!(fault, Fault::Mismatch(_)) && target != *expected {
                                    return Fault::Mismatch(value.ty().cloned().map(Box::new))
                                        .report(node.at(), &place, expected);
                                }
                                fault.report(node.at(), &place, &target)
                            })
                    }
                    Err(fault) => fault.report(node.at(), &place, expected),
                };
            if let Some(report) = report {
                self.report_branch_admission(report);
            } else {
                self.results.defer_type_fit();
            }
        }
        Some(Constant {
            text: constant_text(node),
            value: read.map_or(ConstantValue::Unknown, |read| read.value),
        })
    }

    /// GEN-7, GEN-10: all occurrences in this argument share the caller's
    /// widths. Revisit earlier positions if a later sibling narrowed the choices.
    fn symbolic_value_fault(&self, value: &Typed, expected: &Type) -> Option<(Fault, Type)> {
        let mut widths = self
            .env
            .signature
            .generics
            .iter()
            .map(|generic| {
                let mut choices = Lengths::default();
                if let GenericKind::Pack { minimum, maximum } = generic.kind {
                    choices.range = super::pack_lengths::pack_lengths(self.env.program, generic.at)
                        .unwrap_or((minimum, maximum));
                }
                choices
            })
            .collect::<Vec<_>>();
        loop {
            let before = widths.clone();
            let fault = self.symbolic_entry_fault(value, expected, &mut widths);
            if fault.is_some() || widths == before {
                return fault;
            }
        }
    }

    /// EXPR-5, TYPE-7, TYPE-14: a literal takes context at each known
    /// position. Keep that position's type for diagnostics such as a
    /// missing enum member, even when the outer tuple is still open.
    fn symbolic_entry_fault(
        &self,
        value: &Typed,
        expected: &Type,
        widths: &mut [Lengths],
    ) -> Option<(Fault, Type)> {
        let fit = || {
            crate::constant::fit(value.clone(), Some(expected), self.env.program)
                .err()
                .map(|fault| (fault, expected.clone()))
        };
        let Some(actual) = value.ty() else {
            return fit();
        };
        // GEN-13a: constant::fit leaves struct arguments to the typer.
        // Keep walking literal entries down to each applied struct.
        if !self.symbolic_type(actual)
            && !crate::declared::names_parameter(expected)
            && !self.symbolic_type(expected)
        {
            let fault = fit();
            if fault.is_some() || !expected.any_part(&crate::constant::struct_place, &|_| false) {
                return fault;
            }
        }
        let mismatch = || {
            (
                Fault::Mismatch(Some(Box::new(actual.clone()))),
                expected.clone(),
            )
        };
        // TYPE-8, TYPE-14: only a whole value (including a literal entry)
        // can widen. Children of an existing aggregate keep their types.
        if expected.is_any_box() {
            return fit();
        }
        let (given, target) = match expected {
            Type::Nullable(inner) => (crate::constant::non_null(actual), inner.as_ref()),
            _ => (actual, expected),
        };
        let parts = &value.parts;
        match (given, target) {
            (Type::Tuple(types), Type::Tuple(wanted)) if !parts.is_empty() => {
                if self.symbolic_widths_differ(types, wanted, widths) {
                    return Some(mismatch());
                }
                let shape = self.tuple_shape_with_widths(
                    &TypePackArgument::positional(0, wanted.clone()),
                    widths,
                );
                parts.iter().enumerate().find_map(|(index, part)| {
                    let place = shape.known(index as u64, parts.len() as u64)?;
                    self.symbolic_entry_fault(part, place, widths)
                })
            }
            (Type::List { element: own, .. }, Type::List { element, size })
                if !parts.is_empty()
                    || (own.is_untold()
                        && matches!(&value.value, ConstantValue::List(entries) if entries.is_empty())) =>
            {
                // TYPE-10: a literal's type has no size mark. Its entries
                // give the length, including for an empty literal.
                if let Some(size) = size
                    && let Some(count) = super::fit::entry_count(parts.len())
                    && size.value.same(&count.value) == Some(false)
                {
                    let list = Type::list((**own).clone(), Some(count));
                    return Some((Fault::Mismatch(Some(Box::new(list))), expected.clone()));
                }
                parts
                    .iter()
                    .find_map(|part| self.symbolic_entry_fault(part, element, widths))
            }
            (Type::Set(_), Type::Set(element)) if !parts.is_empty() => parts
                .iter()
                .find_map(|part| self.symbolic_entry_fault(part, element, widths)),
            (Type::Dict { .. }, Type::Dict { key, value: item }) if !parts.is_empty() => {
                // GEN-10, EXPR-9: even a concrete destination can receive
                // a key with a splice. Check its fixed positions without
                // counting the splice as one tuple element.
                let fixed_key = whole(key)
                    && !crate::declared::names_parameter(key)
                    && !self.symbolic_type(key);
                let check_arguments = key.any_part(&crate::constant::struct_place, &|_| false);
                let mut settled = Vec::new();
                for entry in parts {
                    let source = entry.parts.first()?;
                    let ready = fixed_key && !source.ty().is_some_and(|ty| self.symbolic_type(ty));
                    if (!ready || check_arguments)
                        && let Some(fault) = self.symbolic_entry_fault(source, key, widths)
                    {
                        return Some(fault);
                    }
                    if ready {
                        settled.push(entry.clone());
                    }
                }
                // EXPR-9: compare all settled keys after conversion, even
                // when another key or the values still depend on a pack.
                if !settled.is_empty() {
                    let pair = Type::Tuple(vec![(**key).clone(), Type::Unknown]);
                    if let Err(fault) = crate::constant::refitted(
                        settled,
                        crate::constant::Keyed::Key,
                        &pair,
                        self.env.program,
                    ) {
                        return Some((fault, (**key).clone()));
                    }
                }
                parts
                    .iter()
                    .find_map(|entry| self.symbolic_entry_fault(entry.parts.get(1)?, item, widths))
            }
            _ => self
                .symbolic_part_differs(given, target, false, widths)
                .then(mismatch),
        }
    }

    /// TYPE-3, GEN-10: an existing compound element occupies one fixed
    /// position even if a sequence inside it has a variable width.
    /// TYPE-10: once a container requires identity, its descendants
    /// cannot drop a list extent, even through an intervening tuple.
    fn symbolic_part_differs(
        &self,
        actual: &Type,
        expected: &Type,
        invariant: bool,
        widths: &mut [Lengths],
    ) -> bool {
        if !self.symbolic_type(actual) && !self.symbolic_type(expected) {
            if invariant {
                return crate::declared::same_type(actual, expected) == Some(false);
            }
            return !crate::declared::forward_part(
                actual,
                expected,
                &self.env.generic_locations(),
                true,
            );
        }
        let mut differs =
            |left: &Type, right: &Type| self.symbolic_part_differs(left, right, true, widths);
        match (actual, expected) {
            (Type::Tuple(given), Type::Tuple(wanted)) => {
                self.symbolic_sequence_differs(given, wanted, invariant, widths)
            }
            (
                Type::Named {
                    module,
                    declaration,
                    arguments,
                    ..
                },
                Type::Named {
                    module: other,
                    declaration: target,
                    arguments: wanted,
                    ..
                },
            ) if module == other && declaration == target => {
                // GEN-13a: only types spread. Constant arguments stay in
                // declaration order even when preceding packs change width.
                fn constant(arg: &Argument) -> Option<&ConstantValue> {
                    match arg {
                        Argument::Constant(value) => Some(&value.value),
                        _ => None,
                    }
                }
                if arguments
                    .iter()
                    .filter_map(constant)
                    .zip(wanted.iter().filter_map(constant))
                    .any(|(left, right)| left.same(right) == Some(false))
                {
                    return true;
                }
                let types = |args: &[Argument]| {
                    args.iter()
                        .filter_map(|arg| match arg {
                            Argument::Type(ty) => Some(ty.clone()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                };
                self.symbolic_sequence_differs(&types(arguments), &types(wanted), true, widths)
            }
            (
                Type::List { element, size },
                Type::List {
                    element: wanted,
                    size: extent,
                },
            ) => {
                let sizes_differ = if invariant {
                    crate::declared::same_type(
                        &Type::list(Type::Unknown, size.clone()),
                        &Type::list(Type::Unknown, extent.clone()),
                    ) == Some(false)
                } else {
                    !crate::declared::forward_extent(
                        size.as_ref(),
                        extent.as_ref(),
                        &self.env.generic_locations(),
                        true,
                    )
                };
                sizes_differ || self.symbolic_part_differs(element, wanted, invariant, widths)
            }
            (Type::Nullable(a), Type::Nullable(b)) => {
                self.symbolic_part_differs(a, b, invariant, widths)
            }
            (Type::Set(a), Type::Set(b))
            | (Type::Atomic(a), Type::Atomic(b))
            | (Type::Endpoint(a), Type::Endpoint(b))
            | (Type::Delta(a), Type::Delta(b)) => differs(a, b),
            (Type::Dict { key: a, value: b }, Type::Dict { key: c, value: d })
            | (Type::Result { value: a, error: b }, Type::Result { value: c, error: d }) => {
                differs(a, c) || differs(b, d)
            }
            (Type::Keyed(a, keys), Type::Keyed(b, other)) => keys != other || differs(a, b),
            (
                Type::RollingWindow {
                    value: a,
                    maximum: max,
                    minimum: min,
                },
                Type::RollingWindow {
                    value: b,
                    maximum: upper,
                    minimum: lower,
                },
            ) => {
                max.value.same(&upper.value) == Some(false)
                    || min
                        .as_ref()
                        .unwrap_or(max)
                        .value
                        .same(&lower.as_ref().unwrap_or(upper).value)
                        == Some(false)
                    || differs(a, b)
            }
            _ => !crate::declared::types_may_meet(actual, expected, &|at| {
                self.env
                    .signature
                    .generics
                    .iter()
                    .any(|g| g.at == at && is_pack(g))
            }),
        }
    }

    /// GEN-10: compare fixed sequences once, without visiting the same
    /// nested element from both ends of each shape.
    fn symbolic_sequence_differs(
        &self,
        given: &[Type],
        wanted: &[Type],
        invariant: bool,
        widths: &mut [Lengths],
    ) -> bool {
        let enclosing = &self.env.signature.generics;
        if !given
            .iter()
            .chain(wanted)
            .any(|ty| expanded_pack(ty, enclosing).is_some())
        {
            return given.len() != wanted.len()
                || given
                    .iter()
                    .zip(wanted)
                    .any(|(a, b)| self.symbolic_part_differs(a, b, invariant, widths));
        }
        if self.symbolic_widths_differ(given, wanted, widths) {
            return true;
        }
        let shape = |types: &[Type]| {
            self.tuple_shape_with_widths(&TypePackArgument::positional(0, types.to_vec()), widths)
        };
        let sequences = [given, wanted];
        let (given, wanted) = (shape(given), shape(wanted));
        let (low, high) = intersect(given.range, wanted.range);
        if high == Some(low) {
            // GEN-10: only positions settled on both sides can disagree.
            // Visit each once, even when both ends reach the same entry.
            let front = given.front.iter().map(|(position, ty)| (*position, ty));
            let back = given.back.iter().filter_map(|(offset, ty)| {
                let position = low.checked_sub(offset.checked_add(1)?)?;
                at(&given.front, position)
                    .is_none()
                    .then_some((position, ty))
            });
            return front.chain(back).any(|(position, actual)| {
                wanted.known(position, low).is_some_and(|expected| {
                    whole(actual)
                        && whole(expected)
                        && self.symbolic_part_differs(actual, expected, invariant, widths)
                })
            });
        }
        let mut lengths = Lengths::default();
        if !lengths.include((low, high))
            || !given.aligned(&wanted, |a, b| {
                !self.symbolic_part_differs(a, b, invariant, widths)
            })
        {
            return true;
        }
        // GEN-7, GEN-10: crossing positions meet only at this length.
        // Bind the corresponding widths locally before descending into
        // nested tuples. Only failed trials constrain other siblings.
        let splices = sequences.map(|types| SpliceLength::of(types, enclosing, widths));
        let agrees = |a: &Type, b: &Type, length| {
            let mut trial = widths.to_vec();
            for splice in splices.iter().flatten() {
                let Some(width) = splice.width(length) else {
                    return false;
                };
                if !trial[splice.index].include((width, Some(width))) {
                    return false;
                }
            }
            !self.symbolic_part_differs(a, b, invariant, &mut trial)
        };
        if given.crossings(&wanted, agrees, &mut lengths).is_err() {
            return true;
        }
        for splice in splices.iter().flatten() {
            let choices = &mut widths[splice.index];
            choices
                .excluded
                .extend(lengths.excluded.iter().filter_map(|&n| splice.width(n)));
            if !choices.trim() {
                return true;
            }
        }
        false
    }

    /// GEN-10: cancel shared splice occurrences before comparing widths.
    fn symbolic_widths_differ(
        &self,
        given: &[Type],
        wanted: &[Type],
        widths: &mut [Lengths],
    ) -> bool {
        let enclosing = &self.env.signature.generics;
        // A single pack left after cancellation contributes a multiple
        // of its occurrence count, even when its width is unbounded.
        let mut occurrences = vec![0i128; enclosing.len()];
        let mut fixed = 0i128;
        for (types, direction) in [(given, 1), (wanted, -1)] {
            for ty in types {
                if let Some(index) = expanded_pack(ty, enclosing) {
                    occurrences[index] += direction;
                } else {
                    fixed += direction;
                }
            }
        }
        // GEN-10: the signed length difference must be zero. Substitute
        // known widths and bound the contribution of each remaining pack.
        let (mut low, mut high) = (fixed, fixed);
        let mut free = Vec::new();
        for (index, count) in occurrences.into_iter().enumerate() {
            if count == 0 {
                continue;
            }
            let (minimum, maximum) = widths[index].range;
            let first = count * i128::from(minimum);
            let last = count * i128::from(maximum.unwrap_or(u64::MAX));
            low += first.min(last);
            high += first.max(last);
            if first == last {
                fixed += first;
            } else {
                free.push((index, count));
            }
        }
        if low > 0 || high < 0 {
            return true;
        }
        // A single unknown has at most one solution. Check even an
        // integral solution against holes left by earlier crossings.
        if let &[(index, count)] = free.as_slice() {
            if fixed % count != 0 {
                return true;
            }
            let width = (-fixed / count) as u64;
            return !widths[index].include((width, Some(width)));
        }
        false
    }

    /// What each function argument that read as one says of the pack.
    fn callback_sources(&self, callbacks: &[Callback<'_>]) -> Vec<Source> {
        callbacks
            .iter()
            .filter_map(|callback| {
                let reflected = callback.reflected.as_deref()?;
                let shape = self.reflected_shape(reflected, callback.range);
                Some(Source {
                    order: Some(callback.slot),
                    at: Some(callback.at),
                    tuple: false,
                    symbolic: false,
                    shape,
                })
            })
            .collect()
    }

    /// Hold each source to the ones before it, reporting a source once, at
    /// its own argument (GEN-7, GEN-10, GEN-17). The tuple is fitted to the
    /// types an earlier function settles. Return the reported arguments
    /// and the lengths that still satisfy the remaining sources.
    fn hold_sources(&mut self, sources: &[Source], name: &str) -> (Vec<Location>, Lengths) {
        let mut lengths = Lengths::default();
        let mut unshown = Vec::new();
        let mut incompatible_lengths = false;
        let mut reported: Vec<Location> = Vec::new();
        for (index, later) in sources.iter().enumerate() {
            let mut trial = lengths.clone();
            let fits = trial.include(later.shape.range);
            let Some(at) = later.at else {
                lengths = trial;
                continue;
            };
            // A tuple whose types are written out is fitted to the function
            // that binds the pack before it, which reports there.
            let led = later.tuple
                && !later.symbolic
                && sources[..index]
                    .iter()
                    .any(|earlier| !earlier.tuple && earlier.shape.exact());
            let mut pending = None;
            for earlier in &sources[..index] {
                // A function completes a tuple that left types open; the
                // fit reports the element that disagrees.
                let completes = earlier.tuple
                    && !earlier.symbolic
                    && !earlier.shape.exact()
                    && later.shape.exact();
                // A tuple after the function that binds the pack is fitted
                // to it, a forwarded one too, so a function after both is
                // held to that function (GEN-2b.2, ERR-9).
                let fitted = earlier.tuple
                    && sources[..index].iter().any(|binder| {
                        !binder.tuple && binder.shape.exact() && binder.order < earlier.order
                    });
                // A source already reported is not the cause of another's.
                let blamed = earlier
                    .at
                    .is_some_and(|earlier| reported.contains(&earlier));
                if led || completes || fitted || blamed || reported.contains(&at) {
                    continue;
                }
                let contextual = later.tuple && !earlier.tuple && !later.symbolic;
                let comparison = if !fits {
                    Err(ShapeConflict::Length)
                } else if contextual {
                    Ok(())
                } else {
                    earlier.shape.constrain(&later.shape, Type::eq, &mut trial)
                };
                let meets = comparison.is_ok();
                let exhausted = matches!(comparison, Err(ShapeConflict::Length));
                // A pending source still constrains the common length,
                // but cannot by itself disprove a later argument's tail.
                if meets
                    && (earlier.shape.same_tail(&later.shape)
                        || unshown.iter().any(|(at, _)| earlier.at == Some(*at)))
                {
                    continue;
                }
                let message = if exhausted && index > 1 {
                    format!(
                        "this makes the pack `{name}` {}, but no length fits all the arguments",
                        later.shape.describe()
                    )
                } else {
                    format!(
                        "this makes the pack `{name}` {}, and an earlier argument makes it {}",
                        later.shape.describe(),
                        earlier.shape.describe()
                    )
                };
                let mut report = error(Category::Type, codes::TYPE_MISMATCH, at, message, "GEN-17");
                if meets {
                    // GEN-7a.1: prefer a definite contradiction across all
                    // arguments to an earlier lack of proof (#2951).
                    report = report.with_note(
                        "the types a forwarded pack holds are not known where it is forwarded",
                    );
                    if earlier.shape.open && later.shape.open {
                        pending.get_or_insert(report);
                        continue;
                    }
                }
                incompatible_lengths |= exhausted;
                reported.push(at);
                self.results.diagnostics.emit(report);
                break;
            }
            if fits && !reported.contains(&at) {
                lengths = trial;
                if let Some(report) = pending {
                    unshown.push((at, report));
                }
            }
        }
        if !incompatible_lengths {
            for (at, report) in unshown {
                if !reported.contains(&at) {
                    reported.push(at);
                    self.results.diagnostics.emit(report);
                }
            }
        }
        (reported, lengths)
    }

    /// GEN-10, FN-17: add the fixed suffix to the lengths admitted
    /// both by the caller's pack and by its callback's own template.
    fn reflection_range(
        &self,
        reflected: &TypePackArgument,
        own: (u64, Option<u64>),
    ) -> (u64, Option<u64>) {
        let fixed = reflected.types.len() as u64;
        let Some(source) = reflected.forwarded_from else {
            return (fixed, Some(fixed));
        };
        let caller =
            super::pack_lengths::pack_lengths(self.env.program, source).unwrap_or((0, None));
        let (low, high) = intersect(reflected_widths(self.env.signature, source, caller), own);
        (
            fixed.saturating_add(low),
            high.map(|high| fixed.saturating_add(high)),
        )
    }

    /// A forwarded pack settles positions only from the start, unless
    /// the caller proves its whole tail (GEN-10, GEN-17).
    fn reflected_shape(&self, reflected: &TypePackArgument, range: (u64, Option<u64>)) -> Shape {
        let types: Vec<_> = reflected
            .types
            .iter()
            .map(|ty| self.without_empty_splices_in(ty))
            .collect();
        let mut shape = Shape::written(&types);
        if range != shape.range {
            shape.back.clear();
            if let Some(source) = reflected.forwarded_from {
                shape.tail = Some((types.len(), source));
            }
            shape.open = true;
            shape.fixed_width = range.1 == Some(range.0);
            shape.range = range;
        }
        shape
    }

    /// The function arguments of the call that name the pack, with what
    /// each reflected. Each reflection stays with its argument in declared
    /// order; when they do not pair up, none is trusted.
    fn callbacks_of<'a>(
        &self,
        shared: &SharedPack<'a>,
        at: Location,
        parameter: usize,
    ) -> Vec<Callback<'a>> {
        let named: Vec<(usize, usize)> = shared
            .patterns
            .iter()
            .enumerate()
            .filter(|(_, pattern)| {
                matches!(pattern, Type::Function(function)
                    if function.named_pack.as_ref().is_some_and(|pack| pack.at == at))
            })
            .filter_map(|(slot, _)| {
                let position = shared
                    .assigned
                    .iter()
                    .position(|entry| entry.slot == Some(slot))?;
                // ERR-9: read_dependent_call omits failed reflections.
                // Pair the remaining packs with their own callbacks.
                if matches!(
                    shared.values[position].as_ref()?.ty,
                    Type::Unknown | Type::Hole
                ) {
                    return None;
                }
                Some((slot, position))
            })
            .collect();
        let reflections: Vec<_> = shared
            .reflections
            .iter()
            .filter(|reflection| reflection.parameter == parameter)
            .collect();
        if reflections.len() != named.len() {
            return Vec::new();
        }
        named
            .into_iter()
            .zip(reflections)
            .map(|((slot, position), reflected)| {
                let read = shared.values[position]
                    .as_ref()
                    .is_some_and(|value| matches!(value.ty, Type::Function(_)));
                let admits = shared.values[position]
                    .as_ref()
                    .and_then(|value| match &value.ty {
                        Type::Function(function) => {
                            function.named_pack.as_ref().map(|pack| pack.bounds)
                        }
                        _ => None,
                    });
                let own = admits.unwrap_or((0, None));
                // Borrow the reflection unless a stated equality supplies entries.
                let original = reflected;
                let key_source = original.forwarded_from.filter(|source| {
                    names_pack(shared.patterns.iter().copied(), at) == Some(slot)
                        && self.callback_forwards_keys(
                            *source,
                            original,
                            shared.values[position].as_ref(),
                        )
                });
                let mut reflected = Cow::Borrowed(original);
                let range = self.complete_reflection(&mut reflected, own, key_source);
                let fixed = reflected.types.len() as u64;
                let known_tail =
                    reflected.forwarded_from.is_some() && range == (fixed, Some(fixed));
                Callback {
                    slot,
                    at: shared.assigned[position].value.at(),
                    original,
                    key_source,
                    reflected: read.then_some(reflected),
                    range,
                    known_tail: read && known_tail,
                }
            })
            .collect()
    }

    /// GEN-7e: what this instance gives the caller's pack at `source`, where
    /// the reading is of an instance and knows all of it.
    fn instance_pack(&self, source: Location) -> Option<&TypePackArgument> {
        let packs = self.env.inputs.type_packs?;
        let (_, given) = packs.bindings().iter().find(|(at, _)| *at == source)?;
        (given.forwarded_from.is_none() && !given.infer_from_arguments).then_some(*given)
    }

    /// GEN-7a.1, GEN-17: a stated tuple equality supplies the remaining
    /// input types, and so does the instance that the body is read for
    /// (GEN-7e). Values of an instance have their concrete types and prove
    /// no symbolic member, so without this none could match the callback.
    /// Keep the forwarding location for the width check.
    fn complete_reflection(
        &self,
        pack: &mut Cow<'_, TypePackArgument>,
        own: (u64, Option<u64>),
        key_source: Option<Location>,
    ) -> (u64, Option<u64>) {
        let range = self.reflection_range(pack, own);
        if let Some(source) = pack.forwarded_from
            && let Some(packs) = self.env.inputs.type_packs
            && let Some(given) = self.instance_pack(source)
        {
            let pack = pack.to_mut();
            // FN-17: the callback's own type decides its fixed inputs. The
            // function given for it can take a wider type there.
            let mut types = std::mem::take(&mut pack.types);
            types.extend(given.types.iter().cloned());
            packs.place_forwarded(pack);
            // A function that takes the fixed inputs in a pack of its own
            // has no name for each of them.
            if pack.keys.len() != types.len() {
                pack.keys = (0..types.len()).map(PackKey::Position).collect();
            }
            let count = types.len() as u64;
            pack.types = types;
            pack.forwarded_from = Some(source);
            return intersect(range, (count, Some(count)));
        }
        let Some(entries) = pack.forwarded_from.and_then(|at| self.stated_entries(at)) else {
            return range;
        };
        if !entries.is_empty() {
            let pack = pack.to_mut();
            // GEN-17a: keep positions for representative passes, but
            // never let those positions prove a callback's actual keys.
            pack.pending_keys = Some(Box::new(
                self.pending_pack_keys(pack.types.len(), key_source),
            ));
            let end = pack.types.len() + entries.len();
            pack.keys
                .extend((pack.types.len()..end).map(PackKey::Position));
            pack.types.extend(entries);
        }
        let count = pack.types.len() as u64;
        intersect(range, (count, Some(count)))
    }

    /// FN-1, TYPE-12: a public operator has no role. Keep a typed
    /// argument that either role can take until the candidate is known.
    /// Candidate fitting reads contextual arguments (EXPR-5).
    fn forwarded_input_admits(
        &self,
        value: &Given,
        place: Place,
        expected: &Type,
        constant: bool,
        role: Option<Role>,
    ) -> bool {
        if value.by_place || !whole(value.ty()) || !whole(expected) {
            return true;
        }
        let admits = |role| {
            self.typed_argument_admits(
                value,
                place,
                expected,
                (true, true),
                role == Role::Value,
                constant,
            )
        };
        match role {
            Some(role) => admits(role),
            None => admits(Role::Value) || admits(Role::Temporal),
        }
    }

    /// GEN-2, GEN-10, GEN-17, FN-8, FN-17: check the public signature
    /// and each candidate against the same sources. A callback with an
    /// open tail constrains the pack without replacing a settled binding.
    pub(super) fn hold_reflected_packs(
        &self,
        signature: &Signature,
        given: &[Given],
        slots: &[Option<usize>],
        (packs, reflectors): (Vec<TypePackArgument>, Vec<Option<usize>>),
        type_packs: &mut Vec<TypePackArgument>,
        role: Option<Role>,
    ) -> Result<(), PackConflict> {
        let generics = &signature.generics;
        let mut seen: Vec<(usize, Shape)> = Vec::new();
        // GEN-17a: the keys of the first callback of each pack, which alone
        // gives the names.
        let mut first_keys: HashMap<usize, Vec<PackKey>> = HashMap::new();
        let mut tuple_conflict = None;
        for (pack, reflector) in packs.into_iter().zip(reflectors) {
            let index = pack.parameter;
            let Some(callback) = reflector else {
                type_packs.retain(|current| current.parameter != index);
                type_packs.push(pack);
                continue;
            };
            let Type::Function(actual) = &given[callback].value.ty else {
                // A provisional callback is read again after selection.
                if !type_packs.iter().any(|current| current.parameter == index) {
                    type_packs.push(pack);
                }
                continue;
            };
            let slot = slots[callback].ok_or(PackConflict::Candidate)?;
            let Type::Function(template) = &signature.parameters[slot].ty else {
                return Err(PackConflict::Candidate);
            };
            let reflects = template
                .named_pack
                .as_ref()
                .ok_or(PackConflict::Candidate)?;
            let generic = &generics[index];
            let own = actual
                .named_pack
                .as_ref()
                .map_or((0, None), |tail| tail.bounds);
            // GEN-17a: stated types do not add fixed inputs to the
            // callback that supplies the names.
            let names =
                names_pack(signature.parameters.iter().map(|p| &p.ty), generic.at) == Some(slot);
            let key_source = pack.forwarded_from.filter(|source| {
                names && self.callback_forwards_keys(*source, &pack, Some(&given[callback].value))
            });
            let prefix = pack.types.len();
            let mut pack = Cow::Owned(pack);
            let range = self.complete_reflection(&mut pack, own, key_source);
            let pack = pack.into_owned();
            let naming = &*first_keys.entry(index).or_insert_with(|| pack.keys.clone());
            let mut shape = self.reflected_shape(&pack, range);
            shape.range = intersect(shape.range, reflected_bounds(reflects, generic));
            if shape.range.1.is_some_and(|high| high < shape.range.0) {
                return Err(PackConflict::Candidate);
            }

            let bound = shape.bound_by_earlier(index, &seen)?;
            let mut pack = self.without_nested_splices(pack);
            // FN-8: count positional and named slots separately, even
            // when one of them has no entries.
            for (position, parameter) in signature.parameters.iter().enumerate() {
                if type_pack(parameter, generics) == Some(index) {
                    let values = given
                        .iter()
                        .zip(slots)
                        .filter(|(_, slot)| **slot == Some(position))
                        .map(|(value, _)| value);
                    // FN-8b: each value stands at the input it names.
                    let names = values.clone().map(|value| value.key.name());
                    let mut values: Vec<_> = (entries_by_name(naming, names).into_iter())
                        .zip(values)
                        .collect();
                    values.sort_by_key(|(entry, _)| *entry);
                    let count = values.len() as u64;
                    // GEN-7a.1: the caller itself must prove the width,
                    // before narrowing by the receiver's template.
                    if count < shape.range.0
                        || shape.range.1.is_some_and(|high| count > high)
                        || shape.open
                            && shape
                                .tail_mismatch(values.iter().map(|(_, value)| {
                                    value
                                        .node
                                        .as_ref()
                                        .and_then(|node| {
                                            self.deferred_entry_type(node, &value.value)
                                        })
                                        .map_or(Cow::Borrowed(value.ty()), Cow::Owned)
                                }))
                                .is_some()
                    {
                        return Err(PackConflict::Candidate);
                    }
                    // GEN-17, EXPR-5: a forwarding callback supplies a
                    // place for the leading values.
                    if pack.forwarded_from.is_some()
                        && values
                            .iter()
                            .filter_map(|&(entry, value)| {
                                Some((entry, value, pack.types.get(entry)?))
                            })
                            .any(|(entry, value, expected)| {
                                !self.forwarded_input_admits(
                                    value,
                                    Place::Pack(position, entry),
                                    expected,
                                    parameter.constant,
                                    role,
                                )
                            })
                    {
                        return Err(PackConflict::Candidate);
                    }
                }
            }
            // With a concrete callback, ordinary candidate fitting checks
            // the tuple against its inputs, including contextual literals
            // (EXPR-5). Only a forwarding callback needs the tuple's width.
            if pack.forwarded_from.is_some()
                && let Some(capture) = type_packs
                    .iter_mut()
                    .find(|current| current.parameter == index && current.reflected.is_none())
                && let Some((tuple, argument)) = operator_tuple(signature, slots, index)
            {
                if let Some(node) = &given[argument].node {
                    self.restore_deferred_entries(
                        capture,
                        generics,
                        (&signature.parameters[tuple].ty, node),
                        pack.forwarded_from,
                        prefix,
                        range,
                    );
                }
                restore_projected_pack(capture, pack.forwarded_from, prefix, range);
                // EXPR-5, GEN-2: a literal after the callback takes its
                // leading places from it. Leave its width intact and let
                // candidate fitting check the literal in those places.
                if slot < tuple && given[argument].by_place {
                    self.fit_leading(capture, &[&pack]);
                }
                if let [Type::Parameter { at: source, .. }] = capture.types.as_slice()
                    && names
                {
                    capture.key_source = key_source.filter(|at| at == source);
                }
                let tuple_shape = self.tuple_shape(capture);
                let meets = shape.meets(&tuple_shape, crate::declared::agree);
                if meets && !shape.same_tail(&tuple_shape) {
                    return Err(PackConflict::Candidate);
                }
                // Keep the first tuple conflict until the remaining
                // callbacks have also been checked against one another.
                if tuple_conflict.is_none() && !meets {
                    let later = if slot < tuple { argument } else { callback };
                    tuple_conflict = Some(PackConflict::Tuple(
                        given[later].value.at,
                        format!(
                            "the tuple gives pack `{}` {}, but the callback takes {}",
                            generic.name,
                            tuple_shape.describe(),
                            shape.describe()
                        ),
                    ));
                }
            }
            if pack.forwarded_from.is_some() && operator_tuple(signature, slots, index).is_none() {
                for values in type_packs
                    .iter_mut()
                    .filter(|values| values.parameter == index && values.reflected.is_none())
                {
                    let names = values.keys.iter().map(key_name);
                    let entries = entries_by_name(naming, names);
                    for (ty, entry) in values.types.iter_mut().zip(entries) {
                        if let Some(expected) = pack.types.get(entry)
                            && whole(expected)
                        {
                            *ty = expected.clone();
                        }
                    }
                    // FN-8b, GEN-17: the first callback gives the pack the
                    // order of its inputs, as it does in a function call. Keys
                    // beside a splice do not count its types one by one.
                    if values.keys.len() == values.types.len()
                        && !seen.iter().any(|(earlier, _)| *earlier == index)
                    {
                        let names = values.keys.iter().map(key_name);
                        let order = entries_by_name(naming, names);
                        let keys = std::mem::take(&mut values.keys);
                        let types = std::mem::take(&mut values.types);
                        values.keys = in_entry_order(order.clone(), keys);
                        values.types = in_entry_order(order, types);
                    }
                }
            }
            // GEN-17a: keep the symbolic tuple that carries the caller's keys.
            let named_tuple = type_packs.iter().any(|capture| {
                capture.parameter == index
                    && capture.key_source.is_some()
                    && capture.forwarded_from.is_some()
            });
            if !bound && !shape.open && !named_tuple {
                // GEN-17a: the types are settled independently of the keys.
                pack.key_source = key_source.filter(|_| !pack.types.is_empty());
                pack.forwarded_from = None;
                type_packs.retain(|current| current.parameter != index);
                type_packs.push(pack);
            } else if !type_packs.iter().any(|current| current.parameter == index) {
                type_packs.push(pack);
            }
            seen.push((index, shape));
        }
        tuple_conflict.map_or(Ok(()), Err)
    }
}

/// The name of a pack's entry, where it has one.
pub(super) fn key_name(key: &PackKey) -> Option<&str> {
    match key {
        PackKey::Name(name) => Some(name),
        PackKey::Position(_) => None,
    }
}

/// FN-8b, EXPR-2: the entry in a pack with these `keys` of each argument given
/// to it, by `names` in the order written. A named argument takes the entry of
/// its name, whatever its position, and one with no name keeps its position.
/// A name that no key has takes the next free entry whose key is not a name:
/// one that is not known yet, or one past the last, which the pack has not.
/// So `names` are those of all the arguments the pack takes.
///
/// Where the keys have none of the names, the callback gave the pack names of
/// its own and the call wrote others for an ordinary named pack. The arguments
/// then stand in the order written. The pinned specification does not say how
/// two such sets of names bind (FN-8, GEN-17). By a ruling on #5669 this stays
/// as it was accepted until the rule of hgl_spec#748 is pinned, which admits
/// the callback's own names alone. A pack declared `for` the callback has
/// rejected such names before (`argument.unknown`, FN-8b).
/// A call that leaves out a fixed input of a forwarding callback has been
/// rejected too (`argument.missing`, FN-8b).
pub(super) fn entries_by_name<'n>(
    keys: &[PackKey],
    names: impl Iterator<Item = Option<&'n str>>,
) -> Vec<usize> {
    let named = first_entries(keys.iter().map(key_name));
    let names: Vec<_> = names.collect();
    if (names.iter()).all(|name| name.is_some_and(|name| !named.contains_key(name))) {
        return (0..names.len()).collect();
    }
    let own: Vec<Option<usize>> = (names.into_iter().enumerate())
        .map(|(position, name)| match name {
            Some(name) => named.get(name).copied(),
            None => Some(position),
        })
        .collect();
    let taken: HashSet<usize> = own.iter().copied().flatten().collect();
    let mut free = (0usize..)
        .filter(|entry| !taken.contains(entry) && keys.get(*entry).and_then(key_name).is_none());
    // The range has no end, so there is always a next one.
    own.into_iter()
        .filter_map(|entry| entry.or_else(|| free.next()))
        .collect()
}

/// FN-8b: each argument that the pack parameter at `slot` takes, with its entry
/// in the pack of these `keys`, as [`entries_by_name`] finds it. `slots` has the
/// pack parameter of each argument of the call, and `name` its name.
pub(super) fn entries_at_slot<'n>(
    keys: &[PackKey],
    slot: usize,
    slots: impl Iterator<Item = Option<usize>>,
    name: impl Fn(usize) -> Option<&'n str>,
) -> impl Iterator<Item = (usize, usize)> {
    let taken: Vec<usize> = (slots.enumerate())
        .filter(|(_, taken_by)| *taken_by == Some(slot))
        .map(|(argument, _)| argument)
        .collect();
    let entries = entries_by_name(keys, taken.iter().map(|&argument| name(argument)));
    taken.into_iter().zip(entries)
}

/// FN-8b: `values`, given in the order written, in the order of their `entries`.
pub(super) fn in_entry_order<T>(entries: Vec<usize>, values: Vec<T>) -> Vec<T> {
    let mut ordered: Vec<_> = entries.into_iter().zip(values).collect();
    ordered.sort_by_key(|(entry, _)| *entry);
    ordered.into_iter().map(|(_, value)| value).collect()
}

/// The entry of each key, the first where two are the same. It is made once for
/// a pack, so that a wide pack is not searched again for each argument.
fn first_entries<K: Eq + Hash>(keys: impl Iterator<Item = Option<K>>) -> HashMap<K, usize> {
    let mut entries = HashMap::new();
    for (entry, key) in keys.enumerate() {
        if let Some(key) = key {
            entries.entry(key).or_insert(entry);
        }
    }
    entries
}

/// FN-8b: as [`entries_by_name`], for arguments that a call has bound, each
/// with its key. An operator call gives them the keys of the pack's entries:
/// where all are such keys, each key is that of its entry, a position too.
fn entries_by_key(keys: &[PackKey], given: &[Option<&PackKey>]) -> Vec<usize> {
    let entries = first_entries(keys.iter().map(Some));
    let exact: Option<Vec<usize>> = given
        .iter()
        .map(|key| entries.get((*key)?).copied())
        .collect();
    exact.unwrap_or_else(|| {
        let names = given.iter().map(|key| key.and_then(key_name));
        entries_by_name(keys, names)
    })
}

/// Each of `packs` that a value pack of `signature` names, with the arguments
/// given to that value pack, as written. `slots` has each argument's parameter.
pub(super) fn pack_arguments<'p>(
    signature: &Signature,
    packs: &'p [TypePackArgument],
    slots: &[Option<usize>],
) -> Vec<(&'p TypePackArgument, Vec<usize>)> {
    let parameters = signature.parameters.iter().enumerate();
    parameters
        .filter_map(|(slot, parameter)| {
            let generic = type_pack(parameter, &signature.generics)?;
            let pack = packs.iter().find(|pack| pack.parameter == generic)?;
            let given = (0..slots.len()).filter(|&argument| slots[argument] == Some(slot));
            Some((pack, given.collect()))
        })
        .collect()
}

/// FN-8b: the type that `packs` has for each of the `arguments` of a call: that
/// of its own entry, which is not at its written position where a callback gives
/// the pack its order. `None` for one that no pack takes, or with no entry.
pub(super) fn entry_types<'p>(
    signature: &Signature,
    packs: &'p [TypePackArgument],
    arguments: &[hir::Argument],
) -> Vec<Option<&'p Type>> {
    let slots: Vec<_> = arguments
        .iter()
        .map(|argument| argument.parameter)
        .collect();
    let mut types = vec![None; arguments.len()];
    for (pack, given) in pack_arguments(signature, packs, &slots) {
        let keys: Vec<_> = given
            .iter()
            .map(|&at| arguments[at].pack.as_ref())
            .collect();
        for (&at, entry) in given.iter().zip(entries_by_key(&pack.keys, &keys)) {
            types[at] = pack.types.get(entry);
        }
    }
    types
}

/// GEN-2, GEN-17: the type of each value given to a pack, by `names` in the
/// order written. The first forwarding callback to fix an entry decides its
/// type. Values supply only the remaining entries. A value given by name has
/// the type of the input it names (FN-8b), and the first of those callbacks
/// names the inputs for all (GEN-17a).
pub(super) fn fixed_inputs<'p>(
    prefixes: &'p [TypePackArgument],
    parameter: usize,
    names: &[Option<&str>],
) -> Vec<Option<&'p Type>> {
    let mut types = vec![None; names.len()];
    let mut forwarding = prefixes
        .iter()
        .filter(|pack| pack.parameter == parameter && pack.forwarded_from.is_some())
        .peekable();
    let Some(naming) = forwarding.peek() else {
        return types;
    };
    let entries = entries_by_name(&naming.keys, names.iter().copied());
    for pack in forwarding {
        for (ty, &entry) in types.iter_mut().zip(&entries) {
            *ty = ty.or_else(|| pack.types.get(entry).filter(|ty| whole(ty)));
        }
    }
    types
}

/// The declared tuple slot and the corresponding written argument that
/// supplied a reflected pack to an operator (GEN-10, GEN-17).
pub(super) fn operator_tuple(
    signature: &Signature,
    slots: &[Option<usize>],
    index: usize,
) -> Option<(usize, usize)> {
    let generics = &signature.generics;
    signature
        .parameters
        .iter()
        .enumerate()
        .find_map(|(position, parameter)| {
            if !has_tuple_equation(&parameter.ty, generics)
                || !mentions(&parameter.ty, &[generics[index].at])
            {
                return None;
            }
            let argument = slots.iter().position(|slot| *slot == Some(position))?;
            Some((position, argument))
        })
}

/// GEN-2b.1, GEN-5, GEN-17: a requested result supplies places for
/// a tuple literal, never the width or the types of an independent input.
/// Recompute the capture from the argument before comparing callbacks.
pub(super) fn reflected_tuple_input(
    signature: &Signature,
    given: &[Given],
    slots: &[Option<usize>],
    reflections: &[TypePackArgument],
    index: usize,
    found: &mut [Option<Argument>],
    takes_place: impl FnOnce(&Given, &Type) -> bool,
) {
    let requested = found[index].take();
    let Some((slot, argument)) = operator_tuple(signature, slots, index) else {
        return;
    };
    let input = &given[argument];
    // GEN-3, GEN-10: solve the tuple equations without result widths
    // first. A later tuple or a concrete sibling callback can determine
    // the split even when the requested result has the wrong length.
    let generics = &signature.generics;
    let mut inferred = vec![None; generics.len()];
    for pack in reflections {
        if pack.parameter != index && pack.forwarded_from.is_none() {
            inferred[pack.parameter]
                .get_or_insert_with(|| Argument::Type(Type::Tuple(pack.types.clone())));
        }
    }
    let tuples: Vec<_> = signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, parameter)| has_tuple_equation(&parameter.ty, generics))
        .filter_map(|(position, parameter)| {
            let argument = slots.iter().position(|slot| *slot == Some(position))?;
            Some((&parameter.ty, given[argument].ty()))
        })
        .collect();
    super::inference::settle_tuple_inputs(&tuples, generics, &mut inferred);
    // Only an unresolved split needs the other requested pack widths.
    if inferred[index].is_none() {
        inferred.clone_from_slice(found);
        super::unification::infer(
            &signature.parameters[slot].ty,
            input.ty(),
            generics,
            &mut inferred,
        );
    }
    found[index] = inferred[index].take();
    // EXPR-5: the public check must establish that the literal fits
    // before using its contextual types to diagnose a callback.
    if let Some(Argument::Type(Type::Tuple(types))) = &requested
        && let Some(Argument::Type(Type::Tuple(actual))) = &found[index]
        && types.len() == actual.len()
        && takes_place(input, &signature.parameters[slot].ty)
    {
        found[index] = requested;
    }
}

/// Why a shared reflected pack rules out an operator reading (GEN-17).
pub(super) enum PackConflict {
    /// The callbacks or value slots cannot share a pack.
    Candidate,
    /// A tuple and a callback disagree at this argument.
    Tuple(Location, String),
}

/// A call's arguments and the places they are given to.
pub(super) struct PartialGiven<'a> {
    /// Where the callee is named, for a report on the call as one.
    pub(super) at: Location,
    /// The generic parameters of the callee.
    pub(super) generics: &'a [GenericParameter],
    /// Each place, and the type it is declared with.
    pub(super) slots: &'a [Slot<'a>],
    pub(super) patterns: &'a [&'a Type],
    /// The arguments, and the reading each has so far.
    pub(super) assigned: &'a [Assigned],
    pub(super) values: &'a [Option<Expr>],
    /// The pack whose types the call writes, which nothing else decides.
    pub(super) named: Option<usize>,
    /// Whether a callable or a constructor takes them.
    pub(super) takes: Takes,
    /// Each tuple equation read so far, and what was found of the generics.
    pub(super) evidence: &'a [(Type, Type)],
    /// The place each of those equations comes from.
    pub(super) evidence_slots: &'a [usize],
    pub(super) found: &'a [Option<Argument>],
}

impl PartialGiven<'_> {
    /// GEN-2, GEN-2b (item 4): what the first tuple that will be whole, once
    /// its graph values settle, says of the pack at `index`: the types it has
    /// now, nothing where even its width is to come. `None` for no such tuple.
    fn deciding_tuple(&self, index: usize) -> Option<Option<TypePackArgument>> {
        let at = self.generics[index].at;
        let supplies = |slot: usize| {
            self.assigned
                .iter()
                .filter(|entry| entry.slot == Some(slot))
                .all(|entry| !never_supplies(&entry.value, self.patterns[slot], self.generics, at))
        };
        let ((pattern, actual), _) = self
            .evidence
            .iter()
            .zip(self.evidence_slots)
            .find(|((pattern, _), slot)| mentions(pattern, &[at]) && supplies(**slot))?;
        let mut found = vec![None; self.generics.len()];
        infer(pattern, actual, self.generics, &mut found);
        let captured = tuple_pack_bindings(self.generics, &mut found, &[]);
        Some(captured.into_iter().find(|pack| pack.parameter == index))
    }
}

/// What the values given to a pack say of its types.
enum PackValues {
    /// Every value has a whole type of its own.
    Whole(Vec<Type>),
    /// A graph value has yet to settle.
    Pending,
    /// A value has no type of its own, or none is given.
    Open,
}

/// A pack bound to a tuple that left one of its types unknown.
pub(super) fn open_pack(found: &Option<Argument>) -> bool {
    matches!(found, Some(Argument::Type(Type::Tuple(types))) if !types.iter().all(whole))
}

/// True for a type pack among a declaration's parameters (GEN-10).
pub(super) fn is_pack(generic: &GenericParameter) -> bool {
    matches!(generic.kind, GenericKind::Pack { .. })
}

/// The parts of a value that its place gives no type.
#[derive(Default)]
struct OwnParts {
    /// Constructors of a struct whose place names an open pack.
    structs: Vec<Location>,
    /// Entries of an open pack.
    entries: Vec<Location>,
    /// Entries of a list that give a pack another type than the first does.
    conflicts: Vec<Location>,
    /// Tuples that spread two open packs, so no entry has a known place.
    unplaced: Vec<Location>,
}

/// Whether `report` is about something written inside a location.
fn within(report: &Diagnostic) -> impl Fn(&Location) -> bool {
    let at = report.primary;
    move |part| {
        part.file == at.file && part.span.start <= at.span.start && at.span.end <= part.span.end
    }
}

/// GEN-10d: whether a tuple in `pattern` spreads two packs.
pub(super) fn spreads_two_packs(pattern: &Type, generics: &[GenericParameter]) -> bool {
    pattern.any_part(
        &|part| match part {
            Type::Tuple(types) => {
                let spread = types
                    .iter()
                    .filter(|ty| expanded_pack(ty, generics).is_some());
                spread.count() > 1
            }
            _ => false,
        },
        &|_| false,
    )
}

/// GEN-2: how an argument offering `offer` for `pattern` supplies the pack
/// at `at`. `whole` where every part that names the pack has a whole type,
/// though another part has none; `alone` where one part that spreads it
/// and no other pack in a tuple has a whole type, so its width is known.
#[derive(Clone, Copy)]
pub(super) struct Supply {
    /// Every part that names the pack is whole.
    pub(super) whole: bool,
    /// A tuple that spreads the pack beside no other is whole.
    pub(super) alone: bool,
}

/// GEN-2: the [`Supply`] of the pack at `at` in `offer`.
pub(super) fn supplies_pack(
    pattern: &Type,
    offer: &Type,
    at: Location,
    generics: &[GenericParameter],
) -> Supply {
    let mut parts = Vec::new();
    pack_parts(pattern, offer, (at, generics), &mut parts);
    Supply {
        whole: parts.iter().all(|(part, _)| whole(part)),
        alone: parts.iter().any(|(part, alone)| *alone && whole(part)),
    }
}

/// GEN-10d: whether `offer` gives the pack at `at` a range of its own in
/// `pattern`, though a type in it may be missing. A tuple that spreads two
/// open packs gives neither one: nothing says where the first ends.
pub(super) fn places_pack(
    pattern: &Type,
    offer: &Type,
    at: Location,
    generics: &[GenericParameter],
) -> bool {
    let mut parts = Vec::new();
    pack_parts(pattern, offer, (at, generics), &mut parts);
    parts.iter().any(|(_, alone)| *alone)
}

/// The parts of `offer` that settle the pack at `at` in `pattern`, each
/// with whether it is the range that a tuple spreading that pack beside no
/// other captures (GEN-30); the types written beside it are judged apart.
fn pack_parts(
    pattern: &Type,
    offer: &Type,
    (at, generics): (Location, &[GenericParameter]),
    parts: &mut Vec<(Type, bool)>,
) {
    if !mentions(pattern, &[at]) {
        return;
    }
    let given = (at, generics);
    match (pattern, offer) {
        (Type::Tuple(types), Type::Tuple(offers)) => {
            let own =
                |ty: &Type| expanded_pack(ty, generics).is_some_and(|pack| generics[pack].at == at);
            if let Some(places) = entry_places(types, offers.len(), (generics, &[at])) {
                let entries: Vec<_> = places.into_iter().zip(offers).collect();
                // GEN-10d: one capture of a pack spread more than once, where
                // it is spread first; the others are held to it.
                let mut spreads = types.iter().filter(|ty| own(ty)).map(|spread| {
                    let captured = entries.iter().filter(|(ty, _)| std::ptr::eq(*ty, spread));
                    let captured = captured.map(|(_, offer)| (*offer).clone());
                    (spread, captured.collect::<Vec<_>>())
                });
                let first = spreads.next();
                let differs =
                    |(_, first): &(&Type, Vec<Type>)| spreads.any(|(_, own)| own != *first);
                let conflict = first.as_ref().is_some_and(differs);
                // In the order written, the first part comes first (GEN-2b).
                for ty in types {
                    match &first {
                        Some((spread, captured)) if std::ptr::eq(*spread, ty) => {
                            if conflict {
                                parts.push((Type::Unknown, false));
                            }
                            parts.push((Type::Tuple(captured.clone()), true));
                        }
                        _ if own(ty) => {}
                        _ => {
                            for (place, offer) in &entries {
                                if std::ptr::eq(*place, ty) {
                                    pack_parts(place, offer, given, parts);
                                }
                            }
                        }
                    }
                }
                return;
            }
            let Some((before, after)) = written_sides(types, offers.len(), generics) else {
                parts.push((offer.clone(), false));
                return;
            };
            let (last, end) = (types.len() - after, offers.len() - after);
            let written = (types[..before].iter().zip(&offers[..before]))
                .chain(types[last..].iter().zip(&offers[end..]));
            for (pattern, offer) in written {
                pack_parts(pattern, offer, given, parts);
            }
            // GEN-2b: the range between two packs' spreads binds neither
            // (proposed GEN-31.3).
            if types[before..last].iter().any(|ty| mentions(ty, &[at])) {
                parts.push((Type::Unknown, false));
            }
        }
        (Type::Nullable(inner), _) => {
            let offer = not_null(Some(offer)).unwrap_or(offer);
            pack_parts(inner, offer, given, parts);
        }
        (
            Type::List { element, .. },
            Type::List {
                element: offered, ..
            },
        )
        | (Type::Set(element), Type::Set(offered)) => pack_parts(element, offered, given, parts),
        _ => parts.push((offer.clone(), false)),
    }
}

/// GEN-2, GEN-30: the types that `offer` captures for the pack at `at` in the
/// first tuple of `pattern` that spreads it beside no other, where they are
/// whole. A later tuple gives the first nothing (GEN-2b, item 4).
fn captured_pack(
    pattern: &Type,
    offer: &Type,
    at: Location,
    generics: &[GenericParameter],
) -> Option<Vec<Type>> {
    let mut parts = Vec::new();
    pack_parts(pattern, offer, (at, generics), &mut parts);
    let first = parts.into_iter().find_map(|(part, alone)| match part {
        Type::Tuple(types) if alone => Some(types),
        _ => None,
    });
    first.filter(|types| types.iter().all(whole))
}

/// GEN-2b.1, GEN-2b.2: the types that `inputs`, each a pattern and what is
/// offered for it in declared order, give the packs of `generics`. A pack
/// that one of them settles splits the tuples that spread it beside another,
/// so they are read again until none settles more.
pub(super) fn settled_packs(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
) -> Vec<Option<Vec<Type>>> {
    let mut settled = vec![None; generics.len()];
    loop {
        let mut more = false;
        for (pattern, offer) in inputs {
            let pattern = bind_packs(pattern, generics, &|index| settled[index].clone());
            for (index, generic) in generics.iter().enumerate() {
                if is_pack(generic) && settled[index].is_none() {
                    settled[index] = captured_pack(&pattern, offer, generic.at, generics);
                    more |= settled[index].is_some();
                }
            }
        }
        if !more {
            return settled;
        }
    }
}

/// The declared type of each member that `fields` give, in declared order,
/// with the type its field offers for it (GEN-2e).
pub(super) fn offered_fields<'t>(
    structure: &'t StructType,
    (fields, contextual): (&'t [hir::Argument], &'t [hir::ContextualArgument]),
) -> Vec<(&'t Type, &'t Type)> {
    let mut inputs: Vec<_> = (fields.iter().enumerate())
        .filter_map(|(position, field)| {
            let slot = field.parameter?;
            let offer = (contextual.iter())
                .find(|source| source.position == position)
                .and_then(|source| source.offers.as_ref());
            let member = structure.members.get(slot)?;
            Some((slot, (&member.ty, offer.unwrap_or(&field.value.ty))))
        })
        .collect();
    inputs.sort_by_key(|(slot, _)| *slot);
    inputs.into_iter().map(|(_, input)| input).collect()
}

/// GEN-2b, GEN-10: `place` for a value of type `ty`, with each part that
/// names an open pack unknown and the types written beside those kept.
fn known_place(place: &Type, ty: &Type, given: (&[GenericParameter], &[Location])) -> Type {
    let (generics, open) = given;
    if !mentions(place, open) {
        return place.clone();
    }
    let known = |place: &Type, ty: &Type| Box::new(known_place(place, ty, given));
    match (place, ty) {
        (Type::Nullable(inner), _) => {
            Type::Nullable(known(inner, not_null(Some(ty)).unwrap_or(ty)))
        }
        (Type::Tuple(types), Type::Tuple(entries)) => {
            let places = entry_places(types, entries.len(), given).or_else(|| {
                let (before, after) = written_sides(types, entries.len(), generics)?;
                let between = std::iter::repeat_n(&Type::Unknown, entries.len() - before - after);
                let last = &types[types.len() - after..];
                Some(types[..before].iter().chain(between).chain(last).collect())
            });
            places.map_or(Type::Unknown, |places| {
                let parts = places.iter().zip(entries);
                Type::Tuple(parts.map(|(place, ty)| *known(place, ty)).collect())
            })
        }
        (Type::List { element, size }, Type::List { element: ty, .. }) => Type::List {
            element: known(element, ty),
            size: size.clone(),
        },
        (Type::Set(element), Type::Set(ty)) => Type::Set(known(element, ty)),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: key_type,
                value: value_type,
            },
        ) => Type::Dict {
            key: known(key, key_type),
            value: known(value, value_type),
        },
        _ => Type::Unknown,
    }
}

/// GEN-10, GEN-13: expand the call's packs before substituting fixed
/// arguments. An undecided pack cannot supply a value parameter's type.
pub(super) fn packed_value_pattern(
    pattern: &Type,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
) -> Type {
    let mut sequences = Vec::new();
    for (at, pack) in named_packs(pattern, generics, packs) {
        let Some(pack) = pack else {
            return Type::Unknown;
        };
        sequences.push((at, pack.types.clone()));
    }
    if sequences.is_empty() {
        pattern.clone()
    } else {
        with_written_packs(pattern, &[], &sequences)
    }
}

/// GEN-10, GEN-13: each pack of `generics` that `pattern` names, by where it
/// is declared, with what the call has decided for it. `None` for one that is
/// still undecided.
pub(super) fn named_packs<'p>(
    pattern: &Type,
    generics: &[GenericParameter],
    packs: &'p [TypePackArgument],
) -> impl Iterator<Item = (Location, Option<&'p TypePackArgument>)> {
    generics
        .iter()
        .enumerate()
        .filter(move |(_, generic)| {
            let at = generic.at;
            matches!(generic.kind, GenericKind::Pack { .. })
                && (mentions(pattern, &[at])
                    || pattern.any_part(
                        &|part| matches!(part, Type::Expansion { pack, .. } if *pack == at),
                        &|_| false,
                    ))
        })
        .map(move |(index, generic)| {
            let decided = packs.iter().find(|pack| {
                pack.parameter == index
                    && !pack.infer_from_arguments
                    && (pack.forwarded_from.is_none() || !pack.tuple_sources.is_empty())
            });
            (generic.at, decided)
        })
}

/// A `ty` with the arguments of `map` in place, and each
/// of `packs` expanded where a tuple or a struct names it (GEN-10d).
pub(super) fn with_written_packs(
    ty: &Type,
    map: &[(Location, &Argument)],
    packs: &[(Location, Vec<Type>)],
) -> Type {
    if packs.is_empty() {
        return substitute_within(ty, map);
    }
    let weight = packs
        .iter()
        .flat_map(|(_, types)| types)
        .map(crate::declared::weight)
        .fold(1, usize::saturating_add);
    substitute_with_packs(
        ty,
        map,
        &|_, _, _| None,
        &|at| {
            let (_, types) = packs.iter().find(|(pack, _)| *pack == at)?;
            Some(types.clone())
        },
        weight,
    )
}

/// GEN-2b, GEN-10: `pattern` with each expanded pack that `bound` gives the
/// types of written out, so that the positions of the others can be found.
pub(super) fn bind_packs(
    pattern: &Type,
    generics: &[GenericParameter],
    bound: &dyn Fn(usize) -> Option<Vec<Type>>,
) -> Type {
    let bind = |ty: &Type| Box::new(bind_packs(ty, generics, bound));
    match pattern {
        Type::Tuple(types) => Type::Tuple(
            types
                .iter()
                .flat_map(|ty| match expanded_pack(ty, generics).and_then(bound) {
                    Some(types) => types,
                    None => vec![bind_packs(ty, generics, bound)],
                })
                .collect(),
        ),
        Type::List { element, size } => Type::List {
            element: bind(element),
            size: size.clone(),
        },
        Type::Set(element) => Type::Set(bind(element)),
        Type::Nullable(inner) => Type::Nullable(bind(inner)),
        Type::Dict { key, value } => Type::Dict {
            key: bind(key),
            value: bind(value),
        },
        Type::Result { value, error } => Type::Result {
            value: bind(value),
            error: bind(error),
        },
        _ => pattern.clone(),
    }
}

/// GEN-30: how many of `count` entries a tuple of `types` places before its
/// first spread and after its last, in the types written there. `None` where
/// the count does not fit them; a tuple with no spread places all.
fn written_sides(
    types: &[Type],
    count: usize,
    generics: &[GenericParameter],
) -> Option<(usize, usize)> {
    let spread = |ty: &Type| expanded_pack(ty, generics).is_some();
    let Some(before) = types.iter().position(spread) else {
        return (types.len() == count).then_some((count, 0));
    };
    let after = types.iter().rev().position(spread).unwrap_or(0);
    (before + after <= count).then_some((before, after))
}

/// GEN-2b: the type in `types` of each of `count` entries, where one pack in
/// `open` can take what the others leave. `None` where the count fits none.
fn entry_places<'t>(
    types: &'t [Type],
    count: usize,
    (generics, open): (&[GenericParameter], &[Location]),
) -> Option<Vec<&'t Type>> {
    let spread = types.iter().position(|ty| {
        expanded_pack(ty, generics).is_some_and(|pack| open.contains(&generics[pack].at))
    });
    let Some(index) = spread else {
        return (types.len() == count).then(|| types.iter().collect());
    };
    if let Some(taken) = expansion(types, index, count, generics) {
        let after = &types[index + 1..];
        let entries = taken.map(|_| &types[index]);
        return Some(types[..index].iter().chain(entries).chain(after).collect());
    }
    // GEN-30: one pack spread more than once has one width at each spread.
    let pack = expanded_pack(&types[index], generics);
    let spreads = types
        .iter()
        .filter(|ty| expanded_pack(ty, generics).is_some());
    let repeated = spreads
        .clone()
        .all(|ty| expanded_pack(ty, generics) == pack);
    let spreads = spreads.count();
    let fixed = types.len() - spreads;
    let width = count
        .checked_sub(fixed)
        .filter(|rest| repeated && rest % spreads == 0)?;
    let width = width / spreads;
    let place = |ty: &'t Type| {
        let times = if expanded_pack(ty, generics).is_some() {
            width
        } else {
            1
        };
        std::iter::repeat_n(ty, times)
    };
    Some(types.iter().flat_map(place).collect())
}

/// EXPR-5: true of a report that a value does not fit its place.
fn is_two_types(report: &Diagnostic) -> bool {
    report.code == Code::Catalogued(codes::TYPE_MISMATCH) && report.rule == Some("EXPR-5")
}

/// TYPE-7, TYPE-14, EXPR-9: true where `node` has no type but the one its
/// place gives it, whatever the graph settles: `null`, `[]`, `.member`, a
/// result form, or a tuple, sequence, block or `if` made of them alone.
fn lacks_type(node: &SourceUse) -> bool {
    let node = node.ungrouped();
    if takes_its_type(&node) || node.empty_collection() {
        return true;
    }
    if node.block() {
        return node.tail().is_some_and(|tail| lacks_type(&tail));
    }
    if node.conditional() {
        return every_branch_value(&node, lacks_type);
    }
    let entries = written_entries(&node);
    match node.view().aggregate() {
        Some(Aggregate::Product) => entries.iter().any(lacks_type),
        Some(Aggregate::Sequence | Aggregate::Braces) => entries.iter().all(lacks_type),
        None => false,
    }
}

/// CTRL-10, CTRL-13: true where `holds` is true of each branch that gives the
/// `if` its value, one at least. A branch that returns gives none.
fn every_branch_value(node: &SourceUse, holds: impl Fn(&SourceUse) -> bool) -> bool {
    let branches = value_branches(node);
    !branches.is_empty() && branches.iter().all(holds)
}

/// CTRL-10: the branches of an `if` that give it a value.
fn value_branches(node: &SourceUse) -> Vec<SourceUse> {
    [true, false]
        .into_iter()
        .filter_map(|yes| node.branch(yes))
        .filter(gives_a_value)
        .collect()
}

fn gives_a_value(node: &SourceUse) -> bool {
    let node = node.ungrouped();
    if node.block() {
        return node.tail().is_some_and(|tail| gives_a_value(&tail));
    }
    !node.conditional()
        || [true, false]
            .into_iter()
            .filter_map(|yes| node.branch(yes))
            .any(|branch| gives_a_value(&branch))
}

fn written_entries(node: &SourceUse) -> Vec<SourceUse> {
    node.view().entries().map(Written::retain).collect()
}

/// GEN-2b, item 4: true where `node`, given to a place of type `pattern`,
/// leaves a type of the pack at `at` unknown whatever the graph settles, so
/// that it can never decide that pack.
fn never_supplies(
    node: &SourceUse,
    pattern: &Type,
    generics: &[GenericParameter],
    at: Location,
) -> bool {
    written_evidence(node, pattern, generics, at) != Some(Evidence::Whole)
}

/// What a value as written says of a pack, before a graph value settles.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Evidence {
    /// It lacks a type of the pack, whatever the graph settles.
    Partial,
    /// It can give the pack each of its types.
    Whole,
}

/// GEN-2b, item 4: what `node`, given to a place of type `pattern`, says of the
/// pack at `at`. `None` where it says nothing, not even how many types the pack
/// has, as a `null` or a `[]` there does (TYPE-14, EXPR-9). Where two parts of
/// a tuple name the pack, the first that says anything of it decides, and
/// takes nothing from a later one.
fn written_evidence(
    node: &SourceUse,
    pattern: &Type,
    generics: &[GenericParameter],
    at: Location,
) -> Option<Evidence> {
    let evidence = |node: &SourceUse, pattern: &Type| written_evidence(node, pattern, generics, at);
    // Any of several values of one place can supply the pack.
    let any_of = |parts: &mut dyn Iterator<Item = Option<Evidence>>| {
        parts.fold(None, |known, part| match part {
            Some(Evidence::Whole) => part,
            _ => known.or(part),
        })
    };
    let node = node.ungrouped();
    if node.block() {
        return match node.tail() {
            Some(tail) => evidence(&tail, pattern),
            None => Some(Evidence::Whole),
        };
    }
    if node.conditional() {
        let branches = value_branches(&node);
        if branches.is_empty() {
            return Some(Evidence::Whole);
        }
        return any_of(&mut branches.iter().map(|branch| evidence(branch, pattern)));
    }
    if node.view().null() || node.empty_collection() {
        return None;
    }
    let entries = written_entries(&node);
    match (pattern, node.view().aggregate()) {
        (Type::Nullable(inner), _) => evidence(&node, inner),
        (
            Type::List { element, .. } | Type::Set(element),
            Some(Aggregate::Sequence | Aggregate::Braces),
        ) => any_of(&mut entries.iter().map(|entry| evidence(entry, element))),
        // EXPR-9: the entries of a dictionary are pairs, and each side that
        // names the pack stands alone.
        (Type::Dict { key, value }, Some(_)) => {
            let sides = [&**key, &**value];
            let naming = (0..2).filter(|side| mentions(sides[*side], &[at]));
            any_of(&mut naming.flat_map(|side| {
                entries.iter().map(move |entry| {
                    written_entries(entry)
                        .get(side)
                        .map_or(Some(Evidence::Whole), |part| evidence(part, sides[side]))
                })
            }))
        }
        // ERR-2: the form written gives the types of one side alone.
        (Type::Result { value, error }, _) => match node.view().tagged_payload() {
            Some((success, payload)) => {
                let side = if success { value } else { error };
                mentions(side, &[at])
                    .then(|| evidence(&payload.retain(), side))
                    .flatten()
            }
            None => Some(Evidence::Whole),
        },
        (Type::Tuple(types), Some(Aggregate::Product)) => {
            let spread = types
                .iter()
                .position(|ty| expanded_pack(ty, generics).is_some());
            let given = match spread {
                Some(index) => expansion(types, index, entries.len(), generics),
                None => (types.len() == entries.len()).then_some(0..0),
            };
            let Some(given) = given else {
                return Some(Evidence::Whole);
            };
            types
                .iter()
                .enumerate()
                .filter(|(_, ty)| mentions(ty, &[at]))
                .find_map(|(index, ty)| match spread {
                    Some(spread) if index == spread => {
                        let lacks = entries[given.clone()].iter().any(lacks_type);
                        Some(if lacks {
                            Evidence::Partial
                        } else {
                            Evidence::Whole
                        })
                    }
                    Some(spread) if index > spread => {
                        evidence(&entries[given.end + index - spread - 1], ty)
                    }
                    _ => evidence(&entries[index], ty),
                })
        }
        _ if takes_its_type(&node) => None,
        // EXPR-8: a tuple with a `null` in it says no whole type of its own.
        (Type::Parameter { .. }, _) if lacks_type(&node) => Some(Evidence::Partial),
        _ => Some(Evidence::Whole),
    }
}

/// EXPR-9, TYPE-14: true where `value`, the reading of the list `node` with no
/// place known, holds a tuple with a `null` whose sibling tuples are typed and
/// give its position a type with no null. Nothing that the graph settles in the
/// list gives that `null` a place, so the list decides no pack of `pattern`
/// (GEN-2b, item 4). Only a tuple that is a pack alone is judged: a type
/// written beside the pack can be the place.
pub(super) fn null_beside_typed_sibling(
    (node, value): (&SourceUse, &Expr),
    pattern: &Type,
    generics: &[GenericParameter],
) -> bool {
    let node = node.ungrouped();
    let Some(Type::List { element, .. }) = not_null(Some(pattern)) else {
        return false;
    };
    let (Type::Tuple(types), ExprKind::Sequence(read)) = (&**element, &value.kind) else {
        return false;
    };
    let written = written_entries(&node);
    if written.len() != read.len()
        || !(types.iter()).all(|ty| expanded_pack(ty, generics).is_some())
    {
        return false;
    }
    let (open, typed): (Vec<_>, Vec<_>) =
        (written.iter().zip(read)).partition(|(entry, _)| branch_needs_context(entry));
    let typed: Vec<&Type> = typed.into_iter().map(|(_, entry)| &entry.ty).collect();
    if typed.is_empty() || !typed.iter().all(|ty| whole(ty)) {
        return false;
    }
    let mut siblings = TypedSiblings::new(typed);
    open.iter().any(|(entry, _)| {
        !branch_has_tail(entry, |tail| tail.view().null())
            && null_without_place(entry, &mut siblings, &mut Vec::new())
    })
}

/// The typed siblings of a tuple in a list, asked only for the positions where
/// a `null` is written.
struct TypedSiblings<'t> {
    types: Vec<&'t Type>,
    /// The answer of [`Self::lack_place`] for each position asked before, so
    /// that many nulls at one position read the siblings once.
    known: HashMap<Vec<TuplePosition>, bool>,
}

/// A position in a tuple, and how many parts that tuple has.
type TuplePosition = (usize, usize);

impl<'t> TypedSiblings<'t> {
    fn new(types: Vec<&'t Type>) -> Self {
        Self {
            types,
            known: HashMap::new(),
        }
    }

    /// EXPR-9, TYPE-14: true where each sibling has the position that `path`
    /// leads to, from the outer tuple inwards, and none admits a null there. A
    /// generic parameter of the caller's can stand for a type that does.
    fn lack_place(&mut self, path: &[TuplePosition]) -> bool {
        if let Some(known) = self.known.get(path) {
            return *known;
        }
        let lack = self.types.iter().all(|sibling| {
            #[cfg(test)]
            tests::SIBLING_VISITS.set(tests::SIBLING_VISITS.get() + 1);
            let place = path
                .iter()
                .try_fold(*sibling, |ty, &(position, width)| match ty {
                    Type::Tuple(types) if types.len() == width => types.get(position),
                    _ => None,
                });
            place.is_some_and(|ty| !matches!(ty, Type::Nullable(_) | Type::Parameter { .. }))
        });
        self.known.insert(path.to_vec(), lack);
        lack
    }
}

/// EXPR-9, TYPE-14: true where `part`, which `path` leads to, ends in a
/// `null`, at any depth of a tuple, for which the `siblings` have no place.
/// The siblings are read only once a `null` is found. `path` is left as given.
fn null_without_place(
    part: &SourceUse,
    siblings: &mut TypedSiblings<'_>,
    path: &mut Vec<TuplePosition>,
) -> bool {
    branch_needs_context(part)
        && branch_has_tail(part, |tail| {
            if tail.view().null() {
                return siblings.lack_place(path);
            }
            if tail.view().aggregate() != Some(Aggregate::Product) {
                return false;
            }
            let parts = written_entries(tail);
            parts.iter().enumerate().any(|(position, part)| {
                path.push((position, parts.len()));
                let found = null_without_place(part, siblings, path);
                path.pop();
                found
            })
        })
}

/// ERR-2: the payload of a written `ok` or `err` given to a place of type
/// `pattern`, with the type of its side of the result, where that names a pack
/// of `generics` still `unfound`.
pub(super) fn payload_of_pack<'t>(
    node: &SourceUse,
    pattern: &'t Type,
    generics: &[GenericParameter],
    unfound: &[Location],
) -> Option<(SourceUse, &'t Type)> {
    let tag = node.ungrouped();
    let (success, payload) = tag.view().tagged_payload()?;
    let Type::Result { value, error } = not_null(Some(pattern)).unwrap_or(pattern) else {
        return None;
    };
    let side = if success { &**value } else { &**error };
    let mut open = (generics.iter()).filter(|generic| unfound.contains(&generic.at));
    open.any(|generic| is_pack(generic) && mentions(side, &[generic.at]))
        .then(|| (payload.retain(), side))
}

/// GEN-2, GEN-8: true where `node`, given to a place of type `pattern`, can
/// give the parameter at `at` its type once the graph settles.
pub(super) fn can_supply(
    node: &SourceUse,
    pattern: &Type,
    generics: &[GenericParameter],
    at: Location,
) -> bool {
    mentions(pattern, &[at])
        && written_evidence(node, pattern, generics, at) == Some(Evidence::Whole)
}

/// GEN-2 and GEN-2b, item 4: true where `node`, given to a place of type
/// `pattern` before its graph value settles, may still decide `generic`.
pub(super) fn may_supply(
    node: &SourceUse,
    pattern: &Type,
    generics: &[GenericParameter],
    generic: &GenericParameter,
) -> bool {
    mentions(pattern, &[generic.at])
        && !(is_pack(generic) && never_supplies(node, pattern, generics, generic.at))
}

/// GEN-2b, item 4: the packs `pattern` names that `node` never decides.
pub(super) fn partial_packs(
    node: &SourceUse,
    pattern: &Type,
    generics: &[GenericParameter],
) -> Vec<usize> {
    let never = |generic: &GenericParameter| {
        is_pack(generic)
            && mentions(pattern, &[generic.at])
            && never_supplies(node, pattern, generics, generic.at)
    };
    (0..generics.len())
        .filter(|&index| never(&generics[index]))
        .collect()
}

/// GEN-2b, item 4: `actual`, read against `pattern`, without what it says of
/// the `packs` it does not decide. A part another argument gave a type would
/// otherwise make its tuple look whole. The other parts are kept.
pub(super) fn without_packs(
    pattern: &Type,
    actual: Type,
    generics: &[GenericParameter],
    packs: &[usize],
) -> Type {
    if packs.is_empty() {
        return actual;
    }
    let within = |pattern: &Type, actual: Type| without_packs(pattern, actual, generics, packs);
    let boxed = |pattern: &Type, actual: Box<Type>| Box::new(within(pattern, *actual));
    match (pattern, actual) {
        (Type::Nullable(inner), Type::Nullable(actual)) => Type::Nullable(boxed(inner, actual)),
        (Type::Nullable(inner), actual) => within(inner, actual),
        (Type::Set(inner), Type::Set(actual)) => Type::Set(boxed(inner, actual)),
        (Type::List { element, .. }, Type::List { element: own, size }) => Type::List {
            element: boxed(element, own),
            size,
        },
        (
            Type::Dict { key, value },
            Type::Dict {
                key: own_key,
                value: own_value,
            },
        ) => Type::Dict {
            key: boxed(key, own_key),
            value: boxed(value, own_value),
        },
        (
            Type::Result { value, error },
            Type::Result {
                value: own_value,
                error: own_error,
            },
        ) => Type::Result {
            value: boxed(value, own_value),
            error: boxed(error, own_error),
        },
        (Type::Tuple(types), Type::Tuple(own)) => {
            let count = own.len();
            let spread = types
                .iter()
                .position(|ty| expanded_pack(ty, generics).is_some());
            let taken = match spread {
                Some(index) => expansion(types, index, count, generics),
                None => (types.len() == count).then_some(count..count),
            };
            let Some(taken) = taken else {
                return Type::Unknown;
            };
            let part = |(position, own): (usize, Type)| {
                if taken.contains(&position) {
                    let pack = spread.and_then(|index| expanded_pack(&types[index], generics));
                    return match pack {
                        Some(pack) if packs.contains(&pack) => Type::Unknown,
                        _ => own,
                    };
                }
                let index = if position < taken.start {
                    position
                } else {
                    types.len() - (count - position)
                };
                within(&types[index], own)
            };
            Type::Tuple(own.into_iter().enumerate().map(part).collect())
        }
        (_, actual) => actual,
    }
}

/// GEN-10: the entries, of `count`, that the expansion at `index` of a
/// tuple's `types` takes. `None` where another expansion shares them.
fn expansion(
    types: &[Type],
    index: usize,
    count: usize,
    generics: &[GenericParameter],
) -> Option<std::ops::Range<usize>> {
    let after = types.len() - index - 1;
    let shared = types
        .iter()
        .enumerate()
        .any(|(other, ty)| other != index && expanded_pack(ty, generics).is_some());
    (!shared && index + after <= count).then(|| index..count - after)
}

/// GEN-2b, item 4: `actual`, the type of `node`, without the packs it never
/// decides, where it is still `unsettled`. A later part gives an earlier one
/// nothing, though the graph value it waits for hides that it lacks a type.
pub(super) fn without_later_parts(
    actual: Type,
    unsettled: bool,
    (node, pattern): (&SourceUse, &Type),
    generics: &[GenericParameter],
) -> Type {
    if !unsettled {
        return actual;
    }
    let partial = partial_packs(node, pattern, generics);
    without_packs(pattern, actual, generics, &partial)
}

/// GEN-2b, item 4: takes back what a partial tuple said of a pack, so that
/// a later whole input decides it. Where there is none, the caller reads
/// the evidence again for the width alone. A pack that callbacks reflect
/// is settled with them, in order (GEN-17), and one that a graph value may
/// still complete is left to the instance (GEN-7).
pub(super) fn reopen(
    (generics, patterns): (&[GenericParameter], &[&Type]),
    evidence: &[(Type, Type)],
    by_argument: &[bool],
    (late, pending): (&HashSet<Location>, &HashSet<Location>),
    found: &mut [Option<Argument>],
) {
    let decides = |index: usize| {
        let at = generics[index].at;
        let reflected = patterns.iter().any(|pattern| {
            matches!(pattern, Type::Function(template)
                if template.named_pack.as_ref().is_some_and(|pack| pack.at == at))
        });
        by_argument[index] && !reflected && !pending.contains(&at)
    };
    let inputs = || {
        let late: Vec<_> = late.iter().copied().collect();
        evidence
            .iter()
            .filter(|(pattern, _)| !mentions(pattern, &late))
            .map(|(pattern, actual)| (pattern, actual))
            .collect()
    };
    reopen_where(generics, found, decides, inputs, infer_complete);
}

/// GEN-2b, item 4: takes back each pack of `found` that a tuple known in part
/// decided, where `reopens` says that a later input may, and has `learn` read
/// the `inputs` again for those still open.
pub(super) fn reopen_where<'t>(
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    reopens: impl Fn(usize) -> bool,
    inputs: impl FnOnce() -> Vec<(&'t Type, &'t Type)>,
    learn: impl Fn(&Type, &Type, &[GenericParameter], &mut [Option<Argument>]),
) {
    let mut reopened = false;
    for (index, bound) in found.iter_mut().enumerate() {
        if open_pack(bound) && reopens(index) {
            *bound = None;
            reopened = true;
        }
    }
    if reopened {
        revisit_tuple_inputs(&inputs(), generics, found, learn);
    }
}

/// GEN-2b (item 4), GEN-17: what is found where a callback of type
/// `pattern` stands, without the packs that earlier tuples said only a part
/// of: in its declared order the callback decides those, before a later
/// tuple does. One that a graph value of an earlier tuple can still decide
/// is kept (GEN-7). `None` where the callback has none to decide.
pub(super) fn without_partial_packs(
    pattern: &Type,
    generics: &[GenericParameter],
    found: &[Option<Argument>],
    pending: &HashSet<Location>,
) -> Option<Vec<Option<Argument>>> {
    let mut taken = found.to_vec();
    let mut any = false;
    for (generic, value) in generics.iter().zip(&mut taken) {
        if open_pack(value) && mentions(pattern, &[generic.at]) && !pending.contains(&generic.at) {
            *value = None;
            any = true;
        }
    }
    any.then_some(taken)
}

/// GEN-2b (item 4), EXPR-9: the packs whose only sources are tuples read
/// without a type, as the entries of a list with a contextual part are, so
/// that not even a width was captured and nothing pending can give one.
fn uncaptured_packs(
    given: &PartialGiven<'_>,
    (late, pending): (&HashSet<Location>, &HashSet<Location>),
) -> Vec<Location> {
    let names = |pattern: &Type, at| mentions(pattern, &[at]);
    given
        .generics
        .iter()
        .enumerate()
        .filter(|&(index, generic)| is_pack(generic) && given.found[index].is_none())
        .map(|(index, generic)| (index, generic.at))
        .filter(|(_, at)| !late.contains(at) && !pending.contains(at))
        .filter(|&(_, at)| {
            given
                .evidence
                .iter()
                .any(|(pattern, actual)| names(pattern, at) && !whole(actual))
                // ERR-2: an `ok` or an `err` is not read before its place
                // is known, so it leaves no evidence but how it is written.
                || given.assigned.iter().any(|entry| {
                    entry.slot.is_some_and(|slot| {
                        entry.value.ungrouped().view().tagged_payload().is_some()
                            && never_supplies(
                                &entry.value,
                                given.patterns[slot],
                                given.generics,
                                at,
                            )
                    })
                })
        })
        .filter(|&(index, at)| {
            given.assigned.iter().filter_map(|entry| entry.slot).all(|slot| {
                given.slots[slot].type_pack != Some(index)
                    && !matches!(given.patterns[slot], Type::Function(_) if names(given.patterns[slot], at))
            })
        })
        .map(|(_, at)| at)
        .collect()
}

/// GEN-2b (item 4), FN-17: takes into `found` what a callback decided in
/// `trial`, which began as `opened`. Each pack stands alone: one the callback
/// left undecided keeps what its tuples said, and the answer is then false,
/// for the callback is still to be read in its order.
pub(super) fn adopt_decided_packs(
    found: &mut Vec<Option<Argument>>,
    opened: &[Option<Argument>],
    trial: Vec<Option<Argument>>,
) -> bool {
    let decided = |index: usize| trial[index].is_some() && !open_pack(&trial[index]);
    let taken: Vec<_> = (0..found.len())
        .filter(|&index| found[index].is_some() && opened[index].is_none())
        .collect();
    if taken.iter().all(|&index| decided(index)) {
        *found = trial;
        return true;
    }
    for index in taken {
        if decided(index) {
            found[index].clone_from(&trial[index]);
        }
    }
    false
}

/// GEN-10: a pack nothing has decided or given a width has none. A tuple of it is
/// no tuple of one unknown type, so a callback's place in `template` is left
/// open and the callback's own input or result says what the pack is (GEN-2).
pub(super) fn open_callback_places(
    pattern: &Type,
    generics: &[GenericParameter],
    found: &[Option<Argument>],
    template: &mut FunctionType,
) {
    let Type::Function(declared) = pattern else {
        return;
    };
    let open: Vec<_> = generics
        .iter()
        .zip(found)
        .filter(|(generic, value)| is_pack(generic) && value.is_none())
        .map(|(generic, _)| generic.at)
        .collect();
    for (input, place) in template.parameters.iter_mut().zip(&declared.parameters) {
        if let FunctionParameter::Fixed { ty, .. } = input
            && mentions(place.ty(), &open)
        {
            *ty = Type::Unknown;
        }
    }
    if let (Some(result), Some(place)) = (&mut template.result, &declared.result)
        && mentions(place, &open)
    {
        *result = Type::Unknown;
    }
}

impl Typer<'_> {
    /// GEN-7: the packs `pattern` names, where a graph value in `value` has
    /// yet to settle and can still give them a type.
    pub(super) fn pending_packs(
        &self,
        (node, value): (&SourceUse, &Expr),
        pattern: &Type,
        generics: &[GenericParameter],
    ) -> Vec<Location> {
        if !self.modes.graph() || self.modes.hook().is_some() || whole(&value.ty) {
            return Vec::new();
        }
        // EXPR-9: a list whose parts have all settled only waits to be
        // joined, which gives none of them a type.
        if self.category(value) != ValueCategory::Unsettled && !waiting_for_part(self, value) {
            return Vec::new();
        }
        generics
            .iter()
            .filter(|generic| is_pack(generic) && mentions(pattern, &[generic.at]))
            .filter(|generic| !never_supplies(node, pattern, generics, generic.at))
            .map(|generic| generic.at)
            .collect()
    }

    /// GEN-2b, GEN-10, FN-8: gives each partial pack the types of the values
    /// that share it, where those are whole, and tells which packs are left
    /// with a type that nothing will give. The second answer is of those whose
    /// width is still to come, which are then `late` and without an entry.
    pub(super) fn settle_partial_packs(
        &mut self,
        given: &PartialGiven<'_>,
        packs: &mut Vec<TypePackArgument>,
        late: &mut HashSet<Location>,
        pending: &mut HashSet<Location>,
    ) -> (Vec<Location>, Vec<usize>) {
        let mut open = Vec::new();
        let mut undecided = Vec::new();
        for pack in packs.iter_mut() {
            let at = given.generics[pack.parameter].at;
            if pack.types.iter().all(whole)
                || pack.reflected.is_some()
                || pack.forwarded_from.is_some()
                || late.contains(&at)
                || given.named == Some(pack.parameter)
            {
                continue;
            }
            if !pending.contains(&at) {
                match self.types_from_values(given, pack) {
                    PackValues::Whole(types) => {
                        pack.types = types;
                        continue;
                    }
                    PackValues::Open => open.push(at),
                    PackValues::Pending => {
                        pending.insert(at);
                    }
                }
            }
            // GEN-2, GEN-7: a tuple that is whole once its graph values
            // settle decides the pack, its width included, and the types it
            // has now are those of the pack.
            match given.deciding_tuple(pack.parameter) {
                Some(Some(binding)) if pending.contains(&at) => {
                    *pack = binding;
                    pack.bounds_judged = true;
                    self.check_tuple_pack_for(
                        given.at,
                        &given.generics[pack.parameter],
                        pack,
                        given.takes,
                    );
                }
                Some(None) if pending.contains(&at) => {
                    late.insert(at);
                    undecided.push(pack.parameter);
                }
                // GEN-2b, item 4: what a tuple that is not whole says is no
                // place for another argument. Only its width is kept.
                _ => pack.types.fill(Type::Unknown),
            }
        }
        packs.retain(|pack| !undecided.contains(&pack.parameter));
        open.extend(uncaptured_packs(given, (late, pending)));
        (open, undecided)
    }

    /// [`Typer::check_widened_tails`] of an argument or a field that is not itself
    /// a constructor. One that is was read again in the settled place.
    pub(super) fn check_widened_parts(&mut self, value: &Expr, expected: &Type) {
        if !matches!(
            value.kind,
            ExprKind::Construct { .. } | ExprKind::Call { .. }
        ) {
            self.check_widened_tails(value, expected);
        }
    }

    /// GEN-1c, CTRL-10: a widened argument or field supplies the schema of the
    /// keyed literals at its value tails, and of those in a tag, a tuple or a
    /// collection written out there (ERR-2, EXPR-8, EXPR-9). Their operands have
    /// already been checked with the facts established by the block statements
    /// and branch conditions (ERR-3). A constructor that names its struct was
    /// read again before this, where the fields settled (GEN-2e).
    pub(super) fn check_widened_tails(&mut self, value: &Expr, expected: &Type) {
        // TYPE-5, TYPE-14: a literal takes the non-null schema.
        let schema = not_null(Some(expected)).unwrap_or(expected);
        match (&value.kind, schema) {
            (
                ExprKind::Block {
                    value: Some(tail), ..
                },
                _,
            ) if whole(&value.ty) => self.check_widened_tails(tail, expected),
            (
                ExprKind::If {
                    then,
                    otherwise,
                    inference,
                    ..
                },
                _,
            ) => {
                for branch in inference.value_branches(&**then, otherwise.as_deref()) {
                    self.check_widened_tails(branch, expected);
                }
            }
            (ExprKind::Tagged { success, payload }, Type::Result { value, error }) => {
                self.check_widened_tails(payload, tagged_side(*success, value, error).0);
            }
            (ExprKind::Tuple(entries), Type::Tuple(types)) if entries.len() == types.len() => {
                for (entry, ty) in entries.iter().zip(types) {
                    self.check_widened_tails(entry, ty);
                }
            }
            (ExprKind::Sequence(entries), Type::List { element, .. } | Type::Set(element)) => {
                for entry in entries {
                    self.check_widened_tails(entry, element);
                }
            }
            (ExprKind::Pairs(entries), Type::Dict { key, value }) => {
                for (own_key, own_value) in entries {
                    self.check_widened_tails(own_key, key);
                    self.check_widened_tails(own_value, value);
                }
            }
            (
                ExprKind::Construct { .. } | ExprKind::Call { .. },
                Type::Named {
                    module,
                    declaration,
                    ..
                },
            ) => {
                // The ordinary constructor check rejects an abstract one (TYPE-3).
                let provisional = not_null(Some(&value.ty)).unwrap_or(&value.ty);
                if self.widens(provisional, schema)
                    && let Some(node) = contextual_tail_use(self, value).map(ungrouped)
                    && node.view().keyed()
                {
                    let declared = &self.env.program.modules[*module].declarations[*declaration];
                    self.results
                        .diagnostics
                        .emit(abstract_construction(declared, node.list_at()));
                }
            }
            _ => {}
        }
    }

    /// GEN-2b, EXPR-8, EXPR-9: fits a settled value to a type found only
    /// now. The entries of a tuple or a list written out each have their own
    /// place in it, as where the type is known when they are read.
    pub(super) fn fit_parts(&mut self, value: Expr, expected: &Type, place: &str) -> Expr {
        if value.ty != *expected && whole(&value.ty) {
            let mark = self.mark();
            let before = self.results.diagnostics.len();
            if let Some(fitted) = self.fit_entries(&value, expected)
                && self.results.diagnostics.len() == before
            {
                return fitted;
            }
            self.take_back(mark, false);
        }
        self.fit_input(value, expected, place)
    }

    fn fit_entries(&mut self, value: &Expr, expected: &Type) -> Option<Expr> {
        let mut value = value.clone();
        // CTRL-13, EXPR-9: a written `null` is a value of a `T?` alone.
        let places_null =
            |entry: &Expr, ty: &Type| !matches!(ty, Type::Nullable(_)) && gives_null(entry);
        let mut fit = |entry: &mut Expr, ty: &Type| {
            *entry = self.fit_parts(entry.clone(), ty, "this entry");
        };
        // TYPE-14: a value written for a `T?` has the parts of a `T`.
        let shape = not_null(Some(expected)).unwrap_or(expected);
        match (&mut value.kind, shape) {
            (ExprKind::Tuple(entries), Type::Tuple(types)) if entries.len() == types.len() => {
                for (entry, ty) in entries.iter_mut().zip(types) {
                    if places_null(entry, ty) {
                        return None;
                    }
                    fit(entry, ty);
                }
            }
            (ExprKind::Sequence(entries), Type::List { element, size }) if matches!(&value.ty, Type::List { size: own, .. } if own == size) => {
                for entry in entries {
                    fit(entry, element);
                }
            }
            (ExprKind::Sequence(entries), Type::Set(element))
                if matches!(&value.ty, Type::Set(_)) =>
            {
                for entry in entries {
                    fit(entry, element);
                }
            }
            (ExprKind::Pairs(entries), Type::Dict { key, value: item })
                if matches!(&value.ty, Type::Dict { .. }) =>
            {
                for (own_key, own_item) in entries {
                    if places_null(own_item, item) {
                        return None;
                    }
                    fit(own_key, key);
                    fit(own_item, item);
                }
            }
            // ERR-2: the payload is read as its side of the place's result.
            (
                ExprKind::Tagged { success, payload },
                Type::Result {
                    value: given,
                    error,
                },
            ) => {
                let (side, _) = tagged_side(*success, given, error);
                if places_null(payload, side) {
                    return None;
                }
                fit(payload, side);
            }
            // CTRL-10, EXPR-5: the place of a block is its last value's.
            (
                ExprKind::Block {
                    value: Some(tail), ..
                },
                _,
            ) => {
                fit(tail, expected);
                value.ty = tail.ty.clone();
                return Some(self.fit_input(value, expected, "this value"));
            }
            // CTRL-13: an `if` keeps the `?` it has of its own, which its
            // place then judges.
            (
                ExprKind::If {
                    then,
                    otherwise,
                    inference,
                    ..
                },
                _,
            ) => {
                let ty = match &value.ty {
                    Type::Nullable(_) => nullable(expected.clone()),
                    _ => expected.clone(),
                };
                for branch in inference.value_branches(&mut **then, otherwise.as_deref_mut()) {
                    fit(branch, &ty);
                }
                value.ty = ty;
                return Some(self.fit_input(value, expected, "this value"));
            }
            _ => return None,
        }
        value.ty = shape.clone();
        Some(self.fit_input(value, expected, "this value"))
    }

    /// GEN-2b, item 4: an argument that leaves a pack in `open` without a
    /// type says what it lacks, and its other parts keep their own places.
    /// `packs` and `map` are what the call decided, but for `unfound`. One
    /// already read as `placeless` speaks first, and `from` is where it began.
    pub(super) fn report_open_argument(
        &mut self,
        node: &SourceUse,
        (pattern, slot): (&Type, &Slot<'_>),
        (packs, map, unfound): (&PackTypes<'_>, &[(Location, &Argument)], &[Location]),
        given: (&[GenericParameter], &[Location]),
        (from, placeless): (usize, bool),
    ) {
        let (generics, open) = given;
        if open.is_empty()
            || placeless && self.results.diagnostics.len() != from
            || matches!(pattern, Type::Trace { .. })
            || matches!(slot.ty, Type::Endpoint(_) | Type::Function(_))
        {
            return;
        }
        let place = match slot.type_pack {
            Some(pack) if open.contains(&generics[pack].at) => Type::Unknown,
            Some(_) => return,
            None => {
                let known: Vec<_> = map
                    .iter()
                    .copied()
                    .filter(|(at, _)| !unfound.contains(at))
                    .collect();
                packs.project_known(pattern, &known, &[]).0
            }
        };
        self.report_missing_context(node, &place, given, (from, false));
    }

    /// GEN-2b (item 4), GEN-8: reads again each part of `node` that stands
    /// where `place` has no type and nothing will give it one, with nothing
    /// expected of it, so that it reports the context it lacks (TYPE-7,
    /// TYPE-14, EXPR-9). The parts whose place is known keep that place.
    /// A pack in `open` that `place` still names has no width of its own.
    /// `from` is where the reports of the argument's own reading begin: a
    /// part one of them explains is left at that (ERR-9). `inside` is true
    /// in a block, whose names are not in scope here (CTRL-10).
    pub(super) fn report_missing_context(
        &mut self,
        node: &SourceUse,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
        (from, inside): (usize, bool),
    ) {
        let open = given.1;
        let node = node.ungrouped();
        let known = !matches!(place, Type::Unknown | Type::Hole)
            && !matches!(place, Type::Parameter { at, .. } if open.contains(at));
        let undecided = !whole(place) || mentions(place, open);
        if undecided && !inside && self.has_own_type(&node) {
            self.report_two_types(&node, place, given, from);
            let parts = matches!(
                place,
                Type::Tuple(_) | Type::Nullable(_) | Type::Named { .. }
            );
            if !parts || node.block() || node.conditional() {
                return;
            }
        }
        let entries = written_entries(&node);
        let product = node.view().aggregate() == Some(Aggregate::Product);
        if !known && !product {
            if lacks_type(&node) && !has_ordered_block(&node)
                || !inside && !node.literal() && !matches!(node.term(), Term::Ref(_))
            {
                self.read_alone(&node, from);
                return;
            }
        } else if !known {
            for entry in &entries {
                self.report_missing_context(entry, place, given, (from, inside));
            }
            return;
        }
        if node.block() {
            // CTRL-10: what stands before the last value can name something.
            let scoped = inside || node.parts().nth(1).is_some();
            if let Some(tail) = node.tail() {
                self.report_missing_context(&tail, place, given, (from, scoped));
            }
            // Its names are in scope where it is read whole.
            if scoped && !inside && undecided {
                self.report_block(&node, place, given, from);
            }
            return;
        }
        if node.conditional() {
            for branch in [true, false].into_iter().filter_map(|yes| node.branch(yes)) {
                self.report_missing_context(&branch, place, given, (from, inside));
            }
            return;
        }
        match (place, node.view().aggregate()) {
            (Type::Nullable(inner), _) if !node.view().null() => {
                self.report_missing_context(&node, inner, given, (from, inside));
            }
            (Type::Tuple(types), Some(Aggregate::Product)) => {
                let Some(places) = entry_places(types, entries.len(), given) else {
                    return;
                };
                self.report_parts(entries.iter().zip(places), given, (from, inside));
            }
            (
                Type::List { element, .. } | Type::Set(element),
                Some(Aggregate::Sequence | Aggregate::Braces),
            ) => {
                let before = self.results.diagnostics.len();
                let parts = entries.iter().map(|entry| (entry, &**element));
                self.report_parts(parts, given, (from, inside));
                if undecided && !inside && self.results.diagnostics.len() == before {
                    self.report_two_types(&node, place, given, from);
                }
            }
            (Type::Dict { key, value }, Some(_)) => {
                let before = self.results.diagnostics.len();
                for entry in &entries {
                    if let [k, v] = written_entries(entry).as_slice() {
                        self.report_missing_context(k, key, given, (from, inside));
                        self.report_missing_context(v, value, given, (from, inside));
                    }
                }
                // EXPR-9, GEN-7a: a sibling may supply context while
                // ruling out an entry even before the pack settles.
                if undecided && !inside && self.results.diagnostics.len() == before {
                    self.report_two_types(&node, place, given, from);
                }
            }
            (Type::Result { value, error }, _) => {
                if let Some((success, payload)) = node.view().tagged_payload() {
                    let side = if success { value } else { error };
                    self.report_missing_context(&payload.retain(), side, given, (from, inside));
                }
            }
            // GEN-2, TYPE-5: a struct built where the pack is open takes its
            // type from its fields, and has no place to give them. Where that
            // reading reports nothing, each field is read as a part.
            (Type::Named { .. }, None) if undecided => {
                let before = self.results.diagnostics.len();
                if !inside {
                    self.read_alone(&node, from);
                }
                if self.results.diagnostics.len() == before {
                    let fields = self.written_fields(&node, place).unwrap_or_default();
                    let parts = fields.iter().map(|(field, place)| (field, place));
                    self.report_parts(parts, given, (from, inside));
                }
            }
            _ => {}
        }
    }

    /// GEN-2b, EXPR-9: the same for each of `parts` where its place says. A
    /// pack that one of them decides gives the parts after it their type.
    fn report_parts<'t>(
        &mut self,
        parts: impl Iterator<Item = (&'t SourceUse, &'t Type)>,
        (generics, open): (&[GenericParameter], &[Location]),
        (from, inside): (usize, bool),
    ) {
        let mut open = open.to_vec();
        // The entries of one expanded pack decide it together.
        let mut lacking = Vec::new();
        let mut parts = parts.peekable();
        while let Some((part, place)) = parts.next() {
            let before = self.results.diagnostics.len();
            let spread = expanded_pack(place, generics).map(|pack| generics[pack].at);
            if let Some(at) = spread {
                if !open.contains(&at) {
                    continue;
                }
                self.report_missing_context(
                    part,
                    &Type::Unknown,
                    (generics, &open),
                    (from, inside),
                );
                if self.results.diagnostics.len() != before || lacks_type(part) {
                    lacking.push(at);
                }
                let more = parts
                    .peek()
                    .is_some_and(|(_, next)| std::ptr::eq(*next, place));
                open.retain(|pack| *pack != at || more || lacking.contains(pack));
                continue;
            }
            self.report_missing_context(part, place, (generics, &open), (from, inside));
            if self.results.diagnostics.len() == before {
                let decided = self.packs_decided(part, place, (generics, &open), inside);
                open.retain(|pack| !decided.contains(pack));
            }
        }
    }

    /// GEN-2b: the packs in `open` that `part` gives every type of, where its
    /// place names them. The names of a block that it is `inside` are not in
    /// scope, and it is then judged as it is written.
    fn packs_decided(
        &mut self,
        part: &SourceUse,
        place: &Type,
        (generics, open): (&[GenericParameter], &[Location]),
        inside: bool,
    ) -> Vec<Location> {
        let named = open.iter().filter(|pack| mentions(place, &[**pack]));
        if inside || !self.may_reread() {
            let written = |pack: &&Location| {
                !part.empty_collection() && !never_supplies(part, place, generics, **pack)
            };
            return named.filter(written).copied().collect();
        }
        let mark = self.mark();
        let value = self.read_source(part, None);
        self.take_back(mark, false);
        let mut inputs = Vec::new();
        contextual_inputs(self.env.program, generics, place, &value, &mut inputs);
        let decides = |pack: Location| {
            inputs.iter().any(|(pattern, input)| {
                let (Type::Tuple(types), Type::Tuple(given)) = (pattern, &input.ty) else {
                    return mentions(pattern, &[pack]) && whole(&input.ty);
                };
                let spread = types.iter().position(|ty| {
                    expanded_pack(ty, generics).is_some_and(|index| generics[index].at == pack)
                });
                spread
                    .and_then(|index| expansion(types, index, given.len(), generics))
                    .is_some_and(|taken| given[taken].iter().all(whole))
            })
        };
        named.copied().filter(|pack| decides(*pack)).collect()
    }

    /// TYPE-5, GEN-2: the fields `node` writes, each with the type that the
    /// struct `place` gives it, where `node` constructs that struct and
    /// leaves its generic arguments to be found.
    fn written_fields(&self, node: &SourceUse, place: &Type) -> Option<Vec<(SourceUse, Type)>> {
        let Type::Named {
            module,
            declaration,
            widths,
            arguments,
            ..
        } = place
        else {
            return None;
        };
        let program = self.env.program;
        let (owner, named) = self.named_declarations(&node.callee()?)?;
        let Detail::Struct(read) = &program.modules[*module].details[*declaration] else {
            return None;
        };
        if owner != *module || !named.contains(declaration) {
            return None;
        }
        let types = program.specialized_members(read, arguments, widths.as_deref())?;
        Some(
            node.view()
                .arguments()
                .filter_map(|(name, value)| {
                    let name = name?;
                    let mut members = read.members.iter().zip(&types);
                    let (_, ty) = members.find(|(member, _)| member.name == *name.text)?;
                    Some((value.retain(), ty.clone()))
                })
                .collect(),
        )
    }

    /// GEN-1c, GEN-2b: whether an argument or field of the struct `offer` keeps
    /// the reading it has alone at `pattern`, a parameter and nothing more. It
    /// was read so to see if it widens the struct that decides the parameter,
    /// and it fits `place`, which that struct is.
    pub(super) fn keeps_own_struct(
        &self,
        (pattern, generics): (&Type, &[GenericParameter]),
        (place, offer): (&Type, &Type),
    ) -> bool {
        super::unification::bare_parameter(pattern, generics).is_some()
            && matches!((place, offer), (Type::Named { .. }, Type::Named { .. }))
            && place != offer
            && self.admits(place, offer)
    }

    /// GEN-2, TYPE-5: whether a struct in a value of type `offer` is not the
    /// one of its settled `place`, where `pattern` names a parameter there that
    /// the value is `deciding`.
    pub(super) fn builds_another(
        &self,
        pattern: &Type,
        (place, offer): (&Type, &Type),
        given: (&[GenericParameter], &[Location]),
    ) -> bool {
        let (generics, deciding) = given;
        if !mentions(pattern, deciding) {
            return false;
        }
        let differs = |pattern: &Type, place: &Type, offer: &Type| {
            self.builds_another(pattern, (place, offer), given)
        };
        match (pattern, place, offer) {
            (_, Type::Named { .. }, Type::Named { .. }) => !self.admits(place, offer),
            (Type::Nullable(pattern), Type::Nullable(place), _) => {
                differs(pattern, place, not_null(Some(offer)).unwrap_or(offer))
            }
            (Type::Tuple(patterns), Type::Tuple(places), Type::Tuple(offers))
                if places.len() == offers.len() =>
            {
                let spread = patterns
                    .iter()
                    .position(|ty| expanded_pack(ty, generics).is_some());
                let taken = match spread {
                    Some(index) => expansion(patterns, index, places.len(), generics),
                    None => (patterns.len() == places.len()).then_some(0..0),
                };
                taken.is_some_and(|taken| {
                    places
                        .iter()
                        .zip(offers)
                        .enumerate()
                        .any(|(at, (place, offer))| {
                            let pattern = match spread {
                                Some(index) if taken.contains(&at) => &patterns[index],
                                Some(_) if at >= taken.end => {
                                    &patterns[patterns.len() - (places.len() - at)]
                                }
                                _ => &patterns[at],
                            };
                            differs(pattern, place, offer)
                        })
                })
            }
            (
                Type::List { element, .. },
                Type::List { element: place, .. },
                Type::List { element: offer, .. },
            )
            | (Type::Set(element), Type::Set(place), Type::Set(offer)) => {
                differs(element, place, offer)
            }
            (
                Type::Dict { key, value },
                Type::Dict { key: k, value: v },
                Type::Dict {
                    key: own_key,
                    value: own_value,
                },
            ) => differs(key, k, own_key) || differs(value, v, own_value),
            _ => false,
        }
    }

    /// ERR-9: whether an error reported since `from` is about a part of what
    /// stands `at`.
    pub(super) fn explained(&self, at: Location, from: usize) -> bool {
        self.results.diagnostics.as_slice()[from..]
            .iter()
            .any(|report| {
                report.severity == Severity::Error
                    && report.primary.file == at.file
                    && at.span.start <= report.primary.span.start
                    && report.primary.span.end <= at.span.end
            })
    }

    /// Reads `node` with nothing expected of it for its reports alone, where
    /// no report since `from` is about a part of it already (ERR-9).
    pub(super) fn read_alone(&mut self, node: &SourceUse, from: usize) {
        self.report_without_context(node, from, |_| true);
    }

    /// GEN-10d, TYPE-14: the same for the parts of `node` that `place` gives
    /// no type, where it spreads two packs in one tuple. A part whose type
    /// `place` writes keeps that place.
    pub(super) fn read_unplaced(
        &mut self,
        node: &SourceUse,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
        from: usize,
    ) {
        let own = self.own_parts_of(node, place, given);
        self.report_without_context(node, from, |report| {
            let parts = (own.structs.iter().chain(&own.entries)).chain(&own.unplaced);
            { parts }.any(within(report))
                || is_two_types(report) && own.conflicts.iter().any(within(report))
        });
    }

    /// EXPR-5, EXPR-8: fits `node` to what `place` says of it, for a field
    /// that nothing reads in its place later. Only a value that does not fit
    /// is reported: a part that names an open pack has no place here.
    pub(super) fn fit_known_place(
        &mut self,
        node: &SourceUse,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
    ) {
        if !self.may_reread() {
            return;
        }
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        let ty = self.read_source(node, None).ty;
        self.take_back(mark, false);
        let place = known_place(place, &ty, given);
        let mark = self.mark();
        let value = self.read_source(node, Some(&place));
        self.fit(value, &place, "this field");
        let reports = self.results.diagnostics.as_slice()[before..].to_vec();
        self.take_back(mark, false);
        for report in reports.into_iter().filter(is_two_types) {
            self.results.diagnostics.emit(report);
        }
    }

    /// EXPR-9: the same for the entries of one list that have two types of
    /// their own (EXPR-5), where the type is not one that `place` writes.
    fn report_two_types(
        &mut self,
        node: &SourceUse,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
        from: usize,
    ) {
        let own = self.own_parts_of(node, place, given);
        self.report_without_context(node, from, |report| {
            let parts = own.structs.iter().chain(&own.entries).chain(&own.conflicts);
            // TYPE-14: a null given a non-nullable sibling's place
            // reports at the literal, before EXPR-5 fits the tuple.
            (is_two_types(report)
                || report.rule == Some("TYPE-14")
                    && report.code == Code::Catalogued(codes::TYPE_MISMATCH))
                && parts.clone().any(within(report))
        });
    }

    /// CTRL-10, TYPE-5: the same for a block, whose names are in scope where
    /// it is read whole. A part whose type `place` writes keeps that place,
    /// and so does an entry of a pack that the block decides.
    fn report_block(
        &mut self,
        node: &SourceUse,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
        from: usize,
    ) {
        let decided = self.packs_decided(node, place, given, false);
        let decided = (given.1.iter())
            .filter(|pack| mentions(place, &[**pack]))
            .all(|pack| decided.contains(pack));
        let own = self.own_parts_of(node, place, given);
        // EXPR-9: entries of two types reject, whatever the pack is.
        self.report_without_context(node, from, |report| {
            own.structs.iter().any(within(report))
                || is_two_types(report) && own.conflicts.iter().any(within(report))
                || !decided && own.entries.iter().any(within(report))
        });
    }

    /// GEN-2b, TYPE-5, EXPR-9: the parts of `node` whose own type is all
    /// there is to judge them by. That reading is taken back.
    fn own_parts_of(
        &mut self,
        node: &SourceUse,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
    ) -> OwnParts {
        let mut own = OwnParts::default();
        if self.may_reread() {
            let mark = self.mark();
            let value = self.read_source(node, Some(&Type::Unknown));
            self.take_back(mark, false);
            self.own_parts(&value, place, given, &mut own);
        }
        own
    }

    /// The same for `value`, read with no type known for its place.
    fn own_parts(
        &self,
        value: &Expr,
        place: &Type,
        given: (&[GenericParameter], &[Location]),
        own: &mut OwnParts,
    ) {
        let (generics, open) = given;
        if matches!(place, Type::Unknown | Type::Hole) || expanded_pack(place, generics).is_some() {
            own.entries.push(value.at);
            return;
        }
        if !mentions(place, open) && whole(place) {
            return;
        }
        match (place, &value.kind) {
            (
                _,
                ExprKind::Block {
                    value: Some(tail), ..
                },
            ) => self.own_parts(tail, place, given, own),
            (
                _,
                ExprKind::If {
                    then, otherwise, ..
                },
            ) => {
                for branch in std::iter::once(then).chain(otherwise) {
                    self.own_parts(branch, place, given, own);
                }
            }
            (Type::Nullable(inner), _) => self.own_parts(value, inner, given, own),
            (Type::Tuple(types), ExprKind::Tuple(entries)) => {
                let Some(places) = entry_places(types, entries.len(), given) else {
                    self.unplaced_parts((types, entries), value.at, given, own);
                    return;
                };
                for (entry, place) in entries.iter().zip(places) {
                    self.own_parts(entry, place, given, own);
                }
            }
            (Type::List { element, .. } | Type::Set(element), ExprKind::Sequence(entries)) => {
                let mut typed = entries.iter().filter(|entry| !gives_null(entry));
                if let Some(first) = typed.next() {
                    own.conflicts.extend(
                        typed
                            .filter(|entry| self.two_types(element, (&first.ty, &entry.ty), given))
                            .map(|entry| entry.at),
                    );
                }
                for entry in entries {
                    self.own_parts(entry, element, given, own);
                }
            }
            (Type::Dict { key, value }, ExprKind::Pairs(entries)) => {
                for (k, v) in entries {
                    self.own_parts(k, key, given, own);
                    self.own_parts(v, value, given, own);
                }
            }
            (Type::Dict { key, value }, ExprKind::Sequence(entries)) => {
                for entry in entries {
                    if let ExprKind::Tuple(pair) = &entry.kind
                        && let [k, v] = pair.as_slice()
                    {
                        self.own_parts(k, key, given, own);
                        self.own_parts(v, value, given, own);
                    }
                }
            }
            (Type::Result { value, error }, ExprKind::Tagged { success, payload }) => {
                let side = if *success { value } else { error };
                self.own_parts(payload, side, given, own);
            }
            (Type::Named { .. }, _) => own.structs.push(value.at),
            _ => {}
        }
    }

    /// GEN-30, TYPE-14: the entries of a tuple that spreads two packs. Those
    /// before the first spread and after the last keep the types written
    /// there; the range between has no known place.
    fn unplaced_parts(
        &self,
        (types, entries): (&[Type], &[Expr]),
        at: Location,
        given: (&[GenericParameter], &[Location]),
        own: &mut OwnParts,
    ) {
        let Some((before, after)) = written_sides(types, entries.len(), given.0) else {
            own.unplaced.push(at);
            return;
        };
        let tail = entries.len() - after;
        let written = (types[..before].iter().zip(&entries[..before]))
            .chain(types[types.len() - after..].iter().zip(&entries[tail..]));
        for (place, entry) in written {
            self.own_parts(entry, place, given, own);
        }
        own.unplaced
            .extend(entries[before..tail].iter().map(|entry| entry.at));
    }

    /// EXPR-9: whether two entries of a list of `element` differ where that
    /// names an open pack. A type that `element` writes is the place of both.
    fn two_types(
        &self,
        element: &Type,
        (first, later): (&Type, &Type),
        given: (&[GenericParameter], &[Location]),
    ) -> bool {
        let (generics, open) = given;
        if !mentions(element, open) {
            return false;
        }
        match (element, first, later) {
            (Type::Nullable(element), _, _) => {
                let bare = |ty| not_null(Some(ty)).unwrap_or(ty);
                self.two_types(element, (bare(first), bare(later)), given)
            }
            (Type::Tuple(types), Type::Tuple(first), Type::Tuple(later))
                if expanded_pack(element, generics).is_none() =>
            {
                let places = entry_places(types, first.len(), given);
                let pairs = || first.iter().zip(later);
                first.len() != later.len()
                    || match places {
                        Some(places) => (places.iter().zip(pairs()))
                            .any(|(place, pair)| self.two_types(place, pair, given)),
                        // GEN-30: two spreads; the types written around them
                        // are places, and the range between is the packs'
                        // where nothing is written there.
                        None => written_sides(types, first.len(), generics).is_some_and(
                            |(before, after)| {
                                let (last, end) = (types.len() - after, first.len() - after);
                                let written = (types[..before].iter())
                                    .chain(&types[last..])
                                    .zip(pairs().take(before).chain(pairs().skip(end)));
                                let mut spread = pairs().take(end).skip(before);
                                let known = (types[before..last].iter())
                                    .all(|ty| expanded_pack(ty, generics).is_some());
                                written
                                    .into_iter()
                                    .any(|(place, pair)| self.two_types(place, pair, given))
                                    || known
                                        && spread.any(|(first, later)| {
                                            whole(first) && whole(later) && first != later
                                        })
                            },
                        ),
                    }
            }
            (
                Type::List { element, .. },
                Type::List { element: first, .. },
                Type::List { element: later, .. },
            )
            | (Type::Set(element), Type::Set(first), Type::Set(later)) => {
                self.two_types(element, (first, later), given)
            }
            (
                Type::Dict { key, value },
                Type::Dict {
                    key: first_key,
                    value: first_value,
                },
                Type::Dict {
                    key: later_key,
                    value: later_value,
                },
            ) => {
                self.two_types(key, (first_key, later_key), given)
                    || self.two_types(value, (first_value, later_value), given)
            }
            // An entry of the pack is of the first entry's type.
            _ => whole(first) && whole(later) && first != later,
        }
    }

    /// EXPR-9: whether one of the reports since `from` is of that kind.
    pub(super) fn reports_two_types(&self, from: usize) -> bool {
        let reports = &self.results.diagnostics.as_slice()[from..];
        reports.iter().any(is_two_types)
    }

    /// ERR-9: retain selected diagnostics from a read without an expected type.
    pub(super) fn report_without_context(
        &mut self,
        node: &SourceUse,
        from: usize,
        keep: impl Fn(&Diagnostic) -> bool,
    ) {
        self.report_alone(
            node,
            from,
            |typer| {
                typer.read_source(node, None);
            },
            keep,
        );
    }

    /// ERR-9: retain only selected reports from a trial reading of a
    /// source that has no earlier explanation. Roll back all other effects.
    pub(super) fn report_alone(
        &mut self,
        node: &SourceUse,
        from: usize,
        read: impl FnOnce(&mut Self),
        keep: impl Fn(&Diagnostic) -> bool,
    ) {
        if self.explained(node.at(), from) || !self.may_reread() {
            return;
        }
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        read(self);
        let reports = self.results.diagnostics.as_slice()[before..].to_vec();
        self.take_back(mark, false);
        for report in reports.into_iter().filter(keep) {
            self.results.diagnostics.emit(report);
        }
    }

    /// GEN-2b, EXPR-9: true where `node` has a whole type with nothing
    /// expected of it. A list takes that of its first entry with one, which
    /// is then the place of the others.
    fn has_own_type(&mut self, node: &SourceUse) -> bool {
        if !self.may_reread() {
            return false;
        }
        let mark = self.mark();
        let value = self.read_source(node, None);
        self.take_back(mark, false);
        whole(&value.ty)
    }

    /// GEN-10, FN-8: the types the values given to `pack` have on their
    /// own. Each is read with nothing expected of it, and that reading is
    /// taken back.
    fn types_from_values(
        &mut self,
        given: &PartialGiven<'_>,
        pack: &TypePackArgument,
    ) -> PackValues {
        let shared: Vec<_> = given
            .assigned
            .iter()
            .zip(given.values)
            .filter_map(|(entry, value)| {
                let slot = entry.slot?;
                (given.slots[slot].type_pack == Some(pack.parameter)
                    && !matches!(given.patterns[slot], Type::Trace { .. } | Type::Endpoint(_)))
                .then_some((&entry.value, value, given.slots[slot].listed))
            })
            .collect();
        // The count is held to the tuple's width where the pack settles.
        if shared.is_empty() || shared.len() != pack.types.len() {
            return PackValues::Open;
        }
        let mut types = Vec::with_capacity(shared.len());
        let mut unsettled = false;
        for (node, value, listed) in shared {
            if takes_its_type(node) {
                return PackValues::Open;
            }
            let (ty, waits) = if let Some(value) = value {
                self.type_offered(value, listed, given.takes)
            } else {
                if !self.may_reread() {
                    return PackValues::Open;
                }
                let mark = self.mark();
                let value = self.read_source(node, Some(&Type::Unknown));
                let offered = self.type_offered(&value, listed, given.takes);
                self.take_back(mark, false);
                offered
            };
            unsettled |= waits && !whole(&ty);
            types.push(ty);
        }
        if types.iter().all(whole) {
            PackValues::Whole(types)
        } else if unsettled && self.modes.graph() {
            PackValues::Pending
        } else {
            PackValues::Open
        }
    }

    /// GEN-2b, EXPR-9, TYPE-5: reconstruct the type offered to a bare
    /// parameter or an expansion. A provisional place can leave the
    /// aggregate incomplete even after every graph input has settled.
    /// Keep the HIR untouched until the final contextual read.
    pub(super) fn contextual_input_type(&self, value: &Expr) -> Type {
        if whole(&value.ty) {
            return if self.conflicting(value) {
                Type::Unknown
            } else {
                value.ty.clone()
            };
        }
        let part = |entry: &Expr| self.contextual_input_type(entry);
        match &value.kind {
            // CTRL-10: one branch gives a `null` beside it its type.
            ExprKind::If {
                then,
                otherwise: Some(otherwise),
                ..
            } => match (part(then), part(otherwise)) {
                (ty, _) if gives_null(otherwise) => nullable(ty),
                (_, ty) if gives_null(then) => nullable(ty),
                (first, second) if !whole(&first) || !whole(&second) => Type::Unknown,
                (first, second) if self.admits(&second, &first) => second,
                (first, _) => first,
            },
            ExprKind::Block {
                value: Some(tail), ..
            } => part(tail),
            ExprKind::Tuple(entries) => Type::Tuple(entries.iter().map(part).collect()),
            ExprKind::Construct {
                arguments, pending, ..
            } => self
                .infer_fields_with(
                    value.ty.clone(),
                    (arguments, &pending.contextual),
                    |field| {
                        Some(if offers_input(field) {
                            part(field)
                        } else {
                            Type::Unknown
                        })
                    },
                )
                .unwrap_or_else(|| value.ty.clone()),
            ExprKind::Sequence(entries) => {
                let element = Box::new(self.contextual_element(entries.iter(), true));
                match &value.ty {
                    Type::Set(_) => Type::Set(element),
                    Type::List { size, .. } => Type::List {
                        element,
                        size: size.clone(),
                    },
                    _ => Type::Unknown,
                }
            }
            ExprKind::Pairs(entries) => Type::Dict {
                key: Box::new(self.contextual_element(entries.iter().map(|(key, _)| key), false)),
                value: Box::new(
                    self.contextual_element(entries.iter().map(|(_, value)| value), false),
                ),
            },
            _ => value.ty.clone(),
        }
    }

    /// EXPR-9: whether a list or a set written out holds entries of two
    /// types. It took the first one's as it settled, and has none to offer.
    fn conflicting(&self, value: &Expr) -> bool {
        match (&value.kind, &value.ty) {
            (
                ExprKind::Block {
                    value: Some(tail), ..
                },
                _,
            ) => self.conflicting(tail),
            (ExprKind::Tuple(entries), _) => entries.iter().any(|entry| self.conflicting(entry)),
            (ExprKind::Sequence(entries), Type::List { element, .. } | Type::Set(element)) => {
                entries.iter().any(|entry| {
                    let widens = is_integer_literal(entry) && accepts_float(element);
                    !widens && whole(&entry.ty) && !self.admits(element, &entry.ty)
                        || self.conflicting(entry)
                })
            }
            _ => false,
        }
    }

    /// EXPR-9: only whole entries decide a collection's element type. Those of
    /// a list or a set, of `one_type`, decide none where they are of two; a
    /// dictionary's first value does, and is the place of the others.
    fn contextual_element<'e>(
        &self,
        entries: impl Iterator<Item = &'e Expr>,
        one_type: bool,
    ) -> Type {
        let mut known = Vec::new();
        let mut nullable = false;
        for entry in entries {
            let tail = super::lifting::block_tail(entry);
            if matches!(tail.kind, ExprKind::Literal(Value::Null)) {
                nullable = true;
            } else {
                let ty = self.contextual_input_type(tail);
                if whole(&ty) {
                    known.push((ty, is_integer_literal(tail)));
                }
            }
        }
        let types: Vec<_> = known.iter().map(|(ty, _)| ty).collect();
        super::lifting::settled_element(&types, nullable)
            .filter(|element| {
                !one_type
                    || known.iter().all(|(ty, literal)| {
                        self.admits(element, ty) || *literal && accepts_float(element)
                    })
            })
            .unwrap_or(Type::Unknown)
    }

    /// The type a value says a parameter is, and whether it can change.
    fn type_offered(&self, value: &Expr, listed: bool, takes: Takes) -> (Type, bool) {
        (
            self.inferred_from(listed, value, takes).clone(),
            self.category(value) == ValueCategory::Unsettled,
        )
    }

    /// GEN-2b, GEN-8: a call with no pending input needs its place
    /// to decide its open result. It cannot itself supply that place.
    pub(super) fn call_needs_result(&self, entry: &Expr) -> bool {
        let ExprKind::Call { arguments, .. } = &entry.kind else {
            return false;
        };
        !whole(&entry.ty)
            && super::lifting::pending_function_inference(&entry.kind)
            && !arguments
                .iter()
                .any(|argument| waiting_for_input(self, &argument.value))
    }
}

/// GEN-7: graph traversal is preorder. Wait for a pending aggregate
/// update as well as the graph leaves that supply that update.
pub(super) fn waiting_for_input(typer: &Typer<'_>, value: &Expr) -> bool {
    waiting(typer, value, (true, false))
}

/// GEN-5, GEN-7: the same for an operator's argument that its candidate will
/// read again. An operator's call that nothing but its place can settle, the
/// `make()` of `Box(value: (chosen, make()))`, waits for that candidate and not
/// for the graph.
pub(super) fn waiting_beside_place(typer: &Typer<'_>, value: &Expr) -> bool {
    waiting(typer, value, (true, true))
}

/// GEN-7: the same for the graph leaves alone.
pub(super) fn waiting_for_part(typer: &Typer<'_>, value: &Expr) -> bool {
    waiting(typer, value, (false, false))
}

fn waiting(typer: &Typer<'_>, value: &Expr, (aggregates, read_again): (bool, bool)) -> bool {
    let mut waiting = false;
    walk_settling(value, &mut |part| {
        if waiting || whole(&part.ty) {
            return;
        }
        waiting = match &part.kind {
            ExprKind::Tuple(_)
            | ExprKind::Sequence(_)
            | ExprKind::Pairs(_)
            | ExprKind::Block { .. } => aggregates && contextual_type_is_pending(typer, part),
            ExprKind::Construct {
                arguments,
                infer_types: true,
                pending,
                ..
            } => typer
                .infer_settled_fields(part.ty.clone(), (arguments, &pending.contextual))
                .is_some_and(|ty| fill_type(&mut part.ty.clone(), ty)),
            // CTRL-10: an `if` takes its type from its branches, and a
            // branch with no type of its own gives it none.
            ExprKind::If {
                then,
                otherwise,
                inference,
                ..
            } => match (inference, otherwise) {
                (IfInference::Then, _) | (_, None) => whole(&then.ty),
                (IfInference::Otherwise, Some(otherwise)) => whole(&otherwise.ty),
                (IfInference::Both, Some(otherwise)) => whole(&then.ty) && whole(&otherwise.ty),
                // Its place alone gives it a type.
                (IfInference::None, Some(_)) => false,
            },
            ExprKind::Literal(Value::Null)
            | ExprKind::Unread
            | ExprKind::StaticCallable(_)
            | ExprKind::Construct { .. }
            | ExprKind::Tagged { .. } => false,
            // GEN-2: a call with an argument that has no type of its own, kept
            // for no other to give it one, takes it from its place alone.
            ExprKind::Call {
                callee: crate::hir::Callee::Function { contextual, .. },
                arguments,
                ..
            } if contextual.is_empty() => {
                arguments.iter().all(|argument| whole(&argument.value.ty))
            }
            ExprKind::Call {
                callee: Callee::Unread,
                ..
            } if read_again && part.ty.is_untold() => false,
            _ => true,
        };
    });
    waiting
}

/// GEN-2b, GEN-7, EXPR-9: a contextual aggregate retains the type
/// of its original place even after its children settle. Follow the
/// declared shape to the children that can give independent evidence.
/// Keep tuple expansions together so a sibling can determine a split.
pub(super) fn contextual_inputs<'a>(
    program: &Program,
    generics: &[GenericParameter],
    pattern: &Type,
    value: &'a Expr,
    inputs: &mut Vec<(Type, &'a Expr)>,
) {
    let mut visit = |ty: &Type, child: &'a Expr| {
        contextual_inputs(program, generics, ty, child, inputs);
    };
    match (pattern, &value.kind) {
        (_, ExprKind::Literal(Value::Null) | ExprKind::Unread | ExprKind::StaticCallable(_)) => {}
        (
            _,
            ExprKind::Block {
                value: Some(tail), ..
            },
        ) => visit(pattern, tail),
        (Type::Nullable(inner), _) if !matches!(value.ty, Type::Nullable(_)) => visit(inner, value),
        // CTRL-10: an `if` that is not whole says what it can by its branches.
        (
            _,
            ExprKind::If {
                then,
                otherwise: Some(otherwise),
                ..
            },
        ) if !whole(&value.ty) => {
            visit(pattern, then);
            visit(pattern, otherwise);
        }
        (Type::Tuple(types), ExprKind::Tuple(entries))
            if types.len() == entries.len()
                && !types.iter().any(|ty| expanded_pack(ty, generics).is_some()) =>
        {
            for (ty, entry) in types.iter().zip(entries) {
                visit(ty, entry);
            }
        }
        (Type::List { element, .. } | Type::Set(element), ExprKind::Sequence(entries)) => {
            for entry in entries {
                visit(element, entry);
            }
        }
        (
            Type::Dict {
                key,
                value: element,
            },
            ExprKind::Sequence(_) | ExprKind::Pairs(_),
        ) => {
            for (k, v) in crate::hir::dictionary_entries(value) {
                visit(key, k);
                visit(element, v);
            }
        }
        (Type::Result { value, error }, ExprKind::Tagged { success, payload }) => {
            visit(if *success { value } else { error }, payload);
        }
        (
            Type::Named {
                module,
                declaration,
                widths,
                arguments,
                ..
            },
            ExprKind::Construct {
                module: m,
                declaration: d,
                arguments: fields,
                ..
            },
        ) if (module, declaration) == (m, d)
            && let Detail::Struct(read) = &program.modules[*module].details[*declaration]
            && let Some(types) =
                program.specialized_members(read, arguments, widths.as_deref()) =>
        {
            for field in fields {
                if let Some(ty) = field.parameter.and_then(|slot| types.get(slot)) {
                    visit(ty, &field.value);
                }
            }
        }
        _ if offers_input(value) => inputs.push((pattern.clone(), value)),
        _ => {}
    }
}

/// GEN-10: whether an equation has any evidence, settled or pending.
/// Its source must not disappear when just one child settles.
pub(super) fn offers_input(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Literal(Value::Null) | ExprKind::Unread | ExprKind::StaticCallable(_) => false,
        ExprKind::Block {
            value: Some(tail), ..
        } => offers_input(tail),
        ExprKind::Tuple(entries) => entries.is_empty() || entries.iter().any(offers_input),
        ExprKind::Sequence(entries) => entries.iter().any(offers_input),
        ExprKind::Pairs(entries) => entries
            .iter()
            .any(|(k, v)| offers_input(k) || offers_input(v)),
        ExprKind::Construct { arguments, .. } => {
            whole(&value.ty) || arguments.iter().any(|field| offers_input(&field.value))
        }
        ExprKind::Tagged { payload, .. } => offers_input(payload),
        _ => true,
    }
}

/// True when a branch of `value` is a written `null` (CTRL-10, CTRL-13).
fn gives_null(value: &Expr) -> bool {
    match value.kind.branch_values() {
        Some(values) => values.into_iter().any(gives_null),
        None => matches!(value.kind, ExprKind::Literal(Value::Null)),
    }
}

/// GEN-29a (proposed): whether the types a call writes for a pack expand a
/// type pack of `enclosing`, the declaration the call is written in.
pub(super) fn forwards_caller_pack(
    types: &[Type],
    enclosing: &[crate::types::GenericParameter],
) -> bool {
    types.iter().any(|ty| {
        matches!(ty, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }
            if enclosing.iter().any(|generic| {
            generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Scalar;
    use std::cell::Cell;

    thread_local! {
        /// Sibling types read while looking for the place of a null.
        pub(super) static SIBLING_VISITS: Cell<usize> = const { Cell::new(0) };
    }

    /// EXPR-9, GEN-2b (#5810): 1,000 typed tuples beside 1,000 that need
    /// context read no sibling type without a null. A null reads each once.
    #[test]
    fn a_list_of_tuples_reads_its_siblings_only_for_a_null() {
        const PAIRS: usize = 1000;
        let visits = |last: &str| {
            let typed = "(1, [1]), ".repeat(PAIRS);
            let open = "(1, []), ".repeat(PAIRS - 1);
            let body = format!(
                "operator predicate<T>(input: T) -> bool\n\
                 impl const fn predicate<T>(input: T) -> bool => true\n\
                 impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
                 const fn f<...Ps>(a: list<tuple<...Ps>>) -> bool => true\n\
                 fn wrapper<T>(const input: T) -> bool {{\n\
                     let chosen = if predicate(input) {{ 1 }}\n\
                     return f([{typed}{open}{last}])\n\
                 }}\n\
                 fn run_it() -> bool => wrapper(1)\n"
            );
            crate::tests::analyse_with_core(
                &body,
                || SIBLING_VISITS.set(0),
                || SIBLING_VISITS.get(),
            )
        };
        for last in ["(1, [])", "(chosen, [])"] {
            let (diagnostics, count) = visits(last);
            assert!(diagnostics.is_empty(), "{last}: {diagnostics:?}");
            assert_eq!(count, 0, "{last}");
        }
        // The null is found, in each of the few readings of the call.
        let (diagnostics, count) = visits("(chosen, null)");
        assert!(!diagnostics.is_empty());
        assert!((PAIRS..=10 * PAIRS).contains(&count), "{count} visits");
    }

    /// EXPR-9, TYPE-14 (#5810): many nulls at one position read the siblings
    /// once, also where only the last sibling admits a null.
    #[test]
    fn nulls_at_one_position_share_the_reading_of_the_siblings() {
        let integer = Type::Scalar(Scalar::I64);
        let pair = |second: Type| Type::Tuple(vec![integer.clone(), second]);
        let mut types = vec![pair(integer.clone()); 999];
        types.push(pair(Type::Nullable(Box::new(integer.clone()))));
        let mut siblings = TypedSiblings::new(types.iter().collect());
        SIBLING_VISITS.set(0);
        for _ in 0..1000 {
            assert!(!siblings.lack_place(&[(1, 2)]));
        }
        assert_eq!(SIBLING_VISITS.get(), 1000);
        assert!(siblings.lack_place(&[(0, 2)]));
        // No sibling has a third part, or a tuple at the first.
        assert!(!siblings.lack_place(&[(2, 3)]));
        assert!(!siblings.lack_place(&[(0, 2), (0, 2)]));
    }

    fn name(text: &str) -> PackKey {
        PackKey::Name(text.to_string())
    }

    /// FN-8b (#5320): `tail` has the entry that `a` leaves, in each lookup.
    #[test]
    fn a_name_before_a_known_prefix_takes_the_unnamed_tail() {
        let (a, tail, second) = (name("a"), name("tail"), PackKey::Position(1));
        let keys = [a.clone(), second.clone()];
        let names = [Some("tail"), Some("a")];
        assert_eq!(entries_by_name(&keys, names.into_iter()), [1, 0]);
        let bound = [Some(&tail), Some(&a)];
        assert_eq!(entries_by_key(&keys, &bound), [1, 0]);
        let bound = [Some(&second), Some(&a)];
        assert_eq!(entries_by_key(&keys, &bound), [1, 0]);

        let (float, integer) = (Type::Scalar(Scalar::F64), Type::Scalar(Scalar::I64));
        let types = [float.clone(), integer.clone()];
        let mut pack = TypePackArgument::keyed(0, keys.into_iter().zip(types).collect());
        let file = hgl_source::SourceMap::new().add("m.hgl", "").unwrap();
        pack.forwarded_from = Some(Location::new(file, hgl_source::Span::new(0, 0)));
        assert_eq!(
            fixed_inputs(&[pack], 0, &names),
            [Some(&integer), Some(&float)]
        );
    }

    /// FN-8, GEN-17 (#5549): names that are all the call's own keep the order
    /// written, until the specification says how they bind (#5669).
    #[test]
    fn names_that_no_key_has_keep_the_order_written() {
        let keys = [name("a"), name("b")];
        let entries = |names: [Option<&str>; 2]| entries_by_name(&keys, names.into_iter());
        assert_eq!(entries([Some("size"), Some("side")]), [0, 1]);
        assert_eq!(entries([Some("b"), Some("a")]), [1, 0]);
    }

    /// FN-8 (#5320): positions may count the unnamed entries alone. Arguments
    /// that are all given by position keep the order written.
    #[test]
    fn a_position_is_a_key_only_where_every_argument_has_one() {
        let (a, first, second) = (name("a"), PackKey::Position(0), PackKey::Position(1));
        let keys = [a.clone(), first.clone()];
        let bound = [Some(&first), Some(&a)];
        assert_eq!(entries_by_key(&keys, &bound), [1, 0]);
        let bound = [Some(&first), Some(&second)];
        assert_eq!(entries_by_key(&keys, &bound), [0, 1]);
    }
}
