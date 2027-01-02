//! The analyser against the rules on the form of a declaration: what
//! the grammar admits and a rule rejects. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{body, check, check_broken, module};
use hgl_analyser::hir::{Callee, ExprKind, PackKey, walk_statements};
use hgl_analyser::{Argument, Detail, Scalar, Type};

/// No lines.
const NONE: [&str; 0] = [];

/// FN-18: functions and native declarations take their configuration
/// by name in braces. EXPR-10 also lets a brace name an ordinary or
/// generic value parameter. UNIT-8 allows any order in the braces.
#[test]
fn configuration_parameters_bind_in_their_braces() {
    let checked = module(concat!(
        "const fn mix<const scale: i64 = 2>{offset: i64 = 1, base: i64}(value: i64) -> i64 => scale * value + base + offset\n",
        "native const fn native_mix{const increment_by: i64}(value: i64) -> i64\n",
        "const fn bare() -> i64 => mix{base: 1, value: 2, scale: 3}()\n",
        "const fn typed() -> i64 => mix<4>{base: 5}(6)\n",
        "const fn native_call() -> i64 => native_mix{increment_by: 2}(7)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-18: a required configuration parameter must be supplied by name
/// in braces. EXPR-2 still detects duplicate ordinary arguments.
#[test]
fn configuration_parameters_are_neither_positional_nor_parenthesized() {
    let checked = module(concat!(
        "const fn configured{a: i64}(b: i64 = 10) -> i64 => a + b\n",
        "const fn two(x: i64, y: i64 = 5) -> i64 => x + y\n",
        "const fn missing() -> i64 => configured(2)\n",
        "const fn by_position() -> i64 => configured(1, 2)\n",
        "const fn by_name() -> i64 => configured(a: 1)\n",
        "const fn duplicate() -> i64 => two{x: 1}(2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 type/argument.missing FN-18",
            "m.hgl:5:34 type/argument.missing FN-18",
            "m.hgl:5:48 type/argument.unexpected EXPR-2",
            "m.hgl:6:30 type/argument.missing FN-18",
            "m.hgl:6:41 name/argument.unknown FN-18",
            "m.hgl:7:36 name/argument.duplicate EXPR-2",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-10 preserves the positional argument rules of intrinsic forms.
#[test]
fn positional_intrinsics_reject_named_configuration() {
    let checked = module(concat!(
        "const fn tagged() -> result<i64, error> => ok{ignored: 9}(2)\n",
        "fn selected(value: i64) -> i64 {\n",
        "    when {\n",
        "        if (valid{ignored: 9}(value)) { return 1 }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:47 name/argument.unknown EXPR-10",
            "m.hgl:5:19 name/argument.unknown EXPR-10",
        ],
        "{}",
        checked.report
    );
}

/// FN-18 forbids parameter modes and name collisions in configuration.
/// UNIT-8 checks the ordering of omittable parameters in parentheses.
#[test]
fn configuration_declarations_reject_forbidden_modes_and_names() {
    let checked = module(concat!(
        "const fn marked{ref low: i64, var rising: i64, items: ...i64, op: const fn(i64) -> i64}() {}\n",
        "const fn clash{both: i64}(both: i64) -> i64 => both\n",
        "const fn generic<const size: i64>{size: i64}(value: i64) -> i64 => value\n",
        "const fn order{maybe: i64 = 2}(x: i64 = 1, y: i64) -> i64 => x + y\n",
        "const fn guarded{const threshold: i64}(value: i64) -> i64 requires threshold == 0 => value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:17 function-kind/parameter.configuration FN-18",
            "m.hgl:2:31 function-kind/parameter.configuration FN-18",
            "m.hgl:2:55 function-kind/parameter.configuration FN-18",
            "m.hgl:2:67 function-kind/parameter.configuration FN-18",
            "m.hgl:3:27 name/name.duplicate UNIT-5",
            "m.hgl:4:35 name/name.duplicate UNIT-5",
            "m.hgl:5:44 type/default.order UNIT-8",
            "m.hgl:6:68 type/type.not_a_type UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// FN-18, ERR-9: a configuration entry the parser could not place keeps its
/// written origin, so a pack the list recovered still reports at its
/// ellipsis after the parser's report (#1526). A valid braced configuration
/// is unchanged.
#[test]
fn a_recovered_configuration_entry_keeps_its_fn18_report() {
    let checked = check_broken(&[("m.hgl", "module m\nconst fn f{...}() -> i64 => 0\n")]);
    assert_eq!(checked.front_end_findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.front_end_findings[0].code,
        "parse/syntax.expected_token"
    );
    assert_eq!(checked.front_end_findings[0].at, "m.hgl:2:12");
    assert_eq!(checked.front_end_findings[0].primary, "...");
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:12 function-kind/parameter.configuration FN-18"],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].primary, "...");

    let valid = check(&[(
        "m.hgl",
        "module m\nconst fn g{offset: i64 = 1}() -> i64 => offset\n",
    )]);
    assert_eq!(valid.summary(), NONE, "{}", valid.report);
}

/// TYPE-9, ERR-9: a missing key or payload leaves the written one in its
/// own slot, so the surviving type is not read as the missing one (#1490).
/// A float is no dictionary key; as the value it is fine.
#[test]
fn a_missing_type_operand_does_not_shift_the_surviving_one() {
    let checked = check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn dict_value(x: dict<, f64>) -> i64 => 0\n",
            "const fn result_error(x: result<f64, >) -> i64 => 0\n",
            "const fn result_value(x: result<, f64>) -> i64 => 0\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 3, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // TYPE-13: with the value missing, `f64` stays the error payload.
    let module = checked.program.module("m").expect("the module");
    let parameter = |index: usize| {
        let Detail::Callable(signature) = &module.details[index] else {
            panic!("expected a callable");
        };
        signature.parameters[0].ty.clone()
    };
    let f64 = Type::Scalar(Scalar::F64);
    assert_eq!(
        parameter(2),
        Type::Result {
            value: Box::new(Type::Unknown),
            error: Box::new(f64.clone()),
        }
    );
    assert_eq!(
        parameter(1),
        Type::Result {
            value: Box::new(f64),
            error: Box::new(Type::Unknown),
        }
    );
}

/// TYPE-11, ERR-9: a missing maximum leaves the minimum in its own slot, so
/// it is not read as the maximum and bounded by it (#1490).
#[test]
fn a_missing_window_maximum_does_not_make_the_minimum_the_maximum() {
    let broken = check_broken(&[("m.hgl", "module m\nfn f(w: rolling_window<f64, , 0s>) {}\n")]);
    assert_eq!(broken.front_end_errors, 1, "{}", broken.report);
    assert_eq!(broken.summary(), NONE, "{}", broken.report);
    // The first comma missing: the minimum is still the minimum.
    let unseparated = check_broken(&[(
        "m.hgl",
        "module m\nfn f(w: rolling_window<f64 5s, 0s>) {}\n",
    )]);
    assert_eq!(unseparated.front_end_errors, 1, "{}", unseparated.report);
    assert_eq!(unseparated.summary(), NONE, "{}", unseparated.report);
    // A surviving minimum is judged by itself.
    let bad = check_broken(&[(
        "m.hgl",
        "module m\nfn f(w: rolling_window<f64, , \"bad\">) {}\n",
    )]);
    assert_eq!(
        bad.summary(),
        ["m.hgl:2:31 type/rolling_window.size_kind TYPE-11"],
        "{}",
        bad.report
    );
    let accepted = check(&[(
        "m.hgl",
        "module m\nfn f(w: rolling_window<f64, 5s, 0s>) {}\n",
    )]);
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
}

/// TYPE-11, ERR-9: each size of a window is judged in its own slot, whether
/// the maximum is written, missing or an `Error` node, and whether the first
/// comma is written or missing (#1490). `KIND` and `BOUNDS` are the
/// catalogued codes; a case lists the findings with the text each is at.
#[test]
fn a_windows_sizes_are_judged_each_in_their_own_slot() {
    const KIND: &str = "type/rolling_window.size_kind";
    const BOUNDS: &str = "type/rolling_window.size_bounds";
    let bad = "\"bad\"";
    let cases: [(&str, &[(&str, &str)]); 19] = [
        // The maximum written, the comma written.
        ("f64, 5s, 0s", &[]),
        ("f64, 5s, \"bad\"", &[(KIND, bad)]),
        ("f64, 5s, -1s", &[(BOUNDS, "-1s")]),
        // The maximum missing.
        ("f64, , 0s", &[]),
        ("f64, , \"bad\"", &[(KIND, bad)]),
        ("f64, , -1s", &[(BOUNDS, "-1s")]),
        ("f64, , 0", &[(BOUNDS, "0")]),
        // The first comma missing: the parser reads the maximum all the same.
        ("f64 5s, 0s", &[]),
        ("f64 5s, \"bad\"", &[(KIND, bad)]),
        ("f64 5s, -1s", &[(BOUNDS, "-1s")]),
        // The maximum an `Error` node, the comma missing.
        ("f64 1 ..< 2, 0s", &[]),
        ("f64 1 ..< 2, \"bad\"", &[(KIND, bad)]),
        ("f64 1 ..< 2, -1s", &[(BOUNDS, "-1s")]),
        ("f64 1 ..< 2, 0", &[(BOUNDS, "0")]),
        // The type missing before the maximum, which keeps its slot.
        ("5s, 0s", &[]),
        ("5s, -1s", &[(BOUNDS, "-1s")]),
        // The first comma missing and the minimum begun but not written.
        ("f64 5s, ", &[]),
        // Ticks: a positive maximum and a minimum of one.
        ("f64, 5, 0", &[(BOUNDS, "0")]),
        ("f64, 5, 1", &[]),
    ];
    for (arguments, expected) in cases {
        let checked = check_broken(&[(
            "m.hgl",
            &format!("module m\nfn f(w: rolling_window<{arguments}>) {{}}\n"),
        )]);
        let found: Vec<(&str, &str)> = checked
            .findings
            .iter()
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(found, expected, "{arguments}\n{}", checked.report);
    }
}

/// TYPE-11, ERR-9: a recovered window is read once, whether it stands in a
/// list, a callback's input or a callback's result (#1490).
#[test]
fn a_recovered_window_in_another_type_is_reported_once() {
    let window = "rolling_window<f64, 1 ..< 2, \"bad\">";
    for source in [
        format!("fn f(w: list<{window}>) {{}}\n"),
        format!("fn f(cb: fn({window}) -> i64) {{}}\n"),
        format!("fn f(cb: fn() -> {window}) {{}}\n"),
        format!("fn f(w: {window}) {{}}\n"),
    ] {
        let checked = check_broken(&[("m.hgl", &format!("module m\n{source}"))]);
        let found: Vec<(&str, &str)> = checked
            .findings
            .iter()
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(
            found,
            [("type/rolling_window.size_kind", "\"bad\"")],
            "{source}{}",
            checked.report
        );
    }
}

/// FN-1, ERR-9: a recovered type is judged where its slot puts it, so a
/// window with a malformed size is still no ordinary value type in a
/// `const` parameter or a value function's result, and is reported once.
#[test]
fn a_recovered_signature_type_keeps_its_slots_value_rules() {
    for source in [
        "fn f(const w: rolling_window<f64, 1 ..< 2, 0s>) {}\n",
        "const fn g() -> rolling_window<f64, 1 ..< 2, 0s> => 0\n",
    ] {
        let checked = check_broken(&[("m.hgl", &format!("module m\n{source}"))]);
        let ordinary: Vec<_> = checked
            .findings
            .iter()
            .filter(|finding| finding.rule == "FN-1")
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            ordinary,
            ["type/type.not_ordinary"],
            "{source}{}",
            checked.report
        );
    }
}

/// FN-8: "`...T` captures the positional ones ... `...{Fields}` captures
/// the named ones, each under its source name, where `Fields` is a
/// declared type pack."
#[test]
fn pack_parameters_are_accepted_in_their_forms() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn same<T>(first: T, rest: ...T{1:*}) {}\n",
            "fn each<...Ts>(rest: ...Ts) {}\n",
            "fn named<...Fields>(const size: i64, fields: ...{Fields}{2}) {}\n",
            // UNIT-8: a `const` parameter may have a default; a temporal
            // one may not.
            "fn both<T, ...Fields>(const first: T = seed(), rest: ...T, fields: ...{Fields}) {}\n",
            "operator fuse<...Ts{2:8}>(parts: ...Ts) -> str\n",
            "native fn collect<T>(items: ...T) -> list<T>\n",
            "const fn seed() -> i64 => 1\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE);
}

/// FN-8: the second pack of either kind is reported at its name. A
/// declaration may have one positional and one named pack together.
#[test]
fn a_declaration_accepts_one_pack_of_each_kind() {
    let checked = module(concat!(
        "const fn either(a: ...i64{0:1}, b: ...i64{0:1}) -> i64 => 0\n",
        "const fn named_twice<...Fs, ...Gs>(a: ...{Fs}, b: ...{Gs}) -> i64 => 0\n",
        "const fn both<...Fields>(items: ...i64, named: ...{Fields}) -> i64 => 0\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:33 type/pack.duplicate FN-8",
            "m.hgl:3:48 type/pack.duplicate FN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6, GEN-22: a fixed parameter cannot replace a pack. A pack with
/// cardinality one is legal, including in a candidate with configuration.
#[test]
fn a_candidate_keeps_the_operator_pack_slot() {
    let checked = module(concat!(
        "operator first_of<T>(values: ...T{1:*}) -> T\n",
        "impl const fn first_of(values: i64) -> i64 => values\n",
        "impl const fn first_of(values: ...i64{1}) -> i64 => 0\n",
        "operator configured{offset: i64 = 1}(items: ...i64) -> i64\n",
        "impl const fn configured{extra: i64 = 2, offset: i64}(item: i64) -> i64 => item\n",
        "impl const fn configured{extra: i64 = 2, offset: i64}(items: ...i64{1}) -> i64 => offset\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:24 operator/impl.pack GEN-6",
            "m.hgl:6:55 operator/impl.pack GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6, GEN-23: a public const parameter or callback keeps its mode.
#[test]
fn a_candidate_keeps_the_operators_parameter_modifiers() {
    let checked = module(concat!(
        "operator at(arg: i64, const n: i64) -> i64\n",
        "impl const fn at(arg: i64, n: i64) -> i64 => arg + n\n",
        "operator apply(f: const fn(i64) -> i64, x: i64) -> i64\n",
        "impl fn apply(f: fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:28 operator/impl.parameter GEN-6",
            "m.hgl:5:15 operator/impl.parameter GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6b.1, GEN-6b.2, GEN-23: a candidate that takes a parameter as another
/// type than its operator gives it rejects where it is declared, uncalled.
#[test]
fn a_candidate_with_another_parameter_type_rejects_where_it_is_declared() {
    for (text, at) in [
        // A type written by the operator, and an `any` that is narrowed.
        (
            "operator p(value: i64) -> i64\nimpl fn p(value: str) -> i64 => 1\n",
            "3:11",
        ),
        (
            "operator pick<R>(value: any) -> R\nimpl fn pick(value: i64) -> i64 => value + 1\n",
            "3:14",
        ),
        (
            "operator pick<R>(value: any) -> R\nimpl fn pick<T>(value: T) -> T => value\n",
            "3:17",
        ),
        // An operator of core.
        (
            "struct Flag { on: bool }\nimpl const fn and_(lhs: Flag, rhs: Flag) -> bool => lhs.on && rhs.on\n",
            "3:20",
        ),
        // The operator's parameters in another order.
        (
            "operator solo<R>(f: fn(i64) -> R, a: i64) -> R\nimpl fn solo<R>(a: i64, f: fn(i64) -> R) -> R => f(a + 100)\n",
            "3:17",
        ),
        // TYPE-10: an extent is part of the type, in both directions.
        (
            "operator first<const N: i64>(xs: list<i64, N>) -> i64\nimpl const fn first(xs: list<i64>) -> i64 => xs[0]\n",
            "3:21",
        ),
        (
            "operator first<T>(xs: list<T>) -> T\nimpl const fn first(xs: list<i64, 2>) -> i64 => xs[0]\n",
            "3:21",
        ),
        // One generic parameter bound to two types (#679).
        (
            "operator q<T>(a: T, b: T) -> str\nimpl const fn q(a: i64, b: str) -> str => b\n",
            "3:25",
        ),
        (
            "operator q<T>(a: T, b: T) -> i64 requires T in {i64}\nimpl const fn q(a: i64, b: str) -> i64 => a\n",
            "3:25",
        ),
        (
            "operator q<T>(a: T, b: T) -> i64\nimpl const fn q<U, V>(a: U, b: V) -> i64 => 1\n",
            "3:29",
        ),
        (
            "operator q<T>(pair: tuple<T, T>) -> i64\nimpl const fn q(pair: tuple<i64, str>) -> i64 => 1\n",
            "3:17",
        ),
        (
            "operator q<T>(xs: list<T>) -> i64\nimpl const fn q(xs: i64) -> i64 => xs\n",
            "3:17",
        ),
        // GEN-2b: a generic value and an input, or another such value, that
        // say two types of one generic parameter (#4796).
        (
            "operator only<const v: T, T>(x: T) -> i64\nimpl const fn only<const v: f64>(x: i64) -> i64 => 1\n",
            "3:26",
        ),
        (
            "operator only<const v: T, T>(x: T) -> i64\nimpl const fn only<const v: f64, U>(x: U) -> i64 => 1\n",
            "3:26",
        ),
        (
            "operator only<const v: list<T>, T>(x: T) -> i64\nimpl const fn only<const v: list<str>>(x: i64) -> i64 => 1\n",
            "3:26",
        ),
        (
            "operator only<const v: T, const w: T, T>(x: i64) -> i64\nimpl const fn only<const v: i64, const w: f64>(x: i64) -> i64 => 1\n",
            "3:40",
        ),
        // A generic value of a type that the operator writes (#5423).
        (
            "operator only<const v: i64>(x: i64) -> i64\nimpl const fn only<const v: f64>(x: i64) -> i64 => 1\n",
            "3:26",
        ),
        (
            "operator only<const v: list<i64>>(x: i64) -> i64\nimpl const fn only<const v: list<str>>(x: i64) -> i64 => 1\n",
            "3:26",
        ),
        (
            "operator only<const v: bool>(x: i64) -> i64\nimpl const fn only<U, const v: U>(x: i64) -> i64 => 1\n",
            "3:29",
        ),
        (
            "operator only<const v: i64>(x: i64) -> i64\nimpl const fn only<const v: i64?>(x: i64) -> i64 => 1\n",
            "3:26",
        ),
        // GEN-3c: the condition says what the pack in the value's type is (#5649).
        (
            "operator only<const v: tuple<i64, str>>(x: i64) -> i64\nimpl const fn only<const v: tuple<...Ts>, ...Ts>(x: i64) -> i64 requires tuple<...Ts> == tuple<i64, bool> => 1\n",
            "3:26",
        ),
        // GEN-13b: a condition that states the type of a generic value, by its
        // name or built, from either side, and of several types none (#5649).
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == str => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires str == type(N) => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N, U>(x: U) -> i64 requires U == i64 && type(N) in {str} => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == list<i64> => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: list<i64>>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == list<str> => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) in {str, f64} => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == Mode => 1\nenum Mode { fast, slow }\n",
            "3:20",
        ),
        (
            "operator only<const N: T, T>(x: T) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == str => 1\n",
            "3:20",
        ),
        // GEN-3c, GEN-13b: every term holds, in any order, and terms that no
        // type meets leave no type of the operator's (#5649).
        (
            "operator only<const N: i64>(x: str) -> i64\nimpl const fn only<N, U>(x: U) -> i64 requires U == str && type(N) in {i64, str} && type(N) == U => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: str) -> i64\nimpl const fn only<N, U>(x: U) -> i64 requires type(N) == U && type(N) in {i64, str} && U == str => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == str && type(N) == bool => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == i64 && type(N) == str => 1\n",
            "3:20",
        ),
        (
            "operator only<const N: i64?>(x: i64) -> i64\nimpl const fn only<N>(x: i64) -> i64 requires type(N) == i64 && type(N) == i64? => 1\n",
            "3:20",
        ),
        // A `U` that is the value's type is one type for the input too.
        (
            "operator only<const N: i64>(x: str) -> i64\nimpl const fn only<N, U>(x: U) -> i64 requires type(N) == U => 1\n",
            "3:26",
        ),
        // GEN-6b.1: no one type of `T` is among those of both values.
        (
            "operator only<const v: T, const w: T, T>(x: i64) -> i64\nimpl const fn only<v, w>(x: i64) -> i64 requires type(v) in {i64, str} && type(w) in {f64, bool} => 1\n",
            "3:23",
        ),
        // A nullable that the operator does not declare.
        (
            "operator p(value: i64) -> i64\nimpl const fn p(value: i64?) -> i64 => 1\n",
            "3:17",
        ),
        // The input and the result of a function type.
        (
            "operator act(f: const fn(i64) -> i64) -> i64\nimpl const fn act(f: const fn(str) -> i64) -> i64 => 1\n",
            "3:19",
        ),
        (
            "operator act(f: const fn(i64) -> i64) -> i64\nimpl const fn act(f: const fn(i64) -> str) -> i64 => 1\n",
            "3:19",
        ),
        // A configuration parameter, and a pack's element.
        (
            "operator set_to<T>{to: bool = false}(value: T) -> i64\nimpl const fn set_to{to: i64}(value: i64) -> i64 => to\n",
            "3:22",
        ),
        (
            "operator total(values: ...i64) -> i64\nimpl const fn total(values: ...str) -> i64 => 1\n",
            "3:21",
        ),
        // GEN-6b.4 names `any`, and an `any?` is another type.
        (
            "operator p(value: i64) -> i64\nimpl const fn p(value: any?) -> i64 => 1\n",
            "3:17",
        ),
        // GEN-3: a condition makes the candidate's own type another one.
        (
            "operator p(value: i64) -> i64\nimpl const fn p<U>(value: U) -> i64 requires U == str => 1\n",
            "3:20",
        ),
        // GEN-10: a pack that nothing decides leaves the tuple a tuple.
        (
            "operator p<...Ps>(x: tuple<...Ps>) -> i64\nimpl const fn p(x: str) -> i64 => 1\n",
            "3:17",
        ),
        // GEN-17: the candidate's callback says what `Ps[pos_zero]` is.
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[pos_zero]) -> i64\nimpl const fn p(f: const fn(i64) -> bool, x: str) -> i64 => 1\n",
            "3:43",
        ),
        // GEN-17a: a named input has no position, and a written callback has no
        // member beyond its inputs, whatever takes it.
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[pos_zero]) -> i64\nimpl const fn p(f: const fn(item: i64) -> bool, x: i64) -> i64 => 1\n",
            "3:49",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[pos_one]) -> i64\nimpl const fn p(f: const fn(i64) -> bool, x: any) -> i64 => 1\n",
            "3:43",
        ),
        // GEN-17: two callbacks that reflect one pack take the same inputs.
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> i64\nimpl const fn p(f: const fn(i64) -> bool, g: const fn(str) -> bool) -> i64 => 1\n",
            "3:43",
        ),
        // GEN-17: a callback that is written whole decides the pack. A pack of
        // the candidate beside it is another type, as `U` beside `i64` is, in a
        // callback, with bounds or without, and in a tuple.
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> i64\nimpl const fn p<...Qs>(f: const fn(i64) -> bool, g: const fn(...{Qs}) -> bool) -> i64 => 1\n",
            "3:50",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> i64\nimpl const fn p<...Qs>(f: const fn(i64) -> bool, g: const fn(...{Qs}{2}) -> bool) -> i64 => 1\n",
            "3:50",
        ),
        (
            "operator p<...Ps>(x: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> i64 requires Ps[pos_zero] == i64\nimpl const fn p<...Qs>(x: tuple<...Qs>, f: const fn(str) -> bool) -> i64 => 1\n",
            "3:24",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> i64\nimpl const fn p<...Qs>(f: const fn(i64, ...{Qs}) -> bool, g: const fn(...{Qs}) -> bool) -> i64 => 1\n",
            "3:59",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[pos_one]) -> i64\nimpl const fn p(f: const fn(i64) -> bool, x: any) -> i64 => 1\n",
            "3:43",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, x: tuple<...Ps>) -> i64\nimpl const fn p(f: const fn(i64) -> bool, x: tuple<str>) -> i64 => 1\n",
            "3:17",
        ),
        // GEN-17a: the first callback names the entries.
        (
            "const label: str = \"b\"\noperator p<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool, x: Ps[label]) -> i64\nimpl const fn p(f: const fn(a: i64) -> bool, g: const fn(b: i64) -> bool, x: i64) -> i64 => 1\n",
            "4:75",
        ),
        // GEN-10: no split gives the `i64` between two packs, and one pack has
        // one sequence.
        (
            "operator p<...As, ...Bs>(x: tuple<...As, i64, ...Bs>) -> i64\nimpl const fn p(x: tuple<str>) -> i64 => 1\n",
            "3:17",
        ),
        (
            "operator p<...As, ...Bs>(x: tuple<...As, i64, ...Bs>) -> i64\nimpl const fn p(x: tuple<str, bool>) -> i64 => 1\n",
            "3:17",
        ),
        (
            "operator p<...As, ...Bs>(x: tuple<...As, bool, ...Bs, ...As>) -> i64\nimpl const fn p(x: tuple<str, bool, i64, f64>) -> i64 => 1\n",
            "3:17",
        ),
        // GEN-6b.1: one binding of both packs has to fit all the inputs.
        (
            "operator p<...As, ...Bs>(x: tuple<...As, ...Bs>, y: tuple<...As, ...Bs>) -> i64\nimpl const fn p(x: tuple<i64>, y: tuple<str>) -> i64 => 1\n",
            "3:32",
        ),
        (
            "operator p<...As, ...Bs>(x: tuple<...As, ...Bs>, y: list<tuple<...Bs, ...As>>) -> i64\nimpl const fn p(x: tuple<i64, str>, y: list<tuple<i64, i64>>) -> i64 => 1\n",
            "3:37",
        ),
        // GEN-10c: no split gives both packs two types, and a pack alone has
        // no fewer than its operator admits.
        (
            "operator p<...As{2}, ...Bs{2}>(x: tuple<...As, ...Bs>) -> i64\nimpl const fn p(x: tuple<str>) -> i64 => 1\n",
            "3:17",
        ),
        (
            "operator p<...As{2}>(x: tuple<...As>) -> i64\nimpl const fn p(x: tuple<str>) -> i64 => 1\n",
            "3:17",
        ),
        // GEN-10c: one pack of the candidate has one width in all its places.
        (
            "operator p<...As{1}, ...Bs{2}>(x: tuple<...As, ...Bs>) -> i64\nimpl const fn p<...Qs>(x: tuple<...Qs, ...Qs>) -> i64 => 1\n",
            "3:24",
        ),
        (
            "operator p<...As{1}, ...Bs{2}>(x: tuple<...As>, y: tuple<...Bs>) -> i64\nimpl const fn p<...Qs>(x: tuple<...Qs>, y: tuple<...Qs>) -> i64 => 1\n",
            "3:41",
        ),
        // GEN-17b: a member of a pack that a tuple gives, whole or by its only
        // split.
        (
            "operator p<...As{1:*}>(x: tuple<...As>, y: As[pos_zero]) -> i64\nimpl const fn p(x: tuple<str>, y: i64) -> i64 => 1\n",
            "3:32",
        ),
        (
            "operator p<...As{1:*}, ...Bs>(x: tuple<...As, i64, ...Bs>, y: As[pos_zero]) -> i64\nimpl const fn p(x: tuple<str, i64, bool>, y: i64) -> i64 => 1\n",
            "3:43",
        ),
        // GEN-10c: a pack of one width does not hide the entry after it, and
        // its own member is no other type.
        (
            "operator p<...Ps{2}>(x: tuple<...Ps>, y: Ps[pos_one]) -> i64\nimpl const fn p<...Qs{1}>(x: tuple<...Qs, i64>, y: str) -> i64 => 1\n",
            "3:49",
        ),
        (
            "operator p<...Ps{2}>(x: tuple<...Ps>, y: Ps[pos_zero]) -> i64\nimpl const fn p<...Qs{1}>(x: tuple<...Qs, i64>, y: str) -> i64 => 1\n",
            "3:49",
        ),
        // The first type of a pack that has at least one.
        (
            "operator p<...Ps{1:*}>(x: tuple<...Ps>, y: Ps[pos_zero]) -> i64\nimpl const fn p<...Qs{1:*}>(x: tuple<...Qs, i64>, y: str) -> i64 => 1\n",
            "3:51",
        ),
        // GEN-3c: the candidate's condition says what its callback takes.
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> i64\nimpl const fn p<...Qs>(f: const fn(i64) -> bool, g: const fn(...{Qs}) -> bool) -> i64 requires tuple<...Qs> == tuple<str> => 1\n",
            "3:50",
        ),
        // A parameter that the candidate leaves out.
        (
            "operator two(a: i64, b: i64) -> i64\nimpl const fn two(a: i64) -> i64 => a\n",
            "3:15",
        ),
    ] {
        let checked = module(&format!(
            "{text}const pos_zero: i64 = 0\nconst pos_one: i64 = 1\n"
        ));
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:{at} operator/impl.parameter GEN-6")],
            "{text}{}",
            checked.report
        );
    }
}

/// GEN-6b.3, GEN-6b.4, GEN-6c.2, GEN-6d.2: what a candidate may write that
/// is no other type than its operator's.
#[test]
fn a_candidate_binds_the_operators_generic_parameters() {
    let checked = module(concat!(
        "operator pick<T, R>(value: T) -> R\n",
        "impl fn pick(value: i64) -> i64 => value\n",
        "impl fn pick(value: any) -> i64 => 1\n",
        "impl fn pick<V>(value: list<V>) -> V => value[0]\n",
        "operator fixed(value: i64) -> i64\n",
        "impl const fn fixed(value: any) -> i64 => 2\n",
        // A nullable taken as required, and two readings of one `T`.
        "operator choose<T>(value: T, zero: T? = null) -> T\n",
        "impl const fn choose(value: i64, zero: i64) -> i64 => zero\n",
        "impl const fn choose(value: f64?, zero: f64?) -> f64? => zero\n",
        // An `any` beside the type that the other parameter binds.
        "operator same<T>(a: T, b: T) -> i64\n",
        "impl const fn same(a: any, b: i64) -> i64 => b\n",
        "impl const fn same<U, V>(a: U, b: V) -> i64 requires U == str && V == str => 1\n",
        "operator visit<R>(f: fn(i64) -> R, a: i64) -> R\n",
        "impl fn visit(f: fn(i64), a: i64) { f(a) }\n",
        // A condition, and a callback, that give the operator's type.
        "operator plain(value: i64) -> i64\n",
        "impl const fn plain<U>(value: U) -> i64 requires U == i64 => 1\n",
        // GEN-17a,b: pack_member takes an identifier even for a position.
        "const pos_zero: i64 = 0\n",
        "const pos_one: i64 = 1\n",
        "const end_one: i64 = -1\n",
        "const end_two: i64 = -2\n",
        "operator first<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[pos_zero]) -> i64\n",
        "impl const fn first(f: const fn(i64) -> bool, x: i64) -> i64 => x\n",
        "operator both<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> i64) -> i64\n",
        "impl const fn both(f: const fn(i64) -> bool, g: const fn(i64) -> i64) -> i64 => 1\n",
        // GEN-17a, FN-17b.2: the first callback names the entries, and the
        // function given is free to name one that it leaves unnamed.
        "const label: str = \"a\"\n",
        "operator named<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool, x: Ps[label]) -> i64\n",
        "impl const fn named(f: const fn(a: i64) -> bool, g: const fn(b: i64) -> bool, x: i64) -> i64 => x\n",
        "impl const fn named(f: const fn(str) -> bool, g: const fn(str) -> bool, x: str) -> i64 => 1\n",
        "operator split<...As, ...Bs>(x: tuple<...As, i64, ...Bs>) -> i64\n",
        "impl const fn split(x: tuple<str, i64, bool>) -> i64 => 1\n",
        "operator turned<...As, ...Bs>(x: tuple<...As, ...Bs>, y: list<tuple<...Bs, ...As>>) -> i64\n",
        "impl const fn turned(x: tuple<i64, str>, y: list<tuple<str, i64>>) -> i64 => 1\n",
        // One pack of the candidate, in a tuple and in a callback.
        "operator passed<...Ps>(x: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> tuple<...Ps>\n",
        "impl const fn passed<...Qs>(x: tuple<...Qs>, f: const fn(...{Qs}) -> bool) -> tuple<...Qs> => x\n",
        "operator passed_on<...Ps>(x: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> tuple<...Ps>\n",
        "impl const fn passed_on<...Qs>(x: tuple<i64, ...Qs>, f: const fn(i64, ...{Qs}) -> bool) -> tuple<i64, ...Qs> => x\n",
        "operator repeat<...As, ...Bs>(x: tuple<...As, bool, ...Bs, ...As>) -> i64\n",
        "impl const fn repeat(x: tuple<str, bool, i64, str>) -> i64 => 1\n",
        // GEN-10c: the bounds of both packs admit one split.
        "operator pairs<...As{2}, ...Bs{2}>(x: tuple<...As, ...Bs>) -> tuple<...As>\n",
        "impl const fn pairs(x: tuple<str, i64, bool, f64>) -> tuple<str, i64> => (x[0], x[1])\n",
        "operator even<...As{1}, ...Bs{1}>(x: tuple<...As, ...Bs>) -> i64\n",
        "impl const fn even<...Qs>(x: tuple<...Qs, ...Qs>) -> i64 => 1\n",
        // GEN-17b: a member of a pack that the only split of a tuple gives.
        "operator beside<...As{1:*}, ...Bs>(x: tuple<...As, i64, ...Bs>, y: As[pos_zero]) -> i64\n",
        "impl const fn beside(x: tuple<str, i64, bool>, y: str) -> i64 => 1\n",
        // GEN-10c, GEN-17a: the same members, from the start and from the end.
        "operator ends<...Ps{2}>(x: tuple<...Ps>, y: Ps[end_two], z: Ps[pos_one], w: Ps[pos_zero]) -> i64\n",
        "impl const fn ends<...Qs{1}>(x: tuple<...Qs, i64>, y: Qs[pos_zero], z: i64, w: Qs[end_one]) -> i64 => z\n",
        "operator edges<...Ps{1:*}>(x: tuple<...Ps>, y: Ps[pos_zero], z: list<tuple<...Ps>>) -> i64\n",
        "impl const fn edges<...Qs{1:*}>(x: tuple<...Qs, i64>, y: Qs[pos_zero], z: list<tuple<...Qs, i64>>) -> i64 => 1\n",
        "operator last<...Ps{1:*}>(x: tuple<...Ps>, y: Ps[end_one]) -> i64\n",
        "impl const fn last<...Qs{1:*}>(x: tuple<i64, ...Qs>, y: Qs[end_one]) -> i64 => 1\n",
        "operator told<...Ps{2}>(x: tuple<...Ps>, y: Ps[pos_zero]) -> i64\n",
        "impl const fn told<...Qs{1}>(x: tuple<...Qs, i64>, y: str) -> i64 requires Qs[pos_zero] == str => 1\n",
        // GEN-3c: a condition that gives the callback the operator's inputs.
        "operator agreed<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> i64\n",
        "impl const fn agreed<...Qs>(f: const fn(i64) -> bool, g: const fn(...{Qs}) -> bool) -> i64 requires tuple<...Qs> == tuple<i64> => 1\n",
        "operator single(values: ...i64) -> i64\n",
        "impl const fn single(values: ...i64{1}) -> i64 => values[0]\n",
        "operator bump<T>(value: T, by: i64) -> i64\n",
        "impl const fn bump(var value: i64, const by: i64, twice: bool = false) -> i64 {\n",
        "    value += by\n",
        "    return value\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-6b.1, GEN-6d (#4796): a generic value binds the type parameter that its
/// type names, for the result too, and agrees with an input as another input
/// does.
#[test]
fn a_generic_value_binds_the_type_parameter_it_names() {
    let checked = module(concat!(
        "operator only<const v: T, T>(x: T) -> i64\n",
        "impl const fn only<const v: f64>(x: f64) -> i64 => 1\n",
        "impl const fn only<const v: U, U>(x: list<U>) -> i64 => 1\n",
        "impl const fn only<const v: str, U>(x: U) -> i64 requires U == str => 1\n",
        "impl const fn only<const v: bool>(x: any) -> i64 => 1\n",
        "impl const fn only(x: i64) -> i64 => 1\n",
        "operator kept<const v: T, T>(x: i64) -> T\n",
        "impl const fn kept<const v: f64>(x: i64) -> f64 => v\n",
        "operator held<const v: T, T>(x: i64) -> T\n",
        "impl const fn held<const v: str>(x: i64) -> i64 => x\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:26 operator/impl.parameter GEN-6",
            "m.hgl:11:45 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6b.1, GEN-6b.4, GEN-6e (#5423): a generic value of a type that the
/// operator writes is taken as that type, as required, or as `any`. An option
/// of the candidate alone has no other to agree with.
#[test]
fn a_generic_value_keeps_the_type_its_operator_writes() {
    let checked = module(concat!(
        "operator same<const v: i64, const w: list<str>>(x: i64) -> i64\n",
        "impl const fn same<const w: list<str>, const v: i64>(x: i64) -> i64 => v\n",
        "operator required<const v: i64?>(x: i64) -> i64\n",
        "impl const fn required<const v: i64>(x: i64) -> i64 => v\n",
        "operator boxed<const v: i64>(x: i64) -> i64\n",
        "impl const fn boxed<const v: any>(x: i64) -> i64 => 1\n",
        "operator left_out<const v: i64>(x: i64) -> i64\n",
        "impl const fn left_out<const own: f64 = 1.0>(x: i64) -> i64 => x\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3c, GEN-6b.1, GEN-13b (#5649): what the candidate's `requires` states
/// for a pack in the type of a generic value, or for the type of a value
/// written without one, is read before the value is compared.
#[test]
fn a_generic_value_has_the_type_its_requires_states() {
    let checked = module(concat!(
        "operator p<const v: tuple<i64, str>>(x: tuple<i64, str>) -> i64\n",
        "impl const fn p<const v: tuple<...Ts>, ...Ts>(x: tuple<...Ts>) -> i64 requires tuple<...Ts> == tuple<i64, str> => 1\n",
        "operator equal<const N: i64>(x: i64) -> i64\n",
        "impl const fn equal<N>(x: i64) -> i64 requires type(N) == i64 => 1\n",
        "operator listed<const N: i64>(x: i64) -> i64\n",
        "impl const fn listed<N>(x: i64) -> i64 requires type(N) in {str, i64} => 1\n",
        "operator built<const N: list<i64>>(x: i64) -> i64\n",
        "impl const fn built<N>(x: i64) -> i64 requires type(N) == list<i64> => 1\n",
        "operator required<const N: i64?>(x: i64) -> i64\n",
        "impl const fn required<N>(x: i64) -> i64 requires type(N) == i64 => 1\n",
        "operator stripped<const N: i64>(x: i64) -> i64\n",
        "impl const fn stripped<N>(x: i64) -> i64 requires type(N) == strip_null(i64?) => 1\n",
        "operator bound<const N: T, T>(x: T) -> i64\n",
        "impl const fn bound<N>(x: str) -> i64 requires type(N) == str => 1\n",
        // A term that need not hold, and one that says nothing of `N`'s type.
        "operator either<const N: i64>(x: i64) -> i64\n",
        "impl const fn either<N>(x: i64) -> i64 requires type(N) == str || type(N) == i64 => 1\n",
        "operator bare<const N: i64>(x: i64) -> i64\n",
        "impl const fn bare<N>(x: i64) -> i64 requires N == 1 => 1\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-6b.1, GEN-6b.5, GEN-6d, GEN-13b (#5649): of the types that a `requires`
/// lists for the values of a candidate, one choice has to be its operator's for
/// the inputs and the operator's `requires`. The result has to be the
/// operator's for each such choice.
#[test]
fn each_admitted_choice_of_listed_types_gives_the_operators_result() {
    for (operator, candidate, code) in [
        (
            "p<const v: T, const w: T, T>(x: i64) -> i64",
            "p<v, w>(x: i64) -> i64 requires type(v) in {i64, str} && type(w) in {str, f64} => 1",
            None,
        ),
        (
            "p<const v: T, const w: T, T>(x: T) -> i64",
            "p<v, w>(x: str) -> i64 requires type(v) in {i64, str} && type(w) in {f64, str} => 1",
            None,
        ),
        (
            "p<const N: str>(x: str) -> i64",
            "p<N, U>(x: U) -> i64 requires U == str && type(N) in {i64, str} && type(N) == U => 1",
            None,
        ),
        (
            "p<const v: T, T>(x: i64) -> T",
            "p<v>(x: i64) -> str requires type(v) in {i64, str} => \"a\"",
            Some("operator/impl.result GEN-6"),
        ),
        (
            "p<const v: T, T>(x: i64) -> T requires T in {str, bool}",
            "p<v>(x: i64) -> str requires type(v) in {i64, str} => \"a\"",
            None,
        ),
        (
            "p<const v: list<T>, T>(x: T) -> T",
            "p<v>(x: str) -> str requires type(v) in {list<i64>, list<str>} => x",
            None,
        ),
        // The value's type says what `U` is, which the input gives `T`.
        (
            "p<const N: T, T>(x: T) -> i64 requires T in {i64, bool}",
            "p<N, U>(x: U) -> i64 requires type(N) in {U} && type(N) == str => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<const N: T, T>(x: T) -> i64 requires T in {i64, bool}",
            "p<N, U>(x: U) -> i64 requires type(N) in {U} && type(N) == bool => 1",
            None,
        ),
        // An input taken as `any`, or a nullable, leaves the value's type open.
        (
            "p<const v: T, T>(x: T) -> i64",
            "p<v>(x: any) -> i64 requires type(v) in {i64, str} => 1",
            None,
        ),
        (
            "p<const v: T, T>(x: T?) -> i64",
            "p<v>(x: i64) -> i64 requires type(v) in {i64?, str} => 1",
            None,
        ),
        (
            "p<const v: T, T>(x: i64) -> T",
            "p<v>(x: i64) -> f64 requires type(v) in {i64, str} => 1.0",
            Some("operator/impl.result GEN-6"),
        ),
        (
            "p<const v: T, T>(x: i64) -> i64 requires T in {f64, bool}",
            "p<v>(x: i64) -> i64 requires type(v) in {i64, f64} => 1",
            None,
        ),
        (
            "p<const v: T, T>(x: i64) -> i64 requires T in {f64, bool}",
            "p<v>(x: i64) -> i64 requires type(v) in {i64, str} => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        // GEN-3c: the rest of the candidate's `requires` rules out a type.
        (
            "p<const v: T, T>(x: i64) -> T",
            "p<v>(x: i64) -> str requires type(v) in {i64, str} && !(type(v) == i64) => \"a\"",
            None,
        ),
        (
            "p<const v: T, T>(x: i64) -> T",
            "p<v>(x: i64) -> str requires type(v) in {i64, str} && !(type(v) == str) => \"a\"",
            Some("operator/impl.result GEN-6"),
        ),
        (
            "p<const v: T, S, T>(x: S) -> T",
            "p<v, U>(x: U) -> str requires type(v) in {i64, str} && type(v) == U && U in {str, bool} => \"a\"",
            None,
        ),
        (
            "p<const v: T, T>(x: T) -> i64",
            "p<v>(x: i64) -> i64 requires type(v) in {i64, str} && !(type(v) == i64) => 1",
            Some("operator/impl.parameter GEN-6"),
        ),
        // GEN-6d: so it does for a parameter that says the value's type.
        (
            "p<const v: T, S, T>(x: S) -> T",
            "p<v, U>(x: U) -> str requires type(v) in {U, str} && U in {i64, str} && !(type(v) == i64) => \"a\"",
            None,
        ),
        (
            "p<const v: T, S, T>(x: S) -> T",
            "p<v, U>(x: U) -> str requires type(v) in {U, str} && U in {i64, str} && !(type(v) == str) => \"a\"",
            Some("operator/impl.result GEN-6"),
        ),
        (
            "p<const N: i64, T>(x: T) -> i64",
            "p<N, U>(x: U) -> i64 requires type(N) in {U} && U in {i64, str} && !(U == i64) => 1",
            Some("operator/impl.parameter GEN-6"),
        ),
        (
            "p<const N: i64, T>(x: T) -> T",
            "p<N, U>(x: U) -> str requires type(N) == i64 && U in {i64, str} && !(U == i64) => \"a\"",
            None,
        ),
        // GEN-6b.5: the operator's `requires` asks for the value's type too.
        (
            "p<N>(x: i64) -> i64 requires type(N) in {str, bool}",
            "p<N>(x: i64) -> i64 requires type(N) == i64 => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<N>(x: i64) -> i64 requires type(N) in {str, bool}",
            "p<N>(x: i64) -> i64 requires type(N) in {i64, str} => 1",
            None,
        ),
        (
            "p<N, T>(x: T) -> i64 requires type(N) == T",
            "p<N, U>(x: U) -> i64 requires type(N) == i64 && U in {str, bool} => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<N, T>(x: T) -> i64 requires type(N) == T",
            "p<N, U>(x: U) -> i64 requires type(N) == i64 && U in {i64, bool} => 1",
            None,
        ),
        (
            "p<const N: i64?>(x: i64) -> i64 requires type(N) == i64?",
            "p<N>(x: i64) -> i64 requires type(N) == i64 => 1",
            None,
        ),
        // So it does for a type that the candidate writes. An `f64` takes `1`,
        // and an `i64?` too, which is an `i64` for the operator.
        (
            "p<N, M>(x: i64) -> i64 requires type(N) == i64 && type(M) == str",
            "p<N, const M: bool>(x: i64) -> i64 requires type(N) == i64 => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<N, M>(x: i64) -> i64 requires type(N) == i64 && type(M) == str",
            "p<N, const M: str>(x: i64) -> i64 requires type(N) == i64 => 1",
            None,
        ),
        (
            "p<M>(x: i64) -> i64 requires type(M) == str",
            "p<const M: f64>(x: i64) -> i64 => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<M>(x: i64) -> i64 requires type(M) == i64",
            "p<const M: f64>(x: i64) -> i64 => 1",
            None,
        ),
        (
            "p<M>(x: i64) -> i64 requires type(M) == i64",
            "p<const M: i64?>(x: i64) -> i64 => 1",
            None,
        ),
        (
            "p<M, T>(x: T) -> i64 requires type(M) == i64",
            "p<const M: U, U>(x: U) -> i64 requires U in {f64, bool} => 1",
            None,
        ),
        (
            "p<M, T>(x: T) -> i64 requires type(M) == str",
            "p<const M: U, U>(x: U) -> i64 requires U in {f64, bool} => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        // GEN-10: the pack in the value's type is the one that `x` gives.
        (
            "p<const v: tuple<...Ts>, ...Ts>(x: tuple<...Ts>) -> i64 requires type(v) == tuple<i64, bool>",
            "p<v>(x: tuple<i64, str>) -> i64 requires type(v) == tuple<i64, str> => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<const v: tuple<...Ts>, ...Ts>(x: tuple<...Ts>) -> i64 requires type(v) == tuple<i64, str>",
            "p<v>(x: tuple<i64, str>) -> i64 requires type(v) == tuple<i64, str> => 1",
            None,
        ),
        // GEN-6b.5: what the operator requires is no proof that it is met.
        (
            "p<const N: i64, T>(x: T) -> i64 requires T == str",
            "p<N, U>(x: U) -> i64 requires type(N) == i64 && U in {i64, bool} => 1",
            Some("operator/impl.requires GEN-6"),
        ),
        (
            "p<const N: i64, T>(x: T) -> i64 requires T == str",
            "p<N, U>(x: U) -> i64 requires type(N) == i64 && U in {i64, str} => 1",
            None,
        ),
    ] {
        let checked = module(&format!("operator {operator}\nimpl const fn {candidate}\n"));
        let found: Vec<_> = checked
            .summary()
            .iter()
            .filter_map(|line| Some(line.split_once(' ')?.1.to_string()))
            .collect();
        let expected: Vec<_> = code.into_iter().collect();
        assert_eq!(found, expected, "{candidate}: {}", checked.report);
    }
}

/// GEN-6b.1, GEN-13 (#5649): the limit on the choices that are compared hides
/// no value whose types are all others than its operator's, in any order, and
/// whether the operator writes its type or an input binds it. A nullable input
/// of another parameter leaves that type as it is.
#[test]
fn many_values_of_listed_types_hide_no_other_type() {
    for (ty, generics, nullable) in [
        ("i64", "", ["", ""]),
        ("T", ", T", ["", ""]),
        ("T", ", T, U", [", y: U?", ", y: i64?"]),
    ] {
        let [public_nullable, own_nullable] = nullable;
        for other in [0, 10, 11] {
            let values = |write: &dyn Fn(usize) -> String, separator: &str| {
                (0..11).map(write).collect::<Vec<_>>().join(separator)
            };
            let public = values(&|n| format!("const v{n}: {ty}"), ", ");
            let given = values(&|n| format!("v{n}"), ", ");
            let listed = |n| {
                if n == other {
                    "{str, bool}"
                } else {
                    "{i64, str}"
                }
            };
            let requires = values(&|n| format!("type(v{n}) in {}", listed(n)), " && ");
            let checked = module(&format!(
                "operator p<{public}{generics}>(x: {ty}{public_nullable}) -> i64\nimpl const fn p<{given}>(x: i64{own_nullable}) -> i64 requires {requires} => 1\n"
            ));
            let expected: Vec<_> = (other < 11)
                .then(|| format!("m.hgl:3:{} operator/impl.parameter GEN-6", 17 + 4 * other))
                .into_iter()
                .collect();
            assert_eq!(
                checked.summary(),
                expected,
                "{ty}{public_nullable}: {}",
                checked.report
            );
        }
    }
}

/// GEN-3c, GEN-6b.1, GEN-13 (#5649): a condition that leaves one of many values
/// only another type than its operator's rejects at that value.
#[test]
fn a_type_ruled_out_beside_many_values_rejects() {
    let values = |write: &dyn Fn(usize) -> String, separator: &str| {
        (0..11).map(write).collect::<Vec<_>>().join(separator)
    };
    let public = values(&|n| format!("const v{n}: i64"), ", ");
    let given = values(&|n| format!("v{n}"), ", ");
    let listed = values(&|n| format!("type(v{n}) in {{i64, str}}"), " && ");
    for (excluded, at) in [
        ("type(v0) == i64", 0),
        ("type(v10) == i64", 10),
        ("type(v0) == i64 && type(v10) == i64", 10),
    ] {
        let checked = module(&format!(
            "operator p<{public}>(x: i64) -> i64\nimpl const fn p<{given}>(x: i64) -> i64 requires {listed} && !({excluded}) => 1\n"
        ));
        let expected = format!("m.hgl:3:{} operator/impl.parameter GEN-6", 17 + 4 * at);
        assert_eq!(
            checked.summary(),
            [expected],
            "{excluded}: {}",
            checked.report
        );
    }
}

/// GEN-6b.1, GEN-6b.4, TYPE-14: a `T?` taken as `i64` beside a `T` taken as
/// `i64?` binds `T` to `i64?`. UNIT-8 permits either order in braces.
#[test]
fn a_nullable_input_never_hides_the_type_of_another() {
    for nullable_first in [true, false] {
        let list = |write: &dyn Fn(usize) -> [String; 2]| {
            (0..7)
                .flat_map(|n| {
                    let [nullable, plain] = write(n);
                    if nullable_first {
                        [nullable, plain]
                    } else {
                        [plain, nullable]
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let generics = (0..7)
            .map(|n| format!("T{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let public = list(&|n| [format!("a{n}: T{n}?"), format!("b{n}: T{n}")]);
        let given = list(&|n| [format!("a{n}: i64"), format!("b{n}: i64?")]);
        let checked = module(&format!(
            "operator many<{generics}>{{{public}}}() -> i64\nimpl const fn many{{{given}}}() -> i64 => 1\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// GEN-10, GEN-13: the number of ways to split a tuple over several packs does
/// not hide a fixed entry that no split gives.
#[test]
fn a_fixed_entry_after_many_packs_is_compared() {
    let entries = vec!["str"; 40].join(", ");
    for (generics, pattern) in [
        (
            "...As, ...Bs, ...Cs, ...Ds",
            "...As, ...Bs, ...Cs, ...Ds, i64",
        ),
        ("...As, ...Bs, ...Cs", "...As, ...Bs, ...Cs, ...As, i64"),
    ] {
        let program = |last: &str| {
            format!(
                "operator p<{generics}>(x: tuple<{pattern}>) -> i64\nimpl const fn p(x: tuple<{entries}, {last}>) -> i64 => 1\n"
            )
        };
        let checked = module(&program("str"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:17 operator/impl.parameter GEN-6"],
            "{pattern}: {}",
            checked.report
        );
        let checked = module(&program("i64"));
        assert_eq!(checked.summary(), NONE, "{pattern}: {}", checked.report);
    }
}

/// GEN-6b.5, GEN-17: the operator's condition is judged with the inputs that
/// the candidate's callback writes. A name that the callback leaves out is
/// still free (FN-17b.2).
#[test]
fn a_written_callback_honours_the_operators_requires() {
    for (requires, candidate, rejects) in [
        ("Ps[pos_zero] == i64", "p(f: const fn(str) -> bool)", true),
        ("Ps[pos_zero] == i64", "p(f: const fn(i64) -> bool)", false),
        (
            "Ps[pos_zero] == i64",
            "p<...Qs>(f: const fn(str, ...{Qs}) -> bool)",
            true,
        ),
        (
            "Ps[pos_zero] == i64",
            "p<...Qs>(f: const fn(i64, ...{Qs}) -> bool)",
            false,
        ),
        (
            "each T in types(Ps) { T == i64 }",
            "p(f: const fn(i64, str) -> bool)",
            true,
        ),
        (
            "\"a\" in arg_keys(Ps)",
            "p(f: const fn(b: i64) -> bool)",
            true,
        ),
        (
            "\"a\" in arg_keys(Ps)",
            "p(f: const fn(a: i64) -> bool)",
            false,
        ),
        (
            "\"a\" in arg_keys(Ps)",
            "p(f: const fn(i64) -> bool)",
            false,
        ),
    ] {
        let checked = module(&format!(
            "operator p<...Ps>(f: const fn(...{{Ps}}) -> bool) -> i64 requires {requires}\nimpl const fn {candidate} -> i64 => 1\nconst pos_zero: i64 = 0\n"
        ));
        let expected: &[&str] = if rejects {
            &["m.hgl:3:15 operator/impl.requires GEN-6"]
        } else {
            &[]
        };
        assert_eq!(
            checked.summary(),
            expected,
            "{requires}, {candidate}: {}",
            checked.report
        );
    }
}

/// GEN-6b.5, GEN-10: the operator's condition is judged with the packs that the
/// only split of a tuple gives. Where there are more, none is chosen.
#[test]
fn the_only_split_of_a_tuple_honours_the_operators_requires() {
    for (requires, given, rejects) in [
        ("tuple<...As> == tuple<i64>", "str, i64, bool", true),
        ("tuple<...As> == tuple<str>", "str, i64, bool", false),
        ("tuple<...Bs> == tuple<str>", "str, i64, bool", true),
        ("tuple<...As> == tuple<i64>", "i64, i64, i64", false),
    ] {
        let checked = module(&format!(
            "operator p<...As, ...Bs>(x: tuple<...As, i64, ...Bs>) -> i64 requires {requires}\nimpl const fn p(x: tuple<{given}>) -> i64 => 1\n"
        ));
        let expected: &[&str] = if rejects {
            &["m.hgl:3:15 operator/impl.requires GEN-6"]
        } else {
            &[]
        };
        assert_eq!(
            checked.summary(),
            expected,
            "{requires}, {given}: {}",
            checked.report
        );
    }
}

/// GEN-6b.4, GEN-6d, GEN-17: the result is judged with the types that the
/// parameters bind together, an `any` beside an `i64` and the member of a
/// written callback among them.
#[test]
fn an_input_that_binds_a_type_leaves_the_result_checked() {
    for (text, at) in [
        (
            "operator p<T>(a: T, b: T) -> T\nimpl const fn p(a: any, b: i64) -> str => \"bad\"\n",
            "3:36",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[pos_zero]) -> Ps[pos_zero]\nimpl const fn p(f: const fn(i64) -> bool, x: i64) -> str => \"bad\"\n",
            "3:54",
        ),
        (
            "operator p<...Ps>(f: const fn(...{Ps}) -> bool) -> tuple<...Ps>\nimpl const fn p(f: const fn(i64, i64) -> bool) -> tuple<i64, str> => (1, \"bad\")\n",
            "3:51",
        ),
        // GEN-10: one split of the tuple decides both packs.
        (
            "operator p<...As, ...Bs>(x: tuple<...As, i64, ...Bs>) -> tuple<...As>\nimpl const fn p(x: tuple<str, i64, bool>) -> tuple<bool> => (x[2],)\n",
            "3:46",
        ),
    ] {
        let checked = module(&format!("{text}const pos_zero: i64 = 0\n"));
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:{at} operator/impl.result GEN-6")],
            "{text}{}",
            checked.report
        );
    }
}

/// FN-15, GEN-6c: an operator may declare `var`, and a candidate that
/// leaves it out is reported where it does.
#[test]
fn a_public_var_is_kept_by_the_candidate() {
    let checked = module(concat!(
        "operator store_value(var target: i64, value: i64)\n",
        "impl const fn store_value(target: i64, value: i64) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:27 operator/impl.parameter GEN-6"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-6: a condition on an option does not restore a missing const
/// modifier. The value and native candidates reject where the condition
/// names it, as any that reads a parameter does.
#[test]
fn a_candidates_option_condition_does_not_replace_const() {
    let checked = module(concat!(
        "enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R, const zero: Zero = .ieee) -> O\n",
        "native impl const fn ratio(lhs: i64, rhs: i64, zero: Zero) -> f64\n",
        "    requires zero in {.ieee, .nan}\n",
        "impl const fn ratio(lhs: str, rhs: str, zero: Zero) -> str requires zero == .nan => lhs\n",
        "impl const fn ratio(lhs: bool, rhs: bool, zero: Zero) -> bool requires .nan == zero => lhs\n",
        "impl const fn ratio(lhs: f64, rhs: f64, zero: Zero) -> f64\n",
        "    requires zero in {.ieee, .nan} => lhs\n",
        "impl const fn ratio(lhs: f64, rhs: f64, zero: Zero) -> result<f64, error>\n",
        "    requires zero == .error => ok(lhs)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:14 type/type.not_a_type UNIT-10",
            "m.hgl:6:69 type/type.not_a_type UNIT-10",
            "m.hgl:7:80 type/type.not_a_type UNIT-10",
            "m.hgl:9:14 type/type.not_a_type UNIT-10",
            "m.hgl:11:14 type/type.not_a_type UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6: a candidate can add const, take a public callback as const in
/// value code, add var (FN-15), or take a public ordinary input as any.
#[test]
fn a_candidate_can_add_modifiers_or_take_any() {
    let checked = module(concat!(
        "operator at(arg: i64, n: i64) -> i64\n",
        "impl const fn at(arg: i64, const n: i64) -> i64 => arg + n\n",
        "operator apply(f: fn(i64) -> i64, x: i64) -> i64\n",
        "impl const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "operator pick(arg: i64) -> i64\n",
        "impl const fn pick(arg: any) -> i64 => 1\n",
        "operator assign(target: i64, value: i64)\n",
        "impl const fn assign(var target: i64, value: i64) { target = value }\n",
        "const fn inc(value: i64) -> i64 => value + 1\n",
        "const fn call() -> i64 {\n",
        "    var target = at(2, 3)\n",
        "    assign(target, apply(inc, target))\n",
        "    return target + pick(3)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-6: the candidate's declaration reports the result it contradicts
/// even when a generic caller or an explicit argument could select it.
#[test]
fn a_candidate_result_honours_its_operator() {
    let checked = module(concat!(
        "operator fixed<T>(value: T, flag: bool) -> T\n",
        "impl const fn fixed(value: i64, flag: bool) -> f64 => 2.5\n",
        "const fn through<T>(v: T) -> T requires fixed(T, bool) => fixed(v, true)\n",
        "test direct {\n    let value: i64 = 3\n    let x = fixed(value, true)\n}\n",
        "test generic {\n    let value: i64 = through(3)\n    assert value == 2\n}\n",
        "operator fx2<U, T>(flag: U, value: T) -> T\n",
        "impl const fn fx2(flag: bool, value: i64) -> f64 => 2.5\n",
        "test explicit {\n    let value: i64 = 3\n    let x = fx2<bool>(true, value)\n}\n",
        "operator element<T>(values: list<T>) -> T\n",
        "impl const fn element(values: list<str>) -> i64 => 0\n",
        "impl const fn element(values: list<i64>) -> i64 => 0\n",
    ));
    assert_eq!(
        checked
            .summary()
            .into_iter()
            .filter(|report| report.contains("operator/impl.result"))
            .collect::<Vec<_>>(),
        [
            "m.hgl:3:48 operator/impl.result GEN-6",
            "m.hgl:14:46 operator/impl.result GEN-6",
            "m.hgl:20:45 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
    assert!(checked.rejected);
}

/// GEN-6: a fixed result cannot acquire a failure or a null. An independent
/// output parameter may bind to the complete candidate result.
#[test]
fn candidate_results_refine_their_public_declaration() {
    let checked = module(concat!(
        "operator maybe(x: i64) -> i64\n",
        "impl const fn maybe(x: i64) -> i64? => null\n",
        "operator failed<T>(x: T) -> T\n",
        "impl const fn failed(x: i64) -> result<i64, error> => ok(x)\n",
        "operator present(x: i64) -> i64?\n",
        "impl const fn present(x: i64) -> i64 => x\n",
        "operator success<T>(x: T) -> result<T, error>\n",
        "impl const fn success(x: i64) -> i64 => x\n",
        "operator policy<I, O>(x: I) -> O\n",
        "impl const fn policy(x: i64) -> result<i64, error> => ok(x)\n",
        "operator bound<T>(x: T) -> T\n",
        "impl const fn bound<X>(x: X) -> result<X, error> => ok(x)\n",
        "operator required<T>(x: T) -> T\n",
        "impl const fn required<X>(x: X) -> X? => x\n",
    ));
    let failures: Vec<_> = checked.findings.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(failures, ["operator/impl.result"; 4], "{}", checked.report);
    assert!(checked.findings[0].message.contains("result `i64?`"));
    assert!(
        checked.findings[1]
            .message
            .contains("result `result<i64, error>`")
    );
}

/// GEN-6 and GEN-10: an exact homogeneous candidate pack supplies the
/// public tuple's element types even when it is nested in a result.
#[test]
fn a_homogeneous_candidate_binds_its_operator_tuple_pack() {
    let checked = module(concat!(
        "operator pair<...Ts>(values: ...Ts) -> tuple<...Ts>\n",
        "impl const fn pair(values: ...i64{2}) -> tuple<i64, i64> => (1, 2)\n",
        "operator nested<...Ts>(values: ...Ts) -> list<tuple<bool, ...Ts>>\n",
        "impl const fn nested(values: ...i64{2}) -> list<tuple<bool, i64, i64>> => [(true, 1, 2)]\n",
        "test pair_value { assert pair(10, 20) == (1, 2) }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-6 and GEN-10: a fixed homogeneous pack determines both the
/// result's tuple length and the type of each element.
#[test]
fn a_homogeneous_candidate_rejects_incompatible_tuple_results() {
    let checked = module(concat!(
        "operator short<...Ts>(values: ...Ts) -> tuple<...Ts>\n",
        "impl const fn short(values: ...i64{2}) -> tuple<i64> => (1,)\n",
        "operator mixed<...Ts>(values: ...Ts) -> tuple<...Ts>\n",
        "impl const fn mixed(values: ...i64{2}) -> tuple<i64, f64> => (1, 2.0)\n",
    ));
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    for finding in &checked.findings {
        assert_eq!(finding.code, "operator/impl.result", "{}", checked.report);
        assert!(
            finding.message.ends_with("result `tuple<i64, i64>`"),
            "{}",
            checked.report
        );
    }
}

/// GEN-6: a candidate has a result when its operator has one.
#[test]
fn a_candidate_declares_a_result_exactly_when_its_operator_does() {
    let checked = module(concat!(
        "operator missing<T>(value: T) -> T\n",
        "impl const fn missing(value: i64) {}\n",
        "operator extra<T>(value: T)\n",
        "impl const fn extra(value: i64) -> i64 => value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:15 operator/impl.result GEN-6",
            "m.hgl:5:36 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0].message.contains("declares no result")
            && checked.findings[0].message.ends_with("result `i64`"),
        "{}",
        checked.report
    );
}

/// GEN-6: a concrete candidate outside the operator's type set rejects
/// at its declaration even without a call. A generic candidate can remain
/// conditional, and a concrete member of the set is admitted.
#[test]
fn a_concrete_candidate_honours_its_operators_requires() {
    let checked = module(concat!(
        "operator admitted<T>(value: T) requires T in {i64, bool}\n",
        "impl const fn admitted(value: str) {}\n",
        "impl const fn admitted(value: bool) {}\n",
        "impl const fn admitted<T>(value: T) requires T in {i64, bool} {}\n",
        "operator items<T>(values: list<T>) requires T in {i64, bool}\n",
        "impl const fn items(values: list<str>) {}\n",
        "impl const fn items(values: list<i64>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:15 operator/impl.requires GEN-6",
            "m.hgl:7:15 operator/impl.requires GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6: a condition can test a value the candidate's input type binds.
#[test]
fn a_candidate_honours_requires_on_inferred_values() {
    let checked = module(concat!(
        "operator member<const N: i64>(x: list<i64, N>) requires N in {1, 2}\n",
        "impl const fn member(x: list<i64, 3>) {}\n",
        "impl const fn member(x: list<i64, 2>) {}\n",
        "operator equal<const N: i64>(x: list<i64, N>) requires N == 2\n",
        "impl const fn equal(x: list<i64, 3>) {}\n",
        "enum Zero { ieee, nan }\n",
        "struct Z<const z: Zero> {}\n",
        "operator choose<const z: Zero>(x: Z<z>) requires z == .nan\n",
        "impl const fn choose(x: Z<.ieee>) {}\n",
        "impl const fn choose(x: Z<.nan>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:15 operator/impl.requires GEN-6",
            "m.hgl:6:15 operator/impl.requires GEN-6",
            "m.hgl:10:15 operator/impl.requires GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6 and TYPE-10: both growing-list spellings give one type in a
/// result or in a requires set.
#[test]
fn growing_list_spelling_does_not_change_a_candidate_contract() {
    let checked = module(concat!(
        "operator values(value: i64) -> list<i64>\n",
        "impl const fn values(value: i64) -> list<i64, unbounded> => [value]\n",
        "operator allowed<T>(value: T) requires T in {list<i64>}\n",
        "impl const fn allowed(value: list<i64, unbounded>) {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-6: repeated bindings inside one parameter must agree before its
/// inferred type is used to report a result contradiction.
#[test]
fn a_result_contract_needs_consistent_input_bindings() {
    let checked = module(concat!(
        "operator pick<T>(pair: tuple<T, T>) -> T\n",
        "impl const fn pick(pair: tuple<i64, str>) -> str => \"chosen\"\n",
        "impl const fn pick(pair: tuple<i64, i64>) -> str => \"wrong\"\n",
    ));
    assert_eq!(
        checked
            .summary()
            .into_iter()
            .filter(|report| report.contains("operator/impl.result"))
            .collect::<Vec<_>>(),
        ["m.hgl:4:46 operator/impl.result GEN-6"],
        "{}",
        checked.report
    );
}

/// GEN-6 and GEN-17: corresponding reflected packs preserve a consistent
/// binding from a callback template's parameter and result.
#[test]
fn a_result_contract_checks_repeated_bindings_beside_reflected_packs() {
    let checked = module(concat!(
        "operator packed_bad<T, ...Ps>(f: const fn(T, ...{Ps}) -> T) -> T\n",
        "impl const fn packed_bad<...Qs>(f: const fn(i64, ...{Qs}) -> i64) -> str => \"wrong\"\n",
        "operator packed_ok<T, ...Ps>(f: const fn(T, ...{Ps}) -> T) -> T\n",
        "impl const fn packed_ok<...Qs>(f: const fn(i64, ...{Qs}) -> i64) -> i64 => 1\n",
        "operator packed_conflict<T, ...Ps>(f: const fn(T, ...{Ps}) -> T) -> T\n",
        "impl const fn packed_conflict<...Qs>(f: const fn(i64, ...{Qs}) -> f64) -> str => \"unproven\"\n",
        "operator plain_bad<T>(f: const fn(T) -> T) -> T\n",
        "impl const fn plain_bad(f: const fn(i64) -> i64) -> str => \"wrong\"\n",
        "const item: str = \"item\"\n",
        "const other: str = \"other\"\n",
        "operator packed_member<T, ...Ps>(f: const fn(T, list<Ps[item]>, ...{Ps}) -> T) -> T\n",
        "impl const fn packed_member<...Qs>(f: const fn(i64, list<Qs[item]>, ...{Qs}) -> i64) -> str => \"wrong\"\n",
        "operator packed_key_conflict<T, ...Ps>(f: const fn(T, list<Ps[item]>, ...{Ps}) -> T) -> T\n",
        "impl const fn packed_key_conflict<...Qs>(f: const fn(i64, list<Qs[other]>, ...{Qs}) -> i64) -> str => \"unproven\"\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:70 operator/impl.result GEN-6",
            "m.hgl:7:38 operator/impl.parameter GEN-6",
            "m.hgl:9:53 operator/impl.result GEN-6",
            "m.hgl:13:89 operator/impl.result GEN-6",
            "m.hgl:15:42 operator/impl.parameter GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6d, GEN-10d (condition 6) and GEN-30: the pack that a candidate's
/// tuple or struct gives its operator is a sequence of types in the
/// operator's result, and not one tuple type.
#[test]
fn a_result_contract_expands_a_pack_of_fixed_types() {
    let row = "struct Row<...Ts> { id: i64 }\n";
    for (operator, candidate) in [
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<A, B>(v: tuple<A, B>) -> tuple<A, B> => v",
        ),
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c(v: tuple<>) -> tuple<> => v",
        ),
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<A, ...Bs>(v: tuple<A, ...Bs>) -> tuple<A, ...Bs> => v",
        ),
        (
            "(v: tuple<bool, ...Ts>) -> tuple<...Ts>",
            "c<A, B>(v: tuple<bool, A, B>) -> tuple<A, B> => (v[1], v[2])",
        ),
        (
            "(v: tuple<...list<Ts>>) -> tuple<...Ts>",
            "c(v: tuple<list<i64>, list<str>>) -> tuple<i64, str> => (1, \"a\")",
        ),
        (
            "(v: tuple<...Ts>) -> tuple<...list<Ts>>",
            "c<A, B>(v: tuple<A, B>) -> tuple<list<A>, list<B>> => ([], [])",
        ),
        (
            "(v: tuple<...Ts>) -> tuple<bool, ...Ts>",
            "c<A, B>(v: tuple<A, B>) -> tuple<bool, A, B> => (true, v[0], v[1])",
        ),
        (
            "(v: tuple<...Ts>) -> list<tuple<...Ts>>",
            "c<A, B>(v: tuple<A, B>) -> list<tuple<A, B>> => [v]",
        ),
        (
            "(v: tuple<...Ts>) -> Row<...Ts>",
            "c<A, B>(v: tuple<A, B>) -> Row<A, B> => Row<A, B>(id: 1)",
        ),
        (
            "(v: Row<...Ts>) -> tuple<...Ts>?",
            "c<A, B>(v: Row<A, B>) -> tuple<A, B>? => null",
        ),
        (
            "(v: tuple<...Ts>, w: tuple<...Ts>) -> tuple<...Ts>",
            "c<A, B>(v: tuple<A, B>, w: tuple<A, B>) -> tuple<A, B> => v",
        ),
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<...As, ...Bs>(v: tuple<tuple<...As>, tuple<...Bs>>) -> tuple<tuple<...As>, tuple<...Bs>> => v",
        ),
        // GEN-3c: the equality makes the two packs one.
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<...As, ...Bs>(v: tuple<tuple<...As>, tuple<...Bs>>) -> tuple<tuple<...Bs>, tuple<...As>> requires tuple<...As> == tuple<...Bs> => made()\nnative const fn made<T>() -> T",
        ),
    ] {
        let source = format!("{row}operator c<...Ts>{operator}\nimpl const fn {candidate}\n");
        let checked = module(&source);
        assert_eq!(checked.summary(), NONE, "{source}\n{}", checked.report);
    }
    let checked = module(
        "operator c<...Ts>(v: tuple<...Ts>) -> tuple<...Ts>\nimpl fn c<A, B>(v: tuple<A, B>) -> tuple<A, B> { return v }\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // GEN-3c: an equality of the operator's makes its two packs one.
    for (requires, expected) in [
        ("requires tuple<...Ts> == tuple<...Us>", None),
        ("", Some("m.hgl:3:68 operator/impl.result GEN-6")),
    ] {
        let checked = module(&format!(
            "operator c<...Ts, ...Us>(v: tuple<...Ts>, w: tuple<...Us>) -> tuple<...Us> {requires}\n\
             impl const fn c<...As, ...Bs>(v: tuple<...As>, w: tuple<...Bs>) -> tuple<...As> => v\n"
        ));
        let expected: Vec<_> = expected.into_iter().collect();
        assert_eq!(checked.summary(), expected, "{}", checked.report);
    }
    for (operator, candidate, column) in [
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<A, B>(v: tuple<A, B>) -> tuple<tuple<A, B>> => (v,)",
            42,
        ),
        (
            "(v: tuple<...list<Ts>>) -> tuple<...Ts>",
            "c(v: tuple<list<i64>, list<str>>) -> tuple<str, str> => (\"a\", \"a\")",
            52,
        ),
        // GEN-6d: `A` and `B` are two types there, and their order is the
        // pack's (#2244).
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<A, B>(v: tuple<A, B>) -> tuple<B, A> => (v[1], v[0])",
            42,
        ),
        // Two packs of the candidate's own are as distinct as `A` and `B`.
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<...As, ...Bs>(v: tuple<tuple<...As>, tuple<...Bs>>) -> tuple<tuple<...Bs>, tuple<...As>> => (v[1], v[0])",
            72,
        ),
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<...As, ...Bs>(v: tuple<tuple<...As>, tuple<...Bs>>) -> tuple<tuple<...As>, tuple<...As>> => (v[0], v[0])",
            72,
        ),
        (
            "(v: tuple<...Ts>) -> tuple<...Ts>",
            "c<A, ...Bs>(v: tuple<A, ...Bs>) -> tuple<...Bs, A> => made()\nnative const fn made<T>() -> T",
            50,
        ),
    ] {
        let source = format!("operator c<...Ts>{operator}\nimpl const fn {candidate}\n");
        let checked = module(&source);
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:3:{column} operator/impl.result GEN-6")],
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-6: repeats and expressions inside composite constants must
/// agree with the binding before it gives a declared result type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_result_contract_checks_inferred_values_in_composite_constants() {
    for (constant_type, pattern, conflicting, consistent) in [
        ("list<i64>", "[N, N]", "[1, 2]", "[1, 1]"),
        ("tuple<i64, i64>", "(N, N)", "(1, 2)", "(1, 1)"),
        ("list<i64>", "[N, N + 1]", "[1, 4]", "[1, 2]"),
        ("list<i64>", "[N, N * 2]", "[1, 4]", "[1, 2]"),
    ] {
        let checked = module(&format!(
            "struct Box<const X: {constant_type}> {{}}\n\
             operator pick<const N: i64>(boxed: Box<{pattern}>) -> list<i64, N>\n\
             impl const fn pick(boxed: Box<{conflicting}>) -> list<i64, 2> => [1, 2]\n\
             impl const fn pick(boxed: Box<{consistent}>) -> list<i64, 2> => [1, 2]\n"
        ));
        assert_eq!(
            checked
                .summary()
                .into_iter()
                .filter(|report| report.contains("operator/impl.result"))
                .collect::<Vec<_>>(),
            ["m.hgl:5:43 operator/impl.result GEN-6"],
            "{}",
            checked.report
        );
    }
}

/// GEN-6: a value inferred from one input also has to agree with an
/// expression in another input before it gives a declared result type.
#[test]
fn a_result_contract_checks_values_used_across_inputs() {
    let checked = module(concat!(
        "operator pick<const N: i64>(a: list<i64, N>, b: list<i64, N + 1>) -> list<i64, N>\n",
        "impl const fn pick(a: list<i64, 2>, b: list<i64, 4>) -> list<i64, 3> => [1, 2, 3]\n",
        "impl const fn pick(a: list<i64, 2>, b: list<i64, 3>) -> list<i64, 3> => [1, 2, 3]\n",
    ));
    assert_eq!(
        checked
            .summary()
            .into_iter()
            .filter(|report| report.contains("operator/impl.result"))
            .collect::<Vec<_>>(),
        ["m.hgl:4:57 operator/impl.result GEN-6"],
        "{}",
        checked.report
    );
}

/// GEN-6: an unresolved extent leaves just that part of the result open.
#[test]
fn a_result_contract_leaves_unbound_sizes_open() {
    let checked = module(concat!(
        "operator by_argument<const N: i64>(x: list<i64, N>) -> list<i64, N>\n",
        "impl const fn by_argument(x: list<i64>) -> list<i64> => x\n",
        "operator by_result<const N: i64>(x: i64) -> list<i64, N>\n",
        "impl const fn by_result(x: i64) -> list<i64> => [x]\n",
        "operator generic<const N: i64>(x: list<i64, N>) -> list<i64, N>\n",
        "impl const fn generic<const M: i64>(x: list<i64, M>) -> list<i64> => []\n",
    ));
    // GEN-6b, TYPE-10: a list without an extent is not the operator's.
    // M is fixed by the input even though its numeric value is symbolic.
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:27 operator/impl.parameter GEN-6",
            "m.hgl:7:57 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6: an unresolved parameter does not hide a known contradiction
/// in another part of the candidate's result.
#[test]
fn a_result_contract_compares_known_parts_of_a_generic_result() {
    let checked = module(concat!(
        "operator pair<T, U>(x: T) -> tuple<T, U>\n",
        "impl const fn pair(x: i64) -> tuple<str, f64> => (\"a\", 1.5)\n",
        "operator admitted<T, U>(x: T) -> tuple<T, U>\n",
        "impl const fn admitted(x: i64) -> tuple<i64, f64> => (x, 1.5)\n",
        "operator unbound<T, const N: i64>(x: T) -> list<T, N>\n",
        "impl const fn unbound(x: i64) -> list<str, 1> => [\"a\"]\n",
        "operator generic<const N: i64>(x: list<i64, N>) -> list<i64, N>\n",
        "impl const fn generic<const M: i64>(x: list<i64, M>) -> list<str, M> => [for i in 0..<M: \"a\"]\n",
        "operator dictionary<T, U>(x: T) -> dict<T, U>\n",
        "impl const fn dictionary(x: i64) -> dict<str, bool> => {\"a\": true}\n",
        "operator fixed<const N: i64>(x: list<i64, N>) -> list<i64, N>\n",
        "impl const fn fixed(x: list<i64, 2>) -> list<i64> => []\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:31 operator/impl.result GEN-6",
            "m.hgl:7:34 operator/impl.result GEN-6",
            "m.hgl:9:57 operator/impl.result GEN-6",
            "m.hgl:11:37 operator/impl.result GEN-6",
            "m.hgl:13:41 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6 and GEN-17: the operator's reflected result names the same
/// callback pack as its candidate's. Its known shape is still checked.
#[test]
fn a_result_contract_uses_the_candidates_reflected_pack() {
    let checked = module(concat!(
        "const item: str = \"item\"\n",
        "operator reflected<...Ps, const key: str = \"item\">(f: const fn(...{Ps}) -> i64) -> list<Ps[key]>\n",
        "impl const fn reflected<...Qs, const key: str = \"item\">(f: const fn(...{Qs}) -> i64) -> list<Qs[key]> => []\n",
        "operator concrete<...Ps>(f: const fn(...{Ps}) -> i64) -> list<Ps[item]>\n",
        "impl const fn concrete<...Qs>(f: const fn(...{Qs}) -> i64) -> list<str> => []\n",
        "operator shaped<...Ps>(f: const fn(...{Ps}) -> i64) -> tuple<list<Ps[item]>, i64>\n",
        "impl const fn shaped<...Qs>(f: const fn(...{Qs}) -> i64) -> tuple<list<Qs[item]>, f64> => ([], 1.5)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:63 operator/impl.result GEN-6",
            "m.hgl:8:61 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6, GEN-17 and TYPE-9: an unbound pack or key leaves its member
/// open, and an atomic type can normalize when its payload is supplied.
#[test]
fn a_result_contract_leaves_unbound_members_and_normalizing_types_open() {
    let checked = module(concat!(
        "const item: str = \"item\"\n",
        "operator from_callback<...Ps>(f: const fn(...{Ps}) -> i64) -> list<Ps[item]>\n",
        "impl const fn from_callback(f: const fn(item: str) -> i64) -> list<str> => []\n",
        "operator by_key<...Ps, const key: str = \"item\">(f: const fn(...{Ps}) -> i64) -> list<Ps[key]>\n",
        "impl const fn by_key<...Qs>(f: const fn(...{Qs}) -> i64) -> list<Qs[item]> => []\n",
        "operator by_sibling<...Ps>(f: const fn(...{Ps}) -> i64) -> tuple<list<Ps[item]>, i64>\n",
        "impl const fn by_sibling(f: const fn(item: str) -> i64) -> tuple<list<str>, f64> => ([], 1.5)\n",
        "operator atomic_open<T>(x: i64) -> atomic<T>\n",
        "impl const fn atomic_open(x: i64) -> i64 => x\n",
        "operator atomic_fixed(x: i64) -> atomic<list<i64>>\n",
        "impl const fn atomic_fixed(x: i64) -> list<i64> => [x]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:60 operator/impl.result GEN-6",
            "m.hgl:12:39 operator/impl.result GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6: a contract comparison needs a valid candidate and operator.
/// An invalid binding in a named test is already reported by TST-2.
/// GEN-10 now admits tuple<Ts>; use a value in type position instead so
/// this fixture still has an earlier declaration error (GEN-13).
#[test]
fn a_result_contract_does_not_repeat_an_earlier_declaration_error() {
    let checked = module(concat!(
        "operator tp2<const n: i64>(values: ...i64) -> tuple<n>\n",
        "impl const fn tp2(values: ...i64{2}) -> tuple<i64, i64> => (1, 2)\n",
        "operator list_size<const N: i64>(x: list<i64, N>) -> list<i64, N>\n",
        "impl const fn list_size(x: list<i64, -1>) -> list<i64, 2> => [1, 2]\n",
        "operator fixed<T>(value: T) -> T\n",
        "test local {\n",
        "    operator fixed<T>(value: T) -> list<T>\n",
        "    impl const fn fixed(value: i64) -> list<i64> => [value]\n",
        "}\n",
    ));
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|item| item.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "type/type.not_a_type",
            "type/list.size",
            "name/name.duplicate"
        ],
        "{}",
        checked.report
    );
}

/// FN-8 and GEN-10: capture in written order, keeping the pack slot,
/// positional indexes or named keys, and the resolved argument types.
#[test]
fn calls_record_their_pack_arguments() {
    let checked = module(concat!(
        "const fn same<T>(fixed: T, rest: ...T) -> T => fixed\n",
        "const fn different<...Types>(rest: ...Types) -> i64 => 1\n",
        "const fn both<T, ...Fields>(rest: ...T, named: ...{Fields}) -> i64 => 1\n",
        "const fn no_args() -> i64 => different()\n",
        "const fn positional() -> i64 => same(1, 2, 3)\n",
        "const fn mixed() -> i64 => both(1, 9, right: true, left: \"x\")\n",
        "fn temporal(items: ...i64) -> i64 { when { return 1 } }\n",
        "fn graph() -> i64 => temporal(1, 2)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let recorded = |name| {
        let mut keys = Vec::new();
        let mut types = Vec::new();
        let mut ordinary = Vec::new();
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &expr.kind
            {
                keys.extend(arguments.iter().map(|argument| {
                    (
                        argument.parameter.unwrap(),
                        argument.pack.clone(),
                        argument.value.ty.to_string(),
                    )
                }));
                if let Callee::Function {
                    type_packs,
                    generics,
                    ..
                } = callee
                {
                    types.extend(type_packs.iter().map(|pack| {
                        (
                            pack.parameter,
                            pack.types
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>(),
                        )
                    }));
                    ordinary.extend(generics.iter().filter_map(|argument| match argument {
                        Argument::Type(ty) => Some(ty.to_string()),
                        _ => None,
                    }));
                }
            }
        });
        (keys, types, ordinary)
    };
    let (keys, packs, _) = recorded("no_args");
    assert!(keys.is_empty());
    assert_eq!(packs, [(0, Vec::new())]);
    let (keys, _, ordinary) = recorded("positional");
    assert_eq!(ordinary, ["i64"]);
    assert_eq!(
        keys,
        [
            (0, None, "i64".into()),
            (1, Some(PackKey::Position(0)), "i64".into()),
            (1, Some(PackKey::Position(1)), "i64".into()),
        ]
    );
    let (keys, packs, _) = recorded("mixed");
    assert_eq!(packs, [(1, vec!["bool".into(), "str".into()])]);
    assert_eq!(
        keys,
        [
            (0, Some(PackKey::Position(0)), "i64".into()),
            (0, Some(PackKey::Position(1)), "i64".into()),
            (1, Some(PackKey::Name("right".into())), "bool".into()),
            (1, Some(PackKey::Name("left".into())), "str".into()),
        ]
    );
    let (keys, _, _) = recorded("graph");
    assert_eq!(
        keys,
        [
            (0, Some(PackKey::Position(0)), "i64".into()),
            (0, Some(PackKey::Position(1)), "i64".into()),
        ]
    );
}

/// EXPR-2, FN-8 and GEN-10: packs constrain the kind, type and count
/// of captured arguments. #336 specifies the locations for count errors.
#[test]
fn calls_check_their_pack_arguments() {
    let checked = module(concat!(
        "const fn pair(items: ...i64{2}) -> i64 => 1\n",
        "const fn at_least(items: ...i64{1:*}) -> i64 => 1\n",
        "const fn bounded<...Ts{1:2}>(items: ...Ts{0:3}) -> i64 => 1\n",
        "const fn named<...Fields>(items: ...{Fields}) -> i64 => 1\n",
        "const fn wrong_type() -> i64 => pair(true, 1)\n",
        "const fn exact_too_few() -> i64 => pair(1)\n",
        "const fn minimum_too_few() -> i64 => at_least()\n",
        "const fn maximum_too_many() -> i64 => bounded(true, 1, \"x\")\n",
        "const fn wrong_named() -> i64 => pair(1, 2, extra: 3)\n",
        "const fn wrong_positional() -> i64 => named(1)\n",
        "const fn repeated_key() -> i64 => named(key: 1, key: 2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:38 type/type.mismatch EXPR-5",
            "m.hgl:7:42 type/pack.cardinality GEN-10",
            "m.hgl:8:47 type/pack.cardinality GEN-10",
            "m.hgl:9:56 type/pack.cardinality GEN-10",
            "m.hgl:10:45 name/argument.unknown EXPR-2",
            "m.hgl:11:45 type/argument.unexpected EXPR-2",
            "m.hgl:12:49 name/argument.duplicate EXPR-2",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8, GEN-10 and GEN-14 (see #336): the explicitly written types
/// are the entire positional pack. A named pack is inferred.
#[test]
fn a_written_type_checks_the_argument_in_its_pack_position() {
    let checked = module(concat!(
        "const fn f<...Ts>(items: ...Ts) -> i64 => 1\n",
        "const fn g<...Ts, ...Fields>(items: ...Ts, named: ...{Fields}) -> i64 => 1\n",
        "const fn accepts() -> i64 => g<i64, bool>(1, true, label: \"a\") + f(1, true)\n",
        "const fn rejects() -> i64 => f<i64>(true)\n",
        "const fn too_many() -> i64 => f<i64>(1, true)\n",
        "const fn too_few() -> i64 => f<i64, bool>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:37 type/type.mismatch EXPR-5",
            "m.hgl:6:41 type/pack.cardinality GEN-10",
            "m.hgl:7:44 type/pack.cardinality GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8 and EXPR-9: a type pack must resolve every captured type.
/// An explicit positional type or an already typed named value can
/// give a literal the context it needs.
#[test]
fn a_type_pack_cannot_infer_from_untyped_arguments() {
    let checked = module(concat!(
        "const fn positional<...Ts>(items: ...Ts) -> i64 => 0\n",
        "const fn named<...Ts>(items: ...{Ts}) -> i64 => 0\n",
        "const fn null_pos() -> i64 => positional(null)\n",
        "const fn empty_pos() -> i64 => positional([])\n",
        "const fn result_pos() -> i64 => positional(ok(1))\n",
        "const fn null_named() -> i64 => named(x: null)\n",
        "const fn explicit() -> i64 => positional<i64?, list<i64>, result<i64, error>>(null, [], ok(1))\n",
        "const fn typed(item: i64?) -> i64 => named(x: item)\n",
        "fn graph_null() -> i64 { return positional(null) }\n",
        "fn graph_result<T>(const item: T) -> i64 { return positional(ok(item)) }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:31 type/generic.unresolved GEN-8",
            "m.hgl:5:43 type/sequence.context_type EXPR-9",
            "m.hgl:6:33 type/generic.unresolved GEN-8",
            "m.hgl:7:33 type/generic.unresolved GEN-8",
            "m.hgl:10:33 type/generic.unresolved GEN-8",
            "m.hgl:11:51 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5, GEN-6 and GEN-10: packed candidate selection checks every
/// operand and admits only those counts covered by the candidate.
#[test]
fn operator_calls_check_pack_types_and_counts() {
    let checked = module(concat!(
        "operator first_of<T>(values: ...T{1:*}) -> T\n",
        "impl const fn first_of(values: ...i64{1:*}) -> i64 => 7\n",
        "const fn empty() -> i64 => first_of()\n",
        "const fn wrong() -> i64 => first_of(1, \"a\")\n",
        "const fn fine() -> i64 => first_of(1, 2)\n",
        "operator overlapping(values: ...i64) -> i64\n",
        "impl const fn overlapping(values: ...i64{1:*}) -> i64 => 7\n",
        "impl const fn overlapping(values: ...i64{1}) -> i64 => 9\n",
        "const fn tied() -> i64 => overlapping(1)\n",
        "const fn several() -> i64 => overlapping(1, 2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:37 type/pack.cardinality GEN-10",
            "m.hgl:5:28 operator/operator.no_candidate GEN-5",
            "m.hgl:10:27 operator/operator.ambiguous GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// FN-8 and GEN-10: a selected candidate receives the pack index,
/// each source key, and the resolved types of each generic pack.
#[test]
fn an_operator_call_records_positional_and_named_captures() {
    let checked = module(concat!(
        "operator mix<...Ts, ...Fields>(items: ...Ts, named: ...{Fields}) -> i64\n",
        "impl const fn mix<...Ts, ...Fields>(items: ...Ts, named: ...{Fields}) -> i64 => 7\n",
        "const fn mixed() -> i64 => mix<f64, bool>(1, true, label: \"a\")\n",
        "const fn inferred() -> i64 => mix(1.0, true, label: \"a\")\n",
        "const fn bad_count() -> i64 => mix<i64>(1, true, label: \"a\")\n",
        "const fn nullable() -> i64 => mix<i64?, bool>(1, true, label: \"a\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:44 type/pack.cardinality GEN-10"],
        "{}",
        checked.report
    );
    for (name, first_value, first_type) in [
        ("mixed", "f64", "f64"),
        ("inferred", "f64", "f64"),
        ("nullable", "i64", "i64?"),
    ] {
        let mut calls = 0;
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::Call {
                callee: Callee::Candidate { type_packs, .. },
                arguments,
                ..
            } = &expr.kind
            {
                let slots: Vec<_> = arguments
                    .iter()
                    .map(|argument| {
                        (
                            argument.parameter,
                            argument.pack.clone(),
                            argument.value.ty.to_string(),
                        )
                    })
                    .collect();
                assert_eq!(
                    slots,
                    [
                        (Some(0), Some(PackKey::Position(0)), first_value.into()),
                        (Some(0), Some(PackKey::Position(1)), "bool".into()),
                        (Some(1), Some(PackKey::Name("label".into())), "str".into()),
                    ]
                );
                let types: Vec<_> = type_packs
                    .iter()
                    .map(|pack| {
                        (
                            pack.parameter,
                            pack.types
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                assert_eq!(
                    types,
                    [
                        (0, vec![first_type.into(), "bool".into()]),
                        (1, vec!["str".into()])
                    ]
                );
                calls += 1;
            }
        });
        assert_eq!(calls, 1, "{name}");
    }
}

/// GEN-8 and GEN-10 (Spec #390 P4): each call of the bounded value
/// function `manifest` binds the fixed `serial` and its own positional and
/// named type packs, written (`east`) or inferred (`west`), with each
/// source key in order.
#[test]
fn each_call_binds_its_own_fixed_parameter_and_type_packs() {
    let checked = check(&[(
        "demo.pack_signatures.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/packs/demo.pack_signatures.hgl"),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked.program.module("demo.pack_signatures").unwrap();
    let docket = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "docket")
        .unwrap();
    let mut calls = Vec::new();
    walk_statements(
        &module.bodies[docket].as_ref().unwrap().statements,
        &mut |expr| {
            if let ExprKind::Call {
                callee: Callee::Function { type_packs, .. },
                arguments,
                ..
            } = &expr.kind
            {
                let captured: Vec<_> = arguments
                    .iter()
                    .map(|argument| {
                        (
                            argument.parameter,
                            argument.pack.clone(),
                            argument.value.ty.to_string(),
                        )
                    })
                    .collect();
                let packs: Vec<_> = type_packs
                    .iter()
                    .map(|pack| {
                        (
                            pack.parameter,
                            pack.keys.clone(),
                            pack.types
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                calls.push((captured, packs));
            }
        },
    );
    let at = PackKey::Position;
    let name = |name: &str| PackKey::Name(name.into());
    assert_eq!(
        calls,
        [
            // `manifest<str>(10, "oats", sealed: true, bay: 9)`
            (
                vec![
                    (Some(0), None, "i64".into()),
                    (Some(1), Some(at(0)), "str".into()),
                    (Some(2), Some(name("sealed")), "bool".into()),
                    (Some(2), Some(name("bay")), "i64".into()),
                ],
                vec![
                    (0, vec![at(0)], vec!["str".into()]),
                    (
                        1,
                        vec![name("sealed"), name("bay")],
                        vec!["bool".into(), "i64".into()]
                    ),
                ],
            ),
            // `manifest(20, false, "rye", zone: "B")`
            (
                vec![
                    (Some(0), None, "i64".into()),
                    (Some(1), Some(at(0)), "bool".into()),
                    (Some(1), Some(at(1)), "str".into()),
                    (Some(2), Some(name("zone")), "str".into()),
                ],
                vec![
                    (0, vec![at(0), at(1)], vec!["bool".into(), "str".into()]),
                    (1, vec![name("zone")], vec!["str".into()]),
                ],
            ),
        ]
    );
}

/// FN-8: packs have no defaults, cannot be const, and follow fixed parameters.
#[test]
fn a_pack_has_no_default_is_not_const_and_follows_fixed_parameters() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn defaulted<T>(rest: ...T = 1) {}\n",
            "fn constant<T>(const rest: ...T) {}\n",
            "fn early<T>(rest: ...T, last: T, const size: i64 = 1) {}\n",
            "operator all<T>(const rest: ...T = 1, last: T) -> T\n",
            "native fn tick<T>(rest: ...T, last: T) -> T\n",
            "fn early_named<...Fs>(rest: ...{Fs}, last: i64) {}\n",
            // A pack named `const` is not a const pack (FN-5).
            "fn named<T>(const: ...T) {}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:28 type/pack.default FN-8",
            "m.hgl:3:16 type/pack.const FN-8",
            "m.hgl:4:25 type/pack.order FN-8",
            "m.hgl:4:40 type/pack.order FN-8",
            "m.hgl:5:17 type/pack.const FN-8",
            "m.hgl:5:34 type/pack.default FN-8",
            "m.hgl:5:39 type/pack.order FN-8",
            "m.hgl:6:31 type/pack.order FN-8",
            "m.hgl:7:38 type/pack.order FN-8",
        ]
    );
}

/// FN-8: "`...{Fields}` ... where `Fields` is a declared type pack."
#[test]
fn a_named_pack_names_a_type_pack_of_its_declaration() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote { bid: f64 }\n",
            // A type parameter that is not a pack; a type; a type pack of
            // another declaration; a pack applied to arguments.
            "fn single<T>(fields: ...{T}) {}\n",
            "fn concrete(fields: ...{Quote}) {}\n",
            "fn builtin(fields: ...{i64}) {}\n",
            "fn other<...Fields>(fields: ...{Others}) {}\n",
            "fn applied<...Fields>(fields: ...{Fields<i64>}) {}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:26 type/pack.undeclared FN-8",
            "m.hgl:4:25 type/pack.undeclared FN-8",
            "m.hgl:5:24 type/pack.undeclared FN-8",
            "m.hgl:6:33 name/name.unknown UNIT-10",
            "m.hgl:6:33 type/pack.undeclared FN-8",
            "m.hgl:7:35 type/pack.undeclared FN-8",
        ]
    );
}

/// NATIVE-3: "A temporal implementation `{}` denotes a graph; `{ when; }`
/// denotes a node. Start/stop hooks require when and are unique. A native
/// const implementation stays value-level and admits no temporal
/// lifecycle hooks."
#[test]
fn a_native_implementations_hooks_follow_native_3() {
    let interface = (
        "interface.hgl",
        concat!(
            "module m\n",
            "native fn graph() -> i64\n",
            "native fn node() -> i64\n",
            "native fn full() -> i64\n",
            "native const fn value() -> i64\n",
            "native fn early() -> i64\n",
            "native fn twice() -> i64\n",
            "native const fn hooked() -> i64\n",
        ),
    );
    let accepted = check(&[
        interface,
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native fn graph() -> i64 {}\n",
                "native fn node() -> i64 { when; }\n",
                "native fn full() -> i64 {\n    inject out\n    start;\n    when;\n    stop;\n}\n",
                "native const fn value() -> i64 {}\n",
                "native fn early() -> i64 { when; }\n",
                "native fn twice() -> i64 { when; }\n",
                "native const fn hooked() -> i64 {}\n",
            ),
        ),
    ]);
    assert_eq!(accepted.summary(), NONE);

    let rejected = check(&[
        interface,
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native fn graph() -> i64 {}\n",
                "native fn node() -> i64 { when; }\n",
                "native fn full() -> i64 { when; }\n",
                "native const fn value() -> i64 {}\n",
                "native fn early() -> i64 { start; stop; }\n",
                "native fn twice() -> i64 { start; when; start; stop; stop; stop; }\n",
                "native const fn hooked() -> i64 { start; when; }\n",
            ),
        ),
    ]);
    assert_eq!(
        rejected.summary(),
        [
            "provider.hgl:6:28 phase/native.hook_without_when NATIVE-3",
            "provider.hgl:6:35 phase/native.hook_without_when NATIVE-3",
            "provider.hgl:7:41 phase/native.duplicate_hook NATIVE-3",
            "provider.hgl:7:54 phase/native.duplicate_hook NATIVE-3",
            "provider.hgl:7:60 phase/native.duplicate_hook NATIVE-3",
            "provider.hgl:8:35 phase/native.const_hook NATIVE-3",
            "provider.hgl:8:42 phase/native.const_hook NATIVE-3",
        ]
    );
}

/// GEN-6: "Across the candidates of one operator an option's name is
/// one kind: a generic value parameter in every candidate that declares
/// it, or a parameter in every one, so that what `{zero: .error}` names
/// is known before a candidate is selected." The candidate that
/// declares the parameter is the one reported.
#[test]
fn an_options_name_is_one_kind_across_an_operators_candidates() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator scaled<L, R, O>(lhs: L, rhs: R) -> O\n",
            // `exact` is a parameter here and a generic value parameter
            // below.
            "impl const fn scaled(lhs: f64, rhs: f64, exact: bool = false) -> f64 => lhs\n",
            "impl const fn scaled<const exact: bool = false>(lhs: i64, rhs: i64) -> i64 => lhs\n",
            // A parameter in every candidate that declares it.
            "operator near<L, R>(lhs: L, rhs: R) -> bool\n",
            "impl const fn near(lhs: f64, rhs: f64, within: f64 = 0.0) -> bool => true\n",
            "impl const fn near(lhs: i64, rhs: i64, within: f64 = 0.0) -> bool => true\n",
            // A generic value parameter in every one; the operator's
            // own parameters are no options.
            "operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
            "impl const fn ratio<const zero: bool = false>(lhs: f64, rhs: f64) -> f64 => lhs\n",
            "impl const fn ratio<const zero: bool>(lhs: i64, rhs: i64) -> i64 => lhs\n",
            // GEN-13: a plain parameter used as a size is a value, and
            // so a generic value parameter as one written `const` is.
            "operator count<V>(value: V) -> i64\n",
            "impl const fn count<N>(value: list<i64, N>) -> i64 => 1\n",
            "impl const fn count(value: i64, N: i64 = 2) -> i64 => 1\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:42 operator/impl.option_kind GEN-6",
            "m.hgl:13:33 operator/impl.option_kind GEN-6",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`exact` is a parameter here and a generic value parameter in another candidate of \
         `scaled`: an option is one kind in every candidate"
    );
}

/// CTRL-9, ERR-9: a header the parser rejects for its brace is reported by
/// the parser alone: what it made of the rest of the line is judged by no
/// later stage (#1586).
#[test]
fn a_misread_header_has_the_parsers_report_alone() {
    for text in [
        "fn f(ready: bool) -> i64 {\n    when { ready } { return 1 }\n}\n",
        "const fn shifted{by: i64}(value: i64) -> i64 => value + by\n\
         const fn f(value: i64) -> i64 {\n    if shifted{by: 1}(value) == 2 { return 1 }\n    return 0\n}\n",
        // TYPE-11: the malformed maximum is not the type, and `0s` stays
        // the minimum.
        "fn f(w: rolling_window<1 ..< 2, 0s>) {}\n",
    ] {
        let checked = check_broken(&[("m.hgl", &format!("module m\n{text}"))]);
        assert!(!checked.front_end_findings.is_empty(), "{}", checked.report);
        assert!(
            checked
                .front_end_findings
                .iter()
                .all(|finding| finding.code == "parse/syntax.expected_token"),
            "{}",
            checked.report
        );
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
}

/// FN-7, EXPR-10: the value of an `if` is no function, and a call of one
/// with a configuration says so.
#[test]
fn a_configured_call_of_an_if_is_judged() {
    let checked = module(
        "const fn f(c: bool) -> i64 {\n    let x = if c { 1 } else { 2 }{k: 1}(3)\n    return 0\n}\n",
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        checked.report
    );
}

/// EXPR-35, condition 7: an assignment to a slice is the parser's to
/// report, and nothing is said of it a second time.
#[test]
fn an_assignment_to_a_slice_is_reported_once() {
    let text = concat!(
        "module m\n",
        "const fn f(var xs: list<i64>, ys: list<i64>) -> list<i64> {\n",
        "    xs[1:3] = ys\n",
        "    return xs\n",
        "}\n",
    );
    let checked = check_broken(&[("m.hgl", text)]);
    // The parser's one finding, and none of the analyser's.
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    assert_eq!(checked.front_end_findings[0].at, "m.hgl:3:9");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-6d: a generic parameter of a candidate is a type or a value of its
/// own where its result is compared with its operator's: it is no written
/// type and no other parameter (#2244).
#[test]
fn a_generic_candidate_gives_the_result_its_operator_does() {
    for (operator, candidate, body) in [
        ("<T>(v: T) -> T", "<T>(v: T) -> i64", "1"),
        ("<T>(v: T) -> T", "<T>(v: T) -> any", "1"),
        ("<T>(v: T) -> T", "<T>(v: T) -> f64", "2.5"),
        ("<T>(v: T) -> T", "<T>(v: T) -> list<T>", "[v]"),
        ("<T>(v: T) -> T", "<T>(v: list<T>) -> T", "v[0]"),
        ("<T>(v: T) -> str", "<T>(v: T) -> T", "v"),
        ("<A, B>(a: A, b: B) -> A", "<A, B>(a: A, b: B) -> B", "b"),
        (
            "<A, B>(a: A, b: B) -> A",
            "<A, B>(a: A, b: B) -> tuple<A, B>",
            "(a, b)",
        ),
        ("<A, B>(a: A, b: B) -> A", "<B>(a: i64, b: B) -> B", "b"),
        (
            "<A, B>(a: A, b: B) -> tuple<A, B>",
            "<A, B>(a: A, b: B) -> tuple<B, A>",
            "(b, a)",
        ),
        ("<T>(x: list<T>) -> T", "<T>(x: list<T>) -> list<T>", "x"),
        ("<T>(x: T) -> list<T>", "<T>(x: T) -> list<T?>", "[x]"),
        ("<T>(x: T) -> list<T>", "<T>(x: T) -> list<str>", "[]"),
        (
            "<const N: i64>(a: list<i64, N>) -> list<i64, N>",
            "<const N: i64>(a: list<i64, N>) -> list<i64, 2>",
            "[1, 2]",
        ),
        (
            "<T>(v: T) -> T",
            "<T>(v: T) -> f64 requires T == i64",
            "2.5",
        ),
        (
            "<T>(v: T) -> T",
            "<T>(v: T) -> f64 requires T in {i64}",
            "2.5",
        ),
        (
            "<T>(v: T) -> T requires T == i64",
            "<U>(v: U) -> f64",
            "2.5",
        ),
        (
            "<A, B>(a: A, b: B) -> A",
            "<A, B>(a: A, b: B) -> f64 requires A == B",
            "2.5",
        ),
        // GEN-6d: B is concrete, so the public equality constrains U.
        (
            "<A, B>(a: A, b: B) -> A requires A == B",
            "<U>(a: U, b: i64) -> f64",
            "1.5",
        ),
        (
            "<A, B>(a: A, b: B) -> B requires A == B",
            "<U>(a: i64, b: U) -> f64",
            "1.5",
        ),
        // A set of two types makes `T` neither of them.
        (
            "<T>(v: T) -> T",
            "<T>(v: T) -> f64 requires T in {i64, f64}",
            "2.5",
        ),
    ] {
        let checked = check(&[(
            "m.hgl",
            &format!("module m\noperator f{operator}\nimpl const fn f{candidate} => {body}\n"),
        )]);
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|one| one.code.clone())
            .collect();
        assert_eq!(
            codes,
            ["operator/impl.result"],
            "{candidate}\n{}",
            checked.report
        );
    }
}

/// GEN-6d: the same result under other names, one the inputs do not
/// decide, one that a value of guarantees, and one an equality of the
/// candidate's `requires` or its operator's makes the operator's (GEN-3c).
#[test]
fn a_generic_candidates_result_may_be_its_operators_by_name_or_equality() {
    for (operator, candidate, body) in [
        (
            "<A, B>(a: A, b: B) -> tuple<A, B>",
            "<X, Y>(a: X, b: Y) -> tuple<X, Y>",
            "(a, b)",
        ),
        (
            "<const N: i64>(a: list<i64, N>) -> list<i64, N>",
            "<const M: i64>(a: list<i64, M>) -> list<i64, M>",
            "a",
        ),
        ("<T>(v: T) -> T", "<T>(v: list<T>) -> list<T>", "v"),
        ("<T, R>(v: T) -> R", "<T>(v: T) -> list<T>", "[v]"),
        ("<T>(v: T) -> T?", "<T>(v: T) -> T", "v"),
        (
            "<A, B>(a: A, b: B) -> A",
            "<A, B>(a: A, b: B) -> B requires A == B",
            "b",
        ),
        (
            "<A, B>(a: A, b: B) -> A requires A == B",
            "<A, B>(a: A, b: B) -> B",
            "b",
        ),
        (
            "<T>(v: T) -> T",
            "<T>(v: T) -> f64 requires T == f64",
            "2.5",
        ),
        (
            "<T>(v: T) -> T",
            "<T>(v: T) -> f64 requires T in {f64}",
            "2.5",
        ),
        (
            "<const N: i64>(a: list<i64, N>) -> list<i64, N>",
            "<const N: i64>(a: list<i64, N>) -> list<i64, 2> requires N == 2",
            "[1, 2]",
        ),
    ] {
        let checked = check(&[(
            "m.hgl",
            &format!("module m\noperator f{operator}\nimpl const fn f{candidate} => {body}\n"),
        )]);
        assert!(
            checked.findings.is_empty(),
            "{candidate}\n{}",
            checked.report
        );
    }
}

/// GEN-6b: result bindings, symbolic shapes and finite candidate
/// requirements can each put the implementation outside the public set.
#[test]
fn a_generic_candidate_must_have_an_admitted_instance() {
    for (operator, candidate) in [
        (
            "<T>(v: T) requires T in {i64}",
            "<T>(v: T) requires T in {i64, str} && T != i64 {}",
        ),
        (
            "<R>(v: i64) -> result<R, error> requires R in {i64}",
            "(v: i64) -> f64 => 1.5",
        ),
        (
            "<T>(v: T) -> T requires T in {i64, f64}",
            "<T>(v: T) -> T requires T in {str} => v",
        ),
        ("<T>(v: T) requires T in {i64, f64}", "<U>(v: list<U>) {}"),
        ("<A, B>(a: A, b: B) requires A != B", "<T>(a: T, b: T) {}"),
        (
            "<const N: i64>(v: list<i64, N>) requires N == 2",
            "<const N: i64>(v: list<i64, N>) requires N == 3 {}",
        ),
        (
            "<A, R>(v: A) -> R requires R == A",
            "(v: i64) -> f64 => 2.5",
        ),
        ("<A, R>(v: A) -> R requires R != A", "(v: i64) -> i64 => v"),
        (
            "<A, R>(v: A) -> R requires R in {i64}",
            "(v: i64) -> f64 => 2.5",
        ),
    ] {
        let checked = module(&format!(
            "operator f{operator}\nimpl const fn f{candidate}\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:15 operator/impl.requires GEN-6"],
            "{operator}: {}",
            checked.report
        );
    }
}

/// GEN-5c, GEN-6d, FN-17: the operator reference exposes the wrapper
/// promised to the receiver even when the selected body always succeeds.
#[test]
fn an_operator_callback_can_guarantee_the_requested_payload() {
    for result in ["result<i64, error>", "i64?"] {
        let public = result.replace("i64", "T");
        let checked = module(&format!(
            "operator checked<T>(value: T) -> {public}
impl const fn checked(value: i64) -> i64 => value
const fn apply(f: const fn(i64) -> {result}, x: i64) -> {result} => f(x)
const fn named() -> {result} => apply(checked, 1)"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// GEN-6d, FN-17, FN-19: forwarding reflects the candidate's parameters
/// while the function type still promises the result of the call.
#[test]
fn a_forwarded_operator_callback_keeps_its_success_type() {
    let source = "operator parse_lots<T>(fills: T) -> result<i64, error>
impl const fn parse_lots(fills: i64) -> i64 => -fills
const fn apply_fallible<...Ps, ...As>(
    decode: const fn(...{Ps}) -> result<i64, error>,
    args: ...{As for decode},
) -> result<i64, error> => decode(...args)
const fn named() -> result<i64, error> => apply_fallible(parse_lots, 5)";
    let checked = module(source);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    // FN-17: a plain arrow on the operator itself makes no such promise.
    let plain = module(&source.replacen("result<i64, error>", "i64", 1));
    assert_eq!(
        plain.summary(),
        ["m.hgl:8:58 operator/operator.no_candidate FN-17"],
        "{}",
        plain.report
    );
}

/// GEN-6b, GEN-6d, TYPE-9: an atomic scalar can normalize but a list stays wrapped.
#[test]
fn atomic_candidate_shape_depends_on_its_payload() {
    let checked = module("operator f<T>(v: T) requires T in {i64}\nimpl fn f<U>(v: atomic<U>) {}");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // TYPE-9, TYPE-14: unwrapping atomic<T?> still leaves the nullable.
    for payload in ["list<T>", "T?"] {
        let checked = module(&format!(
            "operator f<T>(v: T) -> atomic<{payload}>\nimpl fn f<T>(v: T) -> str => \"bad\""
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:23 operator/impl.result GEN-6"],
            "{}",
            checked.report
        );
    }
}

/// GEN-3 condition 4, GEN-6d, UNIT-13: `==` holds of `0.0` and `-0.0`,
/// two constants, so it does not make two `f64` parameters one, nor a
/// parameter the zero that it equals. Any other number does.
#[test]
fn an_equality_with_a_zero_leaves_a_result_of_two_identities() {
    let two = "<const A: f64, const B: f64>(x: Scaled<A>, y: Scaled<B>)";
    let equal = format!("{two} -> Scaled<A> requires A == B");
    let one = "<const A: f64>(x: Scaled<A>) -> Scaled<A>";
    let open = "<const U: f64>(x: Scaled<U>, y: Scaled<0.0>)";
    let nonzero = "<const U: f64>(x: Scaled<U>, y: Scaled<1.0>)";
    let single = "<const U: f64>(x: Scaled<U>)";
    let mut text = String::from("struct Scaled<const K: f64> { v: i64 }\n");
    let mut expected = Vec::new();
    for (index, (operator, candidate, accepted)) in [
        (equal.as_str(), format!("{open} -> Scaled<0.0> => y"), false),
        (&equal, format!("{open} -> Scaled<U> => x"), true),
        (&equal, format!("{nonzero} -> Scaled<1.0> => y"), true),
        (
            &equal,
            format!("{nonzero} -> Scaled<2.0> => Scaled<2.0>(v: 1)"),
            false,
        ),
        (&equal, format!("{two} -> Scaled<B> => y"), false),
        (&equal, format!("{two} -> Scaled<A> => x"), true),
        (
            &equal,
            format!("{two} -> Scaled<B> requires A == 1.0 => y"),
            true,
        ),
        // Equal values that are no zero are one constant, whichever they are.
        (
            &equal,
            format!("{two} -> Scaled<B> requires A in {{1.0, 2.0}} => y"),
            true,
        ),
        (
            &equal,
            format!("{two} -> Scaled<B> requires B != 0.0 => y"),
            true,
        ),
        (
            &equal,
            format!("{two} -> Scaled<B> requires A in {{0.0, 1.0}} => y"),
            false,
        ),
        (
            one,
            format!("{single} -> Scaled<0.0> requires U == 0.0 => Scaled<0.0>(v: 1)"),
            false,
        ),
        (
            one,
            format!("{single} -> Scaled<0.0> requires U in {{0.0}} => Scaled<0.0>(v: 1)"),
            false,
        ),
        (
            one,
            format!("{single} -> Scaled<1.0> requires U == 1.0 => Scaled<1.0>(v: 1)"),
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        text += &format!("operator f{index}{operator}\nimpl const fn f{index}{candidate}\n");
        if !accepted {
            // `module` puts its own line before these.
            expected.push(format!("m.hgl:{}", 2 * index + 4));
        }
    }
    let checked = module(&text);
    let places: Vec<_> = checked
        .summary()
        .iter()
        .map(|line| {
            assert!(line.ends_with(" operator/impl.result GEN-6"), "{line}");
            line.rsplit_once(':').unwrap().0.to_string()
        })
        .collect();
    assert_eq!(places, expected, "{text}\n{}", checked.report);
}

/// GEN-23: a configuration parameter that is present must keep its `const`.
#[test]
fn a_temporal_candidate_keeps_the_const_on_its_configuration() {
    let checked = module(concat!(
        "operator g{const b: i64 = 1}(a: i64) -> i64\n",
        "impl fn g{b: i64 = 1}(a: i64) -> i64 => a",
    ));
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "operator/impl.parameter");
    assert_eq!(finding.primary, "b");
}

/// GEN-6d, TYPE-25: the parts that a key is compared by belong to the
/// result, so a candidate gives the parts that its operator promises.
#[test]
fn a_candidate_result_keeps_the_key_parts_of_its_operator() {
    for (parts, expected) in [
        (".id", Vec::new()),
        (".rate", vec!["operator/impl.result GEN-6"]),
    ] {
        let checked = module(&format!(
            "struct Bond {{ id: str\nrate: i64 }}
operator uniques<T>(items: list<T>) -> set<T with key {{.id}}> requires T == Bond
native impl const fn uniques(items: list<Bond>) -> set<Bond with key {{{parts}}}>"
        ));
        let found: Vec<_> = checked
            .summary()
            .iter()
            .map(|line| line.split_once(' ').unwrap().1.to_string())
            .collect();
        assert_eq!(found, expected, "{parts}: {}", checked.report);
    }
}
