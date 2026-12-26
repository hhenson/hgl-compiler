//! TYPE-6 and TYPE-16: dependencies of ordinary and delta layouts.

use super::emit;

fn types(source: &str) -> String {
    let emitted = emit(&[("m.hgl", source)]);
    assert_eq!(emitted.reported, [""; 0]);
    emitted
        .output
        .files
        .into_iter()
        .find(|file| file.path == "modules/type-m.h")
        .expect("module types")
        .text
}

#[test]
fn whole_values_and_collection_defaults_keep_their_deltas() {
    let header = types(concat!(
        "module m\n",
        "struct Link { tail: Link? = null }\n",
        "struct Reply { outcome: result<Link, error> }\n",
        "struct Members { links: set<Link> }\n",
        "struct Index { links: dict<Link, i64> }\n",
        "struct Sequence { links: list<Link> }\n",
        "struct Lookup { links: dict<str, Link> }\n",
        "const fn empty() -> delta<Reply> => delta<Reply>()\n",
        "test t { assert empty().outcome == null }\n",
    ));
    for name in ["Reply", "Members", "Index", "Sequence", "Lookup"] {
        assert!(header.contains(&format!("// delta<{name}> (TYPE-16)")));
    }
    assert!(header.contains("::std::optional<::hglrt::result<::hgl::m_hgl::m_::Link_hgl>>"));
}

#[test]
fn a_missing_delta_propagates_through_required_properties_only() {
    let header = types(concat!(
        "module m\n",
        "abstract struct Chain { next: Chain? = null }\n",
        "struct Leaf: Chain {}\n",
        "struct Holder { leaf: Leaf }\n",
        "struct Outer { pair: tuple<i64, Holder> }\n",
        "const fn leaf() -> Leaf => Leaf()\n",
        "test t { assert leaf().next == null }\n",
    ));
    for name in ["Leaf", "Holder", "Outer"] {
        assert!(header.contains(&format!("struct {name}_hgl\n{{")));
        assert!(!header.contains(&format!("d_::{name}_hgl")));
    }
    assert!(!header.contains("(TYPE-16)"));
}

#[test]
fn a_missing_delta_is_reported_at_its_use() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "struct Leaf { link: Link }\n",
            "const fn d(change: delta<Leaf>) -> bool => true\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        ["m.hgl:4:12 the hgraph target does not write the type `delta<Leaf>` yet"]
    );
}

#[test]
fn generic_collection_properties_can_use_the_default_member_delta() {
    let header = types(concat!(
        "module m\n",
        "struct Tree<T> { value: T\n next: Tree<T>? }\n",
        "struct Forest<T> { trees: list<Tree<T>> }\n",
        "struct Woods<T> { trees: dict<str, Tree<T>> }\n",
        "const fn empty() -> delta<Forest<i64>> => delta<Forest<i64>>()\n",
        "const fn woods() -> delta<Woods<i64>> => delta<Woods<i64>>()\n",
        "test t {\n",
        "    assert empty().trees == null\n",
        "    assert woods().trees == null\n",
        "}\n",
    ));
    assert!(header.contains("// delta<Forest> (TYPE-16)"));
    assert!(header.contains("// delta<Woods> (TYPE-16)"));
    assert!(!header.contains("// delta<Tree> (TYPE-16)"));
}

#[test]
fn abstract_storage_does_not_add_descendant_layout_dependencies() {
    let header = types(concat!(
        "module m\n",
        "abstract struct Base<T> { value: T }\n",
        "abstract struct Mid<T>: Base<T> {}\n",
        "struct Other: Mid<i64> { other: Base<str> }\n",
        "struct Holder { x: Other }\n",
        "abstract struct Parent { id: i64 }\n",
        "struct Child: Parent { next: Parent? = null }\n",
        "struct Record { b: Parent }\n",
    ));
    for name in ["Other", "Holder", "Parent", "Record"] {
        assert!(header.contains(&format!("// delta<{name}> (TYPE-16)")));
    }
}

#[test]
fn nullable_abstract_fields_and_results_keep_their_ordinary_representation() {
    let header = types(concat!(
        "module m\n",
        "abstract struct Base {}\n",
        "struct Wrap: Base { inner: Base? = null }\n",
        "struct AtomicWrap: Base { inner: atomic<Base>? = null }\n",
        "struct Slot<T> { x: T? }\n",
        "const fn box_it(w: Wrap?) -> any? => w\n",
        "const fn slot() -> Slot<Wrap> => Slot<Wrap>(x: null)\n",
        "const fn read_it() -> Base? => AtomicWrap().inner\n",
        "test t { assert slot().x == null && read_it() == null }\n",
    ));
    assert!(header.contains("::std::optional<::hgl::m_hgl::m_::Base_hgl> inner_hgl"));
    assert!(!header.contains("::hglrt::recursive<"));
}

#[test]
fn nullable_layout_checks_storage_instead_of_argument_names() {
    let header = types(concat!(
        "module m\n",
        "struct Tag<T> requires T != i64 { n: i64 }\n",
        "struct Link { tag: Tag<Link>? = null }\n",
    ));
    assert!(header.contains("::std::optional<::hgl::m_hgl::m_::Tag_hgl<"));
    let emitted = emit(&[(
        "m.hgl",
        "module m\nstruct Link { tail: atomic<Link>? = null }\n",
    )]);
    assert_eq!(
        emitted.reported,
        ["m.hgl:2:8 the hgraph target does not write a struct that holds itself yet"]
    );
}

/// Each bottom node has 2^40 paths to it. A back edge must not make the
/// second path repeat the first path's work.
#[test]
fn shared_nullable_layouts_are_visited_once_even_with_a_back_edge() {
    for cyclic in [false, true] {
        let mut source = String::from("module m\n");
        source.push_str(if cyclic {
            "struct D0 { back: atomic<dict<str, D40>> = [] }\n"
        } else {
            "struct D0 { n: i64 }\n"
        });
        for level in 1..=40 {
            let field = format!("dict<str, D{}>", level - 1);
            let field = if cyclic {
                format!("atomic<{field}> = []")
            } else {
                field
            };
            source.push_str(&format!(
                "struct D{level} {{\n    left: {field}\n    right: {field}\n}}\n"
            ));
        }
        source.push_str(if cyclic {
            "struct Root { d: atomic<D40>? = null }\n"
        } else {
            "struct Root { d: D40? = null }\n"
        });
        assert!(types(&source).contains("struct Root_hgl\n{"));
    }
}
