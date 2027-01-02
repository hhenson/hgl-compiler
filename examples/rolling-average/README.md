# Rolling average

Moving averages of a stream of readings: over the last few readings, and
over the last few seconds.

## Problem

A sensor's readings are noisy, and a reader wants them smoothed. Two
averages are common: of the last N readings, which moves only when a
reading arrives, and of the readings of the last T seconds, which also
moves when an old reading ages out, whether or not a new one arrives. A
reader may also want to know which reading left.

## Features

- Rolling windows of a tick count and of a duration
  ([TYPE-11][types]).
- A node that publishes to a window: each value it returns is an arrival
  ([TYPE-11][types]).
- A window whose type and sizes a call writes, by a generic candidate of
  `convert` ([GEN-8][generics], [TYPE-11][types]).
- A window of values that can be null ([TYPE-11][types]).
- A generic struct with a window that holds whole batches of paired
  readings ([TYPE-9][types], [TYPE-11][types]).
- A generic struct that stores one arrival of a window it is given
  ([GEN-1][generics], [TYPE-16][types]).
- A dispatch that calls itself on a part of its value and returns a
  struct with a window ([GEN-39][generics], [TYPE-11][types]).
- A dictionary with a separate rolling window for each sensor
  ([TYPE-11][types], [TYPE-12][types]).
- Two writes to one window in a step, of which the last arrives
  ([TIME-7][time], [TYPE-11][types]).
- A value function over a window's values, lifted, and given them only
  once the window holds its minimum ([FN-12][functions]).
- A value function given an operator's window directly or in a dictionary
  ([GEN-5c][generics]).
- A dictionary with a live key, whose value is a window's list
  ([EXPR-33][expressions], [FN-12][functions]).
- A loop over a list in a value function ([CTRL-12][control]).
- The value that left a window, `removed_value`, read as a `result`
  ([END-9][core-endpoints]).
- The value that arrived, `delta_value`, read as a `result` whose success
  can be null ([ERR-14][errors], [TYPE-14][types]).
- An element of a window in a graph, counted from the oldest or, below
  zero, from the newest ([EXPR-7][expressions], [GEN-21][generics]).
- A slice of a window in a graph, by a count that ticks
  ([EXPR-35][expressions], [GEN-21][generics]).
- A test that computes its readings and expectation in locals
  ([TST-3][tests]).
- A comparison of a recorded trace within a tolerance, bound to a local
  ([TST-4][tests], [NUM-4][numbers]).
- Tests over dense and timed traces ([TST-6][tests], [TST-7][tests]).
- An application whose output shows the windows' exits
  ([RUN-3][execution]).

## How it works

`rolling_average.hgl` is the module `examples.rolling_average`;
`replay.hgl` is an application that runs it.

The mean is a value function. A `for` over a list runs its body for each
element in order ([CTRL-12][control]). Core gives no length of a list yet
(hgl_core#238), so the loop counts the readings as it sums them:

```hgl
const fn mean_of(readings: list<f64>) -> f64 {
    var sum = 0.0
    var count = 0.0
    for reading in readings {
        sum += reading
        count += 1.0
    }
    return sum / count
}
```

A window is the result type of a node. Each value the node returns
arrives at the window ([TYPE-11][types]):

```hgl
fn last_three(reading: f64) -> rolling_window<f64, 3, 2> {
    when { return reading }
}
```

`rolling_window<f64, 3, 2>` holds the last three readings: an arrival
beyond three drops the oldest, and nothing else leaves it. Its minimum
is two. A window is given to a lifted value function only once it holds
its minimum ([FN-12][functions]), so `moving_average` waits for the
second reading:

```hgl
export fn moving_average(reading: f64) -> f64 => mean_of(last_three(reading))
```

```hgl
test the_average_waits_for_two_readings {
    assert eval recent_hall(reading: [1.0, 2.0, 3.0, 4.0]) == [_, 1.5, 2.0, 3.0]
    assert eval moving_average(reading: [1.0, 2.0, 3.0, 4.0, 8.0]) == [_, 1.5, 2.0, 3.0, 5.0]
}
```

A struct can store one arrival of a window. `delta<T>` of a window is the
value that arrived, so the field holds one reading and follows the window's
element type ([GEN-1][generics], [TYPE-16][types]):

```hgl
struct Arrival<T> {
    sensor: str
    reading: delta<T>
}

/** Whether the arrival is above `limit`. */
const fn is_above(arrival: Arrival<rolling_window<f64, 3, 2>>, limit: f64) -> bool =>
    arrival.reading > limit

test an_arrival_is_one_reading {
    let arrival = Arrival<rolling_window<f64, 3, 2>>(sensor: "hall", reading: 21.5)
    assert arrival.reading == 21.5
    assert is_above(arrival, limit: 20.0)
}
```

A baseline window records the first reading. Its guard sees `null` until
the window publishes. Later evaluations see the previous publication time
([END-6][core-endpoints]).

```hgl
fn baseline(reading: i64) -> rolling_window<i64, 2> {
    inject out
    when last_modified(out) == null { out = reading }
}
```

A test can work out its readings and what it expects with ordinary
statements first ([TST-3][tests]):

```hgl
test a_steady_sensor_averages_its_reading {
    let steady = 2.5
    var sum = 0.0
    for reading in [steady, steady] { sum += reading }
    let mean = sum / 2.0
    assert mean == steady
    assert eval moving_average(reading: [steady, steady, steady]) == [_, mean, mean]
}
```

Core supplies `convert` to make a window of any type and
sizes. The call writes them ([GEN-8][generics]), and the `let` needs no
type:

```hgl
/** The mean of the last four readings, from the second reading on. */
export fn average_of_four(reading: f64) -> f64 {
    let readings = convert<rolling_window<f64, 4, 2>>(reading)
    return mean_of(readings)
}
```

```hgl
test a_call_writes_the_sizes_of_its_window {
    assert eval average_of_four(reading: [1.0, 2.0, 3.0, 4.0, 8.0]) == [_, 1.5, 2.0, 2.5, 4.25]
}
```

An operator can give the window too, here for a feed of ordinary values
([GEN-5c][generics]):

```hgl
operator recent<V>(value: V) -> rolling_window<V, 3, 2>

impl fn recent<V>(value: V) -> rolling_window<V, 3, 2> {
    when { return value }
}
```

`mean_of` takes the window as the list it holds here too
([FN-12][functions]):

```hgl
fn recent_mean(reading: f64) -> f64 => mean_of(recent(reading))

test an_operators_window_is_averaged {
    assert eval recent_mean(reading: [1.0, 2.0, 3.0, 4.0]) == [_, 1.5, 2.0, 3.0]
}
```

`len` counts the held readings once the window reaches its minimum. The
`?` lets the caller omit the window ([TYPE-14][types], [FN-12][functions]).

```hgl
fn sample_count(readings: rolling_window<f64, 3, 2>?) -> i64 => len(readings)

test the_count_starts_when_the_window_is_ready {
    assert eval sample_count(readings: [1.0, 2.0, 3.0, 4.0]) == [_, 2, 3, 3]
}
```

A feed can say that it has no price. A window of `f64?` holds that null
as it holds any price: it arrives, counts, and pushes out the oldest
([TYPE-11][types]).

```hgl
fn last_three_quoted(price: f64?) -> rolling_window<f64?, 3, 1> {
    when { return price }
}
```

`count_quoted` counts the prices that are there:

```hgl
const fn count_quoted(prices: list<f64?>) -> i64 {
    var count = 0
    for price in prices {
        if price != null { count += 1 }
    }
    return count
}

fn quoted(price: f64?) -> i64 => count_quoted(last_three_quoted(price))

test a_missing_price_takes_its_place_in_the_window {
    assert eval quoted(price: [1.0, null, 2.0, null]) == [1, 1, 2, 1]
}
```

Some sensors send batches of paired readings, indoors and outdoors. A
struct's window takes its element from a type argument, and holds each
batch whole ([TYPE-9][types], [TYPE-11][types]):

```hgl
struct Recent<T> { kept: rolling_window<T, 3, 1> }

/** The last three batches of paired readings, indoors and outdoors. */
fn recent_batches(batch: atomic<list<tuple<f64, f64>>>) -> Recent<list<tuple<f64, f64>>> {
    inject out
    when { out.kept = batch }
}
```

A pair of feeds has a window in each element. The `?` lets the caller
leave the pair out ([TYPE-14][types]). Without a default, the list stays
invalid and its length never ticks.

```hgl
fn feed_count(feeds: list<Recent<f64>, 2>?) -> i64 => len(feeds)

fn feed(reading: f64) -> Recent<f64> {
    inject out
    when { out.kept = reading }
}

fn paired_count(a: f64, b: f64) -> i64 => feed_count([feed(a), feed(b)])

test count_only_connected_feeds {
    assert eval paired_count(a: [1.0], b: [2.0]) == [2]
    assert eval feed_count(feeds: null) == []
}
```

A second window can keep just the readings the handler accepts. When it
forwards the feed, only the latest arrival enters that window. The skipped
30 stays out of the average ([TIME-7][time]).

```hgl
# TIME-7, TYPE-11. Only the arrivals accepted here enter the second window.
fn accepted_feed(r: Recent<f64>, take: bool) -> Recent<f64> {
    when all_valid(r) && valid(take) { if take { return r } }
}

fn accepted_mean(reading: f64, take: bool) -> f64 =>
    mean_of(accepted_feed(feed(reading), take).kept)

test a_skipped_reading_stays_out_of_the_average {
    assert eval accepted_mean([2.0, 30.0, 6.0], [true, false, true]) == [2.0, _, 4.0]
}
```

A window by itself is passed on in the same way. This one has a minimum of
two, so the average waits for the second reading that is taken:

```hgl
# TIME-7, TYPE-11. The same for a window by itself.
fn accepted(readings: rolling_window<f64, 3, 2>, take: bool) -> rolling_window<f64, 3, 2> {
    when { if take { return readings } }
}

fn accepted_average(reading: f64, take: bool) -> f64 => mean_of(accepted(last_three(reading), take))

test a_skipped_reading_stays_out_of_its_window {
    assert eval accepted_average([2.0, 30.0, 6.0], [true, false, true]) == [_, _, 4.0]
}
```

A display follows one place at a time. A relay stands for another place, so
its implementation calls `feed_of` again on its source
([GEN-39][generics]). When the relay turns from the hall to the garden, the
average is at once of the readings that the garden window already holds, 10
and 20, and the next reading joins them ([TYPE-11][types]):

```hgl
abstract struct Place { name: str }

struct Hall : Place {}
struct Garden : Place {}
struct Relay : Place { source: atomic<Place?> = null }

/** The feed of `place`. A relay gives the feed of its source (GEN-39g, TYPE-11). */
dispatch feed_of(place: atomic<Place>, hall: Recent<f64>, garden: Recent<f64>) -> Recent<f64> => hall

impl fn feed_of(place: atomic<Garden>, hall: Recent<f64>, garden: Recent<f64>) -> Recent<f64> => garden

impl fn feed_of(place: atomic<Relay>, hall: Recent<f64>, garden: Recent<f64>) -> Recent<f64> =>
    feed_of(not_null(place.source), hall, garden)

fn followed_mean(place: atomic<Place>, hall: f64, garden: f64) -> f64 =>
    mean_of(feed_of(place, feed(hall), feed(garden)).kept)

test a_relay_gives_the_readings_its_source_already_has {
    let to_hall = Relay(name: "desk", source: Hall(name: "hall"))
    let to_garden = Relay(name: "desk", source: Garden(name: "garden"))
    assert eval followed_mean(
        place:  [to_hall,    _, to_garden,    _],
        hall:   [    2.0,  4.0,         _,  6.0],
        garden: [   10.0, 20.0,         _, 30.0],
    ) ==        [    2.0,  3.0,      15.0, 20.0]
}
```

A batch counts once, however many pairs it has. `mean_gap` averages the
pairs of the batches held, and the fourth batch pushes out the first:

```hgl
test a_batch_of_pairs_is_one_value_of_the_window {
    assert eval indoor_gap(batch: [
        [(20.0, 10.0)],
        [(21.0, 11.0), (24.0, 8.0)],
        [(20.0, 16.0)],
        [(10.0, 10.0), (12.0, 12.0)],
    ]) == [10.0, 12.0, 10.0, 6.0]
}
```

`removed_value` gives the value that left the window in this cycle, or
an `err` in a cycle where none did ([END-9][core-endpoints]). It is read
into a `result`, and `left` publishes only an `ok`:

```hgl
fn left(readings: rolling_window<f64, 3, 2>) -> f64 {
    when {
        let gone: result<f64, error> = removed_value(readings)
        if is_ok(gone) { return gone.value }
    }
}
```

`dropped` gives `left` the window of the last three readings:

```hgl
export fn dropped(reading: f64) -> f64 => left(last_three(reading))
```

The trace of `last_three` shows each arrival. The fourth reading pushes
out the first, and the fifth pushes out the second.

```hgl
test a_full_window_drops_its_oldest {
    # TST-16. The trace shows arrivals, even before the average is ready.
    assert eval last_three([1.0, _, 3.0]) == [1.0, _, 3.0]
    assert eval dropped(reading: [1.0, 2.0, 3.0, 4.0, 8.0]) == [_, _, _, 1.0, 2.0]
}
```

`delta_value` gives the reading that arrived in this cycle, or an `err`
where none did. The place says what an `ok` holds, here the `f64?` that
the node returns ([ERR-14][errors], [TYPE-14][types]). The last `ask`
comes with no reading, so its answer is null:

```hgl
fn arrived(ask: bool, readings: rolling_window<f64, 3, 2>) -> f64? {
    when modified(ask) && valid(readings) {
        let fresh: result<f64?, error> = delta_value(readings)
        if is_ok(fresh) { return fresh.value }
        return null
    }
}

fn asked(ask: bool, reading: f64) -> f64? => arrived(ask, last_three(reading))

test an_answer_is_the_new_reading_or_null {
    assert eval asked(ask: [true, _, true, true], reading: [1.0, 2.0, 3.0, _]) == [1.0, _, 3.0, null]
}
```

In a graph, brackets read one value of a window, once it holds its
minimum ([GEN-21][generics]): `[0]` is the oldest, and `[-1]` the newest
([EXPR-7][expressions]).

```hgl
export fn trend(reading: f64) -> f64 {
    let readings = last_three(reading)
    return readings[-1] - readings[0]
}
```

```hgl
test the_trend_is_the_newest_less_the_oldest {
    assert eval trend(reading: [1.0, 2.0, 3.0, 4.0, 8.0]) == [_, 1.0, 2.0, 2.0, 5.0]
}
```

A slice takes several of them, and its ends can be connections
([EXPR-35][expressions]). It waits for the window's minimum and for the
`count` written in it ([GEN-21][generics]):

```hgl
export fn recent_average(reading: f64, count: i64) -> f64 =>
    mean_of(last_three(reading)[-count:])
```

```hgl
test the_reader_says_how_many_readings_count {
    assert eval recent_average(reading: [1.0, 2.0, 6.0, _], count: [_, _, 2, 1]) == [_, _, 4.0, 6.0]
}
```

A window of a duration holds each value while its age is at most the
maximum. `rolling_window<f64, 5s, 0s>` holds the readings of the last
five seconds; with a minimum of `0s` the first reading is enough:

```hgl
fn last_5s(reading: f64) -> rolling_window<f64, 5s, 0s> {
    when { return reading }
}
```

A value that arrived at t is held at t + 5s, and leaves one smallest
step later, one microsecond, whether or not a value arrives then. The
window ticks for that exit, as for an arrival, and wakes its readers
([TYPE-11][types]). So `timed_average` publishes at each arrival, and at
each exit that leaves the window holding a value. A timed trace writes each tick at its time from the start
([TST-7][tests]):

```hgl
test a_reading_leaves_five_seconds_after_it_arrived {
    assert eval timed_average(reading: [2s: 1.0, 4s: 3.0, 8s: 5.0]) == [
        2s: 1.0,
        4s: 2.0,
        7s + 1us: 3.0,
        8s: 4.0,
        9s + 1us: 5.0,
    ]
}
```

At `7s + 1us` the reading of `2s` leaves, and the average is of `3.0`
alone. At `9s + 1us` the reading of `4s` leaves. The reading of `8s`
leaves at `13s + 1us` and empties the window; an empty window is not
given to `mean_of` ([FN-12][functions]), so the trace ends at `9s + 1us`.

The application replays four readings into the five-second average,
one every two seconds. `ticks` is a source, as in the
[pricing example](../pricing/):

```hgl
export fn sensor(const readings: list<f64>, const every: duration = 2s) -> f64 {
    return timed_average(ticks(readings, every))
}
```

```hgl
eval sensor(readings: [1.0, 3.0, 5.0, 7.0])
```

When readings share a connection, a dictionary keeps each sensor's
window independently. Each update sends one reading to the named
sensor's window. The average starts once that sensor has two readings
([TYPE-11][types], [TYPE-16][types]).

```hgl
fn by_sensor(name: str, reading: f64) -> dict<str, rolling_window<f64, 3, 2>> {
    when modified(reading) {
        return delta<dict<str, rolling_window<f64, 3, 2>>>(updated: {name: reading})
    }
}
```

The node that averages one window gives the dictionary a second name with
`let`. That reads nothing: the guard and the read each ask for the one
window they name ([ERR-14][errors]).

```hgl
fn latest_average(name: str, readings: dict<str, rolling_window<f64, 3, 2>>) -> f64 {
    when modified(readings) {
        let windows = readings
        if all_valid(windows[name]) { return mean_of(windows[name]) }
    }
}
```

A node can pass one sensor's window on by its name. It gives each reading
that arrives for that sensor, and a reading of the lab adds nothing to the
hall ([TIME-7][time], [ERR-14][errors]):

```hgl
fn hall_window(readings: dict<str, rolling_window<f64, 3, 2>>) -> rolling_window<f64, 3, 2> {
    when valid(readings["hall"]) {
        let hall = readings["hall"]
        return hall
    }
}

fn hall_readings(name: str, reading: f64) -> rolling_window<f64, 3, 2> =>
    hall_window(by_sensor(name, reading))

test another_sensor_adds_no_reading_to_the_hall {
    assert eval hall_readings(name: ["hall", "lab", "hall"], reading: [1.0, 9.0, 3.0]) == [1.0, _, 3.0]
}
```

A feed can send a correction in the same step as the reading it corrects.
Both handlers write the sensor's window, and the window takes one value in
a step: the last one written ([TIME-7][time], [TYPE-11][types]). The wrong
30 never enters the average.

```hgl
/** A reading and its correction in one step are one reading, the correction (TIME-7, TYPE-11). */
fn corrected_by_sensor(
    name: str,
    reading: f64,
    correction: f64,
) -> dict<str, rolling_window<f64, 3, 2>> {
    inject out
    when modified(reading) && valid(name) && valid(reading) { out[name] = reading }
    when modified(correction) && valid(name) && valid(correction) { out[name] = correction }
}

/** The average for the sensor, with each reading corrected before it counts. */
fn corrected_average(name: str, reading: f64, correction: f64) -> f64 =>
    latest_average(name, corrected_by_sensor(name, reading, correction))

test a_correction_takes_the_place_of_its_reading {
    assert eval corrected_average(
        name:       ["hall", "hall", "hall"],
        reading:    [   2.0,   30.0,    6.0],
        correction: [     _,    4.0,      _],
    ) ==            [     _,    3.0,    4.0]
}
```

A function that reads the whole dictionary waits until every valid
window has two readings ([FN-12][functions]). The function receives each window as
a list. With readings from hall, lab, hall, lab, the hall average first
appears on the fourth tick, when the lab window is ready too.

```hgl
const fn hall_mean(samples: dict<str, list<f64>>) -> f64 => mean_of(samples["hall"])

fn hall_average(name: str, reading: f64) -> f64 => hall_mean(by_sensor(name, reading))
```

A dictionary can also have a live key. Here `name` says which sensor the
feed now reads, and the window under it is its list of readings. The
dictionary waits for the window's minimum, and has one entry, which moves
with the name ([EXPR-33][expressions], [FN-12][functions]):

```hgl
fn recent_by_sensor(name: str, reading: f64) -> dict<str, list<f64>> =>
    {name: last_three(reading)}

test the_latest_readings_go_by_the_sensors_name {
    assert eval recent_by_sensor(
        name:    ["hall",   _, "lab"],
        reading: [   1.0, 2.0,   3.0],
    ) == [_, {"hall": [1.0, 2.0]}, {"lab": [1.0, 2.0, 3.0]}]
}
```

A test can select one of two recorded averages with an `if` and compare
the selected recording ([TST-4][tests], [CTRL-10][control]).

No short decimal is the mean of 1, 2 and 2. The test compares the recorded
means within a tolerance. The comparison is a `bool`, so the test binds it
and asserts it with another ([TST-4][tests], [NUM-4][numbers]):

```hgl
test a_mean_is_close_to_its_rounded_value {
    let means = eval accepted_mean([1.0, 2.0, 2.0], [true, true, true])
    let close = means =={abs: 0.01} [1.0, 1.5, 1.67]
    assert close && means != [1.0, 1.5, 1.67]
}
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.rolling_average::the_count_starts_when_the_window_is_ready
...
passed   executable  examples.rolling_average::a_missing_price_takes_its_place_in_the_window
...
passed   executable  examples.rolling_average::a_batch_of_pairs_is_one_value_of_the_window
...
```

Run the application, a simulation ([RUN-3][execution]). The run starts
one microsecond after 1970-01-01T00:00:00Z, so the readings arrive at
2.000001s, 4.000001s, 6.000001s and 8.000001s, and each leaves five
seconds and one microsecond after it arrived: the lines at 7.000002s,
9.000002s and 11.000002s are exits, and no reading arrives then.

```console
$ hgl run .
1970-01-01T00:00:02.000001Z  1.0
1970-01-01T00:00:04.000001Z  2.0
1970-01-01T00:00:06.000001Z  3.0
1970-01-01T00:00:07.000002Z  4.0
1970-01-01T00:00:08.000001Z  5.0
1970-01-01T00:00:09.000002Z  6.0
1970-01-01T00:00:11.000002Z  7.0
ran examples.rolling_average.replay on hgraph: 7 publications
```

[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[numbers]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-endpoints]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
