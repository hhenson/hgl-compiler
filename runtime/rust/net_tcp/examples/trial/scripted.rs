//! #3652. Move frames between the actual trial endpoints on a frozen clock.
//! No socket, process, wall-clock delay or measurement is involved.
use super::*;
use crate::traffic::{DELTA, IMAGE};
use hgl_net_tcp::Endpoint;

fn traffic(caller: bool, load: Load, window: usize, now: Instant) -> Traffic {
    let orders = Orders::new(if caller { 2000 } else { 0 }, 16, 0);
    let mut t = Traffic::new(caller, load, orders, window);
    t.clock = now;
    t
}

fn pair(load: Load, window: usize) -> (Protocol, Protocol) {
    let epoch = Instant::now();
    let mut client = session(true, ProcessId(2), window).unwrap();
    let mut server = session(false, ProcessId(2), window).unwrap();
    let zero = Time::default();
    client.tick(zero, 0).unwrap();
    let Some(Event::Dial(attempt)) = client.poll() else {
        panic!("expected dial")
    };
    let open = |session: &mut Session| session.opened(zero, attempt, zero).unwrap();
    open(&mut client);
    open(&mut server);
    let endpoint = |session, caller| Protocol {
        session,
        attempt,
        epoch,
        traffic: traffic(caller, load, window, epoch),
        order_queued: false,
        order_open: false,
    };
    (endpoint(client, true), endpoint(server, false))
}

fn transfer(from: &mut impl Trial, to: &mut impl Trial) -> usize {
    let mut block = [0; BLOCK];
    let n = from.produce(&mut block).unwrap();
    if n > 0 {
        from.sent(n).unwrap();
        to.receive(&block[..n]).unwrap();
    }
    n
}

fn warm(caller: &mut impl Trial, listener: &mut impl Trial) {
    for _ in 0..32 {
        transfer(caller, listener);
        transfer(listener, caller);
        if caller.traffic().warmed() {
            return;
        }
    }
    panic!("warm-up did not finish");
}

#[test]
fn admitted_order_beats_already_ready_delta_after_credit_control() {
    // hgl_std#134 §4. A regular ready(ORDER) would sit behind DELTA.
    let (mut caller, mut listener) = pair(Load::Deltas, HOLD);
    warm(&mut caller, &mut listener);
    let now = caller.epoch;
    caller.traffic.schedule(now);
    while caller.traffic.orders.pending() {
        assert_ne!(transfer(&mut caller, &mut listener), 0);
    }
    listener.session.ready(Time::default(), DELTA).unwrap();
    assert_ne!(transfer(&mut listener, &mut caller), 0);
    assert!(listener.order_queued);
    assert!(listener.traffic.orders.pending());
    assert_ne!(transfer(&mut listener, &mut caller), 0);
    assert!(!listener.order_queued);
    assert!(caller.traffic.orders.idle());
    assert_eq!(caller.traffic.deltas, 0);
    assert_ne!(transfer(&mut listener, &mut caller), 0);
    assert_eq!(caller.traffic.deltas, 1);
}

#[test]
fn urgent_request_waits_for_enough_order_credit_then_resumes() {
    let (mut caller, mut listener) = pair(Load::Orders, HOLD);
    warm(&mut caller, &mut listener);
    caller.traffic.orders = Orders::new(2000, 16, 1);
    listener.traffic.orders = Orders::new(0, 16, 1);
    // Withhold the listener's coalesced credit. Suppressed echoes let
    // the caller run out of ORDER bytes without hitting its reply limit.
    assert_ne!(transfer(&mut caller, &mut listener), 0);
    let orders = HOLD * PIECE / 32;
    for slot in 0..orders {
        let now = caller.epoch + MS * slot as u32;
        caller.traffic.clock = now;
        listener.traffic.clock = now;
        caller.traffic.schedule(now);
        assert_ne!(transfer(&mut caller, &mut listener), 0);
    }
    let now = caller.epoch + MS * orders as u32;
    caller.traffic.clock = now;
    listener.traffic.clock = now;
    caller.traffic.schedule(now);
    assert_eq!(transfer(&mut caller, &mut listener), 0);
    assert!(caller.traffic.orders.pending());
    assert_ne!(transfer(&mut listener, &mut caller), 0);
    assert_ne!(transfer(&mut caller, &mut listener), 0);
    assert_eq!(listener.traffic.orders.count, orders + 1);
}

#[test]
fn stalled_delta_credit_waits_for_input_then_resumes() {
    let (mut caller, mut listener) = pair(Load::Deltas, HOLD);
    warm(&mut caller, &mut listener);
    // Return warm-up ORDER credit before isolating DELTA.
    assert_ne!(transfer(&mut caller, &mut listener), 0);
    assert_eq!(transfer(&mut caller, &mut listener), 0);
    let now = listener.epoch + MS * 100;
    listener.traffic.clock = now;
    caller.traffic.clock = now;
    // Leave every credit return queued at the caller. The remaining
    // grant is nonzero but cannot hold another whole delta.
    for _ in 0..HOLD * PIECE / 64 {
        assert_ne!(transfer(&mut listener, &mut caller), 0);
    }
    let before = listener.traffic.deltas;
    assert_eq!(before as usize, HOLD * PIECE / 64);
    let deadline = listener.deadline().unwrap();
    let scheduled = listener.traffic.schedule(now);
    assert_eq!(transfer(&mut listener, &mut caller), 0);
    assert!(listener.traffic.wants(DELTA, now));
    assert_eq!(
        listener.traffic.wake(now, scheduled, false, deadline),
        deadline
    );
    assert!(deadline > now);
    assert_ne!(transfer(&mut caller, &mut listener), 0);
    assert_ne!(transfer(&mut listener, &mut caller), 0);
    assert_eq!(listener.traffic.deltas, before + 1);
}

#[test]
fn stalled_listener_waits_for_writable_then_rearms_step() {
    let (mut caller, mut listener) = pair(Load::Deltas, HOLD);
    warm(&mut caller, &mut listener);
    let start = listener.epoch;
    let mut block = [0; BLOCK];
    let n = listener.produce(&mut block).unwrap();
    assert!(n > 1);
    listener.sent(1).unwrap();
    let deadline = listener.deadline().unwrap();
    // A partial write keeps the driver busy across the next STEP.
    for now in [start, start + MS] {
        let scheduled = listener.traffic.schedule(now);
        assert_eq!(
            listener.traffic.wake(now, scheduled, true, deadline),
            deadline
        );
        assert!(deadline > now);
    }
    listener.traffic.clock = start + MS;
    listener.sent(n - 1).unwrap();
    caller.receive(&block[..n]).unwrap();
    for _ in 0..10 {
        assert_ne!(transfer(&mut listener, &mut caller), 0);
    }
    assert_eq!(transfer(&mut listener, &mut caller), 0);
    let wake = listener.traffic.wake(start + MS, None, false, deadline);
    assert_eq!(wake, start + Duration::from_micros(1100));
    assert_eq!(caller.traffic.deltas, 11);
}

fn held(caller: &mut impl Trial, listener: &mut impl Trial, window: usize) {
    warm(caller, listener);
    let now = caller.traffic().clock;
    assert_eq!(caller.traffic().images, window as u64);
    assert!(listener.traffic().wants(IMAGE, now));
    assert_eq!(transfer(listener, caller), 0);
    caller.traffic().schedule(now);
    for _ in 0..8 {
        transfer(caller, listener);
        transfer(listener, caller);
    }
    assert_eq!(caller.traffic().held_replies, 1);
    assert_eq!(caller.traffic().images, window as u64);
    assert_eq!(caller.traffic().release, 0);
    let release = now + Duration::from_secs(1);
    caller.traffic().clock = release;
    caller.traffic().schedule(release);
    assert_ne!(transfer(caller, listener), 0);
    assert_ne!(transfer(listener, caller), 0);
    assert_eq!(caller.traffic().images, window as u64 + 1);
    caller.traffic().check().unwrap();
}

#[test]
fn mux_credit_alone_holds_the_full_image_window() {
    for window in 2..=4 {
        let (mut caller, mut listener) = pair(Load::Held, window);
        held(&mut caller, &mut listener, window);
    }
}

#[test]
fn plain_credit_alone_holds_the_full_image_window() {
    for window in 2..=4 {
        let now = Instant::now();
        let endpoint = |caller| Plain::new(traffic(caller, Load::Held, window, now));
        held(&mut endpoint(true), &mut endpoint(false), window);
    }
}

#[test]
fn spurious_connect_wakes_require_a_peer() {
    let mut wakes = 0;
    let mut peers = [
        Err(io::ErrorKind::NotConnected.into()),
        Err(rustix::io::Errno::INPROGRESS.into()),
        Ok(loopback()),
    ]
    .into_iter();
    finish_connect(
        || {
            wakes += 1;
            Ok(())
        },
        || Ok(None),
        || peers.next().unwrap(),
    )
    .unwrap();
    assert_eq!(wakes, 3);
}

#[test]
fn connect_refusal_precedes_peer_check() {
    let err = finish_connect(
        || Ok(()),
        || Ok(Some(io::ErrorKind::ConnectionRefused.into())),
        || unreachable!(),
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::ConnectionRefused);
}
