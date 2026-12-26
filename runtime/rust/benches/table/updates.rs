//! One existing i64 member per evaluation, including reading the delta.
//! Fill in slot order. Shuffle the same trace before binding EntryIds so
//! neither the shuffle nor binding is part of the update cost.

#[cfg(not(feature = "table-reads"))]
use super::HashMap;
use super::{Dict, black_box};
use hgl_engine::table::dict::Change;
#[cfg(feature = "table-reads")]
use hgl_engine::table::reads;

fn trace(size: i64, random: bool) -> Vec<i64> {
    let mut keys: Vec<_> = (0..size).collect();
    if random {
        // Fixed-seed Fisher-Yates, reproducible even across benchmark runs.
        let mut state = 7919_u64;
        for i in (1..keys.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            keys.swap(i, state as usize % (i + 1));
        }
    }
    keys
}

fn sample<T: Copy>(input: &[T], mut tick: impl FnMut(i64, T) -> (i64, i64)) {
    let mut now = 1;
    let repeats = 100_000_usize.div_ceil(input.len());
    let count = (repeats * input.len()) as f64;
    let mut run = || {
        for _ in 0..repeats {
            for &item in input {
                #[cfg(feature = "table-reads")]
                reads::tick();
                now += 1;
                black_box(tick(now, item));
            }
        }
    };
    #[cfg(feature = "table-reads")]
    {
        reads::start();
        run();
        for n in reads::totals() {
            print!(" {:5.2}", n as f64 / count);
        }
    }
    #[cfg(not(feature = "table-reads"))]
    {
        let mut times = [0.; 3];
        for ns in &mut times {
            let start = std::time::Instant::now();
            run();
            *ns = start.elapsed().as_nanos() as f64 / count;
        }
        times.sort_by(f64::total_cmp);
        print!(" {:7.1}", times[1]);
    }
}

fn delta(dict: &Dict<i64, i64>, now: i64) -> (i64, i64) {
    let mut changes = dict.delta(now).unwrap();
    let Some(Change::Updated(k, v)) = changes.next() else {
        panic!("missing update");
    };
    assert!(changes.next().is_none());
    (*k, *v)
}

fn row(size: i64, random: bool) {
    let keys = trace(size, random);
    let mut dict = Dict::default();
    for k in 0..size {
        dict.evaluate(1 + k, |out| out.set(k, k)).unwrap();
    }
    let ids: Vec<_> = keys.iter().map(|k| dict.id(k).unwrap()).collect();
    let order = if random { "random" } else { "slot  " };
    print!("{size:>8} {order}");
    sample(&keys, |now, k| {
        let now = now + size;
        dict.evaluate(now, |out| out.set(k, now)).unwrap();
        delta(&dict, now)
    });
    let offset = dict.last_modified().unwrap();
    print!(" |");
    sample(&ids, |now, id| {
        let now = now + offset;
        assert!(dict.evaluate(now, |out| out.set_at(id, now)).unwrap());
        delta(&dict, now)
    });
    drop(dict);
    #[cfg(not(feature = "table-reads"))]
    {
        // As for Dict, keep one stamp per entry and deliver the delta
        // after the writer returns. A changed key is listed only once.
        let mut map: HashMap<_, _> = (0..size).map(|k| (k, (0, k))).collect();
        let mut changed = Vec::with_capacity(1);
        print!(" |");
        sample(&keys, |now, k| {
            changed.clear();
            let entry = map.get_mut(&k).unwrap();
            if entry.0 != now {
                changed.push(k);
            }
            *entry = (now, now);
            let key = black_box(&changed)[0];
            (key, map[&key].1)
        });
        black_box(map);
    }
    println!();
}

pub(super) fn report() {
    #[cfg(feature = "table-reads")]
    println!("Reads/tick: word key entry stamp index touched regions, by key | by EntryId");
    #[cfg(not(feature = "table-reads"))]
    println!("Median ns/update with delta: Dict by key | by EntryId | stamped HashMap");
    for size in [1000, 100_000, 1_000_000] {
        row(size, true);
        row(size, false);
    }
}
