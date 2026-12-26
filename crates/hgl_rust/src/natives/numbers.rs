//! Core's native functions for arithmetic, comparison, logic and numeric conversions in the Rust transpiler.

use super::{Native, Policy::Zero};

/// The declarations with Rust bodies.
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
];

/// The declarations waiting for Rust bodies.
#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];
