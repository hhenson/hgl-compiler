//! The host in this process: what it writes for each way a test can end. How
//! a test ends the process is checked with a built program, in
//! `crates/hgl_rust_driver`.

use std::sync::atomic::{AtomicI64, Ordering};

use hgl_engine::types::{Member, Str};
use hgl_engine::{
    Cx, Fault, HostClock, NodeDesc, Out, Piece, Place, Wakes, Wire, implements, stored,
};
use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time as ClockTime};
use hgl_value_rules::tenors::Tenor;

use super::recordings::ordered_times;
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
    const STOPS: bool = true;
    // Both of two stay in the graph, though only one gives the result.
    const SINK: bool = true;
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
        if self.count == *last || *last == -2 {
            return Err(Fault::new("demo.past_the_last", at(3)));
        }
        assert!(self.count < 3, "a node\npanicked");
        if self.count < 2 || *last > 2 {
            self.wakes.at(cx.now() + 1);
        }
        Ok(())
    }

    // ERR-17.6: -1 fails only in stop, -2 in both run and stop.
    fn stop(
        &mut self,
        last: &i64,
        (): (),
        _: hgl_engine::In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if *last < 0 {
            return Err(Fault::new("demo.stop", at(4)));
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
    results_of(name, option, tests, TESTS)
}

fn results_of(name: &str, option: Option<&str>, tests: &[&str], available: &[Test]) -> String {
    let path = std::env::temp_dir().join(format!("hgl_test_host_{}_{name}", std::process::id()));
    let arguments = option.map(OsString::from).into_iter();
    let arguments = arguments.chain([path.clone().into_os_string()]);
    run(arguments.chain(tests.iter().map(OsString::from)), available)
        .expect("the results are written");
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

/// FN-3, RUN-4. The host runs graphs nested 100 deep, on a thread as `main` makes it. A
/// generated program does in `crates/hgl_rust_driver`, where Cargo is at hand.
#[test]
fn graphs_nested_100_deep_run() {
    fn nest(wiring: &mut Wiring, calls: u32, x: Wire<i64>) -> Wire<i64> {
        if calls == 0 {
            return x;
        }
        let Some(_graph) = wiring.enter_graph(at(1)) else {
            return wiring.replay::<i64>(vec![]);
        };
        nest(wiring, calls - 1, x)
    }
    const NESTED: &[Test] = &[Test {
        name: "demo::nested",
        body: |test| {
            test.eval::<i64>(1, |wiring| {
                let x = wiring.replay::<i64>(vec![(0, 7)]);
                let made = nest(wiring, 100, x);
                wiring.result(made);
            })
        },
    }];
    let thread = std::thread::Builder::new().stack_size(Settings::default().host_stack_bytes);
    let ran = thread.spawn(|| results_of("nested", Some("--record"), &["demo::nested"], NESTED));
    assert_eq!(
        ran.unwrap().join().unwrap(),
        "start 0\neval 0 1\ncell 0 0 7\nended 0\npassed 0\n"
    );
}

/// FN-3, RUN-4. What the body of a test holds on the stack counts: with 10 MiB of the 16 in
/// use the first graph fails, and with 2 MiB it is wired.
#[test]
fn the_stack_that_a_test_body_holds_counts() {
    fn holding<const BYTES: usize>(test: &mut Running<'_>) -> TestResult {
        let held = [0_u8; BYTES];
        std::hint::black_box(&held);
        let ended = test.eval::<()>(1, |wiring| {
            wiring.node::<Counts>(0, ());
            drop(wiring.enter_graph(at(8)));
        });
        // The body holds it until here.
        std::hint::black_box(&held);
        ended
    }
    const HOLDING: &[Test] = &[
        Test {
            name: "demo::much",
            body: holding::<{ 10 * 1024 * 1024 }>,
        },
        Test {
            name: "demo::little",
            body: holding::<{ 2 * 1024 * 1024 }>,
        },
    ];
    let thread = std::thread::Builder::new().stack_size(Settings::default().host_stack_bytes);
    let ran = thread.spawn(|| results_of("held", None, &["demo::much", "demo::little"], HOLDING));
    assert_eq!(
        ran.unwrap().join().unwrap(),
        "start 0\nfailed 0 1 demo.hgl:8: graph.depth_limit, in build of `graph`\n\
         start 1\npassed 1\n"
    );
}

#[test]
fn a_record_has_the_runs_of_each_test() {
    let all: Vec<_> = TESTS.iter().map(|test| test.name).collect();
    assert_eq!(
        results("record", Some("--record"), &all),
        "start 0\neval 0 1\ncell 0 1 1\ncell 0 2 2\nended 0\neval 0 2\nended 0\npassed 0\n\
         start 1\neval 1 1\ncell 1 1 1\ncell 1 2 2\nended 1\n\
         eval 1 2\ncell 1 1 1\nbroke 1 demo.past_the_last\n\
         failed 1 2 demo.hgl:3: demo.past_the_last, in run of `counts`\n\
         start 2\neval 2 1\ncell 2 1 1\ncell 2 2 2\nbroke 2 -\n\
         failed 2 1 demo.hgl:2: engine.panic, in run of `counts`: a node\\npanicked\n\
         start 3\neval 3 1\nbroke 3 -\nfailed 3 1 panicked: no graph\n\
         start 4\neval 4 1\ncell 4 0 true\ncell 4 2 false\nended 4\n\
         eval 4 2\ncell 4 0 -9223372036854775808\ncell 4 7 -1\nended 4\npassed 4\n\
         start 5\neval 5 1\nbroke 5 -\nfailed 5 1 panicked: the result has another type\n"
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

/// TST-10, TST-11, ERR-17.6: neither a stop that fails after another failure nor a panic
/// may pass raises, even when its code matches. Keep the first failure before cleanup.
/// CRUN-6: a stop that fails by itself is the failure of the run, and matches.
#[test]
fn cleanup_and_panics_cannot_match() {
    let tests = [
        Test {
            name: "stop",
            body: |test| {
                test.raises(1, "demo.stop", |test| {
                    test.eval::<i64>(1, |w| counts(w, -1))
                })
            },
        },
        Test {
            name: "stops",
            body: |test| {
                test.raises(1, "demo.stop", |test| {
                    test.eval::<i64>(1, |w| {
                        counts(w, -1);
                        w.node::<Counts>(-3, ());
                    })
                })
            },
        },
        Test {
            name: "both",
            body: |test| {
                test.raises(1, "demo.past_the_last", |test| {
                    test.eval::<i64>(1, |w| counts(w, -2))
                })
            },
        },
        Test {
            name: "panic",
            body: |test| {
                test.raises(1, Failure::PANIC, |test| {
                    test.eval::<i64>(1, |w| counts(w, 9))
                })
            },
        },
    ];
    let text = results_of("cleanup", None, &["stop", "stops", "both", "panic"], &tests);
    assert!(
        text.contains("passed 0") && !text.contains("failed 0"),
        "{text}"
    );
    assert!(
        text.contains(
            "failed 1 1 demo.hgl:4: demo.stop, in stop of `counts`\\ndemo.hgl:4: demo.stop, in stop"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "failed 2 1 demo.hgl:3: demo.past_the_last, in run of `counts`\\ndemo.hgl:4: demo.stop"
        ),
        "{text}"
    );
    assert!(
        text.contains("failed 3 1 the block raised demo.hgl:2: engine.panic"),
        "{text}"
    );
}

/// TST-4, TST-6, TST-7: a publication on only one side identifies the
/// earlier time. FMT-5: a time is written as a duration.
#[test]
fn the_first_missing_publication_is_named() {
    let mut trace = Expected {
        cells: &[(1_003_000, false)],
        left: false,
        within: None,
        negated: false,
    };
    let mismatch = trace.compare(2_000_000, &true, &mut Tolerance::default());
    assert_eq!(
        trace.finish(mismatch).unwrap_err().to_string(),
        "the traces differ at 1s3ms from the start: the eval has nothing, and the trace written out has false"
    );
    let trace = Expected {
        cells: &[(0, 0_i64)],
        left: true,
        within: None,
        negated: false,
    };
    assert_eq!(
        trace.finish(None).unwrap_err().to_string(),
        "the traces differ at 0s from the start: the trace written out has 0, and the eval has nothing"
    );
}

/// TST-4, NUM-4. A mismatch of two numbers gives both, in the order of the operands, and
/// the tolerance. A bad option ends the test, after the run.
#[test]
fn a_tolerance_holds_the_numbers_of_a_trace() {
    let seen = Recording {
        start: START,
        cells: vec![(0, Some(1.0))],
    };
    let compared = |expected: f64, left, (abs, rel)| {
        let trace = Expected {
            cells: &[(0, Some(expected))],
            negated: false,
            left,
            within: Some(Within {
                abs,
                rel,
                at: at(7),
            }),
        };
        seen.expect(trace).map_err(|failure| failure.to_string())
    };
    assert_eq!(compared(1.5, false, (0.5, 0.0)), Ok(()));
    assert_eq!(compared(1.25, true, (0.0, 0.5)), Ok(()));
    assert_eq!(
        compared(2.0, false, (0.5, 0.0)).unwrap_err(),
        "the traces differ at 0s from the start: the eval has 1.0, and the trace written out has 2.0: \
         1.0 and 2.0 are not within abs: 0.5, rel: 0.0"
    );
    assert!(
        compared(2.0, true, (0.5, 0.0))
            .unwrap_err()
            .ends_with("and the eval has 1.0: 2.0 and 1.0 are not within abs: 0.5, rel: 0.0")
    );
    for given in [(-1.0, 0.0), (0.0, f64::NAN)] {
        let said = compared(1.0, false, given).unwrap_err();
        assert_eq!(said, "demo.hgl:7: numeric.invalid_tolerance");
    }
}

/// TST-4, TST-7, NUM-4. A comparison that is a value says whether it holds, and a failure to
/// compare escapes it. A bad option comes before times that do not rise.
#[test]
fn a_comparison_is_a_value() {
    let seen = Recording {
        start: START,
        cells: vec![(0, 1.0)],
    };
    let compared = |expected: f64, negated, abs, times: &[(Time, Place)]| {
        let cells = [(0, expected)];
        let trace = || Expected {
            cells: &cells,
            negated,
            left: false,
            within: Some(Within {
                abs,
                rel: 0.0,
                at: at(7),
            }),
        };
        // What a run is given reads the same, with a `Fault` for its failure (RUN-4).
        let in_run = holds_in_run(seen.expect_timed(times, trace()));
        let said = holds(seen.expect_timed(times, trace())).map_err(|failure| failure.to_string());
        let in_run = in_run.map_err(|fault| TestFailure::Value(fault).to_string());
        assert_eq!(in_run, said);
        said
    };
    for (expected, near) in [(1.5, true), (2.0, false)] {
        assert_eq!(compared(expected, false, 0.5, &[]), Ok(near));
        assert_eq!(compared(expected, true, 0.5, &[]), Ok(!near));
    }
    let falling = [(1, at(1)), (0, at(2))];
    let said = compared(1.0, false, 0.5, &falling).unwrap_err();
    assert!(said.starts_with("demo.hgl:2: "), "{said}");
    let said = compared(1.0, false, -1.0, &falling).unwrap_err();
    assert_eq!(said, "demo.hgl:7: numeric.invalid_tolerance");
}

/// TST-4, TST-16. Two recordings are compared by their instants, each number within the
/// tolerance, and the first difference is named.
#[test]
fn two_recordings_compare_by_their_instants() {
    fn of(start: Time, cells: &[(Time, f64)]) -> Recording<f64> {
        let cells = cells.to_vec();
        Recording { start, cells }
    }
    let half = Some(Within {
        abs: 0.5,
        rel: 0.0,
        at: at(7),
    });
    let said = |left: &Recording<f64>, right: &Recording<f64>, within| {
        let compared = left.compare(right, false, within);
        // What `!=` says is the opposite.
        assert_eq!(compared.is_ok(), left.compare(right, true, within).is_err());
        compared.map_err(|failure| failure.to_string())
    };
    let seen = of(1, &[(0, 1.0), (2, 2.0)]);
    assert_eq!(said(&seen, &of(1, &[(0, 1.0), (2, 2.0)]), None), Ok(()));
    assert_eq!(said(&seen, &of(1, &[(0, 1.5), (2, 2.5)]), half), Ok(()));
    // The same instants, from another start.
    assert_eq!(said(&seen, &of(0, &[(1, 1.0), (3, 2.0)]), None), Ok(()));
    assert_eq!(
        said(&seen, &of(1, &[(0, 1.5), (2, 3.0)]), half).unwrap_err(),
        "the traces differ at 2us from the start: the left one has 2.0, and the right one has 3.0: \
         2.0 and 3.0 are not within abs: 0.5, rel: 0.0"
    );
    assert_eq!(
        said(&seen, &of(2, &[(0, 1.0), (2, 2.0)]), half).unwrap_err(),
        "the traces differ at @1970-01-01T00:00:00.000001Z: the left one has 1.0, and the right one has nothing"
    );
    assert_eq!(
        said(&seen, &of(1, &[(0, 1.0), (1, 2.0)]), None).unwrap_err(),
        "the traces differ at 1us from the start: the left one has nothing, and the right one has 2.0"
    );
    assert!(said(&of(1, &[(0, 1.0)]), &seen, None).is_err());
    let bad = Some(Within {
        abs: -1.0,
        rel: 0.0,
        at: at(7),
    });
    for negated in [false, true] {
        let said = of(1, &[]).compare(&of(1, &[]), negated, bad).unwrap_err();
        assert_eq!(said.to_string(), "demo.hgl:7: numeric.invalid_tolerance");
    }
}

/// FN-20. An ordinary assertion reports the condition as well as its code.
#[test]
fn a_value_fault_reports_the_expectation() {
    let fault = Fault::new("demo.bad", at(7)).with_message(&"expect x > 0");
    assert_eq!(
        TestFailure::Value(fault).to_string(),
        "demo.hgl:7: demo.bad: expect x > 0"
    );
}

/// ERR-17.3, ERR-17.7. Held as data and raised again, it still names the line of the
/// `expect` beside that of the failure.
#[test]
fn a_raised_expectation_reports_both_lines() {
    let fault = Fault::new("demo.bad", at(7)).with_message(&"expect x > 0");
    let called = TestFailure::Value(fault.clone().called_at(at(9)));
    let raised = hgl_engine::CapturedError::from(fault).raised_at(at(9));
    let said = "demo.hgl:9: demo.bad: expect x > 0, at demo.hgl:7";
    assert_eq!(called.to_string(), said);
    assert_eq!(TestFailure::Value(raised).to_string(), said);
}

/// TST-4, TST-11, ERR-17. Only an execution failure can satisfy raises.
#[test]
fn ordinary_assertions_keep_faults_distinct_from_false() {
    let tests = [
        Test {
            name: "caught",
            body: |test| {
                test.raises(1, "demo.bad", |test| {
                    test.check(1, || Err(Fault::new("demo.bad", at(7))))
                })
            },
        },
        Test {
            name: "false",
            body: |test| test.raises(2, "demo.bad", |test| test.check(2, || Ok(false))),
        },
        Test {
            name: "escaped",
            body: |test| test.check(3, || Err(Fault::new("demo.bad", at(7)))),
        },
    ];
    let text = results_of("ordinary", None, &["caught", "false", "escaped"], &tests);
    assert_eq!(
        text,
        "start 0\npassed 0\nstart 1\nfailed 1 2 the assertion is false\nstart 2\nfailed 2 3 demo.hgl:7: demo.bad\n"
    );
}

/// TST-4, TST-5. A whole cell is held to what a dictionary holds and a delta to its
/// change, and the first that is not met is named. Without a record what is held is
/// observed only where a whole cell asks for it.
#[test]
fn a_collection_is_held_to_whole_cells_and_changes() {
    use hgl_engine::collections::{DictDelta, DictEdit};
    use hgl_engine::{Dict, collections::DictRecord};

    fn updated(entries: &[(i64, i64)]) -> DictEdit<i64, i64> {
        DictEdit::Delta(DictDelta {
            updated: entries.to_vec(),
            removed: vec![],
        })
    }
    fn holds(test: &mut Running<'_>, last: DictEdit<i64, i64>) -> TestResult {
        let whole = DictEdit::Whole(vec![(1, 10)]);
        let cells = [(0, whole.clone()), (1, last)];
        let expected = Expected {
            cells: &cells,
            negated: false,
            left: false,
            within: None,
        };
        test.evaluate::<DictRecord<i64, i64>>(1, None, Some(expected), |wiring| {
            let trace = vec![(0, whole), (1, updated(&[(2, 20)]))];
            let made = wiring.replay_edits::<Dict<i64, i64>>(trace);
            wiring.result(made);
        })
    }
    let tests = [
        Test {
            name: "change",
            body: |test| holds(test, updated(&[(2, 20)])),
        },
        Test {
            name: "whole",
            body: |test| holds(test, DictEdit::Whole(vec![(2, 20), (1, 10)])),
        },
        Test {
            name: "other",
            body: |test| holds(test, updated(&[(2, 21)])),
        },
    ];
    let names = ["change", "whole", "other"];
    let change = "delta<dict<i64, i64>>(updated: {2: 20})";
    let text = results_of("collections", None, &names, &tests);
    assert!(
        text.contains("passed 0\n") && text.contains("passed 1\n"),
        "{text}"
    );
    let said = format!(
        "difference 2 1 the traces differ at 1us from the start: the eval has {change}, and \
         the trace written out has delta<dict<i64, i64>>(updated: {{2: 21}})\n"
    );
    assert!(text.contains(&said), "{text}");
    let text = results_of("recorded", Some("--record"), &names[..1], &tests);
    assert!(
        text.contains(&format!("cell 0 1 {change}, holding {{1: 10, 2: 20}}\n")),
        "{text}"
    );
}

/// TST-16. A run that is kept for another eval has the changes of a collection alone, also
/// where the run is written out with what it holds: that is a copy of the whole for each
/// publication. For a trace written out it is kept, where the times of the whole cells are
/// known at these alone.
#[test]
fn a_kept_run_has_what_its_comparison_reads() {
    use hgl_engine::Dict;
    use hgl_engine::collections::{DictDelta, DictEdit, DictRecord};

    fn texts(test: &mut Running<'_>, kept: Kept) -> Result<Vec<String>, TestFailure> {
        let run = test.keep::<DictRecord<i64, i64>>(1, None, kept, |wiring, _| {
            let added = |key: i64| DictDelta {
                updated: vec![(key, 10 * key)],
                removed: vec![],
            };
            let trace = (1..=3).map(|key| (key - 1, DictEdit::Delta(added(key))));
            let made = wiring.replay_edits::<Dict<i64, i64>>(trace.collect());
            wiring.result(made);
        })?;
        Ok(run.cells.iter().map(|(_, value)| value.text()).collect())
    }
    let changes = [
        "delta<dict<i64, i64>>(updated: {1: 10})",
        "delta<dict<i64, i64>>(updated: {2: 20})",
        "delta<dict<i64, i64>>(updated: {3: 30})",
    ];
    let tests = [Test {
        name: "kept",
        body: |test| {
            let (alone, whole) = (texts(test, Kept::Change)?, texts(test, Kept::Whole)?);
            let some = texts(test, Kept::At(&[1]))?;
            let all = [alone, whole, some].concat();
            Err(TestFailure::Assertion(all.join("; ")))
        },
    }];
    let said = [
        &changes.join("; "),
        &format!("{}, holding {{1: 10}}", changes[0]),
        &format!("{}, holding {{1: 10, 2: 20}}", changes[1]),
        &format!("{}, holding {{1: 10, 2: 20, 3: 30}}", changes[2]),
        &changes[0].to_owned(),
        &format!("{}, holding {{1: 10, 2: 20}}", changes[1]),
        &changes[2].to_owned(),
    ]
    .map(String::as_str)
    .join("; ");
    for option in [None, Some("--record")] {
        let text = results_of("kept_changes", option, &["kept"], &tests);
        assert!(text.contains(&format!("failed 0 1 {said}\n")), "{text}");
        // The record has what is held in each run.
        let written = format!("cell 0 2 {}, holding {{1: 10, 2: 20, 3: 30}}\n", changes[2]);
        let runs = if option.is_some() { 3 } else { 0 };
        assert_eq!(text.matches(&written).count(), runs, "{text}");
    }
}

/// A type `$name` with the names that a record has for a fixed list: of the HGL type `$ty`,
/// whose elements are scalars of the type `$element`.
macro_rules! described_list {
    ($name:ident, $ty:literal, $element:literal) => {
        struct $name;
        impl Described for $name {
            const NAMES: &'static hgl_engine::composite::Names = &hgl_engine::composite::Names {
                ty: $ty,
                kind: hgl_engine::composite::Kind::List,
                parts: &[(
                    "",
                    hgl_engine::composite::Names {
                        ty: $element,
                        kind: hgl_engine::composite::Kind::Scalar,
                        parts: &[],
                    },
                )],
            };
        }
    };
}

/// TST-5, TST-8, TYPE-14, TYPE-16. One publication for a null and one for
/// each change of a list, including before the list has a whole value.
#[test]
fn nullable_and_fixed_results_keep_their_publications() {
    use hgl_engine::composite::{Leaf, Moved, Row};

    described_list!(Pair, "list<i64, 2>", "i64");
    type List = PartsRecord<Row<Leaf<i64>, 2>, Pair>;
    let tests = [Test {
        name: "parts",
        body: |test| {
            test.eval::<Option<i64>>(1, |wiring| {
                let input = wiring.replay(vec![(0, None), (2, Some(7_i64))]);
                wiring.result(input);
            })?;
            let cells = [
                (0, List::delta(Row([Moved::Given(1), Moved::Kept]))),
                (1, List::whole(Row([1, 2]))),
                (2, List::delta(Row([Moved::Kept, Moved::Given(3)]))),
            ];
            let expected = Expected {
                cells: &cells,
                negated: false,
                left: false,
                within: None,
            };
            test.evaluate::<List>(2, None, Some(expected), |wiring| {
                let first = wiring.replay(vec![(0, 1)]);
                let second = wiring.replay(vec![(1, 2), (2, 3)]);
                List::record(wiring, [first, second]);
            })
        },
    }];
    let text = results_of("fixed", Some("--record"), &["parts"], &tests);
    assert!(text.contains("cell 0 0 null\ncell 0 2 7\n"), "{text}");
    assert!(
        text.contains("cell 0 0 delta<list<i64, 2>>(updated: {0: 1})\n"),
        "{text}"
    );
    assert!(
        text.contains("cell 0 2 delta<list<i64, 2>>(updated: {1: 3}), holding [1, 3]\n"),
        "{text}"
    );
    assert!(text.contains("passed 0\n"), "{text}");
}

/// TST-4, TST-16, TYPE-9. The tolerance reaches the numbers of a nullable list and of a
/// nullable struct. A null is met by a null alone, however wide the tolerance is.
#[test]
fn a_tolerance_holds_the_numbers_of_a_nullable_composite() {
    use hgl_engine::Dict;
    use hgl_engine::composite::{Leaf, Row};

    described_list!(Single, "list<f64, 1>", "f64");
    type Parts = Row<Leaf<f64>, 1>;
    type Rows = NullRecord<ListRecord<f64>>;
    fn cell(element: f64) -> NullEdit<ListEdit<f64>> {
        NullEdit::Held(ListEdit::Whole(vec![element]))
    }
    fn kept(test: &mut Running<'_>, first: f64) -> Result<Recording<Rows>, TestFailure> {
        test.keep::<Rows>(1, None, Kept::Whole, |wiring, _| {
            let cells = vec![(0, cell(first)), (1, NullEdit::Null)];
            let made = wiring.replay_nullable::<Dict<i64, f64>, _>(cells);
            wiring.result(made);
        })
    }
    const fn within(abs: f64) -> Option<Within> {
        Some(Within {
            abs,
            rel: 0.0,
            at: at(7),
        })
    }
    fn held(seen: &Recording<Rows>, last: NullEdit<ListEdit<f64>>, abs: f64) -> TestResult {
        seen.expect(Expected {
            cells: &[(0, cell(1.5)), (1, last)],
            negated: false,
            left: false,
            within: within(abs),
        })
    }
    let tests = [Test {
        name: "nullable",
        body: |test| {
            let (one, other) = (kept(test, 1.0)?, kept(test, 1.5)?);
            held(&one, NullEdit::Null, 0.5)?;
            assert!(held(&one, NullEdit::Null, 0.25).is_err());
            assert!(held(&one, cell(0.0), 9.0).is_err());
            one.compare(&other, false, within(0.5))?;
            one.compare(&other, true, within(0.25))
        },
    }];
    let text = results_of("nullable", None, &["nullable"], &tests);
    assert_eq!(text, "start 0\npassed 0\n");

    let whole = |number| PartsOrNull::<Parts, Single>::of(PartsRecord::whole(Row([number])));
    let null = PartsOrNull::<Parts, Single>::null();
    let met = |seen: &PartsOrNull<Parts, Single>, cell: &PartsOrNull<Parts, Single>, abs| {
        cell.met_by(seen, &mut Tolerance::new(abs, 0.0))
    };
    assert!(met(&whole(1.0), &whole(1.5), 0.5));
    assert!(!met(&whole(1.0), &whole(1.5), 0.25));
    assert!(met(&null, &null, 0.0));
    assert!(!met(&null, &whole(0.0), 9.0) && !met(&whole(0.0), &null, 9.0));
}

/// TST-4, TYPE-14. A date, a time and an instant are recorded as their literals, as hgraph
/// records them: no seconds where they are zero, no zeros at the end of a fraction.
#[test]
fn temporal_values_are_recorded_as_literals() {
    const DAY: i64 = 86_400_000_000;
    let morning = 34_200_000_000; // 09:30
    let date = Date::from_days(1).unwrap();
    let time = |micros| ClockTime::from_micros(micros).unwrap();
    let at = |micros| DateTime::from_micros(DAY + micros).unwrap();
    assert_eq!(Recorded::text(&date), "@1970-01-02");
    assert_eq!(Recorded::text(&time(morning)), "@09:30");
    assert_eq!(Recorded::text(&time(morning + 250_000)), "@09:30:00.25");
    assert_eq!(Recorded::text(&at(morning)), "@1970-01-02T09:30Z");
    assert_eq!(
        Recorded::text(&at(morning + 1)),
        "@1970-01-02T09:30:00.000001Z"
    );
    assert_eq!(Recorded::text(&Some(at(morning))), "@1970-01-02T09:30Z");
    assert_eq!(Recorded::text(&Some(date)), "@1970-01-02");
    assert_eq!(Recorded::text(&Some(time(morning))), "@09:30");
    assert_eq!(Recorded::text(&None::<DateTime>), "null");
    assert_eq!(at(morning).cell_text(), "@1970-01-02T09:30Z");
}

/// The clock of a test, which only the test moves.
struct Scripted(Arc<AtomicI64>);

impl HostClock for Scripted {
    fn utc(&self) -> Time {
        self.0.load(Ordering::Relaxed)
    }

    fn steady(&self) -> Time {
        self.utc()
    }
}

/// RUN-3, CRUN-2, CRUN-5: a run in real time waits for each wake, which then has its own
/// time, and ends at its bound by the clock. Only its waits move the clock.
#[test]
fn a_run_in_real_time_waits() {
    const PRESENT: Time = 1_000_000;
    let clock = Arc::new(AtomicI64::new(PRESENT));
    let given = Given::real_time().clock(Scripted(Arc::clone(&clock)));
    let config = RunConfig {
        length: Some(70_000),
        ..RunConfig::default()
    };
    let bounds = config.bounds(&given).expect("the bounds are valid");
    assert_eq!(bounds.start, PRESENT);
    let mut wiring = Wiring::new();
    let input = wiring.replay(vec![(0, 1_i64), (10_000, 2), (80_000, 3)]);
    wiring.result(input);
    let mut waits = Vec::new();
    let mut cycles = Vec::new();
    let wait = |left: std::time::Duration| {
        waits.push(left.as_millis());
        let passed = i64::try_from(left.as_micros()).expect("a short wait");
        clock.fetch_add(passed, Ordering::Relaxed);
    };
    let source = (given, ClockSource::Run);
    drive(
        source,
        wait,
        &Arc::new(wiring.plan()),
        bounds,
        |time, run| {
            let passed = clock.load(Ordering::Relaxed) - PRESENT;
            cycles.push((time, passed, published::<i64>(run)));
        },
    )
    .unwrap();
    let cycle = |time: Time, value: &str| (time, time, Some(value.to_owned()));
    assert_eq!(cycles, [cycle(0, "1"), cycle(10_000, "2")]);
    // To the second wake, and then to the end, no nap longer than `NAP`.
    assert_eq!(waits, [10, 50, 10]);
}

/// RUN-3, CRUN-1, CRUN-5: a `run` has the clock of the computer. It starts at the present,
/// so an end in 1970 is before its first cycle, where a simulation has one. A wake that
/// the clock has passed still runs at its own time.
#[test]
fn a_run_statement_is_in_real_time() {
    let tests = [Test {
        name: "real",
        body: |test| {
            let ticks = |wiring: &mut Wiring| {
                let input = wiring.replay(vec![(0, 1_i64), (1, 2), (3, 3)]);
                wiring.result(input);
            };
            let past = RunConfig {
                end: Some(START + 1),
                ..RunConfig::default()
            };
            test.run::<i64>(1, Some((past, at(1))), None, ticks)?;
            test.evaluate::<i64>(2, Some((past, at(2))), None, ticks)?;
            let short = RunConfig {
                length: Some(2),
                ..RunConfig::default()
            };
            test.run::<i64>(3, Some((short, at(3))), None, ticks)
        },
    }];
    let text = results_of("real", Some("--record"), &["real"], &tests);
    let past = "eval 0 1\nended 0\neval 0 2\ncell 0 0 1\nended 0\n";
    let short = "eval 0 3\ncell 0 0 1\ncell 0 1 2\nended 0\npassed 0\n";
    assert!(text.ends_with(&format!("{past}{short}")), "{text}");
}

/// CAP-2, CAP-4: one line a record, whatever its text holds.
#[test]
fn a_log_record_is_one_line() {
    const NODE: &NodeDesc = &NodeDesc {
        name: "asks",
        at: Place {
            file: "log.hgl",
            line: 1,
        },
    };
    let line = |level, said| {
        log_line(&LogRecord {
            level,
            node: NODE,
            time: 7,
            said,
        })
    };
    let text = line(Level::Error, Said::Text("one\ntwo"));
    assert_eq!(text, "7us error asks: one\\ntwo");
    let first = line(Level::Warning, Said::Dropped(3));
    assert_eq!(first, "7us warning asks: dropped a wake asked for at 3us");
    let more = line(Level::Info, Said::MoreDropped(2));
    assert_eq!(more, "7us info asks: dropped 2 more wakes");
}

/// TST-4, TST-16, CEVAL-2: a recording keeps its instants, by which another is compared and
/// an input replayed. Cells written out are held to the start of its own run.
#[test]
fn a_recording_keeps_its_instants() {
    let recording = |start, cells: &[(Time, i64)]| Recording {
        start,
        cells: cells.to_vec(),
    };
    let seen = recording(10, &[(0, 7), (2, 8)]);
    let expect = |cells: &[(Time, i64)], negated| {
        seen.expect(Expected {
            cells,
            negated,
            left: false,
            within: None,
        })
    };
    assert!(expect(&[(0, 7), (2, 8)], false).is_ok());
    assert!(expect(&[(0, 7)], false).is_err());
    assert!(expect(&[(0, 7)], true).is_ok());

    assert!(
        seen.compare(&recording(8, &[(2, 7), (4, 8)]), false, None)
            .is_ok()
    );
    let later = recording(11, &[(0, 7), (2, 8)]);
    assert!(seen.compare(&later, true, None).is_ok());
    let Err(TestFailure::Difference(said)) = seen.compare(&later, false, None) else {
        panic!("another start gives other instants");
    };
    assert!(
        said.ends_with("the left one has 7, and the right one has nothing"),
        "{said}"
    );
    assert!(seen.compare(&seen.clone(), true, None).is_err());

    assert_eq!(seen.replayed(9, at(1)), Ok(vec![(1, 7), (3, 8)]));
    let early = seen.replayed(11, at(1)).unwrap_err();
    assert_eq!((early.code, early.at), ("trace.before_start", at(1)));
    let listed = seen.publications();
    assert_eq!(listed[1].first.micros(), 12);
    assert_eq!(listed[1].rest.first, 8);
}

/// TST-7, ERR-19, TYPE-2: times that only the test knows rise, and those of an input are
/// neither before the start nor past the last `datetime`.
#[test]
fn computed_times_are_checked_as_the_test_runs() {
    let code = |times: &[(Time, Place)]| {
        let fault = input_times(times, START).err()?;
        Some((fault.reported_code().map(str::to_owned), fault.at))
    };
    assert_eq!(code(&[(0, at(1)), (3, at(2))]), None);
    assert_eq!(code(&[(3, at(1)), (3, at(2))]), Some((None, at(2))));
    let early = Some("trace.before_start".to_owned());
    assert_eq!(code(&[(-1, at(1)), (3, at(2))]), Some((early, at(1))));
    let late = Some("numeric.out_of_range".to_owned());
    assert_eq!(code(&[(i64::MAX, at(1))]), Some((late, at(1))));
    assert!(ordered_times(&[(-2, at(1)), (-1, at(2))]).is_ok());
}

/// A cell is the literal of a `str` with its backslashes doubled, as the host of hgraph
/// writes it (`record_tests.cpp`).
#[test]
fn a_recorded_text_is_an_escaped_literal() {
    let tests = [Test {
        name: "text",
        body: |test| {
            test.eval::<Str>(1, |wiring| {
                let text = Str::from("two\nlines \\ \"quoted\"");
                let input = wiring.replay(vec![(0, text)]);
                wiring.result(input);
            })
        },
    }];
    let text = results_of("text", Some("--record"), &["text"], &tests);
    let cell = r#"cell 0 0 "two\\nlines \\\\ \\"quoted\\"""#;
    assert!(text.lines().any(|line| line == cell), "{text}");
}

/// CEVAL-4, CEVAL-5: a kept run writes the record of any other, and a failure in it escapes.
#[test]
fn a_kept_run_has_its_record() {
    let tests = [Test {
        name: "kept",
        body: |test| {
            let seen = test.keep::<i64>(1, None, Kept::Whole, |wiring, started| {
                assert_eq!(started, START);
                let input = wiring.replay(vec![(0, 1_i64), (2, 2)]);
                wiring.result(input);
            })?;
            assert_eq!(seen.cells, [(0, 1), (2, 2)]);
            test.keep::<i64>(2, None, Kept::Change, |wiring, _| {
                wiring.fail(Fault::new("demo.cell", at(5)));
            })?;
            Ok(())
        },
    }];
    let text = results_of("kept", Some("--record"), &["kept"], &tests);
    let record = "eval 0 1\ncell 0 0 1\ncell 0 2 2\nended 0\neval 0 2\nbroke 0 demo.cell\n";
    assert!(text.contains(record), "{text}");
    assert!(text.contains("failed 0 2 "), "{text}");
}

/// TST-4, TYPE-14. The engine's `roles!` writes these, so they are named here by hand.
#[test]
fn each_scalar_is_recorded_as_its_role_says() {
    macro_rules! table {
        ($($ty:ty),*) => {
            [$((stringify!($ty), implements!($ty: Recorded), implements!(Option<$ty>: Recorded))),*]
        };
    }
    let table = table!(
        (),
        CmpResult,
        bool,
        i64,
        f64,
        Str,
        Member,
        Date,
        ClockTime,
        DateTime,
        CivilDateTime,
        Duration,
        Tenor
    );
    println!("{table:?}");
    assert_eq!(
        table,
        [
            ("()", true, false),
            ("CmpResult", true, false),
            ("bool", true, true),
            ("i64", true, true),
            ("f64", true, true),
            ("Str", true, true),
            ("Member", true, true),
            ("Date", true, true),
            ("ClockTime", true, true),
            ("DateTime", true, true),
            ("CivilDateTime", true, true),
            ("Duration", true, true),
            ("Tenor", false, false),
        ]
    );
}
