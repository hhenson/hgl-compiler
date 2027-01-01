//! The date and clock properties, `trade.year` and `at.hour` (TYPE-2, core's
//! IDX-8; GEN-19, condition 6): where each is read, and what rejects.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::marked;

const DATE: [&str; 3] = ["year", "month", "day"];
const CLOCK: [&str; 4] = ["hour", "minute", "second", "microsecond"];

/// TYPE-2: each type has the properties of its row of the table, each an
/// `i64`, by the dot and by `getattr_`. GEN-19, condition 6: it has no other,
/// and a `duration`, a `tenor` and a `timezone` have none.
#[test]
fn each_type_has_the_properties_of_its_row() {
    for (ty, date, clock) in [
        ("date", true, false),
        ("time", false, true),
        ("zoned_time", false, true),
        ("civil_datetime", true, true),
        ("datetime", true, true),
        ("zoned_datetime", true, true),
        ("duration", false, false),
        ("tenor", false, false),
        ("timezone", false, false),
    ] {
        let rule = if date || clock { "TYPE-2" } else { "EXPR-7" };
        let mut source = "module m\n".to_string();
        let rows = (DATE.iter().map(|name| (name, date)))
            .chain(CLOCK.iter().map(|name| (name, clock)))
            .chain([(&"banana", false), (&"day_of_week", false)]);
        for (name, has) in rows {
            let mark = if has {
                String::new()
            } else {
                format!(" #! name/member.unknown {rule}")
            };
            source += &format!("const fn dot_{name}(at: {ty}) -> i64 => at.{name}{mark}\n");
            source += &format!(
                "const fn call_{name}(at: {ty}) -> i64 => getattr_(at, \"{name}\"){mark}\n"
            );
        }
        marked(&[("m.hgl", &source)]);
    }
}

/// FN-6, GEN-19e, ERR-12, FN-1: read of a value, a part, a `T?` and a result,
/// in value code, a hook and a graph, where it lifts. What it gives of a
/// `const` parameter is fixed.
#[test]
fn a_property_is_read_wherever_its_value_is() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Trade {
    day: date
    settles: date?
    at: datetime
}
const fn of_values(x: date, z: result<date, error>, y: date?) -> i64 => x.year + y.month + z.day
const fn of_parts(trade: Trade, days: list<date>) -> i64 =>
    trade.day.year + trade.settles.month + trade.at.hour + days[0].day
const fn of_a_literal() -> i64 => (@2024-02-29).day
const fn by_name(x: date?) -> i64 => getattr_(x, "month")
const fn typed(x: date) -> i64 => getattr_<date, i64>(x, "month")
const fn mistyped(x: date) -> str => x.month #! type/type.mismatch EXPR-5
fn lifted(x: date) -> i64 => x.month
fn lifted_by_name(x: zoned_datetime) -> i64 => getattr_(x, "hour")
fn lifted_of_a_field(trade: Trade) -> i64 => trade.at.hour
fn lifted_of_an_atomic(trade: atomic<Trade>) -> i64 => trade.at.hour
fn in_a_hook(x: date, y: date?) -> i64 {
    when modified(x) && valid(y) { return x.day + y.day }
}
fn takes(x: i64, const one: i64) -> i64 {
    when { return one }
}
fn fixed(x: i64, const opens: time) -> i64 => takes(x, opens.hour)
"#,
    )]);
}

/// GEN-19e, condition 3, ERR-15: in composition a property is read of no
/// connection of a `T?` or of a result, but where a null test has proved the
/// value (ERR-12). An ordinary `T?` that a graph is given is read.
#[test]
fn a_property_of_a_nullable_connection_rejects() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Trade { settles: date? }
fn read(day: date) -> result<date, error> { when { return ok(day) } }
fn proved(trade: date?) -> i64 => if trade != null { trade.month } else { 0 }
fn of_a_constant(i: i64, const trade: date?) -> i64 => i + trade.month
fn dotted(trade: date?) -> i64 => trade.month #! type/type.mismatch GEN-19
fn named(trade: date?) -> i64 => getattr_(trade, "month") #! type/type.mismatch GEN-19
fn of_a_field(trade: Trade) -> i64 => trade.settles.month #! type/type.mismatch GEN-19
fn of_a_result(day: date) -> i64 => read(day).month #! type/type.mismatch GEN-19
fn of_an_atomic(trade: atomic<Trade>) -> i64 => trade.settles.month #! type/type.mismatch GEN-19
fn of_both(given: result<datetime?, error>) -> i64 => given.hour #! type/type.mismatch GEN-19
fn of_bytes(data: bytes?) -> bool => data.is_contiguous #! type/type.mismatch GEN-19
"#,
    )]);
    assert_eq!(
        checked.findings[0].message,
        "this is a connection of `date?`, and a property is read from a `date`: read it in a \
         node, which says what a null or a failure does"
    );
}

/// GEN-7, GEN-19e, condition 3: where only the category of the value awaited
/// the instance, that instance is held to the same.
#[test]
fn a_nullable_whose_category_settles_in_an_instance_is_held_there() {
    for (wrapper, value) in [
        ("date?", "@2026-01-02"),
        ("result<date, error>", "ok(@2026-01-02)"),
    ] {
        let source = format!(
            r#"module m
operator pick<T>(value: T) -> {wrapper}
impl const fn pick(value: list<i64>) -> {wrapper} => {value}
impl fn pick(value: list<f64>) -> {wrapper} {{ when valid(value) {{ return {value} }} }}

fn first<T>() -> i64 requires pick(list<T>) -> {wrapper} {{
    let empty: list<T> = []
    let wrapped = pick(empty)
    return wrapped.month
}}

fn ordinary() -> i64 => first<i64>()
fn temporal() -> i64 => first<f64>() #! type/type.mismatch GEN-19
"#
        );
        marked(&[("m.hgl", &source)]);
    }
}

/// GEN-20b, EXPR-3, FN-15: a property is never assigned, whatever holds the
/// value and whichever way it is written to. A name that is no property is
/// unknown there too.
#[test]
fn a_property_is_never_assigned() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Trade { day: date }
const fn set_to(var piece: i64) { piece = 1 }
const fn values(given: date, trade: Trade) -> date {
    var next = given
    var whole = trade
    var maybe: date? = given
    var days = [given]
    next.month = 2 #! name/binding.immutable TYPE-2
    next.month += 1 #! name/binding.immutable TYPE-2
    set_to(next.month) #! name/binding.immutable TYPE-2
    whole.day.month = 2 #! name/binding.immutable TYPE-2
    maybe.month = 2 #! name/binding.immutable TYPE-2
    days[0].month = 2 #! name/binding.immutable TYPE-2
    given.month = 2 #! name/binding.immutable TYPE-2
    next.hour = 2 #! name/member.unknown TYPE-2
    set_to(next.banana) #! name/member.unknown TYPE-2
    return next
}
fn hook(given: datetime) -> datetime {
    inject out
    state seen: datetime = @2026-01-02T00:00Z
    when {
        seen.hour = 1 #! name/binding.immutable TYPE-2
        out.hour = 1 #! name/binding.immutable TYPE-2
    }
}
fn graph(given: datetime, hour: i64, maybe: datetime?) -> datetime {
    var next = given
    var other = maybe
    next.hour = hour #! name/binding.immutable TYPE-2
    other.hour = hour #! name/binding.immutable TYPE-2
    return next
}
"#,
    )]);
}

/// GEN-19, condition 6: no candidate a program declares takes a member read
/// of these types, even a generic one. GEN-37 (proposed): one that writes such
/// a type, or a `T?` or a result of one, rejects where it is declared.
#[test]
fn a_program_adds_no_property() {
    marked(&[(
        "m.hgl",
        r#"module m
impl const fn getattr_<C>(value: C, const name: str) -> str => name
const fn kept(day: date) -> i64 => day.year
const fn other(size: i64) -> str => size.banana
const fn dotted(day: date) -> str => day.banana #! name/member.unknown TYPE-2
const fn named(day: date?) -> str => getattr_(day, "banana") #! name/member.unknown TYPE-2
"#,
    )]);
    for ty in [
        "date",
        "time",
        "zoned_time",
        "civil_datetime",
        "datetime",
        "zoned_datetime",
        "result<date, error>",
        "result<date?, error>",
    ] {
        let source = format!(
            "module m\nimpl const fn getattr_(value: {ty}, const name: str) -> i64 => 0 \
             #! operator/impl.member GEN-37\n"
        );
        marked(&[("m.hgl", &source)]);
    }
}

/// GEN-7, GEN-19: of a parameter whose requirement lists types that each have
/// the property, every instance reads it.
#[test]
fn a_generic_reads_a_property_that_each_listed_type_has() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn year_of<T>(x: T) -> i64
    requires T in {date, datetime}
=> getattr_(x, "year")
const fn hour_of<T>(x: T) -> i64
    requires T in {date, datetime}
=> getattr_(x, "hour") #! operator/operator.no_candidate GEN-5
const fn dotted<T>(x: T) -> i64 requires T in {date, datetime} => x.month
fn lifted<T>(x: T) -> i64 requires T in {date, zoned_datetime} => x.month
const fn unstated<T>(x: T) -> i64 => x.month #! operator/operator.no_candidate GEN-7, GEN-19
const fn clock<T>(x: T) -> i64
    requires T in {date, datetime}
=> x.hour #! operator/operator.no_candidate GEN-7, GEN-19
const fn used(x: date, y: datetime) -> i64 => year_of(x) + year_of(y) + dotted(x)
fn graph(x: zoned_datetime) -> i64 => lifted(x)
"#,
    )]);
}

/// IDX-8, UNIT-13, FN-1: a property of a constant is a constant, of a
/// `datetime` in UTC and of a `zoned_datetime` on its own clock. The size of
/// each list says what it came to.
#[test]
fn a_property_of_a_constant_has_its_value() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Session {
    day: date
    opens: time = @09:30
}
const LEAP: date = @2024-02-29
const UTC: datetime = @2026-09-03T00:30+01:00
const LONDON: zoned_datetime = @2026-09-03T00:30+01:00[Europe/London]
const FIRST: date = @0001-01-01
const EARLY: datetime = @1969-12-31T23:59:58.000007Z
const LOCAL: civil_datetime = @2026-01-02T03:04:05
const OPENING: zoned_time = @09:30[Europe/London]
const SESSION: Session = Session(day: @2026-01-05)
const NEXT: i64 = LEAP.month + 1
native const fn sized<const N: i64>() -> list<i64, N>
const fn leap_day() -> list<i64, 29> => sized<LEAP.day>()
const fn utc_day() -> list<i64, 2> => sized<UTC.day>()
const fn utc_hour() -> list<i64, 23> => sized<UTC.hour>()
const fn london_day() -> list<i64, 3> => sized<LONDON.day>()
const fn london_hour() -> list<i64, 0> => sized<LONDON.hour>()
const fn first_year() -> list<i64, 1> => sized<FIRST.year>()
const fn early_second() -> list<i64, 58> => sized<EARLY.second>()
const fn early_microsecond() -> list<i64, 7> => sized<EARLY.microsecond>()
const fn local_minute() -> list<i64, 4> => sized<LOCAL.minute>()
const fn opening() -> list<i64, 9> => sized<OPENING.hour>()
const fn of_a_default() -> list<i64, 30> => sized<SESSION.opens.minute>()
const fn of_a_field() -> list<i64, 5> => sized<SESSION.day.day>()
const fn of_a_sum() -> list<i64, 3> => sized<NEXT>()
const fn of_a_parameter<const D: date>() -> list<i64, D.day> => sized<D.day>()
const fn given() -> list<i64, 29> => of_a_parameter<LEAP>()
const fn wrong() -> list<i64, 28> => sized<LEAP.day>() #! type/type.mismatch EXPR-5
"#,
    )]);
}
