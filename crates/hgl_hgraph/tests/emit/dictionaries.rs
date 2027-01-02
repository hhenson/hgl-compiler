//! Temporal dictionaries and sets: published whole and by delta, staged or
//! written directly, and read through `out` (TYPE-9, TIME-7).

use super::part_evaluations::peeking_unit;
use super::{assert_goldens, emit_with, keyed_unit};

/// TYPE-14: a dictionary's value that is a nullable of a scalar or an
/// enum is its own form (`nullables`), hgraph's `TS<Optional<T>>` in the
/// dictionary's `TSD`, as a list's nullable member's is: the dictionary
/// of nullables is written whole, passed through a node and its eval
/// compared, and none of its tests is blocked.
#[test]
fn a_nullable_dictionary_value_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "enum Side { buy, sell }\n",
                "\n",
                "fn pass_dict(a: dict<str, i64?>) -> dict<str, i64?> => a\n",
                "\n",
                "fn pass_enums(a: dict<str, Side?>) -> dict<str, Side?> => a\n",
                "\n",
                "test dict_of_nullable {\n",
                "    assert eval pass_dict(a: [{\"x\": 1, \"y\": null}]) == [{\"x\": 1, \"y\": null}]\n",
                "}\n",
                "\n",
                "test enum_of_nullable {\n",
                "    assert eval pass_enums(a: [{\"x\": Side.buy, \"y\": null}]) == [{\"x\": Side.buy, \"y\": null}]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>",
        "::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Optional<::hgl::m_hgl::m_::Side_hgl>>>",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// TYPE-9, TYPE-16, hgl-compiler#1224: a dictionary of atomic structs is
/// hgraph's `TSD` of each struct's `TS<S>`, whose delta holds each entry's
/// struct whole (`dict_delta<K, S, S>`), and none of its tests is blocked.
#[test]
fn a_dictionary_of_atomic_structs_is_written() {
    let emitted = emit_with(
        &[(
            "demo.atomic_struct_dict.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.atomic_struct_dict.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-atomic_struct_dict.cpp")
        .unwrap()
        .text;
    assert!(unit.contains("::hglrt::KeyedEvaluation<"), "{unit}");
    let fill = "::hgl::demo_hgl::atomic_struct_dict_hgl::m_::Fill_hgl";
    for written in [
        format!("::hgraph::TSD<::hgraph::Str, ::hgraph::TS<{fill}>>"),
        format!("::hgraph::TSD<::hgraph::Str, ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<{fill}>>>"),
        format!("::hglrt::dict_delta<::hgraph::Str, {fill}, {fill}>"),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TIME-7, END-4, END-5: a dictionary that handlers can write more than once
/// in one evaluation holds the writes, whatever its entries are.
#[test]
fn dictionary_writes_are_held() {
    for (entry, first, last) in [
        ("i64", "invalidate(out)", "{:}"),
        ("i64", "out[1] = step", "{2: step}"),
        (
            "i64?",
            "out = {1: step}",
            "delta<dict<i64, i64?>>(removed: {1,})",
        ),
        ("dict<i64, i64>", "out = {1: {:}}", "{2: {:}}"),
        ("dict<i64, atomic<Fill>>", "out = {1: {:}}", "{2: {:}}"),
        ("atomic<Fill>", "invalidate(out)", "{:}"),
        (
            "atomic<Fill>",
            "out = {:}",
            "delta<dict<i64, atomic<Fill>>>(updated: {1: Fill(quantity: step)})",
        ),
    ] {
        let source = format!(
            r#"module m
struct Fill {{
    quantity: i64
}}

export fn restore(step: i64) -> dict<i64, {entry}> {{
    inject out
    when {{ {first} }}
    when {{ return {last} }}
}}
"#
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, Vec::<String>::new());
        let unit = &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == "modules/mod-m.cpp")
            .unwrap()
            .text;
        assert!(unit.contains("::hglrt::KeyedEvaluation<"), "{unit}");
    }
}

/// TIME-7 (hgl-compiler#1822): staging counts the potential writes along one
/// path through the selected handlers, mutually exclusive ones included. A
/// whole read of a dictionary `out` leaves staging in place, and reads the
/// evaluation's own writes (#4702). Each read is written as
/// `::hglrt::checked_whole(out_)`, the one in `stop` too.
#[test]
fn a_whole_dictionary_read_leaves_the_writes_held() {
    for read in [
        "",
        "when valid(out) && seen(out) { return {4: {:}} }\n",
        "when step > 1 { let seen = out }\n",
        "stop { let seen = out }\n",
    ] {
        let source = format!(
            r#"module m
const fn seen(values: dict<i64, dict<i64, i64>>) -> bool => true
export fn restore(step: i64) -> dict<i64, dict<i64, i64>> {{
    inject out
    when step > 0 {{ out = {{1: {{:}}}} }}
    when step <= 0 {{ return {{2: {{:}}}} }}
    {read}}}
"#
        );
        let unit = keyed_unit(&source, read);
        assert!(unit.contains("::hglrt::KeyedEvaluation<"), "{read}\n{unit}");
        assert_eq!(
            unit.contains("::hglrt::checked_whole(out_)"),
            !read.is_empty(),
            "{read}\n{unit}"
        );
    }
}

/// TIME-7 (hgl-compiler#1822): a `return` ends its path, so handlers that
/// each only return write at most once and stay direct, where a handler
/// that assigns `out` and may continue makes two.
#[test]
fn handlers_that_only_return_write_directly() {
    for (first, staged) in [("return {1: {:}}", false), ("out = {1: {:}}", true)] {
        let source = format!(
            r#"module m
export fn restore(step: i64) -> dict<i64, dict<i64, i64>> {{
    inject out
    when step > 0 {{ {first} }}
    when step <= 0 {{ return {{2: {{:}}}} }}
}}
"#
        );
        let unit = keyed_unit(&source, first);
        assert_eq!(
            unit.contains("::hglrt::KeyedEvaluation<"),
            staged,
            "{first}\n{unit}"
        );
    }
}

/// TIME-3, TIME-7 (#4469): only a growing list in a dictionary entry
/// can cause a resize that the generated reader must filter.
#[test]
fn dictionary_wake_checks_follow_growing_lists() {
    for (ty, guarded) in [
        ("dict<str, tuple<i64, str>>", false),
        ("dict<str, list<i64, 2>>", false),
        ("dict<str, Row>", true),
        ("list<dict<str, Row>>", true),
        ("dict<i64, dict<str, Row>>", true),
    ] {
        let source = format!(
            "module m\nstruct Row {{\n    values: list<i64>\n}}\n\
             export fn watch(book: {ty}) -> bool {{ when {{ return modified(book) }} }}\n"
        );
        let unit = keyed_unit(&source, ty);
        let checks_wake = unit.contains("::hglrt::ticked(book_hgl)");
        assert_eq!(checks_wake, guarded, "{ty}\n{unit}");
    }
}

/// TIME-7 (#4702): a node with one write to its set or dictionary publishes at
/// the write, a read of `out` whole or not.
#[test]
fn a_node_with_one_write_publishes_at_the_write() {
    let mut source = "module m\n".to_string();
    for (at, (result, body)) in [
        ("dict<i64, i64>", "return {1: step}"),
        ("dict<i64, i64>", "out[1] = step"),
        (
            "dict<i64, i64>",
            "if valid(out) && len(out) > 3 { return {1: step} } else { out = {2: step} }",
        ),
        ("set<i64>", "return {step,}"),
        (
            "set<i64>",
            "if valid(out) && len(out) > 3 { return {step,} }",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        source.push_str(&format!(
            "export fn once_{at}(step: i64) -> {result} {{\n    inject out\n    when {{ {body} }}\n}}\n"
        ));
    }
    let unit = keyed_unit(&source, "one write");
    assert!(!unit.contains("KeyedEvaluation"), "{unit}");
}

/// TIME-1, TIME-7 (#4702): a set `out` is read whole in a condition, a body or
/// `stop`, as a dictionary is.
#[test]
fn a_whole_set_read_of_out_is_written() {
    for read in [
        "when valid(out) && seen(out) { return {2,} }\n",
        "when step > 1 { let seen = out }\n",
        "stop { let seen = out }\n",
    ] {
        let source = format!(
            r#"module m
const fn seen(values: set<i64>) -> bool => true
export fn grow(step: i64) -> set<i64> {{
    inject out
    when step > 0 {{ return {{1,}} }}
    {read}}}
"#
        );
        let unit = keyed_unit(&source, read);
        assert!(
            unit.contains("::hglrt::checked_whole(out_)"),
            "{read}\n{unit}"
        );
    }
}

/// TIME-1, TIME-7 (#4702): an entry of a dictionary `out`, at any depth, is read
/// checked, of what the evaluation holds or of the output of a node with one
/// write. An atomic entry's field is read of the whole it holds.
#[test]
fn a_read_of_an_entry_of_out_is_written() {
    let mut source = "module m\nstruct Fill {\n    quantity: i64\n}\n".to_string();
    let cases = [
        ("dict<i64, i64>", "out[8] = step\nout[9] = out[8]", true),
        (
            "dict<i64, i64>",
            "out[8] = step\nif has(out, 8) { out[9] = out[8] }",
            true,
        ),
        (
            "dict<i64, dict<i64, i64>>",
            "out[8][1] = step\nout[8][2] = out[8][1]",
            true,
        ),
        (
            "dict<i64, atomic<Fill>>",
            "out[8] = Fill(quantity: step)\nout[9] = Fill(quantity: out[8].quantity + 1)",
            true,
        ),
        (
            "dict<i64, i64>",
            "if valid(out) { return {9: out[8]} }",
            false,
        ),
    ];
    for (at, (result, body, _)) in cases.iter().enumerate() {
        source.push_str(&format!(
            "export fn read_{at}(step: i64) -> {result} {{\n    inject out\n    when {{ {body} }}\n}}\n"
        ));
    }
    let unit = keyed_unit(&source, "entry reads");
    assert_eq!(
        unit.matches("::hglrt::KeyedEvaluation<").count(),
        cases.iter().filter(|case| case.2).count(),
        "{unit}"
    );
    for (view, reads) in [
        ("::hglrt::keyed_child(out_, 8), ::std", 4),
        (
            "::hglrt::keyed_child(::hglrt::keyed_child(out_, 8), 1), ::std",
            1,
        ),
    ] {
        let read = format!("::hglrt::checked_whole({view}");
        assert_eq!(unit.matches(&read).count(), reads, "{read}\n{unit}");
    }
}

/// TIME-7, TIME-9 (#4702): a native that borrows `out` to read it leaves the
/// writes held, and is given what holds them.
#[test]
fn a_native_that_reads_out_leaves_the_writes_held() {
    let unit = peeking_unit(
        "module m\n\
         export fn read(step: i64) -> dict<i64, dict<i64, i64>> {\n    inject out\n    when {\n        \
         out = delta<dict<i64, dict<i64, i64>>>(removed: {1,})\n        \
         if peek(out) { out[1] = {:} }\n    }\n}\n",
        "the whole result",
    );
    let held = unit.find("keyed_evaluation_.run(").expect(&unit);
    let read = unit.find("::hglrt::fn_peek(out_)").unwrap();
    assert!(held < read, "{unit}");
}

/// TST-5, hgl-compiler#1429: a trace of a dictionary of atomic structs, an
/// eval's recording of one, one written out and one replayed, is written: a
/// trace names its held type and its delta, and an entry's delta is the whole
/// struct (TYPE-16).
#[test]
fn a_trace_of_a_dictionary_of_atomic_structs_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Fill {\n",
                "    quantity: i64\n",
                "}\n",
                "fn by_key(fill: atomic<Fill>) -> dict<str, atomic<Fill>> {\n",
                "    when { return delta<dict<str, atomic<Fill>>>(updated: {\"a\": fill}) }\n",
                "}\n",
                "fn count(fills: dict<str, atomic<Fill>>) -> i64 {\n",
                "    when { return 1 }\n",
                "}\n",
                "test recorded {\n",
                "    assert eval by_key(fill: [Fill(quantity: 1)]) == eval by_key(fill: [Fill(quantity: 1)])\n",
                "}\n",
                "test written {\n",
                "    assert eval by_key(fill: [Fill(quantity: 1)]) == [\n",
                "        delta<dict<str, atomic<Fill>>>(updated: {\"a\": Fill(quantity: 1)}),\n",
                "    ]\n",
                "}\n",
                "test replayed {\n",
                "    assert eval count(fills: [delta<dict<str, atomic<Fill>>>(updated: {\"a\": Fill(quantity: 1)})]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in ["recorded", "written", "replayed"] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
}

/// The temporal form of a set and of a dictionary (TYPE-9): each
/// published whole and as a delta (TIME-7), read whole and by its delta
/// (TIME-1, END-3), `all_valid` of a dictionary (TIME-9), invalidation
/// (END-4), a lifted call given one whole, and their traces, a cell
/// written whole among them (TST-5, TST-9). Everything is written, and
/// each test can be run.
#[test]
fn keyed_temporal_code_is_written() {
    let emitted = emit_with(
        &[(
            "demo.keyed.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/graph/demo.keyed.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.keyed", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    // CEVAL-1: core's `replay` of a set is a source whose body yields the
    // set's delta, which the set's form publishes as that change (TIME-7).
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    assert!(
        core.contains("using yielded_type_ = ::hglrt::Yielded<::hglrt::set_delta<::hgraph::Int>>;"),
        "{core}"
    );
}

/// An unsupported dictionary key blocks what reaches it. A guarded direct
/// nested entry read, a constant set and a graph connection to a dictionary
/// child are written (TIME-1, FN-3, EXPR-7).
#[test]
fn a_keyed_form_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "enum Side { buy, sell }\n",
                "\n",
                "fn sides(values: dict<dict<Side, i64>, i64>) -> i64 {\n",
                "    when { return 1 }\n",
                "}\n",
                "\n",
                "fn constant_members() -> set<i64> => {1, 2}\n",
                "\n",
                "fn entry_a(book: dict<str, dict<str, i64>>) -> i64 {\n",
                "    when { if valid(book[\"A\"][\"B\"]) { return book[\"A\"][\"B\"] } }\n",
                "}\n",
                "\n",
                "fn child_a(book: dict<str, i64>) -> i64 => book[\"A\"]\n",
                "\n",
                "test enum_keys {\n",
                "    assert eval sides(values: [{{Side.buy: 1}: 1}]) == [1]\n",
                "}\n",
                "\n",
                "test a_constant_set {\n",
                "    assert eval constant_members() == [{1, 2}]\n",
                "}\n",
                "\n",
                "test an_entry_of_an_entry {\n",
                "    assert eval entry_a(book: [{\"A\": {\"B\": 1}}]) == [1]\n",
                "}\n",
                "\n",
                "test a_child_in_a_graph {\n",
                "    assert eval child_a(book: [{\"A\": 1}]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("enum_keys").as_deref(),
        Some(
            "m.hgl:18:31 the hgraph target does not write a temporal value of `dict<dict<Side, i64>, i64>` yet"
        )
    );
    assert_eq!(emitted.blocked("a_constant_set"), None);
    assert_eq!(emitted.blocked("an_entry_of_an_entry"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::checked_whole(::hglrt::keyed_child(::hglrt::keyed_child(book_hgl,"),
        "{unit}"
    );
    assert_eq!(emitted.blocked("a_child_in_a_graph"), None);
}

/// TIME-1, TIME-7 (#4702): an entry of an entry of `out` is read by a named key
/// and by one selected at runtime, of the output where the node writes once.
#[test]
fn nested_dictionary_reads_of_out_are_written() {
    for (read, key) in [
        ("out[\"A\"][\"B\"]", "::hgraph::Str{\"B\"}"),
        ("out[\"A\"][key]", "::hglrt::checked_whole(key_hgl)"),
    ] {
        let source = format!(
            concat!(
                "module m\n",
                "fn output(key: str) -> dict<str, dict<str, i64>> {{\n",
                "    inject out\n",
                "    when valid(key) {{\n",
                "        if valid(out) && {read} == 1 {{ return {{\"A\": {{\"B\": 2}}}} }}\n",
                "        return {{\"A\": {{\"B\": 1}}}}\n",
                "    }}\n",
                "}}\n",
                "test output_read {{\n",
                "    assert eval output(key: [\"B\"]) == [{{\"A\": {{\"B\": 1}}}}]\n",
                "}}\n",
            ),
            read = read,
        );
        let unit = keyed_unit(&source, read);
        assert!(!unit.contains("KeyedEvaluation"), "{read}\n{unit}");
        let line = unit
            .lines()
            .find(|line| line.contains("::hglrt::keyed_child(::hglrt::keyed_child(out_, "))
            .unwrap_or_else(|| panic!("{read}\n{unit}"));
        assert!(line.contains(key), "{read}: {line}");
    }
}

/// TIME-7: "`inject out` exposes that same result for reads". A
/// dictionary result is read whole as a dictionary input is, and a list
/// result as a list input is (TIME-1); neither is reported
/// (hgl-compiler#1223).
#[test]
fn a_dictionary_or_list_out_is_read_whole() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn net(key: str, quantity: i64) -> dict<str, i64> {\n",
                "    inject out\n",
                "    when {\n",
                "        var held: i64 = 0\n",
                "        if valid(out) { held = get(out, key, 0) }\n",
                "        return delta<dict<str, i64>>(updated: {key: held + quantity})\n",
                "    }\n",
                "}\n",
                "fn grown(value: i64) -> list<i64> {\n",
                "    inject out\n",
                "    when {\n",
                "        if !valid(out) { return [value] }\n",
                "        var all: list<i64> = out\n",
                "        append(all, value)\n",
                "        return all\n",
                "    }\n",
                "}\n",
                "test a_dictionary_out {\n",
                "    assert eval net(key: [\"a\", \"a\"], quantity: [1, 2]) == [{\"a\": 1}, {\"a\": 3}]\n",
                "}\n",
                "test a_list_out { assert eval grown(value: [1, 2]) == [[1], [1, 2]] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("a_dictionary_out"), None);
    assert_eq!(emitted.blocked("a_list_out"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert_eq!(
        unit.matches("::hglrt::checked_whole(out_)").count(),
        2,
        "{unit}"
    );
}

/// The program that reads `read`, an element of its result, in a handler.
fn element_read(result: &str, read: &str, value: &str) -> String {
    format!(
        concat!(
            "module m\n",
            "fn output(key: str) -> {result} {{\n",
            "    inject out\n",
            "    when valid(key) {{\n",
            "        if valid({read}) && {read} == 2 {{ return {value} }}\n",
            "        return {value}\n",
            "    }}\n",
            "}}\n",
            "test output_read {{\n",
            "    assert eval output(key: [\"B\"]) == [{value}]\n",
            "}}\n",
        ),
        result = result,
        read = read,
        value = value,
    )
}

/// TIME-1: an element of a list `out` is a child endpoint, read under its own
/// admission. It is not written as an index of `out` read whole, and stays
/// reported.
#[test]
fn an_element_of_a_list_out_is_reported() {
    let source = element_read("list<i64>", "out[0]", "[1]");
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported.len(), 1, "{:?}", emitted.reported);
    assert!(
        emitted.reported[0].ends_with("the hgraph target does not write a read of `out` yet"),
        "{:?}",
        emitted.reported
    );
}

/// TIME-1, TIME-7: an element of a list in a dictionary's entry is read through
/// the entry, and the dictionary is not read whole.
#[test]
fn an_element_of_a_list_in_an_entry_of_out_is_read() {
    let source = element_read("dict<str, list<i64>>", "out[\"A\"][0]", "{\"A\": [1]}");
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("output_read"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(unit.contains("::hglrt::keyed_child(out_, "), "{unit}");
    assert!(!unit.contains("::hglrt::checked_whole(out_)"), "{unit}");
}
