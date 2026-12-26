//! Virtual-time image protocol examples and adversarial histories (#3533).
use hgl_net::image::{Event, Publisher, Reader, Settings};
use hgl_net::{Error, Time};
use std::time::Duration;

const NOW: Time = Time(Duration::ZERO);

fn pair(settings: Settings) -> (Publisher, Reader) {
    let mut source = Publisher::new(settings);
    let mut reader = Reader::new(settings);
    source.subscribe(NOW, 1).unwrap();
    reader.connect(NOW, 1).unwrap();
    (source, reader)
}

fn step(source: &mut Publisher, reader: &mut Reader) -> Event {
    let bytes = source.poll(1).unwrap().unwrap();
    reader.receive(NOW, &bytes).unwrap().unwrap()
}

fn drain(mut poll: impl FnMut() -> Option<Vec<u8>>, reader: &mut Reader) -> Vec<Event> {
    let mut events = Vec::new();
    while let Some(bytes) = poll() {
        events.push(reader.receive(NOW, &bytes).unwrap().unwrap());
    }
    events
}

fn set(source: &mut Publisher, key: u8, value: u8) {
    source.change(NOW, &[key], Some(&[value])).unwrap();
}

fn remove(source: &mut Publisher, key: u8) {
    source.change(NOW, &[key], None).unwrap();
}

fn check(reader: &Reader, expected: &[(u8, u8)]) {
    let book = reader.complete().unwrap();
    assert_eq!(book.len(), expected.len());
    for &(k, v) in expected {
        assert_eq!(&*book[&[k][..]], &[v]);
    }
}

// #3533.1
#[test]
fn stalled_reader_gets_only_the_net_changes() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut reader);
    set(&mut source, 1, 11);
    set(&mut source, 1, 12);
    set(&mut source, 3, 30);
    remove(&mut source, 3);
    remove(&mut source, 2);
    set(&mut source, 2, 21);
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [Event::Put, Event::Put]
    );
    check(&reader, &[(1, 12), (2, 21)]);
}

// #3533.2
#[test]
fn paused_walk_reads_ahead_and_repairs_behind_before_end() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 3, 30);
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), Event::Put);
    set(&mut source, 1, 11);
    set(&mut source, 0, 9);
    set(&mut source, 3, 31);
    assert_eq!(step(&mut source, &mut reader), Event::Put);
    let partial = reader.partial().unwrap();
    assert_eq!(&*partial[&[1][..]], &[10]);
    assert_eq!(&*partial[&[3][..]], &[31]);
    assert!(reader.initialising());
    assert!(reader.complete().is_none());
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [Event::Put, Event::Put, Event::End]
    );
    check(&reader, &[(0, 9), (1, 11), (3, 31)]);
}

// #3533.3–4
#[test]
fn relay_holds_stale_and_reloads_by_difference() {
    let (mut source, mut relay) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut relay);
    let mut clients = [
        Reader::new(Settings::default()),
        Reader::new(Settings::default()),
    ];
    for (id, client) in [2, 3].into_iter().zip(&mut clients) {
        relay.subscribe(NOW, id).unwrap();
        client.connect(NOW, id).unwrap();
        drain(|| relay.poll(id).unwrap(), client);
    }
    relay.lost(NOW);
    for (id, client) in [2, 3].into_iter().zip(&mut clients) {
        assert_eq!(
            drain(|| relay.poll(id).unwrap(), client),
            [Event::Status(true)]
        );
        assert!(client.connected() && client.stale());
        check(client, &[(1, 10), (2, 20)]);
    }
    relay.connect(NOW, 4).unwrap();
    source.subscribe(NOW, 4).unwrap();
    remove(&mut source, 2);
    set(&mut source, 3, 30);
    drain(|| source.poll(4).unwrap(), &mut relay);
    for (id, client) in [2, 3].into_iter().zip(&mut clients) {
        let begin = relay.poll(id).unwrap().unwrap();
        assert_eq!(client.receive(NOW, &begin), Ok(Some(Event::Begin)));
        assert!(!client.stale() && client.initialising());
        check(client, &[(1, 10), (2, 20)]);
        assert_eq!(
            drain(|| relay.poll(id).unwrap(), client),
            [Event::Remove, Event::Put, Event::End]
        );
        check(client, &[(1, 10), (3, 30)]);
    }
}

// #3533.5
#[test]
fn resets_start_clean_then_report_the_limit() {
    let (mut source, mut reader) = pair(Settings {
        resets: 2,
        ..Settings::default()
    });
    set(&mut source, 1, 10);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    assert_eq!(reader.partial().unwrap().len(), 1);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert!(reader.partial().unwrap().is_empty());
    source.reload(NOW);
    let reset = source.poll(1).unwrap().unwrap();
    assert_eq!(
        reader.receive(NOW, &reset),
        Err(Error::Unexpected("too many image resets"))
    );
    assert!(!reader.connected() && reader.initialising() && reader.stale());
}

// #3533.3 and hgl_std#127. Freshness is independent of connectivity and End.
#[test]
fn freshness_and_the_complete_book_change_at_different_markers() {
    let mut reader = Reader::new(Settings::default());
    assert!(!reader.connected() && !reader.stale() && reader.initialising());
    reader.connect(NOW, 1).unwrap();
    let mut source = Publisher::new(Settings::default());
    source.subscribe(NOW, 1).unwrap();
    set(&mut source, 1, 1);
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    source.set_stale(NOW, true);
    assert_eq!(step(&mut source, &mut reader), Event::Status(true));
    assert!(reader.connected() && reader.stale() && reader.initialising());
    drain(|| source.poll(1).unwrap(), &mut reader);
    assert!(!reader.initialising() && reader.stale());
    check(&reader, &[(1, 1)]);
    source.set_stale(NOW, false);
    remove(&mut source, 1);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert!(!reader.stale() && reader.initialising());
    check(&reader, &[(1, 1)]);
    assert_eq!(step(&mut source, &mut reader), Event::End);
    check(&reader, &[]);
    reader.lost(NOW);
    assert!(!reader.connected() && reader.stale() && !reader.initialising());
    assert!(reader.connect(NOW, 1).is_err());
    reader.connect(NOW, 2).unwrap();
    source.subscribe(NOW, 2).unwrap();
    let status = source.poll(2).unwrap().unwrap();
    assert_eq!(reader.receive(NOW, &status), Ok(Some(Event::Status(false))));
    assert!(reader.stale());
    drain(|| source.poll(2).unwrap(), &mut reader);
    assert!(!reader.stale());
}

// #3533.4–5. Interrupt the relay while it is correcting a previous image.
#[test]
fn interrupted_relay_difference_restarts_from_the_held_book() {
    let (mut source, mut relay) = pair(Settings::default());
    let mut client = Reader::new(Settings::default());
    relay.subscribe(NOW, 2).unwrap();
    client.connect(NOW, 2).unwrap();
    set(&mut source, 1, 1);
    set(&mut source, 2, 2);
    drain(|| source.poll(1).unwrap(), &mut relay);
    drain(|| relay.poll(2).unwrap(), &mut client);

    source.reload(NOW);
    remove(&mut source, 1);
    drain(|| source.poll(1).unwrap(), &mut relay);
    for expected in [Event::Status(true), Event::Begin, Event::Remove] {
        let record = relay.poll(2).unwrap().unwrap();
        assert_eq!(client.receive(NOW, &record), Ok(Some(expected)));
    }
    check(&client, &[(1, 1), (2, 2)]);
    source.reload(NOW);
    set(&mut source, 1, 1);
    set(&mut source, 3, 3);
    drain(|| source.poll(1).unwrap(), &mut relay);
    assert_eq!(
        drain(|| relay.poll(2).unwrap(), &mut client),
        [Event::Status(true), Event::Begin, Event::Put, Event::End]
    );
    check(&client, &[(1, 1), (2, 2), (3, 3)]);
}

fn at(seconds: u64) -> Time {
    Time(Duration::from_secs(seconds))
}

// #3533.5, hgl_std#134. Neither resets nor replay buy more time.
#[test]
fn only_new_pieces_refresh_idle_and_nothing_moves_the_total_deadline() {
    let (mut source, mut reader) = pair(Settings {
        load: Duration::from_secs(7),
        ..Settings::default()
    });
    set(&mut source, 1, 1);
    step(&mut source, &mut reader);
    let begin = source.poll(1).unwrap().unwrap();
    reader.receive(NOW, &begin).unwrap();
    assert_eq!(reader.receive(at(2), &begin), Ok(None));
    source.reload(at(3));
    reader
        .receive(at(3), &source.poll(1).unwrap().unwrap())
        .unwrap();
    assert_eq!(reader.deadline(), Some(at(5)));
    reader
        .receive(at(4), &source.poll(1).unwrap().unwrap())
        .unwrap();
    assert_eq!(reader.deadline(), Some(at(7)));
    let end = source.poll(1).unwrap().unwrap();
    assert_eq!(
        reader.receive(at(7), &end),
        Err(Error::Unexpected("image timeout"))
    );
    assert!(reader.stale() && reader.initialising() && !reader.connected());
    assert!(reader.deadline().is_none() && reader.partial().is_none());
    reader.connect(at(8), 2).unwrap();
    source.subscribe(at(8), 2).unwrap();
    for _ in 0..2 {
        reader
            .receive(at(8), &source.poll(2).unwrap().unwrap())
            .unwrap();
    }
    assert_eq!(reader.deadline(), Some(at(13)));
    assert!(reader.tick(at(13)).is_err());
}

// #3533.1–3. Use the smallest full book, with a replacement during the walk.
#[test]
fn limits_apply_before_allocation_and_removals_make_space() {
    let settings = Settings {
        readers: 1,
        keys: 1,
        entry_bytes: 2,
        ..Settings::default()
    };
    let (mut source, mut reader) = pair(settings);
    assert!(source.subscribe(NOW, 2).is_err());
    assert!(source.change(NOW, b"k", Some(b"xx")).is_err());
    set(&mut source, 1, 1);
    assert!(source.change(NOW, b"k", Some(b"x")).is_err());
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    remove(&mut source, 1);
    set(&mut source, 2, 2);
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [Event::Remove, Event::Put, Event::End]
    );
    check(&reader, &[(2, 2)]);
    source.unsubscribe(NOW, 1);
    source.subscribe(NOW, 2).unwrap();
    assert!(source.poll(1).is_err());

    let (mut source, mut reader) = pair(settings);
    set(&mut source, 1, 1);
    step(&mut source, &mut reader);
    step(&mut source, &mut reader);
    let mut put = source.poll(1).unwrap().unwrap();
    put[17..21].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        reader.receive(NOW, &put),
        Err(Error::TooLong {
            asked: u32::MAX.into(),
            limit: 2
        })
    );
    assert!(reader.complete().is_none() && reader.stale());

    let mut reader = Reader::new(settings);
    reader.connect(NOW, 1).unwrap();
    let mut source = Publisher::new(Settings::default());
    source.subscribe(NOW, 1).unwrap();
    set(&mut source, 1, 1);
    set(&mut source, 2, 2);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    assert_eq!(
        reader.receive(NOW, &source.poll(1).unwrap().unwrap()),
        Err(Error::TooLong { asked: 2, limit: 1 })
    );
    assert!(reader.complete().is_none() && reader.stale());
}

// #3533.1–2. Each poll is a possible pause. Compare against an independent
// three-slot book at the instant End leaves the publisher, and after quiescence.
fn history(order: &[u8]) -> Vec<Vec<u8>> {
    let (mut source, mut reader) = pair(Settings::default());
    let mut model = [Some(10), None, Some(30)];
    set(&mut source, 1, 10);
    set(&mut source, 3, 30);
    let mut records = Vec::new();
    let mut send = |source: &mut Publisher, model: &[Option<u8>]| {
        let Some(bytes) = source.poll(1).unwrap() else {
            return false;
        };
        let event = reader.receive(NOW, &bytes).unwrap().unwrap();
        records.push(bytes);
        if event == Event::End {
            check(&reader, &entries(model));
        }
        true
    };
    for _ in 0..3 {
        assert!(send(&mut source, &model));
    }
    for op in order {
        match op {
            0 => {
                set(&mut source, 1, 11);
                model[0] = Some(11);
            }
            1 => {
                remove(&mut source, 1);
                model[0] = None;
            }
            2 => {
                set(&mut source, 2, 21);
                model[1] = Some(21);
            }
            3 => {
                remove(&mut source, 3);
                model[2] = None;
            }
            4 => {
                send(&mut source, &model);
            }
            _ => {
                for _ in 0..2 {
                    send(&mut source, &model);
                }
            }
        }
    }
    while send(&mut source, &model) {}
    check(&reader, &entries(&model));
    records
}

fn entries(model: &[Option<u8>]) -> Vec<(u8, u8)> {
    model
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|v| (i as u8 + 1, v)))
        .collect()
}

fn replay(records: &[Vec<u8>]) -> Reader {
    let mut reader = Reader::new(Settings::default());
    reader.connect(NOW, 1).unwrap();
    for bytes in records {
        assert!(reader.receive(NOW, bytes).unwrap().is_some());
    }
    reader
}

// #3533.1–5. Try each fault at each position. An ordered channel exposes
// a missing tail only by loss, a missing interior message by the next number.
fn faults(records: &[Vec<u8>]) {
    let expected = replay(records);
    for (i, record) in records.iter().enumerate() {
        for cut in 0..record.len() {
            let mut reader = replay(&records[..i]);
            let before = reader.complete().cloned();
            assert!(reader.receive(NOW, &record[..cut]).is_err());
            assert!(reader.stale() && !reader.connected());
            assert_eq!(reader.complete(), before.as_ref());
            assert_eq!(reader.receive(NOW, record), Ok(None));
        }
        let mut repeated = replay(&records[..=i]);
        assert_eq!(repeated.receive(NOW, record), Ok(None));
        for bytes in &records[i + 1..] {
            assert!(repeated.receive(NOW, bytes).unwrap().is_some());
        }
        assert_eq!(repeated.receive(NOW, record), Ok(None));
        assert_eq!(repeated.complete(), expected.complete());
        assert_eq!(repeated.stale(), expected.stale());
        assert_eq!(repeated.initialising(), expected.initialising());

        let mut lost = replay(&records[..i]);
        let before = lost.complete().cloned();
        if let Some(after) = records.get(i + 1) {
            assert_eq!(
                lost.receive(NOW, after),
                Err(Error::Unexpected("image gap"))
            );
        } else {
            lost.lost(NOW);
        }
        assert!(lost.stale() && !lost.connected());
        assert_eq!(lost.receive(NOW, record), Ok(None));
        assert_eq!(lost.complete(), before.as_ref());
        lost.connect(NOW, 2).unwrap();
        assert_eq!(lost.receive(NOW, record), Ok(None));
        let mut fresh = Publisher::new(Settings::default());
        fresh.subscribe(NOW, 2).unwrap();
        set(&mut fresh, 9, 99);
        drain(|| fresh.poll(2).unwrap(), &mut lost);
        assert_eq!(lost.receive(NOW, record), Ok(None));
        check(&lost, &[(9, 99)]);
        assert!(!lost.initialising() && !lost.stale());
    }
}

#[test]
fn every_order_and_every_record_cut_lost_repeated_or_late() {
    fn permute(order: &mut [u8], index: usize) {
        if index == order.len() {
            faults(&history(order));
            return;
        }
        for i in index..order.len() {
            order.swap(i, index);
            permute(order, index + 1);
            order.swap(i, index);
        }
    }
    permute(&mut [0, 1, 2, 3, 4, 5], 0);
}

// #3533.3–5. Exercise the additional stale, cached and reuse markers too.
#[test]
fn relay_markers_cut_lost_repeated_or_late() {
    let (mut source, mut relay) = pair(Settings::default());
    let mut records = Vec::new();
    let mut collect = |relay: &mut Reader| {
        while let Some(record) = relay.poll(1).unwrap() {
            records.push(record);
        }
    };
    set(&mut source, 1, 10);
    drain(|| source.poll(1).unwrap(), &mut relay);
    source.set_stale(NOW, true);
    drain(|| source.poll(1).unwrap(), &mut relay);
    relay.subscribe(NOW, 1).unwrap();
    collect(&mut relay);
    source.set_stale(NOW, false);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut relay);
    collect(&mut relay);
    source.set_stale(NOW, true);
    source.reload(NOW);
    remove(&mut source, 1);
    drain(|| source.poll(1).unwrap(), &mut relay);
    collect(&mut relay);
    let client = replay(&records);
    assert!(client.connected() && client.stale() && !client.initialising());
    check(&client, &[(2, 20)]);
    faults(&records);
}

// #3533.2–3. Correct sequence numbers alone cannot make these legal.
#[test]
fn bad_shapes_and_impossible_markers_retire_only_this_binding() {
    let (mut source, _) = pair(Settings::default());
    set(&mut source, 1, 2);
    let status = source.poll(1).unwrap().unwrap();
    let begin = source.poll(1).unwrap().unwrap();
    let put = source.poll(1).unwrap().unwrap();
    let mut bad_key = put.clone();
    bad_key[21..25].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut trailing = put.clone();
    trailing.push(0);
    for malformed in [bad_key, trailing] {
        let mut reader = replay(&[status.clone(), begin.clone()]);
        assert!(matches!(
            reader.receive(NOW, &malformed),
            Err(Error::Malformed(_))
        ));
        assert!(!reader.connected() && reader.stale() && reader.complete().is_none());
    }

    for tag in [4, 6, 255] {
        // reuse without a base, End without Begin, unknown
        let mut reader = replay(std::slice::from_ref(&status));
        let mut marker = begin.clone();
        marker[16] = tag;
        assert!(reader.receive(NOW, &marker).is_err());
        assert!(!reader.connected() && reader.stale());
    }
}

// #3533.4. No incomplete upstream load supplies a downstream End.
#[test]
fn joining_before_first_end_and_during_loss_never_exposes_a_partial_cache() {
    let (mut source, mut relay) = pair(Settings::default());
    let mut first = Reader::new(Settings::default());
    first.connect(NOW, 2).unwrap();
    relay.subscribe(NOW, 2).unwrap();
    set(&mut source, 1, 1);
    for _ in 0..3 {
        step(&mut source, &mut relay);
    }
    relay.lost(NOW);
    drain(|| relay.poll(2).unwrap(), &mut first);
    assert!(first.initialising() && first.stale() && first.complete().is_none());
    relay.connect(NOW, 3).unwrap();
    source.subscribe(NOW, 3).unwrap();
    remove(&mut source, 1);
    set(&mut source, 2, 2);
    drain(|| source.poll(3).unwrap(), &mut relay);
    drain(|| relay.poll(2).unwrap(), &mut first);
    check(&first, &[(2, 2)]);
    relay.lost(NOW);
    let mut late = Reader::new(Settings::default());
    late.connect(NOW, 4).unwrap();
    relay.subscribe(NOW, 4).unwrap();
    assert_eq!(
        drain(|| relay.poll(4).unwrap(), &mut late),
        [Event::Status(true), Event::Begin, Event::Put, Event::End]
    );
    check(&late, &[(2, 2)]);
    assert!(late.connected() && late.stale() && !late.initialising());
}
