//! Calls that the wiring of a graph makes once, though it wires the statement that
//! makes them more than once (FN-3).
//!
//! Each branch of an `if` or a `switch` that goes on after an early `return` is wired
//! with its own copy of what follows, its tail (CTRL-5). In the source that stands once.
//! And where the order can show, the engine first wires each branch up to its tail, and
//! then all of them again, whole. The same statements make the same calls in the same
//! order each time. So the first time keeps what each call gave, and a later time takes
//! that:
//!
//! ```text
//! let selection = Selection::new();
//! { let _around = around(); selection.branch(0); ..; selection.follows(); .. }
//! { let _around = around(); selection.branch(1); ..; selection.follows(); .. }
//! ```
//!
//! A branch has a log of its own, and all the tails have one. A log also keeps those of
//! the selections that stand in its statements, for the next time that these are wired.
//!
//! [`once`] is for a call that shows, or that may give another value the next time:
//! [`write`](crate::output::write), the wall clock, and the engine's store. The engine
//! says what is being wired. Outside any selection, and so in each cycle of a run, `once`
//! only makes the call.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

/// What the statements of one branch or one tail did when they were first wired.
#[derive(Default)]
struct Log {
    /// What each call gave, in the order made.
    calls: RefCell<Vec<Box<dyn Any>>>,
    /// The selections among the statements, in their order.
    selections: RefCell<Vec<Rc<Logs>>>,
}

/// The logs of one selection.
#[derive(Default)]
struct Logs {
    /// Those of its branches, in the order wired.
    own: RefCell<Vec<Rc<Log>>>,
    tail: Rc<Log>,
}

/// The statements being wired: their log, and how far in it they are.
struct Reading {
    log: Rc<Log>,
    call: usize,
    selection: usize,
}

impl Reading {
    fn new(log: Rc<Log>) -> Self {
        Reading {
            log,
            call: 0,
            selection: 0,
        }
    }

    /// What the next call gave before. `None` where this is the first time.
    fn given<T: Clone + 'static>(&mut self) -> Option<T> {
        let calls = self.log.calls.borrow();
        let given = calls.get(self.call)?.downcast_ref::<T>();
        self.call += 1;
        Some(
            given
                .expect("the same statements make the same calls")
                .clone(),
        )
    }

    /// Keeps what the next call gave.
    fn keep<T: 'static>(&mut self, given: T) {
        self.log.calls.borrow_mut().push(Box::new(given));
        self.call += 1;
    }

    /// The logs of the next selection, and whether it was wired before.
    fn selection(&mut self) -> (Rc<Logs>, bool) {
        let mut selections = self.log.selections.borrow_mut();
        let before = self.selection < selections.len();
        if !before {
            selections.push(Rc::default());
        }
        let logs = selections[self.selection].clone();
        self.selection += 1;
        (logs, before)
    }
}

thread_local! {
    /// The branch or the tail that is being wired, the innermost one. A graph is wired on
    /// one thread, from its start to its end.
    static HERE: RefCell<Option<Reading>> = const { RefCell::new(None) };
}

/// An `if` or a `switch` that is being wired. Its clones are the same selection.
#[derive(Clone)]
pub struct Selection {
    logs: Rc<Logs>,
    before: bool,
}

impl Selection {
    /// The next selection of what is being wired.
    #[must_use]
    pub fn new() -> Self {
        let (logs, before) =
            HERE.with_borrow_mut(|here| here.as_mut().map(Reading::selection).unwrap_or_default());
        Selection { logs, before }
    }

    /// Whether the statements that it stands in were wired before. Its branches then have
    /// their logs, and the order in which they are wired again shows nowhere.
    #[must_use]
    pub fn wired_before(&self) -> bool {
        self.before
    }

    /// Begins the own statements of the branch at `index`, where the one before it has
    /// begun already. They last until [`follows`](Self::follows), or until the [`Around`]
    /// that was taken before them is dropped.
    pub fn branch(&self, index: usize) {
        let mut own = self.logs.own.borrow_mut();
        if index == own.len() {
            own.push(Rc::default());
        }
        HERE.set(Some(Reading::new(own[index].clone())));
    }

    /// Begins a copy of the tail. It lasts as long.
    pub fn follows(&self) {
        HERE.set(Some(Reading::new(self.logs.tail.clone())));
    }
}

impl Default for Selection {
    fn default() -> Self {
        Self::new()
    }
}

/// What was being wired when [`around`] was called. It is again when this is dropped, by a
/// panic too.
#[must_use]
pub struct Around(Option<Reading>);

/// Puts what is being wired aside.
pub fn around() -> Around {
    Around(HERE.take())
}

impl Drop for Around {
    fn drop(&mut self) {
        HERE.set(self.0.take());
    }
}

/// What `make` gives. It is called only the first time that the statement is wired. So the
/// calls that `make` itself makes are none of the statement: they stand [`apart`], and a
/// `once` among them takes no place in the log.
pub fn once<T: Clone + 'static>(make: impl FnOnce() -> T) -> T {
    if HERE.with_borrow(Option::is_none) {
        return make();
    }
    if let Some(given) = HERE.with_borrow_mut(|here| here.as_mut()?.given()) {
        return given;
    }
    let given = apart(make);
    HERE.with_borrow_mut(|here| {
        if let Some(reading) = here {
            reading.keep(given.clone());
        }
    });
    given
}

/// What `make` gives, whose calls are none of what is being wired. A module constant is
/// worked out at its first read alone (UNIT-13), so the next time does not make them.
pub fn apart<T>(make: impl FnOnce() -> T) -> T {
    let _around = around();
    make()
}
