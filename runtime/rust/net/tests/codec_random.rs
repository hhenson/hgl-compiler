//! #3610. Random values and deltas at the public codec boundary.
#[path = "codec_random/damage.rs"]
mod damage;
#[path = "codec_random/model.rs"]
mod model;
mod random;

use hgl_net::codec::*;
use model::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Clone, Copy)]
struct Case {
    seed: u64,
    mode: Mode,
}

impl Case {
    // Virtual time advances at each block. Preserve the original reproducer
    // even if a subsequent replay fails differently.
    fn schedule(self, action: &str, blocks: &[usize], run: impl Fn(&[usize])) {
        let fails = |sizes: &[usize]| catch_unwind(AssertUnwindSafe(|| run(sizes))).is_err();
        if fails(blocks) {
            let Self { seed, mode } = self;
            eprintln!("seed {seed}, {mode:?}, {action} original blocks {blocks:?}");
            let parts = shrink(blocks, fails);
            panic!("seed {seed}, {mode:?}, {action} blocks {parts:?}");
        }
    }
}

const MAX_REPLAYS: usize = 256;

fn shrink(blocks: &[usize], mut fails: impl FnMut(&[usize]) -> bool) -> Vec<usize> {
    // Each boundary can be retained or removed. For small traces try
    // every shorter partition, fewest calls first.
    let mut best = blocks.to_vec();
    let boundaries = blocks.len().saturating_sub(1);
    if boundaries <= MAX_REPLAYS.ilog2() as usize {
        for count in 0..boundaries {
            for mask in 0..(1usize << boundaries) {
                if mask.count_ones() as usize != count {
                    continue;
                }
                let mut parts = vec![blocks[0]];
                for (i, &size) in blocks[1..].iter().enumerate() {
                    if mask & (1 << i) == 0 {
                        *parts.last_mut().unwrap() += size;
                    } else {
                        parts.push(size);
                    }
                }
                if fails(&parts) {
                    return parts;
                }
            }
        }
        return best;
    }

    // For longer traces join runs of adjacent blocks, starting with
    // the entire message. Keep only joins that still reproduce the bug.
    let mut remaining = MAX_REPLAYS;
    let mut width = blocks.len();
    while width > 1 {
        let mut start = 0;
        while start + width <= best.len() {
            if remaining == 0 {
                return best;
            }
            remaining -= 1;
            let mut trial = best.clone();
            let end = start + width;
            let sum = trial[start..end].iter().sum();
            trial.splice(start..end, [sum]);
            if fails(&trial) {
                best = trial;
            } else {
                start += 1;
            }
        }
        width = width.div_ceil(2);
    }
    best
}

#[test]
fn bounded_replays() {
    // #3610. Three nine-byte texts in a list. Every boundary is required.
    // A longer trace also exercises the budget stop.
    for len in [43, MAX_REPLAYS + 1] {
        let original = vec![1; len];
        let mut replays = 0;
        let reduced = shrink(&original, |parts| {
            replays += 1;
            assert!(replays <= MAX_REPLAYS);
            parts == original
        });
        assert_eq!(reduced, original);
        assert!(replays > 0);
        if len > MAX_REPLAYS {
            assert_eq!(replays, MAX_REPLAYS);
        }
    }

    // Two simultaneous joins are needed. A greedy single join would fail.
    let small = [1, 2, 3, 4];
    assert_eq!(shrink(&small, |p| p == small || p == [3, 7]), [3, 7]);
}

fn start<'a>(writer: &mut Writer<'_, &'a Value<'a>>, mode: Mode, v: &'a Value<'a>) {
    match mode {
        Mode::Value => writer.start(v),
        Mode::Delta => writer.take_delta(&mut Some(v)).unwrap(),
    }
}

fn round_trip(ty: Type<'_>, case: Case, value: &Value<'_>, rng: &mut Random) {
    let mode = case.mode;
    // #3614. The frozen message bound must be exact (factor 1).
    let peer = Schema::new(ty, TABLE, Settings::default()).unwrap();
    let bound = peer.encoded_len(mode, value).unwrap();
    let expected = value.bytes();
    assert_eq!(bound, expected.len());
    let settings = Settings {
        depth: 5,
        message_bytes: bound,
        key_bytes: bound,
        ..Settings::default()
    };
    let schema = Schema::new(ty, TABLE, settings).unwrap();
    assert_eq!(schema.encoded_len(mode, value), Ok(bound));
    assert_eq!(schema.fingerprint(), peer.fingerprint());
    assert!(peer.descriptor(schema.fingerprint()).is_none());
    let other = peer.fingerprint().map(|b| !b);
    assert_eq!(schema.compare(peer.descriptor(other).unwrap()), Ok(None));

    let mut events = Vec::new();
    value.events(&mut events);
    let short = Schema::new(
        ty,
        TABLE,
        Settings {
            message_bytes: bound - 1,
            ..settings
        },
    )
    .unwrap();
    assert!(matches!(
        short.encoded_len(mode, value),
        Err(hgl_net::Error::TooLong { .. })
    ));
    let mut writer = Writer::new(&short);
    start(&mut writer, mode, value);
    assert_eq!(
        writer.write(&mut vec![0; bound]),
        Err(hgl_net::Error::TooLong {
            asked: bound as u64,
            limit: (bound - 1) as u64,
        }),
        "write [{bound}] with one byte missing from budget"
    );

    let mut blocks = Vec::new();
    let encode = |sizes: &[usize]| {
        let mut writer = Writer::new(&schema);
        start(&mut writer, mode, value);
        let mut out = vec![0xa5; sizes.iter().sum()];
        let mut pos = 0;
        for &size in sizes {
            let p = writer.write(&mut out[pos..pos + size]).unwrap();
            assert_eq!(p.used, size.min(bound - pos));
            pos += p.used;
            assert_eq!(p.done, pos == bound);
        }
        assert_eq!(pos, bound);
        assert_eq!(&out[..pos], expected);
        assert!(out[pos..].iter().all(|&b| b == 0xa5));
    };
    // One piece first, then every smaller block size. Check the exact
    // progress on each call so that a stalled writer cannot spin here.
    for width in (1..=bound).rev() {
        blocks.clear();
        blocks.resize(bound.div_ceil(width), width);
        case.schedule("write", &blocks, encode);
    }

    let decode = |sizes: &[usize]| {
        let mut reader = Reader::new(&schema, mode);
        let mut target = Expect(&events, 0);
        let mut pos = 0;
        for &size in sizes {
            let p = reader
                .read(&expected[pos..pos + size], &mut target)
                .unwrap();
            assert_eq!(p.used, size);
            pos += size;
            assert_eq!(p.done, pos == bound);
        }
        reader.finish().unwrap();
        assert_eq!(reader.error_offset(), None);
        assert!(target.0.is_empty());
    };
    for split in 0..=bound {
        case.schedule("read", &[split, bound - split], decode);
    }
    case.schedule("read", &vec![1; bound], decode);
    blocks.clear();
    let mut remaining = bound;
    while remaining > 0 {
        let size = 1 + rng.below(remaining.min(11));
        blocks.push(size);
        remaining -= size;
    }
    case.schedule("write", &blocks, encode);
    case.schedule("read", &blocks, decode);

    // Use the ordinary budget for mutations. Otherwise the size cap
    // itself would reject trailing bytes before the grammar sees them.
    damage::cuts(&peer, case, &expected);
    let mut changed = expected;
    changed.push(0xff);
    damage::trailing(&peer, case, &changed);
    changed.pop();
    let at = rng.below(bound);
    changed[at] ^= 1 << rng.below(8);
    damage::check("bit flip", &peer, ty, case, &changed);
    let random: Vec<_> = (0..rng.below(bound + 9))
        .map(|_| rng.bits() as u8)
        .collect();
    damage::check("random bytes", &peer, ty, case, &random);
}

fn exercise(seed: u64) {
    let mut rng = Random(seed);
    let mut mode = Mode::Value;
    let result = catch_unwind(AssertUnwindSafe(|| {
        rng.with_type(5, false, &mut |rng, ty| {
            for m in [Mode::Value, Mode::Delta] {
                mode = m;
                round_trip(ty, Case { seed, mode }, &rng.value(ty, mode), rng);
            }
        });
    }));
    assert!(result.is_ok(), "seed {seed}, {mode:?}");
}

#[test]
fn fixed_seeds() {
    for seed in 0..1024 {
        exercise(seed);
    }
}

#[test]
#[ignore = "100,000 seeds, run in release mode"]
fn long_run() {
    for seed in 0..100_000 {
        exercise(seed);
    }
}

// hgl_std#127, owner answers 190474, 190475 and 190556.
// Vary one component at a time, checking both directions at open.
#[test]
fn descriptions() {
    use Type::*;
    let original = [("bid", CHOICE), ("ask", CHOICE)];
    let quote = QualifiedStruct {
        module: "shop",
        name: "Quote",
        fields: &original,
    };
    let local = Schema::new(quote, TABLE, Settings::default()).unwrap();
    let compare = |ty: Type<'_>, codec: &dyn Codec, paths: [&str; 2]| {
        let table = [(CHOICE, codec)];
        let peer = Schema::new(ty, &table, Settings::default()).unwrap();
        for (a, b, path) in [(&local, &peer, paths[0]), (&peer, &local, paths[1])] {
            let bytes = b.descriptor(a.fingerprint()).expect("matched fingerprint");
            let diff = a.compare(bytes).unwrap().unwrap();
            assert_eq!(diff.path, path);
            assert_ne!(diff.local, diff.remote);
        }
    };
    let tag = Tagged("shop.tag", 1);
    for (module, name) in [("other", "Quote"), ("shop", "Order")] {
        compare(
            QualifiedStruct {
                module,
                name,
                fields: &original,
            },
            &tag,
            ["$"; 2],
        );
    }
    let fields = |fields: &[(&str, Type<'_>)], paths| {
        compare(
            QualifiedStruct {
                module: "shop",
                name: "Quote",
                fields,
            },
            &tag,
            paths,
        );
    };
    fields(&[("buy", CHOICE), ("ask", CHOICE)], ["$.bid", "$.buy"]);
    fields(&[("ask", CHOICE), ("bid", CHOICE)], ["$.bid", "$.ask"]);
    fields(&[("bid", I64), ("ask", CHOICE)], ["$.bid"; 2]);
    fields(&[("bid", Optional(&CHOICE)), ("ask", CHOICE)], ["$.bid"; 2]);
    // hgl_std#127 (190475). Only the field type changes, with the
    // same default representation name and number on both sides.
    let integer = [("bid", I64), ("ask", I64)];
    let boolean = [("bid", Bool), ("ask", I64)];
    let [forward, reverse] = quote_differences(&integer, &boolean);
    for diff in [&forward, &reverse] {
        assert_eq!(diff.path, "$.bid");
    }
    assert_eq!(forward.local, "bid i64() [hgl/1]");
    assert_eq!(forward.remote, "bid bool() [hgl/1]");
    assert_eq!(reverse.local, forward.remote);
    assert_eq!(reverse.remote, forward.local);

    let [added, removed] = ask_differences();
    assert_eq!(added.path, "$.ask");
    assert_eq!(removed.path, "$.ask");
    assert_eq!(added.local, "<missing>");
    assert_eq!(removed.remote, added.local);
    assert_eq!(removed.local, added.remote);
    assert!(added.remote.contains("optional") || added.remote.contains('?'));
    compare(quote, &Tagged("shop.alt", 1), ["$.bid"; 2]);
    compare(quote, &Tagged("shop.tag", 2), ["$.bid"; 2]);
}

// hgl_std#134 §5, hgl_std#127 (190475, 190556). Keep the qualified
// identities fixed. Only the second Quote has an optional ask.
fn ask_differences() -> [Difference; 2] {
    use Type::*;
    const PRICE: Type<'static> = QualifiedStruct {
        module: "shop.fx",
        name: "Price",
        fields: &[("ticks", I64)],
    };
    let fields = [("bid", PRICE), ("ask", Optional(&PRICE))];
    quote_differences(&fields[..1], &fields)
}

fn quote_differences(left: &[(&str, Type<'_>)], right: &[(&str, Type<'_>)]) -> [Difference; 2] {
    let [a, b] = [left, right].map(|fields| {
        let ty = Type::QualifiedStruct {
            module: "shop",
            name: "Quote",
            fields,
        };
        Schema::new(ty, &[], Settings::default()).unwrap()
    });
    [(&a, &b), (&b, &a)].map(|(local, peer)| {
        let descriptor = peer.descriptor(local.fingerprint()).unwrap();
        local.compare(descriptor).unwrap().unwrap()
    })
}

// #3634, hgl_std#134 §5. The present side identifies the payload in either direction.
#[test]
fn optional_ask_reports_its_qualified_price_type() {
    let [added, removed] = ask_differences();
    assert!(
        added.remote.contains("shop.fx.Price") && removed.local.contains("shop.fx.Price"),
        "{added:?} {removed:?}"
    );
}

// Wall time is used only to report throughput in this manual measurement.
// No clock reading controls what the codec does or whether a test passes.
#[test]
#[ignore = "manual release measurement, --ignored --exact measure --nocapture"]
fn measure() {
    use Type::*;
    use std::hint::black_box;
    use std::time::Instant;

    fn median(mut run: impl FnMut()) -> f64 {
        const N: u128 = 100_000;
        let mut samples = [0; 7];
        for sample in &mut samples {
            let start = Instant::now();
            for _ in 0..N {
                run();
            }
            *sample = start.elapsed().as_nanos();
        }
        samples.sort_unstable();
        samples[3] as f64 / N as f64
    }

    println!("kind | codec B | plain B | codec ns | plain ns");
    for (name, ty) in [
        ("bool", Bool),
        ("i64", I64),
        ("f64", F64),
        ("text", Text),
        ("bytes", Bytes),
        ("enum", Enum(&["a", "b", "c"])),
        ("variant", CHOICE),
        ("optional", Optional(&I64)),
        ("struct", Struct(&[("bid", I64), ("ask", I64)])),
        ("list", List(3, &I64)),
        ("set", Set(&I64)),
        ("dict", Dict(&I64, &Text)),
        (
            "nested",
            Struct(&[("quotes", Dict(&I64, &List(2, &Optional(&Text))))]),
        ),
    ] {
        let mut rng = Random(3610);
        let min = match ty {
            Bool => 1,
            Text | Bytes => 5,
            _ if name == "nested" => 24,
            _ => 2,
        };
        let value = (0..100)
            .map(|_| rng.value(ty, Mode::Value))
            .find(|v| v.bytes().len() >= min)
            .unwrap();
        let schema = Schema::new(ty, TABLE, Settings::default()).unwrap();
        let mut writer = Writer::new(&schema);
        let mut out = vec![0; schema.encoded_len(Mode::Value, &value).unwrap()];
        let mut plain = Vec::with_capacity(out.len());
        writer.start(&value);
        let p = writer.write(&mut out).unwrap();
        value.plain(&mut plain);
        assert!(p.done);
        assert_eq!(&out[..p.used], plain);
        let codec_ns = median(|| {
            writer.start(black_box(&value));
            let p = writer.write(&mut out).unwrap();
            black_box(&out[..p.used]);
        });
        let plain_ns = median(|| {
            plain.clear();
            black_box(&value).plain(&mut plain);
            black_box(plain.as_slice());
        });
        println!(
            "{name} | {} | {} | {codec_ns:.1} | {plain_ns:.1}",
            p.used,
            plain.len()
        );
    }
}
