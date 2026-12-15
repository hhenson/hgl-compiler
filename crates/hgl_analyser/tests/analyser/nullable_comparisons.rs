//! The analyser against `==` and `!=` with a nullable operand, and the
//! equality it records for each part of a value core's structural `==`
//! compares: core's OPS-2, with the language's TYPE-14 (#1748, #1749).
//! Each test cites the rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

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
