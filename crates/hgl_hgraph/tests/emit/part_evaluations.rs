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

/// #2026, A4: a growing list or a window in a result leaves its writes direct.
#[test]
fn a_result_that_can_grow_or_holds_a_window_is_not_held() {
    for ty in [
        "list<i64>",
        "Grown",
        "dict<str, list<i64>>",
        "list<Grown, 2>",
    ] {
        assert!(!twice(ty).contains("Evaluation<"), "{ty}");
    }
    let unit = module(&format!(
        "{TYPES}export fn recent(x: i64) -> Recent {{
    inject out
    when {{
        out.last = x
        out.tag = x
        out.tag = x + 1
    }}
}}
"
    ));
    assert!(!unit.contains("Evaluation<"), "{unit}");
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
