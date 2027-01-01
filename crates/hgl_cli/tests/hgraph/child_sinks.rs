//! FN-3, hgl_spec#643, hgl-compiler#3016: a sink inside an `if` branch,
//! `switch`, `capture`, `map`, or `reduce` stays wired and runs even when
//! nothing reads the host's result, while an unread host with no sink in it
//! runs nothing.
//!
//! ERR-8 boundary: none of these tests place a sink ranked after a failing
//! node inside a `capture`.

use super::formatting::printed_cases;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module probe.sinks

export subscribe quoted(key: i64) -> i64
export publish audit(amount: i64)

fn receipt(amount: i64) { when { debug_print("paid {}", amount) } }
fn charge(x: i64) -> i64 {
    when {
        debug_print("charge {}", x)
        return x + 1
    }
}
fn bill(x: i64) -> i64 {
    receipt(x)
    return charge(x)
}
fn book(x: i64) { receipt(x) }
fn member(key: str, x: i64) -> i64 {
    receipt(x)
    return x
}

# The five graphs from hgl-compiler#3016.
fn plain(x: i64) -> i64 {
    let ignored = bill(x)
    return x
}
fn arm(x: i64) -> i64 {
    let ignored = if x >= 0 { bill(x) } else { x }
    return x
}
fn cap(x: i64) -> i64 {
    let ignored = capture(bill, x)
    return x
}
fn cap_sink(x: i64) -> i64 {
    let ignored = capture(book, x)
    return x
}
# FN-3, ERR-8: the restart option wires a sink in the outer capture's child.
fn receipt_text(s: str) { when { debug_print("paid {}", s) } }
fn bill_text(s: str) -> str {
    let seen = capture{restart: {
        receipt_text(s)
        true
    }}(slice, s, step: 1)
    return seen.value
}
fn cap_restart(s: str) -> str {
    let ignored = capture(bill_text, s)
    return s
}

# ERR-7, EXPR-35: a live zero step is still a catchable execution failure.
fn slice_error(s: str, step: i64) -> str? =>
    capture{restart: false}(slice, s, step: step).error.code

fn mapped(d: dict<str, i64>) -> dict<str, i64> {
    let ignored = map(member, d)
    return d
}

# DBG-7, MAP-12: both members tick in the same cycle.
fn tell(id: str) { when { debug_print("<{}:{}>", id, id) } }
fn show(ids: set<str>) { map(tell, ids) }
test member_lines { eval show([{"A", "B"}]) }

# Branch in a branch.
fn nested_arm(x: i64) -> i64 {
    let ignored = if x >= 0 {
        let inner = if x > 0 { bill(x) } else { x }
        x
    } else {
        x
    }
    return x
}

# Result appears read by an unused downstream chain (`let b = a + 1`).
fn unread_chain(x: i64) -> i64 {
    let a = if x >= 0 { bill(x) } else { x }
    let b = a + 1
    return x
}

# Generic child (both callback-generic and type-generic).
fn apply_in_arm(step: fn(i64) -> i64, x: i64) -> i64 {
    let ignored = if x >= 0 { step(x) } else { x }
    return x
}
fn generic_sink(x: i64) -> i64 => apply_in_arm(bill, x)
fn generic_pure(x: i64) -> i64 => apply_in_arm(charge, x)

fn log_any<T>(value: T) { when { debug_print("any {}", value) } }
fn typed_sink<T>(flag: bool, value: T) -> T {
    let ignored = if flag {
        log_any(value)
        value
    } else {
        value
    }
    return value
}
fn generic_typed(flag: bool, x: i64) -> i64 => typed_sink(flag, x)

# Unread `if` with no sink in it still runs nothing.
fn arm_no_sink(x: i64) -> i64 {
    let ignored = if x >= 0 { charge(x) } else { x }
    return x
}

# Failure of `charge` in `arm` ends the run; in `cap` it does not.
# ERR-8: `receipt` is wired before `failing_charge` and takes only `x`, so no
# sink ranks after the failing node of `capture`.
fn failing_charge(x: i64) -> i64 {
    when {
        return 10 // x
    }
}
fn failing_bill(x: i64) -> i64 {
    receipt(x)
    return failing_charge(x)
}
fn arm_fail(x: i64) -> i64 {
    let ignored = if x >= 0 { failing_bill(x) } else { x }
    return x
}
fn cap_fail(x: i64) -> i64 {
    let ignored = capture(failing_bill, x)
    return x
}

# Service calls (`subscribe` and `publish`) in unread branches.
const fn scale_keys(keys: set<i64>) -> dict<i64, i64> {
    var out: dict<i64, i64> = {:}
    for k in keys { out[k] = k * 10 }
    return out
}
fn note_keys(keys: set<i64>) {
    when {
        for k in keys { debug_print("sub {}", k) }
    }
}
fn note_published(entries: dict<requestor_id, i64>) {
    when {
        for k, v in entries { debug_print("pub {}", v) }
    }
}
adaptor desk serves quoted, audit {
    note_keys(quoted.keys)
    quoted = scale_keys(quoted.keys)
    note_published(audit.amount)
}
fn unread_subscribe(x: i64) -> i64 {
    let ignored = if x >= 0 { quoted(x) } else { x }
    return x
}
fn unread_publish(x: i64) -> i64 {
    let ignored = if x >= 0 {
        audit(x)
        x
    } else {
        x
    }
    return x
}

# Unread `switch` and `reduce` with a sink.
fn switched(x: i64) -> i64 {
    var out: i64 = x
    switch x {
        case 1: { out = bill(x) }
        default: { out = x }
    }
    return x
}
fn combine(acc: i64, item: i64) -> i64 {
    receipt(item)
    return acc + item
}
fn reduced(xs: list<i64>) -> list<i64> {
    let ignored = reduce(combine, xs, 0)
    return xs
}

# RED-9, FN-3: each fixed step owns its receipt even when both read x.
fn reduced_twice(x: i64) -> i64 {
    let xs: list<i64, 2> = [x, x]
    return reduce(combine, xs, 0)
}

test plain_case {
    assert eval plain(x: [1, 2]) == [1, 2]
}
test arm_case {
    assert eval arm(x: [1, 2]) == [1, 2]
}
test cap_case {
    assert eval cap(x: [1, 2]) == [1, 2]
}
test cap_sink_case {
    assert eval cap_sink(x: [1, 2]) == [1, 2]
}
test cap_restart_case {
    assert eval cap_restart(["a"]) == ["a"]
}
test slice_error_case {
    assert eval slice_error(["a"], [0]) == ["numeric.out_of_range"]
}
test mapped_case {
    assert eval mapped(d: [{"a": 1}, {"a": 2}]) == [{"a": 1}, {"a": 2}]
}
test nested_arm_case {
    assert eval nested_arm(x: [0, 1, 2]) == [0, 1, 2]
}
test unread_chain_case {
    assert eval unread_chain(x: [1, 2]) == [1, 2]
}
test generic_sink_case {
    assert eval generic_sink(x: [1, 2]) == [1, 2]
}
test generic_pure_case {
    assert eval generic_pure(x: [1, 2]) == [1, 2]
}
test generic_typed_case {
    assert eval generic_typed(flag: [false, true], x: [1, 2]) == [1, 2]
}
test arm_no_sink_case {
    assert eval arm_no_sink(x: [1, 2]) == [1, 2]
}
test failure_in_arm_ends_run {
    assert raises("numeric.division_by_zero") {
        eval arm_fail(x: [1, 0])
    }
}
test failure_in_cap_continues {
    assert eval cap_fail(x: [1, 0, 2]) == [1, 0, 2]
}
test service_subscribe_in_unread_branch {
    bind desk
    assert eval unread_subscribe(x: [1, 2]) == [1, 2]
}
test service_publish_in_unread_branch {
    bind desk
    assert eval unread_publish(x: [1, 2]) == [1, 2]
}
test switched_case {
    assert eval switched(x: [1, 2]) == [1, 2]
}
test separate_steps {
    assert eval reduced_twice(x: [7]) == [14]
}
test reduced_case {
    assert eval reduced(xs: [[1, 2]]) == [[1, 2]]
}

# FN-3, FN-9. Count the hooks too, including an eval with no input tick.
fn report(x: i64, const config: dict<i64, f64>) {
    start { debug_print("open") }
    when modified(x) { debug_print("read {}", x) }
    stop { debug_print("close") }
}
fn reports(x: i64, const zero: f64) {
    report(x, {1: 0.5, 2: 0.0})
    report(x, {2: zero, 1: 0.5})
}
test same_reports {
    eval reports([7, _, 8], 0.0)
    eval reports([], 0.0)
}
test different_reports { eval reports([7, _, 8], -0.0) }

# FN-6, DBG-3. The lifted writer is a sink too.
fn messages(x: i64) {
    debug_print("tick {}", x)
    debug_print("tick {}", x)
}
test shared_writer { eval messages([7, 9]) }

# FN-3, FN-6. A nullable scalar default shares with an explicit null.
const fn write_default(x: i64, y: i64? = null) { debug_print("value {}", x) }
fn write_both(x: i64, const n: i64?) {
    write_default(x)
    write_default(x, y: n)
}
test nullable_default {
    eval write_both([7], null)
    eval write_both([8], 1)
}

# FN-3, MAP-7, MAP-10. Both fixed passes call the same sink on p.
fn one(x: i64, p: i64) -> i64 {
    receipt(p)
    return x
}
fn both(xs: list<i64, 2>, p: i64) -> list<i64, 2> => map(one, xs, p)
# UNIT-5: this temporal callback has its own name.
fn tell_position(x: i64, p: i64) { receipt(p) }
fn tell_both(xs: list<i64, 2>, p: i64) { map(tell_position, xs, p) }
test fixed_sinks {
    assert eval both([[1, 2]], [7]) == [[1, 2]]
    eval tell_both([[1, 2]], [8])
}

# EXPR-2, DBG-3, MAP-5. Even a redundant join runs at wiring time.
const fn choose(n: i64) -> Join {
    debug_print("join {}", n)
    return .left
}
fn echo(x: i64) -> i64 => x
fn picked(d: dict<str, i64>, const n: i64) -> dict<str, i64> =>
    map{join: choose(n)}(echo, d)
fn restricted(d: dict<str, i64>, only: set<str>, const n: i64) -> dict<str, i64> =>
    map{keys: only, join: choose(n)}(echo, d)
test written_join {
    assert eval picked([{"a": 1}], 3) == [{"a": 1}]
    assert eval restricted([{"a": 1, "b": 2}], [{"b",}], 4) == [{"b": 2}]
}

# MAP-7, EXPR-17. A helper used as a callback and in an ordinary loop.
fn counted(x: i64) -> i64 {
    start { debug_print("open") }
    when modified(x) { return x }
    stop { debug_print("close") }
}
fn pair(item: i64, x: i64) -> i64 {
    let reads = [for j in 0..<2: counted(x)]
    return reads[0] + reads[1]
}
fn mixed_calls(xs: list<i64, 2>, x: i64) -> i64 {
    let a = map(pair, xs, x)
    let b = [for i in 0..<2: pair(xs[i], x)]
    return a[0] + a[1] + b[0] + b[1]
}
test map_and_loop {
    assert eval mixed_calls([[5, 6]], [1, 2]) == [8, 16]
}
"#;

/// Checks that `printed` has two cycles, each printing `paid n` and `charge n`
/// in either order within the cycle.
fn assert_paid_and_charge(case: &str, printed: &str, values: &[i64]) {
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.len(),
        values.len() * 2,
        "{case}: unexpected output:\n{printed}"
    );
    for (cycle, &value) in values.iter().enumerate() {
        let mut pair = vec![lines[cycle * 2], lines[cycle * 2 + 1]];
        pair.sort_unstable();
        let mut expected = vec![format!("charge {value}"), format!("paid {value}")];
        expected.sort_unstable();
        assert_eq!(pair, expected, "{case} cycle {cycle}:\n{printed}");
    }
}

/// FN-3, hgl_spec#643, hgl-compiler#3016: runs all child-sink cases on the
/// hgraph SDK and checks both return traces and printed sink lines.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn child_sinks_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let run = printed_cases("child_sinks", "probe.sinks", SOURCE, 28);

    // FN-3: neither an unused configuration nor an empty recording
    // changes the number of readers. Each eval starts a fresh graph.
    assert_eq!(
        run("same_reports"),
        "open\nread 7\nread 8\nclose\nopen\nclose\n"
    );
    assert_eq!(
        run("different_reports"),
        "open\nopen\nread 7\nread 7\nread 8\nread 8\nclose\nclose\n"
    );
    assert_eq!(run("nullable_default"), "value 7\nvalue 8\nvalue 8\n");
    assert_eq!(run("shared_writer"), "tick 7\ntick 9\n");
    assert_eq!(run("map_and_loop"), "open\nclose\n");
    assert_eq!(run("fixed_sinks"), "paid 7\npaid 8\n");
    assert_eq!(run("written_join"), "join 3\njoin 4\n");

    // Five graphs from #3016.
    assert_eq!(run("plain_case"), "paid 1\npaid 2\n");
    assert_paid_and_charge("arm_case", &run("arm_case"), &[1, 2]);
    assert_paid_and_charge("cap_case", &run("cap_case"), &[1, 2]);
    assert_eq!(run("cap_sink_case"), "paid 1\npaid 2\n");
    assert_eq!(run("cap_restart_case"), "paid a\n");
    assert_eq!(run("mapped_case"), "paid 1\npaid 2\n");

    // DBG-7, MAP-12: independent members can print in either order.
    let lines = run("member_lines");
    assert!(
        matches!(lines.as_str(), "<A:A>\n<B:B>\n" | "<B:B>\n<A:A>\n"),
        "{lines:?}"
    );

    // Branch in a branch, `let b = a + 1`, generic children, unread no-sink `if`.
    assert_paid_and_charge("nested_arm_case", &run("nested_arm_case"), &[1, 2]);
    assert_paid_and_charge("unread_chain_case", &run("unread_chain_case"), &[1, 2]);
    assert_paid_and_charge("generic_sink_case", &run("generic_sink_case"), &[1, 2]);
    assert_eq!(run("generic_pure_case"), "");
    assert_eq!(run("generic_typed_case"), "any 2\n");
    assert_eq!(run("arm_no_sink_case"), "");

    // Service calls in unread branches.
    assert_eq!(run("service_subscribe_in_unread_branch"), "sub 1\nsub 2\n");
    assert_eq!(run("service_publish_in_unread_branch"), "pub 1\npub 2\n");

    // Unread `switch` and `reduce` with sinks.
    assert_paid_and_charge("switched_case", &run("switched_case"), &[1]);
    assert_eq!(run("reduced_case"), "paid 1\npaid 2\n");

    // RED-9, FN-3: the sum alone would miss a shared sink.
    assert_eq!(run("separate_steps"), "paid 7\npaid 7\n");
}

/// FN-3, hgl_spec#643, hgl-compiler#3016: verifies `SOURCE` emits cleanly on
/// `--target hgraph` with `::hglrt::keep` on every sink-holding host even
/// without the C++ SDK.
#[test]
fn child_sinks_source_emits_cleanly() {
    let root = scratch("child_sinks_emit");
    let file = write(&root, "probe.sinks.hgl", SOURCE);
    let out_dir = root.join("emitted");
    let out_arg = argument(&out_dir);
    let output = hgl_in(
        &["emit", &file, "--target", "hgraph", "--out", &out_arg],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    let unit = std::fs::read_to_string(out_dir.join("modules/mod-probe-sinks.cpp"))
        .expect("emitted C++ module");
    assert!(unit.contains("::hglrt::keep("), "{unit}");
}
