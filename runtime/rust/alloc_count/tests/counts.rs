//! What counts as asking for memory, and whose asking it is.

use std::sync::Barrier;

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
    let (begin, end) = (Barrier::new(2), Barrier::new(2));
    std::thread::scope(|threads| {
        let other = threads.spawn(|| {
            begin.wait();
            let asked = allocations(|| vec![0_u8; 64]).1;
            end.wait();
            asked
        });
        let ((), asked) = allocations(|| {
            begin.wait();
            end.wait();
        });
        assert_eq!((asked, other.join().expect("the thread ends")), (0, 1));
    });
}
