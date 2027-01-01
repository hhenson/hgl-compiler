//! A rejection case is judged by its errors (TST-13), so the runner asks
//! the analyser for those alone. These tests hold them against the errors
//! of the full check of the same case.

use hgl_analyser::{analyse_for_rejections, analyse_with};
use hgl_diagnostics::{Diagnostic, Diagnostics};
use hgl_inputs::source::{Parsed, ProgramSources, parse_sources};
use hgl_inputs::tree::SourcePath;
use hgl_parser::Limits;

use super::{Discovery, Restored, errors};

const TIE: &str = "operator.candidates_tie";

/// What the two checks of one case reported.
struct Compared {
    identity: String,
    errors: Vec<String>,
    /// The tie warnings of the full check, and of the check for errors.
    ties: [usize; 2],
    /// Whether the check for errors left no body unread, at once or in a
    /// second reading.
    whole: bool,
}

/// Checks every case of `parsed` both ways, on `threads` threads, and
/// fails where the errors or their order differ.
fn compare(parsed: &Parsed, threads: usize) -> Vec<Compared> {
    let discovery = Discovery::of(&parsed.sources, &parsed.files, &parsed.diagnostics);
    assert!(discovery.problems.is_empty(), "{:?}", discovery.problems);
    let mut surviving = discovery.surviving_front_end.clone();
    let files = discovery.without(&parsed.files, None);
    let (_, checks) = analyse_for_rejections(&files, &parsed.kept, &mut surviving);
    assert!(!surviving.has_errors(), "{surviving:?}");

    // The threads share the source map and the kept core, and not the
    // parsed files.
    let (sources, kept) = (&parsed.sources, &parsed.kept);
    let judge = |owner, case: &Restored<'_>, front_end: Diagnostics| {
        let mut found = front_end.clone();
        let whole = case.errors(&mut found);
        // The reference: every diagnostic, by the analyser's public checks.
        let mut full = front_end;
        match case {
            Restored::File(_, files) => {
                analyse_with(files, kept, &mut full);
            }
            Restored::Item(checks, at) => checks.check(*at, &mut full),
        }
        let identity = discovery.identity(sources, owner);
        let expected: Vec<&Diagnostic> = errors(&full).collect();
        let actual: Vec<&Diagnostic> = errors(&found).collect();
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
            ties: [ties(&full), ties(&found)],
            whole,
        }
    };
    discovery.each_case(&parsed.files, &discovery.owning, &checks, threads, &judge)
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

/// TST-13, TST-18, GEN-6h: cases that bring a tie with their error, in a
/// declaration, a test and a file that is itself the case, and cases that
/// bring none.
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
        // TST-18: the annotated `module` line makes the whole file the case.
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

/// Fails unless each case of `program` has an error, the same both ways.
fn compare_cases(program: &Parsed, count: usize) {
    let cases = compare(program, 2);
    assert_eq!(cases.len(), count);
    for case in cases {
        assert!(!case.errors.is_empty(), "{} has no error", case.identity);
    }
}

/// TST-13: an item is the cause of an error in a surviving body, which the
/// check for errors must read: a name it takes from core (UNIT-12), a second
/// candidate (GEN-5), a store key's other type (TIME-12), and each of these
/// where a test or another function is between them.
#[test]
fn a_case_keeps_the_errors_it_causes_in_surviving_bodies() {
    on_analyser_stack(|| compare_cases(&parsed(&SURVIVING_BODIES), 5));
}

const SURVIVING_BODIES: [(&str, &str); 2] = [
    (
        "cases.hgl",
        concat!(
            "module cases\n",
            "export operator sized(x: i64) -> i64\n",
            "impl const fn sized(x: i64) -> i64 => x\n",
            "const fn calls(x: i64) -> i64 => sized(x)\n",
            "test through { assert calls(1) == 1 }\n",
            "const fn counted(xs: list<i64>) -> i64 => len(xs)\n",
            "fn stored(x: i64) -> i64 {\n",
            "    inject global_state\n",
            "    when {\n",
            "        put(global_state, \"count\", x)\n",
            "        return x\n",
            "    }\n",
            "}\n",
            // `calls`, and the module beside this one, have two to select.
            "# expect-error(operator, \"operator.ambiguous\")\n",
            "impl const fn sized(x: i64) -> i64 => x + 1\n",
            // `counted` calls this one.
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn len(x: i64) -> i64 => x\n",
            "fn stored_text(x: str) -> str {\n",
            "    inject global_state\n",
            "    when {\n",
            "        # expect-error(injectable, \"store.key_type\")\n",
            "        put(global_state, \"count\", x)\n",
            "        return x\n",
            "    }\n",
            "}\n",
            // TST-1: the module's other tests see the candidate.
            "test second {\n",
            "    # expect-error(operator, \"operator.ambiguous\")\n",
            "    impl const fn sized(x: i64) -> i64 => x + 2\n",
            "    assert calls(1) == 1\n",
            "}\n",
            "test apart {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    let text: str = calls(1)\n",
            "    assert text == \"\"\n",
            "}\n",
        ),
    ),
    (
        "other.hgl",
        concat!(
            "module other\n",
            "use cases::{sized}\n",
            "const fn also(x: i64) -> i64 => sized(x)\n",
        ),
    ),
];

/// Checks every case of `program` both ways, and gives the errors of each,
/// with whether it was read whole, in the order of the cases' names.
fn read_whole(program: &[(&str, &str)]) -> Vec<(String, bool)> {
    let mut cases = compare(&parsed(program), 2);
    cases.sort_by(|a, b| a.identity.cmp(&b.identity));
    let told = cases.iter().map(|case| (case.errors.join(" "), case.whole));
    told.collect()
}

/// GEN-39d.1: an import that nothing names makes a surviving test cover the
/// private struct of the module it leads to.
#[test]
fn a_restored_import_adds_to_the_structs_a_surviving_test_covers() {
    on_analyser_stack(|| {
        let told = read_whole(&[
            (
                "base.hgl",
                concat!(
                    "module base\n",
                    "export abstract struct Item { id: str }\n",
                    "export struct Visible : Item {}\n",
                    "export dispatch describe(x: atomic<Item>) -> str\n",
                    "impl fn describe(x: atomic<Visible>) -> str => x.id\n",
                ),
            ),
            (
                "hidden.hgl",
                "module hidden\nuse base::{Item}\nstruct Hidden : Item {}\n",
            ),
            (
                "user.hgl",
                concat!(
                    "module user\n",
                    "use base::{Visible, describe}\n",
                    "# expect-error(operator, \"impl.missing\")\n",
                    "use hidden as unused\n",
                    "test covered {\n",
                    "    assert eval describe(x: [Visible(id: \"a\")]) == [\"a\"]\n",
                    "}\n",
                ),
            ),
        ]);
        assert_eq!(told, [("impl.missing".to_string(), true)]);
    });
}

/// TIME-12, UNIT-14: `base` is 3 in one application and 21 in the other, so a
/// key's types are 3 and 21 in the surviving source and 21 and 3 in the item:
/// the same two over both programs, and a conflict in each.
#[test]
fn a_store_keys_types_are_compared_within_each_application() {
    on_analyser_stack(compare_two_applications);
}

fn compare_two_applications() {
    let application = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o}}\n\
             impl const fn o(x: i64) -> i64 => x * {by}\n\
             fn g() -> i64 => 1\neval g()\n"
        )
    };
    let reads = |name: &str, size: &str| {
        format!(
            "fn {name}() -> i64 {{\n    inject global_state\n    when {{\n        \
             let xs = get<list<i64, {size}>>(global_state, \"xs\")\n        \
             return xs[0]\n    }}\n}}\n"
        )
    };
    let lib = format!(
        "module lib\nexport operator o(x: i64) -> i64\n\
         const fn via(x: i64) -> i64 => o(x)\nconst base: i64 = via(3)\n\
         {}\
         # expect-error(injectable, \"store.key_type\")\n{}\
         # expect-error(type, \"type.mismatch\")\nconst fn wrong() -> i64 => true\n",
        reads("kept", "base"),
        reads("other", "24 - base"),
    );
    let (p, q) = (application("p", 1), application("q", 7));
    let told = read_whole(&[("lib.hgl", &lib), ("p.hgl", &p), ("q.hgl", &q)]);
    // The second case uses no key, so both applications leave `kept` unread.
    let [(key, true), (mismatch, false)] = told.as_slice() else {
        panic!("{told:?}");
    };
    assert!(key.contains("store.key_type"), "{key}");
    assert!(mismatch.contains("type.mismatch"), "{mismatch}");
}

/// TST-13, TST-18: every rejection case of the cheat sheet, which are of many
/// kinds: functions, constants, tests, imports, candidates, statements of an
/// application and whole files. It prints the cases that are read whole, and
/// most must not be: that is what keeps `hgl check` of the sheet fast.
#[cfg_attr(
    not(all(feature = "nightly", target_os = "linux")),
    ignore = "nightly: slow analysis"
)]
#[test]
fn the_errors_of_the_cheat_sheets_cases_are_those_of_their_full_checks() {
    on_analyser_stack(|| {
        let sheet = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../docs/cheat-sheet");
        let inputs = ProgramSources::read(&[SourcePath::given(sheet)]);
        let inputs = inputs.expect("the sheet's sources are read");
        let program = parse_sources(&inputs, Limits::DEFAULT, None, true);
        let cases = compare(&program.expect("the sheet is parsed"), 2);
        assert!(cases.len() > 90, "{} cases", cases.len());
        let whole = cases.iter().filter(|case| case.whole);
        let whole: Vec<&str> = whole.map(|case| case.identity.as_str()).collect();
        let told = format!(
            "{} of {} cases are read whole: {whole:#?}",
            whole.len(),
            cases.len()
        );
        eprintln!("{told}");
        assert!(whole.len() * 4 < cases.len(), "{told}");
    });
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
