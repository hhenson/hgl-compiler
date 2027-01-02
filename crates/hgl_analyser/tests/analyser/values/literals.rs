//! The types of literals and operators, by symbol and by name, and what a
//! place expects of a value.

use super::{NONE, call_of, messages};
use crate::common::{body, locals, module};
use hgl_analyser::hir::{BinaryOperator, ExprKind, Form, Stmt, UnaryOperator};

// ---- Literals ----

/// TYPE-1, TYPE-2: each literal has the type its form gives it. LEX-11:
/// "Offset-free date/time is civil, not an implicit UTC instant. A zoned
/// datetime requires an explicit offset."
#[test]
fn a_literal_has_the_type_of_its_form() {
    let checked = module(concat!(
        "const fn literals() {\n",
        "    let whole = 1\n",
        "    let real = 1.5\n",
        "    let text = \"x\"\n",
        "    let flag = true\n",
        "    let span = 5m\n",
        "    let day = @2026-09-03\n",
        "    let clock = @09:30\n",
        "    let civil = @2026-09-03T09:30\n",
        "    let instant = @2026-09-03T09:30Z\n",
        "    let zoned = @2026-09-03T09:30+01:00[Europe/Paris]\n",
        "    let local = @09:30[Europe/Paris]\n",
        "    let zone = @[Europe/Paris]\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "literals"),
        [
            "whole: i64",
            "real: f64",
            "text: str",
            "flag: bool",
            "span: duration",
            "day: date",
            "clock: time",
            "civil: civil_datetime",
            "instant: datetime",
            "zoned: zoned_datetime",
            "local: zoned_time",
            "zone: timezone",
        ]
    );
}

// ---- Operators ----

/// NUM-1: "For i64 operands, `+`, `-`, `*`, `//`, and `%` return i64.
/// Unconfigured mixed i64/f64 and f64 arithmetic returns f64; `/`
/// defaults to f64 ... Unary negation preserves the numeric type."
/// NUM-6's table: a comparison is a bool.
#[test]
fn an_operator_has_the_type_cores_contract_gives() {
    let checked = module(concat!(
        "const fn operators(a: i64, b: f64) {\n",
        "    let sum = a + 2\n",
        "    let mixed = a * b\n",
        "    let real = b - 1.5\n",
        "    let ratio = 7 / 2\n",
        "    let floor = 7 // 2\n",
        "    let rest = a % 2\n",
        "    let minus = -a\n",
        "    let minus_real = -b\n",
        "    let less = a < b\n",
        "    let same = a == 1\n",
        "    let both = a < 1 && !(b >= 2.0) || true\n",
        // OPS-3: `<=>` returns core's `CmpResult`.
        "    let outcome = a <=> b\n",
        "    let joined = \"a\" + \"b\"\n",
        "    let grouped = (a + 1) * 2\n",
        // LEX-7: "the literal 2^63 only as the direct operand of a
        // unary minus", where the two are the least `i64`.
        "    let least = -9223372036854775808\n",
        "}\n",
        "const fn minimum() -> str => -9223372036854775808\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:19:30 type/type.mismatch EXPR-5"]);
    assert_eq!(
        locals(&checked, "operators"),
        [
            "a: i64",
            "b: f64",
            "sum: i64",
            "mixed: f64",
            "real: f64",
            "ratio: f64",
            "floor: i64",
            "rest: i64",
            "minus: i64",
            "minus_real: f64",
            "less: bool",
            "same: bool",
            "both: bool",
            "outcome: CmpResult",
            "joined: str",
            "grouped: i64",
            "least: i64",
        ]
    );
}

/// OPS-1: "The symbol operators admit the operand types of the first
/// table below ... Every other pairing is a source rejection ... An
/// operation that commutes admits its operands in either order; one
/// that does not admits the order shown." OPS-2: which types are
/// ordered, and that equality is between two values of one type.
#[test]
fn an_operator_takes_the_operands_its_contract_admits() {
    let checked = module(concat!(
        "const fn scalars(text: str, span: duration, at: datetime, day: date, clock: time, n: i64, flag: bool) {\n",
        "    let joined = text + text\n",
        "    let longer = span + span\n",
        "    let later = at + span\n",
        "    let also_later = span + at\n",
        "    let civil = day + clock\n",
        "    let apart = at - at\n",
        "    let days = day - day\n",
        "    let twice = 2 * span\n",
        "    let repeated = text * n\n",
        "    let ratio = span / span\n",
        "    let whole = span // span\n",
        "    let half = span / 2\n",
        "    let back = -span\n",
        "    let before = day < day\n",
        "    let same = text == text\n",
        // Pairings the contracts do not admit.
        "    let wrong = span - at\n",
        "    let mixed = text + n\n",
        "    let sum = day + day\n",
        "    let ordered = flag < n\n",
        "    let equal = n == text\n",
        "    let negated = -text\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:22 operator/operator.no_candidate OPS-1",
            "m.hgl:19:22 operator/operator.no_candidate OPS-1",
            "m.hgl:20:19 operator/operator.no_candidate OPS-1",
            "m.hgl:21:24 operator/operator.no_candidate OPS-2",
            "m.hgl:22:19 operator/operator.no_candidate OPS-2",
            "m.hgl:23:19 operator/operator.no_candidate OPS-1",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`-` takes no `duration` and `datetime`",
            "`+` takes no `str` and `i64`",
            "`+` takes no `date` and `date`",
            "`<` takes no `bool` and `i64`",
            "`==` takes no `i64` and `str`",
            "`-` takes no `str`",
        ]
    );
    assert_eq!(
        locals(&checked, "scalars")[7..22],
        [
            "joined: str",
            "longer: duration",
            "later: datetime",
            "also_later: datetime",
            "civil: civil_datetime",
            "apart: duration",
            "days: duration",
            "twice: duration",
            "repeated: str",
            "ratio: f64",
            "whole: i64",
            "half: duration",
            "back: duration",
            "before: bool",
            "same: bool",
        ]
    );
}

/// EXPR-6: the Boolean connectives and `!` are of bools.
#[test]
fn a_boolean_connective_takes_bools() {
    let checked = module(concat!(
        "const fn connectives(a: i64, flag: bool) {\n",
        "    let both = a && flag\n",
        "    let either = flag || 1.5\n",
        "    let not = !a\n",
        "    let fine = !flag && flag\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:16 type/type.mismatch EXPR-5",
            "m.hgl:4:26 type/type.mismatch EXPR-5",
            "m.hgl:5:16 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `i64`, and an operand of `&&` is `bool`",
            "this is `f64`, and an operand of `||` is `bool`",
            "this is `i64`, and the operand of `!` is `bool`",
        ]
    );
}

// ---- What a place expects ----

/// EXPR-5: "An integer literal is an `f64` where one is expected ... A
/// value that has a type is not converted by its place." TYPE-14: "A T
/// is a value where a `T?` is expected. `null` has the nullable type its
/// place expects, and rejects where nothing gives it one ... It does not
/// make null an admitted value of unqualified T."
#[test]
fn a_value_is_of_the_type_its_place_expects() {
    let checked = module(concat!(
        "const fn places(a: i64, b: f64) {\n",
        "    let widened: f64 = 1\n",
        "    let narrowed: i64 = b\n",
        "    let text: str = 1\n",
        "    let absent: i64? = null\n",
        "    let present: i64? = a\n",
        "    let widened_too: f64? = -1\n",
        "    let empty: i64 = null\n",
        "    let whatever: any = a\n",
        // Nothing says which nullable type this is.
        "    let unknown = null\n",
        // A value that has a type is not converted.
        "    let typed: f64 = a\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:25 type/type.mismatch EXPR-5",
            "m.hgl:5:21 type/type.mismatch EXPR-5",
            "m.hgl:9:22 type/type.mismatch TYPE-14",
            "m.hgl:11:19 type/null.context_type TYPE-14",
            "m.hgl:12:22 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `f64`, and the type written for it is `i64`",
            "this is `i64`, and the type written for it is `str`",
            "`null` is no value of `i64`: write `i64?`",
            "`null` has the type its place expects, and nothing here gives one: write the type",
            "this is `i64`, and the type written for it is `f64`",
        ]
    );
    // The integer literal is written down as widened where an `f64` is
    // wanted.
    let Stmt::Declare {
        value: Some(value), ..
    } = &body(&checked, "places").statements[0]
    else {
        panic!("the first statement declares `widened`");
    };
    assert!(matches!(value.kind, ExprKind::Widen(_)));
    assert_eq!(value.ty.to_string(), "f64");
}

/// FN-7: "A `const fn` that declares a result returns a value of that
/// type: `return` with no value rejects there, as `return value` does in
/// a function that declares no result." An arrow body returns its value.
#[test]
fn a_return_is_of_the_result_type() {
    let checked = module(concat!(
        "const fn whole(a: i64) -> i64 => a + 1\n",
        "const fn real(a: i64) -> f64 => 1\n",
        "const fn maybe(a: i64) -> i64? => a\n",
        "const fn text(a: i64) -> str => a\n",
        "const fn block(a: i64) -> bool {\n    return a\n}\n",
        "const fn width<const N: i64>() -> i64 => N\n",
        "const fn label<const N: i64>() -> str => N\n",
        // A generic type parameter is its own type and no other.
        "const fn same<T>(value: T) -> T => value\n",
        "const fn other<T>(value: T) -> T => 1\n",
        // A `return` with nothing written yields no value.
        "const fn bare() -> i64 {\n    return\n}\n",
        // A function that declares no result returns none.
        "const fn nothing(a: i64) {\n    return a\n}\n",
        "const fn ends(a: i64) {\n    return\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:33 type/type.mismatch EXPR-5",
            "m.hgl:7:12 type/type.mismatch EXPR-5",
            "m.hgl:10:42 type/type.mismatch EXPR-5",
            "m.hgl:12:37 type/type.mismatch EXPR-5",
            "m.hgl:14:5 type/type.mismatch FN-7",
            "m.hgl:17:12 type/type.mismatch FN-7",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "this is `i64`, and the function's result is `str`"
    );
    assert_eq!(
        checked.findings[5].message,
        "this returns a value, and the function declares no result"
    );
    assert_eq!(
        checked.findings[4].message,
        "this returns no value, and the function's result is `i64`"
    );
}

// ---- Operators called by name ----

/// GEN-5: "Match candidates against the requested output before inputs
/// ... Select exactly one most-specific admitted candidate ... No match
/// rejects; tied most-specific candidates are ambiguous ... A call in a
/// value function or a runtime body selects among the value candidates."
/// GEN-4: "An operator is neither temporal nor value: the candidate a
/// call selects is."
#[test]
fn a_call_of_an_operator_selects_a_value_candidate() {
    let checked = module(concat!(
        "operator doubled<T>(value: T) -> T\n",
        "impl const fn doubled(value: i64) -> i64 => value * 2\n",
        "impl const fn doubled(value: f64) -> f64 => value * 2.0\n",
        "impl fn doubled(value: str) -> str => value\n",
        "operator pick<T>(lhs: T, rhs: T?) -> T\n",
        "impl const fn pick(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "impl const fn pick(lhs: i64, rhs: i64?) -> i64 => lhs\n",
        "impl const fn pick(lhs: str, rhs: str = \"x\") -> str => lhs\n",
        "operator only<T>(value: T) -> T\n",
        "impl fn only(value: i64) -> i64 => value\n",
        "const fn calls(a: i64, b: f64, s: str, round: Round, square: Square) {\n",
        "    let whole = doubled(a)\n",
        "    let real = doubled(b)\n",
        // An integer literal selects as the `i64` it is.
        "    let literal = doubled(1)\n",
        // The requested output comes first, and the literal is widened.
        "    let widened: f64 = doubled(1)\n",
        // EXPR-2: the operator's public names.
        "    let named = doubled(value: a)\n",
        "    let other = doubled(number: a)\n",
        // The candidate for `str` is temporal.
        "    let text = doubled(s)\n",
        "    let wrong: str = doubled(a)\n",
        "    let exact = pick(a, a)\n",
        // GEN-6: "A candidate may give any of its inputs a default."
        "    let short = pick(s)\n",
        // UNIT-8: a parameter written `T?` needs no default to be
        // omitted.
        "    let one = pick(a)\n",
        "    let missing = pick(b)\n",
        "    let temporal = only(a)\n",
        // TYPE-14: `null` is a value of the `i64?` and of no `i64`.
        "    let absent = pick(a, null)\n",
        "    let nothing = pick(null, a)\n",
        // EXPR-5, EXPR-9: a sequence or a tuple written out is read as
        // the parameter's type, as in a function's call.
        "    let summed = total([1])\n",
        "    let size = count({1,})\n",
        "    let couple = count((1, \"x\"))\n",
        "    let unfit = count([1.5])\n",
        // TYPE-7: `.member` is of the enum the parameter expects.
        "    let bought = sign(.buy)\n",
        "    let held = sign(.hold)\n",
        // A block, and an `if`, whose value is of the enum its place
        // expects is tried as the parameter's too.
        // LEX-5: `.member` is an expression where it is the first
        // statement of its block.
        "    let in_block = sign({ .buy })\n",
        "    let either = sign(if a > 0 { .buy } else { .sell })\n",
        "    let no_member = sign({ .hold })\n",
        // An entry that takes its type from its place is read as the
        // candidate's too: a `null` in a tuple, a `[]` in a list.
        "    let partly = first((null, 1))\n",
        "    let inner = first([[]])\n",
        "    let neither = first((null, null))\n",
        // An integer literal among the entries selects as the `i64` it
        // is, and is widened only where no candidate takes one.
        "    let whole_list = each([1])\n",
        // The same inside a block.
        "    let in_a_block = each({ [1] })\n",
        // An integer literal that is a block's value is widened where
        // the candidate that is wanted takes an `f64`.
        "    let widened_block: f64 = doubled({ 1 })\n",
        "    let whole_block = doubled({ 1 })\n",
        "    let real_list = each([1.5])\n",
        "    let whole_pair = each((1, [1]))\n",
        "    let real_pair = each((1.5, [1]))\n",
        // The candidate's parameter gives entries of two types their
        // one type.
        "    let shapes = area([round, square])\n",
        // The output a candidate's parameter requests selects among the
        // candidates of a call inside the argument.
        "    let made = each([make()])\n",
        "    let tied = make()\n",
        "}\n",
        "operator total<T>(values: T) -> f64\n",
        "impl const fn total(values: list<f64>) -> f64 => 0.0\n",
        "operator count<T>(values: T) -> i64\n",
        "impl const fn count(values: set<i64>) -> i64 => 0\n",
        "impl const fn count(values: tuple<i64, str>) -> i64 => 0\n",
        "enum Side { buy, sell }\n",
        "operator sign<T>(side: T) -> i64\n",
        "impl const fn sign(side: Side) -> i64 => 1\n",
        "operator first<T>(values: T) -> i64\n",
        "impl const fn first(values: tuple<i64?, i64>) -> i64 => 0\n",
        "impl const fn first(values: list<list<i64>>) -> i64 => 0\n",
        "operator each<T>(values: T) -> T\n",
        "impl const fn each(values: list<i64>) -> list<i64> => values\n",
        "impl const fn each(values: list<f64>) -> list<f64> => values\n",
        "impl const fn each(values: tuple<i64, list<i64>>) -> tuple<i64, list<i64>> => values\n",
        "impl const fn each(values: tuple<f64, list<f64>>) -> tuple<f64, list<f64>> => values\n",
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Square : Shape { side: f64 }\n",
        "operator area<T>(shapes: T) -> f64\n",
        "impl const fn area(shapes: list<Shape>) -> f64 => 0.0\n",
        "operator make<T>() -> T\n",
        "impl const fn make() -> i64 => 1\n",
        "impl const fn make() -> str => \"x\"\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:25 name/argument.unknown EXPR-2",
            "m.hgl:19:16 operator/operator.no_candidate GEN-5",
            "m.hgl:20:22 operator/operator.no_candidate GEN-5",
            "m.hgl:24:19 operator/operator.no_candidate GEN-5",
            "m.hgl:25:20 operator/operator.no_candidate GEN-5",
            "m.hgl:27:19 operator/operator.no_candidate GEN-5",
            "m.hgl:31:17 operator/operator.no_candidate GEN-5",
            "m.hgl:33:16 operator/operator.no_candidate GEN-5",
            "m.hgl:36:21 operator/operator.no_candidate GEN-5",
            "m.hgl:39:19 operator/operator.no_candidate GEN-5",
            "m.hgl:49:16 operator/operator.ambiguous GEN-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`doubled` has no parameter `number`",
            "no value candidate of operator `doubled` takes `str`",
            "no value candidate of operator `doubled` takes `i64` and gives `str`",
            "no value candidate of operator `pick` takes `f64`",
            "operator `only` has no value candidate, and a value function selects among those",
            "no value candidate of operator `pick` takes `null`, `i64`",
            "no value candidate of operator `count` takes `[1.5]`",
            "no value candidate of operator `sign` takes `.hold`",
            "no value candidate of operator `sign` takes `{ .hold }`",
            "no value candidate of operator `first` takes `(null, null)`",
            "2 value candidates of operator `make` take no argument equally",
        ]
    );
    assert_eq!(
        locals(&checked, "calls"),
        [
            "a: i64",
            "b: f64",
            "s: str",
            "round: Round",
            "square: Square",
            "whole: i64",
            "real: f64",
            "literal: i64",
            "widened: f64",
            "named: i64",
            "other: _",
            "text: _",
            "wrong: str",
            "exact: i64",
            "short: str",
            "one: i64",
            "missing: _",
            "temporal: _",
            "absent: i64",
            "nothing: _",
            "summed: f64",
            "size: i64",
            "couple: i64",
            "unfit: _",
            "bought: i64",
            "held: _",
            "in_block: i64",
            "either: i64",
            "no_member: _",
            "partly: i64",
            "inner: i64",
            "neither: _",
            "whole_list: list<i64>",
            "in_a_block: list<i64>",
            "widened_block: f64",
            "whole_block: i64",
            "real_list: list<f64>",
            "whole_pair: tuple<i64, list<i64>>",
            "real_pair: tuple<f64, list<f64>>",
            "shapes: f64",
            "made: list<i64>",
            "tied: _",
        ]
    );
}

// ---- Symbols ----

/// The generics chapter: "Syntax binds these core identities
/// independently of local same-named functions": `+` is `add_` and a
/// unary `-` is `neg_`. A symbol is recorded as the call of the
/// candidate selected for its operands (GEN-5), marked as written with
/// the symbol. `name += value` assigns what `name + value` is.
#[test]
fn a_symbol_is_the_call_of_the_operator_it_stands_for() {
    let checked = module(concat!(
        // A function of the module named as core's operator is, were
        // one admitted, is not what the symbol stands for.
        "const fn uses(a: i64, b: f64) {\n",
        "    let sum = a + b\n",
        "    let minus = -a\n",
        "    let same = a == 1\n",
        "    var total = a\n",
        "    total += 2\n",
        "    let both = a < 1 && b > 2.0\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let statements = &body(&checked, "uses").statements;
    let value = |index: usize| match &statements[index] {
        Stmt::Declare {
            value: Some(value), ..
        }
        | Stmt::Assign { value, .. } => value,
        other => panic!("a statement with a value: {other:?}"),
    };
    assert_eq!(
        call_of(&checked, value(0)),
        (
            "add_(lhs: i64, rhs: f64) -> f64".to_string(),
            Form::Binary(BinaryOperator::Add)
        )
    );
    assert_eq!(
        call_of(&checked, value(1)),
        (
            "neg_(value: i64) -> i64".to_string(),
            Form::Unary(UnaryOperator::Negate)
        )
    );
    assert_eq!(
        call_of(&checked, value(2)),
        (
            "eq_{abs: f64 = ..., rel: f64 = ...}(lhs: i64, rhs: i64) -> bool".to_string(),
            Form::Binary(BinaryOperator::Equal)
        )
    );
    // `total += 2`: the local's value is the left operand.
    assert_eq!(
        call_of(&checked, value(4)),
        (
            "add_(lhs: i64, rhs: i64) -> i64".to_string(),
            Form::Binary(BinaryOperator::Add)
        )
    );
    let ExprKind::Call { arguments, .. } = &value(4).kind else {
        panic!("a call");
    };
    let places: Vec<Option<usize>> = arguments.iter().map(|given| given.parameter).collect();
    assert_eq!(places, [Some(0), Some(1)]);
    // EXPR-6: `&&` is read as it is written; its operands are calls.
    let (operator, left, right) = value(5).kind.binary().expect("a symbol with two operands");
    assert_eq!(operator, BinaryOperator::And);
    assert!(matches!(value(5).kind, ExprKind::Binary { .. }));
    assert_eq!(
        call_of(&checked, left).1,
        Form::Binary(BinaryOperator::Less)
    );
    assert_eq!(
        call_of(&checked, right).1,
        Form::Binary(BinaryOperator::Greater)
    );
}

/// GEN-4: "an `impl const fn` a value candidate" of the operator it
/// names. A symbol selects among every candidate of its operator, so a
/// module that declares one for its own type gives the symbol that
/// type's meaning. GEN-5: "No match rejects".
#[test]
fn a_symbol_selects_a_candidate_a_module_declares() {
    let checked = module(concat!(
        "struct Money { amount: i64 }\n",
        "impl const fn add_(lhs: Money, rhs: Money) -> Money =>\n",
        "    Money(amount: lhs.amount + rhs.amount)\n",
        "impl const fn neg_(value: Money) -> Money => Money(amount: -value.amount)\n",
        "const fn uses(a: Money, b: Money) {\n",
        "    let sum = a + b\n",
        "    let owed = -a\n",
        "    var total = a\n",
        "    total += b\n",
        // No candidate of `sub_` takes two `Money`.
        "    let less = a - b\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:18 operator/operator.no_candidate OPS-1"]
    );
    assert_eq!(messages(&checked), ["`-` takes no `Money` and `Money`"]);
    assert_eq!(
        locals(&checked, "uses")[2..5],
        ["sum: Money", "owed: Money", "total: Money"]
    );
}

/// EXPR-7: "A tuple's index is a constant within its length". EXPR-5: an
/// integer literal, under a minus or not, is an `f64` where one is
/// expected. Both read `1 - 1` and `-1` as core's own arithmetic. A
/// symbol that is the call of a module's own candidate, or that has
/// configuration, computes what this pass does not know: it is no
/// constant index and no integer literal.
#[test]
fn only_cores_own_arithmetic_is_read_as_a_constant() {
    let checked = module(concat!(
        "impl const fn add_(lhs: i64, rhs: i64, offset: i64) -> i64 => lhs + rhs + offset\n",
        "impl const fn neg_(value: i64, twice: bool) -> i64 => -value\n",
        "const fn uses(pair: tuple<i64, str>, n: i64) {\n",
        "    let head = pair[1 - 1]\n",
        "    let shifted = pair[0 +{offset: n} 0]\n",
        "    let real: f64 = -1\n",
        "    let flipped: f64 = -{twice: true} 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:24 type/tuple.index EXPR-7",
            "m.hgl:8:24 operator/operator.no_candidate OPS-1",
        ]
    );
    assert_eq!(locals(&checked, "uses")[2], "head: i64");
}

/// EXPR-11: "`<=>` is full comparison ... It returns core's `CmpResult`,
/// an ordinary enum, rather than a bool; `==`, `!=`, `<`, `<=`, `>`, and
/// `>=` return a bool." NUM-6: "An outcome has no implicit bool or
/// numeric conversion."
#[test]
fn a_full_comparison_is_an_outcome_and_no_bool() {
    let checked = module(concat!(
        "const fn uses(a: i64, b: f64, text: str) {\n",
        "    let outcome = a <=> b\n",
        "    let words = text <=> \"b\"\n",
        "    let less: bool = a < b\n",
        // An outcome is an enum's member, and is compared as one.
        "    let is_less = outcome == .less\n",
        "    let flag: bool = a <=> b\n",
        "    let number: i64 = a <=> b\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:24 operator/operator.no_candidate OPS-2",
            "m.hgl:8:25 operator/operator.no_candidate OPS-2",
        ]
    );
    // GEN-5: the type the place expects is requested of the candidates,
    // and none of `compare_` gives a bool.
    assert_eq!(
        messages(&checked)[0],
        "`<=>` takes no `i64` and `f64` to give `bool`"
    );
    assert_eq!(
        locals(&checked, "uses")[3..7],
        [
            "outcome: CmpResult",
            "words: CmpResult",
            "less: bool",
            "is_less: bool"
        ]
    );
}

/// The generics chapter: "A symbol is the call of its identity: its
/// operands are read as that call's arguments are, the type its place
/// expects is requested of the candidates (GEN-5) ... `n + 1` is
/// `add_(n, 1)` wherever it stands." So a symbol and the call by name
/// give one result in one place.
#[test]
fn a_symbol_is_its_call_in_its_place_and_in_its_operands() {
    let checked = module(concat!(
        "const fn uses(n: i64, xs: list<f64>) {\n",
        // The place requests an `f64`: the candidate for an `i64` and
        // an `f64` takes the `1` widened (EXPR-5).
        "    let symbol: f64 = n + 1\n",
        "    let named: f64 = add_(n, 1)\n",
        // An operand with no type of its own is read as its parameter:
        // a `list<f64>`.
        "    let same = xs == [1, 2]\n",
        "    let also = eq_(xs, [1, 2])\n",
        // A link inside a chain is an operand, and is asked for
        // nothing: `n + 1` is an `i64` here.
        "    let chain: f64 = n + 1 + 2.5\n",
        "    var total = 1.5\n",
        "    total += 1\n",
        "}\n",
        // An operand that leaves a generic parameter for its place to
        // say has no place that says: it is reported, as it is where it
        // is an argument (GEN-8).
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn unresolved() {\n",
        "    let bad = repeat(1) == repeat(2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:15 type/generic.unresolved GEN-8",
            "m.hgl:13:28 type/generic.unresolved GEN-8",
        ]
    );
    let statements = &body(&checked, "uses").statements;
    let value = |index: usize| match &statements[index] {
        Stmt::Declare {
            value: Some(value), ..
        }
        | Stmt::Assign { value, .. } => value,
        other => panic!("a statement with a value: {other:?}"),
    };
    for index in [0, 1] {
        assert_eq!(
            call_of(&checked, value(index)).0,
            "add_(lhs: i64, rhs: f64) -> f64"
        );
    }
    for index in [2, 3] {
        assert_eq!(
            call_of(&checked, value(index)).0,
            "eq_<T>(lhs: T, rhs: T) -> bool"
        );
        let ExprKind::Call { arguments, .. } = &value(index).kind else {
            panic!("an equality call");
        };
        assert!(
            arguments
                .iter()
                .all(|argument| argument.value.ty.to_string() == "list<f64>")
        );
    }
    assert_eq!(
        call_of(&checked, value(4)).0,
        "add_(lhs: i64, rhs: f64) -> f64"
    );
    let (_, inner, _) = value(4).kind.binary().expect("a symbol with two operands");
    assert_eq!(
        call_of(&checked, inner).0,
        "add_(lhs: i64, rhs: i64) -> i64"
    );
    assert_eq!(
        call_of(&checked, value(6)).0,
        "add_(lhs: f64, rhs: i64) -> f64"
    );
}

/// GEN-5: "A candidate that takes each integer literal as the `i64` it
/// is outranks one for which a literal is widened to an `f64`". A
/// literal under a symbol that is core's own arithmetic is still a
/// literal among a sequence's entries: `[-1]` and `[1 + 2]` select the
/// candidate for a `list<i64>`, as `[1]` does.
#[test]
fn a_literal_under_a_symbol_is_an_integer_first_among_entries() {
    let checked = module(concat!(
        "operator each<V>(values: V) -> V\n",
        "impl const fn each(values: list<i64>) -> list<i64> => values\n",
        "impl const fn each(values: list<f64>) -> list<f64> => values\n",
        "const fn uses() {\n",
        "    let plain = each([1])\n",
        "    let minus = each([-1])\n",
        "    let sum = each([1 + 2])\n",
        "    let real = each([-1.5])\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses"),
        [
            "plain: list<i64>",
            "minus: list<i64>",
            "sum: list<i64>",
            "real: list<f64>",
        ]
    );
}

/// GEN-5: "Whether a literal is widened is settled by the candidates'
/// result and parameter types, before their conditions: where a
/// candidate that gives the requested output takes every integer
/// literal as an `i64`, none is widened, and the conditions select
/// among the candidates that do. An option so does not change what a
/// literal is. Among candidates that tie and differ only in which
/// integer literals they take as an `f64`, the one that takes every one
/// of them as an `f64` is selected."
#[test]
fn what_an_integer_literal_is_at_a_call_is_settled_by_types() {
    let checked = module(concat!(
        "const fn uses(n: i64) {\n",
        // Three candidates give an `f64` with a literal widened: the
        // one that widens both is selected.
        "    let symbol: f64 = 1 + 2\n",
        "    let named: f64 = add_(1, 2)\n",
        // A division of two `i64` takes the `2` as the `i64` it is, and
        // none admits `.nan` (NUM-12): the `2` is not then an `f64`.
        "    let literal = n //{zero: .nan} 2\n",
        "    let whole = n //{zero: .nan} n\n",
        "    let call = floordiv_(n, 2, zero: .nan)\n",
        // No candidate that gives an `f64` takes two `i64`.
        "    let mixed: f64 = add_(n, 1)\n",
        "    let plain = n // 2\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:21 operator/operator.no_candidate OPS-1",
            "m.hgl:6:19 operator/operator.no_candidate OPS-1",
            "m.hgl:7:16 operator/operator.no_candidate GEN-5",
        ]
    );
    let statements = &body(&checked, "uses").statements;
    for index in [0, 1] {
        let Stmt::Declare {
            value: Some(value), ..
        } = &statements[index]
        else {
            panic!("a declaration with a value");
        };
        assert_eq!(
            call_of(&checked, value).0,
            "add_(lhs: f64, rhs: f64) -> f64"
        );
    }
    assert_eq!(locals(&checked, "uses")[6..], ["mixed: f64", "plain: i64"]);
}

/// EXPR-5 and GEN-5: a failed type or named-operator requirement on an
/// unconstrained mixed candidate does not settle an integer literal. The
/// same widening applies inside containers and to concrete candidates.
#[test]
fn comparison_requirements_do_not_freeze_integer_literals() {
    let checked = module(concat!(
        "struct Meter { v: f64 }\n",
        "impl const fn eq_(lhs: Meter, rhs: f64) -> bool => lhs.v == rhs\n",
        "impl const fn ne_(lhs: Meter, rhs: f64) -> bool => lhs.v != rhs\n",
        "impl const fn lt_(lhs: Meter, rhs: f64) -> bool => lhs.v < rhs\n",
        "impl const fn le_(lhs: Meter, rhs: f64) -> bool => lhs.v <= rhs\n",
        "impl const fn gt_(lhs: Meter, rhs: f64) -> bool => lhs.v > rhs\n",
        "impl const fn ge_(lhs: Meter, rhs: f64) -> bool => lhs.v >= rhs\n",
        "const fn compares(m: Meter, xs: list<f64>, d: dict<str, f64>, t: tuple<f64, str>) {\n",
        "    let list_eq = xs == [1, 2]\n",
        "    let list_ne = xs != [1, 2]\n",
        "    let dict_eq = d == {\"a\": 1}\n",
        "    let dict_ne = d != {\"a\": 1}\n",
        "    let tuple_eq = t == (1, \"a\")\n",
        "    let tuple_ne = t != (1, \"a\")\n",
        "    let direct_eq = m == 1\n",
        "    let direct_ne = m != 1\n",
        "    let direct_lt = m < 1\n",
        "    let direct_le = m <= 1\n",
        "    let direct_gt = m > 1\n",
        "    let direct_ge = m >= 1\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let statements = &body(&checked, "compares").statements;
    let value = |index: usize| match &statements[index] {
        Stmt::Declare {
            value: Some(value), ..
        } => value,
        other => panic!("a declaration with a value: {other:?}"),
    };
    for (index, name) in [
        (0, "eq_"),
        (1, "ne_"),
        (2, "eq_"),
        (3, "ne_"),
        (4, "eq_"),
        (5, "ne_"),
    ] {
        assert_eq!(
            call_of(&checked, value(index)).0,
            format!("{name}<T>(lhs: T, rhs: T) -> bool")
        );
    }
    for (index, name) in [
        (6, "eq_"),
        (7, "ne_"),
        (8, "lt_"),
        (9, "le_"),
        (10, "gt_"),
        (11, "ge_"),
    ] {
        assert_eq!(
            call_of(&checked, value(index)).0,
            format!("{name}(lhs: Meter, rhs: f64) -> bool")
        );
        let ExprKind::Call { arguments, .. } = &value(index).kind else {
            panic!("a comparison call");
        };
        assert_eq!(arguments[1].value.ty.to_string(), "f64");
    }
}
