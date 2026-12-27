//! The readers in baseline/windows.hgl. Each digit reports one
//! observation of a window, so the record catches lost or repeated ticks.

use hgl_engine::window::{CountWindow, TimeWindow};
use hgl_engine::{Cx, Dict, Fault, Join, NodeDesc, Out, Piece, Place, Wire, Wiring, stored};

use super::members::{Act::Set, dict};

const fn desc(name: &'static str, line: u32) -> NodeDesc {
    NodeDesc {
        name,
        at: Place {
            file: "windows.hgl",
            line,
        },
    }
}

node! {
    /// TYPE-11. The two most recent ticks.
    Pair, 4, {}, (x: i64) -> CountWindow<i64, 2>,
    |_own, out, _cx| {
        if let Some(&v) = x.value() {
            out.arrive(v);
        }
    }
}

// END-9. Hundreds entered, tens left, units oldest if ready.
macro_rules! reader {
    ($name:ident, $line:literal, $window:ty) => {
        node! {
            /// A reader of arrivals, departures and contents.
            $name, $line, {}, (w: $window) -> i64,
            |_own, out, cx| {
                assert!(w.valid() && w.modified());
                assert_eq!(w.last_modified(), Some(cx.now()));
                let at = Self::DESC.at;
                let oldest = if w.all_valid() { *w.read(at)?.next().unwrap() } else { 0 };
                let came = w.delta_value(at).copied().unwrap_or(0);
                let left = w.removed_value(at).copied().unwrap_or(0);
                out.write(100 * came + 10 * left + oldest);
            }
        }
    };
}
reader!(ByCount, 18, CountWindow<i64, 2>);
reader!(ByTime, 25, TimeWindow<i64, 2, 0>);

/// The direct and member-local count graph.
pub fn counted(w: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    let pair = w.node::<Pair>((), (x,));
    w.node::<ByCount>((), (pair,))
}

/// The direct and member-local duration graph.
pub fn timed(w: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    let recent = w.time_window::<_, 2, 0>(x);
    w.node::<ByTime>((), (recent,))
}

/// MAP-5. Each member has its own count and history.
pub fn counts(w: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let xs = dict(
        w,
        vec![
            (0, vec![Set(1, 2)]),
            (1, vec![Set(2, 6)]),
            (2, vec![Set(1, 4)]),
            (3, vec![Set(1, 7), Set(2, 8)]),
        ],
    );
    w.map(
        const { &desc("counts", 34) },
        Join::Inner,
        (xs,),
        |m, (x,)| counted(m, x),
    )
}

/// MAP-5. The two members have different deadlines.
pub fn times(w: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let xs = dict(
        w,
        vec![
            (0, vec![Set(1, 2)]),
            (1, vec![Set(2, 6)]),
            (3, vec![Set(1, 7)]),
        ],
    );
    w.map(
        const { &desc("times", 35) },
        Join::Inner,
        (xs,),
        |m, (x,)| timed(m, x),
    )
}

/// CTRL-2, END-9. Key 2 joins on both a departure and an arrival.
pub fn joined(w: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let xs = dict(w, vec![(0, vec![Set(1, 1)]), (3, vec![Set(2, 2)])]);
    let x = w.replay(vec![(0, 2), (1, 4), (3, 7)]);
    let recent = w.time_window::<_, 2, 0>(x);
    w.map(const { &desc("joined", 38) }, Join::Inner, (xs,), |m, _| {
        let shared = m.outer(recent);
        m.node::<ByTime>((), (shared,))
    })
}
