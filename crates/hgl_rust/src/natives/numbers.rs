//! Core's native functions for arithmetic, comparison, logic and numeric
//! conversions in the Rust transpiler.

use super::{Native, Policy::Zero};

/// The declarations with Rust bodies (NUM-1 to NUM-3, NUM-12). For floating
/// division and modulo, only `.ieee` is written. `.nan` and `.fail` for the
/// same declarations still wait for #3278.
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

#[cfg(test)]
const PORT: &str = "Numeric and Boolean natives (#3278)";
#[cfg(test)]
const SHARED_ORDER: &str = "Shared scalar comparison (#3278, #3279, #3280)";

/// The declarations waiting for Rust bodies.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const DEFERRED: &[super::Deferred] = &[
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: i64, rhs: i64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: f64, rhs: f64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: i64, rhs: f64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: f64, rhs: i64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn floordiv_<const zero: ZeroPolicy>(lhs: i64, rhs: i64) -> result<i64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn floordiv_<const zero: ZeroPolicy>(lhs: f64, rhs: f64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn floordiv_<const zero: ZeroPolicy>(lhs: i64, rhs: f64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn floordiv_<const zero: ZeroPolicy>(lhs: f64, rhs: i64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn mod_<const zero: ZeroPolicy>(lhs: i64, rhs: i64) -> result<i64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn mod_<const zero: ZeroPolicy>(lhs: f64, rhs: f64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn mod_<const zero: ZeroPolicy>(lhs: i64, rhs: f64) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn mod_<const zero: ZeroPolicy>(lhs: f64, rhs: i64) -> result<f64, error>
    requires zero == .error"#, PORT),
    ("native impl const fn eq_{abs: f64 = 0.0, rel: f64 = 0.0}(lhs: i64, rhs: i64) -> bool", PORT),
    ("native impl const fn eq_{abs: f64 = 0.0, rel: f64 = 0.0}(lhs: f64, rhs: f64) -> bool", PORT),
    ("native impl const fn eq_{abs: f64 = 0.0, rel: f64 = 0.0}(lhs: i64, rhs: f64) -> bool", PORT),
    (r#"native impl const fn compare_<T>(lhs: T, rhs: T) -> CmpResult
    requires T in {i64, f64, str, bool, date, time, datetime, civil_datetime, duration}"#, SHARED_ORDER),
    ("native impl const fn compare_(lhs: i64, rhs: f64) -> CmpResult", PORT),
    ("native impl const fn compare_(lhs: f64, rhs: i64) -> CmpResult", PORT),
    ("native impl const fn convert(value: i64) -> f64", PORT),
    ("native impl const fn convert(value: i64) -> bool", PORT),
    ("native impl const fn convert(value: f64) -> bool", PORT),
    ("native impl const fn convert(value: bool) -> i64", PORT),
    ("native impl const fn convert(value: bool) -> f64", PORT),
    ("native impl const fn and_(lhs: bool, rhs: bool) -> bool", PORT),
    ("native impl const fn or_(lhs: bool, rhs: bool) -> bool", PORT),
    ("native impl const fn not_(value: bool) -> bool", PORT),
    ("native impl const fn all_(values: ...bool) -> bool", PORT),
    ("native impl const fn any_(values: ...bool) -> bool", PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy = .error>(
    value: f64,
    rounding: Rounding = .truncate,
    nan: i64? = null,
) -> result<i64, error>
    requires invalid == .error"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy>(
    value: f64,
    rounding: Rounding = .truncate,
    nan: i64? = null,
) -> i64
    requires invalid == .fail"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy = .error>(value: str) -> result<i64, error>
    requires invalid == .error"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy>(value: str) -> i64
    requires invalid == .fail"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy = .error>(value: str) -> result<f64, error>
    requires invalid == .error"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy>(value: str) -> f64
    requires invalid == .fail"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy = .error>(value: str) -> result<bool, error>
    requires invalid == .error"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy>(value: str) -> bool
    requires invalid == .fail"#, PORT),
    ("native const fn cmp_outcome_number(value: CmpResult) -> i64", PORT),
];
