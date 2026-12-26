//! hgl-compiler#3532, normal subscriptions and calls on virtual time.
//! Messages travel only when the test moves them.

use hgl_net::feed::{
    Binding, Bytes, Calls, Completion, Event, Message, OutcomeUnknown, Reader, Reason, Request,
    Settings, State, Writer,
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
const NEXT: Binding = Binding {
    channel: ChannelId(7),
    ..ROUTE
};

fn value(n: u8) -> Bytes {
    Bytes::from([n])
}

fn encode(mut m: Message) -> Vec<u8> {
    assemble::<3>(|block| Some(m.fill(block))).unwrap()
}

fn data(w: &mut Writer, p: ProcessId) -> Option<Vec<u8>> {
    assemble::<256>(|block| w.poll(p, block))
}

fn assemble<const N: usize>(
    mut fill: impl FnMut(&mut [u8]) -> Option<(usize, bool)>,
) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut block = [0; N];
        let Some((n, done)) = fill(&mut block) else {
            assert!(out.is_empty());
            return None;
        };
        out.extend(&block[..n]);
        if done {
            return Some(out);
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
    let got = r.poll();
    assert!(
        matches!(got, Some(Event::State(s)) if s == want),
        "wanted {want:?}, got {got:?}"
    );
    assert_eq!(r.state(), want);
}

fn receive(w: &mut Writer, p: ProcessId, r: &mut Reader, now: Time) {
    r.receive(now, ROUTE, &data(w, p).unwrap()).unwrap();
}

fn abort(w: &mut Writer, r: &mut Reader, now: Time, binding: Binding, reason: Reason) {
    let action = w.poll_abort().unwrap();
    assert_eq!(
        (action.process, action.binding, action.reason),
        (A, binding, reason)
    );
    r.aborted(now, binding, &action.payload()).unwrap();
    state(r, State::Broken(reason));
    assert!(w.poll_abort().is_none());
}

fn rebind(w: &mut Writer, r: &mut Reader, now: Time) {
    r.restart(now, NEXT).unwrap();
    w.attach(now, A, NEXT).unwrap();
    w.receive(now, A, NEXT, &control(r)).unwrap();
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
fn a_growing_book_delivers_every_round_trip_without_replacing_an_offer() {
    // #3532.1,3,5 and hgl_std#134 review 14313 P1-2. In this test codec
    // the first 9,999 keys have one byte each. The last holds a growing string.
    const LAST: usize = 9_999;
    const ROUNDS: usize = 10_000;
    const HALF: Duration = Duration::from_millis(5);
    let s = Settings {
        cycles: 4,
        age: Duration::from_millis(26),
        ..Settings::default()
    };
    let mut book = vec![b'x'; LAST + 1];
    let mut w = Writer::new(s, Bytes::from(book.as_slice())).unwrap();
    let mut r = Reader::with_delta(s, ROUTE, |previous, text| {
        let mut next = previous[..LAST].to_vec();
        next.extend_from_slice(text);
        Ok(next.into())
    });
    w.attach(AT, A, ROUTE).unwrap();
    r.subscribe(AT, 1).unwrap();
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
    receive(&mut w, A, &mut r, AT);
    state(&mut r, State::Connected);
    assert!(matches!(r.poll(), Some(Event::Sample(v)) if *v == book));
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();

    // One change is ready at offer time. Its successor arrives halfway
    // through the round trip. Reserve headroom for both on the last turn.
    let mut grow = |w: &mut Writer, now| {
        book.push(b'x');
        w.publish(
            now,
            Bytes::from(book.as_slice()),
            Bytes::from(&book[LAST..]),
        );
    };
    grow(&mut w, AT);
    let mut offer = AT;
    let mut ack: Option<Vec<u8>> = None;
    let mut published = AT;
    let mut max_write = Duration::ZERO;
    let mut max_delivery = Duration::ZERO;
    for i in 0..ROUNDS {
        let len = i + 2; // The initial string had one byte before the first growth.
        let last = i + 1 == ROUNDS;
        // Model a channel offering one batch header plus whole records.
        let spare = if last { 5 + len + 1 } else { 0 };
        let mut credit = vec![0; 21 + 5 + len + spare];
        let midway = offer.after(HALF);
        grow(&mut w, midway);
        let grant = midway.after(HALF);
        if let Some(receipt) = ack.take() {
            w.receive(grant, A, ROUTE, &receipt).unwrap();
        }
        w.tick(grant);
        assert_eq!(w.deadline(), Some(published.after(s.age)));
        assert_eq!(w.poll(A, &mut credit), Some((credit.len(), true)));
        max_write = max_write.max(grant.since(published));
        let arrival = grant.after(HALF);
        r.receive(arrival, ROUTE, &credit).unwrap();
        max_delivery = max_delivery.max(arrival.since(published));
        assert!(matches!(r.poll(), Some(Event::Change(v)) if v.len() == len));
        ack = Some(control(&mut r));
        published = midway;
        offer = grant;
    }
    // Each mid-flight change waits at most 15 ms to write, 20 ms to
    // arrive and 25 ms through receipt. Final headroom saves one turn.
    assert_eq!(max_write, Duration::from_millis(15));
    assert_eq!(max_delivery, Duration::from_millis(20));
    assert!(matches!(r.poll(), Some(Event::Change(v)) if v.len() == ROUNDS + 2));
    let received = offer.after(HALF).after(HALF);
    w.receive(received, A, ROUTE, &ack.unwrap()).unwrap();
    w.receive(received, A, ROUTE, &control(&mut r)).unwrap();
    assert_eq!(w.deadline(), None);
    assert_eq!(r.subscribe(received, 2).unwrap().unwrap().as_ref(), book);
}

#[test]
fn steady_one_cycle_lag_survives_count_and_age_limits() {
    // #3532.3. There is always another complete cycle waiting when the
    // graph returns a receipt. The writer must release just the delivered one.
    let s = Settings {
        cycles: 3,
        age: Duration::from_millis(2),
        ..Settings::default()
    };
    let mut w = Writer::new(s, value(1)).unwrap();
    let mut r = start(&mut w, A, s);
    for n in 2..=20 {
        let now = Time(Duration::from_millis(u64::from(n - 1)));
        publish(&mut w, now, n);
        receive(&mut w, A, &mut r, now);
        if n == 2 {
            sample(&mut r, 1);
        } else {
            change(&mut r, n - 1);
        }
        w.receive(now, A, ROUTE, &control(&mut r)).unwrap();
        assert_eq!(w.deadline(), Some(now.after(s.age)));
    }
    change(&mut r, 20);
    w.receive(Time(Duration::from_millis(20)), A, ROUTE, &control(&mut r))
        .unwrap();
    assert_eq!(w.deadline(), None);
    assert!(w.subscribed(A));
}

#[test]
fn receipts_cannot_release_a_partly_filled_batch() {
    // #3532.3. Use real receipts from a fully emitted copy of the trace.
    let s = Settings::default();
    let mut w = Writer::new(s, value(1)).unwrap();
    let mut r = start(&mut w, A, s);
    receive(&mut w, A, &mut r, AT);
    sample(&mut r, 1);
    let first = control(&mut r);
    publish(&mut w, AT, 2);
    receive(&mut w, A, &mut r, AT);
    change(&mut r, 2);
    let last = control(&mut r);
    let mut w = Writer::new(s, value(1)).unwrap();
    start(&mut w, A, s);
    publish(&mut w, AT, 2);
    assert_eq!(w.poll(A, &mut [0; 21]).unwrap(), (21, false));
    for ack in [&first, &last] {
        assert!(w.receive(AT, A, ROUTE, ack).is_err());
        assert_eq!(w.deadline(), Some(AT.after(s.age)));
    }
    assert_eq!(w.poll(A, &mut [0; 5]).unwrap(), (5, false));
    assert!(w.receive(AT, A, ROUTE, &first).is_err());
    assert_eq!(w.poll(A, &mut [0; 1]).unwrap(), (1, true));
    w.receive(AT, A, ROUTE, &first).unwrap();
    assert_eq!(w.poll(A, &mut [0; 26]).unwrap(), (26, false));
    assert!(w.receive(AT, A, ROUTE, &last).is_err());
    assert_eq!(w.poll(A, &mut [0; 1]).unwrap(), (1, true));
    w.receive(AT, A, ROUTE, &last).unwrap();
    assert_eq!(w.deadline(), None);
}

#[test]
fn rejected_delta_drops_the_suffix_and_restarts_without_a_bad_receipt() {
    // #3532.1,3,4. The third record fails after a valid sample and delta.
    let s = Settings {
        bytes: 32,
        ..Settings::default()
    };
    for (bad, reason) in [(3, Reason::Invalid), (4, Reason::Bytes)] {
        let mut w = Writer::new(s, value(1)).unwrap();
        let mut r = Reader::with_delta(s, ROUTE, |_, delta| match **delta {
            [3] => Err(hgl_net::Error::Malformed("delta")),
            [4] => Ok(Bytes::from([0; 33])),
            _ => Ok(delta.clone()),
        });
        w.attach(AT, A, ROUTE).unwrap();
        r.subscribe(AT, 1).unwrap();
        w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
        publish(&mut w, AT, 2);
        let later = AT.after(Duration::from_secs(1));
        publish(&mut w, later, bad);
        publish(&mut w, later, 5);
        receive(&mut w, A, &mut r, later);
        sample(&mut r, 1);
        let ack = control(&mut r);
        assert_eq!(&ack[9..], &1_u64.to_be_bytes());
        w.receive(later, A, ROUTE, &ack).unwrap();
        change(&mut r, 2);
        let ack = control(&mut r);
        assert_eq!(&ack[9..], &2_u64.to_be_bytes());
        w.receive(later, A, ROUTE, &ack).unwrap();
        assert_eq!(w.deadline(), Some(later.after(s.age)));
        state(&mut r, State::Broken(reason));
        assert!(r.poll().is_none());
        r.restart(later, ROUTE).unwrap();
        w.receive(later, A, ROUTE, &control(&mut r)).unwrap();
        receive(&mut w, A, &mut r, later);
        sample(&mut r, 5);
    }
}

#[test]
fn lag_abort_preserves_the_cycle_before_a_large_record() {
    // #3532.3,5. With 38 bytes, cycle 2 takes 27 and only 11 bytes
    // remain for cycle 3. The complete pair fits at 21 + 6 + 69 = 96.
    let s = Settings::default();
    let large = Bytes::from([3; 64]);
    for credit in 0..=96 {
        let mut w = Writer::new(s, value(1)).unwrap();
        let mut r = start(&mut w, A, s);
        receive(&mut w, A, &mut r, AT);
        sample(&mut r, 1);
        w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
        publish(&mut w, AT, 2);
        w.publish(AT, large.clone(), large.clone());
        let mut block = vec![0; credit];
        let (used, done) = w.poll(A, &mut block).unwrap();
        let expected = match credit {
            0..27 => (credit, false),
            27..96 => (27, true),
            _ => (96, true),
        };
        assert_eq!((used, done), expected, "credit {credit}");
        if done {
            r.receive(AT, ROUTE, &block[..used]).unwrap();
        }
        if used < credit {
            assert_eq!(
                w.poll(A, &mut block[used..]).unwrap(),
                (credit - used, false)
            );
        }
        let due = AT.after(s.age);
        w.tick(due);
        let action = w.poll_abort().unwrap();
        r.aborted(due, action.binding, &action.payload()).unwrap();
        if credit >= 27 {
            change(&mut r, 2);
        }
        if credit == 96 {
            assert!(matches!(r.poll(), Some(Event::Change(v)) if v == large));
        }
        state(&mut r, State::Broken(Reason::Age));
        assert!(r.poll().is_none());
    }
}

#[test]
fn zero_credit_mid_cycle_aborts_only_the_lagging_binding() {
    // #3532.3,4 and hgl_std#134 review 14137. Data stalls after the
    // committed fragment. Only the reserved control path remains available.
    let s = Settings {
        age: Duration::from_secs(2),
        ..Settings::default()
    };
    let mut w = Writer::new(s, value(1)).unwrap();
    let mut slow = start(&mut w, A, s);
    let mut fast = start(&mut w, B, s);
    for (p, r) in [(A, &mut slow), (B, &mut fast)] {
        receive(&mut w, p, r, AT);
        sample(r, 1);
        w.receive(AT, p, ROUTE, &control(r)).unwrap();
    }

    // The reader accepts two complete cycles but has yet to deliver them.
    for n in 2..=3 {
        publish(&mut w, AT, n);
        receive(&mut w, B, &mut fast, AT);
        change(&mut fast, n);
        w.receive(AT, B, ROUTE, &control(&mut fast)).unwrap();
    }
    receive(&mut w, A, &mut slow, AT);
    let body = Bytes::from([4; 64]);
    w.publish(AT, body.clone(), body.clone());
    let mut fragment = [0; 32];
    assert_eq!(w.poll(A, &mut fragment).unwrap(), (32, false));
    assert_eq!(&fragment[26..], &[4; 6]);
    receive(&mut w, B, &mut fast, AT);
    assert!(matches!(fast.poll(),Some(Event::Change(v)) if v==body));
    w.receive(AT, B, ROUTE, &control(&mut fast)).unwrap();

    // No more data turns for A. B continues even on the expiry tick.
    let due = AT.after(s.age);
    let before = AT.after(Duration::from_secs(1));
    w.tick(before);
    assert!(w.poll_abort().is_none());
    publish(&mut w, before, 5);
    receive(&mut w, B, &mut fast, before);
    change(&mut fast, 5);
    w.receive(before, B, ROUTE, &control(&mut fast)).unwrap();
    assert!(Bytes::strong_count(&body) > 1);
    w.tick(due);
    assert_eq!(Bytes::strong_count(&body), 1);
    let action = w.poll_abort().unwrap();
    assert_eq!(
        (action.process, action.binding, action.reason),
        (A, ROUTE, Reason::Age)
    );
    assert!(w.poll_abort().is_none());
    assert!(w.poll(A, &mut []).is_none());
    publish(&mut w, due, 6);
    receive(&mut w, B, &mut fast, due);
    change(&mut fast, 6);
    w.receive(due, B, ROUTE, &control(&mut fast)).unwrap();
    assert_eq!(w.deadline(), None);

    // The owner drops the partial assembly and delivers the abort in order.
    for _ in 0..2 {
        slow.aborted(due, action.binding, &action.payload())
            .unwrap();
    }
    change(&mut slow, 2);
    change(&mut slow, 3);
    state(&mut slow, State::Broken(Reason::Age));
    assert!(slow.poll().is_none());
    rebind(&mut w, &mut slow, due);
    assert!(
        slow.aborted(due, action.binding, &action.payload())
            .is_err()
    );
    slow.receive(due, NEXT, &data(&mut w, A).unwrap()).unwrap();
    sample(&mut slow, 6);
    assert!(w.subscribed(B));
}

#[test]
fn rapid_rejoin_cannot_splice_a_partial_batch() {
    // #3532.2,4. The leave and rejoin may cross an abort in either direction.
    for deliver_leave in [false, true] {
        let s = Settings::default();
        let mut w = Writer::new(s, value(1)).unwrap();
        let mut r = start(&mut w, A, s);
        assert_eq!(w.poll(A, &mut [0; 21]).unwrap(), (21, false));
        r.leave(AT, 10);
        if deliver_leave {
            w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
        }
        r.subscribe(AT, 11).unwrap();
        w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
        assert!(w.poll(A, &mut []).is_none());
        // A break for the older join conveys channel loss only.
        let reason = if deliver_leave {
            Reason::Lost
        } else {
            Reason::Withdrawn
        };
        let action = w.poll_abort().unwrap();
        assert_eq!(action.reason, Reason::Withdrawn);
        r.aborted(AT, ROUTE, &action.payload()).unwrap();
        state(&mut r, State::Broken(reason));
        publish(&mut w, AT, 2);
        rebind(&mut w, &mut r, AT);
        r.receive(AT, NEXT, &data(&mut w, A).unwrap()).unwrap();
        sample(&mut r, 2);
    }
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
    assert!(w.poll(A, &mut []).is_none());
    sample(&mut r, 10);
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
    change(&mut r, 12);
    let late = r.subscribe(AT, 12).unwrap().unwrap();
    assert_eq!(late, value(12));
    assert!(Bytes::ptr_eq(&late, &r.subscribe(AT, 13).unwrap().unwrap()));
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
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
    assert!(w.poll(A, &mut []).is_none());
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
    abort(&mut w, &mut slow, AT, ROUTE, Reason::Cycles);
    rebind(&mut w, &mut slow, AT);
    assert!(w.receive(AT, A, ROUTE, &late).is_err());
    w.receive(AT, A, NEXT, &late).unwrap();
    slow.receive(AT, NEXT, &data(&mut w, A).unwrap()).unwrap();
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
        assert_eq!(
            req,
            Request::Ask {
                number: q,
                body: value(n)
            }
        );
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
    assert_eq!(
        client.poll(),
        Some(Completion::Lost(OutcomeUnknown { number: 3 }))
    );
    assert_eq!(client.poll(), None);
    assert!(client.ask(AT, value(7)).is_err());
}

#[test]
fn oldest_receipt_and_record_bytes_break_at_threshold() {
    // #3532.3. Release a prefix, not the outstanding suffix.
    let age = Duration::from_millis(5);
    let then = AT.after(Duration::from_millis(2));
    let s = Settings {
        age,
        bytes: 13,
        ..Settings::default()
    };
    let mut w = Writer::new(s, value(1)).unwrap();
    let mut r = start(&mut w, A, s);
    receive(&mut w, A, &mut r, AT);
    sample(&mut r, 1);
    publish(&mut w, then, 2);
    assert_eq!(w.deadline(), Some(AT.after(age)));
    w.receive(then, A, ROUTE, &control(&mut r)).unwrap();
    assert_eq!(w.deadline(), Some(then.after(age)));
    w.tick(AT.after(age));
    assert!(w.subscribed(A));
    let due = then.after(age);
    w.tick(due);
    assert_eq!(w.deadline(), None);
    abort(&mut w, &mut r, due, ROUTE, Reason::Age);
    rebind(&mut w, &mut r, due);
    // Two headers (5 each) plus one and two payload bytes reach 13.
    w.publish(due, Bytes::default(), Bytes::from([1, 2]));
    abort(&mut w, &mut r, due, NEXT, Reason::Bytes);
    assert!(w.poll(A, &mut []).is_none());
    assert!(!w.subscribed(A));
}

#[test]
fn delta_samples_and_an_ordered_break_before_fresh_absence() {
    // #3532.1,4,5. Two keys in one cycle. The test codec uses an empty
    // selection for absence, [0] for invalid and [1,x,y] for a valid pair.
    let s = Settings::default();
    let mut w = Writer::new(s, Bytes::from([1, 10, 10])).unwrap();
    let mut r = Reader::with_delta(s, ROUTE, |prev, change| {
        let [1, x, y] = **prev else {
            return Err(hgl_net::Error::Malformed("pair"));
        };
        match **change {
            [0] => Ok(change.clone()),
            [dx, dy] => Ok(Bytes::from([1, x.wrapping_add(dx), y.wrapping_add(dy)])),
            _ => Err(hgl_net::Error::Malformed("delta")),
        }
    });
    w.attach(AT, A, ROUTE).unwrap();
    r.subscribe(AT, 1).unwrap();
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
    w.publish(AT, Bytes::from([1, 14, 6]), Bytes::from([4, 252]));
    w.publish(AT, value(0), value(0));
    receive(&mut w, A, &mut r, AT);
    r.lost(AT, ROUTE);
    assert!(r.restart(AT, ROUTE).is_err());
    state(&mut r, State::Connected);
    assert!(matches!(r.poll(),Some(Event::Sample(v)) if *v == [1,10,10]));
    assert!(matches!(r.poll(),Some(Event::Change(v)) if *v == [4,252]));
    assert_eq!(r.subscribe(AT, 2), Ok(Some(Bytes::from([1, 14, 6]))));
    change(&mut r, 0);
    assert_eq!(r.subscribe(AT, 3), Ok(Some(value(0))));
    state(&mut r, State::Broken(Reason::Lost));
    w.detach(AT, A, ROUTE);
    w.publish(AT, Bytes::default(), Bytes::default());
    let route = Binding {
        session: SessionId(99),
        ..ROUTE
    };
    r.restart(AT, route).unwrap();
    w.attach(AT, A, route).unwrap();
    w.receive(AT, A, route, &control(&mut r)).unwrap();
    r.receive(AT, route, &data(&mut w, A).unwrap()).unwrap();
    state(&mut r, State::Connected);
    assert!(matches!(r.poll(),Some(Event::Sample(v)) if v.is_empty()));
}

#[test]
fn cancellation_reply_and_evaluation_timeout_retire_once() {
    // #3532.6 and CSVC-17,25–27,35. A staged answer cannot time out.
    let mut client = Calls::new(Settings::default(), ROUTE);
    let mut server = Calls::new(Settings::default(), ROUTE);
    for n in 1..=3 {
        let (_, m) = client.ask(AT, value(n)).unwrap();
        server.receive(AT, ROUTE, &encode(m)).unwrap();
    }
    let late = encode(server.answer(AT, 1, Ok(value(1))).unwrap());
    let cancel = encode(client.cancel(AT, 1).unwrap());
    assert_eq!(server.receive(AT, ROUTE, &cancel), Ok(None));
    client.receive(AT, ROUTE, &late).unwrap();
    let reply = encode(server.answer(AT, 2, Ok(value(2))).unwrap());
    client.receive(AT, ROUTE, &reply).unwrap();
    assert!(client.timeout(AT, 2).is_none());
    let timeout = encode(client.timeout(AT, 3).unwrap());
    assert_eq!(
        server.receive(AT, ROUTE, &timeout),
        Ok(Some(Request::Cancel(3)))
    );
    assert_eq!(server.receive(AT, ROUTE, &timeout), Ok(None));
    assert!(server.answer(AT, 3, Ok(value(3))).is_err());
    client.lost(AT, ROUTE);
    assert_eq!(client.poll(), Some(Completion::Cancelled(1)));
    assert_eq!(client.poll(), Some(Completion::Answer(2, value(2))));
    assert_eq!(client.poll(), Some(Completion::Timeout(3)));
    assert_eq!(client.poll(), None);
}

#[test]
fn admission_and_untrusted_counts_are_bounded() {
    // #3532.2,3,5,6. No reservation on the strength of a count or length.
    let s = Settings {
        peers: 1,
        subscribers: 1,
        calls: 1,
        call_bytes: 1,
        ..Settings::default()
    };
    let mut w = Writer::new(s, value(0)).unwrap();
    let mut r = start(&mut w, A, s);
    assert!(w.attach(AT, B, ROUTE).is_err());
    assert!(w.attach(AT, A, ROUTE).is_err());
    assert!(r.subscribe(AT, 11).is_err());
    let batch = data(&mut w, A).unwrap();
    for range in [9..17, 17..21, 22..26] {
        let mut bad = batch.clone();
        bad[range].fill(255);
        let mut reader = Reader::new(s, ROUTE);
        reader.subscribe(AT, 1).unwrap();
        control(&mut reader);
        assert!(reader.receive(AT, ROUTE, &bad).is_err());
        assert!(matches!(
            reader.poll(),
            Some(Event::State(State::Broken(_)))
        ));
        assert!(reader.poll().is_none());
    }
    r.receive(AT, ROUTE, &batch).unwrap();
    sample(&mut r, 0);
    let mut ack = control(&mut r);
    ack[9..].fill(255);
    assert!(w.receive(AT, A, ROUTE, &ack).is_err());
    assert!(w.deadline().is_some());
    let mut c = Calls::new(s, ROUTE);
    let mut p = Calls::new(s, ROUTE);
    assert!(c.ask(AT, Bytes::from([1, 2])).is_err());
    let (_, m) = c.ask(AT, value(1)).unwrap();
    let mut question = encode(m);
    let mut bad = question.clone();
    bad[9..13].fill(255);
    assert!(p.receive(AT, ROUTE, &bad).is_err());
    p.receive(AT, ROUTE, &question).unwrap();
    question[8] = 2;
    assert!(p.receive(AT, ROUTE, &question).is_err());
    let answer = encode(p.answer(AT, 1, Ok(value(2))).unwrap());
    c.receive(AT, ROUTE, &answer).unwrap();
    assert!(c.ask(AT, value(2)).is_err());
    assert_eq!(c.poll(), Some(Completion::Answer(1, value(2))));
    assert_eq!(c.ask(AT, value(3)).unwrap().0, 2);
}

// #3532 fault model. Enumerate every permutation of a short trace. In each
// order also omit, double, move to the end or truncate each message at each
// byte. A missing tail is finally reported by the owner as binding loss.
// The source index preserves the channel action even for an empty cut.
type Delivery<'a> = (usize, &'a [u8]);

fn schedules(messages: &[Vec<u8>], mut run: impl FnMut(&[Delivery<'_>])) {
    fn visit(order: &mut [Delivery<'_>], i: usize, run: &mut impl FnMut(&[Delivery<'_>])) {
        if i < order.len() {
            for j in i..order.len() {
                order.swap(i, j);
                visit(order, i + 1, run);
                order.swap(i, j);
            }
            return;
        }
        run(order);
        for (pos, &m) in order.iter().enumerate() {
            let mut v = order.to_vec();
            v.remove(pos);
            run(&v);
            v.push(m);
            run(&v);
            v.pop();
            v.insert(pos, m);
            v.insert(pos, m);
            run(&v);
            v.remove(pos);
            let (source, bytes) = m;
            for end in 0..bytes.len() {
                v[pos] = (source, &bytes[..end]);
                run(&v);
            }
        }
    }
    let mut order: Vec<_> = messages.iter().map(Vec::as_slice).enumerate().collect();
    visit(&mut order, 0, &mut run);
}

#[test]
fn all_batch_orders_deliver_only_a_complete_prefix_then_break() {
    // #3532.1,4,5. A cut through the second record cannot admit the first.
    let s = Settings {
        batch: 2,
        ..Settings::default()
    };
    let mut w = Writer::new(s, value(0)).unwrap();
    start(&mut w, A, s);
    for n in 1..8 {
        publish(&mut w, AT, n);
    }
    let messages: Vec<_> = std::iter::from_fn(|| data(&mut w, A)).collect();
    assert_eq!(messages.len(), 4);
    schedules(&messages, |order| {
        let mut r = Reader::new(s, ROUTE);
        r.subscribe(AT, 1).unwrap();
        control(&mut r);
        let mut expected = 0;
        let mut reason = Reason::Lost;
        for (_, m) in order {
            if m.len() != messages[0].len() {
                assert!(r.receive(AT, ROUTE, m).is_err());
                reason = Reason::Invalid;
                break;
            }
            let first = m[26];
            if first > expected {
                assert!(r.receive(AT, ROUTE, m).is_err());
                reason = Reason::Gap;
                break;
            }
            r.receive(AT, ROUTE, m).unwrap();
            if first == expected {
                expected += 2;
            }
        }
        r.lost(AT, ROUTE);
        for m in &messages {
            r.receive(AT, ROUTE, m).unwrap();
        }
        if expected > 0 {
            sample(&mut r, 0);
            for n in 1..expected {
                change(&mut r, n);
            }
        }
        state(&mut r, State::Broken(reason));
        assert!(r.poll().is_none());
    });
}

#[test]
fn all_join_leave_orders_fence_earlier_interests() {
    // #3532.2,4. Includes a leave before its join and a delayed old leave.
    let s = Settings::default();
    let mut r = Reader::new(s, ROUTE);
    let mut messages = Vec::new();
    for id in 1..=2 {
        r.subscribe(AT, id).unwrap();
        messages.push(control(&mut r));
        r.leave(AT, id);
        messages.push(control(&mut r));
    }
    r.subscribe(AT, 3).unwrap();
    let fresh = control(&mut r);
    schedules(&messages, |order| {
        let mut w = Writer::new(s, value(0)).unwrap();
        let mut r = Reader::new(s, ROUTE);
        for id in 1..=3 {
            r.subscribe(AT, id).unwrap();
            if id < 3 {
                r.leave(AT, id);
            }
        }
        assert_eq!(control(&mut r), fresh);
        w.attach(AT, A, ROUTE).unwrap();
        let mut latest = 0;
        for (_, m) in order {
            if m.len() < 9 {
                assert!(w.receive(AT, A, ROUTE, m).is_err());
                break;
            }
            latest = latest.max(messages.iter().position(|b| b == m).unwrap() + 1);
            w.receive(AT, A, ROUTE, m).unwrap();
            assert_eq!(w.subscribed(A), latest % 2 == 1);
        }
        publish(&mut w, AT, 3);
        w.receive(AT, A, ROUTE, &fresh).unwrap();
        for old in &messages {
            w.receive(AT, A, ROUTE, old).unwrap();
        }
        assert!(w.subscribed(A));
        r.receive(AT, ROUTE, &data(&mut w, A).unwrap()).unwrap();
        assert!(w.poll(A, &mut []).is_none());
        sample(&mut r, 3);
    });
}

#[test]
fn all_receipt_orders_release_only_a_sent_prefix() {
    // #3532.3. Include outstanding cycles already handed to the channel.
    let s = Settings::default();
    let times = [
        AT,
        AT.after(Duration::from_secs(1)),
        AT.after(Duration::from_secs(2)),
    ];
    let mut w = Writer::new(s, value(0)).unwrap();
    let mut r = start(&mut w, A, s);
    let mut receipts = Vec::new();
    for (i, t) in times.iter().enumerate() {
        if i != 0 {
            publish(&mut w, *t, i as u8);
        }
        receive(&mut w, A, &mut r, *t);
        if i == 0 {
            sample(&mut r, 0);
        } else {
            change(&mut r, i as u8);
        }
        receipts.push(control(&mut r));
    }
    schedules(&receipts, |order| {
        let mut w = Writer::new(s, value(0)).unwrap();
        start(&mut w, A, s);
        publish(&mut w, times[1], 1);
        publish(&mut w, times[2], 2);
        let batch = data(&mut w, A).unwrap();
        assert_eq!(batch.len(), 21 + 3 * 6);
        let mut through = 0;
        for (_, m) in order {
            if m.len() < receipts[0].len() {
                assert!(w.receive(times[2], A, ROUTE, m).is_err());
                break;
            }
            w.receive(times[2], A, ROUTE, m).unwrap();
            through = through.max(usize::from(m[16]));
            assert_eq!(w.deadline(), times.get(through).map(|t| t.after(s.age)));
        }
        w.tick(times[2].after(s.age));
        assert_eq!(w.subscribed(A), through == 3);
    });
}

#[test]
fn all_call_orders_execute_once_and_finish_every_number() {
    // #3532.6. Questions share an ordered path. Replies may pass each other.
    let s = Settings::default();
    let mut client = Calls::new(s, ROUTE);
    let mut server = Calls::new(s, ROUTE);
    let questions: Vec<_> = (1..=3)
        .map(|n| encode(client.ask(AT, value(n)).unwrap().1))
        .collect();
    for q in &questions {
        server.receive(AT, ROUTE, q).unwrap();
    }
    let replies = [
        encode(server.answer(AT, 1, Ok(value(1))).unwrap()),
        encode(server.answer(AT, 2, Err(value(2))).unwrap()),
        encode(server.answer(AT, 3, Ok(value(3))).unwrap()),
    ];
    schedules(&questions, |order| {
        let mut p = Calls::new(s, ROUTE);
        let mut seen = 0;
        for (_, m) in order {
            let got = p.receive(AT, ROUTE, m);
            if m.len() != questions[0].len() || m[8] > seen + 1 {
                assert!(got.is_err());
                break;
            }
            if m[8] <= seen {
                assert_eq!(got, Ok(None));
            } else {
                seen += 1;
                assert_eq!(
                    got,
                    Ok(Some(Request::Ask {
                        number: u64::from(seen),
                        body: value(seen)
                    }))
                );
            }
        }
        p.lost(AT, ROUTE);
        for m in &questions {
            assert!(p.receive(AT, ROUTE, m).is_err());
        }
    });
    schedules(&replies, |order| {
        let mut c = Calls::new(s, ROUTE);
        for n in 1..=3 {
            c.ask(AT, value(n)).unwrap();
        }
        let mut taken = [false; 3];
        for (_, m) in order {
            if m.len() != replies[0].len() {
                assert!(c.receive(AT, ROUTE, m).is_err());
                break;
            }
            c.receive(AT, ROUTE, m).unwrap();
            taken[usize::from(m[8] - 1)] = true;
        }
        c.lost(AT, ROUTE);
        let mut done = [false; 3];
        while let Some(result) = c.poll() {
            let n = match &result {
                Completion::Answer(n, _)
                | Completion::Error(n, _)
                | Completion::Lost(OutcomeUnknown { number: n }) => *n,
                _ => panic!("unexpected retirement"),
            };
            let i = n as usize - 1;
            assert!(!done[i]);
            done[i] = true;
            assert_eq!(
                result,
                if !taken[i] {
                    Completion::Lost(OutcomeUnknown { number: n })
                } else if n == 2 {
                    Completion::Error(n, value(2))
                } else {
                    Completion::Answer(n, value(n as u8))
                }
            );
        }
        assert_eq!(done, [true; 3]);
    });
}

#[test]
fn loss_carries_unknown_outcome_and_does_not_move_the_callers_deadline() {
    // #3532.6. Same error whether the service executed the question or not.
    let due = AT.after(Duration::from_secs(1));
    for acted in [false, true] {
        let mut c = Calls::new(Settings::default(), ROUTE);
        let mut p = Calls::new(Settings::default(), ROUTE);
        let (number, m) = c.ask(AT, value(0)).unwrap();
        if acted {
            p.receive(AT, ROUTE, &encode(m)).unwrap();
            p.answer(AT, number, Ok(value(42))).unwrap();
        }
        c.lost(AT, ROUTE);
        let Some(Completion::Lost(unknown)) = c.poll() else {
            panic!("expected loss")
        };
        assert_eq!(unknown.number, number);
        assert_eq!(
            unknown.to_string(),
            "request 1 lost, whether the service did the work is unknown"
        );
        // The caller still runs its original deadline. No second result.
        assert!(c.timeout(due, number).is_none());
        assert!(c.poll().is_none());
    }
}

#[test]
fn all_orders_of_break_and_data_fence_the_next_join() {
    // #3532.4. Channel aborts and data retain their kind at every cut.
    const DATA: usize = 0;
    const ABORT: usize = 1;
    let s = Settings::default();
    let mut w = Writer::new(s, value(30)).unwrap();
    start(&mut w, A, s);
    let initial = data(&mut w, A).unwrap();
    w.withdraw(AT);
    let stop = w.poll_abort().unwrap().payload().to_vec();
    let messages = [initial, stop];
    schedules(&messages, |order| {
        let mut w = Writer::new(s, value(30)).unwrap();
        let mut r = start(&mut w, A, s);
        let mut accepted = false;
        let mut reason = None;
        for &(source, bytes) in order {
            let result = match source {
                DATA => r.receive(AT, ROUTE, bytes),
                ABORT => r.aborted(AT, ROUTE, bytes),
                _ => unreachable!(),
            };
            if reason.is_some() {
                // Late messages cannot change the prefix or the first break.
                continue;
            }
            let complete = bytes.len() == messages[source].len();
            assert_eq!(result.is_ok(), complete);
            if source == ABORT {
                // With no tag there is only the channel loss. A truncated
                // tagged reason is an invalid feed message.
                reason = Some(if complete {
                    Reason::Withdrawn
                } else if bytes.is_empty() {
                    Reason::Lost
                } else {
                    Reason::Invalid
                });
            } else if complete {
                accepted = true;
            } else {
                reason = Some(Reason::Invalid);
            }
        }
        r.lost(AT, ROUTE);
        w.detach(AT, A, ROUTE);
        if accepted {
            sample(&mut r, 30);
        }
        state(&mut r, State::Broken(reason.unwrap_or(Reason::Lost)));
        assert!(r.poll().is_none());
        publish(&mut w, AT, 32);
        rebind(&mut w, &mut r, AT);
        assert!(r.receive(AT, ROUTE, &messages[DATA]).is_err());
        assert!(r.aborted(AT, ROUTE, &messages[ABORT]).is_err());
        assert!(r.poll().is_none());
        r.receive(AT, NEXT, &data(&mut w, A).unwrap()).unwrap();
        sample(&mut r, 32);
        w.receive(AT, A, NEXT, &control(&mut r)).unwrap();
        assert!(r.poll().is_none());
        assert_eq!(w.deadline(), None);
    });
}

#[test]
fn all_orders_of_request_and_cancellation_do_work_at_most_once() {
    // #3532.6. A cancellation arriving before its question fails closed.
    let s = Settings::default();
    let mut c = Calls::new(s, ROUTE);
    let (q, m) = c.ask(AT, value(0)).unwrap();
    let messages = [encode(m), encode(c.cancel(AT, q).unwrap())];
    schedules(&messages, |order| {
        let mut p = Calls::new(s, ROUTE);
        let mut asked = false;
        let mut cancelled = false;
        for (_, m) in order {
            let result = p.receive(AT, ROUTE, m);
            if *m == messages[0] {
                let request = Request::Ask {
                    number: q,
                    body: value(0),
                };
                assert_eq!(result, Ok((!asked).then_some(request)));
                asked = true;
            } else if *m == messages[1] && asked {
                assert_eq!(result, Ok((!cancelled).then_some(Request::Cancel(q))));
                cancelled = true;
            } else {
                assert!(result.is_err());
                break;
            }
        }
        p.lost(AT, ROUTE);
        assert!(p.answer(AT, q, Ok(value(0))).is_err());
    });
}

#[test]
fn every_binding_field_fences_old_data_and_replies() {
    // #3532.4,6. Even when join and request numbers coincide.
    let s = Settings::default();
    let mut w = Writer::new(s, value(1)).unwrap();
    let mut r = start(&mut w, A, s);
    let sample_message = data(&mut w, A).unwrap();
    let mut c = Calls::new(s, ROUTE);
    let mut p = Calls::new(s, ROUTE);
    let (_, question) = c.ask(AT, value(1)).unwrap();
    p.receive(AT, ROUTE, &encode(question)).unwrap();
    let answer = encode(p.answer(AT, 1, Ok(value(42))).unwrap());
    for old in [
        Binding {
            provider: ProcessId(70),
            ..ROUTE
        },
        Binding {
            grant: Grant(70),
            ..ROUTE
        },
        Binding {
            session: SessionId(70),
            ..ROUTE
        },
        Binding {
            channel: ChannelId(70),
            ..ROUTE
        },
    ] {
        w.detach(AT, A, old);
        assert!(w.subscribed(A));
        assert!(r.receive(AT, old, &sample_message).is_err());
        r.lost(AT, old);
        assert!(r.poll().is_none());
        assert!(c.receive(AT, old, &answer).is_err());
        c.lost(AT, old);
        assert!(c.poll().is_none());
    }
    r.receive(AT, ROUTE, &sample_message).unwrap();
    sample(&mut r, 1);
    c.receive(AT, ROUTE, &answer).unwrap();
    assert_eq!(c.poll(), Some(Completion::Answer(1, value(42))));
}

#[test]
fn oversize_sample_is_released_and_the_next_join_can_fit() {
    // #3532.3,4. An inadmissible sample must not pin storage indefinitely.
    let s = Settings {
        bytes: 8,
        ..Settings::default()
    };
    let large = Bytes::from([0; 32]);
    let mut w = Writer::new(s, large.clone()).unwrap();
    assert_eq!(Bytes::strong_count(&large), 1);
    let mut r = start(&mut w, A, s);
    abort(&mut w, &mut r, AT, ROUTE, Reason::Bytes);
    publish(&mut w, AT, 7);
    rebind(&mut w, &mut r, AT);
    r.receive(AT, NEXT, &data(&mut w, A).unwrap()).unwrap();
    sample(&mut r, 7);
}

#[test]
fn blocks_preserve_a_frozen_batch_while_the_writer_advances() {
    // #3532.1,5 and hgl_std#127 point 6. A paused send shares its source.
    let s = Settings::default();
    let body = Bytes::from([42; 1024]);
    let mut w = Writer::new(s, body.clone()).unwrap();
    let mut r = start(&mut w, A, s);
    assert_eq!(w.poll(A, &mut []), Some((0, false)));
    let mut out = vec![0; 100];
    assert_eq!(w.poll(A, &mut out), Some((100, false)));
    publish(&mut w, AT, 1);
    assert!(Bytes::strong_count(&body) > 1);
    out.extend(data(&mut w, A).unwrap());
    r.receive(AT, ROUTE, &out).unwrap();
    state(&mut r, State::Connected);
    assert!(matches!(r.poll(),Some(Event::Sample(v)) if v == body));
    w.receive(AT, A, ROUTE, &control(&mut r)).unwrap();
    assert_eq!(Bytes::strong_count(&body), 1);
    receive(&mut w, A, &mut r, AT);
    change(&mut r, 1);
}
