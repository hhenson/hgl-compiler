//! A connection seen as a `signal` (TYPE-12): when it ticks, and whether it is valid.

use hgl_engine::composite::Both;
use hgl_engine::{
    Cx, Fault, In, NodeDesc, Out, Piece, Signal, StructType, StructWire, Time, Wire, Wiring, stored,
};

use crate::common::branches::{IF, desc};
use crate::common::members::drive;
use crate::common::refs::row;

node! {
    /// 1 for a tick of the signal, and 0 where it is not valid as the node wakes.
    Heard, 1, {}, (tick: Signal) -> i64,
    |_own, out, _cx| {
        if tick.modified() {
            out.write(1);
        } else if !tick.valid() {
            out.write(0);
        }
    }
}

const QUOTE: &StructType = &StructType {
    name: "Quote",
    open: false,
    parents: &[],
};

/// What [`Heard`] says of the signal that `wire` makes, with the time of each.
fn heard(wire: impl FnOnce(&mut Wiring) -> Wire<i64>) -> Vec<(Time, i64)> {
    let mut wiring = Wiring::new();
    let result = wire(&mut wiring);
    wiring.result(result);
    let mut said = Vec::new();
    drive(
        wiring,
        |_| {},
        |time, view: In<'_, i64>| {
            if view.modified() {
                said.extend(view.value().map(|value| (time, *value)));
            }
        },
    )
    .unwrap();
    said
}

/// END-2, TYPE-12: each publication is a tick, an equal value too.
#[test]
fn an_equal_value_is_a_tick() {
    let said = heard(|w| {
        let x = row(w, "7 7 _ 7");
        let tick = w.signal(&x);
        w.node::<Heard>((), (tick,))
    });
    assert_eq!(said, [(0, 1), (1, 1), (3, 1)]);
}

/// END-4: a loss is no tick, and leaves the signal without validity until the next value.
#[test]
fn a_loss_ends_the_validity() {
    let said = heard(|w| {
        let x = row(w, "7 null null 7");
        let tick = w.signal(&x);
        w.node::<Heard>((), (tick,))
    });
    assert_eq!(said, [(0, 1), (1, 0), (3, 1)]);
}

/// TYPE-5, TYPE-12: a struct ticks as any part of it does, once a cycle, and stays valid
/// while one part is. The loss of one is a tick of the whole, and that of the last is none
/// (END-3, END-4). So do a tuple and a list, of any number of parts.
#[test]
fn a_part_ticks_for_the_whole() {
    let rows = ["1 _ 2 _ null", "_ 5 6 _ _ null"];
    let expected = [(0, 1), (1, 1), (2, 1), (4, 1), (5, 0)];
    let of_struct = heard(|w| {
        let [bid, ask] = rows.map(|cells| row(w, cells));
        let quote = StructWire::new(QUOTE, [("bid", bid.into()), ("ask", ask.into())]);
        let tick = w.signal(&quote);
        w.node::<Heard>((), (tick,))
    });
    assert_eq!(of_struct, expected);
    let of_tuple = heard(|w| {
        let [first, second] = rows.map(|cells| row(w, cells));
        let rest = Both {
            first: second,
            rest: (),
        };
        let tick = w.signal(&Both { first, rest });
        w.node::<Heard>((), (tick,))
    });
    assert_eq!(of_tuple, expected);
    let of_list = heard(|w| {
        let parts = ["1", "_ 1", "_ _", "_ _ 1", "_ _ 1"].map(|cells| row(w, cells));
        let tick = w.signal(&parts);
        w.node::<Heard>((), (tick,))
    });
    assert_eq!(of_list, [(0, 1), (1, 1), (2, 1)]);
}

/// UNIT-8, FN-3: what is left out is one connection of its type, so two equal calls with it
/// have equal inputs. An input of an `eval` stays apart from it, and from any other.
#[test]
fn what_is_left_out_is_one_connection() {
    let mut wiring = Wiring::new();
    let first = wiring.silent::<i64>();
    assert!(wiring.silent::<i64>().node() == first.node());
    assert!(wiring.silent::<bool>().node() != first.node());
    let input = wiring.silent_input::<i64>();
    assert!(input.node() != first.node());
    assert!(wiring.silent_input::<i64>().node() != input.node());
    let absent = StructWire::default();
    let signal = wiring.signal(&absent);
    assert!(wiring.silent::<Signal>().node() == signal.node());
}

/// TIME-9a.1: a struct that is not there has no part to tick.
#[test]
fn a_null_struct_never_ticks() {
    let said = heard(|w| {
        let tick = w.signal(&StructWire::default());
        w.node::<Heard>((), (tick,))
    });
    assert!(said.is_empty());
}

/// CTRL-2: a branch that starts samples a value from before, whether the signal is made
/// inside or outside. One that never was ticks with its first value.
#[test]
fn a_branch_that_starts_hears_a_tick() {
    let branch = |cells: &str, inside: bool| {
        heard(|w| {
            let open = w.replay(vec![(0, false), (2, true)]);
            let x = row(w, cells);
            let tick = w.signal(&x);
            w.if_then(IF, open, |b| {
                let tick = if inside {
                    let x = b.outer(x);
                    b.signal(&x)
                } else {
                    b.outer(tick)
                };
                b.node::<Heard>((), (tick,))
            })
        })
    };
    for inside in [false, true] {
        assert_eq!(branch("1 _ _ 2", inside), [(2, 1), (3, 1)]);
        assert_eq!(branch("_ _ _ 2", inside), [(3, 1)]);
    }
}

/// CTRL-13: a selection gives one of two signals, and a new one is a tick if it is valid.
#[test]
fn a_branch_gives_a_signal() {
    let said = heard(|w| {
        let side = w.replay(vec![(0, true), (1, false), (3, true)]);
        let (bid, ask) = (row(w, "1 _ 2"), row(w, "5"));
        let (bid, ask) = (w.signal(&bid), w.signal(&ask));
        let tick = w.if_else(IF, side, |b| b.outer(bid), |b| b.outer(ask));
        w.node::<Heard>((), (tick,))
    });
    assert_eq!(said, [(0, 1), (1, 1), (3, 1)]);
}

/// FN-3: two signals of one connection are one node, and a signal stays what it is.
#[test]
fn a_connection_has_one_signal() {
    let mut w = Wiring::new();
    let [x, y] = ["1", "2"].map(|cells| row(&mut w, cells));
    let tick = w.signal(&x);
    assert!(w.signal(&x).node() == tick.node());
    assert!(w.signal(&tick).node() == tick.node());
    assert!(w.signal(&y).node() != tick.node());
    assert!(w.signal(&[x, y]).node() == w.signal(&[x, y]).node());
}

/// TYPE-5: a composite has one node over all its parts, however many.
#[test]
fn a_composite_has_one_node() {
    let mut w = Wiring::new();
    let parts = ["1"; 5].map(|cells| row(&mut w, cells));
    let tick = w.signal(&parts);
    let heard = w.node::<Heard>((), (tick,));
    w.result(heard);
    assert_eq!(w.plan().nodes(), 5 + 2);
}

/// A signal of another wiring is refused where it is given, as any other wire is.
#[test]
#[should_panic = "a wire of one wiring used in another"]
fn a_signal_of_another_wiring_is_refused() {
    let (mut one, mut other) = (Wiring::new(), Wiring::new());
    let x = row(&mut one, "1");
    let tick = one.signal(&x);
    other.signal(&tick);
}
