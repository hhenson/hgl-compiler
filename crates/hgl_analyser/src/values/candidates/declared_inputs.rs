//! Whether a candidate of an ordinary operator takes each parameter as the
//! type its operator gives it (GEN-6b). Part of [`super`]; the signature pass
//! asks before bodies are typed. `success` binds the operator's generic
//! parameters, and this compares the inputs with what they make of them.

use std::cell::{Cell, RefCell};

use super::success::{Input, pack_widths};
use super::*;
use crate::declared::{mentions, result_types_differ, same_type};
use crate::values::unification::{TupleSplit, tuple_split};

/// The generic parameters of a candidate, as its comparison with its operator
/// reads them.
pub(in crate::values) struct InputScope<'a> {
    /// Those that are a type or a value of their own, and no other.
    pub(in crate::values) fixed: &'a [Location],
    /// How a type reads under the equalities of the `requires`.
    pub(in crate::values) project: &'a dyn Fn(&Type) -> Type,
}

/// GEN-6b.1: compares each input of a candidate with the type that its operator
/// gives it. Fails with the first that is another type, and the operator's.
/// Otherwise gives each pack that only one split of the inputs' tuples fits
/// (GEN-10), for the result and the operator's `requires`.
pub(in crate::values) fn compared_inputs<'a>(
    public: &Signature,
    candidate: &Signature,
    inputs: &[Input<'a>],
    parameters: &ParameterTypes<'_>,
    scope: &InputScope<'_>,
) -> Result<Vec<hir::TypePackArgument>, Box<(Input<'a>, Type)>> {
    // A pack that no input captures whole: `tuple<...Us, ...Vs>` can be split
    // in more than one place.
    let packs: Vec<_> = public
        .generics
        .iter()
        .enumerate()
        .filter(|(index, generic)| {
            matches!(generic.kind, GenericKind::Pack { .. }) && !parameters.captures(*index)
        })
        .map(|(_, generic)| generic.at)
        .collect();
    let comparison = Comparison {
        fixed: scope.fixed,
        packs: &packs,
        widths: packs.iter().map(|at| pack_widths(public, *at)).collect(),
        trials: width_trials(own_widths(candidate), &own_widths(public)),
        trial: Cell::new(0),
        known: parameters
            .known_packs()
            .into_iter()
            .map(|pack| {
                let at = public.generics[pack.parameter].at;
                (at, pack_widths(public, at), pack)
            })
            .collect(),
        seen: RefCell::default(),
        sequences: RefCell::default(),
        nested: Cell::new(false),
    };
    let mismatch = inputs.iter().find_map(|input| {
        // A type pack is a sequence, of which the candidate's own pack can be
        // any part (GEN-10).
        if input.type_pack {
            return None;
        }
        let expected = parameters.operator_input(public, candidate, input, scope.fixed);
        // GEN-17b.5: a member that the operator's pack has not is no type, so
        // not even an `any` takes it.
        let missing = expected.any_part(
            &|part| {
                matches!(part, Type::PackMember { pack, sequence: None, .. }
                    if public.generics.iter().any(|generic| generic.at == *pack))
            },
            &|_| false,
        );
        let boxed = matches!(input.given.ty, Type::Scalar(Scalar::Any));
        if !boxed {
            comparison.sees(input.parameter.ty);
        }
        let projected = (scope.project)(&expected);
        let given = (scope.project)(input.given.ty);
        let takes = |ty: &Type| comparison.takes(&projected, ty);
        // GEN-13b: each type that the `requires` states for a value is its type,
        // so the operator's has to be all of them, and they have to be one. Of
        // two that are not, the one that is not the operator's is named.
        let other = if takes(&given) {
            input.given.also.iter().find_map(|ty| {
                let also = (scope.project)(ty);
                if !takes(&also) {
                    return Some(ty);
                }
                let named = if comparison.known_same(&projected, &also) {
                    input.given.ty
                } else {
                    ty
                };
                (!comparison.known_same(&given, &also)).then_some(named)
            })
        } else {
            Some(input.given.ty)
        };
        let fits = !missing && other.is_none() && (boxed || comparison.admits());
        (!fits).then(|| {
            let mut input = *input;
            input.given.ty = other.unwrap_or(input.given.ty);
            (input, expected)
        })
    });
    if let Some(mismatch) = mismatch {
        return Err(Box::new(mismatch));
    }
    let mut found = vec![None; public.generics.len()];
    for (at, types) in comparison.settled() {
        let index = public.generics.iter().position(|generic| generic.at == at);
        // What a callback writes of a pack is read from the callback.
        if let Some(index) = index.filter(|_| !parameters.reflects(public, at)) {
            found[index] = Some(Argument::Type(Type::Tuple(types)));
        }
    }
    Ok(crate::values::unification::tuple_pack_bindings(
        &public.generics,
        &mut found,
        &candidate.generics,
    ))
}

/// GEN-10c: a number of types, as the fewest and the most.
type Width = (u64, Option<u64>);

/// The width of two sequences, one after the other.
fn wider(one: Width, other: Width) -> Width {
    (
        one.0.saturating_add(other.0),
        one.1
            .zip(other.1)
            .map(|(one, other)| one.saturating_add(other)),
    )
}

/// Whether some number of types is within both.
fn meet(one: Width, other: Width) -> bool {
    one.1.is_none_or(|most| other.0 <= most) && other.1.is_none_or(|most| one.0 <= most)
}

/// The type packs of a declaration, with the widths that it admits for each.
fn own_widths(signature: &Signature) -> Vec<(Location, Width)> {
    signature
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| (generic.at, pack_widths(signature, generic.at)))
        .collect()
}

/// The most choices of widths that are compared one by one (GEN-13).
const WIDTH_TRIALS: u64 = 1 << 10;

/// GEN-10c: the choices of one width for each of the candidate's own packs. A
/// pack has the same width wherever it stands. All widths above the operator's
/// greatest bound meet the same bounds, so one of them stands for the rest.
/// With too many choices, each pack keeps its range at each place.
fn width_trials(
    own: Vec<(Location, Width)>,
    public: &[(Location, Width)],
) -> Vec<Vec<(Location, Width)>> {
    if public.iter().all(|(_, width)| *width == (0, None)) {
        return vec![own];
    }
    let bounds = public
        .iter()
        .map(|(_, (low, high))| high.unwrap_or(*low).max(*low));
    let most = bounds.max().unwrap_or(0).saturating_add(1);
    let ranges: Vec<_> = own
        .iter()
        .map(|(at, (low, high))| (*at, *low, high.unwrap_or(most).min(most).max(*low)))
        .collect();
    let choices = ranges
        .iter()
        .map(|(_, low, high)| (high - low).saturating_add(1))
        .fold(1, u64::saturating_mul);
    if choices > WIDTH_TRIALS {
        return vec![own];
    }
    let mut trials = vec![Vec::new()];
    for (at, low, high) in ranges {
        let mut next = Vec::new();
        for trial in &trials {
            for width in low..=high {
                let mut trial = trial.clone();
                trial.push((at, (width, Some(width))));
                next.push(trial);
            }
        }
        trials = next;
    }
    trials
}

/// Compares the type an operator gives with the one a candidate writes.
struct Comparison<'a> {
    /// See [`InputScope::fixed`].
    fixed: &'a [Location],
    /// The operator's type packs whose sequence is not known.
    packs: &'a [Location],
    /// The widths that the operator admits for each of them (GEN-10c).
    widths: Vec<Width>,
    /// See [`width_trials`].
    trials: Vec<Vec<(Location, Width)>>,
    /// The one of them that is compared.
    trial: Cell<usize>,
    /// The operator's packs that the inputs bind, with the widths that it
    /// admits for each.
    known: Vec<(Location, Width, hir::TypePackArgument)>,
    /// Those of them that the inputs so far mention, by their places.
    seen: RefCell<Vec<usize>>,
    /// What the inputs so far give the sequences that hold such a pack: the
    /// entries of the operator's and of the candidate's. One binding of the
    /// packs has to fit them all (GEN-6b.1).
    sequences: RefCell<Vec<(Vec<Argument>, Vec<Argument>)>>,
    /// Whether an entry of such a sequence is compared, whose place is still
    /// open. A sequence in it is compared alone.
    nested: Cell<bool>,
}

impl Comparison<'_> {
    /// GEN-6b.4: a parameter declared nullable may be taken as required, and
    /// one of another type as `any`. No other type is the operator's: an
    /// `any?` is not, unless the operator gives one.
    fn takes(&self, expected: &Type, given: &Type) -> bool {
        match (expected, given) {
            (_, Type::Scalar(Scalar::Any)) => true,
            (Type::Nullable(inner), given) if !matches!(given, Type::Nullable(_)) => {
                self.fits(inner, given) || self.fits(expected, given)
            }
            _ => self.fits(expected, given),
        }
    }

    /// Whether two types are one with those of the inputs before.
    fn fits(&self, expected: &Type, given: &Type) -> bool {
        let before = self.sequences.borrow().len();
        let fits = self.same(expected, given)
            && (self.sequences.borrow().len() == before || self.admits());
        if !fits {
            self.sequences.borrow_mut().truncate(before);
        }
        fits
    }

    /// Whether two types are one, as far as both are known.
    fn same(&self, expected: &Type, given: &Type) -> bool {
        match (expected, given) {
            (Type::Function(expected), Type::Function(given)) => {
                return self.same_function(expected, given);
            }
            // GEN-17: one member of one pack, however its key is written.
            (
                Type::PackMember { pack, key, .. },
                Type::PackMember {
                    pack: other,
                    key: other_key,
                    ..
                },
            ) => return pack == other && key.value.same(&other_key.value) != Some(false),
            _ if !mentions(expected, self.packs) => return self.known_same(expected, given),
            _ => {}
        }
        // Only the sequence of an unresolved pack is open. Whatever holds it
        // is compared as any other type is.
        match (expected, given) {
            (Type::Tuple(expected), Type::Tuple(given)) => {
                let entries = |types: &[Type]| types.iter().cloned().map(Argument::Type).collect();
                self.same_sequence(entries(expected), entries(given))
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
                    arguments: others,
                    ..
                },
            ) => {
                (module, declaration) == (other_module, other_declaration)
                    && self.same_sequence(arguments.clone(), others.clone())
            }
            (
                Type::List { element, size },
                Type::List {
                    element: other,
                    size: other_size,
                },
            ) => self.same(element, other) && self.same_extent(size.as_ref(), other_size.as_ref()),
            (Type::Nullable(a), Type::Nullable(b))
            | (Type::Set(a), Type::Set(b))
            | (Type::Atomic(a), Type::Atomic(b))
            | (Type::Delta(a), Type::Delta(b))
            | (Type::Endpoint(a), Type::Endpoint(b)) => self.same(a, b),
            (
                Type::Dict { key, value },
                Type::Dict {
                    key: other_key,
                    value: other,
                },
            ) => self.same(key, other_key) && self.same(value, other),
            (
                Type::Result { value, error },
                Type::Result {
                    value: other,
                    error: other_error,
                },
            ) => self.same(value, other) && self.same(error, other_error),
            _ => self.known_same(expected, given),
        }
    }

    /// `same_type` compares list extents (TYPE-10), and the other tells a
    /// parameter in `fixed` from every other type.
    fn known_same(&self, expected: &Type, given: &Type) -> bool {
        same_type(expected, given) != Some(false)
            && !result_types_differ(expected, given, self.fixed)
    }

    /// TYPE-10: the extents of two lists, whose elements are compared apart.
    fn same_extent(&self, expected: Option<&Constant>, given: Option<&Constant>) -> bool {
        self.known_same(
            &Type::list(Type::Unknown, expected.cloned()),
            &Type::list(Type::Unknown, given.cloned()),
        )
    }

    /// The unresolved pack whose sequence `entry` stands for.
    fn unresolved(&self, entry: &Argument) -> Option<usize> {
        let Argument::Type(Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }) = entry
        else {
            return None;
        };
        self.packs.iter().position(|pack| pack == at)
    }

    /// Whether `given` is the entry at `place`, or can be one that the pack
    /// there gives. An expansion of the candidate's own pack is compared by
    /// its pattern (GEN-31).
    fn same_entry(&self, place: &Argument, given: &Argument) -> bool {
        let open = self.unresolved(place).is_some();
        match (place, given) {
            (Argument::Type(place), Argument::Type(given)) if open => match (place, given) {
                (Type::Expansion { pattern, .. }, Type::Expansion { pattern: one, .. }) => {
                    self.same(pattern, one)
                }
                (Type::Expansion { pattern, .. }, one) => self.same(pattern, one),
                _ => true,
            },
            (Argument::Type(place), Argument::Type(given)) => self.same(place, given),
            (Argument::Constant(place), Argument::Constant(given)) => {
                place.value.same(&given.value) != Some(false)
            }
            _ => place == given,
        }
    }

    /// Two entries that the candidate gives one pack of the operator at `place`.
    /// `None` for a place that writes a pattern for its pack.
    fn same_repeat(&self, place: &Argument, one: &Argument, other: &Argument) -> Option<bool> {
        if !matches!(place, Argument::Type(Type::Parameter { .. })) {
            return None;
        }
        Some(match (one, other) {
            (Argument::Type(one), Argument::Type(other)) => self.known_same(one, other),
            _ => self.same_entry(one, other),
        })
    }

    /// The entries of two tuples, or the arguments of two applications. Those
    /// that hold an unresolved pack are compared with what the other inputs
    /// give it: see [`Comparison::fits`].
    fn same_sequence(&self, expected: Vec<Argument>, given: Vec<Argument>) -> bool {
        if !expected
            .iter()
            .any(|place| self.unresolved(place).is_some())
        {
            return expected.len() == given.len()
                && expected
                    .iter()
                    .zip(&given)
                    .all(|(place, one)| self.same_entry(place, one));
        }
        if self.nested.get() {
            return self.split(&[(expected, given)]);
        }
        self.sequences.borrow_mut().push((expected, given));
        true
    }

    /// Notes the packs that `ty` mentions, of those that the inputs bind.
    fn sees(&self, ty: &Type) {
        let mut seen = self.seen.borrow_mut();
        for (index, (at, ..)) in self.known.iter().enumerate() {
            let named = matches!(ty, Type::Function(function)
                if function.named_pack.as_ref().is_some_and(|pack| pack.at == *at));
            if (named || mentions(ty, &[*at])) && !seen.contains(&index) {
                seen.push(index);
            }
        }
    }

    /// GEN-6b.1, GEN-10c: whether the inputs so far fit together, with one
    /// width for each of the candidate's own packs.
    fn admits(&self) -> bool {
        (0..self.trials.len()).any(|trial| self.holds(trial))
    }

    /// Whether they fit with the widths of `trial`, which it leaves chosen.
    fn holds(&self, trial: usize) -> bool {
        self.trial.set(trial);
        let sequences = self.sequences.borrow();
        self.seen.borrow().iter().all(|index| {
            let (_, bounds, pack) = &self.known[*index];
            let own = pack.types.iter().map(|ty| self.width(ty));
            // A tuple holds the marker of the candidate's pack among its types.
            let rest = pack
                .forwarded_from
                .filter(|_| pack.tuple_sources.is_empty())
                .and_then(|source| self.own_width(source));
            meet(own.chain(rest).fold((0, Some(0)), wider), *bounds)
        }) && (sequences.is_empty() || self.split(&sequences))
    }

    /// The widths of the candidate's own pack at `at`.
    fn own_width(&self, at: Location) -> Option<Width> {
        self.trials[self.trial.get()]
            .iter()
            .find_map(|(own, width)| (*own == at).then_some(*width))
    }

    /// GEN-10: how many types `ty` stands for in a sequence of the candidate:
    /// one, or as many as its own pack there has.
    fn width(&self, ty: &Type) -> Width {
        match ty {
            Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } => self.own_width(*at),
            _ => None,
        }
        .unwrap_or((1, Some(1)))
    }

    /// GEN-10: whether one sequence for each unresolved pack makes the first of
    /// each pair the second. See [`Places::split`].
    fn split(&self, pairs: &[(Vec<Argument>, Vec<Argument>)]) -> bool {
        self.joined(pairs, |places, expected, given| {
            let mut found = vec![None; self.packs.len()];
            // A search that ended early has not compared the repeated packs. The
            // rest of the split is still decided.
            places
                .split(expected, given, &mut found, &mut |_| true)
                .unwrap_or_else(|| places.reaches(expected, given))
        })
    }

    /// GEN-6b.5, GEN-6d, GEN-10: the unresolved packs for which all splits of
    /// the sequences so far have one sequence.
    fn settled(&self) -> Vec<(Location, Vec<Type>)> {
        let sequences = self.sequences.borrow();
        // A pack that a condition of the candidate limits can hold what a place
        // of the operator takes, so where it is split is not known.
        let limited = sequences.iter().flat_map(|(_, given)| given).any(|entry| {
            matches!(entry, Argument::Type(Type::Parameter { at, .. } | Type::Expansion { pack: at, .. })
                if self.own_width(*at).is_some() && !self.fixed.contains(at))
        });
        if sequences.is_empty() || limited {
            return Vec::new();
        }
        let types = |entries: &[Entry<'_>]| {
            entries
                .iter()
                .map(|entry| match entry {
                    Entry::Of(Argument::Type(ty)) => Some(ty.clone()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
        };
        let mut common: Option<Vec<(Location, Vec<Type>)>> = None;
        for trial in 0..self.trials.len() {
            if !self.holds(trial) {
                continue;
            }
            let found: Vec<_> = self.joined(&sequences, |places, expected, given| {
                // A pattern's entries are not the types of its pack.
                let plain = |place: &Entry<'_>| {
                    matches!(place, Entry::Of(Argument::Type(Type::Parameter { .. })))
                };
                places
                    .settled(expected, given, &plain)
                    .into_iter()
                    .filter_map(|(index, entries)| Some((self.packs[index], types(entries)?)))
                    .collect()
            });
            let packs = match common {
                None => found,
                Some(mut packs) => {
                    packs.retain(|pack| found.contains(pack));
                    packs
                }
            };
            if packs.is_empty() {
                return packs;
            }
            common = Some(packs);
        }
        common.unwrap_or_default()
    }

    /// Reads the pairs as one sequence, in which an end stands after each.
    fn joined<R>(
        &self,
        pairs: &[(Vec<Argument>, Vec<Argument>)],
        read: impl for<'e> FnOnce(&Places<'_, Entry<'e>>, &[Entry<'e>], &[Entry<'e>]) -> R,
    ) -> R {
        let mut expected = Vec::new();
        let mut given = Vec::new();
        for (index, (places, entries)) in pairs.iter().enumerate() {
            expected.extend(places.iter().map(Entry::Of).chain([Entry::End(index)]));
            given.extend(entries.iter().map(Entry::Of).chain([Entry::End(index)]));
        }
        let places = Places {
            pack: &|place: &Entry<'_>| match place {
                Entry::Of(place) => self.unresolved(place),
                Entry::End(_) => None,
            },
            fits: &|place: &Entry<'_>, one: &Entry<'_>| match (place, one) {
                (Entry::Of(place), Entry::Of(one)) => self.same_entry(place, one),
                (Entry::End(place), Entry::End(one)) => place == one,
                _ => false,
            },
            repeats: &|place: &Entry<'_>, one: &Entry<'_>, other: &Entry<'_>| match (
                place, one, other,
            ) {
                (Entry::Of(place), Entry::Of(one), Entry::Of(other)) => {
                    self.same_repeat(place, one, other)
                }
                _ => None,
            },
            size: &|one: &Entry<'_>| match one {
                Entry::Of(Argument::Type(ty)) => self.width(ty),
                _ => (1, Some(1)),
            },
            widths: &self.widths,
            left: Cell::new(COMPARISONS / self.trials.len()),
        };
        let nested = self.nested.replace(true);
        let answer = read(&places, &expected, &given);
        self.nested.set(nested);
        answer
    }

    /// FN-17: the inputs and the result of a function type. Its `const` is a
    /// modifier, which GEN-6c compares.
    fn same_function(&self, expected: &FunctionType, given: &FunctionType) -> bool {
        let (wanted, written) = (
            expected.ordinary_parameters().count(),
            given.ordinary_parameters().count(),
        );
        // GEN-17: a reflected pack stands for the inputs after the fixed ones.
        // The candidate's own pack is no other one, and has the same place.
        let inputs = match (&expected.named_pack, &given.named_pack) {
            (Some(expected), given) if self.fixed.contains(&expected.at) => {
                wanted == written && given.as_ref().is_some_and(|given| given.at == expected.at)
            }
            (Some(_), _) => wanted <= written,
            (None, given) => wanted == written && given.is_none(),
        };
        inputs
            && expected
                .ordinary_parameters()
                .zip(given.ordinary_parameters())
                .all(|(expected, given)| self.same(expected.ty(), given.ty()))
            && match (&expected.result, &given.result) {
                (Some(expected), Some(given)) => self.same(expected, given),
                // GEN-6d.2: a result parameter that admits none.
                (Some(_), None) => expected.result_admits_none,
                (None, None) => true,
                (None, Some(_)) => false,
            }
    }
}

/// The most steps that a search for the sequence of a repeated pack takes, with
/// all the choices of widths (GEN-13).
const COMPARISONS: usize = 1 << 24;

/// A place of the sequence that [`Comparison::joined`] makes of several.
#[derive(PartialEq)]
enum Entry<'a> {
    Of(&'a Argument),
    /// The end of one of them, by its number. No pack goes past it.
    End(usize),
}

/// What each unresolved pack takes of the candidate's entries, where that is
/// chosen.
type Taken<'t, T> = [Option<&'t [T]>];

/// How the places of a sequence that holds unresolved packs are compared.
struct Places<'f, T> {
    /// The unresolved pack that a place of the operator's stands for.
    pack: &'f dyn Fn(&T) -> Option<usize>,
    /// Whether a place of the operator's, or one entry of its pack, is the
    /// candidate's type.
    fits: &'f dyn Fn(&T, &T) -> bool,
    /// Whether two entries that the candidate gives one pack are the same.
    /// `None` for a place that writes a pattern for its pack.
    repeats: &'f dyn Fn(&T, &T, &T) -> Option<bool>,
    /// How many types an entry of the candidate's stands for.
    size: &'f dyn Fn(&T) -> Width,
    /// The widths that each unresolved pack can have.
    widths: &'f [Width],
    /// The steps left to take.
    left: Cell<usize>,
}

impl<T> Places<'_, T> {
    /// Where the part of `given` can end that `place` takes from `start` on. A
    /// fixed place takes one entry that fits it, and a pack any number of them
    /// that its widths admit (GEN-10c).
    fn ends(&self, place: &T, given: &[T], fits: &[bool], start: usize) -> Vec<usize> {
        let Some(index) = (self.pack)(place) else {
            let one = fits.get(start).is_some_and(|fits| *fits);
            return one.then_some(start + 1).into_iter().collect();
        };
        let bounds = self.widths[index];
        let mut ends = Vec::new();
        let mut width = (0, Some(0));
        for end in start..=given.len() {
            if end > start {
                if !fits[end - 1] {
                    break;
                }
                width = wider(width, (self.size)(&given[end - 1]));
            }
            if meet(width, bounds) {
                ends.push(end);
            }
        }
        ends
    }

    /// Whether each entry of `given` fits `place`.
    fn fitting(&self, place: &T, given: &[T]) -> Vec<bool> {
        given.iter().map(|one| (self.fits)(place, one)).collect()
    }

    /// GEN-10: whether `given` can be split over the places of `expected`. It
    /// does not ask that a repeated pack has one sequence.
    fn reaches(&self, expected: &[T], given: &[T]) -> bool {
        let fitting = self.fitting_all(expected, given);
        let ends = |at: usize, start| self.ends(&expected[at], given, &fitting[at], start);
        starts(expected.len(), given.len(), &ends)[expected.len()][given.len()]
    }

    /// Whether each entry of `given` fits each place of `expected`.
    fn fitting_all(&self, expected: &[T], given: &[T]) -> Vec<Vec<bool>> {
        expected
            .iter()
            .map(|place| self.fitting(place, given))
            .collect()
    }

    /// GEN-10: whether `expected` can be `given` with one sequence for each
    /// unresolved pack, wherever it stands. `found` has what each pack takes so
    /// far. `None` where the steps ran out first. `last` is asked at each split
    /// of the repeated packs that fits whether it is enough.
    fn split<'t>(
        &self,
        expected: &[T],
        given: &'t [T],
        found: &mut Taken<'t, T>,
        last: &mut dyn FnMut(&Taken<'t, T>) -> bool,
    ) -> Option<bool> {
        let entries = given.len().max(1);
        let cost = expected.len().max(1).saturating_mul(entries);
        self.left
            .set(self.left.get().checked_sub(cost.saturating_mul(entries))?);
        let repeated = expected.iter().enumerate().any(|(at, place)| {
            (self.pack)(place).is_some_and(|index| {
                let same = |earlier: &T| (self.pack)(earlier) == Some(index);
                found[index].is_some() || expected[..at].iter().any(same)
            })
        });
        if !repeated {
            return Some(self.reaches(expected, given) && last(found));
        }
        let width = |index: usize| found[index].map(<[T]>::len);
        let widths = tuple_split(expected, given.len(), self.pack, width);
        if matches!(widths, TupleSplit::Impossible) {
            return Some(false);
        }
        let Some((place, rest)) = expected.split_first() else {
            return Some(false);
        };
        let Some(index) = (self.pack)(place) else {
            return match given.split_first() {
                Some((one, after)) if (self.fits)(place, one) => {
                    self.split(rest, after, found, last)
                }
                _ => Some(false),
            };
        };
        if let Some(earlier) = found[index] {
            let (taken, after) = given.split_at(earlier.len());
            let same = taken.iter().zip(earlier).all(|(one, other)| {
                (self.fits)(place, one) && (self.repeats)(place, one, other) != Some(false)
            });
            return if same {
                self.split(rest, after, found, last)
            } else {
                Some(false)
            };
        }
        let fits = self.fitting(place, given);
        for end in self.ends(place, given, &fits, 0) {
            if matches!(widths, TupleSplit::Inferred { width, .. } if width != end) {
                continue;
            }
            let (taken, after) = given.split_at(end);
            found[index] = Some(taken);
            let fits = self.split(rest, after, found, last);
            found[index] = None;
            if fits != Some(false) {
                return fits;
            }
        }
        Some(false)
    }

    /// GEN-10: the unresolved packs that take the same entries in every split
    /// of `given`, read at a place that is `plain`. There is a split.
    fn settled<'t>(
        &self,
        expected: &[T],
        given: &'t [T],
        plain: &dyn Fn(&T) -> bool,
    ) -> Vec<(usize, &'t [T])>
    where
        T: PartialEq,
    {
        // The number of entries of each repeated pack, where it has one number.
        let packs = self.widths.len();
        let mut lengths: Vec<Vec<usize>> = vec![Vec::new(); packs];
        let searched = self.split(expected, given, &mut vec![None; packs], &mut |found| {
            for (lengths, taken) in lengths.iter_mut().zip(found) {
                if let Some(taken) = taken
                    && !lengths.contains(&taken.len())
                {
                    lengths.push(taken.len());
                }
            }
            false
        });
        let only = |index: usize| match lengths[index].as_slice() {
            [length] if searched.is_some() => Some(*length),
            _ => None,
        };
        // Which part each pack can take, by the places before and after it.
        let fitting = self.fitting_all(expected, given);
        let admitted = |at: usize, start: usize| {
            let place = &expected[at];
            let length = (self.pack)(place).and_then(only);
            let mut ends = self.ends(place, given, &fitting[at], start);
            ends.retain(|end| length.is_none_or(|length| end - start == length));
            ends
        };
        let before = starts(expected.len(), given.len(), &admitted);
        let mut after = vec![vec![false; given.len() + 1]; expected.len() + 1];
        after[expected.len()][given.len()] = true;
        for at in (0..expected.len()).rev() {
            for start in 0..=given.len() {
                after[at][start] = before[at][start]
                    && admitted(at, start)
                        .into_iter()
                        .any(|end| after[at + 1][end]);
            }
        }
        let mut settled: Vec<(usize, &'t [T])> = Vec::new();
        for (at, place) in expected.iter().enumerate() {
            let Some(index) = (self.pack)(place).filter(|_| plain(place)) else {
                continue;
            };
            if settled.iter().any(|(known, _)| *known == index) {
                continue;
            }
            let mut parts = (0..=given.len())
                .filter(|start| after[at][*start])
                .flat_map(|start| {
                    admitted(at, start)
                        .into_iter()
                        .filter(|end| after[at + 1][*end])
                        .map(move |end| (start, end))
                        .collect::<Vec<_>>()
                })
                .map(|(start, end)| &given[start..end]);
            if let Some(first) = parts.next()
                && parts.all(|part| part == first)
            {
                settled.push((index, first));
            }
        }
        settled
    }
}

/// For each number of places, by how many of the entries they can take in all,
/// where `ends` gives the ends of the part that one place takes from a start.
fn starts(
    places: usize,
    entries: usize,
    ends: &dyn Fn(usize, usize) -> Vec<usize>,
) -> Vec<Vec<bool>> {
    let mut starts = vec![vec![false; entries + 1]; places + 1];
    starts[0][0] = true;
    for at in 0..places {
        for start in 0..=entries {
            if starts[at][start] {
                for end in ends(at, start) {
                    starts[at + 1][end] = true;
                }
            }
        }
    }
    starts
}
