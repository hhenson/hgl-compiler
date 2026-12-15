//! Category constraints and tuple type-pack expansion (GEN-3, GEN-10).

use crate::common;

use common::{check, check_broken};

fn accepts(source: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(!checked.rejected, "{}", checked.report);
}

fn rejects(source: &str, code: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
        "{}",
        checked.report
    );
}

#[test]
fn bare_callback_uses_the_most_specific_declared_membership() {
    // GEN-3 and FN-17: a direct function can declare the same evidence
    // as an operator candidate. GEN-12 compares the nested list shape.
    let source = r#"module m
const entry: str = "x"
operator twice<T>(x: T) -> T
impl fn twice(x: i64) -> i64 => x * 2
fn nested<R, ...Inputs, ...Actual>(f: fn(...{Inputs}) -> R, args: ...{Actual for f}) -> i64
    requires each k in arg_keys(Actual) {
        Actual[k] in {Inputs[k], list<Inputs[k], 2>, list<list<Inputs[k], 2>, 2>}
    }
    => 3
fn single<R, ...Inputs, ...Actual>(f: fn(...{Inputs}) -> R, args: ...{Actual for f}) -> i64
    requires (Actual[entry] in {Inputs[entry], list<Inputs[entry], 2>})
    => 4
fn positional(items: list<list<i64, 2>, 2>) -> i64 => nested(twice, items)
fn named(items: list<i64, 2>) -> i64 => single(twice, x: items)
"#;
    accepts(source);
}

#[test]
fn bare_callback_rejects_incomparable_member_types() {
    // GEN-3 and GEN-12: either alternative fits the dictionary, but
    // each constrains a different part and they give different types.
    rejects(
        r#"module m
fn identity<T>(x: T) -> T => x
fn select<R, ...Inputs, ...Actual>(f: fn(...{Inputs}) -> R, args: ...{Actual for f}) -> i64
    requires each k in arg_keys(Actual) {
        Actual[k] in {dict<Inputs[k], str>, dict<i64, Inputs[k]>}
    }
    => 3
fn ambiguous(items: dict<i64, str>) -> i64 => select(identity, items)
"#,
        "type/generic.unresolved",
    );
}

#[test]
fn bare_map_callback_uses_declared_native_collection_members() {
    // MAP-2 and FN-17: expanding a list or dictionary is a property of
    // the admitted declarations, independent of their target support.
    accepts(
        r#"module m
const fn identity<T>(x: T) -> T => x
fn growing(values: list<i64>) -> list<i64> => map(add_, values, 2)
fn keyed(values: dict<str, i64>) -> dict<str, i64> => map(identity, values)
"#,
    );
}

#[test]
fn bare_callback_checks_every_input_of_a_shared_generic() {
    // GEN-3 and FN-17: both arguments must agree on T. The second
    // may stay whole when its member type conflicts with the first.
    let source = r#"module m
const fn first<T>(x: T, y: T) -> T => x
fn mixed(x: list<list<i64, 2>, 2>, y: list<i64, 2>) -> list<list<i64, 2>, 2> =>
"#;
    accepts(&format!("{source}    map(first, x, y)"));
    accepts(&format!("{source}    map(first<list<i64, 2>>, x, y)"));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn bare_callback_uses_compatible_sibling_choices_in_either_declaration_order() {
    // GEN-3 and FN-17: the receiver's result does not determine T.
    // The sibling types resolve it consistently across the two inputs.
    for alternatives in [
        "Inputs[k], list<Inputs[k], 2>",
        "list<Inputs[k], 2>, Inputs[k]",
    ] {
        let declarations = format!(
            r#"module m
const fn first<T>(x: T, y: T) -> T => x
fn pass<R, ...Inputs, ...Actual>(f: fn(...{{Inputs}}) -> R, args: ...{{Actual for f}}) -> i64
    requires each k in arg_keys(Actual) {{ Actual[k] in {{{alternatives}}} }} => 3
"#
        );
        accepts(&format!(
            "{declarations}fn mixed(x: list<list<i64, 2>, 2>, y: list<i64, 2>) -> i64 => pass(first, x, y)"
        ));
        rejects(
            &format!(
                "{declarations}fn mixed(x: list<list<i64, 2>, 2>, y: list<str, 2>) -> i64 => pass(first, x, y)"
            ),
            "type/generic.unresolved",
        );
        rejects(
            &format!(
                "{declarations}fn mixed(x: list<list<i64, 2>, 2>, y: list<str, 2>) -> i64 => pass(first, y, x)"
            ),
            "type/generic.unresolved",
        );
    }
}

#[test]
fn bare_callback_rejects_incomparable_whole_call_choices() {
    // GEN-3 and GEN-12: x prefers the list's element, but y admits
    // two incomparable shapes that make different shared bindings fit.
    rejects(
        r#"module m
const x_key: str = "x"
const y_key: str = "y"
const fn first<T>(x: T, y: T) -> T => x
fn call<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires As[x_key] in {Ps[x_key], list<Ps[x_key], 2>}
        && As[y_key] in {tuple<i64, Ps[y_key]>, tuple<Ps[y_key], list<i64, 2>>} => 3
fn work(x: list<i64, 2>, y: tuple<i64, list<i64, 2>>) -> i64 => call(first, x, y)
"#,
        "type/generic.unresolved",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_positive_sibling_equality_can_require_a_whole_argument() {
    // GEN-3: the equality binds y to its whole list. Both callback
    // parameters use T, so x must use its whole-list alternative too.
    for equality in ["As[y_key] == Ps[y_key]", "Ps[y_key] == As[y_key]"] {
        for operands in ["x, y", "y: y, x: x"] {
            accepts(&format!(
                r#"module m
const x_key: str = "x"
const y_key: str = "y"
const fn first<T>(x: T, y: T) -> T => x
fn keep<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires As[x_key] in {{Ps[x_key], list<Ps[x_key], 2>}} && {equality} => 3
fn work(x: list<i64, 2>, y: list<i64, 2>) -> i64 => keep(first, {operands})
"#,
            ));
        }
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_shared_key_can_require_a_whole_dictionary_in_either_argument_order() {
    // GEN-3: v's equality decides K = str. The other pack member can
    // fit the same K only by taking its dictionary whole.
    let declarations = r#"module m
const left: str = "v"
const right: str = "w"
const fn last<T>(v: f64, w: T) -> i64 => 7
fn receiver<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires As[left] == dict<K, Ps[left]> && As[right] in {Ps[right], dict<K, Ps[right]>}
    => 7
"#;
    for arguments in ["x, y", "w: y, v: x"] {
        accepts(&format!(
            "{declarations}fn sample(x: dict<str, f64>, y: dict<i64, f64>) -> i64 => receiver(last, {arguments})"
        ));
    }
    accepts(&format!(
        "{declarations}fn explicit(x: dict<str, f64>, y: dict<i64, f64>) -> i64 => receiver<str>(last<dict<i64, f64>>, x, y)"
    ));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn enclosing_key_equalities_can_require_a_whole_dictionary() {
    // GEN-3: a forces K = str and the positive equality makes J the
    // same key type. Both call orders must keep b's dictionary whole.
    let shared = r#"module m
const left: str = "a"
const right: str = "b"
const fn sample<T>(a: i64, b: T) -> i64 => a
"#;
    for (generics, equality) in [("K, J", "K == J"), ("K, J, Q", "Q == J && K == Q")] {
        let signature = format!(
            "choose<{generics}, R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64"
        );
        let requirements = format!(
            "requires {equality} && As[left] == dict<K, Ps[left]> && As[right] in {{Ps[right], dict<J, Ps[right]>}}"
        );
        for declaration in [
            format!("fn {signature}\n    {requirements} => 1"),
            format!("operator {signature}\nimpl fn {signature}\n    {requirements} => 1"),
        ] {
            accepts(&format!(
                r#"{shared}{declaration}
fn control(x: dict<str, i64>, y: dict<i64, i64>) -> i64 => choose(sample<dict<i64, i64>>, x, y)
fn infer(x: dict<str, i64>, y: dict<i64, i64>) -> i64 => choose(sample, x, y)
fn reverse(x: dict<str, i64>, y: dict<i64, i64>) -> i64 => choose(sample, b: y, a: x)
"#,
            ));
        }
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_reflected_argument_can_constrain_the_callback_result() {
    // GEN-3 and FN-17: the anchor fixes the callback's result from K,
    // whether the template writes K directly or R with R == K.
    let overloaded = r#"module m
const left: str = "anchor"
const right: str = "v"
operator last<A, B, O>(anchor: A, v: B) -> O
impl const fn last(anchor: bool, v: i64) -> i64 => v
impl const fn last(anchor: bool, v: list<i64, 2>) -> str => "chosen"
operator decide<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> bool
impl fn decide<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> bool
    requires R == K && As[left] == dict<K, Ps[left]>
        && As[right] in {Ps[right], list<Ps[right], 2>} => true
fn full(a: dict<str, bool>, xs: list<i64, 2>) -> bool => decide(last, a, xs)
fn flip(a: dict<str, bool>, xs: list<i64, 2>) -> bool => decide(last, v: xs, anchor: a)
fn forced(a: dict<str, bool>, xs: list<i64, 2>) -> bool =>
    decide(last<bool, list<i64, 2>, str>, a, xs)
"#;
    let generic = r#"module m
const left: str = "anchor"
const right: str = "v"
const fn last<T>(anchor: bool, v: T) -> T => v
fn decide<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> bool
    requires R == K && As[left] == tuple<K, Ps[left]>
        && As[right] in {Ps[right], list<Ps[right], 2>} => true
fn full(a: tuple<list<i64, 2>, bool>, xs: list<i64, 2>) -> bool => decide(last, a, xs)
fn flip(a: tuple<list<i64, 2>, bool>, xs: list<i64, 2>) -> bool => decide(last, v: xs, anchor: a)
fn forced(a: tuple<list<i64, 2>, bool>, xs: list<i64, 2>) -> bool =>
    decide(last<list<i64, 2>>, a, xs)
"#;
    for source in [overloaded, generic] {
        accepts(source);
        let direct = source
            .replace("decide<K, R,", "decide<K,")
            .replace("-> R, args:", "-> K, args:")
            .replace("requires R == K && ", "requires ");
        accepts(&direct);
    }
}

#[test]
fn distinct_shared_keys_can_leave_the_best_readings_ambiguous() {
    // GEN-3: one dictionary can split, but the call leaves open which
    // one. Each choice fits its own K and disagrees on the split input.
    rejects(
        r#"module m
const fn ignore<T, U>(v: T, w: U) -> i64 => 7
fn receiver<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires any k in arg_keys(As) { As[k] == dict<K, Ps[k]> }
        && each k in arg_keys(As) { As[k] in {Ps[k], dict<K, Ps[k]>} }
    => 7
fn ambiguous(x: dict<str, f64>, y: dict<i64, f64>) -> i64 => receiver(ignore, x, y)
"#,
        "type/generic.unresolved",
    );
}

#[test]
fn known_results_choose_compatible_bare_operator_candidates_in_either_order() {
    // GEN-3 and FN-17: the public result O is independent of the input
    // generics, but each candidate's signature ties the result to a reading.
    let members = "impl const fn total(left: bool, right: i64) -> i64 => right";
    let whole = "impl const fn total(left: bool, right: list<i64, 2>) -> list<i64, 2> => right";
    for (first, second) in [(members, whole), (whole, members)] {
        accepts(&format!(
            r#"module m
operator total<L, R, O>(left: L, right: R) -> O
{first}
{second}
fn members(flags: list<bool, 2>, xs: list<i64, 2>) -> list<i64, 2> =>
    map(total, flags, xs)
fn copies(flags: list<bool, 2>, xs: list<i64, 2>) -> list<list<i64, 2>, 2> =>
    map(total, flags, xs)
fn keyed(flags: dict<str, bool>, xs: list<i64, 2>) -> dict<str, list<i64, 2>> =>
    map(total, flags, xs)
"#,
        ));
    }
}

#[test]
fn a_nonbinding_reading_cannot_specialize_an_operator_candidate() {
    // GEN-3: the preferred i64 pattern binds nothing. The fact that a
    // candidate could take an i64 does not infer the missing type for it.
    rejects(
        r#"module m
operator arbitrary<T>(value: T) -> str
impl const fn arbitrary<T>(value: T) -> str => "chosen"
fn select<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], i64} } => 3
fn no_type_evidence(value: i64) -> i64 => select(arbitrary, value)
"#,
        "type/generic.unresolved",
    );
}

#[test]
fn bare_operator_candidates_preserve_incomparable_readings() {
    // GEN-3: both dictionary patterns fit and can select a candidate.
    // Neither pattern rules out the other's selection.
    rejects(
        r#"module m
operator count<T>(value: T) -> i64
impl const fn count(value: i64) -> i64 => 1
impl const fn count(value: str) -> i64 => 2
fn select<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<Ps[k], str>, dict<i64, Ps[k]>} } => 3
fn ambiguous(items: dict<i64, str>) -> i64 => select(count, items)
"#,
        "type/generic.unresolved",
    );
}

/// GEN-17: the selected callback's reflected inputs in declaration order.
fn reflected_inputs(checked: &common::Checked, name: &str) -> Vec<String> {
    use hgl_analyser::hir::{ExprKind, Stmt};

    let [
        Stmt::Return {
            value: Some(value), ..
        },
    ] = common::body(checked, name).statements.as_slice()
    else {
        panic!("{name} returns a value");
    };
    let ExprKind::Call { callee, .. } = &value.kind else {
        panic!("{name} returns a call");
    };
    callee
        .type_packs()
        .iter()
        .find(|pack| pack.reflected.is_some())
        .expect("Ps")
        .types
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// GEN-5m, FN-17: both receivers can select an implementation of typed.
/// Only one gives value the element type the list supplies. GEN-17
/// orders the reflected inputs by declaration even for reversed arguments.
#[test]
fn exact_reflected_callback_input_beats_nullable_in_either_order() {
    let plain = r#"impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} } => 1"#;
    let nullable = r#"impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>, list<strip_null(Ps[k]), 2>} }
        && !each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} } => 2"#;
    for (first, second) in [(plain, nullable), (nullable, plain)] {
        let source = format!(
            r#"module m
operator typed<O, T>(flag: bool, value: T) -> O
impl const fn typed(flag: bool, value: i64?) -> i64 => 500
impl const fn typed(flag: bool, value: i64) -> i64 => value
operator visit<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
{first}
{second}
fn named(items: list<i64, 2>) -> i64 => visit(typed<i64>, value: items, flag: true)
fn positional(items: list<i64, 2>) -> i64 => visit(typed<i64>, true, items)
fn written(items: list<i64, 2>) -> i64 => visit(typed<i64, i64?>, true, items)
"#,
        );
        let checked = check(&[("m.hgl", &source)]);
        assert!(!checked.rejected, "{}", checked.report);
        for (name, expected) in [("named", "i64"), ("positional", "i64"), ("written", "i64?")] {
            assert_eq!(reflected_inputs(&checked, name)[1], expected, "{name}");
        }
    }
}

/// GEN-5e, GEN-5m: compare each supplied argument where it binds in
/// each callback. Candidate options can differ in number, order and name
/// (GEN-6e, GEN-6f, UNIT-8), even for the same positional argument.
#[test]
fn reflected_callback_options_follow_each_written_argument() {
    let checked = common::module(
        r#"operator visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} } => 1
impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>, list<strip_null(Ps[k]), 2>} }
        && !each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} } => 2

operator typed<O, T>(value: T) -> O
impl const fn typed(value: i64?, extra: bool = false) -> i64 => 500
impl const fn typed(value: i64) -> i64 => value
fn omitted(items: list<i64, 2>) -> i64 => visit(typed<i64>, items)

operator ordered<O, F>(flag: F) -> O
impl const fn ordered(flag: bool, extra: bool = false, value: i64? = null) -> i64 => 500
impl const fn ordered(flag: bool, value: i64 = 0, extra: bool = false) -> i64 => value
fn reordered(items: list<i64, 2>) -> i64 => visit(ordered<i64>, true, value: items)

operator renamed<O, F>(flag: F) -> O
impl const fn renamed(flag: bool, alt: i64 = 0) -> i64 => alt
impl const fn renamed(flag: bool, opt: i64? = null) -> i64 => 500
fn positional(items: list<i64, 2>) -> i64 => visit(renamed<i64>, true, items)
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(reflected_inputs(&checked, "omitted"), ["i64"]);
    assert_eq!(
        reflected_inputs(&checked, "reordered"),
        ["bool", "i64", "bool"]
    );
    assert_eq!(reflected_inputs(&checked, "positional"), ["bool", "i64"]);
}

/// GEN-5m, GEN-5e: the dictionary supplies two different exact readings.
/// The list still favors the receiver that takes its element as i64,
/// whether that preference comes before or after the dictionary key.
#[test]
fn distinct_exact_readings_preserve_the_preference_at_another_key() {
    let checked = common::module(
        r#"operator typed<O, A, B>(x: A, y: B) -> O
impl const fn typed(x: i64?, y: i64?) -> i64 => 500
impl const fn typed(x: i64, y: i64) -> i64 => x
operator visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {list<Ps[k], 2>, dict<Ps[k], i64?>} } => 1
impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) {
        As[k] in {list<Ps[k], 2>, list<strip_null(Ps[k]), 2>, dict<i64, Ps[k]>}
    } => 2
fn first(xs: list<i64, 2>, d: dict<i64, i64?>) -> i64 => visit(typed<i64>, xs, d)
fn last(xs: list<i64, 2>, d: dict<i64, i64?>) -> i64 => visit(typed<i64>, d, xs)
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    for name in ["first", "last"] {
        assert_eq!(reflected_inputs(&checked, name), ["i64", "i64"], "{name}");
    }
}

/// GEN-5m: these receivers infer different types directly from the
/// dictionary. Neither widens the type its reading supplies.
#[test]
fn distinct_exact_reflected_readings_stay_ambiguous() {
    rejects(
        r#"module m
operator typed<O, T>(value: T) -> O
impl const fn typed(value: i64?) -> i64 => 500
impl const fn typed(value: i64) -> i64 => value
operator visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] == dict<Ps[k], i64?> } => 1
impl fn visit<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] == dict<i64, Ps[k]> } => 2
fn members(items: dict<i64, i64?>) -> i64 => visit(typed<i64>, items)
"#,
        "operator/operator.ambiguous",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn written_operator_arguments_complete_inputs_without_breaking_ties() {
    // FN-17 and GEN-5: complete T from the declared alternatives. One
    // exact candidate wins, but a second leaves the same call ambiguous.
    let public = r#"module library
export operator typed<O, T>(value: T) -> O
impl const fn typed(value: f64) -> i64 => 0
# Use an unrelated ordinary type here because Core's MAP-8 `map` candidate now admits `i64?` for `list<i64, 2>`.
impl const fn typed(value: bool) -> i64 => 1
"#;
    let caller = r#"module caller
use library as lib
use library::{typed}
impl const fn typed(value: i64) -> i64 => value
fn members(items: list<i64, 2>) -> list<i64, 2> => map(lib::typed<i64>, value: items)
fn specific(items: list<i64, 2>) -> list<i64, 2> => map(lib::typed<i64, i64>, items)
"#;
    let tied = r#"module tied
use library::{typed}
impl const fn typed(value: i64) -> i64 => 2
"#;
    for modules in [
        [
            ("library.hgl", public),
            ("caller.hgl", caller),
            ("tied.hgl", tied),
        ],
        [
            ("tied.hgl", tied),
            ("caller.hgl", caller),
            ("library.hgl", public),
        ],
    ] {
        let unique: Vec<_> = modules
            .iter()
            .copied()
            .filter(|(_, source)| *source != tied)
            .collect();
        let checked = check(&unique);
        assert!(!checked.rejected, "{}", checked.report);
        let checked = check(&modules);
        assert_eq!(
            checked
                .findings
                .iter()
                .map(|finding| (finding.code.as_str(), finding.rule))
                .collect::<Vec<_>>(),
            [
                ("warning/operator.candidates_tie", "GEN-6"),
                ("operator/operator.no_candidate", "GEN-5"),
                ("type/type.mismatch", "FN-17"),
                ("warning/operator.candidates_tie", "GEN-6"),
            ],
            "{}",
            checked.report,
        );
    }
}

#[test]
fn negative_and_disjoined_memberships_supply_no_bare_callback_evidence() {
    // GEN-3: a test of argument types can hold without binding a type.
    let source = r#"module m
operator keep<T>(x: T) -> i64
impl fn keep(x: list<i64, 2>) -> i64 => 5
fn whole<R, ...Inputs, ...Actual>(f: fn(...{Inputs}) -> R, args: ...{Actual for f}) -> i64
    requires each k in arg_keys(Actual) {
        Actual[k] in {list<Inputs[k], 2>} || !(Actual[k] in {list<Inputs[k], 2>})
    }
    => 3
fn pass_whole(items: list<i64, 2>) -> i64 => whole(keep, items)
"#;
    accepts(source);
}

#[test]
fn a_more_specific_nonbinding_alternative_does_not_supply_a_callback_type() {
    // GEN-3: the winning i64 alternative binds nothing. The receiving
    // result may still determine identity's input type (GEN-2, FN-17).
    let declarations = r#"module m
fn identity<T>(value: T) -> T => value
fn fixed<const N: i64 = 0>(value: i64) -> i64 => N
fn select<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], i64} } => 3
fn select_i64<...Ps, ...As>(f: fn(...{Ps}) -> i64, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], i64} } => 3
fn result_known(value: i64) -> i64 => select_i64(identity, value)
fn input_known(value: i64) -> i64 => select(fixed, value)
"#;
    accepts(declarations);
    rejects(
        &format!("{declarations}fn missing(value: i64) -> i64 => select(identity, value)"),
        "type/generic.unresolved",
    );
}

#[test]
fn a_nonbinding_argument_still_has_to_fit_the_type_its_sibling_supplies() {
    // GEN-2, GEN-3 and FN-17: y decides T=str, but the non-binding i64
    // alternative cannot make the original i64 argument a str.
    rejects(
        r#"module m
fn pair<T>(x: T, y: T) -> T => x
fn select<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], i64} } => 3
fn invalid(x: i64, y: str) -> i64 => select(pair, x, y)
"#,
        "type/generic.unresolved",
    );
}

#[test]
fn a_callback_result_equality_still_requires_a_compatible_operand() {
    // GEN-3 and FN-17: the stated str result fixes identity's input,
    // but the original list fits neither str nor list<str, 2>.
    rejects(
        r#"module m
fn identity<T>(value: T) -> T => value
fn select<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires R == str && each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} } => 3
fn invalid(input: list<i64, 2>) -> i64 => select(identity, input)
"#,
        "constraint/requires.unmet",
    );
}

#[test]
fn a_wrapped_candidate_result_can_complete_a_nonbinding_callback() {
    // GEN-3 and FN-17. The i64 alternative establishes no input
    // type. The expected tuple result supplies i64 through R instead.
    accepts(
        r#"module m
const fn echo<T>(x: T) -> T => x
operator apply<R, C, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> C
impl fn apply<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> tuple<R, bool>
    requires each k in arg_keys(As) { As[k] in {Ps[k], i64} } => (f(...args), true)
fn entry(arg: i64) -> tuple<i64, bool> => apply(echo, arg)
"#,
    );
}

#[test]
fn bare_callback_trials_keep_the_public_operator_diagnostic() {
    // GEN-3 and GEN-4: a public condition belongs to the operator, even
    // when more than one callback trial independently fails it.
    let checked = check(&[(
        "m.hgl",
        r#"module m
fn identity<T>(x: T) -> T => x
operator choose<M, R, ...Ps, ...As>(mode: M, f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires M in {i64, str}
impl fn choose<R, ...Ps, ...As>(mode: i64, f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k]} } => 1
impl fn choose<R, ...Ps, ...As>(mode: str, f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {list<Ps[k], 2>} } => 2
fn invalid(items: list<i64, 2>) -> i64 => choose(true, identity, items)
"#,
    )]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.findings[0].code, "constraint/requires.unmet",
        "{}",
        checked.report
    );
}

#[test]
fn a_declared_pack_expands_in_tuples_structs_and_calls() {
    // GEN-10: the same pack reference in each position, with the bare
    // spelling still in Core (#1353). Include the empty pack and a
    // fixed type beside the expansion.
    for dots in ["...", ""] {
        accepts(&format!(
            r#"module m
struct Pair<A, B> {{
    first: A
    second: B
}}
struct Tagged<...Ts> {{ cells: tuple<str, {dots}Ts> }}
const fn echo<...Ts>(value: tuple<{dots}Ts>) -> tuple<{dots}Ts> => value
const fn relay<...Us>(xs: tuple<{dots}Us>) -> tuple<{dots}Us> => echo<{dots}Us>(xs)
const fn pairs<...Ts{{2}}>(value: tuple<{dots}Ts>) -> bool {{
    let pair: Pair<{dots}Ts>? = null
    return true
}}
test expansion {{
    let same = relay((1, "a"))
    let typed: tuple<i64, str> = same
    let empty: tuple<> = echo(())
    let tagged = Tagged<i64, bool>(cells: ("n", 1, true))
    assert tagged.cells[2]
    assert pairs(typed)
}}"#
        ));
    }
}

#[test]
fn expansion_operands_are_read_only_with_their_holder() {
    // GEN-10, GEN-29, FN-17: tuples, named types, calls and references
    // have the same outer annotations with either spelling.
    for dots in ["...", ""] {
        let checked = common::module(&format!(
            r#"struct Pair<A, B> {{ first: A
    second: B }}
const fn echo<...Ts>(x: tuple<{dots}Ts>) -> tuple<{dots}Ts> => x
const fn apply<T>(f: const fn(T) -> T, x: T) -> T => f(x)
const fn relay<...Us>(xs: tuple<{dots}Us>) -> tuple<{dots}Us> {{
    let pair: Pair<{dots}Us>? = null
    let ys = echo<{dots}Us>(xs)
    return apply(echo<{dots}Us>, ys)
}}"#
        ));
        assert!(!checked.rejected, "{}", checked.report);
        let module = checked.modules()[0];
        let written: Vec<_> = module.written.iter().map(|w| w.ty.to_string()).collect();
        assert_eq!(
            written,
            [
                "A",
                "B",
                "tuple<Ts>",
                "tuple<Ts>",
                "T",
                "T",
                "T",
                "T",
                "tuple<Us>",
                "tuple<Us>",
                "Pair<Us>?"
            ]
        );
        assert_eq!(module.call_arguments.len(), 2);
    }
}

fn only_pack_pattern(checked: common::Checked) {
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "local:type/pack.pattern");
    assert_eq!(checked.findings[0].primary, "...i64");
}

#[test]
fn declined_expansions_stop_at_operator_callbacks() {
    // GEN-10, FN-17, ERR-9: neither candidate selection nor the final
    // callback check should require a type from a declined reference.
    only_pack_pattern(common::module(
        "const fn f<T>(x: T) -> T => x\ntest t { let xs = map([1], f<...i64>) }",
    ));
    for (generics, ty) in [("", "i64"), ("<T>", "T")] {
        only_pack_pattern(common::module(&format!(
            r#"const fn f<T>(x: T) -> T => x
operator apply{generics}(g: const fn({ty}) -> {ty}, x: {ty}) -> {ty}
impl const fn apply{generics}(g: const fn({ty}) -> {ty}, x: {ty}) -> {ty} => g(x)
const fn bad() -> i64 => apply(f<...i64>, 1)"#
        )));
    }
}

#[test]
fn declined_expansions_stop_at_eval_and_run_targets() {
    // GEN-10, TST-5, RUN-1, ERR-9: retrying without the specialization
    // would fail inference or check the argument against a wrong type.
    let declarations = "module m
export fn target<T>() -> i64 => 1
export fn text(const x: str) -> str => x
";
    for call in ["target<...i64>()", "text<...i64>(1)"] {
        only_pack_pattern(check(&[(
            "m.hgl",
            &format!("{declarations}test t {{ eval {call} }}"),
        )]));
        only_pack_pattern(check(&[
            ("m.hgl", declarations),
            (
                "live.hgl",
                &format!("application live\nuse m::{{target, text}}\nrun {call}\n"),
            ),
        ]));
    }
}

#[test]
fn an_expansion_must_name_a_pack_of_the_declaration() {
    // GEN-10, GEN-29, FN-17: do not check a declined pattern as one
    // type or one argument. GEN-30 pattern expansion follows in #1349.
    let declarations = r#"struct Pair<A, B> { first: A
    second: B }
struct Box<T> { item: T }
struct Sized<const N: i64> { items: list<i64, N> }
const limit: i64 = 2
const fn f<T>(x: T) -> T => x
const fn text(x: str) -> str => x
const fn apply(g: const fn(i64) -> i64, x: i64) -> i64 => g(x)
"#;
    for (source, pattern) in [
        ("struct Row<T> { cells: tuple<...T> }", "...T"),
        (
            "struct Row<...Ts> { cells: tuple<...list<Ts>> }",
            "...list<Ts>",
        ),
        (
            "struct Row<...Ts> { cells: tuple<...tuple<...Ts>> }",
            "...tuple<...Ts>",
        ),
        (
            "struct Row { cells: tuple<...Box<i64, str>> }",
            "...Box<i64, str>",
        ),
        ("struct Row { cells: Pair<...i64> }", "...i64"),
        (
            "struct Row<...Ts> { cells: Pair<...list<Ts>> }",
            "...list<Ts>",
        ),
        ("struct Row { cells: Box<...limit> }", "...limit"),
        ("struct Row { cells: Sized<...limit> }", "...limit"),
        ("struct Row { cells: tuple<str, ...i64, bool> }", "...i64"),
        (
            "test t { let pair = Pair<...i64>(first: 1, second: 2) }",
            "...i64",
        ),
        ("test t { let x: tuple<...i64> = () }", "...i64"),
        ("const fn bad() -> i64 => f<...i64>(1)", "...i64"),
        ("const fn bad() -> i64 => apply(f<...i64>, 1)", "...i64"),
        // A retry as a bare reference would report a template mismatch.
        ("const fn bad() -> i64 => apply(text<...i64>, 1)", "...i64"),
    ] {
        let checked = common::module(&format!("{declarations}{source}"));
        let found: Vec<_> = checked
            .findings
            .iter()
            .map(|f| (f.code.as_str(), f.primary.as_str()))
            .collect();
        assert_eq!(
            found,
            [("local:type/pack.pattern", pattern)],
            "{source}\n{}",
            checked.report
        );
        let module = checked.modules()[0];
        assert!(module.call_arguments.is_empty());
        assert_eq!(
            module.written.last().unwrap().ty,
            hgl_analyser::Type::Unknown,
            "{source}"
        );
    }
    // ERR-9: only the inner tuple has lost its type.
    let nested = common::module(&format!(
        "{declarations}struct Row<...Ts> {{ cells: Box<tuple<...list<Ts>>> }}"
    ));
    assert_eq!(nested.findings.len(), 1, "{}", nested.report);
    assert_eq!(nested.findings[0].code, "local:type/pack.pattern");
    assert_eq!(
        nested.modules()[0].written.last().unwrap().ty.to_string(),
        "Box<_>"
    );
}

#[test]
fn a_faulty_expansion_does_not_report_a_second_error() {
    // ERR-9, GEN-32: syntax recovery has no operand to check.
    for operand in ["", "{Ks}"] {
        let source = format!("module m\ntest t {{ let x: tuple<...{operand}> = () }}");
        let checked = check_broken(&[("m.hgl", &source)]);
        assert!(checked.front_end_errors > 0);
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
    // UNIT-10, ERR-9: the resolver has already reported the name.
    for source in [
        "struct Row { cells: tuple<...Missing> }",
        "struct Row { cells: tuple<...list<Missing>> }",
        "struct Row { cells: tuple<...Missing, i64> }",
    ] {
        let checked = common::module(source);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "name/name.unknown");
    }
}

const CATEGORIES: &str = "module m\n\
struct Point { x: f64\n y: f64 }\n\
struct Label { text: str }\n\
operator shown<T>(value: T) -> str\n\
impl const fn shown<T>(value: T) -> str requires T in struct => \"a struct\"\n\
impl const fn shown(value: Point) -> str => \"a point\"\n\
impl const fn shown<...Ts>(value: tuple<Ts>) -> str => \"a tuple\"\n";

#[test]
fn expansion_preserves_category_and_tuple_specificity_selections() {
    // GEN-3, GEN-5, GEN-10: inspect the actual choices in examples.categories
    // and examples.tuple_specificity with each spelling.
    let source = format!(
        r#"{CATEGORIES}
operator p<T>(value: T) -> str
impl const fn p<...Ts>(value: tuple<Ts>) -> str => "pack"
impl const fn p<A, B>(value: tuple<A, B>) -> str => "pair"
const fn choices() -> str {{
    let label = shown(Label(text: "a"))
    let point = shown(Point(x: 1.0, y: 2.0))
    let tuple_name = shown((1, "a"))
    let pair = p((1, "a"))
    return p((1, "a", true))
}}"#
    );
    for text in [&source, &source.replace("tuple<Ts>", "tuple<...Ts>")] {
        let checked = check(&[("m.hgl", text)]);
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            common::selected(&checked, "choices"),
            [
                "shown(T)",
                "shown(Point)",
                "shown(tuple<Ts>)",
                "p(tuple<A, B>)",
                "p(tuple<Ts>)"
            ]
        );
    }
}

#[test]
fn the_complete_categories_illustration_and_its_i64_rejection() {
    // GEN-3, GEN-5, GEN-10: all three candidates are distinct choices.
    accepts(&format!(
        "{CATEGORIES}test checks {{ assert shown(Label(text: \"a\")) == \"a struct\"\n assert shown(Point(x: 1.0, y: 2.0)) == \"a point\"\n assert shown((1, \"a\")) == \"a tuple\" }}"
    ));
    rejects(
        &format!("{CATEGORIES}const fn bad() -> str => shown(1)"),
        "operator/operator.no_candidate",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn categories_hold_only_for_the_declared_nominal_kind() {
    // GEN-3: generic structs count, nullable types and tuples do not.
    let declarations = "module m\nstruct Box<T> { value: T }\nenum Tag { a, b }\nconst fn structure<T>(x: T) -> bool requires T in struct => true\nconst fn enumeration<T>(x: T) -> bool requires T in enum => true\n";
    accepts(&format!(
        "{declarations}test checks {{ assert structure(Box(value: 1))\n assert enumeration(Tag.a) }}"
    ));
    for call in [
        "structure(1)",
        "structure(Tag.a)",
        "structure((1, true))",
        "enumeration(Box(value: 1))",
        "enumeration(1)",
    ] {
        rejects(
            &format!("{declarations}const fn bad() -> bool => {call}"),
            "constraint/requires.unmet",
        );
    }
    rejects(
        &format!("{declarations}const fn bad(x: Box<i64>?) -> bool => structure(x)"),
        "constraint/requires.unmet",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn category_requirements_are_passed_on_only_when_stated() {
    // GEN-3 and GEN-7: an instance is not a proof for an unconstrained body.
    for category in ["struct", "enum"] {
        let declaration =
            format!("module m\nconst fn inner<T>(x: T) -> bool requires T in {category} => true\n");
        accepts(&format!(
            "{declaration}const fn outer<U>(x: U) -> bool requires U in {category} => inner(x)"
        ));
        rejects(
            &format!("{declaration}const fn outer<U>(x: U) -> bool => inner(x)"),
            "constraint/requires.unmet",
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn category_facts_respect_negation_and_disjunction() {
    // GEN-3: not being an enum does not imply being a struct.
    let inner = "module m\nconst fn inner<T>(x: T) -> bool requires T in struct => true\n";
    for stated in [
        "U in struct",
        "!(!(U in struct))",
        "(U in struct) || (U in struct)",
    ] {
        accepts(&format!(
            "{inner}const fn outer<U>(x: U) -> bool requires {stated} => inner(x)"
        ));
    }
    for stated in [
        "!(U in enum)",
        "(U in struct) || (U in enum)",
        "!(U in struct)",
    ] {
        rejects(
            &format!("{inner}const fn outer<U>(x: U) -> bool requires {stated} => inner(x)"),
            "constraint/requires.unmet",
        );
    }
}

#[test]
fn a_category_never_holds_for_a_generic_value() {
    // GEN-3: category memberships are of types, not bool constants.
    rejects(
        "module m\nconst fn inner<const flag: bool = true>() -> bool requires flag in struct => true\nconst fn bad() -> bool => inner()",
        "type/type.not_a_type",
    );
}

#[test]
fn tuple_packs_infer_nested_elements_and_expand_results() {
    // GEN-10: the pack is a sequence; T remains one type even if T is a tuple.
    accepts(
        "module m\nconst fn echo<...Ts>(x: tuple<Ts>) -> tuple<Ts> => x\nconst fn nested<...Ts>(x: list<tuple<Ts>>) -> tuple<Ts> => x[0]\nconst fn ordinary<T>(x: tuple<T>) -> tuple<T> => x\ntest checks { let a: tuple<i64, str> = echo((1, \"a\"))\n let b: tuple<i64, str> = nested([(1, \"b\")])\n let c: tuple<tuple<i64, str>> = ordinary(((1, \"c\"),))\n assert a[0] == b[0]\n assert c[0][0] == 1 }",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn tuple_packs_keep_written_types_bounds_and_repeated_bindings() {
    // GEN-8 and GEN-10: explicit types and cardinalities constrain captures.
    let declarations = "module m\nconst fn pair<...Ts{2}>(x: tuple<Ts>) -> tuple<Ts> => x\nconst fn twice<...Ts>(x: tuple<Ts>, y: tuple<Ts>) -> bool => true\n";
    accepts(&format!(
        "{declarations}test checks {{ let value: tuple<f64, str> = pair<f64, str>((1, \"a\"))\n assert twice((1, \"a\"), (2, \"b\")) }}"
    ));
    rejects(
        &format!("{declarations}const fn bad() -> bool => twice((1, \"a\"), (true, \"b\"))"),
        "type/type.mismatch",
    );
    rejects(
        &format!("{declarations}const fn bad() -> tuple<i64> => pair((1,))"),
        "type/pack.cardinality",
    );
}

#[test]
fn tuple_packs_share_bindings_with_value_packs() {
    // FN-8 and GEN-10: a captured sequence constrains each packed input.
    let declarations =
        "module m\nconst fn share<...Ts>(pair: tuple<Ts>, xs: ...Ts) -> bool => true\n";
    accepts(&format!(
        "{declarations}test checks {{ assert share((1, \"a\"), 2, \"b\") }}"
    ));
    rejects(
        &format!("{declarations}const fn bad(x: i64) -> bool => share((2.0,), x)"),
        "type/type.mismatch",
    );
}

#[test]
fn tuple_packs_specialize_independently_typed_callbacks() {
    // FN-17 and GEN-10: a function reference takes the fixed callback's tuple.
    accepts(
        "module m\nconst fn echo<...Ts>(x: tuple<Ts>) -> tuple<Ts> => x\nconst fn apply(f: const fn(tuple<i64, str>) -> tuple<i64, str>, x: tuple<i64, str>) -> tuple<i64, str> => f(x)\ntest checks { let answer: tuple<i64, str> = apply(echo, (1, \"a\"))\n assert answer[0] == 1 }",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn category_keywords_and_type_packs_are_not_standalone_types() {
    // GEN-3: category keywords are admitted only after membership's `in`.
    for requirement in [
        "T == struct",
        "struct == T",
        "T in {struct}",
        "T in enum == true",
    ] {
        let checked = check_broken(&[(
            "m.hgl",
            &format!("module m\nconst fn bad<T>(x: T) -> bool requires {requirement} => true"),
        )]);
        assert!(checked.front_end_errors > 0, "{}", checked.report);
    }
    rejects(
        "module m\nconst fn bad<...Ts>(x: list<Ts>) -> bool => true",
        "type/type.not_a_type",
    );
}

#[test]
fn tuple_packs_forward_through_generic_bodies() {
    // GEN-10: a generic tuple forwards its pack, not one symbolic element.
    accepts(
        "module m\nconst fn echo<...Ts>(x: tuple<Ts>) -> tuple<Ts> => x\nconst fn forward<...Us>(x: tuple<Us>) -> tuple<Us> => echo(x)\ntest checks { let pair: tuple<i64, str> = forward((1, \"a\"))\n assert pair[0] == 1 }",
    );
}

#[test]
fn forwarded_tuple_requirements_need_the_stated_category_bound() {
    // GEN-3, GEN-7, GEN-10: tuple forwarding is not the deferred reflected
    // callback path. Each admitted element must have the stated category.
    let inner = "module m\nconst fn inner<...Ts>(value: tuple<Ts>) -> bool requires each T in types(Ts) { T in struct } => true\n";
    rejects(
        &format!("{inner}const fn outer<...Us>(value: tuple<Us>) -> bool => inner(value)"),
        "constraint/requires.unmet",
    );
    accepts(&format!(
        "{inner}const fn outer<...Us>(value: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(value)"
    ));
}

#[test]
fn forwarded_tuple_cardinality_uses_the_enclosing_bounds() {
    // GEN-7, GEN-10: a symbolic pack marker is not one captured type.
    let inner = "module m\nconst fn pair<...Ts{2}>(x: tuple<Ts>) -> tuple<Ts> => x\n";
    accepts(&format!(
        "{inner}const fn outer<...Us{{2}}>(x: tuple<Us>) -> tuple<Us> => pair(x)"
    ));
    rejects(
        &format!("{inner}const fn outer<...Us>(x: tuple<Us>) -> tuple<Us> => pair(x)"),
        "type/pack.cardinality",
    );
}

#[test]
fn an_empty_forwarded_pack_contributes_no_category_test() {
    // GEN-10: an empty conjunction is true; the fixed struct remains.
    accepts(
        "module m\nstruct Label { text: str }\nconst fn structures<...Ts>(x: tuple<Ts>) -> bool requires each T in types(Ts) { T in struct } => true\nconst fn outer<...Us{0}>(x: tuple<Label, Us>) -> bool => structures(x)\ntest checks { assert outer((Label(text: \"a\"),)) }",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_category_alone_settles_an_otherwise_unused_generic_as_a_type() {
    // GEN-3 and GEN-13: the constraint determines T's kind without an input.
    let declaration = "module m\nstruct Label { text: str }\nconst fn category<T>() -> bool requires T in struct => true\n";
    accepts(&format!(
        "{declaration}test checks {{ assert category<Label>() }}"
    ));
    rejects(
        &format!("{declaration}test checks {{ assert category<1>() }}"),
        "type/generic.argument_kind",
    );
    rejects(
        "module m\nconst fn bad() -> bool requires 1 in struct => true",
        "type/type.not_a_type",
    );
}

#[test]
fn categories_accept_indexed_pack_types() {
    // GEN-3 and GEN-17: an indexed member denotes a type, not a runtime value.
    let declaration = "module m\nstruct Label { text: str }\nconst fn structures<...Ts>(values: ...Ts) -> bool requires each k in arg_keys(Ts) { Ts[k] in struct } => true\n";
    accepts(&format!(
        "{declaration}test checks {{ assert structures(Label(text: \"a\"), Label(text: \"b\")) }}"
    ));
    rejects(
        &format!("{declaration}const fn bad() -> bool => structures(1)"),
        "constraint/requires.unmet",
    );
}

#[test]
fn existential_category_facts_need_a_guaranteed_element() {
    // EXPR-8, GEN-10: a sole tuple pack may be empty; only a written
    // bound guarantees the member an existential fact needs.
    let tuple = "module m\nconst fn inner<...Ts>(x: tuple<Ts>) -> bool requires any T in types(Ts) { T in struct } => true\n";
    rejects(
        &format!(
            "{tuple}const fn outer<...Us>(x: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x)"
        ),
        "constraint/requires.unmet",
    );
    accepts(&format!(
        "{tuple}const fn outer<...Us{{1:*}}>(x: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x)"
    ));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn forwarded_value_pack_existence_is_checked_in_the_instance() {
    // GEN-7: a forwarded FN-19 pack is checked in its concrete instance.
    let packed = "module m\nstruct Label { text: str }\nconst fn inner<...Ts>(args: ...Ts) -> bool requires any T in types(Ts) { T in struct } => true\nconst fn outer<...Us>(args: ...Us) -> bool requires each U in types(Us) { U in struct } => inner(...args)\n";
    accepts(packed);
    accepts(&format!(
        "{packed}test checks {{ assert outer(Label(text: \"a\")) }}"
    ));
    rejects(
        &format!("{packed}test checks {{ assert outer() }}"),
        "constraint/requires.unmet",
    );
}

#[test]
fn fixed_tuple_items_do_not_prove_a_pack_has_an_element() {
    // GEN-10: a fixed prefix can supply the entire tuple.
    let prefix = "module m\nconst fn inner<...Ts>(x: tuple<i64, Ts>) -> bool requires any T in types(Ts) { T in struct } => true\n";
    rejects(
        &format!(
            "{prefix}const fn outer<...Us>(x: tuple<i64, Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x)"
        ),
        "constraint/requires.unmet",
    );
}

#[test]
fn a_decisive_false_each_also_needs_an_element() {
    // GEN-10: a possibly empty pack cannot disprove a conjunction.
    let inner = "module m\nconst fn inner<...Ts>(x: tuple<i64, Ts>) -> bool requires !(each T in types(Ts) { T in struct }) => true\n";
    rejects(
        &format!(
            "{inner}const fn outer<...Us>(x: tuple<i64, Us>) -> bool requires each U in types(Us) {{ !(U in struct) }} => inner(x)"
        ),
        "constraint/requires.unmet",
    );
    accepts(&format!(
        "{inner}const fn outer<...Us{{1:*}}>(x: tuple<i64, Us>) -> bool requires each U in types(Us) {{ !(U in struct) }} => inner(x)"
    ));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn tuple_indices_select_members_not_pack_markers() {
    // GEN-7, GEN-10, EXPR-7: one indexed value is never an entire pack.
    rejects(
        "module m\nconst fn last<T, ...Ts>(value: tuple<Ts, T>) -> T => value[1]",
        "type/tuple.index",
    );
    rejects(
        "module m\nconst fn first_only<...Ts>(value: tuple<Ts>) -> tuple<Ts> => (value[0],)",
        "type/tuple.index",
    );
    accepts(
        "module m\nconst fn second<...Ts{2}>(value: tuple<Ts>) -> bool { let y = value[1]\n return true }\ntest t { assert second((1, \"a\")) }",
    );
    rejects(
        "module m\nconst fn third<...Ts{2}>(value: tuple<Ts>) -> bool { let y = value[2]\n return true }",
        "type/tuple.index",
    );
    accepts(
        "module m\nconst fn tail<T, ...Ts{1}>(value: tuple<Ts, T>) -> T => value[1]\ntest t { assert tail((1, \"a\")) == \"a\" }",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_unbounded_tuple_pack_admits_no_witness_for_a_bounded_one() {
    // EXPR-8, GEN-10: outer's Us may be empty, so inner's {1:*} bound
    // is met only where outer writes one too.
    let inner = "module m\nconst fn inner<...Ts{1:*}>(value: tuple<Ts>) -> bool => true\n";
    rejects(
        &format!("{inner}const fn outer<...Us>(value: tuple<Us>) -> bool => inner(value)"),
        "type/pack.cardinality",
    );
    accepts(&format!(
        "{inner}const fn outer<...Us{{1:*}}>(value: tuple<Us>) -> bool => inner(value)"
    ));
    rejects(
        &format!(
            "{inner}const fn outer<...Us>(value: tuple<i64, Us>) -> bool => inner_tail(value)\nconst fn inner_tail<...Vs{{1:*}}>(value: tuple<i64, Vs>) -> bool => true"
        ),
        "type/pack.cardinality",
    );
}

#[test]
fn a_concrete_tuple_component_outranks_a_pack_variable() {
    // GEN-5, GEN-12: ranking uses declared variables, not inferred scalars.
    accepts(
        "module m\noperator shown<T>(value: T) -> str\nimpl const fn shown<...Ts>(value: tuple<Ts>) -> str => \"pack\"\nimpl const fn shown<T>(value: tuple<T, bool>) -> str => \"bool\"\ntest t { assert shown((\"a\", true)) == \"bool\"\n assert shown((1, 2, 3)) == \"pack\" }",
    );
}

#[test]
fn tuple_partition_equations_reach_a_fixed_point() {
    // GEN-3: later independent evidence can solve an earlier partition.
    let declarations = "module m\nconst fn later<...As, ...Bs>(joined: tuple<As, Bs>, left: tuple<As>) -> bool => true\nconst fn earlier<...As, ...Bs>(left: tuple<As>, joined: tuple<As, Bs>) -> bool => true\noperator split<J, L>(joined: J, left: L) -> bool\nimpl const fn split<...As, ...Bs>(joined: tuple<As, Bs>, left: tuple<As>) -> bool => true\n";
    accepts(&format!(
        "{declarations}test t {{ assert later((1, \"a\", true), (1,))\n assert earlier((1,), (1, \"a\", true))\n assert split((1, \"a\", true), (1,)) }}"
    ));
    rejects(
        &format!("{declarations}test t {{ assert later((\"a\", true), (1,)) }}"),
        "type/type.mismatch",
    );
}

#[test]
fn requirements_expand_tuple_operands_from_the_capture() {
    // GEN-3, GEN-10: a captured pack is a sequence even in a requirement.
    let f = "module m\nconst fn f<...Ts>(x: tuple<Ts>) -> bool requires tuple<Ts> == tuple<i64, str> => true\n";
    accepts(&format!("{f}test t {{ assert f((1, \"x\")) }}"));
    rejects(
        &format!("{f}test t {{ assert f((1, 2)) }}"),
        "constraint/requires.unmet",
    );
}

#[test]
fn a_nullable_tuple_element_cannot_wrap_a_pack() {
    // GEN-10: only a direct tuple element expands a sequence of types.
    rejects(
        "module m\nconst fn f<...Ts>(x: tuple<Ts?>) -> bool => true",
        "type/type.not_a_type",
    );
    accepts(
        "module m\nconst fn f<T>(x: tuple<T?>) -> bool => true\ntest t { assert f<i64>((1,)) }",
    );
}

#[test]
fn explicit_callback_pack_conflicts_report_the_two_function_types() {
    // FN-17, GEN-8: an explicit callback pack must match its receiving template.
    let f = "module m\nconst fn echo<...Ts>(x: tuple<Ts>) -> tuple<Ts> => x\nconst fn apply(f: const fn(tuple<i64, i64>) -> tuple<i64, i64>, v: tuple<i64, i64>) -> tuple<i64, i64> => f(v)\n";
    accepts(&format!(
        "{f}test t {{ assert apply(echo<i64, i64>, (1, 2)) == (1, 2)\n assert apply(echo, (1, 2)) == (1, 2) }}"
    ));
    let result = check(&[(
        "m.hgl",
        &format!("{f}test t {{ assert apply(f: echo<f64, f64>, v: (1, 2)) == (1, 2) }}"),
    )]);
    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        result.report
    );
    assert!(
        result.report.contains("tuple<f64, f64>") && result.report.contains("tuple<i64, i64>"),
        "{}",
        result.report
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn callback_pack_commitments_cover_singletons_and_named_arguments() {
    // FN-17, GEN-8: fixed and reflected named arguments keep explicit packs.
    let f = "module m\nconst fn echo<...Ts>(x: tuple<Ts>) -> tuple<Ts> => x\nconst fn apply(f: const fn(tuple<i64>) -> tuple<i64>, v: tuple<i64>) -> tuple<i64> => f(v)\nconst fn invoke<...Ps, ...As>(f: const fn(...{Ps}) -> tuple<i64>, args: ...{As for f}) -> tuple<i64> requires each k in arg_keys(As) { As[k] == Ps[k] } => f(...args)\n";
    accepts(&format!(
        "{f}test t {{ assert apply(echo<i64>, (1,)) == (1,)\n assert apply(echo, (2,)) == (2,)\n assert invoke(echo<i64>, x: (3,)) == (3,)\n assert invoke(echo, x: (4,)) == (4,) }}"
    ));
    // #713 tracks a follow-on instance report after this primary
    // failure. Check the argument mismatch, never the number of reports.
    for call in ["apply(echo<f64>, (1,))", "invoke(echo<f64>, x: (1,))"] {
        let source = format!("{f}test t {{ let x = {call} }}");
        let result = check(&[("m.hgl", &source)]);
        let mismatch = result
            .findings
            .iter()
            .find(|finding| finding.code == "type/type.mismatch")
            .unwrap_or_else(|| panic!("{}", result.report));
        assert!(
            mismatch.message.contains("const fn")
                && mismatch.message.contains("tuple<f64>")
                && mismatch.message.contains("tuple<i64>"),
            "{}",
            result.report
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn guaranteed_tuple_members_inherit_only_universal_categories() {
    // GEN-7 and GEN-10: indexing keeps each source fact at an existing key.
    let base = "module m\nstruct P { x: i64 }\nconst fn inner<T>(x: T) -> bool requires T in struct => true\n";
    for (bounds, index) in [("{1:*}", 0), ("{2:*}", 1)] {
        accepts(&format!(
            "{base}const fn outer<...Us{bounds}>(x: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x[{index}])"
        ));
        rejects(
            &format!(
                "{base}const fn outer<...Us{bounds}>(x: tuple<Us>) -> bool => inner(x[{index}])"
            ),
            "constraint/requires.unmet",
        );
    }
    // EXPR-8: an unbounded tuple pack may be empty, so no index selects
    // a member of it, whatever the call proves of each member.
    rejects(
        &format!(
            "{base}const fn outer<...Us>(x: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x[0])"
        ),
        "type/tuple.index",
    );
    accepts(&format!(
        "{base}const fn forward<...Us{{1:*}}>(x: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x[0])\nconst fn outer<...Vs{{1:*}}>(x: tuple<Vs>) -> bool requires each V in types(Vs) {{ V in struct }} => forward(x)\ntest t {{ assert outer((P(x: 1),)) }}"
    ));
    rejects(
        &format!(
            "{base}const fn outer<...Us{{1:*}}>(x: tuple<Us>) -> bool requires any U in types(Us) {{ U in struct }} => inner(x[0])"
        ),
        "constraint/requires.unmet",
    );
    rejects(
        &format!(
            "{base}const fn outer<...Us{{1:*}}>(x: tuple<Us>) -> bool requires each U in types(Us) {{ U in struct || U in enum }} => inner(x[0])"
        ),
        "constraint/requires.unmet",
    );
    rejects(
        &format!(
            "{base}const fn outer<...Us>(x: tuple<i64, Us>) -> bool requires each U in types(Us) {{ U in struct }} => inner(x[1])"
        ),
        "type/tuple.index",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_reflected_category_proves_only_the_named_pack_member() {
    // GEN-3, GEN-7, GEN-17: the fact has to identify the requested member.
    let declaration = |requirement| {
        format!(
            "module m\nconst field: str = \"field\"\nconst other: str = \"other\"\n\
             const fn read<...Ps>(f: const fn(...{{Ps}}) -> i64, x: i64) -> result<Ps[field], error>\n\
                 requires {requirement} => convert<Ps[field]>(x)"
        )
    };
    accepts(&declaration("Ps[field] in enum"));
    for requirement in [
        "Ps[other] in enum",
        "Ps[field] in enum || Ps[other] in enum",
        "Ps[field] in struct",
    ] {
        rejects(&declaration(requirement), "operator/operator.no_candidate");
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn nested_tuple_evidence_is_revisited_inside_the_named_containers() {
    // GEN-3: retain equations, without rereading values or guessing partitions.
    for (ty, value) in [
        ("list<tuple<As, Bs>>", "[(1, \"a\")]"),
        ("dict<str, tuple<As, Bs>>", "[\"k\": (1, \"a\")]"),
        ("tuple<As, Bs>?", "(1, \"a\")"),
        ("tuple<tuple<As, Bs>>", "((1, \"a\"),)"),
    ] {
        // UNIT-8: an optional input cannot precede a required one.
        let left = if ty.ends_with('?') {
            "tuple<As>?"
        } else {
            "tuple<As>"
        };
        let actual = ty.replace("As, Bs", "i64, str");
        let setup = format!("let joined: {actual} = {value}\n");
        let declared = format!(
            "module m\nconst fn f<...As, ...Bs>(joined: {ty}, left: {left}) -> bool => true\n"
        );
        accepts(&format!(
            "{declared}test t {{ {setup}assert f(joined, (1,)) }}"
        ));
        rejects(
            &format!("{declared}test t {{ {setup}assert f(joined, (true,)) }}"),
            "type/type.mismatch",
        );
        let candidate = format!(
            "module m\noperator f<J, L>(joined: J, left: L) -> bool\nimpl const fn f<...As, ...Bs>(joined: {ty}, left: {left}) -> bool => true\n"
        );
        accepts(&format!(
            "{candidate}test t {{ {setup}assert f(joined, (1,)) }}"
        ));
        rejects(
            &format!("{candidate}test t {{ {setup}assert f(joined, (true,)) }}"),
            "operator/operator.no_candidate",
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn nested_tuple_packs_need_a_written_bound_to_index() {
    // EXPR-8, GEN-10: tuple<Us> admits the empty pack even inside a
    // container; only a written bound proves the member exists.
    rejects(
        "module m\nconst fn in_list<...Us>(values: list<tuple<Us>>) -> bool { let selected = values[0][0]\n return true }\nconst fn in_tuple<...Us>(value: tuple<tuple<Us>, i64>) -> bool { let selected = value[0][0]\n return true }",
        "type/tuple.index",
    );
    accepts(
        "module m\nconst fn in_list<...Us{1:*}>(values: list<tuple<Us>>) -> bool { let selected = values[0][0]\n return true }\nconst fn in_tuple<...Us{1:*}>(value: tuple<tuple<Us>, i64>) -> bool { let selected = value[0][0]\n return true }\ntest t { assert in_list([(1, \"a\")])\n assert in_tuple(((1, \"a\"), 2)) }",
    );
    rejects(
        "module m\nconst fn no_proof<...Us>(value: tuple<tuple<i64, Us>, str>) -> bool { let selected = value[0][1]\n return true }",
        "type/tuple.index",
    );
}

#[test]
fn fixed_tuple_arity_outranks_a_pack_in_either_declaration_order() {
    // GEN-5: the fixed-length tuple outranks a pack that admits it.
    for candidates in [
        "impl const fn p<...Ts>(x: tuple<Ts>) -> bool => true\nimpl const fn p<A, B>(x: tuple<A, B>) -> bool => true\n",
        "impl const fn p<A, B>(x: tuple<A, B>) -> bool => true\nimpl const fn p<...Ts>(x: tuple<Ts>) -> bool => true\n",
    ] {
        accepts(&format!(
            "module m\noperator p<T>(x: T) -> bool\n{candidates}test t {{ assert p((1, \"a\")) }}"
        ));
    }
}

#[test]
fn nested_evidence_does_not_guess_an_unconstrained_partition() {
    // GEN-3: a fixed point needs independent evidence, not an arbitrary split.
    rejects(
        "module m\nconst fn f<...As, ...Bs>(joined: list<tuple<As, Bs>>) -> bool => true\ntest t { assert f([(1, \"a\")]) }",
        "type/generic.unresolved",
    );
}

#[test]
fn a_pack_index_is_a_type_in_a_constraint_domain_and_a_value_in_a_set_literal() {
    // GEN-3 and GEN-17: the braces of a constraint's `in {…}` hold types,
    // and a pack index there is read as one. The same braces written in
    // an expression hold values, so `Ps[k]` is the ordinary index of an
    // ordinary parameter, and no compile-time key is asked of `k`.
    accepts(
        r#"module m
const fn domain<T, ...Ps>(value: T, xs: ...Ps) -> i64 requires T in {Ps[0], i64} => 1
"#,
    );
    let checked = check(&[(
        "m.hgl",
        "module m\nconst fn pick<...Ps>(k: i64, xs: ...Ps) -> i64 {\n    let s = {Ps[k], 0}\n    return 1\n}\n",
    )]);
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| finding.rule != "GEN-17"),
        "{}",
        checked.report
    );
}

/// The one finding a program has, as its code and the text it points at.
fn sole_finding(source: &str) -> (String, String) {
    let checked = check(&[("m.hgl", source)]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    (finding.code.clone(), finding.primary.clone())
}

#[test]
fn a_tuple_of_a_pack_a_function_type_bound_is_checked_in_either_order() {
    // GEN-17, GEN-10 and FN-17: `Ps` is the parameters of the function given, so
    // `tuple<Ps>` is the tuple of those parameter types. The parameter
    // first in declared order binds the pack whole and the other is held to it.
    let functions = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\n";
    let program = |callback_first: bool, arguments: &str| {
        let (parameters, arguments) = if callback_first {
            (
                "f: const fn(...{Ps}) -> R, given: tuple<Ps>",
                format!("scaled, {arguments}"),
            )
        } else {
            (
                "given: tuple<Ps>, f: const fn(...{Ps}) -> R",
                format!("{arguments}, scaled"),
            )
        };
        format!(
            "{functions}const fn sample<R, ...Ps>({parameters}) -> bool => true\nconst fn probe() -> bool => sample({arguments})\n"
        )
    };
    for callback_first in [true, false] {
        accepts(&program(callback_first, "(2.0, 3)"));
    }
    let mismatch = |code: &str, primary: &str| (code.to_string(), primary.to_string());
    // Callback first: the tuple is checked against `scaled`'s parameters.
    // A `str` where `count`'s `i64` stands, one element where two are
    // taken, three where two are taken.
    for (tuple, primary) in [
        ("(2.0, \"a\")", "\"a\""),
        ("(2.0,)", "(2.0,)"),
        ("(2.0, 3, 4)", "(2.0, 3, 4)"),
    ] {
        assert_eq!(
            sole_finding(&program(true, tuple)),
            mismatch("type/type.mismatch", primary),
            "{tuple}"
        );
    }
    // Tuple first: the tuple binds `Ps`, and `scaled` is checked against
    // it. `2` is an `i64` here, not a `f64` the callback would read.
    for tuple in ["(2.0, \"a\")", "(2.0,)", "(2, 3)"] {
        assert_eq!(
            sole_finding(&program(false, tuple)),
            mismatch("type/type.mismatch", "scaled"),
            "{tuple}"
        );
    }
}

#[test]
fn a_forwarded_tuple_cannot_replace_the_pack_a_function_type_bound() {
    // GEN-17 and GEN-10: `scaled` takes two parameters, so a tuple of
    // exactly one forwarded from the caller cannot be its `tuple<Ps>`.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, given: tuple<Ps>) -> bool => true\nconst fn wrap<...Us{1}>(xs: tuple<Us>) -> bool => sample(scaled, xs)\n";
    assert_eq!(
        sole_finding(source),
        ("type/type.mismatch".to_string(), "xs".to_string())
    );
}

#[test]
fn a_matching_tuple_first_keeps_the_names_the_function_gave_the_pack() {
    // GEN-17 and GEN-10: the tuple's types are checked, and the pack keeps
    // the keys of the function given, not the positions of the tuple.
    let program = |key: &str, arguments: &str| {
        format!(
            "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(given: tuple<Ps>, f: const fn(...{{Ps}}) -> R) -> bool requires any key in arg_keys(Ps) {{ key == \"{key}\" }} => true\nconst fn probe() -> bool => sample({arguments})\n"
        )
    };
    accepts(&program("scale", "(2.0, 3), scaled"));
    rejects(
        &program("other", "(2.0, 3), scaled"),
        "constraint/requires.unmet",
    );
}

#[test]
fn a_function_argument_that_is_no_function_gives_the_tuple_first_no_second_report() {
    // ERR-9: the callback read fails and reports `function.argument`;
    // it reflects no empty pack for the tuple to disagree with.
    let source = "module m\nconst fn sample<R, ...Ps>(given: tuple<Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), true)\n";
    assert_eq!(
        sole_finding(source),
        ("type/function.argument".to_string(), "true".to_string())
    );
}

#[test]
fn a_matching_tuple_first_still_counts_the_value_pack_it_shares() {
    // FN-8, GEN-10 and GEN-2: the tuple binds two types and `scaled`
    // matches both, so the value pack that follows takes exactly two.
    let program = |values: &str| {
        format!(
            "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(given: tuple<Ps>, f: const fn(...{{Ps}}) -> R, values: ...Ps) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), scaled{values})\n"
        )
    };
    accepts(&program(", 2.0, 3"));
    rejects(&program(", 2.0"), "type/pack.cardinality");
}

#[test]
fn a_matching_tuple_first_reports_the_declared_pack_bound_once() {
    // GEN-10 and GEN-17: `Ps{1}` holds one type, `scaled` reflects two. The
    // bound is reported once, where the function is reflected.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps{1}>(given: tuple<Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), scaled)\n";
    assert_eq!(
        sole_finding(source),
        ("type/pack.cardinality".to_string(), "scaled".to_string())
    );
}
