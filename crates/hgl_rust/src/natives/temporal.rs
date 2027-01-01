//! Core's native functions for dates, times and durations in the Rust transpiler.
//! OPS-2, OPS-3 and OPS-12 use the shared generic comparison declaration in the
//! numbers inventory. Rust ordering and equality implement the temporal value rules.

use hgl_analyser::{Scalar, ScalarProperty, Type};

use super::{Native, Policy::Zero};

/// The declarations with Rust bodies. Result payloads still need emitter support.
#[rustfmt::skip]
pub(super) const WRITTEN: &[Native] = &[
    // OPS-1, OPS-10: checked temporal arithmetic.
    Native::new("neg_", &["duration"], "duration", "hgl_value_rules::temporal::Duration::negated(value)").raises(),
    Native::new("add_", &["duration", "duration"], "duration", "hgl_value_rules::temporal::Duration::plus(lhs, rhs)").raises(),
    Native::new("add_", &["datetime", "duration"], "datetime", "hgl_value_rules::temporal::DateTime::plus(lhs, rhs)").raises(),
    Native::new("add_", &["date", "duration"], "civil_datetime", "hgl_value_rules::temporal::Date::plus(lhs, rhs)").raises(),
    Native::new("add_", &["civil_datetime", "duration"], "civil_datetime", "hgl_value_rules::temporal::CivilDateTime::plus(lhs, rhs)").raises(),
    Native::new("add_", &["date", "time"], "civil_datetime", "hgl_value_rules::temporal::Date::at(lhs, rhs)"),
    Native::new("sub_", &["duration", "duration"], "duration", "hgl_value_rules::temporal::Duration::minus(lhs, rhs)").raises(),
    Native::new("sub_", &["datetime", "duration"], "datetime", "hgl_value_rules::temporal::DateTime::minus(lhs, rhs)").raises(),
    Native::new("sub_", &["date", "duration"], "civil_datetime", "hgl_value_rules::temporal::Date::minus(lhs, rhs)").raises(),
    Native::new("sub_", &["civil_datetime", "duration"], "civil_datetime", "hgl_value_rules::temporal::CivilDateTime::minus(lhs, rhs)").raises(),
    Native::new("sub_", &["datetime", "datetime"], "duration", "hgl_value_rules::temporal::DateTime::since(lhs, rhs)"),
    Native::new("sub_", &["date", "date"], "duration", "hgl_value_rules::temporal::Date::since(lhs, rhs)"),
    Native::new("sub_", &["civil_datetime", "civil_datetime"], "duration", "hgl_value_rules::temporal::CivilDateTime::since(lhs, rhs)"),
    Native::new("mul_", &["duration", "i64"], "duration", "hgl_value_rules::temporal::Duration::times(lhs, rhs)").raises(),
    Native::new("mul_", &["duration", "f64"], "duration", "hgl_value_rules::temporal::Duration::times_f64(lhs, rhs)").raises(),

    // NUM-3, NUM-9, NUM-10, NUM-12, OPS-10 and OPS-13: .error returns a zero-divisor
    // error as a value. Range errors still escape as faults.
    Native::new("div_", &["duration", "i64"], "duration", "hgl_value_rules::temporal::Duration::divided_by(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("div_", &["duration", "i64"], "result<duration, error>", "hgl_value_rules::temporal::zero_as_error(lhs.divided_by(rhs))").with_policy(Zero(Some("error"))).raises(),
    Native::new("div_", &["duration", "f64"], "duration", "hgl_value_rules::temporal::Duration::divided_by_f64(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("div_", &["duration", "f64"], "result<duration, error>", "hgl_value_rules::temporal::zero_as_error(lhs.divided_by_f64(rhs))").with_policy(Zero(Some("error"))).raises(),
    Native::new("div_", &["duration", "duration"], "f64", "hgl_value_rules::temporal::Duration::ratio(lhs, rhs)").with_policy(Zero(Some("ieee"))),
    Native::new("div_", &["duration", "duration"], "f64", "hgl_value_rules::temporal::Duration::ratio_or_nan(lhs, rhs)").with_policy(Zero(Some("nan"))),
    Native::new("div_", &["duration", "duration"], "f64", "hgl_value_rules::temporal::Duration::checked_ratio(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("div_", &["duration", "duration"], "result<f64, error>", "hgl_value_rules::temporal::Duration::checked_ratio(lhs, rhs)").with_policy(Zero(Some("error"))),
    Native::new("floordiv_", &["duration", "duration"], "i64", "hgl_value_rules::temporal::Duration::floor_divided_by(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("floordiv_", &["duration", "duration"], "result<i64, error>", "hgl_value_rules::temporal::zero_as_error(lhs.floor_divided_by(rhs))").with_policy(Zero(Some("error"))).raises(),
    Native::new("mod_", &["duration", "duration"], "duration", "hgl_value_rules::temporal::Duration::modulo(lhs, rhs)").with_policy(Zero(Some("fail"))).raises(),
    Native::new("mod_", &["duration", "duration"], "result<duration, error>", "hgl_value_rules::temporal::Duration::modulo(lhs, rhs)").with_policy(Zero(Some("error"))),

    // OPS-4, OPS-6: both conversions use UTC.
    Native::new("convert", &["date"], "datetime", "hgl_value_rules::temporal::Date::in_utc(value)"),
    Native::new("convert", &["datetime"], "date", "hgl_value_rules::temporal::DateTime::date(value)"),
];

/// Bodies of natives that the pinned core does not declare yet (NATIVE-1). Each has an
/// `ahead` row in `hgl_lower::operations`. Move one to [`WRITTEN`] when the pin declares it.
#[rustfmt::skip]
pub(super) const AHEAD: &[Native] = &[
    // TYPE-2 (#5738, hgl_core#1046).
    Native::new("time_after_midnight", &["duration"], "time", "hgl_value_rules::temporal::Duration::after_midnight(since)").over(&["since"]).raises(),
];

/// IDX-8, TYPE-2, TYPE-24. The Rust of the property `member` of `value`, which is the Rust
/// of a place that holds a `ty`. A `datetime` is read in UTC. `None` for a type with a
/// zone, which has no Rust here.
pub(crate) fn property(ty: &Type, member: usize, value: &str) -> Option<String> {
    let property = ty.scalar_properties().get(member)?;
    let Type::Scalar(scalar) = ty else {
        return None;
    };
    let both = matches!(scalar, Scalar::Datetime | Scalar::CivilDatetime);
    let date = match scalar {
        Scalar::Date => Some(value.to_owned()),
        _ => both.then(|| format!("{value}.date()")),
    };
    let time = match scalar {
        Scalar::Time => Some(value.to_owned()),
        _ => both.then(|| format!("{value}.time()")),
    };
    let part = |place: usize| Some(format!("i64::from({}.parts().{place})", date.as_ref()?));
    // A time of day is not below zero. So these are whole divisions, and as calls they need
    // no parentheses.
    let clock = |unit: &str, of: &str| {
        let micros = format!("{}.micros()", time.as_ref()?);
        Some(format!("{micros}.div_euclid({unit}).rem_euclid({of})"))
    };
    match property {
        // TYPE-24. The engine has the octets of a `bytes` in one block.
        ScalarProperty::IsContiguous => Some("true".to_owned()),
        ScalarProperty::Year => part(0),
        ScalarProperty::Month => part(1),
        ScalarProperty::Day => part(2),
        ScalarProperty::Hour => clock("3_600_000_000", "24"),
        ScalarProperty::Minute => clock("60_000_000", "60"),
        ScalarProperty::Second => clock("1_000_000", "60"),
        ScalarProperty::Microsecond => clock("1", "1_000_000"),
    }
}

/// Every declaration owned by this family has a body.
#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];

/// Policy coverage for the transpiler's temporal native bodies.
#[cfg(test)]
mod tests {
    use hgl_analyser::{Scalar, Type};

    use super::{WRITTEN, Zero, property};

    /// IDX-9, TYPE-24. The engine has the octets in one block. No connection of a `bytes`
    /// reaches this yet, and its type is refused where it is declared.
    #[test]
    fn a_bytes_is_contiguous() {
        let read = property(&Type::Scalar(Scalar::Bytes), 0, "whole");
        assert_eq!(read.as_deref(), Some("true"));
    }

    /// NUM-3, NUM-9, NUM-10, NUM-12: each ratio policy has its own body.
    /// Only `.fail` routes a zero divisor as an execution failure.
    #[test]
    fn duration_ratio_bodies_match_their_policies() {
        let bodies: Vec<_> = WRITTEN
            .iter()
            .filter(|native| native.name == "div_" && native.parameters == ["duration", "duration"])
            .map(|native| (native.policy, native.result, native.rust, native.fails))
            .collect();
        let expected = [
            (
                Zero(Some("ieee")),
                "f64",
                "hgl_value_rules::temporal::Duration::ratio(lhs, rhs)",
                false,
            ),
            (
                Zero(Some("nan")),
                "f64",
                "hgl_value_rules::temporal::Duration::ratio_or_nan(lhs, rhs)",
                false,
            ),
            (
                Zero(Some("fail")),
                "f64",
                "hgl_value_rules::temporal::Duration::checked_ratio(lhs, rhs)",
                true,
            ),
            (
                Zero(Some("error")),
                "result<f64, error>",
                "hgl_value_rules::temporal::Duration::checked_ratio(lhs, rhs)",
                false,
            ),
        ];
        for body in expected {
            assert!(
                bodies.contains(&body),
                "missing duration ratio body {body:?}"
            );
        }
        assert_eq!(
            bodies.len(),
            expected.len(),
            "unexpected duration ratio bodies"
        );
    }
}
