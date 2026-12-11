//! Runs a source whose `while` has no condition (SOURCE-4) through the
//! ordinary hgraph SDK driver.

use super::{hgl_in, scratch, sdk_named, text, write};

/// SOURCE-3, SOURCE-4: a source's `while` with no condition publishes at
/// each `yield` until the run ends, its end exclusive (CRUN-2), or a
/// `return` leaves it, its locals kept across each suspension.
/// SOURCE-1: `stop` "always runs when the node ends": it runs with the
/// source suspended, after the payload of the `yield` that was never due
/// was evaluated (SOURCE-2), which is the third here.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_unbounded_source_runs_until_the_run_ends_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unbounded-source");
    let file = write(
        &root,
        "src/demo.unbounded.hgl",
        r#"module demo.unbounded

fn beat(const period: duration) -> i64 {
    while {
        yield period: 1
    }
}

test beat_ticks {
    assert eval{length: 3s} beat(period: 1s) == [1s: 1, 2s: 1]
    assert eval{length: 2s} beat(period: 1s) == [1s: 1]
}

fn stopped_at(const period: duration, const given: i64) -> i64 {
    state count: i64 = 0
    while {
        count += 1
        yield period: count
    }
    stop { let quotient = 1 // (count - given) }
}

test stop_runs_while_suspended_at_a_yield {
    assert eval{length: 3s} stopped_at(period: 1s, given: 2) == [1s: 1, 2s: 2]
    assert raises("numeric.division_by_zero") {
        eval{length: 3s} stopped_at(period: 1s, given: 3)
    }
}

fn counted_to(const limit: i64) -> i64 {
    cache count: i64 = 0
    while {
        while {
            count += 1
            if count > limit { return }
            let doubled = 2 * count
            yield 1us: count
            yield 1us: doubled
        }
    }
}

test a_return_leaves_every_unbounded_loop {
    assert eval counted_to(limit: 2) == [_, 1, 2, 2, 4]
}

fn still() -> i64 {
    while { yield 0us: 1 }
}

test each_pass_must_advance {
    assert raises("yield.non_increasing_time") { eval{length: 3us} still() }
}

fn spent(const run_down: bool) -> i64 {
    state left: i64 = 2
    {
        let given = if run_down {
            while {
                let quotient = 1 // left
                left -= 1
            }
            0
        } else { 1 }
        yield 1us: given
    }
}

test an_unbounded_loop_in_a_value_can_fail {
    assert eval spent(run_down: false) == [_, 1]
    assert raises("numeric.division_by_zero") { eval spent(run_down: true) }
}
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 5 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
