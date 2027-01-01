//! Calls that the wiring of a graph makes once, though it wires the statement that
//! makes them more than once (FN-3).
//!
//! Each branch of an `if` or a `switch` that goes on after an early `return` is wired
//! with its own copy of what follows (CTRL-5). In the source that stands once. The
//! copies give their calls the same values, so they make the same calls in the same
//! order. The first copy makes each and keeps what it gave. A later copy takes that:
//!
//! ```text
//! let tail = Tail::new();                       where the selection is wired
//! { let _around = around(); tail.begin(); .. }  once(write) writes, and is kept
//! { let _around = around(); tail.begin(); .. }  once(write) takes what was kept
//! ```
//!
//! [`once`] is for a call that shows, or that may give another value the next time:
//! [`write`](crate::output::write), the wall clock, and the engine's store. The engine
//! begins and ends the copies. Outside one, and so in each cycle of a run, `once` only
//! makes the call.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the calls of the copies gave, in the order made.
type Kept = Rc<RefCell<Vec<Box<dyn Any>>>>;

/// One copy as it is wired. Its clones are the same copy.
#[derive(Clone)]
struct Reading {
    kept: Kept,
    /// The place in `kept` of the next call.
    next: Rc<Cell<usize>>,
}

impl Reading {
    /// What its next call gave an earlier copy. `None` where this is the first.
    fn given<T: Clone + 'static>(&self) -> Option<T> {
        let kept = self.kept.borrow();
        let given = kept.get(self.next.get())?;
        self.next.set(self.next.get() + 1);
        let given = given.downcast_ref::<T>();
        Some(given.expect("each copy makes the same calls").clone())
    }

    /// Keeps what its next call gave, for the later copies.
    fn keep<T: 'static>(&self, given: T) {
        self.kept.borrow_mut().push(Box::new(given));
        self.next.set(self.next.get() + 1);
    }
}

thread_local! {
    /// The copies that are being wired, the innermost last. A graph is wired on one
    /// thread, from its start to its end.
    static COPIES: RefCell<Vec<Reading>> = const { RefCell::new(Vec::new()) };
}

/// What follows one selection, whose copies share their calls.
#[derive(Clone)]
pub struct Tail {
    kept: Kept,
    /// The copies that the selection itself stands in.
    around: Vec<Reading>,
}

impl Tail {
    /// For a selection that is wired here.
    #[must_use]
    pub fn new() -> Self {
        Tail {
            kept: Rc::default(),
            around: COPIES.with_borrow(Clone::clone),
        }
    }

    /// Begins the next copy. It lasts until the [`Around`] that was taken before it is
    /// dropped, or until what follows a selection further out begins.
    pub fn begin(&self) {
        let mut copies = self.around.clone();
        copies.push(Reading {
            kept: self.kept.clone(),
            next: Rc::default(),
        });
        COPIES.set(copies);
    }
}

impl Default for Tail {
    fn default() -> Self {
        Self::new()
    }
}

/// The copies that were being wired when [`around`] was called. They are again when this
/// is dropped, by a panic too.
#[must_use]
pub struct Around(Vec<Reading>);

/// Remembers which copies are being wired.
pub fn around() -> Around {
    Around(COPIES.with_borrow(Clone::clone))
}

impl Drop for Around {
    fn drop(&mut self) {
        COPIES.set(std::mem::take(&mut self.0));
    }
}

/// What `make` gives. In a copy of what follows a selection it is called by the first
/// copy alone.
#[inline]
pub fn once<T: Clone + 'static>(make: impl FnOnce() -> T) -> T {
    if COPIES.with_borrow(Vec::is_empty) {
        return make();
    }
    shared(make)
}

/// [`once`] in a copy. A selection can stand in a copy of what follows another one. A
/// later copy of that wires the inner selection anew, and finds its calls further out.
fn shared<T: Clone + 'static>(make: impl FnOnce() -> T) -> T {
    let copies = COPIES.with_borrow(Clone::clone);
    let mut first = Vec::new();
    let mut given = None;
    for copy in copies.iter().rev() {
        given = copy.given::<T>();
        if given.is_some() {
            break;
        }
        first.push(copy);
    }
    let given = given.unwrap_or_else(make);
    for copy in first {
        copy.keep(given.clone());
    }
    given
}

/// What `make` gives, whose calls are none of the copy being wired. A module constant is
/// worked out at its first read alone (UNIT-13), so the next copy does not make them.
pub fn apart<T>(make: impl FnOnce() -> T) -> T {
    let _around = around();
    COPIES.set(Vec::new());
    make()
}
