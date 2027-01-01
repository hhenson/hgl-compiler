//! The Rust engine's window against TYPE-11's worked example and an
//! independent history of the last write at each time.

use super::*;
use crate::common::members::Random;
use crate::memory::{In, Out, Stamped};
use crate::types::Str;
use crate::value_struct;

/// TYPE-11, END-4, END-5, END-9. An arrival publishes even below the
/// minimum. A rewrite counts once and a loss clears the whole history.
#[test]
fn count_endpoint_distinguishes_validity_from_readiness() {
    let mut place = Stamped::never(CountWindow::<i64, 3, 2>::default());
    let empty = In::new(&place, 1);
    assert!(!empty.valid() && !empty.all_valid() && empty.values().is_none());

    let mut out = Out::new(&mut place, 1);
    out.arrive(1);
    out.arrive(2);
    assert!(out.changed());
    let first = In::new(&place, 1);
    assert!(first.valid() && first.modified());
    assert!(!first.all_valid() && first.values().is_none());

    Out::new(&mut place, 2).arrive(4);
    let held = In::new(&place, 3);
    assert!(held.all_valid() && !held.modified());
    assert!(held.values().unwrap().copied().eq([2, 4]));

    Out::new(&mut place, 4).invalidate();
    let lost = In::new(&place, 4);
    assert!(lost.lost() && !lost.all_valid() && lost.values().is_none());
    Out::new(&mut place, 5).arrive(7);
    assert!(!In::new(&place, 5).all_valid());
    Out::new(&mut place, 6).arrive(9);
    assert!(In::new(&place, 6).values().unwrap().copied().eq([7, 9]));
}

/// TYPE-11, TIME-9, END-9, CRUN-3. The example in types-and-values.md, based
/// at the earliest start. A quiet cycle at three seconds checks the edge.
#[test]
fn readiness_tracks_the_span_of_the_held_arrivals() {
    let mut w = Window::<i64>::by_time(3_000_000, 2_000_000);
    assert!(!w.valid() && !w.all_valid());
    for (offset, value, left, held, ready) in [
        (0, Some(1), None, &[1][..], false),
        (1_000_000, Some(2), None, &[1, 2], false),
        (2_000_000, Some(3), None, &[1, 2, 3], true),
        (3_000_000, None, None, &[1, 2, 3], true),
        (3_000_001, None, Some(1), &[2, 3], false),
        (4_000_000, Some(4), None, &[2, 3, 4], true),
        (4_000_001, None, Some(2), &[3, 4], true),
        (5_000_001, None, Some(3), &[4], false),
        (7_000_001, None, Some(4), &[], false),
        (9_000_000, Some(5), None, &[5], false),
        (12_000_001, None, Some(5), &[], false),
    ] {
        let now = 1 + offset;
        w.advance(now, value);
        assert!(w.valid());
        assert_eq!(w.all_valid(), ready);
        assert!(w.values().eq(held));
        assert_eq!(w.arrived(now), value.as_ref());
        assert!(w.left(now).copied().eq(left));
        assert_eq!(
            w.last_modified() == Some(now),
            value.is_some() || left.is_some()
        );
    }
}

/// TYPE-11, TYPE-16, END-3, END-5, END-9. At most one arrival, even
/// on a second walk. A null arrival and a null departure are both visible.
#[test]
fn a_rewrite_displaces_only_the_original_value() {
    for mut w in [Window::<Option<i64>>::by_count(1, 1), Window::by_time(1, 0)] {
        w.advance(1, Some(None));
        assert!(w.all_valid());
        assert_eq!(w.arrived(1), Some(&None));
        w.advance(3, None);
        w.advance(3, Some(Some(8)));
        w.advance(3, Some(Some(9)));
        w.advance(3, None);
        assert_eq!(w.arrived(3), Some(&Some(9)));
        assert!(w.left(3).eq([&None]));
        assert!(w.values().eq([&Some(9)]));
        assert_eq!(w.arrived(4), None);
        assert!(w.left(4).next().is_none());
    }
}

/// END-6, END-9, TIME-7. Equal values can arrive and leave together.
/// An equal arrival starts its own lifetime and silence keeps its time.
#[test]
fn equal_values_have_separate_lifetimes() {
    let mut w = Window::by_time(2, 0);
    assert_eq!(w.last_modified(), None);
    w.advance(1, Some(7_i64));
    w.advance(4, Some(7));
    assert_eq!(w.arrived(4), Some(&7));
    assert!(w.left(4).eq([&7]));
    assert!(w.values().eq([&7]));
    assert_eq!(w.next_exit(), Some(7));
    w.advance(6, None);
    assert_eq!(w.last_modified(), Some(4));
    assert!(w.left(6).next().is_none());
    assert_eq!(w.arrived(6), None);
}

/// END-9, CRUN-3. No wraparound or deadline at the sentinel.
#[test]
fn exits_outside_the_engine_clock() {
    for max in [2, Time::MAX - 1, Time::MAX] {
        let mut w = Window::by_time(max, 0);
        w.advance(FOREVER - 3, Some(1_i64));
        assert_eq!(w.next_exit(), None);
        w.advance(FOREVER - 1, None);
        assert_eq!(w.first(), Some(&1));
    }
}

value_struct! {
    struct Reading, 1, tests::Reading { name: Str, ticks: Vec<i64> }
}

/// TYPE-11, END-9. Moving a whole struct in and lending it on exit
/// must preserve even its owned list. Exercise long and inline text.
#[test]
fn exits_across_blocks_lend_the_original_values() {
    let long = "a reading with a name that needs a shared block";
    let mut w = Window::by_time(200, 0);
    let mut addresses = Vec::new();
    for time in 1..=180 {
        let ticks = vec![time];
        addresses.push(ticks.as_ptr());
        let name = Str::from(if time % 2 == 0 { long } else { "x" });
        w.advance(time, Some(Reading { name, ticks }));
    }
    w.advance(351, None);
    assert_eq!(w.len(), 30);
    assert_eq!(w.next_exit(), Some(352));
    assert_eq!(w.left(351).count(), 150);
    for (i, value) in w.left(351).chain(w.values()).enumerate() {
        assert_eq!(value.ticks.as_ptr(), addresses[i]);
        assert_eq!(value.ticks, [i as i64 + 1]);
        assert_eq!(value.name.as_str(), if i % 2 == 0 { "x" } else { long });
    }
    w.advance(400, None);
    assert_eq!(w.last_modified(), Some(381));
    assert!(w.is_empty() && w.valid() && !w.all_valid());
    assert!(w.left(400).map(|v| v.ticks[0]).eq(151..=180));
}

/// TYPE-11, END-5, END-9, TIME-7. Recompute the suffix from the whole
/// history of writes. The old and new suffix starts delimit departures.
#[test]
fn random_writes_silences_and_skipped_exits() {
    for (seed, size) in [1, 2, 17, 63, 64, 65, 128, 201, 500]
        .into_iter()
        .enumerate()
    {
        for by_time in [false, true] {
            let mut random = Random::new(seed as u64);
            let min = (size + 1) / 2;
            let mut w = if by_time {
                Window::by_time(size, min)
            } else {
                Window::by_count(size as usize, min as usize)
            };
            let mut history = Vec::new();
            let mut start = 0;
            let mut now = 0;
            let mut modified = None;
            for _ in 0..if cfg!(miri) { 25 } else { 3000 } {
                now += 1 + random.below(3);
                if random.below(401) == 0 {
                    now += size;
                }
                let before = start;
                let mut arrival = None;
                for _ in 0..=random.below(2) {
                    let write = (random.below(4) != 0).then(|| random.below(20));
                    w.advance(now, write);
                    if let Some(v) = write {
                        if arrival.is_some() {
                            history.pop();
                        }
                        history.push((now, v));
                        arrival = Some(v);
                    }
                    start = if by_time {
                        history.partition_point(|(time, _)| now - time > size)
                    } else {
                        history.len().saturating_sub(size as usize)
                    };
                    let held = &history[start..];
                    let left = &history[before..start];
                    let ready = if by_time {
                        !held.is_empty() && held.last().unwrap().0 - held[0].0 >= min
                    } else {
                        held.len() >= min as usize
                    };
                    if arrival.is_some() {
                        modified = Some(now);
                    } else if let Some((t, _)) = left.last() {
                        modified = Some(t + size + 1);
                    }
                    let exit = held.first().filter(|_| by_time).map(|(t, _)| t + size + 1);
                    assert_eq!(w.next_exit(), exit);
                    assert_eq!(w.last_modified(), modified);
                    assert_eq!(w.valid(), !history.is_empty());
                    assert_eq!(w.all_valid(), ready);
                    assert_eq!(w.len(), held.len());
                    assert_eq!(w.is_empty(), held.is_empty());
                    assert_eq!(w.first(), held.first().map(|p| &p.1));
                    assert_eq!(w.last(), held.last().map(|p| &p.1));
                    assert_eq!(w.arrived(now), arrival.as_ref());
                    assert!(w.values().eq(held.iter().map(|p| &p.1)));
                    assert!(w.left(now).eq(left.iter().map(|p| &p.1)));
                }
            }
        }
    }
}

/// END-3, END-9, TYPE-16, ERR-14. Null is a value, including on
/// displacement. A sample sees neither change, and silence forgets both.
#[test]
fn checked_count_reads_distinguish_null_from_an_unset_read() {
    use crate::{Fault, Place};
    let at = Place {
        file: "nullable.hgl",
        line: 7,
    };
    let unset = Fault::new("value.unset_read", at);
    let mut place = Stamped::never(CountWindow::<Option<i64>, 1>::default());
    Out::new(&mut place, 1).arrive(None);
    assert_eq!(In::new(&place, 1).delta_value(at), Ok(&None));
    Out::new(&mut place, 2).arrive(Some(4));
    let input = In::new(&place, 2);
    assert_eq!(input.removed_value(at), Ok(&None));
    assert_eq!(input.delta_value(at), Ok(&Some(4)));
    for reader in [In::outside(&place, 2, 2), In::new(&place, 3)] {
        assert_eq!(reader.removed_value(at), Err(unset.clone()));
        assert_eq!(reader.delta_value(at), Err(unset.clone()));
        assert!(reader.read(at).unwrap().eq([&Some(4)]));
    }
}

/// EXPR-7, END-9, ERR-14. Check the newest arrival every tick through
/// multiple blocks and a departure. A read still requires readiness.
#[test]
fn checked_positions_track_the_window() {
    let at = crate::Place {
        file: "held.hgl",
        line: 1,
    };
    let mut place = Stamped::never(CountWindow::<i64, 8192, 1>::default());
    assert_eq!(
        In::new(&place, 1).checked_window(at).err(),
        Some(crate::Fault::new("value.unset_read", at))
    );
    for tick in 1..=8193 {
        Out::new(&mut place, tick).arrive(tick);
        let held = In::new(&place, tick).checked_window(at).unwrap();
        assert_eq!(held.get(held.len() - 1), Some(&tick));
        assert_eq!(held.get(held.len()), None);
    }
    let held = In::new(&place, 8193).checked_window(at).unwrap();
    assert_eq!(held.get(0), Some(&2));
    assert_eq!(held.get(63), Some(&65));
}

/// TYPE-11, TIME-7, END-5. Output reads follow each rewrite. The input
/// sees only the last one, including an ordinary collection or a null.
#[test]
fn output_reads_follow_rewrites() {
    let mut place = Stamped::never(CountWindow::<Option<Vec<i64>>, 2, 1>::default());
    let mut out = Out::new(&mut place, 1);
    let at = crate::Place {
        file: "out.hgl",
        line: 1,
    };
    assert!(!out.all_valid());
    assert!(out.checked_window(at).is_err());
    out.arrive(Some(vec![1, 2]));
    assert!(out.values().unwrap().cloned().eq([Some(vec![1, 2])]));
    out.arrive(None);
    assert!(out.values().unwrap().cloned().eq([None]));
    assert_eq!(out.checked_window(at).unwrap().get(0), Some(&None));
    assert_eq!(In::new(&place, 1).arrival(), Some(&None));
}
