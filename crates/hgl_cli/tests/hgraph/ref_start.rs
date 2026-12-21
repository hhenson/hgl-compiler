//! TIME-3, TIME-10, FN-20: active `ref` followers suppress hgraph's initial
//! SDK-only callback before input-reading `expect` checks and handlers, run
//! through the C++ emitter and native runtime (hgl-compiler#2050,
//! hgl-compiler#2098).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Cases covering the initial undesignated callback, execution counts,
/// passive `expect` checks (silent at 0us, still raising on designation and
/// withdrawal), genuine initial designations with no payload, active and
/// passive sibling inputs, branch entry sampling, branch restart, due and
/// deferred timers, and designation prologues. A start-cycle initial
/// designation with no payload also passes the designation prologue's and
/// the failure-watched inputs' wake guards, ahead of a due alarm
/// (hgl-compiler#2098). hgraph samples an ordinary-to-REF edge at start, so
/// these cases also tick; `emit::ref_start` checks the guards on a view
/// where the designation has not ticked.
///
/// Note: a `designated` node's withdrawal `expect` check is not included here
/// because `designation_prologue` (`references.rs`) still uses
/// `modified() || invalidated()`, which drops `REF` withdrawals on SDK 0.9.36
/// (hgl-compiler#1708). `emit::ref_start` verifies the startup filter precedes
/// `after_eval`, and `permit_fails_on_withdrawal` covers the withdrawal check.
const SOURCE: &str = r#"module review.ref_start

errors { "review.closed" }

fn never_publishes(s: i64) -> i64 {
    when modified(s) && s == 999 { return s }
}

fn pick(sel: i64, a: i64) -> ref i64 {
    inject out
    when modified(sel) {
        if sel == 1 { return a }
        if sel == 2 { invalidate(out) }
    }
}

fn awake(ref x: i64) -> bool {
    when valid([]) { return modified(x) }
}

fn observed(sel: i64, a: i64) -> bool => awake(pick(sel, a))

fn counted(ref x: i64) -> i64 {
    state n: i64 = 0
    when valid([]) {
        n += 1
        if valid(x) { return n }
    }
}

fn observed_count(sel: i64, a: i64) -> i64 => counted(pick(sel, a))

fn permitted(ref x: i64, permit: i64) -> bool
    expect permit == 1 raises "review.closed"
{
    when modified(x) && valid([]) { return true }
}

fn observed_permit(sel: i64, a: i64, permit: i64) -> bool =>
    permitted(pick(sel, a), permit)

fn permitted_ordinary(s: i64, permit: i64) -> bool =>
    permitted(never_publishes(s), permit)

fn counted_passive(ref x: i64, p: i64) -> i64 {
    state n: i64 = 0
    when modified(x) && valid([]) {
        n += 1
        return n
    }
}

fn observed_counted_passive(sel: i64, a: i64, p: i64) -> i64 =>
    counted_passive(pick(sel, a), p)

fn present_ordinary(ref x: i64) -> bool {
    when valid([]) { return valid(x) }
}

fn ordinary_silent_valid(s: i64) -> bool => present_ordinary(never_publishes(s))

fn present_states(ref x: i64) -> i64 {
    when valid([]) {
        if valid(x) { return 1 }
        if modified(x) { return 2 }
        return 0
    }
}

fn observed_states(sel: i64, a: i64) -> i64 => present_states(pick(sel, a))

fn with_other_active(ref x: i64, other: i64) -> bool {
    when modified(other) && valid([]) { return valid(x) }
    when valid([]) { return modified(x) }
}

fn observed_other_active(sel: i64, a: i64, other: i64) -> bool =>
    with_other_active(pick(sel, a), other)

fn with_two_refs(ref x: i64, ref y: i64) -> bool {
    when valid([]) { return valid(x) || valid(y) }
}

fn observed_one_ref_ordinary(sel: i64, a: i64, s: i64) -> bool =>
    with_two_refs(pick(sel, a), never_publishes(s))

fn observed_two_refs_empty(sel: i64, a: i64) -> bool =>
    with_two_refs(pick(sel, a), pick(sel, a))

fn awake_with_extra(ref x: i64, extra: i64) -> bool {
    when modified(extra) && valid([]) { return true }
    when valid([]) { return modified(x) }
}

fn branch_sampled_extra(open: bool, sel: i64, a: i64, extra: i64) -> bool {
    if open { awake_with_extra(pick(sel, a), extra) }
}

fn branch_restart(open: bool, sel: i64, a: i64) -> bool {
    if open { awake(pick(sel, a)) }
}

fn with_sched(ref x: i64, permit: i64, const delay: duration) -> i64
    expect permit == 1 raises "review.closed"
{
    inject scheduler
    start { schedule(scheduler, delay) }
    when scheduled() && modified([]) { return 100 }
    when modified(x) && valid([]) { return 1 }
}

fn observed_sched(sel: i64, a: i64, permit: i64, const delay: duration) -> i64 =>
    with_sched(pick(sel, a), permit, delay)

fn with_alarm(ref x: i64, permit: i64, const delay: duration) -> i64
    expect permit == 1 raises "review.closed"
{
    inject alarm
    start { schedule(alarm, delay) }
    when scheduled() && modified([]) { return 200 }
    when modified(x) && valid([]) { return 1 }
}

fn observed_alarm(sel: i64, a: i64, permit: i64, const delay: duration) -> i64 =>
    with_alarm(pick(sel, a), permit, delay)

fn follow_i64(v: i64) -> i64 {
    when { return v }
}

fn with_designated(ref x: i64, y: i64, permit: i64) -> ref i64
    expect permit == 1 raises "review.closed"
{
    when modified(x) && valid([]) { return y }
}

fn observed_designated(sel: i64, a: i64, y: i64, permit: i64) -> i64 =>
    follow_i64(with_designated(pick(sel, a), y, permit))

fn gate(ref x: i64, xs: list<i64>, permit: i64) -> bool
    expect permit == 1 raises "review.closed"
{
    when modified(x, xs) && valid(permit) { return true }
}

fn selected(sel: i64, xs: list<i64>, permit: i64) -> bool =>
    gate(pick(sel, 7), xs, permit)

fn selected_in_branch(open: bool, sel: i64, xs: list<i64>, permit: i64) -> bool {
    if open { selected(sel, xs, permit) }
}

fn late_reader(ref x: i64, v: i64, permit: i64) -> bool
    expect permit == 1 raises "review.closed"
{
    when modified(x, v) && valid(permit) { return true }
}

fn observe_late_reader(sel: i64, a: i64, other: i64, permit: i64) -> bool =>
    late_reader(pick(sel, a), pick(other, a), permit)

fn observed_designated_ordinary(s: i64, y: i64, permit: i64) -> i64 =>
    follow_i64(with_designated(never_publishes(s), y, permit))

fn observed_designated_rebound(s: i64, sel: i64, a: i64, permit: i64) -> i64 =>
    follow_i64(with_designated(never_publishes(s), pick(sel, a), permit))

fn designates_at_start(ref x: i64, y: i64, z: i64) -> ref i64 {
    when valid([]) {
        if valid(x) && !valid(z) { return y }
    }
}

fn designated_ordinary_handler(s: i64, y: i64, z: i64) -> i64 =>
    follow_i64(designates_at_start(never_publishes(s), y, z))

fn watched_permit(ref x: i64, r: i64, permit: i64) -> bool
    expect permit == 1 raises "review.closed"
{
    when modified(x) && valid([]) { return true }
}

fn watched_ordinary(s: i64, permit: i64, r: i64?) -> bool =>
    watched_permit(never_publishes(s), r, permit)

fn watched_present(ref x: i64, r: i64) -> bool {
    when valid([]) { return valid(x) }
}

fn watched_present_ordinary(s: i64, r: i64?) -> bool =>
    watched_present(never_publishes(s), r)

fn watched_alarm(ref x: i64, r: i64, const delay: duration) -> i64 {
    inject alarm
    start { schedule(alarm, delay) }
    when scheduled() && modified([]) && valid([]) { return 200 }
    when valid([]) { if valid(x) { return 1 } }
}

fn watched_alarm_ordinary(s: i64, const delay: duration, r: i64?) -> i64 =>
    watched_alarm(never_publishes(s), r, delay)

operator read_ref<T>(value: T) -> i64
impl fn read_ref(ref value: i64) -> i64 { when valid([]) { return 1 } }
impl fn read_ref(ref value: bool) -> i64 { when valid([]) { return 2 } }
fn both_candidates(a: i64, b: bool) -> i64 => read_ref(a) + read_ref(b)

test first_late {
    assert eval observed(sel: [0,1,2,2,1,0], a: [7,_,_,_,_,_]) == [_,true,false,_,true,_]
}

test count_first_late {
    assert eval observed_count(sel: [0,1,2,2,1,0], a: [7,_,_,_,_,_]) == [_,1,_,_,3,_]
}

test permit_silent_at_start {
    assert eval observed_permit(sel: [0,1,0], a: [7,_,_], permit: [0,1,_]) == [_,true,_]
}

test permit_fails_on_designation {
    assert raises("review.closed") {
        eval observed_permit(sel: [0,1,0], a: [7,_,_], permit: [0,0,_])
    }
}

test permit_fails_on_withdrawal {
    assert raises("review.closed") {
        eval observed_permit(sel: [0,1,2], a: [7,_,_], permit: [0,1,0])
    }
}

test permit_passes_on_withdrawal_handler_silent {
    assert eval observed_permit(sel: [0,1,2], a: [7,_,_], permit: [0,1,1]) == [_,true,_]
}

test permit_fails_on_ordinary_no_payload_start {
    assert raises("review.closed") {
        eval permitted_ordinary(s: [0], permit: [0])
    }
}

test ordinary_no_payload_initial_valid {
    assert eval ordinary_silent_valid(s: [0,1]) == [true,_]
}

test ref_producer_at_start {
    assert eval observed_states(sel: [1,2,2,1], a: [7,_,_,_]) == [1,0,_,1]
}

test passive_tick_does_not_wake {
    assert eval observed_counted_passive(sel: [0,1,2,0], a: [7,_,_,_], p: [99,_,_,_]) == [_,1,_,_]
}

test other_active_input_wakes_at_start {
    assert eval observed_other_active(sel: [0,1,0], a: [7,_,_], other: [5,_,_]) == [false,true,_]
}

test one_ref_ordinary_wakes_at_start {
    assert eval observed_one_ref_ordinary(sel: [0,1], a: [7,_], s: [0,_]) == [true,true]
}

test two_refs_empty_silent_at_start {
    assert eval observed_two_refs_empty(sel: [0,1], a: [7,_]) == [_,true]
}

test branch_sampled_extra_runs {
    assert eval branch_sampled_extra(open: [false,true,_], sel: [0,0,1], a: [7,_,_], extra: [42,_,_]) == [_,true,true]
}

test branch_restart_silent_each_entry {
    assert eval branch_restart(open: [true,false,true,true], sel: [0,0,0,1], a: [7,_,_,_]) == [_,_,_,true]
}

test sched_due_raises_at_start {
    assert raises("review.closed") {
        eval observed_sched(sel: [0,1], a: [7,_], permit: [0,1], delay: 0s)
    }
}

test sched_later_silent_at_start {
    assert eval observed_sched(sel: [0,0,1], a: [7,_,_], permit: [0,1,1], delay: 1us) == [_,100,1]
}

test alarm_due_raises_at_start {
    assert raises("review.closed") {
        eval observed_alarm(sel: [0,1], a: [7,_], permit: [0,1], delay: 0s)
    }
}

test alarm_later_silent_at_start {
    assert eval observed_alarm(sel: [0,0,1], a: [7,_,_], permit: [0,1,1], delay: 1us) == [_,200,1]
}

test designated_quiet_at_start {
    assert eval observed_designated(sel: [0,1,0], a: [7,_,_], y: [55,66,77], permit: [0,1,1]) == [_,66,77]
}

test delayed_loss {
    assert raises("review.closed") {
        let trace = eval selected(sel: [0,_], xs: [[1],delta<list<i64>>(removed: {0,})], permit: [_,0])
    }
}

test delayed_loss_control {
    assert raises("review.closed") {
        let trace = eval selected(sel: [0,_], xs: [[1],delta<list<i64>>(removed: {0,})], permit: [1,0])
    }
}

test delayed_loss_silent_if_permitted {
    assert eval selected(sel: [0,_], xs: [[1],delta<list<i64>>(removed: {0,})], permit: [_,1]) == [_,_]
}

test delayed_loss_in_branch {
    assert raises("review.closed") {
        let trace = eval selected_in_branch(open: [false,true,_], sel: [0,0,_], xs: [_,[1],delta<list<i64>>(removed: {0,})], permit: [_,_,0])
    }
}

test delayed_ref_reader_loss {
    assert raises("review.closed") {
        let trace = eval observe_late_reader(sel: [0,0], a: [7,_], other: [1,2], permit: [_,0])
    }
}

# hgl-compiler#2098: the designation prologue keeps a start-cycle initial
# designation with no payload for `expect` and handlers.
test designated_ordinary_raises_at_start {
    assert raises("review.closed") {
        eval observed_designated_ordinary(s: [0], y: [55], permit: [0])
    }
}

test designated_ordinary_handler_runs_at_start {
    assert eval designated_ordinary_handler(s: [0,_], y: [_,66], z: [_,1]) == [_,66]
}

# hgl-compiler#2098: hgraph samples the ordinary-to-REF edge at start, so
# the handler designates `y` and the reader sees 7 (FN-16, TIME-10); after
# the start cycle, a wake of the followed input's `REF` alone still leaves
# before `expect`.
test designated_rebound_later_silent {
    assert eval observed_designated_rebound(s: [0,_], sel: [1,2], a: [7,_], permit: [1,0]) == [7,_]
}

# hgl-compiler#2098: the failure-watched wake guard (ERR-12) keeps it too.
test watched_ordinary_raises_at_start {
    assert raises("review.closed") {
        eval watched_ordinary(s: [0], permit: [0], r: [_])
    }
}

test watched_ordinary_handler_runs_at_start {
    assert eval watched_present_ordinary(s: [0,1], r: [_,_]) == [true,_]
}

# hgl-compiler#2098, TIME-11: the start cycle's designation is an input
# wake, so a coincident due alarm does not take its handler.
test watched_alarm_designation_wins_at_start {
    assert eval watched_alarm_ordinary(s: [0,_], delay: 0s, r: [_,_]) == [1,_]
}

test operator_candidates_register_distinct_state {
    assert eval both_candidates(a: [7], b: [true]) == [3]
}
"#;

/// TIME-3, TIME-10, FN-20: active `ref` followers stay silent on the initial
/// SDK-only callback and still honor genuine designations, active/sampled
/// inputs, due timers, repeated starts, and withdrawal `expect` checks.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn active_ref_startup_callback_is_filtered_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("ref-start");
    let file = write(&root, "review.ref_start.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 32 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
