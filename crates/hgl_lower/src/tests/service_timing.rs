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
