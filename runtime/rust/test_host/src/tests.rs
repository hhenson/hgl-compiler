//! The host in this process: what it writes for each way a test can end. How
//! a test ends the process is checked with a built program, in
//! `crates/hgl_rust_driver`.

use hgl_engine::{Cx, Fault, NodeDesc, Out, Piece, Place, Wakes, stored};

use super::*;

const FILE: &str = "demo.hgl";

const fn at(line: u32) -> Place {
    Place { file: FILE, line }
}

stored! {
    /// Publishes 1, 2, ..., one a microsecond, and fails after `last`.
    struct Counts { count: i64, wakes: Wakes }
}

impl Piece for Counts {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "counts",
        at: at(2),
    };
    const STARTS: bool = true;
    type Consts = i64;
    type In = ();
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Counts {
            count: 0,
            wakes: Wakes::new(),
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, _: &i64, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now() + 1);
        Ok(())
    }

    fn run(
        &mut self,
        last: &i64,
        (): (),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.count += 1;
        out.write(self.count);
        if self.count == *last {
            return Err(Fault::new("demo.past_the_last", at(3)));
        }
        assert!(self.count < 3, "a node\npanicked");
        if self.count < 2 || *last > 2 {
            self.wakes.at(cx.now() + 1);
        }
        Ok(())
    }
}

fn counts(wiring: &mut Wiring, last: i64) {
    let made = wiring.node::<Counts>(last, ());
    wiring.result(made);
}

const TESTS: &[Test] = &[
    Test {
        name: "demo::passes",
        body: |test| {
            test.eval::<i64>(1, |w| counts(w, 0))?;
            // A run with no result.
            test.eval::<()>(2, |w| {
                w.node::<Counts>(0, ());
            })
        },
    },
    Test {
        name: "demo::fails",
        body: |test| {
            test.eval::<i64>(1, |w| counts(w, 0))?;
            test.eval::<i64>(2, |w| counts(w, 2))?;
            test.eval::<i64>(3, |w| counts(w, 0))
        },
    },
    Test {
        name: "demo::a_node_panics",
        body: |test| test.eval::<i64>(1, |w| counts(w, 9)),
    },
    Test {
        name: "demo::its_wiring_panics",
        body: |test| test.eval::<()>(1, |_| panic!("no graph")),
    },
    Test {
        name: "demo::traces",
        body: |test| {
            test.eval::<bool>(1, |w| {
                let x = w.replay(vec![(0, true), (2, false)]);
                w.result(x);
            })?;
            test.eval::<i64>(2, |w| {
                let x = w.replay(vec![(0, i64::MIN), (7, -1)]);
                w.result(x);
            })
        },
    },
    Test {
        name: "demo::its_result_is_no_bool",
        body: |test| test.eval::<bool>(1, |w| counts(w, 0)),
    },
];

/// The results file of a host given `arguments` after it.
fn results(name: &str, option: Option<&str>, tests: &[&str]) -> String {
    let path = std::env::temp_dir().join(format!("hgl_test_host_{}_{name}", std::process::id()));
    let arguments = option.map(OsString::from).into_iter();
    let arguments = arguments.chain([path.clone().into_os_string()]);
    run(arguments.chain(tests.iter().map(OsString::from)), TESTS).expect("the results are written");
    let written = std::fs::read_to_string(&path).expect("the results are there");
    std::fs::remove_file(&path).ok();
    written
}

/// CRUN-2, CRUN-3, CEVAL-2: even with no end given, no cycle runs at
/// latest_end. Replay times count from the simulation's start.
#[test]
fn only_the_tick_before_latest_end_runs() {
    let end = FOREVER - 1 - START;
    let mut wiring = Wiring::new();
    let input = wiring.replay(vec![(end - 1, 1_i64), (end, 2), (end + 1, 3)]);
    wiring.result(input);
    let mut cycles = Vec::new();
    simulate(&Arc::new(wiring.plan()), |time, run| {
        cycles.push((time, published::<i64>(run)));
    })
    .unwrap();
    assert_eq!(cycles, [(end - 1, Some("1".to_owned()))]);
}

#[test]
fn a_record_has_the_runs_of_each_test() {
    let all: Vec<_> = TESTS.iter().map(|test| test.name).collect();
    assert_eq!(
        results("record", Some("--record"), &all),
        "start 0\neval 0 1\ncell 0 1 1\ncell 0 2 2\nended 0\neval 0 2\nended 0\npassed 0\n\
         start 1\neval 1 1\ncell 1 1 1\ncell 1 2 2\nended 1\n\
         eval 1 2\ncell 1 1 1\ncell 1 2 2\nbroke 1 demo.past_the_last\n\
         failed 1 2 demo.hgl:3: demo.past_the_last, in run of `counts`\n\
         start 2\neval 2 1\ncell 2 1 1\ncell 2 2 2\ncell 2 3 3\nbroke 2 -\n\
         failed 2 1 demo.hgl:2: engine.panic, in run of `counts`: a node\\npanicked\n\
         start 3\neval 3 1\nfailed 3 1 panicked: no graph\n\
         start 4\neval 4 1\ncell 4 0 true\ncell 4 2 false\nended 4\n\
         eval 4 2\ncell 4 0 -9223372036854775808\ncell 4 7 -1\nended 4\npassed 4\n\
         start 5\neval 5 1\nfailed 5 1 panicked: the result has another type\n"
    );
}

#[test]
fn without_a_record_only_the_outcomes_are_written() {
    assert_eq!(
        results(
            "plain",
            None,
            &["demo::fails", "demo::gone", "demo::passes"]
        ),
        "start 0\nfailed 0 2 demo.hgl:3: demo.past_the_last, in run of `counts`\n\
         start 1\nunloaded 1 the program has no test `demo::gone`\n\
         start 2\npassed 2\n"
    );
}

#[test]
fn a_command_line_with_no_results_file_is_refused() {
    for arguments in [vec![], vec![OsString::from("--record")]] {
        assert!(run(arguments.into_iter(), TESTS).is_err());
    }
    let absent = std::env::temp_dir().join("hgl_test_host_absent/results.txt");
    let refused = run([absent.into_os_string()].into_iter(), TESTS);
    assert!(refused.unwrap_err().contains("cannot be written"));
}
