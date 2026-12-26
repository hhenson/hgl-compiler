//! Scripted test hosts for the driver's launch, results and record paths.

use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

use super::*;
use crate::EXIT_FAILED;

#[path = "../../tests/support/executable.rs"]
mod executable;

fn runnable(name: &str) -> TestCase {
    TestCase {
        identity: format!("demo::{name}"),
        file: "demo.hgl".into(),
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

fn scripted_host(directory: &Path, script: &str, check: impl FnOnce(&Host, &Mutex<Vec<String>>)) {
    let path = directory.join("host");
    executable::publish_executable(&path, script.as_bytes(), fs::Permissions::from_mode(0o700));
    let written = Mutex::new(Vec::new());
    let host = Host {
        directory,
        executable: &|_| path.clone(),
        libraries: None,
        jobs: Some("1"),
        written: &|paths| {
            written
                .lock()
                .unwrap()
                .extend(paths.iter().map(ToString::to_string))
        },
    };
    check(&host, &written);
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

fn with_missing_executable(check: impl FnOnce(&Host)) {
    let directory = tempfile::tempdir().unwrap();
    let host = Host {
        directory: directory.path(),
        executable: &|_| directory.path().join("missing-host"),
        libraries: None,
        jobs: Some("1"),
        written: &|paths| panic!("a host that never launched wrote {paths:?}"),
    };
    check(&host);
}

#[test]
fn a_failed_spawn_keeps_the_requested_record() {
    with_missing_executable(|host| {
        let case = runnable("first");
        let results = host.directory.join("results");
        fs::create_dir(&results).unwrap();
        let separate = host.directory.join("record.txt");
        let colliding = results.join("../results/demo.0.txt");
        for path in [&separate, &colliding] {
            let record = RecordFile::create(path, "fixture").unwrap();
            assert_eq!(
                print_cases(&[&case], Ok(host), Some(record)),
                ExitCode::from(EXIT_FAILED)
            );
            assert_eq!(
                fs::read_to_string(path).unwrap(),
                "target fixture\ntest demo::first\nnot run\n"
            );
        }
    });
}

/// TST-14: the final record error still reports the failed and unrun cases.
#[cfg(target_os = "linux")]
#[test]
fn a_final_record_write_error_keeps_exit_one() {
    with_missing_executable(|host| {
        let mut rejected = runnable("rejected");
        rejected.kind = CaseKind::Rejection;
        rejected.action = Action::Checked(CaseOutcome::Failed("expected rejection".into()));
        let unrun = runnable("unrun");
        let path = host.directory.join("record.txt");
        for path in [path.as_path(), Path::new("/dev/full")] {
            let record = RecordFile::create(path, "fixture").unwrap();
            assert_eq!(
                print_cases(&[&rejected, &unrun], Ok(host), Some(record)),
                ExitCode::from(EXIT_REJECTED)
            );
        }
        let record = RecordFile::create(Path::new("/dev/full"), "fixture").unwrap();
        assert_eq!(
            write_record(Some(record), &[], ExitCode::SUCCESS),
            ExitCode::from(EXIT_REJECTED)
        );
    });
}
