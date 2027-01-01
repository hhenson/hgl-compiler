//! The record of what each run of a test published, by which two targets are
//! compared: the file `hgl test --target TARGET --record FILE` writes. Its
//! form is in `docs/architecture/runner.md`, "The record of a run".
//!
//! The runtime library's test host gives the lines of the runs in its
//! results file (`hglrt/record.h`), each with its test's number and the
//! generated line of its statement. This file has the test's full name and
//! the line of the HGL source in their place, which another target can give
//! too.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use crate::cases::NativeTest;
use crate::results::{Recorded, Said};

/// The file of a run of `hgl test`, empty until the outcomes are known: a
/// command that ends before then leaves no earlier record to be taken for
/// its own.
pub struct RecordFile {
    path: PathBuf,
    /// The name of the target whose runs it has, its first line.
    target: &'static str,
    file: File,
}

/// How a test of the record ended.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Ended {
    Passed,
    /// In the statement at this line of its source, 0 where it is not known.
    Failed(usize),
    /// Its process stopped while it ran.
    Stopped,
    #[default]
    NotRun,
}

/// What the record says of one test: by default, that it was not run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TestRecord {
    /// The lines of its runs, as the file has them.
    runs: Vec<String>,
    ended: Ended,
}

impl TestRecord {
    /// The record of `test`, of which the host wrote `recorded`.
    pub fn of(recorded: &Recorded, test: &NativeTest) -> Self {
        let line = |generated: &str| {
            let generated = generated.parse().ok()?;
            test.source_line(generated)
        };
        Self {
            runs: recorded
                .runs
                .iter()
                .map(|run| match run.strip_prefix("eval ") {
                    Some(generated) => format!("eval {}", line(generated).unwrap_or(0)),
                    None => run.clone(),
                })
                .collect(),
            ended: match &recorded.said {
                Some(Said::Passed) => Ended::Passed,
                Some(Said::Failed { line, .. }) => {
                    Ended::Failed(line.and_then(|line| test.source_line(line)).unwrap_or(0))
                }
                Some(Said::Unloaded(_)) => Ended::NotRun,
                None if recorded.started => Ended::Stopped,
                None => Ended::NotRun,
            },
        }
    }

    /// The last line of the test: how it ended.
    pub fn ending(&self) -> String {
        match self.ended {
            Ended::Passed => "passed".to_string(),
            Ended::Failed(line) => format!("failed {line}"),
            Ended::Stopped => "stopped".to_string(),
            Ended::NotRun => "not run".to_string(),
        }
    }

    /// The same runs, of a test ended at its time limit (TST-17).
    pub fn timed_out(self) -> Self {
        Self {
            ended: Ended::Failed(0),
            ..self
        }
    }
}

impl RecordFile {
    /// Makes the file at `path` for runs on `target`, or empties the one there.
    pub fn create(path: &Path, target: &'static str) -> Result<Self, String> {
        // Hold the exclusive lock through write. Clearing before locking
        // could leave another run's longer suffix after a shorter record.
        let open = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path);
        match open.and_then(|file| {
            file.try_lock()?;
            file.set_len(0)?;
            Ok(file)
        }) {
            Ok(file) => Ok(Self {
                path: path.to_path_buf(),
                target,
                file,
            }),
            Err(error) => Err(unwritten(path, &error)),
        }
    }

    /// Compares the open record's identity with the file at `path`.
    #[cfg(unix)]
    pub(crate) fn shares_file_with(&self, path: &Path) -> io::Result<bool> {
        use std::os::unix::fs::MetadataExt;

        // A file's device and inode identify it even through another mount.
        // Reading metadata also works for files that cannot be opened for reading.
        let other = path.metadata()?;
        let record = self.file.metadata()?;
        Ok((record.dev(), record.ino()) == (other.dev(), other.ino()))
    }

    /// Compares the open record's identity with the file at `path`.
    #[cfg(not(unix))]
    pub(crate) fn shares_file_with(&self, path: &Path) -> io::Result<bool> {
        let other = same_file::Handle::from_path(path)?;
        let record = same_file::Handle::from_file(self.file.try_clone()?)?;
        Ok(record == other)
    }

    /// Writes `tests`, each with its full name, in their order.
    pub fn write(mut self, tests: &[(&str, TestRecord)]) -> Result<(), String> {
        self.file
            .write_all(text(self.target, tests).as_bytes())
            .map_err(|error| unwritten(&self.path, &error))
    }
}

fn unwritten(path: &Path, error: &std::io::Error) -> String {
    format!("the record {} cannot be written: {error}", path.display())
}

/// The text of the record of `tests` on `target`.
fn text(target: &str, tests: &[(&str, TestRecord)]) -> String {
    let mut text = format!("target {target}\n");
    for (name, test) in tests {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "test {name}");
        for run in &test.runs {
            let _ = writeln!(text, "{run}");
        }
        let _ = writeln!(text, "{}", test.ending());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::read_results;

    #[test]
    fn a_competing_writer_cannot_clear_an_open_record() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("r");
        let mut first = RecordFile::create(&path, "hgraph").unwrap();
        io::Write::write_all(&mut first.file, b"first").unwrap();
        assert!(RecordFile::create(&path, "hgraph").is_err());
        drop(first);
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        let second = RecordFile::create(&path, "hgraph").unwrap();
        second.write(&[]).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"target hgraph\n");
    }

    /// A test of two statements, written at lines 40 and 52 of the generated
    /// file.
    fn test() -> NativeTest {
        NativeTest {
            module: "demo.a".into(),
            stem: "demo_a".into(),
            timeout: None,
            statements: vec![
                (40, "C:/demo/a.hgl:7:5".into()),
                (52, "C:/demo/a.hgl:9:5".into()),
            ],
        }
    }

    /// The generated lines become the source's, and each outcome is written
    /// as the file has it.
    #[test]
    fn the_record_names_tests_and_source_lines() {
        let recorded = read_results(
            "start 0\neval 0 43\ncell 0 0 a\\nb  c\nended 0\neval 0 52\nbroke 0 -\npassed 0\n\
             start 1\nfailed 1 52 said\nunloaded 2 gone\nstart 3\neval 3 40\ncell 3 0 cut off",
            5,
        );
        let tests: Vec<_> = ["m::a", "m::b", "m::c", "m::d", "m::e"]
            .into_iter()
            .zip(
                recorded
                    .iter()
                    .map(|recorded| TestRecord::of(recorded, &test())),
            )
            .collect();
        assert_eq!(
            text("hgraph", &tests),
            "target hgraph\n\
             test m::a\neval 7\ncell 0 a\\nb  c\nended\neval 9\nbroke -\npassed\n\
             test m::b\nfailed 9\n\
             test m::c\nnot run\n\
             test m::d\neval 7\nstopped\n\
             test m::e\nnot run\n"
        );
        assert_eq!(tests[3].1.clone().timed_out().ended, Ended::Failed(0));
    }

    /// A command that ends early leaves an empty file, which is no record.
    #[test]
    fn an_earlier_record_is_emptied() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("record.txt");
        std::fs::write(&path, "target hgraph\n").unwrap();
        let file = RecordFile::create(&path, "hgraph").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        file.write(&[("m::a", TestRecord::default())]).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "target hgraph\ntest m::a\nnot run\n"
        );
        assert!(RecordFile::create(&directory.path().join("absent/record.txt"), "hgraph").is_err());
    }
}
