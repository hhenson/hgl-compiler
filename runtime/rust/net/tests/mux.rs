//! #3530. Constant-rate, ordered carrier with virtual time.
use hgl_net::mux::{Event, Fill, HEADER, Mux, Settings};
use hgl_net::{ChannelId, ProcessId, SessionId, Time};
use std::collections::VecDeque;
use std::time::Duration;

const NOW: Time = Time(Duration::ZERO);

fn pair(s: Settings) -> (Mux, Mux) {
    let make = |a, b| Mux::new(s, SessionId(9), ProcessId(a), ProcessId(b)).unwrap();
    (make(1, 2), make(2, 1))
}

fn control(m: &mut Mux, now: Time) -> Option<Vec<u8>> {
    let mut out = [0; HEADER];
    let n = m
        .poll(now, &mut out, |_, _| panic!("unexpected data"))
        .unwrap()?;
    m.drained(now, n).unwrap();
    Some(out[..n].to_vec())
}

fn connect(a: &mut Mux, b: &mut Mux) -> ChannelId {
    let id = a.open(NOW).unwrap();
    let open = control(a, NOW).unwrap();
    assert_eq!(b.receive(NOW, &open), Ok(Event::Opened(id)));
    id
}

// #3530.3–4. One byte per 16 ns. Start arrivals inside partial writes.
fn load(large: usize) {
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
                a.ready(now, id).unwrap();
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
        "{large} bulk, {batches} batches, max {:?}, bound {:?}",
        time(longest),
        time(bound)
    );
}

#[test]
fn twenty_periodic_senders_and_one_image() {
    load(1);
}

#[test]
fn two_images_share_the_remainder_equally() {
    load(2);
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
    let mut out = [0; HEADER + 8];
    assert_eq!(
        a.poll(NOW, &mut out, |id, buf| {
            assert_eq!((id, buf.len()), (x, 3));
            buf.fill(42);
            Fill {
                written: 3,
                more: true,
            }
        }),
        Ok(Some(HEADER + 3))
    );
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
        control_bytes: 4 * HEADER,
        queue_bytes: 5 * HEADER + 8,
        ..small()
    };
    let (mut a, mut b) = pair(s);
    let x = connect(&mut a, &mut b);
    let y = connect(&mut a, &mut b);
    b.ready(NOW, y).unwrap();
    a.receive(NOW, &data(&mut b, y, b"ok", false)).unwrap();
    a.ready(NOW, x).unwrap();
    a.ready(NOW, y).unwrap();
    let mut first = [0; HEADER + 8];
    assert_eq!(
        a.poll(NOW, &mut first, |id, buf| {
            assert_eq!(id, x);
            buf.fill(1);
            Fill {
                written: buf.len(),
                more: true,
            }
        }),
        Ok(Some(first.len()))
    );
    idle(&mut a);
    a.drained(NOW, 1).unwrap();
    a.heartbeat(NOW).unwrap();
    a.heartbeat(NOW).unwrap();
    a.taken(NOW, y, 2).unwrap();
    let z = a.open(NOW).unwrap();
    a.close(NOW, x).unwrap();
    a.close(NOW, x).unwrap();
    let mut records = [[0; HEADER]; 4];
    for record in &mut records {
        assert_eq!(a.poll(NOW, record, |_, _| panic!()), Ok(Some(HEADER)));
    }
    assert_eq!(a.queued(), s.queue_bytes - 1);
    idle(&mut a);
    assert_eq!(b.receive(NOW, &first), Ok(Event::Data(x, &[1; 8])));
    for (record, event) in records.iter().zip([
        Event::Heartbeat,
        Event::Credit(y),
        Event::Opened(z),
        Event::Closed(x),
    ]) {
        assert_eq!(b.receive(NOW, record), Ok(event));
    }
    a.drained(NOW, a.queued()).unwrap();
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
    a.open(NOW).unwrap();
    let second = control(&mut a, NOW).unwrap();
    assert_eq!(
        b.receive(NOW, &second),
        Err(hgl_net::Error::TooLong { asked: 2, limit: 1 })
    );
    let mut reused = second;
    reused[17..25].copy_from_slice(&x.0.to_be_bytes());
    assert!(matches!(
        b.receive(NOW, &reused),
        Err(hgl_net::Error::Malformed(_))
    ));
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
    assert_eq!(a.queued(), h);
    a.ready(NOW, id).unwrap();
    a.drained(NOW, h - 1).unwrap();
    idle(&mut a);
    a.drained(NOW, 1).unwrap();
    assert_eq!(
        a.poll(NOW, &mut out, |_, buf| {
            assert_eq!(buf.len(), 4);
            buf.fill(3);
            Fill {
                written: 4,
                more: true,
            }
        }),
        Ok(Some(HEADER + 4))
    );
    assert_eq!(b.receive(NOW, &out), Ok(Event::Data(id, &[3; 4])));
    a.heartbeat(NOW).unwrap();
    assert_eq!(a.poll(NOW, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
    assert_eq!(a.queued(), s.queue_bytes);
    a.heartbeat(NOW).unwrap();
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
