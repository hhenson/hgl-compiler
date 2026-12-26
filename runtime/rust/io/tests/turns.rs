//! By hand (7a/7b): a real engine and graph, a virtual clock, no system I/O.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hgl_engine::{
    Bounds, Cx, Driver, FOREVER, Fault, Given, HostClock, In, Next, NodeDesc, NodeId, Out, Piece,
    Place, Run, Time, Wiring, stored,
};
use hgl_io::{Completion, Done, Inbox, Io, Kind, Loop, Op, Settings};

#[derive(Debug, PartialEq)]
enum Event {
    Wait(Option<u64>, usize),
    Poll(u64),
    Run(Time, Vec<u64>),
    Stop,
}

#[derive(Default)]
struct State {
    now: Time,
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
        self.state().now
    }
}

impl Io for Script {
    fn kind(&self) -> Kind {
        Kind::Readiness
    }
    fn submit(&mut self, tag: u64, _: Op) {
        let mut s = self.state();
        let now = s.now;
        s.arrivals.push_back((now, tag));
    }
    fn wait(
        &mut self,
        timeout: Option<Duration>,
        limit: usize,
        into: &mut Vec<Completion>,
    ) -> io::Result<()> {
        let mut s = self.state();
        let delay = timeout.map(|t| t.as_micros() as u64);
        s.events.push(Event::Wait(delay, limit));
        if s.fail {
            return Err(io::Error::other("wait failed"));
        }
        let deadline = delay.map_or(FOREVER, |d| s.now + d as i64);
        let arrival = s
            .arrivals
            .front()
            .filter(|_| limit > 0)
            .map_or(FOREVER, |&(at, _)| at);
        s.now = s.now.max(arrival.min(deadline));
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
            });
        }
        Ok(())
    }
}

stored! { struct Source {} }

impl Piece for Source {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "source",
        at: Place {
            file: "turns",
            line: 1,
        },
    };
    const SINK: bool = true;
    const STOPS: bool = true;
    type Consts = Box<(Inbox, Script)>;
    type In = (i64,);
    type Out = ();

    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        Ok(Self {})
    }
    fn run(
        &mut self,
        c: &Self::Consts,
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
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
    let mut wiring = Wiring::new();
    let inbox = Inbox::default();
    let timer = wiring.replay(times.into_iter().map(|t| (t - 100, t)).collect());
    let node = wiring
        .node::<Source>(Box::new((inbox.clone(), s.clone())), (timer,))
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
            Wait(Some(20), 1),
            Run(110, vec![1]),
            Wait(Some(10), 1),
            Wait(Some(1), 0),
            Run(111, vec![2]),
            Wait(Some(9), 1),
            Run(120, vec![]),
            Wait(Some(30), 1),
            Run(150, vec![3]),
            Wait(Some(10), 1),
            Stop
        ]
    );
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
            [Wait(Some(0), 2), Poll(1), Run(100 + i, vec![tag, tag + 1])]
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
    });
    assert_eq!(turns.turn().unwrap(), Next::Wait(FOREVER));
    s.state().now = 105;
    assert_eq!(turns.turn().unwrap(), Next::Cycle(105));
    assert_eq!(
        s.events(),
        [
            Wait(None, 1),
            Wait(Some(8), 0),
            Run(100, vec![1]),
            Wait(Some(0), 1),
            Wait(None, 1),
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
            Wait(Some(0), 1),
            Poll(1),
            Poll(2),
            Wait(Some(0), 1),
            Poll(1),
            Poll(2),
            Wait(Some(0), 1),
            Poll(2),
            Wait(Some(10), 1),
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
    turns.spawn(Source::DESC, move |_, _| log.state().now += 1001);
    assert_eq!(turns.turn().unwrap(), Next::Cycle(110));
    assert_eq!(turns.slow_polls(), 1);
    assert_eq!(s.events(), [Wait(Some(0), 1), Run(110, vec![])]);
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
