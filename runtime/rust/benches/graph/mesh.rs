//! Report the cost of reaching three members in a book of independent
//! chains. Virtual time drives the host. Only the report uses the clock.

use std::hint::black_box;
use std::time::Instant;

use hgl_engine::mesh::{Change, Graphs, Instances, Member, Mesh, Output, Sample};
use hgl_engine::{Time, Wiring};

struct Chain;

impl Member for Chain {
    type Key = i64;
    type Feed = i64;
    type Value = i64;
    type Error = ();

    fn start(_: i64) -> Self {
        Self
    }

    fn select(key: i64, _: &i64, asks: &mut Vec<i64>) {
        if key % 3 != 0 {
            asks.push(key - 1);
        }
    }

    fn circle(_: i64) {}

    fn compute<'a>(
        &mut self,
        _: Time,
        key: i64,
        feed: &i64,
        mut inputs: impl ExactSizeIterator<Item = Sample<'a, i64, ()>>,
    ) -> Output<i64, ()> {
        let n = match inputs.next() {
            Some(input) => *input.value.unwrap().unwrap() + 1,
            None if key == 0 => *feed,
            None => key,
        };
        Output::Publish(Ok(n))
    }
}

pub(super) fn report(keys: Option<i64>, rounds: i64) {
    println!("\nmesh members\tstart ns/member\tns/tick of three");
    for size in keys.map_or_else(|| vec![1000, 100_000], |n| vec![n.max(3)]) {
        let mut start = f64::INFINITY;
        let mut tick = f64::INFINITY;
        for _ in 0..rounds {
            let mut host = Mesh::<Chain>::default();
            for key in (2..size).step_by(3) {
                host.request(key);
            }
            if size % 3 != 0 {
                host.request(size - 1);
            }
            let at = Instant::now();
            let first = host.cycle(1, &1, []);
            start = start.min(at.elapsed().as_nanos() as f64 / size as f64);
            assert_eq!(first.starts, size as usize);

            const TICKS: i64 = 1000;
            let at = Instant::now();
            for now in 2..=TICKS + 1 {
                black_box(host.cycle(now, &now, [Change::Tick(0)]));
            }
            tick = tick.min(at.elapsed().as_nanos() as f64 / TICKS as f64);
            assert_eq!(host.read(2).unwrap().value, Some(Ok(&(TICKS + 3))));
        }
        println!("{size}\t{start:.1}\t{tick:.1}");
        plans(size, rounds);
    }
}

// MESH-5. The same chains in whole plans. The three instances of
// each key share one order. Only key zero has a timer.
fn plans(size: i64, rounds: i64) {
    const TICKS: i64 = 1000;
    let mut start = f64::INFINITY;
    let mut tick = f64::INFINITY;
    for _ in 0..rounds {
        let mut names = Instances::new(3);
        let [leaf, middle, top] =
            [0, 1, 2].map(|level| names.intern("chain", "", level, "bench").unwrap().0);
        let mut host = Graphs::new(move |instance, key: &i64| {
            if instance == leaf {
                usize::from(*key != 0)
            } else if instance == middle {
                2
            } else {
                3
            }
        });
        host.implementation(
            Wiring::mesh_plan::<i64, _>(|w, _| w.replay((0..=TICKS).map(|n| (n, n + 1)).collect())),
            |_| -1_i64,
        );
        host.implementation(Wiring::mesh_plan::<i64, _>(|_, key| key), |_| -1_i64);
        for below in [leaf, middle] {
            host.implementation(
                Wiring::mesh_plan::<i64, _>(|w, key| w.ask(below, key, |v: &i64| v + 1)),
                |_| -1_i64,
            );
        }
        for key in 0..size / 3 {
            host.request(top, key);
        }
        if size % 3 != 0 {
            host.request(if size % 3 == 1 { leaf } else { middle }, size / 3);
        }
        let at = Instant::now();
        let first = host.cycle(1).unwrap();
        start = start.min(at.elapsed().as_nanos() as f64 / size as f64);
        assert_eq!(first.starts, size as usize);
        let at = Instant::now();
        for now in 2..=TICKS + 1 {
            let work = black_box(host.cycle(now).unwrap());
            assert_eq!((work.completed, work.pauses), (3, 0));
        }
        tick = tick.min(at.elapsed().as_nanos() as f64 / TICKS as f64);
        assert_eq!(
            host.read::<i64>(top, &0),
            Some((TICKS + 1, Some(&(TICKS + 3))))
        );
        host.end().unwrap();
    }
    println!("plans {size}\t{start:.1}\t{tick:.1}");
}
