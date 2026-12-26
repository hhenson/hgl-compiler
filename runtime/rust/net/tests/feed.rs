//! hgl-compiler#3532, normal subscriptions and calls on virtual time.
//! Messages travel only when the test moves them.

use hgl_net::feed::{
    Binding, Bytes, Calls, Completion, Event, Message, Reader, Reason, Settings, State, Writer,
};
use hgl_net::{ChannelId, Grant, ProcessId, SessionId, Time};
use std::time::Duration;

const AT: Time = Time(Duration::ZERO);
const A: ProcessId = ProcessId(1);
const B: ProcessId = ProcessId(2);
const ROUTE: Binding = Binding {
    provider: ProcessId(3),
    grant: Grant(4),
    session: SessionId(5),
    channel: ChannelId(6),
};

fn value(n: u8) -> Bytes {
    Bytes::from([n])
}

fn encode(mut m: Message) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut block = [0; 3];
        let (n, done) = m.fill(&mut block);
        out.extend(&block[..n]);
        if done {
            return out;
        }
        assert_eq!(n, block.len());
    }
}

fn control(r: &mut Reader) -> Vec<u8> {
    let Some(Event::Send(m)) = r.poll() else {
        panic!("expected control")
    };
    encode(m)
}

fn start(w: &mut Writer, p: ProcessId, settings: Settings) -> Reader {
    w.attach(AT, p, ROUTE).unwrap();
    let mut r = Reader::new(settings, ROUTE);
    assert_eq!(r.subscribe(AT, 10), Ok(None));
    assert_eq!(r.state(), State::Connecting);
    w.receive(AT, p, ROUTE, &control(&mut r)).unwrap();
    r
}

fn state(r: &mut Reader, want: State) {
    assert!(matches!(r.poll(), Some(Event::State(s)) if s == want));
    assert_eq!(r.state(), want);
}

fn receive(w: &mut Writer, p: ProcessId, r: &mut Reader, now: Time) {
    r.receive(now, ROUTE, &encode(w.poll(p).unwrap())).unwrap();
}

fn sample(r: &mut Reader, n: u8) {
    state(r, State::Connected);
    assert!(matches!(r.poll(), Some(Event::Sample(v)) if v == value(n)));
}

fn change(r: &mut Reader, n: u8) {
    assert!(matches!(r.poll(), Some(Event::Change(v)) if v == value(n)));
}

fn publish(w: &mut Writer, now: Time, n: u8) {
    let body = value(n);
    w.publish(now, body.clone(), body);
}

#[test]
fn one_join_shared_sample_and_every_cycle_until_last_leave() {
    // #3532.1,2,5 and SVC-37. The peak must remain visible.
    let s = Settings::default();
    let mut w = Writer::new(s, value(10)).unwrap();
    let mut r = start(&mut w, A, s);
    assert_eq!(r.subscribe(AT, 11), Ok(None));
    assert!(r.poll().is_none());
    publish(&mut w, AT, 12);
    publish(&mut w, AT, 10);
    receive(&mut w, A, &mut r, AT);
    assert!(w.poll(A).is_none());
    sample(&mut r, 10);
    change(&mut r, 12);
    let late = r.subscribe(AT, 12).unwrap().unwrap();
    assert_eq!(late, value(12));
    assert!(Bytes::ptr_eq(&late, &r.subscribe(AT, 13).unwrap().unwrap()));
    change(&mut r, 10);
    assert_eq!(r.subscribers().collect::<Vec<_>>(), [10, 11, 12, 13]);
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
    assert_eq!(w.deadline(), None);
    for id in 10..13 {
        r.leave(AT, id);
    }
    assert!(r.poll().is_none());
    assert!(w.subscribed(A));
    r.leave(AT, 13);
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
    assert!(!w.subscribed(A));
    publish(&mut w, AT, 11);
    assert!(w.poll(A).is_none());
}

#[test]
fn slow_process_alone_breaks_then_resamples() {
    // #3532.3,4. Sending is not receipt. Count the unacknowledged sample.
    let s = Settings {
        cycles: 3,
        ..Settings::default()
    };
    let mut w = Writer::new(s, value(1)).unwrap();
    let mut slow = start(&mut w, A, s);
    let mut fast = start(&mut w, B, s);
    receive(&mut w, A, &mut slow, AT);
    sample(&mut slow, 1);
    let late = control(&mut slow);
    receive(&mut w, B, &mut fast, AT);
    sample(&mut fast, 1);
    for n in 2..=4 {
        w.receive(AT, B, ROUTE, &control(&mut fast)).unwrap();
        publish(&mut w, AT, n);
        receive(&mut w, B, &mut fast, AT);
        change(&mut fast, n);
    }
    assert!(w.subscribed(B));
    assert!(!w.subscribed(A));
    receive(&mut w, A, &mut slow, AT);
    state(&mut slow, State::Broken(Reason::Cycles));
    slow.restart(AT, ROUTE).unwrap();
    w.receive(AT, A, ROUTE, &control(&mut slow)).unwrap();
    w.receive(AT, A, ROUTE, &late).unwrap();
    receive(&mut w, A, &mut slow, AT);
    sample(&mut slow, 4);
}

#[test]
fn one_result_per_call_even_across_loss() {
    // #3532.6. Reply can precede loss while its delivery follows loss.
    let mut client = Calls::new(Settings::default(), ROUTE);
    let mut server = Calls::new(Settings::default(), ROUTE);
    for n in 1..=3 {
        let (q, m) = client.ask(AT, value(n)).unwrap();
        assert_eq!(q, u64::from(n));
        let bytes = encode(m);
        let req = server.receive(AT, ROUTE, &bytes).unwrap().unwrap();
        assert_eq!((req.number, req.body), (q, value(n)));
        assert_eq!(server.receive(AT, ROUTE, &bytes), Ok(None));
    }
    let error = encode(server.answer(AT, 2, Err(value(4))).unwrap());
    let answer = encode(server.answer(AT, 1, Ok(value(5))).unwrap());
    assert!(server.answer(AT, 1, Ok(value(6))).is_err());
    for bytes in [&error, &answer, &answer] {
        client.receive(AT, ROUTE, bytes).unwrap();
    }
    client.lost(AT, ROUTE);
    client.lost(AT, ROUTE);
    assert_eq!(client.poll(), Some(Completion::Error(2, value(4))));
    assert_eq!(client.poll(), Some(Completion::Answer(1, value(5))));
    assert_eq!(client.poll(), Some(Completion::Lost(3)));
    assert_eq!(client.poll(), None);
    assert!(client.ask(AT, value(7)).is_err());
}
