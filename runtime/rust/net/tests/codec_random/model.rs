//! Seeded test data and an independent whole-message encoder for #3610.
//! Only the Source adapter is used by the production writer.

use hgl_net::Error;
use hgl_net::codec::*;
use std::any::Any;

pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn bits(&mut self) -> u64 {
        // SplitMix64 also disperses neighbouring seeds on their first draw.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.bits() as usize % limit
    }

    // Each Type borrows its children. Run the test while those children
    // are still on the stack, including the left child of a binary type.
    pub(super) fn with_type(
        &mut self,
        depth: usize,
        in_key: bool,
        visit: &mut dyn FnMut(&mut Self, Type<'_>),
    ) {
        use Type::*;
        let kind = self.below(if depth == 1 { 7 } else { 12 });
        let leaf = [
            Bool,
            I64,
            if in_key { I64 } else { F64 },
            Text,
            Bytes,
            Enum(&["a", "b", "c"]),
            CHOICE,
        ];
        if let Some(&ty) = leaf.get(kind) {
            return visit(self, ty);
        }
        // TYPE-1 excludes f64 throughout keys. TYPE-14 excludes a
        // directly nullable key, but optional fields in a key are fine.
        let keyed = kind >= 10;
        self.with_type(depth - 1, in_key || keyed, &mut |rng, left| {
            let left = if keyed && matches!(left, Optional(_)) {
                Text
            } else {
                left
            };
            match kind {
                7 => visit(rng, Optional(&left)),
                8 => {
                    let n = 1 + rng.below(3) as u32;
                    visit(rng, List(n, &left));
                }
                10 => visit(rng, Set(&left)),
                _ => rng.with_type(depth - 1, in_key, &mut |rng, right| {
                    if keyed {
                        visit(rng, Dict(&left, &right));
                    } else {
                        let fields = &[("first", left), ("second", right)];
                        let row = if rng.below(2) == 0 {
                            Struct(fields)
                        } else {
                            QualifiedStruct {
                                module: "shop.fx",
                                name: "Pair",
                                fields,
                            }
                        };
                        visit(rng, row);
                    }
                }),
            }
        });
    }

    fn change(&mut self, mode: Mode, set: bool) -> Change {
        use hgl_net::codec::Change::*;
        match mode {
            Mode::Value => Add,
            Mode::Delta if set => [Add, Remove][self.below(2)],
            Mode::Delta => [Add, Change, Remove, AddDelta][self.below(4)],
        }
    }

    fn payload<'a>(&mut self, ty: Type<'a>, change: Change) -> Option<Value<'a>> {
        // TYPE-16c, END-3, END-5. A newly added child can itself be sparse.
        match change {
            Change::Add => Some(self.value(ty, Mode::Value)),
            Change::Remove => None,
            Change::Change | Change::AddDelta => Some(self.value(ty, Mode::Delta)),
        }
    }

    pub(super) fn value<'a>(&mut self, ty: Type<'a>, mode: Mode) -> Value<'a> {
        use Type::*;
        let data = match ty {
            Bool => Data::Bool(self.below(2) == 1),
            I64 => Data::Int(self.bits() as i64),
            F64 => Data::Bits(self.bits()),
            Enum(tags) => Data::Case(self.below(tags.len()) as u32),
            Named(_) => Data::Choice(if self.below(2) == 0 {
                Choice::Flag(self.below(2) == 1)
            } else {
                Choice::Number(self.bits() as i64)
            }),
            Text => Data::Text(
                (0..self.below(6))
                    .map(|_| ['a', '\0', 'é', '€', '🌱'][self.below(5)])
                    .collect(),
            ),
            Bytes => Data::Bytes((0..self.below(12)).map(|_| self.bits() as u8).collect()),
            Set(k) | Dict(k, _) => {
                let mut entries = Vec::new();
                for _ in 0..self.below(4) {
                    let key = self.value(*k, Mode::Value);
                    let change = self.change(mode, matches!(ty, Set(_)));
                    let payload = match ty {
                        Dict(_, v) => self.payload(*v, change),
                        _ => None,
                    };
                    entries.push(Entry {
                        key,
                        change,
                        payload,
                    });
                }
                entries.sort_by_cached_key(|e| e.key.bytes());
                entries.dedup_by_key(|e| e.key.bytes());
                Data::Map(entries)
            }
            _ => {
                let mut slots = Vec::new();
                let mut slot = |index, child| {
                    if mode == Mode::Value || self.below(3) != 0 {
                        let change = self.change(mode, false);
                        slots.push(Entry {
                            key: index,
                            change,
                            payload: self.payload(child, change),
                        });
                    }
                };
                match ty {
                    Struct(fields) | QualifiedStruct { fields, .. } => {
                        for (i, &(_, child)) in fields.iter().enumerate() {
                            slot(i as u32, child);
                        }
                    }
                    List(n, child) => {
                        for i in 0..n {
                            slot(i, *child);
                        }
                    }
                    Optional(child) => slot(0, *child),
                    _ => unreachable!(),
                }
                if matches!(ty, Optional(_)) && mode == Mode::Value && self.below(3) == 0 {
                    slots.clear();
                }
                Data::Slots(slots)
            }
        };
        Value { ty, mode, data }
    }
}

pub(super) struct Value<'a> {
    ty: Type<'a>,
    mode: Mode,
    data: Data<'a>,
}

enum Data<'a> {
    Bool(bool),
    Int(i64),
    Bits(u64),
    Case(u32),
    Text(String),
    Bytes(Vec<u8>),
    Choice(Choice),
    Slots(Vec<Entry<u32, Value<'a>>>),
    Map(Vec<Entry<Value<'a>, Value<'a>>>),
}

impl Source for &Value<'_> {
    fn scalar(&self) -> Result<Scalar<'_>, Error> {
        Ok(match &self.data {
            Data::Bool(b) => Scalar::Bool(*b),
            Data::Int(i) => Scalar::I64(*i),
            Data::Bits(b) => Scalar::F64(f64::from_bits(*b)),
            Data::Case(i) => Scalar::Case(*i),
            Data::Text(s) => Scalar::Text(s),
            Data::Bytes(b) => Scalar::Bytes(b),
            _ => unreachable!(),
        })
    }

    fn custom(&self) -> Result<&dyn Any, Error> {
        let Data::Choice(c) = &self.data else {
            unreachable!()
        };
        Ok(c)
    }

    fn slot(&self, from: u32) -> Result<Option<Entry<u32, Self>>, Error> {
        let Data::Slots(slots) = &self.data else {
            unreachable!()
        };
        Ok(slots.iter().find(|e| e.key >= from).map(|e| Entry {
            key: e.key,
            change: e.change,
            payload: e.payload.as_ref(),
        }))
    }

    fn next(&self, after: Option<&Self>) -> Result<Option<Entry<Self, Self>>, Error> {
        let Data::Map(entries) = &self.data else {
            unreachable!()
        };
        // The writer returns the exact handle it pinned at the previous step.
        let i = after.map_or(0, |key| {
            1 + entries
                .iter()
                .position(|e| std::ptr::eq(&e.key, *key))
                .unwrap()
        });
        Ok(entries.get(i).map(|e| Entry {
            key: &e.key,
            change: e.change,
            payload: e.payload.as_ref(),
        }))
    }
}

impl<'a> Value<'a> {
    pub(super) fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.plain(&mut out);
        out
    }

    pub(super) fn plain(&self, out: &mut Vec<u8>) {
        match &self.data {
            Data::Bool(b) => out.push(u8::from(*b)),
            Data::Int(i) => out.extend(i.to_be_bytes()),
            Data::Bits(b) => out.extend(b.to_be_bytes()),
            Data::Case(i) => out.extend(i.to_be_bytes()),
            Data::Text(s) => {
                out.extend((s.len() as u32).to_be_bytes());
                out.extend_from_slice(s.as_bytes());
            }
            Data::Bytes(b) => {
                out.extend((b.len() as u32).to_be_bytes());
                out.extend_from_slice(b);
            }
            Data::Choice(Choice::Flag(b)) => out.extend([0, u8::from(*b)]),
            Data::Choice(Choice::Number(i)) => {
                out.push(1);
                out.extend(i.to_be_bytes());
            }
            Data::Slots(slots) => {
                for e in slots {
                    out.push(e.change as u8);
                    if self.mode == Mode::Delta {
                        out.extend(e.key.to_be_bytes());
                    }
                    if let Some(child) = &e.payload {
                        child.plain(out);
                    }
                }
                out.push(0);
            }
            Data::Map(entries) => {
                for e in entries {
                    out.push(e.change as u8);
                    e.key.plain(out);
                    if let Some(child) = &e.payload {
                        child.plain(out);
                    }
                }
                out.push(0);
            }
        }
    }

    // Compare the complete typed traversal, including the modes of nested
    // changes. A string has one expected chunk, however many arrive.
    pub(super) fn events(&'a self, out: &mut Vec<Event<'a>>) {
        out.push(Event::Begin(self.ty, self.mode));
        match &self.data {
            Data::Slots(slots) => {
                for e in slots {
                    out.push(Event::Slot(e.key, e.change));
                    if let Some(child) = &e.payload {
                        child.events(out);
                    }
                }
            }
            Data::Map(entries) => {
                for e in entries {
                    out.push(Event::Entry(e.change));
                    e.key.events(out);
                    if let Some(child) = &e.payload {
                        child.events(out);
                    }
                }
            }
            Data::Choice(c) => out.push(Event::Custom(c)),
            Data::Text(s) => {
                if !s.is_empty() {
                    out.push(Event::Chunk(s.as_bytes()));
                }
            }
            Data::Bytes(b) => {
                if !b.is_empty() {
                    out.push(Event::Chunk(b));
                }
            }
            Data::Bool(b) => out.push(Event::Scalar(Scalar::Bool(*b))),
            Data::Int(i) => out.push(Event::Scalar(Scalar::I64(*i))),
            Data::Bits(b) => out.push(Event::Scalar(Scalar::F64(f64::from_bits(*b)))),
            Data::Case(i) => out.push(Event::Scalar(Scalar::Case(*i))),
        }
        out.push(Event::End);
    }
}

pub(super) struct Expect<'a>(pub(super) &'a [Event<'a>], pub(super) usize);

impl Target for Expect<'_> {
    fn event(&mut self, got: Event<'_>) -> Result<(), Error> {
        use Event::*;
        use hgl_net::codec::Scalar as S;
        let (want, rest) = self.0.split_first().expect("extra event");
        match (want, got) {
            (Begin(a, m), Begin(b, n)) => assert_eq!((*a, *m), (b, n)),
            (Slot(i, c), Slot(j, d)) => assert_eq!((*i, *c), (j, d)),
            (Entry(a), Entry(b)) => assert_eq!(*a, b),
            (Scalar(S::Bool(a)), Scalar(S::Bool(b))) => assert_eq!(*a, b),
            (Scalar(S::I64(a)), Scalar(S::I64(b))) => assert_eq!(*a, b),
            (Scalar(S::F64(a)), Scalar(S::F64(b))) => assert_eq!(a.to_bits(), b.to_bits()),
            (Scalar(S::Case(a)), Scalar(S::Case(b))) => assert_eq!(*a, b),
            (Custom(a), Custom(b)) => assert_eq!(
                a.downcast_ref::<Choice>().unwrap(),
                b.downcast_ref::<Choice>().unwrap()
            ),
            (Chunk(all), Chunk(part)) => {
                assert!(!part.is_empty());
                assert_eq!(&all[self.1..self.1 + part.len()], part);
                self.1 += part.len();
                if self.1 < all.len() {
                    return Ok(());
                }
                self.1 = 0;
            }
            (End, End) => (),
            (want, got) => panic!("expected {want:?}, got {got:?}"),
        }
        self.0 = rest;
        Ok(())
    }
}

// #3531 has enum tags but no built-in payload variant. Exercise one
// through the same extension point available to an application.
pub(super) const CHOICE: Type<'static> = Type::Named("shop.Choice");
pub(super) const TABLE: &[(Type<'static>, &dyn Codec)] = &[(CHOICE, &Tagged("shop.tag", 1))];

#[derive(Debug, PartialEq)]
enum Choice {
    Flag(bool),
    Number(i64),
}

pub(super) struct Tagged(pub(super) &'static str, pub(super) u32);

impl Codec for Tagged {
    fn name(&self) -> &str {
        self.0
    }
    fn format(&self) -> u32 {
        self.1
    }

    fn encoded_len(&self, _: Mode, value: &dyn Any) -> Result<Option<usize>, Error> {
        Ok(Some(match value.downcast_ref::<Choice>().unwrap() {
            Choice::Flag(_) => 2,
            Choice::Number(_) => 9,
        }))
    }

    fn write(&self, value: &dyn Any, state: &mut [u8], out: &mut [u8]) -> Result<Progress, Error> {
        let mut bytes = [0; 9];
        let len = match value.downcast_ref::<Choice>().unwrap() {
            Choice::Flag(b) => {
                bytes[1] = u8::from(*b);
                2
            }
            Choice::Number(i) => {
                bytes[0] = 1;
                bytes[1..].copy_from_slice(&i.to_be_bytes());
                9
            }
        };
        let pos = state[0] as usize;
        let used = out.len().min(len - pos);
        out[..used].copy_from_slice(&bytes[pos..pos + used]);
        state[0] += used as u8;
        Ok(Progress {
            used,
            done: pos + used == len,
        })
    }

    fn read(
        &self,
        _: Mode,
        state: &mut [u8],
        input: &[u8],
        target: &mut dyn Target,
    ) -> Result<Progress, Error> {
        let (pos, bytes) = state.split_first_mut().unwrap();
        let tag = if *pos == 0 { input[0] } else { bytes[0] };
        let len = match tag {
            0 => 2,
            1 => 9,
            _ => return Err(Error::Malformed("choice tag")),
        };
        let start = *pos as usize;
        let used = input.len().min(len - start);
        bytes[start..start + used].copy_from_slice(&input[..used]);
        *pos += used as u8;
        let done = start + used == len;
        if done {
            let value = match tag {
                0 if bytes[1] <= 1 => Choice::Flag(bytes[1] == 1),
                0 => return Err(Error::Malformed("choice flag")),
                _ => Choice::Number(i64::from_be_bytes(bytes[1..9].try_into().unwrap())),
            };
            target.event(Event::Custom(&value))?;
        }
        Ok(Progress { used, done })
    }
}
