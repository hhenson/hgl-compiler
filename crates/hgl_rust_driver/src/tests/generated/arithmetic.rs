//! Lifted calls of core's native arithmetic (FN-6), compiled and run.
//!
//! The HGL of `tests/goldens/arithmetic` is the program, and `hgraph.txt` beside it is
//! hgraph's record of it, made as that of the traces is. `counts.rs` there is a `main`
//! that takes the place of the generated one.

use super::*;

fn goldens() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/arithmetic")
}

fn read(path: &str) -> String {
    fs::read_to_string(goldens().join(path)).unwrap()
}

/// What the target writes for the program.
fn transpiled_program() -> Output {
    let limits = Limits::default();
    let roots = [SourcePath::given(goldens().join("hgl"))];
    let inputs = ProgramSources::read(&roots).ok().unwrap();
    let parsed = parse_sources(&inputs, limits, None, true).ok().unwrap();
    let prepared = hgl_runner::prepare_all(
        &parsed.sources,
        &parsed.files,
        &parsed.diagnostics,
        &Selection::default(),
    );
    let mut diagnostics = Diagnostics::new();
    let output = transpiled(&prepared.program.unwrap(), &mut diagnostics);
    assert!(!diagnostics.has_errors());
    output
}

/// FN-3, FN-6, FN-11, NUM-1 to NUM-3 and NUM-12: every call publishes and fails as on
/// hgraph, and at the same times. A failure is reported with its code, at the line of
/// the operation, and names the candidate (ERR-17). Nothing is warned of.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_record_of_the_arithmetic_is_hgraphs() {
    let directory = scratch();
    let files = ["arithmetic.hgl", "reals.hgl"].map(|name| (name, read(&format!("hgl/{name}"))));
    let files = files.each_ref().map(|(name, text)| (*name, text.as_str()));
    let (status, record) = ran(directory.path(), &files);
    // Five of the tests are of failures.
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::FAILURE));
    let expected = read("hgraph.txt").replacen("target hgraph\n", "target hgl-rust\n", 1);
    assert_eq!(record, expected);
    let directory = directory.path().join("w");
    assert_eq!(built_by_hand(&directory), "");

    let workspace = Workspace::open(Some(&directory), &[]).unwrap();
    let built = workspace.build(&transpiled_program(), None).unwrap();
    let results = directory.join("said.txt");
    let ended = std::process::Command::new(built.executable)
        .arg(&results)
        .args(
            [
                "scaled_over",
                "divided_by_zero",
                "rest_by_zero",
                "turned_over",
            ]
            .map(|name| format!("bench.arithmetic::{name}")),
        )
        .status();
    assert!(ended.unwrap().success());
    let source = read("hgl/arithmetic.hgl");
    let line = |text: &str| 1 + source.lines().position(|line| line.contains(text)).unwrap();
    let report = |number, function: &str, said: &str| {
        let at = line(&format!("fn {function}("));
        format!("start {number}\nfailed {number} 1 arithmetic.hgl:{at}: {said}\n")
    };
    let expected = [
        report(0, "scaled", "numeric.out_of_range, in run of `mul_`"),
        report(
            1,
            "divided",
            "numeric.division_by_zero, in run of `floordiv_`",
        ),
        report(2, "rest", "numeric.division_by_zero, in run of `mod_`"),
        report(3, "turned", "numeric.out_of_range, in run of `neg_`"),
    ];
    assert_eq!(fs::read_to_string(results).unwrap(), expected.concat());
}

/// FN-3, FN-6, ERR-17.5: even if only the second result is used, the
/// failure belongs to the first call in wiring.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn equal_calls_fail_at_the_first_call() {
    let source = "module m
fn f(x: i64) -> i64 {
    let first = 12 // x
    return 12 // x
}
test zero { eval f(x: [0]) }
";
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let arguments = arguments(&file, &directory.path().join("w"));
    let (sources, prepared) = Checked::prepare(&arguments);
    let checked = Checked {
        output: transpiled(&prepared.program.unwrap(), &mut Diagnostics::new()),
        report: prepared.report,
        sources,
        arguments,
    };
    let (_, ran) = checked.run(&checked.output).unwrap();
    assert_eq!(ran.len(), 1);
    assert_eq!(
        said(&ran[0].0),
        format!(
            "{}: m.hgl:3: numeric.division_by_zero, in run of `floordiv_`",
            checked.place(0)
        )
    );
}

/// The gate G1 on generated code, and the value of every native that gives an `f64`,
/// by zero too: `counts.rs` says which.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_generated_chain_is_built_within_the_gate() {
    let mut output = transpiled_program();
    let mut files = output.files.iter_mut();
    files.find(|file| file.path == MAIN).unwrap().text = read("counts.rs");
    let mut crates = output.crates.iter_mut();
    let program = crates.find(|made| made.name == hgl_rust::PROGRAM);
    program.unwrap().uses = [
        "bench_arithmetic",
        "bench_reals",
        "hgl_engine",
        "hgl_test_host",
    ]
    .map(String::from)
    .into();
    let directory = scratch();
    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    let built = workspace.build(&output, None).unwrap();
    let ran = std::process::Command::new(built.executable)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    println!("{said}");
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
}
