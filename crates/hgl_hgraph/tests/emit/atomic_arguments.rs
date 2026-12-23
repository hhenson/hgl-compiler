//! The hgraph target's form of a generic struct applied to an atomic struct
//! (TYPE-3, TYPE-9, TYPE-16, #2593). The SDK case lives in `hgl_cli`'s
//! `atomic_arguments`.

use super::emit_with;

/// TYPE-3, TYPE-16: a value of `Box<atomic<Order>>` is a `Box<Order>` in
/// C++; its temporal form is hgraph's held form of that struct, with the
/// field one endpoint, and its delta that of the application, which the
/// field's whole struct is in. `Box<Order>` keeps its own of each.
#[test]
fn an_atomic_argument_is_kept_in_the_schema_and_the_delta() {
    let emitted = emit_with(
        &[(
            "demo.held.hgl",
            concat!(
                "module demo.held\n",
                "struct Order { q: i64 }\n",
                "struct Box<T> { value: T }\n",
                "fn whole(o: atomic<Order>) -> Box<atomic<Order>> {\n",
                "    when { return Box<Order>(value: o) } }\n",
                "fn change(o: atomic<Order>) -> Box<atomic<Order>> {\n",
                "    when { return delta<Box<atomic<Order>>>(value: o) } }\n",
                "fn plain(q: i64) -> Box<Order> {\n",
                "    when { return Box<Order>(value: Order(q: q)) } }\n",
            ),
        )],
        &|_| true,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let written: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/"))
        .map(|file| file.text.as_str())
        .collect();
    let of = "::hgl::demo_hgl::held_hgl::m_::";
    let (order, held) = (
        format!("{of}Order_hgl"),
        format!("{of}Box_hgl<{of}Order_hgl>"),
    );
    let argument = format!("::hglrt::applied_t<{order}, {order}>");
    let delta = format!("{of}d_::Box_hgl<{argument}>");
    let field = format!("::hgraph::Field<\"value\", ::hgraph::TS<{order}>>");
    for expected in [
        format!(
            "::hgraph::NominalTSB<::hgraph::HeldNominalBundle<::hglrt::applied_t<{held}, {delta}>, ::hgraph::BundleParents<>, {field}>, {field}>"
        ),
        format!("::hgraph::NativeTSB<{held}>"),
        format!("{delta}{{"),
    ] {
        assert!(written.contains(&expected), "no `{expected}` in\n{written}");
    }
}

/// TYPE-14, TYPE-16: an application whose value or delta the template does
/// not say is reported: a field `T?`, and one with the parameter inside a
/// `delta`.
#[test]
fn an_application_the_template_does_not_say_is_reported() {
    let emitted = emit_with(
        &[(
            "demo.held.hgl",
            concat!(
                "module demo.held\n",
                "struct Order { q: i64 }\n",
                "struct Maybe<T> { value: T? }\n",
                "struct Change<T> { change: delta<T> }\n",
                "fn maybe(q: i64) -> Maybe<atomic<Order>> { when { } }\n",
                "fn change(q: i64) -> Change<atomic<Order>> { when { } }\n",
            ),
        )],
        &|_| true,
    );
    assert_eq!(
        emitted.reported,
        [
            "demo.held.hgl:4:20 the hgraph target does not write the type `delta<delta<T>>` yet",
            "demo.held.hgl:5:4 the hgraph target does not write a temporal value of `Maybe<atomic<Order>>` yet",
            "demo.held.hgl:6:4 the hgraph target does not write a temporal value of `Change<atomic<Order>>` yet",
        ]
    );
}

/// TYPE-9: hgraph takes no held form of a struct whose tuple field holds an
/// application, so the struct is reported, alone, applied, and where another
/// struct holds it. The tuple is written where no struct holds it.
#[test]
fn a_struct_whose_tuple_holds_an_application_is_reported() {
    let emitted = emit_with(
        &[(
            "demo.held.hgl",
            concat!(
                "module demo.held\n",
                "struct Order { q: i64 }\n",
                "struct Box<T> { value: T }\n",
                "struct Entry { part: tuple<i64, Box<atomic<Order>>> }\n",
                "struct Row<T> { part: tuple<i64, Box<T>> }\n",
                "struct Page { entry: Entry }\n",
                "fn entry(q: i64) -> Entry { when { } }\n",
                "fn row(q: i64) -> Row<atomic<Order>> { when { } }\n",
                "fn page(q: i64) -> Page { when { } }\n",
                "fn plain(q: i64) -> Row<Order> { when { } }\n",
                "fn alone(q: i64) -> tuple<i64, Box<atomic<Order>>> { when { } }\n",
            ),
        )],
        &|_| true,
    );
    assert_eq!(
        emitted.reported,
        [
            "demo.held.hgl:7:4 the hgraph target does not write a temporal value of `Entry` yet",
            "demo.held.hgl:8:4 the hgraph target does not write a temporal value of `Row<atomic<Order>>` yet",
            "demo.held.hgl:9:4 the hgraph target does not write a temporal value of `Page` yet",
        ]
    );
}

/// TYPE-6, TYPE-16: a generic struct is written that holds a list or a
/// dictionary of a generic struct that holds itself, which has no delta of
/// its own. An application of it to an atomic is reported.
#[test]
fn a_collection_of_a_struct_that_holds_itself_is_written() {
    let source = concat!(
        "module demo.held\n",
        "struct Order { q: i64 }\n",
        "struct Tree<T> { value: T\n next: Tree<T>? }\n",
        "struct Forest<T> { trees: list<Tree<T>> }\n",
        "struct Woods<T> { trees: dict<str, Tree<T>> }\n",
        "struct Pairs<T> { trees: list<tuple<Tree<T>, T>> }\n",
        "const fn forest(a: Forest<i64>, b: Woods<Order>, c: Pairs<Order>) -> i64 => 1\n",
    );
    let emitted = emit_with(&[("demo.held.hgl", source)], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);

    let atomic = format!("{source}fn held(q: i64) -> Pairs<atomic<Order>> {{ when {{ }} }}\n");
    let emitted = emit_with(&[("demo.held.hgl", atomic.as_str())], &|_| true);
    assert_eq!(
        emitted.reported,
        [
            "demo.held.hgl:9:4 the hgraph target does not write a temporal value of `Pairs<atomic<Order>>` yet"
        ]
    );
}
