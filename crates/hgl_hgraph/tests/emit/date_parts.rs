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
        "::hglrt::month_of(::hglrt::checked_whole(input_))",
        "::hglrt::day_of(::hglrt::checked_whole(x_hgl))",
    ] {
        assert_eq!(unit.matches(line).count(), 1, "`{line}` in:\n{unit}");
    }
    assert_eq!(unit.matches("::hglrt::year_of(").count(), 2, "{unit}");
}

/// EXPR-7, TIME-9a.3: a property has no child. In a hook it is read of the
/// value that a child holds, however the child is reached: in a loop over
/// plain abstract structs, below a list, a dictionary, a tuple or a struct.
#[test]
fn a_property_is_read_of_the_value_a_child_holds() {
    let unit = written(
        r#"module m
abstract struct Event {
    at: datetime
    data: bytes
}
struct Fill: Event { size: i64 }
struct Row { at: datetime }
fn shown(events: dict<str, Event>) -> i64 {
    when {
        var total = 0
        for name, event in events {
            total += event.at.hour
            if event.data.is_contiguous { total += 1 }
        }
        return total
    }
}
fn listed(rows: list<Row>) -> i64 { when valid(rows[0].at) { return rows[0].at.minute } }
fn keyed(rows: dict<str, Row>) -> i64 { when valid(rows["a"].at) { return rows["a"].at.second } }
fn pair(row: tuple<date, i64>) -> i64 { when valid(row[0]) { return row[0].year } }
fn field(row: Row) -> i64 { when valid(row.at) { return row.at.month } }
"#,
    );
    for line in [
        "::hglrt::hour_of(::hglrt::checked_whole(::hglrt::child<0>(event_hgl), ",
        "(::hglrt::checked_whole(::hglrt::child<1>(event_hgl), ",
        ")).is_contiguous()",
        "::hglrt::minute_of(::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child(rows_hgl, 0, ",
        "::hglrt::second_of(::hglrt::checked_whole(::hglrt::child<0>(::hglrt::keyed_child(rows_hgl, ",
        "::hglrt::year_of(::hglrt::checked_whole(::hglrt::child<0>(row_hgl)))",
        "::hglrt::month_of(::hglrt::checked_whole(::hglrt::child<0>(row_hgl)))",
    ] {
        assert_eq!(unit.matches(line).count(), 1, "`{line}` in:\n{unit}");
    }
}
