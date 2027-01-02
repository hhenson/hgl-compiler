# Generic statistics

One running summary written once and used for `i64`, `f64` and a user's
own `Money` struct, and what else a desk does with `Money`: audit rows of
its changes, and quotes and trades that carry a price.

## Problem

A desk tracks the same running summary (count, total and largest value
seen so far) over several streams: integer fills, floating-point
readings, and monetary amounts held in minor units of a currency.
Writing a separate accumulator for each type duplicates the logic.
`Money` supplies `+` and `<=>`. Core derives `<` from `<=>`, so the same
node can summarize any type that supports addition and ordering.

The desk also keeps an audit trail of its amounts, which asks which fields
changed. And it compares quotes by price, and trades of one kind by size.

## Features

- A user struct, `Money` ([TYPE-3][types]), and value candidates of
  core's `+` (`add_`) and `<=>` (`compare_`) operators for it
  ([GEN-4][generics], [GEN-5][generics]).
- A source identity comparison supplies a Boolean generic argument from
  a named constant and an inline constructor ([GEN-8][generics]).
- Struct types that take a whole `Quote`, or a value whose type is another
  parameter, as an argument ([GEN-2][generics], [GEN-8][generics]).
- A generic value function, `larger<T>`, with a named operator
  requirement `requires lt_(T, T) -> bool` ([FN-1][functions],
  [GEN-3][generics], [GEN-7][generics], [GEN-16][generics]).
- A generic struct, `Summary<T>` ([TYPE-3][types], [GEN-1][generics],
  [GEN-2][generics]).
- A generic node, `summary<T>`, taking and returning an `atomic<...>`
  connection ([TYPE-9][types]), keeping nullable `state`
  ([FN-2][functions], [TYPE-14][types], [ERR-12][errors],
  [TIME-3][temporal], [TIME-5][temporal], [TIME-6][temporal]), and
  requiring the `add_` its body uses ([GEN-16][generics]), and leaving
  the `lt_` that `larger` requires to each call ([GEN-7][generics]).
- `absorb(total, entry)` updates a total in place. The operator marks `total`
  `var`, so each candidate does, and `total_of` requires `absorb(var T, T)`
  ([FN-15][functions], [GEN-16g][generics]).
- `advance(count)` increments a mutable integer. In `(count, advance(count))`,
  the first entry keeps the old count. For a connection, only
  the plain candidate can lift, so each tick gives zero ([GEN-5b][generics],
  [FN-15][functions]). Its candidates take `count` as different types, so the
  operator declares `T` for it. A candidate that writes another type than its
  operator is rejected where it is declared ([GEN-6][generics]).
- A generic struct whose `const` argument is a `str`, `Amount<"GBP">`,
  that the compiler tells apart from `Amount<"EUR">`
  ([TYPE-3][types], [GEN-8][generics], [GEN-13][generics],
  [TYPE-18][types], [FMT-5][core-formatting]).
- Explicit generic arguments on a call, `summary<Money>(...)`, and a list of
  constants given as a setting in the call's braces, `opening_batch{X: [...]}()`
  ([GEN-8][generics]). An operator whose candidate only a written type
  chooses, `smallest_note<Amount<"GBP">>()` ([GEN-6][generics]).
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
- A struct that selects one column from a type pack by a generic value,
  `AuditColumn<const at: i64, ...Ts>`, published as a temporal struct
  ([GEN-10][generics], [GEN-17][generics], [TYPE-9][types]).
- A carried fill count written before a pack of later counts that is given
  on, `total_fills(carried, ...counts)`, which adds up however many there
  are. An `each` over the caller's own pack states what the called function
  requires ([GEN-7][generics], [FN-19][functions]).
- An operator whose type pack only its result names, `opening_rows`. Its
  candidate's result gives the cells of an audit row their types
  ([GEN-6][generics], [GEN-31][generics]).
- An operator, `checked_rows`, whose rows have the order of the inputs of the
  first check it is given, in whatever order the call names the cells
  ([FN-8][functions], [GEN-17][generics]).
- A function written in place, `fn(minor) => minor + fee`, that captures a
  fee and is given to a value function ([FN-14][functions],
  [FN-17][functions]).
- An operator given as a function with the types of its pack written,
  `complete<str, i64>`, to check the cells of an audit row
  ([FN-17][functions], [GEN-8][generics], [GEN-10][generics]).
- A generic function over every struct that inherits from an abstract one,
  `larger_trade<T>` with `requires T is Trade` ([GEN-3][generics],
  [GEN-7][generics]), and one with a branch for one kind,
  `if T is ForwardTrade` ([CTRL-16][control]).
- A parameter whose default tests the type of another argument,
  `later: bool = T is DeferredTrade` ([GEN-13a][generics], [UNIT-8][units]).
- An operator, `booking_desk`, that sends a `ForwardTrade` to the forwards
  desk because `DeferredTrade` is its nearer parent. The same choice holds
  for `batch_desk({trade,})` when both candidates take sets ([GEN-41][generics]).
- A generic struct, `TradeSet`, whose type argument is inferred as `Trade`
  from a trade that settles in the graph instance. Its hedge is a spot or a
  forward trade, one in each branch of an `if` ([GEN-1c][generics],
  [GEN-7][generics], [CTRL-10][control]). In `marked_hedge_size` the hedge is
  a `MarkedTrade<i64>` beside an opening `MarkedTrade<f64>`, though a block
  builds it and another works out its quantity ([GEN-2e][generics],
  [CTRL-10][control]).
- An ask worked out with `+` from a whole price beside a live fractional bid,
  `stepped_spread`. The bid settles in the graph instance and makes the ask
  an `f64` ([GEN-2][generics], [EXPR-5][expressions]).
- An operator, `reference_queue`, that uses a written type argument to
  send a missing text reference to the general queue ([GEN-1c][generics],
  [GEN-5][generics], [TYPE-14][types]).
- A test that tries another desk by declaring its own `booking_desk`
  candidate, while the argument a call leaves out keeps the module's desk
  ([TST-1][tests], [TST-26][tests], [UNIT-8][units]).
- A struct with its own `compare_`, `Quote`, compared by it inside a tuple, a
  list, a dictionary and a nullable ([OPS-2][core-scalar],
  [GEN-4][generics], [TYPE-14][types]), and inside a tuple that a
  generic function builds ([GEN-7][generics], [GEN-16][generics]).
- A struct, `ClosingPrice`, whose first generic argument has a default that
  compares the second by the program's own `compare_`
  ([GEN-2d][generics], [OPS-12][core-scalar]).
- A type pack beside an equality requirement, `same_tagged_lot<U, ...Tags>`
  with `requires eq_(U, U) -> bool`: tagged lots are compared without their
  tags ([GEN-10][generics], [GEN-16][generics]).
- An operator, `from_prices`, that takes a calculation and its prices by name,
  in any order ([FN-8][functions], [FN-17][functions]).
- A graph over a live `Offer`, an abstract struct with a nullable struct
  field. It tests which kind of offer it is given, and a node reads the
  quote, which can be withdrawn ([TIME-9a][temporal],
  [EXPR-34][expressions], [TYPE-14][types]).
- A `requires` that offers alternatives, `T in {i64} || lt_(T, T) -> bool`,
  and one of each cell of a row that is turned into text by `convert`
  ([GEN-7b][generics], [GEN-10][generics], [GEN-16][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

`generic_stats.hgl` is the module `examples.generic_stats`. It declares
`Money`, which `amount_audit.hgl` and `priced_trades.hgl` import.

`SourceId` identifies data sources by label. Its `compare_{ordered: false}` supplies equality and inequality. A generic call that requires `lt_`, such as `larger`, cannot take `SourceId`. `Feed` tells a venue's primary line from its backup. Its `compare_` makes the two equal, so a source written as a tuple matches on either feed ([OPS-2][core-scalar]).

### The running summary

`Money` is a nominal struct with public fields ([TYPE-3][types]):

```hgl
export struct Money {
    currency: str
    minor: i64
}
```

Core's `+` and `<=>` bind the nominal operators `add_` and `compare_`, in scope
from the prelude. An `impl const fn` declares a value candidate for a
named operator ([GEN-4][generics]); here each candidate takes two
`Money` values:

```hgl
impl const fn add_(lhs: Money, rhs: Money) -> Money =>
    Money(currency: lhs.currency, minor: lhs.minor + rhs.minor)
```

```hgl
impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult {
    if lhs.currency != rhs.currency { return .unordered }
    return lhs.minor <=> rhs.minor
}
```

Core derives `<` and `==` from `compare_` ([OPS-12][core-scalar]).
Amounts in one currency compare by minor units. Amounts in different
currencies are unordered and unequal.

`larger` is a generic value function ([FN-1][functions],
[GEN-1][generics]). A generic body is checked once at its declaration
under its stated `requires`, not re-checked per call
([GEN-7][generics]). Writing `requires lt_(T, T) -> bool` asks for a
value candidate of `lt_` taking two `T` and returning `bool`
([GEN-3][generics], [GEN-16][generics]), which authorizes `a < b` in the
body; each concrete instance then selects its own candidate
([GEN-5][generics]):

```hgl
export const fn larger<T>(a: T, b: T) -> T
    requires lt_(T, T) -> bool
    => if a < b { b } else { a }
```

A desk can start a new batch from a sample amount or a pair of amounts.
For a pair, the list pattern gives `P` as `Money`, so the new batch holds
individual amounts (proposed [GEN-34][generics]).

```hgl
const fn pending_for<A, P>(sample: A) -> list<P>
    requires A in {P, list<P, 2>}
    => []

const fn pending_amounts(pair: list<Money, 2>) -> list<Money> {
    let pending = pending_for(pair)
    return pending
}
```

A desk can also start a money-only batch from a single sample. The candidate
infers the element type from the sample, and the operator checks that it
is `Money` ([GEN-3][generics], [GEN-5][generics]).

```hgl
operator empty_amounts<U, T>(sample: U) -> list<T>
    requires T == Money

impl const fn empty_amounts<U, T>(sample: U) -> list<T>
    requires T == U
    => []

const fn new_amount_batch(sample: Money) -> list<Money> {
    let batch = empty_amounts(sample)
    return batch
}
```

An audit batch opens with a row for the first amount. Only the operator's
result names the types of the cells after the label, `...Cells`, so the
candidate's result gives them, and the operator's equality checks them
([GEN-3][generics], [GEN-6][generics], proposed [GEN-31][generics]).

```hgl
operator opening_rows<...Cells>(amount: Money) -> list<tuple<str, ...Cells>>
    requires tuple<...Cells> == tuple<str, i64>

impl const fn opening_rows(amount: Money) -> list<tuple<str, str, i64>> =>
    [("opening", amount.currency, amount.minor)]

const fn audit_batch(amount: Money) -> list<tuple<str, str, i64>> {
    let rows = opening_rows(amount)
    return rows
}
```

A batch can also take its cells from a check of its rows, given as a function.
`checked_rows` names each cell as its first check names the input, and its rows
have the order of those inputs ([FN-8][functions], [GEN-17][generics]). The
other check takes the same cells, and its own names for them do not count.
`starts_empty` knows only that the first takes a `label` first. It writes the
amount before the label, and `no_rows_yet` still takes the rows, whose first
cell has to be a `str`.

```hgl
operator checked_rows<...Cells>(
    check: const fn(...{Cells}) -> bool,
    other: const fn(...{Cells}) -> bool,
    cells: ...{Cells},
) -> list<tuple<...Cells>>

impl const fn checked_rows<...Cells>(
    check: const fn(...{Cells}) -> bool,
    other: const fn(...{Cells}) -> bool,
    cells: ...{Cells},
) -> list<tuple<...Cells>> => []

const fn no_rows_yet<...Rest>(labelled: list<tuple<str, ...Rest>>) -> bool => len(labelled) == 0

const fn starts_empty<...Us{1}>(
    check: const fn(label: str, ...{Us}) -> bool,
    other: const fn(x: str, ...{Us}) -> bool,
    rest: tuple<...Us>,
) -> bool {
    let rows = checked_rows(check, other, amount: rest[0], label: "opening")
    return no_rows_yet(rows)
}

const fn has_amount(label: str, amount: i64) -> bool => amount != 0
const fn has_text(x: str, minor: i64) -> bool => x != ""

test a_checked_batch_keeps_the_label_first {
    assert starts_empty(has_amount, has_text, (150,))
}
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
export fn summary<T>(value: atomic<T>) -> atomic<Summary<T>>
    requires add_(T, T) -> T
{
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

For an empty batch, the type of the total selects the default for
`initial` ([GEN-2d][generics], [GEN-5][generics]). This desk reports money in pounds.

```hgl
# GEN-2d, GEN-5. The total starts at the zero of its own type.
operator starting_total<T>() -> T
impl const fn starting_total() -> i64 => 0
impl const fn starting_total() -> Money => Money(currency: "GBP", minor: 0)
const fn empty_total<T, const initial: T = starting_total()>() -> T => initial

test totals_start_at_zero {
    assert empty_total<i64>() == 0
    assert empty_total<Money>() == Money(currency: "GBP", minor: 0)
}
```

A default can also select an operator by its input. In
`const on: bool = true || probe(nothing<T>())`, suppose `nothing<T>()`
returns `T?` and `probe` accepts only `i64?`. Omitting `on` works for
`i64` and rejects for `str`, even though `true` skips the call
([UNIT-8][units], [GEN-8d][generics], [EXPR-6][expressions]).

Value tests check `Money`'s operator candidates and `larger` directly
([TST-3][tests]):

```hgl
test money_uses_its_own_operator_candidates {
    let small = Money(currency: "GBP", minor: 150)
    let large = Money(currency: "GBP", minor: 250)
    assert small + large == Money(currency: "GBP", minor: 400)
    assert small + ({currency: "GBP", minor: 100}) == large
    assert small < large
    assert small != Money(currency: "EUR", minor: 150)
    assert (small<large, large.minor>(small.minor)) == (true, true)
    assert larger(small, large) == large
}
```

The `Money` candidate gives the brace literal its fields ([TYPE-5][types]).
The last pair of comparisons checks the ordering in both directions.
Since `small` is a local value, `<` compares and the comma separates the
two results ([GEN-14][generics]).

The change between two prices uses a candidate for a pair. The call
writes `f64` and the list supplies `N = 2` ([GEN-2][generics], [GEN-8][generics]).

```hgl
operator price_change<T, const N: i64>(prices: list<T, N>) -> T
impl const fn price_change(prices: list<f64, 2>) -> f64 => prices[1] - prices[0]
```

`assert eval` runs `summary` over dense traces, with `_` marking a
silent cycle ([TST-5][tests], [TST-6][tests]). For `i64` and `f64`,
`atomic<T>` normalizes to `T` and `T` is inferred from the trace
([TYPE-9][types], [GEN-2][generics]). A whole reading also seeds a
nullable summary delta ([GEN-2][generics], [TYPE-16][types]).

```hgl
test summary_runs_for_numbers {
    # GEN-2e, TYPE-16: seed a nullable summary with one whole reading.
    let first: delta<atomic<Summary<f64>?>> = Summary(count: 1, total: 2, largest: 2)
    assert first.value != null
    assert price_change<f64>([1.5, 2.5]) == 1.0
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
`compare_` candidates. In `is_one_pound`, the comparison takes the field names
from the `Money` held by the atomic input ([FN-12][functions], [TYPE-5][types]).

The last `eval` starts a new summary with the largest amount from a
two-payment summary. In the trace cell, `Summary<atomic<Money>>`
takes ordinary `Money` values ([TYPE-9][types], [TST-5][tests]).

```hgl
fn is_one_pound(value: atomic<Money>) -> bool => value == ({currency: "GBP", minor: 100})

test summary_runs_for_money {
    let a = Money(currency: "GBP", minor: 150)
    let b = Money(currency: "GBP", minor: 100)
    let c = Money(currency: "GBP", minor: 250)
    assert eval is_one_pound(value: [a, b, c]) == [false, true, false]
    assert eval summary<Money>(value: [a, b, c]) == [
        Summary(count: 1, total: Money(currency: "GBP", minor: 150), largest: a),
        Summary(count: 2, total: Money(currency: "GBP", minor: 250), largest: a),
        Summary(count: 3, total: Money(currency: "GBP", minor: 500), largest: c),
    ]
    # TYPE-9, TST-5. Start a new summary with the largest previous amount.
    assert eval summary<Money>(value: [Summary<atomic<Money>>(count: 2, total: c, largest: a).largest])
        == [Summary(count: 1, total: a, largest: a)]
}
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

A fixed booking fee can supply the entire amount as a constant argument.
The currency must match the one in the signature ([GEN-8][generics]).

```hgl
const fn fee_minor_units<const Fee: Amount<"GBP">>() -> i64 => Fee.minor
const fn booking_fee() -> i64 => fee_minor_units<Amount<"GBP">(minor: 25)>()
```

An opening batch holds exactly one amount, and is a constant too. A call
gives it by a constant's name, or writes the list as a setting in braces
after the function's name ([GEN-8][generics], [TYPE-10][types]).

```hgl
const OPENING: list<Money> = [Money(currency: "GBP", minor: 100)]
const fn opening_batch<const X: list<Money, 1>>() -> list<Money, 1> => X

test opening_batch_keeps_the_amount {
    assert opening_batch<OPENING>()[0].minor == 100
    assert opening_batch{X: [Money(currency: "GBP", minor: 250)]}()[0].minor == 250
}
```

A fee that is known only when the amount is booked is captured instead.
`adjusted` takes the adjustment as a function, and `with_fee` writes it in
place ([FN-14][functions], [FN-17][functions]).

```hgl
# FN-14, FN-17. The adjustment is written in place and captures the fee.
const fn adjusted(amount: Money, adjust: const fn(i64) -> i64) -> Money =>
    Money(currency: amount.currency, minor: adjust(amount.minor))

const fn with_fee(amount: Money, fee: i64) -> Money => adjusted(amount, fn(minor) => minor + fee)
```

The sterling report reads minor units from either a `Money` value or an
`Amount<"GBP">`. The requirement excludes a type that differs from both.
Each remaining type has a `minor` field ([GEN-7b][generics], [GEN-19][generics]).
For a `Money` value, check its currency before including it in the report.

```hgl
const fn minor_units<T>(amount: T) -> i64
    requires !(T != Money && T != Amount<"GBP">)
    => amount.minor
```

The type's text writes the currency as a string literal, with the escapes
that `{:?}` gives ([TYPE-18][types], [FMT-5][core-formatting]). A feed's
code padded with U+0000 is a different argument, so it gives a distinct `Amount`
type, and the text shows the padding: `Amount<"GBP\u{0}">`.

```hgl
# GEN-8c, GEN-13. A computed currency gives the same type as its literal.
const fn base_currency() -> str => "GBP"
const fn in_base_units(amount: Amount<base_currency()>) -> i64 => amount.minor

test amounts_carry_their_currency {
    let pounds = add_amounts(Amount<"GBP">(minor: 150), Amount<"GBP">(minor: 250))
    assert in_base_units(pounds) == 400
    assert pounds.minor == 400
    assert minor_units(pounds) == 400
    assert minor_units(Money(currency: "GBP", minor: 150)) == 150
    assert convert<str>(type(pounds)) == "Amount<\"GBP\">"
    assert type(pounds) != type(Amount<"EUR">(minor: 400))
    # TYPE-18, FMT-5. A feed can pad its code; the type's text shows the padding.
    let padded = Amount<"GBP\u{0}">(minor: 400)
    assert convert<str>(type(padded)) == "Amount<\"GBP\\u{0}\">"
    assert type(pounds) != type(padded)
    # TYPE-18, TYPE-25.6. Inspect the key without constructing the set.
    let amounts = type({
        var entries: set<Money with key {.minor, type, .currency}>
        entries
    })
    assert convert<str>(amounts) == "set<Money with key {type, .currency, .minor}>"
}
```

The smallest note of a currency is chosen by a type alone. No parameter and no
result of `smallest_note` names `Held`, so the call writes it, and each
candidate declares it by the same name ([GEN-6][generics], [GEN-8][generics]).
In `left_in_coins` each instance chooses for its own currency
([GEN-7][generics]).

```hgl
# GEN-6, GEN-8d. No parameter and no result names Held, so a candidate takes it
# by that name, and the call says which amounts the desk holds.
operator smallest_note<Held>() -> i64

impl const fn smallest_note<Held>() -> i64
    requires Held == Amount<"GBP">
    => 500

impl const fn smallest_note<Held>() -> i64
    requires Held == Amount<"USD">
    => 100

/** The minor units left over once an amount is paid out in notes. */
const fn left_in_coins<Held>(amount: Held) -> i64
    requires Held in {Amount<"GBP">, Amount<"USD">}
    => amount.minor % smallest_note<Held>()

test notes_follow_the_currency {
    assert smallest_note<Amount<base_currency()>>() == 500
    assert left_in_coins(Amount<"GBP">(minor: 1230)) == 230
    assert left_in_coins(Amount<"USD">(minor: 1230)) == 30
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

### Auditing an amount

This part is in `amount_audit.hgl`.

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

A change to one fee marks the whole field. The value comparison reads
the list held by the atomic field ([TYPE-12][types], [GEN-16][generics]).

```hgl
# GEN-10, TYPE-12. Audit the whole list of fees as one field.
struct Fees { amounts: atomic<list<i64>> }

test audit_fees {
    let before = Fees(amounts: [10, 20])
    let after = Fees(amounts: [10, 25])
    assert changed_fields(before, after) == "amounts;"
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

The constant-name read of `amount_field_changed` can also select an
endpoint in a temporal hook. `observed_minor` fits the name to `"minor"` on
`Money`. The hook publishes that amount once the selected field is valid ([GEN-19][generics]).

```hgl
fn observed_field<S, const name: str>(sample: S) -> i64
    requires S in struct
{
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

`AuditColumn` combines a generic value with a type pack and indexes the
pack by that value, `Ts[at]` ([GEN-10][generics], [GEN-17][generics]).
`audit_minor_column` publishes `AuditColumn<1, str, i64>` as a temporal
struct ([TYPE-9][types]):

```hgl
/** One column of an audit row, chosen by its position in the type pack. */
export struct AuditColumn<const at: i64, ...Ts> { value: Ts[at] }

/** Publish the selected audit column as a temporal struct. */
export fn audit_minor_column(minor: i64) -> AuditColumn<1, str, i64> {
    when { return AuditColumn<1, str, i64>(value: minor) }
}
```

```hgl
test an_indexed_audit_column_publishes_its_selected_type {
    let first = AuditColumn<1, str, i64>(value: 150)
    let second = AuditColumn<1, str, i64>(value: 250)
    assert eval audit_minor_column(minor: [150, 250]) == [first, second]
}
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
    assert first_cell_filled(("minor;", 250, true))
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

The bound `{1:*}` guarantees at least one cell after the changed field
names. `Ts[FIRST_CELL]` selects its type, so only that cell needs a
`cell_filled` candidate. In `("minor;", 250, true)`, the amount passes
the check and the trailing approval flag can be a `bool`
([GEN-16][generics], [GEN-17b][generics]).

```hgl
/** Whether one cell of an audit row holds a value. */
operator cell_filled<T>(cell: T) -> bool

impl const fn cell_filled(cell: str) -> bool => cell != ""
impl const fn cell_filled(cell: i64) -> bool => cell != 0

# GEN-16, GEN-17b: position zero in Ts follows the changed field names.
const FIRST_CELL: i64 = 0

/** Whether the first cell after the changed field names holds a value. */
export const fn first_cell_filled<...Ts{1:*}>(row: tuple<str, ...Ts>) -> bool
    requires cell_filled(Ts[FIRST_CELL]) -> bool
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

`cells_for` checks the columns against a decoder without calling it.
The equality in `money_cells` proves that the decoder takes the two cell
types in order. A bound of two alone gives only the count
([GEN-7a][generics], [GEN-10][generics]).

```hgl
# GEN-7a, GEN-10, FN-17. Check the column types before storing a row.
const fn cells_for<R, ...Ts>(cells: tuple<...Ts>, decode: const fn(...{Ts}) -> R) -> tuple<...Ts> =>
    cells

const fn decode_money(currency: str, minor: i64) -> Money =>
    Money(currency: currency, minor: minor)

const fn money_cells<...Us>(cells: tuple<...Us>) -> tuple<...Us>
    requires tuple<...Us> == tuple<str, i64>
    => cells_for(cells, decode_money)

test the_decoder_takes_the_stored_columns {
    assert money_cells(("GBP", 250)) == ("GBP", 250)
}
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

A check can also return warnings alongside the amount. The callback type
gives each empty list its element type, `str`. Both returns keep the
amount in the second position ([FN-17][functions], [GEN-10][generics]).

```hgl
const fn check_cells<...Ts, ...Us>(
    cells: tuple<...Ts>,
    check: const fn(tuple<...Ts>) -> tuple<list<str>, ...Us>,
) -> tuple<list<str>, ...Us> => check(cells)

test missing_currency_keeps_the_amount {
    let checked = check_cells(("", 250), fn(row) {
        if row[0] == "" {
            return if row[1] == 0 { ([], 0) } else { (["missing currency"], row[1]) }
        }
        return ([], row[1])
    })
    assert checked[0] == ["missing currency"]
    assert checked[1] == 250
}
```

`went_up` offers two ways to meet its `requires`. Each of them makes the
`<` in its body known: the list names a type that has it, and the other
side asks for it ([GEN-7b][generics]). `cells_text` offers two for each
cell. The candidate of `convert` that takes a tuple asks a `convert` of
every cell, and both ways give one ([GEN-10][generics],
[GEN-16][generics]):

```hgl
/** Whether a cell went up: a count, or a value of any type that has `<`. */
const fn went_up<T>(before: T, after: T) -> bool
    requires T in {i64} || lt_(T, T) -> bool
    => before < after

/** The cells of an audit row as one text. */
const fn cells_text<...Ts{2:*}>(cells: tuple<...Ts>) -> str
    requires each T in types(Ts) { T in {str} || convert(T) -> str }
    => convert<str>(cells)

test a_change_is_told_as_text {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    assert went_up(before.minor, after.minor) && went_up(before, after)
    assert !went_up(2.5, 1.5)
    assert cells_text(audit_cells(audit_row(before, after).cells)) == "(\"GBP\", 250)"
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

### Quotes and trades with a price

This part is in `priced_trades.hgl`.

A missing text reference still has type `str?` when the call writes
`str`. The candidate for numbered references takes `i64?` and is excluded.

```hgl
operator reference_queue<T>(reference: T?) -> str
impl const fn reference_queue<T>(reference: T?) -> str => "general"
impl const fn reference_queue(reference: i64?) -> str => "numbered"

# GEN-1c, GEN-5, TYPE-14: a missing text reference still belongs to the text type.
test a_missing_text_reference_goes_to_the_general_queue {
    assert reference_queue<str>(null) == "general"
}
```

A feed can quote a bid without reporting sizes. The outer `?` lets the
feed omit the field. The inner `?` lets it publish `null` when sizes are
unknown. That publication makes the field valid ([TYPE-5][types]).

```hgl
struct Depth<T> {
    bid: T
    sizes: atomic<list<i64>?>?
}

fn reported(depth: Depth<f64>) -> bool { when modified(depth) { return valid(depth.sizes) } }
fn price_only(bid: f64) -> bool => reported(Depth<f64>(bid: bid))

fn with_sizes(bid: f64, sizes: atomic<list<i64>?>) -> bool =>
    reported(Depth<f64>(bid: bid, sizes: sizes))

test a_feed_can_report_unknown_sizes {
    assert eval price_only([1.0]) == [false]
    assert eval with_sizes(bid: [1.0, 2.0, 3.0], sizes: [_, null, [10]]) == [false, true, true]
}
```

A node can withdraw the sizes again. A `null` assigned to the field leaves it
out, so it has no value while the feed is stale. Once the feed is live again,
the node publishes the list it still holds, though no new one has arrived
([TIME-7][temporal]):

```hgl
/** The latest bid, with the sizes withdrawn while their feed is stale. */
fn live_depth(bid: f64, sizes: list<i64>, stale: bool) -> Depth<f64> {
    inject out
    when {
        out.bid = bid
        if stale { out.sizes = null } else { out.sizes = sizes }
    }
}

fn sizes_shown(bid: f64, sizes: list<i64>, stale: bool) -> bool => reported(live_depth(bid, sizes, stale))

test a_stale_feed_withdraws_its_sizes {
    assert eval sizes_shown(
        bid: [1.0, 2.0, 3.0],
        sizes: [[10], _, _],
        stale: [false, true, false],
    ) == [true, false, true]
}
```

Without the outer `?`, the feed must supply the levels field. The first
bid arrives before any levels. The second arrives with a valid report of
unknown levels and the third with a list ([TYPE-5][types], [TYPE-9][types],
[TYPE-14][types]).

```hgl
struct MarketDepth<T> {
    bid: T
    levels: atomic<list<i64>?>
}

fn levels_seen(d: MarketDepth<f64>) -> bool { when modified(d) { return valid(d.levels) } }

fn live_levels(bid: f64, levels: atomic<list<i64>?>) -> bool =>
    levels_seen(MarketDepth<f64>(bid: bid, levels: levels))

test a_null_report_is_valid {
    assert eval live_levels(bid: [1.0, 2.0, 3.0], levels: [_, null, [1]]) == [false, true, true]
}
```

A feed that always reports every bid can send an empty list to clear the
book. Each update replaces all levels ([TYPE-9][types], [TYPE-16][types]).
The two opening bids also tell `opening_depth` the fixed length of its
input when the graph wires the list as one constant ([TYPE-10][types]).

```hgl
struct Bids<T> { levels: atomic<list<T>> }

fn bid_levels(bids: Bids<i64>) -> atomic<list<i64>> {
    when modified(bids.levels) { return delta_value(bids.levels) }
}

fn opening_depth<const N: i64>(levels: atomic<list<i64, N>>) -> i64 {
    when valid(levels) { return N }
}

fn opening_book() -> i64 => opening_depth([102, 101])

test an_empty_book_replaces_all_bids {
    assert eval opening_book() == [2]
    let full = Bids<i64>(levels: [102, 101])
    let empty = Bids<i64>(levels: [])
    assert eval bid_levels([full, empty]) == [[102, 101], []]
}
```

A `Quote` implements `<=>` by comparing prices, whichever venue sent
them. A tuple, a list, a dictionary or a nullable that holds quotes
uses that comparison ([OPS-12][core-scalar], [OPS-14][core-scalar],
[TYPE-14][types]).
The equality in `no_quote` fixes its result to `Quote?`, so the body
can return `null` ([GEN-7d][generics]). `lots_between` takes a comparison of
two constants as a generic argument, which `Quote`'s `<=>` decides before the
program runs ([GEN-8c][generics]). The result type of `trade_at` compares two
lists, and each call completes it with the quote that it gives
([GEN-7][generics], [OPS-2][core-scalar]).

```hgl
/** Two quotes match on their price, whichever venue sent them. */
impl const fn compare_(lhs: Quote, rhs: Quote) -> CmpResult => lhs.price <=> rhs.price

const fn no_quote<Q>() -> Q
    requires Q == Quote?
    => null

/** The quotes that two venues open with. */
const NORTH_OPEN: Quote = Quote(venue: "north", price: Money(currency: "GBP", minor: 150))

const SOUTH_OPEN: Quote = Quote(venue: "south", price: Money(currency: "GBP", minor: 150))

/** Lots to trade between two venues: none where their prices agree. */
const fn lots_between<const agree: bool>(lots: i64) -> i64 => if agree { 0 } else { lots }

/** A trade whose type says whether its quote agrees with the south's. */
struct VenueTrade<const agrees: bool> { lots: i64 }

const fn venue_trade<const agrees: bool>(lots: i64) -> VenueTrade<agrees> => VenueTrade(lots: lots)

/** A trade at `opening`, whichever venue sent that quote. */
const fn trade_at<const opening: Quote>(lots: i64) -> VenueTrade<([opening] == [SOUTH_OPEN])> =>
    venue_trade<([opening] == [SOUTH_OPEN])>(lots)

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
    assert lots_between<(NORTH_OPEN == SOUTH_OPEN)>(10) == 0
    assert lots_between<((150 <=> 151) == .equivalent)>(10) == 10
    let agreed: VenueTrade<true> = trade_at<NORTH_OPEN>(10)
    assert agreed.lots == 10
}
```

A trade's type can hold the whole opening quote, so `opening_cost` reads the
price from the type and a trade stores only its lots ([GEN-8][generics],
[UNIT-13][units]). The type of a fee follows the type of the lots: the `2` in
`FeeTrade<f64, 2>` is `2.0` ([GEN-2][generics], [GEN-13a][generics],
[EXPR-5][expressions]).

```hgl
# GEN-8, UNIT-13: a whole quote is part of the trade's type.
/** A trade done at an opening quote, which its type holds. */
struct OpeningTrade<const opening: Quote> { lots: i64 }

/** What a trade at an opening quote costs, in minor units. */
const fn opening_cost<const opening: Quote>(trade: OpeningTrade<opening>) -> i64 =>
    opening.price.minor * trade.lots

# GEN-2, GEN-13a: the fee has the type that T is given.
/** Lots that carry a fee for each, in the number type of the lots. */
struct FeeTrade<T, const fee: T> { lots: T }

/** The fee due on fractional lots. */
const fn fee_due<const fee: f64>(trade: FeeTrade<f64, fee>) -> f64 => trade.lots * fee

test the_type_of_a_trade_fixes_its_quote_and_its_fee {
    let trade = OpeningTrade<NORTH_OPEN>(lots: 10)
    assert opening_cost(trade) == 1500
    assert fee_due(FeeTrade<f64, 2>(lots: 2.5)) == 5.0
}
```

The desk accepts the close of either session, so `Session` has a `compare_`
that finds any two sessions equivalent. The default of `Official` uses that
comparison on `Taken`, which is declared after it. The bare type
`ClosingPrice` is therefore `ClosingPrice<true, Session.night>`
([GEN-2d][generics], [OPS-12][core-scalar]):

```hgl
/** The session in which a closing price is taken. */
enum Session { day, night }

/** The desk accepts the close of either session for the other's. */
impl const fn compare_(lhs: Session, rhs: Session) -> CmpResult => .equivalent

/** A closing price, and whether it counts as the day's. */
struct ClosingPrice<const Official: bool = Taken == Session.day, const Taken: Session = Session.night> {
    price: Money
}

/** The price to report, in minor units: none for a close that does not count. */
const fn reported_minor<const Official: bool, const Taken: Session>(close: ClosingPrice<Official, Taken>) -> i64? =>
    if Official { close.price.minor } else { null }

/** The bare type is `ClosingPrice<true, Session.night>`. */
const fn nightly_minor(close: ClosingPrice) -> i64? => reported_minor<true, Session.night>(close)

test a_night_close_counts_as_the_days {
    let price = Money(currency: "GBP", minor: 150)
    assert nightly_minor(ClosingPrice<true, Session.night>(price: price)) == 150
    assert reported_minor(ClosingPrice<false, Session.night>(price: price)) == null
}
```

`from_prices` gives each named price to the input of the calculation with
that name ([FN-8][functions]). The gap between bid and ask keeps its sign
when the call writes the ask first.

```hgl
/** Apply a calculation to prices given by the names of its inputs. */
operator from_prices<...Ps>(
    calculate: const fn(...{Ps}) -> i64,
    prices: ...{Ps for calculate},
) -> i64

impl const fn from_prices<...Ps>(
    calculate: const fn(...{Ps}) -> i64,
    prices: ...{Ps for calculate},
) -> i64 => calculate(...prices)

const fn price_gap(bid: Money, ask: Money) -> i64 => ask.minor - bid.minor

test the_gap_keeps_its_sign_in_either_order {
    let bid = Money(currency: "GBP", minor: 150)
    let ask = Money(currency: "GBP", minor: 175)
    assert from_prices(price_gap, bid: bid, ask: ask) == 25
    assert from_prices(price_gap, ask: ask, bid: bid) == 25
}
```

Two firm offers in tuples also match across venues. The tuples compare
their `Offer` positions, and the held `FirmOffer` values compare their
optional quotes by `Quote`'s own equality ([OPS-2][core-scalar], [OPS-14][core-scalar]).

```hgl
abstract struct Offer { quote: Quote? }
struct FirmOffer : Offer {}

const fn matching_offers(a: Offer, b: Offer) -> bool => (a, 1) == (b, 1)

test offers_match_across_venues {
    let price = Money(currency: "GBP", minor: 150)
    let first = FirmOffer(quote: Quote(venue: "north", price: price))
    let second = FirmOffer(quote: Quote(venue: "south", price: price))
    assert matching_offers(first, second)
}
```

A live offer is a connection, and its quote ticks on its own. A graph that
takes any `Offer` keeps the struct it is given, so `tradable` tells a firm
offer from an indicative one as the graph is built ([TIME-9a][temporal],
[EXPR-34][expressions]). `offer_venue` reads the quote that both kinds
have. The empty delta of a `Quote?` withdraws the quote
([TYPE-16][types]), and the screen then shows a dash.

```hgl
struct IndicativeOffer : Offer {}

/** Whether an order can be sent against an offer: only a firm one takes it. */
fn tradable(offer: Offer) -> bool => offer is FirmOffer

/** The venue to show for a quote, or a dash once the quote is withdrawn. */
fn shown_venue(quote: Quote?) -> str {
    when modified(quote) {
        if quote == null { return "-" }
        if valid(quote.venue) { return quote.venue }
    }
}

/** The venue to show for an offer of either kind. */
fn offer_venue(offer: Offer) -> str => shown_venue(offer.quote)

fn firm_tradable(offer: FirmOffer) -> bool => tradable(offer)
fn indicative_tradable(offer: IndicativeOffer) -> bool => tradable(offer)
fn firm_venue(offer: FirmOffer) -> str => offer_venue(offer)

test a_live_offer_keeps_its_kind_and_its_quote {
    let quote = Quote(venue: "north", price: Money(currency: "GBP", minor: 150))
    let firm = FirmOffer(quote: quote)
    assert eval firm_tradable(offer: [firm]) == [true]
    assert eval indicative_tradable(offer: [IndicativeOffer(quote: quote)]) == [false]
    assert eval firm_venue(offer: [firm, delta<FirmOffer>(quote: delta<Quote?>())]) == ["north", "-"]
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
const fn same<U>(a: U, b: U) -> bool
    requires eq_(U, U) -> bool
    => a == b

/** Whether two lots match: an equal quote and the same quantity. */
const fn same_lot<T>(a: T, b: T, held: i64, wanted: i64) -> bool =>
    same((a, held), (b, wanted))

/** Compare fills in whole or fractional units. */
const fn same_fill<T>(a: Quote, b: Quote, held: T, wanted: T) -> bool
    requires T in {i64, f64}
    => (a, held) == (b, wanted)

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

A desk tags its lots, with a purpose and a number for instance.
`same_tagged_lot` takes the tags as a type pack, `...Tags`, so a lot can
carry any number of them, of any types ([GEN-10][generics]). Both lots share
`Tags`, so they have the same number of tags, of the same types in the same
order. The values of the tags can differ. The `requires` asks for `==` of the
lot alone ([GEN-16][generics]). Here the lot is a quote with its quantity, or
a quote by itself:

```hgl
/** Whether two tagged lots match, whatever their tags say. */
const fn same_tagged_lot<U, ...Tags>(a: tuple<U, ...Tags>, b: tuple<U, ...Tags>) -> bool
    requires eq_(U, U) -> bool
    => a[0] == b[0]

test tagged_lots_compare_without_their_tags {
    let price = Money(currency: "GBP", minor: 150)
    let first = Quote(venue: "north", price: price)
    let second = Quote(venue: "south", price: price)
    assert same_tagged_lot(((first, 10), "hedge", 1), ((second, 10), "client", 2))
    assert !same_tagged_lot(((first, 10), "hedge", 1), ((second, 20), "hedge", 1))
    assert same_tagged_lot((first, "hedge"), (second, "client"))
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
const fn size_of<T>(trade: T) -> i64
    requires T is Trade
    => if trade.quantity < 0 { -trade.quantity } else { trade.quantity }

/** The larger of two trades of one kind, as that kind. */
export const fn larger_trade<T>(a: T, b: T) -> T
    requires T is Trade
    => if size_of(a) < size_of(b) { b } else { a }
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
A test's own candidate does not change that default, which stays
`"general"` ([TST-26][tests], [UNIT-8][units]). The test tries another desk
by giving the answer of its candidate ([TST-1][tests]):

```hgl
/** A book and its desk: the one that takes its first trade, unless another is given. */
const fn book_and_desk(book: str, desk: str = booking_desk(FIRST_TRADE)) -> tuple<str, str> => (book, desk)

# TST-26: the omitted `desk` keeps the module's choice. TST-1: the test's own call has its candidate.
test a_new_book_can_try_another_desk {
    impl const fn booking_desk(trade: SpotTrade) -> str => "spot"
    assert book_and_desk("rates") == ("rates", "general")
    assert book_and_desk("rates", booking_desk(FIRST_TRADE)) == ("rates", "spot")
    assert book_and_desk("metals", "forwards") == ("metals", "forwards")
}
```

`months_to_settle` tests the type itself, `if T is ForwardTrade`. Each
type it is given has one branch, and only that branch is checked
([CTRL-16][control]): a `SpotTrade` has no `months`, and its instance
reads none:

```hgl
/** The months until a trade of any kind settles. */
export const fn months_to_settle<T>(trade: T) -> i64
    requires T is Trade
{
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
const fn settlement_label<T>(trade: T, later: bool = T is DeferredTrade) -> str
    requires T is Trade
    => if later { trade.book + " later" } else { trade.book + " now" }

test the_kind_of_a_trade_says_when_it_settles {
    let spot = SpotTrade(book: "rates", quantity: 10, price: Money(currency: "GBP", minor: 150))
    let forward = ForwardTrade(book: "metals", quantity: 5, months: 6)
    assert settlement_label(spot) == "rates now"
    assert settlement_label(forward) == "metals later"
    assert settlement_label(forward, false) == "metals now"
}
```

An operator can have a candidate for live values. `quoting` is true of any
input, but for a count of lots that ticks it is a node, which answers at
each tick. The call selects it by the type of `lots`
([GEN-4][generics], [GEN-5][generics]):

```hgl
operator quoting<T>(input: T) -> bool
impl const fn quoting<T>(input: T) -> bool => true
impl fn quoting(input: i64) -> bool { when { return input > 0 } }
```

```hgl
/** Whether the desk quotes now: it does while it has lots to offer. */
fn desk_is_quoting(lots: i64) -> bool => quoting(lots)

test a_desk_quotes_while_it_has_lots {
    assert eval desk_is_quoting(lots: [3, 0, _, 5]) == [true, false, _, true]
}
```

A live bid can settle the number type of an ask that is worked out beside
it. In `stepped_spread` the bid is an `f64`, so `whole_price(100)` gives an
`f64` and the ask is `101.0` ([GEN-2][generics], [EXPR-5][expressions]):

```hgl
/** A price written as a whole number, in the number type its place has. */
const fn whole_price<T>(price: T) -> T => price

fn stepped_spread<T>(const input: T) -> f64 {
    let bid = if quoting(input) { 99.5 }
    let book = Market(bid: bid, ask: whole_price(100) + 1)
    return book.ask - book.bid
}

fn next_spread() -> f64 => stepped_spread(1)
```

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
The warning is about the `set<Trade>` of `batch_desk`: a `MarkedTrade<f64>`
is a `Trade` too, and its `f64` makes it no key ([TYPE-1][types]).
To check the file directly, run `hgl check generic_stats.hgl`. This project
uses only core and needs no lock file.

```console
$ hgl check
checked 3 files in 3 modules: no errors, 1 warning
rejection cases: 1 passed, 0 failed; 1 error expected
modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run
```

The annotation of `mixed_currencies` names the code `type.mismatch`. The
compiler itself says what a code means and which rules are behind it,
with no network:

```console
$ hgl explain type.mismatch
type/type.mismatch: the source is rejected
Category: type
...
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

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[core-scalar]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[core-formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
