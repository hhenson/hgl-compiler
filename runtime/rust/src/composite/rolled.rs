//! A rolling window as a part of a composite, or as the entry of a dictionary (TYPE-9,
//! TYPE-11).
//!
//! It lies in place, as a [`Leaf`](super::Leaf) does, and has a stamp of its own. But what
//! is written to it, what it holds and what a reader has of it whole are three types:
//!
//! ```text
//! struct Recent { prices: rolling_window<i64, 3, 1> }
//! output          InPlace<Both<Rolled<CountWindow<i64, 3, 1>>, ()>>
//! connection      Both<Wire<CountWindow<i64, 3, 1>>, ()>
//! change          Both<Moved<i64>, ()>, what arrived
//! plain value     Both<Vec<i64>, ()>, what it holds from its minimum on
//! ```
//!
//! A value that only leaves a window is a tick with no change in it (END-9): a node that
//! passes the window on then gives nothing (TIME-7).

use std::any::Any;

use super::entries::{element, emptied_leaf};
use super::{Edits, EntryParts, InPlace, Moved, Names, Placed, SnapshotParts, Taken};
use crate::memory::{Link, Spot, Stamped, Stored};
use crate::piece::Reader;
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::tolerance::Tolerance;
use crate::views::{In, NEVER, Time};
use crate::window::Rolling;
use crate::wiring::{Edges, PartWires, Sources, Wire, Wiring};

/// A window in place. `W` is that of a tick count or of a duration.
pub struct Rolled<W>(pub(crate) Stamped<W>);

registered! {
    [W: Stored] Rolled<W> { Self(window) }
}

/// A change of a window is one of a leaf that has what arrives.
type Arriving<W> = Stamped<<W as Rolling>::Item>;

/// What arrived in this cycle. One who sees the window for the first time samples it, and
/// that is no arrival (END-3).
fn arrived<'c, W: Rolling>(view: In<'c, W>) -> Option<&'c W::Item> {
    let window = view.value().filter(|_| !view.first_seen())?;
    window.window().arrived(view.now())
}

impl<W: Rolling> SnapshotParts for Rolled<W> {
    fn snapshot_parts(&self) -> Self {
        Rolled(self.0.snapshot_parts())
    }

    fn snapshot_part(&self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        self.0.snapshot_part(at.window(), part)
    }
}

impl<W: Rolling> Placed for Rolled<W> {
    const LEAVES: u32 = 1;
    type Value = Vec<W::Item>;
    type Wires = Wire<W>;
    type Links = Link<W>;
    type Views<'c> = In<'c, W>;

    fn never() -> Self {
        Rolled(Stamped::never(W::default()))
    }

    fn of(_: Vec<W::Item>) -> Self {
        unreachable!("a window takes what arrives, and no list")
    }

    fn carry(&mut self, previous: Option<&Self>, now: Time) {
        self.0.carry(previous.map(|part| &part.0), now);
    }

    fn remember(previous: Option<&Self>, edits: &mut Edits) {
        Stamped::<W>::remember(previous.map(|part| &part.0), edits);
    }

    fn lose(&mut self, now: Time, lost: bool) {
        self.0.lose(now, lost);
    }

    fn take_leaf(&mut self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        self.0.take_leaf(at.window(), part)
    }

    fn leaves(at: Spot<Self>, nth: Option<u32>, show: &mut dyn FnMut(u32, &dyn Any)) {
        Stamped::<W>::leaves(at.window(), nth, show);
    }

    fn wires(next: &mut PartWires) -> Wire<W> {
        Stamped::<W>::wires(next)
    }

    fn wire(wire: Wire<W>, to: &mut Edges<'_>) {
        Stamped::<W>::wire(wire, to);
    }

    fn link(from: &mut Sources<'_>) -> Link<W> {
        Stamped::<W>::link(from)
    }

    fn view<'c>(link: &Link<W>, reader: Reader<'_, 'c>) -> In<'c, W> {
        Stamped::<W>::view(link, reader)
    }

    fn woke(link: &Link<W>, view: &In<'_, W>, reader: Reader<'_, '_>) -> bool {
        Stamped::<W>::woke(link, view, reader)
    }
}

impl<W: Rolling> EntryParts for Rolled<W> {
    type Change = Moved<W::Item>;
    const TIMED: bool = W::TIMED;

    fn next_exit(&self) -> Option<Time> {
        let held = self.0.stamp() > NEVER;
        held.then(|| self.0.inside().window().next_exit()).flatten()
    }

    fn given(_: Vec<W::Item>) -> Self::Change {
        unreachable!("a window takes what arrives, and no list")
    }

    fn removed() -> Self::Change {
        Moved::Lost
    }

    fn visit(change: &Self::Change, first: usize, show: &mut dyn FnMut(usize, bool)) {
        Arriving::<W>::visit(change, first, show);
    }

    fn moved(view: &In<'_, W>) -> Self::Change {
        if view.valid() {
            arrived(*view).cloned().into()
        } else if view.held_before() {
            Moved::Lost
        } else {
            Moved::Kept
        }
    }

    fn published(link: &Link<W>, view: &In<'_, W>, reader: Reader<'_, '_>) -> Self::Change {
        if !reader.woke(*link, *view) {
            Moved::Kept
        } else if view.valid() {
            arrived(*view).cloned().into()
        } else {
            Moved::Lost
        }
    }

    fn passed(&self, taken: &mut Taken<'_>) -> Self::Change {
        let time = self.0.stamp();
        if !taken.leaf(time) {
            Moved::Kept
        } else if time > NEVER {
            self.0.inside().window().arrived(time).cloned().into()
        } else {
            Moved::Lost
        }
    }

    fn validity(view: &In<'_, W>, bits: &mut Vec<bool>) {
        bits.push(view.valid());
    }

    fn taken(view: &In<'_, W>) -> Vec<W::Item> {
        let held = view.value().into_iter();
        held.flat_map(|held| held.window().values())
            .cloned()
            .collect()
    }

    fn emptied(previous: Option<&Self>, now: Time) -> Self {
        Rolled(emptied_leaf(previous.map(|part| &part.0), now))
    }

    fn change(&mut self, change: Self::Change, now: Time, edits: &mut Edits) -> bool {
        let held = self.0.stamp() > NEVER;
        let place = self.0.inside_mut();
        let time = match change {
            Moved::Given(value) => {
                // END-4. A loss hid what it held, and that never comes back.
                if !held && place.window().valid() {
                    *place = W::default();
                }
                place.window_mut().advance(now, Some(value));
                Some(now)
            }
            Moved::Lost if held => Some(-now),
            // END-9. Time alone takes values out.
            Moved::Kept if held && W::TIMED => {
                let window = place.window_mut();
                let before = window.last_modified();
                window.advance(now, None);
                (window.last_modified() != before).then_some(now)
            }
            Moved::Lost | Moved::Kept => None,
        };
        self.0.stamp_leaf(time, now, edits)
    }

    fn gives(change: &Self::Change) -> bool {
        Arriving::<W>::gives(change)
    }

    fn views<'c, V>(part: Option<&'c Self>, entry: In<'c, V>) -> In<'c, W> {
        part.map_or_else(In::absent, |part| entry.part(&part.0))
    }

    fn leaf(&self, nth: u32) -> Option<&dyn Any> {
        (nth == 0).then_some(&self.0)
    }

    fn select<K: Key, P: EntryParts>(
        wiring: &mut Wiring,
        on: (Wire<Dict<K, InPlace<P>>>, Wire<K>),
        nth: &mut u32,
    ) {
        wiring.entry_leaf::<K, P, W>(on, *nth);
        *nth += 1;
    }

    fn follow<P: EntryParts>(wiring: &mut Wiring, entry: Wire<InPlace<P>>, nth: &mut u32) {
        wiring.own_leaf::<P, W>(entry, *nth);
        *nth += 1;
    }

    fn close_change(
        seen: &Self::Change,
        expected: &Self::Change,
        names: &Names,
        within: &mut Tolerance,
    ) -> bool {
        Arriving::<W>::close_change(seen, expected, element(names), within)
    }

    // TYPE-16. It is told as the change of the value that arrived.
    fn describe_change(
        change: &Self::Change,
        names: &Names,
        root: bool,
        valid: &[bool],
    ) -> Moved<String> {
        Arriving::<W>::describe_change(change, element(names), root, valid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composite::{Both, Kind, Leaf, all_valid};
    use crate::piece::{Cx, Fault, Place};
    use crate::table::endpoint::Exits;
    use crate::views::{Evaluation, Out};
    use crate::wakes::Wakes;
    use crate::window::{CountWindow, TimeWindow};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    /// `struct Recent { prices: rolling_window<i64, 3, 2>, depth: i64 }`
    type Recent<W> = Both<Rolled<W>, Both<Leaf<i64>, ()>>;
    type Counted = Recent<CountWindow<i64, 3, 2>>;
    type Timed = Recent<TimeWindow<i64, 2, 0>>;
    type Change = <Counted as EntryParts>::Change;

    /// TYPE-5, TYPE-11. A window occupies one leaf beside the scalar depth.
    #[test]
    fn indexed_window_and_depth() {
        use crate::memory::{Layout, Node};

        let mut layout = Layout::new(crate::Settings::default());
        let at = layout.place::<Node<InPlace<Counted>, ()>>().link();
        let mut offsets = Vec::new();
        InPlace::parts(at, None, &mut |offset, _| offsets.push(offset));
        assert_eq!(offsets.len(), 2);
        let mut selected = Vec::new();
        for nth in [1, 0] {
            InPlace::parts(at, Some(nth), &mut |offset, _| selected.push(offset));
        }
        assert_eq!(selected, [offsets[1], offsets[0]]);
        let entry = Counted::never();
        assert!(
            entry
                .leaf(0)
                .unwrap()
                .is::<Stamped<CountWindow<i64, 3, 2>>>()
        );
        assert!(entry.leaf(1).unwrap().is::<Leaf<i64>>());
    }

    fn change(price: Moved<i64>, depth: Moved<i64>) -> Change {
        let rest = Both {
            first: depth,
            rest: (),
        };
        Both { first: price, rest }
    }

    fn price(value: i64) -> Change {
        change(Moved::Given(value), Moved::Kept)
    }

    /// TYPE-9, TYPE-11, TIME-1, TIME-7, TIME-9: an arrival is the change of the field, and
    /// a tick of the other field brings none. The parent asks the window for a value, and a
    /// read of the whole for its minimum.
    #[test]
    fn a_field_takes_arrivals() {
        let mut place = Stamped::never(InPlace::<Counted>::default());
        let mut write = |now, change| {
            let mut cx = Cx::ending(now);
            let mut out = Out::new(&mut place, now);
            let mut edit = out.edit_parts::<2>(&mut cx);
            edit.publish(change, AT).unwrap();
            let parts = edit.parts();
            (
                Counted::moved(&parts),
                [all_valid(&parts), all_valid(&parts.first)],
                Counted::read(&parts).map(|whole| whole.first),
            )
        };
        let both = change(Moved::Given(4), Moved::Given(1));
        assert_eq!(write(1, both.clone()), (both, [true, false], None));
        assert_eq!(
            write(2, price(5)),
            (price(5), [true, true], Some(vec![4, 5]))
        );
        let depth = change(Moved::Kept, Moved::Given(2));
        assert_eq!(
            write(3, depth.clone()),
            (depth, [true, true], Some(vec![4, 5]))
        );
    }

    /// END-4, END-5: two arrivals of one evaluation are the last one, and what a field held
    /// before a loss does not come back.
    #[test]
    fn a_loss_forgets_what_was_held() {
        let mut place = Stamped::never(InPlace::<Counted>::default());
        let mut write = |now, changes: Vec<Change>| {
            let mut cx = Cx::ending(now);
            let mut out = Out::new(&mut place, now);
            let mut edit = out.edit_parts::<2>(&mut cx);
            for change in changes {
                edit.publish(change, AT).unwrap();
            }
            let parts = edit.parts();
            (
                Counted::moved(&parts).first,
                Rolled::<CountWindow<i64, 3, 2>>::taken(&parts.first),
            )
        };
        assert_eq!(
            write(1, vec![price(4), price(5)]),
            (Moved::Given(5), vec![5])
        );
        let lost = change(Moved::Lost, Moved::Given(1));
        assert_eq!(write(2, vec![lost]), (Moved::Lost, vec![]));
        assert_eq!(write(3, vec![price(6)]), (Moved::Given(6), vec![6]));
    }

    /// END-9, TIME-7: a value that leaves a field ticks it, and the whole, with no change
    /// to pass on. The next wake is that of the oldest value left.
    #[test]
    fn a_value_leaves_a_field() {
        let mut place = Stamped::never(InPlace::<Timed>::default());
        let mut wakes = Wakes::new();
        let mut cycle = |now, given: Option<i64>| {
            let mut cx = Cx::ending(now);
            let mut out = Out::new(&mut place, now);
            let mut edit = out.edit_parts::<2>(&mut cx);
            edit.expire();
            if let Some(given) = given {
                edit.publish(price(given), AT).unwrap();
            }
            edit.exits(&mut wakes);
            let parts = edit.parts();
            let held = Rolled::<TimeWindow<i64, 2, 0>>::taken(&parts.first);
            let seen = (Timed::moved(&parts).first, held, wakes.pending);
            (seen, out.changed())
        };
        assert_eq!(cycle(1, Some(4)), ((Moved::Given(4), vec![4], 4), true));
        assert_eq!(cycle(2, Some(5)), ((Moved::Given(5), vec![4, 5], 4), true));
        assert_eq!(cycle(3, None), ((Moved::Kept, vec![4, 5], 4), false));
        assert_eq!(cycle(4, None), ((Moved::Kept, vec![5], 5), true));
        assert_eq!(cycle(5, Some(6)), ((Moved::Given(6), vec![6], 8), true));
        assert_eq!(cycle(8, None), ((Moved::Kept, vec![], NEVER), true));
    }

    /// TST-4, TYPE-16: what arrived is compared within the tolerance, and whether anything
    /// did exactly.
    #[test]
    fn an_arrival_is_close_by_its_number() {
        const ITEM: Names = Names {
            ty: "f64",
            kind: Kind::Scalar,
            parts: &[],
        };
        const WINDOW: Names = Names {
            ty: "rolling_window<f64, 3, 1>",
            kind: Kind::List,
            parts: &[("", ITEM)],
        };
        type Prices = Rolled<CountWindow<f64, 3, 1>>;
        let mut half = Tolerance::new(0.5, 0.0);
        let mut close = |seen, expected| {
            let near = Prices::close_change(&seen, &expected, &WINDOW, &mut half);
            (near, half.take_apart())
        };
        let given = Moved::Given::<f64>;
        assert_eq!(close(given(1.0), given(1.5)), (true, None));
        let apart = Some(("1.0".into(), "2.0".into()));
        assert_eq!(close(given(1.0), given(2.0)), (false, apart));
        assert_eq!(close(given(1.0), Moved::Kept), (false, None));
        assert_eq!(close(Moved::Lost, Moved::Lost), (true, None));
    }

    type Windows = Dict<i64, InPlace<Rolled<TimeWindow<i64, 2, 0>>>>;

    /// TYPE-9, END-8, END-9, TIME-7: each entry is a window of its own. One wake serves
    /// them all, and a change passed on has no key from which a value only left.
    #[test]
    fn an_entry_takes_arrivals() {
        let mut place = Stamped::never(Windows::default());
        let mut exits = Exits::new();
        let mut cycle = |now, given: Option<(i64, Moved<i64>)>| -> Result<_, Fault> {
            let mut out = Evaluation::new(&mut place, now);
            out.expire(&mut exits);
            if let Some((key, change)) = given {
                out.change_timed_entry(key, change, AT, &mut exits)?;
            }
            drop(out);
            let view = In::new(&place, now);
            let changes = view.changes().map(|changes| changes.updated);
            let mut held = view.wholes().unwrap_or_default();
            held.sort();
            Ok((changes, held, exits.wakes.pending))
        };
        let given = |key, value| Some((key, Moved::Given(value)));
        // An input with no arrival makes no entry.
        assert_eq!(
            cycle(1, Some((7, Moved::Kept))).unwrap(),
            (None, vec![], NEVER)
        );
        assert_eq!(
            cycle(2, given(7, 4)).unwrap(),
            (Some(vec![(7, Moved::Given(4))]), vec![(7, vec![4])], 5)
        );
        assert_eq!(
            cycle(3, given(8, 9)).unwrap(),
            (
                Some(vec![(8, Moved::Given(9))]),
                vec![(7, vec![4]), (8, vec![9])],
                5
            )
        );
        // `wholes` has no value where a window is below its minimum, as an empty one is.
        assert_eq!(cycle(5, None).unwrap(), (Some(vec![]), vec![], 6));
        assert_eq!(
            cycle(6, given(7, 5)).unwrap(),
            (Some(vec![(7, Moved::Given(5))]), vec![], 9)
        );
    }
}
