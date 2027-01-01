//! G5, MESH-4, MESH-5. What the host of joined meshes allocates and holds, on
//! the book of chains that the bench times.
//!
//! Each limit is what it took when this was written, with the figure of `map`
//! beside it. That is the aim: a limit here may only fall. The allocations are
//! compared for equality, so that one who saves some has to lower the limit.

use super::common::mesh::{Book, book};
use super::{MEMBER, counted, holding, one_key};

/// 1 where a `Mutex` of the standard library puts the system's lock in a block
/// of its own when it is first locked, as on macOS. Elsewhere the lock lies in
/// the `Mutex`. A member has one, and a walk in which a member asks another.
const BOXED: u64 = cfg!(target_vendor = "apple") as u64;
/// What that takes for the one of a member: a block of 64 bytes, and 8 more in
/// the `Mutex`.
const LOCK: i64 = 72 * BOXED as i64;
/// An ask has a `HashMap` of the standard library, whose table ends in a copy
/// of its first control bytes: 16 with SSE2, and otherwise 8.
const CONTROL: i64 = if cfg!(target_feature = "sse2") { 8 } else { 0 };

/// Allocations of a cycle in which a leaf ticks, and the two above it. `map`: 0.
const TICK: u64 = 4 + 2 * BOXED;
/// Of a cycle in which a chain of three members stops. `map`: 0.
const STOP: u64 = 10;
/// Of a cycle in which such a chain starts, into slabs with room. The upper two
/// walk twice, as each waits for the one that it asks. `map`: 0.
const START: u64 = 25 + 7 * BOXED;

/// The chains, and the most bytes that the host holds for a member beside its
/// key and frame, and for an ask: without [`LOCK`] and [`CONTROL`]. `map`: 96 a
/// member. It has no asks.
const HELD: [(i64, i64, i64); 4] = [
    (20_000, 487, 758),
    // The lists are full, or have just doubled.
    (21_846, 851, 756),
    (38_230, 507, 758),
    (43_690, 450, 757),
];

const ROUNDS: i64 = if cfg!(miri) { 5 } else { 500 };
const CHAINS: i64 = if cfg!(miri) { 3 } else { 100 };

/// A book in which each chain has one client, after its first cycle.
fn started(ticks: i64) -> Book {
    let mut book = book(ticks);
    for key in 0..CHAINS {
        book.host.request(book.top, key);
    }
    assert_eq!(book.host.cycle(1).unwrap().starts, 3 * CHAINS as usize);
    book
}

/// The most allocations of one of [`ROUNDS`] cycles that each compute so many
/// members, after as many to grow in, and the bytes that all of them kept.
fn most(mut book: Book, computed: usize) -> (u64, i64) {
    let mut round = |now| {
        let (work, made) = counted(|| book.host.cycle(now).unwrap());
        assert_eq!((work.completed, work.pauses), (computed, 0));
        made
    };
    for now in 2..2 + ROUNDS {
        round(now);
    }
    let made: Vec<_> = (2 + ROUNDS..2 + 2 * ROUNDS).map(round).collect();
    book.host.end().unwrap();
    let most = made.iter().map(|made| made.allocations).max().unwrap();
    (most, made.iter().map(|made| made.bytes).sum())
}

#[test]
fn a_steady_tick_of_a_mesh_allocates_no_more_than_it_did() {
    let (made, bytes) = most(started(2 * ROUNDS), 3);
    assert_eq!(
        (made, bytes),
        (TICK, 0),
        "allocations for a tick of three, and bytes kept"
    );
}

/// As in a `map`.
#[test]
fn a_quiet_cycle_of_a_mesh_allocates_nothing() {
    assert_eq!(most(started(0), 0), (0, 0));
}

/// MESH-4. A chain loses its only client, and the next one gets its slots.
#[test]
fn a_stop_and_a_start_in_a_mesh_allocate_no_more_than_they_did() {
    let Book { mut host, top, .. } = started(0);
    let mut now = 1;
    // The cycle that stops chain `key`, then the one that starts the next.
    let mut turn = |key| {
        let (work, stop) = counted(|| {
            host.release(top, key);
            now += 1;
            host.cycle(now).unwrap()
        });
        assert_eq!((work.starts, work.stops), (0, 3));
        let (work, start) = counted(|| {
            host.request(top, key + CHAINS - 1);
            now += 1;
            host.cycle(now).unwrap()
        });
        assert_eq!((work.starts, work.stops), (3, 0));
        (stop, start)
    };
    for key in 1..=ROUNDS {
        turn(key);
    }
    let made: Vec<_> = (ROUNDS + 1..=2 * ROUNDS).map(turn).collect();
    let bytes: i64 = made.iter().map(|(a, b)| a.bytes + b.bytes).sum();
    let stop = made.iter().map(|(stop, _)| stop.allocations).max().unwrap();
    let start = made.iter().map(|(_, start)| start.allocations).max();
    let start = start.unwrap();
    host.end().unwrap();
    assert_eq!(
        (stop, start, bytes),
        (STOP, START, 0),
        "a chain of three: allocations to stop, to start, and bytes kept"
    );
}

/// What the host holds after the first cycle beside the keys and frames of its
/// members, three for each chain. Each has a client, so that a book with asks
/// and one without differ in the asks alone.
fn held(chains: i64, asks: bool) -> i64 {
    let Book {
        mut host,
        leaf,
        middle,
        top,
        frames,
    } = book(0);
    let (work, made) = counted(|| {
        // Key 0 has another plan.
        for key in 1..=chains {
            if asks {
                for instance in [leaf, middle, top] {
                    host.request(instance, key);
                }
            } else {
                for third in 0..3 {
                    host.request(leaf, key + third * chains);
                }
            }
        }
        host.cycle(1).unwrap()
    });
    assert_eq!(work.starts as i64, 3 * chains);
    host.end().unwrap();
    let frames = if asks { frames } else { [frames[0]; 3] };
    let own = frames.map(|bytes| bytes.next_multiple_of(16) as i64 + 8);
    made.bytes - chains * own.iter().sum::<i64>()
}

#[test]
fn a_member_and_an_ask_of_a_mesh_take_no_more_than_they_did() {
    if cfg!(miri) {
        // Few members do not pay for the lists. This only looks for faults.
        held(8, true);
        return;
    }
    let mut over = Vec::new();
    for (chains, member, ask) in HELD {
        let (members, asks) = (3 * chains, 2 * chains);
        let alone = held(chains, false);
        let asking = held(chains, true) - alone;
        let [without, with] = [false, true].map(|map| holding(one_key(2, members), map).1);
        let frame = (MEMBER as u64).next_multiple_of(16) as i64;
        let map = (with.bytes - without.bytes) as f64 / members as f64 - (frame + 8) as f64;
        let took = format!(
            "{members} members: {:.2} bytes each, where `map` takes {map:.2}, and {:.2} an ask",
            alone as f64 / members as f64,
            asking as f64 / asks as f64,
        );
        println!("{took}");
        if alone > (member + LOCK) * members || asking > (ask + CONTROL) * asks {
            over.push(took);
        }
    }
    assert!(over.is_empty(), "over the limits: {over:#?}");
}
