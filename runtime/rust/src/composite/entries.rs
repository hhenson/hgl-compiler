//! A composite as the entry of a dictionary (TYPE-9): the parts of it that change
//! apart, and the names that they have in a text.
//!
//! The entry lies in the dictionary's table as an [`InPlace`], whose leaves have
//! stamps of their own. A write gives a [change](EntryParts::Change), which has a
//! [`Moved`] in the place of each leaf:
//!
//! ```text
//! out[k] = Quote(bid: 1.0, ask: 3.0)    Both { first: Given(1.0), rest: Both { first: Given(3.0), .. } }
//! out[k].bid = 2.0                      Both { first: Given(2.0), rest: Both { first: Kept, .. } }
//! ```
//!
//! A leaf is stamped as it is written, and the entry as the evaluation ends. So
//! whoever reads a leaf asks first whether the entry has a value.

use std::any::Any;

use super::{Both, InPlace, Row, Seen, Told};
use crate::collections::{changed, dict_literal, set_literal};
use crate::memory::{Link, Stamped, Stored};
use crate::piece::Reader;
use crate::refs::Selected;
use crate::table::endpoint::{Dict, Key};
use crate::tolerance::Tolerance;
use crate::views::{In, NEVER, Stamp, Time};
use crate::wiring::{Wire, Wiring};

/// What a change does to one leaf of an entry (TYPE-16).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Moved<T> {
    /// Nothing.
    #[default]
    Kept,
    /// It was published with this value.
    Given(T),
    /// It lost its value (TYPE-16i).
    Lost,
}

impl<T: Clone> Moved<T> {
    /// What a struct's change has for the field: the value given, or null (TYPE-16c).
    pub fn update(&self) -> Option<T> {
        match self {
            Moved::Given(value) => Some(value.clone()),
            Moved::Kept | Moved::Lost => None,
        }
    }
}

/// The places of the leaves that `change` takes the value of, in their order (TYPE-16i).
/// `P` is what the entry is made of.
pub fn lost<P: EntryParts>(change: &P::Change) -> Vec<usize> {
    let mut places = Vec::new();
    P::visit(change, 0, &mut |place, given| {
        if !given {
            places.push(place);
        }
    });
    places
}

impl<T> From<Option<T>> for Moved<T> {
    /// A property of a struct's change, which is null where the field has none
    /// (TYPE-16c).
    fn from(given: Option<T>) -> Self {
        given.map_or(Moved::Kept, Moved::Given)
    }
}

/// The names in the text of a composite (`docs/architecture/runner.md`), which its
/// Rust type does not have.
#[derive(Debug)]
pub struct Names {
    /// The type as a record names it: `demo.book::Quote`, `tuple<i64, bool>`.
    pub ty: &'static str,
    /// What it is.
    pub kind: Kind,
    /// Each part, with its name where that is a field. A list has its element, once.
    pub parts: &'static [(&'static str, Names)],
}

/// How the text of a composite is put together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It has no part.
    Scalar,
    /// `Quote(bid: 1.0, ask: 3.0)`
    Struct,
    /// `(1.0, true)`
    Tuple,
    /// `[1.0, 2.0]`
    List,
    /// `{1.0, 2.0}`, in an ordinary value alone.
    Set,
    /// `{"a": 1.0}`, in an ordinary value alone. Its parts are its key and its value.
    Dict,
}

/// A type that stands for the [`Names`] of one HGL type. Generated code has one for
/// each composite result or dictionary of composites that a test records.
pub trait Described: 'static {
    /// The names of an entry.
    const NAMES: &'static Names;
}

/// TIME-7, CTRL-13. Net effects of editing an entry, gathered as its leaves
/// are visited. Only a later walk needs a baseline apart from the stamps.
#[doc(hidden)]
#[derive(Default)]
pub struct Edits<'a> {
    // Fixed outputs borrow the evaluation's stack slots. Dictionary entries
    // keep their own slots across visits instead. An output that is changed once
    // in an evaluation has no slots: each leaf still has its stamp from before.
    pub(super) fixed: Option<(Option<&'a mut [Option<Stamp>]>, &'a mut super::Touched)>,
    pub(crate) valid: bool,
    pub(crate) written: bool,
    pub(crate) walk_written: bool,
    // One slot per leaf on a rewalk. None means untouched in this walk.
    pub(crate) before: Vec<Option<Stamp>>,
    pub(super) index: usize,
}

impl Edits<'_> {
    /// CTRL-13. Save every leaf before a replacement, retaining any
    /// stamps saved by earlier writes on this walk.
    pub(crate) fn replacing<V: Stored>(old: Option<&V>, before: Vec<Option<Stamp>>) -> Self {
        let mut edits = Self {
            before,
            ..Self::default()
        };
        V::remember_parts(old, &mut edits);
        // A following partial write visits the leaves from the start.
        edits.index = 0;
        edits
    }

    // A whole write visits every leaf, including any already edited by part.
    pub(super) fn remember(&mut self, stamp: Stamp) {
        self.before[self.index].get_or_insert(stamp);
        self.index += 1;
    }
}

/// CTRL-13. Which leaves of an entry a copy of it takes, asked of each in order.
#[doc(hidden)]
pub struct Taken<'a> {
    whole: bool,
    now: Time,
    /// On a later walk of one cycle the stamp does not say in which walk a leaf changed.
    /// Each that this walk edited has its stamp from before here.
    edited: Option<std::slice::Iter<'a, Option<Stamp>>>,
}

impl<'a> Taken<'a> {
    /// Each leaf.
    pub(crate) fn whole(now: Time) -> Self {
        Taken {
            whole: true,
            now,
            edited: None,
        }
    }

    /// Those that were published or lost at `now`, and where the entry was `edited` by a
    /// later walk, in that walk.
    pub(crate) fn changed(now: Time, edited: Option<&'a [Option<Stamp>]>) -> Self {
        Taken {
            whole: false,
            now,
            edited: edited.map(<[_]>::iter),
        }
    }

    /// Whether it takes the next leaf, which has the stamp `time`.
    pub(super) fn leaf(&mut self, time: Time) -> bool {
        let edited = self.edited.as_mut().map(|leaves| leaves.next());
        // A node can report each leaf where it changed one. The others have older stamps.
        let edited = edited.is_none_or(|before| before.is_some_and(Option::is_some));
        self.whole || (edited && (time == self.now || time == -self.now))
    }
}

/// What the parts of a dictionary's entry are to the engine, beside what those of
/// any composite are. A comparison and a trace need more of the plain value.
pub trait EntryParts: super::SnapshotParts<Value: Told + Stored> {
    /// What happened to each of them.
    type Change: Clone + Default + PartialEq + Stored;
    /// Whether a window of a duration is among them, which changes with time (END-9). A
    /// change of nothing takes out of each what is too old by then.
    const TIMED: bool = false;

    /// END-9. When the next value leaves a window among them.
    #[doc(hidden)]
    fn next_exit(&self) -> Option<Time> {
        None
    }

    /// The change that publishes each part of `value`.
    fn given(value: Self::Value) -> Self::Change;
    /// END-11. Invalidate every leaf of this part.
    fn removed() -> Self::Change;
    /// TYPE-16i. Makes `change` take away the field or the position at `place`, which there
    /// is.
    fn take_part(_change: &mut Self::Change, _place: usize) {
        unreachable!("a scalar has no part")
    }
    /// END-4. Visit the leaves a change would give or take away before
    /// applying any of it. The flag is true for a write.
    #[doc(hidden)]
    fn visit(change: &Self::Change, first: usize, show: &mut dyn FnMut(usize, bool));
    /// What a reader of the parts finds in this cycle: which were published, and
    /// which lost the value that they had before it.
    fn moved(views: &Self::Views<'_>) -> Self::Change;
    /// TYPE-16i, END-3. The same of a part of something larger. One that lost its last value
    /// is removed whole, with what it never held: who applies the change may hold that.
    #[doc(hidden)]
    fn moved_part(views: &Self::Views<'_>) -> Self::Change {
        let change = Self::moved(views);
        let mut lost = false;
        if !views.valid() {
            Self::visit(&change, 0, &mut |_, given| lost |= !given);
        }
        if lost { Self::removed() } else { change }
    }
    /// TIME-3, END-4. The same for this walk alone: what each part of an input published or
    /// lost in it, or in the cycle where that has had no other walk.
    #[doc(hidden)]
    fn published(
        links: &Self::Links,
        views: &Self::Views<'_>,
        reader: Reader<'_, '_>,
    ) -> Self::Change;
    /// TIME-7. A forwarded input has no delta on a silent cycle or
    /// when it loses its last valid part.
    fn forwarded(views: &Self::Views<'_>) -> Self::Change {
        if super::modified(views) {
            Self::moved(views)
        } else {
            Self::Change::default()
        }
    }
    /// CTRL-13. What a copy of these parts is given of them: those that `taken` takes.
    #[doc(hidden)]
    fn passed(&self, taken: &mut Taken<'_>) -> Self::Change;
    /// TYPE-16i. Append one validity bit per leaf, in the order of the change.
    #[doc(hidden)]
    fn validity(views: &Self::Views<'_>, bits: &mut Vec<bool>);
    /// The whole, or `None` where a part that is not optional has no value (TIME-1).
    fn read(views: &Self::Views<'_>) -> Option<Self::Value> {
        views.complete().then(|| Self::taken(views))
    }
    /// The value of each part, which the caller knows to have one or to be optional.
    #[doc(hidden)]
    fn taken(views: &Self::Views<'_>) -> Self::Value;

    /// Parts with no value, after those of `previous`: each that had one loses it at
    /// `now` (TIME-7, CTRL-13).
    #[doc(hidden)]
    fn emptied(previous: Option<&Self>, now: Time) -> Self;
    /// Applies a change at `now`. Gives whether it did anything: a part with no value
    /// has none to lose (TYPE-16h).
    #[doc(hidden)]
    fn change(&mut self, change: Self::Change, now: Time, edits: &mut Edits) -> bool;
    /// Whether a change gives any part a value (TIME-7).
    #[doc(hidden)]
    fn gives(change: &Self::Change) -> bool;
    /// The views of `parts` that a reader has who sees the entry as `entry`. Without
    /// parts each is that of what is not there.
    #[doc(hidden)]
    fn views<'c, V>(parts: Option<&'c Self>, entry: In<'c, V>) -> Self::Views<'c>;
    /// The leaf that has `nth` before it, a `Stamped` value. It counts `nth` down.
    #[doc(hidden)]
    fn leaf(&self, nth: &mut u32) -> Option<&dyn Any>;
    /// Adds a node for each leaf, in order, that follows it in the entry of a key.
    /// `W` is the whole entry, and `nth` the number of the first leaf in it.
    #[doc(hidden)]
    fn select<K: Key, W: EntryParts>(
        wiring: &mut Wiring,
        on: (Wire<Dict<K, InPlace<W>>>, Wire<K>),
        nth: &mut u32,
    );
    /// The same for the entry that a member of a `map` has of its own.
    #[doc(hidden)]
    fn follow<W: EntryParts>(wiring: &mut Wiring, entry: Wire<InPlace<W>>, nth: &mut u32);

    /// TST-4. Whether a change is the one expected, each number `within` the tolerance.
    /// Which parts it gives and takes away is exact.
    #[doc(hidden)]
    fn close_change(
        seen: &Self::Change,
        expected: &Self::Change,
        names: &Names,
        within: &mut Tolerance,
    ) -> bool;
    /// The same of the members of a struct or a tuple, this one's and those after it.
    #[doc(hidden)]
    fn close_members(
        _: &Self::Change,
        _: &Self::Change,
        _: &[(&'static str, Names)],
        _: &mut Tolerance,
    ) -> bool {
        true
    }
    /// The text of a change of it, where that gives any part a value.
    #[doc(hidden)]
    fn change_text(change: &Self::Change, names: &Names) -> Moved<String> {
        Self::describe_change(change, names, false, &[])
    }
    /// TYPE-16i. A recorded result supplies leaf validity for a partial value.
    /// An expectation or a dictionary edit has no such views.
    #[doc(hidden)]
    fn describe_change(
        change: &Self::Change,
        names: &Names,
        root: bool,
        valid: &[bool],
    ) -> Moved<String>;
    /// The texts of the changes of the members of a struct or a tuple, this one's and those
    /// after it.
    #[doc(hidden)]
    fn member_changes(
        _: &Self::Change,
        _: &[(&'static str, Names)],
        _: &[bool],
        _: &mut Vec<Moved<String>>,
    ) {
    }
}

/// The leaf that comes after `previous` with no value. One that had a value loses it at
/// `now` (TIME-7, CTRL-13).
pub(super) fn emptied_leaf<T: Stored + Default>(
    previous: Option<&Stamped<T>>,
    now: Time,
) -> Stamped<T> {
    let before = previous.map_or_else(Stamp::default, |part| *part.history());
    let after = if before.time() > NEVER {
        before.changed(-now)
    } else {
        before
    };
    Stamped::with(after, T::default())
}

impl<T> Stamped<T> {
    /// Stamps a leaf whose value is written already, in its turn among the leaves of
    /// `edits`. `time` is `now` where it was published, that negated where it lost its
    /// value, and `None` where nothing happened to it. Gives whether anything did.
    pub(super) fn stamp_leaf(&mut self, time: Option<Time>, now: Time, edits: &mut Edits) -> bool {
        // CTRL-13. A later walk may lose a value given earlier in this
        // cycle, or start with a loss that a cancelled write must preserve.
        let previous = *self.history();
        let mut baseline = None;
        if let Some((before, touched)) = &mut edits.fixed {
            // END-5. The first edit saves this walk's stamp. Giving then
            // clearing an absent field restores even an earlier walk's loss.
            let index = edits.index;
            edits.index += 1;
            if let Some(time) = time {
                let start = match before {
                    Some(before) => *before[index].get_or_insert(previous),
                    None => previous,
                };
                let net = time > NEVER || start.time() > NEVER;
                *self.history_mut() = if net { previous.changed(time) } else { start };
                touched.set(index, net);
            }
            edits.valid |= self.stamp() > NEVER;
            return time.is_some();
        }
        if let Some(before) = edits.before.get_mut(edits.index) {
            if time.is_some() {
                before.get_or_insert(previous);
            }
            baseline = *before;
            edits.index += 1;
        }
        if let Some(time) = time {
            // END-5, CTRL-13. A recreated key starts the walk empty, but
            // its leaves still carry the cycle history. Only cancel a loss
            // when neither the cycle nor this walk started with the field.
            let cancelled = time < NEVER
                && !previous.held_before(now)
                && baseline.is_none_or(|start| start.time() <= NEVER);
            *self.history_mut() = if cancelled {
                baseline.unwrap_or_default()
            } else {
                previous.changed(time)
            };
        }
        // END-5. Include surviving edits of earlier writes, even on a Kept
        // leaf. A loss counts only if there was a value to lose at the start.
        let valid = self.stamp() > NEVER;
        edits.valid |= valid;
        edits.written |=
            self.stamp() == now || (self.stamp() == -now && self.history().held_before(now));
        edits.walk_written |= baseline.is_some_and(|start| valid || start.time() > NEVER);
        time.is_some()
    }
}

impl<T: Selected + Told + PartialEq> EntryParts for Stamped<T> {
    type Change = Moved<T>;

    fn visit(change: &Self::Change, first: usize, show: &mut dyn FnMut(usize, bool)) {
        match change {
            Moved::Given(_) => show(first, true),
            Moved::Lost => show(first, false),
            Moved::Kept => {}
        }
    }

    fn removed() -> Self::Change {
        Moved::Lost
    }

    fn given(value: T) -> Moved<T> {
        Moved::Given(value)
    }

    fn moved(view: &In<'_, T>) -> Moved<T> {
        match view.value() {
            Some(value) if view.modified() => Moved::Given(value.clone()),
            None if view.held_before() => Moved::Lost,
            _ => Moved::Kept,
        }
    }

    fn published(link: &Link<T>, view: &In<'_, T>, reader: Reader<'_, '_>) -> Moved<T> {
        if reader.woke(*link, *view) {
            view.value().cloned().map_or(Moved::Lost, Moved::Given)
        } else {
            Moved::Kept
        }
    }

    fn passed(&self, taken: &mut Taken<'_>) -> Moved<T> {
        if !taken.leaf(self.stamp()) {
            Moved::Kept
        } else if self.stamp() > NEVER {
            Moved::Given(self.inside().clone())
        } else {
            Moved::Lost
        }
    }

    fn validity(view: &In<'_, T>, bits: &mut Vec<bool>) {
        bits.push(view.valid());
    }

    // TIME-1. The default of an optional part is its null.
    fn taken(view: &In<'_, T>) -> T {
        view.value().cloned().unwrap_or_default()
    }

    fn emptied(previous: Option<&Self>, now: Time) -> Self {
        emptied_leaf(previous, now)
    }

    fn change(&mut self, change: Moved<T>, now: Time, edits: &mut Edits) -> bool {
        let held = self.stamp() > NEVER;
        let time = match change {
            Moved::Given(value) => {
                *self.inside_mut() = value;
                Some(now)
            }
            Moved::Lost if held => Some(-now),
            Moved::Lost | Moved::Kept => None,
        };
        self.stamp_leaf(time, now, edits)
    }

    fn gives(change: &Moved<T>) -> bool {
        matches!(change, Moved::Given(_))
    }

    fn views<'c, V>(part: Option<&'c Self>, entry: In<'c, V>) -> In<'c, T> {
        part.map_or_else(In::absent, |part| entry.part(part))
    }

    fn leaf(&self, nth: &mut u32) -> Option<&dyn Any> {
        if *nth == 0 {
            return Some(self);
        }
        *nth -= 1;
        None
    }

    fn select<K: Key, W: EntryParts>(
        wiring: &mut Wiring,
        on: (Wire<Dict<K, InPlace<W>>>, Wire<K>),
        nth: &mut u32,
    ) {
        wiring.select_leaf::<K, W, T>(on, *nth);
        *nth += 1;
    }

    fn follow<W: EntryParts>(wiring: &mut Wiring, entry: Wire<InPlace<W>>, nth: &mut u32) {
        wiring.own_leaf::<W, T>(entry, *nth);
        *nth += 1;
    }

    fn close_change(
        seen: &Moved<T>,
        expected: &Moved<T>,
        names: &Names,
        within: &mut Tolerance,
    ) -> bool {
        match (seen, expected) {
            (Moved::Given(seen), Moved::Given(expected)) => seen.near(expected, names, within),
            _ => seen == expected,
        }
    }

    fn describe_change(change: &Moved<T>, names: &Names, _: bool, _: &[bool]) -> Moved<String> {
        match change {
            Moved::Kept => Moved::Kept,
            // TYPE-16g. The change of a nullable has its value, and none for a null.
            Moved::Given(value) if T::OPTIONAL => Moved::Given(if *value == T::default() {
                format!("delta<{}>()", names.ty)
            } else {
                let text = value.told(names);
                format!("delta<{}>(value: {text})", names.ty)
            }),
            Moved::Given(value) => Moved::Given(value.told(names)),
            Moved::Lost => Moved::Lost,
        }
    }
}

/// The end of the parts.
impl EntryParts for () {
    type Change = ();

    fn visit((): &(), _: usize, _: &mut dyn FnMut(usize, bool)) {}

    fn removed() -> Self::Change {}

    fn given((): ()) -> Self::Change {}

    fn moved((): &()) -> Self::Change {}

    fn published((): &(), (): &(), _: Reader<'_, '_>) -> Self::Change {}

    fn passed(&self, _: &mut Taken<'_>) -> Self::Change {}

    fn validity((): &(), _: &mut Vec<bool>) {}

    fn taken((): &()) -> Self::Value {}

    fn emptied(_: Option<&Self>, _: Time) -> Self {}

    fn change(&mut self, (): (), _: Time, _: &mut Edits) -> bool {
        false
    }

    fn gives((): &()) -> bool {
        false
    }

    fn views<'c, V>(_: Option<&'c Self>, _: In<'c, V>) -> Self::Views<'c> {}

    fn leaf(&self, _: &mut u32) -> Option<&dyn Any> {
        None
    }

    fn select<K: Key, W: EntryParts>(
        _: &mut Wiring,
        _: (Wire<Dict<K, InPlace<W>>>, Wire<K>),
        _: &mut u32,
    ) {
    }

    fn follow<W: EntryParts>(_: &mut Wiring, _: Wire<InPlace<W>>, _: &mut u32) {}

    fn close_change((): &(), (): &(), _: &Names, _: &mut Tolerance) -> bool {
        true
    }

    fn describe_change((): &(), _: &Names, _: bool, _: &[bool]) -> Moved<String> {
        Moved::Kept
    }
}

impl<A: EntryParts, B: EntryParts> EntryParts for Both<A, B> {
    type Change = Both<A::Change, B::Change>;
    const TIMED: bool = A::TIMED || B::TIMED;

    fn next_exit(&self) -> Option<Time> {
        let exits = [self.first.next_exit(), self.rest.next_exit()];
        exits.into_iter().flatten().min()
    }

    fn visit(change: &Self::Change, first: usize, show: &mut dyn FnMut(usize, bool)) {
        A::visit(&change.first, first, show);
        B::visit(&change.rest, first + A::LEAVES as usize, show);
    }

    fn removed() -> Self::Change {
        Both {
            first: A::removed(),
            rest: B::removed(),
        }
    }

    fn take_part(change: &mut Self::Change, place: usize) {
        match place.checked_sub(1) {
            None => change.first = A::removed(),
            Some(after) => B::take_part(&mut change.rest, after),
        }
    }

    fn given(value: Self::Value) -> Self::Change {
        Both {
            first: A::given(value.first),
            rest: B::given(value.rest),
        }
    }

    fn moved(views: &Self::Views<'_>) -> Self::Change {
        Both {
            first: A::moved_part(&views.first),
            rest: B::moved(&views.rest),
        }
    }

    fn published(
        links: &Self::Links,
        views: &Self::Views<'_>,
        reader: Reader<'_, '_>,
    ) -> Self::Change {
        Both {
            first: A::published(&links.first, &views.first, reader),
            rest: B::published(&links.rest, &views.rest, reader),
        }
    }

    fn passed(&self, taken: &mut Taken<'_>) -> Self::Change {
        Both {
            first: self.first.passed(taken),
            rest: self.rest.passed(taken),
        }
    }

    fn validity(views: &Self::Views<'_>, bits: &mut Vec<bool>) {
        A::validity(&views.first, bits);
        B::validity(&views.rest, bits);
    }

    fn taken(views: &Self::Views<'_>) -> Self::Value {
        Both {
            first: A::taken(&views.first),
            rest: B::taken(&views.rest),
        }
    }

    fn emptied(previous: Option<&Self>, now: Time) -> Self {
        Both {
            first: A::emptied(previous.map(|both| &both.first), now),
            rest: B::emptied(previous.map(|both| &both.rest), now),
        }
    }

    fn change(&mut self, change: Self::Change, now: Time, edits: &mut Edits) -> bool {
        // Each is applied, whatever the other did.
        let first = self.first.change(change.first, now, edits);
        let rest = self.rest.change(change.rest, now, edits);
        first || rest
    }

    fn gives(change: &Self::Change) -> bool {
        A::gives(&change.first) || B::gives(&change.rest)
    }

    fn views<'c, V>(parts: Option<&'c Self>, entry: In<'c, V>) -> Self::Views<'c> {
        Both {
            first: A::views(parts.map(|both| &both.first), entry),
            rest: B::views(parts.map(|both| &both.rest), entry),
        }
    }

    fn leaf(&self, nth: &mut u32) -> Option<&dyn Any> {
        match self.first.leaf(nth) {
            Some(leaf) => Some(leaf),
            None => self.rest.leaf(nth),
        }
    }

    fn select<K: Key, W: EntryParts>(
        wiring: &mut Wiring,
        on: (Wire<Dict<K, InPlace<W>>>, Wire<K>),
        nth: &mut u32,
    ) {
        A::select(wiring, on, nth);
        B::select(wiring, on, nth);
    }

    fn follow<W: EntryParts>(wiring: &mut Wiring, entry: Wire<InPlace<W>>, nth: &mut u32) {
        A::follow(wiring, entry, nth);
        B::follow(wiring, entry, nth);
    }

    fn close_change(
        seen: &Self::Change,
        expected: &Self::Change,
        names: &Names,
        within: &mut Tolerance,
    ) -> bool {
        Self::close_members(seen, expected, names.parts, within)
    }

    fn close_members(
        seen: &Self::Change,
        expected: &Self::Change,
        names: &[(&'static str, Names)],
        within: &mut Tolerance,
    ) -> bool {
        names.split_first().is_none_or(|((_, first), rest)| {
            A::close_change(&seen.first, &expected.first, first, within)
                && B::close_members(&seen.rest, &expected.rest, rest, within)
        })
    }

    fn describe_change(
        change: &Self::Change,
        names: &Names,
        root: bool,
        valid: &[bool],
    ) -> Moved<String> {
        let mut texts = Vec::with_capacity(names.parts.len());
        Self::member_changes(change, names.parts, valid, &mut texts);
        if !root && let Some(whole) = moved_whole(&texts, valid) {
            return whole;
        }
        let mut properties = Vec::new();
        if names.kind == Kind::Struct {
            let mut removed = Vec::new();
            for ((name, _), text) in names.parts.iter().zip(&texts) {
                match text {
                    Moved::Given(text) => properties.push(format!("{name}: {text}")),
                    Moved::Lost => removed.push(format!("{name:?}")),
                    Moved::Kept => {}
                }
            }
            if !removed.is_empty() {
                // A set is in the order of its texts.
                removed.sort_unstable();
                properties.push(format!("removed: {}", set_literal(&removed)));
            }
        } else {
            // FMT-5. An empty or removal-only tuple omits updated.
            if texts.iter().any(|part| matches!(part, Moved::Given(_))) {
                let updated: Vec<_> = texts
                    .iter()
                    .map(|text| match text {
                        Moved::Given(text) => text.clone(),
                        Moved::Kept | Moved::Lost => "null".to_owned(),
                    })
                    .collect();
                properties.push(format!("updated: {}", tuple_text(&updated)));
            }
            if texts.contains(&Moved::Lost) {
                properties.push(format!("removed: {}", lost_positions(&texts)));
            }
        }
        Moved::Given(format!("delta<{}>({})", names.ty, properties.join(", ")))
    }

    fn member_changes(
        change: &Self::Change,
        names: &[(&'static str, Names)],
        valid: &[bool],
        texts: &mut Vec<Moved<String>>,
    ) {
        if let Some(((_, first), rest)) = names.split_first() {
            let (head, tail) = valid
                .split_at_checked(A::LEAVES as usize)
                .unwrap_or_default();
            texts.push(A::describe_change(&change.first, first, false, head));
            B::member_changes(&change.rest, rest, tail, texts);
        }
    }
}

impl<P: EntryParts, const N: usize> EntryParts for Row<P, N> {
    type Change = Row<P::Change, N>;
    const TIMED: bool = P::TIMED;

    fn next_exit(&self) -> Option<Time> {
        self.0.iter().filter_map(P::next_exit).min()
    }

    fn visit(change: &Self::Change, first: usize, show: &mut dyn FnMut(usize, bool)) {
        for (nth, element) in change.0.iter().enumerate() {
            P::visit(element, first + nth * P::LEAVES as usize, show);
        }
    }

    fn removed() -> Self::Change {
        Row(std::array::from_fn(|_| P::removed()))
    }

    fn take_part(change: &mut Self::Change, place: usize) {
        change.0[place] = P::removed();
    }

    fn given(value: Self::Value) -> Self::Change {
        Row(value.0.map(P::given))
    }

    fn moved(views: &Self::Views<'_>) -> Self::Change {
        Row(std::array::from_fn(|nth| P::moved_part(&views[nth])))
    }

    fn published(
        links: &Self::Links,
        views: &Self::Views<'_>,
        reader: Reader<'_, '_>,
    ) -> Self::Change {
        Row(std::array::from_fn(|nth| {
            P::published(&links[nth], &views[nth], reader)
        }))
    }

    fn passed(&self, taken: &mut Taken<'_>) -> Self::Change {
        Row(self.0.each_ref().map(|part| part.passed(taken)))
    }

    fn validity(views: &Self::Views<'_>, bits: &mut Vec<bool>) {
        for view in views {
            P::validity(view, bits);
        }
    }

    fn taken(views: &Self::Views<'_>) -> Self::Value {
        Row(std::array::from_fn(|nth| P::taken(&views[nth])))
    }

    fn emptied(previous: Option<&Self>, now: Time) -> Self {
        Row(std::array::from_fn(|nth| {
            P::emptied(previous.map(|row| &row.0[nth]), now)
        }))
    }

    fn change(&mut self, change: Self::Change, now: Time, edits: &mut Edits) -> bool {
        let mut changed = false;
        for (part, change) in self.0.iter_mut().zip(change.0) {
            changed |= part.change(change, now, edits);
        }
        changed
    }

    fn gives(change: &Self::Change) -> bool {
        change.0.iter().any(P::gives)
    }

    fn views<'c, V>(parts: Option<&'c Self>, entry: In<'c, V>) -> Self::Views<'c> {
        std::array::from_fn(|nth| P::views(parts.map(|row| &row.0[nth]), entry))
    }

    fn leaf(&self, nth: &mut u32) -> Option<&dyn Any> {
        self.0.iter().find_map(|part| part.leaf(nth))
    }

    fn select<K: Key, W: EntryParts>(
        wiring: &mut Wiring,
        on: (Wire<Dict<K, InPlace<W>>>, Wire<K>),
        nth: &mut u32,
    ) {
        for _ in 0..N {
            P::select(wiring, on, nth);
        }
    }

    fn follow<W: EntryParts>(wiring: &mut Wiring, entry: Wire<InPlace<W>>, nth: &mut u32) {
        for _ in 0..N {
            P::follow(wiring, entry, nth);
        }
    }

    fn close_change(
        seen: &Self::Change,
        expected: &Self::Change,
        names: &Names,
        within: &mut Tolerance,
    ) -> bool {
        let mut pairs = seen.0.iter().zip(&expected.0);
        pairs.all(|(seen, expected)| P::close_change(seen, expected, element(names), within))
    }

    fn describe_change(
        change: &Self::Change,
        names: &Names,
        root: bool,
        valid: &[bool],
    ) -> Moved<String> {
        let parts = change.0.iter();
        let texts: Vec<_> = parts
            .enumerate()
            .map(|(index, part)| {
                let width = P::LEAVES as usize;
                let bits = valid
                    .get(index * width..(index + 1) * width)
                    .unwrap_or_default();
                P::describe_change(part, element(names), false, bits)
            })
            .collect();
        if !root && let Some(whole) = moved_whole(&texts, valid) {
            return whole;
        }
        let updated = texts.iter().enumerate();
        let updated: Vec<_> = updated
            .filter_map(|(nth, text)| match text {
                Moved::Given(text) => Some(format!("{nth}: {text}")),
                Moved::Kept | Moved::Lost => None,
            })
            .collect();
        let updated = (!updated.is_empty()).then(|| dict_literal(&updated));
        let removed = texts.contains(&Moved::Lost);
        let removed = removed.then(|| lost_positions(&texts));
        let properties = changed([("updated", updated), ("removed", removed)]);
        Moved::Given(format!("delta<{}>({properties})", names.ty))
    }
}

/// The names of the element of a list.
pub(super) fn element(names: &Names) -> &Names {
    let (_, element) = names.parts.first().expect("a list names its element");
    element
}

/// TYPE-16i. A loss removes the child only if no sibling inside it is
/// still valid. A quiet child with a held value still has no update.
fn moved_whole(parts: &[Moved<String>], valid: &[bool]) -> Option<Moved<String>> {
    if parts.iter().any(|part| matches!(part, Moved::Given(_))) {
        None
    } else if parts.contains(&Moved::Lost) {
        (!valid.contains(&true)).then_some(Moved::Lost)
    } else {
        Some(Moved::Kept)
    }
}

/// `demo.book::Quote(bid: 1.0, ask: 3.0)`, of the `texts` of its fields.
pub(super) fn struct_text(names: &Names, texts: Vec<String>) -> String {
    let fields = names.parts.iter().zip(texts);
    let fields: Vec<_> = fields
        .map(|((name, _), text)| format!("{name}: {text}"))
        .collect();
    format!("{}({})", names.ty, fields.join(", "))
}

/// `(1, "a")`, and `(1,)` for one alone (EXPR-8).
pub(super) fn tuple_text(texts: &[String]) -> String {
    let comma = if texts.len() == 1 { "," } else { "" };
    format!("({}{comma})", texts.join(", "))
}

/// The set of the positions that lost their value, in the order of their numbers.
fn lost_positions(texts: &[Moved<String>]) -> String {
    let texts = texts.iter().enumerate();
    let lost = texts.filter(|(_, text)| **text == Moved::Lost);
    let lost: Vec<_> = lost.map(|(nth, _)| nth.to_string()).collect();
    set_literal(&lost)
}
