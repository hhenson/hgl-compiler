//! What the judge finds in a run, and the packs that it refuses.

use hgl_runner::{CaseSite, Place};

use super::*;

#[cfg(unix)]
mod written;

const PACK: &str = "[[folder]]\nname = \"demo\"\nroot = \"demo\"\nexpected = \"demo.txt\"\n\
    [pending]\nhgraph = \"none.toml\"\nhgl-rust = \"rust.toml\"\n";

const RECORD: &str = "expected\n\
    test demo::a\neval 7\ncell 0 1\ncell 2 3\nended\npassed\n\
    test demo::b\neval 12\ncell 0 0.5\nended\npassed\n";

const PENDING: &str = "\"a window\" = [\"demo::b\"]\n";

/// The pack of one folder with the expected record `record`, where hgl-rust
/// has the list `pending` and hgraph an empty one.
fn pack_of(record: &str, pending: &str) -> Read<Pack> {
    pack_with(record, "", pending)
}

/// The same pack, with the lists of both targets.
fn pack_with(record: &str, hgraph: &str, rust: &str) -> Read<Pack> {
    Pack::read(&Layout::read(PACK)?, |path| {
        Ok(match path.to_str() {
            Some("demo.txt") => record,
            Some("rust.toml") => rust,
            _ => hgraph,
        }
        .to_owned())
    })
}

fn pack() -> Pack {
    pack_of(RECORD, PENDING).unwrap()
}

fn row(kind: CaseKind, name: &str, outcome: Status) -> CaseResult {
    let (module, name) = name.split_once("::").unwrap();
    CaseResult {
        site: CaseSite {
            module: module.into(),
            name: name.into(),
            place: Place {
                file: "demo/a.hgl".into(),
                line: 3,
                column: 1,
            },
        },
        kind,
        outcome,
        reason: None,
        cause: None,
    }
}

fn passed(name: &str) -> CaseResult {
    row(CaseKind::Executable, name, Status::Passed)
}

fn unsupported(name: &str, form: &str) -> CaseResult {
    CaseResult {
        cause: Some(Cause::Unsupported(form.into())),
        ..row(CaseKind::Executable, name, Status::NotRun)
    }
}

fn ran(results: Vec<CaseResult>, record: &str) -> Ran {
    Ran {
        folder: "demo".into(),
        results,
        record: record.replacen("expected\n", "target hgraph\n", 1),
    }
}

/// Reads the run's record, and judges by it.
fn judge(pack: &Pack, target: &str, ran: &Ran) -> Read<Verdict> {
    super::judge(pack, target, ran, &recorded(&ran.record)?)
}

/// Reads the run's record, and gives the text of the expected one.
fn expected_of(ran: &Ran) -> Read<String> {
    let (text, names) = super::expected_of(ran, &recorded(&ran.record)?)?;
    // The names handed on are those that the text has.
    assert_eq!(names, owned_names(&expected_tests(&text)?));
    Ok(text)
}

fn faults(target: &str, ran: &Ran) -> Vec<Fault> {
    judge(&pack(), target, ran).unwrap().faults
}

#[test]
fn a_target_that_publishes_what_is_expected_has_no_fault() {
    let both = || vec![passed("demo::a"), passed("demo::b")];
    let clean = Verdict {
        passed: 2,
        ..Verdict::default()
    };
    assert_eq!(judge(&pack(), "hgraph", &ran(both(), RECORD)), Ok(clean));
    // A rejection counts, and no record has it.
    let mut results = both();
    results.push(row(CaseKind::Rejection, "demo::bad", Status::Passed));
    let verdict = judge(&pack(), "hgraph", &ran(results, RECORD)).unwrap();
    assert_eq!((verdict.passed, verdict.faults.len()), (3, 0));
}

#[test]
fn the_first_difference_of_a_case_is_named() {
    let results = || vec![passed("demo::a"), passed("demo::b")];
    let differs = |line, expected: &str, got: &str| Fault::Differs {
        case: "demo::a".into(),
        line,
        expected: expected.into(),
        got: got.into(),
    };
    for (from, to, fault) in [
        ("cell 2 3", "cell 2 4", differs(7, "cell 2 3", "cell 2 4")),
        ("cell 2 3\n", "", differs(7, "cell 2 3", "ended")),
        (
            "cell 2 3\n",
            "cell 2 3\ncell 5 9\n",
            differs(7, "ended", "cell 5 9"),
        ),
    ] {
        let record = RECORD.replace(from, to);
        assert_eq!(faults("hgraph", &ran(results(), &record)), [fault]);
    }
    assert_eq!(
        differs(7, "cell 2 3", "ended").to_string(),
        "demo::a: line 7\n    expected: cell 2 3\n    got:      ended"
    );
}

#[test]
fn a_case_that_did_not_run_is_pending_only_for_its_listed_reason() {
    let record = RECORD.replace("eval 12\ncell 0 0.5\nended\npassed", "not run");
    let of = |case| ran(vec![passed("demo::a"), case], &record);
    let not_listed = |reason: &str| {
        [Fault::NotListed {
            case: "demo::b".into(),
            reason: reason.into(),
        }]
    };
    let listed = of(unsupported("demo::b", "a window"));
    let verdict = judge(&pack(), "hgl-rust", &listed).unwrap();
    assert_eq!((verdict.passed, verdict.pending), (1, 1));
    assert!(verdict.faults.is_empty());
    // The list is that of the target.
    assert_eq!(faults("hgraph", &listed), not_listed("a window"));
    let other = of(unsupported("demo::b", "a map"));
    assert_eq!(faults("hgl-rust", &other), not_listed("a map"));
    // Nor does the list excuse a build that failed.
    let unbuilt = of(CaseResult {
        reason: Some("no compiler".into()),
        ..row(CaseKind::Executable, "demo::b", Status::NotRun)
    });
    assert_eq!(faults("hgl-rust", &unbuilt), not_listed("no compiler"));
}

/// A list names no folder, so it excuses only the case of the folder that has
/// the expected record. Another folder's case of that name has none.
#[test]
fn a_pending_case_excuses_no_other_folder() {
    let folder = &PACK[..PACK.find("[pending]").unwrap()];
    let other = folder.replace("demo", "other");
    let layout = Layout::read(&format!("{other}{PACK}")).unwrap();
    let pack = Pack::read(&layout, |path| {
        Ok(match path.to_str() {
            Some("demo.txt") => RECORD,
            Some("rust.toml") => PENDING,
            Some("other.txt") => "expected\n",
            _ => "",
        }
        .to_owned())
    })
    .unwrap();
    let of = |case, record: &str| {
        let run = Ran {
            folder: "other".into(),
            ..ran(vec![case], record)
        };
        judge(&pack, "hgl-rust", &run).unwrap()
    };
    let verdict = Verdict {
        faults: vec![Fault::NoRecord("demo::b".into())],
        ..Verdict::default()
    };
    let listed = unsupported("demo::b", "a window");
    assert_eq!(of(listed, "expected\ntest demo::b\nnot run\n"), verdict);
    // Nor is it to be taken off the list, which is right for the first folder.
    let record = "expected\ntest demo::b\npassed\n";
    assert_eq!(of(passed("demo::b"), record), verdict);
}

#[test]
fn a_listed_case_that_runs_is_a_fault() {
    let of = |outcome| {
        let case = row(CaseKind::Executable, "demo::b", outcome);
        faults("hgl-rust", &ran(vec![passed("demo::a"), case], RECORD))
    };
    assert_eq!(of(Status::Passed), [Fault::PendingPasses("demo::b".into())]);
    assert_eq!(of(Status::Failed), [Fault::Failed("demo::b".into())]);
}

#[test]
fn every_case_has_a_result_and_both_records() {
    let missing = || [Fault::Missing("demo::b".into())];
    let less = &RECORD[..RECORD.find("test demo::b").unwrap()];
    // No result, and a result that the record lacks.
    assert_eq!(
        faults("hgraph", &ran(vec![passed("demo::a")], less)),
        missing()
    );
    // A pending case is to be reported as well.
    assert_eq!(
        faults("hgl-rust", &ran(vec![passed("demo::a")], less)),
        missing()
    );
    let both = vec![passed("demo::a"), passed("demo::b")];
    assert_eq!(faults("hgraph", &ran(both, less)), missing());
    let more = format!("{RECORD}test demo::c\npassed\n");
    let three = vec![passed("demo::a"), passed("demo::b"), passed("demo::c")];
    assert_eq!(
        faults("hgraph", &ran(three, &more)),
        [Fault::NoRecord("demo::c".into())]
    );
}

#[test]
fn a_rejection_that_fails_is_named_by_its_place() {
    let bad = row(CaseKind::Rejection, "demo::bad", Status::Failed);
    let results = vec![passed("demo::a"), passed("demo::b"), bad];
    assert_eq!(
        faults("hgraph", &ran(results, RECORD)),
        [Fault::Failed("demo/a.hgl:3 bad".into())]
    );
}

#[test]
fn what_cannot_be_judged_is_an_error() {
    let results = || vec![passed("demo::a"), passed("demo::b")];
    assert!(judge(&pack(), "elsewhere", &ran(results(), RECORD)).is_err());
    assert!(judge(&pack(), "hgraph", &ran(results(), "")).is_err());
    let other = Ran {
        folder: "other".into(),
        ..ran(results(), RECORD)
    };
    assert!(judge(&pack(), "hgraph", &other).is_err());
}

#[test]
fn a_pack_that_contradicts_itself_is_refused() {
    for (record, pending, said) in [
        (
            RECORD.replacen("expected", "target hgraph", 1),
            PENDING.to_owned(),
            "first line",
        ),
        (RECORD.replace("passed", "not run"), String::new(), "line"),
        (
            "expected\ntest demo::a\nfailed 7\n".into(),
            String::new(),
            "does not end with `passed`",
        ),
        (
            RECORD.into(),
            PENDING.replace("demo::b", "demo::gone"),
            "demo::gone has no expected record",
        ),
        (
            RECORD.into(),
            format!("{PENDING}other = [\"demo::b\"]\n"),
            "listed twice",
        ),
        // A case that fails is not pending, so there is no table for one.
        (
            RECORD.into(),
            format!("[differences]\n{PENDING}"),
            "is a table",
        ),
    ] {
        let error = pack_of(&record, &pending).unwrap_err();
        assert!(error.contains(said), "{said}: {error}");
    }

    let folder = &PACK[..PACK.find("[pending]").unwrap()];
    let second = folder.replace("\"demo\"\nroot", "\"more\"\nroot");
    let rest = &PACK[folder.len()..];
    for text in [
        rest.to_owned(),
        folder.to_owned(),
        format!("{folder}{folder}{rest}"),
        PACK.replace("demo.txt", "out/../demo.txt"),
        PACK.replace("rust.toml", "/rust.toml"),
        PACK.replace("root =", "roots ="),
        // The sources are in the workspace that `--root` names.
        PACK.replace("root = \"demo\"", "root = \"/other/demo\""),
        PACK.replace("root = \"demo\"", "root = \"../demo\""),
        PACK.replace("root = \"demo\"", "root = \"\""),
        PACK.replace("demo.txt", ""),
        PACK.replace("demo.txt", "."),
    ] {
        assert!(Layout::read(&text).is_err(), "{text}");
    }
    // The whole workspace can be the sources.
    assert!(Layout::read(&PACK.replace("root = \"demo\"", "root = \".\"")).is_ok());
    // Two records of one case.
    let second = second.replace("demo.txt", "more.txt");
    let layout = Layout::read(&format!("{folder}{second}{rest}")).unwrap();
    let error = Pack::read(&layout, |path| {
        let record = path.extension().is_some_and(|end| end == "txt");
        Ok(if record { RECORD } else { "" }.to_owned())
    })
    .unwrap_err();
    assert!(error.contains("another folder"), "{error}");
    assert_eq!(layout.selected(None).unwrap().len(), 2);
    assert_eq!(layout.selected(Some("more")).unwrap()[0].name, "more");
    assert!(layout.selected(Some("gone")).is_err());
}

#[test]
fn an_expected_record_is_taken_only_from_a_run_that_passed() {
    let both = || vec![passed("demo::a"), passed("demo::b")];
    assert_eq!(expected_of(&ran(both(), RECORD)).as_deref(), Ok(RECORD));
    // Another target's record is no reference, whatever the command was given.
    let other = Ran {
        record: RECORD.replacen("expected", "target hgl-rust", 1),
        ..ran(both(), RECORD)
    };
    assert!(expected_of(&other).unwrap_err().contains("hgl-rust"));
    let failed = row(CaseKind::Executable, "demo::b", Status::Failed);
    for run in [
        ran(vec![passed("demo::a"), failed], RECORD),
        ran(vec![passed("demo::c")], RECORD),
        // A test of the record that the results lack, and one there twice.
        ran(vec![passed("demo::a")], RECORD),
        ran([both(), both()].into_iter().flatten().collect(), RECORD),
        ran(Vec::new(), ""),
    ] {
        assert!(expected_of(&run).is_err());
    }
}

/// The results and the record are of one run, so each test is in both, with
/// one outcome.
#[test]
fn results_and_record_have_to_agree() {
    let disagree = |name: &str| [Fault::Disagree(name.into())];
    let both = || vec![passed("demo::a"), passed("demo::b")];
    // A test that the results lack.
    let more = format!("{RECORD}test demo::c\npassed\n");
    assert_eq!(faults("hgraph", &ran(both(), &more)), disagree("demo::c"));
    // A result that is there twice, and one that the record does not bear out.
    let twice = vec![passed("demo::a"), passed("demo::a"), passed("demo::b")];
    assert_eq!(faults("hgraph", &ran(twice, RECORD)), disagree("demo::a"));
    let stopped = RECORD.replace("0.5\nended\npassed", "0.5\nstopped");
    assert_eq!(
        faults("hgraph", &ran(both(), &stopped)),
        disagree("demo::b")
    );
    // A pending case is `not run` in the record: it neither ran nor is absent.
    let pending = || vec![passed("demo::a"), unsupported("demo::b", "a window")];
    assert_eq!(
        faults("hgl-rust", &ran(pending(), RECORD)),
        disagree("demo::b")
    );
    let less = &RECORD[..RECORD.find("test demo::b").unwrap()];
    assert_eq!(
        faults("hgl-rust", &ran(pending(), less)),
        [Fault::Missing("demo::b".into())]
    );
}

/// `hgl test` records executable cases alone, so sources of rejection cases
/// give a record of no tests.
#[test]
fn a_folder_of_rejections_has_a_record_of_no_tests() {
    let rejected = vec![row(CaseKind::Rejection, "demo::bad", Status::Passed)];
    let run = ran(rejected, "expected\n");
    assert_eq!(expected_of(&run).as_deref(), Ok("expected\n"));
    let pack = pack_of("expected\n", "").unwrap();
    let verdict = judge(&pack, "hgraph", &run).unwrap();
    assert_eq!((verdict.passed, verdict.faults.len()), (1, 0));
    // With an executable case it is a fault.
    let run = ran(vec![passed("demo::a")], "expected\n");
    let verdict = judge(&pack, "hgraph", &run).unwrap();
    assert_eq!(verdict.faults, [Fault::NoRecord("demo::a".into())]);
    assert!(expected_of(&run).is_err());
}

/// Today's hgraph list has tables of cases that run and fail. The list is
/// refused with them, and the judge finds each such case failed. What is
/// beside the tables is a pending list.
#[test]
fn todays_hgraph_list_excuses_no_case_that_fails() {
    let list = CoreTarget::Hgraph.unsupported_cases();
    let text = std::fs::read_to_string(list).unwrap();
    let mut list: toml::Table = toml::from_str(&text).unwrap();
    let mut names = |table: &str| -> Option<Vec<String>> {
        let table = list.remove(table)?;
        let table: BTreeMap<String, Vec<String>> = table.try_into().unwrap();
        Some(table.into_values().flatten().collect())
    };
    let (rejections, differences) = (names("rejections"), names("differences"));
    let refused = pending_cases(&text).is_err_and(|error| error.contains("is a table"));
    assert_eq!(refused, rejections.is_some() || differences.is_some());

    let flat = toml::to_string(&list).unwrap();
    let pending = pending_cases(&flat).unwrap();
    let mut expected = "expected\n".to_owned();
    let mut record = expected.clone();
    let mut results = Vec::new();
    let mut failed = Vec::new();
    // Each is listed as `MODULE::FILE::NAME`, and no record has one.
    for name in rejections.unwrap_or_default() {
        let (module, case) = name.split_once("::").unwrap();
        let (file, case) = case.split_once("::").unwrap();
        let name = format!("{module}::{case}");
        let mut result = row(CaseKind::Rejection, &name, Status::Failed);
        result.site.place.file = file.into();
        result.cause = Some(Cause::Missing);
        results.push(result);
        failed.push(Fault::Failed(format!("{file}:3 {case}")));
    }
    for name in differences.unwrap_or_default() {
        expected += &format!("test {name}\npassed\n");
        record += &format!("test {name}\nfailed 1\n");
        results.push(CaseResult {
            cause: Some(Cause::Difference),
            ..row(CaseKind::Executable, &name, Status::Failed)
        });
        failed.push(Fault::Failed(name));
    }
    for (name, form) in &pending {
        expected += &format!("test {name}\npassed\n");
        record += &format!("test {name}\nnot run\n");
        results.push(unsupported(name, form));
    }
    let pack = pack_with(&expected, &flat, "").unwrap();
    let verdict = judge(&pack, "hgraph", &ran(results, &record)).unwrap();
    assert_eq!((verdict.passed, verdict.pending), (0, pending.len()));
    assert_eq!(verdict.faults, failed);
}

/// Today's hgraph record of the baseline is an expected one once its first
/// line is changed, and the engine's list is a pending list of it.
#[test]
fn todays_baseline_record_and_rust_list_are_a_pack() {
    let record = hgl_test_paths::fixture!("runtime/rust/tests/baseline/hgraph.txt");
    let list = CoreTarget::HglRust.unsupported_cases();
    let list = std::fs::read_to_string(list).unwrap();
    let expected = record.replacen("target hgraph\n", "expected\n", 1);
    let pack = pack_of(&expected, &list).unwrap();
    let pending = &pack.pending["hgl-rust"];
    let names = record.lines().filter_map(|line| line.strip_prefix("test "));
    let run = |target: &str| {
        let results = names
            .clone()
            .map(|name| match pack.pending[target].get(name) {
                Some(form) => unsupported(name, form),
                None => passed(name),
            });
        // A pending case is `not run` in the run's own record.
        let mut own = "target any\n".to_owned();
        for test in record.split("\ntest ").skip(1) {
            let name = test.lines().next().unwrap();
            if pack.pending[target].contains_key(name) {
                own += &format!("test {name}\nnot run\n");
            } else {
                own += &format!("test {}\n", test.trim_end_matches('\n'));
            }
        }
        judge(&pack, target, &ran(results.collect(), &own)).unwrap()
    };
    let count = names.clone().count();
    assert!(count > 100, "{count}");
    for (target, pending) in [("hgraph", 0), ("hgl-rust", pending.len())] {
        let verdict = run(target);
        assert!(verdict.faults.is_empty(), "{:?}", verdict.faults);
        assert_eq!(
            (verdict.passed, verdict.pending),
            (count - pending, pending)
        );
    }
}

/// Two names of one file are found before either is written.
#[test]
fn the_files_of_a_pack_are_distinct() {
    let directory = tempfile::tempdir().unwrap();
    let at = |name: &str| directory.path().join(name);
    std::fs::write(at("a.txt"), "").unwrap();
    // The last two are not there yet.
    let files = [at("a.txt"), at("b.txt"), at("new/a.txt")];
    assert_eq!(publish::distinct(&files), Ok(()));
    for other in ["a.txt", "A.txt", "./a.txt"] {
        assert!(publish::distinct(&[at("a.txt"), at(other)]).is_err());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(at("a.txt"), at("link.txt")).unwrap();
        std::os::unix::fs::symlink(directory.path(), at("linked")).unwrap();
        // A link whose target is not there yet, by a path from the link.
        std::os::unix::fs::symlink("gone/real.txt", at("dangling.txt")).unwrap();
        for (one, other) in [
            ("a.txt", "link.txt"),
            ("b.txt", "linked/b.txt"),
            ("gone/real.txt", "dangling.txt"),
        ] {
            assert!(publish::distinct(&[at(one), at(other)]).is_err());
        }
    }
    // Two hard links have names of their own, and what is written to one is in
    // the other.
    std::fs::hard_link(at("a.txt"), at("hard.txt")).unwrap();
    let error = publish::distinct(&[at("a.txt"), at("hard.txt")]).unwrap_err();
    assert!(error.contains("are one file"), "{error}");
}

/// The system opens no path through a directory that is not there, so a link
/// by one names no file, and not the one that is left without it.
#[cfg(unix)]
#[test]
fn a_link_through_a_missing_directory_names_no_file() {
    let directory = tempfile::tempdir().unwrap();
    let at = |name: &str| directory.path().join(name);
    std::fs::write(at("notes.txt"), "notes").unwrap();
    std::os::unix::fs::symlink("missing/../notes.txt", at("demo.txt")).unwrap();
    assert!(publish::resolved(&at("demo.txt")).is_err());
    // With the directory it is a link as any other.
    std::fs::create_dir(at("missing")).unwrap();
    let found = publish::resolved(&at("demo.txt")).unwrap();
    assert_eq!(found, publish::resolved(&at("notes.txt")).unwrap());
}

/// The lock is not taken through a link, which could make its file anywhere.
#[cfg(unix)]
#[test]
fn a_lock_that_is_a_link_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let at = |name: &str| directory.path().join(name);
    std::os::unix::fs::symlink("made", at("lock")).unwrap();
    assert!(publish::Lock::of(&at("lock")).is_err());
    assert!(!at("made").exists());
    std::fs::write(at("made"), "").unwrap();
    assert!(publish::Lock::of(&at("lock")).is_err());
}

/// The lock is opened at its own place. What a link there names is not that
/// place, so one that is made after the checks is refused too.
#[cfg(unix)]
#[test]
fn the_place_of_the_lock_is_not_what_a_link_there_names() {
    let directory = tempfile::tempdir().unwrap();
    let at = |name: &str| directory.path().join(name);
    std::fs::create_dir(at("real")).unwrap();
    std::os::unix::fs::symlink("real", at("linked")).unwrap();
    std::os::unix::fs::symlink("../made", at("real/lock")).unwrap();
    let place = publish::itself(&at("linked/lock")).unwrap();
    // The directory is the one that its link names.
    let real = publish::resolved(&at("real")).unwrap();
    assert_eq!(place, real.join("lock"));
    assert!(publish::Lock::of(&place).is_err());
    assert!(!at("made").exists());
}

/// A named pipe that takes the place of a file after the checks is refused as
/// it is opened, and no writer is waited for. One that waits fails by the limit.
#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_as_it_is_opened() {
    let directory = tempfile::tempdir().unwrap();
    let pipe = directory.path().join("pipe");
    nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let root = directory.path().to_path_buf();
    std::thread::spawn(move || {
        let opened = publish::open_regular(&pipe).unwrap_err().to_string();
        sender.send(opened).unwrap();
        sender.send(published(&root, &["pipe"], "text", &[]).unwrap())
    });
    for _ in 0..2 {
        let said = receiver
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap();
        assert!(said.contains("is no regular file"), "{said}");
    }
}

/// Takes the lock on the file `path`, which its writer has given back. A test
/// beside this one that starts a process has a copy of every open file in the
/// child until that runs its program, and the lock is held for so long.
fn take_released(path: &Path) {
    let file = std::fs::File::open(path).unwrap();
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < limit => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            taken => return taken.unwrap(),
        }
    }
}

/// Publishes `text` to `names` in `directory`, with its file `lock`. Replacing
/// one of `failing` fails; so does putting one back.
fn published(directory: &Path, names: &[&str], text: &str, failing: &[&str]) -> Option<String> {
    let lock = directory.join("lock");
    let files: Vec<_> = names
        .iter()
        .map(|name| {
            let place = publish::resolved(&directory.join(name)).unwrap();
            (place, text.to_owned())
        })
        .collect();
    // The second time that a file is put, it is put back.
    let mut put = BTreeSet::new();
    let held = publish::Lock::of(&lock).unwrap();
    let done = publish::publish(&held, &files, |file, path| {
        // No other writer gets in while files are replaced or put back.
        let other = std::fs::File::open(&lock).unwrap();
        let held = other.try_lock();
        assert!(
            matches!(held, Err(std::fs::TryLockError::WouldBlock)),
            "{held:?}"
        );
        let name = path.file_name().unwrap().to_str().unwrap();
        let back = !put.insert(name.to_owned());
        let name = if back {
            format!("back {name}")
        } else {
            name.into()
        };
        if failing.contains(&name.as_str()) {
            let error = std::io::Error::other("no space");
            return Err(tempfile::PersistError { error, file });
        }
        publish::rename(file, path)
    });
    // The next writer does.
    drop(held);
    take_released(&lock);
    done.err().map(|error| error.to_string())
}

/// The names in `directory`.
fn listed(directory: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(directory).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A file that cannot be replaced leaves the earlier ones as they were, and no
/// staged file is left behind.
#[test]
fn a_failed_replacement_puts_the_earlier_files_back() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let read = |name: &str| fs::read_to_string(directory.join(name)).unwrap();
    fs::write(directory.join("old.txt"), "old").unwrap();
    let names = ["old.txt", "new.txt", "last.txt"];
    let said = published(directory, &names, "text", &["last.txt"]).unwrap();
    assert!(
        said.contains("no space") && !said.contains("new text"),
        "{said}"
    );
    assert_eq!(read("old.txt"), "old");
    assert_eq!(listed(directory), ["lock", "old.txt"]);

    assert_eq!(published(directory, &names, "text", &[]), None);
    assert!(names.iter().all(|name| read(name) == "text"));
    assert_eq!(
        listed(directory),
        ["last.txt", "lock", "new.txt", "old.txt"]
    );

    // One that cannot be staged: a directory has its name.
    fs::create_dir(directory.join("taken")).unwrap();
    assert!(published(directory, &["old.txt", "taken"], "other", &[]).is_some());
    assert_eq!(read("old.txt"), "text");
}

/// Where an old file cannot be put back either, its copy is kept and named.
#[test]
fn an_old_file_that_cannot_be_put_back_is_kept() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    fs::write(directory.join("old.txt"), "old").unwrap();
    let failing = ["last.txt", "back old.txt"];
    let said = published(directory, &["old.txt", "last.txt"], "text", &failing).unwrap();
    assert_eq!(
        fs::read_to_string(directory.join("old.txt")).unwrap(),
        "text"
    );
    let others: Vec<_> = listed(directory)
        .into_iter()
        .filter(|name| !["lock", "old.txt"].contains(&name.as_str()))
        .collect();
    let [kept] = others.as_slice() else {
        panic!("{others:?}");
    };
    assert_eq!(fs::read_to_string(directory.join(kept)).unwrap(), "old");
    assert!(said.contains(kept.as_str()), "{said}");
}

/// A file keeps its rights when it is replaced and when it is put back, and a
/// link stays one, also where its target is not there yet.
#[cfg(unix)]
#[test]
fn replacing_a_file_keeps_its_rights_and_the_link_to_it() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let at = |name: &str| directory.join(name);
    fs::write(at("old.txt"), "old").unwrap();
    // Neither a temporary file's rights nor those of a usual new file.
    fs::set_permissions(at("old.txt"), fs::Permissions::from_mode(0o640)).unwrap();
    let names = ["old.txt", "last.txt"];
    let kept = |text: &str| {
        assert_eq!(fs::read_to_string(at("old.txt")).unwrap(), text);
        let mode = fs::metadata(at("old.txt")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640, "{text}");
    };
    // Replaced and put back, then replaced.
    let said = published(directory, &names, "text", &["last.txt"]).unwrap();
    assert!(said.contains("last.txt: no space"), "{said}");
    assert!(!said.contains("new text"), "{said}");
    kept("old");
    assert_eq!(published(directory, &names, "text", &[]), None);
    kept("text");

    std::os::unix::fs::symlink("gone/real.txt", at("link.txt")).unwrap();
    assert_eq!(published(directory, &["link.txt"], "text", &[]), None);
    assert!(at("link.txt").is_symlink());
    assert_eq!(fs::read_to_string(at("gone/real.txt")).unwrap(), "text");
}
