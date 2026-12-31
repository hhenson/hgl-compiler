//! A rejection case is judged by its errors (TST-13), so the runner asks
//! the analyser for those alone. These tests hold them against the errors
//! of the full check of the same case.

use std::sync::atomic::{AtomicUsize, Ordering};

use hgl_analyser::{analyse, analyse_errors, analyse_for_rejections};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location};
use hgl_driver::source::{Parsed, ProgramSources, parse_sources};
use hgl_driver::tree::SourcePath;
use hgl_parser::Limits;

use super::{Discovery, errors, on_threads};

const TIE: &str = "operator.candidates_tie";

/// What the two checks of one case reported.
struct Compared {
    identity: String,
    errors: Vec<String>,
    /// The tie warnings of the full check, and of the check for errors.
    ties: [usize; 2],
}

/// Checks every case of `parsed` both ways, on `threads` threads, and
/// fails where the errors or their order differ.
fn compare(parsed: &Parsed, threads: usize) -> Vec<Compared> {
    let discovery = Discovery::of(&parsed.sources, &parsed.files, &parsed.diagnostics);
    assert!(discovery.problems.is_empty(), "{:?}", discovery.problems);
    let mut surviving = discovery.surviving_front_end.clone();
    let files = discovery.without(&parsed.files, None);
    let (_, checks) = analyse_for_rejections(&files, &mut surviving);
    assert!(!surviving.has_errors(), "{surviving:?}");

    // The threads share the source map, and not the parsed files.
    let sources = &parsed.sources;
    let judge = |owner: usize, full: &Diagnostics, found: &Diagnostics| {
        let identity = discovery.identity(sources, owner);
        let expected: Vec<&Diagnostic> = errors(full).collect();
        let actual: Vec<&Diagnostic> = errors(found).collect();
        assert_eq!(actual, expected, "{identity}");
        let ties = |reported: &Diagnostics| {
            let all = reported.as_slice().iter();
            all.filter(|report| report.code.as_str() == TIE).count()
        };
        Compared {
            identity,
            errors: expected
                .iter()
                .map(|error| error.code.as_str().to_string())
                .collect(),
            ties: [ties(full), ties(found)],
        }
    };
    // As in `check_cases`: a file owner is analysed on this thread, and the
    // threads share the other cases.
    let (whole_files, items): (Vec<usize>, Vec<usize>) = discovery
        .owning
        .iter()
        .partition(|&&owner| discovery.candidates[owner].whole_file);
    let mut done = Vec::new();
    for owner in whole_files {
        let files = discovery.without(&parsed.files, Some(owner));
        let mut full = discovery.front_end_of[owner].clone();
        let mut found = full.clone();
        analyse(&files, &mut full);
        analyse_errors(&files, &mut found);
        done.push(judge(owner, &full, &found));
    }
    let next = AtomicUsize::new(0);
    done.extend(on_threads(threads, discovery.stack, &|| {
        let mut done = Vec::new();
        while let Some(&owner) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            let candidate = &discovery.candidates[owner];
            let at = Location::new(candidate.file, candidate.span);
            let mut full = discovery.front_end_of[owner].clone();
            let mut found = full.clone();
            checks.check(at, &mut full);
            checks.check_errors(at, &mut found);
            done.push(judge(owner, &full, &found));
        }
        done
    }));
    done
}

/// Runs `test` on a stack that holds an analysis of core: a test's own
/// thread has less.
fn on_analyser_stack(test: fn()) {
    let stack = hgl_analyser::stack_size(Limits::DEFAULT);
    let thread = std::thread::Builder::new().stack_size(stack).spawn(test);
    let ended = thread.expect("the thread starts").join();
    ended.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

/// Parses `files` with the bundled core.
fn parsed(files: &[(&str, &str)]) -> Parsed {
    let inputs = ProgramSources {
        files: files
            .iter()
            .map(|(name, text)| ((*name).to_string(), text.as_bytes().to_vec()))
            .collect(),
        trees: Default::default(),
    };
    parse_sources(&inputs, Limits::DEFAULT, None, true).expect("the sources are read")
}

/// TST-13, GEN-6h: cases that bring a tie with their error, in a
/// declaration, a test and a file of their own, and cases that bring none.
#[test]
fn the_errors_of_a_case_are_those_of_its_full_check() {
    on_analyser_stack(compare_the_sample);
}

fn compare_the_sample() {
    let program = parsed(&[
        (
            "cases.hgl",
            concat!(
                "module cases\n",
                "operator amb<A, B>(a: A, b: B) -> i64\n",
                "impl const fn amb<B>(a: i64, b: B) -> i64 => 1\n",
                // Ties with the candidate above, and its body is wrong.
                "# expect-error(type, \"type.mismatch\")\n",
                "impl const fn amb<A>(a: A, b: i64) -> i64 => true\n",
                // The two candidates tie, and the second with the first above.
                "test tied {\n",
                "    impl const fn amb<B>(a: str, b: B) -> i64 => 2\n",
                "    impl const fn amb<A>(a: A, b: str) -> i64 => 3\n",
                "    # expect-error(operator, \"operator.ambiguous\")\n",
                "    assert amb(\"a\", \"b\") == 2\n",
                "}\n",
                "# expect-error(name, \"name.unknown\")\n",
                "const fn lost() -> i64 => missing\n",
                // Two errors, whose order is compared too.
                "const fn twice() -> i64 {\n",
                "    # expect-error(name, \"name.unknown\")\n",
                "    let first = missing\n",
                "    # expect-error(type, \"type.mismatch\")\n",
                "    return true\n",
                "}\n",
            ),
        ),
        (
            "extra.hgl",
            concat!(
                "# expect-error(module, \"module.duplicate_part\")\n",
                "module other part same\n",
                "operator both<A, B>(a: A, b: B) -> i64\n",
                "impl const fn both<B>(a: i64, b: B) -> i64 => 1\n",
                "impl const fn both<A>(a: A, b: i64) -> i64 => 2\n",
            ),
        ),
        ("other.hgl", "module other part same\n"),
    ]);
    let mut cases = compare(&program, 2);
    cases.sort_by(|a, b| a.identity.cmp(&b.identity));
    let told: Vec<String> = cases
        .iter()
        .map(|case| {
            format!(
                "{}: {}, ties {:?}",
                case.identity,
                case.errors.join(" "),
                case.ties
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            "cases.hgl:13 const fn lost: name.unknown, ties [0, 0]",
            "cases.hgl:14 const fn twice: name.unknown type.mismatch, ties [0, 0]",
            "cases.hgl:5 impl fn amb: type.mismatch, ties [2, 0]",
            "cases::tied: operator.ambiguous, ties [3, 0]",
            "extra.hgl:2 module other part same: module.duplicate_part, ties [2, 0]",
        ]
    );
}

/// TST-13: every rejection case of core's conformance tree, beside core as
/// source, which is how core's own checks run them. It takes hours of
/// processor time and compares nothing of the platform, so it runs on Linux
/// alone: a Mac can give the step as few as two threads.
#[cfg_attr(
    not(all(feature = "nightly", target_os = "linux")),
    ignore = "nightly: slow analysis"
)]
#[test]
fn the_errors_of_cores_conformance_cases_are_those_of_their_full_checks() {
    on_analyser_stack(compare_cores_conformance_tree);
}

fn compare_cores_conformance_tree() {
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core");
    let roots = ["hgl", "tests/conformance"].map(|root| SourcePath::given(core.join(root)));
    let inputs = ProgramSources::read(&roots).expect("core's sources are read");
    let program = parse_sources(&inputs, Limits::DEFAULT, None, true).expect("core is parsed");
    assert_eq!(program.supplied, 0, "core is among the sources");
    // The test runner's own limit of threads, as in `shared_core.rs`.
    let threads = std::env::var("RUST_TEST_THREADS")
        .ok()
        .and_then(|threads| threads.parse().ok())
        .unwrap_or(2);
    let cases = compare(&program, threads);
    eprintln!("compared {} cases", cases.len());
    assert!(cases.len() > 700, "{} cases", cases.len());
}
