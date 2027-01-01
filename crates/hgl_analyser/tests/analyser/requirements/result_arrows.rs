//! The result arrow of a named operator requirement (GEN-16), written or
//! left out, and what the body knows of the result. Part of [`super`].

use super::*;

/// GEN-10e, GEN-16c.3. A field named only in the result arrow asks
/// for its declared type, even when the field holds an ordinary list.
#[test]
fn a_field_result_arrow_keeps_its_atomic_type() {
    let checked = module(
        r#"struct Plain { items: list<i64> }
struct Whole { items: atomic<list<i64>> }
operator make<A, B>(value: A) -> B
impl const fn make(value: i64) -> list<i64> => [value]
@suppress_warning("requires.unused")
const fn can_make<S>(row: S) -> bool
    requires each T in field_types(S) { make(i64) -> T } => true
const fn accepted(row: Plain) -> bool => can_make(row)
const fn rejected(row: Whole) -> bool => can_make(row)
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:42 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-5: "Match candidates against the requested output before
/// inputs". Two requirements may name one operator with the same types
/// and different results (GEN-16: "A result arrow constrains that
/// operator's result type"): the call is the one that gives what its
/// place expects, whichever is written first.
#[test]
fn a_requirement_is_chosen_by_the_result_asked_for() {
    let checked = module(concat!(
        "operator measure<V, O>(value: V) -> O\n",
        "const fn wide<T>(a: T) -> f64\n",
        "    requires measure(T) -> i64 && measure(T) -> f64 => measure(a)\n",
        "const fn narrow<T>(a: T) -> i64\n",
        "    requires measure(T) -> i64 && measure(T) -> f64 => measure(a)\n",
        "const fn either<T>(a: T) requires measure(T) -> i64 && measure(T) -> f64 {\n",
        "    let real: f64 = measure(a)\n",
        // Nothing is asked for: the two say nothing of the type (GEN-7b,
        // condition 7).
        "    let first = measure(a)\n",
        "}\n",
        // Neither gives a `str`: the first stands, and does not fit.
        "const fn neither<T>(a: T) -> str\n",
        "    requires measure(T) -> i64 && measure(T) -> f64 => measure(a)\n",
    ));
    // The one not chosen states no use (GEN-16i, condition 3).
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:14 warning/requires.unused GEN-16i",
            "m.hgl:6:35 warning/requires.unused GEN-16i",
            "m.hgl:12:56 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(locals(&checked, "either")[1..], ["real: f64", "first: _"]);
}

/// GEN-7 and GEN-16: an unarrowed stated requirement does not supply an
/// arbitrary result. A fixed public result such as `compare_`'s is safe;
/// open-result `convert`, `measure` and a bogus `compare_` arrow reject.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_unarrowed_requirement_does_not_supply_an_arbitrary_result() {
    let cases = [
        concat!(
            "struct OnlyInt { v: i64 }\n",
            "impl const fn convert(value: OnlyInt) -> i64 => value.v\n",
            "const fn to_str<T>(x: T) -> str requires convert(T) -> str => convert<str>(x)\n",
            "const fn bad_convert<T>(x: T) -> str requires convert(T) => to_str(x)\n",
            "const fn boom_convert(x: OnlyInt) -> str => bad_convert(x)\n",
        ),
        concat!(
            "operator measure<T, R>(x: T) -> R\n",
            "impl const fn measure(x: i64) -> str => \"ok\"\n",
            "const fn needs_i64<T>(x: T) -> i64 requires measure(T) -> i64 => measure(x)\n",
            "const fn bad_caller<T>(x: T) -> i64 requires measure(T) => needs_i64(x)\n",
            "const fn boom() -> i64 => bad_caller(1)\n",
        ),
        concat!(
            "const fn wants_str_cmp<T>(a: T, b: T) -> bool requires compare_(T, T) -> str => true\n",
            "const fn calls_bogus<T>(a: T, b: T) -> bool requires compare_(T, T) => wants_str_cmp(a, b)\n",
            "const fn boom_cmp() -> bool => calls_bogus(1, 2)\n",
        ),
        concat!(
            "struct OnlyInt { v: i64 }\n",
            "impl const fn convert(value: OnlyInt) -> i64 => value.v\n",
            "operator show<T>(x: T) -> str\n",
            "impl const fn show<T>(x: T) -> str requires convert(T) -> str => convert<str>(x)\n",
            "const fn bad_show<T>(x: T) -> str requires convert(T) => show(x)\n",
            "const fn boom_show(x: OnlyInt) -> str => bad_show(x)\n",
        ),
        concat!(
            "abstract struct Shape { id: i64 }\n",
            "struct Circle : Shape { r: i64 }\n",
            "struct Square : Shape { s: i64 }\n",
            "operator join_shape<T>(a: T, b: T) -> T\n",
            "impl const fn join_shape(a: Shape, b: Shape) -> Shape => a\n",
            "const fn needs_circle<A, B>(a: A, b: B) -> A requires join_shape(A, B) -> A => join_shape(a, b)\n",
            "const fn caller<A, B>(a: A, b: B) -> A requires join_shape(A, B) => needs_circle(a, b)\n",
            "const fn boom(c: Circle, s: Square) -> Circle => caller(c, s)\n",
        ),
        concat!(
            "operator join_val<T>(a: T, b: T) -> T\n",
            "impl const fn join_val(a: i64?, b: i64?) -> i64? => null\n",
            "const fn needs_A<A, B>(a: A, b: B) -> list<A> requires join_val(A, B) -> A => [join_val(a, b)]\n",
            "const fn caller<A, B>(a: A, b: B) -> list<A> requires join_val(A, B) => needs_A(a, b)\n",
            "const fn boom(a: i64, b: i64?) -> list<i64> => caller(a, b)\n",
        ),
        concat!(
            "operator box_unwrap<T>(x: T?) -> list<T>\n",
            "impl const fn box_unwrap(x: i64?) -> list<i64> => [0]\n",
            "const fn needs_list<T>(x: T) -> list<T> requires box_unwrap(T) -> list<T> => box_unwrap(x)\n",
            "const fn bad<T>(x: T) -> list<T> requires box_unwrap(T) => needs_list(x)\n",
            "const fn boom(x: i64?) -> list<i64?> => bad(x)\n",
        ),
    ];
    for (index, source) in cases.into_iter().enumerate() {
        let checked = module(source);
        assert!(checked.rejected, "accepted an arbitrary result:\n{source}");
        let expected = if index == 3 {
            "operator/operator.no_candidate"
        } else {
            "constraint/requires.unmet"
        };
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == expected),
            "expected {expected}:\n{}\n{source}",
            checked.report
        );
    }
}

/// GEN-16 and ERR-15: a requirement's result arrow is taken as written.
/// A candidate that gives a `result<R, error>` or an `R?` does not
/// answer an arrow of `R`, and one that gives a `result<R, error>` does
/// not answer an arrow of `R?` either: a required call cannot
/// materialize the read (hgl_spec#306, option a). The call that makes
/// the instance rejects (`requires.unmet`), at the call. Asking for the
/// result whole, the TYPE-14 widening, and the ordinary direct-call
/// read still hold.
#[test]
fn a_requirement_s_result_arrow_is_taken_as_written() {
    let checked = module(concat!(
        "operator parse<R, T>(value: T) -> R\n",
        "impl const fn parse(value: str) -> result<i64, error> => convert<i64>(value)\n",
        "operator find<R, T>(value: T) -> R\n",
        "impl const fn find(value: str) -> i64? => null\n",
        "operator sure<R, T>(value: T) -> R\n",
        "impl const fn sure(value: str) -> i64 => 7\n",
        "const fn via_parse<T>(x: T) -> i64 requires parse(T) -> i64 => parse<i64>(x)\n",
        "const fn via_find<T>(x: T) -> i64 requires find(T) -> i64 => find<i64>(x)\n",
        "const fn via_nullable<T>(x: T) -> i64? requires parse(T) -> i64? => parse<i64?>(x)\n",
        "const fn via_whole<T>(x: T) -> result<i64, error>\n",
        "    requires parse(T) -> result<i64, error> => parse<result<i64, error>>(x)\n",
        "const fn via_widen<T>(x: T) -> i64? requires sure(T) -> i64? => sure<i64?>(x)\n",
        "const fn direct(x: str) -> i64 => parse<i64>(x)\n",
        "const fn calls() {\n",
        "    let a = via_parse(\"7\")\n",
        "    let b = via_find(\"x\")\n",
        "    let c = via_nullable(\"7\")\n",
        "    let d = via_whole(\"7\")\n",
        "    let e = via_widen(\"7\")\n",
        "    let f = direct(\"7\")\n",
        "}\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "constraint/requires.unmet",
            "constraint/requires.unmet",
            "constraint/requires.unmet",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        answers(&checked, "calls"),
        ["unread", "unread", "unread", "parse(str)", "sure(str)", ""],
        "{}",
        checked.report
    );
    // The ordinary direct call reads the candidate's result (ERR-15):
    // the same candidate is selected in `direct` as the whole-result
    // instance of `via_whole` takes.
    let source = selected_sources(&checked, "direct");
    assert_eq!(source.len(), 1, "{}", checked.report);
    assert!(
        source[0].contains("result<i64, error> => convert<i64>(value)"),
        "{}",
        checked.report
    );
}

/// GEN-5 and GEN-16: a candidate that guarantees its value under an
/// operator that declares `result<T, error>` still answers a
/// requirement that asks for the complete result, and the instance
/// delivers it whole.
#[test]
fn a_guaranteed_candidate_still_answers_a_complete_result_requirement() {
    let checked = module(concat!(
        "operator deliver<T>(value: T) -> result<T, error>\n",
        "impl const fn deliver(value: i64) -> i64 => value\n",
        "const fn via_deliver<T>(x: T) -> result<i64, error>\n",
        "    requires deliver(T) -> result<i64, error> => deliver(x)\n",
        "const fn calls() {\n",
        "    let d = via_deliver(7)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(answers(&checked, "calls"), ["deliver(i64)"]);
}

/// GEN-16: the result arrow is taken as written for every operator,
/// Core's `convert` among them: a candidate that gives
/// `result<str, error>` answers no `convert(T) -> str`, and the call
/// rejects (`requires.unmet`). No rule special to `convert` decides it
/// (#939, superseding the special case of #978; hgl_spec#306).
#[test]
fn a_fallible_conversion_answers_no_text_requirement() {
    let checked = module(concat!(
        "struct Token { id: i64 }\n",
        "impl const fn convert(value: Token) -> result<str, error> => ok(\"word\")\n",
        "const fn word<T>(value: T) -> str requires convert(T) -> str =>\n",
        "    convert<str>(value)\n",
        "const fn whole<T>(value: T) -> result<str, error>\n",
        "    requires convert(T) -> result<str, error> => convert<result<str, error>>(value)\n",
        "const fn calls() {\n",
        "    let a = word(Token(id: 5))\n",
        "    let b = whole(Token(id: 5))\n",
        "}\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet"],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("the `requires` of `word` does not hold for this call"),
        "{}",
        checked.report
    );
}

/// GEN-16: recovery after an arrow cannot supply an unarrowed guarantee.
#[test]
fn missing_requirement_result_leaves_the_call_unproven() {
    let checked = common::check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator add<T>(a: T, b: T) -> T\n",
            "impl const fn add(a: i64, b: i64) -> i64 => a + b\n",
            "const fn checked<T, ...Ts>(x: T, xs: ...Ts) -> bool requires add(T, T) -> => true\n",
            "const fn caller() -> bool => checked(1, true)\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 1);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:30 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-6d, GEN-7a, GEN-16: a requirement that writes no arrow gives the
/// body the result the operator declares, where every candidate gives it for
/// the types supplied. A field the result lacks is `member.unknown` where the
/// body is declared (EXPR-7). A result no input decides stays unknown (#2767).
#[test]
fn a_requirement_with_no_arrow_gives_the_operators_declared_result() {
    let declared = concat!(
        "struct Point {\n    x: i64\n}\n",
        "operator as_point<T>(value: T) -> Point\n",
        "impl const fn as_point(value: i64) -> Point => Point(x: value)\n",
        "operator front<V>(items: list<V>) -> V\n",
        "impl const fn front(items: list<i64>) -> i64 => items[0]\n",
        "operator made<V, R>(value: V) -> R\n",
        "impl const fn made(value: i64) -> Point => Point(x: value)\n",
    );
    for (body, expected) in [
        (
            "const fn read<T>(v: T) -> i64 requires as_point(T) => as_point(v).x",
            None,
        ),
        (
            "const fn first<T>(v: list<T>) -> T requires front(list<T>) => front(v)",
            None,
        ),
        (
            "fn hook<T>(v: T) -> i64 requires as_point(T) { when { return as_point(v).x } }",
            None,
        ),
        (
            "const fn open<T>(v: T) -> i64 requires made(T) => made(v).nope",
            None,
        ),
        (
            "const fn read<T>(v: T) -> i64 requires as_point(T) => as_point(v).nope",
            Some("m.hgl:11:67 name/member.unknown EXPR-7"),
        ),
        (
            "const fn first<T>(v: list<T>) -> i64 requires front(list<T>) => front(v)",
            Some("m.hgl:11:65 type/type.mismatch EXPR-5"),
        ),
    ] {
        let checked = module(&format!("{declared}{body}\n"));
        let expected: Vec<_> = expected.into_iter().collect();
        assert_eq!(checked.summary(), expected, "{body}: {}", checked.report);
    }
}

/// GEN-6d, GEN-7g, GEN-16c: a requirement with no arrow leaves the result to
/// each instance where a candidate may give another than the one declared for
/// the types supplied: it may take one of them widened, or give an R for a
/// declared `R?`. Of two requirements supplied alike, the one that gives what
/// the place expects is the call (GEN-5).
#[test]
fn a_requirement_with_no_arrow_leaves_a_result_candidates_may_vary() {
    let declared = concat!(
        "abstract struct Shape {\n    x: i64\n}\n",
        "struct Round : Shape {\n    r: i64\n}\n",
        "operator mix<V>(a: V, b: V) -> V\n",
        "impl const fn mix(a: f64, b: f64) -> f64 => a + b\n",
        "impl const fn mix(a: Shape, b: Shape) -> Shape => b\n",
        "operator listed<V>(value: V) -> list<V>\n",
        "impl const fn listed(value: Shape) -> list<Shape> => [value]\n",
        "operator present<V>(value: V?) -> list<V>\n",
        "impl const fn present(value: i64?) -> list<i64> => []\n",
        "operator paired<V>(value: tuple<V?, i64>) -> V\n",
        "impl const fn paired(value: tuple<i64?, i64>) -> i64 => value[1]\n",
        "operator maybe<V>(value: V) -> Round?\n",
        "impl const fn maybe(value: i64) -> Round => Round(x: value, r: 1)\n",
    );
    for (body, call) in [
        (
            "const fn f<T>(a: T, b: f64) -> f64 requires mix(T, f64) => mix(a, b)",
            "f(1.5, 2.5) == 4.0",
        ),
        (
            "const fn f<T>(a: T, b: Shape) -> Shape requires mix(T, Shape) => mix(a, b)",
            "f(Round(x: 1, r: 1), Round(x: 2, r: 1)).x == 2",
        ),
        (
            "const fn f<T>(a: f64, b: T) -> T requires mix(f64, T) => mix(a, b)",
            "f(1.5, 2.5) == 4.0",
        ),
        (
            "const fn f<T>(v: T) -> list<Shape> requires listed(T) => listed(v)",
            "f(Round(x: 1, r: 1))[0].x == 1",
        ),
        (
            "const fn f<T>(v: T) -> list<i64> requires present(T) => present(v)",
            "f(1) == []",
        ),
        (
            "const fn f<T>(v: tuple<T, i64>) -> i64 requires paired(tuple<T, i64>) => paired(v)",
            "true",
        ),
        (
            "const fn f<T>(v: T) -> list<Round> requires maybe(T) => [maybe(v)]",
            "f(1)[0].x == 1",
        ),
        (
            "const fn f<T>(v: T) -> Round requires maybe(T) && maybe(T) -> Round => maybe(v)",
            "f(1).x == 1",
        ),
    ] {
        let checked = module(&format!("{declared}{body}\ntest t {{ assert {call} }}\n"));
        assert_eq!(checked.summary(), NONE, "{body}: {}", checked.report);
    }
}
