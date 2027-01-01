//! A thread with a stack of a given size, for the tests of lowering and of the targets. It is
//! no part of lowering itself: only tests and the feature `test_hooks` have it.

/// What `work` gives on a thread with a stack of `size` bytes, such as the one that `hgl`
/// analyses and lowers on (`hgl_analyser::stack_size`). It is for a test of deep source: a
/// test's own thread has 2 MiB, which an unoptimised build can use up well within the
/// default limits (#4500).
///
/// # Panics
///
/// As `work` does, and where no thread starts.
pub fn on_stack<T: Send>(size: usize, work: impl FnOnce() -> T + Send) -> T {
    // `thread::scope` lets the thread borrow what `work` reads.
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .stack_size(size)
            .spawn_scoped(scope, work)
            .expect("a thread starts");
        // A failed assertion carries on here, as if there had been no thread.
        worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}
