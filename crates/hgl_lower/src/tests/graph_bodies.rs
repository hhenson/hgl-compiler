//! The body of each graph, whole (`body`, #1657).

use hgl_analyser::hir::Callee;
use hgl_diagnostics::Diagnostics;

use super::{PASSES, body, declaration, program};
use crate::Lowered;
use crate::body::Lowering;
use crate::instances::CallableLimits;
use crate::reasons;
use crate::selection::{Output, Step};
use crate::services::BodyId;
use crate::wire::Wired;

mod omitted;

const SOURCE: &str = r"module m
struct Pair {
    a: f64
    b: f64
}
fn looped(p: f64, q: bool, const n: i64) -> f64 {
    for i in 0..<3 { if q { return p } }
    return 0.0
}
fn ordinary(p: f64, q: bool, const xs: list<i64, 0>) -> f64 {
    for i in xs { if q { return p } }
    return 0.0
}
fn placed(p: f64) -> f64 {
    var pair: Pair? = Pair(a: p, b: p)
    pair.a = p
    return p
}
fn called(p: f64, xs: list<f64, 2>, f: fn(f64) -> f64) -> f64 => f(p)
fn given(p: f64, xs: list<f64, 2>) -> f64 => called(p, xs, fn(x: f64) => x)
fn generic<T>(x: T) -> T => x
fn node(x: f64) -> f64 {
    when { return x }
}
";

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    total: usize::MAX,
    depth: 16,
    growth: 16,
};

fn graph<'a>(lowered: &'a Lowered, name: &str) -> Option<&'a Lowering> {
    let modules = &lowered.program.modules;
    let module = modules.iter().position(|unit| unit.path == "m");
    let module = module.expect("module m");
    let id = (module, declaration(&modules[module], name));
    lowered.graphs.body(BodyId::Declared(id))
}

/// CTRL-5: the root takes its parameters and gives its result, and the
/// passes of a loop that returns are written out where the target's budget
/// admits them, with locals of their own.
#[test]
fn a_graph_is_lowered_whole_within_the_pass_budget() {
    let program = program(&[("m.hgl", SOURCE)]);
    let lower = |passes| crate::lower(&program, LIMITS, passes, &mut Diagnostics::new());
    let written = body(&program, "m", "looped");
    let lowered = lower(3);
    let looped = graph(&lowered, "looped").expect("a graph");
    let looped = looped.as_ref().expect("three passes");
    // CTRL-5, FN-16: forwarding sees the very same expanded body.
    assert!(std::ptr::eq(
        lowered.instances.expansions.borrow().get(written),
        looped.body(written)
    ));
    assert!(looped.body(written).locals.len() > written.locals.len());
    assert_eq!(looped.graph.captures.inputs, [0, 1]);
    assert_eq!(looped.graph.captures.configured, [2]);
    assert!(matches!(
        looped.graph.gives.as_slice(),
        [Output::Returned(_)]
    ));
    assert!(looped.graph.body.last().expect("a selection").ends);
    // CTRL-15, TYPE-10: an ordinary collection is outside position expansion.
    let ordinary = body(&program, "m", "ordinary");
    assert_eq!(
        lowered.instances.expansions.borrow().get(ordinary),
        ordinary
    );
    let lowered = lower(2);
    let refused = graph(&lowered, "looped").expect("a graph").as_ref();
    let refused = refused.expect_err("two passes");
    assert_eq!(refused.reason, &reasons::PASS_EXPANSION_LIMIT);
    assert!(std::ptr::eq(
        lowered.instances.expansions.borrow().get(written),
        written
    ));
}

/// CTRL-5, GEN-13, UNIT-13: copies find the same expansion, but signed
/// zeros placed at the same location keep their own literal in the pass.
#[test]
fn expanded_instances_keep_float_identity() {
    let source = r"module m
fn tagged<const k: f64>(p: f64, q: bool) -> f64 {
    for i in 0..<1 {
        let _tag = k
        if q { return p }
    }
    return 0.0
}
fn positive(p: f64, q: bool) -> f64 => tagged<0.0>(p, q)
fn negative(p: f64, q: bool) -> f64 => tagged<-0.0>(p, q)
fn nan(p: f64, q: bool) -> f64 => tagged<0.0 / 0.0>(p, q)
";
    let program = program(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let tagged = declaration(&program.modules[module], "tagged");
    let instances = lowered.instances.declared(module, tagged);
    assert_eq!(instances.len(), 3);
    let expansions = lowered.instances.expansions.borrow();
    let mut found = Vec::new();
    for instance in instances {
        let id = BodyId::Instance(instance.position());
        let graph = lowered.graphs.body(id).unwrap().as_ref().unwrap();
        let expanded = graph.expanded.as_deref().unwrap();
        assert!(std::ptr::eq(
            expansions.get(&instance.body.clone()),
            expanded
        ));
        assert!(!found.iter().any(|&other| std::ptr::eq(other, expanded)));
        found.push(expanded);
    }
}

/// EXPR-3, GEN-21c: no part of a connection of a `T?` is rebound.
#[test]
fn a_place_in_a_nullable_connection_is_refused() {
    let program = program(&[("m.hgl", SOURCE)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let placed = graph(&lowered, "placed").expect("a graph");
    let placed = placed.as_ref().expect("no loop");
    let [Step::Refused { error, .. }] = placed.graph.body[1].steps.as_slice() else {
        panic!("a refusal, not {:?}", placed.graph.body[1])
    };
    assert_eq!(error.reason, &reasons::PLACE_ASSIGNMENT);
}

/// FN-17, GEN-2: an anonymous function's graph is its one call's. A generic
/// declaration has no graph but its instances', and a node has none.
#[test]
fn each_graph_has_one_place() {
    let program = program(&[("m.hgl", SOURCE)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    for name in ["generic", "node", "called"] {
        assert!(graph(&lowered, name).is_none(), "{name}");
    }
    let mut anonymous = 0;
    for (id, body) in lowered.graphs.bodies() {
        let BodyId::Instance(position) = id else {
            continue;
        };
        let (module, _) = lowered.instances.at(position).unwrap().key().declaration;
        if program.modules[module].path != "m" {
            continue;
        }
        for statement in &body.as_ref().expect("no loop").graph.body {
            for step in &statement.steps {
                if let Step::Wire(wire) = step
                    && let Wired::Call { call } = &wire.what
                {
                    assert!(matches!(call.callee, Callee::Anonymous(_)));
                    let graph = call.graph.as_deref().expect("the call's graph");
                    let graph = &graph.as_ref().expect("no loop").graph;
                    assert_eq!(graph.captures.inputs, [0]);
                    assert_eq!(graph.body.len(), 1);
                    anonymous += 1;
                }
            }
        }
    }
    assert_eq!(anonymous, 1);
}

/// FN-14, CTRL-7: a captured `let` is a parameter of an anonymous function's
/// graph, whatever the kind of its local, so a branch there takes it.
#[test]
fn a_branch_takes_a_let_that_its_anonymous_function_captures() {
    let source = r"module m
fn called(p: f64, xs: list<f64, 2>, f: fn(f64) -> f64) -> f64 => f(p)
fn offset(p: f64, xs: list<f64, 2>, c: bool, y: f64) -> f64 {
    let k = y + 1.0
    let low = 5.0
    return called(p, xs, fn(x: f64) => if c { x + low } else { x + k })
}
";
    let program = program(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let mut found = 0;
    for (_, body) in lowered.graphs.bodies() {
        let Ok(body) = body else { continue };
        for step in body
            .graph
            .body
            .iter()
            .flat_map(|statement| &statement.steps)
        {
            let Step::Wire(wire) = step else { continue };
            let Wired::Call { call } = &wire.what else {
                continue;
            };
            let Callee::Anonymous(function) = &call.callee else {
                continue;
            };
            let named = |name: &str| {
                let mut locals = function.body.locals.iter();
                locals.position(|local| local.name == name)
            };
            // A function of Core has neither name.
            let (Some(k), Some(low)) = (named("k"), named("low")) else {
                continue;
            };
            let graph = call.graph.as_deref().expect("the call's graph");
            let graph = &graph.as_ref().expect("no loop").graph;
            assert!(graph.captures.inputs.contains(&k));
            assert_eq!(graph.captures.configured, [low]);
            let mut steps = graph.body.iter().flat_map(|statement| &statement.steps);
            let selection = steps.find_map(|step| match step {
                Step::Selection(selection) => Some(selection),
                _ => None,
            });
            let captures = &selection.expect("the `if`").captures;
            assert!(captures.inputs.contains(&k));
            assert_eq!(captures.configured, [low]);
            found += 1;
        }
    }
    assert_eq!(found, 1);
}

/// ERR-12, END-4, CTRL-5 (#3733): the reader belongs to the consumer
/// even when expansion gives its operand a fresh local in each pass.
#[test]
fn returning_loops_keep_reads_at_the_consumer() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/selection/returning_readers.hgl");
    let program = program(&[("returning_readers.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = program.module_index("returning_readers").unwrap();
    let watch = declaration(&program.modules[module], "watch");
    let graphs = crate::print::graphs(&lowered, Some(module));
    let calls: Vec<_> = graphs
        .lines()
        .filter(|line| line.contains("call returning_readers.watch "))
        .collect();
    assert!(calls.len() >= 6, "{graphs}");
    for call in calls {
        assert!(
            call.contains("variant ") && call.contains("reads [NullRead(Reader)"),
            "{call}"
        );
    }
    // The two passes have distinct operands, even at the same source location.
    assert_eq!(lowered.nodes.declared((module, watch), None).len(), 1 + 6);
}

/// CTRL-5, CTRL-14 (#1571): each guard has two ways to continue. Three
/// guards add 1 + 2 + 4 copies of the remaining statements, without a loop.
#[test]
fn guarded_returns_budget_the_extra_continuations() {
    let source = r"module m
fn guarded(key: bool, other: bool) -> i64 {
    if key { if other { return 1 } }
    if key { if other { return 2 } }
    if key { if other { return 3 } }
    return 0
}
fn single(key: bool) -> i64 {
    if key { return 1 }
    if key { return 2 }
    return 0
}
fn nested(key: bool, other: bool) -> i64 {
    if key {
        if key { if other { return 1 } }
        if key { if other { return 2 } }
        return 3
    }
    return 0
}
";
    let program = program(&[("m.hgl", source)]);
    let lower = |budget| crate::lower(&program, LIMITS, budget, &mut Diagnostics::new());
    assert!(graph(&lower(7), "guarded").unwrap().is_ok());
    let lowered = lower(6);
    let error = graph(&lowered, "guarded").unwrap().as_ref().unwrap_err();
    assert_eq!(error.reason, &reasons::CONTINUATION_LIMIT);
    assert_eq!(
        error.at.span.start as usize,
        source.find("if key { if other { return 3").unwrap()
    );
    assert!(graph(&lower(0), "single").unwrap().is_ok());
    assert!(graph(&lower(2), "nested").unwrap().is_err());
    assert!(graph(&lower(3), "nested").unwrap().is_ok());
}

/// CTRL-5, CTRL-6, FN-3: a covered return wires once and leaves the
/// stateful call in the parent, even after many such switches (#4814).
#[test]
fn covered_returns_leave_one_parent_continuation() {
    let switch = "    switch b {\n        case true: {}\n        case false: {}\n        default: return x\n    }\n";
    let source = format!(
        "module m\nfn held(x: i64) -> i64 {{ when {{ return x }} }}\nfn pick(b: bool, x: i64) -> i64 {{\n{}    return held(x)\n}}\n",
        switch.repeat(20)
    );
    let program = program(&[("m.hgl", &source)]);
    let lowered = crate::lower(&program, LIMITS, 0, &mut Diagnostics::new());
    let body = &graph(&lowered, "pick")
        .unwrap()
        .as_ref()
        .unwrap()
        .graph
        .body;
    assert_eq!(body.len(), 21);
    for statement in &body[..20] {
        let Some(Step::Selection(selection)) = statement.steps.last() else {
            panic!("expected a temporal switch");
        };
        assert!(selection.gives.is_empty());
        assert!(selection.branches.last().unwrap().discarded.is_some());
    }
    assert!(
        body[20].steps.iter().any(
            |step| matches!(step, Step::Wire(wire) if matches!(wire.what, Wired::Call { .. }))
        )
    );
}

/// CTRL-5, FN-9: copies inside the wired default count even when its
/// exit cannot reach the continuation (#4814).
#[test]
fn covered_defaults_charge_their_own_nested_copies() {
    for (arm, tail) in [("return x", ""), ("{}", "return x")] {
        let source = format!(
            "module m
fn pick(b: bool, c: bool, x: i64) -> i64 {{
    switch b {{
        case true: {arm}
        case false: {arm}
        default:
            if b {{ if c {{ return x }} }}
            return x
    }}
    {tail}
}}
"
        );
        let program = program(&[("m.hgl", &source)]);
        let lower = |budget| crate::lower(&program, LIMITS, budget, &mut Diagnostics::new());
        let lowered = lower(0);
        let error = graph(&lowered, "pick").unwrap().as_ref().unwrap_err();
        assert_eq!(error.reason, &reasons::CONTINUATION_LIMIT);
        assert!(graph(&lower(1), "pick").unwrap().is_ok());
    }
}

/// CTRL-6, CTRL-14: only a selectable arm can rebind a variable after the
/// enclosing selection. The default's assignments still wire (#4988).
#[test]
fn nested_covered_default_writes_stay_in_the_default() {
    for (arm, expected_outputs) in [("{}", 0), ("y = x", 1)] {
        let source = format!(
            "module m
fn pick(a: bool, b: bool, x: i64) -> i64 {{
    var y = x
    var z = x
    if a {{
        switch b {{
            case true: {arm}
            case false: {{}}
            default: {{
                y = -x
                z = -x
            }}
        }}
    }}
    return y + z
}}
"
        );
        let program = program(&[("m.hgl", &source)]);
        let locals = &body(&program, "m", "pick").locals;
        let local = |name| locals.iter().position(|local| local.name == name).unwrap();
        let expected = vec![Output::Var(local("y")); expected_outputs];
        let lowered = crate::lower(&program, LIMITS, 0, &mut Diagnostics::new());
        let body = &graph(&lowered, "pick")
            .unwrap()
            .as_ref()
            .unwrap()
            .graph
            .body;
        let Some(Step::Selection(outer)) = body[2].steps.last() else {
            panic!("expected a temporal if");
        };
        assert_eq!(outer.gives, expected);
        let Some(Step::Selection(inner)) = outer.branches[0].body.body[0].steps.last() else {
            panic!("expected a temporal switch");
        };
        assert_eq!(inner.gives, expected);
        let default = inner.branches.last().unwrap();
        // CTRL-10: the braces form one block. Silent outputs follow it (CTRL-3).
        assert_eq!(default.body.body.len(), 1 + expected_outputs);
        let [Step::Block(block)] = default.body.body[0].steps.as_slice() else {
            panic!("expected the default's written block");
        };
        assert_eq!(block.body.len(), 2);
        for (statement, name) in block.body.iter().zip(["y", "z"]) {
            assert!(matches!(
                statement.steps.last(),
                Some(Step::Wire(wire)) if wire.gives == Some(Output::Var(local(name)))
            ));
        }
    }
}

/// UNIT-14: the source index of q is outside the first view. A filter
/// must follow q's path into the view that contains it.
#[test]
fn graph_filter_uses_the_source_module_index() {
    let lib = "module lib\nexport operator o(x: i64) -> i64\nexport const base: i64 = o(3)\n";
    let app = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o, base}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => base\neval g()\n"
        )
    };
    let (p, q) = (app("p", 1), app("q", 7));
    let source = program(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    let lowered = crate::lower(&source, LIMITS, PASSES, &mut Diagnostics::new());
    assert_eq!(lowered.other_applications.len(), 1);
    let printed = crate::print::graphs(&lowered, source.module_index("q"));
    assert!(printed.contains("--- q graph `g` @"), "{printed}");
    assert!(!printed.contains("--- p "), "{printed}");
}
