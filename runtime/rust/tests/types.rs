//! Laws V1–V6 for the hand-wired engine, including two providers defined
//! entirely outside it. The paired scalar cases also run against hgraph.
#![forbid(unsafe_code)]

use std::cmp::Ordering::{self, Equal, Greater, Less};

use hgl_engine::memory::{Stamped, Stored};
use hgl_engine::types::{Part, Reader, Str, TypeDef, Value, Writer, put, view};
use hgl_engine::{scalar, value_struct};
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};
use hgl_value_rules::text;

#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Price(i64);

scalar!(
    Price,
    "price",
    2,
    |p: Price| p.0.cast_unsigned(),
    |w: u64| Some(Price(w.cast_signed())),
    |out, p: Price| text::i64_text(out, p.0),
    Some(|p| p.0.cast_unsigned()),
    Some(Price::partial_cmp),
    Some(|s| s.parse().ok().map(Price))
);

value_struct! {
    struct Instrument, 1 {
        symbol: Str,
        venue: Str,
        price: Price,
        id: i64,
        lots: Option<i64>,
    }
}

value_struct! { struct Quote, 1 { bid: Price, ask: Vec<(Str, f64)> } }

fn layout<T: Value>(value: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    put(value, &mut bytes).unwrap();
    bytes
}

fn laws<T: Value>(a: T, b: T, noise: u64) {
    // V1. Comparing bytes too catches a lost sign of zero or NaN payload.
    let bytes = layout(&a);
    assert_eq!(bytes.len() % 8, 0);
    assert!(bytes.len() >= 8 + T::FIXED);
    let round = T::own(view::<T>(&bytes).unwrap());
    assert_eq!(layout(&round), bytes);
    assert_eq!(round.equal(&a), a.equal(&a));
    let mut shifted = vec![1];
    shifted.extend_from_slice(&bytes);
    assert_eq!(layout(&T::own(view::<T>(&shifted[1..]).unwrap())), bytes);

    // V2. A changed scalar may still be valid. Anything accepted must be
    // safe to walk and must already be in the writer's canonical form.
    for cut in 0..bytes.len() {
        assert!(view::<T>(&bytes[..cut]).is_none());
    }
    let mut spoiled = bytes.clone();
    for i in 0..bytes.len() {
        spoiled[i] ^= (noise.rotate_left(i as u32) as u8) | 1;
        if let Some(v) = view::<T>(&spoiled) {
            assert_eq!(layout(&T::own(v)), spoiled);
        }
        spoiled[i] = bytes[i];
    }

    // V3. FMT-5, OPS-6. NaN text deliberately loses the payload.
    let printed = a.text();
    if let Some(parse) = T::PARSE {
        let parsed = parse(&printed).unwrap();
        assert_eq!(parsed.text(), printed);
        assert_eq!(parsed.equal(&a), a.equal(&a));
    }

    // V4, V5. TYPE-1, OPS-2, OPS-14, NUM-5 and NUM-6.
    let copy = a.clone();
    assert_eq!(layout(&copy), bytes);
    assert_eq!(copy.equal(&a), a.equal(&a));
    assert_eq!(a.equal(&b), b.equal(&a));
    if let Some(hash) = T::HASH {
        assert!(a.equal(&copy));
        assert_eq!(hash(&a), hash(&copy));
        if a.equal(&b) {
            assert_eq!(hash(&a), hash(&b));
        }
    }
    if let Some(order) = T::ORDER {
        assert_eq!(order(&a, &b), order(&b, &a).map(Ordering::reverse));
        assert_eq!(order(&a, &b) == Some(Equal), a.equal(&b));
        assert_eq!(order(&a, &copy) == Some(Equal), a.equal(&copy));
        if T::KEY {
            assert!(order(&a, &b).is_some());
        }
    }

    // V6. Every erased function, including rejection of wrong operands.
    let def = TypeDef::of::<T>();
    assert_eq!(def.key, T::KEY);
    assert_eq!(def.identity, T::IDENTITY);
    assert_eq!(def.fingerprint().to_le_bytes(), bytes[..8]);
    let mut buffer = Vec::new();
    (def.put)(&a, &mut buffer).unwrap();
    assert_eq!(buffer, bytes);
    let checked = (def.view)(&buffer).unwrap();
    assert_eq!(layout(&T::own(checked.get::<T>().unwrap())), bytes);
    assert_eq!((def.equal)(&a, &b), Some(a.equal(&b)));
    assert_eq!((def.text)(&a), Some(printed.clone()));
    assert_eq!(
        def.hash.map(|hash| hash(&a).unwrap()),
        T::HASH.map(|hash| hash(&a))
    );
    assert_eq!(
        def.order.map(|cmp| cmp(&a, &b).unwrap()),
        T::ORDER.map(|cmp| cmp(&a, &b))
    );
    assert_eq!(def.parse.is_some(), T::PARSE.is_some());
    if let Some(parse) = def.parse {
        let parsed = parse(&printed).unwrap().downcast::<T>().unwrap();
        assert_eq!(parsed.text(), printed);
    }
    let wrong = 42_u16;
    assert!((def.put)(&wrong, &mut buffer).is_none());
    assert!((def.equal)(&a, &wrong).is_none());
    assert!((def.equal)(&wrong, &b).is_none());
    assert!((def.text)(&wrong).is_none());
    if let Some(hash) = def.hash {
        assert!(hash(&wrong).is_none());
    }
    if let Some(cmp) = def.order {
        assert!(cmp(&a, &wrong).is_none());
        assert!(cmp(&wrong, &b).is_none());
    }
}

// A fixed seed makes every damaged message reproducible.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn string(&mut self) -> Str {
        let chars = ['x', 'é', '日', '🔥', '\0', '\n', '"', '\\'];
        let s: String = (0..self.next() % 27)
            .map(|_| chars[self.next() as usize % chars.len()])
            .collect();
        Str::from(s.as_str())
    }

    fn instrument(&mut self) -> Instrument {
        Instrument {
            symbol: self.string(),
            venue: self.string(),
            price: Price(self.next().cast_signed()),
            id: self.next().cast_signed(),
            lots: (self.next() % 2 == 1).then(|| self.next().cast_signed()),
        }
    }

    fn list(&mut self) -> Vec<(Str, Option<Vec<i64>>)> {
        (0..self.next() % 4)
            .map(|_| {
                let list = (self.next() % 2 == 1).then(|| {
                    (0..self.next() % 5)
                        .map(|_| self.next().cast_signed())
                        .collect()
                });
                (self.string(), list)
            })
            .collect()
    }
}

#[test]
fn values_and_their_definitions_follow_the_six_laws() {
    let mut rng = Random(0xfedcba987654321);
    for _ in 0..if cfg!(miri) { 1 } else { 128 } {
        let (x, y, noise) = (rng.next(), rng.next(), rng.next());
        let (a, b) = (x.cast_signed(), y.cast_signed());
        laws(a, b, noise);
        laws(a < 0, b < 0, noise);
        laws(f64::from_bits(x), f64::from_bits(y), noise);
        laws(rng.string(), rng.string(), noise);
        let date = |n: i64| Date::from_days((n % 700_000) as i32).unwrap();
        let time = |n: u64| Time::from_micros((n % 86_400_000_000) as i64).unwrap();
        laws(date(a), date(b), noise);
        laws(time(x), time(y), noise);
        laws(date(a).in_utc(), date(b).in_utc(), noise);
        laws(date(a).at(time(x)), date(b).at(time(y)), noise);
        laws(Duration::from_micros(a), Duration::from_micros(b), noise);
        laws(Price(a), Price(b), noise);
        laws((a, rng.string(), true), (b, rng.string(), false), noise);
        laws(Some(Price(a)), (b < 0).then_some(Price(b)), noise);
        laws(rng.list(), rng.list(), noise);
        laws(vec![a, b], vec![b, a], noise);
        laws(rng.instrument(), rng.instrument(), noise);
        let q = Quote {
            bid: Price(a),
            ask: vec![(rng.string(), f64::from_bits(y))],
        };
        laws(q.clone(), q, noise);
    }
    laws((), (), 1);
    laws((false,), (true,), 2);
    laws(vec![()], vec![], 3);
    laws(f64::from_bits(0xfff8000000000001), f64::NAN, 4);
    laws(-0.0_f64, 0.0, 5);
    laws(i64::MIN, i64::MAX, 6);
    laws(
        Duration::from_micros(i64::MIN),
        Duration::from_micros(i64::MAX),
        7,
    );
}

/// TYPE-14 excludes a direct nullable key. TYPE-1 excludes f64 at any depth.
#[test]
fn a_nullable_can_be_part_of_a_key_but_cannot_be_the_key() {
    let nullable = TypeDef::of::<Option<i64>>();
    assert!(!nullable.key);
    assert!(nullable.hash.is_some());
    let tuple = TypeDef::of::<(Option<i64>,)>();
    assert!(tuple.key);
    assert!(TypeDef::of::<Instrument>().key);
    assert!(TypeDef::of::<Vec<Option<i64>>>().key);
    assert!(!TypeDef::of::<(Option<Vec<Quote>>,)>().key);
    assert!(!TypeDef::of::<Vec<Option<f64>>>().key);
    laws((None::<i64>,), (Some(7_i64),), 14);
    laws((Some(7_i64),), (Some(7_i64),), 15);
}

#[test]
fn keys_order_and_text_follow_the_parts() {
    // TYPE-1, TYPE-14, OPS-2, OPS-14. Reaching a NaN differs from
    // deciding by length or by an earlier field.
    assert!(TypeDef::of::<Instrument>().hash.is_some());
    assert!(TypeDef::of::<Instrument>().order.is_none());
    assert!(TypeDef::of::<Option<i64>>().order.is_none());
    assert!(TypeDef::of::<Vec<Option<Str>>>().order.is_none());
    assert!(TypeDef::of::<(bool, Option<Price>)>().order.is_none());
    assert!(TypeDef::of::<Option<Vec<i64>>>().hash.is_some());
    assert!(TypeDef::of::<Option<Vec<Quote>>>().hash.is_none());
    let quote = |p| Quote {
        bid: Price(p),
        ask: vec![(Str::from("€"), f64::NAN)],
    };
    assert!(!quote(1).equal(&quote(1)));
    assert_eq!(Quote::ORDER.unwrap()(&quote(1), &quote(1)), None);
    assert_eq!(Quote::ORDER.unwrap()(&quote(1), &quote(2)), Some(Less));
    assert_eq!(
        Vec::<f64>::ORDER.unwrap()(&vec![f64::NAN], &vec![0.0, 1.0]),
        Some(Less)
    );
    assert_eq!(
        Vec::<i64>::ORDER.unwrap()(&vec![9], &vec![0, 1]),
        Some(Less)
    );
    assert_eq!(
        Vec::<i64>::ORDER.unwrap()(&vec![1, 3], &vec![1, 2]),
        Some(Greater)
    );

    // FMT-5: nullable string alone and as a member, singleton and empty tuples.
    let s = Str::from("a\n\"\\");
    assert_eq!(Some(s.clone()).text(), s.as_str());
    assert_eq!((Some(s),).text(), "(\"a\\n\\\"\\\\\",)");
    assert_eq!(().text(), "()");
    assert_eq!(quote(1).text(), "Quote(bid: 1, ask: [(\"€\", nan)])");
    assert_eq!(vec![Some(5_i64), None].text(), "[5, null]");
}

/// TYPE-3. The spelling used for FMT-5 does not identify the declaration.
#[test]
fn equal_shape_and_display_name_do_not_make_one_type() {
    mod a {
        hgl_engine::value_struct! { pub(super) struct Point, 1 { pub(super) x: i64 } }
    }
    mod b {
        hgl_engine::value_struct! { pub(super) struct Point, 1 { pub(super) x: i64 } }
    }
    let point = a::Point { x: 7 };
    assert_eq!(point.text(), b::Point { x: 7 }.text());
    let bytes = layout(&point);
    assert!(view::<b::Point>(&bytes).is_none());
    assert!((TypeDef::of::<b::Point>().view)(&bytes).is_none());
    assert!(view::<Vec<b::Point>>(&layout(&vec![point])).is_none());
}

/// FMT-5. A conversion can write no characters and still occupy a position.
#[test]
fn empty_text_does_not_erase_a_tuple_position() {
    #[derive(Clone, Copy, PartialEq)]
    struct Blank;
    scalar!(
        Blank,
        "blank",
        1,
        |_| 0,
        |_| Some(Blank),
        |_, _| (),
        None,
        None,
        None
    );
    assert_eq!((Blank, 7_i64).text(), "(, 7)");
    assert_eq!((Blank, Blank, Blank).text(), "(, , )");
    assert_eq!((Blank,).text(), "(,)");
}

/// OPS-14, FMT-5. Exercise the last position of the largest supported tuple.
#[test]
fn position_twelve_participates_in_the_layout_text_and_order() {
    type Twelve = (i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, Str);
    let tuple = |last: &str| -> Twelve { (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, Str::from(last)) };
    let (a, b) = (tuple("a"), tuple("b"));
    assert_eq!(view::<Twelve>(&layout(&a)).unwrap().11, "a");
    assert_eq!(a.text(), r#"(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, "a")"#);
    assert_eq!(Twelve::ORDER.unwrap()(&a, &b), Some(Less));
    laws(a, b, 12);
}

/// A small value with a wide, shared definition must not expand every path
/// to the leaf. Fail early if the old recursive walk returns.
#[test]
fn fingerprint_reuses_repeated_children() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static VISITS: AtomicUsize = AtomicUsize::new(0);
    fn counted() -> TypeDef {
        assert!(VISITS.fetch_add(1, Relaxed) < 64, "repeated leaf walk");
        TypeDef::of::<i64>()
    }
    #[derive(Clone)]
    struct Leaf(i64);
    impl Value for Leaf {
        const NAME: &'static str = "Leaf";
        const PARTS: &'static [Part] = &[{
            let mut part = Part::of::<i64>("n");
            part.definition = counted;
            part
        }];
        const FIXED: usize = i64::FIXED;
        const HASH: Option<fn(&Self) -> u64> = None;
        const ORDER: Option<hgl_engine::types::Compare<Self>> = None;
        type View<'a> = i64;

        fn equal(&self, other: &Self) -> bool {
            self.0 == other.0
        }
        fn write_text(&self, out: &mut String, _: bool) {
            text::i64_text(out, self.0);
        }
        fn write(&self, writer: &mut Writer<'_>) -> Option<()> {
            self.0.write(writer)
        }
        fn read<'a>(reader: &mut Reader<'a>) -> Option<i64> {
            i64::read(reader)
        }
        fn own(view: i64) -> Self {
            Self(view)
        }
    }
    macro_rules! level {
        ($name:ident, $child:ty) => {
            value_struct! {
                #[derive(Default)]
                struct $name, 1 {
                    a: Vec<$child>, b: Vec<$child>, c: Vec<$child>, d: Vec<$child>,
                    e: Vec<$child>, f: Vec<$child>, g: Vec<$child>, h: Vec<$child>,
                }
            }
        };
    }
    level!(A, Leaf);
    level!(B, A);
    level!(C, B);
    level!(D, C);
    level!(E, D);
    level!(F, E);
    level!(G, F);
    level!(H, G);
    level!(I, H);
    level!(Root, I);
    let bytes = layout(&Root::default());
    assert_eq!(bytes.len(), 72);
    assert!(view::<Root>(&bytes).is_some());
    assert!((TypeDef::of::<Root>().view)(&bytes).is_some());
    assert_eq!(VISITS.load(Relaxed), 0);
}

#[test]
fn definition_and_layout_are_checked_before_lending_bytes() {
    let def = TypeDef::of::<Instrument>();
    assert_eq!(def.fixed, 48);
    assert_eq!(def.parts[2].name, "price");
    assert_eq!((def.parts[2].definition)().version, 2);
    // A field renamed or a version raised leaves the byte count alone.
    // Even when nested it must invalidate an old header.
    mod first {
        hgl_engine::value_struct! { pub(super) struct Point, 1, "geometry::Point" { pub(super) x: i64 } }
    }
    mod renamed {
        hgl_engine::value_struct! { pub(super) struct Point, 1, "geometry::Point" { y: i64 } }
    }
    mod raised {
        hgl_engine::value_struct! { pub(super) struct Point, 2, "geometry::Point" { x: i64 } }
    }
    assert_eq!(first::Point::IDENTITY, renamed::Point::IDENTITY);
    assert_eq!(first::Point::IDENTITY, raised::Point::IDENTITY);
    let old = layout(&vec![first::Point { x: 1 }]);
    assert!(view::<Vec<renamed::Point>>(&old).is_none());
    assert!((TypeDef::of::<Vec<raised::Point>>().view)(&old).is_none());
    assert_ne!(
        TypeDef::of::<(Str, i64)>().fingerprint(),
        TypeDef::of::<(i64, Str)>().fingerprint()
    );
    let mut bytes = layout(&(Str::from("abc"), vec![Str::from("xyz")]));
    type Pair = (Str, Vec<Str>);
    let (s, list) = view::<Pair>(&bytes).unwrap();
    assert_eq!(s.as_ptr(), bytes[24..].as_ptr());
    assert_eq!(list.len(), 1);
    assert_eq!(list.iter().next().unwrap().as_ptr(), bytes[40..].as_ptr());
    assert!(view::<(Str, Vec<i64>)>(&bytes).is_none());
    assert!(
        (TypeDef::of::<Pair>().view)(&bytes)
            .unwrap()
            .get::<i64>()
            .is_none()
    );
    // Header, offset into fixed part, alignment, padding, UTF-8, count,
    // nested alias and a nested block extending past the end.
    for (at, value) in [
        (0, bytes[0] ^ 1),
        (8, 8),
        (8, 25),
        (27, 1),
        (24, 255),
        (20, 255),
        (32, 24),
        (36, 20),
    ] {
        let mut bad = bytes.clone();
        bad[at] = value;
        assert!(view::<Pair>(&bad).is_none(), "accepted byte {at}");
    }
    bytes.push(0);
    assert!(view::<Pair>(&bytes).is_none());

    fn invalid<T: Value>(a: T, word: u64) {
        let mut bytes = layout(&a);
        bytes[8..16].copy_from_slice(&word.to_le_bytes());
        assert!(view::<T>(&bytes).is_none());
    }
    invalid(true, 2);
    invalid(Some(3_i64), 2);
    invalid(Time::default(), 86_400_000_000);
    invalid(DateTime::default(), i64::MAX as u64);
    invalid(CivilDateTime::default(), i64::MIN.cast_unsigned());
    invalid(Date::default(), 1 << 32);
    invalid(Vec::<()>::new(), 16 | (u64::from(u32::MAX) << 32));
}

#[test]
fn scalar_and_text_sizes() {
    fn fits_in_frame<T: Stored>() {}
    fits_in_frame::<Str>();
    assert_eq!(size_of::<Stamped<i64>>(), 16);
    assert_eq!(size_of::<Stamped<f64>>(), 16);
    assert_eq!(size_of::<Stamped<bool>>(), 16);
    assert_eq!(size_of::<Str>(), 24);
    assert_eq!(size_of::<Stamped<Str>>(), 32);
    assert_eq!(size_of::<Instrument>(), 80);
}

fn check_pair<T: Value>(row: &[&str], read: impl Fn(&str) -> T) {
    let (a, b) = (read(row[1]), read(row[2]));
    assert_eq!(a.equal(&b), row[3].parse::<bool>().unwrap(), "{row:?}");
    let order = match T::ORDER.unwrap()(&a, &b) {
        Some(Less) => "less",
        Some(Equal) => "equivalent",
        Some(Greater) => "greater",
        None => "unordered",
    };
    assert_eq!(order, row[4], "{row:?}");
    assert_eq!(a.text(), row[5], "{row:?}");
    assert_eq!(b.text(), row[6], "{row:?}");
    if let Some(hash) = T::HASH
        && a.equal(&b)
    {
        assert_eq!(hash(&a), hash(&b), "{row:?}");
    }
}

/// TYPE-1, OPS-2, OPS-3, NUM-5, NUM-6, OPS-6 and FMT-5. Both targets
/// check the same outcomes, never the same implementation of a hash.
#[test]
fn shared_value_pairs() {
    let cases = include_str!("../../hgraph/tests/value_cases.inc");
    for line in cases
        .lines()
        .skip(1)
        .take_while(|line| !line.starts_with(')'))
    {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let row: Vec<_> = line.split(';').collect();
        assert_eq!(row.len(), 7);
        match row[0] {
            "i64" => check_pair(&row, |s| s.parse::<i64>().unwrap()),
            "f64" => check_pair(&row, |s| {
                f64::from_bits(u64::from_str_radix(s, 16).unwrap())
            }),
            "bool" => check_pair(&row, |s| s.parse::<bool>().unwrap()),
            "str" => check_pair(&row, |s| Str::from(s)),
            "date" => check_pair(&row, |s| Date::from_days(s.parse().unwrap()).unwrap()),
            "time" => check_pair(&row, |s| Time::from_micros(s.parse().unwrap()).unwrap()),
            "datetime" => check_pair(&row, |s| DateTime::from_micros(s.parse().unwrap()).unwrap()),
            "civil_datetime" => check_pair(&row, |s| {
                CivilDateTime::from_micros(s.parse().unwrap()).unwrap()
            }),
            "duration" => check_pair(&row, |s| Duration::from_micros(s.parse().unwrap())),
            _ => panic!("unknown type in {line}"),
        }
    }
}
