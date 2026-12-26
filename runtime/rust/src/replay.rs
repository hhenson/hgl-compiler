//! The engine's own `replay`: a node that publishes what a list holds, each value
//! at its time (CEVAL-2, CEVAL-3). An `eval` of a test has one for each trace.
//!
//! Core's `replay` is HGL and needs `yield`. It takes over in slice 3e of
//! `docs/design/hgl-rust/PLAN.md`.

use std::marker::PhantomData;

use crate::memory::{Out, Stored, Time, Wakes};
use crate::piece::{Cx, Fault, NodeDesc, Piece, Place};
use crate::stored::registered;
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

/// A source that wakes itself for each of its [`Cells`] in turn. With none it
/// never wakes.
pub(crate) struct Replay<T> {
    /// The cell that it wakes for.
    next: usize,
    wakes: Wakes,
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: Stored] Replay<T> { Self { next, wakes, of } }
}

impl<T: Stored + Clone + Default> Piece for Replay<T> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "replay",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    const STARTS: bool = true;
    type Consts = Cells<T>;
    type In = ();
    type Out = T;

    fn init(_: &Cells<T>) -> Result<Self, Fault> {
        Ok(Replay {
            next: 0,
            wakes: Wakes::new(),
            of: PhantomData,
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, cells: &Cells<T>, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wake_after(cells, cx.now(), 0);
        Ok(())
    }

    fn run(
        &mut self,
        cells: &Cells<T>,
        (): (),
        out: &mut Out<'_, T>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        // It may be walked again at one time, and then nothing is due.
        if self.wakes.delivered() {
            let (time, value) = &cells.0[self.next];
            out.write(value.clone());
            self.next += 1;
            self.wake_after(cells, cx.now(), *time);
        }
        Ok(())
    }
}

impl<T> Replay<T> {
    /// Asks for the wake of the next cell, if there is one. `now` is `passed`
    /// after the start.
    fn wake_after(&mut self, cells: &Cells<T>, now: Time, passed: Time) {
        if let Some((time, _)) = cells.0.get(self.next) {
            // No run gets to the last `i64`, so there is no cycle for it.
            self.wakes.at(now.saturating_add(time - passed));
        }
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
}
