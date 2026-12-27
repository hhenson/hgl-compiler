//! D1 and D2 with the engine's list and long text representations (#3759).
//! Both comparisons count atomically, even on the publishing thread.

use std::sync::Arc;

use hgl_engine::types::Str;

use super::{check, compare, measure};

// A price history. Patch a whole number of samples, or replace the series.
// TYPE-1 lists use Vec in the engine. The alternative shares a single slice.
fn list(bytes: usize, changed: usize, readers: usize, threaded: bool, share: bool) -> f64 {
    let len = bytes / size_of::<i64>();
    let count = changed / size_of::<i64>();
    let changes = [vec![101_i64; count], vec![102; count]];
    if share {
        measure(
            threaded,
            readers,
            bytes,
            || Arc::<[i64]>::from(vec![0; len]),
            |v, i| {
                if count == len {
                    *v = Arc::from(&changes[i][..]);
                } else {
                    Arc::make_mut(v)[..count].copy_from_slice(&changes[i]);
                }
            },
            |v, version| check(v, &changes, version),
        )
    } else {
        measure(
            threaded,
            readers,
            bytes,
            || vec![0; len],
            |v, i| v[..count].copy_from_slice(&changes[i]),
            |v, version| check(v, &changes, version),
        )
    }
}

// TYPE-1 str. Compare a reusable owned String with the actual immutable
// Str. ASCII makes every patch boundary a valid UTF-8 boundary.
fn text(bytes: usize, changed: usize, readers: usize, threaded: bool, share: bool) -> f64 {
    let initial = "0".repeat(bytes);
    let kept = bytes - changed;
    let changes = ["A".repeat(changed), "B".repeat(changed)];
    let verify = |value: &str, version: usize| {
        let (prefix, tail) = value.split_at(kept);
        assert_eq!(prefix, &initial[..kept]);
        assert_eq!(tail, changes[(version - 1) % 2]);
    };
    if share {
        let mut scratch = String::with_capacity(bytes);
        measure(
            threaded,
            readers,
            bytes,
            || Str::from(initial.as_str()),
            |v, i| {
                // Str has no in-place edit. Only a patch needs the old prefix.
                *v = if kept == 0 {
                    Str::from(changes[i].as_str())
                } else {
                    scratch.clear();
                    scratch.push_str(&v.as_str()[..kept]);
                    scratch.push_str(&changes[i]);
                    Str::from(scratch.as_str())
                };
            },
            |v, version| verify(v.as_str(), version),
        )
    } else {
        measure(
            threaded,
            readers,
            bytes,
            || initial.clone(),
            |v, i| {
                v.truncate(kept);
                v.push_str(&changes[i]);
            },
            |v, version| verify(v, version),
        )
    }
}

/// Compare full and partial writes for payloads above the inline text limit.
pub(super) fn matrix(load: &str) {
    println!("Typed D1 and D2, ns/publication, other = Arc. Linux pending.");
    println!(
        "id load bytes readers changed current_copy current_other pairs current_flag    \
         macOS1_copy other pairs macOS1_flag    macOS2_copy other pairs macOS2_flag    \
         macOS3_copy other pairs macOS3_flag"
    );
    for bytes in [32, 64, 256, 4096, 1048576] {
        for readers in [1, 4, 10] {
            for (id, threaded) in [("D1", false), ("D2", true)] {
                for changed in [size_of::<i64>(), bytes / 2, bytes] {
                    compare(
                        &format!("{id}-list {load} {bytes} {readers} {changed}"),
                        true,
                        |share| list(bytes, changed, readers, threaded, share),
                    );
                }
                for changed in [1, bytes / 2, bytes] {
                    compare(
                        &format!("{id}-str {load} {bytes} {readers} {changed}"),
                        true,
                        |share| text(bytes, changed, readers, threaded, share),
                    );
                }
            }
        }
    }
}
