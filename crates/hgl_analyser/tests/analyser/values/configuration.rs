//! Options, constant parameters and defaults: how each is declared, given
//! and checked.

use super::{NONE, messages};
use crate::common::{body, check, locals, module};
use hgl_analyser::hir::{Callee, ExprKind, Stmt};
use hgl_analyser::{Argument, ConstantValue};

// ---- A parameter that may be omitted comes last ----

/// UNIT-8: "A parameter that may be omitted follows every parameter that
/// may not." TYPE-5: "Fields are declared in any order."
#[test]
fn a_parameter_that_may_be_omitted_follows_those_that_may_not() {
    let checked = module(concat!(
        "const fn fine(a: i64, b: i64 = 1, c: i64?) -> i64 => a\n",
        "const fn late(a: i64 = 1, b: i64) -> i64 => b\n",
        "fn nullable(a: i64?, b: i64) {}\n",
        "fn packed(a: i64 = 1, rest: ...i64) {}\n",
        "struct Fine {\n    id: i64\n    note: str?\n    size: i64 = 1\n}\n",
        "struct Late {\n    size: i64 = 1\n    id: i64\n}\n",
        "abstract struct Base { id: i64 = 0 }\n",
        "struct Child : Base { extra: f64 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:27 type/default.order UNIT-8",
            "m.hgl:4:22 type/default.order UNIT-8",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "parameter `b` may not be omitted, and follows `a`, which may",
            "parameter `b` may not be omitted, and follows `a`, which may",
        ]
    );
}

// ---- Options a candidate declares ----

/// GEN-6: a call "that names an option admits only the candidates that
/// declare it". EXPR-2: a name that neither the operator nor any
/// candidate declares is unknown.
#[test]
fn an_option_no_candidate_for_the_operands_declares_is_rejected() {
    let checked = module(concat!(
        "enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn ratio<const zero: Zero = .ieee>(lhs: f64, rhs: f64) -> f64\n",
        "    requires zero in {.ieee, .nan} => lhs\n",
        "impl const fn ratio(lhs: str, rhs: i64) -> str => lhs\n",
        "const fn uses(a: f64, b: f64, n: i64, text: str) {\n",
        // The candidate for a `str` and an `i64` declares no `zero`.
        "    let a1 = ratio(text, n, zero: .nan)\n",
        // No candidate is for `.error` here.
        "    let a2 = ratio(a, b, zero: .error)\n",
        "    let a3 = ratio(a, b, zerro: .nan)\n",
        "    let a4 = ratio(a, b, zero: .nan, zero: .ieee)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:14 operator/operator.no_candidate GEN-5",
            "m.hgl:9:14 operator/operator.no_candidate GEN-5",
            "m.hgl:10:26 name/argument.unknown EXPR-2",
            "m.hgl:11:38 name/argument.duplicate EXPR-2",
        ]
    );
    assert_eq!(
        messages(&checked)[..2],
        [
            "no value candidate of operator `ratio` takes `str`, `i64`, `zero: .nan`",
            "no value candidate of operator `ratio` takes `f64`, `f64`, `zero: .error`",
        ]
    );
}

/// GEN-4: an operator "owns ... generic relationships, and
/// requirements". Where its requirement says what its result may be, a
/// candidate's result is one of those: with the call's generic
/// arguments in place (GEN-8), that tells apart candidates the
/// arguments alone do not.
#[test]
fn an_operators_requirement_says_what_its_result_may_be() {
    let checked = module(concat!(
        "enum Invalid { error, fail }\n",
        "operator change<T, V, O>(value: V) -> O\n",
        "    requires O in {T, result<T, error>}\n",
        "impl const fn change(value: i64) -> f64 => 1.0\n",
        "impl const fn change(value: i64) -> str => \"x\"\n",
        "impl const fn change<const invalid: Invalid = .error>(value: str) -> result<i64, error>\n",
        "    requires invalid == .error => ok(1)\n",
        "impl const fn change<const invalid: Invalid>(value: str) -> i64\n",
        "    requires invalid == .fail => 1\n",
        "const fn uses(n: i64, text: str) {\n",
        "    let real = change<f64>(n)\n",
        "    let words = change<str>(n)\n",
        "    let parsed = change<i64>(text)\n",
        "    let forced = change<i64>(text, invalid: .fail)\n",
        "    let none = change<bool>(n)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:16 operator/operator.no_candidate GEN-5"]
    );
    assert_eq!(
        messages(&checked),
        [
            "no value candidate of operator `change` takes `i64` and gives `bool` or \
          `result<bool, error>`"
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[2..6],
        [
            "real: f64",
            "words: str",
            "parsed: result<i64, error>",
            "forced: i64",
        ]
    );
}

/// GEN-15: constraints joined by `&&` all hold. Two requirements of an
/// operator's result so joined admit only a result that is in both
/// sets.
#[test]
fn an_operators_joined_requirements_of_its_result_all_hold() {
    let checked = module(concat!(
        "operator both<V, O>(value: V) -> O\n",
        "    requires O in {i64, str} && (O in {str, bool})\n",
        "impl const fn both(value: i64) -> i64 => 1\n",
        "impl const fn both(value: i64) -> str => \"x\"\n",
        "operator neither<V, O>(value: V) -> O\n",
        "    requires O in {i64} && O in {str}\n",
        "impl const fn neither(value: i64) -> i64 => 1\n",
        "impl const fn neither(value: i64) -> str => \"x\"\n",
        "const fn uses(n: i64) {\n",
        "    let one = both(n)\n",
        "    let none = neither(n)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:15 operator/impl.requires GEN-6",
            "m.hgl:8:15 operator/impl.requires GEN-6",
            "m.hgl:9:15 operator/impl.requires GEN-6",
            "m.hgl:12:16 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(locals(&checked, "uses")[1], "one: str");
}

/// EXPR-12: "Resolve configuration that selects an expression's source
/// result type during source checking. A runtime-varying selector
/// cannot change that type." An option a candidate's condition reads is a
/// generic value parameter (GEN-6e), and is given a constant (GEN-8).
#[test]
fn an_option_that_is_no_constant_is_rejected() {
    let checked = module(concat!(
        "enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn ratio<const zero: Zero = .ieee>(lhs: f64, rhs: f64) -> f64\n",
        "    requires zero in {.ieee, .nan} => lhs\n",
        "impl const fn ratio<const zero: Zero>(lhs: f64, rhs: f64) -> result<f64, error>\n",
        "    requires zero == .error => ok(lhs)\n",
        "const fn uses(a: f64, b: f64, policy: Zero) {\n",
        "    let untold = ratio(a, b, zero: policy)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:36 type/generic.argument_constant GEN-8"]
    );
    assert_eq!(locals(&checked, "uses")[3], "untold: _");
}

/// GEN-6: "A call is matched against each candidate's own signature."
/// Candidates may declare their options in different orders, so which
/// option an argument with no name is given to is each candidate's to
/// say: one given in position for one candidate and named for another
/// is given twice only to a candidate that has both in one place.
#[test]
fn an_option_given_in_position_is_each_candidates_own() {
    let checked = module(concat!(
        "operator pick<V>(value: V) -> i64\n",
        "impl const fn pick(value: str, a: i64 = 0) -> i64 => a\n",
        "impl const fn pick(value: i64, b: i64 = 0, a: i64 = 0) -> i64 => a + b\n",
        "const fn uses() {\n",
        // For the second candidate `2` is `b`, and `a` is given once.
        "    let fine = pick(1, 2, a: 3)\n",
        // For the first, `2` is `a`, which is then given twice: it is
        // not admitted, and nothing else takes a `str`.
        "    let twice = pick(\"x\", 2, a: 3)\n",
        // A parameter of the operator is the same place in every
        // candidate.
        "    let again = pick(1, value: 2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:17 operator/operator.no_candidate GEN-5",
            "m.hgl:8:25 name/argument.duplicate EXPR-2",
        ]
    );
    assert_eq!(locals(&checked, "uses")[0], "fine: i64");
}

/// GEN-6: a candidate compares "the option with constants". They are
/// compared as the values they denote, not as they are written: a
/// string by its contents, a number by its value, an integer given to
/// an `f64` option as that number.
#[test]
fn an_options_value_is_compared_as_a_value() {
    let checked = module(concat!(
        "operator mark<V>(value: V) -> str\n",
        "impl const fn mark<const mode: str = \"ab\">(value: i64) -> str\n",
        "    requires mode == \"ab\" => \"exact\"\n",
        "impl const fn mark<const mode: str>(value: i64) -> str\n",
        "    requires mode == \"a b\" => \"spaced\"\n",
        "operator sized<V>(value: V) -> i64\n",
        "impl const fn sized<const limit: i64 = 1000>(value: i64) -> i64\n",
        "    requires limit == 1_000 => 1\n",
        "impl const fn sized<const limit: i64>(value: i64) -> i64\n",
        "    requires limit in {-1, 2} => 2\n",
        "operator near<V>(value: V) -> i64\n",
        "impl const fn near<const within: f64 = 0.0>(value: f64) -> i64\n",
        "    requires within == 1.0 => 1\n",
        // A number under a minus: the least `i64`, whose magnitude is
        // no `i64` (LEX-7), and a duration.
        "operator floor<V>(value: V) -> i64\n",
        "impl const fn floor<const least: i64 = 0>(value: i64) -> i64\n",
        "    requires least == -9223372036854775808 => 1\n",
        "impl const fn floor<const offset: duration = 0s>(value: f64) -> i64\n",
        "    requires offset == -1s => 2\n",
        "const fn uses(x: f64) {\n",
        "    let least = floor(1, least: -9223372036854775808)\n",
        "    let offset = floor(x, offset: -1s)\n",
        // Each is one candidate: were the two strings taken for one,
        // the second call would be ambiguous.
        "    let exact = mark(1)\n",
        "    let spaced = mark(1, mode: \"a b\")\n",
        "    let default = sized(1)\n",
        "    let written = sized(1, limit: 1000)\n",
        "    let negative = sized(1, limit: -1)\n",
        "    let widened = near(x, within: 1)\n",
        // No candidate is for these values.
        "    let other = sized(1, limit: 3)\n",
        "    let unset = near(x)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:29:17 operator/operator.no_candidate GEN-5",
            "m.hgl:30:17 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[1..9],
        [
            "least: i64",
            "offset: i64",
            "exact: str",
            "spaced: str",
            "default: i64",
            "written: i64",
            "negative: i64",
            "widened: i64",
        ]
    );
}

// ---- An option that selects ----

/// GEN-6: "An option that selects among candidates is a generic value
/// parameter, `<const zero: Zero = .ieee>` ... A call admits the
/// candidate only where that holds for the parameter's value at the
/// call, a default included." GEN-8: "A call may give a generic value
/// parameter of its callee by name ... A name binds the callee's generic
/// value parameter of that name, or else its parameter of that name."
#[test]
fn an_option_that_selects_is_a_generic_value_parameter() {
    let checked = module(concat!(
        "enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn ratio<const zero: Zero = .ieee>(lhs: f64, rhs: f64) -> f64\n",
        "    requires zero in {.ieee, .nan} => lhs\n",
        "impl const fn ratio<const zero: Zero>(lhs: f64, rhs: f64) -> result<f64, error>\n",
        "    requires zero == .error => ok(lhs)\n",
        "impl const fn ratio(lhs: str, rhs: i64) -> str => lhs\n",
        "const fn uses(a: f64, b: f64, text: str) {\n",
        // The default: the first candidate's condition holds for it.
        "    let plain = ratio(a, b)\n",
        "    let nan = ratio(a, b, zero: .nan)\n",
        // The second has no default: it is admitted because the call
        // gives the option.
        "    let checked = ratio(a, b, zero: .error)\n",
        // TYPE-7: an enum member written in full is the same constant,
        // in parentheses or not (EXPR-1).
        "    let full = ratio(a, b, zero: Zero.error)\n",
        "    let grouped = ratio(a, b, zero: (Zero.error))\n",
        "    let texts = ratio(text, 2)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses")[3..],
        [
            "plain: f64",
            "nan: f64",
            "checked: result<f64, error>",
            "full: result<f64, error>",
            "grouped: result<f64, error>",
            "texts: str",
        ]
    );
    // What the option is given is a compile-time constant: it is among
    // the call's generic arguments, and not among its arguments.
    let Stmt::Declare {
        value: Some(value), ..
    } = &body(&checked, "uses").statements[2]
    else {
        panic!("a declaration with a value");
    };
    let ExprKind::Call {
        callee: Callee::Candidate { generics, .. },
        arguments,
        ..
    } = &value.kind
    else {
        panic!("a call of a candidate: {:?}", value.kind);
    };
    assert_eq!(arguments.len(), 2);
    let resolved: Vec<String> = generics.iter().map(|generic| generic.to_string()).collect();
    // TYPE-18, FMT-5: a member argument displays with its declared
    // enum's name, the canonical spelling, whatever the source wrote.
    assert_eq!(resolved, ["Zero.error"]);

    // TYPE-7: an enum member is one however it is written. What each
    // call gives `zero`, or the default it takes, comes to the member:
    // the default `.ieee`, `.nan`, `.error`, `Zero.error` and
    // `(Zero.error)`.
    let members: Vec<Option<String>> = body(&checked, "uses").statements[..5]
        .iter()
        .map(|statement| {
            let Stmt::Declare {
                value: Some(value), ..
            } = statement
            else {
                panic!("a declaration with a value");
            };
            let ExprKind::Call {
                callee: Callee::Candidate { generics, .. },
                ..
            } = &value.kind
            else {
                panic!("a call of a candidate: {:?}", value.kind);
            };
            match generics.as_slice() {
                [Argument::Constant(constant)] => match &constant.value {
                    ConstantValue::Member(member) => Some(member.name.clone()),
                    _ => None,
                },
                _ => None,
            }
        })
        .collect();
    let member = |name: &str| Some(name.to_string());
    assert_eq!(
        members,
        [
            member("ieee"),
            member("nan"),
            member("error"),
            member("error"),
            member("error"),
        ]
    );
}

/// GEN-8: "The value a call gives a generic value parameter is a
/// compile-time constant: a literal, an enum member however it is
/// written (TYPE-7), `Zero.nan` or `.nan`, a generic value parameter in
/// scope, or a constant expression of those. Any other rejects." GEN-6:
/// a call "that names an option admits only the candidates that declare
/// it".
#[test]
fn a_selecting_option_is_given_a_compile_time_constant() {
    let checked = module(concat!(
        "enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn ratio<const zero: Zero = .ieee>(lhs: f64, rhs: f64) -> f64\n",
        "    requires zero in {.ieee, .nan} => lhs\n",
        "impl const fn ratio(lhs: str, rhs: i64) -> str => lhs\n",
        "const fn uses<const P: Zero>(a: f64, b: f64, text: str, policy: Zero) {\n",
        // A parameter is known only when the program runs.
        "    let runtime = ratio(a, b, zero: policy)\n",
        // The candidate for a `str` and an `i64` declares no `zero`.
        "    let absent = ratio(text, 2, zero: .nan)\n",
        // An `i64` is no `Zero`.
        "    let mistyped = ratio(a, b, zero: 3)\n",
        // A generic value parameter in scope is a compile-time constant.
        // GEN-7: "A generic body is checked under its stated
        // requirements": `uses` states nothing of `P`, so no candidate is
        // known to admit the call, and it is rejected here.
        "    let passed = ratio(a, b, zero: P)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:37 type/generic.argument_constant GEN-8",
            "m.hgl:9:18 operator/operator.no_candidate GEN-5",
            "m.hgl:10:20 operator/operator.no_candidate GEN-5",
            "m.hgl:11:18 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(locals(&checked, "uses")[7], "passed: _");
}

/// GEN-13: "An explicit `const N: V` declares a value parameter of
/// ordinary type V", and V may name another generic parameter. What a
/// call gives it is held to that type with the candidate's generics
/// resolved.
#[test]
fn a_generic_value_parameters_type_may_be_generic() {
    let checked = module(concat!(
        "operator pick<V, O>(value: V) -> O\n",
        "impl const fn pick<T, const fallback: T>(value: T) -> T => value\n",
        // `T` is in the type of no parameter here: what `fallback` is
        // given says what it is.
        "operator make<V, O>(value: V) -> O\n",
        "impl const fn make<T, const fallback: T>(value: i64) -> T => fallback\n",
        // GEN-12: the first declared that says what `T` is decides it,
        // whatever order the call writes them in.
        "operator both<V>(value: V) -> i64\n",
        "impl const fn both<T, const first: T, const second: T>(value: i64) -> i64 => value\n",
        "const fn orders() {\n",
        "    let declared = both(0, first: 1.5, second: 2)\n",
        "    let written = both(0, second: 2, first: 1.5)\n",
        "}\n",
        "const fn uses() {\n",
        "    let whole = pick(1, fallback: 2)\n",
        "    let text = pick(\"a\", fallback: \"b\")\n",
        // The parameter decides `T` first: an integer literal is then
        // an `f64` where one is expected (EXPR-5).
        "    let real = pick(1.5, fallback: 2)\n",
        "    let made = make(1, fallback: 2)\n",
        "    let word = make(1, fallback: \"b\")\n",
        // A `str` is no `i64`.
        "    let mixed = pick(1, fallback: \"b\")\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:18:17 operator/operator.no_candidate GEN-5"]
    );
    assert_eq!(
        locals(&checked, "orders"),
        ["declared: i64", "written: i64"]
    );
    assert_eq!(
        locals(&checked, "uses")[..5],
        [
            "whole: i64",
            "text: str",
            "real: f64",
            "made: i64",
            "word: str"
        ]
    );
}

/// GEN-13: "An explicit `const N: V` declares a value parameter of
/// ordinary type V", and the default a callable gives it (GEN-2) is a
/// V. A default that is not is reported where it is declared, and a
/// call that takes it is not judged (ERR-9). One whose type names
/// another generic parameter is checked where a call resolves that.
#[test]
fn a_generic_value_parameters_default_is_of_its_type() {
    let checked = module(concat!(
        "enum Zero { ieee, nan }\n",
        "operator pick<V>(value: V) -> i64\n",
        "impl const fn pick<const N: i64 = \"bad\">(value: i64) -> i64 => N\n",
        "impl const fn pick<const mode: Zero = .none>(value: str) -> i64 => 1\n",
        "impl const fn pick<const exact: bool = 1.5>(value: f64) -> i64 => 1\n",
        "operator hold<V, O>(value: V) -> O\n",
        "impl const fn hold<T, const fallback: T = 2>(value: T) -> T => fallback\n",
        "const fn uses() {\n",
        "    let bad = pick(1)\n",
        // Given by name, the default is not what the call takes.
        "    let given = pick(1, N: 3)\n",
        "    let whole = hold(1)\n",
        // EXPR-5: an integer literal is an `f64` where one is expected.
        "    let real = hold(1.5)\n",
        // The default, `2`, is no `str`.
        "    let text = hold(\"a\")\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:35 type/type.mismatch GEN-13",
            "m.hgl:5:39 name/member.unknown TYPE-7",
            "m.hgl:6:40 type/type.mismatch GEN-13",
            "m.hgl:14:16 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "this is a `str`, and the generic value parameter `N` is `i64`"
    );
    assert_eq!(
        locals(&checked, "uses"),
        ["bad: _", "given: i64", "whole: i64", "real: f64", "text: _"]
    );
}

/// GEN-2: "A call resolves a generic of its callee from what it writes
/// ... then from its arguments". A generic value parameter the call
/// gives by name is what it writes: an argument whose type says
/// otherwise is then no argument for the candidate, and is not what
/// decides.
#[test]
fn a_generic_value_given_by_name_is_not_overridden_by_an_argument() {
    let checked = module(concat!(
        "operator count<V>(value: V) -> i64\n",
        "impl const fn count<const N: i64>(value: list<i64, N>) -> i64 => N\n",
        "const fn uses(pair: list<i64, 2>) {\n",
        // From the argument's type, and by name where they agree.
        "    let inferred = count(pair)\n",
        "    let agreed = count(pair, N: 2)\n",
        // A list of two is no list of three.
        "    let differs = count(pair, N: 3)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:19 operator/operator.no_candidate GEN-5"]
    );
    assert_eq!(
        locals(&checked, "uses")[1..3],
        ["inferred: i64", "agreed: i64"]
    );
}

/// GEN-6: "A call admits the candidate only where that holds for the
/// parameter's value at the call, a default included." The value is the
/// one resolved: from an argument's type where that says it, and the
/// default only where nothing else does. GEN-8: a constant expression is
/// a compile-time constant, and is compared as what it comes to.
#[test]
fn a_candidates_condition_is_checked_against_the_value_resolved() {
    let checked = module(concat!(
        "operator count<V>(value: V) -> i64\n",
        "impl const fn count<const N: i64 = 3>(value: list<i64, N>) -> i64\n",
        "    requires N == 3 => N\n",
        "operator pick<V>(value: V) -> i64\n",
        "impl const fn pick<const N: i64>(value: i64) -> i64 requires N == 2 => value\n",
        "operator twice<V>(value: V) -> i64\n",
        "impl const fn twice<const N: i64 = 1 + 1>(value: i64) -> i64\n",
        "    requires N in {2, 4} => value\n",
        "const fn uses(pair: list<i64, 2>, triple: list<i64, 3>) {\n",
        "    let three = count(triple)\n",
        // `N` is 2 here, from the list, and not its default 3.
        "    let two = count(pair)\n",
        // `1 + 1` is 2.
        "    let sum = pick(1, N: 1 + 1)\n",
        "    let other = pick(1, N: 1 + 2)\n",
        "    let default = twice(1)\n",
        "    let given = twice(1, N: 2 * 2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:15 operator/operator.no_candidate GEN-5",
            "m.hgl:14:17 operator/operator.no_candidate GEN-5",
        ]
    );
    let locals = locals(&checked, "uses");
    assert_eq!(locals[2], "three: i64");
    assert_eq!(locals[4], "sum: i64");
    assert_eq!(locals[6..], ["default: i64", "given: i64"]);
}

/// GEN-8: "a generic value parameter in scope" is a compile-time
/// constant. One passed on to a callee's generic value parameter is
/// still that parameter there: the result of `keep(value, N: M)` is a
/// list of `M`, and nothing says `M` is 2.
#[test]
fn a_generic_value_parameter_passed_on_is_still_that_parameter() {
    let checked = module(concat!(
        "operator keep<V, O>(value: V) -> O\n",
        "impl const fn keep<const N: i64>(value: list<i64, N>) -> list<i64, N> => value\n",
        "const fn uses<const M: i64>(value: list<i64, M>) {\n",
        "    let kept = keep(value, N: M)\n",
        "    let two: list<i64, 2> = keep(value, N: M)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:29 operator/operator.no_candidate GEN-5"]
    );
    assert_eq!(locals(&checked, "uses")[1], "kept: list<i64, M>");
}

/// GEN-2: a generic value parameter's default is written in its
/// candidate's declaration, which may be in another file than the call.
/// TYPE-7: an enum member written in full there, `Zero.ieee`, is the
/// constant `.ieee` is, and the candidate's condition is checked
/// against it.
#[test]
fn a_default_is_read_where_its_candidate_is_declared() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export enum Zero { ieee, nan, error }\n",
                "export operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
                "impl const fn ratio<const zero: Zero = (Zero.ieee)>(lhs: f64, rhs: f64) -> f64\n",
                "    requires zero == .ieee => lhs\n",
                // An option that is a parameter, under a name of its
                // own (GEN-6).
                "impl const fn ratio(lhs: i64, rhs: i64, mode: Zero = Zero.nan) -> i64 => lhs\n",
                // TYPE-14: an optional enum's default may be a member.
                "impl const fn ratio<const zero: Zero? = Zero.error>(lhs: str, rhs: str) -> str\n",
                "    requires zero == .error => lhs\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib::{ratio}\n",
                // Padding, so that the call is not at the default's offset.
                "const fn uses(a: f64, n: i64, text: str) {\n",
                "    let real = ratio(a, a)\n",
                "    let whole = ratio(n, n)\n",
                "    let words = ratio(text, text)\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses")[3..],
        ["real: f64", "whole: i64", "words: str"]
    );
}

// ---- A symbol's configuration ----

/// EXPR-10: "A symbol operator may carry named configuration
/// immediately after its token: `a /{zero: .ieee} b` ... Bind these
/// arguments to the same core identity as the named arguments of a call
/// of it ... An entry finds what it names as a named argument does
/// (GEN-8)". EXPR-12: an entry that selects the result type does so
/// when the source is checked. NUM-9: a division under `zero: .error`
/// is a `result`. NUM-8: "A configuration selects the same nominal
/// operator ... an omitted option takes the default they declare".
#[test]
fn a_symbols_configuration_is_its_calls_named_arguments() {
    let checked = module(concat!(
        "const fn uses(a: f64, b: f64, n: i64) {\n",
        "    let plain = a / b\n",
        "    let nan = a /{zero: .nan} b\n",
        "    let checked = a /{zero: .error} b\n",
        "    let whole = n //{zero: .error} 2\n",
        // NUM-4: the tolerances of a comparison of numbers.
        "    let near = a =={abs: 0.01} b\n",
        "    let far = a !={abs: 0.01, rel: 0.1} b\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses")[3..],
        [
            "plain: f64",
            "nan: f64",
            "checked: result<f64, error>",
            "whole: result<i64, error>",
            "near: bool",
            "far: bool",
        ]
    );
    let statements = &body(&checked, "uses").statements;
    let Stmt::Declare {
        value: Some(near), ..
    } = &statements[4]
    else {
        panic!("a declaration with a value");
    };
    // EXPR-13: "left operand, configuration entries in their written
    // order, then right operand".
    let ExprKind::Call { arguments, .. } = &near.kind else {
        panic!("a call: {:?}", near.kind);
    };
    let places: Vec<Option<usize>> = arguments.iter().map(|given| given.parameter).collect();
    assert_eq!(places, [Some(2), Some(0), Some(3)]);
    // What a generic value parameter is given is a constant of the
    // call, and no argument of it.
    let Stmt::Declare {
        value: Some(checked_division),
        ..
    } = &statements[2]
    else {
        panic!("a declaration with a value");
    };
    let ExprKind::Call {
        callee: Callee::Candidate { generics, .. },
        arguments,
        ..
    } = &checked_division.kind
    else {
        panic!("a call of a candidate");
    };
    assert_eq!(arguments.len(), 2);
    let resolved: Vec<String> = generics.iter().map(|generic| generic.to_string()).collect();
    // TYPE-18, FMT-5: a member argument displays with its declared
    // enum's name, the canonical spelling, whatever the source wrote.
    assert_eq!(resolved, ["ZeroPolicy.error"]);
}

/// EXPR-10: "reject unsupported configuration". An entry is checked as
/// a named argument is (EXPR-2, GEN-6, GEN-8): its name is an option a
/// candidate declares, given once; a candidate that does not declare it
/// is not for the symbol; and what selects is a compile-time constant.
#[test]
fn a_symbols_configuration_is_checked_as_named_arguments_are() {
    let checked = module(concat!(
        "const fn uses(a: f64, b: f64, n: i64, policy: ZeroPolicy) {\n",
        "    let unknown = a /{zeo: .nan} b\n",
        "    let twice = a /{zero: .nan, zero: .ieee} b\n",
        "    let operand = a /{rhs: 2.0} b\n",
        // An `i64` cannot hold a NaN (NUM-12).
        "    let none = n //{zero: .nan} n\n",
        // No candidate of `add_` declares `zero`.
        "    let absent = a +{zero: .nan} b\n",
        "    let runtime = a /{zero: policy} b\n",
        "    let minus = -{zero: .nan} a\n",
        // A tolerance is an `f64` (NUM-11).
        "    let mistyped = a =={abs: \"wide\"} b\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:23 name/argument.unknown EXPR-10",
            "m.hgl:4:33 name/argument.duplicate EXPR-10",
            "m.hgl:5:23 name/argument.duplicate EXPR-10",
            "m.hgl:6:18 operator/operator.no_candidate OPS-1",
            "m.hgl:7:22 name/argument.unknown EXPR-10",
            "m.hgl:8:29 type/generic.argument_constant GEN-8",
            "m.hgl:9:19 name/argument.unknown EXPR-10",
            "m.hgl:10:22 operator/operator.no_candidate OPS-2",
        ]
    );
    assert_eq!(
        messages(&checked)[3],
        "`//` takes no `i64` and `i64` with `zero: .nan`"
    );
    assert_eq!(
        messages(&checked)[7],
        "`==` takes no `f64` and `f64` with `abs: str`"
    );
    assert_eq!(messages(&checked)[0], "`/` has no option `zeo`");
}

// ---- Constant parameters and defaults ----

/// FN-1: "a `const` parameter takes what is fixed when the graph is
/// built. In composition that is any ordinary value. In a hook and in a
/// value function it is a constant expression: of literals, enum
/// members, generic value parameters, and the enclosing function's own
/// `const` parameters."
#[test]
fn a_const_parameter_takes_what_is_fixed() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "native type Store\n",
        "native const fn held(store: Store, const key: str) -> bool\n",
        "native const fn tuned(store: Store, const way: Mode, const limit: i64 = 1) -> bool\n",
        // A literal, the function's own `const` parameter, a generic
        // value parameter in a constant expression, and enum members.
        "const fn counted(store: Store) -> bool => held(store, \"count\")\n",
        "const fn named(store: Store, const key: str) -> bool => held(store, key)\n",
        "const fn sized<const N: i64>(store: Store) -> bool => tuned(store, .fast, N + 1)\n",
        "const fn slowed(store: Store) -> bool => tuned(store, Mode.slow, limit: -2)\n",
        // A value of one call: a parameter, a local, and each of two.
        "const fn found(store: Store, key: str) -> bool => held(store, key)\n",
        "const fn bound(store: Store) -> bool {\n",
        "    let key = \"count\"\n",
        "    return held(store, key)\n",
        "}\n",
        "const fn both(store: Store, way: Mode, size: i64) -> bool => tuned(store, way, size)\n",
        // In a hook a node's `const` parameter is fixed, and its input
        // is not.
        "native const fn scaled(value: i64, const factor: i64) -> i64\n",
        "fn node(value: i64, const factor: i64) -> i64 {\n",
        "    when {\n",
        "        let fine = scaled(value, factor)\n",
        "        return scaled(value, value)\n",
        "    }\n",
        "}\n",
        // In composition any ordinary value is fixed.
        "fn graph(value: i64, const factor: i64) -> i64 {\n",
        "    let doubled = factor * 2\n",
        "    return scaled(value, doubled)\n",
        "}\n",
        // A symbol calls the candidate it selects: each link of a
        // chain, and a compound assignment.
        "native impl const fn add_(lhs: Store, const rhs: str) -> Store\n",
        "const fn joined(store: Store) -> Store => store + \"a\" + \"b\"\n",
        "const fn chained(store: Store, key: str) -> Store => store + key + key\n",
        "const fn grown(store: Store, key: str) -> Store {\n",
        "    var total = store\n",
        "    total += key\n",
        "    return total\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:63 type/argument.constant FN-1",
            "m.hgl:13:24 type/argument.constant FN-1",
            "m.hgl:15:75 type/argument.constant FN-1",
            "m.hgl:15:80 type/argument.constant FN-1",
            "m.hgl:20:30 type/argument.constant FN-1",
            "m.hgl:29:62 type/argument.constant FN-1",
            "m.hgl:29:68 type/argument.constant FN-1",
            "m.hgl:32:14 type/argument.constant FN-1",
        ]
    );
}

/// UNIT-8: "Defaults remain required-constant/cold expressions checked
/// against the expected type. Any parameter but a pack may have one: a
/// value function's, const configuration, or a temporal input." Each
/// default is kept, typed, for the stages after.
#[test]
fn a_default_is_a_value_of_its_parameters_type() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn base() -> i64 => 2\n",
        // An integer literal is an `f64` there; `.member` and `null`
        // take the parameter's type; a call is read as any.
        "const fn scaled(value: f64, factor: f64 = 2, side: Side = .buy, extra: i64? = null,\n",
        "    seed: i64 = base()) -> f64 => value\n",
        "fn node(value: i64, const by: i64 = 10, other: f64 = 1.5) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "native const fn held(first: str = \"a\") -> str\n",
        // Of another type than the parameter's.
        "const fn wrong(value: i64 = \"text\", flag: bool = 1) -> i64 => 1\n",
        "fn temporal(value: i64 = 1.5) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        // A generic parameter's type is a call's to say.
        "const fn open<T>(value: T, fallback: T = 1) -> T => value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:29 type/type.mismatch EXPR-5",
            "m.hgl:10:50 type/type.mismatch EXPR-5",
            "m.hgl:11:26 type/type.mismatch EXPR-5",
        ]
    );
    // `scaled`: no default for `value`, and one for each of the rest.
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "scaled")
        .expect("`scaled` is declared");
    let defaults = &module.defaults[index];
    let types: Vec<String> = defaults
        .iter()
        .map(|default| {
            default
                .as_ref()
                .map_or("none".to_string(), |value| value.value.ty.to_string())
        })
        .collect();
    assert_eq!(types, ["none", "f64", "Side", "i64?", "i64"]);
    assert!(
        matches!(
            defaults[1].as_ref().map(|value| &value.value.kind),
            Some(ExprKind::Widen(_))
        ),
        "the `2` of `factor: f64 = 2` is widened"
    );
}

// ---- Configuration in braces ----

/// FN-18: operator configuration cannot be supplied by position or by a
/// parenthesized name. EXPR-2 and EXPR-10 reject duplicate slots and names.
#[test]
fn operator_configuration_is_supplied_only_in_braces() {
    let checked = module(concat!(
        "operator step{by: i64}(value: i64) -> i64\n",
        "impl const fn step{by: i64}(item: i64) -> i64 => item + by\n",
        "const fn missing() -> i64 => step(1)\n",
        "const fn named_wrong() -> i64 => step(1, by: 2)\n",
        "const fn position_wrong() -> i64 => step(1, 2)\n",
        "const fn unknown() -> i64 => step{wrong: 1, by: 2}(3)\n",
        "const fn duplicated() -> i64 => step{by: 1, by: 2}(3)\n",
        "const fn duplicates_position() -> i64 => step{by: 1, value: 2}(3)\n",
        "const fn accepted() -> i64 => step{by: 2}(value: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 type/argument.missing FN-18",
            "m.hgl:5:42 name/argument.unknown FN-18",
            "m.hgl:6:45 type/argument.unexpected FN-18",
            "m.hgl:7:35 name/argument.unknown FN-18",
            "m.hgl:8:45 name/argument.duplicate EXPR-2",
            "m.hgl:9:64 name/argument.duplicate EXPR-2",
        ]
    );
}

/// GEN-6 and FN-18: a candidate cannot move an operator's configuration
/// parameter to the ordinary list.
#[test]
fn operator_candidates_declare_the_public_configuration_in_braces() {
    let checked = module(concat!(
        "operator step{by: i64}(value: i64) -> i64\n",
        "impl const fn step(value: i64, by: i64) -> i64 => value + by\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:15 operator/impl.configuration GEN-6"]
    );
}

/// EXPR-10, GEN-6 and GEN-8: braces can name an operator-wide generic
/// value, an ordinary candidate option, or an ordinary public parameter.
#[test]
fn named_operator_braces_preserve_generic_and_ordinary_options() {
    let checked = module(concat!(
        "operator window<const size: i64 = 1>(value: i64) -> list<i64, size>\n",
        "impl const fn window(value: i64) -> list<i64, 1> => [value]\n",
        "impl const fn window(value: i64) -> list<i64, 2> => [value, value]\n",
        "operator scale(value: i64) -> i64\n",
        "impl const fn scale(x: i64, factor: i64 = 2) -> i64 => x * factor\n",
        "const fn uses(x: i64) {\n",
        "    let defaulted = window(x)\n",
        "    let expanded = window{size: 2}(x)\n",
        "    let both = scale{factor: 3, value: x}()\n",
        "    let old = scale(x, factor: 3)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses")[1..],
        [
            "defaulted: list<i64, 1>",
            "expanded: list<i64, 2>",
            "both: i64",
            "old: i64",
        ]
    );
}

/// FN-18 and EXPR-10: a symbol's operands skip its required public
/// configuration slot. Its braces supply the slot by name.
#[test]
fn symbol_operands_skip_the_public_configuration_slots() {
    let checked = check(&[
        (
            "core.hgl",
            concat!(
                "module core\n",
                "export operator add_{adjustment: i64}(left: i64, right: i64) -> i64\n",
                "impl const fn add_{adjustment: i64}(lhs: i64, rhs: i64) -> i64 => adjustment\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "const fn configured() -> i64 => 2 +{adjustment: 3} 4\n",
                "const fn omitted() -> i64 => 2 + 4\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:32 type/argument.missing FN-18"]
    );
    let body = body(&checked, "configured");
    let [
        Stmt::Return {
            value: Some(value), ..
        },
    ] = body.statements.as_slice()
    else {
        panic!("expected a single return");
    };
    let ExprKind::Call { arguments, .. } = &value.kind else {
        panic!("the configured addition selected its candidate");
    };
    let slots: Vec<_> = arguments
        .iter()
        .map(|argument| argument.parameter)
        .collect();
    assert_eq!(slots, [Some(1), Some(0), Some(2)]);
}
