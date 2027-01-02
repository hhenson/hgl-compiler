//! `hgl_build_tool judge`: runs `hgl test` on each folder of the pack, and
//! gives what it wrote to the judge.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use clap::Args;

use super::publish::{Lock, distinct, inside, itself, open_regular, publish, rename, writable};
use super::{
    Folder, Layout, Pack, REFERENCE, Ran, Read, Recorded, case_names, expected_of, judge,
    known_cases, pending_of, recorded,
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

/// The text of the regular file at `path`, through its links.
fn read_regular(path: &Path) -> io::Result<String> {
    io::read_to_string(open_regular(path)?)
}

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
        let layout = self.layout()?;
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
        let pack = Pack::read(&layout, |path| self.read(path)).map_err(Unreadable)?;
        if !pack.pending.contains_key(&self.target) {
            return Err(Unreadable(format!(
                "{PACK}: it has no pending list for {}",
                self.target
            ))
            .into());
        }
        let mut clean = true;
        for folder in folders {
            let (ran, status) = self.run(folder)?;
            let record = read_record(folder, &ran)?;
            let problems = self.problems(folder, &ran, status)?;
            let verdict = judge(&pack, &self.target, &ran, &record)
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

    /// The text of a file of the workspace, by its path from the root.
    fn read(&self, path: &Path) -> Read<String> {
        let path = self.root.join(path);
        read_regular(&path).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// What `pack.toml` says now.
    fn layout(&self) -> Result<Layout> {
        let text = self.read(Path::new(PACK)).map_err(Unreadable)?;
        Ok(Layout::read(&text).map_err(|error| Unreadable(format!("{PACK}: {error}")))?)
    }

    /// Refuses a `pack.toml` that no longer says `layout`, by which the run was
    /// made: by another, a place could be that of another file now.
    fn check_unchanged(&self, layout: &Layout) -> Result<()> {
        if self.layout()? != *layout {
            return Err(Unreadable(format!("{PACK}: it changed during the run")).into());
        }
        Ok(())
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
        let mut texts = Vec::new();
        let mut names = Vec::new();
        let mut clean = true;
        for folder in folders {
            let (ran, status) = self.run(folder)?;
            let record = read_record(folder, &ran)?;
            let mut problems = self.problems(folder, &ran, status)?;
            match expected_of(&ran, &record) {
                Ok((text, cases)) => {
                    texts.push(text);
                    names.push((*folder, cases));
                }
                Err(problem) => problems.push(problem),
            }
            for problem in &problems {
                println!("{}: {problem}", folder.name);
            }
            clean &= problems.is_empty();
        }
        if clean {
            // The pack or a link may have changed while the compiler ran. The
            // lock is a new file too, so its place is checked before it is
            // made, by the sources that the pack has now.
            self.check_unchanged(layout)?;
            let (_, lock) = self.places(layout, folders)?;
            let held = Lock::of(&lock).map_err(|error| format!("{}: {error}", lock.display()))?;
            // What is checked here is what is written.
            self.check_unchanged(layout)?;
            self.check_places(layout)?;
            let (places, _) = self.places(layout, folders)?;
            // The other records are read under the lock too: a writer of
            // another folder may have just written one.
            names.extend(self.others(layout, folders)?);
            let count = names.len();
            let known = known_cases(names).map_err(Unreadable)?;
            // A pack that is written folder by folder can list a case of one
            // that is still to come.
            if count == layout.folder.len() {
                self.check_pending(layout, &known)?;
            }
            // Each folder gave a record, in the order of `folders`.
            let files: Vec<_> = places.into_iter().zip(texts).collect();
            publish(&held, &files, rename)?;
            for (path, _) in &files {
                println!("wrote {}", path.display());
            }
        }
        Ok(clean)
    }

    /// Where the records of `folders` go, and the lock, which is written as
    /// they are. Refuses one that may not be written, and a lock that is a link.
    /// The lock's own place is given, and not what a link there names: one that
    /// is made after this check is then refused as the lock is opened.
    /// The sources are those of every folder: each is as lost as another.
    fn places(&self, layout: &Layout, folders: &[&Folder]) -> Result<(Vec<PathBuf>, PathBuf)> {
        let mut all = Sources::default();
        for folder in &layout.folder {
            let found = sources(&self.root.join(&folder.root))
                .map_err(|error| Unreadable(format!("{}: {error}", folder.name)))?;
            all.files.extend(found.files);
            all.trees.extend(found.trees);
            all.dangling.extend(found.dangling);
        }
        let lock = self.root.join(LOCK);
        let lock = itself(&lock).map_err(|error| format!("{}: {error}", lock.display()))?;
        if lock.is_symlink() {
            return Err(Unreadable(format!("{} is a link", lock.display())).into());
        }
        let records = folders
            .iter()
            .map(|folder| self.root.join(&folder.expected));
        let files: Vec<_> = records.chain([lock.clone()]).collect();
        let mut places = writable(&self.root, &files, &all)
            .map_err(|error| Unreadable(format!("{PACK}: {error}")))?;
        // The last is the lock's as `writable` gives it, which is through a
        // link that was made since.
        places.pop();
        Ok((places, lock))
    }

    /// Refuses records of the cases `known` where a pending list names
    /// another or is not there: no target could be judged by that pack.
    fn check_pending(&self, layout: &Layout, known: &BTreeSet<String>) -> Result<()> {
        for list in layout.pending.values() {
            let text = self.read(list).map_err(Unreadable)?;
            pending_of(&text, known).map_err(|error| {
                Unreadable(format!("{}: {error}", self.root.join(list).display()))
            })?;
        }
        Ok(())
    }

    /// The cases in the expected records of the folders that are not in
    /// `folders`, where there is one: a pack can be written folder by folder.
    fn others<'a>(
        &self,
        layout: &'a Layout,
        folders: &[&Folder],
    ) -> Result<Vec<(&'a Folder, BTreeSet<String>)>> {
        let mut found = Vec::new();
        for folder in &layout.folder {
            if folders.iter().any(|one| one.name == folder.name) {
                continue;
            }
            let path = self.root.join(&folder.expected);
            match read_regular(&path) {
                Ok(text) => {
                    found.push((folder, case_names(folder, &text).map_err(Unreadable)?));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(Unreadable(format!("{}: {error}", path.display())).into());
                }
            }
        }
        Ok(found)
    }

    /// Runs one folder. Gives what the run wrote, and its exit status.
    fn run(&self, folder: &Folder) -> Result<(Ran, ExitStatus)> {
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
        Ok((ran, status))
    }

    /// Where a run of `folder` does not account for each case of the sources
    /// or for its exit status.
    fn problems(&self, folder: &Folder, ran: &Ran, status: ExitStatus) -> Result<Vec<String>> {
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
        Ok(problems)
    }
}

/// Reads the record of a run of `folder`, once for all that is done with it.
/// One that is none is no fault of a case.
fn read_record<'a>(folder: &Folder, ran: &'a Ran) -> Result<Recorded<'a>> {
    Ok(recorded(&ran.record).map_err(|error| Unreadable(format!("{}: {error}", folder.name)))?)
}
