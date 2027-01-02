//! The engine's own `replay`: a node that publishes what a list holds, each value
//! at its time (CEVAL-2, CEVAL-3). An `eval` of a test has one for each trace.
//!
//! Core's `replay` is HGL and needs `yield`. It takes over in slice 3e of
//! `docs/design/hgl-rust/PLAN.md`.

use std::marker::PhantomData;

use crate::collections::{Collection, EntriesEdit, ListEdit, NullEdit, Nullable};
use crate::composite::{EntryParts, InPlace, Moved};
use crate::memory::{Out, Stored, Time, Wakes};
use crate::piece::{Cx, Fault, NodeDesc, Piece, Place};
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::wiring::{Wire, Wiring};

/// What a [`Replay`] publishes: each value, and how long after the start of its
/// graph. The plan keeps it, and all instances of the graph read it.
pub(crate) struct Cells<T>(pub(crate) Box<[(Time, T)]>);

registered! {
    [T: Stored] Cells<T> { Self(cells) }
}

impl<T> Cells<T> {
    /// Panics if a time is below 0 or not after the one before (CEVAL-2).
    pub(crate) fn new(cells: Vec<(Time, T)>) -> Self {
        let rising = cells.is_sorted_by(|(one, _), (next, _)| one < next);
        let first = cells.first().map_or(0, |(time, _)| *time);
        assert!(
            rising && first >= 0,
            "the cells of a trace have rising times, from 0 on"
        );
        Cells(cells.into_boxed_slice())
    }
}

/// What one cell of a trace does to the output of its source: a value is written
/// whole, and an edit of a set or a dictionary changes what is there (CEVAL-2).
/// It is `pub` only because [`Collection`] names it.
pub trait Publishes<T>: Stored {
    /// Publishes it. An output with parts tells `cx` which of them changed (TIME-3).
    #[doc(hidden)]
    fn publish(&self, out: &mut Out<'_, T>, at: Place, cx: &mut Cx<'_>) -> Result<(), Fault>;
}

impl<T: Stored + Clone> Publishes<T> for T {
    fn publish(&self, out: &mut Out<'_, T>, _: Place, _: &mut Cx<'_>) -> Result<(), Fault> {
        out.write(self.clone());
        Ok(())
    }
}

/// TYPE-16i. What a cell of the trace of a composite does to one leaf of it. A leaf with no
/// value has none to lose.
impl<T: Stored + Clone> Publishes<T> for Moved<T> {
    fn publish(&self, out: &mut Out<'_, T>, _: Place, _: &mut Cx<'_>) -> Result<(), Fault> {
        match self {
            Moved::Given(value) => out.write(value.clone()),
            Moved::Lost => out.invalidate(),
            Moved::Kept => {}
        }
        Ok(())
    }
}

/// Stands for the type of an endpoint and that of a cell or an observation of it, and
/// holds neither.
pub(crate) type Of<T, C> = fn((T, C)) -> (T, C);

/// A source that wakes itself for each of its [`Cells`] in turn. With none it
/// never wakes. `C` is what a cell holds.
pub(crate) struct Replay<T, C = T> {
    /// The cell that it wakes for.
    next: usize,
    wakes: Wakes,
    of: PhantomData<Of<T, C>>,
}

registered! {
    [T: Stored, C: Stored] Replay<T, C> { Self { next, wakes, of } }
}

impl<T: Stored + Default, C: Publishes<T>> Piece for Replay<T, C> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "replay",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    const STARTS: bool = true;
    type Consts = Cells<C>;
    type In = ();
    type Out = T;

    fn init(_: &Cells<C>) -> Result<Self, Fault> {
        Ok(Replay {
            next: 0,
            wakes: Wakes::new(),
            of: PhantomData,
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, cells: &Cells<C>, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wake_after(cells, cx.now(), 0);
        Ok(())
    }

    fn run(
        &mut self,
        cells: &Cells<C>,
        (): (),
        out: &mut Out<'_, T>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        // It may be walked again at one time, and then nothing is due.
        if self.wakes.delivered() {
            let (time, value) = &cells.0[self.next];
            value.publish(out, Self::DESC.at, cx)?;
            self.next += 1;
            self.wake_after(cells, cx.now(), *time);
        }
        Ok(())
    }
}

impl<T, C> Replay<T, C> {
    /// Asks for the wake of the next cell, if there is one. `now` is `passed`
    /// after the start.
    fn wake_after(&mut self, cells: &Cells<C>, now: Time, passed: Time) {
        if let Some((time, _)) = cells.0.get(self.next) {
            // No run gets to the last `i64`, so there is no cycle for it.
            self.wakes.at(now.saturating_add(time - passed));
        }
    }
}

/// A cell of the trace of a composite: what it does to the parts (TYPE-16).
struct PartsEdit<P: EntryParts>(P::Change);

registered! {
    [P: EntryParts] PartsEdit<P> { Self(change) }
}

impl<P: EntryParts> Publishes<InPlace<P>> for PartsEdit<P> {
    fn publish(
        &self,
        out: &mut Out<'_, InPlace<P>>,
        _: Place,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.change_parts(self.0.clone(), cx);
        Ok(())
    }
}

impl Wiring {
    /// Adds a source that publishes each value of `cells` so many microseconds
    /// after the start (CEVAL-1): a trace that an `eval` is given. Panics if the
    /// times do not rise from 0 on.
    ///
    /// ```no_run,standalone_crate
    /// #![forbid(unsafe_code)]
    /// use hgl_engine::Wiring;
    ///
    /// let mut wiring = Wiring::new();
    /// // `[1, _, 2]`
    /// let x = wiring.replay::<i64>(vec![(0, 1), (2, 2)]);
    /// wiring.result(x);
    /// ```
    pub fn replay<T: Stored + Clone + Default>(&mut self, cells: Vec<(Time, T)>) -> Wire<T> {
        self.node::<Replay<T>>(Cells::new(cells), ())
    }

    /// The same for a leaf of a composite, whose cells can take its value away (TYPE-16i).
    /// Panics if the times do not rise from 0 on.
    pub fn replay_moves<T: Stored + Clone + Default>(
        &mut self,
        cells: Vec<(Time, Moved<T>)>,
    ) -> Wire<T> {
        self.node::<Replay<T, Moved<T>>>(Cells::new(cells), ())
    }

    /// TST-16. Each replayed cell is one arrival, including before the minimum.
    pub fn replay_count<T: Stored + Clone, const MAX: usize, const MIN: usize>(
        &mut self,
        cells: Vec<(Time, T)>,
    ) -> Wire<crate::window::CountWindow<T, MAX, MIN>> {
        self.node::<Replay<crate::window::CountWindow<T, MAX, MIN>, T>>(Cells::new(cells), ())
    }

    /// The same for a set or a dictionary, whose cells are each a whole value or a
    /// change (TST-5, TYPE-16). Panics if the times do not rise from 0 on.
    pub fn replay_edits<T: Collection>(&mut self, cells: Vec<(Time, T::Edit)>) -> Wire<T> {
        self.node::<Replay<T, T::Edit>>(Cells::new(cells), ())
    }

    /// The same for a list that grows, which is the dictionary of its positions (MAP-6).
    pub fn replay_list<V: Stored + Clone>(
        &mut self,
        cells: Vec<(Time, ListEdit<V>)>,
    ) -> Wire<Dict<i64, V>> {
        self.node::<Replay<Dict<i64, V>, ListEdit<V>>>(Cells::new(cells), ())
    }

    /// The same for a nullable set, dictionary or list, where `E` is the edit of its V
    /// (TYPE-9).
    pub fn replay_nullable<T: Nullable + Default, E: Publishes<T>>(
        &mut self,
        cells: Vec<(Time, NullEdit<E>)>,
    ) -> Wire<T> {
        self.node::<Replay<T, NullEdit<E>>>(Cells::new(cells), ())
    }

    /// The same for a composite whose parts can lose their value, as those of a nullable do
    /// at a null: one source, whose cells each change the parts that they name.
    pub fn replay_parts<P: EntryParts>(&mut self, cells: Vec<(Time, P::Change)>) -> P::Wires {
        let cells = cells.into_iter();
        let cells = cells.map(|(time, change)| (time, PartsEdit::<P>(change)));
        let whole = self.node::<Replay<InPlace<P>, PartsEdit<P>>>(Cells::new(cells.collect()), ());
        self.parts(whole)
    }

    /// The same for a dictionary whose entries are structs, tuples or lists of a fixed
    /// length. A change gives the parts of an entry that it names (TYPE-16c).
    pub fn replay_entries<K: Key, P: EntryParts>(
        &mut self,
        cells: Vec<(Time, EntriesEdit<K, P>)>,
    ) -> Wire<Dict<K, InPlace<P>>> {
        self.node::<Replay<Dict<K, InPlace<P>>, EntriesEdit<K, P>>>(Cells::new(cells), ())
    }
}

impl<T: Stored + Clone, const MAX: usize, const MIN: usize>
    Publishes<crate::window::CountWindow<T, MAX, MIN>> for T
{
    fn publish(
        &self,
        out: &mut Out<'_, crate::window::CountWindow<T, MAX, MIN>>,
        _: Place,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.arrive(self.clone());
        Ok(())
    }
}
