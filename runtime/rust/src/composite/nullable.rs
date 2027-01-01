//! The nullable of a composite as a connection (TYPE-9, TIME-9): the parts of its V, and
//! before them a leaf of its own for a null.
//!
//! ```text
//! Quote?       OrNull<P> = Both<Leaf<bool>, P>, where P is the parts of a Quote
//! a null       the leaf is published, and each part loses its value
//! a Quote      the leaf loses its value, and each part is published
//! its change   the leaf loses its value, and the parts are published that it names
//! ```
//!
//! So at most one of the two has a value. The whole has one while either has (TIME-9), and
//! after a null a part that is not given has none. The leaf can come from another node
//! than the parts, as any part can: a connection of a `Quote` has one that never ticks.

use std::marker::PhantomData;

use super::entries::{Described, EntryParts, Moved};
use super::{Both, Leaf, PartsRecord, Placed, Seen};
use crate::collections::nullable_text;
use crate::stored::registered;
use crate::views::{In, Out};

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

/// The change that does `change` to the V.
pub fn present<P: EntryParts>(change: P::Change) -> NullChange<P> {
    Both {
        first: Moved::Lost,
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
    In::valid(views.first) || views.rest.all_valid()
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

    /// Whether the publication meets the written expectation.
    pub fn meets(&self, expected: &Self) -> bool {
        self.null == expected.null && (self.null || self.of.meets(&expected.of))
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
        let result = wiring.node::<RecordOrNull<P, D>>((), (wires,));
        wiring.result(result);
    }
}

struct RecordOrNull<P, D>(PhantomData<crate::replay::Of<P, D>>);

registered! {
    [P: EntryParts, D: Described] RecordOrNull<P, D> { Self(marker) }
}

impl<P: EntryParts, D: Described> crate::Piece for RecordOrNull<P, D> {
    const DESC: &'static crate::NodeDesc = &crate::NodeDesc {
        name: "record",
        at: crate::Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = ();
    type In = (super::Group<OrNull<P>>,);
    type Out = PartsOrNull<P, D>;

    fn init((): &()) -> Result<Self, crate::Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (views,): (<OrNull<P> as Placed>::Views<'_>,),
        out: &mut Out<'_, Self::Out>,
        _: &mut crate::Cx<'_>,
    ) -> Result<(), crate::Fault> {
        if views.modified() {
            out.write(if In::valid(views.first) {
                PartsOrNull::null()
            } else {
                PartsOrNull::of(PartsRecord::observed(&views.rest))
            });
        }
        Ok(())
    }
}

/// A null and the parts take each other's place.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::composites::{Quote, quote};
    use crate::composite::InPlace;
    use crate::memory::Stamped;
    use crate::views::Time;

    /// What a reader finds after `change` at `now`: whether it is modified, holds a null,
    /// is all valid, and has a bid.
    fn seen(
        place: &mut Stamped<InPlace<OrNull<Quote>>>,
        now: Time,
        change: NullChange<Quote>,
    ) -> (bool, Option<bool>, bool, bool) {
        Out::new(place, now).change_parts(change);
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
        // A change that names nothing leaves a null for no value at all.
        seen(place, 5, none());
        let nothing = present::<Quote>(Both::default());
        assert_eq!(seen(place, 6, nothing), (false, None, false, false));
    }
}
