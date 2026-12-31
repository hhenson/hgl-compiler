//! `hgl run --target hgraph`: an application's executable built and run
//! once (UNIT-14, RUN-1), a stop of its host passed on to it (CRUN-2),
//! and what it recorded read back.
//!
//! The executable is `run/<application-stem>` of the program's workspace,
//! `EXECUTABLE RESULTS`, and its `main` is the runtime library's host of
//! the run (`hglrt/application_host.h`). It writes RESULTS as the run
//! goes, one line for each thing that happens:
//!
//! ```text
//! start                the run is about to start
//! published TIME TEXT  one publication of the run's output
//! stopped              the run ended, every publication of its output above
//! stopped none         the run ended, and its entry has no result
//! host                 the host asked the run to stop, before `stopped`
//! failed TEXT          the run failed, and has no output
//! ```
//!
//! What the program writes goes to this process's stream of the same name
//! as the run goes (OUT-1): its standard error is this process's, and its
//! standard output is a pipe copied to this process's, so that what
//! reports the run's output can begin a line of its own. hgraph's log goes
//! to standard error (`runtime/hgraph/src/application.cpp`). The
//! executable's standard input is a pipe a stop is passed down.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use hgl_driver::outln;
use hgl_driver::progress::{self, Phase};
use hgl_driver::stdout;
use hgl_driver::tree::SourcePath;
use hgl_hgraph::application_stem;

use super::build::Workspace;
use super::inputs::check_output;
use super::sdk::Hgraph;
use super::stamp::Stamp;

/// What became of an application given to [`launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RanApplication {
    /// The run ended, as core's CRUN-1 has one: built, started,
    /// evaluated and stopped.
    Stopped {
        /// The run's output (RUN-1): each publication of the entry's
        /// result in time order, as its instant and its value, both as
        /// text. `None` for an entry with no result.
        output: Option<Vec<(String, String)>>,
        /// True where the run ended because its host asked it to
        /// (CRUN-2), and not at its end.
        by_host: bool,
    },
    /// The run failed, with what the host said of it. Core's CRUN-6: "A
    /// run that failed has no output."
    Failed(String),
    /// It was not run to an end, with the reason: its executable was not
    /// built, did not start or stopped early.
    NotRun(String),
}

/// What asks an application's run to stop, as its host (core's CRUN-2: "A
/// real-time run ... ends there, or when its host stops it if that is
/// first"). It may be asked
/// from any thread while the run goes: by what handles an interrupt of
/// `hgl`, say.
///
/// The first request goes to the executable down its standard input, so
/// that it reaches the run however `hgl` came to ask: a signal sent to
/// `hgl` alone reaches no other process. A run in real time then ends as
/// it does at its end, and what it recorded is its output. A second
/// request ends the executable as it is, and the run has no output.
#[derive(Clone, Default)]
pub(super) struct Stop {
    /// How many times it was asked, and the executable's process while it
    /// runs. A lock, since it is asked from one thread and the run is
    /// waited for on another.
    state: Arc<Mutex<StopState>>,
}

/// What a [`Stop`] holds.
#[derive(Default)]
struct StopState {
    /// How many times a stop was asked for.
    asked: u32,
    /// The executable's process, from when it starts until it has ended.
    running: Option<Child>,
}

impl Stop {
    /// A stop not yet asked for.
    pub(super) fn new() -> Stop {
        Stop::default()
    }

    /// Asks the run to stop. One asked for before the executable starts
    /// is kept for it.
    pub(super) fn ask(&self) {
        let mut state = self.lock();
        state.asked += 1;
        state.pass_on();
    }

    /// The state, even where a thread died holding its lock.
    fn lock(&self) -> std::sync::MutexGuard<'_, StopState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl StopState {
    /// Passes what was asked to the executable, where it has started.
    fn pass_on(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        if self.asked > 1 {
            // It may have ended by itself already.
            let _ = running.kill();
        } else if self.asked == 1
            && let Some(pipe) = &mut running.stdin
        {
            // One that has ended reads nothing, and needs no stop.
            let _ = pipe.write_all(b"stop\n").and_then(|()| pipe.flush());
        }
    }
}

/// The variable that names where an executable finds its libraries.
pub(super) type Libraries = Option<(&'static str, std::ffi::OsString)>;

/// Executable and arguments to pass to the debugger.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DebugLaunch {
    executable: String,
    arguments: Vec<String>,
    working_directory: String,
    environment: serde_json::Map<String, serde_json::Value>,
    /// hgraph's libraries the build links ([`Hgraph::json`]).
    hgraph: serde_json::Value,
    /// Source roots recorded in native symbols and their installed locations.
    #[serde(skip_serializing_if = "Option::is_none")]
    source_map: Option<BTreeMap<&'static str, String>>,
}

impl DebugLaunch {
    /// The native debugger fields shared by applications and test modules.
    pub(super) fn new(
        executable: &Path,
        arguments: Vec<String>,
        libraries: &Libraries,
        hgraph: &Hgraph,
    ) -> Result<Self, String> {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        let mut environment = serde_json::Map::new();
        if let Some((name, value)) = libraries {
            let value = value
                .to_str()
                .ok_or_else(|| format!("{name} is not UTF-8"))?;
            environment.insert((*name).into(), value.into());
        }
        let source_map = hgraph
            .debug_sources
            .as_deref()
            .map(debug_path)
            .transpose()?
            .map(|source| BTreeMap::from([("/hgl-release/hgraph", source)]));
        Ok(Self {
            executable: debug_path(executable)?,
            arguments,
            working_directory: debug_path(&cwd)?,
            environment,
            hgraph: hgraph.json(),
            source_map,
        })
    }
}

/// A path as the debugger's launch description gives it.
pub(super) fn debug_path(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("debug launch path is not UTF-8: {}", path.display()))
}

/// The launch description consumed by a native debugger, of a build that
/// links `hgraph`.
pub(super) fn debug_launch(
    workspace: &Workspace,
    inputs: &[SourcePath],
    path: &str,
    libraries: Libraries,
    hgraph: &Hgraph,
) -> Result<DebugLaunch, String> {
    let results = workspace.directory.join("results.txt");
    check_output(&results, inputs, "application results")?;
    DebugLaunch::new(
        &workspace.application(path),
        vec![debug_path(&results)?, "--debug-console".to_string()],
        &libraries,
        hgraph,
    )
}

/// Whether a read of `pipe` would return at once, with bytes or with its
/// end. Waits a moment for that.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn readable(pipe: &impl std::os::fd::AsFd) -> io::Result<bool> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let moment = Timespec {
        tv_sec: 0,
        tv_nsec: 20_000_000,
    };
    let mut asked = [PollFd::new(pipe, PollFlags::IN)];
    Ok(poll(&mut asked, Some(&moment))? > 0)
}

/// How many bytes are in `pipe` now.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn queued(pipe: &impl std::os::fd::AsFd) -> io::Result<u64> {
    Ok(rustix::io::ioctl_fionread(pipe)?)
}

/// The target builds on no other system: there a read waits for the end.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn readable<T>(_: &T) -> io::Result<bool> {
    Ok(true)
}

/// As [`readable`]: all there is up to the pipe's end.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn queued<T>(_: &T) -> io::Result<u64> {
    Ok(u64::MAX)
}

/// Copies what the program writes, `from`, to `to` as it comes, until the
/// pipe's end or until the program `ended`. Then it copies the bytes that
/// are `queued` at that moment and no more: a process the program started
/// may hold the pipe open, and write to it, for longer. `ready` says whether
/// a read would return at once. True where the last line copied has no line
/// end. A failure to write is recorded for the command's status, and the
/// rest is still read: the program does not fail, or wait on a full pipe,
/// because nobody reads its output.
fn pass_on_output<R: Read>(
    mut from: R,
    ended: &AtomicBool,
    mut ready: impl FnMut(&R) -> io::Result<bool>,
    queued: impl Fn(&R) -> io::Result<u64>,
    mut to: impl FnMut(&[u8]) -> io::Result<()>,
) -> bool {
    let mut buffer = [0; 8192];
    let mut line_begun = false;
    // What is still to copy, once the program has ended.
    let mut left: Option<u64> = None;
    loop {
        if left.is_none() && ended.load(Ordering::Acquire) {
            match queued(&from) {
                Ok(count) => left = Some(count),
                Err(error) => {
                    stdout::record(Err(error));
                    return line_begun;
                }
            }
        }
        let read = match left {
            Some(0) => return line_begun,
            // These bytes are there: the read does not wait.
            Some(left) => {
                let most = left.min(buffer.len() as u64) as usize;
                from.read(&mut buffer[..most])
            }
            None => match ready(&from) {
                Ok(true) => from.read(&mut buffer),
                Ok(false) => continue,
                Err(error) => Err(error),
            },
        };
        match read {
            Ok(0) => return line_begun,
            Ok(count) => {
                line_begun = buffer[count - 1] != b'\n';
                stdout::record(to(&buffer[..count]));
                left = left.map(|left| left - count as u64);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                stdout::record(Err(error));
                return line_begun;
            }
        }
    }
}

/// Runs the executable of `application` built in `workspace`, with
/// `libraries` where it finds its libraries, passing it what `stop` is
/// asked and passing on what it writes, and reads what became of the run
/// from the results it writes. Where a record of the run is to follow, a
/// line the program left unfinished on standard output is ended.
pub(super) fn launch(
    workspace: &Workspace,
    inputs: &[SourcePath],
    path: &str,
    libraries: &Libraries,
    stop: &Stop,
) -> RanApplication {
    let stem = application_stem(path);
    let relative = format!("results/{stem}.run.txt");
    let results = workspace.directory.join(&relative);
    if let Err(reason) = check_output(&results, inputs, "application results") {
        return RanApplication::NotRun(reason);
    }
    // What an earlier run recorded is not this run's.
    let cleared = match fs::remove_file(&results) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => fs::create_dir_all(workspace.directory.join("results")),
    };
    if let Err(error) = cleared {
        return RanApplication::NotRun(format!(
            "{} could not be made ready: {error}",
            results.display()
        ));
    }
    let executable = workspace.application(path);
    progress::begin(Phase::Running);
    let mut command = Command::new(&executable);
    if let Some((variable, value)) = libraries {
        command.env(variable, value);
    }
    let started = command
        .arg(&results)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(error) => {
            return RanApplication::NotRun(format!(
                "{} could not be started: {error}",
                executable.display()
            ));
        }
    };
    // A thread of its own reads the pipe while this one waits for the
    // executable, which would otherwise stop at a full pipe.
    let ended = Arc::new(AtomicBool::new(false));
    let written = child.stdout.take().map(|output| {
        let ended = Arc::clone(&ended);
        thread::spawn(move || {
            pass_on_output(output, &ended, readable, queued, |part| {
                let mut to = stdout::lock();
                to.write_all(part)?;
                to.flush()
            })
        })
    });
    // The executable is where a stop can reach it, and one asked for
    // before now is passed on.
    {
        let mut state = stop.lock();
        state.running = Some(child);
        state.pass_on();
    }
    // Waits for it with the lock held only to look: a stop is asked from
    // another thread while this one waits.
    let status = loop {
        let mut state = stop.lock();
        let ended = match state.running.as_mut().map(Child::try_wait) {
            Some(Ok(None)) => None,
            Some(Ok(Some(status))) => Some(Ok(status)),
            Some(Err(error)) => Some(Err(error)),
            None => Some(Err(io::Error::other("the executable was lost"))),
        };
        if let Some(ended) = ended {
            state.running = None;
            break ended;
        }
        drop(state);
        thread::sleep(Duration::from_millis(20));
    };
    ended.store(true, Ordering::Release);
    let status = match status {
        Ok(status) => status,
        Err(error) => {
            progress::end();
            return RanApplication::NotRun(format!(
                "{} could not be waited for: {error}",
                executable.display()
            ));
        }
    };
    // All the program wrote comes before the record of its run.
    let line_begun = written.is_some_and(|written| written.join().unwrap_or(false));
    let _ = Stamp::record_optional(workspace, &[relative.as_str()]);
    let recorded = fs::read_to_string(&results).unwrap_or_default();
    let ran = read_run(&recorded).unwrap_or_else(|started| {
        let when = if started { "while running" } else { "before" };
        RanApplication::NotRun(format!(
            "the executable stopped ({status}) {when} the application"
        ))
    });
    if line_begun && matches!(ran, RanApplication::Stopped { .. }) {
        outln!("");
    }
    // The run's line comes before what it published.
    progress::end();
    ran
}

/// What became of a run, from the results `recorded` its executable
/// wrote; or, where they say no end, whether it had started.
fn read_run(recorded: &str) -> Result<RanApplication, bool> {
    let mut started = false;
    let mut by_host = false;
    let mut published: Vec<(String, String)> = Vec::new();
    for line in recorded.lines() {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        match what {
            "start" => started = true,
            "host" => by_host = true,
            "published" => {
                let (at, value) = rest.split_once(' ').unwrap_or((rest, ""));
                published.push((at.to_string(), unescaped(value)));
            }
            "stopped" => {
                return Ok(RanApplication::Stopped {
                    output: (rest != "none").then_some(published),
                    by_host,
                });
            }
            "failed" => return Ok(RanApplication::Failed(unescaped(rest))),
            _ => {}
        }
    }
    Err(started)
}

/// `text` as the executable meant it: `\\`, `\n` and `\r` are a
/// backslash, a line feed and a carriage return, and a backslash before
/// anything else is kept as it is.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hgraph::sdk::Build;

    fn debug_libraries(root: &Path) -> Hgraph {
        Hgraph {
            build: Build::Debug,
            sdk: root.into(),
            deps: root.into(),
            debug_sources: None,
            found: String::new(),
            tag_mismatch: None,
        }
    }

    /// #3456: even without an executable, launch used to unlink its second
    /// input before spawn failed. A debugger would also truncate a hard link.
    #[test]
    fn application_results_cannot_replace_an_explicit_input() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let source = root.join("stamped.hgl");
        let app = root.join("results/app-demo-app.run.txt");
        fs::create_dir(root.join("results")).unwrap();
        fs::write(&source, "module demo.stamped").unwrap();
        fs::write(&app, "application demo.app").unwrap();
        let roots = [
            SourcePath::given(source.clone()),
            SourcePath::given(app.clone()),
        ];
        let run = launch(&workspace, &roots, "demo.app", &None, &Stop::new());
        assert!(
            matches!(run, RanApplication::NotRun(reason) if reason.contains("would overwrite input"))
        );
        assert_eq!(fs::read(&app).unwrap(), b"application demo.app");

        let debug = root.join("results.txt");
        fs::hard_link(&app, &debug).unwrap();
        let hgraph = debug_libraries(root);
        let launch = debug_launch(&workspace, &roots, "demo.app", None, &hgraph);
        assert!(matches!(launch, Err(reason) if reason.contains("would overwrite input")));
        assert_eq!(fs::read(&source).unwrap(), b"module demo.stamped");
        assert_eq!(fs::read(&app).unwrap(), b"application demo.app");
        fs::remove_file(&debug).unwrap();
        fs::write(&debug, "previous result").unwrap();
        assert!(debug_launch(&workspace, &roots, "demo.app", None, &hgraph).is_ok());
    }

    /// #3456: a source reached through a directory and a symlink retains its
    /// original path even when the displayed name cannot represent its bytes.
    #[cfg(unix)]
    #[test]
    fn discovered_inputs_protect_both_application_results() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let src = root.join("src");
        // Linux also permits names that are not UTF-8 on disk.
        let app = if cfg!(target_os = "linux") {
            src.join(OsStr::from_bytes(b"app-\xff.hgl"))
        } else {
            src.join("app.hgl")
        };
        let source = src.join("stamped.hgl");
        let result = root.join("results/app-demo-app.run.txt");
        fs::create_dir(&src).unwrap();
        fs::create_dir(root.join("results")).unwrap();
        fs::write(&source, "module demo.stamped").unwrap();
        fs::write(&result, "application demo.app").unwrap();
        symlink("../results/app-demo-app.run.txt", &app).unwrap();
        fs::hard_link(&result, root.join("results.txt")).unwrap();
        let sources = crate::ProgramSources::read(&[SourcePath::given(src)]).unwrap();
        let inputs = sources.trees.paths();
        assert!(inputs.iter().any(|input| input.path == app));
        let run = launch(&workspace, inputs, "demo.app", &None, &Stop::new());
        assert!(
            matches!(run, RanApplication::NotRun(reason) if reason.contains("would overwrite input"))
        );
        let debug = debug_launch(&workspace, inputs, "demo.app", None, &debug_libraries(root));
        assert!(matches!(debug, Err(reason) if reason.contains("would overwrite input")));
        assert_eq!(fs::read(source).unwrap(), b"module demo.stamped");
        assert_eq!(fs::read(app).unwrap(), b"application demo.app");
    }

    /// #3456: comparing identities needs no read permission on a previous result.
    #[cfg(unix)]
    #[test]
    fn a_write_only_result_is_replaceable() {
        use std::os::unix::fs::PermissionsExt as _;

        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let app = root.join("app.hgl");
        let result = root.join("results.txt");
        fs::write(&app, "application demo.app").unwrap();
        fs::write(&result, "previous result").unwrap();
        fs::set_permissions(&result, fs::Permissions::from_mode(0o200)).unwrap();
        check_output(&result, &[SourcePath::given(app)], "application results").unwrap();
    }

    /// OUT-1: the program's bytes are passed on as they are, in order, and
    /// whether its last line has an end is known.
    #[test]
    fn what_a_program_writes_is_passed_on_as_it_is() {
        // More than one read of the pipe takes.
        let long = [b"x".repeat(20_000), b"\n".to_vec()].concat();
        let cases: [(&[u8], bool); 5] = [
            (b"", false),
            (b"one\ntwo\n", false),
            (b"one\ntwo", true),
            (b"\xff\0\r", true),
            (&long, false),
        ];
        for (written, begun) in cases {
            let mut passed = Vec::new();
            let ended = AtomicBool::new(false);
            let line_begun = pass_on_output(
                written,
                &ended,
                |_| Ok(true),
                |_| Ok(0),
                |part| passed.write_all(part),
            );
            assert_eq!(passed, written);
            assert_eq!(line_begun, begun, "{written:?}");
        }
    }

    /// A process that the program started may hold its standard output open
    /// after it, and write to it. What is in the pipe as the program's end is
    /// seen is passed on, and nothing written later.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn an_ended_programs_output_is_drained_and_not_waited_for() {
        /// A pipe that gives three bytes a read, so that a few take several.
        struct Short(io::PipeReader);
        impl Read for Short {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let most = buffer.len().min(3);
                self.0.read(&mut buffer[..most])
            }
        }

        let (from, mut held) = io::pipe().unwrap();
        held.write_all(b"one\ntwo").unwrap();
        let mut passed = Vec::new();
        let ended = AtomicBool::new(true);
        let line_begun = pass_on_output(
            Short(from),
            &ended,
            |from| readable(&from.0),
            |from| queued(&from.0),
            |part| {
                // There for the next read.
                held.write_all(b"later\n")?;
                passed.write_all(part)
            },
        );
        assert_eq!(passed, b"one\ntwo");
        assert!(line_begun);
    }

    #[test]
    fn the_hosts_text_reads_back() {
        assert_eq!(unescaped(r"a\\b\nc\rd"), "a\\b\nc\rd");
        assert_eq!(unescaped(r"\q"), r"\q");
        assert_eq!(unescaped("end\\"), "end\\");
    }

    #[test]
    fn what_became_of_a_run_is_read_from_its_results() {
        assert_eq!(
            read_run("start\npublished 1970-01-01T00:00:01Z 1\nstopped\n"),
            Ok(RanApplication::Stopped {
                output: Some(vec![("1970-01-01T00:00:01Z".to_string(), "1".to_string())]),
                by_host: false,
            })
        );
        assert_eq!(
            read_run("start\nhost\nstopped none\n"),
            Ok(RanApplication::Stopped {
                output: None,
                by_host: true,
            })
        );
        assert_eq!(
            read_run("start\nfailed numeric.out_of_range: a\\nb\n"),
            Ok(RanApplication::Failed(
                "numeric.out_of_range: a\nb".to_string()
            ))
        );
        assert_eq!(
            read_run("start\npublished 1970-01-01T00:00:01Z 1\n"),
            Err(true)
        );
        assert_eq!(read_run(""), Err(false));
    }
}
