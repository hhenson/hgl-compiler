//! Core's executable cases through the Rust driver. The builder runs this
//! with the other tests that need Cargo, in hgl-rust-cargo and pr-rust-cases. One test here
//! needs none: it holds the list of the cases that pass to what the target writes.

use hgl_diagnostics::Diagnostic;
use hgl_driver::launch::select_tests;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;

use hgl_runner::CaseKind;

use super::*;

const CORE: &str = "core_conformance";
const PACKS: [&str; 3] = [CORE, "conformance/runtime", "conformance/language/accepted"];
const LIST: &str = include_str!("../../../../runtime/rust/ci/passing_cases.toml");

/// TST-14, SDOC-9: supply core's source just once, alongside its own pack,
/// so the documentation examples run there. TST-17 leaves integration out.
fn pack_arguments(pack: &str, keep: &Path) -> TestArgs {
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core");
    let mut args = arguments(&core.join("tests").join(pack), keep);
    if pack == CORE {
        args.roots.push(SourcePath::given(core.join("hgl")));
    }
    args
}

/// What the target writes for `pack`, and its executable cases.
fn write_pack(pack: &str, args: &TestArgs) -> (Output, Vec<TestCase>) {
    let (sources, prepared) = Checked::prepare(args);
    let Some(program) = prepared.program else {
        let _ = print_report(&sources, &prepared.report, None);
        panic!("could not check {pack}");
    };
    let output = transpiled(&program, &mut Diagnostics::new());
    // SDOC-9, UNIT-11: a case that is not written is a test with a reason, core's too.
    let written: BTreeSet<_> = output.tests.iter().map(Test::identity).collect();
    for case in &prepared.report.cases {
        assert!(
            case.kind != CaseKind::Executable || written.contains(&case.identity),
            "the target wrote no test {}",
            case.identity
        );
    }
    let cases = prepared
        .report
        .cases
        .iter()
        .filter(|case| case.kind == CaseKind::Executable)
        .map(|case| test_case(case, &output, &sources))
        .collect();
    (output, cases)
}

/// The pack has a workspace of its own, so that the packs can run at once.
fn run_pack(pack: &str, jobs: NonZeroUsize) -> Vec<(String, CaseOutcome)> {
    // Not `scratch`: the caller runs `alone`.
    let directory = tempfile::tempdir().unwrap();
    let keep = directory.path();
    shared_runtime::write_to(keep);
    let mut args = pack_arguments(pack, keep);
    args.jobs = Some(jobs);
    let (output, cases) = write_pack(pack, &args);
    let chosen = select_tests(&cases, &Selection::default()).unwrap();
    assert!(!chosen.is_empty(), "no executable cases in {pack}");

    // As in run_tests, there is no executable to build if every case is blocked.
    let outcomes = if chosen
        .iter()
        .any(|case| matches!(case.action, Action::Run(_)))
    {
        let (_, outcomes) = build_and_run(&args, &output, &chosen, false).unwrap();
        outcomes
    } else {
        run_cases(&chosen, Err("no runnable tests"), false)
    };
    let blocked: BTreeMap<_, _> = output
        .tests
        .iter()
        .filter_map(|test| Some((test.identity(), test.blocked.as_ref()?)))
        .collect();
    chosen
        .into_iter()
        .zip(outcomes)
        .map(|(case, (mut outcome, _))| {
            // Only the counter consumes these outcomes. Keep failure details intact.
            if let CaseOutcome::NotRun(detail)
            | CaseOutcome::Unsupported {
                details: detail, ..
            } = &mut outcome
            {
                *detail = grouped_reason(detail, blocked.get(&case.identity).copied());
            }
            (case.identity.clone(), outcome)
        })
        .collect()
}

/// Group the original diagnostic message or the runner's own reason.
fn grouped_reason(detail: &str, diagnostic: Option<&Diagnostic>) -> String {
    let Some(diagnostic) = diagnostic else {
        return reason(detail);
    };
    let mut grouped = reason(&diagnostic.message);
    for note in &diagnostic.notes {
        write!(grouped, " ({})", reason(note)).unwrap();
    }
    grouped
}

/// Group backtick-quoted names and types, keeping constructs named in refusals.
fn reason(message: &str) -> String {
    let mut parts = message.split('`');
    let mut plain = parts.next().unwrap();
    let mut grouped = String::from(plain);
    while let Some(quoted) = parts.next() {
        let Some(after) = parts.next() else {
            // An unmatched backtick is part of the original message.
            grouped.push('`');
            grouped.push_str(quoted);
            break;
        };
        if fixed_construct(plain, quoted, after) {
            grouped.push('`');
            grouped.push_str(quoted);
            grouped.push('`');
        } else {
            grouped.push('…');
        }
        grouped.push_str(after);
        plain = after;
    }
    grouped
}

/// Recognise construct spellings in the wording that introduces them.
fn fixed_construct(before: &str, quoted: &str, after: &str) -> bool {
    if before.ends_with("a nonliteral ") && after.starts_with(" bound") {
        return matches!(quoted, "start" | "end" | "length");
    }
    match quoted {
        "map" | "reduce" => {
            before.ends_with("a ") || before.ends_with("core's ") || before == " or "
        }
        "capture" | "case" | "for" | "ref" | "return" | "start" | "stop" | "switch" | "while" => {
            before.ends_with("a ") || before.ends_with("the ")
        }
        "any" | "expect" | "if" => before.ends_with("an "),
        "cache" | "state" => before.ends_with("the "),
        "eval" => before.ends_with("an ") || before.ends_with("an unrecognized "),
        "format" => before.ends_with(" in "),
        "Call.text" => before.ends_with(" with "),
        "Typed" => before.ends_with("a "),
        "keys" => before.ends_with(" with "),
        ".left" => before.ends_with(" join "),
        "let" | "var" => before.ends_with(" a "),
        "list<T>" => before.ends_with("unsized "),
        "null" => before.ends_with("a ") || before.ends_with("supplied as "),
        _ => false,
    }
}

#[test]
fn refusal_buckets_use_the_original_diagnostic_message() {
    use hgl_diagnostics::{Code, Location};
    use hgl_source::Span;

    let mut sources = SourceMap::new();
    let short = sources.add("a.hgl", "module a\n").unwrap();
    let long = sources.add("a.hgl:1:1: b.hgl", "module b\n").unwrap();
    let diagnostic = |file, message| {
        Diagnostic::error(
            Category::Build,
            Code::Local("test.unsupported"),
            Location::new(file, Span::new(0, 1)),
            message,
        )
        .with_note("tracked by an issue")
    };
    let short = diagnostic(short, "b.hgl:1:1: unsupported");
    let long = diagnostic(long, "unsupported");
    let formatted = CaseOutcome::blocked(&short, &sources);
    assert_eq!(formatted, CaseOutcome::blocked(&long, &sources));
    let detail = formatted.reason().unwrap();
    assert_eq!(
        grouped_reason(detail, Some(&short)),
        "b.hgl:1:1: unsupported (tracked by an issue)"
    );
    assert_eq!(
        grouped_reason(detail, Some(&long)),
        "unsupported (tracked by an issue)"
    );

    let runner = "could not open a.hgl:1:2: unsupported";
    assert_eq!(grouped_reason(runner, None), runner);
}

#[test]
fn reasons_group_names_and_types() {
    assert_eq!(
        reason("the node `one` of type `list<i64>`"),
        reason("the node `two` of type `list<f64>`")
    );
    assert_eq!(reason("the lifted call of `map`"), "the lifted call of …");
    assert_ne!(reason("the node `one`"), reason("the type `one`"));
    for detail in [
        "the hgl-rust target does not write a `map` yet",
        "the hgl-rust target does not write a `reduce` yet",
        "the hgl-rust target does not write an unrecognized `eval` argument form yet",
        "the hgl-rust target does not write a nonliteral `start` bound yet",
        "the hgl-rust target does not write a nonliteral `end` bound yet",
        "the hgl-rust target does not write a nonliteral `length` bound yet",
    ] {
        assert_eq!(reason(detail), detail);
    }
    assert_eq!(
        reason(
            "the hgl-rust target does not write a `map` over a connection of `dict<str, i64>` yet"
        ),
        "the hgl-rust target does not write a `map` over a connection of … yet"
    );
}

/// The mismatch that a listed case fails with, to the letter.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Mismatch {
    /// How long after the start, as the report writes it.
    at: String,
    /// What the eval has there.
    actual: String,
    /// What the trace written out has there.
    expected: String,
}

impl Mismatch {
    /// Whether `detail` reports this mismatch. Any other value, time or expectation is
    /// another fault.
    fn is_reported_by(&self, detail: &str) -> bool {
        let Self {
            at,
            actual,
            expected,
        } = self;
        detail.ends_with(&format!(
            ": the traces differ at {at} from the start: the eval has {actual}, and the trace \
             written out has {expected}"
        ))
    }
}

/// What `passing_cases.toml` has.
struct Listed {
    /// The expected passes.
    passing: BTreeSet<String>,
    /// The cases whose trace core has to correct, with how each fails until then.
    different: BTreeMap<String, Mismatch>,
}

/// Read a list. Reject duplicate case identities, also between its two parts.
fn listed_cases(list: &str) -> Listed {
    let list: toml::Table = list.parse().unwrap();
    let mut passing = BTreeSet::new();
    for case in list["passing"].as_array().unwrap() {
        let name = case.as_str().unwrap();
        assert!(passing.insert(name.to_owned()), "duplicate entry: {name}");
    }
    let mut different = BTreeMap::new();
    for cases in list["differences"].as_table().unwrap().values() {
        for (name, mismatch) in cases.as_table().unwrap() {
            let mismatch = mismatch.clone().try_into().unwrap();
            let again = different.insert(name.clone(), mismatch).is_some();
            assert!(!again && !passing.contains(name), "duplicate entry: {name}");
        }
    }
    Listed { passing, different }
}

#[test]
fn the_passing_cases_list_has_unique_names() {
    let Listed { passing, .. } = listed_cases(LIST);
    assert!(!passing.is_empty(), "passing_cases.toml is empty");
}

/// TST-15: a case that the target refuses cannot pass, so none is listed. This needs no
/// Cargo. Whether a case that is written passes, only `core_cases_that_pass` can say.
#[test]
fn the_passing_cases_are_written() {
    let limits = hgl_parser::Limits::default();
    let stack = limits.stack_size().max(hgl_analyser::stack_size(limits));
    let directory = tempfile::tempdir().unwrap();
    let keep = directory.path();
    let cases: BTreeMap<String, Action> = std::thread::scope(|scope| {
        let workers = PACKS.map(|pack| {
            let work = move || write_pack(pack, &pack_arguments(pack, keep)).1;
            let thread = std::thread::Builder::new().stack_size(stack);
            thread.spawn_scoped(scope, work).unwrap()
        });
        let cases = workers.into_iter().flat_map(|worker| {
            let cases = worker.join();
            cases.unwrap_or_else(|failure| std::panic::resume_unwind(failure))
        });
        cases.map(|case| (case.identity, case.action)).collect()
    });
    let Listed { passing, .. } = listed_cases(LIST);
    let problems = passing.iter().filter_map(|name| match cases.get(name) {
        Some(Action::Run(_)) => None,
        Some(Action::Checked(outcome)) => {
            let why = outcome.reason().unwrap_or("it is not run");
            Some(format!("listed, and refused: {name}: {why}"))
        }
        None => Some(format!("listed, and no such case: {name}")),
    });
    let problems: Vec<_> = problems.collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// TIME-7. A case listed with its mismatch passes the check with that one alone, and the
/// report says what else became of it.
#[test]
fn a_listed_difference_excuses_its_own_mismatch_alone() {
    let listed = listed_cases(
        r#"
passing = ["m::kept"]
[differences."core#1"]
"m::whole" = { at = "1us", actual = "nothing", expected = '{"a": 1}' }
"#,
    );
    let problems = |outcome: CaseOutcome| {
        let cases = vec![
            ("m::kept".to_owned(), CaseOutcome::Passed),
            ("m::whole".to_owned(), outcome),
        ];
        judged(vec![("pack", cases)], &listed).1
    };
    let differs = |at: &str, seen: &str, expected: &str| {
        CaseOutcome::Difference(format!(
            "m.hgl:3:5: the traces differ at {at} from the start: the eval has {seen}, and \
             the trace written out has {expected}"
        ))
    };
    let whole = r#"{"a": 1}"#;
    assert!(problems(differs("1us", "nothing", whole)).is_empty());
    for other in [
        // The first publication is missing, or the last.
        differs("0s", "nothing", whole),
        differs("2us", "nothing", whole),
        // A change, also of another key.
        differs("1us", "delta<dict<str, i64>>()", whole),
        differs("1us", r#"delta<dict<str, i64>>(updated: {"b": 1})"#, whole),
        differs("1us", r#"{"a": 2}"#, whole),
        differs("1us", "nothing", r#"{"a": 2}"#),
        CaseOutcome::Failed("it broke".into()),
    ] {
        let detail = other.reason().unwrap().to_owned();
        assert_eq!(problems(other), [format!("failed m::whole: {detail}")]);
    }
    assert_eq!(
        problems(CaseOutcome::NotRun("no `map` yet".into())),
        ["no longer runs: m::whole: no `map` yet"]
    );
    assert_eq!(
        problems(CaseOutcome::Passed),
        ["its trace no longer differs, list it under `passing` in passing_cases.toml: m::whole"]
    );
    let gone = vec![("m::kept".to_owned(), CaseOutcome::Passed)];
    assert_eq!(
        judged(vec![("pack", gone)], &listed).1,
        ["no longer runs: m::whole: no such case"]
    );
}

/// TST-15: a failed case fails the check, but for one listed with the issue that corrects
/// its trace in core. For cases not run, only the loss of a previous pass fails it. Reasons
/// can change with a core pin.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn core_cases_that_pass() {
    // The CLI gives the parser and analyser more stack than a test thread has.
    let limits = hgl_parser::Limits::default();
    let stack = limits.stack_size().max(hgl_analyser::stack_size(limits));
    // Without an explicit budget, libtest may have just one thread.
    let _alone = alone();
    let budget = test_threads().map_or(1, NonZeroUsize::get);
    let mut ran = Vec::new();
    for packs in PACKS.chunks(budget) {
        // The scope waits for every worker even if a later spawn fails.
        std::thread::scope(|scope| {
            let mut workers = Vec::new();
            for (index, &pack) in packs.iter().enumerate() {
                // Each pack builds before it launches tests. Give the first
                // packs one extra job each for the remainder of the division.
                let extra = usize::from(index < budget % packs.len());
                let jobs = NonZeroUsize::new(budget / packs.len() + extra).unwrap();
                let worker = std::thread::Builder::new()
                    .stack_size(stack)
                    .spawn_scoped(scope, move || run_pack(pack, jobs))
                    .unwrap();
                workers.push((pack, worker));
            }
            ran.extend(
                workers
                    .into_iter()
                    .map(|(pack, worker)| (pack, worker.join())),
            );
        });
    }
    // Keep the original failure and the names it reported.
    let cases = ran.into_iter().map(|(pack, ran)| {
        let cases = ran.unwrap_or_else(|failure| std::panic::resume_unwind(failure));
        (pack, cases)
    });
    check_packs(cases.collect());
}

/// The outcome of each case of a pack, by the pack's name.
type Ran<'a> = Vec<(&'a str, Vec<(String, CaseOutcome)>)>;

/// Holds the outcomes of each pack to the list of the cases that pass.
fn check_packs(packs: Ran<'_>) {
    let (table, problems, unlisted) = judged(packs, &listed_cases(LIST));
    // The builder captures println! for passing tests. Write directly to stdout.
    write!(std::io::stdout().lock(), "\n{table}").unwrap();
    if let Some(path) = std::env::var_os("HGL_COUNT_FILE") {
        fs::write(path, &table).unwrap();
    }
    let unlisted: Vec<_> = unlisted.iter().map(String::as_str).collect();
    if let Some(text) = failure(&problems, &unlisted) {
        panic!("{text}");
    }
}

/// The counts of the packs, and where their outcomes are not what the list has:
/// problems, then passes that neither part of the list names.
fn judged(packs: Ran<'_>, listed: &Listed) -> (String, Vec<String>, Vec<String>) {
    let mut passed = BTreeSet::new();
    // The listed differences that failed, as listed or in another way.
    let mut failures = BTreeSet::new();
    let mut problems = Vec::new();
    let mut reasons = BTreeMap::<String, usize>::new();
    // Why each case was not run, for the report of one that is lost.
    let mut skips = BTreeMap::<String, String>::new();
    let mut table = format!(
        "{:32} {:>6} {:>6} {:>7} {:>5}\n",
        "hgl-rust", "passed", "failed", "not run", "total"
    );
    for (pack, cases) in packs {
        let total = cases.len();
        let (mut passes, mut failed, mut skipped) = (0, 0, 0);
        for (name, outcome) in cases {
            match outcome {
                CaseOutcome::Passed => {
                    passes += 1;
                    assert!(passed.insert(name.clone()), "duplicate pass: {name}");
                }
                CaseOutcome::Difference(detail)
                    if listed
                        .different
                        .get(&name)
                        .is_some_and(|mismatch| mismatch.is_reported_by(&detail)) =>
                {
                    failed += 1;
                    failures.insert(name);
                }
                CaseOutcome::Failed(detail)
                | CaseOutcome::Missing(detail)
                | CaseOutcome::Difference(detail) => {
                    failed += 1;
                    problems.push(format!("failed {name}: {detail}"));
                    failures.insert(name);
                }
                CaseOutcome::NotRun(detail)
                | CaseOutcome::Unsupported {
                    details: detail, ..
                } => {
                    skipped += 1;
                    *reasons.entry(detail.clone()).or_default() += 1;
                    skips.insert(name, detail);
                }
            }
        }
        writeln!(
            table,
            "{pack:32} {passes:6} {failed:6} {skipped:7} {total:5}"
        )
        .unwrap();
    }
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    writeln!(table, "\nNot run").unwrap();
    for (reason, count) in reasons {
        writeln!(table, "{count:5}  {reason}").unwrap();
    }

    for name in listed.different.keys() {
        if passed.contains(name) {
            problems.push(format!(
                "its trace no longer differs, list it under `passing` in passing_cases.toml: {name}"
            ));
        } else if !failures.contains(name) {
            // Taken off the list, its loss would go unseen.
            let why = skips.get(name).map_or("no such case", String::as_str);
            problems.push(format!("no longer runs: {name}: {why}"));
        }
    }
    for name in listed.passing.difference(&passed) {
        let why = skips
            .get(name)
            .map_or("no such case, or it failed", String::as_str);
        problems.push(format!("no longer passes: {name}: {why}"));
    }
    let unlisted = passed
        .difference(&listed.passing)
        .filter(|name| !listed.different.contains_key(*name))
        .cloned()
        .collect();
    (table, problems, unlisted)
}

/// What the check says where there is a problem, or a pass that the list
/// lacks. Each such pass is a line of the list, for the author to paste (#5510).
fn failure(problems: &[String], unlisted: &[&str]) -> Option<String> {
    let mut text = problems.join("\n");
    if !unlisted.is_empty() {
        text.push_str(if problems.is_empty() {
            "Only the list is missing: each listed pass still passes, and these new passes are all \
             that it lacks."
        } else {
            "\n\nThere are new passes too."
        });
        text.push_str(
            " Add these lines to `passing` in runtime/rust/ci/passing_cases.toml, \
             each at its alphabetical place:\n",
        );
        for &name in unlisted {
            writeln!(text, "    {},", toml::Value::from(name)).unwrap();
        }
    }
    (!text.is_empty()).then_some(text)
}

#[test]
fn a_new_pass_is_given_as_a_line_of_the_list() {
    assert_eq!(failure(&[], &[]), None);
    let text = failure(&[], &["a.b::one", "a.b::two#example-1"]).unwrap();
    let (said, lines) = text.split_once('\n').unwrap();
    assert!(said.starts_with("Only the list is missing"), "{said}");
    assert_eq!(lines, "    \"a.b::one\",\n    \"a.b::two#example-1\",\n");
    // Pasted into the file, they are its entries.
    let list: toml::Table = format!("passing = [\n{lines}]").parse().unwrap();
    assert_eq!(list["passing"].as_array().unwrap().len(), 2);

    let problems = ["failed a.b::three: why".to_owned()];
    assert_eq!(failure(&problems, &[]).unwrap(), problems[0]);
    let both = failure(&problems, &["a.b::one"]).unwrap();
    assert!(both.starts_with(&problems[0]), "{both}");
    assert!(both.ends_with("\n    \"a.b::one\",\n"), "{both}");
    assert!(!both.contains("Only the list"), "{both}");

    let listed = listed_cases(
        r#"
passing = ["m::kept"]
[differences."core#1"]
"m::whole" = { at = "1us", actual = "nothing", expected = '{"a": 1}' }
"#,
    );
    let cases = vec![
        ("m::kept".to_owned(), CaseOutcome::Passed),
        ("m::whole".to_owned(), CaseOutcome::Passed),
        ("m::fresh".to_owned(), CaseOutcome::Passed),
    ];
    let (_, problems, unlisted) = judged(vec![("pack", cases)], &listed);
    assert_eq!(
        problems,
        ["its trace no longer differs, list it under `passing` in passing_cases.toml: m::whole"]
    );
    assert_eq!(unlisted, ["m::fresh"]);
}
