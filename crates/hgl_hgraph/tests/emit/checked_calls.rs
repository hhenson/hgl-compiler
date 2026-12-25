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

/// EXPR-6, ERR-12, hgl-compiler#2669: the null test on the left of a
/// configured link does not have a call of connections on its right read the
/// optional unchecked, though the narrowed operand would select one. The
/// link is one of two values, which the target does not write yet.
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
        let blocked = emitted.blocked("absent");
        assert_eq!(
            blocked.as_deref(),
            Some("m.hgl:7:37 the hgraph target does not write this expression yet"),
            "{link}"
        );
    }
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
        let call = line("out_.set(");
        assert!(!call.contains("checked_"), "{name}: {call}");
    }
}
