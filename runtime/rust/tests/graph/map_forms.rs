//! The forms of a `map` that generated code writes beside those of `maps`: more than two
//! dictionaries, `.left` and explicit keys, a set, entries and results with parts, and
//! members that give nothing (MAP-2, MAP-5, MAP-8, MAP-10).

use std::cell::RefCell;

use hgl_engine::collections::{DictDelta, EntriesEdit, ListDelta, ListEdit, SetDelta, SetEdit};
use hgl_engine::composite::{Both, InPlace, Moved};
use hgl_engine::{
    Cx, Dict, Fault, Join, NodeDesc, Out, Piece, Set as Keys, Time, Wire, Wiring, stored,
};

use crate::common::composites::{PartialQuote, Quote, Split, Spread, quote};
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{MAP, desc, dict, gives, value};

thread_local! {
    static TOLD: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
}

node! {
    /// Which of its inputs are there, a digit each, and how often it ran.
    There, 1, { runs: i64 = 0 }, (a: i64, b: i64, c: i64) -> i64,
    |own, out, _cx| {
        own.runs += 1;
        let digit = |there: bool, by: i64| if there { by } else { 0 };
        out.write(own.runs * 1000 + digit(a.valid(), 100) + digit(b.valid(), 10)
            + digit(c.valid(), 1));
    }
}

node! {
    /// Tells what it is given, and has no result.
    Tells, 2, {}, (x: i64) -> (),
    |_own, _out, _cx| {
        if let Some(x) = x.value() {
            TOLD.with_borrow_mut(|told| told.push(*x));
        }
    }
    const SINK: bool = true;
}

/// A source of sets.
fn sets(wiring: &mut Wiring, cells: Vec<(Time, SetEdit<i64>)>) -> Wire<Keys<i64>> {
    wiring.replay_edits::<Keys<i64>>(cells)
}

fn changed(added: Vec<i64>, removed: Vec<i64>) -> SetEdit<i64> {
    SetEdit::Delta(SetDelta { added, removed })
}

/// MAP-5: a member for each key that all three have, or any of them.
#[test]
fn three_dictionaries_are_joined() {
    for (join, expected) in [
        (Join::Inner, &["1 {}", "2 {1: 1111}", "3 {} -1"][..]),
        (
            Join::Outer,
            &["1 {1: 1110, 2: 1100}", "2 {1: 2111}", "3 {1: 3101}"],
        ),
        (
            Join::Left,
            &["1 {1: 1110, 2: 1100}", "2 {1: 2111}", "3 {1: 3101}"],
        ),
    ] {
        let mut wiring = Wiring::new();
        let a = dict(&mut wiring, vec![(1, vec![Set(1, 5), Set(2, 5)])]);
        let b = dict(
            &mut wiring,
            vec![(1, vec![Set(1, 5)]), (3, vec![Remove(1)])],
        );
        let c = dict(&mut wiring, vec![(2, vec![Set(1, 5)])]);
        let made = wiring.map(MAP, join, (a, b, c), |inner, (a, b, c)| {
            inner.node::<There>((), (a, b, c))
        });
        wiring.result(made);
        gives::<Dict<i64, i64>>(wiring, expected);
    }
}

/// MAP-5, MAP-7, MAP-8: with `.left` the keys are those of the first. An entry of another
/// that comes or goes wakes the member, and a key of that alone starts none.
#[test]
fn a_left_join_takes_the_keys_of_the_first() {
    let mut wiring = Wiring::new();
    let a = dict(
        &mut wiring,
        vec![(2, vec![Set(1, 5)]), (5, vec![Remove(1)])],
    );
    let b = dict(
        &mut wiring,
        vec![
            (1, vec![Set(1, 5), Set(2, 5)]),
            (3, vec![Remove(1)]),
            (4, vec![Set(2, 6)]),
        ],
    );
    let made = wiring.map(MAP, Join::Left, (a, b), |inner, (a, b)| {
        inner.node::<There>((), (a, b, b))
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["2 {1: 1111}", "3 {1: 2100}", "5 {} -1"]);
}

/// MAP-5, MAP-7, MAP-8: explicit keys alone say which members there are, and there are none
/// before the keys have a value.
#[test]
fn explicit_keys_have_the_members() {
    let mut wiring = Wiring::new();
    let values = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 5), Set(3, 5)]), (3, vec![Set(2, 5)])],
    );
    let keys = sets(
        &mut wiring,
        vec![
            (2, SetEdit::Whole(vec![1, 2])),
            (4, changed(vec![], vec![1])),
            (5, changed(vec![1], vec![])),
        ],
    );
    let keys = wiring.members(keys);
    let made = wiring.map(MAP, Join::Left, (keys, values), |inner, (_, value)| {
        inner.node::<There>((), (value, value, value))
    });
    wiring.result(made);
    let expected = ["2 {1: 1111}", "3 {2: 1111}", "4 {} -1", "5 {1: 1111}"];
    gives::<Dict<i64, i64>>(wiring, &expected);
}

/// A change of a list: the positions with a value, those that lose it, and the size.
fn resized(
    updated: Vec<(i64, i64)>,
    removed: Vec<i64>,
    size_modified: Option<i64>,
) -> ListEdit<i64> {
    ListEdit::Delta(ListDelta {
        updated,
        removed,
        size_modified,
    })
}

/// TYPE-16e, MAP-6: a list grows by a position past its end, with none valid between, and
/// shrinks by a count. A position that loses its value keeps its member.
#[test]
fn a_list_is_split_by_position() {
    let mut wiring = Wiring::new();
    let list = wiring.replay_list(vec![
        (1, ListEdit::Whole(vec![5, 6])),
        (2, resized(vec![(3, 7)], vec![], None)),
        (3, resized(vec![], vec![1], None)),
        (4, resized(vec![], vec![], Some(-3))),
        (5, ListEdit::Whole(vec![])),
        (6, ListEdit::Whole(vec![])),
    ]);
    let made = wiring.map_positions(MAP, Join::Inner, (list,), |inner, (x,)| {
        inner.node::<There>((), (x, x, x))
    });
    wiring.result(made);
    let expected = [
        "1 {0: 1111, 1: 1111}",
        "2 {3: 1111}",
        "3 {1: 2000}",
        "4 {} -1 -3",
        "5 {} -0",
    ];
    gives::<Dict<i64, i64>>(wiring, &expected);
}

/// TYPE-16, MAP-10: positions without a value have members too. A list that only such
/// positions come to or leave has no value, and a `map` over it hears of them.
#[test]
fn a_list_with_no_value_has_members() {
    let mut wiring = Wiring::new();
    let list = wiring.replay_list::<i64>(vec![
        (1, resized(vec![], vec![], Some(2))),
        (2, resized(vec![], vec![], Some(3))),
        (3, resized(vec![], vec![], Some(1))),
    ]);
    let made = wiring.map_positions(MAP, Join::Inner, (list,), |inner, _| inner.key::<i64>());
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {0: 0, 1: 1}", "2 {2: 2}", "3 {} -1 -2"]);
}

/// TYPE-16: a member that starts and gives nothing changes the size of a list that has a
/// value, and that is a tick. Of a dictionary it is none (MAP-10).
#[test]
fn a_change_of_size_alone_ticks_a_list() {
    for (positional, expected) in [(true, &["1 {0: 5}", "2 {}"][..]), (false, &["1 {0: 5}"])] {
        let mut wiring = Wiring::new();
        let list = wiring.replay_list(vec![
            (1, ListEdit::Whole(vec![5])),
            (2, resized(vec![], vec![], Some(2))),
        ]);
        let made = if positional {
            wiring.map_positions(MAP, Join::Inner, (list,), |inner, (x,)| inner.owned(x))
        } else {
            wiring.map(MAP, Join::Inner, (list,), |inner, (x,)| inner.owned(x))
        };
        wiring.result(made);
        gives::<Dict<i64, i64>>(wiring, expected);
    }
}

/// MAP-2: a set is the dictionary of its members. One that stays does not tick, and an
/// empty set gives an empty dictionary.
#[test]
fn a_set_is_split_by_its_members() {
    let mut wiring = Wiring::new();
    let set = sets(
        &mut wiring,
        vec![
            (1, SetEdit::Whole(vec![])),
            (2, SetEdit::Whole(vec![7, 8])),
            (3, SetEdit::Whole(vec![8, 9])),
        ],
    );
    let entries = wiring.members(set);
    let made = wiring.map(MAP, Join::Inner, (entries,), |inner, (own,)| {
        inner.owned(own)
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {}", "2 {7: 7, 8: 8}", "3 {9: 9} -7"]);
}

/// TYPE-5, TIME-1: each part of an entry wakes its own readers.
#[test]
fn a_member_reads_the_parts_of_its_entry() {
    let mut wiring = Wiring::new();
    let change = |first, ask| {
        let rest = Both {
            first: ask,
            rest: (),
        };
        EntriesEdit::Delta(DictDelta {
            updated: vec![(1, Both { first, rest })],
            removed: vec![],
        })
    };
    let quotes = wiring.replay_entries::<i64, Quote>(vec![
        (
            1,
            EntriesEdit::Whole(vec![(1, quote(1, 3)), (2, quote(4, 9))]),
        ),
        (2, change(Moved::Given(2), Moved::Kept)),
        (3, change(Moved::Kept, Moved::Given(9))),
        (4, change(Moved::Kept, Moved::Lost)),
    ]);
    let made = wiring.map(MAP, Join::Inner, (quotes,), |inner, (entry,)| {
        let parts = inner.entry_parts(entry);
        inner.node::<There>((), (parts.first, parts.first, parts.first))
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {1: 1111, 2: 1111}", "2 {1: 2111}"]);
}

/// TYPE-5, TIME-7, MAP-10: a result with parts is an entry with parts, which tick and lose
/// their values as those of the member do.
#[test]
fn a_member_gives_parts() {
    let mut wiring = Wiring::new();
    let values = dict(
        &mut wiring,
        vec![
            (1, vec![Set(1, 5)]),
            (2, vec![Set(1, 6)]),
            (3, vec![Set(1, -1)]),
        ],
    );
    let quotes: Wire<Dict<i64, InPlace<Quote>>> =
        wiring.map(MAP, Join::Inner, (values,), |inner, (x,)| {
            let quote = inner.node::<PartialQuote>((), (x,));
            let parts = inner.parts(quote);
            inner.owned_parts::<Quote>(parts)
        });
    let made = wiring.map(MAP, Join::Inner, (quotes,), |inner, (entry,)| {
        let parts = inner.entry_parts(entry);
        let (bid, ask) = (parts.first, parts.rest.first);
        inner.node::<There>((), (bid, ask, ask))
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {1: 1100}", "2 {1: 2111}", "3 {1: 3100}"]);
}

/// A whole output of a member is taken apart and put together again.
#[test]
fn a_member_gives_a_whole_quote() {
    let mut wiring = Wiring::new();
    let values = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 5)]), (2, vec![Set(2, 6)])],
    );
    let quotes = wiring.map(MAP, Join::Inner, (values,), |inner, (x,)| {
        let quote = inner.node::<Split>((), (x,));
        let parts = inner.parts(quote);
        inner.owned_parts::<Quote>(parts)
    });
    let made = wiring.map(MAP, Join::Inner, (quotes,), |inner, (entry,)| {
        let parts = inner.entry_parts(entry);
        inner.node::<Spread>((), (parts.rest.first, parts.first))
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {1: 2}", "2 {2: 2}"]);
}

/// MAP-10: members that give nothing run though nothing reads the `map`.
#[test]
fn members_with_no_result_run() {
    TOLD.take();
    let mut wiring = Wiring::new();
    let values = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 5)]), (2, vec![Set(1, 6)])],
    );
    let result = value(&mut wiring, vec![(1, 1)]);
    wiring.map(MAP, Join::Inner, (values,), |inner, (x,)| {
        inner.node::<Tells>((), (x,));
        inner.silent::<()>()
    });
    wiring.result(result);
    gives::<i64>(wiring, &["1 1"]);
    assert_eq!(TOLD.take(), [5, 6]);
}

/// MAP-10: a member gives on a whole dictionary that is its entry, with each later change.
#[test]
fn a_member_gives_on_a_dictionary() {
    let mut wiring = Wiring::new();
    let values = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 5)]), (2, vec![Set(2, 6)])],
    );
    let keys = dict(&mut wiring, vec![(1, vec![Set(9, 1)])]);
    let rows = wiring.map(MAP, Join::Inner, (keys,), |inner, _| {
        let shared = inner.outer(values);
        inner.owned(shared)
    });
    let sums = wiring.map(MAP, Join::Inner, (rows,), |inner, (row,)| {
        inner.node::<Sums>((), (row,))
    });
    wiring.result(sums);
    gives::<Dict<i64, i64>>(wiring, &["1 {9: 5}", "2 {9: 11}"]);
}

node! {
    /// The sum of a dictionary.
    Sums, 3, {}, (all: Dict<i64, i64>) -> i64,
    |_own, out, _cx| {
        let sum = |all: &Dict<i64, i64>| all.entries().map(|(_, x)| x).sum();
        out.write(all.value().map_or(0, sum));
    }
}
