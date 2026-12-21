//! The hgraph target's startup filter for nodes with active `ref` parameters
//! (TIME-3, TIME-10, FN-20; hgl-compiler#2050). The SDK cases live in
//! `hgl_cli`'s `ref_start`.

use super::{Emitted, emit_with};

/// [`emit_with`] for a runtime library that defines every native.
fn emit(files: &[(&str, &str)]) -> Emitted {
    emit_with(files, &|_| true)
}

/// The generated module unit for `demo.ref_start`.
fn unit(emitted: &Emitted) -> &str {
    &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-ref_start.cpp")
        .expect("the module's unit is written")
        .text
}

/// The slice of `unit` from the first `from` to the first `to` after it.
fn between<'u>(unit: &'u str, from: &str, to: &str) -> &'u str {
    let start = unit.find(from).unwrap_or_else(|| panic!("no `{from}`"));
    let end = unit[start..]
        .find(to)
        .unwrap_or_else(|| panic!("no `{to}` after `{from}`"));
    &unit[start..start + end]
}

/// TIME-3, TIME-10, FN-20: an active `ref` follower filters hgraph's
/// `schedule_on_start` callback before input-reading `expect` checks and
/// handlers, omits passive inputs from the startup condition, and leaves
/// passive-`ref` nodes unchanged. The start cycle's initial designation also
/// passes the designation prologue's and failure-watched wake guards
/// (hgl-compiler#2098).
#[test]
fn active_ref_startup_filter_precedes_expect_and_excludes_passive_inputs() {
    let emitted = emit(&[(
        "demo.ref_start.hgl",
        concat!(
            "module demo.ref_start\n",
            "errors { \"review.closed\" }\n",
            "fn permitted(ref x: i64, permit: i64) -> bool\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return true }\n",
            "}\n",
            "fn passive_ref(probe: i64, ref x: i64) -> bool {\n",
            "    when modified(probe) { return valid(x) }\n",
            "}\n",
            "fn with_state(ref x: i64, other: i64) -> i64 {\n",
            "    state n: i64 = 0\n",
            "    when modified(other) && valid([]) { n += 1 }\n",
            "    when valid([]) { return n }\n",
            "}\n",
            "fn with_alarm(ref x: i64, const delay: duration) -> i64 {\n",
            "    inject alarm\n",
            "    start { schedule(alarm, delay) }\n",
            "    when scheduled() && modified([]) { return 1 }\n",
            "    when modified(x) && valid([]) { return 2 }\n",
            "}\n",
            "fn with_designated(ref x: i64, y: i64, permit: i64) -> ref i64\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return y }\n",
            "}\n",
            "fn watched(ref x: i64, r: i64, permit: i64) -> bool\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return true }\n",
            "}\n",
            "fn watching(x: i64, permit: i64, r: i64?) -> bool => watched(x, r, permit)\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);

    let permitted = between(unit, "namespace n_::permitted_hgl", "namespace w_");
    assert!(
        permitted.contains("bool ref_start_pending_{true};"),
        "{permitted}"
    );
    assert!(
        permitted.contains("::hgraph::DateTime ref_start_time_{};"),
        "{permitted}"
    );
    assert!(
        permitted.contains("state_.set(state_type_{});"),
        "{permitted}"
    );
    assert!(
        permitted.contains("state_.modify().ref_start_time_ = ref_start_now_;"),
        "{permitted}"
    );
    let filter_pos = permitted
        .find("if (state_.ref().ref_start_pending_)")
        .expect("startup filter emitted");
    let expect_pos = permitted.find("// expect,").expect("expect guard emitted");
    assert!(filter_pos < expect_pos, "{permitted}");
    let filter = &permitted[filter_pos..expect_pos];
    assert!(
        filter.contains("ref_start_.ref_start_pending_ = false;"),
        "{filter}"
    );
    assert!(
        filter.contains("ref_start_now_ == ref_start_.ref_start_time_"),
        "{filter}"
    );
    assert!(
        filter.contains(
            "ref_start_designated_ = (::hglrt::fn_is_active(x_hgl) && ::hglrt::fn_valid(x_hgl));"
        ),
        "{filter}"
    );
    assert!(
        filter.contains(
            "if (!(ref_start_designated_ || (::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl))))"
        ),
        "{filter}"
    );
    // hgl-compiler#2098: the flag starts false on every evaluation and is
    // set only inside the start cycle's branch.
    let declared = permitted
        .find("bool ref_start_designated_ = false;")
        .expect("flag declared");
    let scoped = filter
        .find("if (ref_start_now_ == ref_start_.ref_start_time_)")
        .expect("start-cycle branch");
    let set = filter.find("ref_start_designated_ = (").expect("flag set");
    assert!(declared < filter_pos && scoped < set, "{permitted}");
    assert!(
        !filter.contains("permit_hgl"),
        "passive permit must not wake: {filter}"
    );

    let passive = between(unit, "namespace n_::passive_ref_hgl", "namespace w_");
    assert!(!passive.contains("ref_start_pending_"), "{passive}");

    let stateful = between(unit, "namespace n_::with_state_hgl", "namespace w_");
    assert!(
        stateful.contains("kept_.ref_start_time_ = ref_start_now_;"),
        "{stateful}"
    );
    assert!(
        stateful.contains("if (kept_.ref_start_pending_)"),
        "{stateful}"
    );
    assert!(
        stateful.contains("kept_.ref_start_pending_ = false;"),
        "{stateful}"
    );
    assert!(
        stateful.contains("ref_start_now_ == kept_.ref_start_time_"),
        "{stateful}"
    );
    assert!(
        stateful.contains("::hglrt::fn_is_active(other_hgl) && ::hglrt::ticked(other_hgl)"),
        "{stateful}"
    );

    let alarm = between(unit, "namespace n_::with_alarm_hgl", "namespace w_");
    let alarm_filter = between(alarm, "if (state_.ref().ref_start_pending_)", "// when,");
    assert!(alarm_filter.contains("timer_woke_"), "{alarm_filter}");

    let designated = between(unit, "namespace n_::with_designated_hgl", "namespace w_");
    let des_filter = designated
        .find("if (state_.ref().ref_start_pending_)")
        .expect("startup filter emitted");
    let des_prologue = designated
        .find("::hglrt::after_eval(")
        .expect("designation prologue emitted");
    assert!(des_filter < des_prologue, "{designated}");
    // hgl-compiler#2098: the prologue's wake guard keeps the start cycle's
    // initial designation, before the `expect` check.
    let des_guard = designated
        .find("if (!(x_hgl.modified() || x_hgl.invalidated() || ref_start_designated_))")
        .expect("prologue wake guard keeps the initial designation");
    let des_expect = designated.find("// expect,").expect("expect guard emitted");
    assert!(
        des_prologue < des_guard && des_guard < des_expect,
        "{designated}"
    );

    // hgl-compiler#2098: so does the wake guard of a node with a
    // failure-watched input (ERR-15), the instance `watching` reads.
    let reader = unit
        .match_indices("namespace n_::watched_hgl")
        .map(|(at, _)| &unit[at..])
        .map(|rest| &rest[..rest.find("namespace w_").expect("node ends")])
        .find(|node| node.contains("hgl.failure.input"))
        .expect("the reading instance of `watched`");
    let watched_guard = reader
        .find(
            "if (!(ref_start_designated_ || (::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl)) || ",
        )
        .expect("watched wake guard keeps the initial designation");
    let watched_expect = reader.find("// expect,").expect("expect guard emitted");
    assert!(watched_guard < watched_expect, "{reader}");
}

/// Extract the quoted `TypeRegistry` scalar name from a `register_scalar` line.
fn registry_name(line: &str) -> &str {
    let start = line.find("(\"").expect("opening quote") + 2;
    let end = line[start..].find("\");").expect("closing quote");
    &line[start..start + end]
}

/// TIME-3, TIME-10: test-local nodes and module-level operator candidates with
/// the same display name that gain state only for `ref_start_pending_` keep
/// distinct quoted `TypeRegistry` names.
#[test]
fn shared_display_name_active_ref_nodes_register_distinct_state_names() {
    let emitted = emit(&[(
        "demo.ref_start.hgl",
        concat!(
            "module demo.ref_start\n",
            "operator read_ref<T>(value: T) -> i64\n",
            "impl fn read_ref(ref value: i64) -> i64 { when valid([]) { return 1 } }\n",
            "impl fn read_ref(ref value: bool) -> i64 { when valid([]) { return 2 } }\n",
            "fn both_candidates(a: i64, b: bool) -> i64 => read_ref(a) + read_ref(b)\n",
            "test first {\n",
            "    fn awake(ref x: i64) -> bool {\n",
            "        when valid([]) { return modified(x) }\n",
            "    }\n",
            "    assert eval awake(x: [1]) == [true]\n",
            "}\n",
            "test second {\n",
            "    fn awake(ref x: i64) -> bool {\n",
            "        when valid([]) { return modified(x) }\n",
            "    }\n",
            "    assert eval awake(x: [2]) == [true]\n",
            "}\n",
            "test candidates {\n",
            "    assert eval both_candidates(a: [1], b: [true]) == [3]\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    let test_names: Vec<&str> = unit
        .lines()
        .filter(|line| line.contains("register_scalar<") && line.contains("awake_hgl"))
        .map(registry_name)
        .collect();
    assert_eq!(test_names.len(), 2, "{test_names:?}");
    assert_ne!(test_names[0], test_names[1], "{test_names:?}");

    let candidate_names: Vec<&str> = unit
        .lines()
        .filter(|line| line.contains("register_scalar<") && line.contains("read_ref"))
        .map(registry_name)
        .collect();
    assert_eq!(candidate_names.len(), 2, "{candidate_names:?}");
    assert_ne!(
        candidate_names[0], candidate_names[1],
        "{candidate_names:?}"
    );
}
