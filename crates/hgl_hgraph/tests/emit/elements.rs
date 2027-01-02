//! `x[i]` of a `str`, of a `bytes` and of a window in a graph (EXPR-7,
//! GEN-19d, GEN-21a condition 7; hgl-compiler#2935): each is read by the
//! runtime library in value code, and of a connection in a lifted node.

use super::module;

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
        "::hglrt::getitem__str_i64(::hglrt::checked_whole(word_hgl), 0)",
    ] {
        assert_eq!(unit.matches(line).count(), 1, "`{line}` in:\n{unit}");
    }
}

/// EXPR-2, EXPR-7. When either index can fail, evaluate the row
/// before the column and read each operand once.
#[test]
fn nested_elements_hold_the_row_before_the_column() {
    let unit = module(
        r#"module m
const fn pick(rows: list<list<i64>>, cols: list<i64>, i: i64) -> i64 => rows[i][cols[i]]
"#,
    );
    let row = "::hglrt::item(rows_hgl, i_hgl)";
    let column = "::hglrt::item(cols_hgl, i_hgl)";
    assert_eq!(unit.matches(row).count(), 1, "{unit}");
    assert_eq!(unit.matches(column).count(), 1, "{unit}");
    super::in_order(
        &unit,
        &[
            "const auto& list_",
            row,
            "const auto index_",
            column,
            "return ::hglrt::item(",
        ],
    );
}

/// EXPR-2, EXPR-7, FN-15. Read 7 from the original list even though
/// evaluating the index replaces the list with [0].
#[test]
fn a_var_call_in_the_index_runs_after_the_list_copy() {
    let unit = module(
        r#"module m
const fn replace(var items: list<i64>, by: i64) -> i64 {
    items = [by]
    return by
}
const fn pick() -> i64 {
    var items: list<i64> = [7]
    return items[replace(items, 0)]
}
"#,
    );
    super::in_order(
        &unit,
        &[
            "const auto list_",
            " = items_hgl;",
            "const auto index_",
            "m_::replace_hgl(items_hgl, 0)",
            "return ::hglrt::item(list_",
            ", index_",
        ],
    );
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

/// TYPE-9, EXPR-7, GEN-21b.2 (#4514): one node reads an entry of an atomic
/// dictionary and a part of it. An entry that is a connection of its own has
/// its struct's temporal form, whose `atomic<S?>` field is one endpoint of the
/// optional (#4542).
#[test]
fn an_entry_of_an_atomic_dictionary() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
struct Leg {
    qty: f64
    of: atomic<Instrument?> = null
}
fn qty_of(legs: atomic<dict<str, Leg>>, key: str) -> f64 => legs[key].qty
fn part_of(legs: atomic<dict<str, Leg>>, key: str) -> atomic<Instrument?> => legs[key].of
fn size_of(book: atomic<dict<str, i64>>?) -> i64 => book["a"]
"#;
    let unit = module(source);
    for written in [
        "::hglrt::atomic_entry<::hgraph::TS<::hgraph::Float>, ::std::index_sequence<0>>(wiring_, legs_hgl, key_hgl",
        "::hglrt::atomic_entry<::hgraph::TS<::std::optional<",
        "::hglrt::atomic_entry<::hgraph::TS<::hgraph::Int>, ::std::index_sequence<>>(wiring_, book_hgl, ",
    ] {
        assert_eq!(unit.matches(written).count(), 1, "`{written}` in:\n{unit}");
    }

    let whole = format!(
        "{source}fn held(legs: atomic<dict<str, Leg>>, key: str) -> f64 {{\n    let leg = legs[key]\n    return leg.qty\n}}\n"
    );
    let emitted = super::emit_with(&[("m.hgl", &whole)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&[
        "::hgraph::Field<\"of\", ::hglrt::whole_value<::std::optional<",
        "::hgraph::Field<\"of\", ::hgraph::TS<::std::optional<",
    ]);
}

/// TYPE-9 (#4542): the optional of a leaf that only its abstract parent holds,
/// which has such a field of its own, is one endpoint alone and as a field.
#[test]
fn an_optional_leaf_with_an_atomic_optional_field() {
    let emitted = super::emit(&[(
        "m.hgl",
        "module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Position { name: str }
struct Hedge : Position { of: atomic<Instrument?> = null }
struct Holder {
    n: i64
    hedge: atomic<Hedge?> = null
}
fn alone(hedge: atomic<Hedge?>) -> i64 {
    when modified(hedge) { return 1 }
}
fn held(holder: Holder) -> i64 => holder.n
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&[
        "::hgraph::Field<\"hedge\", ::hglrt::whole_value<::std::optional<",
        "::hgraph::Field<\"hedge\", ::hgraph::TS<::std::optional<",
    ]);
}

/// GEN-21a.2, TIME-9a.2 (#4514): a key that is a plain abstract struct is read
/// whole, and a constant one is given whole. One with such a struct inside has
/// no whole value, and is reported.
#[test]
fn an_abstract_key_of_an_atomic_dictionary() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
fn plain(book: atomic<dict<Instrument, i64>>, key: Instrument) -> i64 => book[key]
fn whole(book: atomic<dict<Instrument, i64>>, key: atomic<Instrument>) -> i64 => book[key]
fn fixed(book: atomic<dict<Instrument, i64>>) -> i64 => book[Share(id: "s")]
"#;
    let unit = module(source);
    assert_eq!(unit.matches("::hglrt::atomic_entry<").count(), 3, "{unit}");
    assert_eq!(
        unit.matches("::hglrt::whole_port(wiring_, key_hgl, ")
            .count(),
        1,
        "{unit}"
    );

    let inside = format!(
        "{source}fn paired(book: atomic<dict<tuple<Instrument, i64>, i64>>, key: tuple<Instrument, i64>) -> i64 => book[key]\n"
    );
    reports_a_child(&inside);
}

/// TYPE-14, EXPR-7 (#4514): the value of a field that may be left out can be
/// null, which the form of its connection cannot hold.
#[test]
fn an_omitted_field_of_an_entry_is_reported() {
    for field in ["atomic<Quote>?", "dict<str, atomic<Quote>>?"] {
        reports_a_child(&format!(
            "module m\nstruct Quote {{\n    bid: i64\n    ask: i64\n}}\nstruct Leg {{\n    qty: f64\n    spare: {field} = null\n}}\nfn given(spare: {field} = null) -> bool {{\n    when {{ return valid(spare) }}\n}}\nfn spare(legs: atomic<dict<str, Leg>>, key: str) -> bool => given(legs[key].spare)\n"
        ));
    }
}

fn reports_a_child(source: &str) {
    let emitted = super::emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert!(
        emitted
            .reported
            .iter()
            .any(|said| said.contains("a child of a connection")),
        "{:?}",
        emitted.reported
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
