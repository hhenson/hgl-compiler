//! Ordered connection steps at the same graph sites as selections (#1656).

use super::{At, program};
use crate::selection::{Output, Step};
use crate::tests::{lifted, returned};
use crate::wire::{self, Held, Operand, Temp, Wire, Wired};
use hgl_analyser::{LocalKind, Type};

mod children;

const SOURCE: &str = r#"module m
fn echo(x: i64) -> i64 => x
fn identity<T>(x: T) -> T => x
fn generic(a: i64) -> i64 => identity<i64>(a)
const fn keep<T>(x: T) -> T => x
fn use_it(x: i64) -> i64 => keep<i64>(x)
fn combine(x: i64, y: i64, z: i64 = 4, trigger: signal?, const option: i64?, const n: i64 = 7) -> i64 => x
fn nested(a: i64, flag: bool) -> i64 =>
    combine(y: echo(1), x: if flag { a } else { a })
fn rebound(a: i64, b: i64) -> i64? {
    var x = a
    let y = x
    x = b
    return x
}
fn watch(a: i64, beat: bool) -> i64 => combine(a, 2, trigger: beat)
fn sequence(a: i64) -> i64 => combine(a, {
    let b = 1
    b
})
fn observe(a: i64) {}
fn unused(a: i64) {
    observe(a)
    echo(a)
}
"#;

/// FN-3, CTRL-13, EXPR-2, UNIT-8: one flat run in source order, then
/// defaults. The consumer names these producers in parameter order.
#[test]
fn nested_calls_and_selections_share_one_temp_space() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "nested", 0);
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    assert!(matches!(run.result, Operand::Temp { name: Temp(5) }));
    for (index, step) in run.steps.iter().enumerate() {
        let output = match step {
            Step::Wire(wire) => wire.gives.as_ref().unwrap(),
            Step::Selection(selection) => &selection.gives[0],
            _ => panic!("unexpected producer"),
        };
        assert!(matches!(output, Output::Value { name, .. } if name.0 as usize == index));
    }
    let [
        Step::Wire(Wire {
            what:
                Wired::Constant {
                    value: Operand::Value { .. },
                    ..
                },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Call { call: echo },
            ..
        }),
        Step::Selection(_),
        Step::Wire(Wire {
            what:
                Wired::Constant {
                    value: Operand::Default { parameter: 2, .. },
                    ..
                },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Silent { .. },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Call { call },
            sequenced: true,
            ..
        }),
    ] = &run.steps[..]
    else {
        panic!("unexpected graph producers")
    };
    assert!(matches!(
        echo.inputs[0].from,
        Ok(Operand::Temp { name: Temp(0) })
    ));
    assert_eq!(
        call.inputs
            .iter()
            .map(|arg| (arg.parameter, arg.written))
            .collect::<Vec<_>>(),
        [
            (0, Some(1)),
            (1, Some(0)),
            (2, None),
            (3, None),
            (4, None),
            (5, None)
        ]
    );
    for (input, expected) in call.inputs.iter().zip([2, 1, 3, 4]) {
        assert!(matches!(input.from, Ok(Operand::Temp { name }) if name == Temp(expected)));
    }
    assert!(matches!(call.inputs[4].from, Ok(Operand::Null {})));
    assert!(matches!(
        call.inputs[5].from,
        Ok(Operand::Default { parameter: 5, .. })
    ));
}

/// EXPR-2, CTRL-14: a write on just one path does not make an unbound
/// connection available for the next argument's children to capture.
#[test]
fn a_partial_first_binding_stays_in_its_arm() {
    let program = program(&[(
        "m.hgl",
        "module m
fn pair(a: i64, b: i64) -> i64 => a + b
fn choose(flag: bool, n: i64, k: i64) -> i64 {
    var x: i64
    let y = pair(if flag { x = n
        n } else { k }, if flag { x = n
        n } else { x = k
        k })
    return x + y
}
",
    )]);
    let at = At::new(&program, "choose", 1);
    let steps = at.lower(1).steps;
    let [
        Step::Selection(first),
        Step::Selection(second),
        Step::Wire(_),
    ] = steps.as_slice()
    else {
        panic!("expected both arguments before the call")
    };
    let x = at.local("x");
    assert!(!first.gives.contains(&Output::Var(x)));
    assert!(!second.captures.inputs.contains(&x));
    assert!(second.gives.contains(&Output::Var(x)));
}

fn last(at: &At, index: usize) -> Wire {
    let Some(Step::Wire(wire)) = at.lower(index).steps.pop() else {
        panic!("expected a wire")
    };
    wire
}

/// CTRL-14, EXPR-15, TYPE-14: retain the local across rebindings and
/// widen the returned connection at its use.
#[test]
fn declarations_rebindings_and_return_use_the_same_local() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "rebound", 0);
    let x = at.local("x");
    for (index, source, target, declares) in [
        (0, "a", x, Some(wire::Declaration::Local(LocalKind::Var))),
        (
            1,
            "x",
            at.local("y"),
            Some(wire::Declaration::Local(LocalKind::Let)),
        ),
        (2, "b", x, None),
    ] {
        let wire = last(&at, index);
        assert_eq!(wire.gives, Some(Output::Var(target)));
        assert_eq!(wire.declares, declares);
        assert!(
            matches!(wire.what, Wired::Alias { of: Ok(Operand::Local { local }) } if local == at.local(source))
        );
    }
    let wire = last(&at, 3);
    assert!(matches!(wire.gives, Some(Output::Returned(_))));
    assert!(
        matches!(wire.what, Wired::View { of: Ok(Operand::Local { local }), ty: Type::Nullable(_) } if local == x)
    );
}

/// TYPE-12, CEVAL-1: a replay still supplies a signal view. A held
/// default is a separate input even when argument positions are sparse.
#[test]
fn held_inputs_are_named_without_rewiring() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "watch", 0);
    let run = wire::held_call(
        &at.site(false, true),
        returned(at.body),
        Held {
            given: &[2, 0],
            defaults: &[5],
            raw: &[],
            widened: &[],
            named: None,
        },
    )
    .unwrap();
    assert!(matches!(
        run.steps[1],
        Step::Wire(Wire {
            what: Wired::View {
                of: Ok(Operand::Input { index: 0 }),
                ty: Type::Signal
            },
            ..
        })
    ));
    let Some(Step::Wire(Wire {
        what: Wired::Call { call },
        ..
    })) = run.steps.last()
    else {
        panic!("call")
    };
    assert!(matches!(
        call.inputs[0].from,
        Ok(Operand::Input { index: 1 })
    ));
    assert!(matches!(
        call.inputs[5].from,
        Ok(Operand::Input { index: 2 })
    ));
}

/// EXPR-2, FN-7: an argument block forces sequencing. Only a call
/// with a result discards a connection.
#[test]
fn sequencing_and_discard_are_decided_before_printing() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "sequence", 0);
    assert!(last(&at, 0).sequenced);
    let at = At::new(&program, "unused", 0);
    for index in 0..2 {
        let wire = last(&at, index);
        assert!(wire.gives.is_none());
        assert_eq!(wire.discarded, index == 1);
    }
}

/// GEN-2: a lowered call names the exact instance selected for its arguments.
#[test]
fn a_call_names_its_lowered_specialization() {
    let program = program(&[("m.hgl", SOURCE)]);
    for name in ["generic", "use_it"] {
        let at = At::new(&program, name, 0);
        let expr = returned(at.body);
        let hgl_analyser::hir::ExprKind::Call {
            callee, arguments, ..
        } = &expr.kind
        else {
            panic!("generic call")
        };
        let expected = at.instances.find_call(&program, callee, arguments).unwrap();
        let instance = match last(&at, 0).what {
            Wired::Call { call } if name == "generic" => call.instance,
            Wired::Lifted { lifted } if name == "use_it" => lifted.call.instance,
            _ => panic!("unexpected producer for {name}"),
        };
        assert_eq!(instance, Some(expected.position), "{name}");
    }
}

const LIFTING: &str = r#"module m
const fn scaled(a: i64, b: i64 = 2, c: i64 = 3) -> i64 => a * b + c
fn lifted(n: i64, k: i64) -> i64 => scaled(b: k, a: n + 1)
fn nested(n: i64, k: i64) -> i64 => capture(scaled, n + 1, k).value
fn twice(n: i64, k: i64) -> i64 => n + k
fn bounded(k: i64, n: i64?) -> i64 => capture(twice, n, k).value
fn configured(n: i64, const k: i64) -> i64 {
    let remainder = 10 % k
    return n + remainder
}
fn guarded(n: i64, const k: i64) -> i64 => capture(configured, n, k).value
fn direct(n: i64?) -> i64 => n
fn consumer(n: i64) -> i64 { when { return n } }
fn consume(n: i64?) -> i64 => consumer(n)
fn tagged(const tag: f64, x: i64?) -> i64? => x
fn wrap<const k: f64>(x: i64?) -> i64 => consumer(tagged(k, x))
fn finite(x: i64?) -> i64 => wrap<1.0>(x)
fn nan(x: i64?) -> i64 => wrap<0.0 / 0.0>(x)
fn require(n: i64?) -> i64 => scaled(n)
const fn attempt(n: i64) -> result<i64, error> => ok(n)
fn produce(n: i64) -> i64 => attempt(n)
fn node(n: i64) -> result<i64, error> { when { return attempt(n) } }
fn publish(n: i64) -> i64 => node(n)
fn member(e: error) -> str => e.context.phase
"#;

fn steps(program: &hgl_analyser::Program, name: &str) -> Vec<Step> {
    let at = At::new(program, name, 0);
    crate::tests::value(&at.site(false, true), returned(at.body))
        .unwrap()
        .steps
}

/// ERR-17.3, ERR-17.5, LEX-3: neither grouping nor a symbol inside a
/// comment moves a lifted operation away from its token.
#[test]
fn a_lifted_symbol_keeps_its_own_span() {
    let source = r#"module m
fn quotient(a: i64, b: i64) -> i64 => (
    (a) /* // */ # //
        // /* // */
        b)
"#;
    let program = program(&[("m.hgl", source)]);
    let steps = steps(&program, "quotient");
    let [Step::Wire(wire)] = steps.as_slice() else {
        panic!("one wire")
    };
    let Wired::Lifted { lifted } = &wire.what else {
        panic!("a lifted operator")
    };
    assert_eq!(program.slice(lifted.at), Some("//"));
    assert_eq!(program.line_of(lifted.at), Some(4));
    assert_eq!(program.line_of(wire.at), Some(3));
}

/// GEN-21h, FN-12: the lifted slice owns the atomic payload read.
#[test]
fn a_lifted_slice_reads_an_atomic_payload_in_its_node() {
    let source = r#"module m
fn brackets(xs: atomic<list<i64>?>) -> list<i64> => xs[1:]
fn named(xs: atomic<list<i64>?>) -> list<i64> => slice(xs, 1)
"#;
    let program = program(&[("m.hgl", source)]);
    for name in ["brackets", "named"] {
        let run = steps(&program, name);
        let lifted = lifted(&run);
        let (module, declaration) = lifted.call.callee.declaration().unwrap();
        let candidate = &program.modules[module].declarations[declaration];
        assert_eq!(candidate.name, "slice");
        let mut readers = lifted
            .call
            .inputs
            .iter()
            .filter(|input| !input.reads.is_empty());
        let reads = &readers.next().expect("the slice reads its receiver").reads;
        assert!(readers.next().is_none());
        let [read] = reads.as_slice() else {
            panic!("{name}: expected one read of the sequence");
        };
        assert_eq!(read.input.to_string(), "atomic<list<i64>?>");
        assert_eq!(read.ty.to_string(), "list<i64>");
        assert_eq!(
            read.kind,
            wire::ReadKind::NullRead(hgl_analyser::hir::Raise::Reader)
        );
        assert_eq!(wire::watches_failure(reads), Some(reads.as_slice()));
    }
}

/// FN-6, FN-11, EXPR-2: the nested producer precedes the lifted helper.
/// Its local inputs follow written order and omitted configuration comes last.
#[test]
fn lifting_binds_defaults_and_admits_in_evaluation_order() {
    let program = program(&[("m.hgl", LIFTING)]);
    let steps = steps(&program, "lifted");
    let [Step::Wire(first), Step::Wire(second)] = steps.as_slice() else {
        panic!("two lifted calls")
    };
    assert!(matches!(first.what, Wired::Lifted { .. }));
    let Wired::Lifted { lifted } = &second.what else {
        panic!("outer lift")
    };
    assert_eq!(
        lifted
            .body
            .locals
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        ["b", "a", "c"]
    );
    assert!(matches!(
        lifted.call.inputs[0].from,
        Ok(Operand::Temp { name: Temp(0) })
    ));
    assert!(matches!(
        lifted.admits[0].as_ref().unwrap().fallback,
        Some(Operand::Default { parameter: 1, .. })
    ));
    assert!(lifted.admits[1].as_ref().unwrap().fallback.is_none());
    assert!(lifted.admits[2].is_none());
    assert!(matches!(
        lifted.call.inputs[2].from,
        Ok(Operand::Default { parameter: 2, .. })
    ));
}

/// ERR-7: the argument's lift is outside the boundary. Its consumer
/// takes the child graph's input, never the enclosing temporary.
#[test]
fn capture_has_a_separate_child_run() {
    let program = program(&[("m.hgl", LIFTING)]);
    let steps = steps(&program, "nested");
    let [Step::Wire(_), Step::Wire(boundary), Step::Wire(field)] = steps.as_slice() else {
        panic!("argument, capture, field")
    };
    let Wired::Capture { capture } = &boundary.what else {
        panic!("capture")
    };
    assert!(matches!(
        capture.inputs[0].from,
        Ok(Operand::Temp { name: Temp(0) })
    ));
    let [
        Step::Wire(Wire {
            what: Wired::Lifted { lifted },
            gives: Some(Output::Returned(_)),
            ..
        }),
    ] = capture.child.body[0].steps.as_slice()
    else {
        panic!("lifted child")
    };
    assert!(matches!(
        lifted.call.inputs[0].from,
        Ok(Operand::Input { index: 0 })
    ));
    assert!(matches!(
        field.what,
        Wired::Captured {
            capture: Operand::Temp { name: Temp(1) },
            error: false
        }
    ));
}

/// ERR-7, ERR-17.3, ERR-17.7: a captured call is at the name it calls, on
/// whichever line that is, and the boundary is where `capture` is. A node's
/// call and a lifted one are alike.
#[test]
fn a_captured_call_is_at_the_name_it_calls() {
    let source = r#"module m
errors { "order.floor", "order.price" }
fn clipped(price: f64, floor: f64) -> f64
    expect floor >= 0.0 raises "order.floor"
    expect price >= 0.0 raises "order.price"
{
    when modified(price) { return price }
}
const fn halved(price: f64) -> f64 => price / 2.0
fn node(price: f64, floor: f64) -> f64 => capture(
    clipped, price, floor).value
fn lifted(price: f64) -> f64 => capture(
    halved, price).value
"#;
    let program = program(&[("m.hgl", source)]);
    for (graph, callable, line, given) in [("node", "clipped", 11, 2), ("lifted", "halved", 13, 1)]
    {
        let steps = steps(&program, graph);
        let Step::Wire(boundary) = &steps[0] else {
            panic!("the boundary")
        };
        let Wired::Capture { capture } = &boundary.what else {
            panic!("capture")
        };
        assert_eq!(program.line_of(boundary.at), Some(line - 1));
        let whole = program.slice(boundary.at).unwrap();
        assert!(whole.starts_with("capture("), "{whole}");
        let [statement] = capture.child.body.as_slice() else {
            panic!("one statement")
        };
        let [Step::Wire(call)] = statement.steps.as_slice() else {
            panic!("one call")
        };
        for at in [capture.at, statement.at, call.at] {
            assert_eq!(program.slice(at), Some(callable));
            assert_eq!(program.line_of(at), Some(line));
        }
        let made = match &call.what {
            Wired::Call { call } => &**call,
            Wired::Lifted { lifted } => {
                assert_eq!(program.slice(lifted.at), Some(callable));
                &lifted.call
            }
            _ => panic!("a call"),
        };
        // SVC-13: the place that its typed call has.
        assert_eq!(made.site, boundary.at);
        assert_eq!(made.inputs.len(), given);
        for (position, input) in made.inputs.iter().enumerate() {
            assert!(
                matches!(input.from, Ok(Operand::Input { index }) if index == position),
                "{:?}",
                input.from
            );
        }
    }
}

/// ERR-7, FN-3: what the parent evaluates for a captured graph is its
/// configuration.
#[test]
fn a_captured_graph_takes_its_configuration() {
    let program = program(&[("m.hgl", LIFTING)]);
    let run = steps(&program, "guarded");
    let Step::Wire(Wire {
        what: Wired::Capture { capture },
        ..
    }) = &run[0]
    else {
        panic!("boundary")
    };
    assert_eq!(capture.child.captures.configured, [1]);
}

/// ERR-7, FN-14, FN-17: an anonymous function has no declaration. What it
/// captures crosses the boundary after the written argument, a connection
/// as one and an ordinary value as a configuration (#2461).
#[test]
fn a_captured_anonymous_function_takes_its_captures() {
    use crate::wire::CaptureSource;
    let program = program(&[(
        "m.hgl",
        "module m\n\
         fn node(n: i64) -> i64 { when { return n } }\n\
         fn guarded(step: fn(i64) -> i64, n: i64) -> i64? => capture(step, n).value\n\
         fn given(n: i64, by: i64, const k: i64) -> i64? => guarded(fn(x) => node(x) + by + k, n)\n",
    )]);
    let instances = crate::tests::typed(
        &program,
        crate::instances::CallableLimits {
            size: 128,
            total: usize::MAX,
            depth: 16,
            growth: 16,
        },
    );
    let instance = (0..)
        .map_while(|index| instances.at(index))
        .find(|instance| {
            let (module, declaration) = instance.key().declaration;
            program.modules[module].declarations[declaration].name == "guarded"
        })
        .expect("`guarded` for the anonymous function");
    let body = &instance.body;
    let parameters = &instance.signature.parameters;
    let readers = crate::wire::readers::Collector::default();
    let bound: Vec<_> = (0..parameters.len()).collect();
    let site = crate::selection::Site {
        program: &program,
        instances: &instances,
        locals: &body.locals,
        statements: &body.statements,
        hoisted: &[],
        bound: &bound,
        is_connection: &|local| parameters.get(local).is_some_and(|one| !one.constant),
        readers: &readers,
        unrolled: false,
        result: instance.signature.result.as_ref(),
        passes: crate::tests::PASSES,
    };
    let run = crate::tests::value(&site, returned(body)).unwrap();
    let Step::Wire(Wire {
        what: Wired::Capture { capture },
        ..
    }) = &run.steps[0]
    else {
        panic!("boundary")
    };
    assert!(capture.origin.is_none());
    assert!(matches!(
        capture.inputs.as_slice(),
        [written, by, k]
            if matches!(written.source, CaptureSource::Connection)
                && matches!(by.source, CaptureSource::Connection)
                && matches!(&k.source, CaptureSource::Configuration(name) if name == "k")
    ));
    assert!(capture.inputs.iter().all(|input| input.from.is_ok()));
    assert_eq!(capture.child.captures.configured, [2]);
    let [
        Step::Wire(Wire {
            what: Wired::Call { call },
            ..
        }),
    ] = capture.child.body[0].steps.as_slice()
    else {
        panic!("the call inside")
    };
    for (index, input) in call.inputs.iter().enumerate() {
        assert!(matches!(input.from, Ok(Operand::Input { index: given }) if given == index));
    }
}

/// GEN-6d, FN-17, ERR-15: the node produces the payload. Its success
/// tag must precede the contextual read requested by the wrapper.
#[test]
fn a_node_callback_reads_the_promised_result_after_tagging() {
    use crate::wire::ReadKind;

    let source = "module m
operator parse_entry<T>(x: T) -> result<i64, error>
impl fn parse_entry(x: i64) -> i64 { when { return -x } }
fn required_value(x: i64, decode: fn(i64) -> result<i64, error>) -> i64 => decode(x)
fn optional_value(x: i64, decode: fn(i64) -> result<i64, error>) -> i64? => decode(x)
fn plain(x: i64) -> i64 => required_value(x, parse_entry)
fn nullable(x: i64) -> i64? => optional_value(x, parse_entry)";
    let program = program(&[("m.hgl", source)]);
    for name in ["plain", "nullable"] {
        let at = At::new(&program, name, 0);
        let instance = crate::tests::returned_instance(&program, &at.instances, at.body);
        let site = crate::selection::Site {
            locals: &instance.body.locals,
            statements: &instance.body.statements,
            result: instance.signature.result.as_ref(),
            ..at.site(false, true)
        };
        let run = crate::tests::value(&site, returned(&instance.body)).unwrap();
        let reads: Vec<_> = run
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Wire(Wire {
                    what: Wired::Read { reads, .. },
                    ..
                }) => Some(reads[0].kind),
                _ => None,
            })
            .collect();
        let [ReadKind::Tagged, read] = reads.as_slice() else {
            panic!("{name}: expected a success tag followed by a read, got {reads:?}")
        };
        if name == "plain" {
            assert!(matches!(read, ReadKind::Raised(_)));
        } else {
            assert_eq!(*read, ReadKind::OrNull);
        }
    }
}

/// FN-3, ERR-15: a lifted call taken as a nullable evaluates the whole result,
/// as the call taken whole does. Only the form it publishes differs, so the
/// two have one identity.
#[test]
fn a_lifted_result_is_evaluated_whole_in_both_forms() {
    let source = "module m
const fn attempt(n: i64) -> result<i64, error> => ok(n)
fn whole(n: i64) -> result<i64, error> => attempt(n)
fn nullable(n: i64) -> i64? => attempt(n)
";
    let program = program(&[("m.hgl", source)]);
    for (name, reads) in [("whole", 0), ("nullable", 1)] {
        let run = steps(&program, name);
        let lifted = lifted(&run);
        assert!(
            matches!(lifted.result, Some(Type::Result { .. })),
            "{name}: {:?}",
            lifted.result
        );
        assert_eq!(lifted.call.publishes.len(), reads, "{name}");
        assert!(
            (lifted.call.publishes.iter()).all(|read| read.kind == wire::ReadKind::OrNull),
            "{name}"
        );
        let [
            hgl_analyser::hir::Stmt::Return {
                value: Some(value), ..
            },
        ] = lifted.body.statements.as_slice()
        else {
            panic!("{name} returns the call")
        };
        assert!(
            matches!(value.kind, hgl_analyser::hir::ExprKind::Call { .. }),
            "{name}"
        );
    }
}

/// FN-3, ERR-15: a node given a saved result as its nullable is the node
/// itself, after a read of its own, as where the call gives the nullable. A
/// read that can fail stays at the consumer, also beside such a one.
#[test]
fn a_saved_result_taken_as_a_nullable_is_read_before_its_consumer() {
    use crate::wire::ReadKind;
    let source = "module m
fn tell(p: i64?) -> i64 { when { return 1 } }
fn both(p: i64?, n: i64) -> i64 { when { return n } }
fn nullable(r: result<i64, error>) -> i64 => tell(r)
fn mixed(r: result<i64, error>, n: i64?) -> i64 => both(r, n)
";
    let program = program(&[("m.hgl", source)]);
    for (name, variant) in [("nullable", false), ("mixed", true)] {
        let run = steps(&program, name);
        let [
            Step::Wire(Wire {
                what: Wired::Read { reads, .. },
                ..
            }),
            Step::Wire(Wire {
                what: Wired::Call { call },
                ..
            }),
        ] = run.as_slice()
        else {
            panic!("{name}: a read, then its consumer")
        };
        assert!(
            matches!(reads.as_slice(), [read] if read.kind == ReadKind::OrNull),
            "{name}"
        );
        assert_eq!(call.variant.is_some(), variant, "{name}");
        assert!(call.inputs[0].reads.is_empty(), "{name}");
        assert_eq!(
            call.inputs.last().unwrap().reads.is_empty(),
            !variant,
            "{name}"
        );
    }
}

/// ERR-12, ERR-15: a read belongs to the producer, its consumer or a
/// separate node. A graph inside ERR-7 reads on the child side.
#[test]
fn contextual_reads_are_placed_once() {
    use crate::wire::ReadKind;
    let program = program(&[("m.hgl", LIFTING)]);
    for name in ["consume", "require"] {
        let run = steps(&program, name);
        let [Step::Wire(wire)] = run.as_slice() else {
            panic!("{name} needs just a consumer")
        };
        let call = match &wire.what {
            Wired::Call { call } if name == "consume" => {
                assert!(call.variant.is_some());
                call.as_ref()
            }
            Wired::Lifted { lifted } if name == "require" => &lifted.call,
            _ => panic!("consumer"),
        };
        assert!(wire::watches_failure(&call.inputs[0].reads).is_some());
        assert!(call.publishes.is_empty());
    }
    for name in ["produce", "publish"] {
        let run = steps(&program, name);
        let [Step::Wire(wire)] = run.as_slice() else {
            panic!("{name} needs just a producer")
        };
        let call = match &wire.what {
            Wired::Call { call } => call.as_ref(),
            Wired::Lifted { lifted } => &lifted.call,
            _ => panic!("producer"),
        };
        assert!(matches!(
            call.publishes.as_slice(),
            [wire::Read {
                kind: ReadKind::Raised(_),
                ..
            }]
        ));
    }
    let run = steps(&program, "bounded");
    let Step::Wire(Wire {
        what: Wired::Capture { capture },
        ..
    }) = &run[0]
    else {
        panic!("boundary")
    };
    assert!(matches!(
        capture.child.body[0].steps.as_slice(),
        [
            Step::Wire(Wire {
                what: Wired::Read {
                    of: Ok(Operand::Input { index: 0 }),
                    ..
                },
                ..
            }),
            Step::Wire(Wire {
                what: Wired::Call { .. },
                ..
            })
        ]
    ));
    for (name, count) in [("direct", 1), ("member", 3)] {
        let run = steps(&program, name);
        let [
            Step::Wire(Wire {
                what: Wired::Read { reads, .. },
                ..
            }),
        ] = run.as_slice()
        else {
            panic!("{name} needs a separate reader")
        };
        assert_eq!(reads.len(), count);
    }
    specialized_contextual_reads(&program);
}

/// ERR-12, GEN-13, UNIT-13: each specialization retains the watch at
/// the consumer, including a NaN nested in the connection's producer.
fn specialized_contextual_reads(program: &hgl_analyser::Program) {
    use hgl_analyser::hir::{ExprKind, Raise, Value};

    let at = At::new(program, "consume", 0);
    let [(finite_at, finite), (nan_at, nan)] =
        [("finite", false), ("nan", true)].map(|(name, nan)| {
            let root = returned(crate::tests::body(program, "m", name));
            let ExprKind::Call {
                callee, arguments, ..
            } = &root.kind
            else {
                panic!("{name} calls wrap");
            };
            let instance = at.instances.find_call(program, callee, arguments).unwrap();
            let value = returned(&instance.body);
            let mut tags = Vec::new();
            value.walk(&mut |part| {
                if let ExprKind::Literal(Value::Float(tag)) = part.kind {
                    tags.push(tag);
                }
            });
            let [tag] = tags.as_slice() else {
                panic!("{name}: one substituted tag");
            };
            if nan {
                assert!(tag.is_nan());
            } else {
                assert_eq!(*tag, 1.0);
            }
            let site = crate::selection::Site {
                locals: &instance.body.locals,
                statements: &instance.body.statements,
                result: instance.signature.result.as_ref(),
                ..at.site(false, true)
            };
            let run = crate::tests::value(&site, value).unwrap();
            assert_eq!(run.steps.len(), 2, "{name}: just tagged and consumer");
            let [
                Step::Wire(Wire {
                    what: Wired::Call { call: tagged },
                    gives: Some(Output::Value { name: temp, .. }),
                    ..
                }),
                Step::Wire(Wire {
                    what: Wired::Call { call: consumer },
                    ..
                }),
            ] = run.steps.as_slice()
            else {
                panic!("{name}: tagged followed directly by consumer");
            };
            let (module, declaration) = tagged.callee.declaration().unwrap();
            assert_eq!(
                program.modules[module].declarations[declaration].name,
                "tagged"
            );
            let variant = consumer.variant.expect("collected consumer variant");
            let [input] = consumer.inputs.as_slice() else {
                panic!("{name}: one consumer input");
            };
            assert!(matches!(input.from, Ok(Operand::Temp { name }) if name == *temp));
            let [read] = input.reads.as_slice() else {
                panic!("{name}: one consumer read");
            };
            assert_eq!(read.kind, wire::ReadKind::NullRead(Raise::Reader));
            assert_eq!(
                wire::watches_failure(&input.reads),
                Some(input.reads.as_slice())
            );
            ((read.at, read.input_at), variant)
        });
    assert_eq!(finite_at, nan_at);
    assert_ne!(finite, nan);
}
mod mapping;

mod comprehension;

/// FN-11, UNIT-8: an input "whose value contract admits null" is asked of
/// the type the call gives the parameter. `T` is an `i64?` in both calls,
/// so an absent input is its null and the node is not held for it; `T` as
/// an `i64` is waited for (#2322).
#[test]
fn a_generic_input_given_a_nullable_type_admits_null() {
    const SOURCE: &str = r#"module m
const fn keep<T>(a: i64, b: T) -> i64 => a
operator tell<T>(a: i64, b: T) -> i64
impl const fn tell<T>(a: i64, b: T) -> i64 => a
fn inferred(x: i64, y: i64?) -> i64 => keep(x, y)
fn written(x: i64, y: i64) -> i64 => keep<i64?>(x, y)
fn candidate(x: i64, y: i64?) -> i64 => tell(x, y)
fn plain(x: i64, y: i64) -> i64 => keep(x, y)
"#;
    let program = program(&[("m.hgl", SOURCE)]);
    for (name, admits) in [
        ("inferred", true),
        ("written", true),
        ("candidate", true),
        ("plain", false),
    ] {
        let run = steps(&program, name);
        let Some(Step::Wire(Wire {
            what: Wired::Lifted { lifted },
            ..
        })) = run.last()
        else {
            panic!("{name} is lifted")
        };
        let fallback = |at: usize| lifted.admits[at].as_ref().unwrap().fallback.is_some();
        assert!(!fallback(0), "{name}");
        assert_eq!(fallback(1), admits, "{name}");
    }
}

/// FN-3, TYPE-9, hgl-compiler#2374: an ordinary struct given to an
/// `atomic<S>?` input is the constant of an `atomic<S>`, and no structural S.
#[test]
fn a_constant_given_to_a_nullable_atomic_is_an_atomic_constant() {
    let program = program(&[(
        "m.hgl",
        "module m\n\
         struct S { a: i64 }\n\
         fn take(q: atomic<S>?) -> i64 { when valid(q) { return q.a } }\n\
         fn give() -> i64 => take(S(a: 1))\n",
    )]);
    let at = At::new(&program, "give", 0);
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    let constant = run.steps.iter().find_map(|step| match step {
        Step::Wire(Wire {
            what: Wired::Constant { ty, .. },
            ..
        }) => Some(ty),
        _ => None,
    });
    assert!(matches!(constant, Some(Type::Atomic(_))), "{constant:?}");
}

/// TYPE-3, TYPE-9, hgl-compiler#2778: a connection of `atomic<Round>` given
/// where `atomic<Shape>` is expected emits a `Wired::View` converting each
/// whole publication, in calls, returns, locals, branches and held inputs.
#[test]
fn atomic_child_connection_widens_to_abstract_parent() {
    let program = program(&[(
        "m.hgl",
        "module m\n\
         abstract struct Shape { name: str }\n\
         struct Round : Shape { radius: f64 }\n\
         fn names(shape: atomic<Shape>) -> str { when { return shape.name } }\n\
         fn direct(r: atomic<Round>) -> str => names(r)\n\
         fn returned(r: atomic<Round>) -> atomic<Shape> => r\n\
         fn held(r: atomic<Round>) -> str => names(r)\n",
    )]);
    let run = steps(&program, "direct");
    let widened = run.iter().any(|step| {
        matches!(
            step,
            Step::Wire(Wire {
                what: Wired::View {
                    ty: Type::Atomic(inner),
                    ..
                },
                ..
            }) if matches!(&**inner, Type::Named { name, .. } if name == "Shape")
        )
    });
    assert!(widened, "direct expected atomic parent view: {run:#?}");
    let returned_at = At::new(&program, "returned", 0);
    let returned_wire = last(&returned_at, 0);
    assert!(
        matches!(
            returned_wire.what,
            Wired::View {
                of: Ok(Operand::Local { local }),
                ty: Type::Atomic(ref inner),
            } if local == returned_at.local("r")
                && matches!(&**inner, Type::Named { name, .. } if name == "Shape")
        ),
        "returned expected atomic parent view: {returned_wire:#?}"
    );
    let at = At::new(&program, "held", 0);
    let run = wire::held_call(
        &at.site(false, true),
        returned(at.body),
        Held {
            given: &[0],
            ..Held::default()
        },
    )
    .unwrap();
    assert!(
        matches!(
            run.steps.first(),
            Some(Step::Wire(Wire {
                what: Wired::View {
                    of: Ok(Operand::Input { index: 0 }),
                    ty: Type::Atomic(inner),
                },
                ..
            })) if matches!(&**inner, Type::Named { name, .. } if name == "Shape")
        ),
        "{run:#?}"
    );
}

/// EXPR-34.9: the cast of a plain connection retains its input. The cast
/// of an atomic input instead asks for a new whole value on every tick.
#[test]
fn struct_cast_distinguishes_a_graph_leaf_from_an_atomic_publication() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn plain(shape: Shape) -> Round? => shape as Round
fn atomic_input(shape: atomic<Shape>) -> atomic<Round?> => shape as Round
"#,
    )]);
    for (name, expected) in [
        ("plain", wire::StructOp::Cast),
        ("atomic_input", wire::StructOp::LiftedCast),
    ] {
        let run = steps(&program, name);
        assert!(
            matches!(run.as_slice(), [Step::Wire(Wire {
            what: Wired::Struct {
                of: Ok(Operand::Local { local: 0 }),
                ty: Type::Named { name, .. },
                operation,
            }, ..
        })] if *operation == expected && name == "Round"),
            "{run:#?}"
        );
    }
}

/// TIME-9a.1–2, EXPR-34.9: apply the operations actually lowered
/// for graph and node calls, a temporal choice, a write and a cast.
#[test]
fn graph_calls_keep_the_leaf_and_node_calls_expose_the_declaration() {
    use crate::wire::shape::{Shape, UnknownStruct};
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
fn by_graph(shape: Shape) -> Shape => shape
fn by_node(shape: Shape) -> Shape { when { return shape } }
const fn title(shape: Shape) -> str => shape.name
fn lifted(shape: Shape) -> str => title(shape)
fn counted(book: dict<str, Shape>) -> i64 => len(book)
fn passed(round: Round) -> Round? => by_graph(round) as Round
fn other(square: Square) -> Round? => by_graph(square) as Round
fn lost(round: Round) -> Round? => by_node(round) as Round
fn mixed(side: bool, round: Round, square: Square) -> Shape =>
    if side { round } else { square }
fn moved(key: str, round: Round, square: Square) -> Shape {
    var book: dict<str, Shape> = {"x": round}
    book[key] = square
    return book["x"]
}
"#,
    )]);
    let input = |name| &crate::tests::signature(&program, "m", name).parameters[0].ty;
    let declared = input("by_graph");
    let round = Shape::Struct(input("passed"));
    let square = Shape::Struct(input("other"));
    for (name, source, expected) in [
        ("passed", round, Ok(round)),
        ("other", square, Ok(Shape::Null)),
        ("lost", round, Err(UnknownStruct)),
    ] {
        let run = steps(&program, name);
        let [Step::Wire(call), Step::Wire(cast)] = run.as_slice() else {
            panic!("expected a call followed by a cast: {run:#?}")
        };
        let held = call.what.output_shape(&program, declared, source).unwrap();
        assert_eq!(
            cast.what.output_shape(&program, input("passed"), held),
            expected
        );
    }
    let at = At::new(&program, "mixed", 0);
    let run = at.lower(0);
    let Some(choice) = run.steps.iter().find_map(|step| match step {
        Step::Selection(choice) => Some(choice),
        _ => None,
    }) else {
        panic!("expected a temporal selection: {run:#?}")
    };
    let selected = |other| choice.output_shape(0, &at.body.locals, [round, other]);
    assert_eq!(selected(round), round);
    assert_eq!(selected(Shape::Null), round);
    assert_eq!(selected(square).concrete(&program), Err(UnknownStruct));
    let lifted = last(&At::new(&program, "lifted", 0), 0);
    let Wired::Lifted { lifted } = lifted.what else {
        panic!("expected a lifted call")
    };
    let argument = lifted.admits[0].as_ref().unwrap();
    assert_eq!(
        argument.admission(&program, [round]),
        Ok(wire::shape::Admission::Whole)
    );
    assert_eq!(
        argument.admission(&program, [selected(square)]),
        Err(UnknownStruct)
    );
    let counted = last(&At::new(&program, "counted", 0), 0);
    let Wired::Lifted { lifted } = counted.what else {
        panic!("expected lifted len")
    };
    let book = lifted.admits[0].as_ref().unwrap();
    assert_eq!(
        book.admission(&program, [round, square]),
        Ok(wire::shape::Admission::Whole)
    );
    assert_eq!(
        book.admission(&program, [selected(square)]),
        Ok(wire::shape::Admission::Structure)
    );
    let place = replacement(last(&At::new(&program, "moved", 1), 1));
    let held = place
        .member
        .written_shape(declared, 0, false, round, square);
    assert_eq!(held.cast(&program, input("passed")), Err(UnknownStruct));
    let read = last(&At::new(&program, "moved", 2), 2);
    let Wired::Child { by, .. } = read.what else {
        panic!("expected a child")
    };
    assert_eq!(by.shape(declared, 0, held, [square]), held);
}

/// EXPR-34.8, EXPR-34.9: a test of a plain connection, and of a cast of one,
/// is an ordinary `bool`. Its value code wires what it asks and ends in the
/// question, and holds no other connection.
#[test]
fn a_question_of_a_plain_connection_wires_what_it_asks() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn same(shape: Shape) -> Shape => shape
fn tested(shape: Shape) -> i64 {
    if same(shape) is Round { return 1 }
    return 0
}
fn cast(shape: Shape) -> i64 {
    if (shape as Round) == null { return 1 }
    return 0
}
fn lifted(shape: atomic<Shape>) -> bool => shape is Round
"#,
    )]);
    for (name, operation) in [
        ("tested", wire::StructOp::Test),
        ("cast", wire::StructOp::Presence(false)),
    ] {
        let at = At::new(&program, name, 0);
        let run = at.lower(0);
        let [Step::Choice(choice)] = run.steps.as_slice() else {
            panic!("a wiring-time `if`: {run:#?}")
        };
        let [inside] = choice.on.inside.as_slice() else {
            panic!("one question: {choice:#?}")
        };
        let [statement] = inside.body.as_slice() else {
            panic!("one statement: {inside:#?}")
        };
        // The producer of what is asked, and the question.
        assert!(
            matches!(statement.steps.as_slice(), [Step::Wire(_), Step::Wire(Wire {
                what: Wired::Struct {
                    of: Ok(Operand::Temp { .. }),
                    ty: Type::Named { name, .. },
                    operation: asked,
                },
                gives: None,
                ..
            })] if *asked == operation && name == "Round"),
            "{statement:#?}"
        );
    }
    // A test of any other connection gives a connection.
    assert!(matches!(
        steps(&program, "lifted").as_slice(),
        [Step::Wire(Wire {
            what: Wired::Struct {
                operation: wire::StructOp::LiftedTest,
                ..
            },
            gives: Some(_),
            ..
        })]
    ));
}

/// TYPE-9, EXPR-34.9: erasing the atomic around a scalar nullable
/// leaves the cast a per-tick operation.
#[test]
fn a_normalized_scalar_cast_is_still_lifted() {
    let program = program(&[("m.hgl", "module m\nfn same(x: i64) -> i64? => x as i64\n")]);
    let run = steps(&program, "same");
    assert!(
        matches!(
            run.as_slice(),
            [Step::Wire(Wire {
                what: Wired::Struct {
                    operation: wire::StructOp::LiftedCast,
                    ..
                },
                ..
            })]
        ),
        "{run:#?}"
    );
}

fn replacement(updated: Wire) -> wire::Replacement {
    let Wired::Made { parts, .. } = updated.what else {
        panic!("expected a write")
    };
    let wire::Parts::Replaced {
        place: Ok(place), ..
    } = *parts
    else {
        panic!("expected a retained path")
    };
    place
}

/// TIME-9a.1, GEN-21a, EXPR-34.9: a growing and a fixed list can have
/// the same two entries. Only the fixed list has one source at -1.
#[test]
fn the_declared_list_shape_decides_which_sources_reach_a_negative_index() {
    use crate::wire::shape::{Shape, UnknownStruct};
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
fn moved_end(round: Round, square: Square) -> Shape {
    var xs: list<Shape> = [round, square]
    xs[-1] = square
    return xs[-1]
}
fn fixed_end(round: Round, square: Square) -> Shape {
    var xs: list<Shape, 2> = [round, square]
    xs[-1] = square
    return xs[-1]
}
"#,
    )]);
    for (name, moving) in [("moved_end", true), ("fixed_end", false)] {
        let signature = crate::tests::signature(&program, "m", name);
        let declared = signature.result.as_ref().unwrap();
        let target = &signature.parameters[0].ty;
        let round = Shape::Struct(target);
        let square = Shape::Struct(&signature.parameters[1].ty);
        let place = replacement(last(&At::new(&program, name, 1), 1));
        // The first position can also receive the square after growth
        // changes which position is last (GEN-21g).
        let first = place
            .member
            .written_shape(declared, -1, false, round, square);
        assert_eq!(
            first,
            if moving {
                Shape::Struct(declared)
            } else {
                round
            }
        );
        let last_part = place
            .member
            .written_shape(declared, -1, true, square, square);
        assert_eq!(last_part, square);
        let read = last(&At::new(&program, name, 2), 2);
        let Wired::Child { by, .. } = read.what else {
            panic!("expected a child")
        };
        let selected = by.shape(declared, -1, last_part, [first, last_part]);
        assert_eq!(
            selected.cast(&program, target),
            if moving {
                Err(UnknownStruct)
            } else {
                Ok(Shape::Null)
            },
            "{name}"
        );
    }
}

/// EXPR-6, ERR-12: the guard owns the read even inside an argument,
/// a projection, a conditional arm or the statements of a block.
#[test]
fn nested_payload_reads_select_a_child_graph() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
const fn positive(p: tuple<i64, i64>) -> bool => p[0] > 0
fn field(q: Quote?) -> bool => q != null && q.bid > 3
fn alias_bid(q: Quote?) -> bool => q != null && ({
    let current = q
    current.bid > 3
})
fn alias_number(x: i64?) -> bool => x != null && ({
    let current = x
    current > 3
})
fn block_base(q: Quote?) -> bool => q != null && ({ q }).bid > 3
fn chosen_base(c: bool, q: Quote?, r: Quote?) -> bool =>
    q != null && (if c { r } else { q }).bid > 3
fn negated(q: Quote?) -> bool => !(q == null) && q.bid > 3
fn reversed(q: Quote?) -> bool => !(q != null) || q.bid > 3
fn pair(x: i64?) -> bool => x != null && positive((x, 1))
fn arm(c: bool, x: i64?) -> bool => x == null || (if c { x > 3 } else { false })
fn inside(x: i64?) -> bool => x != null && ({
    let greater = x > 3
    greater
})
"#,
    )]);
    for name in [
        "field",
        "pair",
        "arm",
        "inside",
        "alias_bid",
        "alias_number",
        "block_base",
        "chosen_base",
        "negated",
        "reversed",
    ] {
        let at = At::new(&program, name, 0);
        let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        assert!(
            matches!(run.steps.last(), Some(Step::Selection(_))),
            "{name}"
        );
    }
}

/// EXPR-3, ERR-12, CTRL-10: a let can bind a block or a conditional. Its
/// reads are guarded when every connection it can come from is tested.
#[test]
fn a_let_is_guarded_when_all_its_sources_are_tested() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
fn block(q: Quote?) -> bool => q != null && ({
    let current = { q }
    current.bid > 3
})
fn inner_let(q: Quote?) -> bool => q == null || ({
    let current = {
        let inner = q
        inner
    }
    current.bid > 3
})
fn projected(q: Quote?) -> bool => q != null && ({
    let inner = q
    inner
}).bid > 3
fn both(c: bool, a: Quote?, b: Quote?) -> bool => a != null && b != null && ({
    let current = if c { a } else { b }
    current.bid > 3
})
fn one(c: bool, a: Quote?, b: Quote?) -> bool => a != null && ({
    let current = if c { a } else { b }
    current.bid > 3
})
fn absent(c: bool, a: Quote?) -> bool => a != null && ({
    let current = if c { a } else { null }
    current.bid > 3
})
"#,
    )]);
    for (name, guarded) in [
        ("block", true),
        ("inner_let", true),
        ("projected", true),
        ("both", true),
        ("one", false),
        ("absent", false),
    ] {
        let at = At::new(&program, name, 0);
        let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        assert_eq!(
            matches!(run.steps.last(), Some(Step::Selection(_))),
            guarded,
            "{name}"
        );
    }
}

/// EXPR-6, CTRL-14: a selected operand cannot own an assignment.
#[test]
fn a_guarded_operand_that_rebinds_is_refused() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn change(c: i64, x: i64?) -> bool {
    var y = c
    return x != null && ({
        y = x + 1
        y > 3
    })
}
"#,
    )]);
    let at = At::new(&program, "change", 1);
    let error = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap_err();
    assert_eq!(error.reason, &crate::reasons::GUARDED_ASSIGNMENT);
}

/// ERR-12, EXPR-6: even without an intervening assignment, testing a
/// var supplies no proof. The lifted operator keeps the contextual read.
#[test]
fn a_var_is_not_a_presence_guard() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn above(a: i64?) -> bool {
    var x: i64? = a
    return x != null && x > 3
}
"#,
    )]);
    let at = At::new(&program, "above", 1);
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    assert!(
        !run.steps
            .iter()
            .any(|step| matches!(step, Step::Selection(_)))
    );
    assert!(matches!(
        run.steps.last(),
        Some(Step::Wire(Wire {
            what: Wired::Lifted { .. },
            ..
        }))
    ));
}

/// EXPR-6, ERR-12, FN-15. A by-value argument leaves the entire
/// continuation, including independent calls, inside the presence branch.
#[test]
fn anonymous_value_arguments_keep_the_guard() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
fn sibling(c: i64, x: i64?) -> bool {
    var y = c
    return x != null && (fn(b: i64) -> bool => 10 // b > 0)(y) && x > 3
}
fn sibling_bid(c: i64, q: Quote?) -> bool {
    var y = c
    return q != null && (fn(b: i64) -> bool => 10 // b > 0)(y) && q.bid > 3
}
fn guarded_direct(c: i64, x: i64?) -> bool {
    var y = c
    return x != null && (fn(a: i64, b: i64) -> bool => a > b)(x, y)
}
fn guarded_bid(c: i64, q: Quote?) -> bool {
    var y = c
    return q != null && (fn(a: i64, b: i64) -> bool => a > b)(q.bid, y)
}
"#,
    )]);
    for name in ["sibling", "sibling_bid", "guarded_direct", "guarded_bid"] {
        let at = At::new(&program, name, 1);
        let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        assert!(
            matches!(run.steps.last(), Some(Step::Selection(_))),
            "{name}"
        );
    }
}
