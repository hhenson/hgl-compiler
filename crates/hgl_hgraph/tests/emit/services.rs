//! A program that reaches a service (SVC-4 to SVC-11): what the hgraph
//! target writes for the clients, the adaptors, a run and the channels that
//! adaptors of HGL and native ones serve (SVC-12 to SVC-20, SVC-32). A run
//! that fails admission is reported by lowering, and is not written. What
//! the programs do when they run is tested with `hgl_cli`.

use super::{Emitted, analysed, emit_with, in_order};
use hgl_hgraph::provider::{Committed, FORMAT, ProviderFiles, ProviderRoot};

/// The interfaces a program below reaches, and what serves them.
const MARKET: &str = "module market
export feed ticks() -> i64
export feed heard() -> i64
export subscribe quotes(symbol: str) -> f64
export request placed{timeout: duration = 5s}(x: i64) -> response<i64, i64>
export channel wire(send: i64) -> i64
fn priced(keys: set<str>) -> dict<str, f64> { when { } }
fn done(requests: dict<tuple<requestor_id, request_id>, i64>) -> dict<tuple<requestor_id, request_id>, result<i64, error>> { when { } }
export adaptor steady{level: i64} serves ticks { ticks = level }
export adaptor desk serves quotes, placed {
    quotes = priced(quotes.keys)
    placed = done(placed.requests)
}
export adaptor linked serves heard { heard = wire(1) }
export native adaptor socket serves wire
";

/// What the target makes of `text`, the module `m` beside [`MARKET`].
fn emit(text: &str) -> Emitted {
    let text = format!("module m\nuse market as market\n{text}");
    emit_with(&[("market.hgl", MARKET), ("m.hgl", &text)], &|_| true)
}

/// All that the target wrote of `text`, which it wrote whole.
fn written(text: &str) -> String {
    let emitted = emit(text);
    assert_eq!(emitted.reported, [""; 0], "{text}");
    emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Declaring interfaces and adaptors reaches none.
#[test]
fn a_declared_service_blocks_nothing() {
    let text = written("test plain { assert 1 == 1 }\n");
    assert!(!text.contains("Composing"), "{text}");
}

/// SVC-3 to SVC-6: each kind of call makes its client by the name of its
/// instance, with its path and its time-out.
#[test]
fn a_call_makes_a_client() {
    for (text, client) in [
        (
            "fn read() -> i64 => market::ticks()\ntest t {\n    bind market::steady{level: 1}\n    assert eval read() == [1]\n}\n",
            "::hglrt::services::Feed<::hgraph::TS<::hgraph::Int>>{\"market::ticks\"}(wiring_)",
        ),
        (
            "fn read(s: str) -> f64 => market::quotes{path: \"x\"}(s)\ntest t {\n    bind market::desk at \"x\"\n    assert eval read([\"a\"]) == []\n}\n",
            ">{\"market::quotes at \\\"x\\\"\"}(wiring_, s_hgl)",
        ),
        (
            "fn read(x: i64) -> response<i64, i64> => market::placed{timeout: 1s}(x)\ntest t {\n    bind market::desk\n    let made = eval read([1])\n}\n",
            "{\"market::placed\"}(wiring_, ::hgraph::TimeDelta{1000000}, x_hgl)",
        ),
    ] {
        in_order(&written(text), &[client]);
    }
}

/// SVC-13: the outermost child that holds a client is named, and one with
/// no result is given one.
#[test]
fn a_child_that_holds_a_client_is_named() {
    let bind =
        "test t {\n    bind market::steady{level: 1}\n    assert eval read([true]) == [1]\n}\n";
    let text = written(&format!(
        "fn read(x: bool) -> i64 {{ if x {{ return market::ticks() }} else {{ return 1 }} }}\n{bind}"
    ));
    in_order(
        &text,
        &[
            "const ::hglrt::services::Children children_;",
            "branches_.push_back(",
            "::hglrt::services::holding(wiring_, ",
            "{\"market::ticks\"})",
        ],
    );
    let text = written(&format!(
        "fn drop(x: i64) {{ when {{ }} }}\nfn read(x: bool) -> i64 {{\n    if x {{ drop(market::ticks()) }}\n    return 1\n}}\n{bind}"
    ));
    assert!(text.contains("::hglrt::services::holding_sink<"), "{text}");
    // One with ordinary work of its own is wired as any other (FN-3).
    let text = written(&format!(
        "fn read(x: bool, const by: i64 = 2) -> i64 {{\n    if x {{ return if 6 / by > 2 {{ market::ticks() }} else {{ 1 }} }}\n    return 1\n}}\n{bind}"
    ));
    in_order(
        &text,
        &[
            "branches_.push_back(",
            "::hglrt::compile_branch<",
            "::hglrt::services::holding(wiring_, ",
            "{\"market::ticks\"})",
        ],
    );
    // A child with none is as it was.
    let text = written(&format!(
        "fn read(x: bool) -> i64 {{\n    let level = market::ticks()\n    if x {{ return level }}\n    return 1\n}}\n{bind}"
    ));
    assert!(!text.contains("::hglrt::services::holding"), "{text}");
}

/// SVC-11: a run evaluates the options, opens the instances, composes each
/// adaptor, whether or not anything calls it, and the entry, and closes them.
#[test]
fn a_run_composes_its_adaptors() {
    let text = written(
        "fn read(s: str) -> f64 => market::quotes(s)\ntest t {\n    bind market::steady{level: 7}\n    bind market::desk\n    assert eval read([\"a\"]) == []\n}\n",
    );
    in_order(
        &text,
        &[
            " = 7;",
            "const ::hglrt::services::Composing services_;",
            "::hglrt::services::open_feed<",
            "::hglrt::services::open_subscribe<",
            "::hglrt::services::open_request<",
            "::steady_hgl(wiring_, ",
            "::desk_hgl(wiring_, ",
            "::read_hgl(wiring_, ",
            "::hglrt::services::close(wiring_, \"market::ticks\");",
            "::hglrt::services::close(wiring_, \"market::placed\");",
        ],
    );
}

/// A generic feed and its adaptor, whose options a `bind` leaves open.
const OPEN: &str = "const fn seven() -> i64 => 7
const fn eight() -> i64 => 8
const fn nine<T>() -> i64 => 9
feed latest<T>() -> T
fn silent<T>() -> T { when { } }
adaptor open<T>{level: i64, seed: T? = null, more: i64 = eight(), own: i64 = nine<T>()} serves latest<T> { latest = silent<T>() }
fn plain(x: i64) -> i64 => x
";

/// SVC-11 item 4: the options of a generic binding that nothing uses are
/// evaluated once before the run, in order, which then composes nothing.
/// One whose type or default names a generic parameter has a value only in an
/// instantiation, and nothing makes one (SVC-11 item 10).
#[test]
fn an_unused_generic_binding_has_its_options_evaluated() {
    let text = written(&format!(
        "{OPEN}test t {{\n    bind open{{level: seven()}}\n    assert eval plain([1]) == [1]\n}}\n"
    ));
    let held = "[[maybe_unused]] const ::hgraph::Int option_";
    in_order(&text, &[held, "seven_hgl(", held, "eight_hgl("]);
    assert_eq!(text.matches(held).count(), 2, "{text}");
    assert!(!text.contains("::hglrt::services::Composing"), "{text}");
}

/// SVC-11 item 4, SVC-3b item 5: two graphs of one generic binding share its
/// options, each evaluated once. One whose default names the generic parameter
/// is held for each.
#[test]
fn the_graphs_of_a_generic_binding_share_its_options() {
    let text = written(&format!(
        "{OPEN}fn both() -> f64 => convert<f64>(latest<i64>()) + latest<f64>()
test t {{\n    bind open{{level: seven()}}\n    assert eval both() == []\n}}\n"
    ));
    let options = |callee: &str| {
        let lines = text.lines().filter(|line| line.contains(" option_"));
        lines.filter(|line| line.contains(callee)).count()
    };
    assert_eq!(text.matches("::hglrt::services::open_feed<").count(), 2);
    assert_eq!(options("seven_hgl("), 1, "{text}");
    assert_eq!(options("eight_hgl("), 1, "{text}");
    assert_eq!(options("nine"), 2, "{text}");
}

/// SVC-23, SVC-24: what crosses a feedback is what the plan says, for a key
/// and for the three rows of a `request`.
#[test]
fn what_depends_on_a_client_crosses_a_feedback() {
    for (body, crosses) in [
        ("held = table(1)", "\"m::held\", false);"),
        ("held = by_key(held.keys)", "\"m::held\", true);"),
        (
            "asked = replies(1)",
            "\"m::asked\", {.request = false, .response = false});",
        ),
        (
            "asked = replies(1)\n    count = size(asked.requests)",
            "\"m::asked\", {.request = true, .response = false});",
        ),
        (
            "asked = answers(asked.requests)",
            "\"m::asked\", {.request = true, .response = true});",
        ),
    ] {
        let serves: Vec<&str> = body
            .lines()
            .filter_map(|line| line.trim().split(" = ").next())
            .collect();
        let serves = serves.join(", ");
        let text = written(&format!(
            "subscribe held(key: i64) -> i64
request asked{{timeout: duration = 1s}}(value: i64) -> response<i64, i64>
feed count() -> i64
fn table(n: i64) -> dict<i64, i64> {{ when {{ }} }}
fn by_key(keys: set<i64>) -> dict<i64, i64> {{ when {{ }} }}
fn size(requests: dict<tuple<requestor_id, request_id>, i64>) -> i64 {{ when {{ }} }}
fn replies(n: i64) -> dict<tuple<requestor_id, request_id>, result<i64, error>> {{ when {{ }} }}
fn answers(requests: dict<tuple<requestor_id, request_id>, i64>) -> dict<tuple<requestor_id, request_id>, result<i64, error>> {{ when {{ }} }}
adaptor x serves {serves} {{
    {body}
}}
fn plain(value: i64) -> i64 => value
test t {{
    bind x
    assert eval plain([1]) == [1]
}}
"
        ));
        in_order(&text, &[crosses]);
    }
}

/// SVC-23: decide the feedback in the composed graph (#2592).
#[test]
fn wiring_decides_the_feedback() {
    let text = written(
        "subscribe held(key: i64) -> i64
fn table(n: i64) -> dict<i64, i64> { when { } }
fn size(keys: set<i64>) -> i64 { when { } }
const fn deep(n: i64) -> bool {
    var i = 0
    while i < n { i += 1 }
    return i > 2
}
adaptor maybe{on: bool} serves held {
    let n = if on { size(held.keys) } else { 5 }
    held = table(n)
}
adaptor fixed serves held { held = table(5) }
fn plain(key: i64) -> i64 => held(key)
test unsettled {
    bind maybe{on: deep(3)}
    assert eval plain([1]) == [1]
}
test settled {
    bind fixed
    assert eval plain([1]) == [1]
}
",
    );
    in_order(
        &text,
        &[
            "open_wired_subscribe",
            "begin_adaptor",
            "end_adaptor",
            "check_cycles",
        ],
    );
    assert!(text.contains("open_subscribe"));
}

/// What the target writes of an adaptor with `body`, in which the wiring-time
/// value `on` chooses what the output reads of the subscribed keys (SVC-23).
/// `functions` are those that only this body calls.
fn chosen_count(functions: &str, body: &str) -> String {
    written(&format!(
        "subscribe held(key: i64) -> i64
feed observed_count() -> i64
fn table() -> dict<i64, i64> {{ when {{ }} }}
fn size(keys: set<i64>) -> i64 {{ when {{ }} }}
fn enabled() -> bool {{ when {{ return true }} }}
fn one() -> i64 {{ when {{ return 1 }} }}
const fn deep(n: i64) -> bool {{
    var i = 0
    while i < n {{ i += 1 }}
    return i > 2
}}
{functions}adaptor maybe{{on: bool}} serves held, observed_count {{
{body}
}}
test selected {{
    bind maybe{{on: deep(3)}}
    assert eval observed_count() == [1]
}}
"
    ))
}

/// CTRL-1, SVC-23: the ordinary arm alone reads the capture. Register
/// it while composing the branch, before wiring the shared inputs.
#[test]
fn wiring_tracks_captures_used_by_an_ordinary_choice() {
    let text = chosen_count(
        "",
        "    let n = size(held.keys)
    held = table()
    observed_count = if enabled() { if on { n } else { one() } } else { one() }",
    );
    in_order(
        &text,
        &[
            "SelectionReads::read(",
            "SelectionReads reads_",
            "branch_inputs(inputs_)",
            "compile_branch<",
            "reads_.input(",
            "shaped_.sources[",
        ],
    );
}

/// FN-3, CTRL-5, SVC-23: reads count from the rehearsal of a branch on, as
/// one that returns is not wired again. The sources are filtered after the
/// branches that go on are wired with what follows.
#[test]
fn wiring_tracks_captures_of_rehearsed_branches() {
    let text = chosen_count(
        "fn early(open: bool, n: i64, other: i64, const on: bool, const by: i64) -> i64 {
    if open {
        if on { return n }
    } else { let checked = 12 // by }
    return if 6 // by > 2 { other } else { n }
}
",
        "    let n = size(held.keys)
    held = table()
    observed_count = early(enabled(), n, one(), on, 2)",
    );
    assert_eq!(text.matches("continued_.rehearse(").count(), 2, "{text}");
    in_order(
        &text,
        &[
            "SelectionReads::read(",
            "SelectionReads reads_",
            "continued_.rehearse(",
            "continued_.branch(0, ",
            "continued_.branch(1, ",
            "reads_.input(",
            "shaped_.sources[",
        ],
    );
}

/// ERR-7, SVC-23: a branch takes the connection it reads of a capture, and
/// records that read as it does the read of any other input.
#[test]
fn wiring_tracks_a_captured_result_used_by_an_ordinary_choice() {
    let text = chosen_count(
        "",
        "    let seen = capture(size, held.keys)
    held = table()
    observed_count = if enabled() { if on { seen.value } else { one() } } else { one() }",
    );
    in_order(
        &text,
        &[
            "SelectionReads::read(",
            ", field_",
            "SelectionReads reads_",
            "compile_branch<",
            "reads_.input(",
            "shaped_.sources[0] = ::hglrt::never<",
        ],
    );
}

/// SVC-39, CTRL-14: even a plan with only feeds can need a wiring
/// check. Track rebinding in the entry even when another capture needs
/// the concrete type of a plain abstract struct (TIME-9a.1).
#[test]
fn a_cycle_check_alone_enables_entry_capture_tracking() {
    let text = written(
        "feed level() -> i64
fn enabled() -> bool { yield 0s: true }
fn one() -> i64 { yield 0s: 1 }
const fn choose(n: i64) -> bool {
    var i = 0
    while i < n { i += 1 }
    return i > 2
}
adaptor guarded{on: bool} serves level {
    level = if on { level() } else { one() }
}
abstract struct Shape { name: str }
struct Round : Shape { radius: i64 }
fn note(s: Shape, n: i64) -> i64 { when modified(n) { return n } }
fn client(s: Shape, y: i64) -> i64 {
    var x = level()
    let use_x = choose(2)
    if enabled() {
        if !use_x { x = y }
    } else {
        x = note(s, y)
    }
    return x
}
fn round_client(s: Round, y: i64) -> i64 => client(s, y)
test selected {
    bind guarded{on: choose(2)}
    assert eval round_client(s: [Round(name: \"r\", radius: 1)], y: [1]) == [1]
}
",
    );
    assert!(text.contains("check_cycles()"));
    in_order(
        &text,
        &[
            "SelectionReads::incoming(",
            "SelectionReads::read(",
            "SelectionReads::replace(",
            "GivenBranches<",
            "branches_.add<",
            "reads_.input(",
            "branches_.replace_source(",
            "branches_.if_(",
        ],
    );
}

/// RUN-2, SVC-11 items 7 and 8, SVC-39: a test whose run fails admission is
/// left out with the report of it, and the others of the program are not.
#[test]
fn a_run_that_fails_admission_is_left_out() {
    let emitted = emit(
        "fn read() -> i64 => market::ticks()
fn plain(x: i64) -> i64 => x + 1
subscribe held(key: i64) -> i64
fn same(keys: set<i64>) -> i64 { when { } }
fn table(n: i64) -> dict<i64, i64> { when { } }
adaptor round serves held { held = table(held(same(held.keys))) }
fn turn(key: i64) -> i64 => held(key)
test unbound { assert eval read() == [1] }
test second {
    bind market::steady{level: 1}
    let first = eval plain([1])
    assert eval turn([1]) == [1]
}
test twice {
    bind market::steady{level: 1}
    bind market::steady{level: 2}
    assert eval read() == [1]
}
test cycle {
    bind round
    assert eval turn([1]) == [1]
}
test bound {
    bind market::steady{level: 1}
    assert eval read() == [1]
}
test other { assert eval plain([1]) == [2] }
",
    );
    for (test, message) in [
        ("unbound", "the default instance of `ticks` is called"),
        ("second", "the default instance of `held` is called"),
        ("twice", "another `bind` serves it"),
        ("cycle", "cycle"),
    ] {
        let told = emitted.blocked(test).unwrap_or_else(|| panic!("{test}"));
        assert!(told.contains(message), "{test}: {told}");
        assert!(emitted.reported.contains(&told), "{test}: {told}");
    }
    assert_eq!(emitted.reported.len(), 4, "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("bound"), None);
    assert_eq!(emitted.blocked("other"), None);
}

/// GEN-7, SVC-3b item 4: so is one that uses a generic binding for arguments
/// that the body of its adaptor rejects, or a body its graph makes.
#[test]
fn a_run_whose_adaptor_rejects_its_arguments_is_left_out() {
    for body in ["xs[N]", "pick<N>(xs)"] {
        let emitted = emit(&format!(
            "feed heard<const N: i64>() -> i64
fn pick<const N: i64>(xs: list<i64, 3>) -> i64 => xs[N]
adaptor nth<const N: i64>{{xs: list<i64, 3>}} serves heard<N> {{ heard = {body} }}
fn third() -> i64 => heard<2>()
fn fifth() -> i64 => heard<4>()
test within {{
    bind nth{{xs: [1, 2, 3]}}
    assert eval third() == [3]
}}
test outside {{
    bind nth{{xs: [1, 2, 3]}}
    assert eval fifth() == [3]
}}
"
        ));
        let told = "m.hgl:13:10 the index 4 is outside a list of length 3";
        assert_eq!(emitted.reported, [told], "{body}");
        assert_eq!(emitted.blocked("outside").as_deref(), Some(told), "{body}");
        assert_eq!(emitted.blocked("within"), None, "{body}");
    }
}

/// SVC-11 item 7: an application whose run fails admission is not written.
#[test]
fn an_application_that_fails_admission_is_left_out() {
    let (told, _) = application("", &hgl_hgraph::provider::no_provider);
    let [told] = &told[..] else {
        panic!("{told:?}");
    };
    assert!(
        told.contains("the default instance of `wire` is called"),
        "{told}"
    );
}

/// The channel test programs below are of these.
const CHANNELS: &str = "feed opened() -> bool
adaptor echo serves market::wire { market::wire = market::wire.send }
adaptor opens serves opened { opened = true }
fn read() -> i64 => market::heard()
fn link(sent: i64) -> result<channel_status, error> { when { } }
";

/// SVC-9, SVC-12, SVC-32, SVC-49: an adaptor of a channel is given the name
/// of its instance and what is sent, and gives what it assigns; one that
/// calls is given the name of the instance and its wake.
#[test]
fn a_channel_is_opened_served_and_called() {
    let text = written(&format!(
        "{CHANNELS}adaptor failing serves market::wire {{
    market::wire = market::wire.send
    market::wire.status = link(market::wire.send)
}}
test t {{
    bind market::linked at \"x\"
    bind failing at \"x\"
    assert eval there() == []
}}
fn there() -> i64 => market::heard{{path: \"x\"}}()
"
    ));
    let types = "<::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>>";
    let instance = "\"market::wire at \\\"x\\\"\"";
    in_order(&text, &["#include <hglrt/channel_calls.h>"]);
    in_order(
        &text,
        &[
            &format!("::hglrt::services::serve_channel{types}(wiring_, "),
            &format!("::hglrt::services::set_status{types}(wiring_, "),
        ],
    );
    in_order(
        &text,
        &[
            &format!(" = ::hglrt::services::open_channel{types}(wiring_, {instance}, true);"),
            &format!("::linked_hgl(wiring_, \"market::heard at \\\"x\\\"\", {instance}, channel_"),
            ".wake);",
            &format!("::hglrt::services::close(wiring_, {instance});"),
        ],
    );
}

/// SVC-16: each form of a call, and what the graph says of it first;
/// `max_burst` may read an option of the adaptor.
#[test]
fn a_channel_call_is_written_in_its_form() {
    for (call, form, most) in [
        ("market::wire(1)", "plain", ""),
        ("conflate(market::wire(1))", "conflate", ""),
        ("total(burst(market::wire(1)))", "burst", ""),
        (
            "total(burst{max_burst: most + 1}(market::wire(1)))",
            "burst",
            ", ::hglrt::add__i64_i64(most_hgl, 1)",
        ),
    ] {
        let text = written(&format!(
            "{CHANNELS}fn total(taken: atomic<list<i64>>) -> i64 {{ when {{ }} }}
adaptor calls{{most: i64}} serves market::heard {{ market::heard = {call} }}
test t {{
    bind calls{{most: 1}}
    bind echo
    assert eval read() == []
}}
"
        ));
        in_order(
            &text,
            &[
                &format!(
                    "::hglrt::channels::receives(wire_called_hgl, ::hglrt::channels::Form::{form}{most});"
                ),
                &format!(
                    "::hglrt::channels::Call<::hglrt::channels::Form::{form}, ::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>, true, false>{{}}(wiring_, "
                ),
            ],
        );
    }
}

/// SVC-16 items 2 to 4: check an option at startup even without a server.
/// An empty loop selects no receiving form.
#[test]
fn an_empty_loop_checks_the_limit_without_receiving() {
    let text = written(&format!(
        "{CHANNELS}channel spare(send: i64) -> i64
adaptor calls{{most: i64}} serves market::heard {{
    for i in 0..<0 {{ let skipped = burst{{max_burst: most}}(spare(i)) }}
    market::heard = 5
}}
test t {{
    bind calls{{most: 1}}
    assert eval read() == [5]
}}
"
    ));
    assert!(text.contains("::hglrt::channels::check_burst("));
    assert!(!text.contains("::hglrt::channels::receives(spare_called_hgl"));
}

/// SVC-14 to SVC-16, SVC-47: an absent end has no schema. Only the
/// call given a reset has a reset input.
#[test]
fn a_channel_call_has_only_the_ends_and_inputs_it_uses() {
    let text = written(&format!(
        "{CHANNELS}channel sink(send: i64)
channel inbound() -> i64
feed open() -> bool
adaptor source serves sink, inbound, open {{
    inbound = 1
    open = true
}}
adaptor calls serves market::heard {{
    sink(inbound())
    market::heard = market::wire{{reset: open()}}(1)
}}
test t {{
    bind calls
    bind source
    bind echo
    assert eval read() == []
}}
"
    ));
    let int = "::hgraph::TS<::hgraph::Int>";
    let call = "::hglrt::channels::Call<::hglrt::channels::Form::plain";
    in_order(
        &text,
        &[
            &format!(
                "{call}, {int}, void, false, false>{{}}(wiring_, inbound_called_hgl, inbound_wake_hgl)"
            ),
            &format!("{call}, void, {int}, true, false>{{}}(wiring_, "),
            "sink_called_hgl, sink_wake_hgl)",
            &format!("{call}, {int}, {int}, true, true>{{}}(wiring_, "),
            "wire_called_hgl, wire_wake_hgl)",
        ],
    );
}

/// SVC-25, SVC-40, CSVC-39: what is made outside the child of a call is sent
/// beside it, before it, and the child names the channel it holds. An
/// instance that nothing calls is opened as such.
#[test]
fn a_channel_call_in_a_child_sends_beside_it() {
    let text = written(&format!(
        "{CHANNELS}adaptor calls serves market::heard {{
    let open = opened()
    let x = market::ticks()
    market::heard = if open {{ market::wire(x) }}
}}
test t {{
    bind market::steady{{level: 1}}
    bind calls
    bind echo
    bind opens
    assert eval read() == []
}}
test uncalled {{
    bind market::steady{{level: 1}}
    bind echo
    assert eval plain() == [1]
}}
fn plain() -> i64 => market::ticks()
"
    ));
    let types = "::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>";
    in_order(
        &text,
        &[&format!(
            "::hglrt::channels::Call<::hglrt::channels::Form::plain, {types}, false, false>{{}}(wiring_, "
        )],
    );
    in_order(
        &text,
        &[
            "::hglrt::services::holding(wiring_, ",
            "{wire_called_hgl});",
        ],
    );
    let send = format!("::hglrt::channels::Beside<{types}>{{}}(wiring_, ");
    assert_eq!(text.matches(&send).count(), 1);
    in_order(&text, &[&send, "wire_called_hgl);", "wire_wake_hgl"]);
    in_order(
        &text,
        &["\"market::wire\", true);", "\"market::wire\", false);"],
    );
}

/// CTRL-1, FN-3, SVC-40: a branch whose own work can fail is wired before the
/// run as any other is. The host holds the channel whichever branch calls it.
#[test]
fn the_host_holds_the_channel_of_a_branch_that_can_fail() {
    for (first, second) in [("market::wire(x)", "x"), ("x", "market::wire(x)")] {
        let text = written(&format!(
            "{CHANNELS}adaptor mixed{{on: bool, by: i64 = 2}} serves market::heard {{
    let x = market::ticks()
    market::heard = if opened() {{
        if on {{ {first} }} else {{ 1 }}
    }} else {{
        if 6 / by > 2 {{ {second} }} else {{ 1 }}
    }}
}}
test t {{
    bind market::steady{{level: 1}}
    bind mixed{{on: false}}
    bind echo
    bind opens
    assert eval read() == []
}}"
        ));
        in_order(
            &text,
            &[
                "::hglrt::compile_branch<branch_00_>",
                "::hglrt::compile_branch<branch_01_>",
                "::hglrt::services::holding(wiring_, ",
                "{wire_called_hgl});",
            ],
        );
    }
}

/// SVC-12: one graph may call two instances of a channel, in branches that
/// the build chooses between: it is given each.
#[test]
fn calls_of_two_instances_in_one_adaptor_are_each_given() {
    let text = written(&format!(
        "{CHANNELS}adaptor either{{on: bool}} serves market::heard {{
    market::heard = if on {{ market::wire{{path: \"a\"}}(1) }} else {{ market::wire{{path: \"b\"}}(1) }}
}}
test t {{
    bind either{{on: true}}
    bind echo at \"a\"
    bind echo at \"b\"
    assert eval read() == []
}}
"
    ));
    in_order(
        &text,
        &[
            "::either_hgl(wiring_, ",
            "\"market::wire at \\\"a\\\"\", channel_",
            ".wake, \"market::wire at \\\"b\\\"\", channel_",
            ".wake);",
        ],
    );
}

/// SVC-13 item 2, SVC-16, SVC-17, CTRL-15 (hgl-compiler#2729): the calls of
/// one channel that an ordinary value chooses between are said together, and
/// each names its place among them, in a child too. A member is chosen from
/// that of each.
#[test]
fn the_calls_an_ordinary_value_chooses_between_are_told_apart() {
    let text = written(&format!(
        "{CHANNELS}fn sees(value: i64, status: channel_status) -> i64 {{ when {{ }} }}
adaptor either{{on: bool}} serves market::heard {{
    let open = opened()
    let x = market::ticks()
    let got = if open {{ if on {{ market::wire{{path: \"a\"}}(x) }} else {{ conflate(market::wire{{path: \"b\"}}(x)) }} }}
    market::heard = sees(got, market::wire.status)
}}
test t {{
    bind either{{on: true}}
    bind opens
    bind market::steady{{level: 1}}
    bind echo at \"a\"
    bind echo at \"b\"
    assert eval read() == []
}}
"
    ));
    let types = "::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>";
    in_order(
        &text,
        &[
            &format!("Form::plain, {types}, false, false>{{0}}(wiring_, "),
            &format!("Form::conflate, {types}, false, false>{{1}}(wiring_, "),
        ],
    );
    in_order(
        &text,
        &[
            "const ::hglrt::channels::CallSites sites_",
            "::hglrt::channels::Form::plain}, {",
            "::hglrt::channels::Form::conflate}};",
            " = sites_",
            ".member(wiring_, {wire_status_hgl_l4_, wire_status_hgl_l7_});",
            &format!("::hglrt::channels::Beside<{types}>{{0}}(wiring_, "),
            &format!("::hglrt::channels::Beside<{types}>{{1}}(wiring_, "),
        ],
    );
    in_order(
        &text,
        &["::hglrt::services::holding(wiring_, ", ", 0}, {", ", 1}});"],
    );
}

/// SVC-13, SVC-40: a skipped site occupies a slot. A read requires a
/// composed call, checked after the conditional call has been wired.
#[test]
fn a_conditional_site_is_checked_after_the_member_read() {
    let text = written(&format!(
        r#"{CHANNELS}fn sees(status: channel_status) -> i64 {{ when {{ return 1 }} }}
adaptor optional{{on: bool}} serves market::heard {{
    while false {{ let unused = market::wire{{path: "a"}}(1) }}
    if on {{ let possible = market::wire{{path: "b"}}(2) }}
    market::heard = sees(market::wire.status)
}}
test t {{
    bind optional{{on: false}}
    bind echo at "a"
    bind echo at "b"
    assert eval read() == [1]
}}
"#
    ));
    in_order(
        &text,
        &[
            "const ::hglrt::channels::CallSites sites_",
            ".member_only = true",
            ".member(wiring_, ",
            ".read(",
            ".check_members();",
        ],
    );
    assert!(text.contains("true, false>{1}(wiring_, "));
}

/// SVC-50 to SVC-53: a call of a `publish` is a client that gives nothing. The
/// run opens the instance, told whether its dictionary crosses a feedback, the
/// adaptor is given it and assigns nothing for it, and a call or a function
/// made of it names it the same.
#[test]
fn a_publish_is_opened_called_and_closed() {
    const SHARED: &str = "publish audit(event: i64)
feed seen() -> i64
fn size(events: dict<requestor_id, i64>) -> i64 { when { return 1 } }
adaptor journal serves audit, seen { seen = size(audit.event) }
adaptor silent serves audit { }
fn each(f: fn(i64), x: i64) { f(x) }
";
    let one = "::hglrt::services::Publish<::hgraph::TS<::hgraph::Int>>{\"m::audit\"}";
    for (rest, fed_back, call) in [
        (
            "fn client(x: i64) -> i64 {\n    audit(x)\n    return seen()\n}\ntest t {\n    bind journal\n    assert eval client([1]) == [_, 1]\n}\n",
            "true",
            format!("{one}(wiring_, x_hgl);"),
        ),
        (
            "fn client() {\n    audit(seen())\n}\ntest t {\n    bind journal\n    eval client()\n}\n",
            "true",
            format!("{one}(wiring_, "),
        ),
        (
            "fn client(x: i64) -> i64 {\n    each(audit, x)\n    return x\n}\ntest t {\n    bind silent\n    assert eval client([1]) == [1]\n}\n",
            "false",
            one.to_string(),
        ),
    ] {
        let text = written(&format!("{SHARED}{rest}"));
        assert!(text.contains(&call), "no `{call}` in\n{text}");
        in_order(
            &text,
            &[
                "::hglrt::services::open_publish<::hgraph::TS<::hgraph::Int>>(wiring_, \"m::audit\", ",
                &format!("{fed_back});"),
                "::hglrt::services::close(wiring_, \"m::audit\");",
            ],
        );
        assert!(!text.contains("serve_publish"), "{text}");
    }
}

/// SVC-53, item 7: a type with a window crosses a feedback as any other does.
#[test]
fn a_published_window_crosses_a_feedback() {
    let text = written(
        "publish prices(window: rolling_window<i64, 3>)
feed last() -> i64
fn newest(events: dict<requestor_id, rolling_window<i64, 3>>) -> i64 { when { return 1 } }
fn windowed(x: i64) -> rolling_window<i64, 3> { when { return x } }
adaptor book serves prices, last { last = newest(prices.window) }
fn client() { prices(windowed(last())) }
test t {
    bind book
    eval client()
}
",
    );
    in_order(
        &text,
        &[
            "::hglrt::services::open_publish<::hgraph::TSW<::hgraph::Int, 3, 3>>(wiring_, \"m::prices\", true);",
        ],
    );
}

/// What the target makes of an application that has `bind` beside [`MARKET`],
/// whose providers are where `root` says.
fn application(bind: &str, root: ProviderRoot) -> (Vec<String>, String) {
    let live = format!(
        "application live\nuse market as market\nfn strategy() -> i64 => market::heard()\nbind market::linked\n{bind}\nrun strategy()\n"
    );
    let files = [("market.hgl", MARKET), ("m.hgl", live.as_str())];
    let (told, output) = with_providers(&files, root);
    assert_eq!(output.applications[0].blocked.is_some(), !told.is_empty());
    let files: Vec<&str> = output.files.iter().map(|file| file.text.as_str()).collect();
    (told, files.join("\n"))
}

/// What the target says and makes of `files`, whose providers are where `root`
/// says.
pub(super) fn with_providers(
    files: &[(&str, &str)],
    root: ProviderRoot,
) -> (Vec<String>, hgl_hgraph::Output) {
    let (_, program, mut diagnostics) = analysed(files);
    let before = diagnostics.len();
    let lowered = hgl_lower::lower(
        &program,
        hgl_hgraph::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let name = |_: hgl_diagnostics::Location| String::new();
    let files = ProviderFiles {
        root,
        header: &|_| Committed::Format(FORMAT),
    };
    let output = hgl_hgraph::transpile(&lowered, &name, files, &mut diagnostics);
    let told = diagnostics.as_slice()[before..].iter();
    (told.map(|one| one.message.clone()).collect(), output)
}

/// SVC-11, NATIVE-7: an application that binds a native adaptor is not run
/// without its provider, and is told why it has none.
#[test]
fn a_native_adaptor_with_no_provider_is_refused() {
    let (told, _) = application("bind market::socket", &hgl_hgraph::provider::no_provider);
    let wanted = "the hgraph target does not write a provider of the native adaptor `socket` (a source root given has no hgl.toml to keep its provider beside) yet";
    assert!(told.iter().any(|one| one == wanted), "{told:?}");
}

/// SVC-12, SVC-20, SVC-30, SVC-44: the run holds the adaptors before it is
/// composed, evaluates the bounds in the order written, opens the instance
/// and gives its name and its wake to the graph that calls it.
#[test]
fn a_native_adaptor_serves_the_channel_a_graph_calls() {
    let (told, text) = application(
        "bind{max_status_pending: 6, max_pending: 5} market::socket",
        &|_| Ok("native/hgraph".to_string()),
    );
    assert_eq!(told, [""; 0]);
    in_order(
        &text,
        &[
            "#include <hglrt/channel_calls.h>",
            "::hglrt::channels::receives(wire_called_hgl, ::hglrt::channels::Form::plain);",
            "::hglrt::channels::Call<::hglrt::channels::Form::plain, ::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>, true, false>{}(wiring_, ",
            "wire_called_hgl, wire_wake_hgl)",
        ],
    );
    in_order(
        &text,
        &[
            "::hglrt::channels::Adaptors adaptors_;",
            " = 6;",
            " = 5;",
            "const ::hglrt::services::Composing services_;",
            "::hglrt::channels::serve<::hgl_native::market_hgl::n_::socket_hgl, ::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>>(wiring_, adaptors_, \"market::wire\", ",
            "{.names = {\"socket\", \"wire\", ::std::nullopt, [] {",
            "return ::std::source_location::current();",
            "}()}, .max_pending = ",
            ".max_status_pending = ",
            "::linked_hgl(wiring_, \"market::heard\", \"market::wire\", channel_",
            ".wake, [] {",
        ],
    );
}

/// SVC-11 item 4, SVC-20, SVC-44: an open binding of a native adaptor that
/// nothing uses has its bounds evaluated, one that can fail among them, and
/// opens nothing. One that is used is not written yet (#3145).
#[test]
fn an_unused_generic_native_binding_has_its_bounds_evaluated() {
    let wires = "module wires
export channel batches<T>() -> dict<str, T>
export native adaptor typed<T> serves batches<T>
export const fn nothing() -> i64 => 0
";
    let live = "application live
use wires as wires
fn strategy() -> i64 => 1
bind{max_status_pending: 6, max_pending: 10 // wires::nothing()} wires::typed
run strategy()
";
    let files = [("wires.hgl", wires), ("m.hgl", live)];
    let (told, output) = with_providers(&files, &hgl_hgraph::provider::no_provider);
    assert_eq!(told, [""; 0]);
    assert!(output.applications[0].blocked.is_none());
    let files: Vec<&str> = output.files.iter().map(|file| file.text.as_str()).collect();
    let text = files.join("\n");
    let held = "[[maybe_unused]] const ::hgraph::Int option_";
    in_order(&text, &[held, " = 6;", "nothing_hgl("]);
    assert_eq!(text.matches(held).count(), 2, "{text}");
    assert!(!text.contains("adaptors_;"), "{text}");
}

/// SVC-3, CSVC-30: the runtime can distinguish these two failure contexts.
#[test]
fn native_names_preserve_an_explicit_empty_path() {
    let (told, text) = application("bind market::socket\nbind market::socket at \"\"", &|_| {
        Ok("native/hgraph".to_string())
    });
    assert_eq!(told, [""; 0]);
    in_order(
        &text,
        &[
            r#"{.names = {"socket", "wire", ::std::nullopt,"#,
            r#"{.names = {"socket", "wire", "","#,
        ],
    );
}

/// SVC-30, UNIT-14: a run that binds an adaptor whose channel nothing calls
/// converts what would be sent. Its unit includes the module that declares the
/// struct, which only the conversion names.
#[test]
fn an_uncalled_channel_brings_the_types_it_sends() {
    let wire = "module wire\n\
                struct Row {\n    x: i64\n}\n\
                export channel outcomes(send: result<Row, error>)\n\
                export native adaptor sink serves outcomes\n";
    let app = "application live\n\
               use wire as wire\n\
               fn one() -> i64 => 1\n\
               bind wire::sink\n\
               run one()\n";
    let files = [("wire.hgl", wire), ("app.hgl", app)];
    let (told, output) = with_providers(&files, &|_| Ok("native/hgraph".to_string()));
    assert_eq!(told, [""; 0]);
    let mut units = output.files.iter();
    let unit = units
        .find(|file| file.text.contains("::hglrt::channels::serve<"))
        .expect("a unit serves the channel");
    in_order(
        &unit.text,
        &[
            "wire.h\"",
            "static constexpr auto crossing_",
            "return ::hgl_native::wire_hgl::n_::Row_hgl{value_00_.x_hgl};",
            "::hglrt::channels::within(value_00_, crossing_",
        ],
    );
}

/// SVC-3b item 5, SVC-11: a run whose one binding is a generic one that
/// nothing uses has no graph of it, and is written as a run with no service.
#[test]
fn a_run_that_uses_no_generic_binding_has_no_service() {
    let text = written(
        "feed latest<T>() -> T
fn silent<T>() -> T { when { } }
adaptor open<T> serves latest<T> { latest = silent<T>() }
fn plain(x: i64) -> i64 => x
test t {
    bind open
    assert eval plain(x: [1]) == [1]
}
",
    );
    assert!(!text.contains("Composing"), "{text}");
}

/// SVC-9, FN-17: a function given in an adaptor's body captures each member
/// it reads, and the instance made for it takes each as an input, however
/// deep the function, for a generic adaptor and in a temporal child too.
#[test]
fn a_function_captures_the_members_it_reads() {
    let head = "subscribe scaled(key: i64) -> i64
subscribe latest<T>(key: T) -> i64
fn sized<T>(keys: set<T>, seen: set<T>) -> dict<T, i64> { when { } }
fn once<T>(f: fn(set<T>) -> dict<T, i64>, keys: set<T>) -> dict<T, i64> => f(keys)
fn opened() -> bool { when { } }
fn read(k: i64) -> i64 => scaled(k)
fn newest(k: str) -> i64 => latest(k)
feed joined() -> i64
fn heard() -> i64 => joined()
channel wire(send: i64) -> i64
fn told(value: i64, status: channel_status) -> i64 { when { return value } }
fn given(f: fn(i64) -> i64, x: i64) -> i64 => f(x)
";
    for (adaptor, run) in [
        (
            "adaptor desk serves scaled { scaled = once(fn(seen: set<i64>) => sized(scaled.keys, seen), scaled.keys) }",
            "read([1])",
        ),
        (
            "adaptor desk serves scaled { scaled = once(fn(a: set<i64>) => once(fn(b: set<i64>) => sized(scaled.keys, b), a), scaled.keys) }",
            "read([1])",
        ),
        (
            "adaptor desk serves scaled { scaled = if opened() { once(fn(seen: set<i64>) => sized(scaled.keys, seen), scaled.keys) } else { sized(scaled.keys, scaled.keys) } }",
            "read([1])",
        ),
        (
            "adaptor desk<T> serves latest<T> { latest = once(fn(seen: set<T>) => sized(latest.keys, seen), latest.keys) }",
            "newest([\"a\"])",
        ),
        // SVC-17: a member of a channel it calls, once and at two places.
        (
            "adaptor desk serves joined { joined = given(fn(x: i64) => told(x, wire.status), wire(1)) }
adaptor served serves wire { wire = wire.send }",
            "heard()",
        ),
        (
            "adaptor desk{near: bool = true} serves joined { joined = given(fn(x: i64) => told(x, wire.status), if near { wire(1) } else { wire(2) }) }
adaptor served serves wire { wire = wire.send }",
            "heard()",
        ),
    ] {
        let served = match adaptor.contains("served") {
            true => "    bind served\n",
            false => "",
        };
        let text = written(&format!(
            "{head}{adaptor}\ntest t {{\n    bind desk\n{served}    let made = eval {run}\n}}\n"
        ));
        assert!(text.contains("fn_capture_0_0_hgl"), "{adaptor}\n{text}");
    }
}

/// CSVC-6, CSVC-23, TYPE-9: an id is one endpoint and a scalar of a struct's
/// bundle, so a struct that holds a request's key is written wherever one that
/// holds a `str` is (#2832).
#[test]
fn a_struct_holds_a_requests_key() {
    let holds = |key: &str| {
        format!(
            "struct Asked {{ key: {key}
    to: i64 }}
struct Commands {{ asked: list<Asked> }}
struct Event {{ asked: atomic<Asked> }}
fn listed(all: atomic<list<Asked>>) -> atomic<Commands> {{ when {{ return Commands(asked: all) }} }}
fn event(one: atomic<Asked>) -> dict<i64, Event> {{
    when {{ return delta<dict<i64, Event>>(updated: {{1: delta<Event>(asked: one)}}) }}
}}
fn parts(one: atomic<Asked>) -> Asked {{ when {{ return one }} }}
fn entry(one: atomic<Asked>) -> dict<i64, Asked> {{ when {{ return {{1: one}} }} }}
"
        )
    };
    written(&holds("str"));
    let text = written(&holds("tuple<requestor_id, request_id>"));
    let key = "::hglrt::tuple_value<::hglrt::requestor_id, ::hglrt::request_id>";
    in_order(
        &text,
        &[&format!(
            "::hgraph::Field<\"key\", {key}>, ::hgraph::Field<\"to\""
        )],
    );
}

/// TYPE-9, TYPE-14, CSVC-6: the optional is on Asked, with a required
/// string, service ID or request key inside. The pair has a tuple delta.
#[test]
fn a_nullable_struct_holds_a_required_service_key_or_id() {
    let seen = |key: &str| {
        format!(
            "struct Asked {{ key: {key} }}\n\
             fn seen(one: Asked?) -> i64 {{ when {{ return 1 }} }}\n"
        )
    };
    for key in [
        "str",
        "requestor_id",
        "request_id",
        "tuple<requestor_id, request_id>",
    ] {
        let text = written(&seen(key));
        assert!(
            // A pair is a tuple, whose field the plain bundle cannot hold.
            text.contains("::hglrt::null_or<::hgraph::NativeTSB<::hgl::m_hgl::m_::Asked_hgl>>")
                || text.contains(
                    "::hglrt::null_or<::hgraph::NominalTSB<::hgl::m_hgl::m_::Asked_hgl, "
                ),
            "{key}"
        );
    }
    for key in ["tuple<request_id, requestor_id>", "tuple<str, i64>"] {
        let emitted = emit(&seen(key));
        assert!(
            emitted
                .reported
                .iter()
                .any(|message| message.contains("temporal value of `Asked?`"))
        );
    }
}

/// TYPE-14, CSVC-6: admitting the required field of a nullable struct
/// leaves the positions of a standalone nullable tuple restricted.
#[test]
fn a_nullable_tuple_of_service_ids_is_reported() {
    let emitted =
        emit("fn seen(one: tuple<request_id, requestor_id>?) -> i64 { when { return 1 } }\n");
    assert_eq!(emitted.reported.len(), 1);
    assert!(emitted.reported[0].contains("temporal value of `tuple<request_id, requestor_id>?`"));
}

/// CSVC-6, TYPE-14, TYPE-16: the SDK fixture routes a live reply through
/// a nullable request built from a delta of its key and destination.
#[test]
fn a_nullable_request_key_round_trip_is_emitted() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/services/demo.service_keys.hgl");
    let emitted = emit_with(
        &[("demo.service_keys.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == hgl_hgraph::unit_path("demo.service_keys"))
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "::hglrt::publish(out_, ::hgl::demo_hgl::service_keys_hgl::m_::d_::Asked_hgl{"
        ),
        "{unit}"
    );
    assert!(
        unit.contains("::hglrt::child<0>(::hglrt::held_view(one_hgl))"),
        "{unit}"
    );
}

/// GEN-39e, SVC-13: the switch holds the selected client's service.
#[test]
fn dispatch_holds_its_clients() {
    let text = written(
        r#"
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch fee(what: atomic<Instrument>) -> i64 => market::ticks()
fn charged(what: atomic<Instrument>) -> i64 => fee(what)
test priced {
    bind market::steady{level: 7}
    assert eval charged([Share(id: "a")]) == [7]
}
"#,
    );
    in_order(
        &text,
        &[
            "::Children children_",
            "::holding(wiring_",
            "::hglrt::switch_<",
        ],
    );
}

/// GEN-39g, SVC-11, SVC-13: a layout holds its client as any child does, and each
/// call that chooses one names it (#4513).
#[test]
fn a_client_on_a_round_is_held() {
    let text = written(
        r#"
abstract struct Instrument { id: str }
struct Share : Instrument {}
struct Lent : Instrument { on: atomic<Instrument?> = null }
dispatch fee(what: atomic<Instrument>) -> i64 => market::ticks()
impl fn fee(what: atomic<Lent>) -> i64 => fee(not_null(what.on))
fn charged(what: atomic<Instrument>) -> i64 => fee(what)
test parts {
    bind market::steady{level: 7}
    assert eval charged([Lent(id: "b", on: Share(id: "a"))]) == [7]
}
"#,
    );
    assert_eq!(text.matches("::hglrt::Round::into(").count(), 1, "{text}");
    assert_eq!(text.matches("::hglrt::Round::on()").count(), 1, "{text}");
    assert_eq!(
        text.matches("round_.reads({\"market::ticks\"});").count(),
        1,
        "{text}"
    );
    let held = text.matches("::hglrt::services::holding(wiring_").count();
    assert_eq!(held, 2, "{text}");
}

/// SVC-13, GEN-39e.7: an `if` around a dispatch holds the clients of what the
/// program chooses in it, where the dispatch stands in it or in a graph called there.
#[test]
fn a_branch_holds_the_clients_of_a_dispatch_in_it() {
    let charged = "fn charged(what: atomic<Instrument>) -> i64 => fee(what)";
    for (helper, call) in [("", "fee(what)"), (charged, "charged(what)")] {
        let text = written(&format!(
            r#"
abstract struct Instrument {{ id: str }}
struct Share : Instrument {{}}
dispatch fee(what: atomic<Instrument>) -> i64 => market::ticks()
{helper}
fn opened(open: bool, what: atomic<Instrument>) -> i64 {{
    if open {{ return {call} }}
    return 0
}}
test priced {{
    bind market::steady{{level: 7}}
    assert eval opened([true], [Share(id: "a")]) == [7]
}}
"#
        ));
        // The switch of the dispatch, and the `if` around it.
        let held = text.matches("::hglrt::services::holding(wiring_").count();
        assert_eq!(held, 2, "{text}");
    }
}
