//! Structs and lists of a fixed length between nodes, each part in place
//! (TYPE-5, TIME-7, TIME-9).

use hgl_engine::composite::{Both, Moved, position, slot};
use hgl_engine::{In, Time, Wire, Wiring};

use crate::common::composites::{
    Changed, Ladder, Losing, Nested, Split, Spread, Sum, Total, Watch,
};
use crate::common::members::drive;

/// What the graph that `wire` makes gives, with the time of each.
fn values(wire: impl FnOnce(&mut Wiring) -> Wire<i64>) -> Vec<(Time, i64)> {
    let mut wiring = Wiring::new();
    let result = wire(&mut wiring);
    wiring.result(result);
    let mut values = Vec::new();
    drive(
        wiring,
        |_| {},
        |time, view: In<'_, i64>| {
            if view.modified() {
                values.extend(view.value().map(|value| (time, *value)));
            }
        },
    )
    .unwrap();
    values
}

/// TYPE-5, TIME-7: a whole write ticks each part, and the node that reads both runs
/// once. There is no node for a part.
#[test]
fn a_graph_reads_the_parts_of_an_output() {
    let spread = |wiring: &mut Wiring| {
        let x = wiring.replay(vec![(0, 5), (1, 6)]);
        let quote = wiring.node::<Split>((), (x,));
        let quote = wiring.parts(quote);
        wiring.node::<Spread>((), (quote.rest.first, quote.first))
    };
    assert_eq!(values(spread), [(0, 2), (1, 2)]);
    let mut wiring = Wiring::new();
    let result = spread(&mut wiring);
    wiring.result(result);
    assert_eq!(wiring.plan().nodes(), 3);
}

/// FN-3: a part is one connection, however often the output is taken apart.
#[test]
fn an_output_has_the_same_parts_each_time() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 5)]);
    let quote = wiring.node::<Split>((), (x,));
    let (one, two) = (wiring.parts(quote), wiring.parts(quote));
    assert!(one.first.node() == two.first.node());
    assert!(one.rest.first.node() == two.rest.first.node());
    assert!(one.first.node() != one.rest.first.node());
}

/// TIME-2: a reader of a part runs after the node that gives it, also where its
/// other input is of a lower rank.
#[test]
fn a_reader_of_a_part_comes_after_its_node() {
    let made = values(|wiring| {
        let x = wiring.replay(vec![(0, 5), (1, 7)]);
        let quote = wiring.node::<Split>((), (x,));
        let quote = wiring.parts(quote);
        wiring.node::<Spread>((), (x, quote.first))
    });
    assert_eq!(made, [(0, 1), (1, 1)]);
}

/// A part can be the result of a run.
#[test]
fn a_part_is_a_result() {
    let made = values(|wiring| {
        let x = wiring.replay(vec![(0, 5), (2, 7)]);
        let quote = wiring.node::<Split>((), (x,));
        wiring.parts(quote).rest.first
    });
    assert_eq!(made, [(0, 6), (2, 8)]);
}

/// TIME-9, TYPE-5: an input whose parts come from two nodes. It wakes for each, and
/// is all valid once both have a value.
#[test]
fn an_input_is_the_connections_of_its_parts() {
    let made = values(|wiring| {
        let bid = wiring.replay(vec![(0, 1), (2, 2)]);
        let ask = wiring.replay(vec![(1, 3)]);
        let rest = Both {
            first: ask,
            rest: (),
        };
        wiring.node::<Sum>((), (Both { first: bid, rest },))
    });
    assert_eq!(made, [(1, 4), (2, 5)]);
}

/// The parts of an output given on whole, to a node that reads a list.
#[test]
fn a_node_reads_the_list_of_another() {
    let made = values(|wiring| {
        let x = wiring.replay(vec![(0, 1), (1, 2)]);
        let ladder = wiring.node::<Ladder>((), (x,));
        let ladder = wiring.parts(ladder);
        wiring.node::<Total>((), (ladder,))
    });
    assert_eq!(made, [(0, 6), (1, 12)]);
}

/// Each part at its own depth has its own place.
#[test]
fn a_part_is_found_at_any_depth() {
    let read = |pick: usize| {
        values(|wiring| {
            let x = wiring.replay(vec![(0, 7)]);
            let made = wiring.node::<Nested>((), (x,));
            let made = wiring.parts(made);
            match pick {
                3 => made.rest.first.first,
                pick => made.first[pick],
            }
        })
    };
    assert_eq!(
        [0, 1, 2, 3].map(read),
        [[(0, 7)], [(0, 8)], [(0, 9)], [(0, 70)]]
    );
}

/// END-4, END-5: an output that loses its value takes its parts along, once.
#[test]
fn the_parts_go_with_the_whole() {
    let made = values(|wiring| {
        let x = wiring.replay(vec![(0, 1), (1, 4), (2, 5), (3, 2)]);
        let quote = wiring.node::<Losing>((), (x,));
        let quote = wiring.parts(quote);
        wiring.node::<Watch>((), (quote.rest.first,))
    });
    assert_eq!(made, [(0, 1), (1, -1), (3, 1)]);
}

/// EXPR-7: from the end below zero, and nothing outside.
#[test]
fn a_position_counts_from_either_end() {
    let list = [10, 20, 30];
    let found = [0, 2, 3, -1, -3, -4, i64::MIN, i64::MAX].map(|at| position(&list, at));
    let expected = [
        Some(10),
        Some(30),
        None,
        Some(30),
        Some(10),
        None,
        None,
        None,
    ];
    assert_eq!(found, expected);
    // TYPE-16f. A position of a change counts from the start alone.
    let found = [0, 2, 3, -1, i64::MIN, i64::MAX].map(|at| slot(3, at));
    assert_eq!(found, [Some(0), Some(2), None, None, None, None]);
}

/// END-3, TYPE-16h, TYPE-16i: a trace takes one part away, then one that is not there, which
/// is no tick, then the last one, which leaves nothing published, and gives one again.
#[test]
fn a_trace_takes_parts_away() {
    let made = values(|wiring| {
        let bid = wiring.replay_moves(vec![
            (0, Moved::Given(1)),
            (3, Moved::Lost),
            (4, Moved::Given(3)),
        ]);
        let ask = wiring.replay_moves(vec![
            (0, Moved::Given(2)),
            (1, Moved::Lost),
            (2, Moved::Lost),
            (5, Moved::Kept),
        ]);
        let rest = Both {
            first: ask,
            rest: (),
        };
        wiring.node::<Changed>((), (Both { first: bid, rest },))
    });
    assert_eq!(made, [(0, 102), (1, 7), (3, -1), (4, 300)]);
}

/// TIME-3, TIME-7, END-4, END-11. Watch publishes zero on a spurious
/// visit, even where the ask still holds its previous value.
#[test]
fn a_bid_alone_never_visits_the_ask_reader() {
    let made = values(|wiring| {
        let x = wiring.replay(vec![(0, 1), (1, 2), (2, 3), (3, -1), (4, -2), (5, 4)]);
        let quote = wiring.node::<crate::common::composites::PartialQuote>((), (x,));
        let parts = wiring.parts(quote);
        wiring.node::<Watch>((), (parts.rest.first,))
    });
    assert_eq!(made, [(1, 1), (3, -1), (5, 1)]);
}
