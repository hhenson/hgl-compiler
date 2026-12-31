//! GEN-7l: a rule that rejects a constant for its value is applied in the
//! instance, where a generic argument decides the value, with the code the
//! constant written out has and at the call that makes the instance
//! (GEN-7p).

use crate::common::module;

/// EXPR-9: a key and a member that repeat another for the argument given.
#[test]
fn a_repeated_key_or_member_is_judged_in_the_instance() {
    let checked = module(concat!(
        "const fn names<const K: i64>() -> dict<i64, str> => {1: \"one\", K: \"other\"}\n",
        "const fn members<const K: i64>() -> set<i64> => {1, K + 1}\n",
        "const fn named() -> dict<i64, str> => names<1>()\n",
        "const fn listed() -> set<i64> => members<0>()\n",
        "const fn apart() -> dict<i64, str> => names<2>()\n",
        "const fn distinct() -> set<i64> => members<1>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:39 type/dict.duplicate_key EXPR-9",
            "m.hgl:5:34 type/set.duplicate_member EXPR-9",
        ],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("names<1>"), "{}", checked.report);
}

/// TYPE-7: a number and a name that are no member of the enum, returned,
/// bound and written as a `switch` label.
#[test]
fn a_member_that_does_not_exist_is_judged_in_the_instance() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "const fn side<const K: i64>() -> Side => Side(K)\n",
        "const fn called<const K: str>() -> Side {\n    let s = Side(K)\n    return s\n}\n",
        "const fn labelled<const K: i64>(s: Side) -> i64 {\n",
        "    switch s {\n        case Side(K): return 1\n        default: return 2\n    }\n}\n",
        "const fn number() -> Side => side<7>()\n",
        "const fn name() -> Side => called<\"hold\">()\n",
        "const fn label(s: Side) -> i64 => labelled<7>(s)\n",
        "const fn good(s: Side) -> i64 => if side<2>() == called<\"buy\">() { 1 } else { labelled<1>(s) }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:30 name/member.unknown TYPE-7",
            "m.hgl:15:28 name/member.unknown TYPE-7",
            "m.hgl:16:35 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// TIME-8: a wake's duration, also through a second generic function, and
/// zero in `start`, which is admitted.
#[test]
fn a_wake_is_judged_in_the_instance() {
    let checked = module(concat!(
        "fn tick<const D: duration>(b: bool) -> bool {\n    inject alarm\n",
        "    when modified(b) { schedule(alarm, D) }\n    when scheduled() { return true }\n}\n",
        "fn first<const D: duration>(b: bool) -> bool {\n    inject alarm\n",
        "    start { schedule(alarm, D) }\n    when scheduled() { return true }\n}\n",
        "fn through<const D: duration>(b: bool) -> bool => tick<D>(b)\n",
        "fn below(b: bool) -> bool => tick<-1s>(b)\n",
        "fn zero(b: bool) -> bool => tick<0us>(b)\n",
        "fn passed(b: bool) -> bool => through<-1s>(b)\n",
        "fn early(b: bool) -> bool => first<-1s>(b)\n",
        "fn good(b: bool) -> bool => tick<1s>(b)\n",
        "fn begin(b: bool) -> bool => first<0us>(b)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:30 type/schedule.duration_bounds TIME-8",
            "m.hgl:14:29 type/schedule.duration_bounds TIME-8",
            "m.hgl:15:31 type/schedule.duration_bounds TIME-8",
            "m.hgl:16:30 type/schedule.duration_bounds TIME-8",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-7, EXPR-5: a tuple's index selects the element's type, and the
/// place that reads or is assigned the element is checked with it.
#[test]
fn a_tuple_index_is_judged_in_the_instance() {
    let checked = module(concat!(
        "const fn whole<const N: i64>(row: tuple<f64, str>) -> i64 => row[N]\n",
        "const fn replaced<const N: i64>(row: tuple<i64, str>) -> i64 {\n",
        "    var next = row\n    next[N] = 2.9\n    return next[0]\n}\n",
        "const fn past<const N: i64>(row: tuple<i64, i64>) -> i64 => row[N + 1]\n",
        "fn wired<const N: i64>(row: tuple<f64, str>) -> i64 => row[N]\n",
        "const fn mixed<const N: i64>(row: tuple<i64, i64>) -> i64 => row[N] * 10 + row[N + 1]\n",
        "const fn cut() -> i64 => whole<0>((7.9, \"a\"))\n",
        "const fn stored() -> i64 => replaced<0>((7, \"a\"))\n",
        "const fn outside() -> i64 => past<1>((7, 8))\n",
        "fn composed(row: tuple<f64, str>) -> i64 => wired<0>(row)\n",
        "const fn good() -> i64 => mixed<0>((1, 2)) + past<0>((7, 8))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:26 type/type.mismatch EXPR-5",
            "m.hgl:12:29 type/type.mismatch EXPR-5",
            "m.hgl:13:30 type/tuple.index EXPR-7",
            "m.hgl:14:45 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9, EXPR-7: an index whose evaluation fails is `constant.failure`,
/// written out or in the instance, read or assigned, and one with a
/// position outside the tuple is `tuple.index`. A module's constant that
/// fails is reported where it is declared alone.
#[test]
fn a_tuple_index_that_fails_is_a_constant_failure() {
    let checked = module(concat!(
        "const fn divided(row: tuple<i64, str>) -> bool => row[1 // 0]\n",
        "const fn past(row: tuple<i64, str>) -> bool => row[9223372036854775807 + 1]\n",
        "const fn stored(row: tuple<i64, str>) -> i64 {\n",
        "    var next = row\n    next[1 // 0] = 2.5\n    return next[0]\n}\n",
        "fn wired(row: tuple<i64, str>) -> i64 => row[1 // 0]\n",
        "const fn given<const N: i64>(row: tuple<i64, i64>) -> i64 => row[1 // N]\n",
        "const fn fails() -> i64 => given<0>((1, 2))\n",
        "const fn good() -> i64 => given<1>((1, 2))\n",
        "const fn outside(row: tuple<i64, i64>) -> i64 => row[1 + 1]\n",
        "const C: i64 = 1 // 0\n",
        "const fn named(row: tuple<i64, i64>) -> i64 => row[C]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:55 type/constant.failure ERR-9",
            "m.hgl:3:52 type/constant.failure ERR-9",
            "m.hgl:6:10 type/constant.failure ERR-9",
            "m.hgl:9:46 type/constant.failure ERR-9",
            "m.hgl:11:28 type/constant.failure ERR-9",
            "m.hgl:13:54 type/tuple.index EXPR-7",
            "m.hgl:14:16 type/constant.failure UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-6, GEN-8, GEN-13: `&&` and `||` of deferred comparisons each have an
/// instance of their own, which keeps the operator and its operands' order.
#[test]
fn connected_boxed_comparisons_keep_their_key_and_order() {
    use super::{NONE, body, first_call, instance_called_by};
    use hgl_analyser::hir::{BinaryOperator, ExprKind, Stmt};
    use hgl_analyser::instance_set::GenericArg;

    let checked = module(
        r#"const fn missing<T>() -> T? => null
const I: i64? = missing<i64>()
const S: str? = missing<str>()
const A: any? = I
const B: any? = S
const C: any? = 1
const fn get_flag<const X: bool>() -> bool => X
const fn negated() -> bool => get_flag<(!(A == B))>()
const fn other() -> bool => get_flag<(A != C)>()
const fn both() -> bool => get_flag<(!(A == B) && (A != C))>()
const fn either() -> bool => get_flag<(!(A == B) || (A != C))>()
const fn turned() -> bool => get_flag<((A != C) && !(A == B))>()"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let key = |name| {
        let (_, _, arguments, _) = first_call(body(&checked, name));
        GenericArg::of(&checked.program, &arguments[0])
            .text()
            .unwrap_or_else(|| panic!("missing key for {name}"))
    };
    let (negated, other) = (key("negated"), key("other"));
    assert_eq!(key("both"), format!("and({negated}, {other})"));
    assert_eq!(key("either"), format!("or({negated}, {other})"));
    assert_eq!(key("turned"), format!("and({other}, {negated})"));

    for (name, expected) in [
        ("both", BinaryOperator::And),
        ("either", BinaryOperator::Or),
    ] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.last()
        else {
            panic!("expected a return from {name}");
        };
        let ExprKind::Binary {
            operator,
            left,
            right,
            ..
        } = &value.kind
        else {
            panic!("expected a connective, got {:?}", value.kind);
        };
        assert_eq!(*operator, expected);
        assert!(matches!(left.kind, ExprKind::Unary { .. }));
        assert!(matches!(
            right.kind,
            ExprKind::Binary {
                operator: BinaryOperator::NotEqual,
                ..
            }
        ));
    }
}

/// EXPR-6, GEN-8, GEN-13, TYPE-14: both calls must read the lifted
/// comparison, with a separate instance for its negation.
#[test]
fn negated_boxed_comparison_keeps_its_key_and_read() {
    use super::{NONE, body, first_call, instance_called_by};
    use hgl_analyser::hir::{BinaryOperator, ExprKind, Stmt, UnaryOperator};
    use hgl_analyser::instance_set::GenericArg;

    let checked = module(
        r#"const fn missing<T>() -> T? => null
const I: i64? = missing<i64>()
const S: str? = missing<str>()
const A: any? = I
const B: any? = S
const fn get_flag<const X: bool>() -> bool => X
const fn same() -> bool => get_flag<(A == B)>()
const fn different() -> bool => get_flag<(!(A == B))>()"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let key = |name| {
        let (_, _, arguments, _) = first_call(body(&checked, name));
        GenericArg::of(&checked.program, &arguments[0])
            .text()
            .unwrap_or_else(|| panic!("missing key for {name}"))
    };
    let comparison = key("same");
    assert_eq!(key("different"), format!("not({comparison})"));

    for name in ["same", "different"] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.last()
        else {
            panic!("expected a return from {name}");
        };
        let comparison = match &value.kind {
            ExprKind::Unary {
                operator: UnaryOperator::Not,
                operand,
            } if name == "different" => operand,
            ExprKind::Binary { .. } if name == "same" => value,
            kind => panic!("expected negation, got {kind:?}"),
        };
        assert!(matches!(
            comparison.kind,
            ExprKind::Binary {
                operator: BinaryOperator::Equal,
                ..
            }
        ));
    }
}
