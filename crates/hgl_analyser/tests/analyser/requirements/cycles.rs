//! A requirement whose test comes back to itself (GEN-16): the repeat left
//! out, the candidate another one justifies, the cycle a negation makes, and
//! where each is reported. Part of [`super`].

use super::*;

/// GEN-7e, GEN-16d: the fallback justifies the more specific candidate.
/// Keep both selections when recording the evidence for the caller.
#[test]
fn a_stated_requirement_keeps_the_candidate_justified_by_a_fallback() {
    let fallback = "impl const fn p<A, B>(a: A, b: B) -> i64 => 1\n";
    let specific = "impl const fn p<B>(a: i64, b: B) -> i64 requires p(i64, B) -> i64 => 2\n";
    for (candidates, first) in [
        ([fallback, specific], "i64"),
        ([specific, fallback], "i64"),
        ([fallback, specific], "_"),
    ] {
        let checked = module(&format!(
            "operator p<A, B>(a: A, b: B) -> i64\n{}\
             const fn via<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n\
             fn wired<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n\
             const fn value() -> i64 => via(1, \"x\")\n\
             const fn immediate() -> i64 => p(1, \"x\")\n\
             fn graph(a: i64, b: str) -> i64 => wired(a, b)\n\
             instantiate p<{first}, str>\n\
             test direct {{ assert p(1, \"x\") == 2 }}\n\
             test forwarded {{ assert via(1, \"x\") == 2 }}\n",
            candidates.concat()
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        assert_eq!(answers(&checked, "value"), ["p(i64, B) [p(A, B)]"]);
        assert_eq!(answers(&checked, "immediate"), ["p(A, B)"]);
        let instantiated: Vec<_> = checked.modules()[0]
            .instantiation_requests
            .iter()
            .flat_map(|request| &request.requirements)
            .map(|one| answer(&checked, one))
            .collect();
        assert_eq!(instantiated, ["p(A, B)"]);
        assert_eq!(answers(&checked, "graph"), ["p(i64, B) [p(A, B)]"]);
    }
}

/// GEN-7e, GEN-16d: keep the fallback's own answer on changed inputs.
/// The solver test checks the same selections at the GEN-13 bound.
#[test]
fn a_fallback_keeps_its_evidence_on_changed_inputs() {
    let checked = module(concat!(
        "struct Wrap<T> { x: T }\n",
        "operator p<A, B>(a: A, b: B) -> i64\n",
        "impl const fn p<T>(a: i64, b: Wrap<T>) -> i64 requires p(i64, Wrap<T>) -> i64 => 1\n",
        "impl const fn p<A, T>(a: A, b: Wrap<T>) -> i64 requires p(bool, T) -> i64 => 2\n",
        "impl const fn p(a: bool, b: str) -> i64 => 3\n",
        "const fn via<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n",
        "const fn value(b: Wrap<str>) -> i64 => via(1, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        answers(&checked, "value"),
        ["p(i64, Wrap<T>) [p(A, Wrap<T>) [p(bool, str)]]"]
    );
}

/// GEN-16d: a candidate's guard can itself need recursive evidence.
#[test]
fn another_operators_guard_keeps_the_more_specific_answer() {
    let checked = module(concat!(
        "operator only<T>(v: T) -> i64\n",
        "impl const fn only<T>(v: T?) -> i64 => 1\n",
        "impl const fn only<T>(v: T) -> i64 requires only(T) -> i64 => 2\n",
        "operator pick<T>(v: T) -> i64\n",
        "impl const fn pick<T>(v: T) -> i64 requires only(T) -> i64 => only(v)\n",
        "const fn chosen() -> i64 => pick(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(answers(&checked, "chosen"), ["only(T) [only(T?)]"]);
}

/// GEN-16d, GEN-7e: the repeat can pass through another operator.
#[test]
fn a_mutual_requirement_records_the_remaining_answer() {
    let checked = module(concat!(
        "operator same<T>(l: T, r: T) -> str\n",
        "operator differ<T>(l: T, r: T) -> str\n",
        "impl const fn same<T>(l: T, r: T) -> str => \"base\"\n",
        "impl const fn same<T>(l: list<T>, r: list<T>) -> str\n",
        "    requires differ(list<T>, list<T>) -> str => \"list\"\n",
        "impl const fn differ<T>(l: T, r: T) -> str requires same(T, T) -> str => \"d\"\n",
        "const fn shown<T>(v: T) -> str requires same(T, T) -> str => same(v, v)\n",
        "const fn use_list(v: list<i64>) -> str => shown(v)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        answers(&checked, "use_list"),
        ["same(list<T>, list<T>) [differ(T, T) [same(T, T)]]"]
    );
}

/// GEN-16f, GEN-24: counting the candidate that needed the repeat
/// exposes a tie, including when the operator is called directly.
#[test]
fn a_repeat_cannot_hide_an_ambiguous_requirement() {
    let checked = module(concat!(
        "operator p<A, B>(a: A, b: B) -> i64\n",
        "impl const fn p<B>(a: i64, b: B) -> i64 => 1\n",
        "impl const fn p<A>(a: A, b: i64) -> i64 requires p(i64, i64) -> i64 => 2\n",
        "const fn via<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n",
        "const fn g() -> i64 => via(1, 2)\n",
        "const fn direct() -> i64 => p(1, 2)\n",
        "const fn untied() -> i64 => via(1, \"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:48 constraint/requires.cycle GEN-16",
            "m.hgl:7:29 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-15b, GEN-16f: the tie is immaterial if the other arm settles
/// the condition, whichever arm is read first.
#[test]
fn an_independent_alternative_settles_a_tied_repeat() {
    let checked = module(concat!(
        "operator p<A, B>(a: A, b: B) -> i64\n",
        "impl const fn p<B>(a: i64, b: B) -> i64 => 1\n",
        "impl const fn p<A>(a: A, b: i64) -> i64 requires p(i64, i64) -> i64 => 2\n",
        "const fn before<A, B>(a: A, b: B) -> i64 requires A == i64 || p(A, B) -> i64 => 0\n",
        "const fn after<A, B>(a: A, b: B) -> i64 requires (p(A, B) -> i64) || A == i64 => 0\n",
        "const fn both() -> i64 => before(1, 2) + after(1, 2)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-15b, GEN-16f: only a necessary repeat turns a tie into a cycle.
/// A resolved strip_null operand denotes the same repeat as the plain type.
#[test]
fn a_tied_guard_depends_on_the_resolved_repeat_in_either_order() {
    for (guard, cycle) in [
        ("(p(i64, i64) -> i64) || A == i64", false),
        ("A == i64 || (p(i64, i64) -> i64)", false),
        ("(p(A, i64) -> i64) || A == str", true),
        ("(p(strip_null(A), i64) -> i64) || A == str", true),
    ] {
        let checked = module(&format!(
            "operator p<A, B>(a: A, b: B) -> i64\n\
             impl const fn p<B>(a: i64, b: B) -> i64 => 1\n\
             impl const fn p<A>(a: A, b: i64) -> i64 requires {guard} => 2\n\
             const fn direct() -> i64 => p(1, 2)\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        let ambiguous = codes.contains(&"operator/operator.ambiguous");
        let cyclic = codes.contains(&"constraint/requires.cycle");
        assert_eq!((ambiguous, cyclic), (!cycle, cycle), "{guard}: {codes:?}");
    }
}

/// OPS-2, GEN-16d: equality of a recursive field is a separate lookup.
#[test]
fn a_part_comparison_does_not_exclude_the_enclosing_candidate() {
    let checked = module(concat!(
        "struct Link {\n    tail: Link? = null\n    v: i64\n}\n",
        "const fn eq_asked<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn links_asked(a: Link, b: Link) -> bool => eq_asked(a, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16 and GEN-3: a requirement holds where a candidate takes the
/// types, and a candidate takes them where its `requires` holds. A test
/// that comes back to a requirement still being tested shows nothing:
/// `text(T?)` requiring `text(T)` with `bytes` for `T` is no candidate
/// for `bytes` (#1073), directly or through another operator. Where
/// another way holds, the call is clean. Each rejection names the
/// candidate the test left out and the requirement that came back to it.
#[test]
fn a_requirement_that_comes_back_to_itself_does_not_hold() {
    let checked = module(concat!(
        "operator text<T>(value: T) -> str\n",
        "impl const fn text(value: i64) -> str => \"i64\"\n",
        "impl const fn text<T>(value: T?) -> str requires text(T) -> str => \"nullable\"\n",
        // Line 5.
        "const fn raw_bytes(value: bytes) -> str => text(value)\n",
        "const fn one(value: i64) -> str => text(value)\n",
        "const fn some(value: i64?) -> str => text(value)\n",
        "operator a<T>(value: T) -> str\n",
        "operator b<T>(value: T) -> str\n",
        "impl const fn a(value: i64) -> str => \"a\"\n",
        // This direct whole-nullable candidate is another way that holds
        // without generic payload inference in the recursive requirement.
        "impl const fn a(value: i64?) -> str => \"a nullable\"\n",
        "impl const fn a<T>(value: T?) -> str requires b(T) -> str => \"a?\"\n",
        "impl const fn b<T>(value: T) -> str requires a(T?) -> str => \"b\"\n",
        // Line 13.
        "const fn mutual(value: bytes) -> str => a(value)\n",
        "const fn mutual_held(value: i64) -> str => b(value)\n",
        "const fn generic<U>(value: U?) -> str requires text(U) -> str => text(value)\n",
        "const fn generic_held(value: i64?) -> str => generic(value)\n",
        // Line 17.
        "const fn generic_raw(value: bytes?) -> str => generic(value)\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:44 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:14:41 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:18:47 constraint/requires.unmet GEN-3, GEN-16",
        ],
        "{}",
        checked.report
    );
    for note in [
        "requirement cycle: `text<T>(value: T?) -> str` requires `text(bytes)`, the candidate \
         being tested; it is left out",
        "requirement cycle: `b<T>(value: T) -> str` requires `a(bytes?)`, whose candidate requires \
         `b(bytes)`, the candidate being tested; it is left out",
    ] {
        assert!(checked.report.contains(note), "{}", checked.report);
    }
}

/// GEN-16: testing a requirement tests the `requires` of the candidates
/// it is tested against, and may come back to a candidate whose
/// `requires` it is already testing. With a `!` on the way, the program
/// rejects at the call or the requirement that began the whole test
/// (`requires.cycle`): `first(1)`, whose candidate asks `!second(i64)`,
/// whose candidate asks `!first(i64)`. The declarations reject nothing.
#[test]
fn a_requirement_that_returns_to_itself_under_a_negation_rejects() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        // Line 5.
        "const fn one() -> str => first(1)\n",
        "const fn two() -> str => second(1)\n",
        "const fn unannotated() -> str {\n",
        "    let x = first(1)\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:26 constraint/requires.cycle GEN-16",
            "m.hgl:7:26 constraint/requires.cycle GEN-16",
            "m.hgl:9:13 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
    // GEN-16: "a candidate whose `requires` it is already testing, for
    // a call or for a requirement": the repeat each call reports is the
    // requirement the call itself tests, not one a step on.
    for (finding, name) in checked.findings.iter().zip(["first", "second", "first"]) {
        assert!(
            finding.message.contains(&format!("`{name}`")),
            "{}",
            finding.message
        );
    }
}

/// GEN-15, GEN-16e: a repeat under a `!` rejects where the answer needs
/// it. An `||` with a side that holds, and an `&&` with one that does
/// not, are answered without it, whichever side is written first.
#[test]
fn a_repeat_under_a_negation_rejects_only_where_the_answer_needs_it() {
    let cycle = "constraint/requires.cycle";
    let missing = "operator/operator.no_candidate";
    for (left, joins, right, whole, text) in [
        ("T == i64", "||", "!s(T)", None, Some(cycle)),
        ("T == i64", "&&", "!s(T)", Some(cycle), Some(missing)),
        // Under a `!`, and with a term that settles neither side.
        ("!(T != i64)", "||", "!(s(T))", None, Some(cycle)),
        ("T == i64", "||", "(!s(T) && T != bool)", None, Some(cycle)),
        (
            "T == i64",
            "&&",
            "(!s(T) || T == bool)",
            Some(cycle),
            Some(missing),
        ),
        // Through a second operator.
        ("T == i64", "||", "!second(T)", None, Some(cycle)),
        ("T == i64", "&&", "!second(T)", Some(cycle), Some(missing)),
    ] {
        for (left, right) in [(left, right), (right, left)] {
            for (argument, expected) in [("1", whole), ("\"a\"", text)] {
                let condition = format!("{left} {joins} {right}");
                let checked = module(&format!(
                    "operator s<T>(x: T) -> i64\n\
                     operator second<T>(x: T) -> i64\n\
                     impl const fn second<T>(x: T) -> i64 requires !s(T) => 2\n\
                     impl const fn s<T>(x: T) -> i64 requires {condition} => 1\n\
                     const fn a() -> i64 => s({argument})\n"
                ));
                let codes: Vec<&str> = checked
                    .findings
                    .iter()
                    .map(|finding| finding.code.as_str())
                    .collect();
                let expected: Vec<&str> = expected.into_iter().collect();
                assert_eq!(
                    codes, expected,
                    "{condition}, {argument}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-16e: one candidate that is answered without the repeat takes back
/// nothing of another that needs it, whichever is declared first.
#[test]
fn a_repeat_another_candidate_needs_is_reported() {
    let settled = "impl const fn s<T>(x: T) -> i64 requires !s(T) || T == i64 => 1\n";
    let needs = "impl const fn s(x: i64) -> i64 requires !s(i64) => 2\n";
    for candidates in [[settled, needs], [needs, settled]] {
        let checked = module(&format!(
            "operator s<T>(x: T) -> i64\n{}const fn a() -> i64 => s(1)\n",
            candidates.concat()
        ));
        let codes: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, ["constraint/requires.cycle"], "{}", checked.report);
    }
}

/// GEN-15, GEN-16e: the same where a function or a struct states the
/// requirement, and over the entries of a pack and the fields of a
/// struct (GEN-10): `any` with one that holds and `each` with one that
/// does not are answered without the others.
#[test]
fn a_repeat_a_requirement_does_not_need_is_not_reported_where_it_begins() {
    let shared = concat!(
        "operator s<T>(x: T) -> i64\n",
        "impl const fn s<T>(x: T) -> i64 requires !s(T) => 1\n",
        "struct Two {\n    a: str\n    b: i64\n}\n",
        "struct Text {\n    a: str\n}\n",
        "const fn left<T>(x: T) -> i64 requires !s(T) || T == i64 => 1\n",
        "const fn right<T>(x: T) -> i64 requires T == i64 || !s(T) => 1\n",
        "struct Box<T> requires !s(T) || T == i64 {\n    x: T\n}\n",
        "const fn some<S>(x: S) -> i64 requires any T in field_types(S) { !s(T) || T == i64 } => 1\n",
        "const fn every<S>(x: S) -> i64 requires each T in field_types(S) { !s(T) && T == i64 } => 1\n",
        "const fn packed<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { !s(T) || T == i64 } => 1\n",
    );
    for (call, expected) in [
        ("left(1)", None),
        ("right(1)", None),
        ("Box(x: 1).x", None),
        ("some(Two(a: \"a\", b: 1))", None),
        ("packed(\"a\", 1)", None),
        (
            "every(Two(a: \"a\", b: 1))",
            Some("constraint/requires.unmet"),
        ),
        ("left(\"a\")", Some("constraint/requires.cycle")),
        ("right(\"a\")", Some("constraint/requires.cycle")),
        ("some(Text(a: \"a\"))", Some("constraint/requires.cycle")),
        ("packed(\"a\", \"b\")", Some("constraint/requires.cycle")),
    ] {
        let checked = module(&format!("{shared}const fn a() -> i64 => {call}\n"));
        let codes: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        let expected: Vec<&str> = expected.into_iter().collect();
        assert_eq!(codes, expected, "{call}\n{}", checked.report);
    }
}

/// GEN-16: a `!` over the test the repeat comes back to is not on the
/// way from the repeated candidate's `requires` to the repeat: `first`
/// requires `!second`, `second` requires `third`, and `third` requires
/// `second`. The repeat does not hold (#1073), so `third` and `second`
/// take no `i64`, `!second` holds, and `first(1)` is admitted.
#[test]
fn a_negation_before_the_cycle_does_not_reject() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "operator third<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires third(T) => \"second\"\n",
        "impl const fn third<T>(value: T) -> str requires second(T) => \"third\"\n",
        // Line 7.
        "const fn one() -> str => first(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: where a test of a requirement begun at a requirement comes
/// back to itself with a negation on the way, the program rejects at
/// the requirement that began the whole test, not at one tested on the
/// way.
#[test]
fn a_requirement_begun_at_a_requirement_rejects_there() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn probe<T>(value: T) -> str requires first(T) => \"probe\"\n",
        // Line 6.
        "const fn ask() -> str => probe(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:45 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: a declaration whose requirement cycles rejects once, at the
/// requirement, whatever calls of it: the cycle of `probe(1)` and the
/// one of `probe("x")` are reported at the one requirement, and neither
/// call reports `requires.unmet` beside it.
#[test]
fn a_cycling_requirement_rejects_once_across_its_calls() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn probe<T>(value: T) -> str requires first(T) => \"probe\"\n",
        // Line 6.
        "const fn ask_one() -> str => probe(1)\n",
        "const fn ask_two() -> str => probe(\"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:45 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: no repeat where the result asked for differs: the call asks
/// a `str` of `tag`, and the candidate's requirement asks a `bool`,
/// which the candidate does not give, so its `requires` is not tested
/// again and the negation holds. The call is clean.
#[test]
fn a_repeat_that_asks_another_result_is_no_repeat() {
    let checked = module(concat!(
        "operator tag<T, R>(value: T) -> R\n",
        "impl const fn tag(value: i64) -> str requires !(tag(i64) -> bool) => \"ok\"\n",
        // Line 3.
        "const fn demo() -> str => tag(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: each check finds its own cycle: two calls of one cycling
/// declaration in one body each report `requires.cycle` at the call,
/// and nothing beside it.
#[test]
fn each_self_negating_call_reports_its_own_cycle() {
    let checked = module(concat!(
        "operator self_op<T>(value: T) -> str\n",
        "impl const fn self_op<T>(value: T) -> str requires !self_op(T) => \"x\"\n",
        // Line 3.
        "const fn ask() -> str {\n",
        "    let one = self_op(1)\n",
        "    return self_op(2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 constraint/requires.cycle GEN-16",
            "m.hgl:6:12 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16: a declaration whose requirement cycles, called twice in one
/// body, reports the cycle once at the requirement, and neither call
/// reports `requires.unmet` beside it.
#[test]
fn two_calls_of_one_cycling_declaration_report_once() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn probe<T>(value: T) -> str requires first(T) => \"probe\"\n",
        // Line 6.
        "const fn ask() -> str {\n",
        "    let one = probe(1)\n",
        "    return probe(\"x\")\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:45 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: a struct application checks its `requires` for the written
/// type and for the constructor, and reports the one cycle once, at
/// the requirement.
#[test]
fn a_typed_struct_constructor_reports_the_cycle_once() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "struct Box<T> requires first(T) { x: T }\n",
        // Line 6.
        "const fn make() -> Box<i64> => Box<i64>(x: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:24 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-10: a repeat through a `field_types` view counts, and where that
/// flips a requirement tested on the way — `b(i64, i64)` holds with the
/// repeat left out and ties and fails with it counted — the program
/// rejects at each call written (`requires.cycle`), not with the call's
/// own verdict. The cycle of `second()` comes back to its own
/// requirement `b(i64, i64)` through `a`'s view; the one of `first()`
/// comes back to `a(R, R)` through `b`'s candidate.
#[test]
fn a_repeat_through_field_types_that_flips_a_way_requirement_rejects() {
    let checked = module(concat!(
        "struct R {\n",
        "    x: i64\n",
        "}\n",
        "operator a<A, B>(x: A, y: B) -> str\n",
        "operator b<A, B>(x: A, y: B) -> str\n",
        "impl const fn a<A>(x: A, y: R) -> str\n",
        "    requires each T in field_types(R) { b(T, T) -> str } => \"a2\"\n",
        "impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n",
        "impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n",
        "const fn second() -> str => b(1, 2)\n",
        "const fn first() -> str => a(R(x: 1), R(x: 2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:29 constraint/requires.cycle GEN-10",
            "m.hgl:12:28 constraint/requires.cycle GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10: with a second, unconditional `a` candidate the calls reject
/// as a tie today; under the ruling they still reject, and the report
/// becomes the cycle (`requires.cycle` at the call written).
#[test]
fn a_repeat_through_field_types_with_a_second_candidate_rejects() {
    let checked = module(concat!(
        "struct R {\n",
        "    x: i64\n",
        "}\n",
        "operator a<A, B>(x: A, y: B) -> str\n",
        "operator b<A, B>(x: A, y: B) -> str\n",
        "impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n",
        "impl const fn a<A>(x: A, y: R) -> str\n",
        "    requires each T in field_types(R) { b(T, T) -> str } => \"a2\"\n",
        "impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n",
        "impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n",
        "const fn second() -> str => b(1, 2)\n",
        "const fn first() -> str => a(R(x: 1), R(x: 2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:29 constraint/requires.cycle GEN-10",
            "m.hgl:13:28 constraint/requires.cycle GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16: a repeat through no view is left out, and where that flips a
/// requirement tested on the way — `a(R, R)` holds with the repeat of
/// `b` left out (`a1` alone) and ties and fails with it counted — the
/// program rejects at each call written (`requires.cycle`). The two
/// calls contradict each other without the rejection: each is accepted
/// because its test finds the other's requirement tied.
#[test]
fn a_repeat_through_no_view_that_flips_a_way_requirement_rejects() {
    let checked = module(concat!(
        "struct R {\n",
        "    x: i64\n",
        "}\n",
        "operator a<A, B>(x: A, y: B) -> str\n",
        "operator b<A, B>(x: A, y: B) -> str\n",
        "impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n",
        "impl const fn a<A>(x: A, y: R) -> str requires b(i64, i64) -> str => \"a2\"\n",
        "impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n",
        "impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n",
        "const fn first() -> str => a(R(x: 1), R(x: 2))\n",
        "const fn second() -> str => b(1, 2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:28 constraint/requires.cycle GEN-16",
            "m.hgl:12:29 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// `b(i64, i64)` has no answer: it holds with the repeat left out and ties
/// with it counted. `view` is the `requires` of `a2`, which makes the way
/// back go through no view (GEN-16f) or through `field_types` (GEN-10g).
/// `b` takes a `bool` with no repeat and takes no `str`.
fn untold_b(view: &str) -> String {
    format!(
        "struct R {{\n    x: i64\n}}\n\
         operator a<A, B>(x: A, y: B) -> str\n\
         operator b<A, B>(x: A, y: B) -> str\n\
         impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n\
         impl const fn a<A>(x: A, y: R) -> str requires {view} => \"a2\"\n\
         impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n\
         impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n\
         impl const fn b(x: bool, y: bool) -> str => \"b3\"\n"
    )
}

/// The two ways back to the repeat of [`untold_b`].
const UNTOLD_VIEWS: [&str; 2] = [
    "b(i64, i64) -> str",
    "each T in field_types(R) { b(T, T) -> str }",
];

/// The one code `text` is rejected with, or none where it is accepted.
/// A warning rejects nothing: a `g` that only tests `b` has
/// `requires.unused` (GEN-16i).
#[track_caller]
fn rejects_with(text: &str, expected: Option<&str>) {
    let checked = module(text);
    let codes: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .filter(|code| !code.starts_with("warning/"))
        .collect();
    let expected: Vec<&str> = expected.into_iter().collect();
    assert_eq!(codes, expected, "{text}\n{}", checked.report);
}

/// GEN-15b, GEN-16f, GEN-10g: a requirement that holds only with the repeat
/// left out rejects only where the `requires` needs it. An `||` with a
/// side that holds, and an `&&` with one that does not, are answered
/// without it, whichever side is written first.
#[test]
fn a_repeat_with_no_negation_rejects_only_where_the_answer_needs_it() {
    let cycle = Some("constraint/requires.cycle");
    let unmet = Some("constraint/requires.unmet");
    let untold = "b(i64, i64) -> str";
    for view in UNTOLD_VIEWS {
        for (side, joins, of_struct, of_int) in [
            ("A == R", "||", None, cycle),
            ("A == i64", "&&", unmet, cycle),
        ] {
            for (left, right) in [(untold, side), (side, untold)] {
                for (argument, expected) in [("R(x: 1)", of_struct), ("1", of_int)] {
                    let text = format!(
                        "{}const fn g<A>(x: A) -> str requires {left} {joins} {right} => \"g\"\n\
                         const fn called() -> str => g({argument})\n",
                        untold_b(view)
                    );
                    rejects_with(&text, expected);
                }
            }
        }
    }
}

/// GEN-15b.1: the same where a candidate states the condition. The
/// candidate has its answer, and so has a requirement that asks for it,
/// where its own `requires` is settled without the repeat.
#[test]
fn a_nested_requirement_settled_without_the_repeat_has_its_answer() {
    let cycle = Some("constraint/requires.cycle");
    let untold = "b(i64, i64) -> str";
    for view in UNTOLD_VIEWS {
        for (side, joins, of_int, of_text) in [
            ("T == i64", "||", [None; 2], [cycle; 2]),
            (
                "T == i64",
                "&&",
                [cycle; 2],
                [
                    Some("operator/operator.no_candidate"),
                    Some("constraint/requires.unmet"),
                ],
            ),
        ] {
            for (left, right) in [(untold, side), (side, untold)] {
                for (argument, expected) in [("1", of_int), ("\"a\"", of_text)] {
                    for (call, expected) in ["p", "asks"].into_iter().zip(expected) {
                        let text = format!(
                            "{}operator p<T>(x: T) -> str\n\
                             impl const fn p<T>(x: T) -> str requires {left} {joins} {right} => \"p\"\n\
                             const fn asks<T>(x: T) -> str requires p(T) -> str => p(x)\n\
                             const fn called() -> str => {call}({argument})\n",
                            untold_b(view)
                        );
                        rejects_with(&text, expected);
                    }
                }
            }
        }
    }
}

/// GEN-15b.2, GEN-10a: an `any` is an `||` of what it asks of each field
/// and an `each` an `&&`, so the order of the fields changes nothing.
#[test]
fn a_repeat_in_one_field_is_settled_by_another_in_either_order() {
    let cycle = Some("constraint/requires.cycle");
    let unmet = Some("constraint/requires.unmet");
    for view in UNTOLD_VIEWS {
        for (mode, other, expected) in [
            // `b(bool, bool)` holds and `b(str, str)` does not.
            ("any", "bool", None),
            ("any", "str", cycle),
            ("each", "bool", cycle),
            ("each", "str", unmet),
        ] {
            let value = if other == "bool" { "true" } else { "\"a\"" };
            for fields in [["p: i64", "q: OTHER"], ["q: OTHER", "p: i64"]] {
                let fields = fields.join("\n    ").replace("OTHER", other);
                let text = format!(
                    "{}struct Two {{\n    {fields}\n}}\n\
                     const fn g<S>(x: S) -> str\n    \
                     requires {mode} T in field_types(S) {{ b(T, T) -> str }} => \"g\"\n\
                     const fn called() -> str => g(Two(p: 1, q: {value}))\n",
                    untold_b(view)
                );
                rejects_with(&text, expected);
            }
        }
    }
}

/// GEN-15b, GEN-16f: a side that the first test never read, as the side
/// before it held with its repeat left out, can have no answer either.
/// Neither settles the other, and a third side settles both.
#[test]
fn two_requirements_with_no_answer_do_not_settle_each_other() {
    let second = untold_b(UNTOLD_VIEWS[0])
        .split_once("}\n")
        .expect("the struct comes first")
        .1
        .replace(" a<", " c<")
        .replace(" b<", " d<")
        .replace(" b(x", " d(x")
        .replace("requires b(", "requires d(")
        .replace("requires a(", "requires c(");
    for (left, right) in [("b", "d"), ("d", "b")] {
        let either = format!("({left}(i64, i64) -> str || {right}(i64, i64) -> str)");
        for (condition, expected) in [
            (either.clone(), Some("constraint/requires.cycle")),
            (format!("{either} || T == i64"), None),
            (
                format!("{either} && T == str"),
                Some("operator/operator.no_candidate"),
            ),
        ] {
            let text = format!(
                "{}{second}operator p<T>(x: T) -> str\n\
                 impl const fn p<T>(x: T) -> str requires {condition} => \"p\"\n\
                 const fn called() -> str => p(1)\n",
                untold_b(UNTOLD_VIEWS[0])
            );
            rejects_with(&text, expected);
        }
    }
}

/// GEN-15b, GEN-16f, GEN-10g: one whole test can meet a repeat at several
/// depths. `q` is settled without `b(i64, i64)`, and the `b(i64, i64)`
/// beside it is not, whichever is read first and however deep `q` stands.
#[test]
fn a_repeat_met_at_two_depths_rejects_in_either_order() {
    let [direct, through_fields] = UNTOLD_VIEWS.map(untold_b);
    // With `a2` alone it is `b(i64, i64)` itself that flips, and not the
    // `a(R, R)` it asks.
    let alone = through_fields.replace("impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n", "");
    assert_ne!(alone, through_fields);
    let untold = "b(i64, i64) -> str";
    for declarations in [direct, through_fields, alone] {
        for settled in ["q(T) -> str", "o(T) -> str"] {
            for (left, right) in [(settled, untold), (untold, settled)] {
                for (joins, expected) in [("&&", Some("constraint/requires.cycle")), ("||", None)] {
                    let text = format!(
                        "{declarations}operator o<T>(x: T) -> str\n\
                         operator p<T>(x: T) -> str\n\
                         operator q<T>(x: T) -> str\n\
                         impl const fn q<T>(x: T) -> str requires {untold} || T == i64 => \"q\"\n\
                         impl const fn o<T>(x: T) -> str requires q(T) -> str => \"o\"\n\
                         impl const fn p<T>(x: T) -> str requires {left} {joins} {right} => \"p\"\n\
                         const fn called() -> str => p(1)\n"
                    );
                    rejects_with(&text, expected);
                }
            }
        }
    }
}

/// GEN-16, GEN-10g: a requirement above the test that a repeat comes back
/// to is not on the way to it, also where another branch meets the repeat
/// nearer the start. `q` ties because `b(i64, i64)` holds, and no cycle
/// returns to `q`. Through no view `b(i64, i64)` does not hold, so `q` does.
#[test]
fn a_flip_above_one_meeting_of_a_repeat_is_no_cycle_of_another() {
    let beside = "b(i64, i64) -> str";
    let above = "!(q(T, T) -> str)";
    for (view, expected) in UNTOLD_VIEWS
        .into_iter()
        .zip([Some("operator/operator.no_candidate"), None])
    {
        let both = untold_b(view);
        let declarations = both
            .replace("impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n", "")
            .replace("impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n", "");
        assert_eq!(declarations.lines().count() + 2, both.lines().count());
        for (left, right) in [(above, beside), (beside, above)] {
            let text = format!(
                "{declarations}operator p<T>(x: T) -> str\n\
                 operator q<A, B>(x: A, y: B) -> str\n\
                 impl const fn q<B>(x: i64, y: B) -> str => \"q1\"\n\
                 impl const fn q<A>(x: A, y: i64) -> str requires {beside} => \"q2\"\n\
                 impl const fn p<T>(x: T) -> str requires {left} && {right} => \"p\"\n\
                 const fn called() -> str => p(1)\n"
            );
            rejects_with(&text, expected);
        }
    }
}

/// GEN-10: the other direction stays accepted: a repeat through the
/// view that counts flips nothing on the way. `show(n)` comes back to
/// itself through `show`'s `each` over the fields, which holds, and the
/// struct candidate takes the call; the nullable candidate's own repeat
/// has nothing tested on the way to it.
#[test]
fn a_repeat_that_flips_the_other_way_stays() {
    let checked = module(concat!(
        "struct Node {\n",
        "    value: i64\n",
        "    next: Node?\n",
        "}\n",
        "operator show<T>(value: T) -> str\n",
        "impl const fn show(value: i64) -> str => \"i\"\n",
        "impl const fn show<T>(value: T?) -> str requires show(T) -> str => \"n\"\n",
        "impl const fn show<S>(value: S) -> str\n",
        "    requires S in struct && each T in field_types(S) { show(T) -> str } => \"s\"\n",
        "const fn shown(n: Node) -> str => show(n)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// OPS-14, GEN-10g, TYPE-12. Supply the concrete struct candidate locally
/// until core ships it. Core's list candidate asks for Tree again.
#[test]
fn recursive_comparison_reads_the_atomic_field_as_a_list() {
    let comparison = r#"
impl const fn compare_<S>(lhs: S, rhs: S) -> CmpResult
    requires S in struct && each T in field_types(S) { compare_(T, T) -> CmpResult }
{
    for name in lhs {
        let outcome = getattr_(lhs, name) <=> getattr_(rhs, name)
        if outcome != .equivalent { return outcome }
    }
    return .equivalent
}
"#;
    let checked = module(&format!(
        "{comparison}
struct Tree {{
    value: i64
    children: atomic<list<Tree>> = []
}}
const fn declared<S>(tree: S) -> bool
    requires any T in field_types(S) {{ T == atomic<list<Tree>> }} => true
test compare_recursive_trees {{
    let lhs = Tree(value: 0, children: [Tree(value: 1)])
    let rhs = Tree(value: 0, children: [Tree(value: 2)])
    assert declared(lhs)
    assert (lhs <=> rhs) == .less
    assert lhs == lhs
    assert !(lhs == rhs)
    assert lhs < rhs
}}
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    // GEN-10g: a positive repeat cannot excuse a later field with no order
    // comparison. GEN-10e above still sees the declared atomic type.
    let rejected = module(&format!(
        "{comparison}
enum Color {{ red, blue }}
struct Tree {{
    children: atomic<list<Tree>> = []
    color: Color
}}
const fn compare_trees(lhs: Tree, rhs: Tree) -> CmpResult => lhs <=> rhs
"
    ));
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].code, "operator/operator.no_candidate");
}

/// GEN-10g, GEN-16d: a test call can reach the same value candidate
/// through two nullable fields. Its value-only lookup must still see
/// the struct candidate, and must still check the other field.
#[test]
fn a_mutual_field_repeat_from_a_test_call_holds() {
    let checked = module(concat!(
        "struct Link {\n    turn: Knot?\n    strand: str\n}\n",
        "struct Knot { loopback: Link? }\n",
        "operator weave<T>(v: T) -> i64\n",
        "impl const fn weave(v: str) -> i64 => 4\n",
        "impl const fn weave<U>(v: U?) -> i64 requires weave(U) -> i64 => 7\n",
        "impl const fn weave<S>(v: S) -> i64\n",
        "    requires S in struct && each F in field_types(S) { weave(F) -> i64 } => 19\n",
        "test woven { assert weave(Link(turn: Knot(loopback: null), strand: \"k\")) == 19 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a repeat left out that fails nothing on the way keeps its
/// verdict, and the report names the candidate left out and the
/// requirement that came back to it: `same` and `differ` are each
/// written from the other, and neither is declared for `P`. `same(P, P)`
/// rejects (`operator.no_candidate`), a requirement of it rejects
/// (`requires.unmet`), each with the note, and a second identical call
/// reports the note again. A generic function may test `!same(T, T)`
/// and take another candidate, so `pick(1)` is `"same"`, `differ(1, 2)`
/// holds, and `pick(P(x: 1))` is `"none"`, with no diagnostic.
#[test]
fn a_repeat_left_out_that_fails_nothing_on_the_way_stays() {
    let checked = module(concat!(
        "struct P {\n",
        "    x: i64\n",
        "}\n",
        "operator same<T>(l: T, r: T) -> bool\n",
        "operator differ<T>(l: T, r: T) -> bool\n",
        "impl const fn same<T>(l: T, r: T) -> bool requires differ(T, T) -> bool => !differ(l, r)\n",
        "impl const fn differ<T>(l: T, r: T) -> bool requires same(T, T) -> bool => !same(l, r)\n",
        "impl const fn same(l: i64, r: i64) -> bool => l == r\n",
        "operator pick<T>(value: T) -> str\n",
        "impl const fn pick<T>(value: T) -> str requires same(T, T) -> bool => \"same\"\n",
        "impl const fn pick<T>(value: T) -> str requires !same(T, T) => \"none\"\n",
        "const fn has_same<T>(value: T) -> bool requires same(T, T) -> bool => true\n",
        "const fn one() -> str => pick(1)\n",
        "const fn differ_one() -> bool => differ(1, 2)\n",
        "const fn picked() -> str => pick(P(x: 1))\n",
        "const fn direct() -> bool => same(P(x: 1), P(x: 1))\n",
        "const fn has_one() -> bool => has_same(P(x: 1))\n",
        "const fn again() -> bool => same(P(x: 1), P(x: 1))\n",
        "const fn differed() -> bool => differ(P(x: 1), P(x: 2))\n",
        "test answers {\n",
        "    assert pick(1) == \"same\"\n",
        "    assert differ(1, 2)\n",
        "    assert !differ(2, 2)\n",
        "    assert pick(P(x: 1)) == \"none\"\n",
        "}\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:17:30 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:18:31 constraint/requires.unmet GEN-3, GEN-16",
            "m.hgl:19:29 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:20:32 operator/operator.no_candidate GEN-5, GEN-16",
        ],
        "{}",
        checked.report
    );
    // GEN-16: "the report ... names that candidate and the requirement
    // that came back to it". The note of `direct()` and `again()` names
    // `same<T>`; the one of `has_one()` names it too; `differed()` names
    // `differ<T>`.
    assert!(
        checked.report.contains(
            "requirement cycle: `same<T>(l: T, r: T) -> bool` requires `differ(P, P)`, whose \
             candidate requires `same(P, P)`, the candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains(
            "requirement cycle: `differ<T>(l: T, r: T) -> bool` requires `same(P, P)`, whose \
             candidate requires `differ(P, P)`, the candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
}

/// GEN-16: a candidate whose requirement is its own, `show(list<T>)` in
/// `show<T>`'s `requires`, does not answer it: `show([1, 2])` rejects
/// (`operator.no_candidate`), and the report names the candidate left
/// out and the requirement that came back to it, which are one.
#[test]
fn a_candidate_that_asks_itself_is_named_left_out() {
    let checked = module(concat!(
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: list<T>) -> str requires show(list<T>) -> str => \"many\"\n",
        "const fn shown() -> str => show([1, 2])\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:28 operator/operator.no_candidate GEN-5, GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains(
            "requirement cycle: `show<T>(value: list<T>) -> str` requires `show(list<i64>)`, the \
             candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
}

/// GEN-16: three requirements in a cycle, `one` requiring `two`, `two`
/// requiring `three`, `three` requiring `one`: `two(1)` rejects
/// (`operator.no_candidate`), and the report names the candidate left
/// out, `two<T>`, and the three requirements from its `requires` back to
/// it, in order.
#[test]
fn a_three_step_cycle_names_each_requirement_in_order() {
    let checked = module(concat!(
        "operator one<T>(value: T) -> bool\n",
        "operator two<T>(value: T) -> bool\n",
        "operator three<T>(value: T) -> bool\n",
        "impl const fn one<T>(value: T) -> bool requires two(T) -> bool => true\n",
        "impl const fn two<T>(value: T) -> bool requires three(T) -> bool => true\n",
        "impl const fn three<T>(value: T) -> bool requires one(T) -> bool => true\n",
        // Line 7, m.hgl line 8 after the harness's `module m`.
        "const fn asked() -> bool => two(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:29 operator/operator.no_candidate GEN-5, GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains(
            "requirement cycle: `two<T>(value: T) -> bool` requires `three(i64)`, whose candidate \
             requires `one(i64)`, whose candidate requires `two(i64)`, the candidate being \
             tested; it is left out"
        ),
        "{}",
        checked.report
    );
}

/// GEN-16: a rejection whose test met no repeat gains no note, even in
/// a body right after one that did: the records a whole test leaves
/// behind name that test's cycle alone. `need_str(1)` tests a pure
/// equality, which begins no whole test, and its `requires.unmet` says
/// nothing of the `same(P, P)` cycle the earlier statement reports.
#[test]
fn a_plain_requires_after_a_cycle_does_not_carry_its_note() {
    let checked = module(concat!(
        "operator same<T>(l: T, r: T) -> bool\n",
        "impl const fn same<T>(l: T, r: T) -> bool requires differ(T, T) -> bool => true\n",
        "operator differ<T>(l: T, r: T) -> bool\n",
        "impl const fn differ<T>(l: T, r: T) -> bool requires same(T, T) -> bool => true\n",
        "struct P {\n",
        "    x: i64\n",
        "}\n",
        "const fn need_str<T>(v: T) -> bool requires T == str => true\n",
        "const fn both() -> bool {\n",
        "    let a = same(P(x: 1), P(x: 1))\n",
        "    return need_str(1)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:13 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:12:12 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    // The cycle is named once, in the first report; the second says
    // nothing of it.
    assert!(
        checked.report.contains(
            "requirement cycle: `same<T>(l: T, r: T) -> bool` requires `differ(P, P)`, whose \
             candidate requires `same(P, P)`, the candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
    assert_eq!(
        checked.report.matches("requirement cycle").count(),
        1,
        "{}",
        checked.report
    );
}

/// GEN-16 and EXPR-5: the flip check's runs are held to the construct's
/// reread allowance like the test they replay, and report nothing of
/// their own where they pass the bound: a call whose judging spent
/// about half its allowance rejects for the cycle alone, not for a
/// `reading.limit` its check's runs crossed. The nested comparison
/// tried as each candidate's parameter spends the allowance. Two wraps
/// spend it: since Core #199's OPS-12 defaults, a list `==` also tests
/// `!compare_(list, list)`, so each wrap reads more candidates than it
/// did, and four would cross the bound.
#[test]
fn a_flip_checked_call_that_spent_its_allowance_reports_the_cycle_alone() {
    let nested = (0..2).fold("true == false".to_string(), |held, _| {
        format!("[{held}] == [true]")
    });
    let text = format!(
        "struct R {{\n    x: i64\n}}\n\
         operator a<A, B>(x: A, y: B) -> str\n\
         operator b<A, B>(x: A, y: B) -> str\n\
         impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n\
         impl const fn a<A>(x: A, y: R) -> str requires b(i64, i64) -> str => \"a2\"\n\
         impl const fn b<B>(x: bool, y: B) -> str => \"b1\"\n\
         impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n\
         const fn first() -> str => a(R(x: 1), R(x: 2))\n\
         const fn second() -> str => b({nested}, 2)\n"
    );
    let checked = module(&text);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:28 constraint/requires.cycle GEN-16",
            "m.hgl:12:29 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16 and the requirement-answer cache: two candidates of one call
/// can state the same requirement, one plain and one under a negation.
/// The plain test's answer is not read under the negation: the negated
/// test descends again, so a repeat it meets on the way is seen with the
/// negation on the way, and the program rejects with `requires.cycle`
/// in either declaration order of the candidates. The negation is read
/// at the requirement site, so a zero-operand requirement (`branch()`,
/// whose operands alone say nothing) is covered too.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_negated_requirement_is_not_answered_by_an_unnegated_sibling() {
    for zero_operand in [false, true] {
        let (operator, plain, negated, branch, outer) = if zero_operand {
            (
                "operator branch() -> bool\n",
                "impl const fn middle(x: i64) -> bool requires branch() -> bool => true\n",
                "impl const fn middle(x: i64) -> bool requires !(branch() -> bool) => true\n",
                "impl const fn branch() -> bool requires middle(i64) -> bool => true\n",
                "const fn outer(x: i64) -> bool requires middle(i64) -> bool => true\n",
            )
        } else {
            (
                "operator branch<T>(x: T) -> bool\n",
                "impl const fn middle<T>(x: T) -> bool requires branch(T) -> bool => true\n",
                "impl const fn middle<T>(x: T) -> bool requires !(branch(T) -> bool) => true\n",
                "impl const fn branch<T>(x: T) -> bool requires middle(T) -> bool => true\n",
                "const fn outer<T>(x: T) -> bool requires middle(T) -> bool => true\n",
            )
        };
        for negated_first in [false, true] {
            let (first, second) = if negated_first {
                (negated, plain)
            } else {
                (plain, negated)
            };
            let checked = module(&format!(
                "operator middle<T>(x: T) -> bool\n\
                 {operator}\
                 {branch}\
                 {first}{second}\
                 {outer}\
                 test probe {{ assert outer(7) }}\n"
            ));
            let at = if zero_operand { "7:41" } else { "7:42" };
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:{at} constraint/requires.cycle GEN-16")],
                "zero operand: {zero_operand}, negated first: {negated_first}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-16 and GEN-15: a side the Boolean connectives never reach tests
/// nothing. `T == i64` settles `flip(1)`, and `T != i64` settles
/// `flip(i64)` under `flip("hi")`, so neither comes back to itself.
#[test]
fn a_short_circuited_requirement_tests_nothing() {
    let checked = module(concat!(
        "operator flip<T>(value: T) -> str\n",
        "impl const fn flip<T>(value: T) -> str requires T == i64 || !flip(T) => \"ok\"\n",
        "operator flip_other<T>(value: T) -> str\n",
        "impl const fn flip_other<T>(value: T) -> str requires T != i64 && !flip_other(i64) => \"no\"\n",
        // Line 4.
        "const fn use_it() -> str => flip(1)\n",
        "const fn use_other() -> str => flip_other(\"hi\")\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16 and GEN-6: a candidate whose option relation settles its
/// `requires` before the requirement is read tests nothing of it:
/// `compute(1)` takes the `mode == 0` candidate, and the `mode == 1`
/// candidate, whose `requires mode == 2 && !first(T)` does not hold
/// for it, never tests `!first(i64)`.
#[test]
fn an_option_guard_settles_before_the_requirement_is_tested() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "operator compute<T, const mode: i64 = 0>(value: T) -> str\n",
        "impl const fn compute<T, const mode: i64 = 0>(value: T) -> str requires mode == 0 => \"m0\"\n",
        "impl const fn compute<T, const mode: i64 = 1>(value: T) -> str\n",
        "    requires mode == 2 && !first(T) => \"m1\"\n",
        // Line 9.
        "const fn use_it() -> str => compute(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a call in a generic body whose candidate is selected for
/// each instance reports its cycle at the call, kept through the
/// instance trial, and nothing beside it.
#[test]
fn a_cycling_call_in_a_generic_body_reports_at_the_call() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn wrapper<T>(x: T) -> str requires T in {i64} => first(x)\n",
        // Line 6.
        "const fn use_it() -> str => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:57 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: an operator given where a function is expected is a call,
/// and its cycle reports at the operator reference, not inside its
/// `requires` and not with a mismatch beside it.
#[test]
fn a_cycling_operator_reference_reports_at_the_reference() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn apply(f: const fn(i64) -> str, v: i64) -> str => f(v)\n",
        // Line 6.
        "const fn use_it() -> str => apply(first, 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:35 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: a call's own test asks the output its written generic
/// values and its place say: `tag<i64, bool>(1)` asks a `bool`, and the
/// requirement `tag(i64)` asks the unbound `R`, so no repeat, and the
/// candidate's `!tag(i64)` is what it says.
#[test]
fn a_call_that_writes_its_result_is_no_repeat_of_the_unbound_requirement() {
    let checked = module(concat!(
        "operator tag<T, R>(value: T) -> R\n",
        "impl const fn tag(value: i64) -> bool => true\n",
        "impl const fn tag(value: i64) -> str requires !tag(i64) => \"s\"\n",
        // Line 4.
        "const fn use_it() -> bool => tag<i64, bool>(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a call's own test asks the output its written option says:
/// `window<i64, 1>(1)` asks a `list<i64, 1>`, and the requirement
/// `window(i64)` asks the default's, so no repeat.
#[test]
fn a_call_that_writes_an_option_is_no_repeat_of_the_defaulted_requirement() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 0>(value: T) -> list<T, size>\n",
        "impl const fn window<T>(value: T) -> list<T, 0> => []\n",
        "impl const fn window(value: i64) -> list<i64, 1> requires !window(i64) => [0]\n",
        // Line 4.
        "const fn use_it() -> list<i64, 1> => window<i64, 1>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:38 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-16: a call's own test supplies its operands in the operator's
/// parameter order, as a requirement does: `pair(b: 1, a: "x")` is
/// the test `pair(str, i64)`, which `!pair(T, U)` comes back to.
#[test]
fn a_call_with_out_of_order_named_arguments_is_the_requirement_it_names() {
    let checked = module(concat!(
        "operator pair<T, U>(a: T, b: U) -> str\n",
        "impl const fn pair<T, U>(a: T, b: U) -> str requires !pair(T, U) => \"p\"\n",
        // Line 3.
        "const fn use_it() -> str => pair(b: 1, a: \"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:29 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0].message.contains("`pair`"),
        "{}",
        checked.report
    );
}

/// GEN-16: a call of an operator whose result its place names is the
/// test the arrowed requirement states: `open_op(1)` asks a `str`, and
/// `!(open_op(T) -> str)` comes back to it.
#[test]
fn an_open_result_call_is_the_arrowed_requirement_it_asks() {
    let checked = module(concat!(
        "operator open_op<T, R>(value: T) -> R\n",
        "impl const fn open_op<T>(value: T) -> str requires !open_op(T) -> str => \"x\"\n",
        // Line 3.
        "const fn use_it() -> str => open_op(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:29 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16 and GEN-3: a requirement the condition's reading never came
/// to is answered without a test of its own: `f("hi")` fails at
/// `T == i64`, and `first(T)` reports nothing beside the
/// `requires.unmet`.
#[test]
fn a_short_circuited_requirement_is_answered_without_a_cycle() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn f<T>(x: T) -> str requires T == i64 && first(T) => \"f\"\n",
        // Line 6.
        "const fn use_it() -> str => f(\"hi\")\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:7:29 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-16: a cycling call selected for an instance reports the cycle
/// once, at the call, naming the requirement it tests: the instance
/// walk keeps the report the test emitted.
#[test]
fn a_cycling_call_in_an_instance_walk_reports_once() {
    let checked = module(concat!(
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: T) -> str requires !show(T) => \"show\"\n",
        "const fn wrapper<U>(x: U) -> str requires U in {i64} => show(x)\n",
        // Line 4.
        "const fn use_it() -> str => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:57 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0].message.contains("`show`"),
        "{}",
        checked.report
    );
}

/// GEN-16: a cycling call in a generic body read for an instance, in
/// a field loop over a two-field struct, reports the cycle once at the
/// call: the second pass takes the first's report, and no trial's
/// rollback is disturbed.
#[test]
fn a_cycling_call_in_a_field_loop_reports_once() {
    let checked = module(concat!(
        "struct Pair { a: i64\n    b: i64 }\n",
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: T) -> str requires !show(T) => \"show\"\n",
        "const fn wrapper<U>(p: Pair, x: U) -> str requires U in {i64} {\n",
        "    var out = \"\"\n",
        "    for k, v in p { out = show(x) }\n",
        "    return out\n",
        "}\n",
        // Line 9.
        "const fn use_it() -> str => wrapper(Pair(a: 1, b: 2), 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:27 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: an operator's own `requires`, checked for an omitted
/// inherited configuration default, is a test of its own, and reports
/// its cycle: `pick(false)` rejects at the requirement.
#[test]
fn an_operator_requires_checked_for_an_omitted_default_reports_its_cycle() {
    let checked = module(concat!(
        "operator make<T>() -> T\n",
        "impl const fn make<T>() -> T requires !make() -> T => make<T>()\n",
        "operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires make() -> T\n",
        "impl const fn pick<T>{fallback: T}(input: T) -> T => fallback\n",
        // Line 5.
        "const fn use_it() -> bool => pick(input: false)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:55 operator/operator.no_candidate GEN-5",
            "m.hgl:4:67 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
    // The cycle is the requirement's own test: the operator's `requires`
    // is checked for the omitted inherited default, and reports it.
    assert!(
        checked.findings[1].message.contains("`make`"),
        "{}",
        checked.report
    );
}

/// FMT-5 and GEN-16: `format("{}", v)` converts `v` as the call
/// `convert<str>(v)` does, and a requirement comes back to itself the
/// same way from either. With `derived` requiring `convert(Wrap<T>)`,
/// which `base` answers there, both select `derived`.
#[test]
fn a_conversion_formatted_selects_as_the_named_call() {
    let checked = module(concat!(
        "struct Wrap<T> { x: T }\n",
        "impl const fn convert<T>(x: T) -> str requires T in struct => \"base\"\n",
        "impl const fn convert<T>(x: Wrap<T>) -> str requires convert(Wrap<T>) -> str\n",
        "    => \"derived\"\n",
        "const fn named(v: Wrap<i64>) -> str => convert<str>(v)\n",
        "const fn formatted(v: Wrap<i64>) -> str => format(\"{}\", v)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked.program.module("m").expect("module m exists");
    let in_m = checked
        .program
        .modules
        .iter()
        .position(|each| std::ptr::eq(each, module))
        .expect("module m is among the program's");
    let derived = module
        .declarations
        .iter()
        .position(|declaration| {
            checked
                .program
                .source(declaration.at.file)
                .expect("analysed file has source text")
                .slice(declaration.span())
                .contains("derived")
        })
        .expect("the derived candidate is declared");
    for name in ["named", "formatted"] {
        let mut selected = Vec::new();
        hgl_analyser::hir::walk_statements(&body(&checked, name).statements, &mut |value| {
            if let ExprKind::Call {
                callee:
                    Callee::Candidate {
                        module,
                        declaration,
                        ..
                    },
                ..
            } = &value.kind
                && *module == in_m
            {
                selected.push(*declaration);
            }
        });
        assert_eq!(selected, [derived], "{name}");
    }
}

/// GEN-10 and GEN-16: a requirement that comes back to itself through
/// `field_types` holds there, and what answers a generic call's
/// requirement is the candidate a direct call selects. `spin(Row)`
/// requires `spin(Row)` under `each F in field_types(Row)`: the call and
/// `via`'s requirement both take the `Row` candidate, not `base`. A
/// requirement is the call it names (GEN-8): where the operator's default
/// gives `str`, `spin(Row)` and `spin(Row) -> str` are one, whichever
/// side writes the arrow. One that asks another result, `-> i64`, is
/// another requirement, which no candidate meets: both take `base`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_field_cycle_answers_as_the_direct_call_selects() {
    for (operator, inner, outer, selected) in [
        ("spin<T>", "spin(Row) -> str", "spin(T) -> str", "\"row\""),
        (
            "spin<T, const mode: i64 = 0>",
            "spin(Row)",
            "spin(T) -> str",
            "\"row\"",
        ),
        (
            "spin<T, const mode: i64 = 0>",
            "spin(Row) -> str",
            "spin(T)",
            "\"row\"",
        ),
        (
            "spin<T, const mode: i64 = 0>",
            "spin(Row) -> i64",
            "spin(T) -> str",
            "\"base\"",
        ),
    ] {
        let checked = module(&format!(
            "struct Row {{ item: i64 }}\n\
             operator {operator}(x: T) -> str\n\
             impl const fn spin<T>(x: T) -> str => \"base\"\n\
             impl const fn spin(x: Row) -> str\n    \
             requires each F in field_types(Row) {{ {inner} }} => \"row\"\n\
             const fn via<T>(x: T) -> str requires {outer} => spin(x)\n\
             const fn directly() -> str => spin(Row(item: 2))\n\
             const fn forwarded() -> str => via(Row(item: 2))\n"
        ));
        let case = format!("{operator}: {inner} / {outer}");
        assert_eq!(checked.summary(), NONE, "{case}\n{}", checked.report);
        let module = checked.program.module("m").expect("module m exists");
        let expected = module
            .declarations
            .iter()
            .position(|declaration| {
                declaration.kind != hgl_analyser::DeclarationKind::Operator
                    && checked
                        .program
                        .source(declaration.at.file)
                        .expect("analysed file has source text")
                        .slice(declaration.span())
                        .contains(selected)
            })
            .expect("the expected candidate is declared");
        let mut direct = Vec::new();
        let mut answered = Vec::new();
        for (name, found) in [("directly", &mut direct), ("forwarded", &mut answered)] {
            hgl_analyser::hir::walk_statements(&body(&checked, name).statements, &mut |value| {
                match &value.kind {
                    ExprKind::Call {
                        callee: Callee::Candidate { declaration, .. },
                        ..
                    } => found.push(*declaration),
                    ExprKind::Call {
                        callee: Callee::Function { requirements, .. },
                        ..
                    } => {
                        for answer in requirements {
                            if let Answer::Candidate { declaration, .. } = answer {
                                found.push(*declaration);
                            }
                        }
                    }
                    _ => {}
                }
            });
        }
        assert_eq!(
            (direct, answered),
            (vec![expected], vec![expected]),
            "{case}"
        );
    }
    // GEN-3 and GEN-5: without `base`, the `-> i64` the default does not
    // give leaves no candidate, called directly or through `via`.
    let checked = module(concat!(
        "struct Row { item: i64 }\n",
        "operator spin<T, const mode: i64 = 0>(x: T) -> str\n",
        "impl const fn spin(x: Row) -> str\n",
        "    requires each F in field_types(Row) { spin(Row) -> i64 } => \"row\"\n",
        "const fn via<T>(x: T) -> str requires spin(T) -> str => spin(x)\n",
        "const fn directly() -> str => spin(Row(item: 2))\n",
        "const fn forwarded() -> str => via(Row(item: 2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:31 operator/operator.no_candidate GEN-5",
            "m.hgl:8:32 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16d: omitted configuration is the same on both sides of a repeat.
#[test]
fn configured_instantiation_keeps_the_fallback() {
    let checked = module(
        "operator p<A, B>{const tag: i64 = 1}(a: A, b: B) -> i64\n\
         impl const fn p<A, B>{const tag: i64 = 1}(a: A, b: B) -> i64 => 1\n\
         impl const fn p<B>{const tag: i64 = 1}(a: i64, b: B) -> i64 requires p(i64, B) -> i64 => 2\n\
         instantiate p<i64, str>\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instantiated: Vec<_> = checked.modules()[0]
        .instantiation_requests
        .iter()
        .flat_map(|request| &request.requirements)
        .map(|one| answer(&checked, one))
        .collect();
    assert_eq!(instantiated, ["p(i64, A, B)"]);
}
