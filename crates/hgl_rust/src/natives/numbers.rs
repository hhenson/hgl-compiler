//! Core's native functions for arithmetic, comparison, logic and numeric
//! conversions in the Rust transpiler.

use super::{
    Native,
    Policy::{Invalid, Zero},
};

/// The numeric and Boolean declarations with Rust bodies (NUM-3, NUM-12).
#[rustfmt::skip]
pub(super) const WRITTEN: &[Native] = &[
    Native::new("add_", &["i64", "i64"], "i64", "hgl_value_rules::add(lhs, rhs)").raises(),
    Native::new("add_", &["f64", "f64"], "f64", "lhs + rhs"),
    Native::new("add_", &["i64", "f64"], "f64", "lhs as f64 + rhs"),
    Native::new("sub_", &["i64", "i64"], "i64", "hgl_value_rules::subtract(lhs, rhs)").raises(),
    Native::new("sub_", &["f64", "f64"], "f64", "lhs - rhs"),
    Native::new("sub_", &["i64", "f64"], "f64", "lhs as f64 - rhs"),
    Native::new("sub_", &["f64", "i64"], "f64", "lhs - rhs as f64"),
    Native::new("mul_", &["i64", "i64"], "i64", "hgl_value_rules::multiply(lhs, rhs)").raises(),
    Native::new("mul_", &["f64", "f64"], "f64", "lhs * rhs"),
    Native::new("mul_", &["i64", "f64"], "f64", "lhs as f64 * rhs"),
    Native::new("neg_", &["i64"], "i64", "hgl_value_rules::negate(value)").raises(),
    Native::new("neg_", &["f64"], "f64", "-value"),
    Native::new("div_", &["i64", "i64"], "f64", "hgl_value_rules::divide(lhs, rhs)").with_policy(Zero(Some("ieee"))),
    Native::new("div_", &["f64", "f64"], "f64", "lhs / rhs").with_policy(Zero(Some("ieee"))),
    Native::new("div_", &["i64", "f64"], "f64", "lhs as f64 / rhs").with_policy(Zero(Some("ieee"))),
    Native::new("div_", &["f64", "i64"], "f64", "lhs / rhs as f64").with_policy(Zero(Some("ieee"))),
    Native::new("floordiv_", &["i64", "i64"], "i64", "hgl_value_rules::floor_divide(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("floordiv_", &["f64", "f64"], "f64", "hgl_value_rules::floor_divide_f64(lhs, rhs)").with_policy(Zero(Some("ieee"))),
    Native::new("floordiv_", &["i64", "f64"], "f64", "hgl_value_rules::floor_divide_f64(lhs as f64, rhs)").with_policy(Zero(Some("ieee"))),
    Native::new("floordiv_", &["f64", "i64"], "f64", "hgl_value_rules::floor_divide_f64(lhs, rhs as f64)").with_policy(Zero(Some("ieee"))),
    Native::new("mod_", &["i64", "i64"], "i64", "hgl_value_rules::modulo(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("mod_", &["f64", "f64"], "f64", "hgl_value_rules::modulo_f64(lhs, rhs)").with_policy(Zero(Some("ieee"))),
    Native::new("mod_", &["i64", "f64"], "f64", "hgl_value_rules::modulo_f64(lhs as f64, rhs)").with_policy(Zero(Some("ieee"))),
    Native::new("mod_", &["f64", "i64"], "f64", "hgl_value_rules::modulo_f64(lhs, rhs as f64)").with_policy(Zero(Some("ieee"))),

    // NUM-3, NUM-9, NUM-10, NUM-12: .error returns a zero divisor as result data.
    Native::new("div_", &["i64", "i64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0, || hgl_value_rules::divide(lhs, rhs))").with_policy(Zero(Some("error"))),
    Native::new("div_", &["f64", "f64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0.0, || lhs / rhs)").with_policy(Zero(Some("error"))),
    Native::new("div_", &["i64", "f64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0.0, || lhs as f64 / rhs)").with_policy(Zero(Some("error"))),
    Native::new("div_", &["f64", "i64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0, || lhs / rhs as f64)").with_policy(Zero(Some("error"))),
    Native::new("floordiv_", &["i64", "i64"], "result<i64, error>", "hgl_value_rules::convert::checked_floor_divide(lhs, rhs)").with_policy(Zero(Some("error"))).raises(),
    Native::new("floordiv_", &["f64", "f64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::floor_divide_f64(lhs, rhs))").with_policy(Zero(Some("error"))),
    Native::new("floordiv_", &["i64", "f64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::floor_divide_f64(lhs as f64, rhs))").with_policy(Zero(Some("error"))),
    Native::new("floordiv_", &["f64", "i64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0, || hgl_value_rules::floor_divide_f64(lhs, rhs as f64))").with_policy(Zero(Some("error"))),
    Native::new("mod_", &["i64", "i64"], "result<i64, error>", "hgl_value_rules::modulo(lhs, rhs)").with_policy(Zero(Some("error"))),
    Native::new("mod_", &["f64", "f64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::modulo_f64(lhs, rhs))").with_policy(Zero(Some("error"))),
    Native::new("mod_", &["i64", "f64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::modulo_f64(lhs as f64, rhs))").with_policy(Zero(Some("error"))),
    Native::new("mod_", &["f64", "i64"], "result<f64, error>", "hgl_value_rules::convert::checked_division(rhs == 0, || hgl_value_rules::modulo_f64(lhs, rhs as f64))").with_policy(Zero(Some("error"))),

    // NUM-6, OPS-3, OPS-12: typed outcomes for ordinary and lifted comparisons.
    Native::new("compare_", &["i64", "f64"], "CmpResult", "hgl_value_rules::compare::i64_f64(lhs, rhs)"),
    Native::new("compare_", &["f64", "i64"], "CmpResult", "hgl_value_rules::compare::f64_i64(lhs, rhs)"),
    Native::new("cmp_outcome_number", &["CmpResult"], "i64", "hgl_value_rules::compare::CmpResult::number(value)"),

    // OPS-5: the Boolean operations over already-evaluated arguments.
    Native::new("and_", &["bool", "bool"], "bool", "lhs && rhs"),
    Native::new("or_", &["bool", "bool"], "bool", "lhs || rhs"),
    Native::new("not_", &["bool"], "bool", "!value"),

    // OPS-6 to OPS-8: a conversion failure is data under .error and escapes under .fail.
    Native::new("convert", &["i64"], "f64", "hgl_value_rules::convert::i64_to_f64(value)"),
    Native::new("convert", &["i64"], "bool", "hgl_value_rules::convert::i64_to_bool(value)"),
    Native::new("convert", &["f64"], "bool", "hgl_value_rules::convert::f64_to_bool(value)"),
    Native::new("convert", &["bool"], "i64", "hgl_value_rules::convert::bool_to_i64(value)"),
    Native::new("convert", &["bool"], "f64", "hgl_value_rules::convert::bool_to_f64(value)"),
    Native::new("convert", &["f64", "Rounding", "i64?"], "result<i64, error>", "hgl_value_rules::convert::f64_to_i64(value, rounding, nan)").with_policy(Invalid(Some("error"))),
    Native::new("convert", &["f64", "Rounding", "i64?"], "i64", "hgl_value_rules::convert::f64_to_i64(value, rounding, nan)").with_policy(Invalid(Some("fail"))).raises(),
    Native::new("convert", &["str"], "result<i64, error>", "hgl_value_rules::convert::str_to_i64(&value)").with_policy(Invalid(Some("error"))),
    Native::new("convert", &["str"], "i64", "hgl_value_rules::convert::str_to_i64(&value)").with_policy(Invalid(Some("fail"))).raises(),
    Native::new("convert", &["str"], "result<f64, error>", "hgl_value_rules::convert::str_to_f64(&value)").with_policy(Invalid(Some("error"))),
    Native::new("convert", &["str"], "f64", "hgl_value_rules::convert::str_to_f64(&value)").with_policy(Invalid(Some("fail"))).raises(),
    Native::new("convert", &["str"], "result<bool, error>", "hgl_value_rules::convert::str_to_bool(&value)").with_policy(Invalid(Some("error"))),
    Native::new("convert", &["str"], "bool", "hgl_value_rules::convert::str_to_bool(&value)").with_policy(Invalid(Some("fail"))).raises(),
    Native::new("compare_", &["T", "T"], "CmpResult", "hgl_value_rules::compare::CmpResult::from_order(lhs.partial_cmp(&rhs))"),
    Native::new("eq_", &["i64", "f64", "f64", "f64"], "bool", "hgl_value_rules::compare::i64_f64(lhs, rhs) == hgl_value_rules::compare::CmpResult::Equivalent"),
    // NUM-4, NUM-11: exact equality is the zero-tolerance case.
    Native::new("eq_", &["i64", "i64", "f64", "f64"], "bool", "lhs == rhs"),
    Native::new("eq_", &["f64", "f64", "f64", "f64"], "bool", "lhs == rhs"),

    // OPS-5. The emitter supplies the expanded arguments in a slice.
    Native::new("all_", &["bool"], "bool", "hgl_value_rules::compare::all(values)"),
    Native::new("any_", &["bool"], "bool", "hgl_value_rules::compare::any(values)"),

    // NUM-3, NUM-12. Both signs of zero select the explicit policy.
    Native::new("div_", &["i64", "i64"], "f64", "if rhs == 0 { f64::NAN } else { hgl_value_rules::divide(lhs, rhs) }").with_policy(Zero(Some("nan"))),
    Native::new("div_", &["i64", "i64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0, || hgl_value_rules::divide(lhs, rhs))").with_policy(Zero(Some("fail"))).raises(),
    Native::new("div_", &["f64", "f64"], "f64", "if rhs == 0.0 { f64::NAN } else { lhs / rhs }").with_policy(Zero(Some("nan"))),
    Native::new("div_", &["f64", "f64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0.0, || lhs / rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("div_", &["i64", "f64"], "f64", "if rhs == 0.0 { f64::NAN } else { lhs as f64 / rhs }").with_policy(Zero(Some("nan"))),
    Native::new("div_", &["i64", "f64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0.0, || lhs as f64 / rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("div_", &["f64", "i64"], "f64", "if rhs == 0 { f64::NAN } else { lhs / rhs as f64 }").with_policy(Zero(Some("nan"))),
    Native::new("div_", &["f64", "i64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0, || lhs / rhs as f64)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("floordiv_", &["f64", "f64"], "f64", "if rhs == 0.0 { f64::NAN } else { hgl_value_rules::floor_divide_f64(lhs, rhs) }").with_policy(Zero(Some("nan"))),
    Native::new("floordiv_", &["f64", "f64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::floor_divide_f64(lhs, rhs))").with_policy(Zero(Some("fail"))).raises(),
    Native::new("floordiv_", &["i64", "f64"], "f64", "if rhs == 0.0 { f64::NAN } else { hgl_value_rules::floor_divide_f64(lhs as f64, rhs) }").with_policy(Zero(Some("nan"))),
    Native::new("floordiv_", &["i64", "f64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::floor_divide_f64(lhs as f64, rhs))").with_policy(Zero(Some("fail"))).raises(),
    Native::new("floordiv_", &["f64", "i64"], "f64", "if rhs == 0 { f64::NAN } else { hgl_value_rules::floor_divide_f64(lhs, rhs as f64) }").with_policy(Zero(Some("nan"))),
    Native::new("floordiv_", &["f64", "i64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0, || hgl_value_rules::floor_divide_f64(lhs, rhs as f64))").with_policy(Zero(Some("fail"))).raises(),
    Native::new("mod_", &["f64", "f64"], "f64", "if rhs == 0.0 { f64::NAN } else { hgl_value_rules::modulo_f64(lhs, rhs) }").with_policy(Zero(Some("nan"))),
    Native::new("mod_", &["f64", "f64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::modulo_f64(lhs, rhs))").with_policy(Zero(Some("fail"))).raises(),
    Native::new("mod_", &["i64", "f64"], "f64", "if rhs == 0.0 { f64::NAN } else { hgl_value_rules::modulo_f64(lhs as f64, rhs) }").with_policy(Zero(Some("nan"))),
    Native::new("mod_", &["i64", "f64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0.0, || hgl_value_rules::modulo_f64(lhs as f64, rhs))").with_policy(Zero(Some("fail"))).raises(),
    Native::new("mod_", &["f64", "i64"], "f64", "if rhs == 0 { f64::NAN } else { hgl_value_rules::modulo_f64(lhs, rhs as f64) }").with_policy(Zero(Some("nan"))),
    Native::new("mod_", &["f64", "i64"], "f64", "hgl_value_rules::convert::checked_division(rhs == 0, || hgl_value_rules::modulo_f64(lhs, rhs as f64))").with_policy(Zero(Some("fail"))).raises(),
];

#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];

#[cfg(test)]
mod tests {
    use crate::tests::module;

    /// FN-6, OPS-5, OPS-6: the ordinary scalar results are written in lifted
    /// calls. This checks the selected bodies without building a generated crate.
    #[test]
    fn lifted_scalar_conversions_and_boolean_calls_are_written() {
        let (written, diagnostics) = module(
            "module m\n\
            fn as_float(n: i64) -> f64 => convert<f64>(n)\n\
            fn as_bool(n: i64) -> bool => convert<bool>(n)\n\
            fn float_flag(n: f64) -> bool => convert<bool>(n)\n\
            fn as_integer(flag: bool) -> i64 => convert<i64>(flag)\n\
            fn flag_float(flag: bool) -> f64 => convert<f64>(flag)\n\
            fn both(a: bool, b: bool) -> bool => and_(a, b)\n\
            fn either(a: bool, b: bool) -> bool => or_(a, b)\n\
            fn opposite(a: bool) -> bool => not_(a)\n",
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        for body in [
            "hgl_value_rules::convert::i64_to_f64(value)",
            "hgl_value_rules::convert::i64_to_bool(value)",
            "hgl_value_rules::convert::f64_to_bool(value)",
            "hgl_value_rules::convert::bool_to_i64(value)",
            "hgl_value_rules::convert::bool_to_f64(value)",
            "lhs && rhs",
            "lhs || rhs",
            "!value",
        ] {
            assert!(written.contains(&format!("let result = {body};")), "{body}");
        }
    }
}
