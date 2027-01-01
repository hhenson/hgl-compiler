//! GEN-10b.1–2, GEN-7a: an element of a view whose type is the caller's own
//! parameter may fit in one instance and not in another. Nothing after it
//! may then decide what the `any` binds. Part of [`super`].

use super::*;
use crate::declared::{MemberTypes, substitute_within, types_may_meet};
use crate::type_facts::mentions_where;
use crate::values::unification::same_argument;

impl Witnesses<'_, '_> {
    /// The slots, open in `base`, for which an `any` took its offer in
    /// `best` after an element or alternative that an instance of the caller
    /// may fit with another one. The pass over callbacks has no caller to
    /// ask, and its bindings are only evidence: it doubts nothing.
    pub(super) fn doubted(
        &self,
        anys: &[&SourceUse],
        base: &[Option<Argument>],
        best: &[Option<Argument>],
    ) -> Vec<usize> {
        let mut slots = Vec::new();
        let Some(typer) = self.typer else {
            return slots;
        };
        for any in anys {
            let taken = self.offers(any, best).and_then(|offers| {
                (offers.matches.iter())
                    .find(|offer| offer.binding.is_none())
                    .map(AnyOffer::rank)
            });
            // An `any` that is not known to hold took nothing.
            if let Some(taken) = taken {
                self.doubts_before(typer, any, taken, (base, best), &mut slots);
            }
        }
        slots
    }

    /// The slots that hold no binding in `found` only because of a doubt:
    /// a later element would supply one. Such a slot takes no default, which
    /// never goes before a witness (GEN-2d.2).
    pub(in crate::values) fn withheld(&self, found: &[Option<Argument>]) -> Vec<usize> {
        let mut slots = Vec::new();
        for any in positive_anys(self.program, self.declaration) {
            let offers = self.offers(&any, found);
            for offer in offers.iter().flat_map(|offers| &offers.matches) {
                if let Some((slot, value)) = &offer.binding {
                    let mut best = found.to_vec();
                    best[*slot] = Some(value.clone());
                    slots.extend(self.doubted(&[&any], found, &best));
                }
            }
        }
        slots
    }

    /// Adds to `slots` those in doubt for one `any`, whose first known match
    /// with `best` is at `taken`.
    fn doubts_before(
        &self,
        typer: &crate::values::Typer<'_>,
        any: &SourceUse,
        taken: Rank,
        (base, best): (&[Option<Argument>], &[Option<Argument>]),
        slots: &mut Vec<usize>,
    ) {
        let (Some(view), Some(body), Some(name)) = (
            any.iteration_domain(),
            any.iteration_body(),
            any.quantifier_name(),
        ) else {
            return;
        };
        let body = body.condition_term();
        let Some((left, right)) = body.predicate_pair() else {
            return;
        };
        let membership = body.predicate() == Some(Predicate::Membership);
        let patterns: Vec<_> = if membership {
            right.parts().collect()
        } else {
            vec![right.clone()]
        };
        let sequences = trial_packs(self.generics, self.packs, base);
        let Some((elements, _)) = view_elements_with_completeness(
            self.program,
            view,
            &name.text,
            self.generics,
            &sequences,
            base,
        ) else {
            return;
        };
        let at = Location::new(self.declaration.at.file, name.span);
        let types = PackTypes::new(self.generics, &sequences);
        for (element, argument) in elements.iter().enumerate() {
            let keys = [(at, argument)];
            let read = type_reader(self.program, self.generics, &types, &keys, base);
            for (alternative, pattern) in patterns.iter().enumerate() {
                if (element, alternative) >= taken {
                    return;
                }
                let (Some(one), Some(other)) = (read(&left), read(pattern)) else {
                    continue;
                };
                for slot in self.doubt(typer, [one, other], base, best) {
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
    /// where the sides are known to be equal, which is an ordinary offer,
    /// or where no instance the caller admits makes them equal.
    fn doubt(
        &self,
        typer: &crate::values::Typer<'_>,
        types: [Type; 2],
        base: &[Option<Argument>],
        best: &[Option<Argument>],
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
        let settled = |ty: &Type| !crate::values::inference::mentions(ty, &own);
        let (actual, pattern) = if settled(&one) {
            (one, other)
        } else if settled(&other) {
            (other, one)
        } else {
            return Vec::new();
        };
        let inferred = |actual: &Type| {
            let mut trial = base.to_vec();
            infer(&pattern, actual, self.generics, &mut trial);
            trial
        };
        let fits = match_shape(Some(typer), &actual, |actual| {
            let trial = inferred(actual);
            let map: Vec<_> = (self.generics.iter().zip(&trial))
                .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                .collect();
            let placed = substitute_within(&pattern, &map);
            (settled(&placed) && same_type(actual, &placed) == Some(true)).then_some(())
        });
        let apart = |one: &Type, other: &Type| {
            !types_may_meet(one, other, &|at| self.program.is_type_pack(at))
                || encloses(one, other)
                || encloses(other, one)
        };
        if fits.is_some()
            || apart(&actual, &pattern)
            || typer.holds_as_listed([&actual, &pattern], apart)
        {
            return Vec::new();
        }
        // `tuple<V, str>` beside `tuple<list<i64>, U>` gives U as `str`
        // wherever it fits, so a later offer of the same is not in doubt.
        let trial = inferred(&actual);
        let agrees = |slot: usize| match (&trial[slot], &best[slot]) {
            (Some(one), Some(other)) => same_argument(one, other) == Some(true),
            _ => false,
        };
        open.into_iter().filter(|slot| !agrees(*slot)).collect()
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
