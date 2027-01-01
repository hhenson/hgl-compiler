//! GEN-16i: the three warnings of a `requires` that does not match its
//! body, and what each instance judges of a callee's own (GEN-7r).

use crate::common::{Checked, check};

/// The warnings and errors of `lines`, which follow `module m`.
fn found(lines: &[&str]) -> Checked {
    check(&[("m.hgl", &format!("module m\n{}\n", lines.join("\n")))])
}

/// Checks `lines` and compares every finding with `expected`.
fn assert_found(lines: &[&str], expected: &[&str]) -> Checked {
    let checked = found(lines);
    assert_eq!(checked.summary(), expected, "{}", checked.report);
    checked
}

const TOTAL: &str = "const fn total<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b";
const TWICE: &str = "const fn twice<T>(a: T) -> T => total(a, a)";

/// GEN-16i, condition 3: a requirement that states no use of the body's
/// own. What a function called there uses is that function's to state.
#[test]
fn a_requirement_that_states_no_use_is_warned_of() {
    let checked = assert_found(
        &[
            TOTAL,
            "const fn repeated<T>(a: T) -> T requires add_(T, T) -> T => total(a, a)",
            // Another use of the operator is not the one stated.
            "const fn other<T>(a: T, n: i64) -> i64 requires add_(T, T) -> T => n + n",
            // Used by a symbol, by name, compound, and as a function.
            "const fn named<T>(a: T) -> T requires add_(T, T) -> T => add_(a, a)",
            "const fn compound<T>(a: T) -> T requires add_(T, T) -> T {",
            "    var sum = a",
            "    sum += a",
            "    return sum",
            "}",
            "const fn apply<T>(f: const fn(T, T) -> T, a: T) -> T => f(a, a)",
            "const fn given<T>(a: T) -> T requires add_(T, T) -> T => apply(add_, a)",
            // In an anonymous function written in the body.
            "const fn inside<T>(a: T) -> T requires add_(T, T) -> T => apply(fn(x: T, y: T) => x + y, a)",
        ],
        &[
            "m.hgl:3:42 warning/requires.unused GEN-16i",
            "m.hgl:4:49 warning/requires.unused GEN-16i",
        ],
    );
    assert!(!checked.rejected);
    assert!(
        checked
            .report
            .contains("the body of `repeated` has no use of `add_` that this requirement states"),
        "{}",
        checked.report
    );
}

/// GEN-16i, condition 3, GEN-7b, condition 6: a candidate can rely on
/// a quantified requirement for an indexed member or the whole pack.
#[test]
fn a_requirement_in_each_is_warned_of_without_removal_advice() {
    let checked = assert_found(
        &[
            "operator allowed<T>(x: T) -> bool",
            "impl const fn allowed(x: i64) -> bool => true",
            "operator one<T>(x: T) -> str",
            "impl const fn one<T>(x: T) -> str requires allowed(T) -> bool => \"one\"",
            "operator whole<T>(x: T) -> str",
            "impl const fn whole<...Ts{1:*}>(x: tuple<...Ts>) -> str",
            "    requires each T in types(Ts) { allowed(T) -> bool } => \"whole\"",
            "const fn member<...Us{1:*}>(x: tuple<...Us>) -> str",
            "    requires each U in types(Us) { allowed(U) -> bool } => one(x[0])",
            "const fn pack<...Us{1:*}>(x: tuple<...Us>) -> str",
            "    requires each U in types(Us) { allowed(U) -> bool } => whole(x)",
        ],
        &[
            "m.hgl:10:36 warning/requires.unused GEN-16i",
            "m.hgl:12:36 warning/requires.unused GEN-16i",
        ],
    );
    assert!(
        !checked.report.contains("leave this out"),
        "{}",
        checked.report
    );
}

/// GEN-16i, condition 3: one requirement of an operator states a use and
/// another none, and an integer literal is no operand of a type that takes
/// none (EXPR-5).
#[test]
fn a_requirement_beside_another_of_its_operator_is_warned_of() {
    assert_found(
        &[
            "const fn one<T, U>(a: T, b: U) -> T requires add_(T, T) -> T && add_(U, U) -> U => a + a",
            "const fn both<T, U>(a: T, b: U) -> T requires add_(T, T) -> T && add_(U, U) -> U {",
            "    let other = b + b",
            "    return a + a",
            "}",
            "const fn fixed<T>(a: T) -> T requires add_(i64, i64) -> i64 && add_(T, T) -> T => a + a",
            "const fn whole<T>(a: T) -> i64 requires add_(list<T>, list<T>) -> list<T> => 1 + 2",
            // The literal may be the `f64` that is asked for.
            "const fn real<T>(a: T) -> f64 requires add_(f64, f64) -> f64 => 1 + 2.5",
            // Given as a function, beside a use by a symbol.
            "const fn apply<T>(f: const fn(T, T) -> T, a: T) -> T => f(a, a)",
            "const fn given<T, U>(a: T, b: U) -> T requires add_(T, T) -> T && add_(U, U) -> U => apply(add_, a)",
            // What one use gives is not known where it is declared.
            "const fn open<T, U>(a: T, b: U) -> T requires add_(T, T) -> T && add_(U, U) -> U {",
            "    let other = [b, b][0] + b",
            "    return a + a",
            "}",
        ],
        &[
            "m.hgl:2:65 warning/requires.unused GEN-16i",
            "m.hgl:7:39 warning/requires.unused GEN-16i",
            "m.hgl:8:41 warning/requires.unused GEN-16i",
            "m.hgl:11:67 warning/requires.unused GEN-16i",
        ],
    );
}

/// GEN-16i, conditions 3, 5 and 7: none for a requirement under `!`, beside
/// `||` or in an `any`, for a candidate, for a declaration with no HGL body
/// or for one that acknowledges it.
#[test]
fn a_requirement_that_need_not_state_a_use_is_not_warned_of() {
    assert_found(
        &[
            "const fn without<T>(a: T) -> T requires !(add_(T, T) -> T) => a",
            "const fn either<T>(a: T) -> T requires add_(T, T) -> T || T in {bool} => a",
            "operator summed<T>(a: T) -> T",
            "impl const fn summed<T>(a: T) -> T requires add_(T, T) -> T => a",
            "struct Sum<T> requires add_(T, T) -> T { value: T }",
            "@suppress_warning(\"requires.unused\")",
            "const fn has_sum<T>(a: T) -> bool requires add_(T, T) -> T => true",
        ],
        &[],
    );
}

/// GEN-16i, condition 3, GEN-7b, condition 6: the report gives the
/// requirement that states the call whose candidate needs this one.
#[test]
fn a_requirement_a_candidate_asks_for_names_the_one_to_write() {
    let checked = assert_found(
        &[
            "operator summed<T>(a: T) -> T",
            "impl const fn summed<T>(a: T) -> T requires add_(T, T) -> T => a + a",
            "const fn user<T>(a: T) -> T requires add_(T, T) -> T => summed(a)",
        ],
        &["m.hgl:4:38 warning/requires.unused GEN-16i"],
    );
    assert!(
        checked
            .report
            .contains("write `requires summed(T) -> T` in"),
        "{}",
        checked.report
    );
}

/// GEN-16i, condition 2: a use whose options no requirement that states it
/// names. The report gives the one to write, at the use, and nothing is
/// said of the requirement (condition 4).
#[test]
fn a_use_with_other_options_than_stated_is_warned_of() {
    let checked = assert_found(
        &[
            "const fn near<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a =={abs: 0.1} b",
            "const fn same<T>(a: T, b: T) -> bool requires eq_{abs: f64}(T, T) -> bool => a == b",
            "const fn exact<T>(a: T, b: T) -> bool requires eq_{abs: f64}(T, T) -> bool => a =={abs: 0.1} b",
            // Both are stated.
            "const fn both<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool && eq_{abs: f64}(T, T) -> bool => a == b && a =={abs: 0.1} b",
            // A membership makes the use known with its options.
            "const fn listed<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool && T in {i64, f64} => a =={abs: 0.1} b",
            "@suppress_warning(\"requires.incomplete\")",
            "const fn quiet<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a =={abs: 0.1} b",
            // Conditions 3 and 4: only the matching form is used.
            "const fn near_plain<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool && eq_{abs: f64}(T, T) -> bool => a =={abs: 0.1} b",
            "const fn exact_plain<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool && eq_{abs: f64}(T, T) -> bool => a == b",
        ],
        &[
            "m.hgl:2:70 warning/requires.incomplete GEN-16i",
            "m.hgl:3:80 warning/requires.incomplete GEN-16i",
            "m.hgl:9:53 warning/requires.unused GEN-16i",
            "m.hgl:10:75 warning/requires.unused GEN-16i",
        ],
    );
    assert_eq!(
        checked
            .report
            .matches("another requirement covers this use with the options it supplies")
            .count(),
        2,
        "{}",
        checked.report
    );
    for named in [
        "leaves out its option `abs`",
        "write `requires eq_{abs: f64}(T, T) -> bool`",
        "names the option `abs`, which this use does not give",
        "write `requires eq_(T, T) -> bool`",
    ] {
        assert!(
            checked.report.contains(named),
            "{named}: {}",
            checked.report
        );
    }
}

/// GEN-16i, condition 6: the calls of a body are followed "at any depth
/// within the bound of GEN-13", so a fault past many others is found.
#[test]
fn a_listed_type_is_judged_past_many_calls() {
    let many = 1_100;
    let mut lines = vec![TOTAL.to_string()];
    lines.extend((0..many).map(|index| format!("const fn same{index}<T>(a: T) -> T => a")));
    lines.push("const fn either<T>(a: T) -> T requires T in {i64, bool} {".to_string());
    lines.extend((0..many).map(|index| format!("    let v{index} = same{index}(a)")));
    lines.push("    return total(a, a)".to_string());
    lines.push("}".to_string());
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let at = format!(
        "m.hgl:{}:51 warning/requires.excluded GEN-16i",
        many + 3 // The module header, `total`, and those before `either`.
    );
    assert_found(&lines, &[&at]);
}

/// GEN-16i, condition 2: an operator given as a function gives no option, so
/// one whose requirement names an option is warned of at its name.
#[test]
fn an_operator_given_under_a_requirement_with_options_is_warned_of() {
    let checked = assert_found(
        &[
            "const fn combine<T>(f: const fn(T, T) -> T, a: T, b: T) -> T => f(a, b)",
            "const fn summed<T>(a: T, b: T) -> T requires add_{invalid: .identity}(T, T) -> T => combine(add_, a, b)",
            "const fn exact<T>(a: T, b: T) -> T requires add_(T, T) -> T => combine(add_, a, b)",
            // A membership makes the use known.
            "const fn listed<T>(a: T, b: T) -> T requires add_{invalid: .identity}(T, T) -> T && T in {i64, f64} => combine(add_, a, b)",
            "@suppress_warning(\"requires.incomplete\")",
            "const fn quiet<T>(a: T, b: T) -> T requires add_{invalid: .identity}(T, T) -> T => combine(add_, a, b)",
        ],
        &["m.hgl:3:93 warning/requires.incomplete GEN-16i"],
    );
    for named in [
        "names the option `invalid`, which this use does not give",
        "write `requires add_(T, T) -> T`",
    ] {
        assert!(checked.report.contains(named), "{}", checked.report);
    }
}

/// GEN-16i, condition 6: a listed type that what a function called asks of
/// an operator rejects at every call, through functions that state nothing.
#[test]
fn a_listed_type_that_every_call_rejects_is_warned_of() {
    let checked = assert_found(
        &[
            TOTAL,
            TWICE,
            "const fn either<T>(a: T) -> T requires T in {i64, bool} => twice(a)",
            "const fn direct<T>(a: T) -> T requires T in {i64, bool} => total(a, a)",
            "const fn narrowed<T>(a: T) -> T requires T in {i64, bool} && !(T == bool) => twice(a)",
            "struct Sum<T> requires add_(T, T) -> T { value: T }",
            "const fn held<T>(a: T) -> i64 requires T in {i64, bool} {",
            "    let sum = Sum<T>(value: a)",
            "    return 1",
            "}",
            "const fn four() -> i64 => either(2)",
            "const fn wrong() -> bool => either(true)",
        ],
        &[
            "m.hgl:4:51 warning/requires.excluded GEN-16i",
            "m.hgl:5:51 warning/requires.excluded GEN-16i",
            "m.hgl:8:51 warning/requires.excluded GEN-16i",
            "m.hgl:13:29 constraint/requires.unmet GEN-3",
        ],
    );
    for named in [
        "`total` requires `add_(T, T) -> T`, which does not hold there",
        "`either` reaches `twice`, which reaches `total`",
        "`Sum` requires `add_(T, T) -> T`",
    ] {
        assert!(
            checked.report.contains(named),
            "{named}: {}",
            checked.report
        );
    }
}

/// GEN-7b, condition 4, and GEN-16h: a requirement whose option alone names
/// a generic parameter states the use that gives it.
#[test]
fn a_requirement_generic_in_an_option_alone_states_the_use() {
    assert_found(
        &[
            "enum Mode { fast, slow }",
            "operator paced(v: i64) -> i64",
            "impl const fn paced<const mode: Mode>(v: i64) -> i64 requires mode == .fast => v",
            "const fn moved<const M: Mode>(v: i64) -> i64 requires paced{mode: M}(i64) -> i64 => paced(v, mode: M)",
            "const fn fast() -> i64 => moved<.fast>(1)",
            "const fn slow() -> i64 => moved<.slow>(1)",
        ],
        &["m.hgl:7:27 constraint/requires.unmet GEN-3"],
    );
}

/// GEN-16i, condition 6: a value that a membership of a constant lists.
#[test]
fn a_listed_value_that_every_call_rejects_is_warned_of() {
    assert_found(
        &[
            "enum Mode { fast, slow }",
            "operator paced(v: i64) -> i64",
            "impl const fn paced<const mode: Mode>(v: i64) -> i64 requires mode == .fast => v",
            "const fn moved<const M: Mode>(v: i64) -> i64 requires paced{mode: M}(i64) -> i64 => paced(v, mode: M)",
            "const fn both<const M: Mode>(v: i64) -> i64 requires M in {.fast, .slow} => moved<M>(v)",
        ],
        &["m.hgl:6:67 warning/requires.excluded GEN-16i"],
    );
}

/// GEN-16i, condition 6: no warning of a call in a pass or in a branch that
/// an instance may not compose (GEN-7j), of a listed type that names a
/// generic parameter, or of a type that only an instance gives.
#[test]
fn a_listed_type_that_some_call_may_admit_is_not_warned_of() {
    assert_found(
        &[
            TOTAL,
            "const fn guarded<T, ...Ps, const key: str = \"x\">(a: T, args: ...{Ps}) -> T requires T in {i64, bool} {",
            "    if key in arg_keys(Ps) { return total(a, a) }",
            "    return a",
            "}",
            "fn looped<T, const N: i64>(a: T) -> T requires T in {i64, bool} {",
            "    for i in 0..<N { let sum = total(a, a) }",
            "    return a",
            "}",
            "const fn nested<T, U>(a: T, u: U) -> T requires T in {i64, list<U>} => total(a, a)",
            "operator kind<T, R>(a: T) -> R",
            "impl const fn kind(a: i64) -> i64 => a",
            "impl const fn kind(a: bool) -> str => \"b\"",
            "const fn through<T>(a: T) -> i64 requires T in {i64, bool} {",
            "    let k = kind(a)",
            "    let sum = total(k, k)",
            "    return 1",
            "}",
        ],
        &[],
    );
}

/// GEN-7r, UNIT-8, FN-17, FN-18: only omissions ask for the operator.
#[test]
fn omitted_defaults_resolve_their_helpers_requirements() {
    assert_found(
        &[
            "const fn need_add<T>() -> i64 requires add_(T, T) -> T => 1",
            "const fn bad_default<U>(v: U, x: i64 = need_add<U>()) -> i64 => x",
            "const BAD: i64 = bad_default(true)",
            "const fn relay<U>{opt: i64 = need_add<U>()}(v: U) -> i64 => opt",
            "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
            "const ALSO_BAD: i64 = apply(relay, true)",
            "const OVERRIDE: i64 = bad_default(true, 2)",
        ],
        &[
            "m.hgl:2:40 warning/requires.unused GEN-16i",
            "m.hgl:4:18 constraint/requires.unmet GEN-3",
            "m.hgl:7:29 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-7c condition 6, GEN-7r: the entire conjunct waits for an instance.
#[test]
fn compound_operator_conjuncts_are_judged_at_instantiation() {
    assert_found(
        &[
            "const fn each_both<...Ts>(xs: tuple<...Ts>) -> i64",
            "    requires each T in types(Ts) { T == i64 && add_(T, T) -> T } => 1",
            "const fn bad_each<U>(x: U) -> i64 => each_both((x, \"not_i64\"))",
            "const fn not_or<T, V>(x: T, y: V) -> i64",
            "    requires !(T == str || add_(V, V) -> V) => 1",
            "const fn bad_not<U>(y: U) -> i64 => not_or(\"still_str\", y)",
            "const BAD: i64 = bad_each(1)",
            "const ALSO_BAD: i64 = bad_not(true)",
        ],
        &[
            "m.hgl:3:48 warning/requires.unused GEN-16i",
            "m.hgl:8:18 constraint/requires.unmet GEN-3",
            "m.hgl:9:23 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-16h, UNIT-13, GEN-17: an option takes a constant or a single type.
#[test]
fn requirement_options_read_constants_and_pack_members() {
    assert_found(
        &[
            "enum Mode { fast, safe }",
            "const FAST: Mode = .fast",
            "operator paced<T, const mode: Mode = .safe>(x: T) -> T",
            "impl const fn paced<const mode: Mode = .safe>(x: i64) -> i64 => x",
            "const fn run_fast<T>(x: T) -> T requires paced{mode: FAST}(T) -> T => paced{mode: FAST}(x)",
            "const OK: i64 = run_fast(2)",
            "struct Check<T, ...Ts> requires each key in arg_keys(Ts) { eq_{abs: Ts[key]}(T, T) -> bool } { x: T }",
        ],
        &[],
    );
}

/// GEN-16h, GEN-10d, GEN-18, TST-1: invalid options reject where written.
#[test]
fn requirement_options_check_types_laws_and_visible_names() {
    assert_found(
        &[
            "enum Mode { fast, safe }",
            "operator paced<T, const mode: Mode = .safe>(x: T) -> T",
            "struct Checked<T> requires paced{mode: \"not_a_mode\"}(T) -> T {",
            "    value: T",
            "}",
            "const EPS: f64 = 0.1",
            "struct Wrong<T> requires eq_{abs: EPS}(T, T) -> bool { value: T }",
            "struct Many<T, ...Ts> requires eq_{abs: Ts}(T, T) -> bool { value: T }",
            "const fn law<T>(f: const fn(T, T) -> T) -> i64 requires associative{bogus: 1}(f) => 1",
            "test local {",
            "    impl const fn paced{secret: i64 = 0}(x: bool) -> bool => x",
            "}",
            "struct Hidden<T> requires paced{secret: i64}(T) -> T { value: T }",
        ],
        &[
            "m.hgl:4:40 type/type.mismatch EXPR-5",
            "m.hgl:8:35 constraint/requirement.operand GEN-16h",
            "m.hgl:9:41 type/type.not_a_type GEN-2",
            "m.hgl:10:57 local:constraint/requirement.callee GEN-16a",
            "m.hgl:14:33 name/argument.unknown GEN-16h",
        ],
    );
}

/// OPS-2, GEN-16b, GEN-16h: the instance selects the whole nullable pair.
#[test]
fn nullable_comparisons_keep_per_instance_selection() {
    let checked = assert_found(
        &[
            "struct Box { x: i64 }",
            "impl const fn eq_{abs: f64 = 0.0}(a: Box?, b: Box?) -> bool => true",
            "const fn apply<U>(f: const fn(U) -> bool, v: U) -> bool => f(v)",
            "fn in_graph_lambda<T>(a: T?, b: T?) -> bool requires eq_(T?, T?) -> bool =>",
            "    apply(fn(v) => v == b, a)",
            "const fn with_req_option<T>(a: T?, b: T?) -> bool requires eq_{abs: f64}(T?, T?) -> bool =>",
            "    a == b",
            "const fn configured_member<T>(a: T?, b: T?) -> bool requires T in {Box} =>",
            "    a =={abs: 0.5} b",
            "const CALL_MEMBER: bool = configured_member<Box>(Box(x: 1), Box(x: 1))",
            "impl const fn ne_{abs: f64 = 0.0}(a: Box?, b: Box?) -> bool => false",
            "const fn different<T>(a: T?, b: T?) -> bool requires ne_{abs: f64}(T?, T?) -> bool => a !={abs: 0.5} b",
            "const OTHER: bool = different<Box>(null, null)",
        ],
        &["m.hgl:8:7 warning/requires.incomplete GEN-16i"],
    );
    assert_eq!(
        crate::common::selected_in_instances(&checked, "different"),
        ["value ne_<>(f64, Box?, Box?)"]
    );
    assert_eq!(
        crate::common::selected_in_instances(&checked, "configured_member"),
        ["value eq_<>(f64, Box?, Box?)"]
    );
}

/// GEN-7b, FN-17: the callback result must agree with the stated use.
#[test]
fn a_void_operator_cannot_supply_a_value_callback() {
    assert_found(
        &[
            "operator act<T>(x: T)",
            "impl const fn act(x: i64) {}",
            "const fn run_val<T>(f: const fn(T) -> str, x: T) -> str => f(x)",
            "const fn bad<T>(x: T) -> str requires act(T) => run_val(act, x)",
            "operator measure<T>(x: T) -> i64",
            "impl const fn measure(x: i64) -> i64 => 1",
            "const fn run_void<T>(f: const fn(T), x: T) { f(x) }",
            "const fn wrong<T>(x: T) requires measure(T) -> i64 { run_void(measure, x) }",
        ],
        &[
            "m.hgl:5:57 operator/operator.no_candidate FN-17",
            "m.hgl:9:63 operator/operator.no_candidate FN-17",
        ],
    );
}

/// GEN-16h, GEN-16i: an option fits as it does at an ordinary call.
#[test]
fn requirement_options_admit_widened_values() {
    assert_found(
        &[
            "operator pick<T>(x: T) -> i64",
            "impl const fn pick{fallback: i64?}(x: bool) -> i64 => 1",
            "impl const fn pick{fallback: list<i64>}(x: str) -> i64 => 2",
            "const fn one<T>(x: T) -> i64 requires pick{fallback: i64?}(T) -> i64 => pick{fallback: 1}(x)",
            "const fn absent<T>(x: T) -> i64 requires pick{fallback: i64?}(T) -> i64 => pick{fallback: null}(x)",
            "const fn many<T>(x: T) -> i64 requires pick{fallback: list<i64>}(T) -> i64 => pick{fallback: [1, 2]}(x)",
            "const OK: i64 = one(true) + absent(true) + many(\"x\")",
        ],
        &[],
    );
}

/// GEN-16i, GEN-7j: only the loop may disappear when composing the body.
#[test]
fn excluded_distinguishes_a_lambda_loop_from_a_runtime_type_test() {
    assert_found(
        &[
            TOTAL,
            "const fn apply(f: const fn() -> i64) -> i64 => f()",
            "const fn looped<T, const N: i64>(xs: list<T, N>) -> i64 requires T in {i64, bool} => apply(fn() -> i64 {",
            "    for x in xs { let sum = total(x, x) }",
            "    return 1",
            "})",
            "abstract struct Shape { id: i64 }",
            "struct Box<T> : Shape { value: T }",
            "const fn runtime<T>(s: Shape, x: T) -> T requires T in {i64, bool} {",
            "    if s is Box<T> { return total(x, x) }",
            "    return x",
            "}",
        ],
        &["m.hgl:10:62 warning/requires.excluded GEN-16i"],
    );
}

/// GEN-16i: the candidate rejected by the flag cannot state the lambda's use.
#[test]
fn discarded_callback_trials_do_not_use_requirements() {
    assert_found(
        &[
            "operator choose<F, T, U>(f: F, x: T, flag: U) -> i64",
            "impl const fn choose<T>(f: const fn(T) -> T, x: T, flag: bool) -> i64 => 1",
            "impl const fn choose<T>(f: const fn(i64) -> i64, x: T, flag: i64) -> i64 => f(1)",
            "const fn picked<T>(x: T) -> i64 requires add_(T, T) -> T => choose(fn(v) => v + v, x, 1)",
            "const fn chosen<T>(x: T) -> i64 requires add_(T, T) -> T => choose(fn(v) => v + v, x, true)",
            // The trial mentions the same requirement as a retained call.
            "const fn prior<T>(x: T) -> T requires add_(T, T) -> T {",
            "    let y = x + x",
            "    let other = choose(fn(v) => v + v, x, 1)",
            "    return y",
            "}",
        ],
        &["m.hgl:5:42 warning/requires.unused GEN-16i"],
    );
}

/// GEN-16i, FN-17, ERR-10: the dropped sum uses i64 addition. Only
/// the second body also uses the addition its requirement states.
#[test]
fn a_dropped_callback_sum_keeps_its_requirement_judgement() {
    assert_found(
        &[
            "operator visit(f: const fn(i64), x: i64)",
            "impl const fn visit(f: const fn(i64), x: i64) { f(x) }",
            "const fn other<T>(a: T, n: i64) requires add_(T, T) -> T { visit(fn(v) => v + v, n) }",
            "const fn used<T>(a: T, n: i64) -> T requires add_(T, T) -> T {",
            "    visit(fn(v) => v + v, n)",
            "    return a + a",
            "}",
        ],
        &[
            "m.hgl:4:42 warning/requires.unused GEN-16i",
            "m.hgl:4:75 warning/statement.no_effect ERR-10",
            "m.hgl:6:20 warning/statement.no_effect ERR-10",
        ],
    );
}

/// GEN-7r, UNIT-8: emission needs a concrete answer in the omitted argument.
#[test]
fn omitted_helper_carries_the_selected_seed() {
    use hgl_analyser::call_inputs::{LeftOut, left_out};
    use hgl_analyser::hir::{Answer, Callee, ExprKind, Stmt};
    use hgl_analyser::{Argument, Detail, Scalar, Type};
    let checked = assert_found(
        &[
            "operator seed() -> i64",
            "impl const fn seed() -> i64 => 7",
            "const fn pick_seed<T>() -> T requires seed() -> T => seed()",
            "const fn ok_default<U>(v: U, x: U = pick_seed<U>()) -> U => x",
            "const OK: i64 = ok_default(10)",
            "const fn read_seed() -> i64 => ok_default(10)",
        ],
        &[],
    );
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = crate::common::body(&checked, "read_seed")
        .statements
        .as_slice()
    else {
        panic!("expected one return")
    };
    let ExprKind::Call { callee, .. } = &call.kind else {
        panic!("expected ok_default")
    };
    let (module, declaration) = callee.declaration().unwrap();
    let Detail::Callable(signature) = &checked.program.modules[module].details[declaration] else {
        panic!("expected a signature")
    };
    let Some(LeftOut::Default(default)) =
        left_out(&checked.program, callee, 1, &signature.parameters[1])
    else {
        panic!("expected an omitted default")
    };
    let ExprKind::Call {
        callee:
            Callee::Function {
                generics,
                requirements,
                ..
            },
        ..
    } = &default.kind
    else {
        panic!("expected pick_seed")
    };
    assert_eq!(generics, &[Argument::Type(Type::Scalar(Scalar::I64))]);
    let [Answer::Candidate { operator, .. }] = requirements.as_slice() else {
        panic!("{requirements:?}")
    };
    assert_eq!(
        checked.program.modules[operator.0].declarations[operator.1].name,
        "seed"
    );
}

/// GEN-7r, UNIT-8: two omissions can defer the same callee conjunct.
#[test]
fn repeated_helper_checks_only_the_default_left_out() {
    assert_found(
        &[
            "const fn need_add<T>() -> i64 requires add_(T, T) -> T => 1",
            "const fn f<U>(v: U, a: i64 = need_add<U>(), b: i64 = need_add<U>()) -> i64 => b",
            "const BAD: i64 = f(true, 0)",
            "const OK: i64 = f(1, 0)",
            "const BOTH: i64 = f(true, 0, 0)",
        ],
        &[
            "m.hgl:2:40 warning/requires.unused GEN-16i",
            "m.hgl:4:18 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-6g, GEN-7r, FN-17, FN-18: both inherited and candidate defaults
/// have the bindings of the selected callback.
#[test]
fn bare_and_deferred_callbacks_check_their_configuration() {
    assert_found(
        &[
            "const fn need_add<T>() -> i64 requires add_(T, T) -> T => 1",
            "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
            "operator relay<U>{opt: i64 = need_add<U>()}(v: U) -> i64",
            "impl const fn relay{opt: i64}(v: bool) -> i64 => opt",
            "impl const fn relay{opt: i64}(v: i64) -> i64 => opt",
            "const BAD: i64 = apply(relay, true)",
            "const GOOD: i64 = apply(relay, 1)",
            "operator inner<V>(v: V) -> i64",
            "impl const fn inner<U>{opt: i64 = need_add<U>()}(v: list<U>) -> i64 => opt",
            "const fn through<T>(v: T) -> i64 requires inner(T) -> i64 => apply(inner, v)",
            "const OTHER: i64 = through([true])",
            "const WORKS: i64 = through([1])",
            "impl const fn relay{opt: i64 = 42}(v: str) -> i64 => opt",
            "const OWN: i64 = apply(relay, \"text\")",
        ],
        &[
            "m.hgl:2:40 warning/requires.unused GEN-16i",
            "m.hgl:7:24 constraint/requires.unmet GEN-3",
            "m.hgl:12:20 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-1b, GEN-6d, FN-17: a result-only parameter admits no result.
#[test]
fn result_only_operator_can_supply_a_void_callback() {
    assert_found(
        &[
            "operator act<T, R>(x: T) -> R",
            "impl const fn act(x: i64) {}",
            "const fn run_void<T>(f: const fn(T), x: T) { f(x) }",
            "const fn accept<T>(x: T) requires act(T) { run_void(act, x) }",
            "const fn use_it() { accept(1) }",
        ],
        &[],
    );
}

/// GEN-8, GEN-16h, ERR-9: reject the option even without an instance.
#[test]
fn required_value_options_must_be_valid_constants() {
    assert_found(
        &[
            "operator paced<T, const step: i64 = 1>(x: T) -> T",
            "struct Bad<T> requires paced{step: 1 // 0}(T) -> T { value: T }",
            "const fn inc<T>(x: T, n: i64) -> T requires paced{step: n + 1}(T) -> T => x",
            "struct Good<T, const N: i64> requires paced{step: N + 1}(T) -> T { value: T }",
        ],
        &[
            "m.hgl:3:36 type/constant.failure ERR-9",
            "m.hgl:4:57 type/generic.argument_constant GEN-8",
        ],
    );
}

/// GEN-5, OPS-2: the nullable fallback cannot discard a bad option.
#[test]
fn nullable_comparison_rejects_bad_options() {
    assert_found(
        &[
            "struct Box { x: i64 }",
            "impl const fn eq_{abs: f64 = 0.0}(a: Box?, b: Box?) -> bool => true",
            "const fn invalid<T>(a: T?, b: T?) -> bool requires T in {Box} => a =={abs: \"x\"} b",
        ],
        &["m.hgl:4:68 operator/operator.no_candidate OPS-2"],
    );
}

/// EXPR-5, GEN-16i: contextual fitting applies to a literal alone.
#[test]
fn nullable_float_options_fit_integer_literals() {
    assert_found(
        &[
            "operator pick<T>(x: T) -> i64",
            "impl const fn pick{fallback: f64?}(x: bool) -> i64 => 1",
            "const fn one<T>(x: T) -> i64 requires pick{fallback: f64?}(T) -> i64 => pick{fallback: 1}(x)",
            "const fn typed<T>(x: T, n: i64) -> i64 requires pick{fallback: f64?}(T) -> i64 => pick{fallback: n}(x)",
            "impl const fn pick{fallback: list<i64>}(x: str) -> i64 => 2",
            "const OK: i64 = one(true)",
        ],
        &["m.hgl:5:83 warning/requires.incomplete GEN-16i"],
    );
}

/// CTRL-16, GEN-7j, GEN-16i: runtime guards check both branches.
#[test]
fn a_mixed_guard_checks_both_branches() {
    assert_found(
        &[
            TOTAL,
            "const fn mix<T>(flag: bool, x: T) -> T requires T in {i64, bool} {",
            "    if flag || T is i64 { return total(x, x) }",
            "    return x",
            "}",
            "const fn by_type<T>(x: T) -> T requires T in {i64, bool} {",
            "    if T is i64 { return total(x, x) }",
            "    return x",
            "}",
        ],
        &["m.hgl:3:60 warning/requires.excluded GEN-16i"],
    );
}

/// FN-17d.3–4, GEN-2d: a bare reference leaves N unresolved.
/// GEN-6g, UNIT-8, ERR-9: an application can use the public default.
#[test]
fn inherited_callback_default_uses_the_public_value_default() {
    let mut lines = vec![
        "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
        "operator divide<T, const N: i64 = 0>{opt: i64 = 1 // N}(x: T) -> i64",
        "impl const fn divide<const N: i64 = 0>{opt: i64}(x: bool) -> i64 => opt",
        "const GOOD: i64 = apply(divide<bool, 1>, true)",
    ];
    assert_found(&lines, &[]);
    lines.push("const BAD: i64 = apply(divide, true)");
    assert_found(&lines, &["m.hgl:6:24 type/generic.unresolved FN-17"]);
    lines[4] = "const BAD: i64 = apply(divide<bool>, true)";
    assert_found(&lines, &["m.hgl:3:49 type/constant.failure UNIT-8"]);
}

/// GEN-7e, FN-18, UNIT-8: a more specific candidate can introduce a
/// default that the declaration's provisional callback did not have.
#[test]
fn provisional_callback_checks_the_final_candidates_default() {
    assert_found(
        &[
            "const fn need_add<T>() -> i64 requires add_(T, T) -> T => 1",
            "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
            "operator inner<V>(v: V) -> i64",
            "impl const fn inner<X>(v: X) -> i64 => 0",
            "impl const fn inner<U>{opt: i64 = need_add<U>()}(v: list<U>) -> i64 => opt",
            "const fn through<T>(v: T) -> i64 => apply(inner, v)",
            "const BAD: i64 = through([true])",
            "const GOOD: i64 = through([1])",
            "const PLAIN: i64 = through(true)",
        ],
        &[
            "m.hgl:2:40 warning/requires.unused GEN-16i",
            "m.hgl:8:18 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-8c, GEN-16h, ERR-9: an option can fail only once N is known.
#[test]
fn symbolic_constant_option_is_checked_when_given() {
    assert_found(
        &[
            "operator paced(v: i64) -> i64",
            "impl const fn paced<const step: i64>(v: i64) -> i64 => v",
            "const fn take<const N: i64>(v: i64) -> i64 requires paced{step: 1 // N}(i64) -> i64 => v",
            "const GOOD: i64 = take<1>(1)",
            "const BAD: i64 = take<0>(1)",
            // GEN-15: only the first of these two conditions skips the option.
            "const fn skip<const N: i64>(v: i64) -> i64 requires N == 0 || paced{step: 1 // N}(i64) -> i64 => v",
            "const fn read<const N: i64>(v: i64) -> i64 requires paced{step: 1 // N}(i64) -> i64 || N == 0 => v",
            "const SAFE: i64 = skip<0>(1)",
            "const FAIL: i64 = read<0>(1)",
        ],
        &[
            "m.hgl:4:53 warning/requires.unused GEN-16i",
            "m.hgl:6:18 type/constant.failure ERR-9",
            "m.hgl:10:19 type/constant.failure ERR-9",
        ],
    );
}

/// GEN-1b, FN-17c: the receiver can infer no result from a void operator.
#[test]
fn deferred_void_operator_binds_the_receivers_open_result() {
    use hgl_analyser::Argument;
    use hgl_analyser::hir::{Callee, ExprKind, walk_statements};

    let checked = assert_found(
        &[
            "operator act<T>(x: T)",
            "impl const fn act(x: i64) {}",
            "const fn invoke<V, R>(f: const fn(V) -> R, x: V) -> R => f(x)",
            "const fn accept<T>(x: T) requires act(T) { invoke(act, x) }",
            "const fn use_it() { accept(1) }",
        ],
        &[],
    );
    let mut results = Vec::new();
    walk_statements(
        &crate::common::body(&checked, "accept").statements,
        &mut |value| {
            if let ExprKind::Call {
                callee: Callee::Function { generics, .. },
                ..
            } = &value.kind
            {
                results.push(generics[1].clone());
            }
        },
    );
    assert_eq!(results, [Argument::NoResult]);
}

/// GEN-7e, FN-18, UNIT-8: only the winner supplies a callback default.
#[test]
fn a_provisional_callbacks_default_waits_for_selection() {
    let mut lines = vec![
        "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
        "operator inner<V>(v: V) -> i64",
        "impl const fn inner<X, const N: i64 = 0>{opt: i64 = 1 // N}(v: X) -> i64 => opt",
        "impl const fn inner<U>(v: list<U>) -> i64 => 42",
        "const fn through<T>(v: T) -> i64 => apply(inner, v)",
        "const GOOD: i64 = through([1])",
    ];
    assert_found(&lines, &[]);
    lines.push("const BAD: i64 = through(true)");
    assert_found(&lines, &["m.hgl:4:53 type/constant.failure UNIT-8"]);
}

/// GEN-8c, GEN-16h, ERR-9: preserve an evaluated fault through admission
/// of the public operator and the selected candidate alike.
#[test]
fn operator_admission_reports_a_failed_constant_option() {
    for public in [true, false] {
        let requirement = " requires paced{step: 1 // N}(i64) -> i64";
        let signature = "dispatch<const N: i64>(v: i64) -> i64";
        let operator = format!(
            "operator {signature}{}",
            if public { requirement } else { "" }
        );
        let candidate = format!(
            "impl const fn {signature}{} => v",
            if public { "" } else { requirement }
        );
        assert_found(
            &[
                "operator paced(v: i64) -> i64",
                "impl const fn paced<const step: i64>(v: i64) -> i64 => v",
                &operator,
                &candidate,
                "const GOOD: i64 = dispatch{N: 1}(1)",
                "const BAD: i64 = dispatch{N: 0}(1)",
                "operator skip<const N: i64>(v: i64) -> i64 requires N == 0 || paced{step: 1 // N}(i64) -> i64",
                "impl const fn skip<const N: i64>(v: i64) -> i64 => v",
                "const SAFE: i64 = skip{N: 0}(1)",
            ],
            &["m.hgl:7:18 type/constant.failure ERR-9"],
        );
    }
}

/// GEN-7b, FN-17c: a stated value arrow cannot witness a void callback.
#[test]
fn a_stated_result_cannot_supply_a_void_callback() {
    assert_found(
        &[
            "operator act<T, R>(x: T) -> R",
            "impl const fn act(x: i64) -> i64 => x",
            "const fn run_void<T>(f: const fn(T), x: T) { f(x) }",
            "const fn accept<T>(x: T) requires act(T) -> i64 { run_void(act, x) }",
        ],
        &["m.hgl:5:60 operator/operator.no_candidate FN-17"],
    );
}

/// GEN-6f, GEN-16h: a constant retains its type across candidate trials.
#[test]
fn module_constant_options_fit_each_candidate_in_either_order() {
    let nullable = "impl const fn paced<const step: i64?>(v: bool) -> bool => v";
    let plain = "impl const fn paced<const step: i64>(v: str) -> str => v";
    for (first, second) in [(nullable, plain), (plain, nullable)] {
        assert_found(
            &[
                "const STEP: i64 = 1",
                "operator paced<T>(v: T) -> T",
                first,
                second,
                "const fn relay<T>(v: T) -> T requires paced{step: STEP}(T) -> T => paced{step: STEP}(v)",
                "const STR: str = relay(\"x\")",
                "const BOOL: bool = relay(true)",
            ],
            &[],
        );
    }
}

/// EXPR-5, GEN-16i: list entries can widen in a literal only.
#[test]
fn list_option_literals_fit_the_stated_type() {
    assert_found(
        &[
            "operator pick<T>(x: T) -> i64",
            "impl const fn pick{fallback: i64?}(x: bool) -> i64 => 1",
            "impl const fn pick{fallback: list<f64>}(x: str) -> i64 => 2",
            "const fn many<T>(x: T) -> i64 requires pick{fallback: list<f64>}(T) -> i64 => pick{fallback: [1, 2]}(x)",
            "const fn typed<T>(x: T, n: list<i64>) -> i64 requires pick{fallback: list<f64>}(T) -> i64 => pick{fallback: n}(x)",
            "const OK: i64 = many(\"x\")",
        ],
        &["m.hgl:6:94 warning/requires.incomplete GEN-16i"],
    );
}

/// GEN-16i: retain the stated type of a fitting option in the suggestion.
#[test]
fn incomplete_reports_only_the_mismatched_option() {
    let checked = assert_found(
        &[
            "operator pick<T>(x: T) -> i64",
            "impl const fn pick<const z: i64>{fallback: f64?}(x: bool) -> i64 => 1",
            "impl const fn pick{fallback: list<i64>}(x: str) -> i64 => 2",
            "const fn one<T>(x: T) -> i64 requires pick{fallback: f64?, z: 1}(T) -> i64 => pick{fallback: 1, z: 2}(x)",
        ],
        &["m.hgl:5:79 warning/requires.incomplete GEN-16i"],
    );
    for text in [
        "gives its option `z` another constant",
        "pick{fallback: f64?, z: 2}(T) -> i64",
    ] {
        assert!(checked.report.contains(text), "{}", checked.report);
    }
}

/// GEN-16h.2: the option belongs to the callee's generic scope.
#[test]
fn required_options_keep_the_declaring_parameters_type() {
    assert_found(
        &[
            "operator paced<T>(v: T) -> T",
            "impl const fn paced<const step: i64>(v: bool) -> bool => v",
            "impl const fn paced<const step: bool>(v: str) -> str => v",
            "const fn take<const N: i64>(v: str) -> str requires paced{step: N}(str) -> str => v",
            "const BAD: str = take<1>(\"x\")",
            "const fn take_bool<const N: bool>(v: str) -> str requires paced{step: N}(str) -> str => paced{step: N}(v)",
            "const GOOD: str = take_bool<true>(\"x\")",
        ],
        &[
            "m.hgl:5:53 warning/requires.unused GEN-16i",
            "m.hgl:6:18 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-13, GEN-16h.3: a dependent slot takes the type the operand binds.
#[test]
fn required_options_fit_the_resolved_value_parameter() {
    assert_found(
        &[
            "operator pick<T>(v: T) -> T",
            "impl const fn pick<U, const fallback: U>(v: U) -> U => v",
            "const fn take<T>(v: T) -> T requires pick{fallback: \"b\"}(T) -> T => v",
            "const GOOD: str = take(\"a\")",
            "const BAD: i64 = take(1)",
        ],
        &[
            "m.hgl:4:38 warning/requires.unused GEN-16i",
            "m.hgl:6:18 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-5h, GEN-5i: an integer fit settles precision before its guard fails.
#[test]
fn required_integer_option_keeps_precision_when_a_guard_fails() {
    assert_found(
        &[
            "operator paced<T>(v: T) -> i64",
            "impl const fn paced<T, const step: i64>(v: T) -> i64 requires step == 2 => step",
            "impl const fn paced<const step: f64>(v: str) -> i64 => 1",
            "const fn take<T>(v: T) -> i64 requires paced{step: 1}(T) -> i64 => 1",
            "const fn float_step<T>(v: T) -> i64 requires paced{step: 1.0}(T) -> i64 => 1",
            "const BAD: i64 = take(\"a\")",
            "const GOOD: i64 = float_step(\"a\")",
        ],
        &[
            "m.hgl:5:40 warning/requires.unused GEN-16i",
            "m.hgl:6:46 warning/requires.unused GEN-16i",
            "m.hgl:7:18 constraint/requires.unmet GEN-3",
        ],
    );
}

const INTEGER_STEP: &str = "impl const fn paced<const step: i64>(v: bool) -> bool => v";
const FLOAT_STEP: &str = "impl const fn paced<const step: f64>(v: str) -> str => v";

/// GEN-16h, EXPR-5: identical i64 readings need not have the same f64 reading.
#[test]
fn cached_requirements_separate_literal_and_typed_options() {
    let literal = "paced{step: 1}(str) -> str";
    let typed = "paced{step: STEP}(str) -> str";
    for (first, second) in [(INTEGER_STEP, FLOAT_STEP), (FLOAT_STEP, INTEGER_STEP)] {
        for (left, right) in [(literal, typed), (typed, literal)] {
            assert_found(
                &[
                    "const STEP: i64 = 1",
                    "operator paced<T>(v: T) -> T",
                    first,
                    second,
                    "operator outer(v: str) -> str",
                    &format!("impl const fn outer(v: str) -> str requires {left} && {right} => v"),
                    "const fn check_it(v: str) -> str requires outer(str) -> str => v",
                    "const BAD: str = check_it(\"x\")",
                ],
                &[
                    "m.hgl:8:43 warning/requires.unused GEN-16i",
                    "m.hgl:9:18 constraint/requires.unmet GEN-3",
                ],
            );
        }
    }
}

const PACED: &str = "operator paced(v: i64) -> i64";
const PACED_IMPL: &str = "impl const fn paced<const step: i64>(v: i64) -> i64 => v";
const DISPATCH: &str =
    "operator dispatch<const N: i64>(v: i64) -> i64 requires paced{step: 1 // N}(i64) -> i64";
const DISPATCH_IMPL: &str = "impl const fn dispatch<const N: i64>(v: i64) -> i64 => v";

/// ERR-9, GEN-15: only a guard reached first can skip a failing option.
#[test]
fn nested_option_failure_survives_a_true_alternative() {
    assert_found(
        &[
            PACED,
            PACED_IMPL,
            DISPATCH,
            DISPATCH_IMPL,
            "const fn take<const M: i64>(v: i64) -> i64 requires dispatch{N: M}(i64) -> i64 || M == 0 => v",
            "const fn skip<const M: i64>(v: i64) -> i64 requires M == 0 || dispatch{N: M}(i64) -> i64 => v",
            "const GOOD: i64 = take<1>(1)",
            "const SAFE: i64 = skip<0>(1)",
            "const BAD: i64 = take<0>(1)",
        ],
        &["m.hgl:10:18 type/constant.failure ERR-9"],
    );
}

/// ERR-9, FN-17: a final callback reference retains its admission fault.
#[test]
fn callback_option_failure_is_not_a_template_mismatch() {
    assert_found(
        &[
            PACED,
            PACED_IMPL,
            DISPATCH,
            DISPATCH_IMPL,
            "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
            "const GOOD: i64 = apply(dispatch<1>, 1)",
            "const BAD: i64 = apply(dispatch<0>, 1)",
        ],
        &["m.hgl:8:24 type/constant.failure ERR-9"],
    );
}

/// GEN-6d, GEN-7b, FN-17: an omitted arrow cannot change a fixed result.
#[test]
fn unarrowed_requirement_respects_the_fixed_callback_result() {
    assert_found(
        &[
            "operator measure<T>(x: T) -> i64",
            "impl const fn measure(x: i64) -> i64 => 1",
            "const fn run_val<T>(f: const fn(T) -> str, x: T) -> str => f(x)",
            "const fn bad<T>(x: T) -> str requires measure(T) => run_val(measure, x)",
            "operator open_result<T, R>(x: T) -> R",
            "impl const fn open_result(x: i64) -> str => \"value\"",
            "const fn good<T>(x: T) -> str requires open_result(T) => run_val(open_result, x)",
            "const GOOD: str = good(1)",
        ],
        &["m.hgl:5:61 operator/operator.no_candidate FN-17"],
    );
}

/// FN-20, UNIT-8, GEN-7r: expect lines omit defaults just like the body.
#[test]
fn expect_lines_check_omitted_callback_defaults() {
    assert_found(
        &[
            "const fn need_add<T>() -> i64 requires add_(T, T) -> T => 1",
            "const fn relay<U>{opt: i64 = need_add<U>()}(v: U) -> i64 => opt",
            "const fn apply<V>(f: const fn(V) -> i64, v: V) -> i64 => f(v)",
            "const fn direct(x: bool) -> bool",
            "    expect apply(relay, x) > 0 raises \"numeric.out_of_range\"",
            "{ return x }",
            "const fn generic<T>(x: T) -> T",
            "    expect apply(relay, x) > 0 raises \"numeric.out_of_range\"",
            "{ return x }",
            "const GOOD: i64 = generic(1)",
            "const BAD: bool = generic(true)",
        ],
        &[
            "m.hgl:2:40 warning/requires.unused GEN-16i",
            "m.hgl:6:18 constraint/requires.unmet GEN-3",
            "m.hgl:12:19 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-16i, EXPR-5: the stated type decides a literal's contextual reading.
#[test]
fn a_stated_constant_fits_literals_in_both_candidate_orders() {
    for (first, second) in [(INTEGER_STEP, FLOAT_STEP), (FLOAT_STEP, INTEGER_STEP)] {
        assert_found(
            &[
                "const STEP: i64 = 1",
                "operator paced<T>(v: T) -> T",
                first,
                second,
                "const fn lit<T>(v: T) -> T requires paced{step: 1.0}(T) -> T => paced{step: 1}(v)",
                "const fn typed<T>(v: T) -> T requires paced{step: 1.0}(T) -> T => paced{step: STEP}(v)",
            ],
            &["m.hgl:7:67 warning/requires.incomplete GEN-16i"],
        );
    }
}

/// GEN-6d.4, GEN-7b.4: an arrow can state the plain result of a candidate.
#[test]
fn an_arrow_can_select_the_plain_callback_result() {
    for result in ["i64?", "result<i64, error>"] {
        assert_found(
            &[
                &format!("operator measure<T>(x: T) -> {result}"),
                "impl const fn measure(x: i64) -> i64 => x",
                "const fn run_val<T>(f: const fn(T) -> i64, x: T) -> i64 => f(x)",
                "const fn good<T>(x: T) -> i64 requires measure(T) -> i64 => run_val(measure, x)",
                "const GOOD: i64 = good(1)",
            ],
            &[],
        );
    }
}

/// FN-17b.1, GEN-7b: callback results must agree before instantiation.
#[test]
fn a_fixed_callback_result_does_not_widen() {
    assert_found(
        &[
            "operator measure<T>(x: T) -> i64",
            "impl const fn measure(x: i64) -> i64 => x",
            "const fn run_val<T>(f: const fn(T) -> i64?, x: T) -> i64? => f(x)",
            "const fn bad<T>(x: T) -> i64? requires measure(T) => run_val(measure, x)",
            "const fn exact<T>(f: const fn(T) -> i64, x: T) -> i64 => f(x)",
            "const fn good<T>(x: T) -> i64 requires measure(T) => exact(measure, x)",
            "const GOOD: i64 = good(1)",
        ],
        &["m.hgl:5:62 operator/operator.no_candidate FN-17"],
    );
}

/// GEN-15, GEN-16h.3: a known incompatible option makes the call false.
#[test]
fn negation_accepts_an_option_with_no_viable_reading() {
    assert_found(
        &[
            "operator paced<T>(v: T) -> T",
            "impl const fn paced<const step: bool>(v: str) -> str => v",
            "const fn skip<T, const N: T>() -> bool requires !(paced{step: N}(str) -> str) => true",
            "const GOOD: bool = skip<i64, 1>()",
            "const BAD: bool = skip<bool, true>()",
        ],
        &["m.hgl:6:19 constraint/requires.unmet GEN-3"],
    );
}

/// GEN-2b, GEN-12, GEN-16h.3: infer U from the first declared option.
#[test]
fn two_dependent_options_infer_a_shared_type() {
    for (good, bad) in [
        ("first: 1, second: 2", "first: 1, second: \"x\""),
        ("second: 2, first: 1", "second: \"x\", first: 1"),
    ] {
        assert_found(
            &[
                "operator both<V>(v: V) -> i64",
                "impl const fn both<U, const first: U, const second: U>(v: i64) -> i64 => v",
                &format!("const fn good<T>(v: T) -> i64 requires both{{{good}}}(T) -> i64 => 1"),
                &format!("const fn bad<T>(v: T) -> i64 requires both{{{bad}}}(T) -> i64 => 1"),
                "const GOOD: i64 = good(1)",
                "const BAD: i64 = bad(1)",
            ],
            &[
                "m.hgl:4:40 warning/requires.unused GEN-16i",
                "m.hgl:5:39 warning/requires.unused GEN-16i",
                "m.hgl:7:18 constraint/requires.unmet GEN-3",
            ],
        );
    }
}

/// EXPR-5, GEN-6f, GEN-16h.3: the guard sees the rounded f64 value.
#[test]
fn a_guard_reads_the_fitted_dependent_option() {
    check_fitted_guard(
        "operator pick<T>(v: T) -> T",
        "impl const fn pick<U, const fallback: U>(v: U) -> U requires fallback == 9007199254740992.0 => v",
    );
}

/// GEN-2d.3: the default copies the value in the inferred type.
#[test]
fn a_default_copies_the_fitted_dependent_option() {
    check_fitted_guard(
        "operator pick<T>(v: T) -> T",
        "impl const fn pick<U, const fallback: U, const other: U = fallback>(v: U) -> U requires other == 9007199254740992.0 => v",
    );
}

/// GEN-5 A6, GEN-16h.3: the public guard uses the inferred public type.
#[test]
fn a_public_guard_reads_the_fitted_dependent_option() {
    check_fitted_guard(
        "operator pick<T, const fallback: T>(v: T) -> T requires fallback == 9007199254740992.0",
        "impl const fn pick<U, const fallback: U>(v: U) -> U => v",
    );
}

fn check_fitted_guard(public: &str, candidate: &str) {
    assert_found(
        &[
            public,
            candidate,
            "const fn take<T>(v: T) -> T requires pick{fallback: 9007199254740993}(T) -> T => v",
            "const fn real<T>(v: T) -> T requires pick{fallback: 9007199254740992.0}(T) -> T => v",
            "const GOOD: f64 = take(1.0)",
            "const EXACT: f64 = real(1.0)",
            "const BAD: i64 = take(1)",
        ],
        &[
            "m.hgl:4:38 warning/requires.unused GEN-16i",
            "m.hgl:5:38 warning/requires.unused GEN-16i",
            "m.hgl:8:18 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-16d.2, GEN-16e: only a repeat with the same viable readings cycles.
#[test]
fn active_requirements_separate_literal_and_typed_options() {
    for step in ["STEP", "1"] {
        let guarded = format!(
            "impl const fn paced<const step: f64>(v: str) -> str requires !(paced{{step: {step}}}(str) -> str) => v"
        );
        for (first, second) in [
            (INTEGER_STEP, guarded.as_str()),
            (guarded.as_str(), INTEGER_STEP),
        ] {
            let expected = if step == "1" {
                "m.hgl:6:43 constraint/requires.cycle GEN-16"
            } else {
                "m.hgl:6:43 warning/requires.unused GEN-16i"
            };
            assert_found(
                &[
                    "const STEP: i64 = 1",
                    "operator paced<T>(v: T) -> T",
                    first,
                    second,
                    "const fn check_it(v: str) -> str requires paced{step: 1}(str) -> str => v",
                    "const OUT: str = check_it(\"x\")",
                ],
                &[expected],
            );
        }
    }
}

/// GEN-16i.2: the stated literal can match the typed use as i64.
#[test]
fn a_stated_literal_fits_typed_uses_in_both_candidate_orders() {
    for (first, second) in [(INTEGER_STEP, FLOAT_STEP), (FLOAT_STEP, INTEGER_STEP)] {
        assert_found(
            &[
                "const STEP: i64 = 1",
                "operator paced<T>(v: T) -> T",
                first,
                second,
                "const fn typed<T>(v: T) -> T requires paced{step: 1}(T) -> T => paced{step: STEP}(v)",
            ],
            &[],
        );
    }
}

/// GEN-16d.2, GEN-13: a dependent slot can also exclude a typed constant.
#[test]
fn a_dependent_option_can_rule_out_a_repeat() {
    for step in ["STEP", "1"] {
        let expected = if step == "1" {
            "m.hgl:5:43 constraint/requires.cycle GEN-16"
        } else {
            "m.hgl:5:43 warning/requires.unused GEN-16i"
        };
        assert_found(
            &[
                "const STEP: i64 = 1",
                "operator paced<T>(v: T) -> T",
                &format!(
                    "impl const fn paced<U, const step: U>(v: U) -> U requires !(paced{{step: {step}}}(f64) -> f64) => v"
                ),
                "const fn check_it(v: f64) -> f64 requires paced{step: 1}(f64) -> f64 => v",
                "const OUT: f64 = check_it(0.5)",
            ],
            &[expected],
        );
    }
}

/// FN-17b.1, GEN-7b.4: fallback to a requirement still needs agreement.
#[test]
fn a_plain_arrow_cannot_widen_for_a_callback() {
    // GEN-7b: only the second candidate works for every T. It supplies
    // the declared nullable result independently of the plain arrow.
    for (candidate, expected) in [
        (
            "impl const fn measure(x: i64) -> i64 => x",
            &["m.hgl:5:69 operator/operator.no_candidate FN-17"][..],
        ),
        ("impl const fn measure<T>(x: T) -> i64 => 1", &[]),
    ] {
        assert_found(
            &[
                "operator measure<T>(x: T) -> i64?",
                candidate,
                "const fn run_val<T>(f: const fn(T) -> i64?, x: T) -> i64? => f(x)",
                "const fn bad<T>(x: T) -> i64? requires measure(T) -> i64 => run_val(measure, x)",
                "const fn good<T>(x: T) -> i64? requires measure(T) -> i64 => measure(x)",
            ],
            expected,
        );
    }
}

/// EXPR-5, ERR-9, GEN-16h.3: choose the arithmetic before reporting overflow.
#[test]
fn an_open_option_waits_for_the_arithmetic_type() {
    assert_found(
        &[
            "operator pick<T>(v: T) -> T",
            "impl const fn pick<U, const fallback: U>(v: U) -> U => v",
            "const fn take<T>(v: T) -> T requires pick{fallback: 9223372036854775807 + 1}(T) -> T => v",
            "const GOOD: f64 = take(1.0)",
            "const BAD: i64 = take(1)",
        ],
        &[
            "m.hgl:4:38 warning/requires.unused GEN-16i",
            "m.hgl:6:18 type/constant.failure ERR-9",
        ],
    );
}

/// GEN-16d, GEN-16e: a failed unplaced reading cannot hide a real repeat.
#[test]
fn a_fitted_float_option_repeats_despite_unplaced_overflow() {
    assert_found(
        &[
            "operator paced<T>(v: T) -> T",
            "impl const fn paced<const step: f64>(v: str) -> str requires !(paced{step: 9223372036854775807 + 1}(str) -> str) => v",
            "const fn check_it(v: str) -> str requires paced{step: 9223372036854775807 + 1}(str) -> str => v",
            "const OUT: str = check_it(\"x\")",
        ],
        &["m.hgl:4:43 constraint/requires.cycle GEN-16"],
    );
}

/// GEN-5h.4, GEN-16h.3: R7 prefers all-float among literal readings.
#[test]
fn generic_options_take_part_in_literal_tie_breaking() {
    let mixed = "impl const fn both<const first: f64, const second: i64>(v: i64) -> i64 => v";
    let floats = "impl const fn both<const first: f64, const second: f64>(v: i64) -> i64 => v";
    for (one, two) in [(mixed, floats), (floats, mixed)] {
        assert_found(
            &[
                "const STEP: i64 = 2",
                "operator both(v: i64) -> i64",
                one,
                two,
                "const fn lit(v: i64) -> i64 requires both{first: 1, second: 2}(i64) -> i64 => v",
                "const fn typed(v: i64) -> i64 requires both{first: 1, second: STEP}(i64) -> i64 => v",
                "const GOOD: i64 = lit(1)",
                "const MIXED: i64 = typed(1)",
            ],
            &[
                "m.hgl:6:38 warning/requires.unused GEN-16i",
                "m.hgl:7:40 warning/requires.unused GEN-16i",
            ],
        );
    }
}

/// GEN-16i.2, GEN-2b: a second operand supplies the option context.
#[test]
fn a_stated_option_uses_the_type_fixed_by_an_operand() {
    assert_found(
        &[
            "const STEP: i64 = 1",
            "operator paced<T, V>(v: T, w: V) -> T",
            "impl const fn paced<U, const step: U>(v: str, w: U) -> str => v",
            "const fn lit<T>(v: T, w: f64) -> T requires paced{step: 1.0}(T, f64) -> T => paced{step: 1}(v, w)",
            "const fn typed<T>(v: T, w: f64) -> T requires paced{step: 1.0}(T, f64) -> T => paced{step: STEP}(v, w)",
            "const fn whole<T>(v: T, w: f64) -> T requires paced{step: 1}(T, f64) -> T => paced{step: STEP}(v, w)",
        ],
        &[
            "m.hgl:6:80 warning/requires.incomplete GEN-16i",
            "m.hgl:7:78 warning/requires.incomplete GEN-16i",
        ],
    );
}

/// GEN-16d, EXPR-5: a repeat can also infer the float context from an operand.
#[test]
fn a_dependent_float_option_repeats_despite_unplaced_overflow() {
    assert_found(
        &[
            "operator paced<T>(v: T) -> T",
            "impl const fn paced<U, const step: U>(v: U) -> U requires !(paced{step: 9223372036854775807 + 1}(f64) -> f64) => v",
            "const fn check_it(v: f64) -> f64 requires paced{step: 9223372036854775807 + 1}(f64) -> f64 => v",
            "const OUT: f64 = check_it(1.0)",
        ],
        &["m.hgl:4:43 constraint/requires.cycle GEN-16"],
    );
}

/// GEN-2d.3,5: a default can name a later option, including through another default.
#[test]
fn a_forward_default_copies_the_fitted_option() {
    for parameters in [
        "const other: U = fallback, const fallback: U",
        "const other: U = middle, const middle: U = fallback, const fallback: U",
    ] {
        check_fitted_guard(
            "operator pick<T>(v: T) -> T",
            &format!(
                "impl const fn pick<U, {parameters}>(v: U) -> U requires other == 9007199254740992.0 => v"
            ),
        );
    }
}

/// GEN-6f, GEN-16h.3, EXPR-5: the written call and its requirement fit alike.
#[test]
fn a_body_call_fits_the_dependent_option_before_its_guard() {
    assert_found(
        &[
            "operator pick<T>(v: T) -> T",
            "impl const fn pick<U, const fallback: U>(v: U) -> U requires fallback == 9007199254740992.0 => v",
            "const fn take<T>(v: T) -> T requires pick{fallback: 9007199254740993}(T) -> T => pick{fallback: 9007199254740993}(v)",
            "const GOOD: f64 = take(1.0)",
            "const BAD: i64 = take(1)",
        ],
        &["m.hgl:6:18 constraint/requires.unmet GEN-3"],
    );
}

/// GEN-5 A5, GEN-16h.3, ERR-9: only an applicable context can report overflow.
#[test]
fn a_rejected_operand_cannot_report_its_option_failure() {
    for (one, two) in [(INTEGER_STEP, FLOAT_STEP), (FLOAT_STEP, INTEGER_STEP)] {
        assert_found(
            &[
                "operator paced<T>(v: T) -> T",
                one,
                two,
                "const fn take<T>(v: T) -> T requires paced{step: 9223372036854775807 + 1}(T) -> T => v",
                "const GOOD: str = take(\"x\")",
                "const BAD: bool = take(true)",
            ],
            &[
                "m.hgl:5:38 warning/requires.unused GEN-16i",
                "m.hgl:7:19 type/constant.failure ERR-9",
            ],
        );
    }
}

/// FN-17b.1, GEN-6d, GEN-7b.4: list inputs fix the unarrowed result.
#[test]
fn a_list_input_fixes_the_callback_result() {
    check_list_callback_result("", 72);
}

fn check_list_callback_result(mark: &str, column: usize) {
    for result in ["U", "U?", "result<U, error>"] {
        let list = format!("list<i64>{mark}");
        assert_found(
            &[
                &format!("operator measure<T, U>(x: T, y: list<U>{mark}) -> {result}"),
                &format!("impl const fn measure(x: i64, y: {list}) -> i64 => x"),
                &format!(
                    "const fn run_val<T>(f: const fn(T, {list}) -> str, x: T) -> str => f(x, [1])"
                ),
                &format!(
                    "const fn bad<T>(x: T) -> str requires measure(T, {list}) => run_val(measure, x)"
                ),
                &format!(
                    "const fn exact<T>(f: const fn(T, {list}) -> i64, x: T) -> i64 => f(x, [1])"
                ),
                &format!(
                    "const fn good<T>(x: T) -> i64 requires measure(T, {list}) => exact(measure, x)"
                ),
                "const GOOD: i64 = good(1)",
            ],
            &[&format!(
                "m.hgl:5:{column} operator/operator.no_candidate FN-17"
            )],
        );
    }
}

/// Check the last option of the candidate recorded for the named call (GEN-16).
fn selected_option_type(checked: &Checked, function: &str) -> String {
    selected_option(checked, function).0
}

/// The declared option type and the inferred candidate arguments (GEN-2b).
fn selected_option(checked: &Checked, function: &str) -> (String, Vec<hgl_analyser::Argument>) {
    use hgl_analyser::hir::{Answer, Callee, ExprKind, walk_statements};
    use hgl_analyser::{Detail, GenericKind};
    let mut selected = Vec::new();
    walk_statements(
        &crate::common::body(checked, function).statements,
        &mut |expr| {
            let ExprKind::Call { callee, .. } = &expr.kind else {
                return;
            };
            let (module, declaration, generics) = match callee {
                Callee::Candidate {
                    module,
                    declaration,
                    generics,
                    ..
                } => (module, declaration, generics),
                Callee::Function { requirements, .. } => {
                    let [
                        Answer::Candidate {
                            module,
                            declaration,
                            generics,
                            ..
                        },
                    ] = requirements.as_slice()
                    else {
                        return;
                    };
                    (module, declaration, generics)
                }
                _ => return,
            };
            if let Detail::Callable(signature) =
                &checked.program.modules[*module].details[*declaration]
                && let GenericKind::Value(ty) = &signature.generics.last().unwrap().kind
            {
                selected.push((ty.to_string(), generics.clone()));
            }
        },
    );
    assert_eq!(selected.len(), 1);
    selected.pop().unwrap()
}

/// GEN-5e.1, GEN-5l.6: the exact generic place outranks a nullable one.
#[test]
fn an_exact_generic_option_wins_in_either_order() {
    for ty in ["i64", "f64"] {
        let exact = format!("impl const fn paced<const step: {ty}>(v: i64) -> i64 => 1");
        let wider = format!("impl const fn paced<const step: {ty}?>(v: i64) -> i64 => 2");
        for (one, two) in [(&exact, &wider), (&wider, &exact)] {
            let checked = assert_found(
                &[
                    PACED,
                    one,
                    two,
                    "const fn take<T>(v: T) -> T requires paced{step: 1}(T) -> T => v",
                    "const fn picked() -> i64 => take(1)",
                ],
                &["m.hgl:5:38 warning/requires.unused GEN-16i"],
            );
            assert_eq!(selected_option_type(&checked, "picked"), ty);
        }
    }
}

/// GEN-5h.2,4: R7 compares literal entries inside generic list options.
#[test]
fn aggregate_generic_options_break_literal_ties() {
    let mixed = "impl const fn both<const first: f64, const second: list<i64>>(v: i64) -> i64 => v";
    let floats =
        "impl const fn both<const first: f64, const second: list<f64>>(v: i64) -> i64 => v";
    for (one, two) in [(mixed, floats), (floats, mixed)] {
        let checked = assert_found(
            &[
                "const STEP: i64 = 2",
                "operator both(v: i64) -> i64",
                one,
                two,
                "const fn lit<T>(v: T) -> T requires both{first: 1, second: [2]}(T) -> T => v",
                "const fn typed<T>(v: T) -> T requires both{first: 1, second: [STEP]}(T) -> T => v",
                "const fn picked() -> i64 => lit(1)",
                "const fn fixed() -> i64 => typed(1)",
                "const fn written() -> i64 => both{first: 1, second: [2]}(1)",
                "const fn named() -> i64 => both{first: 1, second: [STEP]}(1)",
            ],
            &[
                "m.hgl:6:37 warning/requires.unused GEN-16i",
                "m.hgl:7:39 warning/requires.unused GEN-16i",
            ],
        );
        assert_eq!(selected_option_type(&checked, "picked"), "list<f64>");
        assert_eq!(selected_option_type(&checked, "fixed"), "list<i64>");
        assert_eq!(selected_option_type(&checked, "written"), "list<f64>");
        assert_eq!(selected_option_type(&checked, "named"), "list<i64>");
    }
}

/// GEN-2b, GEN-16i.2: an arrow can decide the type of the option.
#[test]
fn the_arrow_can_supply_the_stated_option_type() {
    assert_found(
        &[
            "const STEP: i64 = 1",
            "operator paced<T, R>(v: T) -> R",
            "impl const fn paced<U, const step: U>(v: str) -> U => step",
            "const fn lit<T>(v: T) -> f64 requires paced{step: 1.0}(T) -> f64 => paced{step: 1}(v)",
            "const fn typed<T>(v: T) -> f64 requires paced{step: 1.0}(T) -> f64 => paced{step: STEP}(v)",
        ],
        &["m.hgl:6:71 warning/requires.incomplete GEN-16i"],
    );
}

/// GEN-15, GEN-16h, ERR-9: even a sole failing option needs a matching operand.
#[test]
fn an_inapplicable_candidate_does_not_evaluate_the_only_option() {
    assert_found(
        &[
            "operator paced<T>(v: T) -> T",
            INTEGER_STEP,
            "const fn skip<T, const N: i64>() -> bool requires !(paced{step: 1 // N}(T) -> T) => true",
            "const GOOD: bool = skip<str, 0>()",
            "const BAD: bool = skip<bool, 0>()",
        ],
        &["m.hgl:6:19 type/constant.failure ERR-9"],
    );
}

/// GEN-5e, GEN-5h.4: crossed entry preferences tie until one candidate
/// takes both differing entries as float.
#[test]
fn crossed_generic_tuple_options_need_a_single_widest_candidate() {
    let left = "impl const fn both<const a: f64, const b: tuple<i64, f64>>(x: i64) -> i64 => x";
    let right = "impl const fn both<const a: f64, const b: tuple<f64, i64>>(x: i64) -> i64 => x";
    let all = "impl const fn both<const a: f64, const b: tuple<f64, f64>>(x: i64) -> i64 => x";
    let use_it = "const fn take<T>(v: T) -> T requires both{a: 1, b: (2, 3)}(T) -> T => v";
    let picked = "const fn picked() -> i64 => take(1)";
    let operator = "operator both(v: i64) -> i64";
    assert_found(
        &[operator, left, right, use_it, picked],
        &[
            "m.hgl:5:38 warning/requires.unused GEN-16i",
            "m.hgl:6:29 constraint/requires.unmet GEN-3",
        ],
    );
    let checked = assert_found(
        &[operator, left, right, all, use_it, picked],
        &["m.hgl:6:38 warning/requires.unused GEN-16i"],
    );
    assert_eq!(selected_option_type(&checked, "picked"), "tuple<f64, f64>");
}

/// UNIT-13: an option using a failed constant keeps its original diagnostic.
#[test]
fn a_failed_module_constant_in_a_dependent_option_is_already_diagnosed() {
    assert_found(
        &[
            "const BAD: i64 = 1 // 0",
            "operator pick<T>(v: T) -> T",
            "impl const fn pick<U, const fallback: U>(v: U) -> U => v",
            "const fn use_it() -> i64 => pick{fallback: BAD}(1)",
        ],
        &["m.hgl:2:18 type/constant.failure UNIT-13"],
    );
}

/// GEN-5l.6, TYPE-7: a shorthand member widens only for the nullable option.
#[test]
fn an_implied_member_prefers_the_exact_generic_option_in_either_order() {
    let exact = "impl const fn paced<const mode: Mode>(v: i64) -> i64 => 1";
    let wider = "impl const fn paced<const mode: Mode?>(v: i64) -> i64 => 2";
    for (one, two) in [(wider, exact), (exact, wider)] {
        let checked = assert_found(
            &[
                "enum Mode { fast, safe }",
                PACED,
                one,
                two,
                "const fn take<T>(v: T) -> T requires paced{mode: .fast}(T) -> T => v",
                "const fn picked() -> i64 => take(1)",
                "const fn written() -> i64 => paced{mode: .fast}(1)",
                "const fn empty<T>(v: T) -> T requires paced{mode: null}(T) -> T => v",
                "const fn absent() -> i64 => empty(1)",
            ],
            &[
                "m.hgl:6:38 warning/requires.unused GEN-16i",
                "m.hgl:9:39 warning/requires.unused GEN-16i",
            ],
        );
        assert_eq!(selected_option_type(&checked, "absent"), "Mode?");
        assert_eq!(selected_option_type(&checked, "picked"), "Mode");
        assert_eq!(selected_option_type(&checked, "written"), "Mode");
    }
}

/// GEN-2d.3,5, GEN-8d.2: requesting output resolves forward defaults together.
#[test]
fn public_option_defaults_resolve_in_either_order() {
    for params in [
        "const other: i64 = middle, const middle: i64 = fallback, const fallback: i64",
        "const fallback: i64, const middle: i64 = fallback, const other: i64 = middle",
    ] {
        assert_found(
            &[
                &format!("operator pick<{params}>(v: i64) -> i64"),
                &format!("impl const fn pick<{params}>(v: i64) -> i64 requires other == 1 => v"),
                "const fn take<T>(v: T) -> T requires pick{fallback: 1}(T) -> T => v",
                "const fn picked() -> i64 => take(1)",
                "const fn written() -> i64 => pick{fallback: 1}(1)",
            ],
            &["m.hgl:4:38 warning/requires.unused GEN-16i"],
        );
    }
    assert_found(
        &[
            "operator pick<const a: i64 = b, const b: i64 = a>(v: i64) -> i64",
            "impl const fn pick<const a: i64, const b: i64>(v: i64) -> i64 => v",
            "const fn cycle() -> i64 => pick(1)",
        ],
        &["m.hgl:4:28 type/generic.unresolved GEN-8"],
    );
}

/// GEN-2d, EXPR-5: the public guard reads a default in its inferred type.
#[test]
fn a_public_default_takes_the_fitted_type() {
    assert_found(
        &[
            "operator pick<T, const fallback: T = 9007199254740993>(v: T) -> T requires fallback == 9007199254740992.0",
            "impl const fn pick<U, const fallback: U>(v: U) -> U => v",
            "const fn take<T>(v: T) -> T requires pick(T) -> T => v",
            "const GOOD: f64 = take(1.0)",
            "const BAD: i64 = take(1)",
            "const fn written() -> f64 => pick(1.0)",
        ],
        &[
            "m.hgl:4:38 warning/requires.unused GEN-16i",
            "m.hgl:6:18 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-5l.2: compare individual option entries, even inside a collection.
#[test]
fn an_exact_list_entry_beats_a_nullable_entry() {
    let exact = "impl const fn paced<const step: list<i64>>(v: i64) -> i64 => 1";
    let wider = "impl const fn paced<const step: list<i64?>>(v: i64) -> i64 => 2";
    for (one, two) in [(wider, exact), (exact, wider)] {
        let checked = assert_found(
            &[
                PACED,
                one,
                two,
                "const fn take<T>(v: T) -> T requires paced{step: [1]}(T) -> T => v",
                "const fn picked() -> i64 => take(1)",
                "const fn written() -> i64 => paced{step: [1]}(1)",
            ],
            &["m.hgl:5:38 warning/requires.unused GEN-16i"],
        );
        for name in ["picked", "written"] {
            assert_eq!(selected_option_type(&checked, name), "list<i64>");
        }
    }
}

/// GEN-5e.3, GEN-5l.2: opposite exact matches cannot be broken by R7.
#[test]
fn crossed_option_widenings_stay_ambiguous() {
    for (one, two, options) in [
        (
            "const a: f64, const b: i64?, const c: i64",
            "const a: f64, const b: i64, const c: f64?",
            "a: 1, b: 2, c: 3",
        ),
        (
            "const a: f64, const b: tuple<i64?, i64>",
            "const a: f64, const b: tuple<i64, f64?>",
            "a: 1, b: (2, 3)",
        ),
    ] {
        assert_found(
            &[
                PACED,
                &format!("impl const fn paced<{one}>(v: i64) -> i64 => 1"),
                &format!("impl const fn paced<{two}>(v: i64) -> i64 => 2"),
                &format!("const fn take<T>(v: T) -> T requires paced{{{options}}}(T) -> T => v"),
                "const fn picked() -> i64 => take(1)",
                &format!("const fn written() -> i64 => paced{{{options}}}(1)"),
            ],
            &[
                "m.hgl:5:38 warning/requires.unused GEN-16i",
                "m.hgl:6:29 constraint/requires.unmet GEN-3",
                "m.hgl:7:30 operator/operator.ambiguous GEN-5",
            ],
        );
    }
}

/// GEN-2b, EXPR-9: the literal gives the option its common element type.
#[test]
fn a_list_option_infers_a_common_element_type() {
    for (entries, ty) in [
        ("1, 2.5", "f64"),
        ("1, null", "i64?"),
        ("[1, 2.5]", "list<f64>"),
    ] {
        let checked = assert_found(
            &[
                PACED,
                "impl const fn paced<U, const step: list<U>>(v: i64) -> i64 => v",
                &format!(
                    "const fn take<T>(v: T) -> T requires paced{{step: [{entries}]}}(T) -> T => v"
                ),
                "const fn picked() -> i64 => take(1)",
                &format!("const fn written() -> i64 => paced{{step: [{entries}]}}(1)"),
            ],
            &["m.hgl:4:38 warning/requires.unused GEN-16i"],
        );
        for name in ["picked", "written"] {
            let (_, generics) = selected_option(&checked, name);
            let hgl_analyser::Argument::Type(element) = &generics[0] else {
                panic!("expected U")
            };
            assert_eq!(element.to_string(), ty);
        }
    }
    assert_found(
        &[
            PACED,
            "impl const fn paced<U, const step: list<U>>(v: i64) -> i64 => v",
            "const fn bad<T>(v: T) -> T requires paced{step: [1, \"x\"]}(T) -> T => v",
            "const fn picked() -> i64 => bad(1)",
        ],
        &[
            "m.hgl:4:37 warning/requires.unused GEN-16i",
            "m.hgl:5:29 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-2b, TYPE-10: a written list decides its count before defaults.
#[test]
fn a_list_option_binds_its_count_before_defaults() {
    for (pattern, value) in [
        ("list<i64, N>", "[1, 2]"),
        ("list<list<i64, N>>", "[[1, 2]]"),
        ("tuple<i64, list<i64, N>>", "(1, [1, 2])"),
    ] {
        let checked = assert_found(
            &[
                PACED,
                &format!(
                    "impl const fn paced<const N: i64 = 3, const step: {pattern}>(v: i64) -> i64 => v"
                ),
                &format!(
                    "const fn take<T>(v: T) -> T requires paced{{step: {value}}}(T) -> T => v"
                ),
                "const fn picked() -> i64 => take(1)",
                &format!("const fn written() -> i64 => paced{{step: {value}}}(1)"),
            ],
            &["m.hgl:4:38 warning/requires.unused GEN-16i"],
        );
        for name in ["picked", "written"] {
            let (_, generics) = selected_option(&checked, name);
            let hgl_analyser::Argument::Constant(count) = &generics[0] else {
                panic!("expected N")
            };
            assert!(
                matches!(count.value, hgl_analyser::ConstantValue::Int(2)),
                "{count:?}"
            );
        }
    }
}

/// GEN-16h.3, TYPE-10: a named option retains its nested fixed size.
#[test]
fn a_named_list_option_preserves_inner_sizes() {
    assert_found(
        &[
            "const XS: list<list<i64, 2>> = [[1, 2]]",
            PACED,
            "impl const fn paced<const step: list<list<i64>>>(v: i64) -> i64 => v",
            "const fn lit<T>(v: T) -> T requires paced{step: [[1, 2]]}(T) -> T => v",
            "const fn bad<T>(v: T) -> T requires paced{step: XS}(T) -> T => v",
            "const fn picked() -> i64 => lit(1)",
            "const fn rejected() -> i64 => bad(1)",
        ],
        &[
            "m.hgl:5:37 warning/requires.unused GEN-16i",
            "m.hgl:6:37 warning/requires.unused GEN-16i",
            "m.hgl:8:31 constraint/requires.unmet GEN-3",
        ],
    );
}

/// GEN-6d, FN-17b.1: the list fixes U under a nullable wrapper too.
#[test]
fn a_nullable_list_input_fixes_the_callback_result() {
    check_list_callback_result("?", 73);
}

/// GEN-2b, GEN-16i.2: an earlier option supplies its sibling's type.
#[test]
fn a_sibling_option_can_type_a_stated_literal() {
    assert_found(
        &[
            "const STEP: i64 = 2",
            "operator both<V>(v: V) -> i64",
            "impl const fn both<U, const first: U, const second: U>(v: i64) -> i64 => v",
            "const fn lit<T>(v: T) -> i64 requires both{first: 1.0, second: 2.0}(T) -> i64 => both{first: 1.0, second: 2}(v)",
            "const fn typed<T>(v: T) -> i64 requires both{second: 2.0, first: 1.0}(T) -> i64 => both{first: 1.0, second: STEP}(v)",
            "const fn rev<T>(v: T) -> i64 requires both{second: 2.0, first: 1.0}(T) -> i64 => both{second: 2, first: 1.0}(v)",
        ],
        &["m.hgl:6:84 warning/requires.incomplete GEN-16i"],
    );
}

/// TYPE-10, GEN-5d, GEN-16i.2: a named fixed list fits a nullable list slot.
#[test]
fn a_fixed_list_matches_an_unsized_nullable_option() {
    assert_found(
        &[
            "operator pick<T>(x: T) -> i64",
            "impl const fn pick{fallback: list<i64>?}(x: str) -> i64 => 2",
            "const fn many<T>(x: T, n: list<i64, 2>) -> i64 requires pick{fallback: list<i64>?}(T) -> i64 => pick{fallback: n}(x)",
        ],
        &[],
    );
}
