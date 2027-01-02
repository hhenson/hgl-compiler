//! D1–D4 in docs/design/hgl-rust/DECISIONS.md. Standalone cost comparisons
//! for the runtime design, outside the graph and the test gate.
//! Run cargo bench -p hgl_engine --bench decisions.

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "decisions/process.rs"]
mod process;

use std::collections::BTreeMap;
use std::hint::black_box;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

#[path = "decisions/typed.rs"]
mod typed;

// Each entry with a REVISIT row in this run: how many, and the cases that
// no recorded run of the same table had flagged. A static spares every
// measurement function a parameter for it.
static REVISIT: Mutex<BTreeMap<String, (usize, Vec<String>)>> = Mutex::new(BTreeMap::new());

// `key` is the start of a printed row, the entry's id and then its case.
fn note(key: &str, flag: &str, recorded: &[&str]) {
    if flag != "REVISIT" {
        return;
    }
    let (id, case) = key.trim_end().split_once(' ').unwrap();
    let mut entries = REVISIT.lock().unwrap();
    let (count, new) = entries.entry(id.to_owned()).or_default();
    *count += 1;
    if !recorded.iter().any(|row| row.contains("REVISIT")) {
        new.push(case.to_owned());
    }
}

fn summary() {
    println!("Entries whose condition failed in this run. DECISIONS.md says when to act.");
    let entries = REVISIT.lock().unwrap();
    if entries.is_empty() {
        println!("none");
    }
    for (id, (count, new)) in entries.iter() {
        println!(
            "{id} REVISIT rows: {count}, not recorded before: {}",
            new.len()
        );
        for case in new {
            println!("    {id} {case}");
        }
    }
}

fn time(rounds: usize, mut publish: impl FnMut(usize)) -> f64 {
    let start = Instant::now();
    for i in 0..rounds {
        publish(i & 1);
    }
    start.elapsed().as_secs_f64() * 1e9 / rounds as f64
}

// D1. One output and a previous value per holder. Retaining an inline
// array copies its bytes. Rc::clone_from takes another counted share.
fn local<T: Clone>(
    mut output: T,
    readers: usize,
    bytes: usize,
    mut write: impl FnMut(&mut T, usize),
    check: impl Fn(&T, usize) + Sync,
) -> f64 {
    let mut held = vec![output.clone(); readers];
    let rounds = (32 * 1024 * 1024 / (bytes * readers)).clamp(16, 20_000);
    let ns = time(rounds, |i| {
        for slot in &mut held {
            slot.clone_from(&output);
        }
        write(&mut output, i);
        black_box(&held);
        black_box(&output);
    });
    check(&output, rounds);
    for slot in held {
        check(&slot, rounds - 1);
    }
    ns
}

// The retained version must still have the previous prefix. Both it
// and the new version must have the original suffix.
fn check<T: std::fmt::Debug + PartialEq + Default>(
    value: &[T],
    changes: &[Vec<T>; 2],
    version: usize,
) {
    let expected = &changes[(version - 1) % 2];
    let (prefix, tail) = value.split_at(expected.len());
    assert_eq!(prefix, expected);
    assert!(tail.iter().all(|b| *b == T::default()));
}

// D2. Each reader keeps the old batch through the next write. Measure
// inside each lock, outside the barriers. The parallel read phase costs
// the longest reader's work, followed by the writer's work.
fn across<T: Clone + Send + Sync>(
    new: impl Fn() -> T,
    readers: usize,
    bytes: usize,
    mut write: impl FnMut(&mut T, usize),
    check: impl Fn(&T, usize) + Sync,
) -> f64 {
    // The first write leaves a shared previous generation to release
    // during the next read. Discard that first round before summarising.
    const ROUNDS: usize = 32;
    let batch = (512 * 1024 / bytes).clamp(1, 1024);
    let outputs = RwLock::new((0..batch).map(|_| new()).collect::<Vec<_>>());
    let phase = Barrier::new(readers + 1);
    let mut work: [Duration; ROUNDS] = thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..readers {
            // Arc readers begin with the publisher's blocks. No private
            // allocations to free when the first batch arrives.
            let mut held = outputs.read().unwrap().clone();
            let (outputs, phase, check) = (&outputs, &phase, &check);
            workers.push(scope.spawn(move || {
                let mut reads = [Duration::ZERO; ROUNDS];
                for elapsed in &mut reads {
                    phase.wait();
                    let published = outputs.read().unwrap();
                    let start = Instant::now();
                    held.clone_from_slice(&published);
                    *elapsed = start.elapsed();
                    drop(published);
                    black_box(&held);
                    phase.wait();
                }
                phase.wait();
                for slot in held {
                    check(&slot, ROUNDS - 1);
                }
                reads
            }));
        }
        let mut writes = [Duration::ZERO; ROUNDS];
        for (i, elapsed) in writes.iter_mut().enumerate() {
            phase.wait(); // start the reads
            phase.wait(); // all readers have retained the old batch
            let mut published = outputs.write().unwrap();
            let start = Instant::now();
            for output in published.iter_mut() {
                write(output, i % 2);
            }
            *elapsed = start.elapsed();
        }
        phase.wait(); // readers can check after the final write
        let mut longest = [Duration::ZERO; ROUNDS];
        for worker in workers {
            for (peak, elapsed) in longest.iter_mut().zip(worker.join().unwrap()) {
                *peak = (*peak).max(elapsed);
            }
        }
        std::array::from_fn(|i| longest[i] + writes[i])
    });
    for output in outputs.into_inner().unwrap() {
        check(&output, ROUNDS);
    }
    let measured = &mut work[1..];
    measured.sort_unstable();
    measured[measured.len() / 2].as_secs_f64() * 1e9 / batch as f64
}

// Use the same atomic write for byte buffers and price lists. A complete
// replacement skips the old slice. For a patch, make_mut preserves its tail.
fn shared_slice<T>(threaded: bool, readers: usize, len: usize, changes: &[Vec<T>; 2]) -> f64
where
    T: Copy + Default + PartialEq + std::fmt::Debug + Send + Sync,
{
    measure(
        threaded,
        readers,
        len * size_of::<T>(),
        || Arc::<[T]>::from(vec![T::default(); len]),
        |v, i| {
            let patch = changes[i].as_slice();
            if patch.len() == len {
                *v = Arc::from(patch);
            } else {
                Arc::make_mut(v)[..patch.len()].copy_from_slice(patch);
            }
        },
        |v, version| check(v, changes, version),
    )
}

// Only the single-thread byte control uses a non-atomic count.
fn retain<const N: usize>(n: usize, changed: usize, threaded: bool, share: bool) -> f64 {
    let changes = [vec![1; changed], vec![2; changed]];
    if !share && N <= 256 {
        // A generated small value lives in its slot. Keep N visible to
        // rustc and store each batch as a contiguous array of values.
        return measure(
            threaded,
            n,
            N,
            || [0; N],
            |v, i| v[..changed].copy_from_slice(&changes[i]),
            |v, version| check(v, &changes, version),
        );
    }
    // For the larger buffers clone_from reuses equal-sized allocations.
    let empty = || vec![0; N].into_boxed_slice();
    if !share {
        measure(
            threaded,
            n,
            N,
            empty,
            |v, i| v[..changed].copy_from_slice(&changes[i]),
            |v, version| check(v, &changes, version),
        )
    } else if threaded {
        shared_slice(threaded, n, N, &changes)
    } else {
        local(
            Rc::<[u8]>::from(empty()),
            n,
            N,
            |v, i| {
                if changed == N {
                    *v = Rc::from(&changes[i][..]);
                } else {
                    Rc::make_mut(v)[..changed].copy_from_slice(&changes[i]);
                }
            },
            |v, version| check(v, &changes, version),
        )
    }
}

// Use the same representation on either thread for every case except
// the original D1 Rc control. Only the publisher needs mutable scratch.
fn measure<T: Clone + Send + Sync>(
    threaded: bool,
    readers: usize,
    bytes: usize,
    new: impl Fn() -> T,
    write: impl FnMut(&mut T, usize),
    check: impl Fn(&T, usize) + Sync,
) -> f64 {
    if threaded {
        across(new, readers, bytes, write, check)
    } else {
        local(new(), readers, bytes, write, check)
    }
}

// D3. Share one timed link loop across all records with the same read
// width. Specialising on record size changed the generated instructions
// for black_box even when the linked reads were identical.
#[inline(never)]
fn linked<const W: usize>(readers: usize, at: &mut usize, source: [&[u8; W]; 2]) -> f64 {
    time(100_000, |i| {
        *at = black_box(i);
        for _ in 0..readers {
            black_box(*source[*black_box(&*at)]);
        }
    })
}

fn reference<const N: usize, const W: usize>(case: &str, readers: usize) {
    // Each slot starts on its own 128-byte line. Align within the heap
    // buffers so even a 1 MiB record never goes through the stack.
    #[repr(C, align(128))]
    struct Index(usize);
    let mut at = Box::new(Index(0));
    let mut buffers = [1u8, 2, 3].map(|byte| vec![byte; N + 127]);
    let [left, right, field] = buffers.each_mut().map(|buf| {
        let offset = buf.as_ptr().align_offset(128);
        buf[offset..].first_chunk_mut::<N>().unwrap()
    });
    let source = [&*left, &*right];
    let quotes = source.map(|v| v.first_chunk::<W>().unwrap());
    compare(&format!("D3 {case} -"), N <= 16, |link| {
        if link {
            return linked(readers, &mut at.0, quotes);
        }
        // Copy the entire record once. Both paths hide the published
        // slot from the optimiser and consume W bytes per reader.
        let rounds = (64 * 1024 * 1024 / N).min(100_000);
        time(rounds, |i| {
            *field = *source[black_box(i)];
            for _ in 0..readers {
                black_box(*black_box(&*field).first_chunk::<W>().unwrap());
            }
        })
    });
}

// Alternate the order to share changes in load. Keep each pair at
// matching indices so callers can count wins before sorting the samples.
fn paired<const N: usize, T: Copy + Default>(mut measure: impl FnMut(bool) -> T) -> [[T; N]; 2] {
    let mut first = [T::default(); N];
    let mut second = [T::default(); N];
    for (round, (a, b)) in first.iter_mut().zip(&mut second).enumerate() {
        if round % 2 == 0 {
            *a = measure(false);
            *b = measure(true);
        } else {
            *b = measure(true);
            *a = measure(false);
        }
    }
    [first, second]
}

fn compare(key: &str, prefer_copy: bool, mut measure: impl FnMut(bool) -> f64) {
    // Warm both paths before the seven timed pairs.
    measure(false);
    measure(true);
    let [copies, others] = paired::<7, _>(measure);
    // Count paired wins before sorting. A few scheduling stalls should
    // not be enough to recommend revisiting a choice.
    let slower = |copy: f64, other: f64| {
        if prefer_copy {
            copy > 1.2 * other
        } else {
            other > 1.2 * copy
        }
    };
    let pairs = copies
        .iter()
        .zip(others)
        .filter(|&(&a, b)| slower(a, b))
        .count();
    let [copy, other] = [copies, others].map(|mut times| {
        times.sort_by(f64::total_cmp);
        times[3]
    });
    let flag = match (slower(copy, other), pairs) {
        (true, 5..) => "REVISIT",
        (true, _) | (false, 5..) => "MIXED",
        _ => "-",
    };
    let prefix = format!("{key} ");
    let recorded = |table: &'static str| {
        table
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("missing recorded measurement for {key}"))
    };
    if key.starts_with("D1-") || key.starts_with("D2-") {
        let mac = recorded(include_str!("decisions/macos-typed.txt"));
        note(key, flag, &[mac]);
        println!("{key} {copy:.2} {other:.2} {pairs}/7 {flag}    {mac}");
        return;
    }
    let recorded_mac = if key.starts_with("D3 ") {
        include_str!("decisions/macos-d3-v3.txt")
    } else {
        include_str!("decisions/macos-v2.txt")
    };
    let [mac, linux, old_mac, old_linux] = [
        recorded_mac,
        include_str!("decisions/linux-v2-v3.txt"),
        include_str!("decisions/macos.txt"),
        include_str!("decisions/linux-loaded.txt"),
    ]
    .map(recorded);
    // The v1 runs flagged by another rule, so they do not count as recorded.
    note(key, flag, &[mac, linux]);
    println!(
        "{key} {copy:.2} {other:.2} {pairs}/7 {flag}    {mac}    {linux}    {old_mac}    {old_linux}"
    );
}

fn matrix(load: &str) {
    println!("ns/publication, other = D1 Rc, D2 Arc, D3 link");
    println!("Recorded macOS and Linux runs 1–3 = v2 for D1 and D2, v3 for D3");
    println!(
        "id load bytes readers changed current_copy current_other pairs current_flag    \
         macOS_copy other pairs macOS_flag    Linux1_copy other pairs Linux1_flag    \
         Linux2_copy other pairs Linux2_flag    Linux3_copy other pairs Linux3_flag    \
         v1_macOS_copy other    v1_Linux_loaded_copy other"
    );
    fn size<const N: usize>(load: &str) {
        for n in [1, 4, 10] {
            let case = format!("{load} {N} {n}");
            for changed in [1, N / 2, N] {
                compare(&format!("D1 {case} {changed}"), true, |b| {
                    retain::<N>(n, changed, false, b)
                });
                compare(&format!("D2 {case} {changed}"), true, |b| {
                    retain::<N>(n, changed, true, b)
                });
            }
            if N == 8 {
                reference::<N, 8>(&case, n);
            } else {
                reference::<N, 16>(&case, n);
            }
        }
    }
    size::<8>(load);
    size::<16>(load);
    size::<32>(load);
    size::<64>(load);
    size::<256>(load);
    size::<4096>(load);
    size::<1048576>(load);
    typed::matrix(load);

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    process::matrix(load);
}

fn main() {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if process::reader() {
        return;
    }
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    println!("D4 skipped (requires Linux or macOS)");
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
    summary();
}
