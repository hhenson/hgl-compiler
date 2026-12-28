//! Core's native value candidates for `len`, `has` of a dictionary and of a
//! set, and `remove` (`COLL-1` to `COLL-5`, hgl-compiler#1337).
//!
//! These tests verify the exact C++ symbols emitted for all nine candidates,
//! lifted `len`/`has`, and `remove` on a `var` local and a node `state`.
//! Core's `join`, an HGL candidate over a list or a pack, is here too
//! (`OPS-11`), with the configuration it takes (`FN-18`).

use crate::{emit_with, module as written};

/// `snippet` appears in `unit` exactly `times` times.
#[track_caller]
fn has(unit: &str, snippet: &str, times: usize) {
    assert_eq!(
        unit.matches(snippet).count(),
        times,
        "`{snippet}` in:\n{unit}"
    );
}

/// TYPE-11, TYPE-14, FN-12, GEN-5: the selected list candidate reads the
/// available window, including when the window may be omitted.
#[test]
fn lifted_len_reads_optional_windows_as_lists() {
    let unit = written(
        "module m
struct Feed { prices: rolling_window<f64, 3, 2> }
fn required(prices: rolling_window<f64, 3, 2>) -> i64 => len(prices)
fn optional(prices: rolling_window<f64, 3, 2>?) -> i64 => len(prices)
fn field(feed: Feed) -> i64 => len(feed.prices)
",
    );
    has(&unit, "::hglrt::len_list_T_<::hgraph::Float>(", 3);
    has(&unit, "::hglrt::window_value(", 3);
}

/// COLL-1 to COLL-4: all nine native value candidates emit their exact
/// `hglrt::` provider names and template arguments, including fixed-size
/// `list<T, N>` passed to `len<T>(values: list<T>)`.
#[test]
fn all_nine_collection_operation_candidates_emit_their_runtime_symbols() {
    let unit = written(
        r#"module m

const fn list_len(xs: list<i64>) -> i64 => len(xs)
const fn fixed_len(xs: list<i64, 3>) -> i64 => len(xs)
const fn set_len(xs: set<str>) -> i64 => len(xs)
const fn dict_len(xs: dict<str, i64>) -> i64 => len(xs)
const fn str_len(xs: str) -> i64 => len(xs)
const fn bytes_len(xs: bytes) -> i64 => len(xs)

const fn dict_has(book: dict<str, i64?>, key: str) -> bool => has(book, key)
const fn set_has(days: set<str>, key: str) -> bool => has(days, key)

const fn dict_remove(book: dict<str, i64>, key: str) -> dict<str, i64> {
    var rest = book
    remove(rest, key)
    return rest
}

const fn set_remove(days: set<str>, key: str) -> set<str> {
    var rest = days
    remove(rest, key)
    return rest
}
"#,
    );
    has(&unit, "::hglrt::len_list_T_<::hgraph::Int>(xs_hgl)", 1);
    has(&unit, "::hglrt::len_list_T_<::hgraph::Int>(", 2);
    has(&unit, "::hglrt::len_set_T_<::hgraph::Str>(xs_hgl)", 1);
    has(
        &unit,
        "::hglrt::len_dict_K__V_<::hgraph::Str, ::hgraph::Int>(xs_hgl)",
        1,
    );
    has(&unit, "::hglrt::len_str(xs_hgl)", 1);
    has(&unit, "::hglrt::len_bytes(xs_hgl)", 1);
    has(
        &unit,
        "::hglrt::has_dict_K__V__K<::hgraph::Str, ::std::optional<::hgraph::Int>>(book_hgl, key_hgl)",
        1,
    );
    has(
        &unit,
        "::hglrt::has_set_T__T<::hgraph::Str>(days_hgl, key_hgl)",
        1,
    );
    has(
        &unit,
        "::hglrt::remove_dict_K__V__K<::hgraph::Str, ::hgraph::Int>(rest_hgl, key_hgl);",
        1,
    );
    has(
        &unit,
        "::hglrt::remove_set_T__T<::hgraph::Str>(rest_hgl, key_hgl);",
        1,
    );
}

/// COLL-4, COLL-5, FN-6: `len` and `has` lift into graph nodes, and `remove`
/// mutates a node's `state` place inside `when`.
#[test]
fn lifted_len_and_has_and_state_remove_emit_without_refusals() {
    let unit = written(
        r#"module m

fn dict_count(limits: dict<str, i64>) -> i64 => len(limits)
fn bytes_count(data: bytes) -> i64 => len(data)
fn listed(limits: dict<str, i64>, name: str) -> bool => has(limits, name)
fn member(days: set<str>, day: str) -> bool => has(days, day)

fn drop_seen(key: str) -> i64 {
    state held: dict<str, i64> = {"a": 1, "b": 2}
    when {
        remove(held, key)
        return len(held)
    }
}
"#,
    );
    has(
        &unit,
        "::hglrt::len_dict_K__V_<::hgraph::Str, ::hgraph::Int>(",
        2,
    );
    has(&unit, "::hglrt::len_bytes(", 1);
    has(
        &unit,
        "::hglrt::has_dict_K__V__K<::hgraph::Str, ::hgraph::Int>(",
        1,
    );
    has(&unit, "::hglrt::has_set_T__T<::hgraph::Str>(", 1);
    has(
        &unit,
        "::hglrt::remove_dict_K__V__K<::hgraph::Str, ::hgraph::Int>(held_hgl, ",
        1,
    );
}

/// OPS-11, FN-8, FN-18: `join` visits its list, or its pack's entries in
/// argument order, and puts the separator before each piece but the first.
/// The separator is the first argument, one space where it is left out.
#[test]
fn join_visits_its_pieces_in_order() {
    let source = r#"module m
const fn listed(parts: list<str>) -> str => join{separator: "/"}(parts)
const fn packed(a: str, b: str, c: str) -> str => join{separator: "/"}(a, b, c)
const fn spaced(a: str, b: str, c: str) -> str => join(a, b, c)
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text = |path: &str| {
        let mut files = emitted.output.files.iter();
        let file = files.find(|file| file.path == path);
        &file.unwrap_or_else(|| panic!("{path} is written")).text
    };
    let unit = text("modules/mod-m.cpp");
    has(unit, "(::hgraph::Str{\"/\"}, parts_hgl)", 1);
    has(unit, "(::hgraph::Str{\"/\"}, a_hgl, b_hgl, c_hgl)", 1);
    has(unit, "(::hgraph::Str{\" \"}, a_hgl, b_hgl, c_hgl)", 1);

    let core = text("modules/mod-core.cpp");
    for pieces in ["...list<str>", "...str"] {
        let comment = format!("// join{{separator: str = ...}}(pieces: {pieces})");
        let (_, written) = core
            .split_once(&comment)
            .unwrap_or_else(|| panic!("{comment} not in\n{core}"));
        let (written, _) = written.split_once("return text_hgl;").unwrap();
        let (_, body) = written.split_once("\n{\n").unwrap();
        let (before, visit) = body.split_once("for (").unwrap();
        if pieces == "...str" {
            in_order(before, &["pack_1_0_hgl", "pack_1_1_hgl", "pack_1_2_hgl"]);
        }
        in_order(
            visit,
            &[
                "text_hgl.append(prefix_hgl);",
                "text_hgl.append(piece_hgl);",
                "prefix_hgl = separator_hgl;",
            ],
        );
    }
}

/// `text` has each of `written`, one after the other.
#[track_caller]
fn in_order(text: &str, written: &[&str]) {
    let mut rest = text;
    for next in written {
        let found = rest.split_once(next);
        rest = found
            .unwrap_or_else(|| panic!("{next} not in order in\n{text}"))
            .1;
    }
}

/// FN-18, UNIT-8: a value function and a node take the parameters of their
/// braces first, as declared. A call gives each its own, and a default to one
/// left out, whatever the order written.
#[test]
fn configuration_stands_in_its_parameters_slots() {
    let unit = written(
        "module m
const fn adjusted{offset: i64 = 2, base: i64}(value: i64) -> i64 => value + base + offset
const fn defaulted(x: i64) -> i64 => adjusted{base: 3}(x)
const fn swapped(x: i64) -> i64 => adjusted{base: 3, offset: 4}(x)
fn shifted{offset: i64, const width: i64 = 10}(value: i64) -> i64 {
    when valid(value) && valid(offset) { return value + offset * width }
}
",
    );
    has(&unit, "::adjusted_hgl(2, 3, x_hgl)", 1);
    has(&unit, "::adjusted_hgl(4, 3, x_hgl)", 1);
    let (_, node) = unit.split_once("// shifted{").expect("the node `shifted`");
    let (_, node) = node.split_once("static void eval(").unwrap();
    in_order(
        node,
        &[
            "::hgraph::In<\"offset\", ",
            "::hgraph::Scalar<\"width\", ::hgraph::Int> ",
            "::hgraph::In<\"value\", ",
        ],
    );
}
