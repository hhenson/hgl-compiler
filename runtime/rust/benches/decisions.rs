//! D1–D3 in docs/design/hgl-rust/DECISIONS.md. Standalone cost comparisons
//! for the runtime design, outside the graph and the test gate.
//! Run cargo bench -p hgl_engine --bench decisions.

use std::hint::black_box;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, RwLock};
use std::thread;
use std::time::Instant;

// Allocate even the 1 MiB case on the heap. Keeping N in the type lets
// rustc emit fixed-size copies as it would for a generated value.
fn value<const N: usize>(byte: u8) -> Box<[u8; N]> {
    vec![byte; N].into_boxed_slice().try_into().unwrap()
}

fn time(rounds: usize, mut publish: impl FnMut(usize)) -> f64 {
    let start = Instant::now();
    for i in 0..rounds {
        publish(i & 1);
    }
    start.elapsed().as_secs_f64() * 1e9 / rounds as f64
}

// D1. One output and a previous value per holder. Box<[u8]>::clone_from
// reuses equal-sized storage. Rc::clone_from takes another counted share.
fn local<T: Clone + AsRef<[u8]>>(
    mut output: T,
    readers: usize,
    changes: &[Vec<u8>; 2],
    write: impl Fn(&mut T, &[u8]),
) -> f64 {
    let mut held = vec![output.clone(); readers];
    let rounds = (32 * 1024 * 1024 / (output.as_ref().len() * readers)).clamp(16, 20_000);
    let ns = time(rounds, |i| {
        for slot in &mut held {
            slot.clone_from(&output);
        }
        write(&mut output, &changes[i]);
        black_box(&held);
        black_box(&output);
    });
    check(output.as_ref(), changes, rounds);
    for slot in held {
        check(slot.as_ref(), changes, rounds - 1);
    }
    ns
}

// The retained version must still have the previous prefix. Both it
// and the new version must have the original suffix.
fn check(value: &[u8], changes: &[Vec<u8>; 2], version: usize) {
    let expected = &changes[(version - 1) % 2];
    let (prefix, tail) = value.split_at(expected.len());
    assert_eq!(prefix, expected);
    assert!(tail.iter().all(|&b| b == 0));
}

// D2. Amortise synchronisation across independent outputs. The first
// barrier starts a read. The second ends all borrows. Readers retain
// their own values through the next write.
fn across<T: Clone + AsRef<[u8]> + Send + Sync>(
    new: impl Fn() -> T,
    readers: usize,
    changes: &[Vec<u8>; 2],
    write: impl Fn(&mut T, &[u8]),
) -> f64 {
    let batch = (512 * 1024 / new().as_ref().len()).clamp(1, 1024);
    let rounds = 12;
    let outputs = RwLock::new((0..batch).map(|_| new()).collect::<Vec<_>>());
    let phase = Barrier::new(readers + 1);
    let ns = thread::scope(|scope| {
        for _ in 0..readers {
            let mut held: Vec<_> = (0..batch).map(|_| new()).collect();
            let (outputs, phase) = (&outputs, &phase);
            scope.spawn(move || {
                phase.wait();
                for _ in 0..rounds {
                    phase.wait();
                    held.clone_from_slice(&outputs.read().unwrap());
                    phase.wait();
                    black_box(&held);
                }
                phase.wait();
                for slot in held {
                    check(slot.as_ref(), changes, rounds - 1);
                }
            });
        }
        phase.wait();
        let ns = time(rounds, |i| {
            phase.wait();
            phase.wait();
            for output in outputs.write().unwrap().iter_mut() {
                write(output, &changes[i]);
            }
        });
        phase.wait();
        ns / batch as f64
    });
    for output in outputs.into_inner().unwrap() {
        check(output.as_ref(), changes, rounds);
    }
    ns
}

// A complete replacement can skip copying the old bytes. For a patch,
// make_mut preserves them by cloning the shared block before the write.
fn retain(size: usize, n: usize, changed: usize, threaded: bool, share: bool) -> f64 {
    let changes = [vec![1; changed], vec![2; changed]];
    let empty = || vec![0; size].into_boxed_slice();
    let patch = |v: &mut Box<[u8]>, bytes: &[u8]| v[..changed].copy_from_slice(bytes);
    match (threaded, share) {
        (false, false) => local(empty(), n, &changes, patch),
        (true, false) => across(empty, n, &changes, patch),
        (false, true) => local(Rc::<[u8]>::from(empty()), n, &changes, |v, bytes| {
            if changed == size {
                *v = Rc::from(bytes);
            } else {
                Rc::make_mut(v)[..changed].copy_from_slice(bytes);
            }
        }),
        (true, true) => across(
            || Arc::<[u8]>::from(empty()),
            n,
            &changes,
            |v, bytes| {
                if changed == size {
                    *v = Arc::from(bytes);
                } else {
                    Arc::make_mut(v)[..changed].copy_from_slice(bytes);
                }
            },
        ),
    }
}

// D3. After selection, either fill one resolver field for all readers
// or publish the candidate number. Each reader uses the first word.
// Hide the published slot from the optimiser between independent reads.
fn reference<const N: usize>(readers: usize, link: bool) -> f64 {
    let source = [value::<N>(1), value::<N>(2)];
    let mut field = value::<N>(3);
    let read = |v: &[u8; N]| black_box(*v.first_chunk::<8>().unwrap());
    if link {
        time(100_000, |i| {
            let at = black_box(i);
            for _ in 0..readers {
                read(&source[*black_box(&at)]);
            }
        })
    } else {
        // Bound the amount copied per sample for large values.
        let rounds = (64 * 1024 * 1024 / N).min(100_000);
        time(rounds, |i| {
            *field = *source[black_box(i)];
            for _ in 0..readers {
                read(black_box(&*field));
            }
        })
    }
}

fn compare(key: &str, prefer_copy: bool, measure: impl Fn(bool) -> f64) {
    // Warm both paths. Alternate which runs first to share changes in load.
    measure(false);
    measure(true);
    let mut copies = [0.; 7];
    let mut others = [0.; 7];
    for (round, (copy, other)) in copies.iter_mut().zip(&mut others).enumerate() {
        if round % 2 == 0 {
            *copy = measure(false);
            *other = measure(true);
        } else {
            *other = measure(true);
            *copy = measure(false);
        }
    }
    let [copy, other] = [copies, others].map(|mut times| {
        times.sort_by(f64::total_cmp);
        times[3]
    });
    let (chosen, alternative) = if prefer_copy {
        (copy, other)
    } else {
        (other, copy)
    };
    let flag = if chosen > 1.2 * alternative {
        " REVISIT"
    } else {
        ""
    };
    let prefix = format!("{key} ");
    let [mac, linux] = [
        include_str!("decisions/macos.txt"),
        include_str!("decisions/linux-loaded.txt"),
    ]
    .map(|table| {
        table
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("missing recorded measurement for {key}"))
    });
    println!("{key} {copy:.2} {other:.2}    {mac}    {linux}{flag}");
}

fn matrix(load: &str) {
    fn size<const N: usize>(load: &str) {
        for n in [1, 4, 10] {
            let case = format!("{load} {N} {n}");
            for changed in [1, N / 2, N] {
                compare(&format!("D1 {case} {changed}"), true, |b| {
                    retain(N, n, changed, false, b)
                });
                compare(&format!("D2 {case} {changed}"), true, |b| {
                    retain(N, n, changed, true, b)
                });
            }
            compare(&format!("D3 {case} -"), N <= 16, |b| reference::<N>(n, b));
        }
    }
    size::<8>(load);
    size::<16>(load);
    size::<32>(load);
    size::<64>(load);
    size::<256>(load);
    size::<4096>(load);
    size::<1048576>(load);
}

fn main() {
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    println!("ns/publication, other = D1 Rc, D2 Arc, D3 link");
    println!(
        "id load bytes readers changed copy other    macOS copy other    Linux (loaded) copy other"
    );
    matrix("idle");

    let jobs = thread::available_parallelism().unwrap().get().div_ceil(2);
    println!("Adding {jobs} CPU workers");
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                let mut x = 1u64;
                while !done.load(Ordering::Relaxed) {
                    x = black_box(x.wrapping_mul(3).wrapping_add(1));
                }
            });
        }
        // Stop the load even if a measurement fails its value checks.
        let result = std::panic::catch_unwind(|| matrix("busy"));
        done.store(true, Ordering::Relaxed);
        if let Err(error) = result {
            std::panic::resume_unwind(error);
        }
    });
}
