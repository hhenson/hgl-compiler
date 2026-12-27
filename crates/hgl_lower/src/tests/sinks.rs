//! FN-3, hgl_spec#643, hgl-compiler#3016: per-graph-instance and per-child
//! `holds_sink` facts computed in lowering for all targets.

use hgl_diagnostics::Diagnostics;

use super::{PASSES, declaration, program};
use crate::Lowered;
use crate::instances::CallableLimits;
use crate::selection::{Graph, Step};
use crate::services::BodyId;
use crate::statement::Statement;
use crate::wire::Wired;

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    depth: 16,
    growth: 16,
};

fn body_id(lowered: &Lowered, name: &str) -> BodyId {
    let modules = &lowered.program.modules;
    let module = modules
        .iter()
        .position(|unit| unit.path == "probe.sinks")
        .expect("module probe.sinks");
    BodyId::Declared((module, declaration(&modules[module], name)))
}

fn graph<'a>(lowered: &'a Lowered, name: &str) -> &'a Graph {
    &lowered
        .graphs
        .body(body_id(lowered, name))
        .expect("a graph body")
        .as_ref()
        .expect("lowered graph")
        .graph
}

// CTRL-10: the binding and its continuation can have separate block scopes.
fn calls_in_blocks(body: &[Statement], target: BodyId) -> usize {
    body.iter()
        .flat_map(|statement| &statement.steps)
        .map(|step| match step {
            Step::Block(block) => calls_in_blocks(&block.body, target),
            Step::Wire(wire) => usize::from(matches!(&wire.what, Wired::Call { call }
                if call.callee.declaration().map(BodyId::Declared) == Some(target))),
            _ => 0,
        })
        .sum()
}

fn with_lowered(source: &str, check: impl FnOnce(&Lowered)) {
    let program = program(&[("probe_sinks.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    check(&lowered);
}

/// FN-3: direct void nodes, lifted void helpers, child graphs, and compute
/// nodes with a result are distinguished accurately on each graph and child.
#[test]
fn holds_sink_tracks_void_nodes_lifted_sinks_and_children() {
    let source = r#"module probe.sinks

fn receipt(amount: i64) { when { debug_print("paid {}", amount) } }
fn charge(x: i64) -> i64 {
    when {
        debug_print("charge {}", x)
        return x + 1
    }
}
const fn check_nonzero(x: i64) { let q = 1 // x }
fn bill(x: i64) -> i64 {
    receipt(x)
    return charge(x)
}
fn book(x: i64) { receipt(x) }
fn member(key: str, x: i64) -> i64 {
    receipt(x)
    return x
}
fn pure_member(key: str, x: i64) -> i64 => charge(x)
fn combine_sink(acc: i64, x: i64) -> i64 {
    receipt(x)
    return acc + x
}
fn combine_pure(acc: i64, x: i64) -> i64 => acc + x

fn plain(x: i64) -> i64 {
    let ignored = bill(x)
    return x
}
fn pure_plain(x: i64) -> i64 {
    let ignored = charge(x)
    return x
}
fn arm(x: i64) -> i64 {
    let ignored = if x >= 0 { bill(x) } else { x }
    return x
}
fn arm_no_sink(x: i64) -> i64 {
    let ignored = if x >= 0 { charge(x) } else { x }
    return x
}
fn after_block(cond: bool, x: i64, y: i64) -> i64 {
    let z = {
        if cond { return y }
        x
    }
    receipt(z)
    return z + 1
}
fn nested_arm(x: i64) -> i64 {
    let ignored = if x >= 0 {
        let inner = if x > 0 { bill(x) } else { x }
        x
    } else {
        x
    }
    return x
}
fn cap(x: i64) -> i64 {
    let ignored = capture(bill, x)
    return x
}
fn cap_sink(x: i64) -> i64 {
    let ignored = capture(book, x)
    return x
}
fn cap_lifted_sink(x: i64) -> i64 {
    let ignored = capture(check_nonzero, x)
    return x
}
fn cap_pure(x: i64) -> i64 {
    let ignored = capture(charge, x)
    return x
}
fn mapped(d: dict<str, i64>) -> dict<str, i64> {
    let ignored = map(member, d)
    return d
}
fn mapped_pure(d: dict<str, i64>) -> dict<str, i64> {
    let ignored = map(pure_member, d)
    return d
}
fn reduced(xs: list<i64>) -> list<i64> {
    let ignored = reduce(combine_sink, xs, 0)
    return xs
}
fn reduced_pure(xs: list<i64>) -> list<i64> {
    let ignored = reduce(combine_pure, xs, 0)
    return xs
}
fn switched(x: i64) -> i64 {
    var out: i64 = x
    switch x {
        case 1: { out = bill(x) }
        default: { out = x }
    }
    return x
}
fn switched_pure(x: i64) -> i64 {
    var out: i64 = x
    switch x {
        case 1: { out = charge(x) }
        default: { out = x }
    }
    return x
}
"#;
    with_lowered(source, |lowered| {
        for name in [
            "bill",
            "book",
            "member",
            "combine_sink",
            "plain",
            "arm",
            "after_block",
            "nested_arm",
            "cap",
            "cap_sink",
            "cap_lifted_sink",
            "mapped",
            "reduced",
            "switched",
        ] {
            assert!(
                lowered.graphs.holds_sink(body_id(lowered, name)),
                "{name} should hold a sink"
            );
            assert!(
                graph(lowered, name).holds_sink,
                "{name}.graph.holds_sink should be true"
            );
        }
        for name in [
            "pure_member",
            "combine_pure",
            "pure_plain",
            "arm_no_sink",
            "cap_pure",
            "mapped_pure",
            "reduced_pure",
            "switched_pure",
        ] {
            assert!(
                !lowered.graphs.holds_sink(body_id(lowered, name)),
                "{name} should not hold a sink"
            );
            assert!(
                !graph(lowered, name).holds_sink,
                "{name}.graph.holds_sink should be false"
            );
        }

        // Verify per-branch granularity on `arm`: true branch holds a sink, false does not.
        let arm = graph(lowered, "arm");
        let selection = arm
            .body
            .iter()
            .flat_map(|stmt| &stmt.steps)
            .find_map(|step| match step {
                Step::Selection(selection) => Some(selection),
                _ => None,
            })
            .expect("arm has a selection");
        assert!(selection.branches[0].body.holds_sink);
        assert!(!selection.branches[1].body.holds_sink);

        // CTRL-5, CTRL-10 (#3833): only the continuing branch owns the
        // receipt after the block. Nothing follows in the parent graph.
        let [statement] = graph(lowered, "after_block").body.as_slice() else {
            panic!("the block takes the rest of the graph")
        };
        let [Step::Block(block)] = statement.steps.as_slice() else {
            panic!("a statement block")
        };
        let [only] = block.body.as_slice() else {
            panic!("only the selection belongs in the block")
        };
        let [Step::Selection(selection)] = only.steps.as_slice() else {
            panic!("a returning selection")
        };
        let [early, continuing] = selection.branches.as_slice() else {
            panic!("two branches")
        };
        assert!(!early.body.holds_sink);
        assert!(continuing.body.holds_sink);
        assert_eq!(
            calls_in_blocks(&continuing.body.body, body_id(lowered, "receipt")),
            1
        );

        // Verify `cap_sink` child holds a sink while `cap_pure` child does not.
        let cap_child = |name: &str| {
            graph(lowered, name)
                .body
                .iter()
                .flat_map(|stmt| &stmt.steps)
                .find_map(|step| match step {
                    Step::Wire(wire) => match &wire.what {
                        Wired::Capture { capture } => Some(capture.child.holds_sink),
                        _ => None,
                    },
                    _ => None,
                })
                .expect("capture wire")
        };
        assert!(cap_child("cap"));
        assert!(cap_child("cap_sink"));
        assert!(cap_child("cap_lifted_sink"));
        assert!(!cap_child("cap_pure"));
    });
}

/// FN-3: `holds_sink` is per-graph-instance, so two instantiations of a
/// generic graph differ when one receives a sink-holding callback and the
/// other does not.
#[test]
fn holds_sink_is_computed_per_generic_graph_instance() {
    let source = r#"module probe.sinks

fn receipt(amount: i64) { when { debug_print("paid {}", amount) } }
fn bill(x: i64) -> i64 {
    receipt(x)
    return x + 1
}
fn pure_inc(x: i64) -> i64 => x + 1

fn wrap(step: fn(i64) -> i64, x: i64) -> i64 {
    let ignored = if x >= 0 { step(x) } else { x }
    return x
}

fn with_sink(x: i64) -> i64 => wrap(bill, x)
fn without_sink(x: i64) -> i64 => wrap(pure_inc, x)
"#;
    with_lowered(source, |lowered| {
        assert!(lowered.graphs.holds_sink(body_id(lowered, "with_sink")));
        assert!(!lowered.graphs.holds_sink(body_id(lowered, "without_sink")));

        let module = lowered
            .program
            .modules
            .iter()
            .position(|unit| unit.path == "probe.sinks")
            .unwrap();
        let wrap_decl = declaration(&lowered.program.modules[module], "wrap");
        let wrap_flags: Vec<bool> = lowered
            .instances
            .declared(module, wrap_decl)
            .iter()
            .map(|inst| lowered.graphs.holds_sink(BodyId::Instance(inst.position())))
            .collect();
        assert_eq!(wrap_flags.len(), 2, "two instances of wrap");
        assert!(wrap_flags.contains(&true), "instance with bill holds sink");
        assert!(
            wrap_flags.contains(&false),
            "instance with pure_inc holds no sink"
        );
    });
}

/// FN-3: sending service calls (`subscribe`, `request`, `publish`) and
/// `channel` calls count as sinks; a `feed` call alone does not.
#[test]
fn holds_sink_counts_sending_service_and_channel_calls_but_not_feed() {
    let source = r#"module probe.sinks

export feed price() -> i64
export subscribe quote(key: i64) -> i64
export request approve{timeout: duration = 1s}(x: i64) -> response<i64, i64>
export publish audit(x: i64)
channel wire(send: i64) -> i64

fn calls_feed(x: i64) -> i64 {
    let ignored = if x >= 0 { price() } else { x }
    return x
}
fn calls_subscribe(x: i64) -> i64 {
    let ignored = if x >= 0 { quote(x) } else { x }
    return x
}
fn calls_request(x: i64) -> i64 {
    let ignored = if x >= 0 { approve(x).request } else { x }
    return x
}
fn calls_publish(x: i64) -> i64 {
    let ignored = if x >= 0 {
        audit(x)
        x
    } else {
        x
    }
    return x
}
adaptor bridge serves price {
    let ignored = if true { wire(1) } else { 0 }
    price = 1
}
"#;
    with_lowered(source, |lowered| {
        assert!(!lowered.graphs.holds_sink(body_id(lowered, "calls_feed")));
        assert!(
            lowered
                .graphs
                .holds_sink(body_id(lowered, "calls_subscribe"))
        );
        assert!(lowered.graphs.holds_sink(body_id(lowered, "calls_request")));
        assert!(lowered.graphs.holds_sink(body_id(lowered, "calls_publish")));
        assert!(lowered.graphs.holds_sink(body_id(lowered, "bridge")));
    });
}

/// FN-3: recursive graphs settle to the least fixed point — a cycle with no
/// sink stays false while one reaching a sink becomes true.
#[test]
fn holds_sink_settles_recursive_graphs() {
    let source = r#"module probe.sinks

fn receipt(amount: i64) { when { debug_print("paid {}", amount) } }

fn rec_pure(const n: i64, x: i64) -> i64 {
    if n <= 0 { return x }
    return rec_pure(n - 1, x)
}

fn rec_sink(const n: i64, x: i64) -> i64 {
    if n <= 0 {
        receipt(x)
        return x
    }
    return rec_sink(n - 1, x)
}

fn mutual_a(const n: i64, x: i64) -> i64 {
    if n <= 0 { return x }
    return mutual_b(n - 1, x)
}

fn mutual_b(const n: i64, x: i64) -> i64 {
    if n <= 0 {
        receipt(x)
        return x
    }
    return mutual_a(n - 1, x)
}
"#;
    with_lowered(source, |lowered| {
        assert!(!lowered.graphs.holds_sink(body_id(lowered, "rec_pure")));
        assert!(lowered.graphs.holds_sink(body_id(lowered, "rec_sink")));
        assert!(lowered.graphs.holds_sink(body_id(lowered, "mutual_a")));
        assert!(lowered.graphs.holds_sink(body_id(lowered, "mutual_b")));
    });
}
