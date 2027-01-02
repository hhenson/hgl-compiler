//! Allocation checks for the engine's rolling window storage, and for making
//! a graph.

use counting::allocations;
use hgl_engine::{Settings, StackStart, Wiring, types::Str, window::Window};

// Use the engine's existing test allocator, as in benches/table.rs.
#[path = "../alloc_count/src/lib.rs"]
mod counting;

/// TYPE-11, END-9. Once filled, both rings turn over without allocating,
/// including on a simultaneous exit and arrival at a block boundary.
#[test]
fn no_requests_after_filling() {
    let name = Str::from("a name longer than the inline representation");
    let sizes: &[usize] = if cfg!(miri) {
        &[2, 3, 63, 64, 65]
    } else {
        &[2, 3, 63, 64, 65, 127, 128, 129, 256]
    };
    for &size in sizes {
        for mut w in [
            Window::by_count(size, 1),
            Window::by_time(size as i64 - 1, 0),
        ] {
            let n = size as i64;
            for time in 1..=n {
                w.advance(time, Some(name.clone()));
            }
            let (_, calls) = allocations(|| {
                for time in n + 1..=4 * n {
                    w.advance(time, Some(name.clone()));
                    assert_eq!(w.len(), size);
                    assert!(w.left(time).eq([&name]));
                    assert!(w.arrived(time) == Some(&name));
                    assert!(w.values().all(|v| v == &name));
                }
            });
            assert_eq!(calls, 0, "size {size}");
        }
    }
}

/// END-9. Bounded growth and no allocation to report a whole queue of
/// exits. The next fill must reuse every block, including its list link.
#[test]
fn growth_is_bounded_and_the_peak_is_reusable() {
    let (mut w, calls) = allocations(|| Window::by_time(10_000, 0));
    assert_eq!(calls, 0);
    let n = if cfg!(miri) { 130 } else { 8192 };
    for t in 1..=n {
        let (_, calls) = allocations(|| w.advance(t, Some(t)));
        assert!(calls <= 2, "at {t}, {calls} requests");
    }
    let (_, calls) = allocations(|| {
        w.advance(20_000, Some(0));
        assert!(w.left(20_000).copied().eq(1..=n));
        for t in 1..n {
            w.advance(20_000 + t, Some(t));
        }
        assert!(w.values().copied().eq(0..n));
        w.advance(40_000, None);
        assert!(w.left(40_000).copied().eq(0..n));
        assert!(w.is_empty());
    });
    assert_eq!(calls, 0);
}

/// FN-3. A graph with the host's mark makes one depth counter, as one without.
#[test]
fn a_marked_graph_asks_for_no_more_than_another() {
    let start = StackStart::here();
    let (_plain, plain) = allocations(|| Wiring::with(Settings::default()));
    let (_marked, marked) = allocations(|| Wiring::on_stack(Settings::default(), start));
    assert_eq!(marked, plain);
}
