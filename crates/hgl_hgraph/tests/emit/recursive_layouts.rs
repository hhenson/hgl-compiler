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
    // An `atomic<Link>?` stores a `Link?`, and so a `Link` indirectly.
    let header = types("module m\nstruct Link { tail: atomic<Link>? = null }\n");
    assert!(header.contains("::hglrt::recursive<::hgl::m_hgl::m_::Link_hgl> tail_hgl"));
}

/// TYPE-6, TYPE-9: hgraph cannot hold a dictionary or a list that leads back to
/// the struct that has it, so the bundle holds that field opaque. A collection
/// of the same parent that leads back to nothing keeps its schema.
#[test]
fn a_collection_of_a_structs_own_kind_is_opaque_in_its_bundle() {
    let header = types(concat!(
        "module m\n",
        "abstract struct Shape { area: f64 }\n",
        "struct Round: Shape { radius: f64 }\n",
        "struct Group: Shape { parts: dict<str, atomic<Shape>> = {:} }\n",
        "struct Stack: Shape { layers: list<atomic<Shape>> = [] }\n",
        "struct Sample { shape: Shape }\n",
        "abstract struct Report { title: str }\n",
        "struct Page: Report {\n",
        "    shapes: dict<str, atomic<Shape>>\n",
        "    rows: list<atomic<Shape>>\n",
        "}\n",
        "fn area(sample: atomic<Sample>) -> f64 { when { return sample.shape.area } }\n",
        "fn whole(group: atomic<Group>) -> f64 { when { return group.area } }\n",
    ));
    let shape = "::hgl::m_hgl::m_::Shape_hgl";
    for field in [
        format!("Field<\"parts\", ::hglrt::configured<::hglrt::dict<::hgraph::Str, {shape}>>>"),
        format!("Field<\"layers\", ::hglrt::configured<::hglrt::list<{shape}>>>"),
        format!("Field<\"rows\", ::hglrt::list_value<{shape}>>"),
        format!("Field<\"shape\", {shape}>"),
        format!("Field<\"shapes\", ::hgraph::Map<::hgraph::Str, {shape}>>"),
    ] {
        assert!(header.contains(&field), "no {field} in\n{header}");
    }
}

/// TYPE-6, TYPE-3: the cycle can pass through another parent. Each dictionary
/// on it is opaque, and an inherited one is so in the parent's schema too.
#[test]
fn a_dictionary_on_a_longer_cycle_is_opaque_for_parent_and_leaf() {
    let header = types(concat!(
        "module m\n",
        "abstract struct Shape { area: f64 }\n",
        "abstract struct Holder { shapes: dict<str, atomic<Shape>> = {:} }\n",
        "struct Tray: Holder { }\n",
        "struct Case: Shape { trays: dict<str, atomic<Holder>> = {:} }\n",
    ));
    // GEN-39d–f: the abstract Holder's silent storage repeats its schema.
    for (field, held, count) in [("shapes", "Shape", 3), ("trays", "Holder", 1)] {
        let written = format!(
            "Field<\"{field}\", ::hglrt::configured<::hglrt::dict<::hgraph::Str, \
             ::hgl::m_hgl::m_::{held}_hgl>>>"
        );
        assert_eq!(
            header.matches(&written).count(),
            count,
            "{written} in\n{header}"
        );
    }
}

/// TYPE-9: a plain connection has a child for each field, which an opaque
/// field has not, so it is reported and not left to fail as the graph is built.
#[test]
fn a_plain_connection_of_a_struct_with_its_own_kind_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Shape { area: f64 }\n",
            "struct Group: Shape { parts: dict<str, atomic<Shape>> = {:} }\n",
            "fn area(group: Group) -> f64 { when valid(group.area) { return group.area } }\n",
        ),
    )]);
    assert!(
        !emitted.reported.is_empty()
            && emitted
                .reported
                .iter()
                .all(|line| line.starts_with("m.hgl:4:")),
        "{:?}",
        emitted.reported
    );
}

/// Each bottom node has 2^40 paths to it. A back edge must not make the
/// second path repeat the first path's work.
#[test]
fn shared_nullable_layouts_are_visited_once_even_with_a_back_edge() {
    for cyclic in [false, true] {
        let mut source = String::from("module m\n");
        source.push_str(if cyclic {
            "struct D0 { back: atomic<dict<str, D40>> = {:} }\n"
        } else {
            "struct D0 { n: i64 }\n"
        });
        for level in 1..=40 {
            let field = format!("dict<str, D{}>", level - 1);
            let field = if cyclic {
                format!("atomic<{field}> = {{:}}")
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

/// TYPE-6, TYPE-16: the delta of Box<T> uses delta_t<T> even when the
/// application passes a plain value type as its template argument.
#[test]
fn applied_members_propagate_recursive_delta_dependencies() {
    let header = types(concat!(
        "module m\n",
        "struct Box<T> { value: T }\n",
        "struct A { x: Box<B>? = null }\n",
        "struct B { y: A? = null }\n",
        "struct Link { b: Box<Link?>? = null }\n",
        "struct Node { tail: Node? = null }\n",
        "struct Holder { b: Box<Node> }\n",
        "struct Plain { b: Box<Box<i64>> }\n",
        "abstract struct Base<T> { value: T }\n",
        "struct Other: Base<i64> { other: Base<Other>? = null }\n",
    ));
    for name in ["A", "B", "Link", "Node", "Holder", "Other"] {
        assert!(header.contains(&format!("struct {name}_hgl\n{{")));
        assert!(!header.contains(&format!("// delta<{name}> (TYPE-16)")));
    }
    for name in ["Box", "Plain", "Base"] {
        assert!(header.contains(&format!("// delta<{name}> (TYPE-16)")));
    }
}

/// TYPE-16: the template itself is available, but this specialization
/// would use the primary delta_of<Link> and publish a whole Link.
#[test]
fn a_delta_request_checks_the_arguments_of_the_root_application() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "struct Box<T> { value: T }\n",
            "const fn d(change: delta<Box<Link>>) -> bool => true\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        ["m.hgl:4:12 the hgraph target does not write the type `delta<Box<Link>>` yet"]
    );
}

/// TYPE-6, TYPE-16: the ordinary field itself requests the missing delta.
#[test]
fn a_delta_field_closing_a_cycle_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct A { d: delta<B>? = null }\n",
            "struct B { a: A? = null }\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        ["m.hgl:2:12 the hgraph target does not write the type `delta<B>?` yet"]
    );
}

/// TYPE-16: the two fields at each level require the same applied delta.
/// Rewalking each path would take more than 2^40 visits.
#[test]
fn shared_applied_delta_dependencies_are_visited_once() {
    let mut source = String::from("module m\nstruct D0<T> { value: T }\n");
    for level in 1..=40 {
        let prev = level - 1;
        source.push_str(&format!(
            "struct D{level}<T> {{\n    left: D{prev}<T>\n    right: D{prev}<T>\n}}\n"
        ));
    }
    source.push_str("struct Root { d: D40<i64> }\n");
    assert!(types(&source).contains("// delta<Root> (TYPE-16)"));
}

/// TYPE-5, TYPE-6, TYPE-9: the atomic link ends the schema and carries a
/// whole chain. Its outer mark still allows omission.
#[test]
fn an_optional_atomic_link_stops_at_its_own_struct() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
struct Chain {
    value: i64
    next: atomic<Chain>? = null
}
fn echo(c: Chain) -> Chain => c
fn linked(c: Chain) -> bool { when modified(c) { return valid(c.next) } }
",
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted.writes(&[
        "::hgraph::Field<\"next\", ::hglrt::omitted_value<::hglrt::configured<::hgl::m_hgl::m_::Chain_hgl>>>",
        "::hgraph::Field<\"next\", ::hgraph::TS<::hglrt::configured<::hgl::m_hgl::m_::Chain_hgl>>>",
    ]);
}
