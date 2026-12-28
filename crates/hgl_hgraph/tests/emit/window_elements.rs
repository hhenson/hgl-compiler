//! TYPE-11: the C++ of a window of a nullable, a collection or a tuple, each
//! value held whole as `atomic<V>` holds it (hgl-compiler#4073), and the
//! windows of these that the target still refuses.

use super::{emit, module};

/// Each V has one endpoint of its whole C++ type, and arrives through the
/// evaluation's one arrival, as a scalar does.
#[test]
fn a_window_holds_each_element_whole() {
    for (input, element, written) in [
        ("f64?", "f64?", "::std::optional<::hgraph::Float>"),
        (
            "atomic<set<i64>>",
            "set<i64>",
            "::hglrt::set<::hgraph::Int>",
        ),
        (
            "atomic<list<f64>>",
            "list<f64>",
            "::hglrt::list<::hgraph::Float>",
        ),
        (
            "atomic<list<f64, 2>>",
            "list<f64, 2>",
            "::std::array<::hgraph::Float, 2>",
        ),
        (
            "atomic<tuple<f64, i64>>",
            "tuple<f64, i64>",
            "::std::tuple<::hgraph::Float, ::hgraph::Int>",
        ),
    ] {
        let unit = module(&format!(
            "module m
fn kept(value: {input}) -> rolling_window<{element}, 3, 1> {{
    when {{ return value }}
}}
fn held(window: rolling_window<{element}, 3, 1>) -> i64 {{
    when {{ return len(window) }}
}}
fn size(value: {input}) -> i64 => held(kept(value))
"
        ));
        assert!(
            unit.contains(&format!("::hgraph::TSW<{written}, 3, 1>")),
            "{element}: {unit}"
        );
        assert!(unit.contains("arrival_.hold("), "{element}: {unit}");
    }
}

/// TYPE-9: a struct's bundle has the samples of such a window in hgraph's
/// own form of them, which the window's endpoint has not, so the struct is
/// refused as a temporal value. A window of a scalar beside it is written.
#[test]
fn a_struct_with_such_a_window_is_refused() {
    for (field, refused) in [
        ("rolling_window<f64?, 3>", true),
        ("rolling_window<list<f64>, 3>", true),
        ("list<rolling_window<f64?, 3>>", true),
        ("rolling_window<f64, 3>", false),
    ] {
        let emitted = emit(&[(
            "m.hgl",
            &format!(
                "module m
struct Book {{
    tag: i64
    prices: {field}
}}
fn tag(book: Book) -> i64 {{
    when modified(book) {{ return 1 }}
}}
"
            ),
        )]);
        let reported = emitted.reported.iter().any(|line| {
            line.contains("the hgraph target does not write a temporal value of `Book` yet")
        });
        assert_eq!(reported, refused, "{field}: {:?}", emitted.reported);
    }
}
