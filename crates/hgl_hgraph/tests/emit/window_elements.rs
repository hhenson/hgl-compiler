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

/// TYPE-9 (#4092): a struct's bundle holds the samples of such a field as the
/// window's endpoint does, each whole. Inside a list or a tuple of the field
/// they still have hgraph's own form, which the endpoint has not, so that
/// struct is refused as a temporal value.
#[test]
fn a_struct_holds_such_a_window_as_a_field_alone() {
    for (field, refused) in [
        ("rolling_window<f64?, 3>", false),
        ("rolling_window<list<f64>, 3>", false),
        ("rolling_window<set<i64>, 3>", false),
        ("rolling_window<tuple<f64, i64>, 3>", false),
        ("rolling_window<list<tuple<i64, i64>>, 3, 1>", false),
        ("rolling_window<dict<str, list<tuple<i64, i64>>>, 3>", false),
        (
            "rolling_window<tuple<list<tuple<i64, i64>>, i64>, 3>",
            false,
        ),
        ("list<rolling_window<f64?, 3>>", true),
        ("tuple<i64, rolling_window<f64?, 3>>", true),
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
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Book { prices: rolling_window<f64?, 3> }
fn seen(book: Book) -> i64 {
    when modified(book) { return 1 }
}
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&[
        "::hgraph::Field<\"prices\", ::hglrt::window_value<::std::optional<::hgraph::Float>>>",
        "::hgraph::Field<\"prices\", ::hgraph::TSW<::std::optional<::hgraph::Float>, 3, 3>>",
    ]);
}

/// TYPE-11: a window of a `timezone` or a `zoned_time` is written, and one of
/// the nullable of either is not yet.
#[test]
fn a_window_of_a_nullable_zone_is_refused() {
    for (element, refused) in [
        ("timezone", false),
        ("timezone?", true),
        ("zoned_time", false),
        ("zoned_time?", true),
    ] {
        let emitted = emit(&[(
            "m.hgl",
            &format!(
                "module m
fn seen(window: rolling_window<{element}, 3>) -> i64 {{
    when modified(window) {{ return 1 }}
}}
"
            ),
        )]);
        let line = format!(
            "the hgraph target does not write a temporal value of `rolling_window<{element}, 3>` yet"
        );
        let reported = emitted.reported.iter().any(|found| found.contains(&line));
        assert_eq!(reported, refused, "{element}: {:?}", emitted.reported);
    }
}
