//! END-9. Check the engine's cycles as well as the reader's observations.
//! The model uses the input trace alone, without the window ring or timers.

use std::collections::BTreeSet;

use hgl_engine::window::{CountWindow, TimeWindow};
use hgl_engine::{Dict, Fault, In, Join, Piece, Wiring};

use crate::common::START;
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{MAP, Random, dict, drive, maybe};
use crate::common::windows::{self, ByTime, Pair};

const AT: hgl_engine::Place = ByTime::DESC.at;
const UNSET: Fault = Fault::new("value.unset_read", AT);

/// TYPE-11, END-3, END-5, END-6, END-9, ERR-14. Compare every cycle with
/// the union of arrival and departure times. The retained interval includes
/// both ends. Only its span matters for readiness.
#[test]
fn random_durations_match_the_trace() {
    for seed in 0..if cfg!(miri) { 1 } else { 20 } {
        let mut r = Random::new(seed);
        let mut now = 0;
        let trace: Vec<_> = (0..if cfg!(miri) { 25 } else { 1000 })
            .map(|_| {
                now += if r.below(15) == 0 { 25 } else { 1 + r.below(5) };
                (now, r.below(5))
            })
            .collect();
        let mut w = Wiring::new();
        let x = w.replay(trace.clone());
        let recent = w.time_window::<_, 11, 4>(x);
        w.result(recent);
        let times: BTreeSet<_> = trace.iter().flat_map(|&(t, _)| [t, t + 12]).collect();
        let mut times = times.into_iter();
        let at = |t| {
            trace
                .binary_search_by_key(&t, |p| p.0)
                .ok()
                .map(|i| &trace[i].1)
        };
        drive(
            w,
            |_| {},
            |t, view: In<'_, TimeWindow<i64, 11, 4>>| {
                assert_eq!(times.next(), Some(t), "seed {seed}");
                assert!(view.valid() && view.modified());
                assert_eq!(view.last_modified(), Some(START + t));
                assert_eq!(view.delta_value(AT), at(t).ok_or(UNSET));
                assert_eq!(view.removed_value(AT), at(t - 12).ok_or(UNSET));
                let start = trace.partition_point(|p| p.0 < t - 11);
                let end = trace.partition_point(|p| p.0 <= t);
                let held = &trace[start..end];
                let ready = !held.is_empty() && held[held.len() - 1].0 - held[0].0 >= 4;
                assert_eq!(view.all_valid(), ready);
                if ready {
                    assert!(view.read(AT).unwrap().eq(held.iter().map(|p| &p.1)));
                } else {
                    assert_eq!(view.read(AT).err(), Some(UNSET));
                }
            },
        )
        .unwrap();
        assert_eq!(times.next(), None);
    }
}

/// TYPE-11, END-9. A count has no deadlines even across long gaps.
/// Repeated equal values still displace the oldest.
#[test]
fn count_changes_only_at_arrivals() {
    let mut r = Random::new(17);
    let mut now = 0;
    let trace: Vec<_> = (0..if cfg!(miri) { 20 } else { 2000 })
        .map(|_| {
            now += 1 + r.below(200);
            (now, r.below(3))
        })
        .collect();
    let mut w = Wiring::new();
    let x = w.replay(trace.clone());
    let pair = w.node::<Pair>((), (x,));
    w.result(pair);
    let mut i = 0usize;
    drive(
        w,
        |_| {},
        |t, pair: In<'_, CountWindow<i64, 2>>| {
            assert_eq!(trace[i].0, t);
            assert_eq!(pair.delta_value(AT), Ok(&trace[i].1));
            let left = i.checked_sub(2).map(|n| &trace[n].1);
            assert_eq!(pair.removed_value(AT), left.ok_or(UNSET));
            assert_eq!(pair.all_valid(), i >= 1);
            if i >= 1 {
                assert!(pair.values().unwrap().eq([&trace[i - 1].1, &trace[i].1]));
            }
            i += 1;
        },
    )
    .unwrap();
    assert_eq!(i, trace.len());
}

/// FN-3, END-9. The supplier is live. Even a wired reader that the plan
/// discards must not cause a cycle, in the graph or in a member.
#[test]
fn unread_exits_have_no_cycle() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3), (8, 5)]);
    windows::timed(&mut w, x);
    w.result(x);
    let mut cycles = Vec::new();
    drive::<i64>(w, |t| cycles.push(t), |_, _| {}).unwrap();
    assert_eq!(cycles, [0, 8]);

    let mut w = Wiring::new();
    let xs = dict(&mut w, vec![(0, vec![Set(1, 2)]), (9, vec![Set(1, 3)])]);
    let result = w.map(MAP, Join::Inner, (xs,), |m, (x,)| {
        m.time_window::<_, 3, 0>(x);
        windows::counted(m, x)
    });
    w.result(result);
    cycles.clear();
    drive::<Dict<i64, i64>>(w, |t| cycles.push(t), |_, _| {}).unwrap();
    assert_eq!(cycles, [0, 9]);
}

/// MAP-5, END-9. A removed member's old hint cannot wake its replacement,
/// even if the host reuses the same slot for the same key.
#[test]
fn ending_a_member_cancels_its_exit() {
    let mut w = Wiring::new();
    let xs = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 2), Set(2, 3)]),
            (1, vec![Remove(1), Remove(2)]),
            (2, vec![Set(1, 7)]),
        ],
    );
    let result = w.map(MAP, Join::Inner, (xs,), |m, (x,)| windows::timed(m, x));
    w.result(result);
    let mut seen = Vec::new();
    drive(
        w,
        |_| {},
        |t, d: In<'_, Dict<i64, i64>>| {
            seen.push((t, d.get(1).and_then(In::value).copied()));
        },
    )
    .unwrap();
    assert_eq!(
        seen,
        [(0, Some(202)), (1, None), (2, Some(707)), (5, Some(70))]
    );
}

/// END-4, END-9. A withdrawal cancels both a simultaneous exit and a
/// later deadline. An arrival after the loss starts a new history.
#[test]
fn withdrawal_at_or_before_expiry_forgets_the_history() {
    for loss in [2, 3] {
        let mut w = Wiring::new();
        let x = maybe(
            &mut w,
            vec![(0, Some(1)), (1, Some(2)), (loss, None), (5, Some(3))],
        );
        let recent = w.time_window::<_, 2, 0>(x);
        w.result(recent);
        let mut seen = Vec::new();
        drive(
            w,
            |_| {},
            |t, v: In<'_, TimeWindow<i64, 2, 0>>| {
                assert_eq!(v.lost(), t == loss);
                assert_eq!(v.modified(), t != loss);
                assert_eq!(v.valid(), t != loss);
                assert_eq!(v.removed_value(AT).ok().copied(), (t == 8).then_some(3));
                seen.push(t);
            },
        )
        .unwrap();
        assert_eq!(seen, [0, 1, loss, 5, 8]);
    }
}

/// CTRL-2, END-9. A quiet sample holds the list. A sample on displacement
/// holds the new list too, but only the older members see the changes.
#[test]
fn count_samples_hide_both_changes() {
    let mut w = Wiring::new();
    let xs = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 1)]),
            (2, vec![Set(2, 1)]),
            (3, vec![Set(3, 1)]),
        ],
    );
    let x = w.replay(vec![(0, 2), (1, 4), (3, 7), (4, 8)]);
    let pair = w.node::<Pair>((), (x,));
    let result = w.map(MAP, Join::Inner, (xs,), |m, _| {
        let shared = m.outer(pair);
        m.node::<windows::ByCount>((), (shared,))
    });
    w.result(result);
    crate::common::members::gives::<Dict<i64, i64>>(
        w,
        &[
            "0 {1: 0}",
            "1 {1: 402}",
            "2 {2: 2}",
            "3 {1: 724, 2: 724, 3: 4}",
            "4 {1: 847, 2: 847, 3: 847}",
        ],
    );
}

/// CRUN-2, CRUN-3, END-9. The exit at the exclusive end never runs.
#[test]
fn only_exits_before_the_end_are_delivered() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 2), (1, 4)]);
    let recent = w.time_window::<_, 2, 0>(x);
    w.result(recent);
    let mut seen = Vec::new();
    crate::common::members::drive_to(
        START + 4,
        w,
        |_| {},
        |t, v: In<'_, TimeWindow<i64, 2, 0>>| {
            seen.push((t, v.removed_value(AT).ok().copied()));
        },
    )
    .unwrap();
    assert_eq!(seen, [(0, None), (1, None), (3, Some(2))]);
}

/// FN-3. Equal windows of one connection are one node. Other bounds or
/// another connection make another.
#[test]
fn equal_duration_windows_share_a_node() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 2)]);
    let y = w.replay(vec![(0, 2)]);
    let first = w.time_window::<_, 2, 0>(x).node();
    assert!(first == w.time_window::<_, 2, 0>(x).node());
    assert!(first != w.time_window::<_, 2, 1>(x).node());
    assert!(first != w.time_window::<_, 2, 0>(y).node());
}
