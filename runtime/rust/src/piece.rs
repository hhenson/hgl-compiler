//! The contract of generated code: what a node is to the engine.
//!
//! A generated node implements [`Piece`] and nothing else. The engine places
//! it, calls it with the views of its inputs and its output ready, and finds
//! out by itself whether the output ticked. A node never sees an offset, a
//! record or the frame.

use std::marker::PhantomData;

use crate::hints::{Hint, Hints};
use crate::memory::{In, Link, Lower, Out, Stored, Time, Wakes};
use crate::sched::InstanceId;
use crate::wiring::{Edges, Sources, Wire};

/// A place in the HGL source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file, as the reports name it.
    pub file: &'static str,
    /// The line, from 1.
    pub line: u32,
}

/// The failure of one operation in a node. The engine adds the node and what
/// it was doing: see [`Failure`](crate::Failure).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The execution code.
    pub code: &'static str,
    /// The operation that failed (ERR-17).
    pub at: Place,
}

impl Fault {
    /// The failure `code` of the operation at `at`.
    pub const fn new(code: &'static str, at: Place) -> Self {
        Fault { code, at }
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

/// The run, as the body of a node sees it.
pub struct Cx<'r> {
    now: Time,
    /// The `seq` of the node whose body runs.
    pub(crate) node: u32,
    /// Whether its `start` asked for a wake in the cycle that is under way.
    pub(crate) woken: bool,
    /// Whether this is inside a cycle, and not between two.
    pub(crate) in_cycle: bool,
    /// The number of the graph's instance and the queue for its wakes, or
    /// `None` when it ends: then no wake can come any more.
    run: Option<(InstanceId, &'r mut Hints)>,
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
            run: Some((instance, hints)),
            ..Cx::ending(now)
        }
    }

    /// For the end of an instance.
    pub(crate) fn ending(now: Time) -> Self {
        Cx {
            now,
            node: 0,
            woken: false,
            in_cycle: false,
            run: None,
        }
    }

    /// Adds a hint for the node whose body ran.
    pub(crate) fn hint(&mut self, at: Time) {
        let node = self.node;
        if let Some((instance, hints)) = &mut self.run {
            let instance = *instance;
            hints.push(at, Hint { instance, node });
        }
    }

    /// The time of the cycle. In `start` it is the time at which the graph
    /// starts, and in `stop` that of the last cycle.
    pub fn now(&self) -> Time {
        self.now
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
    /// of [`In`](Self::In), the first lowest. They wake nothing (END-11).
    const PASSIVE: u64 = 0;
    /// Whether it has a [`start`](Self::start). One that is written is not
    /// called where this is false.
    const STARTS: bool = false;
    /// Whether it has a [`stop`](Self::stop), in the same way.
    const STOPS: bool = false;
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

    /// The node's wake, if it has a timer: a field of the struct. The engine
    /// asks for it around each body, and when a hint of the node comes first.
    fn wakes(&mut self) -> Option<&mut Wakes> {
        None
    }

    /// The hook of the same name in HGL.
    fn start(&mut self, consts: &Self::Consts, cx: &mut Cx<'_>) -> Result<(), Fault> {
        let _ = (consts, cx);
        Ok(())
    }

    /// Evaluates the node.
    ///
    /// The engine does not say why: an input ticked or lost its value, or the
    /// node was woken. The body decides by what it finds in its inputs.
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

/// The inputs of a [`Piece`]: a tuple of 0 to 12 types, each [`Stored`] or
/// [`Parts`]. No other type can implement it.
pub trait Inputs: sealed::Sealed {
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
}

/// What a node may read in one evaluation, and when that is.
///
/// Like [`Link`], it is `pub` only because [`Inputs`] names it.
#[derive(Clone, Copy)]
pub struct Reader<'a, 'c> {
    lower: &'a Lower<'c>,
    now: Time,
}

impl<'a, 'c> Reader<'a, 'c> {
    pub(crate) fn new(lower: &'a Lower<'c>, now: Time) -> Self {
        Reader { lower, now }
    }

    fn view<T: Stored>(self, link: Link<T>) -> In<'c, T> {
        self.lower.input(link, self.now)
    }
}

/// What keeps other crates from implementing [`Inputs`]: they cannot name the
/// traits of this module.
mod sealed {
    use super::{Edges, In, Link, Parts, Reader, Sources, Stored, Wire};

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
    }

    impl<T: Stored> Input for T {
        type View<'c> = In<'c, T>;
        type Wire = Wire<T>;
        type Links = Link<T>;

        fn wire(wire: Wire<T>, to: &mut Edges<'_>) {
            to.add(wire);
        }

        fn link(from: &mut Sources<'_>) -> Link<T> {
            from.next()
        }

        fn view<'c>(link: &Link<T>, reader: Reader<'_, 'c>) -> In<'c, T> {
            reader.view(*link)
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
    }
}

/// Writes [`Inputs`] for the tuple of these names, and for each shorter one.
macro_rules! inputs {
    ($($first:ident $($rest:ident)*)?) => {
        impl<$($first: sealed::Input, $($rest: sealed::Input),*)?> sealed::Sealed
            for ($($first, $($rest,)*)?) {}

        #[allow(non_snake_case, reason = "a value has the name of its type")]
        #[allow(clippy::unused_unit, unused_variables, reason = "the empty tuple")]
        impl<$($first: sealed::Input, $($rest: sealed::Input),*)?> Inputs
            for ($($first, $($rest,)*)?)
        {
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
        }

        $(inputs! { $($rest)* })?
    };
}
inputs! { A B C D E F G H I J K L }
