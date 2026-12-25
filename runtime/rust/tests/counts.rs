//! The counts that fail the build (`docs/design/hgl-rust/DESIGN.md`, 2): what
//! a graph allocates and how much memory it holds, and what a walk evaluates.
//!
//! An allocator that counts needs `unsafe`. It stands in the module `counting`
//! alone.

#![deny(unsafe_code)]

use std::cell::Cell;
use std::sync::Arc;

use common::{Alone, Program, START, Ticking, Ticks, every};
use counting::{Counts, counts};
use hgl_engine::{
    Cx, Driver, FOREVER, Fault, In, Instance, InstanceId, Instances, Next, NodeDesc, Out, Piece,
    Place, Plan, Run, Sched, Wiring, stored,
};

#[forbid(unsafe_code)]
#[expect(dead_code, reason = "no count reads a result")]
mod common;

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

/// The frame and the due set, at every size.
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
        assert_eq!(made.allocations, 2, "of {length} steps");
        let bytes = plan.frame_bytes() as i64 + plan.nodes() as i64 / 8;
        // The due set has 1 word above 64, and each block may be padded.
        assert!(made.bytes <= bytes + bytes / 64 + 64, "{made:?}");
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

/// A stamp and an `i64`. The source also has a number of its own.
#[test]
fn a_node_without_state_takes_16_bytes_of_the_frame() {
    assert_eq!(chain(1000).frame_bytes(), 16 * 1000 + 24);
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
    let ((), end) = counted(|| held.instances[0].end().expect("it stops"));
    assert_eq!((end, held.asked, sched.hints()), (NOTHING, 0, before));
    let (next, made) = counted(|| sched.next(&mut held, Driver::Simulation));
    // The others all wake there.
    assert_eq!(next, Next::Cycle(START + 1));
    (made, held.asked, before - sched.hints())
}

#[test]
fn the_end_of_a_part_costs_the_same_among_many() {
    let many = if cfg!(miri) { 30 } else { 1000 };
    let few = ending(1);
    assert_eq!(few.0, NOTHING);
    assert_eq!(few, ending(many));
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
