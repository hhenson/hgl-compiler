# Sized batches

Batches of readings and fills whose size is part of their type, and a mean
that refuses an empty batch at compile time.

## Problem

Readings and fills arrive in batches. Some batches have a fixed size, and a
rule may rest on it: a mean needs at least one reading, and bin edges number
one more than the bins. With the size a compile-time constant, a batch of
the wrong size is rejected before anything runs. Other batches can be
missing or of any length, and are totalled too.

## Features

- `opening_reading` follows the first position of a nullable pair. A missing
  pair clears that position until another reading arrives ([TYPE-9][types],
  [TIME-9][temporal]).

- `batch_close` calls `is_closing` for each named reading. With no closing
  reading, `close_or_zero` uses its default of zero ([FN-19a][functions],
  [CTRL-16][control]).
- A callback, `neg_`, selected when a generic graph supplies the input
  type ([GEN-7][generics], [FN-17][functions]).
- In `positive_fills`, the callback returns the fill count or null.
  Its two returns give `transform` an `i64?` result ([FN-17c][functions], [CTRL-10][control]).
- The helper `latest<C>` reads the last element of a list with
  `getitem_(batch, -1)`, even though the module declares a generic candidate
  that returns zero ([GEN-7][generics], [GEN-19][generics]).
- A lifted call to `calibrated(reading)` inherits the operator's factors
  `[1]`. For an `f64` reading the candidate takes a `list<f64>`, so the
  default multiplies each reading by `1.0` ([GEN-6g][generics], [FN-6][functions]).
- A `const` generic size parameter, `mean<const N: i64>(values: list<f64, N>)`,
  with `requires N != 0` ([GEN-13][generics], [TYPE-10][types],
  [GEN-3][generics], [GEN-7][generics], [CTRL-12][control],
  [NUM-1][core-numeric]).
- A setting, `Span`, that the width of a batch selects from a table in a
  `requires` ([GEN-3c][generics], [EXPR-7][expressions]).
- A size that a `const fn` computes from a constant,
  `flat_batch<readings_for(VENUES)>(2.5)` ([GEN-8][generics],
  [FN-1][functions]). `with_reserve<f64>` is a generic one.
- The same computed size as a struct's default, so that the bare type
  `SlotReadings` holds one slot's readings ([GEN-2d][generics]).
- The requested size of `flat_prices(1)` determines the unit of the
  price ([GEN-5c][generics], [GEN-5j][generics]).
- `raised_mean` takes no pair. That excludes the candidate for pairs, so
  its literal `1` is a price in currency units ([GEN-5j][generics],
  [GEN-7b][generics]).
- A comparison of a constant as a generic argument,
  `report_label<VENUES<3>()` ([GEN-14][generics]).
- The helper `start_batch` wraps a first reading in a list whose element type
  is the reading's type ([GEN-7d][generics]).
- `start_shared_batch` puts readings of two feeds in one list. Its two
  equalities, `Batch == list<Backup> && Batch == list<Primary>`, make the
  feeds' reading types one type ([GEN-7d][generics]).
- Two sizes tied by a formula, `requires Edges == Bins + 1`, which the
  body then takes as one ([GEN-3][generics], [GEN-7][generics]).
- `corrected_batch` applies the same `const` correction to every reading
  in a fixed-size batch ([FN-1][functions], [MAP-7](https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md)).
- `raised_batch` maps an anonymous function that writes no input type. The
  batch makes `reading` an `i64` ([FN-17][functions], [GEN-34][generics]).
- `reading_changes` compares two growing batches up to the length of the
  shorter one ([MAP-6](https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md)).
- `changes_from_pair` gives a live fixed-size pair to the growing `list<i64>`
  input of `reading_changes` ([TYPE-10][types], [GEN-5d][generics]).
- `fill_total` sums a fixed-size batch of fills. Its `requires N != 0`
  lets it call `reduce(add_, fills)` without a start value. The example
  supplies the batch size with `fill_total<3>` ([GEN-7b][generics]).
- `offered_total` sums the distinct batch sizes in a set in any order
  ([RED-4](https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md)).
- An `observations` candidate counts a Boolean flag. Its requirement
  `T == delta<strip_null(bool?)>` accepts `bool`, the delta type of the
  non-null flag ([GEN-3d][generics], [TYPE-16a][types]).
- A generic node, `first_venue<T>`, that names a child of its input and gives
  the name to an operator ([ERR-14][errors], [GEN-7][generics]).
- `primary_update` publishes the primary reading's change from a pack of
  live readings. `let primary = readings[0]` names that entry without reading
  it, and `modified(primary)` admits its delta ([ERR-14][errors],
  [FN-19][functions], [TIME-4][temporal]).
- `route_primary_pair` relays the selected readings pack entry. Switching
  to a quiet backup publishes its held readings and removes positions it
  does not hold ([FN-19][functions], [TIME-7][temporal], [TIME-10][temporal]).
- `side_reading` updates or withdraws one side of a pair, by a position that it
  is given as it runs. The other side keeps its reading ([TYPE-16d][types],
  [TYPE-16f][types]).
- A graph, `weighted`, whose loop over a constant range gives each position
  as a generic argument and to a constant `if` ([CTRL-16][control],
  [EXPR-17][expressions]).
- A report whose fields can be left out, a list with an entry for each reading, and a
  layout asked for by its number, on both hgraph and hgl-rust ([TYPE-5][types],
  [EXPR-17][expressions], [TYPE-7][types]).
- Compile-time rejection of an unmet requirement (`requires.unmet`,
  [GEN-3][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

All but the reports of a batch lives in `sized_batches.hgl`, the module
`examples.sized_batches`.

`mean` takes a fixed-size list `list<f64, N>` ([TYPE-10][types]) whose
size is a `const` generic value parameter ([GEN-13][generics]). `N` is
read as a compile-time constant in `batch_total(values) / N`
([GEN-7][generics], [NUM-1][core-numeric]).
Writing `requires N != 0` rules out an empty list
at compile time ([GEN-3][generics]):

```hgl
export const fn mean<const N: i64>(values: list<f64, N>) -> f64
    requires N != 0
{
    return batch_total(values) / N
}
```

Calling `mean` with an empty fixed-size list is rejected when the
program is checked, because its `requires` does not hold
([GEN-3][generics]):

```hgl no-run
const fn empty_mean() -> f64 {
    let empty: list<f64, 0> = []
    return mean(empty)
}
```

The compiler reports `requires.unmet` at the call and points to the
condition that failed:

```text
error[constraint/requires.unmet]: the `requires` of `mean` does not hold for this call
    ┌─ ./sized_batches.hgl:300:12
    │
  6 │     requires N != 0
    │              ------ the condition that does not hold
    ·
300 │     return mean(empty)
    │            ^^^^^^^^^^^
    │
    = rule GEN-3
```

`mean` infers `N` from each fixed-size list ([GEN-2][generics],
[TYPE-10][types]):

```hgl
test mean_of_fixed_size_lists {
    let pair: list<f64, 2> = [2.0, 5.0]
    let trio: list<f64, 3> = [1.0, 2.0, 6.0]
    # EXPR-17, GEN-5d: three passes give mean its N.
    assert mean([for i in 0..<3: trio[i]]) == 3.0
    assert mean(pair) == 3.5
    assert mean(trio) == 3.0
    let single: list<f64, 1> = [1.0]
    assert sample_width(single, trio) == 3 && sample_width(pair, single) == 2
    let counts: list<i64, 2> = [4, 6]
    assert bin_edges(trio, counts)[2] == 6.0
}
```

`sample_width` takes the size of the first batch with at least two
readings. The sibling condition on `N` filters the sizes offered by
`any` ([GEN-3c][generics], [GEN-10b][generics]).

```hgl
/** The width of the first batch that has more than one reading. */
const fn sample_width<const N: i64, ...Ts>(batches: ...Ts) -> i64
    requires any T in types(Ts) { T == list<f64, N> } && N != 0 && N != 1
    => N
```

`smoothing_span` reads the width of a batch among its arguments, and its
`requires` takes the span for that width from a table written in place. The
span is fixed as the program is compiled. An empty batch, or one of more
than three readings, has no span in the table, and the call is rejected
([GEN-3c][generics], [GEN-10b][generics], [EXPR-7][expressions]).

```hgl
/** The smoothing span for a batch of one, two or three readings (GEN-3c, EXPR-7). */
const fn smoothing_span<const N: i64, const Span: i64, ...Ts>(batches: ...Ts) -> i64
    requires any T in types(Ts) { T == list<f64, N> } && N in {1, 2, 3} && Span == [1, 5, 20][N - 1]
    => Span

test the_batch_width_selects_its_smoothing_span {
    let pair: list<f64, 2> = [2.0, 5.0]
    let trio: list<f64, 3> = [1.0, 2.0, 6.0]
    assert smoothing_span("morning", pair) == 5
    assert smoothing_span("evening", trio) == 20
}
```

`bin_edges` takes the edges of some bins and the count in each bin. Its
`requires` makes the first list one longer than the second, so the body
can return a `list<f64, Edges>` as a `list<f64, Bins + 1>`
([GEN-7][generics], [TYPE-10][types]). A call with any other sizes is
rejected.

```hgl
/** The edges of the bins that readings are counted in: one more than there are counts. */
const fn bin_edges<const Edges: i64, const Bins: i64>(
    edges: list<f64, Edges>,
    counts: list<i64, Bins>,
) -> list<f64, Bins + 1>
    requires Edges == Bins + 1
    => edges
```

`first_venue` names one child of its input, `let first = venues[0]`. The
name holds the endpoint and reads nothing ([ERR-14][errors]). The operator
call reads it, and each instance selects the candidate for its own `T`
([GEN-7][generics]).

```hgl
/** The reading that leads a batch. */
operator lead_reading<T>(readings: list<T>) -> T

impl const fn lead_reading<T>(readings: list<T>) -> T
    requires T in {i64, f64}
    => readings[0]

/** Publish the first venue's reading of each pair, whatever its type. */
fn first_venue<T>(venues: list<T, 2>) -> T
    requires T in {i64, f64}
{
    when all_valid(venues) {
        let first = venues[0]
        return lead_reading([first])
    }
}

test the_first_venue_leads {
    assert eval first_venue(venues: [[3, 5], _, [4, 6]]) == [3, _, 4]
    assert eval first_venue(venues: [[2.5, 1.0]]) == [2.5]
}
```

The equality in `opening_totals` gives the type of one reading, which no
argument states by itself. The operator alone states it, and its
candidate takes `Reading` from there ([GEN-3c][generics]):

```hgl
/** No running totals yet, for readings that come in pairs. */
operator opening_totals<Pair, Reading>(pair: Pair) -> list<Reading>
    requires Pair == list<Reading, 2>

impl const fn opening_totals<Pair, Reading>(pair: Pair) -> list<Reading> => []

test a_pair_fixes_the_type_of_its_totals {
    let pair: list<f64, 2> = [2.0, 5.0]
    let totals = opening_totals(pair)
    assert batch_total(totals) == 0.0
}
```

`batch_total` sums the readings in order ([CTRL-12][control]). The
list written in the first call selects the `list<f64>` candidate.
The `list<f64>?` candidate would widen it ([GEN-5][generics]).
The second call supplies an optional batch, so the nullable candidate
handles the missing value ([TYPE-14][types]). Each Boolean flag passed to
`observations` counts as one reading.

For an optional pair, the nullable candidate receives both readings
as a growing list when present and null otherwise ([TYPE-10][types]).
The same conversion applies to default pairs.

```hgl
const fn pair_total(pair: list<f64, 2>?) -> f64 => batch_total(pair)

# UNIT-8, TYPE-10: an omitted batch can supply a pair or null.
const OPENING_PAIR: list<f64, 2>? = [2.0, 5.0]
const NO_PAIR: list<f64, 2>? = null
const fn opening_total(values: list<f64>? = OPENING_PAIR) -> f64 => batch_total(values)
const fn no_readings(values: list<f64>? = NO_PAIR) -> bool => values == null

test batch_totals_accept_missing_readings {
    let missing: list<f64>? = null
    assert batch_total([2.0, 5.0]) == 7.0
    assert batch_total(missing) == 0.0
    assert pair_total([2.0, 5.0]) == 7.0
    assert pair_total(null) == 0.0
    assert opening_total() == 7.0
    assert no_readings()
    assert observations(true) + observations(false) == 2
}
```

A batch update written as `[9]` supplies its own list. The candidate
that declares `list<E>` wins over the one that takes the previous
batch's fixed size from the pair ([GEN-5g][generics]).

```hgl
test written_batch {
    let previous: list<i64, 1> = [8]
    assert update_kind((0, previous), [9]) == "batch"
}
```

`batch_kind` has a candidate for a list of two readings and one for a
list of any fixed size. Both take a pair, and the call selects the one
that writes the size ([GEN-5][generics], [GEN-12][generics]).

```hgl
impl const fn batch_kind(values: list<f64, 2>) -> str => "open and close"
impl const fn batch_kind<const N: i64>(values: list<f64, N>) -> str => "series"
```

For one or two readings, `reading_kind` uses the second key to distinguish
an interval from a point. A single reading skips the arm that needs two
types for `ReadingBounds`. For a pair, `closing_position` can ask for the
position after the opening reading because both positions exist.

```hgl
# CTRL-16, GEN-10c. Only an interval needs opening and closing types.
const CLOSING: i64 = 1
struct Interval<...Ts> { bounds: ReadingBounds<...Ts> }

const fn reading_kind<...Ts>(values: ...Ts) -> str {
    if CLOSING in arg_keys(Ts) {
        let pending: Interval<...Ts>? = null
        return "interval"
    }
    return "point"
}

# GEN-3, GEN-7c, GEN-10a. The closing reading follows the opening one.
const fn next_position<...Ts, const Start: i64 = 0>(readings: tuple<...Ts>) -> i64
    requires any k in arg_keys(Ts) { k == Start + 1 }
    => Start + 1

const fn closing_position<...Us{2}>(pair: tuple<...Us>) -> i64 => next_position(pair)

test a_pair_of_readings_has_its_own_candidate {
    assert closing_position((2.0, 5.0)) == 1
    assert reading_kind(2.0) == "point"
    assert reading_kind(2.0, 5.0) == "interval" && reading_kind(2.0, 5) == "interval"
    assert batch_kind([2.0, 5.0]) == "open and close"
    assert batch_kind([1.0, 2.0, 6.0]) == "series"
    # GEN-5h. The second candidate widens the differing literal in closing.
    assert closing_reading(ReadingBounds(opening: 2, closing: 5)) == 5.0
    assert closing_reading(reading_bounds(2, 5)) == 5.0
}
```

`closing_reading(ReadingBounds(opening: 2, closing: 5))` takes the
`ReadingBounds<f64, f64>` candidate and returns `5.0`. Both candidates
take the opening as an `f64`, so the choice turns on the closing literal.
The generic function `reading_bounds` takes its argument types from the
expected result, so the same candidate wins for `reading_bounds(2, 5)`
([GEN-5h][generics]).

`reading_change` compares the latest reading with one chosen by a
compile-time position. Its requirement states that the position is an
`i64`, which satisfies the membership required by `reading_at`
([GEN-7][generics], [GEN-13][generics]).

```hgl
const fn reading_at<const Position: i64>(values: list<f64, 2>) -> f64
    requires type(Position) in {i64}
    => values[Position]

/** Measure the change from a chosen reading to the latest one. */
const fn reading_change<Position>(values: list<f64, 2>) -> f64
    requires type(Position) == i64
    => values[1] - reading_at<Position>(values)
```

The two negative positions in `from_end` make `N` a value parameter
([GEN-13a][generics]). Position `-2` selects the first of the two readings.

```hgl
const fn from_end<N>(values: list<f64, 2>) -> f64
    requires N in {-1, -2}
    => values[N]
```

In a graph, the name of a loop over a range of constant bounds is a constant
in each pass ([CTRL-16][control]). So `weighted` gives it to `reading_at` as
the position, and its `if` composes one branch for each entry.

```hgl
fn weighted(values: list<f64, 2>) -> list<f64, 2> =>
    [for i in 0..<2: if i == 0 { reading_at<i>(values) * 0.5 } else { reading_at<i>(values) }]
```

The name can size a written list too ([TYPE-10][types]). `growing_score`
makes a `list<f64, 1>` in its first pass and a `list<f64, 2>` in its second.

```hgl
/** Score a pair: the first reading, with the mean of the first one and of both. */
fn growing_score(values: list<f64, 2>) -> f64 {
    var score = values[0]
    for i in 1..<3 {
        let batch: list<f64, i> = [for j in 0..<i: values[j]]
        score = score + mean(batch)
    }
    return score
}
```

The `reading` helper uses one module constant for the conversion policy
in both the requirement and the call ([GEN-16][generics]).

```hgl
const STRICT: InvalidPolicy = .fail

const fn reading<T>(value: T) -> f64
    requires convert{invalid: STRICT}(T) -> f64
    => convert<f64>{invalid: STRICT}(value)
```

To reverse a fill, `reverse_fills` passes `neg_` to `transform`. For an
integer batch number, the `active_batch` node makes `lots` a connection
of integers. The graph instance can then choose integer negation.
For a fixed list of fills, each call can give both types explicitly
([GEN-14][generics]).

The decoder in `read_lots` may return no quantity. Passing `signed_lots`
works because its integer implementation always returns a quantity, which
satisfies the promised nullable result ([GEN-6][generics], [FN-17][functions]).

```hgl
# GEN-6d, FN-17: the integer candidate always supplies the promised value.
operator signed_lots<T>(fills: T) -> i64?
impl const fn signed_lots(fills: i64) -> i64 => -fills

const fn read_lots(decode: const fn(i64) -> i64?, fills: i64) -> i64 {
    let lots = decode(fills)
    return if lots == null { 0 } else { lots }
}

operator active_batch<T>(batch: T) -> bool
impl const fn active_batch<T>(batch: T) -> bool => true
impl fn active_batch(batch: i64) -> bool { when { return batch > 0 } }

const fn transform<P, R>(f: const fn(P) -> R, x: P) -> R => f(x)

const fn positive_fills(fills: i64) -> i64? {
    let count = transform(fn(n) {
        if n > 0 { return n }
        return null
    }, fills)
    return count
}

test only_positive_fills_have_a_count {
    assert positive_fills(3) == 3
    assert positive_fills(0) == null
}

fn reverse_fills<T>(const batch: T, const fills: i64) -> i64 {
    let lots = if active_batch(batch) { fills }
    return transform(neg_, lots)
}

test reverse_active_fills {
    assert read_lots(signed_lots, 5) == -5
    # GEN-14. Each pair of type arguments belongs to one fill.
    let reversed = [
        transform<i64, i64>(neg_, 5),
        transform<i64, i64>(neg_, 2),
        transform<i64, i64>(neg_, 7),
        transform<i64, i64>(neg_, 1),
        transform<i64, i64>(neg_, 6),
        transform<i64, i64>(neg_, 4),
        transform<i64, i64>(neg_, 8),
        transform<i64, i64>(neg_, 3),
        transform<i64, i64>(neg_, 9),
    ]
    assert reversed == [-5, -2, -7, -1, -6, -4, -8, -3, -9]
    assert eval reverse_fills(batch: 1, fills: 5) == [-5]
}
```

The raw fill stream can be returned while the same graph still checks that
fills can be used as the denominator of a ratio. The generic sink keeps
the calculation live and has no wake of its own
([GEN-2][generics], [FN-3][functions], [TIME-3][temporal]).

```hgl
@suppress_warning("node.no_activation")
fn retain_check<T>(input: T) { when modified([]) {} }

fn checked_fills(fills: i64) -> i64 {
    retain_check(100 // fills)
    return fills
}

test a_ratio_check_runs_alongside_raw_fills {
    assert eval checked_fills([2, 4]) == [2, 4]
    assert raises("numeric.division_by_zero") {
        eval checked_fills([2, 0])
    }
}
```

The size of a batch need not be written out. A value function of constants
computes it where the call is compiled, so `quiet` is a `list<f64, 4>`
([GEN-8][generics]). `with_reserve<f64>` adds one to that size for
`reserved`. The same calculation inside `ok` supplies a fixed
result to `usable_size`. In `backup_batch`, the original batch gives
`N` its value and `M == N` sets the backup's size to four ([GEN-3c][generics]).

```hgl
/** How many readings a batch holds for so many venues, two from each. */
const fn readings_for(venues: i64) -> i64 => venues * 2

const VENUES: i64 = 2

/** The size of a batch of `T` readings that has room for one more. */
const fn with_reserve<T>(readings: i64) -> i64 => readings + 1

/** A batch of one size that repeats a quiet market's reading. */
const fn flat_batch<const N: i64>(reading: f64) -> list<f64, N> => [for i in 0..<N: reading]

/** Fill a backup batch with one reading per original position (GEN-3c). */
const fn backup_batch<const N: i64, const M: i64>(original: list<f64, N>, reading: f64) -> list<f64, M>
    requires M == N
    => flat_batch<M>(reading)

/** A fixed batch size can also arrive as a successful result (FN-1, ERR-2). */
const fn usable_size(const size: result<i64, error>) -> bool => is_ok(size)

const fn has_batch_size(const venues: i64) -> bool => usable_size(ok(readings_for(venues)))

test a_batch_size_is_computed_from_the_venues {
    assert has_batch_size(VENUES)
    let quiet: list<f64, 4> = flat_batch<readings_for(VENUES)>(2.5)
    assert mean(quiet) == 2.5
    # GEN-8c: a generic function computes the size too.
    let reserved: list<f64, 5> = flat_batch<with_reserve<f64>(readings_for(VENUES))>(2.5)
    assert mean(reserved) == 2.5
    let backup = backup_batch(quiet, 1.0)
    assert backup[3] == 1.0
}
```

`SlotReadings` takes the same computed size as its default. The bare type in
`slot_mean` holds four readings, two from each of the two venues, and a slot
of another size is rejected ([GEN-2d][generics], [GEN-8][generics]).

```hgl
/** One slot's readings: by default, as many as the venues send (GEN-2d). */
struct SlotReadings<const N: i64 = readings_for(VENUES)> { values: list<f64, N> }

const fn slot_mean(slot: SlotReadings) -> f64 => mean(slot.values)

test a_slot_holds_the_readings_of_every_venue {
    assert slot_mean(SlotReadings(values: [1.0, 2.0, 3.0, 6.0])) == 3.0
    assert slot_mean(SlotReadings(values: flat_batch<readings_for(VENUES)>(2.5))) == 2.5
}
```

For a pair of prices, `flat_prices(1)` takes `1` as an integer count of
ticks. Each tick is worth `0.125`. Asking for three prices sets `N` to
`3` from the result type ([GEN-5c][generics]). The condition `N == 2`
then rules out the integer candidate before the compiler settles the
literal's type ([GEN-5j][generics]). The other candidate takes `1` as
an `f64` and repeats it three times.

```hgl
/** A pair of prices in ticks or three prices in currency units. */
operator flat_prices<T, R>(price: T) -> R

impl const fn flat_prices<const N: i64>(ticks: i64) -> list<f64, N>
    requires N == 2
    => flat_batch<N>(convert<f64>(ticks) * 0.125)

impl const fn flat_prices(price: f64) -> list<f64, 3> => [price, price, price]

test the_requested_size_selects_the_price_unit {
    # GEN-5c, GEN-5j. Only the result type supplies N.
    let pair: list<f64, 2> = flat_prices(1)
    let trio: list<f64, 3> = flat_prices(1)
    assert pair == [0.125, 0.125]
    assert trio == [1.0, 1.0, 1.0]
}
```

`moved_mean` counts in ticks for a pair, and in currency units for a
nonempty batch of any other size. The generic `raised_mean` states
`N != 0` and `N != 2`, so the candidate that asks `N == 2` takes none of
its batches ([GEN-7b][generics]). The literal `1` is then the `f64` of the
other candidate ([GEN-5j][generics]).

```hgl
/** The mean of a batch, moved by ticks for a pair or by currency units. */
operator moved_mean<Batch, Step>(prices: Batch, step: Step) -> f64

impl const fn moved_mean<const N: i64>(prices: list<f64, N>, ticks: i64) -> f64
    requires N == 2
    => batch_total(prices) / 2.0 + convert<f64>(ticks) * 0.125

impl const fn moved_mean<const N: i64>(prices: list<f64, N>, amount: f64) -> f64
    requires N != 0
    => mean(prices) + amount

/** GEN-5j, GEN-7b. No pair comes here, so 1 is a currency unit. */
const fn raised_mean<const N: i64>(prices: list<f64, N>) -> f64
    requires N != 0 && N != 2
    => moved_mean(prices, 1)

test a_batch_that_is_no_pair_moves_by_currency_units {
    let pair: list<f64, 2> = [2.0, 5.0]
    let trio: list<f64, 3> = [1.0, 2.0, 6.0]
    assert moved_mean(pair, 1) == 3.625
    assert raised_mean(trio) == 4.0
}
```

`report_label` picks its heading from a comparison of the same constant.
The first `>` closes the argument list, so the `<` after `VENUES` compares,
with or without spaces ([GEN-14][generics]). A greater-than comparison there
needs parentheses. After the call, `>(1)` compares its result with one.

```hgl
/** Label a desk's report. `single` is settled as the program is compiled. */
const fn report_label<const single: bool>() -> str =>
    if single { "one page" } else { "page per venue" }

/** Count the pages needed for the report. */
const fn report_pages<const single: bool>() -> i64 =>
    if single { 1 } else { VENUES }

test a_report_is_labelled_by_its_venue_count {
    # GEN-14c, LEX-27: the second > compares the page count.
    assert report_pages<VENUES<2>() >(1)
    # EXPR-1: include the cover before comparing the total.
    assert report_pages<VENUES<2>() + 1 >(2)
    assert report_label<VENUES < 3>() == "one page"
    assert [report_label<VENUES < 2>(), "summary"] == ["page per venue", "summary"]
}
```

`batch_reports.hgl` runs on both hgraph and hgl-rust. `Report()` leaves every
field out: the scale and the layout have their defaults, and the title, which
has none, is null ([TYPE-5][types]). `scaled` makes one entry for each reading
([EXPR-17][expressions]). `Layout(number)` is the member with that number, and
any other number fails with `enum.no_member` ([TYPE-7][types]).

```hgl
/** How a report shows its batch. */
enum Layout { table = 1, chart = 2 }

/** What a report says of a batch where nothing else is asked. */
struct Report {
    scale: f64 = 0.5
    layout: Layout = Layout.table
    title: str?
}

/** Each reading of a batch, on the scale of its report. */
const fn scaled(readings: list<f64>, report: Report) -> list<f64> =>
    [for reading in readings: reading * report.scale]

/** The layout that a desk asks for by its number. */
const fn layout_of(number: i64) -> Layout => Layout(number)
```

```hgl
test a_report_has_its_defaults {
    assert scaled([2.0, 5.0], Report()) == [1.0, 2.5]
    assert scaled([2.0, 5.0], Report(scale: 2.0)) == [4.0, 10.0]
    assert Report(title: "noon").layout == layout_of(1)
    assert raises("enum.no_member") { layout_of(3) }
}
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.sized_batches::mean_of_fixed_size_lists
...
passed   executable  examples.sized_batches::a_batch_size_is_computed_from_the_venues
...
```

Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check` finds the
source without a directory argument. This project uses only core and needs
no lock file.

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[core-numeric]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
