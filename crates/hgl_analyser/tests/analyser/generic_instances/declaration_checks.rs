//! GEN-7: declaration diagnostics stand without an instance and do not
//! repeat when a call supplies the remaining arguments.

use crate::common::module;

fn once(declaration: &str, call: &str, code: &str, primary: &str) {
    assert!(!call.is_empty());
    for use_site in ["", call] {
        let checked = module(&format!("{declaration}\n{use_site}\n"));
        assert_eq!(
            checked.findings.len(),
            1,
            "{declaration}\n{use_site}\n{}",
            checked.report
        );
        let fault = &checked.findings[0];
        assert_eq!(fault.code, code, "{}", checked.report);
        assert_eq!(fault.primary, primary, "{}", checked.report);
    }
}

fn clean(source: &str) {
    let checked = module(source);
    assert!(checked.findings.is_empty(), "{source}\n{}", checked.report);
}

// TYPE-1
#[test]
fn inferred_keys_with_a_fixed_float_component_reject_at_the_literal() {
    for literal in [
        "{(1.0, x), (2.0, x)}",
        "{(1.0, x): 1}",
        "{K(a: 1.0, b: x), K(a: 2.0, b: x)}",
    ] {
        once(
            &format!(
                "struct K<T> {{ a: f64\n b: T }}\nconst fn f<T>(x: T) -> i64 {{\n let s = {literal}\n return 1\n}}"
            ),
            "const fn used() -> i64 => f(3)",
            "type/key.unstable",
            literal,
        );
    }
    // EXPR-9: brackets alone give a sequence of pairs.
    clean("const fn pairs<T>(x: T) -> i64 {\n let s = [(1.0, x): 1]\n return 1\n}\n");
    let declaration = "const fn f<T>(x: T) -> i64 {\n let s = {x,}\n return 1\n}";
    clean(declaration);
    let checked = module(&format!(
        "{declaration}\nconst fn used() -> i64 => f(1.0)\n"
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/key.unstable");
    assert_eq!(checked.findings[0].primary, "f(1.0)");
}

// UNIT-8
#[test]
fn a_scalar_default_never_fits_a_list() {
    for (declaration, call) in [
        (
            "struct L<const N: i64> { v: list<i64, N> = \"a\" }",
            "const fn used() -> L<2> => L<2>()",
        ),
        (
            "struct H<T> { v: list<T, 2> = \"a\" }",
            "const fn used() -> H<i64> => H<i64>()",
        ),
        (
            "const fn k<T>(v: list<T, 2> = \"a\") -> i64 => 0",
            "const fn used() -> i64 => k<i64>()",
        ),
        (
            "const fn g<const N: i64>(v: list<i64, N> = \"a\") -> i64 => 0",
            "const fn used() -> i64 => g<2>()",
        ),
        ("struct S { v: i64 = \"a\" }", "const fn used() -> S => S()"),
    ] {
        once(declaration, call, "type/type.mismatch", "\"a\"");
    }
    clean(
        r#"const fn h<T>(v: T = "a") -> i64 => 0
struct G<T> { v: T = "a" }
struct L<const N: i64> requires N == 3 { v: list<i64, N> = [1, 2] }
const fn a() -> i64 => h<str>()
const fn b() -> G<str> => G<str>()
"#,
    );
}

// UNIT-8, EXPR-9
#[test]
fn a_fixed_outer_form_must_fit_a_generic_default() {
    for value in ["V(x: 1)", "(1, 2)"] {
        once(
            &format!(
                "struct V {{ x: i64 }}\nstruct L<const N: i64> {{ v: list<i64, N> = {value} }}"
            ),
            "const fn used() -> L<2> => L<2>()",
            "type/type.mismatch",
            value,
        );
    }
    once(
        "struct V { x: i64 }\nconst fn f<T>(v: list<T> = V(x: 1)) -> i64 => 0",
        "const fn used() -> i64 => f<i64>()",
        "type/type.mismatch",
        "V(x: 1)",
    );
    for (collection, literal) in [("list", "[1, 2]"), ("set", "{1, 2}")] {
        clean(&format!(
            "struct L<T> {{ v: {collection}<T> = {literal} }}\nconst fn used() -> L<i64> => L<i64>()\n"
        ));
    }
}

// EXPR-9, UNIT-8
#[test]
fn sequence_entries_must_fit_the_declared_collection() {
    for (collection, invalid, valid, empty) in [
        ("dict<str, T>", "{1, 2}", r#"{"a": 1}"#, "{:}"),
        ("set<T>", r#"{"a": 1}"#, "{1, 2}", "{,}"),
    ] {
        let declaration = |literal: &str| format!("struct D<T> {{ v: {collection} = {literal} }}");
        let call = "const fn used() -> D<i64> => D<i64>()";
        once(&declaration(invalid), call, "type/type.mismatch", invalid);
        for literal in [valid, empty] {
            clean(&format!("{}\n{call}\n", declaration(literal)));
        }
    }
}

// GEN-7c: the result annotation and the constructor are distinct applications.
fn two_applications(declaration: &str, call: &str, primary: &str) {
    for site in ["", call] {
        let checked = module(&format!("{declaration}\n{site}\n"));
        assert_eq!(checked.findings.len(), 2, "{}", checked.report);
        for fault in &checked.findings {
            assert_eq!(
                fault.code, "constraint/requires.unmet",
                "{}",
                checked.report
            );
            assert_eq!(fault.primary, primary, "{}", checked.report);
        }
    }
}

// GEN-7c
#[test]
fn a_callable_must_prove_the_struct_requirement() {
    let price = "struct Price<T> requires T in {i64, f64} { value: T }";
    two_applications(
        &format!("{price}\nconst fn make<U>(u: U) -> Price<U> => Price<U>(value: u)"),
        "const fn used() -> i64 => make(3).value",
        "Price<U>",
    );
    for condition in ["", " requires U in {str, i64}"] {
        once(
            &format!(
                "{price}\nconst fn make<U>(u: U) -> i64{condition} {{\n let p = Price<U>(value: u)\n return 1\n}}"
            ),
            "const fn used() -> i64 => make(\"x\")",
            "constraint/requires.unmet",
            "Price<U>",
        );
    }
    clean(&format!(
        "{price}\nconst fn make<U>(u: U) -> Price<U> requires U in {{i64, f64}} => Price<U>(value: u)\nconst fn used() -> Price<i64> => make(3)\n"
    ));
    once(
        "struct W<const K: i64> requires K != 0 { value: i64 }
const fn make<const N: i64>() -> i64 => W<N>(value: 1).value",
        "const fn used() -> i64 => make<0>()",
        "constraint/requires.unmet",
        "W<N>",
    );
}

// GEN-7c.5, GEN-17: a type pack index is written with a named key.
#[test]
fn a_guaranteed_pack_member_needs_proof_at_both_applications() {
    let head = "const ZERO: i64 = 0
struct Price<T> requires T in {i64, f64} { value: T }
const fn make<...Ts{1}>(x: tuple<...Ts>) -> Price<Ts[ZERO]>";
    let body = "=> Price<Ts[ZERO]>(value: x[0])";
    let call = "const fn used() -> i64 => make((3,)).value";
    two_applications(&format!("{head} {body}"), call, "Price<Ts[ZERO]>");
    clean(&format!(
        "{head} requires each U in types(Ts) {{ U in {{i64, f64}} }} {body}\n{call}\n"
    ));
}

// GEN-7l, ERR-9: inference retains the argument that supplies T.
#[test]
fn a_retained_constant_input_is_checked_once() {
    let level = "const fn level<T>(const n: T) -> i64 => 0";
    once(
        &format!("{level}\nconst fn bad() -> i64 => level(10 // 0)"),
        "const fn used() -> i64 => bad()",
        "type/constant.failure",
        "10 // 0",
    );
    let relay = format!("{level}\nconst fn relay<const K: i64>() -> i64 => level(10 // K)\n");
    clean(&relay);
    clean(&format!("{relay}const fn good() -> i64 => relay<2>()\n"));
    let checked = module(&format!("{relay}const fn bad() -> i64 => relay<0>()\n"));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/constant.failure");
    assert_eq!(checked.findings[0].primary, "relay<0>()");
}

// GEN-7l, ERR-9
#[test]
fn failures_at_required_constants_wait_only_for_the_values_they_need() {
    for body in [
        "const fn relay<const K: i64>() -> i64 => level(10 // K)",
        "const fn relay<const K: i64>() -> i64 {\n switch 1 {\n case 10 // K: return 1\n default: return 0\n }\n}",
        "struct Part<const K: i64> { x: i64 = 10 // K }\nconst fn relay<const K: i64>() -> i64 => Part<K>().x",
    ] {
        let source = format!("const fn level(const n: i64) -> i64 => n\n{body}\n");
        clean(&source);
        clean(&format!("{source}const fn good() -> i64 => relay<2>()\n"));
        let checked = module(&format!("{source}const fn bad() -> i64 => relay<0>()\n"));
        assert_eq!(checked.findings.len(), 1, "{body}\n{}", checked.report);
        assert_eq!(
            checked.findings[0].code, "type/constant.failure",
            "{}",
            checked.report
        );
    }
    once(
        "const fn level(const n: i64) -> i64 => n\nconst fn bad() -> i64 => level(10 // 0)",
        "const fn used() -> i64 => bad()",
        "type/constant.failure",
        "10 // 0",
    );
}

// GEN-7b, GEN-7c
#[test]
fn listed_values_decide_computed_options_and_expression_types() {
    once(
        "operator step(v: i64) -> i64
impl const fn step<const m: i64>(v: i64) -> i64 requires m == 0 => v
const fn relay<const X: i64>(v: i64) -> i64 requires X in {1, 2} => step(v, m: X - 1)",
        "const fn bad() -> i64 => relay<2>(5)",
        "operator/operator.no_candidate",
        "step",
    );
    clean(
        "operator step(v: i64) -> i64
impl const fn step<const m: i64>(v: i64) -> i64 requires m in {0, 1} => v
const fn relay<const X: i64>(v: i64) -> i64 requires X in {1, 2} => step(v, m: X - 1)
const fn good() -> i64 => relay<2>(5)\n",
    );
    clean(
        "const fn takes<const N: i64>() -> i64 requires type(N) in {i64, str} => 1
const fn relay<const M: i64>() -> i64 => takes<M + 1>() + takes<-M>()
const fn good() -> i64 => relay<1>()\n",
    );
}

// GEN-7p, ERR-9
#[test]
fn an_instance_error_precedes_the_enclosing_constant_check() {
    let declarations = "operator amb<A, B>(a: A, b: B) -> i64
impl const fn amb<B>(a: i64, b: B) -> i64 => 1
impl const fn amb<A>(a: A, b: i64) -> i64 => 2
impl const fn amb<A, B>(a: A, b: B) -> i64 => 3
const fn pair<T>(a: T, b: T) -> i64 => amb(a, b)
const fn id<const N: i64>() -> i64 => N
";
    for argument in ["pair(1, 1)", "pair(1, 1) + 1"] {
        let checked = module(&format!(
            "{declarations}const fn wrong() -> i64 => id<{argument}>()\n"
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:3:15 warning/operator.candidates_tie GEN-6",
                "m.hgl:4:15 warning/operator.candidates_tie GEN-6",
                "m.hgl:8:31 operator/operator.ambiguous GEN-5",
            ],
            "{}",
            checked.report
        );
        assert_eq!(checked.findings[2].primary, "pair(1, 1)");
    }
}

// GEN-9, GEN-9a
#[test]
fn property_domains_must_be_concrete_and_identities_constant() {
    // GEN-1, GEN-8: the identity may read a generic constant even
    // though the domain itself must be concrete.
    clean(
        "operator total<const N: i64>(l: i64, r: i64) -> i64 requires N == 3
    properties<i64> { identity = N }\n",
    );
    for domain in [
        "list<i64, n>",
        "list<i64, n + 1>",
        "tuple<list<i64, n>, i64>",
        "W<n>",
    ] {
        once(
            &format!(
                "struct W<const K: i64> {{ v: i64 }}\noperator joined<T, const n: i64>(l: T, r: T) -> T properties<{domain}> {{ associative }}\nimpl const fn joined<T, const n: i64>(l: T, r: T) -> T => l"
            ),
            "const fn used() -> i64 => joined(1, 2, n: 3)",
            "type/property.domain",
            domain,
        );
    }
    for (identity, code) in [
        ("l", "type/type.mismatch"),
        ("1 // 0", "type/constant.failure"),
    ] {
        once(
            &format!(
                "operator taken(l: i64, r: i64) -> i64 properties<i64> {{ identity = {identity} }}\nimpl const fn taken(l: i64, r: i64) -> i64 => l + r"
            ),
            "const fn used() -> i64 => taken(1, 2)",
            code,
            identity,
        );
    }
}

// GEN-2a, GEN-10e
#[test]
fn a_struct_name_in_a_requirement_needs_its_arguments() {
    for condition in [
        "each T in field_types(Box) { T == str }",
        "any T in field_types(Box) { T == str }",
        "S == Box",
        "S in {Box, i64}",
    ] {
        once(
            &format!(
                "struct Box<T> {{ value: T }}\nconst fn boxed<S>(value: S) -> i64 requires {condition} => 2"
            ),
            "const fn used() -> i64 => boxed(1)",
            "type/generic.argument_count",
            "Box",
        );
    }
    clean(
        "struct Window<const N: i64 = 1> { value: str }
const fn boxed<S>(value: S) -> i64 requires each T in field_types(Window) { T == str } => 2
const fn used() -> i64 => boxed(1)\n",
    );
}

// GEN-10h, GEN-7b
#[test]
fn two_negations_keep_positive_field_and_operand_evidence() {
    clean(
        r#"operator leaf<T>(v: T) -> str
impl const fn leaf(v: i64) -> str => "i"
struct Row { value: i64 }
const fn all<S>(v: S) -> str
    requires !(S in abstract struct || !(each T in field_types(S) { leaf(T) -> str }))
{
    var out = ""
    for name, field in v { out += leaf(field) }
    return out
}
const fn direct<T>(v: T) -> str requires !!(leaf(T) -> str) => leaf(v)
const fn listed<T>(v: T) -> str requires !!(T in {i64}) => leaf(v)
const fn used() -> str => all(Row(value: 1)) + direct(2) + listed(3)
"#,
    );
}

/// GEN-3, GEN-8a.3, ERR-9: only an admitted request reaches the body
/// (TYPE-1). A written `any` fills a slot even without a standalone instance.
#[test]
fn instantiate_checks_requires_before_pack_keys() {
    let source = r#"const fn pack_set<T, ...Ts>() -> i64
    requires T == str {
    for k in arg_keys(Ts) {
        if T is i64 && k == 0 { let s: set<Ts[k]>? = null }
    }
    return 0
}
instantiate pack_set<i64, f64, i64>
"#;
    for last in ["i64", "any"] {
        let rejected = module(&source.replace("f64, i64>", &format!("f64, {last}>")));
        assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
        assert_eq!(rejected.findings[0].code, "constraint/requires.unmet");
    }
    let admitted = module(&source.replace("requires T == str", "requires T == i64"));
    assert_eq!(admitted.findings.len(), 1, "{}", admitted.report);
    assert_eq!(admitted.findings[0].code, "type/key.unstable");
}

/// GEN-8a.3: a fixed argument of `any` is written, while `_` stays open.
#[test]
fn instantiate_distinguishes_any_from_an_open_slot() {
    let checked = module(
        r#"const fn choose<T, U>() -> i64 requires T == str => 0
instantiate choose<i64, any>
instantiate choose<i64, _>
instantiate choose<str, any>
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
    assert!(checked.modules()[0].instantiation_requests.is_empty());
}

/// GEN-7a (D1), GEN-10b, TYPE-7: a call in a generic graph whose value pack
/// is known waits for no instance. Its faults are the declaration's, told
/// once whether the graph is called or not (#2077).
#[test]
fn a_known_value_pack_is_judged_where_the_call_is_written() {
    let head = "enum Side { buy, sell }\n\
        native const fn f<U, ...Ps>(extra: U, tags: list<U>, xs: ...Ps) -> bool \
        requires any T in types(Ps) { T == tuple<U, i64> }\n";
    for (call, expected) in [
        ("f(.buy, [], (Side.sell, 1))", None),
        ("f(.buy, [.sell], (Side.sell, 1))", None),
        (
            "f(.buy, [], 1)",
            Some("m.hgl:5:8 constraint/requires.unmet"),
        ),
        (
            "f(.nope, [], (Side.sell, 1))",
            Some("m.hgl:5:11 name/member.unknown"),
        ),
    ] {
        for calls in ["", "fn run_it() -> bool => wrapper(1)\n"] {
            let checked = module(&format!(
                "{head}fn wrapper<T>(const input: T) -> bool {{\nreturn {call}\n}}\n{calls}"
            ));
            let found = checked.summary();
            match expected {
                None => assert!(found.is_empty(), "{call}\n{}", checked.report),
                Some(expected) => assert!(
                    matches!(found.as_slice(), [only] if only.starts_with(expected)),
                    "{call}\n{}",
                    checked.report
                ),
            }
        }
    }
}

/// GEN-7a.4, GEN-10b: nor does one given a function, or a kept argument with
/// an operation, a block, an `if` or a call in it, where none names a generic
/// parameter. One that reads the enclosing parameter waits (#2077).
#[test]
fn a_call_that_names_no_generic_parameter_is_judged_where_it_is_written() {
    let head = "const fn twice(v: i64) -> i64 => v * 2\n\
        native const fn f<U, ...Ps>(tags: list<U>, n: i64, cb: const fn(i64) -> i64, xs: ...Ps) -> bool \
        requires any T in types(Ps) { T == tuple<U, i64> }\n";
    for (tags, count, callback) in [
        ("[]", "1", "twice"),
        ("[]", "1", "fn(v) => v + 1"),
        ("[]", "1 + 2", "twice"),
        ("[]", "twice(3)", "twice"),
        ("{ [] }", "1", "twice"),
        ("if true { [] } else { [] }", "1", "twice"),
    ] {
        for calls in ["", "fn run_it() -> bool => wrapper(1)\n"] {
            let source = |pack: &str| {
                format!(
                    "{head}fn wrapper<T>(const input: T) -> bool {{\n\
                     return f({tags}, {count}, {callback}, {pack})\n}}\n{calls}"
                )
            };
            let checked = module(&source("(\"a\", 1)"));
            assert!(checked.findings.is_empty(), "{}", checked.report);
            let checked = module(&source("1"));
            assert!(
                matches!(checked.summary().as_slice(), [only]
                    if only.starts_with("m.hgl:5:8 constraint/requires.unmet")),
                "{}",
                checked.report
            );
        }
    }
    let waits = format!(
        "{head}fn wrapper<T>(const input: T) -> bool {{\nreturn f([], 1, twice, input)\n}}\n"
    );
    let checked = module(&waits);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-8a.3, GEN-2d, GEN-3c, TYPE-1: a request's keys are judged with what it
/// takes for the parameters it leaves out.
#[test]
fn instantiate_checks_the_keys_of_completed_arguments() {
    let source = "\
const fn bad<T, U>() -> i64
    requires U == T
{
    let s: set<U>? = null
    return 0
}
instantiate bad<GIVEN>
";
    let rejected = module(&source.replace("GIVEN", "f64"));
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].code, "type/key.unstable");
    assert_eq!(rejected.findings[0].at, "m.hgl:8:13");
    clean(&source.replace("GIVEN", "i64"));
    // An operator's default leaves nothing open either.
    let keyed = "\
operator keyed<T, const n: i64 = 3>(x: set<T>) -> i64
impl const fn keyed<T, const n: i64>(x: set<T>) -> i64 => n
instantiate keyed<GIVEN>
";
    let rejected = module(&keyed.replace("GIVEN", "f64"));
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].code, "type/key.unstable");
    clean(&keyed.replace("GIVEN", "i64"));
    // So does what `requires` binds from that default.
    let bound = "\
operator bound<T, const n: i64 = 3, const m: i64>(x: set<T>) -> list<i64, m> requires m == n + 1
impl const fn bound<T, const n: i64, const m: i64>(x: set<T>) -> list<i64, m> => [for i in 0..<m: i]
instantiate bound<GIVEN>
";
    let rejected = module(&bound.replace("GIVEN", "f64"));
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].code, "type/key.unstable");
    assert_eq!(rejected.findings[0].at, "m.hgl:4:13");
    clean(&bound.replace("GIVEN", "i64"));
}

/// GEN-2d, GEN-3c, GEN-8a.3: what an admitted candidate's equalities bind
/// closes the request too, but not a parameter that `_` retains.
#[test]
fn instantiate_checks_the_keys_of_arguments_a_candidate_completes() {
    let source = "\
operator step<T, const a: i64 = 1, const b: i64, const c: i64, const d: i64>(x: set<T>) -> i64
    requires b == a + 1 && d == c + 1
impl const fn step<T, const a: i64, const b: i64, const c: i64, const d: i64>(x: set<T>) -> i64
    requires c == b + 1
=> d
instantiate step<GIVEN>
";
    let rejected = module(&source.replace("GIVEN", "f64"));
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].code, "type/key.unstable");
    assert_eq!(rejected.findings[0].at, "m.hgl:7:13");
    clean(&source.replace("GIVEN", "i64"));
    clean(&source.replace("GIVEN", "f64, 1, 2, _"));
}

/// GEN-3c, GEN-8a.3: an equality still decides a value that a type in the
/// candidate's signature fixes too. A value that follows only from that type
/// is as open as the type leaves it: the request does not write either.
#[test]
fn an_equality_closes_a_request_beside_a_type_the_candidate_fixes() {
    let source = "\
operator step<T, const a: i64 = 1, const b: i64, const c: i64, const d: i64>(x: set<T>) -> list<i64, d>
    requires PUBLIC
impl const fn step<T, const a: i64, const b: i64, const c: i64, const d: i64>(x: set<T>) -> list<i64, 4>
    requires OWN
=> [d, d, d, d]
instantiate step<f64>
";
    for (public, own, closed) in [
        ("b == a + 1 && d == c + 1", "c == b + 1", true),
        ("b == a + 1", "c == b + 1 && d == c + 1", true),
        ("b == a + 1 && c == d - 1", "a == 1", false),
    ] {
        let checked = module(&source.replace("PUBLIC", public).replace("OWN", own));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        let expected: &[&str] = if closed { &["type/key.unstable"] } else { &[] };
        assert_eq!(codes, expected, "{public}, {own}\n{}", checked.report);
    }
}

/// GEN-8a.3, GEN-8b: a function's parameter after a pack is open unless its
/// `requires` or its default gives it. A named pack is never written.
#[test]
fn instantiate_judges_a_function_with_a_parameter_after_its_pack() {
    let source = "\
const fn keyed<T, ...Ts, AFTER>(x: set<T>, rest: ...Ts) -> i64 CONDITION => 1
instantiate keyed<GIVEN, str>
";
    let given = |after: &str, condition: &str, given: &str| {
        let source = source.replace("AFTER", after);
        source
            .replace("CONDITION", condition)
            .replace("GIVEN", given)
    };
    for (after, condition) in [
        ("U", "requires U == i64"),
        ("const n: i64 = 3", "requires n != 0"),
    ] {
        let rejected = module(&given(after, condition, "f64"));
        assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
        assert_eq!(rejected.findings[0].code, "type/key.unstable");
        clean(&given(after, condition, "i64"));
    }
    let unmet = module(&given("U", "requires U == i64 && T == str", "f64"));
    assert_eq!(unmet.findings.len(), 1, "{}", unmet.report);
    assert_eq!(unmet.findings[0].code, "constraint/requires.unmet");
    clean(&given("U", "requires U in {i64, str}", "f64"));

    let named = "\
const fn named<T, ...Fs>(x: set<T>, fields: ...{Fs}) -> i64 CONDITION => 1
instantiate named<f64>
";
    clean(&named.replace("CONDITION", "requires any V in types(Fs) { V == i64 }"));
    let unmet = module(&named.replace("CONDITION", "requires T == str"));
    assert_eq!(unmet.findings.len(), 1, "{}", unmet.report);
    assert_eq!(unmet.findings[0].code, "constraint/requires.unmet");
}

/// GEN-8a.3, GEN-8b: a pack takes every argument that is left, so a
/// parameter after it stays open however many the request writes.
#[test]
fn an_instantiate_request_leaves_a_parameter_after_a_pack_open() {
    let source = "\
operator keyed<T, ...Ts, U>(x: set<T>, rest: ...Ts) -> U CONDITION
impl const fn keyed<T, ...Ts>(x: set<T>, rest: ...Ts) -> i64 => 1
instantiate keyed<f64, i64, str>
";
    clean(&source.replace("CONDITION", "requires U in {i64, str}"));
    // One that `requires` binds is not open.
    let closed = module(&source.replace("CONDITION", "requires U == i64"));
    assert_eq!(closed.findings.len(), 1, "{}", closed.report);
    assert_eq!(closed.findings[0].code, "type/key.unstable");
}

/// GEN-8a.3: a request of a native function is judged as any other.
#[test]
fn instantiate_checks_the_requires_of_a_native_function() {
    let source = "\
native const fn native_fn<T>() -> i64 requires T == str
native const fn keyed<T>(x: set<T>) -> i64 requires T == str
instantiate native_fn<GIVEN>, keyed<GIVEN>
";
    for given in ["i64", "f64"] {
        let rejected = module(&source.replace("GIVEN", given));
        let codes: Vec<_> = rejected.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(
            codes, ["constraint/requires.unmet"; 2],
            "{}",
            rejected.report
        );
    }
    let admitted = module(&source.replace("GIVEN", "str"));
    assert!(admitted.findings.is_empty(), "{}", admitted.report);
    // Nothing is written for a body that another language has.
    assert!(admitted.modules()[0].instantiation_requests.is_empty());
}

/// GEN-8a.3: a request that leaves an argument open is not judged by its
/// `requires`, which could exclude it, so nothing is told of its keys.
#[test]
fn an_open_instantiate_request_leaves_its_requires_open() {
    let source = "\
const fn choose<T, U>() -> i64 requires T == str {
    let s: set<T>? = null
    return 0
}
operator keyed<T, U>(x: set<T>, y: U) -> i64 requires T in {f64, str}
impl const fn keyed<T, U>(x: set<T>, y: U) -> i64 => 1
";
    clean(&format!(
        "{source}instantiate choose<f64, _>, choose<f64>, keyed<f64, _>\n"
    ));
    let closed = module(&format!(
        "{source}instantiate choose<f64, i64>, keyed<f64, i64>\n"
    ));
    let codes: Vec<_> = closed.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["constraint/requires.unmet", "type/key.unstable"],
        "{}",
        closed.report
    );
}

/// GEN-7, GEN-8, OPS-2: the instance that a request makes, of a function or
/// of an operator's candidate, is checked at the request.
#[test]
fn a_requested_instance_is_checked_at_the_request() {
    let checked = module(
        "\
struct Money { cents: i64 }
struct Total { cents: i64 }
impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)
const fn summed<T>(value: T, zero: T) -> T
    requires add_(T, T)
=> {
    let s = value + zero == value
    value
}
const fn relayed<T>(value: T) -> T requires add_(T, T) => summed(value, value)
operator show<T>(x: T) -> i64
impl const fn show<T>(x: T) -> i64 requires add_(T, T) => {
    let s = x + x == x
    1
}
instantiate summed<Money>, summed<i64>, relayed<Money>, show<Money>
",
    );
    let found: Vec<_> = (checked.judging())
        .map(|finding| (finding.at.as_str(), finding.code.as_str()))
        .collect();
    let code = "operator/operator.no_candidate";
    assert_eq!(
        found,
        [
            ("m.hgl:17:13", code),
            ("m.hgl:17:41", code),
            ("m.hgl:17:57", code)
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("this call makes the instance `relayed<Money>`"),
        "{}",
        checked.report
    );
}

/// GEN-7, GEN-8: each request that asks for a faulty instance is told, while
/// lowering makes the instance once.
#[test]
fn a_repeated_request_is_checked_at_each_place() {
    let source = "\
struct Money { cents: i64 }
struct Total { cents: i64 }
impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)
const fn summed<T>(value: T) -> T requires add_(T, T) => {
    let s = value + value == value
    value
}
instantiate summed<GIVEN>
instantiate summed<GIVEN>, summed<GIVEN>
";
    let rejected = module(&source.replace("GIVEN", "Money"));
    let found: Vec<_> = (rejected.judging())
        .map(|finding| (finding.at.as_str(), finding.code.as_str()))
        .collect();
    let code = "operator/operator.no_candidate";
    assert_eq!(
        found,
        [
            ("m.hgl:9:13", code),
            ("m.hgl:10:13", code),
            ("m.hgl:10:28", code)
        ],
        "{}",
        rejected.report
    );
    let admitted = module(&source.replace("GIVEN", "i64"));
    assert!(admitted.findings.is_empty(), "{}", admitted.report);
    assert_eq!(admitted.modules()[0].instantiation_requests.len(), 1);
}

/// OPS-2, GEN-7: core's structural `==` calls the equality that a program
/// declares for a part's type, whose instance is checked at the comparison.
#[test]
fn a_structural_comparison_checks_the_equalities_of_its_parts() {
    // `module` writes the first line of the fixture itself.
    let held = include_str!("../../../../hgl_cli/tests/fixtures/m.part_equality.hgl");
    let held = held.strip_prefix("module m\n").expect("the module");
    let head = format!("{held}struct Pair<T> {{ held: Held<T> }}\n");
    for compared in [
        "a: Pair<Money>, b: Pair<Money>",
        "a: list<Pair<Money>>, b: list<Pair<Money>>",
        "a: Held<Money>, b: Held<Money>?",
        "a: Held<Money>?, b: Held<Money>?",
    ] {
        let checked = module(&format!(
            "{head}const fn same({compared}) -> bool => a == b\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{compared}\n{}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert!(finding.at.starts_with("m.hgl:13:"), "{}", checked.report);
        clean(&format!(
            "{head}const fn same({}) -> bool => a == b\n",
            compared.replace("Money", "i64")
        ));
    }
}

/// GEN-7, GEN-16, OPS-2: a required comparison reaches the declared
/// equality of a field only when the generic body uses the requirement.
#[test]
fn a_required_comparison_checks_the_equalities_of_its_parts() {
    let held = include_str!("../../../../hgl_cli/tests/fixtures/m.part_equality.hgl");
    let held = held.strip_prefix("module m\n").expect("the module");
    let source = format!(
        "{held}struct Pair<T> {{ held: Held<T> }}\n\
         const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) => a == b\n\
         const fn compares_it(pair: Pair<Money>) -> bool => same(pair, pair)\n"
    );
    let checked = module(&source);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let fault = &checked.findings[0];
    assert_eq!(fault.code, "operator/operator.no_candidate");
    assert_eq!(fault.primary, "same(pair, pair)");
    clean(&source.replace("Pair<Money>", "Pair<i64>"));
    // GEN-16i: the unused requirement warns without calling the field's equality.
    let unused = module(&source.replace("=> a == b", "=> true"));
    assert_eq!(unused.findings.len(), 1, "{}", unused.report);
    assert_eq!(unused.findings[0].code, "warning/requires.unused");
}
