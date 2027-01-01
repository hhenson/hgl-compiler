//! Generated nodes that use what their run gives them, by the records that both targets
//! give: timers, the clock, the log, the store, and inputs that are switched.

use super::*;

/// hgraph's record of the baseline programs (`runtime/rust/tests/baseline`).
const BASELINE: &str = include_str!("../../../../../runtime/rust/tests/baseline/hgraph.txt");

/// The cases of a record, each a name and what follows it.
fn cases(record: &str) -> Vec<(&str, &str)> {
    let cases = record.split("\ntest ").skip(1);
    cases
        .map(|case| case.trim_end().split_once('\n').unwrap_or((case, "")))
        .collect()
}

/// Holds the baseline program `source` of `module` to hgraph's record of it. `waiting` are
/// its tests that are not written yet, which wait for another form.
fn baseline_record(module: &str, source: &str, waiting: &[&str]) {
    let directory = scratch();
    let (_, record) = ran(directory.path(), &[("baseline.hgl", source)]);
    let mut expected = Vec::new();
    let prefix = format!("{module}::");
    for (name, said) in cases(BASELINE) {
        if let Some(test) = name.strip_prefix(&prefix) {
            let waits = waiting.contains(&test);
            expected.push((name, if waits { "not run" } else { said }));
        }
    }
    assert!(!expected.is_empty(), "{module} has no record");
    assert_eq!(cases(&record), expected);
}

/// The record of the integration test `name` of `source`, which passes. Such a test runs only
/// where it is named (TST-17).
fn integration_record(source: &str, name: &str) -> String {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let keep = directory.path().join("w");
    shared_runtime::write_to(&keep);
    let record = directory.path().join("record.txt");
    let selection = Selection {
        tests: vec![name.to_owned()],
        ..Selection::default()
    };
    let status = test(
        &arguments(&file, &keep),
        &selection,
        None,
        Some(RecordFile::create(&record, TARGET).unwrap()),
    );
    let made = fs::read_to_string(&record).unwrap();
    let status = format!("{:?}", status.unwrap());
    assert_eq!(status, format!("{:?}", ExitCode::SUCCESS), "{made}");
    made
}

/// TIME-8, FN-9, CAP-2, CAP-4, CAP-6: what a value function is lent, a timer in a branch,
/// the store in a graph, and values of other types than a scalar's in it. The test
/// `capabilities_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn capabilities_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/capabilities.hgl"),
        include_str!("../../../tests/goldens/capabilities.txt"),
    );
}

/// CAP-3, CAP-4, CAP-6 to CAP-8, FN-9, RUN-6: the clock, the store in every hook, in a
/// graph and in the members of a `map`, dropped wakes, the log and the bounds of a run.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn what_a_run_gives_matches_the_baseline() {
    let source = include_str!("../../../../../runtime/rust/tests/baseline/given.hgl");
    baseline_record("bench.given", source, &[]);
}

/// CAP-4, CAP-5, TIME-3, TIME-11: tags, a wake that is moved, taken back or has passed, and
/// an alarm, in a graph and in the members of a `map`. Those that wait read an entry whose
/// key is a connection, in a member.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn timers_match_the_baseline() {
    let source = include_str!("../../../../../runtime/rust/tests/baseline/waits.hgl");
    let waiting = ["quiet_by_key", "polled_by_key", "alarm_by_key"];
    baseline_record("bench.waits", source, &waiting);
}

/// END-5, TIME-3, TIME-5, TIME-9: an input that is switched, alone, beside a timer and in
/// the members of a `map`. Those that wait have a `ref` input, or read an entry whose key
/// is a connection, in a member.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn switched_inputs_match_the_baseline() {
    let source = include_str!("../../../../../runtime/rust/tests/baseline/activity.hgl");
    let waiting = ["members_by_key", "references", "late_reference"];
    baseline_record("bench.activity", source, &waiting);
}

/// RUN-3, CRUN-5, CAP-4, TST-17: in real time a wake on the wall clock comes no sooner than
/// that, and the run ends at its bound.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_run_in_real_time_wakes_on_the_wall_clock() {
    let source = "module m
fn beats() -> i64 {
    state count: i64 = 0
    inject scheduler, clock
    start { schedule(scheduler, 1ms, on_wall_clock: true) }
    when scheduled() {
        count += 1
        schedule(scheduler, 5ms, tag: \"beat\", on_wall_clock: true)
        return if clock.now >= clock.evaluation_time { count } else { -count }
    }
}
@timeout(20s)
integration_test live { run{length: 2s} beats() }
";
    let made = integration_record(source, "live");
    let cells: Vec<(i64, i64)> = made
        .lines()
        .filter_map(|line| line.strip_prefix("cell ")?.split_once(' '))
        .map(|(time, count)| (time.parse().unwrap(), count.parse().unwrap()))
        .collect();
    assert!(cells.len() > 2, "{made}");
    assert!(cells[0].0 >= 1_000 && cells.iter().all(|(time, _)| *time < 2_000_000));
    for (place, pair) in (1..).zip(cells.windows(2)) {
        assert_eq!(pair[0].1, place, "{made}");
        assert!(pair[1].0 - pair[0].0 >= 5_000, "{made}");
    }
    assert!(made.ends_with("ended\npassed\n"), "{made}");
}

/// RUN-6, TST-17, CAP-7: an integration test reads the configuration that it injects, a run
/// takes each bound that it leaves out from that, and one that it names replaces it.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_run_inherits_the_configuration_of_its_test() {
    let source = "module m
fn each(x: i64) -> i64 { when { return x } }
integration_test configured {
    inject run_config{length: 1us + 2us}
    assert run_config.length == 3us
    assert run_config.start == null
    assert eval each(x: [1, 2, _, 4]) == [1, 2]
    assert eval{length: 1us} each(x: [1, 2]) == [1]
    assert raises(\"run.end_and_length\") { eval{end: latest_end} each(x: [1]) }
}
";
    let made = integration_record(source, "configured");
    assert!(
        made.ends_with("broke run.end_and_length\npassed\n"),
        "{made}"
    );
}

/// CAP-2, CAP-4, TIME-8: what a program logs, and each node's dropped wakes, go to the error
/// stream of the executable and not into its results.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn records_are_logged_apart_from_the_results() {
    let source = "module m
fn drops(x: i64) -> i64 {
    inject scheduler, clock
    when { schedule(scheduler, clock.evaluation_time - 1us * x)
        return x }
}
fn logs(x: i64) -> i64 {
    inject logger
    when {
        log_debug(logger, \"a debug record\")
        log_warning(logger, \"a warning record\")
        return x
    }
}
test dropped { eval drops(x: [1, 0, 2]) }
test logged { eval logs(x: [1]) }
";
    let directory = scratch();
    let checked = Checked::from_source(directory.path(), source);
    let keep = directory.path().join("built");
    shared_runtime::write_to(&keep);
    let workspace = Workspace::open(Some(&keep), &[]).unwrap();
    let plain = hgl_driver::target::Optimisation::None;
    let built = workspace.build(&checked.output, None, plain).unwrap();
    let results = directory.path().join("results.txt");
    let ran = std::process::Command::new(built.executable)
        .arg(&results)
        .args(["m::dropped", "m::logged"])
        .output()
        .unwrap();
    assert!(ran.status.success());
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "1us warning drops: dropped a wake asked for at 0us\n\
         3us info drops: dropped 2 more wakes\n\
         1us warning logs: a warning record\n"
    );
    let results = fs::read_to_string(results).unwrap();
    assert_eq!(results, "start 0\npassed 0\nstart 1\npassed 1\n");
}

/// FN-9, CAP-6: the part of the pricing example that seeds a setting from the store.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_pricing_example_seeds_its_scale_from_the_store() {
    let example = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples/pricing");
    let source = fs::read_to_string(example.join("opening_scale.hgl")).unwrap();
    record(scratch().path(), &[("opening_scale.hgl", &source)]);
}

/// A node that asks nothing of its run has no mark and no field for it, and each mark comes
/// from what the program uses, through a value function too (CAP-4, CAP-8, END-5).
#[test]
fn a_node_has_the_marks_that_it_uses() {
    let directory = scratch();
    let source = "module m
const fn late(scheduler: Scheduler, clock: Clock) { schedule(scheduler, clock.now) }
fn plain(x: i64) -> i64 { when { return x } }
fn delayed(x: i64) -> i64 {
    inject scheduler, clock
    when { schedule(scheduler, 1us)
        return if clock.evaluation_time > never { x } else { 0 } }
}
fn dated(x: i64) -> i64 {
    inject scheduler, clock
    when { late(scheduler, clock)
        return x }
}
fn once(x: i64) -> i64 { when { passivate(x)
    return x } }
const fn checked(clock: Clock, x: i64) -> i64
    expect clock.now >= clock.evaluation_time raises \"numeric.out_of_range\"
{ return x }
fn guarded(x: i64) -> i64 {
    inject clock
    when { return checked(clock, x) }
}
";
    let output = Checked::from_source(directory.path(), source).output;
    let text = &output.files[0].text;
    let marks = |name: &str| {
        let from = text.find(&format!("fn {name}(")).expect(name);
        let node = &text[from..];
        let node = &node[..node.find("\n}\n").unwrap()];
        ["DROPS", "CLOCKED", "SWITCHED", "fn timer", "fn activity"].map(|mark| node.contains(mark))
    };
    assert_eq!(marks("plain"), [false; 5], "{text}");
    assert_eq!(
        marks("delayed"),
        [false, false, false, true, false],
        "{text}"
    );
    assert_eq!(marks("dated"), [true, true, false, true, false], "{text}");
    // FN-20: the check of a helper reads the clock, and its body does not.
    let clocked = [false, true, false, false, false];
    assert_eq!(marks("guarded"), clocked, "{text}");
    assert_eq!(marks("once"), [false, false, true, false, true], "{text}");
}
