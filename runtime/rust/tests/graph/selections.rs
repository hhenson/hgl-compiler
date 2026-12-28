//! Hand-wired selections. Keys 1 and 2 stand for "a" and "b" as in refs.rs.
//! Compare what the reader sees, including quiet cycles and losses.

use std::sync::Arc;

use hgl_engine::{Cx, Dict, Fault, Fields, In, Join, NodeDesc, Out, Piece, Wiring, stored};

use crate::common::Alone;
use crate::common::members::Act::{Clear, Remove, Set};
use crate::common::members::{MAP, Random, dict, drive, maybe, value};
use crate::common::refs::{Activity, Entry, QuoteAt, RefModified, Sample, desc, keyed, row, shows};

type Quote = Fields<i64, 2>;

node! {
    /// The book in examples.changed_endpoint, then edits to either entry.
    Book, 1, {}, (edit: i64) -> Dict<i64, Quote>,
    |_own, out, cx| {
        let both = || Quote::new(cx, [Some(1), Some(9)]);
        let bid = || Quote::new(cx, [Some(2), None]);
        match edit.value() {
            Some(0) => {
                out.set(1, both());
                out.set(2, bid());
            }
            Some(1) => out.set(1, both()),
            Some(2) => out.set(2, bid()),
            Some(3) => out.remove(1),
            Some(4) => out.remove(2),
            Some(5) => out.set(2, both()),
            Some(6) => out.set(1, bid()),
            Some(8) => out.set(1, Quote::new(cx, [None, None])),
            Some(9) => {
                out.set(1, both());
                out.set(1, bid());
            }
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Delta {
    updated: Vec<(usize, i64)>,
    removed: Vec<usize>,
}

fn delta(quote: In<'_, Quote>) -> Delta {
    Delta {
        updated: quote
            .updated_fields()
            .map(|(i, field)| (i, *field.value().unwrap()))
            .collect(),
        removed: quote.removed_fields().collect(),
    }
}

/// CTRL-13. examples.changed_endpoint.by_key, including a silent new target.
/// The old target can also disappear before the reader moves.
#[test]
fn a_lost_field_is_removed() {
    for edits in ["0", "0 3", "0 6"] {
        let mut w = Wiring::new();
        let edit = row(&mut w, edits);
        let book = w.node::<Book>((), (edit,));
        let key = row(&mut w, "1 2");
        let selected = w.select(book, key);
        w.result(selected);
        let mut seen = Vec::new();
        drive(
            w,
            |_| {},
            |_, quote: In<'_, Quote>| {
                assert!(quote.modified());
                seen.push(delta(quote));
            },
        )
        .unwrap();
        assert_eq!(
            seen,
            [
                Delta {
                    updated: vec![(0, 1), (1, 9)],
                    removed: vec![]
                },
                Delta {
                    updated: vec![(0, 2)],
                    removed: vec![1]
                },
            ]
        );
    }
}

node! {
    /// TIME-7, TIME-9, CTRL-13. Inspect both views even on a quiet walk.
    Compare, 7, {}, (step: i64, book: Dict<i64, Quote>, selected: Quote) -> i64,
    |_own, out, _cx| {
        let direct = book.get(1).expect("the key stays a member");
        assert_eq!(direct.valid(), selected.valid());
        assert_eq!(direct.modified(), selected.modified());
        assert_eq!(direct.lost(), selected.lost());
        assert_eq!(delta(direct), delta(selected));
        for i in 0..2 {
            assert_eq!(direct.field(i).held_before(), selected.field(i).held_before());
            assert_eq!(direct.field(i).lost(), selected.field(i).lost());
        }
        match step.value() {
            Some(1) => {
                assert!(direct.field(0).held_before());
                assert_eq!(delta(direct).removed, [1]);
            }
            Some(2) => assert_eq!(book.removed().collect::<Vec<_>>(), [1]),
            Some(3) => assert!(!book.modified()),
            Some(4) => assert!(!direct.field(0).held_before()),
            Some(5) => {
                assert!(!direct.field(1).lost());
                assert!(!selected.field(1).lost());
            }
            Some(6) => {
                for quote in [direct, selected] {
                    assert!(quote.field(0).held_before());
                    assert!(quote.field(1).lost());
                    assert_eq!(delta(quote).removed, [1]);
                }
            }
            _ => {}
        }
        if selected.modified() {
            out.write(*selected.field(0).value().unwrap());
        } else if selected.lost() {
            out.write(-1);
        }
    }
}

fn compare_writes(steps: &str, edits: &str, expected: &str) {
    shows(expected, |w| {
        let step = row(w, steps);
        let edit = row(w, edits);
        let book = w.node::<Book>((), (edit,));
        let one = row(w, "1");
        let selected = w.select(book, one);
        w.node::<Compare>((), (step, book, selected))
    });
}

/// TIME-7, TIME-9, END-4. A whole write can remove just the ask, then
/// the last field. Repeating the empty write is silent until recovery.
#[test]
fn direct_and_selected_readers_agree_across_replacement_and_loss() {
    compare_writes("0 1 2 3 4", "0 6 8 8 1", "1 2 -1 _ 1");
}

/// TIME-7, END-5. An ask added and omitted within one evaluation
/// never reached either reader, so neither observes a loss.
#[test]
fn an_intermediate_ask_does_not_leave_a_loss() {
    compare_writes("0 5", "6 9", "2 2");
}

node! {
    /// A member loses the entire quote and republishes just its bid.
    Recover, 8, {}, (price: i64) -> Quote,
    |_own, out, cx| {
        match price.value() {
            Some(1) => out.write(Quote::new(cx, [Some(1), Some(9)])),
            Some(0) => out.write(Quote::default()),
            Some(&price) => out.set_field(0, price),
            None => {}
        }
    }
}

/// CTRL-13, TIME-2. The last two walks share a time. The recovery
/// still removes the ask held before the first walk at that time.
#[test]
fn a_partial_recovery_keeps_the_pre_cycle_fields() {
    let mut w = Wiring::new();
    let prices = dict(
        &mut w,
        vec![
            (1, vec![Set(1, 1)]),
            (2, vec![Set(1, 0)]),
            (3, vec![Set(1, 2)]),
        ],
    );
    let book = w.map(MAP, Join::Inner, (prices,), |m, (v,)| {
        m.node::<Recover>((), (v,))
    });
    let one = value(&mut w, vec![(1, 1)]);
    let selected = w.select(book, one);
    let step = value(&mut w, vec![(1, 0), (2, 0), (3, 6)]);
    let result = w.node::<Compare>((), (step, book, selected));
    w.result(result);
    let mut run = Alone::start(&Arc::new(w.plan()), 9).unwrap();
    run.wake(one.node());
    for (now, expected) in [(10, 1), (11, -1), (11, 2)] {
        run.wake(prices.node());
        run.wake(step.node());
        run.cycle(now).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&expected));
    }
    run.stop().unwrap();
}

/// TIME-10, CTRL-13, END-4. A model with no slots or stamps. A write of
/// the same value still ticks. After a loss the reader holds neither field.
#[test]
fn graph_and_node_match_the_readers_previous_snapshot() {
    let steps = if cfg!(miri) { 25 } else { 2000 };
    let mut random = Random::new(3860);
    let script: Vec<_> = (0..steps)
        .map(|_| (random.below(4), random.below(8)))
        .collect();
    for node in [false, true] {
        let mut w = Wiring::new();
        let column = |i: fn(&(i64, i64)) -> i64| {
            (0..).zip(script.iter().map(|pair| Some(i(pair)))).collect()
        };
        let key = maybe(&mut w, column(|p| p.0));
        let edit = maybe(&mut w, column(|p| p.1));
        let book = w.node::<Book>((), (edit,));
        let selected = if node {
            let named = w.node::<QuoteAt>((), (key, book));
            w.follow(named)
        } else {
            w.select(book, key)
        };
        w.result(selected);
        let mut entries = [None; 4];
        let mut previous: Option<[Option<i64>; 2]> = None;
        let mut last = 0;
        let mut cycles = 0;
        drive(
            w,
            |_| {},
            |time, quote: In<'_, Quote>| {
                cycles += 1;
                let (key, edit) = script[time as usize];
                let key = key as usize;
                let both = Some([Some(1), Some(9)]);
                let bid = Some([Some(2), None]);
                let written = match edit {
                    0 => {
                        entries[1] = both;
                        entries[2] = bid;
                        true
                    }
                    1 | 6 => {
                        entries[1] = if edit == 1 { both } else { bid };
                        key == 1
                    }
                    2 | 5 => {
                        entries[2] = if edit == 2 { bid } else { both };
                        key == 2
                    }
                    3 | 4 => {
                        entries[edit as usize - 2] = None;
                        false
                    }
                    _ => false,
                };
                let next = entries[key];
                let tick = next.is_some() && (written || key != last || previous.is_none());
                assert_eq!(quote.valid(), next.is_some());
                assert_eq!(quote.modified(), tick, "cycle {time}");
                assert_eq!(quote.lost(), previous.is_some() && next.is_none());
                if let Some(fields) = next {
                    let old = previous.unwrap_or([None; 2]);
                    let updated = fields
                        .into_iter()
                        .enumerate()
                        .filter_map(|(i, v)| v.filter(|_| tick).map(|v| (i, v)))
                        .collect();
                    let removed = (0..2)
                        .filter(|&i| old[i].is_some() && fields[i].is_none())
                        .collect();
                    assert_eq!(delta(quote), Delta { updated, removed }, "cycle {time}");
                    for (i, value) in fields.into_iter().enumerate() {
                        assert_eq!(quote.field(i).value().copied(), value);
                        assert_eq!(quote.field(i).held_before(), old[i].is_some());
                    }
                }
                previous = next;
                last = key;
            },
        )
        .unwrap();
        assert_eq!(cycles, steps);
    }
}

node! {
    /// Each member publishes a bid or an ask.
    Side, 3, {}, (price: i64) -> Quote,
    |_own, out, _cx| {
        if let Some(&price) = price.value() {
            out.set_field(usize::from(price > 5), price);
        }
    }
}

/// CTRL-13, TIME-7. On a move include even a quiet bid. Without a
/// move, updating the ask leaves that bid quiet.
#[test]
fn a_move_samples_every_field_and_an_edit_only_the_changed_one() {
    let mut w = Wiring::new();
    let prices = keyed(
        &mut w,
        &[&[Set(1, 1), Set(2, 2)], &[Set(2, 9)], &[Set(2, 8)]],
    );
    let book = w.map(MAP, Join::Inner, (prices,), |m, (v,)| {
        m.node::<Side>((), (v,))
    });
    let key = row(&mut w, "1 2 2");
    let quote = w.select(book, key);
    w.result(quote);
    let mut seen = vec![];
    drive(
        w,
        |_| {},
        |_, quote: In<'_, Quote>| seen.push(delta(quote).updated),
    )
    .unwrap();
    assert_eq!(seen, [vec![(0, 1)], vec![(0, 2), (1, 9)], vec![(1, 8)]]);
}

type Pair = Fields<Quote, 2>;

node! {
    /// TIME-7. Mix whole and partial writes inside one map member.
    EditPair, 9, {}, (step: i64) -> Pair,
    |_own, out, cx| {
        let both = || Quote::new(cx, [Some(1), Some(9)]);
        let bid = |price| Quote::new(cx, [Some(price), None]);
        match step.value() {
            Some(1) => out.write(Pair::new(cx, [Some(both()), Some(both())])),
            Some(2) => {
                // The whole write is the first write to the second quote.
                out.set_field(0, bid(7));
                out.write(Pair::new(cx, [None, Some(bid(2))]));
            }
            Some(3) => {
                // The intermediate ask never reached either reader.
                out.set_field(1, both());
                out.set_field(1, bid(3));
            }
            Some(4) => {
                // The entire first quote is transient this time.
                out.set_field(0, both());
                out.set_field(0, Quote::default());
            }
            _ => unreachable!(),
        }
    }
}

node! {
    /// Compare the child stamps as well as the visible delta (END-5, CTRL-13).
    ComparePair, 10, {}, (step: i64, book: Dict<i64, Pair>, selected: Pair) -> i64,
    |_own, out, _cx| {
        let step = *step.value().unwrap();
        let direct = book.child(1);
        for pair in [direct, selected] {
            assert_eq!(pair.modified(), step != 4);
            assert_eq!(pair.field(0).lost(), step == 2);
            let quote = pair.field(1);
            let ask = quote.field(1);
            assert_eq!(quote.field(0).held_before(), step > 1);
            assert_eq!(ask.held_before(), step == 2);
            assert_eq!(ask.lost(), step == 2);
            assert_eq!(quote.removed_fields().next(), (step == 2).then_some(1));
        }
        assert_eq!(delta(direct.field(1)), delta(selected.field(1)));
        if selected.modified() {
            out.write(*selected.field(1).field(0).value().unwrap());
        }
    }
}

/// TIME-7, END-5, CTRL-13. Each nested record starts with its own
/// history, including when a sibling has already been written.
#[test]
fn nested_writes_share_history_only_for_the_same_child() {
    shows("1 2 3 _", |w| {
        let edits = keyed(w, &[&[Set(1, 1)], &[Set(1, 2)], &[Set(1, 3)], &[Set(1, 4)]]);
        let book = w.map(MAP, Join::Inner, (edits,), |m, (v,)| {
            m.node::<EditPair>((), (v,))
        });
        let key = row(w, "1");
        let selected = w.select(book, key);
        let step = row(w, "1 2 3 4");
        w.node::<ComparePair>((), (step, book, selected))
    });
}

type Nested = Fields<Quote, 1>;

node! {
    /// A quote one level down.
    NestedBook, 4, {}, (bid: i64) -> Dict<i64, Nested>,
    |_own, out, cx| {
        for (key, ask) in [(1, Some(9)), (2, None)] {
            let q = Quote::new(cx, [bid.value().copied(), ask]);
            out.set(key, Nested::new(cx, [Some(q)]));
        }
    }
}

/// CTRL-13. The same inner field is removed on a move, but not when
/// selection resumes after losing the key.
#[test]
fn nested_removals_end_with_the_readers_value() {
    let mut w = Wiring::new();
    let bid = row(&mut w, "1");
    let book = w.node::<NestedBook>((), (bid,));
    let key = row(&mut w, "1 2 1 null 2");
    let quote = w.select(book, key);
    w.result(quote);
    let mut seen = vec![];
    drive(
        w,
        |_| {},
        |_, entry: In<'_, Nested>| {
            if entry.modified() {
                let change = delta(entry.field(0));
                assert_eq!(change.updated.first(), Some(&(0, 1)));
                seen.push(change.removed);
            }
        },
    )
    .unwrap();
    assert_eq!(seen, [vec![], vec![1], vec![], vec![]]);
}

node! {
    /// Publish the positions of a growing list or a tuple.
    Positions, 5, {}, (length: i64) -> Dict<i64, i64>,
    |_own, out, _cx| {
        match length.value() {
            Some(5) => out.positions([5, 8]),
            Some(6) => out.positions([6, 9]),
            Some(n) => out.positions(1..=*n),
            None => out.clear(),
        }
    }
}

/// FN-16, TIME-10, END-4. Core reference_children.hgl. A node can
/// name a position before it exists. Rebinding wins over the former
/// position becoming available in that evaluation.
#[test]
fn positions_follow_growth_rebinding_and_loss() {
    for (lengths, indices, expected) in [
        ("5 6", "1", "8 9"),
        ("5 6", "0", "5 6"),
        ("1 2 3", "2", "_ _ 3"),
        ("0 1 2", "0 1", "_ _ 2"),
        ("1 0 _ 1", "0", "1 -1 _ 1"),
    ] {
        for node in [false, true] {
            shows(expected, |w| {
                let length = row(w, lengths);
                let positions = w.node::<Positions>((), (length,));
                let index = row(w, indices);
                let selected = if node {
                    let named = w.node::<Entry>((), (index, positions));
                    w.follow(named)
                } else {
                    w.select(positions, index)
                };
                w.node::<Activity>((), (selected,))
            });
        }
    }
}

/// END-5, END-10. Replacing a list keeps its surviving positions.
/// A sampled designation expires when its position leaves.
#[test]
fn a_saved_position_does_not_follow_a_new_occupant() {
    shows("8 9 -1 _", |w| {
        let length = row(w, "5 6 1 5");
        let positions = w.node::<Positions>((), (length,));
        let index = row(w, "1");
        let live = w.select(positions, index);
        let take = row(w, "1");
        let saved = w.node::<Sample>((), (take, live));
        let held = w.follow(saved);
        w.node::<Activity>((), (held,))
    });
}

node! {
    /// An absent child takes the nullable form of its place. Encode
    /// null as -1 for the scalar trace.
    Nullable, 6, {}, (book: Dict<i64, i64>, key: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&key) = key.value() {
            out.write(book.child(key).value().copied().unwrap_or(-1));
        }
    }
}

/// IDX-6. absent_children.rs. Reading a computed missing key in a node
/// gives absence even while the dictionary itself is valid.
#[test]
fn a_missing_child_has_no_value() {
    shows("-1 7 -1 -1", |w| {
        let book = keyed(w, &[&[Clear], &[Set(1, 7)], &[], &[Remove(1)]]);
        let key = row(w, "1 _ 2 1");
        w.node::<Nullable>((), (book, key))
    });
}

/// TIME-10, END-4. dictionary_selection.rs. An invalid route followed by
/// a missing price keeps one empty designation and watches the new key.
#[test]
fn a_nested_selection_reconnects_after_key_loss() {
    for (probe, expected) in [(false, "7 -1 _ 9"), (true, "1 1 0 1")] {
        shows(expected, |w| {
            let book = keyed(w, &[&[Set(0, 7)], &[], &[Set(0, 8)], &[Set(2, 9)]]);
            let routes = keyed(w, &[&[Set(1, 0)], &[Clear], &[Set(1, 2)]]);
            let one = row(w, "1");
            let route = w.select(routes, one);
            let price = w.select(book, route);
            if probe {
                let step = row(w, "1 1 1 1");
                w.node::<RefModified>((), (step, price))
            } else {
                w.node::<Activity>((), (price,))
            }
        });
    }
}
