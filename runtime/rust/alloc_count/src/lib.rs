//! For tests only: how often a piece of code asks for memory.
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
}

/// The system's allocator, with a count of the requests.
struct Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

/// Counts one request. A thread that is ending has no count any more.
fn count() {
    let _ = ASKED.try_with(|asked| asked.set(asked.get() + 1));
}

// SAFETY: each method hands its arguments on to `System` unchanged and gives
// back what that gives. Counting does not allocate: `ASKED` is a constant at
// first and needs no destructor.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller keeps the contract, which is that of `System`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        // SAFETY: as above.
        unsafe { System.realloc(at, layout, size) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(at, layout) }
    }
}

/// Runs `work` and gives its result, with how often it asked for memory on
/// this thread. Growing something counts as asking; giving back does not.
pub fn allocations<T>(work: impl FnOnce() -> T) -> (T, u64) {
    let before = ASKED.get();
    let result = work();
    (result, ASKED.get() - before)
}
