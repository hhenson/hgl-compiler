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

use Change::{Add, Change as Update, Remove};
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
                Type::Struct(_) | Type::List(..) | Type::Optional(_) => Build::Slots(vec![]),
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
    let expected = encode(s, mode, value.clone(), 16 * 1024);
    for n in 1..=300 {
        let bytes = encode(s, mode, value.clone(), n);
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

fn apply(target: &mut V, delta: V) {
    let (V::Map(rows), V::Map(changes)) = (target, delta) else {
        panic!()
    };
    let rows = Rc::make_mut(rows);
    for e in changes.iter() {
        let i = rows.iter().position(|r| r.key == e.key);
        match e.change {
            Add => {
                assert!(i.is_none());
                rows.push(e.clone());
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
