//! The name the hgraph target gives a struct (`hglrt::type_named`), apart
//! from the nominal bundle a struct may not have (TYPE-9, #2906). The SDK
//! case lives in `hgl_cli`'s `unbundled_structs`.

use super::emit;

/// The text of the types header of the module `m`, whose source is `source`.
fn types(source: &str) -> String {
    let emitted = emit(&[("m.hgl", source)]);
    assert_eq!(emitted.reported, [""; 0]);
    emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .expect("the module's types header is written")
        .text
        .clone()
}

/// TYPE-9, SVC-30: the program of #2906, whose struct crosses a native
/// adaptor's channel in an `atomic<list<...>>`. The struct has a field of no
/// bundle form, so no bundle, and hgraph registers the list by its name.
#[test]
fn a_struct_of_a_channel_is_named_without_a_bundle() {
    let types = types(
        "module m\n\
         struct BatchRow { pairs: list<tuple<i64, i64>> }\n\
         channel feed(send: atomic<list<BatchRow>>)\n\
         native adaptor sink serves feed\n",
    );
    for named in [
        "struct hglrt::type_named<::hgl::m_hgl::m_::BatchRow_hgl>\n{\n    \
         static constexpr ::std::string_view name = \"m::BatchRow\";\n",
        "struct hglrt::type_named<::hgl::m_hgl::m_::d_::BatchRow_hgl>\n{\n    \
         static constexpr ::std::string_view name = \"delta<m::BatchRow>\";\n",
    ] {
        assert_eq!(types.matches(named).count(), 1, "{named}:\n{types}");
    }
    assert!(!types.contains("native_bundle<"), "{types}");
}

/// TYPE-9, TYPE-3, GEN-10, CSVC-6: each other reason for no bundle leaves
/// the struct its name: an optional id, a window maximum computed from a
/// parameter, a type pack beside a generic value.
#[test]
fn a_struct_without_a_bundle_is_named() {
    for (declared, arguments) in [
        (
            "struct S {\n    client: requestor_id\n    last: request_id?\n}",
            "",
        ),
        (
            "struct S<N> { cells: tuple<i64, rolling_window<i64, N + 1, 1>> }",
            "<N_p_>",
        ),
        (
            "struct S<const N: i64, ...Ts> {\n    cells: tuple<...Ts>\n    sizes: list<i64, N>\n}",
            "<N_p_, Ts_p_...>",
        ),
    ] {
        let types = types(&format!("module m\n{declared}\n"));
        for scope in ["", "d_::"] {
            let named =
                format!("struct hglrt::type_named<::hgl::m_hgl::m_::{scope}S_hgl{arguments}>\n");
            assert_eq!(types.matches(&named).count(), 1, "{named}:\n{types}");
        }
        let scalar =
            format!("struct hgraph::scalar_descriptor<::hgl::m_hgl::m_::S_hgl{arguments}>\n");
        assert_eq!(types.matches(&scalar).count(), 1, "{scalar}:\n{types}");
        assert!(!types.contains("native_bundle<"), "{declared}:\n{types}");
    }
}

/// TYPE-9, TYPE-6: a struct that holds itself is a scalar of hgraph's too.
/// The library registers an abstract struct, by its name (#2778), so none
/// is written for one.
#[test]
fn a_self_holding_struct_is_a_scalar_and_an_abstract_one_is_not() {
    let types = types(
        "module m\n\
         struct Link { tail: Link? = null }\n\
         abstract struct Base { x: i64 }\n\
         struct Kid: Base { y: i64 }\n",
    );
    assert_eq!(
        types
            .matches("struct hgraph::scalar_descriptor<::hgl::m_hgl::m_::Link_hgl>\n")
            .count(),
        1,
        "{types}"
    );
    assert_eq!(types.matches("scalar_descriptor<").count(), 1, "{types}");
    assert!(types.contains("type_named<::hgl::m_hgl::m_::Base_hgl>"));
}

/// TYPE-6, TYPE-3: nor for an abstract struct that holds itself. It is named,
/// as the struct that inherits from it is.
#[test]
fn a_self_holding_abstract_struct_has_no_scalar_written() {
    let types = types(
        "module m\n\
         abstract struct Chain { next: Chain? = null }\n\
         struct Ended: Chain { rest: Ended? = null }\n",
    );
    assert!(
        !types.contains("scalar_descriptor<::hgl::m_hgl::m_::Chain_hgl>"),
        "{types}"
    );
    for named in ["Chain", "Ended"] {
        let of = format!("struct hglrt::type_named<::hgl::m_hgl::m_::{named}_hgl>");
        assert_eq!(types.matches(&of).count(), 1, "{of}:\n{types}");
    }
}

/// TYPE-9: a struct with a bundle is named once, as before, and has its
/// schema from the bundle alone, one with no field and one with an empty
/// tuple among them (#2659).
#[test]
fn a_struct_with_a_bundle_is_named_once() {
    for declared in [
        "struct S { size: i64 }",
        "struct S { }",
        "struct S { unit: tuple<> }",
    ] {
        let types = types(&format!("module m\n{declared}\n"));
        assert_eq!(types.matches("struct hglrt::type_named<").count(), 2);
        assert_eq!(types.matches("struct hgraph::native_bundle<").count(), 1);
        assert!(
            !types.contains("scalar_descriptor<"),
            "{declared}:\n{types}"
        );
    }
}

/// TYPE-18, TYPE-8, TYPE-9: a struct that holds a `Type`, directly, in another
/// struct or in a collection, is named, as the abstract struct that holds one is
/// (#3088). It has no delta, so no delta is named, and neither a bundle nor a
/// scalar of hgraph's, as it has no temporal form.
#[test]
fn a_struct_that_holds_a_type_is_named_without_a_delta() {
    let types = types(
        "module m\n\
         struct Schema { item: Type }\n\
         struct Outer { inner: Schema\n    n: i64 }\n\
         struct Many { items: list<Schema> }\n\
         struct Tagged<T> { value: T\n    of: Type }\n\
         abstract struct Base { kind: Type }\n\
         struct Kid: Base { n: i64 }\n",
    );
    for (name, arguments) in [
        ("Schema", ""),
        ("Outer", ""),
        ("Many", ""),
        ("Tagged", "<T_p_>"),
        ("Base", ""),
        ("Kid", ""),
    ] {
        let of =
            format!("struct hglrt::type_named<::hgl::m_hgl::m_::{name}_hgl{arguments}>\n");
        assert_eq!(types.matches(&of).count(), 1, "{of}:\n{types}");
    }
    assert!(
        types.contains("static constexpr ::std::string_view name = \"m::Schema\";\n"),
        "{types}"
    );
    assert_eq!(types.matches("struct hglrt::type_named<").count(), 6);
    for absent in ["d_::", "native_bundle<", "scalar_descriptor<"] {
        assert!(!types.contains(absent), "{absent}:\n{types}");
    }
}
