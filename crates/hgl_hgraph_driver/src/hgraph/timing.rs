//! Collect Ninja timing under the workspace lock for the packed SDK step.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) struct Timing {
    directory: PathBuf,
    start: u128,
    clock: Instant,
}

impl Timing {
    pub(super) fn start() -> Option<Self> {
        Some(Self {
            directory: std::env::var_os("HGL_PACKED_SDK_TIMING")
                .filter(|path| !path.is_empty())?
                .into(),
            start: now(),
            clock: Instant::now(),
        })
    }

    pub(super) fn ninja(self, path: &Path, before: &[u8], runtime: bool) {
        self.write(|out| {
            if runtime {
                writeln!(out, "runtime-build")?;
            }
            match fs::read(path) {
                Ok(after) => {
                    if summarize(before, &after, runtime, self.start, &mut *out)? {
                        writeln!(out, "warning\tincomplete Ninja log {}", path.display())?;
                    }
                    Ok(())
                }
                Err(error) => writeln!(out, "warning\t{}: {error}", path.display()),
            }
        });
    }

    /// A runtime library is ready for a toolchain: `taken` from the kept
    /// ones, or built. The time holds the key and the copies too, so that
    /// a cold and a warm run compare (#4138).
    pub(super) fn library(self, taken: bool) {
        let kind = if taken { "taken" } else { "built" };
        let elapsed = self.clock.elapsed().as_millis();
        self.write(|out| writeln!(out, "runtime-{kind}\t{elapsed}"));
    }

    pub(super) fn header(self) {
        let end = self.start + self.clock.elapsed().as_millis();
        self.write(|out| writeln!(out, "header\t{}\t{end}", self.start));
    }

    fn write(&self, write: impl FnOnce(&mut fs::File) -> io::Result<()>) {
        let result = (|| {
            let mut file = tempfile::NamedTempFile::new_in(&self.directory)?;
            write(file.as_file_mut())?;
            file.keep().map_err(|error| error.error)?;
            Ok::<_, io::Error>(())
        })();
        if let Err(error) = result {
            eprintln!("SDK timing: {error}");
        }
    }
}

fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn rows(log: &[u8]) -> impl Iterator<Item = &[u8]> {
    // Ignore the header and a final row without its newline.
    log.split_inclusive(|&byte| byte == b'\n')
        .skip(1)
        .filter_map(|line| line.strip_suffix(b"\n"))
}

fn summarize(
    before: &[u8],
    after: &[u8],
    runtime: bool,
    start: u128,
    mut out: impl Write,
) -> io::Result<bool> {
    if !matches!(
        after.split_inclusive(|&byte| byte == b'\n').next(),
        Some(b"# ninja log v5\n" | b"# ninja log v6\n" | b"# ninja log v7\n")
    ) {
        return Ok(true);
    }
    let mut cut = !after.ends_with(b"\n");
    let mut old = HashMap::new();
    // Ninja can recompact its log before adding new rows.
    let appended = after.starts_with(before) && before.ends_with(b"\n");
    if !appended {
        for row in rows(before) {
            *old.entry(row).or_insert(0usize) += 1;
        }
    }
    let mut edges = HashSet::new();
    for row in rows(after).skip(if appended { rows(before).count() } else { 0 }) {
        if let Some(count) = old.get_mut(row).filter(|count| **count != 0) {
            *count -= 1;
            continue;
        }
        let Ok(row) = std::str::from_utf8(row) else {
            cut = true;
            continue;
        };
        let fields: Vec<_> = row.split('\t').collect();
        let [begin, end, mtime, output, hash] = fields.as_slice() else {
            cut = true;
            continue;
        };
        let (Ok(begin), Ok(end), Ok(_), Ok(_)) = (
            begin.parse::<u64>(),
            end.parse::<u64>(),
            mtime.parse::<i64>(),
            u64::from_str_radix(hash, 16),
        ) else {
            cut = true;
            continue;
        };
        if end < begin || output.is_empty() {
            cut = true;
            continue;
        }
        let kind = if runtime {
            "runtime"
        } else if output.ends_with(".pch") || output.ends_with(".gch") {
            "header"
        } else if output.ends_with(".o") {
            "unit"
        } else {
            "link"
        };
        // CMake can list multiple output names for one command.
        if edges.insert((kind, begin, end, *hash)) {
            let begin = start + u128::from(begin);
            let end = start + u128::from(end);
            writeln!(out, "{kind}\t{begin}\t{end}")?;
        }
    }
    Ok(cut)
}

#[test]
fn keeps_new_complete_rows_in_a_cut_log() {
    let before = b"# ninja log v5\n0\t1\t0\tbin/old\t1\n";
    let mut after = before.to_vec();
    after.extend_from_slice(
        b"1\t3\t0\tmodules/core.h.gch\t2\n3\t7\t0\tobj/unit.o\t3\n7\t9\t0\tbin/test\t4\n9\t",
    );
    let mut out = Vec::new();
    assert!(summarize(before, &after, false, 100, &mut out).unwrap());
    assert_eq!(out, b"header\t101\t103\nunit\t103\t107\nlink\t107\t109\n");
}

#[test]
fn handles_compaction_and_counts_multi_output_edges_once() {
    let before = b"# ninja log v6\n0\t1\t0\told.o\t1\n0\t2\t0\tkept.o\t2\n";
    let after = b"# ninja log v6\n0\t2\t0\tkept.o\t2\n5\t7\t0\tlib.so\t3\n5\t7\t0\tlib.so.1\t3\n";
    let mut out = Vec::new();
    assert!(!summarize(before, after, true, 100, &mut out).unwrap());
    assert_eq!(out, b"runtime\t105\t107\n");
}

#[test]
fn accepts_the_ninja_113_log_header() {
    let log = b"# ninja log v7\n1\t3\t0\tobj/unit.o\t123abcd\n";
    let mut out = Vec::new();
    assert!(!summarize(&[], log, false, 100, &mut out).unwrap());
    assert_eq!(out, b"unit\t101\t103\n");
}
