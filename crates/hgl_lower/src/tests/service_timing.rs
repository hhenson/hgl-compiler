//! Tests of the timing of a run's services: where its feedbacks stand and
//! how its adaptors are ordered (SVC-22 to SVC-24, SVC-39,
//! hgl-compiler#1998). The adaptors are the chapter's, with the functions
//! it leaves out written short.

use hgl_analyser::{Detail, InterfaceKind};
use hgl_diagnostics::Diagnostics;

use super::PASSES;
use super::support::services::{DESK, LIMITS, LIVE, MARKET, failures, reports, with};
use crate::services::Delivery;
use crate::work::{Work, counted};

/// The interfaces and the functions that the adaptors below name.
const SHARED: &str = r#"module m
feed a() -> i64
feed b() -> i64
subscribe s1(key: i64) -> i64
subscribe s2(key: i64) -> i64
subscribe quotes(symbol: str) -> f64
channel wire(send: i64) -> i64
request ask{timeout: duration = 1s}(n: i64) -> response<i64, i64>
feed held() -> result<i64, error>
fn count_of(keys: set<i64>) -> i64 { when valid(keys) { return 1 } }
fn symbols_of(keys: set<str>) -> i64 { when valid(keys) { return 1 } }
fn prices_of(keys: set<str>) -> dict<str, f64> { when valid(keys) { return {:} } }
fn known(n: i64) -> dict<i64, i64> { when valid(n) { return {:} } }
fn total_of(requests: dict<tuple<requestor_id, request_id>, i64>) -> i64 { when valid(requests) { return 1 } }
fn acks(n: i64) -> dict<tuple<requestor_id, request_id>, result<i64, error>> { when valid(n) { return {:} } }
fn answer(requests: dict<tuple<requestor_id, request_id>, i64>, h: result<i64, error>) -> dict<tuple<requestor_id, request_id>, result<i64, error>> { when valid(requests) && valid(h) { return {:} } }
fn read(o: result<i64, error>) -> i64 { when valid(o) { return 1 } }
fn one() -> i64 { when { return 1 } }
"#;

/// `SHARED` with `adaptors`, and a test of `binds` that evaluates `entry`.
fn text(adaptors: &str, binds: &str, entry: &str) -> String {
    let binds: String = binds
        .split(',')
        .map(|bind| format!("    bind {}\n", bind.trim()))
        .collect();
    format!("{SHARED}{adaptors}\ntest t {{\n{binds}    assert eval {entry} == [1]\n}}\n")
}

/// What `files` have fed back, as `name.keys`, `name.requests`, a
/// `publish`'s `name.member` and `name.response`, for each adaptor graph of the one plan in turn, and
/// the order of the graphs by the names of their adaptors.
fn timing(files: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    let program = super::program(files);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (_, _, plan) = lowered.services.plans().next().expect("a plan");
    let name =
        |(module, one): (usize, usize)| program.modules[module].declarations[one].name.clone();
    let mut fed_back = Vec::new();
    for served in plan.graphs.iter().flat_map(|graph| &graph.serves) {
        let interface = name(served.interface);
        let (module, declaration) = served.interface;
        let member = match program.modules[module].declarations[declaration]
            .kind
            .interface()
        {
            Some(InterfaceKind::Request) => "requests",
            // SVC-52: the member has the parameter's name.
            Some(InterfaceKind::Publish) => match &program.modules[module].details[declaration] {
                Detail::Callable(signature) => &signature.parameters[0].name,
                other => panic!("{other:?}"),
            },
            _ => "keys",
        };
        for (delivery, side) in [(served.arrives, member), (served.response, "response")] {
            if delivery == Some(Delivery::FedBack) {
                fed_back.push(format!("{interface}.{side}"));
            }
        }
    }
    let order = plan.order.iter();
    let order = order.map(|&graph| name(plan.bindings[plan.graphs[graph].binding].adaptor));
    (fed_back, order.collect())
}

/// What is fed back in a run of the one adaptor `x`, which `adaptor` is.
#[track_caller]
fn fed_back(adaptor: &str, expected: &[&str]) {
    let stub = "adaptor stub serves wire { wire = 0 }\n";
    let calls_wire = adaptor.contains("wire(");
    let binds = if calls_wire { "x, stub" } else { "x" };
    let text = text(&format!("{stub}{adaptor}"), binds, "one()");
    let (found, _) = timing(&[("m.hgl", &text)]);
    assert_eq!(found, expected, "{adaptor}");
}

/// The failures of a run of `adaptors` under `binds`.
fn failed(adaptors: &str, binds: &str) -> Vec<String> {
    failures(&[("m.hgl", &text(adaptors, binds, "one()"))])
}

/// SVC-23, SVC-24: "`scaled` depends on `scaled.keys`" and "`doubled`
/// depends on `doubled.requests`".
#[test]
fn the_feedbacks_of_desk() {
    let (found, order) = timing(&[DESK]);
    assert_eq!(
        found,
        ["scaled.keys", "doubled.requests", "doubled.response"]
    );
    assert_eq!(order, ["desk"]);
}

/// SVC-21: the latency is the adaptor's, the same for every client. Each
/// eval of the test has another client, and one timing.
#[test]
fn every_client_has_one_timing() {
    let program = super::program(&[DESK]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let plans = lowered.services.plans();
    let serves: Vec<_> = plans.map(|(_, _, plan)| &plan.graphs[0].serves).collect();
    assert_eq!(serves.len(), 4);
    assert!(serves.iter().all(|one| *one == serves[0]), "{serves:?}");
}

/// SVC-24: `fix` of the model as written, and with each other line of the
/// table's three.
#[test]
fn the_three_rows_of_a_request() {
    let rows = |market: &str, live: &str| {
        let (found, _) = timing(&[(MARKET.0, market), (LIVE.0, live)]);
        let one: Vec<String> = found.iter().take(found.len() / 2).cloned().collect();
        assert_eq!(found, [one.clone(), one.clone()].concat(), "both graphs");
        one
    };
    assert_eq!(rows(MARKET.1, LIVE.1), ["quotes.keys"]);
    let second = with(
        MARKET,
        "serves ticks, quotes, place {",
        "serves ticks, quotes, place, pending {\n    pending = count_of(place.requests)",
    );
    let second = format!(
        "{}\nexport feed pending() -> i64\nfn count_of(requests: dict<tuple<requestor_id, request_id>, atomic<Order>>) -> i64 {{ when {{ }} }}\n",
        second.1
    );
    assert_eq!(rows(&second, LIVE.1), ["quotes.keys", "place.requests"]);
    let first = with(
        MARKET,
        "place = acks_of(msgs)",
        "place = acks_and(msgs, place.requests)",
    );
    let first = format!(
        "{}\nfn acks_and(msgs: atomic<list<Msg>>, requests: dict<tuple<requestor_id, request_id>, atomic<Order>>) -> dict<tuple<requestor_id, request_id>, result<Ack, error>> {{ when {{ }} }}\n",
        first.1
    );
    assert_eq!(
        rows(&first, LIVE.1),
        ["quotes.keys", "place.requests", "place.response"]
    );
}

/// SVC-23 item 2: every output the adaptor assigns is judged, and the
/// result for a channel it serves is not.
#[test]
fn the_outputs_judged_are_those_of_services() {
    fed_back(
        "adaptor x serves quotes, wire {
    quotes = {:}
    wire = symbols_of(quotes.keys)
}",
        &[],
    );
    fed_back(
        "adaptor x serves quotes, wire {
    quotes = prices_of(quotes.keys)
    wire = 0
}",
        &["quotes.keys"],
    );
    fed_back(
        "adaptor x serves quotes, a {
    quotes = {:}
    a = symbols_of(quotes.keys)
}",
        &["quotes.keys"],
    );
    fed_back(
        "adaptor x serves s1 { s1 = known(wire(count_of(s1.keys))) }",
        &[],
    );
}

/// SVC-23 item 1, SVC-24, TIME-2: a temporal branch takes the argument
/// even when the in-place graph called inside it ignores that argument.
#[test]
fn a_child_takes_the_argument_of_an_in_place_call() {
    let adaptor = |value: &str| {
        format!(
            "fn first(used: i64, unused: i64) -> i64 => used
fn enabled() -> bool {{ yield 0s: true }}
adaptor x serves ask {{
    let n = total_of(ask.requests)
    let value = {value}
    ask = acks(value)
}}"
        )
    };
    fed_back(&adaptor("first(one(), n)"), &[]);
    fed_back(
        &adaptor("if enabled() { first(one(), n) } else { one() }"),
        &["ask.requests", "ask.response"],
    );
}

/// CTRL-14, SVC-23: the channel alone reads the second result, but
/// the first has the same host and therefore the same inputs.
#[test]
fn a_selection_shares_inputs_across_results() {
    fed_back(
        "fn enabled() -> bool { yield 0s: true }
adaptor x serves s1, wire {
    let n = count_of(s1.keys)
    var left = one()
    var right = one()
    if enabled() {
        left = one()
        right = n
    }
    s1 = known(left)
    wire = right
}",
        &["s1.keys"],
    );
}

/// CTRL-14, SVC-23: the absent arm forwards the incoming right binding
/// to the channel. Replacing it in both arms removes that input.
#[test]
fn a_forwarded_binding_reaches_the_other_result() {
    let adaptor = "fn enabled() -> bool { yield 0s: true }
adaptor x serves s1, wire {
    var left = one()
    var right = count_of(s1.keys)
    if enabled() {
        left = one()
        right = one()
    }
    s1 = known(left)
    wire = right
}";
    fed_back(adaptor, &["s1.keys"]);
    let replaced = adaptor.replace("    }\n", "    } else { right = one() }\n");
    fed_back(&replaced, &[]);
}

/// CTRL-5, CTRL-14, SVC-23: the continuing cases give only the return
/// value. The incoming x matters only if the continuation reads it.
#[test]
fn a_returning_switch_keeps_its_bindings_inside_the_child() {
    let source = "fn route(key: i64, n: i64) -> i64 {
    var x = n
    var y = one()
    switch key {
        case 0: return one()
        case 1: x = one()
        default: y = one()
    }
    x = one()
    return x
}
adaptor x serves s1 { s1 = known(route(one(), count_of(s1.keys))) }";
    let delivery = |body| planned(&text(body, "x", "one()")).graphs[0].serves[0].arrives;
    assert_eq!(delivery(source), Some(Delivery::Direct));
    let read = source.replace("    x = one()\n", "");
    assert_eq!(delivery(&read), Some(Delivery::FedBack));
}

/// SVC-40 item 6, SVC-23: the child sends n wherever it was made.
/// Selecting the argument alone leaves the channel call outside.
#[test]
fn the_child_sends_the_outside_channel_argument() {
    let adaptor = |value: &str| {
        format!(
            "fn enabled() -> bool {{ yield 0s: true }}
adaptor x serves s1 {{
    let n = count_of(s1.keys)
    s1 = known({value})
}}"
        )
    };
    for sent in ["n", "n + 1"] {
        let value = format!("if enabled() {{ wire({sent}) }} else {{ one() }}");
        fed_back(&adaptor(&value), &["s1.keys"]);
    }
    fed_back(&adaptor("wire(if enabled() { n } else { one() })"), &[]);
    // SVC-23 item 1: the condition counts as the argument does.
    fed_back(
        "fn wanted(n: i64) -> bool { when valid(n) { return n > 0 } }
adaptor x serves s1 {
    s1 = known(if wanted(count_of(s1.keys)) { wire(1) } else { one() })
}",
        &["s1.keys"],
    );
    // The `status` of the channel is the adaptor's graph's, and no child's.
    fed_back(
        "fn enabled() -> bool { yield 0s: true }
fn told(s: channel_status) -> i64 { when valid(s) { return 1 } }
adaptor x serves s1 {
    let n = count_of(s1.keys)
    let got = if enabled() { wire(n) } else { one() }
    s1 = known(told(wire.status))
}",
        &[],
    );
    // SVC-24: of a `request`, the response crosses a feedback too.
    for sent in ["n", "n + 1"] {
        fed_back(
            &format!(
                "fn enabled() -> bool {{ yield 0s: true }}
adaptor x serves ask {{
    let n = total_of(ask.requests)
    ask = acks(if enabled() {{ wire({sent}) }} else {{ one() }})
}}"
            ),
            &["ask.requests", "ask.response"],
        );
    }
}

/// SVC-39 item 5: "The output depends on `steps.requests` through those
/// calls (SVC-23), so every request and every response crosses a feedback".
#[test]
fn a_request_may_be_called_in_a_cycle() {
    fed_back(
        "adaptor x serves ask { ask = acks(read(ask(total_of(ask.requests)).outcome)) }",
        &["ask.requests", "ask.response"],
    );
}

/// SVC-39 item 4: the rejections of the table that are a cycle of calls.
#[test]
fn a_cycle_of_calls_with_no_request_fails() {
    let whole = "admission.call_cycle SVC-39";
    let says = "the adaptors of this run call each other in a cycle, and not every call on it is of \
                a `request`";
    assert_eq!(
        failed(
            "adaptor first serves a { a = b() + 1 }
adaptor second serves b { b = a() + 1 }",
            "first, second"
        ),
        [format!(
            "{whole} `b()`: {says}: `first` calls `b`, which `second` serves; `second` calls `a`, \
             which `first` serves"
        )]
    );
    assert_eq!(
        failed("adaptor own serves a { a = a() + 1 }", "own"),
        [format!(
            "{whole} `a()`: {says}: `own` calls `a`, which it serves itself"
        )]
    );
    assert_eq!(
        failed(
            "adaptor a1 serves s1 {
    let u = s2(count_of(s1.keys))
    s1 = {:}
}
adaptor a2 serves s2 {
    let u = s1(count_of(s2.keys))
    s2 = {:}
}",
            "a1, a2"
        ),
        [format!(
            "{whole} `s2(count_of(s1.keys))`: {says}: `a1` calls `s2`, which `a2` serves; `a2` \
             calls `s1`, which `a1` serves"
        )]
    );
    // The `feed` is the one on it that may not be there.
    assert_eq!(
        failed(
            "adaptor first serves held { held = ask(1).outcome }
adaptor second serves ask { ask = answer(ask.requests, held()) }",
            "first, second"
        ),
        [format!(
            "{whole} `held()`: {says}: `second` calls `held`, which `first` serves; `first` calls \
             `ask`, which `second` serves"
        )]
    );
}

/// SVC-39 item 4: "directly or through further adaptors". Two groups are
/// two reports, and a call beside a cycle is on none.
#[test]
fn each_group_of_adaptors_in_a_cycle_is_reported_once() {
    let failed = failed(
        "feed c() -> i64
feed d() -> i64
feed e() -> i64
adaptor pa serves a { a = b() + d() }
adaptor pb serves b { b = c() + 1 }
adaptor pc serves c { c = a() + d() }
adaptor pd serves d { d = 1 }
adaptor pe serves e { e = e() + a() }",
        "pa, pb, pc, pd, pe",
    );
    assert_eq!(failed.len(), 2, "{failed:#?}");
    assert!(
        failed[0].ends_with(
            "`pa` calls `b`, which `pb` serves; `pb` calls `c`, which `pc` serves; `pc` calls \
             `a`, which `pa` serves"
        ),
        "{failed:#?}"
    );
    assert!(failed[1].ends_with("`pe` calls `e`, which it serves itself"));
}

/// SVC-22: an adaptor stands after those whose `feed` or `subscribe` it
/// calls, whatever the order of the `bind`s. A `request` puts none first.
#[test]
fn what_serves_is_before_what_reads_it() {
    let ordered =
        |adaptors: &str, binds: &str| timing(&[("m.hgl", &text(adaptors, binds, "one()"))]).1;
    let chain = "adaptor pa serves a { a = b() + 1 }
adaptor pb serves b { b = s1(1) + 1 }
adaptor ps serves s1 { s1 = {:} }";
    assert_eq!(ordered(chain, "pa, pb, ps"), ["ps", "pb", "pa"]);
    assert_eq!(ordered(chain, "ps, pa, pb"), ["ps", "pb", "pa"]);
    let asks = "adaptor pa serves a { a = read(ask(1).outcome) }
adaptor pk serves ask { ask = {:} }";
    assert_eq!(ordered(asks, "pa, pk"), ["pa", "pk"]);
}

/// CTRL-1, SVC-11 item 4: the value a `bind` gives an option decides what
/// its graph composes, so two `bind`s of one adaptor may differ.
#[test]
fn an_option_decides_the_feedback() {
    let adaptor = "adaptor x{deep: bool = false} serves s1 {
    let n = if deep { count_of(s1.keys) } else { one() }
    s1 = known(n)
}";
    for (bind, expected) in [
        ("x", vec![]),
        ("x{deep: true}", vec!["s1.keys"]),
        ("x{deep: 1 > 2}", vec![]),
        ("x, x{deep: true} at \"b\"", vec!["s1.keys"]),
    ] {
        let (found, _) = timing(&[("m.hgl", &text(adaptor, bind, "one()"))]);
        assert_eq!(found, expected, "{bind}");
    }
    // A cycle that the option leaves out is none.
    let own = "adaptor x{deep: bool} serves a { a = if deep { a() } else { one() } }";
    assert!(failed(own, "x{deep: false}").is_empty());
    assert_eq!(failed(own, "x{deep: true}").len(), 1);
}

/// The one run must survive lowering, including all its adaptors.
fn planned(source: &str) -> crate::services::ServicePlan {
    let program = super::program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (_, _, plan) = lowered.services.plans().next().expect("a plan");
    assert_eq!(plan.order.len(), plan.graphs.len());
    plan.clone()
}

/// SVC-23, SVC-39 with a value that only the building of the graph has:
/// admitted with the decision left to construction (hgl-compiler#2592).
#[test]
fn what_only_wiring_decides_keeps_a_plan() {
    let counted = "const fn deep() -> bool {
    var n = 0
    while n < 1_000_000 { n += 1 }
    return n > 5
}
";
    for (adaptor, expected) in [
        (
            "adaptor x{deep: bool} serves s1 {
    let n = if deep { count_of(s1.keys) } else { one() }
    s1 = known(n)
}",
            false,
        ),
        (
            "publish audit(event: i64)
fn events_of(events: dict<requestor_id, i64>) -> i64 { when valid(events) { return 1 } }
adaptor x{deep: bool} serves audit, a {
    a = if deep { events_of(audit.event) } else { one() }
}",
            false,
        ),
        (
            "adaptor x{deep: bool} serves a { a = if deep { a() } else { one() } }",
            true,
        ),
    ] {
        let text = text(&format!("{counted}{adaptor}"), "x{deep: deep()}", "one()");
        let plan = planned(&text);
        assert_eq!(plan.check_wiring, expected);
        if !expected {
            assert_eq!(plan.graphs[0].serves[0].arrives, Some(Delivery::Wiring));
        }
        assert!(failures(&[("m.hgl", &text)]).is_empty(), "admitted");
    }
}

/// The functions of the two adaptors `spy` and `caller` of SVC-39's fifth
/// rejection, with the `client` that `body` is.
fn spied(body: &str) -> String {
    let adaptors = format!(
        "feed echo_sent() -> i64
adaptor spy serves wire, echo_sent {{
    wire = 0
    echo_sent = wire.send + 1
}}
adaptor caller serves ask {{ ask = acks(wire(total_of(ask.requests))) }}
fn on(n: i64) -> bool {{ when valid(n) {{ return n > 0 }} }}
fn client(y: i64) -> i64 {{
{body}
}}"
    );
    text(&adaptors, "spy, caller", "client([1])")
}

const CYCLE: &str = "admission.connection_cycle SVC-39";
const FORM: &str = "the connections of this run form a cycle, and no feedback stands on it";

/// SVC-39 items 1 to 3: the rejections of the table that are a cycle of
/// connections and none of calls.
#[test]
fn a_cycle_of_connections_with_no_feedback_fails() {
    assert_eq!(
        failed(
            "adaptor caller serves s1 { s1 = known(wire(count_of(s1.keys))) }
adaptor stub serves wire { wire = s1(wire.send) }",
            "caller, stub"
        ),
        [format!(
            "{CYCLE} `wire(count_of(s1.keys))`: {FORM}: the keys of `s1`, what is sent on `wire`, \
             and back to the keys of `s1`"
        )]
    );
    assert_eq!(
        failures(&[("m.hgl", &spied("    return ask(echo_sent()).request"))]),
        [format!(
            "{CYCLE} `ask(echo_sent())`: {FORM}: what `echo_sent` gives, the requests of `ask`, \
             what is sent on `wire`, and back to what `echo_sent` gives"
        )]
    );
    // The same two adaptors with a client that closes nothing.
    let open = spied("    return ask(y).request + echo_sent()");
    assert!(reports(&[("m.hgl", &open)]).is_empty());
}

/// SVC-39: a closed cycle fails admission once. An open path also
/// passes lowering, with no build-only report.
#[track_caller]
fn check_client(client: &str, helpers: &str, cycle: bool) {
    let text = spied(client) + helpers;
    let files = [("m.hgl", text.as_str())];
    if cycle {
        let found = failures(&files);
        assert!(
            matches!(&found[..], [one] if one.starts_with(CYCLE)),
            "{client}\n{helpers}\n{found:#?}"
        );
    } else {
        let found = reports(&files);
        assert!(found.is_empty(), "{client}\n{helpers}\n{found:#?}");
    }
}

/// GEN-39e.5, SVC-39: a request sent by a generic candidate closes the
/// connection cycle only if the request reads the feed.
#[test]
fn a_request_sent_by_a_dispatch_candidate() {
    let helpers = r#"
abstract struct Instrument { id: str }
struct Share : Instrument {}
fn make_share() -> atomic<Share> { when { return Share(id: "a") } }
dispatch send<T>(what: atomic<Instrument>, v: T) -> i64
impl fn send<T>(what: atomic<Share>, v: T) -> i64 => ask(echo_sent()).request
"#;
    let client = "    return send(make_share(), y)";
    check_client(client, helpers, true);
    let open = helpers.replace("ask(echo_sent()).request", "ask(1).request + echo_sent()");
    check_client(client, &open, false);
}

/// GEN-39g.4, SVC-39: the inner selector gates even a constant request
/// in a concrete arm. Its dependency reaches the send via the layout.
#[test]
fn a_concrete_call_on_a_round_gates_the_request() {
    let template = "
abstract struct Instrument { id: i64 }
struct Note : Instrument { inner: atomic<Note?> = null }
fn note(n: i64) -> atomic<Note> { when valid(n) { return Note(id: n) } }
dispatch send(what: atomic<Instrument>) -> i64
impl fn send(what: atomic<Note>) -> i64 {
    BODY
}
";
    // GEN-39g.1, 7: keep the part concrete before passing it to the dispatch.
    let candidate = |body: &str| {
        let body = format!("let inner: atomic<Note> = not_null(what.inner)\n    {body}");
        template.replace("BODY", &body)
    };
    let helpers = candidate("return ask(1).request + send(inner)");
    let client = "    return send(note(echo_sent()))";
    check_client(client, &helpers, true);
    check_client("    return send(note(y)) + echo_sent()", &helpers, false);

    // GEN-39e.5: without the inner call the selector gates no send.
    let plain = template.replace("BODY", "return ask(1).request");
    check_client(client, &plain, false);

    // GEN-39g.4: the inner result is gated too.
    let result = candidate("return send(inner)");
    let client = "    return ask(send(note(echo_sent()))).request";
    check_client(client, &result, true);

    // GEN-39e.5: the concrete call entering the round stays plain.
    // Dropping the inner result leaves only the ERR-10 warning because
    // the request receives a constant independent of the selector.
    let ignored = spied(client) + &candidate("send(inner)\n    return 1");
    let files = [("m.hgl", ignored.as_str())];
    assert!(failures(&files).is_empty());
    assert_eq!(
        reports(&files),
        [
            "statement.no_effect ERR-10 `send(inner)`: this call has no effect, and its result is dropped"
        ]
    );
}

/// GEN-39g.6, SVC-39: the callback changes the request input to 1, so
/// the helper repeats before the candidate does. Wiring continues through
/// the layout reference and retains the first request's dependence.
#[test]
fn a_dispatch_round_can_repeat_a_helper_first() {
    let helpers = "
abstract struct Instrument { id: i64 }
struct Note : Instrument { inner: atomic<Note?> = null }
fn note(n: i64) -> atomic<Note> { when valid(n) { return Note(id: n) } }
dispatch send(what: atomic<Instrument>, n: i64) -> i64
fn runs(step: fn(i64) -> i64, n: i64) -> i64 => step(n)
impl fn send(what: atomic<Note>, n: i64) -> i64 {
    let inner: atomic<Note> = not_null(what.inner)
    return ask(n).request + runs(fn(i: i64) => send(inner, i), 1)
}
";
    let client = "    return send(note(y), echo_sent())";
    check_client(client, helpers, true);
    let open = helpers.replace("ask(n).request", "ask(1).request + n");
    check_client(client, &open, false);
}

/// GEN-39d, GEN-39e.7: only the test with a concrete derivative wires
/// an arm that reads n. Both calls have an abstract selector, so even
/// the default alone is a temporal switch taking n (TIME-2, SVC-23).
#[test]
fn a_dispatch_switch_takes_every_argument_in_each_test() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Derivative : Instrument {}
fn make_share() -> atomic<Share> => Share(id: "a")
dispatch pick(what: atomic<Instrument>, n: i64) -> i64 => 1
impl fn pick(what: atomic<Derivative>, n: i64) -> i64 => n
fn pick_any(what: atomic<Instrument>, n: i64) -> i64 => pick(what, n)
subscribe s(key: i64) -> i64
fn count_of(keys: set<i64>) -> i64 { when valid(keys) { return 1 } }
fn known(n: i64) -> dict<i64, i64> { when valid(n) { return {:} } }
adaptor x serves s { s = known(pick_any(make_share(), count_of(s.keys))) }
fn entry(y: i64) -> i64 => s(y)
test plain {
    bind x
    assert eval entry([1]) == [1]
}
test more {
    struct Swap : Derivative {}
    bind x
    assert eval entry([1]) == [1]
}
"#;
    let program = super::program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let plans = lowered.services.plans();
    let arrives: Vec<_> = plans
        .map(|(_, _, plan)| plan.graphs[0].serves[0].arrives)
        .collect();
    assert_eq!(arrives, [Some(Delivery::FedBack); 2]);
}

/// GEN-39e.5, SVC-23: the same unused argument on a concrete call
/// reaches no switch and does not delay the subscription.
#[test]
fn a_concrete_dispatch_ignores_an_unused_argument() {
    let adaptor = r#"abstract struct Instrument { id: str }
struct Share : Instrument {}
fn make_share() -> atomic<Share> => Share(id: "a")
dispatch pick(what: atomic<Instrument>, n: i64) -> i64 => 1
adaptor x serves s1 { s1 = known(pick(make_share(), count_of(s1.keys))) }"#;
    let plan = planned(&text(adaptor, "x", "one()"));
    assert_eq!(plan.graphs[0].serves[0].arrives, Some(Delivery::Direct));
}

/// SVC-39: an unused call before or after the one feeding `ask` must
/// leave the same connection to `echo_sent` (hgl-compiler#3488).
#[track_caller]
fn in_both_orders(function: &str, unused: &str, direct: &str, cycle: bool) {
    let binding = format!("let z = {direct}");
    for (first, second) in [(unused, binding.as_str()), (binding.as_str(), unused)] {
        let client = format!(
            "    let e = echo_sent()
    {first}
    {second}
    return ask(z).request"
        );
        check_client(&client, function, cycle);
    }
}

/// SVC-39: only the nested call has room for fewer than 32 passes.
#[test]
fn a_direct_call_keeps_its_loop_passes() {
    for index in [31, 32] {
        let pick = format!(
            "fn pick(x: i64, y: i64) -> i64 {{
    var v = y
    for i in 0..<32 {{ if i == {index} {{ v = x }} }}
    return v
}}
"
        );
        in_both_orders(
            &pick,
            "for j in 0..<33 { let unused = pick(e, y) }",
            "pick(e, y)",
            index == 31,
        );
    }
}

/// SVC-39: only the long recursion loses the known depth at the base case.
#[test]
fn a_direct_call_keeps_its_recursion_depth() {
    let down = "fn down(x: i64, y: i64, const left: i64) -> i64 {
    if left > 0 { return down(y, x, left - 1) }
    return x
}
";
    let unused = "let unused = down(e, y, 16)";
    in_both_orders(down, unused, "down(e, y, 2)", true);
    in_both_orders(down, unused, "down(e, y, 1)", false);
}

/// SVC-39, FN-15: when the depth is unknown, repeated calls with the
/// same inputs still agree on the known base case.
#[test]
fn an_unknown_depth_keeps_the_same_base_case() {
    check_client(
        "    var n = 0
    clear(n)
    return ask(down(echo_sent(), y, n, true)).request",
        "const fn clear(var n: i64) { n = 0 }
fn down(x: i64, y: i64, const left: i64, const keep: bool) -> i64 {
    if left > 0 { return down(x, y, left - 1, keep) }
    return if keep { x } else { y }
}
",
        true,
    );
}

/// SVC-39, FN-15: each pair of recursive calls halves the remaining
/// loop passes, but every terminating path agrees on `keep`.
#[test]
fn changing_loop_room_keeps_the_recursive_base_case() {
    let helpers = "const fn clear(var n: i64) { n = 0 }
fn down(x: i64, y: i64, const left: i64, const keep: bool, const turn: bool) -> i64 {
    if left > 0 {
        if turn { return down(x, y, left - 1, keep, false) }
        var z = x
        for i in 0..<2 { z = down(x, y, left - 1, keep, true) }
        return z
    }
    return if keep { x } else { y }
}
";
    for keep in [true, false] {
        let client = format!(
            "    var n = 0
    clear(n)
    return ask(down(echo_sent(), y, n, {keep}, true)).request"
        );
        check_client(&client, helpers, keep);
    }
}

/// Both calls use tag 2. Only the direct path has tag 0 active when
/// tag 2 calls it. The optional return to tag 3 joins the whole group.
#[track_caller]
fn recursive_orders(warm: &str, unused: &str, back: &str, base: &str) {
    let down = "const fn clear(var n: i64) { n = 0 }
fn down(x: i64, y: i64, const left: i64, const tag: i64) -> i64 {
    if tag == 3 {
        let e = x
        let n = left
        WARM
        FIRST
        SECOND
        return z
    }
    if tag == 1 { return down(x, y, left, 2) }
    if tag == 2 {
        BACK
        return down(x, y, left, 0)
    }
    BASE
}
";
    let helpers = down
        .replace("WARM", warm)
        .replace("BACK", back)
        .replace("BASE", base);
    let direct = "let z = down(e, y, n, 0)";
    for (first, second) in [(unused, direct), (direct, unused)] {
        let helpers = helpers.replace("FIRST", first).replace("SECOND", second);
        check_client(
            "    var n = 0
    clear(n)
    return ask(down(echo_sent(), y, n, 3)).request",
            &helpers,
            true,
        );
    }
}

const BACK: &str = "if left == 1 { return down(x, y, left - 1, 3) }";

/// SVC-39, FN-15: the direct path reads tag 0 with all its passes
/// available, while the unused one has only 31 left.
#[test]
fn recursive_calls_keep_their_outer_loop_room() {
    let base = "if left > 0 {
        var z = x
        for j in 0..<33 { z = down(x, y, left - 1, 2) }
        return z
    }
    var v = y
    for i in 0..<32 { if i == 31 { v = x } }
    return v";
    let unused = "for j in 0..<33 { let unused = down(e, y, n, 1) }";
    for back in ["", BACK] {
        recursive_orders("", unused, back, base);
    }
    // A nested call reads tag 2, whose own answer depends on tag 0.
    let nested = "if left == 1 {
            var w = x
            for i in 0..<2 { w = down(x, y, left - 1, 4) }
            return w
        }";
    let base = format!("if tag == 4 {{ return down(x, y, left, 2) }}\n    {base}");
    recursive_orders("", unused, nested, &base);
}

/// SVC-39, FN-15: at the same loop budget, only the direct path can
/// reach tag 17 before exhausting the known depth.
#[test]
fn recursive_calls_keep_their_outer_depth() {
    let base = "if tag == 0 {
        if left > 0 { return down(x, y, left - 1, 2) }
        return down(x, y, left, 4)
    }
    if tag < 17 { return down(x, y, left, tag + 1) }
    return if tag == 17 { x } else { y }";
    let unused = "let unused = down(e, y, n, 1)";
    recursive_orders("", unused, BACK, base);
    // Tag 4 has already lost the known base case at depth 4 when
    // the unused path first calls it from tag 0 at the same depth.
    let primed = format!(
        "if tag == 20 || tag == 21 {{ return down(x, y, left, tag + 1) }}
    if tag == 22 {{ return down(x, y, left, 4) }}
    {base}"
    );
    recursive_orders("let warm = down(x, y, left, 20)", unused, "", &primed);
}

/// One SVC-39 walk of `client`, counting body walks, edge visits and
/// entries retained to answer reachability queries.
fn work(client: &str, helpers: &str) -> (usize, usize, usize) {
    use crate::services::BodyId;
    use crate::services::flow::Flows;

    let source = spied(client) + helpers;
    let program = super::program(&[("m.hgl", &source)]);
    let instances = super::typed(&program, LIMITS);
    let mut flows = Flows::new(&program, &instances);
    let module = program.modules.iter().position(|m| m.path == "m").unwrap();
    let client = super::declaration(&program.modules[module], "client");
    flows
        .graph(BodyId::Declared((module, client)), &[])
        .unwrap();
    flows.work()
}

/// FN-15: `clear` leaves the selector unknown. Each choice changes
/// the tag, but the tag does not affect the result.
fn fan(tags: usize) -> String {
    let mut source = String::from(
        "const fn clear(var n: i64) { n = 0 }
fn fan(x: i64, const left: i64, const n: i64, const tag: i64) -> i64 {
    if left == 0 { return x }
    switch n {
",
    );
    for tag in 0..tags {
        let label = if tag + 1 == tags {
            "default".to_string()
        } else {
            format!("case {tag}")
        };
        source.push_str(&format!(
            "        {label}: return fan(x, left - 1, n, {tag})\n"
        ));
    }
    source + "    }\n}\n"
}

fn fan_client(depth: &str) -> String {
    format!(
        "    var n = 0
    clear(n)
    return ask(fan(echo_sent(), {depth}, n, 0)).request"
    )
}

/// SVC-39: four possible calls per level, regardless of the tags on the
/// way to that level. A decreasing depth cannot revisit an active call.
#[test]
fn decreasing_recursion_shares_each_level() {
    let helpers = fan(4);
    for depth in [2, 4] {
        // The client, the first fan, then four invocations per level.
        assert_eq!(
            work(&fan_client(&depth.to_string()), &helpers).0,
            2 + 4 * depth
        );
    }
    check_client(&fan_client("15"), &helpers, true);
}

/// SVC-39: with unknown depth every tag can reach every other tag.
/// Share the fixed point instead of enumerating permutations of callers.
#[test]
fn unknown_recursion_shares_the_fixed_point() {
    let client = fan_client("n");
    for tags in [4, 6, 17] {
        // The client and at most one walk per tag and depth per round.
        // The second round confirms that every arm still returns x.
        let walks = work(&client, &fan(tags)).0;
        assert!(walks <= 2 * (1 + tags * tags), "{tags} tags, {walks} walks");
    }
    check_client(&client, &fan(13), true);
}

/// SVC-39, FN-15, ERR-7: the helper always returns a connection
/// from x. Only the node that takes x depends on the unknown n.
#[track_caller]
fn check_fan_helper(client: &str, helpers: &str, tags: usize, bound: usize) {
    let helpers = helpers.replace(
        "if left == 0 { return x }",
        "if left == 0 { return finish(x, n) }",
    ) + "fn finish(x: i64, const n: i64) -> i64 {
    if n == 1 { return x + 1 }
    return x
}
";
    let walks = work(client, &helpers).0;
    assert!(walks <= bound, "{tags} tags, {walks} walks");
    check_client(client, &helpers, true);
}

/// SVC-39, FN-15: recursive calls with both 1024 and 512 passes
/// agree on x, whichever tags are active.
#[test]
fn recursive_fans_share_answers_across_loop_budgets() {
    let client = fan_client("n");
    for tags in [4, 6] {
        let source = fan(tags);
        let (head, arms) = source.split_once("    switch").unwrap();
        let switch = format!("    switch{}", arms.strip_suffix("}\n").unwrap());
        let helpers =
            format!("{head}    if n == 42 {{ for i in 0..<2 {{\n{switch}    }} }}\n{switch}}}\n");
        let walks = work(&client, &helpers).0;
        assert!(walks <= 4 * (1 + tags * tags), "{tags} tags, {walks} walks");
        check_client(&client, &helpers, true);
        check_fan_helper(&client, &helpers, tags, 8 * (1 + tags * tags));
        // Even if the base can choose a different source, the choice
        // itself is independent of the callbacks and their budgets.
        let conditional = helpers.replace("return x }", "return if n == 1 { x } else { 0 } }");
        let walks = work(&client, &conditional).0;
        assert!(walks <= 6 * (1 + tags * tags), "{tags} tags, {walks} walks");
    }
}

/// SVC-39, FN-15: reaching the depth limit while recording a node
/// input does not make the order of the tags part of its answer.
#[test]
fn primed_fans_share_answers_across_depths() {
    let client = "    var n = 0
    clear(n)
    let e = echo_sent()
    let warm = fan(e, n, n, 100)
    return ask(fan(e, n, n, 0)).request";
    for tags in [4, 6] {
        let helpers = fan(tags).replace(
            "if left == 0 { return x }",
            "if tag >= 100 && tag < 114 { return fan(x, left, n, tag + 1) }
    if left == 0 { return x }",
        );
        check_fan_helper(client, &helpers, tags, 4 * (17 + tags + tags * tags));
        let helpers = helpers.replace("return x }", "return x + 1 }");
        let walks = work(client, &helpers).0;
        assert!(
            walks <= 2 * (17 + tags + tags * tags),
            "{tags} tags, {walks} walks"
        );
        check_client(client, &helpers, true);
    }
}

/// A shared graph with `count` distinct children.
fn wrapper(count: usize) -> String {
    let mut helpers = String::new();
    let mut wrapper = String::from("fn wrap(x: i64) -> i64 {\n");
    for i in 0..count {
        helpers.push_str(&format!("fn child{i}(x: i64) -> i64 => x\n"));
        wrapper.push_str(&format!("    let a{i} = child{i}(x)\n"));
    }
    helpers + &wrapper + "    return a0\n}\n"
}

/// SVC-39: new calls from the client do not change what the wrapper reaches.
#[test]
fn repeated_calls_share_reachability() {
    for interleaved in [false, true] {
        let visits = |count: usize| {
            let helpers = wrapper(count);
            let mut client = String::from("    let e = echo_sent()\n");
            for i in 0..count {
                if interleaved {
                    client.push_str(&format!("    let c{i} = child{i}(e)\n"));
                }
                client.push_str(&format!("    let b{i} = wrap(e)\n"));
            }
            client += "    return ask(b0).request";
            let (walks, edges, _) = work(&client, &helpers);
            assert_eq!(walks, count + 2);
            check_client(&client, &helpers, true);
            edges
        };
        // One edge to wrap, one per child and one extra per interleaved
        // direct call. No edge needs a second visit.
        let per_child = if interleaved { 2 } else { 1 };
        for count in [8, 16] {
            assert_eq!(visits(count), 1 + count * per_child);
        }
    }
}

/// SVC-39: the tagged callers share the wrapper's children even after a
/// second pass with all edges known.
#[test]
fn tagged_callers_share_downstream_storage() {
    let retained = |count: usize| {
        let helpers = wrapper(count) + "fn via(x: i64, const tag: i64) -> i64 => wrap(x)\n";
        let mut client = String::from("    let e = echo_sent()\n");
        for name in ["a", "b"] {
            for i in 0..count {
                client.push_str(&format!("    let {name}{i} = via(e, {i})\n"));
            }
        }
        client += "    return ask(b0).request";
        let (walks, visits, entries) = work(&client, &helpers);
        assert_eq!(visits, 3 * count);
        assert_eq!(walks, 2 * count + 2);
        entries
    };
    let (small, medium, large) = (retained(8), retained(16), retained(32));
    assert!(
        medium <= 2 * small && large <= 2 * medium,
        "{small}, {medium}, {large}"
    );
}

/// SVC-39, FN-15: the warm calls form a cycle of bodies. With warm
/// false each call advances, so all paths to a suffix can share it.
#[test]
fn a_warm_chain_shares_its_acyclic_suffixes() {
    let client = "    var n = 0
    clear(n)
    return ask(f0(echo_sent(), n, true)).request";
    let walks = |last: usize| {
        let mut helpers = String::from("const fn clear(var n: i64) { n = 0 }\n");
        for i in 0..=last {
            helpers.push_str(&format!(
                "fn f{i}(x: i64, const n: i64, const warm: bool) -> i64 {{\n"
            ));
            if i == last {
                helpers.push_str("    if warm { return f0(x, n, false) }\n    return x\n}\n");
            } else {
                let next = i + 1;
                let skip = (i + 2).min(last);
                helpers.push_str(&format!(
                    "    if warm {{ return f{next}(x, n, true) }}
    if n == 0 {{ return f{next}(x, n, false) }}
    return f{skip}(x, n, false)
}}
"
                ));
            }
        }
        let (walks, _, _) = work(client, &helpers);
        check_client(client, &helpers, true);
        walks
    };
    // One client and two invocations per body.
    assert_eq!((walks(4), walks(8)), (11, 19));
}

/// SVC-39: the leaf tags can never call back to the outer tag,
/// even though the same body has already run with fewer passes.
#[test]
fn repeated_hits_share_a_tagged_wrappers_search() {
    let visits = |count: usize, limited: bool, interleaved: bool| {
        let client = "    let e = echo_sent()
    for j in 0..<2 { let unused = wrap(e, y, 0) }
    return ask(wrap(e, y, 0)).request";
        let mut helpers = String::from("fn wrap(x: i64, y: i64, const tag: i64) -> i64 {\n");
        for tag in [0, 1] {
            helpers.push_str(&format!("    if tag == {tag} {{\n"));
            for i in 0..count {
                let child = if tag == 0 { 1 } else { i + 2 };
                helpers.push_str(&format!("        let a{i} = wrap(x, y, {child})\n"));
                if tag == 0 && interleaved {
                    helpers.push_str(&format!("        let b{i} = wrap(x, y, {})\n", i + 2));
                }
            }
            helpers += "    }\n";
        }
        // Leave a conditional answer at 512 passes to force a search
        // when the outer tag is entered with the whole budget.
        if limited {
            helpers += "    if tag == 0 {
        var v = x
        for i in 0..<513 { if i == 512 { v = y } }
        return v
    }\n";
        }
        helpers += "    return x\n}\n";
        work(client, &helpers).1
    };
    for (limited, interleaved) in [(false, false), (true, false), (true, true)] {
        let small = visits(8, limited, interleaved);
        let large = visits(16, limited, interleaved);
        assert!(large <= 2 * small, "{small} then {large}");
    }
}

/// SVC-39: adding calls to previously visited children of a shared
/// graph must not rescan every parent of that graph for each child.
#[test]
fn a_hub_adds_children_without_rescanning_all_parents() {
    let visits = |count: usize, shared: bool| {
        let mut helpers = String::from("fn leaf(x: i64) -> i64 {\n");
        if shared {
            for i in 0..count {
                helpers.push_str(&format!("    let a{i} = id{i}(x)\n"));
            }
        }
        helpers += "    return x\n}\n";
        let mut hub = String::from("fn hub(x: i64, const visit: bool) -> i64 {\n    if visit {\n");
        let mut client = String::from("    let e = echo_sent()\n");
        for i in 0..count {
            if shared {
                helpers.push_str(&format!("fn id{i}(x: i64) -> i64 => x\n"));
            }
            helpers.push_str(&format!("fn via{i}(x: i64) -> i64 => hub(x, false)\n"));
            helpers.push_str(&format!("fn child{i}(x: i64) -> i64 => leaf(x)\n"));
            hub.push_str(&format!("        let c{i} = child{i}(x)\n"));
            client.push_str(&format!(
                "    let a{i} = via{i}(e)\n    let b{i} = child{i}(e)\n"
            ));
        }
        helpers += &hub;
        helpers += "    }\n    return x\n}\n";
        client += "    return ask(hub(e, true)).request";
        work(&client, &helpers).1
    };
    for shared in [false, true] {
        let (small, large) = (visits(8, shared), visits(16, shared));
        assert!(large <= 2 * small, "{small} then {large}");
    }
}

/// SVC-39: the first run leaves a finished walk of `two`. Neither call
/// has another `two` above it, but only the first calls back into `down`.
#[test]
fn a_finished_walk_keeps_the_depth_of_its_caller() {
    check_client(
        "    return choose(y, true)",
        "fn two(x: i64, y: i64) -> i64 => down(x, y, 2)
fn down(x: i64, y: i64, const left: i64) -> i64 {
    if left == 3 { return two(y, x) }
    if left > 0 { return down(y, x, left - 1) }
    return x
}
fn choose(y: i64, const first: bool) -> i64 {
    let e = echo_sent()
    if first {
        let unused = down(e, y, 16)
        return y
    }
    return ask(two(e, y)).request
}
fn second(y: i64) -> i64 => choose(y, false)
test again {
    bind spy
    bind caller
    assert eval second([1]) == [1]
}
",
        true,
    );
}

/// A `publish`, the functions its adaptors name, and `adaptor`, one that
/// serves it as `x` in a run of `entry`.
fn published(adaptor: &str, binds: &str, entry: &str) -> String {
    let adaptors = format!(
        "publish audit(event: i64)
feed seen() -> i64
fn events_of(events: dict<requestor_id, i64>) -> i64 {{ when valid(events) {{ return 1 }} }}
fn noted(y: i64) -> i64 {{
    audit(seen())
    return y
}}
fn noted_one(y: i64) -> i64 {{
    audit(y)
    return y
}}
adaptor stub serves wire {{ wire = 0 }}
{adaptor}"
    );
    text(&adaptors, binds, entry)
}

/// SVC-53's two adaptors, with the bodies that the chapter leaves out
/// written short, each in a run whose client publishes. `serves` and `seen`
/// are what follows `serves` and the last line of each.
fn journal(serves: &str, seen: &str) -> String {
    format!(
        "module m
export publish audit(event: Event)
export feed seen() -> i64
struct Event {{
    who: str
    what: str
}}
struct Batch {{
    events: list<Event>
}}
channel journal_wire(send: atomic<Batch>)
fn batch_of(events: dict<requestor_id, Event>) -> atomic<Batch> {{ when {{ }} }}
fn count_of(events: dict<requestor_id, Event>) -> i64 {{ when {{ }} }}
export adaptor journal serves {serves} {{
    journal_wire(batch_of(audit.event))
    {seen}
}}
adaptor link serves journal_wire {{ }}
fn event(who: str) -> Event {{ when {{ return Event(who: who, what: \"in\") }} }}
fn client(who: str) -> str {{
    audit(event(who))
    return who
}}
test t {{
    bind link
    bind journal
    assert eval client([\"a\"]) == [\"a\"]
}}
"
    )
}

fn book(serves: &str, seen: &str) -> String {
    format!(
        "module m
export publish recent(prices: rolling_window<f64, 3>)
export feed seen() -> i64
fn count_of(windows: dict<requestor_id, rolling_window<f64, 3>>) -> i64 {{ when {{ }} }}
export adaptor book serves {serves} {{
    {seen}
}}
fn held(price: f64) -> rolling_window<f64, 3> {{ when {{ return price }} }}
fn client(price: f64) -> f64 {{
    recent(held(price))
    return price
}}
test t {{
    bind book
    assert eval client([1.0]) == [1.0]
}}
"
    )
}

/// SVC-53 items 1, 2 and 7: "`seen` depends on `audit.event`" and "on
/// `recent.prices`", a dictionary of windows, so each is read through a
/// feedback. Each alone "adds no cycle".
#[test]
fn a_publish_is_fed_back_where_an_output_depends_on_it() {
    for (text, expected) in [
        (
            journal("audit, seen", "seen = count_of(audit.event)"),
            &["audit.event"][..],
        ),
        (journal("audit", ""), &[]),
        (
            book("recent, seen", "seen = count_of(recent.prices)"),
            &["recent.prices"],
        ),
        (book("recent", ""), &[]),
        (book("recent", "let n = count_of(recent.prices)"), &[]),
    ] {
        let (found, _) = timing(&[("m.hgl", &text)]);
        assert_eq!(found, expected, "{text}");
    }
}

/// SVC-53 items 1 to 3: the outputs judged are those of services, whichever
/// of them depends, and a path through a channel call is no dependence.
#[test]
fn a_publish_is_judged_by_the_outputs_of_services_alone() {
    for (adaptor, binds, entry, expected) in [
        // The result assigned for a served channel, called or not.
        (
            "adaptor x serves audit, wire { wire = events_of(audit.event) }",
            "x",
            "noted_one([1])",
            &[][..],
        ),
        (
            "feed heard() -> i64
adaptor caller serves heard { heard = wire(1) }
adaptor x serves audit, wire { wire = events_of(audit.event) }",
            "x, caller",
            "heard()",
            &[],
        ),
        // Through a channel call, and beside it.
        (
            "adaptor x serves audit, seen { seen = wire(events_of(audit.event)) }",
            "x, stub",
            "noted([1])",
            &[],
        ),
        (
            "adaptor x serves audit, seen { seen = wire(events_of(audit.event)) + events_of(audit.event) }",
            "x, stub",
            "noted([1])",
            &["audit.event"],
        ),
        // A `subscribe` and a `request` are outputs as a `feed` is.
        (
            "adaptor x serves audit, s1 { s1 = known(events_of(audit.event)) }",
            "x",
            "noted_one([1])",
            &["audit.event"],
        ),
        (
            "adaptor x serves audit, ask { ask = acks(events_of(audit.event)) }",
            "x",
            "noted_one([1])",
            &["audit.event"],
        ),
        // The input that the output does not read stays direct.
        (
            "publish other(event: i64)
adaptor x serves audit, other, seen { seen = events_of(other.event) }",
            "x",
            "noted([1])",
            &["other.event"],
        ),
        // Through a service that the adaptor calls (SVC-23 item 1).
        (
            "adaptor keyed serves s1 { s1 = known(count_of(s1.keys)) }
adaptor x serves audit, seen { seen = s1(events_of(audit.event)) }",
            "x, keyed",
            "noted([1])",
            &["audit.event", "s1.keys"],
        ),
    ] {
        let (found, _) = timing(&[("m.hgl", &published(adaptor, binds, entry))]);
        assert_eq!(found, expected, "{adaptor}");
    }
}

/// SVC-50 items 2 and 3, SVC-3: a `publish` with its generic arguments at
/// one path or at none is an instance, each call of it a client of its own,
/// and one adaptor graph serves them all.
#[test]
fn each_call_of_a_publish_is_a_client_of_its_instance() {
    let text = "module m
publish log<T>(event: T)
fn size<T>(events: dict<requestor_id, T>) -> i64 { when { } }
adaptor keep<T> serves log<T> { let n = size(log.event) }
fn client(x: i64) -> i64 {
    log(x)
    log(x)
    log(x > 0)
    log{path: \"far\"}(x)
    return x
}
test t {
    bind keep
    bind keep<i64> at \"far\"
    assert eval client([1]) == [1]
}
";
    let program = super::program(&[("m.hgl", text)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let services = &lowered.services;
    let (_, _, plan) = services.plans().next().expect("a plan");
    let served: Vec<(String, usize)> = plan
        .serving
        .iter()
        .map(|(&instance, serving)| {
            assert!(serving.called);
            (services.name(&program, instance), serving.graph)
        })
        .collect();
    let graphs: std::collections::BTreeSet<usize> =
        served.iter().map(|&(_, graph)| graph).collect();
    assert_eq!((served.len(), graphs.len(), plan.graphs.len()), (3, 3, 3));
    for graph in &plan.graphs {
        assert_eq!(graph.serves[0].arrives, Some(Delivery::Direct));
        assert_eq!(graph.serves[0].response, None);
    }
    let clients: Vec<String> = services
        .bodies()
        .flat_map(|(_, sites)| &sites.clients)
        .map(|client| services.name(&program, client.instance))
        .collect();
    let of = |name: &str| clients.iter().filter(|one| *one == name).count();
    assert_eq!(clients.len(), 4, "{clients:?}");
    assert_eq!(of("m::log<i64>"), 2, "{clients:?}");
    assert_eq!(of("m::log<bool>"), 1, "{clients:?}");
    assert_eq!(of("m::log<i64> at \"far\""), 1, "{clients:?}");
}

/// SVC-53 item 5: the chapter's `journal` closes no cycle with a client that
/// publishes what it reads of `seen`, as the feedback is in place. One that
/// does so in a temporal child is admitted too.
#[test]
fn a_client_may_publish_what_it_reads_where_a_feedback_stands() {
    let journal = "adaptor x serves audit, seen { seen = events_of(audit.event) }
fn on(n: i64) -> bool { when valid(n) { return n > 0 } }
fn gated(y: i64) -> i64 {
    if on(y) { audit(seen()) }
    return y
}";
    for entry in ["noted([1])", "gated([1])"] {
        let (found, _) = timing(&[("m.hgl", &published(journal, "x", entry))]);
        assert_eq!(found, ["audit.event"], "{entry}");
    }
}

/// SVC-39 item 4, SVC-22: an adaptor stands after the one whose `publish` it
/// calls, as after one whose `feed` it calls. So one that does both has an
/// order, whether or not the dictionary is fed back. That a direct
/// dictionary is read after its clients is [`Served::arrives`]'s to say.
///
/// [`Served::arrives`]: crate::services::Served::arrives
#[test]
fn an_adaptor_stands_after_the_one_it_publishes_to() {
    for (read, seen, fed_back) in [
        ("seen()", "events_of(audit.event)", &["audit.event"][..]),
        ("seen()", "one()", &[]),
        // Nothing but the `publish` between the two.
        ("one()", "one()", &[]),
    ] {
        let adaptors = format!(
            "feed relayed() -> i64
adaptor x serves relayed {{
    audit({read})
    relayed = {read}
}}
adaptor y serves audit, seen {{ seen = {seen} }}"
        );
        for binds in ["x, y", "y, x"] {
            let text = published(&adaptors, binds, "relayed()");
            let (found, order) = timing(&[("m.hgl", &text)]);
            assert_eq!(found, fed_back);
            assert_eq!(order, ["y", "x"], "bound {binds}");
        }
    }
}

/// SVC-39 item 4: "A cycle with a call of a `feed`, of a `subscribe` or of a
/// `publish` on it leaves the adaptors no ranks, and admission fails",
/// whatever feedbacks stand.
#[test]
fn a_cycle_of_calls_through_a_publish_fails() {
    for (adaptors, binds) in [
        ("adaptor x serves audit { audit(1) }", "x"),
        (
            "adaptor x serves audit, seen {
    seen = events_of(audit.event)
    audit(1)
}",
            "x",
        ),
        (
            "publish other(event: i64)
adaptor x serves audit { other(1) }
adaptor y serves other { audit(1) }",
            "x, y",
        ),
        (
            "adaptor x serves audit { let r = ask(1).request }
adaptor y serves ask {
    ask = answer(ask.requests, held())
    audit(1)
}
adaptor z serves held { held = ok(1) }",
            "x, y, z",
        ),
    ] {
        let text = published(adaptors, binds, "one()");
        let found = failures(&[("m.hgl", &text)]);
        assert_eq!(found.len(), 1, "{adaptors}: {found:?}");
        assert!(
            found[0].starts_with("admission.call_cycle SVC-39"),
            "{found:?}"
        );
    }
}

/// SVC-53 item 5, SVC-39 item 2: "What a client publishes, to the
/// dictionary it joins, is a step of a cycle", where no feedback stands.
/// SVC-11 item 7: a `publish` that is called is bound.
#[test]
fn a_run_with_a_publish_fails_as_any_service_does() {
    let through_wire = "feed echo_sent() -> i64
fn echoing(y: i64) -> i64 {
    audit(echo_sent())
    return y
}
adaptor spy serves wire, echo_sent {
    wire = 0
    echo_sent = wire.send + 1
}
adaptor x serves audit { wire(events_of(audit.event)) }";
    let text = published(through_wire, "x, spy", "echoing([1])");
    assert_eq!(
        failures(&[("m.hgl", &text)]),
        [format!(
            "{CYCLE} `audit(echo_sent())`: {FORM}: what `echo_sent` gives, what is published to \
             `audit`, what is sent on `wire`, and back to what `echo_sent` gives"
        )]
    );
    // SVC-51 item 5: given as a function, it is a client all the same.
    let given = through_wire
        .replace("    audit(echo_sent())", "    each(audit, echo_sent())")
        .replace(
            "fn echoing",
            "fn each(f: fn(i64), n: i64) { f(n) }\nfn echoing",
        );
    let found = failures(&[("m.hgl", &published(&given, "x, spy", "echoing([1])"))]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with(CYCLE), "{found:?}");
    // SVC-39 item 6: a child that publishes to a direct dictionary and reads
    // what is made of it in that cycle is one node.
    let child = through_wire.replace(
        "    audit(echo_sent())\n    return y",
        "    if y > 0 {\n        audit(y)\n        return echo_sent()\n    }\n    return y",
    );
    let found = failures(&[("m.hgl", &published(&child, "x, spy", "echoing([1])"))]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with(CYCLE) && found[0].contains("All that an `if` reads"),
        "{found:?}"
    );
    let unbound = published("adaptor x serves seen { seen = one() }", "x", "noted([1])");
    let found = failures(&[("m.hgl", &unbound)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("admission.not_bound SVC-11 `audit(seen())`"),
        "{found:?}"
    );
    // SVC-11 item 8: two bound adaptors that serve one.
    let twice = "adaptor x serves audit { }\nadaptor y serves audit { }";
    let found = failures(&[("m.hgl", &published(twice, "x, y", "noted_one([1])"))]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("admission.bound_twice SVC-11"),
        "{found:?}"
    );
}

/// SVC-39 item 5: "A cycle through a `request` that no feedback breaks is
/// a cycle as any other is", here through two outputs that depend on no
/// request.
#[test]
fn a_cycle_through_the_responses_of_two_requests_fails() {
    assert_eq!(
        failed(
            "request other{timeout: duration = 1s}(n: i64) -> response<i64, i64>
adaptor first serves ask { ask = acks(read(other(1).outcome)) }
adaptor second serves other { other = acks(read(ask(1).outcome)) }",
            "first, second"
        ),
        [format!(
            "{CYCLE} `ask = acks(read(other(1).outcome))`: {FORM}: what `other` gives, what `ask` \
             gives, and back to what `other` gives"
        )]
    );
}

/// SVC-39 item 3, FN-3: every branch is laid out in wiring, so a cycle that
/// needs two branches of one `if`, or its condition, is one.
#[test]
fn a_cycle_through_the_branches_of_an_if_fails() {
    for body in [
        "    if on(echo_sent()) { return ask(y).request }
    return 0",
        "    var x = y
    if on(y) { x = echo_sent() }
    return ask(x).request",
    ] {
        let failed = failures(&[("m.hgl", &spied(body))]);
        assert_eq!(failed.len(), 1, "{failed:#?}");
        assert!(failed[0].starts_with(CYCLE), "{failed:#?}");
    }
}

/// SVC-39 item 1, SVC-49 item 7: a feedback, an arrival and a `status` are
/// no steps.
#[test]
fn what_arrives_later_closes_no_cycle() {
    for adaptors in [
        // The fed-back `keys` of `s1`.
        "adaptor x serves s1 { s1 = known(count_of(s1.keys)) }
adaptor stub serves wire { wire = 0 }",
        // The arrival at `wire`'s call.
        "adaptor x serves a { a = wire(b()) }
adaptor stub serves wire, b {
    wire = wire.send
    b = 1
}",
        // The status that `stub` sets.
        "adaptor x serves a { a = wire(told(wire.status)) }
adaptor stub serves wire {
    wire = 0
    wire.status = linked(wire.send)
}
fn told(s: channel_status) -> i64 { when valid(s) { return 1 } }
fn linked(sent: i64) -> result<channel_status, error> { when valid(sent) { } }",
    ] {
        let text = text(adaptors, "x, stub", "one()");
        let found = reports(&[("m.hgl", &text)]);
        assert!(found.is_empty(), "{adaptors}: {found:#?}");
    }
}

/// SVC-12, SVC-39: two instances at two paths are two, and a cycle is
/// named by its path.
#[test]
fn a_cycle_is_of_instances() {
    let adaptors = "adaptor caller serves s1 { s1 = known(wire(count_of(s1.keys))) }
adaptor stub{from: i64 = 0} serves wire { wire = s1{path: \"b\"}(wire.send) }";
    let run = |binds: &str| failures(&[("m.hgl", &text(adaptors, binds, "one()"))]);
    let quiet = "adaptor quiet serves wire { wire = 0 }\n";
    let two = text(
        &format!("{quiet}{adaptors}"),
        "caller, stub, caller at \"b\", quiet at \"b\"",
        "one()",
    );
    assert!(failures(&[("m.hgl", &two)]).is_empty());
    assert_eq!(
        run("caller at \"b\", stub at \"b\""),
        [format!(
            "{CYCLE} `wire(count_of(s1.keys))`: {FORM}: the keys of `s1` at \"b\", what is sent on \
             `wire` at \"b\", and back to the keys of `s1` at \"b\""
        )]
    );
}

/// CTRL-1, SVC-39: a read in just one ordinary arm stays possible
/// when the temporal child is judged whole, including at a return.
#[test]
fn an_ordinary_choice_inside_a_child_can_leave_out_a_cycle() {
    for body in [
        "    let x = if on(y) { if take { e } else { y } } else { y }
    return x",
        "    if on(y) {
        if take { return e }
        return y
    }
    return y",
    ] {
        let client = spied("    return ask(pick(y, echo_sent(), choose())).request");
        let source = format!(
            "{client}const fn choose() -> bool {{
    var i = 0
    while i < 1_000_000 {{ i += 1 }}
    return i < 2
}}
fn pick(y: i64, e: i64, const take: bool) -> i64 {{
{body}
}}
"
        );
        assert!(planned(&source).check_wiring, "{body}");
    }
}

/// A cycle that hangs on a value only the building of the graph has is
/// admitted with the decision left to construction (hgl-compiler#2592).
#[test]
fn a_cycle_that_only_wiring_decides_is_checked_at_construction() {
    let text = spied(
        "    var x = y
    for i in 0..<size() { x = echo_sent() }
    return ask(x).request",
    );
    let text = format!(
        "{text}const fn size() -> i64 {{
    var n = 0
    while n < 1_000_000 {{ n += 1 }}
    return n
}}
"
    );
    assert!(planned(&text).check_wiring);
    assert!(failures(&[("m.hgl", &text)]).is_empty(), "admitted");
}

/// SVC-23, SVC-24, SVC-39: all the steps of the cycle are certain,
/// but the selected request output can put a feedback on one of them.
#[test]
fn an_undecided_feedback_can_break_a_certain_cycle() {
    let source = spied("    return ask(echo_sent()).request").replace(
        "ask = acks(wire(total_of(ask.requests)))",
        "let n = wire(total_of(ask.requests))
    ask = if unknown() == 0 { acks(total_of(ask.requests)) } else { acks(n) }",
    ) + PLACES;
    let plan = planned(&source);
    assert!(plan.check_wiring);
    let request = &plan.graphs[1].serves[0];
    assert_eq!(request.arrives, Some(Delivery::Wiring));
    assert_eq!(request.response, Some(Delivery::Wiring));
}

/// Where the admission of the one run that `source` has names a place beside
/// the first of a cycle: what is written there, and what is said of it.
fn places(source: &str) -> Vec<(String, String)> {
    let (sources, program) = super::analysed(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    crate::admit(&program, LIMITS, &mut diagnostics);
    let related = diagnostics.as_slice().iter().flat_map(|one| &one.related);
    related
        .map(|one| {
            let written = sources.file(one.location.file).slice(one.location.span);
            (written.to_string(), one.message.clone())
        })
        .collect()
}

/// SVC-39 item 6: a temporal child is one node, so one that sends and reads
/// what its sending leads to closes a cycle, and the report names it. Two
/// children, one after the other, are two nodes.
#[test]
fn a_cycle_through_a_child_as_one_node_fails() {
    for body in [
        "    if on(y) { return ask(y).request + echo_sent() }
    return 0",
        "    return if on(y) { ask(y).request + echo_sent() } else { 0 }",
    ] {
        let one_child = spied(body);
        let files = [("m.hgl", &*one_child)];
        let expected = [format!(
            "{CYCLE} `ask(y)`: {FORM}: what `echo_sent` gives, the requests of `ask`, what is \
             sent on `wire`, and back to what `echo_sent` gives. All that an `if` reads comes \
             before all that it sends, as it is one node of the graph. Sending in one `if` and \
             reading in another is accepted, where no such node holds both and no other cycle \
             is left"
        )];
        assert_eq!(failures(&files), expected);
        assert_eq!(reports(&files), expected);
        let places = places(&one_child);
        assert!(
            places.iter().any(|(written, said)| {
                written.starts_with("if on(y)") && said == "an `if` is one node of the graph"
            }),
            "{places:#?}"
        );
    }
    for body in [
        "    var sent = one()
    var read = one()
    if on(y) { sent = ask(y).request }
    if on(y) { read = echo_sent() }
    return sent + read",
        "    let sent = if on(y) { ask(y).request } else { 0 }
    let seen = if on(y) { echo_sent() } else { 0 }
    return sent + seen",
    ] {
        check_client(body, "", false);
    }
    // The other constructs that make a child are named as they are written.
    for (body, name) in [
        (
            "    var got = y
    switch y {
        case 1: got = ask(y).request + echo_sent()
        default: got = y
    }
    return got",
            "a `switch`",
        ),
        ("    return capture(both, y).value", "a `capture`"),
    ] {
        let source = spied(body) + "fn both(y: i64) -> i64 => ask(y).request + echo_sent()\n";
        let found = failures(&[("m.hgl", &source)]);
        assert!(
            matches!(&found[..], [one] if one.starts_with(CYCLE)
                && one.contains(&format!("All that {name} reads"))),
            "{body}: {found:#?}"
        );
    }
}

/// SVC-39 item 6: two children inside one are in one node, so parting them
/// there leaves the cycle.
#[test]
fn two_children_in_one_are_one_node() {
    let body = "    if on(y) {
        let sent = if on(y) { ask(y).request } else { 0 }
        let seen = if on(y) { echo_sent() } else { 0 }
        return sent + seen
    }
    return 0";
    let found = failures(&[("m.hgl", &spied(body))]);
    assert!(
        matches!(&found[..], [one] if one.starts_with(CYCLE)
            && one.contains("where no such node holds both")),
        "{found:#?}"
    );
}

/// SVC-39: a cycle that a child makes is reported beside one apart from it
/// that no child makes. Where the two share their services, the one that no
/// child makes is told.
#[test]
fn cycles_with_and_without_a_child_are_each_told() {
    let child = "    if on(y) { return ask(y).request + echo_sent() }
    return 0";
    let apart = spied(child).replace("    bind spy\n", "    bind spy\n    bind p\n    bind q\n")
        + "channel line(send: i64) -> i64
adaptor p serves s1 { s1 = known(line(count_of(s1.keys))) }
adaptor q serves line { line = s1(line.send) }
";
    let found = failures(&[("m.hgl", &apart)]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().all(|one| one.starts_with(CYCLE)), "{found:#?}");
    let of = |text: &str| found.iter().filter(|one| one.contains(text)).count();
    assert_eq!(
        (of("All that an `if` reads"), of("the keys of `s1`")),
        (1, 1),
        "{found:#?}"
    );
    let shared = spied(
        "    let plain = ask(echo_sent()).request
    if on(y) { return ask(y).request + echo_sent() }
    return plain",
    );
    let found = failures(&[("m.hgl", &shared)]);
    assert!(
        matches!(&found[..], [one] if one.starts_with(CYCLE) && !one.contains("All that")),
        "{found:#?}"
    );
}

/// SVC-39 item 6, CTRL-5: what follows a branch that returns is one child,
/// though no `if` is written around it. The report names the `return`.
#[test]
fn a_cycle_through_what_follows_a_return_fails() {
    let source = spied(
        "    if on(y) { return 0 }
    return ask(y).request + echo_sent()",
    );
    let found = failures(&[("m.hgl", &source)]);
    assert!(
        matches!(&found[..], [one] if one.starts_with(CYCLE)
            && one.contains("All that what follows a `return` in a branch reads")
            && one.contains("with no such `return` before them, is accepted")),
        "{found:#?}"
    );
    let places = places(&source);
    assert!(
        places.iter().any(|(written, said)| {
            written.starts_with("return") && said.starts_with("what follows a `return`")
        }),
        "{places:#?}"
    );
    // The graph with the `return` sends alone, and its caller reads.
    check_client(
        "    return later(y) + echo_sent()",
        "fn later(y: i64) -> i64 {
    if on(y) { return 0 }
    return ask(y).request
}
",
        false,
    );
}

/// SVC-40 item 6, SVC-39 item 6: what a channel call in a child sends, the
/// child sends, wherever the argument is made. So reading there what the send
/// leads to closes a cycle, and reading it outside the `if` does not.
#[test]
fn a_child_sends_an_argument_made_outside_it() {
    let run = |assigned: &str| {
        let adaptors = format!(
            "adaptor x serves a {{
    let y = one()
    {assigned}
}}
adaptor stub serves wire, b {{
    wire = 0
    b = wire.send
}}"
        );
        reports(&[("m.hgl", &text(&adaptors, "x, stub", "one()"))])
    };
    for sent in ["y", "y + 1"] {
        let within = run(&format!(
            "a = if y > 0 {{ wire({sent}) + b() }} else {{ 0 }}"
        ));
        assert!(
            matches!(&within[..], [one] if one.starts_with(CYCLE) && one.contains("an `if`")),
            "{within:#?}"
        );
        let apart = run(&format!(
            "let got = if y > 0 {{ wire({sent}) }} else {{ 0 }}
    a = got + b()"
        ));
        assert!(apart.is_empty(), "{apart:#?}");
    }
}

/// What the bodies below assign into and call.
const PLACES: &str = "struct Pair {
    a: i64
    b: i64
}
struct Nest {
    pair: Pair
    c: i64
}
const fn clear(var n: i64) { n = 0 }
const fn raise(var n: i64) { n = 1 }
const fn first_of(n: i64, var changed: i64) { changed = n }
const fn set_flag_valued(var v: bool) -> bool {
    v = true
    return v
}
const fn unknown() -> i64 {
    var n = 0
    while n < 1_000_000 { n += 1 }
    return n - 1_000_000
}
";

/// `spied` runs of clients that close no cycle, and of clients that do.
#[track_caller]
fn judged(open: &[&str], closed: &[&str]) {
    for client in open {
        check_client(client, PLACES, false);
    }
    for client in closed {
        check_client(client, PLACES, true);
    }
}

/// EXPR-15, SVC-39: an assignment into a place of a connection takes the
/// child away that was there, and leaves the others (hgl-compiler#2611).
#[test]
fn a_place_of_a_connection_is_replaced() {
    judged(
        &[
            "    var p = Pair(a: echo_sent(), b: y)
    p.a = y
    return ask(p.a).request",
            // The other child keeps what reaches it, and only that.
            "    var p = Pair(a: y, b: y)
    p.b = echo_sent()
    return ask(p.a).request",
            // At depth.
            "    var n = Nest(pair: Pair(a: echo_sent(), b: y), c: y)
    n.pair.a = y
    return ask(n.pair.a + n.pair.b + n.c).request",
            // A position of a tuple.
            "    var t = (echo_sent(), y)
    t[0] = y
    return ask(t[0]).request",
            // GEN-21c.7: a place in a connection of a `T?`.
            "    var p: Pair? = Pair(a: echo_sent(), b: y)
    p.a = y
    return ask(p.a).request",
            // GEN-21e: the parents are read after the value.
            "    var p = Pair(a: echo_sent(), b: echo_sent())
    p.a = {
        p = Pair(a: y, b: y)
        y
    }
    return ask(p.b).request",
        ],
        &[
            "    var p = Pair(a: y, b: y)
    p.a = echo_sent()
    return ask(p.a).request",
            "    var p = Pair(a: y, b: echo_sent())
    p.a = y
    return ask(p.b).request",
            "    var n = Nest(pair: Pair(a: y, b: y), c: y)
    n.pair.a = echo_sent()
    return ask(n.pair.a).request",
            "    var t = (y, y)
    t[1] = echo_sent()
    return ask(t[1]).request",
            "    var p: Pair? = Pair(a: y, b: y)
    p.a = echo_sent()
    return ask(p.a).request",
            // A compound assignment reads the place.
            "    var p = Pair(a: echo_sent(), b: y)
    p.a += y
    return ask(p.a).request",
            // GEN-21e.3: and writes back to the parents it read.
            "    var p = Pair(a: y, b: echo_sent())
    p.a += {
        p = Pair(a: y, b: y)
        y
    }
    return ask(p.b).request",
            // CTRL-2: the other branch leaves what was there.
            "    var p = Pair(a: echo_sent(), b: y)
    if on(y) { p.a = y }
    return ask(p.a).request",
        ],
    );
}

/// EXPR-7, GEN-21, SVC-39: an element of a fixed list is a child where
/// composition settles its position. A list that grows, a dictionary and
/// an index that is a connection are a node's.
#[test]
fn an_element_of_a_connection_is_replaced() {
    judged(
        &[
            "    var xs: list<i64, 2> = [y, echo_sent()]
    xs[-1] = y
    return ask(xs[1]).request",
            "    var n = 0
    var xs: list<i64, 2> = [echo_sent(), y]
    xs[n] = y
    return ask(xs[0]).request",
        ],
        &[
            "    var xs: list<i64, 2> = [y, y]
    xs[1] = echo_sent()
    return ask(xs[1]).request",
            // The index of a place is read.
            "    var xs: list<i64, 2> = [y, y]
    xs[echo_sent()] = y
    return ask(xs[1]).request",
            "    var xs: list<i64, 2> = [echo_sent(), y]
    xs[y] = y
    return ask(xs[0]).request",
            "    var d: dict<i64, i64> = known(y)
    d[1] = echo_sent()
    return ask(d[1]).request",
            "    var d: dict<i64, i64> = known(echo_sent())
    d[1] = y
    return ask(d[1]).request",
            // The other field of each element stays certain.
            "    let at = unknown()
    var xs: list<Pair, 2> = [Pair(a: y, b: echo_sent()), Pair(a: y, b: y)]
    xs[at].a = y
    return ask(xs[0].b).request",
        ],
    );
    // An element at a position that only the building of the graph has.
    for (first, then) in [("echo_sent()", "y"), ("y", "echo_sent()")] {
        let text = spied(&format!(
            "    let at = unknown()
    var xs: list<i64, 2> = [{first}, y]
    xs[at] = {then}
    return ask(xs[0]).request"
        )) + PLACES;
        assert!(planned(&text).check_wiring, "{then}");
    }
}

/// EXPR-15, SVC-21, SVC-23: and so in the body of an adaptor.
#[test]
fn a_place_of_a_connection_decides_the_feedback() {
    for (first, then, expected) in [
        ("count_of(s1.keys)", "one()", vec![]),
        ("one()", "count_of(s1.keys)", vec!["s1.keys"]),
    ] {
        let adaptor = format!(
            "{PLACES}adaptor x serves s1 {{
    var p = Pair(a: {first}, b: one())
    p.a = {then}
    s1 = known(p.a)
}}"
        );
        fed_back(&adaptor, &expected);
    }
}

/// EXPR-6, FN-15, SVC-39: a skipped call leaves the value of its
/// `var` argument known when deciding a cycle (hgl-compiler#3463).
#[test]
fn a_short_circuited_call_leaves_its_argument_known() {
    for left in ["false &&", "true ||", "flag &&"] {
        let client = |then: &str, otherwise: &str| {
            format!(
                "    var flag = false
    let skipped = {left} set_flag_valued(flag)
    var x = y
    if flag {{ x = {then} }} else {{ x = {otherwise} }}
    return ask(x).request"
            )
        };
        judged(
            &[&client("echo_sent()", "y")],
            &[&client("y", "echo_sent()")],
        );
    }
}

/// FN-15, CTRL-1, SVC-39: a call assigns the place given to a `var`
/// parameter, so a value known before it is not known after it. Nothing
/// is refused for certain that hangs on one, nor admitted without a word
/// (hgl-compiler#2611).
#[test]
fn a_value_that_a_call_changes_is_not_known_after_it() {
    for (value, call, choice) in [
        ("1", "clear(n)", "n > 0"),
        ("0", "raise(n)", "n > 0"),
        ("1", "first_of(0, n)", "n > 0"),
        ("Pair(a: 1, b: 1)", "clear(n.a)", "n.a > 0"),
        // EXPR-6: the call runs, or may run if the left operand is unknown.
        ("false", "let b = true && set_flag_valued(n)", "n"),
        ("false", "let b = false || set_flag_valued(n)", "n"),
        ("false", "let b = set_flag_valued(n) || false", "n"),
        (
            "false",
            "var k = 1
    clear(k)
    let b = k == 0 && set_flag_valued(n)",
            "n",
        ),
    ] {
        let text = spied(&format!(
            "    var n = {value}
    {call}
    var x = y
    if {choice} {{ x = echo_sent() }}
    return ask(x).request"
        )) + PLACES;
        assert!(planned(&text).check_wiring, "{call}");
        assert!(failures(&[("m.hgl", &text)]).is_empty(), "{call}");
    }
    // What is given to another parameter stays known.
    judged(
        &["    var n = 0
    var m = 1
    first_of(n, m)
    var x = y
    if n > 0 { x = echo_sent() }
    return ask(x).request"],
        &["    var n = 1
    var m = 0
    first_of(n, m)
    var x = y
    if n > 0 { x = echo_sent() }
    return ask(x).request"],
    );
}

/// SVC-23, SVC-39: an unmade bound HGL adaptor that calls no service still
/// keeps its declared input-to-output flow summary for feedbacks and
/// connection-cycle checks (hgl-compiler#3054).
#[test]
fn an_unmade_bound_adaptor_keeps_its_input_to_output_flow() {
    let spied_unmade = |bind_spy: &str, body: &str| {
        let adaptors = format!(
            "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
channel wire_k<const K: i64>(send: i64) -> i64
feed echo_sent<const K: i64>() -> i64
adaptor spy<const K: i64> serves wire_k<K>, echo_sent<K> {{
    wire_k = 0
    echo_sent = wire_k.send + K
}}
adaptor caller serves ask {{ ask = acks(wire_k<N + 1>(total_of(ask.requests))) }}
fn client(y: i64) -> i64 {{
{body}
}}"
        );
        text(&adaptors, &format!("{bind_spy}, caller"), "client([1])")
    };

    for bind_spy in ["spy", "spy<N + 1>"] {
        let cyclic = spied_unmade(bind_spy, "    return ask(echo_sent<N + 1>()).request");
        let failed = failures(&[("m.hgl", &cyclic)]);
        assert_eq!(failed.len(), 1, "{bind_spy}: {failed:#?}");
        assert!(
            failed[0].starts_with(&format!("{CYCLE} `ask(echo_sent<N + 1>())`")),
            "{bind_spy}: {failed:#?}"
        );

        let acyclic = spied_unmade(bind_spy, "    return ask(y).request + echo_sent<N + 1>()");
        assert!(
            failures(&[("m.hgl", &acyclic)]).is_empty(),
            "{bind_spy} non-cyclic"
        );
    }

    // SVC-23: feedback on an unmade HGL adaptor is still detected from its
    // declared body.
    let feedback_source = text(
        "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
subscribe keyed<const K: i64>(key: i64) -> i64
adaptor store<const K: i64> serves keyed<K> { keyed = known(count_of(keyed.keys) + K) }
fn read_keyed(x: i64) -> i64 => keyed<N + 1>(x)",
        "store",
        "read_keyed([1])",
    );
    let (found, _) = timing(&[("m.hgl", &feedback_source)]);
    assert_eq!(found, ["keyed.keys"]);

    // SVC-23, UNIT-8: the implicit null selects the feedback branch.
    let nullable_feedback = feedback_source
        .replace("i64> serves keyed<K>", "i64>{deep: bool?} serves keyed<K>")
        .replace(
            "keyed = known(count_of(keyed.keys) + K)",
            "keyed = if deep == null { known(count_of(keyed.keys) + K) } else { known(K) }",
        );
    let (found, _) = timing(&[("m.hgl", &nullable_feedback)]);
    assert_eq!(found, ["keyed.keys"]);

    // CTRL-1, SVC-11 item 4: bind options still decide flow for an unmade
    // bound adaptor whose declared body is walked.
    let gated = |bind_spy: &str| {
        text(
            "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
channel wire_k<const K: i64>(send: i64) -> i64
feed echo_sent<const K: i64>() -> i64
adaptor spy<const K: i64>{deep: bool = false} serves wire_k<K>, echo_sent<K> {
    wire_k = 0
    echo_sent = if deep { wire_k.send + K } else { K }
}
adaptor caller serves ask { ask = acks(wire_k<N + 1>(total_of(ask.requests))) }
fn client(y: i64) -> i64 => ask(echo_sent<N + 1>()).request",
            &format!("{bind_spy}, caller"),
            "client([1])",
        )
    };
    assert!(failures(&[("m.hgl", &gated("spy"))]).is_empty());
    assert!(failures(&[("m.hgl", &gated("spy{deep: false}"))]).is_empty());
    let cyclic = failures(&[("m.hgl", &gated("spy{deep: true}"))]);
    assert_eq!(cyclic.len(), 1, "{cyclic:#?}");
    assert!(
        cyclic[0].starts_with(&format!("{CYCLE} `ask(echo_sent<N + 1>())`")),
        "{cyclic:#?}"
    );

    // UNIT-8, SVC-39: an omitted nullable option selects the null branch.
    // A supplied value takes the other branch.
    let nullable = |bind_spy: &str| {
        gated(bind_spy)
            .replace("deep: bool = false", "deep: bool?")
            .replace("if deep {", "if deep == null {")
    };
    let cyclic = failures(&[("m.hgl", &nullable("spy"))]);
    assert_eq!(cyclic.len(), 1, "{cyclic:#?}");
    assert!(
        cyclic[0].starts_with(&format!("{CYCLE} `ask(echo_sent<N + 1>())`")),
        "{cyclic:#?}"
    );
    let acyclic = reports(&[("m.hgl", &nullable("spy{deep: true}"))]);
    assert!(acyclic.is_empty(), "{acyclic:#?}");

    // SVC-23, SVC-39: known generic value arguments beside an unknown one stay
    // known in the walk and cache for an unmade bound adaptor (PR #3073).
    let generic_gated = |bind_spy: &str, k: i64| {
        format!(
            "{SHARED}native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
channel wire_km<const K: i64, const M: i64>(send: i64) -> i64
feed echo_km<const K: i64, const M: i64>() -> i64
adaptor spy_km<const K: i64, const M: i64> serves wire_km<K, M>, echo_km<K, M> {{
    wire_km = 0
    echo_km = if K > 0 {{ wire_km.send + M }} else {{ M }}
}}
adaptor caller serves ask {{ ask = acks(wire_km<{k}, N + 1>(total_of(ask.requests))) }}
fn client(y: i64) -> i64 => ask(echo_km<{k}, N + 1>()).request
test t {{
    bind {bind_spy}
    bind caller
    assert eval client([1]) == [1]
}}
"
        )
    };
    for (bind_spy, k, cyclic_expected) in [
        ("spy_km", 1, true),
        ("spy_km<1, N + 1>", 1, true),
        ("spy_km", 0, false),
        ("spy_km<0, N + 1>", 0, false),
    ] {
        let source = generic_gated(bind_spy, k);
        let failed = failures(&[("m.hgl", &source)]);
        if cyclic_expected {
            assert_eq!(failed.len(), 1, "{bind_spy} K={k}: {failed:#?}");
            assert!(
                failed[0].starts_with(&format!("{CYCLE} `ask(echo_km<{k}, N + 1>())`")),
                "{bind_spy} K={k}: {failed:#?}"
            );
        } else {
            assert!(failed.is_empty(), "{bind_spy} K={k}: {failed:#?}");
        }
    }

    // Both K=0 and K=1 of one unmade adaptor in the same run must not collide
    // in the flow cache.
    let both_in_one_run = text(
        "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
channel wire_km<const K: i64, const M: i64>(send: i64) -> i64
feed echo_km<const K: i64, const M: i64>() -> i64
adaptor spy_km<const K: i64, const M: i64> serves wire_km<K, M>, echo_km<K, M> {
    wire_km = 0
    echo_km = if K > 0 { wire_km.send + M } else { M }
}
adaptor caller serves ask { ask = acks(wire_km<1, N + 1>(total_of(ask.requests))) }
fn client(y: i64) -> i64 {
    let first = echo_km<0, N + 1>()
    return ask(echo_km<1, N + 1>()).request + first
}",
        "spy_km, caller",
        "client([1])",
    );
    let failed = failures(&[("m.hgl", &both_in_one_run)]);
    assert_eq!(failed.len(), 1, "{failed:#?}");
    assert!(
        failed[0].starts_with(&format!("{CYCLE} `ask(echo_km<1, N + 1>())`")),
        "{failed:#?}"
    );

    // SVC-23: known K beside unknown M decides feedback accurately.
    let feedback_km = |k: i64| {
        text(
            &format!(
                "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
subscribe keyed_km<const K: i64, const M: i64>(key: i64) -> i64
adaptor store_km<const K: i64, const M: i64> serves keyed_km<K, M> {{
    keyed_km = if K > 0 {{ known(count_of(keyed_km.keys) + M) }} else {{ known(M) }}
}}
fn read_keyed(x: i64) -> i64 => keyed_km<{k}, N + 1>(x)"
            ),
            "store_km",
            "read_keyed([1])",
        )
    };
    assert_eq!(timing(&[("m.hgl", &feedback_km(1))]).0, ["keyed_km.keys"]);
    assert!(timing(&[("m.hgl", &feedback_km(0))]).0.is_empty());
}

/// SVC-39: an unmade pass-through graph that calls no service keeps its
/// certain connection flow and fails admission for a certain cycle (hgl-compiler#3054).
#[test]
fn an_unmade_pass_through_graph_keeps_certain_connection_cycles() {
    let helpers = "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
fn relay<const K: i64>(x: i64) -> i64 => x
fn outer<const K: i64>(x: i64) -> i64 => relay<K>(x)
fn first<const K: i64>(a: i64, b: i64) -> i64 => a
fn maybe<const K: i64>(x: i64, y: i64) -> i64 => if K > 0 { x } else { y }
";

    for call in ["relay<N + 1>(echo_sent())", "outer<N + 1>(echo_sent())"] {
        let source = format!(
            "{}{helpers}",
            spied(&format!("    return ask({call}).request"))
        );
        let failed = failures(&[("m.hgl", &source)]);
        assert_eq!(failed.len(), 1, "{call}: {failed:#?}");
        assert!(
            failed[0].starts_with(&format!("{CYCLE} `ask({call})`")),
            "{call}: {failed:#?}"
        );
    }

    // Non-cyclic uses of the same unmade pass-through graphs pass both
    // admission (`hgl check`) and lowering.
    for body in [
        "    return ask(relay<N + 1>(y)).request + echo_sent()",
        "    return ask(first<N + 1>(y, echo_sent())).request",
    ] {
        let source = format!("{}{helpers}", spied(body));
        assert!(reports(&[("m.hgl", &source)]).is_empty(), "{body}");
    }

    // A branch whose condition depends on the unmade `const K` stays possible
    // until construction.
    let conditional = format!(
        "{}{helpers}",
        spied("    return ask(maybe<N + 1>(echo_sent(), y)).request")
    );
    assert!(failures(&[("m.hgl", &conditional)]).is_empty(), "admitted");
    assert!(planned(&conditional).check_wiring);

    // Combined unmade bound adaptor + unmade pass-through graph.
    let combined = text(
        "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
channel wire_k<const K: i64>(send: i64) -> i64
feed echo_sent<const K: i64>() -> i64
fn relay<const K: i64>(x: i64) -> i64 => x
adaptor spy<const K: i64> serves wire_k<K>, echo_sent<K> {
    wire_k = 0
    echo_sent = relay<K>(wire_k.send)
}
adaptor caller serves ask { ask = acks(wire_k<N + 1>(total_of(ask.requests))) }
fn client(y: i64) -> i64 => ask(relay<N + 1>(echo_sent<N + 1>())).request",
        "spy, caller",
        "client([1])",
    );
    let failed = failures(&[("m.hgl", &combined)]);
    assert_eq!(failed.len(), 1, "{failed:#?}");
    assert!(
        failed[0].starts_with(&format!("{CYCLE} `ask(relay<N + 1>(echo_sent<N + 1>()))`")),
        "{failed:#?}"
    );

    // EXPR-7, SVC-39: selecting an element of a generic fixed list keeps the
    // selected element's flow alone instead of joining the whole list as
    // certain (PR #3073).
    let list_helpers = "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
fn head<const L: i64, const K: i64>(xs: list<i64, L>) -> i64 => xs[0]
fn tail<const L: i64, const K: i64>(xs: list<i64, L>) -> i64 => xs[-1]
fn pick<const L: i64, const I: i64, const K: i64>(xs: list<i64, L>) -> i64 => xs[I]
fn maybe_km<const K: i64, const M: i64>(x: i64, y: i64) -> i64 => if K > 0 { x } else { y }
fn wrap_km<const K: i64, const M: i64>(x: i64, y: i64) -> i64 => maybe_km<K, M>(x, y)
fn wrap_mod_neg<const K: i64, const M: i64>(x: i64, y: i64) -> i64 => maybe_km<(K % (-2)), M>(x, y)
fn wrap_mod_pos<const K: i64, const M: i64>(x: i64, y: i64) -> i64 => maybe_km<(K % 2), M>(x, y)
fn wrap_div_neg<const K: i64, const M: i64>(x: i64, y: i64) -> i64 => maybe_km<((K // (-2)) + 1), M>(x, y)
fn wrap_div_pos<const K: i64, const M: i64>(x: i64, y: i64) -> i64 => maybe_km<((K // 2) + 1), M>(x, y)
";
    for (body, cyclic_call) in [
        (
            "    let xs: list<i64, 2> = [y, echo_sent()]\n    return ask(head<2, N + 1>(xs)).request",
            None,
        ),
        (
            "    let xs: list<i64, 2> = [echo_sent(), y]\n    return ask(head<2, N + 1>(xs)).request",
            Some("ask(head<2, N + 1>(xs))"),
        ),
        (
            "    let xs: list<i64, 2> = [echo_sent(), y]\n    return ask(tail<2, N + 1>(xs)).request",
            None,
        ),
        (
            "    let xs: list<i64, 2> = [y, echo_sent()]\n    return ask(tail<2, N + 1>(xs)).request",
            Some("ask(tail<2, N + 1>(xs))"),
        ),
        (
            "    let xs: list<i64, 2> = [y, echo_sent()]\n    return ask(pick<2, 0, N + 1>(xs)).request",
            None,
        ),
        (
            "    let xs: list<i64, 2> = [y, echo_sent()]\n    return ask(pick<2, 1, N + 1>(xs)).request",
            Some("ask(pick<2, 1, N + 1>(xs))"),
        ),
        // Known K beside unknown M in an unmade graph (direct, nested, and
        // cache-isolated in one body).
        (
            "    return ask(maybe_km<1, N + 1>(echo_sent(), y)).request",
            Some("ask(maybe_km<1, N + 1>(echo_sent(), y))"),
        ),
        (
            "    return ask(maybe_km<0, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    return ask(wrap_km<1, N + 1>(echo_sent(), y)).request",
            Some("ask(wrap_km<1, N + 1>(echo_sent(), y))"),
        ),
        (
            "    return ask(wrap_km<0, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    let first = maybe_km<0, N + 1>(echo_sent(), y)\n    return ask(maybe_km<1, N + 1>(echo_sent(), y)).request + first",
            Some("ask(maybe_km<1, N + 1>(echo_sent(), y))"),
        ),
        // NUM-1, SVC-39: `%` and `//` with negative and positive divisors
        // follow HGL floor division / divisor-sign modulo when forwarded
        // alongside an unknown generic argument (PR #3073).
        (
            "    return ask(wrap_mod_neg<1, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    return ask(wrap_mod_neg<-1, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    return ask(wrap_mod_pos<-1, N + 1>(echo_sent(), y)).request",
            Some("ask(wrap_mod_pos<-1, N + 1>(echo_sent(), y))"),
        ),
        (
            "    return ask(wrap_mod_pos<1, N + 1>(echo_sent(), y)).request",
            Some("ask(wrap_mod_pos<1, N + 1>(echo_sent(), y))"),
        ),
        (
            "    return ask(wrap_mod_pos<2, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    return ask(wrap_div_neg<1, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    return ask(wrap_div_neg<-1, N + 1>(echo_sent(), y)).request",
            Some("ask(wrap_div_neg<-1, N + 1>(echo_sent(), y))"),
        ),
        (
            "    return ask(wrap_div_pos<-1, N + 1>(echo_sent(), y)).request",
            None,
        ),
        (
            "    return ask(wrap_div_pos<1, N + 1>(echo_sent(), y)).request",
            Some("ask(wrap_div_pos<1, N + 1>(echo_sent(), y))"),
        ),
    ] {
        let source = format!("{}{list_helpers}", spied(body));
        match cyclic_call {
            Some(call) => {
                let failed = failures(&[("m.hgl", &source)]);
                assert_eq!(failed.len(), 1, "{body}: {failed:#?}");
                assert!(
                    failed[0].starts_with(&format!("{CYCLE} `{call}`")),
                    "{body}: {failed:#?}"
                );
            }
            None => {
                assert!(reports(&[("m.hgl", &source)]).is_empty(), "{body}");
            }
        }
    }
}

/// SVC-39, EXPR-6, GEN-8, UNIT-8: known inputs still select a branch in
/// an unmade graph, including after forwarding its generic arguments.
#[test]
fn unmade_graphs_keep_known_branch_conditions() {
    let helpers = "native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
enum Mode { off, on }
fn pick<const ON: bool, const M: i64>(x: i64, y: i64) -> i64 => if ON { x } else { y }
fn via_or<const ON: bool, const M: i64>(x: i64, y: i64) -> i64 => pick<(ON || M > 0), M>(x, y)
fn via_and<const ON: bool, const M: i64>(x: i64, y: i64) -> i64 => pick<(ON && M > 0), M>(x, y)
fn via_mode<const K: Mode, const M: i64>(x: i64, y: i64) -> i64 => pick<(K == Mode.on), M>(x, y)
fn via_null<const M: i64>(x: i64, y: i64, const by: i64?) -> i64 => if by == null { x } else { y }
";
    for (call, cyclic) in [
        ("via_or<true, N + 1>(echo_sent(), y)", true),
        ("via_or<true, N + 1>(y, echo_sent())", false),
        ("via_and<false, N + 1>(y, echo_sent())", true),
        ("via_and<false, N + 1>(echo_sent(), y)", false),
        ("via_mode<Mode.on, N + 1>(echo_sent(), y)", true),
        ("via_mode<Mode.off, N + 1>(echo_sent(), y)", false),
        ("via_null<N + 1>(echo_sent(), y)", true),
        ("via_null<N + 1>(echo_sent(), y, 1)", false),
    ] {
        let source = format!(
            "{}{helpers}",
            spied(&format!("    return ask({call}).request"))
        );
        if cyclic {
            let found = failures(&[("m.hgl", &source)]);
            assert_eq!(found.len(), 1, "{call}: {found:#?}");
            assert!(
                found[0].starts_with(&format!("{CYCLE} `ask({call})`")),
                "{found:#?}"
            );
        } else {
            let found = reports(&[("m.hgl", &source)]);
            assert!(found.is_empty(), "{call}: {found:#?}");
        }
    }
}

/// FN-15, SVC-23: and so in the body of an adaptor.
#[test]
fn a_value_that_a_call_changes_defers_the_feedback_decision() {
    for (value, call) in [("1", "clear(n)"), ("0", "raise(n)")] {
        let adaptor = format!(
            "{PLACES}adaptor x serves s1 {{
    var n = {value}
    {call}
    let c = if n > 0 {{ count_of(s1.keys) }} else {{ one() }}
    s1 = known(c)
}}"
        );
        let plan = planned(&text(&adaptor, "x", "one()"));
        assert_eq!(plan.graphs[0].serves[0].arrives, Some(Delivery::Wiring));
    }
}

/// SVC-23, SVC-39 item 4, SVC-50: a `publish` assigns no output, so none is
/// asked whether what is published reaches it.
#[test]
fn a_publish_asks_no_output() {
    for count in [32, 64] {
        let declared: String = (0..count)
            .map(|index| format!("publish p{index}(event: i64)\n"))
            .collect();
        let served: Vec<String> = (0..count).map(|index| format!("p{index}")).collect();
        let serves = served.join(", ");
        let cycle = format!("{declared}adaptor x serves {serves} {{ p0(1) }}");
        let (found, probes) = counted(Work::OutputProbe, || failed(&cycle, "x"));
        assert_eq!(probes, 0);
        assert!(
            matches!(&found[..], [one] if one.contains("which it serves itself")),
            "{found:#?}"
        );
        // With no call each dictionary arrives as it is published.
        fed_back(&format!("{declared}adaptor x serves {serves} {{ }}"), &[]);
    }
}

/// SVC-39: the order of the graphs is worked out for a run that has no cycle
/// of connections, and no other.
#[test]
fn a_run_with_a_cycle_is_not_ordered() {
    let source = |body: &str| {
        let extra = 0..32;
        let binds: String = extra
            .clone()
            .map(|index| format!("    bind still{index}\n"))
            .collect();
        let declared: String = extra
            .map(|index| {
                format!("feed g{index}() -> i64\nadaptor still{index} serves g{index} {{ g{index} = 1 }}\n")
            })
            .collect();
        let text = spied(body);
        assert_eq!(text.matches("    bind spy\n").count(), 1);
        text.replace("    bind spy\n", &format!("    bind spy\n{binds}")) + &declared
    };
    let closed = source("    return ask(echo_sent()).request");
    let (found, tried) = counted(Work::OrderCandidate, || failures(&[("m.hgl", &closed)]));
    assert_eq!(tried, 0);
    assert!(
        matches!(&found[..], [one] if one.starts_with(CYCLE)),
        "{found:#?}"
    );
    // Nor for one whose cycle a child makes, as one node.
    let child = source(
        "    if on(y) { return ask(y).request + echo_sent() }
    return 0",
    );
    let (found, tried) = counted(Work::OrderCandidate, || reports(&[("m.hgl", &child)]));
    assert_eq!(tried, 0);
    assert!(
        matches!(&found[..], [one] if one.starts_with(CYCLE)),
        "{found:#?}"
    );
    let open = source("    return ask(y).request + echo_sent()");
    let (_, order) = timing(&[("m.hgl", &open)]);
    let still: Vec<&String> = order
        .iter()
        .filter(|name| name.starts_with("still"))
        .collect();
    let bound: Vec<String> = (0..32).map(|index| format!("still{index}")).collect();
    assert_eq!(still, bound.iter().collect::<Vec<_>>());
}

/// SVC-39: the run of each plan is looked for once. Each is refused, and what
/// they all fail on is said once.
#[test]
fn a_refused_run_is_looked_for_once() {
    use hgl_analyser::hir::{ExprKind, walk_statements};

    for count in [32, 64] {
        let tests: String = (0..count)
            .map(|index| {
                format!("test t{index} {{\n    bind own\n    assert eval one() == [1]\n}}\n")
            })
            .collect();
        let source = format!("{SHARED}adaptor own serves a {{ a = a() + 1 }}\n{tests}");
        let program = super::program(&[("m.hgl", &source)]);
        let mut diagnostics = Diagnostics::new();
        let (lowered, looked) = counted(Work::RunLookup, || {
            crate::lower(&program, LIMITS, PASSES, &mut diagnostics)
        });
        assert_eq!(looked, count);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert!(lowered.services.plans().next().is_none());
        let module = program.module_index("m").expect("module m");
        let mut refused = 0;
        for body in program.modules[module].test_bodies.iter().flatten() {
            walk_statements(&body.statements, &mut |value| {
                if matches!(value.kind, ExprKind::Eval { .. }) {
                    assert!(lowered.services.refused(value.at).is_some());
                    refused += 1;
                }
            });
        }
        assert_eq!(refused, count);
    }
}

/// CTRL-1, UNIT-12: what a branch of an ordinary `if` declares ends with it,
/// so a later branch starts with what the body around it has.
#[test]
fn the_locals_of_a_branch_end_with_it() {
    let client = |branches: usize, first: &str| {
        let mut body = "    let at = unknown()\n    var x = y\n".to_string();
        for index in 0..branches {
            let from = if index == 0 { first } else { "y" };
            body += &format!(
                "    if at > 0 {{\n        let t{index} = {from}\n        x = t{index}\n    }}\n"
            );
        }
        spied(&(body + "    return ask(x).request")) + PLACES
    };
    let [once, twice] = [16, 32].map(|branches| {
        let source = client(branches, "y");
        let (found, bindings) = counted(Work::ArmBinding, || reports(&[("m.hgl", &source)]));
        assert!(found.is_empty(), "{found:#?}");
        assert!(!planned(&source).check_wiring);
        bindings
    });
    assert!(once > 0 && twice <= 2 * once, "{once} and then {twice}");
    // What such a local gives stays in what it was assigned to.
    assert!(planned(&client(2, "echo_sent()")).check_wiring);
}

/// SVC-23 item 1, MESH-3. Even a mesh that ignores the key carries
/// dependence from the argument to the result in the adaptor's body.
#[test]
fn an_ask_is_a_step_from_the_key_to_the_result() {
    fed_back(
        "mesh quote(id: i64) -> result<i64, error> => ok(1)
adaptor x serves s1 { s1 = known(read(quote(count_of(s1.keys)))) }",
        &["s1.keys"],
    );
}

/// MESH-3 items 3–4, MESH-8 item 2, TIME-2. The request reaches
/// echo_sent through wire. It closes a cycle through a live mesh result
/// but cannot close one through the outside key's feedback.
#[test]
fn only_the_live_result_connects_the_host_in_the_current_cycle() {
    for (key, result, cycle) in [("y", "echo_sent()", true), ("echo_sent()", "id", false)] {
        let client = format!("    return ask(read(price({key}))).request");
        let source = spied(&client)
            + &format!("mesh price(id: i64) -> result<i64, error> => ok({result})\n");
        let found = reports(&[("m.hgl", &source)]);
        if cycle {
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(
                found[0].starts_with(CYCLE) && found[0].contains("host of price"),
                "{found:?}"
            );
        } else {
            assert!(found.is_empty(), "{found:?}");
        }
    }
}

/// MESH-5, MESH-8, SVC-53. A host publishes to an adaptor that sends
/// on a channel. What that channel's provider reads comes after the host.
#[test]
fn a_publication_and_a_read_in_joined_meshes_share_one_rank() {
    let adaptors = "publish audit(event: i64)
fn events_of(events: dict<requestor_id, i64>) -> i64 { when valid(events) { return 1 } }
adaptor journal serves audit { wire(events_of(audit.event)) }
adaptor spy serves wire, a {
    wire = 0
    a = wire.send + 1
}
mesh first(id: i64) -> result<i64, error> {
    audit(id)
    return second(id)
}
mesh second(id: i64) -> result<i64, error> => ok(a())
fn entry(y: i64) -> i64 => read(first(y))";
    let source = text(adaptors, "journal, spy", "entry([1])");
    let found = failures(&[("m.hgl", &source)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with(CYCLE) && found[0].contains("host of first, second"),
        "{found:?}"
    );
}

/// MESH-10, SVC-39 item 6: a run that a temporal child fails is told that
/// alone, by `hgl check` and by the build alike.
#[test]
fn a_child_cycle_is_told_without_the_mesh_warning() {
    let source = spied(
        "    if on(y) { return ask(y).request + echo_sent() }
    return 0",
    );
    let (items, _) = source.split_once("test t {").expect("the fixture's test");
    let app = items.replace("module m", "application app\nuse prices::{price}")
        + r#"
fn entry() -> i64 {
    price("a")
    return client(one())
}
bind spy
bind caller
eval entry()
"#;
    let prices = "module prices\nexport mesh price(id: str) -> result<i64, error> => ok(1)\n";
    let files = [("prices.hgl", prices), ("app.hgl", app.as_str())];
    let checked = failures(&files);
    assert!(
        matches!(&checked[..], [one] if one.starts_with(CYCLE)),
        "{checked:?}"
    );
    assert_eq!(reports(&files), checked);
}

/// ERR-8, SVC-39: the request in restart can close a parent connection cycle.
#[test]
fn restart_participates_in_connection_cycles() {
    for (arg, cycle) in [("echo_sent()", true), ("y", false)] {
        let body = format!(
            "    return capture{{restart: {{\n        let ignored = ask({arg}).request\n        true\n    }}}}(price, y).value"
        );
        check_client(
            &body,
            "\nfn price(x: i64) -> i64 { when { return 100 // x } }\n",
            cycle,
        );
    }
}
