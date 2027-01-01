//! Scripted test hosts for the driver's launch, results and record paths.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::Duration;

use hgl_driver::EXIT_FAILED;
use hgl_driver::EXIT_REJECTED;
use hgl_driver::case_outcome::CaseOutcome;
use hgl_driver::cases::{Action, NativeTest, TestCase};
use hgl_driver::launch::write_record;
use hgl_driver::launch::{Host, print_cases, run_cases};
use hgl_driver::record::RecordFile;
use hgl_runner::{CaseKind, CaseSelection};

#[path = "support/executable.rs"]
mod executable;

fn runnable(name: &str) -> TestCase {
    TestCase {
        identity: format!("demo::{name}"),
        site: Default::default(),
        kind: CaseKind::Executable,
        selection: CaseSelection::Named { integration: false },
        action: Action::Run(NativeTest {
            module: "demo".into(),
            stem: "demo".into(),
            timeout: None,
            statements: vec![(40, "demo.hgl:7:5".into()), (52, "demo.hgl:9:5".into())],
        }),
    }
}

fn scripted_host(
    directory: &Path,
    script: &str,
    check: impl FnOnce(&mut Host, &Mutex<Vec<String>>),
) {
    let path = directory.join("host");
    executable::publish_executable(&path, script.as_bytes(), fs::Permissions::from_mode(0o700));
    let written = Mutex::new(Vec::new());
    let mut host = Host {
        directory,
        executable: &|_| path.clone(),
        enforces_time_limits: false,
        libraries: None,
        jobs: Some("1"),
        written: &|paths| {
            written
                .lock()
                .unwrap()
                .extend(paths.iter().map(ToString::to_string))
        },
    };
    check(&mut host, &written);
}

/// TST-17: the host receives the limit and reports the running HGL statement.
#[test]
fn a_host_timeout_names_the_running_statement() {
    let directory = tempfile::tempdir().unwrap();
    scripted_host(
        directory.path(),
        r#"#!/bin/sh
case "$2" in
    demo::limited@50000)
        printf 'start 0\nfailed 0 52 timed out\n' > "$1"
        exit 3
        ;;
    demo::plain)
        printf 'start 0\npassed 0\n' > "$1"
        ;;
    *) exit 2 ;;
esac
"#,
        |host, _| {
            host.enforces_time_limits = true;
            let mut limited = runnable("limited");
            let Action::Run(test) = &mut limited.action else {
                panic!("expected a runnable test");
            };
            test.timeout = Some(Duration::from_millis(50));
            let plain = runnable("plain");
            let outcomes = run_cases(&[&limited, &plain], Ok(host), false);
            assert_eq!(
                outcomes[0].0,
                CaseOutcome::Failed("demo.hgl:9:5: timed out".into())
            );
            assert_eq!(outcomes[1].0, CaseOutcome::Passed);
        },
    );
}

#[test]
fn a_cut_utf8_cell_keeps_complete_results() {
    let directory = tempfile::tempdir().unwrap();
    scripted_host(
        directory.path(),
        "#!/bin/sh\nprintf 'start 0\\nfailed 0 52 boom\\nstart 1\\neval 1 40\\ncell 1 0 \"\\303' > \"$2\"\nexit 1\n",
        |host, written| {
            let first = runnable("first");
            let second = runnable("second");
            let cases = [&first, &second];
            let outcomes = run_cases(&cases, Ok(host), true);
            assert_eq!(
                outcomes[0].0,
                CaseOutcome::Failed("demo.hgl:9:5: boom".into())
            );
            assert!(
                matches!(&outcomes[1].0, CaseOutcome::NotRun(reason) if reason.ends_with("while running this test"))
            );
            let record_path = directory.path().join("record.txt");
            let tests: Vec<_> = cases
                .iter()
                .map(|case| case.identity.as_str())
                .zip(outcomes.into_iter().map(|(_, record)| record))
                .collect();
            RecordFile::create(&record_path, "fixture")
                .unwrap()
                .write(&tests)
                .unwrap();
            assert_eq!(
                fs::read_to_string(record_path).unwrap(),
                "target fixture\ntest demo::first\nfailed 9\ntest demo::second\neval 7\nstopped\n"
            );
            assert_eq!(*written.lock().unwrap(), ["results/demo.0.txt"]);
        },
    );
}

/// TST-14: an early exit reports what became of the case.
#[test]
fn only_written_results_reach_the_callback() {
    let directory = tempfile::tempdir().unwrap();
    let case = runnable("first");
    scripted_host(
        directory.path(),
        "#!/bin/sh\nexit 127\n",
        |host, written| {
            let path = directory.path().join("results/demo.0.txt");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "start 0\npassed 0\n").unwrap();
            let outcomes = run_cases(&[&case], Ok(host), true);
            assert!(
                matches!(&outcomes[0].0, CaseOutcome::NotRun(reason) if reason.ends_with("before this test"))
            );
            assert_eq!(outcomes[0].1.ending(), "not run");
            assert!(!path.exists());
            assert!(written.lock().unwrap().is_empty());
        },
    );
    scripted_host(
        directory.path(),
        "#!/bin/sh\nprintf 'start 0\\n' > \"$2\"\nexit 127\n",
        |host, written| {
            let outcomes = run_cases(&[&case], Ok(host), true);
            assert!(
                matches!(&outcomes[0].0, CaseOutcome::NotRun(reason) if reason.ends_with("while running this test"))
            );
            assert_eq!(outcomes[0].1.ending(), "stopped");
            assert_eq!(*written.lock().unwrap(), ["results/demo.0.txt"]);
        },
    );
}

/// TST-14: the test that a sanitizer stopped has its report, up to 60 lines
/// from the one that names the fault. Those after it have that line.
#[test]
fn a_sanitizer_stop_gives_its_report() {
    for fault in [
        "==7==ERROR: AddressSanitizer: container-overflow",
        "demo.cpp:3:5: runtime error: signed integer overflow",
    ] {
        for frames in [2, 80] {
            let directory = tempfile::tempdir().unwrap();
            let script = format!(
                r#"#!/bin/sh
printf 'start 0\npassed 0\nstart 1\n' > "$1"
{{
    echo 'printed before'
    echo '{fault}'
    at=0
    while [ $at -lt {frames} ]; do
        echo "    #$at frame"
        at=$((at + 1))
    done
    echo '==7==ABORTING'
}} >&2
exit 1
"#
            );
            scripted_host(directory.path(), &script, |host, _| {
                let cases = ["first", "second", "third"].map(runnable);
                let outcomes = run_cases(&cases.each_ref(), Ok(host), false);
                assert_eq!(outcomes[0].0, CaseOutcome::Passed);
                let report: Vec<_> = std::iter::once(fault.to_string())
                    .chain((0..frames).map(|at| format!("    #{at} frame")))
                    .chain(["==7==ABORTING".to_string()])
                    .take(60)
                    .collect();
                let stopped = "the executable stopped (exit status: 1)";
                assert_eq!(
                    outcomes[1].0,
                    CaseOutcome::NotRun(format!(
                        "{stopped} while running this test:\n{}",
                        report.join("\n")
                    ))
                );
                assert_eq!(
                    outcomes[2].0,
                    CaseOutcome::NotRun(format!("{stopped}: {fault} before this test"))
                );
            });
        }
    }
}

fn with_missing_executable(directory: &Path, check: impl FnOnce(&Host)) {
    let host = Host {
        directory,
        executable: &|_| directory.join("missing-host"),
        enforces_time_limits: false,
        libraries: None,
        jobs: Some("1"),
        written: &|paths| panic!("a host that never launched wrote {paths:?}"),
    };
    check(&host);
}

#[test]
fn a_failed_spawn_keeps_the_requested_record() {
    let directory = tempfile::tempdir().unwrap();
    with_missing_executable(directory.path(), |host| {
        let case = runnable("first");
        let results = host.directory.join("results");
        fs::create_dir(&results).unwrap();
        let separate = host.directory.join("record.txt");
        let colliding = results.join("../results/demo.0.txt");
        for path in [&separate, &colliding] {
            let record = RecordFile::create(path, "fixture").unwrap();
            assert_eq!(
                print_cases(&[&case], Ok(host), Some(record), None),
                ExitCode::from(EXIT_FAILED)
            );
            assert_eq!(
                fs::read_to_string(path).unwrap(),
                "target fixture\ntest demo::first\nnot run\n"
            );
        }
    });
}

/// A hard link reproduces the identity check with distinct canonical paths,
/// without needing to mount the workspace twice.
#[test]
fn a_results_file_with_the_records_identity_is_kept() {
    let directory = tempfile::tempdir().unwrap();
    let results = directory.path().join("results/demo.0.txt");
    fs::create_dir(results.parent().unwrap()).unwrap();
    let record_path = directory.path().join("record.txt");
    let record = RecordFile::create(&record_path, "fixture").unwrap();
    fs::hard_link(&record_path, &results).unwrap();
    assert_ne!(
        record_path.canonicalize().unwrap(),
        results.canonicalize().unwrap()
    );
    with_missing_executable(directory.path(), |host| {
        assert_eq!(
            print_cases(&[&runnable("first")], Ok(host), Some(record), None),
            ExitCode::from(EXIT_FAILED)
        );
    });
    let expected = "target fixture\ntest demo::first\nnot run\n";
    assert_eq!(fs::read_to_string(&record_path).unwrap(), expected);
    assert_eq!(fs::read_to_string(&results).unwrap(), expected);
}

/// TST-14: the final record error still reports the failed and unrun cases.
#[test]
fn a_final_record_write_error_keeps_exit_one() {
    // Run this test in a child so its real stdout and stderr can be captured
    // separately and the file-size limit applies only to this test.
    const RECORD_PATH: &str = "HGL_DRIVER_TEST_RECORD_PATH";
    const FAIL_WRITE: &str = "HGL_DRIVER_TEST_FAIL_RECORD_WRITE";
    const START_WITH_SUCCESS: &str = "HGL_DRIVER_TEST_START_WITH_SUCCESS";
    if let Some(record_path) = std::env::var_os(RECORD_PATH) {
        let record = RecordFile::create(Path::new(&record_path), "fixture").unwrap();
        if std::env::var_os(FAIL_WRITE).is_some() {
            use nix::sys::resource::{Resource, getrlimit, setrlimit};
            use nix::sys::signal::{SigSet, Signal};

            // EFBIG reaches the record writer while the signal stays blocked.
            let mut blocked = SigSet::empty();
            blocked.add(Signal::SIGXFSZ);
            blocked.thread_block().unwrap();
            let (_, hard) = getrlimit(Resource::RLIMIT_FSIZE).unwrap();
            setrlimit(Resource::RLIMIT_FSIZE, 0, hard).unwrap();
        }
        if std::env::var_os(START_WITH_SUCCESS).is_some() {
            assert_eq!(
                write_record(Some(record), &[], ExitCode::SUCCESS),
                ExitCode::from(EXIT_REJECTED)
            );
            return;
        }

        let directory = std::env::current_dir().unwrap();
        with_missing_executable(&directory, |host| {
            let mut rejected = runnable("rejected");
            rejected.kind = CaseKind::Rejection;
            rejected.action = Action::Checked(CaseOutcome::Failed("expected rejection".into()));
            let unrun = runnable("unrun");
            assert_eq!(
                print_cases(&[&rejected, &unrun], Ok(host), Some(record), None),
                ExitCode::from(EXIT_REJECTED)
            );
        });
        return;
    }

    let directory = tempfile::tempdir().unwrap();
    let record_path = directory.path().join("record.txt");
    let run = |fail_write, start_with_success| {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "a_final_record_write_error_keeps_exit_one",
                "--nocapture",
                "--quiet",
            ])
            .env(RECORD_PATH, &record_path)
            .current_dir(directory.path());
        if fail_write {
            command.env(FAIL_WRITE, "1");
        } else {
            command.env_remove(FAIL_WRITE);
        }
        if start_with_success {
            command.env(START_WITH_SUCCESS, "1");
        } else {
            command.env_remove(START_WITH_SUCCESS);
        }
        let output = command.output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{stdout}\n{stderr}");
        (stdout, stderr)
    };
    let (regular_output, regular_errors) = run(false, false);
    let (broken_output, broken_errors) = run(true, false);
    // Libtest's elapsed-time line can differ between runs. Compare the
    // printed report up through its executable totals.
    let report = |stdout: String| {
        stdout
            .lines()
            .skip_while(|line| !line.starts_with("FAILED"))
            .take_while(|line| !line.is_empty() && *line != ".")
            .collect::<Vec<_>>()
            .join("\n")
    };
    let regular_report = report(regular_output);
    assert!(
        regular_report
            .lines()
            .any(|line| line == "FAILED   rejection   demo::rejected"),
        "{regular_report}"
    );
    assert!(
        regular_report
            .lines()
            .any(|line| line == "not run  executable  demo::unrun"),
        "{regular_report}"
    );
    assert_eq!(report(broken_output), regular_report);
    assert!(regular_errors.is_empty(), "{regular_errors}");
    let (_, success_path_errors) = run(true, true);
    let diagnostic = format!(
        "hgl: the record {} cannot be written:",
        record_path.display()
    );
    for errors in [broken_errors, success_path_errors] {
        assert!(errors.starts_with(&diagnostic), "{errors}");
        assert_eq!(errors.lines().count(), 1, "{errors}");
    }
}

/// The test of `support/executable.rs`. It is here and not in that file, which
/// each program that includes it would otherwise run again (#5832).
#[cfg(target_os = "linux")]
mod executable_fixture {
    use std::fs;
    use std::io::{self, Read};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::Command;

    use super::executable::publish_executable;

    struct ObservedTransfer<'a> {
        contents: &'a [u8],
        destination: &'a Path,
        directory: &'a Path,
    }

    impl Read for ObservedTransfer<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            assert_eq!(fs::read(self.destination).unwrap(), b"previous fixture");
            let owns_staged_file = fs::read_dir("/proc/self/fd")
                .unwrap()
                .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
                .any(|path| path.starts_with(self.directory));
            assert!(
                !owns_staged_file,
                "the test process holds a descriptor to the staged fixture"
            );
            self.contents.read(buffer)
        }
    }

    #[test]
    fn fixture_writer_keeps_the_staging_descriptor_out_of_the_test_process() {
        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path().canonicalize().unwrap();
        let destination = directory.join("fixture");
        fs::write(&destination, b"previous fixture").unwrap();
        let contents = b"#!/bin/sh\nexit 19\n";
        let bytes = ObservedTransfer {
            contents,
            destination: &destination,
            directory: &directory,
        };
        publish_executable(&destination, bytes, fs::Permissions::from_mode(0o700));
        assert_eq!(fs::read(&destination).unwrap(), contents);
        assert_eq!(
            fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            Command::new(&destination).status().unwrap().code(),
            Some(19)
        );
    }
}
