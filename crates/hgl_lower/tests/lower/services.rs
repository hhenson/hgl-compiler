//! Tests of what lowering makes of services (hgl-compiler#1997).

use hgl_analyser::ConstInputs;
use hgl_analyser::hir::{Callee, Expr, ExprKind, walk_statements};
use hgl_analyser::{DeclarationKind, Program};

use super::{declaration, program, typed};
use hgl_lower::calls::{KeyedMapInput, keyed_map_call};
use hgl_lower::instances::{CallableLimits, Instances};

mod flow;
mod plans;

const LIMITS: CallableLimits = CallableLimits {
    size: 1000,
    total: usize::MAX,
    depth: 64,
    growth: 4,
};

/// The interfaces the programs below call, and what takes a function.
const DECLARED: &str = r#"module m
const VENUE: str = "b"
subscribe quotes(symbol: str) -> f64
request doubled{timeout: duration = 5s}(value: i64) -> response<i64, i64>
fn once(f: fn(str) -> f64, s: str) -> f64 => f(s)
fn send(f: fn(i64) -> response<i64, i64>, v: i64) -> i64 => f(v).request
"#;

/// `DECLARED` with `text` after it.
fn declared(text: &str) -> Program {
    program(&[("m.hgl", &format!("{DECLARED}{text}"))])
}

/// An option of a call as it reads in the body that makes the call: a
/// constant by its text, a binding by its name.
fn option(program: &Program, body: &hgl_analyser::hir::Body, value: &Expr) -> String {
    match &value.kind {
        ExprKind::Local(local) => body.locals[*local].name.clone(),
        _ => program
            .constant_text(value)
            .map_or_else(|| "other".to_string(), |text| format!("{text:?}")),
    }
}

/// Each call of a service in the instances of `function`: one line for a
/// call, with the options it gives, for each instance in turn.
fn service_calls(program: &Program, instances: &Instances, function: &str) -> Vec<String> {
    let module = program.module_index("m").expect("module m");
    let made = instances.declared(module, declaration(&program.modules[module], function));
    let mut found = Vec::new();
    for instance in made {
        let mut visit = |body: &hgl_analyser::hir::Body, value: &Expr| {
            let ExprKind::Call {
                callee, arguments, ..
            } = &value.kind
            else {
                return;
            };
            let Some((module, index)) = callee.declaration() else {
                return;
            };
            let called = &program.modules[module].declarations[index];
            if !matches!(called.kind, DeclarationKind::Interface(_)) {
                return;
            }
            assert!(callee.service_options().is_none(), "a call has arguments");
            let hgl_analyser::Detail::Callable(signature) = &program.modules[module].details[index]
            else {
                panic!("an interface has a signature");
            };
            let mut line = called.name.clone();
            for argument in arguments {
                let parameter = &signature.parameters[argument.parameter.expect("a slot")];
                if parameter.configuration {
                    let value = option(program, body, &argument.value);
                    line.push_str(&format!(" {}={value}", parameter.name));
                }
            }
            found.push(line);
        };
        walk_statements(&instance.body.statements, &mut |value| {
            visit(&instance.body, value);
            // An anonymous body has its own bindings, and no walk of the
            // body around it enters it.
            let ExprKind::StaticCallable(callee) = &value.kind else {
                return;
            };
            if let Callee::Anonymous(function) = &**callee {
                walk_statements(&function.body.statements, &mut |value| {
                    visit(&function.body, value);
                });
            }
        });
    }
    found
}

/// The parameters of each instance of `function`, by name.
fn parameters(program: &Program, instances: &Instances, function: &str) -> Vec<Vec<String>> {
    let module = program.module_index("m").expect("module m");
    instances
        .declared(module, declaration(&program.modules[module], function))
        .iter()
        .map(|made| {
            let parameters = made.signature.parameters.iter();
            parameters.map(|parameter| parameter.name.clone()).collect()
        })
        .collect()
}

/// SVC-3a items 2 and 3, SVC-3: a service given as a function is called
/// with the options it was given with. Two paths are two instances of the
/// service, so they are two functions; one path is one, however it is
/// written.
#[test]
fn a_path_given_with_a_function_tells_its_instances_apart() {
    let program = declared(
        r#"fn plain(s: str) -> f64 => once(quotes, s)
fn literal(s: str) -> f64 => once(quotes{path: "b"}, s)
fn constant(s: str) -> f64 => once(quotes{path: VENUE}, s)
fn other(s: str) -> f64 => once(quotes{path: "c"}, s)
"#,
    );
    let instances = typed(&program, LIMITS);
    assert_eq!(
        service_calls(&program, &instances, "once"),
        ["quotes", "quotes path=\"b\"", "quotes path=\"c\""]
    );
}

/// SVC-3 item 2, GEN-13: a `path` may name a generic value parameter. Each
/// instance of the function around it gives its own.
#[test]
fn a_path_can_be_a_generic_argument() {
    let program = declared(
        r#"fn at<const P: str>(s: str) -> f64 => once(quotes{path: P}, s)
fn first(s: str) -> f64 => at<"x">(s)
fn second(s: str) -> f64 => at<"y">(s)
"#,
    );
    let instances = typed(&program, LIMITS);
    assert_eq!(
        service_calls(&program, &instances, "once"),
        ["quotes path=\"x\"", "quotes path=\"y\""]
    );
}

/// SVC-3a item 3, FN-1: a `timeout` is a value handed on with the
/// function, evaluated once where the function is given. What takes the
/// function has one parameter for it, so two time-outs share one instance,
/// and no `timeout` is another.
#[test]
fn a_timeout_is_handed_on_with_the_function() {
    let program = declared(
        r#"fn short(v: i64, const t: duration) -> i64 => send(doubled{timeout: t}, v)
fn long(v: i64, const t: duration) -> i64 => send(doubled{timeout: t * 2}, v)
fn none(v: i64) -> i64 => send(doubled, v)
"#,
    );
    let instances = typed(&program, LIMITS);
    assert_eq!(
        service_calls(&program, &instances, "send"),
        ["doubled timeout=fn_capture_0_0", "doubled"]
    );
    let made = parameters(&program, &instances, "send");
    assert_eq!(made, [vec!["v", "fn_capture_0_0"], vec!["v"]]);
    // The caller gives the value beside the function it goes with, which
    // is where it is written (EXPR-2).
    for (caller, name) in [("short", Some("t")), ("long", None)] {
        let body = super::body(&program, "m", caller);
        let mut given = Vec::new();
        walk_statements(&body.statements, &mut |value| {
            if let ExprKind::Call { arguments, .. } = &value.kind
                && let [function, timeout, _] = arguments.as_slice()
                && matches!(function.value.kind, ExprKind::StaticCallable(_))
            {
                assert_eq!(timeout.parameter, Some(2));
                given.push(match timeout.value.kind {
                    ExprKind::Local(local) => Some(body.locals[local].name.clone()),
                    _ => None,
                });
            }
        });
        assert_eq!(given, [name.map(str::to_string)], "{caller}");
    }
}

/// SVC-3a item 2: the options go with the function where it is given on,
/// and into an anonymous function that calls it, which captures the
/// `timeout` as it does any value around it (FN-14).
#[test]
fn options_go_with_a_function_that_is_given_on() {
    let program = declared(
        r#"fn outer(f: fn(i64) -> response<i64, i64>, v: i64) -> i64 => send(f, v)
fn each(f: fn(i64) -> response<i64, i64>, vs: list<i64>) -> list<i64> => map(fn(x: i64) => f(x).request, vs)
fn given(v: i64, const t: duration) -> i64 => outer(doubled{timeout: t, path: "b"}, v)
fn mapped(vs: list<i64>, const t: duration) -> list<i64> => each(doubled{timeout: t, path: "c"}, vs)
"#,
    );
    let instances = typed(&program, LIMITS);
    assert_eq!(
        service_calls(&program, &instances, "send"),
        ["doubled timeout=fn_capture_0_0 path=\"b\""]
    );
    assert_eq!(
        service_calls(&program, &instances, "each"),
        ["doubled timeout=timeout_2 path=\"c\""]
    );
}

/// SVC-3a items 2 and 3, MAP-1: core's `map` calls the service once for
/// each child, with the options; the map's own call has the `timeout`.
#[test]
fn a_map_of_a_service_gives_each_child_its_options() {
    let program = declared(
        r#"fn mapped(vs: list<i64>, const t: duration) -> list<response<i64, i64>> => map(doubled{path: "b", timeout: t}, vs)
"#,
    );
    let body = super::body(&program, "m", "mapped");
    let mut seen = 0;
    walk_statements(&body.statements, &mut |value| {
        let Some(Ok(map)) = keyed_map_call(&program, value) else {
            return;
        };
        seen += 1;
        let ExprKind::Call {
            arguments: given, ..
        } = &value.kind
        else {
            panic!("a map is a call");
        };
        let ExprKind::Call {
            callee, arguments, ..
        } = &map.callback.kind
        else {
            panic!("a child is a call");
        };
        assert!(callee.service_options().is_none());
        let read: Vec<String> = arguments[1..]
            .iter()
            .map(|argument| option(&program, body, &argument.value))
            .collect();
        assert_eq!(read, ["t", "\"b\""]);
        let [
            KeyedMapInput::Split(_),
            KeyedMapInput::Configuration(timeout),
        ] = map.inputs.as_slice()
        else {
            panic!("the member and the time-out");
        };
        assert_eq!(option(&program, body, &given[*timeout].value), "t");
    });
    assert_eq!(seen, 1);
}
