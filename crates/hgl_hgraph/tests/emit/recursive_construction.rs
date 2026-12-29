//! Explicit `::hglrt::recursive<...>` construction for self-holding struct
//! fields (TYPE-3, TYPE-4, TYPE-6, #2974, #3013).

use super::emit;

/// TYPE-3, TYPE-4, TYPE-5, TYPE-8, TYPE-9: atomic arguments to a generic
/// can spell the same C++ class as ordinary arguments.
#[test]
fn one_field_graph_construction_preserves_nesting_after_atomic_erasure() {
    let cpp = super::module(
        "module m
abstract struct Base {}
struct Pair {
    a: i64
    b: i64
}
struct Wrap<T>: Base requires list<T> == list<T> { item: Base? = null }
struct OptAny<T> requires list<T> == list<T> { item: any? = null }
struct BoxAny<T> requires list<T> == list<T> { item: any }
struct DefaultAny<T> requires list<T> == list<T> { item: any = DefaultAny<Pair>(item: 1) }

fn inherited() -> bool => Wrap<atomic<Pair>>(item: Wrap<Pair>()).item != null
fn optional() -> bool => OptAny<atomic<Pair>>(item: OptAny<Pair>()).item != null
fn boxed() -> bool => BoxAny<list<atomic<Pair>>>(item: BoxAny<list<Pair>>(item: 1)).item == BoxAny<list<Pair>>(item: 1)
fn defaulted() -> bool => DefaultAny<atomic<Pair>>().item == DefaultAny<Pair>(item: 1)
fn different() -> bool => OptAny<atomic<Pair>>(item: OptAny<str>()).item != null

test nested {
    assert eval inherited() == [true]
    assert eval optional() == [true]
    assert eval boxed() == [true]
    assert eval defaulted() == [true]
    assert eval different() == [true]
}
",
    );
    let prefix = "::hgl::m_hgl::m_";
    let pair = format!("{prefix}::Pair_hgl");
    let list = format!("::hglrt::list<{pair}>");
    for (name, generic, argument, field) in [
        (
            "Wrap",
            &pair,
            "::std::nullopt",
            format!("::std::optional<{prefix}::Base_hgl>"),
        ),
        (
            "OptAny",
            &pair,
            "::std::nullopt",
            "::std::optional<::hglrt::any>".into(),
        ),
        ("BoxAny", &list, "1", "::hglrt::any".into()),
        ("DefaultAny", &pair, "1", "::hglrt::any".into()),
    ] {
        let ty = format!("{prefix}::{name}_hgl<{generic}>");
        let wrapped = format!("{ty}{{{field}{{{ty}{{{argument}}}}}}}");
        assert!(cpp.contains(&wrapped), "missing {wrapped}");
    }
    let optional = format!("{prefix}::OptAny_hgl");
    let different = format!("{optional}<{pair}>{{{optional}<::hgraph::Str>{{::std::nullopt}}}}");
    assert!(cpp.contains(&different), "missing {different}");
}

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
    let converter = format!("[](auto&& value_) -> ::hglrt::recursive<{chain}>");
    assert!(cpp.contains(&converter), "{cpp}");
    for expression in ["e_hgl", "m_hgl"] {
        assert!(cpp.contains(&format!("}}({expression})")), "{cpp}");
    }
    assert!(
        cpp.contains("if constexpr (::std::is_lvalue_reference_v<decltype(value_)>)"),
        "{cpp}"
    );
    assert!(cpp.contains(&format!("{chain}(*value_)")), "{cpp}");
    assert!(
        cpp.contains(&format!("{chain}(::std::move(*value_))")),
        "{cpp}"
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
        cpp.contains(&format!("::hglrt::recursive<{chain}> field_")),
        "expected hoisted recursive<Chain> temporary in:\n{cpp}"
    );
    assert!(
        cpp.contains(&format!("::hglrt::recursive<{ended}> field_")),
        "expected hoisted recursive<Ended> temporary in:\n{cpp}"
    );
    let moved = format!("return {ended}{{::std::move(field_");
    let returned = cpp
        .split_once(&moved)
        .expect("first recursive field is moved")
        .1;
    assert!(
        returned
            .split("};")
            .next()
            .unwrap()
            .contains(", ::std::move(field_"),
        "{cpp}"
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

/// TYPE-3, TYPE-4, TYPE-6, TYPE-8 (#3172): a zero-field abstract parent whose
/// inheriting struct holds an optional parent keeps `::std::optional<Base>`
/// (preserving `delta_of<Base>`, `any?` boxing, generic `Slot<Wrap>`, and
/// `atomic<Base>?` field/result representation alignment), while one-field
/// construction wraps self-typed arguments explicitly in
/// `::std::optional<Base>{...}` so C++ `[dcl.init.list]/3.2` does not hijack
/// to `Wrap`'s copy/move constructor.
#[test]
fn zero_field_abstract_parent_keeps_optional_and_wraps_one_field_construction() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Base {}\n",
            "struct Wrap: Base { inner: Base? = null }\n",
            "struct AtomicWrap: Base { inner: atomic<Base>? = null }\n",
            "struct Slot<T> { x: T? }\n",
            "struct Holder { b: Base }\n",
            "abstract struct GenBase<T> { value: T }\n",
            "struct Other: GenBase<i64> { other: GenBase<str> }\n",
            "struct OtherHolder { x: Other }\n",
            "const fn direct() -> bool => Wrap(inner: Wrap()).inner != null\n",
            "const fn via_let() -> bool {\n",
            "    let inner = Wrap()\n",
            "    return Wrap(inner: inner).inner != null\n",
            "}\n",
            "const fn box_it(w: Wrap?) -> any? => w\n",
            "const fn slot_it(w: Wrap?) -> Slot<Wrap> => Slot<Wrap>(x: w)\n",
            "const fn read_atomic() -> Base? => AtomicWrap().inner\n",
            "const fn direct_atomic() -> bool => AtomicWrap(inner: AtomicWrap()).inner != null\n",
            "const fn holder_delta() -> delta<Holder> => delta<Holder>()\n",
            "const fn other_delta() -> delta<OtherHolder> => delta<OtherHolder>()\n",
            "test t {\n",
            "    assert direct() && via_let()\n",
            "    assert box_it(null) == null && box_it(Wrap()) != null\n",
            "    assert slot_it(null).x == null && slot_it(Wrap()).x != null\n",
            "    assert read_atomic() == null && direct_atomic()\n",
            "    assert holder_delta().b == null && other_delta().x == null\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let types = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("type-m.h"))
        .expect("types header");
    let base = "::hgl::m_hgl::m_::Base_hgl";
    let wrap = "::hgl::m_hgl::m_::Wrap_hgl";
    let atomic_wrap = "::hgl::m_hgl::m_::AtomicWrap_hgl";
    let other = "::hgl::m_hgl::m_::Other_hgl";
    assert!(
        types
            .text
            .contains(&format!("::std::optional<{base}> inner_hgl;")),
        "expected std::optional<Base> field in:\n{}",
        types.text
    );
    assert!(
        types
            .text
            .contains(&format!("struct hglrt::delta_of<{base}>")),
        "expected delta_of<Base> in:\n{}",
        types.text
    );
    assert!(
        types
            .text
            .contains(&format!("struct hglrt::delta_of<{other}>")),
        "expected delta_of<Other> in:\n{}",
        types.text
    );
    assert!(
        !types.text.contains("::hglrt::recursive<"),
        "non-member-cyclic abstract hierarchy must stay std::optional:\n{}",
        types.text
    );
    let cpp: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.ends_with(".cpp"))
        .map(|file| file.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let direct = format!("{wrap}{{::std::optional<{base}>{{{wrap}{{::std::nullopt}}}}}}");
    assert!(cpp.contains(&direct), "missing {direct} in:\n{cpp}");
    let via_let = format!("{wrap}{{::std::optional<{base}>{{inner_hgl}}}}");
    assert!(cpp.contains(&via_let), "missing {via_let} in:\n{cpp}");
    let direct_atomic =
        format!("{atomic_wrap}{{::std::optional<{base}>{{{atomic_wrap}{{::std::nullopt}}}}}}");
    assert!(
        cpp.contains(&direct_atomic),
        "missing {direct_atomic} in:\n{cpp}"
    );
}

/// TYPE-4, TYPE-5, TYPE-8 (#3172): non-recursive one-field `any` and `any?`
/// structs (including generic `Box<any>` / `Box<any?>`, omitted self-typed
/// defaults, and hoisted `made_in_order` arguments) wrap arguments of their
/// own struct type in the field's C++ type so C++ `[dcl.init.list]/3.2` does
/// not hijack to copy/move construction, while non-self arguments stay
/// unwrapped.
#[test]
fn one_field_any_structs_wrap_self_typed_arguments_explicitly() {
    let cpp = sources(concat!(
        "module m\n",
        "struct BoxAny { item: any }\n",
        "struct OptAny { item: any? = null }\n",
        "struct Box<T> { item: T }\n",
        "struct DefaultAny { item: any = DefaultAny(item: 1) }\n",
        "const fn nested_box() -> BoxAny => BoxAny(item: BoxAny(item: 1))\n",
        "const fn via_let_box() -> BoxAny {\n",
        "    let b = BoxAny(item: 1)\n",
        "    return BoxAny(item: b)\n",
        "}\n",
        "const fn hoisted_box() -> BoxAny => BoxAny(item: {\n",
        "    var b = BoxAny(item: 1)\n",
        "    b = BoxAny(item: 2)\n",
        "    b\n",
        "})\n",
        "const fn nested_opt() -> OptAny => OptAny(item: OptAny())\n",
        "const fn via_let_opt() -> OptAny {\n",
        "    let o = OptAny()\n",
        "    return OptAny(item: o)\n",
        "}\n",
        "const fn explicit_null_opt() -> OptAny => OptAny(item: null)\n",
        "const fn nested_generic() -> Box<any> => Box<any>(item: Box<any>(item: 1))\n",
        "const fn nested_generic_opt() -> Box<any?> => Box<any?>(item: Box<any?>(item: null))\n",
        "const fn default_self_any() -> DefaultAny => DefaultAny()\n",
        "test t {\n",
        "    assert nested_box().item == BoxAny(item: 1)\n",
        "    assert via_let_box().item == BoxAny(item: 1)\n",
        "    assert hoisted_box().item == BoxAny(item: 2)\n",
        "    assert nested_opt().item != null\n",
        "    assert via_let_opt().item != null\n",
        "    assert explicit_null_opt().item == null\n",
        "    assert nested_generic().item == Box<any>(item: 1)\n",
        "    assert nested_generic_opt().item != null\n",
        "    assert default_self_any().item == DefaultAny(item: 1)\n",
        "}\n",
    ));
    let box_any = "::hgl::m_hgl::m_::BoxAny_hgl";
    let opt_any = "::hgl::m_hgl::m_::OptAny_hgl";
    let gen_box = "::hgl::m_hgl::m_::Box_hgl<::hglrt::any>";
    let gen_opt_box = "::hgl::m_hgl::m_::Box_hgl<::std::optional<::hglrt::any>>";
    let default_any = "::hgl::m_hgl::m_::DefaultAny_hgl";
    let nested_box = format!("{box_any}{{::hglrt::any{{{box_any}{{1}}}}}}");
    assert!(cpp.contains(&nested_box), "missing {nested_box} in:\n{cpp}");
    let via_let_box = format!("{box_any}{{::hglrt::any{{b_hgl}}}}");
    assert!(
        cpp.contains(&via_let_box),
        "missing {via_let_box} in:\n{cpp}"
    );
    let hoisted = "const ::hglrt::any field_";
    assert!(cpp.contains(hoisted), "missing {hoisted} in:\n{cpp}");
    let nested_opt =
        format!("{opt_any}{{::std::optional<::hglrt::any>{{{opt_any}{{::std::nullopt}}}}}}");
    assert!(cpp.contains(&nested_opt), "missing {nested_opt} in:\n{cpp}");
    let via_let_opt = format!("{opt_any}{{::std::optional<::hglrt::any>{{o_hgl}}}}");
    assert!(
        cpp.contains(&via_let_opt),
        "missing {via_let_opt} in:\n{cpp}"
    );
    let null_opt = format!("{opt_any}{{::std::nullopt}}");
    assert!(cpp.contains(&null_opt), "missing {null_opt} in:\n{cpp}");
    let nested_gen = format!("{gen_box}{{::hglrt::any{{{gen_box}{{1}}}}}}");
    assert!(cpp.contains(&nested_gen), "missing {nested_gen} in:\n{cpp}");
    let nested_gen_opt = format!(
        "{gen_opt_box}{{::std::optional<::hglrt::any>{{{gen_opt_box}{{::std::nullopt}}}}}}"
    );
    assert!(
        cpp.contains(&nested_gen_opt),
        "missing {nested_gen_opt} in:\n{cpp}"
    );
    let default_self = format!("{default_any}{{::hglrt::any{{{default_any}{{1}}}}}}");
    assert!(
        cpp.contains(&default_self),
        "missing {default_self} in:\n{cpp}"
    );
}

/// TYPE-3, TYPE-6, TYPE-14, OPS-2 (#3172): non-field, non-call conversions of
/// concrete structs, sub-abstract structs, and `recursive<S>` to a
/// self-holding abstract parent `Chain?` emit cleanly.
#[test]
fn recursive_abstract_parent_conversions_emit_cleanly() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Chain { next: Chain? = null }\n",
            "abstract struct Mid: Chain { mid: Mid? = null }\n",
            "struct Ended: Chain { rest: Ended? = null }\n",
            "struct Sub: Mid { sub: Sub? = null }\n",
            "const GLOBAL_HEAD: Chain? = Ended()\n",
            "const fn ret_val() -> Chain? => Ended()\n",
            "const fn ret_mid(m: Mid) -> Chain? => m\n",
            "const fn ret_rec_opt(e: Ended?) -> Chain? => e\n",
            "const fn ret_mid_opt(m: Mid?) -> Chain? => m\n",
            "const fn places(flag: bool, e: Ended?, m: Mid?) -> bool {\n",
            "    let a: Chain? = Ended()\n",
            "    let b: Chain? = e\n",
            "    let c: Chain? = m\n",
            "    var d: Chain? = null\n",
            "    d = Ended()\n",
            "    d = e\n",
            "    var holder = Ended()\n",
            "    holder.next = Ended()\n",
            "    holder.next = e\n",
            "    let xs: list<Chain?> = [Ended(), e, m]\n",
            "    let kv: dict<str, Chain?> = [\"a\": Ended(), \"b\": e]\n",
            "    let tup: tuple<Chain?, Chain?> = (e, m)\n",
            "    let picked: Chain? = if flag { a } else { e }\n",
            "    return a == e && a != m && b == e && c == m && picked != null && xs[0] != null && kv[\"a\"] != null && tup[0] == e && d == e\n",
            "}\n",
            "test t { assert GLOBAL_HEAD != null && ret_val() != null && ret_mid(Sub()) != null && ret_rec_opt(Ended()) != null && ret_mid_opt(null) == null && places(true, Ended(), Sub()) }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let cpp: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.ends_with(".cpp"))
        .map(|file| file.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let chain = "::hgl::m_hgl::m_::Chain_hgl";
    let ended = "::hgl::m_hgl::m_::Ended_hgl";
    let mid = "::hgl::m_hgl::m_::Mid_hgl";
    assert!(
        cpp.contains(&format!("::hglrt::recursive<{chain}>")),
        "{cpp}"
    );
    assert!(
        cpp.contains(&format!("::hglrt::recursive<{ended}>")),
        "{cpp}"
    );
    assert!(cpp.contains(&format!("::hglrt::recursive<{mid}>")), "{cpp}");
}
