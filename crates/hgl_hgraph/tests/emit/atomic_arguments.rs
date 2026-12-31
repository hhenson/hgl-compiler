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
                "abstract struct Base {}\n",
                "struct Box<T> : Base { value: T }\n",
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
    // TYPE-3, TYPE-9: held parents must project exactly the origin's parents.
    let parent = format!(
        "::hgraph::NominalTSB<::hgraph::HeldNominalBundle<{of}Base_hgl, ::hgraph::BundleParents<>>>"
    );
    for expected in [
        format!("using schema_0_ = {parent};"),
        format!(
            "::hgraph::NominalTSB<::hgraph::HeldNominalBundle<::hglrt::applied_t<{held}, {delta}>, ::hgraph::BundleParents<{of}schema_0_>, {field}>, {field}>"
        ),
        format!("::hgraph::NativeTSB<{held}>"),
        format!("{delta}{{"),
    ] {
        assert!(written.contains(&expected), "no `{expected}` in\n{written}");
    }
}

/// TYPE-16a: the field and its delta property use the same settled type.
#[test]
fn a_generic_delta_field_holds_the_change_itself() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Slot<T> { value: delta<T> }\n",
                "const fn held(x: Slot<i64>) -> i64 => x.value\n",
                "const fn names(x: Slot<set<str>>) -> set<str> => x.value.added\n",
                "test a { assert held(Slot<i64>(value: 1)) == 1 }\n",
                "test b { assert names(Slot<set<str>>(value: delta<set<str>>(added: [\"a\"]))) == {\"a\",} }\n",
            ),
        )],
        &|_| true,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .unwrap()
        .text;
    for ty in [
        "::hglrt::delta_t<T_p_> value_hgl",
        "::std::optional<::hglrt::delta_t<T_p_>> value_hgl",
    ] {
        assert!(header.contains(ty), "{header}");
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

/// #2800: nested generic lists with atomic arguments share their
/// `template_keeps` results across delta probes and nested walks instead of
/// doubling the work per level. Depth 40 (and a 2-way diamond of depth 40)
/// would take > 2^40 checks before the fix and would not finish.
#[test]
fn nested_generic_lists_with_atomic_arguments_emit_without_exponential_work() {
    let mut source = String::from(
        "module demo.nested\n\
         struct Q { x: i64 }\n\
         struct S0<T> { value: T }\n",
    );
    let depth = 40;
    for level in 1..=depth {
        let prev = level - 1;
        source.push_str(&format!(
            "struct S{level}<T> {{\n\
             \x20   value: T\n\
             \x20   items: list<S{prev}<atomic<Q>>>\n\
             \x20   more: list<S{prev}<atomic<Q>>>\n\
             }}\n"
        ));
    }
    source.push_str(&format!(
        "struct Root {{\n\
         \x20   top: S{depth}<atomic<Q>>\n\
         }}\n"
    ));
    let emitted = emit_with(&[("demo.nested.hgl", source.as_str())], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let written: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/"))
        .map(|file| file.text.as_str())
        .collect();
    let of = "::hgl::demo_hgl::nested_hgl::m_::";
    let expected = format!("{of}S{depth}_hgl<{of}Q_hgl>");
    assert!(written.contains(&expected), "no `{expected}` in\n{written}");
}

/// #2800: a mutual cycle through generic struct fields that fails on another
/// branch terminates and does not cache the tentative cycle member as kept.
#[test]
fn cyclic_generic_structs_do_not_cache_tentative_cycle_members() {
    let mutual_cycle = concat!(
        "module demo.mutual\n",
        "struct A<T> {\n",
        "    b: B<T>?\n",
        "    c: C<T>?\n",
        "}\n",
        "struct B<T> {\n",
        "    a: A<T>?\n",
        "}\n",
        "struct C<T> {\n",
        "    bad: T?\n",
        "}\n",
        "const fn first(x: A<i64?>) -> i64 => 1\n",
        "const fn second(x: B<i64?>) -> i64 => 1\n",
    );
    let emitted = emit_with(&[("demo.mutual.hgl", mutual_cycle)], &|_| true);
    assert_eq!(
        emitted.reported,
        [
            "demo.mutual.hgl:12:16 the hgraph target does not write the type `A<i64?>` yet",
            "demo.mutual.hgl:13:17 the hgraph target does not write the type `B<i64?>` yet",
        ]
    );
}

/// #2800: a valid TYPE-6 cycle with two nullable fields per level reuses
/// tentative cycle successes instead of repeating the walk 2^36 times.
#[test]
fn valid_deep_type_6_cycle_emits_without_exponential_work() {
    let depth = 36;
    let mut source = format!(
        "module demo.cycle_diamond\n\
         struct S0<T> {{\n\
         \x20   value: T\n\
         \x20   back: S{depth}<T>?\n\
         }}\n"
    );
    for level in 1..=depth {
        let prev = level - 1;
        source.push_str(&format!(
            "struct S{level}<T> {{\n\
             \x20   a: S{prev}<T>?\n\
             \x20   b: S{prev}<T>?\n\
             }}\n"
        ));
    }
    source.push_str(&format!("const fn top(x: S{depth}<i64>) -> i64 => 1\n"));
    let emitted = emit_with(&[("demo.cycle_diamond.hgl", source.as_str())], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
}

/// TYPE-3, TYPE-4, TYPE-9: a shared held ancestor needs one definition,
/// even when 65,536 paths lead to it.
#[test]
fn shared_held_parents_have_bounded_output() {
    let mut source = String::from("module m\nabstract struct Root {}\n");
    let mut parents = String::from("Root");
    for i in 0..=15 {
        for name in ["A", "B"] {
            source.push_str(&format!("abstract struct {name}{i} : {parents} {{}}\n"));
        }
        parents = format!("A{i}, B{i}");
    }
    source.push_str(
        "struct Order { q: i64 }
struct Box<T> : A15, B15 { value: T }
fn whole(o: atomic<Order>) -> Box<atomic<Order>> {
    when { return Box<Order>(value: o) }
}
",
    );
    let emitted = emit_with(&[("m.hgl", &source)], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let written: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    let roots = written
        .matches("HeldNominalBundle<::hgl::m_hgl::m_::Root_hgl,")
        .count();
    assert_eq!(roots, 1);
}
