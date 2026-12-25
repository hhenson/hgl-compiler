//! Temporal forms that are one endpoint, and where another form holds them.

use super::emit;

/// TYPE-9, TYPE-16, hgl-compiler#2562, #2600: `atomic<Quote?>` holds the whole
/// optional, and has another form than `Quote?`, whose delta is by fields; a
/// `result<i64, error>?` has a nullable scalar's.
#[test]
fn an_atomic_of_a_nullable_is_no_nullable_struct() {
    let unit = written(concat!(
        "module m\n",
        "struct Quote { bid: i64 }\n",
        "fn whole(quote: atomic<Quote?>) -> i64 { when { return 1 } }\n",
        "fn parts(quote: Quote?) -> i64 { when { return 1 } }\n",
        "fn outcome(answer: result<i64, error>?) -> i64 { when { return 1 } }\n",
    ));
    for form in [
        "::hgraph::TS<::std::optional<::hgl::m_hgl::m_::Quote_hgl>>",
        "::hgraph::TS<::hgraph::Optional<::hgl::m_hgl::m_::Quote_hgl>>",
        "::hgraph::TS<::hgraph::Optional<::hglrt::result<::hgraph::Int>>>",
    ] {
        assert!(unit.contains(form), "{form} in\n{unit}");
    }
}

/// MAP-9, EXPR-7, hgl-compiler#2248: hgraph gives a mapped child its key on one
/// endpoint, so a struct key is taken whole and given on by its parts.
#[test]
fn a_mapped_key_with_parts_is_taken_whole() {
    let unit = written(concat!(
        "module m\n",
        "struct Pair { a: i64 }\n",
        "fn sized(key: Pair, size: i64) -> i64 {\n",
        "    when all_valid(key) { return key.a + size }\n",
        "}\n",
        "fn mapped(book: dict<Pair, i64>) -> dict<Pair, i64> => map(sized, book)\n",
    ));
    assert!(
        unit.contains("::hglrt::whole_parts<::hgraph::NativeTSB<"),
        "{unit}"
    );
}

/// ERR-12, TYPE-14, hgl-compiler#2309: a nullable struct refined in a graph is
/// projected to a port of the struct, whose fields a child then reads.
#[test]
fn a_nullable_struct_refined_in_a_graph_is_projected() {
    let unit = written(concat!(
        "module m\n",
        "struct Quote { bid: i64 }\n",
        "fn bid(q: Quote?) -> i64 => if q != null { q.bid } else { 0 }\n",
    ));
    assert!(
        unit.contains("::hglrt::ProjectNullablePayload<::hgraph::TS<::hgraph::Optional<"),
        "{unit}"
    );
}

/// TYPE-3, TYPE-9, hgl-compiler#2778 (part 1): `atomic<Shape>`, alone, in a
/// dictionary, as `atomic<Shape?>`, and inside `atomic<Box>` (where `Box` has a
/// `Shape` field), emits cleanly, converts `atomic<Round>` connections via
/// `atomic_parent`, and keeps plain `Shape` (part 2) and plain `Box` reported.
#[test]
fn atomic_abstract_structs_emit_while_plain_abstract_stays_reported() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "abstract struct Leg {}\n",
        "struct Low : Leg {}\n",
        "struct Box { shape: Shape }\n",
        "fn names(shape: atomic<Shape>) -> str { when { return shape.name } }\n",
        "fn round_names(round: atomic<Round>) -> str => names(round)\n",
        "fn keyed(book: dict<str, atomic<Shape>>) -> bool { when { return true } }\n",
        "fn boxed(box: atomic<Box>) -> str { when { return box.shape.name } }\n",
        "fn opt(shape: atomic<Shape?>) -> bool { when { return shape == null } }\n",
    ));
    let shape = "::hgl::m_hgl::m_::Shape_hgl";
    let low = "::hgl::m_hgl::m_::Low_hgl";
    let boxed = "::hgl::m_hgl::m_::Box_hgl";
    for expected in [
        format!("struct hglrt::type_named<{shape}>"),
        format!("struct hglrt::type_named<{low}>"),
        format!("static constexpr auto members = ::std::tuple{{&{shape}::name_hgl}};"),
        format!("::hgraph::TS<{shape}>"),
        format!("::hglrt::atomic_parent<::hgraph::TS<{shape}>>(wiring_,"),
        format!("::hgraph::TSD<::hgraph::Str, ::hgraph::TS<{shape}>>"),
        format!("::hgraph::TS<{boxed}>"),
        format!("::hgraph::TS<::std::optional<{shape}>>"),
    ] {
        assert!(unit.contains(&expected), "no `{expected}` in\n{unit}");
    }
    // TYPE-9: a struct with no field is a bundle with no child (#2659).
    assert!(
        unit.contains(&format!("struct hgraph::native_bundle<{low}>")),
        "an empty concrete descendant has its nominal bundle:\n{unit}"
    );

    let plain = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Shape { name: str }\n",
            "struct Round : Shape { radius: f64 }\n",
            "struct Box { shape: Shape }\n",
            "fn plain_in(shape: Shape) -> str { when valid(shape.name) { return shape.name } }\n",
            "fn plain_box(box: Box) -> str { when valid(box.shape.name) { return box.shape.name } }\n",
            "fn opt_box(box: Box?) -> bool { when { return box == null } }\n",
        ),
    )]);
    assert_eq!(
        plain.reported,
        [
            "m.hgl:5:13 the hgraph target does not write a temporal value of `Shape` yet",
            "m.hgl:6:14 the hgraph target does not write a temporal value of `Box` yet",
            "m.hgl:7:12 the hgraph target does not write a temporal value of `Box?` yet",
        ]
    );
}

/// The C++ of `program`, all of whose forms are written.
fn written(program: &str) -> String {
    let emitted = emit(&[("m.hgl", program)]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect()
}
