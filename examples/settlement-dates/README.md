# Settlement dates

## Problem

A trading desk needs to know when a trade settles and when a bond pays
its coupons. Both schedules must respect the market's holidays and weekends.

## Features

- Calendar dates and tenors ([TYPE-2][types], [TYPE-17][types]).
- A market calendar with a candidate of core's `business_day` and set
  membership through `in` ([TEN-5][tenors], [EXPR-21][expressions], [COLL-6][collections]).
- A configured `+` for business-day lags and coupon rolling
  ([EXPR-10][expressions], [TEN-6][tenors], [TEN-8][tenors]).
- A list comprehension over a range ([EXPR-16][expressions],
  [EXPR-17][expressions]).
- A property of a live date ([TYPE-2][types], [IDX-8][indexing]).
- A value function lifted over trade dates ([FN-6][functions]), with
  value assertions and a replay test ([TST-3][tests], [TST-4][tests]).

## How it works

A market calendar stores its holidays in a set ([EXPR-9][expressions]).
Its `business_day` candidate checks that the date is absent from the
set and that core's `Weekdays()` calendar is open.

```hgl
export struct MarketCalendar {
    holidays: set<date>
}

# TEN-5, EXPR-21, COLL-6: market holidays close days that Weekdays would leave open.
impl const fn business_day(calendar: MarketCalendar, day: date) -> bool =>
    !(day in calendar.holidays) && business_day(Weekdays(), day)
```

`@2026-12-23` is a date and `2B` is a tenor of two business days.
The `calendar` option tells `+` which days to count. For the December 23
trade, December 24 and December 29 are the next two open days.
Adding a duration to a date starts at civil midnight, so the first
settlement cutoff is 16:00 local time.

```hgl
const first_settlement_cutoff: civil_datetime = @2026-12-29 + 16h
```

```hgl
export const fn settles(traded: date, calendar: MarketCalendar, lag: tenor = 2B) -> date =>
    traded +{calendar: calendar} lag
```

For coupons, `0..<count` starts at zero and stops before `count`.
Each date is calculated from the original schedule using a multiple of a
tenor such as `1M`, one month ([TEN-2][tenors], [TEN-4][tenors]).
`Rolling.modified_following` moves a closed date forward to the next
business day if it is in the same month. Otherwise it moves backward.
October 31 rolls back to October 30, and the next coupon still comes from
the October 31 anchor, giving November 30.

```hgl
export const fn coupon_dates(
    first: date,
    interval: tenor,
    count: i64,
    calendar: MarketCalendar,
) -> list<date> =>
    [for i in 0..<count: first +{calendar: calendar, rolling_rule: Rolling.modified_following} i * interval]
```

The graph lifts `settles` so each arriving trade date produces a
settlement date. The replay uses a fixed `const` calendar. A calendar
connection would recalculate settlement dates when holidays change
([TEN-5][tenors]). This example leaves out that form because of the
hgraph limitation tracked in [hgl-compiler#1226][calendar-connection].

```hgl
export fn settlement(traded: date, const calendar: MarketCalendar) -> date =>
    settles(traded, calendar)
```

A desk that bills by month needs the month of each trade. A property of a
connection ticks each time the connection does, so two trades in December
give 12 twice ([IDX-8][indexing]).

```hgl
export fn trade_month(traded: date) -> i64 => traded.month
```

`sample_trades` publishes two trade dates, one second apart
([SOURCE-1][sources], [SOURCE-2][sources]). The entry `replay_trades`
wires that source to `settlement` and has no temporal parameters
([RUN-1][run]).

```hgl
fn sample_trades() -> date {
    yield 1s: @2026-12-23
    yield 1s: @2026-12-24
}

export fn replay_trades() -> date =>
    settlement(
        traded: sample_trades(),
        calendar: MarketCalendar(holidays: {@2026-12-25, @2026-12-28}),
    )
```

The application calls that entry in `eval` mode ([RUN-3][run]).

```hgl
eval replay_trades()
```

## Run it

From this directory, run the assertions and replay the trades on hgraph.

```console
$ hgl test . --target hgraph
...
passed   executable  examples.settlement_dates::settlement_skips_holidays_and_weekends
...
passed   executable  examples.settlement_dates::coupons_roll_within_their_month
...
$ hgl run .
1970-01-01T00:00:01.000001Z  @2026-12-29
1970-01-01T00:00:02.000001Z  @2026-12-30
ran examples.settlement_dates.replay on hgraph: 2 publications
```

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tenors]: https://github.com/hhenson/hgl_core/blob/main/spec/tenor-operations.md
[indexing]: https://github.com/hhenson/hgl_core/blob/main/spec/indexing-and-members.md
[collections]: https://github.com/hhenson/hgl_core/blob/main/spec/collection-operations.md
[calendar-connection]: https://github.com/hhenson/hgl-compiler/issues/1226
