//! Services, stage 1c (hgl-compiler#1996): what a channel is declared as,
//! where it is called, how its arrivals are received, and what is read
//! and assigned through its name (SVC-13 to SVC-17, SVC-32, SVC-33,
//! SVC-40, SVC-41, SVC-43, SVC-47 to SVC-49). Native adaptors and `bind`
//! are [`super::native_adaptors`]'s and [`super::binds`]'s.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::{Checked, body, example_modules, marked};

use hgl_analyser::hir::{ExprKind, Stmt};

/// The channels the adaptors call and serve, and what they are given.
const CHANNELS: &str = r#"module m
struct Pair { a: i64
 b: i64 }
feed heard() -> i64
feed other() -> i64
channel wire(send: i64) -> i64
channel inbound() -> i64
channel sink(send: i64)
channel pairs(send: atomic<Pair>) -> Pair
channel wholes() -> atomic<Pair>
channel batches<T>() -> dict<str, T>
fn quiet<R>(x: i64) -> R { when valid(x) { } }
fn open() -> bool { when { return true } }
fn link(sent: i64) -> result<channel_status, error> { when valid(sent) { } }
"#;

/// Checks `text` after [`CHANNELS`], as [`marked`] does.
#[track_caller]
fn channels(text: &str) -> Checked {
    marked(&[("m.hgl", &format!("{CHANNELS}{text}"))])
}

// ---- The chapter's module ----

/// The chapter's `examples.services.wire`.
fn wire() -> String {
    example_modules()
        .into_iter()
        .find(|sample| sample.text.starts_with("module examples.services.wire\n"))
        .expect("the specification has the module")
        .text
}

/// `wire` with `from` written as `to`, once.
#[track_caller]
fn changed(from: &str, to: &str) {
    let wire = wire();
    assert_eq!(wire.matches(from).count(), 1, "{from}");
    marked(&[("wire.hgl", &wire.replacen(from, to, 1))]);
}

#[test]
fn the_chapters_wire_is_accepted() {
    marked(&[("wire.hgl", &wire())]);
}

/// The chapter's rejections after `wire` that the source shows, each made
/// of the module by one change. The rest are admission's (#1997).
#[test]
fn the_chapters_changes_to_wire_reject() {
    let heard = "    heard = wire(7)\n";
    changed(
        "export fn listened() -> i64 => heard()\n",
        concat!(
            "export fn listened() -> i64 => heard()\n",
            "fn tapped() -> i64 => wire(1) #! local:type/channel.call SVC-13\n",
            "channel wide(a: i64, b: i64) -> i64 #! local:type/interface.form SVC-14\n",
            "struct Quote { bid: f64 }\n",
            "channel samples() -> rolling_window<f64, 5> #! local:type/channel.type SVC-41\n",
            "channel held(send: atomic<Quote>?) -> i64 #! local:type/channel.type SVC-41\n",
        ),
    );
    changed(
        heard,
        "    heard = wire(7)\n    let more = wire(8) #! local:type/channel.call SVC-13\n",
    );
    changed(
        heard,
        concat!(
            "    heard = 1\n    for i in 0..<2 {\n",
            "        let got = wire(i) #! local:type/channel.call SVC-13\n    }\n",
        ),
    );
    changed(
        heard,
        concat!(
            "    let got = wire(7)\n",
            "    heard = conflate(got) #! local:type/channel.receiving SVC-16\n",
        ),
    );
    changed(
        "export adaptor listener serves heard {\n    heard = wire(7)\n",
        concat!(
            "fn last(taken: atomic<list<i64>>) -> i64 { when valid(taken) { } }\n",
            "export adaptor listener serves heard {\n",
            "    inject global_state\n",
            "    let n = get<i64>(global_state, \"n\")\n",
            "    heard = last(burst{max_burst: n}(wire(7))) #! local:type/channel.receiving SVC-16\n",
        ),
    );
    changed(
        "export adaptor listener serves heard {\n    heard = wire(7)\n",
        concat!(
            "fn open() -> bool { when { return true } }\n",
            "export adaptor listener serves heard {\n",
            "    let on = open()\n",
            "    heard = if on { wire(7) } else { wire(8) } #! local:type/channel.call SVC-13\n",
        ),
    );
    changed(
        "    bind echo\n",
        "    bind{max_pending: 8} echo #! local:type/bind.bound SVC-20\n",
    );
}

/// The chapter's `echo` with the status it sets, and the rejections of
/// SVC-49.
#[test]
fn the_chapters_statuses_of_wire() {
    let echo = "adaptor echo serves wire {\n    wire = wire.send\n";
    let with = |statements: &str| {
        format!(
            "fn link(sent: i64) -> result<channel_status, error> {{ when valid(sent) {{ }} }}\n\
             fn failures(sent: i64) -> error {{ when valid(sent) {{ }} }}\n{echo}{statements}"
        )
    };
    changed(echo, &with("    wire.status = link(wire.send)\n"));
    changed(
        echo,
        &with(concat!(
            "    wire.status = link(wire.send)\n",
            "    wire.status = link(wire.send) #! local:type/adaptor.status SVC-49\n",
        )),
    );
    changed(
        echo,
        &with(
            "    if wire.send > 0 { wire.status = link(wire.send) } #! local:type/adaptor.status SVC-49\n",
        ),
    );
    changed(
        echo,
        &with("    wire.error = failures(wire.send) #! local:type/adaptor.status SVC-49\n"),
    );
    changed(
        "    heard = wire(7)\n",
        "    heard = wire(7)\n    wire.status = 1 #! local:type/adaptor.status SVC-49\n",
    );
}

// ---- What a channel is declared as ----

/// SVC-14: "at most one input and at most one output". SVC-15: "It has no
/// configuration parameter." SVC-47: "No declaration writes `reset`".
#[test]
fn a_channel_is_declared_with_one_plain_parameter_at_most() {
    channels(
        r#"channel two(a: i64, b: i64) -> i64 #! local:type/interface.form SVC-14
channel hosted{host: str}() -> i64 #! local:type/interface.form SVC-15
channel kept{path: str = "a"}() -> i64 #! local:type/interface.form SVC-15
channel again{reset: i64}() -> i64 #! local:type/interface.form SVC-15
channel fixed(const send: i64) -> i64 #! local:type/interface.form SVC-2
channel filled(send: i64 = 1) -> i64 #! local:type/interface.form SVC-2
channel nothing()
"#,
    );
}

/// SVC-48: "A channel's parameter is not named `status`", and item 3:
/// that of a `subscribe` may be.
#[test]
fn a_channels_parameter_is_not_named_status() {
    channels(
        r#"channel named(status: i64) -> i64 #! local:type/interface.form SVC-48
subscribe held(status: str) -> i64
"#,
    );
}

/// SVC-41: no `rolling_window` and no `signal` at any depth, the argument
/// of a `delta` aside, and the parameter no `T?` of a T that is no
/// ordinary value type.
#[test]
fn a_channel_carries_no_window_and_no_signal() {
    channels(
        r#"channel windows(send: rolling_window<i64, 3>) #! local:type/channel.type SVC-41
channel nested() -> dict<str, rolling_window<i64, 3>> #! local:type/channel.type SVC-41
channel beats() -> signal #! type/signal.position TYPE-12
channel deltas(send: delta<rolling_window<i64, 3>>) -> i64
channel left_out(send: atomic<Pair>?) #! local:type/channel.type SVC-41
channel maybe(send: i64?) -> i64?
channel structured(send: Pair) -> list<Pair>
"#,
    );
}

/// SVC-41, TYPE-12: a T of the parameter's `T?` is no ordinary value type
/// where an `atomic` is at any depth of it, the argument of a `delta`
/// aside. One that a struct's own declaration writes leaves the struct an
/// ordinary value type; one given as its generic argument does not, but
/// where the parameter stands inside a `delta`.
#[test]
fn a_nullable_parameter_has_no_atomic_at_any_depth() {
    channels(
        r#"struct Holder { pair: atomic<Pair> }
struct Box<T> { value: T }
struct Outer<T> { inner: Box<T> }
struct Timed<T> { value: delta<T> }
struct Within<T> { inner: Box<Timed<T>> }
struct Child<T>: Parent<T> { count: i64 }
abstract struct Parent<T> { value: T }
struct Chain<T> { value: delta<T>
 next: Chain<T>? }
struct Recent { prices: rolling_window<i64, 2> }
channel listed(send: list<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel keyed(send: dict<str, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel tupled(send: tuple<i64, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel deep(send: list<dict<str, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel boxed(send: Box<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel nested(send: Outer<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel inherited(send: Child<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel recent(send: Recent?) #! local:type/channel.type SVC-41
channel boxed_recent(send: Box<Recent>?) #! local:type/channel.type SVC-41
channel plain(send: list<atomic<Pair>>)
channel whole(send: list<Pair>?)
channel held(send: Holder?)
channel boxed_pair(send: Box<Pair>?)
channel timed(send: Timed<atomic<Pair>>?)
channel within(send: Within<atomic<Pair>>?)
channel chained(send: Chain<atomic<Pair>>?)
channel recent_whole(send: Timed<Recent>?)
channel deltas(send: delta<list<atomic<Pair>>>?)
"#,
    );
}

/// TYPE-12, GEN-10, GEN-17: each argument that a pack takes stands where
/// the field has it, and not where another of the pack does.
#[test]
fn a_nullable_parameter_is_judged_by_each_argument_of_a_pack() {
    channels(
        r#"const ZERO: i64 = 0
const ONE: i64 = 1
struct First<A, B> { first: A
 second: delta<B> }
struct Second<A, B> { first: delta<A>
 second: B }
struct Wrap<...Ts{2}> { split: First<...Ts> }
struct Wrap2<...Ts{2}> { split: Second<...Ts> }
struct Pad<...Ts{0}, U> { split: Second<...Ts, U, i64> }
struct Pad2<...Ts{0}, U> { split: First<...Ts, U, i64> }
struct Pad3<...Ts{0}, U> { split: Second<i64, ...Ts, U> }
struct Indexed<...Ts{2}> { first: Ts[ZERO]
 second: delta<Ts[ONE]> }
struct Whole<...Ts> { all: tuple<...Ts> }
channel wrap(send: Wrap<i64, atomic<Pair>>?)
channel pad(send: Pad<atomic<Pair>>?)
channel indexed(send: Indexed<i64, atomic<Pair>>?)
channel whole(send: Whole<i64, Pair>?)
channel wrap_first(send: Wrap<atomic<Pair>, i64>?) #! local:type/channel.type SVC-41
channel wrap2(send: Wrap2<i64, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel pad2(send: Pad2<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel pad3(send: Pad3<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel indexed_first(send: Indexed<atomic<Pair>, i64>?) #! local:type/channel.type SVC-41
channel whole_held(send: Whole<i64, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel given<...Ts>(send: Whole<...Ts>?)
channel given_first<...Ts{2}>(send: First<...Ts>?)
channel given_held<...Ts>(send: Whole<atomic<Pair>, ...Ts>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// TYPE-12: a struct is judged by the fields "it has from its parents"
/// too, those that a type pack gives among them.
#[test]
fn a_nullable_parameter_is_judged_by_its_inherited_fields() {
    channels(
        r#"abstract struct Many<...Ts> { t: tuple<...Ts> }
abstract struct Later<...Ts> { t: delta<tuple<...Ts>> }
abstract struct Both<A, B> { a: A
 b: delta<B> }
struct Fwd<...Ts>: Many<...Ts> { n: i64 }
struct FwdLater<...Ts>: Later<...Ts> { n: i64 }
struct Fwd2<...Us{2}>: Both<...Us> { n: i64 }
struct Bad: Many<rolling_window<i64, 2>> { n: i64 }
struct Own: Many<atomic<Pair>> { n: i64 }
channel fwd(send: Fwd<atomic<Pair>>?) #! local:type/channel.type SVC-41
channel fwd2(send: Fwd2<atomic<Pair>, i64>?) #! local:type/channel.type SVC-41
channel bad(send: Bad?) #! local:type/channel.type SVC-41
channel fwd_plain(send: Fwd<Pair>?)
channel fwd_later(send: FwdLater<atomic<Pair>>?)
channel fwd2_later(send: Fwd2<i64, atomic<Pair>>?)
channel own(send: Own?)
"#,
    );
}

/// TYPE-6: a struct may hold itself, with other arguments too. What is
/// found inside one argument is found again beside it.
#[test]
fn a_nullable_parameter_of_a_struct_that_holds_itself_is_judged() {
    channels(
        r#"struct Recent { prices: rolling_window<i64, 2> }
struct Turn<A, B> { a: delta<A>
 b: B
 next: Turn<B, A>? }
struct Kept<A, B> { a: delta<A>
 b: B
 next: Kept<A, B>? }
struct Skip<A, B> { a: delta<A>
 b: B }
channel turned(send: Turn<atomic<Pair>, i64>?) #! local:type/channel.type SVC-41
channel kept(send: Kept<atomic<Pair>, i64>?)
channel beside(send: tuple<Skip<Recent, i64>, Recent>?) #! local:type/channel.type SVC-41
channel skipped(send: tuple<Skip<Recent, i64>, i64>?)
"#,
    );
}

/// GEN-13: a struct whose fields name ever more of itself is looked at so
/// far and no further.
#[test]
fn a_nullable_parameter_of_a_struct_that_never_ends_is_judged() {
    channels(
        r#"struct Grow<...Ts> { all: delta<tuple<...Ts>>
 next: Grow<...Ts, i64>? }
struct Held<...Ts> { all: tuple<...Ts>
 next: Held<...Ts, i64>? }
channel grown(send: Grow<atomic<Pair>>?)
channel grown_held(send: Held<atomic<Pair>>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// SVC-41: "Each instantiation is tested, wherever a call, a `serves` or a
/// `bind` gives its arguments".
#[test]
fn each_instantiation_of_a_channel_is_tested() {
    channels(
        r#"channel maybe<T>(send: T?)
adaptor calls serves heard {
    heard = quiet<i64>(1)
    let windows = batches<rolling_window<i64, 2>>() #! local:type/channel.type SVC-41
}
adaptor called serves heard {
    heard = quiet<i64>(1)
    let good = batches<i64>()
}
adaptor sends serves heard {
    heard = quiet<i64>(1)
    maybe(quiet<list<atomic<Pair>>>(1)) #! local:type/channel.type SVC-41
}
adaptor stub serves batches<i64> { batches = quiet<dict<str, i64>>(1) }
adaptor bad serves batches<rolling_window<i64, 2>> { #! local:type/channel.type SVC-41
    batches = quiet<dict<str, rolling_window<i64, 2>>>(1)
}
"#,
    );
}

/// SVC-41, TYPE-12, TYPE-14, GEN-10, GEN-30: a type-pack expansion outside
/// a struct admits 0 elements when its pack has minimum cardinality 0, and
/// rejects at declaration only when its lower bound forces at least one
/// non-ordinary element; concrete instantiations still test the expanded type.
#[test]
fn pack_expansions_outside_a_struct_respect_pack_cardinalities() {
    channels(
        r#"struct Box<T> { value: T }
channel maybe_empty<...Ts>(send: tuple<...tuple<Ts, atomic<Pair>>>?)
channel maybe_zero<...Ts{0}>(send: tuple<...tuple<Ts, atomic<Pair>>>?)
channel maybe_window<...Ts>(send: tuple<...tuple<Ts, rolling_window<i64, 2>>>)
channel maybe_window_result<...Ts>() -> tuple<...tuple<Ts, rolling_window<i64, 2>>>
channel maybe_nested<...Us{1:*}, ...Ts>(send: tuple<...tuple<Us, ...tuple<Ts, atomic<Pair>>>>?)
channel maybe_boxed_tuple<...Ts>(send: Box<tuple<...tuple<Ts, atomic<Pair>>>>?)
channel non_empty_tuple<...Ts{1:*}>(send: tuple<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel exact_two_tuple<...Ts{2}>(send: tuple<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel non_empty_window<...Ts{1:*}>(send: tuple<...tuple<Ts, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel exact_two_window_result<...Ts{2}>() -> tuple<...tuple<Ts, rolling_window<i64, 2>>> #! local:type/channel.type SVC-41
channel nested_non_empty<...Us{1:*}, ...Ts{1:*}>(send: tuple<...tuple<Us, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
adaptor empty_ok serves maybe_empty { }
adaptor empty_bad serves maybe_empty<i64> { } #! local:type/channel.type SVC-41
adaptor window_ok serves maybe_window { }
adaptor window_bad serves maybe_window<i64> { } #! local:type/channel.type SVC-41
adaptor window_res_ok serves maybe_window_result { maybe_window_result = quiet<tuple<>>(1) }
adaptor window_res_bad serves maybe_window_result<i64> { #! local:type/channel.type SVC-41
    maybe_window_result = quiet<tuple<tuple<i64, rolling_window<i64, 2>>>>(1)
}
adaptor call_ok serves heard {
    heard = quiet<i64>(1)
    maybe_empty(quiet<tuple<>>(1))
    maybe_window(quiet<tuple<>>(1))
}
adaptor call_empty_bad serves heard {
    heard = quiet<i64>(1)
    maybe_empty<i64>(quiet<tuple<tuple<i64, atomic<Pair>>>>(1)) #! local:type/channel.type SVC-41
}
adaptor call_window_bad serves heard {
    heard = quiet<i64>(1)
    maybe_window<i64>(quiet<tuple<tuple<i64, rolling_window<i64, 2>>>>(1)) #! local:type/channel.type SVC-41
}
"#,
    );
}

/// SVC-41, TYPE-12, TYPE-14, GEN-10, GEN-30: forwarded packs in a struct
/// respect both the caller pack's lower bound and the struct pack's lower bound.
#[test]
fn forwarded_packs_in_a_struct_respect_caller_and_struct_cardinalities() {
    channels(
        r#"struct Whole<...Us> { all: tuple<...Us> }
struct NonEmpty<...Us{1:*}> { all: tuple<...Us> }
struct AtLeastFive<...Us{5:*}> { all: tuple<...Us> }
struct TimedPack<...Us{1:*}> { all: delta<tuple<...Us>> }
channel whole_maybe<...Ts>(send: Whole<...tuple<Ts, atomic<Pair>>>?)
channel whole_non_empty<...Ts{1:*}>(send: Whole<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel whole_exact_two<...Ts{2}>(send: Whole<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel struct_non_empty<...Ts>(send: NonEmpty<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel struct_at_least_five<...Ts>(send: AtLeastFive<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel struct_non_empty_padded<...Ts>(send: NonEmpty<i64, ...tuple<Ts, atomic<Pair>>>?)
channel struct_non_empty_win<...Ts>(send: NonEmpty<...tuple<Ts, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel struct_whole_win<...Ts>(send: Whole<...tuple<Ts, rolling_window<i64, 2>>>)
channel struct_timed_non_empty<...Ts{1:*}>(send: TimedPack<...tuple<Ts, atomic<Pair>>>?)
adaptor whole_ok serves whole_maybe { }
adaptor whole_bad serves whole_maybe<i64> { } #! local:type/channel.type SVC-41
adaptor padded_ok serves struct_non_empty_padded { }
adaptor padded_bad serves struct_non_empty_padded<i64> { } #! local:type/channel.type SVC-41
"#,
    );
}

/// SVC-41, TYPE-12, TYPE-14, GEN-10, GEN-30: independent forwarded packs may
/// take unequal lengths to fit fixed-arity and bounded-pack structs, while
/// repeated occurrences of the same pack share one length.
#[test]
fn unequal_multi_pack_lengths_are_judged_for_fixed_and_packed_structs() {
    channels(
        r#"struct Pair2<A, B> { a: A
 b: B }
struct First<A, B> { first: A
 second: delta<B> }
struct AllThree<A, B, C> { a: A
 b: B
 c: C }
struct FirstTwoDelta<A, B, C> { a: delta<A>
 b: delta<B>
 c: C }
struct Bounded<...Us{3:5}> { all: tuple<...Us> }
struct Split<A, ...Us, B> { a: delta<A>
 u: tuple<...Us>
 b: delta<B> }
channel odd_sum<...As{1:2}, ...Bs{1:2}>(send: AllThree<...tuple<As, atomic<Pair>>, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel odd_sum_mixed_bad<...As{1:2}, ...Bs{1:2}>(send: AllThree<...As, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel odd_sum_forced<...As{0:2}, ...Bs{0:2}>(send: AllThree<...As, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel odd_sum_zero_fits<...As{0:3}, ...Bs{0:2}>(send: AllThree<...As, ...tuple<Bs, atomic<Pair>>>?)
channel odd_sum_delta_ok<...As{1:2}, ...Bs{1:2}>(send: FirstTwoDelta<...tuple<As, atomic<Pair>>, ...Bs>?)
channel odd_sum_delta_bad<...As{1:2}, ...Bs{1:2}>(send: FirstTwoDelta<...Bs, ...tuple<As, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel odd_sum_win_bad<...As{0:2}, ...Bs{0:2}>(send: AllThree<...As, ...tuple<Bs, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel odd_sum_win_ok<...As{0:3}, ...Bs{0:2}>(send: AllThree<...As, ...tuple<Bs, rolling_window<i64, 2>>>)
channel bounded_bad<...As{0:2}, ...Bs{0:2}>(send: Bounded<...As, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel bounded_ok<...As{0:3}, ...Bs{0:2}>(send: Bounded<...As, ...tuple<Bs, atomic<Pair>>>?)
channel split_empty_middle_ok<...Ts>(send: Split<...tuple<Ts, atomic<Pair>>>?)
channel split_forced_middle_bad<...Ts{3:*}>(send: Split<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel same_pack_first_bad<...Ts>(send: First<...tuple<Ts, atomic<Pair>>, ...Ts>?) #! local:type/channel.type SVC-41
channel same_pack_second_ok<...Ts>(send: First<...Ts, ...tuple<Ts, atomic<Pair>>>?)
channel coupled_bad<...Ts>(send: Pair2<tuple<...tuple<Ts, atomic<Pair>>>, ...Ts>?) #! local:type/channel.type SVC-41
channel coupled_win_bad<...Ts>(send: Pair2<tuple<...tuple<Ts, rolling_window<i64, 2>>>, ...Ts>) #! local:type/channel.type SVC-41
"#,
    );
}

/// SVC-41, TYPE-12, TYPE-14, GEN-10, GEN-30: large pack bounds, indexed
/// struct packs (`Us[k]`), inherited non-empty packs, and parity constraints
/// from repeated packs stay exact without exponential blowup.
#[test]
fn large_indexed_and_parity_pack_bounds_are_judged() {
    channels(
        r#"const ZERO: i64 = 0
const ONE: i64 = 1
struct TenToFifteen<...Us{10:15}> { all: tuple<...Us> }
struct Huge<...Us{10000:*}> { all: tuple<...Us> }
struct IndexedOpen<...Us{2:*}> { first: Us[ZERO]
 second: delta<Us[ONE]> }
struct OddExact<...Us{3}> { all: tuple<...Us> }
abstract struct BaseNonEmpty<...Us{1:*}> { all: tuple<...Us> }
struct ChildNonEmpty<...Us{1:*}>: BaseNonEmpty<...Us> { n: i64 }
channel ten_fits<...As{0:10}, ...Bs{0:10}>(send: TenToFifteen<...As, ...tuple<Bs, atomic<Pair>>>?)
channel ten_forced<...As{0:9}, ...Bs{0:10}>(send: TenToFifteen<...As, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel huge_bad<...Ts{10000:*}>(send: Huge<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel idx_bad<...As{1:*}, ...Bs>(send: IndexedOpen<...tuple<As, atomic<Pair>>, ...Bs>?) #! local:type/channel.type SVC-41
channel idx_ok<...As, ...Bs>(send: IndexedOpen<...As, ...tuple<Bs, atomic<Pair>>>?)
channel parity_forced<...As, ...Bs>(send: OddExact<...As, ...As, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel child_bad<...Ts>(send: ChildNonEmpty<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// SVC-41, GEN-10d, GEN-30: a pack has one length in the whole of a type,
/// and in both types of a channel.
#[test]
fn a_pack_has_one_length_throughout_a_channels_types() {
    channels(
        r#"const ZERO: i64 = 0
struct Whole<...Us> { all: tuple<...Us> }
struct Pair2<A, B> { a: A
 b: B }
struct Box<T> { value: T }
channel beside<...Ts>(send: tuple<Pair2<...Ts>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel beside_later<...Ts>(send: tuple<delta<Pair2<...Ts>>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel beside_window<...Ts>(send: tuple<Pair2<...Ts>, ...tuple<Ts, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel beside_open<...Ts>(send: tuple<Whole<...Ts>, ...tuple<Ts, atomic<Pair>>>?)
channel within<...Ts>(send: Pair2<Whole<...tuple<Ts, atomic<Pair>>>, ...Ts>?) #! local:type/channel.type SVC-41
channel within_window<...Ts>(send: Pair2<Whole<...tuple<Ts, rolling_window<i64, 2>>>, ...Ts>) #! local:type/channel.type SVC-41
channel within_open<...Ts>(send: Whole<Whole<...tuple<Ts, atomic<Pair>>>, ...Ts>?)
channel inner<...Ts>(send: Box<...tuple<Ts, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel inner_window<...Ts>(send: Box<...tuple<Ts, ...tuple<Ts, rolling_window<i64, 2>>>>) #! local:type/channel.type SVC-41
channel member<...Ts>(send: tuple<Ts[ZERO], ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel by_result<...Ts>(send: tuple<...tuple<Ts, atomic<Pair>>>?) -> Pair2<...Ts> #! local:type/channel.type SVC-41
channel by_parameter<...Ts>(send: Pair2<...Ts>) -> tuple<...tuple<Ts, rolling_window<i64, 2>>> #! local:type/channel.type SVC-41
channel neither<...Ts>(send: tuple<...tuple<Ts, atomic<Pair>>>?) -> Whole<...Ts>
"#,
    );
}

/// SVC-41, GEN-10d: one choice of lengths meets all that a channel's two
/// types are held to. A type that each half would admit by a length of its
/// own is not enough.
#[test]
fn one_choice_of_lengths_meets_all_a_channel_is_held_to() {
    channels(
        r#"struct Whole<...Us> { all: tuple<...Us> }
struct Box<T> { value: T }
channel split<...As, ...Bs>(send: Box<...tuple<As, rolling_window<i64, 2>>, ...Bs>) -> tuple<...tuple<Bs, rolling_window<i64, 2>>> #! local:type/channel.type SVC-41
channel split_atomic<...As, ...Bs>(send: Box<...tuple<As, atomic<Pair>>, ...Bs>?) -> tuple<...tuple<Bs, rolling_window<i64, 2>>> #! local:type/channel.type SVC-41
channel split_sent<...As, ...Bs>(send: tuple<Box<...tuple<As, rolling_window<i64, 2>>, ...Bs>, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel neither_held<...As, ...Bs>(send: Whole<...tuple<As, rolling_window<i64, 2>>, ...Bs>) -> tuple<...tuple<Bs, rolling_window<i64, 2>>>
channel one_held<...As, ...Bs>(send: Box<...tuple<As, rolling_window<i64, 2>>, ...Bs>) -> tuple<...tuple<As, rolling_window<i64, 2>>>
"#,
    );
}

/// SVC-41: a type that no lengths give a channel is judged by what it writes
/// itself, whatever the channel's other type asks of the lengths.
#[test]
fn a_type_is_judged_where_the_other_leaves_it_no_lengths() {
    channels(
        r#"struct Whole<...Us> { all: tuple<...Us> }
struct Box<T> { value: T }
struct Pair2<A, B> { a: A
 b: B }
channel split_unsat<...Ts>(send: Box<...Ts>) -> tuple<Pair2<...Ts>, rolling_window<i64, 2>> #! local:type/channel.type SVC-41
channel split_turned<...Ts>(send: tuple<Pair2<...Ts>, rolling_window<i64, 2>>) -> Box<...Ts> #! local:type/channel.type SVC-41
channel split_plain<...Ts>(send: Box<...Ts>) -> Pair2<...Ts>
channel bad_send(send: Box<i64, i64>) -> rolling_window<i64, 2> #! local:type/channel.type SVC-41; type/generic.argument_count GEN-2
channel plain_send(send: Box<i64>) -> i64
channel ch<A, B>(send: A) -> B
adaptor bad serves ch<Box<i64, i64>, rolling_window<i64, 2>> { ch = quiet<rolling_window<i64, 2>>(1) } #! local:type/channel.type SVC-41; type/generic.argument_count GEN-2
adaptor good serves ch<Box<i64>, i64> { ch = quiet<i64>(1) }
channel no_length<...Bs{2:1}>(send: rolling_window<i64, 2>) -> Whole<...Bs> #! local:type/channel.type SVC-41; type/pack.cardinality GEN-10
channel no_length_turned<...Bs{2:1}>(send: Whole<...Bs>) -> rolling_window<i64, 2> #! local:type/channel.type SVC-41; type/pack.cardinality GEN-10
channel no_length_plain<...Bs{2:1}>(send: i64) -> Whole<...Bs> #! type/pack.cardinality GEN-10
"#,
    );
}

/// SVC-41, TYPE-9: "`atomic<S>` normalizes to S", so an `atomic` in the
/// pattern of an expansion counts only where its payload cannot be such.
#[test]
fn an_atomic_a_pack_may_normalize_away_is_judged_by_each_instance() {
    channels(
        r#"struct Whole<...Us> { all: tuple<...Us> }
channel one<...Ts{1}>(send: Whole<...atomic<Ts>>?)
channel listed<...Ts{1:*}>(send: tuple<...atomic<Ts>>?)
channel held<...Ts{1}>(send: Whole<...tuple<i64, atomic<Ts>>>?)
channel absent<...Ts{1}>(send: Whole<...atomic<Ts?>>?)
channel lists<...Ts{1}>(send: Whole<...atomic<list<Ts>>>?) #! local:type/channel.type SVC-41
channel nested<...Ts{1}>(send: Whole<...atomic<delta<atomic<Ts>>>>?)
channel nested_twice<...Ts{1}>(send: Whole<...atomic<delta<atomic<delta<atomic<Ts>>>>>>?)
channel nested_list<...Ts{1}>(send: Whole<...atomic<delta<atomic<list<Ts>>>>>?) #! local:type/channel.type SVC-41
adaptor scalar serves one<i64> { }
adaptor composite serves one<Pair> { } #! local:type/channel.type SVC-41
adaptor nested_scalar serves nested<i64> { }
adaptor nested_composite serves nested<Pair> { } #! local:type/channel.type SVC-41
adaptor scalars serves listed<i64, str> { }
adaptor mixed serves listed<i64, Pair> { } #! local:type/channel.type SVC-41
"#,
    );
}

/// GEN-30: the lone name of a pack in its expansion's pattern is one type,
/// and `...Ts` written there is every type.
#[test]
fn the_lone_name_of_a_pack_in_a_pattern_is_one_type() {
    channels(
        r#"struct Pair2<A, B> { a: A
 b: B }
struct Later<A, B> { a: delta<A>
 b: B }
channel lone<...Ts{2}>(send: tuple<...Pair2<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel lone_window<...Ts{2}>(send: tuple<...Pair2<Ts, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel lone_later<...Ts{2}>(send: tuple<...Later<atomic<Pair>, Ts>>?)
channel lone_none<...Ts>(send: tuple<...Pair2<Ts, atomic<Pair>>>?)
channel every<...Ts>(send: tuple<i64, ...Pair2<Ts, tuple<...tuple<Ts, atomic<Pair>>>>>?)
channel every_some<...Ts{1:*}>(send: tuple<...Later<Ts, tuple<...tuple<Ts, atomic<Pair>>>>>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// GEN-14, GEN-10d: the packs around a value argument have lengths that
/// give it to a value parameter.
#[test]
fn packs_leave_a_value_argument_its_value_parameter() {
    channels(
        r#"struct Mark<A, const n: i64, B> { a: A
 b: B }
struct Marks<...As{1:2}, const n: i64, B> { a: tuple<...As>
 b: B }
channel placed<...As{0:2}, ...Bs{0:2}>(send: Mark<...As, 1, ...tuple<Bs, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel placed_atomic<...As{0:2}, ...Bs{0:2}>(send: Mark<...As, 1, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel beside<...As{0:2}, ...Bs{0:2}>(send: Marks<...As, ...tuple<Bs, atomic<Pair>>, 1, i64>?)
channel behind<...As{0:2}, ...Bs{0:2}>(send: Marks<...As, 1, ...tuple<Bs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// GEN-17: a struct shows the member of its pack that its key names, by
/// whatever way the key and the pack reach the field.
#[test]
fn a_member_of_a_pack_is_found_by_its_key() {
    channels(
        r#"const ONE: i64 = 1
struct Pick<const k: i64, ...Us> { value: Us[k] }
struct Leaf<...Us> { value: Us[ONE] }
struct Mid<A, B, ...Us> { two: delta<tuple<A, B>>
 leaf: Leaf<...Us> }
struct Root<...Us> { first: Leaf<i64, i64, ...Us>
 second: Mid<...Us> }
struct Last<...Us, A> { value: A }
struct Ends<...Us> { last: Last<...Us> }
struct Twice<...Us> { both: Pick<3, ...Us, ...Us> }
channel far<...Ts{3}>(send: Pick<2, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel near<...Ts{2}>(send: Pick<2, ...tuple<Ts, atomic<Pair>>, i64>?)
channel farther<...Ts{2:*}>(send: Pick<4000000000, ...tuple<Ts, atomic<Pair>>, i64>?)
channel farthest<...Ts{5000000000}>(send: Pick<4000000000, ...tuple<Ts, atomic<Pair>>, i64>?) #! local:type/channel.type SVC-41
channel fourth<...Ts{3}>(send: Root<...Ts, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel third<...Ts{2}>(send: Root<...Ts, atomic<Pair>, i64>?)
channel all_four<...Ts{4}>(send: Root<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel last<...Ts{1:*}>(send: Ends<i64, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel not_last<...Ts{1:*}>(send: Ends<...tuple<Ts, atomic<Pair>>, i64>?)
channel second_of_two<...Ts{2}>(send: Twice<...Ts>?)
channel spread_twice<...Ts{1}>(send: Twice<...Ts, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel spread_first<...Ts{1}>(send: Twice<atomic<Pair>, ...Ts>?)
"#,
    );
}

/// GEN-17b.5, SVC-41, TYPE-12, TYPE-14: a symbolic key needs a member,
/// and a nullable input can use a member that is ordinary.
#[test]
fn symbolic_pack_keys_need_a_selectable_member() {
    channels(
        r#"struct Pick<const k: i64, ...Us> { value: Us[k] }
struct Padded<Head, const k: i64, ...Us, Tail> { value: Us[k]
 padding: delta<tuple<Head, Tail>> }
struct TimedPick<const k: i64, ...Us> { value: delta<Us[k]> }
channel member_param<const k: i64, ...Ts>(send: tuple<Ts[k], ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel win_param<const k: i64, ...Ts>(send: Ts[k]) -> tuple<...tuple<Ts, rolling_window<i64, 2>>> #! local:type/channel.type SVC-41
channel pick_beside<const k: i64, ...Ts>(send: tuple<Pick<k, ...Ts>, ...tuple<Ts, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel pick_fixed<const k: i64>(send: Pick<k, atomic<Pair>, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel pick_pack<const k: i64, ...Ts>(send: Pick<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel padded<const k: i64, ...Ts>(send: Padded<i64, k, ...tuple<Ts, atomic<Pair>>, i64>?) #! local:type/channel.type SVC-41
channel pick_mixed<const k: i64>(send: Pick<k, i64, atomic<Pair>>?)
channel pick_spread_mixed<const k: i64, ...Ts>(send: Pick<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel pick_timed<const k: i64>(send: TimedPick<k, atomic<Pair>>?)
channel member_ordinary<const k: i64, ...Ts>(send: Ts[k]?)
"#,
    );
}

/// GEN-17a, GEN-17b, TYPE-12, SVC-41: fields use the same key through
/// forwarding, and each use counts from the appropriate end of its pack. An
/// `atomic` that a struct's own declaration puts in the pack leaves the
/// struct ordinary where the key selects it.
#[test]
fn symbolic_pack_keys_follow_forwarding_and_agree() {
    channels(
        r#"struct Pick<const k: i64, ...Us> { value: Us[k] }
struct Wrap<const k: i64, ...Us> { inner: Pick<k, ...Us> }
struct AtomicPrefix<const k: i64, ...Us> { inner: Pick<k, atomic<Pair>, ...Us> }
struct Hold<T> { value: T }
struct TimedHold<T> { value: delta<T> }
struct HeldPrefix<const k: i64, ...Us> { inner: Pick<k, Hold<atomic<Pair>>, ...Us> }
struct TimedPrefix<const k: i64, ...Us> { inner: Pick<k, TimedHold<atomic<Pair>>, ...Us> }
struct Prefix<const k: i64, ...Us> { inner: Pick<k, i64, ...Us> }
channel nested<const k: i64>(send: Wrap<k, atomic<Pair>, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel nested_spread<const k: i64, ...Ts>(send: Wrap<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel nested_atomic<const k: i64>(send: AtomicPrefix<k, atomic<Pair>>?)
adaptor first_key serves nested_atomic<0> { }
adaptor second_key serves nested_atomic<1> { } #! local:type/channel.type SVC-41
channel nested_first(send: AtomicPrefix<0, atomic<Pair>>?)
channel nested_second(send: AtomicPrefix<1, atomic<Pair>>?) #! local:type/channel.type SVC-41
channel nested_good<const k: i64>(send: AtomicPrefix<k, i64>?)
channel nested_held<const k: i64>(send: HeldPrefix<k, atomic<Pair>>?)
channel nested_timed<const k: i64>(send: TimedPrefix<k, atomic<Pair>>?)
channel nested_prefix<const k: i64>(send: Prefix<k, atomic<Pair>, atomic<Pair>>?)
channel shared<const k: i64>(send: tuple<Pick<k, i64, atomic<Pair>>, Pick<k, atomic<Pair>, i64>>?) #! local:type/channel.type SVC-41
channel shared_nested<const k: i64>(send: tuple<Wrap<k, i64, atomic<Pair>>, Pick<k, atomic<Pair>, i64>>?) #! local:type/channel.type SVC-41
channel shared_end<const k: i64>(send: tuple<Pick<k, atomic<Pair>, i64>, Pick<k, atomic<Pair>, atomic<Pair>, i64>>?)
channel independent<const k: i64, const j: i64>(send: tuple<Pick<k, i64, atomic<Pair>>, Pick<j, atomic<Pair>, i64>>?)
"#,
    );
}

/// GEN-17, SVC-41, TYPE-12: a struct can put a type of its own, or one given
/// for a parameter, before the pack it forwards. No key finds an ordinary
/// member where that type is none either. One built from several is ordinary
/// only where each of them is. An `atomic` that the struct's own declaration
/// writes does not count against it, and a window does.
#[test]
fn a_symbolic_key_sees_what_stands_before_a_forwarded_pack() {
    channels(
        r#"struct Recent { prices: rolling_window<i64, 2> }
struct Pick<const k: i64, ...Us> { value: Us[k] }
struct HeadPrefix<const k: i64, H, ...Us> { inner: Pick<k, H, ...Us> }
struct RecentPrefix<const k: i64, ...Us> { inner: Pick<k, Recent, ...Us> }
channel bad_head<const k: i64, ...Ts>(send: HeadPrefix<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel bad_recent<const k: i64, ...Ts>(send: RecentPrefix<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel good_head<const k: i64, ...Ts>(send: HeadPrefix<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel good_tail<const k: i64>(send: HeadPrefix<k, atomic<Pair>, i64>?)
channel good_recent<const k: i64>(send: RecentPrefix<k, i64>?)
struct PassedHead<const k: i64, H, ...Us> { inner: HeadPrefix<k, H, ...Us> }
struct PlainHead<const k: i64, ...Us> { inner: HeadPrefix<k, i64, ...Us> }
channel bad_passed<const k: i64, ...Ts>(send: PassedHead<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel good_passed<const k: i64, ...Ts>(send: PassedHead<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel good_plain<const k: i64, ...Ts>(send: PlainHead<k, ...tuple<Ts, atomic<Pair>>>?)
struct TuplePrefix<const k: i64, H, ...Us> { inner: Pick<k, tuple<H, atomic<Pair>>, ...Us> }
struct PairPrefix<const k: i64, H, G, ...Us> { inner: Pick<k, tuple<H, G>, ...Us> }
channel own_tuple<const k: i64, ...Ts>(send: TuplePrefix<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel bad_tuple<const k: i64, ...Ts>(send: TuplePrefix<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel bad_pair<const k: i64, ...Ts>(send: PairPrefix<k, atomic<Pair>, i64, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel good_tuple<const k: i64>(send: TuplePrefix<k, i64, i64>?)
channel good_pair<const k: i64, ...Ts>(send: PairPrefix<k, i64, i64, ...tuple<Ts, atomic<Pair>>>?)
"#,
    );
}

/// GEN-17a, SVC-41, TYPE-12: each use of a symbolic key needs an ordinary
/// member of its own: one in another field is none for it, and a member that
/// has such a key inside is ordinary only where that key finds one.
#[test]
fn each_symbolic_key_finds_its_own_ordinary_member() {
    channels(
        r#"struct Pick<const k: i64, ...Us> { value: Us[k] }
struct Nested<const k: i64, ...Us> { inner: Pick<k, Pick<k, ...Us>, ...Us> }
channel bad_nested<const k: i64, ...Ts>(send: Nested<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel good_nested<const k: i64>(send: Nested<k, i64>?)
channel good_nested_rest<const k: i64, ...Ts>(send: Nested<k, i64, ...tuple<Ts, atomic<Pair>>>?)
struct Both<const k: i64, H, G, ...Us> {
    first: Pick<k, H, ...Us>
    second: Pick<k, G, ...Us>
}
channel bad_second<const k: i64, ...Ts>(send: Both<k, i64, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel bad_first<const k: i64, ...Ts>(send: Both<k, atomic<Pair>, i64, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel good_both<const k: i64, ...Ts>(send: Both<k, i64, i64, ...tuple<Ts, atomic<Pair>>>?)
channel good_shared<const k: i64>(send: Both<k, i64, atomic<Pair>, i64>?)
channel bad_shared<const k: i64>(send: Both<k, i64, atomic<Pair>, atomic<Pair>>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// GEN-10d, GEN-17, SVC-41, TYPE-12: a channel follows every type pack of a
/// struct, not only the first. In a flat application each pack after the first
/// holds one argument, so indexing or expanding it still exposes an `atomic`.
#[test]
fn a_channel_follows_every_pack_of_a_struct() {
    channels(
        r#"struct S<const k: i64, ...As, ...Ps> {
    left: tuple<...As>
    right: Ps[k]
}
channel bad(send: S<0, i64, atomic<list<i64>>>?) #! local:type/channel.type SVC-41
channel good(send: S<0, i64, list<i64>>?)
channel bad_sym<const k: i64>(send: S<k, i64, atomic<list<i64>>>?) #! local:type/channel.type SVC-41
channel good_sym<const k: i64>(send: S<k, i64, i64>?)
struct Shared<const k: i64, ...As, ...Ps> {
    first: As[k]
    second: Ps[k]
}
channel bad_shared_key<const k: i64>(send: Shared<k, atomic<list<i64>>, i64, atomic<list<i64>>, i64>?) #! local:type/channel.type SVC-41
channel good_shared_key<const k: i64>(send: Shared<k, atomic<list<i64>>, i64, i64>?)
struct Expanded<...As, ...Ps> {
    left: delta<tuple<...As>>
    right: tuple<...list<Ps>>
}
channel bad_expanded_empty(send: Expanded<atomic<list<i64>>>?) #! local:type/channel.type SVC-41
channel bad_expanded(send: Expanded<i64, atomic<list<i64>>>?) #! local:type/channel.type SVC-41
channel good_expanded(send: Expanded<atomic<list<i64>>, i64>?)
struct Passed<const k: i64, ...As, ...Ps> { inner: S<k, ...As, ...Ps> }
channel bad_passed(send: Passed<0, i64, atomic<list<i64>>>?) #! local:type/channel.type SVC-41
channel good_passed(send: Passed<0, i64, list<i64>>?)
"#,
    );
}

/// GEN-17a, GEN-10d, SVC-41: an index that is not near one end of a pack can
/// be near the other, and never near both in a pack that is long enough. So
/// fields that need different ends have no common key, whatever the length.
#[test]
fn symbolic_pack_keys_do_not_select_both_ends() {
    channels(
        r#"struct Pick<const k: i64, ...Us> { value: Us[k] }
struct Ends<const k: i64, ...Us> {
    a: Pick<k, atomic<Pair>, ...Us>
    b: Pick<k, ...Us, atomic<Pair>>
}
struct Passed<const k: i64, ...Us> { inner: Ends<k, ...Us> }
struct TwoEnds<const k: i64, ...Us> {
    a: Pick<k, atomic<Pair>, atomic<Pair>, ...Us>
    b: Pick<k, ...Us, atomic<Pair>, atomic<Pair>>
}
struct Starts<const k: i64, ...Us> {
    a: Pick<k, atomic<Pair>, ...Us>
    b: Pick<k, atomic<Pair>, i64, ...Us>
}
struct Stops<const k: i64, ...Us> {
    a: Pick<k, ...Us, atomic<Pair>>
    b: Pick<k, ...Us, i64, atomic<Pair>>
}
channel conflict<const k: i64, ...Ts{1:*}>(send: Ends<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel passed<const k: i64, ...Ts{1:*}>(send: Passed<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel two<const k: i64, ...Ts{2:*}>(send: TwoEnds<k, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel two_overlap<const k: i64, ...Ts{1:*}>(send: TwoEnds<k, ...tuple<Ts, atomic<Pair>>>?)
channel one_length<const k: i64, ...Ts>(send: Ends<k, ...tuple<Ts, atomic<Pair>>>?)
channel given_first<const k: i64, ...Ts{1:*}>(send: Ends<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel given_last<const k: i64, ...Ts{1:*}>(send: Ends<k, ...tuple<Ts, atomic<Pair>>, i64>?)
channel starts<const k: i64, ...Ts{1:*}>(send: Starts<k, ...tuple<Ts, atomic<Pair>>>?)
channel stops<const k: i64, ...Ts{1:*}>(send: Stops<k, ...tuple<Ts, atomic<Pair>>>?)
"#,
    );
}

/// GEN-10d, GEN-17a, SVC-41: an index from one end of a pack of unknown
/// length selects one place there. Fields that need different places have no
/// common key, and those whose places can be as far from the end have one.
#[test]
fn symbolic_pack_keys_select_one_place_at_an_end() {
    channels(
        r#"struct Pick<const k: i64, ...Us> { value: Us[k] }
struct TimedPick<const k: i64, ...Us> { value: delta<Us[k]> }
struct WrapTimed<const k: i64, ...Us> { inner: TimedPick<k, ...Us> }
struct Firsts<const k: i64, H, ...Us> {
    a: Pick<k, H, atomic<Pair>, ...Us>
    b: Pick<k, atomic<Pair>, H, ...Us>
}
struct Lasts<const k: i64, H, ...Us> {
    a: Pick<k, ...Us, atomic<Pair>, H>
    b: Pick<k, ...Us, H, atomic<Pair>>
}
struct PassedFirsts<const k: i64, H, ...Us> { inner: Firsts<k, H, ...Us, H> }
struct PassedLasts<const k: i64, H, ...Us> { inner: Lasts<k, H, H, ...Us> }
channel firsts<const k: i64, ...Ts{1:*}>(send: Firsts<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel lasts<const k: i64, ...Ts{1:*}>(send: Lasts<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel passed_firsts<const k: i64, ...Ts>(send: PassedFirsts<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel passed_lasts<const k: i64, ...Ts>(send: PassedLasts<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel another_key<const j: i64, const k: i64, ...Ts{1:*}>(send: tuple<Pick<j, i64, atomic<Pair>>, Firsts<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel twice<const k: i64, ...Ts{1:*}>(send: tuple<Pick<k, atomic<Pair>, i64, ...tuple<Ts, atomic<Pair>>>, Pick<k, i64, ...tuple<Ts, atomic<Pair>>, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel outside<const k: i64, ...Ts{1:*}>(send: tuple<Ts[k], Pick<k, ...tuple<Ts, atomic<Pair>>, i64, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel outside_timed<const k: i64, ...Ts{1:*}>(send: tuple<TimedPick<k, ...Ts>, Pick<k, ...tuple<Ts, atomic<Pair>>, i64, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel outside_wrapped_timed<const k: i64, ...Ts{1:*}>(send: tuple<WrapTimed<k, ...Ts>, Pick<k, ...tuple<Ts, atomic<Pair>>, i64, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel outside_delta_pick<const k: i64, ...Ts{1:*}>(send: tuple<delta<Pick<k, ...Ts>>, Pick<k, ...tuple<Ts, atomic<Pair>>, i64, ...tuple<Ts, atomic<Pair>>>>?) #! local:type/channel.type SVC-41
channel inside_timed<const k: i64, ...Ts{1:*}>(send: tuple<TimedPick<k, ...Ts, i64>, Pick<k, ...tuple<Ts, atomic<Pair>>, i64, ...tuple<Ts, atomic<Pair>>>>?)
channel firsts_head<const k: i64, ...Ts{1:*}>(send: Firsts<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel lasts_head<const k: i64, ...Ts{1:*}>(send: Lasts<k, i64, ...tuple<Ts, atomic<Pair>>>?)
channel firsts_beyond<const k: i64, ...Ts{1:*}>(send: Firsts<k, atomic<Pair>, ...tuple<Ts, atomic<Pair>>, i64>?)
channel firsts_member<const k: i64, ...Ts{1:*}>(send: Firsts<k, atomic<Pair>, ...Ts>?)
channel twice_empty<const k: i64, ...Ts>(send: tuple<Pick<k, atomic<Pair>, i64, ...tuple<Ts, atomic<Pair>>>, Pick<k, i64, ...tuple<Ts, atomic<Pair>>, ...tuple<Ts, atomic<Pair>>>>?)
channel same_length<const k: i64, ...As{1:*}, ...Bs{1:*}>(send: tuple<Pick<k, atomic<Pair>, i64, ...tuple<As, atomic<Pair>>>, Pick<k, i64, ...tuple<Bs, atomic<Pair>>>>?)
"#,
    );
}

/// GEN-17a, SVC-41: a longer fixed pack still needs a common key.
#[test]
fn symbolic_pack_keys_agree_in_longer_fixed_packs() {
    let pack = |length, ordinary_at: &[usize]| {
        let mut arguments = vec!["atomic<Pair>"; length];
        for &at in ordinary_at {
            arguments[at] = "i64";
        }
        arguments.join(", ")
    };
    let first = pack(17, &[1]);
    let second = pack(17, &[2]);
    let last = pack(17, &[16]);
    // Neither end rules these out before the whole length is tried (GEN-13).
    let (even, odd) = (pack(40, &[0, 38]), pack(40, &[1, 39]));
    // Key 20, or -20, is the only one that suits both.
    let (even_middle, odd_middle) = (pack(40, &[0, 20, 38]), pack(40, &[1, 20, 39]));
    channels(&format!(
        r#"struct Pick<const k: i64, ...Us> {{ value: Us[k] }}
channel conflict<const k: i64>(send: tuple<Pick<k, {first}>, Pick<k, {second}>>?) #! local:type/channel.type SVC-41
channel shared_last<const k: i64>(send: tuple<Pick<k, {last}>, Pick<k, {last}>>?)
channel far_apart<const k: i64>(send: tuple<Pick<k, {even}>, Pick<k, {odd}>>?) #! local:type/channel.type SVC-41
channel shared_middle<const k: i64>(send: tuple<Pick<k, {even_middle}>, Pick<k, {odd_middle}>>?)
"#
    ));
}

/// GEN-10c, GEN-10d: lengths are found or ruled out exactly, however long.
#[test]
fn long_packs_are_judged_by_the_lengths_that_fit() {
    channels(
        r#"struct Exact<...Us{4999}> { all: tuple<...Us> }
struct Longer<...Us{5000}> { all: tuple<...Us> }
channel forced<...As{0:1000}, ...Bs{0:1000}, ...Cs{0:1}>(send: Exact<...As, ...As, ...Bs, ...Bs, ...Bs, ...tuple<Cs, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel forced_atomic<...As{0:1000}, ...Bs{0:1000}, ...Cs{0:1}>(send: Exact<...As, ...As, ...Bs, ...Bs, ...Bs, ...tuple<Cs, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel left_out<...As{0:1000}, ...Bs{0:1000}, ...Cs{0:1}>(send: Longer<...As, ...As, ...Bs, ...Bs, ...Bs, ...tuple<Cs, rolling_window<i64, 2>>>)
"#,
    );
}

/// GEN-13, SVC-41: what holds for every length is found however many the
/// packs may have between them, and however deep a type is written.
#[test]
fn many_packs_and_deep_types_are_judged() {
    let list = |write: &dyn Fn(usize) -> String| {
        let packs: Vec<String> = (1..=13).map(write).collect();
        packs.join(", ")
    };
    let packs = list(&|pack| format!("...A{pack}{{0:1}}"));
    let spread = list(&|pack| format!("...A{pack}"));
    let held = list(&|pack| format!("...tuple<A{pack}, atomic<Pair>>"));
    let nested = |inner: &str| {
        (0..30).fold(inner.to_string(), |inner, _| {
            format!("Wrap<{inner}, ...Ts>")
        })
    };
    let (plain, window) = (
        nested("tuple<...list<Ts>>"),
        nested("tuple<...tuple<Ts, rolling_window<i64, 2>>>"),
    );
    channels(&format!(
        r#"struct Whole<...Us> {{ all: tuple<...Us> }}
struct Some1<...Us{{1:*}}> {{ all: tuple<...Us> }}
struct Wrap<T, ...Us> {{ value: T }}
channel always<{packs}>(send: Whole<atomic<Pair>, {spread}>?) #! local:type/channel.type SVC-41
channel one_of<{packs}>(send: Some1<{held}>?) #! local:type/channel.type SVC-41
channel none_of<{packs}>(send: Whole<{held}>?)
channel deep<...Ts>(send: {plain}?)
channel deep_window<...Ts>(send: {window})
channel deep_some<...Ts{{1:*}}>(send: {window}?) #! local:type/channel.type SVC-41
"#
    ));
}

/// TYPE-6, GEN-13: a struct that holds itself with its arguments moved
/// shows what each step does.
#[test]
fn a_struct_that_moves_its_pack_is_judged() {
    channels(
        r#"const ONE: i64 = 1
struct Turned<A, ...Us> { first: delta<A>
 next: Turned<...Us, A>?
 seen: Us[ONE] }
struct Dropped<A, ...Us> { first: A
 next: Rest<...Us>? }
struct Rest<...Us> { some: tuple<...delta<Us>> }
channel turned<...Ts{2}>(send: Turned<atomic<Pair>, ...Ts>?) #! local:type/channel.type SVC-41
channel dropped<...Ts{2}>(send: Dropped<i64, ...Ts, atomic<Pair>>?)
channel dropped_first<...Ts{2}>(send: Dropped<atomic<Pair>, ...Ts>?) #! local:type/channel.type SVC-41
"#,
    );
}

/// SVC-41, GEN-10c, GEN-17: a pack has lengths with which the fields of a
/// struct are types too. One that no length makes so is judged all the same.
#[test]
fn a_pack_has_a_length_that_the_fields_of_a_struct_take() {
    channels(
        r#"const TWO: i64 = 2
struct Pair2<A, B> { a: A
 b: B }
struct Duo<...Us> { both: Pair2<...Us> }
struct Pick<...Us> { third: Us[TWO] }
channel duo<...Ts>(send: Duo<...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel by_field<...Ts>(send: tuple<Duo<...Ts>, ...tuple<Ts, atomic<Pair>>>?) #! local:type/channel.type SVC-41
channel by_key<...Ts>(send: tuple<Pick<...Ts>, ...tuple<Ts, rolling_window<i64, 2>>>) #! local:type/channel.type SVC-41
channel fits_anyway<...Ts>(send: tuple<delta<Duo<i64, i64>>, ...tuple<Ts, atomic<Pair>>>?)
channel too_few(send: Duo<atomic<Pair>>?) #! local:type/channel.type SVC-41; type/generic.argument_count GEN-10
channel two(send: Duo<i64, i64>?)
"#,
    );
}

// ---- Where a channel is called ----

/// SVC-13 item 1: "A channel is called only in an adaptor's body, and in
/// no function that the body calls or writes, an anonymous one included."
#[test]
fn a_channel_is_called_in_an_adaptors_body_alone() {
    channels(
        r#"fn helper(x: i64) -> i64 => wire(x) #! local:type/channel.call SVC-13
const fn value() -> i64 => inbound() #! function-kind/call.role FN-3
fn node(x: i64) { when valid(x) { sink(x) } } #! function-kind/call.role FN-3
fn defaulted{limit: i64 = inbound()}() -> i64 => 1 #! function-kind/call.role FN-3
adaptor inside serves heard {
    heard = quiet<i64>(1)
    let each = map(fn(x: i64) => wire(x), quiet<dict<str, i64>>(1)) #! local:type/channel.call SVC-13
}
test direct {
    assert eval wire(send: [1]) == [1] #! local:type/channel.call SVC-13
}
"#,
    );
}

/// SVC-14: "A channel with no input is called with no argument ... A call
/// of one with no output is a statement and gives no connection."
#[test]
fn a_channel_call_takes_what_the_channel_declares() {
    channels(
        r#"adaptor shaped serves heard {
    heard = inbound()
    sink(wire(1))
}
adaptor extra serves heard {
    heard = inbound(1) #! type/argument.unexpected EXPR-2
}
adaptor lacking serves heard {
    heard = wire() #! type/argument.missing EXPR-2
}
adaptor taken serves heard {
    heard = quiet<i64>(1)
    let none = sink(1) #! type/type.mismatch FN-7
}
"#,
    );
}

/// SVC-13 item 2 and SVC-40 items 1 and 2: the sites counted are those
/// composed, both branches of a temporal `if` or `switch` among them.
#[test]
fn a_channel_has_one_call_site() {
    channels(
        r#"adaptor child serves heard {
    heard = if open() { wire(7) } else { 1 }
}
adaptor cases serves heard {
    heard = quiet<i64>(1)
    switch quiet<i64>(2) {
        case 1: sink(1)
        case 2: sink(2) #! local:type/channel.call SVC-13
        default: inbound()
    }
}
adaptor paths serves heard {
    heard = wire{path: "a"}(1)
    let b = wire{path: "b"}(1) #! local:type/channel.call SVC-13
}
adaptor argument serves heard {
    heard = wire(wire(1)) #! local:type/channel.call SVC-13
}
adaptor listed serves heard {
    heard = quiet<i64>(1)
    let both = [for i in 0..<2: wire(i)] #! local:type/channel.call SVC-13
}
adaptor single serves heard {
    heard = quiet<i64>(1)
    for i in 0..<1 { sink(i) }
    for i in 0..<0 { let a = wire(i)
        let b = wire(i) }
}
"#,
    );
}

/// CTRL-15, SVC-13 item 2: a while body can compose no calls.
#[test]
fn a_while_body_is_not_a_guaranteed_call() {
    channels(
        r#"adaptor skipped serves heard {
    let off = false
    while off { sink(1)
        sink(2) }
    heard = wire(1)
}
adaptor first_test serves heard {
    while ({
        let first = wire(1)
        false
    }) { sink(1) }
    heard = wire(2) #! local:type/channel.call SVC-13
}
adaptor configured{enabled: bool} serves heard {
    while enabled { let received = wire(1) }
    heard = wire(2)
}
"#,
    );
}

/// SVC-13 item 2, ERR-9: a loop that calls one channel at two places says so
/// once, and still says that it repeats another.
#[test]
fn a_loop_reports_each_channel_it_repeats() {
    channels(
        r#"adaptor repeated serves heard {
    heard = quiet<i64>(1)
    for i in 0..<2 {
        let a = wire(i)
        let b = wire(i) #! local:type/channel.call SVC-13
        sink(i) #! local:type/channel.call SVC-13
    }
}
adaptor once_each serves heard {
    heard = quiet<i64>(1)
    for i in 0..<2 {
        let a = wire(i) #! local:type/channel.call SVC-13
        sink(i) #! local:type/channel.call SVC-13
    }
}
adaptor nested serves heard {
    heard = quiet<i64>(1)
    for i in 0..<2 {
        for j in 0..<2 { sink(j) } #! local:type/channel.call SVC-13
        let a = wire(i) #! local:type/channel.call SVC-13
    }
}
"#,
    );
}

/// SVC-13 item 2: of an `if` over an ordinary value one branch is
/// composed, so a site in each is one call. A site beside it is counted
/// where the graph is built (#1997).
#[test]
fn a_branch_chosen_when_the_graph_is_built_is_counted_by_itself() {
    channels(
        r#"adaptor chosen{fast: bool} serves heard {
    heard = if fast { wire(1) } else { wire(2) }
}
adaptor twice{fast: bool} serves heard {
    heard = if fast { wire(1) } else { wire(2) }
    let more = wire(3) #! local:type/channel.call SVC-13
}
adaptor within{fast: bool} serves heard {
    heard = if fast { wire(wire(1)) } else { 2 } #! local:type/channel.call SVC-13
}
"#,
    );
}

/// SVC-13 item 2, CTRL-6 and CTRL-15: only incomplete coverage leaves
/// room for a default or an unmatched selector.
#[test]
fn ordinary_switch_coverage_decides_which_calls_are_guaranteed() {
    channels(
        r#"adaptor both{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast {
        case true: sink(1)
        case false: sink(2)
    }
    sink(3) #! local:type/channel.call SVC-13
}
adaptor fallback{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast {
        case true: sink(1)
        default: sink(2)
    }
    sink(3) #! local:type/channel.call SVC-13
}
adaptor once{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast {
        case true: sink(1)
        case false: sink(2)
    }
}
adaptor partial{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast { case true: sink(1) }
    sink(3)
}
enum Side { buy, sell }
adaptor covered{side: Side} serves heard {
    heard = quiet<i64>(1)
    switch side {
        case .buy: sink(1)
        case .sell: sink(2)
        default: wire(wire(1))
    }
    sink(3) #! local:type/channel.call SVC-13
}
"#,
    );
}

/// SVC-13 item 2, CTRL-1 and CTRL-13: an ordinary condition composes
/// just the chosen arm. A temporal condition composes both (SVC-40).
#[test]
fn ordinary_if_counts_only_the_selected_arm() {
    channels(
        r#"adaptor dead serves heard {
    heard = if false { wire(wire(1)) } else { wire(2) }
}
adaptor live serves heard {
    heard = if true { wire(wire(1)) } else { wire(2) } #! local:type/channel.call SVC-13
}
adaptor selected serves heard {
    heard = if false { 1 } else { wire(2) }
    let more = wire(3) #! local:type/channel.call SVC-13
}
adaptor temporal serves heard {
    heard = if open() { wire(wire(1)) } else { 2 } #! local:type/channel.call SVC-13
}
"#,
    );
}

/// SVC-13 item 2, CTRL-6 and CTRL-15: a known selector chooses by
/// resolved label value, falling back to the default only on a miss.
#[test]
fn ordinary_switch_counts_only_the_selected_case() {
    channels(
        r#"adaptor skipped serves heard {
    heard = quiet<i64>(1)
    switch false {
        case true: wire(wire(1))
        case false: wire(2)
    }
}
adaptor matched serves heard {
    heard = quiet<i64>(1)
    switch 2 {
        case 1: wire(wire(1))
        case 1 + 1: sink(2)
        default: wire(wire(3))
    }
    sink(4) #! local:type/channel.call SVC-13
}
adaptor missed serves heard {
    heard = quiet<i64>(1)
    switch "b" {
        case "a": wire(wire(1))
        default: wire(wire(2)) #! local:type/channel.call SVC-13
    }
}
"#,
    );
}

/// EXPR-6, SVC-13 item 2: an ordinary short circuit can skip a site.
/// A connection composes both operands (FN-3).
#[test]
fn ordinary_short_circuits_skip_only_the_unreached_operand() {
    channels(
        r#"adaptor shorted serves heard {
    heard = quiet<i64>(1)
    if (true || { sink(1)
        false }) { sink(2) }
}
adaptor skipped serves heard {
    heard = quiet<i64>(1)
    if (false && { sink(1)
        true }) { sink(2) }
    sink(3)
}
adaptor reached serves heard {
    heard = quiet<i64>(1)
    if (true && { sink(1)
        true }) { }
    sink(2) #! local:type/channel.call SVC-13
}
adaptor maybe{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if (fast || { sink(1)
        false }) { }
    sink(2)
}
adaptor live serves heard {
    heard = quiet<i64>(1)
    if (true || { sink(1)
        open() }) { }
    sink(2) #! local:type/channel.call SVC-13
}
"#,
    );
}

/// CTRL-6, GEN-7 I8, SVC-13 item 2: every valid instance covers both
/// values. A single label of a two-member enum still leaves a choice.
#[test]
fn ordinary_switch_excludes_a_default_unreachable_in_every_instance() {
    channels(
        r#"feed keyed<const Key: bool>() -> i64
adaptor choice<const Key: bool>{fast: bool} serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch fast {
        case Key: sink(1)
        case !Key: sink(2)
        default: wire(wire(1))
    }
    sink(3) #! local:type/channel.call SVC-13
}
adaptor single<const Key: bool>{fast: bool} serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch fast {
        case Key: sink(1)
        case !Key: sink(2)
        default: wire(wire(1))
    }
}
enum Side { buy, sell }
adaptor partial{side: Side} serves heard {
    heard = quiet<i64>(1)
    switch side {
        case .buy: sink(1)
        default: wire(wire(1)) #! local:type/channel.call SVC-13
    }
    sink(3)
}
"#,
    );
}

/// EXPR-3, CTRL-1, CTRL-15, SVC-13 item 2: a known ordinary let can
/// select an arm. A configuration input stays unknown and a connection
/// still composes both arms (SVC-40).
#[test]
fn ordinary_choices_follow_known_immutable_bindings() {
    channels(
        r#"adaptor dead serves heard {
    let off = false
    heard = if off { wire(wire(1)) } else { wire(2) }
}
adaptor selected serves heard {
    heard = quiet<i64>(1)
    let on = true
    switch on { case true: sink(1) }
    sink(3) #! local:type/channel.call SVC-13
}
adaptor unknown{fast: bool} serves heard {
    heard = quiet<i64>(1)
    let on = fast
    switch on { case true: sink(1) }
    sink(3)
}
adaptor changed serves heard {
    var on = true
    on = false
    heard = if on { wire(1) } else { 2 }
    let more = wire(3)
}
adaptor temporal serves heard {
    let on = open()
    heard = if on { wire(1) } else { wire(2) } #! local:type/channel.call SVC-13
}
"#,
    );
}

/// UNIT-13, CTRL-6, GEN-7 I8: a declaration leaves a generic label
/// unresolved. Placement follows each shared constant only once.
#[test]
fn ordinary_switch_with_shared_constants_waits_for_placement() {
    let mut text = String::from("const C0: i64 = 1\n");
    for n in 0..40 {
        text.push_str(&format!("const C{}: i64 = C{n} + C{n}\n", n + 1));
    }
    text.push_str(
        r#"feed keyed<const Key: i64>() -> i64
adaptor deep<const Key: i64> serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch 0 { case C40 + Key: sink(1) }
}
adaptor coverage<const Key: i64>{fast: bool} serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch fast {
        case C40 + Key == 0: sink(1)
        default: sink(2)
    }
    sink(3) #! local:type/channel.call SVC-13
}
const fn placed<const Key: i64>(route: i64) -> i64 {
    switch route {
        case C40 + Key: return 1
        case 1099511627777: return 2
        default: return 0
    }
}
test repeated { assert placed<1>(0) == 0 } #! type/switch.duplicate_label CTRL-6
"#,
    );
    channels(&text);
}

/// EXPR-6, EXPR-20, SVC-13 item 2: either value of the unknown prefix
/// stops before the last operand when the next operand is decisive.
#[test]
fn ordinary_chains_stop_after_a_decisive_operand() {
    channels(
        r#"adaptor stopped{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if (fast || true || { wire(wire(1))
        false }) { }
    if (fast && false && { wire(wire(2))
        true }) { }
}
adaptor possible{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if (fast || false || { wire(wire(1)) #! local:type/channel.call SVC-13
        false }) { }
    if (fast && true && { wire(wire(2)) #! local:type/channel.call SVC-13
        true }) { }
}
adaptor temporal serves heard {
    heard = quiet<i64>(1)
    if (open() || true || { wire(wire(1)) #! local:type/channel.call SVC-13
        false }) { }
}
"#,
    );
}

/// CTRL-10, CTRL-15, SVC-13 item 2: the tail sees its block's lets
/// in a condition, an initializer and a selector.
#[test]
fn ordinary_choices_read_block_results_in_scope() {
    channels(
        r#"adaptor direct serves heard {
    heard = if ({ let off = false
        off }) { wire(wire(1)) } else { wire(2) }
}
adaptor saved serves heard {
    let flag = { let off = false
        off }
    heard = if flag { wire(wire(1)) } else { wire(2) }
}
adaptor chosen serves heard {
    heard = quiet<i64>(1)
    switch ({ let on = true
        on }) {
        case true: sink(1)
        default: wire(wire(2))
    }
    sink(3) #! local:type/channel.call SVC-13
}
"#,
    );
}

/// CTRL-6, EXPR-13, SVC-13 item 2: the selected candidate's configuration
/// contributes to the label. Only the zero offset matches.
#[test]
fn ordinary_switch_respects_a_configured_label() {
    channels(
        r#"impl const fn add_(lhs: i64, rhs: i64, offset: i64) -> i64 => lhs + rhs + offset
adaptor shifted serves heard {
    heard = quiet<i64>(1)
    switch 0 {
        case 0 +{offset: 1} 0: sink(1)
        default: wire(2)
    }
    sink(2)
}
adaptor matched serves heard {
    heard = quiet<i64>(1)
    switch 0 {
        case 0 +{offset: 0} 0: sink(1)
        default: wire(2)
    }
    sink(2) #! local:type/channel.call SVC-13
}
const fn placed<const Key: i64>(route: i64) -> i64 {
    switch route {
        case Key +{offset: 1} 0: return 1
        case 0: return 2
        default: return 0
    }
}
test distinct { assert placed<0>(0) == 2 }
"#,
    );
    // An opaque call inside a candidate must not be replaced by arithmetic.
    channels(
        r#"const fn shift(offset: i64) -> i64 => offset + 1
impl const fn add_(lhs: i64, rhs: i64, offset: i64) -> i64 => lhs + rhs + shift(offset)
adaptor opaque serves heard {
    heard = quiet<i64>(1)
    switch 0 {
        case 0 +{offset: 0} 0: sink(1)
        default: wire(2)
    }
    sink(2)
}
"#,
    );
}

/// CTRL-6, GEN-7 I8: placement compares a configured label by the
/// implementation's result, including when it repeats another label.
#[test]
fn configured_labels_are_checked_for_duplicates_after_placement() {
    channels(
        r#"impl const fn add_(lhs: i64, rhs: i64, offset: i64) -> i64 => lhs + rhs + offset
const fn placed<const Key: i64>(route: i64) -> i64 {
    switch route {
        case Key +{offset: 0} 0: return 1
        case 0: return 2
        default: return 0
    }
}
test repeated { assert placed<0>(0) == 2 } #! type/switch.duplicate_label CTRL-6
test distinct { assert placed<1>(0) == 2 }
"#,
    );
}

/// CTRL-6, SVC-13 item 2: the same configured label counts towards
/// coverage with or without a default.
#[test]
fn configured_labels_count_towards_switch_coverage() {
    channels(
        r#"impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => forced
adaptor both{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast {
        case 0 =={forced: true} 0: sink(1)
        case false: sink(2)
    }
    sink(3) #! local:type/channel.call SVC-13
}
adaptor covered{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast {
        case 0 =={forced: true} 0: sink(1)
        case false: sink(2)
        default: wire(wire(1))
    }
    sink(3) #! local:type/channel.call SVC-13
}
adaptor partial{fast: bool} serves heard {
    heard = quiet<i64>(1)
    switch fast {
        case 0 =={forced: true} 0: sink(1)
        default: wire(wire(1)) #! local:type/channel.call SVC-13
    }
    sink(3)
}
"#,
    );
}

/// CTRL-10, EXPR-6/20, SVC-13 item 2: selected arms and block tails
/// give their results to the enclosing expression.
#[test]
fn ordinary_choices_use_nested_results() {
    channels(
        r#"adaptor skipped{fast: bool} serves heard {
    let flag = if true { let off = false
        off } else { true }
    heard = if flag { wire(wire(1)) } else { wire(2) }
    if !({ let on = true
        on }) { sink(1)
        sink(2) }
    if ({ fast || true } || { sink(1)
        sink(2)
        false }) { }
}
adaptor reached{fast: bool} serves heard {
    let flag = if true { let on = true
        on } else { false }
    heard = if flag { wire(wire(1)) } else { wire(2) } #! local:type/channel.call SVC-13
    if ({ fast || false } || { sink(1)
        sink(2) #! local:type/channel.call SVC-13
        false }) { }
}
"#,
    );
}

/// UNIT-12, CTRL-11, SVC-13 item 2: a case binds in the surrounding
/// block. A definite binding can select a subsequent ordinary branch.
#[test]
fn ordinary_switch_keeps_definite_bindings() {
    channels(
        r#"adaptor skipped serves heard {
    switch 0 { default: let flag = false }
    heard = if flag { wire(wire(1)) } else { wire(2) }
}
adaptor reached serves heard {
    switch 0 { default: let flag = true }
    heard = if flag { wire(wire(1)) } else { wire(2) } #! local:type/channel.call SVC-13
}
enum Only { one }
adaptor selected serves heard {
    switch Only.one { case .one: let flag = false }
    heard = if flag { wire(wire(1)) } else { wire(2) }
}
adaptor definite{fast: bool} serves heard {
    switch fast { default: let flag = false }
    heard = if flag { wire(wire(1)) } else { wire(2) }
}
"#,
    );
}

/// CTRL-6, GEN-7 I8, SVC-13: a resolved case mentioning Key covers
/// just one value. The default is reachable and sink is optional.
#[test]
fn configured_labels_count_once_when_a_generic_operand_is_skipped() {
    channels(
        r#"impl const fn eq_(lhs: bool, rhs: bool, forced: bool) -> bool => forced
feed keyed<const Key: bool>() -> i64
adaptor partial<const Key: bool>{fast: bool} serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch fast {
        case (true || Key) =={forced: true} false: sink(1)
        default: wire(wire(1)) #! local:type/channel.call SVC-13
    }
    sink(3)
}
adaptor optional<const Key: bool>{fast: bool} serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch fast {
        case (true || Key) =={forced: true} false: sink(1)
        default: wire(2)
    }
    sink(3)
}
"#,
    );
}

/// CTRL-6, GEN-7 I8: a reread adaptor checks configured labels at bind.
#[test]
fn configured_labels_are_checked_when_an_adaptor_is_reread() {
    channels(
        r#"impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => forced
feed keyed<const Key: i64>() -> i64
adaptor choice<const Key: i64>{fast: bool} serves keyed<Key> {
    keyed = quiet<i64>(1)
    switch fast {
        case Key =={forced: true} 0: sink(1)
        case true: sink(2)
    }
}
test repeated {
    bind choice<0>{fast: true} #! type/switch.duplicate_label CTRL-6
}
"#,
    );
}

/// CTRL-6, CTRL-11, GEN-7 I8: the same values decide coverage and
/// duplicates when the instance rereads a function's return paths.
#[test]
fn configured_labels_decide_return_coverage_on_reread() {
    channels(
        r#"impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => forced
const fn placed<const Key: i64, const Force: bool>(fast: bool) -> i64 {
    switch fast {
        case Key =={forced: Force} 0: return 1
        case true: return 2
    }
}
test covered { assert placed<0, false>(true) == 2 }
test repeated { assert placed<0, true>(true) == 2 } #! type/switch.duplicate_label CTRL-6
"#,
    );
}

/// EXPR-6/20, CTRL-10, UNIT-12, SVC-13: builtin operators consume
/// ordinary results while preserving each operand's composed sites.
#[test]
fn ordinary_operators_use_nested_results() {
    channels(
        r#"adaptor wrapped{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if !(fast || true) { wire(wire(1)) }
    if !(if true { let off = false
        off } else { true }) { sink(1) } else { wire(wire(1)) }
    if !({ switch 0 { default: let on = true }
        on }) { wire(wire(1)) }
    if (fast && false) == true { wire(wire(1)) }
    if (if true { let one = 1
        one } else { 2 }) + 1 == 3 { wire(wire(1)) }
    sink(2) #! local:type/channel.call SVC-13
}
adaptor reached{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if !(fast || false) { wire(wire(1)) } #! local:type/channel.call SVC-13
    if !(if true { let on = true
        on } else { false }) { } else { wire(wire(1)) } #! local:type/channel.call SVC-13
    if !(fast || true) { } else { sink(1) }
    sink(2) #! local:type/channel.call SVC-13
}
adaptor evaluated{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if !({ switch 0 { default: let off = false }
        off }) { wire(wire(1)) } #! local:type/channel.call SVC-13
    if (fast && true) == true { wire(wire(1)) } #! local:type/channel.call SVC-13
    if (fast == ({ sink(1)
        true })) { }
    sink(2) #! local:type/channel.call SVC-13
}
adaptor temporal serves heard {
    heard = quiet<i64>(1)
    if !(open() || true) { wire(wire(1)) } #! local:type/channel.call SVC-13
}
"#,
    );
}

/// CTRL-6, FN-7: exercise declaration-time coverage and duplicate checks
/// with the implementations written between the switches.
#[track_caller]
fn check_configured_labels_at_declaration(implementations: &str) {
    channels(&format!(
        r#"const fn covered(fast: bool) -> i64 {{
    switch fast {{
        case 0 =={{forced: false}} 0: return 1
        case true: return 2
    }}
}}
{implementations}
const fn repeated(fast: bool) -> i64 {{
    switch fast {{
        case 0 =={{forced: true}} 0: return 1
        case true: return 2 #! type/switch.duplicate_label CTRL-6
        default: return 3
    }}
}}
"#,
    ));
}

/// CTRL-6, FN-7: declaration checks see a same-module implementation
/// even before its written definition and without any call to the function.
#[test]
fn configured_labels_decide_coverage_and_duplicates_at_declaration() {
    check_configured_labels_at_declaration(
        "impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => forced",
    );
}

/// CTRL-6, GEN-5: the implementation used by a label can call another
/// configured implementation, in either declaration order.
#[test]
fn configured_labels_follow_implementation_dependencies() {
    let add = "impl const fn add_(lhs: i64, rhs: i64, offset: i64) -> i64 => lhs + rhs + offset";
    let eq = "impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => ((lhs +{offset: 0} rhs) < 1) && forced";
    for (first, second) in [(add, eq), (eq, add)] {
        check_configured_labels_at_declaration(&format!("{first}\n{second}"));
    }
}

/// CTRL-6, UNIT-13, EXPR-13: naming the configured result preserves
/// its value for both the return check and the duplicate diagnostic.
#[test]
fn configured_labels_follow_named_constants() {
    channels(
        r#"const FIRST: bool = 0 =={forced: true} 0
const SECOND: bool = 0 =={forced: false} 0
const ALIAS: bool = SECOND
const fn covered(fast: bool) -> i64 {
    switch fast {
        case FIRST: return 1
        case false: return 2
    }
}
const fn repeated(fast: bool) -> i64 {
    switch fast {
        case ALIAS: return 1
        case false: return 2 #! type/switch.duplicate_label CTRL-6
        default: return 3
    }
}
impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => forced
"#,
    );
}

/// CTRL-6, GEN-5, UNIT-13, TYPE-5: the second implementation is
/// reached only through an initializer, after the first switch.
#[test]
fn configured_labels_follow_initializers_in_implementations() {
    for (declaration, step) in [
        ("const STEP: i64 = 0 +{offset: 0} 0", "STEP"),
        ("struct Cfg { step: i64 = 0 +{offset: 0} 0 }", "Cfg().step"),
    ] {
        check_configured_labels_at_declaration(&format!(
            "{declaration}
impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => ((lhs + rhs + {step}) < 1) && forced
impl const fn add_(lhs: i64, rhs: i64, offset: i64) -> i64 => lhs + rhs + offset"
        ));
    }
}

/// UNIT-8, CTRL-6: reading the label reaches the same field default
/// through the implementation. The ordinary cycle check owns the error.
#[test]
fn configured_label_in_a_cyclic_field_default() {
    channels(
        r#"struct Cfg {
    step: bool = { #! name/default.cycle UNIT-8
        switch true {
            case 0 =={forced: true} 0: {}
            default: {}
        }
        true
    }
}
impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => Cfg().step
"#,
    );
}

/// CTRL-6, GEN-7 I8: a builtin consumes a configured result on reread
/// (coverage) and when placing a body that has a returning default.
#[test]
fn configured_labels_inside_builtin_operators() {
    channels(
        r#"impl const fn eq_(lhs: i64, rhs: i64, forced: bool) -> bool => forced
const fn reread<const Key: i64, const Force: bool>(fast: bool) -> i64 {
    switch fast {
        case !(Key =={forced: Force} 0): return 1
        case false: return 2
    }
}
const fn placed<const Key: i64, const Force: bool>(fast: bool) -> i64 {
    switch fast {
        case (Key =={forced: Force} 0) == false: return 1
        case false: return 2
        default: return 3
    }
}
test distinct {
    assert reread<0, false>(true) == 1
    assert placed<0, false>(true) == 1
}
test repeated {
    assert reread<0, true>(true) == 1 #! type/switch.duplicate_label CTRL-6
    assert placed<0, true>(true) == 1 #! type/switch.duplicate_label CTRL-6
}
"#,
    );
}

/// EXPR-6, EXPR-7, SVC-13: projecting a known entry keeps the result
/// of the ordinary expression that computed it.
#[test]
fn ordinary_projections_use_nested_results() {
    channels(
        r#"struct Flag { on: bool }
adaptor skipped{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if [fast || true][0] { } else { wire(wire(1)) }
    if Flag(on: fast && false).on { wire(wire(1)) }
    let settings: dict<str, bool> = {"set": fast || true}
    if settings["set"] { } else { wire(wire(1)) }
    let flags = [fast || true]
    if flags[0] { } else { wire(wire(1)) }
    if ([{ sink(1)
        fast || true }][0]) { sink(2) } #! local:type/channel.call SVC-13
}
adaptor possible{fast: bool} serves heard {
    heard = quiet<i64>(1)
    if [fast || false][0] { } else { wire(wire(1)) } #! local:type/channel.call SVC-13
    if Flag(on: fast && true).on { wire(wire(1)) } #! local:type/channel.call SVC-13
}
"#,
    );
}

/// EXPR-6, EXPR-7, SVC-13: a known entry selects the branch, and
/// composed siblings still contribute their channel calls.
#[test]
fn ordinary_projections_keep_known_entries_with_unknown_siblings() {
    for (binding, lookup, opening, separator, closing) in [
        ("let flags", "flags[0]", "[", ", ", "]"),
        ("let flags", "flags[0]", "(", ", ", ")"),
        (
            "let settings: dict<str, bool>",
            r#"settings["set"]"#,
            r#"{"set": "#,
            r#", "other": "#,
            "}",
        ),
    ] {
        let collection =
            |selected, sibling| format!("{opening}{selected}{separator}{sibling}{closing}");
        let known = collection("fast || true", "fast");
        let unknown = collection("fast || false", "fast");
        let sibling_call = collection(
            "fast || true",
            "{ sink(1)
        fast }",
        );
        channels(&format!(
            r#"adaptor skipped{{fast: bool}} serves heard {{
    heard = quiet<i64>(1)
    {binding} = {known}
    if {lookup} {{ }} else {{ wire(wire(1)) }}
}}
adaptor guaranteed{{fast: bool}} serves heard {{
    heard = quiet<i64>(1)
    {binding} = {known}
    if {lookup} {{ sink(1) }}
    sink(2) #! local:type/channel.call SVC-13
}}
adaptor possible{{fast: bool}} serves heard {{
    heard = quiet<i64>(1)
    {binding} = {unknown}
    if {lookup} {{ sink(1) }} else {{ wire(wire(1)) }} #! local:type/channel.call SVC-13
    sink(2)
}}
adaptor composed{{fast: bool}} serves heard {{
    heard = quiet<i64>(1)
    {binding} = {sibling_call}
    if {lookup} {{ sink(2) }} #! local:type/channel.call SVC-13
}}
"#,
        ));
    }
}

/// EXPR-7, EXPR-9, SVC-13: a matching entry supersedes earlier
/// possible matches, and a later unknown key can replace it.
#[test]
fn ordinary_dictionary_projection_respects_entry_order() {
    channels(
        r#"adaptor last_known{fast: bool, key: str} serves heard {
    heard = quiet<i64>(1)
    let settings: dict<str, bool> = {key: fast, "set": fast || true}
    if settings["set"] { } else { wire(wire(1)) }
}
adaptor later_possible{fast: bool, key: str} serves heard {
    heard = quiet<i64>(1)
    let settings: dict<str, bool> = {"set": fast || true, key: fast}
    if settings["set"] { } else { wire(wire(1)) } #! local:type/channel.call SVC-13
}
adaptor duplicate{fast: bool} serves heard {
    heard = quiet<i64>(1)
    let settings: dict<str, bool> = {"set": fast, "set": true} #! type/dict.duplicate_key EXPR-9
}
"#,
    );
}

// ---- The receiving forms (SVC-16) ----

/// The table of SVC-16: `atomic<list<delta<R>>>` for `burst`, and R for
/// `conflate`. For a scalar and an `atomic<V>` the delta is the value.
#[test]
fn the_receiving_forms_have_the_types_of_the_table() {
    channels(
        r#"fn values(taken: atomic<list<i64>>) -> i64 { when valid(taken) { } }
fn wholes_of(taken: atomic<list<Pair>>) -> i64 { when valid(taken) { } }
fn deltas_of(taken: atomic<list<delta<Pair>>>) -> i64 { when valid(taken) { } }
fn pair_of(taken: Pair) -> i64 { when valid(taken) { } }
adaptor typed{most: i64 = 5} serves heard, other {
    heard = values(burst{max_burst: most * 2}(wire(1)))
    let a = wholes_of(burst(wholes()))
    let b = deltas_of(burst(pairs(quiet<atomic<Pair>>(1))))
    other = conflate(inbound())
}
adaptor merged serves heard {
    heard = pair_of(conflate(pairs(quiet<atomic<Pair>>(1))))
}
adaptor mistaken serves heard {
    heard = pair_of(burst(pairs(quiet<atomic<Pair>>(1)))) #! type/type.mismatch EXPR-5
}
"#,
    );
}

/// SVC-16 items 1 and 6: a form takes the channel call itself, and one
/// that has a result.
#[test]
fn a_receiving_form_takes_a_channel_call() {
    channels(
        r#"adaptor bound serves heard {
    let got = wire(1)
    heard = conflate(got) #! local:type/channel.receiving SVC-16
}
adaptor served serves heard {
    heard = conflate(other()) #! local:type/channel.receiving SVC-16
}
adaptor empty serves heard {
    heard = conflate() #! local:type/channel.receiving SVC-16
}
adaptor again serves heard {
    heard = conflate(conflate(wire(1))) #! local:type/channel.receiving SVC-16
}
adaptor silent serves heard {
    heard = quiet<i64>(1)
    burst(sink(1)) #! local:type/channel.receiving SVC-16
}
adaptor grouped serves heard { heard = conflate((wire(1))) }
adaptor options serves heard {
    heard = conflate{max_burst: 1}(wire(1)) #! name/argument.unknown SVC-16
}
adaptor typed serves heard {
    heard = conflate<i64>(wire(1)) #! type/generic.argument_count SVC-16
}
"#,
    );
}

/// SVC-16 item 1 and LEX-10: the callee of a call in an adaptor's body is
/// the form "whatever else binds it. In any other position it is an
/// ordinary name".
#[test]
fn a_receiving_form_is_one_in_an_adaptors_body_alone() {
    channels(
        r#"fn conflate(x: i64) -> i64 => x
fn elsewhere(x: i64) -> i64 => conflate(x)
fn first(taken: atomic<list<i64>>) -> i64 { when valid(taken) { } }
adaptor named{burst: i64 = 3} serves heard, other {
    heard = first(burst{max_burst: burst}(wire(1)))
    other = conflate(inbound())
}
adaptor called serves heard {
    heard = conflate(other()) #! local:type/channel.receiving SVC-16
}
"#,
    );
}

/// SVC-16 items 2 and 3: `max_burst` is an `i64` more than zero, a
/// constant expression that may read the adaptor's options.
#[test]
fn a_max_burst_is_a_constant_more_than_zero() {
    channels(
        r#"const LIMIT: i64 = 4
fn first(taken: atomic<list<i64>>) -> i64 { when valid(taken) { } }
const fn computed() -> i64 => 3
adaptor constant serves heard { heard = first(burst{max_burst: LIMIT}(wire(1))) }
adaptor zero serves heard {
    heard = first(burst{max_burst: 0}(wire(1))) #! local:type/channel.receiving SVC-16
}
adaptor typed serves heard {
    heard = first(burst{max_burst: "5"}(wire(1))) #! type/type.mismatch EXPR-5
}
adaptor connected serves heard {
    heard = first(burst{max_burst: other()}(wire(1))) #! local:type/channel.receiving SVC-16
}
adaptor called serves heard {
    heard = first(burst{max_burst: computed()}(wire(1))) #! local:type/channel.receiving SVC-16
}
adaptor again serves heard {
    heard = first(burst{max_burst: 1, max_burst: 2}(wire(1))) #! name/argument.duplicate EXPR-2
}
"#,
    );
}

// ---- What is read through a channel's name ----

/// SVC-13, SVC-40: an ordinary choice can leave a read with no call.
/// A temporal branch still composes its call, even when never selected.
#[test]
fn only_a_composed_channel_call_supplies_members() {
    channels(
        r#"fn state_of(x: channel_status) -> i64 { when modified(x) { return 1 } }
adaptor absent serves heard {
    if false { sink(1) }
    heard = state_of(sink.status) #! local:type/channel.call SVC-13
}
adaptor present serves heard {
    if open() { sink(1) }
    heard = state_of(sink.status)
}
"#,
    );
}

/// SVC-13, FN-17: the synthetic capture alone does not read a member.
#[test]
fn a_channel_capture_is_read_at_the_callback_use() {
    channels(
        r#"fn invoke(f: fn() -> i64) -> i64 => f()
fn state_of(x: channel_status) -> i64 { when modified(x) { return 1 } }
adaptor skipped serves heard {
    if false { sink(1) }
    heard = if false { invoke(fn() => state_of(sink.status)) } else { 0 }
}
adaptor selected serves heard {
    if false { sink(1) }
    heard = if false {
        invoke(fn() => state_of(sink.status))
    } else {
        invoke(fn() => state_of(sink.status)) #! local:type/channel.call SVC-13
    }
}
"#,
    );
}

/// SVC-17 and SVC-33: `status` is a connection of `channel_status` and
/// `error` one of `error`, of the channel the body calls. SVC-32: what is
/// sent on a channel it serves is read by the parameter's name.
#[test]
fn a_channels_members_have_their_types() {
    channels(
        r#"fn code(failure: error, status: channel_status) -> i64 { when valid(failure) { } }
adaptor caller serves heard {
    heard = if open() { wire(1) } else { code(wire.error, wire.status) }
}
adaptor stub serves wire { wire = wire.send }
adaptor pairing serves pairs { pairs = quiet<Pair>(pairs.send.a) }
adaptor both serves wire {
    wire = code(wire.error, wire.status)
    let on = wire{path: "far"}(wire.send)
}
adaptor quietly serves inbound, sink {
    inbound = sink.send
}
"#,
    );
}

/// SVC-10 item 3 and SVC-48 items 1 and 2: `status` and `error` are of the
/// channel the adaptor calls, the parameter's member of the one it
/// serves, and any other member rejects.
#[test]
fn a_channel_has_no_other_member() {
    channels(
        r#"adaptor caller serves heard {
    heard = wire(1)
    let sent = wire.send #! local:name/adaptor.member SVC-10
    let none = inbound.status #! local:name/adaptor.member SVC-10
}
adaptor stub serves wire {
    wire = wire.sent #! local:name/adaptor.member SVC-10
    let link_state = wire.status #! local:name/adaptor.member SVC-10
}
adaptor quietly serves inbound {
    inbound = inbound.send #! local:name/adaptor.member SVC-10
}
fn outside() -> channel_status => wire.status #! local:name/adaptor.member SVC-10
"#,
    );
}

// ---- What an adaptor assigns for a channel ----

/// SVC-9 item 6 and SVC-10 item 6: a served channel with a result type is
/// assigned once, and one with none is not.
#[test]
fn a_served_channel_is_assigned_as_its_result_says() {
    channels(
        r#"adaptor unassigned serves wire { #! local:type/adaptor.output SVC-10
}
adaptor twice serves wire {
    wire = 1
    wire = 2 #! local:type/adaptor.output SVC-10
}
adaptor mistyped serves wire {
    wire = "a" #! type/type.mismatch EXPR-5
}
adaptor drain serves sink { }
adaptor given serves sink {
    sink = 1 #! local:type/adaptor.output SVC-9
}
adaptor caller serves heard {
    heard = wire(1)
    wire = 2 #! local:type/adaptor.output SVC-10
}
"#,
    );
}

/// SVC-49: the status of a served channel, of type
/// `result<channel_status, error>`, assigned by a statement of the body
/// itself, once.
#[test]
fn a_status_is_assigned_once_in_the_body_itself() {
    channels(
        r#"adaptor sets serves sink { sink.status = link(sink.send) }
adaptor fixed serves sink { sink.status = ok(.connected) }
adaptor value serves sink { sink.status = channel_status.connected } #! type/type.mismatch EXPR-5
adaptor typed serves sink {
    sink.status = 1 #! type/type.mismatch EXPR-5
}
adaptor compound serves sink {
    sink.status += link(1) #! local:type/adaptor.status SVC-49
}
adaptor elsewhere serves sink {
    wire.status = link(1) #! local:type/adaptor.status SVC-49
}
adaptor both serves wire {
    wire = wire{path: "far"}(wire.send)
    wire.status = link(quiet<i64>(1))
    let seen = wire.status
}
fn outside() { sink.status = link(1) } #! local:type/adaptor.output SVC-10
"#,
    );
}

/// SVC-49 item 1: a binding that hides the name makes it EXPR-3's
/// assignment, and a channel read through an alias is assigned through it.
#[test]
fn a_status_is_told_by_what_its_name_resolves_to() {
    marked(&[
        ("a.hgl", "module a\nexport channel wire(send: i64) -> i64\n"),
        (
            "m.hgl",
            r#"module m
use a as market
struct Held { status: i64 }
fn link(sent: i64) -> result<channel_status, error> { when valid(sent) { } }
const fn local() -> i64 {
    var wire = Held(status: 1)
    wire.status = 2
    return wire.status
}
adaptor stub serves market::wire {
    market::wire = market::wire.send
    market::wire.status = link(market::wire.send)
}
"#,
        ),
    ]);
}

// ---- `reset` (SVC-47) ----

/// SVC-47: every channel call takes `reset`, "taken as a `signal`
/// parameter takes" a connection of any type.
#[test]
fn a_channel_call_takes_a_reset() {
    channels(
        r#"adaptor again serves heard, other {
    heard = wire{reset: open()}(1)
    other = conflate(inbound{path: "a", reset: heard()}())
}
adaptor unknown serves heard {
    heard = wire{host: "a"}(1) #! name/argument.unknown EXPR-2
}
fn no_channel() -> i64 => heard{reset: open()}() #! name/argument.unknown EXPR-2
"#,
    );
}

// ---- Names (SVC-43) ----

/// SVC-43, SVC-16 item 1, LEX-10: a receiving form calls only the inner
/// channel. A qualified call still reserves its import alias.
#[test]
fn receiving_forms_do_not_reserve_unrelated_channel_names() {
    marked(&[
        ("a.hgl", "module a\nexport channel wire() -> i64\n"),
        (
            "m.hgl",
            r#"module m
channel conflate() -> i64
channel burst() -> i64
channel wire() -> i64
feed heard() -> i64
fn values(taken: atomic<list<i64>>) -> i64 { when valid(taken) { } }
adaptor relay{conflate: i64 = 1} serves heard {
    heard = conflate(wire())
}
adaptor batch{burst: i64 = 1} serves heard {
    heard = values(burst{max_burst: burst}(wire()))
}
"#,
        ),
        (
            "q.hgl",
            r#"module q
use a as burst
feed heard() -> i64
adaptor relay{burst: i64 = 1} serves heard { heard = burst::wire() } #! local:name/adaptor.hides_served SVC-43
"#,
        ),
    ]);
}

/// SVC-43: no binding of an adaptor takes the name of a channel its body
/// calls, or an alias one is called through.
#[test]
fn nothing_hides_a_channel_an_adaptor_calls() {
    marked(&[
        ("a.hgl", "module a\nexport channel wire(send: i64) -> i64\n"),
        (
            "m.hgl",
            r#"module m
use a as market
use a::{wire}
feed heard() -> i64
adaptor option{wire: i64 = 1} serves heard { heard = wire(1) } #! local:name/adaptor.hides_served SVC-43
adaptor local serves heard {
    let wire = 1 #! local:name/adaptor.hides_served SVC-43
    heard = wire(2)
}
adaptor alias serves heard {
    let market = 1 #! local:name/adaptor.hides_served SVC-43
    heard = market::wire(7)
}
adaptor qualified serves heard {
    let wire = 1 #! warning/name.hides_declaration UNIT-12
    heard = market::wire(7)
}
adaptor uncalled serves heard {
    let wire = 1 #! warning/name.hides_declaration UNIT-12
    heard = wire
}
"#,
        ),
    ]);
}

/// RUN-1: an entry is a function, so a run statement calls no channel.
#[test]
fn a_run_statement_calls_no_channel() {
    marked(&[
        ("a.hgl", "module a\nexport channel inbound() -> i64\n"),
        (
            "live.hgl",
            "application a.live\nuse a as a\nrun a::inbound() #! type/run.entry RUN-1\n",
        ),
    ]);
}

// ---- The typed bodies ----

/// The type of each receiving form the adaptor `name` binds, in order.
fn received(checked: &Checked, name: &str) -> Vec<String> {
    let statements = &body(checked, name).statements;
    let received = statements.iter().filter_map(|statement| match statement {
        Stmt::Declare {
            value: Some(value), ..
        } if matches!(value.kind, ExprKind::Receive { .. }) => Some(value.ty.to_string()),
        _ => None,
    });
    received.collect()
}

/// SVC-16 items 1 and 3: `burst` has the type `atomic<list<delta<R>>>`,
/// for a struct R, a scalar R and an `atomic<V>` R, and `conflate` has R.
#[test]
fn a_receiving_form_has_its_type() {
    let checked = channels(
        r#"adaptor takes serves heard {
    heard = quiet<i64>(1)
    let scalar = burst(wire(1))
    let last = conflate(inbound())
}
adaptor structured serves heard {
    heard = quiet<i64>(1)
    let fields = burst(pairs(quiet<atomic<Pair>>(1)))
    let whole = burst{max_burst: 5}(wholes())
}
"#,
    );
    assert_eq!(received(&checked, "takes"), ["atomic<list<i64>>", "i64"]);
    assert_eq!(
        received(&checked, "structured"),
        ["atomic<list<delta<Pair>>>", "atomic<list<Pair>>"]
    );
}

/// SVC-49 item 3: the status assigned is a statement of its own, whose
/// value is a `result<channel_status, error>`.
#[test]
fn an_assigned_status_is_typed() {
    let checked = channels("adaptor sets serves sink { sink.status = link(sink.send) }\n");
    let [Stmt::ChannelStatus { value, .. }] = body(&checked, "sets").statements.as_slice() else {
        panic!("one status assignment");
    };
    assert_eq!(value.ty.to_string(), "result<channel_status, error>");
}
