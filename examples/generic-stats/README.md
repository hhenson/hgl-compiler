# Generic statistics

One running summary written once and used for `i64`, `f64` and a user's
own `Money` struct, a fixed-size mean that refuses an empty list at
compile time, and a field-by-field comparison written once for any
struct.

## Problem

A desk tracks the same running summary (count, total and largest value
seen so far) over several streams: integer fills, floating-point
readings, and monetary amounts held in minor units of a currency.
Writing a separate accumulator for each type duplicates the logic.
Instead, `Money` supplies its own `+` and `<` candidates to core's
operators, and one generic node summarizes any type that supports them.
Alongside it, a fixed-size batch mean takes a list whose length is a
compile-time constant and rejects an empty list before anything runs.
An audit trail also asks which fields of a record changed: one generic
function compares two values of any struct field by field.

## Features

- `magnitude` dispatches on a whole `Reading`. A `Count` has its own
  candidate. A `Temperature` takes the candidate for its parent
  `Measurement`. A `Scaled` reading multiplies its factor by the magnitude of
  the reading it contains, which may be scaled itself ([GEN-39][generics]).
- `heading` is a mesh whose result depends on the type of its key. A `str`
  has its own implementation, and the block takes every other type
  ([MESH-1][meshes], [GEN-40][generics]). Executing a mesh is still pending.

- A user struct, `Money` ([TYPE-3][types]), and value candidates of
  core's `+` (`add_`) and `<` (`lt_`) operators for it
  ([GEN-4][generics], [GEN-5][generics]).
- A callback, `neg_`, selected when a generic graph supplies the input
  type ([GEN-7][generics], [FN-17][functions]).
- In `positive_fills`, the callback returns the fill count or null.
  Its two returns give `transform` an `i64?` result ([FN-17c][functions], [CTRL-10][control]).
- The helper `latest<C>` reads the last element of a list with
  `getitem_(batch, -1)`, even though the module declares a generic candidate
  that returns zero ([GEN-7][generics], [GEN-19][generics]).
- A generic value function, `larger<T>`, with a named operator
  requirement `requires lt_(T, T) -> bool` ([FN-1][functions],
  [GEN-3][generics], [GEN-7][generics], [GEN-16][generics]).
- A lifted call to `calibrated(reading)` inherits the operator's factors
  `[1]`. For an `f64` reading the candidate takes a `list<f64>`, so the
  default multiplies each reading by `1.0` ([GEN-6g][generics], [FN-6][functions]).
- A generic struct, `Summary<T>` ([TYPE-3][types], [GEN-1][generics],
  [GEN-2][generics]).
- A generic record of a change, `Revision<T>` ([TYPE-16a][types]).
- A generic node, `summary<T>`, taking and returning an `atomic<...>`
  connection ([TYPE-9][types]), keeping nullable `state`
  ([FN-2][functions], [TYPE-14][types], [ERR-12][errors],
  [TIME-3][temporal], [TIME-5][temporal], [TIME-6][temporal]), and
  requiring the `add_` its body uses ([GEN-16][generics]), and leaving
  the `lt_` that `larger` requires to each call ([GEN-7][generics]).
- A `const` generic size parameter, `mean<const N: i64>(values: list<f64, N>)`,
  with `requires N != 0` ([GEN-13][generics], [TYPE-10][types],
  [GEN-3][generics], [GEN-7][generics], [CTRL-12][control],
  [NUM-1][core-numeric]).
- A size that a `const fn` computes from a constant,
  `flat_batch<readings_for(VENUES)>(2.5)` ([GEN-8][generics],
  [FN-1][functions]).
- A comparison of a constant as a generic argument,
  `report_label<VENUES<3>()` ([GEN-14][generics]).
- The helper `start_batch` wraps a first reading in a list whose element type
  is the reading's type ([GEN-7d][generics]).
- `start_shared_batch` puts readings of two feeds in one list. Its two
  equalities, `Batch == list<Backup> && Batch == list<Primary>`, make the
  feeds' reading types one type ([GEN-7d][generics]).
- Two sizes tied by a formula, `requires Edges == Bins + 1`, which the
  body then takes as one ([GEN-3][generics], [GEN-7][generics]).
- `fill_total` sums a fixed-size batch of fills. Its `requires N != 0`
  lets it call `reduce(add_, fills)` without a start value. The example
  supplies the batch size with `fill_total<3>` ([GEN-7b][generics]).
- An `observations` candidate counts a Boolean flag. Its requirement
  `T == delta<strip_null(bool?)>` accepts `bool`, the delta type of the
  non-null flag ([GEN-3d][generics], [TYPE-16a][types]).
- A generic loop over a struct's fields, `for name in before`, that
  reads the same field of a second value with `getattr_(after, name)`
  ([CTRL-15][control], [GEN-19][generics]), under an `each` requirement
  over `field_types(S)` ([GEN-10][generics], [GEN-3][generics]).
- A generic value argument selects the amount field to compare
  ([GEN-8][generics], [CTRL-16][control]).
- A type pack in an audit row, `tuple<str, ...Ts>`, and a struct that holds
  it, `AuditRow<...Ts>` ([GEN-10][generics], [TYPE-3][types]), read
  through a call that hands its pack on, `audit_names<...Ts>`, sliced to its
  trailing cells, `row[1:]` ([EXPR-35][expressions]), whose first cell is
  given to an operator that an `each` over the pack's types states
  ([GEN-7b][generics]), and published
  by a value function lifted into the graph ([FN-6][functions],
  [TYPE-9][types]).
- `audit_label`, which labels an audit row with the name of its first value,
  bound by an `any` over the keys of a named pack ([GEN-10b][generics],
  [GEN-17a][generics]).
- An operator given as a function with the types of its pack written,
  `complete<str, i64>`, to check the cells of an audit row
  ([FN-17][functions], [GEN-8][generics], [GEN-10][generics]).
- A generic node, `first_venue<T>`, that names a child of its input and gives
  the name to an operator ([ERR-14][errors], [GEN-7][generics]).
- `primary_update` publishes the primary reading's change from a pack of
  live readings. It uses `modified(readings[0])` to admit that entry's
  delta ([FN-19][functions], [TIME-4][temporal]).
- A generic struct whose `const` argument is a `str`, `Amount<"GBP">`,
  that the compiler tells apart from `Amount<"EUR">`
  ([TYPE-3][types], [GEN-8][generics], [GEN-13][generics],
  [TYPE-18][types], [FMT-5][core-formatting]).
- A generic function over every struct that inherits from an abstract one,
  `larger_trade<T>` with `requires T is Trade` ([GEN-3][generics],
  [GEN-7][generics]), and one with a branch for one kind,
  `if T is ForwardTrade` ([CTRL-16][control]).
- A parameter whose default tests the type of another argument,
  `later: bool = T is DeferredTrade` ([GEN-13a][generics], [UNIT-8][units]).
- A graph, `weighted`, whose loop over a constant range gives each position
  as a generic argument and to a constant `if` ([CTRL-16][control],
  [EXPR-17][expressions]).
- An operator, `booking_desk`, that sends a `ForwardTrade` to the forwards
  desk because `DeferredTrade` is its nearer parent ([GEN-41][generics]).
- A test that tries another desk for the argument a call leaves out, by
  declaring its own `booking_desk` candidate ([TST-1][tests],
  [UNIT-8][units]).
- A struct with its own `eq_`, `Quote`, compared by it inside a tuple, a
  list, a dictionary and a nullable ([OPS-2][core-scalar],
  [GEN-4][generics], [TYPE-14][types]), and inside a tuple that a
  generic function builds ([GEN-7][generics], [GEN-16][generics]).
- Explicit generic arguments on a call, `summary<Money>(...)`
  ([GEN-8][generics]), and compile-time rejection of an unmet
  requirement (`requires.unmet`, [GEN-3][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

Everything lives in `generic_stats.hgl`, the module
`examples.generic_stats`.

A report asks `heading` for the heading of each row ([MESH-1][meshes]).
The key's type is the generic argument `T`, and each `T` that the program
asks with has one implementation. `book_heading` asks with a `str`, which
the `impl fn` takes. `batch_heading` asks with an `i64`, which no candidate
takes, so it has the block ([GEN-40][generics]). The compiler checks these
choices. No test here runs them, since executing a mesh is still pending:

```hgl
mesh heading<T>(row: T) -> result<str, error> => ok("batch")
impl fn heading(row: str) -> result<str, error> => ok(row)
```

The `cover` adaptor asks for the heading from outside the mesh. Its key
reaches the host one cycle later. If the heading is already live, the
adaptor reads it immediately ([MESH-3][meshes], [MESH-8][meshes]).

```hgl
feed cover_title() -> result<str, error>
adaptor cover serves cover_title { cover_title = book_heading("Trades") }
```

`magnitude` is a dispatch, so the kind of each reading that comes chooses
its implementation. The one for `Scaled` calls `magnitude` again on the
reading inside. The compiler accepts that because the call is on a part of
the value, which always ends ([GEN-39][generics]):

```hgl
test a_scaled_reading_takes_every_factor {
    let count = Count(unit: "lots", value: 3)
    let dozens = Scaled(unit: "lots", factor: 12.0, source_reading: count)
    let gross = Scaled(unit: "lots", factor: 12.0, source_reading: dozens)
    assert eval reading_size(sample: [count, gross]) == [3.0, 432.0]
}
```

`Money` is a nominal struct with public fields ([TYPE-3][types]):

```hgl
export struct Money {
    currency: str
    minor: i64
}
```

Core's `+` and `<` bind the nominal operators `add_` and `lt_`, in scope
from the prelude. An `impl const fn` declares a value candidate for a
named operator ([GEN-4][generics]); here each candidate takes two
`Money` values:

```hgl
impl const fn add_(lhs: Money, rhs: Money) -> Money =>
    Money(currency: lhs.currency, minor: lhs.minor + rhs.minor)
```

```hgl
impl const fn lt_(lhs: Money, rhs: Money) -> bool => lhs.minor < rhs.minor
```

When `+` or `<` is applied to two `Money` values, candidate selection
picks these concrete candidates ([GEN-5][generics]). Equality (`==`)
comes from core's structural equality on structs ([OPS-2][core-scalar]).

`larger` is a generic value function ([FN-1][functions],
[GEN-1][generics]). A generic body is checked once at its declaration
under its stated `requires`, not re-checked per call
([GEN-7][generics]). Writing `requires lt_(T, T) -> bool` asks for a
value candidate of `lt_` taking two `T` and returning `bool`
([GEN-3][generics], [GEN-16][generics]), which authorizes `a < b` in the
body; each concrete instance then selects its own candidate
([GEN-5][generics]):

```hgl
export const fn larger<T>(a: T, b: T) -> T requires lt_(T, T) -> bool =>
    if a < b { b } else { a }
```

`Summary<T>` is a generic struct ([TYPE-3][types]); different arguments
produce distinct nominal types (`Summary<i64>`, `Summary<f64>`,
`Summary<Money>`):

```hgl
export struct Summary<T> {
    count: i64
    total: T
    largest: T
}
```

`summary` remembers what it has seen, so it is a node with `state` and
`when` ([FN-2][functions], [TIME-3][temporal], [TIME-5][temporal],
[TIME-6][temporal]). Its `requires` asks for the `add_(T, T) -> T` that its
own `+` uses ([GEN-3][generics], [GEN-16][generics]). It says nothing of the
`<` in `larger`, which states that itself: each instance of `summary` is
held to it ([GEN-7][generics]), and a `requires` that repeated it would be
warned of (`requires.unused`, [GEN-16][generics]):

```hgl
export fn summary<T>(value: atomic<T>) -> atomic<Summary<T>> requires add_(T, T) -> T {
    state seen: Summary<T>? = null
    when {
        let before = seen
        let next = if before == null {
            Summary(count: 1, total: value, largest: value)
        } else {
            Summary(
                count: before.count + 1,
                total: before.total + value,
                largest: larger(before.largest, value),
            )
        }
        seen = next
        return next
    }
}
```

The node takes `atomic<T>` and returns `atomic<Summary<T>>`. `atomic<V>`
keeps a composite value whole on the wire, and for non-composite scalars
like `i64` and `f64` it normalizes to the scalar itself
([TYPE-9][types]). Using `atomic<T>` means one node works for scalars
and structs alike without `all_valid` (a bare `T` read whole needs
`all_valid` for a struct, and `all_valid` of a scalar instance is
hgl-compiler#1227).

`seen` starts `null` as a nullable `Summary<T>?` ([TYPE-14][types]).
Binding the immutable local `let before = seen` and testing
`before == null` refines `before` to `Summary<T>` in the `else` branch
([ERR-12][errors]). The `Summary(...)` constructor infers `T` from its
field values ([GEN-2][generics]).

`mean` takes a fixed-size list `list<f64, N>` ([TYPE-10][types]) whose
size is a `const` generic value parameter ([GEN-13][generics]). `N` is
read as a compile-time constant in `batch_total(values) / N`
([GEN-7][generics], [NUM-1][core-numeric]).
Writing `requires N != 0` rules out an empty list
at compile time ([GEN-3][generics]):

```hgl
export const fn mean<const N: i64>(values: list<f64, N>) -> f64 requires N != 0 {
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
    ┌─ ./generic_stats.hgl:100:12
    │
 50 │ export const fn mean<const N: i64>(values: list<f64, N>) -> f64 requires N != 0 {
    │                                                                          ------ the condition that does not hold
    ·
100 │     return mean(empty)
    │            ^^^^^^^^^^^
    │
    = rule GEN-3
```

`changed_fields` names the fields whose values differ. `S in struct`
lets the body loop over the fields of an `S` ([GEN-10][generics]), and
the `each` requirement asks for `!=` (`ne_`) on every field type
([GEN-3][generics]). The loop is unrolled in each instance, one pass per
field in the struct's order, `name` a constant in its pass
([CTRL-15][control]). When `name` is `"minor"`, the two calls to
`getattr_` read `before.minor` and `after.minor`. Both have the field's
own type, so the comparison uses the operation the `each` guarantees
([GEN-19][generics]).

```hgl
export const fn changed_fields<S>(before: S, after: S) -> str
    requires S in struct && each T in field_types(S) { ne_(T, T) -> bool }
{
    var names = ""
    for name in before {
        if getattr_(before, name) != getattr_(after, name) {
            names += name + ";"
        }
    }
    return names
}
```

An audit export excludes binary columns. The outer `each` guarantees
that each record meets the inner requirement of `columns`
([GEN-7][generics], [GEN-10][generics]). Two amounts give four columns.

```hgl
# GEN-7c, GEN-10h. Count columns in audit records that exclude binary data.
const fn columns<T>(record: T) -> i64
    requires each F in field_types(T) { F != bytes }
{
    var count = 0
    for name in record { count += 1 }
    return count
}

const fn audit_columns<S>(rows: S) -> i64
    requires S in struct && each T in field_types(S) { each F in field_types(T) { F != bytes } }
{
    var count = 0
    for name, record in rows { count += columns(record) }
    return count
}

struct AuditPair {
    opening: Money
    closing: Money
}
```

To audit one part of an amount, `amount_field_changed` compares the
field named by its generic argument. For `"minor"`, only the pass for
the minor-unit field compares values ([CTRL-16][control]).

```hgl
/** Whether the chosen field of an amount changed. */
const fn amount_field_changed<const Key: str>(before: Money, after: Money) -> bool {
    for name, value in before {
        if name == Key { return value != getattr_(after, name) }
    }
    return false
}
```

`audit_label` gives a row its leading label: the name of the first value
it is called with. An `any` over the keys of a named pack binds `label` to
the first key that meets the equality, and a key of a named pack is a `str`
([GEN-10b][generics], [GEN-17a][generics]). The same `any` over a positional
pack binds an `i64`, the position:

```hgl
/** The leading label of an audit row: the name of its first value. */
export const fn audit_label<const label: str, ...Ts>(cells: ...{Ts}) -> str
    requires any key in arg_keys(Ts) { label == key } => label

/** The position of the first value given without a name. */
const fn first_position<const position: i64, ...Ts>(cells: ...Ts) -> i64
    requires any key in arg_keys(Ts) { position == key } => position

test an_audit_row_is_led_by_its_first_name {
    assert audit_label(currency: "GBP", minor: 500) == "currency"
    assert first_position(7) == 0
}
```

The constant-name read of `amount_field_changed` can also select an
endpoint in a temporal hook. `observed_minor` fits the name to `"minor"` on
`Money`. The hook publishes that amount once the selected field is valid ([GEN-19][generics]).

```hgl
fn observed_field<S, const name: str>(sample: S) -> i64 requires S in struct {
    when valid(getattr_(sample, name)) && valid([]) { return getattr_(sample, name) }
}

fn observed_minor(sample: Money) -> i64 => observed_field<Money, "minor">(sample)
```

The graph visits both fields of an atomic amount. Only the pass for
`minor` wires a subtraction, so the currency text never enters the
calculation ([CTRL-15][control], [CTRL-16][control]).

```hgl
fn minor_change(sample: atomic<Money>, previous: i64) -> i64 {
    var change = previous
    for name, value in sample {
        if name == "minor" { change = value - previous }
    }
    return change
}
```

`first_venue` names one child of its input, `let first = venues[0]`. The
name holds the endpoint and reads nothing ([ERR-14][errors]). The operator
call reads it, and each instance selects the candidate for its own `T`
([GEN-7][generics]).

```hgl
/** The reading that leads a batch. */
operator lead_reading<T>(readings: list<T>) -> T
impl const fn lead_reading<T>(readings: list<T>) -> T requires T in {i64, f64} => readings[0]

/** Publish the first venue's reading of each pair, whatever its type. */
fn first_venue<T>(venues: list<T, 2>) -> T requires T in {i64, f64} {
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

Value tests check `Money`'s operator candidates and `larger` directly
([TST-3][tests]):

```hgl
test money_uses_its_own_operator_candidates {
    let small = Money(currency: "GBP", minor: 150)
    let large = Money(currency: "GBP", minor: 250)
    assert small + large == Money(currency: "GBP", minor: 400)
    assert small < large
    assert (small<large, large.minor>(small.minor)) == (true, true)
    assert larger(small, large) == large
}
```

The last pair of comparisons checks the ordering in both directions.
Since `small` is a local value, `<` compares and the comma separates the
two results ([GEN-14][generics]).

`assert eval` runs `summary` over dense traces, with `_` marking a
silent cycle ([TST-5][tests], [TST-6][tests]). For `i64` and `f64`,
`atomic<T>` normalizes to `T` and `T` is inferred from the trace
([TYPE-9][types], [GEN-2][generics]):

```hgl
test summary_runs_for_numbers {
    assert eval summary(value: [2, _, 1, 5]) == [
        Summary(count: 1, total: 2, largest: 2),
        _,
        Summary(count: 2, total: 3, largest: 2),
        Summary(count: 3, total: 8, largest: 5),
    ]
    assert eval summary(value: [1.5, 0.5, 2.5]) == [
        Summary(count: 1, total: 1.5, largest: 1.5),
        Summary(count: 2, total: 2.0, largest: 1.5),
        Summary(count: 3, total: 4.5, largest: 2.5),
    ]
}
```

For `Money`, `summary<Money>` supplies the generic argument explicitly
([GEN-8][generics]), and the same node runs with `Money`'s `add_` and
`lt_` candidates:

```hgl
test summary_runs_for_money {
    let a = Money(currency: "GBP", minor: 150)
    let b = Money(currency: "GBP", minor: 100)
    let c = Money(currency: "GBP", minor: 250)
    assert eval summary<Money>(value: [a, b, c]) == [
        Summary(count: 1, total: Money(currency: "GBP", minor: 150), largest: a),
        Summary(count: 2, total: Money(currency: "GBP", minor: 250), largest: a),
        Summary(count: 3, total: Money(currency: "GBP", minor: 500), largest: c),
    ]
}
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
    requires any T in types(Ts) { T == list<f64, N> } && N != 0 && N != 1 => N
```

`bin_edges` takes the edges of some bins and the count in each bin. Its
`requires` makes the first list one longer than the second, so the body
can return a `list<f64, Edges>` as a `list<f64, Bins + 1>`
([GEN-7][generics], [TYPE-10][types]). A call with any other sizes is
rejected.

```hgl
/** The edges of the bins that readings are counted in: one more than there are counts. */
const fn bin_edges<const Edges: i64, const Bins: i64>(
    edges: list<f64, Edges>, counts: list<i64, Bins>
) -> list<f64, Bins + 1> requires Edges == Bins + 1 => edges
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

```hgl
test batch_totals_accept_missing_readings {
    let missing: list<f64>? = null
    assert batch_total([2.0, 5.0]) == 7.0
    assert batch_total(missing) == 0.0
    assert observations(true) + observations(false) == 2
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
types for `ReadingBounds`.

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

test a_pair_of_readings_has_its_own_candidate {
    assert reading_kind(2.0) == "point"
    assert reading_kind(2.0, 5.0) == "interval"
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

`changed_fields` is instantiated for `Money`, whose fields are compared
in declaration order. Each audit row starts with the names of the
changed fields. The pack `...Ts` supplies the types of the remaining
cells ([GEN-10][generics]). The same `audit_names` function reads a
row that stores the currency and amount separately and one that
stores the whole `Money` value.

```hgl
export const fn audit_names<...Ts>(row: tuple<str, ...Ts>) -> str => row[0]
```

The example leaves out column headings read from a forwarded writer's
parameter names ([GEN-17][generics]).

`AuditRow` holds the same cells in a struct. Its pack takes the types a
use writes, `AuditRow<str, i64>`, so `row.cells` is a
`tuple<str, str, i64>`.

```hgl
export struct AuditRow<...Ts> { cells: tuple<str, ...Ts> }
```

`audit_row_names` takes a row of any cells. Its parameter
`AuditRow<...Ts>` binds the pack from the row it is given, and the call
`audit_names<...Ts>` hands that pack on whole ([GEN-10][generics],
[GEN-8][generics]). A pack among type arguments is written only as an
expansion: `AuditRow<Ts>` is rejected with `pack.unexpanded`.

```hgl
export const fn audit_row_names<...Ts>(row: AuditRow<...Ts>) -> str =>
    audit_names<...Ts>(row.cells)
```

The last cell holds the amount in minor units. Writing the tuple,
index and result types on `getitem_` checks that the cell at position
two is an `i64` ([GEN-8][generics], [GEN-19][generics]).

```hgl
test an_audit_row_is_held_in_a_struct {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    let row = AuditRow<str, i64>(
        cells: (changed_fields(before, after), after.currency, after.minor),
    )
    assert audit_names(row.cells) == "minor;"
    assert getitem_<tuple<str, str, i64>, i64, i64>(row.cells, 2) == 250
    assert audit_row_names(row) == "minor;"
    assert audit_cells(row.cells) == ("GBP", 250)
    assert first_cell_filled(row.cells)
    assert eval amount_cells(row: [null, row.cells]) == [_, ("GBP", 250)]
}
```

`audit_header_width()` gives the constant start of the slice. `audit_cells`
skips the changed names and returns the remaining cells as a tuple
([EXPR-35][expressions], [GEN-8c][generics]).

```hgl
const fn audit_header_width() -> i64 => 1

/** Read the trailing values of an audit row, without the changed field names. */
export const fn audit_cells<...Ts>(row: tuple<str, ...Ts>) -> tuple<...Ts> => row[audit_header_width():]
```

`first_cell_filled` gives the first of those cells to the operator
`cell_filled`. The bound `{1:*}` makes sure that there is one, and the
`each` states that the operator takes every type of the pack, so the
call is accepted where the function is declared ([GEN-7b][generics],
[GEN-10][generics]).

```hgl
/** Whether one cell of an audit row holds a value. */
operator cell_filled<T>(cell: T) -> bool
impl const fn cell_filled(cell: str) -> bool => cell != ""
impl const fn cell_filled(cell: i64) -> bool => cell != 0

/** Whether the first cell after the changed field names holds a value. */
export const fn first_cell_filled<...Ts{1:*}>(row: tuple<str, ...Ts>) -> bool
    requires each T in types(Ts) { cell_filled(T) -> bool }
{
    let cells = audit_cells(row)
    return cell_filled(cells[0])
}
```

`amount_cells` forwards the currency and amount as connections. A null
row leaves both cells invalid ([TIME-9][temporal], [GEN-21h][generics]).

```hgl
export fn amount_cells(row: tuple<str, str, i64>?) -> tuple<str, i64> => row[1:]
```

`row_passes` applies a check to those cells. The check is the operator
`complete`, given with the types of its pack: in `complete<str, i64>` they
stand in the input `tuple<...Ts>`, so it fits a function of a
`tuple<str, i64>` ([FN-17][functions], [GEN-8][generics]):

```hgl
/** Whether the cells of an audit row are filled in, whatever their types. */
operator complete<...Ts>(cells: tuple<...Ts>) -> bool
impl const fn complete(cells: tuple<str, i64>) -> bool => cells[0] != ""

/** Apply a check to the cells of an amount's audit row. */
const fn row_passes(check: const fn(tuple<str, i64>) -> bool, row: AuditRow<str, i64>) -> bool =>
    check(audit_cells(row.cells))

test an_audit_row_passes_a_check_of_its_cells {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    let unnamed = Money(currency: "", minor: 250)
    assert row_passes(complete<str, i64>, audit_row(before, after))
    assert !row_passes(complete<str, i64>, audit_row(before, unnamed))
}
```

`audit_row` makes the row of a change to an amount. Called with
connections of `Money`, it runs for each change and publishes the row
as a temporal value, its tuple field a child for each cell
([FN-6][functions], [TYPE-9][types]).

```hgl
export const fn audit_row(before: Money, after: Money) -> AuditRow<str, i64> =>
    AuditRow<str, i64>(cells: (changed_fields(before, after), after.currency, after.minor))
```

```hgl
test audit_rows_are_published_for_each_change {
    let opening = Money(currency: "GBP", minor: 150)
    let raised = Money(currency: "GBP", minor: 250)
    let moved = Money(currency: "EUR", minor: 250)
    assert eval audit_row(before: [opening, raised], after: [raised, moved]) == [
        AuditRow<str, i64>(cells: ("minor;", "GBP", 250)),
        AuditRow<str, i64>(cells: ("currency;", "EUR", 250)),
    ]
}
```

```hgl
test changed_fields_compares_each_field_by_name {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    let row = (changed_fields(before, after), after.currency, after.minor)
    assert audit_names(row) == "minor;"
    let other = Money(currency: "EUR", minor: 250)
    assert audit_names((changed_fields(before, other), other)) == "currency;minor;"
    assert changed_fields(before, before) == ""
    assert audit_columns(AuditPair(opening: before, closing: after)) == 4
}
```

`reading_change` compares the latest reading with one chosen by a
compile-time position. Its requirement states that the position is an
`i64`, which satisfies the membership required by `reading_at`
([GEN-7][generics], [GEN-13][generics]).

```hgl
const fn reading_at<const Position: i64>(values: list<f64, 2>) -> f64
    requires type(Position) in {i64} => values[Position]

/** Measure the change from a chosen reading to the latest one. */
const fn reading_change<Position>(values: list<f64, 2>) -> f64
    requires type(Position) == i64 => values[1] - reading_at<Position>(values)
```

The two negative positions in `from_end` make `N` a value parameter
([GEN-13a][generics]). Position `-2` selects the first of the two readings.

```hgl
const fn from_end<N>(values: list<f64, 2>) -> f64
    requires N in {-1, -2} => values[N]
```

In a graph, the name of a loop over a range of constant bounds is a constant
in each pass ([CTRL-16][control]). So `weighted` gives it to `reading_at` as
the position, and its `if` composes one branch for each entry.

```hgl
fn weighted(values: list<f64, 2>) -> list<f64, 2> =>
    [for i in 0..<2: if i == 0 { reading_at<i>(values) * 0.5 } else { reading_at<i>(values) }]
```

The `reading` helper uses one module constant for the conversion policy
in both the requirement and the call ([GEN-16][generics]).

```hgl
const STRICT: InvalidPolicy = .fail
const fn reading<T>(value: T) -> f64 requires convert{invalid: STRICT}(T) -> f64 =>
    convert<f64>{invalid: STRICT}(value)
```

An amount can carry its currency in its type, as a `const` argument that
is a `str` ([GEN-13][generics]). `Amount<"GBP">` and `Amount<"EUR">` are
two types, so a function that takes one currency cannot be given the other,
and the type's text shows the argument ([TYPE-18][types],
[FMT-5][core-formatting]):

```hgl
export struct Amount<const Currency: str> {
    minor: i64
}
```

`add_amounts` reads its currency from its arguments and returns the same
one ([GEN-2][generics]):

```hgl
export const fn add_amounts<const Currency: str>(
    a: Amount<Currency>,
    b: Amount<Currency>,
) -> Amount<Currency> => Amount<Currency>(minor: a.minor + b.minor)
```

```hgl
test amounts_carry_their_currency {
    let pounds = add_amounts(Amount<"GBP">(minor: 150), Amount<"GBP">(minor: 250))
    assert pounds.minor == 400
    assert convert<str>(type(pounds)) == "Amount<\"GBP\">"
    assert type(pounds) != type(Amount<"EUR">(minor: 400))
    # TYPE-18, TYPE-25.6. Inspect the key without constructing the set.
    let amounts = type({ var entries: set<Money with key {.minor, type, .currency}>
        entries })
    assert convert<str>(amounts) == "set<Money with key {type, .currency, .minor}>"
}
```

Adding pounds to euros is rejected when the program is checked:

```hgl
# expect-error(type, "type.mismatch")
const fn mixed_currencies() -> i64 => add_amounts(Amount<"GBP">(minor: 1), Amount<"EUR">(minor: 1)).minor
```

The `str` argument is written with Rust's escapes, not HGL's, for a
character such as U+0000 (hgl-compiler#1667), and `Amount` is used as an
ordinary value here: a node that publishes one is not written yet.

A `Quote` declares its own `==`: two quotes match on their price,
whichever venue sent them. A tuple, a list, a dictionary or a nullable
that holds quotes compares each one by that candidate, not field by
field ([OPS-2][core-scalar], [TYPE-14][types]).
The equality in `no_quote` fixes its result to `Quote?`, so the body
can return `null` ([GEN-7d][generics]).

```hgl
/** Two quotes match on their price, whichever venue sent them. */
impl const fn eq_(lhs: Quote, rhs: Quote) -> bool => lhs.price == rhs.price

const fn no_quote<Q>() -> Q requires Q == Quote? => null

test quotes_compare_by_their_own_equality_inside_values {
    let price = Money(currency: "GBP", minor: 150)
    let first = Quote(venue: "north", price: price)
    let second = Quote(venue: "south", price: price)
    let dearer = Quote(venue: "north", price: Money(currency: "GBP", minor: 151))
    assert (first, 1) == (second, 1)
    assert [first, dearer] == [second, dearer]
    assert ["best": first] != ["best": dearer]
    let held: Quote? = first
    assert held == second
    assert no_quote() == null
}
```

A lot is a quote and a quantity. `same_lot` wraps each quote in a tuple
with its quantity and compares the tuples. Which `==` the quote part
takes is selected in the instance, where `T` is `Quote`, so two lots
match on price and quantity ([GEN-7][generics], [GEN-16][generics],
[OPS-2][core-scalar]).

`same_fill` compares the tuples directly. A fill can have a whole or
fractional quantity. The compiler checks the comparison for both
`i64` and `f64` at the declaration ([GEN-7][generics]).

```hgl
/** Whether two values of any type that has `==` are equal. */
const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b

/** Whether two lots match: an equal quote and the same quantity. */
const fn same_lot<T>(a: T, b: T, held: i64, wanted: i64) -> bool =>
    same((a, held), (b, wanted))

/** Compare fills in whole or fractional units. */
const fn same_fill<T>(a: Quote, b: Quote, held: T, wanted: T) -> bool
    requires T in {i64, f64} => (a, held) == (b, wanted)

test wrapped_lots_compare_by_quote_and_quantity {
    let price = Money(currency: "GBP", minor: 150)
    let first = Quote(venue: "north", price: price)
    let second = Quote(venue: "south", price: price)
    let dearer = Quote(venue: "north", price: Money(currency: "GBP", minor: 151))
    assert same_lot(first, second, 10, 10)
    assert !same_lot(first, second, 10, 20)
    assert !same_lot(first, dearer, 10, 10)
    assert same_fill(first, second, 10, 10)
    assert same_fill(first, second, 0.5, 0.5)
    assert !same_fill(first, second, 0.5, 0.25)
    assert !same_fill(first, dearer, 0.5, 0.5)
}
```

For boxed values whose types differ at runtime, `any` keeps each value's
exact type and compares equal only when both the type and value match
([TYPE-8][types]). `any?` adds `null` without conflating it with a boxed
value ([TYPE-14][types]).

```hgl
/** Whether two boxed values match on both exact type and value. */
const fn same_tagged(a: any, b: any) -> bool => a == b

/** Whether an optional boxed tag is absent. */
const fn tag_missing(tag: any? = null) -> bool => tag == null

/** Require a tag on a trade selected for audit (CTRL-10, ERR-12). */
const fn audit_tag(selected: bool, tag: any) -> any => if selected { tag }

# EXPR-6, GEN-8, TYPE-14: two absent audit tags compare equal.
const fn no_tag<T>() -> T? => null
const OLD_ID: i64? = no_tag<i64>()
const NEW_LABEL: str? = no_tag<str>()
const OLD_TAG: any? = OLD_ID
const NEW_TAG: any? = NEW_LABEL

/** Include a tag change in the audit row only when the tags differ. */
const fn record_tag_change<const changed: bool>() -> bool => changed

test tagged_values_keep_their_exact_type_and_absence {
    assert same_tagged(1, 1)
    assert !same_tagged(1, 1.0)
    assert !same_tagged(1, true)
    assert !record_tag_change<(!(OLD_TAG == NEW_TAG))>()
    assert tag_missing()
    assert !tag_missing("desk")
    assert same_tagged(audit_tag(true, "desk"), "desk")
    assert raises("value.null") { audit_tag(false, "desk") }
}
```

`Trade` is an abstract struct that each kind of trade inherits from
([TYPE-3][types]). `size_of` and `larger_trade` take any type that is a
`Trade`, `requires T is Trade` ([GEN-3][generics]). `size_of` reads
`trade.quantity` directly through the type parameter `T`
([GEN-7][generics]), and `larger_trade`'s result is still a `T`, so the
larger spot trade has its `price`:

```hgl
/** What every trade has, whatever was traded. */
export abstract struct Trade {
    book: str
    quantity: i64
}

/** A trade settled now, at a price. */
export struct SpotTrade : Trade {
    price: Money
}

/** Trades booked for future settlement. */
export abstract struct DeferredTrade : Trade {}

/** A forward trade, with the months until settlement. */
export struct ForwardTrade : DeferredTrade {
    months: i64
}

/** The size of a trade of any kind. */
const fn size_of<T>(trade: T) -> i64 requires T is Trade =>
    if trade.quantity < 0 { -trade.quantity } else { trade.quantity }

/** The larger of two trades of one kind, as that kind. */
export const fn larger_trade<T>(a: T, b: T) -> T requires T is Trade =>
    if size_of(a) < size_of(b) { b } else { a }
```

```hgl
test the_larger_trade_keeps_its_own_type {
    let bought = SpotTrade(book: "rates", quantity: 10, price: Money(currency: "GBP", minor: 150))
    let sold = SpotTrade(book: "rates", quantity: -20, price: Money(currency: "GBP", minor: 250))
    assert larger_trade(bought, sold).price.minor == 250
    let near = ForwardTrade(book: "metals", quantity: 5, months: 1)
    let far = ForwardTrade(book: "metals", quantity: 3, months: 12)
    assert larger_trade(near, far).months == 1
}
```

`book_and_desk` asks `booking_desk` for the desk when the call gives none.
That default is part of the function, so a test's own candidate decides it
too ([TST-1][tests], [UNIT-8][units]). Outside this module's tests, the
desk is still `"general"`:

```hgl
/** A book and its desk: the one that takes its first trade, unless another is given. */
const fn book_and_desk(
    book: str, desk: str = booking_desk(FIRST_TRADE)
) -> tuple<str, str> => (book, desk)

# TST-1: the omitted `desk` is chosen among this test's candidates too.
test a_new_book_can_try_another_desk {
    impl const fn booking_desk(trade: SpotTrade) -> str => "spot"
    assert book_and_desk("rates") == ("rates", "spot")
    assert book_and_desk("metals", "forwards") == ("metals", "forwards")
}
```

`months_to_settle` tests the type itself, `if T is ForwardTrade`. Each
type it is given has one branch, and only that branch is checked
([CTRL-16][control]): a `SpotTrade` has no `months`, and its instance
reads none:

```hgl
/** The months until a trade of any kind settles. */
export const fn months_to_settle<T>(trade: T) -> i64 requires T is Trade {
    if T is ForwardTrade { return trade.months }
    return 0
}
```

```hgl
test a_forward_trade_alone_has_months {
    let spot = SpotTrade(book: "rates", quantity: 10, price: Money(currency: "GBP", minor: 150))
    assert months_to_settle(spot) == 0
    assert months_to_settle(ForwardTrade(book: "metals", quantity: 5, months: 6)) == 6
}
```

A default can test the type too. `settlement_label` leaves `later` to the
kind of trade, `T is DeferredTrade`, unless the call gives it
([GEN-13a][generics], [UNIT-8][units]):

```hgl
/** A trade's book, and whether the trade settles now or later. */
const fn settlement_label<T>(
    trade: T, later: bool = T is DeferredTrade
) -> str requires T is Trade =>
    if later { trade.book + " later" } else { trade.book + " now" }

test the_kind_of_a_trade_says_when_it_settles {
    let spot = SpotTrade(book: "rates", quantity: 10, price: Money(currency: "GBP", minor: 150))
    let forward = ForwardTrade(book: "metals", quantity: 5, months: 6)
    assert settlement_label(spot) == "rates now"
    assert settlement_label(forward) == "metals later"
    assert settlement_label(forward, false) == "metals now"
}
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
        transform<i64, i64>(neg_, 5), transform<i64, i64>(neg_, 2),
        transform<i64, i64>(neg_, 7), transform<i64, i64>(neg_, 1),
        transform<i64, i64>(neg_, 6), transform<i64, i64>(neg_, 4),
        transform<i64, i64>(neg_, 8), transform<i64, i64>(neg_, 3),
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
fn retain_check<T>(input: T) { when modified([]) { } }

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

A set of abstract quotes checks the concrete quote when it is inserted.
`SymbolQuote` can be a key. `PricedQuote` fails with `key.unstable`
because its price is an `f64`. The set's type also warns that a known
quote type can fail this check. [TYPE-1][types]

```hgl
/** The number of distinct quotes in a single-quote basket. */
const fn quote_count(quote: MarketQuote) -> i64 {
    let basket: set<MarketQuote> = {quote,}
    return len(basket)
}

test keys_check_the_concrete_quote {
    assert quote_count(SymbolQuote(symbol: "GBP")) == 1
    assert raises("key.unstable") {
        assert quote_count(PricedQuote(symbol: "GBP", price: 0.0)) == 1
    }
}
```

The size of a batch need not be written out. A value function of constants
computes it where the call is compiled, so `quiet` is a `list<f64, 4>`
([GEN-8][generics]):

```hgl
/** How many readings a batch holds for so many venues, two from each. */
const fn readings_for(venues: i64) -> i64 => venues * 2

const VENUES: i64 = 2

/** A batch of one size that repeats a quiet market's reading. */
const fn flat_batch<const N: i64>(reading: f64) -> list<f64, N> => [for i in 0..<N: reading]

test a_batch_size_is_computed_from_the_venues {
    let quiet: list<f64, 4> = flat_batch<readings_for(VENUES)>(2.5)
    assert mean(quiet) == 2.5
}
```

`report_label` picks its heading from a comparison of the same constant.
The first `>` closes the argument list, so the `<` after `VENUES` compares,
with or without spaces ([GEN-14][generics]). A greater-than comparison there
needs parentheses.

```hgl
/** Label a desk's report. `single` is settled as the program is compiled. */
const fn report_label<const single: bool>() -> str =>
    if single { "one page" } else { "page per venue" }

test a_report_is_labelled_by_its_venue_count {
    assert report_label<VENUES<3>() == "one page"
    assert [report_label<VENUES<2>(), "summary"] == ["page per venue", "summary"]
}
```

A fill side can expose `is_buy` through a program-defined member
candidate. Dot syntax and the constant-name call select the same
candidate ([GEN-19][generics]).

```hgl
# GEN-19: a constant member name selects the program's candidate.
enum FillSide { buy, sell }

impl const fn getattr_(value: FillSide, const name: str) -> bool =>
    value == FillSide.buy && name == "is_buy"

test reads_a_fill_side_member {
    let side = FillSide.buy
    assert side.is_buy
    assert getattr_(side, "is_buy")
}
```

An audit report labels a change by the key the caller supplied.
The previous row fixes the type of its one cell. When `quantity_heading`
forwards the change, the key `quantity` selects the first candidate.
Passing the same number by position gives it key `0` and selects the
second candidate ([GEN-32][generics], [FN-19][functions]).

```hgl
operator audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str

impl const fn audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str
    requires "quantity" in arg_keys(Ts) => "Quantity"

impl const fn audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str
    requires 0 in arg_keys(Ts) => "Value"

const fn quantity_heading<...Us{1}>(previous: tuple<...Us>, change: ...{Us}) -> str
    requires "quantity" in arg_keys(Us) => audit_heading(previous, ...change)

test audit_headings_follow_the_update_key {
    assert quantity_heading((10,), quantity: 12) == "Quantity"
    assert audit_heading((10,), 12) == "Value"
}
```

A report labels integer quantities in lots and other quantities in units.
The default for `unit_label` looks up the type of `quantity` by name, so
the check can take it in either position ([GEN-17][generics], [GEN-6g][generics]).

```hgl
const quantity_key: str = "quantity"
const fn quantity_unit<T>(sample: T?) -> str => if T is i64 { "lots" } else { "units" }

operator unit_label<...Ps>{unit: str = quantity_unit<Ps[quantity_key]>(null)}(
    check: const fn(...{Ps}) -> bool,
) -> str
impl const fn unit_label<...Qs>{unit: str}(check: const fn(...{Qs}) -> bool) -> str => unit

const fn report_unit<...Us>(check: const fn(...{Us}) -> bool) -> str
    requires quantity_key in arg_keys(Us) => unit_label(check)

const fn whole_lots(symbol: str, quantity: i64) -> bool => quantity > 0
const fn measured_quantity(quantity: f64, symbol: str) -> bool => quantity > 0.0

test units_follow_the_quantity_input {
    assert report_unit(whole_lots) == "lots"
    assert report_unit(measured_quantity) == "units"
}
```

A count publishes its new value. A set of symbols publishes additions
and removals. The same field holds either change ([TYPE-16a][types]).

```hgl
struct Revision<T> { change: delta<T> }

test records_a_count_and_a_change_of_symbols {
    let count = Revision<i64>(change: 3)
    let symbols = Revision<set<str>>(change: delta<set<str>>(added: {"VOD.L",}, removed: {"BP.L",}))
    assert count.change == 3
    assert symbols.change.added == {"VOD.L",}
    assert symbols.change.removed == {"BP.L",}
}
```

### Checking a native signature

This two-file fixture checks a native signature. The declaration in
[spread.hgl](spread.hgl) requires the bid, ask, and last price to have the same type
([GEN-3][generics], [GEN-3c][generics]).

```hgl
export native const fn spread<T, U, V>(bid: T, ask: U, last: V) -> i64 requires T == U && U == V
```

The [provider part](spread_provider.hgl) renames the generic parameters and
reverses both the conjunct order and the operands of each equality
([NATIVE-2][natives], [GEN-8][generics]).

```hgl
native const fn spread<A, B, C>(bid: A, ask: B, last: C) -> i64 requires C == B && B == A {}
```

The project check covers both files. Removing the part's `requires`
gives `native.signature`. The empty braces mark the provider part.
The fixture supplies no C++ body or call to `spread`.

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   rejection   ./generic_stats.hgl const fn mixed_currencies
...
passed   executable  examples.generic_stats::money_uses_its_own_operator_candidates
...
```

`hgl check` leaves `mixed_currencies` out of the program and checks its
case as `hgl test` does ([TST-13][tests]): the error its annotation
expects is counted and the program is accepted. Run this from the example
directory. Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check`
finds the source without a directory argument. Both `source` and `tests`
name directories inside the project, including when reached through a link.
To check the file directly, run `hgl check generic_stats.hgl`. This project
uses only core and needs no lock file.

```console
$ hgl check
checked 3 files in 2 modules: no errors, 1 warning
rejection cases: 1 passed, 0 failed; 1 error expected
modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run
```

To try adding a library, work in a copy of this example. The first
command adds std to `hgl.toml` and writes `hgl.lock`. Run the second after
a new release to raise the requirement to the newest version your
compiler supports. These commands need repository access and their
output depends on the available tags, so they are shown only.

```console no-run
$ hgl add std
$ hgl update std
```

An `eval` application returning `atomic<Summary<Money>>` is left out:
`hgl run` currently fails reading an `atomic` struct's output
(hgl-compiler#1346).

A generic default that takes the zero of each type, chosen by its result,
is left out: `hgl check` accepts one, and no target writes a call that
takes it yet ([hgl-compiler#4747](https://github.com/hhenson/hgl-compiler/issues/4747)).

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[natives]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[meshes]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[core-numeric]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[core-scalar]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[core-formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
