//! Tests of the timing of a run's services: where its feedbacks stand and
//! how its adaptors are ordered (SVC-22 to SVC-24, SVC-39,
//! hgl-compiler#1998). The adaptors are the chapter's, with the functions
//! it leaves out written short.

use hgl_diagnostics::Diagnostics;

use super::service_plans::{DESK, LIMITS, LIVE, MARKET, failures, reports, with};
use crate::services::Delivery;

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

/// What `files` have fed back, as `name.keys`, `name.requests` and
/// `name.response`, for each adaptor graph of the one plan in turn, and
/// the order of the graphs by the names of their adaptors.
fn timing(files: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    let program = super::program(files);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (_, _, plan) = lowered.services.plans().next().expect("a plan");
    let name =
        |(module, one): (usize, usize)| program.modules[module].declarations[one].name.clone();
    let mut fed_back = Vec::new();
    for served in plan.graphs.iter().flat_map(|graph| &graph.serves) {
        let interface = name(served.interface);
        let member = if served.response.is_some() {
            "requests"
        } else {
            "keys"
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
    let lowered = crate::lower(&program, LIMITS, &mut Diagnostics::new());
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

/// SVC-23, SVC-39 with a value that only the building of the graph has:
/// admitted, and not written yet (hgl-compiler#2592).
#[test]
fn what_only_wiring_decides_is_not_written_yet() {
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
            "services.wired_timing SVC-23 `bind x{deep: deep()}`: whether an output of `x` depends \
             on `s1.keys` is known only as the graph is built, and the compiler does not write \
             such a run yet (#2592)",
        ),
        (
            "publish audit(event: i64)
fn events_of(events: dict<requestor_id, i64>) -> i64 { when valid(events) { return 1 } }
adaptor x{deep: bool} serves audit, a {
    a = if deep { events_of(audit.event) } else { one() }
}",
            "services.wired_timing SVC-23 `bind x{deep: deep()}`: whether an output of `x` depends \
             on `audit.event` is known only as the graph is built, and the compiler does not write \
             such a run yet (#2592)",
        ),
        (
            "adaptor x{deep: bool} serves a { a = if deep { a() } else { one() } }",
            "services.wired_timing SVC-39 `a()`: whether the adaptors of this run call each other \
             in a cycle (`x` calls `a`, which it serves itself) is known only as the graph is \
             built, and the compiler does not write such a run yet (#2592)",
        ),
    ] {
        let text = text(&format!("{counted}{adaptor}"), "x{deep: deep()}", "one()");
        assert_eq!(reports(&[("m.hgl", &text)]), [expected]);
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
adaptor stub serves wire {{ wire = 0 }}
{adaptor}"
    );
    text(&adaptors, binds, entry)
}

/// SVC-53: "the `publish`'s dictionary is an input of that rule's test,
/// as `keys` and `requests` are", so the chapter's `journal` closes no
/// cycle with a client that publishes what it reads of `seen`. The rest
/// of a `publish`'s plan is hgl-compiler#2011's.
#[test]
fn a_run_with_a_publish_is_admitted() {
    let journal = "adaptor x serves audit, seen { seen = events_of(audit.event) }";
    let sends = "adaptor x serves audit { wire(events_of(audit.event)) }";
    for (adaptor, binds, expected) in [
        (journal, "x", Some(Delivery::FedBack)),
        (sends, "x, stub", Some(Delivery::Direct)),
    ] {
        let entry = if adaptor == journal {
            "noted([1])"
        } else {
            "one()"
        };
        let text = published(adaptor, binds, entry);
        let program = super::program(&[("m.hgl", &text)]);
        let mut diagnostics = Diagnostics::new();
        let lowered = crate::lower(&program, LIMITS, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let (_, _, plan) = lowered.services.plans().next().expect("a plan");
        assert_eq!(plan.graphs[0].serves[0].arrives, expected, "{adaptor}");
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
    let unbound = published("adaptor x serves seen { seen = one() }", "x", "noted([1])");
    let found = failures(&[("m.hgl", &unbound)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("admission.not_bound SVC-11 `audit(seen())`"),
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

/// A cycle that hangs on a value only the building of the graph has is
/// admitted, and not written yet (hgl-compiler#2592).
#[test]
fn a_cycle_that_only_wiring_decides_is_not_written_yet() {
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
    let found = reports(&[("m.hgl", &text)]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0].starts_with(
            "services.wired_timing SVC-39 `ask(x)`: whether the connections of this run form a \
             cycle (what `echo_sent` gives, the requests of `ask`, what is sent on `wire`, and \
             back to what `echo_sent` gives) is known only as the graph is built"
        ),
        "{found:#?}"
    );
    assert!(failures(&[("m.hgl", &text)]).is_empty(), "admitted");
}

/// A target ranks a temporal child as one node: where that alone closes a
/// cycle the run is admitted (SVC-39), and not written yet
/// (hgl-compiler#2601).
#[test]
fn a_cycle_through_a_child_as_one_node_is_not_written_yet() {
    let one_child = spied(
        "    if on(y) { return ask(y).request + echo_sent() }
    return 0",
    );
    let files = [("m.hgl", &*one_child)];
    assert_eq!(
        reports(&files),
        [
            "services.child_cycle SVC-39 `ask(y)`: a part of this run that is built while it runs, a \
          branch of an `if` or a member of a `map` say, both sends and reads on a cycle: what \
          `echo_sent` gives, the requests of `ask`, what is sent on `wire`, and back to what \
          `echo_sent` gives. The compiler does not write such a run yet (#2601)"
        ]
    );
    assert!(failures(&files).is_empty(), "admitted");
    // Two children, one after the other, are two nodes.
    let two_children = spied(
        "    var sent = one()
    var read = one()
    if on(y) { sent = ask(y).request }
    if on(y) { read = echo_sent() }
    return sent + read",
    );
    assert!(reports(&[("m.hgl", &two_children)]).is_empty());
}

/// The target puts the send of a channel call beside the child it stands
/// in, where its argument is made outside the child.
#[test]
fn a_send_from_outside_a_child_closes_no_cycle_through_it() {
    let run = |sent: &str| {
        let adaptors = format!(
            "adaptor x serves a {{
    let y = one()
    a = if y > 0 {{ wire({sent}) + b() }} else {{ 0 }}
}}
adaptor stub serves wire, b {{
    wire = 0
    b = wire.send
}}"
        );
        reports(&[("m.hgl", &text(&adaptors, "x, stub", "one()"))])
    };
    assert!(run("y").is_empty());
    let inside = run("y + 1");
    assert_eq!(inside.len(), 1, "{inside:#?}");
    assert!(inside[0].starts_with("services.child_cycle"), "{inside:#?}");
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
const fn unknown() -> i64 {
    var n = 0
    while n < 1_000_000 { n += 1 }
    return n - 1_000_000
}
";

/// `spied` runs of clients that close no cycle, and of clients that do.
#[track_caller]
fn judged(open: &[&str], closed: &[&str]) {
    let mut wrong = Vec::new();
    for body in open {
        let text = spied(body) + PLACES;
        let found = reports(&[("m.hgl", &text)]);
        if !found.is_empty() {
            wrong.push(format!("closes no cycle:\n{body}\n{found:#?}"));
        }
    }
    for body in closed {
        let text = spied(body) + PLACES;
        let found = failures(&[("m.hgl", &text)]);
        if found.len() != 1 || !found[0].starts_with(CYCLE) {
            wrong.push(format!("closes a cycle:\n{body}\n{found:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
        let found = reports(&[("m.hgl", &text)]);
        assert_eq!(found.len(), 1, "{then}: {found:#?}");
        assert!(
            found[0].starts_with("services.wired_timing SVC-39"),
            "{then}: {found:#?}"
        );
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
    ] {
        let text = spied(&format!(
            "    var n = {value}
    {call}
    var x = y
    if {choice} {{ x = echo_sent() }}
    return ask(x).request"
        )) + PLACES;
        let found = reports(&[("m.hgl", &text)]);
        assert_eq!(found.len(), 1, "{call}: {found:#?}");
        assert!(
            found[0].starts_with("services.wired_timing SVC-39"),
            "{call}: {found:#?}"
        );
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

/// FN-15, SVC-23: and so in the body of an adaptor.
#[test]
fn a_value_that_a_call_changes_decides_no_feedback() {
    for (value, call) in [("1", "clear(n)"), ("0", "raise(n)")] {
        let adaptor = format!(
            "{PLACES}adaptor x serves s1 {{
    var n = {value}
    {call}
    let c = if n > 0 {{ count_of(s1.keys) }} else {{ one() }}
    s1 = known(c)
}}"
        );
        let found = reports(&[("m.hgl", &text(&adaptor, "x", "one()"))]);
        assert_eq!(found.len(), 1, "{call}: {found:#?}");
        assert!(
            found[0].starts_with("services.wired_timing SVC-23"),
            "{call}: {found:#?}"
        );
    }
}
