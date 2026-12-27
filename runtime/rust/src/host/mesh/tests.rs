//! Virtual turns of two joined meshes. Traces are from mesh.md §2,
//! including the departures from hgraph 0.9.41 in cases 5–8.

use super::Change::{Select, Tick};
use super::{Counts, Member, Mesh, Output, Sample};
use crate::{NEVER, Time};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Key {
    Price(usize),
    Risk(usize),
}
use Key::{Price, Risk};

impl Key {
    fn index(self) -> usize {
        match self {
            Price(i) | Risk(i) => i,
        }
    }
}

#[derive(Default, Clone)]
struct Terms {
    own: Option<i64>,
    reads: Vec<Key>,
    hold: bool,
}

fn sum(own: i64, reads: &[Key]) -> Terms {
    Terms {
        own: Some(own),
        reads: reads.to_vec(),
        hold: false,
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Error {
    PriceCircle,
    RiskCircle,
}

struct Book {
    runs: usize,
    last: Time,
}

impl Member for Book {
    type Key = Key;
    type Feed = [Terms];
    type Value = i64;
    type Error = Error;

    fn start(_: Key) -> Self {
        Self {
            runs: 0,
            last: NEVER,
        }
    }

    fn select(key: Key, feed: &[Terms], asks: &mut Vec<Key>) {
        asks.extend_from_slice(&feed[key.index()].reads);
    }

    fn circle(key: Key) -> Error {
        match key {
            Price(_) => Error::PriceCircle,
            Risk(_) => Error::RiskCircle,
        }
    }

    fn compute<'a>(
        &mut self,
        now: Time,
        key: Key,
        feed: &[Terms],
        inputs: impl ExactSizeIterator<Item = Sample<'a, i64, Error>>,
    ) -> Output<i64, Error> {
        assert!(self.last < now, "second computation of {key:?} at {now}");
        self.runs += 1;
        self.last = now;
        let terms = &feed[key.index()];
        let Some(mut total) = terms.own else {
            return Output::Lose;
        };
        for input in inputs {
            match input.value {
                None if terms.hold => return Output::Hold,
                None => return Output::Lose,
                Some(Ok(price)) => total += *price,
                // Risk can make its own value of an error.
                Some(Err(_)) if matches!(key, Risk(_)) => total -= 1,
                Some(Err(e)) => return Output::Publish(Err(*e)),
            }
        }
        Output::Publish(Ok(total))
    }
}

fn shown(host: &Mesh<Book>, key: Key) -> (Option<Result<i64, Error>>, Time) {
    let sample = host.read(key).unwrap();
    (
        sample.value.map(|v| v.copied().map_err(|e| *e)),
        sample.stamp,
    )
}

fn runs(host: &Mesh<Book>, key: Key) -> usize {
    host.states[host.index[&key] as usize]
        .as_ref()
        .unwrap()
        .runs
}

#[test]
fn diamond_in_one_turn_and_one_tick_per_reader() {
    // Cases 1–3, 13–15. Only the root has an outside client (SVC-23).
    let mut host = Mesh::<Book>::default();
    let mut feed = [
        sum(10, &[]),
        sum(0, &[Price(0)]),
        sum(0, &[Price(0)]),
        sum(0, &[Price(1), Price(2)]),
    ];
    assert!(host.request(Risk(3)).is_none());
    assert!(host.request(Risk(3)).is_none());
    assert_eq!(
        host.cycle(1, &feed, []),
        Counts {
            starts: 4,
            hold_visits: 0,
            selections: 4,
            computations: 4,
            stops: 0,
        }
    );
    assert_eq!(shown(&host, Risk(3)), (Some(Ok(20)), 1));
    host.release(Risk(3));
    feed[0].own = Some(11);
    assert_eq!(host.cycle(2, &feed, [Tick(Price(0))]).computations, 4);
    assert_eq!(shown(&host, Risk(3)), (Some(Ok(22)), 2));

    // SVC-37. A new client samples an inline member at once.
    assert_eq!(host.request(Price(0)).unwrap().value, Some(Ok(&11)));
    host.release(Risk(3));
    assert_eq!(host.cycle(3, &feed, []).stops, 3);
    assert_eq!(runs(&host, Price(0)), 2);
    host.release(Price(0));
    assert_eq!(
        host.cycle(4, &feed, [Tick(Price(0)), Select(Price(0))]),
        Counts {
            stops: 1,
            hold_visits: 2,
            ..Counts::default()
        }
    );
    assert!(host.request(Price(0)).is_none());
    host.cycle(5, &feed, []);
    assert_eq!(runs(&host, Price(0)), 1);
}

#[test]
fn a_selection_holds_its_own_edge_even_when_the_keys_match() {
    // Case 5 (hgraph#2498) and §5 fault 3.
    let mut host = Mesh::<Book>::default();
    let mut feed = [sum(10, &[]), sum(5, &[]), sum(0, &[Price(0), Price(0)])];
    host.request(Price(2));
    host.cycle(1, &feed, []);
    feed[2].reads[1] = Price(1);
    assert_eq!(host.cycle(2, &feed, [Select(Price(2))]).stops, 0);
    feed[0].own = Some(11);
    host.cycle(3, &feed, [Tick(Price(0))]);
    assert_eq!(shown(&host, Price(2)), (Some(Ok(16)), 3));
    assert_eq!(host.cycle(4, &feed, [Select(Price(2))]).computations, 0);
    assert_eq!(shown(&host, Price(2)), (Some(Ok(16)), 3));
}

#[test]
fn a_handover_keeps_state_and_resumes_a_pending_selection() {
    // Case 6 (SVC-9). A suspended member can be asked for again.
    let mut host = Mesh::<Book>::default();
    let mut feed = [sum(1, &[]), sum(2, &[]), sum(3, &[])];
    host.request(Price(0));
    host.request(Risk(1));
    host.cycle(1, &feed, []);
    host.release(Price(0));
    feed[1].reads.push(Price(0));
    feed[0].reads.push(Price(2));
    let counts = host.cycle(2, &feed, [Select(Risk(1)), Select(Price(0))]);
    assert_eq!(
        (counts.starts, counts.stops, counts.computations),
        (1, 0, 3)
    );
    assert_eq!(shown(&host, Risk(1)), (Some(Ok(6)), 2));
    assert_eq!(runs(&host, Price(0)), 2);
    host.request(Risk(2));
    feed[1].reads.clear();
    feed[2].reads.push(Price(0));
    feed[0].reads.clear();
    host.cycle(3, &feed, [Select(Risk(1)), Select(Price(0))]);
    assert_eq!(runs(&host, Price(0)), 3);
    assert_eq!(shown(&host, Risk(2)), (Some(Ok(4)), 3));
    assert!(host.read(Price(2)).is_none());
}

#[test]
fn reversal_and_an_uphill_read_see_todays_tick() {
    // Cases 2, 4, 7. Both selection orders must discard yesterday's edge.
    for reverse in [false, true] {
        let mut host = Mesh::<Book>::default();
        let mut feed = [
            sum(10, &[Price(1)]),
            sum(5, &[]),
            sum(0, &[Price(0), Price(1)]),
        ];
        host.request(Price(2));
        host.cycle(1, &feed, []);
        feed[0].reads.clear();
        feed[1].reads.push(Price(0));
        let mut changes = [Select(Price(0)), Select(Price(1))];
        if reverse {
            changes.reverse();
        }
        assert_eq!(host.cycle(2, &feed, changes).computations, 3);
        assert_eq!(shown(&host, Price(0)), (Some(Ok(10)), 2));
        assert_eq!(shown(&host, Price(1)), (Some(Ok(15)), 2));
        assert_eq!(shown(&host, Price(2)), (Some(Ok(25)), 2));
        feed[0].own = Some(12);
        host.cycle(3, &feed, [Tick(Price(0))]);
        assert_eq!(shown(&host, Price(2)), (Some(Ok(29)), 3));
    }
}

#[test]
fn every_path_in_a_circle_across_meshes_and_a_reader_outside() {
    // Cases 8, 9 and 13. The basket reaches X directly and through F.
    let mut host = Mesh::<Book>::default();
    let mut feed = [
        sum(2, &[Price(1), Risk(2)]),
        sum(3, &[]),
        sum(4, &[Price(1)]),
        sum(10, &[Price(0)]),
        sum(100, &[]),
    ];
    host.request(Risk(3));
    host.request(Price(4));
    host.cycle(1, &feed, []);
    feed[1].reads.push(Price(0));
    feed[4].own = Some(101);
    host.cycle(2, &feed, [Select(Price(1)), Tick(Price(4))]);
    for key in [Price(0), Price(1), Risk(2)] {
        assert_eq!(shown(&host, key), (Some(Err(Book::circle(key))), 2));
    }
    assert_eq!(shown(&host, Risk(3)), (Some(Ok(9)), 2));
    assert_eq!(shown(&host, Price(4)), (Some(Ok(101)), 2));
    feed[1].own = Some(5);
    assert_eq!(host.cycle(3, &feed, [Tick(Price(1))]).computations, 1);
    assert_eq!(runs(&host, Price(1)), 3);
    assert_eq!(shown(&host, Price(1)).1, 2);
    feed[1].reads.clear();
    host.cycle(4, &feed, [Select(Price(1))]);
    assert_eq!(shown(&host, Risk(3)), (Some(Ok(26)), 4));
    feed[1].reads.push(Price(0));
    host.cycle(5, &feed, [Select(Price(1))]);
    host.release(Risk(3));
    assert_eq!(host.cycle(6, &feed, []).stops, 4);
    assert_eq!(host.index.len(), 1);
}

#[test]
fn repair_to_a_cold_key_loses_once_or_holds_a_computed_error() {
    // TIME-3, CTRL-13. An alias loses its value. A computation may hold.
    for hold in [false, true] {
        let mut host = Mesh::<Book>::default();
        let mut feed = [sum(0, &[Price(1)]), sum(0, &[Price(0)]), Terms::default()];
        feed[0].hold = hold;
        host.request(Price(0));
        host.request(Price(1));
        host.cycle(1, &feed, []);
        feed[0].reads[0] = Price(2);
        host.cycle(2, &feed, [Select(Price(0))]);
        for key in [Price(0), Price(1)] {
            let expected = if hold {
                (Some(Err(Error::PriceCircle)), 2)
            } else {
                (None, -2)
            };
            assert_eq!(shown(&host, key), expected);
        }
        assert_eq!(host.cycle(3, &feed, []).computations, 0);
        feed[2].own = Some(7);
        assert_eq!(host.cycle(4, &feed, [Tick(Price(2))]).computations, 3);
        assert_eq!(shown(&host, Price(1)), (Some(Ok(7)), 4));
    }
}

#[test]
fn a_sparse_tick_has_the_same_count_at_both_sizes() {
    for n in if cfg!(miri) {
        [10, 20]
    } else {
        [1_000, 100_000]
    } {
        let mut host = Mesh::<Book>::default();
        let mut feed = vec![sum(1, &[]); n];
        feed[1].reads.push(Price(0));
        feed[2].reads.push(Price(1));
        for i in 2..n {
            host.request(Price(i));
        }
        assert_eq!(host.cycle(1, &feed, []).starts, n);
        assert_eq!(
            host.cycle(2, &feed, [Tick(Price(0))]),
            Counts {
                computations: 3,
                ..Counts::default()
            }
        );
    }
}

// A deliberately different model. Close the relation on a tiny fixed set
// of prices, then evaluate each requested sum by ordinary recursion.
// A price propagates an error from any reachable circle.
fn compare(host: &Mesh<Book>, feed: &[Terms], clients: &[bool], now: Time) {
    fn value(feed: &[Terms], reach: &[usize], i: usize) -> Result<i64, Error> {
        if reach[i] & (1 << i) != 0 {
            return Err(Error::PriceCircle);
        }
        let mut total = feed[i].own.unwrap();
        for &key in &feed[i].reads {
            total += value(feed, reach, key.index())?;
        }
        Ok(total)
    }

    let mut reach = vec![0usize; feed.len()];
    for (i, terms) in feed.iter().enumerate() {
        for key in &terms.reads {
            reach[i] |= 1 << key.index();
        }
    }
    for i in 0..feed.len() {
        let below = reach[i];
        for set in &mut reach {
            if *set & (1 << i) != 0 {
                *set |= below;
            }
        }
    }
    let mut held = 0;
    for (i, &client) in clients.iter().enumerate() {
        if client {
            held |= reach[i] | (1 << i);
        }
    }
    for (i, &below) in reach.iter().enumerate() {
        let key = Price(i);
        let expected = held & (1 << i) != 0;
        assert_eq!(host.read(key).is_some(), expected, "at {now}, {key:?}");
        if expected {
            let s = host.index[&key];
            let links = &host.links[s as usize];
            assert_eq!(
                links.leader.is_some(),
                below & (1 << i) != 0,
                "at {now}, {key:?}"
            );
            assert_eq!(
                shown(host, key).0,
                Some(value(feed, &reach, i)),
                "at {now}, {key:?}"
            );
            for &t in &links.inputs {
                let other = &host.links[t as usize];
                if links.leader.is_some() && links.leader == other.leader {
                    assert_eq!(links.rank, other.rank);
                } else {
                    assert!(links.rank > other.rank);
                }
            }
        }
    }
}

#[test]
fn compare_each_turn_with_reachability_and_plain_recursion() {
    const N: usize = 9;
    let mut host = Mesh::<Book>::default();
    let mut feed = vec![sum(1, &[]); N];
    let mut clients = [false; N];
    let mut seed = 3_857_u64;
    let mut draw = |bound: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 32) as usize % bound
    };
    for now in 1..=if cfg!(miri) { 30 } else { 5000 } {
        let mut changes = Vec::new();
        for _ in 0..=draw(5) {
            let i = draw(N);
            match draw(4) {
                0 => {
                    if clients[i] {
                        host.release(Price(i));
                    } else {
                        host.request(Price(i));
                    }
                    clients[i] = !clients[i];
                }
                1 => {
                    feed[i].own = Some(draw(100) as i64);
                    changes.push(Tick(Price(i)));
                }
                _ => {
                    feed[i].reads = (0..draw(3)).map(|_| Price(draw(N))).collect();
                    changes.push(Select(Price(i)));
                }
            }
        }
        host.cycle(now, &feed, changes);
        compare(&host, &feed, &clients, now);
    }
}

#[test]
fn a_steady_key_keeps_its_stamp_as_readers_trade_places() {
    // SVC-9, case 6. Both clients are already live. Only the selections move.
    let mut host = Mesh::<Book>::default();
    let mut feed = [sum(7, &[]), sum(1, &[Price(0)]), sum(2, &[])];
    host.request(Price(1));
    host.request(Risk(2));
    host.cycle(1, &feed, []);
    feed[1].reads.clear();
    feed[2].reads.push(Price(0));
    assert_eq!(
        host.cycle(2, &feed, [Select(Risk(2)), Select(Price(1))]),
        Counts {
            computations: 2,
            selections: 2,
            hold_visits: 1,
            ..Counts::default()
        }
    );
    assert_eq!(shown(&host, Price(0)), (Some(Ok(7)), 1));
    assert_eq!(shown(&host, Risk(2)), (Some(Ok(9)), 2));
}

#[test]
fn a_self_read_grows_into_another_mesh_then_splits() {
    let mut host = Mesh::<Book>::default();
    let mut feed = [sum(1, &[Price(0)]), sum(2, &[Price(0)])];
    host.request(Price(0));
    host.request(Risk(1));
    host.cycle(1, &feed, []);
    assert_eq!(shown(&host, Price(0)), (Some(Err(Error::PriceCircle)), 1));
    assert_eq!(shown(&host, Risk(1)), (Some(Ok(1)), 1));

    feed[0].reads.push(Risk(1));
    host.cycle(2, &feed, [Select(Price(0))]);
    assert_eq!(shown(&host, Price(0)).1, 1);
    assert_eq!(shown(&host, Risk(1)), (Some(Err(Error::RiskCircle)), 2));

    feed[0].reads.pop();
    host.cycle(3, &feed, [Select(Price(0))]);
    assert_eq!(shown(&host, Price(0)).1, 1);
    assert_eq!(shown(&host, Risk(1)), (Some(Ok(1)), 3));
    host.release(Price(0));
    host.release(Risk(1));
    assert_eq!(host.cycle(4, &feed, []).stops, 2);
}

#[test]
fn a_deep_chain_reverses_and_retires_without_recursing() {
    let n = if cfg!(miri) { 12 } else { 8000 };
    let mut host = Mesh::<Book>::default();
    let mut feed = vec![sum(1, &[]); n];
    for (i, terms) in feed.iter_mut().enumerate().skip(1) {
        terms.reads.push(Price(i - 1));
    }
    host.request(Price(n - 1));
    host.cycle(1, &feed, []);
    assert_eq!(shown(&host, Price(n - 1)), (Some(Ok(n as i64)), 1));
    host.request(Price(0));
    host.release(Price(n - 1));
    for (i, terms) in feed.iter_mut().enumerate() {
        terms.reads.clear();
        if i + 1 < n {
            terms.reads.push(Price(i + 1));
        }
    }
    let counts = host.cycle(2, &feed, (0..n).map(|i| Select(Price(i))));
    assert_eq!(
        (counts.starts, counts.stops, counts.computations),
        (0, 0, n)
    );
    assert_eq!(shown(&host, Price(0)), (Some(Ok(n as i64)), 2));
    host.release(Price(0));
    assert_eq!(host.cycle(3, &feed, []).stops, n);
}

#[test]
fn a_new_internal_error_updates_a_hidden_result_before_repair() {
    // The self read costs one. The second input changes from +5 to -1
    // while the risk is still showing the same circle error (mesh.md §2).
    let mut host = Mesh::<Book>::default();
    let mut feed = [sum(10, &[Risk(0), Price(1)]), sum(5, &[]), Terms::default()];
    host.request(Risk(0));
    host.cycle(1, &feed, []);
    assert_eq!(host.frame(host.index[&Risk(0)]).own, Some(Ok(14)));
    feed[1].reads.push(Risk(0));
    assert_eq!(host.cycle(2, &feed, [Select(Price(1))]).computations, 2);
    assert_eq!(shown(&host, Risk(0)), (Some(Err(Error::RiskCircle)), 1));
    feed[0].reads = vec![Price(2)];
    feed[0].hold = true;
    host.cycle(3, &feed, [Select(Risk(0))]);
    assert_eq!(shown(&host, Risk(0)), (Some(Ok(8)), 3));
}

fn ring(n: usize) -> (Mesh<Book>, Vec<Terms>) {
    let mut host = Mesh::<Book>::default();
    let mut feed = Vec::new();
    for i in 0..n {
        host.request(Price(i));
        feed.push(sum(1, &[Price((i + 1) % n)]));
    }
    host.cycle(1, &feed, []);
    (host, feed)
}

#[test]
fn releasing_all_but_one_client_visits_a_ring_once_per_pass() {
    let n = if cfg!(miri) { 12 } else { 4096 };
    let (mut host, feed) = ring(n);
    for i in 0..n - 1 {
        host.release(Price(i));
    }
    let counts = host.cycle(2, &feed, []);
    assert_eq!(counts.hold_visits, 2 * n);
    assert_eq!((counts.stops, counts.computations), (0, 0));
    host.release(Price(n - 1));
    let counts = host.cycle(3, &feed, []);
    assert_eq!((counts.hold_visits, counts.stops), (2 * n, n));
}

#[test]
fn rotating_the_leader_keeps_only_one_ring_allocation() {
    let n = if cfg!(miri) { 6 } else { 64 };
    let (mut host, mut feed) = ring(n);
    for i in 0..n {
        feed[i].reads.push(Price(i));
        host.cycle(i as Time + 2, &feed, [Select(Price(i))]);
        let root = host.index[&Price(i)];
        assert_eq!(host.links[root as usize].leader, Some(root));
        // A boxed slice owns exactly its length in slots.
        let slots: usize = host.links.iter().map(|link| link.group.len()).sum();
        assert_eq!(slots, n);
    }
}
