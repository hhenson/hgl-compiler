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

use super::*;
use crate::composite::{Both, InPlace, Placed, Row};
use crate::memory::Spot;
use crate::table::endpoint::Key;
use crate::table::set::Set;
use crate::types::{Member, Str};
use crate::whole::Gave;
use crate::wiring::Sources;
use crate::{Dict, NodeId};
use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time as TimeOfDay};

/// What one walk changed in the host's output. It is `pub` only because
/// [`BranchResult`] names it.
pub struct Told {
    pub(super) news: News,
    /// Where the parts lie that changed, for a graph that is walked again at this time
    /// (TIME-3). Without `lists` nobody asks.
    pub(super) parts: Vec<u32>,
    lists: bool,
    /// Whether a part was published, and not only lost.
    ticked: bool,
}

impl Told {
    pub(super) fn new(lists: bool) -> Self {
        Told {
            news: News::None,
            parts: Vec::new(),
            lists,
            ticked: false,
        }
    }

    fn part(&mut self, offset: u32, ticked: bool) {
        self.news = News::Value;
        self.ticked |= ticked;
        if self.lists {
            self.parts.push(offset);
        }
    }
}

/// The output by which a selection gives its branch's result: a scalar, a set or a
/// dictionary of some, or a composite with its parts in place. The engine alone
/// implements it.
pub trait BranchResult: Stored + Default {
    /// Where the result lies in the branch.
    #[doc(hidden)]
    type Links: 'static + Send + Sync;
    /// Whether readers hear of keys that come or go without a value (MAP-10).
    #[doc(hidden)]
    const KEYS: bool = false;
    /// Whether its parts are published apart (TYPE-5).
    #[doc(hidden)]
    const PARTS: bool = false;

    #[doc(hidden)]
    fn link(from: &mut Sources<'_>) -> Self::Links;
    /// Copies what the branch did in the walk that ended. `at` is where `out` lies.
    #[doc(hidden)]
    fn retain(
        links: &Self::Links,
        gave: &Gave<'_>,
        at: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
    );
    /// Takes the value away, as no branch is selected (CTRL-2).
    #[doc(hidden)]
    fn vacate(_: Link<Self>, out: &mut Out<'_, Self>, told: &mut Told) {
        out.invalidate();
        if out.changed() {
            told.news = News::Value;
        }
    }
}

macro_rules! scalars {
    ($($ty:ty),*) => {$(
        impl BranchResult for $ty {
            type Links = Link<Self>;

            fn link(from: &mut Sources<'_>) -> Link<Self> {
                from.next()
            }

            fn retain(
                link: &Link<Self>,
                gave: &Gave<'_>,
                _: Link<Self>,
                out: &mut Out<'_, Self>,
                told: &mut Told,
            ) {
                let (input, news) = gave.of(*link);
                // Entry and a simultaneous publication are one tick.
                if gave.first || news == News::Value {
                    match input.value() {
                        Some(value) => out.write(value.clone()),
                        None => out.invalidate(),
                    }
                }
                if out.changed() {
                    told.news = News::Value;
                }
            }
        }
    )*};
}
scalars!(
    (),
    i64,
    bool,
    f64,
    Str,
    Member,
    CmpResult,
    Date,
    TimeOfDay,
    DateTime,
    CivilDateTime,
    Duration
);

impl<K: Key, V: Stored + Clone> BranchResult for Dict<K, V> {
    type Links = Link<Self>;
    const KEYS: bool = true;

    fn link(from: &mut Sources<'_>) -> Link<Self> {
        from.next()
    }

    fn retain(
        link: &Link<Self>,
        gave: &Gave<'_>,
        _: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
    ) {
        let (input, news) = gave.of(*link);
        if gave.first || news != News::None {
            told.news = out.retain_dict(input, gave.first);
        }
    }

    fn vacate(_: Link<Self>, out: &mut Out<'_, Self>, told: &mut Told) {
        told.news = out.lose_dict();
    }
}

impl<K: Key> BranchResult for Set<K> {
    type Links = Link<Self>;

    fn link(from: &mut Sources<'_>) -> Link<Self> {
        from.next()
    }

    fn retain(
        link: &Link<Self>,
        gave: &Gave<'_>,
        _: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
    ) {
        let (input, news) = gave.of(*link);
        if gave.first || news == News::Value {
            out.retain_set(input, gave.first);
        }
        if out.changed() {
            told.news = News::Value;
        }
    }
}

impl<P: Retained> BranchResult for InPlace<P> {
    type Links = P::Links;
    const PARTS: bool = true;

    fn link(from: &mut Sources<'_>) -> P::Links {
        P::link(from)
    }

    fn retain(
        links: &P::Links,
        gave: &Gave<'_>,
        at: Link<Self>,
        out: &mut Out<'_, Self>,
        told: &mut Told,
    ) {
        let parts = &mut out.inside().0;
        parts.retain(links, gave, at.inside().parts(), told);
        settle(out, told);
    }

    fn vacate(at: Link<Self>, out: &mut Out<'_, Self>, told: &mut Told) {
        let now = out.now();
        out.inside().0.vacate(now, at.inside().parts(), told);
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
pub trait Retained: Placed {
    /// [`BranchResult::retain`] for the parts at `at`.
    #[doc(hidden)]
    fn retain(&mut self, links: &Self::Links, gave: &Gave<'_>, at: Spot<Self>, told: &mut Told);
    /// Takes the value of each away that has one.
    #[doc(hidden)]
    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told);
    /// Whether any has a value.
    #[doc(hidden)]
    fn holds(&self) -> bool;
}

impl<T: Stored + Default + Clone> Retained for Stamped<T> {
    fn retain(&mut self, link: &Link<T>, gave: &Gave<'_>, at: Spot<Self>, told: &mut Told) {
        let (input, news) = gave.of(*link);
        if !gave.first && news != News::Value {
            return;
        }
        let Some(value) = input.value() else {
            return self.vacate(gave.now, at, told);
        };
        self.inside_mut().clone_from(value);
        *self.history_mut() = self.history().changed(gave.now);
        told.part(at.link().offset(), true);
    }

    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told) {
        // END-5. One that had none has lost nothing.
        if self.stamp() > NEVER {
            *self.history_mut() = self.history().changed(-now);
            told.part(at.link().offset(), false);
        }
    }

    fn holds(&self) -> bool {
        self.stamp() > NEVER
    }
}

/// The end of the parts.
impl Retained for () {
    fn retain(&mut self, (): &(), _: &Gave<'_>, _: Spot<Self>, _: &mut Told) {}

    fn vacate(&mut self, _: Time, _: Spot<Self>, _: &mut Told) {}

    fn holds(&self) -> bool {
        false
    }
}

impl<A: Retained, B: Retained> Retained for Both<A, B> {
    fn retain(&mut self, links: &Self::Links, gave: &Gave<'_>, at: Spot<Self>, told: &mut Told) {
        self.first.retain(&links.first, gave, at.first(), told);
        self.rest.retain(&links.rest, gave, at.rest(), told);
    }

    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told) {
        self.first.vacate(now, at.first(), told);
        self.rest.vacate(now, at.rest(), told);
    }

    fn holds(&self) -> bool {
        self.first.holds() || self.rest.holds()
    }
}

impl<P: Retained, const N: usize> Retained for Row<P, N> {
    fn retain(&mut self, links: &Self::Links, gave: &Gave<'_>, at: Spot<Self>, told: &mut Told) {
        for (nth, (part, links)) in self.0.iter_mut().zip(links).enumerate() {
            part.retain(links, gave, at.nth(nth), told);
        }
    }

    fn vacate(&mut self, now: Time, at: Spot<Self>, told: &mut Told) {
        for (nth, part) in self.0.iter_mut().enumerate() {
            part.vacate(now, at.nth(nth), told);
        }
    }

    fn holds(&self) -> bool {
        self.0.iter().any(P::holds)
    }
}

/// The connection or connections that a branch gives as one result (CTRL-13): a
/// [`Wire`](crate::Wire), or that of each part of a composite. The selection gives
/// the same to the graph around it.
pub trait BranchWires: Copy {
    /// What the host has for them.
    #[doc(hidden)]
    type Out: BranchResult;
    /// The node that gives each.
    #[doc(hidden)]
    fn nodes(self, to: &mut Vec<NodeId>);
    /// Those of the host.
    #[doc(hidden)]
    fn of(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self;
}

impl<V: BranchResult> BranchWires for Wire<V> {
    type Out = V;

    fn nodes(self, to: &mut Vec<NodeId>) {
        to.push(self.node());
    }

    fn of(whole: Self, _: &mut Wiring) -> Self {
        whole
    }
}

impl<A: Apart, B: Apart> BranchWires for Both<A, B> {
    type Out = InPlace<<Self as Apart>::Places>;

    fn nodes(self, to: &mut Vec<NodeId>) {
        self.each(to);
    }

    fn of(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self {
        wiring.parts(whole).follow(wiring)
    }
}

impl<W: Apart, const N: usize> BranchWires for [W; N] {
    type Out = InPlace<<Self as Apart>::Places>;

    fn nodes(self, to: &mut Vec<NodeId>) {
        self.each(to);
    }

    fn of(whole: Wire<Self::Out>, wiring: &mut Wiring) -> Self {
        wiring.parts(whole).follow(wiring)
    }
}

/// The connections of a composite's parts. The type of an output with those parts
/// follows from theirs.
pub trait Apart: Copy {
    #[doc(hidden)]
    type Places: Retained + Placed<Wires = Self>;
    #[doc(hidden)]
    fn each(self, to: &mut Vec<NodeId>);
    /// The same parts, each by a node that ticks as that part does.
    #[doc(hidden)]
    fn follow(self, wiring: &mut Wiring) -> Self;
}

impl<T: Stored + Default + Clone> Apart for Wire<T> {
    type Places = Stamped<T>;

    fn each(self, to: &mut Vec<NodeId>) {
        to.push(self.node());
    }

    fn follow(self, wiring: &mut Wiring) -> Self {
        wiring.follow_part(self)
    }
}

impl Apart for () {
    type Places = ();

    fn each(self, _: &mut Vec<NodeId>) {}

    fn follow(self, _: &mut Wiring) -> Self {}
}

impl<A: Apart, B: Apart> Apart for Both<A, B> {
    type Places = Both<A::Places, B::Places>;

    fn each(self, to: &mut Vec<NodeId>) {
        self.first.each(to);
        self.rest.each(to);
    }

    fn follow(self, wiring: &mut Wiring) -> Self {
        Both {
            first: self.first.follow(wiring),
            rest: self.rest.follow(wiring),
        }
    }
}

impl<W: Apart, const N: usize> Apart for [W; N] {
    type Places = Row<W::Places, N>;

    fn each(self, to: &mut Vec<NodeId>) {
        for wires in self {
            wires.each(to);
        }
    }

    fn follow(self, wiring: &mut Wiring) -> Self {
        self.map(|wires| wires.follow(wiring))
    }
}
