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
