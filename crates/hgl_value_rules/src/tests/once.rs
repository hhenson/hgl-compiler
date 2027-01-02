//! Calls that are made once, though their statements are wired again (`once`).

use std::cell::Cell;

use crate::once::{Selection, apart, around, once};

/// Wires the branch at `index` of `selection`: its own statements, and then a copy of what
/// follows.
fn branch<T>(
    selection: &Selection,
    index: usize,
    own: impl FnOnce() -> T,
    tail: impl FnOnce() -> T,
) -> (T, T) {
    let _around = around();
    selection.branch(index);
    let own = own();
    selection.follows();
    (own, tail())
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

/// FN-3, CTRL-5: a later copy of what follows gets what the first got. Each branch makes
/// its own calls, and outside a selection each call is made.
#[test]
fn a_later_copy_takes_what_the_first_got() {
    let call = counter();
    assert_eq!(call(), 1);
    let selection = Selection::new();
    assert_eq!(branch(&selection, 0, &call, &call), (2, 3));
    assert_eq!(branch(&selection, 1, &call, &call), (4, 3));
    assert_eq!(call(), 5);
}

/// FN-3, CTRL-5: where each branch was wired up to its tail first, the calls are in the
/// order written, and wiring it whole makes none of them again.
#[test]
fn a_rehearsal_comes_before_what_follows() {
    let call = counter();
    let selection = Selection::new();
    for index in 0..2 {
        let _around = around();
        selection.branch(index);
        assert_eq!(call(), 1 + i64::try_from(index).unwrap());
    }
    assert_eq!(branch(&selection, 0, &call, &call), (1, 3));
    assert_eq!(branch(&selection, 1, &call, &call), (2, 3));
}

/// FN-3, CTRL-5: a selection in statements that are wired again finds its own calls.
#[test]
fn a_selection_that_is_wired_again_makes_no_call() {
    let call = counter();
    let outer = Selection::new();
    let before = Cell::new(false);
    let wire = || {
        let first = call();
        let inner = Selection::new();
        assert_eq!(inner.wired_before(), before.get());
        let (own, tail) = branch(&inner, 0, &call, &call);
        let other = branch(&inner, 1, &call, &call);
        vec![first, own, tail, other.0, other.1, call()]
    };
    let none = Vec::new;
    assert_eq!(branch(&outer, 0, none, wire).1, [1, 2, 3, 4, 3, 5]);
    before.set(true);
    assert_eq!(branch(&outer, 1, none, wire).1, [1, 2, 3, 4, 3, 5]);
}

/// FN-3, CTRL-5: what follows an outer selection can begin inside what follows an inner
/// one, which reaches it from several branches.
#[test]
fn an_outer_tail_begins_inside_an_inner_one() {
    let call = counter();
    let outer = Selection::new();
    {
        let _around = around();
        outer.branch(0);
        let inner = Selection::new();
        for index in 0..2 {
            let tail = || {
                let own = call();
                outer.follows();
                own * 10 + call()
            };
            assert_eq!(branch(&inner, index, || 0, tail), (0, 12));
        }
    }
    assert_eq!(branch(&outer, 1, || 0, &call), (0, 2));
    assert_eq!(call(), 3);
}

/// UNIT-13: what is worked out at the first read alone is no call of the statement.
#[test]
fn a_call_apart_is_not_kept() {
    let call = counter();
    let selection = Selection::new();
    let first = || {
        assert_eq!(apart(&call), 1);
        call()
    };
    assert_eq!(branch(&selection, 0, || 0, first), (0, 2));
    assert_eq!(branch(&selection, 1, || 0, &call), (0, 2));
}

/// FN-3, CTRL-5, #5959: a call that makes another is one call. A later copy takes its value,
/// of its own type, and not that of the inner one.
#[test]
fn a_call_within_a_call_is_part_of_it() {
    let call = counter();
    let text = || once(|| format!("text {}", call()));
    let selection = Selection::new();
    let tail = || (text(), call());
    let first = ("text 1".to_owned(), 2);
    let none = || (String::new(), 0);
    assert_eq!(branch(&selection, 0, none, tail).1, first);
    assert_eq!(branch(&selection, 1, none, tail).1, first);

    // Of one type too, where the wrong value would not show by itself.
    let sum = || once(|| call() * 10);
    let selection = Selection::new();
    assert_eq!(branch(&selection, 0, || 0, sum), (0, 30));
    assert_eq!(branch(&selection, 1, || 0, sum), (0, 30));
}
