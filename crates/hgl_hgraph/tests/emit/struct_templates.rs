//! The C++ template of a generic struct: a type pack (GEN-10) and what it
//! works out from a value parameter (TYPE-10); and an instance whose value
//! parameter is a struct (GEN-2).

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
/// parameter from either a nullable declaration or its payload type.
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
/// on past its parent's own pack, or one indexed by a generic value or nested
/// inside a type argument (`Ts[key]`, `Box<tuple<...Ts>>`) is still reported,
/// and none is held as a temporal bundle.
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
            "struct Pick<const key: i64, ...Ts> { value: Ts[key] }\n",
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
            format!("m.hgl:3:8 {kind}"),
            format!("m.hgl:6:8 {kind}"),
            // `Split`, whose pack can give `Ended` its `T`.
            "m.hgl:12:35 the hgraph target does not write the type `_` yet".to_string(),
            format!("m.hgl:15:8 {kind}"),
        ]
    );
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
                "test t {\n",
                "    assert !three(null)\n",
                "    assert !four(null)\n",
                "    assert beside(delta<Beside<rolling_window<i64, 3>>>(value: 1)) == 1\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text_of = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .expect("generated file")
            .text
    };
    let types = text_of("modules/type-m.h");
    for field in [
        "::hglrt::held_t<::hglrt::member_t<0, Ts_p_...>> first_hgl;",
        "::hglrt::delta_t<::hglrt::member_t<1, Ts_p_...>> change_hgl;",
        "::hglrt::held_t<T_p_> value_hgl;",
    ] {
        assert!(types.contains(field), "no `{field}` in\n{types}");
    }
    let unit = text_of("modules/mod-m.cpp");
    let argument = "Changes_hgl<::hgraph::Int, ::hglrt::windowed<::hglrt::list<::hgraph::Float>, ::hgraph::Float, ::hglrt::type_tag{";
    assert!(unit.contains(argument), "no `{argument}` in\n{unit}");
    // TYPE-3: the bounds tell one window from another.
    for window in ["rolling_window<f64, 3>", "rolling_window<f64, 4>"] {
        let spelling = format!("\"{window}\"}}>");
        assert!(unit.contains(&spelling), "no `{spelling}` in\n{unit}");
    }
    assert!(
        unit.contains(
            "d_::Beside_hgl<::hglrt::windowed<::hglrt::list<::hgraph::Int>, ::hgraph::Int,"
        ),
        "{unit}"
    );
}

/// TYPE-11, TYPE-16: a window is declined where the template does not say the
/// field: a parameter inside another type, and an arrival that changes by its
/// parts, whose own delta the template has no form for. A struct given one is
/// no temporal value.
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
            "m.hgl:8:15 the hgraph target does not write the type `Slot<rolling_window<set<i64>, 3>>?` yet",
            "m.hgl:10:4 the hgraph target does not write a temporal value of `Slot<rolling_window<i64, 3>>` yet",
        ]
    );
}
