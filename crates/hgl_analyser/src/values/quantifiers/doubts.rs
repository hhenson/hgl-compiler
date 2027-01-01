//! GEN-10b.1–2, GEN-7a: an element of a view whose type is the caller's own
//! parameter may fit in one instance and not in another. Nothing after it
//! may then decide what the `any` binds. Part of [`super`].

use super::*;
use crate::declared::{MemberTypes, substitute_within, types_meet_where};
use crate::substitution::placed;
use crate::type_facts::{mentions, mentions_where};
use crate::values::Typer;
use crate::values::requirements::{Categories, category_holds};
use crate::values::unification::same_argument;

/// What each generic parameter is bound to, `None` while it is open.
type State = [Option<Argument>];

/// Whether another conjunct rules out a state, which it may complete first.
type Refuted<'a> = dyn Fn(&mut State) -> bool + 'a;

impl Witnesses<'_, '_> {
    /// The slots, open in `base`, for which an `any` took its offer in
    /// `best` after an element or alternative that an instance of the caller
    /// may fit with another one. What `refuted` rules out is no such binding
    /// (GEN-3c.3). The pass over callbacks has no caller to ask, and its
    /// bindings are only evidence: it doubts nothing.
    pub(super) fn doubted(
        &self,
        anys: &[&SourceUse],
        states: (&State, &State),
        refuted: &Refuted<'_>,
    ) -> Vec<usize> {
        let mut slots = Vec::new();
        let Some(typer) = self.typer else {
            return slots;
        };
        for any in anys {
            let taken = self.offers(any, states.1).and_then(|offers| {
                (offers.matches.iter())
                    .find(|offer| offer.binding.is_none())
                    .map(AnyOffer::rank)
            });
            // An `any` that is not known to hold took nothing.
            if let Some(taken) = taken {
                self.doubts_before(typer, any, taken, (states, refuted), &mut slots);
            }
        }
        slots
    }

    /// The slots that hold no binding in `found` only because of a doubt:
    /// a later element would supply one. Such a slot takes no default, which
    /// never goes before a witness (GEN-2d.2).
    pub(in crate::values) fn withheld(&self, found: &State) -> Vec<usize> {
        let mut slots = Vec::new();
        for any in positive_anys(self.program, self.declaration) {
            let offers = self.offers(&any, found);
            for offer in offers.iter().flat_map(|offers| &offers.matches) {
                if let Some((slot, value)) = &offer.binding {
                    let mut best = found.to_vec();
                    best[*slot] = Some(value.clone());
                    slots.extend(self.doubted(&[&any], (found, &best[..]), &|_| false));
                }
            }
        }
        slots
    }

    /// Adds to `slots` those in doubt for one `any`, whose first known match
    /// with the best state is at `taken`.
    fn doubts_before(
        &self,
        typer: &Typer<'_>,
        any: &SourceUse,
        taken: Rank,
        (states, refuted): ((&State, &State), &Refuted<'_>),
        slots: &mut Vec<usize>,
    ) {
        let Some(visited) = self.visited(any, states.0) else {
            return;
        };
        let Some((left, right)) = visited.body.predicate_pair() else {
            return;
        };
        let membership = visited.body.predicate() == Some(Predicate::Membership);
        let patterns: Vec<_> = if membership {
            right.parts().collect()
        } else {
            vec![right.clone()]
        };
        let types = PackTypes::new(self.generics, &visited.sequences);
        for (element, argument) in visited.elements.iter().enumerate() {
            let keys = [(visited.at, argument)];
            let read = type_reader(self.program, self.generics, &types, &keys, states.0);
            for (alternative, pattern) in patterns.iter().enumerate() {
                if (element, alternative) >= taken {
                    return;
                }
                let (Some(one), Some(other)) = (read(&left), read(pattern)) else {
                    continue;
                };
                for slot in self.doubt(typer, [one, other], states, refuted) {
                    // GEN-10b.2: a set binds only what each alternative names.
                    let binds = !membership
                        || every_alternative_names(self.program, &right, self.generics[slot].at);
                    if binds && !slots.contains(&slot) {
                        slots.push(slot);
                    }
                }
            }
        }
    }

    /// The open slots that `types`, the two sides of an equality, may give
    /// another binding than `best` has in some instance of the caller. None
    /// where the sides are known to be equal, which is an ordinary offer.
    ///
    /// GEN-7d: each combination that the caller's `requires` admits is judged
    /// by itself, by what the caller equates where the written types leave it
    /// open.
    fn doubt(
        &self,
        typer: &Typer<'_>,
        types: [Type; 2],
        (base, best): (&State, &State),
        refuted: &Refuted<'_>,
    ) -> Vec<usize> {
        let [one, other] = types;
        let named =
            |at| mentions_where(&one, &|of| of == at) || mentions_where(&other, &|of| of == at);
        let open: Vec<usize> = (self.generics.iter().enumerate())
            .filter(|(slot, generic)| base[*slot].is_none() && named(generic.at))
            .map(|(slot, _)| slot)
            .collect();
        let own: Vec<Location> = open.iter().map(|slot| self.generics[*slot].at).collect();
        let of_caller = |ty: &Type| mentions_where(ty, &|at| !own.contains(&at));
        if open.is_empty()
            || !known_type(&one)
            || !known_type(&other)
            || !(of_caller(&one) || of_caller(&other))
        {
            return Vec::new();
        }
        let settled = |ty: &Type| !mentions(ty, &own);
        let [actual, pattern] = if settled(&one) {
            [one, other]
        } else if settled(&other) {
            [other, one]
        } else {
            return Vec::new();
        };
        let fits = match_shape(Some(typer), &actual, |actual| {
            let trial = self.inferred(&pattern, actual, base);
            let placed = substitute_within(&pattern, &self.bindings(&trial));
            (settled(&placed) && same_type(actual, &placed) == Some(true)).then_some(())
        });
        if fits.is_some() {
            return Vec::new();
        }
        // A declaration that calls itself has its open slots among the
        // caller's parameters. What the caller states is not said of those.
        let calls_itself =
            (typer.env.signature.generics.iter()).any(|generic| own.contains(&generic.at));
        let equal = (typer.flow.equal_types()).filter(|_| !calls_itself);
        let readings = || {
            std::iter::once([actual.clone(), pattern.clone()]).chain(
                (equal.iter())
                    .flat_map(|equal| equal.projections([&actual, &pattern]))
                    .filter(|sides| sides.iter().all(known_type)),
            )
        };
        let mut chosen: Vec<Location> = Vec::new();
        if !calls_itself {
            let mut waiting: Vec<_> = typer.flow.trial_parameters().collect();
            let in_best = |at| open.iter().any(|slot| names(best[*slot].as_ref(), at));
            chosen.extend(waiting.extract_if(.., |at| in_best(*at)));
            for sides in readings() {
                if waiting.is_empty() {
                    break;
                }
                let read = |at| sides.iter().any(|ty| mentions(ty, &[at]));
                chosen.extend(waiting.extract_if(.., |at| read(*at)));
            }
        }
        let trials = typer.flow.stated_trials(&chosen);
        let by_listing = trials.is_some();
        let mut slots = Vec::new();
        let mut by_caller = false;
        for map in trials.unwrap_or_else(|| vec![Vec::new()]) {
            let mut left: Option<Vec<usize>> = None;
            for (index, sides) in readings().enumerate() {
                let sides = sides.each_ref().map(|ty| substitute_within(ty, &map));
                if !sides.iter().all(known_type) {
                    continue;
                }
                let differing = self.differing(typer, &sides, (base, best), &map, &open, refuted);
                let agreed = differing.is_empty();
                if agreed || left.is_none() {
                    left = Some(differing);
                }
                if agreed {
                    by_caller |= by_listing || index > 0;
                    break;
                }
            }
            // A combination that could not be read is in doubt.
            slots.extend(left.unwrap_or_else(|| open.clone()));
        }
        if by_caller {
            // GEN-7e: each instance reads the call again.
            typer.results.defer_type_fit();
        }
        slots.sort_unstable();
        slots.dedup();
        slots
    }

    /// The slots of `open` that `actual` beside `pattern` may give another
    /// binding than `best`, with `map` in place of the caller's parameters.
    fn differing(
        &self,
        typer: &Typer<'_>,
        [actual, pattern]: &[Type; 2],
        (base, best): (&State, &State),
        map: &[(Location, &Argument)],
        open: &[usize],
        refuted: &Refuted<'_>,
    ) -> Vec<usize> {
        let told = |ty: &Type, shape: &Type| outside_category(typer, ty, shape).then_some(false);
        if !types_meet_where(actual, pattern, &|at| self.program.is_type_pack(at), &told)
            || encloses(actual, pattern)
            || encloses(pattern, actual)
        {
            return Vec::new();
        }
        let in_trial = |value: &Option<Argument>| value.as_ref().map(|value| placed(value, map));
        let base: Vec<_> = base.iter().map(in_trial).collect();
        let mut trial = self.inferred(pattern, actual, &base);
        // `tuple<V, str>` beside `tuple<list<i64>, U>` gives U as `str`
        // wherever it fits, so a later offer of the same is not in doubt.
        let differs = |slot: &usize| match (&trial[*slot], in_trial(&best[*slot])) {
            (Some(one), Some(other)) => same_argument(one, &other) != Some(true),
            _ => true,
        };
        let differing: Vec<usize> = open.iter().copied().filter(differs).collect();
        // GEN-3c.3: a binding that another conjunct excludes is no offer,
        // here as in the search.
        if !differing.is_empty()
            && open.iter().any(|slot| trial[*slot].is_some())
            && refuted(&mut trial)
        {
            return Vec::new();
        }
        differing
    }

    /// `base` with what `pattern` takes from `actual`.
    fn inferred(&self, pattern: &Type, actual: &Type, base: &State) -> Vec<Option<Argument>> {
        let mut trial = base.to_vec();
        infer(pattern, actual, self.generics, &mut trial);
        trial
    }

    /// What `state` gives each generic parameter, for a substitution.
    fn bindings<'s>(&self, state: &'s State) -> Vec<(Location, &'s Argument)> {
        (self.generics.iter().zip(state))
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect()
    }
}

/// Whether `argument` names the parameter declared at `at`.
fn names(argument: Option<&Argument>, at: Location) -> bool {
    match argument {
        Some(Argument::Type(ty)) => mentions(ty, &[at]),
        Some(Argument::Constant(constant)) => constant.value.names_one_of(&[at]),
        Some(Argument::NoResult) | None => false,
    }
}

/// GEN-3, GEN-7a: whether `ty` is a parameter or a pack's member that the
/// `requires` keeps to structs or enums, and `shape` a type of another kind.
fn outside_category(typer: &Typer<'_>, ty: &Type, shape: &Type) -> bool {
    // GEN-3d: V without its outer `?` is of the same kind.
    let mut ty = ty;
    while let Type::StripNull(inner) = ty {
        ty = inner;
    }
    if !matches!(ty, Type::Parameter { .. } | Type::PackMember { .. }) {
        return false;
    }
    let program = typer.env.program;
    match shape {
        Type::Scalar(_)
        | Type::List { .. }
        | Type::Set(_)
        | Type::Dict { .. }
        | Type::Tuple(_)
        | Type::Nullable(_)
        | Type::Function(_) => {
            let named = Categories::ANY_STRUCT.union(Categories::ENUM);
            category_holds(program, ty, named) == Some(true)
                || typer.has_stated_parent(ty, |_| true)
        }
        Type::Named { .. } => Categories::of(program, shape)
            .flatten()
            .is_some_and(|category| category_holds(program, ty, category) == Some(false)),
        _ => false,
    }
}

/// Whether `outer` is a collection, a tuple or a struct with `part`, a
/// parameter or a pack's member, somewhere inside. No instance makes the two
/// equal, as a type holds no whole copy of itself: V is never `dict<K, V>`.
fn encloses(outer: &Type, part: &Type) -> bool {
    // GEN-3d: V without its outer `?` is no larger than V.
    let mut part = part;
    while let Type::StripNull(inner) = part {
        part = inner;
    }
    if !matches!(part, Type::Parameter { .. } | Type::PackMember { .. })
        || !matches!(
            outer,
            Type::List { .. }
                | Type::Set(_)
                | Type::Dict { .. }
                | Type::Tuple(_)
                | Type::Named { .. }
        )
    {
        return false;
    }
    // A delta can be smaller than the type it is of (TYPE-16), and the
    // pattern of an expansion may stand for no type at all (GEN-30).
    outer.any_part_within(&|ty| ty == part, &|_| false, &|ty| {
        !matches!(ty, Type::Delta(_) | Type::Expansion { .. })
    })
}
