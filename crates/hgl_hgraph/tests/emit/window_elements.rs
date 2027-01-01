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

/// TYPE-9, TYPE-11 (#4607): a type argument is taken as its fields hold it. A
/// window holds a list of tuples whole, and a field that is the list does not.
#[test]
fn a_generic_struct_holds_its_argument_as_its_field_does() {
    for (field, refused) in [("rolling_window<T, 3, 1>", false), ("T", true)] {
        let emitted = emit(&[(
            "m.hgl",
            &format!(
                "module m
struct Held<T> {{ prices: {field} }}
fn seen(held: Held<list<tuple<i64, i64>>>) -> i64 {{
    when modified(held) {{ return 1 }}
}}
"
            ),
        )]);
        let reported = emitted
            .reported
            .iter()
            .any(|line| line.contains("does not write a temporal value of `Held<"));
        assert_eq!(reported, refused, "{field}: {:?}", emitted.reported);
    }
}

/// TYPE-5, TYPE-14 (#2871): the child of a field that may be left out has the
/// form of what is under its `?`, and the bundle says that it may be.
#[test]
fn a_field_that_may_be_left_out_has_the_form_under_its_mark() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Depth {
    levels: atomic<list<i64>?>?
    prices: rolling_window<f64, 5>?
}
fn seen(depth: Depth) -> i64 {
    when modified(depth) { return 1 }
}
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&[
        "::hgraph::Field<\"levels\", ::hglrt::omitted_value<::hglrt::whole_value<::std::optional<::hglrt::list<::hgraph::Int>>>>>",
        "::hgraph::Field<\"levels\", ::hgraph::TS<::std::optional<::hglrt::list<::hgraph::Int>>>>",
        "::hgraph::Field<\"prices\", ::hgraph::TSW<::hgraph::Float, 5, 5>>",
    ]);
}

/// TYPE-5, TYPE-11, TYPE-14: a window that may be left out holds each list of
/// tuples whole, as the window under its `?` does.
#[test]
fn an_optional_window_field_holds_each_sample_whole() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Book { prices: rolling_window<list<tuple<i64, i64>>, 3, 1>? }
fn seen(book: Book) -> i64 {
    when modified(book) { return 1 }
}
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&["::hglrt::omitted_value<::hglrt::window_value<"]);
}

/// TIME-9, TYPE-14: each path to an `atomic<V>?` child reads it as a `V?`, by
/// a field, an entry, an element or a binding.
#[test]
fn a_field_left_out_reads_as_null_on_each_path() {
    for (row, path) in [
        ("Row", "row"),
        ("dict<str, Row>", "row[\"a\"]"),
        ("list<Row>", "row[0]"),
    ] {
        for (read, reader) in [
            (
                format!("return {path}.xs == null"),
                "::hglrt::optional_whole<::hglrt::read_as::admitted_value>(",
            ),
            (
                format!("let xs = {path}.xs\n        return xs == null"),
                "::hglrt::optional_whole<::hglrt::read_as::admitted_result>(",
            ),
        ] {
            let emitted = emit(&[(
                "m.hgl",
                &format!(
                    "module m
struct Row {{
    tag: i64
    xs: atomic<list<i64>>?
}}
fn lacks(row: {row}) -> bool {{
    when all_valid({path}) {{
        {read}
    }}
}}
"
                ),
            )]);
            assert_eq!(emitted.reported, [] as [&str; 0], "{read}");
            emitted.writes(&[reader]);
        }
    }
}

/// ERR-14, TYPE-14: a selector known only as the program runs admits nothing, and
/// the read is still of a `V?`.
#[test]
fn a_field_at_a_computed_selector_is_read_as_a_nullable() {
    for (rows, key) in [("list<Row>", "i64"), ("dict<str, Row>", "str")] {
        for field in ["atomic<list<i64>>?", "rolling_window<i64, 3, 1>?"] {
            let emitted = emit(&[(
                "m.hgl",
                &format!(
                    "module m
struct Row {{
    tag: i64
    xs: {field}
}}
fn lacks(rows: {rows}, at: {key}) -> bool {{
    when {{ return rows[at].xs == null }}
}}
"
                ),
            )]);
            assert_eq!(emitted.reported, [] as [&str; 0], "{rows} {field}");
            emitted.writes(&["::hglrt::optional_whole("]);
        }
    }
}

/// TIME-9, TYPE-14: `all_valid` of the struct admits a window left out as null.
#[test]
fn an_admitted_optional_window_reads_as_a_nullable() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Book {
    bid: f64
    prices: rolling_window<f64, 3, 1>?
}
fn lacks(book: Book) -> bool {
    when all_valid(book) { return book.prices == null }
}
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&["::hglrt::optional_whole<::hglrt::read_as::admitted_value>("]);
}

/// TYPE-14, FN-14: `valid` of a captured window proves it given, and the read is
/// of its list, no nullable.
#[test]
fn a_captured_window_proved_given_reads_as_its_list() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
const fn applied(f: const fn() -> f64) -> f64 => f()
fn first(t: i64, w: rolling_window<f64, 3, 1>?) -> f64 {
    when modified(t) && valid([]) { return applied(fn() => if valid(w) { w[0] } else { 0.0 }) }
}
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&["::hglrt::checked_whole<::hglrt::read_as::result>("]);
    assert!(!emitted.module_cpp("m").contains("::hglrt::optional_whole"));
}

/// TYPE-9 (#2732): hgraph projects a held form of a tuple from its `Tuple`.
#[test]
fn a_tuple_field_of_an_applied_atomic_is_a_fixed_tuple() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Order { lots: i64 }
struct Box<T> { value: T }
struct Entry { part: tuple<i64, Box<atomic<Order>>> }
fn seen(entry: Entry) -> i64 {
    when modified(entry) { return 1 }
}
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&["::hgraph::Field<\"part\", ::hgraph::FixedTuple<::hgraph::Int, "]);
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

/// TYPE-5, TYPE-9, TYPE-14: a template and its leaf retain both omission
/// marks even though the C++ member alone cannot distinguish a connected null.
#[test]
fn generic_and_inherited_fields_keep_their_omission_marks() {
    for (declaration, leaf, name) in [
        ("struct Depth<T>", "", "Depth<f64>"),
        (
            "abstract struct Depth<T>",
            "struct Book : Depth<f64> {}",
            "Book",
        ),
    ] {
        let emitted = emit(&[(
            "m.hgl",
            &format!(
                "module m
{declaration} {{
    bid: T
    levels: atomic<list<i64>?>?
    prices: rolling_window<f64, 5>?
}}
{leaf}
fn empty(bid: f64) -> {name} => {name}(bid: bid, levels: null)
fn seen(depth: {name}) -> bool {{ when modified(depth) {{ return valid(depth.levels) }} }}
"
            ),
        )]);
        assert_eq!(emitted.reported, [] as [&str; 0]);
        emitted.writes(&[
            "::hgraph::Field<\"levels\", ::hglrt::omitted_value<::hglrt::whole_value<::std::optional<::hglrt::list<::hgraph::Int>>>>>",
            "::hgraph::Field<\"prices\", ::hglrt::omitted_value<::hglrt::window_value<::hgraph::Float>>>",
            "::hgraph::Field<\"prices\", ::hgraph::TSW<::hgraph::Float, 5, 5>>",
        ]);
    }
}
