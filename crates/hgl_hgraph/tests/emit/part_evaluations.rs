//! Which results with parts one evaluation holds the writes of (TIME-7, END-5), and
//! that a node that writes each place once is written as it was.

use super::module;

const TYPES: &str = "module m
struct Pair { a: i64
    b: i64 }
struct Grown { xs: list<i64>
    tag: i64 }
struct Box<T> { value: T }
struct Recent { last: rolling_window<i64, 3, 1>
    tag: i64 }
";

/// A node of the result `ty` that returns what it has assigned to `out`.
fn twice(ty: &str) -> String {
    module(&format!(
        "{TYPES}export fn twice(x: {ty}) -> {ty} {{
    inject out
    when all_valid(x) {{
        out = x
        return x
    }}
}}
"
    ))
}

/// TIME-7: one builder stands for `out`, and nothing publishes beside it.
#[test]
fn repeated_writes_of_a_result_with_parts_share_an_evaluation() {
    for (ty, form) in [
        ("Pair", "Parts"),
        ("tuple<i64, Pair>", "Parts"),
        ("list<i64, 2>", "Parts"),
        ("list<Pair, 2>", "Parts"),
        ("Pair?", "Parts"),
        // TYPE-16b: a delta held as a value is one endpoint.
        ("Box<delta<set<str>>>", "Parts"),
        ("dict<str, Box<delta<set<str>>>>", "Keyed"),
        ("dict<str, Pair>", "Keyed"),
        ("dict<str, tuple<i64, i64>>", "Keyed"),
        ("dict<str, list<i64, 2>>", "Keyed"),
        ("dict<str, dict<str, Pair>>", "Keyed"),
        // TYPE-16e: the length of a list that grows is held too.
        ("list<i64>", "Parts"),
        ("list<list<i64>>", "Parts"),
        ("list<Grown, 2>", "Parts"),
        ("Grown", "Parts"),
        ("dict<str, list<i64>>", "Keyed"),
        // TYPE-11: and the last arrival at each window in a part.
        ("Recent", "Parts"),
        ("list<rolling_window<i64, 3, 1>>", "Parts"),
        ("list<rolling_window<i64, 2us, 0s>, 1>", "Parts"),
        ("dict<str, rolling_window<i64, 3, 1>>", "Keyed"),
    ] {
        let unit = twice(ty);
        let made = format!("::hglrt::{form}Evaluation<decltype(out_)>");
        assert_eq!(unit.matches(&made).count(), 1, "{ty}:\n{unit}");
        assert_eq!(unit.matches("Evaluation<").count(), 1, "{ty}:\n{unit}");
        let (before, held) = unit
            .split_once("_evaluation_.run([&](auto& out_) {")
            .unwrap_or_else(|| panic!("{ty}:\n{unit}"));
        let (_, after) = held.split_once("\n        }").expect("its end");
        assert!(
            !before.contains("publish(out_") && !after.contains("publish(out_"),
            "{ty}:\n{unit}"
        );
    }
}

/// TIME-7, TYPE-16e: two positions of a list that grows can move its length twice, so
/// they are held, also where no write shares a position with another.
#[test]
fn positions_of_a_list_that_grows_are_held() {
    let unit = asking(
        "list<i64>",
        "out[0] = x
        out[3] = x",
    );
    super::in_order(
        &unit,
        &[
            "::hglrt::PartsEvaluation<decltype(out_)> parts_evaluation_{out_};",
            "::hglrt::out_position(out_, 0, ",
            "::hglrt::out_position(out_, 3, ",
        ],
    );
    let once = asking("list<i64>", "out[3] = x");
    assert!(!once.contains("Evaluation<"), "{once}");
}

/// TIME-7, point 5 of #2026: a node with one write needs no builder. This is the
/// whole of its handler, which is the same text without the builder in the target.
#[test]
fn a_node_with_one_write_is_unchanged() {
    for (write, text) in [
        ("return delta<Pair>(a: x)", "::hglrt::publish(out_, "),
        (
            "out.a = x",
            "::hglrt::publish(::hglrt::child<0>(out_), ::hglrt::checked_whole(x_hgl));",
        ),
    ] {
        let unit = module(&format!(
            "{TYPES}export fn once(x: i64) -> Pair {{
    inject out
    when {{ {write} }}
}}
"
        ));
        assert!(!unit.contains("Evaluation<"), "{unit}");
        assert_eq!(unit.matches("::hglrt::publish(").count(), 1, "{unit}");
        assert!(unit.contains(text), "{unit}");
    }
}

/// TIME-7, point 5 of #2026: nor does one that writes each of its parts once.
#[test]
fn a_node_that_writes_each_place_once_is_unchanged() {
    let unit = module(&format!(
        "{TYPES}export fn once(x: i64) -> Pair {{
    inject out
    when {{
        if x > 0 {{ return Pair(a: x, b: 2) }}
        out.a = x
        out.b = 3
    }}
}}
"
    ));
    assert!(!unit.contains("Evaluation<"), "{unit}");
    super::in_order(
        &unit,
        &[
            "::hglrt::publish(out_, ",
            "return;",
            "::hglrt::publish(::hglrt::child<0>(out_), ::hglrt::checked_whole(x_hgl));",
            "::hglrt::publish(::hglrt::child<1>(out_), 3);",
        ],
    );
}

/// END-11, TIME-7: a part that is written and cleared is held, and its handlers'
/// statements are written as they are in any node.
#[test]
fn a_part_written_and_cleared_is_held() {
    let unit = module(&format!(
        "{TYPES}export fn cleared(x: i64) -> Pair {{
    inject out
    when {{
        out.a = x
        if x == 1 {{ invalidate(out.a) }}
    }}
}}
"
    ));
    super::in_order(
        &unit,
        &[
            "::hglrt::PartsEvaluation<decltype(out_)> parts_evaluation_{out_};",
            "parts_evaluation_.run([&](auto& out_) {",
            "::hglrt::publish(::hglrt::child<0>(out_), ",
            "invalidated_.part(out_, {0}, ",
        ],
    );
}

/// TIME-9: a part of `out` is asked through the view its writes go to, held by an
/// evaluation or not.
#[test]
fn a_part_of_the_result_is_asked_where_it_is_written() {
    for (ty, body, held, asked) in [
        (
            "Pair",
            "out.a = x
        if x == 1 { invalidate(out.a) }
        if !valid(out.a) { out.b = 1 }",
            true,
            "::hglrt::fn_valid(::hglrt::child<0>(out_))",
        ),
        (
            "Pair",
            "if !valid(out.a) { out.a = x }",
            false,
            "::hglrt::fn_valid(::hglrt::child<0>(out_))",
        ),
        (
            "dict<str, Pair>",
            "out[\"k\"] = Pair(a: x, b: x)
        let whole = all_valid(out[\"k\"])",
            false,
            "::hglrt::fn_all_valid(::hglrt::keyed_child(out_, ",
        ),
    ] {
        let unit = asking(ty, body);
        assert!(unit.contains(asked), "{ty}:\n{unit}");
        assert_eq!(unit.contains("Evaluation<"), held, "{ty}:\n{unit}");
    }
}

/// TIME-9: the node's own writes do not move `last_modified` of a part, so a node
/// that asks for it holds even a single write.
#[test]
fn a_node_that_asks_for_the_time_of_a_part_holds_its_writes() {
    for (ty, body, form, asked) in [
        (
            "Pair",
            "out.a = x
        let before = last_modified(out.a)",
            "Parts",
            "::hglrt::fn_last_modified(::hglrt::child<0>(out_))",
        ),
        (
            "dict<str, Pair>",
            "out[\"k\"] = Pair(a: x, b: x)
        let before = last_modified(out[\"k\"])",
            "Keyed",
            "::hglrt::fn_last_modified(::hglrt::keyed_child(out_, ",
        ),
        (
            "Grown",
            "out.tag = x
        let before = last_modified(out.tag)",
            "Parts",
            "::hglrt::fn_last_modified(::hglrt::child<1>(out_))",
        ),
    ] {
        let unit = asking(ty, body);
        let made = format!("::hglrt::{form}Evaluation<decltype(out_)>");
        assert!(unit.contains(&made), "{ty}:\n{unit}");
        assert!(unit.contains(asked), "{ty}:\n{unit}");
    }
}

/// TIME-9: a native borrows a part of `out`, of any form, through the view that its
/// writes go to, held by an evaluation or not.
#[test]
fn a_native_borrows_a_part_of_the_result() {
    const PAIR: &str = "Pair(a: x, b: x)";
    const ENTRY: &str = "{\"k\": Pair(a: x, b: x)}";
    for (ty, whole, part, view) in [
        ("Pair", PAIR, "out.a", "::hglrt::child<0>(out_)"),
        (
            "Pair?",
            PAIR,
            "out.a",
            "::hglrt::child<0>(::hglrt::held_view(out_))",
        ),
        ("list<i64, 2>", "[x, x]", "out[0]", "::hglrt::child(out_, 0"),
        (
            "dict<str, Pair>",
            ENTRY,
            "out[\"k\"]",
            "::hglrt::keyed_child(out_, ",
        ),
        (
            "dict<str, Pair>",
            ENTRY,
            "out[\"k\"].a",
            "::hglrt::child<0>(::hglrt::keyed_child(out_, ",
        ),
    ] {
        for (body, held) in [
            (format!("if !peek({part}) {{ out = {whole} }}"), false),
            (
                format!("out = {whole}\n        if peek({part}) {{ invalidate(out) }}"),
                true,
            ),
        ] {
            let text = asking_source(ty, &body);
            let unit = peeking_unit(&text, &format!("{part} of {ty}"));
            assert!(
                unit.contains(&format!("::hglrt::fn_peek({view}")),
                "{part} of {ty}:\n{unit}"
            );
            assert_eq!(
                unit.contains("Evaluation<"),
                held,
                "{part} of {ty}:\n{unit}"
            );
        }
    }
}

/// The C++ node of a function `priced` with the result `ty` and the handler `body`,
/// which may call a core native that writes an endpoint or one that only reads
/// it. With `named` the code has source positions.
#[track_caller]
fn lending_node(ty: &str, body: &str, named: bool) -> String {
    let natives = "module core part lending\n\
         export native const fn set_both(var target: endpoint<i64>, a: i64, b: i64)\n\
         export native const fn seen(target: endpoint<i64>, a: i64, b: i64) -> bool\n";
    let source = format!(
        "module m\nexport fn priced(x: i64, y: i64) -> {ty} {{\n    inject out\n    \
         when {{\n        {body}\n    }}\n}}\n"
    );
    let emitted = super::emit_named(
        &[("lending.hgl", natives), ("m.hgl", &source)],
        &|name| ["fn_set_both", "fn_seen"].contains(&name) || hgl_hgraph::runtime::provides(name),
        named,
    );
    assert_eq!(emitted.reported, Vec::<String>::new(), "{body}");
    let unit = emitted.module_cpp("m");
    let node = unit.split_once("namespace n_::priced_hgl\n{\n");
    let node = node.and_then(|(_, rest)| rest.split_once("}  // namespace n_::priced_hgl"));
    node.unwrap_or_else(|| panic!("no node in\n{unit}"))
        .0
        .to_string()
}

/// C++ without its indent, its empty lines and its `#line`s.
fn unplaced(text: &str) -> String {
    let lines = text.lines().map(str::trim);
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with("#line "));
    lines.map(|line| format!("{line}\n")).collect()
}

/// FN-15, EXPR-2, ERR-17.3: a provider writes through the endpoint that it is
/// given, so a call whose arguments are kept in order holds it by a reference
/// that is not `const`, before the arguments after it. One that only reads has
/// a `const` one (TIME-9). `lent_outputs_tests.cpp` of the runtime compiles the nodes
/// that write, and runs them.
#[test]
fn a_lent_output_kept_in_order_can_be_written() {
    const WHOLE: &str = "out = 1\n        set_both(out, x // y, y // x)";
    const PART: &str = "out[0] = 1\n        set_both(out[0], x // y, y // x)";
    const READ: &str = "out = 1\n        if seen(out, x // y, y // x) { out = 2 }";
    let compiled = unplaced(hgl_test_paths::fixture!(
        "runtime/hgraph/tests/lent_outputs.inc"
    ));
    let (writes, reads) = ("auto&& argument_", "const auto& argument_");
    for (ty, body, view, case) in [
        ("i64", WHOLE, "out_", Some("whole")),
        (
            "tuple<i64, i64>",
            PART,
            "::hglrt::child<0>(out_)",
            Some("part"),
        ),
        ("i64", READ, "out_", None),
    ] {
        let (held, call) = match case {
            Some(_) => (writes, "::hglrt::fn_set_both(argument_"),
            None => (reads, "::hglrt::fn_seen(argument_"),
        };
        // With source positions, and without them.
        for (named, suffix) in [(true, "_with_positions"), (false, "")] {
            let node = lending_node(ty, body, named);
            // Short lines, as a test's log cuts a long one.
            let shown = unplaced(&node).replace("; ", ";\n");
            assert!(node.contains(held), "no `{held}` in\n{shown}");
            assert_eq!(node.contains(reads), case.is_none(), "{shown}");
            let given = format!(" = {view};");
            let integer = "const ::hgraph::Int argument_";
            // `x // y`, and then `y // x`.
            let (x, y) = ("(x_hgl)", "(y_hgl)");
            super::in_order(&node, &[held, &given, integer, x, y, integer, y, x, call]);
            if let Some(case) = case {
                let written = format!("namespace {case}{suffix}\n{{\n{}}}\n", unplaced(&node));
                assert!(
                    compiled.contains(&written),
                    "lent_outputs.inc has another `{case}{suffix}` than\n{shown}"
                );
            }
        }
    }
}

/// ERR-17.3, FN-15: where nothing but the lent endpoint counts as one that can fail,
/// only source positions keep the arguments in order, and the provider can write
/// what it is given in either form.
#[test]
fn source_positions_alone_keep_a_lent_output_in_order() {
    let body = "out = 1\n        set_both(out, x, y)";
    let held = lending_node("i64", body, true);
    let call = "::hglrt::fn_set_both(argument_";
    super::in_order(&held, &["auto&& argument_", " = out_;", call]);
    assert!(!held.contains("const auto& argument_"), "{held}");
    let nested = lending_node("i64", body, false);
    assert!(nested.contains("::hglrt::fn_set_both(out_, "), "{nested}");
    assert!(!nested.contains("argument_"), "{nested}");
}

/// FN-15: the view of a part is a temporary, which the `E&` of a provider does not take, so
/// it is held also where nothing keeps the arguments in order. `lent_outputs_tests.cpp`
/// compiles and runs the node that is given `x` and `y`.
#[test]
fn a_part_that_a_native_writes_is_always_held() {
    for given in ["1, 2", "x, y"] {
        let body = format!("out[0] = 1\n        set_both(out[0], {given})");
        let node = lending_node("tuple<i64, i64>", &body, false);
        let shown = unplaced(&node).replace("; ", ";\n");
        let view = " = ::hglrt::child<0>(out_);";
        let call = "::hglrt::fn_set_both(argument_";
        super::in_order(&node, &["auto&& argument_", view, call]);
        if given == "x, y" {
            let compiled = unplaced(hgl_test_paths::fixture!(
                "runtime/hgraph/tests/lent_outputs.inc"
            ));
            let written = format!("namespace part_alone\n{{\n{}}}\n", unplaced(&node));
            assert!(
                compiled.contains(&written),
                "lent_outputs.inc has another `part_alone` than\n{shown}"
            );
        }
    }
}

/// The C++ of the module `m` in `source`, which reports nothing: a program with a
/// core native `peek` that borrows an endpoint, and a runtime that defines it. `case`
/// names the case in a failure.
#[track_caller]
pub(super) fn peeking_unit(source: &str, case: &str) -> String {
    let emitted = super::emit_with(
        &[
            (
                "peek.hgl",
                "module core part peeking\n\
                 export native const fn peek<T>(input: endpoint<T>) -> bool\n",
            ),
            ("m.hgl", source),
        ],
        &|name| name == "fn_peek" || hgl_hgraph::runtime::provides(name),
    );
    assert_eq!(emitted.reported, Vec::<String>::new(), "{case}");
    emitted.module_cpp("m")
}

/// A program whose node of the result `ty` runs `body`.
fn asking_source(ty: &str, body: &str) -> String {
    format!(
        "{TYPES}export fn asking(x: i64) -> {ty} {{
    inject out
    when {{
        {body}
    }}
}}
"
    )
}

/// The C++ of [`asking_source`].
fn asking(ty: &str, body: &str) -> String {
    module(&asking_source(ty, body))
}
