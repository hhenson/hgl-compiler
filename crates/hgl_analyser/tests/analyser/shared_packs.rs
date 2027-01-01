//! A pack that a call's function arguments and its tuple both name:
//! `f: const fn(...{Ps}) -> R` with `given: tuple<...Ps>` (GEN-2, GEN-10,
//! GEN-17, FN-8, FN-17). The first in declared order binds the pack whole.

use crate::common;

use common::check;

fn accepts(source: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(!checked.rejected, "{}", checked.report);
}

/// [`accepts`] of each of `sources`, with every one that is refused told.
fn accepts_each(sources: &[String]) {
    let refused: Vec<_> = sources
        .iter()
        .map(|source| check(&[("m.hgl", source.as_str())]))
        .filter(|checked| checked.rejected)
        .map(|checked| checked.report)
        .collect();
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

fn rejects(source: &str, code: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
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
    // `tuple<...Ps>` is the tuple of those parameter types. The parameter
    // first in declared order binds the pack whole and the other is held to it.
    let functions = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\n";
    let program = |callback_first: bool, arguments: &str| {
        let (parameters, arguments) = if callback_first {
            (
                "f: const fn(...{Ps}) -> R, given: tuple<...Ps>",
                format!("scaled, {arguments}"),
            )
        } else {
            (
                "given: tuple<...Ps>, f: const fn(...{Ps}) -> R",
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
    // exactly one forwarded from the caller cannot be its `tuple<...Ps>`.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap<...Us{1}>(xs: tuple<...Us>) -> bool => sample(scaled, xs)\n";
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
            "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R) -> bool requires any key in arg_keys(Ps) {{ key == \"{key}\" }} => true\nconst fn probe() -> bool => sample({arguments})\n"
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
    let source = "module m\nconst fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), true)\n";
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
            "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R, values: ...Ps) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), scaled{values})\n"
        )
    };
    accepts(&program(", 2.0, 3"));
    rejects(&program(", 2.0"), "type/pack.cardinality");
}

#[test]
fn a_matching_tuple_first_reports_the_declared_pack_bound_once() {
    // GEN-10 and GEN-17: `Ps{1}` holds one type, `scaled` reflects two. The
    // bound is reported once, where the function is reflected.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps{1}>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), scaled)\n";
    assert_eq!(
        sole_finding(source),
        ("type/pack.cardinality".to_string(), "scaled".to_string())
    );
}

/// Every finding a program has, as its code and the text it points at.
fn findings(source: &str) -> Vec<(String, String)> {
    let checked = check(&[("m.hgl", source)]);
    checked
        .findings
        .iter()
        .map(|finding| (finding.code.clone(), finding.primary.clone()))
        .collect()
}

fn expect(source: &str, expected: &[(&str, &str)]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(code, primary)| (code.to_string(), primary.to_string()))
        .collect();
    assert_eq!(findings(source), expected, "{source}");
}

const SCALED: &str = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\n";

/// A callee `sample` with the parameters written, and a call to it.
fn call(parameters: &str, result: &str, arguments: &str) -> String {
    format!(
        "{SCALED}const fn sample<R, ...Ps>({parameters}) -> {result} => true\nconst fn probe() -> bool => sample({arguments})\n"
    )
}

#[test]
fn a_value_pack_is_counted_beside_the_reflected_keys_in_either_order() {
    // FN-8, GEN-10, GEN-17: the pack is two types, so two values follow. A
    // short count points at the closing parenthesis, a long one at the
    // first value in excess.
    for (parameters, head) in [
        (
            "f: const fn(...{Ps}) -> R, given: tuple<...Ps>, values: ...Ps",
            "scaled, (2.0, 3)",
        ),
        (
            "given: tuple<...Ps>, f: const fn(...{Ps}) -> R, values: ...Ps",
            "(2.0, 3), scaled",
        ),
    ] {
        let program = |values: &str| call(parameters, "bool", &format!("{head}{values}"));
        accepts(&program(", 2.0, 3"));
        expect(&program(", 2.0"), &[("type/pack.cardinality", ")")]);
        expect(&program(", 2.0, 3, 7"), &[("type/pack.cardinality", "7")]);
    }
    // The keys the function gave the pack stay.
    let keyed = call(
        "f: const fn(...{Ps}) -> R, given: tuple<...Ps>, values: ...Ps",
        "bool",
        "scaled, (2.0, 3), 2.0, 3",
    )
    .replace(
        "-> bool => true",
        "-> bool requires any key in arg_keys(Ps) { key == \"scale\" } => true",
    );
    accepts(&keyed);
}

#[test]
fn a_written_pack_and_a_result_place_hold_the_function_to_them() {
    // GEN-2, GEN-8, GEN-17: a pack written in the call or settled by the
    // result place comes before the function, in either order.
    let callback_first = "f: const fn(...{Ps}) -> R, given: tuple<...Ps>";
    let tuple_first = "given: tuple<...Ps>, f: const fn(...{Ps}) -> R";
    for (parameters, arguments) in [
        (callback_first, "scaled, (2.0, 3)"),
        (tuple_first, "(2.0, 3), scaled"),
    ] {
        let source = call(parameters, "bool", arguments).replace("sample(", "sample<f64, f64>(");
        let found = findings(&source);
        assert!(
            found.contains(&("type/type.mismatch".to_string(), "scaled".to_string())),
            "{source}\n{found:?}"
        );
    }
    for parameters in [callback_first, tuple_first] {
        let arguments = if parameters == callback_first {
            "scaled, (2.0, \"a\")"
        } else {
            "(2.0, \"a\"), scaled"
        };
        let source = format!(
            "{SCALED}const fn sample<R, ...Ps>({parameters}) -> tuple<...Ps> => given\nconst fn probe() -> tuple<f64, str> => sample({arguments})\n"
        );
        expect(&source, &[("type/type.mismatch", "scaled")]);
    }
}

#[test]
fn a_function_type_reflects_its_unnamed_inputs_by_position() {
    // FN-17, GEN-17: `const fn(f64, i64) -> f64` names no input, and its
    // pack is still two types.
    for parameters in [
        "f: const fn(...{Ps}) -> R, given: tuple<...Ps>",
        "given: tuple<...Ps>, f: const fn(...{Ps}) -> R",
    ] {
        let arguments = if parameters.starts_with("f:") {
            "g, (2.0, 3)"
        } else {
            "(2.0, 3), g"
        };
        let program = |arguments: &str| {
            format!(
                "module m\nconst fn sample<R, ...Ps>({parameters}) -> bool => true\nconst fn wrap(g: const fn(f64, i64) -> f64) -> bool => sample({arguments})\n"
            )
        };
        accepts(&program(arguments));
        let empty = arguments.replace("(2.0, 3)", "()");
        let found = findings(&program(&empty));
        assert!(!found.is_empty(), "{empty}");
    }
}

#[test]
fn a_tuple_the_callback_completes_reports_the_element_that_disagrees() {
    // GEN-2, GEN-10: `[]` has no type of its own, and `lists` says it is a
    // `list<i64>`, so the element that disagrees is `"a"`.
    let source = "module m\nconst fn lists(scale: list<i64>, count: i64) -> f64 => 1.0\nconst fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample(([], \"a\"), lists)\n";
    expect(source, &[("type/type.mismatch", "\"a\"")]);
}

#[test]
fn a_forwarded_pack_that_no_admitted_length_meets_rejects_in_either_order() {
    // GEN-7, GEN-10: `Us{1}` is one type, and `scaled` takes two.
    let callback_first = "f: const fn(...{Ps}) -> R, given: tuple<...Ps>";
    let tuple_first = "given: tuple<...Ps>, f: const fn(...{Ps}) -> R";
    for (parameters, forwarded, tuple) in [(tuple_first, "xs", "xs"), (callback_first, "xs", "xs")]
    {
        let arguments = if parameters == callback_first {
            format!("scaled, {forwarded}")
        } else {
            format!("{forwarded}, scaled")
        };
        let source = format!(
            "{SCALED}const fn sample<R, ...Ps>({parameters}) -> bool => true\nconst fn wrap<...Us{{1}}>(xs: tuple<...Us>) -> bool => sample({arguments})\n"
        );
        let found = findings(&source);
        let at = if parameters == callback_first {
            tuple
        } else {
            "scaled"
        };
        assert_eq!(
            found.first(),
            Some(&("type/type.mismatch".to_string(), at.to_string())),
            "{source}"
        );
    }
    // The function forwards a pack of its own.
    for (parameters, arguments, at) in [
        (callback_first, "g, (2.0, 3)", "(2.0, 3)"),
        (tuple_first, "(2.0, 3), g", "g"),
    ] {
        let source = format!(
            "module m\nconst fn sample<R, ...Ps>({parameters}) -> bool => true\nconst fn wrap<...Us{{1}}>(g: const fn(...{{Us}}) -> f64) -> bool => sample({arguments})\n"
        );
        expect(&source, &[("type/type.mismatch", at)]);
        // GEN-7a.1: two entries of unknown type still do not suffice.
        let two = source.replace("Us{1}", "Us{2}");
        expect(&two, &[("type/type.mismatch", at)]);
        accepts(&two.replace(
            "=> sample",
            "requires tuple<...Us> == tuple<f64, i64> => sample",
        ));
    }
}

#[test]
fn every_function_argument_is_held_to_the_shared_pack() {
    // GEN-2, GEN-17, FN-17: a second function argument is checked too.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn second(scale: f64, count: str) -> f64 => 1.0\nconst fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R, g: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), scaled, second)\n";
    expect(source, &[("type/type.mismatch", "second")]);
    accepts(&source.replace("second)", "scaled)"));
}

#[test]
fn a_declared_pack_bound_is_reported_once_beside_a_mismatch() {
    // GEN-10, ERR-9: `Ps{1}` is reported where the function is reflected,
    // and the mismatch is a separate fact.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps{1}>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, \"a\"), scaled)\n";
    let found = findings(source);
    assert_eq!(
        found
            .iter()
            .filter(|(code, _)| code == "type/pack.cardinality")
            .count(),
        1,
        "{found:?}"
    );
    rejects(source, "type/type.mismatch");
}

const SECOND: &str = "const fn second(scale: f64, count: str) -> f64 => 1.0\n";

#[test]
fn a_forwarded_function_and_a_concrete_one_are_held_to_each_other_in_either_order() {
    // GEN-2, GEN-7, GEN-10, GEN-17: a function forwarding `Us` is checked
    // against the concrete function and the tuple beside it, and the
    // concrete ones against it, whichever comes first.
    let callbacks = "f: const fn(...{Ps}) -> R, g: const fn(...{Ps}) -> R, given: tuple<...Ps>";
    let source = |bound: u32, arguments: &str| {
        format!(
            "{SCALED}{SECOND}const fn sample<R, ...Ps>({callbacks}) -> bool => true\nconst fn wrap<...Us{{{bound}}}>(g: const fn(...{{Us}}) -> f64) -> bool => sample({arguments})\n"
        )
    };
    // The concrete function first: the forwarded one is the later.
    expect(
        &source(1, "scaled, g, (2.0, 3)"),
        &[("type/type.mismatch", "g")],
    );
    expect(
        &source(2, "scaled, g, (2.0, 3)"),
        &[("type/type.mismatch", "g")],
    );
    let reversed = "f: const fn(...{Ps}) -> R, given: tuple<...Ps>, g: const fn(...{Ps}) -> R";
    let source = |bound: u32, arguments: &str| {
        format!(
            "{SCALED}{SECOND}const fn sample<R, ...Ps>({reversed}) -> bool => true\nconst fn wrap<...Us{{{bound}}}>(g: const fn(...{{Us}}) -> f64) -> bool => sample({arguments})\n"
        )
    };
    // The forwarded function first: the concrete one that disagrees is later.
    expect(
        &source(2, "g, (2.0, 3), second"),
        &[
            ("type/type.mismatch", "(2.0, 3)"),
            ("type/type.mismatch", "second"),
        ],
    );
    expect(
        &source(2, "g, (2.0, 3), scaled"),
        &[
            ("type/type.mismatch", "(2.0, 3)"),
            ("type/type.mismatch", "scaled"),
        ],
    );
}

#[test]
fn lengths_no_source_can_share_reject_whether_or_not_the_types_are_known() {
    // GEN-7, GEN-10, GEN-17: `([], 3)` leaves a type open, a forwarded pack
    // none, a function type's own bound `{1}` limits its pack.
    let tuple_first = "given: tuple<...Ps>, f: const fn(...{Ps}) -> R";
    let source = |generics: &str, parameters: &str, arguments: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps>({tuple_first}) -> bool => true\nconst fn wrap<{generics}>({parameters}) -> bool => sample({arguments})\n"
        )
    };
    let function = "g: const fn(...{Us}) -> f64";
    // Two members in the tuple, one in the function.
    expect(
        &source("...Us{1}", function, "([], 3), g"),
        &[("type/type.mismatch", "g")],
    );
    // GEN-7a.1: unrelated packs, of different or equal widths.
    let both = "xs: tuple<...Vs>, g: const fn(...{Us}) -> f64";
    expect(
        &source("...Vs{2}, ...Us{1}", both, "xs, g"),
        &[("type/type.mismatch", "g")],
    );
    expect(
        &source("...Vs{1}, ...Us{1}", both, "xs, g"),
        &[("type/type.mismatch", "g")],
    );
    // The bound written on the function type's own pack.
    let bounded = "g: const fn(...{Us}{1}) -> f64";
    expect(
        &source("...Us", bounded, "(2.0, 3), g"),
        &[("type/type.mismatch", "g")],
    );
    expect(
        &source("...Us", &bounded.replace("{1}", "{2}"), "(2.0, 3), g"),
        &[("type/type.mismatch", "g")],
    );
}

#[test]
fn functions_that_disagree_after_a_forwarded_tuple_are_rejected() {
    // GEN-2, GEN-7a.1, GEN-17, FN-17: `xs` binds a pack of two types that
    // are not known, so neither function is shown to take them (#1776).
    let source = |generic: &str, arguments: &str| {
        format!(
            "{SCALED}{SECOND}const fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R, g: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn wrap<{generic}>(xs: tuple<...Us>) -> bool => sample({arguments})\n"
        )
    };
    expect(
        &source("...Us{2}", "xs, scaled, second"),
        &[
            ("type/type.mismatch", "scaled"),
            ("type/type.mismatch", "second"),
        ],
    );
}

#[test]
fn the_first_whole_tuple_binds_the_pack_when_an_earlier_one_is_open() {
    // GEN-2: `([], 2)` leaves a type open, `([1], 2)` settles `i64` for the
    // second type, and `lists` takes an `f64` there.
    let source = |second: &str| {
        format!(
            "module m\nconst fn lists(scale: list<i64>, count: {second}) -> f64 => 1.0\nconst fn sample<R, ...Ps>(a: tuple<...Ps>, b: tuple<...Ps>, f: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn probe() -> bool => sample(([], 2), ([1], 2), lists)\n"
        )
    };
    expect(&source("f64"), &[("type/type.mismatch", "lists")]);
    accepts(&source("i64"));
}

#[test]
fn a_concrete_function_after_a_forwarded_one_binds_the_pack_the_tuple_is_fitted_to() {
    // GEN-7a, GEN-17, FN-17: the equality gives `g` the same inputs
    // as `scaled`, in either place the tuple stands.
    let call_first = |bound: &str, arguments: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps>(f: const fn(...{{Ps}}) -> R, g: const fn(...{{Ps}}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap<...Us{bound}>(g: const fn(...{{Us}}) -> f64) -> bool requires tuple<...Us> == tuple<f64, i64> => sample({arguments})\n"
        )
    };
    expect(
        &call_first("{2}", "g, scaled, (2.0, \"a\")"),
        &[("type/type.mismatch", "\"a\"")],
    );
    // A tuple shorter than the pack, once, at the tuple.
    expect(
        &call_first("{1:3}", "g, scaled, (2.0,)"),
        &[("type/type.mismatch", "(2.0,)")],
    );
    expect(
        &call_first("{2}", "scaled, g, (2.0,)"),
        &[("type/type.mismatch", "(2.0,)")],
    );
    accepts(&call_first("{2}", "g, scaled, (2.0, 3)"));
    accepts(&call_first("{1:3}", "g, scaled, (2.0, 3)"));
    // The tuple first binds, and `scaled` is held to it.
    let tuple_first = format!(
        "{SCALED}const fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R, g: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn wrap<...Us{{2}}>(g: const fn(...{{Us}}) -> f64) -> bool requires tuple<...Us> == tuple<f64, i64> => sample((2.0, \"a\"), g, scaled)\n"
    );
    expect(
        &tuple_first,
        &[
            ("type/type.mismatch", "g"),
            ("type/type.mismatch", "scaled"),
        ],
    );
    accepts(&tuple_first.replace("(2.0, \"a\")", "(2.0, 3)"));
}

#[test]
fn a_tuple_that_binds_the_pack_is_the_one_that_comes_first_in_its_own_place() {
    // GEN-2, GEN-10, EXPR-5: `([], 2)` leaves a type open; the first source
    // after it that settles every type binds, and the others are fitted.
    let lists = "module m\nconst fn lists(scale: list<i64>, count: f64) -> f64 => 1.0\n";
    let between = format!(
        "{lists}const fn sample<R, ...Ps>(a: tuple<...Ps>, f: const fn(...{{Ps}}) -> R, b: tuple<...Ps>) -> bool => true\nconst fn probe() -> bool => sample(([], 2), lists, ([1], 2))\n"
    );
    // `lists` binds first, so both literals fit its `f64`.
    accepts(&between);
    let after = between
        .replace(
            "a: tuple<...Ps>, f: const fn(...{Ps}) -> R, b: tuple<...Ps>",
            "a: tuple<...Ps>, b: tuple<...Ps>, f: const fn(...{Ps}) -> R",
        )
        .replace(
            "sample(([], 2), lists, ([1], 2))",
            "sample(([], 2), ([1], 2), lists)",
        );
    expect(&after, &[("type/type.mismatch", "lists")]);
    // The second tuple names a type beside the pack.
    let fixed = after
        .replace("b: tuple<...Ps>", "b: tuple<bool, ...Ps>")
        .replace("([1], 2)", "(true, [1], 2)");
    expect(&fixed, &[("type/type.mismatch", "lists")]);
    accepts(&fixed.replace("count: f64", "count: i64"));
}

#[test]
fn an_ordinary_parameter_does_not_hide_a_fixed_type_in_a_tuple() {
    // GEN-7, GEN-10, FN-17: only a pack ends the types a tuple settles, and
    // what follows a pack still counts from the end.
    let source = |generics: &str, parameters: &str, arguments: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn sample_first<R, ...Ps>(f: const fn(...{{Ps}}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap<{generics}>({parameters}) -> bool => {arguments}\n"
        )
    };
    let ordinary = "xs: tuple<T, str>, g: const fn(T, i64) -> f64";
    expect(
        &source("T", ordinary, "sample(xs, g)"),
        &[("type/type.mismatch", "g")],
    );
    expect(
        &source("T", ordinary, "sample_first(g, xs)"),
        &[("type/type.mismatch", "xs")],
    );
    accepts(&source(
        "T",
        &ordinary.replace("str", "i64"),
        "sample(xs, g)",
    ));
    accepts(&source(
        "T",
        &ordinary.replace("str", "i64"),
        "sample_first(g, xs)",
    ));
    let spliced = "xs: tuple<...Vs, str>";
    expect(
        &source("...Vs{1}", spliced, "sample(xs, scaled)"),
        &[("type/type.mismatch", "scaled")],
    );
    expect(
        &source("...Vs{1}", spliced, "sample_first(scaled, xs)"),
        &[("type/type.mismatch", "xs")],
    );
    // The `i64` has its place, but nothing shows the type before it to be
    // an `f64` (GEN-7a.1, #1776). State both splices for the control.
    let placed = spliced.replace("str", "i64");
    expect(
        &source("...Vs{1}", &placed, "sample(xs, scaled)"),
        &[("type/type.mismatch", "scaled")],
    );
    let forwarding = "g: const fn(f64, i64, ...{Us}) -> f64";
    for (tuple, accepted) in [(&*placed, true), (spliced, false)] {
        let source = source(
            "...Vs{1}, ...Us{0:1}",
            &format!("{tuple}, {forwarding}"),
            "sample(xs, g)",
        );
        if accepted {
            accepts(&source.replace(
                "=> sample(xs, g)",
                "requires tuple<...Vs> == tuple<f64> && tuple<...Us> == tuple<> => sample(xs, g)",
            ));
        } else {
            expect(&source, &[("type/type.mismatch", "g")]);
        }
    }
}

#[test]
fn a_function_that_forwards_an_empty_pack_settles_its_known_inputs() {
    // GEN-2, EXPR-5: `g` takes `(f64, i64)` and forwards `Us{0}`, so a
    // literal beside it fits the `f64`. A tuple first stays what it is.
    let source = |arguments: &str| {
        format!(
            "module m\nconst fn sample<R, ...Ps>(f: const fn(...{{Ps}}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn sample_last<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn wrap<...Us{{0}}>(g: const fn(f64, i64, ...{{Us}}) -> f64) -> bool => {arguments}\n"
        )
    };
    accepts(&source("sample(g, (2, 3))"));
    accepts(&source("sample(g, (2.0, 3))"));
    expect(
        &source("sample(g, (2, \"a\"))"),
        &[("type/type.mismatch", "\"a\"")],
    );
    accepts(&source("sample_last((2.0, 3), g)"));
    expect(
        &source("sample_last((2, 3), g)"),
        &[("type/type.mismatch", "g")],
    );
}

#[test]
fn bounds_that_admit_no_length_are_described_as_such() {
    // GEN-10: `Us{0:1}` and `...{Us}{2:3}` share no length.
    let source = "module m\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap<...Us{0:1}>(g: const fn(...{Us}{2:3}) -> f64) -> bool => sample(g, (2.0, 3))\n";
    let checked = check(&[("m.hgl", source)]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert!(
        checked.findings[0].message.contains("admit no length"),
        "{}",
        checked.report
    );
    assert!(!checked.findings[0].message.contains("2 to 1"));
}

#[test]
fn another_packs_settled_width_is_left_out_of_the_first_whole_tuple() {
    // GEN-2, GEN-10: `b` writes `Ps` beside `Qs`, which took two types, in
    // either order, and the rest is the pack.
    let source = |pattern: &str, last: &str, count: &str| {
        format!(
            "module m\nconst fn lists(scale: list<i64>, count: {count}) -> f64 => 1.0\nconst fn sample<R, ...Ps, ...Qs>(a: tuple<...Ps>, q: tuple<...Qs>, b: tuple<{pattern}>, f: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn probe() -> bool => sample(([], 2), (true, false), {last}, lists)\n"
        )
    };
    for (pattern, last) in [
        ("...Ps, ...Qs", "([1], 2, true, false)"),
        ("...Qs, ...Ps", "(true, false, [1], 2)"),
    ] {
        accepts(&source(pattern, last, "i64"));
        expect(
            &source(pattern, last, "f64"),
            &[("type/type.mismatch", "lists")],
        );
    }
}

#[test]
fn every_function_forwarding_a_pack_settles_the_types_the_tuple_is_fitted_to() {
    // FN-17, GEN-17, EXPR-5: `h` settles a `str` at the start, whichever of
    // the two functions comes first.
    let source = |arguments: &str| {
        format!(
            "module m\nconst fn sample<R, ...Ps>(f: const fn(...{{Ps}}) -> R, g: const fn(...{{Ps}}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap<...Us{{1}}, ...Vs{{0}}>(g: const fn(...{{Us}}) -> f64, h: const fn(str, ...{{Vs}}) -> f64) -> bool requires tuple<...Us> == tuple<str> => sample({arguments})\n"
        )
    };
    expect(&source("g, h, (2,)"), &[("type/type.mismatch", "2")]);
    expect(&source("h, g, (2,)"), &[("type/type.mismatch", "2")]);
    accepts(&source("g, h, (\"ok\",)"));
    accepts(&source("h, g, (\"ok\",)"));
}

#[test]
fn a_function_forwarding_an_empty_pack_binds_the_pack_with_its_names() {
    // GEN-2, GEN-17, EXPR-5: `Us{0}` leaves `(scale: f64, count: i64)`.
    let source = |parameters: &str, arguments: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps>({parameters}) -> bool requires any key in arg_keys(Ps) {{ key == \"scale\" }} => true\nconst fn wrap<...Us{{0}}>(g: const fn(scale: f64, count: i64, ...{{Us}}) -> f64) -> bool => sample({arguments})\n"
        )
    };
    let middle = "f: const fn(...{Ps}) -> R, given: tuple<...Ps>, h: const fn(...{Ps}) -> R";
    // The tuple fits `g`, and `scaled` agrees with it.
    accepts(&source(middle, "g, (2, 3), scaled"));
    accepts(&source(middle, "g, (2.0, 3), scaled"));
    accepts(&source(middle, "f: g, h: scaled, given: (2, 3)"));
    accepts(&source(middle, "h: scaled, given: (2, 3), f: g"));
    expect(
        &source(middle, "g, (2, \"a\"), scaled"),
        &[("type/type.mismatch", "\"a\"")],
    );
    // The names are kept without a later function.
    let last = "f: const fn(...{Ps}) -> R, given: tuple<...Ps>";
    accepts(&source(last, "g, (2, 3)"));
}

#[test]
fn a_position_both_sources_settle_is_the_same_type() {
    // GEN-7, GEN-10, FN-17: `Us{0}` and `Vs{0}` leave one position, `i64` in
    // the function and `str` after the splice in the tuple.
    let source = |tuple: &str, order: &str| {
        let (parameters, arguments) = if order == "function" {
            ("f: const fn(...{Ps}) -> R, given: tuple<...Ps>", "g, xs")
        } else {
            ("given: tuple<...Ps>, f: const fn(...{Ps}) -> R", "xs, g")
        };
        format!(
            "module m\nconst fn sample<R, ...Ps>({parameters}) -> bool => true\nconst fn wrap<...Us{{0}}, ...Vs{{0}}>(g: const fn(i64, ...{{Us}}) -> f64, xs: tuple<...Vs, {tuple}>) -> bool => sample({arguments})\n"
        )
    };
    for order in ["function", "tuple"] {
        let at = if order == "function" { "xs" } else { "g" };
        expect(&source("str", order), &[("type/type.mismatch", at)]);
        accepts(&source("i64", order));
    }
}

#[test]
fn an_ordinary_parameter_in_a_tuple_is_fitted_to_the_function_before_it() {
    // GEN-7, FN-17: `T` is unconstrained, and `g` takes an `f64` first.
    let source = |first: &str, order: &str| {
        let (parameters, arguments) = if order == "function" {
            ("f: const fn(...{Ps}) -> R, given: tuple<...Ps>", "g, xs")
        } else {
            ("given: tuple<...Ps>, f: const fn(...{Ps}) -> R", "xs, g")
        };
        format!(
            "module m\nconst fn sample<R, ...Ps>({parameters}) -> bool => true\nconst fn wrap<T, ...Us{{0}}>(xs: tuple<{first}, i64>, g: const fn(f64, i64, ...{{Us}}) -> f64) -> bool => sample({arguments})\n"
        )
    };
    for order in ["function", "tuple"] {
        let at = if order == "function" { "xs" } else { "g" };
        expect(&source("T", order), &[("type/type.mismatch", at)]);
        accepts(&source("f64", order));
    }
}

#[test]
fn a_written_pack_and_a_result_place_survive_the_first_mismatch() {
    // GEN-2, GEN-8: the callback is the one reported, once.
    let written = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap(x: i64) -> bool => sample<f64, i64, i64>(scaled, (x, 3))\n";
    expect(written, &[("type/type.mismatch", "scaled")]);
    let place = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, given: tuple<...Ps>) -> tuple<...Ps> => given\nconst fn wrap(x: i64) -> tuple<i64, i64> => sample(scaled, (x, 3))\n";
    expect(place, &[("type/type.mismatch", "scaled")]);
    // GEN-7a.1: the forwarded pack must prove the written types.
    let forwarded = written.replace(
        "const fn wrap(x: i64) -> bool => sample<f64, i64, i64>(scaled, (x, 3))",
        "const fn wrap<...Us>(g: const fn(...{Us}) -> f64, x: i64) -> bool => sample<f64, i64, i64>(g, (x, 3))",
    );
    expect(&forwarded, &[("type/type.mismatch", "g")]);
}

#[test]
fn a_mismatch_with_a_forwarded_pack_names_what_follows_it() {
    // GEN-10: the tuple ends in a `str` after a pack of one, and `scaled`
    // ends in an `i64`; the message says so.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn wrap<...Vs{1}>(xs: tuple<...Vs, str>) -> bool => sample(xs, scaled)\n";
    let checked = check(&[("m.hgl", source)]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert!(
        checked.findings[0].message.contains("ending in `str`"),
        "{}",
        checked.report
    );
}

/// `sample` and `sample_first` take the tuple before and after the function,
/// and `wrap` calls one of them with `arguments`.
fn both_orders(
    generics: &str,
    parameters: &str,
    arguments: [&str; 2],
    requires: &str,
) -> [String; 2] {
    let head = format!(
        "{SCALED}const fn sample<R, ...Ps>(given: tuple<...Ps>, f: const fn(...{{Ps}}) -> R) -> bool{requires} => true\nconst fn sample_first<R, ...Ps>(f: const fn(...{{Ps}}) -> R, given: tuple<...Ps>) -> bool{requires} => true\n"
    );
    [
        format!(
            "{head}const fn wrap<{generics}>({parameters}) -> bool => sample({})\n",
            arguments[0]
        ),
        format!(
            "{head}const fn wrap<{generics}>({parameters}) -> bool => sample_first({})\n",
            arguments[1]
        ),
    ]
}

#[test]
fn a_forwarded_tuple_keeps_the_types_and_keys_of_the_function_it_follows() {
    // GEN-7, GEN-10, GEN-17, FN-17: a tuple written `tuple<...Vs>` with
    // `Vs{2}` is not known to be `scaled`'s two types, whichever of the two
    // binds the pack (GEN-7a.1, #1776).
    let [tuple_first, callback_first] = both_orders(
        "...Vs{2}",
        "xs: tuple<...Vs>",
        ["xs, scaled", "scaled, xs"],
        "",
    );
    expect(&tuple_first, &[("type/type.mismatch", "scaled")]);
    expect(&callback_first, &[("type/type.mismatch", "xs")]);
    // Packs that are empty take no place: only `str` is left between them.
    let [tuple_first, callback_first] = both_orders(
        "...Us{0}, ...Vs{0}",
        "xs: tuple<...Us, str, ...Vs>",
        ["xs, scaled", "scaled, xs"],
        "",
    );
    expect(&tuple_first, &[("type/type.mismatch", "scaled")]);
    expect(&callback_first, &[("type/type.mismatch", "xs")]);
    // The matching tuple, with the empty packs around it, is accepted, and
    // the function's keys reach the requirement in either order.
    let requires = " requires any k in arg_keys(Ps) { k == \"scale\" }";
    // GEN-17a, GEN-10: the equality supplies types and the callback
    // supplies names, even when it forwards an empty tail (#3011).
    for (generics, parameters, arguments) in [
        ("...Vs{2}", "xs: tuple<...Vs>", ["xs, scaled", "scaled, xs"]),
        (
            "...Us{0}, ...Vs{2}",
            "g: const fn(scale: f64, count: i64, ...{Us}) -> f64, xs: tuple<...Vs>",
            ["xs, g", "g, xs"],
        ),
    ] {
        for source in both_orders(generics, parameters, arguments, requires) {
            accepts(&source.replace(
                "=> sample",
                "requires tuple<...Vs> == tuple<f64, i64> => sample",
            ));
        }
    }
    for source in both_orders(
        "...Us{0}, ...Vs{0}",
        "xs: tuple<...Us, f64, i64, ...Vs>",
        ["xs, scaled", "scaled, xs"],
        requires,
    ) {
        accepts(&source);
    }
    // So is one beside a function that names its inputs and forwards no type.
    for source in both_orders(
        "...Us{0}, ...Vs{0}",
        "g: const fn(scale: f64, count: i64, ...{Us}) -> f64, xs: tuple<...Vs, f64, i64>",
        ["xs, g", "g, xs"],
        requires,
    ) {
        accepts(&source);
    }
}

#[test]
fn an_empty_pack_in_a_tuple_takes_no_position_from_the_functions_before_it() {
    // GEN-10, EXPR-5, ERR-9: `Ws{0}` is no slot, so `h`'s second input is
    // the `i64` the tuple ends with, and a real mismatch is one report.
    let source = |tuple: &str, arguments: &str, order: &str| {
        format!(
            "module m\nconst fn sample<R, ...Ps>({order}) -> bool => true\nconst fn wrap<...Us{{3}}, ...Vs{{1}}, ...Ws{{0}}>(g: const fn(...{{Us}}) -> f64, h: const fn(f64, i64, ...{{Vs}}) -> f64, xs: tuple<...Ws, {tuple}>) -> bool requires tuple<...Us> == tuple<f64, i64, str> && tuple<...Vs> == tuple<str> => sample({arguments})\n"
        )
    };
    let callbacks = "f: const fn(...{Ps}) -> R, h: const fn(...{Ps}) -> R, given: tuple<...Ps>";
    let swapped = "h: const fn(...{Ps}) -> R, f: const fn(...{Ps}) -> R, given: tuple<...Ps>";
    let tuple_last = "given: tuple<...Ps>, f: const fn(...{Ps}) -> R, h: const fn(...{Ps}) -> R";
    for (order, arguments) in [
        (callbacks, "g, h, xs"),
        (swapped, "h, g, xs"),
        (tuple_last, "xs, g, h"),
    ] {
        accepts(&source("f64, i64, str", arguments, order));
    }
    expect(
        &source("bool, i64, str", "g, h, xs", callbacks),
        &[("type/type.mismatch", "xs")],
    );
    expect(
        &source("bool, i64, str", "h, g, xs", swapped),
        &[("type/type.mismatch", "xs")],
    );
    expect(
        &source("bool, i64, str", "xs, g, h", tuple_last),
        &[("type/type.mismatch", "g"), ("type/type.mismatch", "h")],
    );
}

#[test]
fn a_function_before_a_tuple_fits_it_whatever_follows() {
    // GEN-2, EXPR-5: `g` settles an `f64` first, so `(2, 3)` is `f64, i64`
    // for the function after it, concrete or forwarding.
    let source = |second: &str, parameter: &str, tuple: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps>(f: const fn(...{{Ps}}) -> R, given: tuple<...Ps>, h: const fn(...{{Ps}}) -> R) -> bool => true
const fn wrap<...Us{{1}}, ...Vs{{1}}>(g: const fn(f64, ...{{Us}}) -> f64{parameter}) -> bool requires tuple<...Us> == tuple<i64> && tuple<...Vs> == tuple<i64> => sample(g, {tuple}, {second})
"
        )
    };
    let forwarding = |first: &str, tuple: &str| {
        source(
            "h",
            &format!(", h: const fn({first}, ...{{Vs}}) -> f64"),
            tuple,
        )
    };
    for tuple in ["(2, 3)", "(2.0, 3)"] {
        accepts(&source("scaled", "", tuple));
        accepts(&forwarding("f64", tuple));
    }
    expect(&forwarding("str", "(2, 3)"), &[("type/type.mismatch", "h")]);
    expect(&forwarding("i64", "(2, 3)"), &[("type/type.mismatch", "h")]);
    expect(
        &source("scaled", "", "(2.0, \"x\")"),
        &[("type/type.mismatch", "\"x\"")],
    );
}

#[test]
fn equal_forwarded_lengths_are_met_without_counting_positions() {
    // GEN-10: no position is known, so nothing is compared, however long
    // the pack may be.
    accepts(
        "module m\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, given: tuple<...Ps>) -> bool => true\nconst fn wrap<...Us{200000000}>(g: const fn(...{Us}) -> f64, xs: tuple<...Us>) -> bool => sample(g, xs)\n",
    );
}

#[test]
fn a_width_a_forwarding_callback_settles_is_held_to_the_declared_bound_once() {
    // GEN-10, FN-17: `g` forwards a pack that is empty, so its reflection
    // read no count; the two types it and the tuple settle are held to
    // `Ps{1}` once in either order, and `Ps{2}` takes them.
    let source = |bound: &str, template: &str, arguments: [&str; 2], first: bool| {
        let function = format!("f: const fn(...{{Ps}}{template}) -> R");
        let (parameters, argument) = if first {
            (format!("{function}, xs: tuple<...Ps>"), arguments[0])
        } else {
            (format!("xs: tuple<...Ps>, {function}"), arguments[1])
        };
        format!(
            "module m\nconst fn sample<R, ...Ps{bound}>({parameters}) -> bool => true\nconst fn probe<...Us{{0}}, ...Vs{{0}}>(g: const fn(scale: f64, count: i64, ...{{Us}}) -> f64, x: tuple<...Vs, f64, i64>) -> bool => sample({argument})\n"
        )
    };
    for first in [true, false] {
        for (bound, template) in [("{1}", ""), ("", "{1}")] {
            expect(
                &source(bound, template, ["g, x", "x, g"], first),
                &[("type/pack.cardinality", "g")],
            );
        }
        for (bound, template) in [("{2}", ""), ("", "{2}"), ("", "")] {
            accepts(&source(bound, template, ["g, x", "x, g"], first));
        }
    }
    // A tuple written in the call is held the same.
    let written = "module m\nconst fn sample<R, ...Ps{1}>(xs: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe<...Us{0}>(g: const fn(scale: f64, count: i64, ...{Us}) -> f64) -> bool => sample((2.0, 3), g)\n";
    expect(written, &[("type/pack.cardinality", "g")]);
    accepts(&written.replace("Ps{1}", "Ps{2}"));
}

#[test]
fn a_concrete_callback_that_held_the_width_leaves_the_generic_bound_reported_once() {
    // GEN-10: the concrete `scaled` held the settled width to `Ps{1}` at its
    // own argument, so the forwarding `g` before it does not report again,
    // wherever the tuple stands; `Ps{2}` takes the width.
    let source = |bound: &str, order: &str, arguments: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps{bound}>({order}) -> bool => true\nconst fn probe<...Us{{0}}>(g: const fn(scale: f64, count: i64, ...{{Us}}) -> f64) -> bool => sample({arguments})\n"
        )
    };
    let f = "const fn(...{Ps}) -> R";
    for (order, arguments) in [
        (
            format!("f: {f}, h: {f}, xs: tuple<...Ps>"),
            "g, scaled, (2.0, 3)",
        ),
        (
            format!("f: {f}, xs: tuple<...Ps>, h: {f}"),
            "g, (2.0, 3), scaled",
        ),
        (
            format!("h: {f}, f: {f}, xs: tuple<...Ps>"),
            "scaled, g, (2.0, 3)",
        ),
        (
            format!("h: {f}, xs: tuple<...Ps>, f: {f}"),
            "scaled, (2.0, 3), g",
        ),
        (
            format!("xs: tuple<...Ps>, f: {f}, h: {f}"),
            "(2.0, 3), g, scaled",
        ),
    ] {
        let rejected = findings(&source("{1}", &order, arguments));
        assert_eq!(
            rejected
                .iter()
                .filter(|(code, _)| code == "type/pack.cardinality")
                .count(),
            1,
            "{rejected:?} {order} {arguments}"
        );
        accepts(&source("{2}", &order, arguments));
    }
}

/// `sample` takes the tuple first, or the function first when `first`, with
/// the function type written `template`; `probe` declares `generics` and
/// `parameters` and passes `g` and `x` in `sample`'s order.
fn shared(first: bool, template: &str, generics: &str, parameters: &str) -> String {
    let function = format!("f: const fn(...{{Ps}}{template}) -> R");
    let (order, arguments) = if first {
        (format!("{function}, xs: tuple<...Ps>"), "g, x")
    } else {
        (format!("xs: tuple<...Ps>, {function}"), "x, g")
    };
    format!(
        "module m\nconst fn sample<R, ...Ps>({order}) -> bool => true\nconst fn probe<{generics}>({parameters}) -> bool => sample({arguments})\n"
    )
}

#[test]
fn a_type_between_packs_of_one_width_has_a_position() {
    // GEN-7, GEN-10, FN-17 (#1772): `Vs{1}` and `Ws{1}` each take one
    // type, so the tuple's `str` is the second type, where `g` reads an
    // `i64`.
    let generics = "...Vs{1}, ...Ws{1}";
    let parameters = |middle: &str| {
        format!("g: const fn(f64, i64, bool) -> f64, x: tuple<...Vs, {middle}, ...Ws>")
    };
    expect(
        &shared(false, "", generics, &parameters("str")),
        &[("type/type.mismatch", "g")],
    );
    // GEN-7a.1: even a matching middle type cannot establish the
    // unknown types around it (#1776, #2943).
    let forwarding = |middle: &str| {
        format!("g: const fn(f64, i64, bool, ...{{Us}}) -> f64, x: tuple<...Vs, {middle}, ...Ws>")
    };
    let generics_with_own = "...Vs{1}, ...Ws{1}, ...Us{0:1}";
    expect(
        &shared(false, "", generics_with_own, &forwarding("i64")),
        &[("type/type.mismatch", "g")],
    );
    expect(
        &shared(false, "", generics_with_own, &forwarding("str")),
        &[("type/type.mismatch", "g")],
    );
    // The function first binds the pack, and the tuple is held to it once.
    expect(
        &shared(true, "", generics, &parameters("str")),
        &[("type/type.mismatch", "x")],
    );
    let checked = check(&[("m.hgl", &shared(false, "", generics, &parameters("str")))]);
    assert!(
        checked.findings[0]
            .message
            .contains("with `str` at index 1"),
        "{}",
        checked.report
    );
    // A pack of several widths after it leaves `str` a position from the
    // start, and one before it a position from the end.
    for (generics, middle) in [
        ("...Vs{1}, ...Ws{0:2}", "str"),
        ("...Vs{0:2}, ...Ws{1}", "str"),
    ] {
        expect(
            &shared(false, "", generics, &parameters(middle)),
            &[("type/type.mismatch", "g")],
        );
    }
    expect(
        &shared(
            false,
            "",
            "...Vs{0:2}, ...Ws{1}, ...Us{0:1}",
            "g: const fn(f64, str, ...{Us}) -> f64, x: tuple<...Vs, str, ...Ws>",
        ),
        &[("type/type.mismatch", "g")],
    );
}

#[test]
fn an_empty_pack_in_a_nested_tuple_takes_no_place() {
    // GEN-10, FN-17 (#1771): `Vs{0}` supplies no type, so
    // `tuple<...Vs, f64>` is `tuple<f64>`, in the tuple or in the function's
    // input, in either order.
    for first in [true, false] {
        accepts(&shared(
            first,
            "",
            "...Vs{0}",
            "g: const fn(x: tuple<f64>) -> f64, x: tuple<tuple<...Vs, f64>>",
        ));
        accepts(&shared(
            first,
            "",
            "...Vs{0}",
            "g: const fn(x: tuple<...Vs, f64>) -> f64, x: tuple<tuple<f64>>",
        ));
    }
    // A type that differs, or a pack that takes a type, still rejects.
    for generics_and_tuple in [("...Vs{0}", "i64"), ("...Vs{1}", "f64")] {
        let (generics, inner) = generics_and_tuple;
        expect(
            &shared(
                false,
                "",
                generics,
                &format!("g: const fn(x: tuple<{inner}>) -> f64, x: tuple<tuple<...Vs, f64>>"),
            ),
            &[("type/type.mismatch", "g")],
        );
    }
}

#[test]
fn a_forwarded_tuple_of_one_width_is_held_to_the_function_types_bound() {
    // GEN-10c.2 (#1774): `Vs{2}` settles a width of two with its types
    // unknown, and `g` forwards a pack, so the width is held to the
    // function type's bound once, in either order.
    let parameters = "g: const fn(...{Vs}) -> f64, x: tuple<...Vs>";
    for first in [true, false] {
        for template in ["{3}", "{1}"] {
            let rejected = findings(&shared(first, template, "...Vs{2}", parameters));
            assert_eq!(
                rejected,
                vec![("type/pack.cardinality".to_string(), rejected[0].1.clone())],
                "{first} {template}"
            );
        }
        for template in ["{2}", ""] {
            accepts(&shared(first, template, "...Vs{2}", parameters));
        }
    }
    // A width far past the bound is counted, not listed.
    let wide = findings(&shared(false, "{3}", "...Vs{200000000}", parameters));
    assert!(
        wide.iter().any(|(code, _)| code == "type/pack.cardinality"),
        "{wide:?}"
    );
}

/// A callee `sample` over the pack `Ps` with the parameters written, and a
/// `probe` with its own generics and parameters that calls it.
fn probe_of(
    requires: &str,
    sample: &str,
    generics: &str,
    parameters: &str,
    arguments: &str,
) -> String {
    format!(
        "module m\nconst fn sample<R, ...Ps>({sample}) -> bool{requires} => true\nconst fn probe<{generics}>({parameters}) -> bool => sample({arguments})\n"
    )
}

#[test]
fn a_nested_empty_pack_takes_no_place_in_what_a_function_settles() {
    // GEN-10, FN-17 (#1771): the types a leading function settles, a
    // tuple's or function's that binds the pack whole, and a later tuple
    // that binds it all read `tuple<...Vs, f64>` as `tuple<f64>` for
    // `Vs{0}`.
    // A leading function settles the first type; `h` is held to the pack.
    accepts(&probe_of(
        "",
        "f: const fn(...{Ps}) -> R, xs: tuple<...Ps>, h: const fn(...{Ps}) -> R",
        "...Vs{0}, ...Us{0}",
        "g: const fn(x: tuple<...Vs, f64>, i64, ...{Us}) -> f64, x: tuple<tuple<f64>, i64>, h: const fn(x: tuple<f64>, y: i64) -> f64",
        "g, x, h",
    ));
    // A function first types the tuple literal beside it.
    accepts(&probe_of(
        "",
        "f: const fn(...{Ps}) -> R, xs: tuple<...Ps>",
        "...Vs{0}",
        "g: const fn(x: tuple<...Vs, f64>) -> f64",
        "g, ((2,),)",
    ));
    // A later tuple that binds the pack whole.
    accepts(&probe_of(
        "",
        "xs: tuple<...Ps>, ys: tuple<...Ps>, f: const fn(...{Ps}) -> R",
        "...Vs{0}",
        "b: tuple<tuple<...Vs, list<i64>>>, g: const fn(x: tuple<list<i64>>) -> f64",
        "(([],),), b, g",
    ));
    // The pack read in a requirement is the tuple without the empty pack.
    let requires = " requires any k in arg_keys(Ps) { Ps[k] == tuple<f64> }";
    for first in [true, false] {
        let (sample, arguments) = if first {
            ("f: const fn(...{Ps}) -> R, xs: tuple<...Ps>", "g, x")
        } else {
            ("xs: tuple<...Ps>, f: const fn(...{Ps}) -> R", "x, g")
        };
        accepts(&probe_of(
            requires,
            sample,
            "...Vs{0}",
            "g: const fn(x: tuple<...Vs, f64>) -> f64, x: tuple<tuple<f64>>",
            arguments,
        ));
    }
}

#[test]
fn a_tuple_keeps_the_names_of_a_function_that_matches_it_past_an_empty_pack() {
    // GEN-10, FN-17 (#1771): the function's input `x` names the pack's
    // type once its empty pack is left out; another name does not match.
    let requires = " requires any k in arg_keys(Ps) { k == \"x\" }";
    let program = |name: &str| {
        probe_of(
            requires,
            "xs: tuple<...Ps>, f: const fn(...{Ps}) -> R",
            "...Vs{0}",
            &format!("g: const fn({name}: tuple<...Vs, f64>) -> f64, x: tuple<tuple<f64>>"),
            "x, g",
        )
    };
    accepts(&program("x"));
    rejects(&program("y"), "constraint/requires.unmet");
}

#[test]
fn a_position_past_the_last_a_pack_can_count_is_not_settled() {
    // GEN-10: widths that sum past `u64` settle no position, and the
    // comparison does not overflow counting one.
    for tuple in [
        "tuple<...Vs, ...Vs, ...Vs, str>",
        "tuple<str, ...Vs, ...Vs, ...Vs>",
        "tuple<...Vs, str>",
    ] {
        for first in [true, false] {
            let program = shared(
                first,
                "",
                "...Us, ...Vs{9223372036854775807}",
                &format!("g: const fn(...{{Us}}) -> f64, x: {tuple}"),
            );
            // The program is read to its end; the findings are not the point.
            findings(&program);
        }
    }
}

#[test]
fn a_type_after_a_pack_of_one_width_is_told_once() {
    // GEN-10: where the length is settled, the type the end names is not
    // told again as one between packs.
    let program = shared(
        false,
        "",
        "...Vs{1}",
        "g: const fn(f64, i64) -> f64, x: tuple<...Vs, str>",
    );
    let checked = check(&[("m.hgl", &program)]);
    let message = &checked.findings[0].message;
    assert!(message.contains("ending in `str`"), "{}", checked.report);
    assert!(!message.contains("at index 1"), "{}", checked.report);
}

#[test]
fn the_width_the_sources_settle_together_is_held_to_the_template_bound() {
    // GEN-2, GEN-10c.2, ERR-9 (#1774): a forwarded tuple of several widths
    // and a forwarding function admit one width between them, `2`, which
    // the template's `{3}` rejects at the function, in either order.
    for (generics, parameters) in [
        (
            "...Us{2}, ...Vs{0:4}",
            "g: const fn(...{Us}) -> f64, x: tuple<...Vs>",
        ),
        (
            "...Us{0:2}, ...Vs{2:4}",
            "g: const fn(...{Us}) -> f64, x: tuple<...Vs>",
        ),
        // A forwarded pack that must be empty leaves two written types.
        (
            "...Us{0}, ...Vs{0:4}",
            "g: const fn(i64, str, ...{Us}) -> f64, x: tuple<...Vs>",
        ),
    ] {
        for first in [true, false] {
            let program = shared(first, "{3}", generics, parameters);
            let found = findings(&program);
            assert!(
                found
                    .iter()
                    .any(|(code, _)| code == "type/pack.cardinality"),
                "{first} {generics}: {found:?}\n{program}"
            );
            // GEN-7a.1: agreeing on a width still leaves unrelated packs.
            if !parameters.contains("i64, str") {
                expect(
                    &shared(first, "{2}", generics, parameters),
                    &[("type/type.mismatch", if first { "x" } else { "g" })],
                );
            }
        }
    }
}

#[test]
fn a_tuple_that_disagrees_gives_no_width_to_the_template_bound() {
    // GEN-10c.2, GEN-17 (#1774): `x` reports against `g` at `x`; the width
    // is the function's, held to the template bound once, never `x`'s.
    let sample = "f: const fn(...{Ps}{3}) -> R, xs: tuple<...Ps>";
    let call =
        |generics: &str, parameters: &str| probe_of("", sample, generics, parameters, "g, x");
    // The function's width, 3, meets the bound; only the tuple disagrees.
    for (generics, parameters) in [
        (
            "...Us{3}, ...Vs{4}",
            "g: const fn(...{Us}) -> f64, x: tuple<...Vs>",
        ),
        (
            "...Us{0}, ...Vs{4}",
            "g: const fn(i64, i64, i64, ...{Us}) -> f64, x: tuple<...Vs>",
        ),
    ] {
        let found = findings(&call(generics, parameters));
        assert!(
            found.contains(&("type/type.mismatch".to_string(), "x".to_string())),
            "{generics}: {found:?}"
        );
        assert!(
            !found
                .iter()
                .any(|(code, _)| code == "type/pack.cardinality"),
            "{generics}: {found:?}"
        );
    }
    // The function's width, 2, misses the bound, whatever the tuple says.
    let found = findings(&call(
        "...Us{2}, ...Vs{3}",
        "g: const fn(...{Us}) -> f64, x: tuple<...Vs>",
    ));
    assert!(
        found
            .iter()
            .any(|(code, _)| code == "type/pack.cardinality"),
        "{found:?}"
    );
}

#[test]
fn a_value_pack_after_a_function_that_binds_it_has_as_many_values() {
    // FN-8, GEN-10, GEN-17 (#1785): `ints` binds `Ps` to two types with
    // no tuple beside it, so `values` takes exactly two, through a
    // function or an operator's candidate.
    let ints = "module m\nconst fn ints(a: i64, b: i64) -> bool => true\n";
    let function = |values: &str| {
        format!(
            "{ints}const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool => true\nexport const fn probe() -> bool => sample(ints{values})\n"
        )
    };
    let operator = |values: &str| {
        format!(
            "{ints}operator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool\nimpl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool => true\nexport const fn probe() -> bool => sample(ints{values})\n"
        )
    };
    for (values, primary) in [("", ")"), (", 1", ")"), (", 1, 2, 3", "3")] {
        assert_eq!(
            sole_finding(&function(values)),
            ("type/pack.cardinality".to_string(), primary.to_string()),
            "{values}"
        );
        rejects(&operator(values), "operator/operator.no_candidate");
    }
    accepts(&function(", 1, 2"));
    accepts(&operator(", 1, 2"));
    // GEN-7a.1: the first value needs a type the callback cannot prove.
    expect(
        &format!(
            "{ints}const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => sample(g, 1, 2)\n"
        ),
        &[("type/type.mismatch", "1")],
    );
}

#[test]
fn two_functions_that_reflect_one_pack_with_no_tuple_are_held_to_each_other() {
    // GEN-2, GEN-17, FN-17 (#1784): the first function binds `Ps`, and the
    // second is held to it at its own argument, in either order.
    let functions = "module m\nconst fn ints(a: i64, b: i64) -> bool => true\nconst fn strs(a: str, b: str) -> bool => true\n";
    let function = |arguments: &str| {
        format!(
            "{functions}const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true\nexport const fn probe() -> bool => sample({arguments})\n"
        )
    };
    let operator = |arguments: &str| {
        format!(
            "{functions}operator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\nimpl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true\nexport const fn probe() -> bool => sample({arguments})\n"
        )
    };
    for (arguments, primary) in [
        ("ints, strs", "strs"),
        ("strs, ints", "ints"),
        (
            "ints, fn(a: str, b: i64) => true",
            "fn(a: str, b: i64) => true",
        ),
    ] {
        assert_eq!(
            sole_finding(&function(arguments)),
            ("type/type.mismatch".to_string(), primary.to_string()),
            "{arguments}"
        );
    }
    for arguments in ["ints, strs", "strs, ints"] {
        rejects(&operator(arguments), "operator/operator.no_candidate");
    }
    accepts(&function("ints, ints"));
    accepts(&operator("ints, ints"));
    // GEN-7a.1: the same unknown sequence is valid in both positions.
    for arguments in ["g, ints", "ints, g", "g, g"] {
        let forwarded = format!(
            "{functions}const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => sample({arguments})\n"
        );
        if arguments == "g, g" {
            accepts(&forwarded);
        } else {
            expect(
                &forwarded,
                &[("type/type.mismatch", arguments.split_once(", ").unwrap().1)],
            );
        }
    }
}

#[test]
fn an_operator_callback_can_forward_the_same_pack() {
    // GEN-7a.1, GEN-17: only the same forwarded pack proves the
    // callback inputs. Neither integers nor another callback can.
    let program = |arguments: &str| {
        format!(
            "module m\nconst fn ints(a: i64, b: i64) -> bool => true\noperator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\nimpl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true\noperator many<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool\nimpl const fn many<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => {arguments}\n"
        )
    };
    for arguments in [
        "sample(g, ints)",
        "sample(ints, g)",
        "sample(g, g)",
        "many(g, 1, 2)",
    ] {
        if arguments == "sample(g, g)" {
            accepts(&program(arguments));
        } else {
            rejects(&program(arguments), "operator/operator.no_candidate");
        }
    }
    // GEN-7e (#5283): a call that makes the instance is accepted too.
    accepts(&format!(
        "{}export const fn call() -> bool => probe(ints)\n",
        program("sample(g, g)")
    ));
}

/// `osam` as an operator over `inputs`, with a `wrapper` of it and a call
/// of the wrapper, which makes its instance. `kind` is `const fn` or `fn`.
fn forwarding_wrapper(kind: &str, inputs: &str, wrapper: &str, call: &str) -> String {
    let implementation = if kind == "fn" {
        "fn osam<...Ps>(INPUTS) -> f64 => f(...xs)"
    } else {
        "const fn osam<...Ps>(INPUTS) -> f64 => 1.0"
    };
    let implementation = implementation.replace("INPUTS", inputs);
    format!(
        "module m\noperator osam<...Ps>({inputs}) -> f64\nimpl {implementation}\n{kind} orel{wrapper}\n{call}\n"
    )
}

#[test]
fn an_instance_forwards_its_callback_and_its_arguments_to_an_operator() {
    // GEN-7e, GEN-17 (#5283): each instance selects as the same call
    // written with its types does. Its values have concrete types, and the
    // pack of its callback is the one that the instance gives.
    let one = "export const fn call() -> f64 => orel(fn(a: i64) -> f64 => 1.0, 5)";
    let tuple = "export const fn call() -> f64 => orel(fn(a: i64) -> f64 => 1.0, (5,))";
    let scaled = "export const fn call() -> f64 => orel(fn(s: f64, a: i64) -> f64 => s, 5)";
    let values = "f: const fn(...{Ps}) -> f64, xs: ...Ps";
    let whole = "f: const fn(...{Ps}) -> f64, xs: tuple<...Ps>";
    let first = "xs: tuple<...Ps>, f: const fn(...{Ps}) -> f64";
    let mut sources = Vec::new();
    for (inputs, wrapper, call) in [
        (
            values,
            "<...Us>(g: const fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, ...rest)",
            one,
        ),
        (
            values,
            "<...Us>(g: const fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, ...rest)",
            "export const fn call() -> f64 => orel(fn(a: i64, b: str) -> f64 => 1.0, 5, \"x\")",
        ),
        (
            values,
            "<...Us>(g: const fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, ...rest)",
            "export const fn call() -> f64 => orel(fn() -> f64 => 1.0)",
        ),
        (
            whole,
            "<...Us>(g: const fn(...{Us}) -> f64, rest: tuple<...Us>) -> f64 => osam(g, rest)",
            tuple,
        ),
        (
            first,
            "<...Us>(g: const fn(...{Us}) -> f64, rest: tuple<...Us>) -> f64 => osam(rest, g)",
            tuple,
        ),
        (
            values,
            "<...Us>(g: const fn(f64, ...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, 2.0, ...rest)",
            scaled,
        ),
        (
            values,
            "<...Us{1}>(g: const fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, rest[0])",
            one,
        ),
        (
            whole,
            "<...Us{1}>(g: const fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, (rest[0],))",
            one,
        ),
        (
            values,
            "<...Us{1}>(g: const fn(...{Us}) -> f64, rest: tuple<...Us>) -> f64 => osam(g, rest[0])",
            tuple,
        ),
        (
            whole,
            "<...Us{1}>(g: const fn(...{Us}) -> f64, rest: tuple<...Us>) -> f64 => osam(g, (rest[0],))",
            tuple,
        ),
        (
            whole,
            "<...Us>(g: const fn(...{Us}) -> f64, rest: tuple<...Us>) -> f64\n    requires tuple<...Us> == tuple<i64> => osam(g, rest)",
            tuple,
        ),
    ] {
        sources.push(forwarding_wrapper("const fn", inputs, wrapper, call));
    }
    accepts_each(&sources);
}

#[test]
fn an_entry_of_a_value_pack_proves_only_its_own_position() {
    // GEN-7a.1, GEN-17a (#5283): `rest[1]` is the second input of `g`, so it
    // proves nothing of the first, at a function and at an operator.
    let signature = "many<...Ps>(f: const fn(...{Ps}) -> bool, xs: ...Ps) -> bool";
    let relay = "const fn relay<...Us{2}>(g: const fn(...{Us}) -> bool, rest: ...Us) -> bool => many(g, rest[0], rest[1])\n";
    let swapped = relay.replace("rest[0], rest[1]", "rest[1], rest[0]");
    let function = format!("module m\nconst fn {signature} => true\n");
    let operator = format!("module m\noperator {signature}\nimpl const fn {signature} => true\n");
    accepts_each(&[format!("{function}{relay}"), format!("{operator}{relay}")]);
    rejects(&format!("{function}{swapped}"), "type/type.mismatch");
    rejects(
        &format!("{operator}{swapped}"),
        "operator/operator.no_candidate",
    );
    // A tuple rebuilt from the entries is held to the same.
    let tuple = |source: &str| {
        source
            .replace("xs: ...Ps", "xs: tuple<...Ps>")
            .replace("g, rest[0], rest[1]", "g, (rest[0], rest[1])")
            .replace("g, rest[1], rest[0]", "g, (rest[1], rest[0])")
    };
    accepts_each(&[
        tuple(&format!("{function}{relay}")),
        tuple(&format!("{operator}{relay}")),
    ]);
    rejects(
        &tuple(&format!("{function}{swapped}")),
        "type/type.mismatch",
    );
    rejects(
        &tuple(&format!("{operator}{swapped}")),
        "operator/operator.no_candidate",
    );
}

#[test]
fn an_instance_forwards_unnamed_callback_inputs_to_an_operator() {
    // GEN-17, GEN-7e (#5283): `h` names no input, so each is known by its
    // position. None is lost where `orel` leaves one before its own pack.
    accepts(&forwarding_wrapper(
        "const fn",
        "f: const fn(...{Ps}) -> f64, xs: ...Ps",
        "<...Us>(g: const fn(f64, ...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, 2.0, ...rest)",
        "const fn middle(h: const fn(f64, i64) -> f64) -> f64 => orel(h, 5)\nexport const fn call() -> f64 => middle(fn(s: f64, a: i64) -> f64 => s)",
    ));
}

#[test]
fn a_temporal_instance_forwards_its_callback_and_its_arguments_to_an_operator() {
    // GEN-7e, GEN-17 (#5283): the same for `fn`s, whose body reads the spread.
    accepts_each(
        &[
            "<...Us>(g: fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, ...rest)",
            "<...Us{1}>(g: fn(...{Us}) -> f64, rest: ...Us) -> f64 => osam(g, rest[0])",
        ]
        .map(|wrapper| {
            forwarding_wrapper(
                "fn",
                "f: fn(...{Ps}) -> f64, xs: ...Ps",
                wrapper,
                "fn same(a: f64) -> f64 => a\nexport fn call(x: f64) -> f64 => orel(same, x)",
            )
        }),
    );
}

#[test]
fn an_instance_gives_an_operator_the_keys_of_its_callback() {
    // GEN-7e, GEN-17a (#5283): the candidate asks for the name that only
    // the instance's callback gives.
    let program = |name: &str| {
        format!(
            "module m\noperator osam<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: ...Ps) -> bool\nimpl const fn osam<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: ...Ps) -> bool\n    requires \"a\" in arg_keys(Ps) => true\nconst fn orel<...Us>(g: const fn(...{{Us}}) -> f64, rest: ...Us) -> bool\n    requires \"a\" in arg_keys(Us) => osam(g, ...rest)\nexport const fn call() -> bool => orel(fn({name}: i64) -> f64 => 1.0, 5)\n"
        )
    };
    accepts(&program("a"));
    rejects(&program("b"), "constraint/requires.unmet");
}

#[test]
fn a_function_call_beside_an_operator_call_is_checked_in_the_instance() {
    // GEN-7e, GEN-7a.1 (#5283): the operator's spread has the instance read
    // the whole body again, the calls of plain functions in it included.
    let program = |call: &str| {
        format!(
            "module m\noperator osam<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: ...Ps) -> bool\nimpl const fn osam<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: ...Ps) -> bool => true\nconst fn listed<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: ...Ps) -> bool => true\nconst fn whole<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: tuple<...Ps>) -> bool => true\nconst fn orel<...Us{{1}}>(g: const fn(...{{Us}}) -> f64, pair: tuple<...Us>, rest: ...Us) -> bool => osam(g, ...rest) && {call}\nexport const fn call() -> bool => orel(fn(a: i64) -> f64 => 1.0, (5,), 5)\n"
        )
    };
    accepts_each(
        &[
            "listed(g, rest[0])",
            "listed(g, pair[0])",
            "listed(g, ...rest)",
            "whole(g, pair)",
            "whole(g, (pair[0],))",
            "whole(g, (rest[0],))",
        ]
        .map(program),
    );
}

#[test]
fn an_operator_pack_keeps_the_keys_of_the_first_callback() {
    // GEN-2, GEN-17a (#1910 r1): `first` binds `Ps` with its keys; `second`
    // agrees in its types and gives the pack none of its names.
    let program = |arguments: &str| {
        format!(
            "module m\nconst fn first(a: i64, b: i64) -> bool => true\nconst fn second(x: i64, y: i64) -> bool => true\noperator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\nimpl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\n    requires \"a\" in arg_keys(Ps) => true\nexport const fn probe() -> bool => sample({arguments})\n"
        )
    };
    accepts(&program("first, second"));
    rejects(&program("second, first"), "operator/operator.no_candidate");
}

#[test]
fn an_operator_callback_is_held_to_the_types_and_bounds_the_first_settles() {
    // GEN-2, GEN-7 (#1910 r1): the enclosing `T` is not `i64`, through a
    // function or an operator.
    let header = "module m\nconst fn ints(a: i64, b: i64) -> bool => true\n";
    let both = "f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool";
    let generic = "export const fn probe<T>(g: const fn(a: T, b: T) -> bool) -> bool";
    rejects(
        &format!(
            "{header}operator sample<...Ps>({both}) -> bool\nimpl const fn sample<...Ps>({both}) -> bool => true\n{generic} => sample(ints, g)\n"
        ),
        "operator/operator.no_candidate",
    );
    rejects(
        &format!(
            "{header}const fn sample<...Ps>({both}) -> bool => true\n{generic} => sample(ints, g)\n"
        ),
        "type/type.mismatch",
    );
    // GEN-10: a forwarding `g` is held to `f`'s own bound once `ints`
    // settles the width, as a function's argument and as an operator's;
    // a count short of it is held where the call closes.
    let bounded = |bound: &str| {
        let both =
            format!("f: const fn(...{{Ps}}{{{bound}}}) -> bool, h: const fn(...{{Ps}}) -> bool");
        let forwarding = "export const fn probe<...Us>(g: const fn(...{Us}) -> bool) -> bool";
        (
            format!(
                "{header}const fn sample<...Ps>({both}) -> bool => true\n{forwarding} requires tuple<...Us> == tuple<i64, i64> => sample(g, ints)\n"
            ),
            format!(
                "{header}operator sample<...Ps>({both}) -> bool\nimpl const fn sample<...Ps>({both}) -> bool => true\n{forwarding} requires tuple<...Us> == tuple<i64, i64> => sample(g, ints)\n"
            ),
        )
    };
    let (function, operator) = bounded("3:*");
    assert_eq!(
        sole_finding(&function),
        ("type/pack.cardinality".to_string(), ")".to_string())
    );
    rejects(&operator, "operator/operator.no_candidate");
    let (function, operator) = bounded("2:*");
    accepts(&function);
    accepts(&operator);
}

#[test]
fn an_unread_generic_callback_is_not_counted_before_the_candidate_reads_it() {
    // FN-17, GEN-17 (#1910 r1): `typed`'s `T` is fixed by the candidate's
    // result; until then it reflects nothing that holds the values.
    accepts(
        "module m\nconst fn typed<T>(a: T, b: T) -> T => a\nconst fn ints(a: i64, b: i64) -> i64 => a\noperator apply<R, ...Ps>(f: const fn(...{Ps}) -> R, values: ...Ps) -> R\nimpl const fn apply<...Ps>(f: const fn(...{Ps}) -> i64, values: ...Ps) -> i64 => 1\noperator pair<R, ...Ps>(f: const fn(...{Ps}) -> R, h: const fn(...{Ps}) -> R) -> R\nimpl const fn pair<...Ps>(f: const fn(...{Ps}) -> i64, h: const fn(...{Ps}) -> i64) -> i64 => 1\nexport const fn p() -> i64 => apply(typed, 1, 2)\nexport const fn q() -> i64 => pair(ints, typed)\nexport const fn r() -> i64 => pair(typed, ints)\n",
    );
}

#[test]
fn a_reflected_pack_keeps_its_keys_beside_a_named_pack_of_values() {
    // GEN-2, GEN-17 (#1910 r7): `first` binds `Ks` with its names `a`, `b`;
    // the written `size`, `side` give it none.
    let program = |arguments: &str| {
        format!(
            "module m\nconst fn first(a: i64, b: i64) -> bool => true\noperator sample<...Ks>(f: const fn(...{{Ks}}) -> bool, kwargs: ...{{Ks}}) -> bool\nimpl const fn sample<...Ks>(f: const fn(...{{Ks}}) -> bool, kwargs: ...{{Ks}}) -> bool\n    requires \"a\" in arg_keys(Ks) => true\nexport const fn probe() -> bool => sample({arguments})\n"
        )
    };
    accepts(&program("first, size: 1, side: 2"));
    // FN-8b, EXPR-2 (#5320): the names that are the callback's place their
    // arguments, and one that is not its own beside them has no place.
    accepts(&program("first, b: 1, a: 2"));
    rejects(
        &program("first, size: 1, b: 2"),
        "operator/operator.no_candidate",
    );
    let function = "module m\nconst fn first(a: i64, b: i64) -> bool => true\nconst fn sample<...Ks>(f: const fn(...{Ks}) -> bool, kwargs: ...{Ks}) -> bool\n    requires \"a\" in arg_keys(Ks) => true\nexport const fn probe() -> bool => sample(first, size: 1, side: 2)\n";
    accepts(function);
}

#[test]
fn a_forwarding_callback_is_held_to_its_bounds_by_the_values_that_settle_the_width() {
    // GEN-10 (#1910 r7): `many(g, 1, 2)` gives `Ps` two types, so a bound
    // of `{3:*}` or `{1:1}` on `f` cannot hold.
    let header = "module m\n";
    let forwarding = "export const fn probe<...Us>(g: const fn(...{Us}) -> bool) -> bool";
    for (bound, accepted) in [("2:*", true), ("3:*", false), ("1:1", false), ("2:2", true)] {
        let signature =
            format!("<...Ps>(f: const fn(...{{Ps}}{{{bound}}}) -> bool, values: ...Ps) -> bool");
        let operator = format!(
            "{header}operator many{signature}\nimpl const fn many{signature} => true\n{forwarding} requires tuple<...Us> == tuple<i64, i64> => many(g, 1, 2)\n"
        );
        if accepted {
            accepts(&operator);
        } else {
            rejects(&operator, "operator/operator.no_candidate");
        }
    }
}

#[test]
fn callbacks_that_only_forward_leave_the_pack_to_the_enclosing_one() {
    // GEN-17 (#1910 r7, r17): `sample(g, g)` settles nothing, so `Ps` is
    // `Us`, not an empty pack and not an unknown one: the result is
    // `tuple<...Us>`, and no other type stands for it.
    let program = |result: &str| {
        format!(
            "module m\noperator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> tuple<...Ps>\nnative impl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> tuple<...Ps>\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> {result} => sample(g, g)\n"
        )
    };
    accepts(&program("tuple<...Us>"));
    rejects(&program("str"), "operator/operator.no_candidate");
    rejects(&program("tuple<str>"), "operator/operator.no_candidate");
    // The candidate whose result is the expansion is no tie with one that
    // is not (GEN-5).
    accepts(
        "module m\noperator sample<R, T, ...Ps>(x: T, f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool) -> R\nnative impl const fn sample<T, ...Ps>(x: T, f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool) -> tuple<...Ps>\nimpl const fn sample<T, ...Ps>(x: T, f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool) -> list<T> => [x]\nexport const fn probe<...Us>(g: const fn(...{Us}) -> bool) -> list<i64> => sample(1, g, g)\n",
    );
}

#[test]
fn a_forwarding_callbacks_bound_is_reported_once() {
    // GEN-10 (#1910 r7): one report where the pack's width breaks `f`'s bound.
    let program = "module m\nconst fn ints(a: i64, b: i64) -> bool => true\nconst fn sample<...Ps>(f: const fn(...{Ps}{3:*}) -> bool, h: const fn(...{Ps}) -> bool) -> bool => true\nexport const fn probe<...Us>(g: const fn(...{Us}) -> bool) -> bool requires tuple<...Us> == tuple<i64, i64> => sample(g, ints)\n";
    sole_finding(program);
}

#[test]
fn a_requires_over_a_forwarded_pack_still_tests_its_other_guards() {
    // GEN-17, GEN-3 (#1910 r7 round 3): `sample(x, g, g)` leaves `Ps` to the
    // caller's pack, so the pack's own guard waits; `T == i64` and the
    // options are still tested, and a pack guard no longer stands for them.
    let program = |call: &str| {
        format!(
            "module m\noperator sample<T, ...Ps>(x: T, f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\nimpl const fn sample<T, ...Ps>(x: T, f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\n    requires T == i64 && \"a\" in arg_keys(Ps) => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => {call}\n"
        )
    };
    rejects(
        &program("sample(true, g, g)"),
        "operator/operator.no_candidate",
    );
    // Candidates that differ by an option: `mode == 1` fails whatever the
    // pack is, so the other one is the only candidate, not a tie.
    let candidate = |mode: i64, guard: &str| {
        format!(
            "impl const fn sample<const mode: i64 = 0, ...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\n    requires mode == {mode}{guard} => true\n"
        )
    };
    let source = format!(
        "module m\noperator sample<const mode: i64 = 0, ...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\n{}{}export const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => sample(g, g, mode: 2)\n",
        candidate(1, " && \"a\" in arg_keys(Ps)"),
        candidate(2, "")
    );
    accepts(&source);
}

#[test]
fn an_operator_call_over_a_forwarded_pack_is_selected_at_the_instance() {
    // GEN-3, GEN-7, GEN-17 (#1910 Carbon final): `sample(1, g, g)` is held
    // to what the body states, not dropped as unread: the candidate's
    // `"a" in arg_keys(Ps)` reads the caller's pack, which `probe` does not
    // settle, so the call is no candidate, whatever `probe` returns.
    let program = |result: &str| {
        format!(
            "module m\noperator sample<T, ...Ps>(x: T, f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\nimpl const fn sample<T, ...Ps>(x: T, f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\n    requires \"a\" in arg_keys(Ps) => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> {result} => sample(1, g, g)\n"
        )
    };
    rejects(&program("bool"), "operator/operator.no_candidate");
    rejects(&program("str"), "operator/operator.no_candidate");
}

#[test]
fn a_public_requires_is_tested_on_the_pack_the_first_callback_settles() {
    // GEN-3, GEN-4, GEN-17: all three callbacks take two integers.
    // The first callback supplies the keys the requirement tests.
    let program = |call: &str| {
        format!(
            "module m\nconst fn first(a: i64, b: i64) -> bool => true\nconst fn second(x: i64, y: i64) -> bool => true\noperator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\n    requires \"a\" in arg_keys(Ps)\nimpl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64, i64> => {call}\n"
        )
    };
    accepts(&program("sample(first, g)"));
    // GEN-17a: the first callback keeps the caller's key evidence
    // when the equality settles all the types without a tuple argument.
    let named =
        program("sample(g, first)").replace("=> sample", r#"&& "a" in arg_keys(Us) => sample"#);
    accepts(&named);
    rejects(
        &named.replace("sample(g, first)", "sample(second, g)"),
        "operator/operator.no_candidate",
    );
    // GEN-17a: the equality states types but gives the first callback no names.
    rejects(
        &program("sample(g, first)"),
        "operator/operator.no_candidate",
    );
    expect(
        &program("sample(second, g)"),
        &[("operator/operator.no_candidate", "sample")],
    );
}

#[test]
fn a_positional_and_a_named_slot_of_one_pack_are_each_held_to_its_width() {
    // FN-8, GEN-10 (#1910 r7): `Ps` has two types, so each slot that is
    // given arguments is given two, not two between them.
    let program = |call: &str, operator: bool| {
        let signature =
            "<...Ps>(f: const fn(...{Ps}) -> bool, items: ...Ps, kwargs: ...{Ps}) -> bool";
        let declared = if operator {
            format!("operator sample2{signature}\nimpl const fn sample2{signature} => true\n")
        } else {
            format!("const fn sample2{signature} => true\n")
        };
        format!(
            "module m\nconst fn ints(a: i64, b: i64) -> bool => true\n{declared}export const fn probe() -> bool => {call}\n"
        )
    };
    for operator in [true, false] {
        accepts(&program("sample2(ints, 1, 2, x: 3, y: 4)", operator));
    }
    // One short slot is reported, as a function call does; the operator
    // has no candidate for it.
    rejects(
        &program("sample2(ints, 1, x: 2)", true),
        "operator/operator.no_candidate",
    );
    rejects(
        &program("sample2(ints, 1, 2)", true),
        "operator/operator.no_candidate",
    );
    rejects(
        &program("sample2(ints, 1, x: 2)", false),
        "type/pack.cardinality",
    );
}

#[test]
fn a_forwarding_bound_is_held_to_each_slot_the_values_settle() {
    // FN-8, GEN-10 (#1910 r17): `{2:2}` holds `items` and `kwargs` each to
    // two, whichever is short.
    let signature =
        "<...Ps>(f: const fn(...{Ps}{2:2}) -> bool, items: ...Ps, kwargs: ...{Ps}) -> bool";
    let program = |call: &str| {
        format!(
            "module m\noperator sample2{signature}\nimpl const fn sample2{signature} => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64, i64> => {call}\n"
        )
    };
    accepts(&program("sample2(g, 1, 2, x: 3, y: 4)"));
    rejects(
        &program("sample2(g, 1, 2, x: 3)"),
        "operator/operator.no_candidate",
    );
    rejects(
        &program("sample2(g, 1, x: 3, y: 4)"),
        "operator/operator.no_candidate",
    );
}

#[test]
fn the_first_callback_settles_its_pack_without_an_empty_splice() {
    // GEN-10, GEN-17 (#1910 r17): `g` reflects `tuple<...Vs, f64>` with
    // `Vs` empty, which is `tuple<f64>`; the pack the call settles is that.
    accepts(
        "module m\nconst fn sample<R, ...Ps>(f: const fn(...{Ps}) -> R, h: const fn(...{Ps}) -> R) -> bool\n    requires any k in arg_keys(Ps) { Ps[k] == tuple<f64> } => true\nexport const fn probe<...Vs{0}>(g: const fn(x: tuple<...Vs, f64>) -> f64, h: const fn(x: tuple<f64>) -> f64) -> bool => sample(g, h)\n",
    );
}

#[test]
fn a_public_requires_is_tested_with_the_stated_pack() {
    // GEN-3, GEN-10, GEN-17: the caller states both integer inputs.
    // Values must fit the pack checked by the public requirement.
    let program = |call: &str| {
        format!(
            "module m\noperator many<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool\n    requires each T in types(Ps) {{ T == i64 }}\nimpl const fn many<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool => true\nexport const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64, i64> => {call}\n"
        )
    };
    accepts(&program("many(g, 1, 2)"));
    expect(
        &program("many(g, \"bad\", \"worse\")"),
        &[("operator/operator.no_candidate", "many")],
    );
}

#[test]
fn a_candidate_that_takes_its_own_types_is_held_to_the_public_shared_pack() {
    // GEN-4, GEN-10, GEN-17 (#1910 r17): the operator says its callbacks
    // share `Ps`, so a candidate that takes other types for each rejects where
    // it is declared (GEN-6b.1). One whose own pack can be any width is no
    // candidate for values of another width.
    let header = "module m\nconst fn ints(a: i64, b: i64) -> bool => true\nconst fn strs(a: str, b: str) -> bool => true\n";
    let callbacks = format!(
        "{header}operator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool\nimpl const fn sample(f: const fn(a: i64, b: i64) -> bool, h: const fn(a: str, b: str) -> bool) -> bool => true\nexport const fn probe() -> bool => sample(ints, strs)\n"
    );
    rejects(&callbacks, "operator/impl.parameter");
    let values = format!(
        "{header}operator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool\nimpl const fn sample(f: const fn(a: i64, b: i64) -> bool, values: ...i64) -> bool => true\nexport const fn probe() -> bool => sample(ints, 1)\n"
    );
    rejects(&values, "operator/operator.no_candidate");
}

const PAIRS: &str = "module m
const fn ints(a: i64, b: i64) -> bool => true
const fn strs(a: str, b: str) -> bool => true
";

#[test]
fn forwarding_callbacks_share_their_fixed_inputs_and_tail_bounds() {
    // GEN-2, GEN-10, GEN-17, FN-17 (#1960): the reflected suffix starts
    // with the fixed inputs and ends with the caller's bounded pack.
    let signature =
        "sample<...Ps>(f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool) -> bool";
    let cases = [
        ("wrong_type", "", "a: str, ", "ints", false),
        ("one_fixed", "", "a: i64, ", "ints", false),
        ("too_many", "", "a: i64, b: i64, c: i64, ", "ints", false),
        ("two_fixed", "", "a: i64, b: i64, ", "ints", false),
        ("min_three", "{3:*}", "", "ints", false),
        ("min_two", "{2:*}", "", "ints", false),
        ("empty_strs", "{0}", "a: i64, b: i64, ", "strs", false),
        ("empty_ints", "{0}", "a: i64, b: i64, ", "ints", true),
        ("unlike_prefix", "", "a: i64, ", "g2", false),
        ("like_prefix", "", "a: str, ", "g2", false),
    ];
    for (kind, declaration) in [
        ("function", format!("const fn {signature} => true")),
        (
            "operator",
            format!("operator {signature}\nimpl const fn {signature} => true"),
        ),
    ] {
        let shared = format!("{PAIRS}{declaration}\n");
        for accepted in [true, false] {
            // UNIT-1: one part per probe keeps even identical primaries
            // attributable to the row and argument order that produced them.
            let mut parts = Vec::new();
            for (case, bound, prefix, other, ok) in cases {
                if ok != accepted {
                    continue;
                }
                for (first, later) in [("g", other), (other, "g")] {
                    let name = format!("{kind}_{case}_{first}_{later}");
                    let source = format!(
                        "module m part {name}\n\
                         export const fn probe_{name}<...Us{bound}, ...Vs>(g: const fn({prefix}...{{Us}}) -> bool, g2: const fn(a: str, ...{{Vs}}) -> bool) -> bool => sample({first}, {later})\n"
                    );
                    parts.push((format!("{name}.hgl"), source, later));
                }
            }
            let mut files = vec![("m.hgl", shared.as_str())];
            files.extend(
                parts
                    .iter()
                    .map(|(file, text, _)| (file.as_str(), text.as_str())),
            );
            let checked = check(&files);
            if accepted {
                assert!(!checked.rejected, "{kind}: {}", checked.report);
                continue;
            }
            // check orders findings by file and position. Compare the entire
            // list so a missing or extra diagnostic cannot hide in another row.
            parts.sort_by(|a, b| a.0.cmp(&b.0));
            let expected: Vec<_> = parts
                .iter()
                .map(|(file, _, later)| {
                    if kind == "operator" {
                        (file.as_str(), "operator/operator.no_candidate", "sample")
                    } else {
                        (file.as_str(), "type/type.mismatch", *later)
                    }
                })
                .collect();
            let found: Vec<_> = checked
                .findings
                .iter()
                .map(|finding| {
                    let (file, _) = finding.at.split_once(':').unwrap();
                    (file, finding.code.as_str(), finding.primary.as_str())
                })
                .collect();
            assert_eq!(found, expected, "{kind}: {}", checked.report);
        }
    }
}

#[test]
fn a_tuple_holds_an_operator_callback_to_its_reflection() {
    // GEN-17 (#1955): the tuple gives the width of the reflected pack.
    let signature = "both<...Ps>(f: const fn(...{Ps}{3:*}) -> bool, given: tuple<...Ps>) -> bool";
    let program = |types: &str| {
        format!("module m
operator {signature}
impl const fn {signature} => true
export const fn probe<...Us>(g: const fn(...{{Us}}) -> bool, t: tuple<{types}>) -> bool => both(g, t)\n")
    };
    rejects(&program("i64, i64, i64"), "operator/operator.no_candidate");
    expect(&program("i64, i64"), &[("type/type.mismatch", "t")]);
    let literal =
        |tuple: &str| program("i64, i64").replace("both(g, t)", &format!("both(g, {tuple})"));
    rejects(&literal("(1, 2, 3)"), "operator/operator.no_candidate");
    expect(&literal("(1, 2)"), &[("type/type.mismatch", "(1, 2)")]);
    let tuple_first = |types: &str| {
        program(types)
            .replace(
                "f: const fn(...{Ps}{3:*}) -> bool, given: tuple<...Ps>",
                "given: tuple<...Ps>, f: const fn(...{Ps}{3:*}) -> bool",
            )
            .replace("both(g, t)", "both(t, g)")
    };
    rejects(
        &tuple_first("i64, i64, i64"),
        "operator/operator.no_candidate",
    );
    expect(&tuple_first("i64, i64"), &[("type/type.mismatch", "g")]);
    let fixed = |types: &str| program(types).replace("fn(...{Us})", "fn(a: str, ...{Us})");
    rejects(&fixed("str, i64, i64"), "operator/operator.no_candidate");
    expect(&fixed("i64, i64, i64"), &[("type/type.mismatch", "t")]);
}

#[test]
fn values_hold_a_forwarding_callback_to_its_reflected_width() {
    // FN-8, GEN-10 (#1956): values settle the width of an open reflection.
    let program = |values: &str| {
        format!(
            "module m
const fn many<...Ps>(f: const fn(...{{Ps}}{{3:*}}) -> bool, values: ...Ps) -> bool => true
export const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => many(g, {values})\n"
        )
    };
    expect(&program("1, 2, 3"), &[("type/type.mismatch", "1")]);
    expect(&program("1, 2"), &[("type/pack.cardinality", ")")]);
    let bounded = |values: &str| program(values).replace("{3:*}", "{1:2}");
    expect(&bounded("1, 2"), &[("type/type.mismatch", "1")]);
    expect(&bounded("1, 2, 3"), &[("type/pack.cardinality", "3")]);
}

#[test]
fn values_cannot_prove_the_types_of_an_open_reflection() {
    // GEN-7a.1: the callee's requirement cannot prove the caller's
    // unknown inputs, even when the written values meet that requirement.
    let program = |values: &str| {
        format!(
            "module m
const fn vs<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool
    requires each T in types(Ps) {{ T == i64 }} => true
export const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> bool => vs(g, {values})\n"
        )
    };
    expect(&program("1, 2"), &[("type/type.mismatch", "1")]);
    expect(
        &program("\"bad\", \"worse\""),
        &[("type/type.mismatch", "\"bad\"")],
    );
}

#[test]
fn a_conflicting_reflection_preserves_the_first_result_binding() {
    // GEN-2, GEN-10, GEN-17 (#1962): only the second callback disagrees.
    let program = |second: &str| {
        format!("{PAIRS}native const fn tp<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> tuple<...Ps>
export const fn probe() -> tuple<i64, i64> {{
    let pair = tp(ints, {second})
    return pair
}}\n")
    };
    accepts(&program("ints"));
    expect(&program("strs"), &[("type/type.mismatch", "strs")]);
}

#[test]
fn each_open_callback_constrains_the_leading_values() {
    // GEN-2, GEN-10, GEN-17, FN-17, FN-8: only the second callback
    // has a fixed input. The caller states the remaining types.
    let signature = "many<...Ps>(f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool, values: ...Ps) -> bool";
    for operator in [false, true] {
        let declaration = if operator {
            format!("operator {signature}\nimpl const fn {signature} => true")
        } else {
            format!("const fn {signature} => true")
        };
        let program = |ty: &str, first: &str| {
            format!("module m
{declaration}
export const fn probe<...Us, ...Vs>(g: const fn(...{{Us}}) -> bool, h: const fn(a: {ty}, ...{{Vs}}) -> bool) -> bool requires tuple<...Us> == tuple<{ty}, i64> && tuple<...Vs> == tuple<i64> => many(g, h, {first}, 2)\n")
        };
        accepts(&program("str", "\"yes\""));
        accepts(&program("f64", "1"));
        let mismatch = if operator {
            ("operator/operator.no_candidate", "many")
        } else {
            ("type/type.mismatch", "1")
        };
        expect(&program("str", "1"), &[mismatch]);
    }
}

#[test]
fn a_rejected_callback_cannot_replace_a_binding_or_fit_values() {
    // GEN-2, GEN-10, GEN-17, FN-8 (#1962): a value pack cannot
    // replace the first callback's result types or its named keys.
    let program = |arguments: &str| {
        format!("{PAIRS}native const fn tp<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool, values: ...Ps) -> tuple<...Ps>
    requires \"a\" in arg_keys(Ps)
export const fn probe() -> tuple<i64, i64> {{
    let pair = tp({arguments})
    return pair
}}\n")
    };
    accepts(&program("ints, ints, 1, 2"));
    expect(
        &program("ints, strs, 1, 2"),
        &[("type/type.mismatch", "strs")],
    );
    expect(
        &program("ints, strs"),
        &[
            ("type/type.mismatch", "strs"),
            ("type/pack.cardinality", ")"),
        ],
    );

    // A rejected callback gives no place to the second value.
    let open = |second: &str| {
        format!("{PAIRS}const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool, values: ...Ps) -> bool => true
export const fn probe<...Us>(g: const fn(a: i64, ...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64> => sample(g, {second}, 1, 2)\n")
    };
    accepts(&open("ints"));
    accepts(&open("g"));
    expect(&open("strs"), &[("type/type.mismatch", "strs")]);
}

#[test]
fn the_first_complete_callback_survives_another_disagreeing() {
    // GEN-2, GEN-10, GEN-17 (#1962): an empty tail leaves the
    // two fixed inputs to bind the result.
    let program = |bound: &str, prefix: &str, extra: &str, arguments: &str| {
        format!("{PAIRS}native const fn tp<...Ps>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool{extra}) -> tuple<...Ps>
export const fn probe<...Us{bound}>(g: const fn({prefix}...{{Us}}) -> bool) -> tuple<i64, i64> {{
    let pair = tp({arguments})
    return pair
}}\n")
    };
    for order in ["g, ints", "ints, g"] {
        let three = |last: &str| {
            program(
                "{0}",
                "a: i64, b: i64, ",
                ", k: const fn(...{Ps}) -> bool",
                &format!("{order}, {last}"),
            )
        };
        accepts(&three("ints"));
        expect(&three("strs"), &[("type/type.mismatch", "strs")]);
    }
    let empty = |last: &str| program("{0}", "a: i64, b: i64, ", "", &format!("g, {last}"));
    accepts(&empty("ints"));
    expect(&empty("strs"), &[("type/type.mismatch", "strs")]);
}

#[test]
fn an_empty_tail_and_a_concrete_callback_count_the_generic_once() {
    // GEN-10, GEN-17: the concrete callback checked the width already.
    let source = |count: usize, arguments: &str| {
        format!("{PAIRS}const fn sample<...Ps{{{count}}}>(f: const fn(...{{Ps}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true
export const fn probe<...Us{{0}}>(g: const fn(a: i64, b: i64, ...{{Us}}) -> bool) -> bool => sample({arguments})\n")
    };
    for (arguments, later) in [("g, ints", "strs"), ("ints, g", "g")] {
        accepts(&source(2, arguments));
        expect(&source(1, arguments), &[("type/pack.cardinality", "ints")]);
        // GEN-17: a separate disagreement over types cannot cause
        // the generic bound to be reported again.
        expect(
            &source(1, &arguments.replace("ints", "strs")),
            &[
                ("type/pack.cardinality", "strs"),
                ("type/type.mismatch", later),
            ],
        );
    }
}

/// GEN-17: an operator with a tuple and a forwarding callback in either order.
fn tuple_call(first: bool, bound: &str, tuple: &str) -> (String, String) {
    let callback = format!("f: const fn(...{{Ps}}{bound}) -> bool");
    let given = "given: tuple<...Ps>";
    if first {
        (format!("{callback}, {given}"), format!("g, {tuple}"))
    } else {
        (format!("{given}, {callback}"), format!("{tuple}, g"))
    }
}

/// GEN-17: an operator that returns a fixed type.
fn tuple_operator(first: bool, bound: &str, tail: &str, prefix: &str, tuple: &str) -> String {
    let (parameters, arguments) = tuple_call(first, bound, tuple);
    let signature = format!("both<...Ps>({parameters}) -> bool");
    format!("module m
operator {signature}
impl const fn {signature} => true
export const fn probe<...Us{tail}>(g: const fn({prefix}...{{Us}}) -> bool, t: tuple<i64, i64, i64>) -> bool => both({arguments})\n")
}

#[test]
fn an_impossible_callback_does_not_blame_the_tuple() {
    // GEN-10, GEN-17, FN-17: the callback itself rules out this candidate.
    for first in [true, false] {
        for (tail, prefix) in [("{0}", "a: i64, b: i64, "), ("{0:1}", "a: i64, ")] {
            let program = |bound, tuple| tuple_operator(first, bound, tail, prefix, tuple);
            if tail == "{0}" {
                accepts(&program("{2:*}", "(1, 2)"));
            } else {
                rejects(
                    &program("{2:*}", "(1, 2)"),
                    "operator/operator.no_candidate",
                );
            }
            for tuple in ["t", "(1, 2)"] {
                expect(
                    &program("{3:*}", tuple),
                    &[("operator/operator.no_candidate", "both")],
                );
            }
        }
    }
}

#[test]
fn a_forwarded_prefix_supplies_the_place_of_a_later_tuple_literal() {
    // EXPR-5, GEN-2, GEN-17: allow contextual widening and nullable
    // inputs only where the callback supplies the place.
    for (tail, suffix) in [("", ""), ("{0}", "b: i64, ")] {
        let program = |first, ty, tuple| {
            let call = tuple_operator(first, "", tail, &format!("a: {ty}, {suffix}"), tuple);
            if tail.is_empty() {
                call.replace("=> both", "requires tuple<...Us> == tuple<i64> => both")
            } else {
                call
            }
        };
        accepts(&program(true, "f64", "(1, 2)"));
        accepts(&program(true, "i64?", "(null, 2)"));
        rejects(
            &program(true, "f64", "(\"bad\", 2)"),
            "operator/operator.no_candidate",
        );
        accepts(&program(false, "f64", "(1.0, 2)"));
        expect(
            &program(false, "f64", "(1, 2)"),
            &[("type/type.mismatch", "g")],
        );
    }
}

#[test]
fn open_callbacks_must_admit_a_width_within_the_declared_bounds() {
    // GEN-10, GEN-17, FN-17: even without values or a concrete
    // callback the pack must have a possible width.
    for generic in [false, true] {
        let source = |bound: &str, tail: &str, prefix: &str| {
            let (generic, template) = if generic { (bound, "") } else { ("", bound) };
            format!(
                "module m
const fn sample<...Ps{generic}>(f: const fn(...{{Ps}}{template}) -> bool) -> bool => true
export const fn probe<...Us{tail}>(g: const fn({prefix}...{{Us}}) -> bool) -> bool => sample(g)\n"
            )
        };
        let three = "a: i64, b: i64, c: i64, ";
        accepts(&source("{0:3}", "", three));
        expect(
            &source("{0:2}", "", three),
            &[("type/pack.cardinality", "g")],
        );
        accepts(&source("{2:*}", "{0:1}", "a: i64, "));
        expect(
            &source("{3:*}", "{0:1}", "a: i64, "),
            &[("type/pack.cardinality", ")")],
        );
    }
    let own = |bound: &str| {
        format!(
            "module m
const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool) -> bool => true
export const fn probe<...Us{{0:1}}>(g: const fn(...{{Us}}{bound}) -> bool) -> bool => sample(g)\n"
        )
    };
    accepts(&own("{1:3}"));
    expect(&own("{2:3}"), &[("type/pack.cardinality", "g")]);
    for arguments in ["g, g2", "g2, g"] {
        let source = |width| {
            format!("module m
const fn sample<...Ps>(f: const fn(...{{Ps}}{{{width}}}) -> bool, h: const fn(...{{Ps}}) -> bool) -> bool => true
export const fn probe<...Us, ...Vs>(g: const fn(a: i64, ...{{Us}}) -> bool, g2: const fn(a: i64, b: i64, c: i64, ...{{Vs}}) -> bool) -> bool => sample({arguments})\n")
        };
        rejects(&source(3), "type/type.mismatch");
        rejects(&source(2), "type/pack.cardinality");
    }
}

/// GEN-5, GEN-17: the requested result also names the reflected pack.
fn returning_tuple(first: bool, bound: &str, leading: &str, tuple: &str, result: &str) -> String {
    let (parameters, arguments) = tuple_call(first, bound, tuple);
    let signature = format!("both<...Ps>({parameters}) -> tuple<...Ps>");
    let tail = if leading.is_empty() {
        result
    } else {
        result.split_once(", ").unwrap().1
    };
    format!("module m
operator {signature}
native impl const fn {signature}
export const fn probe<...Us>(g: const fn({leading}...{{Us}}) -> bool, t: tuple<i64, i64>, x: i64) -> tuple<{result}> requires tuple<...Us> == tuple<{tail}> => both({arguments})\n")
}

#[test]
fn the_operator_checks_the_supplied_tuple_independently_of_the_result() {
    // GEN-17, GEN-5 (#1955): only the input tuple can disagree with g.
    for first in [true, false] {
        let program = |bound, prefix, result| returning_tuple(first, bound, prefix, "t", result);
        accepts(&program("{2:*}", "", "i64, i64"));
        expect(
            &program("{3:*}", "", "i64, i64, i64"),
            &[("type/type.mismatch", if first { "t" } else { "g" })],
        );
        expect(
            &program("", "a: i64, ", "str, i64"),
            &[("operator/operator.no_candidate", "both")],
        );
    }
}

#[test]
fn the_result_can_give_a_tuple_literal_its_remaining_places() {
    // GEN-2b.1, GEN-5, EXPR-5: context applies beyond a forwarded prefix.
    for first in [true, false] {
        let program = |prefix, tuple, result| returning_tuple(first, "", prefix, tuple, result);
        accepts(&program("", "(1, 2)", "f64, f64"));
        accepts(&program("", "(null, null)", "i64?, i64?"));
        accepts(&program("a: i64, ", "(1, 2)", "i64, f64"));
        rejects(
            &program("", "(true, 2)", "f64, f64"),
            if first {
                "operator/operator.no_candidate"
            } else {
                "type/type.mismatch"
            },
        );
    }
}

#[test]
fn an_unusable_result_place_does_not_change_the_tuple_supplied() {
    // GEN-5, GEN-17, EXPR-5: the callback and tuple agree, but the
    // requested result cannot type the literal or widen the variable.
    for first in [false, true] {
        let program = |tuple, result| returning_tuple(first, "", "a: i64, ", tuple, result);
        for (tuple, result) in [("(1, 2)", "str, i64"), ("(x, 2)", "f64, i64")] {
            accepts(&program(tuple, "i64, f64"));
            expect(
                &program(tuple, result),
                &[("operator/operator.no_candidate", "both")],
            );
        }
    }
    // The requested pack covers only the suffix of the input tuple.
    let signature = "both<T, ...Ps>(head: T, given: tuple<T, ...Ps>, f: const fn(...{Ps}) -> bool) -> tuple<...Ps>";
    accepts(&format!("module m
operator {signature}
native impl const fn {signature}
export const fn probe<...Us>(g: const fn(a: f64, ...{{Us}}) -> bool) -> tuple<f64, i64> requires tuple<...Us> == tuple<i64> => both(true, (true, 1, 2), g)\n"));
}

#[test]
fn a_tuple_literal_uses_all_the_requested_packs() {
    // EXPR-5, GEN-5, GEN-17: the leading pack supplies the bool place
    // whether or not a second callback reflects it. The 1 takes f64.
    for (parameter, argument) in [("", ""), (", h: const fn(...{As}) -> bool", ", flag")] {
        let signature = format!(
            "both<...As, ...Ps>(given: tuple<...As, ...Ps>, f: const fn(...{{Ps}}) -> bool{parameter}) -> tuple<tuple<...As>, tuple<...Ps>>"
        );
        let program = |value| {
            format!("module m
const fn flag(b: bool) -> bool => b
operator {signature}
native impl const fn {signature}
export const fn probe<...Us>(g: const fn(a: f64, ...{{Us}}) -> bool) -> tuple<tuple<bool>, tuple<f64, i64>> requires tuple<...Us> == tuple<i64> => both((true, {value}, 2), g{argument})\n")
        };
        accepts(&program("1"));
        expect(&program("\"bad\""), &[("type/type.mismatch", "g")]);
    }
}

#[test]
fn a_temporal_candidate_takes_a_connection_at_a_forwarded_signal_input() {
    // TYPE-12, GEN-17, FN-1: a signal place admits an i64 connection.
    let signature = "many<...Ps>(f: fn(...{Ps}) -> bool, values: ...Ps) -> bool";
    let program = |leading, tail| {
        format!(
            "module m
operator {signature}
impl fn {signature} => true
export fn probe<...Us{tail}>(g: fn({leading}...{{Us}}) -> bool, x: i64) -> bool => many(g, x, 2)\n"
        )
    };
    accepts(&program("a: signal, b: i64, ", "{0}"));
    rejects(
        &program("a: signal, ", ""),
        "operator/operator.no_candidate",
    );
    expect(
        &program("a: str, ", ""),
        &[("operator/operator.no_candidate", "many")],
    );
}

const MANY: &str = "many<...Ps>(f: const fn(...{Ps}) -> bool, values: ...Ps) -> bool";

#[test]
fn a_forwarded_input_admits_the_candidates_checked_and_lifted_reads() {
    // GEN-2b.3, ERR-12, ERR-15, FN-12, TYPE-9.
    for (kind, expected, actual) in [
        ("const fn", "i64", "i64?"),
        ("const fn", "i64", "result<i64, error>"),
        ("fn", "list<i64>", "rolling_window<i64, 3>"),
        ("fn", "S", "atomic<S>"),
    ] {
        let program = |place| {
            format!("module m
struct S {{ x: i64 }}
operator {MANY}
impl const fn {MANY} => true
export {kind} probe<...Us>(g: const fn(a: {place}, ...{{Us}}) -> bool, held: {actual}) -> bool requires tuple<...Us> == tuple<i64> => many(g, held, 2)\n")
        };
        accepts(&program(expected));
        rejects(&program("str"), "operator/operator.no_candidate");
    }
}

#[test]
fn an_open_callback_elides_empty_splices_in_its_leading_inputs() {
    // GEN-10 (#1771), GEN-17: Vs contributes no tuple element.
    for (declaration, mismatch) in [
        (
            format!("operator {MANY}\nimpl const fn {MANY} => true"),
            ("operator/operator.no_candidate", "many"),
        ),
        (
            format!("const fn {MANY} => true"),
            ("type/type.mismatch", "x"),
        ),
    ] {
        let program = |ty| {
            format!("module m
{declaration}
export const fn probe<...Us, ...Vs{{0}}>(g: const fn(a: tuple<...Vs, f64>, ...{{Us}}) -> bool, x: tuple<{ty}>) -> bool requires tuple<...Us> == tuple<i64> => many(g, x, 2)\n")
        };
        accepts(&program("f64"));
        expect(&program("str"), &[mismatch]);
    }
}

#[test]
fn a_computed_spread_can_still_supply_the_reflected_minimum() {
    // FN-19, GEN-7, GEN-10: the written arguments still obey the maximum.
    for tail in ["", "{0}", "{0:1}"] {
        let program = |before| {
            format!("module m
const fn {MANY} => true
export const fn outer<...Us{tail}, ...Vs>(g: const fn(a: i64, ...{{Us}}) -> bool, items: ...Vs) -> bool => many(g, {before}...{{for k in arg_keys(Vs): items[k]}})\n")
        };
        accepts(&program(""));
        if !tail.is_empty() {
            let excess = if tail == "{0}" { "2" } else { "3" };
            expect(&program("1, 2, 3, "), &[("type/pack.cardinality", excess)]);
        }
    }
    // GEN-7: once the keys are known the minimum applies again.
    let call = |items| {
        format!(
            "{PAIRS}const fn {MANY} => true
const fn outer<...Vs>(items: ...Vs) -> bool => many(ints, ...{{for k in arg_keys(Vs): items[k]}})
export const fn invoke() -> bool => outer({items})\n"
        )
    };
    accepts(&call("1, 2"));
    rejects(&call("1"), "type/pack.cardinality");
}

#[test]
fn values_cannot_repair_an_impossible_callback_bound() {
    // GEN-10, GEN-17, FN-8: the values themselves fit the declared width.
    for (generic, template) in [("{0:1}", ""), ("", "{0:1}")] {
        let program = |extra| {
            format!("module m
const fn many<...Ps{generic}>(f: const fn(...{{Ps}}{template}) -> bool, values: ...Ps) -> bool => true
export const fn probe<...Us>(g: const fn(a: i64, {extra}...{{Us}}) -> bool) -> bool => many(g, 1)\n")
        };
        rejects(&program(""), "type/type.mismatch");
        expect(
            &program("b: i64, c: i64, "),
            &[("type/pack.cardinality", "g")],
        );
    }
}

#[test]
fn conflicting_callbacks_rule_out_an_operator_before_a_later_tuple() {
    // GEN-17, FN-17: the tuple agrees with just one callback.
    let signature = "tri<...Ps>(f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool, given: tuple<...Ps>) -> bool";
    let program = |ty, arguments| {
        format!("module m
operator {signature}
impl const fn {signature} => true
export const fn probe<...Us, ...Vs>(g1: const fn(a: i64, ...{{Us}}) -> bool, g2: const fn(a: {ty}, ...{{Vs}}) -> bool, t: tuple<i64, i64>) -> bool requires tuple<...Us> == tuple<i64> && tuple<...Vs> == tuple<i64> => tri({arguments}, t)\n")
    };
    for arguments in ["g1, g2", "g2, g1"] {
        accepts(&program("i64", arguments));
        expect(
            &program("str", arguments),
            &[("operator/operator.no_candidate", "tri")],
        );
    }
}

#[test]
fn an_input_can_settle_the_pack_beside_a_contextual_result() {
    // GEN-2b.1, GEN-5, GEN-17, EXPR-5: the result supplies Ps alone.
    for (head, value) in [
        ("head: tuple<...As>", "(true,)"),
        ("h: const fn(...{As}) -> bool", "flag"),
    ] {
        for first in [true, false] {
            let tuple = "given: tuple<...As, ...Ps>";
            let parameters = if first {
                format!("{head}, {tuple}")
            } else {
                format!("{tuple}, {head}")
            };
            let signature = format!(
                "both<...As, ...Ps>({parameters}, f: const fn(...{{Ps}}) -> bool) -> tuple<...Ps>"
            );
            let program = |items, result| {
                let tuple = format!("(true, {items})");
                let arguments = if first {
                    format!("{value}, {tuple}")
                } else {
                    format!("{tuple}, {value}")
                };
                format!("module m
const fn flag(b: bool) -> bool => b
operator {signature}
native impl const fn {signature}
export const fn probe<...Us>(g: const fn(...{{Us}}) -> bool) -> tuple<{result}> requires tuple<...Us> == tuple<{result}> => both({arguments}, g)\n")
            };
            accepts(&program("1, 2", "f64, f64"));
            accepts(&program("null, null", "i64?, i64?"));
            rejects(&program("true, 2", "f64, f64"), "type/type.mismatch");
        }
    }
}

#[test]
fn the_result_width_cannot_move_the_split_between_input_packs() {
    // GEN-5, GEN-17: h fixes As before t is compared with g.
    for first in [true, false] {
        let (parameters, arguments) = if first {
            ("given: tuple<...As, ...Ps>, head: tuple<...As>", "t, h, g")
        } else {
            ("head: tuple<...As>, given: tuple<...As, ...Ps>", "h, t, g")
        };
        let signature = format!(
            "both<...As, ...Ps>({parameters}, f: const fn(...{{Ps}}) -> bool) -> tuple<...Ps>"
        );
        let program = |ty, result| {
            format!("module m
operator {signature}
native impl const fn {signature}
export const fn probe<...Us{{0}}>(t: tuple<i64, bool, i64>, h: tuple<i64, bool>, g: const fn(a: {ty}, ...{{Us}}) -> bool) -> tuple<{result}> => both({arguments})\n")
        };
        accepts(&program("i64", "i64"));
        expect(
            &program("i64", "i64, i64"),
            &[("operator/operator.no_candidate", "both")],
        );
        expect(
            &program("bool", "bool, i64"),
            &[("type/type.mismatch", "g")],
        );
    }
}

#[test]
fn an_impossible_forwarding_callback_is_reported_before_a_tuple() {
    // GEN-10, GEN-17, FN-17, ERR-9: the callback cannot supply any
    // admitted width, whether the tuple is open or fully written.
    for first in [true, false] {
        let program = |generic, template, tail, prefix, own, tuple| {
            let f = format!("f: const fn(...{{Ps}}{template}) -> bool");
            let given = "given: tuple<...Ps>";
            let (params, args) = if first {
                (format!("{f}, {given}"), "g, t")
            } else {
                (format!("{given}, {f}"), "t, g")
            };
            format!("module m
const fn both<...Ps{generic}>({params}) -> bool => true
export const fn probe<...Us{tail}, ...Vs>(g: const fn({prefix}...{{Us}}{own}) -> bool, t: tuple<{tuple}>) -> bool => both({args})\n")
        };
        let bad = &[("type/pack.cardinality", "g")];
        let one = "a: i64, ";
        let three = "a: i64, b: i64, c: i64, ";
        rejects(
            &program("", "{0:3}", "", three, "", "...Vs"),
            "type/type.mismatch",
        );
        expect(&program("", "{0:2}", "", three, "", "...Vs"), bad);
        expect(&program("{0:2}", "", "", three, "", "...Vs"), bad);
        let bounded = |bound| {
            program("", bound, "", one, "", "...Vs").replace("...Us, ...Vs>", "...Us, ...Vs{1:3}>")
        };
        rejects(&bounded("{3:*}"), "type/type.mismatch");
        rejects(&bounded("{4:*}"), "type/pack.cardinality");
        expect(&program("", "{3:*}", "{0:1}", one, "", "...Vs"), bad);
        expect(
            &program("", "{3:*}", "{0:1}", one, "", "i64, i64, i64"),
            bad,
        );
        expect(
            &program("{3:*}", "", "{0:1}", one, "", "i64, i64, i64"),
            bad,
        );
        expect(&program("", "", "{0:1}", "", "{2:3}", "i64"), bad);
        rejects(
            &program("", "", "{0:1}", "", "{1:3}", "i64"),
            "type/type.mismatch",
        );
    }
}

#[test]
fn value_pack_requirements_keep_the_fixed_inputs_of_open_callbacks() {
    // GEN-2b.1, GEN-17, TYPE-9, TYPE-10, TYPE-12: fitting can leave
    // the expression unchanged while the pack holds the callback type.
    for (kind, caller, leading, actual, other) in [
        (
            "const fn",
            "const fn",
            "list<i64>",
            "list<i64, 3>",
            "list<i64>",
        ),
        ("const fn", "fn", "S", "atomic<S>", "S"),
        ("fn", "fn", "signal", "i64", "i64"),
    ] {
        let program = |requirement: &str| {
            format!("module m
struct S {{ x: i64 }}
{kind} vs<...Ps>(f: {kind}(...{{Ps}}) -> bool, values: ...Ps) -> bool
    requires {requirement} => true
export {caller} probe<...Us>(g: {kind}(a: {leading}, ...{{Us}}) -> bool, x: {actual}, y: {other}) -> bool requires tuple<...Us> == tuple<{other}> => vs(g, x, y)\n")
        };
        if leading == "signal" {
            accepts(&program("any T in types(Ps) { T == signal }"));
            rejects(
                &program("each T in types(Ps) { T == i64 }"),
                "constraint/requires.unmet",
            );
        } else {
            accepts(&program(&format!(
                "each T in types(Ps) {{ T == {leading} }}"
            )));
            rejects(
                &program(&format!("any T in types(Ps) {{ T == {actual} }}")),
                "constraint/requires.unmet",
            );
        }
    }
}

#[test]
fn a_function_returns_the_fixed_input_type_beside_the_stated_tail() {
    // GEN-10, GEN-17, TYPE-10: the first input is unsized.
    accepts("module m
native const fn vs<...Ps>(f: const fn(...{Ps}) -> bool, values: ...Ps) -> tuple<...Ps>
export const fn probe<...Us>(g: const fn(a: list<i64>, ...{Us}) -> bool, x: list<i64, 3>) -> tuple<list<i64>, str> requires tuple<...Us> == tuple<str> {
    let pair = vs(g, x, \"tail\")
    return pair
}\n");
}

#[test]
fn contextual_leading_values_still_check_the_public_operator_requirement() {
    // GEN-3, GEN-4, GEN-17, EXPR-5: the callback gives null or [] its
    // place, and the trailing value must still meet the requirement.
    for (leading, literal) in [("i64?", "null"), ("list<i64>", "[]")] {
        let program = |last| {
            format!("module m
operator {MANY}
    requires each T in types(Ps) {{ T == {leading} }}
impl const fn {MANY} => true
export const fn probe<...Us>(g: const fn(a: {leading}, ...{{Us}}) -> bool, x: {leading}) -> bool requires tuple<...Us> == tuple<{leading}> => many(g, {literal}, {last})\n")
        };
        accepts(&program("x"));
        expect(
            &program("\"worse\""),
            &[("operator/operator.no_candidate", "many")],
        );
    }
}

#[test]
fn a_trailing_value_can_bind_the_public_result_after_a_contextual_input() {
    // GEN-3, GEN-4, GEN-10, GEN-17: the public requirement selects the
    // candidate from the element type of the second value.
    let source = |ty| {
        format!(
            "module m
operator pick<U, ...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> U
    requires any T in types(Ps) {{ T == list<U> }}
impl const fn pick<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> i64 => 1
impl const fn pick<...Ps>(f: const fn(...{{Ps}}) -> bool, values: ...Ps) -> str => \"ok\"
export const fn probe<...Us>(g: const fn(a: i64?, ...{{Us}}) -> bool, xs: list<{ty}>) -> {ty} requires tuple<...Us> == tuple<list<{ty}>> {{
    let selected = pick(g, null, xs)
    return selected
}}\n"
        )
    };
    accepts(&source("i64"));
    accepts(&source("str"));
}

#[test]
fn a_shared_bound_two_functions_break_is_reported_once() {
    // GEN-10c, ERR-9 (#1766): `Ps{1}` is one fact, told at the first function
    // that breaks it. The bound a function type writes is that input's own.
    let source = |bound: &str, templates: [&str; 2]| {
        let [f, h] = templates.map(|own| format!("const fn(...{{Ps}}{own}) -> R"));
        format!(
            "{SCALED}const fn other(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps{bound}>(f: {f}, h: {h}, t: tuple<...Ps>) -> bool => true\nconst fn wrap() -> bool => sample(scaled, other, (2.0, 3))\n"
        )
    };
    let cardinality = "type/pack.cardinality";
    expect(&source("{1}", ["", ""]), &[(cardinality, "scaled")]);
    expect(
        &source("{1}", ["", "{1}"]),
        &[(cardinality, "scaled"), (cardinality, "other")],
    );
    // The first function's own bound says nothing of the pack's, and a count
    // that is too low is told at the closing parenthesis.
    expect(
        &source("{2}", ["{1}", "{3}"]),
        &[(cardinality, "scaled"), (cardinality, ")")],
    );
    expect(&source("", ["", "{1}"]), &[(cardinality, "other")]);
    accepts(&source("{2}", ["", "{2}"]));
}

#[test]
fn a_whole_tuple_binds_the_pack_at_any_depth_and_however_often_it_is_written() {
    // GEN-2b.4, GEN-10d (#1768): `([], 2)` is not whole, so `b` binds `Ps` to
    // `(list<i64>, i64)`, and `lists` is held to it.
    let source = |pattern: &str, argument: &str, count: &str| {
        format!(
            "module m\nconst fn lists(scale: list<i64>, count: {count}) -> f64 => 1.0\nconst fn sample<R, ...Ps>(a: tuple<...Ps>, b: {pattern}, f: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn probe() -> bool => sample(([], 2), {argument}, lists)\n"
        )
    };
    for (pattern, argument) in [
        ("tuple<tuple<...Ps>>", "(([1], 2),)"),
        ("tuple<bool, tuple<...Ps>>", "(true, ([1], 2))"),
        ("tuple<...Ps, ...Ps>", "([1], 2, [1], 2)"),
        ("list<tuple<...Ps>>", "[([1], 2)]"),
    ] {
        expect(
            &source(pattern, argument, "f64"),
            &[("type/type.mismatch", "lists")],
        );
        accepts(&source(pattern, argument, "i64"));
    }
}

#[test]
fn a_type_from_the_start_and_one_from_the_end_need_a_length_that_parts_them() {
    // GEN-7, GEN-10d, FN-17b (#1769): the pack has two types or three. At two
    // `str` stands where `g` takes an `f64`, at three where it takes an `i64`.
    let tuple_first = "xs: tuple<...Ps>, f: const fn(...{Ps}) -> R";
    let source = |bounds: [&str; 2], suffix: &str| {
        let [us, vs] = bounds;
        format!(
            "const fn wrap<...Us{us}, ...Vs{vs}>(g: const fn(f64, i64, ...{{Us}}) -> f64, xs: tuple<...Vs, {suffix}>) -> bool => sample(xs, g)\n"
        )
    };
    let function = format!("module m\nconst fn sample<R, ...Ps>({tuple_first}) -> bool => true\n");
    let operator = format!(
        "module m\noperator sample<R, ...Ps>({tuple_first}) -> bool\nimpl const fn sample<R, ...Ps>({tuple_first}) -> bool => true\n"
    );
    for head in [function, operator] {
        let source = |bounds, suffix| format!("{head}{}", source(bounds, suffix));
        for bounds in [["{0:1}", "{0:1}"], ["{0}", "{0:1}"], ["{0:1}", "{1}"]] {
            expect(&source(bounds, "str, bool"), &[("type/type.mismatch", "g")]);
        }
        // GEN-7a.1: a possible length still leaves two independent packs.
        let code = if head.contains("operator") {
            "operator/operator.no_candidate"
        } else {
            "type/type.mismatch"
        };
        rejects(&source(["{0:1}", "{0:1}"], "i64, bool"), code);
        rejects(&source(["{0:2}", "{0:2}"], "str, bool"), code);
        rejects(&source(["", ""], "str, bool"), code);
    }
}

#[test]
fn a_pack_the_place_or_the_call_gives_stands_though_a_tuple_decides_another_generic() {
    // GEN-2b.1, GEN-8 (#1770): `xs` is read for `T` alone, so `scaled` is held
    // to the `(i64, i64)` given before any argument, and reports once.
    let source = |generics: &str, result: &str, call: &str| {
        format!(
            "{SCALED}const fn sample<{generics}>(f: const fn(...{{Ps}}) -> R, xs: tuple<T, ...Ps>, y: tuple<...Ps>) -> tuple<...Ps> => y\nconst fn probe(x: i64) -> {result} => {call}\n"
        )
    };
    let arguments = "(scaled, (true, x, 3), (x, 3))";
    let mismatch = [("type/type.mismatch", "scaled")];
    let placed = |result: &str| source("T, R, ...Ps", result, &format!("sample{arguments}"));
    expect(&placed("tuple<i64, i64>"), &mismatch);
    expect(
        &source(
            "T, R, ...Ps",
            "tuple<i64, i64>",
            &format!("sample<bool, f64, i64, i64>{arguments}"),
        ),
        &mismatch,
    );
    // The place that `scaled` meets gives the tuples their types.
    accepts(&source(
        "T, R, ...Ps",
        "tuple<f64, i64>",
        "sample(scaled, (true, 2, 3), (2, 3))",
    ));
}

#[test]
fn a_function_is_not_shown_to_take_the_types_of_a_forwarded_pack() {
    // GEN-7a.1, GEN-10d, FN-17b (#1776): `Vs{2}` says how many types there
    // are, not which, so `scaled` rejects where `wrap` is declared, whatever a
    // call would give, as `const fn keep<T>(a: T) -> i64 => a` does.
    let source = |bound: &str, call: &str| {
        format!(
            "{SCALED}const fn sample<R, ...Ps>(xs: tuple<...Ps>, f: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn wrap<...Vs{bound}>(xs: tuple<...Vs>, g: const fn(...{{Vs}}) -> f64) -> bool => {call}\n"
        )
    };
    for bound in ["{2}", "{0:4}", ""] {
        for call in ["sample(xs, scaled)", "sample<f64, ...Vs>(xs, scaled)"] {
            expect(&source(bound, call), &[("type/type.mismatch", "scaled")]);
        }
        // A function of the same pack takes them.
        accepts(&source(bound, "sample(xs, g)"));
    }
    let checked = check(&[("m.hgl", &source("{2}", "sample(xs, scaled)"))]);
    assert!(
        checked
            .report
            .contains("are not known where it is forwarded"),
        "{}",
        checked.report
    );
}

#[test]
fn a_function_after_a_forwarded_tuple_is_held_to_the_function_that_binds_the_pack() {
    // GEN-2b.2, GEN-17, ERR-9: `scaled` binds the pack, so `xs` alone is not
    // shown to fit it. The function after both is held to `scaled`.
    let source = |generics: &str, function: &str, third: &str| {
        format!(
            "{SCALED}{SECOND}const fn other(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps>(f: const fn(...{{Ps}}) -> R, xs: tuple<...Ps>, h: const fn(...{{Ps}}) -> R) -> bool => true\nconst fn wrap<{generics}>(xs: tuple<...Vs>, g: {function}) -> bool => sample({third})\n"
        )
    };
    let empty_tail = "const fn(f64, i64, ...{Us}) -> f64";
    let tuple = ("type/type.mismatch", "xs");
    for call in ["scaled, xs, other", "g, xs, other", "scaled, xs, g"] {
        expect(&source("...Us{0}, ...Vs{2}", empty_tail, call), &[tuple]);
    }
    expect(
        &source("...Us{0}, ...Vs{2}", empty_tail, "scaled, xs, second"),
        &[tuple, ("type/type.mismatch", "second")],
    );
}

/// GEN-17a/c: a whole spread supplies the caller's named keys.
#[test]
fn a_whole_named_spread_preserves_a_required_key() {
    let source = r#"module m
const fn need<...Ts{1}>(rest: tuple<...Ts>, EXTRA named: ...{Ts}) -> i64
    requires "a" in arg_keys(Ts) => 1
const fn relay<...Us{1}>(rest: tuple<...Us>, named: ...{Us}) -> i64
    requires "a" in arg_keys(Us) => need(rest, ...named)
test t { assert relay((10,), a: 20) == 1 }
"#;
    for extra in ["", "extra: i64 = 0, ", "extra: i64 = 0, ignored: ...i64, "] {
        let bounded = source.replace("EXTRA ", extra);
        accepts(&bounded);
        accepts(&bounded.replace("Ts{1}", "Ts"));
    }
    let (declarations, _) = source.split_once("test t").unwrap();
    let too_few = declarations.replace("EXTRA ", "").replace("Ts{1}", "Ts{2}");
    rejects(&too_few, "type/pack.cardinality");
}

/// FN-19, GEN-17c: excluding the keys that other slots could consume
/// proves whole forwarding even if the caller leaves a name unspecified.
#[test]
fn a_whole_named_spread_uses_absent_key_facts() {
    accepts(
        r#"module m
const fn need<...Ts>(rest: tuple<...Ts>, extra: i64 = 0, named: ...{Ts}) -> i64
    requires "a" in arg_keys(Ts) => 1
const fn relay<...Us{2}>(rest: tuple<...Us>, named: ...{Us}) -> i64
    requires "a" in arg_keys(Us) && !("extra" in arg_keys(Us))
        && !("rest" in arg_keys(Us)) && !(0 in arg_keys(Us)) && !(1 in arg_keys(Us))
=> need(rest, ...named)
test t { assert relay((10, 20), a: 30, b: 40) == 1 }
"#,
    );
}

/// GEN-7c, GEN-8, FN-19. A forwarded name may collide at specialization.
#[test]
fn a_whole_named_spread_must_avoid_fixed_and_generic_names() {
    for (generic, fixed, given, name) in [
        ("", "tag: i64, ", "0, ", "tag"),
        ("", "", "", "rest"),
        ("const extra: i64 = 0, ", "", "", "extra"),
    ] {
        let source = format!(
            r#"module m
const fn need<{generic}...Ts>({fixed}rest: tuple<...Ts>, named: ...{{Ts}}) -> bool
    requires "a" in arg_keys(Ts) => true
const fn relay<...Us{{2}}>(rest: tuple<...Us>, named: ...{{Us}}) -> bool
    requires "a" in arg_keys(Us) EXCLUDE => need({given}rest, ...named)
"#
        );
        let mut exclusions = String::new();
        if name != "rest" {
            exclusions.push_str(r#" && !("rest" in arg_keys(Us))"#);
        }
        let invalid = source.replace("EXCLUDE", &exclusions);
        rejects(&invalid, "constraint/requires.unmet");
        exclusions.push_str(&format!(r#" && !("{name}" in arg_keys(Us))"#));
        let valid = source.replace("EXCLUDE", &exclusions);
        accepts(&valid);
        if name == "extra" {
            for call in ["need<0>(", "need{extra: 0}("] {
                rejects(&invalid.replace("need(", call), "constraint/requires.unmet");
                accepts(&valid.replace("need(", call));
            }
        }
    }
}

/// GEN-10, GEN-17c, GEN-32: positional arguments can give a named
/// pack its complete key list before the tuple splice is expanded.
#[test]
fn positional_arguments_supply_keys_to_a_named_pack() {
    accepts(
        r#"module m
const fn named<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires 0 in arg_keys(Ks) && !("side" in arg_keys(Ks)) => true
const fn relay<...Us{1}>(xs: tuple<...Us>) -> bool => named(xs, xs[0])
test t { assert relay((1,)) }
"#,
    );
}

/// FN-8, GEN-32: a tuple left to its default does not give the call
/// a positional route into the ordinary named pack.
#[test]
fn a_defaulted_tuple_does_not_enable_unnamed_entries() {
    rejects(
        r#"module m
const fn named<...Ks>{defaults: tuple<...Ks> = (0,)}(kwargs: ...{Ks}) -> bool => true
const fn relay() -> bool => named<i64>(1)
"#,
        "type/argument.unexpected",
    );
}

/// GEN-17a/c: a callback that names the pack takes precedence over
/// the name of a value argument supplied beside it.
#[test]
fn named_arguments_do_not_replace_a_callbacks_keys() {
    let source = r#"module m
const fn need<...Ks>(defaults: tuple<...Ks>, f: const fn(...{Ks}) -> i64, kwargs: ...{Ks}) -> bool
    requires "side" in arg_keys(Ks) => true
const fn relay<...Us{1}>(xs: tuple<...Us>, f: const fn(...{Us}) -> i64) -> bool
    CONDITION => need(xs, f, side: xs[0])
"#;
    accepts(&source.replace("CONDITION", "requires \"side\" in arg_keys(Us)"));
    assert_eq!(
        sole_finding(&source.replace("CONDITION", "")).0,
        "constraint/requires.unmet"
    );
}

/// GEN-10a, GEN-17c: a false `each` implies that the positional pack
/// has an entry.
#[test]
fn a_negated_each_proves_the_first_positional_key() {
    accepts(
        r#"module m
const fn need<...Ts>(rest: tuple<...Ts>) -> i64 requires 0 in arg_keys(Ts) => 1
const fn relay<...Us>(rest: tuple<...Us>) -> i64
    requires !(each T in types(Us) { T == i64 }) => need(rest)
test t { assert relay(("entry",)) == 1 }
"#,
    );
}

/// GEN-1, FN-8: two independent captures cannot give the same F two meanings.
#[test]
fn independent_positional_and_named_captures_cannot_share_a_type_pack() {
    rejects(
        r#"module m
const fn f<...F>(i: ...F, n: ...{F}) -> i64
    requires each k in arg_keys(F) { F[k] == i64 } => 1
test differing { assert f(1, a: "s") == 1 }
"#,
        "local:type/pack.shared_capture",
    );
}

/// FN-19, GEN-32: the tuple and the spread forward the same pack.
#[test]
fn forwarding_a_tuple_and_its_named_pack() {
    accepts(
        r#"module m
const fn need<...Ts>(rest: tuple<...Ts>, named: ...{Ts}) -> bool => true
const fn forward<...Us>(rest: tuple<...Us>, named: ...{Us}) -> bool => need(rest, ...named)
const fn probe() -> bool => forward((1, true), a: 1, b: true)
"#,
    );
}

#[test]
fn a_shared_pack_uses_its_callers_evidence() {
    // GEN-7a.1, GEN-10, FN-17 (#2943, #3011).
    for (parameters, arguments, later) in [
        (
            "rest: tuple<...Ts>, f: const fn(...{Ts}) -> i64",
            "rest, f",
            "f",
        ),
        (
            "f: const fn(...{Ts}) -> i64, rest: tuple<...Ts>",
            "f, rest",
            "rest",
        ),
    ] {
        let signature = format!("need<...Ts>({parameters}) -> i64");
        let relay = format!(
            "const fn relay<...Us>(rest: tuple<...Us>, f: const fn(...{{Us}}{{0}}) -> i64) -> i64 => need({arguments})\n"
        );
        let function = format!("module m\nconst fn {signature} => 1\n");
        accepts(&format!("{function}{relay}"));
        let distinct = relay
            .replace("relay<...Us>", "relay<...Us{1}, ...Vs{1}>")
            .replace("tuple<...Us>", "tuple<...Vs>")
            .replace("{0}", "");
        expect(
            &format!("{function}{distinct}"),
            &[("type/type.mismatch", later)],
        );
        let operator = format!("module m\noperator {signature}\nimpl const fn {signature} => 1\n");
        expect(
            &format!("{operator}{distinct}"),
            &[("operator/operator.no_candidate", "need")],
        );
        accepts(&format!(
            "{operator}{}",
            distinct.replace("tuple<...Vs>", "tuple<...Us>")
        ));
        let stated = relay.replace("{0}", "").replace(
            "=> need",
            "requires tuple<...Us> == tuple<f64, i64> => need",
        );
        accepts(&format!(
            "{function}{}",
            stated.replace("tuple<...Us>,", "tuple<f64, i64>,")
        ));
        accepts(&format!(
            "{function}{}",
            stated.replace("fn(...{Us})", "fn(f64, i64)")
        ));
        let empty = format!("{function}{}", relay.replace("tuple<...Us>", "tuple<i64>"));
        let checked = check(&[("m.hgl", &empty)]);
        assert!(
            checked.report.contains(if later == "f" {
                "the empty pack"
            } else {
                "tuple<>"
            }) && !checked.report.contains("``"),
            "{}",
            checked.report
        );
    }
}

#[test]
fn three_sources_need_one_common_length() {
    // GEN-10d, FN-17b (#2951). Only length two survives the crossing.
    let source = "module m
const fn sample<R, ...Ps>(xs: tuple<...Ps>, f: const fn(...{Ps}) -> R, h: const fn(...{Ps}) -> R) -> bool => true
const fn wrap<...Vs{0:1}, ...Us{0:1}, ...Ws{3}>(
    xs: tuple<...Vs, f64, str>,
    g: const fn(f64, str, ...{Us}) -> f64,
    h: const fn(...{Ws}) -> f64,
) -> bool => sample(xs, g, h)
";
    expect(source, &[("type/type.mismatch", "h")]);
    // With the width fixed first, the crossing rules out the final length.
    expect(
        &source.replace("sample(xs, g, h)", "sample(xs, h, g)"),
        &[("type/type.mismatch", "g")],
    );
    accepts(
        &source
            .replace("{0:1}", "{0}")
            .replace("...{Ws}", "f64, str"),
    );
}

#[test]
fn a_forwarded_callback_needs_proof_even_after_its_fixed_inputs() {
    // GEN-7a.1, GEN-17. Us might still contribute an input.
    let sample = "module m
const fn sample<...Ps>(xs: tuple<...Ps>, f: const fn(...{Ps}) -> i64) -> bool => true
const fn relay<...Us>(g: const fn(f64, i64, ...{Us}) -> i64) -> bool => sample((2.0, 3), g)
";
    expect(sample, &[("type/type.mismatch", "g")]);
    accepts(&sample.replace("relay<...Us>", "relay<...Us{0}>"));
    // GEN-7j. An actual spread still waits for its entries.
    accepts(
        "module m
const fn sample<...Ps>(f: const fn(...{Ps}) -> i64, items: ...Ps) -> bool => true
const fn relay<...Us>(g: const fn(...{Us}) -> i64, args: ...Us) -> bool => sample(g, ...args)
",
    );
}

#[test]
fn projected_values_prove_only_their_own_callback_inputs() {
    // GEN-7a.1, EXPR-7: each input comes from the same pack and position.
    let source = "module m
const fn many<...Ps>(f: const fn(...{Ps}) -> bool, values: ...Ps) -> bool => true
const fn relay<...Us{1}, ...Vs{1}>(g: const fn(...{Us}) -> bool, xs: tuple<...Us>, ys: tuple<...Vs>) -> bool => many(g, xs[0])
";
    accepts(source);
    expect(
        &source.replace("xs[0]", "ys[0]"),
        &[("type/type.mismatch", "ys[0]")],
    );
    let pair = source
        .replace("Us{1}", "Us{2}")
        .replace("xs[0]", "xs[0], xs[1]");
    accepts(&pair);
    expect(
        &pair.replace("xs[1]", "xs[0]"),
        &[("type/type.mismatch", "xs[0]")],
    );
}

#[test]
fn a_rebuilt_tuple_proves_the_forwarded_tail_in_either_order() {
    // GEN-7a.1, EXPR-7 (#2943): compare the projections in both call paths.
    for (parameters, arguments, later) in [
        (
            "xs: tuple<...Ps>, f: const fn(...{Ps}) -> bool",
            "(xs[0],), g",
            "g",
        ),
        (
            "f: const fn(...{Ps}) -> bool, xs: tuple<...Ps>",
            "g, (xs[0],)",
            "(xs[0], xs[0])",
        ),
    ] {
        let signature = format!("sample<...Ps>({parameters}) -> bool");
        let relay = format!(
            "const fn relay<...Us{{1}}>(xs: tuple<...Us>, g: const fn(...{{Us}}) -> bool) -> bool => sample({arguments})\n"
        );
        let pair = relay
            .replace("Us{1}", "Us{2}")
            .replace("(xs[0],)", "(xs[0], xs[1])");
        let wrong = pair.replace("xs[1]", "xs[0]");
        let function = format!("module m\nconst fn {signature} => true\n");
        let operator =
            format!("module m\noperator {signature}\nimpl const fn {signature} => true\n");
        // GEN-7a.1: stating the entries preserves the projection proof.
        let stated = relay.replace("=> sample", "requires tuple<...Us> == tuple<i64> => sample");
        let prefixed = stated
            .replace("fn(...{Us})", "fn(str, ...{Us})")
            .replace("(xs[0],)", r#"("tag", xs[0])"#);
        for declaration in [&function, &operator] {
            accepts(&format!("{declaration}{relay}"));
            accepts(&format!("{declaration}{stated}"));
            accepts(&format!("{declaration}{prefixed}"));
            accepts(&format!(
                "{declaration}{}",
                prefixed.replace(" requires tuple<...Us> == tuple<i64>", "")
            ));
            accepts(&format!("{declaration}{pair}"));
        }
        // EXPR-5, GEN-2: only a preceding callback gives the literal
        // its f64 place. Stating the projected suffix preserves that fit.
        let numeric = prefixed
            .replace("fn(str,", "fn(f64,")
            .replace(r#""tag""#, "1");
        if arguments.starts_with("g,") {
            for declaration in [&function, &operator] {
                accepts(&format!("{declaration}{numeric}"));
                accepts(&format!(
                    "{declaration}{}",
                    numeric.replace(" requires tuple<...Us> == tuple<i64>", "")
                ));
            }
            rejects(
                &format!("{function}{}", numeric.replace("(1, xs", "(true, xs")),
                "type/type.mismatch",
            );
        } else {
            expect(
                &format!("{function}{numeric}"),
                &[("type/type.mismatch", "g")],
            );
        }
        expect(
            &format!("{function}{wrong}"),
            &[("type/type.mismatch", later)],
        );
        expect(
            &format!("{operator}{wrong}"),
            &[("operator/operator.no_candidate", "sample")],
        );
    }
}

#[test]
fn each_unrelated_callback_needs_its_own_proof() {
    // GEN-7a.1, FN-17b: no contradictory length supersedes either error.
    let source = "module m
const fn sample<...Ps>(xs: tuple<...Ps>, f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool) -> bool => true
const fn relay<...Us{1}, ...Vs{1}, ...Ws{1}>(xs: tuple<...Us>, g: const fn(...{Vs}) -> bool, h: const fn(...{Ws}) -> bool) -> bool => sample(xs, g, h)
";
    expect(
        source,
        &[("type/type.mismatch", "g"), ("type/type.mismatch", "h")],
    );
    expect(
        &source.replace("...{Ws}", "...{Us}"),
        &[("type/type.mismatch", "g")],
    );
}

#[test]
fn a_callback_alone_keeps_the_keys_of_its_stated_types() {
    // GEN-17a: the tuple equality states types, the first callback names them.
    let source = r#"module m
const fn first(a: i64, b: i64) -> bool => true
const fn sample<...Ps>(f: const fn(...{Ps}) -> bool, h: const fn(...{Ps}) -> bool) -> bool
    requires "a" in arg_keys(Ps) => true
const fn probe<...Us>(g: const fn(...{Us}) -> bool) -> bool
    requires tuple<...Us> == tuple<i64, i64> && "a" in arg_keys(Us) => sample(g, first)
test named { assert probe(first) }
"#;
    accepts(source);
    // GEN-17a/b: either input named by the proved key has type i64.
    let keyed = source
        .replace("module m\n", "module m\nconst key: str = \"a\"\n")
        .replace(
            "h: const fn(...{Ps}) -> bool)",
            "h: const fn(...{Ps}) -> bool, x: Ps[key])",
        )
        .replace("sample(g, first)", "sample(g, first, 1)");
    accepts(&keyed);
    // GEN-17b: exercise declaration checking without an instance.
    let declaration = keyed.split_once("test named").unwrap().0;
    // GEN-17a/b: key zero leaves only the bool input for a.
    let mixed = declaration
        .replace("tuple<i64, i64>", "tuple<i64, bool>")
        .replace("b: i64", "b: bool")
        .replace("=> sample", "&& 0 in arg_keys(Us) => sample")
        .replace("sample(g, first, 1)", "sample(g, first, true)");
    accepts(&mixed);
    rejects(
        &mixed.replace("first, true", "first, 1"),
        "type/type.mismatch",
    );
    rejects(
        &declaration.replace(r#"const key: str = "a""#, "const key: i64 = 2"),
        "type/pack.name",
    );
    rejects(
        &declaration
            .replace(r#"const key: str = "a""#, r#"const key: str = "missing""#)
            .replace("=> sample", r#"&& !("missing" in arg_keys(Us)) => sample"#),
        "type/pack.name",
    );
    rejects(
        &source.replace(r#" && "a" in arg_keys(Us)"#, ""),
        "constraint/requires.unmet",
    );
}

#[test]
fn a_second_callback_does_not_prove_positional_keys() {
    // GEN-17a: g names Us. The stated types cannot prove h has key 0.
    let signature =
        "sample<...Ps>(f: const fn(...{Ps}) -> bool, other: const fn(...{Ps}) -> bool) -> bool";
    let needs = " requires 0 in arg_keys(Ps)";
    for (declaration, code) in [
        (
            format!("const fn {signature}{needs} => true"),
            "constraint/requires.unmet",
        ),
        (
            format!("operator {signature}{needs}\nimpl const fn {signature} => true"),
            "operator/operator.no_candidate",
        ),
    ] {
        let source = format!(
            "module m\nconst fn first(a: i64, b: i64) -> bool => true\n{declaration}\nconst fn probe<...Us>(g: const fn(...{{Us}}) -> bool, h: const fn(...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64, i64> => sample(h, first)\n"
        );
        rejects(&source, code);
        let stated = source.replace("=> sample", "&& 0 in arg_keys(Us) => sample");
        rejects(&stated, code);
        accepts(&stated.replace("sample(h, first)", "sample(g, first)"));
    }
}

#[test]
fn a_tuple_equality_can_name_the_callers_type_parameter() {
    // GEN-7a.1, GEN-3c (#2943): T stays symbolic on either side.
    let signature = "sample<...Ps>(xs: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool";
    let relay = "const fn relay<T, ...Us{1}>(xs: tuple<T>, g: const fn(...{Us}) -> bool) -> bool
    requires tuple<...Us> == tuple<T> => sample(xs, g)\n";
    for declaration in [
        format!("module m\nconst fn {signature} => true\n"),
        format!("module m\noperator {signature}\nimpl const fn {signature} => true\n"),
    ] {
        accepts(&format!("{declaration}{relay}"));
        accepts(&format!(
            "{declaration}{}",
            relay.replace("tuple<...Us> == tuple<T>", "tuple<T> == tuple<...Us>")
        ));
    }
    let wrong = relay
        .replace("relay<T,", "relay<T, U,")
        .replace("xs: tuple<T>", "xs: tuple<U>");
    expect(
        &format!("module m\nconst fn {signature} => true\n{wrong}"),
        &[("type/type.mismatch", "g")],
    );
}

#[test]
fn a_rebuilt_positional_tuple_keeps_its_stated_type() {
    // EXPR-7, GEN-7a.1, GEN-17a: xs[0] is the first type in either
    // representation, including when a callback names the caller's pack.
    let source = "module m
const fn fit_inputs<...Ts>(f: const fn(...{Ts}) -> i64, rest: tuple<...Ts>) -> i64 => 1
const fn relay<T, ...Us{1}>(xs: tuple<...Us>, f: const fn(T) -> i64) -> i64
    requires tuple<...Us> == tuple<T> => fit_inputs(f, (xs[0],))
";
    accepts(source);
    accepts(&source.replace("(xs[0],)", "xs"));
    accepts(&source.replace("xs: tuple", "g: const fn(...{Us}) -> i64, xs: tuple"));
    // GEN-7a.1: width alone does not establish T.
    rejects(
        &source.replace("requires tuple<...Us> == tuple<T> ", ""),
        "type/type.mismatch",
    );
}
