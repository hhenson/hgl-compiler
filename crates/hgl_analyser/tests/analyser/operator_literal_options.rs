//! Candidate-local literal readings with operator options (GEN-2, GEN-5, GEN-6).

use crate::common;

use common::{check, module};

/// No findings.
const NONE: [&str; 0] = [];

const DECLARATIONS: &str = concat!(
    "module m\n",
    "operator n2<L, C, const on: bool = true>(items: C, zero: L? = null) -> L\n",
    "impl const fn n2<V, const on: bool = true>(items: list<V>, zero: V? = null) -> V requires on => items[0]\n",
    "operator n1<L, C>(items: C, zero: L? = null) -> L\n",
    "impl const fn n1<V>(items: list<V>, zero: V? = null) -> V => items[0]\n",
    "operator plus<T>(a: T, b: T) -> T properties<f64> { associative }\n",
    "impl const fn plus(a: f64, b: f64) -> f64 => a + b\n",
    "impl const fn plus(a: i64, b: i64) -> i64 => a + b\n",
    "const fn fsub(a: f64, b: f64) -> f64 => a - b\n",
    "operator tc<L, R, C, const on: bool = true>(f: const fn(L, R) -> L, items: C, zero: L? = null) -> L\n",
    "impl const fn tc<V, const on: bool = true>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V requires on => f(items[0], items[1])\n",
    "operator t0<L, R, C>(f: const fn(L, R) -> L, items: C, zero: L? = null) -> L\n",
    "impl const fn t0<V>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V => f(items[0], items[1])\n",
    "operator red<L, R, C, const law: bool = associative(f)>(f: const fn(L, R) -> L, items: C, zero: L? = null) -> L\n",
    "impl const fn red<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V requires law => f(items[0], items[1])\n",
    "impl const fn red<L, R, const law: bool = associative(f)>(f: const fn(L, R) -> L, items: list<R>, zero: L) -> L requires !law => f(f(zero, items[0]), items[1])\n",
    "operator o1<L, R, C>(f: const fn(L, R) -> L, items: C, zero: L? = null) -> L\n",
    "impl const fn o1<L, R>(f: const fn(L, R) -> L, items: list<R>, zero: L) -> L => f(f(zero, items[0]), items[1])\n",
);

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_literal_seed_takes_the_candidate_type_with_or_without_an_option() {
    // GEN-2, GEN-6: items decide V before zero, which is a widened literal.
    for operator in ["n1", "n2", "n2{on: true}"] {
        for seed in ["1", "-1"] {
            let call = format!("{operator}([1.5, 2.0], {seed})");
            let checked = check(&[(
                "m.hgl",
                &format!("{DECLARATIONS}test observed {{ assert {call} == 1.5 }}\n"),
            )]);
            assert!(!checked.rejected, "{call}: {}", checked.report);
        }
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn function_arguments_keep_candidate_local_literal_widening() {
    // GEN-2, GEN-6, FN-17: callbacks and options do not fix the seed as i64.
    for call in [
        "t0(plus, [1.5, 2.0], 1)",
        "t0(fn(a, b) => a + b, [1.5, 2.0], 1)",
        "tc(plus, [1.5, 2.0], 1)",
        "tc(fn(a, b) => a + b, [1.5, 2.0], 1)",
        "tc{on: true}(plus, [1.5, 2.0], 1)",
        "red(plus, [1.5, 2.0], 1)",
    ] {
        let checked = check(&[(
            "m.hgl",
            &format!("{DECLARATIONS}test observed {{ assert {call} == 3.5 }}\n"),
        )]);
        assert!(!checked.rejected, "{call}: {}", checked.report);
    }
}

#[test]
fn a_named_function_still_decides_its_types_before_a_later_literal() {
    // GEN-2, FN-17: d12/o1 is an existing success, not another fix to make.
    for call in ["o1(fsub, [1.5, 2.0], 10)", "red(fsub, [1.5, 2.0], 10)"] {
        let checked = check(&[(
            "m.hgl",
            &format!("{DECLARATIONS}test observed {{ assert {call} == 6.5 }}\n"),
        )]);
        assert!(!checked.rejected, "{call}: {}", checked.report);
    }
}

#[test]
fn the_same_literal_reading_is_used_in_a_graph() {
    // GEN-2, GEN-6: graph selection gives the literal its candidate's type too.
    for operator in ["n1", "n2", "n2{on: true}"] {
        let checked = check(&[(
            "m.hgl",
            &format!(
                "{DECLARATIONS}fn graph_value(items: list<f64>) -> f64 {{ let selected = {operator}(items, 1)\n return selected }}\n"
            ),
        )]);
        assert!(!checked.rejected, "{operator}: {}", checked.report);
    }
}

#[test]
fn widening_does_not_override_written_types_or_turn_a_variable_into_a_literal() {
    // GEN-2, GEN-5, GEN-6: only literals widen; explicit requests and gates hold.
    for body in [
        "test rejected { assert n2<i64>([1.5, 2.0], 1) == 1 }",
        "test rejected { assert n2{on: false}([1.5, 2.0], 1) == 1.5 }",
        "const fn rejected(items: list<f64>, seed: i64) -> f64 => n2(items, seed)",
    ] {
        let checked = check(&[("m.hgl", &format!("{DECLARATIONS}{body}\n"))]);
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == "operator/operator.no_candidate"),
            "{}",
            checked.report
        );
    }
}

#[test]
fn an_output_default_keeps_its_shape_without_fixing_a_literal_element_type() {
    // GEN-2, GEN-6, GEN-8: size still selects the result, while the
    // integer literal takes the chosen candidate's f64 parameter type.
    let source = concat!(
        "module m\n",
        "operator window<T, const size: i64 = 3>(value: T) -> list<T, size>\n",
        "impl const fn window(value: f64) -> list<f64, 3> => [value, value, value]\n",
        "impl const fn window(value: f64) -> list<f64, 5> => [value, value, value, value, value]\n",
        "test defaults { let three = window(1)\n assert three == [1.0, 1.0, 1.0]\n",
        "let five = window{size: 5}(1)\n assert five == [1.0, 1.0, 1.0, 1.0, 1.0] }\n",
    );
    let checked = check(&[("m.hgl", source)]);
    assert!(!checked.rejected, "{}", checked.report);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn dependent_generic_defaults_keep_their_call_diagnostics() {
    // GEN-13: a default is checked at the type the call resolves,
    // including when the selected candidate never reads that option.
    for reads_default in [false, true] {
        for (ty, argument, setup) in [
            ("i64", "1", ""),
            ("f64", "1.0", ""),
            ("i64", "typed", "let typed: i64 = 1\n"),
        ] {
            let candidate = if reads_default {
                format!(
                    "impl const fn choose<const fallback: {ty}>(value: {ty}) -> {ty} => fallback\n"
                )
            } else {
                format!("impl const fn choose(value: {ty}) -> {ty} => value\n")
            };
            let source = format!(
                "module m\noperator choose<T, const fallback: T = \"x\">(value: T) -> T\n{candidate}test observed {{ {setup}let picked = choose({argument}) }}\n"
            );
            let checked = check(&[("m.hgl", &source)]);
            assert_eq!(
                checked.findings.len(),
                1,
                "{reads_default}/{argument}: {}",
                checked.report
            );
            let finding = &checked.findings[0];
            assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
            assert_eq!(finding.rule, "GEN-13", "{}", checked.report);
            assert_eq!(
                finding.message,
                format!(
                    "this leaves `fallback` to its default, a `str`, and `fallback` is `{ty}` here"
                )
            );
        }
    }
}

#[test]
fn public_generic_defaults_and_explicit_overrides_keep_their_checks() {
    // GEN-13, EXPR-5: public default checks keep the literal reading;
    // an integer default can also fit the selected float candidate,
    // and explicit values do not take the invalid declared default.
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator floating<T, const fallback: T = 1>(value: T) -> T\n",
            "impl const fn floating(value: f64) -> f64 => value\n",
            "operator overridden<T, const fallback: T = \"x\">(value: T) -> T\n",
            "impl const fn overridden(value: i64) -> i64 => value\n",
            "test observed { let widened = floating(1)\n",
            "let named = overridden{fallback: 7}(1)\n",
            "let positional = overridden<i64, 7>(1) }\n",
        ),
    )]);
    assert!(!checked.rejected, "{}", checked.report);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn options_preserve_every_literal_form_and_its_diagnostics() {
    // GEN-5, GEN-6: an unrelated option neither requests a preliminary
    // result type nor changes which candidate reads the arguments.
    let scalar =
        "operator op<L@O>(value: L) -> L\nimpl const fn op@C(value: f64) -> f64@R => value\n";
    let integer =
        "operator op<L@O>(value: L) -> L\nimpl const fn op@C(value: i64) -> i64@R => value\n";
    let list = "operator op<L@O>(items: list<L>) -> L\nimpl const fn op@C(items: list<f64>) -> f64@R => items[0] + 0.5\n";
    let callback = "operator op<L@O>(zero: L, f: const fn(L, L) -> L) -> L\nimpl const fn op@C(zero: f64, f: const fn(f64, f64) -> f64) -> f64@R => f(zero, zero)\n";
    let seeded = "operator op<L, C@O>(items: C, zero: L? = null) -> L\nimpl const fn op<V@O>(items: list<V>, zero: V? = null) -> V@R => items[0]\n";
    let plus = "operator plus<T>(a: T, b: T) -> T\nimpl const fn plus(a: f64, b: f64) -> f64 => a + b\nimpl const fn plus(a: i64, b: i64) -> i64 => a + b\n";
    for (declarations, call, admitted) in [
        (scalar, "op(3)", true),
        (scalar, "op(-3)", true),
        (scalar, "op((3))", true),
        (scalar, "op(1.5)", true),
        (scalar, "op(value: 3)", true),
        (integer, "op(1.5)", false),
        (list, "op([1, 2])", true),
        (list, "op([1.0, 2.0])", true),
        (list, "op(items: [1, 2])", true),
        (callback, "op(3, plus)", true),
        (callback, "op(3, add_)", true),
        (callback, "op(3, fn(a, b) => a + b)", true),
        (callback, "op(f: add_, zero: 3)", true),
        (seeded, "op([1.5, 2.0], 1)", true),
        (seeded, "op([1, 2], 0.5)", false),
    ] {
        let mut outcomes = Vec::new();
        for mode in 0..3 {
            let option = if mode == 0 {
                ""
            } else {
                ", const on: bool = true"
            };
            let generic = if mode == 0 {
                ""
            } else {
                "<const on: bool = true>"
            };
            let requires = if mode == 0 { "" } else { " requires on" };
            let declarations = declarations
                .replace("@O", option)
                .replace("@C", generic)
                .replace("@R", requires);
            let call = if mode == 2 {
                call.replace("op(", "op{on: true}(")
            } else {
                call.to_string()
            };
            let source =
                format!("module m\n{plus}{declarations}test observed {{ let picked = {call} }}\n");
            let checked = check(&[("m.hgl", &source)]);
            assert_eq!(
                !checked.rejected, admitted,
                "mode {mode}/{call}: {}",
                checked.report
            );
            outcomes.push(
                checked
                    .findings
                    .into_iter()
                    .map(|f| (f.code, f.rule, f.message))
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(outcomes[0], outcomes[1], "{call}");
        // A written option is listed among the supplied arguments;
        // account for that entry while preserving the failure itself.
        let explicit: Vec<_> = outcomes[0]
            .iter()
            .map(|(code, rule, message)| {
                (
                    code.clone(),
                    *rule,
                    message.replace(" takes ", " takes `on: bool`, "),
                )
            })
            .collect();
        assert_eq!(explicit, outcomes[2], "{call}");
    }
}

#[test]
fn a_reflected_pack_requirement_keeps_the_literals_public_type() {
    // GEN-3, GEN-17: T remains i64 while the function reflects its named pack.
    let checked = check(&[(
        "m.hgl",
        r#"module m
const fn scaled(price: f64) -> f64 => price
operator rr<T, ...Ps, ...As>(seed: T, f: const fn(...{Ps}) -> f64, args: ...{As for f}) -> i64
    requires T in {i64} && each arg in arg_keys(As) { As[arg] == Ps[arg] }
impl const fn rr<...Ps, ...As>(seed: i64, f: const fn(...{Ps}) -> f64, args: ...{As for f}) -> i64
    requires each arg in arg_keys(As) { As[arg] == Ps[arg] } => 7
test observed { assert rr(1, scaled, price: 2.0) == 7 }
"#,
    )]);
    assert!(!checked.rejected, "{}", checked.report);
}

#[test]
fn a_float_default_does_not_erase_the_public_integer_literal_type() {
    // GEN-13: the full public inference still checks a dependent default.
    let checked = check(&[(
        "m.hgl",
        r#"module m
operator choose<T, const fallback: T = 2.5>(value: T) -> T
impl const fn choose(value: i64) -> i64 => value
test observed { let picked = choose(1) }
"#,
    )]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    assert_eq!(checked.findings[0].rule, "GEN-13");
}

#[test]
fn a_typed_input_keeps_its_binding_beside_a_contextual_argument() {
    // GEN-2, GEN-6: the typed first input fixes candidate admission,
    // although the second literal can widen under that candidate.
    for option in ["", ", const on: bool = true"] {
        for (candidate, admitted) in [("i64", true), ("f64", false)] {
            let source = format!(
                "module m\noperator mixed<T, U{option}>(value: T, other: U) -> bool\nimpl const fn mixed(value: {candidate}, other: f64) -> bool => true\nconst fn observed(value: i64) {{ let picked = mixed(value, 1) }}\n"
            );
            let checked = check(&[("m.hgl", &source)]);
            assert_eq!(
                !checked.rejected, admitted,
                "{option}/{candidate}: {}",
                checked.report
            );
            if !admitted {
                assert_eq!(checked.findings.len(), 1, "{}", checked.report);
                assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
            }
        }
    }
}

/// GEN-5, GEN-6, GEN-7: a literal in a generic declaration's body takes the
/// selected candidate's type, in a generic-dependent call and in a fully
/// concrete one, with or without a defaulted option (#3065).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn literal_calls_in_generic_bodies_are_admitted_with_or_without_an_option() {
    for body in [
        "const fn observed<V>(items: list<V>, seed: V) -> V requires V in {i64, f64} => op(items, seed) + op(items, 1)",
        "fn observed<V>(items: list<V>, seed: V) -> V requires V in {i64, f64} => op(items, seed) + op(items, 1)",
        "const fn observed<V>(unused: V) { let picked = op([1.5, 2.0], 1) }",
    ] {
        for option in [false, true] {
            let generic = if option {
                ", const on: bool = true"
            } else {
                ""
            };
            let requires = if option { " requires on" } else { "" };
            let source = format!(
                "module m\noperator op<L, C{generic}>(items: C, zero: L? = null) -> L\nimpl const fn op<V{generic}>(items: list<V>, zero: V? = null) -> V{requires} => items[0]\n{body}\n"
            );
            let checked = check(&[("m.hgl", &source)]);
            assert!(!checked.rejected, "{body}/{option}: {}", checked.report);
        }
    }
}

/// UNIT-8, GEN-2: inherited configuration defaults take the fitted
/// argument's type, including the payload of a nullable parameter.
#[test]
fn inherited_configuration_defaults_keep_the_fitted_literal_type() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
operator seed<T>() -> list<T>
impl const fn seed() -> list<i64> => [5]
impl const fn seed() -> list<f64> => [2.5]
operator plain<T>{initial: list<T> = seed<T>()}(item: T?) -> i64
    requires seed() -> list<T>
impl const fn plain{initial: list<i64>}(item: i64?) -> i64 => initial[0]
operator widened<T, const on: bool = true>{initial: list<T> = seed<T>()}(item: T?) -> f64
    requires seed() -> list<T>
impl const fn widened<const on: bool = true>{initial: list<f64>}(item: f64?) -> f64 requires on => initial[0]
const fn wrap<U>(unused: U) -> f64 => widened(1)
const fn override_seed<U>(unused: U) -> f64 => widened{initial: [3.5]}(1)
test observed { assert plain(1) == 5
    assert widened(1) == 2.5
    assert wrap(true) == 2.5
    assert override_seed(true) == 3.5 }
"#,
    )]);
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-2, GEN-5: a typed input fixes its generic in an output request,
/// even beside a literal flag. GEN-6 declaration validation is separate.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn typed_inputs_keep_result_requests_with_every_flag_spelling() {
    for call in [
        "fixed(value, true)",
        "fixed(value, flag)",
        "fixed(flag: true, value: value)",
        "fixed(value, !flag)",
        "fixed{on: true}(value, true)",
        "fixed{on: true}(value, flag)",
    ] {
        let source = format!(
            "module m\noperator fixed<T, const on: bool = true>(value: T, flag: bool) -> T\nimpl const fn fixed(value: i64, flag: bool) -> f64 => 2.5\ntest observed {{ let value: i64 = 3\nlet flag: bool = true\nlet picked = {call} }}\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        assert_eq!(checked.findings.len(), 2, "{call}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/impl.result");
        assert_eq!(checked.findings[1].code, "operator/operator.no_candidate");
        assert!(
            checked.findings[1].message.ends_with("and gives `i64`"),
            "{}",
            checked.report
        );
    }
}

/// GEN-2, GEN-5, GEN-6: writing one generic leaves a literal open for
/// candidate fitting, while a typed argument still fixes its own type.
#[test]
fn a_partial_written_generic_keeps_typed_requests_and_literal_widening() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
operator fx2<U, T>(flag: U, value: T) -> T
impl const fn fx2(flag: bool, value: i64) -> f64 => 2.5
test observed {
    let value: i64 = 3
    let picked = fx2<bool>(true, value)
}
"#,
    )]);
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/impl.result");
    assert_eq!(checked.findings[1].code, "operator/operator.no_candidate");
    let checked = check(&[(
        "m.hgl",
        r#"module m
operator same2<U, T>(flag: U, value: T) -> T
impl const fn same2(flag: bool, value: f64) -> f64 => value + 0.5
test observed { assert same2<bool>(true, 1) == 1.5 }
"#,
    )]);
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, EXPR-9 and WRITE-7: report exactly the ambiguous literal in
/// a successful call. A typed input or sole viable reading needs no report.
/// ERR-10: the warning is the compiler's own (#4062), so it is not
/// catalogued and naming it to `@suppress_warning` is `warning.unknown`.
#[test]
fn a_viable_alternate_set_warns_at_the_selected_literal() {
    let checked = common::module(concat!(
        "operator pick<T>(x: T) -> i64\n",
        "impl const fn pick(x: list<i64, 2>) -> i64 => 1\n",
        "impl const fn pick(x: set<i64>) -> i64 => 2\n",
        "operator nested<T>(x: T) -> i64\n",
        "impl const fn nested(x: list<list<i64, 2>, 1>) -> i64 => 1\n",
        "impl const fn nested(x: list<set<i64>, 1>) -> i64 => 2\n",
        "const fn mixed() -> i64 => pick([1,2]) + nested([[3,4]])\n",
        "const fn specified() -> i64 => pick<set<i64>>([1,2])\n",
        "const fn only_set() -> i64 => pick([1,2,3])\n",
        "@suppress_warning(\"operator.sequence_reading\")\n",
        "const fn suppressed() -> i64 => pick([1,2])\n",
        "const fn only_list() -> i64 => pick([8,8])\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:33 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:8:50 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:9:47 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:10:36 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:11:19 name/warning.unknown ERR-10",
            "m.hgl:12:38 local:warning/operator.sequence_reading GEN-5",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("let members: set<i64> = {3,4}"),
        "{}",
        checked.report
    );
}

/// GEN-5: after choosing the bracket reading, parameter and result type fits
/// settle the integer literal's precision before candidate conditions run.
#[test]
fn exact_integer_fits_count_within_the_selected_sequence_reading() {
    let operator = "operator pick<X, N, const on:bool>(xs:X, n:N)->i64\n";
    let exact = "impl const fn pick<const on:bool>(xs:list<i64>, n:i64)->i64 requires on => 1\n";
    let list = "impl const fn pick<const on:bool>(xs:list<i64>, n:f64)->i64 => 2\n";
    let set = "impl const fn pick<const on:bool>(xs:set<i64>, n:f64)->i64 => 3\n";
    let calls = concat!(
        "const fn inline()->i64 => pick{on:false}([3,8],11)\n",
        "const fn stored(xs:list<i64>)->i64 => pick{on:false}(xs,11)\n",
        "const fn floated()->i64 => pick{on:false}([3,8],11.0)\n",
        "const fn enabled()->i64 => pick{on:true}([3,8],11)\n",
    );
    for implementations in [[exact, list, set], [set, list, exact]] {
        let checked = common::module(&[operator, &implementations.concat(), calls].concat());
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:6:27 operator/operator.no_candidate GEN-5",
                "m.hgl:7:39 operator/operator.no_candidate GEN-5",
                "m.hgl:8:43 local:warning/operator.sequence_reading GEN-5",
                "m.hgl:9:42 local:warning/operator.sequence_reading GEN-5",
            ],
            "{}",
            checked.report
        );
    }
}

/// GEN-5: an exact fit in a discarded set reading cannot block the widened
/// list. Its condition can also leave the list as the only admitted reading.
#[test]
fn a_disabled_set_type_fit_does_not_set_the_lists_precision() {
    let operator = "operator pick<X, N, const on:bool>(xs:X, n:N)->i64\n";
    let exact = "impl const fn pick<const on:bool>(xs:set<i64>, n:i64)->i64 requires on => 1\n";
    let list = "impl const fn pick<const on:bool>(xs:list<i64>, n:f64)->i64 => 2\n";
    let set = "impl const fn pick<const on:bool>(xs:set<i64>, n:f64)->i64 => 3\n";
    let call = "const fn chosen()->i64 => pick{on:false}([3,8],11)\n";
    let both = common::module(&[operator, exact, set, list, call].concat());
    assert_eq!(
        both.summary(),
        ["m.hgl:6:42 local:warning/operator.sequence_reading GEN-5"],
        "{}",
        both.report
    );
    let only = common::module(&[operator, exact, list, call].concat());
    assert!(only.findings.is_empty(), "{}", only.report);
}

/// GEN-5: an unresolved list tie cannot fall through to the set candidate.
/// Opposite choices at two independent arguments have no preferred ordering.
#[test]
fn tied_list_candidates_and_crossed_arguments_stay_ambiguous() {
    let checked = common::module(concat!(
        "operator tied<X,A,B>(x:X,a:A,b:B)->i64\n",
        "impl const fn tied(x:list<i64,2>,a:i64,b:any)->i64=>1\n",
        "impl const fn tied(x:list<i64,2>,a:any,b:i64)->i64=>2\n",
        "impl const fn tied(x:set<i64>,a:i64,b:i64)->i64=>3\n",
        "const fn first()->i64 => tied([8,13],1,2)\n",
        "operator crossed<A,B>(x:A,y:B)->i64\n",
        "impl const fn crossed(x:list<i64>,y:set<i64>)->i64=>1\n",
        "impl const fn crossed(x:set<i64>,y:list<i64>)->i64=>2\n",
        "const fn second()->i64 => crossed([1,2],[3,4])\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:26 operator/operator.ambiguous GEN-5",
            "m.hgl:10:27 operator/operator.ambiguous GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-9: constant string members must be distinct in a set. A
/// repeated member can still be read as a list without a choice warning.
#[test]
fn an_invalid_set_reading_does_not_warn_or_reject_a_valid_list() {
    let checked = common::module(concat!(
        "operator pick<T>(x:T)->i64\n",
        "impl const fn pick(x:list<str>)->i64 => 1\n",
        "impl const fn pick(x:set<str>)->i64 => 2\n",
        "const fn repeated()->i64 => pick([\"x\",\"x\"])\n",
        "const fn invalid()->i64 => pick<set<str>>([\"x\",\"x\"])\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:48 type/set.duplicate_member EXPR-9",],
        "{}",
        checked.report
    );
}

/// GEN-5: compare the complete combinations before numeric precision or
/// ordinary specificity. Either declaration order yields the same outcome.
#[test]
fn all_list_readings_dominate_crossed_ones_as_a_group() {
    let public = "operator mixed<A,B,C>(a:A,b:B,c:C)->i64\n";
    let first = "impl const fn mixed(a:list<i64>,b:set<i64>,c:i64)->i64 => 1\n";
    let second = "impl const fn mixed(a:set<i64>,b:list<i64>,c:f64)->i64 => 2\n";
    let both = "impl const fn mixed(a:list<i64>,b:list<i64>,c:f64)->i64 => 3\n";
    let call = "const fn value()->i64 => mixed([1],[2],7)\n";
    for (left, right) in [(first, second), (second, first)] {
        let checked = common::module(&[public, left, right, call].concat());
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:26 operator/operator.ambiguous GEN-5"],
            "{}",
            checked.report
        );
        let checked = common::module(&[public, left, right, both, call].concat());
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:6:32 local:warning/operator.sequence_reading GEN-5",
                "m.hgl:6:36 local:warning/operator.sequence_reading GEN-5",
            ],
            "{}",
            checked.report
        );
    }
}

/// ERR-15 selects the fewest result reads before GEN-5. A list
/// interpretation requiring an extra payload read cannot trigger WRITE-7.
#[test]
fn a_whole_result_precedes_a_competing_list_reading() {
    let checked = common::module(concat!(
        "operator pick<A,B>(xs:A,b:B)->i64\n",
        "impl const fn pick(xs:list<i64,1>,b:i64)->i64 => 1\n",
        "impl const fn pick(xs:set<i64>,b:result<i64,error>)->i64 => 2\n",
        "const fn kept(input:result<i64,error>)->i64 => pick([5],input)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:53 local:warning/sequence.braces_expected EXPR-9"],
        "{}",
        checked.report
    );
}

/// GEN-5, EXPR-9: a dictionary's key and value each supply context to
/// their own literal. The containing dictionary has no list/set choice.
#[test]
fn dictionary_keys_and_values_warn_at_the_inner_literal() {
    let checked = common::module(concat!(
        "operator table<T>(xs:T)->i64\n",
        "impl const fn table(xs:dict<str,list<i64>>)->i64 => 1\n",
        "impl const fn table(xs:dict<str,set<i64>>)->i64 => 2\n",
        "operator keyed<T>(xs:T)->i64\n",
        "impl const fn keyed(xs:dict<list<i64>,str>)->i64 => 1\n",
        "impl const fn keyed(xs:dict<set<i64>,str>)->i64 => 2\n",
        "const fn item()->i64 => table([\"a\": [1,2]])\n",
        "const fn key()->i64 => keyed([[3,4]: \"b\"])\n",
        "const fn wanted()->i64 => table<dict<str,set<i64>>>([\"a\": [1,2]])\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:31 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:8:37 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:9:30 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:9:31 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:10:53 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:10:59 local:warning/sequence.braces_expected EXPR-9",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-9, GEN-5: the public tuple supplies a list context for the
/// first slot. Its `any` slot still admits two collection readings.
#[test]
fn public_input_context_only_fixes_the_literals_it_types() {
    let checked = common::module(concat!(
        "operator pick<T>(xs:T)->i64\n",
        "impl const fn pick(xs:tuple<list<i64>,list<i64>>)->i64=>1\n",
        "impl const fn pick(xs:tuple<list<i64>,set<i64>>)->i64=>2\n",
        "const fn result_value()->i64 => pick<tuple<list<i64>,any>>(([1],[2]))\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:65 local:warning/operator.sequence_reading GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-8, EXPR-9: when only a set candidate is available for the
/// `any` slot, its reading succeeds without a competing list warning.
#[test]
fn a_written_tuple_member_leaves_its_any_sibling_open() {
    let checked = module(concat!(
        "operator pick<T>(xs:T)->i64\n",
        "impl const fn pick(xs:tuple<list<i64>,set<i64>>)->i64=>1\n",
        "const fn chosen()->i64 => pick<tuple<list<i64>,any>>(([1],[2]))\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:59 local:warning/sequence.braces_expected EXPR-9"],
        "{}",
        checked.report
    );
}

/// EXPR-9, GEN-5g: an `any` expects no collection, so brackets given to it
/// are a list, at any depth. That list ranks before a set (#2387).
#[test]
fn brackets_given_to_an_any_are_a_list_reading() {
    let checked = common::module(concat!(
        "operator pick<T>(x:T)->i64\n",
        "impl const fn pick(x:any)->i64=>1\n",
        "impl const fn pick(x:set<i64>)->i64=>2\n",
        "operator maybe<T>(x:T)->i64\n",
        "impl const fn maybe(x:set<i64>)->i64=>1\n",
        "impl const fn maybe(x:any?)->i64=>2\n",
        "operator nested<T>(x:T)->i64\n",
        "impl const fn nested(x:list<any>)->i64=>1\n",
        "impl const fn nested(x:list<set<i64>>)->i64=>2\n",
        "operator within<T>(x:T)->i64\n",
        "impl const fn within(x:any)->i64=>1\n",
        "impl const fn within(x:tuple<set<i64>,i64>)->i64=>2\n",
        "const fn plain()->i64=>pick([1,2])\n",
        "const fn nullable()->i64=>maybe([1,2])\n",
        "const fn entry()->i64=>nested([[1,2]])\n",
        "const fn position()->i64=>within(([1,2],3))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:29 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:15:33 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:16:32 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:17:35 local:warning/operator.sequence_reading GEN-5",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("read as a list (`list<i64>`) and a set reading also fits"),
        "{}",
        checked.report
    );
}

/// EXPR-9, GEN-5g: an any payload and a block tail that names a local
/// keep the default list ahead of the competing set (#2526).
#[test]
fn a_default_list_survives_a_tag_or_a_local_binding() {
    let checked = module(concat!(
        "operator pick<T>(x:T)->i64\n",
        "impl const fn pick(x:any)->i64=>1\n",
        "impl const fn pick(x:set<i64>)->i64=>2\n",
        "operator tagged<T>(x:T)->i64\n",
        "impl const fn tagged(x:result<any,error>)->i64=>1\n",
        "impl const fn tagged(x:result<set<i64>,error>)->i64=>2\n",
        "const fn payload()->i64=>tagged(ok([1]))\n",
        "const fn local()->i64=>pick({ let n = 1\n",
        "    [n,2] })\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:36 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:10:5 local:warning/operator.sequence_reading GEN-5",
        ],
        "{}",
        checked.report
    );
    assert_eq!(common::selected(&checked, "local"), ["pick(any)"]);
}

/// GEN-5g, CTRL-10: the explicit tuple fixes the first list only. The
/// second list needs the local binding from the block where it was read.
#[test]
fn an_explicit_tuple_keeps_the_block_default_in_its_any_slot() {
    let checked = module(concat!(
        "operator pick<T>(x:T)->i64\n",
        "impl const fn pick(x:tuple<list<i64>,any>)->i64=>1\n",
        "impl const fn pick(x:tuple<list<i64>,set<i64>>)->i64=>2\n",
        "const fn local()->i64=>pick<tuple<list<i64>,any>>(([1], { let j = 3\n",
        "    [j] }))\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:5 local:warning/operator.sequence_reading GEN-5"],
        "{}",
        checked.report
    );
}

/// EXPR-9, GEN-5g: brackets whose entries make no list are none at an `any`
/// either, and a set that its place supplies is no choice (#2387).
#[test]
fn an_any_reads_no_list_where_the_entries_make_none_or_the_set_is_given() {
    let checked = common::module(concat!(
        "operator pick<T>(x:T)->i64\n",
        "impl const fn pick(x:any)->i64=>1\n",
        "impl const fn pick(x:set<any>)->i64=>2\n",
        "const fn mixed()->i64=>pick([1,\"a\"])\n",
        "const fn empty()->i64=>pick([])\n",
        "const fn public()->i64=>pick<set<i64>>([1,2])\n",
        "const fn bound()->i64 {\n",
        "    let members: set<i64> = {1,2}\n",
        "    return pick(members)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:29 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:6:29 local:warning/sequence.braces_expected EXPR-9",
            "m.hgl:7:40 local:warning/sequence.braces_expected EXPR-9"
        ],
        "{}",
        checked.report
    );
}

/// GEN-5g, condition 3: an `any` beside a set at each of two arguments
/// crosses, as a list there does (#2387).
#[test]
fn any_readings_that_cross_stay_ambiguous() {
    let checked = common::module(concat!(
        "operator two<A,B,C>(a:A,b:B,c:C)->i64\n",
        "impl const fn two(a:any,b:set<i64>,c:i64)->i64=>1\n",
        "impl const fn two(a:set<i64>,b:any,c:any)->i64=>2\n",
        "const fn crossed()->i64=>two([1],[2],3)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:26 operator/operator.ambiguous GEN-5"],
        "{}",
        checked.report
    );
}

/// ERR-2 supplies the payload type from the candidate. GEN-5g compares
/// both literals together through EXPR-1 grouping around ERR-13 tags.
#[test]
fn tagged_payload_choices_follow_the_candidate_result_type() {
    let checked = common::module(concat!(
        "operator pick<A,B>(x:A,y:B)->i64\n",
        "impl const fn pick(x:result<list<i64>,error>,y:result<bool,set<i64>>)->i64=>1\n",
        "impl const fn pick(x:result<set<i64>,error>,y:result<bool,list<i64>>)->i64=>2\n",
        "const fn crossed()->i64=>pick(ok([1]),err([2]))\n",
        "const fn ok_call()->i64=>pick((ok)([1]),err([2]))\n",
        "const fn err_tag()->i64=>pick(ok([1]),(err)([2]))\n",
        "const fn selected()->i64=>pick<result<set<i64>,error>>(ok([1]),err([2]))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:26 operator/operator.ambiguous GEN-5",
            "m.hgl:6:26 operator/operator.ambiguous GEN-5",
            "m.hgl:7:26 operator/operator.ambiguous GEN-5",
            "m.hgl:8:59 local:warning/sequence.braces_expected EXPR-9",
        ],
        "{}",
        checked.report
    );
    let checked = common::module(concat!(
        "operator pick<A,B>(x:A,y:B)->i64\n",
        "impl const fn pick(x:result<list<i64>,error>,y:result<bool,set<i64>>)->i64=>1\n",
        "impl const fn pick(x:result<set<i64>,error>,y:result<bool,list<i64>>)->i64=>2\n",
        "impl const fn pick(x:result<list<i64>,error>,y:result<bool,list<i64>>)->i64=>3\n",
        "const fn both()->i64=>pick(ok([1]),err([2]))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:31 local:warning/operator.sequence_reading GEN-5",
            "m.hgl:6:40 local:warning/operator.sequence_reading GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-9: brace collections have a fixed outer interpretation, but
/// context-dependent bracketed keys, values and members stay eligible.
#[test]
fn brace_collections_compare_only_their_nested_bracketed_literals() {
    let checked = common::module(concat!(
        "operator pick<T>(v:T)->i64\n",
        "impl const fn pick(v:dict<list<i64>,set<i64>>)->i64=>1\n",
        "impl const fn pick(v:dict<set<i64>,list<i64>>)->i64=>2\n",
        "const fn crossed()->i64=>pick({[1]:[2]})\n",
        "operator bags<T>(v:T)->i64\n",
        "impl const fn bags(v:set<list<i64,2>>)->i64=>1\n",
        "impl const fn bags(v:set<set<i64>>)->i64=>2\n",
        "const fn inner()->i64=>bags({[1,2],})\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:26 operator/operator.ambiguous GEN-5",
            "m.hgl:9:30 local:warning/operator.sequence_reading GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-17: the comprehension's result supplies its element context.
#[test]
fn a_comprehension_compares_its_entry_and_leaves_the_iterable_alone() {
    let checked = common::module(concat!(
        "operator pick<T>(v:T)->i64\n",
        "impl const fn pick(v:result<list<list<i64>>,error>)->i64=>1\n",
        "impl const fn pick(v:result<list<set<i64>>,error>)->i64=>2\n",
        "const fn selected()->i64=>pick(ok([for j in [3,4]: [j,5]]))\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:52 local:warning/operator.sequence_reading GEN-5"],
        "{}",
        checked.report
    );
}

/// EXPR-9 recovery: a non-pair has no key, so it supplies none to
/// duplicate-key checking, grouped or called (#1618).
#[test]
fn recovered_dictionary_check_ignores_a_non_pair() {
    for (item, duplicates) in [(r#"f("a")"#, 0), (r#"("a")"#, 0)] {
        let source = format!(
            "module m\nconst fn f(x: str) -> str => x\n\
             const fn bad() -> dict<str, i64> => {{\"a\": 1, {item}}}\n"
        );
        let checked = common::check_broken(&[("m.hgl", &source)]);
        assert_eq!(checked.front_end_errors, 1);
        assert_eq!(
            checked
                .findings
                .iter()
                .filter(|finding| finding.code == "type/dict.duplicate_key")
                .count(),
            duplicates,
            "{}",
            checked.report
        );
    }
}

/// GEN-2b, GEN-6, FN-17: each candidate reads a callback with what its own
/// parameters make of an integer literal given beside it, not with the `i64`
/// the literal is alone, whether the call's place says the result or nothing
/// does (#823). The candidate's own parameters are decided in declared order:
/// where the literal's comes before the items, it decides an `i64`, as for the
/// same call of an operator or a function that takes no callback.
#[test]
fn a_literal_beside_a_callback_takes_the_candidates_type() {
    let declared = concat!(
        "operator ta<V, C>(f: fn(V, V) -> V, items: C, zero: V? = null) -> V\n",
        "impl const fn ta<V>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V =>\n",
        "    f(items[0], items[1])\n",
        "operator tb<V, C>(f: fn(V, V) -> V, zero: V, items: C) -> V\n",
        "impl const fn tb<V>(f: const fn(V, V) -> V, zero: V, items: list<V>) -> V => f(items[0], zero)\n",
        "operator tc<V, C>(zero: V, items: C) -> V\n",
        "impl const fn tc<V>(zero: V, items: list<V>) -> V => items[0]\n",
        "const fn plus<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
    );
    let no_candidate = ["m.hgl:10:22 operator/operator.no_candidate GEN-5"];
    let one = |text: &str, expected: &[&str]| {
        let checked = module(&format!("{declared}{text}\n"));
        assert_eq!(checked.summary(), expected, "{text}: {}", checked.report);
    };
    for callback in ["add_", "plus", "fn(a, b) => a + b"] {
        // Nothing but the arguments says what `V` is.
        for call in [
            format!("ta({callback}, [1.5, 2.0], 1) == 3.5"),
            format!("ta({callback}, [1.5, 2.0], -1) == 3.5"),
            format!("ta({callback}, [1, 2], 1) == 3"),
            format!("tb({callback}, 1, [1, 2]) == 2"),
            format!("tb({callback}, 1.0, [1.5, 2.0]) == 2.5"),
        ] {
            one(&format!("test given {{ assert {call} }}"), &NONE);
        }
        one(
            &format!("test given {{ let x = tb({callback}, 1, [1.5, 2.0]) }}"),
            &no_candidate,
        );
        // The call's place says it first.
        for call in [
            format!("ta({callback}, [1.5, 2.0], 1)"),
            format!("tb({callback}, 1, [1.5, 2.0])"),
        ] {
            one(&format!("const fn given() -> f64 => {call}"), &NONE);
        }
    }
    one("test given { let x = tc(1, [1.5, 2.0]) }", &no_candidate);
    // A literal of another type than the place says is still refused.
    let checked = module(&format!(
        "{declared}const fn given() -> i64 => ta(add_, [1, 2], 1.5)\n"
    ));
    assert_eq!(checked.summary().len(), 1, "{}", checked.report);
}

/// GEN-2b, GEN-5, GEN-7, EXPR-5, FN-17: a concrete-typed call with an integer
/// literal inside a generic declaration body does not turn the literal's
/// preliminary `i64` into a public output request, even when the operator has
/// a defaulted generic value parameter (such as `core::reduce`) (#3065).
#[test]
fn generic_body_concrete_calls_with_literals_do_not_fix_public_output() {
    let declared = concat!(
        "operator ta<V, C, const exact: bool = false>(f: fn(V, V) -> V, items: C, zero: V? = null) -> V\n",
        "impl const fn ta<V, const exact: bool = false>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V =>\n",
        "    if zero == null { items[0] } else { f(items[0], zero) }\n",
        "operator zip_opt<V, C, const exact: bool = false>(f: fn(V, V) -> V, items: C, defaults: list<V>) -> V\n",
        "impl const fn zip_opt<V, const exact: bool = false>(f: const fn(V, V) -> V, items: list<V>, defaults: list<V>) -> V =>\n",
        "    f(items[0], defaults[0])\n",
        "const fn plus<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
    );
    let one = |text: &str, expected: &[&str]| {
        let checked = module(&format!("{declared}{text}\n"));
        assert_eq!(checked.summary(), expected, "{text}: {}", checked.report);
    };
    // GEN-5h, RED-3: both integer literals take the list's element type.
    for (callback, reduce_opts) in [
        ("add_", ""),
        ("plus", "{associative: true}"),
        ("fn(a, b) => a + b", "{associative: true}"),
    ] {
        // Reproducer 1a: core::reduce inside a generic temporal function.
        one(
            &format!(
                "fn sum_in_generic<T>(unused: T, items: list<f64, 2>) -> f64 {{\n\
                     let r = reduce{reduce_opts}({callback}, items, 1)\n\
                     return r\n\
                 }}"
            ),
            &NONE,
        );
        // Negative integer literal in generic body too.
        one(
            &format!(
                "fn sum_neg_in_generic<T>(unused: T, items: list<f64, 2>) -> f64 {{\n\
                     let r = reduce{reduce_opts}({callback}, items, -1)\n\
                     return r\n\
                 }}"
            ),
            &NONE,
        );
        // Reproducer 1b: const fn wrapper<T> with defaulted public generic value parameter.
        one(
            &format!(
                "const fn wrapper<T>(unused: T) -> f64 {{\n\
                     let r = ta({callback}, [1.5, 2.0], 1)\n\
                     return r\n\
                 }}"
            ),
            &NONE,
        );
        // Aggregate literal of integer literals inside a generic body with defaulted option.
        one(
            &format!(
                "fn zip_in_generic<T>(unused: T, items: list<f64, 2>) -> f64 {{\n\
                     let r = zip_opt({callback}, items, [1])\n\
                     return r\n\
                 }}"
            ),
            &NONE,
        );
        // Generic-dependent items with aggregate literal of integer literals and defaulted option.
        one(
            &format!(
                "const fn zip_generic<T>(items: list<T, 2>) -> T requires T in {{i64, f64}} {{\n\
                     let r = zip_opt({callback}, items, [1])\n\
                     return r\n\
                 }}"
            ),
            &NONE,
        );
    }
    // Negative controls: incompatible result type or non-literal i64 argument still reject.
    let bad_return = module(&format!(
        "{declared}fn bad_return<T>(unused: T, items: list<f64, 2>) -> i64 {{\n\
             let r = reduce(add_, items, 1)\n\
             return r\n\
         }}\n"
    ));
    assert_eq!(
        bad_return.summary(),
        ["m.hgl:11:8 type/type.mismatch EXPR-5"],
        "{}",
        bad_return.report
    );
    let bad_arg = module(&format!(
        "{declared}const fn bad_arg<T>(unused: T, zero: i64) -> f64 {{\n\
             let r = ta(add_, [1.5, 2.0], zero)\n\
             return r\n\
         }}\n"
    ));
    assert_eq!(
        bad_arg.summary(),
        ["m.hgl:10:9 operator/operator.no_candidate GEN-5"],
        "{}",
        bad_arg.report
    );
}

/// GEN-2b, GEN-6, EXPR-5, EXPR-9, FN-17: aggregate literals whose element or
/// value types come solely from untyped integer literals defer callback
/// template inference just like bare integer literals, while non-literal
/// arguments and incompatible types still constrain callbacks and reject (#3065).
#[test]
fn aggregate_integer_literals_beside_a_callback_take_the_candidates_type() {
    let declared = concat!(
        "operator zip_fold<V, C>(f: fn(V, V) -> V, items: C, defaults: list<V>) -> V\n",
        "impl const fn zip_fold<V>(f: const fn(V, V) -> V, items: list<V>, defaults: list<V>) -> V =>\n",
        "    f(items[0], defaults[0])\n",
        "operator zip_first<V, C>(f: fn(V, V) -> V, defaults: list<V>, items: C) -> V\n",
        "impl const fn zip_first<V>(f: const fn(V, V) -> V, defaults: list<V>, items: list<V>) -> V =>\n",
        "    f(items[0], defaults[0])\n",
        "operator pair_fold<V, C>(f: fn(V, V) -> V, items: C, pair: tuple<V, V>) -> V\n",
        "impl const fn pair_fold<V>(f: const fn(V, V) -> V, items: list<V>, pair: tuple<V, V>) -> V =>\n",
        "    f(items[0], pair[0])\n",
        "operator nested_fold<V, C>(f: fn(V, V) -> V, items: C, grid: list<list<V>>) -> V\n",
        "impl const fn nested_fold<V>(f: const fn(V, V) -> V, items: list<V>, grid: list<list<V>>) -> V =>\n",
        "    f(items[0], grid[0][0])\n",
        "operator tuple_list_fold<V, C>(f: fn(V, V) -> V, items: C, pairs: list<tuple<V, V>>) -> V\n",
        "impl const fn tuple_list_fold<V>(f: const fn(V, V) -> V, items: list<V>, pairs: list<tuple<V, V>>) -> V =>\n",
        "    f(items[0], pairs[0][0])\n",
        "operator dict_fold<K, V, C>(f: fn(V, V) -> V, items: C, defaults: dict<K, V>) -> V\n",
        "impl const fn dict_fold<K, V>(f: const fn(V, V) -> V, items: list<V>, defaults: dict<K, V>) -> V =>\n",
        "    f(items[0], items[1])\n",
        "operator str_dict_fold<V, C>(f: fn(V, V) -> V, items: C, defaults: dict<str, V>) -> V\n",
        "impl const fn str_dict_fold<V>(f: const fn(V, V) -> V, items: list<V>, defaults: dict<str, V>) -> V =>\n",
        "    f(items[0], items[1])\n",
        "operator set_fold<V, C>(f: fn(V, V) -> V, items: C, defaults: set<V>) -> V\n",
        "impl const fn set_fold<V>(f: const fn(V, V) -> V, items: list<V>, defaults: set<V>) -> V =>\n",
        "    f(items[0], items[1])\n",
        "operator keyed_fold<K, V, C>(f: fn(V, V) -> V, items: C, entry: tuple<K, V>) -> V\n",
        "impl const fn keyed_fold<K, V>(f: const fn(V, V) -> V, items: list<V>, entry: tuple<K, V>) -> V =>\n",
        "    f(items[0], entry[1])\n",
        "const fn plus<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
    );
    let one = |text: &str, expected: &[&str]| {
        let checked = module(&format!("{declared}{text}\n"));
        assert_eq!(checked.summary(), expected, "{text}: {}", checked.report);
    };
    for callback in ["add_", "plus", "fn(a, b) => a + b"] {
        let calls = [
            format!("zip_fold({callback}, [1.5, 2.0], [1]) == 2.5"),
            format!("zip_fold({callback}, [1.5, 2.0], [-1]) == 0.5"),
            format!("zip_fold({callback}, [1, 2], [1]) == 2"),
            format!("pair_fold({callback}, [1.5, 2.0], (1, 2)) == 2.5"),
            format!("pair_fold({callback}, [1.5, 2.0], (-1, 2)) == 0.5"),
            format!("nested_fold({callback}, [1.5, 2.0], [[1], [2, -3]]) == 2.5"),
            format!("nested_fold({callback}, [1.5, 2.0], [[1], []]) == 2.5"),
            format!("tuple_list_fold({callback}, [1.5, 2.0], [(1, 2), (3, 4)]) == 2.5"),
            format!("dict_fold({callback}, [1.5, 2.0], {{\"a\": 1}}) == 3.5"),
            format!("str_dict_fold({callback}, [1.5, 2.0], {{\"a\": 1}}) == 3.5"),
            format!("set_fold({callback}, [1, 2], {{1, 2}}) == 3"),
            format!("keyed_fold({callback}, [1.5, 2.0], (\"x\", 1)) == 2.5"),
            format!("zip_first({callback}, [1], [1, 2]) == 2"),
        ];
        // Share the prelude, keeping each assertion in its own named test.
        let tests: Vec<_> = calls
            .iter()
            .enumerate()
            .map(|(row, call)| format!("test aggregate_{row} {{ assert {call} }}"))
            .collect();
        one(&tests.join("\n"), &NONE);
        // `{1, 2}` defers `V` to the candidate too: `items` decides `V = f64`,
        // which then reports `type/key.unstable` on `set<f64>` (TYPE-1) rather
        // than locking `add_` to `i64`.
        one(
            &format!("test t {{ assert set_fold({callback}, [1.5, 2.0], {{1, 2}}) == 3.5 }}"),
            &["m.hgl:30:17 type/key.unstable TYPE-1"],
        );
        // GEN-2b: when the aggregate literal's parameter precedes `items` in
        // declared order and no expected place says `f64`, it decides `i64`.
        one(
            &format!("test t {{ let x = zip_first({callback}, [1], [1.5, 2.0]) }}"),
            &["m.hgl:30:18 operator/operator.no_candidate GEN-5"],
        );
        // When the call's place expects `f64`, it decides `V` first.
        one(
            &format!("const fn placed() -> f64 => zip_first({callback}, [1], [1.5, 2.0])"),
            &NONE,
        );
    }
    // Negative controls: non-literal list<i64>, mixed typed local + literal,
    // incompatible element types, and place mismatch still reject cleanly.
    for (body, expected) in [
        (
            "test t { let ints: list<i64, 1> = [1]\n let x = zip_fold(add_, [1.5, 2.0], ints) }",
            "m.hgl:31:10 operator/operator.no_candidate GEN-5",
        ),
        (
            "test t { let v: i64 = 1\n let x = zip_fold(add_, [1.5, 2.0], [v, 1]) }",
            "m.hgl:31:10 operator/operator.no_candidate GEN-5",
        ),
        (
            "test t { let v: i64 = 1\n let x = pair_fold(add_, [1.5, 2.0], (v, 1)) }",
            "m.hgl:31:10 operator/operator.no_candidate GEN-5",
        ),
        (
            "test t { let x = zip_fold(add_, [1.5, 2.0], [\"a\"]) }",
            "m.hgl:30:18 operator/operator.no_candidate GEN-5",
        ),
        (
            "const fn bad() -> i64 => zip_fold(add_, [1, 2], [1.5])",
            "m.hgl:30:26 operator/operator.no_candidate GEN-5",
        ),
    ] {
        one(body, &[expected]);
    }
}

/// CTRL-10, GEN-2b, FN-17: an `if` that may be null is a `T?` beside a
/// callback, whether its null is written or is the `else` it leaves out, and
/// wherever it stands in an aggregate. The guard refuses the `i64` that its
/// other branch is alone (#3065).
#[test]
fn a_conditional_beside_a_callback_keeps_its_null_branch() {
    let declared = concat!(
        "operator probe<T>(f: const fn(T) -> bool, x: T) -> bool\n",
        "impl const fn probe<T>(f: const fn(T) -> bool, x: T) -> bool requires !(T == i64) => f(x)\n",
        "operator each<T>(f: const fn(T) -> bool, x: list<T>) -> bool\n",
        "impl const fn each<T>(f: const fn(T) -> bool, x: list<T>) -> bool requires !(T == i64) => f(x[0])\n",
    );
    for (call, admitted) in [
        ("probe(fn(a) => true, if c { v })", true),
        ("probe(fn(a) => true, if c { v } else { null })", true),
        ("probe(fn(a) => true, if c { null } else { v })", true),
        ("probe(fn(a) => true, if c { v } else if !c { 1 })", true),
        ("probe(fn(a) => true, if c { 1 })", true),
        ("probe(fn(a) => true, if c { 1 } else { null })", true),
        ("each(fn(a) => true, [if c { v }])", true),
        // Neither branch is null: `T` is `i64`, which the guard refuses.
        ("probe(fn(a) => true, if c { v } else { 1 })", false),
        ("each(fn(a) => true, [if c { v } else { 1 }])", false),
    ] {
        let checked = module(&format!(
            "{declared}const fn use_it(c: bool, v: i64) -> bool => {call}\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        let expected: &[&str] = if admitted {
            &[]
        } else {
            &["operator/operator.no_candidate"]
        };
        assert_eq!(codes, expected, "{call}: {}", checked.report);
    }
}

/// GEN-2b, EXPR-5, TYPE-14: a later argument types an earlier one's integer
/// literals and leaves the rest of its type, so a `T?` it decided is no `T`
/// for the `T` that follows (#3065).
#[test]
fn a_later_argument_types_literals_without_dropping_their_null() {
    let declared = concat!(
        "operator pair<T>(f: const fn(T) -> bool, x: T, y: T) -> bool\n",
        "impl const fn pair<T>(f: const fn(T) -> bool, x: T, y: T) -> bool => f(x)\n",
        "operator seeded<T>(f: const fn(T) -> bool, x: list<T>, y: T) -> bool\n",
        "impl const fn seeded<T>(f: const fn(T) -> bool, x: list<T>, y: T) -> bool => f(y)\n",
    );
    for (call, admitted) in [
        ("pair(fn(a) => true, if c { 1 } else { null }, v)", true),
        ("pair(fn(a) => true, [1, null], [v])", true),
        (
            "pair(fn(a) => true, (if c { 1 } else { null }, \"a\"), (v, \"b\"))",
            true,
        ),
        ("seeded(fn(a) => true, [1, null], v)", true),
        // The literal takes the decided `f64`, bare or beside a `?`.
        ("pair(fn(a) => true, [1], [w])", true),
        ("pair(fn(a) => true, if c { 1 }, if c { w })", true),
        // An `i64?` takes no `f64`.
        ("pair(fn(a) => true, if c { 1 }, w)", false),
        ("seeded(fn(a) => true, [1, null], w)", false),
    ] {
        let checked = module(&format!(
            "{declared}const fn use_it(c: bool, v: i64, w: f64) -> bool => {call}\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        let expected: &[&str] = if admitted {
            &[]
        } else {
            &["operator/operator.no_candidate"]
        };
        assert_eq!(codes, expected, "{call}: {}", checked.report);
    }
}

/// GEN-5, GEN-6b condition 4, EXPR-5: a candidate may take the peer as
/// `any`. Its type cannot turn an integer literal into a string, boolean
/// or struct, or a typed integer in a partly literal tuple into a float.
#[test]
fn callback_context_leaves_incompatible_peers_to_the_candidate() {
    let checked = module(concat!(
        "struct Item { n: i64 }\n",
        "operator mix<T>(f: const fn(T) -> i64, x: T, y: T) -> i64\n",
        "impl const fn mix<V>(f: const fn(list<V>) -> i64, x: list<V>, y: any) -> i64 => f(x)\n",
        "const fn run_str() -> i64 => mix(fn(a) => 42, [1], [\"hello\"])\n",
        "const fn run_bool() -> i64 => mix(fn(a) => 42, [-1], [true])\n",
        "const fn run_struct(item: Item) -> i64 => mix(fn(a) => 42, [1], [item])\n",
        "operator mix_pair<T>(f: const fn(T) -> i64, x: T, y: T) -> i64\n",
        "impl const fn mix_pair<V>(f: const fn(tuple<V, i64>) -> i64, x: tuple<V, i64>, y: any) -> i64 => f(x)\n",
        "const fn run_pair(v: i64) -> i64 => mix_pair(fn(p) => 10, (1, v), (2.5, 3.5))\n",
        "operator both<T>(f: const fn(T) -> i64, x: T, y: T) -> i64\n",
        "impl const fn both<V, W>(f: const fn(tuple<V, W>) -> i64, x: tuple<V, W>, y: any) -> i64 => f(x)\n",
        "const fn run_both(v: i64) -> i64 => both(fn(p) => 10, (1, v), (2.5, 3.5))\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, EXPR-9, TYPE-10, FN-17: the peer supplies the bracket reading
/// for the reflected callback and the candidate's requirement, in either
/// order, even when no result place supplies the type.
#[test]
fn callback_context_keeps_the_peers_collection_type() {
    for (ty, literal) in [
        ("list<f64, 2>", "[1, 2]"),
        ("set<i64>", "{1, 2}"),
        ("dict<str, f64>", "{\"a\": 1}"),
    ] {
        let checked = module(&format!(
            "operator check_pack<T, ...Ps>(f: const fn(...{{Ps}}) -> T, a: T, b: T) -> T\n\
             impl const fn check_pack<T>(f: const fn() -> T, a: T, b: T) -> T => f()\n\
             operator guarded<T>(f: const fn(T) -> bool, a: T, b: T) -> bool\n\
             impl const fn guarded<T>(f: const fn(T) -> bool, a: T, b: T) -> bool requires T == {ty} => f(a)\n\
             const fn placed(items: {ty}) -> {ty} => check_pack(fn() => items, {literal}, items)\n\
             const fn run_checks(items: {ty}) -> bool {{\n\
                 let first = check_pack(fn() => items, {literal}, items)\n\
                 let last = check_pack(fn() => items, items, {literal})\n\
                 let accepted = guarded(fn(a) => true, {literal}, items)\n\
                 return guarded(fn(a) => true, items, {literal})\n\
             }}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{ty}: {}", checked.report);
    }
}

/// EXPR-9, TYPE-10, GEN-6b: neither the wrong length nor tuple entries
/// written without colons can take the peer's reading. Only the candidate
/// treating that peer as `any` can accept the call.
#[test]
fn callback_context_checks_the_written_sequence() {
    let checked = module(concat!(
        "operator mix<T>(f: const fn(T) -> i64, x: T, y: T) -> i64\n",
        "impl const fn mix<V>(f: const fn(list<V>) -> i64, x: list<V>, y: any) -> i64 => f(x)\n",
        "const fn short(items: list<f64, 2>) -> i64 => mix(fn(a) => 42, [1], items)\n",
        "const fn tuples(items: dict<str, f64>) -> i64 => mix(fn(a) => 42, [(\"a\", 1)], items)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, EXPR-5: a second, literal-only generic in the tuple does
/// not prevent the peer from supplying the first one's type.
#[test]
fn callback_context_keeps_independent_tuple_parameters() {
    let checked = module(concat!(
        "operator pick<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T) -> bool\n",
        "impl const fn pick<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T) -> bool requires T == f64 => f(y)\n",
        "const fn picked() -> bool => pick(fn(a) => true, (1, 2), 2.5)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, GEN-5, EXPR-5, EXPR-9, FN-17: an integer literal for public U
/// cannot undo the peer's T when checking a partly literal tuple.
/// The candidates take the earlier integer as an `any` (GEN-6b.4), so the tuple
/// decides their own U in declared parameter order.
#[test]
fn callback_context_keeps_the_peer_despite_a_provisional_sibling_type() {
    let checked = module(concat!(
        "operator pick<T, U>(f: const fn(T) -> bool, u0: U, x: tuple<T, U>, y: T) -> bool\n",
        "impl const fn pick<T, U>(f: const fn(T) -> bool, u0: any, x: tuple<T, U>, y: T) -> bool requires T == f64 => f(y)\n",
        "const fn picked() -> bool => pick(fn(a) => true, 1, (1, 2.5), 2.5)\n",
        "operator pick_pack<T, U, ...Ps>(f: const fn(T, ...{Ps}) -> bool, u0: U, x: tuple<T, U>, y: T) -> bool\n",
        "impl const fn pick_pack<T, U>(f: const fn(T) -> bool, u0: any, x: tuple<T, U>, y: T) -> bool => f(y)\n",
        "const fn reflected() -> bool => pick_pack(fn(a) => a == 2.5, 1, (1, 2.5), 2.5)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, GEN-8, TYPE-5, EXPR-9, FN-17: the written Row gives the
/// shorthand its schema beside a list that takes the peer's type.
#[test]
fn callback_context_keeps_a_written_sibling_schema() {
    let checked = module(concat!(
        "struct Row { value: i64 }\n",
        "operator pick<U, T>(f: const fn(T) -> bool, x: tuple<T, U>, y: T) -> bool\n",
        "impl const fn pick<U, T>(f: const fn(T) -> bool, x: tuple<T, U>, y: T) -> bool requires T == list<f64, 2> => f(y)\n",
        "const fn run_it(items: list<f64, 2>) -> bool => pick<Row>(fn(a) => true, ([1, 2], {value: 1}), items)\n",
        // GEN-6b: the seed and tuple entry share S independently of the callback's T.
        "operator seeded<U, T, S>(f: const fn(T) -> bool, seed: S, x: tuple<S, U>, y: T) -> bool\n",
        "impl const fn seeded<U, T>(f: const fn(T) -> bool, seed: i64, x: tuple<i64, U>, y: T) -> bool requires T == f64 => f(y)\n",
        "const fn run_seeded() -> bool => seeded<Row>(fn(a) => true, 1, (1, {value: 1}), 2.5)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, TYPE-5, EXPR-9, FN-17: a collection trial keeps a shorthand
/// schema inferred from another operand, even when masking a tuple literal.
#[test]
fn callback_context_keeps_an_inferred_sibling_schema() {
    let checked = module(concat!(
        "struct Row { value: i64 }\n",
        "operator pick<T, U>(f: const fn(T) -> bool, seed: T, x: tuple<T, U, i64>, y: T, row: U) -> bool\n",
        "impl const fn pick<T>(f: const fn(T) -> bool, seed: any, x: tuple<T, Row, i64>, y: T, row: Row) -> bool requires T == list<f64, 2> => f(y)\n",
        "const fn run_it(items: list<f64, 2>, row: Row) -> bool => pick(fn(a) => true, [1, 2], (items, {value: 1}, 1), items, row)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, GEN-5, EXPR-9, FN-17: a candidate can type the empty
/// sibling and take the separate integer argument as any.
#[test]
fn callback_context_keeps_the_sized_list_beside_an_empty_sibling() {
    let checked = module(concat!(
        "operator mix_pick<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T, z: U) -> bool\n",
        "impl const fn mix_pick<T>(f: const fn(T) -> bool, x: tuple<T, list<str>>, y: T, z: any) -> bool requires T == list<f64, 2> => f(y)\n",
        "const fn run_it(items: list<f64, 2>) -> bool => mix_pick(fn(a) => true, ([1, 2], []), items, 99)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, GEN-5, GEN-6b, EXPR-5, EXPR-9, TYPE-10: even when the first
/// literal fits the peer, the next can have a typed member or a different
/// length. The candidate can still take the peer as any.
#[test]
fn callback_context_checks_every_argument_for_the_same_generic() {
    let checked = module(concat!(
        "operator rows<T>(f: const fn(T) -> i64, x: T, y: T, z: T) -> i64\n",
        "impl const fn rows<V, W>(f: const fn(list<tuple<V, W>>) -> i64, x: list<tuple<V, W>>, y: list<tuple<V, W>>, z: any) -> i64 => f(x)\n",
        "const fn nested(v: i64, items: list<tuple<f64, f64>, 1>) -> i64 => rows(fn(p) => 10, [(1, 2)], [(1, v)], items)\n",
        "operator sizes<T>(f: const fn(T) -> i64, x: T, y: T, z: T) -> i64\n",
        "impl const fn sizes<V>(f: const fn(list<V>) -> i64, x: list<V>, y: list<V>, z: any) -> i64 requires V == i64 => f(x)\n",
        "const fn lengths(items: list<f64, 1>) -> i64 => sizes(fn(a) => 42, [1], [1, 2], items)\n",
        "operator pairs<T>(f: const fn(T) -> i64, x: T, y: T, z: T) -> i64\n",
        "impl const fn pairs<V, W>(f: const fn(tuple<V, W>) -> i64, x: tuple<V, W>, y: tuple<V, W>, z: any) -> i64 => f(x)\n",
        "const fn plain(v: i64) -> i64 => pairs(fn(p) => 10, (1, 2), (1, v), (2.5, 3.5))\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, EXPR-5, EXPR-9, FN-17: an empty sequence or null needs its
/// own context and says nothing about the other tuple member.
#[test]
fn callback_context_keeps_peers_beside_untyped_tuple_members() {
    let checked = module(concat!(
        "operator pick<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T, z: U) -> bool\n",
        "impl const fn pick<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T, z: U) -> bool requires T == f64 => f(y)\n",
        "const fn empty_list() -> bool => pick(fn(a) => true, (1, []), 2.5, [\"ok\"])\n",
        "operator maybe<T, U>(f: const fn(T) -> bool, x: tuple<T, U?>, y: T, z: U) -> bool\n",
        "impl const fn maybe<T, U>(f: const fn(T) -> bool, x: tuple<T, U?>, y: T, z: U) -> bool requires T == f64 => f(y)\n",
        "const fn absent() -> bool => maybe(fn(a) => true, (1, null), 2.5, \"ok\")\n",
        "operator pick_pack<T, U, ...Ps>(f: const fn(T, ...{Ps}) -> bool, x: tuple<T, U>, y: T, z: U) -> bool\n",
        "impl const fn pick_pack<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T, z: U) -> bool requires T == f64 => f(y)\n",
        "const fn reflected() -> bool => pick_pack(fn(a) => a == 2.5, (1, []), 2.5, [\"ok\"])\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b, FN-17: only the candidate decides U. The callback still
/// needs the T supplied by y for the candidate's requirement to hold.
fn check_unbound_sibling(sibling: &str, expected: &str, arguments: &str) {
    let checked = module(&format!(
        "operator pick<T, U>(f: const fn(T) -> bool, x: tuple<T, U>, y: T) -> bool\n\
         impl const fn pick<T>(f: const fn(T) -> bool, x: tuple<T, {sibling}>, y: T) -> bool requires T == {expected} => f(y)\n\
         const fn picked() -> bool => pick(fn(a) => true, {arguments})\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-5, EXPR-9: the empty sequence does not constrain the list beside it.
#[test]
fn callback_context_leaves_an_empty_sibling_for_the_candidate() {
    check_unbound_sibling("list<str>", "list<f64>", "([1], []), [2.5]");
}

/// EXPR-5, TYPE-14: the candidate can supply the nullable type for null.
#[test]
fn callback_context_leaves_a_null_sibling_for_the_candidate() {
    check_unbound_sibling("str?", "list<f64>", "([1], null), [2.5]");
}

/// GEN-2b: a partly known tuple decides no type for its generic.
#[test]
fn callback_context_leaves_a_partial_tuple_for_the_candidate() {
    check_unbound_sibling("tuple<i64, list<str>>", "f64", "(1, (2, [])), 2.5");
}

/// FN-17, EXPR-9: a reflected callback also keeps the peer's list type
/// while the candidate supplies the empty sequence's type.
#[test]
fn callback_context_reflects_the_peer_beside_an_unbound_sibling() {
    let checked = module(concat!(
        "operator pick_pack<T, U, ...Ps>(f: const fn(T, ...{Ps}) -> bool, x: tuple<T, U>, y: T) -> bool\n",
        "impl const fn pick_pack<T>(f: const fn(T) -> bool, x: tuple<T, list<str>>, y: T) -> bool requires T == list<f64> => f(y)\n",
        "const fn picked() -> bool => pick_pack(fn(a) => a == [2.5], ([1], []), [2.5])\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5, EXPR-5, EXPR-9, TYPE-10: without an any candidate, wrong
/// lengths, entry syntax and typed integer members still reject.
#[test]
fn callback_context_rejects_incompatible_inputs_without_a_fallback() {
    for (parameters, arguments) in [
        ("items: list<f64, 2>", "[1], items"),
        ("items: dict<str, f64>", "[(\"a\", 1)], items"),
        ("items: set<tuple<str, i64>>", "[\"a\": 1], items"),
        ("v: i64", "(1, v), (2.5, 3.5)"),
    ] {
        let checked = module(&format!(
            "operator same<T>(f: const fn(T) -> i64, x: T, y: T) -> i64\n\
             impl const fn same<T>(f: const fn(T) -> i64, x: T, y: T) -> i64 => f(x)\n\
             const fn bad({parameters}) -> i64 =>\n\
                 same(fn(a) => 42, {arguments})\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:1 operator/operator.no_candidate GEN-5"],
            "{arguments}: {}",
            checked.report
        );
    }
}

/// RED-3, GEN-5h, GEN-5j: isolate the two growing-list candidates from
/// hgl_core#911 without depending on the Core pin. In the tree candidate
/// the seed can suggest V = i64, but C is never list<i64> here (#3745).
#[test]
fn nullable_reduction_candidates_allow_integer_seeds_to_widen() {
    let base = "
operator identity_of<A, B>(value: A) -> B
impl const fn identity_of<T>(value: T) -> T => value
operator fold<L, R, C, const associative: bool = associative(f)>(
    f: fn(L, R) -> L, items: C, zero: L? = null) -> L
impl const fn fold<V, const associative: bool = associative(f)>(
    f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V
    requires associative => items[0]
impl const fn fold<V, N, const associative: bool = associative(f)>(
    f: const fn(V, V) -> V, items: list<V, N>, zero: V? = null) -> V
    requires associative => items[0]
";
    let ordered = "
impl const fn fold<L, R, C, const associative: bool = associative(f)>(
    f: const fn(L, R?) -> L, items: C, zero: L) -> L
    requires !associative && C == list<R> && identity_of(C) -> list<R> => zero
";
    let tree = "
impl const fn fold<V, C, const associative: bool = associative(f)>(
    f: const fn(V?, V?) -> V?, items: C, zero: V? = null) -> V?
    requires associative && C == list<V> && identity_of(C) -> list<V> => zero
";
    let calls = "
fn plain_let(items: list<f64, 2>) -> f64 {
    let r = reduce{associative: true}(fn(a, b) => a + b, items, 1)
    return r
}
fn generic_let<T>(unused: T, items: list<f64, 2>) -> f64 {
    let r = reduce{associative: true}(fn(a, b) => a + b, items, -1)
    return r
}
const fn growing(items: list<f64>) -> f64 {
    let r = reduce{associative: true}(fn(a, b) => a + b, items, 1)
    let s = reduce{associative: true}(fn(a, b) => a + b, items, -1)
    return r + s
}
fn controls(items: list<f64, 2>) -> f64 {
    let x = reduce{associative: true}(fn(a: f64, b: f64) => a + b, items, 1)
    let y = reduce{associative: true}(fn(a, b) => a + b, items, 1.0)
    return reduce{associative: true}(fn(a, b) => a + b, items, 1)
}
";
    let checked = module(calls);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let calls = calls.replace("reduce{", "fold{");
    for extra in [ordered, tree] {
        let checked = module(&format!("{base}{extra}{calls}"));
        assert_eq!(checked.summary(), NONE, "{extra}: {}", checked.report);
    }
}

/// The generic parameters, the third member of the tuple and the parameters
/// after `row` of the operator `mix` or of its candidate.
type Mix<'a> = (&'a str, &'a str, &'a str);

/// GEN-2b, TYPE-5, FN-17: `{value: 1}` is the `Row` that the operand `row`
/// says, under either form of the callback. Each case has the operator, its
/// candidate, and what the call gives for the third member and after `row`.
fn check_sibling_schema(cases: &[(Mix<'_>, Mix<'_>, (&str, &str))]) {
    let mut wrong = Vec::new();
    for ((generics, third, more), (own, own_third, own_more), (entry, given)) in cases {
        for callback in ["fn(a) => true", "fn(a: list<f64, 2>) => true"] {
            let call =
                format!("mix({callback}, ([1, 2], {{value: 1}}, {entry}), items, row{given})");
            let checked = module(&format!(
                "struct Row {{ value: i64 }}\n\
                 operator mix<{generics}>(f: const fn(T) -> bool, x: tuple<T, R, {third}>, y: T, row: R{more}) -> bool\n\
                 impl const fn mix<{own}>(f: const fn(T) -> bool, x: tuple<T, Row, {own_third}>, y: T, row: Row{own_more}) -> bool requires T == list<f64, 2> => f(y)\n\
                 const fn mixed(items: list<f64, 2>, row: Row) -> bool => {call}\n"
            ));
            if !checked.summary().is_empty() {
                wrong.push(format!("{call} with {own_third}: {}", checked.report));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// GEN-2b, TYPE-5, EXPR-9, FN-17: a third member that only the candidate
/// types, whatever the separate argument of its generic is, takes neither the
/// struct from the braces beside it nor the list type from the callback.
#[test]
fn callback_context_keeps_a_sibling_schema_beside_an_open_member() {
    let public = ("T, R, U", "U", ", z: U");
    check_sibling_schema(&[
        (public, ("T", "list<str>", ", z: any"), ("[]", ", 99")),
        (public, ("T", "list<str>", ", z: list<str>"), ("[]", ", []")),
        (
            public,
            ("T", "list<str>", ", z: list<str>"),
            ("[]", ", [\"a\"]"),
        ),
        (("T, R, U", "U", ""), ("T", "list<str>", ""), ("[]", "")),
    ]);
}

/// GEN-2, GEN-2b, TYPE-5, TYPE-10: a size that only the candidate gives stays
/// open beside `{field: value}`, as a type does. It is no reading of the list.
#[test]
fn callback_context_keeps_a_sibling_schema_beside_an_open_size() {
    let public = ("T, R, const N: i64", "list<str, N>", "");
    let two = ("[\"a\", \"b\"]", "");
    check_sibling_schema(&[
        (public, ("T", "list<str, 1>", ""), ("[\"a\"]", "")),
        (public, ("T", "list<str, 2>", ""), two),
        (public, ("T, const N: i64", "list<str, N>", ""), two),
    ]);
}
