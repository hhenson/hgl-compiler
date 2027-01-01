//! Run the SDK fixtures that a change adds or edits (#4478), each through
//! its suite of the SDK harness, and the case of each checked document of
//! which it changes a file (#5379). A Ready run has a short time limit. The
//! landing gate's lists hold most suites, and `--landing` runs the changed
//! fixtures and documents of the others there. The tests that a change adds or
//! edits in a document run before the other documents (#5295), and only once.

use std::collections::{BTreeSet, VecDeque};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;

use super::documents::{Documents, Tests};
use super::{Harness, Pack, Program, Report, changed, checked, children, documents, sdk_harness};
use crate::{
    Result,
    list_checks::covers,
    packed::{self, timing},
};

// `macro_use` lets this file call the macro that the module defines.
#[macro_use]
#[path = "../../../hgl_cli/tests/hgraph/document_cases.rs"]
mod document_cases;

/// How long the fixtures may take, in a Ready run and in the landing gate.
/// HGL_CHANGED_FIXTURE_SECONDS replaces either, and can have a fraction.
const LIMITS: [Duration; 2] = [Duration::from_secs(600), Duration::from_secs(4200)];
const HARNESS: &str = "crates/hgl_cli/tests/hgraph";
const FIXTURES: &str = "crates/hgl_cli/tests/hgraph/fixtures";

/// The variable by which a suite of `hgraph/fixtures.rs` runs one file.
const FILE: &str = "HGL_FIXTURE_FILE";
/// A path list for several files in the same suite.
const FILES: &str = "HGL_FIXTURE_FILES";
/// Where a batch reports fixtures that need separate harnesses.
const ISOLATED: &str = "HGL_FIXTURE_ISOLATED";
/// The variables by which a test of `hgraph/documents.rs` runs some tests of
/// its document: a path list of sources, and identities with commas between them.
const DOCUMENT_FILES: &str = "HGL_DOCUMENT_FILES";
const DOCUMENT_TESTS: &str = "HGL_DOCUMENT_TESTS";
/// The identities that such a run had, for the run of the document's other tests.
const DOCUMENT_RAN: &str = "HGL_DOCUMENT_RAN";

/// The fixture beside the suites' folders, and its own test, which expects
/// some of its cases to fail.
const ALONE: (&str, &str) = (
    "demo.nullable_delta_expectations.hgl",
    "nullable_delta_expectations::nullable_delta_expectations_run_on_the_sdk",
);

/// A checked document's case in the harness.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Document {
    test: &'static str,
    path: &'static str,
    /// The files that it reads, or folders with `/**`.
    pub(crate) reads: &'static [&'static str],
}

macro_rules! documents {
    ($($test:ident: $path:literal reads [$($file:literal),+];)*) => {
        /// Each document's case, from the list that the harness makes its tests of.
        pub(crate) const DOCUMENTS: &[Document] = &[$(Document {
            test: concat!("documents::", stringify!($test)),
            path: $path,
            reads: &[$($file),+],
        }),*];
    };
}

sdk_documents!(documents);

/// The row of the document at `path` in the workspace.
fn document(path: &Path) -> Option<&'static Document> {
    DOCUMENTS
        .iter()
        .find(|document| Path::new(document.path) == path)
}

impl Document {
    fn reads(&self, path: &str) -> bool {
        self.reads.iter().any(|file| covers(file, path))
    }
}

/// Whether the case of a checked document reads the file `path`.
pub(super) fn is_read_by_a_document(path: &str) -> bool {
    DOCUMENTS.iter().any(|document| document.reads(path))
}

/// What a run has to start.
#[derive(Debug, Default, PartialEq, Eq)]
struct Selected {
    /// By their paths in [`FIXTURES`].
    fixtures: BTreeSet<PathBuf>,
    /// The tests that the change adds or edits in a document (#5295).
    tests: Documents,
    /// The documents of which the change touches a file.
    documents: BTreeSet<&'static Document>,
}

/// The documents whose cases read a changed file, also one that is gone.
fn changed_documents(diff: &[u8]) -> BTreeSet<&'static Document> {
    let changed: Vec<_> = diff
        .split(|&byte| byte == 0)
        .filter_map(|path| std::str::from_utf8(path).ok())
        .collect();
    DOCUMENTS
        .iter()
        .filter(|document| changed.iter().any(|path| document.reads(path)))
        .collect()
}

/// How much of a document one run of its test takes.
#[derive(Debug, PartialEq, Eq)]
enum Part<'a> {
    /// All that it shows. A fixture's run is of this kind too.
    Whole,
    /// The changed tests by name.
    Changed(&'a Tests),
    /// The tests beside those, which ran before.
    Others(&'a Tests),
}

/// The harness's test for one fixture or document.
#[derive(Debug, PartialEq, Eq)]
struct Case<'a> {
    test: String,
    /// The fixture's path in its suite's folder. None where the test has
    /// that one fixture only, or is a document's.
    file: Option<PathBuf>,
    part: Part<'a>,
}

/// The changed fixtures that the tree still has, by their paths in [`FIXTURES`].
fn changed_fixtures(tree: &Path, diff: &[u8]) -> BTreeSet<PathBuf> {
    diff.split(|&byte| byte == 0)
        .map(|entry| Path::new(OsStr::from_bytes(entry)))
        .filter(|path| path.extension() == Some(OsStr::new("hgl")) && tree.join(path).is_file())
        .filter_map(|path| path.strip_prefix(FIXTURES).ok())
        .map(Path::to_owned)
        .collect()
}

/// The nearest folder above `fixture` that is a suite runs it. A suite's
/// test is named by its folder, with `_` for `/`.
fn suite_case(fixture: &Path, tests: &BTreeSet<String>) -> Option<Case<'static>> {
    if fixture == Path::new(ALONE.0) {
        return tests.contains(ALONE.1).then(|| Case {
            test: ALONE.1.to_owned(),
            file: None,
            part: Part::Whole,
        });
    }
    fixture.ancestors().skip(1).find_map(|folder| {
        let test = format!("fixtures::{}", folder.to_str()?.replace('/', "_"));
        let file = fixture.strip_prefix(folder).ok()?.to_owned();
        tests.contains(&test).then_some(Case {
            test,
            file: Some(file),
            part: Part::Whole,
        })
    })
}

/// TST-14, TST-17: whether the fixture has cases, and whether its suite
/// can batch it. Declaration rejections are selected by path alone.
fn fixture_cases(file: &Path, case: Option<&Case>) -> Result<(bool, bool)> {
    if case.is_some_and(|case| case.file.is_none()) {
        return Ok((true, false));
    }
    let parsed = parse_program_as_written(
        &[SourcePath::given(file.to_owned())],
        Default::default(),
        true,
    )
    .map_err(|_| format!("cannot read {}", file.display()))?;
    let shown = file.display().to_string();
    let inventory = hgl_runner::inventory(
        &parsed.sources,
        &parsed.files,
        &parsed.diagnostics,
        case.is_none_or(|case| case.test == "fixtures::integration"),
    );
    let mut has_cases = false;
    let mut batchable = case.is_some();
    for (kind, place) in inventory {
        if place.file == shown {
            has_cases = true;
            if kind == hgl_runner::CaseKind::Rejection {
                // TST-15: declaration identities start with the source name
                // and line. Named rejections use the module and test name.
                batchable &= hgl_runner::rejection_identities(
                    &parsed.sources,
                    &parsed.files,
                    &parsed.diagnostics,
                )
                .iter()
                .all(|name| !name.starts_with(&format!("{shown}:")));
                break;
            }
        }
    }
    Ok((has_cases, batchable))
}

/// The SDK tests in the harness, or None where it did not list them in time.
/// A filter that names no test would pass.
fn listed(
    tree: &Path,
    program: &Program,
    expired: impl Fn() -> bool,
) -> Result<Option<BTreeSet<String>>> {
    let output = changed::discovery_output(
        Command::new(tree.join(&program.path))
            .current_dir(tree.join(&program.crate_dir))
            .env("HGL_TEST_ROOT", tree)
            .args(["--list", "--ignored", "--format=terse"]),
        expired,
    )?;
    let Some(output) = output else {
        return Ok(None);
    };
    Ok(Some(
        std::str::from_utf8(&output)?
            .lines()
            .filter_map(|line| line.strip_suffix(": test"))
            .map(str::to_owned)
            .collect(),
    ))
}

/// The tests that the landing gate runs from its lists.
fn gate_tests(tree: &Path) -> Result<BTreeSet<String>> {
    let mut tests = BTreeSet::new();
    for list in ["gate.txt", "integration.txt"] {
        let names = fs::read_to_string(tree.join(HARNESS).join(list))?;
        tests.extend(names.lines().map(str::to_owned));
    }
    Ok(tests)
}

/// What this run has to start, from the pack's comparison.
/// Without one a Ready run says so and passes. The landing gate fails, for no
/// later step would run what it leaves out.
fn selected(tree: &Path, landing: bool) -> Result<Selected> {
    let Some(diff) = changed::fixture_paths(tree)? else {
        if landing {
            return Err("no base given: the changed SDK fixtures are not known".into());
        }
        println!("no base given: the change's own SDK fixtures were not run");
        return Ok(Selected::default());
    };
    let mut selected = Selected {
        fixtures: changed_fixtures(tree, &diff.present),
        tests: documents::read(tree)?,
        documents: changed_documents(&diff.all),
    };
    if landing {
        let gate = gate_tests(tree)?;
        let fixtures = &mut selected.fixtures;
        fixtures.retain(|fixture| suite_case(fixture, &gate).is_none());
        let whole = &mut selected.documents;
        whole.retain(|document| !gate.contains(document.test));
        let in_gate = |path: &Path| document(path).is_some_and(|row| gate.contains(row.test));
        selected.tests.retain(|path, _| !in_gate(path));
    }
    if selected == Selected::default() {
        println!("No changed SDK fixtures to run");
    }
    Ok(selected)
}

/// Unpack the SDK and start again with it, only where [`selected`] names a
/// file. Whether that file has a case is found out later.
pub(super) fn start(root: &Path, sdk: &Path, landing: bool, pull_request: bool) -> Result<u8> {
    if selected(&root.join("tree"), landing)? == Selected::default() {
        return Ok(0);
    }
    let sdk = std::path::absolute(sdk)?;
    checked(Command::new("tar").current_dir(root).arg("-xf").arg(sdk))?;
    Err(Command::new(root.join("with-sdk"))
        .arg(env::current_exe()?)
        .arg("packed")
        .args(pull_request.then_some("--pull-request"))
        .arg("sdk-fixtures")
        .args(landing.then_some("--landing"))
        .exec()
        .into())
}

/// Run the fixtures and documents of the pack's comparison with the packed SDK.
pub(super) fn run(tree: &Path, pack: &Pack, landing: bool) -> Result<u8> {
    let selected = selected(tree, landing)?;
    if selected == Selected::default() {
        return Ok(0);
    }
    // Without an SDK the harness's tests pass and check nothing.
    if env::var_os("HGL_HGRAPH_SDK").is_none_or(|sdk| sdk.is_empty()) {
        return Err("HGL_HGRAPH_SDK is not set: start this command through with-sdk".into());
    }
    let limit = match env::var("HGL_CHANGED_FIXTURE_SECONDS") {
        Ok(value) => Duration::try_from_secs_f64(value.parse()?)?,
        Err(env::VarError::NotPresent) => LIMITS[usize::from(landing)],
        Err(error) => return Err(error.into()),
    };
    children::watch()?;
    let program = sdk_harness(pack)?;
    run_fixtures(tree, program, &selected, limit, landing, &mut io::stdout())
}

fn run_fixtures(
    tree: &Path,
    program: &Program,
    selected: &Selected,
    limit: Duration,
    landing: bool,
    out: &mut impl Write,
) -> Result<u8> {
    let clock = Instant::now();
    let deadline = clock + limit;
    let expired = || Instant::now() >= deadline;
    let start = timing::now();
    let timings = tempfile::tempdir()?;
    let store = packed::shares_objects()
        .then(tempfile::tempdir)
        .transpose()?;
    let launcher = env::current_exe()?;
    let tests = listed(tree, program, expired)?;
    let report = Report::default();
    let outcome = run_in_time(
        tree,
        selected,
        tests.as_ref(),
        Instant::now,
        deadline,
        |cases, out| {
            let case = &cases[0];
            let selection = tempfile::tempdir()?;
            let isolated = selection.path().join("isolated.json");
            let harness = Harness::start(tree, program, Some(&case.test), |command| {
                command
                    .env_remove(FILE)
                    .env_remove(FILES)
                    .env_remove(ISOLATED)
                    .env_remove(DOCUMENT_FILES)
                    .env_remove(DOCUMENT_TESTS)
                    .env_remove(DOCUMENT_RAN)
                    .env_remove("HGL_PACKED_CXX")
                    .env_remove("HGL_PACKED_OBJECTS")
                    .env("HGL_PACKED_SDK_TIMING", timings.path())
                    .args(["--ignored", "--exact", "--color=never", "--"])
                    .arg(&case.test);
                if cases.len() > 1 {
                    // Planning already checked that these paths can be joined.
                    let files = env::join_paths(cases.iter().filter_map(|case| case.file.as_ref()))
                        .expect("the batch has a representable path list");
                    command.env(FILES, files).env(ISOLATED, &isolated);
                } else if let Some(file) = &case.file {
                    command.env(FILE, file);
                }
                let names = |tests: &Tests| {
                    let names: Vec<_> = tests.names.iter().map(String::as_str).collect();
                    names.join(",")
                };
                match case.part {
                    Part::Whole => {}
                    Part::Changed(tests) => {
                        // Git's paths of the workspace's sources hold no separator.
                        let files = env::join_paths(&tests.files).expect("a path list of sources");
                        command
                            .env(DOCUMENT_FILES, files)
                            .env(DOCUMENT_TESTS, names(tests));
                    }
                    Part::Others(tests) => {
                        command.env(DOCUMENT_RAN, names(tests));
                    }
                }
                if let Some(store) = &store {
                    command
                        .env("HGL_PACKED_CXX", &launcher)
                        .env("HGL_PACKED_OBJECTS", store.path());
                }
            });
            let code = harness
                .and_then(|harness| {
                    let ended = harness.wait(|child| children::wait_until(child, expired));
                    ended.record(&report, out)
                })
                .map_err(|error| error.to_string())?;
            let isolated = match fs::read(isolated) {
                Ok(report) => serde_json::from_slice(&report)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    if cases.len() > 1 && code == Some(0) {
                        return Err("fixture batch did not report its isolated fixtures".into());
                    }
                    BTreeSet::new()
                }
                Err(error) => return Err(error.into()),
            };
            Ok(FixtureRun { code, isolated })
        },
        out,
    )?;
    let elapsed = clock.elapsed();
    timing::report(timings.path(), start, elapsed, &mut *out)?;
    writeln!(
        out,
        "Ran {} changed SDK fixtures and documents in {elapsed:.2?}",
        outcome.ran
    )?;
    outcome.conclude(landing, out)
}

/// What became of the fixtures of one run.
#[derive(Debug, Default)]
struct Outcome {
    ran: usize,
    failed: Vec<String>,
    /// Those that the time limit stopped or left out.
    late: Vec<PathBuf>,
}

impl Outcome {
    /// Name what did not run or failed, and give the step's exit code.
    fn conclude(mut self, landing: bool, out: &mut impl Write) -> Result<u8> {
        for fixture in self.late {
            let fixture = fixture.display();
            if landing {
                // No later step would run it.
                self.failed
                    .push(format!("{fixture} did not run in the step's time limit"));
            } else {
                writeln!(
                    out,
                    "not run here: {fixture} (the step's time limit; the landing gate runs it)"
                )?;
            }
        }
        for failure in &self.failed {
            writeln!(out, "error: {failure}")?;
        }
        Ok(u8::from(!self.failed.is_empty()))
    }
}

/// The harness exit code and the positions it left for individual runs.
struct FixtureRun {
    code: Option<u8>,
    isolated: BTreeSet<usize>,
}

/// The runs of the documents, those with changed tests first. No test runs twice:
/// the cheat sheet's changed tests run by name, and a later run leaves them out.
/// An example's commands print each of its tests, so it runs whole, once, in place
/// of a run by name. A document for which the harness has no test is a failure: an
/// exact filter that names no test would pass.
fn document_cases<'a>(
    selected: &'a Selected,
    tests: Option<&BTreeSet<String>>,
    failed: &mut Vec<String>,
) -> VecDeque<(Vec<PathBuf>, Vec<Case<'a>>)> {
    let changed = selected.tests.iter().map(|(path, tests)| {
        let shown = path.display();
        // The log tells the two runs of one document apart.
        let (shown, part) = if documents::runs_tests_by_name(path) {
            (format!("{shown} (its changed tests)"), Part::Changed(tests))
        } else {
            (shown.to_string(), Part::Whole)
        };
        (shown, document(path), part)
    });
    let others = selected.documents.iter().filter_map(|&document| {
        let path = Path::new(document.path);
        let (shown, part) = match selected.tests.get(path) {
            None => (document.path.to_owned(), Part::Whole),
            Some(tests) if documents::runs_tests_by_name(path) => (
                format!("{} (its other tests)", document.path),
                Part::Others(tests),
            ),
            // It ran whole among the first.
            Some(_) => return None,
        };
        Some((shown, Some(document), part))
    });
    let mut cases = VecDeque::new();
    for (shown, document, part) in changed.chain(others) {
        let listed = |test: &str| tests.is_none_or(|tests| tests.contains(test));
        let Some(document) = document.filter(|document| listed(document.test)) else {
            failed.push(format!(
                "{shown}: the SDK harness has no test that {HARNESS}/document_cases.rs names for it"
            ));
            continue;
        };
        let case = Case {
            test: document.test.to_owned(),
            file: None,
            part,
        };
        cases.push_back((vec![shown.into()], vec![case]));
    }
    cases
}

/// Run fixtures of a folder together, then the documents, while there is time.
/// Declaration rejections and fixtures excluded by the harness get individual
/// results.
fn run_in_time<W: Write>(
    tree: &Path,
    selected: &Selected,
    tests: Option<&BTreeSet<String>>,
    now: impl Fn() -> Instant,
    deadline: Instant,
    mut execute: impl FnMut(&[Case], &mut W) -> Result<FixtureRun>,
    out: &mut W,
) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    let mut pending = selected.fixtures.iter().peekable();
    // A document builds its whole program: no fixture waits for one.
    let mut documents = document_cases(selected, tests, &mut outcome.failed);
    let mut queued = VecDeque::<(Vec<PathBuf>, Vec<Case>)>::new();
    loop {
        if queued.is_empty() {
            let Some(first) = pending.next() else {
                if documents.is_empty() {
                    break;
                }
                queued.append(&mut documents);
                continue;
            };
            let mut batch = None;
            let mut current = Some(first);
            while let Some(fixture) = current {
                let shown = Path::new(FIXTURES).join(fixture);
                if let Some(tests) = tests.filter(|_| now() < deadline) {
                    let case = suite_case(fixture, tests);
                    let (has_cases, batchable) = fixture_cases(&tree.join(&shown), case.as_ref())?;
                    match (has_cases, case) {
                        (false, _) => writeln!(out, "not run here: {} (it has no case of its own)", shown.display())?,
                        (true, None) => outcome.failed.push(format!(
                            "{} has cases, and no line of {HARNESS}/fixture_folders.rs names its folder",
                            shown.display()
                        )),
                        (true, Some(case)) => {
                            if batchable && case.file.as_ref().is_some_and(|file| env::join_paths([file]).is_ok()) {
                                let index = *batch.get_or_insert_with(|| {
                                    queued.push_back((Vec::new(), Vec::new()));
                                    queued.len() - 1
                                });
                                queued[index].0.push(shown);
                                queued[index].1.push(case);
                            } else {
                                queued.push_back((vec![shown], vec![case]));
                            }
                        }
                    }
                } else {
                    outcome.late.push(shown);
                }
                current = if pending
                    .peek()
                    .is_some_and(|next| next.parent() == first.parent())
                {
                    pending.next()
                } else {
                    None
                };
            }
        }
        let Some((mut paths, mut cases)) = queued.pop_front() else {
            continue;
        };
        let began = now();
        if tests.is_none() || began >= deadline {
            outcome.late.extend(paths);
            continue;
        }
        if let [path] = paths.as_slice() {
            writeln!(out, "Running {}", path.display())?;
        } else {
            for path in &paths {
                writeln!(out, "Selecting {} for a fixture batch", path.display())?;
            }
        }
        let FixtureRun { code, isolated } = execute(&cases, out)?;
        if let Some(&last) = isolated.last()
            && (cases.len() == 1 || last >= cases.len())
        {
            return Err("invalid isolated fixture positions".into());
        }
        if let Some(&first) = isolated.first() {
            // Only the eligible prefix ran. Queue the suffix in its original
            // order, with each ambiguous file in its own harness.
            let suffix = paths
                .split_off(first)
                .into_iter()
                .zip(cases.split_off(first));
            let mut groups = Vec::<(Vec<PathBuf>, Vec<Case>)>::new();
            let mut eligible = false;
            for (offset, (path, case)) in suffix.enumerate() {
                let batchable = !isolated.contains(&(first + offset));
                if !eligible || !batchable {
                    groups.push((Vec::new(), Vec::new()));
                }
                let (paths, cases) = groups.last_mut().unwrap();
                paths.push(path);
                cases.push(case);
                eligible = batchable;
            }
            for group in groups.into_iter().rev() {
                queued.push_front(group);
            }
        }
        let Some(code) = code else {
            outcome.late.extend(paths);
            continue;
        };
        if paths.is_empty() {
            if code != 0 {
                outcome
                    .failed
                    .push("fixture batch failed while selecting its cases".into());
            }
            continue;
        }
        outcome.ran += paths.len();
        let elapsed = now() - began;
        if paths.len() == 1 {
            let shown = paths[0].display();
            writeln!(out, "{shown} took {elapsed:.2?}")?;
            if code != 0 {
                outcome.failed.push(format!("{shown} failed"));
            }
        } else {
            let names = paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>();
            let names = names.join(", ");
            writeln!(out, "Fixture batch [{names}] took {elapsed:.2?}")?;
            if code != 0 {
                outcome
                    .failed
                    .push(format!("fixture batch [{names}] failed"));
            }
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::executable::publish_executable;
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;

    const PASSES: &str = "module m\ntest passes { assert true }\n";

    /// Stands in for the SDK harness and records each run.
    const STAND_IN: &str = r#"#!/bin/sh
if [ "$1" = --list ]; then
    echo 'fixtures::calls: test'
    echo 'fixtures::full_graph: test'
    echo 'documents::the_pricing_example_runs_as_shown: test'
    echo 'documents::the_positions_example_runs_as_shown: test'
    echo 'documents::the_cheat_sheet_runs_as_shown: test'
    exit 0
fi
test "$1 $2 $4" = '--ignored --exact --' || exit 2
if [ -n "$HGL_DOCUMENT_TESTS" ]; then
    echo "$5 $HGL_DOCUMENT_FILES $HGL_DOCUMENT_TESTS" >> "$HGL_TEST_ROOT/ran"
    exit 0
fi
if [ -n "$HGL_DOCUMENT_RAN" ]; then
    echo "$5 without $HGL_DOCUMENT_RAN" >> "$HGL_TEST_ROOT/ran"
    exit 0
fi
echo "$5 ${HGL_FIXTURE_FILES:-$HGL_FIXTURE_FILE}" >> "$HGL_TEST_ROOT/ran"
if [ -n "$HGL_FIXTURE_ISOLATED" ]; then
    echo '[]' > "$HGL_FIXTURE_ISOLATED"
fi
case "$HGL_FIXTURE_FILE" in
    bad.hgl) exit 101 ;;
esac
"#;

    fn pack(fixtures: &[(&str, &str)]) -> Result<(tempfile::TempDir, Program)> {
        let root = tempfile::tempdir()?;
        let tree = root.path();
        for (path, source) in fixtures {
            let path = tree.join(FIXTURES).join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, source)?;
        }
        fs::write(tree.join(HARNESS).join("gate.txt"), "fixtures::calls\n")?;
        fs::write(tree.join(HARNESS).join("integration.txt"), "")?;
        let path = PathBuf::from("target/debug/tests/hgl_cli-test-hgraph");
        publish_executable(
            &tree.join(&path),
            STAND_IN.as_bytes(),
            fs::Permissions::from_mode(0o755),
        );
        let program = Program {
            crate_dir: "crates/hgl_cli".into(),
            kind: "test".into(),
            label: "tests/hgraph.rs".into(),
            path,
        };
        Ok((root, program))
    }

    fn all(fixtures: &[(&str, &str)]) -> Selected {
        Selected {
            fixtures: fixtures.iter().map(|(path, _)| path.into()).collect(),
            ..Selected::default()
        }
    }

    #[test]
    fn only_live_sdk_fixtures_are_taken_from_the_diff() -> Result<()> {
        let (root, _) = pack(&[("calls/one.hgl", PASSES), ("full/graph/two.hgl", PASSES)])?;
        let diff = b"crates/hgl_cli/tests/hgraph/fixtures/calls/one.hgl\0\
                     crates/hgl_cli/tests/hgraph/fixtures/calls/deleted.hgl\0\
                     crates/hgl_cli/tests/hgraph/gate.txt\0\
                     crates/hgl_cli/tests/fixtures/other.hgl\0";
        assert_eq!(
            changed_fixtures(root.path(), diff),
            BTreeSet::from([PathBuf::from("calls/one.hgl")])
        );
        assert!(changed_fixtures(root.path(), b"").is_empty());
        Ok(())
    }

    /// #5295, #5379: a document with changed tests runs after the fixtures and
    /// before the other documents, and none of its tests runs twice. The run of the
    /// cheat sheet's other tests leaves the changed ones out. An example runs whole.
    #[test]
    fn the_changed_tests_of_a_document_run_once_and_first() -> Result<()> {
        let fixtures = [("full/graph/two.hgl", PASSES)];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        fs::write(
            tree.join("target/debug/changed-test-cases.json"),
            r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":0}}"#,
        )?;
        for paths in ["changed-test-paths", "changed-and-removed-paths"] {
            fs::write(
                tree.join("target/debug").join(paths),
                format!(
                    "{FIXTURES}/full/graph/two.hgl\0docs/cheat-sheet/values.hgl\0\
                     examples/positions/README.md\0examples/pricing/pricing.hgl\0"
                ),
            )?;
        }
        fs::write(
            tree.join("target/debug/changed-document-tests.json"),
            r#"{"docs/cheat-sheet.md":{"files":["values.hgl"],"names":["m::a","m::b"]},
                "examples/pricing/README.md":{"files":["pricing.hgl"],"names":["p::d"]},
                "examples/two-words/README.md":{"files":["main.hgl"],"names":["m::c"]}}"#,
        )?;
        let chosen = selected(tree, false)?;
        let Selected {
            fixtures,
            tests,
            documents,
        } = &chosen;
        assert_eq!((fixtures.len(), tests.len(), documents.len()), (1, 3, 3));
        let out = &mut Vec::<u8>::new();
        let code = run_fixtures(tree, &program, &chosen, LIMITS[0], false, out)?;
        // No row of the list names the example.
        assert_eq!(code, 1);
        assert_eq!(
            fs::read_to_string(tree.join("ran"))?,
            "fixtures::full_graph two.hgl\n\
             documents::the_cheat_sheet_runs_as_shown values.hgl m::a,m::b\n\
             documents::the_pricing_example_runs_as_shown \n\
             documents::the_cheat_sheet_runs_as_shown without m::a,m::b\n\
             documents::the_positions_example_runs_as_shown \n"
        );
        let log = String::from_utf8_lossy(out);
        let missing = "error: examples/two-words/README.md: the SDK harness has no test";
        assert!(log.contains(missing), "{log}");
        Ok(())
    }

    #[test]
    fn a_fixture_runs_in_the_suite_of_its_folder() {
        let tests = ["fixtures::calls", "fixtures::full_graph", ALONE.1];
        let tests = BTreeSet::from(tests.map(str::to_owned));
        let suite = |test: &str, file: &str| {
            Some(Case {
                test: test.into(),
                file: Some(file.into()),
                part: Part::Whole,
            })
        };
        let of = |path: &str| suite_case(Path::new(path), &tests);
        assert_eq!(of("calls/a.hgl"), suite("fixtures::calls", "a.hgl"));
        assert_eq!(of("calls/in/a.hgl"), suite("fixtures::calls", "in/a.hgl"));
        assert_eq!(
            of("full/graph/a.hgl"),
            suite("fixtures::full_graph", "a.hgl")
        );
        assert_eq!(of("full/new/a.hgl"), None);
        assert_eq!(of("a.hgl"), None);
        assert_eq!(of(ALONE.0).unwrap().file, None);
    }

    /// Each fixture runs even after one fails. A companion has no case.
    #[test]
    fn each_changed_fixture_runs_once_and_a_failure_is_kept() -> Result<()> {
        let fixtures = [
            ("calls/bad.hgl", PASSES),
            ("calls/library.hgl", "module library\n"),
            ("full/graph/good.hgl", PASSES),
            ("unknown/library.hgl", "module library\n"),
        ];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        let limit = Duration::from_secs(600);
        let run = |fixtures: &[(&str, &str)]| {
            let fixtures = all(fixtures);
            run_fixtures(tree, &program, &fixtures, limit, false, &mut Vec::new())
        };
        assert_eq!(run(&fixtures)?, 1);
        assert_eq!(
            fs::read_to_string(tree.join("ran"))?,
            "fixtures::calls bad.hgl\nfixtures::full_graph good.hgl\n"
        );
        assert_eq!(run(&fixtures[1..])?, 0);
        Ok(())
    }

    #[test]
    fn fixtures_of_one_folder_share_one_harness() -> Result<()> {
        let fixtures = [
            ("calls/a.hgl", PASSES),
            ("calls/z.hgl", "module z\ntest passes { assert true }\n"),
            (
                "calls/rejected.hgl",
                "module rejected\n# expect-error(type, \"type.mismatch\")\nconst fn bad() -> i64 => true\n",
            ),
            ("full/graph/c.hgl", PASSES),
        ];
        let (root, program) = pack(&fixtures)?;
        assert_eq!(
            run_fixtures(
                root.path(),
                &program,
                &all(&fixtures),
                LIMITS[0],
                false,
                &mut Vec::new()
            )?,
            0
        );
        assert_eq!(
            fs::read_to_string(root.path().join("ran"))?,
            "fixtures::calls a.hgl:z.hgl\nfixtures::calls rejected.hgl\nfixtures::full_graph c.hgl\n"
        );
        Ok(())
    }

    #[test]
    fn ambiguous_fixture_failure_survives_a_later_timeout() -> Result<()> {
        let fixtures = [
            ("calls/a.hgl", PASSES),
            ("calls/bad.hgl", PASSES),
            ("calls/slow.hgl", PASSES),
        ];
        let (root, _) = pack(&fixtures)?;
        let tests = BTreeSet::from(["fixtures::calls".to_owned()]);
        let start = Instant::now();
        let mut ran = Vec::new();
        let mut out = Vec::new();
        let outcome = run_in_time(
            root.path(),
            &all(&fixtures),
            Some(&tests),
            || start,
            start + LIMITS[0],
            |cases, _| {
                let files: Vec<_> = cases
                    .iter()
                    .map(|case| case.file.as_ref().unwrap().clone())
                    .collect();
                let (code, isolated) = match files.len() {
                    3 => (Some(0), BTreeSet::from([1])),
                    _ if files[0] == Path::new("bad.hgl") => (Some(101), BTreeSet::new()),
                    _ => (None, BTreeSet::new()),
                };
                ran.push(files);
                Ok(FixtureRun { code, isolated })
            },
            &mut out,
        )?;
        assert_eq!(
            ran,
            [
                ["a.hgl", "bad.hgl", "slow.hgl"].map(PathBuf::from).to_vec(),
                vec![PathBuf::from("bad.hgl")],
                vec![PathBuf::from("slow.hgl")],
            ]
        );
        assert_eq!(outcome.ran, 2);
        assert_eq!(outcome.late, [Path::new(FIXTURES).join("calls/slow.hgl")]);
        assert_eq!(outcome.conclude(false, &mut out)?, 1);
        let log = String::from_utf8(out)?;
        assert!(log.contains("calls/bad.hgl failed"));
        let slow = format!("{FIXTURES}/calls/slow.hgl");
        assert!(log.contains(&format!("Selecting {slow} for a fixture batch")));
        let running = format!("Running {slow}");
        assert_eq!(log.lines().filter(|line| *line == running).count(), 1);
        Ok(())
    }

    /// #4701: at the limit the running fixture is stopped, and it and the
    /// next are left to the landing gate. The clock is the test's: each
    /// fixture takes ten seconds of it. No process starts.
    #[test]
    fn at_the_limit_the_running_fixture_and_the_next_are_deferred() -> Result<()> {
        let fixtures = [
            ("calls/a.hgl", PASSES),
            ("calls/slow/slow.hgl", PASSES),
            ("calls/z/z.hgl", PASSES),
        ];
        let (root, _) = pack(&fixtures)?;
        let tests = BTreeSet::from(["fixtures::calls".to_owned()]);
        let start = Instant::now();
        // The limit, how many ran to their end, and how many were started.
        for (limit, ended, started) in [
            (0, 0, 0),
            (15, 1, 2),
            // The second ends exactly at the limit, so its result counts.
            (20, 2, 2),
            (40, 3, 3),
        ] {
            let deadline = start + Duration::from_secs(limit);
            for landing in [false, true] {
                let clock = Cell::new(start);
                let mut files = Vec::new();
                let mut out = Vec::new();
                let outcome = run_in_time(
                    root.path(),
                    &all(&fixtures),
                    Some(&tests),
                    || clock.get(),
                    deadline,
                    |case, _| {
                        assert_eq!(case.len(), 1);
                        files.push(case[0].file.clone().unwrap());
                        let end = clock.get() + Duration::from_secs(10);
                        clock.set(end.min(deadline));
                        Ok(FixtureRun {
                            code: (end <= deadline).then_some(0),
                            isolated: BTreeSet::new(),
                        })
                    },
                    &mut out,
                )?;
                assert_eq!(outcome.ran, ended);
                assert_eq!(outcome.late.len(), fixtures.len() - ended);
                let late = ended < fixtures.len();
                assert_eq!(
                    outcome.conclude(landing, &mut out)?,
                    u8::from(landing && late)
                );
                let names = ["a.hgl", "slow/slow.hgl", "z/z.hgl"].map(PathBuf::from);
                assert_eq!(files, names[..started]);
                let log = String::from_utf8(out)?;
                for (index, (path, _)) in fixtures.iter().enumerate() {
                    let path = format!("{FIXTURES}/{path}");
                    let took = log.contains(&format!("{path} took 10.00s"));
                    assert_eq!(took, index < ended, "{log}");
                    let deferred = if landing {
                        format!("error: {path} did not run in the step's time limit")
                    } else {
                        format!("not run here: {path} (the step's time limit;")
                    };
                    assert_eq!(log.contains(&deferred), index >= ended, "{log}");
                }
            }
        }
        Ok(())
    }

    /// A harness that does not list its tests in time defers every fixture.
    #[test]
    fn without_a_listing_every_fixture_is_deferred() -> Result<()> {
        let fixtures = [("calls/a.hgl", PASSES), ("calls/b.hgl", PASSES)];
        let (root, _) = pack(&fixtures)?;
        let start = Instant::now();
        let outcome = run_in_time(
            root.path(),
            &all(&fixtures),
            None,
            || start,
            start + Duration::from_secs(1),
            |_, _| unreachable!("a fixture ran without a listing"),
            &mut Vec::new(),
        )?;
        assert_eq!((outcome.ran, outcome.late.len()), (0, 2));
        Ok(())
    }

    /// No other run would find a case in a folder that has no suite.
    #[test]
    fn a_case_that_no_suite_runs_fails() -> Result<()> {
        for source in [PASSES, "module m\nintegration_test live { assert true }\n"] {
            let fixtures = [("unknown/other.hgl", source)];
            let (root, program) = pack(&fixtures)?;
            let limit = Duration::from_secs(600);
            let fixtures = all(&fixtures);
            let out = &mut Vec::new();
            let code = run_fixtures(root.path(), &program, &fixtures, limit, false, out)?;
            assert_eq!(code, 1);
            assert!(!root.path().join("ran").exists());
        }
        Ok(())
    }

    /// The landing gate runs what a Ready run had no time for, by its lists
    /// or by the step for the other suites.
    #[test]
    fn the_landing_step_has_the_suites_that_the_gate_lists_leave_out() -> Result<()> {
        let fixtures = [("calls/one.hgl", PASSES), ("full/graph/two.hgl", PASSES)];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        let gate = gate_tests(tree)?;
        let mut left = all(&fixtures);
        left.fixtures
            .retain(|fixture| suite_case(fixture, &gate).is_none());
        assert_eq!(left, all(&fixtures[1..]));
        for (landing, code) in [(true, 1), (false, 0)] {
            let out = &mut Vec::new();
            let limit = Duration::ZERO;
            assert_eq!(
                run_fixtures(tree, &program, &left, limit, landing, out)?,
                code
            );
        }
        assert!(!tree.join("ran").exists());
        Ok(())
    }

    /// Ready takes every changed fixture, and the landing step those that the
    /// gate's lists leave out.
    #[test]
    fn each_step_chooses_from_the_packed_comparison() -> Result<()> {
        let fixtures = [
            ("calls/one.hgl", PASSES),
            ("full/graph/two.hgl", PASSES),
            ("calls/same.hgl", PASSES),
        ];
        let (root, _) = pack(&fixtures)?;
        let tree = root.path();
        fs::write(
            tree.join("target/debug/changed-test-cases.json"),
            r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":0}}"#,
        )?;
        for paths in ["changed-test-paths", "changed-and-removed-paths"] {
            fs::write(
                tree.join("target/debug").join(paths),
                format!("{FIXTURES}/calls/one.hgl\0{FIXTURES}/full/graph/two.hgl\0"),
            )?;
        }
        assert_eq!(selected(tree, false)?, all(&fixtures[..2]));
        assert_eq!(selected(tree, true)?, all(&fixtures[1..2]));
        Ok(())
    }

    /// #5379: a change of a file that a document's case reads runs that case
    /// and no other. The landing step leaves out those of the gate's lists.
    #[test]
    fn a_changed_document_runs_its_own_case() -> Result<()> {
        let names = |diff: &[u8]| -> Vec<_> {
            let documents = changed_documents(diff).into_iter();
            documents.map(|document| document.path).collect()
        };
        assert_eq!(
            names(b"examples/pricing/gone.hgl\0README.md\0examples/README.md\0docs/rules.md\0"),
            ["examples/pricing/README.md"]
        );
        assert_eq!(
            names(b"docs/releases/2026.12.1/demo.hgl\0docs/cheat-sheet/loops.hgl\0"),
            ["docs/releases/2026.12.1.md", "docs/cheat-sheet.md"]
        );
        assert_eq!(
            names(b"docs/releases/2026.12.1.md\0"),
            ["docs/releases/2026.12.1.md"]
        );

        let (root, program) = pack(&[("calls/one.hgl", PASSES)])?;
        let tree = root.path();
        fs::write(
            tree.join(HARNESS).join("gate.txt"),
            "documents::the_pricing_example_runs_as_shown\n",
        )?;
        fs::write(
            tree.join("target/debug/changed-test-cases.json"),
            r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":0}}"#,
        )?;
        // A source that left the folder of its document still runs that case.
        fs::write(
            tree.join("target/debug/changed-test-paths"),
            "examples/positions/README.md\0docs/moved.hgl\0",
        )?;
        fs::write(
            tree.join("target/debug/changed-and-removed-paths"),
            "examples/positions/README.md\0docs/moved.hgl\0examples/pricing/pricing.hgl\0",
        )?;
        for (landing, ran) in [
            (
                false,
                "documents::the_positions_example_runs_as_shown \n\
                 documents::the_pricing_example_runs_as_shown \n",
            ),
            (true, "documents::the_positions_example_runs_as_shown \n"),
        ] {
            let chosen = selected(tree, landing)?;
            assert!(chosen.fixtures.is_empty());
            let out = &mut Vec::new();
            let code = run_fixtures(tree, &program, &chosen, LIMITS[0], landing, out)?;
            assert_eq!(code, 0, "{}", String::from_utf8_lossy(out));
            assert_eq!(fs::read_to_string(tree.join("ran"))?, ran);
            fs::remove_file(tree.join("ran"))?;
        }

        // One that the harness does not have fails, and does not pass unseen.
        let chosen = Selected {
            documents: changed_documents(b"examples/venue-link/README.md\0"),
            ..Selected::default()
        };
        let out = &mut Vec::new();
        let code = run_fixtures(tree, &program, &chosen, LIMITS[0], false, out)?;
        assert_eq!(code, 1);
        assert!(!tree.join("ran").exists());
        // One that had no time is named.
        let out = &mut Vec::new();
        run_fixtures(tree, &program, &chosen, Duration::ZERO, false, out)?;
        let log = String::from_utf8_lossy(out);
        assert!(
            log.contains("not run here: examples/venue-link/README.md"),
            "{log}"
        );
        Ok(())
    }

    /// [`suite_case`] finds a suite by its folder's name.
    #[test]
    fn each_suite_is_named_by_its_folder() {
        let mut suites = 0;
        for line in include_str!("../../../hgl_cli/tests/hgraph/fixture_folders.rs").lines() {
            let Some(suite) = line.trim_start().strip_prefix("$row!(") else {
                continue;
            };
            let (name, folder) = suite
                .strip_suffix("\");")
                .and_then(|suite| suite.split_once(", \""))
                .unwrap_or_else(|| panic!("unread suite: {line}"));
            assert_eq!(name, folder.replace('/', "_"));
            suites += 1;
        }
        assert!(suites > 0, "no suite");
    }

    /// A fixture is built here as the gate builds it, and only after it has
    /// checked.
    #[test]
    fn the_steps_build_as_the_gate_does() {
        let tests: toml::Value = toml::from_str(include_str!("../../../../tests.toml")).unwrap();
        let step = |name: String| {
            tests["step"]
                .as_array()
                .unwrap()
                .iter()
                .find(|step| step["name"].as_str() == Some(name.as_str()))
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let needs = |step: &toml::Value| -> BTreeSet<String> {
            let needs = step["needs"].as_array().unwrap().iter();
            needs.map(|need| need.as_str().unwrap().into()).collect()
        };
        for prefix in ["", "macos-"] {
            let gate = step(format!("{prefix}gate-sdk"));
            let mut env = gate["env"].as_table().unwrap().clone();
            // Only the gate retries a failed program.
            env.remove("HGL_AI_RETRY_PROGRAMS");
            for (name, trigger, first) in [
                ("run", "workflow-dispatch", "step:check-changed-fixtures"),
                ("gate", "workflow-dispatch", "step:check-lists"),
            ] {
                let own = step(format!("{prefix}{name}-changed-fixtures"));
                assert_eq!(own["env"].as_table().unwrap(), &env, "{prefix}{name}");
                assert_eq!(own["platforms"], gate["platforms"], "{prefix}{name}");
                let on = own["on"].as_array().unwrap();
                assert_eq!(on, &[toml::Value::from(trigger)], "{prefix}{name}");
                let run = own["run"].as_str().unwrap();
                // The tester takes no member names after an archive.
                for part in run.split(" && ").filter(|part| part.starts_with("tar ")) {
                    assert_eq!(part.split(' ').count(), 3, "{prefix}{name}: {part}");
                }
                let landing = run.ends_with(" --landing");
                assert_eq!(landing, name == "gate", "{prefix}{name}");
                let mut expected = needs(gate);
                expected.remove("step:check-lists");
                expected.insert(first.into());
                assert_eq!(needs(own), expected, "{prefix}{name}");
            }
        }
    }
}
