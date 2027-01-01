//! D4. The spinning one-way trial from shm-proto (3e6df8586), with
//! a single segment and a seqlock alternative, outside the engine.
#![allow(unsafe_code, reason = "map a private segment and read the raw clock")]

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use std::hint::{black_box, spin_loop};
use std::os::fd::AsFd;
use std::process::{Command, Stdio};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU64, Ordering::*, fence};

const HEADER: usize = 64;
const FRAME: usize = 16;
const MSG: u64 = 1 << 32;
const SIZES: [usize; 7] = [8, 16, 32, 64, 256, 4096, 1048576];

fn now() -> u64 {
    // The standard monotonic clock on macOS rounded short reads to zero.
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the OS writes into one valid timespec.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut t) };
    assert_eq!(result, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

// sys.rs. The parent creates one private unlinked file and passes the
// descriptor as stdin. Only this program maps it and nobody resizes it.
struct Region {
    base: NonNull<u8>,
    len: usize,
}

impl Region {
    fn map(file: impl AsFd, len: usize) -> Self {
        assert_eq!(rustix::fs::fstat(&file).unwrap().st_size, len as i64);
        // SAFETY: fresh, page-aligned mapping with a fixed extent.
        let base = unsafe {
            mmap(
                ptr::null_mut(),
                len,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::SHARED,
                file,
                0,
            )
            .unwrap()
        };
        Self {
            base: NonNull::new(base.cast()).unwrap(),
            len,
        }
    }

    fn word(&self, off: usize) -> &AtomicU64 {
        assert!(off.is_multiple_of(8) && off <= self.len - 8);
        // SAFETY: aligned in bounds, no overlapping non-atomic accesses
        // during this borrow. The mapping outlives the reference.
        unsafe { AtomicU64::from_ptr(self.base.as_ptr().add(off).cast()) }
    }

    // log.rs W1 and W2. One writer, monotonically increasing offsets.
    fn append(&mut self, off: usize, seq: u64, bytes: &[u8]) {
        let end = off + FRAME + bytes.len();
        assert!(end <= self.len - 8);
        self.word(off + 8).store(seq, Relaxed);
        // SAFETY: the parent writes each payload once before committing
        // it. The private source cannot overlap the checked destination.
        unsafe {
            ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.base.as_ptr().add(off + FRAME),
                bytes.len(),
            );
        }
        self.word(end).store(0, Relaxed);
        self.word(off).store(MSG | bytes.len() as u64, Release);
    }

    fn poll(&self, off: usize, seq: u64, size: usize) -> Option<u64> {
        let commit = self.word(off).load(Acquire);
        if commit == 0 {
            return None;
        }
        assert_eq!(commit, MSG | size as u64);
        assert_eq!(self.word(off + 8).load(Relaxed), seq);
        assert!(off + FRAME + size <= self.len);
        // SAFETY: the acquire observed the commit. The checked payload
        // is frozen until every reader exits (sys.rs A3).
        let bytes =
            unsafe { std::slice::from_raw_parts(self.base.as_ptr().add(off + FRAME), size) };
        Some(quote(bytes, seq))
    }

    // Check the extent once per copy. All slot accesses must be atomic
    // even for attempts the second version check rejects.
    fn payload(&self, size: usize) -> &[AtomicU64] {
        assert_eq!(self.len, HEADER + 8 + size);
        // SAFETY: the slot starts after the aligned version word. Its
        // backing file has a fixed size and outlives this borrow.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr().add(HEADER + 8).cast(), size / 8) }
    }

    // Even versions count completed writes. Odd means a write is underway.
    fn overwrite(&self, seq: u64, bytes: &[u8]) {
        self.word(HEADER).store(seq * 2 - 1, Relaxed);
        fence(Release);
        for (dest, word) in self
            .payload(bytes.len())
            .iter()
            .zip(bytes.as_chunks::<8>().0)
        {
            dest.store(u64::from_ne_bytes(*word), Relaxed);
        }
        self.word(HEADER).store(seq * 2, Release);
    }

    fn latest(&self, seen: u64, copy: &mut [u8]) -> Option<(u64, u64)> {
        let version = self.word(HEADER).load(Acquire);
        if !version.is_multiple_of(2) || version / 2 <= seen {
            return None;
        }
        for (src, word) in self
            .payload(copy.len())
            .iter()
            .zip(copy.as_chunks_mut::<8>().0)
        {
            *word = src.load(Relaxed).to_ne_bytes();
        }
        // If any load saw the next write, the two fences order that
        // writer's odd version before this check. Discard the copy.
        fence(Acquire);
        if self.word(HEADER).load(Relaxed) != version {
            return None;
        }
        Some((version / 2, quote(black_box(copy), version / 2)))
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: this owns the exact mapping, with no surviving borrows.
        unsafe { munmap(self.base.as_ptr().cast(), self.len).unwrap() }
    }
}

fn quote(bytes: &[u8], seq: u64) -> u64 {
    if bytes.len() >= 16 {
        assert_eq!(*bytes.last_chunk::<8>().unwrap(), seq.to_ne_bytes());
    }
    u64::from_ne_bytes(*bytes.first_chunk::<8>().unwrap())
}

// Bound the segment for 1 MiB frames. Keep 200 samples after warmup
// in that case and 2,000 otherwise, at the same cadence on both paths.
fn messages(size: usize) -> usize {
    if size == 1 << 20 { 220 } else { 2200 }
}

fn extent(size: usize, slot: bool) -> usize {
    HEADER
        + if slot {
            8 + size
        } else {
            messages(size) * (FRAME + size) + 8
        }
}

/// Child invocation. Spinning keeps the same path on macOS and Linux.
pub(super) fn reader() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--reader") {
        return false;
    }
    let size: usize = args.next().unwrap().parse().unwrap();
    let slot = args.next().unwrap().parse().unwrap();
    assert!(SIZES.contains(&size));
    let region = Region::map(std::io::stdin(), extent(size, slot));
    let count = messages(size);
    let warm = count / 11;
    let mut times = Vec::with_capacity(count);
    let mut copy = vec![0; size];
    let mut seen = 0;
    let mut spins = 0u16;
    // Touch pages before the start signal. The writer cannot publish
    // until every reader has finished touching the empty segment.
    for off in (0..region.len).step_by(4096) {
        region.word(off).load(Relaxed);
    }
    region.word(0).fetch_add(1, Release);
    // The writer holds the read end of our results pipe until we exit.
    // Poll only for closure, occasionally, outside successful reads.
    let stdout = std::io::stdout();
    // macOS needs write interest to report a broken pipe.
    let mut pipe = [PollFd::new(&stdout, PollFlags::OUT)];
    while seen < count as u64 {
        let sample = if slot {
            region.latest(seen, &mut copy)
        } else {
            let off = HEADER + seen as usize * (FRAME + size);
            region.poll(off, seen + 1, size).map(|t| (seen + 1, t))
        };
        if let Some((seq, sent)) = sample {
            let latency = now() - sent;
            if seq > warm as u64 {
                times.push(latency);
            }
            seen = seq;
        } else {
            spin_loop();
            spins = spins.wrapping_add(1);
            if spins == 0 {
                match poll(&mut pipe, Some(&Timespec::default())) {
                    Ok(_) => assert!(
                        !pipe[0]
                            .revents()
                            .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL),
                        "writer closed the results pipe"
                    ),
                    Err(rustix::io::Errno::INTR) => {}
                    Err(e) => panic!("poll results pipe: {e}"),
                }
            }
        }
    }
    times.sort_unstable();
    let n = times.len();
    println!(
        "{} {} {}",
        times[n / 2],
        times[n * 99 / 100],
        count - warm - n
    );
    true
}

// bin/bench.rs: launch copies of this executable and use the reader in
// the middle by median latency. Count skipped quotes across all readers.
fn run(size: usize, n: usize, slot: bool) -> [u64; 3] {
    let file = tempfile::tempfile().unwrap();
    let len = extent(size, slot);
    file.set_len(len as u64).unwrap();
    let mut region = Region::map(&file, len);
    // Fault in writable pages before launching readers. Otherwise the
    // growing log pays first-touch costs that the reused slot avoids.
    for off in (0..len).step_by(4096) {
        region.word(off).store(0, Relaxed);
    }
    let mut children: Vec<_> = (0..n)
        .map(|_| {
            Command::new(std::env::current_exe().unwrap())
                .args(["--reader", &size.to_string(), &slot.to_string()])
                .stdin(file.try_clone().unwrap())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    while region.word(0).load(Acquire) != n as u64 {
        for child in &mut children {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("reader exited during startup: {status}");
            }
        }
        spin_loop();
    }
    let mut bytes = vec![0; size];
    let gap = if size >= 1 << 20 { 500_000 } else { 50_000 };
    for i in 0..messages(size) {
        let seq = i as u64 + 1;
        *bytes.last_chunk_mut::<8>().unwrap() = seq.to_ne_bytes();
        let sent = now();
        *bytes.first_chunk_mut::<8>().unwrap() = sent.to_ne_bytes();
        if slot {
            region.overwrite(seq, &bytes);
        } else {
            region.append(HEADER + i * (FRAME + size), seq, &bytes);
        }
        while now() < sent + gap {
            spin_loop();
        }
    }
    let mut rows: Vec<[u64; 3]> = children
        .into_iter()
        .map(|child| {
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            let s = String::from_utf8(out.stdout).unwrap();
            let mut fields = s.split_whitespace();
            std::array::from_fn(|_| fields.next().unwrap().parse().unwrap())
        })
        .collect();
    rows.sort_unstable();
    let [p50, p99, _] = rows[n / 2];
    [p50, p99, rows.iter().map(|r| r[2]).sum()]
}

fn report(load: &str, size: usize, n: usize) {
    let [mut logs, mut slots] = super::paired::<3, _>(|slot| run(size, n, slot));
    // Require the same improvement in a majority of the paired trials
    // and for the middle runs. A fast reader can miss whole versions.
    let faster = |[a, b, _]: [u64; 3], [x, y, _]: [u64; 3]| a * 5 > x * 6 && y <= b;
    let wins = logs
        .iter()
        .zip(slots)
        .filter(|&(&l, s)| faster(l, s))
        .count();
    logs.sort_unstable();
    slots.sort_unstable();
    assert!(logs.iter().all(|row| row[2] == 0));
    let [a, b, _] = logs[1];
    let [x, y, _] = slots[1];
    let skipped: u64 = slots.iter().map(|r| r[2]).sum();
    let flag = if faster(logs[1], slots[1]) && wins >= 2 && skipped == 0 {
        "REVISIT"
    } else {
        "-"
    };
    let key = format!("D4 {load} {size} {n} ");
    let recorded = include_str!("macos-process.txt")
        .lines()
        .find_map(|line| line.strip_prefix(&key))
        .expect("missing D4 measurement");
    super::note(&key, flag, &[recorded]);
    println!("{key}{a} {b} {x} {y} {skipped} {wins}/3 {flag}    {recorded}");
}

/// Report one-way latency and lost updates at the same sizes as D1–D3.
pub(super) fn matrix(load: &str) {
    println!("ns from writer timestamp to a validated quote in another process");
    print!("id load bytes readers");
    for run in ["current", "macOS1", "macOS2", "macOS3"] {
        print!("    {run}_log_p50 log_p99 slot_p50 slot_p99 skipped wins {run}_flag");
    }
    println!();
    for size in SIZES {
        for n in [1, 4, 10] {
            report(load, size, n);
        }
    }
}
