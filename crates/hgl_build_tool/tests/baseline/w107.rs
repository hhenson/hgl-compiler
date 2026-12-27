//! The hand-wired Rust engine graphs for the W107 baseline (hgl-compiler#3611).

use hgl_engine::{NodeDesc, Place};

/// Window and dictionary cases of the W107 baseline.
pub(super) const COLLECTIONS: &[crate::Case] = collections::CASES;
/// Scalar cycle cases of the W107 baseline.
pub(super) const CYCLES: &[crate::Case] = cycles::CASES;
/// Lifecycle cases of the W107 baseline.
pub(super) const LIFECYCLE: &[crate::Case] = lifecycle::CASES;

/// Places the hand-wired node in the HGL program it represents.
const fn at(file: &'static str, name: &'static str, line: u32) -> NodeDesc {
    NodeDesc {
        name,
        at: Place { file, line },
    }
}

mod collections {
    //! Window arrivals and dictionary changes as seen by the baseline recorder.

    use std::sync::Arc;

    use hgl_engine::window::CountWindow;
    use hgl_engine::{Cx, Dict, Fault, In, NodeDesc, Out, Piece, Wiring, stored};
    use hgl_test_host::{published, simulate};

    use crate::common::members::{Act, dict};
    use crate::{Case, NUMBERS, Published};

    /// Cases of `collections.hgl` in source order.
    pub(super) const CASES: &[Case] = &[
        ("count_window", count_window, None),
        ("dictionary_delta", dictionary_delta, None),
        ("empty_and_removed_entries", empty_and_removed_entries, None),
    ];

    const fn desc(name: &'static str, line: u32) -> NodeDesc {
        super::at("collections.hgl", name, line)
    }

    node! {
        /// TYPE-11, END-9. Each input tick contributes one arrival.
        LastTwo, 4, {}, (value: i64) -> CountWindow<i64, 2>,
        |_own, out, _cx| {
            if let Some(&value) = value.value() {
                out.arrive(value);
            }
        }
    }

    node! {
        /// END-9. Read the held list only after the second arrival.
        Digits, 8, { first: bool = true }, (window: CountWindow<i64, 2, 2>) -> i64,
        |own, out, _cx| {
            // The first arrival must wake this reader even though it emits nothing.
            assert!(window.modified());
            assert_eq!(window.all_valid(), !own.first);
            own.first = false;
            if window.all_valid() {
                let mut values = window.values().expect("ready window");
                let tens = values.next().expect("oldest digit");
                let units = values.next().expect("newest digit");
                out.write(10 * tens + units);
            }
        }
    }

    fn count_window(wiring: &mut Wiring) {
        let input = wiring.replay(vec![(0, 2), (1, 4), (3, 7)]);
        let window = wiring.node::<LastTwo>((), (input,));
        let digits = wiring.node::<Digits>((), (window,));
        wiring.result(digits);
    }

    /// TYPE-11, END-9. No result below the minimum or during the gap.
    #[test]
    fn count_window_publishes_only_ready_pairs() {
        let mut wiring = Wiring::new();
        count_window(&mut wiring);
        let mut cells = Vec::new();
        simulate(&Arc::new(wiring.plan()), |time, run| {
            if let Some(value) = published::<i64>(run) {
                cells.push((time, value));
            }
        })
        .expect("the count window runs to completion");
        assert_eq!(cells, [(1, "24".to_owned()), (3, "47".to_owned())]);
    }

    node! {
        /// TYPE-16, END-3. The delta at 2us keeps the other entry.
        Entries, 21, {}, (value: i64) -> Dict<i64, i64>,
        |_own, out, _cx| {
            if let Some(&value) = value.value() {
                out.set(1, value);
                if value == 2 {
                    out.set(2, 3);
                }
            }
        }
    }

    fn dictionary_delta(wiring: &mut Wiring) {
        let input = wiring.replay(vec![(0, 2), (2, 7)]);
        let entries = wiring.node::<Entries>((), (input,));
        wiring.node::<Published>(NUMBERS, (entries,));
    }

    node! {
        /// END-3, END-7, END-8. The key can be absent in a still-valid dictionary.
        EntryStatus, 30, {}, (book: Dict<i64, i64>) -> i64,
        |_own, out, _cx| {
            if book.get(1).is_some_and(In::valid) {
                out.write(2);
            } else {
                out.write(i64::from(book.valid()));
            }
        }
    }

    fn empty_and_removed_entries(wiring: &mut Wiring) {
        let book = dict(
            wiring,
            vec![
                (0, vec![Act::Clear]),
                (1, vec![Act::Set(1, 7)]),
                (2, vec![Act::Remove(1)]),
                (3, vec![Act::Remove(1)]),
            ],
        );
        let status = wiring.node::<EntryStatus>((), (book,));
        wiring.result(status);
    }
}

mod cycles {
    //! Scalar handlers, call identity and publications.

    use hgl_engine::{Cx, Fault, NodeDesc, Out, Piece, Wiring, stored};

    use crate::common::timed::{Divides, Sum};
    use crate::{Case, DIVISION};

    /// Cases of `cycles.hgl` in source order.
    pub(super) const CASES: &[Case] = &[
        ("sampled_values_hold", sampled_values_hold, None),
        ("accumulates", accumulates, None),
        ("equal_calls_share", equal_calls_share, DIVISION),
        ("when_runs_in_order", when_runs_in_order, None),
        ("valid_controls_admission", valid_controls_admission, None),
        ("simultaneous_inputs", simultaneous_inputs, None),
        ("two_writes_make_one_publication", two_writes, None),
    ];

    const fn desc(name: &'static str, line: u32) -> NodeDesc {
        super::at("cycles.hgl", name, line)
    }

    node! {
        /// TIME-3, END-1, END-2. Gate and probe have the same passive read form.
        Sample, 4, {}, (gate: bool, data: i64) -> i64,
        |_own, out, _cx| {
            if gate.modified() && let Some(&data) = data.value() {
                out.write(data);
            }
        }
        // The second input is read on a wake but cannot cause one.
        const PASSIVE: u64 = 0b10;
    }

    fn sampled_values_hold(wiring: &mut Wiring) {
        let gate = wiring.replay(vec![(1, true), (3, true)]);
        let data = wiring.replay(vec![(0, 7), (2, 9)]);
        let probe = wiring.replay(vec![(0, true), (1, true), (2, true), (3, true)]);
        let held = wiring.node::<Sample>((), (gate, data));
        let observed = wiring.node::<Sample>((), (probe, held));
        wiring.result(observed);
    }

    node! {
        /// TIME-6, TIME-7. A modified input adds to node state.
        RunningTotal, 19, { total: i64 = 0 }, (value: i64) -> i64,
        |own, out, _cx| {
            if value.modified() && let Some(&value) = value.value() {
                own.total += value;
                out.write(own.total);
            }
        }
    }

    fn accumulates(wiring: &mut Wiring) {
        let value = wiring.replay(vec![(0, 2), (2, -1), (3, 2)]);
        let total = wiring.node::<RunningTotal>((), (value,));
        wiring.result(total);
    }

    fn equal_calls_share(wiring: &mut Wiring) {
        let divisor = wiring.replay(vec![(0, 2), (2, 3), (3, 0)]);
        // FN-3, FN-6. This graph uses a single native table row for Divides.
        let first = wiring.lifted::<Divides>((0, ""), (), (divisor,));
        let second = wiring.lifted::<Divides>((0, ""), (), (divisor,));
        assert!(first.node() == second.node(), "equal calls share an output");
        let sum = wiring.node::<Sum>((), (first, second));
        wiring.result(sum);
    }

    node! {
        /// TIME-3. The first body falls through, while the second returns.
        Handlers, 41, { offset: i64 = 0 }, (x: i64) -> i64,
        |own, out, _cx| {
            let Some(&x) = x.value() else { return Ok(()) };
            if x > 0 {
                own.offset += 10;
            }
            if x > 1 {
                out.write(own.offset + x);
                return Ok(());
            }
            out.write(own.offset - x);
        }
    }

    fn when_runs_in_order(wiring: &mut Wiring) {
        let x = wiring.replay(vec![(0, 2), (1, 1), (3, -1)]);
        let result = wiring.node::<Handlers>((), (x,));
        wiring.result(result);
    }

    node! {
        /// TIME-3, TIME-4, END-1. Fallback admission needs no valid input.
        Admitted, 53, {}, (a: i64, b: i64) -> i64,
        |_own, out, _cx| {
            if let (Some(&a), Some(&b)) = (a.value(), b.value()) {
                out.write(a + b);
            } else {
                out.write(-1);
            }
        }
    }

    fn valid_controls_admission(wiring: &mut Wiring) {
        let a = wiring.replay(vec![(0, 2), (3, 3)]);
        let b = wiring.replay(vec![(1, 5)]);
        let result = wiring.node::<Admitted>((), (a, b));
        wiring.result(result);
    }

    node! {
        /// TIME-2, TIME-3. State counts the visits, including a joint wake.
        Paired, 62, { visits: i64 = 0 }, (a: i64, b: i64) -> i64,
        |own, out, _cx| {
            if (a.modified() || b.modified()) && let (Some(&a), Some(&b)) = (a.value(), b.value()) {
                own.visits += 1;
                out.write(1000 * own.visits + 10 * a + b);
            }
        }
    }

    fn simultaneous_inputs(wiring: &mut Wiring) {
        let a = wiring.replay(vec![(0, 2), (1, 3), (3, 4)]);
        let b = wiring.replay(vec![(0, 5), (2, 7), (3, 8)]);
        let result = wiring.node::<Paired>((), (a, b));
        wiring.result(result);
    }

    node! {
        /// TIME-7, END-5. The second write reads the value of the first.
        WriteTwice, 74, {}, (value: i64) -> i64,
        |_own, out, _cx| {
            if let Some(&value) = value.value() {
                out.write(value);
                out.write(out.value().expect("the first write is visible") + 1);
            }
        }
    }

    fn two_writes(wiring: &mut Wiring) {
        let value = wiring.replay(vec![(0, 2), (2, 3)]);
        let written = wiring.node::<WriteTwice>((), (value,));
        let total = wiring.node::<RunningTotal>((), (written,));
        wiring.result(total);
    }
}

mod lifecycle {
    //! Lifecycle order and multiple timers in one evaluation.

    use std::sync::Arc;

    use hgl_engine::{
        Alarm, Cx, Fault, In, NodeDesc, Out, Piece, Scheduler, Timer, Wiring, stored,
    };
    use hgl_test_host::simulate;

    use crate::common::said::{log, say};
    use crate::{Case, no_input};

    /// Cases of `lifecycle.hgl` in source order.
    pub(super) const CASES: &[Case] = &[
        ("start_and_stop", start_and_stop, None),
        ("simultaneous_timers", simultaneous_timers, None),
    ];

    const FINAL_TOTAL: &str = "final total";

    const fn desc(name: &'static str, line: u32) -> NodeDesc {
        super::at("lifecycle.hgl", name, line)
    }

    node! {
        /// TIME-5, RUN-4, CRUN-6, CAP-6. Init precedes start and upstream stops last.
        Started, 4, { total: i64 = 2 }, (value: i64) -> i64,
        |own, out, _cx| {
            if let Some(&value) = value.value() {
                own.total += value;
                out.write(own.total);
            }
        }
        const STARTS: bool = true;
        const STOPS: bool = true;

        fn start(&mut self, (): &(), _: &mut Cx<'_>) -> Result<(), Fault> {
            self.total *= 3;
            Ok(())
        }

        fn stop(&mut self, (): &(), _: (In<'_, i64>,), _: In<'_, i64>, cx: &mut Cx<'_>) -> Result<(), Fault> {
            let at = Self::DESC.at;
            let total: i64 = cx.global_state().get(FINAL_TOTAL, at)?;
            if total != self.total {
                return Err(Fault::new("numeric.division_by_zero", at));
            }
            say("stop", i64::from(at.line), " started")
        }
    }

    node! {
        /// TIME-5, CAP-6. Stop can record the last value of a valid input.
        Remember, 18, {}, (value: i64) -> i64,
        |_own, out, _cx| {
            if let Some(&value) = value.value() {
                out.write(value);
            }
        }
        const STOPS: bool = true;

        fn stop(&mut self, (): &(), (value,): (In<'_, i64>,), _: In<'_, i64>, cx: &mut Cx<'_>) -> Result<(), Fault> {
            let at = Self::DESC.at;
            if let Some(&value) = value.value() {
                cx.global_state().put(FINAL_TOTAL, value, at)?;
            }
            say("stop", i64::from(at.line), " remember_at_stop")
        }
    }

    fn start_and_stop(wiring: &mut Wiring) {
        let input = wiring.replay(vec![(0, 1), (2, 4)]);
        let started = wiring.node::<Started>((), (input,));
        let result = wiring.node::<Remember>((), (started,));
        wiring.result(result);
    }

    /// CRUN-6. Both stop hooks ran, in reverse order, after the last publication.
    #[test]
    fn stops_run_in_reverse_order() {
        let mut wiring = Wiring::new();
        start_and_stop(&mut wiring);
        log();
        simulate(&Arc::new(wiring.plan()), |_, _| {}).expect("the run and its stops succeed");
        assert_eq!(log(), ["stop 18 remember_at_stop", "stop 4 started"]);
    }

    timed! {
        /// CAP-4, TIME-2. Each due time gives one visit and retires all its requests.
        Tagged, 33, Scheduler { visits: i64 = 0 }, () -> i64,
        start |timer, cx| {
            for (delay, tag) in [(2, Some("first")), (2, Some("second")), (2, None), (4, None)] {
                timer.after(delay, tag, false, cx, Self::DESC.at)?;
            }
        },
        |own, out, _cx| {
            if own.timer.is_scheduled_now() {
                own.visits += 1;
                out.write(10 * own.visits + i64::from(own.timer.is_scheduled()));
            }
        }
    }

    timed! {
        /// CAP-5. This alarm wakes in the scheduler's first cycle too.
        AlarmAtTwo, 48, Alarm {}, () -> i64,
        start |timer, cx| { timer.after(2, cx, Self::DESC.at)?; },
        |own, out, _cx| {
            if own.timer.is_due() {
                out.write(100);
            }
        }
    }

    node! {
        /// TIME-2, CAP-4, CAP-5. Both timers tick first, then only the scheduler.
        TimerSum, 54, { first: bool = true }, (tagged: i64, alarm: i64) -> i64,
        |own, out, _cx| {
            assert_eq!(
                (tagged.modified(), alarm.modified()),
                (true, own.first),
                "scheduler and alarm publications on this visit",
            );
            own.first = false;
            let tagged = tagged.value().expect("the scheduler has published");
            let alarm = alarm.value().expect("the alarm has published");
            out.write(tagged + alarm);
        }
    }

    fn simultaneous_timers(wiring: &mut Wiring) {
        no_input(wiring, |wiring| {
            let tagged = wiring.node::<Tagged>((), ());
            let alarm = wiring.node::<AlarmAtTwo>((), ());
            wiring.node::<TimerSum>((), (tagged, alarm))
        });
    }
}
