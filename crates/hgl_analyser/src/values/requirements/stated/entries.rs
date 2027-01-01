//! What a generic body's `requires` states of the entries that one of its own
//! packs gives a callee (GEN-7c.2), where the call gives others beside them:
//! `need(7, ...xs)`. The comparison is that of a pack passed on whole
//! ([`super`]), made for each pack of the body apart. The evaluator
//! ([`super::super::type_pass`]) judges the entries that the call writes.

use super::super::pack_predicates::quantified_type;
use super::super::{conjoined_terms, pack_view};
use super::{Given, KeyedEntry};
use crate::body::Site;
use crate::body::terms::{CollectionMode, Predicate};
use crate::hir::TypePackArgument;
use crate::program::Binding;
use crate::types::{Argument, Type};
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{indexed_member, keyed_by_name};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// A quantifier of a callee's `requires`, and a pack of the body for whose
/// entries alone it is known to hold.
pub(in crate::values::requirements) type StatedEntry = (Site, Location);

impl Typer<'_> {
    /// GEN-7c.2: the quantifiers of `condition`, the `requires` of `callee`,
    /// that the body's own `requires` makes known for the entries of a pack of
    /// the body among those the call gives. An `each` holds where it holds for
    /// every part of the callee's pack, and an `any` where it does for one.
    pub(in crate::values::requirements) fn stated_entries_of(
        &self,
        callee: (usize, usize),
        packs: (&[Argument], &[TypePackArgument]),
        condition: &SourceUse,
    ) -> Vec<StatedEntry> {
        let mut stated = Vec::new();
        self.against_own(callee, packs, |_, conjuncts, given| {
            let mut left = vec![condition.condition_term()];
            while let Some(part) = left.pop() {
                if part.quantifier().is_some() {
                    for source in self.packs_visited(&part, given) {
                        if self.states_entries(&part, source, conjuncts, given) {
                            stated.push((part.site(), source));
                        }
                    }
                } else if matches!(
                    part.predicate(),
                    Some(Predicate::Not | Predicate::And | Predicate::Or)
                ) {
                    left.extend(part.parts().map(|side| side.condition_term()));
                }
            }
        });
        stated
    }

    /// The pack that `domain`, `types(Ps)` or `arg_keys(Ps)`, is of, and
    /// whether the view is of its keys.
    fn pack_of(&self, domain: SourceUse) -> Option<(Location, bool)> {
        let (view, pack) = pack_view(domain)?;
        if self.binding(&view).is_some() {
            return None;
        }
        let Binding::Local { at, .. } = self.binding(&pack)? else {
            return None;
        };
        Some((*at, view.bare_name() == Some("arg_keys")))
    }

    /// The packs of the body, each once, that the call gives among the entries
    /// of the pack that the callee's quantifier `part` visits. A pattern written
    /// for one, `...list<Us>`, has other types than the body speaks of.
    fn packs_visited(&self, part: &SourceUse, given: &Given<'_>) -> Vec<Location> {
        let mut sources = Vec::new();
        let slot = (part.iteration_domain())
            .and_then(|domain| self.pack_of(domain))
            .and_then(|(at, _)| given.parameters.iter().position(|slot| slot.at == at));
        let Some(slot) = slot else {
            return sources;
        };
        for pack in given
            .type_packs
            .iter()
            .filter(|pack| pack.parameter == slot)
        {
            for ty in &pack.types {
                if matches!(ty, Type::Parameter { .. })
                    && let Some(source) = pack.element_source(ty).0
                    && !sources.contains(&source)
                {
                    sources.push(source);
                }
            }
        }
        sources
    }

    /// Whether the callee's quantifier `part` holds for the entries of `source`,
    /// by one quantifier of the body's `conjuncts` over that pack, or by what
    /// they state of each of its members.
    fn states_entries(
        &self,
        part: &SourceUse,
        source: Location,
        conjuncts: &[SourceUse],
        given: &Given<'_>,
    ) -> bool {
        let any = part.quantifier() == Some(CollectionMode::Any);
        conjuncts.iter().any(|own| {
            let own = own.condition_term();
            // GEN-10a: an `each` gives an `any` its witness where there is an entry.
            let follows = own.quantifier() == part.quantifier()
                || any
                    && own.quantifier() == Some(CollectionMode::All)
                    && self.given_pack(source).fewest > 0;
            follows && self.same_entry_test(part, &own, source, given) == Some(true)
        }) || self.states_members(part, source, conjuncts, given)
    }

    /// GEN-10, GEN-17: whether the bodies of the callee's quantifier `part` and
    /// of `own`, one of the body's over `source`, are one condition of an entry,
    /// whichever of the two visits the types and which the keys.
    fn same_entry_test(
        &self,
        part: &SourceUse,
        own: &SourceUse,
        source: Location,
        given: &Given<'_>,
    ) -> Option<bool> {
        let (pack, by_key) = self.pack_of(own.iteration_domain()?)?;
        if pack != source {
            return Some(false);
        }
        let name = own.quantifier_name()?;
        let at = Location::new(own.view().at().file, name.span);
        let member_of = (source, self.own_pack_name(source)?);
        let ty = quantified_type((name.text.as_ref(), at), by_key.then_some(member_of));
        let given = self.visiting_entry(part, ty, given)?;
        Some(self.same_condition(&part.iteration_body()?, &own.iteration_body()?, &given))
    }

    /// GEN-17: whether the `conjuncts` state of the members of `source` by their
    /// keys, `Us[ZERO] == i64 && Us[ONE] == i64`, what the callee's `part`
    /// asks: of each that an instance may have, or for an `any` of one that it
    /// has.
    fn states_members(
        &self,
        part: &SourceUse,
        source: Location,
        conjuncts: &[SourceUse],
        given: &Given<'_>,
    ) -> bool {
        let (fewest, most) = self.stated_widths(source);
        let stated = |index: u64| {
            i64::try_from(index).is_ok_and(|index| {
                self.states_member(part, (source, index), conjuncts, given) == Some(true)
            })
        };
        if part.quantifier() == Some(CollectionMode::Any) {
            return (0..fewest.min(crate::INSTANCES as u64)).any(stated);
        }
        // Each member has a conjunct of its own.
        most.is_some_and(|most| most <= conjuncts.len() as u64 && (0..most).all(stated))
    }

    /// Whether each term of the body of `part` is one of the `conjuncts` for
    /// the member of `source` at `index`.
    fn states_member(
        &self,
        part: &SourceUse,
        (source, index): (Location, i64),
        conjuncts: &[SourceUse],
        given: &Given<'_>,
    ) -> Option<bool> {
        let name = self.own_pack_name(source)?.to_owned();
        let named = keyed_by_name(self.env.program, source);
        let ty = indexed_member((source, name), index, named, None);
        let given = self.visiting_entry(part, ty, given)?;
        let mut terms = Vec::new();
        conjoined_terms(
            &part.iteration_body()?,
            &|node| node.predicate() != Some(Predicate::And),
            &mut terms,
        );
        let stated =
            |term: &SourceUse| (conjuncts.iter()).any(|own| self.same_condition(term, own, &given));
        Some(!terms.is_empty() && terms.iter().all(stated))
    }

    /// `given` on a pass of the callee's quantifier `part` over an entry whose
    /// type the body calls `ty`.
    fn visiting_entry<'g>(
        &self,
        part: &SourceUse,
        ty: Type,
        given: &Given<'g>,
    ) -> Option<Given<'g>> {
        let (pack, by_key) = self.pack_of(part.iteration_domain()?)?;
        let name = part.quantifier_name()?;
        let key = Location::new(part.view().at().file, name.span);
        let mut given = given.clone();
        if by_key {
            given.entry = Some(KeyedEntry { pack, key, ty });
        } else {
            given.names.push((key, Argument::Type(ty)));
        }
        Some(given)
    }

    /// The name of the body's own pack declared at `source`.
    fn own_pack_name(&self, source: Location) -> Option<&str> {
        let mut generics = self.env.signature.generics.iter();
        let generic = generics.find(|generic| generic.at == source)?;
        Some(generic.name.as_str())
    }
}
