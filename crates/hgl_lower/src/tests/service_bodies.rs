//! Tests of an adaptor's body as a graph ([`AdaptorBody`],
//! hgl-compiler#1999). A call of a service is in the golden
//! `service_calls`.

use hgl_analyser::hir::{Callee, Expr, ExprKind, Stmt, walk_statements};
use hgl_analyser::{Detail, Program};

use super::{body, declaration, program};
use crate::services::AdaptorBody;

/// The adaptor `name` of module `m` as a graph.
fn graph(program: &Program, name: &str) -> Option<AdaptorBody> {
    let at = program.module_index("m").expect("module m");
    let index = declaration(&program.modules[at], name);
    let Some(Detail::Callable(signature)) = program.modules[at].details.get(index) else {
        panic!("{name} has a signature");
    };
    AdaptorBody::of(
        program,
        (at, index),
        &[],
        signature,
        body(program, "m", name),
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
            Stmt::Declare { local, value: Some(_) } if *local == served.output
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

/// An adaptor that serves a channel has no such graph yet (#2000).
#[test]
fn an_adaptor_of_a_channel_has_no_graph() {
    let program = program(&[(
        "m.hgl",
        "module m\nchannel wire(send: i64) -> i64\nadaptor echo serves wire { wire = wire.send }\n",
    )]);
    assert!(graph(&program, "echo").is_none());
}
