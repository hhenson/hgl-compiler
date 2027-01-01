//! What lowering makes of meshes (hgl-compiler#3901): their implementations
//! (GEN-40), their asks as steps (MESH-3, FN-3), the instance that each is for
//! (MESH-9), the meshes that a run joins (MESH-8) and the warning of one that
//! nothing asks in line (MESH-10).

use std::collections::BTreeSet;

use hgl_analyser::hir::{ExprKind, Value};
use hgl_analyser::{Detail, Program};
use hgl_diagnostics::Diagnostics;

use super::support::services::{failures, reports};
use super::{LIMITS, PASSES, declaration, program};
use hgl_lower::Lowered;
use hgl_lower::meshes::{Mesh, Stands};
use hgl_lower::print;
use hgl_lower::selection::Step;
use hgl_lower::services::{AskSite, BodyId, Composition, Delivery, Id};
use hgl_lower::statement::Statement;
use hgl_lower::wire::{Ask, Operand, Wired};

/// Lowers `text` and gives `check` what it makes.
fn lowered(text: &str, check: impl FnOnce(&Lowered)) {
    let program = program(&[("m.hgl", text)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = hgl_lower::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    check(&lowered);
}

/// The printed meshes, less the location that ends a line.
fn printed(lowered: &Lowered) -> String {
    let text = print::lowered(lowered);
    let (_, meshes) = text.split_once("=== meshes ").expect("a mesh asked");
    let lines = meshes.lines().map(|line| match line.rsplit_once(" @") {
        Some((line, _)) => line,
        None => line,
    });
    lines.map(|line| format!("{line}\n")).collect()
}

fn id(program: &Program, name: &str) -> Id {
    let module = program.module_index("m").expect("module m");
    (module, declaration(&program.modules[module], name))
}

/// The asks of the graph `name`, as steps, at any depth.
fn asks(lowered: &Lowered, name: &str) -> Vec<Ask> {
    fn read(body: &[Statement], found: &mut Vec<Ask>) {
        for step in body.iter().flat_map(|statement| &statement.steps) {
            match step {
                Step::Wire(wire) => match &wire.what {
                    Wired::Ask { ask, .. } => found.push((**ask).clone()),
                    Wired::Capture { capture, .. } => read(&capture.child.body, found),
                    _ => {}
                },
                Step::KeyedMap(map) => read(&map.child.body, found),
                Step::Selection(selection) => {
                    for branch in &selection.branches {
                        read(&branch.body.body, found);
                    }
                }
                _ => {}
            }
        }
    }
    let body = BodyId::Declared(id(lowered.program, name));
    let body = lowered.graphs.body(body).expect("a graph");
    let mut found = Vec::new();
    read(&body.as_ref().expect("lowered").graph.body, &mut found);
    found
}

/// The asks of the graph `name`, as sites.
fn sites<'l>(lowered: &'l Lowered, name: &str) -> &'l [AskSite] {
    let body = BodyId::Declared(id(lowered.program, name));
    &lowered.services.sites(body).expect("a graph").asks
}

/// The names of the meshes of each group of each run, in order.
fn groups<'l>(lowered: &'l Lowered) -> Vec<Vec<Vec<&'l str>>> {
    let name = |&(module, declaration): &Id| {
        let unit = &lowered.program.modules[module];
        unit.declarations[declaration].name.as_str()
    };
    let runs = lowered.meshes.runs().iter();
    runs.map(|run| {
        let groups = run.groups.iter();
        groups
            .map(|group| group.meshes.iter().map(name).collect())
            .collect()
    })
    .collect()
}

/// `examples.meshes` of the specification, less what its tests compare. An
/// ask stands in a branch of the implementation, in a graph of an entry, and in
/// the function of an entry's `map`.
#[test]
fn golden_of_the_example_of_the_specification() {
    let text = r#"module examples.meshes

export subscribe base_of(id: str) -> str
export subscribe own_of(id: str) -> f64

const fn sum_of(own: f64, base: result<f64, error>) -> result<f64, error> => ok(own + base)

const fn times(one: result<f64, error>, amount: f64) -> result<f64, error> => ok(one * amount)

export mesh price(id: str) -> result<f64, error> {
    let own = own_of(id)
    let base = base_of(id)
    return if base == "" { ok(own) } else { sum_of(own, price(base)) }
}

fn price_of(id: str) -> result<f64, error> => price(id)

fn book(amounts: dict<str, f64>) -> dict<str, result<f64, error>> =>
    map(fn(key: str, amount: f64) => times(price(key), amount), amounts)

test shared {
    adaptor fixed serves base_of, own_of {
        base_of = {"a": "", "b": "a", "c": "a"}
        own_of = {"a": 1.0, "b": 10.0, "c": 100.0}
    }
    bind fixed
    assert eval price_of(id: ["b"]) == [_, ok(11.0)]
    let seen = eval book(amounts: [{"b": 1.0, "c": 2.0}])
}
"#;
    lowered(text, |lowered| {
        let run = "--- run of examples.meshes test `shared`
  outside #0
  #0 asks #0
  host of examples.meshes::price
";
        let expected = format!(
            "1
#0 examples.meshes::price in examples.meshes test `shared`
  0 block examples.meshes::price key p0
  each key takes 0
--- asks of examples.meshes::price
  examples.meshes::price in child 0
--- asks of examples.meshes::price_of
  examples.meshes::price
--- asks of examples.meshes::book
  examples.meshes::price in child 0
{run}{run}"
        );
        assert_eq!(printed(lowered), expected);
    });
}

/// MESH-3, condition 1: a graph that a member and an entry call is written
/// once, with one ask. The graph around it says whether that is in line.
#[test]
fn golden_of_a_graph_that_a_member_and_an_entry_call() {
    let text = r#"module m
mesh price(id: str) -> result<f64, error> => based(id)
fn based(id: str) -> result<f64, error> => price(id)
fn entry(id: str) -> result<f64, error> => based(id)
test t { assert eval entry(id: ["a"]) == [_, ok(1.0)] }
"#;
    lowered(text, |lowered| {
        let expected = "1
#0 m::price in m test `t`
  0 block m::price key p0
  each key takes 0
--- asks of m::based
  m::price
--- run of m test `t`
  outside #0
  #0 asks #0
  host of m::price
";
        assert_eq!(printed(lowered), expected);
        let [ask]: [Ask; 1] = asks(lowered, "based").try_into().expect("one ask");
        let price = id(lowered.program, "price");
        assert_eq!(ask.callee.declaration(), Some(price));
        assert!(ask.path.is_none());
        let run = &lowered.meshes.runs()[0];
        let number = lowered.meshes.asked(lowered.program, run.view, &ask);
        assert_eq!(number, Some(0));
        let own = Stands::Member {
            mesh: price,
            path: Some("b"),
        };
        assert!(own.in_line());
        assert!(!Stands::Outside.in_line());
        assert_eq!(own.key_delivery(), Delivery::Direct);
        assert_eq!(Stands::Outside.key_delivery(), Delivery::FedBack);
    });
}

/// MESH-8, condition 1: two that ask each other have one host.
#[test]
fn golden_of_two_meshes_that_ask_each_other() {
    let text = r#"module m
mesh first(id: str) -> result<f64, error> => second(id)
mesh second(id: str) -> result<f64, error> => first(id)
fn entry(id: str) -> result<f64, error> => first(id)
test t { assert eval entry(id: ["a"]) == [_, ok(1.0)] }
"#;
    lowered(text, |lowered| {
        let expected = "2
#0 m::first in m test `t`
  0 block m::first key p0
  each key takes 0
#1 m::second in m test `t`
  0 block m::second key p0
  each key takes 0
--- asks of m::first
  m::second
--- asks of m::second
  m::first
--- asks of m::entry
  m::first
--- run of m test `t`
  outside #0
  #0 asks #1
  #1 asks #0
  host of m::first, m::second
";
        assert_eq!(printed(lowered), expected);
    });
}

/// MESH-8, condition 1: two are joined by a third that both ask, though neither
/// asks the other. One that only an entry asks beside them is not, and a run
/// has the hosts of what it lays out alone.
#[test]
fn golden_of_two_meshes_that_share_a_third() {
    let text = r#"module m
mesh left(id: str) -> result<f64, error> => shared(id)
mesh right(id: str) -> result<f64, error> => shared(id)
mesh shared(id: str) -> result<f64, error> => ok(1.0)
mesh apart(id: str) -> result<f64, error> => ok(2.0)
fn entry(id: str) -> result<f64, error> {
    left(id)
    right(id)
    return apart(id)
}
fn one(id: str) -> result<f64, error> => left(id)
test t {
    assert eval entry(id: ["a"]) == [_, ok(2.0)]
    assert eval one(id: ["a"]) == [_, ok(1.0)]
}
"#;
    lowered(text, |lowered| {
        let expected = "4
#0 m::left in m test `t`
  0 block m::left key p0
  each key takes 0
#1 m::right in m test `t`
  0 block m::right key p0
  each key takes 0
#2 m::apart in m test `t`
  0 block m::apart key p0
  each key takes 0
#3 m::shared in m test `t`
  0 block m::shared key p0
  each key takes 0
--- asks of m::left
  m::shared
--- asks of m::right
  m::shared
--- asks of m::entry
  m::left
  m::right
  m::apart
--- asks of m::one
  m::left
--- run of m test `t`
  outside #0 #1 #2
  #0 asks #3
  #1 asks #3
  #2 asks nothing
  #3 asks nothing
  host of m::left, m::right, m::shared
  host of m::apart
--- run of m test `t`
  outside #0
  #0 asks #3
  #3 asks nothing
  host of m::left, m::shared
";
        assert_eq!(printed(lowered), expected);
    });
}

/// MESH-3, condition 5, FN-3: an ask whose result nobody reads is a sink, and
/// is not left out. Two that are written alike stay two.
#[test]
fn an_ask_is_never_left_out_and_never_merged() {
    let text = r#"module m
mesh price(id: str) -> result<f64, error> => ok(1.0)
fn held(id: str) -> str {
    price(id)
    price(id)
    return id
}
fn around(id: str) -> str => held(id)
fn plain(id: str) -> str => id
"#;
    // No `statement.no_effect` either: `lowered` takes no report.
    lowered(text, |lowered| {
        assert_eq!(asks(lowered, "held").len(), 2);
        assert_eq!(sites(lowered, "held").len(), 2);
        for (name, sink) in [("held", true), ("around", true), ("plain", false)] {
            let body = BodyId::Declared(id(lowered.program, name));
            assert_eq!(lowered.graphs.holds_sink(body), sink, "{name}");
        }
    });
}

/// ERR-10, MESH-3.5, FN-3: a dropped call whose argument asks a mesh, through
/// a graph, has an effect (#4168). `lowered` takes no report.
#[test]
fn a_dropped_call_of_an_ask_has_no_warning() {
    let text = r#"module m
mesh price(id: i64) -> result<i64, error>
impl fn price(id: i64) -> i64 => id + 1
fn charge(r: result<i64, error>) -> i64 { when valid(r) { return 1 } }
fn hop(id: i64) -> result<i64, error> => price(id)
fn warm(id: i64) -> i64 {
    price(id)
    charge(hop(id))
    return id
}
"#;
    lowered(text, |lowered| {
        for name in ["hop", "warm"] {
            let body = BodyId::Declared(id(lowered.program, name));
            assert!(lowered.graphs.holds_sink(body), "{name}");
        }
    });
}

/// MESH-9, condition 3: an ask has each option, the default of one left out
/// among them, and apart from these the path that it writes.
#[test]
fn an_ask_has_its_options_and_its_path() {
    let text = r#"module m
mesh price{rate: f64 = 0.5, days: i64 = 2}(id: str) -> result<f64, error> => ok(rate)
fn plain(id: str) -> result<f64, error> => price(id)
fn given(id: str) -> result<f64, error> => price{path: "b", days: 3}(id)
"#;
    lowered(text, |lowered| {
        for (name, path, written) in [
            ("plain", false, [false, false]),
            ("given", true, [false, true]),
        ] {
            let [ask]: [Ask; 1] = asks(lowered, name).try_into().expect("one ask");
            assert_eq!(ask.path.is_some(), path, "{name}");
            assert!(ask.key.constant.is_none());
            let signature = super::signature(lowered.program, "m", "price");
            let called = |slot: usize| signature.parameters[slot].name.as_str();
            assert_eq!(called(ask.key.parameter), "id");
            let options = ask.options.iter();
            let options: Vec<_> = options.map(|one| called(one.parameter)).collect();
            assert_eq!(options, ["rate", "days"]);
            for (option, written) in ask.options.iter().zip(written) {
                let default = matches!(option.from, Ok(Operand::Default { .. }));
                assert_eq!(default, !written, "{name}");
            }
        }
    });
}

const CONFIGURED_MESH_CALLBACK: &str = r#"module m
mesh price{rate: f64 = 0.0, spread: f64 = 0.0}(id: str) -> result<f64, error> =>
    ok(rate + spread)
fn ask_once(f: fn(str) -> result<f64, error>, id: str) -> result<f64, error> =>
    f(id)
"#;

/// Follow each lowered ask's hidden local back to the call that supplies it.
fn configured_mesh_options(
    fixture: &str,
    call_name: &str,
    export: &str,
    expected: &[[ExprKind; 2]],
) {
    let text = format!("{fixture}{export}");
    let checked = program(&[("m.hgl", &text)]);
    let mut diagnostics = Diagnostics::new();
    hgl_lower::check_program(&checked, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    lowered(&text, |lowered| {
        let body = |id| {
            &lowered
                .graphs
                .body(id)
                .expect("a graph")
                .as_ref()
                .expect("lowered")
                .graph
                .body
        };
        let quote = body(BodyId::Declared(id(lowered.program, "quote")));
        let calls: Vec<_> = quote
            .iter()
            .flat_map(|statement| &statement.steps)
            .filter_map(|step| match step {
                Step::Wire(wire) => match &wire.what {
                    Wired::Call { call, .. }
                        if call.callee.declaration() == Some(id(lowered.program, call_name)) =>
                    {
                        Some(call)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), expected.len());
        for (call, expected) in calls.into_iter().zip(expected) {
            let instance = call.instance.expect("specialized caller");
            let steps = body(BodyId::Instance(instance))
                .iter()
                .flat_map(|statement| &statement.steps);
            let asks: Vec<_> = steps
                .filter_map(|step| match step {
                    Step::Wire(wire) => match &wire.what {
                        Wired::Ask { ask, .. } => Some(ask),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            let [ask] = asks.as_slice() else {
                panic!("expected one ask, got {asks:?}");
            };
            let signature = super::signature(lowered.program, "m", "price");
            assert_eq!(ask.options.len(), 2);
            for ((option, name), expected) in
                ask.options.iter().zip(["rate", "spread"]).zip(expected)
            {
                assert_eq!(signature.parameters[option.parameter].name, name);
                let actual = match option.from.as_ref().expect("lowered option") {
                    Operand::Value { value, .. } => {
                        let ExprKind::Local(slot) = value.value.kind else {
                            panic!("expected a hidden local for {name}");
                        };
                        let (option_type, _) = option.constant.as_ref().expect("constant option");
                        assert_eq!(&value.value.ty, option_type);
                        assert!(!value.value.widened);
                        let capture = call
                            .inputs
                            .iter()
                            .find(|input| input.parameter == slot)
                            .expect("caller capture");
                        let (capture_type, _) =
                            capture.constant.as_ref().expect("constant capture");
                        assert_eq!(capture_type, option_type);
                        let Ok(Operand::Value { value, .. }) = &capture.from else {
                            panic!("expected an ordinary caller value for {name}");
                        };
                        &value.value.kind
                    }
                    Operand::Default { value, .. } => &value.value.kind,
                    other => panic!("unexpected operand for {name}: {other:?}"),
                };
                assert_eq!(actual, expected, "{name}");
            }
        }
    });
}

/// MESH-9, FN-17: the caller's local supplies the option in the callee's frame.
#[test]
fn a_configured_mesh_callback_captures_a_local() {
    configured_mesh_options(
        CONFIGURED_MESH_CALLBACK,
        "ask_once",
        r#"export fn quote(id: str) -> result<f64, error> {
    let r = 0.02
    return ask_once(price{rate: r}, id)
}
"#,
        &[[ExprKind::Local(1), ExprKind::Literal(Value::Float(0.0))]],
    );
}

/// MESH-9, FN-17: each call supplies its own value for the same option.
#[test]
fn configured_mesh_callbacks_keep_distinct_values() {
    configured_mesh_options(
        CONFIGURED_MESH_CALLBACK,
        "ask_once",
        r#"export fn quote(id: str) -> tuple<result<f64, error>, result<f64, error>> =>
    (ask_once(price{rate: 0.02}, id), ask_once(price{rate: 0.50}, id))
"#,
        &[
            [
                ExprKind::Literal(Value::Float(0.02)),
                ExprKind::Literal(Value::Float(0.0)),
            ],
            [
                ExprKind::Literal(Value::Float(0.50)),
                ExprKind::Literal(Value::Float(0.0)),
            ],
        ],
    );
}

/// MESH-9, FN-18: each option subset leaves the other option at its default.
#[test]
fn configured_mesh_callbacks_keep_distinct_subsets() {
    configured_mesh_options(
        CONFIGURED_MESH_CALLBACK,
        "ask_once",
        r#"export fn quote(id: str) -> tuple<result<f64, error>, result<f64, error>> =>
    (ask_once(price{rate: 0.02}, id), ask_once(price{spread: 0.10}, id))
"#,
        &[
            [
                ExprKind::Literal(Value::Float(0.02)),
                ExprKind::Literal(Value::Float(0.0)),
            ],
            [
                ExprKind::Literal(Value::Float(0.0)),
                ExprKind::Literal(Value::Float(0.10)),
            ],
        ],
    );
}

/// MESH-9, FN-18: a nullable option fixes the type of the shared capture.
#[test]
fn configured_mesh_callbacks_use_the_declared_option_type() {
    let fixture = CONFIGURED_MESH_CALLBACK
        .replace("rate: f64 = 0.0", "rate: f64? = null")
        .replace("ok(rate + spread)", "ok(spread)");
    configured_mesh_options(
        &fixture,
        "ask_once",
        r#"export fn quote(id: str) -> tuple<result<f64, error>, result<f64, error>> =>
    (ask_once(price{rate: 0.02}, id), ask_once(price{rate: null}, id))
"#,
        &[
            [
                ExprKind::Literal(Value::Float(0.02)),
                ExprKind::Literal(Value::Float(0.0)),
            ],
            [
                ExprKind::Literal(Value::Null),
                ExprKind::Literal(Value::Float(0.0)),
            ],
        ],
    );
}

/// MESH-9, FN-19: pack expansion keeps the mesh's configured option.
#[test]
fn a_pack_forwarded_mesh_callback_keeps_its_option() {
    configured_mesh_options(
        CONFIGURED_MESH_CALLBACK,
        "ask_forward",
        r#"fn ask_forward<...Ps, ...As>(f: fn(...{Ps}) -> result<f64, error>, args: ...{As for f})
    -> result<f64, error> => f(...args)
export fn quote(id: str) -> result<f64, error> => ask_forward(price{rate: 0.02}, id)
"#,
        &[[
            ExprKind::Literal(Value::Float(0.02)),
            ExprKind::Literal(Value::Float(0.0)),
        ]],
    );
}

/// MESH-1, condition 5: each child of a `map` of a mesh asks it, with the path
/// that the mesh was given. An option is a value of the graph around the map,
/// which crosses to the child after what the map supplies.
#[test]
fn a_map_of_a_mesh_asks_in_each_child() {
    let text = r#"module m
mesh price{rate: f64 = 0.5}(id: str) -> result<f64, error> => ok(rate)
fn plain(ids: list<str>) -> list<result<f64, error>> => map(price, ids)
fn given(ids: list<str>, const rate: f64) -> list<result<f64, error>> =>
    map(price{path: "b", rate: rate}, ids)
"#;
    lowered(text, |lowered| {
        for (name, path) in [("plain", None), ("given", Some("b"))] {
            let [ask]: [Ask; 1] = asks(lowered, name).try_into().expect("one ask");
            assert_eq!(ask.path.is_some(), path.is_some(), "{name}");
            assert!(matches!(ask.key.from, Ok(Operand::Input { index: 0, .. })));
            let [rate] = ask.options.as_slice() else {
                panic!("{name}: one option");
            };
            let crosses = matches!(rate.from, Ok(Operand::Input { index: 1, .. }));
            assert_eq!(crosses, path.is_some(), "{name}");
            let [site] = sites(lowered, name) else {
                panic!("{name}: one site");
            };
            assert_eq!(site.instance_path(Stands::Outside), Some(path));
            assert_eq!(site.at, ask.site);
        }
    });
}

/// MESH-7, condition 3: a `capture` holds the call of the asker. The ask is in
/// its child, whose key crosses the boundary.
#[test]
fn a_capture_of_a_mesh_holds_the_ask() {
    let text = r#"module m
mesh price{rate: f64 = 0.5}(id: str) -> result<f64, error> => ok(rate)
fn kept(id: str) -> result<f64, error> {
    let seen = capture(price, id)
    return seen.value
}
"#;
    lowered(text, |lowered| {
        let [ask]: [Ask; 1] = asks(lowered, "kept").try_into().expect("one ask");
        assert!(matches!(ask.key.from, Ok(Operand::Input { index: 0, .. })));
        assert_eq!(ask.options.len(), 1);
        let [site] = sites(lowered, "kept") else {
            panic!("one site");
        };
        assert_eq!(site.child, Some(0));
    });
}

/// The path that `site` is for in each of `columns`.
fn paths<'a>(site: &'a AskSite, columns: [Stands<'a>; 3]) -> [Option<&'a str>; 3] {
    columns.map(|stands| site.instance_path(stands).expect("a path that is known"))
}

/// MESH-9, condition 3: the table of the rule. One body has all four asks, and
/// is the same in each column: where it is composed says what each is for.
#[test]
fn where_an_ask_stands_says_its_path() {
    let text = r#"module m
mesh price(id: str) -> result<f64, error> => all(id)
mesh curve(id: str) -> result<f64, error> => all(id)
fn all(id: str) -> result<f64, error> {
    price(id)
    price{path: "b"}(id)
    curve(id)
    return curve{path: "b"}(id)
}
fn mapped(ids: list<str>) -> list<result<f64, error>> => map(price, ids)
fn mapped_at(ids: list<str>) -> list<result<f64, error>> => map(price{path: "b"}, ids)
"#;
    lowered(text, |lowered| {
        let member = |mesh: &str, path| Stands::Member {
            mesh: id(lowered.program, mesh),
            path,
        };
        let columns = [
            member("price", Some("b")),
            member("curve", None),
            Stands::Outside,
        ];
        let table = [
            ("price", [Some("b"), None, None]),
            ("price", [Some("b"); 3]),
            ("curve", [None; 3]),
            ("curve", [Some("b"); 3]),
        ];
        let found = sites(lowered, "all");
        assert_eq!(found.len(), table.len());
        for (site, (mesh, expected)) in found.iter().zip(table) {
            assert_eq!(site.mesh, id(lowered.program, mesh));
            assert_eq!(paths(site, columns), expected, "{mesh}");
        }
        // The mesh given to a `map` reads as the call of it does.
        for (name, row) in [("mapped", 0), ("mapped_at", 1)] {
            let [site] = sites(lowered, name) else {
                panic!("{name}: one ask");
            };
            assert_eq!(paths(site, columns), table[row].1, "{name}");
        }
    });
}

/// GEN-40, GEN-2: the block and the candidates are made for the arguments in
/// use, each where it is what those arguments take. All of one mesh have one
/// host (MESH-8).
#[test]
fn implementations_are_made_for_the_arguments_in_use() {
    let text = r#"module m
mesh quote<T>(id: str) -> result<T, error> { return quote<T>(id) }
impl fn quote<T>(id: str) -> result<T, error> requires T in {f64, i64} => quote<T>(id)
fn number(id: str) -> result<f64, error> => quote<f64>(id)
fn text(id: str) -> result<str, error> => quote<str>(id)
fn both(id: str) -> result<str, error> {
    number(id)
    return text(id)
}
test t { assert eval both(id: ["a"]) == [_, ok("1")] }
"#;
    lowered(text, |lowered| {
        let [number, text] = lowered.meshes.all() else {
            panic!("two sets of arguments");
        };
        let block = id(lowered.program, "quote");
        for (mesh, argument, own) in [(number, "f64", false), (text, "str", true)] {
            assert_eq!(mesh.mesh, block);
            assert_eq!(mesh.generics[0].to_string(), argument);
            assert!(mesh.choices.is_empty());
            assert_eq!(mesh.default, Some(0));
            let [implementation] = mesh.implementations.as_slice() else {
                panic!("one implementation");
            };
            assert_eq!(implementation.declaration == block, own);
            assert_eq!(implementation.key, Some(0));
            let Some(BodyId::Instance(position)) = implementation.body else {
                panic!("an instance");
            };
            let instance = lowered.instances.at(position).expect("an instance");
            assert_eq!(instance.key().declaration, implementation.declaration);
            assert_eq!(instance.suffix, argument);
        }
        // The block is not made for the arguments that the candidate takes.
        assert_eq!(lowered.instances.declared(block.0, block.1).len(), 1);
        assert_eq!(groups(lowered), [[["quote"]]]);
        let run = &lowered.meshes.runs()[0];
        assert_eq!(run.outside, BTreeSet::from([0, 1]));
        assert!(!run.unknown);
    });
}

/// GEN-40, GEN-39c, GEN-39f: where the key's struct chooses, the table is from
/// each struct of the program to one implementation, and the block takes any
/// that the program does not know.
#[test]
fn the_struct_of_a_key_takes_one_implementation() {
    let text = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Derivative : Instrument { strike: i64 }
struct Option : Derivative {}
struct Future : Derivative {}
mesh price(what: atomic<Instrument>) -> result<i64, error> => ok(0)
impl fn price(what: atomic<Derivative>) -> result<i64, error> => ok(1)
impl fn price(what: atomic<Future>) -> result<i64, error> => ok(2)
fn entry(what: atomic<Instrument>) -> result<i64, error> => price(what)
test t { assert eval entry(what: [Share(id: "a")]) == [_, ok(0)] }
"#;
    lowered(text, |lowered| {
        let [mesh] = lowered.meshes.all() else {
            panic!("one mesh");
        };
        assert_eq!(mesh.implementations.len(), 3);
        let takes = |mesh: &Mesh, place: usize| {
            let (module, declaration) = mesh.implementations[place].declaration;
            let unit = &lowered.program.modules[module];
            let Detail::Callable(signature) = &unit.details[declaration] else {
                panic!("a function");
            };
            signature.parameters[0].ty.to_string()
        };
        let choices = mesh.choices.iter();
        let chosen: BTreeSet<_> = choices
            .map(|(ty, place)| (ty.to_string(), takes(mesh, *place)))
            .collect();
        let expected = [
            ("Share", "atomic<Instrument>"),
            ("Option", "atomic<Derivative>"),
            ("Future", "atomic<Future>"),
        ];
        let expected = expected.map(|(ty, key)| (ty.to_string(), key.to_string()));
        assert_eq!(chosen, BTreeSet::from(expected));
        let default = mesh.default.expect("the block");
        assert_eq!(takes(mesh, default), "atomic<Instrument>");
    });
}

/// GEN-40, TYPE-25.7: the parts of a key are of the mesh as declared. The table
/// that lowering reads is that of the plain key, in its block, in a candidate
/// and for a key whose type chooses nothing.
#[test]
fn a_key_with_parts_lowers_as_the_plain_one() {
    let made = |instrument: &str, bond: &str| {
        let text = format!(
            r#"module m
abstract struct Instrument {{ id: str }}
struct Share : Instrument {{}}
struct Option : Instrument {{}}
struct Bond {{ id: str }}
mesh price(what: atomic<Instrument>{instrument}) -> result<i64, error> => ok(0)
impl fn price(what: atomic<Option>) -> result<i64, error> => ok(1)
mesh quote<T>(what: atomic<Bond>{bond}) -> result<T, error> {{ return quote<T>(what) }}
impl fn quote(what: atomic<Bond>) -> result<i64, error> => ok(1)
fn entry(what: atomic<Instrument>) -> result<i64, error> => price(what)
fn count(what: atomic<Bond>) -> result<i64, error> => quote<i64>(what)
fn text(what: atomic<Bond>) -> result<str, error> => quote<str>(what)
test t {{
    assert eval entry(what: [Share(id: "a")]) == [_, ok(0)]
    assert eval count(what: [Bond(id: "a")]) == [_, ok(1)]
    assert eval text(what: [Bond(id: "a")]) == [_, ok("a")]
}}
"#
        );
        let mut found = String::new();
        lowered(&text, |lowered| found = printed(lowered));
        found
    };
    let plain = made("", "");
    assert!(plain.contains("m::price"), "{plain}");
    assert_eq!(made(" with key {type, .id}", " with key {.id}"), plain);
}

/// MESH-8, condition 1: a candidate of the mesh joins what it asks, and an ask
/// in a graph that it calls counts as its own.
#[test]
fn a_candidate_joins_what_it_asks() {
    let text = r#"module m
mesh quote<T>(id: str) -> result<T, error>
impl fn quote(id: str) -> result<f64, error> => through(id)
fn through(id: str) -> result<f64, error> => rate(id)
mesh rate(id: str) -> result<f64, error> => ok(1.0)
fn entry(id: str) -> result<f64, error> => quote<f64>(id)
test t { assert eval entry(id: ["a"]) == [_, ok(1.0)] }
"#;
    lowered(text, |lowered| {
        assert_eq!(groups(lowered), [[["quote", "rate"]]]);
    });
}

/// TST-5: an `eval` may take a mesh itself, and asks it from outside.
#[test]
fn an_eval_of_a_mesh_asks_it() {
    let text = r#"module m
mesh echo(n: i64) -> result<i64, error> => ok(n)
test t { assert eval echo(n: [3]) == [_, ok(3)] }
"#;
    lowered(text, |lowered| {
        let [run] = lowered.meshes.runs() else {
            panic!("one run");
        };
        assert_eq!(run.entry, BTreeSet::from([0]));
        let (_, plan) = &lowered.runs.tests().next().expect("a test").1[0];
        let call = plan.as_ref().expect("a plan").call.as_ref();
        let [Step::Wire(wire)] = call.expect("a call").steps.as_slice() else {
            panic!("one step");
        };
        assert!(matches!(wire.what, Wired::Ask { .. }));
    });
}

/// GEN-39e.7, MESH-8: a run asks what the implementations that its call of a
/// dispatch can take ask. A block that the argument's struct rules out asks
/// nothing, and is nothing unknown where it has no instance. Its feed
/// also needs no binding (SVC-11 item 7).
#[test]
fn an_implementation_out_of_reach_asks_nothing() {
    for (generics, argument) in [("", "i64"), ("<T>", "T")] {
        let text = format!(
            r#"module m
abstract struct Instrument {{ id: str }}
struct Share: Instrument {{}}
feed missing() -> str
mesh price(id: str) -> result<f64, error> => ok(1.0)
mesh other(id: str) -> result<f64, error> => ok(2.0)
dispatch valued{generics}(what: atomic<Instrument>, v: {argument}, id: str)
    -> result<f64, error> => other(missing())
impl fn valued{generics}(what: atomic<Share>, v: {argument}, id: str)
    -> result<f64, error> => price(id)
fn a_share(what: atomic<Share>, v: i64, id: str) -> result<f64, error> => valued(what, v, id)
test t {{ assert eval a_share(what: [Share(id: "a")], v: [1], id: ["a"]) == [_, ok(1.0)] }}
"#
        );
        lowered(&text, |lowered| {
            assert_eq!(groups(lowered), [[["price"]]], "{generics}");
            assert!(!lowered.meshes.runs()[0].unknown, "{generics}");
        });
    }
}

/// What `hgl check` says of the application `app`, which calls `items` of the
/// module `prices`.
fn application(items: &str, entry: &str) -> Vec<String> {
    let app = format!("application app\nuse prices::{{price, other}}\n{entry}\neval entry()\n");
    let files = [("prices.hgl", items), ("app.hgl", app.as_str())];
    let told = failures(&files);
    // A build says the same.
    assert_eq!(told, reports(&files));
    told
}

const ENTRY: &str = "fn entry() -> result<f64, error> => price(\"a\")";

/// MESH-10: an application calls a mesh that no mesh asks in line, and none of
/// whose implementations asks one. It is told at the function that it runs,
/// also where the mesh is asked in a graph below that.
#[test]
fn a_mesh_that_asks_nothing_is_warned_of() {
    let items = "module prices
export mesh price(id: str) -> result<f64, error> => ok(1.0)
export mesh other(id: str) -> result<f64, error> => price(id)
";
    let below = "fn below() -> result<f64, error> => price(\"a\")
fn entry() -> result<f64, error> => below()";
    for entry in [ENTRY, below] {
        let told = application(items, entry);
        let [told] = told.as_slice() else {
            panic!("one warning: {told:?}");
        };
        assert!(
            told.starts_with("mesh.no_ask MESH-10 `entry`: this calls the mesh `price`"),
            "{told}"
        );
    }
}

/// MESH-10: none where an implementation asks a mesh, itself or in a graph that
/// it calls, nor where another mesh that the application lays out asks it.
#[test]
fn a_mesh_that_is_asked_in_line_is_not_warned_of() {
    let below = "module prices
export mesh price(id: str) -> result<f64, error> => based(id)
fn based(id: str) -> result<f64, error> => price(id)
export mesh other(id: str) -> result<f64, error> => ok(1.0)
";
    assert_eq!(application(below, ENTRY), [""; 0]);
    let another = "module prices
export mesh price(id: str) -> result<f64, error> => ok(1.0)
export mesh other(id: str) -> result<f64, error> => price(id)
";
    let both = "fn entry() -> result<f64, error> {
    price(\"a\")
    return other(\"a\")
}";
    assert_eq!(application(another, both), [""; 0]);
}

/// ERR-10: the function acknowledges the warning. MESH-10 is of a run
/// statement, so a test that asks such a mesh is not warned of.
#[test]
fn the_warning_is_of_an_application_and_can_be_acknowledged() {
    let items = "module prices
export mesh price(id: str) -> result<f64, error> => ok(1.0)
export mesh other(id: str) -> result<f64, error> => ok(1.0)
";
    let entry = format!("@suppress_warning(\"mesh.no_ask\")\n{ENTRY}");
    assert_eq!(application(items, &entry), [""; 0]);
    let text = "module m
mesh price(id: str) -> result<f64, error> => ok(1.0)
test t { assert eval price(id: [\"a\"]) == [_, ok(1.0)] }
";
    assert_eq!(failures(&[("m.hgl", text)]), [""; 0]);
}

/// ERR-15, GEN-40: a default block may be a node. What is taken of an ask stays
/// a step of its own: the member gives its result whole, whichever
/// implementation it has.
#[test]
fn a_read_beside_an_ask_is_a_step_of_its_own() {
    let text = r#"module m
mesh price(id: str) -> result<f64, error> { when { return ok(1.0) } }
fn known(id: str) -> f64? => price(id)
fn kept(id: str) -> result<f64, error> => price(id)
"#;
    lowered(text, |lowered| {
        for (name, order) in [("known", vec!["ask", "read"]), ("kept", vec!["ask"])] {
            let body = BodyId::Declared(id(lowered.program, name));
            let body = lowered.graphs.body(body).expect("a graph");
            let body = &body.as_ref().expect("lowered").graph.body;
            let steps = body.iter().flat_map(|statement| &statement.steps);
            let found: Vec<_> = steps
                .filter_map(|step| match step {
                    Step::Wire(wire) => match &wire.what {
                        Wired::Ask { ask, .. } => {
                            assert!(ask.key.reads.is_empty(), "{name}");
                            Some("ask")
                        }
                        Wired::Read { .. } => Some("read"),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            assert_eq!(found, order, "{name}");
        }
    });
}

/// EXPR-2, MESH-9: where the parts of an `eval` are held first, its `path` is
/// not, as it is no input of the ask. The check of a plan takes each one held.
#[test]
fn an_eval_of_a_mesh_at_a_path_holds_its_options() {
    let text = r#"module m
const divisor: i64 = 2
mesh echo{a: i64, b: i64}(n: i64) -> result<i64, error> => ok(n)
test t {
    let seen = eval echo{path: "b", a: 6 // divisor, b: 4 // divisor}(n: [3])
}
"#;
    lowered(text, |lowered| {
        let (_, plan) = &lowered.runs.tests().next().expect("a test").1[0];
        let plan = plan.as_ref().expect("a plan");
        assert!(plan.sequenced);
        assert_eq!(plan.given.len(), 3);
        let call = plan.call.as_ref().expect("a call");
        let Some(Step::Wire(wire)) = call.steps.last() else {
            panic!("a step");
        };
        assert!(matches!(&wire.what, Wired::Ask { ask, .. } if ask.path.is_some()));
    });
}

/// MESH-10: an adaptor that the run binds can ask a mesh that asks the called
/// one in line. In a run that fails admission that is not known, and the
/// warning is not given.
#[test]
fn what_an_adaptor_asks_counts_for_the_warning() {
    let items = "module prices
export mesh price(id: str) -> result<f64, error> => ok(1.0)
export mesh other(id: str) -> result<f64, error> => price(id)
";
    let told = |entry: &str| {
        let app = format!(
            "application app
use prices::{{price, other}}
feed missing() -> f64
feed seen() -> result<f64, error>
adaptor asks serves seen {{ seen = other(\"a\") }}
fn beside(p: result<f64, error>, m: f64) -> result<f64, error> {{ when {{ return p }} }}
fn entry() -> result<f64, error> => {entry}
bind asks
eval entry()
"
        );
        failures(&[("prices.hgl", items), ("app.hgl", app.as_str())])
    };
    assert_eq!(told("price(\"a\")"), [""; 0]);
    let refused = told("beside(price(\"a\"), missing())");
    assert!(
        refused
            .iter()
            .any(|one| one.starts_with("admission.not_bound")),
        "{refused:?}"
    );
    assert!(
        !refused.iter().any(|one| one.starts_with("mesh.no_ask")),
        "{refused:?}"
    );
}

/// MESH-8 item 3, GEN-40, SVC-11 item 7. The key supplied takes the
/// default block. A different struct would use the feed through a graph.
#[test]
fn a_candidate_alone_needs_a_binding_only_when_the_mesh_is_called() {
    for called in [false, true] {
        for bound in [false, true] {
            let result = if called { "price(what)" } else { "ok(0)" };
            let bind = if bound { "bind fixed" } else { "" };
            let text = format!(
                r#"module m
abstract struct Instrument {{ id: str }}
struct Share : Instrument {{}}
struct Future : Instrument {{}}
feed rate() -> i64
adaptor fixed serves rate {{ rate = 1 }}
fn current() -> i64 => rate()
mesh price(what: atomic<Instrument>) -> result<i64, error> => ok(0)
impl fn price(what: atomic<Future>) -> result<i64, error> => ok(current())
fn entry(what: atomic<Instrument>) -> result<i64, error> => {result}
test t {{
    {bind}
    assert eval entry(what: [Share(id: "a")]) == [_, ok(0)]
}}
"#
            );
            if called && !bound {
                let rejected = failures(&[("m.hgl", &text)]);
                assert_eq!(rejected.len(), 1, "{rejected:?}");
                assert!(
                    rejected[0].starts_with("admission.not_bound SVC-11 `rate()`"),
                    "{rejected:?}"
                );
            } else {
                lowered(&text, |lowered| {
                    if bound {
                        let (_, _, plan) = lowered.services.plans().next().expect("bound");
                        assert_eq!(plan.serving.values().next().expect("rate").called, called);
                    }
                });
            }
        }
    }
}

/// MESH-8 item 3, GEN-40. Generic arguments choose just one body.
/// The unused default block must not add a client.
#[test]
fn a_replaced_mesh_default_does_not_need_its_service() {
    let text = r#"module m
feed missing() -> i64
mesh quote<T>(id: T) -> result<i64, error> => ok(missing())
impl fn quote(id: str) -> result<i64, error> => ok(1)
fn entry(id: str) -> result<i64, error> => quote(id)
test t { assert eval entry(id: ["a"]) == [_, ok(1)] }
"#;
    lowered(text, |lowered| {
        let (_, _, plan) = lowered.services.plans().next().expect("one run");
        assert!(plan.hosts[0].clients.is_empty());
    });
}

/// MESH-8 items 2 and 4. A service lies between two hosts. Asking the
/// first mesh in line joins them and closes a call cycle through the adaptor.
#[test]
fn an_adaptor_between_meshes_needs_two_hosts() {
    let text = r#"module m
subscribe own_of(id: str) -> f64
mesh base(id: str) -> result<f64, error> => ok(1.0)
mesh price(id: str) -> result<f64, error> => ok(own_of(id))
fn owned(amount: result<f64, error>) -> dict<str, f64> {
    when valid(amount) { return {:} }
}
adaptor quotes serves own_of { own_of = owned(base("a")) }
fn entry(id: str) -> result<f64, error> => price(id)
test t {
    bind quotes
    assert eval entry(id: ["a"]) == [_, ok(1.0)]
}
"#;
    // MESH-8, SVC-39: a possible call back to price leaves the certain
    // order intact and requires a check when the graph is composed.
    let guarded = text
        .replace(
            r#"adaptor quotes serves own_of { own_of = owned(base("a")) }"#,
            r#"const fn deep() -> bool {
    var n = 0
    while n < 1_000_000 { n += 1 }
    return n > 5
}
adaptor quotes{ask_price: bool} serves own_of {
    let amount = base("a")
    own_of = if ask_price { owned(price("a")) } else { owned(amount) }
}"#,
        )
        .replace("bind quotes", "bind quotes{ask_price: deep()}");
    let joined = text.replace("=> ok(own_of(id))", "{ base(id)\n return ok(own_of(id)) }");
    let direct = text.replace("owned(base(", "owned(price(");

    // GEN-39e.5, MESH-8: a plain dispatch calls only the selected host.
    let dispatched = text
        .replace(
            "adaptor quotes",
            r#"abstract struct Instrument { id: str }
struct Share : Instrument {}
fn make_share() -> atomic<Share> {
    when { return Share(id: "a") }
}
dispatch ask_price(what: atomic<Instrument>) -> result<f64, error>
impl fn ask_price(what: atomic<Share>) -> result<f64, error> => base(what.id)
adaptor quotes"#,
        )
        .replace("owned(base(\"a\"))", "owned(ask_price(make_share()))");
    // GEN-39g.6: the inner call refers back to this layout. There is
    // no nonrecursive arm, but wiring still includes the outside ask.
    let recursive = dispatched
        .replace(
            "Instrument {}",
            "Instrument { inner: atomic<Share?> = null }",
        )
        .replace(
            "=> base(what.id)",
            "{
    base(what.id)
    let inner: atomic<Share> = not_null(what.inner)
    return ask_price(inner)
}",
        );
    for (separate, check) in [
        (text, false),
        (guarded.as_str(), true),
        (dispatched.as_str(), false),
        (recursive.as_str(), false),
    ] {
        lowered(separate, |lowered| {
            let (_, _, plan) = lowered.services.plans().next().expect("one run");
            assert_eq!(plan.check_wiring, check);
            assert_eq!(plan.order, [0]);
            let host =
                |name| Composition::Host(plan.host(id(lowered.program, name)).expect("host"));
            assert_eq!(
                plan.composition,
                [host("base"), Composition::Adaptor(0), host("price")]
            );
        });
    }
    let candidate = dispatched.replace("=> base(what.id)", "=> price(what.id)");
    let replaced = candidate
        .replace("=> price(what.id)", "=> ok(1.0)")
        .replace("\nimpl fn", " => price(what.id)\nimpl fn");
    let files = [("m.hgl", replaced.as_str())];
    assert!(failures(&files).is_empty());
    assert!(reports(&files).is_empty());

    let recursive_cycle = recursive.replace("base(what.id)", "price(what.id)");
    for cycle in [joined, direct, candidate, recursive_cycle] {
        let files = [("m.hgl", cycle.as_str())];
        let rejected = failures(&files);
        assert_eq!(rejected, reports(&files));
        assert_eq!(rejected.len(), 1, "{rejected:?}");
        assert!(
            rejected[0].starts_with("admission.call_cycle SVC-39"),
            "{rejected:?}"
        );
    }
}

/// GEN-39c, SVC-11. A dispatch needs the program's choice before we can
/// decide whether it reaches a service. An unrelated feed requires no plan.
#[test]
fn a_dispatch_without_clients_leaves_no_service_plan() {
    lowered(
        r#"module m
feed unused() -> i64
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch label(what: atomic<Instrument>) -> str
impl fn label(what: atomic<Share>) -> str => what.id
fn entry(what: atomic<Instrument>) -> str => label(what)
test t { assert eval entry(what: [Share(id: "a")]) == ["a"] }
"#,
        |lowered| {
            assert!(lowered.services.is_empty());
            assert!(lowered.services.plans().next().is_none());
        },
    );
}

/// GEN-40, MESH-2: distinct declarations take distinct slots in choice order.
#[test]
fn many_mesh_implementations_keep_choice_order() {
    use hgl_analyser::DispatchTarget;

    let mut text = String::from(
        "module m\nabstract struct Instrument {}\nmesh price(what: atomic<Instrument>) -> result<i64, error>\n",
    );
    for i in 0..200 {
        text.push_str(&format!("struct Asset{i} : Instrument {{}}\nimpl fn price(what: atomic<Asset{i}>) -> result<i64, error> => ok({i})\n"));
    }
    text.push_str(
        "fn entry(what: atomic<Instrument>) -> result<i64, error> => price(what)
test t { assert eval entry(what: [Asset0()]) == [_, ok(0)] }
",
    );
    DispatchTarget::take_comparisons();
    lowered(&text, |lowered| {
        // GEN-40: both membership and mesh layout reuse the table slots.
        assert_eq!(DispatchTarget::take_comparisons(), 0);
        let table = &lowered.program.dispatch_tables[0];
        let targets = table.implementations();
        assert_eq!(DispatchTarget::take_comparisons(), 0);
        // Calibrate against the former position search on this same table.
        for (slot, (_, target)) in table.choices.iter().enumerate() {
            assert_eq!(
                targets.iter().position(|&other| other == target),
                Some(slot)
            );
        }
        assert_eq!(DispatchTarget::take_comparisons(), 20_100);
        let [mesh] = lowered.meshes.all() else {
            panic!("one mesh");
        };
        assert_eq!(mesh.implementations.len(), 200);
        assert!(mesh.choices.iter().map(|(_, slot)| *slot).eq(0..200));
    });
}
