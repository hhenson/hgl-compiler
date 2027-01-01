//! Calls that the copies of what follows a selection make once (`once`).

use std::cell::Cell;

use crate::once::{Tail, apart, around, once};

/// Wires the next copy of `tail`.
fn copy<T>(tail: &Tail, wire: impl FnOnce() -> T) -> T {
    let _around = around();
    tail.begin();
    wire()
}

/// Each call gives the next number.
fn counter() -> impl Fn() -> i64 {
    let made = Cell::new(0);
    move || {
        once(|| {
            made.set(made.get() + 1);
            made.get()
        })
    }
}

/// FN-3, CTRL-5: a later copy gets what the first got, call for call. Outside the copies
/// each call is made.
#[test]
fn a_later_copy_takes_what_the_first_got() {
    let call = counter();
    assert_eq!(call(), 1);
    let tail = Tail::new();
    for _ in 0..3 {
        assert_eq!(copy(&tail, || (call(), call())), (2, 3));
    }
    assert_eq!(call(), 4);
    assert_eq!(copy(&Tail::new(), &call), 5);
}

/// FN-3, CTRL-5: a selection in what follows another one is wired anew in each copy.
#[test]
fn a_selection_in_a_copy_makes_its_calls_once() {
    let call = counter();
    let outer = Tail::new();
    let wire = || {
        let before = call();
        let inner = Tail::new();
        let own = call();
        let first = copy(&inner, &call);
        // The work of its second branch stands between the two copies.
        let other = call();
        let second = copy(&inner, &call);
        (before, own, first, other, second, call())
    };
    for _ in 0..2 {
        assert_eq!(copy(&outer, wire), (1, 2, 3, 4, 3, 5));
    }
}

/// FN-3, CTRL-5: what follows an outer selection can begin inside what follows an inner
/// one, which reaches it from several branches.
#[test]
fn an_outer_tail_begins_inside_an_inner_one() {
    let call = counter();
    let outer = Tail::new();
    {
        let _around = around();
        let inner = Tail::new();
        for _ in 0..2 {
            copy(&inner, || {
                assert_eq!(call(), 1);
                outer.begin();
                assert_eq!(call(), 2);
            });
        }
    }
    assert_eq!(copy(&outer, &call), 2);
    assert_eq!(call(), 3);
}

/// UNIT-13: what is worked out at the first read alone is no call of the copy.
#[test]
fn a_call_apart_is_not_kept() {
    let call = counter();
    let tail = Tail::new();
    assert_eq!(copy(&tail, || (apart(&call), call())), (1, 2));
    assert_eq!(copy(&tail, &call), 2);
}
