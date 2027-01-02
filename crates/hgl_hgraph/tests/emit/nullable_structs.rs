//! Temporal structs, and nullable structs and tuples, which are held whole
//! (TYPE-9, TYPE-14, TYPE-15).

use super::{assert_goldens, emit, emit_with};

/// TYPE-14, TYPE-15: a nullable of a bundled struct whose fields (at any
/// depth) are scalars, enums, optional scalars or enums, nested structs or
/// atomic structs keeps its struct's own form, with a null mark beside it
/// (`null_or`, TYPE-9, #965, #1234, #1605). One whose struct holds an optional
/// struct field or a list field (at any depth, including behind an atomic
/// field) is reported.
#[test]
fn a_nullable_struct_keeps_its_fields_and_one_with_a_list_field_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote {\n",
            "    amount: i64\n",
            "}\n",
            "struct Tagged {\n",
            "    amount: i64\n",
            "    tag: i64?\n",
            "}\n",
            "struct Nested {\n",
            "    id: i64\n",
            "    tagged: Tagged\n",
            "}\n",
            "struct Wrapped {\n",
            "    quote: atomic<Quote>\n",
            "    size: i64\n",
            "}\n",
            "struct MaybeInner {\n",
            "    inner: Quote?\n",
            "}\n",
            "struct Listed {\n",
            "    items: list<i64>\n",
            "}\n",
            "struct NestedListed {\n",
            "    listed: Listed\n",
            "}\n",
            "struct AtomicListed {\n",
            "    listed: atomic<Listed>\n",
            "}\n",
            "fn hold(value: Quote?) -> Quote? => value\n",
            "fn held(value: Tagged?) -> Tagged? => value\n",
            "fn nested(value: Nested?) -> Nested? => value\n",
            "fn wrapped(value: Wrapped?) -> Wrapped? => value\n",
            "fn maybe_inner(value: MaybeInner?) -> MaybeInner? => value\n",
            "fn listed(value: Listed?) -> Listed? => value\n",
            "fn nested_listed(value: NestedListed?) -> NestedListed? => value\n",
            "fn atomic_listed(value: AtomicListed?) -> AtomicListed? => value\n",
            "fn make(value: i64) -> Quote {\n",
            "    when { return Quote(amount: value) }\n",
            "}\n",
            "fn widen(value: i64) -> Quote? => hold(make(value))\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:33:16 the hgraph target does not write a temporal value of `MaybeInner?` yet",
            "m.hgl:34:11 the hgraph target does not write a temporal value of `Listed?` yet",
            "m.hgl:35:18 the hgraph target does not write a temporal value of `NestedListed?` yet",
            "m.hgl:36:18 the hgraph target does not write a temporal value of `AtomicListed?` yet",
        ],
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // TYPE-14: a `Quote` given as a `Quote?` is the same connection beside a mark.
    assert!(unit.contains("::hglrt::as_nullable<::hgraph::"), "{unit}");
    // A struct with a field that the plain bundle cannot hold names its fields.
    for name in ["Quote", "Tagged", "Nested", "Wrapped"] {
        let written = ["NativeTSB", "NominalTSB"].iter().any(|form| {
            unit.contains(&format!(
                "::hglrt::null_or<::hgraph::{form}<::hgl::m_hgl::m_::{name}_hgl"
            ))
        });
        assert!(written, "missing the form of `{name}?` in:\n{unit}");
    }
}

/// TYPE-9, TYPE-14 (#5464): a struct with a nullable tuple field is a plain
/// connection, with an abstract parent and without one: the field is the
/// tuple's form beside a null mark, and the struct's nominal bundle holds the
/// optional of the tuple's value.
#[test]
fn a_struct_with_a_nullable_tuple_field_is_a_connection() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Shape { name: str }\n",
            "struct Row : Shape { cells: tuple<i64, str>? }\n",
            "struct Loose { cells: tuple<i64, str>? }\n",
            "fn on(s: Shape) -> str { when valid(s.name) { return s.name } }\n",
            "fn row_on(x: Row) -> str => on(x)\n",
            "fn loose(x: Loose) -> i64 { when { return 1 } }\n",
            "fn held(x: atomic<Loose>) -> i64 { when { return 1 } }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let written: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/"))
        .map(|file| file.text.as_str())
        .collect();
    let of = "::hgl::m_hgl::m_::";
    let field = "::hgraph::Field<\"cells\", ::hglrt::null_or<::hgraph::UnNamedTSB<::hgraph::Field<\"0\", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<\"1\", ::hgraph::TS<::hgraph::Str>>>>>";
    for expected in [
        format!(
            "::hglrt::parted<{of}Row_hgl, ::hgraph::BundleParents<::hgraph::NominalTSB<{of}Shape_hgl, "
        ),
        format!("::hglrt::parted<{of}Loose_hgl, ::hgraph::BundleParents<>, {field}>"),
        "::hgraph::Field<\"cells\", ::hgraph::Optional<::hglrt::tuple_value<::hgraph::Int, ::hgraph::Str>>>".to_string(),
    ] {
        assert!(written.contains(&expected), "{expected}\n{written}");
    }
}

/// TYPE-9, TYPE-14 (#5464): what a nullable tuple declines alone it declines as
/// a field, and so does one with a part that has a held form of its own. A
/// nullable of a struct with such a field has no form yet.
#[test]
fn an_unwritten_nullable_tuple_field_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Order { q: i64 }\n",
            "struct Box<T> { value: T }\n",
            "struct Row { cells: tuple<i64, str>? }\n",
            "struct Listed { cells: tuple<list<i64>, str>? }\n",
            "struct Boxed { cells: tuple<i64, Box<atomic<Order>>>? }\n",
            "fn row(x: Row?) -> i64 { when { return 1 } }\n",
            "fn listed(x: Listed) -> i64 { when { return 1 } }\n",
            "fn boxed(x: Boxed) -> i64 { when { return 1 } }\n",
        ),
    )]);
    for ty in ["Row?", "Listed", "Boxed"] {
        let reason = format!("a temporal value of `{ty}` yet");
        assert!(
            emitted.reported.iter().any(|line| line.contains(&reason)),
            "{ty}: {:?}",
            emitted.reported
        );
    }
}

/// TYPE-9, TYPE-14 (#1604): a list of a nullable struct or tuple is a list of its
/// `null_or` form. A field of a position is selected in a graph with no node, and
/// a null test in a hook asks the position's mark.
#[test]
fn a_list_of_nullable_structs_keeps_the_children_of_each_position() {
    for (size, extent) in [("", ""), (", 2", ", 2")] {
        let source = format!(
            r#"module m
struct Quote {{
    bid: i64
    ask: i64
}}
export fn ask(rows: list<Quote?{size}>) -> i64 => rows[0].ask
export fn absent(rows: list<Quote?{size}>) -> bool {{ when valid(rows[0]) {{ return rows[0] == null }} }}
export fn pairs(rows: list<tuple<i64, i64>?{size}>) -> i64 {{ when {{ return 1 }} }}
"#
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, [] as [&str; 0]);
        let unit = emitted.module_cpp("m");
        for written in [
            format!(
                "::hgraph::TSL<::hglrt::null_or<::hgraph::NativeTSB<::hgl::m_hgl::m_::Quote_hgl>>{extent}>"
            ),
            "::hgraph::TSL<::hglrt::null_or<::hgraph::UnNamedTSB<".to_string(),
            "::hglrt::element_port(rows_hgl, 0".to_string(),
            "::hglrt::held_port(".to_string(),
            "::hglrt::fn_is_null<::hglrt::read_as::admitted_value>(::hglrt::child(rows_hgl, 0"
                .to_string(),
        ] {
            assert!(unit.contains(&written), "{written} in\n{unit}");
        }
        assert!(!unit.contains("ProjectNullablePayload"), "{unit}");
    }
}

/// TYPE-9, TYPE-14: a list of a nullable that has no form alone, one of a struct
/// with a list field among them, is reported, as is one of a nullable list.
#[test]
fn a_list_of_an_unwritten_nullable_is_reported() {
    for ty in ["list<Listed?>", "list<Listed?, 2>", "list<list<i64>?>"] {
        let source = format!(
            "module m\nstruct Listed {{\n    items: list<i64>\n}}\nfn seen(rows: {ty}) -> i64 {{ when {{ return 1 }} }}\n"
        );
        let emitted = emit(&[("m.hgl", &source)]);
        let reason = format!("a temporal value of `{ty}`");
        assert!(
            emitted.reported.iter().any(|line| line.contains(&reason)),
            "{ty}: {:?}",
            emitted.reported
        );
    }
}

/// TYPE-14: shared nested structs in a nullable struct are memoized by
/// concrete type so repeated occurrences do not trigger exponential revisits
/// (#1234).
#[test]
fn a_nullable_struct_with_shared_nested_fields_is_memoized() {
    let mut source = String::from("module m\nstruct Level0 {\n    v: i64\n    tag: i64?\n}\n");
    for level in 1..=8 {
        let prev = level - 1;
        source.push_str(&format!(
            "struct Level{level} {{\n    a: Level{prev}\n    b: Level{prev}\n    c: Level{prev}\n    d: Level{prev}\n    e: Level{prev}\n    f: Level{prev}\n}}\n"
        ));
    }
    source.push_str("fn hold(value: Level8?) -> Level8? => value\n");
    let emitted = emit(&[("m.hgl", &source)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::null_or<::hgl::m_hgl::m_::schema_"),
        "{unit}"
    );
}

/// TYPE-14, TYPE-15 and OPS-2: `==` and `!=` of two connections of one
/// nullable type, written in a graph, are the lifted `eq_<T>` and `ne_<T>`
/// (FN-6): `::hglrt::CompareNullable` compares them whole on each
/// publication of either, and nothing is raised. The test that reaches
/// them is run.
#[test]
fn two_nullable_connections_compare_whole_in_a_graph() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn same(a: i64?, b: i64?) -> bool => a == b\n",
                "fn other(a: i64?, b: i64?) -> bool => a != b\n",
                "\n",
                "test nullable_is_whole {\n",
                "    assert eval same(a: [1, null, null], b: [1, _, null]) == [true, false, true]\n",
                "    assert eval other(a: [1, null, null], b: [1, _, null]) == [false, true, false]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("nullable_is_whole"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let schema = "::hgraph::TS<::hgraph::Optional<::hgraph::Int>>";
    assert!(
        unit.contains(&format!(
            "::hglrt::shared_node<::hglrt::CompareNullable<{schema}, true>>(wiring_, a_hgl, b_hgl)"
        )),
        "{unit}"
    );
    assert!(
        unit.contains(&format!(
            "::hglrt::shared_node<::hglrt::CompareNullable<{schema}, false>>(wiring_, a_hgl, b_hgl)"
        )),
        "{unit}"
    );
}

/// TYPE-14, TYPE-15 and OPS-2 (#1777): a graph input of `tuple<i64, i64>?`
/// has an endpoint for each position and a null mark, `null_or`; its test against null
/// is `::hglrt::CompareNull` and two of them compare whole. The tests that
/// reach them are run, and each trace cell of the nullable tuple is written
/// whole, as a nullable struct's is (TST-5).
#[test]
fn a_nullable_tuple_connection_is_tested_and_compared_in_a_graph() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn present(x: tuple<i64, i64>?) -> bool => x != null\n",
                "fn same(a: tuple<i64, i64>?, b: tuple<i64, i64>?) -> bool => a == b\n",
                "\n",
                "test whole_tuple_or_null {\n",
                "    let some: tuple<i64, i64>? = (1, 2)\n",
                "    assert eval present(x: [some, null]) == [true, false]\n",
                "    assert eval same(a: [some, null], b: [some, some]) == [true, false]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("whole_tuple_or_null"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let payload = "::std::tuple<::hgraph::Int, ::hgraph::Int>";
    let schema = "::hglrt::null_or<::hgraph::UnNamedTSB<::hgraph::Field<\"0\", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<\"1\", ::hgraph::TS<::hgraph::Int>>>>";
    for written in [
        format!("::hglrt::shared_node<::hglrt::CompareNull<{schema}, false>>(wiring_, x_hgl)"),
        format!(
            "::hglrt::shared_node<::hglrt::CompareNullable<{schema}, true>>(wiring_, a_hgl, b_hgl)"
        ),
        format!(
            "::hglrt::testing::Cell<::std::optional<{payload}>>{{::hglrt::testing::Whole<::std::optional<{payload}>>"
        ),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TYPE-14, TYPE-16 (#1777): a nullable tuple with a collection position,
/// and one with a
/// `timezone?` or `zoned_time?` position are reported, not written. A connection
/// of a tuple given where its `T?` is expected is written (#2501). A
/// delta of a nullable tuple is written where it is `yield`ed, returned, a trace
/// cell, or returned by an instance of a user's generic function (TIME-7,
/// #1605). In `wrapped`, the atomic position makes the tuple non-ordinary. Its
/// `?` marks omission, so the input has a tuple schema (TYPE-9, TYPE-14). The comparison still requires a nullable
/// schema and is reported at `x != null` (OPS-2).
#[test]
fn a_nullable_tuple_the_target_cannot_hold_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Empty {}\n",
                "struct Plain {\n",
                "    a: i64\n",
                "}\n",
                "fn listed(x: tuple<list<i64>, i64>?) -> bool => x != null\n",
                "fn no_position(x: tuple<>?) -> bool => x != null\n",
                "fn no_field(x: tuple<Empty, i64>?) -> bool => x != null\n",
                "fn wrapped(x: tuple<atomic<Plain>, i64>?) -> bool => x != null\n",
                "fn widen(x: tuple<i64, i64>) -> tuple<i64, i64>? => x\n",
                "fn present(x: tuple<i64, i64>?) -> bool => x != null\n",
                "fn drive() -> tuple<i64, i64>? {\n",
                "    let change: delta<tuple<i64, i64>> = (null, 5)\n",
                "    yield 0s: (1, 2)\n",
                "    yield 1s: change\n",
                "}\n",
                "fn give(x: i64) -> tuple<i64, i64>? {\n",
                "    when {\n",
                "        let change: delta<tuple<i64, i64>> = (null, x)\n",
                "        return change\n",
                "    }\n",
                "}\n",
                "test a_delta_cell {\n",
                "    let some: tuple<i64, i64>? = (1, 2)\n",
                "    let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "    assert eval present(x: [some, d]) == [true, true]\n",
                "}\n",
                "fn gives<T>(x: T) -> tuple<i64, i64>? {\n",
                "    when modified(x) {\n",
                "        let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "        return d\n",
                "    }\n",
                "}\n",
                "fn caught(x: i64) -> tuple<i64, i64>? {\n",
                "    let seen = capture(gives, x)\n",
                "    return seen.value\n",
                "}\n",
                "fn zoned(x: tuple<timezone?, i64>?) -> i64 => if x != null { x[1] } else { 0 }\n",
                "fn timed(x: tuple<zoned_time?, i64>?) -> bool => x != null\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let mut reported = emitted.reported.clone();
    reported.sort();
    assert_eq!(
        reported,
        vec![
            "m.hgl:38:10 the hgraph target does not write a temporal value of `tuple<timezone?, i64>?` yet",
            "m.hgl:39:10 the hgraph target does not write a temporal value of `tuple<zoned_time?, i64>?` yet",
            "m.hgl:6:11 the hgraph target does not write a temporal value of `tuple<list<i64>, i64>?` yet",
            "m.hgl:9:54 the hgraph target does not write this connection yet",
        ]
    );
}

/// TIME-7, TYPE-16, ERR-7 (#1777, #1605): a delta that reaches a nullable tuple
/// inside another value, a tuple's position or a list's element, is written
/// where it is returned, yielded or a trace cell, as a whole value is.
#[test]
fn a_delta_into_a_nested_nullable_tuple_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn outer(x: i64) -> tuple<tuple<i64, i64>?, i64> {\n",
                "    when modified(x) {\n",
                "        let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "        let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "        return o\n",
                "    }\n",
                "}\n",
                "fn caught(x: i64) -> tuple<tuple<i64, i64>?, i64> {\n",
                "    let seen = capture(outer, x)\n",
                "    return seen.value\n",
                "}\n",
                "fn listed(x: i64) -> list<tuple<tuple<i64, i64>?, i64>> {\n",
                "    when modified(x) {\n",
                "        let d: delta<tuple<i64, i64>> = (null, x)\n",
                "        let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "        return delta<list<tuple<tuple<i64, i64>?, i64>>>(updated: {0: o})\n",
                "    }\n",
                "}\n",
                "fn drive() -> tuple<tuple<i64, i64>?, i64> {\n",
                "    let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "    let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "    yield 0s: ((1, 2), 3)\n",
                "    yield 1s: o\n",
                "}\n",
                "fn whole(x: tuple<tuple<i64, i64>?, i64>) -> tuple<tuple<i64, i64>?, i64> => x\n",
                "test cells {\n",
                "    let some: tuple<tuple<i64, i64>?, i64> = ((1, 2), 3)\n",
                "    let none: tuple<tuple<i64, i64>?, i64> = (null, 3)\n",
                "    let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "    let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "    assert eval whole(x: [some, o]) == [some, some]\n",
                "}\n",
                "test whole_values {\n",
                "    let some: tuple<tuple<i64, i64>?, i64> = ((1, 2), 3)\n",
                "    let none: tuple<tuple<i64, i64>?, i64> = (null, 3)\n",
                "    assert eval whole(x: [some, none]) == [some, none]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("whole_values"), None);
    assert_eq!(emitted.blocked("cells"), None);
}

/// TYPE-9, TYPE-14 and OPS-2 (#5189): two connections of `Quote?` compare whole
/// in a graph, as two of a nullable tuple do, by the payload's selected equality
/// where the program declares one.
#[test]
fn two_nullable_struct_connections_compare_whole_in_a_graph() {
    let unit = super::module(concat!(
        "module m\n",
        "struct Quote {\n",
        "    bid: f64\n",
        "    ask: f64\n",
        "}\n",
        "struct Grade {\n",
        "    label: str\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
        "fn same(a: Quote?, b: Quote?) -> bool => a == b\n",
        "fn other(a: Quote?, b: Quote?) -> bool => a != b\n",
        "fn graded(a: Grade?, b: Grade?) -> bool => a == b\n",
    ));
    for written in [
        "::hglrt::CompareNullable<::hglrt::null_or<",
        ", true>>(wiring_, a_hgl, b_hgl)",
        ", false>>(wiring_, a_hgl, b_hgl)",
        ", true, equal_",
        "static bool same(const ::std::optional<",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// OPS-2, TST-1 (#1777): two connections of a nullable tuple whose position
/// has an equality the program declares compare by it in a graph, `==` and
/// `!=`: `CompareNullable` takes a struct beside the graph's nodes whose
/// `same` is the comparison value code writes. One with no declared part
/// compares by C++'s `==`.
#[test]
fn a_nullable_tuple_compares_by_its_positions_selected_equality_in_a_graph() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Grade {\n",
                "    label: str\n",
                "    rank: i64\n",
                "}\n",
                "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
                "fn same(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a == b\n",
                "fn other(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a != b\n",
                "fn plain(a: tuple<i64, i64>?, b: tuple<i64, i64>?) -> bool => a == b\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let plain = "::hglrt::null_or<::hgraph::UnNamedTSB<::hgraph::Field<\"0\", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<\"1\", ::hgraph::TS<::hgraph::Int>>>>";
    for written in [
        "::hglrt::CompareNullable<".to_string(),
        ", true, equal_".to_string(),
        ", false, equal_".to_string(),
        "static bool same(const ::std::optional<::std::tuple<".to_string(),
        format!("::hglrt::CompareNullable<{plain}, true>>(wiring_, a_hgl, b_hgl)"),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TYPE-14, TYPE-9, TIME-9a (#2501): a connection of a struct or a tuple given where
/// its nullable is taken, by a node, a graph, a return or a branch, is the same
/// connection beside a null mark. One given for the nullable of an abstract
/// struct is wired as a cast is, which keeps the struct given.
#[test]
fn a_composite_connection_is_widened_to_its_nullable() {
    let unit = super::module(concat!(
        "module m\n",
        "struct Quote {\n",
        "    bid: i64\n",
        "    ask: i64\n",
        "}\n",
        "abstract struct Shape {\n",
        "    name: str\n",
        "}\n",
        "struct Round : Shape {\n",
        "    radius: f64\n",
        "}\n",
        "fn seen(quote: Quote?) -> i64 { when { return 1 } }\n",
        "fn paired(pair: tuple<i64, str>?) -> i64 { when { return 1 } }\n",
        "fn shaped(shape: Shape?) -> i64 { when { return 1 } }\n",
        "fn wide(quote: Quote) -> Quote? => quote\n",
        "fn given(quote: Quote) -> i64 => seen(quote)\n",
        "fn given_pair(pair: tuple<i64, str>) -> i64 => paired(pair)\n",
        "fn picked(on: bool, quote: Quote, other: Quote?) -> Quote? =>\n",
        "    if on { wide(quote) } else { other }\n",
        "fn given_round(round: Round) -> i64 => shaped(round)\n",
        "fn given_shape(shape: Shape) -> i64 => shaped(shape)\n",
    ));
    for written in [
        "return ::hglrt::as_nullable<::hgraph::NativeTSB<::hgl::m_hgl::m_::Quote_hgl>>(wiring_, quote_hgl)",
        "::hglrt::as_nullable<::hgraph::UnNamedTSB<",
        ">>(wiring_, pair_hgl)",
        "(round_hgl, true)",
        "(shape_hgl, true)",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // TYPE-3: a `Round` is taken as the `Shape` that it inherits from.
    assert_eq!(unit.matches("::hglrt::cast_port<").count(), 2, "{unit}");
}

/// TYPE-14: a connection of T is one of `T?` where one is taken, through
/// hgraph's own widening of its port (`Port::as`): given to a node's input,
/// returned as a graph's result, and given to a `ref` parameter of `T?`,
/// whose `REF` input designates the widened view (FN-16).
#[test]
fn a_connection_of_t_is_widened_where_a_nullable_is_taken() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn shown(x: i64?) -> bool {\n",
                "    when { return valid(x) }\n",
                "}\n",
                "\n",
                "fn widened(x: i64) -> bool => shown(x)\n",
                "\n",
                "fn widened_result(x: i64) -> i64? => x\n",
                "\n",
                "fn pick(flag: bool, ref low: i64?) -> ref i64? {\n",
                "    when modified(flag) { return low }\n",
                "}\n",
                "\n",
                "fn picked(flag: bool, low: i64) -> i64? => pick(flag, low)\n",
                "\n",
                "test widens {\n",
                "    assert eval widened(x: [1]) == [true]\n",
                "    assert eval widened_result(x: [1]) == [1]\n",
                "}\n",
                "\n",
                "test designates {\n",
                "    assert eval picked(flag: [true], low: [1]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("widens"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "const auto port_00_ = (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();"
        ) && unit.contains("::hgl::m_hgl::m_::w_::shown_hgl(wiring_, port_00_)"),
        "{unit}"
    );
    assert!(
        unit.contains("return (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();"),
        "{unit}"
    );
    assert_eq!(emitted.blocked("designates"), None);
    assert!(
        unit.contains(
            "const auto port_00_ = (low_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();"
        ) && unit.contains("::hgl::m_hgl::m_::w_::pick_hgl(wiring_, flag_hgl, port_00_)"),
        "{unit}"
    );
}

/// The temporal forms of a struct, a tuple, an atomic struct and a
/// nullable scalar, as the target writes them (TYPE-9, TYPE-15, TYPE-16,
/// TIME-1, TIME-7, TIME-9, EXPR-7): a struct is hgraph's nominal bundle,
/// whose whole value is the aggregate the value code writes; a field is a
/// child of its own, in a hook and in a graph; a nullable is hgraph's
/// `TS<Optional<T>>`. Everything is written, and each test can be run.
#[test]
fn temporal_structs_and_nullables_are_written() {
    let emitted = emit_with(
        &[(
            "demo.structs.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/graph/demo.structs.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.structs", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let file = |path: &str| {
        emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap()
            .text
            .clone()
    };
    // TYPE-9: beside the aggregate, its nominal schema; a struct with an
    // optional field has each field's own form.
    let types = file("modules/type-demo-structs.h");
    assert!(
        types.contains(
            "struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>"
        ),
        "{types}"
    );
    let unit: String = emitted
        .output
        .files
        .iter()
        .filter(|file| {
            file.path.starts_with("modules/mod-demo-structs.") && file.path.ends_with(".cpp")
        })
        .map(|file| file.text.as_str())
        .collect();
    assert!(
        unit.contains(
            "::hgraph::Out<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> out_"
        ),
        "{unit}"
    );
    assert!(
        unit.contains("::hgraph::Field<\"note\", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>"),
        "{unit}"
    );
    // EXPR-7: a field of a struct's connection is the child's own.
    assert!(unit.contains("::hglrt::field_port<0>("), "{unit}");
}

/// Report temporal shapes still beyond the target: a struct whose field
/// has no form of its own (a set of sets), a struct with an
/// unsupported generic value argument kind (`str`). A standalone tuple
/// with an atomic struct position has a schema (TYPE-9, FN-12).
#[test]
fn temporal_structs_not_written_yet_are_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Listed {\n",
            "    values: set<set<i64>>\n",
            "}\n",
            "struct Labeled<const tag: str> {\n",
            "    value: i64\n",
            "}\n",
            "fn listed(value: Listed) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn labeled(value: Labeled<\"a\">) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "struct Plain {\n",
            "    value: i64\n",
            "}\n",
            "fn paired(value: tuple<atomic<Plain>, i64>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:8:11 the hgraph target does not write a temporal value of `Listed` yet",
            "m.hgl:11:12 the hgraph target does not write a temporal value of `Labeled<\"a\">` yet",
        ]
    );
}
