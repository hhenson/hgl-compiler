//! Structs, sets, dictionaries and deltas as values, and generic structs by
//! their arguments (TYPE-3 to TYPE-6, TYPE-9, TYPE-16, TYPE-18).

use super::{assert_goldens, emit, emit_with, provides_values};

/// TYPE-9: a whole atomic struct can carry supported set, map and growing
/// list fields to lifted helpers. The unsupported shape is reported at
/// the declaration and the trace that uses it.
#[test]
fn atomic_struct_collection_fields_are_emitted_independently() {
    let emitted = emit_with(
        &[(
            "demo.atomic_collection_fields.hgl",
            include_str!("../fixtures/demo.atomic_collection_fields.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let trace_diagnostic = "demo.atomic_collection_fields.hgl:39:36 the hgraph target does not write a temporal value of `atomic<WithPairs>` yet";
    assert_eq!(
        emitted.reported,
        [
            "demo.atomic_collection_fields.hgl:22:16 the hgraph target does not write a temporal value of `atomic<WithPairs>` yet",
            trace_diagnostic,
        ]
    );
    assert_eq!(
        emitted
            .blocked("an_atomic_struct_with_an_unsupported_dictionary")
            .as_deref(),
        Some(trace_diagnostic)
    );
    for name in [
        "an_atomic_struct_with_a_set",
        "an_atomic_struct_with_a_dictionary",
        "an_atomic_struct_with_a_list",
        "a_scalar_in_the_same_module",
    ] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// TYPE-3, TYPE-9, TYPE-14, GEN-10: a struct with a tuple field, and one
/// with a type pack, is held as a nominal bundle whose tuple field is the
/// structural bundle of its positions, so each is a temporal value: a
/// node's result, an eval's trace, an atomic struct's whole (#1815).
#[test]
fn structs_with_tuple_fields_are_temporal_values() {
    let emitted = emit_with(
        &[(
            "demo.tuple_fields.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/types/demo.tuple_fields.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-tuple_fields.h")
        .expect("generated file")
        .text;
    assert!(
        types.contains(
            "::hgraph::Field<\"cells\", ::hglrt::tuple_value<::hgraph::Str, ::hgraph::Int>>"
        ),
        "{types}"
    );
    // GEN-10: the pack's types each take their own schema.
    assert!(
        types.contains("::hgraph::BundleArguments<::hglrt::bundle_value<Ts_p_>...>"),
        "{types}"
    );
    // GEN-10, TYPE-11: bundle_value maps each expanded tuple position to
    // its schema in structs.h. A window contributes its list of samples.
    for positions in [
        "::hgraph::Str, Ts_p_...",
        "Ts_p_..., ::hglrt::list<::hgraph::Int>",
        "T_p_, ::hglrt::list<::hgraph::Int>",
        "::hgraph::Int, ::hglrt::list<::hgraph::Int>",
    ] {
        let field =
            format!("::hgraph::Field<\"cells\", ::hglrt::bundle_value<::std::tuple<{positions}>>>");
        assert!(types.contains(&field), "missing {field} in\n{types}");
    }
    // TYPE-11: a computed maximum has no spelling in the template, so no
    // schema names a bundle of its struct; a parameter's window has one.
    for computed in ["TickBound_hgl", "TimeBound_hgl", "DirectBound_hgl"] {
        assert!(
            !types.contains(&format!(
                "::hgraph::native_bundle<::hgl::demo_hgl::tuple_fields_hgl::m_::{computed}"
            )),
            "{types}"
        );
    }
    assert!(
        types.contains(
            "struct hgraph::native_bundle<::hgl::demo_hgl::tuple_fields_hgl::m_::Bound_hgl<N_p_>>"
        ),
        "{types}"
    );
}

/// TYPE-9, GEN-10 (#1173): a struct with no field applied to an atomic is
/// hgraph's held bundle with its name alone, no part after its parents.
#[test]
fn a_struct_with_no_field_applied_to_an_atomic_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Quote {\n",
                "    bid: i64\n",
                "}\n",
                "struct Tag<...Ts> {}\n",
                "fn tag(t: Tag<atomic<Quote>>) -> Tag<atomic<Quote>> {\n",
                "    when all_valid(t) { return t }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let written: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    assert!(written.contains("::hgraph::HeldNominalBundle<"));
    assert!(
        written.contains(", ::hgraph::BundleParents<>>>"),
        "{written}"
    );
    assert!(!written.contains("BundleParents<>, >"), "{written}");
}

/// Schema identity includes the applied type and value arguments (TYPE-3), and
/// the same schema is usable by both sides of a trace (TYPE-9, CEVAL-3, CEVAL-4).
/// The behaviour is Core's; the source text is cut to the declarations and
/// uses whose header names this test asserts.
#[test]
fn concrete_generic_structs_use_applied_bundle_schemas() {
    let emitted = emit_with(
        &[(
            "demo.generic-struct-traces.hgl",
            r#"module demo.generic_struct_traces

struct Bucket<const N: i64> { value: i64 }

struct Mixed<T, const N: i64> { value: T }

struct InferredSized<N> { items: list<i64, N> }

struct InferredRow<T, N> { items: list<T, N> }

test applied_bundle_schemas {
    let bucket: Bucket<1> = Bucket<1>(value: 1)
    let mixed: Mixed<i64, 1> = Mixed<i64, 1>(value: 2)
    let sized: InferredSized<2> = InferredSized<2>(items: [3, 4])
    let row: InferredRow<i64, 2> = InferredRow<i64, 2>(items: [5, 6])
    assert bucket.value + mixed.value + sized.items[0] + row.items[0] == 11
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-generic_struct_traces.h")
        .expect("generated types header")
        .text;
    assert!(types.contains("::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>"));
    assert!(types.contains("::hglrt::nominal_struct_name<\"Bucket\", ::hglrt::value_arg<N_p_>>"));
    assert!(types.contains(
        "::hglrt::nominal_struct_name<\"Mixed\", ::hglrt::type_arg_slot, ::hglrt::value_arg<N_p_>>"
    ));
    assert!(
        types.contains("::hglrt::nominal_struct_name<\"InferredSized\", ::hglrt::value_arg<N_p_>>")
    );
    assert!(types.contains(
        "::hglrt::nominal_struct_name<\"InferredRow\", ::hglrt::type_arg_slot, ::hglrt::value_arg<N_p_>>"
    ));
}

/// Structs, sets, dictionaries and deltas as values (TYPE-3 to TYPE-6,
/// TYPE-14, TYPE-16, EXPR-3, ERR-6, CTRL-12), an enum's member made from a
/// value (TYPE-7), a zone and a time in it (TYPE-2), a `T?` compared with
/// a `T`, and a `var` place beside an argument that runs statements
/// (FN-15), as the target writes them, with the runtime library's
/// natives. Everything is written, and each test can be run. A struct is
/// in its module's types header, after the structs it holds.
#[test]
fn composite_values_are_written() {
    let emitted = emit_with(
        &[(
            "demo.composites.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/values/demo.composites.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.composites", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-composites.h")
        .unwrap()
        .text;
    // UNIT-6: `Line` is declared before `Point`, which it holds.
    let point = types.find("\nstruct Point_hgl\n").unwrap();
    let line = types.find("\nstruct Line_hgl\n").unwrap();
    assert!(point < line, "{types}");
}

/// GEN-13 and FN-17: a field default's lambda keeps the struct's type
/// arguments even if neither its parameter nor its result depends on them.
#[test]
fn generic_field_defaults_write_both_lambda_types() {
    let emitted = emit_with(
        &[(
            "demo.field_defaults.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/generics/demo.field_defaults.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-field_defaults.cpp")
        .unwrap();
    for ty in ["Int", "Float"] {
        let local = format!("::std::optional<::hgraph::{ty}> item_hgl = ::std::nullopt;");
        assert!(module.text.contains(&local), "Missing lambda local {local}");
    }
}

/// UNIT-9, TYPE-5, CTRL-12/15: the default a field takes is the last one
/// its parents in list order and its own body give, and the layout keeps
/// the first path's slot. Each case is written and runs.
#[test]
fn inherited_defaults_resolve_in_parent_order() {
    let emitted = emit(&[(
        "demo.inherited_defaults.hgl",
        include_str!(
            "../../../hgl_cli/tests/hgraph/fixtures/full/generics/demo.inherited_defaults.hgl"
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for name in [
        "a_declaration_without_a_default_removes_none",
        "a_field_reached_by_two_paths_takes_the_last_parents_default",
        "a_default_survives_a_defaultless_path",
        "a_shared_fields_place_is_the_first_paths",
    ] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// What the target does not write of the composites yet is reported
/// where it is written, and nothing is miswritten: a struct that holds
/// itself (TYPE-6) and an application of a generic struct that its C++
/// template would not be. A field of an abstract struct assigned and a
/// dictionary's entry given to a `var` parameter are written (EXPR-3,
/// FN-15).
#[test]
fn composite_forms_not_written_yet_are_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Node {\n",
            "    value: i64\n",
            "    parts: atomic<dict<str, Node>> = {:}\n",
            "}\n",
            "struct Made {\n",
            "    value: i64 = {\n",
            "        let a = 20\n",
            "        a + 1\n",
            "    }\n",
            "}\n",
            "abstract struct Shape { id: i64 }\n",
            "struct Round : Shape { radius: f64 }\n",
            "const fn renumbered(shape: Shape) -> Shape {\n",
            "    var changed = shape\n",
            "    changed.id = 2\n",
            "    return changed\n",
            "}\n",
            "const fn bump(var count: i64, by: i64) {\n",
            "    count = by\n",
            "}\n",
            "const fn given(book: dict<str, i64>) -> dict<str, i64> {\n",
            "    var changed = book\n",
            "    bump(changed[\"a\"], 1)\n",
            "    return changed\n",
            "}\n",
            "const fn made() -> i64 => Made().value\n",
            "struct Maybe<T> { value: T? }\n",
            "abstract struct Marker {}\n",
            "struct Mark<T> : Marker { tag: list<T> = [] }\n",
            "const fn read(box: Maybe<i64?>) -> i64? => box.value\n",
            "const fn marked() -> Mark<delta<i64?>> => Mark<delta<i64?>>()\n",
            "const fn whole(change: delta<Maybe<atomic<list<i64>>>>) -> bool => change.value == null\n",
            "struct Snapshot<T> { value: atomic<T> }\n",
            "struct Wrap<T> { inner: Maybe<T> }\n",
            "abstract struct Root<T> { held: T }\n",
            "abstract struct Mid<T> : Root<T?> {}\n",
            "struct Tip : Mid<i64?> {}\n",
            "const fn unwrapped(box: Wrap<i64?>) -> i64? => box.inner.value\n",
            "const fn snapped(change: delta<Snapshot<list<i64>?>>) -> delta<atomic<list<i64>?>>? => change.value\n",
            "struct Held { value: atomic<list<i64>> }\n",
            "const fn kept(change: delta<dict<str, Held>>) -> bool => true\n",
            "test noded {\n",
            "    assert Node(value: 1).value == 1\n",
            "}\n",
        ),
    )]);
    let holds_itself = "m.hgl:2:8 the hgraph target does not write a struct that holds itself yet";
    assert_eq!(
        emitted.reported,
        [
            holds_itself,
            // TYPE-14: `T?` of an `i64?` is an `i64?`, where the template's
            // field would be an optional of one.
            "m.hgl:31:15 the hgraph target does not write the type `Maybe<i64?>` yet",
            // TYPE-16: an atomic's delta is the whole value, which the
            // template, given the value the atomic holds, would not have.
            "m.hgl:33:16 the hgraph target does not write the type `delta<Maybe<atomic<list<i64>>>>` yet",
            // A parent written `Root<T?>`, its `T` given an `i64?`.
            "m.hgl:38:8 the hgraph target does not write the type `Mid<i64?>` yet",
            // A field that names `Maybe<T>`, given an `i64?`, is that
            // application.
            "m.hgl:39:20 the hgraph target does not write the type `Wrap<i64?>` yet",
            // A nullable given a parameter an atomic holds: its delta's
            // property is the atomic's optional delta, where the template's
            // would be an optional of an optional (TYPE-16).
            "m.hgl:40:18 the hgraph target does not write the type `delta<Snapshot<list<i64>?>>` yet",
        ]
    );
    assert_eq!(emitted.blocked("noded").as_deref(), Some(holds_itself));
}

/// TYPE-16: the delta of a list's element or a dictionary's value that
/// is an atomic is the whole value, `atomic<V>`'s, or the atomic's own
/// optional, `atomic<W?>`'s, whose `value` is the whole `W?`. The
/// library's delta of a list or a dictionary takes the member's delta
/// as its last argument where the default, the delta of the value the
/// atomic holds, is not it (hgl-compiler#1137): at any depth, and in a
/// constructor. The case is core's `delta_atomic_nullable_member_text`.
#[test]
fn atomic_member_deltas_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn opt_items(change: delta<list<atomic<list<i64>?>>>) -> dict<i64, delta<atomic<list<i64>?>>> => change.updated\n",
                "const fn items(change: delta<list<atomic<list<i64>>>>) -> dict<i64, list<i64>> => change.updated\n",
                "const fn fixed(change: delta<list<atomic<list<i64>?>, 2>>) -> set<i64> => change.removed\n",
                "const fn opt_book(change: delta<dict<str, atomic<list<i64>?>>>) -> dict<str, delta<atomic<list<i64>?>>> => change.updated\n",
                "const fn book(change: delta<dict<str, atomic<list<i64>>>>) -> dict<str, list<i64>> => change.updated\n",
                "const fn nested(change: delta<list<list<atomic<list<i64>>>>>) -> bool => true\n",
                "struct Pages { lines: list<atomic<list<i64>>> }\n",
                "const fn pages(change: delta<Pages>) -> bool => true\n",
                "const fn plain(change: delta<list<list<i64>>>) -> bool => true\n",
                "const fn made() -> delta<list<atomic<list<i64>?>>> =>\n",
                "    delta<list<atomic<list<i64>?>>>(updated: {0: delta<atomic<list<i64>?>>()}, removed: {1,})\n",
                "const fn bare() -> delta<list<atomic<list<i64>?>>> => delta<list<atomic<list<i64>?>>>(updated: {0: [1, 2]})\n",
                "const fn made_book() -> delta<dict<str, atomic<list<i64>>>> =>\n",
                "    delta<dict<str, atomic<list<i64>>>>(updated: {\"a\": [1]})\n",
                "test atomic_members {\n",
                "    assert made() == made()\n",
                "    assert bare() != made()\n",
                "    assert made_book() == made_book()\n",
                "}\n",
            ),
        )],
        &provides_values,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("atomic_members"), None);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let list = "::hglrt::list<::hgraph::Int>";
    let opt = format!("::std::optional<{list}>");
    let atomic_opt = format!("::hglrt::nullable_delta<{list}, {list}>");
    for written in [
        // `atomic<list<i64>?>`: the atomic's optional.
        format!("::hglrt::list_delta<::hglrt::list<{opt}>, {atomic_opt}>"),
        format!("::hglrt::list_delta<::std::array<{opt}, 2>, {atomic_opt}>"),
        format!("::hglrt::dict_delta<::hgraph::Str, {opt}, {atomic_opt}>"),
        // `atomic<list<i64>>`: the whole list.
        format!("::hglrt::list_delta<::hglrt::list<{list}>, {list}>"),
        format!("::hglrt::dict_delta<::hgraph::Str, {list}, {list}>"),
        // An element that holds an atomic: its delta, whose own member
        // delta is the atomic's.
        format!(
            "::hglrt::list_delta<::hglrt::list<::hglrt::list<{list}>>, ::hglrt::list_delta<::hglrt::list<{list}>, {list}>>"
        ),
        // A constructor names the member's delta too.
        format!("::hglrt::list_delta_of<::hglrt::list<{opt}>, {atomic_opt}>"),
        // A list of no atomic keeps the library's default.
        format!("::hglrt::list_delta<::hglrt::list<{list}>>"),
    ] {
        assert!(module.contains(&written), "Missing {written}");
    }
}

/// EXPR-3: a field of an abstract struct rooted in a `var` is a place,
/// written through the class's `_place_` function, which gives the value
/// a copy of its own where another shares it (`hglrt::owned`). FN-15: a
/// dictionary's entry given to a `var` parameter is
/// `hglrt::entry_at`, which fails where the key is not there; held
/// beside an argument that runs statements, its key is held first. A
/// field of an abstract struct beside an argument that reads its local
/// runs on a copy written back. The programs are those of issue #943.
#[test]
fn abstract_fields_and_dictionary_entries_are_places() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Base { x: i64 }\n",
            "struct Concrete : Base { y: i64 }\n",
            "const fn bump(var item: i64) { item += 2 }\n",
            "const fn set_read(var item: i64, seen: Base) { item = 9 }\n",
            "const fn set_with(var item: i64, next: i64) { item = next }\n",
            "const fn updated(input: Base) -> i64 {\n",
            "    var value: Base = input\n",
            "    value.x = 6\n",
            "    set_read(value.x, value)\n",
            "    return value.x\n",
            "}\n",
            "const fn entry() -> i64 {\n",
            "    var values: dict<str, i64> = {\"k\": 4}\n",
            "    values[\"new\"] = 8\n",
            "    bump(values[\"k\"])\n",
            "    set_with(values[\"k\"], {\n",
            "        values[\"other\"] = 1\n",
            "        3\n",
            "    })\n",
            "    return values[\"k\"]\n",
            "}\n",
            "test observed { assert updated(Concrete(x: 4, y: 5)) == 9 && entry() == 3 }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("observed"), None);
    let types = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("type-m.h"))
        .expect("the module's types header is written");
    for expected in [
        "virtual ::hgraph::Int& x_hgl_place_() = 0;",
        "::hgraph::Int& x_hgl_place_() override { return this->held_.x_hgl; }",
        "::hgraph::Int& x_hgl_place_() { return ::hglrt::owned(held_).x_hgl_place_(); }",
        "copy_() const override { return ::std::make_shared<as_>(this->held_); }",
        "held_{::std::make_shared<as_<S_>>(::std::move(value_))}",
    ] {
        assert!(types.text.contains(expected), "{expected}:\n{}", types.text);
    }
    let module = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("mod-m.cpp"))
        .expect("the module's source is written");
    for expected in [
        "value_hgl.x_hgl_place_() = 6;",
        // A copy, written back, beside an argument that reads `value`.
        "::hgraph::Int argument_00_ = value_hgl.x_hgl_place_();",
        "value_hgl.x_hgl_place_() = ::std::move(argument_00_);",
        "::hgl::m_hgl::m_::bump_hgl(::hglrt::entry_at(values_hgl, ::hgraph::Str{\"k\"}));",
        "const ::hgraph::Str key_",
    ] {
        assert!(
            module.text.contains(expected),
            "{expected}:\n{}",
            module.text
        );
    }
}

/// TYPE-6: "A recursive optional field whose terminating default is
/// null" is written: the field's payload is held indirectly
/// (`hglrt::recursive`), which names the struct without needing it
/// complete, and the struct has no delta or temporal bundle of its own.
/// The program is the one of issue #960: it constructs one finite
/// ordinary value, whose tail is null.
#[test]
fn a_nullable_recursive_struct_is_written_indirectly() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "const fn has_end() -> bool => Link().tail == null\n",
            "test native_case { assert has_end() }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("native_case"), None);
    let types = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("type-m.h"))
        .expect("the module's types header is written");
    assert!(
        types.text.contains("::hglrt::recursive<"),
        "the nullable field's payload is held indirectly:\n{}",
        types.text
    );
    assert!(
        !types.text.contains("(TYPE-16)"),
        "a struct that holds itself has no delta of its own:\n{}",
        types.text
    );
    // The library still names it and knows its nullable form (values.h):
    // `text_of` writes a value of it, and `result_or_null` (ERR-15) takes
    // a result's success to `recursive<Link>`.
    assert!(
        types.text.contains("struct hglrt::type_named<") && types.text.contains("delta = false"),
        "the struct is named:\n{}",
        types.text
    );
    assert!(
        types
            .text
            .contains("using type = ::hglrt::recursive<::hgl::m_hgl::m_::Link_hgl>;\n};"),
        "its nullable form is named:\n{}",
        types.text
    );
}

/// TYPE-6: a generic struct whose field is `T?`, applied to a struct
/// that holds itself, would write the field as an optional of it, where
/// every other place writes it indirectly (`hglrt::recursive`); the
/// application is reported (ERR-15's `nullable_of` is no substitute for
/// the field's own type).
#[test]
fn a_generic_struct_applied_to_a_recursive_struct_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "struct Maybe<T> { value: T? }\n",
            "const fn same(m: Maybe<Link>) -> bool => m.value == Link().tail\n",
            "test generic { assert same(Maybe<Link>(value: null)) }\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:4:15 the hgraph target does not write the type `Maybe<Link>` yet",
            "m.hgl:5:28 the hgraph target does not write the type `Maybe<Link>` yet",
            "m.hgl:5:23 the hgraph target does not write the type `Maybe<Link>` yet",
        ]
    );
    assert_eq!(
        emitted.blocked("generic").as_deref(),
        Some("m.hgl:5:28 the hgraph target does not write the type `Maybe<Link>` yet")
    );
}

/// TYPE-25.8, GEN-10 (#4614): the report of a type that the target does not
/// write names the key parts that a forwarded pack brings to a key.
#[test]
fn a_report_names_the_key_parts_of_a_forwarded_pack() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Bond { id: str }\n",
            "struct Inner<A, ...Xs> { first: A\n rest: set<tuple<...Xs>> }\n",
            "struct Outer<...Ts> { inner: Inner<...Ts> }\n",
            "const fn held(x: Outer<i64, Bond with key {.id}>) -> i64 => 1\n",
        ),
    )]);
    assert!(
        (emitted.reported.iter())
            .any(|report| report.contains("`Outer<i64, Bond with key {.id}>`")),
        "{:?}",
        emitted.reported
    );
    assert!(
        !(emitted.reported.iter()).any(|report| report.contains("Bond>")),
        "{:?}",
        emitted.reported
    );
}

/// ERR-15: a result read as its nullable form (`result_or_null`) is the
/// payload's nullable: for a struct that holds itself, the struct's
/// `hglrt::nullable_of` names it as `recursive`, the field's own type.
#[test]
fn a_result_of_a_recursive_struct_read_as_its_nullable_is_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "const fn made() -> result<Link, error> => ok(Link())\n",
            "const fn as_nullable() -> Link? => made()\n",
            "const fn is_end() -> bool => as_nullable() == null\n",
            "test checked { assert is_end() == false }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("checked"), None);
    assert!(emitted.output.files.iter().any(|file| {
        file.text.contains("::hglrt::result_or_null(") && file.text.contains("recursive<")
    }));
}

/// TYPE-6: the delta of a struct that holds itself is no type of its
/// own, and is reported where it is used.
#[test]
fn the_delta_of_a_recursive_struct_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "const fn d(change: delta<Link>) -> bool => true\n",
            "test kept { assert d(delta<Link>()) && Link().tail == null }\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:3:12 the hgraph target does not write the type `delta<Link>` yet",
            "m.hgl:4:22 the hgraph target does not write the type `delta<Link>` yet",
            "m.hgl:4:20 the hgraph target does not write the type `delta<Link>` yet",
        ]
    );
    assert_eq!(
        emitted.blocked("kept").as_deref(),
        Some("m.hgl:4:22 the hgraph target does not write the type `delta<Link>` yet")
    );
}

/// EXPR-9: a dictionary literal whose keys may be one at run time is
/// written, and a key written twice holds the value written last. The
/// program is the issue's (#942): `{key: 1, "a": 2}` written with a
/// parameter `key` that may be `"a"`, so both calls of it read 2.
#[test]
fn a_dictionary_literal_with_keys_that_may_be_one_is_written() {
    let emitted = emit(&[(
        "audit.dict_dynamic_collision.hgl",
        include_str!("../fixtures/audit.dict_dynamic_collision.hgl"),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("overwrite"), None);
    let module = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-audit-dict_dynamic_collision.cpp")
        .unwrap();
    assert!(
        module.text.contains(
            "::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{key_hgl, 1}, {::hgraph::Str{\"a\"}, 2}})"
        ),
        "{}",
        module.text
    );
}

/// A module's struct that holds another module's, a struct with a generic
/// parameter of another module's enum, and an instance of a generic
/// function of the other module over a struct: each header includes
/// the types header of the module whose types it names, and no types
/// header includes a module's header (GEN-2, UNIT-6).
#[test]
fn a_struct_of_another_module_is_named_through_its_types_header() {
    let emitted = emit(&[
        (
            "demo.b.hgl",
            concat!(
                "module demo.b\n",
                "export struct Inner { value: i64 }\n",
                "export enum Mood { calm, keen }\n",
                "export const fn same<T>(value: T) -> T => value\n",
            ),
        ),
        (
            "demo.c.hgl",
            concat!(
                "module demo.c\n",
                "use demo.b::{Mood}\n",
                "struct Moody<const mood: Mood> { count: i64 = 0 }\n",
                "const fn counted(moody: Moody<Mood.keen>) -> i64 => moody.count\n",
            ),
        ),
        (
            "demo.a.hgl",
            concat!(
                "module demo.a\n",
                "use demo.b::{Inner, same}\n",
                "struct Outer { inner: Inner }\n",
                "const fn kept(outer: Outer) -> Outer => same(outer)\n",
            ),
        ),
    ]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let file = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no {path}"))
            .text
    };
    assert!(file("modules/type-demo-a.h").contains("#include \"type-demo-b.h\""));
    assert!(file("modules/mod-demo-b.h").contains("#include \"type-demo-a.h\""));
    assert!(file("modules/mod-demo-a.h").contains("#include \"type-demo-a.h\""));
    assert!(!file("modules/type-demo-b.h").contains("type-demo-a.h"));
    // A generic parameter of another module's enum.
    assert!(file("modules/type-demo-c.h").contains("#include \"type-demo-b.h\""));
}

/// TYPE-18, GEN-13: Type-valued generic struct arguments emit as structural
/// `hglrt::type_tag` template arguments carrying canonical type identity,
/// keeping identical types unified and distinct cross-module types separate.
#[test]
fn type_valued_generic_struct_arguments_emit_with_canonical_identity() {
    let emitted = emit(&[
        (
            "a.hgl",
            r#"
module a
export struct Quote { value: i64 }
"#,
        ),
        (
            "b.hgl",
            r#"
module b
export struct Quote { value: i64 }
"#,
        ),
        (
            "m.hgl",
            r#"
module m
use a as left
use b as right

struct Tagged<const Kind: Type> { value: i64 }
struct Wrapped<const Kind: Type> { inner: Tagged<Kind> }
const fn one() -> i64 => 1

test tag {
    let x = 1
    let a = Tagged<type(1)>(value: 7)
    let b: Tagged<type(x)> = a
    let c: Tagged<type(one())>? = null
    let d = Wrapped<type(x)>(inner: b)
    let q1 = Tagged<type(left::Quote(value: 1))>(value: 1)
    let q2 = Tagged<type(right::Quote(value: 1))>(value: 2)
}
"#,
        ),
    ]);
    assert_eq!(emitted.blocked("tag"), None);
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .expect("module types header")
        .text;
    assert!(
        types.contains("template <auto Kind_p_>\nstruct Tagged"),
        "{types}"
    );
    assert!(
        types.contains("template <auto Kind_p_>\nstruct Wrapped"),
        "{types}"
    );
    let body = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("module implementation")
        .text;
    assert!(body.contains("::hglrt::type_tag{\"i64\"}"), "{body}");
    // Cross-module same-named structs emit distinct declaration identities
    // alongside their canonical spelling for display (TYPE-18, FMT-5).
    assert!(body.contains("::hglrt::type_tag{\"declaration("), "{body}");
    assert!(body.contains(", \"Quote\"}"), "{body}");
}

/// TYPE-18, FMT-5, GEN-13 (#1638, #1676): a `str` or `duration` generic
/// struct argument crosses a real value parameter and return as a structural
/// `hglrt::type_tag`: its key (`ConstantValue::key`) tells values apart, and
/// its text is the one FMT-5 writes. Equal durations written differently
/// give one tag; `str` arguments with quotes and commas stay distinct.
#[test]
fn str_and_duration_struct_arguments_emit_a_key_and_a_display_text() {
    let emitted = emit(&[(
        "m.hgl",
        r#"
module m

struct Timed<const span: duration> { value: i64 }
struct Two<const first: str, const second: str> { value: i64 }

const fn same(a: Timed<5m>) -> Timed<300s> => a
const fn negative(a: Timed<-250ms>) -> Timed<-250ms> => a
const fn sub_second(a: Timed<1500ms>) -> Timed<1s500ms> => a
const fn zero(a: Timed<0s>) -> Timed<0us> => a
const fn micro(a: Timed<1us>) -> Timed<1us> => a
const fn plain(a: Two<"x, y", "z">) -> Two<"x, y", "z"> => a
const fn shifted(a: Two<"x", "y, z">) -> Two<"x", "y, z"> => a
const fn quoted(a: Two<"a\"b", "c">) -> Two<"a\"b", "c"> => a
"#,
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/"))
        .map(|file| file.text.as_str())
        .collect();
    let tag = |key: &str, spelling: &str| format!("::hglrt::type_tag{{{key:?}, {spelling:?}}}");
    // Equal durations, written two ways, are one key and one text.
    assert!(text.contains(&tag("300000000us", "5m")), "{text}");
    assert!(!text.contains("300s"), "{text}");
    assert!(text.contains(&tag("-250000us", "-250ms")), "{text}");
    assert!(text.contains(&tag("1500000us", "1s500ms")), "{text}");
    assert!(text.contains(&tag("0us", "0s")), "{text}");
    assert!(text.contains(&tag("1us", "1us")), "{text}");
    // A `str`'s key and text are its literal; a comma does not join or
    // split two arguments, and a quote is escaped.
    assert!(text.contains(&tag("\"x, y\"", "\"x, y\"")), "{text}");
    assert!(text.contains(&tag("\"y, z\"", "\"y, z\"")), "{text}");
    assert!(text.contains(&tag("\"a\\\"b\"", "\"a\\\"b\"")), "{text}");
    // The key differs from the text where a value has two spellings only.
    assert!(!text.contains(&tag("5m", "5m")), "{text}");
}

/// TYPE-18, Proposed: source connection checking awaits its diagnostic,
/// but the target never writes a temporal Type or a value that holds one.
#[test]
fn type_connections_decline_on_the_target() {
    let emitted = emit(&[(
        "m.hgl",
        r#"
module m
export fn descriptor(value: Type) -> Type => value
export fn descriptors(value: list<Type>) -> list<Type> => value
"#,
    )]);
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `Type`"))
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("list<Type>"))
    );
}

/// TYPE-16: `delta<atomic<W?>>` emits `hglrt::nullable_delta<W, W>`, and
/// a struct's field or a tuple's position holds `std::optional` of that
/// optional delta so a published null stays distinct from no change.
/// A list's and a dictionary's delta of such members holds it (#1137).
#[test]
fn atomic_nullable_composite_deltas_emit_optional_wrapper() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote { bid: i64 }\n",
            "struct Page {\n",
            "    lines: atomic<list<i64>?>\n",
            "    quote: atomic<Quote?>\n",
            "    title: str\n",
            "}\n",
            "const fn empty_own() -> delta<atomic<list<i64>?>> => delta<atomic<list<i64>?>>()\n",
            "const fn full_own() -> delta<atomic<list<i64>?>> => delta<atomic<list<i64>?>>(value: [1, 2])\n",
            "const fn read_own(change: delta<atomic<list<i64>?>>) -> list<i64>? => change.value\n",
            "const fn page_null() -> delta<Page> => delta<Page>(lines: delta<atomic<list<i64>?>>())\n",
            "const fn page_bare() -> delta<Page> => delta<Page>(lines: [1, 2], quote: Quote(bid: 7))\n",
            "const fn tup_delta() -> delta<tuple<atomic<list<i64>?>, str>> => (delta<atomic<list<i64>?>>(), null)\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .unwrap()
        .text;
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let list_opt =
        "::hglrt::nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list<::hgraph::Int>>";
    assert!(
        types.contains(&format!("::std::optional<{list_opt}> lines_hgl;")),
        "expected optional atomic delta field in d_::Page:\n{types}"
    );
    assert!(
        types.contains("::std::optional<::hglrt::nullable_delta<::hgl::m_hgl::m_::Quote_hgl, ::hgl::m_hgl::m_::Quote_hgl>> quote_hgl;"),
        "expected optional atomic struct delta field in d_::Page:\n{types}"
    );
    assert!(
        unit.contains(&format!(
            "::std::tuple<::std::optional<{list_opt}>, ::std::optional<::hgraph::Str>>"
        )),
        "expected tuple delta with optional atomic delta:\n{unit}"
    );

    // List and dictionary deltas with atomic members, directly or inside a
    // tuple, name the member's delta (#1137).
    let members = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn list_atomic(change: delta<list<atomic<list<i64>?>>>) -> bool => true\n",
            "const fn dict_atomic(change: delta<dict<str, atomic<list<i64>?>>>) -> bool => true\n",
            "const fn list_tuple_atomic(change: delta<list<tuple<atomic<list<i64>?>, i64>>>) -> bool => true\n",
        ),
    )]);
    assert_eq!(members.reported, Vec::<String>::new());
    let unit = &members
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let list = "::hglrt::list<::hgraph::Int>";
    let entry = format!("::std::tuple<::std::optional<{list}>, ::hgraph::Int>");
    let entry_delta = format!("::hglrt::tuple_delta<{entry}, {list_opt}, ::hgraph::Int>");
    for written in [
        format!("::hglrt::list_delta<::hglrt::list<::std::optional<{list}>>, {list_opt}>"),
        format!("::hglrt::dict_delta<::hgraph::Str, ::std::optional<{list}>, {list_opt}>"),
        format!("::hglrt::list_delta<::hglrt::list<{entry}>, {entry_delta}>"),
    ] {
        assert!(unit.contains(&written), "Missing {written}:\n{unit}");
    }
}

/// OPS-12, OPS-14: list equality calls core's order and outcome natives.
/// TYPE-4, TYPE-5, TYPE-6, TYPE-9: constructors and keyed literals for structs
/// with composite `atomic<...>` fields emit their ordinary payload values;
/// so do recursive structs through `atomic<Node?>` and `atomic<list<Tree>>`,
/// while a recursion that needs the struct complete stays reported (TYPE-6).
#[test]
fn composite_and_recursive_atomic_field_constructors_emit() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Lines {\n",
                "    lines: atomic<list<i64>>\n",
                "}\n",
                "struct Opt {\n",
                "    lines: atomic<list<i64>?>\n",
                "}\n",
                "const fn l1() -> Lines => Lines(lines: [1, 2])\n",
                "const fn o1() -> Opt => Opt(lines: [1, 2])\n",
                "const fn o2() -> Opt => Opt(lines: null)\n",
                "const fn o4(given: list<i64>?) -> Opt => Opt(lines: given)\n",
                "const fn ko1() -> Opt => {lines: [1, 2]}\n",
                "test reads {\n",
                "    assert l1().lines == [1, 2]\n",
                "    assert o1().lines == [1, 2]\n",
                "    assert o2().lines == null\n",
                "    assert o4(null).lines == null\n",
                "    assert o4([3, 4]).lines == [3, 4]\n",
                "    assert ko1().lines == [1, 2]\n",
                "}\n",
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
    assert!(
        unit.contains("::hgl::m_hgl::m_::Lines_hgl{::hglrt::list<::hgraph::Int>{1, 2}}"),
        "expected Lines constructor:\n{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::Opt_hgl{::std::nullopt}"),
        "expected Opt null constructor:\n{unit}"
    );

    let recursive = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Node {\n",
                "    value: i64\n",
                "    next: atomic<Node?> = null\n",
                "}\n",
                "struct Tree {\n",
                "    children: atomic<list<Tree>> = []\n",
                "}\n",
                "const fn n1() -> Node => Node(value: 1, next: null)\n",
                "const fn n2() -> Node => Node(value: 1, next: Node(value: 2))\n",
                "const fn t1() -> Tree => Tree(children: [Tree()])\n",
                "test recursive_reads {\n",
                "    assert n2().next != null\n",
                "    assert n1().next == null\n",
                "    assert t1().children == [Tree()]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(recursive.reported, Vec::<String>::new());
    let text: String = recursive
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    for written in [
        "::hglrt::recursive<::hgl::m_hgl::m_::Node_hgl> next",
        "::hglrt::list<::hgl::m_hgl::m_::Tree_hgl> children",
        "::hglrt::whole_value<::hglrt::recursive<::hgl::m_hgl::m_::Node_hgl>>",
        "::hglrt::whole_value<::hglrt::list<::hgl::m_hgl::m_::Tree_hgl>>",
    ] {
        assert!(text.contains(written), "{written}:\n{text}");
    }

    // C++ needs the element of these complete where the struct is defined.
    let refused = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Pairs { parts: atomic<list<tuple<i64, Pairs>>> = [] }\n",
            "struct Named { parts: atomic<dict<str, Named>> = {:} }\n",
        ),
    )]);
    assert_eq!(
        refused.reported,
        [
            "m.hgl:2:8 the hgraph target does not write a struct that holds itself yet",
            "m.hgl:3:8 the hgraph target does not write a struct that holds itself yet",
        ]
    );
}

/// TYPE-3, TYPE-6, TYPE-9: a generic list and its inherited specialization
/// use one whole field even when the element names the enclosing template.
#[test]
fn generic_atomic_lists_have_one_endpoint() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Depth<T> { levels: atomic<list<T>> }
abstract struct Levels<T> { levels: atomic<list<T>> }
struct Book : Levels<i64> {}
struct Tree<T> {
    value: T
    children: atomic<list<Tree<T>>> = []
}
fn echo(d: Depth<i64>) -> Depth<i64> => d
fn quoted(book: Book) -> Book => book
fn echo_tree(tree: Tree<i64>) -> Tree<i64> => tree
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&[
        "::hgraph::Field<\"levels\", ::hglrt::whole_value<::hglrt::list<T_p_>>>",
        "::hgraph::Field<\"levels\", ::hglrt::whole_value<::hglrt::list<::hgraph::Int>>>",
        "::hgraph::Field<\"levels\", ::hgraph::TS<::hglrt::list<::hgraph::Int>>>",
        "::hgraph::Field<\"children\", ::hglrt::whole_value<::hglrt::list<::hgl::m_hgl::m_::Tree_hgl<T_p_>>>>",
    ]);
}

/// TYPE-3, TYPE-6, TYPE-9, TYPE-14: the template and its application keep
/// the optional payload whole, including the indirect link back to Node.
#[test]
fn generic_nullable_atomics_have_one_endpoint() {
    let emitted = emit_with(
        &[(
            "demo.nullable_atomics.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/struct_connections/demo.nullable_atomics.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, [] as [&str; 0]);
    for name in ["connected_levels", "linked_nodes"] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
    emitted.writes(&[
        "::hgraph::Field<\"levels\", ::hglrt::whole_value<::std::optional<::hglrt::list<::hgraph::Int>>>>",
        "::hgraph::Field<\"levels\", ::hgraph::TS<::std::optional<::hglrt::list<::hgraph::Int>>>>",
        "::hgraph::Field<\"next\", ::hglrt::whole_value<::hglrt::recursive<::hgl::demo_hgl::nullable_atomics_hgl::m_::Node_hgl<T_p_>>>>",
        "::hgraph::Field<\"next\", ::hgraph::TS<::hglrt::recursive<::hgl::demo_hgl::nullable_atomics_hgl::m_::Node_hgl<::hgraph::Int>>>>",
    ]);
}
