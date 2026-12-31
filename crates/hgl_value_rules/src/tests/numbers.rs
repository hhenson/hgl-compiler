//! Core's numeric and Boolean operand tables, also run by the C++ runtime tests.

use super::{CASES, real, whole, written_f64};
use crate::compare::{self, CmpResult};
use crate::convert::{self, Rounding};
use crate::{Fault, divide, floor_divide_f64, modulo, modulo_f64};

fn equality(result: Result<bool, compare::InvalidTolerance>) -> String {
    match result {
        Ok(value) => value.to_string(),
        Err(fault) => format!("raise:{}", fault.code()),
    }
}

fn result<T>(made: Result<T, Fault>, policy: &str, show: impl FnOnce(T) -> String) -> String {
    match (made, policy) {
        (Ok(value), "error") => format!("ok:{}", show(value)),
        (Ok(value), "fail") => show(value),
        (Err(fault), "error") => format!("err:{}", fault.code()),
        (Err(fault), "fail") => format!("raise:{}", fault.code()),
        (_, _) => panic!("unknown policy {policy}"),
    }
}

fn flag(text: &str) -> bool {
    text.parse().expect("Boolean operand")
}

fn checked_float(operation: &str, left: &str, right: &str) -> Result<f64, Fault> {
    let (operation, types) = operation.split_once('_').unwrap();
    // NUM-2, NUM-9: checked division uses the same exact quotient.
    if operation == "div" && types == "if" {
        let (n, x) = (whole(left), real(right));
        return convert::checked_division(x == 0.0, || crate::mixed::divide(n, x));
    }
    if operation == "div" && types == "fi" {
        let (x, n) = (real(left), whole(right));
        return convert::checked_division(n == 0, || crate::mixed::divide_by(x, n));
    }
    if types == "ii" {
        let (left, right) = (whole(left), whole(right));
        return convert::checked_division(right == 0, || divide(left, right));
    }
    let left = if types == "if" {
        whole(left) as f64
    } else {
        real(left)
    };
    let right = if types == "fi" {
        whole(right) as f64
    } else {
        real(right)
    };
    convert::checked_division(right == 0.0, || match operation {
        "div" => left / right,
        "floor" => floor_divide_f64(left, right),
        "mod" => modulo_f64(left, right),
        _ => panic!("unknown division {operation}"),
    })
}

fn scalar_case(operands: &[&str]) -> String {
    match *operands {
        ["eq_ii", left, right, abs, rel] => equality(compare::eq_i64(
            whole(left),
            whole(right),
            real(abs),
            real(rel),
        )),
        ["eq_ff", left, right, abs, rel] => equality(compare::eq_f64(
            real(left),
            real(right),
            real(abs),
            real(rel),
        )),
        ["eq_if", left, right, abs, rel] => equality(compare::eq_i64_f64(
            whole(left),
            real(right),
            real(abs),
            real(rel),
        )),
        ["cmp_ii", left, right] => CmpResult::from_order(whole(left).partial_cmp(&whole(right)))
            .number()
            .to_string(),
        ["cmp_ff", left, right] => CmpResult::from_order(real(left).partial_cmp(&real(right)))
            .number()
            .to_string(),
        ["cmp_bb", left, right] => CmpResult::from_order(flag(left).partial_cmp(&flag(right)))
            .number()
            .to_string(),
        ["cmp_if", left, right] => compare::i64_f64(whole(left), real(right))
            .number()
            .to_string(),
        ["cmp_fi", left, right] => compare::f64_i64(real(left), whole(right))
            .number()
            .to_string(),
        ["outcome", member] => {
            let outcome = match member {
                "less" => CmpResult::Less,
                "equivalent" => CmpResult::Equivalent,
                "greater" => CmpResult::Greater,
                "unordered" => CmpResult::Unordered,
                _ => panic!("unknown comparison outcome {member}"),
            };
            outcome.number().to_string()
        }
        ["and", left, right] => (flag(left) && flag(right)).to_string(),
        ["or", left, right] => (flag(left) || flag(right)).to_string(),
        ["not", value] => (!flag(value)).to_string(),
        ["all" | "any", ref values @ ..] => {
            let values: Vec<bool> = values.iter().map(|word| flag(word)).collect();
            let value = if operands[0] == "all" {
                compare::all(&values)
            } else {
                compare::any(&values)
            };
            value.to_string()
        }
        ["floor_ii", left, right] => match convert::checked_floor_divide(whole(left), whole(right))
        {
            Ok(made) => result(made, "error", |value| value.to_string()),
            Err(fault) => format!("raise:{}", fault.code()),
        },
        ["mod_ii", left, right] => result(modulo(whole(left), whole(right)), "error", |value| {
            value.to_string()
        }),
        [operation, left, right] => {
            result(checked_float(operation, left, right), "error", written_f64)
        }
        _ => panic!("unknown scalar case {operands:?}"),
    }
}

/// NUM-2 to NUM-6, NUM-9 to NUM-12, OPS-2, OPS-3, OPS-5, OPS-12.
#[test]
fn shared_comparison_boolean_and_checked_division_cases() {
    for line in CASES
        .lines()
        .filter_map(|line| line.strip_prefix("# numbers "))
    {
        let words: Vec<_> = line.split_whitespace().collect();
        let (expected, operands) = words.split_last().expect("operands and expectation");
        assert_eq!(scalar_case(operands), *expected, "{line}");
    }
}

/// Check both invalid policies against the same operands and written outcomes
/// as C++. OPS-6 to OPS-8, LEX-7, LEX-20, LEX-22, LEX-23.
#[test]
fn shared_conversion_cases() {
    const CASES: &str = include_str!("../../../../runtime/hgraph/tests/conversion_cases.inc");
    for line in CASES
        .lines()
        .filter(|line| line.contains('|') && !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split('|').collect();
        let (expected, operands) = fields.split_last().unwrap();
        let found = match *operands {
            ["i64_to_f64", value] => written_f64(convert::i64_to_f64(whole(value))),
            ["i64_to_bool", value] => convert::i64_to_bool(whole(value)).to_string(),
            ["f64_to_bool", value] => convert::f64_to_bool(real(value)).to_string(),
            ["bool_to_i64", value] => convert::bool_to_i64(flag(value)).to_string(),
            ["bool_to_f64", value] => written_f64(convert::bool_to_f64(flag(value))),
            ["str_to_i64", policy, value] => result(convert::str_to_i64(value), policy, |value| {
                value.to_string()
            }),
            ["str_to_f64", policy, value] => {
                result(convert::str_to_f64(value), policy, written_f64)
            }
            ["str_to_bool", policy, value] => {
                result(convert::str_to_bool(value), policy, |value| {
                    value.to_string()
                })
            }
            ["f64_to_i64", policy, value, rounding, nan] => {
                let rounding = match rounding {
                    "truncate" => Rounding::Truncate,
                    "floor" => Rounding::Floor,
                    "ceiling" => Rounding::Ceiling,
                    "half_even" => Rounding::HalfEven,
                    "half_up" => Rounding::HalfUp,
                    "half_down" => Rounding::HalfDown,
                    _ => panic!("unknown rounding mode {rounding}"),
                };
                let nan = (nan != "null").then(|| whole(nan));
                result(
                    convert::f64_to_i64(real(value), rounding, nan),
                    policy,
                    |value| value.to_string(),
                )
            }
            _ => panic!("unknown conversion case {line}"),
        };
        assert_eq!(found, *expected, "{line}");
    }
}

/// NUM-2 oracle for the bounded random ratios below. Scale the exact
/// fraction into [2^52, 2^53), then compare distances to adjacent integers.
/// With divisors below 2^72 and products below 2^116 both sides fit i128.
fn nearest(a: i128, b: i128) -> f64 {
    if a == 0 {
        return 0.0;
    }
    let (mut top, mut bottom) = (a.abs(), b.abs());
    let mut power = 0;
    while top < bottom << 52 {
        top *= 2;
        power -= 1;
    }
    while top >= bottom << 53 {
        bottom *= 2;
        power += 1;
    }
    let lower = top / bottom;
    let down = top - lower * bottom;
    let up = (lower + 1) * bottom - top;
    let closest = if up < down || (up == down && lower % 2 != 0) {
        lower + 1
    } else {
        lower
    };
    let value = closest as f64 * 2.0_f64.powi(power);
    if (a < 0) != (b < 0) { -value } else { value }
}

/// NUM-1, NUM-2: reproducible random signed integers and binary fractions.
/// Core calls the same native for both orders of addition and multiplication.
#[test]
fn mixed_operations_match_exact_rationals() {
    use crate::mixed;
    let mut state = 5131_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as i64
    };
    for _ in 0..10_000 {
        let n = next() | 1;
        let m = (next() >> 11) | 1;
        let x = m as f64 / 256.0;
        let (a, b) = (i128::from(n), i128::from(m));
        for (actual, top, bottom) in [
            (mixed::add(n, x), a * 256 + b, 256),
            (mixed::subtract(n, x), a * 256 - b, 256),
            (mixed::subtract_from(x, n), b - a * 256, 256),
            (mixed::multiply(n, x), a * b, 256),
            (mixed::divide(n, x), a * 256, b),
            (mixed::divide_by(x, n), b, a * 256),
        ] {
            assert_eq!(
                actual.to_bits(),
                nearest(top, bottom).to_bits(),
                "{top}/{bottom}"
            );
        }
    }
}
