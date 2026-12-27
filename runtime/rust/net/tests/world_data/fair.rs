//! #3530.3, #3531. Run the codec directly in each granted turn, with
//! credit for a whole value. Only eligible channels have a fairness bound.
use super::pipe::{PAYLOAD, Pipe};
use hgl_net::{
    Error, SessionId, Time, codec,
    mux::{Event, Fill},
};
use std::rc::Rc;

#[derive(Clone)]
struct Blob(Rc<[u8]>);

impl codec::Source for Blob {
    fn scalar(&self) -> Result<codec::Scalar<'_>, Error> {
        Ok(codec::Scalar::Bytes(&self.0))
    }
}

#[derive(Default)]
struct Output(Vec<u8>);

impl codec::Target for Output {
    fn event(&mut self, event: codec::Event<'_>) -> Result<(), Error> {
        if let codec::Event::Chunk(part) = event {
            self.0.extend_from_slice(part);
        }
        Ok(())
    }
}

pub(super) fn race(bulk: usize, size: usize, cuts: &[usize]) {
    let now = Time::default();
    let mut pipe = Pipe::new(SessionId(1), true, 4096);
    let mut back = Pipe::new(SessionId(1), false, 4096);
    let ids = pipe.open(&mut back, now, bulk + 2, false);
    let schema = codec::Schema::new(codec::Type::Bytes, &[], codec::Settings::default()).unwrap();
    let mut sources = Vec::new();
    let mut writers = Vec::new();
    let mut readers = Vec::new();
    for (i, &id) in ids.iter().enumerate() {
        let len = if i < bulk { size } else { i + 1 };
        let blob = Blob((0..len).map(|n| (n + i) as u8).collect());
        let mut writer = codec::Writer::new(&schema);
        writer.start(blob.clone());
        sources.push(blob);
        writers.push(writer);
        readers.push((
            codec::Reader::new(&schema, codec::Mode::Value),
            Output::default(),
        ));
        if i < bulk {
            pipe.mux.ready(now, id).unwrap();
        }
    }

    let mut sent = vec![0; ids.len()];
    let mut complete = vec![false; ids.len()];
    let mut waiting = 0;
    // Fill the bounded queue, stop the carrier, then introduce two small
    // values behind the frozen prefix. Finish even if every read stalls.
    for (turn, limit) in std::iter::once(0)
        .chain(cuts.iter().copied())
        .chain([usize::MAX; 64])
        .enumerate()
    {
        if turn == 1 {
            assert!(sent[..bulk].iter().any(|&n| n > 0));
            for &id in &ids[bulk..] {
                pipe.mux.ready(now, id).unwrap();
            }
        }
        pipe.submit(now, |id, out| {
            let i = ids.iter().position(|&c| c == id).unwrap();
            let p = writers[i].write(out).unwrap();
            assert_eq!(p.used, PAYLOAD.min(sources[i].0.len() + 4 - sent[i]));
            sent[i] += p.used;
            let shares = &sent[..bulk];
            assert!(shares.iter().max().unwrap() - shares.iter().min().unwrap() <= PAYLOAD);
            if turn > 0 && i < bulk && sent[bulk..].contains(&0) {
                waiting += 1;
                assert!(waiting <= bulk, "small message missed its turn");
            }
            Fill {
                written: p.used,
                more: !p.done,
            }
        });
        for record in pipe.read(now, limit) {
            let Event::Data(id, data) = back.mux.receive(now, &record).unwrap() else {
                unreachable!()
            };
            let i = ids.iter().position(|&c| c == id).unwrap();
            assert!(!complete[i]);
            let (reader, output) = &mut readers[i];
            if reader.read(data, output).unwrap().done {
                reader.finish().unwrap();
                assert_eq!(output.0, &*sources[i].0);
                if i >= bulk {
                    assert!(!complete[..bulk].contains(&true));
                    assert!(readers[..bulk].iter().any(|(_, bytes)| !bytes.0.is_empty()));
                }
                complete[i] = true;
            }
            back.mux.taken(now, id, data.len()).unwrap();
        }
        if pipe.idle() && complete.iter().all(|&done| done) {
            return;
        }
    }
    panic!("incomplete value after 64 full drains");
}
