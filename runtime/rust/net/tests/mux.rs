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
