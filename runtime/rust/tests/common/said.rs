//! What nodes say to a test, and which of their steps it told to fail. A test
//! and the instances it runs are on one thread, and so is what they share.

use std::cell::RefCell;

use hgl_engine::{Fault, Place};

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static FAILS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static PANICS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// What the nodes said since the last call.
pub fn log() -> Vec<String> {
    LOG.take()
}

/// From now on these steps fail, each named as in the log: `run 2`.
pub fn fail(steps: &[&'static str]) {
    FAILS.set(steps.to_vec());
}

/// The code of a step that was told to fail. The line is the node's number.
pub const TOLD: &str = "test.told_to_fail";

/// From now on these steps panic.
pub fn panic_in(steps: &[&'static str]) {
    PANICS.set(steps.to_vec());
}

/// Says that a node takes a step, and fails or panics if it was told to.
/// `more` is not a part of the step's name.
pub fn say(step: &str, id: i64, more: &str) -> Result<(), Fault> {
    let step = format!("{step} {id}");
    let failed = FAILS.with_borrow(|fails| fails.contains(&&*step));
    LOG.with_borrow_mut(|log| log.push(format!("{step}{more}")));
    let panics = PANICS.with_borrow(|panics| panics.contains(&&*step));
    assert!(!panics, "told to panic in {step}");
    let at = Place {
        file: "nodes.hgl",
        line: id as u32,
    };
    if failed {
        Err(Fault::new(TOLD, at))
    } else {
        Ok(())
    }
}
