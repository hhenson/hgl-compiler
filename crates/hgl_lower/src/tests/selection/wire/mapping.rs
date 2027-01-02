//! Inspect the parent run and the independent child calls of MAP-1 and RED-5.

use super::{At, Held, Operand, Output, Step, Temp, Wired, program, returned, steps, wire};
use crate::selection::Graph;
use crate::wire::{FixedSource, Join, MapOperand, MapSource, Membership};

const SOURCE: &str = include_str!("../../fixtures/mapping/m.hgl");

/// MAP-2, FN-16: only the split given to the reference reader needs the
/// selected entry's designation, even with arguments in reverse order.
#[test]
fn split_reference_follows_the_callback_slot() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn mixed(x: i64, ref y: i64) -> i64 {
    when modified(y) && valid(x) { return x }
}
fn apply(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> =>
    map(mixed, y: b, x: a)
"#,
    )]);
    let at = At::new(&program, "apply", 0);
    let run = steps(&program, "apply");
    let [Step::KeyedMap(map)] = run.as_slice() else {
        panic!("{run:?}")
    };
    assert_eq!(
        crate::references::map_split_references(&program, &at.instances, at.body, map),
        [1].into()
    );
}

/// MAP-2, EXPR-7, FN-16: only a designation reader needs the original
/// split dictionary through an alias and a returned entry.
#[test]
fn split_reference_follows_a_returned_dictionary_entry() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn selected(items: dict<i64, i64>) -> i64 => items[7]
fn observe(ref x: i64, y: i64) -> i64 {
    when modified(x) && valid(y) { return y }
}
fn callback(left: dict<i64, i64>, right: dict<i64, i64>) -> i64 {
    let entry = selected(left)
    return observe(entry, selected(right))
}
fn apply(a: dict<str, dict<i64, i64>>, b: dict<str, dict<i64, i64>>) -> dict<str, i64> =>
    map(callback, a, b)
"#,
    )]);
    let at = At::new(&program, "apply", 0);
    let run = steps(&program, "apply");
    let [Step::KeyedMap(map)] = run.as_slice() else {
        panic!("{run:?}")
    };
    assert_eq!(
        crate::references::map_split_references(&program, &at.instances, at.body, map),
        [0].into()
    );
}

/// MAP-2, EXPR-7, FN-16: graph and node projections need the split
/// tuple's designation only where the position is used by reference.
#[test]
fn split_tuple_projections_distinguish_reference_and_value_readers() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn elem(items: tuple<i64, i64>, tick: i64) -> ref i64 {
    when modified(tick) { return items[0] }
}
fn observe(ref x: i64, y: i64, ref z: i64) -> i64 {
    when modified(x) && modified(z) && valid(y) { return y }
}
fn callback(a: tuple<i64, i64>, b: tuple<i64, i64>, c: tuple<i64, i64>, tick: i64) -> i64 =>
    observe(a[1], b[0], elem(c, tick))
fn apply(a: dict<str, tuple<i64, i64>>, b: dict<str, tuple<i64, i64>>,
    c: dict<str, tuple<i64, i64>>, tick: i64) -> dict<str, i64> =>
    map(callback, a, b, c, tick)
"#,
    )]);
    let at = At::new(&program, "apply", 0);
    let run = steps(&program, "apply");
    let [Step::KeyedMap(map)] = run.as_slice() else {
        panic!("{run:?}")
    };
    assert_eq!(
        crate::references::map_split_references(&program, &at.instances, at.body, map),
        [0, 2].into()
    );
}

/// MAP-2, TIME-10, FN-16: each nested map is summarized by its own
/// callback, named or anonymous, whichever is written first. Only the
/// split whose nested callback reads a reference needs the entry's
/// designation (#2215).
#[test]
fn nested_anonymous_callbacks_keep_their_own_reference_demand() {
    let plain = "let p = map(fn(v: i64) => plain(v), first)";
    let designated = "let q = map(fn(v: i64) => designations(v), items)";
    let deep = "let q = map(fn(d: dict<i64, i64>) => \
        total(map(fn(v: i64) => designations(v), d)), deep)";
    let deep_plain = "let r = map(fn(d: dict<i64, i64>) => \
        total(map(fn(v: i64) => plain(v), d)), other)";
    for (lets, inputs, expected) in [
        ([plain, designated], "first, items", 1),
        ([designated, plain], "first, items", 1),
        ([deep_plain, deep], "other, deep", 1),
        ([deep, deep_plain], "other, deep", 1),
    ] {
        let nested = inputs.contains("deep");
        let entry = if nested {
            "dict<i64, dict<i64, i64>>"
        } else {
            "dict<i64, i64>"
        };
        let (left, right) = inputs.split_once(", ").unwrap();
        let (one, two) = if nested { ("r", "q") } else { ("p", "q") };
        let source = format!(
            "module m
fn designations(ref data: i64) -> i64 {{
    when modified(data) {{ return 1 }}
}}
fn plain(value: i64) -> i64 {{
    when {{ return value }}
}}
fn total(xs: dict<i64, i64>) -> i64 {{
    when all_valid(xs) {{ return xs[7] }}
}}
fn both(xs: dict<i64, i64>, ys: dict<i64, i64>) -> i64 {{
    when all_valid(xs) && all_valid(ys) {{ return xs[7] + ys[7] }}
}}
fn child({left}: {entry}, {right}: {entry}) -> i64 {{
    {}
    {}
    return both({one}, {two})
}}
fn apply(a: dict<str, {entry}>, b: dict<str, {entry}>) -> dict<str, i64> =>
    map(child, a, b)
",
            lets[0], lets[1]
        );
        let program = program(&[("m.hgl", &source)]);
        let at = At::new(&program, "apply", 0);
        let run = steps(&program, "apply");
        let [Step::KeyedMap(map)] = run.as_slice() else {
            panic!("{run:?}")
        };
        assert_eq!(
            crate::references::map_split_references(&program, &at.instances, at.body, map),
            [expected].into(),
            "{source}"
        );
    }
}

fn check_child(child: &Graph, inputs: &[usize], configured: &[usize]) {
    assert_eq!(child.captures.inputs, inputs);
    assert_eq!(child.captures.configured, configured);
    let ([], wire) = child.call() else {
        panic!("{child:?}")
    };
    assert!(matches!(wire.gives, Some(Output::Returned(_))));
    assert_eq!(child.gives, wire.gives.as_slice());
    let call = match &wire.what {
        Wired::Call { call } => call.as_ref(),
        Wired::Lifted { lifted } => &lifted.call,
        _ => panic!("{wire:?}"),
    };
    assert_eq!(call.inputs.len(), inputs.len() + configured.len());
    for (i, input) in call.inputs.iter().enumerate() {
        assert!(matches!(input.from, Ok(Operand::Input { index }) if index == i));
    }
}

/// MAP-5, MAP-9, FN-3: splits and keys go to the declared slots, and
/// configuration to the parent.
#[test]
fn keyed_slots_bind_in_callback_order() {
    let program = program(&[("m.hgl", SOURCE)]);
    let run = steps(&program, "chosen");
    let [Step::KeyedMap(map)] = run.as_slice() else {
        panic!("{run:?}")
    };
    assert!(!map.positional);
    check_child(&map.child, &[0, 1, 2], &[3]);
    assert!(matches!(
        map.keys.as_ref().unwrap().binding.from,
        Ok(Operand::Local { local: 2 })
    ));
    let MapSource::Whole(offset) = &map.inputs[0].source else {
        panic!()
    };
    assert!(matches!(map.inputs[1].source, MapSource::Key));
    let MapSource::Split(member) = &map.inputs[2].source else {
        panic!()
    };
    let MapSource::Configured(amount) = &map.inputs[3].source else {
        panic!()
    };
    assert!(member.position < amount.position && amount.position < offset.position);
    assert!(matches!(
        member.binding.from,
        Ok(Operand::Local { local: 0 })
    ));
    assert!(matches!(amount.binding.from, Ok(Operand::Value { .. })));
    assert!(matches!(
        offset.binding.from,
        Ok(Operand::Local { local: 1 })
    ));
}

/// RED-5, MAP-6, FN-14, EXPR-2: held capture and seed positions do not replace the nested
/// map's input at the same argument position. Captures follow both slots.
#[test]
fn only_the_outer_call_takes_held_inputs() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "folded", 0);
    let run = wire::held_call(
        &at.site(false, true),
        returned(at.body),
        Held {
            given: &[1, 3],
            ..Held::default()
        },
    )
    .unwrap();
    let [Step::KeyedMap(map), Step::Reduction(fold)] = run.steps.as_slice() else {
        panic!("{run:?}")
    };
    assert!(map.positional);
    let MapSource::Split(items) = &map.inputs[0].source else {
        panic!()
    };
    assert!(matches!(
        items.binding.from,
        Ok(Operand::Local { local: 0 })
    ));
    check_child(&map.child, &[0], &[]);
    assert!(matches!(
        fold.seed.as_ref().unwrap().binding.from,
        Ok(Operand::Input { index: 1 })
    ));
    assert!(matches!(
        fold.list.binding.from,
        Ok(Operand::Temp { name: Temp(0) })
    ));
    assert!(matches!(run.result, Operand::Temp { name: Temp(1) }));
    check_child(&fold.child, &[0, 1, 2], &[3]);
    assert!(matches!(
        fold.captures[0].from,
        Ok(Operand::Local { local: 1 })
    ));
    assert!(matches!(fold.captures[1].from, Ok(Operand::Value { .. })));
}

/// TYPE-14, RED-5: convert a held seed in the parent, before entering the child.
#[test]
fn held_seed_is_widened_in_the_parent() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "widened", 0);
    let run = wire::held_call(
        &at.site(false, true),
        returned(at.body),
        Held {
            given: &[2, 1],
            ..Held::default()
        },
    )
    .unwrap();
    let [Step::Wire(view), Step::Reduction(fold)] = run.steps.as_slice() else {
        panic!("{run:?}")
    };
    assert!(matches!(
        view.what,
        Wired::View {
            of: Ok(Operand::Input { index: 0 }),
            ..
        }
    ));
    assert!(matches!(
        fold.seed.as_ref().unwrap().binding.from,
        Ok(Operand::Temp { name: Temp(0) })
    ));
    assert!(matches!(
        fold.list.binding.from,
        Ok(Operand::Input { index: 1 })
    ));
    check_child(&fold.child, &[0, 1], &[]);
}

/// MAP-2, RED-5, FN-14, FN-16: a whole argument or a capture that reaches a
/// reference reader keeps its designation, and a value route where the
/// callback also projects it. Splits and ordinary inputs take neither.
#[test]
fn whole_inputs_of_a_callback_keep_their_routes() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Pair {
    left: i64
    right: i64
}
fn read(probe: i64, ref whole: Pair, side: i64) -> i64 {
    when modified(whole) && valid(probe) && valid(side) { return side }
}
fn mapped(items: list<i64>, x: Pair, y: Pair, z: i64) -> list<i64> =>
    map(fn(m: i64, p: Pair) => read(m, p, p.left) + read(z, y, m), items, x)
fn folded(items: list<i64>, x: Pair, y: Pair, z: i64) -> i64 =>
    reduce(fn(acc: i64, m: i64) => read(m, x, x.left) + read(z, y, m), items, 0)
"#,
    )]);
    let at = At::new(&program, "mapped", 0);
    let run = steps(&program, "mapped");
    let [Step::KeyedMap(map)] = run.as_slice() else {
        panic!("{run:?}")
    };
    let routes = crate::references::map_references(&program, &at.instances, at.body, map);
    let given = |of: usize| {
        map.inputs
            .iter()
            .position(|input| match &input.source {
                MapSource::Whole(parent) | MapSource::Split(parent) => {
                    matches!(parent.binding.from, Ok(Operand::Local { local, .. }) if local == of)
                }
                MapSource::Captured(from) => {
                    matches!(from, Ok(Operand::Local { local, .. }) if *local == of)
                }
                _ => false,
            })
            .expect("an input for each parameter")
    };
    let (items, x, y, z) = (given(0), given(1), given(2), given(3));
    assert_eq!(routes.preserved, [x, y].into());
    assert_eq!(routes.projected, [x].into());
    assert!(!routes.preserved.contains(&items) && !routes.preserved.contains(&z));

    let at = At::new(&program, "folded", 0);
    let run = steps(&program, "folded");
    let [Step::Wire(_), Step::Reduction(fold)] = run.as_slice() else {
        panic!("{run:?}")
    };
    let routes = crate::references::reduction_references(&program, &at.instances, at.body, fold);
    let given = |of: usize| {
        2 + fold
            .captures
            .iter()
            .position(|input| matches!(input.from, Ok(Operand::Local { local, .. }) if local == of))
            .expect("a capture for each parameter")
    };
    assert_eq!(routes.preserved, [given(1), given(2)].into());
    assert_eq!(routes.projected, [given(1)].into());
}

/// MAP-2, TYPE-14, FN-11: a member of `T` and a whole `T` reach a parameter of
/// `T?`. The child's inputs are of the `T`: a lifted callback binds null for
/// one that is not valid, and a node is given a view of it as a `T?`.
#[test]
fn a_nullable_parameter_takes_a_member_and_a_whole() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn first(member: i64?, whole: i64?) -> i64 => if member == null { 0 } else { member }
fn seen(member: i64?, whole: i64?) -> i64 {
    when valid(member) { return 1 }
}
fn lifted(xs: dict<str, i64>, base: i64) -> dict<str, i64> => map(first, xs, base)
fn node(xs: list<i64>, base: i64) -> list<i64> => map(seen, xs, base)
"#,
    )]);
    let whole = hgl_analyser::Type::Scalar(hgl_analyser::Scalar::I64);
    let mapped = |name: &str| {
        let run = steps(&program, name);
        let [Step::KeyedMap(map)] = run.as_slice() else {
            panic!("{run:?}")
        };
        assert!(matches!(map.inputs[0].source, MapSource::Split(_)));
        assert!(matches!(map.inputs[1].source, MapSource::Whole(_)));
        assert!(map.inputs.iter().all(|input| input.ty == whole));
        map.child.body[0].steps.clone()
    };
    let lifted = mapped("lifted");
    let [Step::Wire(wire)] = lifted.as_slice() else {
        panic!("{lifted:?}")
    };
    let Wired::Lifted { lifted } = &wire.what else {
        panic!("{wire:?}")
    };
    for admit in &lifted.admits {
        let admit = admit.as_ref().unwrap();
        assert_eq!(admit.input, whole);
        assert!(matches!(admit.fallback, Some(Operand::Null {})));
    }
    let node = mapped("node");
    let [Step::Wire(member), Step::Wire(base), Step::Wire(call)] = node.as_slice() else {
        panic!("{node:?}")
    };
    for (index, view) in [member, base].into_iter().enumerate() {
        assert!(matches!(
            &view.what,
            Wired::View { of: Ok(Operand::Input { index: of }), ty: hgl_analyser::Type::Nullable(_) }
                if *of == index
        ));
    }
    assert!(matches!(call.what, Wired::Call { .. }));
}

/// MAP-2, TYPE-12, TYPE-14: where the atomic is in a field of the struct, the
/// `?` of the parameter marks omission. The member and the whole are given to
/// the child as they are, with no view of either as a `T?` (#4107).
#[test]
fn an_omissible_struct_parameter_takes_its_connections_directly() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
struct Box<T> { value: T }
fn seen(member: Box<atomic<Quote>>?, whole: Box<atomic<Quote>>?) -> i64 {
    when valid(member) { return 1 }
}
fn keyed(d: dict<str, Box<atomic<Quote>>>, q: Box<atomic<Quote>>) -> dict<str, i64> => map(seen, d, q)
fn listed(d: list<Box<atomic<Quote>>>, q: Box<atomic<Quote>>) -> list<i64> => map(seen, d, q)
"#,
    )]);
    for name in ["keyed", "listed"] {
        let run = steps(&program, name);
        let [Step::KeyedMap(map)] = run.as_slice() else {
            panic!("{run:?}")
        };
        assert!(matches!(map.inputs[0].source, MapSource::Split(_)));
        assert!(matches!(map.inputs[1].source, MapSource::Whole(_)));
        for input in &map.inputs {
            assert!(
                matches!(input.ty, hgl_analyser::Type::Named { .. }),
                "{name}: {}",
                input.ty
            );
        }
        check_child(&map.child, &[0, 1], &[]);
    }
}

const NO_RESULT: &str = r#"module m
publish audit(event: i64)
fn noted(key: str, value: i64) { when { debug_print("{} {}", key, value) } }
const fn printed(value: i64) { debug_print("{}", value) }
fn beside(all: dict<i64, i64>, value: i64?) { when valid([]) { debug_print("{}", valid(value)) } }
fn by_key(items: dict<str, i64>) { map(noted, items) }
fn by_position(items: list<i64>) { map(printed, items) }
fn published(items: dict<str, i64>) { map(audit, items) }
fn split_second(all: dict<i64, i64>, items: dict<str, i64>) { map(beside, all, items) }
fn captured(items: dict<str, i64>, by: i64) { map(fn(value: i64) { noted("x", value * by) }, items) }
"#;

/// MAP-1, MAP-4, MAP-10, FN-14, SVC-51: a map of a function that gives no result
/// is a statement. Its child gives nothing, and its form and key type come from
/// the candidate and the first split dictionary, not from a result.
#[test]
fn a_map_with_no_result_is_a_statement() {
    let program = program(&[("m.hgl", NO_RESULT)]);
    for (graph, positional, sources) in [
        ("by_key", false, "key split"),
        ("by_position", true, "split"),
        ("published", false, "split"),
        ("split_second", false, "whole split"),
        ("captured", false, "split captured"),
    ] {
        let run = At::new(&program, graph, 0).lower(0).steps;
        let [.., Step::KeyedMap(map)] = run.as_slice() else {
            panic!("{graph}: {run:?}")
        };
        assert!(map.gives.is_none(), "{graph}");
        assert!(map.child.gives.is_empty(), "{graph}");
        assert!(map.child.call().1.gives.is_none(), "{graph}");
        assert_eq!(map.positional, positional, "{graph}");
        let given: Vec<_> = map
            .inputs
            .iter()
            .map(|input| match input.source {
                MapSource::Key => "key",
                MapSource::Split(_) => "split",
                MapSource::Whole(_) => "whole",
                MapSource::Configured(_) => "config",
                MapSource::Captured(_) => "captured",
            })
            .collect();
        assert_eq!(given.join(" "), sources, "{graph}");
        assert_eq!(run.last().and_then(Step::temp).map(|temp| temp.0), None);
    }
}

/// ERR-8.6: the map belongs to the captured part. Only its dictionary
/// crosses the boundary, so a restart makes all member graphs afresh.
#[test]
fn capture_owns_the_keyed_map() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn price(x: i64) -> i64 { when { return 10 // x } }
fn whole(xs: dict<str, i64>) -> dict<str, i64> => capture(map, price, xs).value
"#,
    )]);
    let run = steps(&program, "whole");
    let [Step::Wire(boundary), Step::Wire(_)] = run.as_slice() else {
        panic!("{run:?}")
    };
    let Wired::Capture { capture } = &boundary.what else {
        panic!("{boundary:?}")
    };
    assert_eq!(capture.inputs.len(), 1);
    let ([Step::KeyedMap(map)], terminal) = capture.child.call() else {
        panic!("{:?}", capture.child)
    };
    assert!(matches!(terminal.gives, Some(Output::Returned(_))));
    let MapSource::Split(parent) = &map.inputs[0].source else {
        panic!("{map:?}")
    };
    assert!(matches!(
        parent.binding.from,
        Ok(Operand::Input { index: 0 })
    ));
}

/// MAP-1, MAP-2, MAP-4, MAP-9: a set splits for a parameter that is its member,
/// the atomic of it or the `T?` of one, and gives the key type. One of the
/// parameter's own type goes whole to each child.
#[test]
fn a_map_splits_a_set_for_its_member() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Pair { first: i64 }
fn price(id: str) -> i64 { when { return 1 } }
fn worth(pair: atomic<Pair>) -> i64 { when { return 1 } }
fn sized(id: str?, size: i64?) -> i64 { when valid([]) { return 1 } }
fn after(all: set<i64>, key: str, id: str) { when { debug_print("{}", id) } }
fn plain(wanted: set<str>) -> dict<str, i64> => map(price, wanted)
fn atomics(wanted: set<Pair>) -> dict<Pair, i64> => map(worth, wanted)
fn beside(wanted: set<str>, sizes: dict<str, i64>) -> dict<str, i64> => map(sized, wanted, sizes)
fn chosen(wanted: set<str>, only: set<str>) -> dict<str, i64> => map{keys: only}(price, wanted)
fn told(all: set<i64>, wanted: set<str>) { map(after, all, wanted) }
"#,
    )]);
    for (graph, sources, keys) in [
        ("plain", "set", false),
        ("atomics", "set", false),
        ("beside", "set split", false),
        ("chosen", "set", true),
        ("told", "whole key set", false),
    ] {
        let run = At::new(&program, graph, 0).lower(0).steps;
        // A returned map is followed by the step that names it the result.
        let map = run.iter().find_map(|step| match step {
            Step::KeyedMap(map) => Some(map),
            _ => None,
        });
        let map = map.unwrap_or_else(|| panic!("{graph}: {run:?}"));
        assert!(!map.positional, "{graph}");
        assert_eq!(map.keys.is_some(), keys, "{graph}");
        let given: Vec<_> = map
            .inputs
            .iter()
            .map(|input| match &input.source {
                MapSource::Key => "key",
                source if source.split_set().is_some() => "set",
                MapSource::Split(_) => "split",
                MapSource::Whole(_) => "whole",
                other => panic!("{graph}: {other:?}"),
            })
            .collect();
        assert_eq!(given.join(" "), sources, "{graph}");
    }
}

/// MAP-2, FN-16: a reference reader takes the designation of its member, which
/// the map's own dictionary holds. No child designates a part of the set, so
/// the enclosing map does not need the entry that the set is.
#[test]
fn a_split_set_is_not_designated_by_its_reader() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn observe(ref id: str) -> i64 { when modified(id) { return 1 } }
fn one(wanted: set<str>) -> dict<str, i64> => map(observe, wanted)
fn rows(all: dict<str, set<str>>) -> dict<str, dict<str, i64>> => map(one, all)
"#,
    )]);
    for (graph, designated) in [("one", vec![0]), ("rows", vec![])] {
        let at = At::new(&program, graph, 0);
        let run = steps(&program, graph);
        let [Step::KeyedMap(map)] = run.as_slice() else {
            panic!("{graph}: {run:?}")
        };
        let found = crate::references::map_split_references(&program, &at.instances, at.body, map);
        assert_eq!(found.into_iter().collect::<Vec<_>>(), designated, "{graph}");
    }
}

/// MAP-5, EXPR-2, MAP-9: the join that the source says, and the inputs in the order
/// written, whatever the callback's. The key is none of them.
#[test]
fn a_target_is_told_the_join_and_the_order() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn both(x: i64, key: str, y: i64) -> i64 => x + y
fn plain(a: dict<str, i64>, b: dict<str, i64>) -> dict<str, i64> => map(both, y: b, x: a)
fn outer(a: dict<str, i64>, b: dict<str, i64>) -> dict<str, i64> => map{join: .outer}(both, a, b)
fn left(a: dict<str, i64>, b: dict<str, i64>) -> dict<str, i64> => map{join: .left}(both, a, b)
fn keyed(a: dict<str, i64>, b: i64, k: set<str>) -> dict<str, i64> => map{keys: k}(both, a, b)
fn chosen(a: dict<str, i64>, b: dict<str, i64>, const by: Join) -> dict<str, i64> =>
    map{join: by}(both, a, b)
fn lone(a: dict<str, i64>, b: i64) -> dict<str, i64> => map{join: .outer}(both, a, b)
"#,
    )]);
    for (name, join, order, members) in [
        (
            "plain",
            Some(Join::Inner),
            [2, 0],
            Some(Membership::Joined(Join::Inner)),
        ),
        (
            "outer",
            Some(Join::Outer),
            [0, 2],
            Some(Membership::Joined(Join::Outer)),
        ),
        (
            "left",
            Some(Join::Left),
            [0, 2],
            Some(Membership::Joined(Join::Left)),
        ),
        ("keyed", None, [0, 2], Some(Membership::Given)),
        ("chosen", None, [0, 2], None),
        ("lone", Some(Join::Outer), [0, 2], Some(Membership::Only)),
    ] {
        let run = steps(&program, name);
        let [Step::KeyedMap(map)] = run.as_slice() else {
            panic!("{run:?}")
        };
        assert_eq!(map.known_join(), join, "{name}");
        assert_eq!(map.evaluation_order(), order, "{name}");
        assert_eq!(map.membership(), members, "{name}");
        // EXPR-2: the keys stand among the inputs by their own place.
        let (mut slots, mut places) = (Vec::new(), Vec::new());
        for operand in map.operands() {
            places.push(match operand {
                MapOperand::Keys(keys) => keys.position,
                MapOperand::Input(slot) => {
                    slots.push(slot);
                    match &map.inputs[slot].source {
                        MapSource::Split(from) | MapSource::Whole(from) => from.position,
                        other => panic!("{other:?}"),
                    }
                }
            });
        }
        assert_eq!(slots, order, "{name}");
        assert_eq!(places.len(), 2 + usize::from(map.keys.is_some()), "{name}");
        assert!(places.is_sorted(), "{name}: {places:?}");
    }
}

/// ERR-8.3, MAP-2, TIME-10: a whole ref argument watches its designation.
/// A lexical capture watches its value even when forwarded by ref.
#[test]
fn captured_map_watches_the_outer_connection() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn check_ref(x: i64, ref a: i64) -> i64 {
    when { return (12 // x) + (if valid(a) { 1 } else { 0 }) }
}
fn whole(xs: dict<str, i64>, a: i64) -> dict<str, i64> =>
    capture(map, check_ref, xs, a).value
fn free(xs: dict<str, i64>, a: i64) -> dict<str, i64> =>
    capture(map, fn(x: i64) -> i64 => check_ref(x, a), xs).value
"#,
    )]);
    for (name, on_value) in [("whole", false), ("free", true)] {
        let run = steps(&program, name);
        let [Step::Wire(boundary), Step::Wire(_)] = run.as_slice() else {
            panic!("{run:?}")
        };
        let Wired::Capture { capture } = &boundary.what else {
            panic!("{boundary:?}")
        };
        let watches: Vec<_> = capture
            .inputs
            .iter()
            .map(|input| input.restart_on_value)
            .collect();
        assert_eq!(watches, [true, on_value], "{name}");
    }
}

/// RED-1, RED-4, RED-6: the values of a dictionary are reduced in any grouping, by a
/// value function as by a graph, and the identity keeps its own type.
#[test]
fn a_dictionary_is_reduced_by_any_function() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn plus(a: i64, b: i64) -> i64 => a + b
fn lifted(xs: dict<str, i64>, zero: i64?) -> i64 =>
    reduce{associative: true, commutative: true}(plus, zero: zero, items: xs)
fn graph(xs: dict<str, i64>, by: i64) -> i64 =>
    reduce{associative: true, commutative: true}(fn(a: i64, b: i64) => a + b * by, xs)
"#,
    )]);
    let run = steps(&program, "lifted");
    let [Step::Reduction(fold)] = run.as_slice() else {
        panic!("{run:?}")
    };
    assert!(fold.tree && !fold.gaps_as_null);
    let seed = fold.seed.as_ref().unwrap();
    assert!(seed.position < fold.list.position);
    assert!(matches!(seed.binding.ty, hgl_analyser::Type::Nullable(_)));
    assert!(matches!(fold.child.call().1.what, Wired::Lifted { .. }));
    let run = steps(&program, "graph");
    let [Step::Reduction(fold)] = run.as_slice() else {
        panic!("{run:?}")
    };
    assert!(fold.seed.is_none());
    check_child(&fold.child, &[0, 1, 2], &[]);
}

/// MAP-2, MAP-7, MAP-9, FN-14: a call of core's own map over lists of a fixed size says
/// how each position obtains what the function takes. A growing list has a step of its own.
#[test]
fn a_fixed_map_names_its_inputs() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn placed(x: i64, key: i64, by: i64, const more: i64) -> i64 => key * by + x + more
fn check(x: i64) { when { let quotient = 7 // x } }
fn placing(xs: list<i64, 3>, by: i64) -> list<i64, 3> => map(placed, by: by, x: xs, more: 2)
fn above(xs: list<i64, 2>, by: i64) -> list<i64, 2> => map(fn(x: i64) => x + by, xs)
fn checks(xs: list<i64, 2>) { map(check, xs) }
const fn choose(n: i64) -> Join {
    let quotient = 7 // n
    return .left
}
fn same(x: i64) -> i64 => x
fn known(xs: list<i64, 2>) -> list<i64, 2> => map{join: .outer}(same, xs)
fn picked(xs: list<i64, 2>, const n: i64) -> list<i64, 2> => map{join: choose(n)}(same, xs)
"#,
    )]);
    let map = |name: &str| {
        // MAP-10, FN-7: a map of a function with no result gives none, so it is
        // a statement and no returned value.
        let run = match name {
            "checks" => At::new(&program, name, 0).lower(0).steps,
            _ => steps(&program, name),
        };
        let mut calls = run.iter().filter_map(|step| match step {
            Step::Wire(wire) => match &wire.what {
                Wired::Call { call, .. } => Some(call.clone()),
                _ => None,
            },
            _ => None,
        });
        let call = calls.next().unwrap_or_else(|| panic!("{run:?}"));
        let map = call.positions.clone().unwrap_or_else(|| panic!("{call:?}"));
        // Each argument that is named is an input of the call.
        for input in &map.inputs {
            if let FixedSource::Split(source)
            | FixedSource::Whole(source)
            | FixedSource::Configured(source) = input.source
            {
                assert!(
                    call.inputs
                        .iter()
                        .any(|input| input.written == Some(source))
                );
            }
        }
        map
    };
    let placing = map("placing");
    assert_eq!(placing.count, 3);
    let [
        FixedSource::Split(x),
        FixedSource::Key,
        FixedSource::Whole(by),
        FixedSource::Configured(more),
    ] = placing
        .inputs
        .iter()
        .map(|input| &input.source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("{placing:?}")
    };
    assert!(by < x && x < more);
    check_child(&placing.child, &[0, 1, 2], &[3]);
    let above = map("above");
    assert!(matches!(above.inputs[1].source, FixedSource::Captured(_)));
    assert!(above.gives.is_some());
    assert!(map("checks").gives.is_none());
    // EXPR-2, MAP-5: a target is told of a join that it has to evaluate.
    assert_eq!(placing.join, Some(Join::Inner));
    assert_eq!(map("known").join, Some(Join::Outer));
    assert_eq!(map("picked").join, None);
}

/// RED-3, RED-5: a call of core's own fold over a list of a fixed size says what it
/// combines, and whether from the first valid member. One that takes each position as
/// null or a value has a body alone.
#[test]
fn a_fixed_fold_names_its_combiner() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn digits(total: i64, digit: i64) -> i64 { when valid(total, digit) { return total * 10 + digit } }
const fn or_zero(total: i64, digit: i64?) -> i64 => if digit == null { total } else { total + digit }
fn tree(xs: list<i64, 3>) -> i64 => reduce{associative: true}(digits, xs)
fn ordered(xs: list<i64, 3>, zero: i64) -> i64 => reduce(digits, zero: zero, items: xs)
fn shared(xs: list<i64, 3>, by: i64) -> i64 => reduce(fn(a: i64, b: i64) => a + b * by, xs, 0)
fn nullable(xs: list<i64, 3>) -> i64 => reduce(or_zero, xs, 0)
"#,
    )]);
    let fold = |name: &str| {
        let run = steps(&program, name);
        let calls: Vec<_> = run
            .iter()
            .filter_map(|step| match step {
                Step::Wire(wire) => match &wire.what {
                    Wired::Call { call, .. } => Some(call.fold.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let [fold] = calls.as_slice() else {
            panic!("{run:?}")
        };
        fold.clone()
    };
    let tree = fold("tree").unwrap();
    assert!(tree.tree && tree.zero.is_none() && tree.captures.is_empty());
    check_child(&tree.child, &[0, 1], &[]);
    let ordered = fold("ordered").unwrap();
    assert!(!ordered.tree && ordered.zero.unwrap() < ordered.items);
    let shared = fold("shared").unwrap();
    assert_eq!(shared.captures.len(), 1);
    check_child(&shared.child, &[0, 1, 2], &[]);
    assert!(fold("nullable").is_none());
}
