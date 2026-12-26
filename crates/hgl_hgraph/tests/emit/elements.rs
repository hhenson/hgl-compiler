//! `x[i]` of a `str`, of a `bytes` and of a window in a graph (EXPR-7,
//! GEN-19d, GEN-21a condition 7; hgl-compiler#2935): each is read by the
//! runtime library in value code, and of a connection in a lifted node.

use super::made::module;

#[test]
fn an_element_is_read_by_the_runtime_library() {
    let unit = module(
        r#"module m
const fn letter(text: str, i: i64) -> str => text[i]
const fn octet(data: bytes) -> i64 => data[0]
const fn named(text: str) -> str => getitem_(text, 1)
fn lifted(word: str, i: i64) -> str => word[i]
fn code(data: bytes) -> i64 => data[0]
fn newest(window: rolling_window<f64, 3>, i: i64) -> f64 => window[i]
fn hook(word: str) -> str {
    when { return word[0] }
}
"#,
    );
    for line in [
        "return ::hglrt::getitem__str_i64(text_hgl, i_hgl);",
        "return ::hglrt::getitem__bytes_i64(data_hgl, 0);",
        "return ::hglrt::getitem__str_i64(text_hgl, 1);",
        // A graph's reads are lifted: value code over the values the
        // connections have.
        "return ::hglrt::getitem__str_i64(part_0_hgl, part_1_hgl);",
        "return ::hglrt::getitem__bytes_i64(part_0_hgl, 0);",
        "return ::hglrt::item(part_0_hgl, part_1_hgl);",
        "::hglrt::getitem__str_i64(::hglrt::checked_value(word_hgl), 0)",
    ] {
        assert_eq!(unit.matches(line).count(), 1, "`{line}` in:\n{unit}");
    }
}

/// TYPE-9, TYPE-14, EXPR-7: the optional input publishes a whole
/// collection. Lowering selects the same position as on a required input.
#[test]
fn optional_atomic_positions() {
    let unit = module(
        r#"module m
fn last(pair: atomic<tuple<i64, str>>?) -> str => pair[0 + 1]
fn first(xs: atomic<list<i64, 2>>?) -> i64 => getitem_(xs, 0)
"#,
    );
    assert!(
        unit.contains("::hglrt::atomic_field<1, ::hgraph::TS<::hgraph::Str>>"),
        "{unit}"
    );
    assert_eq!(
        unit.matches("::hglrt::atomic_element<").count(),
        1,
        "{unit}"
    );
}

/// EXPR-2, GEN-19d: bind the key before evaluating the container when
/// named arguments are written in that order.
#[test]
fn key_before_container() {
    let unit = module(
        r#"module m
const fn set_key(var n: i64) { n = 1 }
const fn read() -> i64 {
    var n = 0
    return getitem_<list<i64>>(key: {
        set_key(n)
        0
    }, container: [n])
}
"#,
    );
    let after_key = unit
        .split_once("set_key_hgl(n_hgl)")
        .unwrap_or_else(|| panic!("{unit}"))
        .1;
    assert!(after_key.contains("{n_hgl}"), "{unit}");
}

/// IDX-2, EXPR-2, TIME-9: the key changes the row selected by the
/// parent. A child binding captures the two selectors in the same order.
#[test]
fn key_before_parent_selector() {
    let read = "getitem_(key: { set_key(n)\n 0 }, container: rows[n])";
    for body in [
        format!("return {read}"),
        format!("let child = {read}\n        return child"),
        format!("return if valid({read}) {{ 1 }} else {{ 0 }}"),
    ] {
        let unit = module(&format!(
            r#"module m
const fn set_key(var n: i64) {{ n = 1 }}
fn read(rows: list<list<i64, 2>, 2>) -> i64 {{
    when all_valid(rows) {{
        var n = 0
        {body}
    }}
}}
"#
        ));
        let call = "set_key_hgl(n_hgl)";
        assert_eq!(unit.matches(call).count(), 1, "{unit}");
        let (_, after) = unit.split_once(call).unwrap();
        assert!(after.contains("n_hgl"), "{unit}");
    }
}
