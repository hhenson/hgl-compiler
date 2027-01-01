//! The operations by examples, and against the C++ library by the table of
//! cases that its own tests read too.

use super::*;

mod numbers;
/// The calls that wiring makes once.
mod once;
/// What a slice takes.
mod slices;
/// Which struct is held.
mod structs;
/// Dates, times and durations.
mod temporal;
mod tenors;
/// The texts, and what `write` writes.
mod text;

/// Check a table shared with the hgraph tests. Each operation takes
/// two operands unless listed in `unary`, when the right argument is empty.
fn check_operand_cases(
    cases: &str,
    unary: &[&str],
    evaluate: impl Fn(&str, &str, &str) -> String,
) -> usize {
    let mut rows = 0;
    for line in cases.lines() {
        // C++ includes the table as a raw string. Rust sees the delimiters too.
        if line.starts_with('#') || matches!(line, "" | "R\"cases(" | ")cases\"") {
            continue;
        }
        let words: Vec<_> = line.split_whitespace().collect();
        let (op, left, right, expected) = match words[..] {
            [op, left, expected] if unary.contains(&op) => (op, left, "", expected),
            [op, left, right, expected] if !unary.contains(&op) => (op, left, right, expected),
            _ => panic!("invalid operand row: {line}"),
        };
        assert_eq!(evaluate(op, left, right), expected, "{line}");
        rows += 1;
    }
    assert!(rows > 500, "only {rows} rows were read");
    rows
}

#[test]
#[should_panic(expected = "invalid operand row: negate 3 4 -3")]
fn an_extra_operand_is_rejected() {
    check_operand_cases("negate 3 4 -3", &["negate"], |_, _, _| unreachable!());
}

#[test]
#[should_panic(expected = "invalid operand row: add 1 2")]
fn a_missing_operand_is_rejected() {
    check_operand_cases("add 1 2", &[], |_, _, _| unreachable!());
}

/// The cases shared with `runtime/hgraph/tests/scalar_tests.cpp`. The file
/// says what a row is. `include_str!` puts its text in the test program,
/// which then runs with no checkout.
const CASES: &str = include_str!("../../../runtime/hgraph/tests/scalar_cases.inc");

/// ERR-15, NUM-2, NUM-3, OPS-7 and TEN-2 give these execution error codes.
#[test]
fn native_faults_have_catalogued_codes() {
    assert_eq!(Fault::OutOfRange.code(), "numeric.out_of_range");
    assert_eq!(Fault::ZeroDivisor.code(), "numeric.division_by_zero");
    assert_eq!(Fault::InvalidConversion.code(), "convert.invalid");
    assert_eq!(Fault::MixedTenorUnits.code(), "tenor.mixed_units");
}

/// An operand or a result of a row that is an `i64`.
fn whole(text: &str) -> i64 {
    text.parse()
        .unwrap_or_else(|_| panic!("`{text}` is no i64"))
}

/// An operand of a row that is an `f64`, written by its bits.
fn real(text: &str) -> f64 {
    text.strip_prefix("0x")
        .and_then(|digits| u64::from_str_radix(digits, 16).ok())
        .map(f64::from_bits)
        .unwrap_or_else(|| panic!("`{text}` is not the bits of an f64"))
}

/// A result as a row writes it.
fn written(result: Result<i64, Fault>) -> String {
    match result {
        Ok(value) => value.to_string(),
        Err(fault) => format!("{fault:?}"),
    }
}

/// An `f64` result as a row writes it: any NaN is `nan` (UNIT-13).
fn written_f64(result: f64) -> String {
    if result.is_nan() {
        "nan".to_string()
    } else {
        format!("0x{:016x}", result.to_bits())
    }
}

/// NUM-1, NUM-2, NUM-3, NUM-12: every row of the shared table.
#[test]
fn the_shared_cases_hold() {
    let mut rows = 0;
    let mut wrong = Vec::new();
    for line in CASES.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (found, expected) = match words[..] {
            // The lines that make the file a C++ string, comments and
            // blank lines.
            ["R\"cases("] | [")cases\""] | [] => continue,
            [first, ..] if first.starts_with('#') => continue,
            ["negate", value, expected] => (written(negate(whole(value))), expected),
            [operation, left, right, expected] => {
                let of_whole = |apply: fn(i64, i64) -> Result<i64, Fault>| {
                    written(apply(whole(left), whole(right)))
                };
                let found = match operation {
                    "add_if" => written_f64(mixed::add(whole(left), real(right))),
                    "sub_if" => written_f64(mixed::subtract(whole(left), real(right))),
                    "sub_fi" => written_f64(mixed::subtract_from(real(left), whole(right))),
                    "mul_if" => written_f64(mixed::multiply(whole(left), real(right))),
                    "div_if" => written_f64(mixed::divide(whole(left), real(right))),
                    "div_fi" => written_f64(mixed::divide_by(real(left), whole(right))),
                    "add" => of_whole(add),
                    "subtract" => of_whole(subtract),
                    "multiply" => of_whole(multiply),
                    "floor_divide" => of_whole(floor_divide),
                    "modulo" => of_whole(modulo),
                    "divide" => written_f64(divide(whole(left), whole(right))),
                    "floor_divide_f64" => written_f64(floor_divide_f64(real(left), real(right))),
                    "modulo_f64" => written_f64(modulo_f64(real(left), real(right))),
                    _ => panic!("no operation of `{line}`"),
                };
                (found, expected)
            }
            _ => panic!("no case in `{line}`"),
        };
        rows += 1;
        if found != expected {
            wrong.push(format!("{line}: found {found}"));
        }
    }
    assert!(rows > 500, "only {rows} rows were read");
    assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
}

/// NUM-1: `//` and `%` of `f64` round toward negative infinity and
/// take the divisor's sign, as Python's do: `-7.0 // 2.0` is `-4.0`
/// and `-7.0 % 2.0` is `1.0`.
#[test]
fn float_division_floors() {
    let floored = |left, right| (floor_divide_f64(left, right), modulo_f64(left, right));
    assert_eq!(floored(-7.0, 2.0), (-4.0, 1.0));
    assert_eq!(floored(7.0, -2.0), (-4.0, -1.0));
    assert_eq!(floored(7.5, 2.0), (3.0, 1.5));
    assert_eq!(
        floored(9_007_199_254_740_992.0, 1.0),
        (9_007_199_254_740_992.0, 0.0)
    );
    let (quotient, remainder) = floored(-0.0, 1.0);
    assert!(quotient == 0.0 && quotient.is_sign_negative() && remainder == 0.0);
}

/// NUM-1, NUM-12: `//` and `%` of `f64` with an infinity, a NaN or a zero
/// divisor. The bits are compared, so that `-0.0` is not `0.0`.
#[test]
fn float_division_of_special_operands() {
    const INF: f64 = f64::INFINITY;
    const NAN: f64 = f64::NAN;
    for (left, right, quotient, remainder) in [
        (7.0, 0.0, INF, NAN),
        (7.0, -0.0, -INF, NAN),
        (-7.0, 0.0, -INF, NAN),
        (0.0, 0.0, NAN, NAN),
        (INF, 0.0, INF, NAN),
        (INF, -0.0, -INF, NAN),
        (NAN, 0.0, NAN, NAN),
        (INF, 2.0, INF, NAN),
        (INF, -2.0, -INF, NAN),
        (INF, INF, NAN, NAN),
        // By an infinity the numerator is left as it is.
        (7.0, INF, 0.0, 7.0),
        (-7.0, INF, -0.0, -7.0),
        (7.0, -INF, -0.0, 7.0),
        (0.0, -INF, -0.0, 0.0),
        (-0.0, INF, -0.0, -0.0),
        (NAN, 2.0, NAN, NAN),
        (2.0, NAN, NAN, NAN),
    ] {
        assert_eq!(
            (
                written_f64(floor_divide_f64(left, right)),
                written_f64(modulo_f64(left, right))
            ),
            (written_f64(quotient), written_f64(remainder)),
            "{left} by {right}"
        );
    }
}

/// NUM-3: true division of two `i64` is the `f64` nearest the exact
/// quotient, for operands past 2^53 too.
#[test]
fn integer_true_division_rounds_once() {
    assert_eq!(divide(9_007_199_254_740_993, 3), 3_002_399_751_580_331.0);
    assert_eq!(divide(7, 2), 3.5);
    assert_eq!(divide(-7, 2), -3.5);
    assert_eq!(divide(i64::MAX, 1), 9_223_372_036_854_775_808.0);
    assert_eq!(divide(1, i64::MIN), -(2f64.powi(-63)));
    // 2^53 + 1 over 1 is a tie between 2^53 and 2^53 + 2: the even.
    assert_eq!(divide(9_007_199_254_740_993, 1), 9_007_199_254_740_992.0);
    assert_eq!(divide(9_007_199_254_740_995, 1), 9_007_199_254_740_996.0);
    // Against the nearest `f64` to the exact quotient, worked out in
    // `f64` where the operands are exact.
    for (left, right) in [
        (10_i64.pow(18) + 7, 9_007_199_254_740_993),
        (-(10_i64.pow(17)), 3),
    ] {
        let exact = divide(left, right);
        assert!((exact - left as f64 / right as f64).abs() <= exact.abs() * f64::EPSILON);
    }
    assert!(divide(1, 0).is_infinite());
    assert!(divide(0, 0).is_nan());
}
