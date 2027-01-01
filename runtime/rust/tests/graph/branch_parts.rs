//! Selections whose result has parts or entries (CTRL-13).

use crate::common::branch_parts::{self, tell, two};
use crate::common::branches::{IF, SWITCH};
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{Both, Hooked, INNER, MAP, Silent, desc, dict, drive, gives, said};
use crate::nodes::{
    Act::{Lose, Write},
    Pass, Play, Run,
};
use hgl_engine::types::Member;
use hgl_engine::{
    Cx, Fault, In, Join, NodeDesc, Out, Piece, StructPart, StructType, StructWire, Wire, Wiring,
    stored,
};

/// CTRL-2, CTRL-13, TIME-3. Parts from anywhere, against a model.
#[test]
fn random_parts() {
    super::run_model(0, branch_parts::random_parts);
}

/// CTRL-13, TIME-7. Dictionaries, against a model.
#[test]
fn random_dicts() {
    super::run_model(0, branch_parts::random_dicts);
}

/// TYPE-5. A list whose elements are the parts of a node's output.
#[test]
fn lists_and_nodes() {
    branch_parts::lists_and_nodes();
}

/// CTRL-2, CTRL-13, FN-3. A sink keeps a branch whose result has no parts.
#[test]
fn empty_list_branch_runs_its_sink() {
    let mut w = Wiring::new();
    let on = w.replay(vec![(0, true)]);
    let x = w.replay(vec![(0, 5)]);
    let _: [Wire<i64>; 0] = w.if_then(IF, on, |b| {
        let x = b.outer(x);
        tell(b, 0, x);
        []
    });
    w.result(x);
    said();
    drive::<i64>(w, |_| {}, |_, _| {}).unwrap();
    assert_eq!(said(), ["0 5"]);
}

/// CTRL-13. A tick without a change passes through an enclosing selection.
#[test]
fn equal_samples() {
    branch_parts::equal_samples();
}

node! {
    /// Fails as it runs.
    Fails, 40, {}, (x: i64) -> i64,
    |_own, _out, _cx| {
        if x.modified() {
            return Err(Fault::new("test.fails", Self::DESC.at));
        }
    }
}

/// TIME-2, ERR-5. The reader of a part is one rank above the selection: it runs before a
/// node one rank higher fails, though that was wired first.
#[test]
fn the_reader_of_a_part_is_one_rank_above() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 5)]);
    // At ranks 1, 2 and 3.
    let first = w.node::<Pass>(1, (x,));
    let second = w.node::<Pass>(2, (first,));
    let failed = w.node::<Fails>((), (second,));
    w.result(failed);
    let on = w.replay(vec![(0, true)]);
    let given = w.if_then(IF, on, |b| {
        let x = b.outer(x);
        two(x, x)
    });
    tell(&mut w, 0, given.first);
    said();
    let ended = drive(w, |_| {}, |_, _: In<'_, i64>| {});
    assert_eq!(ended.unwrap_err().first.code, "test.fails");
    assert_eq!(said(), ["0 5"]);
}

/// CTRL-2, TIME-2, TIME-3. A second walk at one time wakes the readers of the part that
/// it changed, and those of no other.
#[test]
fn further_walks_tell_of_one_part() {
    let mut w = Wiring::new();
    let key = w.node::<Play>(1, ());
    let (x, y) = (w.node::<Play>(2, ()), w.node::<Play>(3, ()));
    let both = two(x, y);
    let given = w.switch(SWITCH, key, |cases| {
        cases.case(1, |b| b.outer_whole(&both));
        cases.default(|b| {
            let x = b.outer(x);
            two(b.node::<Pass>(4, (x,)), x)
        });
    });
    let first = w.node::<Pass>(5, (given.first,));
    let second = w.node::<Pass>(6, (given.rest.first,));
    let last = w.node::<Pass>(7, (second,));
    w.result(last);
    tell(&mut w, 0, first);
    let mut run = Run::start(w.plan());
    let (k, x, y) = (key.node(), x.node(), y.node());
    let mut walk = |woken: &[_], acts: &[_]| {
        let mut said = run.walk(10, woken, acts);
        said.retain(|line| !line.starts_with("run 7"));
        said
    };
    assert_eq!(
        walk(&[k, x, y], &[(1, Write(1)), (2, Write(7)), (3, Write(8))]),
        ["run 5 7 new", "run 6 8 new"]
    );
    assert_eq!(walk(&[y], &[(3, Write(9))]), ["run 6 9 new"]);
    assert!(walk(&[k], &[(1, Write(1))]).is_empty());
    assert_eq!(walk(&[x], &[(2, Lose)]), ["run 5 - lost"]);
    // The other branch gives `x` as the second part, which now has no value.
    assert_eq!(
        walk(&[k], &[(1, Write(2))]),
        ["init 4", "start 4 at 10", "run 6 - lost"]
    );
    run.0.stop().unwrap();
}

/// CTRL-2, CTRL-13, END-4, MAP-5. The left split loses its value before the
/// map starts. A right-only wake must stay quiet until the left returns.
#[test]
fn a_later_gather_ignores_loss_before_entry() {
    let mut w = Wiring::new();
    let present = w.replay(vec![(0, true), (1, false), (4, true)]);
    let source = dict(&mut w, vec![(0, vec![Set(1, 5)])]);
    let left = w.if_then(IF, present, |b| b.outer(source));
    let right = dict(&mut w, vec![(3, vec![Set(1, 3)])]);
    let on = w.replay(vec![(0, false), (2, true)]);
    let result = w.if_then(IF, on, |b| {
        let inputs = (b.outer(left), b.outer(right));
        b.map(MAP, Join::Left, inputs, |m, (x, y)| {
            m.node::<Both>((), (x, y))
        })
    });
    w.result(result);
    gives::<hgl_engine::Dict<i64, i64>>(w, &["4 {1: 10503}"]);
}

/// MAP-10, CTRL-3, CTRL-13. A key with no value is a key for a `map` over the result: its
/// member starts with the branch and ends with it.
#[test]
fn keys_without_a_value_come_and_go() {
    for direct in [false, true] {
        let mut w = Wiring::new();
        let on = w.replay(vec![(0, false), (1, true), (3, false)]);
        let d = dict(
            &mut w,
            vec![(0, vec![Set(1, 1)]), (2, vec![Set(2, 2), Remove(1)])],
        );
        let base = w.replay(vec![(0, 0)]);
        let empty =
            |w: &mut Wiring, d| w.map(MAP, Join::Inner, (d,), |m, (v,)| m.node::<Silent>((), (v,)));
        // Made outside the branch and given on by it, or made in it.
        let outside = empty(&mut w, d);
        let given = w.if_then(IF, on, |b| {
            if direct {
                b.outer(outside)
            } else {
                let d = b.outer(d);
                empty(b, d)
            }
        });
        let result = w.map(INNER, Join::Inner, (given,), |m, (v,)| {
            let (key, base) = (m.key::<i64>(), m.outer(base));
            m.node::<Hooked>((), (key, v, base))
        });
        w.result(result);
        said();
        let mut cells = Vec::new();
        drive(
            w,
            |_| {},
            |time, _: In<'_, hgl_engine::Dict<i64, i64>>| {
                cells.extend(said().into_iter().map(|line| format!("{time}: {line}")));
            },
        )
        .unwrap();
        assert_eq!(
            cells,
            [
                "1: start with 0",
                "2: stop 1 after 0 with None",
                "2: start with 0",
                "3: stop 2 after 0 with None",
            ],
            "{direct}"
        );
    }
}

/// CTRL-6, CTRL-7, CTRL-15, TIME-9a. An enum selects, and a branch has each field of the
/// struct that it takes, at any depth. A struct that is not there stays so.
#[test]
fn a_member_selects_a_field() {
    const QUOTE: &StructType = &StructType {
        name: "m.Quote",
        open: false,
        parents: &[],
    };
    let (buy, sell) = (Member::new(0, "buy"), Member::new(1, "sell"));
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, sell), (1, buy)]);
    let (bid, ask) = (w.replay(vec![(0, 1)]), w.replay(vec![(0, 2), (2, 3)]));
    let inner = StructWire::new(QUOTE, [("ask", ask.into())]);
    let quote = StructWire::new(
        QUOTE,
        [("bid", bid.into()), ("in", StructPart::from(inner))],
    );
    let none = StructWire::default();
    let given: Wire<i64> = w.switch(SWITCH, side, |cases| {
        cases.case(buy, |b| b.outer_whole(&quote).field("bid"));
        cases.default(|b| {
            assert!(!b.outer_whole(&none).present());
            b.outer_whole(&quote).struct_field("in").field("ask")
        });
    });
    w.result(given);
    let mut cells = Vec::new();
    drive(
        w,
        |_| {},
        |time, x: In<'_, i64>| {
            cells.push((time, x.modified(), x.value().copied()));
        },
    )
    .unwrap();
    assert_eq!(
        cells,
        [(0, true, Some(2)), (1, true, Some(1)), (2, false, Some(1))]
    );
}
