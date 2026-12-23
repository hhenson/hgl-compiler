//! A program that reaches a service (SVC-4 to SVC-11): what the hgraph
//! target writes for the clients, the adaptors, the channels and a run, and
//! the native adaptors that it writes none of yet, which it says once
//! (SVC-12, hgl-compiler#2001). A run that fails admission is reported by
//! lowering. What the programs do when they run is tested with `hgl_cli`.

use super::{CALLABLE_LIMITS, Emitted, emit_with, read_program, transpile_for};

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

/// Asserts that `text` holds each of `parts`, in this order.
fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = text[from..]
            .find(part)
            .unwrap_or_else(|| panic!("no `{part}` after the ones before it in\n{text}"));
        from += at + part.len();
    }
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
            "::hglrt::services::holding(wiring_, ",
            "{\"market::ticks\"})",
        ],
    );
    let text = written(&format!(
        "fn drop(x: i64) {{ when {{ }} }}\nfn read(x: bool) -> i64 {{\n    if x {{ drop(market::ticks()) }}\n    return 1\n}}\n{bind}"
    ));
    assert!(text.contains("::hglrt::services::holding_sink<"), "{text}");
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

/// SVC-23: a run whose feedbacks only wiring decides is not written yet
/// (#2592), and says so. The others of the program are.
#[test]
fn a_run_that_is_not_timed_is_left_out() {
    let emitted = emit(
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
    let [told] = &emitted.reported[..] else {
        panic!("{:?}", emitted.reported);
    };
    assert!(told.contains("#2592"), "{told}");
    assert_eq!(emitted.blocked("unsettled").as_deref(), Some(told.as_str()));
    assert_eq!(emitted.blocked("settled"), None);
}

/// The report at `place` of `m.hgl`.
fn refused(place: &str) -> String {
    let form = hgl_lower::reasons::NATIVE_ADAPTORS.text;
    format!("m.hgl:{place} the hgraph target does not write {form} yet")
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
/// calls is given the status and the error, and is composed where the run
/// says which instance `market::wire` is.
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
    in_order(&text, &["#include <hglrt/service_channels.h>"]);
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
            &format!(
                "::hglrt::services::Calling calls_01_{{{{{{\"market::wire\", {instance}}}}}}};"
            ),
            ".status, ",
            ".failure);",
            &format!("::hglrt::services::close(wiring_, {instance});"),
        ],
    );
}

/// SVC-16: each form of a call, by the channel's name, which the run gives an
/// instance; `max_burst` may read an option of the adaptor.
#[test]
fn a_channel_call_is_written_in_its_form() {
    for (call, made) in [
        ("market::wire(1)", "Form::plain, S>{NAME}(wiring_, "),
        (
            "conflate(market::wire(1))",
            "Form::conflate, S>{NAME}(wiring_, ",
        ),
        (
            "total(burst(market::wire(1)))",
            "Form::burst, S>{NAME}(wiring_, ",
        ),
        (
            "total(burst{max_burst: most + 1}(market::wire(1)))",
            "Form::burst, S>{NAME, ::hglrt::add__i64_i64(most_hgl, 1)}(wiring_, ",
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
        let made = made
            .replace(
                "S>",
                "::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>>",
            )
            .replace("NAME", "::hglrt::services::called(\"market::wire\")");
        in_order(
            &text,
            &[&format!(
                "::hglrt::services::Channel<::hglrt::services::{made}"
            )],
        );
    }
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
            "Form::plain, {types}, false>{{::hglrt::services::called(\"market::wire\")}}(wiring_)"
        )],
    );
    in_order(
        &text,
        &[&format!(
            "::hglrt::services::send_beside<{types}>(wiring_, ::hglrt::services::called(\"market::wire\"), "
        )],
    );
    in_order(
        &text,
        &[
            "::hglrt::services::holding(wiring_, ",
            "{::hglrt::services::called(\"market::wire\")})",
        ],
    );
    in_order(
        &text,
        &["\"market::wire\", true);", "\"market::wire\", false);"],
    );
}

/// SVC-12: a graph is given the status of one instance of a channel, so one
/// whose calls of it name two, in branches that the build chooses between,
/// is not written yet.
#[test]
fn calls_of_two_instances_in_one_adaptor_are_not_written() {
    let emitted = emit(&format!(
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
    let [told] = &emitted.reported[..] else {
        panic!("{:?}", emitted.reported);
    };
    assert!(told.contains("name two instances"), "{told}");
}

/// SVC-50, SVC-51, #2010: analysis says that a `publish` served or called is
/// not supported yet, so no run of one reaches the target. Were one to, the
/// target says the same in its place: it is no channel, and it is not left
/// out with nothing said.
#[test]
fn a_publish_is_not_supported_yet() {
    let text = "module m
publish trades(price: i64)
feed level() -> i64
adaptor book serves trades, level { level = 1 }
adaptor flat serves level { level = 1 }
fn read() -> i64 => level()
fn told(x: i64) -> i64 {
    trades(x)
    x
}
test serves {
    bind book
    assert eval read() == [1]
}
test calls {
    bind book
    assert eval told([1]) == [1]
}
test neither {
    bind flat
    assert eval read() == [1]
}
";
    let files = [("m.hgl", text)].into_iter();
    let (sources, program, rejected) = read_program(files.chain(hgl_analyser::CORE_FILES));
    let rejected = rejected.as_slice().iter().map(|told| &*told.message);
    let rejected: Vec<_> = rejected.collect();
    assert_eq!(
        rejected,
        [
            "a `serves` of a `publish` is not supported yet (hgl-compiler#2010)",
            "a call of a `publish` is not supported yet (hgl-compiler#2010)",
        ]
    );
    let mut told = hgl_diagnostics::Diagnostics::new();
    let lowered = hgl_lower::lower(&program, CALLABLE_LIMITS, &mut told);
    let output = transpile_for(&lowered, &|_| true, None, &mut told);
    let reported = told.as_slice().iter().map(|told| told.message.clone());
    let emitted = Emitted {
        reported: reported.collect(),
        sources,
        output,
    };
    let form = hgl_lower::reasons::PUBLISHES.text;
    let told = format!("the hgraph target does not write {form} yet");
    assert_eq!(emitted.reported, [told.as_str()]);
    let told = format!("m.hgl:8:5 {told}");
    assert_eq!(emitted.blocked("serves").as_deref(), Some(told.as_str()));
    assert_eq!(emitted.blocked("calls").as_deref(), Some(told.as_str()));
    assert_eq!(emitted.blocked("neither"), None);
}

/// SVC-11: an application that binds a native adaptor is not run without it.
#[test]
fn an_application_that_binds_a_native_adaptor_is_refused() {
    let application = |bind: &str| {
        emit_with(
            &[
                ("market.hgl", MARKET),
                (
                    "m.hgl",
                    &format!(
                        "application live\nuse market as market\nfn strategy() -> i64 => 1\n{bind}\nrun strategy()\n"
                    ),
                ),
            ],
            &|_| true,
        )
    };
    let emitted = application("bind market::socket");
    assert_eq!(emitted.reported, [refused("4:1")]);
    assert!(emitted.output.applications[0].blocked.is_some());
    let emitted = application("bind market::steady{level: 1}");
    assert_eq!(emitted.reported, [""; 0]);
    assert!(emitted.output.applications[0].blocked.is_none());
}
