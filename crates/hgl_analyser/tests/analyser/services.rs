//! Services, stage 1a (hgl-compiler#1994): the parser reads the services
//! chapter's constructs, and the analyser reports each once as not
//! supported yet, with the local code `services.unsupported`, until
//! #1995 and #1996 check them. A word of the chapter used as a name is
//! untouched (SVC-2 item 7, LEX-10).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{check, module};

/// No findings.
const NONE: [&str; 0] = [];

/// UNIT-11, CSVC-4, CSVC-6, CSVC-7, CSVC-23. Ordinary value code sees
/// the service types and both native conversions without an adaptor.
#[test]
fn service_types_and_id_conversions_are_in_the_prelude() {
    let checked = module(concat!(
        "const fn online(status: channel_status) -> bool => status == .connected\n",
        "const fn original(reply: response<str, i64>) -> str => reply.request\n",
        "const fn answer(reply: response<str, i64>) -> result<i64, error> => reply.outcome\n",
        "const fn labels(client: requestor_id, sent: request_id) -> tuple<str, str> =>\n",
        "    (convert<str>(client), convert<str>(sent))\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(checked.prelude_names("m"), NONE);
}

/// CSVC-6, CSVC-23. An ID has neither arithmetic nor order, and
/// converting one kind of ID to the other is forbidden.
#[test]
fn service_ids_have_distinct_types_and_limited_operations() {
    let checked = module(concat!(
        "const fn sum(a: request_id, b: request_id) -> request_id => a + b\n",
        "const fn before(a: requestor_id, b: requestor_id) -> bool => a < b\n",
        "const fn cast(a: request_id) -> requestor_id => convert<requestor_id>(a)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:63 operator/operator.no_candidate OPS-1",
            "m.hgl:3:64 operator/operator.no_candidate OPS-2",
            "m.hgl:4:49 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn each_construct_is_reported_once_as_not_supported_yet() {
    // The chapter's `examples.services.wire`, with an interface
    // reference and a qualified assignment outside any adaptor. What is
    // inside an adaptor is reported with it, and not again.
    let checked = check(&[(
        "wire.hgl",
        concat!(
            "module examples.services.wire\n",
            "export feed heard() -> i64\n",
            "channel wire(send: i64) -> i64\n",
            "export adaptor listener serves heard {\n",
            "    heard = map(heard{path: \"b\"}, wire(7))\n",
            "    market::heard = 1\n",
            "}\n",
            "export native adaptor socket{host: str, port: i64 = 9000} serves wire\n",
            "const fn tapped() -> i64 => 1\n",
            "test stubbed {\n",
            "    adaptor echo serves wire {\n",
            "        wire = wire.send\n",
            "    }\n",
            "    bind echo\n",
            "    assert tapped() == 1\n",
            "}\n",
        ),
    )]);
    let unsupported: Vec<String> = checked
        .summary()
        .into_iter()
        .filter(|finding| finding.contains("services.unsupported"))
        .collect();
    assert_eq!(
        unsupported,
        [
            "wire.hgl:2:1 local:module/services.unsupported SVC-2",
            "wire.hgl:3:1 local:module/services.unsupported SVC-2",
            "wire.hgl:4:1 local:module/services.unsupported SVC-10",
            "wire.hgl:8:1 local:module/services.unsupported SVC-30",
            "wire.hgl:11:5 local:module/services.unsupported SVC-10",
            "wire.hgl:14:5 local:module/services.unsupported SVC-11",
        ],
        "{}",
        checked.report
    );
    // Nothing else: the adaptor's body and the test's `bind` are not
    // read any further.
    assert_eq!(
        checked.summary().len(),
        unsupported.len(),
        "{}",
        checked.report
    );
}

#[test]
fn a_construct_outside_an_adaptor_is_reported_where_it_stands() {
    // SVC-3a item 3, SVC-10 item 4: an interface reference and an
    // assignment to a qualified name in a function's body. Other passes
    // report what they make of them as well.
    let checked = module(concat!(
        "use m as market\n",
        "fn f(x: i64) -> i64 {\n",
        "    market::ticks = x\n",
        "    return apply(quotes{path: \"b\"}, x)\n",
        "}\n",
    ));
    let unsupported: Vec<String> = checked
        .summary()
        .into_iter()
        .filter(|finding| finding.contains("services.unsupported"))
        .collect();
    assert_eq!(
        unsupported,
        [
            "m.hgl:4:5 local:module/services.unsupported SVC-10",
            "m.hgl:5:18 local:module/services.unsupported SVC-3a",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn an_applications_bind_is_reported() {
    // SVC-11 item 2: a `bind` among an application's statements.
    let checked = check(&[
        ("m.hgl", "module m\nexport fn beat() -> i64 => 1\n"),
        (
            "live.hgl",
            "application m.live\nuse m as m\nbind{max_pending: 8} m::fix{port: 1} at \"b\"\nrun m::beat()\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["live.hgl:3:1 local:module/services.unsupported SVC-11"],
        "{}",
        checked.report
    );
}

#[test]
fn the_chapters_words_stay_names() {
    // SVC-2 item 7: "`fn feed() -> i64` declares a function, and a
    // statement `feed(1)` calls one."
    let checked = module(concat!(
        "fn feed(request: i64) -> i64 => request\n",
        "fn channel(adaptor: i64) -> i64 => feed(adaptor)\n",
        "const fn bind(at: i64) -> i64 => at\n",
        "const fn serves() -> i64 {\n",
        "    let subscribe = bind(1)\n",
        "    return subscribe\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
