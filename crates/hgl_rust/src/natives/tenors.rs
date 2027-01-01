//! Core's native functions for tenors and their calendar primitives in the Rust transpiler.

use super::Native;

/// The declarations with Rust bodies. TEN-6 and TEN-7 are HGL in calendar.hgl.
#[rustfmt::skip]
pub(super) const WRITTEN: &[Native] = &[
    // TEN-2
    Native::new("add_", &["tenor", "tenor"], "tenor", "hgl_value_rules::tenors::Tenor::plus(lhs, rhs)").raises(),
    Native::new("sub_", &["tenor", "tenor"], "tenor", "hgl_value_rules::tenors::Tenor::minus(lhs, rhs)").raises(),
    Native::new("neg_", &["tenor"], "tenor", "hgl_value_rules::tenors::Tenor::negated(value)").raises(),
    Native::new("mul_", &["tenor", "i64"], "tenor", "hgl_value_rules::tenors::Tenor::times(lhs, rhs)").raises(),
    // TEN-3, TEN-9
    Native::new("compare_", &["tenor", "tenor"], "CmpResult", "hgl_value_rules::compare::CmpResult::from_order(lhs.partial_cmp(&rhs))"),
    Native::new("convert", &["tenor"], "str", "hgl_value_rules::tenors::Tenor::to_string(&value)"),
    // TEN-1, TEN-4, TEN-5, TEN-8
    Native::new("business_days", &["tenor"], "i64?", "hgl_value_rules::tenors::Tenor::business_days(value)"),
    Native::new("moved", &["date", "tenor"], "date", "hgl_value_rules::tenors::moved(day, by)").raises(),
    Native::new("weekend", &["date"], "bool", "hgl_value_rules::tenors::weekend(day)"),
    Native::new("same_month", &["date", "date"], "bool", "hgl_value_rules::tenors::same_month(lhs, rhs)"),
];

/// Every declaration of this family is written.
#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];

/// TEN-8: the member's own number, as its place in the declaration gives it.
#[cfg(test)]
pub(super) const ELSEWHERE: &[super::Elsewhere] = &[(
    "native const fn rolling_number(value: Rolling) -> i64",
    "Written in value code (`nodes::enums`)",
)];

/// TEN-1 to TEN-5, TEN-8, TEN-9: exercise every written native in both
/// parts of the shared table. Only the fallible rows may raise an ERR-15 code.
#[test]
fn each_native_has_edges_and_seeded_cases() {
    let cases = include_str!("../../../../runtime/hgraph/tests/tenor_cases.inc");
    let (edges, seeded) = cases.split_once("# Seed").unwrap();
    for native in WRITTEN {
        let op = native.name.trim_end_matches('_');
        let is_case = |line: &str| line.split_whitespace().next() == Some(op);
        assert!(edges.lines().any(is_case), "missing edges for {op}");
        assert!(seeded.lines().any(is_case), "missing seeded cases for {op}");
        let fails = cases.lines().any(|line| {
            is_case(line)
                && matches!(
                    line.split_whitespace().next_back(),
                    Some("numeric.out_of_range" | "tenor.mixed_units")
                )
        });
        assert_eq!(native.fails, fails, "failure handling of {op}");
    }
}
