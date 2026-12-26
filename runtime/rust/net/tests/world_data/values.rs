//! #3531. A selection is a pair of prices. A cycle changes one or both
//! slots. The image uses individual integer keys and whole integer values.
use hgl_net::codec::{self, Change, Entry, Event, Mode, Scalar, Schema, Type};
use hgl_net::{Error, feed::Bytes};

pub(super) type Prices = [i64; 2];

#[derive(Clone, Copy)]
enum Value {
    Pair(Prices, u8, Change),
    Number(i64),
}

impl codec::Source for Value {
    fn scalar(&self) -> Result<Scalar<'_>, Error> {
        let Self::Number(n) = self else {
            unreachable!()
        };
        Ok(Scalar::I64(*n))
    }

    fn slot(&self, from: u32) -> Result<Option<Entry<u32, Self>>, Error> {
        let Self::Pair(prices, mask, change) = self else {
            unreachable!()
        };
        Ok((from..2).find(|i| mask & (1 << i) != 0).map(|key| Entry {
            key,
            change: *change,
            payload: Some(Self::Number(prices[key as usize])),
        }))
    }
}

fn schema(pair: bool) -> Schema<'static> {
    let ty = if pair {
        Type::List(2, &Type::I64)
    } else {
        Type::I64
    };
    Schema::new(
        ty,
        &[],
        codec::Settings {
            depth: 2,
            ..Default::default()
        },
    )
    .unwrap()
}

fn encode(value: Value) -> Bytes {
    let schema = schema(matches!(value, Value::Pair(..)));
    let mut writer = codec::Writer::new(&schema);
    if matches!(value, Value::Pair(_, _, Change::Change)) {
        writer.take_delta(&mut Some(value)).unwrap();
    } else {
        writer.start(value);
    }
    let mut bytes = [0; 32];
    let progress = writer.write(&mut bytes).unwrap();
    assert!(progress.done);
    bytes[..progress.used].into()
}

pub(super) fn number(n: i64) -> Bytes {
    encode(Value::Number(n))
}
pub(super) fn sample(prices: Prices) -> Bytes {
    encode(Value::Pair(prices, 3, Change::Add))
}
pub(super) fn change(prices: Prices, mask: u8) -> Bytes {
    encode(Value::Pair(prices, mask, Change::Change))
}

#[derive(Default)]
struct Fields {
    slot: usize,
    values: [Option<i64>; 2],
}

impl codec::Target for Fields {
    fn event(&mut self, event: Event<'_>) -> Result<(), Error> {
        match event {
            Event::Slot(index, _) => self.slot = index as usize,
            Event::Scalar(Scalar::I64(n)) => self.values[self.slot] = Some(n),
            Event::Begin(..) | Event::End => {}
            _ => return Err(Error::Malformed("price")),
        }
        Ok(())
    }
}

fn decode(bytes: &[u8], pair: bool, mode: Mode) -> Result<[Option<i64>; 2], Error> {
    let schema = schema(pair);
    let mut reader = codec::Reader::new(&schema, mode);
    let mut target = Fields::default();
    let progress = reader.read(bytes, &mut target)?;
    assert_eq!(progress.used, bytes.len());
    reader.finish()?;
    Ok(target.values)
}

pub(super) fn integer(bytes: &[u8]) -> i64 {
    decode(bytes, false, Mode::Value).unwrap()[0].unwrap()
}

pub(super) fn prices(bytes: &[u8]) -> Prices {
    decode(bytes, true, Mode::Value)
        .unwrap()
        .map(Option::unwrap)
}

pub(super) fn apply(previous: &Bytes, delta: &Bytes) -> Result<Bytes, Error> {
    let mut next = prices(previous);
    for (field, value) in next.iter_mut().zip(decode(delta, true, Mode::Delta)?) {
        if let Some(value) = value {
            *field = value;
        }
    }
    Ok(sample(next))
}
