//! The contract of generated code: what a node is to the engine.
//!
//! A generated node implements [`Piece`] and nothing else. The engine places
//! it, calls it with the views of its inputs and its output ready, and finds
//! out by itself whether the output ticked. A node never sees an offset, a
//! record or the frame.

use std::any::Any;
use std::marker::PhantomData;
use std::sync::{Arc, OnceLock};

use crate::activity::Activity;
use crate::given::{Clock, Given};
use crate::hints::{Hint, Hints, RunHints};
use crate::log::Logger;
use crate::memory::{In, Link, Lower, Out, Stored, Time, Wakes};
use crate::plan::Plan;
use crate::publications::{Publications, Report};
use crate::refs::{Keyed, KeyedIn, KeyedLink, Named, NamedLink};
use crate::sched::{InstanceId, RunState, Shared};
use crate::store::Store;
use crate::stored::registered;
use crate::views::News;
use crate::wakes::Timer;
use crate::wants::{Want, Wantable, Wants};
use crate::wiring::{Edges, Sources, Wire};

/// A place in the HGL source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file, as the reports name it.
    pub file: &'static str,
    /// The line, from 1.
    pub line: u32,
}

registered! {
    [] Place { Self { file, line } }
}

/// The failure of one operation in a node. The engine adds the node and what
/// it was doing: see [`Failure`](crate::Failure).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The execution code.
    pub code: &'static str,
    /// FN-20. The failed expectation as written, when there is one.
    pub message: Option<&'static &'static str>,
    /// The operation that failed (ERR-17).
    pub at: Place,
    /// FN-20, ERR-17.3. The line of the failed expectation, once the call it is checked
    /// of has given its own place.
    pub expected: Option<Place>,
    /// ERR-5. The `error` that the program raised here, where it is one that the program
    /// made or that failed before. Then `code` does not say all of it: see
    /// [`reported_code`](Self::reported_code).
    pub raised: Option<Box<crate::CapturedError>>,
}

impl Fault {
    /// The failure `code` of the operation at `at`.
    pub const fn new(code: &'static str, at: Place) -> Self {
        Fault {
            code,
            at,
            message: None,
            expected: None,
            raised: None,
        }
    }

    /// ERR-17.3. A false expectation fails at the call it is checked of, which is at
    /// `at`. Any other failure, and one that has its call, stays as it is.
    pub fn called_at(mut self, at: Place) -> Self {
        if self.message.is_some() && self.expected.is_none() {
            self.expected = Some(self.at);
            self.at = at;
        }
        self
    }

    /// FN-20. Include the condition in the failure report. A reference to
    /// the static string slice keeps the extra field to one machine word.
    pub fn with_message(mut self, message: &'static &'static str) -> Self {
        self.message = Some(message);
        self
    }
}

/// What a report says of a node.
#[derive(Debug, PartialEq, Eq)]
pub struct NodeDesc {
    /// The node's name in HGL.
    pub name: &'static str,
    /// Where it is declared.
    pub at: Place,
}

/// What the type of a node says of its bodies, for what they ask of a [`Cx`].
#[derive(Clone, Copy, Default)]
pub(crate) struct Says {
    clocked: bool,
    drops: bool,
}

impl Says {
    pub(crate) const fn of<P: Piece>() -> Self {
        Says {
            clocked: P::CLOCKED,
            drops: P::DROPS,
        }
    }
}

/// A hosted instance borrows its queue. A root instance shares it.
enum HintQueue<'r> {
    Host(&'r mut Hints),
    Run(&'r OnceLock<Arc<RunHints>>),
}

/// The run, as the body of a node sees it.
pub struct Cx<'r> {
    now: Time,
    /// The `seq` of the node whose body runs.
    pub(crate) node: u32,
    /// What that node says of itself. Its record tells it before each body.
    pub(crate) says: Says,
    /// Whether its `start` asked for a wake in the cycle that is under way.
    pub(crate) woken: bool,
    /// Failure while rolling back a child whose host did not finish starting.
    pub(crate) rollback: Option<Box<crate::Failure>>,
    /// Whether this is inside a cycle, and not between two.
    pub(crate) in_cycle: bool,
    /// The number of the graph's instance and the queue for its wakes, or
    /// `None` when it ends: then no wake can come any more.
    run: Option<(InstanceId, HintQueue<'r>)>,
    /// The walk at this time, also passed to stop hooks after failure.
    pub(crate) walk: u64,
    /// TIME-7. A piece editing a fixed output reports which leaves changed.
    pub(crate) parts: Option<crate::composite::Touched>,
    /// Present only on a further walk at this time.
    pub(crate) publications: Option<&'r mut Publications>,
    /// The member that the graph is of its host, and the wants of all of these.
    /// `None` for a graph that is in no other.
    host: Option<(u32, &'r mut Wants)>,
    /// The graph's plan, and what all bodies of the run reach. `None` only where a test of the
    /// engine calls a record that is in no graph.
    of: Option<(&'r Plan, &'r Shared)>,
    /// The nodes of this instance that a test woke itself, and that did not run since.
    #[cfg(test)]
    pub(crate) by_hand: Vec<u32>,
}

impl<'r> Cx<'r> {
    /// For the start and the walk of an instance.
    pub(crate) fn new(
        now: Time,
        instance: InstanceId,
        hints: &'r mut Hints,
        in_cycle: bool,
    ) -> Self {
        Cx {
            in_cycle,
            run: Some((instance, HintQueue::Host(hints))),
            ..Cx::ending(now)
        }
    }

    /// For an instance of the run itself.
    pub(crate) fn running(
        now: Time,
        instance: InstanceId,
        hints: &'r OnceLock<Arc<RunHints>>,
        in_cycle: bool,
    ) -> Self {
        Cx {
            in_cycle,
            run: Some((instance, HintQueue::Run(hints))),
            ..Cx::ending(now)
        }
    }

    /// Whether a test woke the node that runs since it ran last.
    #[cfg(test)]
    pub(crate) fn woken_by_hand(&mut self) -> bool {
        let before = self.by_hand.len();
        self.by_hand.retain(|node| *node != self.node);
        self.by_hand.len() < before
    }

    /// For the end of an instance.
    pub(crate) fn ending(now: Time) -> Self {
        Cx {
            now,
            node: 0,
            says: Says::default(),
            woken: false,
            rollback: None,
            in_cycle: false,
            run: None,
            walk: 0,
            parts: None,
            publications: None,
            host: None,
            of: None,
            #[cfg(test)]
            by_hand: Vec::new(),
        }
    }

    /// The same for a node of a graph with that plan, in the run of `shared`.
    pub(crate) fn of(self, plan: &'r Plan, shared: &'r Shared) -> Self {
        let of = Some((plan, shared));
        Cx { of, ..self }
    }

    /// The same for a member, which can ask its host for keys.
    pub(crate) fn wanting(self, member: u32, wants: &'r mut Wants) -> Self {
        let host = Some((member, wants));
        Cx { host, ..self }
    }

    /// Record what this output told its readers on this walk.
    pub(crate) fn record<T: Stored>(&mut self, link: Link<T>, news: News) {
        if let Some(all) = &mut self.publications {
            let slot = self.host.as_ref().map_or(0, |host| host.0);
            all.record(slot, link, news);
            let mut index = 0;
            T::parts(link, None, &mut |offset, _| {
                if self.parts.as_ref().is_none_or(|parts| parts.has(index)) {
                    all.part(slot, offset, news);
                }
                index += 1;
            });
        }
    }

    /// The same for an output whose parts change apart: for those at `offsets` alone.
    pub(crate) fn record_parts(&mut self, offsets: &[u32]) {
        if let Some(all) = &mut self.publications {
            let slot = self.host.as_ref().map_or(0, |host| host.0);
            for &offset in offsets {
                all.part(slot, offset, News::Value);
            }
        }
    }

    pub(crate) fn report(&self) -> Option<Report<'_>> {
        let slot = self.host.as_ref().map_or(0, |host| host.0);
        self.publications.as_deref().map(|all| all.frame(slot))
    }

    /// From now on the node whose body runs hears of `key`, in the dictionary that
    /// has the number `dict` in its host, and of no other key that it asked for
    /// with `want`: the host makes it due.
    pub(crate) fn want<K: Wantable>(&mut self, want: &mut Want, dict: u32, key: &K) {
        let node = self.node;
        let (member, wants) = self.host.as_mut().expect("a member runs in its host");
        wants.set((*member, node), want, dict, key);
    }

    /// From now on it hears of no key that it asked for with `want`.
    pub(crate) fn want_none(&mut self, want: &mut Want) {
        let (_, wants) = self.host.as_mut().expect("a member runs in its host");
        wants.unset(want);
    }

    /// Move or cancel this node's hint, returning its new place if queued.
    pub(crate) fn update_hint(&mut self, old: Option<u32>, at: Option<Time>) -> Option<u32> {
        let (instance, hints) = self.run.as_mut()?;
        let hint = Hint {
            instance: *instance,
            node: self.node,
        };
        if old.is_none() && at.is_none() {
            return None;
        }
        match hints {
            HintQueue::Host(hints) => hints.update(old, at, hint),
            HintQueue::Run(hints) => hints
                .get_or_init(|| Arc::new(RunHints::new()))
                .lock()
                .update(old, at, hint),
        }
    }

    /// The time of the cycle, HGL's `clock.evaluation_time`. In `start` it is the
    /// time at which the graph starts, and in `stop` that of the last cycle.
    pub fn now(&self) -> Time {
        self.now
    }

    /// What the run is given. It outlives the body.
    pub(crate) fn given(&self) -> &'r Given {
        &self.shared().given
    }

    /// What the run notes as it goes. It outlives the body too.
    pub(crate) fn state(&self) -> &'r RunState {
        &self.shared().state
    }

    /// Both of these, for a graph inside the node.
    pub(crate) fn shared(&self) -> &'r Shared {
        self.graph().1
    }

    fn graph(&self) -> (&'r Plan, &'r Shared) {
        self.of.expect("a body runs in a graph")
    }

    /// Remove this host from future notifications in this frame.
    pub(crate) fn retire(&self, due: &mut [u64]) {
        self.graph().0.levels.retire(due, self.node);
    }

    /// `clock`
    pub fn clock(&self) -> Clock<'r> {
        Clock::new(self.now, self.says.clocked, self.given())
    }

    /// `logger`
    pub fn logger(&self) -> Logger<'r> {
        let (plan, shared) = self.graph();
        Logger::new(&shared.given, plan, self.node, self.now)
    }

    /// `global_state`: the store of the run.
    pub fn global_state(&self) -> &'r Store {
        &self.given().store
    }

    /// The same run for the same node, for what only asks it: its times, its log and a
    /// wake. A body that edits an output in parts lends its own `Cx` to that, and has this
    /// one beside it.
    pub fn aside(&self) -> Cx<'r> {
        Cx {
            node: self.node,
            says: self.says,
            in_cycle: self.in_cycle,
            walk: self.walk,
            of: self.of,
            ..Cx::ending(self.now)
        }
    }

    /// The node asks for a wake with `at`, which can be dropped.
    pub(crate) fn may_drop(&self) {
        assert!(
            self.says.drops,
            "a node that asks for a wake at a time says so in `Piece::DROPS`"
        );
    }
}

/// One node of a graph: its `state` as a struct, and its code.
///
/// A graph's instance has one value of the type for each such node. The
/// output is not a field of it: the engine keeps that.
pub trait Piece: Stored + Sized {
    /// Its name and its place, for reports.
    const DESC: &'static NodeDesc;
    /// The inputs that are passive by declaration, one bit for each position
    /// of [`In`](Self::In), the first lowest. They wake nothing (TIME-3).
    const PASSIVE: u64 = 0;
    /// The inputs that it may switch on and off as it runs (TIME-9), as bits in the
    /// same way. It then has an [`activity`](Self::activity). One that is also in
    /// [`PASSIVE`](Self::PASSIVE) starts passive. A node that switches another input
    /// panics at the call.
    const SWITCHED: u64 = 0;
    /// Whether it has a [`start`](Self::start). One that is written is not
    /// called where this is false.
    const STARTS: bool = false;
    /// Whether it has a [`stop`](Self::stop), in the same way.
    const STOPS: bool = false;
    /// Whether it may ask its [`Scheduler`](crate::Scheduler) or its
    /// [`Alarm`](crate::Alarm) for a wake with `at`. Such a wake can be dropped, and how
    /// many were is logged as the node stops (CAP-4). A node that does not say so panics
    /// at the call.
    const DROPS: bool = false;
    /// Whether it may read the [`now`](Clock::now) or the
    /// [`cycle_time`](Clock::cycle_time) of its clock. Where no node does, a simulation
    /// reads no clock. A node that does not say so panics at the read.
    const CLOCKED: bool = false;
    /// Whether it is kept though nothing reads it: a node with no result
    /// (FN-3).
    const SINK: bool = false;

    /// The values of the call's `const` parameters. All instances of the
    /// graph share them.
    type Consts: Stored;
    /// The types of its inputs, a tuple: `(i64, f64)`.
    type In: Inputs;
    /// The type of its result, `()` where it has none. The default only fills
    /// the memory until the first value: no view shows it.
    type Out: Stored + Default;

    /// Makes the node's state when an instance of the graph starts.
    ///
    /// It gives the same for the same `consts`, whenever it is called: the
    /// members of a `map` get the state of the first one, by copy. Only a type
    /// that needs a `drop` is made anew for each.
    fn init(consts: &Self::Consts) -> Result<Self, Fault>;

    /// The wake of a source, if it has one: a field of the struct. A node with
    /// another timer writes [`timer`](Self::timer) in place of this.
    fn wakes(&mut self) -> Option<&mut Wakes> {
        None
    }

    /// The node's timer, if it has one: a field of the struct. The engine asks
    /// for it around each body, and when a hint of the node comes first.
    fn timer(&mut self) -> Option<Timer<'_>> {
        self.wakes().map(Timer::Wakes)
    }

    /// Which of its inputs are active, if it switches them: a field of the struct. The
    /// engine asks for it as the node is made, before each body and before `stop`. A
    /// node that has it runs only where an active input ticked or lost its value, or
    /// where its timer is due.
    fn activity(&mut self) -> Option<&mut Activity> {
        None
    }

    /// What its output observes outside its graph, for a node of the engine that gives on
    /// what another endpoint publishes (ERR-8.5). Any other output is the node's own.
    #[doc(hidden)]
    fn beyond(&self, _: &Self::Consts, _: &<Self::In as Inputs>::Links, _: &mut dyn Any) {}

    /// The hook of the same name in HGL.
    fn start(&mut self, consts: &Self::Consts, cx: &mut Cx<'_>) -> Result<(), Fault> {
        let _ = (consts, cx);
        Ok(())
    }

    /// Evaluates the node.
    ///
    /// The engine does not say why: an input ticked or lost its value, or the
    /// node was woken. The body decides by what it finds in its inputs. One that
    /// switches them asks its [`Activity`] first.
    fn run(
        &mut self,
        consts: &Self::Consts,
        inputs: <Self::In as Inputs>::Views<'_>,
        out: &mut Out<'_, Self::Out>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault>;

    /// The hook of the same name in HGL. It reads its inputs and its output as
    /// the last cycle left them.
    fn stop(
        &mut self,
        consts: &Self::Consts,
        inputs: <Self::In as Inputs>::Views<'_>,
        out: In<'_, Self::Out>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let _ = (consts, inputs, out, cx);
        Ok(())
    }
}

/// A list built of `N` connections, as the type of one input: `Parts<i64, 3>`
/// is wired with `[Wire<i64>; 3]` and seen as `[In<i64>; 3]`.
///
/// Such a list has no place of its own (TYPE-5). There is no value of this
/// type. `[T; N]` cannot stand here, as an array may be [`Stored`] itself.
pub struct Parts<T, const N: usize>(PhantomData<fn(T) -> T>);

/// The inputs of a [`Piece`]: a tuple of 0 to 12 types, each [`Stored`],
/// [`Parts`], [`Group`](crate::composite::Group), [`Named`] or [`Keyed`]. No
/// other type can implement it.
pub trait Inputs: sealed::Sealed {
    /// One bit per input position, starting at the lowest bit.
    #[doc(hidden)]
    const MASK: u16;
    /// The views that [`Piece::run`] is given, one for each input.
    type Views<'c>;
    /// The connections that [`Wiring::node`](crate::Wiring::node) takes.
    type Wires;
    /// Where the inputs lie.
    #[doc(hidden)]
    type Links: 'static + Send + Sync;

    /// Tells the wiring of each connection.
    #[doc(hidden)]
    fn wire(wires: Self::Wires, to: &mut Edges<'_>);
    /// Finds where each connection leads, in the same order.
    #[doc(hidden)]
    fn link(from: &mut Sources<'_>) -> Self::Links;
    /// Makes the views of one evaluation.
    #[doc(hidden)]
    fn view<'c>(links: &Self::Links, reader: Reader<'_, 'c>) -> Self::Views<'c>;
    /// Whether an active input published or lost a value on this walk
    /// (TIME-3, TIME-11). The views themselves describe the whole cycle.
    #[doc(hidden)]
    fn woke(
        links: &Self::Links,
        views: &Self::Views<'_>,
        reader: Reader<'_, '_>,
        active: u16,
    ) -> bool;
}

/// What a node may read in one evaluation, and when that is.
///
/// Like [`Link`], it is `pub` only because [`Inputs`] names it.
#[derive(Clone, Copy)]
pub struct Reader<'a, 'c> {
    lower: &'a Lower<'c>,
    now: Time,
    report: Option<Report<'a>>,
}

impl<'a, 'c> Reader<'a, 'c> {
    pub(crate) fn new(lower: &'a Lower<'c>, cx: &'a Cx<'_>) -> Self {
        let now = cx.now();
        // CTRL-2, TIME-10. A member entering on a later walk still sees
        // held ports and direct names for the first time.
        let report = cx
            .report()
            .filter(|_| lower.up.is_none_or(|up| up.started != now));
        Reader { lower, now, report }
    }

    pub(crate) fn woke<T: Stored>(self, link: Link<T>, view: In<'_, T>) -> bool {
        match self.report {
            Some(report) => self.lower.publication(link, report) == News::Value,
            None => view.modified() || view.lost(),
        }
    }

    /// The same for an input that hears also of keys without a value (MAP-10).
    pub(crate) fn heard<T: Stored>(self, link: Link<T>, view: In<'_, T>) -> bool {
        let news = match self.report {
            Some(report) => self.lower.publication(link, report),
            None => view.news(),
        };
        news != News::None
    }

    pub(crate) fn view<T: Stored>(self, link: Link<T>) -> In<'c, T> {
        self.lower.input(link, self.now)
    }
}

/// A `T` as the type of one input that wakes the node also where only keys without a
/// value came or went (MAP-10), for a node that gives a collection on. There is no value
/// of this type.
pub(crate) struct WithKeys<T>(PhantomData<fn(T) -> T>);

/// The entry of a member as the type of one input, seen beside the leaves of it that a
/// later walk edited (CTRL-13). There is no value of this type.
pub(crate) struct ByLeaf<P>(PhantomData<fn(P) -> P>);

/// A `T` as the type of one input, seen beside what a later walk at the same time told of
/// it (TIME-3): `None` in place of the news where the stamps say as much. There is no value
/// of this type.
pub(crate) struct ByWalk<T>(PhantomData<fn(T) -> T>);

/// The parts of a composite as the type of one input, seen as what this walk did to each:
/// for a node that gives them on (TIME-3). There is no value of this type.
pub(crate) struct Published<P>(PhantomData<fn(P) -> P>);

/// What keeps other crates from implementing [`Inputs`]: they cannot name the
/// traits of this module.
mod sealed {
    use super::{
        ByLeaf, ByWalk, Edges, In, Keyed, KeyedIn, KeyedLink, Link, Named, NamedLink, News, Parts,
        Published, Reader, Sources, Stored, Wire, WithKeys,
    };
    use crate::composite::{EntryParts, Group, InPlace, Placed};
    use crate::table::endpoint::{Dict, Key};
    use crate::views::Edited;

    pub trait Sealed {}

    /// One position of [`Inputs`](super::Inputs). Its members are the same,
    /// for one input.
    pub trait Input {
        type View<'c>;
        type Wire;
        type Links: 'static + Send + Sync;

        fn wire(wire: Self::Wire, to: &mut Edges<'_>);
        fn link(from: &mut Sources<'_>) -> Self::Links;
        fn view<'c>(links: &Self::Links, reader: Reader<'_, 'c>) -> Self::View<'c>;
        /// Whether it wakes a node in which it is active.
        fn woke(links: &Self::Links, view: &Self::View<'_>, reader: Reader<'_, '_>) -> bool;
    }

    /// Writes [`Input`] for a type that is seen as the `T` of one connection: how that is
    /// wired, and which news there wakes the node.
    macro_rules! single {
        ($input:ty, $wire:ident, $woke:ident) => {
            impl<T: Stored> Input for $input {
                type View<'c> = In<'c, T>;
                type Wire = Wire<T>;
                type Links = Link<T>;

                fn wire(wire: Wire<T>, to: &mut Edges<'_>) {
                    to.$wire(wire);
                }

                fn link(from: &mut Sources<'_>) -> Link<T> {
                    from.next()
                }

                fn view<'c>(link: &Link<T>, reader: Reader<'_, 'c>) -> In<'c, T> {
                    reader.view(*link)
                }

                fn woke(link: &Link<T>, view: &In<'_, T>, reader: Reader<'_, '_>) -> bool {
                    reader.$woke(*link, *view)
                }
            }
        };
    }
    single!(T, add, woke);
    single!(WithKeys<T>, add_with_keys, heard);

    /// Writes how an [`Input`] is wired that sees one connection of `$whole` beside what
    /// the walk did to it, and when that wakes the node.
    macro_rules! beside_wired {
        ($whole:ty) => {
            type Wire = Wire<$whole>;
            type Links = Link<$whole>;

            fn wire(wire: Wire<$whole>, to: &mut Edges<'_>) {
                to.add(wire);
            }

            fn link(from: &mut Sources<'_>) -> Link<$whole> {
                from.next()
            }

            fn woke(link: &Link<$whole>, view: &Self::View<'_>, reader: Reader<'_, '_>) -> bool {
                reader.woke(*link, view.0)
            }
        };
    }

    impl<P: Placed> Input for ByLeaf<P> {
        type View<'c> = (In<'c, InPlace<P>>, Edited<'c>);
        beside_wired!(InPlace<P>);

        fn view<'c>(link: &Self::Links, reader: Reader<'_, 'c>) -> Self::View<'c> {
            // CTRL-2. Without a report this is the first walk, or all of the entry is new
            // to the reader.
            let edited = reader.report.and_then(|_| reader.lower.edited(*link));
            (reader.view(*link), edited)
        }
    }

    impl<T: Stored> Input for ByWalk<T> {
        type View<'c> = (In<'c, T>, Option<News>);
        beside_wired!(T);

        fn view<'c>(link: &Link<T>, reader: Reader<'_, 'c>) -> Self::View<'c> {
            let report = reader.report;
            let told = report.map(|report| reader.lower.publication(*link, report));
            (reader.view(*link), told)
        }
    }

    impl<T: Stored, const N: usize> Input for Parts<T, N> {
        type View<'c> = [In<'c, T>; N];
        type Wire = [Wire<T>; N];
        type Links = [Link<T>; N];

        fn wire(wires: [Wire<T>; N], to: &mut Edges<'_>) {
            for wire in wires {
                to.add(wire);
            }
        }

        fn link(from: &mut Sources<'_>) -> [Link<T>; N] {
            std::array::from_fn(|_| from.next())
        }

        fn view<'c>(links: &[Link<T>; N], reader: Reader<'_, 'c>) -> [In<'c, T>; N] {
            links.map(|link| reader.view(link))
        }

        fn woke(links: &[Link<T>; N], views: &[In<'_, T>; N], reader: Reader<'_, '_>) -> bool {
            links
                .iter()
                .zip(views)
                .any(|(link, view)| reader.woke(*link, *view))
        }
    }

    /// Writes how an [`Input`] is wired that takes the parts of a composite `P`, each from
    /// its own connection. What a node sees of them is up to the input.
    macro_rules! parts_wired {
        () => {
            type Wire = P::Wires;
            type Links = P::Links;

            fn wire(wires: P::Wires, to: &mut Edges<'_>) {
                P::wire(wires, to);
            }

            fn link(from: &mut Sources<'_>) -> P::Links {
                P::link(from)
            }
        };
    }

    impl<P: Placed> Input for Group<P> {
        type View<'c> = P::Views<'c>;
        parts_wired!();

        fn view<'c>(links: &P::Links, reader: Reader<'_, 'c>) -> P::Views<'c> {
            P::view(links, reader)
        }

        fn woke(links: &P::Links, views: &P::Views<'_>, reader: Reader<'_, '_>) -> bool {
            P::woke(links, views, reader)
        }
    }

    impl<P: EntryParts> Input for Published<P> {
        type View<'c> = P::Change;
        parts_wired!();

        fn view<'c>(links: &P::Links, reader: Reader<'_, 'c>) -> Self::View<'c> {
            P::published(links, &P::view(links, reader), reader)
        }

        fn woke(links: &P::Links, _: &P::Change, reader: Reader<'_, '_>) -> bool {
            P::woke(links, &P::view(links, reader), reader)
        }
    }

    impl<T: Stored> Input for Named<T> {
        type View<'c> = Named<T>;
        type Wire = Wire<T>;
        type Links = NamedLink<T>;

        fn wire(wire: Wire<T>, to: &mut Edges<'_>) {
            to.add_named(wire);
        }

        fn link(from: &mut Sources<'_>) -> NamedLink<T> {
            from.named()
        }

        fn view<'c>(link: &NamedLink<T>, reader: Reader<'_, 'c>) -> Named<T> {
            link.view(reader.lower, reader.now)
        }

        fn woke(link: &NamedLink<T>, view: &Named<T>, reader: Reader<'_, '_>) -> bool {
            // TIME-10, MAP-8. A direct name is given once. A split name follows entry
            // presence, and a forwarded name listens to the designation cell.
            match (reader.report, link) {
                (None, _) => view.modified() || view.lost(),
                (Some(_), NamedLink::Direct(_)) => false,
                (Some(report), NamedLink::Split { link, .. }) => {
                    reader.lower.split_named(*link, report)
                }
                (Some(report), NamedLink::Forward { cell, .. }) => {
                    reader.lower.publication(*cell, report) == super::News::Value
                }
            }
        }
    }

    impl<K: Key, T: Stored> Input for Keyed<K, T> {
        type View<'c> = KeyedIn<'c, K, T>;
        type Wire = Wire<Dict<K, T>>;
        type Links = KeyedLink<K, T>;

        fn wire(wire: Wire<Dict<K, T>>, to: &mut Edges<'_>) {
            to.add_keyed(wire);
        }

        fn link(from: &mut Sources<'_>) -> KeyedLink<K, T> {
            from.keyed()
        }

        fn view<'c>(link: &KeyedLink<K, T>, reader: Reader<'_, 'c>) -> KeyedIn<'c, K, T> {
            link.view(reader.lower, reader.now)
        }

        fn woke(link: &KeyedLink<K, T>, view: &KeyedIn<'_, K, T>, reader: Reader<'_, '_>) -> bool {
            reader.woke(link.dict, view.dict)
        }
    }
}

/// Writes [`Inputs`] for this tuple and every shorter one. Each pair
/// names the type (also the view binding) and the corresponding link.
macro_rules! inputs {
    (@longest $($first:ident:$link:ident)*) => {
        const _: () = assert!([$(stringify!($first)),*].len() == crate::roles::MOST_INPUTS);
        inputs! { $($first:$link)* }
    };
    (@mask $first:ident $($rest:ident)*) => {
        (<($($rest,)*) as Inputs>::MASK << 1) | 1
    };
    ($($first:ident:$link:ident $($rest:ident:$other:ident)*)?) => {
        impl<$($first: sealed::Input, $($rest: sealed::Input),*)?> sealed::Sealed
            for ($($first, $($rest,)*)?) {}

        #[allow(non_snake_case, reason = "a value has the name of its type")]
        #[allow(clippy::unused_unit, unused_variables, unused_mut, reason = "the empty tuple")]
        impl<$($first: sealed::Input, $($rest: sealed::Input),*)?> Inputs
            for ($($first, $($rest,)*)?)
        {
            // Each nonempty tuple adds one position to its tail's mask.
            const MASK: u16 = 0 $(| inputs!(@mask $first $($rest)*))?;
            type Views<'c> = ($($first::View<'c>, $($rest::View<'c>,)*)?);
            type Wires = ($($first::Wire, $($rest::Wire,)*)?);
            type Links = ($($first::Links, $($rest::Links,)*)?);

            fn wire(wires: Self::Wires, to: &mut Edges<'_>) {
                let ($($first, $($rest,)*)?) = wires;
                $(
                    $first::wire($first, to);
                    $(to.next_input(); $rest::wire($rest, to);)*
                )?
            }

            // A tuple is evaluated from left to right.
            fn link(from: &mut Sources<'_>) -> Self::Links {
                ($($first::link(from), $($rest::link(from),)*)?)
            }

            fn view<'c>(links: &Self::Links, reader: Reader<'_, 'c>) -> Self::Views<'c> {
                let ($($first, $($rest,)*)?) = links;
                ($($first::view($first, reader), $($rest::view($rest, reader),)*)?)
            }

            fn woke(
                links: &Self::Links,
                views: &Self::Views<'_>,
                reader: Reader<'_, '_>,
                mut active: u16,
            ) -> bool {
                let ($($link, $($other,)*)?) = links;
                let ($($first, $($rest,)*)?) = views;
                false $(
                    || (active & 1 != 0 && $first::woke($link, $first, reader))
                    $(|| {
                        active >>= 1;
                        active & 1 != 0 && $rest::woke($other, $rest, reader)
                    })*
                )?
            }
        }

        $(inputs! { $($rest:$other)* })?
    };
}
inputs! { @longest A:a B:b C:c D:d E:e F:f G:g H:h I:i J:j K:k L:l }
