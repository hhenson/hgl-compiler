//! The hgraph target against value-code `any`, `any?`, and `delta<any?>`
//! emissions and refusals (TYPE-1, TYPE-8, TYPE-14, TYPE-16; #1296).

use hgl_diagnostics::{Diagnostics, Severity};
use hgl_hgraph::{CALLABLE_LIMITS, transpile_for};

use super::{emit_with, read_program};

/// What the target refuses of the module `text`, when the analyser has
/// rejected nothing in it but a `null` given to an `any` (TYPE-14). A
/// driver stops at that error; the target's own check is tested past it.
fn refused_past_null_errors(text: &str) -> Vec<String> {
    let (_, program, diagnostics) = read_program(
        [("m.hgl", text)]
            .into_iter()
            .chain(hgl_analyser::CORE_FILES),
    );
    for diagnostic in diagnostics.as_slice() {
        assert!(
            diagnostic.severity != Severity::Error
                || diagnostic.message == "`null` is no value of `any`: write `any?`",
            "{diagnostic:?}"
        );
    }
    let mut reported = Diagnostics::new();
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut reported,
    );
    transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut reported,
    );
    reported
        .as_slice()
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect()
}

/// TYPE-8, TYPE-14 (#1296): value-code `any` and `any?` emit as
/// `::hglrt::any` (passed by reference, not by value) and
/// `::std::optional<::hglrt::any>`, with explicit boxing for non-`any`
/// operands of `==` / `!=` and source-order holding when both may fail.
#[test]
fn any_and_nullable_any_emit_in_value_code() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Holder {\n",
                "    v: any\n",
                "    o: any? = null\n",
                "}\n",
                "const fn k_eq(p: any) -> bool => p == p\n",
                "const fn k_lit(p: any) -> bool => p == 1\n",
                "const fn k_rev(p: any) -> bool => 1 != p\n",
                "const fn k_opt(p: any? = null) -> bool => p == null\n",
                "const fn k_local() -> any? {\n",
                "    let x: any? = 1\n",
                "    return x\n",
                "}\n",
                "const fn k_ordered(items: list<i64>, a: any) -> bool => items[0] == a && a == items[1]\n",
                "const fn k_both_fail(items: list<i64>) -> bool {\n",
                "    let a: any = items[0]\n",
                "    return a == items[1]\n",
                "}\n",
                "const fn first_any(items: list<i64>) -> any => items[0]\n",
                "const fn k_two_fail(items: list<i64>) -> bool => first_any(items) == items[1]\n",
                "test t {\n",
                "    assert k_eq(1) == true\n",
                "    assert k_opt() == true\n",
                "    assert k_local() != null\n",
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
        unit.contains("::hgraph::Bool k_eq_hgl([[maybe_unused]] const ::hglrt::any& p_hgl)")
            && unit.contains("return (p_hgl == p_hgl);"),
        "expected k_eq to pass any by const ref and compare directly:\n{unit}"
    );
    assert!(
        unit.contains("return (p_hgl == ::hglrt::any(1));")
            && unit.contains("return (::hglrt::any(1) != p_hgl);"),
        "expected mixed any/value comparisons to box the non-any side:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::any a_hgl = ::hglrt::item(items_hgl, 0);"),
        "expected boxing a referenced element into `any` to bind by value:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::any left_00_ = ::hgl::m_hgl::m_::first_any_hgl(items_hgl);")
            && unit.contains(
                "const ::hglrt::any right_01_ = ::hglrt::any(::hglrt::item(items_hgl, 1));"
            ),
        "expected both-failing any equality to hold operands in source order:\n{unit}"
    );
    assert!(
        unit.contains(
            "::hgraph::Bool k_opt_hgl([[maybe_unused]] const ::std::optional<::hglrt::any>& p_hgl)"
        ) && unit.contains("return (!p_hgl.has_value());")
            && unit.contains("const ::std::optional<::hglrt::any> x_hgl = 1;"),
        "expected any? parameter, null check and local initializer:\n{unit}"
    );
}

/// TYPE-8, TYPE-14, NUM-2 (#1296): temporal `any` forms stay refused, and a
/// node taking `const p: any` wraps its configuration in `configured<any>`
/// without interning across hidden `f64` zero signs.
#[test]
fn temporal_any_stays_refused_and_any_config_is_configured_and_unique() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn temporal_any(x: any) -> any => x\n",
                "fn temporal_opt(x: any?) -> any? => x\n",
                "fn takes_config(const p: any, x: i64) -> i64 {\n",
                "    when { return x }\n",
                "}\n",
                "fn wire(x: i64) -> i64 => takes_config(0.0, x)\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `any`")),
        "{:?}",
        emitted.reported
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `any?`")),
        "{:?}",
        emitted.reported
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::configured<::hglrt::any>"),
        "expected const p: any to use hglrt::configured:\n{unit}"
    );
    assert!(
        unit.contains("wire_unique_") || unit.contains("unique"),
        "expected const p: any node wiring to disable interning for hidden f64 zero signs:\n{unit}"
    );
}

/// TYPE-8, TYPE-14, EXPR-2 (#1296): unsupported `any` / `any?` conversions are
/// refused before emitting C++, and non-empty `set<any>` / `dict<any, _>`
/// literals count as possibly failing so EXPR-2 evaluates them before a later
/// failing operand.
#[test]
fn unsupported_any_conversions_refuse_and_keyed_literals_order_failures() {
    let reported = refused_past_null_errors(concat!(
        "module m\n",
        "struct Holder {\n",
        "    v: any\n",
        "}\n",
        "const BAD_CONST: any = null\n",
        "const fn take_any(p: any) -> bool => p == p\n",
        "const fn take_i64(p: i64) -> i64 => p\n",
        "const fn opt_to_any(p: any?) -> any => p\n",
        "const fn any_to_i64(p: any) -> i64 => p\n",
        "const fn opt_i64_to_any(p: i64?) -> any => p\n",
        "const fn null_local() -> i64 {\n",
        "    let x: any = null\n",
        "    return 0\n",
        "}\n",
        "const fn bad_holder(p: any?) -> Holder => Holder(v: null)\n",
        "const fn bad_holder_opt(p: any?) -> Holder => Holder(v: p)\n",
        "const fn bad_list() -> list<any> => [null]\n",
        "const fn bad_dict(p: str) -> dict<str, any> => [p: null]\n",
        "const fn bad_call_any(p: any?) -> bool => take_any(p)\n",
        "const fn bad_call_i64(p: any) -> i64 => take_i64(p)\n",
        "const fn bad_if(c: bool) -> any => if c { 1 } else { null }\n",
        "const fn bad_ok(p: any?) -> result<any, error> => ok(p)\n",
        "const fn bad_dict_read(d: dict<any, i64>, p: any?) -> i64 => d[p]\n",
        "const fn bad_dict_null(d: dict<any, i64>) -> i64 => d[null]\n",
        "const fn bad_assign(p: any?) -> i64 {\n",
        "    var x: any = 1\n",
        "    x = p\n",
        "    return 0\n",
        "}\n",
    ));
    for (needle, count) in [
        ("a conversion from `any?` to `any`", 6),
        ("a conversion from `any` to `i64`", 2),
        ("a conversion from `i64?` to `any`", 1),
        ("a conversion from `null` to `any`", 6),
    ] {
        let actual = reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            reported
        );
    }

    let ordered = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn take_set(s: set<any>, n: i64) -> i64 => n\n",
                "const fn take_dict(d: dict<any, i64>, n: i64) -> i64 => n\n",
                "const fn set_before_div(p: any) -> i64 => take_set([p], 1 // 0)\n",
                "const fn dict_before_div(p: any) -> i64 => take_dict([p: 1], 1 // 0)\n",
                "const fn set_before_index(p: any, items: list<any>) -> bool => {p,} == items[5]\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ordered.reported, Vec::<String>::new());
    let unit = &ordered
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("argument_00_")
            && unit.contains("argument_01_")
            && unit.contains("left_00_")
            && unit.contains("right_01_"),
        "expected EXPR-2 ordered argument evaluation when set/dict literals may fail:\n{unit}"
    );
}

/// TYPE-1, TYPE-8, TYPE-14, TYPE-16g.3, EXPR-7, EXPR-17, CTRL-10, ERR-2, ERR-4,
/// UNIT-8 (#1296 round 2): remaining unboxed/optional `any` positions refuse,
/// `delta<any?>` admits `any` and disambiguates construction, and abstract
/// structs emit `abstract_fields`.
#[test]
fn round_two_any_positions_delta_and_abstract_fields() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Link {\n",
                "    tail: Link? = null\n",
                "}\n",
                "const NONE_I64: i64? = null\n",
                "const fn with_opt_default(x: any = NONE_I64) -> bool => x == x\n",
                "const fn calls_bad_default() -> bool => with_opt_default()\n",
                "const fn bad_comp(xs: list<any?>) -> list<any> => [for x in xs: x]\n",
                "const fn bad_err(x: any) -> result<i64, str> => err(x)\n",
                "const fn bad_error_msg(x: any) -> error => error(message: x)\n",
                "const fn bad_error_code(x: any) -> error => error(message: \"m\", code: x)\n",
                "const fn bad_if_expr(p: any) -> i64 => if p { 1 } else { 0 }\n",
                "const fn bad_if_stmt(p: any) -> i64 {\n",
                "    if p { return 1 }\n",
                "    return 0\n",
                "}\n",
                "const fn bad_else_if(c: bool, p: any) -> i64 {\n",
                "    if c { return 1 } else if p { return 2 }\n",
                "    return 0\n",
                "}\n",
                "const fn bad_while(p: any) -> i64 {\n",
                "    while p { return 1 }\n",
                "    return 0\n",
                "}\n",
                "const fn bad_index_read(xs: list<i64>, p: any) -> i64 => xs[p]\n",
                "const fn bad_index_place(p: any) -> i64 {\n",
                "    var xs: list<i64> = [1]\n",
                "    xs[p] = 2\n",
                "    return xs[0]\n",
                "}\n",
                "const fn lift_link(p: Link?) -> any? => p\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `i64?` to `any`", 1),
        ("a conversion from `any?` to `any`", 1),
        ("a conversion from `any` to `str`", 2),
        ("a conversion from `any` to `str?`", 1),
        ("a conversion from `any` to `bool`", 4),
        ("a conversion from `any` to `i64`", 2),
        ("a conversion from `Link?` to `any?`", 1),
    ] {
        let actual = emitted
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            emitted.reported
        );
    }

    let ok = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "abstract struct Quote {\n",
                "    price: f64\n",
                "}\n",
                "struct Bid : Quote {}\n",
                "const fn publish(p: any) -> delta<any?> => p\n",
                "const fn publish_lit() -> delta<any?> => delta<any?>(value: 1)\n",
                "const fn publish_null() -> delta<any?> => delta<any?>(value: null)\n",
                "const fn publish_opt(p: any?) -> delta<any?> => delta<any?>(value: p)\n",
                "const fn empty_quotes(xs: list<Quote>) -> set<any> => [xs]\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ok.reported, Vec::<String>::new());
    let unit = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let types = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .unwrap()
        .text;
    assert!(
        unit.contains("return p_hgl;")
            && unit.contains("::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>{::hglrt::any(1)}")
            && unit.contains(
                "::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>::of(::std::optional<::hglrt::any>{})"
            )
            && unit.contains(
                "::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>::of(::std::optional<::hglrt::any>(p_hgl))"
            ),
        "expected unambiguous delta<any?> emission:\n{unit}"
    );
    assert!(
        types.contains("struct hglrt::abstract_fields<::hgl::m_hgl::m_::Quote_hgl>")
            && types.contains("using types = ::std::tuple<::hgraph::Float>;"),
        "expected abstract_fields trait for Quote:\n{types}"
    );
}

/// TYPE-14, TYPE-16, TYPE-16g.3, EXPR-6, EXPR-16, EXPR-17, OPS-5, TST-4
/// (#1296 round 3): implicit non-`any` into `delta<any?>`, `any` in non-`any`
/// delta properties, Boolean operators/`assert`, and range bounds refuse
/// before emitting C++.
#[test]
fn round_three_any_delta_boolean_and_range_guards() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Row {\n",
                "    x: i64\n",
                "}\n",
                "const fn implicit_i64_to_delta_opt(p: i64) -> delta<any?> => p\n",
                "const fn any_in_i64_delta(p: any) -> delta<i64?> => delta<i64?>(value: p)\n",
                "const fn any_in_struct_delta(p: any) -> delta<Row> => delta<Row>(x: p)\n",
                "const fn bad_not(p: any) -> i64 => if !p { 1 } else { 0 }\n",
                "const fn bad_and(p: any) -> bool => p && true\n",
                "const fn bad_or(p: any) -> bool => false || p\n",
                "const fn bad_range_upper(n: any) -> list<i64> => [for i in 0..<n: i]\n",
                "const fn bad_range_lower(n: any) -> list<i64> => [for i in n..<5: i]\n",
                "test bad_assert {\n",
                "    let p: any = true\n",
                "    assert p\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `i64` to `delta<any?>`", 1),
        ("a conversion from `any` to `i64?`", 2),
        ("a conversion from `any` to `bool`", 4),
        ("a conversion from `any` to `i64`", 2),
    ] {
        let actual = emitted
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            emitted.reported
        );
    }
}

/// TYPE-14, TYPE-16c, TYPE-16g.3, TYPE-18, EXPR-6, OPS-5 (#1296 rounds 4-5):
/// `hgl_analyser` keeps `any?` on `delta<any?>.value` and on `any` fields of
/// struct deltas, so `type(...)` reports `"any?"`, `== null` checks
/// `.has_value()`, and `!` / `-> i64` / `-> any` refuse. Optional
/// `delta<any?>?` refuses implicit non-`any` values while admitting `any`.
#[test]
fn round_four_optional_any_delta_and_null_reads() {
    let analyser_rejected = [
        "const fn neg(d: delta<any?>) -> bool => !d.value\n",
        "const fn n(d: delta<any?>) -> i64 => d.value\n",
        "struct Row { x: any }\nconst fn neg_row(d: delta<Row>) -> bool => !d.x\n",
        "struct Row { x: any }\nconst fn n_row(d: delta<Row>) -> i64 => d.x\n",
    ];
    for snippet in analyser_rejected {
        let source = format!("module m\n{snippet}");
        let (_, _, diagnostics) = read_program(
            [("m.hgl", source.as_str())]
                .into_iter()
                .chain(hgl_analyser::CORE_FILES),
        );
        if diagnostics.has_errors() {
            continue;
        }
        let emitted = emit_with(
            &[("m.hgl", source.as_str())],
            &hgl_hgraph::runtime::provides,
        );
        assert!(
            emitted.reported.iter().any(|message| {
                message.contains("a conversion from `any` to ")
                    || message.contains("a conversion from `any?` to ")
            }),
            "expected analyser or hgraph to reject `{snippet}`, got {:?}",
            emitted.reported
        );
    }

    let refused = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct OptRow {\n",
                "    x: any?\n",
                "}\n",
                "struct Row {\n",
                "    x: any\n",
                "}\n",
                "const fn bad_row_i64(p: i64) -> delta<OptRow> => delta<OptRow>(x: p)\n",
                "const fn bad_opt_delta_i64(p: i64) -> delta<any?>? => p\n",
                "const fn bad_opt_delta_any_opt(p: any?) -> delta<any?>? => p\n",
                "const fn bad_unbox_delta_value(d: delta<any?>) -> any => d.value\n",
                "const fn bad_unbox_row_delta(d: delta<Row>) -> any => d.x\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `i64` to `delta<any?>?`", 2),
        ("a conversion from `any?` to `delta<any?>?`", 1),
        ("a conversion from `any?` to `any`", 2),
    ] {
        let actual = refused
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            refused.reported
        );
    }

    let ok = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct OptRow {\n",
                "    x: any?\n",
                "}\n",
                "struct Row {\n",
                "    x: any\n",
                "}\n",
                "const fn any_in_opt_row(p: any) -> delta<OptRow> => delta<OptRow>(x: p)\n",
                "const fn null_in_opt_row() -> delta<OptRow> => delta<OptRow>(x: null)\n",
                "const fn any_in_opt_delta(p: any) -> delta<any?>? => p\n",
                "const fn missing_value(d: delta<any?>) -> bool => d.value == null\n",
                "const fn present_value(d: delta<any?>) -> bool => d.value != null\n",
                "const fn missing_row_field(d: delta<Row>) -> bool => d.x == null\n",
                "const fn read_delta_value(d: delta<any?>) -> any? => d.value\n",
                "const fn tag_value(d: delta<any?>) -> str => convert<str>(type(d.value))\n",
                "const fn tag_row(d: delta<Row>) -> str => convert<str>(type(d.x))\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ok.reported, Vec::<String>::new());
    let unit = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("return (!((d_hgl).value).has_value());")
            && unit.contains("return ((d_hgl).value).has_value();")
            && unit.contains("return (!((d_hgl).x_hgl).has_value());")
            && unit.contains("return p_hgl;")
            && unit.contains("\"any?\""),
        "expected optional has_value() checks, type \"any?\", and direct any -> delta<any?>? return:\n{unit}"
    );
}

/// CTRL-10, TYPE-8, TYPE-14 (#2073): an `if` over `any` with no `else`, or
/// with a null branch, is an `any?` that holds null, not an empty box.
#[test]
fn conditional_any_with_a_null_side_is_a_nullable_any() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn no_else(c: bool, p: any) -> any? => if c { p }\n",
                "const fn null_else(c: bool, p: any) -> any? => if c { p } else { null }\n",
                "const fn null_then(c: bool, p: any) -> any? => if c { null } else { p }\n",
                "const fn local_no_else(c: bool, p: any) -> bool {\n",
                "    let x = if c { p }\n",
                "    return x == null\n",
                "}\n",
                "const fn local_null_else(c: bool, p: any) -> any? {\n",
                "    let x = if c { p } else { null }\n",
                "    return x\n",
                "}\n",
                "const fn local_null_then(c: bool, p: any) -> any? {\n",
                "    let x = if c { null } else { p }\n",
                "    return x\n",
                "}\n",
                "const fn nested(c: bool, d: bool, p: any) -> any? {\n",
                "    let x = if c { p } else if d { p } else { null }\n",
                "    return x\n",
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
    for (written, count) in [
        (
            "(c_hgl ? ::std::optional<::hglrt::any>(p_hgl) : ::std::optional<::hglrt::any>())",
            2,
        ),
        (
            "(c_hgl ? ::std::optional<::hglrt::any>(p_hgl) : ::std::optional<::hglrt::any>(::std::nullopt))",
            2,
        ),
        (
            "(c_hgl ? ::std::optional<::hglrt::any>(::std::nullopt) : ::std::optional<::hglrt::any>(p_hgl))",
            2,
        ),
        ("return (!x_hgl.has_value());", 1),
    ] {
        assert_eq!(unit.matches(written).count(), count, "`{written}`:\n{unit}");
    }
    assert!(!unit.contains("::hglrt::any()"), "{unit}");
}

/// CTRL-10, TYPE-8, TYPE-14, ERR-12 (#2073): the `any?` of an `if` with a
/// null side is refused where an `any` is expected, as any other `any?` is.
#[test]
fn conditional_any_with_a_null_side_is_refused_as_an_any() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn no_else(c: bool, p: any) -> any => if c { p }\n",
                "const fn null_else(c: bool, p: any) -> any => if c { p } else { null }\n",
                "const fn null_then(c: bool, p: any) -> any => if c { null } else { p }\n",
                "const fn chain(c: bool, d: bool, p: any) -> any => if c { p } else if d { p }\n",
                "const fn local(c: bool, p: any) -> any {\n",
                "    let x = if c { p }\n",
                "    return x\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:2:45",
            "m.hgl:3:47",
            "m.hgl:4:47",
            "m.hgl:5:52",
            "m.hgl:8:12",
        ]
        .map(|at| format!(
            "{at} the hgraph target does not write a conversion from `any?` to `any` yet"
        ))
    );
}

/// TYPE-8, TYPE-14, LIST-1, CAP-6 (#2074): generic native functions and
/// candidates (`append`, `get`, `put`) substitute `Type::Parameter` before
/// checking `any` / `any?` conversions, accepting `any` arguments and
/// refusing `i64?`, `any?`, `null` into `any` and `any` into `i64`.
#[test]
fn generic_native_calls_substitute_type_parameters_for_any_checks() {
    let accepted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn append_any(p: any) -> list<any> {\n",
                "    var xs: list<any> = []\n",
                "    append(xs, p)\n",
                "    return xs\n",
                "}\n",
                "const fn append_opt_any(p: any) -> list<any?> {\n",
                "    var xs: list<any?> = []\n",
                "    append(xs, p)\n",
                "    append(xs, null)\n",
                "    return xs\n",
                "}\n",
                "const fn extend_any(ys: list<any>) -> list<any> {\n",
                "    var xs: list<any> = []\n",
                "    extend(xs, ys)\n",
                "    return xs\n",
                "}\n",
                "const fn get_boxed_key(d: dict<any, i64>, k: i64) -> result<i64, error> => get(d, k)\n",
                "const fn put_i64(store: GlobalState, v: i64) {\n",
                "    put(store, \"k\", v)\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(accepted.reported, Vec::<String>::new());
    let unit = &accepted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::fn_append<::hglrt::any>(xs_hgl, p_hgl);")
            && unit.contains("::hglrt::fn_append<::std::optional<::hglrt::any>>(xs_hgl, p_hgl);")
            && unit.contains("::hglrt::fn_extend<::hglrt::any>(xs_hgl, ys_hgl);")
            && unit.contains("::hglrt::get_dict_result<::hglrt::any, ::hgraph::Int>(d_hgl, k_hgl)")
            && unit.contains("::hglrt::put_GlobalState_str_V<::hgraph::Int>"),
        "expected substituted generic native calls to emit cleanly:\n{unit}"
    );

    let reported = refused_past_null_errors(concat!(
        "module m\n",
        "const fn bad_append_opt_i64(opt_i64: i64?) -> list<any> {\n",
        "    var xs: list<any> = []\n",
        "    append(xs, opt_i64)\n",
        "    return xs\n",
        "}\n",
        "const fn bad_append_opt_any(opt_any: any?) -> list<any> {\n",
        "    var xs: list<any> = []\n",
        "    append(xs, opt_any)\n",
        "    return xs\n",
        "}\n",
        "const fn bad_append_null() -> list<any> {\n",
        "    var xs: list<any> = []\n",
        "    append(xs, null)\n",
        "    return xs\n",
        "}\n",
        "const fn bad_append_i64(p: any) -> list<i64> {\n",
        "    var xs: list<i64> = []\n",
        "    append(xs, p)\n",
        "    return xs\n",
        "}\n",
        "const fn bad_get_opt_i64(d: dict<any, i64>, opt_i64: i64?) -> result<i64, error> => get(d, opt_i64)\n",
        "const fn bad_get_opt_any(d: dict<any, i64>, opt_any: any?) -> result<i64, error> => get(d, opt_any)\n",
        "const fn bad_get_i64_opt_any(d: dict<i64, i64>, opt_any: any?) -> result<i64, error> => get(d, opt_any)\n",
    ));
    for (needle, count) in [
        ("a conversion from `i64?` to `any`", 2),
        ("a conversion from `any?` to `any`", 2),
        ("a conversion from `null` to `any`", 1),
        ("a conversion from `any` to `i64`", 2),
    ] {
        let actual = reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual == count,
            "expected {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            reported
        );
    }
}

/// CTRL-10, TYPE-8, TYPE-14 (#2121): the target refuses a block or an `if`
/// that is null alone where an `any` is expected, as it does a `null`, and
/// writes one where an `any?` is.
#[test]
fn a_null_only_block_or_if_is_refused_as_an_any() {
    let mut functions = String::from("module m\n");
    let mut count = 0;
    for value in [
        "{ null }",
        "{ { null } }",
        "if c { null }",
        "if c { null } else { null }",
    ] {
        for body in [
            "-> any => VALUE",
            "-> any {\n    return VALUE\n}",
            "{\n    let x: any = VALUE\n}",
            "{\n    var x: any = 1\n    x = VALUE\n}",
        ] {
            let body = body.replace("VALUE", value);
            functions += &format!("const fn f{count}(c: bool) {body}\n");
            count += 1;
        }
    }
    assert_eq!(
        refused_past_null_errors(&functions),
        vec!["the hgraph target does not write a conversion from `null` to `any` yet"; count]
    );
    let accepted = functions.replace("any", "any?");
    let emitted = emit_with(&[("m.hgl", &accepted)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
}
