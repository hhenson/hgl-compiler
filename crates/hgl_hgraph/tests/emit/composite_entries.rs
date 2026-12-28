//! A dictionary whose entry is a struct or a list.

use super::emit;

/// TYPE-9, #2708: a dictionary's entry that is a struct or a list has its own
/// family's form, and a position of a list entry is read through the entry's
/// own view (EXPR-7).
#[test]
fn a_dictionary_holds_structs_and_lists_in_their_own_forms() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote {\n",
            "    bid: i64\n",
            "}\n",
            "fn lists(book: dict<str, list<i64>>) -> i64 {\n",
            "    when valid(book[\"a\"][0]) { return book[\"a\"][0] }\n",
            "}\n",
            "fn quotes(book: dict<str, Quote>) -> Quote {\n",
            "    when all_valid(book[\"a\"]) { return book[\"a\"] }\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let unit: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    for written in [
        "::hgraph::TSD<::hgraph::Str, ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>",
        "::hgraph::TSD<::hgraph::Str, ::hgraph::NativeTSB<",
        "::hglrt::child(::hglrt::keyed_child(",
        "::hglrt::keyed_entry_all_valid(",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// EXPR-2, GEN-20a, LEX-12: a zone's literal is checked where it is
/// evaluated, so as a key it is held before the value, which may fail too.
#[test]
fn a_zone_that_is_a_key_is_checked_before_the_value() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn failing(rows: list<i64>) -> i64 => rows[0]\n",
            "const fn opened(rows: list<i64>) -> i64 {\n",
            "    var opens: dict<timezone, i64> = {:}\n",
            "    opens[@[Europe/London]] = failing(rows)\n",
            "    return 0\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let files = &emitted.output.files;
    let unit = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    let unit = &unit.unwrap().text;
    assert!(
        unit.contains("key_00_ = ::hglrt::zone_literal(\"Europe/London\");")
            && unit.contains("::hglrt::entry(opens_hgl, key_00_) = "),
        "{unit}"
    );
}
