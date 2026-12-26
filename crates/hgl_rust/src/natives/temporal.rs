//! Core's native functions for dates, times and durations in the Rust transpiler.

use super::Native;

/// The declarations with Rust bodies.
pub(super) const WRITTEN: &[Native] = &[];

#[cfg(test)]
const PORT: &str = "Civil time and duration natives (#3280)";

/// The declarations waiting for Rust bodies.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const DEFERRED: &[super::Deferred] = &[
    ("native impl const fn neg_(value: duration) -> duration", PORT),
    ("native impl const fn add_(lhs: duration, rhs: duration) -> duration", PORT),
    ("native impl const fn add_(lhs: datetime, rhs: duration) -> datetime", PORT),
    ("native impl const fn add_(lhs: date, rhs: duration) -> civil_datetime", PORT),
    ("native impl const fn add_(lhs: civil_datetime, rhs: duration) -> civil_datetime", PORT),
    ("native impl const fn add_(lhs: date, rhs: time) -> civil_datetime", PORT),
    ("native impl const fn sub_(lhs: duration, rhs: duration) -> duration", PORT),
    ("native impl const fn sub_(lhs: datetime, rhs: duration) -> datetime", PORT),
    ("native impl const fn sub_(lhs: date, rhs: duration) -> civil_datetime", PORT),
    ("native impl const fn sub_(lhs: civil_datetime, rhs: duration) -> civil_datetime", PORT),
    ("native impl const fn sub_(lhs: datetime, rhs: datetime) -> duration", PORT),
    ("native impl const fn sub_(lhs: date, rhs: date) -> duration", PORT),
    ("native impl const fn sub_(lhs: civil_datetime, rhs: civil_datetime) -> duration", PORT),
    ("native impl const fn mul_(lhs: duration, rhs: i64) -> duration", PORT),
    ("native impl const fn mul_(lhs: duration, rhs: f64) -> duration", PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy = .fail>(lhs: duration, rhs: i64) -> duration
    requires zero == .fail"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: duration, rhs: i64) -> result<duration, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy = .fail>(lhs: duration, rhs: f64) -> duration
    requires zero == .fail"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: duration, rhs: f64) -> result<duration, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy = .ieee>(lhs: duration, rhs: duration) -> f64
    requires zero in {.ieee, .nan, .fail}"#, PORT),
    (r#"native impl const fn div_<const zero: ZeroPolicy>(lhs: duration, rhs: duration) -> result<f64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn floordiv_<const zero: ZeroPolicy = .fail>(lhs: duration, rhs: duration) -> i64
    requires zero == .fail"#, PORT),
    (r#"native impl const fn floordiv_<const zero: ZeroPolicy>(lhs: duration, rhs: duration) -> result<i64, error>
    requires zero == .error"#, PORT),
    (r#"native impl const fn mod_<const zero: ZeroPolicy = .fail>(lhs: duration, rhs: duration) -> duration
    requires zero == .fail"#, PORT),
    (r#"native impl const fn mod_<const zero: ZeroPolicy>(lhs: duration, rhs: duration) -> result<duration, error>
    requires zero == .error"#, PORT),
    ("native impl const fn convert(value: date) -> datetime", PORT),
    ("native impl const fn convert(value: datetime) -> date", PORT),
];
