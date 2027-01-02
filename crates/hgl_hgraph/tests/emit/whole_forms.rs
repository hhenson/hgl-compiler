//! Temporal forms that are one endpoint, and where another form holds them.

use super::{emit, module};

/// TIME-7, END-5: both writes target the same staged output.
#[test]
fn repeated_whole_writes_share_an_evaluation() {
    for ty in ["i64", "i64?", "atomic<Meter>", "Side", "result<i64, error>"] {
        let unit = module(&format!(
            "module m
struct Meter {{ total: i64 }}
enum Side {{ buy, sell }}
export fn twice(x: {ty}) -> {ty} {{
    inject out
    when {{
        out = x
        return x
    }}
}}
"
        ));
        assert_eq!(
            unit.matches("::hglrt::WholeEvaluation<").count(),
            1,
            "{unit}"
        );
        let (before, rest) = unit
            .split_once("whole_evaluation_.run([&](auto& out_) {")
            .unwrap_or_else(|| panic!("{unit}"));
        let (body, after) = rest
            .split_once("\n        }")
            .unwrap_or_else(|| panic!("{unit}"));
        assert_eq!(body.matches("::hglrt::publish(out_, ").count(), 2, "{unit}");
        assert!(
            !before.contains("publish(out_") && !after.contains("publish(out_"),
            "{unit}"
        );
    }
}

/// TIME-1, TIME-7: a whole read and a null test both use the staged view.
#[test]
fn nullable_output_reads_use_the_evaluation() {
    let unit = module(
        "module m
export fn held(x: i64?) -> i64? {
    inject out
    when {
        out = x
        let saved: i64? = out
        if out == null { invalidate(out) } else { return saved }
    }
}
",
    );
    assert!(unit.contains("whole_evaluation_.run("), "{unit}");
    assert_eq!(
        unit.matches("::hglrt::checked_whole(out_)").count(),
        2,
        "{unit}"
    );
    assert!(unit.contains("checked_whole(out_).has_value()"), "{unit}");
}

/// TIME-7: a return ends its path. Both branches still publish directly.
#[test]
fn alternative_scalar_writes_stay_direct() {
    let unit = module(
        "module m
export fn once(x: i64) -> i64 {
    inject out
    when {
        if x > 0 { return x }
        out = 0
    }
}
",
    );
    assert!(!unit.contains("WholeEvaluation"), "{unit}");
    assert_eq!(unit.matches("::hglrt::publish(out_, ").count(), 2, "{unit}");
}

/// TIME-7, END-4, END-11: the forwarded delta must reach the same mark
/// as a whole publication, including when only a field was invalidated.
#[test]
fn forwarding_a_child_carries_the_evaluations_invalidation() {
    for (place, mark) in [
        ("out", "invalidated_.mark()"),
        ("out.name", "invalidated_.part("),
    ] {
        let unit = super::module(&format!(
            r#"module m
abstract struct Shape {{ name: str }}
struct Round : Shape {{ radius: f64 }}
fn forward(clear: bool, book: dict<str, Shape>, key: str) -> Shape {{
    inject out
    when valid(clear) && valid(book) && valid(key) {{
        if clear {{ invalidate({place}) }}
        return book[key]
    }}
}}
"#
        ));
        super::in_order(
            &unit,
            &[
                mark,
                "::hglrt::pass_on(out_, ",
                "::hglrt::keyed_child(",
                ", &invalidated_);",
            ],
        );
    }
}

/// EXPR-17, TIME-1, TIME-9a.3: iterate checked children and read each
/// bound row's own size or the selected child's field.
#[test]
fn comprehensions_bind_children_of_structural_inputs() {
    let unit = super::module(
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn sizes(rows: list<list<Shape>>) -> list<i64> {
    when valid(rows) { return [for row in rows: len(row)] }
}
fn names(rows: list<list<Shape>>, at: i64) -> list<str> {
    when all_valid(rows) && valid(at) { return [for shape in rows[at]: shape.name] }
}
fn keyed(book: dict<str, list<Shape>>) -> list<i64> {
    when valid(book) { return [for key, row in book: len(key) + len(row)] }
}
"#,
    );
    for expected in [
        "row_hgl : ::hglrt::child_entries(::hglrt::checked_structure_view(rows_hgl, ",
        "::hglrt::structure(::hglrt::checked_structure_view(row_hgl, ",
        "shape_hgl : ::hglrt::child_entries(::hglrt::checked_structure_view(",
        "::hglrt::checked_whole(::hglrt::child<0>(shape_hgl), ",
        "[key_hgl, row_hgl] : ::hglrt::child_entries(::hglrt::checked_structure_view(book_hgl, ",
    ] {
        assert!(unit.contains(expected), "no `{expected}` in\n{unit}");
    }
}

/// TIME-1, TIME-9a.3, ERR-14 (#5189): a position of a row that a loop binds is a
/// child, checked as it is read. An element of the row's structure alone would
/// be an empty list, whatever the child holds.
#[test]
fn a_loop_selects_a_child_of_the_row_it_binds() {
    let unit = super::module(
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn first_size(grids: list<list<list<Shape>>>, at: i64) -> i64 {
    when valid(grids) && valid(at) {
        for grid in grids { return len(grid[at]) }
        return 0
    }
}
fn sizes(grids: list<list<list<Shape>>>, at: i64) -> list<i64> {
    when valid(grids) && valid(at) { return [for grid in grids: len(grid[at])] }
}
"#,
    );
    let read = "::hglrt::structure(::hglrt::checked_structure_view(::hglrt::child(grid_hgl, ";
    assert_eq!(unit.matches(read).count(), 2, "{unit}");
    assert!(!unit.contains("::hglrt::structure(::hglrt::checked_structure_view(grid_hgl, "));
}

/// TYPE-16b: delta values have one endpoint. Their own delta is the
/// entire held value, including for a delta embedded in a struct.
#[test]
fn distinct_delta_types_are_held_whole() {
    let unit = written(concat!(
        "module m\n",
        "struct Quote { bid: i64 }\n",
        "struct Update { change: delta<set<str>> }\n",
        "fn members(x: delta<set<str>>) -> delta<set<str>> { when { return delta_value(x) } }\n",
        "fn slots(x: delta<list<i64>>) -> delta<list<i64>> { when { return delta_value(x) } }\n",
        "fn keyed(x: delta<dict<str, i64>>) -> delta<dict<str, i64>> { when { return delta_value(x) } }\n",
        "fn quote(x: delta<Quote>) -> delta<Quote> { when { return delta_value(x) } }\n",
        "fn nullable(x: delta<i64?>) -> delta<i64?> { when { return delta_value(x) } }\n",
        "fn atomic_nullable(x: delta<atomic<list<i64>?>>) -> delta<atomic<list<i64>?>> {\n",
        "    when { return delta_value(x) }\n",
        "}\n",
        "fn optional(x: delta<i64?>?) -> delta<i64?>? { when { return x } }\n",
        "fn embedded(x: Update) -> delta<set<str>> {\n",
        "    when modified(x.change) { return delta_value(x.change) }\n",
        "}\n",
    ));
    for form in [
        "::hgraph::TS<::hglrt::set_delta<",
        "::hgraph::TS<::hglrt::list_delta<",
        "::hgraph::TS<::hglrt::dict_delta<",
        "::hgraph::TS<::hgl::m_hgl::m_::d_::Quote_hgl>",
        "::hgraph::TS<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>",
        concat!(
            "::hgraph::TS<::hglrt::nullable_delta<",
            "::hglrt::list<::hgraph::Int>, ::hglrt::list<::hgraph::Int>>>",
        ),
        "::hgraph::TS<::hgraph::Optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>>",
    ] {
        assert!(unit.contains(form), "{form} in\n{unit}");
    }
}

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
        "::hglrt::null_or<::hgraph::NativeTSB<::hgl::m_hgl::m_::Quote_hgl>>",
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

/// ERR-12, TYPE-9, #1605: a nullable struct refined in a graph is a selection of
/// the struct in it, whose fields a child then names.
#[test]
fn a_nullable_struct_refined_in_a_graph_is_selected() {
    let unit = written(concat!(
        "module m\n",
        "struct Quote { bid: i64 }\n",
        "fn present(q: Quote?) -> bool => q != null\n",
        "fn bid(q: Quote?) -> i64 => if q != null { q.bid } else { 0 }\n",
    ));
    assert!(
        unit.contains("::hglrt::CompareNull<::hglrt::null_or<"),
        "{unit}"
    );
    assert!(unit.contains("::hglrt::held_port(q_hgl)"), "{unit}");
    assert!(!unit.contains("ProjectNullablePayload"), "{unit}");
}

/// TYPE-3, TYPE-9, hgl-compiler#2778 (part 1): `atomic<Shape>`, alone, in a
/// dictionary, as `atomic<Shape?>`, and inside `atomic<Box>` (where `Box` has a
/// `Shape` field), emits cleanly, converts `atomic<Round>` connections via
/// `atomic_parent`, and `atomic<Round?>` ones to `atomic<Shape?>` (TYPE-14). TIME-9a: a plain `Shape`, and a `Box` that has one, have
/// the declared fields alone (#3967).
#[test]
fn atomic_and_plain_abstract_structs_emit() {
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
        "fn round_opt(round: atomic<Round?>) -> bool => opt(round)\n",
    ));
    let shape = "::hgl::m_hgl::m_::Shape_hgl";
    let low = "::hgl::m_hgl::m_::Low_hgl";
    let boxed = "::hgl::m_hgl::m_::Box_hgl";
    for expected in [
        // TYPE-3, TYPE-9 (#3854): HGraph must see the actual ancestry.
        format!("struct hgraph::value_schema_descriptor<{shape}>"),
        "::hgraph::NominalBundle<\"m\", \"Shape\", true, ::hgraph::BundleParents<>".into(),
        format!(
            "::hgraph::NominalBundle<\"m\", \"Round\", false, ::hgraph::BundleParents<{shape}>"
        ),
        format!("struct hglrt::type_named<{shape}>"),
        format!("struct hglrt::type_named<{low}>"),
        format!("static constexpr auto members = ::std::tuple{{&{shape}::name_hgl}};"),
        format!("::hgraph::TS<{shape}>"),
        format!("::hglrt::atomic_parent<::hgraph::TS<{shape}>>(wiring_,"),
        format!("::hglrt::atomic_parent<::hgraph::TS<::std::optional<{shape}>>>(wiring_,"),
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
            "abstract struct Empty {}\n",
            "struct Nil : Empty {}\n",
            "fn plain_in(shape: Shape) -> str { when valid(shape.name) { return shape.name } }\n",
            "fn plain_box(box: Box) -> str { when valid(box.shape.name) { return box.shape.name } }\n",
            "fn opt_box(box: Box?) -> bool { when { return box == null } }\n",
            "fn empty(shape: Empty) -> bool { when { return true } }\n",
        ),
    )]);
    assert_eq!(
        plain.reported,
        [
            "m.hgl:9:12 the hgraph target does not write a temporal value of `Box?` yet",
            "m.hgl:10:10 the hgraph target does not write a temporal value of `Empty` yet",
        ]
    );
    let declared = format!(
        "::hgraph::NominalTSB<{shape}, ::hgraph::Field<\"name\", ::hgraph::TS<::hgraph::Str>>>"
    );
    assert!(
        (plain.output.files.iter()).any(|file| file.text.contains(&declared)),
        "no `{declared}`"
    );
}

/// EXPR-34: a value is asked what it holds. TIME-9a: a graph asks a plain
/// connection what it was given, and a node sees the declared fields alone.
#[test]
fn struct_tests_and_casts_ask_a_value_or_the_connection_given() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "const fn area(shape: Shape) -> f64 {\n",
        "    if shape is Round { return shape.radius }\n",
        "    return 0.0\n",
        "}\n",
        "const fn cast(shape: Shape) -> Round? => shape as Round\n",
        "fn held(shape: atomic<Shape>) -> bool => shape is Round\n",
        "fn held_cast(shape: atomic<Shape>) -> atomic<Round?> => shape as Round\n",
        "fn asked(shape: Shape) -> f64 {\n",
        "    if shape is Round { return shape.radius }\n",
        "    return 0.0\n",
        "}\n",
        "fn bound(shape: Shape) -> f64 {\n",
        "    let round = shape as Round\n",
        "    if round != null { return round.radius }\n",
        "    return area(shape)\n",
        "}\n",
        "fn passed(shape: Shape) -> Shape { when { return shape } }\n",
        "fn choice(side: bool, a: Round, b: Round) -> f64 => bound(if side { a } else { b })\n",
    ));
    let round = "::hgl::m_hgl::m_::Round_hgl";
    for expected in [
        format!("::hglrt::is_struct<{round}>(shape_hgl)"),
        format!("(::hglrt::proved_struct<{round}>(shape_hgl)).radius_hgl"),
        format!("::hglrt::as_struct<{round}, ::std::optional<{round}>>(shape_hgl)"),
        format!("::hglrt::struct_test<{round}>(wiring_, shape_hgl, "),
        format!("::hglrt::struct_cast<{round}, ::std::optional<{round}>, "),
        format!("::hglrt::graph_is<::hgraph::NativeTSB<{round}>>(shape_hgl, "),
        format!("round_hgl = ::hglrt::graph_cast<::hgraph::NativeTSB<{round}>>(shape_hgl, "),
        "(round_hgl.present())".to_string(),
        "= round_hgl.value();".to_string(),
        "::hglrt::whole_port(wiring_, shape_hgl, ".to_string(),
        "::hglrt::pass_on(out_, shape_hgl, ".to_string(),
        "::hglrt::GivenBranches<".to_string(),
    ] {
        assert!(unit.contains(&expected), "no `{expected}` in\n{unit}");
    }
}

/// FN-3, CTRL-5, TIME-9a.1: the branches of a returning selection that takes a
/// plain abstract struct are rehearsed too, and one wired whole is kept.
#[test]
fn a_returning_selection_over_an_abstract_struct_is_rehearsed() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "fn passed(shape: Shape) -> Shape => shape\n",
        "fn choice(b: bool, shape: Shape) -> Shape {\n",
        "    if b { let k = 1 } else {\n",
        "        return passed(shape)\n",
        "    }\n",
        "    return passed(shape)\n",
        "}\n",
    ));
    super::in_order(
        &unit,
        &[
            "::hglrt::SharedContinuation continued_{",
            "::hglrt::GivenBranches<",
            "continued_.rehearse([&] { return branches_.open<branch_00_>(); });",
            "continued_.rehearse([&] { return branches_.open<branch_01_>(); });",
            ", continued_.branch(0, [&] { return branches_.open<branch_00_>(); }));",
            ", continued_.branch(1, [&] { return branches_.open<branch_01_>(); }));",
        ],
    );
}

/// CTRL-14, TIME-9a.1: each copy of what follows a returning selection takes a
/// binding of its branches as the one connection that it is there. One of a type
/// that only holds an abstract struct is not settled yet.
#[test]
fn a_binding_after_a_returning_selection_is_settled() {
    let types = concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Square : Shape { side: f64 }\n",
        "fn passed(shape: Shape) -> Shape => shape\n",
    );
    let unit = written(&format!(
        "{types}{}",
        concat!(
            "fn choice(b: bool, c: bool, round: Round, square: Square) -> Shape {\n",
            "    var shape: Shape = round\n",
            "    if b { if c { return round } } else { shape = square }\n",
            "    return passed(shape)\n",
            "}\n",
        )
    ));
    super::in_order(
        &unit,
        &[
            "const ::hglrt::SettledContinuation continuation_{",
            ", wiring_, shape_hgl};",
            "const auto settled_00_ = continuation_.settled(0, shape_hgl);",
            "auto shape_hgl = settled_00_;",
            "passed_hgl(wiring_, shape_hgl)",
        ],
    );
    let held = |selection: &str| {
        let text = format!(
            "{types}{}{selection}{}",
            concat!(
                "fn counted(xs: list<Shape, 1>) -> Shape => xs[0]\n",
                "fn choice(b: bool, c: bool, one: list<Shape, 1>, two: list<Shape, 1>) -> Shape {\n",
                "    var shapes = one\n",
            ),
            "\n    return counted(shapes)\n}\n",
        );
        emit(&[("m.hgl", &text)]).reported
    };
    let form = "this use of a connection that has a plain abstract struct in it yet";
    assert_eq!(
        held("    if b { if c { return one[0] } } else { shapes = two }"),
        [format!("m.hgl:9:5 the hgraph target does not write {form}")]
    );
    // CTRL-5: only the path that returns has `two`; each that goes on has `one`.
    let returned = held("    if b { if c { shapes = two\n return counted(shapes) } }");
    assert!(returned.is_empty(), "{returned:?}");
}

/// TIME-9a.1: what an entry of a dictionary or a list may be is lowering's
/// decision, also for an ordinary index whose sign the graph's building gives.
/// FN-3: a cast on the right of an `&&` is made where it is reached.
#[test]
fn a_selection_says_what_it_selects_from_and_a_cast_waits_for_its_turn() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "fn asked(shape: Shape) -> bool => if shape is Round { true } else { false }\n",
        "fn fixed(book: dict<str, Shape>) -> bool => asked(book[\"x\"])\n",
        "fn moving(xs: list<Shape>) -> bool => asked(xs[-1])\n",
        "fn at_build(xs: list<Shape>, const at: i64) -> bool => asked(xs[at])\n",
        "fn flagged(shape: Shape, const flag: bool) -> f64 {\n",
        "    if flag && (shape as Round) != null { return 1.0 }\n",
        "    return 0.0\n",
        "}\n",
        "const fn number() -> bool => 3 is i64\n",
        "fn listed(xs: list<Shape>, at: i64) -> bool {\n",
        "    let ys: list<Shape, 1> = [xs[at]]\n",
        "    return asked(ys[0])\n",
        "}\n",
        "const fn title(n: i64, shape: Shape?) -> str => if shape == null { \"\" } else { shape.name }\n",
        "fn titled(shape: Shape, n: i64) -> str => title(n, shape)\n",
    ));
    for expected in [
        "::hglrt::IndexSource::fixed, ",
        "::hglrt::IndexSource::moving, ",
        "::hglrt::IndexSource::at_build, ",
        "(flag_hgl && (::hglrt::graph_cast<",
        "::hglrt::is_struct<::hgraph::Int>(::hgraph::Int(3))",
        // A part keeps what is known of it.
        "::std::vector<::hglrt::GivenSource> ",
        "::hglrt::detail::structural<",
        // Either node of a lifted call says where a struct is unknown.
        "::hglrt::held_back_port(wiring_, whole_01_, ::std::source_location::current())",
    ] {
        assert!(unit.contains(expected), "no `{expected}` in\n{unit}");
    }
}

/// FN-3, FN-11: only the two whole inputs have admission ports. The
/// lookup orders both groups by parameter, even with n written between them.
/// Round makes Shape an inherited type so both inputs take the whole-value path.
#[test]
fn whole_input_fallbacks_follow_their_bound_slots() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "const fn read(n: i64, a: Shape?, b: Shape?) -> i64 {\n",
        "    if a == null { return 0 }\n",
        "    if b == null { return 1 }\n",
        "    return n\n",
        "}\n",
        "fn reversed(x: Shape, y: Shape, n: i64) -> i64 => read(b: y, n: n, a: x)\n",
    ));
    assert!(unit.contains("slots{1, 2, 0, 4, 3}"), "{unit}");
}

/// FN-3, TIME-3, END-7: the whole input's guard can wake the lift.
/// Only the two arguments and that guard participate in lookup.
#[test]
fn a_lift_with_sized_entries_keeps_watch_state_out_of_lookup() {
    let unit = super::module(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "const fn count(rows: dict<str, list<i64>>, shape: Shape?) -> i64 =>\n",
        "    if shape == null { 0 } else { len(rows) }\n",
        "fn reversed(x: Shape, rows: dict<str, list<i64>>) -> i64 => count(shape: x, rows: rows)\n",
    ));
    assert!(unit.contains("slots{1, 0, 2}"), "{unit}");
    let start = "static void start(::hgraph::State<::hglrt::InputRecords>";
    assert!(unit.contains(start), "{unit}");
    assert!(unit.contains("::hglrt::ticked(held_back_"), "{unit}");
}

/// TIME-9a.1, CTRL-7, MAP-10: the child graph of a map takes its own key and the
/// connection around it, and reads there what its entry was given. A callback
/// that takes the key shares it, and a map of ordinary structs takes neither.
#[test]
fn a_map_gives_its_child_what_each_entry_was_given() {
    let types = concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "fn seen(shape: Shape) { when { return } }\n",
        "fn keyed(key: str, shape: Shape) -> str { when { return key } }\n",
        "fn plain(round: Round) -> f64 => round.radius\n",
    );
    let unit = written(&format!(
        "{types}fn mapped(book: dict<str, Shape>) {{ map(seen, book) }}\n"
    ));
    super::in_order(
        &unit,
        &[
            "compose(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_, ",
            "::hgraph::Scalar<\"around_0_\", ::hglrt::Around<::hgraph::TSD<",
            "const auto given_0_ = ::hglrt::given_member(wiring_, input_0_, around_0_.value(), key_);",
            "seen_hgl(wiring_, given_0_)",
            "::hglrt::around(keyed_map_",
            "::hgraph::MapKeyArg::First",
        ],
    );
    let unit = written(&format!(
        "{types}fn mapped(book: dict<str, Shape>) -> dict<str, str> => map(keyed, book)\n"
    ));
    assert!(
        unit.contains("given_member(wiring_, input_1_, around_1_.value(), input_0_)"),
        "{unit}"
    );
    let unit = written(&format!(
        "{types}fn mapped(book: dict<str, Round>) -> dict<str, f64> => map(plain, book)\n"
    ));
    assert!(!unit.contains("::hglrt::around("), "{unit}");
    assert!(unit.contains("::hgraph::MapKeyArg::None"), "{unit}");
}

/// The unit of `emitted` whose path starts with `modules/STEM.`.
fn unit_of<'a>(emitted: &'a super::Emitted, stem: &str) -> &'a str {
    let prefix = format!("modules/{stem}.");
    let file = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.starts_with(&prefix) && file.path.ends_with(".cpp"));
    &file.unwrap_or_else(|| panic!("no unit `{stem}`")).text
}

/// How many times `unit` registers a struct whose C++ type ends in `leaf`.
fn registers(unit: &str, leaf: &str) -> usize {
    unit.lines()
        .filter(|line| line.contains("::hglrt::register_constant<") && line.contains(leaf))
        .count()
}

/// TIME-9a.1, FN-3: an ordinary value of an abstract struct is wired as the
/// constant of the struct that it holds, which the code that makes it registers.
#[test]
fn a_constant_of_an_abstract_struct_is_registered_where_its_struct_is_made() {
    let types = concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "abstract struct Flat : Shape { sides: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Tile : Flat { edge: f64 }\n",
        "struct Unmade : Shape { size: i64 }\n",
        "struct Apart { name: str }\n",
        "const fn round() -> Shape => Round(name: \"r\", radius: 1.0)\n",
        "const fn again() -> Shape => Round(name: \"s\", radius: 2.0)\n",
        "const fn tile() -> Flat => Tile(name: \"t\", sides: 4, edge: 1.0)\n",
        "const fn apart() -> Apart => Apart(name: \"a\")\n",
        "fn passed(shape: Shape) -> Shape => shape\n",
    );
    let unit = written(&format!(
        "{types}fn wired(const shape: Shape) -> Shape => passed(shape)\n"
    ));
    assert!(unit.contains("::hglrt::given_constant<"), "{unit}");
    for (leaf, times) in [
        ("Round_hgl>", 1),
        ("Tile_hgl>", 1),
        ("Unmade_hgl>", 0),
        ("Apart_hgl>", 0),
    ] {
        assert_eq!(registers(&unit, leaf), times, "`{leaf}` in {unit}");
    }
    // Nothing is registered where no value of a `Shape` is wired.
    let unit = written(types);
    assert!(!unit.contains("register_constant"), "{unit}");
}

/// UNIT-8, TYPE-4, GEN-2, TIME-9a.1: a default left out is the only code that
/// makes a `Tagged<i64>`. One that is given makes none.
#[test]
fn a_constant_from_an_omitted_generic_default_is_registered() {
    let source = concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Tagged<T> : Shape { tag: T? }\n",
        "const fn chosen<T>(sample: T, value: Shape = Tagged<T>(name: \"x\")) -> Shape => value\n",
        "fn name_of(shape: Shape) -> str { when valid(shape.name) { return shape.name } }\n",
        "fn wired(const shape: Shape) -> str => name_of(shape)\n",
    );
    let omitted = written(&format!(
        "{source}fn made(const n: i64) -> str => wired(chosen<i64>(n))\n"
    ));
    assert_eq!(
        registers(&omitted, "Tagged_hgl<::hgraph::Int>"),
        1,
        "{omitted}"
    );
    let given = written(&format!(
        "{source}fn made(const n: i64) -> str => wired(chosen<i64>(n, Round(name: \"r\", radius: 1.0)))\n"
    ));
    assert_eq!(registers(&given, "Tagged_hgl"), 0, "{given}");
    assert_eq!(registers(&given, "Round_hgl>"), 1, "{given}");
}

/// UNIT-14, TST-1, TIME-9a.1: a library wires a value whose struct it cannot
/// name. The application, or the test, that declares the struct registers it.
#[test]
fn a_constant_of_a_callers_own_struct_is_registered_by_the_caller() {
    let emitted = super::emit_with(
        &[
            (
                "lib.hgl",
                concat!(
                    "module lib\n",
                    "export abstract struct Shape { name: str }\n",
                    "fn name_of(shape: Shape) -> str { when valid(shape.name) { return shape.name } }\n",
                    "export fn wired(const shape: Shape) -> str => name_of(shape)\n",
                    "test own {\n",
                    "    struct Local : Shape { size: i64 }\n",
                    "    assert eval wired(shape: Local(name: \"l\", size: 1)) == [\"l\"]\n",
                    "}\n",
                ),
            ),
            (
                "app.hgl",
                concat!(
                    "application app\n",
                    "use lib::{Shape, wired}\n",
                    "struct Trade : Shape { size: i64 }\n",
                    "fn sent() -> str => wired(Trade(name: \"t\", size: 2))\n",
                    "eval sent()\n",
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let library = unit_of(&emitted, "mod-lib");
    assert!(library.contains("::hglrt::given_constant<"), "{library}");
    assert_eq!(registers(library, "Trade_hgl"), 0, "{library}");
    let application = unit_of(&emitted, "mod-app");
    assert_eq!(registers(application, "Trade_hgl"), 1, "{application}");
    // TST-1: a struct of a test has a C++ name of its own, by its number.
    let tests: usize = emitted
        .output
        .files
        .iter()
        .map(|file| registers(&file.text, "test_type_"))
        .sum();
    assert_eq!(tests, 1);
}

/// TIME-9a.1–2, EXPR-34.9, CTRL-14, ERR-7, RED-2: each boundary
/// has to retain the concrete fields before a later cast or whole read.
#[test]
fn plain_abstract_connections_cross_graph_boundaries() {
    let shapes =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/struct_connections/given.shapes.hgl");
    let cases = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/struct_connections/given.boundaries.hgl"
    );
    let emitted = super::emit_with(
        &[
            ("given.shapes.hgl", shapes),
            ("given.boundaries.hgl", cases),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for helper in [
        "GivenBranches<outputs_, true>",
        "::hglrt::given_capture<",
        "::hglrt::given_list_reduce<",
        "::hglrt::composite_port(",
        "::hglrt::structure_held_back_port(",
        "::hglrt::check_structure_read(",
        "::hglrt::detail::unreadable",
        "::hglrt::composite_constant<",
        "::hglrt::branch_cast(",
    ] {
        assert!(
            emitted
                .output
                .files
                .iter()
                .any(|file| file.text.contains(helper)),
            "missing {helper}"
        );
    }
}

/// TYPE-9, TIME-9a: a hook asks a nullable of an abstract struct by the fields
/// it declares, as it asks one of a concrete struct.
#[test]
fn a_nullable_of_an_abstract_struct_is_held_by_its_fields() {
    for declared in ["Shape", "Round"] {
        let unit = written(&format!(
            "module m\n\
             abstract struct Shape {{ name: str }}\n\
             struct Round : Shape {{ radius: f64 }}\n\
             fn named(s: {declared}?) -> str {{\n\
             \x20   when all_valid(s) {{\n\
             \x20       if s == null {{ return \"none\" }}\n\
             \x20       return s.name\n\
             \x20   }}\n\
             }}\n"
        ));
        for expected in [
            "::hglrt::null_or<",
            "::hglrt::fn_all_valid(",
            "::hglrt::fn_is_null",
        ] {
            assert!(unit.contains(expected), "no `{expected}`\n{unit}");
        }
        assert!(!unit.contains("::hglrt::nullable_payload("), "{unit}");
    }
}

/// TIME-9a.1-2: a graph keeps the struct given for a `Shape?`. A lifted call, a
/// lifted test and a comparison read its whole value, and a null is wired with no
/// struct.
#[test]
fn a_graph_gives_the_whole_value_of_an_abstract_nullable() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "const fn title(s: Shape?) -> str => if s == null { \"\" } else { s.name }\n",
        "fn titled(s: Shape?) -> str => title(s)\n",
        "fn tested(s: Shape?) -> bool => s is Round\n",
        "fn same(a: Shape?, b: Shape?) -> bool => a == b\n",
        "fn named(s: Shape?) -> str => if s != null { s.name } else { \"\" }\n",
        "fn told(s: Shape?) -> bool { when { return s == null } }\n",
        "fn fixed(const s: Shape?) -> bool => told(s)\n",
    ));
    for expected in [
        "::hglrt::composite_port(wiring_, whole_0",
        "::hglrt::held_back_port(wiring_, ::hglrt::held_port(whole_0",
        "(wiring_, ::hglrt::composite_port(wiring_, s_hgl, ",
        "::hglrt::compare_given<::hgraph::TS<::std::optional<",
        "::hglrt::GivenBranches<",
        "::hglrt::held_port(s_hgl)",
        "::hglrt::composite_constant<::hglrt::null_or<",
    ] {
        assert!(unit.contains(expected), "no `{expected}` in\n{unit}");
    }
}

/// ERR-7, FN-16: a saved reference must designate the original endpoint.
/// Decline a captured abstract reference until its slot carries that route.
#[test]
fn capture_does_not_replace_an_abstract_reference_with_a_copy() {
    let source = r#"module m
abstract struct Shape { name: str }
fn pick(side: bool, ref a: Shape, ref b: Shape) -> ref Shape {
    when {
        if side { return a }
        return b
    }
}
fn caught(side: bool, a: Shape, b: Shape) -> str {
    let seen = capture(pick, side, a, b)
    return seen.value.name
}
"#;
    let emitted = super::emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("plain abstract struct")),
        "{:?}",
        emitted.reported
    );
}

/// TYPE-3, TYPE-6, TYPE-9, TYPE-16, TYPE-18, hgl-compiler#3061: `abstract_atomic`
/// declines delta-less abstract structs (self-holding or `Type`-holding) with a
/// clean target refusal instead of emitting uncompilable `Cell<S>{Whole<S>{...}}`,
/// including for self-holding descendants, nested containers, and generic abstract
/// structs, while keeping delta-capable inherited abstract structs working.
#[test]
fn delta_less_abstract_atomic_structs_are_refused_while_delta_capable_ones_emit() {
    let emit_runtime =
        |source: &str| super::emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);

    // Reproducer 1 (#3061): self-holding abstract struct `Node` + `Leaf : Node`.
    let self_holding_node = emit_runtime(concat!(
        "module probe.self_holding_abstract_atomic\n",
        "abstract struct Node {\n",
        "    id: i64\n",
        "    next: Node? = null\n",
        "}\n",
        "struct Leaf : Node {\n",
        "    tag: str\n",
        "}\n",
        "fn echo(n: atomic<Node>) -> atomic<Node> => n\n",
        "test t {\n",
        "    let leaf = Leaf(id: 1, tag: \"a\")\n",
        "    assert eval echo(n: [leaf]) == [leaf]\n",
        "}\n",
    ));
    assert!(
        self_holding_node
            .reported
            .iter()
            .any(|msg| msg.contains("temporal value of `atomic<Node>`")),
        "expected refusal for `atomic<Node>`, got: {:?}",
        self_holding_node.reported
    );
    assert!(
        self_holding_node
            .reported
            .iter()
            .any(|msg| msg.contains("a trace of `Node`")),
        "expected refusal for trace of `Node`, got: {:?}",
        self_holding_node.reported
    );
    assert!(self_holding_node.blocked("t").is_some());
    assert!(
        self_holding_node.output.files.iter().all(|file| !file
            .text
            .contains("Whole<::hgl::probe_hgl::self_holding_abstract_atomic_hgl::m_::Node_hgl>")),
        "must not emit `Whole<Node>` without `delta_of<Node>`"
    );

    // Self-holding abstract struct with a self-holding concrete descendant
    // (previously emitted 0 diagnostics and uncompilable `Cell<Chain>{Whole<Chain>{...}}`).
    let self_holding_chain = emit_runtime(concat!(
        "module probe.self_holding_chain\n",
        "abstract struct Chain {\n",
        "    id: i64\n",
        "    next: Chain? = null\n",
        "}\n",
        "struct Ended : Chain {\n",
        "    rest: Ended? = null\n",
        "}\n",
        "fn echo(n: atomic<Chain>) -> atomic<Chain> => n\n",
        "test t {\n",
        "    let item = Ended(id: 1)\n",
        "    assert eval echo(n: [item]) == [item]\n",
        "}\n",
    ));
    assert!(
        self_holding_chain
            .reported
            .iter()
            .any(|msg| msg.contains("temporal value of `atomic<Chain>`")),
        "expected refusal for `atomic<Chain>`, got: {:?}",
        self_holding_chain.reported
    );
    assert!(
        self_holding_chain
            .reported
            .iter()
            .any(|msg| msg.contains("a trace of `Chain`")),
        "expected refusal for trace of `Chain`, got: {:?}",
        self_holding_chain.reported
    );
    assert!(self_holding_chain.blocked("t").is_some());
    assert!(
        self_holding_chain.output.files.iter().all(|file| !file
            .text
            .contains("Whole<::hgl::probe_hgl::self_holding_chain_hgl::m_::Chain_hgl>")),
        "must not emit `Whole<Chain>` without `delta_of<Chain>`"
    );

    // Reproducer 2 (#3061): `Type`-holding abstract struct `Typed` + `ConcreteTyped : Typed`.
    let type_holding = emit_runtime(concat!(
        "module probe.type_holding_abstract_atomic\n",
        "abstract struct Typed {\n",
        "    kind: Type\n",
        "}\n",
        "struct ConcreteTyped : Typed {\n",
        "    id: i64\n",
        "}\n",
        "fn echo(t: atomic<Typed>) -> atomic<Typed> => t\n",
        "test t {\n",
        "    let item = ConcreteTyped(kind: type(1), id: 1)\n",
        "    assert eval echo(t: [item]) == [item]\n",
        "}\n",
    ));
    assert!(
        type_holding
            .reported
            .iter()
            .any(|msg| msg.contains("temporal value of `atomic<Typed>`")),
        "expected refusal for `atomic<Typed>`, got: {:?}",
        type_holding.reported
    );
    assert!(
        type_holding
            .reported
            .iter()
            .any(|msg| msg.contains("a trace of `Typed`")),
        "expected refusal for trace of `Typed`, got: {:?}",
        type_holding.reported
    );
    assert!(type_holding.blocked("t").is_some());
    assert!(
        type_holding.output.files.iter().all(|file| !file
            .text
            .contains("Whole<::hgl::probe_hgl::type_holding_abstract_atomic_hgl::m_::Typed_hgl>")),
        "must not emit `Whole<Typed>` without `delta_of<Typed>`"
    );

    // Sub-hierarchy, indirect self-holding, nested containers, and generic
    // delta-less abstract structs are all refused cleanly.
    let nested_and_generic = emit_runtime(concat!(
        "module m\n",
        "struct Tree { next: Tree? = null }\n",
        "abstract struct Chain {\n    id: i64\n    next: Chain? = null\n}\n",
        "abstract struct SubChain : Chain { tag: str }\n",
        "abstract struct Parent { child: Descendant? = null }\n",
        "struct Descendant : Parent { tag: str }\n",
        "abstract struct MutualA { b: MutualB? = null }\n",
        "abstract struct MutualB { a: MutualA? = null }\n",
        "abstract struct GenSelf<T> {\n    value: T\n    next: GenSelf<T>? = null\n}\n",
        "abstract struct GenTyped<T> {\n    kind: Type\n    value: T\n}\n",
        "abstract struct Box<T> { value: T }\n",
        "struct Wrap { chain: Chain }\n",
        "fn f_sub(s: atomic<SubChain>) -> atomic<SubChain> => s\n",
        "fn f_descendant(p: atomic<Parent>) -> atomic<Parent> => p\n",
        "fn f_mutual(a: atomic<MutualA>) -> atomic<MutualA> => a\n",
        "fn f_list(xs: list<atomic<Chain>>) -> bool { when { return true } }\n",
        "fn f_dict(xs: dict<str, atomic<Chain>>) -> bool { when { return true } }\n",
        "fn f_opt(x: atomic<Chain?>) -> bool { when { return x == null } }\n",
        "fn f_wrap(w: atomic<Wrap>) -> bool { when { return true } }\n",
        "fn f_gen_self(g: atomic<GenSelf<i64>>) -> atomic<GenSelf<i64>> => g\n",
        "fn f_gen_typed(g: atomic<GenTyped<i64>>) -> atomic<GenTyped<i64>> => g\n",
        "fn f_box_type(b: atomic<Box<Type>>) -> atomic<Box<Type>> => b\n",
        "fn f_box_chain(b: atomic<Box<Chain>>) -> atomic<Box<Chain>> => b\n",
        "fn f_box_tree(b: atomic<Box<Tree>>) -> atomic<Box<Tree>> => b\n",
    ));
    for expected in [
        "temporal value of `atomic<SubChain>`",
        "temporal value of `atomic<Parent>`",
        "temporal value of `atomic<MutualA>`",
        "temporal value of `list<atomic<Chain>>`",
        "temporal value of `dict<str, atomic<Chain>>`",
        "temporal value of `atomic<Chain?>`",
        "temporal value of `atomic<Wrap>`",
        "temporal value of `atomic<GenSelf<i64>>`",
        "temporal value of `atomic<GenTyped<i64>>`",
        "temporal value of `atomic<Box<Type>>`",
        "temporal value of `atomic<Box<Chain>>`",
        "temporal value of `atomic<Box<Tree>>`",
    ] {
        assert!(
            nested_and_generic
                .reported
                .iter()
                .any(|msg| msg.contains(expected)),
            "expected `{expected}` in {:?}",
            nested_and_generic.reported
        );
    }

    // Positive regression: delta-capable inherited abstract structs (including
    // generic ones and a parent whose concrete child holds an optional parent)
    // still emit cleanly with `delta_of<S>` and whole trace cells.
    let positive = emit_runtime(concat!(
        "module probe.delta_capable_abstract_atomic\n",
        "abstract struct Base { id: i64 }\n",
        "struct Child : Base {\n    next: Base? = null\n    tag: str\n}\n",
        "abstract struct Box<T> { value: T }\n",
        "struct ConcreteBox<T> : Box<T> { id: i64 }\n",
        "fn echo_base(b: atomic<Base>) -> atomic<Base> => b\n",
        "fn echo_box(b: atomic<Box<i64>>) -> atomic<Box<i64>> => b\n",
        "test t {\n",
        "    let c = Child(id: 1, tag: \"a\")\n",
        "    let b = ConcreteBox<i64>(value: 7, id: 1)\n",
        "    assert eval echo_base(b: [c]) == [c]\n",
        "    assert eval echo_box(b: [b]) == [b]\n",
        "}\n",
    ));
    assert_eq!(positive.reported, [] as [&str; 0]);
    assert_eq!(positive.blocked("t"), None);
    let combined: String = positive
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    let base = "::hgl::probe_hgl::delta_capable_abstract_atomic_hgl::m_::Base_hgl";
    let boxed = "::hgl::probe_hgl::delta_capable_abstract_atomic_hgl::m_::Box_hgl";
    for expected in [
        format!("struct hglrt::delta_of<{base}>"),
        format!("struct hglrt::delta_of<{boxed}<T_p_>>"),
        format!("::hgraph::TS<{base}>"),
        format!("::hgraph::TS<{boxed}<::hgraph::Int>>"),
        format!("::hglrt::testing::Whole<{base}>"),
        format!("::hglrt::testing::Whole<{boxed}<::hgraph::Int>>"),
    ] {
        assert!(
            combined.contains(&expected),
            "expected `{expected}` in\n{combined}"
        );
    }
}

/// TYPE-3, TYPE-9, TYPE-16, hgl-compiler#3061: finite all-abstract generic
/// nesting (18 levels of `Box<...>` around `i64`) has no fixed depth cutoff
/// in `abstract_atomic_in` and emits cleanly.
#[test]
fn deeply_nested_abstract_atomic_generic_emits_without_depth_cutoff() {
    let mut nested = String::from("i64");
    for _ in 0..18 {
        nested = format!("Box<{nested}>");
    }
    let source = format!(
        "module m\n\
         abstract struct Box<T> {{ value: T }}\n\
         struct ConcreteBox<T> : Box<T> {{ id: i64 }}\n\
         fn echo(b: atomic<{nested}>) -> atomic<{nested}> => b\n"
    );
    let unit = written(&source);
    let mut cpp = String::from("::hgraph::Int");
    for _ in 0..18 {
        cpp = format!("::hgl::m_hgl::m_::Box_hgl<{cpp}>");
    }
    assert!(
        unit.contains(&format!("::hgraph::TS<{cpp}>")),
        "expected `::hgraph::TS<{cpp}>` in\n{unit}"
    );
}

/// TYPE-3, TYPE-6, TYPE-9, TYPE-18: a temporal parent can receive leaves
/// with no delta. A nullable field can need a leaf never constructed.
#[test]
fn whole_leaves_are_described_independently_of_delta_and_construction() {
    let source = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.abstract_boundaries.hgl"
    );
    let emitted = super::emit_with(
        &[("demo.abstract_boundaries.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    for expected in [
        "::hgraph::value_schema_descriptor<::hgl::demo_hgl::abstract_boundaries_hgl::m_::Unused_hgl>::value_meta()",
        "::hgraph::value_schema_descriptor<::hgl::demo_hgl::abstract_boundaries_hgl::m_::Absent_hgl<::hgraph::Int>>::value_meta()",
        "Absent_hgl<::hgraph::Str>>::value_meta()",
        "Missing_hgl<::hgraph::Int, ::hgraph::Str>>::value_meta()",
        "NominalBundle<\"demo.abstract_boundaries\", \"Branch\", false, ::hgraph::BundleParents<::hgl::demo_hgl::abstract_boundaries_hgl::m_::Root_hgl<T_p_>>",
        "Field<\"tag\", ::hglrt::bundle_value<::std::tuple<::hgraph::Int, T_p_>>>",
        "NominalBundle<\"demo.abstract_boundaries\", \"Both\", false, ::hgraph::BundleParents<::hgl::demo_hgl::abstract_boundaries_hgl::m_::Base_hgl>",
        "Field<\"held\", ::hglrt::bundle_value<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Str>>>>",
        "Field<\"next\", ::hglrt::bundle_value<::hglrt::recursive<",
        "NominalBundle<\"demo.abstract_boundaries\", \"Link\", false, ::hgraph::BundleParents<::hgl::",
        "NominalBundle<\"demo.abstract_boundaries\", \"Typed\", true, ::hgraph::BundleParents<::hgl::",
        "NominalBundle<\"demo.abstract_boundaries\", \"Stamp\", false, ::hgraph::BundleParents<::hgl::",
        "NominalBundle<\"demo.abstract_boundaries\", \"Child\", false, ::hgraph::BundleParents<::hgl::demo_hgl::abstract_boundaries_hgl::m_::Packed_hgl<2, ::hgraph::Int, ::hgraph::Str>>",
        "Field<\"held\", ::hglrt::bundle_value<::std::optional<::hglrt::list<::hgraph::Int>>>>",
    ] {
        assert!(unit.contains(expected), "missing {expected}");
    }
    for invalid in ["Tail_hgl<0>", "Nonzero_hgl<0>"] {
        assert!(!unit.contains(invalid), "instantiated {invalid}");
    }
}

/// GEN-3, TYPE-10: a size expression and a requirement can both rule out
/// an inferred leaf at zero while admitting the same template at two.
#[test]
fn inferred_leaves_must_meet_their_own_requirements_and_sizes() {
    let unit = written(
        "module m\n\
         abstract struct Size<const N: i64> {}\n\
         struct Tail<const N: i64> : Size<N> { rest: list<i64, N - 1> }\n\
         struct Nonzero<const N: i64> : Size<N> requires N != 0 {}\n\
         struct Both {\n    a: Size<0>?\n    b: Size<2>?\n}\n",
    );
    for leaf in ["Tail", "Nonzero"] {
        assert!(!unit.contains(&format!("{leaf}_hgl<0>")), "{leaf}");
        assert!(
            unit.contains(&format!("{leaf}_hgl<2>>::value_meta()")),
            "{leaf}"
        );
    }
}

/// GEN-10: the parameter after a forwarded pack still takes the last
/// argument. C++ declares it before the pack.
#[test]
fn a_forwarded_pack_leaves_the_suffix_for_the_fixed_parameter() {
    let unit = written(
        "module m\n\
         abstract struct Variadic<...Ts> { cells: tuple<...Ts> }\n\
         struct Last<...Us, T> : Variadic<...Us, T> {}\n\
         struct Probe { value: Variadic<i64, str, f64>? = null }\n",
    );
    assert!(
        unit.contains("Last_hgl<::hgraph::Float, ::hgraph::Int, ::hgraph::Str>>::value_meta()")
    );
}

/// GEN-10c.4, GEN-10d.3, TYPE-9: all-null fields need every applicable
/// leaf. A bounded pack must fit and repeated occurrences must agree.
#[test]
fn inferred_packs_respect_cardinality_and_repeated_bindings() {
    let unit = written(
        "module m\n\
         abstract struct Variadic<...Ts> { cells: tuple<...Ts> }\n\
         struct One<...Us{1}> : Variadic<...Us> {}\n\
         struct Twice<...Us> : Variadic<...Us, ...Us> {}\n\
         struct Probe {\n\
             \x20   single: Variadic<i64>? = null\n\
             \x20   unequal: Variadic<i64, str>? = null\n\
             \x20   repeated: Variadic<i64, str, i64, str>? = null\n\
         }\n",
    );
    let leaves: Vec<_> = unit
        .lines()
        .filter(|line| line.contains("applied_leaf_"))
        .collect();
    assert_eq!(leaves.len(), 2, "{leaves:?}");
    assert!(
        leaves
            .iter()
            .any(|line| line.contains("One_hgl<::hgraph::Int>>::value_meta()"))
    );
    assert!(
        leaves
            .iter()
            .any(|line| line.contains("Twice_hgl<::hgraph::Int, ::hgraph::Str>>::value_meta()"))
    );
}

/// TYPE-3, TYPE-9, TYPE-14: a null field can hide an applied parent two
/// modules away, and neither module has a unit of its own. What a program
/// links must still register the parent's leaf. No default makes a
/// `GenericBox`, as one would name the parent where `Outer` is made.
#[test]
fn a_leaf_behind_modules_of_types_is_registered_where_it_is_linked() {
    let emitted = super::emit_with(
        &[
            (
                "shapes.hgl",
                "module shapes\n\
             export abstract struct GenericParent<T> { id: T }\n\
             export struct Absent<T> : GenericParent<T> {}\n\
             export struct GenericBox { shape: GenericParent<i64>? = null }\n",
            ),
            (
                "outer.hgl",
                "module outer\nuse shapes::{GenericBox}\n\
             export struct Mid { box: GenericBox }\n\
             export struct Outer { mid: Mid? = null }\n",
            ),
            (
                "nodes.hgl",
                "module nodes\nuse outer::{Outer}\n\
             export fn empty_outer(x: i64) -> atomic<Outer> {\n    when { return Outer() }\n}\n\
             test null_parent {\n    assert eval empty_outer(x: [1]) == [Outer()]\n}\n",
            ),
            (
                "live.hgl",
                "application live\nuse outer::{Outer}\nuse nodes::{empty_outer}\n\
             fn once(const n: i64) -> i64 { yield 1s: n }\n\
             fn held(box: atomic<Outer>) -> i64 { when { return 1 } }\n\
             fn entry(const n: i64) -> i64 => held(empty_outer(once(n)))\n\
             eval entry(n: 1)\n",
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let output = &emitted.output;
    // The text of `path` and of each generated header it includes.
    let reached = |roots: Vec<&str>| {
        let mut paths: Vec<String> = roots.into_iter().map(String::from).collect();
        let mut text = String::new();
        let mut next = 0;
        while let Some(path) = paths.get(next).cloned() {
            next += 1;
            let Some(file) = output.files.iter().find(|file| file.path == path) else {
                continue;
            };
            text.push_str(&file.text);
            for line in file.text.lines() {
                if let Some(name) = line.strip_prefix("#include \"") {
                    let name = name.trim_end_matches('"').rsplit('/').next().unwrap();
                    let path = format!("modules/{name}");
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
            }
        }
        text
    };
    let linked = |source: &str, units: &[usize]| {
        let units = units.iter().map(|&unit| output.units[unit].source.as_str());
        reached(units.chain([source]).collect())
    };
    let [tests] = output.executables.as_slice() else {
        panic!("one module has tests");
    };
    let [live] = output.applications.as_slice() else {
        panic!("one application");
    };
    assert!(live.blocked.is_none(), "{:?}", live.blocked);
    let leaf = "Absent_hgl<::hgraph::Int>>::value_meta()";
    let registered = [
        linked(&tests.source, &tests.units).contains(leaf),
        linked(live.source.as_ref().unwrap(), &live.units).contains(leaf),
    ];
    assert_eq!(registered, [true, true], "the tests, the application");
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

/// EXPR-34.3,9: a generic graph's cast to a type that is no struct is written
/// with that type's own form, for which the runtime gives a null.
#[test]
fn a_graph_cast_to_no_struct_is_written() {
    let unit = written(concat!(
        "module m\n",
        "abstract struct Shape { name: str }\n",
        "struct Round : Shape { radius: f64 }\n",
        "fn probe<S>(x: Round) -> S? => x as S\n",
        "fn number(x: Round) -> i64? => probe<i64>(x)\n",
    ));
    assert!(
        unit.contains("::hglrt::graph_cast<::hgraph::TS<::hgraph::Int>>("),
        "{unit}"
    );
    assert!(unit.contains("::hglrt::cast_port<::hgraph::TS<"), "{unit}");
}

/// EXPR-34.3,9, TYPE-14: S and the result S? can both be i64?.
#[test]
fn a_nullable_cast_target_survives_result_flattening() {
    let unit = written(
        "module m
const fn hit<S>(x: i64) -> bool => (x as S) != null
test t { assert !hit<i64?>(7) }
",
    );
    let nullable = "::std::optional<::hgraph::Int>";
    assert!(
        unit.contains(&format!("::hglrt::as_struct<{nullable}, {nullable}>")),
        "{unit}"
    );
}

/// MAP-2, TYPE-14, FN-11, hgl-compiler#1564: a fixed-size `map` gives a whole
/// tuple, struct or fixed list to a value function's `T?` as the connection it
/// is, as a call written out does, so the helper waits for its parts. A node or a
/// graph is given it beside a null mark, and sees which parts are valid (TYPE-9,
/// #2501).
#[test]
fn a_fixed_map_gives_a_whole_composite_to_a_value_function_unwidened() {
    let program = |callback: &str| {
        format!(
            "module m\n\
             struct Quote {{ bid: i64 }}\n\
             {callback}\n\
             fn pairs(xs: list<i64, 2>, pair: tuple<i64, i64>) -> list<i64, 2> => map(pair_or, xs, pair)\n\
             fn quotes(xs: list<i64, 2>, quote: Quote) -> list<i64, 2> => map(quote_or, xs, quote)\n\
             fn rows(xs: list<i64, 2>, row: list<i64, 2>) -> list<i64, 2> => map(row_or, xs, row)\n\
             fn split(xs: list<i64, 2>, pairs: list<tuple<i64, i64>, 2>) -> list<i64, 2> => map(pair_or, xs, pairs)\n"
        )
    };
    let value = program(
        "const fn pair_or(a: i64, pair: tuple<i64, i64>?) -> i64 => a\n\
         const fn quote_or(a: i64, quote: Quote?) -> i64 => a\n\
         const fn row_or(a: i64, row: list<i64, 2>?) -> i64 => a",
    );
    let written = emit(&[("m.hgl", &value)]);
    assert!(written.reported.is_empty(), "{:?}", written.reported);

    let node = program(
        "fn pair_or(a: i64, pair: tuple<i64, i64>?) -> i64 { when { return a } }\n\
         fn quote_or(a: i64, quote: Quote?) -> i64 { when { return a } }\n\
         const fn row_or(a: i64, row: list<i64, 2>?) -> i64 => a",
    );
    let widened = emit(&[("m.hgl", &node)]);
    assert!(widened.reported.is_empty(), "{:?}", widened.reported);
    // Core's `at_position` widens each, in the unit that holds its instance.
    widened.writes(&[
        "::hglrt::as_nullable<::hgraph::UnNamedTSB<",
        "::hglrt::as_nullable<::hgraph::NativeTSB<",
    ]);
}
