//! Small programs with a `map`, and random ones with a model that computes each
//! cell anew. The HGL source of the small ones, and what hgraph gave for them,
//! is in hgl-compiler#3037. `a`, `b` and `c` are the keys 1, 2 and 3 here, and
//! so are `x`, `y` and `z`.
//!
//! The engine's own tests run them too, with walks that are left in the middle.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use hgl_engine::{
    Bounds, Cx, Dict, Driver, FOREVER, Failure, Failures, Fault, Given, In, Instance, Join, Next,
    NodeDesc, Out, Piece, Place, Sched, Shared, Stored, Time, Wakes, Wire, Wiring, stored,
};

use super::START;

/// A node of these programs.
pub const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "members.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

pub const MAP: &NodeDesc = &desc("map", 1);
pub const ROWS: &NodeDesc = &desc("rows", 2);
pub const OUTER: &NodeDesc = &desc("outer", 3);
pub const INNER: &NodeDesc = &desc("inner", 4);

/// Writes a node without `const`s: its state, its inputs, its body, and what
/// else its [`Piece`] has.
macro_rules! node {
    (
        $(#[$doc:meta])*
        $name:ident, $line:literal, { $($field:ident: $of:ty = $init:expr),* },
        ($($input:ident: $in:ty),*) -> $result:ty,
        |$own:ident, $out:ident, $cx:ident| $body:block
        $($more:tt)*
    ) => {
        stored! {
            $(#[$doc])*
            pub struct $name { $($field: $of),* }
        }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc(stringify!($name), $line);
            type Consts = ();
            type In = ($($in,)*);
            type Out = $result;

            fn init((): &()) -> Result<Self, Fault> {
                Ok($name { $($field: $init),* })
            }

            fn run(
                &mut self,
                (): &(),
                ($($input,)*): <Self::In as ::hgl_engine::Inputs>::Views<'_>,
                $out: &mut Out<'_, $result>,
                $cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                let $own = self;
                $body
                Ok(())
            }

            $($more)*
        }
    };
}

// --- Sources ---

/// What a source does to its dictionary.
#[derive(Clone, Copy, Debug)]
pub enum Act {
    Set(i64, i64),
    Remove(i64),
    Clear,
}
use Act::{Clear, Remove, Set};

/// What a source does, and when, in microseconds after the start.
pub type Script<A> = Vec<(Time, A)>;

thread_local! {
    // A `const` of a node owns no memory, so it names its script.
    static ACTS: RefCell<Vec<Script<Vec<Act>>>> = const { RefCell::new(Vec::new()) };
    static VALUES: RefCell<Vec<Script<Option<i64>>>> = const { RefCell::new(Vec::new()) };
    static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

stored! {
    /// The number of a script.
    pub struct Number { number: i64 }
}

/// Writes a source that plays the scripts of a table.
macro_rules! source {
    ($name:ident, $table:ident, $out:ty, |$to:ident, $step:ident| $body:expr) => {
        stored! {
            /// A source that plays a script.
            pub struct $name { at: i64, from: i64, wakes: Wakes }
        }
        impl $name {
            /// Asks for the wake of its next step.
            fn wait(&mut self, number: i64) {
                let next = $table.with_borrow(|scripts| {
                    let next = scripts[number as usize].get(self.at as usize);
                    next.map(|(time, _)| *time)
                });
                if let Some(next) = next {
                    self.wakes.at(self.from + next);
                }
            }
        }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc(stringify!($name), 10);
            const STARTS: bool = true;
            type Consts = Number;
            type In = ();
            type Out = $out;

            fn init(_: &Number) -> Result<Self, Fault> {
                Ok($name {
                    at: 0,
                    from: 0,
                    wakes: Wakes::new(),
                })
            }

            fn wakes(&mut self) -> Option<&mut Wakes> {
                Some(&mut self.wakes)
            }

            fn start(&mut self, script: &Number, cx: &mut Cx<'_>) -> Result<(), Fault> {
                self.from = cx.now();
                self.wait(script.number);
                Ok(())
            }

            fn run(
                &mut self,
                script: &Number,
                (): (),
                $to: &mut Out<'_, $out>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                $table.with_borrow(|scripts| {
                    let (_, $step) = &scripts[script.number as usize][self.at as usize];
                    $body
                });
                self.at += 1;
                self.wait(script.number);
                Ok(())
            }
        }
    };
}
source!(Play, ACTS, Dict<i64, i64>, |out, acts| {
    for act in acts {
        match *act {
            Set(key, value) => out.set(key, value),
            Remove(key) => out.remove(key),
            Clear => out.clear(),
        }
    }
});
source!(Values, VALUES, i64, |out, value| match value {
    Some(value) => out.write(*value),
    None => out.invalidate(),
});

/// Wires a source that plays `script`.
pub fn dict(wiring: &mut Wiring, script: Script<Vec<Act>>) -> Wire<Dict<i64, i64>> {
    let number = ACTS.with_borrow_mut(|scripts| {
        scripts.push(script);
        scripts.len() as i64 - 1
    });
    wiring.node::<Play>(Number { number }, ())
}

/// The same, with values and no keys.
pub fn value(wiring: &mut Wiring, script: Script<i64>) -> Wire<i64> {
    let script = script.into_iter();
    maybe(
        wiring,
        script.map(|(time, value)| (time, Some(value))).collect(),
    )
}

/// The same, where `None` takes the value away.
pub fn maybe(wiring: &mut Wiring, script: Script<Option<i64>>) -> Wire<i64> {
    let number = VALUES.with_borrow_mut(|scripts| {
        scripts.push(script);
        scripts.len() as i64 - 1
    });
    wiring.node::<Values>(Number { number }, ())
}

/// Keeps what a hook tells.
pub fn say(said: String) {
    SAID.with_borrow_mut(|all| all.push(said));
}

/// What the hooks told since the last call.
pub fn said() -> Vec<String> {
    SAID.take()
}

// --- Runs ---

/// Text of what a run published.
pub trait Shown: Stored {
    /// What changed in this cycle. Of a dictionary it is the entries that were
    /// published, then the keys whose entry lost its value.
    fn change(input: In<'_, Self>) -> String
    where
        Self: Sized;
    /// All that is there. `-` is an entry without a value.
    fn whole(input: In<'_, Self>) -> String
    where
        Self: Sized;
}

impl Shown for i64 {
    fn change(input: In<'_, i64>) -> String {
        Self::whole(input)
    }

    fn whole(input: In<'_, i64>) -> String {
        input.value().map_or("-".to_owned(), i64::to_string)
    }
}

/// `{1: 10, 2: 20}`, in the order of the keys.
fn braces(entries: impl IntoIterator<Item = (i64, String)>) -> String {
    let entries: BTreeMap<_, _> = entries.into_iter().collect();
    let entries = entries.iter().map(|(key, entry)| format!("{key}: {entry}"));
    format!("{{{}}}", entries.collect::<Vec<_>>().join(", "))
}

/// The same, then ` -3` for each key that is gone.
fn changed(entries: impl IntoIterator<Item = (i64, String)>, mut gone: Vec<i64>) -> String {
    gone.sort_unstable();
    let gone = gone.iter().map(|key| format!(" -{key}"));
    gone.fold(braces(entries), |text, key| text + &key)
}

impl<V: Shown> Shown for Dict<i64, V> {
    fn change(input: In<'_, Self>) -> String {
        let updated = input.updated().map(|(key, entry)| (key, V::change(entry)));
        changed(updated, input.removed().collect())
    }

    fn whole(input: In<'_, Self>) -> String {
        braces(input.keys().map(|key| {
            let entry = input.get(key).expect("the key is there");
            (key, V::whole(entry))
        }))
    }
}

/// Runs a graph to its end. `before` is called before each cycle, and `after`
/// with the result after it, both with the time since the start. A graph that
/// waits is walked again at the same time. A run that does not end panics.
pub fn drive<T: Stored>(
    wiring: Wiring,
    before: impl FnMut(Time),
    after: impl FnMut(Time, In<'_, T>),
) -> Result<(), Failures> {
    drive_to(FOREVER, wiring, before, after)
}

/// The same for a run that ends before `end`, whatever is due then.
pub fn drive_to<T: Stored>(
    end: Time,
    wiring: Wiring,
    before: impl FnMut(Time),
    after: impl FnMut(Time, In<'_, T>),
) -> Result<(), Failures> {
    let bounds = Bounds { start: START, end };
    let given = Given::simulation();
    drive_given(bounds, Driver::Simulation, given, wiring, before, after)
}

/// The same for a run that is given its bounds and all else. `driver` is what makes its
/// cycles, each time.
pub fn drive_given<T: Stored>(
    bounds: Bounds,
    driver: Driver,
    given: Given,
    wiring: Wiring,
    before: impl FnMut(Time),
    mut after: impl FnMut(Time, In<'_, T>),
) -> Result<(), Failures> {
    let after = |_: &Shared, time, result: In<'_, T>| after(time, result);
    drive_seeing(bounds, driver, given, wiring, before, after)
}

/// The same, where `after` sees what the run shares as well.
pub fn drive_seeing<T: Stored>(
    bounds: Bounds,
    driver: Driver,
    given: Given,
    wiring: Wiring,
    mut before: impl FnMut(Time),
    mut after: impl FnMut(&Shared, Time, In<'_, T>),
) -> Result<(), Failures> {
    let Bounds { start, end } = bounds;
    let plan = Arc::new(wiring.plan());
    let mut sched = Sched::with(start, end, given.stored(&plan));
    let mut run = Instance::start(&plan, start, &mut sched)?;
    while let Next::Cycle(now) = sched.next(&mut run, driver) {
        assert!(now < start + 1_000_000, "a wake follows each wake");
        before(now - start);
        sched.begin(&mut run, now).expect("the clock is right");
        for walk in 0.. {
            assert!(walk < 100_000, "the cycle does not end");
            if let Err(first) = run.cycle(now, &mut sched) {
                let stop = run.end(sched.given()).err().map(Box::new);
                return Err(Failures { first, stop });
            }
            if !run.is_due() {
                break;
            }
        }
        let result = run.result().expect("it has a result");
        after(sched.given(), now - start, result);
    }
    let ended = run.end(sched.given());
    ended.map_err(|first| Failures { first, stop: None })
}

/// Runs a graph to its end, and gives a text for each cell of its result, with
/// the time since the start. `cell` gives the text for one that ticked or lost
/// its value.
pub fn cells<T: Stored>(
    wiring: Wiring,
    mut cell: impl FnMut(In<'_, T>) -> String,
) -> (Vec<String>, Result<(), Failures>) {
    let mut cells = Vec::new();
    let ended = drive(
        wiring,
        |_| {},
        |time, result: In<'_, T>| {
            if result.modified() || result.lost() {
                let lost = if result.lost() { "lost " } else { "" };
                cells.push(format!("{time} {lost}{}", cell(result)));
            }
        },
    );
    (cells, ended)
}

/// Checks each cell of a program that does not fail.
#[track_caller]
pub fn gives<T: Shown>(wiring: Wiring, expected: &[&str]) {
    let (cells, ended) = cells(wiring, T::change);
    assert_eq!(ended, Ok(()));
    assert_eq!(cells, expected);
}

// --- The small programs ---

node! {
    /// `v * 100 + base * 10 + seen`, with hooks that tell.
    Hooked, 20, { seen: i64 = 0, key: i64 = 0 },
    (key: i64, v: i64, base: i64) -> i64,
    |own, out, _cx| {
        if let (Some(&key), Some(v), Some(base)) = (key.value(), v.value(), base.value()) {
            own.seen += 1;
            own.key = key;
            out.write(v * 100 + base * 10 + own.seen);
        }
    }
    const STARTS: bool = true;
    const STOPS: bool = true;

    fn start(&mut self, (): &(), _: &mut Cx<'_>) -> Result<(), Fault> {
        say(format!("start with {}", self.seen));
        Ok(())
    }

    fn stop(
        &mut self,
        (): &(),
        (key, v, _): (In<'_, i64>, In<'_, i64>, In<'_, i64>),
        out: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let key = key.value().copied().unwrap_or(-1);
        assert!(self.seen == 0 || (key == self.key && out.valid()));
        say(format!("stop {key} after {} with {:?}", self.seen, v.value()));
        Ok(())
    }
}

node! {
    /// The value, and 3 us later its negation.
    Waiter, 21, { wakes: Wakes = Wakes::new() },
    (v: i64) -> i64,
    |own, out, cx| {
        if let Some(value) = v.value() && v.modified() {
            own.wakes.at(cx.now() + 3);
            out.write(*value);
        } else if v.lost() {
            out.invalidate();
        } else if let Some(value) = v.value() && own.wakes.delivered() {
            out.write(value.wrapping_neg());
        }
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
}

node! {
    /// 7, when it starts.
    Soon, 22, { wakes: Wakes = Wakes::new() },
    (_v: i64) -> i64,
    |own, out, _cx| {
        if own.wakes.delivered() {
            out.write(7);
        }
    }
    const STARTS: bool = true;

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now());
        Ok(())
    }
}

node! {
    /// Which of two there is, and how often it looked.
    Both, 23, { seen: i64 = 0 },
    (a: i64, b: i64) -> i64,
    |own, out, _cx| {
        own.seen += 1;
        let [a, b] = [a, b].map(|input| input.value().copied().unwrap_or(0));
        out.write(own.seen * 10_000 + a * 100 + b);
    }
}

node! {
    Pair, 24, {},
    (a: i64, b: i64) -> i64,
    |_own, out, _cx| {
        if let (Some(a), Some(b)) = (a.value(), b.value()) {
            out.write(a * 100 + b);
        }
    }
}

node! {
    Lone, 25, {},
    (a: i64, b: i64) -> i64,
    |_own, out, _cx| {
        if a.valid() {
            out.write(b.value().copied().unwrap_or(0));
        }
    }
}

node! {
    /// Gives nothing up to 10.
    Silent, 26, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&value) = v.value() && value > 10 {
            out.write(value);
        }
    }
}

node! {
    Count, 27, { seen: i64 = 0 },
    (v: i64) -> i64,
    |own, out, _cx| {
        if let Some(value) = v.value() {
            own.seen += 1;
            out.write(own.seen * 100 + value);
        }
    }
}

node! {
    Cell, 28, { seen: i64 = 0 },
    (v: i64, base: i64) -> i64,
    |own, out, _cx| {
        if let (Some(value), Some(base)) = (v.value(), base.value()) {
            own.seen += 1;
            out.write(value * 10 + base + own.seen * 1000);
        }
    }
}

node! {
    Div, 29, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&value) = v.value() {
            say(format!("div {value}"));
            let by_zero = Fault::new("numeric.division_by_zero", Self::DESC.at);
            out.write(12_i64.checked_div(value).ok_or(by_zero)?);
        }
    }
}

/// How many keys a [`Row`] can have.
const DIGITS: i64 = 4;

/// The digits of a number, as the entries of a row: the last one is key 0, and
/// 0 is no key.
pub fn digits(number: i64) -> impl Iterator<Item = (i64, i64)> {
    (0..DIGITS).map(move |key| (key, number / 10_i64.pow(key as u32) % 10))
}

node! {
    /// A dictionary for one number: its [`digits`].
    Row, 30, {},
    (number: i64) -> Dict<i64, i64>,
    |_own, out, _cx| {
        let number = number.value().copied().unwrap_or(0);
        for (key, digit) in digits(number) {
            if digit > 0 {
                out.set(key, digit);
            } else {
                out.remove(key);
            }
        }
        if number == 0 {
            out.clear();
        }
    }
}

/// A dictionary of dictionaries: a [`Row`] for each number.
pub fn rows(wiring: &mut Wiring, numbers: Wire<Dict<i64, i64>>) -> Wire<Dict<i64, Dict<i64, i64>>> {
    wiring.map(ROWS, Join::Inner, (numbers,), |inner, (number,)| {
        inner.node::<Row>((), (number,))
    })
}

/// `map(f, d)`, for an `f` of one node.
pub fn over<P: Piece<Consts = (), In = (i64,), Out = i64>>(script: Script<Vec<Act>>) -> Wiring {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, script);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        inner.node::<P>((), (v,))
    });
    wiring.result(made);
    wiring
}

/// `map(f, a, b)`, in the same way.
fn over_two<P: Piece<Consts = (), In = (i64, i64), Out = i64>>(
    join: Join,
    a: Script<Vec<Act>>,
    b: Script<Vec<Act>>,
) -> Wiring {
    let mut wiring = Wiring::new();
    let (a, b) = (dict(&mut wiring, a), dict(&mut wiring, b));
    let made = wiring.map(MAP, join, (a, b), |inner, (a, b)| {
        inner.node::<P>((), (a, b))
    });
    wiring.result(made);
    wiring
}

/// `map(fn(key, v) => hooked(key, v, base), d)`
pub fn hooked(d: Script<Vec<Act>>, base: Script<i64>) -> Wiring {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, d);
    let base = value(&mut wiring, base);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let key = inner.key();
        let base = inner.outer(base);
        inner.node::<Hooked>((), (key, v, base))
    });
    wiring.result(made);
    wiring
}

/// Start, stop, fresh state, and a connection from outside. In its `stop` a
/// member finds its entry gone (MAP-7): hgraph shows it valid still (#2151).
pub fn life() {
    let d = vec![
        (1, vec![Set(1, 1)]),
        (2, vec![Remove(1), Set(2, 2)]),
        (3, vec![Set(3, 3)]),
        (5, vec![Remove(2), Remove(3), Set(1, 5)]),
    ];
    said();
    gives::<Dict<i64, i64>>(
        hooked(d, vec![(1, 1), (4, 2)]),
        &[
            "1 {1: 111}",
            "2 {2: 211} -1",
            "3 {3: 311}",
            "4 {2: 222, 3: 322}",
            "5 {1: 521} -2 -3",
        ],
    );
    let mut told = said();
    // No order of two members is promised.
    told[4..6].sort_unstable();
    let start = "start with 0";
    let expected = [
        start,
        "stop 1 after 1 with None",
        start,
        start,
        "stop 2 after 2 with None",
        "stop 3 after 2 with None",
        start,
        // The graph around ends, and the key is there.
        "stop 1 after 1 with Some(5)",
    ];
    // The two that leave at 5 stop before the one that comes starts.
    assert_eq!(told[..4], expected[..4]);
    assert_eq!(told[4..], expected[4..]);
}

/// A wake 3 us after each value. Two members leave before theirs.
pub fn timed() {
    let d = vec![
        (1, vec![Set(1, 1), Set(2, 2)]),
        (3, vec![Remove(1)]),
        (4, vec![Set(1, 4), Remove(2)]),
        (5, vec![Set(2, 6), Remove(1)]),
    ];
    let expected = [
        "1 {1: 1, 2: 2}",
        "3 {} -1",
        "4 {1: 4} -2",
        "5 {2: 6} -1",
        "8 {2: -6}",
    ];
    gives::<Dict<i64, i64>>(over::<Waiter>(d), &expected);
}

/// A wake at `0s` in `start` runs in the same cycle.
pub fn soon() {
    let d = vec![(1, vec![Set(1, 1)]), (2, vec![Remove(1), Set(2, 2)])];
    gives::<Dict<i64, i64>>(over::<Soon>(d), &["1 {1: 7}", "2 {2: 7} -1"]);
}

/// A key that moves between two dictionaries keeps its member with `.outer`,
/// and gets a new one with `.inner`.
pub fn joins() {
    let a = vec![
        (1, vec![Set(1, 1), Set(2, 2)]),
        (2, vec![Remove(1)]),
        (4, vec![Set(1, 4)]),
    ];
    let b = vec![
        (1, vec![Set(2, 5)]),
        (2, vec![Set(1, 7), Set(2, 5)]),
        (5, vec![Remove(1)]),
    ];
    gives::<Dict<i64, i64>>(
        over_two::<Both>(Join::Outer, a.clone(), b.clone()),
        &[
            "1 {1: 10100, 2: 10205}",
            "2 {1: 20007, 2: 20205}",
            "4 {1: 30407}",
            "5 {1: 40400}",
        ],
    );
    gives::<Dict<i64, i64>>(
        over_two::<Both>(Join::Inner, a, b),
        &["1 {2: 10205}", "2 {2: 20205}", "4 {1: 10407}", "5 {} -1"],
    );
}

/// No key in common, at first.
pub fn disjoint() {
    let a = vec![(1, vec![Set(1, 1)]), (3, vec![Set(1, 2)])];
    let b = vec![(2, vec![Set(2, 2)]), (3, vec![Remove(2), Set(1, 3)])];
    gives::<Dict<i64, i64>>(over_two::<Pair>(Join::Inner, a, b), &["1 {}", "3 {1: 203}"]);
}

/// A key without a value leaves, and another comes: that is no cell (MAP-10).
pub fn waits() {
    let a = vec![(1, vec![Set(1, 1)])];
    let b = vec![(1, vec![Set(2, 2)]), (2, vec![Remove(2), Set(3, 1)])];
    gives::<Dict<i64, i64>>(over_two::<Lone>(Join::Outer, a, b), &["1 {1: 0}"]);
}

/// A member that gives nothing at first. While no entry has a value, the
/// dictionary has none (MAP-10).
pub fn quiet() {
    let d = vec![
        (1, vec![Set(1, 1), Set(2, 20)]),
        (2, vec![Set(1, 30), Remove(2)]),
        (3, vec![Set(2, 3)]),
        (4, vec![Remove(1)]),
        (5, vec![Remove(2)]),
    ];
    gives::<Dict<i64, i64>>(
        over::<Silent>(d),
        &["1 {2: 20}", "2 {1: 30} -2", "4 lost {} -1", "5 {}"],
    );
}

/// A dictionary that is emptied and filled again.
pub fn emptied() {
    let d = vec![
        (1, vec![Set(1, 1), Set(2, 2)]),
        (2, vec![Set(2, 5)]),
        (3, vec![Clear]),
        (4, vec![Set(1, 3)]),
    ];
    gives::<Dict<i64, i64>>(
        over::<Count>(d),
        &[
            "1 {1: 101, 2: 102}",
            "2 {2: 205}",
            "3 {} -1 -2",
            "4 {1: 103}",
        ],
    );
}

/// A key that leaves and comes back in one evaluation keeps its member. One
/// that comes and leaves gets none.
pub fn restored() {
    let d = vec![
        (1, vec![Set(1, 1)]),
        (2, vec![Remove(1), Set(1, 2)]),
        (3, vec![Set(5, 1), Remove(5)]),
    ];
    said();
    gives::<Dict<i64, i64>>(hooked(d, vec![(1, 0)]), &["1 {1: 101}", "2 {1: 202}"]);
    assert_eq!(said(), ["start with 0", "stop 1 after 2 with Some(2)"]);
}

/// A `map` in a `map`, with a connection from two graphs up. The rows have the
/// keys 0 and 1, as [`digits`].
pub fn nested() {
    let mut wiring = Wiring::new();
    let numbers = vec![
        (1, vec![Set(1, 21)]),
        (2, vec![Remove(1), Set(2, 3)]),
        (4, vec![Set(1, 1), Remove(2)]),
    ];
    let numbers = dict(&mut wiring, numbers);
    let base = value(&mut wiring, vec![(1, 1)]);
    let rows = rows(&mut wiring, numbers);
    let made = wiring.map(OUTER, Join::Inner, (rows,), |inner, (row,)| {
        let base = inner.outer(base);
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            let base = inner.outer(base);
            inner.node::<Cell>((), (v, base))
        })
    });
    wiring.result(made);
    gives::<Dict<i64, Dict<i64, i64>>>(
        wiring,
        &[
            "1 {1: {0: 1011, 1: 1021}}",
            "2 {2: {0: 1031}} -1",
            "4 {1: {0: 1011}} -2",
        ],
    );
}

/// In its `stop` a member of a member finds its entry gone where its own
/// dictionary lost the key, and where that dictionary itself has left (MAP-7).
fn leaving() {
    let mut wiring = Wiring::new();
    let numbers = vec![
        (1, vec![Set(1, 21), Set(2, 3)]),
        (2, vec![Set(1, 1)]),
        (3, vec![Remove(1)]),
    ];
    let numbers = dict(&mut wiring, numbers);
    let base = value(&mut wiring, vec![(1, 0)]);
    let rows = rows(&mut wiring, numbers);
    let made = wiring.map(OUTER, Join::Inner, (rows,), |inner, (row,)| {
        let base = inner.outer(base);
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            let (key, base) = (inner.key(), inner.outer(base));
            inner.node::<Hooked>((), (key, v, base))
        })
    });
    wiring.result(made);
    said();
    let expected = [
        "1 {1: {0: 101, 1: 201}, 2: {0: 301}}",
        "2 {1: {0: 102} -1}",
        "3 {} -1",
    ];
    gives::<Dict<i64, Dict<i64, i64>>>(wiring, &expected);
    let mut told = said();
    told.retain(|told| told.starts_with("stop"));
    let expected = [
        "stop 1 after 1 with None",
        "stop 0 after 2 with None",
        "stop 0 after 1 with Some(3)",
    ];
    assert_eq!(told, expected);
}

/// A failure in one member. The others that are due run all the same, in any
/// order, and then it leaves the `map` (MAP-12).
pub fn broken() {
    said();
    let d = vec![
        (1, vec![Set(1, 1)]),
        (2, vec![Set(2, 0), Set(1, 3), Set(3, 4)]),
    ];
    let (cells, ended) = cells(over::<Div>(d), Dict::<i64, i64>::change);
    assert_eq!(cells, ["1 {1: 12}"]);
    let Failures { first, stop } = ended.expect_err("it fails");
    assert_eq!(first.code, "numeric.division_by_zero");
    assert_eq!((first.node, steps(&first)), (Div::DESC, vec![("map", 2)]));
    assert_eq!(stop, None);
    let mut told = said();
    told.sort_unstable();
    assert_eq!(told, ["div 0", "div 1", "div 3", "div 4"]);
}

/// The path of a failure: the name of each `map`, and the key.
pub fn steps(failure: &Failure) -> Vec<(&'static str, i64)> {
    let steps = failure.path.steps.iter();
    let number = |key: &str| key.parse().expect("the key is an `int`");
    steps
        .map(|step| (step.node.name, number(&step.key)))
        .collect()
}

/// All of the small programs.
pub const SMALL: [(&str, fn()); 14] = [
    ("life", life),
    ("timed", timed),
    ("soon", soon),
    ("joins", joins),
    ("disjoint", disjoint),
    ("waits", waits),
    ("quiet", quiet),
    ("emptied", emptied),
    ("restored", restored),
    ("nested", nested),
    ("leaving", leaving),
    ("broken", broken),
    ("told", told_at_start),
    ("ages", ages),
];

/// Two graphs further in, what is around is new to a member that starts later,
/// and to no other.
fn told_at_start() {
    let mut wiring = Wiring::new();
    let numbers = vec![(1, vec![Set(1, 1)]), (3, vec![Set(1, 21)])];
    let numbers = dict(&mut wiring, numbers);
    let base = value(&mut wiring, vec![(1, 5)]);
    let rows = rows(&mut wiring, numbers);
    let made = wiring.map(OUTER, Join::Inner, (rows,), |inner, (row,)| {
        let base = inner.outer(base);
        inner.map(INNER, Join::Inner, (row,), |inner, (_,)| {
            let base = inner.outer(base);
            inner.node::<Since>((), (base,))
        })
    });
    wiring.result(made);
    gives::<Dict<i64, Dict<i64, i64>>>(wiring, &["1 {1: {0: 0}}", "3 {1: {1: 0}}"]);
}

node! {
    /// How long ago its input was published, when it runs.
    Since, 31, {},
    (v: i64) -> i64,
    |_own, out, cx| {
        assert!(v.modified() && !v.lost());
        out.write(cx.now() - v.last_modified().unwrap_or(0));
    }
}

node! {
    /// The sum of two, for the ticks of the first alone.
    Sampled, 33, {},
    (v: i64, base: i64) -> i64,
    |_own, out, _cx| {
        if let (Some(v), Some(base)) = (v.value(), base.value()) {
            out.write(v + base);
        }
    }
    const PASSIVE: u64 = 0b10;
}

/// What a node finds at an input, and how long ago it was published.
fn found(input: In<'_, i64>, now: Time) -> String {
    let value = input.value().map_or("-".to_owned(), i64::to_string);
    let since = input.last_modified();
    let since = since.map_or(String::new(), |since| format!(" {} ago", now - since));
    let new = if input.modified() { " new" } else { "" };
    let lost = if input.lost() { " lost" } else { "" };
    format!("{value}{since}{new}{lost}")
}

node! {
    /// Tells what it finds at each input, when it runs and in its `stop`.
    Finds, 34, {},
    (key: i64, a: i64, b: i64, base: i64) -> i64,
    |_own, out, cx| {
        let [a, b, base] = [a, b, base].map(|input| found(input, cx.now()));
        let key = key.value().copied().unwrap_or(-1);
        say(format!("run {key}: {a}, {b}, {base}"));
        out.write(key);
    }
    const STOPS: bool = true;

    fn stop(
        &mut self,
        (): &(),
        (key, a, b, base): (In<'_, i64>, In<'_, i64>, In<'_, i64>, In<'_, i64>),
        _: In<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let [a, b, base] = [a, b, base].map(|input| found(input, cx.now()));
        let key = key.value().copied().unwrap_or(-1);
        say(format!("stop {key}: {a}, {b}, {base}"));
        Ok(())
    }
}

/// What a member counts from its start on is as old as the member, in later
/// cycles and in its `stop` too (CTRL-2, END-6).
fn ages() {
    let mut wiring = Wiring::new();
    let a = vec![
        (1, vec![Set(1, 1)]),
        (5, vec![Set(1, 2), Set(2, 3)]),
        (8, vec![Remove(1), Remove(2)]),
    ];
    let a = dict(&mut wiring, a);
    let b = dict(
        &mut wiring,
        vec![(2, vec![Set(1, 4)]), (3, vec![Set(2, 5)])],
    );
    let base = value(&mut wiring, vec![(1, 6)]);
    let made = wiring.map(MAP, Join::Outer, (a, b), |inner, (a, b)| {
        let (key, base) = (inner.key(), inner.outer(base));
        inner.node::<Finds>((), (key, a, b, base))
    });
    wiring.result(made);
    said();
    gives::<Dict<i64, i64>>(
        wiring,
        &[
            "1 {1: 1}",
            "2 {1: 1}",
            "3 {2: 2}",
            "5 {1: 1, 2: 2}",
            "8 {1: 1, 2: 2}",
        ],
    );
    let mut told = said();
    // No order of two members is promised.
    told[3..5].sort_unstable();
    told[5..7].sort_unstable();
    told[7..].sort_unstable();
    let expected = [
        "run 1: 1 0 ago new, -, 6 0 ago new",
        "run 1: 1 1 ago, 4 0 ago new, 6 1 ago",
        // It starts at 3, and `base` was published at 1.
        "run 2: -, 5 0 ago new, 6 0 ago new",
        "run 1: 2 0 ago new, 4 3 ago, 6 4 ago",
        "run 2: 3 0 ago new, 5 2 ago, 6 2 ago",
        "run 1: - lost, 4 6 ago, 6 7 ago",
        "run 2: - lost, 5 5 ago, 6 5 ago",
        // The graph around ends in the cycle in which the entries left.
        "stop 1: - lost, 4 6 ago, 6 7 ago",
        "stop 2: - lost, 5 5 ago, 6 5 ago",
    ];
    assert_eq!(told, expected);
}

node! {
    /// Ten times the size of a dictionary, and a value.
    Size, 35, {},
    (v: i64, d: Dict<i64, i64>) -> i64,
    |_own, out, _cx| {
        let size = d.keys().count() as i64;
        out.write(size * 10 + v.value().copied().unwrap_or(0));
    }
}

node! {
    /// Tells its key 3 us after its start, with what it finds, and when it stops.
    Later, 36, { wakes: Wakes = Wakes::new() },
    (key: i64, v: i64) -> i64,
    |own, out, cx| {
        let key = key.value().copied().unwrap_or(-1);
        if own.wakes.delivered() {
            say(format!("woke {key}: {}", found(v, cx.now())));
        }
        out.write(cx.now());
    }
    const STARTS: bool = true;
    const STOPS: bool = true;

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now() + 3);
        Ok(())
    }

    fn stop(
        &mut self,
        (): &(),
        (key, _): (In<'_, i64>, In<'_, i64>),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say(format!("stop {}", key.value().copied().unwrap_or(-1)));
        Ok(())
    }
}

node! {
    /// Its input, where 0 clears its value.
    Clears, 37, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        match v.value() {
            Some(0) => out.invalidate(),
            Some(value) => out.write(*value),
            None => {}
        }
    }
}

// --- Random runs against a model ---

/// Random numbers, the same for the same seed.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Random(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed + 1))
    }

    pub fn below(&mut self, limit: u64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit) as i64
    }
}

/// All that a node finds at an input.
#[derive(Clone, Copy, Default)]
struct Seen {
    value: Option<i64>,
    modified: bool,
    lost: bool,
    since: Option<Time>,
}

impl Seen {
    fn of(input: In<'_, i64>) -> Self {
        Seen {
            value: input.value().copied(),
            modified: input.modified(),
            lost: input.lost(),
            since: input.last_modified().map(|time| time - START),
        }
    }

    fn changed(self) -> bool {
        self.modified || self.lost
    }
}

/// What a [`Teller`] does with its output, from all that it finds.
enum Told {
    Writes(i64),
    Loses,
    Nothing,
}

fn told(key: i64, seen: i64, inputs: &[Seen]) -> Told {
    let mut mixed = key * 10_000 + seen;
    let mut sum = 0;
    for input in inputs {
        sum += input.value.unwrap_or(0);
        let parts = [
            input.value.unwrap_or(-1),
            i64::from(input.modified) + 2 * i64::from(input.lost),
            input.since.unwrap_or(-1),
        ];
        for part in parts {
            mixed = (mixed * 1_000_003 + part) % 1_000_000_007;
        }
    }
    match sum % 7 {
        3 => Told::Loses,
        5 => Told::Nothing,
        _ => Told::Writes(mixed),
    }
}

node! {
    /// Tells all that it finds at its inputs, and how often it ran.
    Teller, 32, { seen: i64 = 0 },
    (key: i64, a: i64, b: i64, c: i64, d: i64) -> i64,
    |own, out, _cx| {
        own.seen += 1;
        let inputs = [key, a, b, c, d].map(Seen::of);
        assert!(inputs.iter().any(|input| input.changed()), "it was woken for nothing");
        let key = inputs[0].value.unwrap_or(-1);
        match told(key, own.seen, &inputs[1..]) {
            Told::Writes(value) => out.write(value),
            Told::Loses => out.invalidate(),
            Told::Nothing => {}
        }
    }
}

/// What happened to a value in one cycle.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    Written,
    Lost,
}

/// A dictionary that a source writes, as the model has it.
#[derive(Default)]
struct Source {
    script: Script<Vec<Act>>,
    /// Each key with its value and when it was set.
    held: BTreeMap<i64, (i64, Time)>,
    /// The keys that were there before this cycle and are gone.
    gone: Vec<i64>,
    begun: bool,
}

impl Source {
    /// Does something at random at `now`, or nothing.
    fn act(&mut self, random: &mut Random, now: Time, keys: u64, values: u64) {
        self.gone.clear();
        if random.below(3) == 0 {
            return;
        }
        let before: Vec<i64> = self.held.keys().copied().collect();
        let mut acts = Vec::new();
        for _ in 0..=random.below(4) {
            let key = random.below(keys);
            match random.below(30) {
                0 => {
                    self.begun = true;
                    self.held.clear();
                    acts.push(Clear);
                }
                1..12 => {
                    self.held.remove(&key);
                    acts.push(Remove(key));
                }
                _ => {
                    let value = random.below(values);
                    self.begun = true;
                    self.held.insert(key, (value, now));
                    acts.push(Set(key, value));
                }
            }
        }
        self.gone = before;
        self.gone.retain(|key| !self.held.contains_key(key));
        self.script.push((now, acts));
    }

    /// What a member that started at `started` finds at the entry of a key.
    fn entry(&self, key: i64, started: Time, now: Time) -> Seen {
        let Some(&(value, set)) = self.held.get(&key) else {
            let lost = started != now && self.gone.contains(&key);
            return Seen {
                lost,
                ..Seen::default()
            };
        };
        // What is older counts from the start (CTRL-2, END-6).
        let since = started.max(set);
        Seen {
            value: Some(value),
            modified: since == now,
            lost: false,
            since: Some(since),
        }
    }
}

/// A member of a [`Teller`] and a [`Waiter`], as the model has it.
#[derive(Default)]
struct Member {
    started: Time,
    seen: i64,
    told: Option<i64>,
    wake: Time,
    out: Option<i64>,
}

impl Member {
    fn new(started: Time) -> Self {
        Member {
            started,
            ..Member::default()
        }
    }

    fn cycle(&mut self, key: i64, inputs: &[Seen], now: Time) -> Change {
        let mut told = Change::None;
        if self.started == now || inputs.iter().any(|input| input.changed()) {
            self.seen += 1;
            match self::told(key, self.seen, inputs) {
                Told::Writes(value) => {
                    self.told = Some(value);
                    told = Change::Written;
                }
                Told::Loses if self.told.take().is_some() => told = Change::Lost,
                Told::Loses | Told::Nothing => {}
            }
        }
        let woken = self.wake == now;
        if woken {
            self.wake = 0;
        }
        match told {
            Change::Written => {
                self.wake = now + 3;
                self.out = self.told;
                Change::Written
            }
            Change::Lost if self.out.take().is_some() => Change::Lost,
            Change::None if woken && self.told.is_some() => {
                self.out = self.told.map(|value| -value);
                Change::Written
            }
            Change::Lost | Change::None => Change::None,
        }
    }
}

/// A dictionary that a `map` gives, as the model has it: what its readers find
/// (MAP-10).
#[derive(Default)]
struct Level {
    begun: bool,
    valid: bool,
    /// The entries that were written in this cycle, and the keys that lost one.
    written: Vec<(i64, String)>,
    lost: Vec<i64>,
}

impl Level {
    fn note(&mut self, key: i64, change: Change, text: impl FnOnce() -> String) {
        match change {
            Change::Written => self.written.push((key, text())),
            Change::Lost => self.lost.push(key),
            Change::None => {}
        }
    }

    /// Ends the cycle, from whether each entry that is there has a value. Gives
    /// the text of the change too.
    fn settle(&mut self, begun: bool, entries: impl IntoIterator<Item = bool>) -> (Change, String) {
        self.begun |= begun;
        let (mut none, mut any) = (true, false);
        for valid in entries {
            none = false;
            any |= valid;
        }
        let ticks = !(self.written.is_empty() && self.lost.is_empty());
        let was = std::mem::replace(&mut self.valid, self.begun && (none || any));
        let change = match (self.valid, was) {
            (true, false) => Change::Written,
            (true, true) if ticks => Change::Written,
            (false, true) => Change::Lost,
            _ => Change::None,
        };
        let text = changed(
            std::mem::take(&mut self.written),
            std::mem::take(&mut self.lost),
        );
        (change, text)
    }
}

/// The cell of a cycle, with the whole value after it.
fn cell(
    now: Time,
    (change, text): (Change, String),
    whole: impl FnOnce() -> String,
) -> Option<String> {
    let lost = match change {
        Change::None => return None,
        Change::Written => "",
        Change::Lost => "lost ",
    };
    Some(format!("{now} {lost}{text} of {}", whole()))
}

/// Compares a run with the cells of its model.
fn agrees<T: Shown>(wiring: Wiring, expected: &[String], seed: u64) {
    let cell = |result: In<'_, T>| format!("{} of {}", T::change(result), T::whole(result));
    let (cells, ended) = cells(wiring, cell);
    assert_eq!(ended, Ok(()));
    for (made, expected) in cells.iter().zip(expected) {
        assert_eq!(made, expected, "with seed {seed}");
    }
    assert_eq!(cells.len(), expected.len(), "with seed {seed}");
}

fn text(value: Option<i64>) -> String {
    value.map_or("-".to_owned(), |value| value.to_string())
}

/// Which keys have a member.
fn joined(join: Join, a: bool, b: bool) -> bool {
    match join {
        Join::Inner => a && b,
        Join::Outer => a || b,
        Join::Left => a,
    }
}

/// Two dictionaries of 12 keys with several changes in one evaluation, and a
/// value from outside. A member has state and a timer, and tells all that it
/// finds.
pub fn random(seed: u64, steps: Time) {
    const KEYS: u64 = 12;
    let mut random = Random::new(seed);
    let join = [Join::Inner, Join::Outer, Join::Left][seed as usize % 3];
    let (mut a, mut b, mut base) = (Source::default(), Source::default(), Source::default());
    let mut members: BTreeMap<i64, Member> = BTreeMap::new();
    let mut result = Level::default();
    let mut expected = Vec::new();
    // The last timers fire after the last change.
    for now in 1..steps + 4 {
        if now <= steps {
            a.act(&mut random, now, KEYS, 50);
            b.act(&mut random, now, KEYS, 50);
        } else {
            a.gone.clear();
            b.gone.clear();
        }
        if now <= steps && random.below(5) == 0 {
            // One key that never leaves.
            let value = random.below(9);
            base.held.insert(0, (value, now));
            base.script.push((now, vec![Set(0, value)]));
        }
        for key in 0..KEYS as i64 {
            let live = joined(join, a.held.contains_key(&key), b.held.contains_key(&key));
            if !live {
                if members
                    .remove(&key)
                    .is_some_and(|member| member.out.is_some())
                {
                    result.lost.push(key);
                }
                continue;
            }
            let member = members.entry(key).or_insert_with(|| Member::new(now));
            let started = member.started;
            let inputs = [
                a.entry(key, started, now),
                b.entry(key, started, now),
                base.entry(0, started, now),
                base.entry(0, started, now),
            ];
            let change = member.cycle(key, &inputs, now);
            result.note(key, change, || text(member.out));
        }
        let entries = members.values().map(|member| member.out.is_some());
        // MAP-5: without the first there is no set of keys to take.
        let begun = a.begun || (b.begun && join != Join::Left);
        let settled = result.settle(begun, entries);
        let whole = || braces(members.iter().map(|(key, member)| (*key, text(member.out))));
        expected.extend(cell(now, settled, whole));
    }

    let mut wiring = Wiring::new();
    let (a, b) = (dict(&mut wiring, a.script), dict(&mut wiring, b.script));
    let base = value(&mut wiring, values(base));
    let made = wiring.map(MAP, join, (a, b), |inner, (a, b)| {
        let (key, base) = (inner.key(), inner.outer(base));
        let told = inner.node::<Teller>((), (key, a, b, base, base));
        inner.node::<Waiter>((), (told,))
    });
    wiring.result(made);
    agrees::<Dict<i64, i64>>(wiring, &expected, seed);
}

/// The script of a source of values, from one of key 0.
fn values(source: Source) -> Script<i64> {
    let value = |(now, acts): (Time, Vec<Act>)| match acts[..] {
        [Set(_, value)] => (now, value),
        _ => unreachable!("only `Set` is there"),
    };
    source.script.into_iter().map(value).collect()
}

/// A member of the outer `map`, as the model has it.
#[derive(Default)]
struct OuterMember {
    members: BTreeMap<i64, Member>,
    result: Level,
    /// The keys of its row in the last cycle.
    row: Vec<i64>,
}

/// A `map` in a `map`. The outer one splits a dictionary of rows and one of
/// numbers. The inner one splits the member's own row, which may leave while
/// the member stays, and a dictionary from outside.
pub fn random_nested(seed: u64, steps: Time) {
    const KEYS: u64 = 5;
    let mut random = Random::new(seed);
    let [outer, inner] = [seed % 2, seed / 2 % 2].map(|n| [Join::Outer, Join::Inner][n as usize]);
    let (mut numbers, mut others) = (Source::default(), Source::default());
    let (mut side, mut base) = (Source::default(), Source::default());
    let mut members: BTreeMap<i64, OuterMember> = BTreeMap::new();
    let mut result = Level::default();
    let mut expected = Vec::new();
    for now in 1..steps + 4 {
        if now <= steps {
            numbers.act(&mut random, now, KEYS, 10_000);
            others.act(&mut random, now, KEYS, 50);
            side.act(&mut random, now, KEYS, 50);
        } else {
            for source in [&mut numbers, &mut others, &mut side] {
                source.gone.clear();
            }
        }
        if now <= steps && random.below(5) == 0 {
            let value = random.below(9);
            base.held.insert(0, (value, now));
            base.script.push((now, vec![Set(0, value)]));
        }
        for key in 0..KEYS as i64 {
            let number = numbers.held.get(&key).copied();
            if !joined(outer, number.is_some(), others.held.contains_key(&key)) {
                if members
                    .remove(&key)
                    .is_some_and(|member| member.result.valid)
                {
                    result.lost.push(key);
                }
                continue;
            }
            let new = !members.contains_key(&key);
            let member = members.entry(key).or_default();
            let row: BTreeMap<i64, i64> = number.iter().flat_map(|row| digits(row.0)).collect();
            let set = number.map_or(0, |(_, set)| set);
            for at in 0..KEYS as i64 {
                let digit = row.get(&at).copied().filter(|digit| *digit > 0);
                if !joined(inner, digit.is_some(), side.held.contains_key(&at)) {
                    let gone = member.members.remove(&at);
                    if gone.is_some_and(|member| member.out.is_some()) {
                        member.result.lost.push(at);
                    }
                    continue;
                }
                let cell = member.members.entry(at).or_insert_with(|| Member::new(now));
                let started = cell.started;
                let since = started.max(set);
                let mine = Seen {
                    value: digit,
                    modified: digit.is_some() && since == now,
                    lost: digit.is_none() && started != now && member.row.contains(&at),
                    since: digit.map(|_| since),
                };
                let inputs = [
                    mine,
                    side.entry(at, started, now),
                    others.entry(key, started, now),
                    base.entry(0, started, now),
                ];
                let change = cell.cycle(at, &inputs, now);
                member.result.note(at, change, || text(cell.out));
            }
            member.row = row
                .iter()
                .filter(|(_, digit)| **digit > 0)
                .map(|(at, _)| *at)
                .collect();
            debug_assert!(!new || member.result.lost.is_empty());
            let entries = member.members.values().map(|cell| cell.out.is_some());
            let begun = number.is_some() || side.begun;
            let (change, text) = member.result.settle(begun, entries);
            result.note(key, change, || text);
        }
        let entries = members.values().map(|member| member.result.valid);
        let settled = result.settle(numbers.begun || others.begun, entries);
        let whole = || {
            let row = |member: &OuterMember| {
                let cells = member.members.iter();
                braces(cells.map(|(at, cell)| (*at, text(cell.out))))
            };
            braces(members.iter().map(|(key, member)| (*key, row(member))))
        };
        expected.extend(cell(now, settled, whole));
    }

    let mut wiring = Wiring::new();
    let numbers = dict(&mut wiring, numbers.script);
    let others = dict(&mut wiring, others.script);
    let side = dict(&mut wiring, side.script);
    let base = value(&mut wiring, values(base));
    let rows = rows(&mut wiring, numbers);
    let made = wiring.map(OUTER, outer, (rows, others), |graph, (row, other)| {
        let (side, base) = (graph.outer(side), graph.outer(base));
        graph.map(INNER, inner, (row, side), |graph, (mine, side)| {
            let (key, other, base) = (graph.key(), graph.outer(other), graph.outer(base));
            let told = graph.node::<Teller>((), (key, mine, side, other, base));
            graph.node::<Waiter>((), (told,))
        })
    });
    wiring.result(made);
    agrees::<Dict<i64, Dict<i64, i64>>>(wiring, &expected, seed);
}
