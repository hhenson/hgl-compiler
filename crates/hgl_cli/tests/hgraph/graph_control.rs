//! Exercise lowered graph selections and composition loops on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// CTRL-4, CTRL-13, CTRL-14 and CTRL-15: run the issue's two traces and
/// check that a selected switch field can tick without its sibling.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn selection_outputs_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("selection-outputs");
    for (name, source) in [
        (
            "audit.multiple_bindings.hgl",
            include_str!("../../../hgl_hgraph/tests/fixtures/audit.multiple_bindings.hgl"),
        ),
        (
            "audit.var_and_value.hgl",
            include_str!("../../../hgl_hgraph/tests/fixtures/audit.var_and_value.hgl"),
        ),
    ] {
        write(&root, name, source);
    }
    let output = hgl_in(
        &["test", &root.to_string_lossy(), "--target", "hgraph"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 18 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-15 and FN-19: run the original nonlocal loop, a rebound source
/// local and an ordered fitted pack on hgraph.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn fixed_list_loop_sources_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("fixed-list-loop-sources");
    let file = write(
        &root,
        "audit.loop_nonlocal.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.loop_nonlocal.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-5, CTRL-15: select the first pass, a later pass, or the graph tail.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn temporal_loop_returns_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("temporal-loop-returns");
    let file = write(
        &root,
        "audit.temporal_loop_return.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.temporal_loop_return.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 7 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-5, CTRL-6, CTRL-14, CTRL-15 (#1502): a covering enum `switch`
/// with no `default` after a loop's early return, and inside a pass.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn covering_switch_loop_returns_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("covered-switch-loop-return");
    let file = write(
        &root,
        "audit.covered_switch_loop_return.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.covered_switch_loop_return.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-2, CTRL-6, FN-9, ERR-5: a wiring-time miss raises `switch.unmatched`
/// when its temporal arm is selected. A default handles a miss in that arm.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn wiring_switch_in_a_temporal_arm_runs_on_selection() {
    if !sdk_named() {
        return;
    }
    let root = scratch("wiring-switch-in-temporal-arm");
    let file = write(
        &root,
        "audit.wiring_switch_in_temporal_arm.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.wiring_switch_in_temporal_arm.hgl"),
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
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TIME-9, FN-14, FN-17, UNIT-10, UNIT-12 (#1506): injected timers after
/// same-name state-initializer locals (including alarm with designation
/// followers) and anonymous helpers whose imported capture shares a spelling
/// with a branch local compile and run on the hgraph SDK.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn disambiguated_timers_and_inherited_captures_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("disambiguated-timers-and-captures");
    let file = write(
        &root,
        "audit.disambiguated_locals.hgl",
        concat!(
            "module audit.disambiguated_locals\n",
            "\n",
            "fn scheduled_after_state_local(trigger: i64, const flag: bool) -> i64 {\n",
            "    state seed: i64 = if flag {\n",
            "        let scheduler = 10\n",
            "        scheduler\n",
            "    } else { 0 }\n",
            "    inject scheduler\n",
            "    when modified(trigger) {\n",
            "        schedule(scheduler, 1us, \"ping\")\n",
            "    }\n",
            "    when scheduled() {\n",
            "        return seed + 1\n",
            "    }\n",
            "}\n",
            "\n",
            "fn alarm_ref_after_state_local(a: i64, b: i64, const flag: bool) -> ref i64 {\n",
            "    state seed: i64 = if flag {\n",
            "        let alarm = 1\n",
            "        alarm\n",
            "    } else { 0 }\n",
            "    inject alarm\n",
            "    when modified(a) {\n",
            "        schedule(alarm, 1us)\n",
            "        return a\n",
            "    }\n",
            "    when scheduled() {\n",
            "        if seed > 0 { return b }\n",
            "        return a\n",
            "    }\n",
            "}\n",
            "\n",
            "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn through_lambda(f: const fn(i64) -> i64, input: i64) -> i64 =>\n",
            "    apply(fn(n) => if n < 0 {\n",
            "        let increment_by = 1\n",
            "        n + increment_by\n",
            "    } else {\n",
            "        f(n)\n",
            "    }, input)\n",
            "\n",
            "const fn transitive_capture(input: i64) -> i64 {\n",
            "    let increment_by = input + 1\n",
            "    return through_lambda(fn(n) => n + increment_by, input)\n",
            "}\n",
            "\n",
            "test disambiguated_scheduler_and_alarm_wake_checks {\n",
            "    assert eval{length: 3us} scheduled_after_state_local(trigger: [1], flag: true) == [_, 11]\n",
            "    assert eval{length: 3us} alarm_ref_after_state_local(a: [10, _, _], b: [20, _, 22], flag: true) == [10, 20, 22]\n",
            "}\n",
            "\n",
            "test disambiguated_inherited_capture_parameter {\n",
            "    assert transitive_capture(4) == 9\n",
            "    assert transitive_capture(-3) == -2\n",
            "}\n",
        ),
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
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
