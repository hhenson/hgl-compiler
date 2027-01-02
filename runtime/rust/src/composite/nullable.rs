//! The nullable of a composite as a connection (TYPE-9, TIME-9): the parts of its V, and
//! before them a leaf of its own for a null.
//!
//! ```text
//! Quote?       OrNull<P> = Both<Leaf<bool>, P>, where P is the parts of a Quote
//! a null       the leaf is published, and each part loses its value
//! a Quote      the leaf loses its value, and each part is published
//! its change   where it gives a part a value, the leaf loses its value; the parts change
//!              as it names
//! ```
//!
//! So at most one of the two has a value. The whole has one while either has (TIME-9), and
//! after a null a part that is not given has none. The leaf can come from another node
//! than the parts, as any part can: a connection of a `Quote` has one that never ticks.

use super::entries::{Described, EntryParts, Moved};
use super::{Both, Leaf, Observed, PartsRecord, Placed, Seen};
use crate::collections::nullable_text;
use crate::stored::registered;
use crate::views::In;

/// The parts of a nullable whose V has the parts `P`.
pub type OrNull<P> = Both<Leaf<bool>, P>;

/// The change of an [`OrNull`].
pub type NullChange<P> = Both<Moved<bool>, <P as EntryParts>::Change>;

/// The change that publishes a null.
pub fn null<P: EntryParts>() -> NullChange<P> {
    Both {
        first: Moved::Given(true),
        rest: P::removed(),
    }
}

/// The change that does `change` to the V. Where `change` gives no part a value, a held
/// null stands (TIME-7, TIME-9).
pub fn present<P: EntryParts>(change: P::Change) -> NullChange<P> {
    Both {
        first: if P::gives(&change) {
            Moved::Lost
        } else {
            Moved::Kept
        },
        rest: change,
    }
}

/// The change that publishes `value` whole.
pub fn given_or_null<P: EntryParts>(value: Option<P::Value>) -> NullChange<P> {
    value.map_or_else(null::<P>, |value| present::<P>(P::given(value)))
}

/// TIME-7. What an input of the V does where it is passed on: nothing in a cycle in which
/// it received nothing.
pub fn present_forwarded<P: EntryParts>(views: &P::Views<'_>) -> NullChange<P> {
    if super::modified(views) {
        present::<P>(P::moved(views))
    } else {
        Both::default()
    }
}

/// TIME-7. The same for an input of the nullable. The output can hold another value than this
/// input did, so what it is given goes by what the input holds now: the whole null, or the
/// change of a V, and not by what became of the input's own null.
pub fn forwarded_or_null<P: EntryParts>(views: &Both<In<'_, bool>, P::Views<'_>>) -> NullChange<P> {
    if !super::modified(views) {
        Both::default()
    } else if In::valid(views.first) {
        null::<P>()
    } else {
        present::<P>(P::moved(&views.rest))
    }
}

/// Whether the input holds a null, or `None` where it has no value (ERR-12).
pub fn is_null<V: Seen>(views: &Both<In<'_, bool>, V>) -> Option<bool> {
    let null = In::valid(views.first);
    (null || views.rest.valid()).then_some(null)
}

/// TIME-1, TIME-9. The whole value: a null, or the V where each of its parts has a value.
pub fn read_or_null<P: EntryParts>(
    views: &Both<In<'_, bool>, P::Views<'_>>,
) -> Option<Option<P::Value>> {
    if In::valid(views.first) {
        Some(None)
    } else {
        P::read(&views.rest).map(Some)
    }
}

/// `all_valid(input)` (TIME-9): a null is all valid.
pub fn all_valid_or_null<V: Seen>(views: &Both<In<'_, bool>, V>) -> bool {
    In::valid(views.first) || super::all_valid(&views.rest)
}

/// TST-5, TST-16. The [`PartsRecord`] of a nullable: a null, or what its V published.
pub struct PartsOrNull<P: EntryParts, D> {
    null: bool,
    of: PartsRecord<P, D>,
}

registered! {
    [P: EntryParts, D: Described] PartsOrNull<P, D> { Self { null, of } }
}

// As for `PartsRecord`, `derive` would ask the same of the descriptors.
impl<P: EntryParts, D> Clone for PartsOrNull<P, D> {
    fn clone(&self) -> Self {
        Self {
            null: self.null,
            of: self.of.clone(),
        }
    }
}

impl<P: EntryParts, D> Default for PartsOrNull<P, D> {
    fn default() -> Self {
        Self {
            null: false,
            of: PartsRecord::default(),
        }
    }
}

impl<P: EntryParts, D: Described> PartsOrNull<P, D> {
    /// Expect a null.
    pub fn null() -> Self {
        Self {
            null: true,
            of: PartsRecord::default(),
        }
    }

    /// Expect what `of` does of the V.
    pub fn of(of: PartsRecord<P, D>) -> Self {
        Self { null: false, of }
    }

    /// The publication without the whole V, as [`PartsRecord`] has it (TST-16).
    pub fn change_alone(&self) -> Self {
        Self {
            null: self.null,
            of: self.of.change_alone(),
        }
    }

    /// Whether the publication meets the written expectation, each number of a V `within`
    /// the tolerance (TST-4).
    pub fn meets(&self, expected: &Self, within: &mut crate::Tolerance) -> bool {
        self.null == expected.null && (self.null || self.of.meets(&expected.of, within))
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let ty = D::NAMES.ty;
        if self.null {
            return nullable_text(ty, None);
        }
        match self.of.texts() {
            (Some(change), held) => nullable_text(ty, Some((change, held))),
            (None, held) => held.unwrap_or_default(),
        }
    }

    /// CEVAL-4. Observe the null and the parts together at recorder rank.
    pub fn record(wiring: &mut crate::Wiring, wires: <OrNull<P> as Placed>::Wires) {
        super::record::<Self>(wiring, wires);
    }
}

impl<P: EntryParts, D: Described> Observed for PartsOrNull<P, D> {
    type Parts = OrNull<P>;

    fn observed(views: &<OrNull<P> as Placed>::Views<'_>) -> Self {
        if In::valid(views.first) {
            Self::null()
        } else {
            Self::of(PartsRecord::observed(&views.rest))
        }
    }
}

/// A null and the parts take each other's place.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::composites::{Quote, quote};
    use crate::composite::InPlace;
    use crate::memory::Stamped;
    use crate::piece::Cx;
    use crate::views::{Out, Time};

    /// What a reader finds after `change` at `now`: whether it is modified, holds a null,
    /// is all valid, and has a bid.
    fn seen(
        place: &mut Stamped<InPlace<OrNull<Quote>>>,
        now: Time,
        change: NullChange<Quote>,
    ) -> (bool, Option<bool>, bool, bool) {
        Out::new(place, now).change_parts(change, &mut Cx::ending(now));
        let whole = In::new(place, now);
        let views = OrNull::<Quote>::views(Some(&place.inside().0), whole);
        (
            views.modified(),
            is_null(&views),
            all_valid_or_null(&views),
            In::valid(views.rest.first),
        )
    }

    /// TYPE-9, TYPE-15, TIME-9: after a null the change of one part leaves the other with
    /// no value, and a second null is a tick.
    #[test]
    fn a_part_after_a_null_stands_alone() {
        let mut place = Stamped::never(InPlace::default());
        let place = &mut place;
        let whole = given_or_null::<Quote>(Some(quote(1, 2)));
        assert_eq!(seen(place, 1, whole), (true, Some(false), true, true));
        let none = || given_or_null::<Quote>(None);
        assert_eq!(seen(place, 2, none()), (true, Some(true), true, false));
        assert_eq!(seen(place, 3, none()), (true, Some(true), true, false));
        let bid = Both {
            first: Moved::Given(5),
            rest: Both::default(),
        };
        let bid = present::<Quote>(bid);
        assert_eq!(seen(place, 4, bid), (true, Some(false), false, true));
        // TIME-7, TIME-9: a change that gives no part a value leaves a published null.
        seen(place, 5, none());
        let nothing = present::<Quote>(Both::default());
        assert_eq!(seen(place, 6, nothing), (false, Some(true), true, false));
        let removed_bid = present::<Quote>(Both {
            first: Moved::Lost,
            rest: Both::default(),
        });
        assert_eq!(
            seen(place, 7, removed_bid),
            (false, Some(true), true, false)
        );
        let later = OrNull::<Quote>::views(Some(&place.inside().0), In::new(place, 8));
        assert!(crate::composite::valid(&later));
        assert_eq!(is_null(&later), Some(true));
    }

    /// TIME-7, TIME-9: through `Editing::publish` (the path emitted for node results), an
    /// empty struct update after a published null keeps the null valid on later cycles and
    /// within the same evaluation.
    #[test]
    fn an_empty_struct_update_keeps_a_published_null() {
        const AT: crate::piece::Place = crate::piece::Place {
            file: "m.hgl",
            line: 1,
        };
        let mut place = Stamped::never(InPlace::<OrNull<Quote>>::default());
        {
            let mut out = Out::new(&mut place, 1);
            let mut cx = Cx::ending(1);
            let mut edit = out.edit_parts::<3>(&mut cx);
            edit.publish(null::<Quote>(), AT).unwrap();
        }
        {
            let mut out = Out::new(&mut place, 2);
            let mut cx = Cx::ending(2);
            let mut edit = out.edit_parts::<3>(&mut cx);
            edit.publish(present::<Quote>(Both::default()), AT).unwrap();
        }
        let views = OrNull::<Quote>::views(Some(&place.inside().0), In::new(&place, 3));
        assert!(crate::composite::valid(&views));
        assert_eq!(is_null(&views), Some(true));
        assert!(all_valid_or_null(&views));
        assert!(!views.modified());
        // Within one evaluation, publishing null then an empty delta still ticks with null.
        {
            let mut out = Out::new(&mut place, 4);
            let mut cx = Cx::ending(4);
            let mut edit = out.edit_parts::<3>(&mut cx);
            edit.publish(null::<Quote>(), AT).unwrap();
            edit.publish(present::<Quote>(Both::default()), AT).unwrap();
        }
        let views = OrNull::<Quote>::views(Some(&place.inside().0), In::new(&place, 4));
        assert!(views.modified());
        assert_eq!(is_null(&views), Some(true));
    }

    /// TIME-9: a part that is optional is not asked, but the whole is not all valid before it
    /// holds a null or a V.
    #[test]
    fn nothing_is_not_all_valid() {
        type Note = Both<Leaf<Option<i64>>, ()>;
        let mut place = Stamped::never(InPlace::<OrNull<Note>>::default());
        let mut asked = |now, change: Option<NullChange<Note>>| {
            if let Some(change) = change {
                Out::new(&mut place, now).change_parts(change, &mut Cx::ending(now));
            }
            let views = OrNull::<Note>::views(Some(&place.inside().0), In::new(&place, now));
            (all_valid_or_null(&views), is_null(&views))
        };
        assert_eq!(asked(1, None), (false, None));
        assert_eq!(asked(2, Some(null::<Note>())), (true, Some(true)));
        let note = Both {
            first: None,
            rest: (),
        };
        let given = given_or_null::<Note>(Some(note));
        assert_eq!(asked(3, Some(given)), (true, Some(false)));
    }

    /// What the output holds: nothing, a null, or its bid and its ask.
    type Held = (Option<bool>, Option<i64>, Option<i64>);

    /// What `output` holds after it is given on, at `now`, what `input` received then.
    fn given_on(
        output: &mut Stamped<InPlace<OrNull<Quote>>>,
        input: &Stamped<InPlace<OrNull<Quote>>>,
        now: Time,
    ) -> Held {
        let whole = In::new(input, now);
        let views = OrNull::<Quote>::views(Some(&input.inside().0), whole);
        Out::new(output, now)
            .change_parts(forwarded_or_null::<Quote>(&views), &mut Cx::ending(now));
        let whole = In::new(output, now);
        let views = OrNull::<Quote>::views(Some(&output.inside().0), whole);
        let [bid, ask] = [views.rest.first, views.rest.rest.first];
        (is_null(&views), bid.value().copied(), ask.value().copied())
    }

    /// TIME-7, TYPE-9, TYPE-15: an output that held another value than the input takes the
    /// null or the change of a Quote that the input received, whatever the input held before.
    #[test]
    fn what_is_given_on_goes_by_what_the_input_holds() {
        let bid = |bid| {
            present::<Quote>(Both {
                first: Moved::Given(bid),
                rest: Both::default(),
            })
        };
        // The input held a quote all along, and the output a null of its own.
        let (mut input, mut output) = (
            Stamped::never(InPlace::default()),
            Stamped::never(InPlace::default()),
        );
        seen(&mut input, 1, given_or_null::<Quote>(Some(quote(1, 2))));
        seen(&mut output, 1, null::<Quote>());
        seen(&mut input, 2, bid(5));
        let held = given_on(&mut output, &input, 2);
        assert_eq!(held, (Some(false), Some(5), None));
        // The input had a bid alone, and the output a whole quote of its own.
        let (mut input, mut output) = (
            Stamped::never(InPlace::default()),
            Stamped::never(InPlace::default()),
        );
        seen(&mut input, 1, bid(5));
        seen(&mut output, 1, given_or_null::<Quote>(Some(quote(1, 2))));
        seen(&mut input, 2, null::<Quote>());
        let held = given_on(&mut output, &input, 2);
        assert_eq!(held, (Some(true), None, None));
        // A cycle in which the input received nothing changes nothing.
        seen(&mut output, 3, given_or_null::<Quote>(Some(quote(3, 4))));
        let held = given_on(&mut output, &input, 3);
        assert_eq!(held, (Some(false), Some(3), Some(4)));
    }
}
