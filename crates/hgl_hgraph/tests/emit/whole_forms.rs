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
