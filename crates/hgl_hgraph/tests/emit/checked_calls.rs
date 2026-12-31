//! Calls the analyser accepts that the target writes (hgl-compiler#2660), or
//! declines as a whole.

use super::{emit, emit_with};

/// The text of the module `m` of `emitted`, for which nothing is reported.
fn module(emitted: super::Emitted) -> String {
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = &emitted.output.files;
    let file = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    file.unwrap().text.clone()
}

/// GEN-4c, GEN-6g: a call that leaves a parameter out gives a candidate that
/// writes no default for it the operator's (#1298).
#[test]
fn a_candidate_is_given_its_operators_default() {
    let text = module(emit(&[(
        "m.hgl",
        "module m
operator pick(value: i64, by: i64 = 41) -> i64
impl const fn pick(value: i64, by: i64) -> i64 => by
operator own(value: i64, by: i64 = 42) -> i64
impl const fn own(value: i64, by: i64 = 43) -> i64 => by
operator pulse(tick: signal = null) -> i64
impl fn pulse(tick: signal) -> i64 => 1
const fn called() -> i64 => pick(1) + own(1)
fn wired() -> i64 => pulse()
",
    )]));
    assert!(text.contains("(1, 41)"), "{text}");
    assert!(text.contains("(1, 43)"), "{text}");
    assert!(!text.contains("42"), "{text}");
}

/// GEN-6g, UNIT-8: a `T?` parameter that does not admit the operator's default
/// is given its own `null` (#2887).
#[test]
fn a_nullable_parameter_keeps_its_null() {
    let text = module(emit(&[(
        "m.hgl",
        "module m
operator pick<T>(value: T, by: T? = 1.5) -> i64
impl const fn pick(value: i64, by: i64?) -> i64 => if by == null { value } else { by }
const fn called() -> i64 => pick(7)
fn lifted(x: i64, y: i64) -> i64 => pick(x, y)
",
    )]));
    assert!(text.contains("(7, ::std::nullopt)"), "{text}");
    assert!(!text.contains("1.5"), "{text}");
}

/// GEN-6g, UNIT-8, EXPR-5: inherited operator aggregate-literal defaults
/// specialize against the selected candidate's concrete parameter type across
/// generic, non-generic, nullable, non-nullable, and generic-candidate forms,
/// while an incompatible nullable candidate still emits `null` (#3058).
#[test]
fn an_inherited_aggregate_default_specializes_against_the_candidate() {
    let text = module(emit(&[(
        "m.hgl",
        "module m
const fn wrap<W>(x: W) -> W => x
operator pick_list<T, C>(value: T, by: C? = [1]) -> i64
impl const fn pick_list(value: i64, by: list<f64>?) -> i64 => if by == null { 0 } else { 10 }
impl const fn pick_list(value: str, by: str?) -> i64 => if by == null { 0 } else { 10 }
operator empty_list<T, C>(value: T, by: C? = []) -> i64
impl const fn empty_list(value: i64, by: list<i64>?) -> i64 => if by == null { 0 } else { 10 }
operator pick_required<T, C>(value: T, by: C = [1]) -> i64
impl const fn pick_required(value: i64, by: list<f64>) -> i64 => 10
# Known validation limit (#812, GEN-6b.2): `main` currently accepts narrowing
# `any?` to `list<f64>?`; this checks non-generic default emission only.
operator pick_any(value: i64, by: any? = [1]) -> i64
impl const fn pick_any(value: i64, by: list<f64>?) -> i64 => if by == null { 0 } else { 10 }
operator pick_generic<T, C>(value: T, by: C? = [wrap(1)]) -> i64
impl const fn pick_generic<U>(value: U, by: list<U>?) -> i64 => if by == null { 0 } else { 10 }
const fn c_pick_list() -> i64 => pick_list(7)
const fn c_empty_list() -> i64 => empty_list(7)
const fn c_pick_required() -> i64 => pick_required(7)
const fn c_pick_any() -> i64 => pick_any(7)
const fn c_pick_generic() -> i64 => pick_generic(1.5)
const fn c_pick_null() -> i64 => pick_list(\"hi\")
fn g_pick_list(x: i64) -> i64 => pick_list(x)
fn g_empty_list(x: i64) -> i64 => empty_list(x)
fn g_pick_generic(x: f64, y: list<f64>) -> i64 => pick_generic(x, y)
",
    )]));
    let body_of = |name: &str| {
        let marker = format!("::hgraph::Int {name}_hgl()");
        let start = text
            .find(&marker)
            .unwrap_or_else(|| panic!("missing {marker}:\n{text}"));
        let end = text[start..].find("\n}").unwrap();
        &text[start..start + end]
    };
    for name in [
        "c_pick_list",
        "c_empty_list",
        "c_pick_required",
        "c_pick_any",
        "c_pick_generic",
    ] {
        let body = body_of(name);
        assert!(
            !body.contains("::std::nullopt"),
            "{name} must specialize its inherited default instead of falling back to null:\n{body}"
        );
    }
    let float_list = "::hglrt::list<::hgraph::Float>{static_cast<::hgraph::Float>(1)}";
    assert!(
        body_of("c_pick_list").contains(float_list),
        "c_pick_list should construct a list<f64>:\n{}",
        body_of("c_pick_list")
    );
    assert!(
        body_of("c_empty_list").contains("::hglrt::list<::hgraph::Int>{}"),
        "c_empty_list should construct a typed list<i64>:\n{}",
        body_of("c_empty_list")
    );
    assert!(
        body_of("c_pick_required").contains(float_list),
        "c_pick_required should construct a list<f64>:\n{}",
        body_of("c_pick_required")
    );
    assert!(
        body_of("c_pick_any").contains(float_list),
        "c_pick_any should construct a list<f64>:\n{}",
        body_of("c_pick_any")
    );
    assert!(
        body_of("c_pick_generic")
            .contains("i_::wrap_hgl::of_f64_hgl(static_cast<::hgraph::Float>(1))"),
        "c_pick_generic should call wrap<f64>(1.0):\n{}",
        body_of("c_pick_generic")
    );
    assert!(
        body_of("c_pick_null").contains("::std::nullopt"),
        "c_pick_null should fall back to null:\n{}",
        body_of("c_pick_null")
    );
}

/// GEN-6b.4, TYPE-8, EXPR-5: a candidate taking `any` or `any?` preserves the
/// operator's concrete aggregate type when emitting inherited defaults, rather
/// than erasing `[]` to `Unknown` or re-inferring `[1]` as `list<i64>` (#3058).
#[test]
fn a_boxing_candidate_keeps_its_operators_aggregate_default() {
    let text = module(emit(&[(
        "m.hgl",
        "module m
operator box_empty(value: i64, by: list<i64> = []) -> i64
impl const fn box_empty(value: i64, by: any) -> i64 => value
operator box_empty_opt(value: i64, by: list<i64> = []) -> i64
impl const fn box_empty_opt(value: i64, by: any?) -> i64 => value
operator box_floats(value: i64, by: list<f64> = [1]) -> i64
impl const fn box_floats(value: i64, by: any) -> i64 => value
operator box_floats_opt(value: i64, by: list<f64>? = [1]) -> i64
impl const fn box_floats_opt(value: i64, by: any?) -> i64 => value
operator box_gen_empty<T>(value: T, by: list<T> = []) -> i64
impl const fn box_gen_empty(value: i64, by: any) -> i64 => value
operator box_gen_floats<T>(value: T, by: list<T> = [1]) -> i64
impl const fn box_gen_floats(value: f64, by: any?) -> i64 => 10
const fn c_empty() -> i64 => box_empty(7)
const fn c_empty_opt() -> i64 => box_empty_opt(7)
const fn c_floats() -> i64 => box_floats(7)
const fn c_floats_opt() -> i64 => box_floats_opt(7)
const fn c_gen_empty() -> i64 => box_gen_empty(7)
const fn c_gen_floats() -> i64 => box_gen_floats(1.5)
",
    )]));
    let body_of = |name: &str| {
        let marker = format!("::hgraph::Int {name}_hgl()");
        let start = text
            .find(&marker)
            .unwrap_or_else(|| panic!("missing {marker}:\n{text}"));
        let end = text[start..].find("\n}").unwrap();
        &text[start..start + end]
    };
    let empty_ints = "::hglrt::list<::hgraph::Int>{}";
    let float_list = "::hglrt::list<::hgraph::Float>{static_cast<::hgraph::Float>(1)}";
    for name in ["c_empty", "c_empty_opt", "c_gen_empty"] {
        let body = body_of(name);
        assert!(
            !body.contains("::std::nullopt") && body.contains(empty_ints),
            "{name} should box a typed empty list<i64>:\n{body}"
        );
    }
    for name in ["c_floats", "c_floats_opt", "c_gen_floats"] {
        let body = body_of(name);
        assert!(
            !body.contains("::std::nullopt") && body.contains(float_list),
            "{name} should box list<f64> [1.0] rather than list<i64>:\n{body}"
        );
    }
}

/// FN-11: the instance a default calls is written where a lifted call's input
/// is given, as the default stands for one that is not valid (#2887).
#[test]
fn a_supplied_inputs_default_has_its_instances() {
    let text = module(emit(&[(
        "m.hgl",
        "module m
const fn four<T>() -> i64 => 4
operator plus<T>(value: T, by: i64 = four<T>()) -> i64
impl const fn plus(value: i64, by: i64) -> i64 => value + by
const fn five<T>() -> i64 => 5
const fn own<T>(value: T, by: i64 = five<T>()) -> i64 => by
fn sums(x: i64, y: i64) -> i64 => plus(x, y)
fn owns(x: i64, y: i64) -> i64 => own(x, y)
",
    )]));
    assert!(text.contains("i_::four_hgl::of_i64_hgl()"), "{text}");
    assert!(text.contains("i_::five_hgl::of_i64_hgl()"), "{text}");
}

/// FN-6, GEN-2, FMT-3: a lifted call's node calls the instance the graph's
/// constant selects, one for each pattern (#745).
#[test]
fn a_lifted_call_keeps_the_instance_its_constant_selects() {
    let text = module(emit_with(
        &[(
            "m.hgl",
            "module m
const fn display(const p: str, v: i64) -> str => format(p, v)
fn both(x: i64) -> tuple<str, str> => (display(\"USD {}\", x), display(\"{} kg\", x))
",
        )],
        &hgl_hgraph::runtime::provides,
    ));
    let calls: std::collections::BTreeSet<_> = text
        .match_indices("i_::display_hgl::of_")
        .map(|(at, _)| text[at..].split('(').next().unwrap())
        .collect();
    assert_eq!(calls.len(), 2, "{text}");
}

/// GEN-10, GEN-16: an operation required beside a type pack has the candidate
/// that answers it, in a call and in a callback (#1780).
#[test]
fn a_requirement_beside_a_type_pack_is_answered() {
    module(emit(&[(
        "m.hgl",
        "module m
operator weight<T>(value: T) -> i64
impl const fn weight(value: i64) -> i64 => value
const fn first<U, ...Ps>(value: U, rest: tuple<...Ps>) -> i64 requires weight(U) -> i64 => weight(value)
const fn apply(f: const fn(i64, tuple<i64, i64>) -> i64) -> i64 => f(1, (1, 2))
const fn direct() -> i64 => first(1, (1, 2))
const fn given() -> i64 => apply(first)
",
    )]));
}

/// EXPR-20, ERR-12, hgl-compiler#2669: the null test on the left of a
/// configured link does not have a call of connections on its right read the
/// optional unchecked, though the narrowed operand would select one. The
/// link of two values is the call of its candidate, and is written.
#[test]
fn a_configured_link_reads_no_unchecked_optional() {
    for link in [
        "x != null &&{strict: true} chosen(x)",
        "x == null ||{strict: true} chosen(x)",
    ] {
        let source = format!(
            "module m\n\
             impl const fn and_{{strict: bool}}(lhs: bool, rhs: bool) -> bool => lhs && rhs\n\
             impl const fn or_{{strict: bool}}(lhs: bool, rhs: bool) -> bool => lhs || rhs\n\
             operator chosen<T>(input: T) -> bool\n\
             impl const fn chosen<T>(input: T) -> bool => true\n\
             impl fn chosen(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             fn linked(const x: i64?) -> bool => {link}\n\
             test absent {{ let r = eval linked(x: null) }}\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.blocked("absent"), None, "{link}");
    }
}

/// EXPR-6, EXPR-20, CTRL-16 (#4095): a configured link in value code is
/// written as the call of its candidate, with a block for an operand.
#[test]
fn a_configured_link_of_values_is_written() {
    let emitted = emit_with(
        &[(
            "is_tests.configured_proofs.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/types/is_tests.configured_proofs.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("scalar_proofs"), None);
}

/// EXPR-13, EXPR-20, TIME-3: emit every positive case from the same
/// fixture whose annotated rejections the analyser checks.
#[test]
fn configured_values_are_written_in_value_graph_and_node_code() {
    let (accepted, _) = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/full/graph/examples.configured_values.hgl"
    )
    .split_once("# Deliberate rejections")
    .expect("the fixture separates the rejected declarations");
    let emitted = emit_with(
        &[("examples.configured_values.hgl", accepted)],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for name in ["configured_values", "link_order", "configured_contexts"] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// GEN-8, GEN-17, CTRL-16 (#4095): each pass over a pack gives its key as a
/// generic value argument, and the instance it asks for is written. The case
/// of `is_tests.conditions` of the full tier.
#[test]
fn a_pack_key_given_as_a_generic_argument_is_written() {
    let source = r#"module m
const fn pass_number<const Key: i64>() -> i64 => Key
const fn pack_keys<...Ps>() -> i64 {
    var n: i64 = 0
    for k in arg_keys(Ps) { n = n * 10 + pass_number<k>() + 1 }
    return n
}
test loop_passes {
    assert pack_keys<i64, str>() == 12
}
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.blocked("loop_passes"), None);
    module(emitted);
}

/// FN-14, TIME-9 (#3078): a value lambda of a hook that asks about a child of
/// an input, or an entry of a pack, is given the endpoint and asks it where
/// the operation stands. The input's value is not read at the capture, where
/// a list with one valid element would fail.
#[test]
fn a_lambda_that_asks_about_a_child_or_an_entry_is_given_the_endpoint() {
    let list = "::hglrt::BoundChild<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>";
    let entry = "::hglrt::BoundChild<::hgraph::TS<::hgraph::Int>>";
    for (name, parameters, wired, test, taken) in [
        (
            "child_query",
            "q: list<i64, 2>",
            "[a, b]",
            "valid(q[0])",
            [list].as_slice(),
        ),
        ("pack_query", "xs: ...i64", "a, b", "valid(xs[0])", &[entry]),
        (
            "an input beside an entry",
            "a: i64, xs: ...i64",
            "a, b",
            "valid(a, xs[0])",
            &[entry, entry],
        ),
        (
            "a child of an entry",
            "xs: ...list<i64, 2>",
            "[a, b]",
            "valid(xs[0][1])",
            &[list],
        ),
    ] {
        let unit = module(emit(&[(
            "m.hgl",
            &format!(
                "module m
const fn call_one(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
fn query({parameters}) -> i64 {{
    when valid([]) {{
        return call_one(fn(n: i64) -> i64 => if {test} {{ n }} else {{ 0 }}, 7)
    }}
}}
fn wired(a: i64, b: i64) -> i64 => query({wired})
"
            ),
        )]));
        let line = |held: &str| {
            unit.lines()
                .find(|line| line.contains(held))
                .unwrap_or_else(|| panic!("{name}: no `{held}`:\n{unit}"))
        };
        // The lambda's captures follow its own parameter, `n`.
        let helper = line("::hgraph::Int anonymous_00_([[maybe_unused]] ::hgraph::Int n_hgl");
        let captures: Vec<&str> = helper
            .split("[[maybe_unused]] ")
            .skip(2)
            .map(|parameter| parameter.rsplit_once(' ').unwrap())
            .map(|(ty, name)| {
                if name.is_empty() {
                    ty.rsplit_once(' ').unwrap().0
                } else {
                    ty
                }
            })
            .collect();
        assert_eq!(captures, taken, "{name}: {helper}");
        // The hook reads no value where it gives the captures.
        let call = line("::hglrt::publish(out_, ");
        assert!(!call.contains("checked_"), "{name}: {call}");
    }
}

/// ERR-17.3: a configuration that can fail is evaluated before the call sets
/// its own location, so the failure is reported at the index's line.
#[test]
fn a_fallible_configuration_is_held_before_its_call() {
    let source = "module m
fn plus(x: i64, const amount: i64) -> i64 { when { return x + amount } }
fn configured(x: i64, const row: list<i64>, const i: i64) -> i64 =>
    plus{amount: row[
        i]}(x)
";
    let text = module(super::emit_named(
        &[("m.hgl", source)],
        &hgl_hgraph::runtime::provides,
        true,
    ));
    let read = text.find("::hglrt::item(row_hgl, i_hgl").expect("the read");
    let site = text[read..].find("CallSite call_site_").expect("the call");
    let called = text[read + site..].find("plus_hgl(wiring_, x_hgl, argument_");
    assert!(called.is_some(), "{text}");
    let held = text[..read].rfind("const ::hgraph::Int argument_");
    assert!(
        held.is_some_and(|at| !text[at..read].contains(';')),
        "{text}"
    );
}

/// ERR-17.3, FN-20: a callback emitted with core's map enters each
/// user call at its own line, for a lifted value and for a node.
#[test]
fn map_callbacks_keep_their_own_call_sites() {
    let source = r#"module demo

errors {
    "demo.not_positive",
}

const fn positive(x: i64) -> i64
    expect x > 0 raises "demo.not_positive"
=> x

fn step(x: i64) -> i64
    expect x > 0 raises "demo.not_positive"
{
    when { return x }
}

fn via_lifted(xs: list<i64, 2>) -> list<i64, 2> =>
    map(fn(x: i64) -> i64 => positive(x), xs)

fn via_node(xs: list<i64, 2>) -> list<i64, 2> =>
    map(
        fn(x: i64) -> i64 {
            return step(x)
        },
        xs,
    )

test lifted_place { let r = eval via_lifted(xs: [[0, 1]]) }
test node_place   { let r = eval via_node(xs: [[0, 1]]) }
"#;
    let emitted = super::emit_named(
        &[("demo.hgl", source)],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for (line, call) in [(18, "positive_hgl("), (23, "step_hgl(")] {
        assert!(
            emitted.output.files.iter().any(|file| {
                file.text
                    .lines()
                    .zip(file.text.lines().skip(1))
                    .any(|(directive, body)| {
                        directive.contains(&format!("#line {line} "))
                            && body.contains("CallSite call_site_")
                            && body.contains(call)
                    })
            }),
            "missing call at line {line}"
        );
    }
}
