//! The scalar branches of branches.hgl, and runs checked against an
//! independent model of selector changes, input losses and fresh state.

use hgl_engine::{
    Alarm, Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Place, Time, Timer, Wire, Wiring,
    stored,
};

use super::START;
use super::keyed::Counted;
use super::members::Act::{Clear, Remove, Set};
use super::members::{MAP, Random, dict, drive, maybe};
use super::refs::row;
use super::waits::PastAlarm;

/// A location in the scalar branch programs.
pub const fn desc(name: &'static str, line: u32) -> NodeDesc {
    NodeDesc {
        name,
        at: Place {
            file: "branches.hgl",
            line,
        },
    }
}

/// A switch host.
pub const SWITCH: &NodeDesc = &desc("switch", 10);
/// An if host.
pub const IF: &NodeDesc = &desc("if", 4);

timed! {
    /// TIME-11. The first evaluation brings the wake set by start forward.
    EarlierAlarm, 101, Alarm {}, (x: i64) -> i64,
    start |timer, cx| { timer.after(5, cx, Self::DESC.at)?; },
    |own, out, cx| {
        if x.modified() {
            own.timer.after(4, cx, Self::DESC.at)?;
            out.write(*x.value().unwrap());
        } else if own.timer.is_due() {
            out.write(-1);
        }
    }
}

node! {
    /// CTRL-2, TIME-11. Only a joint publication arms this timer.
    TogetherAlarm, 102, { alarm: Alarm = Alarm::new() }, (x: i64, y: i64) -> i64,
    |own, out, cx| {
        if x.modified() && y.modified() {
            own.alarm.after(4, cx, Self::DESC.at)?;
            out.write(5);
        } else if own.alarm.is_due() {
            out.write(-5);
        } else {
            out.write(0);
        }
    }
    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Alarm(&mut self.alarm))
    }
}

/// CTRL-13. Both cases give a pre-existing connection.
pub fn shared(w: &mut Wiring, repeat: bool) -> Wire<i64> {
    let (side, bid) = if repeat {
        (vec![(0, true), (1, true), (2, false)], "7 _ 8")
    } else {
        (
            vec![(0, true), (1, false), (2, false), (3, true)],
            "7 _ _ 8",
        )
    };
    let side = w.replay(side);
    let bid = row(w, bid);
    w.if_else(IF, side, |b| b.outer(bid), |b| b.outer(bid))
}

/// CTRL-13, CRUN-2. A second price held at the flip.
pub fn price(w: &mut Wiring, ask: &str) -> Wire<i64> {
    let side = w.replay(vec![(0, true), (1, false)]);
    let bid = row(w, "7");
    let ask = row(w, ask);
    w.if_else(IF, side, |b| b.outer(bid), |b| b.outer(ask))
}

/// CTRL-3. A missing else gives nothing.
pub fn gated(w: &mut Wiring) -> Wire<i64> {
    let side = w.replay(vec![(0, true), (1, false), (3, true)]);
    let x = row(w, "5 _ 6");
    w.if_then(IF, side, |b| b.outer(x))
}

/// CTRL-6. All three cases and the default, with a tick on the default.
pub fn choose(w: &mut Wiring) -> Wire<i64> {
    let route = row(w, "1 3 2 4 _ 1");
    let [a, b, c, d] = ["7", "8", "9", "10 _ _ _ 11"].map(|r| row(w, r));
    w.switch(SWITCH, route, |cases| {
        cases.case(1, |i| i.outer(a));
        cases.case(2, |i| i.outer(b));
        cases.case(3, |i| i.outer(c));
        cases.default(|i| i.outer(d));
    })
}

fn counted(w: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    let x = w.outer(x);
    w.node::<Counted>((), (x,))
}

/// CTRL-2. A repeat keeps state and re-entry starts afresh.
pub fn counter(w: &mut Wiring) -> Wire<i64> {
    let side = w.replay(vec![(0, true), (1, true), (2, false), (4, true)]);
    let x = row(w, "1 2 3 4");
    w.if_then(IF, side, |b| counted(b, x))
}

/// CTRL-2. The condition itself loses its value and returns.
pub fn returns(w: &mut Wiring) -> Wire<i64> {
    let present = w.replay(vec![(0, true), (2, false), (3, true)]);
    let side = w.replay(vec![(0, true)]);
    let side = w.if_then(IF, present, |b| b.outer(side));
    let x = row(w, "1 2");
    w.if_then(IF, side, |b| counted(b, x))
}

/// CTRL-2. The old alarm must not reach the new child.
pub fn cancelled(w: &mut Wiring) -> Wire<i64> {
    let side = w.replay(vec![(0, true), (1, false), (2, true)]);
    let x = row(w, "3");
    w.if_then(IF, side, |b| {
        let x = b.outer(x);
        b.node::<PastAlarm>((), (x,))
    })
}

/// CTRL-2, MAP-7. One switch per member, using a split and a whole input.
pub fn in_map(w: &mut Wiring) -> Wire<Dict<i64, i64>> {
    // TST-5, CEVAL-3. Each dictionary literal replaces the whole input.
    let d = dict(
        w,
        vec![
            (0, vec![Set(1, 1), Set(2, 2)]),
            (1, vec![Remove(1), Set(2, 1)]),
            (2, vec![Remove(2), Set(1, 2)]),
        ],
    );
    let x = row(w, "7 8");
    w.map(MAP, Join::Inner, (d,), |m, (route,)| {
        let x = m.outer(x);
        m.switch(SWITCH, route, |cases| {
            cases.case(1, |b| counted(b, x));
            cases.default(|b| b.outer(x));
        })
    })
}

node! {
    /// A selector that changes at every wake.
    Toggle, 1, { side: bool = false }, () -> bool,
    |own, out, _cx| {
        own.side = !own.side;
        out.write(own.side);
    }
}

node! {
    /// Count valid inputs and require a stop even without a nested host.
    StoppingCounter, 44, { count: i64 = 0 }, (x: i64) -> i64,
    |own, out, _cx| {
        if x.valid() {
            own.count += 1;
            out.write(own.count);
        }
    }
    const STOPS: bool = true;
}

node! {
    /// Sum of the counters of the live keys.
    Total, 43, {}, (d: Dict<i64, i64>) -> i64,
    |_own,out,_cx| {
        out.write(d.keys().filter_map(|key| d.get(key)?.value()).sum());
    }
}

/// CTRL-2, MAP-7. A new map sees every held key.
pub fn in_branch(w: &mut Wiring) -> Wire<i64> {
    map_in_branch(w, None, |m, x| m.node::<Counted>((), (x,)))
}

/// The held-key replay, optionally with a second arm to measure warm flips.
pub fn map_in_branch(
    w: &mut Wiring,
    other: Option<i64>,
    member: impl FnOnce(&mut Wiring, Wire<i64>) -> Wire<i64>,
) -> Wire<i64> {
    let mut sides = vec![(0, false), (1, true), (3, false), (4, true)];
    let mut inputs = vec![(0, vec![Set(1, 1)]), (2, vec![Set(1, 2), Set(2, 3)])];
    if other.is_some() {
        // Extend the counts run with changed keys and an empty map at exit.
        sides.extend([(5, false), (7, true), (9, false), (11, true)]);
        inputs.extend([
            (6, vec![Clear, Set(3, 7), Set(4, 8)]),
            (8, vec![Clear]),
            (10, vec![Set(1, 9), Set(2, 10)]),
        ]);
    }
    let side = w.replay(sides);
    let d = dict(w, inputs);
    map_counts(w, side, d, other, |m, _, x| member(m, x))
}

/// CTRL-2, MAP-7. Sum the live members of a map in the selected branch.
pub fn map_counts(
    w: &mut Wiring,
    side: Wire<bool>,
    d: Wire<Dict<i64, i64>>,
    other: Option<i64>,
    member: impl FnOnce(&mut Wiring, Wire<Dict<i64, i64>>, Wire<i64>) -> Wire<i64>,
) -> Wire<i64> {
    let counts = |b: &mut Wiring| {
        let d = b.outer(d);
        let counts = b.map(MAP, Join::Inner, (d,), |m, (x,)| member(m, d, x));
        b.node::<Total>((), (counts,))
    };
    if let Some(value) = other {
        let other = w.replay(vec![(0, value)]);
        w.if_else(IF, side, counts, |b| b.outer(other))
    } else {
        w.if_then(IF, side, counts)
    }
}

node! {
    /// An observable sink, even when the result is unused (FN-3).
    Check, 52, {}, (x: i64) -> (),
    |_own,_out,_cx| {
        if x.value() == Some(&0) {
            return Err(Fault::new("numeric.division_by_zero", Self::DESC.at));
        }
    }
    const SINK: bool = true;
}

/// FN-3. The host stays although no node reads it.
pub fn sink(w: &mut Wiring) {
    let side = w.replay(vec![(0, false), (1, true)]);
    let x = row(w, "0");
    w.if_then(IF, side, |b| {
        let x = b.outer(x);
        b.node::<Check>((), (x,));
        x
    });
}

node! {
    /// CTRL-2. A held input must look new, with the time of this start.
    Seen, 20, { n: i64 = 0 }, (x: i64) -> i64,
    |own,out,cx| {
        if let Some(&value) = x.value() {
            assert!(x.modified());
            assert_eq!(x.last_modified(), Some(cx.now()));
            own.n += 1;
            out.write(own.n * 100 + value);
        } else {
            assert!(x.lost());
            out.invalidate();
        }
    }
}

/// A switch between a stateful branch and an outer result (CTRL-13).
fn selected(w: &mut Wiring, key: Wire<i64>, input: Wire<i64>) -> Wire<i64> {
    w.switch(SWITCH, key, |cases| {
        cases.case(0, |b| b.outer(input));
        cases.default(|b| {
            let input = b.outer(input);
            b.node::<Seen>((), (input,))
        });
    })
}

/// CTRL-2, CTRL-13. Each position is a publication, loss or silence.
type Change = Option<Option<i64>>;

fn change(rng: &mut Random, limit: u64, least: i64) -> Change {
    match rng.below(6) {
        0 => Some(None),
        1..=3 => None,
        _ => Some(Some(least + rng.below(limit))),
    }
}

/// The selector and input in one cycle, and the enclosing selector of a nested switch.
#[derive(Clone, Copy)]
struct Event {
    key: Change,
    input: Change,
    outer: Change,
}

#[derive(Default)]
struct Model {
    key: Option<i64>,
    input: Option<i64>,
    outer: Option<i64>,
    count: i64,
    held: Option<i64>,
    stamp: Option<Time>,
}

impl Model {
    fn step(&mut self, e: Event, t: Time, nested: bool) -> (Option<i64>, Option<Time>, bool) {
        let old = (self.key, self.outer);
        self.key = e.key.unwrap_or(self.key);
        self.input = e.input.unwrap_or(self.input);
        if nested {
            self.outer = e.outer.unwrap_or(self.outer);
        }
        let fresh = old != (self.key, self.outer);
        if fresh {
            self.count = 0;
        }
        let had = self.held.is_some();
        if fresh || e.input.is_some() {
            self.held = match (self.key, self.input) {
                _ if nested && self.outer.is_none() => None,
                (Some(0), x) => x,
                (Some(_), Some(x)) => {
                    self.count += 1;
                    Some(self.count * 100 + x)
                }
                _ => None,
            };
            self.stamp = self.held.map(|_| START + t);
        }
        (self.held, self.stamp, had && self.held.is_none())
    }
}

/// CTRL-2, CTRL-13. Compare every cycle in the root, a map member and
/// another switch. The member reads the streams through whole ports.
pub fn random(seed: u64, steps: Time) {
    let mut rng = Random::new(seed);
    let events: Vec<_> = (0..steps)
        .map(|_| Event {
            key: change(&mut rng, 3, 0),
            input: change(&mut rng, 9, 1),
            outer: change(&mut rng, 2, 0),
        })
        .collect();
    let script = |field: fn(Event) -> Change| {
        (0..)
            .zip(&events)
            .filter_map(|(t, e)| Some((t, field(*e)?)))
            .collect()
    };
    for depth in 0..3 {
        let mut w = Wiring::new();
        let key = maybe(&mut w, script(|e| e.key));
        let input = maybe(&mut w, script(|e| e.input));
        let mut model = Model::default();
        let mut next = 0;
        let mut check = |t: Time, result: In<'_, i64>| {
            let mut expected = None;
            while next <= t {
                expected = Some(model.step(events[next as usize], next, depth == 2));
                next += 1;
            }
            let actual = (
                result.value().copied(),
                result.last_modified(),
                result.lost(),
            );
            assert_eq!(Some(actual), expected, "seed {seed}, depth {depth}, t {t}");
        };
        if depth == 1 {
            let d = dict(&mut w, vec![(0, vec![Set(1, 1)])]);
            let result = w.map(MAP, Join::Inner, (d,), |m, (_,)| {
                let key = m.outer(key);
                let input = m.outer(input);
                selected(m, key, input)
            });
            w.result(result);
            drive(
                w,
                |_| {},
                |t, d: In<'_, Dict<i64, i64>>| check(t, d.get(1).unwrap()),
            )
            .unwrap();
        } else {
            let result = if depth == 0 {
                selected(&mut w, key, input)
            } else {
                let outer = maybe(&mut w, script(|e| e.outer));
                w.switch(SWITCH, outer, |cases| {
                    cases.default(|b| {
                        let key = b.outer(key);
                        let input = b.outer(input);
                        selected(b, key, input)
                    });
                })
            };
            w.result(result);
            drive(w, |_| {}, check).unwrap();
        }
    }
}
