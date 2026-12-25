//! Explicit `::hglrt::recursive<...>` construction for self-holding struct
//! fields (TYPE-3, TYPE-4, TYPE-6, #2974, #3013).

use super::emit;

/// All non-header `.cpp` source text emitted for `source` in module `m`.
fn sources(source: &str) -> String {
    let emitted = emit(&[("m.hgl", source)]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.ends_with(".cpp"))
        .map(|file| file.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// TYPE-6, TYPE-4 (#2974): a one-field struct holding itself wraps a payload
/// value in `::hglrt::recursive<Link>` explicitly (both direct and through a
/// `let`), so C++ aggregate-initialises the field instead of copy-initialising
/// the struct. `null`, omitted defaults, and `Link?` forwarding stay direct.
#[test]
fn one_field_recursive_struct_wraps_payload_explicitly() {
    let cpp = sources(concat!(
        "module m\n",
        "struct Link { tail: Link? = null }\n",
        "struct Node {\n",
        "    n: i64\n",
        "    tail: Node? = null\n",
        "}\n",
        "const fn direct() -> bool => Link(tail: Link()).tail != null\n",
        "const fn via_let() -> bool {\n",
        "    let inner = Link()\n",
        "    return Link(tail: inner).tail != null\n",
        "}\n",
        "const fn explicit_null() -> bool => Link(tail: null).tail == null\n",
        "const fn forward(maybe: Link?) -> Link => Link(tail: maybe)\n",
        "const fn multi() -> bool => Node(n: 1, tail: Node(n: 2)).tail != null\n",
        "test t { assert direct() && via_let() && explicit_null() && forward(null).tail == null && multi() }\n",
    ));
    let link = "::hgl::m_hgl::m_::Link_hgl";
    let node = "::hgl::m_hgl::m_::Node_hgl";
    let direct = format!("{link}{{::hglrt::recursive<{link}>{{{link}{{::std::nullopt}}}}}}");
    assert!(cpp.contains(&direct), "missing {direct} in:\n{cpp}");
    let via_let = format!("{link}{{::hglrt::recursive<{link}>{{inner_hgl}}}}");
    assert!(cpp.contains(&via_let), "missing {via_let} in:\n{cpp}");
    let null_init = format!("{link}{{::std::nullopt}}");
    assert!(cpp.contains(&null_init), "missing {null_init} in:\n{cpp}");
    let forward = format!("{link}{{maybe_hgl}}");
    assert!(cpp.contains(&forward), "missing {forward} in:\n{cpp}");
    let multi = format!("{node}{{1, ::hglrt::recursive<{node}>{{{node}{{2, ::std::nullopt}}}}}}");
    assert!(cpp.contains(&multi), "missing {multi} in:\n{cpp}");
}

/// TYPE-3, TYPE-6 (#3013): a concrete or sub-abstract struct (direct, via
/// `let`, or via a default) given for a nullable field of its self-holding
/// abstract parent widens explicitly through the parent type into
/// `::hglrt::recursive<Parent>`. Optional subtypes (`Ended?`, `Mid?`) convert
/// through the parent while evaluating their expression once; `Chain?`
/// forwards directly.
#[test]
fn concrete_subtype_for_abstract_recursive_field_widens_explicitly() {
    let cpp = sources(concat!(
        "module m\n",
        "abstract struct Chain { next: Chain? = null }\n",
        "abstract struct Mid: Chain { mid: Mid? = null }\n",
        "struct Ended: Chain { rest: Ended? = null }\n",
        "struct Sub: Mid { sub: Sub? = null }\n",
        "struct Holder {\n",
        "    head: Chain? = Ended()\n",
        "    own: Holder? = null\n",
        "}\n",
        "const fn direct() -> Ended => Ended(next: Ended())\n",
        "const fn via_let() -> Ended {\n",
        "    let inner = Ended()\n",
        "    return Ended(next: inner)\n",
        "}\n",
        "const fn from_mid(m: Mid) -> Ended => Ended(next: m)\n",
        "const fn from_chain_opt(c: Chain?) -> Ended => Ended(next: c)\n",
        "const fn from_ended_opt(e: Ended?) -> Ended => Ended(next: e)\n",
        "const fn from_mid_opt(m: Mid?) -> Ended => Ended(next: m)\n",
        "const fn from_default() -> Holder => Holder()\n",
        "test t {\n",
        "    assert direct().next != null\n",
        "    assert via_let().next != null\n",
        "    assert from_mid(Sub()).next != null\n",
        "    assert from_chain_opt(null).next == null\n",
        "    assert from_ended_opt(Ended()).next != null\n",
        "    assert from_mid_opt(null).next == null\n",
        "    assert from_default().head != null\n",
        "}\n",
    ));
    let chain = "::hgl::m_hgl::m_::Chain_hgl";
    let ended = "::hgl::m_hgl::m_::Ended_hgl";
    let holder = "::hgl::m_hgl::m_::Holder_hgl";
    let direct = format!(
        "{ended}{{::hglrt::recursive<{chain}>{{{chain}({ended}{{::std::nullopt, ::std::nullopt}})}}, ::std::nullopt}}"
    );
    assert!(cpp.contains(&direct), "missing {direct} in:\n{cpp}");
    let via_let =
        format!("{ended}{{::hglrt::recursive<{chain}>{{{chain}(inner_hgl)}}, ::std::nullopt}}");
    assert!(cpp.contains(&via_let), "missing {via_let} in:\n{cpp}");
    let from_mid =
        format!("{ended}{{::hglrt::recursive<{chain}>{{{chain}(m_hgl)}}, ::std::nullopt}}");
    assert!(cpp.contains(&from_mid), "missing {from_mid} in:\n{cpp}");
    let forward_chain = format!("{ended}{{c_hgl, ::std::nullopt}}");
    assert!(
        cpp.contains(&forward_chain),
        "missing {forward_chain} in:\n{cpp}"
    );
    let convert_ended = format!(
        "[](const auto& value_) -> ::hglrt::recursive<{chain}> {{ return value_.has_value() ? ::hglrt::recursive<{chain}>{{{chain}(*value_)}} : ::hglrt::recursive<{chain}>{{::std::nullopt}}; }}(e_hgl)"
    );
    assert!(
        cpp.contains(&convert_ended),
        "missing {convert_ended} in:\n{cpp}"
    );
    let convert_mid = format!(
        "[](const auto& value_) -> ::hglrt::recursive<{chain}> {{ return value_.has_value() ? ::hglrt::recursive<{chain}>{{{chain}(*value_)}} : ::hglrt::recursive<{chain}>{{::std::nullopt}}; }}(m_hgl)"
    );
    assert!(
        cpp.contains(&convert_mid),
        "missing {convert_mid} in:\n{cpp}"
    );
    let default_holder = format!(
        "{holder}{{::hglrt::recursive<{chain}>{{{chain}({ended}{{::std::nullopt, ::std::nullopt}})}}, ::std::nullopt}}"
    );
    assert!(
        cpp.contains(&default_holder),
        "missing {default_holder} in:\n{cpp}"
    );
}

/// EXPR-2, TYPE-6, TYPE-3: when `made_in_order` hoists constructor arguments
/// into temporaries (e.g. two potentially failing arguments), recursive fields
/// are held as `::hglrt::recursive<...>` by value, not as the unwrapped struct.
#[test]
fn ordered_recursive_construction_holds_wrapped_temporaries() {
    let cpp = sources(concat!(
        "module m\n",
        "abstract struct Chain { next: Chain? = null }\n",
        "struct Ended: Chain { rest: Ended? = null }\n",
        "const fn make(ok_flag: bool) -> result<Ended, error> {\n",
        "    if ok_flag { return ok(Ended()) } else { return err(error(code: \"convert.invalid\", message: \"bad\")) }\n",
        "}\n",
        "const fn both() -> result<Ended, error> => ok(Ended(next: make(true), rest: make(true)))\n",
        "test t {\n",
        "    let made: Ended? = both()\n",
        "    assert made != null\n",
        "}\n",
    ));
    let chain = "::hgl::m_hgl::m_::Chain_hgl";
    let ended = "::hgl::m_hgl::m_::Ended_hgl";
    assert!(
        cpp.contains(&format!("const ::hglrt::recursive<{chain}> field_")),
        "expected hoisted recursive<Chain> temporary in:\n{cpp}"
    );
    assert!(
        cpp.contains(&format!("const ::hglrt::recursive<{ended}> field_")),
        "expected hoisted recursive<Ended> temporary in:\n{cpp}"
    );
}

/// Non-recursive structs keep plain `std::optional` construction with no
/// `::hglrt::recursive<...>` wrapping.
#[test]
fn non_recursive_structs_emit_no_recursive_wrapper() {
    let cpp = sources(concat!(
        "module m\n",
        "struct Pair {\n",
        "    a: i64\n",
        "    b: i64? = null\n",
        "}\n",
        "const fn made() -> Pair => Pair(a: 1, b: 2)\n",
        "test t { assert made().b == 2 }\n",
    ));
    assert!(!cpp.contains("::hglrt::recursive<"), "{cpp}");
}
