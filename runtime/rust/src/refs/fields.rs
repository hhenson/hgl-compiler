//! CTRL-13, TIME-10. Delivery of selected entries in hand-wired graphs.
//! The resolver's output holds the reader's stamps. The former entry may
//! already have changed or left by the time the resolver runs.

use crate::memory::{In, Out, Stamped, Stored};
use crate::mesh::SnapshotField;
use crate::stored::registered;
use crate::views::{Stamp, Write};
use crate::{Cx, NEVER, Time};

/// Values a resolver can deliver. Scalars are written whole. A record
/// carries a stamp per field, including when the field is another record.
pub trait Selected: Stored + Default {
    /// Deliver a publication or loss. On a change of endpoint every valid
    /// field publishes, even if the source has been quiet (CTRL-13).
    #[doc(hidden)]
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, sample: bool);
}

impl<T: Stored + Copy + Default> Selected for T {
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, _: bool) {
        match source {
            Some(value) => out.write(*value),
            None => out.invalidate(),
        }
    }
}

// A text may own an allocation, so it is no `Copy`.
impl Selected for crate::types::Str {
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, _: bool) {
        match source {
            Some(value) => out.write(value.clone()),
            None => out.invalidate(),
        }
    }
}

// Nullable text is a leaf of composite entries too (`Shape::Nullable(STR)`).
impl Selected for Option<crate::types::Str> {
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, _: bool) {
        match source {
            Some(value) => out.write(value.clone()),
            None => out.invalidate(),
        }
    }
}

/// A small record of like-typed fields in a dictionary entry. For example,
/// a quote with independently valid bid and ask is a `Fields<i64, 2>`.
/// Moving mesh readers require cloneable leaves so that a partial edit
/// can preserve the entire previous record.
pub struct Fields<T, const N: usize> {
    parts: [Stamped<T>; N],
    // END-5. Each stamp already knows the cycle baseline. These stamps
    // remember the start of this evaluation, which can be a later walk.
    entry: [Stamp; N],
    // A partial write starts an evaluation only for the child it touches.
    written: [bool; N],
    revision: u64,
}

registered! {
    @checked [T: Stored, const N: usize] Fields<T, N> { Self { parts, entry, written, revision } }

    // TIME-7, TIME-9, CTRL-13. Rebase every child, including an omitted
    // subtree whose history may be needed on another walk of this cycle.
    fn prepare_write(&mut self, previous: Option<&Self>, now: Time, write: Write) -> bool {
        self.begin(previous, write);
        let mut valid = N == 0;
        for (i, part) in self.parts.iter_mut().enumerate() {
            let old = previous.map(|record| &record.parts[i]);
            let child_write = match write {
                Write::Again => previous.map_or(Write::First, |record| record.child_write(i)),
                _ => write,
            };
            let present = part.stamp() > NEVER;
            valid |= prepare_part(part, present, old, self.entry[i], now, child_write);
        }
        self.written.fill(true);
        valid
    }
}

// CTRL-13. Both resolver delivery and set_field edit a record in place.
// Preserve the reader's stamps, including the baseline of each child.
// Keep this copy private. Clone would opt records into whole-value
// capture, which would republish even the fields that did not change.
impl<T: SnapshotField, const N: usize> SnapshotField for Fields<T, N> {
    fn snapshot_field(&self) -> Self {
        Self {
            parts: self
                .parts
                .each_ref()
                .map(|part| Stamped::with(*part.history(), part.inside().snapshot_field())),
            entry: self.entry,
            written: self.written,
            revision: self.revision,
        }
    }
}

impl<T: Stored + SnapshotField, const N: usize> crate::mesh::Moving for Fields<T, N> {
    const SNAPSHOT: Option<fn(&Self, Time) -> Self> = Some(|record, _| record.snapshot_field());
}

/// TIME-7, END-5. Whole and partial writes use the same evaluation
/// baseline, even when the field itself contains another record.
fn prepare_part<T: Stored>(
    part: &mut Stamped<T>,
    present: bool,
    old: Option<&Stamped<T>>,
    before: Stamp,
    now: Time,
    write: Write,
) -> bool {
    // Visit omitted subtrees too, to retain their pre-cycle history.
    let holds = part
        .inside_mut()
        .prepare_write(old.map(Stamped::inside), now, write);
    *part.history_mut() = if present && holds {
        before.changed(now)
    } else if before.time() > NEVER {
        before.changed(-now)
    } else {
        before
    };
    present && holds
}

impl<T: Default, const N: usize> Default for Fields<T, N> {
    fn default() -> Self {
        Self {
            parts: std::array::from_fn(|_| Stamped::never(T::default())),
            entry: [Stamp::default(); N],
            written: [false; N],
            revision: 0,
        }
    }
}

impl<T, const N: usize> Fields<T, N> {
    fn child_write(&self, index: usize) -> Write {
        if self.written[index] {
            Write::Again
        } else {
            Write::First
        }
    }

    fn begin(&mut self, previous: Option<&Self>, write: Write) {
        let again = match write {
            Write::First => false,
            Write::Again => true,
            Write::Entry(revision) => {
                self.revision = revision;
                previous.is_some_and(|old| old.revision == revision)
            }
        };
        self.entry = match previous {
            None => [Stamp::default(); N],
            Some(old) if again => old.entry,
            Some(old) => old.parts.each_ref().map(|part| *part.history()),
        };
    }
}

impl<T: Stored + Default, const N: usize> Fields<T, N> {
    /// Make an entry for a whole write in this evaluation. An omitted
    /// field has no value.
    pub fn new(cx: &Cx<'_>, values: [Option<T>; N]) -> Self {
        let mut fields = Self::default();
        for (part, value) in fields.parts.iter_mut().zip(values) {
            if let Some(value) = value {
                Out::new(part, cx.now()).write(value);
            }
        }
        fields
    }
}

impl<T: Selected, const N: usize> Selected for Fields<T, N> {
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, sample: bool) {
        let now = out.now();
        let sample = sample || !out.valid();
        for (index, part) in out.inside().parts.iter_mut().enumerate() {
            let next = source.map(|fields| &fields.parts[index]);
            let mut child = Out::new(part, now);
            match next.filter(|place| place.stamp() > NEVER) {
                Some(place) if sample || !child.valid() || place.stamp() == now => {
                    T::deliver(&mut child, Some(place.inside()), sample);
                }
                Some(_) => {}
                // Clear descendants on loss too. A later selection must not
                // remove anything that was lost in an earlier cycle.
                None if child.valid() => T::deliver(&mut child, None, false),
                None => {}
            }
        }
        if source.is_some() && (N == 0 || out.inside().parts.iter().any(|p| p.stamp() > NEVER)) {
            out.publish();
        } else {
            out.invalidate();
        }
    }
}

impl<'c, T, const N: usize> In<'c, Fields<T, N>> {
    /// A field as seen by this reader, including its own stamp (CTRL-2).
    /// An absent record or out-of-range position gives an invalid input.
    pub fn field(self, index: usize) -> In<'c, T> {
        self.value()
            .and_then(|fields| fields.parts.get(index))
            .map_or_else(In::absent, |part| self.part(part))
    }

    /// Fields published this cycle, including all valid fields on a move.
    pub fn updated_fields(self) -> impl Iterator<Item = (usize, In<'c, T>)> {
        (0..N).filter_map(move |index| {
            let field = self.field(index);
            field.modified().then_some((index, field))
        })
    }

    /// CTRL-13. Only fields held before the cycle and absent now count.
    /// This also excludes a field first seen and lost on successive walks.
    pub fn removed_fields(self) -> impl Iterator<Item = usize> {
        (0..N).filter(move |&index| {
            let field = self.field(index);
            field.held_before() && !field.valid()
        })
    }
}

impl<T: Stored + Default, const N: usize> Out<'_, Fields<T, N>> {
    /// Publish one field of a member's result, retaining the other fields
    /// and their timestamps (TIME-7). A loss starts the next record empty.
    pub fn set_field(&mut self, index: usize, value: T) {
        let now = self.now();
        if !self.changed() {
            if !self.valid() {
                // CTRL-13. Discard stale values but keep the child history
                // of a loss on an earlier walk at the same time.
                let mut empty = Fields::default();
                empty.prepare_write(self.previous(), now, Write::First);
                *self.inside() = empty;
            } else {
                let fields = self.inside();
                fields.entry = fields.parts.each_ref().map(|part| *part.history());
                fields.written.fill(false);
            }
        }
        let fields = self.inside();
        let write = fields.child_write(index);
        let mut next = Stamped::never(value);
        let before = fields.entry[index];
        let valid = prepare_part(
            &mut next,
            true,
            Some(&fields.parts[index]),
            before,
            now,
            write,
        );
        fields.parts[index] = next;
        fields.written[index] = true;
        if !valid && !fields.parts.iter().any(|p| p.stamp() > NEVER) {
            self.invalidate();
        } else if valid
            || (0..N).any(|i| {
                fields.written[i]
                    && (fields.parts[i].stamp() > NEVER || fields.entry[i].time() > NEVER)
            })
        {
            self.publish();
        } else {
            // END-5. Only transient fields were written.
            self.take_back();
        }
    }
}

/// Repeated walks and a reader starting in the cycle of a move.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dict;
    use crate::mesh::{InstanceKey, moving_reader};
    use crate::views::Evaluation;

    type Quote = Fields<i64, 2>;

    fn quote(ask: bool) -> Quote {
        let mut q = Quote::default();
        Out::new(&mut q.parts[0], 1).write(1);
        if ask {
            Out::new(&mut q.parts[1], 1).write(9);
        }
        q
    }

    // TIME-7, CTRL-13. A nested quote keeps the quiet ask's stamp
    // when only the bid changes.
    #[test]
    fn nested_snapshot_preserves_a_quiet_field() {
        type Nested = Fields<Quote, 1>;
        let mut record = Nested::default();
        let part = &mut record.parts[0];
        Out::new(part, 1).write(quote(true));
        Out::new(part, 2).set_field(0, 7);
        let snapshot = <Nested as crate::mesh::Moving>::SNAPSHOT.unwrap()(&record, 2);
        let child = In::new(&snapshot.parts[0], 2);
        assert_eq!(child.field(0).value(), Some(&7));
        assert_eq!(child.field(1).value(), Some(&9));
        assert_eq!(child.updated_fields().count(), 1);
        assert_eq!(snapshot.parts[0].inside().parts[1].stamp(), 1);
    }

    struct PublishQuote;

    impl crate::Piece for Box<PublishQuote> {
        const DESC: &'static crate::NodeDesc = crate::common::members::MAP;
        type Consts = ();
        type In = (bool,);
        type Out = Quote;

        fn init(_: &()) -> Result<Self, crate::Fault> {
            Ok(Box::new(PublishQuote))
        }

        fn run(
            &mut self,
            _: &(),
            (ask,): (In<'_, bool>,),
            out: &mut Out<'_, Quote>,
            _: &mut Cx<'_>,
        ) -> Result<(), crate::Fault> {
            out.write(quote(*ask.value().unwrap()));
            Ok(())
        }
    }

    fn quotes(w: &mut crate::Wiring, updates: Vec<(Time, bool)>) -> crate::Wire<Quote> {
        let ask = w.replay(updates);
        w.node::<Box<PublishQuote>>((), (ask,))
    }

    type Book = Dict<i64, Quote>;

    fn book(w: &mut crate::Wiring, updates: Vec<(Time, bool)>) -> crate::Wire<Book> {
        let input = crate::common::keys::play(w, vec![(0, vec![(1_i64, Some(1))])]);
        w.map(
            crate::common::members::MAP,
            crate::Join::Inner,
            (input,),
            |inner, _| quotes(inner, updates),
        )
    }

    fn previous_ask(q: &Quote) -> i64 {
        assert_eq!(q.parts[1].stamp(), 1);
        *q.parts[1].inside()
    }

    // CTRL-13. The former member loses its ask before the moving
    // reader runs. Exercise both whole writes and in-place delivery.
    #[test]
    fn moving_between_quotes_preserves_the_previous_fields() {
        let id = InstanceKey::default();
        for selected in [false, true] {
            let mut host = moving_reader(|_: &Quote, old| old.map_or(0, previous_ask));
            host.wire(
                |w, key| {
                    let updates = vec![(0, true), (1, false)];
                    if selected {
                        let book = book(w, updates);
                        w.select(book, key)
                    } else {
                        quotes(w, updates)
                    }
                },
                |_| Quote::default(),
            );
            host.wire(|w, _| quotes(w, vec![(0, false)]), |_| Quote::default());
            host.cycle(1).unwrap();
            assert_eq!(host.read::<i64>(id, &0), Some((1, Some(&0))));
            assert_eq!(host.cycle(2).unwrap().retained, 1);
            assert_eq!(host.read::<i64>(id, &0), Some((2, Some(&9))));
            let (_, current) = host.read::<Quote>(id, &1).unwrap();
            assert_eq!(current.unwrap().parts[1].stamp(), -2);
            host.end().unwrap();
        }
    }

    // TIME-7, CTRL-13. Move from the whole map while its entry loses
    // the ask. The snapshot must still expose the old quote and stamp.
    #[test]
    fn moving_between_books_preserves_the_previous_quote() {
        fn entry(book: &Book) -> &Quote {
            book.value(book.slots().member(&1).unwrap()).unwrap()
        }

        let id = InstanceKey::default();
        let mut host = moving_reader(|_: &Book, old| old.map_or(0, |b| previous_ask(entry(b))));
        host.wire(
            |w, _| book(w, vec![(0, true), (1, false)]),
            |_| Book::default(),
        );
        host.wire(|w, _| book(w, vec![(0, false)]), |_| Book::default());
        host.cycle(1).unwrap();
        assert_eq!(host.read::<i64>(id, &0), Some((1, Some(&0))));
        assert_eq!(host.cycle(2).unwrap().retained, 1);
        assert_eq!(host.read::<i64>(id, &0), Some((2, Some(&9))));
        let (_, current) = host.read::<Book>(id, &1).unwrap();
        assert_eq!(entry(current.unwrap()).parts[1].stamp(), -2);
        host.end().unwrap();
    }

    /// TIME-9, MAP-10. A record of zero fields is a value. A record
    /// containing only an invalid record is not, but retains membership.
    #[test]
    fn validity_is_recursive_at_the_write_boundary() {
        let mut empty = Stamped::never(Dict::<i64, Fields<i64, 0>>::default());
        Evaluation::new(&mut empty, 1).set(1, Fields::default());
        assert!(In::new(&empty, 1).child(1).modified());

        type Nested = Fields<Quote, 1>;
        let mut book = Stamped::never(Dict::<i64, Nested>::default());
        for (time, valid) in [(1, true), (2, false), (3, false), (4, true)] {
            let mut nested = Nested::default();
            let value = if valid { quote(true) } else { Quote::default() };
            Out::new(&mut nested.parts[0], time).write(value);
            Evaluation::new(&mut book, time).set(1, nested);
            let view = In::new(&book, time);
            let entry = view.get(1).unwrap();
            for (modified, lost) in [
                (view.modified(), view.lost()),
                (entry.modified(), entry.lost()),
            ] {
                assert_eq!(modified, valid);
                assert_eq!(lost, time == 2);
            }
            assert_eq!(view.valid(), valid);
            assert_eq!(entry.valid(), valid);
        }
    }

    /// CTRL-13, END-10. Replacing a payload and retiring a slot must
    /// both retain the field history from before the first walk.
    #[test]
    fn direct_reads_retain_field_history_across_walks() {
        for held in [false, true] {
            for retire in [false, true] {
                let mut book = Stamped::never(Dict::<i64, Quote>::default());
                Evaluation::new(&mut book, 1).set(1, quote(held));
                Evaluation::new(&mut book, 2).set(1, quote(true));
                if retire {
                    Evaluation::new(&mut book, 2).remove(1);
                }
                Evaluation::new(&mut book, 2).set(1, quote(false));
                let direct = In::new(&book, 2).child(1);
                assert!(direct.field(0).held_before());
                assert_eq!(direct.field(1).held_before(), held);
                // The ask was visible on an earlier walk even if absent
                // before the cycle. Only the latter controls removal.
                assert!(direct.field(1).lost());
                assert_eq!(direct.removed_fields().next(), held.then_some(1));
            }
        }
    }

    /// CTRL-13, CTRL-2. The intermediate target has an ask, the last
    /// target has none. Only the first reader may have held it before.
    #[test]
    fn a_second_walk_uses_the_same_cycle_baseline() {
        let both = quote(true);
        let mut bid = Quote::default();
        Out::new(&mut bid.parts[0], 1).write(2);

        for held in [false, true] {
            let mut place = Stamped::never(Quote::default());
            let initial = if held { &both } else { &bid };
            Quote::deliver(&mut Out::new(&mut place, 2), Some(initial), true);
            Quote::deliver(&mut Out::new(&mut place, 3), Some(&both), true);
            Quote::deliver(&mut Out::new(&mut place, 3), Some(&bid), true);

            let here = In::new(&place, 3);
            assert!(here.field(1).lost());
            assert_eq!(here.removed_fields().next(), held.then_some(1));
            assert_eq!(here.updated_fields().count(), 1);
            assert_eq!(here.field(0).value(), Some(&2));
            let starting = In::outside(&place, 3, 3);
            assert_eq!(starting.removed_fields().count(), 0);
            assert_eq!(starting.updated_fields().count(), 1);
        }
    }
}
