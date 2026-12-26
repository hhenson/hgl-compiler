//! For tests only: allocation counts and peak requested bytes.
//!
//! A test program that uses this crate gets its allocator, which counts for
//! each thread by itself. So tests that run side by side do not disturb each
//! other. It is a dev-dependency and never part of a program. The engine names
//! no other crate, also not for its tests, so `benches/table.rs` there takes in
//! this file as a module.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// The requests of this thread, new and grown.
    static ASKED: Cell<u64> = const { Cell::new(0) };
    // A thread can free storage allocated elsewhere, so net change is signed.
    static LIVE: Cell<i64> = const { Cell::new(0) };
    static PEAK: Cell<i64> = const { Cell::new(0) };
}

/// The system's allocator, with a count of the requests.
struct Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

/// Counts one request. A thread that is ending has no count any more.
fn count(bytes: usize) {
    let _ = ASKED.try_with(|asked| asked.set(asked.get().wrapping_add(1)));
    let _ = LIVE.try_with(|live| {
        let next = live.get().saturating_add(bytes as i64);
        live.set(next);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(next)));
    });
}

fn release(bytes: usize) {
    let _ = LIVE.try_with(|live| live.set(live.get().saturating_sub(bytes as i64)));
}

// SAFETY: each method hands its arguments on to `System` unchanged and gives
// back what that gives. Counting does not allocate: the cells start at constant
// values and need no destructor.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: the caller keeps the contract, which is that of `System`.
        let result = unsafe { System.alloc(layout) };
        if result.is_null() {
            release(layout.size());
        }
        result
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: as above.
        let result = unsafe { System.alloc_zeroed(layout) };
        if result.is_null() {
            release(layout.size());
        }
        result
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Conservatively charge both buffers while growing.
        count(size);
        // SAFETY: as above.
        let result = unsafe { System.realloc(at, layout, size) };
        release(if result.is_null() {
            size
        } else {
            layout.size()
        });
        result
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(at, layout) }
        release(layout.size());
    }
}

/// Runs `work` and gives its result, with how often it asked for memory on
/// this thread. Growing something counts as asking; giving back does not.
pub fn allocations<T>(work: impl FnOnce() -> T) -> (T, u64) {
    let (result, asked, _) = measure(work);
    (result, asked)
}

/// Return the result, request count and peak additional requested heap bytes.
/// Use a self-contained workload on one thread. Frees of earlier allocations
/// reduce the balance. Reallocation charges both sizes during the call.
/// Allocator bookkeeping and stack space are outside this measurement.
pub fn measure<T>(work: impl FnOnce() -> T) -> (T, u64, usize) {
    let before = ASKED.get();
    let base = LIVE.get();
    // Restore an enclosing measurement even if the caller catches a panic.
    struct Outer(i64);
    impl Drop for Outer {
        fn drop(&mut self) {
            PEAK.set(self.0.max(PEAK.get()));
        }
    }
    let _outer = Outer(PEAK.replace(base));
    let result = work();
    let peak = PEAK.get();
    (
        result,
        ASKED.get().wrapping_sub(before),
        peak.saturating_sub(base) as usize,
    )
}
