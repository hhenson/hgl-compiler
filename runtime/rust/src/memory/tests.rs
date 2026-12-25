//! Tests of the frame and its views, with nodes laid out by hand.
//!
//! S1 to S10 are the programs of `docs/design/hgl-rust/reviews/soundness.md`,
//! each undefined behaviour in the first prototype. Those that no longer
//! compile are in `src/refused.rs`. Run these under Miri too: a run that
//! passes here may still be undefined.
//!
//! The tests are safe code and use nothing private, as the engine's other
//! modules will. Only the values of `values` need `unsafe`, for their
//! `Stored`: within the engine itself `stored!` cannot write it.

#![deny(unsafe_code)]

use std::convert::Infallible;
use std::num::NonZeroU8;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::{Frame, In, Layout, Off, Out, Stamped, Start, Stored, Time};
use values::{Gibibyte, Loud, Sum, Text, Token, Wide, dropped};

/// Values that a test places. Each `Drop` tells the test's thread.
mod values {
    #![allow(unsafe_code)]

    use std::cell::RefCell;

    use super::super::{Stamped, Stored};

    thread_local! {
        static DROPPED: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    }

    /// The values this thread dropped since the last call, in order.
    pub fn dropped() -> Vec<i64> {
        DROPPED.take()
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
    let made = Frame::start(layout, |start| {
        inits(start);
        Ok::<(), Infallible>(())
    });
    match made {
        Ok(frame) => frame,
    }
}

/// A frame of one value.
fn holding<T: Stored>(value: T) -> (Frame, Off<T>) {
    let mut layout = Layout::new();
    let off = layout.place();
    let frame = start(&Arc::new(layout), |start| start.make(off, value));
    (frame, off)
}

/// A layout of `N` loud values.
fn loud<const N: usize>() -> (Arc<Layout>, [Off<Loud>; N]) {
    let mut layout = Layout::new();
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
    let mut layout = Layout::new();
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

/// S10. The sums of a layout do not wrap: past 4 GiB it fails.
#[test]
fn a_layout_past_4_gib_fails() {
    let mut layout = Layout::new();
    for _ in 0..4 {
        layout.place::<Gibibyte>();
    }
    let message = panic_of(|| layout.place::<bool>());
    assert!(
        message.starts_with("the layout passes 4 GiB with `bool`"),
        "{message}"
    );

    let mut layout = Layout::new();
    layout.place::<bool>();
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
    let message = panic_of(|| Layout::new().place::<Wide>());
    assert!(
        message.ends_with("needs 32 bytes of alignment, and a frame has 16"),
        "{message}"
    );
}

/// Whether `$type` is `Stored`. The inherent constant is there only where it
/// is, and hides the trait's.
macro_rules! is_stored {
    ($type:ty) => {{
        trait Otherwise {
            const STORED: bool = false;
        }
        impl<T> Otherwise for Is<T> {}
        struct Is<T>(std::marker::PhantomData<T>);
        #[expect(dead_code, reason = "used only for a type that is stored")]
        impl<T: Stored> Is<T> {
            const STORED: bool = true;
        }
        <Is<$type>>::STORED
    }};
}

#[test]
fn an_offset_is_not_stored() {
    assert!(!is_stored!(Off<i64>));
}

// --- An offset of another layout ---

/// S3. A child's offset on its parent's frame, at each use.
#[test]
fn an_offset_of_another_layout_panics() {
    let (mut parent, _) = holding(Text("a parent's".to_owned()));
    let (child, of_child) = holding(4.0);
    assert_eq!(*child.read().at(of_child), 4.0);
    assert_eq!(panic_of(|| *parent.read().at(of_child)), OTHER_LAYOUT);
    assert_eq!(
        panic_of(|| parent.split(of_child).1.own(of_child)),
        OTHER_LAYOUT
    );
}

/// Two graphs of one shape have two layouts all the same.
#[test]
fn an_offset_of_an_equal_layout_panics() {
    let (mut one, of_one) = holding(1);
    let (_, of_two) = holding(2);
    assert_eq!(panic_of(|| *one.read().at(of_two)), OTHER_LAYOUT);
    assert_eq!(panic_of(|| *one.split(of_one).1.own(of_two)), OTHER_LAYOUT);
    let mut layout = Layout::new();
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

#[test]
fn an_init_that_fails_drops_what_was_made() {
    let (layout, [a, b, _]) = loud();
    let failed = Frame::start(&layout, |start| {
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
        Frame::start(&layout, |start| {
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
    *frame.split(off).1.own(off) = Loud(2);
    assert_eq!(dropped(), [1]);
    drop(frame);
    assert_eq!(dropped(), [2]);
}

/// S8. A second instance has its own values: a frame has no copy.
#[test]
fn two_frames_of_a_layout_own_their_values() {
    let mut layout = Layout::new();
    let name = layout.place::<Text>();
    let layout = Arc::new(layout);
    let [one, mut two] =
        ["one", "two"].map(|text| start(&layout, |start| start.make(name, Text(text.to_owned()))));
    two.split(name).1.own(name).0.push('!');
    assert_eq!(one.read().at(name).0, "one");
    drop(one);
    assert_eq!(two.read().at(name).0, "two!");
}

// --- The split ---

/// Runs a node that adds its input to its sum.
fn add(input: Off<Stamped<f64>>, node: Off<Sum>, frame: &mut Frame, now: Time) {
    let (lower, upper) = frame.split(node);
    let own = upper.own(node);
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
    let mut layout = Layout::new();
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
        Out::new(frame.split(source).1.own(source), now).write(value);
        add(source, sum, &mut frame, now);
        let (lower, upper) = frame.split(seen);
        if In::new(&lower.at(sum).out, now).modified() {
            let mut out = Out::new(upper.own(seen), now);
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
    let mut layout = Layout::new();
    let a = layout.place::<bool>();
    let b = layout.place::<i64>();
    let c = layout.place::<bool>();
    let mut frame = start(&Arc::new(layout), |start| {
        start.make(a, true);
        start.make(b, 5);
        start.make(c, false);
    });
    *frame.split(a).1.own(a) = false;
    let (lower, upper) = frame.split(b);
    let (below, own) = (lower.at(a), upper.own(b));
    *own += 1;
    assert_eq!((*below, *own), (false, 6));
    let (lower, upper) = frame.split(c);
    let own = upper.own(c);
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
    let (lower, upper) = frame.split(second);
    assert_eq!(lower.at(first).0, 1);
    assert_eq!(panic_of(|| lower.at(second).0), NOT_BELOW);
    assert_eq!(panic_of(|| lower.at(third).0), NOT_BELOW);
    let own_only = "a node may take its own struct only";
    assert_eq!(panic_of(|| upper.own(first).0), own_only);
    assert_eq!(panic_of(|| frame.split(second).1.own(third).0), own_only);
}

/// S7. Threads may share a frame: what is in it may be read from both.
#[test]
fn two_threads_read_one_split() {
    let mut layout = Layout::new();
    let name = layout.place::<Text>();
    let node = layout.place::<i64>();
    let mut frame = start(&Arc::new(layout), |start| {
        start.make(name, Text("shared".to_owned()));
        start.make(node, 0);
    });
    let (lower, upper) = frame.split(node);
    let own = upper.own(node);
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

// --- The frame of a host ---

const ONE_UP: NonZeroU8 = NonZeroU8::MIN;
const TWO_UP: NonZeroU8 = ONE_UP.saturating_add(1);

/// A host's frame: an input, and the node that holds the graph below.
fn host(input: i64) -> (Frame, Off<i64>, Off<Loud>) {
    let mut layout = Layout::new();
    let (value, node) = (layout.place(), layout.place());
    let frame = start(&Arc::new(layout), |start| {
        start.make(value, input);
        start.make(node, Loud(0));
    });
    (frame, value, node)
}

#[test]
fn a_node_reads_the_frames_of_its_hosts() {
    let (mut root, of_root, root_node) = host(100);
    let (mut middle, of_middle, middle_node) = host(20);
    let (mut leaf, of_leaf, leaf_node) = host(3);
    let (root_lower, root_upper) = root.split(root_node);
    let (middle_lower, _) = middle.split(middle_node);
    let middle_lower = middle_lower.held_by(&root_lower);
    let (leaf_lower, leaf_upper) = leaf.split(leaf_node);
    let leaf_lower = leaf_lower.held_by(&middle_lower);

    // The host's own struct is in use while the graph it holds runs.
    root_upper.own(root_node).0 = 1;
    let one_up = leaf_lower.at_host(of_middle.outer(ONE_UP));
    let two_up = leaf_lower.at_host(of_root.outer(TWO_UP));
    leaf_upper.own(leaf_node).0 = leaf_lower.at(of_leaf) + one_up + two_up;
    assert_eq!(leaf.read().at(leaf_node).0, 123);
}

#[test]
fn an_outer_offset_at_the_wrong_level_panics() {
    let (mut root, of_root, root_node) = host(1);
    let (leaf, of_leaf, _) = host(2);
    let (root_lower, _) = root.split(root_node);
    let leaf_lower = leaf.read().held_by(&root_lower);
    assert_eq!(*leaf_lower.at_host(of_root.outer(ONE_UP)), 1);
    assert_eq!(
        panic_of(|| *leaf_lower.at_host(of_leaf.outer(ONE_UP))),
        OTHER_LAYOUT
    );
    // The host's own struct is not below its split.
    assert_eq!(
        panic_of(|| leaf_lower.at_host(root_node.outer(ONE_UP)).0),
        NOT_BELOW
    );
    let no_host = "there is no host so many levels up";
    assert_eq!(
        panic_of(|| *leaf_lower.at_host(of_root.outer(TWO_UP))),
        no_host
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
    let mut never = Stamped::never(0);
    let mut out = Out::new(&mut never, 20);
    out.write(2);
    assert_eq!(out.last_modified(), None);
}
