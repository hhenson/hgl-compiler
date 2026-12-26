//! Core's native value candidates for `len`, `has` of a dictionary and of a
//! set, and `remove` (`COLL-1` to `COLL-5`, hgl-compiler#1337).
//!
//! These tests verify the exact C++ symbols emitted for all nine candidates,
//! lifted `len`/`has`, and `remove` on a `var` local and a node `state`.

use hgl_diagnostics::render;

use crate::{read_bundled_program, transpile_for};

/// The C++ of module `m`, whose text is `source`.
#[track_caller]
fn written(source: &str) -> String {
    let (sources, program, mut diagnostics) = read_bundled_program(&[("m.hgl", source)]);
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let before = diagnostics.len();
    let lowered = hgl_lower::lower(
        &program,
        crate::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let output = transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut diagnostics,
    );
    assert_eq!(
        diagnostics.len(),
        before,
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let unit = output.files.iter().find(|f| f.path == "modules/mod-m.cpp");
    unit.expect("the module's unit").text.clone()
}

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
