//! The C++ template of a generic struct: a type pack (GEN-10) and what it
//! works out from a value parameter (TYPE-10); one whose value parameter is a
//! struct or has the type of another parameter (GEN-8, GEN-13a); and an
//! instance whose value parameter is a struct (GEN-2).

use super::{emit, emit_with, module};

/// GEN-8, TYPE-14. Even the untaken branch must resolve the overload
/// for an optional integer when the argument is a constant null.
#[test]
fn a_null_parameter_keeps_its_type_at_a_payload_read() {
    for argument in ["null", "settings.width", "pair[0]", "items[0]"] {
        let unit = module(&format!(
            "module m
struct Settings {{ width: i64? }}
const settings: Settings = Settings(width: null)
const pair: tuple<i64?, i64> = (null, 1)
const items: list<i64?> = [null, 1]
const fn counted<const n: i64?>() -> i64 => if n != null {{ n }} else {{ 0 }}
test t {{ assert counted<{argument}>() == 0 }}
"
        ));
        let read = concat!(
            "::hglrt::require_non_null<::hgraph::Int>(",
            "::std::optional<::hgraph::Int>{::std::nullopt},"
        );
        assert!(unit.contains(read), "{argument}: {unit}");
    }
}

/// TYPE-10, GEN-10 (#2459): a size worked out from a struct's own generic
/// value parameter is a constant expression of its C++ template. One whose
/// operands may be no `i64` is still reported.
#[test]
fn a_size_worked_out_from_a_struct_parameter_is_written() {
    let emitted = emit_with(
        &[(
            "demo.struct-sizes.hgl",
            concat!(
                "module demo.struct_sizes\n",
                "struct Box<const N: i64> { v: list<i64, N> }\n",
                "struct Sizes<const N: i64, const M: i64> {\n",
                "    a: list<i64, N + 1>\n",
                "    b: list<i64, (N - 7) % M>\n",
                "    c: Box<N // M>\n",
                "}\n",
                "test t {\n    let s: Sizes<8, 2>? = null\n    assert s == null\n}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-struct_sizes.h")
        .expect("generated file")
        .text;
    for written in [
        "::std::array<::hgraph::Int, (N_p_ + 1)>",
        "::std::array<::hgraph::Int, ::hglrt::mod__i64_i64((N_p_ - 7), M_p_)>",
        "Box_hgl<static_cast<::hgraph::Int>(::hglrt::floordiv__i64_i64(N_p_, M_p_))>",
    ] {
        assert!(types.contains(written), "{types}");
    }

    let refused = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Window<const D: duration> { x: i64 }\n",
            "struct Twice<const D: duration> { w: Window<D * 2> }\n",
            "test t { assert Twice<1s>(w: Window<2s>(x: 1)).w.x == 1 }\n",
        ),
    )]);
    assert_eq!(
        refused.reported.first().map(String::as_str),
        Some("m.hgl:3:35 the hgraph target does not write the type `Window<D * 2>` yet")
    );
}

/// GEN-13c, UNIT-13: equal struct values under different names give
/// one definition of the generic function.
#[test]
fn an_instance_of_a_named_constant_is_written() {
    let emitted = emit_with(
        &[(
            "demo.named.hgl",
            concat!(
                "module demo.named\n",
                "struct Settings { width: i64 }\n",
                "const settings: Settings = Settings(width: 3)\n",
                "const same: Settings = Settings(width: 3)\n",
                "const fn width<const s: Settings>() -> i64 => s.width\n",
                "test t { assert width<settings>() + width<settings>() == width<same>() * 2 }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let written = emitted.module_cpp("demo-named");
    let definitions = written.matches("namespace i_::width_hgl\n{").count();
    assert_eq!(definitions, 1, "{written}");
}

/// TYPE-14, GEN-8, UNIT-13: a named constant supplies a nullable value
/// parameter from either a nullable declaration or its payload type, and so
/// does an instance's own constant (#5630).
#[test]
fn named_constants_supply_nullable_generic_values() {
    let source = |given: &str| {
        format!(
            concat!(
                "module m\n",
                "struct Settings {{ width: i64 }}\n",
                "const fn three() -> i64 => 3\n",
                "const settings: Settings = Settings(width: 3)\n",
                "const maybe: Settings? = Settings(width: 4)\n",
                "const number: i64 = three()\n",
                "const perhaps: i64? = three()\n",
                "const fn present<const s: Settings?>() -> bool => s != null\n",
                "const fn counts<const n: i64?>() -> bool => n != null\n",
                "const fn relayed<const n: i64>() -> bool => counts<n>()\n",
                "test t {{ assert {given}() }}\n",
            ),
            given = given
        )
    };
    for given in [
        "present<maybe>",
        "counts<perhaps>",
        "present<settings>",
        "counts<number>",
        "relayed<number>",
    ] {
        let emitted = emit(&[("m.hgl", &source(given))]);
        assert_eq!(emitted.reported, Vec::<String>::new(), "{given}");
    }
}

/// GEN-10, TYPE-3: a struct with a type pack is a C++ class template over a
/// parameter pack, which a tuple field expands, and its concrete application
/// names the pack's types in order (#1689), after the arguments of every other
/// parameter, one declared after the pack among them (#2368). Such a struct
/// has parents and is one, and passes its pack on inside a parent's own
/// (TYPE-3, TYPE-4). A second pack, one a layout query goes with, one passed
/// on past its parent's own pack, or one nested inside a type argument
/// (`Box<tuple<...Ts>>`) is still reported.
#[test]
fn a_struct_with_a_type_pack_is_written() {
    let emitted = emit_with(
        &[(
            "demo.pack-struct.hgl",
            r#"module demo.pack_struct

struct Row<...Ts> { cells: tuple<str, ...Ts> }

# GEN-10c: a field takes the entire pack in two fixed slots.
struct Bounds<A, B> {
    low: A
    high: B
}
struct Span<...Ts> { bounds: Bounds<...Ts> }

struct Mixed<T, ...Ts> {
    head: T
    cells: tuple<T, ...Ts>
}

struct Front<...Ts, T> { cells: tuple<T, ...Ts> }

abstract struct Open<...Ts, T> {
    cells: tuple<...Ts>
    last: T
}

struct Sub : Open<i64, str, f64> { }

struct Forwarding<...Us> : Open<...Us, f64> { }

const fn open(sub: Sub) -> Open<i64, str, f64> => sub

test inherited {
    let sub = Sub(cells: (1, "a"), last: 0.5)
    assert open(sub).last == 0.5
    let forwarding = Forwarding<i64, str>(cells: (1, "a"), last: 0.5)
    assert forwarding.cells[1] == "a"
}

test concrete {
    let pending: Span<i64, str>? = null
    assert pending == null
    let row = Row<str, i64>(cells: ("minor;", "GBP", 250))
    assert row.cells[2] == 250
    let mixed = Mixed<str, i64>(head: "h", cells: ("x", 1))
    assert mixed.cells[1] == 1
    let front = Front<i64, bool, str>(cells: ("x", 1, true))
    assert front.cells[1] == 1
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let text_of = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .expect("generated file")
            .text
    };
    let types = text_of("modules/type-demo-pack_struct.h");
    assert!(
        types.contains("template <class... Ts_p_>\nstruct Row_hgl\n{"),
        "{types}"
    );
    assert!(
        types.contains("Bounds_hgl<Ts_p_...> bounds_hgl;"),
        "{types}"
    );
    assert!(types.contains("::std::tuple<::hgraph::Str, Ts_p_...> cells_hgl;"));
    assert!(types.contains("template <class T_p_, class... Ts_p_>\nstruct Mixed_hgl\n{"));
    // The delta's property holds each position's delta, as the pack does.
    assert!(types.contains(
        "::std::optional<::hglrt::tuple_delta_t<::std::tuple<::hgraph::Str, ::hglrt::held_t<Ts_p_>...>, ::hgraph::Str, ::hglrt::delta_t<Ts_p_>...>>"
    ), "{types}");
    let module = text_of("modules/mod-demo-pack_struct.cpp");
    // EXPR-7, GEN-10: the two expanded cells follow Row's fixed cell.
    assert!(
        module.contains("::hglrt::tuple_position<2>((row_hgl).cells_hgl)"),
        "{module}"
    );
    assert!(
        module.contains("Row_hgl<::hgraph::Str, ::hgraph::Int>"),
        "{module}"
    );
    assert!(module.contains("Mixed_hgl<::hgraph::Str, ::hgraph::Int>"));
    // A parent and an abstract struct's class are written in that order too.
    assert!(types.contains("template <class T_p_, class... Ts_p_>\nclass Open_hgl\n{"));
    assert!(types.contains("Open_hgl<::hgraph::Float, ::hgraph::Int, ::hgraph::Str>"));
    assert!(types.contains("Open_hgl<::hgraph::Float, Us_p_...>"));
    // C++ takes the pack last; the schema and the name keep HGL's order.
    assert!(types.contains("template <class T_p_, class... Ts_p_>\nstruct Front_hgl\n{"));
    assert!(module.contains("Front_hgl<::hgraph::Str, ::hgraph::Int, ::hgraph::Bool>"));
    assert!(types.contains(
        "\"Front\", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<Ts_p_>..., ::hglrt::bundle_value<T_p_>>"
    ), "{types}");
    assert!(types.contains("applied_struct_name<Ts_p_..., T_p_>(\"demo.pack_struct::Front\")"));

    let refused = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Two<...Ts, ...Us> { cells: tuple<...Ts> }\n",
            "struct Token<const K: Type> { n: i64 }\n",
            "const fn empty<T>() -> list<T> => []\n",
            "struct Queried<T, ...Ts> {\n",
            "    element: T\n",
            "    token: Token<type(empty<T>())>\n",
            "    cells: tuple<...Ts>\n",
            "}\n",
            "abstract struct Open<...Ts> { cells: tuple<...Ts> }\n",
            "abstract struct Ended<...Ts, T> { last: T }\n",
            "struct Split<...Ts> : Ended<...Ts> { cells: tuple<...Ts> }\n",
            "struct Box<T> { value: T }\n",
            "struct Wrapped<...Ts> { inner: Box<tuple<...Ts>> }\n",
            "struct Tagged<...Ts> requires each T in types(Ts) { T == i64 } { value: i64 }\n",
            "fn tagged(value: Tagged<i64>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
        ),
    )]);
    let kind = "the hgraph target does not write a generic parameter of this kind of a struct yet";
    assert_eq!(
        refused.reported,
        [
            format!("m.hgl:2:8 {kind}"),
            format!("m.hgl:5:8 {kind}"),
            // `Split`, whose pack can give `Ended` its `T`.
            "m.hgl:11:35 the hgraph target does not write the type `_` yet".to_string(),
            format!("m.hgl:14:8 {kind}"),
        ]
    );
}

/// GEN-10, GEN-17, TYPE-9, TYPE-14 (#5956, #5988, #6026): a struct with a
/// generic value beside a type pack indexes the pack by that value and
/// forwards the pack to another struct, with a nominal bundle schema. `Given`
/// omits on bare `null`, while `Own` holds a nullable struct with an atomic
/// list field and takes `[null]`.
#[test]
fn a_value_and_pack_struct_supports_omission_and_nullable_atomic_list() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Nth<const k: i64, ...Us> { value: Us[k] }\n",
                "struct Led<const k: i64, ...Us> { inner: Nth<k, atomic<list<i64>>, ...Us> }\n",
                "struct Own<T> { held: Led<0, T> }\n",
                "struct Given<T> { held: Led<1, T> }\n",
                "fn own_is_null(xs: Own<atomic<list<i64>>>?) -> bool { when { return xs == null } }\n",
                "fn given_arrives(xs: Given<atomic<list<i64>>>?) -> bool { when { return valid(xs) } }\n",
                "test own_null {\n",
                "    assert eval own_is_null(xs: [null]) == [true]\n",
                "}\n",
                "test given_omitted {\n",
                "    assert eval given_arrives(xs: null) == []\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    emitted.writes(&[
        "::hglrt::member_t<k_p_, Us_p_...> value_hgl;",
        "::hglrt::nominal_struct_name<\"Nth\", ::hglrt::value_arg<k_p_>, ::hglrt::pack_arg_slot<Us_p_>...>",
        "::hgraph::BundleArguments<::hglrt::bundle_value<Us_p_>...>",
        "Nth_hgl<k_p_, ::hglrt::list<::hgraph::Int>, Us_p_...> inner_hgl;",
        "::hglrt::nominal_struct_name<\"Led\", ::hglrt::value_arg<k_p_>, ::hglrt::pack_arg_slot<Us_p_>...>",
        "::hgraph::NominalTSB<::hglrt::parted<::hglrt::applied_t<::hgl::m_hgl::m_::Own_hgl<::hglrt::list<::hgraph::Int>>,",
        "::hgraph::NominalTSB<::hglrt::parted<::hglrt::applied_t<::hgl::m_hgl::m_::Given_hgl<::hglrt::list<::hgraph::Int>>,",
        "::hglrt::null_or<",
        "::hglrt::never<",
        "::hglrt::testing::Dense<::std::optional<::hgl::m_hgl::m_::Own_hgl<::hglrt::list<::hgraph::Int>>>, ::hglrt::nullable_delta<",
    ]);
}

/// GEN-1a, GEN-17, TYPE-16 (#5241): a window given to a struct that has the
/// parameter under `delta` keeps its bounds in the template argument, with the
/// samples and the arrival. A member of the pack is named by its index.
#[test]
fn a_window_under_delta_keeps_its_identity_and_arrival() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const FIRST: i64 = 0\n",
                "const SECOND: i64 = 1\n",
                "struct Changes<...Ts> {\n",
                "    first: Ts[FIRST]\n",
                "    change: delta<Ts[SECOND]>\n",
                "}\n",
                "struct Beside<T> {\n",
                "    value: T\n",
                "    change: delta<T>\n",
                "}\n",
                "const fn three(x: Changes<i64, rolling_window<f64, 3>>?) -> bool => x != null\n",
                "const fn four(x: Changes<i64, rolling_window<f64, 4>>?) -> bool => x != null\n",
                "const fn beside(x: delta<Beside<rolling_window<i64, 3>>>) -> i64? => x.value\n",
                "const fn sets(x: delta<Beside<rolling_window<set<i64>, 3>>>) -> set<i64>? => x.value\n",
                "test t {\n",
                "    assert sets(delta<Beside<rolling_window<set<i64>, 3>>>(value: {1,})) == {1,}\n",
                "    assert !three(null)\n",
                "    assert !four(null)\n",
                "    assert beside(delta<Beside<rolling_window<i64, 3>>>(value: 1)) == 1\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted.writes(&[
        "::hglrt::held_t<::hglrt::member_t<0, Ts_p_...>> first_hgl;",
        "::hglrt::delta_t<::hglrt::member_t<1, Ts_p_...>> change_hgl;",
        "::hglrt::held_t<T_p_> value_hgl;",
        "::std::optional<::hglrt::delta_t<::hglrt::delta_t<T_p_>>> change_hgl",
    ]);
    let unit = emitted.module_cpp("m");
    for part in [
        "Changes_hgl<::hgraph::Int, ::hglrt::windowed<::hglrt::list<::hgraph::Float>, ::hgraph::Float, ::hglrt::type_tag{",
        // TYPE-3: the bounds tell one window from another.
        "\"rolling_window<f64, 3>\"}>",
        "\"rolling_window<f64, 4>\"}>",
        "d_::Beside_hgl<::hglrt::windowed<::hglrt::list<::hgraph::Int>, ::hgraph::Int,",
        // TYPE-11: a set arrives whole.
        "Beside_hgl<::hglrt::windowed<::hglrt::list<::hglrt::set<::hgraph::Int>>, ::hglrt::set<::hgraph::Int>,",
    ] {
        assert!(unit.contains(part), "no `{part}` in\n{unit}");
    }
}

/// TYPE-11, TYPE-16: a window is declined where the template does not say the
/// field, with the parameter inside another type. A struct given one is no
/// temporal value.
#[test]
fn a_window_the_template_does_not_say_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Slot<T> { change: delta<T> }\n",
            "struct Listed<T> {\n",
            "    change: delta<T>\n",
            "    nested: delta<list<T>>\n",
            "}\n",
            "const fn listed(x: Listed<rolling_window<i64, 3>>?) -> bool => x != null\n",
            "const fn sets(x: Slot<rolling_window<set<i64>, 3>>?) -> bool => x != null\n",
            "const fn slot(x: Slot<rolling_window<i64, 3>>?) -> bool => x != null\n",
            "fn published(x: i64) -> Slot<rolling_window<i64, 3>> { when { } }\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:7:17 the hgraph target does not write the type `Listed<rolling_window<i64, 3>>?` yet",
            "m.hgl:10:4 the hgraph target does not write a temporal value of `Slot<rolling_window<i64, 3>>` yet",
        ]
    );
}

/// GEN-8, GEN-13, UNIT-13 (#5353): a struct given to a struct's value
/// parameter is a tag of its type and fields. A constant's name and the fields
/// written out give one C++ type, another value gives another, and a template
/// passes its own on.
#[test]
fn a_struct_value_names_one_type_however_it_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Pair {\n    a: i64\n    b: f64\n}\n",
                "struct Kept<const s: Pair> { q: i64 }\n",
                "struct Maybe<const s: Pair?> { q: i64 }\n",
                "struct Around<const s: Pair> { inner: Kept<s> }\n",
                "const C: Pair = Pair(a: 1, b: 2.0)\n",
                "const fn named(x: Kept<C>) -> Kept<Pair(a: 1, b: 2.0)> => x\n",
                "test t {\n",
                "    assert named(Kept<C>(q: 3)).q == 3\n",
                "    assert Kept<Pair(a: 2, b: 2.0)>(q: 4).q == 4\n",
                "    assert Maybe<null>(q: 5).q == 5\n",
                "    assert Around<C>(inner: Kept<C>(q: 6)).inner.q == 6\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted.writes(&[
        "template <auto s_p_>\nstruct Kept_hgl",
        "template <auto s_p_>\nstruct Maybe_hgl",
        "Kept_hgl<s_p_> inner_hgl;",
        "Kept_hgl<::hglrt::type_tag{\"m::Pair(a: 2, b: 2.0)\", \"Pair(a: 2, b: 2.0)\"}>",
        "Maybe_hgl<::hglrt::type_tag{\"null\", \"null\"}>",
    ]);
    // Each place that names the type of `C` has the tag of its fields.
    let tag = "Kept_hgl<::hglrt::type_tag{\"m::Pair(a: 1, b: 2.0)\", \"Pair(a: 1, b: 2.0)\"}>";
    let unit = emitted.module_cpp("m");
    assert!(unit.matches(tag).count() > 1, "{unit}");
    assert!(!unit.contains("type_tag{\"m::C\""), "{unit}");
}

/// UNIT-13, TYPE-3, TYPE-14 (#5962): so it is for a nullable parameter, for a
/// constant declared nullable, and for one that a field of another holds.
#[test]
fn a_nullable_struct_value_names_one_type_however_it_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Pair {\n    a: i64\n    b: f64\n}\n",
                "struct Maybe<const s: Pair?> { q: i64 }\n",
                "struct Hold { p: Pair? = C }\n",
                "struct Held<const h: Hold> { q: i64 }\n",
                "const C: Pair = Pair(a: 1, b: 2.0)\n",
                "const A: Pair? = C\n",
                "const H: Hold = Hold()\n",
                "const fn plain(x: Maybe<C>) -> Maybe<Pair(a: 1, b: 2.0)> => x\n",
                "const fn nullable(x: Maybe<A>) -> Maybe<Pair(a: 1, b: 2.0)> => x\n",
                "const fn held(x: Held<H>) -> Held<Hold(p: Pair(a: 1, b: 2.0))> => x\n",
                "test t {\n",
                "    assert plain(Maybe<C>(q: 3)).q == 3\n",
                "    assert nullable(Maybe<A>(q: 3)).q == 3\n",
                "    assert held(Held<H>(q: 3)).q == 3\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted.writes(&[
        "Maybe_hgl<::hglrt::type_tag{\"m::Pair(a: 1, b: 2.0)\", \"Pair(a: 1, b: 2.0)\"}>",
    ]);
    let unit = emitted.module_cpp("m");
    for name in ["C", "A", "H"] {
        assert!(
            !unit.contains(&format!("type_tag{{\"m::{name}\"")),
            "{unit}"
        );
    }
}

/// UNIT-13, TYPE-3, GEN-8 (#5962): so it is for a list, a tuple, a set or a
/// dictionary of structs, and for an atomic field that can be null. Each is
/// one tag, whichever of its structs are named.
#[test]
fn a_collection_of_struct_values_names_one_type_however_it_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Pair {\n    a: i64\n    b: f64\n}\n",
                "struct Id { n: i64 }\n",
                "struct Whole { p: atomic<Pair>? }\n",
                "struct Listed<const s: list<Pair?>> { q: i64 }\n",
                "struct Paired<const s: tuple<Pair?, i64>> { q: i64 }\n",
                "struct Keyed<const s: dict<str, Pair>> { q: i64 }\n",
                "struct Bag<const s: set<Id>> { q: i64 }\n",
                "struct Kept<const s: Whole> { q: i64 }\n",
                "const C: Pair = Pair(a: 1, b: 2.0)\n",
                "const ONE: Id = Id(n: 1)\n",
                "const XS: list<Pair?> = [C, null]\n",
                "const PAIR: tuple<Pair?, i64> = (C, 1)\n",
                "const BOOK: dict<str, Pair> = {\"k\": C}\n",
                "const IDS: set<Id> = {ONE, Id(n: 2)}\n",
                "const fn listed(x: Listed<XS>) -> Listed<[Pair(a: 1, b: 2.0), null]> => x\n",
                "const fn paired(x: Paired<PAIR>) -> Paired<(Pair(a: 1, b: 2.0), 1)> => x\n",
                "const fn keyed(x: Keyed<BOOK>) -> Keyed<{\"k\": Pair(a: 1, b: 2.0)}> => x\n",
                "const fn bag(x: Bag<IDS>) -> Bag<{Id(n: 2), Id(n: 1)}> => x\n",
                "const fn kept(x: Kept<Whole(p: C)>) -> Kept<Whole(p: Pair(a: 1, b: 2.0))> => x\n",
                "test t {\n",
                "    assert listed(Listed<[C, null]>(q: 3)).q == 3\n",
                "    assert paired(Paired<(C, 1)>(q: 3)).q == 3\n",
                "    assert keyed(Keyed<{\"k\": C}>(q: 3)).q == 3\n",
                "    assert bag(Bag<{Id(n: 1), Id(n: 2)}>(q: 3)).q == 3\n",
                "    assert kept(Kept<Whole(p: C)>(q: 3)).q == 3\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted.writes(&[
        "template <auto s_p_>\nstruct Listed_hgl",
        "Listed_hgl<::hglrt::type_tag{\"[m::Pair(a: 1, b: 2.0), null]\", \"[Pair(a: 1, b: 2.0), null]\"}>",
    ]);
    let unit = emitted.module_cpp("m");
    for name in ["Listed", "Paired", "Keyed", "Bag", "Kept"] {
        let tags: std::collections::BTreeSet<_> = unit
            .split(&format!("{name}_hgl<::hglrt::type_tag{{"))
            .skip(1)
            .filter_map(|rest| rest.split("\"}>").next())
            .collect();
        assert_eq!(tags.len(), 1, "{name}: {tags:?}");
    }
}

/// GEN-2, GEN-13a, EXPR-5 (#5835): a value whose type is another parameter is
/// taken as it comes, so the argument has that type: the `1` of a `Rated<f64,
/// 1>` is `1.0`. A literal in a template that leaves the type open is reported.
#[test]
fn a_value_typed_by_another_parameter_has_the_type_it_is_given() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Rated<T, const rate: T> { lots: T }\n",
                "struct Around<T, const rate: T> { inner: Rated<T, rate> }\n",
                "operator rated<N>(lots: f64) -> Rated<f64, N>\n",
                "impl const fn rated<N>(lots: f64) -> Rated<f64, N> => Rated<f64, N>(lots: lots)\n",
                "test t {\n",
                "    assert rated<1>(2.5) == Rated<f64, 1.0>(lots: 2.5)\n",
                "    assert Rated<f64, 1>(lots: 2.5).lots == 2.5\n",
                "    assert Rated<i64, 1>(lots: 2).lots == 2\n",
                "    assert Around<str, \"x\">(inner: Rated<str, \"x\">(lots: \"y\")).inner.lots == \"y\"\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted.writes(&[
        "template <class T_p_, auto rate_p_>\nstruct Rated_hgl",
        "Rated_hgl<T_p_, rate_p_> inner_hgl;",
        "Rated_hgl<::hgraph::Float, (1.0)>",
        "Rated_hgl<::hgraph::Int, static_cast<::hgraph::Int>(1)>",
        "Rated_hgl<::hgraph::Str, ::hglrt::type_tag{\"\\\"x\\\"\", \"\\\"x\\\"\"}>",
    ]);
    let unit = emitted.module_cpp("m");
    assert!(
        !unit.contains("Rated_hgl<::hgraph::Float, static_cast<::hgraph::Int>"),
        "{unit}"
    );

    let refused = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Rated<T, const rate: T> { lots: T }\n",
            "struct One<T> requires T in {i64, f64} { inner: Rated<T, 1> }\n",
            "test t { assert One<i64>(inner: Rated<i64, 1>(lots: 2)).inner.lots == 2 }\n",
        ),
    )]);
    assert_eq!(
        refused.reported.first().map(String::as_str),
        Some("m.hgl:3:42 the hgraph target does not write the type `Rated<T, 1>` yet")
    );
}
