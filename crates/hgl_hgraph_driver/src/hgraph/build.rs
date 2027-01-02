//! The hgraph target's build of one program: the directory it is built
//! in, the `build.ninja` written there, and `ninja` run on it.
//!
//! A program is built in a workspace of its own, kept between runs so
//! that a second run compiles only what changed: the directory
//! `--keep` names, or one under the cache named by a hash of the
//! program's source roots. A run holds the workspace's lock from the
//! moment it writes the program until the last executable it started
//! has ended, so that two runs of one program take turns.
//!
//! What the target wrote is written into the workspace only where it
//! differs from what is there, and so is `build.ninja`: a file
//! unchanged keeps its time, and `ninja` compiles nothing for it. The
//! build has one object for each module's unit and each entry unit,
//! one executable for each module with tests, `bin/<module>`, and one for
//! each application, `run/<application-stem>` (UNIT-14), each linked from its entry and the
//! units `hgl_hgraph` says it needs.
//!
//! The caller publishes a content stamp after Ninja succeeds. The stamp
//! covers the objects and the executables needed to reuse the build.

mod index;
mod progress;

pub(super) use index::{SourceIndex, same_file};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use hgl_driver::launch::TestRuns;
use hgl_driver::progress::Phase;
use hgl_driver::tree::SourcePath;
use hgl_hgraph::{Executable, Native, Output, application_stem};

use super::providers::{Files, Providers, inputs_path, provider_source};
use super::{
    DEBUG_SOURCES,
    application::Stop,
    sdk::{Description, Family, last_lines},
    stamp::{Coverage, Stamp, file_digest},
};

/// The program manifest in a workspace.
pub(super) const MANIFEST: &str = "build.ninja";

/// The first line of the program manifest this compiler writes.
pub(super) const MANIFEST_HEADER: &str =
    "# Written by hgl: the build of a program written by the hgraph target.";

/// Every first line that identifies a program manifest: this compiler's, then
/// the one written before the target was renamed from `cpp` (#1262), so that a
/// clean still owns a workspace an older compiler built.
pub(super) const MANIFEST_HEADERS: [&str; 2] = [
    MANIFEST_HEADER,
    "# Written by hgl: the build of a program written by the cpp target.",
];

/// The file a workspace's lock is taken on. It marks the directory as one
/// the driver writes in.
pub(super) const LOCK: &str = ".hgl-lock";

/// The optional compilation database written by the driver.
pub(super) const COMPILE_COMMANDS: &str = "compile_commands.json";

/// Only this wrapper has a precompiled neighbour. Plain builds can still
/// include mod-core.h without picking up a previous build's PCH.
pub(super) const CORE_WRAPPER: &str = "modules/mod-core.pch.h";

/// Keep #pragma once in an included header. The fixed contents also
/// identify the wrapper in a previous build's export inventory.
pub(super) fn core_wrapper_text() -> String {
    format!(
        "{}\n#include \"mod-core.h\"\n",
        hgl_hgraph::GENERATED_HEADER
    )
}

/// A compiler may leave dumps beside the wrapper and its precompiled file.
pub(super) const CORE_PRODUCT_PREFIX: &str = "mod-core.pch.";

/// Build and dependency logs Ninja maintains next to the manifest.
pub(super) const NINJA_FILES: [&str; 2] = [".ninja_log", ".ninja_deps"];

/// Ninja's workspace lock and temporary log compaction files.
const NINJA_TRANSIENT_FILES: [&str; 3] = [
    ".ninja_lock",
    ".ninja_log.recompact",
    ".ninja_deps.recompact",
];

const PREPARING: u8 = 0;
const WAITING: u8 = 1;
const INTERRUPTED: u8 = 2;
const FINISHED: u8 = 3;
const INTERRUPTED_BUILD: &str = "the build was interrupted";
/// Said on the first stop, once it is counted: until the native tool has
/// ended, nothing else shows that hgl took it.
const STOPPING: &str = "stopping when the native tool has ended; stop again to exit now";

/// A stop requested during a build. The process waits for its native
/// child on the first request, before releasing the workspace lock.
#[derive(Default)]
pub(super) struct Interrupt(Arc<AtomicU8>);

impl Interrupt {
    /// The command's one handler routes a stop to its build until it can
    /// publish a stamp, and to the application after that point.
    pub(super) fn watch(stop: Option<Stop>) -> Result<Self, String> {
        Self::watch_with(move || match &stop {
            Some(stop) => stop.ask(),
            None => std::process::exit(130),
        })
    }

    /// Once the build finishes, an interrupt ends the test executables
    /// before releasing the workspace.
    pub(super) fn watch_tests(runs: TestRuns) -> Result<Self, String> {
        Self::watch_with(move || runs.stop())
    }

    fn watch_with(after_build: impl Fn() + Send + 'static) -> Result<Self, String> {
        let interrupt = Self::default();
        let signal = Arc::clone(&interrupt.0);
        ctrlc::set_handler(move || {
            let previous = signal.try_update(Ordering::SeqCst, Ordering::SeqCst, |state| {
                matches!(state, PREPARING | WAITING).then_some(INTERRUPTED)
            });
            match previous {
                // The second stop needs this thread, so it waits for no reader.
                // The line is a best effort: a build that ends right after the
                // stop can end hgl before it is written.
                Ok(WAITING) => drop(say(format!("hgl: {STOPPING}"))),
                Err(FINISHED) => after_build(),
                _ => {
                    // The reason is given a second to be written: a reader that
                    // has stalled does not keep hgl from exiting.
                    let said = say(format!("hgl: {INTERRUPTED_BUILD}"));
                    let _ = said.recv_timeout(Duration::from_secs(1));
                    std::process::exit(i32::from(crate::EXIT_FAILED));
                }
            }
        })
        .map_err(|error| format!("the interrupt handler could not be started: {error}"))?;
        Ok(interrupt)
    }

    /// Starts one native child and collects its output. Only this wait
    /// gets a first request to finish before the driver stops.
    pub(super) fn output(&self, command: &mut Command) -> io::Result<std::process::Output> {
        self.0
            .compare_exchange(PREPARING, WAITING, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| io::Error::new(io::ErrorKind::Interrupted, INTERRUPTED_BUILD))?;
        let output = command.output();
        let _ = self
            .0
            .compare_exchange(WAITING, PREPARING, Ordering::SeqCst, Ordering::SeqCst);
        output
    }

    /// As [`Interrupt::output`], and gives each line the child prints on
    /// standard output to `line` as it is printed. What `line` returns
    /// is kept as the line's text in the output.
    pub(super) fn output_lines(
        &self,
        command: &mut Command,
        line: impl FnMut(&str) -> String,
    ) -> io::Result<Streamed> {
        self.0
            .compare_exchange(PREPARING, WAITING, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| io::Error::new(io::ErrorKind::Interrupted, INTERRUPTED_BUILD))?;
        let output = streamed(command, line);
        let _ = self
            .0
            .compare_exchange(WAITING, PREPARING, Ordering::SeqCst, Ordering::SeqCst);
        output
    }

    pub(super) fn check(&self) -> Result<(), String> {
        if self.0.load(Ordering::SeqCst) == INTERRUPTED {
            Err(INTERRUPTED_BUILD.to_string())
        } else {
            Ok(())
        }
    }

    /// Allows publication only if no stop was requested during the build.
    pub(super) fn finish(&self) -> Result<(), String> {
        self.0
            .compare_exchange(PREPARING, FINISHED, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| ())
            .map_err(|_| INTERRUPTED_BUILD.to_string())
    }
}

/// What a child run by [`Interrupt::output_lines`] printed, and what of
/// its output could not be read.
pub(super) struct Streamed {
    /// Its status and all of its output that was read.
    pub(super) output: std::process::Output,
    /// Why a stream could not be read to its end, one entry for each
    /// stream that could not. The child's status does not say this.
    pub(super) unread: Vec<String>,
}

/// Runs `command` to its end with its standard output and error piped,
/// giving each line of its standard output to `line` as it comes.
fn streamed(command: &mut Command, mut line: impl FnMut(&str) -> String) -> io::Result<Streamed> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take().expect("piped above");
    // Standard error is read on a thread of its own, so that neither
    // pipe fills while the other is read. `read_to_end` keeps what it
    // read before an error.
    let errors = std::thread::spawn(move || {
        let mut printed = Vec::new();
        let failed = stderr.read_to_end(&mut printed).err();
        (printed, failed)
    });
    let mut stdout = Vec::new();
    let mut reader = io::BufReader::new(child.stdout.take().expect("piped above"));
    let mut read = Vec::new();
    let mut failed = None;
    loop {
        let result = reader.read_until(b'\n', &mut read);
        // What was read before an error is kept, as a line of its own.
        if !read.is_empty() {
            let text = String::from_utf8_lossy(&read);
            let (text, end) = match text.strip_suffix('\n') {
                Some(text) => (text, "\n"),
                None => (&*text, ""),
            };
            stdout.extend_from_slice(line(text).as_bytes());
            stdout.extend_from_slice(end.as_bytes());
            read.clear();
        }
        match result {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    // The pipe is closed before the wait, so that a child still writing
    // to it is not left blocked; the child is reaped and the reader
    // joined whatever happened.
    drop(reader);
    let status = child.wait();
    let (stderr, stderr_failed) = errors
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    let unread = [
        ("standard output", failed),
        ("standard error", stderr_failed),
    ]
    .into_iter()
    .filter_map(|(stream, error)| {
        error.map(|error| format!("the build's {stream} could not be read: {error}"))
    })
    .collect();
    Ok(Streamed {
        output: std::process::Output {
            status: status?,
            stdout,
            stderr,
        },
        unread,
    })
}

/// The variable that names the cache, where neither it nor the user's
/// cache directory is the place.
pub(super) const CACHE: &str = "HGL_NATIVE_CACHE";

/// The variable that says how many jobs a C++ build runs at once, as
/// CMake's own builds take it, where the command's `--jobs` does not.
pub(super) const JOBS: &str = "CMAKE_BUILD_PARALLEL_LEVEL";

/// The directory everything the hgraph target makes is kept under: the one
/// `HGL_NATIVE_CACHE` names, or `hgl/native` in the user's cache
/// directory, as an absolute path. The paths a toolchain's description
/// holds are under it, and `ninja` reads them from a workspace's
/// directory: a relative one would be read from there.
pub(super) fn cache() -> Result<PathBuf, String> {
    let directory = match std::env::var_os(CACHE).filter(|named| !named.is_empty()) {
        Some(named) => PathBuf::from(named),
        None => dirs::cache_dir()
            .map(|directory| directory.join("hgl").join("native"))
            .ok_or_else(|| {
                format!(
                    "there is no cache directory for the user: set {CACHE} to a directory to build in"
                )
            })?,
    };
    std::path::absolute(&directory)
        .map_err(|error| format!("{} cannot be made absolute: {error}", directory.display()))
}

/// Takes the lock of `directory`, waiting for the driver and any native
/// jobs that inherited a copy of its lock.
pub(super) fn lock(directory: &Path) -> Result<fs::File, String> {
    lock_or_wait(directory, || {})
}

/// As [`lock`], for a workspace: says so where another command holds it, as
/// the wait lasts for as long as that command's build.
fn lock_workspace(directory: &Path) -> Result<fs::File, String> {
    // A reader that has stalled does not keep hgl from taking the lock.
    lock_workspace_telling(directory, |line| drop(say(line)))
}

/// [`lock_workspace`], with what it says given to `tell`.
fn lock_workspace_telling(directory: &Path, tell: impl FnOnce(String)) -> Result<fs::File, String> {
    lock_or_wait(directory, || {
        tell(format!(
            "hgl: waiting for another command that uses {}",
            directory.display()
        ));
    })
}

/// Takes the lock of `directory`. Where another holds it, calls `waits` and
/// then waits for it.
fn lock_or_wait(directory: &Path, waits: impl FnOnce()) -> Result<fs::File, String> {
    let path = directory.join(LOCK);
    hgl_fetch::hold(&path, waits)
        .map_err(|error| format!("{} could not be locked: {error}", path.display()))
}

/// Says `text` on standard error, as [`say_apart`] does. It is written to a
/// descriptor of its own, and not through `io::stderr()`: that has one lock for
/// the process, which a write to a stalled reader would keep from all others.
fn say(text: String) -> Receiver<()> {
    #[cfg(unix)]
    let own = std::os::fd::AsFd::as_fd(&io::stderr()).try_clone_to_owned();
    #[cfg(windows)]
    let own = std::os::windows::io::AsHandle::as_handle(&io::stderr()).try_clone_to_owned();
    match own {
        Ok(own) => say_apart(fs::File::from(own), text),
        // Nothing is said, and the receiver has ended.
        Err(_) => channel().1,
    }
}

/// Writes `text` and a line end to `to` on a thread of its own, as a reader
/// that has stalled blocks the write. The receiver ends once it is written, or
/// could not be.
fn say_apart(mut to: impl io::Write + Send + 'static, text: String) -> Receiver<()> {
    let (written, ends) = channel();
    // Where no thread can be made, nothing is said, and `written` is dropped.
    let _ = std::thread::Builder::new().spawn(move || {
        // The line and its end are one buffer. Other writers can still come in
        // between, as `write_all` may need several writes.
        let _ = to.write_all(format!("{text}\n").as_bytes());
        drop(written);
    });
    ends
}

/// Writes `text` to `path`, making the directories on the way, where
/// the file does not already hold it; a file that does keeps its time.
/// The text is written beside it and then renamed onto it, so that
/// nothing reads half of it.
pub(super) fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if fs::read(path).ok().as_deref() == Some(text.as_bytes()) {
        return Ok(());
    }
    write_text(path, text)
}

/// Atomically replaces the file at `path`, including a symlink at that name.
pub(super) fn write_text(path: &Path, text: &str) -> Result<(), String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("{} could not be made: {error}", parent.display()))?;
    let failed =
        |error: std::io::Error| format!("{} could not be written: {error}", path.display());
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(failed)?;
    temporary.write_all(text.as_bytes()).map_err(failed)?;
    temporary
        .persist(path)
        .map_err(|error| failed(error.error))?;
    Ok(())
}

/// `word` as one word of a POSIX shell's command line: as it is where
/// it needs no quoting, and in `'...'` otherwise.
pub(super) fn quoted(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_@%+=:,./-".contains(character));
    if plain {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// `text` as a value of a `ninja` variable: `$` is `ninja`'s escape.
fn escaped(text: &str) -> String {
    text.replace('$', "$$")
}

/// `path` as a path of a `ninja` build line, where a space, a `:` and a
/// `$` are escaped. Ninja has no escape for a `|`, which ends the inputs:
/// the manifest gives it as a variable, whose value is not split.
fn ninja_path(path: &str) -> String {
    path.replace('$', "$$")
        .replace(' ', "$ ")
        .replace(':', "$:")
        .replace('|', "${pipe}")
}

/// The directory a program is built in, and its lock, held while the
/// value lives.
pub(super) struct Workspace {
    /// The directory.
    pub(super) directory: PathBuf,
    /// Cache used to select this workspace and prepare its toolchain.
    pub(super) cache: PathBuf,
    /// The lock, let go when it is dropped.
    _lock: fs::File,
    /// The outer workspace stays locked while using its second inventory.
    outer: Option<fs::File>,
    /// A run can still reuse this locked mixed inventory if opening the
    /// production child failed. Only a production miss needs the error.
    pub(super) production_error: Option<String>,
    /// Revisit these roots if discovery or input identity validation fails.
    pub(super) roots: Vec<SourcePath>,
    /// Source identities shared by clean, stamp invalidation and generation.
    pub(super) inputs: SourceIndex,
}

impl Workspace {
    /// Opens a normal or debug workspace. A debug build with an
    /// implicit path has its own directory under the cache.
    pub(super) fn open(
        keep: Option<&Path>,
        roots: &[SourcePath],
        cache: &Path,
        debug: bool,
        optimisation: hgl_driver::target::Optimisation,
    ) -> Result<Workspace, String> {
        let directory = match keep {
            Some(directory) => std::path::absolute(directory).map_err(|error| {
                format!("{} cannot be made absolute: {error}", directory.display())
            })?,
            None => {
                let mut hash = DefaultHasher::new();
                for root in roots {
                    fs::canonicalize(&root.path)
                        .unwrap_or_else(|_| root.path.clone())
                        .hash(&mut hash);
                }
                optimisation.hash(&mut hash);
                cache
                    .join(if debug { "debug-programs" } else { "programs" })
                    .join(format!("{:016x}", hash.finish()))
            }
        };
        fs::create_dir_all(&directory)
            .map_err(|error| format!("{} could not be made: {error}", directory.display()))?;
        let lock = lock_workspace(&directory)?;
        // A selector may already have collapsed two names for one file.
        // Retain explicit files as they are when we acquire the lock (#3476).
        let mut inputs = SourceIndex::default();
        inputs.extend(roots.iter().filter(|root| root.path.is_file()))?;
        Ok(Workspace {
            directory,
            cache: cache.to_owned(),
            _lock: lock,
            outer: None,
            production_error: None,
            roots: roots.to_vec(),
            inputs,
        })
    }

    /// #3789: the first inventory keeps the original layout. Its counterpart
    /// has independent generated headers, Ninja state and stamps. Always lock
    /// from outside in, including when cleaning both inventories.
    pub(super) fn other(&self, tests: bool, create: bool) -> Result<Option<Self>, String> {
        let directory = self.directory.join(if tests {
            ".hgl-tests"
        } else {
            ".hgl-production"
        });
        let failed = |error: io::Error| format!("{}: {error}", directory.display());
        let lock_path = directory.join(LOCK);
        match fs::symlink_metadata(&directory) {
            Ok(info) if !info.is_dir() => {
                return Err(format!("{} is not a build directory", directory.display()));
            }
            Ok(_) => match fs::symlink_metadata(&lock_path) {
                Ok(info)
                    if info.is_file() && !same_file(&lock_path, &self.directory.join(LOCK))? => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound && !create => {
                    return Ok(None);
                }
                Err(error)
                    if error.kind() == io::ErrorKind::NotFound
                        && fs::read_dir(&directory).map_err(failed)?.next().is_none() => {}
                _ => {
                    return Err(format!(
                        "{} is not an HGL build directory",
                        directory.display()
                    ));
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Ok(None);
                }
                fs::create_dir(&directory).map_err(failed)?;
            }
            Err(error) => return Err(failed(error)),
        }
        let inner = lock_workspace(&directory)?;
        let stamped =
            || super::PreviousBuild::read_checked(&directory).map(|stamp| stamp.is_some());
        if !super::clean::owns_workspace(&directory, stamped).map_err(failed)? {
            for entry in fs::read_dir(&directory).map_err(failed)? {
                if entry.map_err(failed)?.file_name() != LOCK {
                    return Err(format!(
                        "{} is not an HGL build directory",
                        directory.display()
                    ));
                }
            }
        }
        let outer = self._lock.try_clone().map_err(failed)?;
        Ok(Some(self.inventory(directory, inner, Some(outer))))
    }

    /// Probe the mixed inventory from a locked production workspace. If
    /// production is the child, reuse the outer lock we already hold.
    pub(super) fn mixed(&self) -> Option<Self> {
        match &self.outer {
            Some(lock) => Some(self.inventory(
                self.directory.parent()?.to_owned(),
                lock.try_clone().ok()?,
                None,
            )),
            None => self.other(true, false).ok().flatten(),
        }
    }

    fn inventory(&self, directory: PathBuf, lock: fs::File, outer: Option<fs::File>) -> Self {
        Self {
            directory,
            cache: self.cache.clone(),
            _lock: lock,
            outer,
            production_error: None,
            roots: self.roots.clone(),
            inputs: self.inputs.clone(),
        }
    }

    /// Protect the complete discovery result before a clean, SDK error or
    /// source read failure can remove a file (#3476).
    pub(super) fn protect(mut self, paths: &[SourcePath]) -> Result<Self, String> {
        self.inputs.extend(paths.iter())?;
        for name in super::stamp::STAMP_FILES {
            self.inputs
                .check(&self.directory.join(name), "build stamp")?;
        }
        Ok(self)
    }

    /// Both native builds and checked tests with --keep emit these files.
    /// Check the entire set before writing the first one.
    pub(super) fn check_generated(&self, files: &[hgl_hgraph::File]) -> Result<(), String> {
        self.inputs.validate()?;
        for file in files {
            self.inputs
                .check(&self.directory.join(&file.path), "build output")?;
        }
        Ok(())
    }

    /// Check the complete plan before replacing generated files or removing
    /// unverified artifacts. The workspace stays locked through the build.
    pub(super) fn check_outputs(&self, output: &Output, plan: &BuildPlan) -> Result<(), String> {
        self.check_generated(&output.files)?;
        let check = |name: &str| {
            self.inputs
                .check(&self.directory.join(name), "build output")
        };
        self.inputs.check(&self.manifest(), "build manifest")?;
        if let Some(wrapper) = plan.core_wrapper() {
            check(wrapper)?;
        }
        for provider in &output.providers {
            check(&inputs_path(provider))?;
        }
        for artifact in &plan.artifacts {
            check(artifact)?;
        }
        Ok(())
    }

    /// The path of a built test executable given its artifact stem.
    pub(super) fn test_executable(&self, stem: &str) -> PathBuf {
        self.directory.join(test_target_stem(stem))
    }

    /// The executable of application `path` (UNIT-14).
    pub(super) fn application(&self, path: &str) -> PathBuf {
        self.directory.join(application_target(path))
    }

    /// Writes what the target wrote, `output`, and the `build.ninja`
    /// that builds it with `description`, each where it changed.
    pub(super) fn write(
        &self,
        output: &Output,
        plan: &BuildPlan,
        providers: &Providers,
        files: &Files,
        description: &Description,
        tests: bool,
    ) -> Result<(), String> {
        // Toolchain preparation can outlast the first preflight. Rescan for
        // files that appeared since keying before checking the output paths.
        files.validate()?;
        self.check_outputs(output, plan)?;
        self.mark_child()?;
        let units = translation_units(output, tests);
        hgl_driver::progress::begin_counted(Phase::Generating, units);
        let mut debug_sources = Vec::new();
        let generated = (|| {
            for file in &output.files {
                let path = self.directory.join(&file.path);
                let debug_source = Path::new(&file.path).starts_with(DEBUG_SOURCES);
                // Replace old debug source links with regular copies.
                if debug_source
                    && fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_symlink())
                {
                    write_text(&path, &file.text)?;
                } else {
                    write_if_changed(&path, &file.text)?;
                }
                if debug_source {
                    debug_sources.push(file.path.clone());
                }
            }
            Ok::<(), String>(())
        })();
        // Keep ownership even if generation stops before the manifest is written.
        let recorded = Stamp::record_previous_optional(self, &debug_sources);
        generated?;
        recorded?;
        providers.write_inputs(&self.directory, files)?;
        if let Some(wrapper) = plan.core_wrapper() {
            write_if_changed(&self.directory.join(wrapper), &core_wrapper_text())?;
        }
        write_if_changed(
            &self.manifest(),
            &ninja_file(output, description, tests, plan.core_pch.as_deref()),
        )?;
        hgl_driver::progress::advance(Phase::Generating, units, None);
        Ok(())
    }

    /// The manifest Ninja uses for this workspace.
    pub(super) fn manifest(&self) -> PathBuf {
        self.directory.join(MANIFEST)
    }

    /// A checked-only test or interrupted generation can leave files in
    /// the child without ever publishing the complete Ninja manifest.
    pub(super) fn mark_child(&self) -> Result<(), String> {
        let manifest = self.manifest();
        if self.outer.is_some()
            && !manifest
                .try_exists()
                .map_err(|error| format!("{}: {error}", manifest.display()))?
        {
            self.inputs.check(&manifest, "build manifest")?;
            self.empty_manifest()?;
        }
        Ok(())
    }

    /// Retain ownership of the child without publishing any build rules.
    pub(super) fn empty_manifest(&self) -> Result<(), String> {
        write_text(&self.manifest(), &format!("{MANIFEST_HEADER}\n"))
    }

    /// Checks the requested database against the sources on builds and
    /// reuse hits (#3550).
    pub(super) fn check_compile_commands(&self) -> Result<PathBuf, String> {
        self.inputs.validate()?;
        let path = self.directory.join(COMPILE_COMMANDS);
        self.inputs.check(&path, "compilation database")?;
        Ok(path)
    }

    /// Exports Ninja's module, entry and provider compile rules.
    /// An unchanged database keeps its time.
    pub(super) fn compile_commands(&self, ninja: &Path) -> Result<PathBuf, String> {
        self.check_compile_commands()?;
        let commands = native_tool_command(ninja)
            .arg("-C")
            .arg(&self.directory)
            .args(["-t", "compdb", "unit", "entry", "provider"])
            .output()
            .map_err(|error| {
                format!("could not start Ninja for the compilation database: {error}")
            })?;
        if !commands.status.success() {
            let stderr = String::from_utf8_lossy(&commands.stderr);
            return Err(format!(
                "Ninja could not describe the compile commands:\n{}",
                last_lines(&stderr, 20)
            ));
        }
        let database = String::from_utf8(commands.stdout)
            .map_err(|error| format!("Ninja's compilation database is not UTF-8: {error}"))?;
        let path = self.check_compile_commands()?;
        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_symlink()) {
            write_text(&path, &database)?;
        } else {
            write_if_changed(&path, &database)?;
        }
        Ok(path)
    }
}

/// Ninja targets, all the artifacts they depend on and the providers to
/// verify. The preflight and the build must use the same paths (#3476).
pub(super) struct BuildPlan {
    /// What the stamp can promise after all these targets succeed.
    pub(super) coverage: Coverage,
    targets: Vec<String>,
    artifacts: Vec<String>,
    chosen: BTreeSet<usize>,
    core_pch: Option<String>,
}

impl BuildPlan {
    /// The generated header referenced by compilation commands when Core PCH is enabled.
    pub(super) fn core_wrapper(&self) -> Option<&'static str> {
        self.core_pch.as_ref().map(|_| CORE_WRAPPER)
    }

    /// Every production unit and provider, plus the requested executables.
    pub(super) fn program(output: &Output, tests: bool) -> Self {
        let mut targets: Vec<_> = output
            .units
            .iter()
            .map(|unit| object(&unit.source))
            .collect();
        targets.extend(
            output
                .applications
                .iter()
                .filter(|application| application.source.is_some())
                .map(|application| application_target(&application.path)),
        );
        if tests {
            targets.extend(output.executables.iter().map(test_target));
        }
        let mut artifacts = targets.clone();
        if tests {
            artifacts.extend(
                output
                    .executables
                    .iter()
                    .map(|executable| object(&executable.source)),
            );
        }
        artifacts.extend(
            output
                .applications
                .iter()
                .filter_map(|application| application.source.as_deref())
                .map(object),
        );
        let built = output.providers.iter().flat_map(provider_objects);
        let built: Vec<_> = built.collect();
        targets.extend(built.iter().cloned());
        artifacts.extend(built);
        Self {
            coverage: Coverage::Full,
            targets,
            artifacts,
            chosen: (0..output.providers.len()).collect(),
            core_pch: None,
        }
    }

    /// TST-15: each selected module has one entry. The emitter has
    /// already narrowed its registration and link inputs for named tests.
    pub(super) fn tests(
        output: &Output,
        stems: &BTreeSet<&str>,
        coverage: Coverage,
    ) -> Result<Self, String> {
        let entries = output
            .executables
            .iter()
            .filter(|entry| stems.contains(entry.stem.as_str()))
            .map(|entry| {
                (
                    test_target(entry),
                    entry.source.as_str(),
                    entry.units.as_slice(),
                    entry.providers.as_slice(),
                )
            });
        let plan = Self::selected(output, entries, coverage);
        if plan.targets.len() != stems.len() {
            return Err("the test build plan is missing a selected module".to_string());
        }
        Ok(plan)
    }

    /// UNIT-14: a run builds just the chosen application's executable.
    pub(super) fn application(output: &Output, path: &str) -> Result<Self, String> {
        let Some(app) = output.applications.iter().find(|app| app.path == path) else {
            return Err(format!("the build plan is missing application `{path}`"));
        };
        let Some(source) = &app.source else {
            return Err(format!("the build plan is missing application `{path}`"));
        };
        Ok(Self::selected(
            output,
            [(
                application_target(path),
                source.as_str(),
                app.units.as_slice(),
                app.providers.as_slice(),
            )],
            Coverage::Applications,
        ))
    }

    /// Use exactly the inputs of each selected Ninja link. Ordinary
    /// commands also check every declared provider before linking (NATIVE-7).
    fn selected<'a>(
        output: &Output,
        entries: impl IntoIterator<Item = (String, &'a str, &'a [usize], &'a [usize])>,
        coverage: Coverage,
    ) -> Self {
        let mut targets = Vec::new();
        let mut artifacts = BTreeSet::new();
        let mut chosen = BTreeSet::new();
        for (target, source, units, providers) in entries {
            artifacts.insert(target.clone());
            targets.push(target);
            artifacts.insert(object(source));
            artifacts.extend(units.iter().map(|&unit| object(&output.units[unit].source)));
            chosen.extend(providers.iter().copied());
        }
        if !matches!(coverage, Coverage::DebugTests) {
            chosen.extend(0..output.providers.len());
        }
        for &provider in &chosen {
            artifacts.extend(provider_objects(&output.providers[provider]));
        }
        Self {
            coverage,
            targets,
            artifacts: artifacts.into_iter().collect(),
            chosen,
            core_pch: None,
        }
    }

    /// #3789: estimate parse work from the generated files of this plan.
    /// Precompile when repeated copies of Core outweigh reading the readers'
    /// sources and declarations once. Preserve provider include order.
    pub(super) fn with_core_pch(mut self, output: &Output, family: Option<Family>) -> Self {
        let Some(family) = family else { return self };
        if !output.providers.is_empty() {
            return self;
        }
        let planned: BTreeSet<_> = self.artifacts.iter().collect();
        let mut files = BTreeSet::from(["modules/mod-core.h"]);
        let mut readers = 0usize;
        for unit in &output.units {
            if unit.includes_core && planned.contains(&object(&unit.source)) {
                readers += 1;
                files.insert(&unit.source);
                files.insert(&unit.header);
            }
        }
        let mut distinct_bytes = 0;
        let mut repeated_bytes = 0;
        for file in &output.files {
            if files.contains(file.path.as_str()) {
                distinct_bytes += file.text.len();
            }
            if file.path == "modules/mod-core.h" {
                repeated_bytes = file.text.len().saturating_mul(readers.saturating_sub(1));
            }
        }
        if repeated_bytes > distinct_bytes {
            let path = Path::new(CORE_WRAPPER).with_extension(family.precompiled_extension());
            let path = path.display().to_string();
            self.artifacts.push(path.clone());
            self.core_pch = Some(path);
        }
        self
    }
}

impl Workspace {
    /// Removes unverified artifacts before Ninja builds the checked targets.
    /// Where any of the providers at `chosen` is among
    /// what they need, every object is compiled first, and each provider's
    /// is held to its header before anything is linked (NATIVE-7).
    ///
    /// Records linked executables, newly created or modified objects, and
    /// compiler side products matching the planned object stems in
    /// `.hgl-previous-build.json`, even if Ninja fails (#2800, #3477).
    pub(super) fn build(
        &self,
        ninja: &Path,
        plan: BuildPlan,
        providers: &Providers,
        jobs: Option<&str>,
        previous: Option<&Stamp>,
        interrupt: &Interrupt,
    ) -> Result<(Vec<String>, Coverage), String> {
        let BuildPlan {
            coverage: _,
            targets,
            artifacts,
            chosen,
            core_pch,
        } = &plan;
        if targets.is_empty() {
            return Ok((plan.artifacts, plan.coverage));
        }
        // These transient files are written by Ninja and the compiler.
        // Check their paths before Ninja runs (#3550).
        self.inputs.validate()?;
        for name in NINJA_FILES.into_iter().chain(NINJA_TRANSIENT_FILES) {
            self.inputs
                .check_native_output(&self.directory.join(name), "Ninja state")?;
        }
        for artifact in objects(artifacts).chain(core_pch) {
            // Every object rule writes its dependency list to $out.d.
            let depfile = self.directory.join(format!("{artifact}.d"));
            self.inputs
                .check_native_output(&depfile, "compiler depfile")?;
        }
        Stamp::remove_unverified(previous, self, artifacts)?;
        let prefixes = object_prefixes(artifacts, core_pch.is_some());
        let before = snapshot_object_outputs(&self.directory, &prefixes);
        let result = (|| {
            let mut counted = objects(artifacts).count();
            if !chosen.is_empty() {
                let compiled: Vec<_> = objects(artifacts).cloned().collect();
                self.build_targets(ninja, &compiled, counted, jobs, interrupt)
                    .map_err(|reason| providers.explain(reason))?;
                interrupt.check()?;
                providers.check_objects(chosen, |source| self.directory.join(object(source)))?;
                // They have been counted: only links are left.
                counted = 0;
            }
            self.build_targets(ninja, targets, counted, jobs, interrupt)
        })();
        let mut written = changed_object_outputs(&self.directory, &prefixes, &before);
        // Before Ninja, every planned executable was verified or removed.
        // Record those present now so the final provider scan skips them.
        written.extend(
            artifacts
                .iter()
                .filter(|path| path.starts_with("bin/") || path.starts_with("run/"))
                .cloned(),
        );
        let recorded = Stamp::record_previous_optional(self, &written);
        result?;
        recorded?;
        Ok((plan.artifacts, plan.coverage))
    }

    /// Runs Ninja for every requested artifact. A failed build is never stamped.
    /// `objects` is how many objects the targets need, for progress.
    fn build_targets(
        &self,
        ninja: &Path,
        targets: &[String],
        objects: usize,
        jobs: Option<&str>,
        interrupt: &Interrupt,
    ) -> Result<(), String> {
        let mut command = native_command(ninja, &self._lock)?;
        command.arg("-C").arg(&self.directory).arg("-k").arg("0");
        if let Some(jobs) = jobs {
            command.arg("-j").arg(jobs);
        }
        command.args(targets);
        // Ninja is read as it runs only where progress is reported, and
        // where the caller set no status form of its own.
        let mut steps = None;
        let counted = hgl_driver::progress::active();
        if counted && std::env::var_os(progress::STATUS).is_none() {
            // The dry run is launched and waited for as the build is: it
            // holds the lock, and a first stop lets it end.
            let mut dry = native_command(ninja, &self._lock)?;
            let planned = interrupt.output(progress::dry_run(&mut dry, &self.directory, targets));
            interrupt.check()?;
            steps = Some(progress::Steps::planned(&planned, objects));
        } else if counted {
            hgl_driver::progress::begin(Phase::Compiling);
        }
        let timing = super::timing::Timing::start().map(|clock| {
            let path = self.directory.join(".ninja_log");
            let before = fs::read(&path).unwrap_or_default();
            (clock, path, before)
        });
        let finished = match &mut steps {
            Some(steps) => interrupt
                .output_lines(command.env(progress::STATUS, progress::FORMAT), |line| {
                    steps.line(line)
                }),
            None => interrupt.output(&mut command).map(|output| Streamed {
                output,
                unread: Vec::new(),
            }),
        };
        if let Some((clock, path, before)) = timing {
            clock.ninja(&path, &before, false);
        }
        match steps {
            Some(steps) => steps.finish(),
            None => hgl_driver::progress::end(),
        }
        let Streamed {
            output: finished,
            unread,
        } = finished
            .map_err(|error| format!("`{}` could not be started: {error}", ninja.display()))?;
        if finished.status.success() && unread.is_empty() {
            return Ok(());
        }
        let printed = String::from_utf8_lossy(&finished.stdout).into_owned()
            + &String::from_utf8_lossy(&finished.stderr);
        // A build whose output could not all be read is not known to
        // have built, whatever its status: it is reported, with what was
        // read, and not stamped.
        if !unread.is_empty() {
            return Err(format!(
                "the build of its executable could not be followed: {}\n{}",
                unread.join("; "),
                last_lines(&printed, 20)
            ));
        }
        // Where Ninja ran in `progress::FORMAT`, `Steps::line` has put each
        // status line that is in `printed` back in the default form.
        let form = std::env::var_os(progress::STATUS).map_or_else(
            || progress::DEFAULT.to_string(),
            |form| form.to_string_lossy().into_owned(),
        );
        Err(format!(
            "the build of its executable failed:\n{}",
            first_failure(&printed, &form)
        ))
    }
}

/// What `printed`, the output of a failed build, says of the step that
/// failed first: its name, the lines with the compiler's errors, and then the
/// start of the rest, without the command `ninja` prints after the name. An
/// error can stand far below the notes of the templates that led to it, so
/// its line comes before them. `form` is that of Ninja's status lines.
///
/// Ninja names a failed step right after the step's status line. A tool can
/// print such lines too, as a command to try again, also in a step that passed.
/// So the place counts, except in a form whose lines are not known here.
fn first_failure(printed: &str, form: &str) -> String {
    let lines: Vec<&str> = printed.lines().collect();
    let is_status = |at: usize| progress::is_status(lines[at], form);
    let form_known = (0..lines.len()).any(is_status);
    let names_step = |at: usize| {
        if form_known && at > 0 && !is_status(at - 1) {
            return false;
        }
        let command = lines.get(at + 1);
        command.is_some_and(|command| is_failed_step(lines[at], command))
    };
    let Some(head) = (0..lines.len()).find(|&at| names_step(at)) else {
        return last_lines(printed, 20);
    };
    // The step's output ends where `ninja` names another step or stops.
    let (errors, rest): (Vec<&str>, Vec<&str>) = (head + 2..lines.len())
        .take_while(|&at| !lines[at].starts_with("ninja: ") && !is_status(at) && !names_step(at))
        .map(|at| lines[at])
        .partition(|line| line.contains("error:"));
    let said = errors.into_iter().take(10).chain(rest.into_iter().take(20));
    let head = lines[head].trim_end();
    let said: Vec<&str> = std::iter::once(head).chain(said).collect();
    said.join("\n")
}

/// Whether `line` is the one with which Ninja names a failed step: `FAILED: `,
/// from version 1.13 on the exit code as `[code=1] `, and the step's output. The
/// step's command is on the line after it, and each rule of [`ninja_file`] gives
/// it that output with `-o`. A tool can begin a line with `FAILED:` too, also
/// right after the status line of a step that passed, but seldom with a command.
fn is_failed_step(line: &str, command: &str) -> bool {
    let Some(named) = line.strip_prefix("FAILED: ") else {
        return false;
    };
    let coded = named.strip_prefix("[code=");
    let output = coded
        .and_then(|rest| rest.split_once("] "))
        .map_or(named, |(_, output)| output)
        .trim_end();
    // Ninja quotes a path in the command, and not in the line that names the step.
    let command = command.replace('\'', "") + " ";
    !output.is_empty() && command.contains(&format!(" -o {output} "))
}

/// Use the SDK's include and link paths for every native build tool.
pub(super) fn native_tool_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    for variable in [
        "CPATH",
        "C_INCLUDE_PATH",
        "CPLUS_INCLUDE_PATH",
        "OBJC_INCLUDE_PATH",
        "OBJCPLUS_INCLUDE_PATH",
        "LIBRARY_PATH",
    ] {
        command.env_remove(variable);
    }
    command
}

/// Carries the open build lock into the native launcher on stdin. The
/// launcher makes a second copy for jobs whose builder replaces stdin.
pub(super) fn native_command(program: &Path, lock: &fs::File) -> Result<Command, String> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut command = {
        let hgl = std::env::current_exe().map_err(|error| format!("cannot find hgl: {error}"))?;
        let mut command = native_tool_command(&hgl);
        command
            .arg("native-build-child")
            .arg(std::process::id().to_string())
            .arg(program)
            .arg("--");
        command
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let mut command = native_tool_command(program);
    let inherited = lock
        .try_clone()
        .map_err(|error| format!("cannot share the build lock: {error}"))?;
    command.stdin(Stdio::from(inherited));
    Ok(command)
}

/// Gives a native tool and its jobs a shared copy of the build lock.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn native_build_child(
    parent: u32,
    program: &Path,
    arguments: &[std::ffi::OsString],
) -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    use nix::sys::{prctl, signal::Signal};
    use nix::unistd::{dup, getppid};
    use std::os::unix::process::CommandExt as _;

    #[cfg(target_os = "linux")]
    if let Err(error) = prctl::set_pdeathsig(Signal::SIGTERM) {
        eprintln!("hgl: cannot set the build's parent-death signal: {error}");
        return std::process::ExitCode::FAILURE;
    }
    // The original parent may have died while this helper was starting.
    if u32::try_from(getppid().as_raw()) != Ok(parent) {
        return std::process::ExitCode::FAILURE;
    }
    // dup leaves the copy open across exec. It is private to this launcher
    // and still holds the lock when Ninja opens /dev/null over stdin.
    let _held = match dup(io::stdin()) {
        Ok(held) => held,
        Err(error) => {
            eprintln!("hgl: cannot pass the build lock to native jobs: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let error = native_tool_command(program).args(arguments).exec();
    eprintln!("hgl: `{}` could not be started: {error}", program.display());
    std::process::ExitCode::FAILURE
}

/// The `build.ninja` of `output`, built with `description`.
fn ninja_file(
    output: &Output,
    description: &Description,
    tests: bool,
    core_pch: Option<&str>,
) -> String {
    let mut text = format!(
        "{MANIFEST_HEADER}\n\
         # It is written again whenever it changes.\n\
         ninja_required_version = 1.10\n\n",
    );
    text.push_str("pipe = |\n");
    text.push_str(&format!("cxx = {}\n", escaped(&description.compiler)));
    text.push_str(&format!(
        "cflags = {}\n",
        escaped(&description.compile.join(" "))
    ));
    let include = if let Some(header) = &description.header {
        text.push_str(&format!("pch = {}\n", escaped(&quoted(header))));
        " -Winvalid-pch -include $pch"
    } else {
        ""
    };
    text.push_str(&format!(
        "ldflags = {}\n\n",
        escaped(&description.link.join(" "))
    ));
    // Keep the run directory out of persistent manifests. Only generated
    // units use the packed gate's launcher, never providers, PCHs or links.
    let launcher = if std::env::var_os("HGL_PACKED_CXX").is_some_and(|path| !path.is_empty()) {
        r#""$$HGL_PACKED_CXX" packed-compile -- "#
    } else {
        ""
    };
    text.push_str(&format!(
        "rule unit\n  command = {launcher}$cxx $cflags{include} -MD -MF $out.d -c $in -o $out\n  \
         depfile = $out.d\n  deps = gcc\n  description = compile $in\n\n"
    ));
    text.push_str(&format!(
        "# An entry unit, which includes the test host's light header alone, or\n\
         # an application's host's, and is compiled with no precompiled header.\n\
         rule entry\n  command = {launcher}$cxx $cflags -MD -MF $out.d -c $in -o $out\n  \
         depfile = $out.d\n  deps = gcc\n  description = compile $in\n\n\
         # A provider of the program's native functions, which its author wrote, and\n\
         # the unit that names what its header declares. The header is read first, so\n\
         # a definition that disagrees with it does not compile. The objects are read\n\
         # for their symbols, which one made for link-time optimisation lacks.\n\
         rule provider\n  command = $cxx $cflags -fno-lto $native -MD -MF $out.d -c $in -o $out\n  \
         depfile = $out.d\n  deps = gcc\n  description = compile $in\n\n\
         rule link\n  command = $cxx -o $out $in $ldflags\n  description = link $out\n\n",
    ));
    if let Some(path) = core_pch {
        // Clang chains the runtime PCH. GCC accepts one PCH per unit,
        // so its wrapper reads the runtime through mod-core.h instead.
        let base = match description.family {
            Family::AppleClang => include,
            Family::Gcc => "",
        };
        text.push_str(&format!(
            "rule precompile\n  command = $cxx $cflags{base} -MD -MF $out.d -MT $out -x c++-header $in -o $out\n  \
             depfile = $out.d\n  deps = gcc\n  description = precompile $in\n\n\
             build {path}: precompile {CORE_WRAPPER} | modules/mod-core.h\n"
        ));
    }
    for unit in &output.units {
        text.push_str(&format!(
            "build {}: unit {}",
            ninja_path(&object(&unit.source)),
            ninja_path(&unit.source)
        ));
        if unit.includes_core
            && let Some(path) = core_pch
        {
            text.push_str(&format!(" | {path}\n  pch = {CORE_WRAPPER}"));
        }
        text.push('\n');
    }
    for native in &output.providers {
        let [provider, check] = provider_objects(native);
        let root = quoted(&format!("-I{}", native.root));
        text.push_str(&format!(
            "build {}: provider {} | {}\n  native = {}\nbuild {}: provider {}\n",
            ninja_path(&provider),
            ninja_path(&native.source()),
            ninja_path(&inputs_path(native)),
            escaped(&format!("{root} -include {}", quoted(&native.header()))),
            ninja_path(&check),
            ninja_path(&native.check),
        ));
    }
    let provided = |providers: &[usize]| -> Vec<String> {
        providers
            .iter()
            .map(|&index| ninja_path(&object(&provider_source(&output.providers[index]))))
            .collect()
    };
    for executable in output.executables.iter().filter(|_| tests) {
        text.push_str(&format!(
            "build {}: entry {}\n",
            ninja_path(&object(&executable.source)),
            ninja_path(&executable.source)
        ));
        let mut objects = vec![ninja_path(&object(&executable.source))];
        objects.extend(
            executable
                .units
                .iter()
                .map(|&unit| ninja_path(&object(&output.units[unit].source))),
        );
        objects.extend(provided(&executable.providers));
        text.push_str(&format!(
            "build {}: link {}\n",
            ninja_path(&test_target(executable)),
            objects.join(" ")
        ));
    }
    // UNIT-14: an application's executable, linked as a module's tests'
    // is, from its entry unit and the units it needs.
    for application in &output.applications {
        let Some(source) = &application.source else {
            continue;
        };
        text.push_str(&format!(
            "build {}: entry {}\n",
            ninja_path(&object(source)),
            ninja_path(source)
        ));
        let mut objects = vec![ninja_path(&object(source))];
        objects.extend(
            application
                .units
                .iter()
                .map(|&unit| ninja_path(&object(&output.units[unit].source))),
        );
        objects.extend(provided(&application.providers));
        text.push_str(&format!(
            "build {}: link {}\n",
            ninja_path(&application_target(&application.path)),
            objects.join(" ")
        ));
    }
    text
}

/// The test executable's path, with the host's executable suffix where required.
fn test_target(executable: &Executable) -> String {
    test_target_stem(&executable.stem)
}

pub(super) fn test_target_stem(stem: &str) -> String {
    format!("bin/{stem}{}", std::env::consts::EXE_SUFFIX)
}

/// The path, in the build, of the executable of application `path`:
/// `run/app-demo-app`, with the host's executable suffix where required.
pub(super) fn application_target(path: &str) -> String {
    format!(
        "run/{}{}",
        application_stem(path),
        std::env::consts::EXE_SUFFIX
    )
}

/// How many translation units the build of `output` has: a module's
/// unit each, an entry unit for each application, the source and the check
/// of each provider, and, with `tests`, an entry unit for each test
/// executable.
fn translation_units(output: &Output, tests: bool) -> usize {
    let applications = output
        .applications
        .iter()
        .filter(|application| application.source.is_some())
        .count();
    let executables = if tests { output.executables.len() } else { 0 };
    output.units.len() + applications + executables + 2 * output.providers.len()
}

/// The objects of a provider: its own and its check's.
fn provider_objects(native: &Native) -> [String; 2] {
    [object(&provider_source(native)), object(&native.check)]
}

/// The objects among a build's `artifacts`.
fn objects(artifacts: &[String]) -> impl Iterator<Item = &String> {
    artifacts
        .iter()
        .filter(|artifact| artifact.starts_with("obj/"))
}

/// The object a unit at `source` is compiled to, such as
/// `obj/modules/mod-demo-calc.o` for `modules/mod-demo-calc.cpp`.
fn object(source: &str) -> String {
    format!("obj/{}.o", source.trim_end_matches(".cpp"))
}

/// Workspace subdirectories where the C++ compiler writes objects and side
/// products (such as `-fdump-*`, `-gsplit-dwarf`, coverage, or `-save-temps`).
const OBJECT_DIRS: [&str; 3] = ["obj/modules", "obj/tests", "obj/applications"];

/// Prefixes of the planned objects and any Core precompilation outputs.
fn object_prefixes(artifacts: &[String], core_pch: bool) -> Vec<String> {
    artifacts
        .iter()
        .filter_map(|artifact| {
            let stem = artifact.strip_suffix(".o")?;
            OBJECT_DIRS
                .iter()
                .any(|dir| stem.starts_with(&format!("{dir}/")))
                .then(|| format!("{stem}."))
        })
        .chain(core_pch.then(|| format!("modules/{CORE_PRODUCT_PREFIX}")))
        .collect()
}

/// Digests of compiler outputs beside objects and the Core wrapper.
fn snapshot_object_outputs(
    directory: &Path,
    prefixes: &[String],
) -> BTreeMap<String, Option<blake3::Hash>> {
    let mut found = BTreeMap::new();
    if prefixes.is_empty() {
        return found;
    }
    let modules = prefixes
        .iter()
        .any(|prefix| prefix.starts_with("modules/"))
        .then_some("modules");
    for dir in OBJECT_DIRS.into_iter().chain(modules) {
        let Ok(entries) = fs::read_dir(directory.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_file() {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let relative = format!("{dir}/{name}");
            if relative != CORE_WRAPPER
                && prefixes.iter().any(|prefix| relative.starts_with(prefix))
            {
                found.insert(relative, file_digest(&entry.path()).ok());
            }
        }
    }
    found
}

/// Relative paths of files matching `prefixes` that were created or whose
/// bytes changed since `before`.
fn changed_object_outputs(
    directory: &Path,
    prefixes: &[String],
    before: &BTreeMap<String, Option<blake3::Hash>>,
) -> Vec<String> {
    snapshot_object_outputs(directory, prefixes)
        .into_iter()
        .filter(|(path, digest)| before.get(path) != Some(digest))
        .map(|(path, _)| path)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::time::Duration;

    use tempfile::tempdir;

    use super::{
        Workspace, changed_object_outputs, first_failure, lock, lock_or_wait,
        lock_workspace_telling, ninja_path, object_prefixes, progress, quoted, say_apart,
        snapshot_object_outputs,
    };
    use crate::hgraph::stamp::{PreviousBuild, Stamp};

    /// #5645: an error below the notes of its templates is shown, before
    /// them, and what another step printed is not.
    #[test]
    fn a_failed_build_shows_its_errors_first() {
        let notes = "forwards.h:70:5: required from here\n".repeat(40);
        let printed = format!(
            "[1/3] compile a.cpp\nFAILED: [code=1] obj/a.o\ng++ -c a.cpp -o obj/a.o\n\
             {notes}forwards.h:70:9: error: use of deleted function\n   70 | start(node);\n\
             [2/3] compile b.cpp\nFAILED: [code=1] obj/b.o\ng++ -c b.cpp -o obj/b.o\n\
             b.cpp:1:1: error: another\nninja: build stopped: subcommand failed.\n"
        );
        let said = first_failure(&printed, progress::DEFAULT);
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(
            lines[..3],
            [
                "FAILED: [code=1] obj/a.o",
                "forwards.h:70:9: error: use of deleted function",
                "forwards.h:70:5: required from here",
            ]
        );
        assert_eq!(lines.len(), 22);
        assert!(!said.contains("another") && !said.contains("g++"), "{said}");
        assert_eq!(
            first_failure("ninja: error: no input\n", progress::DEFAULT),
            "ninja: error: no input"
        );
    }

    /// #5645: a tool's line in brackets belongs to its step, and the next
    /// step is told by the form that the caller gave Ninja.
    #[test]
    fn a_failed_step_ends_at_the_next_status_line() {
        for (form, next) in [
            (progress::DEFAULT, "[2/3] compile b.cpp"),
            ("%p %es> ", " 66% 1.250s> compile b.cpp"),
        ] {
            let printed = format!(
                "FAILED: [code=1] obj/a.o\ng++ -c a.cpp -o obj/a.o\n[compiler] note: first\n\
                 [compiler] error: oops\na.cpp:2:1: error: later\n{next}\n\
                 b.cpp:1:1: warning: of another step\n"
            );
            assert_eq!(
                first_failure(&printed, form),
                "FAILED: [code=1] obj/a.o\n[compiler] error: oops\n\
                 a.cpp:2:1: error: later\n[compiler] note: first",
                "{form}"
            );
        }
    }

    /// The caller's form can begin as the heading of a failed step does.
    #[test]
    fn a_status_line_is_no_failed_step() {
        let printed = "FAILED: [1/2] compile a.cpp\nFAILED: [2/2] compile b.cpp\n\
                       FAILED: [code=1] obj/b.o\ng++ -c b.cpp -o obj/b.o\nb.cpp:1:1: error: oops\n\
                       ninja: build stopped: subcommand failed.\n";
        assert_eq!(
            first_failure(printed, "FAILED: [%f/%t] "),
            "FAILED: [code=1] obj/b.o\nb.cpp:1:1: error: oops"
        );
    }

    /// #5943: a step can print the word, within a line or at its start, and right
    /// after the status line too. No failed step is then named by it.
    #[test]
    fn a_warning_is_no_failed_step() {
        let failed = "FAILED: [code=1] obj/b.o\ng++ -c b.cpp -o obj/b.o\n";
        for warning in [
            "a.cpp:1: warning: FAILED: optional check",
            "a.cpp:1: warning: of several lines\nFAILED: optional check",
            "FAILED: optional check",
            "FAILED: optional check\na.cpp:1: note: of the check",
            "a.cpp:1: note: try again\nFAILED: obj/a.o\ng++ -c a.cpp -o obj/a.o",
        ] {
            let passed = format!("[1/2] compile a.cpp\n{warning}\n");
            let printed = format!(
                "{passed}[2/2] compile b.cpp\n{failed}FAILED: a note\nb.cpp:1:1: error: oops\n\
                 ninja: build stopped: subcommand failed.\n"
            );
            assert_eq!(
                first_failure(&printed, progress::DEFAULT),
                "FAILED: [code=1] obj/b.o\nb.cpp:1:1: error: oops\nFAILED: a note",
                "{warning}"
            );
            // Where Ninja names no step, the last lines are shown as they are.
            let stopped = format!("{passed}ninja: error: no input");
            assert_eq!(first_failure(&stopped, progress::DEFAULT), stopped);
        }
    }

    /// #5943: the caller's form can have several lines, so that none is known as
    /// a status line. The step is then named by its output alone.
    #[test]
    fn a_failed_step_is_found_after_an_unknown_status_line() {
        let printed = "step 1\nof 1: compile a.cpp\nFAILED: [code=1] obj/a.o\n\
                       g++ -c a.cpp -o obj/a.o\na.cpp:1:1: error: oops\n\
                       ninja: build stopped: subcommand failed.\n";
        assert_eq!(
            first_failure(printed, "step %f\nof %t: "),
            "FAILED: [code=1] obj/a.o\na.cpp:1:1: error: oops"
        );
    }

    /// Ninja before version 1.13 prints no exit code. It quotes a path in the
    /// command alone.
    #[test]
    fn a_failed_step_is_named_by_its_output() {
        for (line, command, named) in [
            ("FAILED: obj/a.o ", "g++ -c a.cpp -o obj/a.o", true),
            ("FAILED: [code=1] bin/a ", "g++ -o bin/a obj/a.o -lm", true),
            (
                "FAILED: obj/a b.o ",
                "g++ -c 'a b.cpp' -o 'obj/a b.o'",
                true,
            ),
            ("FAILED: obj/a", "g++ -c a.cpp -o obj/a.o", false),
            ("FAILED: ", "g++ -c a.cpp -o obj/a.o", false),
            ("note: FAILED: obj/a.o", "g++ -c a.cpp -o obj/a.o", false),
        ] {
            assert_eq!(super::is_failed_step(line, command), named, "{line}");
        }
    }

    /// A lock that is free is taken with nothing said. One that is held is refused
    /// first, which is said, and is had once its holder lets it go.
    #[test]
    fn a_held_lock_is_waited_for_and_said() {
        let directory = tempdir().unwrap();
        let held = lock_or_wait(directory.path(), || panic!("the lock is free")).unwrap();
        let (says, said) = channel();
        std::thread::scope(|scope| {
            let waiting = scope
                .spawn(|| lock_or_wait(directory.path(), move || says.send(()).unwrap()).map(drop));
            // A limit for a hang. The lock is let go before any check, as the
            // scope waits for the thread where one fails.
            let refused = said.recv_timeout(Duration::from_secs(30));
            let waits = !waiting.is_finished();
            drop(held);
            waiting.join().unwrap().unwrap();
            refused.expect("the lock is refused while it is held");
            assert!(waits);
        });
        drop(lock(directory.path()).unwrap());
    }

    /// A writer whose reader has stalled: a write lasts until the test lets it go.
    struct Stalled {
        go: Receiver<()>,
        wrote: Sender<Vec<u8>>,
    }

    impl std::io::Write for Stalled {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let _ = self.go.recv();
            let _ = self.wrote.send(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The interrupt handler says its line to a stalled reader and goes on: the
    /// call returns while the write is held.
    #[test]
    fn a_stalled_reader_does_not_hold_what_is_said() {
        let (release, go) = channel();
        let (wrote, written) = channel();
        let (returns, returned) = channel();
        let caller = std::thread::spawn(move || {
            let _ = returns.send(say_apart(Stalled { go, wrote }, "stopping".to_string()));
        });
        // Limits for a hang. The writer is let go before the join and any check.
        let limit = Duration::from_secs(30);
        let ends = returned.recv_timeout(limit);
        let held = written.try_recv().is_err();
        drop(release);
        caller.join().unwrap();
        let ends = ends.expect("the call returns while the write is held");
        assert!(held);
        let ended = ends.recv_timeout(limit);
        assert_eq!(ended, Err(RecvTimeoutError::Disconnected));
        let bytes: Vec<u8> = written.iter().flatten().collect();
        assert_eq!(bytes, b"stopping\n");
    }

    /// A workspace is had once its holder lets it go, while what hgl said of
    /// the wait is still held by a stalled reader.
    #[test]
    fn a_stalled_reader_does_not_hold_the_workspace() {
        let directory = tempdir().unwrap();
        let held = lock(directory.path()).unwrap();
        let (release, go) = channel();
        let (wrote, written) = channel();
        let (says, said) = channel();
        let (takes, taken) = channel();
        let path = directory.path().to_owned();
        let command = std::thread::spawn(move || {
            let lock = lock_workspace_telling(&path, move |line| {
                let _ = says.send(());
                drop(say_apart(Stalled { go, wrote }, line));
            });
            let _ = takes.send(lock.map(drop));
        });
        // Limits for a hang. All is let go before the join and any check.
        let limit = Duration::from_secs(30);
        let refused = said.recv_timeout(limit);
        drop(held);
        let taken = taken.recv_timeout(limit);
        let stalled = written.try_recv().is_err();
        drop(release);
        command.join().unwrap();
        refused.expect("the lock is refused while it is held");
        taken
            .expect("the lock is had while the line is not written")
            .unwrap();
        assert!(stalled);
        let bytes: Vec<u8> = written.iter().flatten().collect();
        let line = String::from_utf8(bytes).unwrap();
        assert!(line.starts_with("hgl: waiting for another command that uses "));
    }

    /// #3789: the other inventory must not enter an unrelated directory
    /// or wait on a second name for the lock it already holds.
    #[cfg(unix)]
    #[test]
    fn the_second_inventory_refuses_aliases_and_foreign_files() {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let child = root.join(".hgl-tests");
        std::os::unix::fs::symlink(root, &child).unwrap();
        assert!(workspace.other(true, true).is_err());
        fs::remove_file(&child).unwrap();
        fs::create_dir(&child).unwrap();
        fs::write(child.join("notes"), "keep").unwrap();
        assert!(workspace.other(true, true).is_err());
        fs::hard_link(root.join(super::LOCK), child.join(super::LOCK)).unwrap();
        assert!(workspace.other(true, true).is_err());
        fs::remove_file(child.join(super::LOCK)).unwrap();
        fs::write(child.join(super::LOCK), "").unwrap();
        assert!(workspace.other(true, true).is_err());
        assert_eq!(fs::read(child.join("notes")).unwrap(), b"keep");
        fs::remove_file(child.join("notes")).unwrap();
        let other = workspace.other(true, true).unwrap().unwrap();
        other.mark_child().unwrap();
        drop(other);
        fs::write(child.join("notes"), "keep").unwrap();
        crate::hgraph::clean::workspace(&workspace, None).unwrap();
        assert!(workspace.other(true, true).unwrap().is_some());
        fs::write(child.join("build.ninja"), "handwritten").unwrap();
        assert!(workspace.other(true, true).is_err());
    }

    /// #3476: stamp invalidation may run before a build plan exists.
    #[test]
    fn stamp_paths_cannot_alias_an_input() {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let source = root.join("source.hgl");
        fs::write(&source, "module demo").unwrap();
        let inputs = [super::SourcePath::given(source.clone())];
        for name in crate::hgraph::stamp::STAMP_FILES {
            let stamp = root.join(name);
            fs::hard_link(&source, &stamp).unwrap();
            let opened = Workspace::open(
                Some(root),
                &inputs,
                root,
                false,
                hgl_driver::target::Optimisation::None,
            )
            .unwrap()
            .protect(&inputs);
            assert!(matches!(opened, Err(reason) if reason.contains("would overwrite input")));
            assert_eq!(fs::read(&stamp).unwrap(), b"module demo");
            fs::remove_file(stamp).unwrap();
        }
        Workspace::open(
            Some(root),
            &inputs,
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap()
        .protect(&inputs)
        .unwrap();
    }

    /// #3476: an alias used for discovery can change even after indexing.
    /// The second, unchanged explicit name must still protect the input.
    #[test]
    fn an_indexed_alias_cannot_hide_a_second_explicit_input() {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let stamp = root.join(".hgl-built.json");
        let alias = root.join("alias.hgl");
        fs::write(&stamp, b"module demo").unwrap();
        fs::hard_link(&stamp, &alias).unwrap();
        let roots = [alias.clone(), stamp.clone()].map(super::SourcePath::given);
        let workspace = Workspace::open(
            Some(root),
            &roots,
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        fs::remove_file(&alias).unwrap();
        fs::write(&alias, b"module other").unwrap();
        let opened = workspace.protect(&roots[..1]);
        assert!(matches!(opened, Err(reason) if reason.contains("would overwrite input")));
        assert_eq!(fs::read(stamp).unwrap(), b"module demo");
    }

    /// #3476: a saved input can gain a new identity between preflights.
    #[test]
    fn replacing_an_indexed_input_blocks_invalidation_and_generation() {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let source = root.join("source.hgl");
        fs::write(&source, "module demo").unwrap();
        let inputs = [super::SourcePath::given(source.clone())];
        let workspace = Workspace::open(
            Some(root),
            &inputs,
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap()
        .protect(&inputs)
        .unwrap();
        let stamp = root.join(".hgl-built.json");
        fs::write(&stamp, "module edited").unwrap();
        fs::remove_file(&source).unwrap();
        fs::hard_link(&stamp, &source).unwrap();
        assert!(PreviousBuild::invalidate(&workspace, None).is_err());
        assert_eq!(fs::read(&stamp).unwrap(), b"module edited");
        let file = hgl_hgraph::File {
            path: "source.hgl".into(),
            text: String::new(),
        };
        assert!(workspace.check_generated(&[file]).is_err());
    }

    /// #3550: check depfiles for both the provider and its generated check.
    #[test]
    fn provider_depfiles_cannot_overwrite_inputs() {
        let output = super::Output {
            units: vec![],
            files: vec![],
            executables: vec![],
            tests: vec![],
            applications: vec![],
            providers: vec![super::Native {
                provider: hgl_hgraph::provider::Provider {
                    module: "demo".into(),
                    namespace: "demo".into(),
                    header: "demo.hpp".into(),
                    text: String::new(),
                    source: "demo.cpp".into(),
                    stub: String::new(),
                    functions: vec![],
                },
                root: "native/hgraph".into(),
                stem: "prov-demo".into(),
                check: "modules/check-demo.cpp".into(),
            }],
        };
        for name in ["prov-demo.o.d", "check-demo.o.d"] {
            let directory = tempdir().unwrap();
            let root = directory.path();
            let objects = root.join("obj/modules");
            fs::create_dir_all(&objects).unwrap();
            let source = objects.join(name);
            fs::write(&source, "module demo").unwrap();
            let inputs = [super::SourcePath::given(source.clone())];
            let workspace = Workspace::open(
                Some(root),
                &inputs,
                root,
                false,
                hgl_driver::target::Optimisation::None,
            )
            .unwrap()
            .protect(&inputs)
            .unwrap();
            let error = workspace
                .build(
                    &root.join("missing-ninja"),
                    super::BuildPlan::program(&output, false),
                    &super::Providers::default(),
                    None,
                    None,
                    &super::Interrupt::default(),
                )
                .unwrap_err();
            assert!(error.contains("would overwrite input"), "{error}");
            assert!(error.contains(source.to_str().unwrap()), "{error}");
            assert_eq!(fs::read(&source).unwrap(), b"module demo");
        }
    }

    /// #3789: the decision follows the shared work in the selected units.
    #[test]
    fn core_precompilation_counts_only_planned_readers() {
        let mut output = super::Output {
            units: vec![],
            files: vec![hgl_hgraph::File {
                path: "modules/mod-core.h".into(),
                text: "declarations".repeat(5),
            }],
            executables: vec![],
            tests: vec![],
            applications: vec![],
            providers: vec![],
        };
        for index in 0..4 {
            let source = format!("modules/mod-core.{index}.cpp");
            output.files.push(hgl_hgraph::File {
                path: source.clone(),
                text: "body".into(),
            });
            output.units.push(hgl_hgraph::Unit {
                module: "core".into(),
                test_only: false,
                source,
                header: "modules/mod-core.h".into(),
                includes_core: true,
            });
        }
        let family = Some(super::Family::Gcc);
        let plan = super::BuildPlan::program(&output, false);
        assert!(plan.with_core_pch(&output, family).core_pch.is_some());
        let mut selection = super::BuildPlan::program(&output, false);
        selection.artifacts.truncate(2);
        assert!(selection.with_core_pch(&output, family).core_pch.is_none());
        output.files[0].text = "tiny".into();
        assert!(
            super::BuildPlan::program(&output, false)
                .with_core_pch(&output, family)
                .core_pch
                .is_none()
        );
    }

    /// A manifest write error after debug generation must preserve copy ownership.
    #[test]
    fn failed_manifest_keeps_debug_copy_digests_for_clean() {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            true,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let original = "debug-sources/core.hgl.source";
        let edited = "debug-sources/calendar.hgl.source";
        // A generated child makes the manifest destination a directory
        // after preflight, so publishing the manifest itself fails.
        let obstruction = "build.ninja/child";
        let output = super::Output {
            files: [original, edited, obstruction]
                .into_iter()
                .map(|path| hgl_hgraph::File {
                    path: path.into(),
                    text: "generated".into(),
                })
                .collect(),
            units: vec![],
            executables: vec![],
            tests: vec![],
            applications: vec![],
            providers: vec![],
        };
        let description = super::Description {
            family: super::Family::Gcc,
            compiler: "g++".into(),
            compile: vec![],
            link: vec![],
            header: None,
            libraries: vec![],
        };
        let error = workspace
            .write(
                &output,
                &super::BuildPlan::program(&output, false),
                &super::Providers::default(),
                &super::Files::default(),
                &description,
                false,
            )
            .unwrap_err();
        assert!(
            error.contains("build.ninja could not be written"),
            "{error}"
        );
        assert!(!root.join(".hgl-built.json").exists());
        fs::remove_file(root.join(obstruction)).unwrap();
        fs::remove_dir(workspace.manifest()).unwrap();

        fs::write(root.join(edited), "edited").unwrap();
        let previous = PreviousBuild::read(&workspace).unwrap();
        crate::hgraph::clean::workspace(&workspace, Some(&previous)).unwrap();
        assert!(!root.join(original).exists());
        assert_eq!(fs::read(root.join(edited)).unwrap(), b"edited");
    }

    #[test]
    fn only_module_units_use_the_optional_precompiled_header() {
        let output = super::Output {
            units: vec![hgl_hgraph::Unit {
                module: "demo".into(),
                test_only: false,
                source: "modules/mod-demo.cpp".into(),
                header: "modules/mod-demo.h".into(),
                includes_core: false,
            }],
            files: vec![],
            executables: vec![],
            tests: vec![],
            applications: vec![],
            providers: vec![],
        };
        let mut description = super::Description {
            family: crate::hgraph::sdk::Family::Gcc,
            compiler: "g++".into(),
            compile: vec!["-std=c++23".into()],
            link: vec![],
            header: Some("with space/hgl_pch.h".into()),
            libraries: vec![],
        };
        // UNIT-11: a single node without Core keeps only the toolchain PCH.
        let plan = super::BuildPlan::program(&output, true)
            .with_core_pch(&output, Some(description.family));
        assert!(plan.core_pch.is_none());
        let default = super::ninja_file(&output, &description, true, plan.core_pch.as_deref());
        assert!(!default.contains("mod-core"));
        let variable = "pch = 'with space/hgl_pch.h'\n";
        let flags = " -Winvalid-pch -include $pch";
        assert!(default.contains(variable));
        assert!(default.contains(&format!("rule unit\n  command = $cxx $cflags{flags} -MD")));
        assert_eq!(default.matches("$pch").count(), 1);
        description.header = None;
        let plain = super::ninja_file(&output, &description, true, None);
        assert!(!plain.contains("pch"));
        assert!(
            plain.contains("rule unit\n  command = $cxx $cflags -MD -MF $out.d -c $in -o $out")
        );
        assert!(plain.contains("build obj/modules/mod-demo.o: unit modules/mod-demo.cpp"));
        assert_eq!(plain, default.replace(variable, "").replace(flags, ""));
    }

    #[test]
    fn a_word_is_quoted_only_where_it_needs_to_be() {
        assert_eq!(quoted("-DFMT_SHARED"), "-DFMT_SHARED");
        assert_eq!(quoted("/a b"), "'/a b'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
    }

    #[test]
    fn a_path_is_escaped_for_ninja() {
        assert_eq!(ninja_path("bin/a b:c$"), "bin/a$ b$:c$$");
        assert_eq!(ninja_path("/a|b/$c"), "/a${pipe}b/$$c");
    }

    /// NATIVE-7: provider input scans and workspace cleanup agree on
    /// ownership of headers containing test-only leaf registrations.
    #[test]
    fn generated_test_leaf_headers_are_workspace_outputs() {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        fs::create_dir(root.join("modules")).unwrap();
        let generated = std::path::Path::new("modules/test-leaves-suite.h");
        let handwritten = std::path::Path::new("modules/test-leaves-local.h");
        fs::write(
            root.join(generated),
            format!("{}\n#pragma once\n", hgl_hgraph::GENERATED_HEADER),
        )
        .unwrap();
        fs::write(root.join(handwritten), "#pragma once\n").unwrap();
        assert!(crate::hgraph::clean::is_output(
            &root.join(generated),
            generated,
            |_| false
        ));
        assert!(!crate::hgraph::clean::is_output(
            &root.join(handwritten),
            handwritten,
            |_| false
        ));
        crate::hgraph::clean::workspace(&workspace, None).unwrap();
        assert!(!root.join(generated).exists());
        assert!(root.join(handwritten).is_file());
    }

    /// NATIVE-7, #2800: recording object outputs captures arbitrary compiler
    /// side products written beside planned objects (such as GCC's
    /// `-fdump-rtl-final` dumps) while leaving pre-existing user files and
    /// colliding names for non-existent modules unrecorded.
    #[test]
    fn records_only_written_outputs_of_planned_objects() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        fs::create_dir_all(root.join("obj/modules")).unwrap();
        // Pre-existing user files: directly under obj/, colliding prefix+suffix
        // for a module that is not in this build, and an untouched file sharing
        // a real module's stem.
        fs::write(root.join("obj/value.hpp"), "#define PICKED 2\n").unwrap();
        fs::write(root.join("obj/modules/mod-options.i"), "#define PICKED 2\n").unwrap();
        fs::write(
            root.join("obj/modules/mod-demo-twice.i"),
            "#define PICKED 2\n",
        )
        .unwrap();

        let artifacts = vec!["obj/modules/mod-demo-twice.o".to_string()];
        fs::create_dir(root.join("modules")).unwrap();
        let dump = "modules/mod-core.pch.h.gch-mod-core.pch.h.005t.original";
        let untouched = "modules/mod-core.pch.notes";
        fs::write(root.join(untouched), "mine").unwrap();
        let prefixes = object_prefixes(&artifacts, true);
        let before = snapshot_object_outputs(root, &prefixes);

        // Simulate GCC writing dumps beside the PCH and a module object.
        fs::write(root.join(dump), "tree dump").unwrap();
        fs::write(root.join("modules/mod-core.pch.h.gch"), "pch").unwrap();
        fs::write(root.join("obj/modules/mod-demo-twice.o"), "obj bytes").unwrap();
        fs::write(
            root.join("obj/modules/mod-demo-twice.cpp.364r.final"),
            "rtl dump",
        )
        .unwrap();

        let written = changed_object_outputs(root, &prefixes, &before);
        assert_eq!(
            written,
            vec![
                "modules/mod-core.pch.h.gch",
                dump,
                "obj/modules/mod-demo-twice.cpp.364r.final",
                "obj/modules/mod-demo-twice.o",
            ]
        );
        Stamp::record_previous_optional(&workspace, &written).unwrap();
        let previous = PreviousBuild::read_dir(root).unwrap();
        assert!(previous.matches_artifact(root, "obj/modules/mod-demo-twice.o"));
        assert!(previous.matches_artifact(root, "obj/modules/mod-demo-twice.cpp.364r.final"));
        assert!(!previous.matches_artifact(root, "obj/value.hpp"));
        assert!(!previous.matches_artifact(root, "obj/modules/mod-options.i"));
        assert!(!previous.matches_artifact(root, "obj/modules/mod-demo-twice.i"));
        assert!(crate::hgraph::clean::is_output(
            &root.join(dump),
            std::path::Path::new(dump),
            |name| previous.matches_artifact(root, name)
        ));
        crate::hgraph::clean::workspace(&workspace, Some(&previous)).unwrap();
        assert!(!root.join(dump).exists());
        assert!(root.join(untouched).is_file());
    }
}
