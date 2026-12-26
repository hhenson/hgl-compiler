//! #3530. Constant-rate, ordered carrier with virtual time.
use hgl_net::mux::{
    ABORT_BYTES, Event, Fill, HEADER, Mux, Offer, Settings, Size, UrgentSlots, record_channel,
};
use hgl_net::{ChannelId, ProcessId, SessionId, Time};
use std::collections::VecDeque;
use std::time::Duration;

const NOW: Time = Time(Duration::ZERO);
const REASON: [u8; ABORT_BYTES] = [0xff, 0, 42, 1, 2, 3, 4, 5, 6, 0x80];

fn pair(s: Settings) -> (Mux, Mux) {
    let make = |a, b| Mux::new(s, SessionId(9), ProcessId(a), ProcessId(b)).unwrap();
    (make(1, 2), make(2, 1))
}

fn control(m: &mut Mux, now: Time) -> Option<Vec<u8>> {
    let mut out = [0; HEADER + 12];
    let n = m
        .poll(now, &mut out, |_, _| panic!("unexpected data"))
        .unwrap()?;
    m.drained(now, n).unwrap();
    Some(out[..n].to_vec())
}

fn accept(a: &mut Mux, b: &mut Mux, id: ChannelId) {
    let reply = control(b, NOW).unwrap();
    assert_eq!(a.receive(NOW, &reply), Ok(Event::Accepted(id)));
}

fn connect(a: &mut Mux, b: &mut Mux) -> ChannelId {
    let id = a.open(NOW).unwrap();
    let open = control(a, NOW).unwrap();
    assert_eq!(b.receive(NOW, &open), Ok(Event::Opened(id)));
    accept(a, b, id);
    id
}

// #3530.3–4. One byte per 16 ns. Start arrivals inside partial writes.
fn load(large: usize, reserved: bool) {
    const SMALL: usize = 20;
    const SIZE: usize = 64 << 20;
    const PERIOD: usize = 250_000; // 4 ms
    let s = Settings::default();
    let (mut a, mut b) = pair(s);
    let ids: Vec<_> = (0..large + SMALL)
        .map(|_| connect(&mut a, &mut b))
        .collect();
    let index = |id: ChannelId| (id.0 as usize - 1) / 2;
    let block = s.block_bytes;
    let bound = s.queue_bytes + large * block + SMALL * (HEADER + 32);
    assert!(bound < PERIOD);
    if reserved {
        // One slot per small sender, returned before the next scheduled arrival.
        let slots = UrgentSlots {
            count: SMALL as u32,
            drain: Duration::from_nanos(bound as u64 * 16),
            extra: Duration::ZERO,
        };
        slots
            .admit(
                &mut a,
                SMALL as u32,
                Duration::from_nanos(PERIOD as u64 * 16),
                32,
            )
            .unwrap();
    }
    let pattern: Vec<_> = (0..large)
        .map(|i| {
            (0..65536 + block)
                .map(|n| ((n % 65536) % 251 + i) as u8)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut sent = vec![0; large];
    let mut got = vec![0; large];
    let mut replies = [0; SMALL];
    for &id in &ids[..large] {
        a.ready(NOW, id).unwrap();
    }
    let mut flight = VecDeque::new();
    let mut out = vec![0; block];
    let mut elapsed = 0;
    let mut next = 123;
    let mut batches = 0;
    let mut offset = 0;
    let mut longest = 0;
    let time = |bytes: usize| Time(Duration::from_nanos(bytes as u64 * 16));
    loop {
        let now = time(elapsed);
        if elapsed == next && sent.iter().any(|&v| v < SIZE) {
            for &id in &ids[large..] {
                if reserved {
                    a.ready_urgent(now, id).unwrap();
                } else {
                    a.ready(now, id).unwrap();
                }
                // A duplicate notification must not buy a second turn.
                a.ready(now, id).unwrap();
            }
            next += PERIOD;
            batches += 1;
        }
        while let Some(n) = a
            .poll(now, &mut out, |id, buf| {
                let i = index(id);
                if i >= large {
                    buf[..32].fill(i as u8);
                    return Fill {
                        written: 32,
                        more: false,
                    };
                }
                let start = sent[i] % 65536;
                let n = buf.len().min(SIZE - sent[i]);
                buf[..n].copy_from_slice(&pattern[i][start..start + n]);
                sent[i] += n;
                Fill {
                    written: n,
                    more: sent[i] < SIZE,
                }
            })
            .unwrap()
        {
            flight.push_back(out[..n].to_vec());
            assert!(a.queued() <= s.queue_bytes);
            if large == 2 {
                assert!(sent[0].abs_diff(sent[1]) <= block - HEADER);
            }
        }
        let Some(msg) = flight.front() else { break };
        let mut step = msg.len() - offset;
        if sent.iter().any(|&v| v < SIZE) {
            step = step.min(next - elapsed);
        }
        offset += step;
        elapsed += step;
        let now = time(elapsed);
        a.drained(now, step).unwrap();
        if offset < msg.len() {
            continue;
        }
        offset = 0;
        let Event::Data(id, bytes) = b.receive(now, msg).unwrap() else {
            panic!()
        };
        let i = index(id);
        if i < large {
            let start = got[i] % 65536;
            assert_eq!(bytes, &pattern[i][start..start + bytes.len()]);
            got[i] += bytes.len();
        } else {
            assert_eq!(bytes, &[i as u8; 32]);
            let scheduled = 123 + PERIOD * replies[i - large];
            let wait = elapsed - scheduled;
            assert!(wait <= bound, "{wait} > {bound}");
            longest = longest.max(wait);
            replies[i - large] += 1;
        }
        b.taken(now, id, bytes.len()).unwrap();
        let credit = control(&mut b, now).unwrap();
        assert_eq!(a.receive(now, &credit), Ok(Event::Credit(id)));
        flight.pop_front();
    }
    assert_eq!(got, vec![SIZE; large]);
    assert!(batches > 250);
    assert_eq!(replies, [batches; SMALL]);
    // No idle time or unused bulk turns. Only the last block may be short.
    let bulk = SIZE + SIZE.div_ceil(block - HEADER) * HEADER;
    assert_eq!(elapsed, large * bulk + SMALL * batches * (HEADER + 32));
    eprintln!(
        "reserved={reserved}, {large} bulk, {batches} batches, max {:?}, bound {:?}",
        time(longest),
        time(bound)
    );
}

#[test]
fn twenty_periodic_senders_and_one_image() {
    load(1, false);
    load(1, true);
}

#[test]
fn two_images_share_the_remainder_equally() {
    load(2, false);
    load(2, true);
}

fn small() -> Settings {
    Settings {
        block_bytes: HEADER + 8,
        window: 8,
        ..Settings::default()
    }
}

fn data(m: &mut Mux, expected: ChannelId, bytes: &[u8], more: bool) -> Vec<u8> {
    let mut out = [0; HEADER + 8];
    let n = m
        .poll(NOW, &mut out, |id, buf| {
            assert_eq!(id, expected);
            buf[..bytes.len()].copy_from_slice(bytes);
            Fill {
                written: bytes.len(),
                more,
            }
        })
        .unwrap()
        .unwrap();
    assert_eq!(n, HEADER + bytes.len());
    m.drained(NOW, n).unwrap();
    out[..n].to_vec()
}

fn undrained(m: &mut Mux, expected: ChannelId, len: usize, byte: u8) -> Vec<u8> {
    full_turn(m, expected, len, byte, true)
}

fn full_turn(m: &mut Mux, expected: ChannelId, len: usize, byte: u8, more: bool) -> Vec<u8> {
    let mut out = vec![0; HEADER + len];
    let n = m
        .poll(NOW, &mut out, |id, buf| {
            assert_eq!((id, buf.len()), (expected, len));
            buf.fill(byte);
            Fill { written: len, more }
        })
        .unwrap();
    assert_eq!(n, Some(HEADER + len));
    out
}

fn idle(m: &mut Mux) {
    assert_eq!(
        m.poll(NOW, &mut [0; HEADER + 8], |_, _| panic!("early encode")),
        Ok(None)
    );
}

// #3530.1. Crossed opens, both directions, simultaneous close, reuse of slots only.
#[test]
fn both_ends_open_and_write_without_reusing_numbers() {
    let (mut a, mut b) = pair(Settings {
        channels: 2,
        ..small()
    });
    for i in 0..64 {
        let x = a.open(NOW).unwrap();
        let y = b.open(NOW).unwrap();
        assert_eq!((x, y), (ChannelId(2 * i + 1), ChannelId(2 * i + 2)));
        a.ready(NOW, x).unwrap();
        b.ready(NOW, y).unwrap();
        assert_eq!(
            b.receive(NOW, &control(&mut a, NOW).unwrap()),
            Ok(Event::Opened(x))
        );
        assert_eq!(
            a.receive(NOW, &control(&mut b, NOW).unwrap()),
            Ok(Event::Opened(y))
        );
        accept(&mut a, &mut b, x);
        accept(&mut b, &mut a, y);
        assert!(a.open(NOW).is_err());
        assert!(b.open(NOW).is_err());
        a.ready(NOW, y).unwrap();
        b.ready(NOW, x).unwrap();
        for id in [x, y] {
            let msg = data(&mut a, id, b"up", false);
            assert_eq!(b.receive(NOW, &msg), Ok(Event::Data(id, b"up")));
        }
        for id in [y, x] {
            let msg = data(&mut b, id, b"down", false);
            assert_eq!(a.receive(NOW, &msg), Ok(Event::Data(id, b"down")));
            a.close(NOW, id).unwrap();
            b.close(NOW, id).unwrap();
            let left = control(&mut a, NOW).unwrap();
            let right = control(&mut b, NOW).unwrap();
            assert_eq!(a.receive(NOW, &right), Ok(Event::Closed(id)));
            assert_eq!(b.receive(NOW, &left), Ok(Event::Closed(id)));
            assert!(a.ready(NOW, id).is_err());
        }
    }
}

// #3530.2,4. No speculative pull, including after receipt but before consumption.
#[test]
fn stalled_reader_only_stops_its_channel() {
    let (mut a, mut b) = pair(small());
    let x = connect(&mut a, &mut b);
    let y = connect(&mut a, &mut b);
    a.ready(NOW, x).unwrap();
    a.ready(NOW, y).unwrap();
    let first = data(&mut a, x, b"12345678", true);
    assert_eq!(b.receive(NOW, &first), Ok(Event::Data(x, b"12345678")));
    for _ in 0..3 {
        let other = data(&mut a, y, b"ok", true);
        assert_eq!(b.receive(NOW, &other), Ok(Event::Data(y, b"ok")));
    }
    let last = data(&mut a, y, b"ok", false);
    b.receive(NOW, &last).unwrap();
    idle(&mut a);
    idle(&mut b);
    b.taken(NOW, x, 1).unwrap();
    b.taken(NOW, x, 2).unwrap();
    assert!(b.taken(NOW, x, 6).is_err());
    idle(&mut a);
    let grant = control(&mut b, NOW).unwrap();
    idle(&mut b);
    assert_eq!(a.receive(NOW, &grant), Ok(Event::Credit(x)));
    let out = undrained(&mut a, x, 3, 42);
    assert_eq!(
        b.receive(NOW, &out[..HEADER + 3]),
        Ok(Event::Data(x, &[42; 3]))
    );
    idle(&mut a);
}

// #3530.3–4. A partially drained block remains charged. Only the source
// knows the latest value while blocked. Zero suspends even with more set.
#[test]
fn short_fills_rotate_and_blocked_work_can_collapse() {
    let s = Settings {
        control_bytes: HEADER,
        queue_bytes: 2 * HEADER + 8,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let x = connect(&mut a, &mut b);
    let y = connect(&mut a, &mut b);
    a.ready(NOW, x).unwrap();
    a.ready(NOW, y).unwrap();
    let mut out = [0; HEADER + 8];
    let n = a
        .poll(NOW, &mut out, |id, buf| {
            assert_eq!(id, x);
            assert_eq!(buf.len(), 8);
            buf[0] = 7;
            Fill {
                written: 1,
                more: true,
            }
        })
        .unwrap()
        .unwrap();
    assert_eq!(b.receive(NOW, &out[..n]), Ok(Event::Data(x, &[7])));
    assert_eq!(a.queued(), HEADER + 1);
    assert!(a.drained(NOW, n + 1).is_err());
    a.drained(NOW, n - 1).unwrap();
    let mut latest = 0;
    for v in 1..=9 {
        latest = v;
        a.ready(NOW, y).unwrap();
        idle(&mut a);
    }
    assert_eq!(a.queued(), 1);
    a.drained(NOW, 1).unwrap();
    let msg = data(&mut a, y, &[latest], false);
    assert_eq!(b.receive(NOW, &msg), Ok(Event::Data(y, &[9])));
    let mut calls = 0;
    assert_eq!(
        a.poll(NOW, &mut out, |id, buf| {
            calls += 1;
            assert_eq!((id, buf.len()), (x, 7));
            Fill {
                written: 0,
                more: true,
            }
        }),
        Ok(None)
    );
    assert_eq!(calls, 1);
    idle(&mut a);
    a.ready(NOW, x).unwrap();
    assert_eq!(
        b.receive(NOW, &data(&mut a, x, b"end", false)),
        Ok(Event::Data(x, b"end"))
    );
}

// #3530.5–6. A full bulk allowance leaves room for every control kind.
// Hold the ordered prefix (including a partial write) until all are submitted.
#[test]
fn reserved_controls_follow_the_frozen_prefix_and_precede_new_bulk() {
    let s = Settings {
        window: 16,
        control_bytes: 3 * HEADER,
        queue_bytes: 4 * HEADER + 8,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let x = connect(&mut a, &mut b);
    let y = connect(&mut a, &mut b);
    b.ready(NOW, y).unwrap();
    a.receive(NOW, &data(&mut b, y, b"ok", false)).unwrap();
    a.ready(NOW, x).unwrap();
    a.ready(NOW, y).unwrap();
    let first = undrained(&mut a, x, 8, 1);
    idle(&mut a);
    a.drained(NOW, 1).unwrap();
    a.heartbeat(NOW).unwrap();
    a.heartbeat(NOW).unwrap();
    a.taken(NOW, y, 2).unwrap();
    let z = a.open(NOW).unwrap();
    a.close(NOW, x).unwrap();
    a.close(NOW, x).unwrap();
    let mut records = [[0; HEADER]; 3];
    for record in &mut records {
        assert_eq!(a.poll(NOW, record, |_, _| panic!()), Ok(Some(HEADER)));
    }
    assert_eq!(a.queued(), s.queue_bytes - 1);
    idle(&mut a);
    assert_eq!(b.receive(NOW, &first), Ok(Event::Data(x, &[1; 8])));
    for (record, event) in
        records
            .iter()
            .zip([Event::Credit(y), Event::Opened(z), Event::Closed(x)])
    {
        assert_eq!(b.receive(NOW, record), Ok(event));
    }
    a.cancel_heartbeat(NOW);
    a.drained(NOW, a.queued()).unwrap();
    accept(&mut a, &mut b, z);
    assert_eq!(
        b.receive(NOW, &data(&mut a, y, b"next", false)),
        Ok(Event::Data(y, b"next"))
    );
    assert_eq!(
        a.receive(NOW, &control(&mut b, NOW).unwrap()),
        Ok(Event::Closed(x))
    );
    idle(&mut a);
    idle(&mut b);
}

// #3530.1–6. Exercise each ordering of five independent records. For each
// prefix, lose the next record and break. Also inject every truncation,
// a successor arriving first and a duplicate. After rejection retry in order
// to check state did not change (a real owner would retire the session).
#[test]
fn all_120_orders_with_cuts_loss_replay_and_delay() {
    for mut rank in 0..120 {
        let mut order = [0, 1, 2, 3, 4];
        for i in (1..5).rev() {
            order.swap(i, rank % (i + 1));
            rank /= i + 1;
        }
        for prefix in 0..=5 {
            let (mut a, mut b) = pair(small());
            let x = connect(&mut a, &mut b);
            let y = connect(&mut a, &mut b);
            let z = connect(&mut a, &mut b);
            b.ready(NOW, y).unwrap();
            a.receive(NOW, &data(&mut b, y, b"a", false)).unwrap();
            let mut stream = Vec::new();
            for op in order {
                let expected = match op {
                    0 => Event::Opened(a.open(NOW).unwrap()),
                    1 => {
                        a.ready(NOW, x).unwrap();
                        stream.push((
                            data(&mut a, x, b"abc", false),
                            Event::Data(x, b"abc".as_slice()),
                        ));
                        continue;
                    }
                    2 => {
                        a.taken(NOW, y, 1).unwrap();
                        Event::Credit(y)
                    }
                    3 => {
                        a.heartbeat(NOW).unwrap();
                        Event::Heartbeat
                    }
                    _ => {
                        a.close(NOW, z).unwrap();
                        Event::Closed(z)
                    }
                };
                stream.push((control(&mut a, NOW).unwrap(), expected));
            }
            // A final marker exposes a hole even at position five.
            a.heartbeat(NOW).unwrap();
            stream.push((control(&mut a, NOW).unwrap(), Event::Heartbeat));
            let mut live = vec![x, y, z];
            for (i, (record, event)) in stream.iter().take(prefix).enumerate() {
                let now = Time(Duration::from_millis(i as u64));
                assert!(b.receive(now, &stream[i + 1].0).is_err());
                for cut in 0..record.len() {
                    assert!(b.receive(now, &record[..cut]).is_err());
                }
                let mut extra = record.clone();
                extra.push(1);
                assert!(b.receive(now, &extra).is_err());
                assert_eq!(&b.receive(now, record).unwrap(), event);
                assert!(b.receive(now, record).is_err());
                match event {
                    Event::Opened(id) => live.push(*id),
                    Event::Closed(id) => live.retain(|v| v != id),
                    _ => {}
                }
            }
            let later = Time(Duration::from_secs(1));
            if prefix < 5 {
                assert!(b.receive(later, &stream[prefix + 1].0).is_err());
            }
            let mut ended = Vec::new();
            b.broken(later, &42, |id, reason| {
                assert_eq!(*reason, 42);
                ended.push(id);
            });
            assert_eq!(ended, live);
            b.broken(later, &0, |_, _| panic!("ended twice"));
            assert!(b.receive(later, &stream[prefix].0).is_err());
            assert!(b.open(later).is_err());
            assert!(b.poll(later, &mut [0; HEADER], |_, _| panic!()).is_err());
        }
    }
}

// #3530.3,5. Sustained controls cannot postpone a ready turn indefinitely.
#[test]
fn continuous_control_still_allows_a_data_turn() {
    let s = Settings {
        control_burst: 2,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let id = connect(&mut a, &mut b);
    a.ready(NOW, id).unwrap();
    for _ in 0..8 {
        for _ in 0..s.control_burst {
            a.heartbeat(NOW).unwrap();
            assert_eq!(
                b.receive(NOW, &control(&mut a, NOW).unwrap()),
                Ok(Event::Heartbeat)
            );
        }
        a.heartbeat(NOW).unwrap();
        assert_eq!(
            b.receive(NOW, &data(&mut a, id, b"x", true)),
            Ok(Event::Data(id, b"x"))
        );
    }
}

// #3530.3, review 14336. A fresh burst after every urgent turn would
// let four OPENs per period keep an ordinary sender waiting forever.
#[test]
fn urgent_turns_preserve_the_ordinary_control_quota() {
    let s = Settings {
        queue_bytes: 96,
        control_bytes: HEADER,
        control_burst: 8,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let ordinary = connect(&mut a, &mut b);
    let urgent = connect(&mut a, &mut b);
    let ms = Duration::from_millis;
    let period = ms(146);
    let slots = UrgentSlots {
        drain: ms(s.queue_bytes as u64),
        ..UrgentSlots::default()
    };
    let urgent_bound = slots.admit(&mut a, 1, period, 1).unwrap();
    for _ in 0..20 {
        a.open(NOW).unwrap();
    }
    a.ready(NOW, ordinary).unwrap();
    let mut out = [0; HEADER + 8];
    for _ in 0..2 {
        assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
    }
    let mut opens = 2;
    let mut sent = 0;
    let mut last = None;
    // Drain one byte per ms. The last byte of each submitted record
    // leaves after exactly the prefix now charged to the writer.
    let total = 20 * HEADER + 6 * (HEADER + 1);
    for t in 0..=total {
        let now = Time(ms(t as u64));
        if t > 0 {
            a.drained(now, 1).unwrap();
        }
        if sent < 5 && now.0 == period * sent {
            a.ready_urgent(now, urgent).unwrap();
        }
        while let Some(n) = a
            .poll(now, &mut out, |_, buf| {
                buf[0] = 1;
                Fill {
                    written: 1,
                    more: false,
                }
            })
            .unwrap()
        {
            let end = now.0 + ms(a.queued() as u64);
            match record_channel(&out[..n]).unwrap() {
                id if id == urgent => {
                    assert!(end - period * sent <= urgent_bound);
                    sent += 1;
                }
                id if id == ordinary => last = Some((end, opens)),
                _ => opens += 1,
            }
        }
    }
    assert_eq!((opens, sent, a.queued()), (20, 5, 0));
    let (end, ahead) = last.unwrap();
    let bound = s.queue_bytes + s.control_burst * (HEADER + 12) + 6 * (HEADER + 1);
    eprintln!("ordinary last={end:?} bound={bound} ms, {ahead} OPENs ahead");
    assert!(end <= ms(bound as u64));
    assert_eq!(ahead, s.control_burst);
}

// #3530.1–2. Valid serials cannot bypass the limits.
#[test]
fn peer_limits_and_malformed_records_are_atomic() {
    let s = Settings {
        channels: 1,
        window: 3,
        ..small()
    };
    let (mut a, _) = pair(small());
    let (_, mut b) = pair(s);
    let x = a.open(NOW).unwrap();
    let open = control(&mut a, NOW).unwrap();
    for byte in [0, 8, 24, 28] {
        let mut bad = open.clone();
        bad[byte] ^= 0xff;
        assert!(b.receive(NOW, &bad).is_err());
    }
    assert_eq!(b.receive(NOW, &open), Ok(Event::Opened(x)));
    accept(&mut a, &mut b, x);
    a.ready(NOW, x).unwrap();
    let msg = data(&mut a, x, b"123", true);
    let mut bad = msg.clone();
    bad[25..HEADER].fill(255);
    assert!(matches!(
        b.receive(NOW, &bad),
        Err(hgl_net::Error::TooLong { .. })
    ));
    assert_eq!(b.receive(NOW, &msg), Ok(Event::Data(x, b"123")));
    let excess = data(&mut a, x, b"4", false);
    assert!(b.receive(NOW, &excess).is_err());
    b.taken(NOW, x, 2).unwrap();
    assert!(b.receive(NOW, &excess).is_err());
    let grant = control(&mut b, NOW).unwrap();
    let mut inflated = grant.clone();
    inflated[25..HEADER].fill(255);
    assert!(a.receive(NOW, &inflated).is_err());
    assert_eq!(a.receive(NOW, &grant), Ok(Event::Credit(x)));
    assert_eq!(b.receive(NOW, &excess), Ok(Event::Data(x, b"4")));
    let other = a.open(NOW).unwrap();
    let second = control(&mut a, NOW).unwrap();
    let mut reused = second.clone();
    reused[17..25].copy_from_slice(&x.0.to_be_bytes());
    assert!(matches!(
        b.receive(NOW, &reused),
        Err(hgl_net::Error::Malformed(_))
    ));
    assert_eq!(b.receive(NOW, &second), Ok(Event::Rejected(other)));
    assert_eq!(
        a.receive(NOW, &control(&mut b, NOW).unwrap()),
        Ok(Event::Rejected(other))
    );
}

// #3530.6. Local opens and closes remain live until the peer ends them.
#[test]
fn loss_includes_unannounced_and_closing_channels() {
    let (mut a, mut b) = pair(small());
    let x = connect(&mut a, &mut b);
    a.close(NOW, x).unwrap();
    assert_eq!(
        b.receive(NOW, &control(&mut a, NOW).unwrap()),
        Ok(Event::Closed(x))
    );
    let y = a.open(NOW).unwrap();
    a.ready(NOW, y).unwrap();
    let mut ended = vec![];
    a.broken(NOW, &"reset", |id, r| ended.push((id, *r)));
    assert_eq!(ended, [(x, "reset"), (y, "reset")]);
    b.broken(NOW, &"reset", |_, _| panic!("already closed"));
}

// #3530.3,5. The queue limit includes outer bytes even on very small records.
#[test]
fn carrier_envelopes_count_until_the_last_byte_drains() {
    let h = HEADER + 7;
    let s = Settings {
        envelope_bytes: 7,
        block_bytes: h + 4,
        control_bytes: h,
        queue_bytes: 2 * h + 4,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let id = a.open(NOW).unwrap();
    let mut out = [0; HEADER + 4];
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
    assert_eq!(b.receive(NOW, &out[..HEADER]), Ok(Event::Opened(id)));
    accept(&mut a, &mut b, id);
    b.drained(NOW, 7).unwrap();
    assert_eq!(a.queued(), h);
    a.ready(NOW, id).unwrap();
    a.drained(NOW, h - 1).unwrap();
    idle(&mut a);
    a.drained(NOW, 1).unwrap();
    let record = undrained(&mut a, id, 4, 3);
    assert_eq!(b.receive(NOW, &record), Ok(Event::Data(id, &[3; 4])));
    a.open(NOW).unwrap();
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
    assert_eq!(a.queued(), s.queue_bytes);
    a.open(NOW).unwrap();
    a.drained(NOW, h - 1).unwrap();
    idle(&mut a);
    a.drained(NOW, 1).unwrap();
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
}

// #3530.1–5. Reject impossible budgets and local mistakes before use.
#[test]
fn invalid_limits_and_fills_never_spend_a_turn() {
    let s = small();
    for bad in [
        Settings {
            block_bytes: HEADER,
            ..s
        },
        Settings {
            envelope_bytes: usize::MAX,
            ..s
        },
        Settings {
            control_bytes: HEADER - 1,
            ..s
        },
        Settings {
            queue_bytes: s.control_bytes + s.block_bytes - 1,
            ..s
        },
        Settings {
            control_burst: 0,
            ..s
        },
        Settings { window: 0, ..s },
        Settings { channels: 0, ..s },
    ] {
        assert!(Mux::new(bad, SessionId(1), ProcessId(1), ProcessId(2)).is_err());
    }
    assert!(Mux::new(s, SessionId(1), ProcessId(1), ProcessId(1)).is_err());
    let (mut a, mut b) = pair(s);
    let x = connect(&mut a, &mut b);
    a.ready(NOW, x).unwrap();
    assert!(a.poll(NOW, &mut [0; HEADER], |_, _| panic!()).is_err());
    assert!(
        a.poll(NOW, &mut [0; HEADER + 8], |_, _| Fill {
            written: usize::MAX,
            more: true
        })
        .is_err()
    );
    assert_eq!(a.queued(), 0);
    assert_eq!(
        b.receive(NOW, &data(&mut a, x, b"still ok", false)),
        Ok(Event::Data(x, b"still ok"))
    );
}

// #3530.1. Both contenders reserve the last slot. Neither can send on
// speculation and a refusal affects only the new number.
#[test]
fn crossed_last_slot_keeps_the_old_channel_alive() {
    let (mut a, mut b) = pair(Settings {
        channels: 2,
        ..small()
    });
    let old = connect(&mut a, &mut b);
    let x = a.open(NOW).unwrap();
    let y = b.open(NOW).unwrap();
    a.ready(NOW, x).unwrap();
    b.ready(NOW, y).unwrap();
    let left = control(&mut a, NOW).unwrap();
    let right = control(&mut b, NOW).unwrap();
    idle(&mut a);
    idle(&mut b);
    assert_eq!(b.receive(NOW, &left), Ok(Event::Rejected(x)));
    assert_eq!(a.receive(NOW, &right), Ok(Event::Rejected(y)));
    let no_y = control(&mut a, NOW).unwrap();
    let no_x = control(&mut b, NOW).unwrap();
    a.ready(NOW, old).unwrap();
    let msg = data(&mut a, old, b"live", false);
    assert_eq!(b.receive(NOW, &no_y), Ok(Event::Rejected(y)));
    assert_eq!(b.receive(NOW, &msg), Ok(Event::Data(old, b"live")));
    assert_eq!(a.receive(NOW, &no_x), Ok(Event::Rejected(x)));
    b.ready(NOW, old).unwrap();
    assert_eq!(
        a.receive(NOW, &data(&mut b, old, b"back", false)),
        Ok(Event::Data(old, b"back"))
    );
    assert!(connect(&mut a, &mut b) > x);
}

// #3530.3. Envelope bounds are local to each writer.
#[test]
fn asymmetric_envelopes_share_the_wire_limit() {
    let (mut a, _) = pair(Settings {
        envelope_bytes: 1,
        ..small()
    });
    let (_, mut b) = pair(Settings {
        envelope_bytes: 2,
        ..small()
    });
    let x = connect(&mut a, &mut b);
    a.ready(NOW, x).unwrap();
    b.ready(NOW, x).unwrap();
    let left = undrained(&mut a, x, 7, 1);
    let right = undrained(&mut b, x, 6, 2);
    assert_eq!(b.receive(NOW, &left), Ok(Event::Data(x, &[1; 7])));
    assert_eq!(a.receive(NOW, &right), Ok(Event::Data(x, &[2; 6])));
    assert_eq!(a.queued(), 1 + HEADER + 8);
    assert_eq!(b.queued(), 2 + HEADER + 8);
}

// #3530.5, #3546.5. A real write is distinct from a later drain receipt.
#[test]
fn resumed_writes_retract_only_the_pending_heartbeat() {
    let s = Settings {
        block_bytes: HEADER + 8,
        control_bytes: HEADER,
        queue_bytes: 2 * HEADER + 8,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let id = connect(&mut a, &mut b);
    a.ready(NOW, id).unwrap();
    let msg = undrained(&mut a, id, 8, 9);
    let second = a.open(NOW).unwrap();
    let mut open = [0; HEADER];
    assert_eq!(a.poll(NOW, &mut open, |_, _| panic!()), Ok(Some(HEADER)));
    assert_eq!(a.queued(), s.queue_bytes);
    a.heartbeat(NOW).unwrap();
    idle(&mut a);
    let later = NOW.after(Duration::from_secs(1));
    a.cancel_heartbeat(later);
    a.drained(later, s.queue_bytes).unwrap();
    idle(&mut a);
    assert_eq!(b.receive(later, &msg), Ok(Event::Data(id, &[9; 8])));
    assert_eq!(b.receive(later, &open), Ok(Event::Opened(second)));
    a.heartbeat(later).unwrap();
    assert_eq!(
        b.receive(later, &control(&mut a, later).unwrap()),
        Ok(Event::Heartbeat)
    );
}

// #3530.3. Five opens take longer than the bound for an eligible sender.
#[test]
fn the_wait_starts_on_acceptance_not_pending_open() {
    let s = Settings {
        control_burst: 1,
        control_bytes: HEADER,
        queue_bytes: 66,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let ids: Vec<_> = (0..5).map(|_| a.open(NOW).unwrap()).collect();
    let last = ids[4];
    a.ready(NOW, last).unwrap();
    let mut elapsed = 0;
    for id in ids {
        let msg = control(&mut a, NOW).unwrap();
        elapsed += msg.len();
        assert_eq!(b.receive(NOW, &msg), Ok(Event::Opened(id)));
    }
    idle(&mut a);
    for _ in 0..5 {
        let ack = control(&mut b, NOW).unwrap();
        a.receive(NOW, &ack).unwrap();
    }
    let eligible = elapsed;
    let msg = data(&mut a, last, b"!", false);
    elapsed += msg.len();
    let bound = s.queue_bytes + HEADER + msg.len();
    assert_eq!(elapsed, 175);
    assert!(elapsed > bound);
    assert!(elapsed - eligible <= bound);
}

// #3530.6. Retry with the expected serial, while the reciprocal close is queued.
#[test]
fn fresh_serial_cannot_revive_a_peer_closed_channel() {
    let (mut a, mut b) = pair(small());
    let x = connect(&mut a, &mut b);
    let y = connect(&mut a, &mut b);
    a.close(NOW, x).unwrap();
    let mut close = control(&mut a, NOW).unwrap();
    assert_eq!(b.receive(NOW, &close), Ok(Event::Closed(x)));
    a.ready(NOW, y).unwrap();
    let good = data(&mut a, y, b"yes", false);
    let mut late = good.clone();
    late[17..25].copy_from_slice(&x.0.to_be_bytes());
    close[9..17].copy_from_slice(&good[9..17]);
    assert!(b.receive(NOW, &late).is_err());
    assert!(b.receive(NOW, &close).is_err());
    assert_eq!(b.receive(NOW, &good), Ok(Event::Data(y, b"yes")));
    assert_eq!(
        a.receive(NOW, &control(&mut b, NOW).unwrap()),
        Ok(Event::Closed(x))
    );
}

fn sized(a: &mut Mux, b: &mut Mux) -> ChannelId {
    let id = a.open_sized(NOW).unwrap();
    exchange(a, b, Event::Opened(id));
    exchange(b, a, Event::Accepted(id));
    id
}

// New control records are atomic too. A gap, cut or repeat has no effect.
fn exchange(a: &mut Mux, b: &mut Mux, event: Event<'_>) {
    let msg = control(a, NOW).unwrap();
    checked(b, &msg, event);
}

fn checked(b: &mut Mux, msg: &[u8], event: Event<'_>) {
    for cut in 0..msg.len() {
        assert!(b.receive(NOW, &msg[..cut]).is_err());
    }
    let mut gap = msg.to_vec();
    gap[16] += 1;
    assert!(b.receive(NOW, &gap).is_err());
    assert_eq!(b.receive(NOW, msg).unwrap(), event);
    assert!(b.receive(NOW, msg).is_err());
}

fn assembly() -> Settings {
    Settings {
        block_bytes: HEADER + 12,
        control_bytes: HEADER + 12,
        queue_bytes: 2 * (HEADER + 12),
        receive_bytes: 64,
        reply_limit: Size {
            encoded: 4,
            decoded: 8,
        },
        ..small()
    }
}

fn offer(encoded: u32, decoded: u32) -> Offer {
    Offer {
        size: Size { encoded, decoded },
        reply: None,
    }
}

// #3530, review 14137. Abort is its own control at zero credit, even
// behind a partly written block. The sibling retains its own reservation.
#[test]
fn abort_discards_only_the_incomplete_transfer_at_zero_credit() {
    let (mut a, mut b) = pair(assembly());
    let raw = connect(&mut a, &mut b);
    let x = sized(&mut a, &mut b);
    let size = offer(12, 24);
    a.offer(NOW, x, size).unwrap();
    exchange(&mut a, &mut b, Event::Offered(x, size));
    exchange(&mut b, &mut a, Event::Granted(x));
    a.ready(NOW, x).unwrap();
    let prefix = undrained(&mut a, x, 8, 3);
    a.drained(NOW, 1).unwrap();
    idle(&mut a);
    a.abort(NOW, x, REASON).unwrap();
    assert!(a.ready(NOW, x).is_err());
    let mut end = [0; HEADER + ABORT_BYTES];
    assert_eq!(a.poll(NOW, &mut end, |_, _| panic!()), Ok(Some(end.len())));
    assert_eq!(a.queued(), prefix.len() - 1 + end.len());
    assert!(b.receive(NOW, &end).is_err());
    checked(&mut b, &prefix, Event::Data(x, &[3; 8]));
    assert_eq!(b.reserved(), 16 + 36);
    checked(&mut b, &end, Event::Aborted(x, REASON));
    assert_eq!(b.reserved(), 16);
    assert!(b.release(NOW, x).is_err());
    a.drained(NOW, a.queued()).unwrap();
    exchange(&mut b, &mut a, Event::Closed(x));
    a.ready(NOW, raw).unwrap();
    let bytes = data(&mut a, raw, b"alive", false);
    checked(&mut b, &bytes, Event::Data(raw, b"alive"));
    assert_eq!(a.reserved(), 16);
}

// #3530, review 14137. Byte credit and whole-transfer space are independent.
// An outgrown bound suspends encoding. Renew the same prefix at zero credit.
#[test]
fn renew_before_encoding_more_and_return_space_on_release() {
    let (mut a, mut b) = pair(assembly());
    let x = sized(&mut a, &mut b);
    assert!(a.ready(NOW, x).is_err());
    let first = offer(8, 12);
    a.offer(NOW, x, first).unwrap();
    assert!(a.ready(NOW, x).is_err());
    exchange(&mut a, &mut b, Event::Offered(x, first));
    assert_eq!(b.reserved(), 20);
    assert!(a.ready(NOW, x).is_err());
    exchange(&mut b, &mut a, Event::Granted(x));
    a.ready(NOW, x).unwrap();
    let prefix = data(&mut a, x, b"abcdefgh", true);
    checked(&mut b, &prefix, Event::Data(x, b"abcdefgh"));
    assert!(a.ready(NOW, x).is_err());
    assert!(b.release(NOW, x).is_err());
    let huge = offer(10, u32::MAX);
    a.offer(NOW, x, huge).unwrap();
    exchange(&mut a, &mut b, Event::Declined(x));
    exchange(&mut b, &mut a, Event::Refused(x));
    assert_eq!(b.reserved(), 20);
    let larger = offer(10, 54);
    a.offer(NOW, x, larger).unwrap();
    exchange(&mut a, &mut b, Event::Offered(x, larger));
    assert_eq!(b.reserved(), 64);
    exchange(&mut b, &mut a, Event::Granted(x));
    a.ready(NOW, x).unwrap();
    idle(&mut a);
    b.taken(NOW, x, 8).unwrap();
    exchange(&mut b, &mut a, Event::Credit(x));
    let last = data(&mut a, x, b"ij", false);
    let mut too_long = last.clone();
    too_long[28] += 1;
    too_long.push(0);
    assert!(b.receive(NOW, &too_long).is_err());
    checked(&mut b, &last, Event::Last(x, b"ij"));
    assert!(b.release(NOW, x).is_err());
    b.taken(NOW, x, 2).unwrap();
    b.release(NOW, x).unwrap();
    exchange(&mut b, &mut a, Event::Credit(x));
    assert_eq!(b.reserved(), 64);
    exchange(&mut b, &mut a, Event::Released(x));
    assert_eq!(b.reserved(), 0);
    a.offer(NOW, x, first).unwrap();
}

// #3530, review 14137. Account for encoded and decoded reply bytes before
// admitting the request. Neither end may enlarge the promised reply.
#[test]
fn reply_is_reserved_before_request_and_cannot_grow() {
    let mut s = assembly();
    s.receive_bytes = 12;
    let (mut a, mut b) = pair(s);
    let x = sized(&mut a, &mut b);
    let y = sized(&mut a, &mut b);
    let request = Offer {
        reply: Some(s.reply_limit),
        ..offer(2, 4)
    };
    let bad = Offer {
        reply: Some(Size {
            encoded: 3,
            decoded: 9,
        }),
        ..request
    };
    assert!(a.offer(NOW, x, bad).is_err());
    idle(&mut a);
    a.offer(NOW, x, request).unwrap();
    assert_eq!(a.reserved(), 12);
    assert!(a.offer(NOW, y, request).is_err());
    exchange(&mut a, &mut b, Event::Offered(x, request));
    assert_eq!(b.reserved(), 6);
    exchange(&mut b, &mut a, Event::Granted(x));
    a.ready(NOW, x).unwrap();
    let query = data(&mut a, x, b"go", false);
    checked(&mut b, &query, Event::Last(x, b"go"));
    b.taken(NOW, x, 2).unwrap();
    b.release(NOW, x).unwrap();
    exchange(&mut b, &mut a, Event::Credit(x));
    exchange(&mut b, &mut a, Event::Released(x));
    assert_eq!((a.reserved(), b.reserved()), (12, 0));
    assert!(b.offer(NOW, x, offer(5, 8)).is_err());
    b.ready(NOW, x).unwrap();
    let mut out = [0; HEADER + 8];
    assert!(
        b.poll(NOW, &mut out, |id, buf| {
            assert_eq!((id, buf.len()), (x, 4));
            Fill {
                written: 4,
                more: true,
            }
        })
        .is_err()
    );
    let reply = data(&mut b, x, b"done", false);
    checked(&mut a, &reply, Event::Last(x, b"done"));
    a.taken(NOW, x, 4).unwrap();
    a.release(NOW, x).unwrap();
    exchange(&mut a, &mut b, Event::Credit(x));
    exchange(&mut a, &mut b, Event::Released(x));
    assert_eq!(a.reserved(), 0);
    a.offer(NOW, y, request).unwrap();
    a.broken(NOW, &(), |_, _| {});
    assert_eq!(a.reserved(), 0);
}

// #3530.5. The largest size control and its refusal both fit when the
// respective data budgets are already occupied.
#[test]
fn offers_and_refusals_use_the_reserved_budget() {
    let (mut a, mut b) = pair(assembly());
    let raw = connect(&mut a, &mut b);
    let x = sized(&mut a, &mut b);
    a.ready(NOW, raw).unwrap();
    b.ready(NOW, raw).unwrap();
    let left = undrained(&mut a, raw, 8, 1);
    let right = undrained(&mut b, raw, 8, 2);
    let request = Offer {
        reply: Some(assembly().reply_limit),
        ..offer(24, 25)
    };
    a.offer(NOW, x, request).unwrap();
    let msg = control(&mut a, NOW).unwrap();
    checked(&mut b, &left, Event::Data(raw, &[1; 8]));
    checked(&mut b, &msg, Event::Declined(x));
    assert_eq!(b.reserved(), 16);
    let refusal = control(&mut b, NOW).unwrap();
    checked(&mut a, &right, Event::Data(raw, &[2; 8]));
    checked(&mut a, &refusal, Event::Refused(x));
    assert_eq!(a.reserved(), 16);
    assert!(a.ready(NOW, x).is_err());
}

// #3530, review 14137. Crossed requests cannot take each other's promised
// reply space. Retrying one side alone after both refusals makes progress.
#[test]
fn crossed_offers_and_an_unsubmitted_abort_return_reply_space() {
    let s = assembly();
    let (mut a, mut b) = pair(s);
    let x = sized(&mut a, &mut b);
    let req = Offer {
        reply: Some(s.reply_limit),
        ..offer(5, 10)
    };
    a.offer(NOW, x, req).unwrap();
    b.offer(NOW, x, req).unwrap();
    let left = control(&mut a, NOW).unwrap();
    let right = control(&mut b, NOW).unwrap();
    checked(&mut a, &right, Event::Declined(x));
    checked(&mut b, &left, Event::Declined(x));
    assert_eq!((a.reserved(), b.reserved()), (12, 12));
    exchange(&mut a, &mut b, Event::Refused(x));
    exchange(&mut b, &mut a, Event::Refused(x));
    assert_eq!((a.reserved(), b.reserved()), (0, 0));
    a.offer(NOW, x, req).unwrap();
    exchange(&mut a, &mut b, Event::Offered(x, req));
    exchange(&mut b, &mut a, Event::Granted(x));
    a.ready(NOW, x).unwrap();
    a.abort(NOW, x, REASON).unwrap();
    exchange(&mut a, &mut b, Event::Aborted(x, REASON));
    exchange(&mut b, &mut a, Event::Closed(x));
    let y = sized(&mut a, &mut b);
    a.offer(NOW, y, req).unwrap();
    assert_eq!(a.reserved(), 12);
    a.abort(NOW, y, REASON).unwrap();
    assert_eq!(a.reserved(), 0);
    exchange(&mut a, &mut b, Event::Aborted(y, REASON));
    exchange(&mut b, &mut a, Event::Closed(y));
    idle(&mut a);
}

// #3530.2. Checked copies of many blocks fund the next turn before the
// transfer completes. Only releasing the last block frees the whole slot.
#[test]
fn a_mebibyte_crosses_a_64_kib_window() {
    let s = Settings::default();
    let (mut a, mut b) = pair(s);
    let id = sized(&mut a, &mut b);
    let size = offer(1 << 20, 2 << 20);
    a.offer(NOW, id, size).unwrap();
    exchange(&mut a, &mut b, Event::Offered(id, size));
    exchange(&mut b, &mut a, Event::Granted(id));
    a.ready(NOW, id).unwrap();
    let mut remaining = size.size.encoded as usize;
    let mut out = vec![0; s.block_bytes];
    while remaining != 0 {
        let n = a
            .poll(NOW, &mut out, |which, buf| {
                assert_eq!(which, id);
                assert!(buf.len() <= remaining);
                buf.fill(7);
                Fill {
                    written: buf.len(),
                    more: buf.len() < remaining,
                }
            })
            .unwrap()
            .unwrap();
        a.drained(NOW, n).unwrap();
        let bytes = &out[HEADER..n];
        remaining -= bytes.len();
        let expected = if remaining == 0 {
            Event::Last(id, bytes)
        } else {
            Event::Data(id, bytes)
        };
        assert_eq!(b.receive(NOW, &out[..n]), Ok(expected));
        assert_eq!(b.reserved(), 3 << 20);
        b.taken(NOW, id, bytes.len()).unwrap();
        exchange(&mut b, &mut a, Event::Credit(id));
    }
    b.release(NOW, id).unwrap();
    exchange(&mut b, &mut a, Event::Released(id));
    assert_eq!(b.reserved(), 0);
}

// #3546. The outer writer needs the same channel for data and its controls.
// Start at the higher peer so the first channel differs from the serial.
#[test]
fn record_channel_routes_data_controls_and_heartbeat() {
    let (mut a, mut b) = pair(small());
    let id = b.open(NOW).unwrap();
    let open = control(&mut b, NOW).unwrap();
    assert_eq!(record_channel(&open), Ok(id));
    for cut in 0..HEADER {
        assert_eq!(record_channel(&open[..cut]), Err(hgl_net::Error::Short));
    }
    assert_eq!(a.receive(NOW, &open), Ok(Event::Opened(id)));
    let ack = control(&mut a, NOW).unwrap();
    assert_eq!(record_channel(&ack), Ok(id));
    assert_eq!(b.receive(NOW, &ack), Ok(Event::Accepted(id)));
    a.ready(NOW, id).unwrap();
    let msg = data(&mut a, id, b"route", false);
    assert_eq!(record_channel(&msg), Ok(id));
    assert_eq!(b.receive(NOW, &msg), Ok(Event::Data(id, b"route")));
    b.taken(NOW, id, 5).unwrap();
    b.heartbeat(NOW).unwrap();
    b.close(NOW, id).unwrap();
    for (channel, expected) in [
        (id, Event::Credit(id)),
        (ChannelId(0), Event::Heartbeat),
        (id, Event::Closed(id)),
    ] {
        let record = control(&mut b, NOW).unwrap();
        assert_eq!(record_channel(&record), Ok(channel));
        assert_eq!(a.receive(NOW, &record), Ok(expected));
    }
}

// #3530.5–6, #3532. A raw sender can replace an unsent close at zero
// credit. Charge all ten opaque bytes, and require them before ending.
#[test]
fn raw_abort_keeps_the_first_payload_through_partial_writes() {
    let h = HEADER + ABORT_BYTES;
    let s = Settings {
        block_bytes: h,
        control_bytes: h,
        queue_bytes: 2 * h,
        window: 10,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let id = connect(&mut a, &mut b);
    a.ready(NOW, id).unwrap();
    let prefix = undrained(&mut a, id, 10, 7);
    let other = a.open(NOW).unwrap();
    let mut open = [0; HEADER];
    assert_eq!(a.poll(NOW, &mut open, |_, _| panic!()), Ok(Some(HEADER)));
    a.close(NOW, id).unwrap();
    a.abort(NOW, id, REASON).unwrap();
    a.abort(NOW, id, [0; 10]).unwrap();
    let mut out = [0; HEADER + ABORT_BYTES];
    // One byte short in the writer, then one byte short in the output slice.
    a.drained(NOW, HEADER - 1).unwrap();
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(None));
    a.drained(NOW, 1).unwrap();
    assert_eq!(
        a.poll(NOW, &mut out[..h - 1], |_, _| panic!()),
        Err(hgl_net::Error::Short)
    );
    assert_eq!(a.queued(), h);
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(h)));
    assert_eq!(a.queued(), s.queue_bytes);
    assert_eq!(record_channel(&out), Ok(id));
    a.drained(NOW, 1).unwrap();
    assert_eq!(a.queued(), 2 * h - 1);
    assert!(b.receive(NOW, &out).is_err());
    checked(&mut b, &prefix, Event::Data(id, &[7; 10]));
    checked(&mut b, &open, Event::Opened(other));
    let mut invalid = out;
    invalid[HEADER - 1] = 9;
    assert!(b.receive(NOW, &invalid[..h - 1]).is_err());
    invalid[HEADER - 1] = 11;
    assert!(b.receive(NOW, &invalid).is_err());
    checked(&mut b, &out, Event::Aborted(id, REASON));
    a.drained(NOW, 2 * h - 1).unwrap();
    exchange(&mut b, &mut a, Event::Accepted(other));
    exchange(&mut b, &mut a, Event::Closed(id));
    idle(&mut a);
}

// #3530.5. Check the abort budget before withdrawing the channel.
#[test]
fn insufficient_abort_space_leaves_raw_work_ready() {
    for s in [
        small(),
        Settings {
            control_bytes: HEADER + ABORT_BYTES - 1,
            ..assembly()
        },
    ] {
        let (mut a, mut b) = pair(s);
        let x = connect(&mut a, &mut b);
        a.ready(NOW, x).unwrap();
        assert!(a.abort(NOW, x, REASON).is_err());
        assert_eq!(
            b.receive(NOW, &data(&mut a, x, b"still", false)),
            Ok(Event::Data(x, b"still"))
        );
    }
}

// #3530, hgl_std#134. LAST transfers ownership. Both close orders must
// keep a complete assembly charged until the application releases it.
#[test]
fn final_delivery_survives_both_close_orders_and_abort() {
    for local_first in [false, true] {
        for abort in [false, true] {
            let (mut a, mut b) = pair(assembly());
            let x = sized(&mut a, &mut b);
            let y = sized(&mut a, &mut b);
            let full = offer(8, 56);
            a.offer(NOW, x, full).unwrap();
            exchange(&mut a, &mut b, Event::Offered(x, full));
            exchange(&mut b, &mut a, Event::Granted(x));
            a.ready(NOW, x).unwrap();
            let msg = data(&mut a, x, b"complete", false);
            checked(&mut b, &msg, Event::Last(x, b"complete"));
            b.taken(NOW, x, 8).unwrap();
            exchange(&mut b, &mut a, Event::Credit(x));
            if local_first {
                b.close(NOW, x).unwrap();
            }
            let end = if abort {
                a.abort(NOW, x, REASON).unwrap();
                Event::Aborted(x, REASON)
            } else {
                a.close(NOW, x).unwrap();
                Event::Closed(x)
            };
            if local_first {
                exchange(&mut b, &mut a, Event::Closed(x));
            }
            exchange(&mut a, &mut b, end);
            assert_eq!(b.reserved(), 64);
            if !local_first {
                exchange(&mut b, &mut a, Event::Closed(x));
            }
            assert_eq!(b.reserved(), 64);
            a.offer(NOW, y, full).unwrap();
            exchange(&mut a, &mut b, Event::Declined(y));
            exchange(&mut b, &mut a, Event::Refused(y));
            b.release(NOW, x).unwrap();
            assert!(b.release(NOW, x).is_err());
            assert_eq!(b.reserved(), 0);
            idle(&mut b);
            a.offer(NOW, y, full).unwrap();
            exchange(&mut a, &mut b, Event::Offered(y, full));
        }
    }
}

// #3530, hgl_std#134. Before the first byte either bound can shrink to
// make room for growth of the other, even when no spare byte exists.
#[test]
fn redistribute_an_unused_grant_before_the_first_byte() {
    let (mut a, mut b) = pair(assembly());
    let id = sized(&mut a, &mut b);
    for size in [offer(8, 56), offer(9, 55), offer(7, 57)] {
        a.offer(NOW, id, size).unwrap();
        exchange(&mut a, &mut b, Event::Offered(id, size));
        assert_eq!(b.reserved(), 64);
        exchange(&mut b, &mut a, Event::Granted(id));
        a.ready(NOW, id).unwrap();
    }
    checked(&mut b, &data(&mut a, id, b"x", true), Event::Data(id, b"x"));
    assert!(a.offer(NOW, id, offer(8, 56)).is_err());
}

// #3530.5, #3546.5. A free control slot cannot make a heartbeat due
// behind an older write. Other controls still use that space.
#[test]
fn heartbeat_waits_for_the_head_even_with_control_space() {
    let (mut a, mut b) = pair(Settings {
        queue_bytes: 66,
        control_bytes: HEADER,
        ..small()
    });
    let id = connect(&mut a, &mut b);
    a.ready(NOW, id).unwrap();
    let msg = undrained(&mut a, id, 8, 9);
    a.heartbeat(NOW).unwrap();
    idle(&mut a);
    let y = a.open(NOW).unwrap();
    let mut out = [0; HEADER];
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
    a.drained(NOW, 1).unwrap();
    a.cancel_heartbeat(NOW);
    a.drained(NOW, a.queued()).unwrap();
    idle(&mut a);
    checked(&mut b, &msg, Event::Data(id, &[9; 8]));
    checked(&mut b, &out, Event::Opened(y));
}

// #3530.5. Closing never makes a raw channel eligible for sized controls.
#[test]
fn raw_close_cannot_consume_the_serial_of_an_offer() {
    let (mut a, mut b) = pair(small());
    let raw = connect(&mut a, &mut b);
    let sibling = connect(&mut a, &mut b);
    b.close(NOW, raw).unwrap();
    a.ready(NOW, sibling).unwrap();
    let valid = data(&mut a, sibling, b"ok", false);
    let mut wrong = valid[..HEADER].to_vec();
    wrong[0] = 10;
    wrong[17..25].copy_from_slice(&raw.0.to_be_bytes());
    wrong.extend_from_slice(&[0; 12]);
    assert!(b.receive(NOW, &wrong).is_err());
    checked(&mut b, &valid, Event::Data(sibling, b"ok"));
}

fn receipt_record(m: &mut Mux) -> Vec<u8> {
    let mut out = [0; HEADER + 12];
    let n = m
        .poll(NOW, &mut out, |_, _| panic!("expected control"))
        .unwrap()
        .unwrap();
    out[..n].to_vec()
}

fn receive_progress(m: &mut Mux, msg: &[u8]) {
    for cut in 0..msg.len() {
        assert!(m.receive_with_receipts(NOW, &msg[..cut]).is_err());
    }
    let mut wrong = msg.to_vec();
    *wrong.last_mut().unwrap() ^= 1;
    assert!(m.receive_with_receipts(NOW, &wrong).is_err());
    assert_eq!(m.receive_with_receipts(NOW, msg), Ok(None));
    assert!(m.receive_with_receipts(NOW, msg).is_err());
}

fn round_trip(a: &mut Mux, b: &mut Mux) {
    for m in [&mut *a, &mut *b] {
        m.request_progress(NOW).unwrap();
        m.request_progress(NOW).unwrap();
        assert!(m.poll(NOW, &mut [0; HEADER], |_, _| panic!()).is_err());
    }
    // Both queries must be committed before either answer.
    for _ in 0..2 {
        let left = receipt_record(a);
        let right = receipt_record(b);
        receive_progress(a, &right);
        receive_progress(b, &left);
    }
}

// #3530, hgl_std#134 review 14225. No local drain or byte credit return.
// Six ordinary entries, a query and an answer in each direction. Try
// both tight slots and the proposed eight 512-byte slots with envelopes.
#[test]
fn cumulative_receipts_unblock_six_offers_each_way() {
    assert!(
        Mux::new(
            Settings {
                receipt_slots: 8,
                ..assembly()
            },
            SessionId(9),
            ProcessId(1),
            ProcessId(2)
        )
        .is_err()
    );
    for (envelope, control) in [(0, 8 * (HEADER + 12)), (38, 4096)] {
        let block = HEADER + 12 + envelope;
        let s = Settings {
            control_bytes: control,
            block_bytes: block,
            queue_bytes: block + control,
            receipt_slots: 8,
            envelope_bytes: envelope,
            ..assembly()
        };
        let (mut a, mut b) = pair(s);
        let raw = a.open(NOW).unwrap();
        let ids: Vec<_> = (0..7).map(|_| a.open_sized(NOW).unwrap()).collect();
        for (i, id) in std::iter::once(&raw).chain(&ids).enumerate() {
            if i == 6 {
                round_trip(&mut a, &mut b);
            }
            assert_eq!(
                b.receive_with_receipts(NOW, &receipt_record(&mut a)),
                Ok(Some(Event::Opened(*id)))
            );
            assert_eq!(
                a.receive_with_receipts(NOW, &receipt_record(&mut b)),
                Ok(Some(Event::Accepted(*id)))
            );
        }
        round_trip(&mut a, &mut b);
        for m in [&mut a, &mut b] {
            assert!(m.drained(NOW, 1).is_err());
            m.ready(NOW, raw).unwrap();
        }
        let left = undrained(&mut a, raw, 8, 1);
        let right = undrained(&mut b, raw, 8, 2);
        checked(&mut a, &right, Event::Data(raw, &[2; 8]));
        checked(&mut b, &left, Event::Data(raw, &[1; 8]));
        let mut pending = vec![];
        for &id in &ids {
            for m in [&mut a, &mut b] {
                m.offer(NOW, id, offer(8, 8)).unwrap();
            }
            if pending.len() < 6 {
                pending.push((receipt_record(&mut a), receipt_record(&mut b)));
            }
        }
        for (&id, (left, right)) in ids.iter().zip(pending) {
            checked(&mut a, &right, Event::Declined(id));
            checked(&mut b, &left, Event::Declined(id));
        }
        let answer = HEADER + 8 + envelope;
        for m in [&mut a, &mut b] {
            idle(m);
            assert_eq!(m.queued(), answer + HEADER + 8 + envelope + 6 * block);
        }
        round_trip(&mut a, &mut b);
        for m in [&mut a, &mut b] {
            assert_eq!(m.queued(), answer);
            assert_eq!(record_channel(&receipt_record(m)), Ok(ids[6]));
        }
    }
}

// #3530.3, hgl_std#134 review 14225. Model delayed slot turnover
// independently of plentiful byte credit. All 20 are due at the burst
// start and the single slot is already held. Reuse only on receipt.
#[test]
fn delayed_urgent_slot_reuse_is_a_separate_admission_limit() {
    let ms = Duration::from_millis;
    let mut budget = UrgentSlots::default();
    assert_eq!(
        budget
            .admit(&mut pair(Settings::default()).0, 20, ms(500), 32)
            .unwrap(),
        ms(441)
    );
    budget.drain = Duration::from_micros(50);
    budget.extra = Duration::from_micros(950);
    let (mut a, mut b) = pair(Settings::default());
    assert!(budget.admit(&mut a, 20, ms(4), 32).is_err());
    assert!(
        UrgentSlots { count: 0, ..budget }
            .admit(&mut a, 1, ms(20), 32)
            .is_err()
    );
    assert!(
        UrgentSlots {
            extra: Duration::MAX,
            ..budget
        }
        .admit(&mut a, 1, ms(20), 32)
        .is_err()
    );
    let period = ms(20);
    let bound = budget.admit(&mut a, 20, period, 32).unwrap();
    let ids: Vec<_> = (0..20).map(|_| connect(&mut a, &mut b)).collect();
    let mut free = NOW.after(ms(1));
    let mut longest = Duration::ZERO;
    for batch in 0..10 {
        let due = NOW.after(period * batch);
        for &id in &ids {
            a.ready_urgent(free, id).unwrap();
            let mut out = [0; 16384];
            let n = a
                .poll(free, &mut out, |chosen, buf| {
                    assert_eq!(chosen, id);
                    buf[..32].fill(batch as u8);
                    Fill {
                        written: 32,
                        more: false,
                    }
                })
                .unwrap()
                .unwrap();
            let last = free.after(budget.drain);
            assert_eq!(
                b.receive(last, &out[..n]),
                Ok(Event::Data(id, &[batch as u8; 32]))
            );
            longest = longest.max(last.since(due));
            assert!(last.since(due) <= bound);
            free = last.after(budget.extra);
            a.drained(free, n).unwrap();
            b.taken(free, id, 32).unwrap();
            assert_eq!(
                a.receive(free, &control(&mut b, free).unwrap()),
                Ok(Event::Credit(id))
            );
        }
    }
    assert_eq!(longest, bound);
}

// #3530.5. Repeated peer queries share the burst limit when data fits.
// The second answer still leaves after the intervening data block.
#[test]
fn progress_uses_control_turns_while_data_fits() {
    let (mut a, mut b) = pair(Settings {
        receipt_slots: 8,
        control_burst: 1,
        ..small()
    });
    let id = a.open(NOW).unwrap();
    checked(&mut b, &receipt_record(&mut a), Event::Opened(id));
    checked(&mut a, &receipt_record(&mut b), Event::Accepted(id));
    a.ready(NOW, id).unwrap();
    b.request_progress(NOW).unwrap();
    receive_progress(&mut a, &receipt_record(&mut b));
    receive_progress(&mut b, &receipt_record(&mut a));
    b.request_progress(NOW).unwrap();
    receive_progress(&mut a, &receipt_record(&mut b));
    let msg = undrained(&mut a, id, 8, 9);
    checked(&mut b, &msg, Event::Data(id, &[9; 8]));
    receive_progress(&mut b, &receipt_record(&mut a));
}

// #3530.5, #3546.5, review 14293. Receipt of the answer at the other
// end does not retire its charge here. It has nevertheless left the writer.
#[test]
fn idle_intervals_after_one_way_and_crossed_receipts() {
    let s = Settings {
        receipt_slots: 8,
        ..small()
    };
    for crossed in [false, true] {
        let (mut a, mut b) = pair(s);
        if crossed {
            round_trip(&mut a, &mut b);
        } else {
            a.request_progress(NOW).unwrap();
            receive_progress(&mut b, &receipt_record(&mut a));
            receive_progress(&mut a, &receipt_record(&mut b));
        }
        let answer = HEADER + 8;
        assert_eq!(b.queued(), answer);
        b.writer_idle(NOW).unwrap();
        for interval in 1..=4 {
            let due = Time(Duration::from_secs(2 * interval));
            b.heartbeat(due).unwrap();
            let mut beat = [0; HEADER];
            assert_eq!(b.poll(due, &mut beat, |_, _| panic!()), Ok(Some(HEADER)));
            assert_eq!(
                a.receive_with_receipts(due, &beat),
                Ok(Some(Event::Heartbeat))
            );
            assert_eq!(b.queued(), answer + interval as usize * HEADER);
            b.writer_idle(due).unwrap();
        }
    }
}

// #3530.5, #3546.5. One ordinary slot, an outstanding answer and resumed
// writes. A progress query supplies traffic when the beat slot is full.
#[test]
fn receipt_writer_progress_cancels_a_pending_beat() {
    let s = Settings {
        receipt_slots: 3,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    a.request_progress(NOW).unwrap();
    receive_progress(&mut b, &receipt_record(&mut a));
    let answer = receipt_record(&mut b);
    let due = Time(Duration::from_secs(2));
    b.heartbeat(due).unwrap();
    idle(&mut b);
    b.cancel_heartbeat(due);
    b.writer_idle(due).unwrap();
    idle(&mut b);
    receive_progress(&mut a, &answer);
    assert_eq!(b.queued(), answer.len());
    for interval in 2..=7 {
        let now = Time(Duration::from_secs(2 * interval));
        b.heartbeat(now).unwrap();
        let mut out = [0; HEADER + 8];
        let n = b.poll(now, &mut out, |_, _| panic!()).unwrap().unwrap();
        b.cancel_heartbeat(now);
        b.writer_idle(now).unwrap();
        if interval % 2 == 0 {
            assert_eq!(
                a.receive_with_receipts(now, &out[..n]),
                Ok(Some(Event::Heartbeat))
            );
        } else {
            assert_eq!(a.receive_with_receipts(now, &out[..n]), Ok(None));
            let n = a.poll(now, &mut out, |_, _| panic!()).unwrap().unwrap();
            a.writer_idle(now).unwrap();
            assert_eq!(b.receive_with_receipts(now, &out[..n]), Ok(None));
            assert_eq!(b.queued(), 0);
        }
        idle(&mut b);
    }
}

// #3530.3, review 14293. Eleven bulk channels compete for turns. The
// urgent message is due behind the committed bulk prefix. In the second
// run a previous full urgent block holds the slot for another drain and J.
#[test]
fn urgent_due_to_last_byte_with_eleven_bulk_turns() {
    let s = Settings {
        queue_bytes: 84 * 1024,
        ..Settings::default()
    };
    let ms = Duration::from_millis;
    for delayed in [false, true] {
        let (mut a, mut b) = pair(s);
        let bulk: Vec<_> = (0..11).map(|_| connect(&mut a, &mut b)).collect();
        let urgent = connect(&mut a, &mut b);
        let slots = UrgentSlots {
            extra: if delayed { ms(2) } else { Duration::ZERO },
            ..UrgentSlots::default()
        };
        let payload = s.block_bytes - HEADER;
        assert!(slots.admit(&mut a, 1, ms(20), payload).is_err());
        let bound = slots.admit(&mut a, 1, ms(100), payload).unwrap();
        let due = NOW;
        for id in bulk {
            a.ready(due, id).unwrap();
        }
        let mut flight = VecDeque::new();
        let mut out = vec![0; s.block_bytes];
        let mut registered = false;
        let mut last = None;
        let mut bytes = 0u64;
        let mut delay = Duration::ZERO;
        // The ordered carrier writes 4096 bytes/ms. Round up to the next ns.
        let elapsed = |n: u64| Duration::from_nanos((n * 1_000_000).div_ceil(4096));
        loop {
            let now = due.after(elapsed(bytes) + delay);
            while let Some(n) = a
                .poll(now, &mut out, |id, buf| {
                    let written = if id == urgent { 1 } else { buf.len() };
                    buf[..written].fill(8);
                    Fill {
                        written,
                        more: false,
                    }
                })
                .unwrap()
            {
                flight.push_back(out[..n].to_vec());
                assert!(a.queued() <= s.queue_bytes);
            }
            if !registered {
                assert_eq!(flight.len(), 4);
                if delayed {
                    a.ready_urgent(due, urgent).unwrap();
                    flight.push_back(full_turn(&mut a, urgent, payload, 1, false));
                }
                a.ready_urgent(due, urgent).unwrap();
                registered = true;
                continue;
            }
            let Some(record) = flight.pop_front() else {
                break;
            };
            bytes += record.len() as u64;
            let end = due.after(elapsed(bytes) + delay);
            let Event::Data(id, data) = b.receive(end, &record).unwrap() else {
                panic!()
            };
            if id == urgent && data.len() == payload {
                // Keep the last byte charged until the late completion.
                a.drained(end, record.len() - 1).unwrap();
                idle(&mut a);
                delay = slots.extra;
                a.drained(end.after(delay), 1).unwrap();
            } else {
                a.drained(end, record.len()).unwrap();
                if id == urgent {
                    assert_eq!(data, &[8]);
                    last = Some(end.since(due));
                }
            }
        }
        let full = 11 + usize::from(delayed);
        assert_eq!(bytes as usize, full * s.block_bytes + HEADER + 1);
        let last = last.unwrap();
        assert_eq!(
            last,
            elapsed(HEADER as u64 + 1) + ms(if delayed { 38 } else { 16 })
        );
        assert!(last <= bound, "{last:?} > {bound:?}");
        eprintln!("delayed={delayed} last={last:?} bound={bound:?}");
    }
}

// #3530.3, #3530.5. Writer availability permits a heartbeat but cannot
// return an urgent slot. Only the cumulative receipt retires its last byte.
#[test]
fn urgent_slot_and_progress_share_a_tight_queue() {
    let envelope = 9;
    let block = HEADER + 12 + envelope;
    let control = 3 * block;
    let s = Settings {
        receipt_slots: 3,
        envelope_bytes: envelope,
        block_bytes: block,
        control_bytes: control,
        queue_bytes: control + block + HEADER + envelope + 8,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let budget = UrgentSlots::default();
    let period = Duration::from_millis(100);
    assert!(
        UrgentSlots { count: 2, ..budget }
            .admit(&mut a, 2, period, 8)
            .is_err()
    );
    budget.admit(&mut a, 2, period, 8).unwrap();
    let mut open = || {
        let id = a.open(NOW).unwrap();
        checked(&mut b, &receipt_record(&mut a), Event::Opened(id));
        checked(&mut a, &receipt_record(&mut b), Event::Accepted(id));
        round_trip(&mut a, &mut b);
        id
    };
    let x = open();
    let y = open();
    a.ready_urgent(NOW, x).unwrap();
    a.ready_urgent(NOW, y).unwrap();
    let mut out = [0; HEADER + 8];
    for id in [x, y] {
        let n = a
            .poll(NOW, &mut out, |chosen, buf| {
                assert_eq!(chosen, id);
                assert_eq!(buf.len(), 8);
                buf[0] = 42;
                Fill {
                    written: 1,
                    more: false,
                }
            })
            .unwrap()
            .unwrap();
        checked(&mut b, &out[..n], Event::Data(id, &[42]));
        a.writer_idle(NOW).unwrap();
        idle(&mut a);
        round_trip(&mut a, &mut b);
        assert!(a.queued() <= s.queue_bytes);
    }
}
