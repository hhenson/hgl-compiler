//! The tests of core's own modules: its documentation examples, where core's source is
//! given (SDOC-9, TST-14, UNIT-11). The driver's `core_cases_that_pass` runs them.

use super::*;

/// A part of core with examples. One can run, one calls a function of core that is not
/// written, one declares such a function itself, and nothing calls `unused`.
const PROBE: &str = "module core part probe
/**
Adds one.

Examples:
    ~~~hgl
    fn raised(x: i64) -> i64 => probe_next(x)
    assert eval raised([1]) == [2]
    ~~~

    ~~~hgl
    assert true
    assert eval probe_held([1]) == [1]
    ~~~

    ~~~hgl
    fn own(x: i64) -> i64 {
        state seen: any = 1
        when { return x }
    }
    assert eval own([1]) == [1]
    ~~~
*/
export const fn probe_next(x: i64) -> i64 => x + 1
export fn probe_held(x: i64) -> i64 {
    state seen: any = 1
    when { return x }
}
export fn unused(x: i64) -> i64 {
    state seen: any = 1
    when { return x }
}
";

/// The text of core's crate, where one is written.
fn core_text(output: &Output) -> Option<&str> {
    let mut files = output.files.iter();
    let file = files.find(|file| file.path == "crates/core_/src/lib.rs")?;
    Some(&file.text)
}

/// SDOC-9, UNIT-11: each example is a test of core. A refusal in core stands at the call
/// of the example, and one in the example where it is. The function of core that nothing
/// calls is neither written nor reported.
#[test]
fn an_example_of_core_runs_or_says_why_not() {
    let (output, said) = written(&[("probe.hgl", PROBE)]);
    assert_eq!(
        said,
        ["18: the `state` cell `seen`", "13: the `state` cell `seen`"]
    );
    let tests: Vec<_> = output
        .tests
        .iter()
        .map(|test| (test.identity(), test.blocked.is_some()))
        .collect();
    let name = |position| format!("core::probe_next#example-{position}");
    assert_eq!(tests, [(name(1), false), (name(2), true), (name(3), true)]);
    let core = core_text(&output).unwrap();
    for part in [
        "pub mod tests {",
        "fn example_0(",
        "fn raised(",
        "fn probe_next(",
    ] {
        assert!(core.contains(part), "{part}\n{core}");
    }
    for part in [
        "example_1(",
        "example_2(",
        "fn probe_held(",
        "fn own(",
        "fn unused(",
    ] {
        assert!(!core.contains(part), "{part}\n{core}");
    }
    let main = output.files.last().unwrap();
    assert!(
        main.text.contains("::core_::tests::example_0"),
        "{}",
        main.text
    );
}

/// UNIT-11: core's crate is written once, with what its tests and what the other modules
/// reach, and the other modules are as they are without core's tests.
#[test]
fn core_is_written_once_for_its_tests_and_its_users() {
    let user = (
        "m.hgl",
        "module m\nfn twice(x: i64) -> i64 => probe_twice(x)\ntest t { assert eval twice([1]) == [2] }\n",
    );
    let twice = "export const fn probe_twice(x: i64) -> i64 => x + x\n";
    let given = format!("{PROBE}{twice}");
    let (output, _) = written(&[("probe.hgl", &given), user]);
    let core = core_text(&output).unwrap();
    for part in ["fn probe_next(", "fn probe_twice(", "fn example_0("] {
        assert!(core.contains(part), "{part}\n{core}");
    }
    let crates = output.crates.iter().filter(|made| made.name == "core_");
    assert_eq!(crates.count(), 1);

    let plain = format!("module core part probe\n{twice}");
    let (without, said) = written(&[("probe.hgl", &plain), user]);
    assert!(said.is_empty(), "{said:?}");
    let tests: Vec<_> = without.tests.iter().map(crate::Test::identity).collect();
    assert_eq!(tests, ["m::t"]);
    let core = core_text(&without).unwrap();
    assert!(!core.contains("mod tests"), "{core}");
    assert!(!core.contains("fn probe_next("), "{core}");
    let m = |output: &Output| {
        let mut files = output.files.iter();
        files
            .find(|file| file.path == "crates/m/src/lib.rs")
            .cloned()
    };
    assert!(m(&output).is_some());
    assert_eq!(m(&output), m(&without));
}

/// UNIT-11, TST-14: all that is written for an ordinary program that reaches a function of
/// bundled core. It is put together here as it was before core's tests were written: the
/// module, then core's crate of that one function with no test, and then the `main`.
#[test]
fn an_ordinary_program_writes_only_what_it_reaches_of_core() {
    let source = "module m
fn kept(x: i64) -> i64 {
    null_sink(x)
    return x
}
test t { assert eval kept([1]) == [1] }
";
    lowered(&[("m.hgl", source)], |lowered| {
        let names = ProgramNames::of(lowered);
        let core = names.core.unwrap();
        let m = lowered.program.module_index("m").unwrap();
        let (own, prelude) = (pieces(lowered, &names, m), pieces(lowered, &names, core));
        assert!(prelude.tests.is_empty());
        let graphs: Vec<_> = own
            .functions()
            .filter(|piece| !piece.text.is_empty())
            .collect();
        let tests: Vec<_> = own.tests.iter().collect();
        let reached: Vec<_> = prelude
            .functions()
            .filter(|piece| piece.text.contains("pub fn null_sink_i64("))
            .collect();
        assert_eq!((graphs.len(), tests.len(), reached.len()), (1, 1, 1));
        let run = (
            "m::t".to_owned(),
            names.crates[m].clone(),
            tests[0].function.clone(),
        );
        let (files, crates): (Vec<_>, Vec<_>) = [
            krate(lowered, &names, m, &graphs, &tests),
            krate(lowered, &names, core, &reached, &[]),
            main(&[run]),
        ]
        .into_iter()
        .unzip();

        let mut diagnostics = Diagnostics::new();
        let output = transpile(lowered, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{:?}", diagnostics.as_slice());
        assert_eq!(output.files, files);
        assert_eq!(output.crates, crates);
        let tests: Vec<_> = output.tests.iter().map(crate::Test::identity).collect();
        assert_eq!(tests, ["m::t"]);
    });
}

/// SDOC-9, UNIT-14, TST-15: where each application has its own view, core's examples are
/// in the inventory, in a crate and in the test host once.
#[test]
fn two_applications_have_the_tests_of_core_once() {
    let [z, p, q] = two_applications();
    let (output, _) = written(&[
        ("probe.hgl", PROBE),
        ("z.hgl", &z),
        ("p.hgl", &p),
        ("q.hgl", &q),
    ]);
    let tests: Vec<_> = output.tests.iter().map(crate::Test::identity).collect();
    assert_eq!(
        tests,
        [
            "core::probe_next#example-1",
            "core::probe_next#example-2",
            "core::probe_next#example-3",
            "p::own",
            "q::own",
            "z::shared"
        ]
    );
    let with = |part: &str| {
        let files = output.files.iter();
        files
            .map(|file| file.text.matches(part).count())
            .sum::<usize>()
    };
    assert_eq!(with("fn example_0("), 1);
    assert_eq!(with("name: \"core::probe_next#example-1\""), 1);
    assert_eq!(with("::tests::example_0,"), 1);
}

/// SDOC-9, TST-14: with core's own source given, every example of it is among the tests,
/// and each that cannot run names a form in core's source. With core supplied there is none.
#[test]
fn every_example_of_core_is_a_test_where_its_source_is_given() {
    // Core with its examples takes more stack than a test thread has.
    let limits = Limits::default();
    let stack = limits.stack_size().max(hgl_analyser::stack_size(limits));
    let work = || {
        let files = &hgl_analyser::CORE_FILES;
        let (program, _) = analysed_with(files, false).unwrap_or_else(|said| panic!("{said}"));
        let core = &program.modules[program.core().unwrap()];
        assert!(core.tests.iter().any(|test| test.documentation_example));
        let mut diagnostics = Diagnostics::new();
        let limits = hgl_lower::Limits::default();
        let lowered = hgl_lower::Lowered::of(&program, &limits, &mut diagnostics);
        let output = transpile(&lowered, &mut diagnostics);
        let names = output.tests.iter().map(|test| &test.name);
        assert!(names.eq(core.tests.iter().map(|test| &test.name)));
        for test in &output.tests {
            if let Some(reason) = &test.blocked {
                assert!(program.line_of(reason.primary).is_some(), "{}", test.name);
            }
        }
        assert!(output.tests.iter().any(|test| test.blocked.is_none()));
    };
    let thread = std::thread::Builder::new().stack_size(stack);
    thread.spawn(work).unwrap().join().unwrap();

    let (output, _) = written(&[("m.hgl", "module m\ntest t { assert true }\n")]);
    let tests: Vec<_> = output.tests.iter().map(crate::Test::identity).collect();
    assert_eq!(tests, ["m::t"]);
    assert_eq!(core_text(&output), None);
}
