//! Nodes that switch their inputs on and off as they run (TIME-3, TIME-9): the programs
//! of `activity.hgl`, core's cases of `input_activity.hgl`, and those near it. Random
//! ones are in `activity_model`.
//!
//! A row is a text as in [`refs`](super::refs). The key `"a"` is 1 here, and `"b"` is 2,
//! and `true` is 1. What a case gives as a text is a number here, which its node
//! explains.
//!
//! A handler of an input runs only where an active input woke the node. One of an alarm
//! runs only where none did, and one of a scheduler wherever its wake is due (TIME-11).
//!
//! The engine's own tests run them too, with walks that are left in the middle.

use hgl_engine::{
    Activity, Alarm, Cx, Dict, Fault, Feed, In, Join, Named, NodeDesc, Out, Parts, Piece, Place,
    Ref, Scheduler, Time, Timer, Wire, Wiring, stored,
};

use super::members::Act::{Remove, Set};
use super::members::{Act, Clears, MAP};
use super::refs::{Item, Pick, keyed, row};
use super::waits::{ran, waits};

/// A node of these programs.
pub(super) const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "activity.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

/// Writes a node that switches the inputs of a set.
macro_rules! switching {
    (
        $(#[$doc:meta])*
        $name:ident, $line:literal, $switched:literal, { $($field:ident: $of:ty = $init:expr),* },
        ($($input:ident: $in:ty),*) -> $result:ty,
        |$own:ident, $out:ident, $cx:ident| $body:block
        $($more:tt)*
    ) => {
        node! {
            $(#[$doc])*
            $name, $line, { activity: Activity = Activity::new() $(, $field: $of = $init)* },
            ($($input: $in),*) -> $result,
            |$own, $out, $cx| $body
            const SWITCHED: u64 = $switched;

            fn activity(&mut self) -> Option<&mut Activity> {
                Some(&mut self.activity)
            }

            $($more)*
        }
    };
}

/// The same with a timer, its field `timer`, and with a `start`.
macro_rules! switching_timed {
    (
        $(#[$doc:meta])*
        $name:ident, $line:literal, $switched:literal,
        $kind:ident { $($field:ident: $of:ty = $init:expr),* },
        ($($input:ident: $in:ty),*) -> $result:ty,
        start |$timer:ident, $start:ident| $starts:block,
        |$own:ident, $out:ident, $cx:ident| $body:block
        $($more:tt)*
    ) => {
        timed! {
            $(#[$doc])*
            $name, $line, $kind { activity: Activity = Activity::new() $(, $field: $of = $init)* },
            ($($input: $in),*) -> $result,
            start |$timer, $start| $starts,
            |$own, $out, $cx| $body
            const SWITCHED: u64 = $switched;

            fn activity(&mut self) -> Option<&mut Activity> {
                Some(&mut self.activity)
            }

            $($more)*
        }
    };
}

/// `if on { activate(x) } else { passivate(x) }`
fn switch(activity: &mut Activity, on: In<'_, i64>, input: u32) {
    match on.value() {
        Some(0) => activity.passivate(input),
        Some(_) => activity.activate(input),
        None => {}
    }
}

// --- The nodes of `activity.hgl` ---

switching! {
    /// What arrived while `x` was passive is read at the next wake.
    Switched, 1, 0b10, {},
    (on: i64, x: i64) -> i64,
    |own, out, _cx| {
        if let (true, Some(x)) = (on.valid(), x.value()) {
            if on.modified() {
                switch(&mut own.activity, on, 1);
            }
            out.write(*x);
        }
    }
}

switching! {
    /// A tick of a passive input counts where another one wakes the node.
    Counted, 2, 0b10, { n: i64 = 0 },
    (on: i64, x: i64, probe: i64) -> i64,
    |own, out, _cx| {
        if on.modified() {
            switch(&mut own.activity, on, 1);
        }
        own.n += i64::from(x.modified());
        if probe.modified() {
            out.write(own.n * 10 + i64::from(x.valid()));
        }
    }
}

switching! {
    /// Which of three handlers takes it: 1 active and ticked, 2 ticked, 3 the probe.
    Asked, 3, 0b10, {},
    (on: i64, x: i64, probe: i64) -> i64,
    |own, out, _cx| {
        if on.modified() {
            switch(&mut own.activity, on, 1);
        }
        if x.modified() {
            out.write(if own.activity.is_active(1) { 1 } else { 2 });
        } else if probe.modified() {
            out.write(3);
        }
    }
}

switching! {
    /// Only `x` is subscribed to. From its first tick on only `wake` is.
    Swapped, 4, 0b11, {},
    (x: i64, _wake: i64) -> i64,
    |own, out, _cx| {
        if let Some(value) = x.value() && x.modified() {
            own.activity.activate(1);
            own.activity.passivate(0);
            out.write(*value);
        }
    }
    const PASSIVE: u64 = 0b10;
}

switching! {
    /// A loss wakes only while `x` is active, and is not told later.
    Losses, 5, 0b10, { n: i64 = 0 },
    (on: i64, x: i64) -> i64,
    |own, out, _cx| {
        own.n += 1;
        if on.modified() {
            switch(&mut own.activity, on, 1);
        }
        out.write(own.n * 10 + i64::from(x.valid()));
    }
}

switching! {
    /// Two inputs of one output, one of them passivated.
    Twice, 6, 0b01, {},
    (a: i64, b: i64) -> i64,
    |own, out, _cx| {
        let (Some(left), Some(right)) = (a.value(), b.value()) else { return Ok(()) };
        if a.modified() {
            own.activity.passivate(0);
            out.write(left * 10 + right);
        } else if b.modified() {
            out.write(-right);
        }
    }
}

switching! {
    /// It switches its only input off, and never runs again.
    Once, 7, 0b1, {},
    (x: i64) -> i64,
    |own, out, _cx| {
        if let Some(x) = x.value() {
            own.activity.passivate(0);
            out.write(*x);
        }
    }
}

switching_timed! {
    /// 100 for a wake of the timer, 1 for one of `x`. A passive tick is no wake.
    ByAlarm, 8, 0b1, Alarm {},
    (x: i64) -> i64,
    start |timer, cx| { timer.after(1, cx, Self::DESC.at)?; },
    |own, out, cx| {
        let value = x.value().copied();
        if own.timer.is_due() && !own.activity.input_woke() {
            own.timer.after(2, cx, Self::DESC.at)?;
            if value == Some(2) {
                own.activity.activate(0);
            }
            out.write(100 + value.unwrap_or(0));
        } else if let Some(value) = value && x.modified() && own.activity.input_woke() {
            if value < 3 {
                own.activity.passivate(0);
            }
            out.write(value);
        }
    }
}

switching_timed! {
    /// The same with a scheduler, whose wake and a tick are both seen.
    ByScheduler, 9, 0b1, Scheduler { n: i64 = 0 },
    (x: i64) -> i64,
    start |timer, cx| { timer.after(1, None, false, cx, Self::DESC.at)?; },
    |own, out, cx| {
        let scheduled = own.timer.is_scheduled_now();
        if scheduled {
            own.n += 100;
            if own.n < 700 {
                own.timer.after(1, None, false, cx, Self::DESC.at)?;
            }
        }
        if let Some(value) = x.value() && x.modified() && own.activity.input_woke() {
            if *value < 3 {
                own.activity.passivate(0);
            }
            out.write(own.n + value);
        } else if scheduled {
            if x.value() == Some(&4) {
                own.activity.activate(0);
            }
            out.write(-own.n);
        }
    }
}

switching_timed! {
    /// Active by hand from the first wake on. 10 where the wake is still the timer's
    /// after that.
    Late, 10, 0b1, Alarm { n: i64 = 0 },
    (x: i64) -> i64,
    start |timer, cx| { timer.after(1, cx, Self::DESC.at)?; },
    |own, out, cx| {
        if own.activity.input_woke() {
            return Ok(());
        }
        own.activity.activate(0);
        own.n += 1;
        if own.n < 5 {
            own.timer.after(1, cx, Self::DESC.at)?;
        }
        let scheduled = own.timer.is_due() && !own.activity.input_woke();
        out.write(10 * i64::from(scheduled) + i64::from(x.modified()));
    }
    const PASSIVE: u64 = 1;
}

switching_timed! {
    /// The same with a scheduler.
    LateScheduler, 11, 0b1, Scheduler { n: i64 = 0 },
    (x: i64) -> i64,
    start |timer, cx| { timer.after(1, None, false, cx, Self::DESC.at)?; },
    |own, out, cx| {
        if !own.timer.is_scheduled_now() {
            return Ok(());
        }
        own.activity.activate(0);
        own.n += 1;
        if own.n < 5 {
            own.timer.after(1, None, false, cx, Self::DESC.at)?;
        }
        let scheduled = own.timer.is_scheduled_now();
        out.write(10 * i64::from(scheduled) + i64::from(x.modified()));
    }
    const PASSIVE: u64 = 1;
}

node! {
    /// In `stop` every input is passive (TIME-5): it fails there where one is not. It
    /// switches none, and only asks.
    Stops, 12, { activity: Activity = Activity::new() },
    (x: i64) -> i64,
    |own, out, _cx| {
        assert!(own.activity.is_active(0), "it is active until the end");
        if let Some(x) = x.value() {
            out.write(*x);
        }
    }
    const STOPS: bool = true;

    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }

    fn stop(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if self.activity.is_active(0) || self.activity.input_woke() {
            return Err(Fault::new("test.active", Self::DESC.at));
        }
        Ok(())
    }
}

switching! {
    /// Reads the last quote at a trade, and listens to quotes for one tick after it.
    Trades, 13, 0b10, {},
    (trade: i64, quote: i64) -> i64,
    |own, out, _cx| {
        let (Some(at), Some(price)) = (trade.value(), quote.value()) else { return Ok(()) };
        if trade.modified() {
            own.activity.activate(1);
            out.write(at * 100 + price);
        } else if quote.modified() {
            own.activity.passivate(1);
            out.write(-price);
        }
    }
}

switching! {
    /// What is switched is whether another reference wakes the node. It also runs where
    /// it has no reference yet (TIME-10), and then names nothing.
    Held, 14, 0b10, {},
    (on: i64, r: Named<i64>) -> Ref<i64>,
    |own, out, _cx| {
        if on.valid() {
            if on.modified() {
                switch(&mut own.activity, on, 1);
            }
            out.name(r.get());
        }
    }
}

switching! {
    /// A list built of two connections is one input.
    Total, 15, 0b10, {},
    (on: i64, xs: Parts<i64, 2>) -> i64,
    |own, out, _cx| {
        if let (true, [Some(a), Some(b)]) = (on.valid(), xs.map(|x| x.value())) {
            if on.modified() {
                switch(&mut own.activity, on, 1);
            }
            out.write(a + b);
        }
    }
}

// --- The programs of `activity.hgl`, with the inputs of its tests ---

/// `if x == 0 { invalidate(out) } else { return x }`
fn produced(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    let x = row(wiring, x);
    wiring.node::<Clears>((), (x,))
}

/// A node over two rows, and one over three.
fn two<P>(wiring: &mut Wiring, rows: [&str; 2]) -> Wire<i64>
where
    P: Piece<Consts = (), In = (i64, i64), Out = i64>,
{
    let [a, b] = rows.map(|cells| row(wiring, cells));
    wiring.node::<P>((), (a, b))
}

fn three<P>(wiring: &mut Wiring, rows: [&str; 3]) -> Wire<i64>
where
    P: Piece<Consts = (), In = (i64, i64, i64), Out = i64>,
{
    let [a, b, c] = rows.map(|cells| row(wiring, cells));
    wiring.node::<P>((), (a, b, c))
}

/// A node of one input over a row.
fn over<P: Piece<Consts = (), In = (i64,), Out = i64>>(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    let x = row(wiring, x);
    wiring.node::<P>((), (x,))
}

/// It is passive for the tick at 2.
pub fn switches(wiring: &mut Wiring) -> Wire<i64> {
    two::<Switched>(wiring, ["1 0 _ 1 _", "10 _ 20 _ 30"])
}

/// It counts the ticks that another input lets it see.
pub fn counts(wiring: &mut Wiring) -> Wire<i64> {
    let rows = ["1 0 _ _ _ 1 _", "10 _ 20 _ 30 _ 40", "1 1 _ 1 1 1 1"];
    three::<Counted>(wiring, rows)
}

/// The same where the value is lost while it is passive.
pub fn counts_losses(wiring: &mut Wiring) -> Wire<i64> {
    let (on, probe) = (row(wiring, "1 0 _ _ 1"), row(wiring, "1 1 _ 1 1 _ _ 1"));
    let x = produced(wiring, "7 _ 0 _ _ 9 0 _");
    wiring.node::<Counted>((), (on, x, probe))
}

/// A handler that asks `is_active`, and one that does not.
pub fn asks(wiring: &mut Wiring) -> Wire<i64> {
    let rows = ["1 0 _ _ _ 1 _", "10 _ 20 _ 30 _ 40", "1 1 _ 1 1 1 _"];
    three::<Asked>(wiring, rows)
}

/// One input takes the place of the other.
pub fn swaps(wiring: &mut Wiring) -> Wire<i64> {
    two::<Swapped>(wiring, ["1 _ 2 3 4", "_ 10 20 _ 40"])
}

/// A loss while it is active, and one while it is passive.
pub fn loses(wiring: &mut Wiring) -> Wire<i64> {
    let on = row(wiring, "1 _ _ 0 _ _ 1 _ _");
    let x = produced(wiring, "7 0 8 _ 0 _ _ 9 0");
    wiring.node::<Losses>((), (on, x))
}

/// One output is both inputs of the node.
pub fn one_output(wiring: &mut Wiring) -> Wire<i64> {
    let x = row(wiring, "1 2 _ 3");
    wiring.node::<Twice>((), (x, x))
}

/// It passivates its only input.
pub fn only_once(wiring: &mut Wiring) -> Wire<i64> {
    over::<Once>(wiring, "1 2 3")
}

/// The test `alarms`: an alarm beside a passive tick, and beside an active one.
pub fn by_alarm(wiring: &mut Wiring) -> Wire<i64> {
    over::<ByAlarm>(wiring, "1 2 _ 3 4 5 _ 1 2")
}

/// The same with a scheduler.
pub fn schedules(wiring: &mut Wiring) -> Wire<i64> {
    over::<ByScheduler>(wiring, "1 2 4 5 _ 6")
}

/// It activates an input that is passive by declaration, with an alarm.
pub fn late_alarm(wiring: &mut Wiring) -> Wire<i64> {
    over::<Late>(wiring, "_ 5 _ 7")
}

/// The same with a scheduler.
pub fn late_scheduler(wiring: &mut Wiring) -> Wire<i64> {
    over::<LateScheduler>(wiring, "_ 5 _ 7 _ 0")
}

/// It asks in `stop` whether its input is active.
pub fn in_stop(wiring: &mut Wiring) -> Wire<i64> {
    over::<Stops>(wiring, "1 2")
}

/// Each member switches the quote from around, for itself alone.
pub fn in_members(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let d: [&[Act]; 8] = [
        &[Set(1, 1), Set(2, 2)],
        &[],
        &[],
        &[Set(1, 3)],
        &[],
        &[Remove(1)],
        &[],
        &[Set(1, 4)],
    ];
    let (d, quote) = (keyed(wiring, &d), row(wiring, "_ 5 6 _ 7 8 _ 9 10 11"));
    // SVC-4. Same hgraph record through the shared feed connection.
    let quotes = Feed::post(quote);
    wiring.map(MAP, Join::Inner, (d,), |inner, (trade,)| {
        let quote = quotes.in_member(inner).read();
        inner.node::<Trades>((), (trade, quote))
    })
}

/// It switches the entry of a key that changes.
pub fn behind_a_key(wiring: &mut Wiring) -> Wire<i64> {
    let d: [&[Act]; 8] = [
        &[Set(1, 1), Set(2, 2)],
        &[],
        &[Set(1, 3)],
        &[Set(2, 4)],
        &[],
        &[],
        &[Set(2, 5)],
        &[Remove(2)],
    ];
    let (d, key) = (keyed(wiring, &d), row(wiring, "1 _ _ _ 2"));
    let (on, x) = (row(wiring, "1 0 _ _ _ 1"), wiring.select(d, key));
    wiring.node::<Switched>((), (on, x))
}

/// Each member switches the entry of its own key.
pub fn members_by_key(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let who: [&[Act]; 8] = [
        &[Set(1, 1), Set(2, 1)],
        &[Set(1, 0)],
        &[],
        &[],
        &[Remove(2)],
        &[Set(1, 1)],
        &[],
        &[Set(2, 1)],
    ];
    let d: [&[Act]; 7] = [
        &[Set(1, 1), Set(2, 2)],
        &[],
        &[Set(1, 3), Set(2, 4)],
        &[Set(1, 5)],
        &[Set(2, 6)],
        &[],
        &[Set(1, 7)],
    ];
    let (who, d) = (keyed(wiring, &who), keyed(wiring, &d));
    // SVC-37. The hgraph record for d[key] also measures subscription delivery.
    let (result, _) = wiring.subscription(d, |wiring, prices| {
        wiring.map(MAP, Join::Inner, (who,), |inner, (on,)| {
            let key = inner.key();
            let x = prices.in_member(inner).call(inner, key);
            inner.node::<Switched>((), (on, x))
        })
    });
    result
}

/// A member whose key comes back hears its input again.
pub fn members_begin_anew(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let d: [&[Act]; 5] = [
        &[Set(1, 1), Set(2, 1)],
        &[Set(1, 2)],
        &[Remove(1)],
        &[Set(1, 3), Set(2, 3)],
        &[Set(1, 4)],
    ];
    let d = keyed(wiring, &d);
    wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
        inner.node::<Once>((), (x,))
    })
}

/// `relayed(on, first, a, b)`
fn relayed(wiring: &mut Wiring, rows: [&str; 4]) -> Wire<i64> {
    let [on, first, a, b] = rows.map(|cells| row(wiring, cells));
    let picked = wiring.node::<Pick>((), (first, b, a));
    let picked = wiring.follow(picked);
    let held = wiring.node::<Held>((), (on, picked));
    let held = wiring.follow(held);
    wiring.node::<Item>((), (held,))
}

/// It switches whether another reference wakes it.
pub fn references(wiring: &mut Wiring) -> Wire<i64> {
    relayed(wiring, ["1 0 _ _ 1 _", "1 _ 0 _ _ 1", "1 _ _ 5", "2 _ _ 6"])
}

/// It passivates the reference before there is one.
pub fn late_reference(wiring: &mut Wiring) -> Wire<i64> {
    relayed(wiring, ["0 _ _ 1", "_ 1 _ _", "7 _ 8 _", "2 _ _ _"])
}

/// It switches a list of two connections as one.
pub fn lists(wiring: &mut Wiring) -> Wire<i64> {
    let rows = ["1 0 _ _ 1 _", "1 _ 2 _ _ 5", "10 _ _ 20"];
    let [on, a, b] = rows.map(|cells| row(wiring, cells));
    wiring.node::<Total>((), (on, [a, b]))
}

/// A program that gives a value: its name in `activity.hgl`, its row, and its cycles.
pub type Valued = (
    &'static str,
    fn(&mut Wiring) -> Wire<i64>,
    &'static str,
    &'static [Time],
);

/// The programs of `activity.hgl` that give a value, and what hgraph gives.
pub const VALUED: [Valued; 17] = [
    ("switches", switches, "10 10 _ 20 30", &[0, 1, 2, 3, 4]),
    (
        "counts",
        counts,
        "11 11 _ 11 21 21 31",
        &[0, 1, 2, 3, 4, 5, 6],
    ),
    (
        "counts_losses",
        counts_losses,
        "11 11 _ 10 10 _ _ 20",
        &[0, 1, 2, 3, 4, 5, 6, 7],
    ),
    ("asks", asks, "1 3 _ 3 2 3 1", &[0, 1, 2, 3, 4, 5, 6]),
    ("swaps", swaps, "1 _ 2 _ 4", &[0, 1, 2, 3, 4]),
    (
        "loses",
        loses,
        "11 20 31 41 _ _ 50 61 70",
        &[0, 1, 2, 3, 4, 6, 7, 8],
    ),
    ("one_output", one_output, "11 22 _ 33", &[0, 1, 3]),
    ("only_once", only_once, "1", &[0, 1, 2]),
    (
        "alarms",
        by_alarm,
        "1 102 _ 3 4 5 _ 1",
        &[0, 1, 3, 4, 5, 7, 8],
    ),
    (
        "schedules",
        schedules,
        "1 -100 -200 305 -400 506 -600 -700",
        &[0, 1, 2, 3, 4, 5, 6, 7],
    ),
    ("late_alarm", late_alarm, "_ 11 10", &[1, 2, 3]),
    (
        "late_scheduler",
        late_scheduler,
        "_ 11 10 11 10 11",
        &[1, 2, 3, 4, 5],
    ),
    ("in_stop", in_stop, "1 2", &[0, 1]),
    (
        "behind_a_key",
        behind_a_key,
        "1 1 _ _ _ 4 5",
        &[0, 1, 2, 3, 4, 5, 6, 7],
    ),
    ("references", references, "1 _ _ 5 6 5", &[0, 1, 2, 3, 4, 5]),
    ("late_reference", late_reference, "_ _ _ 8", &[0, 1, 2, 3]),
    ("lists", lists, "11 11 _ _ 22 25", &[0, 1, 2, 3, 4, 5]),
];

/// The same for a program that gives a dictionary, with its cells.
pub type Keyed = (
    &'static str,
    fn(&mut Wiring) -> Wire<Dict<i64, i64>>,
    &'static [&'static str],
);

/// The programs of `activity.hgl` that give a dictionary, and what hgraph gives.
pub const KEYED: [Keyed; 3] = [
    (
        "in_members",
        in_members,
        &[
            "1 {1: -5, 2: -5}",
            "3 {1: 306}",
            "4 {1: -7}",
            "5 {} -1",
            "7 {1: 409}",
            "8 {1: -10}",
        ],
    ),
    (
        "members_by_key",
        members_by_key,
        &[
            "0 {1: 1, 2: 2}",
            "1 {1: 1}",
            "2 {2: 4}",
            "4 {} -2",
            "5 {1: 5}",
            "6 {1: 7}",
            "7 {2: 6}",
        ],
    ),
    (
        "members_begin_anew",
        members_begin_anew,
        &["0 {1: 1, 2: 1}", "2 {} -1", "3 {1: 3}"],
    ),
];

fn programs() {
    for (name, wire, expected, cycles) in VALUED {
        println!("{name}");
        waits(expected, cycles, wire);
    }
}

fn programs_by_key() {
    for (name, wire, expected) in KEYED {
        let mut wiring = Wiring::new();
        let made = wire(&mut wiring);
        wiring.result(made);
        assert_eq!(ran::<Dict<i64, i64>>(wiring, None).0, expected, "{name}");
    }
}

// --- Core's cases ---

switching! {
    /// `when modified(sample) && valid([]) { return valid(watched) }`
    SampleValidity, 30, 0, {},
    (_sample: i64, watched: i64) -> i64,
    |_own, out, _cx| {
        out.write(watched.valid().into());
    }
    const PASSIVE: u64 = 0b10;
}

switching! {
    /// `when modified(driving) { return is_active(driving) && !is_active(sampled) }`
    CompareActivity, 31, 0, {},
    (driving: i64, _sampled: i64) -> i64,
    |own, out, _cx| {
        assert!(driving.modified());
        let [driving, sampled] = [0, 1].map(|input| own.activity.is_active(input));
        out.write((driving && !sampled).into());
    }
    const PASSIVE: u64 = 0b10;
}

switching! {
    /// Which handler runs: 1 that of the data, and that of the sample with 2 modified,
    /// 3 valid, 4 invalid.
    Describe, 32, 0b10, {},
    (control: i64, data: i64, sample: i64) -> i64,
    |own, out, _cx| {
        if control.modified() {
            switch(&mut own.activity, control, 1);
        }
        if data.modified() {
            out.write(1);
        } else if sample.modified() {
            out.write(if data.valid() { 3 } else { 4 });
        }
    }
}

node! {
    /// `value - other`
    Minus, 33, {},
    (value: i64, other: i64) -> i64,
    |_own, out, _cx| {
        if let (Some(value), Some(other)) = (value.value(), other.value()) {
            out.write(value - other);
        }
    }
}

switching_timed! {
    /// 1 `"valid"`, 2 `"invalid with tick"`, 3 `"invalid"` and 4 `"alarm"`.
    AlarmAndInvalidation, 34, 0b10, Alarm {},
    (active: i64, passive: i64) -> i64,
    start |timer, cx| { timer.after(3, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        if own.timer.is_due() && !own.activity.input_woke() {
            out.write(4);
            return Ok(());
        }
        own.activity.passivate(1);
        out.write(match (active.valid(), passive.modified()) {
            (true, _) => 1,
            (false, true) => 2,
            (false, false) => 3,
        });
    }
}

/// All of `input_activity.hgl`, two of `input_bindings.hgl` and one of
/// `scheduled_wakes.hgl`. The first two of the ones here and
/// `an_active_only_handler_queries_its_input` have the programs [`switches`],
/// [`counts`] and [`asks`].
fn cases_of_core() {
    // `passivation_changes_wakes_and_preserves_data`
    let cycles = &[0, 1, 2, 3, 4];
    waits("10 10 _ 20 30", cycles, switches);
    // `passive_invalidation_is_visible_on_the_next_sample`
    waits("1 _ 0 _ 1", cycles, |w| {
        let (sample, watched) = (row(w, "1 _ 1 _ 1"), produced(w, "7 0 _ 9 _"));
        w.node::<SampleValidity>((), (sample, watched))
    });
    // `a_passive_publication_counts_on_an_independent_wake`, with a last digit for
    // whether the data is valid.
    waits("11 11 _ 11 21 21 31", &[0, 1, 2, 3, 4, 5, 6], counts);
    // `an_active_only_handler_queries_its_input`
    waits("1 3 _ 3 2 3 1", &[0, 1, 2, 3, 4, 5, 6], asks);
    // `activity_belongs_to_the_binding`
    waits("1 _ 1", &[0, 2], |w| {
        let value = row(w, "7 _ 7");
        w.node::<CompareActivity>((), (value, value))
    });
    // `a_later_probe_does_not_replay_a_passive_invalidation`
    let cycles = &[0, 1, 2, 3, 4, 5, 6, 7];
    waits("11 11 _ 10 10 _ _ 20", cycles, counts_losses);
    // `a_passive_invalidation_is_visible_but_unmodified_on_a_probe`
    waits("1 3 4 1", &[0, 1, 2, 3], |w| {
        let [control, sample] = ["1 0 _ _", "1 1 1 1"].map(|cells| row(w, cells));
        let data = produced(w, "7 _ 0 9");
        w.node::<Describe>((), (control, data, sample))
    });
    // `a_shared_output_keeps_its_other_subscribers`
    waits("0 0 10 20 0 0", &[0, 1, 2, 3, 4, 5], |w| {
        let [value, enabled] = ["10 _ 20 30 _ 40", "1 0 _ _ 1 _"].map(|cells| row(w, cells));
        let selected = w.node::<Switched>((), (enabled, value));
        w.node::<Minus>((), (value, selected))
    });
    // `a_manual_wake_still_checks_the_only_handlers_guard`
    waits("1 _ 2 _ 4", &[0, 1, 2, 3, 4], swaps);
    // `an_active_invalidation_wakes_the_input_handler`
    for (passive, expected) in [("_ 2 _ _", "1 2 _ 4"), ("_ _ _ _", "1 3 _ 4")] {
        waits(expected, &[0, 1, 3], |w| {
            let (active, passive) = (produced(w, "1 0 _ _"), row(w, passive));
            w.node::<AlarmAndInvalidation>((), (active, passive))
        });
    }
}

// --- More by hand ---

switching! {
    /// `when modified(take) { activate(target); return target }`
    Takes, 40, 0b10, {},
    (take: i64, target: Named<i64>) -> Ref<i64>,
    |own, out, _cx| {
        if take.modified() {
            own.activity.activate(1);
        }
        if take.valid() {
            out.name(target.get());
        }
    }
    const PASSIVE: u64 = 0b10;
}

switching! {
    /// The same, active from the start on.
    TakesNow, 41, 0b10, {},
    (take: i64, target: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if take.valid() {
            out.name(target.get());
        }
    }
}

/// TIME-10, TIME-3: a `ref` parameter that is given an ordinary connection is new at the
/// start. That makes a cycle only where it is active by declaration.
fn no_cycle_at_the_start() {
    fn taken<P>(wiring: &mut Wiring) -> Wire<i64>
    where
        P: Piece<Consts = (), In = (i64, Named<i64>), Out = Ref<i64>>,
    {
        let [take, target] = ["_ _ 1 _", "_ 5 _ 6"].map(|cells| row(wiring, cells));
        let taken = wiring.node::<P>((), (take, target));
        let taken = wiring.follow(taken);
        wiring.node::<Item>((), (taken,))
    }
    waits("_ _ 5 6", &[1, 2, 3], taken::<Takes>);
    waits("_ _ 5 6", &[0, 1, 2, 3], taken::<TakesNow>);
    // Passive by declaration and switched on: another reference wakes it (TIME-9).
    waits("_ 1 6 _ 7", &[0, 1, 2, 3, 4], |w| {
        let rows = ["_ 1 _ _ _", "1 _ 0 _ _", "1 _ _ 5 _", "3 _ 6 _ 7"];
        let [take, first, a, b] = rows.map(|cells| row(w, cells));
        let picked = w.node::<Pick>((), (first, b, a));
        let picked = w.follow(picked);
        let taken = w.node::<Takes>((), (take, picked));
        let taken = w.follow(taken);
        w.node::<Item>((), (taken,))
    });
}

switching_timed! {
    /// Passive from its first tick on. When its wake comes, how often it ran.
    Patient, 42, 0b1, Scheduler { ran: i64 = 0 },
    (x: i64) -> i64,
    start |timer, cx| { timer.after(5, None, false, cx, Self::DESC.at)?; },
    |own, out, cx| {
        own.ran += 1;
        own.activity.passivate(0);
        let last = out.last_modified().map(|time| cx.now() - time);
        assert!(last.is_none_or(|last| last == 5), "nothing was written since");
        assert_eq!(x.modified(), last.is_none());
        out.write(own.ran);
    }
}

switching_timed! {
    /// The same with an alarm.
    PatientAlarm, 43, 0b1, Alarm { ran: i64 = 0 },
    (_x: i64) -> i64,
    start |timer, cx| { timer.after(5, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        own.ran += 1;
        own.activity.passivate(0);
        assert_eq!(own.timer.is_due(), own.ran == 2);
        out.write(own.ran);
    }
}

/// A tick that wakes nothing leaves the output, the state and the pending wake as they
/// are, and the wake comes once.
fn a_wake_stays_pending() {
    let cycles = &[0, 1, 2, 3, 5, 6];
    waits("1 _ _ _ _ 2", cycles, |w| {
        over::<Patient>(w, "1 2 3 4 _ _ 5")
    });
    waits("1 _ _ _ _ 2", cycles, |w| {
        over::<PatientAlarm>(w, "1 2 3 4 _ _ 5")
    });
}

/// All cases, by name.
pub const CASES: [(&str, fn()); 5] = [
    ("programs", programs),
    ("programs by key", programs_by_key),
    ("cases of core", cases_of_core),
    ("no cycle at the start", no_cycle_at_the_start),
    ("a wake stays pending", a_wake_stays_pending),
];
