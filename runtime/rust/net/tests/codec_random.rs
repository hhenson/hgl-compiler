//! #3610. Random values and deltas at the public codec boundary.
#[path = "codec_random/damage.rs"]
mod damage;
#[path = "codec_random/model.rs"]
mod model;

use hgl_net::codec::*;
use model::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

// Virtual time advances at each block. On failure try coalescing blocks,
// fewest calls first. Keep the byte stream and its boundary unchanged.
fn schedule(action: &str, blocks: &[usize], run: impl Fn(&[usize])) {
    if catch_unwind(AssertUnwindSafe(|| run(blocks))).is_ok() {
        return;
    }
    fn fails(run: &impl Fn(&[usize]), parts: &mut Vec<usize>, rest: &[usize], n: usize) -> bool {
        if n == 1 {
            parts.push(rest.iter().sum());
            if catch_unwind(AssertUnwindSafe(|| run(parts))).is_err() {
                return true;
            }
            parts.pop();
        } else {
            for end in 1..=rest.len() + 1 - n {
                parts.push(rest[..end].iter().sum());
                if fails(run, parts, &rest[end..], n - 1) {
                    return true;
                }
                parts.pop();
            }
        }
        false
    }
    let mut parts = Vec::new();
    for n in 1..blocks.len() {
        if fails(&run, &mut parts, blocks, n) {
            panic!("{action} blocks {parts:?}");
        }
    }
    panic!("{action} blocks {blocks:?}");
}

fn start<'a>(writer: &mut Writer<'_, &'a Value<'a>>, mode: Mode, v: &'a Value<'a>) {
    match mode {
        Mode::Value => writer.start(v),
        Mode::Delta => writer.take_delta(&mut Some(v)).unwrap(),
    }
}

fn round_trip(ty: Type<'_>, mode: Mode, value: &Value<'_>, rng: &mut Random) {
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
        schedule("write", &blocks, encode);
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
        schedule("read", &[split, bound - split], decode);
    }
    schedule("read", &vec![1; bound], decode);
    blocks.clear();
    let mut remaining = bound;
    while remaining > 0 {
        let size = 1 + rng.below(remaining.min(11));
        blocks.push(size);
        remaining -= size;
    }
    schedule("write", &blocks, encode);
    schedule("read", &blocks, decode);

    // Use the ordinary budget for mutations. Otherwise the size cap
    // itself would reject trailing bytes before the grammar sees them.
    damage::cuts(&peer, mode, &expected);
    let mut changed = expected;
    changed.push(0xff);
    damage::trailing(&peer, mode, &changed);
    changed.pop();
    let at = rng.below(bound);
    changed[at] ^= 1 << rng.below(8);
    damage::check("bit flip", &peer, ty, mode, &changed);
    let random: Vec<_> = (0..rng.below(bound + 9))
        .map(|_| rng.bits() as u8)
        .collect();
    damage::check("random bytes", &peer, ty, mode, &random);
}

fn exercise(seed: u64) {
    let mut rng = Random(seed);
    let mut mode = Mode::Value;
    let result = catch_unwind(AssertUnwindSafe(|| {
        rng.with_type(5, false, &mut |rng, ty| {
            for m in [Mode::Value, Mode::Delta] {
                mode = m;
                round_trip(ty, mode, &rng.value(ty, mode), rng);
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
    let quote = |n| {
        let ty = QualifiedStruct {
            module: "shop",
            name: "Quote",
            fields: &fields[..n],
        };
        Schema::new(ty, &[], Settings::default()).unwrap()
    };
    let short = quote(1);
    let full = quote(2);
    [(&short, &full), (&full, &short)].map(|(local, peer)| {
        let descriptor = peer.descriptor(local.fingerprint()).unwrap();
        local.compare(descriptor).unwrap().unwrap()
    })
}

#[test]
#[ignore = "#3634: Schema::compare stops at the optional row"]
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
