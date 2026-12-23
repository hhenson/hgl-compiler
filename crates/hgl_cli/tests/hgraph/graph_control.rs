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

/// CTRL-2, CTRL-13, CTRL-14, FN-9: a branch composed as it is selected gives
/// what a selection in it gives, beside a branch that computes its result
/// (#2683).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_deferred_arm_beside_a_computed_arm_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("deferred-arms");
    let file = write(
        &root,
        "demo.deferred_arms.hgl",
        include_str!("../fixtures/demo.deferred_arms.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 9 passed, 0 failed, 0 not run\n"),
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

/// CTRL-2, FN-9, RUN-4, UNIT-7 (#2125): an unselected temporal arm whose
/// construction leaves out a field with a fallible default (a zone not in
/// the catalogue, a `set<any>` holding an `f64`, an enum from no member's
/// number) does not fail the parent's construction. Selected, the arm
/// raises `enum.no_member` and `key.unstable`, and the zone fails with the
/// run provider's message (LEX-12).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn omitted_fallible_field_defaults_run_on_selection() {
    if !sdk_named() {
        return;
    }
    let root = scratch("omitted-fallible-field-default");
    let file = write(
        &root,
        "audit.omitted_fallible_field_default.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.omitted_fallible_field_default.hgl"),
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

    let zoned = write(
        &root,
        "audit.selected_zone_default.hgl",
        concat!(
            "module audit.selected_zone_default\n",
            "struct BadZone { zone: timezone = @[Nowhere/Atlantis] }\n",
            "fn zoned(value: i64, const at: BadZone) -> i64 { when { return value } }\n",
            "fn bad_zone(open: bool, n: i64) -> i64 {\n",
            "    if open { return zoned(n, BadZone()) }\n",
            "    return 0\n",
            "}\n",
            "test selected_bad_zone {\n",
            "    assert eval bad_zone(open: [false, true], n: [1]) == [0, 1]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &zoned, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let row = format!(
        "FAILED   executable  audit.selected_zone_default::selected_bad_zone\n    {zoned}:"
    );
    let at = stdout
        .find(&row)
        .unwrap_or_else(|| panic!("{row}\n{stdout}"));
    let reason = stdout[at + row.len()..].lines().next().unwrap_or_default();
    assert!(
        reason.contains("the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 0 passed, 1 failed, 0 not run\n"),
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

/// CTRL-2, TIME-10, FN-16 (core's END-10, #2051): preserve captured `ref`
/// designations across branch/switch boundaries, including nested forwarding
/// graphs, sink branches, mixed `ref`/ordinary readers, plain inputs with no
/// initial value, empty relay designations, and `modified(x)` followers.
/// The `ref_start` suite covers active `when valid([])` startup checks (#2050).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn switch_reference_designations_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("switch-reference-designations");
    let file = write(
        &root,
        "review.across.hgl",
        concat!(
            "module review.across\n",
            "\n",
            "struct Pair {\n",
            "    left: i64\n",
            "    right: i64\n",
            "}\n",
            "\n",
            "fn pick(sel: i64, a: i64) -> ref i64 {\n",
            "    inject out\n",
            "    when modified(sel) && valid([]) {\n",
            "        if sel == 1 { return a }\n",
            "        if sel == 2 { invalidate(out) }\n",
            "    }\n",
            "}\n",
            "\n",
            "fn pick2(sel: i64, a: i64, b: i64) -> ref i64 {\n",
            "    inject out\n",
            "    when modified(sel) && valid([]) {\n",
            "        if sel == 1 { return a }\n",
            "        if sel == 2 { return b }\n",
            "        if sel == 3 { invalidate(out) }\n",
            "    }\n",
            "}\n",
            "\n",
            "fn relay_ref(trigger: i64, ref x: i64) -> ref i64 {\n",
            "    when modified(trigger) { return x }\n",
            "}\n",
            "\n",
            "fn presence(probe: i64, ref x: i64) -> bool {\n",
            "    when modified(probe) { return valid(x) }\n",
            "}\n",
            "\n",
            "fn read_ord(probe: i64, x: i64) -> bool {\n",
            "    when modified(probe) && valid([]) { return valid(x) }\n",
            "}\n",
            "\n",
            "fn count_ref_switches(ref x: i64) -> i64 {\n",
            "    state n: i64 = 0\n",
            "    when modified(x) {\n",
            "        n = n + 1\n",
            "        return n\n",
            "    }\n",
            "}\n",
            "\n",
            "fn present(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
            "    let x = pick(sel, a)\n",
            "    if open { presence(probe, x) }\n",
            "}\n",
            "\n",
            "fn present_empty_relay(open: bool, sel: i64, trigger: i64, a: i64, probe: i64) -> bool {\n",
            "    let raw = pick(sel, a)\n",
            "    let x = relay_ref(trigger, raw)\n",
            "    if open { presence(probe, x) }\n",
            "}\n",
            "\n",
            "fn follow_switch_count(open: bool, sel: i64, a: i64, b: i64) -> i64 {\n",
            "    let x = pick2(sel, a, b)\n",
            "    if open { count_ref_switches(x) }\n",
            "}\n",
            "\n",
            "fn mixed_one(open: bool, show: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
            "    let x = pick(sel, a)\n",
            "    if open {\n",
            "        if show { presence(probe, x) } else { read_ord(probe, x) }\n",
            "    }\n",
            "}\n",
            "\n",
            "fn inner(show: bool, x: i64, probe: i64) -> bool {\n",
            "    if show { presence(probe, x) }\n",
            "}\n",
            "\n",
            "fn through(open: bool, show: bool, x: i64, probe: i64) -> bool {\n",
            "    if open { inner(show, x, probe) }\n",
            "}\n",
            "\n",
            "fn nested(open: bool, show: bool, sel: i64, a: i64, probe: i64) -> bool =>\n",
            "    through(open, show, pick(sel, a), probe)\n",
            "\n",
            "fn inner_mixed(show: bool, x: i64, probe: i64) -> bool {\n",
            "    if show { presence(probe, x) } else { read_ord(probe, x) }\n",
            "}\n",
            "\n",
            "fn through_mixed(open: bool, show: bool, x: i64, probe: i64) -> bool {\n",
            "    if open { inner_mixed(show, x, probe) }\n",
            "}\n",
            "\n",
            "fn nested_mixed(open: bool, show: bool, sel: i64, a: i64, probe: i64) -> bool =>\n",
            "    through_mixed(open, show, pick(sel, a), probe)\n",
            "\n",
            "fn record_init(trigger: i64) {\n",
            "    inject global_state\n",
            "    when modified(trigger) { put(global_state, \"seen\", true) }\n",
            "}\n",
            "\n",
            "fn record_presence(probe: i64, ref x: i64) {\n",
            "    inject global_state\n",
            "    when modified(probe) { put(global_state, \"seen\", valid(x)) }\n",
            "}\n",
            "\n",
            "fn read_store(tick: i64) -> bool {\n",
            "    inject global_state\n",
            "    when modified(tick) { return get<bool>(global_state, \"seen\") }\n",
            "}\n",
            "\n",
            "fn sink_graph(open: bool, sel: i64, a: i64, init: i64, probe: i64, tick: i64) -> bool {\n",
            "    record_init(init)\n",
            "    let x = pick(sel, a)\n",
            "    if open { record_presence(probe, x) }\n",
            "    return read_store(tick)\n",
            "}\n",
            "\n",
            "fn pick_pair(sel: i64, p: Pair) -> ref Pair {\n",
            "    inject out\n",
            "    when modified(sel) && valid([]) {\n",
            "        if sel == 1 { return p }\n",
            "        if sel == 2 { invalidate(out) }\n",
            "    }\n",
            "}\n",
            "\n",
            "fn presence_pair(probe: i64, ref p: Pair) -> bool {\n",
            "    when modified(probe) { return valid(p) }\n",
            "}\n",
            "\n",
            "fn presence_opt(probe: i64, ref x: i64?) -> bool {\n",
            "    when modified(probe) { return valid(x) }\n",
            "}\n",
            "\n",
            "fn widen_i64(x: i64) -> i64? => x\n",
            "\n",
            "fn plain_widened_inside(open: bool, x: i64, probe: i64) -> bool {\n",
            "    if open { presence_opt(probe, x) }\n",
            "}\n",
            "\n",
            "fn plain_widened_call(open: bool, x: i64, probe: i64) -> bool {\n",
            "    if open { presence_opt(probe, widen_i64(x)) }\n",
            "}\n",
            "\n",
            "fn plain_widened_let(open: bool, x: i64, probe: i64) -> bool {\n",
            "    if open {\n",
            "        let y: i64? = x\n",
            "        presence_opt(probe, y)\n",
            "    }\n",
            "}\n",
            "\n",
            "fn mixed_plain_and_widened(open: bool, x: i64, probe: i64) -> bool {\n",
            "    if open { presence(probe, x) } else { presence_opt(probe, x) }\n",
            "}\n",
            "\n",
            "fn route_list(idx: i64, ref items: list<i64, 3>) -> ref i64 {\n",
            "    when valid(idx) { return items[idx] }\n",
            "}\n",
            "\n",
            "fn presence_list2(probe: i64, ref items: list<i64, 2>) -> bool {\n",
            "    when modified(probe) { return valid(items) }\n",
            "}\n",
            "\n",
            "fn presence_list3(probe: i64, ref items: list<i64, 3>) -> bool {\n",
            "    when modified(probe) { return valid(items) }\n",
            "}\n",
            "\n",
            "fn route_list_branch(open: bool, idx: i64, items: list<i64, 3>) -> i64 {\n",
            "    if open { route_list(idx, items) }\n",
            "}\n",
            "\n",
            "fn route_pair(probe: i64, ref p: Pair, fallback: i64) -> ref i64 {\n",
            "    when modified(probe) {\n",
            "        if valid(p) { return p.left }\n",
            "        return fallback\n",
            "    }\n",
            "}\n",
            "\n",
            "fn route_pair_branch(open: bool, sel: i64, raw: Pair, fallback: i64, probe: i64) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open { route_pair(probe, p, fallback) }\n",
            "}\n",
            "\n",
            "fn route_pair_choice(open: bool, sel: i64, raw: Pair, fallback: i64, probe: i64, const use_p: bool) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open { route_pair(probe, if use_p { p } else { raw }, fallback) }\n",
            "}\n",
            "\n",
            "fn project_choice_in_branch(open: bool, sel: i64, raw: Pair, probe: i64, const use_p: bool) -> bool {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        presence(probe, (if use_p { p } else { raw }).left)\n",
            "    } else {\n",
            "        presence_pair(probe, p)\n",
            "    }\n",
            "}\n",
            "\n",
            "fn route2(probe: i64, ref a: Pair, ref b: Pair) -> ref i64 {\n",
            "    when modified(probe) {\n",
            "        if valid(a) { return a.left }\n",
            "        return b.left\n",
            "    }\n",
            "}\n",
            "\n",
            "fn visit_pair(p: Pair) -> Pair {\n",
            "    inject global_state\n",
            "    let count = get<i64>(global_state, \"visits\") + 1\n",
            "    put(global_state, \"visits\", count)\n",
            "    return p\n",
            "}\n",
            "\n",
            "fn read_visits(tick: i64) -> i64 {\n",
            "    inject global_state\n",
            "    when modified(tick) { return get<i64>(global_state, \"visits\") }\n",
            "}\n",
            "\n",
            "fn route2_visit_branch(open: bool, sel: i64, raw: Pair, probe: i64, tick: i64, const flag: bool) -> i64 {\n",
            "    inject global_state\n",
            "    put(global_state, \"visits\", 0)\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        let _r = route2(probe, p, if flag { visit_pair(raw) } else { raw })\n",
            "    }\n",
            "    return read_visits(tick)\n",
            "}\n",
            "\n",
            "fn mixed_route_list(open: bool, idx: i64, items: list<i64, 3>, probe: i64) -> bool {\n",
            "    if open { presence_list3(probe, items) } else { read_ord(probe, route_list(idx, items)) }\n",
            "}\n",
            "\n",
            "fn id_pair(p: Pair) -> Pair => p\n",
            "\n",
            "fn rebind_var_in_non_projecting_arm(open: bool, raw: Pair, other: Pair, probe: i64) -> bool {\n",
            "    var p = raw\n",
            "    if open {\n",
            "        p = other\n",
            "        return presence_pair(probe, p)\n",
            "    } else {\n",
            "        return read_ord(probe, p.left)\n",
            "    }\n",
            "}\n",
            "\n",
            "fn rebind_var_in_projecting_arm(open: bool, sel: i64, raw: Pair) -> bool {\n",
            "    var p = raw\n",
            "    if open {\n",
            "        let tick = p.left\n",
            "        p = pick_pair(sel, raw)\n",
            "        presence_pair(tick, p)\n",
            "    }\n",
            "}\n",
            "\n",
            "const fn ref_and_proj(a: bool, b: bool) -> i64 => (if a { 2 } else { 0 }) + (if b { 1 } else { 0 })\n",
            "\n",
            "fn alias_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        let y = p\n",
            "        ref_and_proj(presence_pair(probe, y), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn id_pair_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        let y = id_pair(p)\n",
            "        ref_and_proj(presence_pair(probe, y), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn direct_id_pair_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        ref_and_proj(presence_pair(probe, id_pair(p)), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn id_pair_project_alias(open: bool, sel: i64, raw: Pair, probe: i64) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        let y = id_pair(p)\n",
            "        ref_and_proj(presence_pair(probe, y), read_ord(probe, y.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn mixed_list_ref_and_for(open: bool, items: list<i64, 2>, probe: i64) -> bool {\n",
            "    if open {\n",
            "        return presence_list2(probe, items)\n",
            "    } else {\n",
            "        var total = probe - probe\n",
            "        for item in items {\n",
            "            total = total + item\n",
            "        }\n",
            "        return read_ord(probe, total)\n",
            "    }\n",
            "}\n",
            "\n",
            "fn mixed_list_ref_and_comprehension(open: bool, items: list<i64, 2>, probe: i64) -> bool {\n",
            "    if open {\n",
            "        return presence_list2(probe, items)\n",
            "    } else {\n",
            "        let bumped = [for item in items: item + 1]\n",
            "        return read_ord(probe, bumped[0])\n",
            "    }\n",
            "}\n",
            "\n",
            "fn mixed_plain_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
            "    if open { presence_pair(probe, p) } else { read_ord(probe, p.left) }\n",
            "}\n",
            "\n",
            "fn nested_alias_value_only(open: bool, show: bool, p: Pair, probe: i64) -> bool {\n",
            "    if open {\n",
            "        presence_pair(probe, p)\n",
            "    } else {\n",
            "        if show {\n",
            "            let y = p\n",
            "            read_ord(probe, y.left)\n",
            "        }\n",
            "    }\n",
            "}\n",
            "\n",
            "fn assign_dual_to_captured_var(open: bool, sel: i64, raw: Pair, probe: i64) -> i64 {\n",
            "    var p = raw\n",
            "    let q = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        p = q\n",
            "        ref_and_proj(presence_pair(probe, p), read_ord(probe, q.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn record_pair_presence(probe: i64, ref p: Pair) {\n",
            "    inject global_state\n",
            "    when modified(probe) { put(global_state, \"seen_pair\", valid(p)) }\n",
            "}\n",
            "\n",
            "fn first_pair(a: Pair, b: Pair) -> Pair => a\n",
            "\n",
            "fn tap_pair(probe: i64, p: Pair) -> Pair {\n",
            "    record_pair_presence(probe, p)\n",
            "    return p\n",
            "}\n",
            "\n",
            "fn wrap_tap_pair(probe: i64, p: Pair) -> Pair => first_pair(p, tap_pair(probe, p))\n",
            "\n",
            "fn wrap_tap_other(probe: i64, p: Pair, other: Pair) -> Pair => first_pair(p, tap_pair(probe, other))\n",
            "\n",
            "fn wrap_tap_other_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        ref_and_proj(presence_pair(probe, wrap_tap_other(probe, p, raw)), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn project_wrap_tap_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
            "    if open { read_ord(probe, wrap_tap_pair(probe, p).left) }\n",
            "}\n",
            "\n",
            "fn project_wrap_tap_id_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
            "    if open { read_ord(probe, wrap_tap_pair(probe, id_pair(p)).left) }\n",
            "}\n",
            "\n",
            "fn project_tap_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
            "    if open { read_ord(probe, tap_pair(probe, p).left) }\n",
            "}\n",
            "\n",
            "fn peek(p: Pair, q: Pair) -> Pair => first_pair(p, tap_pair(p.left, q))\n",
            "\n",
            "fn peek_in_ref_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open { presence_pair(probe, peek(p, raw)) }\n",
            "}\n",
            "\n",
            "fn choose_pair(const flag: bool, a: Pair, b: Pair) -> Pair => if flag { a } else { b }\n",
            "\n",
            "fn choose_pair_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64, const use_p: bool) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        ref_and_proj(presence_pair(probe, choose_pair(use_p, p, raw)), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn choose_pair_let_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64, const use_p: bool) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        let y = choose_pair(use_p, p, raw)\n",
            "        ref_and_proj(presence_pair(probe, y), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn choose_pair_if_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64, const pick_choose: bool, const use_p: bool) -> i64 {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        ref_and_proj(presence_pair(probe, if pick_choose { choose_pair(use_p, p, raw) } else { p }), read_ord(probe, p.left))\n",
            "    }\n",
            "}\n",
            "\n",
            "fn record_init_pair(trigger: i64) {\n",
            "    inject global_state\n",
            "    when modified(trigger) { put(global_state, \"seen_pair\", true) }\n",
            "}\n",
            "\n",
            "fn read_store_pair(tick: i64) -> bool {\n",
            "    inject global_state\n",
            "    when modified(tick) { return get<bool>(global_state, \"seen_pair\") }\n",
            "}\n",
            "\n",
            "fn wrap_tap_in_projecting_arm(open: bool, sel: i64, raw: Pair, init: i64, probe: i64, tick: i64) -> bool {\n",
            "    record_init_pair(init)\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open {\n",
            "        let _w = wrap_tap_pair(probe, p)\n",
            "        let _proj = read_ord(probe, p.left)\n",
            "    }\n",
            "    return read_store_pair(tick)\n",
            "}\n",
            "\n",
            "fn mixed_ref_pair(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
            "    let p = pick_pair(sel, raw)\n",
            "    if open { presence_pair(probe, p) } else { read_ord(probe, p.left) }\n",
            "}\n",
            "\n",
            "fn same_branch_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
            "    if open {\n",
            "        let a = presence_pair(probe, p)\n",
            "        let b = read_ord(probe, p.left)\n",
            "        a && b\n",
            "    }\n",
            "}\n",
            "\n",
            "fn present_pair(open: bool, sel: i64, p: Pair, probe: i64) -> bool {\n",
            "    let x = pick_pair(sel, p)\n",
            "    if open { presence_pair(probe, x) }\n",
            "}\n",
            "\n",
            "test presence_over_edge {\n",
            "    assert eval present(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], a: [7,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "}\n",
            "\n",
            "test live_target_no_payload {\n",
            "    assert eval present(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], a: [_,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "}\n",
            "\n",
            "test new_branch_samples_held_ref {\n",
            "    assert eval present(open: [false,true,false,true,false,true], sel: [1,_,_,2,_,1], a: [7,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,true,_,false,_,true]\n",
            "}\n",
            "\n",
            "test relay_returning_empty {\n",
            "    assert eval present_empty_relay(open: [false,true,_,_,_], sel: [0,0,1,2,0], trigger: [0,1,2,3,4], a: [7,_,_,_,_], probe: [1,2,3,4,5]) ==\n",
            "        [_,true,true,true,true]\n",
            "}\n",
            "\n",
            "test switch_same_value_and_ignore_payload_and_repeat {\n",
            "    assert eval follow_switch_count(open: [true,_,_,_,_,_,_], sel: [1,_,1,2,_,_,1], a: [7,_,_,_,_,8,_], b: [7,_,_,_,9,_,_]) ==\n",
            "        [1,_,_,2,_,_,3]\n",
            "}\n",
            "\n",
            "test mixed_one_ref_and_ord {\n",
            "    assert eval mixed_one(open: [false,true,_,_,_,_], show: [true,_,_,_,_,_], sel: [0,0,1,2,0,1], a: [_,_,7,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "    assert eval mixed_one(open: [false,true,_,_,_,_], show: [false,_,_,_,_,_], sel: [0,0,1,1,2,1], a: [_,_,_,7,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,false,true,false,true]\n",
            "}\n",
            "\n",
            "test nested_not_written_and_clears {\n",
            "    assert eval nested(open: [false,true,_,_,_,_], show: [true,_,_,_,_,_], sel: [0,0,1,2,0,1], a: [7,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "    assert eval nested(open: [true,true,false,true,_,_], show: [true,_,_,_,_,_], sel: [1,_,2,_,1,_], a: [7,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [true,true,_,false,true,true]\n",
            "    assert eval nested(open: [true,_,_,_,_,_], show: [true,false,true,_,_,_], sel: [1,2,_,_,1,_], a: [7,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [true,_,false,false,true,true]\n",
            "}\n",
            "\n",
            "test plain_input_no_initial_value {\n",
            "    assert eval through(open: [false,true,_,_,_], show: [true,_,_,_,_], x: [_,_,_,7,_], probe: [1,2,3,4,5]) ==\n",
            "        [_,true,true,true,true]\n",
            "}\n",
            "\n",
            "test nested_mixed_ref_and_ord {\n",
            "    assert eval nested_mixed(open: [false,true,_,_,_,_], show: [true,_,_,_,_,_], sel: [0,0,1,2,0,1], a: [_,_,7,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "    assert eval nested_mixed(open: [false,true,_,_,_,_], show: [false,_,_,_,_,_], sel: [0,0,1,1,2,1], a: [_,_,_,7,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,false,true,false,true]\n",
            "}\n",
            "\n",
            "test sink_branch_no_result {\n",
            "    assert eval sink_graph(open: [false,true,_,_,_], sel: [0,0,1,2,_], a: [7,_,_,_,_], init: [1,_,_,_,_], probe: [_,1,2,3,_], tick: [_,_,1,2,3]) ==\n",
            "        [_,_,false,true,false]\n",
            "}\n",
            "\n",
            "test struct_ref_across_branch {\n",
            "    assert eval present_pair(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], p: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "}\n",
            "\n",
            "test plain_widened_inside_branch {\n",
            "    assert eval plain_widened_inside(open: [false,true,_,_], x: [_,_,7,_], probe: [1,2,3,4]) ==\n",
            "        [_,true,true,true]\n",
            "}\n",
            "\n",
            "test mixed_pair_ref_and_projection {\n",
            "    assert eval mixed_plain_pair(open: [false,true,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [false,true,true,true]\n",
            "    assert eval mixed_plain_pair(open: [false,_,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [false,false,true,true]\n",
            "    assert eval mixed_ref_pair(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [false,false,true,false,false,true]\n",
            "    assert eval mixed_ref_pair(open: [false,_,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [false,false,true,false,false,true]\n",
            "    assert eval same_branch_pair(open: [false,true,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [_,false,true,true]\n",
            "}\n",
            "\n",
            "test plain_widened_call_and_let {\n",
            "    assert eval plain_widened_call(open: [false,true,_,_], x: [_,_,7,_], probe: [1,2,3,4]) ==\n",
            "        [_,true,true,true]\n",
            "    assert eval plain_widened_let(open: [false,true,_,_], x: [_,_,7,_], probe: [1,2,3,4]) ==\n",
            "        [_,true,true,true]\n",
            "}\n",
            "\n",
            "test mixed_plain_and_widened_ref {\n",
            "    assert eval mixed_plain_and_widened(open: [false,true,_,_], x: [_,_,7,_], probe: [1,2,3,4]) ==\n",
            "        [true,true,true,true]\n",
            "    assert eval mixed_plain_and_widened(open: [true,false,_,_], x: [_,_,7,_], probe: [1,2,3,4]) ==\n",
            "        [true,true,true,true]\n",
            "}\n",
            "\n",
            "test route_fixed_list_branch {\n",
            "    assert eval route_list_branch(open: [false,true,_,_], idx: [0,1,2,0], items: [[10,20,30],_,_,_]) ==\n",
            "        [_,20,30,10]\n",
            "    assert eval mixed_route_list(open: [false,true,_,_], idx: [0,1,2,0], items: [_,_,[10,20,30],_], probe: [1,2,3,4]) ==\n",
            "        [false,true,true,true]\n",
            "    assert eval mixed_route_list(open: [true,false,_,_], idx: [0,1,2,0], items: [_,_,[10,20,30],_], probe: [1,2,3,4]) ==\n",
            "        [true,false,true,true]\n",
            "}\n",
            "\n",
            "test rebind_var_non_projecting_arm {\n",
            "    assert eval rebind_var_in_non_projecting_arm(open: [false,true,_,_], raw: [_,_,Pair(left: 1, right: 2),_], other: [_,_,_,Pair(left: 3, right: 4)], probe: [1,2,3,4]) ==\n",
            "        [false,true,true,true]\n",
            "}\n",
            "\n",
            "test rebind_var_projecting_arm {\n",
            "    assert eval rebind_var_in_projecting_arm(open: [false,true,_,_,_], sel: [0,0,1,2,0], raw: [Pair(left: 1, right: 2),Pair(left: 2, right: 2),Pair(left: 3, right: 2),Pair(left: 4, right: 2),Pair(left: 5, right: 2)]) ==\n",
            "        [_,false,true,false,false]\n",
            "}\n",
            "\n",
            "test alias_and_id_pair_in_projecting_arm {\n",
            "    assert eval alias_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,0,3,0,0,3]\n",
            "    assert eval id_pair_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,0,3,0,0,3]\n",
            "    assert eval direct_id_pair_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,0,3,0,0,3]\n",
            "    assert eval id_pair_project_alias(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,0,3,0,0,3]\n",
            "}\n",
            "\n",
            "test mixed_list_ref_and_iteration {\n",
            "    assert eval mixed_list_ref_and_for(open: [false,true,_,_], items: [_,_,[1,2],_], probe: [1,2,3,4]) ==\n",
            "        [false,true,true,true]\n",
            "    assert eval mixed_list_ref_and_for(open: [true,false,_,_], items: [_,_,[1,2],_], probe: [1,2,3,4]) ==\n",
            "        [true,false,true,true]\n",
            "    assert eval mixed_list_ref_and_comprehension(open: [false,true,_,_], items: [_,_,[1,2],_], probe: [1,2,3,4]) ==\n",
            "        [false,true,true,true]\n",
            "    assert eval mixed_list_ref_and_comprehension(open: [true,false,_,_], items: [_,_,[1,2],_], probe: [1,2,3,4]) ==\n",
            "        [true,false,true,true]\n",
            "}\n",
            "\n",
            "test nested_alias_value_only_branch {\n",
            "    assert eval nested_alias_value_only(open: [false,true,_,_], show: [true,_,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [false,true,true,true]\n",
            "}\n",
            "\n",
            "test assign_dual_to_captured_var_branch {\n",
            "    assert eval assign_dual_to_captured_var(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,0,3,0,0,3]\n",
            "}\n",
            "\n",
            "test wrap_tap_sibling_ref_demand {\n",
            "    assert eval wrap_tap_in_projecting_arm(open: [false,true,_,_,_], sel: [0,0,1,2,_], raw: [Pair(left: 1, right: 2),_,_,_,_], init: [1,_,_,_,_], probe: [_,1,2,3,_], tick: [_,_,1,2,3]) ==\n",
            "        [_,_,false,true,false]\n",
            "}\n",
            "\n",
            "test route_pair_split_ref_and_field_follower {\n",
            "    assert eval route_pair_branch(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 10, right: 20),_,_,_,_,_], fallback: [99,_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,99,10,99,_,10]\n",
            "}\n",
            "\n",
            "test wrap_tap_other_preserves_return_ref {\n",
            "    assert eval wrap_tap_other_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,0,3,0,0,3]\n",
            "}\n",
            "\n",
            "test route_pair_wiring_time_choice {\n",
            "    assert eval route_pair_choice(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 10, right: 20),_,_,_,_,_], fallback: [99,_,_,_,_,_], probe: [1,2,3,4,5,6], use_p: true) ==\n",
            "        [_,99,10,99,_,10]\n",
            "    assert eval route_pair_choice(open: [false,true,_,_], sel: [0,0,0,0], raw: [Pair(left: 10, right: 20),_,_,_], fallback: [99,_,_,_], probe: [1,2,3,4], use_p: false) ==\n",
            "        [_,10,_,_]\n",
            "}\n",
            "\n",
            "test route2_visit_runs_once {\n",
            "    assert eval route2_visit_branch(open: [false,true,_], sel: [0,0,1], raw: [Pair(left: 10, right: 20),_,_], probe: [1,2,3], tick: [_,_,1], flag: true) ==\n",
            "        [_,_,1]\n",
            "}\n",
            "\n",
            "test project_choice_discards_parent_ref {\n",
            "    assert eval project_choice_in_branch(open: [false,true,_,_], sel: [0,0,1,2], raw: [Pair(left: 10, right: 20),_,_,_], probe: [1,2,3,4], use_p: true) ==\n",
            "        [false,true,true,true]\n",
            "    assert eval project_choice_in_branch(open: [false,true,_,_], sel: [0,0,1,2], raw: [Pair(left: 10, right: 20),_,_,_], probe: [1,2,3,4], use_p: false) ==\n",
            "        [false,true,true,true]\n",
            "}\n",
            "\n",
            "test project_wrap_tap_pair_uses_value_port {\n",
            "    assert eval project_wrap_tap_pair(open: [false,true,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [_,false,true,true]\n",
            "}\n",
            "\n",
            "test project_wrap_tap_id_pair_uses_value_port {\n",
            "    assert eval project_wrap_tap_id_pair(open: [false,true,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [_,false,true,true]\n",
            "}\n",
            "\n",
            "test project_tap_pair_uses_value_port {\n",
            "    assert eval project_tap_pair(open: [false,true,_,_], p: [_,_,Pair(left: 1, right: 2),_], probe: [1,2,3,4]) ==\n",
            "        [_,false,true,true]\n",
            "}\n",
            "\n",
            "test peek_keeps_projected_value_port {\n",
            "    assert eval peek_in_ref_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6]) ==\n",
            "        [_,false,true,false,false,true]\n",
            "}\n",
            "\n",
            "test choose_pair_forwards_ref_demand {\n",
            "    assert eval choose_pair_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], use_p: true) ==\n",
            "        [_,0,3,0,0,3]\n",
            "    assert eval choose_pair_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], use_p: false) ==\n",
            "        [_,2,3,2,2,3]\n",
            "}\n",
            "\n",
            "test choose_pair_let_forwards_ref_demand {\n",
            "    assert eval choose_pair_let_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], use_p: true) ==\n",
            "        [_,0,3,0,0,3]\n",
            "    assert eval choose_pair_let_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], use_p: false) ==\n",
            "        [_,2,3,2,2,3]\n",
            "}\n",
            "\n",
            "test choose_pair_if_forwards_ref_demand {\n",
            "    assert eval choose_pair_if_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], pick_choose: true, use_p: true) ==\n",
            "        [_,0,3,0,0,3]\n",
            "    assert eval choose_pair_if_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], pick_choose: true, use_p: false) ==\n",
            "        [_,2,3,2,2,3]\n",
            "    assert eval choose_pair_if_in_projecting_arm(open: [false,true,_,_,_,_], sel: [0,0,1,2,0,1], raw: [Pair(left: 1, right: 2),_,_,_,_,_], probe: [1,2,3,4,5,6], pick_choose: false, use_p: false) ==\n",
            "        [_,0,3,0,0,3]\n",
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
        stdout.ends_with("executable cases: 35 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-1/2/4/5/13/14/15, EXPR-2/7/17, TIME-10, FN-16, END-10: check the traces behind
/// the wiring assertions in hgl_hgraph's switch_references tests.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn branch_local_routes_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("branch-local-routes");
    let file = write(
        &root,
        "review.routes.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/review.routes.hgl"),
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
        stdout.ends_with("executable cases: 12 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// ERR-7, TIME-10, FN-16, TIME-3, FN-20, END-4 and END-10 (#2105): a `ref`
/// result passed into `capture` keeps its designation across the boundary,
/// on both routes where the child also projects it, through nested
/// captures, branches, forwarding graphs, unchanged returns, named
/// wiring-time choices and reordered named arguments.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn capture_routes_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("capture-routes");
    let file = write(
        &root,
        "review.capture_routes.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/review.capture_routes.hgl"),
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
        stdout.ends_with("executable cases: 83 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-2, TIME-10, FN-14, FN-16, MAP-2, RED-5 and END-10 (#2120): an
/// anonymous function that both projects a connection and gives it to a
/// `ref` reader keeps its designation, as a parameter and as a capture,
/// called, mapped and folded, in and out of a branch. A fold in a branch
/// reads its ordinary captures, and any fold a struct or fixed list made of
/// separate connections (EXPR-9, EXPR-15, #2614). The callback of a map reads
/// a part of one (EXPR-7, #2617).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn anonymous_routes_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("anonymous-routes");
    let file = write(
        &root,
        "review.anonymous_routes.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/review.anonymous_routes.hgl"),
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
        stdout.ends_with("executable cases: 96 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TIME-10, FN-16 and END-10 (#2618): a struct, tuple or fixed list made of
/// separate connections (EXPR-9, EXPR-15), given to a `ref` reader directly,
/// through a map, a branch, a `capture` or a `ref` result, is a designation
/// from the first cycle. It is made once, and an ordinary reader observes the
/// parts through it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn made_references_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("made-references");
    let file = write(
        &root,
        "review.made_references.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/review.made_references.hgl"),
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
        stdout.ends_with("executable cases: 23 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
