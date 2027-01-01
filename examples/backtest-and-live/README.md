# Backtest and live

One quoting entry run two ways: as a deterministic simulation and in real
time, with per-run configuration and store entries.

## Problem

A quoting desk wants to test a strategy against replayed prices before
running the same graph live. The calculation itself should not change
between the two runs: only how time advances (logical simulation versus
the host clock), how long the run lasts, and which venue label stamps each
blotter line. From the command line, a trader also wants to override a
strategy parameter such as skew or tighten the run's length without
editing the application file.

## Features

- A module exporting a single entry whose parameters are all `const`
  ([RUN-1][execution]).
- Two applications over that entry: `eval` for a simulation and `run` for
  real time ([UNIT-14][units], [RUN-3][execution]).
- Run configuration defaults in an application via
  `inject run_config{length: ...}` ([RUN-6][execution],
  [CRUN-2][core-execution]).
- The run's store set by an application with `inject global_state` and
  `put`, and read by a node in `start` ([FN-9][functions],
  [TIME-8][temporal], [CAP-6][core-capabilities],
  [CRUN-7][core-execution]).
- A source with an unbounded `while`, which beats until the run ends
  ([SOURCE-4][sources]).
- `inject clock` for the cycle's evaluation time
  ([CAP-3][core-capabilities], [CAP-8][core-capabilities]).
- Opening hours by a zone's wall clock, with no offset written
  ([LEX-11][source-text], [LEX-12][source-text]), and the `hour` and
  `minute` of a time read on that clock ([TYPE-2][types],
  [IDX-8][core-members]).
- Formatting blotter lines with `format` ([FMT-1][core-formatting],
  [FMT-2][core-formatting], [FMT-5][core-formatting],
  [FMT-6][core-formatting]).
- Overriding an entry argument and a run configuration field from the
  command line with `--arg` and `--config` ([RUN-2][execution]).
- A check before release that no `debug_print` is left in the code, with
  `--deny debug-print` ([DBG-1][core-debugging]), and that each export has
  its documentation comment, with `--deny missing-docs`.
- Unit tests covering value code, dense and timed `eval` traces with
  `eval{length: ...}`, and an expected start failure with `assert raises`
  ([TST-3][tests], [TST-5][tests], [TST-6][tests], [TST-7][tests],
  [TST-10][tests]).
- An integration test that runs the session on the host clock with
  `run{length: ...}` and counts its trace in value code, run only when
  asked for with `--integration` ([TST-16][tests], [TST-17][tests]).

## How it works

`strategy.hgl` is the module `examples.backtest_and_live`. `backtest.hgl`
and `live.hgl` are two applications that import and run its entry.

A source replays the input prices, `every` apart ([SOURCE-1][sources],
[SOURCE-2][sources]):

```hgl
fn ticks(const values: list<f64>, const every: duration = 1s) -> f64 {
    for value in values {
        yield every: value
    }
}
```

Shifting a price by a skew in basis points is ordinary arithmetic, so it
is a value function (`const fn`, [FN-1][functions]):

```hgl
const fn shifted(price: f64, bps: f64) -> f64 => price + price * bps / 10000.0
```

Stamping each blotter line needs two runtime capabilities: the run's
store for the venue label and the clock for the cycle's evaluation time.
Capabilities belong to nodes ([FN-9][functions], [TIME-8][temporal]), so
`line` is a node:

```hgl
fn line(price: f64) -> str {
    inject global_state, clock
    cache venue: str = "?"
    start { venue = get(global_state, "venue") }
    when { return format("{} {} {}", venue, clock.evaluation_time, price) }
}
```

`inject` and `cache` precede the executable hooks ([TIME-5][temporal]).
`venue` is a `cache` rather than `state` because it is reconstructed from
the store on every start rather than carried as persistent node history
([TIME-6][temporal]). In `start`, `get(global_state, "venue")` infers its
value type `str` from `venue` ([CAP-6][core-capabilities]); because the
assignment expects `str` rather than a `result` or nullable, an absent
key fails the node at start with `value.missing_key` ([ERR-15][errors]).
A bare `when` wakes on every valid tick of `price` ([TIME-3][temporal]),
reads `clock.evaluation_time` — the logical time of the current cycle,
constant throughout it ([CAP-3][core-capabilities],
[CAP-8][core-capabilities]) — and formats the line in value code
([FMT-1][core-formatting], [FMT-2][core-formatting],
[FMT-5][core-formatting], [FMT-6][core-formatting]).

A selected child can read the same run store when it is built
([FN-9][functions], [CRUN-7][core-execution]). This helper reads the skew
only while quoting is enabled; the read configures the selected branch:

```hgl
fn enabled_quote(enabled: bool, price: f64) -> f64 {
    inject global_state
    if enabled {
        let skew: f64 = get(global_state, "skew_bps")
        shifted(price, skew)
    } else {
        price
    }
}
```

The backtest uses the generic one-second interval. The live application
provides a more specific implementation for `f64`, so the same module
constant supplies a half-second default there ([UNIT-13][units],
[UNIT-14][units]).

```hgl
/** The time between quotes for a given price type. */
export operator cadence<T>(price: T) -> duration

impl const fn cadence<T>(price: T) -> duration => 1s

const interval: duration = cadence(100.0)
```

`session` is the entry: a graph ([FN-2][functions]) whose parameters are
all `const` ([RUN-1][execution]). `shifted` is lifted onto the price
stream ([FN-6][functions]), with `skew_bps` wired as a constant that
publishes when the graph starts ([FN-3][functions]):

```hgl
export fn session(const prices: list<f64>, const skew_bps: f64 = 0.0, const every: duration = interval) -> str {
    return line(shifted(ticks(prices, every), skew_bps))
}
```

`strategy.hgl` tests the strategy in pieces. First, `shifted` is
tested directly in value code ([TST-3][tests]):

```hgl
test a_skew_moves_a_price {
    assert shifted(100.0, bps: 50.0) == 100.5
    assert shifted(100.0, bps: -25.0) == 99.75
}
```

A test's `eval` starts with an empty store ([CRUN-7][core-execution]). A
test-local helper graph can inject `global_state` and populate it when
the graph is built, before any node starts ([FN-9][functions],
[TST-5][tests]). With no `start` configured, simulation begins at
`earliest_start` (`1970-01-01T00:00:00.000001Z`), and dense cells sit one
`smallest_step` (`1us`) apart ([TST-6][tests], [CRUN-2][core-execution],
[CRUN-3][core-execution]):

```hgl
test the_blotter_stamps_each_price_with_venue_and_time {
    fn blotter(price: f64, const skew_bps: f64 = 0.0) -> str {
        inject global_state
        put(global_state, "venue", "TEST")
        return line(shifted(price, skew_bps))
    }
    assert eval blotter(price: [100.0, 102.0], skew_bps: 50.0) == [
        "TEST 1970-01-01T00:00:00.000001Z 100.5",
        "TEST 1970-01-01T00:00:00.000002Z 102.51",
    ]
}
```

With no inputs, `format` publishes once at graph start. The opening
line uses the simulation clock ([FMT-6][core-formatting], [FMT-9][core-formatting]).
In the second run, computing the length moves the opening forward one
second before `start` reads it ([RUN-6][execution]).

```hgl
# EXPR-13, RUN-6: schedule a short session after a delayed opening.
const fn delay_opening(var at: datetime) -> duration {
    at = at + 1s
    return 3s
}

test the_session_opens_on_simulation_time {
    fn opening() -> str => format("session opened at {engine_time:%T}")
    assert eval{start: @2026-01-05T09:30:00Z} opening() == ["session opened at 09:30:00"]
    var at = @2026-01-05T09:30:00Z
    assert eval{length: delay_opening(at), start: at} opening() == ["session opened at 09:30:01"]
}
```

A test can pass a run configuration in braces after `eval`
([RUN-6][execution]). Because a run's `end` is exclusive
([RUN-3][execution], [CRUN-2][core-execution]), `length: 3s` stops before
the third tick at `3s`, leaving two publications in a timed expectation
([TST-7][tests]):

```hgl
test a_run_length_cuts_off_ticks_at_the_end {
    fn bounded(const prices: list<f64>) -> str {
        inject global_state
        put(global_state, "venue", "SIM")
        return session(prices, every: 1s)
    }
    assert eval{length: 3s} bounded(prices: [100.0, 101.0, 102.0]) == [
        1s: "SIM 1970-01-01T00:00:01.000001Z 100.0",
        2s: "SIM 1970-01-01T00:00:02.000001Z 101.0",
    ]
}
```

A live desk also wants a sign of life while no price ticks. `heartbeat`
does not know how long the run is, so it never returns: a source's `while`
with no condition repeats until the run ends ([SOURCE-4][sources]):

```hgl
fn heartbeat(const every: duration) -> i64 {
    state beats: i64 = 0
    while {
        beats += 1
        yield every: beats
    }
}
```

With no length, a simulation of it would not end, since a next beat is
always scheduled ([CRUN-4][core-execution]), so its test gives one.
The second assertion compares a single beat with an expectation at the
epoch, before the default start. The count agrees and the timestamps
differ, so the inequality passes ([TST-4][tests], [TST-7][tests]).

```hgl
test a_heartbeat_lasts_as_long_as_the_run {
    assert eval{length: 4s} heartbeat(every: 1s) == [1s: 1, 2s: 2, 3s: 3]
    # TST-4, TST-7: the epoch precedes the default start.
    assert eval{length: 2s} heartbeat(every: 1s) != [@1970-01-01T00:00Z: 1]
}
```

Calling `session` directly in a test leaves the store empty, so `line`
fails in `start` with `value.missing_key`, checked by `assert raises`
([CAP-6][core-capabilities], [CRUN-7][core-execution], [TST-10][tests]):

```hgl
test an_empty_store_fails_at_start {
    assert raises("value.missing_key") {
        eval session(prices: [100.0])
    }
}
```

The desk keeps London's hours. A `zoned_datetime` may leave out its offset,
which the run then takes from the zone ([LEX-12][source-text]), so the
clock change of the day before needs no thought:

```hgl
const opens: zoned_datetime = @2026-10-26T08:00[Europe/London]
```

New York changes its clocks a week later, so it is four hours behind that
morning and not five. `=={utc: true}` compares the instants:

```hgl
test the_desk_keeps_londons_hours {
    assert opens == @2026-10-26T08:00+00:00[Europe/London]
    assert closes == @2026-10-26T16:30[Europe/London]
    assert opens =={utc: true} @2026-10-26T04:00[America/New_York]
}
```

The clocks go back on 25 October, so `@2026-10-25T01:30[Europe/London]`
occurs twice. The first is taken, and the run's log warns with
`date_time.offset_chosen`; writing the offset says which is meant.

A `zoned_datetime` gives its parts by its own zone's clock
([TYPE-2][types], [IDX-8][core-members]), so the hours hold on any day:

```hgl
/** The minutes from midnight to `at`, by its own zone's clock. */
const fn minute_of_day(at: zoned_datetime) -> i64 => at.hour * 60 + at.minute

/** Whether the desk is open at `now`, a time in London. */
const fn in_hours(now: zoned_datetime) -> bool =>
    minute_of_day(now) >= minute_of_day(opens) && minute_of_day(now) < minute_of_day(closes)
```

A simulation cannot show the session on the host clock. An integration test
can: it writes `run` where a test writes `eval`, and runs in real time
([TST-17][tests], [RUN-3][execution]). A trace given to a value function is
a list of the times and values published ([TST-16][tests]), and `len` says
how many it holds ([COLL-1][core-collections]):

```hgl
const fn published(seen: list<tuple<datetime, str>>) -> i64 => len(seen)
```

The test runs a second of the host clock, ticking every `100ms`, and has
failed if it is still running after five. Its times change with the time of
day, so it counts the lines rather than comparing them. A run of the
module's tests leaves it out; `--integration` asks for it:

```hgl
@timeout(5s)
integration_test the_session_quotes_on_the_host_clock {
    fn live_desk(const prices: list<f64>) -> str {
        inject global_state
        put(global_state, "venue", "LIVE")
        return session(prices, every: 100ms)
    }
    let seen = run{length: 1s} live_desk(prices: [100.0, 101.0, 102.0])
    assert published(seen) == 3
}
```

An application is a file headed `application` with one run statement
([UNIT-14][units]). Before that statement it may set defaults for
`run_config` ([RUN-6][execution]) and populate `global_state` with `put`
calls, which run once before the graph is built
([CRUN-7][core-execution]). `backtest.hgl` runs `session` with `eval`, a
simulation that advances logical time from one scheduled cycle to the
next without waiting ([RUN-3][execution], [CRUN-4][core-execution]):

```hgl
application examples.backtest_and_live.backtest

use examples.backtest_and_live::{session}

inject run_config{length: 10s}
inject global_state
put(global_state, "venue", "SIM")
eval session(prices: [100.0, 101.0, 102.0])
```

Omitting that `eval` statement is rejected with `application.run_count`
([UNIT-14][units]). Placing `# expect-error` directly above the
`application` line lets `hgl test` check that file-level rejection as a
single case without affecting the rest of the program ([TST-12][tests],
[TST-13][tests]):

```hgl no-run
# expect-error(module, "application.run_count")
application examples.backtest_and_live.missing_run

use examples.backtest_and_live::{session}
```

`live.hgl` runs the same entry with `run`, following the host clock in
real time ([RUN-3][execution], [CRUN-5][core-execution]), with its own
store entry (`"LIVE"`), shorter length (`3s`), and faster tick interval
(`500ms`):

```hgl
/** Runs the shared strategy in real time. */
application examples.backtest_and_live.live

use examples.backtest_and_live::{cadence, session}

impl const fn cadence(price: f64) -> duration => 500ms

inject run_config{length: 3s}
inject global_state
put(global_state, "venue", "LIVE")
run session(prices: [100.0, 101.0, 102.0])
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.backtest_and_live::a_skew_moves_a_price
...
passed   executable  examples.backtest_and_live::the_blotter_stamps_each_price_with_venue_and_time
...
```

`--integration` adds the integration test, which takes about a second of
the host clock:

```console
$ hgl test . --target hgraph --integration
...
passed   executable  examples.backtest_and_live::a_skew_moves_a_price
...
passed   executable  examples.backtest_and_live::the_blotter_stamps_each_price_with_venue_and_time
...
passed   executable  examples.backtest_and_live::the_session_quotes_on_the_host_clock
...
```

`debug_print` ([DBG-1][core-debugging]) helps while a strategy is written,
and does not belong in what goes live. Before a release, have `hgl` reject
[each call of it](../../docs/architecture/cli.md#checks-a-project-can-switch-on).
With `--deny missing-docs` it also rejects each export that has no
documentation comment. This code passes both:

```console
$ hgl check . --deny debug-print --deny missing-docs
checked 3 files in 1 module and 2 applications: no errors
modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run
```

`run` and `build` take the option too, and then neither runs nor builds a
program that a check rejects.

Because this directory contains two applications, pass `--application` to
name which one to run ([RUN-2][execution]). Run the backtest simulation;
it prints each publication of `session` with its evaluation time
([CRUN-8][core-execution]) and finishes as soon as the third tick has
published, without waiting out the 10-second length
([CRUN-4][core-execution]):

```console
$ hgl run . --application examples.backtest_and_live.backtest
1970-01-01T00:00:01.000001Z  "SIM 1970-01-01T00:00:01.000001Z 100.0"
1970-01-01T00:00:02.000001Z  "SIM 1970-01-01T00:00:02.000001Z 101.0"
1970-01-01T00:00:03.000001Z  "SIM 1970-01-01T00:00:03.000001Z 102.0"
ran examples.backtest_and_live.backtest on hgraph: 3 publications
```

`--arg` replaces an entry argument's default and `--config` replaces a
field of `inject run_config` ([RUN-2][execution], [RUN-6][execution]).
Setting `skew_bps=50.0` shifts each price up by 50 basis points, and
setting `length=3s` ends the run before the third tick at `3.000001s`
because `end` is exclusive ([CRUN-2][core-execution]):

```console
$ hgl run . --application examples.backtest_and_live.backtest --arg skew_bps=50.0 --config length=3s
1970-01-01T00:00:01.000001Z  "SIM 1970-01-01T00:00:01.000001Z 100.5"
1970-01-01T00:00:02.000001Z  "SIM 1970-01-01T00:00:02.000001Z 101.505"
ran examples.backtest_and_live.backtest on hgraph: 2 publications
```

Run the live application in real time (sample output below). Its start
time and publication timestamps come from the host clock
([CRUN-2][core-execution], [CRUN-5][core-execution]), so its output
changes with the time of day and this command is not checked by the test
suite:

```console no-run
$ hgl run . --application examples.backtest_and_live.live
2026-12-06T17:36:24.334109Z  "LIVE 2026-12-06T17:36:24.334109Z 100.0"
2026-12-06T17:36:24.834109Z  "LIVE 2026-12-06T17:36:24.834109Z 101.0"
2026-12-06T17:36:25.334109Z  "LIVE 2026-12-06T17:36:25.334109Z 102.0"
ran examples.backtest_and_live.live on hgraph: 3 publications
```

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[source-text]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-capabilities]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[core-collections]: https://github.com/hhenson/hgl_core/blob/main/spec/collection-operations.md
[core-debugging]: https://github.com/hhenson/hgl_core/blob/main/spec/diagnostics.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[core-members]: https://github.com/hhenson/hgl_core/blob/main/spec/indexing-and-members.md
[core-formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
