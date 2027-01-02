//! The name the hgraph target gives a struct (`hglrt::type_named`), apart
//! from the nominal bundle a struct may not have (TYPE-9, #2906). The SDK
//! case lives in `hgl_cli`'s `unbundled_structs`. Shared temporal schemas
//! also need names and dependencies in the module header (TYPE-9, #2821).

use super::{emit, emit_with, in_order, module};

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

/// TYPE-9, TYPE-3: a computed window maximum leaves the struct its name
/// even without a bundle.
#[test]
fn a_struct_without_a_bundle_is_named() {
    let declared = "struct S<N> { cells: tuple<i64, rolling_window<i64, N + 1, 1>> }";
    let arguments = "<N_p_>";
    let types = types(&format!("module m\n{declared}\n"));
    for scope in ["", "d_::"] {
        let named =
            format!("struct hglrt::type_named<::hgl::m_hgl::m_::{scope}S_hgl{arguments}>\n");
        assert_eq!(types.matches(&named).count(), 1, "{named}:\n{types}");
    }
    let scalar = format!("struct hgraph::scalar_descriptor<::hgl::m_hgl::m_::S_hgl{arguments}>\n");
    assert_eq!(types.matches(&scalar).count(), 1, "{scalar}:\n{types}");
    assert!(!types.contains("native_bundle<"), "{declared}:\n{types}");
}

/// TYPE-9, TYPE-3, GEN-10 (#6026): a struct with a type pack beside a generic
/// value writes both `type_named` and `native_bundle` (with `pack_arg_slot`),
/// and no `scalar_descriptor`.
#[test]
fn a_value_and_pack_struct_has_a_nominal_bundle() {
    let types = types(
        "module m\n\
         struct S<const N: i64, ...Ts> {\n\
             cells: tuple<...Ts>\n\
             sizes: list<i64, N>\n\
         }\n",
    );
    let arguments = "<N_p_, Ts_p_...>";
    for scope in ["", "d_::"] {
        let named =
            format!("struct hglrt::type_named<::hgl::m_hgl::m_::{scope}S_hgl{arguments}>\n");
        assert_eq!(types.matches(&named).count(), 1, "{named}:\n{types}");
    }
    let bundle = format!("struct hgraph::native_bundle<::hgl::m_hgl::m_::S_hgl{arguments}>\n");
    assert_eq!(types.matches(&bundle).count(), 1, "{bundle}:\n{types}");
    assert!(
        types.contains(
            "::hglrt::nominal_struct_name<\"S\", ::hglrt::value_arg<N_p_>, ::hglrt::pack_arg_slot<Ts_p_>...>"
        ),
        "{types}"
    );
    assert!(
        types.contains("::hgraph::BundleArguments<::hglrt::bundle_value<Ts_p_>...>"),
        "{types}"
    );
    assert!(!types.contains("scalar_descriptor<"), "{types}");
}

/// TYPE-9, TYPE-6: a struct that holds itself is a scalar of hgraph's too.
/// An abstract struct declares a nominal bundle schema (#3854).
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
        // CSVC-6, TYPE-14: service IDs also have a bundle form when optional.
        "struct S {\n    client: requestor_id\n    last: request_id?\n}",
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
        let of = format!("struct hglrt::type_named<::hgl::m_hgl::m_::{name}_hgl{arguments}>\n");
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

/// TYPE-9: thirty-one distinct schemas, with two paths to each child.
/// Expanding every path would make over a billion visits (#2821).
fn shared_structs(leaf: &str) -> String {
    let mut source = format!("module m\nstruct S0 {{ x: {leaf} }}\n");
    for level in 1..=30 {
        let prev = level - 1;
        source.push_str(&format!(
            "struct S{level} {{\n    a: S{prev}\n    b: S{prev}\n}}\n"
        ));
    }
    source.push_str("export feed rows() -> S30\nfn same() -> S30 => rows()\n");
    source
}

/// TYPE-9: a required scalar leaf permits native bundles at every level.
#[test]
fn a_temporal_struct_reuses_the_schema_of_a_shared_child() {
    let unit = module(&shared_structs("i64"));
    assert!(
        unit.contains("::hgraph::NativeTSB<::hgl::m_hgl::m_::S30_hgl>"),
        "{unit}"
    );
}

/// TYPE-9: an optional leaf makes every level nominal. The header must
/// name large children once, with definitions before their uses (#2821).
#[test]
fn a_shared_nominal_schema_has_bounded_output() {
    let mut source = shared_structs("i64?");
    source.push_str("fn copies(all: list<S30>) -> list<S30> => all\n");
    let emitted = emit(&[("m.hgl", &source)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == hgl_hgraph::header_path("m"))
        .unwrap()
        .text;
    assert!(header.len() < 100_000, "header length {}", header.len());
    assert!(header.contains("using schema_"));
    assert!(header.contains("::hgraph::NominalTSB<"));
    assert!(header.contains("::hgraph::TS<::hgraph::Optional<::hgraph::Int>>"));
    for line in header
        .lines()
        .filter(|line| line.starts_with("using schema_"))
    {
        let (alias, _) = line.split_once(" = ").unwrap();
        assert_eq!(header.matches(alias).count(), 1);
        let name = alias.strip_prefix("using ").unwrap();
        let first_use = header.find(&format!("::{name}")).expect("alias is used");
        assert!(header.find(alias).unwrap() < first_use);
    }
}

/// TYPE-9, TST-5: only the whole-result recorder in the test names the
/// imported struct. Its alias in the header needs the foreign types first.
#[test]
fn a_test_only_schema_alias_includes_its_foreign_types() {
    let mut source = shared_structs("i64?");
    source.push_str("export fn sample(x: i64) -> S30 { when { } }\n");
    let emitted = emit_with(
        &[
            ("m.hgl", &source),
            (
                "audit.hgl",
                "module audit\nuse m as data\ntest silent { assert eval data::sample([1]) == [_] }\n",
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == hgl_hgraph::header_path("audit"))
        .unwrap()
        .text;
    in_order(
        header,
        &[
            "#include \"type-m.h\"",
            "using schema_",
            "::hgl::m_hgl::m_::S",
        ],
    );
}

/// TYPE-3, TYPE-9: the refused declaration first asks for Wrap's schema.
/// Only the surviving consumer can supply the concrete leaf registration.
#[test]
fn a_cached_schema_registers_the_leaf_after_its_first_consumer_is_pruned() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Base<T> { value: T }\n",
            "struct Leaf<T> : Base<T> { id: i64 }\n",
            "struct Wrap { part: Base<i64> }\n",
            "fn warm(one: Wrap, bad: tuple<list<i64>, i64>?) -> i64 { when { return 1 } }\n",
            "fn keep(one: Wrap) -> i64 { when { return 1 } }\n",
        ),
    )]);
    assert_eq!(emitted.reported.len(), 1, "{:?}", emitted.reported);
    assert!(emitted.reported[0].contains("tuple<list<i64>, i64>?"));
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == hgl_hgraph::header_path("m"))
        .unwrap()
        .text;
    assert!(!header.contains("warm_hgl"));
    assert!(header.contains("keep_hgl"), "{header}");
    assert!(
        header.contains("Leaf_hgl<::hgraph::Int>>::value_meta()"),
        "{header}"
    );
}

/// TYPE-3, TIME-9a: the form of a struct with a nullable struct field names
/// its parents by the forms that their own connections have, the plain one of
/// `Shape` and the separate one of `Noted`, so that hgraph takes a connection
/// of it where one of a parent is declared (#5343).
#[test]
fn a_struct_with_a_nullable_struct_field_names_its_parents_connections() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Shape { name: str }\n",
            "struct Pair { a: i64 }\n",
            "abstract struct Noted : Shape { mark: Pair? }\n",
            "struct Big : Shape { mp: Pair? }\n",
            "struct Seen : Noted { n: i64 }\n",
            "fn big(x: Big) -> i64 { when { return 1 } }\n",
            "fn seen(x: Seen) -> i64 { when { return 1 } }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let of = "::hgl::m_hgl::m_::";
    let shape = format!("::hgraph::BundleParents<::hgraph::NominalTSB<{of}Shape_hgl, ");
    for child in ["Big", "Noted"] {
        let form = format!("::hglrt::parted<{of}{child}_hgl, {shape}");
        assert!(unit.contains(&form), "{form}\n{unit}");
    }
    let seen = format!(
        "::hglrt::parted<{of}Seen_hgl, ::hgraph::BundleParents<::hgraph::NominalTSB<::hglrt::parted<{of}Noted_hgl, "
    );
    assert!(unit.contains(&seen), "{seen}\n{unit}");
}
