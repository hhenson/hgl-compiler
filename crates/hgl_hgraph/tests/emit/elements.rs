//! `x[i]` of a `str`, of a `bytes` and of a window in a graph (EXPR-7,
//! GEN-19d, GEN-21a condition 7; hgl-compiler#2935): each is read by the
//! runtime library in value code, and of a connection in a lifted node.

use super::emit;

#[test]
fn an_element_is_read_by_the_runtime_library() {
    let emitted = emit(&[(
        "m.hgl",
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
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = &emitted.output.files;
    let unit = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    let unit = &unit.expect("the module's unit").text;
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
