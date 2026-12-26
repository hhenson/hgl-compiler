//! Virtual-time image protocol examples and adversarial histories (#3533).
use hgl_net::image::{Edit, Event, LastComplete, Publisher, Reader, Settings};
use hgl_net::{Error, Time};
use std::time::Duration;

const NOW: Time = Time(Duration::ZERO);
fn put(key: u8) -> Event {
    Event::Change(Edit::Put(vec![key].into()))
}
fn removed(key: u8) -> Event {
    Event::Change(Edit::Remove(vec![key].into()))
}
fn final_put(key: u8) -> Event {
    Event::End(Some(Edit::Put(vec![key].into())))
}
fn delta(changes: &[Event]) -> Event {
    Event::Delta(
        changes
            .iter()
            .map(|event| match event {
                Event::Change(edit) => edit.clone(),
                _ => panic!("expected an edit"),
            })
            .collect(),
    )
}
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
        [delta(&[put(1), put(2)])]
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
    assert_eq!(step(&mut source, &mut reader), put(1));
    set(&mut source, 1, 11);
    set(&mut source, 0, 9);
    set(&mut source, 3, 31);
    assert_eq!(step(&mut source, &mut reader), put(3));
    let partial = reader.value();
    assert_eq!(&*partial[&[1][..]], &[10]);
    assert_eq!(&*partial[&[3][..]], &[31]);
    assert!(reader.initialising());
    assert!(reader.complete().is_none());
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [put(1), final_put(0)]
    );
    check(&reader, &[(0, 9), (1, 11), (3, 31)]);
}

// #3533.3–4
#[test]
fn relay_restarts_every_reader_with_all_equal_entries() {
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
    drain(|| source.poll(4).unwrap(), &mut relay);
    for (id, client) in [2, 3].into_iter().zip(&mut clients) {
        let begin = relay.poll(id).unwrap().unwrap();
        assert_eq!(client.receive(NOW, &begin), Ok(Some(Event::Begin)));
        assert!(!client.stale() && client.initialising());
        assert!(client.value().is_empty());
        assert!(client.complete().is_none());
        assert_eq!(
            drain(|| relay.poll(id).unwrap(), client),
            [put(1), final_put(2)]
        );
        check(client, &[(1, 10), (2, 20)]);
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
    set(&mut source, 2, 20);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    assert_eq!(reader.value().len(), 1);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert!(reader.value().is_empty());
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
fn begin_clears_the_raw_value_and_only_the_optional_view_holds_it() {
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
    let mut view = LastComplete::default();
    let held = view.observe(&reader).unwrap().clone();
    source.set_stale(NOW, false);
    remove(&mut source, 1);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert!(!reader.stale() && reader.initialising());
    assert!(reader.value().is_empty());
    assert!(reader.complete().is_none());
    assert_eq!(view.observe(&reader), Some(&held));
    assert_eq!(step(&mut source, &mut reader), Event::End(None));
    check(&reader, &[]);
    assert!(view.observe(&reader).unwrap().is_empty());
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

// #3533.4–5. Never finish an abandoned source or mix two loads.
#[test]
fn interrupted_relay_walk_restarts_from_empty_after_upstream_end() {
    let (mut source, mut relay) = pair(Settings::default());
    let mut client = Reader::new(Settings::default());
    relay.subscribe(NOW, 2).unwrap();
    client.connect(NOW, 2).unwrap();
    set(&mut source, 1, 1);
    set(&mut source, 2, 2);
    drain(|| source.poll(1).unwrap(), &mut relay);
    for expected in [Event::Status(false), Event::Begin, put(1)] {
        let record = relay.poll(2).unwrap().unwrap();
        assert_eq!(client.receive(NOW, &record), Ok(Some(expected)));
    }
    assert_eq!(client.value().len(), 1);
    source.reload(NOW);
    remove(&mut source, 1);
    set(&mut source, 3, 3);
    assert_eq!(step(&mut source, &mut relay), Event::Begin);
    assert!(relay.value().is_empty());
    assert_eq!(step(&mut source, &mut relay), put(2));
    assert!(relay.poll(2).unwrap().is_none());
    drain(|| source.poll(1).unwrap(), &mut relay);
    let begin = relay.poll(2).unwrap().unwrap();
    assert_eq!(client.receive(NOW, &begin), Ok(Some(Event::Begin)));
    assert!(client.value().is_empty());
    assert_eq!(
        drain(|| relay.poll(2).unwrap(), &mut client),
        [put(2), final_put(3)]
    );
    check(&client, &[(2, 2), (3, 3)]);
    set(&mut source, 2, 4);
    drain(|| source.poll(1).unwrap(), &mut relay);
    assert_eq!(drain(|| relay.poll(2).unwrap(), &mut client), [put(2)]);
    check(&client, &[(2, 4), (3, 3)]);
}

fn at(seconds: u64) -> Time {
    Time(Duration::from_secs(seconds))
}

// #3533.5, hgl_std#134. Neither resets nor replay buy more time.
#[test]
fn only_new_pieces_refresh_idle_and_nothing_moves_the_total_deadline() {
    let (mut source, mut reader) = pair(Settings {
        load_bytes: 2 << 20,
        ..Settings::default()
    });
    set(&mut source, 1, 1);
    set(&mut source, 2, 2);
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
    assert!(reader.deadline().is_none() && reader.complete().is_none());
    assert_eq!(reader.value().len(), 1);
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

// #3533.1–3. Replace the only entry of the smallest full book.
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
        [delta(&[removed(1), put(2)])]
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
    put[34..38].copy_from_slice(&u32::MAX.to_be_bytes());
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
// three-slot book at End and at each subsequent live revision.
fn history(order: &[u8]) -> Vec<Vec<u8>> {
    let (mut source, mut reader) = pair(Settings::default());
    let mut model = [Some(10), None, Some(30)];
    set(&mut source, 1, 10);
    set(&mut source, 3, 30);
    let mut records = Vec::new();
    let mut states = vec![model]; // starts at revision two
    let mut send = |source: &mut Publisher, states: &[[Option<u8>; 3]]| {
        let Some(bytes) = source.poll(1).unwrap() else {
            return false;
        };
        let event = reader.receive(NOW, &bytes).unwrap().unwrap();
        records.push(bytes);
        if let Event::End(last) = event {
            assert!(!reader.initialising());
            assert!(last.is_some() || reader.value().is_empty());
            assert_eq!(reader.end_revision(), reader.revision());
        }
        if let Some(revision) = reader.revision() {
            let revision = revision as usize;
            check(&reader, &entries(&states[revision - 2]));
        }
        true
    };
    for _ in 0..3 {
        assert!(send(&mut source, &states));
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
                send(&mut source, &states);
            }
            _ => {
                for _ in 0..2 {
                    send(&mut source, &states);
                }
            }
        }
        if *op < 4 {
            states.push(model);
        }
    }
    while send(&mut source, &states) {}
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

// Only a numbered delta with zero edits can consume a new record silently.
fn replay_next(reader: &mut Reader, bytes: &[u8]) {
    let event = reader.receive(NOW, bytes).unwrap();
    if bytes[16] == 13 && bytes[33..37] == [0; 4] {
        assert_eq!(event, None);
        let target = u64::from_be_bytes(bytes[25..33].try_into().unwrap());
        assert_eq!(reader.revision(), Some(target));
    } else {
        assert!(event.is_some());
    }
}

fn replay(records: &[Vec<u8>]) -> Reader {
    let mut reader = Reader::new(Settings::default());
    reader.connect(NOW, 1).unwrap();
    for bytes in records {
        replay_next(&mut reader, bytes);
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
            let before = (reader.value().clone(), reader.initialising());
            assert!(reader.receive(NOW, &record[..cut]).is_err());
            assert!(reader.stale() && !reader.connected());
            assert_eq!(reader.value(), &before.0);
            assert_eq!(reader.initialising(), before.1);
            assert_eq!(reader.receive(NOW, record), Ok(None));
        }
        let mut repeated = replay(&records[..=i]);
        assert_eq!(repeated.receive(NOW, record), Ok(None));
        for bytes in &records[i + 1..] {
            replay_next(&mut repeated, bytes);
        }
        assert_eq!(repeated.receive(NOW, record), Ok(None));
        assert_eq!(repeated.value(), expected.value());
        assert_eq!(repeated.end_revision(), expected.end_revision());
        assert_eq!(repeated.revision(), expected.revision());
        assert_eq!(repeated.stale(), expected.stale());
        assert_eq!(repeated.initialising(), expected.initialising());

        let mut lost = replay(&records[..i]);
        let before = (lost.value().clone(), lost.initialising());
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
        assert_eq!(lost.value(), &before.0);
        assert_eq!(lost.initialising(), before.1);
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

// #3533.3–5. Exercise stale joins and repeated full resets too.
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
    bad_key[38..42].copy_from_slice(&u32::MAX.to_be_bytes());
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

    for tag in [4, 5, 6, 255] {
        // reserved, truncated End, unknown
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
    set(&mut source, 2, 2);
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
        [Event::Status(true), Event::Begin, final_put(2)]
    );
    check(&late, &[(2, 2)]);
    assert!(late.connected() && late.stale() && !late.initialising());
}

// #3533.2. Write behind the cursor between every pair of polls.
#[test]
fn continuous_writes_cannot_postpone_end_or_change_its_revision() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    for (i, expected) in [Event::Begin, put(1), put(2), final_put(1)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(step(&mut source, &mut reader), expected);
        set(&mut source, 1, 11 + i as u8);
        set(&mut source, 2, 21 + i as u8);
    }
    assert_eq!(reader.end_revision(), Some(6));
    check(&reader, &[(1, 12), (2, 22)]);
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [delta(&[put(1), put(2)])]
    );
    check(&reader, &[(1, 14), (2, 24)]);
}

// #3533.2. The increasing tail is unbounded in time, even with two keys.
#[test]
fn replacing_the_tail_cannot_extend_the_walk() {
    let (mut source, mut reader) = pair(Settings {
        keys: 2,
        ..Settings::default()
    });
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    for (i, event) in [put(1), put(2), removed(1), final_put(3)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(step(&mut source, &mut reader), event);
        let key = i as u8 + 1;
        remove(&mut source, key);
        set(&mut source, key + 2, (key + 2) * 10);
    }
    check(&reader, &[(2, 20), (3, 30)]);
    drain(|| source.poll(1).unwrap(), &mut reader);
    check(&reader, &[(5, 50), (6, 60)]);
}

// #3533.1. A replacement at the old value is still a change of that key.
#[test]
fn equal_readds_are_keyed_and_a_busy_key_cannot_starve_another() {
    let (mut source, mut reader) = pair(Settings {
        keys: 2,
        ..Settings::default()
    });
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut reader);
    for key in [2, 1] {
        remove(&mut source, key);
        set(&mut source, key, key * 10);
        assert_eq!(step(&mut source, &mut reader), put(key));
        assert!(source.poll(1).unwrap().is_none());
    }
    set(&mut source, 1, 11);
    set(&mut source, 2, 21);
    assert_eq!(step(&mut source, &mut reader), delta(&[put(1), put(2)]));
    set(&mut source, 1, 12);
    check(&reader, &[(1, 11), (2, 21)]);
    assert_eq!(step(&mut source, &mut reader), put(1));
    remove(&mut source, 2);
    set(&mut source, 3, 30);
    // Swap which key retires while the book stays full. The addition
    // now precedes the removal that will make room for it.
    remove(&mut source, 1);
    set(&mut source, 2, 21);
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [delta(&[removed(1), put(2), put(3)])]
    );
    check(&reader, &[(2, 21), (3, 30)]);
}

// #3533.3. Loss and expiry leave the visible prefix intact until Begin.
#[test]
fn mid_reload_loss_and_expiry_keep_the_partial_raw_value_stale() {
    for timeout in [false, true] {
        let (mut source, mut reader) = pair(Settings::default());
        set(&mut source, 9, 90);
        drain(|| source.poll(1).unwrap(), &mut reader);
        let mut held = LastComplete::default();
        let old = held.observe(&reader).unwrap().clone();
        remove(&mut source, 9);
        set(&mut source, 1, 10);
        set(&mut source, 2, 20);
        source.reload(NOW);
        assert_eq!(step(&mut source, &mut reader), Event::Begin);
        assert_eq!(step(&mut source, &mut reader), put(1));
        let partial = reader.value().clone();
        assert_eq!(partial.len(), 1);
        assert_eq!(&*partial[&[1][..]], &[10]);
        if timeout {
            assert!(reader.tick(at(5)).is_err());
        } else {
            reader.lost(at(5));
        }
        assert!(!reader.connected() && reader.initialising() && reader.stale());
        assert_eq!(reader.value(), &partial);
        assert_eq!(held.observe(&reader), Some(&old));
        assert_eq!(
            reader.receive(at(5), &source.poll(1).unwrap().unwrap()),
            Ok(None)
        );
        source.subscribe(at(5), 2).unwrap();
        reader.connect(at(5), 2).unwrap();
        reader
            .receive(at(5), &source.poll(2).unwrap().unwrap())
            .unwrap();
        assert_eq!(reader.value(), &partial);
        assert_eq!(
            reader.receive(at(5), &source.poll(2).unwrap().unwrap()),
            Ok(Some(Event::Begin))
        );
        assert!(reader.value().is_empty() && !reader.stale());
    }
}

// #3533.3. A checked End and its edit are one transition for the reader.
#[test]
fn one_key_and_a_final_removal_commit_with_end() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    step(&mut source, &mut reader);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert!(reader.initialising() && reader.value().is_empty());
    assert_eq!(step(&mut source, &mut reader), final_put(1));
    assert!(!reader.initialising());
    check(&reader, &[(1, 10)]);
    source.reload(NOW);
    set(&mut source, 2, 20);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), put(1));
    remove(&mut source, 1);
    assert_eq!(step(&mut source, &mut reader), put(2));
    assert!(reader.initialising() && reader.value().len() == 2);
    assert_eq!(
        step(&mut source, &mut reader),
        Event::End(Some(Edit::Remove(vec![1].into())))
    );
    assert!(!reader.initialising());
    check(&reader, &[(2, 20)]);
}

// #3533.4. A relay knows upstream freshness only after status or loss.
#[test]
fn cold_relay_waits_for_freshness_or_loss() {
    for loss in [true, false] {
        let mut relay = Reader::new(Settings::default());
        let mut client = Reader::new(Settings::default());
        relay.subscribe(NOW, 2).unwrap();
        client.connect(NOW, 2).unwrap();
        assert_eq!(
            drain(|| relay.poll(2).unwrap(), &mut client),
            [Event::Unavailable(None)]
        );
        assert_eq!(client.deadline(), None);
        relay.connect(NOW, 1).unwrap();
        assert!(relay.poll(2).unwrap().is_none());
        if loss {
            relay.lost(NOW);
        } else {
            let mut source = Publisher::new(Settings::default());
            source.set_stale(NOW, true);
            source.subscribe(NOW, 1).unwrap();
            assert_eq!(step(&mut source, &mut relay), Event::Status(true));
        }
        assert_eq!(
            drain(|| relay.poll(2).unwrap(), &mut client),
            [Event::Unavailable(Some(true))]
        );
        assert_eq!(client.deadline(), None);
        assert!(client.stale() && client.initialising());
    }
}

// #3533.3. A retired binding is identifiable before its sequence arrives.
#[test]
fn identifiable_retired_prefixes_do_not_break_the_new_binding() {
    let (mut source, mut reader) = pair(Settings::default());
    let retired = source.poll(1).unwrap().unwrap();
    reader.lost(NOW);
    source.subscribe(NOW, 2).unwrap();
    reader.connect(NOW, 2).unwrap();
    for cut in 8..=retired.len() {
        assert_eq!(reader.receive(NOW, &retired[..cut]), Ok(None));
    }
    assert_eq!(
        drain(|| source.poll(2).unwrap(), &mut reader),
        [Event::Status(false), Event::Begin, Event::End(None)]
    );
    assert!(reader.connected() && !reader.stale());
}

// #3533.2–3. Reject another load's End before committing the final key.
#[test]
fn a_wrong_begin_or_regressing_revision_cannot_commit_the_last_piece() {
    for offset in [17, 25] {
        let (mut source, mut reader) = pair(Settings::default());
        set(&mut source, 1, 10);
        drain(|| source.poll(1).unwrap(), &mut reader);
        source.reload(NOW);
        assert_eq!(step(&mut source, &mut reader), Event::Begin);
        let mut end = source.poll(1).unwrap().unwrap();
        end[offset..offset + 8].fill(0);
        assert_eq!(
            reader.receive(NOW, &end),
            Err(Error::Unexpected("image end"))
        );
        assert!(reader.initialising() && reader.stale() && reader.value().is_empty());
    }
}

// #3533.2–3. A paused walk still has a final value on the completion tick.
#[test]
fn deleting_the_unread_tail_keeps_the_last_piece_with_end() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), put(1));
    assert!(reader.initialising() && reader.value().len() == 1);
    remove(&mut source, 2);
    assert_eq!(step(&mut source, &mut reader), final_put(2));
    assert!(reader.connected() && !reader.stale() && !reader.initialising());
    assert_eq!(reader.end_revision(), Some(2));
    check(&reader, &[(1, 10), (2, 20)]);
    assert_eq!(step(&mut source, &mut reader), removed(2));
    check(&reader, &[(1, 10)]);
    assert!(source.poll(1).unwrap().is_none());
}

// #3533.2. The record is complete and consecutive. Only the load is absent.
#[test]
fn complete_end_without_begin_retires_the_binding() {
    let (mut source, mut reader) = pair(Settings::default());
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    let begin = source.poll(1).unwrap().unwrap();
    let mut end = source.poll(1).unwrap().unwrap();
    end[8..16].copy_from_slice(&begin[8..16]);
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(reader.stale() && !reader.connected() && reader.initialising());
    assert_eq!(reader.receive(NOW, &begin), Ok(None));
}

// #3533.2. The last put counts toward the minimum even on the first load.
#[test]
fn the_sealed_revision_must_cover_every_key_before_commit() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    let mut bad = Reader::new(Settings::default());
    bad.connect(NOW, 1).unwrap();
    for event in [Event::Status(false), Event::Begin, put(1)] {
        let record = source.poll(1).unwrap().unwrap();
        for target in [&mut reader, &mut bad] {
            assert_eq!(target.receive(NOW, &record), Ok(Some(event.clone())));
        }
    }
    let mut end = source.poll(1).unwrap().unwrap();
    assert_eq!(reader.receive(NOW, &end), Ok(Some(final_put(2))));
    assert_eq!(reader.end_revision(), Some(2));
    end[25..33].copy_from_slice(&1u64.to_be_bytes());
    assert_eq!(bad.receive(NOW, &end), Err(Error::Unexpected("image end")));
    assert!(bad.initialising() && bad.stale() && !bad.connected());
    assert_eq!(bad.end_revision(), None);
    assert!(!bad.value().contains_key(&[2][..]));
    assert_eq!(&*bad.value()[&[1][..]], &[10]);

    source.reload(NOW);
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [Event::Begin, put(1), final_put(2)]
    );
    assert_eq!(reader.end_revision(), Some(2));
    check(&reader, &[(1, 10), (2, 20)]);
}

// #3533.2. An unchanged reload can repeat a revision, a live edit cannot.
#[test]
fn live_edits_raise_the_minimum_revision_for_the_next_end() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 1);
    drain(|| source.poll(1).unwrap(), &mut reader);
    source.reload(NOW);
    assert_eq!(
        drain(|| source.poll(1).unwrap(), &mut reader),
        [Event::Begin, final_put(1)]
    );
    assert_eq!(reader.end_revision(), Some(1));
    set(&mut source, 1, 2);
    assert_eq!(step(&mut source, &mut reader), put(1));
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    let mut end = source.poll(1).unwrap().unwrap();
    end[25..33].copy_from_slice(&1u64.to_be_bytes());
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(reader.value().is_empty() && reader.stale() && !reader.connected());
}

// #3533.1, hgl_std#134 §7. Changes cannot collapse across a freshness marker.
#[test]
fn a_stalled_reader_resets_at_the_freshness_boundary() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 1);
    drain(|| source.poll(1).unwrap(), &mut reader);
    set(&mut source, 1, 2);
    source.set_stale(NOW, true);
    set(&mut source, 1, 3);
    assert_eq!(step(&mut source, &mut reader), Event::Status(true));
    check(&reader, &[(1, 1)]);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert!(reader.initialising() && reader.stale() && reader.value().is_empty());
    assert_eq!(step(&mut source, &mut reader), final_put(1));
    assert!(reader.stale() && !reader.initialising());
    check(&reader, &[(1, 3)]);
}

// #3533.3–4, hgl_std#134 review 14137. Other traffic cannot keep this load alive.
#[test]
fn promised_begin_expires_even_with_busy_siblings_and_retry_gets_a_new_deadline() {
    let (mut source, mut reader) = pair(Settings::default());
    let mut sibling = Reader::new(Settings::default());
    sibling.connect(NOW, 2).unwrap();
    source.subscribe(NOW, 2).unwrap();
    let status = source.poll(1).unwrap().unwrap();
    assert_eq!(
        reader.receive(at(1), &status),
        Ok(Some(Event::Status(false)))
    );
    assert_eq!(reader.deadline(), Some(at(5)));
    for second in 1..=4 {
        source
            .change(at(second), b"x", Some(&[second as u8]))
            .unwrap();
        while let Some(record) = source.poll(2).unwrap() {
            sibling.receive(at(second), &record).unwrap();
        }
        assert_eq!(reader.receive(at(second), &status), Ok(None));
        reader.tick(at(second)).unwrap();
    }
    assert_eq!(reader.tick(at(5)), Err(Error::Unexpected("image timeout")));
    assert!(sibling.connected() && !reader.connected() && reader.stale());
    assert_eq!(reader.deadline(), None);
    reader.connect(at(6), 3).unwrap();
    source.subscribe(at(6), 3).unwrap();
    assert_eq!(reader.deadline(), Some(at(11)));
    while let Some(record) = source.poll(3).unwrap() {
        reader.receive(at(7), &record).unwrap();
    }
    assert!(!reader.stale() && reader.connected() && !reader.initialising());
    assert_eq!(reader.deadline(), None);
}

// #3533, hgl_std#134 review 14137. No complete cache, then a promised load.
#[test]
fn unavailable_cache_can_wait_but_its_later_promise_is_timed() {
    for stale in [false, true] {
        let settings = Settings {
            begin: Duration::from_secs(2),
            ..Settings::default()
        };
        let (mut source, mut relay) = pair(settings);
        source.set_stale(NOW, stale);
        assert_eq!(step(&mut source, &mut relay), Event::Status(stale));
        let mut client = Reader::new(settings);
        client.connect(NOW, 2).unwrap();
        relay.subscribe(NOW, 2).unwrap();
        let waiting = relay.poll(2).unwrap().unwrap();
        assert_eq!(
            client.receive(NOW, &waiting),
            Ok(Some(Event::Unavailable(Some(stale))))
        );
        assert_eq!(client.deadline(), None);
        client.tick(at(100)).unwrap();
        // Complete the relay on its own clock, then deliver its promise.
        drain(|| source.poll(1).unwrap(), &mut relay);
        let promised = relay.poll(2).unwrap().unwrap();
        assert_eq!(
            client.receive(at(101), &promised),
            Ok(Some(Event::Status(stale)))
        );
        assert_eq!(client.deadline(), Some(at(103)));
        assert_eq!(client.receive(at(102), &waiting), Ok(None));
        assert_eq!(client.receive(at(102), &promised), Ok(None));
        let late = relay.poll(2).unwrap().unwrap();
        assert_eq!(
            client.receive(at(103), &late),
            Err(Error::Unexpected("image timeout"))
        );
        assert!(!client.connected() && client.stale());
        assert_eq!(client.receive(at(104), &late), Ok(None));
    }
}

// #3533.3–4. First freshness propagates even through another cold relay.
#[test]
fn waiting_readers_learn_freshness_without_a_load_promise() {
    let settings = Settings::default();
    let (mut source, mut relay) = pair(settings);
    let mut early = Reader::new(settings);
    let mut late = Reader::new(settings);
    let mut slow = Reader::new(settings);
    let mut leaf = Reader::new(settings);
    early.subscribe(NOW, 5).unwrap();
    leaf.connect(NOW, 5).unwrap();
    for (id, client) in [(2, &mut early), (3, &mut slow)] {
        relay.subscribe(NOW, id).unwrap();
        client.connect(NOW, id).unwrap();
        assert_eq!(
            drain(|| relay.poll(id).unwrap(), client),
            [Event::Unavailable(None)]
        );
    }
    assert_eq!(
        drain(|| early.poll(5).unwrap(), &mut leaf),
        [Event::Unavailable(None)]
    );

    assert_eq!(step(&mut source, &mut relay), Event::Status(false));
    relay.subscribe(NOW, 4).unwrap();
    late.connect(NOW, 4).unwrap();
    for (id, client) in [(2, &mut early), (4, &mut late)] {
        assert_eq!(
            drain(|| relay.poll(id).unwrap(), client),
            [Event::Unavailable(Some(false))]
        );
        assert_eq!(client.deadline(), None);
    }
    assert_eq!(
        drain(|| early.poll(5).unwrap(), &mut leaf),
        [Event::Unavailable(Some(false))]
    );
    assert_eq!(leaf.deadline(), None);

    // End beats the slow reader's next poll. Only a fresh promise is due.
    drain(|| source.poll(1).unwrap(), &mut relay);
    for (id, client) in [(2, &mut early), (3, &mut slow), (4, &mut late)] {
        let promise = relay.poll(id).unwrap().unwrap();
        assert_eq!(
            client.receive(NOW, &promise),
            Ok(Some(Event::Status(false)))
        );
        assert_eq!(client.deadline(), Some(at(5)));
        assert_eq!(
            drain(|| relay.poll(id).unwrap(), client),
            [Event::Begin, Event::End(None)]
        );
    }
}

// #3533.3. A consecutive withdrawal cannot evade a promised Begin.
#[test]
fn a_late_unavailable_marker_cannot_cancel_a_promise() {
    let (mut source, mut reader) = pair(Settings::default());
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    let mut withdrawal = source.poll(1).unwrap().unwrap();
    withdrawal[16] = 10;
    assert_eq!(
        reader.receive(at(1), &withdrawal),
        Err(Error::Unexpected("image unavailable"))
    );
    assert!(!reader.connected() && reader.stale());
}

// #3533.3. A nonempty prefix needs a final piece, including on hostile input.
#[test]
fn end_alone_cannot_commit_a_nonempty_prefix() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    let mut end = source.poll(1).unwrap().unwrap();
    end[16] = 6;
    end.truncate(33);
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(reader.stale() && reader.initialising() && !reader.connected());
    assert_eq!(reader.value().len(), 1);
}

// #3533.3–4. All three availability indications precede a complete transfer.
#[test]
fn availability_records_cut_lost_repeated_or_late() {
    for known in [None, Some(false), Some(true)] {
        let (mut source, mut relay) = pair(Settings::default());
        if let Some(stale) = known {
            source.set_stale(NOW, stale);
            step(&mut source, &mut relay);
        }
        relay.subscribe(NOW, 1).unwrap();
        let mut records = vec![relay.poll(1).unwrap().unwrap()];
        if known.is_none() {
            assert_eq!(step(&mut source, &mut relay), Event::Status(false));
            records.push(relay.poll(1).unwrap().unwrap());
        }
        let waiting = replay(&records);
        assert!(waiting.initialising() && waiting.deadline().is_none());
        set(&mut source, 1, 1);
        drain(|| source.poll(1).unwrap(), &mut relay);
        while let Some(packet) = relay.poll(1).unwrap() {
            records.push(packet);
        }
        let finished = replay(&records);
        check(&finished, &[(1, 1)]);
        assert_eq!(finished.stale(), known == Some(true));
        faults(&records);
    }
}

// #3533, hgl_std#134 §7. Replay review 14233 at one MiB/s, including
// the image headers. The sealed replacements take almost another 15 s.
#[test]
fn the_deadline_covers_the_walk_and_all_sealed_replacements() {
    let (mut source, mut reader) = pair(Settings::default());
    let old = [1; 4094];
    let new = [2; 4094];
    for i in 0..3841_u16 {
        source.change(NOW, &i.to_be_bytes(), Some(&old)).unwrap();
    }
    step(&mut source, &mut reader);
    let mut bytes = 0_u64;
    let mut now = NOW;
    let mut walked = 0_u16;
    while let Some(packet) = source.poll(1).unwrap() {
        bytes += packet.len() as u64;
        now = Time(Duration::from_nanos(
            (bytes * 1_000_000_000).div_ceil(1 << 20),
        ));
        let event = reader.receive(now, &packet).unwrap().unwrap();
        if matches!(event, Event::Change(_)) && walked < 3840 {
            source
                .change(now, &walked.to_be_bytes(), Some(&new))
                .unwrap();
            walked += 1;
        }
    }
    assert!(now > at(30) && now < at(31));
    assert_eq!(reader.end_revision(), Some(7681));
    assert_eq!(reader.complete().unwrap().len(), 3841);
    assert_eq!(&*reader.value()[&3839_u16.to_be_bytes()[..]], &new);
}

// #3533.2. A different book cannot share the old revision.
#[test]
fn a_smaller_reload_needs_a_revision_for_the_missing_key() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut reader);
    remove(&mut source, 2);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    let mut end = source.poll(1).unwrap().unwrap();
    end[25..33].copy_from_slice(&2_u64.to_be_bytes());
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(reader.value().is_empty() && reader.stale() && !reader.connected());
}

// #3533.2. A reset discards the raw value, but cannot erase proven progress.
#[test]
fn an_interrupted_load_still_proves_progress() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    remove(&mut source, 1);
    remove(&mut source, 2);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    let mut end = source.poll(1).unwrap().unwrap();
    end[25..33].fill(0);
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(reader.initialising() && reader.stale());
}

// #3533.3. Removing the only visible entry does not excuse a detached End.
#[test]
fn a_bare_end_cannot_follow_a_put_and_a_removal() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    let mut remove = source.poll(1).unwrap().unwrap();
    remove.truncate(16);
    remove.extend([8, 0, 0, 0, 1, 1]);
    assert_eq!(reader.receive(NOW, &remove), Ok(Some(removed(1))));
    assert!(reader.value().is_empty());
    let mut end = remove[..8].to_vec();
    end.extend(5_u64.to_be_bytes());
    end.push(6);
    end.extend(2_u64.to_be_bytes());
    end.extend(2_u64.to_be_bytes());
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(reader.stale() && reader.initialising());
}

// #3533.3, hgl_std#134 §7. Only Begin restores freshness after the first image.
#[test]
fn a_fresh_status_after_end_cannot_leave_an_unbounded_wait() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    drain(|| source.poll(1).unwrap(), &mut reader);
    source.set_stale(NOW, true);
    assert_eq!(step(&mut source, &mut reader), Event::Status(true));
    source.set_stale(NOW, false);
    let mut record = source.poll(1).unwrap().unwrap();
    record[16] = 0;
    assert_eq!(
        reader.receive(NOW, &record),
        Err(Error::Unexpected("fresh image status"))
    );
    assert!(reader.stale() && !reader.connected());
    check(&reader, &[(1, 10)]);
}

// #3533.2, hgl_std#134 §7. With three extra bytes of framing per
// record, Begin costs 20, each Put 30, and the final Put with End 47.
fn budget(load_bytes: u64) -> Settings {
    Settings {
        load_bytes,
        framing_bytes: 3,
        bytes_per_second: 127,
        slack: Duration::from_nanos(1),
        ..Settings::default()
    }
}

#[test]
fn admission_counts_framing_corrections_and_the_suffix_but_not_later_edits() {
    let mut too_small = Publisher::new(budget(96));
    set(&mut too_small, 1, 10);
    set(&mut too_small, 2, 20);
    assert_eq!(
        too_small.subscribe(NOW, 1),
        Err(Error::TooLong {
            asked: 97,
            limit: 96
        })
    );
    for key in [1, 3] {
        // correction behind the cursor or insertion ahead
        for cap in [126, 127] {
            let (mut source, mut reader) = pair(budget(cap));
            set(&mut source, 1, 10);
            set(&mut source, 2, 20);
            assert_eq!(step(&mut source, &mut reader), Event::Status(false));
            assert_eq!(step(&mut source, &mut reader), Event::Begin);
            assert_eq!(step(&mut source, &mut reader), put(1));
            set(&mut source, key, 31);
            if cap == 126 {
                // The next edit would put the transfer one byte over.
                assert_eq!(step(&mut source, &mut reader), final_put(2));
                assert_eq!(reader.end_revision(), Some(2));
                check(&reader, &[(1, 10), (2, 20)]);
            } else {
                assert_eq!(step(&mut source, &mut reader), put(2));
                set(&mut source, key, 32);
                let end = source.poll(1).unwrap().unwrap();
                assert_eq!(reader.receive(at(1), &end), Ok(Some(final_put(key))));
                assert_eq!(reader.end_revision(), Some(3));
                assert_eq!(&*reader.value()[&[key][..]], &[31]);
            }
            let edit = source.poll(1).unwrap().unwrap();
            assert_eq!(reader.receive(at(2), &edit), Ok(Some(put(key))));
            assert_eq!(
                &*reader.value()[&[key][..]],
                &[if cap == 127 { 32 } else { 31 }]
            );
            assert_eq!(reader.deadline(), None);
        }
    }
}

// #3533.2. A smaller receiver checks the actual stream, even when the
// sender admitted the load under larger limits. Resets do not buy bytes.
#[test]
fn both_ends_charge_resets_and_the_receiver_checks_before_commit() {
    let mut reader = Reader::new(budget(126));
    reader.connect(NOW, 1).unwrap();
    let (mut source, _) = pair(budget(127));
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    set(&mut source, 1, 11);
    assert_eq!(step(&mut source, &mut reader), put(2));
    assert_eq!(
        reader.receive(NOW, &source.poll(1).unwrap().unwrap()),
        Err(Error::TooLong {
            asked: 127,
            limit: 126
        })
    );
    assert_eq!(&*reader.value()[&[1][..]], &[10]);
    assert!(reader.stale() && reader.initialising());

    for sender_limit in [86, 87] {
        let (mut source, _) = pair(budget(sender_limit));
        let mut reader = Reader::new(budget(86));
        reader.connect(NOW, 1).unwrap();
        set(&mut source, 1, 10);
        step(&mut source, &mut reader);
        step(&mut source, &mut reader);
        source.reload(NOW);
        let expected = Error::TooLong {
            asked: 87,
            limit: 86,
        };
        if sender_limit == 86 {
            assert_eq!(source.poll(1), Err(expected));
            assert_eq!(source.poll(1), Err(Error::Unexpected("image binding")));
        } else {
            assert_eq!(step(&mut source, &mut reader), Event::Begin);
            assert_eq!(
                reader.receive(NOW, &source.poll(1).unwrap().unwrap()),
                Err(expected)
            );
            assert!(reader.value().is_empty());
        }
    }
}

// #3533.2. The deadline is exclusive. Round the transfer interval up.
#[test]
fn rate_boundary_is_fixed_at_first_begin() {
    assert_eq!(Settings::default().load_time(), Ok(Duration::from_secs(37)));
    let settings = Settings {
        bytes_per_second: 3,
        load_bytes: 100,
        slack: Duration::ZERO,
        ..Settings::default()
    };
    assert_eq!(settings.load_time(), Ok(Duration::new(33, 333_333_334)));
    let invalid = Settings {
        bytes_per_second: 0,
        ..settings
    };
    assert!(Publisher::new(invalid).subscribe(NOW, 1).is_err());
    assert!(Reader::new(invalid).connect(NOW, 1).is_err());
    let (mut source, mut reader) = pair(budget(127));
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    for _ in 0..3 {
        step(&mut source, &mut reader);
    }
    set(&mut source, 1, 11);
    step(&mut source, &mut reader);
    let due = Time(Duration::new(1, 1));
    assert_eq!(reader.deadline(), Some(due));
    let end = source.poll(1).unwrap().unwrap();
    assert_eq!(
        reader.receive(due, &end),
        Err(Error::Unexpected("image timeout"))
    );
    assert!(reader.stale() && reader.initialising());
}

// #3533.2. Repeated entries across a reset require no extra edits.
// Changing one value still needs a new revision, even at equal cardinality.
#[test]
fn interrupted_unchanged_reload_can_repeat_but_changed_values_cannot() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut reader);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), put(1));
    source.reload(NOW);
    drain(|| source.poll(1).unwrap(), &mut reader);
    assert_eq!(reader.end_revision(), Some(2));
    set(&mut source, 1, 11);
    source.reload(NOW);
    step(&mut source, &mut reader);
    step(&mut source, &mut reader);
    let mut end = source.poll(1).unwrap().unwrap();
    end[25..33].copy_from_slice(&2_u64.to_be_bytes());
    assert_eq!(
        reader.receive(NOW, &end),
        Err(Error::Unexpected("image end"))
    );
    assert!(!reader.value().contains_key(&[2][..]));
}

// #3533.2,4. A relay's local revision covers each key cleared by Begin.
#[test]
fn relay_revisions_cover_every_key_removed_by_a_reset() {
    let (mut source, mut relay) = pair(Settings::default());
    for key in 1..=3 {
        set(&mut source, key, key);
    }
    drain(|| source.poll(1).unwrap(), &mut relay);
    let mut client = Reader::new(Settings::default());
    relay.subscribe(NOW, 2).unwrap();
    client.connect(NOW, 2).unwrap();
    drain(|| relay.poll(2).unwrap(), &mut client);
    let before = client.end_revision().unwrap();
    assert_eq!(client.complete().unwrap().len(), 3);

    for key in 1..=3 {
        remove(&mut source, key);
    }
    source.reload(NOW);
    drain(|| source.poll(1).unwrap(), &mut relay);
    assert_eq!(
        drain(|| relay.poll(2).unwrap(), &mut client),
        [Event::Begin, Event::End(None)]
    );
    assert_eq!(client.end_revision(), Some(before + 3));
    check(&client, &[]);
}

// #3533.2. At capacity, observing A forces either B or C out. Both
// returning unchanged costs a removal and a restoration in addition to
// inserting and removing A. The identity of the displaced key is unknown.
fn interrupted_swap(keys: usize, restore: bool) -> (Reader, Vec<u8>) {
    let (mut source, mut reader) = pair(Settings {
        keys,
        ..Settings::default()
    });
    set(&mut source, 2, 20);
    set(&mut source, 3, 30);
    drain(|| source.poll(1).unwrap(), &mut reader);
    assert_eq!(reader.end_revision(), Some(2));
    if keys == 2 {
        remove(&mut source, 3);
    }
    set(&mut source, 1, 10);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), put(1));
    if restore {
        remove(&mut source, 1);
        if keys == 2 {
            set(&mut source, 3, 30);
        }
    }
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(
        step(&mut source, &mut reader),
        put(if restore { 2 } else { 1 })
    );
    (reader, source.poll(1).unwrap().unwrap())
}

#[test]
fn a_reset_cannot_hide_a_forced_eviction_and_restoration() {
    for revision in [4_u64, 5] {
        let (mut reader, mut end) = interrupted_swap(2, true);
        assert_eq!(&end[25..33], &6_u64.to_be_bytes());
        end[25..33].copy_from_slice(&revision.to_be_bytes());
        assert_eq!(
            reader.receive(NOW, &end),
            Err(Error::Unexpected("image end"))
        );
        assert!(reader.stale() && reader.initialising() && !reader.connected());
        assert_eq!(reader.end_revision(), Some(2));
        assert_eq!(reader.value().len(), 1);
        assert_eq!(&*reader.value()[&[2][..]], &[20]);
    }
}

#[test]
fn resets_charge_only_for_necessary_restorations() {
    for (keys, restore, revision) in [(2, true, 6), (3, true, 4), (2, false, 4)] {
        let (mut reader, end) = interrupted_swap(keys, restore);
        let last = if restore { 3 } else { 2 };
        assert_eq!(reader.receive(NOW, &end), Ok(Some(final_put(last))));
        assert_eq!(reader.end_revision(), Some(revision));
        if restore {
            check(&reader, &[(2, 20), (3, 30)]);
        } else {
            check(&reader, &[(1, 10), (2, 20)]);
        }
    }
}

// #3533.2. Two interrupted loads may use the same vacated slot.
// Restoring a different value still takes just one Put, whichever key left.
#[test]
fn two_resets_can_share_one_vacated_slot() {
    for keys in 2..=4_u8 {
        for displaced in 3..3 + keys {
            for replacement in [displaced, 99] {
                let (mut source, mut reader) = pair(Settings {
                    keys: keys.into(),
                    ..Settings::default()
                });
                for key in 3..3 + keys {
                    set(&mut source, key, key);
                }
                drain(|| source.poll(1).unwrap(), &mut reader);
                remove(&mut source, displaced);
                for temporary in [1, 2] {
                    set(&mut source, temporary, temporary);
                    source.reload(NOW);
                    assert_eq!(step(&mut source, &mut reader), Event::Begin);
                    assert_eq!(step(&mut source, &mut reader), put(temporary));
                    remove(&mut source, temporary);
                }
                set(&mut source, displaced, replacement);
                source.reload(NOW);
                drain(|| source.poll(1).unwrap(), &mut reader);
                assert_eq!(reader.end_revision(), Some(u64::from(keys) + 6));
                let book = reader.complete().unwrap();
                assert_eq!(book.len(), usize::from(keys));
                assert_eq!(&*book[&[displaced][..]], &[replacement]);
            }
        }
    }
}

// #3533.1, hgl_std#134 review 14313 P1-2. A healthy link grants
// one record every 10 ms. Force overflow immediately after the offer.
const BOOK_KEYS: u16 = 10_000;
const RTT: Duration = Duration::from_millis(10);

const TRANSIT: Duration = Duration::from_millis(5);

fn live_book(limit: u16, offer_spare: u32) -> (Publisher, Reader) {
    let (mut source, mut reader) = pair(Settings {
        keys: limit.into(),
        entry_bytes: 2 * u32::from(BOOK_KEYS) + 3,
        offer_spare,
        ..Settings::default()
    });
    for i in 0..BOOK_KEYS {
        source.change(NOW, &i.to_be_bytes(), Some(b"0")).unwrap();
    }
    while let Some(record) = source.poll(1).unwrap() {
        reader.receive(NOW, &record).unwrap();
    }
    assert_eq!(reader.complete().unwrap().len(), BOOK_KEYS.into());
    (source, reader)
}

fn grant_put(
    write: Time,
    waiting: Time,
    source: &mut Publisher,
    reader: &mut Reader,
    offered: hgl_net::image::Offer,
    key: u16,
    value: &[u8],
) {
    assert_eq!(source.offer(1), Ok(Some(offered)));
    let record = source.poll(1).unwrap().unwrap();
    let key = key.to_be_bytes();
    assert!(record.len() <= offered.encoded as usize);
    assert!(key.len() + value.len() <= offered.decoded as usize);
    let bound = if write == NOW.after(RTT) {
        RTT
    } else {
        RTT * 2
    };
    assert_eq!(write.since(waiting), bound);
    assert_eq!(write.after(TRANSIT).since(waiting), bound + TRANSIT);
    assert_eq!(
        reader.receive(write.after(TRANSIT), &record),
        Ok(Some(Event::Change(Edit::Put(key.to_vec().into()))))
    );
    assert_eq!(&*reader.complete().unwrap()[&key[..]], value);
    assert!(reader.connected() && !reader.stale());
}

#[test]
fn a_new_key_every_ten_ms_never_cancels_a_live_offer() {
    let (mut source, mut reader) = live_book(2 * BOOK_KEYS, 1);
    let mut now = NOW;
    let mut waiting = NOW;
    let mut key = BOOK_KEYS - 1;
    source.change(now, &key.to_be_bytes(), Some(b"1")).unwrap();
    for new in BOOK_KEYS..2 * BOOK_KEYS {
        let offer = source.offer(1).unwrap().unwrap();
        let arrival = now;
        source
            .change(arrival, &new.to_be_bytes(), Some(b"1"))
            .unwrap();
        now = now.after(RTT);
        grant_put(now, waiting, &mut source, &mut reader, offer, key, b"1");
        waiting = arrival;
        key = new;
    }
    let offer = source.offer(1).unwrap().unwrap();
    grant_put(
        now.after(RTT),
        waiting,
        &mut source,
        &mut reader,
        offer,
        key,
        b"1",
    );
    assert_eq!(source.offer(1), Ok(None));
    assert_eq!(reader.value().len(), usize::from(2 * BOOK_KEYS));
}

#[test]
fn a_growing_string_every_ten_ms_always_writes_the_last_fitting_value() {
    let (mut source, mut reader) = live_book(BOOK_KEYS, 1);
    let key = 0_u16.to_be_bytes();
    let mut now = NOW;
    let mut waiting = now;
    let mut string = String::from("a");
    source.change(now, &key, Some(string.as_bytes())).unwrap();
    for _ in 0..BOOK_KEYS {
        let offer = source.offer(1).unwrap().unwrap();
        assert_eq!(offer.decoded as usize, key.len() + string.len() + 1);
        assert_eq!(offer.encoded, 46 + offer.decoded);
        string.push('é');
        source.change(now, &key, Some(string.as_bytes())).unwrap();
        grant_put(
            now.after(RTT),
            waiting,
            &mut source,
            &mut reader,
            offer,
            0,
            &string.as_bytes()[..string.len() - 2],
        );
        waiting = now;
        now = now.after(RTT);
    }
    let offer = source.offer(1).unwrap().unwrap();
    grant_put(
        now.after(RTT),
        waiting,
        &mut source,
        &mut reader,
        offer,
        0,
        string.as_bytes(),
    );
    assert_eq!(source.offer(1), Ok(None));
}

// #3533/189495. Spare room lets the next edit join an outstanding
// offer. The following edit arrives while that cut is in flight.
#[test]
fn spare_room_keeps_the_reader_within_two_deltas() {
    let (mut source, mut reader) = live_book(2 * BOOK_KEYS, 32);
    let mut now = NOW;
    let mut value = vec![1];
    let growing = 0_u16.to_be_bytes();
    source.change(now, &growing, Some(&value)).unwrap();
    for key in BOOK_KEYS..2 * BOOK_KEYS {
        let base = reader.revision().unwrap();
        let offer = source.offer(1).unwrap().unwrap();
        let added = key.to_be_bytes();
        source
            .change(now.after(TRANSIT), &added, Some(b"x"))
            .unwrap();
        now = now.after(RTT);
        let record = source.poll(1).unwrap().unwrap();
        assert!(record.len() <= offer.encoded as usize);
        value.push(1);
        source.change(now, &growing, Some(&value)).unwrap();
        // Two outstanding cuts, the first frozen and the next collecting.
        assert_eq!(reader.revision(), Some(base));
        assert!(!reader.value().contains_key(&added[..]));
        assert!(
            matches!(reader.receive(now.after(TRANSIT),&record), Ok(Some(Event::Delta(edits))) if edits.len() == 2)
        );
        assert_eq!(reader.revision(), Some(base + 2));
        assert_eq!(&*reader.value()[&added[..]], b"x");
        assert_eq!(&*reader.value()[&growing[..]], &value[..value.len() - 1]);
    }
    let offer = source.offer(1).unwrap().unwrap();
    let record = source.poll(1).unwrap().unwrap();
    assert!(record.len() <= offer.encoded as usize);
    reader.receive(now.after(RTT + TRANSIT), &record).unwrap();
    assert_eq!(&*reader.value()[&growing[..]], value);
    assert_eq!(source.offer(1), Ok(None));
}

#[test]
fn all_ten_thousand_waiting_keys_get_a_turn_despite_continuous_growth() {
    let (mut source, mut reader) = live_book(BOOK_KEYS, 1);
    for i in 0..BOOK_KEYS {
        source.change(NOW, &i.to_be_bytes(), Some(b"1")).unwrap();
    }
    let first = source.offer(1).unwrap().unwrap();
    for i in 0..BOOK_KEYS {
        source
            .change(NOW.after(RTT / 2), &i.to_be_bytes(), Some(b"222"))
            .unwrap();
    }
    let mut now = NOW;
    let (mut sibling, mut peer) = pair(Settings::default());
    drain(|| sibling.poll(1).unwrap(), &mut peer);
    let transfer_time =
        |bytes: u64| Duration::from_nanos((bytes * 1_000_000_000).div_ceil(1 << 20));
    let mut previous = b"0".as_slice();
    for value in [b"1".as_slice(), b"222"] {
        let limits = source.offer(1).unwrap().unwrap();
        if now == NOW {
            assert_eq!(limits, first);
        }
        now = now.after(RTT);
        let mut blocks = 0;
        loop {
            let block = source.poll_block(1, 16 << 10).unwrap();
            blocks += 1;
            assert!(block.total <= limits.encoded as usize);
            let last = block.offset + block.bytes.len() == block.total;
            // Give each block its serialization time at one MiB/s.
            now = now.after(transfer_time(block.bytes.len() as u64));
            let result = reader.receive_block(now.after(TRANSIT), block).unwrap();
            if last {
                assert!(
                    matches!(result, Some(Event::Delta(edits)) if edits.len() == BOOK_KEYS.into())
                );
                break;
            }
            assert_eq!(result, None);
            assert!(
                reader
                    .complete()
                    .unwrap()
                    .values()
                    .all(|v| v.as_ref() == previous)
            );
            sibling.change(now, b"s", Some(&[blocks])).unwrap();
            let record = sibling.poll(1).unwrap().unwrap();
            assert!(peer.receive(now.after(TRANSIT), &record).unwrap().is_some());
        }
        assert!(blocks > 1);
        assert!(
            reader
                .complete()
                .unwrap()
                .values()
                .all(|v| v.as_ref() == value)
        );
        if previous == b"0" {
            let arrival = now.after(TRANSIT).since(NOW);
            assert_eq!(arrival, RTT + TRANSIT + transfer_time(120_037));
            assert!(arrival < Duration::from_millis(130));
        }
        previous = value;
    }
    // The second offer starts at the last write of the first delta.
    assert_eq!(
        now.after(TRANSIT).since(NOW),
        RTT * 2 + TRANSIT + transfer_time(120_037) + transfer_time(140_037)
    );
    assert_eq!(source.offer(1), Ok(None));
}

// #3533.1. Keep the last fitting replacement, even if the next one shrinks.
// A different client can still collapse everything into one turn.
#[test]
fn fitting_changes_merge_until_grant_and_overflow_stays_private() {
    let (mut source, mut reader) = pair(Settings {
        offer_spare: 1,
        ..Settings::default()
    });
    set(&mut source, 1, 10);
    drain(|| source.poll(1).unwrap(), &mut reader);
    let mut fast = Reader::new(Settings::default());
    fast.connect(NOW, 2).unwrap();
    source.subscribe(NOW, 2).unwrap();
    drain(|| source.poll(2).unwrap(), &mut fast);
    set(&mut source, 1, 11);
    let offer = source.offer(1).unwrap().unwrap();
    set(&mut source, 1, 12);
    source.change(NOW, &[1], Some(b"large")).unwrap();
    set(&mut source, 1, 13);
    source.change(NOW, &[1], Some(b"larger")).unwrap();
    assert_eq!(source.offer(1), Ok(Some(offer)));
    let record = source.poll(1).unwrap().unwrap();
    assert!(record.len() < offer.encoded as usize);
    assert_eq!(reader.receive(NOW, &record), Ok(Some(put(1))));
    check(&reader, &[(1, 12)]);
    let next = source.offer(1).unwrap().unwrap();
    assert_eq!(next.decoded, 8);
    assert_eq!(step(&mut source, &mut reader), put(1));
    assert_eq!(&*reader.value()[&[1][..]], b"larger");
    assert_eq!(drain(|| source.poll(2).unwrap(), &mut fast), [put(1)]);
    assert_eq!(reader.complete(), fast.complete());
    assert_eq!(source.offer(1), Ok(None));
}

// #3533.1. A removal frees the next slot even when an empty value
// reappears during the offer. The decoded bytes fit but the Put header cannot.
#[test]
fn a_readd_cannot_steal_the_grant_that_makes_room() {
    let (mut source, mut reader) = pair(Settings {
        offer_spare: 1,
        keys: 2,
        ..Settings::default()
    });
    set(&mut source, 1, 10);
    set(&mut source, 2, 20);
    drain(|| source.poll(1).unwrap(), &mut reader);
    remove(&mut source, 2);
    set(&mut source, 3, 30);
    remove(&mut source, 1);
    set(&mut source, 2, 21);
    assert_eq!(
        step(&mut source, &mut reader),
        delta(&[removed(1), put(2), put(3)])
    );
    remove(&mut source, 2);
    let offer = source.offer(1).unwrap().unwrap();
    assert_eq!((offer.encoded, offer.decoded), (44, 2));
    source.change(NOW, &[2], Some(b"")).unwrap();
    let record = source.poll(1).unwrap().unwrap();
    assert_eq!(record.len(), 43);
    assert_eq!(reader.receive(NOW, &record), Ok(Some(removed(2))));
    assert_eq!(step(&mut source, &mut reader), put(2));
    remove(&mut source, 2);
    source.change(NOW, &[1], Some(b"")).unwrap();
    assert_eq!(step(&mut source, &mut reader), delta(&[put(1), removed(2)]));
    assert_eq!(reader.value().len(), 2);
    assert_eq!(&*reader.value()[&[1][..]], b"");
    assert_eq!(&*reader.value()[&[3][..]], &[30]);
}

// #3533.1. An unsent addition can disappear. Spend its grant on a
// survivor if possible, otherwise advance only the record sequence.
#[test]
fn a_vanished_addition_keeps_the_grant_without_a_phantom_tick() {
    let (mut source, mut reader) = pair(Settings::default());
    assert_eq!(source.offer(1), Ok(None));
    drain(|| source.poll(1).unwrap(), &mut reader);
    source.change(NOW, &[1], Some(b"room")).unwrap();
    let offer = source.offer(1).unwrap().unwrap();
    remove(&mut source, 1);
    source.change(NOW, &[2], Some(b"more")).unwrap();
    assert_eq!(source.offer(1), Ok(Some(offer)));
    assert_eq!(step(&mut source, &mut reader), put(2));
    assert_eq!(&*reader.value()[&[2][..]], b"more");
    set(&mut source, 3, 3);
    let limits = source.offer(1).unwrap().unwrap();
    remove(&mut source, 3);
    let empty = source.poll(1).unwrap().unwrap();
    assert_eq!(empty.len(), 37);
    assert!(empty.len() <= limits.encoded as usize);
    assert_eq!(reader.receive(NOW, &empty), Ok(None));
    assert_eq!(reader.receive(NOW, &empty), Ok(None));
    assert_eq!(reader.value().len(), 1);
    assert_eq!(source.offer(1), Ok(None));
    remove(&mut source, 2);
    assert_eq!(step(&mut source, &mut reader), removed(2));
    check(&reader, &[]);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    let mut invalid = source.poll(1).unwrap().unwrap();
    invalid.truncate(16);
    invalid.extend(&empty[16..]);
    assert_eq!(
        reader.receive(NOW, &invalid),
        Err(Error::Unexpected("image delta revision"))
    );
}

// #3533.3–4. The relay still owes its grant when upstream starts over.
// Neither a later status nor another generation can change the offered value.
#[test]
fn relay_writes_the_offered_turn_before_the_freshness_boundary() {
    let (mut source, mut relay) = pair(Settings::default());
    drain(|| source.poll(1).unwrap(), &mut relay);
    relay.subscribe(NOW, 2).unwrap();
    let mut client = Reader::new(Settings::default());
    client.connect(NOW, 2).unwrap();
    drain(|| relay.poll(2).unwrap(), &mut client);
    set(&mut source, 1, 10);
    assert_eq!(step(&mut source, &mut relay), put(1));
    let offered = relay.offer(2).unwrap().unwrap();
    set(&mut source, 1, 11);
    assert_eq!(step(&mut source, &mut relay), put(1));
    source.set_stale(NOW, true);
    assert_eq!(step(&mut source, &mut relay), Event::Status(true));
    set(&mut source, 1, 12);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut relay), Event::Begin);
    assert_eq!(relay.offer(2), Ok(Some(offered)));
    let record = relay.poll(2).unwrap().unwrap();
    assert_eq!(client.receive(NOW, &record), Ok(Some(put(1))));
    check(&client, &[(1, 11)]);
    assert!(!client.stale());
    assert_eq!(
        drain(|| relay.poll(2).unwrap(), &mut client),
        [Event::Status(true)]
    );
    assert_eq!(step(&mut source, &mut relay), final_put(1));
    assert_eq!(
        drain(|| relay.poll(2).unwrap(), &mut client),
        [Event::Begin, final_put(1)]
    );
    check(&client, &[(1, 12)]);
    assert!(client.stale());
}

fn interrupted_bc() -> (Publisher, Reader) {
    let (mut source, mut reader) = pair(Settings {
        keys: 2,
        ..Settings::default()
    });
    set(&mut source, 1, 1);
    set(&mut source, 2, 2);
    drain(|| source.poll(1).unwrap(), &mut reader);
    remove(&mut source, 1);
    set(&mut source, 3, 3);
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), put(2));
    (source, reader)
}

// #3533.2. B is the first visited key, proving A left even though B and
// A both return at their old values after the interruption.
#[test]
fn a_reset_preserves_absence_before_the_first_walked_key() {
    for revision in [6_u64, 2, 3, 4, 5] {
        let (mut source, mut reader) = interrupted_bc();
        remove(&mut source, 3);
        set(&mut source, 1, 1);
        source.reload(NOW);
        assert_eq!(step(&mut source, &mut reader), Event::Begin);
        assert_eq!(step(&mut source, &mut reader), put(1));
        let mut end = source.poll(1).unwrap().unwrap();
        end[25..33].copy_from_slice(&revision.to_be_bytes());
        if revision == 6 {
            assert_eq!(reader.receive(NOW, &end), Ok(Some(final_put(2))));
            check(&reader, &[(1, 1), (2, 2)]);
        } else {
            assert_eq!(
                reader.receive(NOW, &end),
                Err(Error::Unexpected("image end"))
            );
            assert!(!reader.value().contains_key(&[2][..]));
            assert!(reader.initialising() && reader.stale());
        }
    }
}

// #3533.1, hgl_std#134 §7. The first visible live update is a real cut.
#[test]
fn a_stalled_live_book_never_exposes_a_mixed_revision() {
    let (mut source, mut reader) = pair(Settings::default());
    set(&mut source, 1, 0);
    set(&mut source, 2, 0);
    drain(|| source.poll(1).unwrap(), &mut reader);
    set(&mut source, 1, 1);
    set(&mut source, 2, 1);
    set(&mut source, 1, 2);
    step(&mut source, &mut reader);
    check(&reader, &[(1, 2), (2, 1)]);
    assert_eq!(source.poll(1), Ok(None));
}

// #3533, hgl_std#134 §7. Only a whole record advances the idle deadline.
#[test]
fn admission_refuses_a_piece_that_cannot_beat_idle() {
    for (entry_bytes, rate, size) in [(8192, 1024, 6144), (768 << 10, 128 << 10, 768 << 10)] {
        let settings = Settings {
            entry_bytes,
            bytes_per_second: rate,
            ..Settings::default()
        };
        let mut source = Publisher::new(settings);
        source.change(NOW, b"k", Some(&vec![1; size - 1])).unwrap();
        assert!(source.subscribe(NOW, 1).is_err());
    }
}

// #3533/189495. Both overflow schedules start with a grant for 80 to 81.
fn offer_at_81() -> (Publisher, Reader, hgl_net::image::Offer) {
    let (mut source, mut reader) = pair(Settings {
        offer_spare: 1,
        ..Settings::default()
    });
    for _ in 0..80 {
        set(&mut source, 1, 0);
    }
    drain(|| source.poll(1).unwrap(), &mut reader);
    assert_eq!(reader.revision(), Some(80));
    set(&mut source, 1, 1);
    let offer = source.offer(1).unwrap().unwrap();
    assert_eq!((offer.encoded, offer.decoded), (49, 3));
    (source, reader, offer)
}

// A new key at 82 overflows. Rewriting A at 83 cannot cross that cut.
#[test]
fn overflow_at_82_keeps_the_whole_offer_at_81() {
    let (mut source, mut reader, offer) = offer_at_81();
    set(&mut source, 2, 1);
    set(&mut source, 1, 2);
    assert_eq!(source.offer(1), Ok(Some(offer)));
    assert_eq!(step(&mut source, &mut reader), put(1));
    assert_eq!(reader.revision(), Some(81));
    check(&reader, &[(1, 1)]);
    assert_eq!(step(&mut source, &mut reader), delta(&[put(1), put(2)]));
    assert_eq!(reader.revision(), Some(83));
    check(&reader, &[(1, 2), (2, 1)]);
}

// #3533.1. The overflowing cycle stays together through a relay,
// even if its first edit would fit by itself.
#[test]
fn a_cycle_fits_or_waits_as_a_whole_even_through_a_relay() {
    let settings = Settings {
        offer_spare: 1,
        ..Settings::default()
    };
    let (mut source, mut relay) = pair(settings);
    set(&mut source, 1, 0);
    set(&mut source, 2, 0);
    drain(|| source.poll(1).unwrap(), &mut relay);
    let mut client = Reader::new(settings);
    relay.subscribe(NOW, 2).unwrap();
    client.connect(NOW, 2).unwrap();
    drain(|| relay.poll(2).unwrap(), &mut client);
    set(&mut source, 1, 1);
    step(&mut source, &mut relay);
    let offer = relay.offer(2).unwrap().unwrap();
    source
        .cycle(
            NOW,
            [
                (b"\x01".as_slice(), Some(b"\x02".as_slice())),
                (&[2], Some(&[1])),
            ],
        )
        .unwrap();
    assert_eq!(step(&mut source, &mut relay), delta(&[put(1), put(2)]));
    assert_eq!(relay.offer(2), Ok(Some(offer)));
    let bytes = relay.poll(2).unwrap().unwrap();
    assert_eq!(client.receive(NOW, &bytes), Ok(Some(put(1))));
    check(&client, &[(1, 1), (2, 0)]);
    assert_eq!(
        drain(|| relay.poll(2).unwrap(), &mut client),
        [delta(&[put(1), put(2)])]
    );
    check(&client, &[(1, 2), (2, 1)]);
}

// #3533/189495. With spare room both later changes can be folded in.
// Check every byte cut plus invalid bases, targets, duplicate keys and
// a missing removal after a valid first edit.
#[test]
fn a_wrong_base_or_bad_second_edit_never_applies_the_first() {
    let (mut source, _) = pair(Settings::default());
    set(&mut source, 1, 0);
    set(&mut source, 2, 0);
    let mut records = Vec::new();
    while let Some(record) = source.poll(1).unwrap() {
        records.push(record);
    }
    set(&mut source, 1, 1);
    let offered = source.offer(1).unwrap().unwrap();
    set(&mut source, 2, 1);
    set(&mut source, 1, 2);
    let record = source.poll(1).unwrap().unwrap();
    assert!(record.len() <= offered.encoded as usize);
    for (offset, byte) in [(24, 1), (32, 3), (57, 1)] {
        let mut bad = record.clone();
        bad[offset] = byte;
        let mut reader = replay(&records);
        assert!(reader.receive(NOW, &bad).is_err());
        assert!(!reader.connected() && reader.stale());
        check(&reader, &[(1, 0), (2, 0)]);
    }
    let mut bad = record[..48].to_vec();
    bad.extend([8, 0, 0, 0, 1, 9]);
    let mut reader = replay(&records);
    assert_eq!(
        reader.receive(NOW, &bad),
        Err(Error::Unexpected("missing image key"))
    );
    check(&reader, &[(1, 0), (2, 0)]);
    records.push(record);
    faults(&records);
    let reader = replay(&records);
    assert_eq!(reader.revision(), Some(5));
    check(&reader, &[(1, 2), (2, 1)]);
}

// #3533/189495. Both the offered and writing stages reserve 52 bytes.
// Growth needs 54 more. A limit of 105 forces a reset after the grant.
#[test]
fn both_live_deltas_count_against_the_binding_even_mid_write() {
    for limit in [105, 106] {
        for writing in [true, false] {
            let (mut source, mut reader) = pair(Settings {
                delta_bytes: limit,
                offer_spare: 1,
                ..Settings::default()
            });
            set(&mut source, 1, 0);
            drain(|| source.poll(1).unwrap(), &mut reader);
            set(&mut source, 1, 1);
            let offer = source.offer(1).unwrap().unwrap();
            assert_eq!(offer.encoded + offer.decoded, 52);
            if writing {
                let first = source.poll_block(1, 7).unwrap();
                assert_eq!(reader.receive_block(NOW, first), Ok(None));
                assert_eq!(source.offer(1), Ok(None));
            }
            source.change(NOW, &[1], Some(b"abc")).unwrap();
            let block = source.poll_block(1, 64).unwrap();
            assert_eq!(reader.receive_block(NOW, block), Ok(Some(put(1))));
            check(&reader, &[(1, 1)]);
            if limit == 105 {
                assert_eq!(step(&mut source, &mut reader), Event::Begin);
                assert_eq!(step(&mut source, &mut reader), final_put(1));
            } else {
                assert_eq!(step(&mut source, &mut reader), put(1));
            }
            assert_eq!(&*reader.value()[&[1][..]], b"abc");
        }
    }
}

// #3533.3. A gap or an excess length cannot expose a block prefix.
#[test]
fn live_blocks_check_coverage_and_limits_before_commit() {
    for oversize in [false, true] {
        let (mut source, mut reader) = pair(Settings::default());
        set(&mut source, 1, 0);
        drain(|| source.poll(1).unwrap(), &mut reader);
        set(&mut source, 1, 1);
        source.offer(1).unwrap().unwrap();
        let first = source.poll_block(1, 10).unwrap();
        assert_eq!(reader.receive_block(NOW, first), Ok(None));
        let mut rest = source.poll_block(1, 128).unwrap();
        if oversize {
            rest.total = usize::MAX;
        } else {
            rest.offset -= 1;
        }
        assert!(reader.receive_block(NOW, rest).is_err());
        assert!(reader.stale() && !reader.connected());
        check(&reader, &[(1, 0)]);
    }
}

// #3533, hgl_std#134 §7. At 128 KiB/s, a framed final Put of exactly
// 640 KiB hits the exclusive idle deadline. One byte less succeeds.
#[test]
fn a_piece_just_under_idle_succeeds_and_later_growth_seals_first() {
    let settings = Settings {
        bytes_per_second: 128 << 10,
        framing_bytes: 3,
        entry_bytes: 768 << 10,
        ..Settings::default()
    };
    let exact = vec![1; (640 << 10) - 42 - 3 - 1];
    let below = &exact[1..];
    let mut source = Publisher::new(settings);
    source.change(NOW, b"k", Some(&exact)).unwrap();
    assert_eq!(
        source.subscribe(NOW, 1),
        Err(Error::TooLong {
            asked: 640 << 10,
            limit: (640 << 10) - 1
        })
    );
    source.change(NOW, b"k", Some(below)).unwrap();
    source.subscribe(NOW, 1).unwrap();
    let mut reader = Reader::new(settings);
    reader.connect(NOW, 1).unwrap();
    assert_eq!(step(&mut source, &mut reader), Event::Status(false));
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    source.change(NOW, b"k", Some(&exact)).unwrap();
    let record = source.poll(1).unwrap().unwrap();
    assert_eq!(record.len() + 3, (640 << 10) - 1);
    let arrival = Time(Duration::from_nanos(
        (((640_u64 << 10) - 1) * 1_000_000_000).div_ceil(128 << 10),
    ));
    assert_eq!(reader.receive(arrival, &record), Ok(Some(final_put(b'k'))));
    assert_eq!(reader.revision(), Some(2));
    assert_eq!(reader.value()[b"k".as_slice()].len(), below.len());
    let live = source.poll(1).unwrap().unwrap();
    assert_eq!(reader.receive(at(11), &live), Ok(Some(put(b'k'))));
    assert_eq!(reader.value()[b"k".as_slice()].len(), exact.len());
}

// #3533.1 and comment 189495. A grant emptied by compaction still
// bridges the preceding change and the next change in the same stream.
#[test]
fn numbered_empty_delta_cut_lost_repeated_or_late() {
    let (mut source, _) = pair(Settings::default());
    let mut records = Vec::new();
    while let Some(record) = source.poll(1).unwrap() {
        records.push(record);
    }
    set(&mut source, 1, 10);
    records.push(source.poll(1).unwrap().unwrap());
    set(&mut source, 2, 20);
    let offer = source.offer(1).unwrap().unwrap();
    remove(&mut source, 2);
    let empty = source.poll(1).unwrap().unwrap();
    assert!(empty.len() <= offer.encoded as usize);
    let mut reader = replay(&records);
    assert_eq!(reader.revision(), Some(1));
    assert_eq!(reader.receive(NOW, &empty), Ok(None));
    assert_eq!(reader.revision(), Some(3));
    check(&reader, &[(1, 10)]);
    set(&mut source, 1, 11);
    let next = source.poll(1).unwrap().unwrap();
    let mut lost = replay(&records);
    assert_eq!(
        lost.receive(NOW, &next),
        Err(Error::Unexpected("image gap"))
    );
    check(&lost, &[(1, 10)]);
    records.extend([empty, next]);
    faults(&records);
    let complete = replay(&records);
    assert_eq!(complete.revision(), Some(4));
    check(&complete, &[(1, 11)]);
}

// #3533.2. A later visit to C accounts for the suffix implied by B.
// The interruption itself does not cost a revision.
#[test]
fn a_returning_suffix_is_counted_only_once() {
    let (mut source, mut reader) = interrupted_bc();
    source.reload(NOW);
    assert_eq!(step(&mut source, &mut reader), Event::Begin);
    assert_eq!(step(&mut source, &mut reader), put(2));
    assert_eq!(step(&mut source, &mut reader), final_put(3));
    assert_eq!(reader.revision(), Some(4));
    check(&reader, &[(2, 2), (3, 3)]);
}

// #3533/189495. A growing value closes the offer even when its
// successor shrinks to the original size before the first grant.
#[test]
fn shrink_at_83_cannot_reopen_an_offer_closed_at_81() {
    let (mut source, mut reader, offer) = offer_at_81();
    source.change(NOW, &[1], Some(b"big")).unwrap();
    set(&mut source, 1, 3);
    assert_eq!(source.offer(1), Ok(Some(offer)));
    for (revision, value) in [(81, 1), (83, 3)] {
        assert_eq!(step(&mut source, &mut reader), put(1));
        assert_eq!(reader.revision(), Some(revision));
        check(&reader, &[(1, value)]);
    }
    assert_eq!(source.poll(1), Ok(None));
}

// #3533/189495. Cancelling an addition frees its header. The remaining
// edit would fit the encoded limit (52 of 60) but needs six raw bytes.
#[test]
fn decoded_overflow_alone_closes_a_whole_cycle() {
    let (mut source, mut reader) = pair(Settings {
        offer_spare: 1,
        ..Settings::default()
    });
    set(&mut source, 1, 0);
    drain(|| source.poll(1).unwrap(), &mut reader);
    set(&mut source, 1, 1);
    set(&mut source, 2, 2);
    let offer = source.offer(1).unwrap().unwrap();
    assert_eq!((offer.encoded, offer.decoded), (60, 5));
    source
        .cycle(
            NOW,
            [(&[2][..], None), (&[1][..], Some(b"large".as_slice()))],
        )
        .unwrap();
    assert_eq!(step(&mut source, &mut reader), delta(&[put(1), put(2)]));
    assert_eq!(reader.revision(), Some(3));
    check(&reader, &[(1, 1), (2, 2)]);
    assert_eq!(step(&mut source, &mut reader), delta(&[put(1), removed(2)]));
    assert_eq!(reader.revision(), Some(5));
    assert_eq!(reader.value().len(), 1);
    assert_eq!(&*reader.value()[&[1][..]], b"large");
}

// #3533.2. A nonfinal B exhausted the prior book. Either a third
// key existed or an earlier key needed a correction.
#[test]
fn nonfinal_last_known_key_proves_progress_across_reset() {
    for revision in [4_u64, 3, 2] {
        let (mut source, mut reader) = pair(Settings {
            keys: 3,
            ..Settings::default()
        });
        set(&mut source, 1, 1);
        set(&mut source, 2, 2);
        drain(|| source.poll(1).unwrap(), &mut reader);
        if revision != 3 {
            set(&mut source, 3, 3);
        }
        source.reload(NOW);
        assert_eq!(step(&mut source, &mut reader), Event::Begin);
        assert_eq!(step(&mut source, &mut reader), put(1));
        if revision == 3 {
            set(&mut source, 1, 1);
        }
        assert_eq!(step(&mut source, &mut reader), put(2));
        remove(&mut source, 3);
        source.reload(NOW);
        assert_eq!(step(&mut source, &mut reader), Event::Begin);
        assert_eq!(step(&mut source, &mut reader), put(1));
        let mut end = source.poll(1).unwrap().unwrap();
        if revision == 2 {
            end[25..33].copy_from_slice(&revision.to_be_bytes());
            assert_eq!(
                reader.receive(NOW, &end),
                Err(Error::Unexpected("image end"))
            );
            assert!(!reader.value().contains_key(&[2][..]));
            assert!(reader.initialising() && reader.stale());
        } else {
            assert_eq!(reader.receive(NOW, &end), Ok(Some(final_put(2))));
            assert_eq!(reader.revision(), Some(revision));
        }
    }
}

// #3533, hgl_std#134 §7. Markers consume link time without adding coverage.
#[test]
fn markers_share_the_next_pieces_idle_budget() {
    for (status, reset) in [(false, true), (true, false), (true, true)] {
        for bytes in [5136_u64, 5120, 5119] {
            let markers = u64::from(status) + u64::from(reset);
            let size = bytes - markers * 17 - 42;
            let (mut source, mut reader) = pair(Settings {
                entry_bytes: 8192,
                bytes_per_second: 1024,
                ..Settings::default()
            });
            source
                .change(NOW, b"k", Some(&vec![1; size as usize - 1]))
                .unwrap();
            assert_eq!(step(&mut source, &mut reader), Event::Status(false));
            assert_eq!(step(&mut source, &mut reader), Event::Begin);
            if status {
                source.set_stale(NOW, true);
                if reset {
                    assert_eq!(step(&mut source, &mut reader), Event::Status(true));
                }
            }
            if reset {
                source.reload(NOW);
            }
            let marker = source.poll(1);
            if bytes >= 5120 {
                assert_eq!(
                    marker,
                    Err(Error::TooLong {
                        asked: bytes,
                        limit: 5119
                    })
                );
                assert!(source.poll(1).is_err());
                continue;
            }
            let arrival = |n: u64| Time(Duration::from_nanos((n * 1_000_000_000).div_ceil(1024)));
            reader
                .receive(arrival(markers * 17), &marker.unwrap().unwrap())
                .unwrap();
            assert_eq!(reader.deadline(), Some(at(5)));
            // One byte of growth would reach the deadline. Seal first.
            source
                .change(NOW, b"k", Some(&vec![2; size as usize]))
                .unwrap();
            let last = source.poll(1).unwrap().unwrap();
            assert_eq!(last.len() as u64, size + 42);
            assert_eq!(
                reader.receive(arrival(bytes), &last),
                Ok(Some(final_put(b'k')))
            );
            assert_eq!(reader.revision(), Some(1));
        }
    }
}

// #3533.1, hgl_std#134 §7. Only a matching range already retained
// by the reader can be proved to be a duplicate before completion.
#[test]
fn a_repeated_live_block_is_idempotent_before_and_after_commit() {
    for fault in ["none", "bytes", "total", "gap", "overlap"] {
        let (mut source, mut reader) = pair(Settings::default());
        drain(|| source.poll(1).unwrap(), &mut reader);
        set(&mut source, 1, 1);
        source.offer(1).unwrap().unwrap();
        let first = source.poll_block(1, 10).unwrap();
        let copy = || hgl_net::image::Block {
            bytes: first.bytes.clone(),
            ..first
        };
        assert_eq!(reader.receive_block(NOW, copy()), Ok(None));
        let mut repeat = copy();
        match fault {
            "bytes" => repeat.bytes[2] ^= 1,
            "total" => repeat.total += 1,
            "gap" => repeat.offset = 11,
            "overlap" => repeat.bytes.push(0),
            _ => {}
        }
        let result = reader.receive_block(NOW, repeat);
        if fault != "none" {
            assert_eq!(result, Err(Error::Unexpected("image block gap")));
            assert!(reader.stale() && !reader.connected());
            check(&reader, &[]);
            continue;
        }
        assert_eq!(result, Ok(None));
        let rest = source.poll_block(1, 128).unwrap();
        assert_eq!(reader.receive_block(NOW, rest), Ok(Some(put(1))));
        assert_eq!(reader.receive_block(NOW, first), Ok(None));
        check(&reader, &[(1, 1)]);
    }
}

// #3533/189495. Split every header, length, key and value. The next
// delta must use the granted cut even before the first edit is encoded.
#[test]
fn one_byte_blocks_freeze_membership_and_match_whole_records() {
    let (mut source, mut reader) = pair(Settings::default());
    source.subscribe(NOW, 2).unwrap();
    set(&mut source, 1, 1);
    drain(|| source.poll(1).unwrap(), &mut reader);
    while source.poll(2).unwrap().is_some() {}
    remove(&mut source, 1);
    source.change(NOW, b"new", Some(b"value")).unwrap();
    let mut expected = source.poll(2).unwrap().unwrap();
    expected[..8].copy_from_slice(&1_u64.to_be_bytes());
    source.offer(1).unwrap().unwrap();
    for (offset, byte) in expected.iter().enumerate() {
        let block = source.poll_block(1, 1).unwrap();
        assert_eq!(block.offset, offset);
        assert_eq!(block.bytes, [*byte]);
        if offset == 0 {
            set(&mut source, 1, 2);
            source.change(NOW, b"new", None).unwrap();
        }
        let event = reader.receive_block(NOW, block).unwrap();
        if offset + 1 < expected.len() {
            assert_eq!(event, None);
            check(&reader, &[(1, 1)]);
        } else {
            assert!(matches!(event, Some(Event::Delta(_))));
            assert_eq!(&*reader.value()[b"new".as_slice()], b"value");
        }
    }
    assert!(matches!(step(&mut source, &mut reader), Event::Delta(_)));
    check(&reader, &[(1, 2)]);
}

// #3533.2. A small piece refreshes idle before the large one. If
// deletion would skip it, seal the pair before admitting the deletion.
#[test]
fn coverage_between_a_framed_reset_and_a_large_tail_matters() {
    let settings = Settings {
        framing_bytes: 3,
        bytes_per_second: 1024,
        entry_bytes: 8192,
        ..Settings::default()
    };
    for delete in [false, true] {
        let (mut source, mut reader) = pair(settings);
        set(&mut source, 1, 1);
        source
            .change(NOW, &[2], Some(&vec![1; 5119 - 42 - 3 - 1]))
            .unwrap();
        assert_eq!(step(&mut source, &mut reader), Event::Status(false));
        for _ in 0..2 {
            source.reload(NOW);
            assert_eq!(step(&mut source, &mut reader), Event::Begin);
        }
        if delete {
            remove(&mut source, 1);
        }
        let first = source.poll(1).unwrap().unwrap();
        assert_eq!(reader.receive(at(1), &first), Ok(Some(put(1))));
        assert_eq!(reader.deadline(), Some(at(6)));
        let last = source.poll(1).unwrap().unwrap();
        assert_eq!(last.len() + 3, 5119);
        let arrival = at(1).after(Duration::from_nanos(
            (5119_u64 * 1_000_000_000).div_ceil(1024),
        ));
        assert_eq!(reader.receive(arrival, &last), Ok(Some(final_put(2))));
        assert_eq!(reader.revision(), Some(2));
        if delete {
            let after = source.poll(1).unwrap().unwrap();
            assert_eq!(reader.receive(at(6), &after), Ok(Some(removed(1))));
        }
        assert_eq!(source.poll(1), Ok(None));
    }
}
