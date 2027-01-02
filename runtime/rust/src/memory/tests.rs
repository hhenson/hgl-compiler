//! Tests of the frame and its views, with nodes laid out by hand.
//!
//! S1 to S10 are the programs of `docs/design/hgl-rust/reviews/soundness.md`,
//! each undefined behaviour in the first prototype. Those that no longer
//! compile are in `src/refused.rs`. Run these under Miri too: a run that
//! passes here may still be undefined.
//!
//! The tests are safe code and use nothing private, as the engine's other
//! modules will. Only `values` needs `unsafe`, for the `Stored` of its values,
//! which `stored!` cannot write within the engine itself, and to read a value as
//! a whole.

#![deny(unsafe_code)]

use std::convert::Infallible;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::{
    Called, Frame, In, Layout, Link, Lower, Node, Off, Out, Records, Room, Slab, Stamped, Start,
    Stored, Time,
};
use crate::common::source_audit::line_of_unsafe;
use crate::config::Settings;
use crate::flow::{Flow, Job};
use crate::hints::Hints;
use crate::outer::{ABSENT, GONE, LEFT, MOST_SPLITS, Splits, Up, tell};
use crate::piece::Cx;
use crate::replay::Cells;
use crate::sched::InstanceId;
use crate::table::endpoint::Dict;
use crate::views::{Evaluation, News};
use values::{Gibibyte, Loud, Sum, Text, Token, Wide, dropped};

/// Values that a test places. Each `Drop` tells the test's thread.
mod values {
    #![allow(unsafe_code)]

    use std::cell::RefCell;

    use super::super::{Lower, OTHER_LAYOUT, Off, Stamped, Stored};

    impl<'c> Lower<'c> {
        /// The whole value at `off`, which the engine never reads. Panics if
        /// `off` is of another layout, or not below the split.
        pub(crate) fn at<T: Stored>(&self, off: Off<T>) -> &'c T {
            assert!(off.layout == self.layout, "{OTHER_LAYOUT}");
            assert!(u64::from(off.at) < self.end, "a read at or above the split");
            // SAFETY: as in `output`, for a whole value.
            unsafe { &*self.bytes.at(off.at).cast::<T>() }
        }
    }

    thread_local! {
        static DROPPED: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    }

    /// The values this thread dropped since the last call, in order.
    pub fn dropped() -> Vec<i64> {
        DROPPED.take()
    }

    #[test]
    fn scratch_freed_read() {
        let ptr = Box::into_raw(Box::new(42_i64));
        // SAFETY: intentionally reading freed memory for Miri scratch verification (#3003).
        unsafe {
            drop(Box::from_raw(ptr));
            let _ = std::hint::black_box(*ptr);
        }
    }

    /// A value whose `drop` is heard, and panics if it is negative.
    pub struct Loud(pub i64);
    impl Drop for Loud {
        fn drop(&mut self) {
            DROPPED.with_borrow_mut(|dropped| dropped.push(self.0));
            assert!(self.0 >= 0, "a drop that panics");
        }
    }
    // SAFETY: a plain number.
    unsafe impl Stored for Loud {}

    /// A value of no size whose `drop` is heard, as 0.
    pub struct Token;
    impl Drop for Token {
        fn drop(&mut self) {
            DROPPED.with_borrow_mut(|dropped| dropped.push(0));
        }
    }
    // SAFETY: it holds nothing.
    unsafe impl Stored for Token {}

    /// A value that owns memory elsewhere.
    pub struct Text(pub String);
    // SAFETY: a `String` changes only through `&mut`.
    unsafe impl Stored for Text {}

    /// A node that keeps a sum, with its output.
    pub struct Sum {
        pub total: f64,
        pub out: Stamped<f64>,
    }
    // SAFETY: both fields are `Stored`.
    unsafe impl Stored for Sum {}

    /// A type of 1 GiB. No value of it is made.
    pub struct Gibibyte(#[expect(dead_code, reason = "only its size counts")] [u8; 1 << 30]);
    // SAFETY: plain bytes.
    unsafe impl Stored for Gibibyte {}

    /// A type that asks for more alignment than a frame has.
    #[repr(align(32))]
    pub struct Wide(#[expect(dead_code, reason = "only its alignment counts")] i64);
    // SAFETY: a plain number.
    unsafe impl Stored for Wide {}
}

/// Starts a frame with `inits`, none of which fails.
fn start(layout: &Arc<Layout>, inits: impl FnOnce(&mut Start)) -> Frame {
    let mut frame = Frame::empty(layout.size());
    let made = frame.make(layout, 1, |start| {
        inits(start);
        Ok::<(), Infallible>(())
    });
    let Ok(()) = made;
    frame
}

/// CTRL-2. A stopped arm releases every owner. A failed replacement
/// drops only what it made and leaves room for a different layout.
#[test]
fn one_region_holds_successive_layouts() {
    let (large, [a, b, c]) = loud();
    let mut frame = Frame::empty(large.size());
    frame
        .make(&large, 1, |start| {
            start.make(a, Loud(1));
            start.make(b, Loud(2));
            start.make(c, Loud(3));
            Ok::<_, ()>(())
        })
        .unwrap();
    frame.clear();
    assert_eq!(dropped(), [3, 2, 1]);
    let failed = frame.make(&large, 2, |start| {
        start.make(a, Loud(4));
        Err(())
    });
    assert!(failed.is_err());
    assert_eq!(dropped(), [4]);
    let mut small = Layout::new(Settings::default());
    let only = small.place();
    frame
        .make(&Arc::new(small), 3, |start| {
            start.make(only, Loud(5));
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(frame.read().started(), 3);
    assert_eq!(frame.read().at(only).0, 5);
    drop(frame);
    assert_eq!(dropped(), [5]);
}

/// A frame of one value.
fn holding<T: Stored>(value: T) -> (Frame, Off<T>) {
    let mut layout = Layout::new(Settings::default());
    let off = layout.place();
    let frame = start(&Arc::new(layout), |start| start.make(off, value));
    (frame, off)
}

/// A layout of `N` loud values.
fn loud<const N: usize>() -> (Arc<Layout>, [Off<Loud>; N]) {
    let mut layout = Layout::new(Settings::default());
    let offs = std::array::from_fn(|_| layout.place());
    (Arc::new(layout), offs)
}

/// The message of the panic that `run` ends in.
fn panic_of<R>(run: impl FnOnce() -> R) -> String {
    let Err(panic) = catch_unwind(AssertUnwindSafe(run)) else {
        panic!("it did not panic")
    };
    match panic.downcast::<String>() {
        Ok(message) => *message,
        Err(panic) => (*panic.downcast::<&str>().expect("a message")).to_owned(),
    }
}

const OTHER_LAYOUT: &str = "an offset of one layout was used on a frame of another";
const NOT_BELOW: &str = "a read at or above the split";
const IN_ORDER: &str = "a start makes each value once, in order";

// --- Offsets ---

#[test]
fn values_of_many_sizes_are_each_read_back() {
    let mut layout = Layout::new(Settings::default());
    let flag = layout.place::<bool>();
    let count = layout.place::<i64>();
    let token = layout.place::<Token>();
    let other = layout.place::<bool>();
    let sum = layout.place::<Sum>();
    let frame = start(&Arc::new(layout), |start| {
        start.make(flag, true);
        start.make(count, -7);
        start.make(token, Token);
        start.make(other, false);
        let out = Stamped::never(0.0);
        start.make(sum, Sum { total: 2.5, out });
    });
    let all = frame.read();
    assert_eq!(
        (*all.at(flag), *all.at(count), *all.at(other)),
        (true, -7, false)
    );
    assert_eq!(all.at(sum).total, 2.5);
    let _: &Token = all.at(token);
    drop(frame);
    assert_eq!(dropped(), [0]);
}

/// S10. The sums of a layout do not wrap: past 4 GiB it fails. The head of the
/// frame leaves no room for the fourth.
#[test]
fn a_layout_past_4_gib_fails() {
    let mut layout = Layout::new(Settings::default());
    for _ in 0..3 {
        layout.place::<Gibibyte>();
    }
    let message = panic_of(|| layout.place::<Gibibyte>());
    assert!(
        message.starts_with("the layout passes 4 GiB with"),
        "{message}"
    );
    // The refused value took no place.
    layout.place::<i64>();
}

#[test]
fn a_type_of_more_alignment_than_a_frame_fails() {
    let message = panic_of(|| Layout::new(Settings::default()).place::<Wide>());
    assert!(
        message.ends_with("needs 32 bytes of alignment, and a frame has 16"),
        "{message}"
    );
}

#[test]
fn an_offset_is_not_stored() {
    assert!(!crate::implements!(Off<i64>: Stored));
}

// --- An offset of another layout ---

/// S3. A child's offset on its parent's frame, at each use.
#[test]
fn an_offset_of_another_layout_panics() {
    let (mut parent, _) = holding(Text("a parent's".to_owned()));
    let (child, of_child) = holding(4.0);
    assert_eq!(*child.read().at(of_child), 4.0);
    assert_eq!(panic_of(|| *parent.read().at(of_child)), OTHER_LAYOUT);
    assert_eq!(panic_of(|| parent.write().split(of_child).1), OTHER_LAYOUT);
}

/// Two graphs of one shape have two layouts all the same.
#[test]
fn an_offset_of_an_equal_layout_panics() {
    let (mut one, _) = holding(1);
    let (_, of_two) = holding(2);
    assert_eq!(panic_of(|| *one.read().at(of_two)), OTHER_LAYOUT);
    assert_eq!(panic_of(|| *one.write().split(of_two).1), OTHER_LAYOUT);
    let mut layout = Layout::new(Settings::default());
    layout.place::<i64>();
    let layout = Arc::new(layout);
    assert_eq!(
        panic_of(|| start(&layout, |start| start.make(of_two, 3))),
        OTHER_LAYOUT
    );
}

// --- Making and dropping ---

/// S2. There is no view of a value that is not made: a start that leaves one
/// out gives no frame.
#[test]
fn a_start_makes_every_value() {
    let (layout, [first, ..]) = loud::<2>();
    let message = panic_of(|| start(&layout, |start| start.make(first, Loud(1))));
    assert_eq!(message, "a start made 1 of 2 values");
    assert_eq!(dropped(), [1]);
}

/// S9. A value is not made twice, which would forget the first.
#[test]
fn a_start_makes_each_value_once_and_in_order() {
    let (layout, [first, second]) = loud();
    let twice = || {
        start(&layout, |start| {
            start.make(first, Loud(1));
            start.make(first, Loud(2));
        })
    };
    assert_eq!(panic_of(twice), IN_ORDER);
    assert_eq!(dropped(), [2, 1]);
    let early = || start(&layout, |start| start.make(second, Loud(3)));
    assert_eq!(panic_of(early), IN_ORDER);
    assert_eq!(dropped(), [3]);
}

#[test]
fn a_frame_drops_each_value_once_last_first() {
    let (layout, [a, b, c]) = loud();
    let frame = start(&layout, |start| {
        start.make(a, Loud(1));
        start.make(b, Loud(2));
        start.make(c, Loud(3));
    });
    assert_eq!(dropped(), []);
    drop(frame);
    assert_eq!(dropped(), [3, 2, 1]);
}

/// The cells of a trace own their memory and what they hold. They are read from
/// two threads, and moved, as a plan is.
#[test]
fn the_cells_of_a_trace_are_dropped_with_what_they_hold() {
    let text = |text: &str| Text(text.to_owned());
    let (frame, at) = holding(Cells::new(vec![(0, text("one")), (3, text("two"))]));
    let read = || {
        let cells = frame.read().at(at).0.iter();
        cells.map(|(at, text)| (*at, text.0.clone())).collect()
    };
    let expected: Vec<_> = vec![(0, "one".to_owned()), (3, "two".to_owned())];
    let other = std::thread::scope(|scope| scope.spawn(read).join());
    assert_eq!(
        (read(), other.expect("the thread ends")),
        (expected.clone(), expected)
    );

    let (frame, _) = holding(Cells::new(vec![(0, Loud(1)), (1, Loud(2))]));
    assert_eq!(dropped(), []);
    drop(frame);
    assert_eq!(dropped(), [1, 2]);
}

#[test]
fn an_init_that_fails_drops_what_was_made() {
    let (layout, [a, b, _]) = loud();
    let failed = Frame::empty(layout.size()).make(&layout, 1, |start: &mut Start| {
        start.make(a, Loud(1));
        start.make(b, Loud(2));
        Err("no third")
    });
    assert_eq!(failed.err(), Some("no third"));
    assert_eq!(dropped(), [2, 1]);
}

#[test]
fn an_init_that_panics_drops_what_was_made() {
    let (layout, [a, b, _]) = loud();
    let run = || {
        start(&layout, |start| {
            start.make(a, Loud(1));
            start.make(b, Loud(2));
            panic!("no third");
        })
    };
    assert_eq!(panic_of(run), "no third");
    assert_eq!(dropped(), [2, 1]);
}

/// Values that need no `drop` lie between those that do.
#[test]
fn a_start_that_fails_drops_only_what_it_made() {
    let mut layout = Layout::new(Settings::default());
    let (a, b, c, d) = (
        layout.place(),
        layout.place(),
        layout.place(),
        layout.place(),
    );
    let layout = Arc::new(layout);
    let dropped_after = |made| {
        let failed = Frame::empty(layout.size()).make(&layout, 1, |start: &mut Start| {
            let mut steps: [&mut dyn FnMut(&mut Start); 4] = [
                &mut |start| start.make(a, 1_i64),
                &mut |start| start.make(b, Loud(2)),
                &mut |start| start.make(c, true),
                &mut |start| start.make(d, Loud(4)),
            ];
            for step in &mut steps[..made] {
                step(start);
            }
            Err(())
        });
        assert!(failed.is_err());
        dropped()
    };
    let expected: [&[i64]; 5] = [&[], &[], &[2], &[2], &[4, 2]];
    for (made, expected) in expected.into_iter().enumerate() {
        assert_eq!(dropped_after(made), expected);
    }
}

/// The values below the one whose `drop` panics are leaked. None is dropped
/// a second time.
#[test]
fn a_drop_that_panics_leaks_the_rest() {
    let (layout, [a, b, c]) = loud();
    let frame = start(&layout, |start| {
        start.make(a, Loud(1));
        start.make(b, Loud(-2));
        start.make(c, Loud(3));
    });
    assert_eq!(panic_of(|| drop(frame)), "a drop that panics");
    assert_eq!(dropped(), [3, -2]);

    let failed = || {
        Frame::empty(layout.size()).make(&layout, 1, |start: &mut Start| {
            start.make(a, Loud(1));
            start.make(b, Loud(-2));
            Err(())
        })
    };
    assert_eq!(panic_of(failed), "a drop that panics");
    assert_eq!(dropped(), [-2]);
}

/// S2b. An assignment drops the value that is there, and one is always there.
#[test]
fn an_assignment_drops_the_old_value() {
    let (mut frame, off) = holding(Loud(1));
    *frame.write().split(off).1 = Loud(2);
    assert_eq!(dropped(), [1]);
    drop(frame);
    assert_eq!(dropped(), [2]);
}

/// S8. A second instance has its own values: a frame has no copy.
#[test]
fn two_frames_of_a_layout_own_their_values() {
    let mut layout = Layout::new(Settings::default());
    let name = layout.place::<Text>();
    let layout = Arc::new(layout);
    let [one, mut two] =
        ["one", "two"].map(|text| start(&layout, |start| start.make(name, Text(text.to_owned()))));
    two.write().split(name).1.0.push('!');
    assert_eq!(one.read().at(name).0, "one");
    drop(one);
    assert_eq!(two.read().at(name).0, "two!");
}

// --- The split ---

/// Runs a node that adds its input to its sum.
fn add(input: Off<Stamped<f64>>, node: Off<Sum>, frame: &mut Frame, now: Time) {
    let (lower, own) = frame.write().split(node);
    // The input is held while the node writes: the two do not overlap.
    let input = In::new(lower.at(input), now);
    let mut out = Out::new(&mut own.out, now);
    if input.modified()
        && let Some(value) = input.value()
    {
        own.total += value;
        out.write(own.total);
    }
    assert!(input.valid());
}

#[test]
fn three_nodes_read_below_and_write_their_own() {
    let mut layout = Layout::new(Settings::default());
    let source = layout.place::<Stamped<f64>>();
    let sum = layout.place::<Sum>();
    let seen = layout.place::<Stamped<i64>>();
    let mut frame = start(&Arc::new(layout), |start| {
        start.make(source, Stamped::never(0.0));
        let out = Stamped::never(0.0);
        start.make(sum, Sum { total: 0.0, out });
        start.make(seen, Stamped::never(0));
    });
    for (now, value) in [(10, 1.5), (20, 2.0)] {
        Out::new(frame.write().split(source).1, now).write(value);
        add(source, sum, &mut frame, now);
        let (lower, upper) = frame.write().split(seen);
        if In::new(&lower.at(sum).out, now).modified() {
            let mut out = Out::new(upper, now);
            let before = out.value().copied().unwrap_or(0);
            out.write(before + 1);
        }
    }
    let all = frame.read();
    let sum = In::new(&all.at(sum).out, 30);
    assert_eq!((sum.value(), sum.last_modified()), (Some(&3.5), Some(20)));
    assert!(!sum.modified());
    assert_eq!(In::new(all.at(seen), 30).value(), Some(&2));
}

/// S5. A split is at a node, never at a number, so it is always aligned.
#[test]
fn a_split_at_each_place_sees_what_is_below() {
    let mut layout = Layout::new(Settings::default());
    let a = layout.place::<bool>();
    let b = layout.place::<i64>();
    let c = layout.place::<bool>();
    let mut frame = start(&Arc::new(layout), |start| {
        start.make(a, true);
        start.make(b, 5);
        start.make(c, false);
    });
    *frame.write().split(a).1 = false;
    let (lower, upper) = frame.write().split(b);
    let (below, own) = (lower.at(a), upper);
    *own += 1;
    assert_eq!((*below, *own), (false, 6));
    let (lower, own) = frame.write().split(c);
    *own = true;
    assert_eq!((*lower.at(a), *lower.at(b), *own), (false, 6, true));
}

#[test]
fn a_read_at_or_above_the_split_panics() {
    let (layout, [first, second, third]) = loud();
    let mut frame = start(&layout, |start| {
        for (id, off) in [(1, first), (2, second), (3, third)] {
            start.make(off, Loud(id));
        }
    });
    let (lower, own) = frame.write().split(second);
    assert_eq!((lower.at(first).0, own.0), (1, 2));
    assert_eq!(panic_of(|| lower.at(second).0), NOT_BELOW);
    assert_eq!(panic_of(|| lower.at(third).0), NOT_BELOW);
}

/// S7. Threads may share a frame: what is in it may be read from both.
#[test]
fn two_threads_read_one_split() {
    let mut layout = Layout::new(Settings::default());
    let name = layout.place::<Text>();
    let node = layout.place::<i64>();
    let mut frame = start(&Arc::new(layout), |start| {
        start.make(name, Text("shared".to_owned()));
        start.make(node, 0);
    });
    let (lower, own) = frame.write().split(node);
    std::thread::scope(|scope| {
        let other = scope.spawn(move || lower.at(name).0.len());
        *own = 1;
        assert_eq!(lower.at(name).0, "shared");
        assert_eq!(other.join().expect("the thread ends"), 6);
    });
    // A frame may also move to another thread, and be dropped there.
    let moved = std::thread::spawn(move || *frame.read().at(node));
    assert_eq!(moved.join().expect("the thread ends"), 1);
}

// --- The output of a node ---

/// A frame of two nodes, each with an output, and their offsets.
#[expect(clippy::type_complexity, reason = "two nodes of two types")]
fn two_nodes() -> (Frame, Off<Node<i64, Text>>, Off<Node<bool, Loud>>) {
    let mut layout = Layout::new(Settings::default());
    let (first, second) = (layout.place(), layout.place());
    let frame = start(&Arc::new(layout), |start| {
        let own = Text("own".to_owned());
        start.make(
            first,
            Node {
                out: published(7),
                own,
            },
        );
        let out = Stamped::never(false);
        start.make(second, Node { out, own: Loud(1) });
    });
    (frame, first, second)
}

#[test]
fn a_link_reads_the_output_of_a_node_below() {
    let (mut frame, first, second) = two_nodes();
    let link: Link<i64> = first.link();
    let (lower, upper) = frame.write().split(second);
    let input = In::new(lower.output(link), 10);
    let own = upper;
    // The reader writes while it holds its input.
    Out::new(&mut own.out, 10).write(input.value() == Some(&7));
    own.own.0 += 1;
    assert!(input.modified());
    assert_eq!(
        In::new(frame.read().output(second.link()), 10).value(),
        Some(&true)
    );
    assert_eq!(frame.read().at(first).own.0, "own");
    drop(frame);
    assert_eq!(dropped(), [2]);
}

#[test]
fn a_link_at_or_above_the_split_panics() {
    let (mut frame, first, second) = two_nodes();
    let (lower, _) = frame.write().split(first);
    assert_eq!(
        panic_of(|| lower.output(first.link()).value_is_there()),
        NOT_BELOW
    );
    assert_eq!(
        panic_of(|| lower.output(second.link()).value_is_there()),
        NOT_BELOW
    );
}

#[test]
fn a_link_of_another_layout_panics() {
    let ((frame, ..), (_, other, _)) = (two_nodes(), two_nodes());
    assert_eq!(
        panic_of(|| frame.read().output(other.link()).value_is_there()),
        OTHER_LAYOUT
    );
}

impl<T> Stamped<T> {
    /// Uses the place, for a read that must not come so far.
    fn value_is_there(&self) -> bool {
        In::new(self, 1).valid()
    }
}

// --- Records ---

/// A record that answers with its readers if it is called with `run`, and says
/// its value with a `drop` otherwise.
impl Called for Loud {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Run(..) | Job::Keep(..) => Flow::Ran(readers),
            Job::Init(_)
            | Job::Start(..)
            | Job::Stop(..)
            | Job::Mesh(..)
            | Job::Find(..)
            | Job::Beyond(..)
            | Job::Describe(_) => Flow::Idle,
        }
    }
}

/// One of another size, with a value behind a pointer. It answers with the
/// readers before its text's length.
impl Called for Text {
    fn call<'p>(&'p self, readers: &'p [u32], _: Job<'_, '_>) -> Flow<'p> {
        Flow::Ran(&readers[..self.0.len()])
    }
}

/// One of no size.
impl Called for Token {
    fn call<'p>(&'p self, readers: &'p [u32], _: Job<'_, '_>) -> Flow<'p> {
        Flow::Ran(readers)
    }
}

/// What a call answers with, for the job of `run`.
fn readers_of<'p>(call: impl FnOnce(Job<'_, '_>) -> Flow<'p>) -> &'p [u32] {
    let mut frame = start(&Arc::new(Layout::new(Settings::default())), |_| {});
    let mut hints = Hints::new();
    let mut cx = Cx::new(1, InstanceId(1), &mut hints, true);
    match call(Job::Run(frame.write(), &mut cx)) {
        Flow::Ran(readers) => readers,
        Flow::Idle | Flow::Keyed(_) | Flow::Fail(_) | Flow::Waits => {
            panic!("each of them answers with its readers")
        }
    }
}

/// Records of three types with 1, 3, 2 and 0 readers.
fn four_records() -> Records {
    let mut room = Room::default();
    room.add::<Loud>(1);
    room.add::<Text>(3);
    room.add::<Token>(2);
    room.add::<Loud>(0);
    let mut records = Records::new(&room);
    records.push(Loud(1), &[10]);
    records.push(Text("ab".to_owned()), &[20, 21, 22]);
    records.push(Token, &[30, 31]);
    records.push(Loud(4), &[]);
    records
}

#[test]
fn records_of_many_types_are_called_in_both_orders() {
    let mut records = four_records();
    let added: Vec<_> = (0..records.len())
        .map(|n| readers_of(|job| records.call_added(n, job)).to_vec())
        .collect();
    assert_eq!(added, [&[10][..], &[20, 21], &[30, 31], &[]]);
    records.sort(&[3, 1, 0, 2]);
    let sorted = [0, 1, 2, 3].map(|n| readers_of(|job| records.call(n, job)));
    assert_eq!(sorted, [&[][..], &[20, 21], &[10], &[30, 31]]);
    // Two threads may call them.
    std::thread::scope(|scope| {
        let other = scope.spawn(|| readers_of(|job| records.call(2, job)).len());
        assert_eq!(readers_of(|job| records.call(3, job)).len(), 2);
        assert_eq!(other.join().expect("the thread ends"), 1);
    });
    drop(records);
    assert_eq!(dropped(), [4, 0, 1]);
}

#[test]
fn a_record_that_is_not_there_panics() {
    let mut records = four_records();
    // Before `sort` there is no second order.
    let past_the_end = "index out of bounds: the len is";
    for message in [
        panic_of(|| readers_of(|job| records.call(0, job)).len()),
        panic_of(|| readers_of(|job| records.call_added(4, job)).len()),
        panic_of(|| records.sort(&[4])),
    ] {
        assert!(message.starts_with(past_the_end), "{message}");
    }
}

#[test]
fn a_record_without_room_panics() {
    let mut records = four_records();
    let message = panic_of(|| records.push(Loud(5), &[]));
    assert_eq!(message, "there is no room for this record");
    // Neither does one with more readers than were counted.
    let mut room = Room::default();
    room.add::<Loud>(1);
    let mut one = Records::new(&room);
    let message = panic_of(|| one.push(Loud(6), &[1, 2, 3]));
    assert_eq!(message, "there is no room for this record");
    assert_eq!(dropped(), [5, 6]);
    drop(one);
    drop(records);
    assert_eq!(dropped(), [4, 0, 1]);
}

#[test]
fn the_room_of_records_past_4_gib_panics() {
    let mut room = Room::default();
    let message = panic_of(|| room.add::<Loud>(1 << 30));
    assert_eq!(message, "the records of a plan take less than 4 GiB");
}

#[test]
#[cfg(target_pointer_width = "64")]
fn overflowing_reader_counts_panic_at_the_block_limit() {
    let mut room = Room::default();
    // The reader bytes overflow in the first case and their end in the second.
    for readers in [1 << 62, (1 << 62) - 1] {
        let message = panic_of(|| room.add::<Loud>(readers));
        assert_eq!(message, "the records of a plan take less than 4 GiB");
    }
}

// --- The graphs around ---

const NO_SPLITS: Splits<'static> = [None; MOST_SPLITS];

/// What a member sees of a host that sees `host` and splits nothing.
fn up(host: Lower<'_>) -> Up<'_> {
    Up {
        host,
        parent: None,
        splits: &NO_SPLITS,
        slots: &[],
        valid: 0,
        started: 5,
        stops: false,
    }
}

/// A frame of an input, published at 10, and the node that holds the graph
/// below.
fn host(input: i64) -> (Frame, Link<i64>, Off<Loud>) {
    let mut layout = Layout::new(Settings::default());
    let (value, node) = (layout.place(), layout.place());
    let frame = start(&Arc::new(layout), |start| {
        let out = published(input);
        start.make(value, Node { out, own: () });
        start.make(node, Loud(0));
    });
    (frame, value.link(), node)
}

/// A reader sees an output further up. It is new to it where its own graph
/// started in this cycle, whatever is around, and counts from that start on in
/// later cycles too (CTRL-2, END-6).
#[test]
fn a_node_reads_the_frames_of_its_hosts() {
    let (mut root, of_root, root_node) = host(100);
    let (mut middle, of_middle, middle_node) = host(20);
    let (mut leaf, of_leaf, leaf_node) = host(3);
    let (lower, root_upper) = root.write().split(root_node);
    let in_root = up(lower);
    let (lower, _) = middle.write().inside(&in_root).split(middle_node);
    // Published at 10, and read at 12.
    for (started, modified, since) in [(5, false, 10), (11, false, 11), (12, true, 12)] {
        let in_middle = Up {
            started,
            ..up(lower)
        };
        let (lower, leaf_upper) = leaf.write().inside(&in_middle).split(leaf_node);
        let own = lower.input(of_leaf, 12);
        let one_up = lower.input(of_middle.inner(), 12);
        let two_up = lower.input(of_root.inner().inner(), 12);
        for (input, modified, since) in [
            (own, false, 10),
            (one_up, modified, since),
            (two_up, modified, since),
        ] {
            assert_eq!((input.modified(), input.lost()), (modified, false));
            assert_eq!(input.last_modified(), Some(since));
            assert_eq!(input.held_before(), !modified);
        }
        let sum = [own, one_up, two_up]
            .into_iter()
            .filter_map(|input| input.value());
        leaf_upper.0 = sum.sum();
        assert_eq!(leaf.read().at(leaf_node).0, 123);
    }
    // The host's own struct is in use while the graph it holds runs.
    root_upper.0 = 1;
}

#[test]
fn a_link_at_the_wrong_level_panics() {
    let (mut root, of_root, root_node) = host(1);
    let (mut leaf, of_leaf, _) = host(2);
    let (lower, _) = root.write().split(root_node);
    let in_root = up(lower);
    let leaf = leaf.write().inside(&in_root);
    let lower = leaf.read();
    let at = |link: Link<i64>| panic_of(|| lower.input(link, 12).valid());
    assert!(lower.input(of_root.inner(), 12).valid());
    assert_eq!(at(of_leaf.inner()), OTHER_LAYOUT);
    assert_eq!(at(of_root), OTHER_LAYOUT);
    let no_host = "there is no host so many levels up";
    assert_eq!(at(of_root.inner().inner()), no_host);
}

/// The link of an entry names no place of the frame that the dictionary lies in,
/// also for a reader further in. That place is of another type, so only the
/// host's split leads to the entry.
#[test]
fn the_link_of_an_entry_names_no_output() {
    let mut layout = Layout::new(Settings::default());
    let dict = layout.place();
    let root = start(&Arc::new(layout), |start| {
        let out = Stamped::never(Dict::<i64, bool>::default());
        start.make(dict, Node { out, own: () });
    });
    let lower = root.read();
    assert_eq!(lower.output(dict.link()).stamp(), 0);
    let entry = dict.link().entry(0);
    for link in [entry, entry.inner()] {
        assert!(link.layout.is_none());
        assert_eq!(panic_of(|| lower.output(link).stamp()), OTHER_LAYOUT);
    }
}

/// A member reads the entry of its key in a dictionary that its host splits.
#[test]
fn a_node_reads_the_entry_of_its_key() {
    let mut layout = Layout::new(Settings::default());
    let (dict, node) = (layout.place(), layout.place());
    let mut root = start(&Arc::new(layout), |start| {
        let out = Stamped::never(Dict::default());
        start.make(dict, Node { out, own: () });
        start.make(node, Loud(0));
    });
    // Slot 0 is key 7, and slot 1 key 8, which leaves at 12.
    type Numbers = Dict<i64, i64>;
    let mut out = |now, set: &dyn Fn(&mut Out<'_, Numbers>)| {
        let mut frame = root.write();
        let place = &mut frame.again().split(dict).1.out;
        set(&mut Evaluation::new(place, now));
    };
    out(10, &|out| {
        out.set(7, 70);
        out.set(8, 80);
    });
    out(12, &|out| out.remove(8));

    let (host, _) = root.write().split(node);
    let split = host.input(dict.link(), 12).place().map(|dict| dict as _);
    let splits = [split, None, None, None];
    let (leaf, ..) = self::host(0);
    // `valid` says in which dictionaries the entry had a value before.
    let seen_with = |valid, splits: &Splits<'_>, slot, (started, stops), split| {
        let in_root = Up {
            splits,
            slots: &[slot, slot],
            valid,
            started,
            stops,
            ..up(host)
        };
        let lower = leaf.read();
        let lower = Lower {
            up: Some(&in_root),
            ..lower
        };
        let input = lower.input(dict.link().entry(split), 12);
        let value = input.value().copied();
        let since = input.last_modified();
        (value, input.modified(), input.lost(), since)
    };
    let seen = |splits: &Splits<'_>, slot, how, split| seen_with(0b11, splits, slot, how, split);
    let (none, lost) = ((None, false, false, None), (None, false, true, None));
    let (runs, first, stops) = ((5, false), (12, false), (5, true));
    let old = (Some(70), false, false, Some(10));
    assert_eq!(seen(&splits, 0, runs, 0), old);
    assert_eq!(seen(&splits, 0, stops, 0), old);
    assert_eq!(
        seen(&splits, 0, first, 0),
        (Some(70), true, false, Some(12))
    );
    assert_eq!(seen(&splits, ABSENT, runs, 0), none);
    assert_eq!(seen(&splits, GONE, runs, 0), lost);
    assert_eq!(seen(&splits, GONE, first, 0), none);
    // One that left without a value is no loss (END-5), but news of keys (MAP-10).
    assert_eq!(seen(&splits, LEFT, runs, 0), none);
    let news = |slot, started| {
        let in_root = Up {
            splits: &splits,
            slots: &[slot],
            started,
            ..up(host)
        };
        let lower = leaf.read();
        let lower = Lower {
            up: Some(&in_root),
            ..lower
        };
        tell(dict.link().entry(0))(&lower, 12, None)
    };
    assert_eq!(news(LEFT, 5), (News::Keys, false));
    assert_eq!(news(LEFT, 12), (News::None, false));
    assert_eq!(news(GONE, 5), (News::Value, false));
    assert_eq!(news(ABSENT, 5), (News::None, false));
    // It started at 11, after the entry was published.
    let later = (Some(70), false, false, Some(11));
    assert_eq!(seen(&splits, 0, (11, false), 0), later);
    assert_eq!(seen(&splits, 0, (11, true), 0), later);
    // Its host did not get to see that the key left. A member of this cycle held
    // nothing, and nothing is lost that had no value (END-5).
    assert_eq!(seen(&splits, 1, stops, 0), lost);
    assert_eq!(seen(&splits, 1, (12, true), 0), none);
    assert_eq!(seen_with(0b10, &splits, 1, stops, 0), none);
    // The dictionary itself was an entry and has left.
    assert_eq!(seen(&splits, 0, stops, 1), lost);
    assert_eq!(seen(&splits, 0, (12, true), 1), none);
    assert_eq!(seen_with(0b01, &splits, 0, stops, 1), none);
}

// --- The members of a host ---

/// A slab of members with a number, a text, a flag and two loud values.
struct Members {
    slab: Slab,
    count: Off<i64>,
    name: Off<Text>,
    first: Off<Loud>,
    flag: Off<bool>,
    second: Off<Loud>,
}

impl Members {
    fn new() -> Self {
        let mut layout = Layout::new(Settings::default());
        layout.begin(2, 5);
        let (count, name) = (layout.place(), layout.place());
        let (first, flag, second) = (layout.place(), layout.place(), layout.place());
        assert_eq!(*layout.owners(), [1, 2, 4]);
        Members {
            slab: Slab::new(Arc::new(layout)),
            count,
            name,
            first,
            flag,
            second,
        }
    }

    /// Starts a member whose loud values are `id` and one more. It fails after
    /// so many values that own memory. Gives whether it was a copy.
    fn start(&mut self, slot: u32, now: Time, id: i64, owners: usize) -> Result<bool, ()> {
        let Members {
            count,
            name,
            first,
            flag,
            second,
            ..
        } = *self;
        let mut copied = false;
        self.slab.start(slot, now, |start| {
            copied = start.copied();
            let steps: [&mut dyn FnMut(&mut Start); 5] = [
                &mut |start| start.make(name, Text(id.to_string())),
                &mut |start| start.make(first, Loud(id)),
                &mut |start| start.make(second, Loud(id + 1)),
                &mut |start| start.make(count, 5),
                &mut |start| start.make(flag, true),
            ];
            let order: &[usize] = if copied { &[0, 1, 2] } else { &[3, 0, 1, 4, 2] };
            let mut made = 0;
            for step in order {
                if *step < 3 {
                    if made == owners {
                        return Err(());
                    }
                    made += 1;
                }
                steps[*step](start);
            }
            Ok(())
        })?;
        Ok(copied)
    }

    fn count(&mut self, slot: u32) -> &mut i64 {
        self.slab.one(slot).0.split(self.count).1
    }

    /// What a member holds: its number, its text and its flag.
    fn read(&self, slot: u32) -> (i64, &str, bool) {
        let all = self.slab.read(slot);
        (
            *all.at(self.count),
            &all.at(self.name).0,
            *all.at(self.flag),
        )
    }
}

/// Any slot can come first. The first member is made whole, and what a member
/// does later is not in the next one.
#[test]
fn members_start_in_any_slot() {
    let mut members = Members::new();
    assert_eq!(members.start(70, 10, 100, 3), Ok(false));
    *members.count(70) = 6;
    members.slab.one(70).0.due()[1] = 9;
    for (slot, id) in [(3, 200), (0, 300), (200, 400)] {
        assert_eq!(members.start(slot, 20, id, 3), Ok(true));
        assert_eq!(members.read(slot), (5, &*id.to_string(), true));
        let mut frame = members.slab.one(slot).0;
        assert_eq!((frame.read().started(), &*frame.due()), (20, &[0, 0][..]));
    }
    for slot in [0, 3, 70, 200] {
        let address = members.slab.read(slot).place().0;
        assert_eq!(members.slab.address(slot), Some(address));
    }
    // It did not move, nor change.
    assert_eq!(members.read(70), (6, "100", true));
    let mut frame = members.slab.one(70).0;
    assert_eq!((frame.read().started(), &*frame.due()), (10, &[0, 9][..]));

    assert_eq!(
        [1, 71, 5000].map(|slot| members.slab.holds(slot)),
        [false; 3]
    );
    let twice = panic_of(|| members.start(3, 20, 0, 3));
    assert_eq!(twice, "a slot holds one frame");
    let empty = "the slot holds no frame";
    assert_eq!(panic_of(|| members.read(1).0), empty);
    assert_eq!(panic_of(|| *members.count(1)), empty);
    assert_eq!(panic_of(|| members.slab.clear(71)), empty);

    assert_eq!(dropped(), []);
    members.slab.clear(3);
    assert_eq!(dropped(), [201, 200]);
    // The slot is used again.
    assert_eq!(members.start(3, 30, 500, 3), Ok(true));
    assert_eq!(members.read(3), (5, "500", true));
    drop(members);
    assert_eq!(dropped(), [301, 300, 501, 500, 101, 100, 401, 400]);
}

/// A member that cannot be made leaves its slot empty, and drops what was made
/// of it: the first one, of which there is no image then, and a copy.
#[test]
fn a_member_that_fails_drops_what_was_made() {
    let mut members = Members::new();
    for (owners, left) in [&[][..], &[], &[10]].into_iter().enumerate() {
        assert_eq!(members.start(0, 10, 10, owners), Err(()));
        assert_eq!(dropped(), left);
        assert!(!members.slab.holds(0));
    }
    assert_eq!(members.start(1, 10, 20, 3), Ok(false));
    for (owners, left) in [&[][..], &[], &[10]].into_iter().enumerate() {
        assert_eq!(members.start(0, 10, 10, owners), Err(()));
        assert_eq!(dropped(), left);
        assert!(!members.slab.holds(0));
    }
    assert_eq!(members.start(0, 10, 10, 3), Ok(true));
    assert_eq!(members.read(0), (5, "10", true));
    drop(members);
    assert_eq!(dropped(), [11, 10, 21, 20]);
}

/// While a member is written, the graphs in it read the other members, however
/// far in they are. The one that is written is refused.
#[test]
fn one_member_is_written_while_others_are_read() {
    let mut members = Members::new();
    for slot in 0..70 {
        members
            .start(slot, 10, i64::from(slot), 3)
            .expect("it starts");
    }
    let (count, flag) = (members.count, members.flag);
    let (root, ..) = host(0);
    let (mut inner, _, inner_node) = host(0);
    let (mut leaf, _, leaf_node) = host(0);

    let (frame, others) = members.slab.one(3);
    let in_root = up(root.read());
    let (lower, upper) = frame.inside(&in_root).split(flag);
    let in_member = up(lower);
    let (lower, _) = inner.write().inside(&in_member).split(inner_node);
    let in_inner = up(lower);
    let (lower, leaf_upper) = leaf.write().inside(&in_inner).split(leaf_node);

    // From the leaf: its host, that one's host, and the member's host.
    fn host_of<'c>(lower: &Lower<'c>) -> Lower<'c> {
        lower.up.expect("a host").host
    }
    assert!(host_of(&host_of(&lower)).up.is_some());
    let (flag, own) = (upper, leaf_upper);
    for slot in [0, 2, 4, 69] {
        *flag = !*flag;
        own.0 += others.read(slot).at(count);
    }
    assert_eq!((*flag, own.0), (true, 20));
    let refused = "no member reads the frame that runs";
    assert_eq!(panic_of(|| *others.read(3).at(count)), refused);
    assert_eq!(
        panic_of(|| *others.read(70).at(count)),
        "the slot holds no frame"
    );
}

// --- Stamps ---

/// What a reader sees of a place in the cycle at `now`: its value, whether it
/// was published, whether it lost its value, and when it was last published.
fn seen(place: &Stamped<i64>, now: Time) -> (Option<i64>, bool, bool, Option<Time>) {
    let view = In::new(place, now);
    assert_eq!(view.valid(), view.value().is_some());
    let value = view.value().copied();
    (value, view.modified(), view.lost(), view.last_modified())
}

/// A place that was published at 10.
fn published(value: i64) -> Stamped<i64> {
    let mut place = Stamped::never(0);
    Out::new(&mut place, 10).write(value);
    place
}

/// CTRL-13, references §4.1 example 3. Quote has no storage of its own.
/// A reader leaving it at 20 could remove only ask, even on the next walk.
#[test]
fn quote_remembers_which_fields_were_held_before_the_cycle() {
    let mut layout = Layout::new(Settings::default());
    let [bid, ask] = [layout.place(), layout.place()];
    let mut frame = start(&Arc::new(layout), |start| {
        start.make(
            bid,
            Node {
                out: Stamped::never(0),
                own: (),
            },
        );
        start.make(
            ask,
            Node {
                out: published(101),
                own: (),
            },
        );
    });
    let quote = [bid.link(), ask.link()];
    let mut model = [None, Some(101)];
    for (now, walks) in [(20, 2), (30, 1), (40, 1)] {
        let before = model.map(|value| value.is_some());
        for walk in 0..walks {
            if now == 20 {
                // TIME-7, TIME-9. Both tick on both walks.
                for (i, node) in [bid, ask].into_iter().enumerate() {
                    let mut out = Out::new(&mut frame.write().split(node).1.out, now);
                    assert_eq!(out.was_valid(), model[i].is_some());
                    let value = [100, 102][i] + walk;
                    out.write(value);
                    model[i] = Some(value);
                }
            } else if now == 30 {
                Out::new(&mut frame.write().split(ask).1.out, now).invalidate();
                model[1] = None;
            }
            let fields = quote.map(|link| frame.read().input(link, now));
            assert_eq!(fields.map(In::held_before), before, "at {now}, walk {walk}");
            assert_eq!(fields.map(|field| field.value().copied()), model);
            assert_eq!(fields.map(In::modified), [now == 20; 2]);
            assert_eq!(fields.map(In::lost), [false, now == 30]);
            assert_eq!(
                fields.map(In::last_modified),
                [Some(20), model[1].map(|_| 20)]
            );
        }
    }
}

/// CTRL-2, CTRL-13, END-6. Even on another walk, a graph that started
/// at 20 had no value before 20. Its evaluation can still see a loss.
#[test]
fn outside_history_starts_with_the_reader() {
    let mut place = published(1);
    for start in [20, -20] {
        let input = In::outside(&place, 20, start);
        assert!(!input.held_before());
        assert!(input.modified());
        assert_eq!(input.last_modified(), Some(20));
    }
    Out::new(&mut place, 20).invalidate();
    assert!(!In::outside(&place, 20, 20).lost());
    let again = In::outside(&place, 20, -20);
    assert!(again.lost());
    assert!(!again.held_before());
    assert!(In::outside(&place, 20, 10).held_before());
}

/// CTRL-13, END-4. A split can outlive its dictionary or get a fresh
/// place. The split's history belongs to that port alone.
#[test]
fn a_split_keeps_its_history_without_giving_it_to_a_child() {
    let mut place = Stamped::never(Dict::default());
    Evaluation::new(&mut place, 10).set(1, 42_i64);
    let split = In::new(&place, 10).for_reader(9, true);
    assert!(split.held_before());
    assert!(!split.get(1).unwrap().held_before());

    for held in [false, true] {
        let gone = In::<i64>::gone(10).for_reader(9, held);
        assert_eq!((gone.lost(), gone.held_before()), (true, held));
    }
}

/// END-4, END-5, TIME-7. Evaluation entry decides loss and rollback.
/// Cycle entry decides what a reader held, even across a loss and a write.
#[test]
fn a_second_walk_keeps_the_history_of_an_in_place_publication() {
    for mut place in [Stamped::never(0), published(1)] {
        let before = In::new(&place, 20).valid();
        let mut out = Out::new(&mut place, 20);
        *out.inside() = 2;
        out.publish();
        assert!(out.changed());
        assert_eq!(In::new(&place, 20).held_before(), before);

        let mut out = Out::new(&mut place, 20);
        assert!(out.was_valid());
        out.invalidate();
        assert!(out.changed());
        assert_eq!(place.stamp(), -20);
        assert!(In::new(&place, 20).lost());
        assert_eq!(In::new(&place, 20).held_before(), before);

        let mut out = Out::new(&mut place, 20);
        out.write(3);
        out.take_back();
        assert!(!out.changed());
        assert_eq!(place.stamp(), -20);
        assert_eq!(In::new(&place, 20).held_before(), before);
        Out::new(&mut place, 20).write(4);
        assert_eq!(In::new(&place, 20).held_before(), before);
    }
}

/// END-5, END-6, CTRL-13. Taking back a repeated name and lending the
/// stop hook another time both restore the first publication's mark.
#[test]
fn restoring_a_stamp_keeps_its_history() {
    let mut place = published(1);
    let mut out = Out::new(&mut place, 20);
    out.write(1);
    out.take_back();
    assert!(!out.changed());
    assert_eq!(place.stamp(), 10);
    assert!(!In::new(&place, 10).held_before());
    assert!(In::new(&place, 20).held_before());

    let request = place.lend_stamp(-20, 20);
    assert!(In::new(&place, 20).lost());
    assert!(In::new(&place, 20).held_before());
    place.restore_stamp(request);
    assert_eq!(place.stamp(), 10);
    assert!(!In::new(&place, 10).held_before());
}

/// END-4, END-6. One word holds either sign even at the last cycle.
#[test]
fn a_scalar_stamp_fits_one_word_through_the_last_cycle() {
    assert_eq!(size_of::<Stamped<()>>(), 8);
    assert_eq!(size_of::<Stamped<i64>>(), 16);
    let mut place = Stamped::never(0_i64);
    let now = crate::FOREVER - 1;
    Out::new(&mut place, now).write(1);
    assert_eq!(place.stamp(), now);
    assert_eq!(seen(&place, now), (Some(1), true, false, Some(now)));
    assert!(!In::new(&place, now).held_before());
    let mut out = Out::new(&mut place, now);
    assert_eq!(out.last_modified(), Some(now));
    out.invalidate();
    assert_eq!(place.stamp(), -now);
    assert_eq!(seen(&place, now), (None, false, true, None));
    assert!(!In::new(&place, now).held_before());
}

#[test]
fn a_place_that_never_had_a_value_shows_none() {
    assert_eq!(seen(&Stamped::never(5), 10), (None, false, false, None));
}

/// TIME-9.
#[test]
fn a_write_publishes_in_its_cycle() {
    let place = published(1);
    assert_eq!(seen(&place, 10), (Some(1), true, false, Some(10)));
    assert_eq!(seen(&place, 20), (Some(1), false, false, Some(10)));
}

/// TIME-7.
#[test]
fn two_writes_are_one_change() {
    let mut place = published(1);
    let mut out = Out::new(&mut place, 20);
    out.write(2);
    assert_eq!(out.value(), Some(&2));
    out.write(3);
    assert_eq!(seen(&place, 20), (Some(3), true, false, Some(20)));
}

/// END-4.
#[test]
fn a_valid_place_loses_its_value() {
    let mut place = published(1);
    let mut out = Out::new(&mut place, 20);
    out.invalidate();
    assert!(!out.valid());
    assert_eq!(out.value(), None);
    assert_eq!(seen(&place, 20), (None, false, true, None));
    assert_eq!(seen(&place, 30), (None, false, false, None));

    // Also where the evaluation wrote first.
    let mut place = published(1);
    let mut out = Out::new(&mut place, 20);
    out.write(2);
    out.invalidate();
    assert_eq!(seen(&place, 20), (None, false, true, None));
}

/// END-4 and END-5: nothing happened to a place that was not valid.
#[test]
fn a_write_then_invalidate_of_an_invalid_place_is_silent() {
    let mut never = Stamped::never(0);
    let mut lost = published(1);
    Out::new(&mut lost, 20).invalidate();
    for (place, lost_at_20) in [(&mut never, false), (&mut lost, true)] {
        let mut out = Out::new(place, 30);
        out.write(2);
        assert!(out.valid());
        out.invalidate();
        assert!(!out.changed());
        assert!(!In::new(place, 30).held_before());
        assert_eq!(seen(place, 30), (None, false, false, None));
        // Repeated while invalid, it is silent too.
        Out::new(place, 40).invalidate();
        assert_eq!(seen(place, 40), (None, false, false, None));
        // The stamp is the one from before.
        assert_eq!(In::new(place, 20).lost(), lost_at_20);
    }
}

/// END-6.
#[test]
fn last_modified_of_an_output_is_from_before_the_evaluation() {
    let mut place = published(1);
    let mut out = Out::new(&mut place, 20);
    assert_eq!(out.last_modified(), Some(10));
    out.write(2);
    assert_eq!(out.last_modified(), Some(10));
    assert_eq!(Out::new(&mut place, 30).last_modified(), Some(20));
    let mut never = Stamped::never(0_i64);
    let mut out = Out::new(&mut never, 20);
    out.write(2);
    assert_eq!(out.last_modified(), None);
}

/// The files of the module stay small enough to be read as a whole
/// (hgl-compiler#3037). The limit leaves room for changes that land side by side (#5034).
#[test]
fn the_module_is_at_most_1150_lines() {
    let files = [
        include_str!("../memory.rs"),
        include_str!("link.rs"),
        include_str!("records.rs"),
        include_str!("slab.rs"),
    ];
    let lines: usize = files.iter().map(|file| file.lines().count()).sum();
    assert!(lines <= 1150, "{lines} lines");
}

/// The file that establishes which types can lie in frames has its own limit.
#[test]
fn registrations_are_at_most_150_lines() {
    let lines = include_str!("../stored.rs").lines().count();
    assert!(lines <= 150, "{lines} lines");
}

/// Audit source as well as the crate lint, which a local attribute can override.
#[test]
fn unsafe_stays_in_memory_and_stored() {
    crate::common::source_audit::unsafe_stays_in(&[
        "src/memory.rs",
        "src/memory/link.rs",
        "src/memory/records.rs",
        "src/memory/slab.rs",
        "src/memory/tests.rs",
        "src/stored.rs",
    ]);
}

/// hgl-compiler#5687: the word in a comment, a literal or another identifier is not the keyword.
#[test]
fn a_source_without_the_keyword_passes() {
    for source in [
        "mod readiness; // no unsafe here",
        "/* one /* unsafe */ unsafe */ mod turns;",
        "/// Writes no unsafe code.\nmod turns;",
        r#"const SAID: &str = "an \" unsafe // word";"#,
        r##"const SAID: &[u8] = br#"an " unsafe word"#;"##,
        r#"const SAID: &str = r"\"; const NEXT: &str = "unsafe";"#,
        r#"const QUOTE: char = '\''; const NEXT: &str = "unsafe";"#,
        "#![deny(unsafe_code)]",
        "fn r#unsafe() {}",
        "fn unsafe\u{301}() {}",
        "discard!('unsafe);",
        "discard!('r#unsafe);",
        r#"discard!("text"unsafe);"#,
        r##"discard!(br#"text"#unsafe);"##,
        "discard!('a'unsafe);",
        r"discard!('\''unsafe);",
        "#!/usr/bin/env unsafe\nmod turns;",
    ] {
        assert_eq!(line_of_unsafe(source), None, "{source}");
    }
}

/// hgl-compiler#5687: nothing before the keyword hides it, a first line for the shell included.
#[test]
fn the_keyword_is_found_at_its_line() {
    for source in [
        "// safe\nunsafe fn read() {}",
        "const LINK: &str = \"http://a\";\nunsafe fn read() {}",
        "/* safe\n*/ unsafe fn read() {}",
        "const QUOTE: char = '\"';\nunsafe fn read() {} // \"",
        "const QUOTE: u8 = b'\\'';\nunsafe fn read() {} // '",
        "const SLASH: char = '\\\\';\nunsafe fn read() {} // '",
        "const SAID: &str = r\"\\\";\nunsafe fn read() {} // \"",
        "fn of<'a>(r: &'a str) {\nunsafe { read(r) } }",
        "discard!('unsafe);\nunsafe fn read() {}",
        "discard!(\"text\"unsafe);\nunsafe fn read() {}",
        "discard!(\"text\"\nunsafe);",
        "discard!('a\nunsafe);",
        "fn r#in() {}\n\u{2028}unsafe\u{2028}fn read() {}",
        "#!/bin/echo \"\nfn f() { unsafe { core::ptr::read_volatile(&0); } }",
        "#! /*\nunsafe fn read() {}",
        "#![allow(unsafe_code)]\nfn f() { call!(unsafe { read() }); }",
        "#! /* of the file */ [allow(unsafe_code)]\nunsafe fn read() {}",
        "\u{feff}#!/bin/echo '\nunsafe fn read() {}",
    ] {
        assert_eq!(line_of_unsafe(source), Some(2), "{source}");
    }
}
