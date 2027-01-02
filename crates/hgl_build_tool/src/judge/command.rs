//! `hgl_build_tool judge`: runs `hgl test` on each folder of the pack, and
//! gives what it wrote to the judge.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::Args;

use super::publish::{Lock, distinct, inside, publish, rename, writable};
use super::{
    Folder, Layout, Pack, REFERENCE, Ran, expected_of, judge, known_cases, pending_of, recorded,
};
use crate::Result;
use crate::core_gate::{Sources, checked_sources, exit_code, problems_in, run_tests, sources};
use crate::records::Unreadable;

/// The pack's own file, from the workspace's root.
const PACK: &str = "conformance/pack.toml";

/// The lock of those who write expected records, from the workspace's root. It
/// has no content, and Git ignores it. It is not in `target`, as `cargo clean`
/// would take it from a writer that holds it.
const LOCK: &str = "conformance/.judge.lock";

/// Arguments of `hgl_build_tool judge`.
#[derive(Args)]
pub(crate) struct Options {
    /// The target to judge, as `hgl test --target` takes it.
    #[arg(long)]
    target: String,
    /// Only this folder of the pack.
    #[arg(long)]
    folder: Option<String>,
    /// Write the expected records from this run, in which every case must
    /// pass, and judge nothing. Only for hgraph, whose records they are.
    #[arg(long)]
    write_expected: bool,
    #[arg(long, default_value = "hgl")]
    hgl: PathBuf,
    /// The workspace's root, where the pack's paths start.
    #[arg(long, default_value = ".")]
    root: PathBuf,
}

impl Options {
    /// Runs the selected folders and prints what the judge found. Gives
    /// whether there is no fault.
    pub(crate) fn check(&self) -> Result<bool> {
        let read = |path: &Path| {
            let path = self.root.join(path);
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))
        };
        let layout = Layout::read(&read(Path::new(PACK)).map_err(Unreadable)?)
            .map_err(|error| Unreadable(format!("{PACK}: {error}")))?;
        let folders = layout
            .selected(self.folder.as_deref())
            .map_err(Unreadable)?;
        self.check_places(&layout)?;
        // Asked before anything runs, and of each folder again after its run.
        for folder in &folders {
            self.sources_inside(folder)?;
        }
        if self.write_expected {
            // Another target would be held to what it gave itself.
            if self.target != REFERENCE.word() {
                return Err(Unreadable(format!(
                    "--write-expected takes the records of {} alone",
                    REFERENCE.word()
                ))
                .into());
            }
            return self.write(&layout, &folders);
        }
        // Read before anything runs: a wrong list is known at once.
        let pack = Pack::read(&layout, read).map_err(Unreadable)?;
        if !pack.pending.contains_key(&self.target) {
            return Err(Unreadable(format!(
                "{PACK}: it has no pending list for {}",
                self.target
            ))
            .into());
        }
        let mut clean = true;
        for folder in folders {
            let (ran, problems) = self.run(folder)?;
            let verdict = judge(&pack, &self.target, &ran)
                .map_err(|error| Unreadable(format!("{}: {error}", folder.name)))?;
            for problem in &problems {
                println!("{problem}");
            }
            for fault in &verdict.faults {
                println!("{fault}");
            }
            let faults = problems.len() + verdict.faults.len();
            println!(
                "{}: {} passed, {} pending, {faults} faults",
                folder.name, verdict.passed, verdict.pending
            );
            clean &= faults == 0;
        }
        Ok(clean)
    }

    /// Refuses a pack with two names of one file, or with sources that are not
    /// in a directory of the workspace.
    fn check_places(&self, layout: &Layout) -> Result<()> {
        let wrong = |error: String| Unreadable(format!("{PACK}: {error}"));
        let files = layout.files().map(PathBuf::as_path);
        let files: Vec<_> = files
            .chain([PACK, LOCK].map(Path::new))
            .map(|file| self.root.join(file))
            .collect();
        distinct(&files).map_err(wrong)?;
        for folder in &layout.folder {
            let root = inside(&self.root, &self.root.join(&folder.root)).map_err(wrong)?;
            if !root.is_dir() {
                return Err(wrong(format!("{} is no directory", root.display())).into());
            }
        }
        Ok(())
    }

    /// The sources of `folder`. Refuses a root, or a link below it, that leads
    /// outside the workspace: a source there is not part of the commit, so a
    /// result that rests on it says nothing about the commit. `hgl` follows such
    /// a link.
    fn sources_inside(&self, folder: &Folder) -> Result<Sources> {
        let wrong = |error: String| Unreadable(format!("{}: {error}", folder.name));
        let canonical = |path: &Path| {
            path.canonicalize()
                .map_err(|error| wrong(format!("{}: {error}", path.display())))
        };
        let workspace = canonical(&self.root)?;
        let root = self.root.join(&folder.root);
        // The walk follows its root without a check, so each walk needs this one.
        inside(&self.root, &root).map_err(wrong)?;
        let found = checked_sources(&root, |link| {
            if canonical(link)?.starts_with(&workspace) {
                return Ok(());
            }
            let link = link.display();
            Err(wrong(format!("the link {link} leads outside the workspace")).into())
        });
        found.map_err(|error| match error.is::<Unreadable>() {
            true => error,
            false => wrong(error.to_string()).into(),
        })
    }

    /// Writes the expected records, and none unless every folder gives one and
    /// every file can be written. [`publish`] says what a failure leaves.
    fn write(&self, layout: &Layout, folders: &[&Folder]) -> Result<bool> {
        // Asked before the long run too, so that a wrong pack is known at once.
        self.places(layout, folders)?;
        let mut made = Vec::new();
        let mut clean = true;
        for folder in folders {
            let (ran, mut problems) = self.run(folder)?;
            match expected_of(&ran) {
                Ok(text) => made.push((*folder, text)),
                Err(problem) => problems.push(problem),
            }
            for problem in &problems {
                println!("{}: {problem}", folder.name);
            }
            clean &= problems.is_empty();
        }
        if clean {
            let held = Lock::of(&self.root.join(LOCK))?;
            // A link may have changed while the compiler ran. What is checked
            // here is what is written.
            self.check_places(layout)?;
            let places = self.places(layout, folders)?;
            // The other records are read under the lock too: a writer of
            // another folder may have just written one.
            let others = self.others(layout, folders)?;
            let whole = [made.as_slice(), &others].concat();
            let known = known_cases(&whole).map_err(Unreadable)?;
            // A pack that is written folder by folder can list a case of one
            // that is still to come.
            if whole.len() == layout.folder.len() {
                self.check_pending(layout, &known)?;
            }
            // Each folder gave a record, in the order of `folders`.
            let texts = made.into_iter().map(|(_, text)| text);
            let files: Vec<_> = places.into_iter().zip(texts).collect();
            publish(&held, &files, rename)?;
            for (path, _) in &files {
                println!("wrote {}", path.display());
            }
        }
        Ok(clean)
    }

    /// Where the records of `folders` go. Refuses one that may not be written.
    /// The sources are those of every folder: each is as lost as another.
    fn places(&self, layout: &Layout, folders: &[&Folder]) -> Result<Vec<PathBuf>> {
        let mut all = Sources::default();
        for folder in &layout.folder {
            let found = sources(&self.root.join(&folder.root))
                .map_err(|error| Unreadable(format!("{}: {error}", folder.name)))?;
            all.files.extend(found.files);
            all.trees.extend(found.trees);
            all.dangling.extend(found.dangling);
        }
        let records = folders
            .iter()
            .map(|folder| self.root.join(&folder.expected));
        let records: Vec<_> = records.collect();
        writable(&self.root, &records, &all)
            .map_err(|error| Unreadable(format!("{PACK}: {error}")).into())
    }

    /// Refuses records of the cases `known` where a pending list names
    /// another or is not there: no target could be judged by that pack.
    fn check_pending(&self, layout: &Layout, known: &BTreeSet<String>) -> Result<()> {
        for list in layout.pending.values() {
            let path = self.root.join(list);
            let wrong = |error: String| Unreadable(format!("{}: {error}", path.display()));
            let text = fs::read_to_string(&path).map_err(|error| wrong(error.to_string()))?;
            pending_of(&text, known).map_err(wrong)?;
        }
        Ok(())
    }

    /// The expected records of the folders that are not in `folders`, where
    /// there is one: a pack can be written folder by folder.
    fn others<'a>(
        &self,
        layout: &'a Layout,
        folders: &[&Folder],
    ) -> Result<Vec<(&'a Folder, String)>> {
        let mut found = Vec::new();
        for folder in &layout.folder {
            if folders.iter().any(|one| one.name == folder.name) {
                continue;
            }
            let path = self.root.join(&folder.expected);
            match fs::read_to_string(&path) {
                Ok(text) => found.push((folder, text)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(Unreadable(format!("{}: {error}", path.display())).into());
                }
            }
        }
        Ok(found)
    }

    /// Runs one folder. Gives what the run wrote, and where that does not
    /// account for each case of the sources or for the exit status.
    fn run(&self, folder: &Folder) -> Result<(Ran, Vec<String>)> {
        let directory = self.root.join(&folder.root);
        let scratch = tempfile::tempdir()?;
        let json = scratch.path().join("results.json");
        let record = scratch.path().join("record.txt");
        println!("Running {}", folder.name);
        io::stdout().flush()?;
        let (status, results) =
            run_tests(&self.hgl, &directory, &self.target, &json, Some(&record))
                .map_err(|error| format!("could not start {}: {error}", self.hgl.display()))?;
        let unread = |what: &str, error: io::Error| {
            Unreadable(format!("{}: no {what} ({status}): {error}", folder.name))
        };
        let ran = Ran {
            folder: folder.name.clone(),
            results: results.map_err(|error| unread("results", error))?,
            record: fs::read_to_string(&record).map_err(|error| unread("record", error))?,
        };
        // A record that is none is no fault of a case, whatever is done with it.
        recorded(&ran.record).map_err(|error| Unreadable(format!("{}: {error}", folder.name)))?;
        // TST-14: a case that the run does not report is no pass.
        // A link may have changed while the compiler ran, so each is checked as
        // it is now, and the cases are those of the files found by that walk.
        let found = self.sources_inside(folder)?;
        let mut problems = problems_in(&found.files, &ran.results)?;
        if ran.results.is_empty() {
            problems.push(format!("{}: has no case", folder.name));
        }
        let code = exit_code(&ran.results);
        if status.code() != Some(code) {
            problems.push(format!("`hgl test` ended with {status}, expected {code}"));
        }
        Ok((ran, problems))
    }
}
