//! What a test keeps of a run (TST-16), and the times that a trace has only as the test
//! runs (TST-7). Part of the test host: generated tests call it.
//!
//! ```text
//! let seen = eval f(..)  --[Running::keep]-->  Recording --[expect]-->        compared with cells
//!                                                        --[compare]-->       with another run
//!                                                        --[replayed]-->      an input of a run
//!                                                        --[publications]-->  a `const fn`
//! ```

use hgl_engine::composite::Both;
use hgl_engine::types::Str;
use hgl_engine::{CapturedError, Fault, Place, Time};
use hgl_value_rules::temporal::{DateTime, Duration};

use super::assertions::{apart, settle};
use super::{Expected, Recorded, TestResult, Within};

/// The publications of the result of one run (CRUN-8).
#[derive(Clone, Debug)]
pub struct Recording<T> {
    /// When the run started.
    pub(super) start: Time,
    /// Each publication, with its time after the start.
    pub(super) cells: Vec<(Time, T)>,
}

/// One tuple of a recording, as a `const fn` has it: `tuple<datetime, T>`.
pub type Publication<T> = Both<DateTime, Both<T, ()>>;

impl<T: Recorded> Recording<T> {
    /// When the run started. An instant in an expectation counts from it (TST-7).
    pub fn start(&self) -> Time {
        self.start
    }

    /// TST-4. Holds it to a trace written out.
    pub fn expect(&self, trace: Expected<'_, T::Cell>) -> TestResult {
        self.expect_timed(&[], trace)
    }

    /// TST-7. The same where `times`, the keys of the trace, each with its place, are known
    /// only as the test runs. They have to rise. A bad option is found before they are held
    /// to that, as on hgraph (NUM-4).
    pub fn expect_timed(
        &self,
        times: &[(Time, Place)],
        mut trace: Expected<'_, T::Cell>,
    ) -> TestResult {
        Within::check(trace.within.as_ref())?;
        ordered_times(times)?;
        let mut tolerance = trace.tolerance();
        let mut seen = self.cells.iter();
        let mismatch = seen.find_map(|(time, value)| trace.compare(*time, value, &mut tolerance));
        trace.finish(mismatch)
    }

    /// TST-4, TST-16. Holds it to another recording, written to its right, by the
    /// instant and the change of each publication, each number `within` the options. Neither
    /// start is taken off.
    pub fn compare(&self, right: &Self, negated: bool, within: Option<Within>) -> TestResult {
        let within = within.as_ref();
        Within::check(within)?;
        let mut tolerance = Within::tolerance(within);
        let (mut ours, mut theirs) = (self.instants(), right.instants());
        let difference = loop {
            let (ours, theirs) = (ours.next(), theirs.next());
            let times = [ours, theirs].into_iter().flatten().map(|(time, _)| time);
            let Some(time) = times.min() else {
                break None;
            };
            let (ours, theirs) = (at_time(ours, time), at_time(theirs, time));
            if let (Some(ours), Some(theirs)) = (ours, theirs)
                && ours.agrees(theirs, &mut tolerance)
            {
                continue;
            }
            // Two runs with one start have a common time.
            let at = if self.start == right.start {
                let after = Recorded::text(&Duration::from_micros(time - self.start));
                format!("{after} from the start")
            } else {
                Recorded::text(&instant(time))
            };
            let text = |value: Option<&T>| value.map_or_else(|| "nothing".to_owned(), T::text);
            let numbers = match within {
                Some(_) => apart(&mut tolerance, false),
                None => String::new(),
            };
            break Some(format!(
                "the traces differ at {at}: the left one has {}, and the right one has {}{numbers}",
                text(ours),
                text(theirs)
            ));
        };
        settle(negated, difference)
    }
}

/// What `seen` published, where that was at `time`.
fn at_time<T>(seen: Option<(Time, &T)>, time: Time) -> Option<&T> {
    seen.filter(|(at, _)| *at == time).map(|(_, value)| value)
}

impl<T: Clone> Recording<T> {
    /// CEVAL-2. The cells of an input at `at` of a run that starts at `start`: a
    /// recording keeps its instants, and none may be before that.
    pub fn replayed(&self, start: Time, at: Place) -> Result<Vec<(Time, T)>, Fault> {
        let cells = self.instants();
        let cells: Vec<_> = cells
            .map(|(time, value)| (time - start, value.clone()))
            .collect();
        match cells.first() {
            Some((time, _)) if *time < 0 => Err(before_start(at)),
            _ => Ok(cells),
        }
    }

    /// TST-16. The list that a `const fn` is given for it.
    pub fn publications(&self) -> Vec<Publication<T>> {
        let tuples = self.instants().map(|(time, value)| Both {
            first: instant(time),
            rest: Both {
                first: value.clone(),
                rest: (),
            },
        });
        tuples.collect()
    }
}

impl<T> Recording<T> {
    /// Each publication with its instant, in microseconds from 1970.
    fn instants(&self) -> impl Iterator<Item = (Time, &T)> {
        let cells = self.cells.iter();
        cells.map(|(time, value)| (self.start + time, value))
    }
}

/// The instant of a cycle that ran.
fn instant(time: Time) -> DateTime {
    DateTime::from_micros(time).expect("a run is in the years of a datetime")
}

/// TST-7. Fails where `times`, the keys of a trace that are known only as the test runs,
/// do not rise. Each has its place. As on hgraph the failure has no code: the
/// catalogue's `trace.key_order` is that of a source.
pub(super) fn ordered_times(times: &[(Time, Place)]) -> Result<(), Fault> {
    for pair in times.windows(2) {
        if pair[0].0 >= pair[1].0 {
            let said = Str::from("the keys of a timed trace must strictly increase");
            return Err(CapturedError::made(said, None).raised_at(pair[1].1));
        }
    }
    Ok(())
}

/// TST-7, CEVAL-2, TYPE-2. The same for an input of a run that starts at `start`, from
/// which its times count. None may be before it, or too late for a `datetime`.
pub fn input_times(times: &[(Time, Place)], start: Time) -> Result<(), Fault> {
    ordered_times(times)?;
    for &(time, at) in times {
        if time < 0 {
            return Err(before_start(at));
        }
        instant(start)
            .plus(Duration::from_micros(time))
            .map_err(|fault| Fault::new(fault.code(), at))?;
    }
    Ok(())
}

/// ERR-19.
fn before_start(at: Place) -> Fault {
    Fault::new("trace.before_start", at)
}
