//! The counts that fail the build (`docs/design/hgl-rust/DESIGN.md`, 2): what
//! a graph allocates and how much memory it holds, and what a walk evaluates.
//!
//! An allocator that counts needs `unsafe`. It stands in the module `counting`
//! alone.

#![deny(unsafe_code)]

use std::cell::Cell;
use std::sync::Arc;

use common::keyed::{Load, checked, every_key, moving, one_key};
use common::selects::{Turn, chosen, chosen_by_name, chosen_inside, churn, owned};
use common::waiting::{Alarmed, Wait, Waiter, Waiting, waiting};
use common::{Alone, Program, START, Ticking, Ticks, every};
use counting::{Counts, counts};
use hgl_engine::{
    Alarm, Cx, Driver, FOREVER, Fault, In, Instance, InstanceId, Instances, Join, Next, NodeDesc,
    Out, Piece, Place, Plan, Run, Sched, Scheduler, Settings, Wiring, stored,
};

#[forbid(unsafe_code)]
#[expect(dead_code, reason = "only some graph fixtures are used for counts")]
mod common;

#[forbid(unsafe_code)]
#[path = "counts/activity.rs"]
mod activity;

#[forbid(unsafe_code)]
#[path = "counts/alarms.rs"]
mod alarms;

#[forbid(unsafe_code)]
#[path = "counts/branches.rs"]
mod branches;

#[forbid(unsafe_code)]
#[path = "counts/given.rs"]
mod given;

#[forbid(unsafe_code)]
#[path = "counts/mesh.rs"]
mod mesh;

#[forbid(unsafe_code)]
#[path = "counts/reduce.rs"]
mod reduce;

/// The system's allocator, with a count for each thread. A test runs on a
/// thread of its own, so the others do not disturb it.
mod counting {
    #![allow(unsafe_code)]

    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::ops::Sub;

    /// What a thread allocated since it began.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Counts {
        /// How often: each new block, and each one that grew or shrank.
        pub allocations: u64,
        /// The bytes that are held, less those freed.
        pub bytes: i64,
    }

    impl Sub for Counts {
        type Output = Counts;

        fn sub(self, before: Counts) -> Counts {
            Counts {
                allocations: self.allocations - before.allocations,
                bytes: self.bytes - before.bytes,
            }
        }
    }

    thread_local! {
        // No `drop` and no lazy start, so it allocates nothing itself.
        static COUNTS: Cell<Counts> = const { Cell::new(Counts { allocations: 0, bytes: 0 }) };
    }

    /// The counts of this thread.
    pub fn counts() -> Counts {
        COUNTS.get()
    }

    fn count(allocations: u64, bytes: i64) {
        let before = COUNTS.get();
        COUNTS.set(Counts {
            allocations: before.allocations + allocations,
            bytes: before.bytes + bytes,
        });
    }

    struct Counting;

    // SAFETY: each call goes to the system's allocator as it came.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count(1, layout.size() as i64);
            // SAFETY: the caller's promise.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
            count(0, -(layout.size() as i64));
            // SAFETY: the caller's promise.
            unsafe { System.dealloc(block, layout) }
        }

        unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            count(1, size as i64 - layout.size() as i64);
            // SAFETY: the caller's promise.
            unsafe { System.realloc(block, layout, size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;
}

/// What `run` allocates, and what it gives.
fn counted<R>(run: impl FnOnce() -> R) -> (R, Counts) {
    let before = counts();
    let made = run();
    (made, counts() - before)
}

/// The graph of a chain of so many steps, wired and planned.
fn chain(length: i64) -> Plan {
    let mut wiring = Wiring::new();
    let tick = wiring.node::<Ticks>(1, ());
    let last = common::chained(&mut wiring, tick, length);
    wiring.result(last);
    wiring.plan()
}

#[test]
fn a_cycle_allocates_nothing() {
    let programs: [Program; 7] = [
        common::control,
        common::chain::<1>,
        common::chain::<100>,
        common::stateful,
        common::fan_out,
        common::chain_out,
        common::stateful_out,
    ];
    let cycles = if cfg!(miri) { 3 } else { 1000 };
    for program in programs {
        let mut wiring = Wiring::new();
        let source = wiring.node::<Ticks>(cycles, ());
        program(&mut wiring, source, cycles);
        let plan = Arc::new(wiring.plan());
        let mut run = Alone::start(&plan, START).expect("it starts");
        let ((), made) = counted(|| {
            for time in 1..=cycles {
                run.wake(source.node());
                run.cycle(START + time).expect("no node fails");
            }
        });
        let nothing = Counts {
            allocations: 0,
            bytes: 0,
        };
        assert_eq!(made, nothing);
        run.stop().expect("it stops");
    }
}

/// TYPE-5, TIME-7. A struct written by part and a list written whole.
/// The parts lie in the output of the one node that gives them.
#[test]
fn parts_in_place_allocate_nothing() {
    use common::composites::{Ladder, PartialQuote, Spread, Total};

    let cycles = if cfg!(miri) { 3 } else { 1000 };
    let mut wiring = Wiring::new();
    let source = wiring.node::<Ticks>(cycles, ());
    let quote = wiring.node::<PartialQuote>((), (source,));
    let quote = wiring.parts(quote);
    let spread = wiring.node::<Spread>((), (quote.rest.first, quote.first));
    let ladder = wiring.node::<Ladder>((), (spread,));
    let ladder = wiring.parts(ladder);
    let total = wiring.node::<Total>((), (ladder,));
    wiring.result(total);
    let plan = Arc::new(wiring.plan());
    assert_eq!(plan.nodes(), 5);
    let mut run = Alone::start(&plan, START).expect("it starts");
    let ((), made) = counted(|| {
        for time in 1..=cycles {
            run.wake(source.node());
            run.cycle(START + time).expect("no node fails");
        }
    });
    assert_eq!((made.allocations, made.bytes), (0, 0));
    run.stop().expect("it stops");
}

/// The frame, at every size.
#[test]
fn a_start_allocates_the_same_at_every_size() {
    let lengths: &[i64] = if cfg!(miri) {
        &[1, 300]
    } else {
        &[1, 1000, 100_000]
    };
    for &length in lengths {
        let plan = Arc::new(chain(length));
        let (run, made) = counted(|| Alone::start(&plan, START));
        assert_eq!(made.allocations, 1, "of {length} steps");
        // It is a block of whole 16 bytes.
        assert!(made.bytes < plan.frame_bytes() as i64 + 16, "{made:?}");
        run.expect("it starts").stop().expect("it stops");
    }
}

/// No node costs an allocation. The lists grow by doubling, so a graph of 100
/// times as many nodes takes at most 7 more for each list.
#[test]
fn a_plan_allocates_nothing_for_each_node() {
    /// The lists of the wiring and the plan that grow with the nodes.
    const LISTS: u64 = 5;
    let (few, many) = if cfg!(miri) {
        (4, 400)
    } else {
        (1000, 100_000)
    };
    let [few, many] = [few, many].map(|length| counted(|| chain(length)).1.allocations);
    assert!(many <= few + 7 * LISTS, "{few} and {many}");
}

/// A stamp and an `i64`. The source also has a number of its own. Before them
/// lie the time of the start and the due words: 16 for the nodes, and one above.
#[test]
fn a_node_without_state_takes_16_bytes_of_the_frame() {
    assert_eq!(chain(1000).frame_bytes(), 8 * (1 + 17) + 16 * 1000 + 24);
}

#[test]
fn a_node_with_an_input_and_a_const_takes_64_bytes_of_the_plan() {
    let lengths = if cfg!(miri) {
        [100, 200]
    } else {
        [1000, 101_000]
    };
    let [few, many] = lengths.map(|length| {
        let (plan, made) = counted(|| chain(length));
        // The wiring is gone, so what is held is the plan.
        drop(plan);
        made.bytes
    });
    let node = (many - few) as f64 / (lengths[1] - lengths[0]) as f64;
    println!("{node} bytes of the plan for a node");
    assert!(node <= 64.0, "{node} bytes for a node");
}

/// The instances of a run, and how often the queue asked for one.
struct Held {
    instances: Vec<Instance>,
    asked: usize,
}

impl Instances for Held {
    fn instance(&mut self, id: InstanceId) -> Option<&mut Instance> {
        self.asked += 1;
        self.instances.iter_mut().find(|held| held.id() == id)
    }
}

const NOTHING: Counts = Counts {
    allocations: 0,
    bytes: 0,
};

/// SOURCE-2 to SOURCE-4. Include the first suspension, each wake and completion.
#[test]
fn yielding_a_value_allocates_nothing() {
    let mut wiring = Wiring::new();
    let n = if cfg!(miri) { 5 } else { 1000 };
    let ticks = wiring.node::<common::sources::Counter>(every(1, n), ());
    wiring.result(ticks);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    let ((), made) = counted(|| {
        for tick in 0..=n {
            assert_eq!(run.next(Driver::Simulation), Next::Cycle(START + tick));
            run.cycle(START + tick).unwrap();
            let value = run.root().result::<i64>().unwrap().value().copied();
            assert_eq!(value, (tick > 0).then_some(tick));
        }
        assert_eq!(run.next(Driver::Simulation), Next::End);
    });
    assert_eq!(made, NOTHING);
    run.end().unwrap();
}

/// So many timers, the first with a gap of 1 us, the next 2, and so on. A sink
/// keeps each.
fn timers(count: i64) -> Arc<Plan> {
    let mut wiring = Wiring::new();
    for gap in 1..=count {
        let ticks = wiring.node::<Ticking>(every(gap, i64::MAX), ());
        wiring.node::<Sink>((), (ticks,));
    }
    Arc::new(wiring.plan())
}

/// A tick, a cycle with nothing to do, and a timer that is set again.
#[test]
fn a_run_with_timers_allocates_nothing_once_it_has_grown() {
    let (count, cycles) = if cfg!(miri) { (4, 30) } else { (100, 2000) };
    let mut run = Run::start(&timers(count), START, FOREVER).expect("it starts");
    let mut walk = |until| {
        let mut ran = 0;
        while let Next::Cycle(now) = run.next(Driver::Simulation)
            && now <= START + until
        {
            run.cycle(now).expect("no node fails");
            ran += 1;
        }
        // One hint for each timer, no more.
        assert_eq!(run.hints(), count as usize);
        ran
    };
    walk(cycles);
    assert_eq!(counted(|| walk(2 * cycles)), (cycles, NOTHING));

    let mut quiet = Run::start(&timers(1), START, FOREVER).expect("it starts");
    let ((), made) = counted(|| {
        let to = START;
        assert_eq!(quiet.next(Driver::Step { to }), Next::Cycle(to));
        quiet.cycle(to).expect("no node fails");
    });
    assert_eq!(made, NOTHING);
    for mut run in [run, quiet] {
        run.end().expect("it stops");
    }
}

/// CAP-4. Two replay hints share the earliest deadline at start and
/// rearm separately, crossing the initial deadline branch capacity.
#[test]
fn first_cycle_can_split_a_shared_deadline_without_allocating() {
    let mut wiring = Wiring::new();
    for at in 1..=2 {
        let source = wiring.replay(vec![(0, 0_i64), (at, 1)]);
        wiring.node::<Sink>((), (source,));
    }
    for at in 3..=6 {
        let source = wiring.replay(vec![(at, 0_i64)]);
        wiring.node::<Sink>((), (source,));
    }
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    assert_eq!(run.hints(), 6);
    assert_eq!(counted(|| run.cycle(START)), (Ok(()), NOTHING));
    assert_eq!(run.hints(), 6);
    assert_eq!(run.next(Driver::Simulation), Next::Cycle(START + 1));
    run.end().unwrap();
}

/// A tick of a trace, and the last one. What is made is made before the start, and
/// goes with the plan.
#[test]
fn a_tick_of_a_trace_allocates_nothing() {
    let cycles = if cfg!(miri) { 10 } else { 1000 };
    let ((), made) = counted(|| {
        let mut wiring = Wiring::new();
        let x = wiring.replay((0..cycles).map(|at| (2 * at, at)).collect());
        let on = wiring.replay((0..cycles).map(|at| (2 * at, at % 2 == 0)).collect());
        wiring.node::<Sink>((), (x,));
        wiring.result(on);
        let plan = Arc::new(wiring.plan());
        let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
        assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING));
        assert_eq!(
            counted(|| run.next(Driver::Simulation)),
            (Next::End, NOTHING)
        );
        run.end().expect("it stops");
    });
    assert_eq!(made.bytes, 0);
}

/// What it takes to end one instance, and to find the next cycle after it, with
/// so many others in the run: allocations, questions for an instance, and the
/// hints that went.
fn ending(others: usize) -> (Counts, usize, usize) {
    let (part, other) = (timers(5), timers(1));
    let mut sched = Sched::new(START, FOREVER);
    let mut start = |plan| Instance::start(plan, START, &mut sched).expect("it starts");
    // Its hints are pushed first, so the queue finds them before the others'.
    let mut instances = vec![start(&part)];
    instances.extend((0..others).map(|_| start(&other)));
    let mut held = Held {
        instances,
        asked: 0,
    };
    let before = sched.hints();
    let ((), end) = counted(|| held.instances[0].end(sched.given()).expect("it stops"));
    assert_eq!((end, held.asked, sched.hints()), (NOTHING, 0, others));
    let (next, made) = counted(|| sched.next(&mut held, Driver::Simulation));
    // The others all wake there.
    assert_eq!(next, Next::Cycle(START + 1));
    assert_eq!(held.asked, 1);
    (made, held.asked, before - sched.hints())
}

#[test]
fn the_end_of_a_part_costs_the_same_among_many() {
    let many = if cfg!(miri) { 30 } else { 1000 };
    let few = ending(1);
    assert_eq!(few.0, NOTHING);
    assert_eq!(few, ending(many));
}

const MAP: &NodeDesc = &NodeDesc {
    name: "map",
    at: Place {
        file: "counts.hgl",
        line: 3,
    },
};

/// Runs so many cycles.
fn walk(run: &mut Run, cycles: i64) {
    for _ in 0..cycles {
        let Next::Cycle(now) = run.next(Driver::Simulation) else {
            panic!("the run is over");
        };
        run.cycle(now).expect("no node fails");
    }
}

/// A run of a `map` over a source, and what it holds after its first cycle.
fn holding(load: Load, map: bool) -> (Run, Counts) {
    let plan = Arc::new(checked(load, map).plan());
    counted(|| {
        let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
        walk(&mut run, 1);
        run
    })
}

/// A key that ticks, and one that leaves while another comes: a stop, and a
/// start into a slab with room.
#[test]
fn a_turn_of_a_map_allocates_nothing_once_it_has_grown() {
    let (keys, cycles) = if cfg!(miri) { (3, 10) } else { (100, 1000) };
    for load in [one_key, every_key, moving] {
        let (mut run, _) = holding(load(i64::MAX, keys), true);
        walk(&mut run, cycles);
        assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING));
        run.end().expect("it stops");
    }
}

/// G4, MAP-2, MAP-5. A set that is split, and one of explicit keys: a member that comes as
/// another leaves. The trace itself copies each change, so that is taken off.
#[test]
fn a_turn_of_a_map_over_a_set_allocates_nothing_once_it_has_grown() {
    use hgl_engine::collections::{SetDelta, SetEdit};
    use hgl_engine::{Dict, Set};

    let cycles = if cfg!(miri) { 10 } else { 500 };
    let made = [0, 1, 2].map(|splits| {
        let mut wiring = Wiring::new();
        let change = |at: i64| {
            SetEdit::Delta(SetDelta {
                added: vec![at % 3],
                removed: vec![(at + 2) % 3],
            })
        };
        let set =
            wiring.replay_edits::<Set<i64>>((0..2 * cycles).map(|at| (at, change(at))).collect());
        let values = wiring.replay_edits::<Dict<i64, i64>>(vec![]);
        if splits == 0 {
            wiring.result(set);
        } else {
            let members = wiring.members(set);
            let result = if splits == 1 {
                wiring.map(MAP, Join::Inner, (members,), |inner, (x,)| inner.owned(x))
            } else {
                wiring.map(MAP, Join::Left, (members, values), |inner, (_, x)| {
                    inner.owned(x)
                })
            };
            wiring.result(result);
        }
        let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
        walk(&mut run, cycles);
        let made = counted(|| walk(&mut run, cycles)).1;
        run.end().unwrap();
        made
    });
    assert_eq!(made[1], made[0]);
    assert_eq!(made[2], made[0]);
}

/// G2, END-10. Stopping several members without a return needs no index
/// of cycle positions. A single prior stop gives the host room in its list
/// of stopped frames without warming the table for a batch of removals.
#[test]
fn stopping_two_members_without_a_return_allocates_nothing() {
    use common::keyed::mapped;
    use common::members::Act::{Remove, Set};
    use common::members::dict;

    let mut wiring = Wiring::new();
    let script = vec![
        (1, vec![Set(1, 1), Set(2, 2), Set(3, 3)]),
        (2, vec![Remove(1)]),
        (3, vec![Remove(2), Remove(3)]),
    ];
    let input = dict(&mut wiring, script);
    let result = mapped(&mut wiring, input);
    wiring.result(result);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    walk(&mut run, 2);
    assert_eq!(counted(|| walk(&mut run, 1)), ((), NOTHING));
    let result = run.root().result::<hgl_engine::Dict<i64, i64>>().unwrap();
    assert_eq!(result.removed().count(), 2);
    run.end().unwrap();
}

/// Keys that come and go in one of two dictionaries, and never have a member. The
/// host gives their places to the next ones.
#[test]
fn a_key_that_waits_for_the_other_dictionary_leaves_nothing() {
    let (keys, cycles) = if cfg!(miri) { (3, 10) } else { (100, 1000) };
    let mut wiring = Wiring::new();
    let some = wiring.node::<common::keyed::Changes>(moving(i64::MAX, keys), ());
    let one = wiring.node::<common::keyed::Changes>(one_key(1, 1), ());
    let made = wiring.map(MAP, Join::Inner, (some, one), |inner, (some, one)| {
        inner.node::<common::keyed::Sum>((), (some, one))
    });
    wiring.result(made);
    let plan = Arc::new(wiring.plan());
    let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
    walk(&mut run, cycles);
    assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING));
    run.end().expect("it stops");
}

/// The frame of a member of [`mapped`]: the time of its start, one due word,
/// two outputs, and one with a counter.
const MEMBER: i64 = 8 + 8 + 2 * 16 + 24;

/// A key and a frame of so many bytes, and at most 96 more. The lists of the
/// host double, so the sizes are such that they are full, or half empty.
#[test]
fn a_member_takes_96_bytes_beside_its_key_and_frame() {
    let sizes: &[i64] = if cfg!(miri) {
        &[400]
    } else {
        &[
            60_000, 70_000, 114_600, 114_700, 131_000, 132_000, 1_000_000,
        ]
    };
    let frame = (MEMBER as u64).next_multiple_of(16) as i64;
    for &keys in sizes {
        let [without, with] = [false, true].map(|map| holding(one_key(2, keys), map).1);
        let member = (with.bytes - without.bytes) as f64 / keys as f64;
        let host = member - (frame + 8) as f64;
        println!("{member:.1} bytes a member of {keys}, {host:.1} of them the host's");
        let source = without.bytes as f64 / keys as f64;
        println!("  beside {source:.1} for its entry in the source");
        assert!(host <= 96.0, "{host} bytes for a member of {keys}");
        // A block of the slab has 64 members, and no member has one of its own.
        // Each list of the host doubles some 18 times. There are at most 12.
        let made = with.allocations - without.allocations;
        assert!(made <= keys as u64 / 64 + 220, "{made} for {keys} members");
    }
}

/// G2, G4, MAP-10. The first loss of every value must fit in the space
/// made for the slots, even when the host's lists have just doubled.
#[test]
fn clearing_every_split_value_stays_within_the_member_budget() {
    use common::keyed::child;
    use common::members::{Act::Set, Clears, dict};
    use hgl_engine::Dict;

    // Include the first slots after the result, member and split lists
    // grow, and sizes where the extra set alone used to break the limit.
    // Each case gives the key count, split count and number of chained children.
    let cases: &[(i64, usize, i64)] = if cfg!(miri) {
        &[(98, 1, 1), (167, 2, 1)]
    } else {
        &[
            (32, 1, 1),
            (98, 1, 1),
            (167, 2, 1),
            (321, 1, 1),
            (577, 2, 1),
            (641, 2, 1),
            (641, 2, 2),
            (1_025, 2, 1),
            (1_153, 2, 1),
            (1_153, 2, 2),
            (1_281, 2, 1),
            (1_281, 2, 2),
            (4_105, 1, 1),
            (132_000, 1, 1),
            (139_712, 2, 1),
        ]
    };
    let measure = |keys: i64, splits: usize, children: i64| {
        let [(base_fill, base_held, base_clear), (fill, held, clear)] = [false, true].map(|map| {
            let mut wiring = Wiring::new();
            let all = |value| (0..keys).map(|key| Set(key, value)).collect();
            let source = dict(&mut wiring, vec![(1, all(1)), (2, all(0))]);
            let values = wiring.map(MAP, Join::Inner, (source,), |inner, (x,)| {
                inner.node::<Clears>((), (x,))
            });
            let chain = |inner: &mut Wiring, x| (0..children).fold(x, |x, _| child(inner, x));
            let result = if !map {
                values
            } else if splits == 2 {
                wiring.map(MAP, Join::Inner, (source, values), |inner, (_, x)| {
                    chain(inner, x)
                })
            } else {
                wiring.map(MAP, Join::Inner, (values,), |inner, (x,)| chain(inner, x))
            };
            wiring.result(result);
            let plan = Arc::new(wiring.plan());
            let ((mut run, fill), held) = counted(|| {
                let mut run = Run::start(&plan, 8, FOREVER).unwrap();
                let (_, fill) = counted(|| run.cycle(9).unwrap());
                (run, fill)
            });
            let (_, clear) = counted(|| run.cycle(10).unwrap());
            let result = run.root().result::<Dict<i64, i64>>().unwrap();
            assert_eq!(result.keys().count() as i64, keys);
            if !map {
                assert_eq!(result.removed().count() as i64, keys);
            }
            run.end().unwrap();
            (fill, held, clear)
        });
        let made = (fill - base_fill).allocations;
        let bytes = (held - base_held).bytes;
        // The start time and due word are shared by all children.
        let size = 16 + children * (MEMBER - 16);
        let frame = (size as u64).next_multiple_of(16) as i64;
        let host = bytes as f64 / keys as f64 - (frame + 8) as f64;
        let extra = clear - base_clear;
        println!(
            "{keys} keys, splits={splits}, {frame} B frame, {made} allocations on fill, {bytes} B held, {extra:?} on clear, {host:.2} bytes beside key and frame"
        );
        assert_eq!(extra, NOTHING);
        (made, bytes, host)
    };
    // Tiny maps already exceeded G2. Bound both first-fill
    // allocations and total retained bytes by the host before split history.
    let mut over = Vec::new();
    for (sizes, allocations, retained) in [
        (1..=3, 13, 1716),
        (4..=4, 14, 1784),
        (5..=7, 21, 2232),
        (8..=8, 22, 2368),
        (9..=14, 31, 3280),
        (15..=16, 32, 3552),
    ] {
        let last = *sizes.end();
        for keys in sizes {
            if cfg!(miri) && keys != last {
                continue;
            }
            let (made, bytes, _) = measure(keys, 1, 1);
            if made > allocations || bytes > retained {
                over.push(format!("{keys} keys: {made} allocations, {bytes} bytes"));
            }
        }
    }
    assert!(over.is_empty(), "over the budget: {over:#?}");
    for &(keys, splits, children) in cases {
        let (made, bytes, host) = measure(keys, splits, children);
        assert!(host <= 96.0, "{host} bytes for a member of {keys}");
        if keys == 641 {
            // Include both staggered list reallocations in the first fill.
            let retained = if children == 1 { 114_144 } else { 147_984 };
            assert!(made <= 104, "{made} allocations for {keys} keys");
            assert!(bytes <= retained, "{bytes} bytes for {keys} keys");
        }
    }
}

/// The blocks of a slab are as long as the settings say. 100 members lie in blocks of
/// 4, 4, 8, 16, 32 and 64 slots, in one of 128, or in 100 of one. The result is the same.
#[test]
fn the_settings_give_the_blocks_of_a_slab() {
    use common::keyed::child;
    use common::members::{Act::Set, dict};
    use hgl_engine::Dict;

    let fill = |slab_first_slots, slab_block_slots| {
        let mut wiring = Wiring::with(Settings {
            slab_first_slots,
            slab_block_slots,
            ..Settings::default()
        });
        let all = (0..100).map(|key| Set(key, key)).collect();
        let source = dict(&mut wiring, vec![(1, all)]);
        let result = wiring.map(MAP, Join::Inner, (source,), |inner, (x,)| child(inner, x));
        wiring.result(result);
        let plan = Arc::new(wiring.plan());
        let mut run = Run::start(&plan, 8, FOREVER).unwrap();
        let ((), made) = counted(|| run.cycle(9).unwrap());
        let result = run.root().result::<Dict<i64, i64>>().unwrap();
        let mut entries: Vec<_> = result
            .updated()
            .map(|(key, value)| (key, value.value().copied()))
            .collect();
        entries.sort_unstable();
        assert_eq!(entries.len(), 100);
        run.end().unwrap();
        (entries, made.allocations)
    };
    let (entries, six) = fill(4, 64);
    let (of_one, one) = fill(128, 128);
    let (of_many, many) = fill(1, 1);
    assert_eq!((&of_one, &of_many), (&entries, &entries));
    // The lists of the blocks and slots grow less often with fewer blocks.
    assert!(one + 5 <= six, "{one} and {six} allocations");
    assert!(six + 94 <= many, "{six} and {many} allocations");
}

/// The plan is made before there is a member, and no start adds to it: what a
/// member starts with is one graph's plan, however many there are.
#[test]
fn the_plan_of_a_map_is_the_same_for_any_number_of_members() {
    let [one, many] = [1, 100_000].map(|keys| counted(|| checked(one_key(2, keys), true).plan()).1);
    assert_eq!(one, many);
}

/// Runs members that select from a dictionary of `keys` keys.
fn selecting(members: i64, who: Turn, keys: i64, d: Turn) -> Run {
    let mut wiring = Wiring::new();
    let who = churn(&mut wiring, members, keys, who);
    let d = churn(&mut wiring, keys, i64::MAX, d);
    let made = chosen(&mut wiring, who, d);
    wiring.result(made);
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts")
}

/// The turns of a host whose members select by key: a key that ticks, a member that
/// moves to another key, and members and keys that come and go.
#[test]
fn members_that_select_allocate_nothing_once_they_have_grown() {
    let (members, cycles) = if cfg!(miri) { (3, 12) } else { (100, 1000) };
    for (who, d) in [
        (Turn::Quiet, Turn::Each),
        (Turn::Quiet, Turn::All),
        (Turn::Each, Turn::Quiet),
        (Turn::All, Turn::Each),
        (Turn::Moves, Turn::All),
        (Turn::Each, Turn::Moves),
    ] {
        let mut run = selecting(members, who, members, d);
        walk(&mut run, cycles);
        let made = counted(|| walk(&mut run, cycles));
        assert_eq!(made, ((), NOTHING), "{who:?} and {d:?}");
        run.end().expect("it stops");
    }
}

/// The same for keys of text, short and long. What the members want stays, as a
/// text that a node makes has an allocation of its own.
#[test]
fn members_that_select_by_text_allocate_nothing_once_they_have_grown() {
    let (members, cycles) = if cfg!(miri) { (3, 12) } else { (100, 1000) };
    for d in [Turn::Each, Turn::All, Turn::Moves] {
        let mut wiring = Wiring::new();
        let who = churn(&mut wiring, members, members, Turn::Quiet);
        let entries = churn(&mut wiring, members, i64::MAX, d);
        // One more than there are at a time, for a key that comes as another goes.
        let made = chosen_by_name(&mut wiring, who, entries, members + 1);
        wiring.result(made);
        let plan = Arc::new(wiring.plan());
        let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
        walk(&mut run, cycles);
        assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING), "{d:?}");
        run.end().expect("it stops");
    }
}

/// The same for members of members, whose hosts want keys of the host around.
#[test]
fn members_of_members_that_select_allocate_nothing_once_they_have_grown() {
    let (members, cycles) = if cfg!(miri) { (2, 10) } else { (10, 500) };
    for (who, d) in [
        (Turn::Quiet, Turn::Each),
        (Turn::Each, Turn::All),
        (Turn::Moves, Turn::Each),
    ] {
        let mut wiring = Wiring::new();
        let rows = churn(&mut wiring, 4, 4, Turn::Quiet);
        let who = churn(&mut wiring, members, members, who);
        let d = churn(&mut wiring, members, i64::MAX, d);
        let made = chosen_inside(&mut wiring, rows, who, d);
        wiring.result(made);
        let plan = Arc::new(wiring.plan());
        let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
        walk(&mut run, cycles);
        assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING));
        run.end().expect("it stops");
    }
}

/// The plan has no part that grows with the members: it is made before there is
/// one, and no start, no key and no want adds to it.
#[test]
fn the_plan_of_members_that_select_is_the_same_for_any_number() {
    let [one, many] = [1, 100_000].map(|members| {
        let mut wiring = Wiring::new();
        let who = churn(&mut wiring, members, 100, Turn::Each);
        let d = churn(&mut wiring, 100, i64::MAX, Turn::Each);
        let made = chosen(&mut wiring, who, d);
        wiring.result(made);
        let (plan, made) = counted(|| wiring.plan());
        let bytes = plan.frame_bytes();
        (made, bytes)
    });
    assert_eq!(one, many);
}

/// What a member takes more that selects an entry than one that reads its own: a
/// resolver in its frame, and its want. It is reported, and has no limit of its own.
#[test]
fn a_selection_in_a_member_takes_little_more_than_an_entry() {
    let members = if cfg!(miri) { 100 } else { 100_000 };
    let held = |selects: bool| {
        let mut wiring = Wiring::new();
        let who = churn(&mut wiring, members, 100, Turn::Quiet);
        let d = churn(&mut wiring, 100, i64::MAX, Turn::Quiet);
        let made = if selects {
            chosen(&mut wiring, who, d)
        } else {
            owned(&mut wiring, who)
        };
        wiring.result(made);
        let plan = Arc::new(wiring.plan());
        let (mut run, held) = counted(|| {
            let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
            walk(&mut run, 1);
            run
        });
        run.end().expect("it stops");
        held.bytes
    };
    let (own, selected) = (held(false), held(true));
    let more = (selected - own) as f64 / members as f64;
    println!("{selected} bytes against {own}, {more:.1} more a member of {members}");
    assert!(selected > own);
}

/// What the members hold goes with them, and with the run.
#[test]
fn a_map_gives_back_what_it_holds() {
    let (keys, cycles) = if cfg!(miri) { (3, 10) } else { (100, 300) };
    let ((), made) = counted(|| {
        let (mut run, _) = holding(moving(i64::MAX, keys), true);
        walk(&mut run, cycles);
        run.end().expect("it stops");
    });
    assert_eq!(made.bytes, 0);
    let ((), made) = counted(|| {
        let mut run = selecting(keys, Turn::Moves, keys, Turn::Moves);
        walk(&mut run, cycles);
        run.end().expect("it stops");
    });
    assert_eq!(made.bytes, 0);
}

/// A `map` whose members each have a timer.
fn timed(load: Load) -> Plan {
    let mut wiring = Wiring::new();
    let source = wiring.node::<common::keyed::Changes>(load, ());
    let made = wiring.map(MAP, Join::Inner, (source,), |inner, _| {
        inner.node::<Ticking>(every(7, i64::MAX), ())
    });
    wiring.result(made);
    wiring.plan()
}

/// The queue of the run has one hint for the `map`, and one for the source.
#[test]
fn a_map_has_one_hint_in_the_queue_of_the_run() {
    let cycles = if cfg!(miri) { 10 } else { 200 };
    for keys in [1, if cfg!(miri) { 5 } else { 1000 }] {
        let plan = Arc::new(timed(moving(i64::MAX, keys)));
        let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
        for _ in 0..cycles {
            walk(&mut run, 1);
            assert_eq!(run.hints(), 2);
        }
        // The timers of the members, too, are set again without an allocation.
        walk(&mut run, 2 * cycles);
        assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING));
        run.end().expect("it stops");
    }
}

/// The plan of a node that waits.
fn waiter_plan<P>(how: Waiting) -> Arc<Plan>
where
    P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
{
    let mut wiring = Wiring::new();
    let first = common::members::value(&mut wiring, vec![(0, 0)]);
    let made = wiring.node::<P>(how, (first,));
    wiring.result(made);
    Arc::new(wiring.plan())
}

/// A run of it.
fn waiter<P>(how: Waiting) -> Run
where
    P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
{
    Run::start(&waiter_plan::<P>(how), START, FOREVER).expect("it starts")
}

/// However many wakes are pending, the queue is told of one.
#[test]
fn a_node_with_many_wakes_has_one_hint() {
    let (held, cycles) = if cfg!(miri) { (5, 10) } else { (1000, 1000) };
    for wait in [Wait::Untagged, Wait::Tag, Wait::NewTag, Wait::Moves] {
        let mut run = waiter::<Waiter>(Waiting::new(wait, 3, held));
        for _ in 0..cycles {
            walk(&mut run, 1);
            assert_eq!(run.hints(), 1, "{wait:?}");
        }
        run.end().expect("it stops");
    }
}

/// So many members, which start to wait in the first cycle. Then nothing but their
/// wakes makes a cycle.
fn waiting_members<P>(members: i64, how: impl Fn() -> Waiting) -> Run
where
    P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
{
    let mut wiring = Wiring::new();
    let acts = (0..members).map(|key| common::members::Act::Set(key, key));
    let d = common::members::dict(&mut wiring, vec![(0, acts.collect())]);
    let made = waiting::<P>(&mut wiring, d, how());
    wiring.result(made);
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts")
}

/// The queue of the run has one hint for the `map`, whichever member is next.
#[test]
fn waiting_members_have_one_hint_in_the_queue_of_the_run() {
    let members = if cfg!(miri) { 5 } else { 1000 };
    let one = |mut run: Run| {
        for _ in 0..2 * members {
            walk(&mut run, 1);
            assert_eq!(run.hints(), 1);
        }
        run.end().expect("it stops");
    };
    one(waiting_members::<Waiter>(members, || {
        Waiting::new(Wait::Tag, members, 2)
    }));
    one(waiting_members::<Alarmed>(members, || {
        Waiting::new(Wait::Untagged, members, 0)
    }));
}

/// The whole life of a run with a scheduler that nothing is asked of, against that
/// of a node without one. Then an alarm in a run. Its calls alone are counted in
/// `counts/given.rs`, as the queue of a run grows with its first hints.
#[test]
fn an_alarm_and_an_unused_scheduler_allocate_nothing() {
    fn life<P>() -> Counts
    where
        P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
    {
        let plan = waiter_plan::<P>(Waiting::new(Wait::Unused, 1, 0));
        let life = || {
            let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
            walk(&mut run, 1);
            run.end().expect("it stops");
        };
        // The first run on a thread makes the logs of the nodes.
        life();
        counted(life).1
    }
    assert_eq!(life::<Waiter>(), life::<NoTimer>());

    let mut run = waiter::<Alarmed>(Waiting::new(Wait::Untagged, 1, 0));
    walk(&mut run, 2);
    assert_eq!(counted(|| walk(&mut run, 100)), ((), NOTHING));
    run.end().expect("it stops");
}

stored! {
    /// What a [`Waiter`] is without its scheduler.
    struct NoTimer {}
}
impl Piece for NoTimer {
    const DESC: &'static NodeDesc = Sink::DESC;
    type Consts = Waiting;
    type In = (i64,);
    type Out = i64;

    fn init(_: &Waiting) -> Result<Self, Fault> {
        Ok(NoTimer {})
    }

    fn run(
        &mut self,
        _: &Waiting,
        _: (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.write(1);
        Ok(())
    }
}

/// A member that comes with a timer takes the place of one that left.
#[test]
fn the_start_of_a_member_with_a_timer_allocates_nothing() {
    fn starts<P>(wait: Wait)
    where
        P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
    {
        let (keys, cycles) = if cfg!(miri) { (3, 10) } else { (100, 1000) };
        let mut wiring = Wiring::new();
        // Some leave with a wake that is pending, and in others it came.
        let d = churn(&mut wiring, keys, 7, Turn::Moves);
        let made = waiting::<P>(&mut wiring, d, Waiting::new(wait, 5, 0));
        wiring.result(made);
        let plan = Arc::new(wiring.plan());
        let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
        walk(&mut run, cycles);
        assert_eq!(counted(|| walk(&mut run, cycles)), ((), NOTHING));
        run.end().expect("it stops");
    }
    starts::<Waiter>(Wait::Unused);
    starts::<Alarmed>(Wait::Untagged);
}

/// A tag that is asked for again while it is pending, and one that is asked for
/// again when it is delivered. A tag takes the room of the one before it.
#[test]
fn a_wake_asked_for_again_allocates_nothing() {
    let (held, cycles) = if cfg!(miri) { (5, 20) } else { (1000, 1000) };
    for wait in [Wait::Tag, Wait::NewTag, Wait::Untagged, Wait::Moves] {
        for held in [1, held] {
            let mut run = waiter::<Waiter>(Waiting::new(wait, 1, held));
            // The first delivery, and once the names have grown.
            walk(&mut run, 2);
            let made = counted(|| walk(&mut run, cycles));
            assert_eq!(made, ((), NOTHING), "{wait:?} with {held}");
            run.end().expect("it stops");
        }
    }
}

/// A tag that was delivered leaves nothing.
#[test]
fn a_million_tags_take_the_memory_of_ten() {
    let many = if cfg!(miri) { 100 } else { 1_000_000 };
    // The first run on a thread makes the logs of the nodes.
    let [_, few, many] = [1, 10, many].map(|cycles| {
        counted(|| {
            let mut run = waiter::<Waiter>(Waiting::new(Wait::NewTag, 1, 0));
            walk(&mut run, cycles);
            run
        })
        .1
    });
    println!("{few:?} after 10 tags, {many:?} after many");
    assert_eq!(few, many);
}

/// Reported, with no limit: the size of the two types, and what a member holds for
/// its wakes.
#[test]
fn the_memory_of_a_timer_is_reported() {
    let (alarm, scheduler) = (size_of::<Alarm>(), size_of::<Scheduler>());
    println!("an `Alarm` has {alarm} bytes, a `Scheduler` {scheduler}");
    let members = if cfg!(miri) { 10 } else { 100_000 };
    let held = |wait| {
        let how = || Waiting::new(wait, members, 0);
        counted(|| {
            let mut run = waiting_members::<Waiter>(members, how);
            walk(&mut run, 1);
            run
        })
        .1
    };
    let none = held(Wait::Unused);
    for wait in [Wait::Untagged, Wait::Tag] {
        let more = held(wait) - none;
        let [bytes, made] =
            [more.bytes, more.allocations as i64].map(|sum| sum as f64 / members as f64);
        println!("{wait:?}: {bytes:.1} bytes and {made:.2} allocations a member that waits");
        assert!(more.bytes > 0);
    }
}

thread_local! {
    static EVALUATED: Cell<usize> = const { Cell::new(0) };
}

stored! {
    /// Adds one, and counts the evaluations of all its kind.
    struct Counted {}
}
impl Piece for Counted {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "counted",
        at: Place {
            file: "counts.hgl",
            line: 1,
        },
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Counted {})
    }

    fn run(
        &mut self,
        (): &(),
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        EVALUATED.set(EVALUATED.get() + 1);
        if let Some(value) = value.value() {
            out.write(value + 1);
        }
        Ok(())
    }
}

/// 70 chains of 10, each with a source of its own: so the due set has more
/// than one level.
#[test]
fn a_walk_evaluates_the_nodes_that_are_due_and_no_other() {
    let mut wiring = Wiring::new();
    let mut sources = Vec::new();
    let mut middle = Vec::new();
    for _ in 0..70 {
        let source = wiring.node::<Ticks>(5, ());
        let half = (0..5).fold(source, |last, _| wiring.node::<Counted>((), (last,)));
        let last = (0..5).fold(half, |last, _| wiring.node::<Counted>((), (last,)));
        wiring.node::<Sink>((), (last,));
        sources.push(source.node());
        middle.push(half.node());
    }
    let mut run = Alone::start(&Arc::new(wiring.plan()), START).expect("it starts");
    let mut walk = |time, woken: &[_]| {
        for node in woken {
            run.wake(*node);
        }
        run.cycle(START + time).expect("no node fails");
        EVALUATED.take()
    };
    assert_eq!(walk(1, &[]), 0);
    assert_eq!(walk(2, &sources[..1]), 10);
    assert_eq!(walk(3, &sources), 700);
    // From the fifth node of a chain on.
    assert_eq!(walk(4, &middle[68..]), 2 * 6);
    // Both ends of one chain.
    assert_eq!(walk(5, &[sources[3], middle[3]]), 10);
}

stored! {
    /// Keeps a chain in the graph.
    struct Sink {}
}
impl Piece for Sink {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "sink",
        at: Place {
            file: "counts.hgl",
            line: 2,
        },
    };
    const SINK: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = ();

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Sink {})
    }

    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Ok(())
    }
}

/// TYPE-1. Text allocation and borrowed views of the boundary layout.
#[test]
fn text_shares_one_long_block_and_lends_the_layout() {
    use hgl_engine::types::{Str, put, view};
    use std::hint::black_box;

    let s = "12345678901234567890123";
    for end in 0..=22 {
        let (short, made) = counted(|| Str::from(black_box(&s[..end])));
        assert_eq!(made, NOTHING);
        assert_eq!(short.as_str(), &s[..end]);
    }
    let (long, made) = counted(|| Str::from(black_box(s)));
    assert_eq!(made.allocations, 1);
    let (copy, made) = counted(|| black_box(&long).clone());
    assert_eq!(made, NOTHING);
    assert_eq!(copy.as_str().as_ptr(), long.as_str().as_ptr());
    drop(long);
    assert_eq!(copy.as_str(), s);

    let values = vec![copy];
    let mut buffer = Vec::new();
    put(&values, &mut buffer).unwrap();
    assert_eq!(counted(|| put(&values, &mut buffer)), (Some(()), NOTHING));
    let (first, made) = counted(|| view::<Vec<Str>>(&buffer).unwrap().iter().next());
    assert_eq!(made, NOTHING);
    assert_eq!(first, Some(s));
}

/// CRUN-4, CRUN-6. Retiring instances behind the first wake leaves no backlog
/// for the next event after that wake is withdrawn (DESIGN §2).
#[test]
fn bounded_instance_timer_retirement() {
    let n = if cfg!(miri) { 10 } else { 1000 };
    let plan = |gap| {
        let mut w = Wiring::new();
        let ticks = w.node::<Ticking>(every(gap, 1), ());
        w.result(ticks);
        Arc::new(w.plan())
    };
    let root = plan(3 * n);
    let short = plan(4 * n);
    let mut sched = Sched::new(START, FOREVER);
    let mut held = Held {
        instances: vec![Instance::start(&root, START, &mut sched).unwrap()],
        asked: 0,
    };
    let mut peak = 0;
    for tick in 0..n {
        let mut part = Instance::start(&short, START + 2 * tick + 1, &mut sched).unwrap();
        peak = peak.max(sched.hints());
        if tick % 2 == 0 {
            part.end(sched.given()).unwrap();
        }
        drop(part);
        assert_eq!(sched.hints(), 1);
        assert_eq!(
            sched.next(&mut held, Driver::Simulation),
            Next::Cycle(START + 3 * n)
        );
    }
    assert_eq!(peak, 2);
    held.instances[0].end(sched.given()).unwrap();
    held.asked = 0;
    assert_eq!(sched.next(&mut held, Driver::Simulation), Next::End);
    assert_eq!(held.asked, 0);
}

/// CAP-4, CRUN-4. Replacing one pending wake must not leave a backlog
/// for the first next() after cancellation (DESIGN §2).
#[test]
fn bounded_timer_replacements() {
    let n = if cfg!(miri) { 10 } else { 1000 };
    let mut w = Wiring::new();
    // At T the delay 3N - 2T asks for the absolute deadline 3N - T.
    let x = w.replay(
        (1..=n)
            .map(|t| (t - 1, 3 * n - 2 * t))
            .chain([(n, 0)])
            .collect(),
    );
    let asks = w.node::<common::timed::Asks>((), (x,));
    w.result(asks);
    let mut sched = Sched::new(1, FOREVER);
    let instance = Instance::start(&Arc::new(w.plan()), 1, &mut sched).unwrap();
    let mut held = Held {
        instances: vec![instance],
        asked: 0,
    };
    let mut peak = 0;
    let mut warm = counts();
    for now in 1..=n + 1 {
        assert_eq!(sched.next(&mut held, Driver::Simulation), Next::Cycle(now));
        sched.begin(&mut held, now).unwrap();
        held.instances[0].cycle(now, &mut sched).unwrap();
        peak = peak.max(sched.hints());
        if now == 1 {
            warm = counts();
        }
    }
    held.asked = 0;
    assert_eq!(sched.next(&mut held, Driver::Simulation), Next::End);
    let growth = counts() - warm;
    println!(
        "{n} replacements, peak {peak}, final lookups {}, growth {growth:?}",
        held.asked
    );
    held.instances[0].end(sched.given()).unwrap();
    assert_eq!(peak, 2); // Replay and Asks.
    assert_eq!(held.asked, 0);
    assert_eq!(growth, NOTHING);
}
