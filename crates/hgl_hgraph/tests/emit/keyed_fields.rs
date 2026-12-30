//! A struct connection with a dictionary or a set as a field.

use super::emit;

/// TYPE-9, TYPE-1, #2834: such a field is a child of the `keyed` family's form,
/// and the struct's nominal bundle holds it as hgraph's Set or Map.
#[test]
fn a_struct_holds_a_dictionary_and_a_set_in_their_own_forms() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Peer { id: i64 }\n",
            "struct Listener { streams: dict<i64, Peer>\n",
            "    seen: set<tuple<i64, str>> }\n",
            "fn listening(n: i64) -> Listener {\n",
            "    when { return Listener(streams: {n: Peer(id: n)}, seen: {(n, \"a\"),}) }\n",
            "}\n",
            "fn streams(n: i64) -> dict<i64, Peer> => listening(n).streams\n",
        ),
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let unit: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    for written in [
        "::hgraph::Field<\"streams\", ::hgraph::TSD<::hgraph::Int, ::hgraph::NativeTSB<",
        "::hgraph::Field<\"seen\", ::hgraph::TSS<::std::tuple<::hgraph::Int, ::hgraph::Str>>>",
        "::hgraph::Field<\"streams\", ::hgraph::Map<::hgraph::Int, ::hgraph::native_bundle<",
        "::hgraph::Field<\"seen\", ::hgraph::Set<::std::tuple<::hgraph::Int, ::hgraph::Str>>>",
        "::hglrt::field_port<0>(",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// FN-1, #2834: a struct is its node's configuration as hgraph's bundle, but
/// one that holds a result at any depth is wrapped: hgraph has no hash of it.
/// With an error in the result, it is compared by identity (ERR-4).
#[test]
fn a_struct_that_holds_a_result_is_a_wrapped_configuration() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Code { rows: dict<str, result<i64, str>>\n    n: i64 }\n",
            "fn code(x: i64, const d: Code) -> i64 { when { return x + d.n } }\n",
            "struct Plain { rows: dict<str, i64>\n    n: i64 }\n",
            "struct Rows { rows: dict<str, result<i64, error>>\n    n: i64 }\n",
            "struct Deep { rows: list<Rows>\n    n: i64 }\n",
            "fn plain(x: i64, const a: Plain) -> i64 { when { return x + a.n } }\n",
            "fn rows(x: i64, const b: Rows) -> i64 { when { return x + b.n } }\n",
            "fn deep(x: i64, const c: Deep) -> i64 { when { return x + c.n } }\n",
        ),
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let unit: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    for written in [
        "::hgraph::Scalar<\"a\", ::hgl::",
        "::hgraph::Scalar<\"b\", ::hglrt::identified<::hgl::",
        "::hgraph::Scalar<\"c\", ::hglrt::identified<::hgl::",
        "::hgraph::Scalar<\"d\", ::hglrt::configured<::hgl::",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}
