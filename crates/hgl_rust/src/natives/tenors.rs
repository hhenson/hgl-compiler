//! Core's native functions for tenors and their calendar primitives in the Rust transpiler.

use super::Native;

/// The declarations with Rust bodies.
pub(super) const WRITTEN: &[Native] = &[];

#[cfg(test)]
const PORT: &str = "Tenor natives (#3281)";
#[cfg(test)]
const ENUMS: &str = "Enum representation (3c)";

/// The declarations waiting for Rust bodies.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const DEFERRED: &[super::Deferred] = &[
    ("native impl const fn add_(lhs: tenor, rhs: tenor) -> tenor", PORT),
    ("native impl const fn sub_(lhs: tenor, rhs: tenor) -> tenor", PORT),
    ("native impl const fn neg_(value: tenor) -> tenor", PORT),
    ("native impl const fn mul_(lhs: tenor, rhs: i64) -> tenor", PORT),
    ("native impl const fn compare_(lhs: tenor, rhs: tenor) -> CmpResult", PORT),
    ("native impl const fn convert(value: tenor) -> str", PORT),
    ("native const fn business_days(value: tenor) -> i64?", PORT),
    ("native const fn moved(day: date, by: tenor) -> date", PORT),
    ("native const fn weekend(day: date) -> bool", PORT),
    ("native const fn same_month(lhs: date, rhs: date) -> bool", PORT),
    ("native const fn rolling_number(value: Rolling) -> i64", ENUMS),
];
