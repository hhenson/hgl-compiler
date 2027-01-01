//! What the readers of a captured composite hear (ERR-7, TYPE-5). The engine's tests run
//! these, and so does `crates/hgl_build_tool/tests/baseline/captures.rs`.

use hgl_engine::{CapturedError, Cx, Fault, In, NodeDesc, Out, Piece, Wiring, stored};

use super::branch_parts::tell;
use super::members::{Div, desc, drive, said, say};

const CAP: &NodeDesc = &desc("capture", 1);

node! {
    /// Tells of each run that an error woke.
    TellsError, 6, {}, (error: CapturedError) -> (),
    |_own, _out, _cx| {
        say(format!("error {}", error.modified()));
    }
    const SINK: bool = true;
}

/// Runs `w` and gives what its nodes told.
fn told(w: Wiring) -> Vec<String> {
    said();
    drive::<i64>(w, |_| {}, |_, _| {}).unwrap();
    said()
}

/// What the readers of a captured list of `N` tell: one for each part, and one for the
/// error if it is `read`.
fn told_of_list<const N: usize>(read: bool) -> Vec<String> {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 2), (1, 0), (2, 3)]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        [p.node::<Div>((), (x,)); N]
    });
    for (number, part) in c.value.into_iter().enumerate() {
        tell(&mut w, number as i64, part);
    }
    if read {
        w.node::<TellsError>((), (c.error,));
    }
    w.result(x);
    told(w)
}

/// Each part of `.value` ticks, however many there are, and a value wakes no reader of the
/// error. The readers of an output with parts are grouped: a range of that list lost every
/// tick of one or two parts, was out of bounds for three and told of the first alone for
/// four (#5375).
pub fn every_part_ticks() {
    fn check<const N: usize>() {
        for read in [false, true] {
            let mut expected = Vec::new();
            for (x, value) in [(2, Some(6)), (0, None), (3, Some(4))] {
                expected.push(format!("div {x}"));
                match value {
                    Some(value) => expected.extend((0..N).map(|part| format!("{part} {value}"))),
                    None if read => expected.push("error true".to_owned()),
                    None => {}
                }
            }
            assert_eq!(told_of_list::<N>(read), expected, "{N} parts, {read}");
        }
    }
    check::<1>();
    check::<2>();
    check::<3>();
    check::<4>();
    check::<5>();
}

/// Two inputs captured as the two parts of a list, each with a reader. At first both tick,
/// then the second alone, then the first alone.
pub fn passed_on(w: &mut Wiring) {
    let x = w.replay(vec![(0, 1), (2, 2)]);
    let y = w.replay(vec![(0, 7), (1, 8)]);
    let c = w.capture(CAP, |p| [p.outer(x), p.outer(y)]);
    let [first, second] = c.value;
    tell(w, 0, first);
    tell(w, 1, second);
    w.result(x);
}

/// A tick of one part wakes its reader alone.
pub fn a_part_ticks_alone() {
    let mut w = Wiring::new();
    passed_on(&mut w);
    assert_eq!(told(w), ["0 1", "1 7", "1 8", "0 2"]);
}

/// A part that ticks as the other one fails is told with the error.
pub fn a_part_ticks_beside_a_failure() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3), (1, 4)]);
    let y = w.replay(vec![(0, 0), (1, 2)]);
    let c = w.capture(CAP, |p| {
        let y = p.outer(y);
        [p.outer(x), p.node::<Div>((), (y,))]
    });
    let [first, second] = c.value;
    tell(&mut w, 0, first);
    tell(&mut w, 1, second);
    w.node::<TellsError>((), (c.error,));
    w.result(x);
    assert_eq!(
        told(w),
        ["div 0", "0 3", "error true", "div 2", "0 4", "1 6"]
    );
}

/// One captured composite feeds another. The mark of a grouped list is no node (#5375).
pub fn one_feeds_another() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 2), (1, 0), (2, 3)]);
    let inner = w.capture(CAP, |p| {
        let x = p.outer(x);
        [p.node::<Div>((), (x,)); 2]
    });
    let outer = w.capture(CAP, |p| inner.value.map(|part| p.outer(part)));
    let [first, second] = outer.value;
    tell(&mut w, 0, first);
    tell(&mut w, 1, second);
    w.result(x);
    assert_eq!(
        told(w),
        ["div 2", "0 6", "1 6", "div 0", "div 3", "0 4", "1 4"]
    );
}
