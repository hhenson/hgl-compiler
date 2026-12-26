//! A `main` in place of the one that hgl writes, over the crates that it wrote for
//! `hgl/`: sharing, the counts of gate G1 (`docs/design/hgl-rust/PLAN.md`), and the values
//! of the calls that give an `f64`, which no test of HGL can record on this target
//! yet. It ends with a panic where one of them is wrong.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use hgl_engine::{Driver, FOREVER, Next, Run, Stored, Wire, Wiring};
use hgl_test_host::{START, simulate};

thread_local! {
    /// How often this thread allocated, and the bytes that it holds.
    static COUNTS: Cell<(u64, i64)> = const { Cell::new((0, 0)) };
}

fn count(allocations: u64, bytes: i64) {
    let before = COUNTS.get();
    COUNTS.set((before.0 + allocations, before.1 + bytes));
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

/// What `make` gives, how often it allocated, and the bytes that are held after it.
fn counted<R>(make: impl FnOnce() -> R) -> (R, u64, i64) {
    let before = COUNTS.get();
    let made = make();
    let after = COUNTS.get();
    (made, after.0 - before.0, after.1 - before.1)
}

/// What a chain of `n` nodes takes.
struct Taken {
    nodes: usize,
    /// Allocations: to wire and plan it, to start it, and in its cycles.
    built: u64,
    started: u64,
    cycles: u64,
    /// The bytes of the plan, and of one instance.
    plan: i64,
    frame: u64,
}

fn chained(n: i64) -> Taken {
    let (plan, built, bytes) = counted(|| {
        let mut wiring = Wiring::new();
        let x = wiring.replay(vec![(0, 1), (1, 1), (2, 2)]);
        let last = bench_arithmetic::chained(&mut wiring, x, n);
        wiring.result(last);
        Arc::new(wiring.plan())
    });
    let (run, started, _) = counted(|| Run::start(&plan, START, FOREVER));
    let mut run = run.expect("it starts");
    let (ran, cycles, _) = counted(|| {
        let mut ran = 0;
        while let Next::Cycle(now) = run.next(Driver::Simulation) {
            run.cycle(now).expect("no node fails");
            ran += 1;
        }
        ran
    });
    assert_eq!(ran, 3);
    let last = run.root().result::<i64>().expect("it has a result").value();
    assert_eq!(last, Some(&(2 + n * (n - 1) / 2)));
    run.end().expect("it stops");
    Taken {
        nodes: plan.nodes(),
        built,
        started,
        cycles,
        plan: bytes,
        frame: plan.frame_bytes(),
    }
}

/// The gate G1 on generated code.
fn construction() {
    let (few, many) = (chained(100), chained(10_000));
    assert_eq!((few.nodes, many.nodes), (101, 10_001));
    assert_eq!(few.started, many.started, "allocations at the start");
    assert_eq!(
        (few.cycles, many.cycles),
        (0, 0),
        "allocations in the cycles"
    );
    // Keep the same allocation budget with the sharing table: at most seven
    // doublings of five lists for 100 times as many nodes (runtime/rust/tests/counts.rs).
    assert!(
        many.built <= few.built + 5 * 7,
        "{} and {}",
        few.built,
        many.built
    );
    let nodes = (many.nodes - few.nodes) as f64;
    let plan = (many.plan - few.plan) as f64 / nodes;
    let frame = (many.frame - few.frame) as f64 / nodes;
    println!("{plan} bytes of the plan and {frame} of the frame for a node");
    println!("allocations: {} to start", many.started);
    assert!(plan <= 64.0, "{plan} bytes of the plan for a node");
    assert!(frame <= 32.0, "{frame} bytes of the frame for a node");
}

/// What a graph over an `x` and a `y`, each with one value, gives.
fn value<X, Y>(graph: fn(&mut Wiring, Wire<X>, Wire<Y>) -> Wire<f64>, x: X, y: Y) -> f64
where
    X: Stored + Clone + Default,
    Y: Stored + Clone + Default,
{
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, x)]);
    let y = wiring.replay(vec![(0, y)]);
    let result = graph(&mut wiring, x, y);
    wiring.result(result);
    given(wiring)
}

/// The only value that the result of `wiring` has.
fn given(wiring: Wiring) -> f64 {
    let mut given = Vec::new();
    let ended = simulate(&Arc::new(wiring.plan()), |_, run| {
        let result = run.root().result::<f64>().expect("it has a result");
        given.extend(result.value());
    });
    ended.expect("no node fails");
    assert_eq!(given.len(), 1);
    given[0]
}

/// The same `f64`, its sign of zero too, or both a NaN.
fn check(line: u32, found: f64, expected: f64) {
    let same = found.to_bits() == expected.to_bits() || found.is_nan() && expected.is_nan();
    assert!(same, "line {line}: {found:?} and not {expected:?}");
}

macro_rules! check {
    ($($graph:ident($x:expr, $y:expr) == $expected:expr;)*) => {
        $(check(line!(), value(bench_reals::$graph, $x, $y), $expected);)*
    };
}

/// NUM-1 to NUM-3 and NUM-12: every native that gives an `f64`. Nothing fails by zero.
fn reals() {
    const INFINITE: f64 = f64::INFINITY;
    /// 2^53 + 1, whose nearest `f64` is 2^53.
    const ODD: i64 = 9_007_199_254_740_993;
    check! {
        add_rr(0.1, 0.2) == 0.30000000000000004;
        add_ir(ODD, 0.0) == 9_007_199_254_740_992.0;
        sub_rr(0.5, 2.25) == -1.75;
        sub_ir(3, 0.5) == 2.5;
        sub_ri(0.5, 3) == -2.5;
        mul_rr(1e308, 10.0) == INFINITE;
        mul_ir(-3, 0.5) == -1.5;
        div_ii(ODD, 3) == 3_002_399_751_580_331.0;
        div_ii(1, 0) == INFINITE;
        div_ii(-1, 0) == -INFINITE;
        div_ii(0, 0) == f64::NAN;
        div_rr(1.0, 0.0) == INFINITE;
        div_rr(1.0, -0.0) == -INFINITE;
        div_rr(0.0, 0.0) == f64::NAN;
        div_ir(7, -2.0) == -3.5;
        div_ir(-7, 0.0) == -INFINITE;
        div_ri(-7.0, 2) == -3.5;
        div_ri(7.0, 0) == INFINITE;
        floordiv_rr(-7.5, 2.0) == -4.0;
        floordiv_rr(7.0, 0.0) == INFINITE;
        floordiv_rr(0.0, 0.0) == f64::NAN;
        floordiv_ir(-7, 2.0) == -4.0;
        floordiv_ir(-7, 0.0) == -INFINITE;
        floordiv_ri(-7.5, 2) == -4.0;
        floordiv_ri(7.5, 0) == INFINITE;
        mod_rr(-7.5, 2.0) == 0.5;
        mod_rr(7.0, 0.0) == f64::NAN;
        mod_ir(-7, 2.5) == 0.5;
        mod_ir(7, 0.0) == f64::NAN;
        mod_ri(7.5, -2) == -0.5;
        mod_ri(7.5, 0) == f64::NAN;
    }
    for (x, expected) in [(0.0, -0.0), (-1.5, 1.5)] {
        let mut wiring = Wiring::new();
        let x = wiring.replay(vec![(0, x)]);
        let result = bench_reals::neg_r(&mut wiring, x);
        wiring.result(result);
        check(line!(), given(wiring), expected);
    }
}

/// FN-3, FN-6: both uses of x + y in (x + y) + (x + y) read the same node.
fn shared() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 1)]);
    let y = wiring.replay(vec![(0, 1)]);
    let result = bench_arithmetic::twice(&mut wiring, x, y);
    wiring.result(result);
    // Two sources, one x + y, and the sum of its two uses.
    assert_eq!(wiring.plan().nodes(), 4);
}

/// FN-3: compare bindings after the call binds them. Distinct endpoints,
/// argument positions, candidates and configuration values all count.
fn bindings() {
    use bench_arithmetic::{floored, left, named, remainder};
    use bench_reals::{add_rr, shifted, sub_rr};

    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 1)]);
    let y = wiring.replay(vec![(0, 1)]);
    let first = left(&mut wiring, x, 12).node();
    assert!(first == named(&mut wiring, x).node());
    assert!(first != left(&mut wiring, y, 12).node());
    assert!(first != left(&mut wiring, x, 11).node());
    assert!(first != floored(&mut wiring, x, 12).node());
    assert!(first != remainder(&mut wiring, x).node());

    let a = wiring.replay(vec![(0, 1.0)]);
    let b = wiring.replay(vec![(0, 1.0)]);
    assert!(sub_rr(&mut wiring, a, b).node() != sub_rr(&mut wiring, b, a).node());
    assert!(sub_rr(&mut wiring, a, b).node() != add_rr(&mut wiring, a, b).node());
    assert!(shifted(&mut wiring, a, 0.0).node() != shifted(&mut wiring, a, -0.0).node());
    let other_nan = f64::from_bits(f64::NAN.to_bits() | 1);
    assert!(shifted(&mut wiring, a, f64::NAN).node() == shifted(&mut wiring, a, other_nan).node());
}

fn main() {
    bindings();
    shared();
    construction();
    reals();
}
