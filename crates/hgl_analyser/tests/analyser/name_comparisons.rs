//! Body-tree rule 3 (#1647): value readers compare names by `NameKey::Lexical`
//! paths, lowered terms, or resolved bindings rather than sliced source text.
//! Each test writes interior comments around or inside the compared names and
//! operands so spacing and comments cannot alter requirement checking,
//! inference, candidate selection, or tie detection.

use crate::common;

use common::{check, module};

/// GEN-3: `stated_values` and `generic_value_equalities` match generic value
/// parameters by binding with interior comments around the names.
#[test]
fn generic_value_equalities_ignore_interior_comments() {
    let checked = module(concat!(
        "const fn second<const N: i64>(xs: list<i64, N>) -> i64\n",
        "    requires /* c */ N /* c */ == 2\n",
        "    => xs[1]\n",
        "const fn infer_m<const N: i64, const M: i64>(xs: list<i64, N>) -> i64\n",
        "    requires /* c */ M /* c */ == /* c */ N\n",
        "    => M\n",
        "test ok {\n",
        "    let pair: list<i64, 2> = [10, 20]\n",
        "    let triple: list<i64, 3> = [1, 2, 3]\n",
        "    assert second(pair) == 20\n",
        "    assert infer_m(triple) == 3\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );

    let rejected = module(concat!(
        "const fn second<const N: i64>(xs: list<i64, N>) -> i64\n",
        "    requires /* c */ N /* c */ == 2\n",
        "    => xs[1]\n",
        "const fn bad(one: list<i64, 1>) -> i64 => second(one)\n",
    ));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:5:43 constraint/requires.unmet GEN-3"],
        "{}",
        rejected.report,
    );
}

/// GEN-3, GEN-5: `stated_membership` and `result_sets` match generic
/// parameters by binding with interior comments around the names.
#[test]
fn stated_membership_and_result_sets_ignore_interior_comments() {
    let checked = module(concat!(
        "const fn add_one<T>(x: T) -> T\n",
        "    requires /* c */ T /* c */ in {i64, f64}\n",
        "    => x + 1\n",
        "operator conv<T, V, O>(value: V) -> O\n",
        "    requires /* c */ O /* c */ in {T, result<T, error>}\n",
        "impl const fn conv(value: i64) -> f64 => 1.0\n",
        "impl const fn conv(value: str) -> result<f64, error> => ok(2.0)\n",
        "test ok {\n",
        "    assert add_one(7) == 8\n",
        "    assert add_one(1.5) == 2.5\n",
        "    assert conv<f64>(1) == 1.0\n",
        "    assert is_ok(conv<f64>(\"a\"))\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10, GEN-17: `category_disjunction` compares lowered operands
/// rather than sliced source text, so interior comments inside pack indices,
/// generic applications, and qualified names still merge `struct || abstract struct`.
#[test]
fn category_disjunction_and_category_facts_ignore_interior_comments() {
    let checked = check(&[
        (
            "defs.hgl",
            concat!(
                "module defs\n",
                "export struct Row { x: i64 }\n",
                "export struct Pair<A, B> {\n",
                "    a: A\n",
                "    b: B\n",
                "}\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use defs as d\n",
                "const fn need_pack_structs<...Ps>(xs: ...{Ps}) -> i64\n",
                "    requires each k in /* c */ arg_keys(/* c */ Ps /* c */) {\n",
                "        Ps[k] in struct || Ps[/* c */ k] in abstract struct\n",
                "    }\n",
                "    => 0\n",
                "const fn forward_pack_structs<...Qs>(xs: ...{Qs}) -> i64\n",
                "    requires each k in arg_keys(Qs) {\n",
                "        Qs[k] in struct || Qs[k] in abstract struct\n",
                "    }\n",
                "    => need_pack_structs(...xs)\n",
                "const fn need_type_structs<...Ts>(xs: ...Ts) -> i64\n",
                "    requires each E in /* c */ types(/* c */ Ts /* c */) {\n",
                "        /* c */ E /* c */ in struct || /* c */ E /* c */ in abstract struct\n",
                "    }\n",
                "    => 0\n",
                "const fn forward_type_structs<...Us>(xs: ...Us) -> i64\n",
                "    requires each E in /* c */ types(/* c */ Us /* c */) {\n",
                "        E in struct || E in abstract struct\n",
                "    }\n",
                "    => need_type_structs(...xs)\n",
                "const fn pair_disjunction<A, B>(p: d::Pair<A, B>) -> i64\n",
                "    requires d::Pair<A, B> in struct || d /* c */ :: /* c */ Pair<A, /* c */ B> in abstract struct\n",
                "    => 0\n",
                "const fn qualified_disjunction(r: d::Row) -> i64\n",
                "    requires d::Row in struct || d /* c */ :: /* c */ Row in abstract struct\n",
                "    => 0\n",
                "test ok {\n",
                "    assert forward_pack_structs(a: d::Row(x: 1)) == 0\n",
                "    assert forward_type_structs(d::Row(x: 1)) == 0\n",
                "    assert pair_disjunction(d::Pair<i64, i64>(a: 1, b: 2)) == 0\n",
                "    assert qualified_disjunction(d::Row(x: 1)) == 0\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// LEX-21, GEN-3: `category_disjunction` merges `Ps[k] in struct || Ps[/* c */ k]
/// in abstract struct` into one category union when called with a generic `S`
/// known only as `S in struct || S in abstract struct` (#1647 comment 67714).
#[test]
fn category_disjunction_merges_pack_member_with_interior_comment() {
    let checked = module(concat!(
        "const fn need<...Ps>(xs: ...{Ps}) -> i64\n",
        "    requires each k in arg_keys(Ps) { Ps[k] in struct || Ps[/* c */ k] in abstract struct }\n",
        "    => 0\n",
        "const fn fwd<S>(a: S) -> i64\n",
        "    requires S in struct || S in abstract struct\n",
        "    => need(a: a)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// LEX-21, GEN-3: `category_disjunction` merges `Ps[k] in struct || Ps[ k ]
/// in abstract struct` across differing interior spacing (#1647 comment 67714).
#[test]
fn category_disjunction_merges_pack_member_with_interior_spaces() {
    let checked = module(concat!(
        "const fn need<...Ps>(xs: ...{Ps}) -> i64\n",
        "    requires each k in arg_keys(Ps) { Ps[k] in struct || Ps[ k ] in abstract struct }\n",
        "    => 0\n",
        "const fn fwd<S>(a: S) -> i64\n",
        "    requires S in struct || S in abstract struct\n",
        "    => need(a: a)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-10, GEN-17: `stated_pack_members`, `each_member_sets`,
/// `present_member`, `arg_keys` membership, and `pack_operand` match view
/// names by `NameKey::Lexical` and packs by binding with interior comments.
#[test]
fn pack_views_and_present_members_ignore_interior_comments() {
    let checked = module(concat!(
        "const fn need_int(x: i64) -> i64 => x\n",
        "const fn present_bound<T, ...Ps>(xs: ...{Ps}) -> i64\n",
        "    requires \"a\" in /* c */ arg_keys(/* c */ Ps /* c */)\n",
        "        && each k in /* c */ arg_keys(/* c */ Ps /* c */) { Ps[k] == T }\n",
        "        && T == i64\n",
        "    => need_int(xs[\"a\"])\n",
        "fn id(a: i64) -> i64 => a\n",
        "operator take_floats<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n",
        "impl fn take_floats<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n",
        "    requires each k in /* c */ arg_keys(/* c */ As /* c */) { As[k] in {f64} }\n",
        "    => 1\n",
        "operator has_a<...Ps>(xs: ...{Ps}) -> i64\n",
        "impl const fn has_a<...Ps>(xs: ...{Ps}) -> i64\n",
        "    requires \"a\" in /* c */ arg_keys(/* c */ Ps /* c */)\n",
        "    => 2\n",
        "fn call_floats() -> i64 => take_floats(id, 1)\n",
        "test ok {\n",
        "    assert present_bound<i64>(a: 5) == 5\n",
        "    assert has_a(a: 1) == 2\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-10: `field_view` and `each_holds` resolve `field_types(S)` over
/// generic parameters, quantifier variables, and qualified struct paths
/// written with interior comments.
#[test]
fn field_types_views_ignore_interior_comments() {
    let checked = check(&[
        (
            "defs.hgl",
            concat!(
                "module defs\n",
                "export struct Row { x: i64 }\n",
                "export struct Bad { s: str }\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use defs as d\n",
                "const fn check_param<S>(v: S) -> bool\n",
                "    requires each F in /* c */ field_types(/* c */ S /* c */) {\n",
                "        /* c */ F /* c */ in {i64, f64}\n",
                "    }\n",
                "    => true\n",
                "const fn check_nested<...Ts>(xs: ...Ts) -> bool\n",
                "    requires each S in /* c */ types(/* c */ Ts /* c */) {\n",
                "        each F in /* c */ field_types(/* c */ S /* c */) {\n",
                "            /* c */ F /* c */ == i64\n",
                "        }\n",
                "    }\n",
                "    => true\n",
                "const fn check_qualified() -> bool\n",
                "    requires each F in /* c */ field_types(d /* c */ :: /* c */ Row) {\n",
                "        /* c */ F /* c */ == i64\n",
                "    }\n",
                "    => true\n",
                "test ok {\n",
                "    assert check_param(d::Row(x: 1))\n",
                "    assert check_nested(d::Row(x: 1))\n",
                "    assert check_qualified()\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );

    let rejected = check(&[
        ("defs.hgl", "module defs\nexport struct Bad { s: str }\n"),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use defs as d\n",
                "const fn check_qualified() -> bool\n",
                "    requires each F in /* c */ field_types(d /* c */ :: /* c */ Bad) {\n",
                "        /* c */ F /* c */ == i64\n",
                "    }\n",
                "    => true\n",
                "const fn bad() -> bool => check_qualified()\n",
            ),
        ),
    ]);
    assert_eq!(
        rejected.summary(),
        ["m.hgl:8:27 constraint/requires.unmet GEN-3"],
        "{}",
        rejected.report,
    );
}

/// GEN-3, GEN-10: existential quantifier binding (`quantifiers::bind`)
/// matches `types(Ts)` and `arg_keys(Ps)` by `NameKey::Lexical` and binding.
#[test]
fn existential_quantifier_binding_ignores_interior_comments() {
    let checked = module(concat!(
        "const fn bind_type<...Ts, T>(xs: ...Ts) -> i64\n",
        "    requires any E in /* c */ types(/* c */ Ts /* c */) { /* c */ E /* c */ == T }\n",
        "    => 1\n",
        "const fn ignore<A>(a: A) -> i64 => 7\n",
        "const fn bind_dict_key<K, R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n",
        "    requires any k in /* c */ arg_keys(/* c */ As /* c */) { As[/* c */ k] == dict<K, Ps[k]> }\n",
        "        && each k in arg_keys(As) { As[k] in {Ps[k], dict<K, Ps[k]>} }\n",
        "    => 7\n",
        "test ok {\n",
        "    let entries: dict<str, i64> = [\"k\": 1]\n",
        "    assert bind_type(10) == 1\n",
        "    assert bind_dict_key(ignore, a: entries) == 7\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// FN-17, GEN-17: `callback_evidence` matches `arg_keys(Ps)` by
/// `NameKey::Lexical` and binding when inferring reflected callback inputs.
#[test]
fn callback_evidence_ignores_interior_comments() {
    let checked = module(concat!(
        "operator fee<const N: i64, A, O>(x: A) -> O\n",
        "impl const fn fee(x: i64) -> i64 => x + 1\n",
        "impl const fn fee(x: list<i64, 2>) -> list<i64, 2> => x\n",
        "const fn receive<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n",
        "    requires each k in /* c */ arg_keys(/* c */ As /* c */) {\n",
        "        As[k] in {Ps[k], list<Ps[k], 2>}\n",
        "    }\n",
        "    => 7\n",
        "const fn entry(items: list<i64, 2>) -> i64 => receive(fee<4>, items)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-5, GEN-6, ERR-15: candidate category rejection and quantified option
/// collection use bindings (`walk::references` + `binding_of`) instead of
/// sliced text or token scans.
#[test]
fn candidate_category_and_quantified_options_ignore_interior_comments_and_members() {
    let checked = module(concat!(
        "struct Row { x: i64 }\n",
        "enum Mode { flag, fast, slow }\n",
        "operator only_struct<T>(a: T, b: T) -> i64\n",
        "impl const fn only_struct<T>(a: T, b: T) -> i64\n",
        "    requires /* c */ T /* c */ in struct\n",
        "    => 1\n",
        "const fn unwrap_struct(r: result<Row, error>) -> i64 => only_struct(r, r)\n",
        "operator pick<const chosen: Mode = .fast, const flag: Mode = .fast, ...Ts>(xs: ...Ts) -> i64\n",
        "impl const fn pick<const chosen: Mode = .fast, const flag: Mode = .fast, ...Ts>(xs: ...Ts) -> i64\n",
        "    requires /* c */ chosen /* c */ == .fast\n",
        "        && each E in /* c */ types(/* c */ Ts /* c */) { E == i64 }\n",
        "    => 10\n",
        "impl const fn pick<const chosen: Mode = .fast, const flag: Mode = .fast, ...Ts>(xs: ...Ts) -> i64\n",
        "    requires /* c */ chosen /* c */ == .flag\n",
        "        && each E in /* c */ types(/* c */ Ts /* c */) { E == i64 }\n",
        "    => 20\n",
        "test ok {\n",
        "    assert unwrap_struct(ok(Row(x: 1))) == 1\n",
        "    assert pick(1, 2, chosen: .fast, flag: .slow) == 10\n",
        "    assert pick(1, 2, chosen: .flag, flag: .slow) == 20\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-6: `DomainContext::generic_index` matches operator generic parameters
/// by binding with interior comments around the name.
#[test]
fn candidate_tie_domains_ignore_interior_comments() {
    let checked = module(concat!(
        "operator tied<A, B>(a: A, b: B) -> i64\n",
        "    requires /* c */ A /* c */ in {i64, f64} && /* c */ B /* c */ in {i64, f64}\n",
        "impl const fn tied<B>(a: i64, b: B) -> i64 => 1\n",
        "impl const fn tied<A>(a: A, b: i64) -> i64 => 2\n",
    ));
    let tie_warnings: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "warning/operator.candidates_tie")
        .collect();
    assert_eq!(tie_warnings.len(), 2, "{}", checked.report);
    assert!(!checked.rejected, "{}", checked.report);
}
