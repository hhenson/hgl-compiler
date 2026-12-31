//! By hand (7a/7b): a real engine and graph, a virtual clock, no system I/O.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use Deadline::{At, Never, Now};
use hgl_engine::{
    Activity, Bounds, Cx, Driver, FOREVER, Fault, Given, HostClock, In, Next, NodeDesc, NodeId,
    Out, Piece, Place, Run, Time, Wiring,
};
use hgl_io::{Completion, Deadline, Done, Inbox, Io, Kind, Loop, Op, Report, Settings};

#[derive(Debug, PartialEq)]
enum Event {
    Wait(Deadline, usize),
    Poll(u64),
    Run(Time, Vec<u64>),
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Callback {
    Open,
    Kind,
    Wait,
}

#[derive(Default)]
struct State {
    now: Time,
    steady: Time,
    jump: Option<Time>,
    meter_reads: usize,
    panic_on: usize,
    panic_in: Option<Callback>,
    fail_before_take: bool,
    reports: Vec<Report>,
    events: Vec<Event>,
    arrivals: VecDeque<(Time, u64)>,
    fail: bool,
    broken: bool,
}

#[derive(Clone, Default)]
struct Script(Arc<Mutex<State>>);

impl Script {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.state().events)
    }

    fn drive<'a>(&self, run: &'a mut Run, node: NodeId, inbox: Inbox, batch: usize) -> Loop<'a> {
        let settings = Settings {
            batch: batch.try_into().unwrap(),
            ..Settings::default()
        };
        Loop::with_io(
            run,
            node,
            inbox,
            settings,
            || Ok(Box::new(self.clone())),
            self.clone(),
        )
        .unwrap()
    }
}

impl HostClock for Script {
    fn utc(&self) -> Time {
        let broken = self.state().broken;
        assert!(!broken, "clock failed");
        self.state().now
    }
    fn steady(&self) -> Time {
        let mut s = self.state();
        s.meter_reads += 1;
        let broken = s.meter_reads == s.panic_on;
        let value = s.steady;
        drop(s);
        assert!(!broken, "meter failed");
        value
    }
}

impl Io for Script {
    fn kind(&self) -> Kind {
        let panic_in = self.state().panic_in;
        assert!(panic_in != Some(Callback::Kind), "kind failed");
        Kind::Readiness
    }
    fn submit(&mut self, tag: u64, _: Op) {
        let mut s = self.state();
        let now = s.now;
        s.arrivals.push_back((now, tag));
    }
    fn wait(
        &mut self,
        deadline: Deadline,
        limit: usize,
        into: &mut Vec<Completion>,
    ) -> io::Result<()> {
        let mut s = self.state();
        s.events.push(Event::Wait(deadline, limit));
        if s.fail {
            return Err(io::Error::other("wait failed"));
        }
        let deadline = match deadline {
            Now => s.now,
            At(at) => {
                if let Some(jump) = s.jump.take() {
                    s.now = jump;
                }
                at
            }
            Never => FOREVER,
        };
        let arrival = s
            .arrivals
            .front()
            .filter(|_| limit > 0)
            .map_or(FOREVER, |&(at, _)| at);
        let next = s.now.max(arrival.min(deadline));
        s.steady += next - s.now;
        s.now = next;
        assert!(s.now < FOREVER, "unexpected infinite wait");
        for _ in 0..limit {
            let Some(&(at, tag)) = s.arrivals.front() else {
                break;
            };
            if at > s.now {
                break;
            }
            s.arrivals.pop_front();
            into.push(Completion {
                tag,
                done: Done::Closed,
                cleanup_error: None,
            });
        }
        // Panic after appending, without poisoning the log used by stop.
        let panic_in = s.panic_in;
        drop(s);
        if panic_in == Some(Callback::Wait) {
            panic!("wait failed after {} completion", into.len());
        }
        Ok(())
    }
}

// Use the same reader with and without the engine's input filter (TIME-3).
struct Reader<const SWITCHED: bool> {
    activity: Activity,
}

type Source = Box<Reader<false>>;

impl<const SWITCHED: bool> Piece for Box<Reader<SWITCHED>> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "source",
        at: Place {
            file: "turns",
            line: 1,
        },
    };
    const SWITCHED: u64 = SWITCHED as u64;
    const SINK: bool = true;
    const STOPS: bool = true;
    type Consts = Box<(Inbox, Script)>;
    type In = (i64,);
    type Out = ();

    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        Ok(Box::new(Reader {
            activity: Activity::new(),
        }))
    }
    fn activity(&mut self) -> Option<&mut Activity> {
        SWITCHED.then_some(&mut self.activity)
    }
    fn run(
        &mut self,
        c: &Self::Consts,
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if c.1.state().fail_before_take {
            return Err(Fault::new("test.failed", Self::DESC.at));
        }
        let tags = c.0.take().into_iter().map(|c| c.tag).collect();
        c.1.state().events.push(Event::Run(cx.now(), tags));
        Ok(())
    }
    fn stop(
        &mut self,
        c: &Self::Consts,
        _: (In<'_, i64>,),
        _: In<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        c.1.state().events.push(Event::Stop);
        Ok(())
    }
}

fn graph(s: &Script, times: impl IntoIterator<Item = Time>, end: Time) -> (Run, NodeId, Inbox) {
    reader_graph::<false>(s, times, end)
}

fn reader_graph<const SWITCHED: bool>(
    s: &Script,
    times: impl IntoIterator<Item = Time>,
    end: Time,
) -> (Run, NodeId, Inbox) {
    let mut wiring = Wiring::new();
    let inbox = Inbox::default();
    let timer = wiring.replay(times.into_iter().map(|t| (t - 100, t)).collect());
    let node = wiring
        .node::<Box<Reader<SWITCHED>>>(Box::new((inbox.clone(), s.clone())), (timer,))
        .node();
    let run = Run::start_with(
        &Arc::new(wiring.plan()),
        Bounds { start: 100, end },
        Given::real_time().clock(s.clone()),
    )
    .unwrap();
    (run, node, inbox)
}

use Event::*;

/// CRUN-6: check cleanup before an explicit end, then rule out a second
/// stop. A fresh arrival would start a cycle even on a graph with no hints.
fn assert_stopped(s: &Script, run: &mut Run, inbox: &Inbox, expected: &[Event]) {
    assert_eq!(s.events(), expected);
    assert!(inbox.take().is_empty());
    assert_eq!(
        run.next(Driver::RealTime {
            clock: 120,
            arrival: true
        }),
        Next::End
    );
    run.end().unwrap();
    assert!(s.events().is_empty());
}

/// CRUN-5. A system timer would expire at once or an hour late. Rejection
/// leaves the same run available to a wait using its supplied clock.
#[test]
fn system_wait_rejects_both_hour_offsets_before_admission() {
    let system = 1_800_000_000_000_000;
    for offset in [-3_600_000_000, 3_600_000_000] {
        let s = Script::default();
        s.state().now = system + offset;
        let due = system + offset + 1_000_000;
        let (mut run, node, inbox) = graph(&s, [due], FOREVER);
        // The compatibility check must not even call the supplied clock.
        s.state().broken = true;
        let error = Loop::new(&mut run, node, inbox.clone(), Settings::default())
            .err()
            .expect("custom clock rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("with_io"));
        s.state().broken = false;
        let mut turns = s.drive(&mut run, node, inbox, 1);
        assert_eq!(turns.turn().unwrap(), Next::Cycle(due));
        assert_eq!(s.state().steady, 1_000_000);
        assert_eq!(s.events(), [Wait(At(due), 1), Run(due, vec![])]);
        drop(turns);
        run.end().unwrap();
    }
}

/// CRUN-2, CRUN-3, CRUN-5, CSVC-1: wait to the earliest wake, admit a completion only
/// in the following walk, then wait a microsecond for the rest at that time.
#[test]
fn earlier_input_and_earlier_timer() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [120, 150], 160);
    s.state().now = 100;
    s.state()
        .arrivals
        .extend([(110, 1), (110, 2), (150, 3), (160, 4)]);
    let mut turns = s.drive(&mut run, node, inbox.clone(), 1);
    assert_eq!(turns.turn().unwrap(), Next::Cycle(110));
    assert_eq!(turns.turn().unwrap(), Next::Wait(111));
    assert!(inbox.take().is_empty());
    assert_eq!(turns.turn().unwrap(), Next::Cycle(111));
    assert_eq!(turns.turn().unwrap(), Next::Cycle(120));
    assert_eq!(turns.turn().unwrap(), Next::Cycle(150));
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(
        s.events(),
        [
            Wait(At(120), 1),
            Run(110, vec![1]),
            Wait(At(120), 1),
            Wait(At(111), 0),
            Run(111, vec![2]),
            Wait(At(120), 1),
            Run(120, vec![]),
            Wait(At(150), 1),
            Run(150, vec![3]),
            Wait(At(160), 1),
            Stop
        ]
    );
}

/// CSVC-1: a replay tick must never collect an earlier missed batch.
#[test]
fn a_filtered_wake_cannot_join_two_batches() {
    let s = Script::default();
    s.state().now = 100;
    s.state().arrivals.extend([(110, 1), (120, 2)]);
    let (mut run, node, inbox) = reader_graph::<true>(&s, [120], 130);
    let mut turns = s.drive(&mut run, node, inbox.clone(), 1);
    assert!(turns.turn().unwrap_err().to_string().contains("batch"));
    assert_eq!(turns.turn().unwrap(), Next::End);
    drop(turns);
    assert_stopped(&s, &mut run, &inbox, &[Wait(At(120), 1), Stop]);

    let s = Script::default();
    s.state().now = 100;
    s.state().arrivals.extend([(110, 1), (120, 2)]);
    let (mut run, node, inbox) = graph(&s, [120], 130);
    let mut turns = s.drive(&mut run, node, inbox, 1);
    assert_eq!(turns.turn().unwrap(), Next::Cycle(110));
    assert_eq!(turns.turn().unwrap(), Next::Cycle(120));
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(
        s.events(),
        [
            Wait(At(120), 1),
            Run(110, vec![1]),
            Wait(At(120), 1),
            Run(120, vec![2]),
            Wait(At(130), 1),
            Stop
        ]
    );
}

/// CSVC-1, CRUN-6: detect the missed take before another indefinite wait.
#[test]
fn a_filtered_wake_cannot_strand_a_batch() {
    let s = Script::default();
    s.state().now = 100;
    s.state().arrivals.push_back((110, 1));
    let (mut run, node, inbox) = reader_graph::<true>(&s, [], FOREVER);
    let mut turns = s.drive(&mut run, node, inbox.clone(), 1);
    assert!(turns.turn().unwrap_err().to_string().contains("batch"));
    drop(turns);
    assert_stopped(&s, &mut run, &inbox, &[Wait(Never, 1), Stop]);
}

/// CRUN-5 and services A1/A3. Two completions per turn while catching
/// up on 200 scheduled wakes. The task cannot re-enter or delay a walk.
#[test]
fn a_busy_graph_reads_and_a_busy_task_yields() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, 100..300, 300);
    s.state().now = 300;
    s.state().arrivals.extend((0..400).map(|tag| (300, tag)));
    let mut turns = s.drive(&mut run, node, inbox, 2);
    let log = s.clone();
    turns.spawn(Source::DESC, move |wake, _| {
        log.state().events.push(Poll(1));
        wake.wake();
        wake.wake();
    });
    for i in 0..200 {
        assert_eq!(turns.turn().unwrap(), Next::Cycle(100 + i));
        let tag = 2 * i as u64;
        assert_eq!(
            s.events(),
            [Wait(Now, 2), Poll(1), Run(100 + i, vec![tag, tag + 1])]
        );
    }
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(s.events(), [Stop]);
}

/// CRUN-2, CSVC-1: no evaluation inside a completion, even before start.
/// A task's own completion waits for another turn, not another timer.
#[test]
fn early_batch_and_a_task_submission() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [], FOREVER);
    s.state().now = 90;
    s.state().arrivals.push_back((92, 1));
    let mut turns = s.drive(&mut run, node, inbox, 1);
    assert_eq!(turns.turn().unwrap(), Next::Wait(100));
    assert_eq!(turns.turn().unwrap(), Next::Cycle(100));
    turns.spawn(Source::DESC, |_, io| {
        io.submit(2, Op::Connect("127.0.0.1:1".parse().unwrap()))
            .unwrap()
    });
    assert_eq!(turns.turn().unwrap(), Next::Wait(FOREVER));
    s.state().now = 105;
    assert_eq!(turns.turn().unwrap(), Next::Cycle(105));
    assert_eq!(
        s.events(),
        [
            Wait(Never, 1),
            Wait(At(100), 0),
            Run(100, vec![1]),
            Wait(Now, 1),
            Wait(Never, 1),
            Run(105, vec![2])
        ]
    );
    drop(turns);
    run.end().unwrap();
}

/// Services A3: a later task woken in a pass waits for the next one.
#[test]
fn a_cross_wake_waits_for_the_next_pass() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [110], 120);
    s.state().now = 100;
    let mut turns = s.drive(&mut run, node, inbox, 1);
    let other = std::rc::Rc::new(std::cell::OnceCell::<hgl_io::Wake>::new());
    let target = other.clone();
    let log = s.clone();
    let first = turns.spawn(Source::DESC, move |_, _| {
        log.state().events.push(Poll(1));
        target.get().unwrap().wake();
    });
    let log = s.clone();
    let second = turns.spawn(Source::DESC, move |_, _| log.state().events.push(Poll(2)));
    assert!(other.set(second).is_ok());
    turns.turn().unwrap();
    first.wake();
    turns.turn().unwrap();
    turns.turn().unwrap();
    turns.turn().unwrap();
    assert_eq!(
        s.events(),
        [
            Wait(Now, 1),
            Poll(1),
            Poll(2),
            Wait(Now, 1),
            Poll(1),
            Poll(2),
            Wait(Now, 1),
            Poll(2),
            Wait(At(110), 1),
            Run(110, vec![])
        ]
    );
    drop(turns);
    run.end().unwrap();
}

/// CRUN-6: stop once on a wait error or a clock panic.
#[test]
fn failed_wait_or_clock_stops_the_run() {
    for broken in [false, true] {
        let s = Script::default();
        let (mut run, node, inbox) = graph(&s, [], 200);
        s.state().now = 100;
        s.state().fail = true;
        let mut turns = s.drive(&mut run, node, inbox, 1);
        s.state().broken = broken;
        let error = turns.turn().unwrap_err();
        assert_eq!(turns.turn().unwrap(), Next::End);
        drop(turns);
        assert!(error.to_string().contains(if broken {
            "clock failed"
        } else {
            "wait failed"
        }));
        assert_eq!(run.next(Driver::Simulation), Next::End);
        run.end().unwrap();
        assert_eq!(s.events().iter().filter(|e| **e == Stop).count(), 1);
    }
}

/// CRUN-6: all three callbacks run after start, including the opener.
#[test]
fn panicking_io_callbacks_stop_once() {
    for (callback, message) in [
        (Callback::Open, "opener failed"),
        (Callback::Kind, "kind failed"),
        (Callback::Wait, "wait failed after 1 completion"),
    ] {
        let s = Script::default();
        s.state().now = 100;
        s.state().panic_in = Some(callback);
        s.state().arrivals.push_back((110, 1));
        let (mut run, node, inbox) = graph(&s, [], FOREVER);
        let settings = Settings::default();
        let mut expected = Vec::new();
        let error = match Loop::with_io(
            &mut run,
            node,
            inbox.clone(),
            settings,
            || {
                assert!(callback != Callback::Open, "opener failed");
                Ok(Box::new(s.clone()))
            },
            s.clone(),
        ) {
            Err(error) => {
                assert_ne!(callback, Callback::Wait);
                error
            }
            Ok(mut turns) => {
                assert_eq!(callback, Callback::Wait);
                expected.push(Wait(Never, settings.batch.get()));
                let error = turns.turn().unwrap_err();
                assert_eq!(turns.turn().unwrap(), Next::End);
                error
            }
        };
        assert!(error.to_string().contains(message), "{callback:?}: {error}");
        expected.push(Stop);
        assert_stopped(&s, &mut run, &inbox, &expected);
    }
}

/// SVC-28: refuse a simulated run before opening the backend or reading time.
#[test]
fn simulation_does_not_start_io() {
    let mut wiring = Wiring::new();
    let node = wiring.replay::<i64>(vec![(0, 1)]);
    wiring.result(node);
    let s = Script::default();
    s.state().broken = true;
    let mut run = Run::start_with(
        &Arc::new(wiring.plan()),
        Bounds { start: 1, end: 2 },
        Given::simulation().clock(s),
    )
    .unwrap();
    assert!(
        Loop::with_io(
            &mut run,
            node.node(),
            Inbox::default(),
            Settings::default(),
            || panic!("opened I/O for a simulation"),
            Script::default()
        )
        .is_err()
    );
    assert_eq!(run.next(Driver::Simulation), Next::Cycle(1));
    run.end().unwrap();
}

/// Operations §4 and services A3. The virtual poll crosses a deadline.
/// Report its cost and run the due cycle without a second wait.
#[test]
fn a_slow_poll_counts_and_the_cycle_runs() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [110], 5000);
    s.state().now = 100;
    let mut turns = s.drive(&mut run, node, inbox, 1);
    let log = s.clone();
    turns.spawn(Source::DESC, move |_, _| {
        let mut state = log.state();
        state.now += 1001;
        state.steady += 1001;
    });
    let reports = s.clone();
    turns.report_to(move |report| reports.state().reports.push(report));
    assert_eq!(turns.turn().unwrap(), Next::Cycle(110));
    assert_eq!(turns.slow_polls(), 1);
    assert_eq!(
        s.state().reports,
        [Report::Slow(Source::DESC, Duration::from_micros(1001))]
    );
    assert_eq!(s.events(), [Wait(Now, 1), Run(110, vec![])]);
    drop(turns);
    run.end().unwrap();
}

/// CRUN-6: the graph has already started when the backend opens.
#[test]
fn an_open_failure_stops_the_nodes() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [], FOREVER);
    assert!(
        Loop::with_io(
            &mut run,
            node,
            inbox,
            Settings::default(),
            || Err(io::Error::other("no backend")),
            s.clone()
        )
        .is_err()
    );
    assert_eq!(run.next(Driver::Simulation), Next::End);
    assert_eq!(s.events(), [Stop]);
}

/// CRUN-5: a jump past a wake takes no time on the steady clock. The
/// scheduled evaluation keeps its original time.
#[test]
fn utc_step_ends_an_idle_wait_without_elapsed_time() {
    let s = Script::default();
    let hour = 3_600_000_000;
    let (mut run, node, inbox) = graph(&s, [100 + hour], FOREVER);
    s.state().now = 100;
    s.state().jump = Some(200 + hour);
    let mut turns = s.drive(&mut run, node, inbox, 1);
    assert_eq!(turns.turn().unwrap(), Next::Cycle(100 + hour));
    assert_eq!(
        s.events(),
        [Wait(At(100 + hour), 1), Run(100 + hour, vec![])]
    );
    assert_eq!(s.state().steady, 0);
    drop(turns);
    run.end().unwrap();
}

/// CRUN-6, CSVC-1: a plan reused after a failed walk must not deliver
/// the batch which the first run admitted but never took.
#[test]
fn a_failed_walk_leaves_no_input_for_the_next_run() {
    let s = Script::default();
    let mut wiring = Wiring::new();
    let inbox = Inbox::default();
    let timer = wiring.replay(vec![]);
    let node = wiring
        .node::<Source>(Box::new((inbox.clone(), s.clone())), (timer,))
        .node();
    let plan = Arc::new(wiring.plan());
    s.state().now = 100;
    for tag in 1..=2 {
        let mut run = Run::start_with(
            &plan,
            Bounds {
                start: 100,
                end: 120,
            },
            Given::real_time().clock(s.clone()),
        )
        .unwrap();
        s.state().fail_before_take = tag == 1;
        s.state().arrivals.push_back((100, tag));
        let mut turns = s.drive(&mut run, node, inbox.clone(), 1);
        if tag == 1 {
            assert!(turns.turn().is_err());
            assert_eq!(s.events(), [Wait(At(120), 1), Stop]);
        } else {
            assert_eq!(turns.turn().unwrap(), Next::Cycle(100));
            assert_eq!(s.events(), [Wait(At(120), 1), Run(100, vec![2])]);
        }
        drop(turns);
        run.end().unwrap();
    }
}

/// CRUN-6: either meter read can panic outside the task itself.
#[test]
fn a_broken_meter_stops_once_before_or_after_the_task() {
    for read in [1, 2] {
        let s = Script::default();
        let (mut run, node, inbox) = graph(&s, [], FOREVER);
        s.state().now = 100;
        s.state().panic_on = read;
        let mut turns = s.drive(&mut run, node, inbox, 1);
        let log = s.clone();
        turns.spawn(Source::DESC, move |_, _| log.state().events.push(Poll(1)));
        assert!(turns.turn().unwrap_err().to_string().contains("meter"));
        assert_eq!(turns.turn().unwrap(), Next::End);
        drop(turns);
        run.end().unwrap();
        let mut expected = vec![Wait(Now, 1)];
        if read == 2 {
            expected.push(Poll(1));
        }
        expected.push(Stop);
        assert_eq!(s.events(), expected);
    }
}

/// Services §4: a task panic retires the named task. A due graph still runs.
#[test]
fn the_sink_receives_the_name_and_place_of_a_panicking_task() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [100, 101], 102);
    s.state().now = 100;
    let mut turns = s.drive(&mut run, node, inbox, 1);
    let log = s.clone();
    turns.report_to(move |report| log.state().reports.push(report));
    turns.spawn(Source::DESC, |wake, _| {
        wake.wake();
        panic!("task failed");
    });
    assert_eq!(turns.turn().unwrap(), Next::Cycle(100));
    assert_eq!(turns.turn().unwrap(), Next::Cycle(101));
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(s.state().reports, [Report::Panicked(Source::DESC)]);
}

/// CRUN-6: the report sink is supplied by the caller and can fail too.
#[test]
fn a_panicking_report_sink_still_stops_the_graph() {
    let s = Script::default();
    let (mut run, node, inbox) = graph(&s, [], FOREVER);
    let mut turns = s.drive(&mut run, node, inbox, 1);
    turns.report_to(|_| panic!("report failed"));
    let log = s.clone();
    turns.spawn(Source::DESC, move |_, _| log.state().steady += 1001);
    assert!(turns.turn().is_err());
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(s.events(), [Wait(Now, 1), Stop]);
}

/// #3859. A link timer shares the wait. It cannot create an arrival,
/// postpone a graph timer or keep the loop from admitting a socket.
#[test]
fn owner_timer_shares_one_wait() {
    let s = Script::default();
    s.state().now = 100;
    let (mut run, node, inbox) = graph(&s, [120], 160);
    let mut turns = s.drive(&mut run, node, inbox, 1);
    let delay = Duration::from_nanos(10_001);
    assert_eq!(turns.turn_for(delay).unwrap(), Next::Wait(120));
    assert_eq!(s.events(), [Wait(At(111), 1)]);
    assert_eq!(turns.turn_for(delay).unwrap(), Next::Cycle(120));
    assert_eq!(s.events(), [Wait(At(120), 1), Run(120, vec![])]);
    s.state().arrivals.push_back((123, 7));
    assert_eq!(turns.turn_for(delay).unwrap(), Next::Cycle(123));
    assert_eq!(s.events(), [Wait(At(131), 1), Run(123, vec![7])]);
    drop(turns);
    run.end().unwrap();
}

/// CSVC-1. The shared source publishes only what the walk admits.
#[test]
fn shared_source_collects_both_completions_after_the_walk() {
    let s = Script::default();
    s.state().now = 100;
    s.state().arrivals.extend([(110, 1), (110, 2)]);
    let mut wiring = Wiring::new();
    let (node, inbox, seen) = hgl_io::Admitted::wire(&mut wiring);
    let mut run = Run::start_with(
        &Arc::new(wiring.plan()),
        Bounds {
            start: 100,
            end: 160,
        },
        Given::real_time().clock(s.clone()),
    )
    .unwrap();
    let mut turns = s.drive(&mut run, node, inbox, 2);
    assert!(seen.take().is_empty());
    assert_eq!(turns.turn().unwrap(), Next::Cycle(110));
    assert_eq!(
        seen.take().iter().map(|c| c.tag).collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(seen.take().is_empty());
    drop(turns);
    run.end().unwrap();
}

/// CRUN-2, CRUN-5, CRUN-6. An empty run still waits for its explicit
/// end before stopping nodes and tearing down I/O.
#[test]
fn an_empty_run_waits_before_stop() {
    let s = Script::default();
    s.state().now = 10;
    let (mut run, node, inbox) = graph(&s, [], 100);
    let mut turns = s.drive(&mut run, node, inbox, 1);
    assert_eq!(turns.turn().unwrap(), Next::End);
    assert_eq!(s.events(), [Wait(At(100), 1), Stop]);
    assert_eq!(s.state().now, 100);
}
