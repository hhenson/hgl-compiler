//! What a selection holds of its branch's result (CTRL-13).
//!
//! ```text
//! the branch's outputs --[retain, after each walk]--> the output of the host
//! ```
//!
//! The host has a copy, so no reader looks into the branch, whose frame goes as it
//! stops. In the walk in which a branch starts all of its result is copied, and what
//! this does not hold is taken away: a reader finds the difference from what the
//! connection held before, and nothing of the branch that was left. In a later walk
//! only what the branch published or lost is copied.

use std::any::Any;

use super::*;
use crate::beyond::{self, Beyond, Reach, Seen};
use crate::composite::{Both, EntryParts, InPlace, Placed, Row, Touched};
use crate::keep::After;
use crate::memory::Spot;
use crate::table::endpoint::Key;
use crate::table::set::Set;
use crate::whole::Gave;
use crate::wiring::{Connection, Sources};
use crate::{CapturedError, Dict, In, Outcome};

/// What one walk changed in the host's output. It is `pub` only because
/// [`BranchResult`] names it.
pub struct Told {
    pub(crate) news: News,
    /// Where the parts lie that changed, for a graph that is walked again at this time
    /// (TIME-3). Without `lists` nobody asks.
    pub(crate) parts: Vec<u32>,
    lists: bool,
    /// Which leaves changed, by number. Only the host of a `capture` asks: see
    /// [`touching`](Self::touching).
    pub(crate) touched: Option<Touched>,
    /// The number of the leaf that comes next, in the order of [`Placed`].
    next: usize,
    /// Whether a part was published, and not only lost.
    ticked: bool,
}

impl Told {
    pub(crate) fn new(lists: bool) -> Self {
        Told {
            news: News::None,
            parts: Vec::new(),
            lists,
            touched: None,
            next: 0,
            ticked: false,
        }
    }

    /// The same, and it collects the leaves that change.
    pub(crate) fn touching(lists: bool) -> Self {
        Told {
            touched: Some(Touched::default()),
            ..Told::new(lists)
        }
    }

    /// The number of the leaf that is visited now. Each is visited once, in order.
    fn leaf(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }

    fn part(&mut self, leaf: usize, offset: u32, ticked: bool) {
        if let Some(touched) = &mut self.touched {
            touched.set(leaf, true);
        }
        self.news = News::Value;
        self.ticked |= ticked;
        if self.lists {
            self.parts.push(offset);
        }
    }
}

/// The output by which a selection gives its branch's result: a scalar or a nullable
/// one, an `atomic` composite, a set or a dictionary, or a composite with its parts in
/// place. The engine alone implements it.
pub trait BranchResult: Stored + Default {
    /// Where the result lies in the branch.
    #[doc(hidden)]
    type Links: 'static + Send + Sync;
    /// What each leaf of it observes outside the branch (ERR-8.5).
    #[doc(hidden)]
    type Held: 'static + Send + Sync;
    /// Whether readers hear of keys that come or go without a value (MAP-10).
    #[doc(hidden)]
    const KEYS: bool = false;
    /// Whether its parts are published apart (TYPE-5).
    #[doc(hidden)]
    const PARTS: bool = false;

    #[doc(hidden)]
    fn link(from: &mut Sources<'_>) -> Self::Links;
    /// Whether anything happened to the result on this walk, and whether it has a value.
    /// A `capture` asks before it lets go of what it holds (ERR-8.5).
    #[doc(hidden)]
    fn told(links: &Self::Links, gave: &Gave<'_>) -> (bool, bool);
    /// Copies what the branch did in the walk that ended. `at` is where `out` lies, and
    /// `kept` is who wants what a leaf of it held before (CTRL-13).
    #[doc(hidden)]
    fn retain<W: Keeps>(
        links: &Self::Links,
        gave: &Gave<'_>,
        at: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
        kept: W,
    );
    /// Takes the value away, as no branch is selected (CTRL-2).
    #[doc(hidden)]
    fn vacate(at: Link<Self>, out: &mut Out<'_, Self>, told: &mut Told);
    /// Finds what each leaf observes outside the graph that is about to end.
    #[doc(hidden)]
    fn reach(links: &Self::Links, from: &mut Reach<'_>) -> Self::Held;
    /// Tells who asks for the leaf at the offset `output` what that observes. `at` is where
    /// the output of the host lies.
    #[doc(hidden)]
    fn give(held: &Self::Held, at: Link<Self>, output: u32, into: &mut dyn Any);
    /// The same of a graph that lives: [`reach`](Self::reach) for that leaf alone, as each
    /// of the graphs around asks for one after the other.
    #[doc(hidden)]
    fn seek(
        links: &Self::Links,
        from: &mut Reach<'_>,
        at: Link<Self>,
        output: u32,
        into: &mut dyn Any,
    );
    /// ERR-8.5. Copies what the endpoints in `held` published or lost on this walk, but
    /// for a leaf whose news [`retain`](Self::retain) gave already.
    #[doc(hidden)]
    fn follow<W: Keeps>(
        held: &Self::Held,
        seen: &Seen<'_, '_>,
        at: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
        kept: W,
    );
}

/// A result that is one output of the branch, and that one node outside it gives.
pub trait Single: Stored + Default {
    /// See [`BranchResult::KEYS`].
    #[doc(hidden)]
    const HAS_KEYS: bool = false;
    /// Copies what `input` published or lost, or all of it where the branch is `entering`.
    /// Gives whether only keys changed.
    #[doc(hidden)]
    fn copy(input: In<'_, Self>, ticked: bool, entering: bool, out: &mut Out<'_, Self>) -> bool;
    /// Takes the value away, and gives the same.
    #[doc(hidden)]
    fn lose(out: &mut Out<'_, Self>) -> bool {
        out.invalidate();
        false
    }
}

/// What the readers of a [`Single`] hear, which changed only its keys if `keyed`.
fn heard<V: Single>(out: &Out<'_, V>, keyed: bool) -> News {
    if out.changed() {
        News::Value
    } else if keyed {
        News::Keys
    } else {
        News::None
    }
}

impl<V: Single> BranchResult for V {
    type Links = Link<Self>;
    type Held = Beyond<Self>;
    const KEYS: bool = V::HAS_KEYS;

    fn link(from: &mut Sources<'_>) -> Link<Self> {
        from.next()
    }

    fn told(link: &Link<Self>, gave: &Gave<'_>) -> (bool, bool) {
        let (input, news) = gave.of(*link);
        (news != News::None, input.valid())
    }

    fn retain<W: Keeps>(
        link: &Link<Self>,
        gave: &Gave<'_>,
        _: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
        kept: W,
    ) {
        let (input, news) = gave.of(*link);
        // Entry and a simultaneous publication are one tick.
        if gave.first || news != News::None {
            let keyed = V::copy(input, news == News::Value, gave.first, out);
            told.news = heard(out, keyed);
        }
    }

    fn vacate(_: Link<Self>, out: &mut Out<'_, Self>, told: &mut Told) {
        let keyed = V::lose(out);
        told.news = heard(out, keyed);
    }

    fn reach(link: &Link<Self>, from: &mut Reach<'_>) -> Beyond<Self> {
        from.of(*link)
    }

    fn give(held: &Beyond<Self>, at: Link<Self>, output: u32, into: &mut dyn Any) {
        if at.offset() == output {
            beyond::tell(held.as_ref().and_then(|held| held.again()), into);
        }
    }

    fn seek(
        link: &Link<Self>,
        from: &mut Reach<'_>,
        at: Link<Self>,
        output: u32,
        into: &mut dyn Any,
    ) {
        if at.offset() == output {
            beyond::tell(from.of(*link), into);
        }
    }

    fn follow<W: Keeps>(
        held: &Beyond<Self>,
        seen: &Seen<'_, '_>,
        _: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
        kept: W,
    ) {
        let Some(held) = held.as_ref().filter(|_| told.news == News::None) else {
            return;
        };
        let (input, news) = held.look(seen);
        // END-10. Nobody is told of an entry that left.
        if news != News::None || (out.valid() && !input.valid()) {
            let keyed = V::copy(input, news == News::Value, false, out);
            told.news = heard(out, keyed);
        }
    }
}

/// Implements [`Single`] for types that are published whole.
macro_rules! wholes {
    ($([$($of:tt)*] $ty:ty),* $(,)?) => {$(
        impl<$($of)*> Single for $ty {
            fn copy(input: In<'_, Self>, _: bool, _: bool, out: &mut Out<'_, Self>) -> bool {
                match input.value() {
                    Some(value) => out.write(value.clone()),
                    None => out.invalidate(),
                }
                false
            }
        }
    )*};
}
/// The scalars that a branch gives: each `branch` and `null` of `roles!`.
mod scalars {
    use hgl_value_rules::compare::CmpResult;
    use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};

    use super::{In, Out, Single};
    use crate::types::{Member, Str};

    macro_rules! role {
        ($ty:tt branch) => {
            wholes!([] $ty);
        };
        // TYPE-14, TYPE-15. A null is a value: a branch that publishes one gives it, and
        // one that has published nothing gives nothing.
        ($ty:tt null) => {
            wholes!([] Option<$ty>);
        };
        ($ty:tt $other:ident) => {};
    }
    crate::roles!(role);
}
// TYPE-9. The last two are the value of an `atomic` composite.
wholes!(
    [] CapturedError,
    [T: Stored + Clone] Outcome<T>,
    [A: Stored + Default + Clone, B: Stored + Default + Clone] Both<A, B>,
    [T: Stored + Default + Clone, const N: usize] Row<T, N>,
);

/// Implements [`Single`] for a dictionary, whose entries `$retain` copies.
macro_rules! dictionaries {
    ($([$($of:tt)*] $ty:ty, $retain:ident);* $(;)?) => {$(
        impl<$($of)*> Single for $ty {
            const HAS_KEYS: bool = true;

            fn copy(
                input: In<'_, Self>,
                ticked: bool,
                entering: bool,
                out: &mut Out<'_, Self>,
            ) -> bool {
                out.$retain(input, ticked, entering) == News::Keys
            }

            fn lose(out: &mut Out<'_, Self>) -> bool {
                out.lose_dict() == News::Keys
            }
        }
    )*};
}
dictionaries!(
    [K: Key, V: Stored + Clone] Dict<K, V>, retain_dict;
    [K: Key, P: EntryParts] Dict<K, InPlace<P>>, retain_entries;
);

impl<K: Key> Single for Set<K> {
    fn copy(input: In<'_, Self>, _: bool, entering: bool, out: &mut Out<'_, Self>) -> bool {
        out.retain_set(input, entering);
        false
    }
}

impl<P: Retained> BranchResult for InPlace<P> {
    type Links = P::Links;
    type Held = P::Held;
    const PARTS: bool = true;

    fn link(from: &mut Sources<'_>) -> P::Links {
        P::link(from)
    }

    fn told(links: &P::Links, gave: &Gave<'_>) -> (bool, bool) {
        P::told(links, gave)
    }

    fn retain<W: Keeps>(
        links: &P::Links,
        gave: &Gave<'_>,
        at: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
        kept: W,
    ) {
        told.next = 0;
        let parts = out.editing_parts();
        parts.retain(links, gave, at.inside().parts(), told, kept);
        settle(out, told);
    }

    fn vacate(at: Link<Self>, out: &mut Out<'_, Self>, told: &mut Told) {
        told.next = 0;
        let now = out.now();
        out.editing_parts().vacate(now, at.inside().parts(), told);
        settle(out, told);
    }

    fn reach(links: &P::Links, from: &mut Reach<'_>) -> P::Held {
        P::reach(links, from)
    }

    fn give(held: &P::Held, at: Link<Self>, output: u32, into: &mut dyn Any) {
        P::give(held, at.inside().parts(), output, into);
    }

    fn seek(
        links: &P::Links,
        from: &mut Reach<'_>,
        at: Link<Self>,
        output: u32,
        into: &mut dyn Any,
    ) {
        P::seek(links, from, at.inside().parts(), output, into);
    }

    fn follow<W: Keeps>(
        held: &P::Held,
        seen: &Seen<'_, '_>,
        at: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
        kept: W,
    ) {
        told.next = 0;
        let parts = out.editing_parts();
        parts.follow(held, seen, at.inside().parts(), told, kept);
        settle(out, told);
    }
}

/// TIME-9. The whole ticks where a part does, and has a value while one has.
fn settle<P: Retained>(out: &mut Out<'_, InPlace<P>>, told: &Told) {
    if told.ticked {
        out.publish();
    } else if told.news != News::None && !out.stored().0.holds() {
        out.lose_value();
    }
}

/// The parts of a composite that is copied part by part (TYPE-5). Each may come from
/// another node of the branch, or from outside it.
pub trait Retained: crate::composite::SnapshotParts {
    /// [`BranchResult::Held`] of the parts.
    #[doc(hidden)]
    type Held: 'static + Send + Sync;
    /// [`BranchResult::told`] of the parts together.
    #[doc(hidden)]
    fn told(links: &Self::Links, gave: &Gave<'_>) -> (bool, bool);
    /// [`BranchResult::retain`] for the parts at `at`.
    #[doc(hidden)]
    fn retain<W: Keeps>(
        &mut self,
        links: &Self::Links,
        gave: &Gave<'_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    );
    /// Takes the value of each away that has one.
    #[doc(hidden)]
    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told);
    /// [`BranchResult::reach`] of the parts.
    #[doc(hidden)]
    fn reach(links: &Self::Links, from: &mut Reach<'_>) -> Self::Held;
    /// [`BranchResult::give`] for the parts at `at`.
    #[doc(hidden)]
    fn give(held: &Self::Held, at: Spot<Self>, output: u32, into: &mut dyn Any);
    /// [`BranchResult::seek`] for the parts at `at`.
    #[doc(hidden)]
    fn seek(
        links: &Self::Links,
        from: &mut Reach<'_>,
        at: Spot<Self>,
        output: u32,
        into: &mut dyn Any,
    );
    /// [`BranchResult::follow`] for the parts at `at`.
    #[doc(hidden)]
    fn follow<W: Keeps>(
        &mut self,
        held: &Self::Held,
        seen: &Seen<'_, '_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    );
    /// Whether any has a value.
    #[doc(hidden)]
    fn holds(&self) -> bool;
}

/// What holds of two parts together, where each says it of itself.
fn either(one: (bool, bool), other: (bool, bool)) -> (bool, bool) {
    (one.0 || other.0, one.1 || other.1)
}

/// Publishes `value` as the leaf `number`. CTRL-13: where the leaf alone is the result of a
/// member of a mesh, a moving reader can ask for what it held.
fn publish<T: Stored + Default + Clone>(
    leaf: &mut Stamped<T>,
    value: &T,
    now: Time,
    at: Spot<Stamped<T>>,
    number: usize,
    told: &mut Told,
    kept: impl Keeps,
) {
    if let Some(After::Keep(keep)) = kept.at(at.link())
        && leaf.stamp() > NEVER
    {
        keep.save(leaf.inside().clone());
    }
    leaf.inside_mut().clone_from(value);
    *leaf.history_mut() = leaf.history().changed(now);
    told.part(number, at.link().offset(), true);
}

/// Takes the value of the leaf `number` away. END-5: one that had none has lost nothing.
fn lose<T: Stored + Default + Clone>(
    leaf: &mut Stamped<T>,
    now: Time,
    at: Spot<Stamped<T>>,
    number: usize,
    told: &mut Told,
) {
    if leaf.stamp() > NEVER {
        *leaf.history_mut() = leaf.history().changed(-now);
        told.part(number, at.link().offset(), false);
    }
}

impl<T: Stored + Default + Clone> Retained for Stamped<T> {
    type Held = Beyond<T>;

    fn told(link: &Link<T>, gave: &Gave<'_>) -> (bool, bool) {
        let (input, news) = gave.of(*link);
        (news != News::None, input.valid())
    }

    fn retain<W: Keeps>(
        &mut self,
        link: &Link<T>,
        gave: &Gave<'_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    ) {
        let leaf = told.leaf();
        let (input, news) = gave.of(*link);
        if !gave.first && news != News::Value {
            return;
        }
        let Some(value) = input.value() else {
            return lose(self, gave.now, at, leaf, told);
        };
        publish(self, value, gave.now, at, leaf, told, kept);
    }

    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told) {
        let leaf = told.leaf();
        lose(self, now, at, leaf, told);
    }

    fn reach(link: &Link<T>, from: &mut Reach<'_>) -> Beyond<T> {
        from.of(*link)
    }

    fn give(held: &Beyond<T>, at: Spot<Self>, output: u32, into: &mut dyn Any) {
        if at.link().offset() == output {
            beyond::tell(held.as_ref().and_then(|held| held.again()), into);
        }
    }

    fn seek(link: &Link<T>, from: &mut Reach<'_>, at: Spot<Self>, output: u32, into: &mut dyn Any) {
        if at.link().offset() == output {
            beyond::tell(from.of(*link), into);
        }
    }

    fn follow<W: Keeps>(
        &mut self,
        held: &Beyond<T>,
        seen: &Seen<'_, '_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    ) {
        let leaf = told.leaf();
        let given = told.touched.as_ref().is_some_and(|all| all.has(leaf));
        let Some(held) = held.as_ref().filter(|_| !given) else {
            return;
        };
        let (input, news) = held.look(seen);
        match input.value() {
            Some(value) if news == News::Value => {
                publish(self, value, seen.now(), at, leaf, told, kept);
            }
            Some(_) => {}
            None => lose(self, seen.now(), at, leaf, told),
        }
    }

    fn holds(&self) -> bool {
        self.stamp() > NEVER
    }
}

/// The end of the parts.
impl Retained for () {
    type Held = ();

    fn told((): &(), _: &Gave<'_>) -> (bool, bool) {
        (false, false)
    }

    fn retain<W: Keeps>(&mut self, (): &(), _: &Gave<'_>, _: Spot<Self>, _: &mut Told, _: W) {}

    fn vacate(&mut self, _: Time, _: Spot<Self>, _: &mut Told) {}

    fn reach((): &(), _: &mut Reach<'_>) {}

    fn give((): &(), _: Spot<Self>, _: u32, _: &mut dyn Any) {}

    fn seek((): &(), _: &mut Reach<'_>, _: Spot<Self>, _: u32, _: &mut dyn Any) {}

    fn follow<W: Keeps>(&mut self, (): &(), _: &Seen<'_, '_>, _: Spot<Self>, _: &mut Told, _: W) {}

    fn holds(&self) -> bool {
        false
    }
}

impl<A: Retained, B: Retained> Retained for Both<A, B> {
    type Held = (A::Held, B::Held);

    fn told(links: &Self::Links, gave: &Gave<'_>) -> (bool, bool) {
        either(A::told(&links.first, gave), B::told(&links.rest, gave))
    }

    fn retain<W: Keeps>(
        &mut self,
        links: &Self::Links,
        gave: &Gave<'_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    ) {
        self.first
            .retain(&links.first, gave, at.first(), told, kept);
        self.rest.retain(&links.rest, gave, at.rest(), told, kept);
    }

    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told) {
        self.first.vacate(now, at.first(), told);
        self.rest.vacate(now, at.rest(), told);
    }

    fn reach(links: &Self::Links, from: &mut Reach<'_>) -> Self::Held {
        (A::reach(&links.first, from), B::reach(&links.rest, from))
    }

    fn give((first, rest): &Self::Held, at: Spot<Self>, output: u32, into: &mut dyn Any) {
        if at.first().holds(output) {
            A::give(first, at.first(), output, into);
        } else {
            B::give(rest, at.rest(), output, into);
        }
    }

    fn seek(
        links: &Self::Links,
        from: &mut Reach<'_>,
        at: Spot<Self>,
        output: u32,
        into: &mut dyn Any,
    ) {
        if at.first().holds(output) {
            A::seek(&links.first, from, at.first(), output, into);
        } else {
            B::seek(&links.rest, from, at.rest(), output, into);
        }
    }

    fn follow<W: Keeps>(
        &mut self,
        held: &Self::Held,
        seen: &Seen<'_, '_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    ) {
        self.first.follow(&held.0, seen, at.first(), told, kept);
        self.rest.follow(&held.1, seen, at.rest(), told, kept);
    }

    fn holds(&self) -> bool {
        self.first.holds() || self.rest.holds()
    }
}

impl<P: Retained, const N: usize> Retained for Row<P, N> {
    type Held = Box<[P::Held]>;

    fn told(links: &Self::Links, gave: &Gave<'_>) -> (bool, bool) {
        let each = links.iter().map(|links| P::told(links, gave));
        each.fold((false, false), either)
    }

    fn retain<W: Keeps>(
        &mut self,
        links: &Self::Links,
        gave: &Gave<'_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    ) {
        for (nth, (part, links)) in self.0.iter_mut().zip(links).enumerate() {
            part.retain(links, gave, at.nth(nth), told, kept);
        }
    }

    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told) {
        for (nth, part) in self.0.iter_mut().enumerate() {
            part.vacate(now, at.nth(nth), told);
        }
    }

    fn reach(links: &Self::Links, from: &mut Reach<'_>) -> Self::Held {
        links.iter().map(|links| P::reach(links, from)).collect()
    }

    fn give(held: &Self::Held, at: Spot<Self>, output: u32, into: &mut dyn Any) {
        if let Some(nth) = at.element(output) {
            P::give(&held[nth], at.nth(nth), output, into);
        }
    }

    fn seek(
        links: &Self::Links,
        from: &mut Reach<'_>,
        at: Spot<Self>,
        output: u32,
        into: &mut dyn Any,
    ) {
        if let Some(nth) = at.element(output) {
            P::seek(&links[nth], from, at.nth(nth), output, into);
        }
    }

    fn follow<W: Keeps>(
        &mut self,
        held: &Self::Held,
        seen: &Seen<'_, '_>,
        at: Spot<Self>,
        told: &mut Told,
        kept: W,
    ) {
        for (nth, (part, held)) in self.0.iter_mut().zip(held.iter()).enumerate() {
            part.follow(held, seen, at.nth(nth), told, kept);
        }
    }

    fn holds(&self) -> bool {
        self.0.iter().any(P::holds)
    }
}

/// The connection or connections that a branch gives as one result (CTRL-13): a
/// [`Wire`](crate::Wire), or that of each part of a composite. The selection gives
/// the same to the graph around it.
///
/// The output of a node that gives a composite is taken apart first, with
/// [`Wiring::parts`]. Its one wire is no result:
///
/// ```compile_fail,E0277
/// use hgl_engine::composite::{Both, InPlace, Leaf};
/// fn gives<W: hgl_engine::BranchWires>() {}
/// gives::<hgl_engine::Wire<InPlace<Both<Leaf<i64>, ()>>>>();
/// ```
pub trait BranchWires: Connection + Copy {
    /// What the host has for them.
    #[doc(hidden)]
    type Out: BranchResult;
    /// Those of a host that wakes only the readers of the parts that changed.
    #[doc(hidden)]
    fn of(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self;
    /// Those of a host that wakes the readers of every part: a node for each part keeps
    /// from them what another one did (TIME-3).
    #[doc(hidden)]
    fn followed(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self;
}

impl<V: Single> BranchWires for Wire<V> {
    type Out = V;

    fn of(whole: Self, _: &mut Wiring) -> Self {
        whole
    }

    fn followed(whole: Self, _: &mut Wiring) -> Self {
        whole
    }
}

/// The wires of a composite are those of its parts, whichever form they have.
macro_rules! composites {
    ($([$($of:tt)*] $ty:ty),*) => {$(
        impl<$($of)*> BranchWires for $ty {
            type Out = InPlace<<Self as Apart>::Places>;

            fn of(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self {
                wiring.parts(whole)
            }

            fn followed(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self {
                wiring.parts(whole).follow(wiring)
            }
        }
    )*};
}
composites!([A: Apart, B: Apart] Both<A, B>, [W: Apart, const N: usize] [W; N]);

/// The connections of a composite's parts. The type of an output with those parts
/// follows from theirs.
pub trait Apart: Connection + Copy {
    #[doc(hidden)]
    type Places: Retained + Placed<Wires = Self>;
    /// The same parts, each by a node that ticks as that part does.
    #[doc(hidden)]
    fn follow(self, wiring: &mut Wiring) -> Self;
}

impl<T: Stored + Default + Clone> Apart for Wire<T> {
    type Places = Stamped<T>;

    fn follow(self, wiring: &mut Wiring) -> Self {
        wiring.follow_part(self)
    }
}

impl Apart for () {
    type Places = ();

    fn follow(self, _: &mut Wiring) -> Self {}
}

impl<A: Apart, B: Apart> Apart for Both<A, B> {
    type Places = Both<A::Places, B::Places>;

    fn follow(self, wiring: &mut Wiring) -> Self {
        Both {
            first: self.first.follow(wiring),
            rest: self.rest.follow(wiring),
        }
    }
}

impl<W: Apart, const N: usize> Apart for [W; N] {
    type Places = Row<W::Places, N>;

    fn follow(self, wiring: &mut Wiring) -> Self {
        self.map(|wires| wires.follow(wiring))
    }
}
