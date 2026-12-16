//! TIME-5's passive inputs in `stop`, run through the C++ emitter and
//! native runtime (hgl-compiler#1794).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases. Each `1 // 0` fails its case with `numeric.division_by_zero`
/// where the activity read is not what the rule says: `stop` sees every
/// input passive (TIME-5), and a `when` sees the binding's own activity
/// (END-5, TIME-9). `asking` is the issue's naturally active binding;
/// `sampled` activates its passive binding in evaluation; `released`
/// passivates a binding its second handler makes active, read just before
/// and after, the control that held before the fix. `released`'s clock
/// ticks once, so its first read sees the declared activity.
const SOURCE: &str = r#"module audit.stop_activity

fn asking(value: i64) -> i64 {
    when {
        if !is_active(value) { let n = 1 // 0 }
        return value
    }
    stop { if is_active(value) { let n = 1 // 0 } }
}

fn sampled(clock: i64, sample: i64) -> i64 {
    when modified(clock) {
        activate(sample)
        if !is_active(sample) || !is_active(clock) { let n = 1 // 0 }
        return clock
    }
    stop { if is_active(sample) || is_active(clock) { let n = 1 // 0 } }
}

fn released(clock: i64, sample: i64) -> i64 {
    when modified(clock) {
        if !is_active(sample) { let n = 1 // 0 }
        passivate(sample)
        if is_active(sample) { let n = 1 // 0 }
        return clock
    }
    when modified(sample) {}
    stop { if is_active(sample) { let n = 1 // 0 } }
}

test a_naturally_active_input_is_passive_in_stop {
    assert eval asking(value: [1]) == [1]
}

test an_activated_input_is_passive_in_stop {
    assert eval sampled(clock: [1, 2], sample: [5, _]) == [1, 2]
}

test a_passivated_input_is_passive_in_stop {
    assert eval released(clock: [1], sample: [5]) == [1]
}
"#;

/// TIME-5: "Every input is passive in `stop`", for an input active by its
/// handler and one activated in evaluation, with the in-evaluation reads
/// and the passivated control beside them.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn inputs_are_passive_in_stop_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("stop-activity");
    let file = write(&root, "audit.stop_activity.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
