//! Dates, times and durations by the table of cases that the C++ library's
//! tests read too, and the calendar day by day.

use super::{real, whole, written, written_f64};
use crate::Fault;
use crate::compare::CmpResult;
use crate::temporal::{CivilDateTime, Date, DateTime, Duration, Time, zero_as_error};

/// The cases shared with `runtime/hgraph/tests/temporal_tests.cpp`. The file
/// says what a row is.
const CASES: &str = include_str!("../../../../runtime/hgraph/tests/temporal_cases.inc");

fn duration(text: &str) -> Duration {
    Duration::from_micros(whole(text))
}

fn date(text: &str) -> Date {
    let days = whole(text).try_into().ok();
    days.and_then(Date::from_days)
        .unwrap_or_else(|| panic!("`{text}` is no date"))
}

fn time(text: &str) -> Time {
    Time::from_micros(whole(text)).unwrap_or_else(|| panic!("`{text}` is no time"))
}

fn instant(text: &str) -> DateTime {
    DateTime::from_micros(whole(text)).unwrap_or_else(|| panic!("`{text}` is no instant"))
}

fn local(text: &str) -> CivilDateTime {
    CivilDateTime::from_micros(whole(text)).unwrap_or_else(|| panic!("`{text}` is no local time"))
}

/// NUM-9, NUM-10: distinguish the result value from a failure of the call.
fn checked<T>(result: Result<Result<T, Fault>, Fault>, value: impl FnOnce(T) -> String) -> String {
    match result {
        Ok(Ok(result)) => format!("ok:{}", value(result)),
        Ok(Err(error)) => format!("err:{}", error.code()),
        Err(fault) => format!("{fault:?}"),
    }
}

/// OPS-2, OPS-3, OPS-12: equality is the equivalent outcome of temporal order.
fn order<T: PartialOrd>(left: T, right: T) -> String {
    let order = CmpResult::from_order(left.partial_cmp(&right));
    assert_eq!(left == right, order == CmpResult::Equivalent);
    match order {
        CmpResult::Less => "less",
        CmpResult::Equivalent => "equivalent",
        CmpResult::Greater => "greater",
        CmpResult::Unordered => "unordered",
    }
    .to_owned()
}

/// The result of a row's operation, as a row writes it. The right operand is
/// empty where there is none.
fn result_of(operation: &str, left: &str, right: &str) -> String {
    let micros = |result: Result<Duration, Fault>| written(result.map(Duration::micros));
    let instants = |result: Result<DateTime, Fault>| written(result.map(DateTime::micros));
    let locals = |result: Result<CivilDateTime, Fault>| written(result.map(CivilDateTime::micros));
    match operation {
        "negate" => micros(duration(left).negated()),
        "add" => micros(duration(left).plus(duration(right))),
        "subtract" => micros(duration(left).minus(duration(right))),
        "multiply" => micros(duration(left).times(whole(right))),
        "multiply_f64" => micros(duration(left).times_f64(real(right))),
        "divide" => micros(duration(left).divided_by(whole(right))),
        "divide_f64" => micros(duration(left).divided_by_f64(real(right))),
        "divide_error" => checked(
            zero_as_error(duration(left).divided_by(whole(right))),
            |value| value.micros().to_string(),
        ),
        "divide_f64_error" => checked(
            zero_as_error(duration(left).divided_by_f64(real(right))),
            |value| value.micros().to_string(),
        ),
        "ratio" => written_f64(duration(left).ratio(duration(right))),
        "ratio_nan" => written_f64(duration(left).ratio_or_nan(duration(right))),
        "ratio_fail" => match duration(left).checked_ratio(duration(right)) {
            Ok(ratio) => written_f64(ratio),
            Err(fault) => format!("{fault:?}"),
        },
        "ratio_error" => checked(
            Ok(duration(left).checked_ratio(duration(right))),
            written_f64,
        ),
        "floor_divide" => written(duration(left).floor_divided_by(duration(right))),
        "floor_divide_error" => checked(
            zero_as_error(duration(left).floor_divided_by(duration(right))),
            |value| value.to_string(),
        ),
        "modulo" => micros(duration(left).modulo(duration(right))),
        "modulo_error" => checked(Ok(duration(left).modulo(duration(right))), |value| {
            value.micros().to_string()
        }),
        "datetime_add" => instants(instant(left).plus(duration(right))),
        "datetime_subtract" => instants(instant(left).minus(duration(right))),
        "datetime_since" => micros(Ok(instant(left).since(instant(right)))),
        "civil_add" => locals(local(left).plus(duration(right))),
        "civil_subtract" => locals(local(left).minus(duration(right))),
        "civil_since" => micros(Ok(local(left).since(local(right)))),
        "date_add" => locals(date(left).plus(duration(right))),
        "date_subtract" => locals(date(left).minus(duration(right))),
        "date_since" => micros(Ok(date(left).since(date(right)))),
        "date_at" => locals(Ok(date(left).at(time(right)))),
        "date_in_utc" => instants(Ok(date(left).in_utc())),
        "datetime_date" => instant(left).date().days().to_string(),
        "duration_compare" => order(duration(left), duration(right)),
        "date_compare" => order(date(left), date(right)),
        "time_compare" => order(time(left), time(right)),
        "datetime_compare" => order(instant(left), instant(right)),
        "civil_compare" => order(local(left), local(right)),
        _ => panic!("no operation `{operation}`"),
    }
}

/// OPS-1 to OPS-4, OPS-10, OPS-12, OPS-13, NUM-3, NUM-9, NUM-10, NUM-12:
/// every row of the shared table.
#[test]
fn the_shared_cases_hold() {
    let mut rows = 0;
    let mut wrong = Vec::new();
    for line in CASES.lines() {
        // The lines that make the file a C++ string, comments and blank lines.
        if ["R\"cases(", ")cases\"", ""].contains(&line) || line.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let (operation, left, right, expected) = match words[..] {
            [operation, left, expected] => (operation, left, "", expected),
            [operation, left, right, expected] => (operation, left, right, expected),
            _ => panic!("no case in `{line}`"),
        };
        rows += 1;
        let found = result_of(operation, left, right);
        if found != expected {
            wrong.push(format!("{line}: found {found}"));
        }
    }
    println!("{rows} shared temporal rows");
    assert!(rows > 500, "only {rows} rows were read");
    assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
}

/// TYPE-2: the days of the years 1 to 9999 one after the other, by the lengths
/// of the months.
#[test]
fn each_day_follows_the_one_before() {
    let mut days = Date::new(1, 1, 1).expect("the first day").days();
    assert_eq!(Date::from_days(days - 1), None);
    // 0001-01-01 is a Monday.
    let mut of_week = 1;
    for year in 1..=9999 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let february = if leap { 29 } else { 28 };
        let mut of_year = 1;
        for (month, length) in (1..).zip([31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]) {
            for day in 1..=length {
                let date = Date::from_days(days).expect("a day of those years");
                assert_eq!(date.parts(), (year, month, day));
                assert_eq!((date.of_year(), date.of_week()), (of_year, of_week));
                days += 1;
                of_year += 1;
                of_week = (of_week + 1) % 7;
            }
            // Both ways, at each end of the month.
            let last = Date::new(year, month, length).map(Date::days);
            assert_eq!(last, Some(days - 1));
            let first = Date::new(year, month, 1).map(Date::days);
            assert_eq!(first, Some(days - length));
            assert_eq!(Date::new(year, month, length + 1), None);
        }
    }
    assert_eq!(Date::from_days(days), None);
    assert_eq!(Date::new(1970, 1, 1), Some(Date::default()));
}

/// TYPE-2: no value is made outside its type's range.
#[test]
fn a_value_outside_its_range_is_none() {
    for (year, month, day) in [
        (0, 12, 31),
        (10_000, 1, 1),
        (2026, 0, 1),
        (2026, 13, 1),
        (2026, 1, 0),
        (2026, 12, 32),
        (i32::MIN, 1, 1),
        (2026, i32::MAX, i32::MAX),
    ] {
        assert_eq!(Date::new(year, month, day), None, "{year}-{month}-{day}");
    }
    assert_eq!(Date::from_days(i32::MIN), None);
    let day = 86_400_000_000;
    assert!(Time::from_micros(day - 1).is_some());
    assert_eq!(
        (Time::from_micros(day), Time::from_micros(-1)),
        (None, None)
    );
    let first = i64::from(Date::new(1, 1, 1).expect("the first day").days()) * day;
    let last = (i64::from(Date::new(9999, 12, 31).expect("the last day").days()) + 1) * day - 1;
    for (at, made) in [
        (first - 1, false),
        (first, true),
        (last, true),
        (last + 1, false),
    ] {
        assert_eq!(DateTime::from_micros(at).is_some(), made, "{at}");
        assert_eq!(CivilDateTime::from_micros(at).is_some(), made, "{at}");
    }
}

/// OPS-2: an earlier one is below a later one, on both sides of 1970, and a
/// duration by its signed length.
#[test]
fn values_are_ordered_by_their_time() {
    assert!(Date::new(1969, 12, 31) < Date::new(1970, 1, 1));
    assert!(DateTime::from_micros(-1) < DateTime::from_micros(0));
    assert!(CivilDateTime::from_micros(-1) < CivilDateTime::from_micros(0));
    assert!(Duration::from_micros(-300) < Duration::default());
}
