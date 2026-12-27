//! What counts as asking for memory, and whose asking it is.

use std::sync::atomic::{AtomicU8, Ordering};

use hgl_alloc_count::allocations;

#[test]
fn what_asks_for_memory_is_counted() {
    let (mut v, asked) = allocations(|| Vec::<u8>::with_capacity(4));
    assert_eq!(asked, 1);
    assert_eq!(allocations(|| v.extend([1, 2, 3, 4])).1, 0);
    assert_eq!(allocations(|| v.push(5)).1, 1);
    assert_eq!(allocations(|| drop(v)).1, 0);
}

/// The other thread asks while this one counts: a count of the whole program
/// would have it.
#[test]
fn another_thread_is_not_counted() {
    // Not a `Barrier`: on macOS it asks for memory itself when first used.
    let step = AtomicU8::new(0);
    let wait_for = |wanted| {
        while step.load(Ordering::Acquire) < wanted {
            std::thread::yield_now();
        }
    };
    std::thread::scope(|threads| {
        let other = threads.spawn(|| {
            wait_for(1);
            let asked = allocations(|| vec![0_u8; 64]).1;
            step.store(2, Ordering::Release);
            asked
        });
        let ((), asked) = allocations(|| {
            step.store(1, Ordering::Release);
            wait_for(2);
        });
        assert_eq!((asked, other.join().expect("the thread ends")), (0, 1));
    });
}

// #3546. The high point is inside the nested call, before either free.
#[test]
fn peak_includes_temporary_allocations() {
    use hgl_alloc_count::measure;
    use std::hint::black_box;

    let (inside, _, peak) = measure(|| {
        let outer = black_box(vec![1u8; 123]);
        let (_, _, inner) = measure(|| drop(black_box(vec![2u8; 456])));
        drop(outer);
        drop(black_box(vec![3u8; 500]));
        inner
    });
    assert_eq!((inside, peak), (456, 579));
}
