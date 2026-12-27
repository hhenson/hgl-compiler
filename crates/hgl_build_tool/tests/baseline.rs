//! The Rust engine publishes what hgraph does, cell by cell: the baseline
//! programs of `runtime/rust/tests/baseline` (hgl-compiler#3041).
//!
//! `hgraph.txt` there is hgraph's record of them. This runs each on the engine,
//! wired by hand from the nodes that the engine's own tests use, writes the
//! engine's record in the same form (`docs/architecture/runner.md`, "The record
//! of a run"), and has `hgl_build_tool compare-records` compare the two. It is
//! a test of this crate and not of the engine's, as the tool is built here.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::env::consts::EXE_SUFFIX;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use common::given::Script;
use common::keyed::{self, every_key, one_key};
use common::keys::{self, Desk};
use common::members::Act::{self, Clear, Remove, Set};
use common::members::{self, INNER, MAP, OUTER, desc, dict, rows, value};
use common::sources::{Changes, Counter, checked};
use common::timed::{Alarmed, AtStart, Divides, Given, Hooked, Idle, List, MS, Over, Sum};
use common::{Program, activity, branches, every, given, waits, windows};
use hgl_engine::types::{Str, Value};
use hgl_engine::{
    Cx, Dict, Driver, FOREVER, Failures, Fault, Given as Simulated, In, Join, Key, Next, NodeDesc,
    Out, Piece, Plan, Run, RunConfig, Stored, Time, Wire, Wiring, stored,
};
use hgl_test_host::{escaped, published, simulate};

#[path = "../../../runtime/rust/tests/common/mod.rs"]
#[macro_use]
#[expect(
    dead_code,
    reason = "the engine's own tests drive a graph in more ways"
)]
mod common;

#[path = "baseline/w107.rs"]
mod w107;

/// A test of a baseline module: its name, how it is wired, and the code that
/// its `assert raises` expects.
type Case = (&'static str, fn(&mut Wiring), Option<&'static str>);

const DIVISION: Option<&str> = Some("numeric.division_by_zero");

/// The modules, with their tests.
const MODULES: [(&str, &[Case]); 13] = [
    ("activity", ACTIVITY),
    ("branches", BRANCHES),
    ("children", CHILDREN),
    ("collections", w107::COLLECTIONS),
    ("cycles", w107::CYCLES),
    ("given", GIVEN),
    ("keyed", KEYED),
    ("keys", KEYS),
    ("lifecycle", w107::LIFECYCLE),
    ("scalar", SCALAR),
    ("timed", TIMED),
    ("waits", WAITS),
    ("windows", WINDOWS),
];

/// TYPE-11, END-9. Local and sampled windows in `windows.hgl`.
const WINDOWS: &[Case] = &[
    (
        "displace",
        |w| {
            let x = w.replay(vec![(0, 2), (1, 4), (3, 7)]);
            let result = windows::counted(w, x);
            w.result(result);
        },
        None,
    ),
    (
        "expire",
        |w| {
            let x = w.replay(vec![(0, 2), (1, 4), (3, 7)]);
            let result = windows::timed(w, x);
            w.result(result);
        },
        None,
    ),
    (
        "member_counts",
        |w| waited_by_key(w, windows::counts, NUMBERS),
        None,
    ),
    (
        "member_times",
        |w| waited_by_key(w, windows::times, NUMBERS),
        None,
    ),
    (
        "join_on_exit",
        |w| waited_by_key(w, windows::joined, NUMBERS),
        None,
    ),
];

/// CTRL-2, CTRL-3, CTRL-6, CTRL-13, FN-3. Fixed scalar alternatives.
const BRANCHES: &[Case] = &[
    (
        "shared_bid",
        |w| no_input(w, |w| branches::shared(w, false)),
        None,
    ),
    (
        "shared_repeat",
        |w| no_input(w, |w| branches::shared(w, true)),
        None,
    ),
    ("same_price", |w| waited(w, branches::price, "7"), None),
    (
        "exclusive_end",
        |w| waited(w, branches::price, "7 _ 9"),
        None,
    ),
    ("new_price", |w| waited(w, branches::price, "8"), None),
    ("no_else", |w| no_input(w, branches::gated), None),
    ("three_cases", |w| no_input(w, branches::choose), None),
    ("counter", |w| no_input(w, branches::counter), None),
    ("cancelled", |w| no_input(w, branches::cancelled), None),
    (
        "switch_in_map",
        |w| waited_by_key(w, branches::in_map, NUMBERS),
        None,
    ),
    ("map_in_branch", |w| no_input(w, branches::in_branch), None),
    ("sink", branches::sink, DIVISION),
];

/// The tests of `activity.hgl`.
const ACTIVITY: &[Case] = &[
    ("switches", |w| no_input(w, activity::switches), None),
    ("counts", |w| no_input(w, activity::counts), None),
    (
        "counts_losses",
        |w| no_input(w, activity::counts_losses),
        None,
    ),
    ("asks", |w| no_input(w, activity::asks), None),
    ("swaps", |w| no_input(w, activity::swaps), None),
    ("loses", |w| no_input(w, activity::loses), None),
    ("one_output", |w| no_input(w, activity::one_output), None),
    ("only_once", |w| no_input(w, activity::only_once), None),
    ("alarms", |w| no_input(w, activity::by_alarm), None),
    ("schedules", |w| no_input(w, activity::schedules), None),
    ("late_alarm", |w| no_input(w, activity::late_alarm), None),
    (
        "late_scheduler",
        |w| no_input(w, activity::late_scheduler),
        None,
    ),
    ("in_stop", |w| no_input(w, activity::in_stop), None),
    (
        "in_members",
        |w| waited_by_key(w, activity::in_members, FROM_A),
        None,
    ),
    (
        "behind_a_key",
        |w| no_input(w, activity::behind_a_key),
        None,
    ),
    (
        "members_by_key",
        |w| waited_by_key(w, activity::members_by_key, FROM_A),
        None,
    ),
    (
        "members_begin_anew",
        |w| waited_by_key(w, activity::members_begin_anew, FROM_A),
        None,
    ),
    ("references", |w| no_input(w, activity::references), None),
    (
        "late_reference",
        |w| no_input(w, activity::late_reference),
        None,
    ),
    ("lists", |w| no_input(w, activity::lists), None),
];

/// The tests of `scalar.hgl`.
const SCALAR: &[Case] = &[
    ("control_1000", |w| ticked(w, common::control), None),
    ("chain_1", |w| ticked(w, common::chain::<1>), None),
    ("chain_10", |w| ticked(w, common::chain::<10>), None),
    ("chain_100", |w| ticked(w, common::chain::<100>), None),
    ("stateful_1000", |w| ticked(w, common::stateful), None),
    ("fan_out_1000", |w| ticked(w, common::fan_out), None),
    ("chain_out_10", |w| ticked(w, common::chain_out), None),
    (
        "stateful_out_1000",
        |w| ticked(w, common::stateful_out),
        None,
    ),
];

/// The tests of `timed.hgl`.
const TIMED: &[Case] = &[
    ("idle_1000", |w| ticked(w, idle), None),
    ("slow_3", slow, None),
    ("alarm_and_input", alarm_and_input, None),
    ("wake_at_start", wake_at_start, None),
    ("division_by_zero", division_by_zero, DIVISION),
    ("failure_of_lower_rank", failure_of_lower_rank, DIVISION),
    ("failing_start", failing_start, DIVISION),
];

/// The tests of `keyed.hgl`.
const KEYED: &[Case] = &[
    (
        "control_100",
        |w| *w = checked(one_key(1000, 100), false),
        None,
    ),
    (
        "control_dense_100",
        |w| *w = checked(every_key(1000, 100), false),
        None,
    ),
    ("mapped_1", |w| *w = checked(one_key(1000, 1), true), None),
    (
        "mapped_100",
        |w| *w = checked(one_key(1000, 100), true),
        None,
    ),
    (
        "mapped_5000",
        |w| *w = checked(one_key(1000, 5000), true),
        None,
    ),
    (
        "mapped_dense_100",
        |w| *w = checked(every_key(1000, 100), true),
        None,
    ),
    ("mapped_out_3", mapped_out, None),
    ("tree_8", |w| common::reduce::baseline(w, false), None),
    ("ordered_5", |w| common::reduce::baseline(w, true), None),
];

/// The tests of `keys.hgl`: keys that are no numbers (TYPE-1).
const KEYS: &[Case] = &[
    ("text_keys", text_keys, None),
    ("text_keys_joined", text_keys_joined, None),
    ("struct_keys", struct_keys, None),
];

/// The tests of `children.hgl`.
const CHILDREN: &[Case] = &[
    ("life_5", life, None),
    ("timed_wakes", timed_wakes, None),
    ("soon_in_start", soon_in_start, None),
    ("outer_join", |w| joined(w, Join::Outer), None),
    ("inner_join", |w| joined(w, Join::Inner), None),
    ("disjoint_keys", disjoint_keys, None),
    ("key_without_value", key_without_value, None),
    ("quiet_member", quiet_member, None),
    ("emptied_and_filled", emptied_and_filled, None),
    ("map_in_map", map_in_map, None),
    ("failing_member", failing_member, DIVISION),
];

/// The tests of `waits.hgl`.
const WAITS: &[Case] = &[
    ("book_moved", |w| waited(w, waits::book, "1 2"), None),
    (
        "book_tag_cancelled",
        |w| waited(w, waits::book, "1 _ 3"),
        None,
    ),
    ("book_reset", |w| waited(w, waits::book, "1 _ 5"), None),
    (
        "book_with_input",
        |w| waited(w, waits::book, "1 _ _ 7"),
        None,
    ),
    ("past_scheduler", |w| waited(w, waits::past, "1 -1"), None),
    ("present_scheduler", |w| waited(w, waits::past, "1 0"), None),
    (
        "past_of_alarm",
        |w| waited(w, waits::past_alarm, "1 -1"),
        None,
    ),
    (
        "earliest_stays",
        |w| waited(w, waits::earliest, "5 1 _ 9"),
        None,
    ),
    (
        "earliest_with_input",
        |w| waited(w, waits::earliest, "3 _ _ 4"),
        None,
    ),
    (
        "quiet_in_members",
        |w| waited_by_key(w, waits::quiet_in_members, FROM_A),
        None,
    ),
    (
        "quiet_by_key",
        |w| waited_by_key(w, waits::quiet_by_key, NUMBERS),
        None,
    ),
    (
        "polled_by_key",
        |w| waited_by_key(w, waits::polled_by_key, NUMBERS),
        None,
    ),
    (
        "alarm_by_key",
        |w| waited_by_key(w, waits::alarm_by_key, NUMBERS),
        None,
    ),
];

const REFUSED: Option<&str> = Some("run.bounds");

/// The tests of `given.hgl`. Those whose names begin with `bounds_` have a configuration.
const GIVEN: &[Case] = &[
    (
        "clock_properties",
        |w| waited(w, given::clocked, "1 _ 2"),
        None,
    ),
    (
        "store_in_order",
        |w| stored_sample(w, "_ 7 9 _", "1 2 _ 3"),
        None,
    ),
    (
        "store_wakes_nobody",
        |w| stored_sample(w, "1 7 _ 8", "1 _ 2 _ 3"),
        None,
    ),
    (
        "store_absent",
        |w| waited(w, given::absent, "1 0"),
        Some("value.missing_key"),
    ),
    ("store_in_stop", |w| waited(w, given::two_stops, "7"), None),
    (
        "store_in_stop_fails",
        |w| waited(w, given::two_stops, "7 0"),
        DIVISION,
    ),
    (
        "store_from_wiring",
        |w| waited(w, given::built, "1 2"),
        None,
    ),
    (
        "store_of_members",
        |w| no_input(w, given::stored_by_members),
        None,
    ),
    (
        "wall_clock_in_simulation",
        |w| waited(w, given::wall, "3 -1 _ _ 0 2"),
        None,
    ),
    ("dropped", |w| waited(w, given::drops, "1 0 2"), None),
    ("dropped_once", |w| waited(w, given::drops, "1"), None),
    (
        "dropped_alarm",
        |w| waited(w, given::drops_alarm, "1 0 2"),
        None,
    ),
    (
        "dropped_in_members",
        |w| waited_by_key(w, given::drops_in_members, FROM_A),
        None,
    ),
    ("logged", |w| waited(w, given::logs, "1"), None),
    ("bounds_length", |w| waited(w, given::each, "1 2 _ 4"), None),
    (
        "bounds_start_and_end",
        |w| waited(w, given::each, "1 2 3"),
        None,
    ),
    ("bounds_nothing", |w| waited(w, given::each, "1"), None),
    (
        "bounds_end_before_start",
        |w| waited(w, given::each, "1"),
        None,
    ),
    ("bounds_negative", |w| waited(w, given::each, "1"), None),
    ("bounds_both", refused, Some("run.end_and_length")),
    ("bounds_never", refused, REFUSED),
    ("bounds_forever", refused, REFUSED),
    ("bounds_past_the_end", refused, REFUSED),
    ("bounds_last", |w| waited(w, given::each, "1 2 3"), None),
];

/// CRUN-1: the bounds of a run are checked before its wiring.
fn refused(_: &mut Wiring) {
    unreachable!("a run with these bounds is refused before it is wired");
}

fn stored_sample(wiring: &mut Wiring, x: &str, probe: &str) {
    let made = given::stored_sample(wiring, x, probe);
    wiring.result(made);
}

/// Wires a scalar program that takes no input row.
fn no_input(wiring: &mut Wiring, program: fn(&mut Wiring) -> Wire<i64>) {
    let made = program(wiring);
    wiring.result(made);
}

/// Wires a program of `waits` or of `given` over a row.
fn waited(wiring: &mut Wiring, program: fn(&mut Wiring, &str) -> Wire<i64>, x: &str) {
    let made = program(wiring, x);
    wiring.result(made);
}

/// Wires a program of `waits` that gives a dictionary, whose keys have `names`.
fn waited_by_key(
    wiring: &mut Wiring,
    program: fn(&mut Wiring) -> Wire<Dict<i64, i64>>,
    names: Names,
) {
    let made = program(wiring);
    wiring.node::<Published>(names, (made,));
}

/// Wires a program over the ticks that `n: 1000` gives.
fn ticked(wiring: &mut Wiring, program: Program) {
    let n = 1000;
    let tick = wiring.node::<Counter>(every(1, n), ());
    program(wiring, tick, n);
}

fn row_of(wiring: &mut Wiring, list: List) -> Wire<i64> {
    wiring.node::<Given>(list as i64, ())
}

fn idle(wiring: &mut Wiring, tick: Wire<i64>, _: i64) {
    let made = wiring.node::<Idle>((), (tick,));
    wiring.result(made);
}

fn slow(wiring: &mut Wiring) {
    let made = wiring.node::<Counter>(every(10 * MS, 3), ());
    wiring.result(made);
}

fn alarm_and_input(wiring: &mut Wiring) {
    let x = row_of(wiring, List::Alarm);
    let made = wiring.node::<Alarmed>((), (x,));
    wiring.result(made);
}

fn wake_at_start(wiring: &mut Wiring) {
    let x = row_of(wiring, List::Late);
    let made = wiring.node::<AtStart>((), (x,));
    wiring.result(made);
}

fn division_by_zero(wiring: &mut Wiring) {
    let x = row_of(wiring, List::OneZero);
    let made = wiring.node::<Divides>((), (x,));
    wiring.result(made);
}

/// `pass` is a step by 0.
fn failure_of_lower_rank(wiring: &mut Wiring) {
    let x = row_of(wiring, List::OneZero);
    let passed = common::chained(wiring, x, 1);
    let passed = common::chained(wiring, passed, 1);
    let over = wiring.node::<Over>((), (passed,));
    let y = row_of(wiring, List::Both);
    let divided = wiring.node::<Divides>((), (y,));
    let made = wiring.node::<Sum>((), (over, divided));
    wiring.result(made);
}

fn failing_start(wiring: &mut Wiring) {
    let x = row_of(wiring, List::Late);
    let good = wiring.node::<Hooked>(1, (x,));
    let made = wiring.node::<Hooked>(0, (good,));
    wiring.result(made);
}

fn mapped_out(wiring: &mut Wiring) {
    let source = wiring.node::<Changes>(one_key(5, 3), ());
    let made = keyed::mapped(wiring, source);
    wiring.node::<Published>(NUMBERS, (made,));
}

fn text_keys(wiring: &mut Wiring) {
    let made = keys::text_keys(wiring);
    wiring.node::<PublishedTexts>(NUMBERS, (made,));
}

fn text_keys_joined(wiring: &mut Wiring) {
    let made = keys::text_keys_joined(wiring);
    wiring.node::<PublishedTexts>(NUMBERS, (made,));
}

fn struct_keys(wiring: &mut Wiring) {
    let made = keys::struct_keys(wiring);
    wiring.node::<PublishedDesks>(NUMBERS, (made,));
}

// The programs of `children.hgl`. 1, 2 and 3 stand for the names of the keys, as
// the engine's own tests run these programs with numbers. A list that gives a
// whole dictionary is written as the change that it makes.

/// `map(P, d)`, for a `P` of one node.
fn over<P: Piece<Consts = (), In = (i64,), Out = i64>>(
    wiring: &mut Wiring,
    d: Vec<(Time, Vec<Act>)>,
) {
    let d = dict(wiring, d);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        inner.node::<P>((), (v,))
    });
    wiring.node::<Published>(FROM_A, (made,));
}

/// `map{join}(P, a, b)`, in the same way.
fn over_two<P: Piece<Consts = (), In = (i64, i64), Out = i64>>(
    wiring: &mut Wiring,
    join: Join,
    a: Vec<(Time, Vec<Act>)>,
    b: Vec<(Time, Vec<Act>)>,
) {
    let (a, b) = (dict(wiring, a), dict(wiring, b));
    let made = wiring.map(MAP, join, (a, b), |inner, (a, b)| {
        inner.node::<P>((), (a, b))
    });
    wiring.node::<Published>(FROM_X, (made,));
}

fn life(wiring: &mut Wiring) {
    let d = vec![
        (0, vec![Set(1, 1)]),
        (1, vec![Remove(1), Set(2, 2)]),
        (2, vec![Set(3, 3), Remove(1)]),
        (4, vec![Remove(2), Remove(3), Set(1, 5)]),
    ];
    let d = dict(wiring, d);
    let base = value(wiring, vec![(0, 1), (3, 2)]);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let (key, base) = (inner.key(), inner.outer(base));
        inner.node::<members::Hooked>((), (key, v, base))
    });
    wiring.node::<Published>(FROM_A, (made,));
}

fn timed_wakes(wiring: &mut Wiring) {
    let d = vec![
        (0, vec![Set(1, 1), Set(2, 2)]),
        (2, vec![Remove(1)]),
        (3, vec![Remove(2), Set(1, 4)]),
        (4, vec![Remove(1), Set(2, 6)]),
    ];
    over::<members::Waiter>(wiring, d);
}

fn soon_in_start(wiring: &mut Wiring) {
    let d = vec![(0, vec![Set(1, 1)]), (1, vec![Remove(1), Set(2, 2)])];
    over::<members::Soon>(wiring, d);
}

fn joined(wiring: &mut Wiring, join: Join) {
    let a = vec![
        (0, vec![Set(1, 1), Set(2, 2)]),
        (1, vec![Remove(1)]),
        (3, vec![Set(1, 4)]),
    ];
    let b = vec![
        (0, vec![Set(2, 5)]),
        (1, vec![Set(1, 7), Set(2, 5)]),
        (4, vec![Remove(1)]),
    ];
    over_two::<members::Both>(wiring, join, a, b);
}

fn disjoint_keys(wiring: &mut Wiring) {
    let a = vec![(0, vec![Set(1, 1)]), (2, vec![Set(1, 2)])];
    let b = vec![(1, vec![Set(2, 2)]), (2, vec![Remove(2), Set(1, 3)])];
    over_two::<members::Pair>(wiring, Join::Inner, a, b);
}

fn key_without_value(wiring: &mut Wiring) {
    let a = vec![(0, vec![Set(1, 1)])];
    let b = vec![(0, vec![Set(2, 2)]), (1, vec![Remove(2), Set(3, 1)])];
    over_two::<members::Lone>(wiring, Join::Outer, a, b);
}

fn quiet_member(wiring: &mut Wiring) {
    let d = vec![
        (0, vec![Set(1, 1), Set(2, 20)]),
        (1, vec![Set(1, 30), Remove(2)]),
        (2, vec![Remove(1), Set(2, 3)]),
    ];
    over::<members::Silent>(wiring, d);
}

fn emptied_and_filled(wiring: &mut Wiring) {
    let d = vec![
        (0, vec![Set(1, 1), Set(2, 2)]),
        (1, vec![Set(2, 5)]),
        (2, vec![Clear]),
        (3, vec![Set(1, 3)]),
    ];
    over::<members::Count>(wiring, d);
}

/// A row is written as a number: its last digit is the entry of `a`, the one
/// before that of `b`.
fn map_in_map(wiring: &mut Wiring) {
    let numbers = vec![
        (0, vec![Set(1, 21)]),
        (1, vec![Remove(1), Set(2, 3)]),
        (2, vec![Remove(1)]),
        (3, vec![Remove(2), Set(1, 1)]),
    ];
    let numbers = dict(wiring, numbers);
    let d = rows(wiring, numbers);
    let base = value(wiring, vec![(0, 1)]);
    let made = wiring.map(OUTER, Join::Inner, (d,), |inner, (row,)| {
        let base = inner.outer(base);
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            let base = inner.outer(base);
            inner.node::<members::Cell>((), (v, base))
        })
    });
    wiring.node::<PublishedRows>(ROWS, (made,));
}

fn failing_member(wiring: &mut Wiring) {
    let d = vec![(0, vec![Set(1, 1)]), (1, vec![Set(2, 0), Set(1, 3)])];
    over::<members::Div>(wiring, d);
}

stored! {
    /// The keys of a dictionary, and of those in its entries, as the program
    /// has them: the letter that stands for 0, or `NUMBER` for a number.
    struct Names { keys: i64, inner: i64 }
}
const NUMBER: i64 = 0;
const NUMBERS: Names = names(NUMBER, NUMBER);
/// 1 is `a`.
const FROM_A: Names = names(b'a' as i64 - 1, NUMBER);
/// 1 is `x`.
const FROM_X: Names = names(b'x' as i64 - 1, NUMBER);
/// The same, and in a row 0 is `a`.
const ROWS: Names = names(b'x' as i64 - 1, b'a' as i64);

const fn names(keys: i64, inner: i64) -> Names {
    Names { keys, inner }
}

/// A type of key whose text a record has.
trait Name: Key {
    /// The type as the program has it, for keys named from `zero`.
    fn type_of(zero: i64) -> &'static str;
    /// The text of a key.
    fn name(&self, zero: i64) -> String;
}

/// A number, or the letter that it stands for.
impl Name for i64 {
    fn type_of(zero: i64) -> &'static str {
        if zero == NUMBER { "i64" } else { "str" }
    }

    fn name(&self, zero: i64) -> String {
        if zero == NUMBER {
            return self.to_string();
        }
        let letter = u8::try_from(zero + self).expect("a letter");
        format!("\"{}\"", char::from(letter))
    }
}

impl Name for Str {
    fn type_of(_: i64) -> &'static str {
        "str"
    }

    fn name(&self, _: i64) -> String {
        let mut text = String::new();
        self.write_text(&mut text, true);
        text
    }
}

/// A record names a struct with its module, which FMT-5 leaves out.
impl Name for Desk {
    fn type_of(_: i64) -> &'static str {
        "bench.keys::Desk"
    }

    fn name(&self, _: i64) -> String {
        format!("bench.keys::{}", self.text())
    }
}

/// A type whose text a record has (`docs/architecture/runner.md`).
trait Text: Stored + Sized {
    fn type_of(names: &Names) -> String;
    /// The change of this cycle.
    fn delta(input: In<'_, Self>, names: &Names) -> String;
    /// All that is there.
    fn held(input: In<'_, Self>, names: &Names) -> String;
}

impl Text for i64 {
    fn type_of(_: &Names) -> String {
        "i64".to_owned()
    }
    fn delta(input: In<'_, i64>, names: &Names) -> String {
        Self::held(input, names)
    }
    fn held(input: In<'_, i64>, _: &Names) -> String {
        input.value().expect("it has a value").to_string()
    }
}

/// `[..]`, in the order of the texts.
fn listed(texts: impl Iterator<Item = String>) -> String {
    let mut texts: Vec<_> = texts.collect();
    texts.sort_unstable();
    format!("[{}]", texts.join(", "))
}

impl<K: Name, V: Text> Text for Dict<K, V> {
    fn type_of(names: &Names) -> String {
        let key = K::type_of(names.keys);
        format!("dict<{key}, {}>", V::type_of(&names_inside(names)))
    }

    fn delta(input: In<'_, Self>, names: &Names) -> String {
        let (inside, of) = (names_inside(names), Self::type_of(names));
        let updated = input.updated().map(|(key, entry)| {
            let entry = V::delta(entry, &inside);
            format!("{}: {entry}", key.name(names.keys))
        });
        let removed = input.removed().map(|key| key.name(names.keys));
        let (updated, removed) = (listed(updated), listed(removed));
        format!("delta<{of}>(updated: {updated}, removed: {removed})")
    }

    fn held(input: In<'_, Self>, names: &Names) -> String {
        let inside = names_inside(names);
        listed(input.keys().filter_map(|key| {
            let entry = input.get(key.clone()).filter(|entry| entry.valid())?;
            let entry = V::held(entry, &inside);
            Some(format!("{}: {entry}", key.name(names.keys)))
        }))
    }
}

/// The names in the entries.
fn names_inside(names: &Names) -> Names {
    self::names(names.inner, NUMBER)
}

thread_local! {
    /// The texts that a [`Published`] wrote in this cycle.
    static PUBLISHED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Writes a node that records the dictionary a program gives, as core's `record`
/// does on hgraph: it reads it as any node does. So there is no cell where the
/// node that gives the dictionary fails, as that wakes no reader.
macro_rules! published {
    ($name:ident, $of:ty) => {
        stored! {
            struct $name {}
        }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc("published", 100);
            const SINK: bool = true;
            type Consts = Names;
            type In = ($of,);
            type Out = ();

            fn init(_: &Names) -> Result<Self, Fault> {
                Ok($name {})
            }

            fn run(
                &mut self,
                names: &Names,
                (made,): (In<'_, $of>,),
                _: &mut Out<'_, ()>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                if made.modified() {
                    let (delta, held) = (Text::delta(made, names), Text::held(made, names));
                    let text = format!("{delta}, holding {held}");
                    PUBLISHED.with_borrow_mut(|texts| texts.push(text));
                }
                Ok(())
            }
        }
    };
}
published!(Published, Dict<i64, i64>);
published!(PublishedTexts, Dict<Str, i64>);
published!(PublishedDesks, Dict<Desk, i64>);
published!(PublishedRows, Dict<i64, Dict<i64, i64>>);

/// The configuration of the run in a test's line, where it gives one:
/// `eval{start: latest_end - 2us, length: 2us}`.
fn configured(line: &str) -> Option<RunConfig> {
    let (_, rest) = line.split_once("eval{")?;
    let (fields, _) = rest.split_once('}').expect("it ends");
    let mut config = RunConfig::default();
    for field in fields.split(", ") {
        let (name, value) = field.split_once(": ").expect("a field has a value");
        let field = match name {
            "start" => &mut config.start,
            "end" => &mut config.end,
            "length" => &mut config.length,
            _ => panic!("a run has no {name} here"),
        };
        *field = Some(time_of(value));
    }
    Some(config)
}

/// The value of a time or a duration, as those lines write them.
fn time_of(text: &str) -> Time {
    if let Some((from, less)) = text.split_once(" - ") {
        return time_of(from) - time_of(less);
    }
    match text {
        "never" => 0,
        "forever" => FOREVER,
        "latest_end" => FOREVER - 1,
        "@2026-01-05T09:29:00Z" => given::OPENING - 60_000_000,
        "@2026-01-05T09:30:00Z" => given::OPENING,
        "@2026-01-05T09:30:00.000002Z" => given::OPENING + 2,
        _ => {
            let micros = text.strip_suffix("us").and_then(|text| text.parse().ok());
            micros.unwrap_or_else(|| panic!("a time in us, and not {text}"))
        }
    }
}

/// What [`simulate`] does, for a run with a configuration, whose clock is a script. It
/// gives the code of the failure. The graph is wired once the configuration is right.
fn simulate_in(
    config: RunConfig,
    wired: impl FnOnce() -> Arc<Plan>,
    mut cycled: impl FnMut(Time, &Run),
) -> Result<(), &'static str> {
    let clock = Script::default();
    clock.times().steps = 1;
    let given = Simulated::simulation().clock(clock);
    let bounds = config.bounds(&given).map_err(|failure| failure.code)?;
    let plan = &wired();
    let code = |failed: Failures| failed.first.code;
    let mut run = Run::start_with(plan, bounds, given).map_err(code)?;
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        let done = run.cycle(now);
        cycled(now - bounds.start, &run);
        done.map_err(code)?;
    }
    run.end().map_err(|failed| failed.code)
}

/// Writes the record of the tests of a module.
fn record(name: &str, cases: &[Case], record: &mut String) {
    let source = fs::read_to_string(baseline().join(format!("{name}.hgl"))).unwrap();
    for (test, wire, raises) in cases {
        // Each test is on one line, that of its `eval`.
        let start = format!("test {test} {{");
        let mut lines = source.lines().zip(1..);
        let (text, line) = lines
            .find(|(text, _)| text.starts_with(&start))
            .unwrap_or_else(|| panic!("{name}.hgl has no test {test}"));
        writeln!(record, "test bench.{name}::{test}\neval {line}").unwrap();
        let wired = || {
            let mut wiring = Wiring::new();
            wire(&mut wiring);
            Arc::new(wiring.plan())
        };
        let cycled = |time: Time, run: &Run| {
            for text in published::<i64>(run).into_iter().chain(PUBLISHED.take()) {
                writeln!(record, "cell {time} {}", escaped(&text)).unwrap();
            }
        };
        // A node of `given` may read the clock, and that is no computer's here.
        let config = configured(text).or((name == "given").then(RunConfig::default));
        let ended = match config {
            Some(config) => simulate_in(config, wired, cycled),
            None => simulate(&wired(), cycled).map_err(|failed| failed.first.code),
        };
        let code = ended.err();
        match code {
            Some(code) => writeln!(record, "broke {code}").unwrap(),
            None => record.push_str("ended\n"),
        }
        if code == *raises {
            record.push_str("passed\n");
        } else {
            writeln!(record, "failed {line}").unwrap();
        }
    }
}

/// The engine's record of every program.
fn engines_record() -> String {
    let mut made = "target hgl-rust\n".to_owned();
    for (name, cases) in MODULES {
        record(name, cases, &mut made);
    }
    made
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn baseline() -> PathBuf {
    workspace().join("runtime/rust/tests/baseline")
}

/// The `hgl_build_tool` to run: see [`tool_of`].
fn tool() -> PathBuf {
    let program = std::env::current_exe().expect("the test program's path");
    tool_of(&program, Path::new(env!("CARGO_BIN_EXE_hgl_build_tool")))
}

/// The tool in the directory above that of the test program `program`, or
/// `built`, Cargo's path of it, where there is none.
///
/// Packed test programs (`recipe.toml`) have theirs there, with the paths in it
/// made those of the tester. The one at `built` is then the builder's: it may
/// still be on the host, but it reads its lists at a path that is not there.
fn tool_of(program: &Path, built: &Path) -> PathBuf {
    let above = program.parent().and_then(Path::parent);
    above
        .map(|above| above.join(format!("hgl_build_tool{EXE_SUFFIX}")))
        .filter(|packed| packed.is_file())
        .unwrap_or_else(|| built.to_path_buf())
}

/// Compares hgraph's record with `record`, kept as `name`: the exit status and
/// what was said.
fn compared(name: &str, record: &str) -> (Option<i32>, String) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, record).unwrap();
    let accepted = workspace().join("crates/hgl_hgraph/ci/accepted_differences.toml");
    let output = Command::new(tool())
        .arg("compare-records")
        .args([&baseline().join("hgraph.txt"), &path])
        .arg("--accepted")
        .arg(accepted)
        .output()
        .expect("the tool runs");
    let said = [output.stdout, output.stderr].concat();
    (
        output.status.code(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}

/// Compare every program with the kept HGraph record.
#[test]
fn the_engine_publishes_what_hgraph_does() {
    let (status, said) = compared("baseline.txt", &engines_record());
    assert_eq!(status, Some(0), "left is hgraph, right the engine\n{said}");
    let ran: usize = MODULES.iter().map(|(_, cases)| cases.len()).sum();
    assert_eq!(ran, 124);
    let counts = format!(
        "tests: {ran} compared, 0 different, 0 only on the left, 0 only on the right, \
         0 accepted, 0 pending"
    );
    assert_eq!(said.trim_end(), counts);
}

/// FMT-6. A text in a cell is quoted as a value is, and the cell then has its own
/// escapes, as core's `record` writes it.
#[test]
fn a_key_in_a_cell_is_escaped_as_text_and_as_a_cell() {
    let city = Str::from("a\nb\\c\"d");
    assert_eq!(escaped(&city.name(NUMBER)), r#""a\\nb\\\\c\\"d""#);
    let desk = Desk { city, floor: 1 };
    let expected = r#"bench.keys::Desk(city: "a\\nb\\\\c\\"d", floor: 1)"#;
    assert_eq!(escaped(&desk.name(NUMBER)), expected);
}

/// The engine's own tests write the configurations of `given.hgl` by hand.
#[test]
fn the_configurations_are_those_of_the_program() {
    let source = fs::read_to_string(baseline().join("given.hgl")).unwrap();
    let lines = source
        .lines()
        .filter(|line| line.starts_with("test bounds_"));
    let mut configs: Vec<_> = lines
        .map(|line| (line.split(' ').nth(1).unwrap(), configured(line).unwrap()))
        .collect();
    let mut by_hand = given::BOUNDS.map(|(name, config, ..)| (name, config));
    configs.sort_by_key(|config| config.0);
    by_hand.sort_by_key(|config| config.0);
    assert_eq!(configs, by_hand);
}

/// The comparison sees one wrong value and one wrong time.
#[test]
fn a_changed_cell_is_named_with_its_test_line_and_time() {
    let record = engines_record();
    for (name, cell, wrong, test, time) in [
        (
            "wrong_value.txt",
            "cell 7 52\n",
            "cell 7 53\n",
            "bench.scalar::chain_out_10",
            7,
        ),
        (
            "wrong_time.txt",
            "cell 20000 2\n",
            "cell 20001 2\n",
            "bench.timed::slow_3",
            20_000,
        ),
    ] {
        assert_eq!(record.matches(cell).count(), 1, "{cell}");
        let start = record.find(&format!("test {test}\n")).expect("it ran");
        let line = record[start..].lines().nth(1).expect("it has a run");
        let line = line.strip_prefix("eval ").expect("a run has a line");
        let (status, said) = compared(name, &record.replace(cell, wrong));
        assert_eq!(status, Some(1), "{said}");
        let named =
            format!("{test}: line {line}, at {time}us\n    left:  {cell}    right: {wrong}tests: ");
        assert!(said.starts_with(&named), "{said}");
    }
}

/// The packed tool goes before the builder's, also where both are there.
#[test]
fn the_tool_above_the_program_goes_before_cargos() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("baseline_tool");
    // Left over from an earlier run, perhaps.
    fs::remove_dir_all(&root).ok();
    let name = format!("hgl_build_tool{EXE_SUFFIX}");
    let (packed, built) = (root.join("packed"), root.join("built"));
    for directory in [&packed.join("tests"), &built] {
        fs::create_dir_all(directory).unwrap();
    }
    let program = packed.join("tests/baseline");
    let (packed, built) = (packed.join(&name), built.join(&name));
    fs::write(&built, "").unwrap();
    assert_eq!(tool_of(&program, &built), built);
    fs::write(&packed, "").unwrap();
    assert_eq!(tool_of(&program, &built), packed);
}
