//! Tests of an adaptor's body as a graph ([`AdaptorBody`],
//! hgl-compiler#1999, hgl-compiler#2001). A call of a service is in the
//! golden `service_calls`.

use hgl_analyser::hir::{
    Callee, Expr, ExprKind, ReceivingForm, ServiceMember, Stmt, ValueCategory, walk_statements,
};
use hgl_analyser::{Detail, Program, Scalar, Type};
use hgl_diagnostics::Diagnostics;

use super::service_plans::LIMITS;
use super::{PASSES, body, declaration, on_sized_stack, program};
use crate::selection::Step;
use crate::services::{AdaptorBody, BodyId, ChannelSite, ChannelWiring, Received, Sites};
use crate::statement::Statement;
use crate::wire::Wired;
use crate::work::{Work, counted};

/// The adaptor `name` of module `m` as a graph.
fn graph(program: &Program, name: &str) -> Option<AdaptorBody> {
    let at = program.module_index("m").expect("module m");
    let index = declaration(&program.modules[at], name);
    let Some(Detail::Callable(signature)) = program.modules[at].details.get(index) else {
        panic!("{name} has a signature");
    };
    // One that no run binds, or whose channel nothing serves, has its sites
    // all the same.
    let lowered = crate::lower(program, LIMITS, PASSES, &mut Diagnostics::new());
    AdaptorBody::of(
        program,
        (at, index),
        &[],
        (signature, body(program, "m", name)),
        lowered.services.sites(BodyId::Declared((at, index)))?,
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

/// SVC-9, FN-17: an anonymous function that reads `keys` captures a binding
/// of what the graph is given.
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
    let keys = desk.serves[0].input.expect("keys");
    let bound = desk
        .body
        .statements
        .iter()
        .find_map(|statement| match statement {
            Stmt::Declare {
                local,
                value: Some(value),
            } if value.kind == ExprKind::Local(keys) => Some(*local),
            _ => None,
        });
    assert_eq!(captures, [bound.expect("a binding of the keys")]);
}

/// SVC-9, FN-6: a `let` of a lifted call whose function reads `keys` is a
/// connection, which an output takes as it is (#2760).
#[test]
fn an_output_takes_a_let_of_a_call_whose_function_reads_a_member() {
    let program = program(&[(
        "m.hgl",
        r#"module m
subscribe scaled(key: i64) -> i64
feed limit() -> i64
const fn count(keys: set<i64>) -> i64 {
    var n = 0
    for key in keys { n += 1 }
    return n
}
const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
fn tenfold(keys: set<i64>) -> dict<i64, i64> { when { return {:} } }
adaptor desk serves limit, scaled {
    let n = apply(fn(x: i64) => x + count(scaled.keys), 3)
    limit = n
    scaled = tenfold(scaled.keys)
}
"#,
    )]);
    // In a debug build lowering checks its own values, and panics where an
    // ordinary value stands for a connection.
    let desk = graph(&program, "desk").expect("a graph");
    let n = desk.body.locals.iter().find(|local| local.name == "n");
    assert_eq!(n.expect("the local").category, ValueCategory::Connection);
}

/// The call of the channel `wire` in `statement`: the place of each
/// parameter it is given. `wire` has `send`, `path`, `reset`, and then the
/// name of the instance and the wake.
fn given(statement: &Stmt) -> Vec<Vec<usize>> {
    let mut calls = Vec::new();
    walk_statements(std::slice::from_ref(statement), &mut |value: &Expr| {
        if let ExprKind::Call { arguments, .. } = &value.kind
            && arguments
                .iter()
                .any(|argument| argument.parameter == Some(CALLED))
        {
            calls.push(arguments.iter().filter_map(|one| one.parameter).collect());
        }
    });
    calls
}

const SEND: usize = 0;
const CALLED: usize = 3;
const WAKE: usize = 4;

/// The adaptor `calls` of `wire`, whose body is `statements`.
fn calling(statements: &str) -> AdaptorBody {
    let text = format!(
        "module m\nstruct Pair {{\n    a: i64\n    b: i64\n}}\n\
         channel wire(send: i64) -> i64\nfeed heard() -> i64\nfeed gate() -> bool\n\
         feed pairs() -> Pair\nfeed maybe() -> i64?\nfn more(x: i64) -> i64 {{ when {{ return x + 1 }} }}\n\
         adaptor calls serves heard {{\n{statements}\n}}\n"
    );
    let program = program(&[("m.hgl", &text)]);
    graph(&program, "calls").expect("a graph")
}

/// Read the actual wired calls, including both sides of a hoist and
/// the alternatives in an ordinary choice (SVC-13, SVC-25, SVC-40).
fn wiring<const N: usize>(
    lowered: &crate::Lowered,
    name: &str,
) -> [(ChannelWiring, Option<ReceivingForm>); N] {
    fn calls(
        program: &Program,
        sites: &Sites,
        body: &[Statement],
        found: &mut Vec<(ChannelWiring, Option<ReceivingForm>)>,
    ) {
        for step in body.iter().flat_map(|statement| &statement.steps) {
            match step {
                Step::Wire(wire) => {
                    if let Wired::Call { call } = &wire.what
                        && let Some(wiring) =
                            ChannelWiring::of(program, Some(sites), call.site, call)
                    {
                        // The same location in a body with no such site is not a single call.
                        let missing =
                            ChannelWiring::of(program, Some(&Sites::default()), call.site, call)
                                .unwrap();
                        assert_eq!(missing.site, ChannelSite::Missing);
                        found.push((wiring, call.received));
                    }
                }
                Step::Selection(selection) => {
                    for branch in &selection.branches {
                        calls(program, sites, &branch.body.body, found);
                    }
                }
                Step::Choice(choice) => {
                    for arm in &choice.arms {
                        calls(program, sites, &arm.body, found);
                    }
                }
                _ => {}
            }
        }
    }
    let program = lowered.program;
    let module = program.module_index("m").unwrap();
    let id = BodyId::Declared((module, declaration(&program.modules[module], name)));
    let body = lowered.graphs.body(id).unwrap().as_ref().unwrap();
    let mut found = Vec::new();
    calls(
        program,
        lowered.services.sites(id).unwrap(),
        &body.graph.body,
        &mut found,
    );
    found.try_into().unwrap()
}

/// SVC-12 to SVC-16, SVC-47: an absent end, an omitted reset and a
/// different receiving form each change only their own part of the call.
#[test]
fn channel_ends_and_inputs_are_independent() {
    let program = program(&[(
        "m.hgl",
        r#"module m
channel wire(send: i64) -> i64
channel sink(send: i64)
channel inbound() -> i64
feed heard() -> i64
fn open() -> bool { when { return true } }
fn total(taken: atomic<list<i64>>) -> i64 { when { } }
adaptor plain serves heard { heard = wire(1) }
adaptor again serves heard { heard = wire{reset: open()}(1) }
adaptor latest serves heard { heard = conflate(wire(1)) }
adaptor many serves heard { heard = total(burst(wire(1))) }
adaptor one_way serves heard {
    sink(1)
    heard = inbound()
}
"#,
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let int = Some(Type::Scalar(Scalar::I64));
    for (name, reset, form) in [
        ("plain", false, None),
        ("again", true, None),
        ("latest", false, Some(ReceivingForm::Conflate)),
        ("many", false, Some(ReceivingForm::Burst)),
    ] {
        let [(call, received)] = wiring(&lowered, name);
        assert_eq!(call.site, ChannelSite::Single);
        assert_eq!(call.types.value, int);
        assert_eq!(call.types.result, int);
        assert!(call.sends && !call.beside);
        assert_eq!((call.reset, received), (reset, form));
    }
    let [(sink, _), (inbound, _)] = wiring(&lowered, "one_way");
    assert_eq!(sink.types.value, int);
    assert!(sink.types.result.is_none() && sink.sends && !sink.beside);
    assert_eq!(inbound.types.result, int);
    assert!(inbound.types.value.is_none() && !inbound.sends && !inbound.beside);
}

/// SVC-12, SVC-30, GEN-2: the caller and the native adaptor agree on
/// both instantiated ends.
#[test]
fn a_native_adaptor_and_its_caller_share_channel_types() {
    let program = program(&[
        (
            "m.hgl",
            r#"module m
channel wire<S, R>(send: S) -> R
feed heard() -> i64
export adaptor linked serves heard { heard = wire<str, i64>("a") }
export native adaptor socket serves wire<str, i64>
export fn read() -> i64 => heard()
"#,
        ),
        (
            "live.hgl",
            "application live
use m as m
bind m::linked
bind m::socket
run m::read()
",
        ),
    ]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (_, _, plan) = lowered.services.plans().next().unwrap();
    let instance = plan
        .graphs
        .iter()
        .find(|graph| plan.bindings[graph.binding].native)
        .unwrap()
        .serves[0]
        .instance;
    assert_eq!(plan.sends[0].instance, instance);
    let types = lowered.services.types(&program, instance).unwrap();
    assert_eq!(types.value, Some(Type::Scalar(Scalar::Str)));
    assert_eq!(types.result, Some(Type::Scalar(Scalar::I64)));
    let [(call, _)] = wiring(&lowered, "linked");
    assert_eq!(call.types.value, types.value);
    assert_eq!(call.types.result, types.result);
}

/// SVC-17, SVC-33: keep the existing member parameters when all
/// written calls are skipped, pending the zero-site ruling (#4862).
#[test]
fn skipped_calls_keep_existing_member_inputs() {
    for skipped in [
        "while false { let unused = wire(1) }",
        "for i in 0..<0 { let unused = wire(i) }",
        "let unused = [for i in 0..<0: wire(i)]",
    ] {
        let adaptor = calling(&format!(
            "{skipped}\n    let status = wire.status\n    let reason = wire.error\n    heard = 5"
        ));
        assert_eq!(adaptor.calls.len(), 1, "{skipped}");
        assert_eq!(
            adaptor.calls[0].members,
            [ServiceMember::Status, ServiceMember::Error]
        );
        walk_statements(&adaptor.body.statements, &mut |value| {
            assert!(!matches!(value.kind, ExprKind::ServiceMember { .. }));
        });
    }
}

/// SVC-12, SVC-17, SVC-33: the graph of an adaptor that calls a channel is
/// given its instance: its name, its wake, and the members the body reads.
#[test]
fn an_adaptor_is_given_the_channels_it_calls() {
    let program = program(&[(
        "m.hgl",
        "module m
channel wire(send: i64) -> i64
feed heard() -> i64
fn told(value: i64, status: channel_status, failure: error) -> i64 { when { return value } }
adaptor calls{most: i64} serves heard {
    heard = told(burst{max_burst: most}(wire(7))[0], wire.status, wire.error)
}
adaptor plain serves heard { heard = wire(7) }
",
    )]);
    let names = |of: &AdaptorBody| -> Vec<String> {
        let parameters = of.signature.parameters.iter();
        parameters.map(|parameter| parameter.name.clone()).collect()
    };
    let calls = graph(&program, "calls").expect("a graph");
    assert_eq!(
        names(&calls),
        [
            "most",
            "heard_instance",
            "wire_called",
            "wire_wake",
            "wire_status",
            "wire_error"
        ]
    );
    let [called] = &calls.calls[..] else {
        panic!("one call: {:?}", calls.calls);
    };
    assert_eq!((called.call, called.name), (0, 2));
    assert_eq!(
        called.members,
        [ServiceMember::Status, ServiceMember::Error]
    );
    let Received::Burst(Some(most)) = &called.received else {
        panic!("a burst: {:?}", called.received);
    };
    assert!(matches!(most.kind, ExprKind::Local(0)), "{most:?}");
    // SVC-16 item 3: the bound is the graph's to say, once, and not the call's.
    let mut bounds = 0;
    walk_statements(&calls.body.statements, &mut |value: &Expr| {
        if let ExprKind::Receive { max_burst, .. } = &value.kind {
            bounds += usize::from(max_burst.is_some());
        }
    });
    assert_eq!(bounds, 0);

    let plain = graph(&program, "plain").expect("a graph");
    assert_eq!(
        names(&plain),
        ["heard_instance", "wire_called", "wire_wake"]
    );
    let sends: Vec<_> = plain.body.statements.iter().flat_map(given).collect();
    assert_eq!(sends, [[SEND, CALLED, WAKE]]);
}

/// SVC-13 item 2, SVC-17, CTRL-15 (hgl-compiler#2729): the body is given the
/// members of each call that an ordinary value chooses between, and reads a
/// local of its own for the one composed. One call has its parameters alone.
#[test]
fn a_member_of_one_of_several_calls_is_a_local_of_its_own() {
    let program = program(&[(
        "m.hgl",
        "module m
channel wire(send: i64) -> i64
feed heard() -> i64
fn told(value: i64, status: channel_status) -> i64 { when { return value } }
adaptor either{on: bool} serves heard {
    heard = told(if on { wire{path: \"a\"}(7) } else { wire{path: \"b\"}(7) }, wire.status)
}
adaptor plain serves heard { heard = told(wire(7), wire.status) }
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let [(first, _), (second, _)] = wiring(&lowered, "either");
    assert_eq!(first.site, ChannelSite::Alternative(0));
    assert_eq!(second.site, ChannelSite::Alternative(1));
    let either = graph(&program, "either").expect("a graph");
    let [chosen] = &either.chosen[..] else {
        panic!("one member: {:?}", either.chosen);
    };
    // `on`, the served instance, and for each call its name, wake and status.
    assert_eq!(chosen.of, [(0, 4), (1, 7)]);
    assert!(chosen.local >= either.signature.parameters.len());
    let mut reads = Vec::new();
    walk_statements(&either.body.statements, &mut |value: &Expr| {
        if let ExprKind::Local(local) = value.kind
            && [4, 7, chosen.local].contains(&local)
        {
            reads.push(local);
        }
    });
    assert_eq!(reads, [chosen.local]);
    assert!(graph(&program, "plain").expect("a graph").chosen.is_empty());
}

/// SVC-25, SVC-40: what is made outside the child a call stands in is sent
/// beside it, before the outermost child, and a call that makes it sends it.
#[test]
fn what_is_made_outside_a_child_is_sent_beside_it() {
    let beside = vec![vec![SEND, CALLED]];
    let taken = vec![vec![CALLED, WAKE]];
    let whole = vec![vec![SEND, CALLED, WAKE]];
    let shapes = |statements: &str| -> Vec<Vec<Vec<usize>>> {
        let calls = calling(statements);
        let all = calls.body.statements.iter().map(given);
        all.filter(|calls| !calls.is_empty()).collect()
    };
    for (statements, expected) in [
        (
            "let x = more(1)\nheard = more(if gate() { wire(x) })",
            [beside.clone(), taken.clone()].to_vec(),
        ),
        // A field of a struct is its own connection.
        (
            "let p = pairs()\nheard = more(if gate() { wire(p.b) })",
            [beside.clone(), taken.clone()].to_vec(),
        ),
        // Before the outermost child.
        (
            "let x = more(1)\nlet g = gate()\nheard = more(if g { if g { wire(x) } })",
            [beside.clone(), taken.clone()].to_vec(),
        ),
        // Made in the child, or a constant of it.
        (
            "let x = more(1)\nheard = more(if gate() { wire(more(x)) })",
            [whole.clone()].to_vec(),
        ),
        (
            "heard = more(if gate() { let x = more(1)\nwire(x) })",
            [whole.clone()].to_vec(),
        ),
        (
            "heard = more(if gate() { wire(7) })",
            [whole.clone()].to_vec(),
        ),
        // ERR-12: what the child narrows may be null outside it.
        (
            "let x = maybe()\nheard = more(if x != null { wire(x) })",
            [whole.clone()].to_vec(),
        ),
        // The child is the value of a block, which `x` is made in.
        (
            "heard = more({ let x = more(1)\nif gate() { wire(x) } })",
            [vec![vec![SEND, CALLED], vec![CALLED, WAKE]]].to_vec(),
        ),
        // In no child.
        ("let x = more(1)\nheard = wire(x)", [whole.clone()].to_vec()),
    ] {
        assert_eq!(shapes(statements), expected, "{statements}");
    }
}

/// SVC-25, SVC-40, SVC-47: the call beside a child sends once. Only
/// the call in the child takes a wake and the written reset.
#[test]
fn a_hoisted_send_leaves_the_reset_with_the_wake() {
    let program = program(&[(
        "m.hgl",
        "module m
channel wire(send: i64) -> i64
feed heard() -> i64
feed gate() -> bool
feed ticks() -> i64
adaptor calls serves heard {
    let x = ticks()
    heard = if gate() { wire{reset: gate()}(x) }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let [(send, _), (take, _)] = wiring(&lowered, "calls");
    assert_eq!(send.site, ChannelSite::Single);
    assert_eq!(send.site, take.site);
    assert!(send.beside && send.sends && !send.reset);
    assert!(!take.beside && !take.sends && take.reset);
    assert_eq!(send.types.value, take.types.value);
    assert_eq!(send.types.result, take.types.result);
}

/// SVC-9, SVC-32, SVC-49: the graph is given what is sent on a channel that
/// it serves, and what it assigns to the channel and to its status is each
/// bound. One may serve a channel and call another instance of it.
#[test]
fn an_adaptor_that_serves_a_channel_is_given_what_is_sent() {
    let program = program(&[(
        "m.hgl",
        r#"module m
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
adaptor relay serves wire { wire = wire{path: "end"}(plus(wire.send)) }
"#,
    )]);
    let names = |of: &AdaptorBody| -> Vec<String> {
        let parameters = of.signature.parameters.iter();
        parameters.map(|parameter| parameter.name.clone()).collect()
    };
    let served = graph(&program, "served").expect("a graph");
    assert_eq!(
        names(&served),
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
    let relay = graph(&program, "relay").expect("a graph");
    assert_eq!(
        names(&relay),
        ["wire_instance", "wire_sent", "wire_called", "wire_wake"]
    );
    assert!(relay.serves[0].output.is_some());
}

/// SVC-50, SVC-52: an adaptor of a `publish` is given the dictionary of its
/// clients, and assigns nothing for it. One that does not read it is given it
/// all the same.
#[test]
fn an_adaptor_of_a_publish_is_given_its_dictionary() {
    let program = program(&[(
        "m.hgl",
        r#"module m
publish audit(event: atomic<Event>)
feed seen() -> i64
struct Event {
    actor: str
}
fn size(events: dict<requestor_id, atomic<Event>>) -> i64 { when { } }
adaptor journal serves audit, seen { seen = size(audit.event) }
adaptor silent serves audit { }
"#,
    )]);
    for (name, given) in [
        (
            "journal",
            &["audit_instance", "audit_sent", "seen_instance"][..],
        ),
        ("silent", &["audit_instance", "audit_sent"]),
    ] {
        let graph = graph(&program, name).expect("a graph");
        let names: Vec<&str> = graph
            .signature
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        assert_eq!(names, given);
        let served = &graph.serves[0];
        assert_eq!(
            (served.name, served.input, served.output),
            (0, Some(1), None)
        );
        // The parameter's type is what a client gives, an atomic one too.
        assert!(matches!(served.types.value, Some(Type::Atomic(_))));
        assert!(served.types.result.is_none());
    }
}

/// SVC-12, SVC-13: the names and the wakes of an adaptor's channels are put
/// before its own locals at once, and given to the calls in one pass. With no
/// member read, no call is compared with another.
#[test]
fn many_channels_of_an_adaptor_are_named_in_one_pass() {
    let source = |channels: usize| {
        let mut text = "module m\nfeed held() -> i64\n".to_string();
        let mut body = String::new();
        for index in 0..channels {
            text += &format!("channel c{index}() -> i64\n");
            body += &format!("    let x{index} = c{index}()\n");
        }
        let sum: Vec<String> = (0..channels).map(|index| format!("x{index}")).collect();
        format!(
            "{text}adaptor all serves held {{\n{body}    held = {}\n}}\n",
            sum.join(" + ")
        )
    };
    // The sum nests a call for each channel, so its analysis needs the sized
    // stack. The work is counted on that thread too.
    let units = |work: Work| {
        on_sized_stack(|| {
            [32, 64].map(|channels| {
                let program = program(&[("m.hgl", &source(channels))]);
                counted(work, || graph(&program, "all").expect("a graph")).1
            })
        })
    };
    assert_eq!(units(Work::Alternative), [0, 0]);
    // The body is made for the graphs of the program and again here. It has a
    // local for each channel, and a call of each beside the sum's.
    for (work, each) in [(Work::MovedLocal, 2), (Work::NamedCall, 4)] {
        let [once, twice] = units(work);
        assert!(
            (32..=32 * each).contains(&once) && twice <= 64 * each,
            "{work:?}: {once} and then {twice}"
        );
    }

    let program = program(&[("m.hgl", &source(3))]);
    let all = graph(&program, "all").expect("a graph");
    let names: Vec<&str> = all.body.locals.iter().map(|local| &*local.name).collect();
    let expected = [
        "held_instance",
        "c0_called",
        "c0_wake",
        "c1_called",
        "c1_wake",
        "c2_called",
        "c2_wake",
        "x0",
        "x1",
        "x2",
    ];
    assert_eq!(names[..expected.len()], expected);
    assert!(all.chosen.is_empty());
    assert!(all.calls.iter().all(|call| call.members.is_empty()));
    // Each call has its own name and then its wake.
    let mut given = Vec::new();
    walk_statements(&all.body.statements, &mut |value: &Expr| {
        if let ExprKind::Call {
            callee: Callee::Function { .. },
            arguments,
            ..
        } = &value.kind
            && value.kind.binary().is_none()
        {
            given.push(
                arguments
                    .iter()
                    .map(|argument| argument.value.kind.clone())
                    .collect::<Vec<_>>(),
            );
        }
    });
    let locals = [1, 3, 5].map(|name| vec![ExprKind::Local(name), ExprKind::Local(name + 1)]);
    assert_eq!(given, locals);
}
