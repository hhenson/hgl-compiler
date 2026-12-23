//! Tests of an adaptor's body as a graph ([`AdaptorBody`],
//! hgl-compiler#1999, hgl-compiler#2000). A call of a service is in the golden
//! `service_calls`.

use hgl_analyser::hir::{Callee, Expr, ExprKind, Stmt, walk_statements};
use hgl_analyser::{Detail, Program};
use hgl_diagnostics::Diagnostics;

use super::service_plans::LIMITS;
use super::{body, declaration, program};
use crate::services::{AdaptorBody, BodyId};

/// The adaptor `name` of module `m` as a graph.
fn graph(program: &Program, name: &str) -> Option<AdaptorBody> {
    let at = program.module_index("m").expect("module m");
    let index = declaration(&program.modules[at], name);
    let Some(Detail::Callable(signature)) = program.modules[at].details.get(index) else {
        panic!("{name} has a signature");
    };
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(program, LIMITS, &mut diagnostics);
    let services = &lowered.services;
    let sites = services.sites(BodyId::Declared((at, index)));
    AdaptorBody::of(
        program,
        ((at, index), &[]),
        (signature, body(program, "m", name)),
        sites.map_or(&[], |sites| &sites.channels),
        services.beside(),
    )
}

/// SVC-9, SVC-10: the graph is given the adaptor's options, and then the
/// name of each instance and what is read of its clients, in the order of
/// `serves`. A `feed` has nothing to read.
#[test]
fn an_adaptor_is_given_its_options_and_its_instances() {
    let program = program(&[(
        "m.hgl",
        r#"module m
feed limit() -> i64
subscribe scaled(key: i64) -> i64
request doubled{timeout: duration = 1s}(value: i64) -> response<i64, i64>
fn tenfold(keys: set<i64>, by: i64) -> dict<i64, i64> { when { } }
fn twice(value: i64) -> result<i64, error> { when { } }
adaptor desk{level: i64} serves limit, scaled, doubled {
    let by = level + 1
    limit = level
    scaled = tenfold(scaled.keys, by)
    doubled = map(fn(value: i64) => twice(value), doubled.requests)
}
"#,
    )]);
    let desk = graph(&program, "desk").expect("a graph");
    let given: Vec<(String, bool)> = desk
        .signature
        .parameters
        .iter()
        .map(|parameter| (parameter.name.clone(), parameter.constant))
        .collect();
    let expected = [
        ("limit_instance", true),
        ("scaled_instance", true),
        ("scaled_keys", false),
        ("doubled_instance", true),
        ("doubled_requests", false),
    ];
    assert_eq!(given[0].0, "level");
    for (position, (name, constant)) in expected.into_iter().enumerate() {
        assert_eq!(given[position + 1], (name.to_string(), constant));
        // A parameter is the local of its position.
        assert_eq!(desk.body.locals[position + 1].name, name);
    }
    let inputs: Vec<_> = desk
        .serves
        .iter()
        .map(|one| (one.name, one.input))
        .collect();
    assert_eq!(inputs, [(1, None), (2, Some(3)), (4, Some(5))]);

    // SVC-38: each output is a binding, and nothing of a service is left.
    for served in &desk.serves {
        assert!(desk.body.statements.iter().any(|statement| matches!(
            statement,
            Stmt::Declare { local, value: Some(_) } if Some(*local) == served.output
        )));
    }
    assert!(
        !desk
            .body
            .statements
            .iter()
            .any(|statement| matches!(statement, Stmt::Output { .. }))
    );
    walk_statements(&desk.body.statements, &mut |value: &Expr| {
        assert!(!matches!(value.kind, ExprKind::ServiceMember { .. }));
    });
}

/// SVC-9, FN-17: an anonymous function that reads `keys` captures what the
/// graph is given.
#[test]
fn a_function_in_the_body_captures_what_it_reads() {
    let program = program(&[(
        "m.hgl",
        r#"module m
subscribe scaled(key: i64) -> i64
fn sized(keys: set<i64>, seen: set<i64>) -> dict<i64, i64> { when { } }
fn once(f: fn(set<i64>) -> dict<i64, i64>, keys: set<i64>) -> dict<i64, i64> => f(keys)
adaptor desk serves scaled {
    scaled = once(fn(seen: set<i64>) => sized(scaled.keys, seen), scaled.keys)
}
"#,
    )]);
    let desk = graph(&program, "desk").expect("a graph");
    let mut captures = Vec::new();
    walk_statements(&desk.body.statements, &mut |value: &Expr| {
        if let ExprKind::StaticCallable(callee) = &value.kind
            && let Callee::Anonymous(function) = &**callee
        {
            captures.extend(function.captures.iter().copied());
        }
    });
    assert_eq!(captures, [desk.serves[0].input.expect("keys")]);
}

/// The names of the parameters of `adaptor`.
fn given(adaptor: &AdaptorBody) -> Vec<&str> {
    let parameters = adaptor.signature.parameters.iter();
    parameters
        .map(|parameter| parameter.name.as_str())
        .collect()
}

/// SVC-9, SVC-12, SVC-17, SVC-32, SVC-49: the graph is given what is sent on
/// a channel that it serves, and the status and the error of one that it
/// calls; what it assigns to the channel and to its status is each bound. The
/// call of `wire` in an adaptor that serves it too is no assignment of it.
#[test]
fn an_adaptor_of_a_channel_is_given_its_members() {
    let program = program(&[(
        "m.hgl",
        r#"module m
feed heard() -> i64
channel wire(send: i64) -> i64
channel sink(batch: str)
channel ticks() -> i64
fn link(sent: str) -> result<channel_status, error> { when { } }
fn plus(value: i64) -> i64 { when { } }
adaptor served serves wire, sink, ticks {
    wire = wire.send
    ticks = 1
    sink.status = link(sink.batch)
}
adaptor calls serves heard { heard = wire(1) }
adaptor relay serves wire { wire = wire{path: "end"}(plus(wire.send)) }
"#,
    )]);
    let served = graph(&program, "served").expect("a graph");
    assert_eq!(
        given(&served),
        [
            "wire_instance",
            "wire_sent",
            "sink_instance",
            "sink_sent",
            "ticks_instance"
        ]
    );
    let bound: Vec<_> = served
        .serves
        .iter()
        .map(|one| (one.input, one.output.is_some(), one.status.is_some()))
        .collect();
    assert_eq!(
        bound,
        [
            (Some(1), true, false),
            (Some(3), false, true),
            (None, true, false)
        ]
    );
    let calls = graph(&program, "calls").expect("a graph");
    assert_eq!(
        given(&calls),
        ["heard_instance", "wire_status", "wire_error"]
    );
    let relay = graph(&program, "relay").expect("a graph");
    assert_eq!(
        given(&relay),
        ["wire_instance", "wire_sent", "wire_status", "wire_error"]
    );
    assert!(relay.serves[0].output.is_some());
}

/// How many arguments the channel call in `adaptor` has left, and whether a
/// statement of the body itself, before the child, sends for it.
fn sends(program: &Program, adaptor: &str) -> (usize, bool) {
    let made = graph(program, adaptor).expect("a graph");
    let mut left = None;
    walk_statements(&made.body.statements, &mut |value: &Expr| {
        if let ExprKind::Call {
            callee, arguments, ..
        } = &value.kind
            && callee.declaration().is_some_and(|(module, index)| {
                program.modules[module].declarations[index].name == "wire"
            })
        {
            left = Some(arguments.len());
        }
    });
    let sent = made.body.statements.iter();
    let sent = sent.filter(|statement| matches!(statement, Stmt::Output { .. }));
    (left.expect("a call"), sent.count() == 1)
}

/// SVC-25, SVC-40: an argument made outside the temporal child of its call is
/// sent by a statement of the graph around the child, and one made in it, or
/// whose call stands in no child, stays the call's. The runs of the program
/// say which: an adaptor that none binds is never composed.
#[test]
fn an_argument_from_outside_the_child_is_sent_beside_it() {
    let mut text = r#"module m
feed heard() -> i64
channel wire(send: i64) -> i64
feed level() -> i64
feed open() -> bool
fn plus(value: i64) -> i64 { when { } }
fn read() -> i64 => heard()
adaptor base serves level, open, wire {
    level = 1
    open = true
    wire = wire.send
}
adaptor plain serves heard { heard = wire(level()) }
adaptor inside serves heard { heard = if open() { wire(plus(level())) } }
adaptor outside serves heard {
    let x = level()
    heard = if open() { wire(x) }
}
adaptor within serves heard {
    heard = if open() {
        let x = level()
        wire(x)
    }
}
adaptor deeper serves heard {
    let x = level()
    heard = if open() { if open() { plus(wire(x)) } }
}
adaptor built{on: bool} serves heard {
    let x = level()
    heard = if on { wire(x) } else { 1 }
}
"#
    .to_string();
    let expected = [
        ("plain", (1, false)),
        ("inside", (1, false)),
        ("outside", (0, true)),
        ("within", (1, false)),
        ("deeper", (0, true)),
        ("built", (1, false)),
    ];
    for (adaptor, _) in expected {
        let options = if adaptor == "built" { "{on: true}" } else { "" };
        text.push_str(&format!(
            "test {adaptor}_runs {{\n    bind base\n    bind {adaptor}{options}\n    assert eval read() == [1]\n}}\n"
        ));
    }
    let program = program(&[("m.hgl", &text)]);
    for (adaptor, expected) in expected {
        assert_eq!(sends(&program, adaptor), expected, "{adaptor}");
    }
}
