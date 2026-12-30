//! Nodes that wait, with a `scheduler` or an `alarm`: the programs of `waits.hgl`,
//! and core's cases of `scheduled_wakes.hgl`, `tagged_wakes.hgl` and
//! `reference_timers.hgl`. Random ones are in `waits_model`.
//!
//! A row is a text as in [`refs`](super::refs). The key `"a"` is 1 here, and
//! `"b"` is 2. What a case gives as a text or a tuple is a number here, which its
//! node explains.
//!
//! The engine's own tests run them too, with walks that are left in the middle.

use std::cell::RefCell;

use hgl_engine::{
    Alarm, Cx, Dict, FOREVER, Fault, In, Join, Named, NodeDesc, Out, Piece, Place, Ref, Scheduler,
    Time, Timer, Wire, Wiring, stored,
};

use super::START;
use super::members::Act::{Remove, Set};
use super::members::{Act, MAP, Shown, drive_to};
use super::refs::{Item, keyed, row, words};

/// A node of these programs.
pub(super) const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "waits.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

/// Writes a node with a timer, its field `timer`, and with a `start`.
macro_rules! timed {
    (
        $(#[$doc:meta])*
        $name:ident, $line:literal, $kind:ident { $($field:ident: $of:ty = $init:expr),* },
        ($($input:ident: $in:ty),*) -> $result:ty,
        start |$timer:ident, $start:ident| $starts:block,
        |$own:ident, $out:ident, $cx:ident| $body:block
        $($more:tt)*
    ) => {
        node! {
            $(#[$doc])*
            $name, $line, { timer: $kind = $kind::new() $(, $field: $of = $init)* },
            ($($input: $in),*) -> $result,
            |$own, $out, $cx| $body
            const STARTS: bool = true;

            fn timer(&mut self) -> Option<Timer<'_>> {
                Some(Timer::$kind(&mut self.timer))
            }

            fn start(&mut self, (): &(), $start: &mut Cx<'_>) -> Result<(), Fault> {
                let $timer = &mut self.timer;
                $starts
                Ok(())
            }

            $($more)*
        }
    };
}

// --- The nodes of `waits.hgl` ---

timed! {
    /// Two tags and a wake without one: moved, cancelled, reset.
    Book, 1, Scheduler {},
    (x: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        let (timer, at) = (&mut own.timer, Self::DESC.at);
        if timer.is_scheduled_now() {
            out.write(i64::from(timer.is_scheduled()) + 10 * i64::from(x.modified()));
            return Ok(());
        }
        let Some(&x) = x.value() else { return Ok(()) };
        match x {
            1 => {
                timer.after(3, Some("a"), false, cx, at)?;
                timer.after(5, Some("b"), false, cx, at)?;
                timer.after(5, None, false, cx, at)?;
            }
            2 => timer.after(1, Some("a"), false, cx, at)?,
            3 => timer.un_schedule(Some("b")),
            4 => timer.un_schedule(None),
            5 => timer.reset(),
            _ => {}
        }
        out.write(x * 100);
    }
}

timed! {
    /// A time that has passed leaves the pending wake of its tag in place.
    Past, 2, Scheduler {},
    (x: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        if own.timer.is_scheduled_now() {
            out.write(-1);
        } else if let Some(&x) = x.value() {
            let after = if x > 0 { 4 } else { x };
            own.timer.at(cx.now() + after, Some("t"), false, cx, Self::DESC.at)?;
            out.write(x);
        }
    }
    const DROPS: bool = true;
}

timed! {
    /// The same with an alarm.
    PastAlarm, 3, Alarm {},
    (x: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        if x.modified() && let Some(&x) = x.value() {
            let after = if x > 0 { 4 } else { x };
            own.timer.at(cx.now() + after, cx);
            out.write(x);
        } else if own.timer.is_due() && !x.lost() {
            out.write(-1);
        }
    }
    const DROPS: bool = true;
}

timed! {
    /// The earliest stays; an input that ticks with it takes the evaluation.
    Earliest, 4, Alarm {},
    (x: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        if x.modified() && let Some(&x) = x.value() {
            own.timer.after(x, cx, Self::DESC.at)?;
            out.write(x);
        } else if own.timer.is_due() && !x.lost() {
            out.write(-1);
        }
    }
}

timed! {
    /// No value for 3 us: says so once. Each value starts the wait again.
    Quiet, 5, Scheduler {},
    (v: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        if own.timer.is_scheduled_now() {
            out.write(v.value().map_or(0, |v| -v));
        } else {
            own.timer.after(3, Some("quiet"), false, cx, Self::DESC.at)?;
            out.write(v.value().copied().unwrap_or(-100));
        }
    }
}

timed! {
    /// Reads what a reference leads to at its own times only.
    Polled, 6, Scheduler {},
    (target: Named<i64>) -> i64,
    start |timer, cx| { timer.after(2, None, false, cx, Self::DESC.at)?; },
    |own, out, cx| {
        if own.timer.is_scheduled_now() {
            own.timer.after(2, None, false, cx, Self::DESC.at)?;
            out.write(target.valid().into());
        }
    }
}

timed! {
    /// `start { schedule(alarm, 3us) }`, and its input goes first.
    Alarmed, 7, Alarm {},
    (v: i64) -> i64,
    start |timer, cx| { timer.after(3, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        let scheduled = own.timer.is_due() && !v.modified() && !v.lost();
        out.write(if scheduled { -1 } else { v.value().copied().unwrap_or(0) });
    }
}

// --- The programs of `waits.hgl`, with the inputs of its tests ---

/// A node of one input over a row.
fn over<P: Piece<Consts = (), In = (i64,), Out = i64>>(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    let x = row(wiring, x);
    wiring.node::<P>((), (x,))
}

pub fn book(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Book>(wiring, x)
}

pub fn past(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Past>(wiring, x)
}

pub fn past_alarm(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<PastAlarm>(wiring, x)
}

pub fn earliest(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Earliest>(wiring, x)
}

pub fn quiet_in_members(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let d: [&[Act]; 6] = [
        &[Set(1, 1), Set(2, 2)],
        &[Set(1, 3)],
        &[Remove(2)],
        &[],
        &[],
        &[Set(2, 5)],
    ];
    let d = keyed(wiring, &d);
    wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        inner.node::<Quiet>((), (v,))
    })
}

/// `map(fn(k) => f(d[k]), who)`
fn by_key(
    wiring: &mut Wiring,
    who: &[&[Act]],
    d: &[&[Act]],
    f: fn(&mut Wiring, Wire<i64>) -> Wire<i64>,
) -> Wire<Dict<i64, i64>> {
    let (who, d) = (keyed(wiring, who), keyed(wiring, d));
    wiring.map(MAP, Join::Inner, (who,), |inner, (k,)| {
        let d = inner.outer_dict(d);
        let selected = inner.select(d, k);
        f(inner, selected)
    })
}

pub fn quiet_by_key(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let who: [&[Act]; 5] = [
        &[Set(1, 1), Set(2, 2), Set(3, 1)],
        &[],
        &[],
        &[Set(2, 1)],
        &[Remove(1)],
    ];
    let d: [&[Act]; 11] = [
        &[Set(1, 1), Set(2, 2)],
        &[Set(1, 3)],
        &[],
        &[],
        &[Set(2, 4)],
        &[],
        &[Remove(1)],
        &[],
        &[],
        &[],
        &[Set(1, 9)],
    ];
    by_key(wiring, &who, &d, |inner, v| inner.node::<Quiet>((), (v,)))
}

/// It goes on for ever: hgraph's run ends 10 us after the start.
pub fn polled_by_key(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let who: [&[Act]; 2] = [&[Set(1, 1)], &[Set(2, 2)]];
    let d: [&[Act]; 8] = [
        &[Set(1, 1)],
        &[],
        &[Set(2, 3)],
        &[Set(1, 4)],
        &[Remove(1)],
        &[],
        &[],
        &[Set(1, 5)],
    ];
    by_key(wiring, &who, &d, |inner, v| inner.node::<Polled>((), (v,)))
}

pub fn alarm_by_key(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let who: [&[Act]; 1] = [&[Set(1, 1), Set(2, 2)]];
    let d: [&[Act]; 4] = [&[Set(1, 1), Set(2, 2)], &[], &[], &[Remove(1)]];
    by_key(wiring, &who, &d, |inner, v| inner.node::<Alarmed>((), (v,)))
}

// --- What a scheduler is asked for, as a script ---

/// One call on a scheduler.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    /// `schedule(scheduler, .., tag: ..)` with a duration.
    After(Time, Option<&'static str>),
    /// The same with a time, so long after that of the body.
    At(Time, Option<&'static str>),
    /// The two with `on_wall_clock: true`.
    AfterClock(Time, Option<&'static str>),
    AtClock(Time, Option<&'static str>),
    Cancel(Option<&'static str>),
    Reset,
}
use Ask::{After, AfterClock, At, AtClock, Cancel, Reset};

impl Ask {
    pub(super) fn of(self, scheduler: &mut Scheduler, cx: &Cx<'_>, at: Place) -> Result<(), Fault> {
        match self {
            After(delay, tag) => scheduler.after(delay, tag, false, cx, at)?,
            At(after, tag) => scheduler.at(cx.now() + after, tag, false, cx, at)?,
            AfterClock(delay, tag) => scheduler.after(delay, tag, true, cx, at)?,
            AtClock(after, tag) => scheduler.at(cx.now() + after, tag, true, cx, at)?,
            Cancel(tag) => scheduler.un_schedule(tag),
            Reset => scheduler.reset(),
        }
        Ok(())
    }
}

thread_local! {
    // A `const` of a node owns no memory, so it names its script.
    static ASKS: RefCell<Vec<&'static [Ask]>> = const { RefCell::new(Vec::new()) };
}

stored! {
    /// Which script a node plays, and whether in `start` or at each tick.
    pub struct Played { script: i64, starts: bool }
}

stored! {
    /// Plays a script of calls. When it is woken, it gives 10, and 1 more where a
    /// wake is still pending.
    pub struct Asks { scheduler: Scheduler }
}
impl Asks {
    fn play(&mut self, played: &Played, cx: &Cx<'_>) -> Result<(), Fault> {
        let asks = ASKS.with_borrow(|scripts| scripts[played.script as usize]);
        // The line of the call is its place in the script.
        for (ask, line) in asks.iter().zip(1..) {
            let at = Place {
                line,
                ..Self::DESC.at
            };
            ask.of(&mut self.scheduler, cx, at)?;
        }
        Ok(())
    }
}
impl Piece for Asks {
    const DESC: &'static NodeDesc = &desc("asks", 20);
    const STARTS: bool = true;
    const DROPS: bool = true;
    type Consts = Played;
    type In = (i64,);
    type Out = i64;

    fn init(_: &Played) -> Result<Self, Fault> {
        let scheduler = Scheduler::new();
        Ok(Asks { scheduler })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.scheduler))
    }

    fn start(&mut self, played: &Played, cx: &mut Cx<'_>) -> Result<(), Fault> {
        if played.starts {
            self.play(played, cx)?;
        }
        Ok(())
    }

    fn run(
        &mut self,
        played: &Played,
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if value.modified() && !played.starts {
            self.play(played, cx)?;
        }
        if self.scheduler.is_scheduled_now() {
            out.write(10 + i64::from(self.scheduler.is_scheduled()));
        }
        Ok(())
    }
}

/// Wires an [`Asks`] whose input is `value`. A row of `_` never ticks.
pub fn asks(wiring: &mut Wiring, script: &'static [Ask], starts: bool, value: &str) -> Wire<i64> {
    let script = ASKS.with_borrow_mut(|scripts| {
        scripts.push(script);
        scripts.len() as i64 - 1
    });
    let value = row(wiring, value);
    wiring.node::<Asks>(Played { script, starts }, (value,))
}

// --- The nodes of core's cases ---

timed! {
    /// `when scheduled() { return true }`, and at a tick `is_scheduled_now`.
    DueOnInput, 30, Scheduler {},
    (value: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, _cx| {
        if own.timer.is_scheduled_now() {
            out.write(1);
        } else if value.modified() {
            out.write(own.timer.is_scheduled_now().into());
        }
    }
}

timed! {
    /// 1 for the input, 2 for the scheduler, 3 for both.
    CauseOfWake, 31, Scheduler {},
    (value: i64) -> i64,
    start |timer, cx| {
        timer.after(2, Some("with input"), false, cx, Self::DESC.at)?;
        timer.after(4, Some("alone"), false, cx, Self::DESC.at)?;
    },
    |own, out, _cx| {
        let cause = i64::from(value.modified()) + 2 * i64::from(own.timer.is_scheduled_now());
        out.write(cause);
    }
}

timed! {
    /// `when modified([]) && valid([]) { return [modified([]), modified(value)] }`
    EmptySelection, 32, Scheduler {},
    (value: i64) -> i64,
    start |timer, cx| { timer.after(2, None, false, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        assert!(own.timer.is_scheduled_now(), "nothing else wakes it");
        out.write(10 + i64::from(value.modified()));
    }
    const PASSIVE: u64 = 1;
}

timed! {
    /// 1 for the input, 2 for the alarm.
    AlarmOrInput, 33, Alarm {},
    (value: i64) -> i64,
    start |timer, cx| { timer.after(2, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        if value.modified() || value.lost() {
            out.write(1);
        } else if own.timer.is_due() {
            out.write(2);
        }
    }
}

timed! {
    /// `start { schedule(scheduler, 0s) }`. 1 for the input, 2 for the scheduler.
    WakeAtStart, 34, Scheduler {},
    (value: i64) -> i64,
    start |timer, cx| { timer.after(0, None, false, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        if own.timer.is_scheduled_now() {
            out.write(2);
        } else if value.modified() {
            out.write(1);
        }
    }
}

timed! {
    /// The same with an alarm.
    AlarmAtStart, 35, Alarm {},
    (value: i64) -> i64,
    start |timer, cx| { timer.after(0, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        if value.modified() || value.lost() {
            out.write(1);
        } else if own.timer.is_due() {
            out.write(2);
        }
    }
}

timed! {
    /// `schedule(scheduler, never)` at each tick.
    AsksForNever, 36, Scheduler {},
    (value: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        if own.timer.is_scheduled_now() {
            out.write(2);
        } else if value.modified() {
            own.timer.at(hgl_engine::NEVER, None, false, cx, Self::DESC.at)?;
            out.write(1);
        }
    }
    const DROPS: bool = true;
}

timed! {
    /// The same with an alarm.
    AlarmForNever, 37, Alarm {},
    (value: i64) -> i64,
    start |_timer, _cx| {},
    |own, out, cx| {
        if value.modified() {
            own.timer.at(hgl_engine::NEVER, cx);
            out.write(1);
        } else if own.timer.is_due() {
            out.write(2);
        }
    }
    const DROPS: bool = true;
}

timed! {
    /// `when modified([]) && valid(value) { return value }`
    WaitForValue, 38, Scheduler {},
    (value: i64) -> i64,
    start |timer, cx| {
        timer.after(1, Some("early"), false, cx, Self::DESC.at)?;
        timer.after(3, Some("late"), false, cx, Self::DESC.at)?;
    },
    |own, out, _cx| {
        assert!(own.timer.is_scheduled_now(), "nothing else wakes it");
        if let Some(value) = value.value() {
            out.write(*value);
        }
    }
    const PASSIVE: u64 = 1;
}

timed! {
    /// Cancels the earliest wake without a tag when it is woken. The digits of what
    /// it gives: the next time before that, whether one is due, whether one is
    /// pending, and the next time. A time is that since the start, and 0 is none.
    CancelFromWake, 39, Scheduler {},
    () -> i64,
    start |timer, cx| {
        timer.after(1, Some("first"), false, cx, Self::DESC.at)?;
        timer.after(1, Some("also"), false, cx, Self::DESC.at)?;
        timer.after(3, None, false, cx, Self::DESC.at)?;
        timer.after(5, Some("third"), false, cx, Self::DESC.at)?;
    },
    |own, out, _cx| {
        let timer = &mut own.timer;
        let next = |timer: &Scheduler| timer.next_scheduled_time().map_or(0, |time| time - START);
        let before = next(timer);
        if timer.is_scheduled() {
            timer.un_schedule(None);
        }
        let flags = 10 * i64::from(timer.is_scheduled_now()) + i64::from(timer.is_scheduled());
        out.write(before * 1000 + flags * 10 + next(timer));
    }
}

timed! {
    /// `when scheduled() { reset(scheduler); return scheduler.is_scheduled_now }`
    DueAfterReset, 40, Scheduler {},
    () -> i64,
    start |timer, cx| {
        timer.after(1, Some("first"), false, cx, Self::DESC.at)?;
        timer.after(3, Some("second"), false, cx, Self::DESC.at)?;
    },
    |own, out, _cx| {
        own.timer.reset();
        out.write(own.timer.is_scheduled_now().into());
    }
}

timed! {
    /// `when modified([]) && valid([])` with an alarm, which it sets three times.
    CountAlarmWakes, 41, Alarm { count: i64 = 0 },
    (_passive: i64) -> i64,
    start |timer, cx| { timer.after(2, cx, Self::DESC.at)?; },
    |own, out, cx| {
        assert!(own.timer.is_due(), "nothing else wakes it");
        own.count += 1;
        if own.count < 3 {
            own.timer.after(2, cx, Self::DESC.at)?;
        }
        out.write(own.count);
    }
    const PASSIVE: u64 = 1;
}

timed! {
    /// `when scheduled() { return input }`
    ScheduledOnly, 42, Scheduler {},
    (input: Named<i64>) -> Ref<i64>,
    start |timer, cx| { timer.after(1, None, false, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        if own.timer.is_scheduled_now() {
            out.name(input.get());
        }
    }
}

timed! {
    /// The same with an alarm.
    AlarmOnly, 43, Alarm {},
    (input: Named<i64>) -> Ref<i64>,
    start |timer, cx| { timer.after(1, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        if own.timer.is_due() && !input.modified() {
            out.name(input.get());
        }
    }
}

node! {
    /// `when modified(send) && send { return price }`
    QuoteAfterOpen, 44, {},
    (send: i64, price: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if send.value() == Some(&1) {
            out.name(price.get());
        }
    }
    const PASSIVE: u64 = 0b10;
}

timed! {
    /// The digits after a 1: `scheduled()`, `modified([])`, `modified(bid)` and
    /// `modified(ask)`. Only `bid` is active.
    OpeningAlarm, 45, Alarm {},
    (bid: Named<i64>, ask: Named<i64>) -> i64,
    start |timer, cx| { timer.after(0, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        let [bid, ask] = [bid.modified(), ask.modified()];
        let scheduled = own.timer.is_due() && !bid;
        if scheduled || bid {
            // The first handler selected the wake, and so nothing modified.
            let nothing = scheduled || !(bid || ask);
            let digits = [scheduled, nothing, bid, ask];
            out.write(digits.iter().fold(1, |all, digit| all * 10 + i64::from(*digit)));
        }
    }
    const PASSIVE: u64 = 0b10;
}

timed! {
    /// `modified([])` and `modified(quote)`, in the handler that ran.
    OpeningScheduler, 46, Scheduler {},
    (quote: Named<i64>) -> i64,
    start |timer, cx| { timer.after(0, None, false, cx, Self::DESC.at)?; },
    |own, out, _cx| {
        let scheduled = own.timer.is_scheduled_now();
        if scheduled || quote.modified() {
            out.write(10 * i64::from(scheduled) + i64::from(quote.modified()));
        }
    }
}

// --- Runs ---

/// Runs a graph for so long, or to its end. Gives its cells, and the time of each
/// cycle since the start.
pub fn ran<T: Shown>(wiring: Wiring, length: Option<Time>) -> (Vec<String>, Vec<Time>) {
    let (mut cells, mut cycles) = (Vec::new(), Vec::new());
    let ended = drive_to(
        length.map_or(FOREVER, |length| START + length),
        wiring,
        |time| cycles.push(time),
        |time, result: In<'_, T>| {
            if result.modified() || result.lost() {
                let lost = if result.lost() { "lost " } else { "" };
                cells.push(format!("{time} {lost}{}", T::change(result)));
            }
        },
    );
    assert_eq!(ended, Ok(()));
    (cells, cycles)
}

/// Runs a graph, and compares the row of its result, and when its cycles are.
#[track_caller]
pub fn waits(expected: &str, cycles: &[Time], wire: impl FnOnce(&mut Wiring) -> Wire<i64>) {
    let mut wiring = Wiring::new();
    let result = wire(&mut wiring);
    wiring.result(result);
    let cells = words(expected).filter(|(_, word)| *word != "_");
    let cells: Vec<_> = cells.map(|(time, word)| format!("{time} {word}")).collect();
    assert_eq!(ran::<i64>(wiring, None), (cells, cycles.to_vec()));
}

/// The same for a program that gives a dictionary.
#[track_caller]
fn waits_by_key(
    expected: &[&str],
    cycles: &[Time],
    length: Option<Time>,
    wire: fn(&mut Wiring) -> Wire<Dict<i64, i64>>,
) {
    let mut wiring = Wiring::new();
    let result = wire(&mut wiring);
    wiring.result(result);
    let (cells, made) = ran::<Dict<i64, i64>>(wiring, length);
    assert_eq!(cells, expected);
    assert_eq!(made, cycles);
}

/// All cases, by name.
pub const CASES: [(&str, fn()); 10] = [
    ("books", books),
    ("times that have passed", passed),
    ("in members", in_members),
    ("by key", in_members_by_key),
    ("scheduled wakes", scheduled_wakes),
    ("scripts", scripts),
    ("delivery", delivery),
    ("alarms", alarms),
    ("tagged wakes", tagged_wakes),
    ("references", references),
];

/// What hgraph gives for `book`, and what the two give in which hgraph cancels a
/// wake with a tag for one without (hgl-compiler#2145).
fn books() {
    // At 3 the wake of "a" has moved, and no cycle is left.
    waits("100 200 1 _ _ 0", &[0, 1, 2, 5], |w| book(w, "1 2"));
    waits("100 _ 300 1 _ 0", &[0, 2, 3, 5], |w| book(w, "1 _ 3"));
    waits("100 _ 500", &[0, 2], |w| book(w, "1 _ 5"));
    waits("100 _ _ 11 _ 0", &[0, 3, 5], |w| book(w, "1 _ _ 7"));
    // `un_schedule(scheduler)` takes the wake without a tag at 5. That of "b", at
    // the same time, stays.
    waits("100 _ 400 1 _ 0", &[0, 2, 3, 5], |w| book(w, "1 _ 4"));
    // "b" and the one without a tag are gone, and that of "a" is the last.
    waits("100 300 400 0", &[0, 1, 2, 3], |w| book(w, "1 3 4"));
}

/// CAP-4, CAP-5: a time that has passed, or is now, is dropped at the call.
fn passed() {
    waits("1 -1 _ _ -1", &[0, 1, 4], |w| past(w, "1 -1"));
    waits("1 0 _ _ -1", &[0, 1, 4], |w| past(w, "1 0"));
    waits("1 -1 _ _ -1", &[0, 1, 4], |w| past_alarm(w, "1 -1"));
    waits("1 0 _ _ -1", &[0, 1, 4], |w| past_alarm(w, "1 0"));
    // CAP-5: the earliest that was asked for.
    let cycles = [0, 1, 2, 3, 12];
    waits("5 1 -1 9 _ _ _ _ _ _ _ _ -1", &cycles, |w| {
        earliest(w, "5 1 _ 9")
    });
    // At 3 the input takes the evaluation, and the alarm has none any more.
    waits("3 _ _ 4 _ _ _ -1", &[0, 3, 7], |w| earliest(w, "3 _ _ 4"));
    // `a_wake_before_now_is_dropped`
    waits("1 _ 1", &[0, 2], |w| over::<AsksForNever>(w, "7 _ 9"));
    waits("1 _ 1", &[0, 2], |w| over::<AlarmForNever>(w, "7 _ 9"));
}

fn in_members() {
    // None at 3, where the wait of key 1 moved from. Key 2 leaves at 2 with a wake
    // for that time, and comes back with none.
    waits_by_key(
        &[
            "0 {1: 1, 2: 2}",
            "1 {1: 3}",
            "2 {} -2",
            "4 {1: -3}",
            "5 {2: 5}",
            "8 {2: -5}",
        ],
        &[0, 1, 2, 4, 5, 8],
        None,
        quiet_in_members,
    );
}

fn in_members_by_key() {
    waits_by_key(
        &[
            "0 {1: 1, 2: 2, 3: 1}",
            "1 {1: 3, 3: 3}",
            // Member 2 moves to another key in the cycle of its wake.
            "3 {2: -3}",
            // Member 1 leaves in the cycle of its wake.
            "4 {3: -3} -1",
            // The key goes, and the loss starts the wait again.
            "6 {2: -100, 3: -100}",
            "9 {2: 0, 3: 0}",
            "10 {2: 9, 3: 9}",
            "13 {2: -9, 3: -9}",
        ],
        &[0, 1, 3, 4, 6, 9, 10, 13],
        None,
        quiet_by_key,
    );
    waits_by_key(
        &[
            "2 {1: 1}", "3 {2: 1}", "4 {1: 1}", "5 {2: 1}", "6 {1: 1}", "7 {2: 1}", "8 {1: 1}",
            "9 {2: 1}",
        ],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        Some(10),
        polled_by_key,
    );
    waits_by_key(
        &["0 {1: 1, 2: 2}", "3 {1: 0, 2: -1}"],
        &[0, 3],
        None,
        alarm_by_key,
    );
}

/// Core's `scheduled_wakes.hgl`, but for what [`scripts`], [`delivery`] and
/// [`alarms`] have. Four are left out: that of the clock itself, that of
/// `on_wall_clock`, that of `passivate`, and that of `capture`, whose failure is in
/// `tests/graph/waits.rs`.
fn scheduled_wakes() {
    // `an_input_tick_alone_is_not_a_scheduler_wake`
    waits("0 _ 0", &[0, 2], |w| over::<DueOnInput>(w, "7 _ 9"));
    // `a_scheduler_wake_can_coincide_with_an_input`
    waits("1 _ 3 _ 2", &[0, 2, 4], |w| over::<CauseOfWake>(w, "7 _ 9"));
    // `an_empty_selection_is_true_in_its_handler_when_an_input_ticks`
    waits("_ _ 11", &[0, 2], |w| over::<EmptySelection>(w, "7 _ 9"));
    // `a_zero_duration_in_start_wakes_the_first_evaluation`
    waits("2 1", &[0, 1], |w| over::<WakeAtStart>(w, "_ 7"));
    // `a_later_wake_can_read_a_passive_input_that_was_invalid_at_the_first`
    for (value, expected, cycles) in [
        ("_ _ 7", "_ _ _ 7", &[1, 2, 3][..]),
        ("_ _ _ 7", "_ _ _ 7", &[1, 3]),
        ("_ _ _ _ 7", "_", &[1, 3, 4]),
        ("7", "_ 7 _ 7", &[0, 1, 3]),
    ] {
        waits(expected, cycles, |w| over::<WaitForValue>(w, value));
    }
}

/// The cases of `scheduled_wakes.hgl` in which a node asks, moves and cancels.
fn scripts() {
    // `a_reset_removes_all_wakes_from_an_inputless_node` and
    // `cancelling_the_later_tag_preserves_the_earlier_wake`
    starts(
        "_ 11 _ 10",
        &[1, 3],
        &[After(1, Some("early")), After(3, Some("late"))],
    );
    starts(
        "_",
        &[],
        &[After(1, Some("early")), After(3, Some("late")), Reset],
    );
    let cancels = &[
        After(1, Some("early")),
        After(3, Some("late")),
        Cancel(Some("late")),
    ];
    starts("_ 10", &[1], cancels);
    // `a_wake_replaced_in_start_is_withdrawn`, `.._in_an_evaluation_..`, and the
    // two of a wake that is cancelled.
    let moves = &[After(1, Some("poll")), After(3, Some("poll"))];
    let cancels = &[After(1, Some("poll")), Cancel(Some("poll"))];
    starts("_ _ _ 10", &[3], moves);
    starts("_", &[], cancels);
    waits("_ _ _ 10", &[0, 3], |w| asks(w, moves, false, "7"));
    waits("_", &[0], |w| asks(w, cancels, false, "7"));
    // In `start` the time that it has is one to wake at, and one before is none.
    let start = &[
        At(0, None),
        At(-1, None),
        At(2, Some("a")),
        At(-1, Some("a")),
    ];
    starts("11 _ 10", &[0, 2], start);
    // Without a tag nothing with one goes, whichever is earlier.
    let cancels = &[
        After(1, Some("a")),
        After(4, None),
        After(2, None),
        Cancel(None),
    ];
    starts("_ 11 _ _ 10", &[1, 4], cancels);
    let cancels = &[After(1, Some("a")), Cancel(None), Cancel(Some("b"))];
    starts("_ 10", &[1], cancels);
}

/// Runs a script in `start`, with an input that never ticks.
#[track_caller]
fn starts(expected: &str, cycles: &[Time], script: &'static [Ask]) {
    waits(expected, cycles, |w| asks(w, script, true, "_"));
}

/// The cases of `scheduled_wakes.hgl` about the wakes that are due.
fn delivery() {
    // `a_delivered_wake_is_no_longer_pending`
    waits("_ 3115 _ _ _ 100", &[1, 5], |w| {
        w.node::<CancelFromWake>((), ())
    });
    // `a_wake_stays_due_after_a_reset_inside_it`
    waits("_ 1", &[1], |w| w.node::<DueAfterReset>((), ()));
}

/// The cases of `scheduled_wakes.hgl` with an alarm.
fn alarms() {
    // `an_alarm_cannot_hide_an_input_tick`
    let cycles = [0, 1, 2, 3];
    waits("1 1 1 1", &cycles, |w| over::<AlarmOrInput>(w, "1 2 3 4"));
    // `a_zero_duration_in_start_wakes_the_alarm_at_the_first_evaluation`
    waits("2 1", &[0, 1], |w| over::<AlarmAtStart>(w, "_ 7"));
    // `an_alarm_wakes_with_its_passive_input_silent`,
    // `an_alarm_wakes_between_passive_input_ticks` and
    // `an_alarm_wakes_on_a_passive_input_tick`
    for (passive, cycles) in [
        ("_", &[2, 4, 6][..]),
        ("1 2 _ 4", &[0, 1, 2, 3, 4, 6]),
        ("1 2 3", &[0, 1, 2, 4, 6]),
    ] {
        waits("_ _ 1 _ 2 _ 3", cycles, |w| {
            over::<CountAlarmWakes>(w, passive)
        });
    }
    // A loss is the input's too (TIME-11).
    waits("1 _ 1", &[0, 2], |w| over::<AlarmOrInput>(w, "1 _ null"));
}

/// Core's `tagged_wakes.hgl`.
fn tagged_wakes() {
    // `one_cancellation_removes_a_repeated_untagged_wake`
    starts(
        "_ _ _ 10",
        &[3],
        &[After(1, None), After(1, None), After(3, None), Cancel(None)],
    );
    starts(
        "_ _ _ 10",
        &[3],
        &[After(1, None), After(3, None), Cancel(None)],
    );
    // `moving_the_surviving_tag_withdraws_the_earlier_wake`
    const QUOTE: Ask = After(1, Some("quote"));
    const ORDER: Ask = After(1, Some("order"));
    const CANCEL: Ask = Cancel(Some("quote"));
    const MOVE_QUOTE: Ask = After(3, Some("quote"));
    const MOVE_ORDER: Ask = After(3, Some("order"));
    starts("_ 11 _ 10", &[1, 3], &[QUOTE, ORDER, CANCEL, MOVE_QUOTE]);
    starts("_ 11 _ 10", &[1, 3], &[ORDER, QUOTE, CANCEL, MOVE_QUOTE]);
    starts("_ _ _ 10", &[3], &[QUOTE, ORDER, CANCEL, MOVE_ORDER]);
    starts("_ _ _ 10", &[3], &[ORDER, QUOTE, CANCEL, MOVE_ORDER]);
    // `the_empty_tag_and_an_omitted_tag_can_share_a_time`
    let moves = &[After(1, None), After(1, Some("")), After(3, Some(""))];
    starts("_ 11 _ 10", &[1, 3], moves);
    let cancels = &[After(1, None), After(3, Some("")), Cancel(Some(""))];
    starts("_ 10", &[1], cancels);
}

/// The cases of core's `reference_timers.hgl` that need no clearing or rebinding
/// of a selection.
fn references() {
    // `a_timer_can_designate_an_ordinary_input`
    let cycles = [0, 1, 2, 4];
    waits("_ 7 9 _ 9", &cycles, designated::<ScheduledOnly>);
    waits("_ 7 9 _ 9", &cycles, designated::<AlarmOnly>);
    // `the_first_bid_reference_takes_the_alarm_cycle` and
    // `the_first_ask_reference_leaves_the_alarm_due`
    let opening = |w: &mut Wiring, active_bid: bool| {
        let (send, price) = (row(w, "0 1 _"), row(w, "_ 7 8"));
        let quote = w.node::<QuoteAfterOpen>((), (send, price));
        let quote = w.follow(quote);
        let read = if active_bid {
            (price, quote)
        } else {
            (quote, price)
        };
        w.node::<OpeningAlarm>((), read)
    };
    waits("10010 _ _", &[0, 1, 2], |w| opening(w, true));
    waits("11101 10010 _", &[0, 1, 2], |w| opening(w, false));
    // `the_first_designation_leaves_the_scheduler_due`
    waits("11 _", &[0, 1], |w| {
        let quote = row(w, "_ 7");
        w.node::<OpeningScheduler>((), (quote,))
    });
}

/// `follow_item(f(input))`
fn designated<P>(wiring: &mut Wiring) -> Wire<i64>
where
    P: Piece<Consts = (), In = (Named<i64>,), Out = Ref<i64>>,
{
    let input = row(wiring, "7 _ 9 _ 9");
    let named = wiring.node::<P>((), (input,));
    let followed = wiring.follow(named);
    wiring.node::<Item>((), (followed,))
}
