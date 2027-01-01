//! The ordinary code of a graph (FN-3): its statements, its settings, its loops, and an
//! ordinary value as a connection.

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
struct Quote { bid: i64
    sizes: list<i64, 2> }
fn number(const n: i64) -> i64 => n + 1
fn absent(const n: i64?) -> i64? => n
fn row(const n: i64) -> list<i64, 2> => [n, 3]
fn members(const n: i64) -> set<i64> => {n + 1,}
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
        ("members", "SetEdit::Whole(value))])"),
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
    assert_eq!(said, ["3: an `if` in a graph", "7: the local type `any`"]);
}
