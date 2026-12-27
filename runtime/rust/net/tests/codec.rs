//! #3531. Exercise only the public codec boundary.
use hgl_net::codec::*;

fn schema(ty: Type<'_>) -> Schema<'_> {
    Schema::new(ty, &[], Settings::default()).unwrap()
}

#[test]
fn open_compares_structure_in_declaration_order() {
    use Type::*;
    let local = schema(Struct(&[(
        "book",
        Dict(&Text, &Struct(&[("bid", I64), ("ask", I64)])),
    )]));
    let rebuilt = schema(Struct(&[(
        "book",
        Dict(&Text, &Struct(&[("bid", I64), ("ask", I64)])),
    )]));
    assert_eq!(local.descriptor(rebuilt.fingerprint()), None);
    for (fields, path, other) in [
        (&[("price", I64), ("ask", I64)][..], "bid", "price"),
        (&[("ask", I64), ("bid", I64)], "bid", "ask"),
        (&[("bid", F64), ("ask", I64)], "bid", "f64"),
        (&[("bid", I64)], "ask", "<missing>"),
        (
            &[("bid", I64), ("ask", I64), ("size", Optional(&I64))],
            "size",
            "optional",
        ),
    ] {
        let row = Struct(fields);
        let book = Dict(&Text, &row);
        let root = [("book", book)];
        let peer = schema(Struct(&root));
        let bytes = peer.descriptor(local.fingerprint()).unwrap();
        let diff = local.compare(bytes).unwrap().unwrap();
        assert_eq!(diff.path, format!("$.book.value.{path}"));
        assert!(diff.remote.contains(other));
        assert!(diff.local.contains("i64") || diff.local == "<missing>");
    }
}

#[test]
fn qualified_identity_is_checked_at_open_only() {
    // #3614, hgl_std#127 (190475, 190556). Hold fields and codec fixed.
    use Type::*;
    const FIELDS: &[(&str, Type<'_>)] = &[("ticks", I64)];
    let price = |module, name| QualifiedStruct {
        module,
        name,
        fields: FIELDS,
    };
    let local = price("shop.fx", "Price");
    for (other, expected) in [
        (price("shop.fx", "Price"), None),
        (price("market", "Price"), Some("market.Price")),
        (price("shop.fx", "Delay"), Some("shop.fx.Delay")),
        (Struct(FIELDS), Some("struct()")),
    ] {
        for custom in [false, true] {
            let left = [(local, &Ticks("ticks", 1) as &dyn Codec)];
            let right = [(other, &Ticks("ticks", 1) as &dyn Codec)];
            let a = Schema::new(
                Optional(&local),
                if custom { &left } else { &[] },
                Settings::default(),
            )
            .unwrap();
            let b = Schema::new(
                Optional(&other),
                if custom { &right } else { &[] },
                Settings::default(),
            )
            .unwrap();
            if let Some(expected) = expected {
                let diff = a
                    .compare(b.descriptor(a.fingerprint()).unwrap())
                    .unwrap()
                    .unwrap();
                assert_eq!(diff.path, "$.item");
                assert!(diff.local.contains("shop.fx.Price"));
                assert!(diff.remote.contains(expected));
            } else {
                assert_eq!(a.fingerprint(), b.fingerprint());
                assert_eq!(a.compare(b.descriptor([0; 8]).unwrap()), Ok(None));
            }
        }
    }
    let extended = schema(QualifiedStruct {
        module: "shop.fx",
        name: "Price",
        fields: &[("ticks", I64), ("ask", Optional(&I64))],
    });
    let s = schema(local);
    for (a, b) in [(&s, &extended), (&extended, &s)] {
        let diff = a
            .compare(b.descriptor(a.fingerprint()).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(diff.path, "$.ask");
        assert!([diff.local.as_str(), diff.remote.as_str()].contains(&"<missing>"));
    }
    for bad in [
        price("", "Price"),
        price("shop", ""),
        price("shop", "fx.Price"),
        price("shop.", "Price"),
    ] {
        assert!(Schema::new(bad, &[], Settings::default()).is_err());
    }
    for mode in [Mode::Value, Mode::Delta] {
        let value = fields([V::Int(7)]);
        assert_eq!(
            encode(&s, mode, value.clone(), 1),
            encode(&schema(Struct(FIELDS)), mode, value.clone(), 1)
        );
        every_block(&s, mode, value);
    }
}

#[test]
fn optional_mismatch_survives_an_incomplete_payload_row() {
    // hgl_std#134 §5, #3634. The item supplies the name, not the path.
    use Type::*;
    let required = schema(I64);
    let optional = schema(Optional(&QualifiedStruct {
        module: "shop.fx",
        name: "Price",
        fields: &[],
    }));
    let bytes = optional.descriptor(required.fingerprint()).unwrap();
    let diff = required.compare(bytes).unwrap().unwrap();
    assert_eq!(diff.path, "$");
    assert!(diff.remote.contains("shop.fx.Price"));

    // Cut inside the qualified name, after the complete optional row.
    let cut = bytes.windows(5).position(|s| s == b"Price").unwrap();
    let partial = required.compare(&bytes[..cut]).unwrap().unwrap();
    assert_eq!(partial.path, diff.path);
    assert_eq!(partial.local, diff.local);
    assert_eq!(partial.remote, "$ optional() [hgl/2]");
}

#[test]
fn canonical_fingerprints_and_bounded_fallback() {
    for (ty, expected) in [
        (Type::Bool, 0x7543_44f8_f6f4_b7ec_u64),
        (Type::Text, 0xf4a1_4dec_943f_4897),
        (Type::I64, 0xb274_cbde_d9b1_72b8),
    ] {
        let s = schema(ty);
        assert_eq!(s.fingerprint(), expected.to_be_bytes());
        let bytes = s.descriptor([0; 8]).unwrap();
        assert_eq!(s.compare(bytes), Ok(None));
        for cut in 0..bytes.len() {
            assert!(s.compare(&bytes[..cut]).is_err());
        }
        assert!(s.compare(&[1, 255, 255, 255, 255]).is_err());
        assert!(s.compare(&bytes.repeat(2)).is_err());
    }
}

#[test]
fn keys_and_members_must_be_nonnullable_and_stable() {
    use Type::*;
    // TYPE-14 excludes directly nullable keys. TYPE-1 excludes f64 at any depth.
    for key in [
        Optional(&Bool),
        F64,
        Struct(&[("px", F64)]),
        List(1, &Optional(&F64)),
        Dict(&Bool, &F64),
    ] {
        for ty in [Set(&key), Dict(&key, &Bool)] {
            assert!(Schema::new(ty, &[], Settings::default()).is_err(), "{ty:?}");
        }
        schema(Dict(&Bool, &key));
    }
    schema(Set(&Struct(&[("flag", Optional(&Bool))])));
}

use Change::{Add, AddDelta, Change as Update, Remove};
use hgl_net::Error;
use std::{any::Any, cell::RefCell, rc::Rc};

// Test adapter. Share immutable subtrees so a write pins a handle, not a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
enum V {
    Bool(bool),
    Int(i64),
    Bits(u64),
    Case(u32),
    Text(Rc<str>),
    Bytes(Rc<[u8]>),
    Slots(Rc<Vec<Entry<u32, V>>>),
    Map(Rc<Vec<Entry<V, V>>>),
    Live(Rc<RefCell<Book>>),
    Price(i64),
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Book {
    rows: Vec<Entry<V, V>>,
    selected: Vec<Entry<V, V>>,
    done: Vec<V>,
}

fn successor(rows: &[Entry<V, V>], after: Option<&V>) -> Option<Entry<V, V>> {
    rows.iter()
        .find(|e| match (after, &e.key) {
            (None, _) => true,
            (Some(V::Price(a)), V::Price(b)) => (*a as u32) < (*b as u32),
            (Some(V::Int(a)), V::Int(b)) => (*a as u64) < (*b as u64),
            (Some(V::Text(a)), V::Text(b)) => (a.len(), a) < (b.len(), b),
            _ => panic!("unexpected test key"),
        })
        .cloned()
}

impl Source for V {
    fn scalar(&self) -> Result<Scalar<'_>, Error> {
        Ok(match self {
            Self::Bool(b) => Scalar::Bool(*b),
            Self::Int(i) => Scalar::I64(*i),
            Self::Bits(bits) => Scalar::F64(f64::from_bits(*bits)),
            Self::Text(t) => Scalar::Text(t),
            Self::Bytes(b) => Scalar::Bytes(b),
            Self::Case(tag) => Scalar::Case(*tag),
            _ => return Err(Error::Malformed("leaf")),
        })
    }

    fn slot(&self, from: u32) -> Result<Option<Entry<u32, Self>>, Error> {
        let Self::Slots(slots) = self else {
            return Err(Error::Malformed("slots"));
        };
        Ok(slots.iter().find(|e| e.key >= from).cloned())
    }

    fn next(&self, after: Option<&Self>) -> Result<Option<Entry<Self, Self>>, Error> {
        match self {
            Self::Map(rows) => Ok(successor(rows, after)),
            Self::Live(book) => {
                let mut b = book.borrow_mut();
                let entry = successor(&b.rows, after);
                if let Some(e) = &entry {
                    b.selected.push(e.clone());
                }
                Ok(entry)
            }
            _ => Err(Error::Malformed("map")),
        }
    }

    fn completed(&self, key: &Self) {
        if let Self::Live(book) = self {
            book.borrow_mut().done.push(key.clone());
        }
    }

    fn custom(&self) -> Result<&dyn Any, Error> {
        let Self::Price(ticks) = self else {
            return Err(Error::Malformed("price"));
        };
        Ok(ticks)
    }
}

fn entry<K>(key: K, change: Change, payload: Option<V>) -> Entry<K, V> {
    Entry {
        key,
        change,
        payload,
    }
}
fn row(i: i64, value: V) -> Entry<V, V> {
    entry(V::Int(i), Add, Some(value))
}
fn fields(values: impl IntoIterator<Item = V>) -> V {
    V::Slots(Rc::new(
        values
            .into_iter()
            .enumerate()
            .map(|(i, v)| entry(i as u32, Add, Some(v)))
            .collect(),
    ))
}

// Independent reconstruction from the public event stream, including
// keys, sparse slot indices, removals and exact floating point bits.
enum Build {
    Leaf(Option<V>),
    String(bool, Vec<u8>),
    Slots(Vec<Entry<u32, V>>),
    Map(Vec<Entry<V, V>>, Option<Change>),
}

#[derive(Default)]
struct Tree {
    stack: Vec<Build>,
    result: Option<V>,
}

impl Target for Tree {
    fn event(&mut self, event: Event<'_>) -> Result<(), Error> {
        match event {
            Event::Begin(ty, _) => self.stack.push(match ty {
                Type::Struct(_)
                | Type::QualifiedStruct { .. }
                | Type::List(..)
                | Type::Optional(_) => Build::Slots(vec![]),
                Type::Set(_) | Type::Dict(..) => Build::Map(vec![], None),
                Type::Text | Type::Bytes => Build::String(ty == Type::Text, vec![]),
                _ => Build::Leaf(None),
            }),
            Event::End => {
                let value = match self.stack.pop().unwrap() {
                    Build::Leaf(v) => v.unwrap(),
                    Build::String(true, b) => V::Text(String::from_utf8(b).unwrap().into()),
                    Build::String(false, b) => V::Bytes(b.into()),
                    Build::Slots(entries) => V::Slots(Rc::new(entries)),
                    Build::Map(entries, None) => V::Map(Rc::new(entries)),
                    Build::Map(_, Some(_)) => panic!("missing key"),
                };
                match self.stack.last_mut() {
                    None => self.result = Some(value),
                    Some(Build::Slots(slots)) => slots.last_mut().unwrap().payload = Some(value),
                    Some(Build::Map(rows, change)) => {
                        if let Some(c) = change.take() {
                            rows.push(entry(value, c, None));
                        } else {
                            rows.last_mut().unwrap().payload = Some(value);
                        }
                    }
                    _ => panic!("unexpected child"),
                }
            }
            other => match (self.stack.last_mut().unwrap(), other) {
                (Build::Slots(slots), Event::Slot(i, c)) => slots.push(entry(i, c, None)),
                (Build::Map(_, tag), Event::Entry(c)) => *tag = Some(c),
                (Build::String(_, bytes), Event::Chunk(part)) => bytes.extend_from_slice(part),
                (Build::Leaf(slot), Event::Scalar(leaf)) => {
                    *slot = Some(match leaf {
                        Scalar::I64(i) => V::Int(i),
                        Scalar::Bool(b) => V::Bool(b),
                        Scalar::F64(v) => V::Bits(v.to_bits()),
                        Scalar::Case(i) => V::Case(i),
                        _ => panic!("unexpected leaf"),
                    })
                }
                (slot, Event::Custom(v)) => {
                    *slot = Build::Leaf(Some(V::Price(*v.downcast_ref().unwrap())))
                }
                _ => panic!("unexpected event"),
            },
        }
        Ok(())
    }
}

fn encode(s: &Schema<'_>, mode: Mode, v: V, block: usize) -> Vec<u8> {
    let mut w = Writer::new(s);
    match mode {
        Mode::Value => w.start(v),
        Mode::Delta => w.take_delta(&mut Some(v)).unwrap(),
    }
    drain(&mut w, block, || {})
}

fn drain(w: &mut Writer<'_, V>, block: usize, mut between: impl FnMut()) -> Vec<u8> {
    let mut bytes = vec![];
    let mut out = vec![0; block];
    loop {
        let p = w.write(&mut out).unwrap();
        assert!(p.used > 0);
        bytes.extend_from_slice(&out[..p.used]);
        if p.done {
            return bytes;
        }
        assert_eq!(p.used, block);
        between();
    }
}

fn decode(s: &Schema<'_>, mode: Mode, bytes: &[u8], chunk: usize) -> V {
    let mut tree = Tree::default();
    let mut r = Reader::new(s, mode);
    for part in bytes.chunks(chunk) {
        let p = r.read(part, &mut tree).unwrap();
        assert_eq!(p.used, part.len());
        assert_eq!(p.done, tree.result.is_some());
    }
    r.finish().unwrap();
    tree.result.unwrap()
}

fn every_block(s: &Schema<'_>, mode: Mode, value: V) {
    // #3614. Factor 1 before the first write, including custom codecs.
    let bound = s.encoded_len(mode, value.clone()).unwrap();
    let expected = encode(s, mode, value.clone(), 16 * 1024);
    for n in 1..=300 {
        let bytes = encode(s, mode, value.clone(), n);
        assert_eq!(bytes.len(), bound, "block {n}");
        assert_eq!(bytes, expected);
        assert_eq!(decode(s, mode, &bytes, 301 - n), value);
    }
}

fn nested(i: i64) -> V {
    V::Map(Rc::new(vec![
        row(i, V::Text("🌱α".repeat(3000).into())),
        row(i + 1, V::Text("".into())),
    ]))
}

#[test]
fn dictionaries_of_long_text_are_independent_of_both_block_sizes() {
    let s = schema(Type::Dict(&Type::I64, &Type::Dict(&Type::I64, &Type::Text)));
    every_block(
        &s,
        Mode::Value,
        V::Map(Rc::new(vec![row(2, nested(10)), row(3, nested(20))])),
    );
}

#[test]
fn all_shapes_and_nested_changes_preserve_bits_and_membership() {
    use Type::*;
    let s = schema(Struct(&[
        ("flags", Set(&Text)),
        ("px", List(3, &F64)),
        ("id", I64),
        ("valid", Bool),
        ("note", Optional(&Bytes)),
        ("empty", Optional(&I64)),
        ("case", Enum(&["x", "y"])),
    ]));
    let flags = V::Map(Rc::new(vec![
        entry(V::Text("a".into()), Add, None),
        entry(V::Text("bb".into()), Add, None),
    ]));
    every_block(
        &s,
        Mode::Value,
        fields([
            flags,
            fields([
                V::Bits(0x7ff0_0000_0000_0001),
                V::Bits(1 << 63),
                V::Bits(u64::MAX),
            ]),
            V::Int(i64::MIN),
            V::Bool(false),
            fields([V::Bytes([0, 255].into())]),
            fields([]),
            V::Case(1),
        ]),
    );
    let delta = V::Slots(Rc::new(vec![
        entry(
            0,
            Update,
            Some(V::Map(Rc::new(vec![
                entry(V::Text("a".into()), Remove, None),
                entry(V::Text("z".into()), Add, None),
            ]))),
        ),
        entry(
            1,
            Update,
            Some(V::Slots(Rc::new(vec![entry(2, Update, Some(V::Bits(77)))]))),
        ),
        entry(
            4,
            Update,
            Some(V::Slots(Rc::new(vec![entry(0, Remove, None)]))),
        ),
        entry(5, Add, Some(fields([V::Int(-1)]))),
    ]));
    every_block(&s, Mode::Delta, delta);
    assert_eq!(
        encode(&schema(I64), Mode::Value, V::Int(i64::MIN), 1),
        [128, 0, 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn edits_on_both_sides_of_a_live_key_and_the_next_frozen_delta() {
    let s = schema(Type::Dict(&Type::I64, &Type::Dict(&Type::I64, &Type::Text)));
    let first = row(2, nested(1));
    let old = row(4, nested(2));
    let ahead = row(3, nested(3));
    let changed = row(4, nested(4));
    let behind = row(1, nested(5));
    let last = row(4, nested(6));
    for block in 1..=300 {
        let live = Rc::new(RefCell::new(Book {
            rows: vec![first.clone(), old.clone()],
            ..Book::default()
        }));
        let mut writer = Writer::new(&s);
        writer.start(V::Live(live.clone()));
        let bytes = drain(&mut writer, block, || {
            let mut b = live.borrow_mut();
            // Delete the active key and insert on both sides during its
            // body. Updating 4 before selection changes its initial value.
            if b.rows[0].key == first.key {
                assert!(b.done.is_empty());
                b.rows = vec![behind.clone(), ahead.clone(), changed.clone()];
            } else if b.selected.len() == 3 && b.rows[2] != last {
                assert_eq!(b.done, [V::Int(2), V::Int(3)]);
                b.rows[2] = last.clone();
            }
        });
        let b = live.borrow();
        assert_eq!(b.selected, [first.clone(), ahead.clone(), changed.clone()]);
        assert_eq!(b.done, [V::Int(2), V::Int(3), V::Int(4)]);
        let V::Map(image) = decode(&s, Mode::Value, &bytes, 301 - block) else {
            panic!()
        };
        assert_eq!(**image, b.selected);
        let batch = V::Map(Rc::new(vec![
            behind.clone(),
            entry(V::Int(2), Remove, None),
        ]));
        let mut pending = Some(batch.clone());
        writer.take_delta(&mut pending).unwrap();
        assert!(pending.is_none());
        let bytes = drain(&mut writer, block, || {
            if pending.is_none() {
                // A change to a nested dictionary in the next batch.
                pending = Some(V::Map(Rc::new(vec![entry(
                    V::Int(4),
                    Update,
                    Some(V::Map(Rc::new(vec![
                        entry(V::Int(4), Remove, None),
                        entry(V::Int(5), Remove, None),
                        row(6, V::Text("🌱α".repeat(3000).into())),
                        row(7, V::Text("".into())),
                    ]))),
                )])));
            }
        });
        let frozen = decode(&s, Mode::Delta, &bytes, 37);
        assert_eq!(frozen, batch);
        writer.take_delta(&mut pending).unwrap();
        let next = decode(&s, Mode::Delta, &drain(&mut writer, block, || {}), 31);
        let mut applied = V::Map(image);
        apply(&mut applied, frozen);
        apply(&mut applied, next);
        assert_eq!(applied, V::Map(Rc::new(b.rows.clone())));
    }
}

#[test]
fn a_new_key_can_start_with_bid_and_gain_ask_later() {
    use Type::*;
    // TYPE-16c, END-3, END-5. Only the child that became valid is present.
    let s = schema(Dict(&I64, &Struct(&[("bid", I64), ("ask", I64)])));
    let mut book = V::Map(Rc::new(vec![]));
    let bid = V::Int(100);
    let ask = V::Int(103);
    for (change, index, price, expected) in [
        (AddDelta, 0, bid.clone(), fields([bid.clone()])),
        (Update, 1, ask.clone(), fields([bid, ask])),
    ] {
        let quote = V::Slots(Rc::new(vec![entry(index, Add, Some(price))]));
        let delta = V::Map(Rc::new(vec![entry(V::Int(7), change, Some(quote))]));
        every_block(&s, Mode::Delta, delta.clone());
        let bytes = encode(&s, Mode::Delta, delta, 1);
        apply(&mut book, decode(&s, Mode::Delta, &bytes, 1));
        assert_eq!(book, V::Map(Rc::new(vec![row(7, expected)])));
    }
}

fn apply(target: &mut V, delta: V) {
    // The quote test adds previously absent fields in declaration order.
    if let (V::Slots(slots), V::Slots(changes)) = (&mut *target, &delta) {
        for e in changes.iter() {
            assert_eq!((e.key as usize, e.change), (slots.len(), Add));
            Rc::make_mut(slots).push(e.clone());
        }
        return;
    }
    let (V::Map(rows), V::Map(changes)) = (target, delta) else {
        panic!()
    };
    let rows = Rc::make_mut(rows);
    for e in changes.iter() {
        let i = rows.iter().position(|r| r.key == e.key);
        match e.change {
            Add | AddDelta => {
                assert!(i.is_none());
                let value = e.payload.clone().unwrap();
                let value = if e.change == AddDelta {
                    let mut quote = fields([]);
                    apply(&mut quote, value);
                    quote
                } else {
                    value
                };
                rows.push(entry(e.key.clone(), Add, Some(value)));
                rows.sort_by_key(|r| match r.key {
                    V::Int(i) => i,
                    _ => panic!(),
                });
            }
            Remove => {
                rows.remove(i.unwrap());
            }
            Update => apply(
                rows[i.unwrap()].payload.as_mut().unwrap(),
                e.payload.clone().unwrap(),
            ),
        }
    }
}

#[derive(Default)]
struct Counter {
    bytes: usize,
    custom: usize,
}
impl Target for Counter {
    fn event(&mut self, event: Event<'_>) -> Result<(), Error> {
        match event {
            Event::Chunk(bytes) => self.bytes += bytes.len(),
            Event::Custom(_) => self.custom += 1,
            _ => {}
        }
        Ok(())
    }
}

#[test]
fn no_allocation_in_either_direction_after_setup() {
    let s = schema(Type::Dict(&Type::I64, &Type::Dict(&Type::I64, &Type::Text)));
    let value = V::Map(Rc::new(vec![row(1, nested(2)), row(2, nested(3))]));
    let mut writer = Writer::new(&s);
    let mut reader = Reader::new(&s, Mode::Value);
    let mut target = Counter::default();
    let mut block = [0; 257];
    let ((), calls) = hgl_alloc_count::allocations(|| {
        for mode in [Mode::Value, Mode::Delta].into_iter().cycle().take(32) {
            let bound = s.encoded_len(mode, value.clone()).unwrap();
            let mut sent = 0;
            match mode {
                Mode::Value => writer.start(value.clone()),
                Mode::Delta => writer.take_delta(&mut Some(value.clone())).unwrap(),
            }
            reader.reset(mode);
            loop {
                let p = writer.write(&mut block).unwrap();
                sent += p.used;
                assert_eq!(reader.read(&block[..p.used], &mut target), Ok(p));
                if p.done {
                    break;
                }
            }
            reader.finish().unwrap();
            assert_eq!(sent, bound);
        }
    });
    assert_eq!(target.bytes, 32 * 36_000);
    assert_eq!(calls, 0);
}

// A program codec. Signed ticks occupy four bytes, with a distinct delta
// representation to make accidental dispatch to write observable.
struct Ticks(&'static str, u32);

impl Ticks {
    fn emit(
        value: &dyn Any,
        state: &mut [u8],
        out: &mut [u8],
        mask: i32,
    ) -> Result<Progress, Error> {
        let ticks = *value
            .downcast_ref::<i64>()
            .ok_or(Error::Malformed("price"))?;
        let bits = i32::try_from(ticks).map_err(|_| Error::Malformed("price"))? ^ mask;
        let pos = state.first_mut().ok_or(Error::Short)?;
        let bytes = bits.to_be_bytes();
        let rest = &bytes[*pos as usize..];
        let used = rest.len().min(out.len());
        out[..used].copy_from_slice(&rest[..used]);
        *pos += used as u8;
        Ok(Progress {
            used,
            done: *pos == 4,
        })
    }
}

impl Codec for Ticks {
    fn name(&self) -> &str {
        self.0
    }
    fn format(&self) -> u32 {
        self.1
    }
    fn encoded_len(&self, _: Mode, _: &dyn Any) -> Result<Option<usize>, Error> {
        Ok(Some(4))
    }
    fn write(&self, value: &dyn Any, state: &mut [u8], out: &mut [u8]) -> Result<Progress, Error> {
        Self::emit(value, state, out, 0)
    }
    fn delta(&self, value: &dyn Any, state: &mut [u8], out: &mut [u8]) -> Result<Progress, Error> {
        Self::emit(value, state, out, -1)
    }
    fn read(
        &self,
        mode: Mode,
        state: &mut [u8],
        input: &[u8],
        target: &mut dyn Target,
    ) -> Result<Progress, Error> {
        let (pos, buf) = state.split_first_mut().ok_or(Error::Short)?;
        let buf = buf.first_chunk_mut::<4>().ok_or(Error::Short)?;
        let rest = &mut buf[*pos as usize..];
        let used = rest.len().min(input.len());
        rest[..used].copy_from_slice(&input[..used]);
        *pos += used as u8;
        if *pos == 4 {
            let bits = i32::from_be_bytes(*buf);
            let ticks = i64::from(if mode == Mode::Delta { !bits } else { bits });
            target.event(Event::Custom(&ticks))?;
        }
        Ok(Progress {
            used,
            done: *pos == 4,
        })
    }
}

#[test]
fn price_at_root_in_composites_and_as_a_default_override() {
    use Type::*;
    const PRICE: Type<'static> = Named("Price");
    let table = [(PRICE, &Ticks("ticks", 1) as &dyn Codec)];
    let price = V::Price(-19);
    let root = Schema::new(PRICE, &table, Settings::default()).unwrap();
    assert_eq!(
        encode(&root, Mode::Value, price.clone(), 1),
        (-19_i32).to_be_bytes()
    );
    assert_eq!(
        encode(&root, Mode::Delta, price.clone(), 1),
        18_i32.to_be_bytes()
    );
    for mode in [Mode::Value, Mode::Delta] {
        every_block(&root, mode, price.clone());
    }
    for (ty, value) in [
        (Struct(&[("bid", PRICE)]), fields([price.clone()])),
        (
            Dict(&I64, &PRICE),
            V::Map(Rc::new(vec![row(1, price.clone()), row(2, V::Price(31))])),
        ),
        (List(2, &PRICE), fields([price.clone(), price.clone()])),
        (Optional(&PRICE), fields([price.clone()])),
        (
            Set(&PRICE),
            V::Map(Rc::new(vec![entry(price.clone(), Add, None)])),
        ),
    ] {
        let s = Schema::new(ty, &table, Settings::default()).unwrap();
        every_block(&s, Mode::Value, value);
    }
    let alt = [(I64, &Ticks("ticks", 1) as &dyn Codec)];
    let s = Schema::new(I64, &alt, Settings::default()).unwrap();
    every_block(&s, Mode::Value, price);
    assert_ne!(s.fingerprint(), schema(I64).fingerprint());
}

#[test]
fn price_changes_use_masked_ticks_and_adds_use_whole_ticks() {
    use Type::*;
    const PRICE: Type<'static> = Named("Price");
    let table = [(PRICE, &Ticks("ticks", 1) as &dyn Codec)];
    let ty = Struct(&[("bid", PRICE), ("book", Dict(&I64, &PRICE))]);
    let s = Schema::new(ty, &table, Settings::default()).unwrap();
    let book = V::Map(Rc::new(vec![
        entry(V::Int(1), Update, Some(V::Price(-19))),
        row(2, V::Price(31)),
    ]));
    let delta = V::Slots(Rc::new(vec![
        entry(0, Update, Some(V::Price(-2))),
        entry(1, Update, Some(book)),
    ]));
    let expected = [
        2, 0, 0, 0, 0, 0, 0, 0, 1, // changed bid, !-2
        2, 0, 0, 0, 1, // changed book
        2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 18, // changed key 1, !-19
        1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 31, // added key 2, unmasked
        0, 0,
    ];
    assert_eq!(encode(&s, Mode::Delta, delta.clone(), 1), expected);
    every_block(&s, Mode::Delta, delta);
}

#[test]
fn formats_names_and_enum_cases_are_part_of_the_descriptor() {
    use Type::*;
    let ty = Struct(&[("book", Dict(&Text, &I64))]);
    let local = Schema::new(ty, &[(I64, &Ticks("ticks", 1))], Settings::default()).unwrap();
    for codec in [Ticks("ticks", 2), Ticks("cents", 1)] {
        let table = [(I64, &codec as &dyn Codec)];
        let peer = Schema::new(ty, &table, Settings::default()).unwrap();
        let diff = local
            .compare(peer.descriptor(local.fingerprint()).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(diff.path, "$.book.value");
        assert!(diff.local.contains("ticks/1"));
        assert!(
            diff.remote
                .contains(&format!("{}/{}", codec.name(), codec.format()))
        );
    }
    let a = schema(Enum(&["bid", "ask"]));
    let b = schema(Enum(&["bid", "offer"]));
    let diff = a
        .compare(b.descriptor(a.fingerprint()).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(diff.path, "$.ask");
    assert!(diff.remote.contains("offer"));
    assert!(Schema::new(Named("unknown"), &[], Settings::default()).is_err());
}

#[test]
fn peers_must_understand_initial_child_deltas() {
    use Type::*;
    for ty in [
        Dict(&I64, &Bool),
        Struct(&[("bid", Bool)]),
        List(1, &Bool),
        Optional(&Bool),
    ] {
        let s = schema(ty);
        // The old peer has the same root row up to its format number.
        let mut old = s.descriptor([0; 8]).unwrap().to_vec();
        let at = old.windows(3).position(|name| name == b"hgl").unwrap() + 3;
        assert_eq!(&old[at..at + 4], &2_u32.to_be_bytes());
        old[at..at + 4].copy_from_slice(&1_u32.to_be_bytes());
        let diff = s.compare(&old).unwrap().unwrap();
        assert_eq!(diff.path, "$");
        assert!(diff.remote.contains("hgl/1"));
    }
}

struct Broken(usize);
impl Codec for Broken {
    fn name(&self) -> &str {
        "broken"
    }
    fn format(&self) -> u32 {
        1
    }
    fn write(&self, _: &dyn Any, _: &mut [u8], out: &mut [u8]) -> Result<Progress, Error> {
        // Exercise a real indexing violation as well as a bogus report.
        if self.0 == usize::MAX {
            out[out.len()] = 1;
        }
        Ok(Progress {
            used: self.0,
            done: false,
        })
    }
    fn read(&self, _: Mode, _: &mut [u8], _: &[u8], _: &mut dyn Target) -> Result<Progress, Error> {
        Ok(Progress {
            used: self.0,
            done: false,
        })
    }
}

#[test]
fn stall_short_fill_and_overrun_are_terminal_errors() {
    for used in [0, 1, 3, usize::MAX] {
        let broken = Broken(used);
        let table = [(Type::I64, &broken as &dyn Codec)];
        let s = Schema::new(Type::I64, &table, Settings::default()).unwrap();
        assert_eq!(
            s.encoded_len(Mode::Value, V::Price(42)),
            Err(Error::Malformed("missing codec size"))
        );
        let mut w = Writer::new(&s);
        w.start(V::Price(42));
        let mut r = Reader::new(&s, Mode::Value);
        let error = Err(Error::Malformed("codec progress"));
        let mut guarded = [0x5a; 3];
        let result = w.write(&mut guarded[..2]);
        if used == usize::MAX {
            assert_eq!(result, Err(Error::Malformed("codec panic")));
        } else {
            assert_eq!(result, error);
        }
        assert_eq!(guarded[2], 0x5a);
        let failure = r.read(&[0; 2], &mut Counter::default()).unwrap_err();
        assert_eq!(failure.offset, 0);
        assert_eq!(failure.cause, Error::Malformed("codec progress"));
        assert!(r.finish().is_err());
        assert!(w.write(&mut [0; 3]).is_err());
    }
}

#[test]
fn size_metadata_is_checked_before_and_during_writes() {
    // #3614. Deliberately give the writer one byte too few or too many.
    struct SizedTicks(usize);
    impl Codec for SizedTicks {
        fn name(&self) -> &str {
            "sized"
        }
        fn format(&self) -> u32 {
            1
        }
        fn encoded_len(&self, mode: Mode, _: &dyn Any) -> Result<Option<usize>, Error> {
            Ok(Some(if mode == Mode::Delta { self.0 } else { 4 }))
        }
        fn write(
            &self,
            value: &dyn Any,
            state: &mut [u8],
            out: &mut [u8],
        ) -> Result<Progress, Error> {
            Ticks::emit(value, state, out, 0)
        }
        fn read(
            &self,
            _: Mode,
            _: &mut [u8],
            _: &[u8],
            _: &mut dyn Target,
        ) -> Result<Progress, Error> {
            unreachable!()
        }
    }
    for n in [0, 3, 5, usize::MAX] {
        let codec = SizedTicks(n);
        let table = [(Type::I64, &codec as &dyn Codec)];
        let s = Schema::new(Type::I64, &table, Settings::default()).unwrap();
        assert_eq!(s.encoded_len(Mode::Value, V::Price(42)), Ok(4));
        let size = s.encoded_len(Mode::Delta, V::Price(42));
        if n == usize::MAX {
            assert!(matches!(size, Err(Error::TooLong { .. })));
            continue;
        }
        if n == 0 {
            assert_eq!(size, Err(Error::Malformed("codec size")));
        } else {
            assert_eq!(size, Ok(n));
        }
        for split in 1..=5 {
            let mut writer = Writer::new(&s);
            writer.take_delta(&mut Some(V::Price(42))).unwrap();
            let mut bytes = [0x55; 6];
            let result = writer
                .write(&mut bytes[..split])
                .and_then(|p| writer.write(&mut bytes[p.used..]));
            assert_eq!(result, Err(Error::Malformed("codec size")));
            assert_eq!(bytes[n], 0x55);
        }
    }
}

#[test]
fn one_block_errors_keep_their_locations_after_the_reader_is_dropped() {
    // #3614. A caller can retain just the error from a temporary reader.
    let s = schema(Type::List(2, &Type::Bool));
    let reject = |bytes: &[u8]| {
        Reader::new(&s, Mode::Value)
            .read(bytes, &mut Counter::default())
            .unwrap_err()
    };
    let first = reject(&[1, 2, 1, 0, 0]);
    let second = reject(&[1, 0, 1, 2, 0]);
    assert_ne!(first, second);
    assert_eq!(first.cause, second.cause);
    assert_eq!((first.offset, second.offset), (1, 3));
}

#[test]
fn rejected_bytes_have_absolute_offsets_at_every_split() {
    // #3614. Same Malformed("bool"), distinct locations even in a single read.
    use Type::*;
    for (ty, bytes, expected, offset) in [
        (
            List(2, &Bool),
            &[1, 2, 1, 0, 0][..],
            Error::Malformed("bool"),
            1,
        ),
        (
            List(2, &Bool),
            &[1, 0, 1, 2, 0],
            Error::Malformed("bool"),
            3,
        ),
        (
            List(2, &Bool),
            &[1, 0, 7],
            Error::Malformed("entry marker"),
            2,
        ),
        (Bool, &[1, 1], Error::Malformed("trailing bytes"), 1),
        (
            List(1, &Enum(&["a"])),
            &[1, 0, 0, 0, 2],
            Error::Malformed("enum case"),
            1,
        ),
        (
            Text,
            &[0, 0, 0, 5, 0xe2, 0x82, 0xac, 0xc3, 0],
            Error::Malformed("text"),
            7,
        ),
        (
            Text,
            &[0, 0, 0, 3, b'a', 0xf0, 0x9f],
            Error::Malformed("text"),
            5,
        ),
        (I64, &[0, 1], Error::Short, 2),
        (I64, &[], Error::Short, 0),
    ] {
        let s = schema(ty);
        let mut r = Reader::new(&s, Mode::Value);
        for split in 0..=bytes.len() {
            r.reset(Mode::Value);
            assert_eq!(r.error_offset(), None);
            let mut target = Counter::default();
            let result = r
                .read(&bytes[..split], &mut target)
                .and_then(|_| r.read(&bytes[split..], &mut target))
                .and_then(|_| r.finish());
            let failure = result.unwrap_err();
            assert_eq!(failure.cause, expected);
            assert_eq!(failure.offset, offset, "{ty:?} at split {split}");
            assert!(r.finish().is_err());
            assert!(r.read(&[], &mut target).is_err());
            assert_eq!(r.error_offset(), Some(offset), "{ty:?} at split {split}");
        }
    }
}

fn check(s: &Schema<'_>, mode: Mode, bytes: &[u8], chunk: usize) -> Result<(), Error> {
    let mut r = Reader::new(s, mode);
    let mut target = Counter::default();
    for part in bytes.chunks(chunk) {
        r.read(part, &mut target)?;
    }
    r.finish().map_err(Error::from)
}

#[test]
fn matching_fingerprint_never_waives_validation() {
    use Type::*;
    for (ty, mode, bad) in [
        (Bool, Mode::Value, &[2][..]),
        (Text, Mode::Value, &[0, 0, 0, 2, 0xf0, 0x9f]),
        (Text, Mode::Delta, &[0, 0, 0, 3, 0xed, 0xa0, 0x80]),
        (Bytes, Mode::Value, &[255; 4]),
        (Enum(&["a"]), Mode::Value, &[0, 0, 0, 1]),
        (Optional(&Bool), Mode::Value, &[3, 0]),
        (Optional(&Bool), Mode::Value, &[1, 1, 1, 1, 0]),
        (List(2, &Bool), Mode::Value, &[1, 1, 0]),
        (List(2, &Bool), Mode::Delta, &[3, 0, 0, 0, 2, 0]),
        (
            Struct(&[("a", Bool)]),
            Mode::Delta,
            &[3, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0],
        ),
        (Set(&Bool), Mode::Value, &[1, 1, 1, 0, 0]),
        (Set(&Bool), Mode::Delta, &[2, 1, 0]),
        (Set(&Bool), Mode::Delta, &[4, 1, 0]),
        (Dict(&Bool, &Bool), Mode::Value, &[4, 1, 1, 0]),
        (Dict(&Bool, &Bool), Mode::Value, &[1, 1, 1, 1, 1, 0, 0]),
        (Dict(&Bool, &Bool), Mode::Delta, &[3, 0, 1, 0, 1, 0]),
    ] {
        let s = schema(ty);
        assert!(s.descriptor(s.fingerprint()).is_none());
        for n in 1..=bad.len() {
            assert!(check(&s, mode, bad, n).is_err(), "{ty:?} {n}");
        }
    }
}

#[test]
fn limits_apply_before_untrusted_lengths_can_grow_state() {
    use Type::*;
    let small = Settings {
        entries: 1,
        depth: 2,
        key_bytes: 5,
        value_bytes: 3,
        message_bytes: 9,
        ..Settings::default()
    };
    assert!(Schema::new(List(1, &Optional(&Text)), &[], small).is_err());
    assert!(Schema::new(List(2, &Bool), &[], small).is_err());
    assert!(
        Schema::new(
            Text,
            &[],
            Settings {
                descriptor_bytes: 2,
                ..small
            }
        )
        .is_err()
    );
    let s = Schema::new(Set(&Text), &[], small).unwrap();
    let set = |text: &str| V::Map(Rc::new(vec![entry(V::Text(text.into()), Add, None)]));
    assert_eq!(s.encoded_len(Mode::Value, set("a")), Ok(7));
    assert_eq!(
        s.encoded_len(Mode::Value, set("ab")),
        Err(Error::TooLong { asked: 6, limit: 5 })
    );
    assert_eq!(
        s.encoded_len(Mode::Value, set("abcd")),
        Err(Error::TooLong { asked: 4, limit: 3 })
    );
    let tiny = Schema::new(
        Set(&Text),
        &[],
        Settings {
            message_bytes: 6,
            ..small
        },
    )
    .unwrap();
    assert_eq!(
        tiny.encoded_len(Mode::Value, set("a")),
        Err(Error::TooLong { asked: 7, limit: 6 })
    );
    for (bytes, asked, limit) in [
        (&[1, 0, 0, 0, 2, 1, 2, 0][..], 6, 5),
        (&[1, 0, 0, 0, 0, 1], 2, 1),
        (&[1, 0, 0, 0, 4], 4, 3),
        (&[0; 10], 10, 9),
    ] {
        assert_eq!(
            check(&s, Mode::Value, bytes, bytes.len()),
            Err(Error::TooLong { asked, limit })
        );
    }
    assert!(check(&s, Mode::Value, &[1, 0, 0, 0, 1, b'a', 0], 1).is_ok());
    let mut w = Writer::new(&s);
    w.start(V::Map(Rc::new(vec![entry(
        V::Text("ab".into()),
        Add,
        None,
    )])));
    assert!(matches!(
        w.write(&mut [0; 10]),
        Err(Error::TooLong { limit: 5, .. })
    ));
    w.start(V::Map(Rc::new(vec![])));
    assert_eq!(
        w.write(&mut [0; 1]),
        Ok(Progress {
            used: 1,
            done: true
        })
    );
}

fn rejects_before_delivery(s: &Schema<'_>, bytes: &[u8], asked: u64, limit: u64) {
    for split in 0..=bytes.len() {
        let mut reader = Reader::new(s, Mode::Value);
        let mut target = Counter::default();
        let result = reader
            .read(&bytes[..split], &mut target)
            .and_then(|_| reader.read(&bytes[split..], &mut target));
        assert_eq!(
            result.unwrap_err().cause,
            Error::TooLong { asked, limit },
            "split {split}"
        );
        assert_eq!((target.bytes, target.custom), (0, 0), "split {split}");
        assert!(reader.finish().is_err());
    }
}

#[test]
fn declared_key_bodies_must_fit_every_open_key_before_delivery() {
    use Type::*;
    let settings = Settings {
        key_bytes: 5,
        ..Settings::default()
    };
    let s = Schema::new(Set(&Text), &[], settings).unwrap();
    let bytes = [1, 0, 0, 0, 2, 1, 2, 0];
    rejects_before_delivery(&s, &bytes, 6, 5);
    rejects_before_delivery(&s, &bytes[..5], 6, 5);
    // The inner bytes fit exactly, but the outer key includes the inner marker.
    let s = Schema::new(Set(&Set(&Bytes)), &[], settings).unwrap();
    rejects_before_delivery(&s, &[1, 1, 0, 0, 0, 1, 42, 0, 0], 6, 5);
}

#[test]
fn custom_key_reads_stop_at_the_outer_key_budget() {
    use Type::*;
    const PRICE: Type<'static> = Named("Price");
    let table = [(PRICE, &Ticks("ticks", 1) as &dyn Codec)];
    let ty = Set(&Set(&PRICE));
    let bytes = [1, 1, 0, 0, 0, 42, 0, 0];
    for key_bytes in [0, 1, 4] {
        let settings = Settings {
            key_bytes,
            ..Settings::default()
        };
        let s = Schema::new(ty, &table, settings).unwrap();
        rejects_before_delivery(&s, &bytes, key_bytes as u64 + 1, key_bytes as u64);
    }
    let settings = Settings {
        key_bytes: 4,
        ..Settings::default()
    };
    let s = Schema::new(Dict(&PRICE, &Bool), &table, settings).unwrap();
    let mut reader = Reader::new(&s, Mode::Value);
    let mut target = Counter::default();
    reader.read(&[1, 0, 0, 0, 42, 1, 0], &mut target).unwrap();
    reader.finish().unwrap();
    assert_eq!(target.custom, 1);
}

// The virtual schedule advances only on a supplied block. A complete
// replay is another message to this layer. Identity and ordering belong
// to the caller. Within a message reject every incomplete or excess tail.
#[test]
fn seeded_schedules_cuts_loss_replay_and_late_bytes() {
    let s = schema(Type::Dict(&Type::I64, &Type::Optional(&Type::Text)));
    let mut reader = Reader::new(&s, Mode::Value);
    let mut writer = Writer::new(&s);
    let mut seed = 3531_u64;
    let mut step = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        1 + (seed >> 32) as usize % 17
    };
    for round in 0..1024 {
        let mode = if round % 2 == 0 {
            Mode::Value
        } else {
            Mode::Delta
        };
        let v = V::Map(Rc::new(vec![
            row(round, fields([V::Text("€".repeat(step()).into())])),
            row(round + 1, fields([])),
        ]));
        // #3614. Check the same bound with nonuniform output blocks.
        let bound = s.encoded_len(mode, v.clone()).unwrap();
        let bytes = encode(&s, mode, v.clone(), 16384);
        let mut out = [0; 17];
        match mode {
            Mode::Value => writer.start(v.clone()),
            Mode::Delta => writer.take_delta(&mut Some(v.clone())).unwrap(),
        }
        let mut sent = 0;
        loop {
            let n = step();
            let p = writer.write(&mut out[..n]).unwrap();
            assert!(p.done || p.used == n);
            assert_eq!(&out[..p.used], &bytes[sent..sent + p.used]);
            sent += p.used;
            assert!(sent <= bound);
            if p.done {
                break;
            }
        }
        assert_eq!(sent, bytes.len());
        assert_eq!(sent, bound);
        // Every possible cut, including a wholly lost message.
        for cut in 0..bytes.len() {
            reader.reset(mode);
            reader.read(&bytes[..cut], &mut Counter::default()).unwrap();
            assert_eq!(reader.error_offset(), None);
            assert_eq!(reader.finish().unwrap_err().cause, Error::Short);
            assert_eq!(reader.error_offset(), Some(cut));
        }
        for _ in 0..2 {
            reader.reset(mode);
            let mut tree = Tree::default();
            let mut rest = bytes.as_slice();
            while !rest.is_empty() {
                let (chunk, tail) = rest.split_at(step().min(rest.len()));
                reader.read(&[], &mut tree).unwrap();
                reader.read(chunk, &mut tree).unwrap();
                rest = tail;
            }
            reader.finish().unwrap();
            assert_eq!(tree.result.as_ref(), Some(&v));
            assert!(
                reader
                    .read(&bytes[round as usize % bytes.len()..], &mut tree)
                    .is_err()
            );
            assert!(reader.finish().is_err());
        }
    }
}

#[test]
fn malformed_or_reordered_fragments_never_escape_the_grammar() {
    use Type::*;
    // With only bool keys and values every possible legal spelling is
    // small. Generate an independent language for the acceptance oracle.
    let s = schema(Dict(&Bool, &Bool));
    let mut legal = vec![vec![0]];
    for k in 0..=1 {
        for v in 0..=1 {
            legal.push(vec![1, k, v, 0]);
            legal.push(vec![1, 0, k, 1, 1, v, 0]);
        }
    }
    for message in &legal {
        for i in 0..message.len() {
            // Remove one byte, repeat it or deliver it later at any position.
            let mut damaged = message.clone();
            let b = damaged.remove(i);
            assert!(check(&s, Mode::Value, &damaged, 1).is_err());
            for j in i..=damaged.len() {
                let mut late = damaged.clone();
                late.insert(j, b);
                assert_eq!(
                    check(&s, Mode::Value, &late, 1).is_ok(),
                    legal.contains(&late)
                );
                late.insert(j, b);
                assert!(check(&s, Mode::Value, &late, 1).is_err());
            }
        }
    }
}

#[test]
fn exact_key_boundary_and_restarts_do_not_lose_a_batch() {
    let s = schema(Type::Dict(&Type::I64, &Type::Bool));
    let live = Rc::new(RefCell::new(Book {
        rows: vec![row(1, V::Bool(false)), row(2, V::Bool(false))],
        ..Book::default()
    }));
    let mut w = Writer::new(&s);
    w.start(V::Live(live.clone()));
    let mut first = [0; 10];
    assert_eq!(
        w.write(&mut first),
        Ok(Progress {
            used: 10,
            done: false
        })
    );
    assert_eq!(live.borrow().done, [V::Int(1)]);
    assert_eq!(live.borrow().selected.len(), 1);
    live.borrow_mut().rows[1] = row(2, V::Bool(true));

    let mut pending = Some(V::Map(Rc::new(vec![entry(V::Int(1), Remove, None)])));
    assert!(w.take_delta(&mut pending).is_err());
    assert!(pending.is_some());
    let rest = drain(&mut w, 1, || {});
    assert_eq!(rest[9], 1);
    w.take_delta(&mut pending).unwrap();

    let mut r = Reader::new(&s, Mode::Value);
    let mut target = Counter::default();
    r.read(&first, &mut target).unwrap();
    assert_eq!(r.finish().unwrap_err().cause, Error::Short);
    assert!(r.read(&rest, &mut target).is_err());
    r.reset(Mode::Delta);
    r.read(&drain(&mut w, 1, || {}), &mut target).unwrap();
    r.finish().unwrap();
}

#[test]
fn independently_written_descriptor_has_no_release_metadata() {
    // Root label, kind, detail, codec name, byte format, end of children.
    let peer = b"\x01\0\0\0\x01$\0\0\0\x04bool\0\0\0\0\0\0\0\x03hgl\0\0\0\x01\0";
    let local = schema(Type::Bool);
    assert_eq!(local.compare(peer), Ok(None));
    assert_eq!(local.descriptor([0; 8]), Some(peer.as_slice()));
}
