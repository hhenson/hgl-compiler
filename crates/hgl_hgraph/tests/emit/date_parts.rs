//! The date and clock properties as they are written (TYPE-2, core's IDX-8):
//! each is the library's function of its name.

use crate::module as written;

/// TYPE-2, FN-6: a property is read of a value, and of what a connection has.
/// ERR-12: a `T?` in value code is read as its value first.
#[test]
fn a_property_is_the_librarys_function_of_its_name() {
    let unit = written(
        r#"module m
struct Trade { at: datetime }
const fn year(x: date) -> i64 => x.year
const fn month(x: date) -> i64 => getattr_(x, "month")
const fn day(x: civil_datetime) -> i64 => x.day
const fn hour(x: zoned_datetime) -> i64 => x.hour
const fn minute(x: time) -> i64 => x.minute
const fn second(x: zoned_time) -> i64 => x.second
const fn microsecond(x: Trade) -> i64 => x.at.microsecond
const fn maybe(x: date?) -> i64 => x.year
fn lifted(x: date) -> i64 => x.month
fn hook(x: date) -> i64 {
    when modified(x) { return x.day }
}
"#,
    );
    for line in [
        "return ::hglrt::year_of(x_hgl);",
        "return ::hglrt::month_of(x_hgl);",
        "return ::hglrt::day_of(x_hgl);",
        "return ::hglrt::hour_of(x_hgl);",
        "return ::hglrt::minute_of(x_hgl);",
        "return ::hglrt::second_of(x_hgl);",
        "return ::hglrt::microsecond_of((x_hgl).at_hgl);",
        "::hglrt::month_of(::hglrt::checked_value(input_))",
        "::hglrt::day_of(::hglrt::checked_value(x_hgl))",
    ] {
        assert_eq!(unit.matches(line).count(), 1, "`{line}` in:\n{unit}");
    }
    assert_eq!(unit.matches("::hglrt::year_of(").count(), 2, "{unit}");
}
