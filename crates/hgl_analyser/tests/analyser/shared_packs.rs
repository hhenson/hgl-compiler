//! A pack that a call's function arguments and its tuple both name:
//! `f: const fn(...{Ps}) -> R` with `given: tuple<Ps>` (GEN-2, GEN-10,
//! GEN-17, FN-8, FN-17). The first in declared order binds the pack whole.

use crate::common;

use common::check;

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
            "f: const fn(...{Ps}) -> R, given: tuple<Ps>, values: ...Ps",
            "scaled, (2.0, 3)",
        ),
        (
            "given: tuple<Ps>, f: const fn(...{Ps}) -> R, values: ...Ps",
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
        "f: const fn(...{Ps}) -> R, given: tuple<Ps>, values: ...Ps",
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
    let callback_first = "f: const fn(...{Ps}) -> R, given: tuple<Ps>";
    let tuple_first = "given: tuple<Ps>, f: const fn(...{Ps}) -> R";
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
            "{SCALED}const fn sample<R, ...Ps>({parameters}) -> tuple<Ps> => given\nconst fn probe() -> tuple<f64, str> => sample({arguments})\n"
        );
        expect(&source, &[("type/type.mismatch", "scaled")]);
    }
}

#[test]
fn a_function_type_reflects_its_unnamed_inputs_by_position() {
    // FN-17, GEN-17: `const fn(f64, i64) -> f64` names no input, and its
    // pack is still two types.
    for parameters in [
        "f: const fn(...{Ps}) -> R, given: tuple<Ps>",
        "given: tuple<Ps>, f: const fn(...{Ps}) -> R",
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
    let source = "module m\nconst fn lists(scale: list<i64>, count: i64) -> f64 => 1.0\nconst fn sample<R, ...Ps>(given: tuple<Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample(([], \"a\"), lists)\n";
    expect(source, &[("type/type.mismatch", "\"a\"")]);
}

#[test]
fn a_forwarded_pack_that_no_admitted_length_meets_rejects_in_either_order() {
    // GEN-7, GEN-10: `Us{1}` is one type, and `scaled` takes two.
    let callback_first = "f: const fn(...{Ps}) -> R, given: tuple<Ps>";
    let tuple_first = "given: tuple<Ps>, f: const fn(...{Ps}) -> R";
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
        // A pack that admits two is not ruled out.
        accepts(&source.replace("Us{1}", "Us{2}"));
    }
}

#[test]
fn every_function_argument_is_held_to_the_shared_pack() {
    // GEN-2, GEN-17, FN-17: a second function argument is checked too.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn second(scale: f64, count: str) -> f64 => 1.0\nconst fn sample<R, ...Ps>(given: tuple<Ps>, f: const fn(...{Ps}) -> R, g: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, 3), scaled, second)\n";
    expect(source, &[("type/type.mismatch", "second")]);
    accepts(&source.replace("second)", "scaled)"));
}

#[test]
fn a_declared_pack_bound_is_reported_once_beside_a_mismatch() {
    // GEN-10, ERR-9: `Ps{1}` is reported where the function is reflected,
    // and the mismatch is a separate fact.
    let source = "module m\nconst fn scaled(scale: f64, count: i64) -> f64 => scale\nconst fn sample<R, ...Ps{1}>(given: tuple<Ps>, f: const fn(...{Ps}) -> R) -> bool => true\nconst fn probe() -> bool => sample((2.0, \"a\"), scaled)\n";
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
