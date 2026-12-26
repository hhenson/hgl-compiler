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
    // NUM-1: only true division of two integers computes with both integers
    // before its single rounding. Mixed arithmetic widens its integer operand.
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
