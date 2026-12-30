//! Which inputs of a node are active now: `activate`, `passivate` and `is_active`
//! (TIME-3, TIME-9).
//!
//! The activity is the reader's, and lies in its struct. An input that a node may
//! switch stays in the list of the output's readers, whether it is active or not.
//! So a tick makes the node due, and its record asks here before the body whether
//! anything woke it. If not, the body does not run.

use crate::piece::{Inputs, Piece};
use crate::stored::registered;

/// The inputs of a node that are active, for one that switches them as it runs. The
/// node keeps it in its own struct, and gives it to the engine in
/// [`Piece::activity`](crate::Piece::activity). It allocates nothing.
///
/// An input is named by its position in [`Piece::In`](crate::Piece::In), from 0. A
/// list of connections is one input. For a `ref` parameter the activity says whether
/// another reference wakes the node: what is named never does (TIME-10).
///
/// At each start an input is active, but for those in
/// [`Piece::PASSIVE`](crate::Piece::PASSIVE). In `stop` none is (TIME-5).
#[derive(Debug, Default)]
pub struct Activity {
    /// A bit for each input, the first lowest. A node has 12 at most.
    active: u16,
    /// Those that the node says it switches.
    switched: u16,
    /// Whether an active input woke the evaluation.
    input_woke: bool,
}

registered! {
    [] Activity { Self { active, switched, input_woke } }
}

impl Activity {
    /// The engine says at the start of the node which inputs are active.
    pub fn new() -> Self {
        Activity::default()
    }

    /// `activate(x)`: a tick or a loss of `x` wakes the node from now on. What `x` did
    /// before is not told again.
    ///
    /// The node says in [`Piece::SWITCHED`](crate::Piece::SWITCHED) that it switches
    /// this input, or this panics.
    pub fn activate(&mut self, input: u32) {
        self.active |= self.switched(input);
    }

    /// `passivate(x)`: `x` wakes the node no more. Its ticks can still be seen where
    /// something else does. It panics where [`activate`](Self::activate) does.
    pub fn passivate(&mut self, input: u32) {
        self.active &= !self.switched(input);
    }

    /// `is_active(x)`, as the calls so far left it.
    pub fn is_active(&self, input: u32) -> bool {
        self.active & bit(input) != 0
    }

    /// Whether an active input woke this evaluation, by a tick or by a loss.
    /// This counts only the current walk, even when an earlier walk at the
    /// same time left an input modified. The body cannot change this answer.
    ///
    /// The handlers of the inputs run only then (TIME-3), and an alarm that is due is
    /// `scheduled()` only where this is false (TIME-11).
    pub fn input_woke(&self) -> bool {
        self.input_woke
    }

    /// The bit of an input that the node may switch.
    fn switched(&self, input: u32) -> u16 {
        let bit = bit(input);
        assert!(
            self.switched & bit != 0,
            "a node that switches an input says so in `Piece::SWITCHED`"
        );
        bit
    }

    /// As the node is made: what is passive by declaration, and what it switches.
    pub(crate) fn starts<P: Piece>(activity: Option<&mut Self>) {
        // END-5, TIME-5, TIME-9: only declared positions can be active or switched.
        let active = initial::<P>();
        let switched = bits::<P>(P::SWITCHED);
        if let Some(activity) = activity {
            *activity = Activity {
                active,
                switched,
                input_woke: false,
            };
        } else {
            assert_eq!(
                switched, 0,
                "a node with a `Piece::SWITCHED` gives its `Piece::activity`"
            );
        }
    }

    /// Which inputs are active, as a bit for each.
    pub(crate) fn active(&self) -> u16 {
        self.active
    }

    /// Before the body: whether an active input has news.
    pub(crate) fn before(&mut self, input_woke: bool) {
        self.input_woke = input_woke;
    }

    /// Before `stop`.
    pub(crate) fn stops(&mut self) {
        (self.active, self.input_woke) = (0, false);
    }
}

/// The bit of an input, or none for a position that no node has.
fn bit(input: u32) -> u16 {
    1_u16.checked_shl(input).unwrap_or(0)
}

/// The declared inputs that start active.
pub(crate) fn initial<P: Piece>() -> u16 {
    P::In::MASK & !bits::<P>(P::PASSIVE)
}

/// Check the full declaration before narrowing to the engine's mask.
fn bits<P: Piece>(inputs: u64) -> u16 {
    assert_eq!(
        inputs & !u64::from(P::In::MASK),
        0,
        "activity outside the node's inputs"
    );
    inputs as u16
}
