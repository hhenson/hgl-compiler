//! The analyser against `==` and `!=` with a nullable operand, and the
//! equality it records for each part of a value core's structural `==`
//! compares: core's OPS-2, with the language's TYPE-14 (#1748, #1749).
//! Each test cites the rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;
use hgl_analyser::PartEqualities;

use common::module;
use hgl_analyser::hir::Answer;
use hgl_analyser::{Detail, Program, Scalar, Type};

/// No lines.
const NONE: [&str; 0] = [];

/// OPS-2: "`==` and `!=` compare two values of one type ... Every other
/// pairing is a source rejection" (OPS-1), `operator.no_candidate`.
/// TYPE-14: a `T` is a value where a `T?` is expected. A `T?` beside a
/// value of an unrelated type, a tuple of another length or a nullable
/// of another payload is rejected; beside its `T`, a `T?`, `null`, a
/// number beside a number, or a tuple whose positions pair, it is not
/// (#1749).
#[test]
fn a_nullable_compared_with_an_unrelated_value_is_rejected() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "const fn unrelated(x: i64?, t: tuple<i64, i64>?, g: Grade?, s: str?) {\n",
        "    let text = x == \"a\"\n",
        "    let longer = t != (1, 2, 3)\n",
        "    let number = g == 3\n",
        "    let payloads = x != s\n",
        "}\n",
        "const fn related(x: i64?, y: f64?, t: tuple<i64, i64>?, g: Grade?) {\n",
        "    let same = x == 3\n",
        "    let absent = x != null\n",
        "    let widened = y == 2\n",
        "    let numbers = x == 2.0\n",
        "    let pair = t == (1, 2)\n",
        "    let grade = g == Grade(rank: 1)\n",
        "    let both = g != g\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:18 operator/operator.no_candidate OPS-2",
            "m.hgl:7:20 operator/operator.no_candidate OPS-2",
            "m.hgl:8:20 operator/operator.no_candidate OPS-2",
            "m.hgl:9:22 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2: "A field, a position, and a value is equal as `==` of its own
/// type has it, at every depth: by the candidate selected for that
/// type". Where core's structural `==` compares a tuple, and where a
/// `T?` is compared with a `T`, the program records what `==` selects
/// for each part's type: the program's `eq_` for `Grade`, core's for
/// `i64`, and the structural one again for a tuple within (#1748).
#[test]
fn the_equality_of_each_compared_part_is_recorded() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
        "const fn tuples(a: tuple<tuple<Grade, i64>, str>, b: tuple<tuple<Grade, i64>, str>) -> bool =>\n",
        "    a == b\n",
        "const fn nullable(a: Grade, b: Grade?) -> bool => b == a\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let program = &checked.program;
    let unit = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .unwrap();
    // `Grade`, as `nullable`'s `a` is of it.
    let nullable = program.modules[unit]
        .declarations
        .iter()
        .position(|declared| declared.name == "nullable")
        .unwrap();
    let Some(Detail::Callable(signature)) = program.modules[unit].details.get(nullable) else {
        panic!("`nullable` has no signature");
    };
    let grade = signature.parameters[0].ty.clone();
    let selected = |ty: &Type| -> Option<(String, bool)> {
        let Some(Answer::Candidate {
            module,
            declaration,
            ..
        }) = program.equality(ty, None)
        else {
            return None;
        };
        Some((
            program.modules[module].path.clone(),
            program.structural_equality() == Some((module, declaration)),
        ))
    };
    let eq = program.modules[unit]
        .declarations
        .iter()
        .position(|declared| declared.name == "eq_")
        .unwrap();
    assert!(matches!(
        program.equality(&grade, None),
        Some(Answer::Candidate { module, declaration, .. }) if (module, declaration) == (unit, eq)
    ));
    let i64 = Type::Scalar(Scalar::I64);
    assert_eq!(selected(&i64), Some((Program::CORE.to_string(), false)));
    let inner = Type::Tuple(vec![grade.clone(), i64]);
    assert_eq!(selected(&inner), Some((Program::CORE.to_string(), true)));
    assert_eq!(
        program.equality_parts(&Type::Tuple(vec![inner.clone(), Type::Scalar(Scalar::Str)])),
        [inner, Type::Scalar(Scalar::Str)]
    );
}

/// OPS-2, ERR-15: a nullable beside a result is judged with the result's
/// payload, as the comparison reads it. OPS-1, GEN-5: the rejection is
/// for a pair no candidate takes, and a candidate a program declares for
/// a `Grade` and a `str?` takes that pair. OPS-2, TYPE-14, EXPR-8: a
/// tuple of a type of its own is not fitted to another; a tuple written
/// out is judged by its positions (r22 review probes).
#[test]
fn a_nullable_pairing_reads_results_declared_candidates_and_written_tuples() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    label: str\n",
        "}\n",
        "impl const fn eq_(lhs: Grade, rhs: str?) -> bool => lhs.label == rhs\n",
        "const fn read(rhs: result<str, error>, lhs: i64?) -> bool => lhs == rhs\n",
        "const fn declared(lhs: Grade, rhs: str?) -> bool => lhs == rhs\n",
        "const fn typed(b: tuple<f64, str>, a: tuple<i64, str>?) -> bool => a == b\n",
        "const fn written(a: tuple<f64, str>?) -> bool => a == (1, \"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:66 operator/operator.no_candidate OPS-2",
            "m.hgl:8:70 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2, GEN-5: a part whose `==` selects no one candidate leaves the
/// structural `==` with no equality for it. The two crossed candidates
/// tie on two `Grade`s, so `==` of two `tuple<Grade, i64>` is rejected
/// where it is written, not compared by the C++ fields (r22 review probe).
#[test]
fn a_part_whose_equality_is_ambiguous_is_rejected() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "const fn both(a: tuple<Grade, i64>, b: tuple<Grade, i64>) -> bool => a == b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:7:72 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// OPS-1, OPS-12, GEN-5: a pair that is no values of one type is taken
/// by the candidates, as any call's is: `Grade == str?` selects the
/// program's `eq_` for the two and is its call, which the target writes.
/// `!=` of the two selects core's `ne_<L, R>`, which requires that
/// `eq_` (OPS-12). Two candidates that tie on the pair are reported as
/// any call's are (r22 round 2).
#[test]
fn a_mixed_nullable_pair_selects_a_candidate_as_a_call() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    label: str\n",
        "}\n",
        "impl const fn eq_(lhs: Grade, rhs: str?) -> bool => lhs.label == rhs\n",
        "const fn declared(lhs: Grade, rhs: str?) -> bool => lhs == rhs\n",
        "const fn complement(lhs: Grade, rhs: str?) -> bool => lhs != rhs\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(common::selected(&checked, "declared"), ["eq_(Grade, str?)"]);
    assert_eq!(common::selected(&checked, "complement"), ["ne_(L, R)"]);
    let tied = module(concat!(
        "struct Grade {\n",
        "    label: str\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: str?) -> bool => true\n",
        "const fn tied(lhs: Grade, rhs: str?) -> bool => lhs == rhs\n",
    ));
    assert_eq!(
        tied.summary(),
        ["m.hgl:7:53 operator/operator.ambiguous GEN-5"],
        "{}",
        tied.report
    );
}

/// OPS-1, GEN-5: the candidates take a mixed pair with its operands as
/// they are written. ERR-15: a result is taken whole where a candidate
/// takes one. EXPR-8: a tuple written out is read as the candidate's
/// parameter, `(1, true)` as a `tuple<f64, bool>` (r22 round 3).
#[test]
fn a_mixed_nullable_pair_reads_its_operands_as_the_candidate_takes_them() {
    let checked = module(concat!(
        "impl const fn eq_(lhs: result<i64, error>, rhs: str?) -> bool => rhs == \"ok\"\n",
        "impl const fn eq_(lhs: tuple<f64, bool>, rhs: str?) -> bool => lhs[1] && rhs == \"yes\"\n",
        "const fn whole(lhs: result<i64, error>, rhs: str?) -> bool => lhs == rhs\n",
        "const fn fitted(rhs: str?) -> bool => (1, true) == rhs\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        common::selected(&checked, "whole"),
        ["eq_(result<i64, error>, str?)"]
    );
    assert_eq!(
        common::selected(&checked, "fitted"),
        ["eq_(tuple<f64, bool>, str?)"]
    );
}

/// ERR-15, ERR-5: a pair the candidates take is classified without its
/// result's payload being read, so a result whose failure the function
/// cannot raise is taken whole by `eq_(result<i64, str>, str?)` with no
/// `result.propagation_type`. Beside an `i64?` the payload is read, as
/// `==` of the two compares it, and that read is reported (r22 round 4).
#[test]
fn a_result_taken_whole_reads_no_payload() {
    let checked = module(concat!(
        "impl const fn eq_(lhs: result<i64, str>, rhs: str?) -> bool => rhs == \"ok\"\n",
        "const fn whole(lhs: result<i64, str>, rhs: str?) -> bool => lhs == rhs\n",
        "const fn payload(lhs: result<i64, str>, rhs: i64?) -> bool => lhs == rhs\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:63 type/result.propagation_type ERR-5"],
        "{}",
        checked.report
    );
    assert_eq!(
        common::selected(&checked, "whole"),
        ["eq_(result<i64, str>, str?)"]
    );
}

/// OPS-2, OPS-12, GEN-5: `!=` selects core's `ne_<T>`, whose `eq_(T, T)`
/// is answered by the structural `==`: a part whose `==` selects no one
/// candidate is reported at the `!=` as at an `==` (r22 round 2).
#[test]
fn a_part_reached_through_the_complement_is_checked() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "const fn both(a: tuple<Grade, i64>, b: tuple<Grade, i64>) -> bool => a != b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:7:72 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2, TYPE-14, EXPR-8: a position of a tuple written out is judged
/// by its own entry. `typed`, a `tuple<f64, str>` already, is no value
/// of `tuple<i64, str>`, so it does not pair with the first position of
/// `held` though the tuple around it is written out (r22 round 2).
#[test]
fn a_typed_tuple_inside_a_written_one_is_not_fitted() {
    let checked = module(concat!(
        "const fn typed(typed: tuple<f64, str>, held: tuple<tuple<i64, str>, i64>?) -> bool =>\n",
        "    held != (typed, 1)\n",
        "const fn written(held: tuple<tuple<f64, str>, i64>?) -> bool => held != ((1, \"x\"), 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:10 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
}

/// TYPE-14, TST-1: a test of presence compares no payloads, so it asks
/// for no instance of the equality a test view records for the payload's
/// type (r22 round 2).
#[test]
fn a_test_against_null_asks_for_no_part_equality() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    label: str\n",
        "    rank: i64\n",
        "}\n",
        "operator rank_key<T>(value: T) -> i64\n",
        "impl const fn rank_key<T>(value: T) -> i64 => 0\n",
        "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => rank_key(lhs) == rank_key(rhs)\n",
        "test keyed {\n",
        "    impl const fn rank_key(value: Grade) -> i64 => value.rank\n",
        "    let a: Grade? = Grade(label: \"a\", rank: 1)\n",
        "    assert a != Grade(label: \"a\", rank: 2)\n",
        "}\n",
        "test absent {\n",
        "    let g: Grade? = null\n",
        "    assert g == null\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let limits = hgl_analyser::CallableLimits {
        size: 200_000,
        total: 2_000_000,
        depth: 512,
        growth: 64,
    };
    let made = hgl_analyser::monomorphise(
        &checked.program,
        limits,
        &mut hgl_diagnostics::Diagnostics::new(),
    );
    let lines: Vec<usize> = made
        .roots()
        .iter()
        .map(|(at, _)| checked.sources.file(at.file).line_col(at.span.start).line as usize)
        .collect();
    assert!(lines.contains(&12), "{lines:?}");
    assert!(!lines.contains(&16), "{lines:?}");
}

/// GEN-7, GEN-16: in a generic body, a part of a type that names a
/// generic parameter has the equality its declaration's `requires`
/// states; what answers it is judged where the instance is read. OPS-2,
/// GEN-5: a structural `==` that answers a requirement at a call has an
/// equality for each part, judged at that call: `same(a, b)` of two
/// tuples whose `Grade` ties is rejected there (r6 2, 3).
#[test]
fn a_generic_part_is_judged_where_its_types_are_known() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        // OPS-14: keep the tuple on the structural equality path even
        // when T has an order. A nullable part has no compare_.
        "const fn both<T>(x: T, y: T, n: i64? = null) -> bool requires eq_(T, T) -> bool => (x, n) == (y, n)\n",
        "const fn held<T>(x: T, y: T?) -> bool requires eq_(T, T) -> bool => x == y\n",
        "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn used(a: Grade, b: Grade) -> bool => both(a, b) && held(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
    let tied = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn both(a: tuple<Grade, i64>, b: tuple<Grade, i64>) -> bool => same(a, b)\n",
    ));
    assert_eq!(
        tied.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:8:70 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        tied.report
    );
}

/// OPS-12, GEN-5, ERR-15: a candidate a program declares for the pair
/// whole is selected before the payloads are compared: a result beside
/// an `i64?` is taken whole, with no read of its payload. EXPR-5,
/// TYPE-7, TYPE-14: an operand that takes its type from its place is
/// read as that candidate's parameter, reporting nothing (r6 5, 6).
#[test]
fn a_declared_whole_pair_is_selected_with_its_operands_in_place() {
    let checked = module(concat!(
        "enum Tone { dark, light }\n",
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_(lhs: result<i64, str>, rhs: i64?) -> bool => true\n",
        "impl const fn eq_(lhs: tuple<i64?, bool>, rhs: str?) -> bool => lhs[1]\n",
        "impl const fn eq_(lhs: Tone, rhs: str?) -> bool => rhs == \"dark\"\n",
        "impl const fn eq_(lhs: Grade?, rhs: Grade?) -> bool => false\n",
        "const fn whole(lhs: result<i64, str>, rhs: i64?) -> bool => lhs == rhs\n",
        "const fn pair(rhs: str?) -> bool => (null, true) == rhs\n",
        "const fn tone(rhs: str?) -> bool => .dark == rhs\n",
        "const fn grades(a: Grade?, b: Grade?) -> bool => a == b\n",
        "const fn absent(a: Grade?) -> bool => a == null\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (function, selected) in [
        ("whole", "eq_(result<i64, str>, i64?)"),
        ("pair", "eq_(tuple<i64?, bool>, str?)"),
        ("tone", "eq_(Tone, str?)"),
        ("grades", "eq_(Grade?, Grade?)"),
    ] {
        assert_eq!(
            common::selected(&checked, function),
            [selected],
            "{function}"
        );
    }
    assert_eq!(common::selected(&checked, "absent"), NONE);
}

/// OPS-2, ERR-15: a result whose payload is itself a result is no value
/// of `i64?`. EXPR-5, EXPR-8: a tuple written out pairs where its
/// entries read as the other's positions: `(y, "a")` with `y` an `f64`,
/// and `(1.5, "a")`, are no `tuple<i64, str>`, and `(1, "a")` is a
/// `tuple<f64, str>` (r6 7, 8).
#[test]
fn a_nested_result_and_an_unfitting_tuple_are_rejected() {
    let checked = module(concat!(
        "const fn nested(y: result<result<str, error>, error>, x: i64?) -> bool => x == y\n",
        "const fn typed(y: f64, x: tuple<i64, str>?) -> bool => x == (y, \"a\")\n",
        "const fn fraction(x: tuple<i64, str>?) -> bool => x != (1.5, \"a\")\n",
        "const fn widened(x: tuple<f64, str>?) -> bool => x == (1, \"a\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:77 operator/operator.no_candidate OPS-2",
            "m.hgl:3:58 operator/operator.no_candidate OPS-2",
            "m.hgl:4:53 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2: each type is looked at once however many parts hold it. With
/// `S0` holding an integer and each `Si` two `list<S(i-1)>` fields, a
/// walk of every path is exponential in the depth; this one ends (r6 11).
#[test]
fn a_type_held_in_many_places_is_judged_once() {
    let mut text = String::from("struct S0 {\n    v: i64\n}\n");
    for level in 1..=24 {
        let below = level - 1;
        text.push_str(&format!(
            "struct S{level} {{\n    a: list<S{below}>\n    b: list<S{below}>\n}}\n"
        ));
    }
    text.push_str("const fn same(x: S24, y: S24) -> bool => (x, 1) == (y, 1)\n");
    let checked = module(&text);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// OPS-2, GEN-13: a comparison of a type 64 structs deep, whose parts are
/// 128 types, leaves the answer for `S0` that a comparison of it alone has,
/// whichever is declared first (#1767).
#[test]
fn a_deep_comparison_leaves_a_shallow_one_its_answer() {
    let mut types = String::from("struct S0 {\n    v: i64\n}\n");
    for level in 1..=64 {
        let below = level - 1;
        types.push_str(&format!(
            "struct S{level} {{\n    a: S{below}\n    b: list<S{below}>\n}}\n"
        ));
    }
    for order in [[64, 0], [0, 64]] {
        let mut text = types.clone();
        for level in order {
            text.push_str(&format!(
                "const fn same{level}(x: S{level}, y: S{level}) -> bool => (x, 1) == (y, 1)\n"
            ));
        }
        let checked = module(&text);
        assert_eq!(checked.summary(), NONE, "{order:?}: {}", checked.report);
    }
}

/// GEN-5, EXPR-19: `a != b` of two `Grade?` is the call of `ne_`, and
/// the two candidates that tie on the pair are reported as for the named
/// call, not passed over for the payloads' comparison. TYPE-14: `a !=
/// null` stays a test of presence (r18 1).
#[test]
fn a_tie_on_a_whole_nullable_pair_is_reported() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn ne_<T>(lhs: T, rhs: Grade?) -> bool => true\n",
        "impl const fn ne_<T>(lhs: T?, rhs: T?) -> bool => false\n",
        "const fn differ(a: Grade?, b: Grade?) -> bool => a != b\n",
        "const fn present(a: Grade?) -> bool => a != null\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:52 operator/operator.ambiguous GEN-5"],
        "{}",
        checked.report
    );
}

/// OPS-2, GEN-16: a declared equality whose requirement a structural
/// `==` answers reaches that `==`'s parts: `Box<tuple<Grade, i64>>`'s
/// `eq_` requires `tuple<Grade, i64>`'s, whose crossed `Grade` has no
/// one candidate, inside a tuple as on its own. GEN-7: a call settled
/// in a graph's instance is judged as one read with its types (r18 3, 4).
#[test]
fn a_part_reached_through_a_declared_requirement_is_judged() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "struct Box<T> {\n",
        "    value: T\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool requires eq_(T, T) -> bool => lhs.value == rhs.value\n",
        "const fn whole(a: Box<tuple<Grade, i64>>) -> bool => a == a\n",
        "const fn inside(a: Box<tuple<Grade, i64>>) -> bool => (a, 1) == (a, 1)\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let chosen = if predicate(input) { (Grade(rank: 1), 1) }\n",
        "    return same(chosen, chosen)\n",
        "}\n",
        "fn admitted() -> bool => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:11:56 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:62 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:21:26 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2, GEN-16, EXPR-19: a declared candidate that takes two
/// `Box<T>?` whole is selected by `==` as by its name, with what its
/// call reports: its requirement `eq_(T, T)`, answered by the
/// structural `==` of `tuple<Grade, i64>`, whose crossed `Grade` has no
/// one candidate. The comparison does not fall back to the payloads,
/// whose `dict<T, i64>` compares `i64` values (r23 2).
#[test]
fn a_selected_whole_pair_keeps_its_requirement_report() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => false\n",
        "struct Box<T> {\n",
        "    value: dict<T, i64>\n",
        "}\n",
        "impl const fn eq_<T>(a: Box<T>?, b: Box<T>?) -> bool requires eq_(T, T) -> bool => false\n",
        "const fn named(a: Box<tuple<Grade, i64>>?, b: Box<tuple<Grade, i64>>?) -> bool => eq_(a, b)\n",
        "const fn symbol(a: Box<tuple<Grade, i64>>?, b: Box<tuple<Grade, i64>>?) -> bool => a == b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:11:83 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:86 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-10, EXPR-19, TYPE-14: a declared candidate that takes two
/// `Grade?` whole is selected by `==` and `!=` with options as by its
/// name: a const generic option, which is no value argument, and a
/// value option `i64?` read as its `i64` parameter. Only the two
/// operands are judged for being taken whole (r23 Sol 2).
#[test]
fn a_whole_pair_with_options_is_selected_by_its_symbol() {
    let configured = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<const flavor: i64>(a: Grade?, b: Grade?) -> bool => flavor == 1\n",
        "impl const fn ne_<const flavor: i64>(a: Grade?, b: Grade?) -> bool => flavor != 1\n",
        "const fn named(a: Grade?, b: Grade?) -> bool => eq_{flavor: 1}(a, b)\n",
        "const fn symbol(a: Grade?, b: Grade?) -> bool => a =={flavor: 1} b\n",
        "const fn nnamed(a: Grade?, b: Grade?) -> bool => ne_{flavor: 1}(a, b)\n",
        "const fn nsymbol(a: Grade?, b: Grade?) -> bool => a !={flavor: 1} b\n",
    ));
    let scaled = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_(a: Grade?, b: Grade?, scale: i64 = 1) -> bool => scale == 2\n",
        "impl const fn ne_(a: Grade?, b: Grade?, scale: i64 = 1) -> bool => scale != 2\n",
        "const fn named(a: Grade?, b: Grade?, s: i64?) -> bool => eq_(a, b, scale: s)\n",
        "const fn symbol(a: Grade?, b: Grade?, s: i64?) -> bool => a =={scale: s} b\n",
        "const fn nnamed(a: Grade?, b: Grade?, s: i64?) -> bool => ne_(a, b, scale: s)\n",
        "const fn nsymbol(a: Grade?, b: Grade?, s: i64?) -> bool => a !={scale: s} b\n",
    ));
    for checked in [&configured, &scaled] {
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        for (written, named) in [("symbol", "named"), ("nsymbol", "nnamed")] {
            let selected = common::selected(checked, named);
            assert_eq!(selected.len(), 1, "{named}: {selected:?}");
            assert_eq!(common::selected(checked, written), selected, "{written}");
        }
    }
}

/// OPS-2, GEN-5, GEN-16: a function given as a callback is specialized
/// where its types are known, and a structural `==` it reaches there has
/// an equality for each part, as at a direct call. `same`, whose
/// requirement the structural `==` of `tuple<Grade, i64>` answers, and
/// the bare `eq_` and `!=`'s `ne_`, which select it or are answered by
/// it, are rejected at the reference, whether the receiver's function
/// type is written or generic: the crossed `Grade` has no one candidate
/// (#1773).
#[test]
fn a_callback_reaching_a_part_with_no_equality_is_rejected() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n",
        "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n",
        "const fn apply(f: const fn(tuple<Grade, i64>, tuple<Grade, i64>) -> bool, a: tuple<Grade, i64>) -> bool => f(a, a)\n",
        "const fn outer<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n",
        "const fn by_same(x: tuple<Grade, i64>) -> bool => apply(same, x)\n",
        "const fn by_eq(x: tuple<Grade, i64>) -> bool => apply(eq_, x)\n",
        "const fn by_ne(x: tuple<Grade, i64>) -> bool => apply(ne_, x)\n",
        "const fn generic_same(x: tuple<Grade, i64>) -> bool => outer(same, x)\n",
        "const fn generic_eq(x: tuple<Grade, i64>) -> bool => outer(eq_, x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:10:57 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:11:55 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:55 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:13:62 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:14:60 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2, GEN-16: the same callbacks are accepted where each part has
/// one equality: core's alone, or `Grade`'s declared `eq_`, which a
/// declared `Box` equality's requirement reaches as well (#1773).
#[test]
fn a_callback_reaching_parts_with_one_equality_is_accepted() {
    let tail = concat!(
        "struct Box<T> {\n",
        "    value: T\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool requires eq_(T, T) -> bool => lhs.value == rhs.value\n",
        "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n",
        "const fn apply(f: const fn(tuple<Grade, i64>, tuple<Grade, i64>) -> bool, a: tuple<Grade, i64>) -> bool => f(a, a)\n",
        "const fn outer<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n",
        "const fn by_same(x: tuple<Grade, i64>) -> bool => apply(same, x)\n",
        "const fn by_eq(x: tuple<Grade, i64>) -> bool => apply(eq_, x)\n",
        "const fn by_ne(x: tuple<Grade, i64>) -> bool => apply(ne_, x)\n",
        "const fn generic_same(x: tuple<Grade, i64>) -> bool => outer(same, x)\n",
        "const fn boxed(x: Box<tuple<Grade, i64>>) -> bool => outer(eq_, x)\n",
    );
    let grade = "struct Grade {\n    rank: i64\n}\n";
    let declared = "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n";
    for source in [format!("{grade}{tail}"), format!("{grade}{declared}{tail}")] {
        let checked = module(&source);
        assert_eq!(checked.summary(), NONE, "{source}\n{}", checked.report);
    }
}

/// The `Grade` of the callback tests, with crossed `eq_` candidates
/// where `crossed` and its own `eq_` by rank otherwise, and `same`.
fn callback_grade(crossed: bool) -> &'static str {
    if crossed {
        concat!(
            "struct Grade {\n",
            "    rank: i64\n",
            "}\n",
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
            "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n",
            "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n",
        )
    } else {
        concat!(
            "struct Grade {\n",
            "    rank: i64\n",
            "}\n",
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
            "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n",
        )
    }
}

/// GEN-5, OPS-2: candidates rank on their callbacks' types; a part the
/// callback's structural `==` cannot compare does not drop a candidate.
/// `pick`'s exact `i64` candidate, whose callback compares two
/// `tuple<Grade, Grade>`, is selected over the `i64?` one, and with the
/// crossed `Grade` the part is reported at its callback, for `same`,
/// `eq_` and `ne_` alike (#1773, Sol r1).
#[test]
fn a_callback_part_does_not_rank_the_enclosing_candidates() {
    let pick = concat!(
        "operator pick<X, Y>(f: const fn(X, X) -> bool, x: Y) -> i64\n",
        "impl const fn pick(f: const fn(tuple<Grade, Grade>, tuple<Grade, Grade>) -> bool, x: i64) -> i64 => 1\n",
        "impl const fn pick(f: const fn(i64, i64) -> bool, x: i64?) -> i64 => 2\n",
        "const fn by_eq(x: i64) -> i64 => pick(eq_, x)\n",
        "const fn by_same(x: i64) -> i64 => pick(same, x)\n",
        "const fn by_ne(x: i64) -> i64 => pick(ne_, x)\n",
    );
    let crossed = module(&format!("{}{pick}", callback_grade(true)));
    assert_eq!(
        crossed.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:11:39 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:41 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:13:39 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        crossed.report
    );
    let declared = module(&format!("{}{pick}", callback_grade(false)));
    assert_eq!(declared.summary(), NONE, "{}", declared.report);
    for function in ["by_eq", "by_same", "by_ne"] {
        assert_eq!(
            common::selected(&declared, function),
            ["pick(const fn(tuple<Grade, Grade>, tuple<Grade, Grade>) -> bool, i64)"],
            "{function}"
        );
    }
}

/// GEN-10, GEN-16: a callback with a type pack still answers its
/// requirement over a scalar generic, `eq_(U, U)`, and that structural
/// `==`'s parts are checked; with one `Grade` equality it is accepted
/// (#1773, Sol r1). One over the pack's members is checked too (#1779).
#[test]
fn a_callback_with_a_type_pack_checks_its_scalar_requirement() {
    let splat = concat!(
        "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool => a == b\n",
        "const fn apply(f: const fn(tuple<Grade, Grade>, tuple<Grade, Grade>, tuple<i64, i64>) -> bool, a: tuple<Grade, Grade>) -> bool => f(a, a, (1, 2))\n",
        "const fn use_it(x: tuple<Grade, Grade>) -> bool => apply(splat, x)\n",
    );
    let crossed = module(&format!("{}{splat}", callback_grade(true)));
    assert_eq!(
        crossed.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:10:58 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        crossed.report
    );
    let declared = module(&format!("{}{splat}", callback_grade(false)));
    assert_eq!(declared.summary(), NONE, "{}", declared.report);
}

/// FN-17, GEN-3, FN-4: a callback whose type does not fit the template,
/// a temporal one where a `const fn` is expected, or one whose
/// `requires` does not hold, is reported for that alone: its parts are
/// not checked beside it (#1773, Sol r1).
#[test]
fn a_rejected_callback_reports_no_part_beside_its_rejection() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const fn bad<U>(a: U, b: U) -> i64 requires eq_(U, U) -> bool => 1\n",
            "const fn bounded<U>(a: U, b: U) -> bool requires U == i64 && eq_(U, U) -> bool => true\n",
            "fn temporal<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => true\n",
            "const fn apply(f: const fn(tuple<Grade, i64>, tuple<Grade, i64>) -> bool, a: tuple<Grade, i64>) -> bool => f(a, a)\n",
            "const fn t1(x: tuple<Grade, i64>) -> bool => apply(bad, x)\n",
            "const fn t2(x: tuple<Grade, i64>) -> bool => apply(bounded, x)\n",
            "const fn t3(x: tuple<Grade, i64>) -> bool => apply(temporal, x)\n",
        ),
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:12:52 type/type.mismatch FN-17",
            "m.hgl:13:52 constraint/requires.unmet GEN-3",
            "m.hgl:14:52 type/type.mismatch FN-17",
        ],
        "{}",
        checked.report
    );
}

/// OPS-2, GEN-16: a part reached by two requirements, `eq_(U, U)` and a
/// `judge(U, U)` whose candidate requires it again, is reported once at
/// the callback, and once at a direct call (#1773, Sol r1).
#[test]
fn a_part_reached_by_two_requirements_is_reported_once() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "operator judge<T>(a: T, b: T) -> bool\n",
            "impl const fn judge<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
            "const fn both<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool && judge(U, U) -> bool => a == b\n",
            "const fn apply(f: const fn(tuple<Grade, i64>, tuple<Grade, i64>) -> bool, a: tuple<Grade, i64>) -> bool => f(a, a)\n",
            "const fn callback(x: tuple<Grade, i64>) -> bool => apply(both, x)\n",
            "const fn direct(x: tuple<Grade, i64>) -> bool => both(x, x)\n",
        ),
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:12:58 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:13:50 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// FN-17, GEN-5, OPS-2: a callback a candidate's reflected template
/// infers on trial is kept for the selected candidate, and its parts are
/// checked there: `same` and `eq_` given to `reflect` over two
/// `tuple<Grade, i64>` report the crossed `Grade`; with one `Grade`
/// equality they are accepted (#1773, Sol r2).
#[test]
fn a_kept_reflected_callback_is_checked_once_selected() {
    let reflect = concat!(
        "operator reflect<...Ps, ...As>(f: const fn(...{Ps}) -> bool, args: ...{As for f}) -> bool\n",
        "impl const fn reflect<...Ps, ...As>(f: const fn(...{Ps}) -> bool, args: ...{As for f}) -> bool\n",
        "    requires each k in arg_keys(As) { As[k] in {Ps[k]} } => true\n",
        "const fn by_same(x: tuple<Grade, i64>) -> bool => reflect(same, x, x)\n",
        "const fn by_eq(x: tuple<Grade, i64>) -> bool => reflect(eq_, x, x)\n",
    );
    let crossed = module(&format!("{}{reflect}", callback_grade(true)));
    assert_eq!(
        crossed.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:11:59 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:57 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        crossed.report
    );
    let declared = module(&format!("{}{reflect}", callback_grade(false)));
    assert_eq!(declared.summary(), NONE, "{}", declared.report);
}

/// OPS-2, GEN-16: two requirements that compare two types holding the
/// same crossed `Grade`, `eq_(A, A)` with `tuple<Grade, i64>` and
/// `eq_(B, B)` with `tuple<Grade, Grade>`, report it once at a callback
/// and once at a direct call (#1773, Sol r2).
#[test]
fn a_part_two_compared_types_hold_is_reported_once() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const fn both<A, B>(a: A, b: B) -> bool requires eq_(A, A) -> bool && eq_(B, B) -> bool => true\n",
            "const fn apply(f: const fn(tuple<Grade, i64>, tuple<Grade, Grade>) -> bool, a: tuple<Grade, i64>, b: tuple<Grade, Grade>) -> bool => f(a, b)\n",
            "const fn callback(a: tuple<Grade, i64>, b: tuple<Grade, Grade>) -> bool => apply(both, a, b)\n",
            "const fn direct(a: tuple<Grade, i64>, b: tuple<Grade, Grade>) -> bool => both(a, b)\n",
        ),
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:10:82 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:11:74 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, FN-17, OPS-2: a callback whose template leaves its result
/// open, `R`, has its `requires` tested before its parts, kept by a
/// reflected receiver's candidate or read by a plain function: `bounded`
/// reports `requires.unmet` alone, as with a written `bool` result, and
/// `same`, whose `requires` holds, its crossed `Grade` (#1773, Astra).
#[test]
fn an_open_result_callback_tests_its_requires_before_its_parts() {
    let receivers = concat!(
        "const fn bounded<U>(a: U, b: U) -> bool requires U == i64 && eq_(U, U) -> bool => true\n",
        "operator reflect<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> bool\n",
        "impl const fn reflect<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> bool\n",
        "    requires each k in arg_keys(As) { As[k] in {Ps[k]} } => true\n",
        "const fn plain<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> bool => true\n",
    );
    let checked = module(&format!(
        "{}{receivers}{}",
        callback_grade(true),
        concat!(
            "const fn kept(x: tuple<Grade, i64>) -> bool => reflect(bounded, x, x)\n",
            "const fn read(x: tuple<Grade, i64>) -> bool => plain(bounded, x, x)\n",
            "const fn kept_same(x: tuple<Grade, i64>) -> bool => reflect(same, x, x)\n",
            "const fn read_same(x: tuple<Grade, i64>) -> bool => plain(same, x, x)\n",
        ),
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:13:56 constraint/requires.unmet GEN-3",
            "m.hgl:14:54 constraint/requires.unmet GEN-3",
            "m.hgl:15:61 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:16:59 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
    let declared = module(&format!(
        "{}{receivers}{}",
        callback_grade(false),
        concat!(
            "const fn kept_same(x: tuple<Grade, i64>) -> bool => reflect(same, x, x)\n",
            "const fn read_same(x: tuple<Grade, i64>) -> bool => plain(same, x, x)\n",
        ),
    ));
    assert_eq!(declared.judged(), NONE, "{}", declared.report);
}

/// GEN-17, OPS-2: a callback read against a reflected template waits
/// for the call's shared pack before its parts are checked: given
/// `(1, 2)`, `same<tuple<Grade, i64>>` reports the pack's
/// `type.mismatch` alone; given two `tuple<Grade, i64>`, its crossed
/// `Grade` once (#1773, Astra).
#[test]
fn a_reflected_callback_waits_for_the_shared_pack() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const fn sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool => true\n",
            "const fn mismatched() -> bool => sample((1, 2), same<tuple<Grade, i64>>)\n",
            "const fn matching(x: tuple<Grade, i64>) -> bool => sample((x, x), same<tuple<Grade, i64>>)\n",
        ),
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:9:49 type/type.mismatch GEN-17",
            "m.hgl:10:67 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-17, OPS-2, FN-17: a kept lambda the shared pack rejects where it
/// begins reports the pack's `type.mismatch` alone, not the crossed
/// `Grade` its body compares; and within a lambda kept against a
/// reflected template that fits, `same<tuple<Grade, i64>>`, which an
/// inner call's shared pack rejects, reports that mismatch alone, as it
/// does in a call of its own (#1786, Astra r18).
#[test]
fn a_kept_lambda_is_rejected_by_its_own_pack_and_keeps_its_callbacks_verdicts() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n",
            "const fn sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool => true\n",
            "const key: str = \"p\"\n",
            "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
            "struct Mixed {\n    p: i64\n}\n",
            "const fn whole() -> bool => sample((1, 2), fn(a: tuple<Grade, i64>, b: tuple<Grade, i64>) => twice(same, a))\n",
            "const fn inner(x: Mixed) -> bool => keep(fn(p: Mixed) -> bool => sample((1, 2), same<tuple<Grade, i64>>), x)\n",
            "const fn alone() -> bool => sample((1, 2), same<tuple<Grade, i64>>)\n",
        ),
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:15:44 type/type.mismatch GEN-17",
            "m.hgl:16:81 type/type.mismatch GEN-17",
            "m.hgl:17:44 type/type.mismatch GEN-17",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10, GEN-17, OPS-2, FN-17: a callback an inner call rejects with
/// no error at it, through a separate `Ps[akey]` input or a count held
/// where the call closes, reports that rejection alone within a kept
/// lambda, as it does in a call of its own: the lambda's replay does
/// not check it (#1786, Astra r18 round 2).
#[test]
fn a_kept_lambda_does_not_replay_a_callback_its_call_rejected_elsewhere() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const akey: str = \"a\"\n",
            "const fn sample<...Ps>(f: const fn(...{Ps}) -> bool, given: Ps[akey]) -> bool => true\n",
            "const fn bound<...Ps{3}>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool => true\n",
            "const key: str = \"p\"\n",
            "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
            "struct Mixed {\n    p: i64\n}\n",
            "const fn keyed(x: Mixed) -> bool => keep(fn(p: Mixed) -> bool => sample(same<tuple<Grade, i64>>, 1), x)\n",
            "const fn keyed_alone() -> bool => sample(same<tuple<Grade, i64>>, 1)\n",
            "const fn counted(x: Mixed, y: tuple<Grade, i64>) -> bool => keep(fn(p: Mixed) -> bool => bound((y, y), same<tuple<Grade, i64>>), x)\n",
            "const fn counted_alone(y: tuple<Grade, i64>) -> bool => bound((y, y), same<tuple<Grade, i64>>)\n",
        ),
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:16:98 type/type.mismatch EXPR-5",
            "m.hgl:17:67 type/type.mismatch EXPR-5",
            "m.hgl:18:127 type/pack.cardinality GEN-10",
            "m.hgl:19:94 type/pack.cardinality GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-17, OPS-2: a sibling callback the shared pack rejects leaves the
/// one that fits to its part check: in `paired`, `scalar` reports the
/// pack's `type.mismatch` and `same` its crossed `Grade`; in `alone`,
/// `same` reports the mismatch alone and `scalar` fits (#1773, Sol).
#[test]
fn a_rejected_sibling_callback_leaves_the_fitting_one_checked() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const fn scalar(a: i64, b: i64) -> bool => true\n",
            "const fn sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool) -> bool => true\n",
            "const fn paired(x: tuple<Grade, i64>) -> bool => sample((x, x), same<tuple<Grade, i64>>, scalar)\n",
            "const fn alone() -> bool => sample((1, 2), same<tuple<Grade, i64>>, scalar)\n",
        ),
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:10:65 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:10:90 type/type.mismatch GEN-17",
            "m.hgl:11:44 type/type.mismatch GEN-17",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10, GEN-17, OPS-2: a callback its reflected pack's count rejects
/// reports `pack.cardinality` alone, wherever that is placed: too few
/// inputs, at the call's closing parenthesis, for a bound on the
/// callback's pack or on `Ps` itself; too many, at the callback. A
/// sibling that fits still reports its crossed `Grade` once (#1773, Sol).
#[test]
fn a_callback_its_pack_count_rejects_reports_that_alone() {
    let checked = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "const fn sibling<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}{3}) -> bool, g: const fn(...{Ps}) -> bool) -> bool => true\n",
            "const fn few<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}{3}) -> bool) -> bool => true\n",
            "const fn bound<...Ps{3}>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool => true\n",
            "const fn many<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}{1}) -> bool) -> bool => true\n",
            "const fn a(x: tuple<Grade, i64>) -> bool => sibling((x, x), same<tuple<Grade, i64>>, same<tuple<Grade, i64>>)\n",
            "const fn b(x: tuple<Grade, i64>) -> bool => few((x, x), same<tuple<Grade, i64>>)\n",
            "const fn c(x: tuple<Grade, i64>) -> bool => bound((x, x), same<tuple<Grade, i64>>)\n",
            "const fn d(x: tuple<Grade, i64>) -> bool => many((x, x), same<tuple<Grade, i64>>)\n",
        ),
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:12:86 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:109 type/pack.cardinality GEN-10",
            "m.hgl:13:80 type/pack.cardinality GEN-10",
            "m.hgl:14:82 type/pack.cardinality GEN-10",
            "m.hgl:15:58 type/pack.cardinality GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10, FN-8, FN-17, OPS-2: a callback read against a public
/// reflected template is part checked once the reflected pack holds: a
/// bound of `{3}` or `{1}` on two inputs reports `pack.cardinality` alone
/// for `same`, `eq_` and `ne_`; an explicit `same<tuple<Grade, i64>>`
/// given one or three inputs reports `argument.missing` or
/// `argument.unexpected` alone, with or without the candidate's
/// `requires each`; given two, its crossed `Grade` once (#1773, Astra).
#[test]
fn a_public_reflected_callback_reports_its_pack_before_its_parts() {
    let operator = |bound: &str, requires: &str| {
        format!(
            "operator reflect<...Ps, ...As>(f: const fn(...{{Ps}}{bound}) -> bool, args: ...{{As for f}}) -> bool\n\
             impl const fn reflect<...Ps, ...As>(f: const fn(...{{Ps}}{bound}) -> bool, args: ...{{As for f}}) -> bool{requires} => true\n"
        )
    };
    let calls = concat!(
        "const fn by_same(x: tuple<Grade, i64>) -> bool => reflect(same, x, x)\n",
        "const fn by_eq(x: tuple<Grade, i64>) -> bool => reflect(eq_, x, x)\n",
        "const fn by_ne(x: tuple<Grade, i64>) -> bool => reflect(ne_, x, x)\n",
    );
    for (bound, places) in [
        ("{3}", ["m.hgl:10:69", "m.hgl:11:66", "m.hgl:12:66"]),
        ("{1}", ["m.hgl:10:69", "m.hgl:11:66", "m.hgl:12:66"]),
    ] {
        let checked = module(&format!(
            "{}{}{calls}",
            callback_grade(true),
            operator(bound, "")
        ));
        let mut expected = vec![
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6".to_string(),
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6".to_string(),
        ];
        expected.extend(
            places
                .iter()
                .map(|place| format!("{place} type/pack.cardinality GEN-10")),
        );
        assert_eq!(checked.summary(), expected, "{bound}\n{}", checked.report);
    }
    let explicit = concat!(
        "const fn one(x: tuple<Grade, i64>) -> bool => reflect(same<tuple<Grade, i64>>, x)\n",
        "const fn three(x: tuple<Grade, i64>) -> bool => reflect(same<tuple<Grade, i64>>, x, x, x)\n",
        "const fn two(x: tuple<Grade, i64>) -> bool => reflect(same<tuple<Grade, i64>>, x, x)\n",
    );
    let checked = module(&format!(
        "{}{}{explicit}",
        callback_grade(true),
        operator("", "")
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:10:47 type/argument.missing FN-8",
            "m.hgl:11:88 type/argument.unexpected FN-8",
            "m.hgl:12:55 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
    let required = module(&format!(
        "{}{}{}",
        callback_grade(true),
        operator(
            "",
            "\n    requires each k in arg_keys(As) { As[k] in {Ps[k]} }"
        ),
        "const fn one(x: tuple<Grade, i64>) -> bool => reflect(same<tuple<Grade, i64>>, x)\n",
    ));
    assert_eq!(
        required.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:11:47 type/argument.missing FN-8",
        ],
        "{}",
        required.report
    );
}

/// GEN-5, GEN-10, OPS-2: beside a sibling callback, each reflected
/// callback keeps its own verdict (#1773, Sol 10046). Where the
/// reflection waits for the candidate, a `same` that the `{3}` or `{1}`
/// bound rejects reports `pack.cardinality` alone, and with no bound its
/// crossed `Grade` once. Where the reflection runs at once, a fitting
/// `same` reports its `Grade` once beside the `scalar` its `{3}` bound
/// rejects, in either order; rejected both, the first pack fault alone.
/// A callback whose call no candidate takes reports that alone; one
/// taken reports its `Grade` once. Beside the `scalar` its bound
/// rejects, a `same` whose pack a typed `tuple<i64, i64>` input does not
/// share is rejected too, leaving `pack.cardinality` alone, and one a
/// `tuple<Grade, i64>` shares reports its `Grade` once, in either order
/// (GEN-17, Sol 10054). The input is fitted in context: the tuple
/// literal `((x, 1), (x, 2))` shares a `tuple<Grade, f64>` pack, so its
/// `Grade` is reported, where a pretyped `i64` tuple does not; and an
/// input of `Ps[key]` holds its callback to the pack it names (EXPR-5,
/// Sol 10059).
#[test]
fn a_reflected_sibling_callback_keeps_its_own_verdict() {
    let deferred = |bound: &str| {
        format!(
            "operator reflect<...Ps, ...Qs, ...As>(g: const fn(...{{Qs}}{bound}) -> bool, f: const fn(...{{Ps}}) -> bool, args: ...{{As for f}}) -> bool\n\
             impl const fn reflect<...Ps, ...Qs, ...As>(g: const fn(...{{Qs}}{bound}) -> bool, f: const fn(...{{Ps}}) -> bool, args: ...{{As for f}}) -> bool\n    \
             requires each k in arg_keys(As) {{ As[k] in {{Ps[k]}} }} => true\n\
             const fn probe() -> bool => reflect(same<tuple<Grade, i64>>, eq_, 1, 2)\n"
        )
    };
    let immediate = |(first, second): (&str, &str), call: &str| {
        format!(
            "const fn scalar(a: i64, b: i64) -> bool => true\n\
             operator sample<...Ps, ...Qs>(f: const fn(...{{Ps}}{first}) -> bool, g: const fn(...{{Qs}}{second}) -> bool) -> bool\n\
             impl const fn sample<...Ps, ...Qs>(f: const fn(...{{Ps}}{first}) -> bool, g: const fn(...{{Qs}}{second}) -> bool) -> bool => true\n\
             const fn probe() -> bool => sample({call})\n"
        )
    };
    let shared = |first: bool, given: &str| {
        let (parameters, call) = if first {
            (
                "given: tuple<...Ps>, f: const fn(...{Ps}) -> bool, g: const fn(...{Qs}{3}) -> bool",
                format!("{given}, same<tuple<Grade, i64>>, scalar"),
            )
        } else {
            (
                "g: const fn(...{Qs}{3}) -> bool, given: tuple<...Ps>, f: const fn(...{Ps}) -> bool",
                format!("scalar, {given}, same<tuple<Grade, i64>>"),
            )
        };
        format!(
            "const fn scalar(a: i64, b: i64) -> bool => true\n\
             operator sample<...Ps, ...Qs>({parameters}) -> bool\n\
             impl const fn sample<...Ps, ...Qs>({parameters}) -> bool => true\n\
             const fn probe(x: tuple<Grade, i64>) -> bool => sample({call})\n"
        )
    };
    // The callback `f`, the `given` input of type `input`, and `g`, in
    // that order or with `g` first; `f` is `same<tuple<Grade, element>>`.
    let fitted = |first: bool, (input, bound): (&str, &str), probe: (&str, &str, &str)| {
        let (inputs, element, given) = probe;
        let (parameters, call) = if first {
            (
                format!(
                    "f: const fn(...{{Ps}}) -> bool, given: {input}, g: const fn(...{{Qs}}{bound}) -> bool"
                ),
                format!("same<tuple<Grade, {element}>>, {given}, scalar"),
            )
        } else {
            (
                format!(
                    "g: const fn(...{{Qs}}{bound}) -> bool, given: {input}, f: const fn(...{{Ps}}) -> bool"
                ),
                format!("scalar, {given}, same<tuple<Grade, {element}>>"),
            )
        };
        let key = if input.contains("[key]") {
            "const key: str = \"a\"\n"
        } else {
            ""
        };
        format!(
            "const fn scalar(a: i64, b: i64) -> bool => true\n{key}\
             operator sample<...Ps, ...Qs>({parameters}) -> bool\n\
             impl const fn sample<...Ps, ...Qs>({parameters}) -> bool => true\n\
             const fn probe({inputs}) -> bool => sample({call})\n"
        )
    };
    let literal = ("x: Grade", "f64", "((x, 1), (x, 2))");
    let pretyped = ("y: tuple<tuple<Grade, i64>, tuple<Grade, i64>>", "f64", "y");
    let scalar_member = ("x: i64", "i64", "x");
    let grade_member = ("x: tuple<Grade, i64>", "i64", "x");
    let mut cases = Vec::new();
    for (first, same) in [(true, "44"), (false, "70")] {
        let grade = format!("m.hgl:11:{same} operator/operator.no_candidate OPS-2, GEN-5");
        cases.extend([
            (
                fitted(first, ("tuple<...Ps>", "{3}"), literal),
                vec![
                    grade.clone(),
                    "m.hgl:11:93 type/pack.cardinality GEN-10".into(),
                ],
            ),
            (fitted(first, ("tuple<...Ps>", ""), literal), vec![grade]),
            (
                fitted(first, ("tuple<...Ps>", "{3}"), pretyped),
                vec!["m.hgl:11:116 type/pack.cardinality GEN-10".into()],
            ),
            (
                fitted(first, ("tuple<...Ps>", ""), pretyped),
                vec!["m.hgl:11:75 operator/operator.no_candidate GEN-5".into()],
            ),
            (
                fitted(first, ("Ps[key]", "{3}"), scalar_member),
                vec!["m.hgl:12:76 type/pack.cardinality GEN-10".into()],
            ),
            (
                fitted(first, ("Ps[key]", ""), scalar_member),
                vec!["m.hgl:12:35 operator/operator.no_candidate GEN-5".into()],
            ),
        ]);
    }
    for (first, same) in [(true, "56"), (false, "67")] {
        cases.push((
            fitted(first, ("Ps[key]", "{3}"), grade_member),
            vec![
                format!("m.hgl:12:{same} operator/operator.no_candidate OPS-2, GEN-5"),
                "m.hgl:12:90 type/pack.cardinality GEN-10".into(),
            ],
        ));
    }
    for (body, expected) in cases {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(summary, expected, "{body}\n{}", checked.report);
    }
    let selected = concat!(
        "operator sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool\n",
        "impl const fn sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool => true\n",
        "const fn bad() -> bool => sample((1, 2), same<tuple<Grade, i64>>)\n",
        "const fn good(x: tuple<Grade, i64>) -> bool => sample((x, x), same<tuple<Grade, i64>>)\n",
    );
    for (body, expected) in [
        (
            deferred("{3}"),
            vec!["m.hgl:11:71 type/pack.cardinality GEN-10"],
        ),
        (
            deferred("{1}"),
            vec!["m.hgl:11:71 type/pack.cardinality GEN-10"],
        ),
        (
            deferred(""),
            vec!["m.hgl:11:37 operator/operator.no_candidate OPS-2, GEN-5"],
        ),
        (
            immediate(("", "{3}"), "same<tuple<Grade, i64>>, scalar"),
            vec![
                "m.hgl:11:36 operator/operator.no_candidate OPS-2, GEN-5",
                "m.hgl:11:67 type/pack.cardinality GEN-10",
            ],
        ),
        (
            immediate(("{3}", ""), "scalar, same<tuple<Grade, i64>>"),
            vec![
                "m.hgl:11:44 operator/operator.no_candidate OPS-2, GEN-5",
                "m.hgl:11:67 type/pack.cardinality GEN-10",
            ],
        ),
        (
            immediate(("{1}", "{3}"), "same<tuple<Grade, i64>>, scalar"),
            vec!["m.hgl:11:67 type/pack.cardinality GEN-10"],
        ),
        (
            shared(true, "(1, 2)"),
            vec!["m.hgl:11:95 type/pack.cardinality GEN-10"],
        ),
        (
            shared(false, "(1, 2)"),
            vec!["m.hgl:11:95 type/pack.cardinality GEN-10"],
        ),
        (
            shared(true, "(x, x)"),
            vec![
                "m.hgl:11:64 operator/operator.no_candidate OPS-2, GEN-5",
                "m.hgl:11:95 type/pack.cardinality GEN-10",
            ],
        ),
        (
            shared(false, "(x, x)"),
            vec![
                "m.hgl:11:72 operator/operator.no_candidate OPS-2, GEN-5",
                "m.hgl:11:95 type/pack.cardinality GEN-10",
            ],
        ),
        (
            selected.to_string(),
            vec![
                "m.hgl:10:27 operator/operator.no_candidate GEN-5",
                "m.hgl:11:63 operator/operator.no_candidate OPS-2, GEN-5",
            ],
        ),
    ] {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(summary, expected, "{body}\n{}", checked.report);
    }
}

/// GEN-10, GEN-17, OPS-2: in recovery from a sibling's pack fault, a
/// fitting callback is held to the members and entries of the pack it
/// reflects (#1773, Astra 10065). A `Ps[key]` naming no member, written
/// alone, in a tuple, or given by name, leaves the sibling's
/// `pack.cardinality` alone, and with no bound `pack.name` alone; a member
/// that is there keeps one `Grade`. Each entry of `values: ...Ps` is fitted
/// to its own type: `x, y` or `y, x` leaves `pack.cardinality` alone,
/// `x, x` keeps one `Grade`. Both callback orders, bounds `{1}` and `{3}`.
#[test]
fn a_recovered_sibling_is_held_to_its_pack_members_and_entries() {
    let parameters = |first: bool, middle: &str, bound: &str| {
        let (f, g) = (
            "f: const fn(...{Ps}) -> bool".to_string(),
            format!("g: const fn(...{{Qs}}{bound}) -> bool"),
        );
        if first {
            format!("{f}, {middle}, {g}")
        } else {
            format!("{g}, {middle}, {f}")
        }
    };
    let program = |key: &str, parameters: &str, probe: &str| {
        let key = if key.is_empty() {
            String::new()
        } else {
            format!("const key: str = \"{key}\"\n")
        };
        format!(
            "const fn scalar(a: i64, b: i64) -> bool => true\n{key}\
             operator sample<...Ps, ...Qs>({parameters}) -> bool\n\
             impl const fn sample<...Ps, ...Qs>({parameters}) -> bool => true\n\
             const fn probe({probe}) -> bool => sample({{call}})\n"
        )
    };
    let same = "same<tuple<Grade, i64>>";
    let grade = |at: &str| format!("{at} operator/operator.no_candidate OPS-2, GEN-5");
    let count = |at: &str| format!("{at} type/pack.cardinality GEN-10");
    let mut cases: Vec<(String, Vec<String>)> = Vec::new();
    for first in [true, false] {
        let positional = |given: &str| {
            if first {
                format!("{same}, {given}, scalar")
            } else {
                format!("scalar, {given}, {same}")
            }
        };
        let named = |given: &str| format!("f: {same}, given: ({given}), g: scalar");
        for bound in ["{1}", "{3}", ""] {
            let bounded = !bound.is_empty();
            let members = [
                ("Ps[key]", "x: i64", positional("x"), "76", "35"),
                (
                    "tuple<Ps[key], i64>",
                    "x: tuple<i64, i64>",
                    positional("x"),
                    "88",
                    "47",
                ),
                ("Ps[key]", "x: i64", named("x"), "91", "35"),
            ];
            for (input, probe, call, at, name) in members {
                let given = format!("given: {input}");
                let body =
                    program("z", &parameters(first, &given, bound), probe).replace("{call}", &call);
                let expected = if bounded {
                    vec![count(&format!("m.hgl:12:{at}"))]
                } else {
                    vec![format!("m.hgl:12:{name} type/pack.name GEN-17")]
                };
                cases.push((body, expected));
            }
            let body = program(
                "a",
                &parameters(first, "given: Ps[key]", bound),
                "x: tuple<Grade, i64>",
            )
            .replace("{call}", &named("x"));
            let mut expected = vec![grade("m.hgl:12:59")];
            if bounded {
                expected.push(count("m.hgl:12:105"));
            }
            cases.push((body, expected));
            let entries = |values: &str| {
                let call = if first {
                    format!("{same}, scalar, {values}")
                } else {
                    format!("scalar, {same}, {values}")
                };
                let (f, g) = (
                    "f: const fn(...{Ps}) -> bool".to_string(),
                    format!("g: const fn(...{{Qs}}{bound}) -> bool"),
                );
                let parameters = if first {
                    format!("{f}, {g}, values: ...Ps")
                } else {
                    format!("{g}, {f}, values: ...Ps")
                };
                program("", &parameters, "x: tuple<Grade, i64>, y: i64").replace("{call}", &call)
            };
            for values in ["x, y", "y, x"] {
                let expected = if bounded {
                    vec![count("m.hgl:11:101")]
                } else {
                    vec!["m.hgl:11:57 operator/operator.no_candidate GEN-5".to_string()]
                };
                cases.push((entries(values), expected));
            }
            let mut expected = vec![grade(if first { "m.hgl:11:64" } else { "m.hgl:11:72" })];
            if bounded {
                expected.push(count("m.hgl:11:101"));
            }
            cases.push((entries("x, x"), expected));
        }
    }
    for (body, expected) in cases {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(summary, expected, "{body}\n{}", checked.report);
    }
}

/// FN-8, GEN-10, GEN-17, OPS-2: recovery counts a value pack's entries
/// even where it is given none, and a missing member fails only its own
/// pack (#1773, Sol 10071). Beside the `scalar` its `{1}` or `{3}` bound
/// rejects, `values: ...Ps` given no, one or three entries leaves
/// `pack.cardinality` alone and two fitting ones keep one `Grade`. With
/// `given: tuple<Ps[p], Rs[r]>`, an `Rs[r]` naming no member leaves the
/// `Grade` of the callback reflecting `Ps`, as a member that is there
/// does; with no bound it is `pack.name` alone. With both members
/// missing, in either written order, `pack.cardinality` is alone; the
/// known `Ps[p]` is still fitted, so `(1, 1)` leaves `pack.cardinality`
/// alone and `(x, 1)` keeps one `Grade` (Sol 10075). Both callback orders.
#[test]
fn a_recovered_sibling_counts_an_empty_pack_and_its_own_member() {
    let same = "same<tuple<Grade, i64>>";
    let grade = |at: &str| format!("{at} operator/operator.no_candidate OPS-2, GEN-5");
    let count = |at: &str| format!("{at} type/pack.cardinality GEN-10");
    let mut cases: Vec<(String, Vec<String>)> = Vec::new();
    for first in [true, false] {
        let (f, h) = (
            "f: const fn(...{Ps}) -> bool",
            "h: const fn(...{Rs}) -> bool",
        );
        let (callbacks, at) = if first {
            (format!("{same}, scalar"), "56")
        } else {
            (format!("scalar, {same}"), "64")
        };
        for bound in ["{1}", "{3}"] {
            let g = format!("g: const fn(...{{Qs}}{bound}) -> bool");
            let fg = if first {
                format!("{f}, {g}")
            } else {
                format!("{g}, {f}")
            };
            for (values, close) in [
                ("", "87"),
                (", x", "90"),
                (", x, x", "93"),
                (", x, x, x", "96"),
            ] {
                let body = format!(
                    "const fn scalar(a: i64, b: i64) -> bool => true\n\
                     operator sample<...Ps, ...Qs>({fg}, values: ...Ps) -> bool\n\
                     impl const fn sample<...Ps, ...Qs>({fg}, values: ...Ps) -> bool => true\n\
                     const fn probe(x: tuple<Grade, i64>) -> bool => sample({callbacks}{values})\n"
                );
                let mut expected = Vec::new();
                if values == ", x, x" {
                    expected.push(grade(&format!("m.hgl:11:{at}")));
                }
                expected.push(count(&format!("m.hgl:11:{close}")));
                cases.push((format!("{}{body}", callback_grade(true)), expected));
            }
        }
        // GEN-17, Sol 10075: every member missing fails its own pack, in
        // either written order, and the known members are still fitted.
        let keyed = [
            ("z", "z", "tuple<Ps[p], Rs[r]>", same, "(x, x)"),
            ("z", "z", "tuple<Rs[r], Ps[p]>", same, "(x, x)"),
            ("a", "z", "tuple<Ps[p], Rs[r]>", "scalar", "(1, 1)"),
            ("a", "z", "tuple<Ps[p], Rs[r]>", "scalar", "(x, 1)"),
            ("a", "a", "tuple<Ps[p], Rs[r]>", "scalar", "(1, 1)"),
            ("a", "a", "tuple<Ps[p], Rs[r]>", "scalar", "(x, 1)"),
        ];
        for bound in ["{1}", "{3}", ""] {
            let g = format!("g: const fn(...{{Qs}}{bound}) -> bool");
            let fg = if first {
                format!("{f}, {g}")
            } else {
                format!("{g}, {f}")
            };
            for (p, r, input, h_given, given) in keyed {
                let parameters = format!("{fg}, {h}, given: {input}");
                let body = format!(
                    "const fn scalar(a: i64, b: i64) -> bool => true\n\
                     const p: str = \"{p}\"\n\
                     const r: str = \"{r}\"\n\
                     operator sample<...Ps, ...Qs, ...Rs>({parameters}) -> bool\n\
                     impl const fn sample<...Ps, ...Qs, ...Rs>({parameters}) -> bool => true\n\
                     const fn probe(x: tuple<Grade, i64>) -> bool => sample({callbacks}, {h_given}, {given})\n"
                );
                let close = if h_given == same { "120" } else { "103" };
                let fits = given == "(x, 1)";
                let missing = p == "z" || r == "z";
                let expected = match (bound.is_empty(), missing, fits) {
                    (true, true, _) => vec!["m.hgl:13:49 type/pack.name GEN-17".to_string()],
                    (true, false, true) => vec![grade(&format!("m.hgl:13:{at}"))],
                    (true, false, false) => {
                        vec!["m.hgl:13:49 operator/operator.no_candidate GEN-5".to_string()]
                    }
                    (false, _, true) => {
                        vec![
                            grade(&format!("m.hgl:13:{at}")),
                            count(&format!("m.hgl:13:{close}")),
                        ]
                    }
                    (false, _, false) => vec![count(&format!("m.hgl:13:{close}"))],
                };
                cases.push((format!("{}{body}", callback_grade(true)), expected));
            }
        }
    }
    check_callback_cases(&cases);
}

/// GEN-5, FN-17, OPS-2: a callback read in a lambda's body while the
/// enclosing candidates are ranked waits for the selected reading: the
/// crossed `Grade` of `twice(same, a)` does not drop `chosen`'s exact
/// candidate for the `i64?` one, and is reported once at `same` in the
/// reading where `a` is a `tuple<Grade, i64>`. With one equality it is
/// accepted (#1773, Sol 10080).
#[test]
fn a_lambda_callback_part_keeps_the_exact_candidate() {
    let body = concat!(
        "const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n",
        "operator chosen<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n",
        "impl const fn chosen(f: const fn(tuple<Grade, i64>) -> bool, x: i64) -> i64 => 1\n",
        "impl const fn chosen(f: const fn(i64) -> bool, x: i64?) -> i64 => 2\n",
        "const fn probe(x: i64) -> i64 => chosen(fn(a) => twice(same, a), x)\n",
    );
    for (crossed, expected) in [
        (
            true,
            vec!["m.hgl:12:56 operator/operator.no_candidate OPS-2, GEN-5"],
        ),
        (false, vec![]),
    ] {
        let checked = module(&format!("{}{body}", callback_grade(crossed)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(summary, expected, "{}", checked.report);
    }
}

/// FN-8, GEN-10, GEN-17, OPS-2: a callback a function's call reflects is
/// part checked once every input has taken its place, and not where an
/// input sharing its pack is rejected: `given: Ps[key]` naming no member
/// reports `pack.name` alone, and a `1` that is not the member a
/// `type.mismatch` alone; `values: ...Ps` given one entry of two reports
/// `pack.cardinality` alone, and an entry not of its type a
/// `type.mismatch` alone. A fitting input keeps one `Grade` (#1773,
/// Sol 10080).
#[test]
fn a_reflected_call_checks_parts_once_its_inputs_fit() {
    let keyed =
        "const fn sample<...Ps>(f: const fn(...{Ps}) -> bool, given: Ps[key]) -> bool => true\n";
    let valued = "const fn sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool, values: ...Ps) -> bool => true\n";
    let same = "same<tuple<Grade, i64>>";
    let cases = [
        (
            format!(
                "const key: str = \"z\"\n{keyed}const fn probe() -> bool => sample({same}, 1)\n"
            ),
            "m.hgl:10:61 type/pack.name GEN-17",
        ),
        (
            format!(
                "const key: str = \"a\"\n{keyed}const fn probe() -> bool => sample({same}, 1)\n"
            ),
            "m.hgl:10:61 type/type.mismatch EXPR-5",
        ),
        (
            format!(
                "const key: str = \"a\"\n{keyed}const fn probe(x: tuple<Grade, i64>) -> bool => sample({same}, x)\n"
            ),
            "m.hgl:10:56 operator/operator.no_candidate OPS-2, GEN-5",
        ),
        (
            format!(
                "{valued}const fn probe(x: tuple<Grade, i64>) -> bool => sample((x, x), {same}, x)\n"
            ),
            "m.hgl:9:90 type/pack.cardinality GEN-10",
        ),
        (
            format!(
                "{valued}const fn probe(x: tuple<Grade, i64>) -> bool => sample((x, x), {same}, x, 1)\n"
            ),
            "m.hgl:9:92 type/type.mismatch EXPR-5",
        ),
        (
            format!(
                "{valued}const fn probe(x: tuple<Grade, i64>) -> bool => sample((x, x), {same}, x, x)\n"
            ),
            "m.hgl:9:64 operator/operator.no_candidate OPS-2, GEN-5",
        ),
    ];
    for (body, expected) in cases {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(summary, [expected], "{body}\n{}", checked.report);
    }
}

/// GEN-17, EXPR-5, OPS-2: in recovery from `g`'s pack fault, the pack
/// `Qs` it reflects is discarded, so a `Qs[q]` in a shared input is not
/// known: `(x, 1, 1)` against `tuple<Ps[p], Rs[r], Qs[q]>`, with `Rs[r]`
/// missing, still fits `Ps[p]`, and `f` keeps its `Grade` beside
/// `pack.cardinality`, as with the third type written `i64`; `(1, 1, 1)`
/// leaves `pack.cardinality` alone. Unbounded, the missing `Rs[r]` is
/// `pack.name` alone. Both callback orders, bounds `{1}` and `{3}`
/// (#1773, Sol 10080).
#[test]
fn a_recovered_sibling_leaves_a_discarded_pack_unknown() {
    let grade = |at: &str| format!("m.hgl:14:{at} operator/operator.no_candidate OPS-2, GEN-5");
    let count = "m.hgl:14:106 type/pack.cardinality GEN-10".to_string();
    let mut cases: Vec<(String, Vec<String>)> = Vec::new();
    for first in [true, false] {
        let f = "f: const fn(...{Ps}) -> bool";
        let (callbacks, at) = if first {
            ("same<tuple<Grade, i64>>, scalar", "56")
        } else {
            ("scalar, same<tuple<Grade, i64>>", "64")
        };
        for bound in ["{1}", "{3}", ""] {
            let g = format!("g: const fn(...{{Qs}}{bound}) -> bool");
            let fg = if first {
                format!("{f}, {g}")
            } else {
                format!("{g}, {f}")
            };
            for third in ["Qs[q]", "i64"] {
                for given in ["(x, 1, 1)", "(1, 1, 1)"] {
                    let parameters = format!(
                        "{fg}, h: const fn(...{{Rs}}) -> bool, given: tuple<Ps[p], Rs[r], {third}>"
                    );
                    let body = format!(
                        "const fn scalar(a: i64, b: i64) -> bool => true\n\
                         const p: str = \"a\"\n\
                         const r: str = \"z\"\n\
                         const q: str = \"a\"\n\
                         operator sample<...Ps, ...Qs, ...Rs>({parameters}) -> bool\n\
                         impl const fn sample<...Ps, ...Qs, ...Rs>({parameters}) -> bool => true\n\
                         const fn probe(x: tuple<Grade, i64>) -> bool => sample({callbacks}, scalar, {given})\n"
                    );
                    let expected = match (bound.is_empty(), given == "(x, 1, 1)") {
                        (true, _) => vec!["m.hgl:14:49 type/pack.name GEN-17".to_string()],
                        (false, true) => vec![grade(at), count.clone()],
                        (false, false) => vec![count.clone()],
                    };
                    cases.push((body, expected));
                }
            }
        }
    }
    for (body, expected) in cases {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(summary, expected, "{body}\n{}", checked.report);
    }
}

/// FN-17, GEN-10, GEN-17, OPS-2: a lambda kept against a reflected
/// template, read while its check waited, has its body's callbacks
/// checked once the reflection holds: the crossed `Grade` of
/// `twice(same, a)` is reported once at `same` for a fixed-leading
/// `fn(tuple<Grade, i64>, ...{Ps})` and for a keyed `Ps[key]`, given to a
/// function or to a public operator. With one equality they are
/// accepted (#1773, Sol 10083).
#[test]
fn a_kept_reflected_lambda_checks_its_body() {
    let twice = "const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n";
    let lambda = "fn(a: tuple<Grade, i64>) => twice(same, a)";
    let cases = [
        (
            format!(
                "{twice}const fn sample<...Ps>(f: const fn(tuple<Grade, i64>, ...{{Ps}}) -> bool, given: tuple<Grade, i64>) -> bool => f(given)\n\
                 const fn probe(x: tuple<Grade, i64>) -> bool => sample(fn(a) => twice(same, a), x)\n"
            ),
            "10:71",
        ),
        (
            format!(
                "{twice}const key: str = \"a\"\n\
                 const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, given: Ps[key]) -> bool => true\n\
                 const fn probe(x: tuple<Grade, i64>) -> bool => sample({lambda}, x)\n"
            ),
            "11:90",
        ),
        (
            format!(
                "{twice}const key: str = \"a\"\n\
                 operator sample<...Ps>(f: const fn(...{{Ps}}) -> bool, given: Ps[key]) -> bool\n\
                 impl const fn sample<...Ps>(f: const fn(...{{Ps}}) -> bool, given: Ps[key]) -> bool => true\n\
                 const fn probe(x: tuple<Grade, i64>) -> bool => sample({lambda}, x)\n"
            ),
            "12:90",
        ),
    ];
    for (body, at) in cases {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(
            summary,
            [format!(
                "m.hgl:{at} operator/operator.no_candidate OPS-2, GEN-5"
            )],
            "{body}\n{}",
            checked.report
        );
        let control = module(&format!("{}{body}", callback_grade(false)));
        assert_eq!(
            control.summary(),
            Vec::<String>::new(),
            "{body}\n{}",
            control.report
        );
    }
}

/// GEN-10, GEN-17, OPS-2: a count fault of a callback's own reflected
/// pack is that callback's by which report it is, not by where: with
/// `g`'s `{3}` and the short `values: ...Ps` both held at the close,
/// `f`, whose shared `Ps` fails, reports nothing beside the two counts;
/// given both entries, `f` keeps one `Grade` beside `g`'s count. With one
/// equality only the counts are reported. Both callback orders (#1773,
/// Sol 10083).
#[test]
fn a_callback_count_at_a_shared_close_keeps_its_owner() {
    for first in [true, false] {
        let (parameters, callbacks, at) = if first {
            (
                "given: tuple<...Ps>, f: const fn(...{Ps}) -> bool, g: const fn(...{Qs}{3}) -> bool, values: ...Ps",
                "same<tuple<Grade, i64>>, scalar",
                "64",
            )
        } else {
            (
                "given: tuple<...Ps>, g: const fn(...{Qs}{3}) -> bool, f: const fn(...{Ps}) -> bool, values: ...Ps",
                "scalar, same<tuple<Grade, i64>>",
                "72",
            )
        };
        for (crossed, line) in [(true, 10), (false, 9)] {
            for (values, close) in [("x", "98"), ("x, x", "101")] {
                let body = format!(
                    "const fn scalar(a: i64, b: i64) -> bool => true\n\
                     const fn sample<...Ps, ...Qs>({parameters}) -> bool => true\n\
                     const fn probe(x: tuple<Grade, i64>) -> bool => sample((x, x), {callbacks}, {values})\n"
                );
                let count = format!("m.hgl:{line}:{close} type/pack.cardinality GEN-10");
                let expected = match (values, crossed) {
                    ("x", _) => vec![count.clone(), count],
                    (_, true) => vec![
                        format!("m.hgl:{line}:{at} operator/operator.no_candidate OPS-2, GEN-5"),
                        count,
                    ],
                    (_, false) => vec![count],
                };
                let checked = module(&format!("{}{body}", callback_grade(crossed)));
                let mut summary = checked.summary();
                summary.retain(|line| !line.contains("candidates_tie"));
                assert_eq!(summary, expected, "{body}\n{}", checked.report);
            }
        }
    }
}

/// FN-10, FN-17, OPS-2: a direct anonymous call in the body of a lambda
/// kept against a reflected template keeps its own body's callbacks for
/// the kept lambda's check: the crossed `Grade` of `twice(same, b)` in
/// `(fn(b) => twice(same, b))(a)` is reported once at `same` for a keyed
/// `Ps[key]` given to a public operator or a function, and for a
/// fixed-leading template, as it is for a fixed template and for the
/// call outside any callback. With one equality they are accepted
/// (#1773, Sol 10090).
#[test]
fn a_kept_reflected_lambda_checks_its_direct_calls() {
    let twice = "const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n";
    let lambda = "fn(a: tuple<Grade, i64>) => (fn(b: tuple<Grade, i64>) => twice(same, b))(a)";
    let probe = format!("const fn probe(x: tuple<Grade, i64>) -> bool => keep({lambda}, x)\n");
    let cases = [
        (
            format!(
                "{twice}const key: str = \"a\"\n\
                 operator keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool\n\
                 impl const fn keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
                 {probe}"
            ),
            "12:117",
        ),
        (
            format!(
                "{twice}const key: str = \"a\"\n\
                 const fn keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
                 {probe}"
            ),
            "11:117",
        ),
        (
            format!(
                "{twice}const fn keep<...Ps>(f: const fn(tuple<Grade, i64>, ...{{Ps}}) -> bool, x: tuple<Grade, i64>) -> bool => f(x)\n\
                 {probe}"
            ),
            "10:117",
        ),
        (
            format!(
                "{twice}const fn keep(f: const fn(tuple<Grade, i64>) -> bool, x: tuple<Grade, i64>) -> bool => f(x)\n\
                 {probe}"
            ),
            "10:117",
        ),
        (
            format!(
                "{twice}const fn probe(x: tuple<Grade, i64>) -> bool => (fn(b: tuple<Grade, i64>) => twice(same, b))(x)\n"
            ),
            "9:84",
        ),
    ];
    for (body, at) in cases {
        let checked = module(&format!("{}{body}", callback_grade(true)));
        let mut summary = checked.summary();
        summary.retain(|line| !line.contains("candidates_tie"));
        assert_eq!(
            summary,
            [format!(
                "m.hgl:{at} operator/operator.no_candidate OPS-2, GEN-5"
            )],
            "{body}\n{}",
            checked.report
        );
        let control = module(&format!("{}{body}", callback_grade(false)));
        assert_eq!(
            control.summary(),
            Vec::<String>::new(),
            "{body}\n{}",
            control.report
        );
    }
}

/// CTRL-16, FN-17, OPS-2: only the instance reads the reflected lambda.
/// The operator trial must leave the direct call's part check to the
/// committed callback.
#[test]
fn a_reflected_instance_checks_a_direct_call_inside_an_operator_callback() {
    let body = r#"const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)
const key: str = "a"
const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true
operator visit(f: const fn(tuple<Grade, i64>) -> bool, x: tuple<Grade, i64>) -> bool
impl const fn visit(f: const fn(tuple<Grade, i64>) -> bool, x: tuple<Grade, i64>) -> bool => f(x)
const fn probe<T>(t: T, x: tuple<Grade, i64>) -> bool {
    if T is i64 {
        return keep(fn(a: tuple<Grade, i64>) => visit(fn(v) =>
            (fn(b: tuple<Grade, i64>) => twice(same, b))(v), a), x)
    }
    return false
}
const fn run_probe(x: tuple<Grade, i64>) -> bool => probe(1, x)
"#;
    let control = module(&format!("{}{body}", callback_grade(false)));
    assert_eq!(control.summary(), NONE, "{}", control.report);
    let crossed = module(&format!("{}{body}", callback_grade(true)));
    assert_eq!(
        crossed.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:20:53 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        crossed.report
    );
}

/// CTRL-12, FN-10, FN-17, OPS-2: a direct anonymous call in a struct
/// field loop is read once for each field, each with that field's type;
/// in a lambda kept against a reflected template each of those readings
/// keeps its part check. The crossed `Grade` of `twice(same, b)` for the
/// field `a: tuple<Grade, i64>` is reported once at `same` whichever
/// field is declared first, for a keyed public operator, a keyed function
/// and a plain receiver. With one equality all are accepted (#1773,
/// Sol 10094).
#[test]
fn a_field_loop_direct_call_keeps_each_reading() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for fields in [
            "    a: tuple<Grade, i64>\n    b: i64\n",
            "    b: i64\n    a: tuple<Grade, i64>\n",
        ] {
            for (receiver, line) in [
                (
                    "operator keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool\n\
                     impl const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    18,
                ),
                (
                    "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    17,
                ),
                (
                    "const fn keep(f: const fn(Mixed) -> bool, x: Mixed) -> bool => f(x)\n",
                    17,
                ),
            ] {
                let source = format!(
                    "struct Grade {{ rank: i64 }}\n\
                     {equality}\
                     const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                     const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                     \n\
                     struct Mixed {{\n{fields}}}\n\
                     const key: str = \"p\"\n\
                     {receiver}\
                     const fn probe(x: Mixed) -> bool => keep(fn(p: Mixed) -> bool {{\n    \
                     var all_equal = true\n    \
                     for k, item in p {{\n        \
                     all_equal = (fn(b) -> bool => twice(same, b))(item) && all_equal\n    \
                     }}\n    \
                     return all_equal\n\
                     }}, x)\n"
                );
                let checked = module(&source);
                let mut summary = checked.summary();
                summary.retain(|line| !line.contains("candidates_tie"));
                let expected = if crossed {
                    vec![format!(
                        "m.hgl:{line}:45 operator/operator.no_candidate OPS-2, GEN-5"
                    )]
                } else {
                    vec![]
                };
                assert_eq!(summary, expected, "{source}\n{}", checked.report);
            }
        }
    }
}

/// FN-10, GEN-16, OPS-2: an overload discarded while a callback's
/// candidates are ranked leaves no reading of a direct anonymous call
/// behind. With `chosen` selecting `fn(i64)` over a widening
/// `fn(tuple<Grade, i64>)`, the scalar callback is accepted whichever
/// candidate is declared first, for a keyed function and a keyed public
/// operator; selecting the tuple candidate reports its crossed `Grade`
/// once at `same`, and with one equality both are accepted (#1773,
/// Sol 10098). TYPE-18: so too where the callback reads `twice(same, a)`
/// as a `type(...)` query's operand (Astra 10108).
#[test]
fn a_discarded_overload_leaves_no_direct_call_reading() {
    for (callback, column) in [
        ("(fn(b) -> bool => twice(same, b))(a)", 94),
        ("type(twice(same, a)) == type(true)", 81),
    ] {
        for crossed in [true, false] {
            let equality = if crossed {
                "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
            } else {
                "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
            };
            for tuple_selected in [false, true] {
                let (selected, widening) = if tuple_selected {
                    ("tuple<Grade, i64>", "i64")
                } else {
                    ("i64", "tuple<Grade, i64>")
                };
                let selected = format!(
                    "impl const fn chosen(f: const fn({selected}) -> bool, x: i64) -> bool => true\n"
                );
                let widening = format!(
                    "impl const fn chosen(f: const fn({widening}) -> bool, x: i64?) -> bool => false\n"
                );
                for candidates in [
                    format!("{selected}{widening}"),
                    format!("{widening}{selected}"),
                ] {
                    for (receiver, line) in [
                        (
                            "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                            12,
                        ),
                        (
                            "operator keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool\n\
                         impl const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                            13,
                        ),
                    ] {
                        let source = format!(
                            "struct Grade {{ rank: i64 }}\n\
                         {equality}\
                         const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                         operator chosen<X, Y>(f: const fn(X) -> bool, x: Y) -> bool\n\
                         {candidates}\
                         const key: str = \"p\"\n\
                         {receiver}\
                         const fn probe(x: i64) -> bool => keep(fn(p: i64) => \
                         chosen(fn(a) => {callback}, p), x)\n"
                        );
                        let checked = module(&source);
                        let mut summary = checked.summary();
                        summary.retain(|line| !line.contains("candidates_tie"));
                        let expected = if crossed && tuple_selected {
                            vec![format!(
                                "m.hgl:{line}:{column} operator/operator.no_candidate OPS-2, GEN-5"
                            )]
                        } else {
                            vec![]
                        };
                        assert_eq!(summary, expected, "{source}\n{}", checked.report);
                    }
                }
            }
        }
    }
}

/// TYPE-18, FN-17, OPS-2: a `type(...)` query's operand is read into its
/// type, and in a lambda kept against a reflected template the callbacks
/// read there keep their part checks: `same`, a bare `eq_` or `ne_`, and
/// `same` in a direct anonymous call inside the query or around it. The
/// crossed `Grade` is reported once at the callback for a keyed function,
/// a keyed public operator and a fixed receiver; with one equality all
/// are accepted (#1773, Astra 10108).
#[test]
fn a_kept_lambda_checks_its_type_query_operand() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for (body, column) in [
            ("type(twice(same, p)) == type(true)", 93),
            ("type(twice(eq_, p)) == type(true)", 93),
            ("type(twice(ne_, p)) == type(true)", 93),
            (
                "type((fn(b) -> bool => twice(same, b))(p)) == type(true)",
                111,
            ),
            (
                "(fn(b) -> bool => type(twice(same, b)) == type(true))(p)",
                111,
            ),
        ] {
            for (receiver, line) in [
                (
                    "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    9,
                ),
                (
                    "operator keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool\n\
                     impl const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    10,
                ),
                (
                    "const fn keep(f: const fn(tuple<Grade, i64>) -> bool, x: tuple<Grade, i64>) -> bool => f(x)\n",
                    9,
                ),
            ] {
                let source = format!(
                    "struct Grade {{ rank: i64 }}\n\
                     {equality}\
                     const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                     const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                     const key: str = \"p\"\n\
                     {receiver}\
                     const fn probe(x: tuple<Grade, i64>) -> bool => \
                     keep(fn(p: tuple<Grade, i64>) => {body}, x)\n"
                );
                let checked = module(&source);
                let mut summary = checked.summary();
                summary.retain(|line| !line.contains("candidates_tie"));
                let expected = if crossed {
                    vec![format!(
                        "m.hgl:{line}:{column} operator/operator.no_candidate OPS-2, GEN-5"
                    )]
                } else {
                    vec![]
                };
                assert_eq!(summary, expected, "{source}\n{}", checked.report);
            }
        }
    }
}

/// OPS-2, GEN-5: give each callback case its own module so the declarations
/// stay private and the original line and column numbers still apply.
fn check_callback_cases(cases: &[(String, Vec<String>)]) {
    let inputs: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(i, (body, _))| (format!("case{i}.hgl"), format!("module case{i}\n{body}")))
        .collect();
    let files: Vec<_> = inputs
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let checked = common::check(&files);
    let mut summaries = vec![Vec::new(); cases.len()];
    for line in checked.summary() {
        if line.contains("candidates_tie") {
            continue;
        }
        let (file, rest) = line.split_once(':').expect("file:line:column code rule");
        let row = files
            .iter()
            .position(|&(name, _)| name == file)
            .unwrap_or_else(|| panic!("unexpected diagnostic: {line}"));
        summaries[row].push(format!("m.hgl:{rest}"));
    }
    for (((_, expected), summary), (file, source)) in cases.iter().zip(summaries).zip(files) {
        assert_eq!(&summary, expected, "{file}\n{source}");
    }
}

/// CTRL-12, CTRL-16, TYPE-18, OPS-2: a field loop's `if` whose guard is a
/// `type(...)` query folds to its chosen branch, and in a lambda kept
/// against a reflected template the callbacks read in the guard keep
/// their part checks: `same` in the query, in a direct anonymous call
/// inside it, with an `else`, and as an assignment. The crossed `Grade`
/// is reported once at the callback in both field orders for a keyed
/// function, a keyed public operator and a fixed receiver; with one
/// equality all are accepted (#1773, Astra 10115).
#[test]
fn a_folded_field_loop_guard_keeps_its_query_checks() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for fields in [
            "    a: tuple<Grade, i64>\n    b: i64\n",
            "    b: i64\n    a: tuple<Grade, i64>\n",
        ] {
            for (receiver, line) in [
                (
                    "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    16,
                ),
                (
                    "operator keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool\n\
                     impl const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    17,
                ),
                (
                    "const fn keep(f: const fn(Mixed) -> bool, x: Mixed) -> bool => f(x)\n",
                    16,
                ),
            ] {
                let mut cases = Vec::new();
                for (statement, column) in [
                    (
                        "if type(twice(same, item)) == type(true) { hit = true }",
                        23,
                    ),
                    (
                        "if type((fn(b) -> bool => twice(same, b))(item)) == type(true) { hit = true }",
                        41,
                    ),
                    (
                        "if type(twice(same, item)) != type(true) { hit = true } else { hit = false }",
                        23,
                    ),
                    ("hit = type(twice(same, item)) == type(true)", 26),
                ] {
                    let source = format!(
                        "struct Grade {{ rank: i64 }}\n\
                         {equality}\
                         const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                         struct Mixed {{\n{fields}}}\n\
                         const key: str = \"p\"\n\
                         {receiver}\
                         const fn probe(x: Mixed) -> bool => keep(fn(p: Mixed) -> bool {{\n    \
                         var hit = false\n    \
                         for k, item in p {{\n        \
                         {statement}\n    \
                         }}\n    \
                         return hit\n\
                         }}, x)\n"
                    );
                    let expected = if crossed {
                        vec![format!(
                            "m.hgl:{line}:{column} operator/operator.no_candidate OPS-2, GEN-5"
                        )]
                    } else {
                        vec![]
                    };
                    cases.push((source, expected));
                }
                check_callback_cases(&cases);
            }
        }
    }
}

/// TYPE-18, FN-17, GEN-5, OPS-2: a `type(...)` query given as a
/// Type-valued generic argument, `tag<type(...)>()` or `tag(K:
/// type(...))`, in a lambda kept against a reflected template keeps the
/// part checks of the callbacks read in it, `same`, `eq_` and `ne_`. The
/// crossed `Grade` is reported once at the callback for a keyed function
/// and a keyed public operator; with one equality both are accepted
/// (#1787).
#[test]
fn a_type_argument_query_in_a_kept_lambda_keeps_its_checks() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for callback in ["same", "eq_", "ne_"] {
            for (argument, column) in [
                (format!("tag<type(twice({callback}, p))>()"), 53),
                (format!("tag(K: type(twice({callback}, p)))"), 56),
            ] {
                for (receiver, line) in [
                    (
                        "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                        11,
                    ),
                    (
                        "operator keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool\n\
                         impl const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                        12,
                    ),
                ] {
                    let source = format!(
                        "struct Grade {{ rank: i64 }}\n\
                         {equality}\
                         const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                         const key: str = \"p\"\n\
                         const fn tag<const K: Type>() -> Type => K\n\
                         {receiver}\
                         const fn probe(x: tuple<Grade, i64>) -> bool =>\n    \
                         keep(fn(p: tuple<Grade, i64>) => {argument} == type(true), x)\n"
                    );
                    let checked = module(&source);
                    let mut summary = checked.summary();
                    summary.retain(|line| !line.contains("candidates_tie"));
                    let expected = if crossed {
                        vec![format!(
                            "m.hgl:{line}:{column} operator/operator.no_candidate OPS-2, GEN-5"
                        )]
                    } else {
                        vec![]
                    };
                    assert_eq!(summary, expected, "{source}\n{}", checked.report);
                }
            }
        }
    }
}

/// CTRL-12, CTRL-16, TYPE-18, OPS-2: a field loop's `if` whose guard is a
/// `type(...)` query is checked before it folds, with no enclosing
/// callback: a bare `eq_` or `ne_` read in the query, as `same`, has its
/// parts checked, the query's operand typed and not evaluated. The
/// crossed `Grade` is reported once at the callback in both field orders,
/// whichever branch the guard selects; with one equality all are
/// accepted (#1788).
#[test]
fn a_folded_field_loop_guard_checks_a_bare_callback() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for fields in [
            "    a: tuple<Grade, i64>\n    b: i64\n",
            "    b: i64\n    a: tuple<Grade, i64>\n",
        ] {
            for callback in ["same", "eq_", "ne_"] {
                for guard in [
                    format!("type(twice({callback}, item)) == type(true)"),
                    format!("type(twice({callback}, item)) == type(1)"),
                ] {
                    let source = format!(
                        "struct Grade {{ rank: i64 }}\n\
                         {equality}\
                         const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                         struct Mixed {{\n{fields}}}\n\
                         const fn probe(p: Mixed) -> bool {{\n    \
                         var hit = false\n    \
                         for k, item in p {{\n        \
                         if {guard} {{ hit = true }}\n    \
                         }}\n    \
                         return hit\n\
                         }}\n"
                    );
                    let checked = module(&source);
                    let mut summary = checked.summary();
                    summary.retain(|line| !line.contains("candidates_tie"));
                    let expected = if crossed {
                        vec!["m.hgl:14:23 operator/operator.no_candidate OPS-2, GEN-5".to_string()]
                    } else {
                        vec![]
                    };
                    assert_eq!(summary, expected, "{source}\n{}", checked.report);
                }
            }
        }
    }
}

/// OPS-2, GEN-10, GEN-16: a function with a type pack answers its scalar
/// requirement, `eq_(U, U)`, and its requirement over the pack's members,
/// `each T in types(Ps) { eq_(T, T) -> bool }`, at a direct call and at
/// a callback, and the parts of each structural `==` are checked: the
/// crossed `Grade` of `tuple<Grade, Grade>` given for `U`, and inside
/// `tuple<Grade, i64>` given as a member, is reported once at each call.
/// A call whose `requires` does not hold reports that alone; with one
/// equality all are accepted (#1779).
#[test]
fn a_function_with_a_type_pack_checks_its_requirements_parts() {
    let splat = concat!(
        "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) { eq_(T, T) -> bool } => a == b\n",
        "const fn apply2(f: const fn(i64, i64, tuple<tuple<Grade, i64>, i64>) -> bool, a: tuple<tuple<Grade, i64>, i64>) -> bool => f(1, 1, a)\n",
        "const fn direct(x: tuple<Grade, Grade>) -> bool => splat(x, x, (1, 2))\n",
        "const fn member(x: tuple<Grade, i64>) -> bool => splat(1, 1, (x, 2))\n",
        "const fn callback(x: tuple<tuple<Grade, i64>, i64>) -> bool => apply2(splat, x)\n",
        "const fn clean(x: i64) -> bool => splat(x, x, (1, \"a\"))\n",
    );
    let crossed = module(&format!("{}{splat}", callback_grade(true)));
    assert_eq!(
        crossed.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:10:52 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:11:50 operator/operator.no_candidate OPS-2, GEN-5",
            "m.hgl:12:71 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        crossed.report
    );
    let declared = module(&format!("{}{splat}", callback_grade(false)));
    assert_eq!(declared.summary(), NONE, "{}", declared.report);
    let unmet = module(&format!(
        "{}{}",
        callback_grade(true),
        concat!(
            "operator judge<T>(a: T) -> bool\n",
            "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) { eq_(T, T) -> bool && judge(T) -> bool } => a == b\n",
            "const fn member(x: tuple<Grade, i64>) -> bool => splat(1, 1, (x, 2))\n",
        ),
    ));
    let mut summary = unmet.judged();
    summary.retain(|line| !line.contains("candidates_tie"));
    assert_eq!(
        summary,
        ["m.hgl:10:50 constraint/requires.unmet GEN-3"],
        "{}",
        unmet.report
    );
}

/// The crossed `Grade` of the type-pack tests with `pick`, an operator
/// whose candidate has a type pack and requires `eq_` of every member,
/// and `judge`, whose only candidate takes a `str`.
const PACK_GRADE: &str = "struct Grade { rank: i64 }\n\
    impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
    impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n\
    operator judge<T>(a: T) -> bool\n\
    impl const fn judge(a: str) -> bool => true\n";

/// The summary of `checked` without the crossed candidates' ties.
fn without_ties(checked: &common::Checked) -> Vec<String> {
    let mut summary = checked.judged();
    summary.retain(|line| !line.contains("candidates_tie"));
    summary
}

/// GEN-15, GEN-10, OPS-2: only a requirement the `requires` states of
/// every member of a type pack is answered for the part check: one under
/// a `!`, an `||` or an `any`, which holds while `eq_` of the crossed
/// `tuple<Grade, i64>` is not required, reports nothing; `each` alone
/// and beside `&&` reports the part (#1779, Neon r2 1).
#[test]
fn a_member_requirement_not_required_of_every_member_is_not_answered() {
    let body = "eq_(T, T) -> bool && judge(T) -> bool";
    for (condition, tag, reported) in [
        (format!("!(each T in types(Ps) {{ {body} }})"), "2", false),
        (format!("!each T in types(Ps) {{ {body} }}"), "2", false),
        (format!("each T in types(Ps) {{ !({body}) }}"), "2", false),
        (
            format!("(each T in types(Ps) {{ {body} }}) || U == i64"),
            "2",
            false,
        ),
        (
            format!("each T in types(Ps) {{ ({body}) || T == tuple<Grade, i64> || T == i64 }}"),
            "2",
            false,
        ),
        (format!("any T in types(Ps) {{ {body} }}"), "\"a\"", false),
        (
            "each T in types(Ps) { eq_(T, T) -> bool }".to_string(),
            "2",
            true,
        ),
    ] {
        let source = format!(
            "{PACK_GRADE}\
             const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && ({condition}) => a == b\n\
             const fn probe(x: tuple<Grade, i64>) -> bool => splat(1, 1, (x, {tag}))\n"
        );
        let checked = module(&source);
        let expected = if reported {
            vec!["m.hgl:8:49 operator/operator.no_candidate OPS-2, GEN-5".to_string()]
        } else {
            vec![]
        };
        assert_eq!(
            without_ties(&checked),
            expected,
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-3, ERR-9, GEN-10: a call of a function with a type pack whose
/// `requires` is rejected, or not known to hold in a generic body,
/// reports that alone: no part is reported beside it (Neon r2 4).
#[test]
fn a_rejected_type_pack_call_reports_no_part_beside_it() {
    let source = format!(
        "{PACK_GRADE}\
         const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ T in {{i64, str}} }} => a == b\n\
         const fn g<W>(x: tuple<Grade, Grade>, w: W) -> bool => splat(x, x, (w, 1))\n"
    );
    let checked = module(&source);
    assert_eq!(
        without_ties(&checked),
        ["m.hgl:8:56 constraint/requires.unmet GEN-7"],
        "{source}\n{}",
        checked.report
    );
}

/// GEN-10, GEN-13, OPS-2: a call settled in a graph's instance is judged
/// as one read with its types: the crossed `Grade` of a `tuple<Grade,
/// i64>` given for `U` is reported at the call, and so is one in a pack
/// a variadic parameter infers, once the pack settles; where the settled
/// pack's `requires` does not hold, that is reported alone (Neon r2 2,
/// 4).
#[test]
fn a_type_pack_call_settled_in_a_graph_checks_its_parts() {
    let graph = |judge: &str, chosen: &str, call: &str| {
        format!(
            "{PACK_GRADE}{judge}\
             operator predicate<T>(input: T) -> bool\n\
             impl const fn predicate<T>(input: T) -> bool => true\n\
             impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ eq_(T, T) -> bool }} => a == b\n\
             const fn many<U, ...Ps>(a: U, b: U, rest: ...Ps) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ eq_(T, T) -> bool && judge(T) -> bool }} => a == b\n\
             fn wrapper<T>(const input: T, x: tuple<Grade, i64>) -> bool {{\n    \
             let chosen = if predicate(input) {{ {chosen} }}\n    \
             return {call}\n\
             }}\n\
             fn admitted(x: tuple<Grade, i64>) -> bool => wrapper(1, x)\n"
        )
    };
    for (judge, chosen, call, expected) in [
        (
            "",
            "(Grade(rank: 1), 1)",
            "splat(chosen, chosen, (1, 2))",
            "m.hgl:16:46 operator/operator.no_candidate OPS-2, GEN-5",
        ),
        (
            "impl const fn judge(a: i64) -> bool => true\nimpl const fn judge(a: tuple<Grade, i64>) -> bool => true\n",
            "1",
            "many(1, 1, x, chosen)",
            "m.hgl:18:46 operator/operator.no_candidate OPS-2, GEN-5",
        ),
        (
            "impl const fn judge(a: tuple<Grade, i64>) -> bool => true\n",
            "1",
            "many(1, 1, x, chosen)",
            "m.hgl:17:46 constraint/requires.unmet GEN-3",
        ),
    ] {
        let source = graph(judge, chosen, call);
        let checked = module(&source);
        assert_eq!(
            without_ties(&checked),
            [expected],
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-10, GEN-16, OPS-2: an operator candidate with a type pack that
/// requires `eq_` of every member has its members' parts checked at a
/// direct call, given as a callback, and answering a requirement of
/// another call: the crossed `Grade` inside `tuple<Grade, i64>` is
/// reported once at each; with one equality all are accepted (Neon r2
/// 3).
#[test]
fn an_operator_candidate_with_a_type_pack_checks_its_members() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        let source = format!(
            "struct Grade {{ rank: i64 }}\n\
             {equality}\
             operator pick<T>(tag: T) -> bool\n\
             impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires each T in types(Ps) {{ eq_(T, T) -> bool }} => true\n\
             const fn apply(f: const fn(tuple<tuple<Grade, i64>, i64>) -> bool, a: tuple<tuple<Grade, i64>, i64>) -> bool => f(a)\n\
             const fn outer<U>(a: U) -> bool requires pick(U) -> bool => pick(a)\n\
             const fn direct(x: tuple<Grade, i64>) -> bool => pick((x, 1))\n\
             const fn callback(x: tuple<Grade, i64>) -> bool => apply(pick, (x, 1))\n\
             const fn nested(x: tuple<Grade, i64>) -> bool => outer((x, 1))\n\
             const fn clean(x: i64) -> bool => pick((x, 1))\n"
        );
        let checked = module(&source);
        let expected: Vec<String> = if crossed {
            [
                "m.hgl:9:50 operator/operator.no_candidate OPS-2, GEN-5",
                "m.hgl:10:58 operator/operator.no_candidate OPS-2, GEN-5",
                "m.hgl:11:50 operator/operator.no_candidate OPS-2, GEN-5",
            ]
            .map(String::from)
            .to_vec()
        } else {
            vec![]
        };
        assert_eq!(
            without_ties(&checked),
            expected,
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-10, GEN-16, OPS-2, #1779: a member of a tuple's pack that a graph
/// settles late has its parts checked with the call: the crossed `Grade`
/// of a `tuple<Grade, i64>` is reported once at the call, and with one
/// equality the call is accepted. The `requires` rejection is separate
/// (`a_type_pack_call_settled_in_a_graph_checks_its_parts`).
#[test]
fn a_late_tuple_pack_member_has_its_parts_checked() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        let source = format!(
            "struct Grade {{ rank: i64 }}\n\
             {equality}\
             operator predicate<T>(input: T) -> bool\n\
             impl const fn predicate<T>(input: T) -> bool => true\n\
             impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ eq_(T, T) -> bool }} => a == b\n\
             fn wrapper<T>(const input: T) -> bool {{\n    \
             let chosen = if predicate(input) {{ (Grade(rank: 1), 1) }}\n    \
             return splat(1, 1, (chosen, 2))\n\
             }}\n\
             fn admitted() -> bool => wrapper(1)\n"
        );
        let checked = module(&source);
        let expected: Vec<String> = if crossed {
            vec!["m.hgl:13:26 operator/operator.no_candidate OPS-2, GEN-5".to_string()]
        } else {
            vec![]
        };
        assert_eq!(
            without_ties(&checked),
            expected,
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-5, FN-17, OPS-2: a direct call or comparison read in a lambda's
/// body while the enclosing candidates are ranked waits for the selected
/// reading, as a callback does: the crossed `Grade` of `a == a`,
/// `same(a, a)`, a call of a function with a type pack and of an operator
/// candidate with one does not drop `chosen`'s exact candidate for the
/// `i64?` one, and is reported once at the call, its symbol for `==`.
/// With one equality each is accepted and the exact candidate selected
/// (Astra r18 1).
#[test]
fn a_ranked_lambdas_direct_call_keeps_the_exact_candidate() {
    const TUPLE: &str = "tuple<Grade, i64>";
    for (lambda, column, input) in [
        ("a == a", 52, TUPLE),
        ("a == a", 52, "tuple<Grade, i64>?"),
        ("same(a, a)", 50, TUPLE),
        ("splat(1, 1, (a, 2))", 50, TUPLE),
        ("splat(a, a, (1, 2))", 50, TUPLE),
        ("pick((a, 1))", 50, TUPLE),
    ] {
        let body = format!(
            "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ eq_(T, T) -> bool }} => a == b\n\
             operator pick<T>(tag: T) -> bool\n\
             impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires each T in types(Ps) {{ eq_(T, T) -> bool }} => true\n\
             const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
             operator chosen<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n\
             impl const fn chosen(f: const fn({input}) -> bool, x: i64) -> i64 => 1\n\
             impl const fn chosen(f: const fn(i64) -> bool, x: i64?) -> i64 => 2\n\
             const fn probe(x: i64) -> i64 => chosen(fn(a) => {lambda}, x)\n"
        );
        let crossed = module(&format!("{}{body}", callback_grade(true)));
        assert_eq!(
            without_ties(&crossed),
            [format!(
                "m.hgl:15:{column} operator/operator.no_candidate OPS-2, GEN-5"
            )],
            "{lambda}\n{}",
            crossed.report
        );
        let declared = module(&format!("{}{body}", callback_grade(false)));
        assert_eq!(declared.summary(), NONE, "{lambda}\n{}", declared.report);
        assert_eq!(
            common::selected(&declared, "probe"),
            [format!("chosen(const fn({input}) -> bool, i64)")],
            "{lambda} {input}"
        );
    }
}

/// FN-17, GEN-17, OPS-2: in a lambda kept against a reflected template,
/// a direct call or comparison is checked once the lambda is: `p == p`,
/// `same(p, p)`, a call of a function with a type pack and of an operator
/// candidate with one report the crossed `Grade` once, at `==`'s symbol
/// or the call, for a keyed function, a keyed public operator and a
/// fixed receiver; with one equality all are accepted (Astra r18 1). A
/// `==` written in a comment between the operands is not the symbol
/// (Astra r18 round 2, 6).
#[test]
fn a_kept_lambdas_direct_call_is_checked() {
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for (lambda, column) in [
            ("p == p", 84),
            // LEX-21: the symbol is its token, not a `==` in a comment.
            ("p /* == */ == p", 93),
            ("same(p, p)", 82),
            // Calls nested in calls are each kept, and each part is
            // reported once, at the call that compares it.
            ("idb(idb(idb(same(p, p))))", 94),
            ("splat(1, 1, (p, 2))", 82),
            ("pick((p, 1))", 82),
        ] {
            for (receiver, line) in [
                (
                    "const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    14,
                ),
                (
                    "operator keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool\n\
                     impl const fn keep<...Ps>(f: const fn(...{Ps}) -> bool, x: Ps[key]) -> bool => true\n",
                    15,
                ),
                (
                    "const fn keep(f: const fn(tuple<Grade, i64>) -> bool, x: tuple<Grade, i64>) -> bool => f(x)\n",
                    14,
                ),
            ] {
                let source = format!(
                    "struct Grade {{\n    rank: i64\n}}\n\
                     {equality}\
                     const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                     const fn idb(b: bool) -> bool => b\n\
                     const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ eq_(T, T) -> bool }} => a == b\n\
                     operator pick<T>(tag: T) -> bool\n\
                     impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires each T in types(Ps) {{ eq_(T, T) -> bool }} => true\n\
                     const key: str = \"p\"\n\
                     {receiver}\
                     const fn probe(x: tuple<Grade, i64>) -> bool => keep(fn(p: tuple<Grade, i64>) => {lambda}, x)\n"
                );
                let checked = module(&source);
                let expected = if crossed {
                    vec![format!(
                        "m.hgl:{line}:{column} operator/operator.no_candidate OPS-2, GEN-5"
                    )]
                } else {
                    vec![]
                };
                assert_eq!(
                    without_ties(&checked),
                    expected,
                    "{source}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// OPS-2, GEN-16, GEN-10: a declared equality reached as a part, `Box<T>`
/// inside a tuple, reaches the parts of the structural `==` that answers
/// its requirements over a type pack's members, as it does compared
/// whole: `pick`'s member `tuple<Grade, i64>` is reported at both
/// (Astra r18 2). So too where the declared equality has the type pack
/// itself, `eq_<...Ps>(Box<tuple<...Ps>>, ...)` requiring `eq_(U, U)` of
/// each member: the walk answers it with its pack, as the whole
/// comparison does (Astra r18 round 2, 2).
#[test]
fn a_declared_part_equality_reaches_a_packs_members() {
    for (equality, line_whole) in [
        (
            "impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool requires pick(T) -> bool => true\n",
            68,
        ),
        (
            "impl const fn eq_<...Ps>(lhs: Box<tuple<...Ps>>, rhs: Box<tuple<...Ps>>) -> bool requires each U in types(Ps) { eq_(U, U) -> bool } => true\n",
            68,
        ),
    ] {
        let checked = module(&format!(
            "{PACK_GRADE}\
             operator pick<T>(tag: T) -> bool\n\
             impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires each T in types(Ps) {{ eq_(T, T) -> bool }} => true\n\
             struct Box<T> {{\n    value: T\n}}\n\
             {equality}\
             const fn whole(a: Box<tuple<tuple<Grade, i64>, i64>>) -> bool => a == a\n\
             const fn inside(a: Box<tuple<tuple<Grade, i64>, i64>>) -> bool => (a, 1) == (a, 1)\n"
        ));
        assert_eq!(
            without_ties(&checked),
            [
                format!("m.hgl:13:{line_whole} operator/operator.no_candidate OPS-2, GEN-5"),
                "m.hgl:14:74 operator/operator.no_candidate OPS-2, GEN-5".to_string(),
            ],
            "{equality}\n{}",
            checked.report
        );
    }
}

/// GEN-10, GEN-15, GEN-17, OPS-2: a requirement of every member written
/// over `arg_keys(Ps)`, `eq_(Ps[k], Ps[k])`, or in an `each` nested in
/// one, is answered for the part check; and a requirement that spells
/// the pack, `eq_(tuple<...Ps>, tuple<...Ps>)`, is read with the pack's types,
/// as admission reads it (Astra r18 3, 4).
#[test]
fn a_member_requirement_by_key_nested_or_spelling_the_pack_is_checked() {
    for (declared, call, column) in [
        (
            "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each k in arg_keys(Ps) { eq_(Ps[k], Ps[k]) -> bool } => a == b\n",
            "const fn probe(x: tuple<Grade, i64>) -> bool => splat(1, 1, (x, 2))\n",
            49,
        ),
        (
            "const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) { each V in types(Ps) { eq_(V, V) -> bool } } => a == b\n",
            "const fn probe(x: tuple<Grade, i64>) -> bool => splat(1, 1, (x, 2))\n",
            49,
        ),
        (
            "operator pick<T>(tag: T) -> bool\n\
             impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires eq_(tuple<...Ps>, tuple<...Ps>) -> bool => true\n",
            "const fn probe(x: Grade) -> bool => pick((x, 1))\n",
            37,
        ),
    ] {
        let source = format!("{PACK_GRADE}{declared}{call}");
        let line = source.lines().count() + 1;
        let checked = module(&source);
        assert_eq!(
            without_ties(&checked),
            [format!(
                "m.hgl:{line}:{column} operator/operator.no_candidate OPS-2, GEN-5"
            )],
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-3, ERR-9, OPS-2: a call whose `requires` does not hold reports
/// that alone, whether the part a structural `==` would reach is one of
/// its own scalar requirement or one of a pack candidate answering it;
/// where it holds, that part is reported (Astra r18 5). So too where
/// the unmet  is of a type naming the caller's own parameter,
/// reported with no rejected instance behind it (Astra r18 round 2, 4).
#[test]
fn a_rejected_call_reports_no_part_its_answers_reach() {
    let pick = "operator pick<T>(tag: T) -> bool\n\
                impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires each T in types(Ps) { eq_(T, T) -> bool } => true\n";
    for (declared, call, expected, column) in [
        (
            format!("{pick}const fn outer<U>(a: U) -> bool requires pick(U) -> bool && judge(U) -> bool => pick(a)\n"),
            "const fn probe(x: tuple<Grade, i64>) -> bool => outer((x, 1))\n",
            "constraint/requires.unmet GEN-3",
            49,
        ),
        (
            format!("{pick}const fn outer<U>(a: U) -> bool requires pick(U) -> bool => pick(a)\n"),
            "const fn probe(x: tuple<Grade, i64>) -> bool => outer((x, 1))\n",
            "operator/operator.no_candidate OPS-2, GEN-5",
            49,
        ),
        (
            "const fn outer<U>(a: U) -> bool requires eq_(U, U) -> bool && judge(U) -> bool => a == a\n".to_string(),
            "const fn probe(x: tuple<Grade, i64>) -> bool => outer(x)\n",
            "constraint/requires.unmet GEN-3",
            49,
        ),
        // A requirement on a type that names the caller's parameter fails
        // with no rejected instance: this reading's verdict gates it.
        (
            format!("{pick}const fn outer<U, V>(a: U, v: V) -> bool requires pick(U) -> bool && V in {{i64, f64}} => true\n"),
            "const fn probe<W>(x: tuple<Grade, i64>, w: W) -> bool => outer((x, 1), w)\n",
            "constraint/requires.unmet GEN-7",
            58,
        ),
    ] {
        let source = format!("{PACK_GRADE}{declared}{call}");
        let line = source.lines().count() + 1;
        let checked = module(&source);
        assert_eq!(
            without_ties(&checked),
            [format!("m.hgl:{line}:{column} {expected}")],
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-13d, GEN-16, OPS-2: a declared equality whose requirement makes
/// a new type at each step, `Box<T>` requiring `pick(tuple<T, T>)`, whose
/// `pick` requires `==` of a tuple holding a `Box` of the member in a
/// `list<U>` (one heavier each step) or a `tuple<U, U>` (twice as heavy),
/// is stopped as it grows and reported once at the comparison, not walked
/// without end by the part check, nor reported as a part with no equality
/// (Astra r18 round 2, 1; round 3, 1).
#[test]
fn a_declared_part_equality_that_grows_is_bounded() {
    for grown in ["list<U>", "tuple<U, U>", "tuple<U, U, U, U>"] {
        let checked = module(&format!(
            "operator pick<T>(tag: T) -> bool\n\
             impl const fn pick<...Ps>(tag: tuple<...Ps>) -> bool requires each U in types(Ps) {{ eq_(tuple<Box<{grown}>, i64>, tuple<Box<{grown}>, i64>) -> bool }} => true\n\
             struct Box<T> {{\n    value: T\n}}\n\
             impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool requires pick(tuple<T, T>) -> bool => true\n\
             const fn probe(a: Box<i64>) -> bool => a == a\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:8:42 type/generic.instance_limit GEN-13"],
            "{grown}\n{}",
            checked.report
        );
    }
}

/// CTRL-12, FN-17, GEN-3, EXPR-5, OPS-2: a field loop's direct call is
/// judged for each field's reading, whichever field is declared first:
/// where `same(item, item)` of an `i64` field is rejected, by its
/// `requires`, or by its second argument not fitting a `tuple<Grade,
/// i64>`, the call for the `tuple<Grade, i64>` field still reports its
/// crossed `Grade`; and where the other reading is told only to be unknown
/// for a parameter of the caller's own, its report left out as a repeat,
/// that reading is rejected all the same, so no part is reported beside
/// it (Astra r18 round 2, 5; round 3, 2, 3).
#[test]
fn a_field_loop_rejection_is_of_its_reading() {
    // The declaration of `same`, the caller's signature, the call, and
    // the reports of the `i64` reading, which are in both orders; and
    // the part of the `tuple<Grade, i64>` reading reported, as `crossed`.
    type Case = (
        &'static str,
        &'static str,
        &'static str,
        &'static [(u32, &'static str)],
        bool,
    );
    let cases: [Case; 8] = [
        (
            "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool && judge(U) -> bool => a == b\n",
            "x: Mixed",
            "same(item, item)",
            &[(21, "constraint/requires.unmet GEN-3")],
            true,
        ),
        (
            "const fn same<U>(a: U, b: tuple<Grade, i64>) -> bool requires eq_(U, U) -> bool => true\n",
            "x: Mixed",
            "same(item, item)",
            &[(32, "type/type.mismatch EXPR-5")],
            true,
        ),
        // Both readings give the callee the same generic arguments; only
        // the `i64` one fails its second argument (round 3, 2).
        (
            "const fn same<U>(a: U, b: tuple<Grade, i64>) -> bool requires eq_(U, U) -> bool => true\n",
            "x: Mixed",
            "same(p.a, item)",
            &[(31, "type/type.mismatch EXPR-5")],
            true,
        ),
        // The error is inside an argument, a call of its own: it rejects
        // that call, and leaves `same` as it was written (round 5, 1).
        (
            "const fn pass_pair(v: tuple<Grade, i64>) -> tuple<Grade, i64> => v\n\
             const fn same<U>(a: U, b: tuple<Grade, i64>) -> bool requires eq_(U, U) -> bool => true\n",
            "x: Mixed",
            "same(p.a, pass_pair(item))",
            &[(41, "type/type.mismatch EXPR-5")],
            true,
        ),
        // The inner call is rejected by its `requires` for the `i64` field
        // alone, and the error is at the argument's own span: it is the
        // inner call's, so `same` is rejected for that reading only, and
        // the `tuple<Grade, i64>` field still reports its part (round 6).
        (
            "const fn pass_pair<V>(a: tuple<Grade, i64>, v: V) -> tuple<Grade, i64> requires judge(V) -> bool => a\n\
             const fn same<U>(a: U, b: tuple<Grade, i64>) -> bool requires eq_(U, U) -> bool => true\n",
            "x: Mixed",
            "same(p.a, pass_pair(p.a, item))",
            &[(31, "constraint/requires.unmet GEN-3")],
            true,
        ),
        // The inner call is rejected for the `tuple<Grade, i64>` field, and
        // keeps its `i64` result, which does not fit `U` there: that is
        // `same`'s own report, at the argument's span as the inner call's
        // is, so the reading is rejected, and no part is reported
        // (round 7).
        (
            "const fn pass_i(v: i64) -> i64 => v\n\
             const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => true\n",
            "x: Mixed",
            "same(item, pass_i(item))",
            &[
                (32, "type/type.mismatch EXPR-5"),
                (39, "type/type.mismatch EXPR-5"),
            ],
            false,
        ),
        // The reading with the part is the one that does not fit.
        (
            "const fn same<U>(a: U, b: i64) -> bool requires eq_(U, U) -> bool => true\n",
            "x: Mixed",
            "same(item, item)",
            &[(32, "type/type.mismatch EXPR-5")],
            false,
        ),
        (
            "const fn same<U, V>(a: U, v: V) -> bool requires judge(U) -> bool && eq_(U, U) -> bool && V in {i64, f64} => true\n",
            "x: Mixed, w: W",
            "same(item, w)",
            &[(21, "constraint/requires.unmet GEN-N")],
            false,
        ),
    ];
    for crossed in [true, false] {
        let equality = if crossed {
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        } else {
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
        };
        for fields in [
            "    a: tuple<Grade, i64>\n    b: i64\n",
            "    b: i64\n    a: tuple<Grade, i64>\n",
        ] {
            for (same, parameters, call, rejected, parts) in cases {
                let generic = if parameters.contains("W") { "<W>" } else { "" };
                let source = format!(
                    "struct Grade {{ rank: i64 }}\n\
                     {equality}\
                     operator judge<T>(a: T) -> bool\n\
                     impl const fn judge(a: tuple<Grade, i64>) -> bool => true\n\
                     {same}\
                     struct Mixed {{\n{fields}}}\n\
                     const key: str = \"p\"\n\
                     const fn keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
                     const fn probe{generic}({parameters}) -> bool => keep(fn(p: Mixed) -> bool {{\n    \
                     var all_equal = true\n    \
                     for k, item in p {{\n        \
                     all_equal = {call} && all_equal\n    \
                     }}\n    \
                     return all_equal\n\
                     }}, x)\n"
                );
                let checked = module(&source);
                let line = source.lines().count() - 2;
                let mut summary = without_ties(&checked);
                summary.sort();
                let mut expected: Vec<String> = rejected
                    .iter()
                    .map(|(column, report)| {
                        // The first reading to report decides the rule: the
                        // `i64` one fails `judge` (GEN-3), the tuple one
                        // is not known to hold (GEN-7).
                        let rule = if fields.starts_with("    b") {
                            "GEN-3"
                        } else {
                            "GEN-7"
                        };
                        format!("m.hgl:{line}:{column} {}", report.replace("GEN-N", rule))
                    })
                    .collect();
                if crossed && parts {
                    expected.push(format!(
                        "m.hgl:{line}:21 operator/operator.no_candidate OPS-2, GEN-5"
                    ));
                }
                expected.sort();
                assert_eq!(summary, expected, "{source}\n{}", checked.report);
            }
        }
    }
}

/// EXPR-19: "A symbol is the call of its identity, an operator of core",
/// and its "operands are read as that call's arguments are"; TYPE-14: a
/// `null` is a value of a `T?` alone.
/// Only a presence check, a bare `==` or `!=`, takes a written `null` as
/// it stands: beside any other symbol, or a configured `==`, it is an
/// argument like another, and no candidate of core's takes it (#2303).
#[test]
fn a_written_null_is_an_operand_like_another_outside_a_presence_check() {
    let checked = module(concat!(
        "const fn all(i: i64, f: f64, s: str, n: i64?) {\n",
        "    let a = i + null\n",
        "    let b = null * i\n",
        "    let c = i < null\n",
        "    let d = i <=> null\n",
        "    let e = s + null\n",
        "    let g = n + null\n",
        "    let h = i + (null)\n",
        "    let j = i /{zero: .ieee} null\n",
        "    let k = f =={abs: 1.0} null\n",
        "    var x = i\n",
        "    x += null\n",
        "}\n",
        "fn graph(i: i64) -> i64 => i + null\n",
        "fn node(i: i64) -> i64 { when { return i + null } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:15 operator/operator.no_candidate OPS-1",
            "m.hgl:4:18 operator/operator.no_candidate OPS-1",
            "m.hgl:5:15 operator/operator.no_candidate OPS-2",
            "m.hgl:6:15 operator/operator.no_candidate OPS-2",
            "m.hgl:7:15 operator/operator.no_candidate OPS-1",
            "m.hgl:8:15 operator/operator.no_candidate OPS-1",
            "m.hgl:9:15 operator/operator.no_candidate OPS-1",
            "m.hgl:10:15 operator/operator.no_candidate OPS-1",
            "m.hgl:11:15 operator/operator.no_candidate OPS-2",
            "m.hgl:13:7 operator/operator.no_candidate OPS-1",
            "m.hgl:15:30 operator/operator.no_candidate OPS-1",
            "m.hgl:16:42 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );

    let admitted = module(concat!(
        "struct P { x: i64 }\n",
        "impl const fn add_(lhs: P, rhs: i64?) -> P => P(x: lhs.x + 1)\n",
        "const fn all(p: P, i: i64?) {\n",
        "    let a = i == null\n",
        "    let b = null != i\n",
        "    let c = (null) == i\n",
        "    let d = p + null\n",
        "}\n",
    ));
    assert_eq!(admitted.summary(), NONE, "{}", admitted.report);
}

/// TYPE-14, EXPR-19: beside an operand that is never null, `i == null` for
/// an `i64`, `null` is an argument of `eq_`, and no candidate takes it
/// (#2303, #2233 point 15). UNIT-8, GEN-7: a generic parameter is no
/// nullable, whatever a call gives it, so the body rejects where it is
/// declared, with a call or without.
#[test]
fn a_presence_check_of_a_value_that_is_never_null_is_rejected() {
    let checked = module(concat!(
        "struct P { x: i64 }\n",
        "struct Box<T> { v: T }\n",
        "const fn all(i: i64, s: str, p: P, l: list<i64>) {\n",
        "    let a = i == null\n",
        "    let b = null != i\n",
        "    let c = (i) == (null)\n",
        "    let d = s != null\n",
        "    let e = p == null\n",
        "    let f = p.x == null\n",
        "    let g = l == null\n",
        "}\n",
        "fn graph(i: i64) -> bool => i == null\n",
        "fn node(i: i64) -> bool { when { return i == null } }\n",
        "const fn generic<T>(x: T) -> bool => x == null\n",
        "const fn left<T>(x: T) -> bool => null != x\n",
        "const fn stated<T>(x: T) -> bool requires eq_(T, T) -> bool => x == null\n",
        "const fn parts<T>(b: Box<T>, l: list<T>) {\n",
        "    let a = b.v == null\n",
        "    let c = l == null\n",
        "}\n",
        "const fn member<...Ts, const k: i64>(x: Ts[k]) -> bool => x == null\n",
        "fn wired<T>(x: T) -> bool => x == null\n",
        "fn hook<T>(x: T) -> bool { when { return x == null } }\n",
        "const fn given(n: i64?) -> bool => generic(n)\n",
    ));
    let rejected = "operator/operator.no_candidate OPS-2";
    assert_eq!(
        checked.summary(),
        [
            "5:15", "6:18", "7:17", "8:15", "9:15", "10:17", "11:15", "13:31", "14:43", "15:40",
            "16:40", "17:66", "19:17", "20:15", "22:61", "23:32", "24:44",
        ]
        .map(|at| format!("m.hgl:{at} {rejected}")),
        "{}",
        checked.report
    );

    // A `T?`, one a test has refined among them (ERR-12), a result and a
    // checked temporal read, as their `T?` (ERR-14, ERR-15), an `any`,
    // and what an operator gives in a generic body, which an instance's
    // candidate may give as a `T?` (GEN-7).
    let admitted = module(concat!(
        "const fn all(r: result<i64, error>, a: any, n: i64?) {\n",
        "    let b = n == null\n",
        "    let c = r == null\n",
        "    let d = a == null\n",
        "}\n",
        "const fn refined(n: i64?) -> bool {\n",
        "    if n == null { return false }\n",
        "    return n != null\n",
        "}\n",
        "fn child(parts: list<i64, 2>, at: i64) -> bool {\n",
        "    when { return parts[at] == null }\n",
        "}\n",
        "fn gaps(values: list<i64>) -> bool { when { return values == null } }\n",
        "fn window(r: rolling_window<i64, 3, 2>) -> bool { when { return r == null } }\n",
        "fn ticked(i: i64) -> bool { when { return delta_value(i) == null } }\n",
        "const fn absent<T>(x: T?) -> bool => x == null\n",
        "const fn plain(i: i64) -> bool => absent(i)\n",
        "const fn either(n: i64?) -> bool => absent(n)\n",
        "operator pick<T>(x: T) -> i64?\n",
        "impl const fn pick<T>(x: T) -> i64 => 5\n",
        "impl const fn pick(x: i64) -> i64? => null\n",
        "const fn picked<T>(x: T) -> bool => pick(x) == null\n",
        "const fn picks(i: i64) -> bool => picked(i)\n",
    ));
    assert_eq!(admitted.summary(), NONE, "{}", admitted.report);
}

/// GEN-7 (I3), TYPE-14: where what is compared with `null` is what an
/// operator gives in a generic body, each instance compares the type its
/// selected candidate gives: `picked(1)` selects the `i64?` and `picked("s")`
/// the `i64`, which is never null.
#[test]
fn an_instance_judges_the_null_beside_what_its_candidate_gives() {
    let checked = module(concat!(
        "operator pick<T>(x: T) -> i64?\n",
        "impl const fn pick<T>(x: T) -> i64 => 5\n",
        "impl const fn pick(x: i64) -> i64? => null\n",
        "const fn picked<T>(x: T) -> bool => pick(x) == null\n",
        "const fn left<T>(x: T) -> bool => null != pick(x)\n",
        "fn wired<T>(x: T) -> bool => pick(x) == null\n",
        "const fn admits(i: i64) -> bool => picked(i) || left(i)\n",
        "fn graph_admits(i: i64) -> bool => wired(i)\n",
        "const fn rejects(s: str) -> bool => picked(s) || left(s)\n",
        "fn graph_rejects(s: str) -> bool => wired(s)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["10:37", "10:50", "11:37"]
            .map(|at| format!("m.hgl:{at} operator/operator.no_candidate OPS-2")),
        "{}",
        checked.report
    );
}

/// EXPR-19, EXPR-10: a configured `==` is no presence check, so the `T?`
/// beside its `null` is an argument as the `null` is: core's candidate with
/// `abs` takes neither, and one a program declares for the pair is selected
/// as by its name.
#[test]
fn a_configured_comparison_of_a_nullable_with_null_is_a_call() {
    let checked = module(concat!(
        "const fn symbol(n: f64?) -> bool => n =={abs: 1.0} null\n",
        "const fn flipped(n: f64?) -> bool => null !={abs: 1.0} n\n",
        "const fn named(n: f64?) -> bool => eq_{abs: 1.0}(n, null)\n",
        "fn wired(n: f64?) -> bool => n =={abs: 1.0} null\n",
    ));
    assert_eq!(
        checked
            .summary()
            .iter()
            .filter(|line| line.contains("operator/operator.no_candidate"))
            .count(),
        4,
        "{}",
        checked.report
    );

    let declared = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<const flavor: i64>(a: Grade?, b: Grade?) -> bool => flavor == 1\n",
        "const fn symbol(a: Grade?) -> bool => a =={flavor: 1} null\n",
        "const fn named(a: Grade?) -> bool => eq_{flavor: 1}(a, null)\n",
    ));
    assert_eq!(declared.summary(), NONE, "{}", declared.report);
    let selected = common::selected(&declared, "named");
    assert_eq!(selected.len(), 1, "{selected:?}");
    assert_eq!(common::selected(&declared, "symbol"), selected);
}

/// OPS-2, TYPE-3: a `Fill?` beside an `Event?` is compared as the `Event?`
/// it is a value of, so only what `==` selects for `Event` is asked. The
/// crossed candidates that leave `Fill`'s `Grade` with no equality reject
/// two `Fill?`s and not that pair.
#[test]
fn a_widened_pair_is_compared_as_the_ancestor() {
    let checked = module(concat!(
        "struct Grade {\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "abstract struct Event { id: i64 }\n",
        "struct Fill: Event { grade: Grade }\n",
        "const fn both(fill: Fill?, event: Event?) -> bool => event == fill\n",
        "const fn flipped(fill: Fill?, event: Event?) -> bool => fill != event\n",
        "const fn plain(fill: Fill, event: Event?) -> bool => event == fill\n",
        "const fn own(a: Fill?, b: Fill?) -> bool => a == b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:12:47 operator/operator.no_candidate OPS-2, GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5, EXPR-19: a candidate a program declares for the pair takes the
/// `null` beside a value that is never null, as the named call's does.
#[test]
fn a_declared_candidate_takes_a_null_beside_a_plain_value() {
    let checked = module(concat!(
        "struct P { x: i64 }\n",
        "impl const fn eq_(lhs: P, rhs: i64?) -> bool => lhs.x == 7\n",
        "const fn symbol(p: P) -> bool => p == null\n",
        "const fn named(p: P) -> bool => eq_(p, null)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for name in ["symbol", "named"] {
        assert_eq!(common::selected(&checked, name), ["eq_(P, i64?)"], "{name}");
    }
}

/// OPS-2, EXPR-9: a written list, set or dictionary beside a `T?` is read as
/// its T, `[]` among them, on either side (#1756). Beside a value of another
/// type an empty one still has no type.
#[test]
fn a_written_collection_beside_a_nullable_is_read_as_its_payload() {
    let checked = module(concat!(
        "const fn left(xs: list<i64>?) -> bool => xs == [] || xs != [1, 2]\n",
        "const fn right(xs: list<i64>?) -> bool => [] == xs || [1, 2] != xs\n",
        "const fn members(xs: set<i64>?) -> bool => xs == {,} || {1,} == xs\n",
        "const fn entries(xs: dict<str, i64>?) -> bool => xs == {:} || {\"a\": 1} == xs\n",
        "const fn other(x: i64?) -> bool => x == []\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:41 type/sequence.context_type EXPR-9"],
        "{}",
        checked.report
    );
}

/// OPS-2, TYPE-14, GEN-2e: a constructor beside a `T?`, on either side of `==`
/// or `!=`, is read as the T, as a tuple written out is (#2437). One that is no
/// value of it still rejects, and so does one on the left of a plain T, which
/// decides the type itself (GEN-2b).
#[test]
fn a_constructor_beside_a_nullable_takes_its_payload() {
    let check = |operand: &str, held: &str| {
        module(&format!(
            "struct Box<T> {{ value: T }}\n\
             const fn make<T>(a: T) -> Box<T> => Box<T>(value: a)\n\
             const fn right(count: i64, p: {held}) -> bool => p == {operand}\n\
             const fn left(count: i64, p: {held}) -> bool => {operand} != p\n"
        ))
    };
    for operand in [
        "Box(value: 1)",
        "(Box(value: 1))",
        "make(1)",
        "Box(value: 1.5)",
    ] {
        let checked = check(operand, "Box<f64>?");
        assert!(checked.findings.is_empty(), "{operand}: {}", checked.report);
    }
    for (operand, held, rejected) in [
        ("Box(value: \"a\")", "Box<f64>?", 2),
        ("Box(value: count)", "Box<f64>?", 2),
        ("Box<i64>(value: 1)", "Box<f64>?", 2),
        ("Box(value: 1)", "Box<f64>", 1),
    ] {
        let checked = check(operand, held);
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes,
            vec!["operator/operator.no_candidate"; rejected],
            "{operand}: {}",
            checked.report
        );
    }
}

/// CTRL-10, TYPE-14, ERR-12: in value code, and under a condition known
/// while the graph is built, a test against null needs no payload type.
#[test]
fn an_ordinary_null_only_operand_needs_no_type_beside_null() {
    let checked = module(concat!(
        "const fn code(gate: bool) -> bool => (if gate { null } else { null }) == null\n",
        "const fn left(gate: bool) -> bool => (if gate { return false }) == null\n",
        "fn hook(gate: bool) -> bool { when { return (if gate { null } else { null }) == null } }\n",
        "fn wired(const gate: bool) -> bool => (if gate { null } else { null }) == null\n",
        "fn block() -> bool => ({ null }) == null\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// CTRL-3, CTRL-13, TYPE-14: under a temporal condition the `if` is a
/// connection, and a connection has a type. With only nulls and returns in
/// its branches nothing gives it one. One that returns with no `else` never
/// ticks while the condition is false, so it is no null either (#4159).
#[test]
fn a_connection_of_nulls_alone_has_no_type_beside_null() {
    for operand in [
        "if gate { null } else { null }",
        "if gate { null }",
        "if gate { return false }",
        "if gate { return false } else { null }",
        "{ if gate { null } else { null } }",
    ] {
        for comparison in [
            format!("({operand}) == null"),
            format!("null != ({operand})"),
        ] {
            let checked = module(&format!("fn wired(gate: bool) -> bool => {comparison}\n"));
            let codes: Vec<_> = checked.findings.iter().map(|found| &*found.code).collect();
            assert_eq!(
                codes,
                ["type/null.context_type"],
                "{comparison}: {}",
                checked.report
            );
        }
    }
}
