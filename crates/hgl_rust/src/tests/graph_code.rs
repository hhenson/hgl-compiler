//! The ordinary code of a graph (FN-3): its statements, its settings, its loops, and an
//! ordinary value as a connection.

use super::hooks::blocked;
use super::module;

/// What the function `name` has in `text`.
fn function<'t>(text: &'t str, name: &str) -> &'t str {
    let (_, body) = text.split_once(&format!("fn {name}(")).unwrap();
    body.split_once("\n}\n").unwrap().0
}

/// Holds `body` to have `parts`, in this order.
fn in_order(body: &str, parts: &[&str]) {
    let mut rest = body;
    for part in parts {
        let Some((_, after)) = rest.split_once(part) else {
            panic!("{part}\n{body}");
        };
        rest = after;
    }
}

/// EXPR-3, EXPR-18, GEN-20, FN-3: each statement stands where it is written, and a failure of
/// one leaves the graph before the next.
#[test]
fn a_graph_runs_its_statements_in_order() {
    let (text, said) = module(
        "module m
const fn twice(n: i64) -> i64 => n * 2
fn taken(x: i64, const n: i64) -> i64 => x
fn all(x: i64, const n: i64) -> i64 {
    let by = twice(n)
    var sizes = [by, 2]
    sizes[0] = 3
    var later: i64
    later = sizes[0]
    later += 1
    debug_print(\"open\")
    return taken(x, later)
}
",
    );
    assert_eq!(said, [""; 0]);
    let left = "wiring.fail(fault); return wiring.replay::<i64>(vec![]); }";
    in_order(
        function(&text, "all"),
        &[
            "let by: i64 = {",
            left,
            "let mut sizes: ::std::vec::Vec<i64> = {",
            left,
            "let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {",
            left,
            "let mut later: i64 = ::std::default::Default::default();",
            "later = ",
            left,
            "later = ",
            left,
            "debug_print",
            left,
            "crate::taken(wiring, x, later)",
        ],
    );
}

/// EXPR-2, FN-1, TYPE-14: a setting that is worked out keeps its turn, and has the type of
/// its parameter. A graph takes a list, a dictionary, an enum and a `T?`.
#[test]
fn a_setting_is_worked_out_in_its_turn() {
    let (text, said) = module(
        "module m
enum Side { buy, sell }
fn graph(x: i64, const sizes: list<i64>, const book: dict<str, i64>, const side: Side, const top: i64?) -> i64 => x
fn calls(x: i64, const n: i64) -> i64 =>
    graph(x, top: n + 1, side: .sell, book: {\"a\": n}, sizes: [n, 3])
fn empty(x: i64) -> i64 => graph(x, [], {:}, .buy, null)
",
    );
    assert_eq!(said, [""; 0]);
    in_order(
        function(&text, "calls"),
        &[
            "let default_arg_4 = {",
            "::std::option::Option<i64>",
            "let default_arg_3 = {",
            "let default_arg_2 = {",
            "let default_arg_1 = {",
            "wiring.enter_graph(",
            "(wiring, x, default_arg_1, default_arg_2, default_arg_3, default_arg_4)",
        ],
    );
    assert!(
        function(&text, "empty").contains("default_arg_3, ::std::option::Option::None)"),
        "{text}"
    );
}

/// FN-1, FN-3: a node and a lifted function keep an enum and a list of scalars in the key by
/// which equal calls are one node. A setting of another type is refused.
#[test]
fn a_shared_call_has_an_enum_or_a_list_in_its_key() {
    let (text, said) = module(
        "module m
enum Side { buy, sell }
fn node(x: i64, const side: Side, const sizes: list<f64>, const names: list<str>) -> i64 {
    when { return if side == .buy { x } else { x + len(names) } }
}
const fn lifts(x: i64, sizes: list<i64>) -> i64 => x + sizes[0]
fn calls(x: i64) -> i64 => node(lifts(x, [1, 2]), .buy, [1.0], [\"a\"])
fn book(x: i64, const held: dict<str, i64>) -> i64 { when { return x } }
",
    );
    assert_eq!(said, ["8: the type `dict<str, i64>` of the setting"]);
    let bits = "::hgl_engine::Wiring::setting_bits";
    let list = format!("sizes.iter().copied().map({bits}).collect::<::std::vec::Vec<u64>>()");
    let node = function(&text, "node");
    assert!(
        node.contains(&format!("({bits}(side), {list}, names.clone(), )")),
        "{node}"
    );
    let lifted =
        format!("settings_value.p1.iter().copied().map({bits}).collect::<::std::vec::Vec<u64>>()");
    assert!(function(&text, "calls").contains(&lifted), "{text}");
}

/// CTRL-12, CTRL-15, CTRL-17: each loop is one of Rust's. Its collection is evaluated once,
/// and what it iterates is its own.
#[test]
fn a_graph_loops_over_ordinary_values_and_fixed_lists() {
    let (text, said) = module(
        "module m
fn listed(x: i64, const sizes: list<i64>) -> i64 {
    var total = x
    for size in sizes { total = total + size }
    return total
}
fn booked(x: i64) -> i64 {
    var total = x
    for name, size in ({\"a\": 1, \"b\": 2}) { total = total + size }
    return total
}
fn wired(xs: list<i64, 3>) -> i64 {
    var total = xs[0]
    for x in xs { total = total + x }
    return total
}
fn waits(x: i64) -> i64 {
    var left = 3
    var total = x
    while left > 0 {
        total = total + left
        left -= 1
    }
    return total
}
fn ends(x: i64, const n: i64) -> i64 {
    return x
    for k in n..<n + 2 { }
}
",
    );
    assert_eq!(said, [""; 0]);
    for (name, part) in [
        ("listed", "    for size in sizes.clone() {\n"),
        ("booked", "    for (name, size) in { "),
        (
            "wired",
            "    for x in ::hgl_engine::composite::stored(|| *xs).iter().copied() {\n",
        ),
        ("waits", "    while { "),
        ("ends", "    for k in n..({ "),
    ] {
        let body = function(&text, name);
        assert!(body.contains(part), "{part}\n{body}");
    }
    assert!(function(&text, "ends").ends_with("    };"), "{text}");
}

/// FN-3, TIME-7: an ordinary value that is worked out publishes once. One with parts has a
/// connection for each, all from the one value.
#[test]
fn an_ordinary_value_is_a_connection_of_each_part() {
    let (text, said) = module(
        "module m
struct Mark { bid: i64 }
struct Quote { bid: i64
    sizes: list<i64, 2> }
fn number(const n: i64) -> i64 => n + 1
fn absent(const n: i64?) -> i64? => n
fn row(const n: i64) -> list<i64, 2> => [n, 3]
fn members(const n: i64) -> set<i64> => {n + 1,}
fn entries(const n: i64) -> dict<str, i64> => {\"a\": n + 1}
fn marks(const book: dict<str, Mark>) -> dict<str, Mark> => book
fn quotes(const book: dict<str, Quote>) -> dict<str, Quote> => book
fn rows(const n: i64) -> dict<str, list<i64, 2>> => {\"a\": [n, n + 1]}
fn grows(const n: i64) -> list<i64> => [n, 1]
fn whole(const n: i64) -> Quote => Quote(bid: n, sizes: [n, n + 1])
fn together(const n: i64) -> atomic<Quote> => Quote(bid: n, sizes: [n, 2])
",
    );
    assert_eq!(said, [""; 0]);
    for (name, part) in [
        ("number", "wiring.replay::<i64>(vec![(0, value)])"),
        (
            "absent",
            "let value = n; wiring.replay::<::std::option::Option<i64>>(vec![(0, value)])",
        ),
        ("row", "let held = &held[place]; wiring.replay::<i64>"),
        ("members", "SetEdit::Whole(value.into_vec()))])"),
        ("entries", "DictEdit::Whole(value.into_vec()))])"),
        ("marks", "EntriesEdit::Whole(value.into_vec()))])"),
        // TYPE-10: the index is dropped before the fixed list of an entry is converted.
        (
            "quotes",
            "EntriesEdit::Whole(::hgl_engine::composite::engine::<::std::vec::Vec<(",
        ),
        ("quotes", ")>>(value.into_vec())))])"),
        ("rows", ")>>(value.into_vec())))])"),
        ("grows", "ListEdit::Whole(value))])"),
        ("whole", "let held = &value; let parts = "),
        ("together", "::hgl_engine::composite::engine::<"),
    ] {
        let body = function(&text, name);
        assert!(body.contains(part), "{part}\n{body}");
        assert_eq!(body.matches("let value = ").count(), 1, "{body}");
    }
}

/// ERR-17, RUN-4: a list that is worked out within its own storage leaves the graph too.
#[test]
fn a_failure_in_a_stored_list_leaves_the_graph() {
    let (text, said) = module(
        "module m
fn first(xs: list<i64, 2>) -> i64 => xs[0]
fn calls(const n: i64) -> i64 => first([n, 1 // n])
",
    );
    assert_eq!(said, [""; 0]);
    in_order(
        function(&text, "calls"),
        &[
            "::hgl_engine::composite::stored(|| ",
            "wiring.fail(fault); return ::std::array::from_fn",
            "if wiring.failure().is_some() {",
            "crate::first(wiring, ",
        ],
    );
}

/// ERR-17, MAP-7: a position of a `map` over a fixed list does nothing after a failure in
/// the one before it, also where it has no result.
#[test]
fn a_position_after_a_failure_does_nothing() {
    let (text, said) = module(
        "module m
fn printed(x: i64, const by: i64) -> i64 {
    debug_print(\"plain\")
    let quotient = 1 // by
    return x
}
fn check(x: i64) { when { let quotient = 7 // x } }
fn parts(xs: list<i64, 2>, const by: i64) -> list<i64, 2> => map(printed, xs, by: by)
fn checks(xs: list<i64, 2>) { map(check, xs) }
",
    );
    assert_eq!(said, [""; 0]);
    for (name, rest) in [
        ("parts", " wiring.replay::<i64>(vec![]); }"),
        ("checks", "; }"),
    ] {
        let body = function(&text, name);
        let (_, pass) = body.split_once("(|wiring, position| {").unwrap();
        let guard = format!("if wiring.failure().is_some() {{ return{rest}");
        assert!(pass.trim_start().starts_with(&guard), "{body}");
    }
}

/// FN-3, CTRL-4: each form that is not written says what it is, and where.
#[test]
fn other_ordinary_code_is_named() {
    let (_, said) = module(
        "module m
fn chosen(x: i64, const n: i64) -> i64 {
    if n > 1 { return x }
    return x + 1
}
fn typed(x: i64) -> i64 {
    let held: any = 1
    return x
}
",
    );
    assert_eq!(said, ["3: an `if` in a graph", "7: the local type `any`",]);
}

/// EXPR-2, ERR-17: an ordinary argument is worked out before the producers of a connection that
/// is written after it, and that of a call around before those of the call in it.
#[test]
fn a_setting_comes_before_what_a_later_argument_wires() {
    let (text, said) = module(
        "module m
fn taken(const n: i64, x: i64) -> i64 => x
fn one(x: i64, const n: i64) -> i64 => taken(n + 1, x + 7)
fn two(x: i64, const n: i64) -> i64 => taken(n + 1, taken(n + 2, x + 7))
fn after(x: i64, const n: i64) -> i64 => taken(x: x + 7, n: n + 1)
",
    );
    assert_eq!(said, [""; 0]);
    in_order(
        function(&text, "one"),
        &[
            "let ahead_0 = {",
            "let temp0 = ",
            "(wiring, ahead_0, temp0)",
        ],
    );
    in_order(
        function(&text, "two"),
        &[
            "let ahead_0 = {",
            "1_i64",
            "let ahead_1 = {",
            "2_i64",
            "let temp0 = ",
            "(wiring, ahead_1, temp0)",
            "(wiring, ahead_0, temp1)",
        ],
    );
    in_order(
        function(&text, "after"),
        &[
            "let temp0 = ",
            "let default_arg_0 = {",
            "default_arg_0, temp0)",
        ],
    );
}

/// EXPR-2, MAP-2, MAP-7: a `map` takes its arguments in the order written, whatever the order of
/// the function's parameters. What it shares is the value at that place.
#[test]
fn a_map_takes_its_settings_as_written() {
    let (text, said) = module(
        "module m
fn sided(x: i64, const left: i64, const right: i64) -> i64 => x
fn fixed(xs: list<i64, 2>, const n: i64) -> list<i64, 2> =>
    map(sided, xs, right: n + 1, left: n + 2)
fn sized(x: i64, const sizes: list<i64>) -> i64 => x
fn keyed(xs: dict<str, i64>) -> dict<str, i64> {
    var sizes: list<i64> = [1]
    let made = map(sized, xs, sizes: sizes)
    sizes = [2]
    return made
}
",
    );
    assert_eq!(said, [""; 0]);
    in_order(
        function(&text, "fixed"),
        &["let member2 = {", "let member1 = {", "member1, member2)"],
    );
    in_order(
        function(&text, "keyed"),
        &[
            "let member1 = sizes.clone();",
            "member1.clone())",
            "sizes = ",
        ],
    );
}

/// CTRL-10: a block that is a setting has statements of its own.
#[test]
fn a_setting_can_be_a_block() {
    let (text, said) = module(
        "module m
fn taken(x: i64, const n: i64) -> i64 => x
fn calls(x: i64, const n: i64) -> i64 => taken(x, {
    let twice = n * 2
    twice + 1
})
",
    );
    assert_eq!(said, [""; 0]);
    in_order(
        function(&text, "calls"),
        &[
            "let default_arg_1 = {",
            "let twice: i64 = ",
            "default_arg_1)",
        ],
    );
}

/// The program that `a_graph_runs_its_ordinary_code_once` of `hgl_rust_driver` compiles and
/// runs with Cargo has no form that is refused.
#[test]
fn the_program_that_cargo_runs_is_written_whole() {
    let source = include_str!("../../../hgl_rust_driver/tests/goldens/graph_code/graph_code.hgl");
    let (_, said) = module(source);
    assert_eq!(said, [""; 0]);
}

/// FN-3, CTRL-15, EXPR-2: each of core's cases that needs ordinary code in a graph is written
/// whole, or names the next form that it needs. `core_cases_that_pass` of the driver runs those
/// that are written.
#[test]
fn core_cases_with_ordinary_code_are_written_or_name_what_is_left() {
    macro_rules! core {
        ($pack:literal: $($name:literal),*) => {
            [$(($name, include_str!(concat!(
                "../../../../spec/hgl_core/tests/", $pack, "/", $name
            )))),*]
        };
    }
    let mut found = blocked(&core![
        "conformance/runtime":
        "assignment_places.hgl",
        "compound_assignment.hgl",
        "comprehension_phases.hgl",
        "control_flow.hgl",
        "expression_forms.hgl",
        "generic_struct_traces.hgl",
        "keyed_map_literals.hgl",
        "logical_connections.hgl",
        "nested_scalar_guards.hgl",
        "range_loops.hgl",
        "selection_in_composition.hgl",
        "source_timing.hgl",
        "struct_iteration.hgl",
        "type_queries.hgl",
        "unbounded_lists.hgl"
    ]);
    found.extend(blocked(&core![
        "core_conformance":
        "diagnostics.hgl",
        "mapping.hgl",
        "value_mapping.hgl"
    ]));
    let expected = [
        ("a_graph_assigns_into_its_ordinary_value", None),
        (
            "a_graph_loop_over_an_ordinary_list_holds_its_snapshot",
            None,
        ),
        ("all_present_guards", None),
        (
            "an_all_scalar_call_in_composition_selects_the_value_candidate",
            None,
        ),
        ("an_inline_dictionary_is_given_whole", None),
        (
            "cold_graph_type_query",
            Some("the hgl-rust target does not write the operation `convert` yet"),
        ),
        ("compound_add_in_a_graph_builds_an_ordinary_value", None),
        (
            "constant_map_reads_a_missing_entry",
            Some("the hgl-rust target does not write a `Typed` statement yet"),
        ),
        ("debug_print_distinguishes_a_written_default", None),
        ("debug_print_is_silent_if_construction_fails", None),
        ("debug_print_plain_during_wiring", None),
        ("debug_print_sample_one_writes_the_start_line", None),
        ("debug_print_sample_two_skips_the_start_line", None),
        ("debug_print_sample_zero_fails_at_start_after_wiring", None),
        ("debug_print_starts_after_construction", None),
        ("debug_print_wires_before_child_selection", None),
        ("debug_print_wires_once_and_prints_at_each_start", None),
        (
            "fixed_list_constants_supply_connections",
            Some("the hgl-rust target does not write a `Typed` expression yet"),
        ),
        (
            "fixed_list_constants_supply_graph_results",
            Some("the hgl-rust target does not write a `Typed` expression yet"),
        ),
        (
            "generic_iterables_settle_after_selection",
            Some(
                "the hgl-rust target does not write a list comprehension over a collection in a graph yet",
            ),
        ),
        (
            "instance_entries_settle_as_ordinary",
            Some("the hgl-rust target does not write a `Typed` expression yet"),
        ),
        ("keyed_map_withdraws_a_pass_through_entry", None),
        ("mixed_guards", None),
        ("ordinary_growing_list_configuration", None),
        (
            "ordinary_ranges_supply_configuration",
            Some("the hgl-rust target does not write a `Typed` expression yet"),
        ),
        ("reads_after_guards_run", None),
        ("reads_interleaved_run", None),
        ("reads_mixed_run", None),
        (
            "scalar_symbols_still_short_circuit",
            Some("the hgl-rust target does not write an `if` in a graph yet"),
        ),
        (
            "source_finishes_after_field_traversal",
            Some("the hgl-rust target does not write the type `Empty` of the setting yet"),
        ),
        ("value_loops_compose", None),
        ("yield_payload_failure_precedes_target_validation", None),
    ];
    let made = expected.map(|(name, _)| {
        let case = found.iter().find(|(test, _)| test == name);
        (name, case.expect(name).1.as_deref())
    });
    assert_eq!(made, expected);
}
