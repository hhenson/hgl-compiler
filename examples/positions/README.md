# Positions

The net position and the exposure in each instrument, kept current from a
stream of fills and a stream of prices.

## Problem

A trading desk is filled in many instruments, one fill at a time. For each
instrument it wants the net position, the sum of what it bought less what
it sold, and the exposure, that position at the instrument's current
price. An instrument has an exposure only while it has both a position
and a price: when its price is withdrawn it leaves the book, and it comes
back, with the same position, when a price returns. A reader downstream
should see only what changed, the one instrument a fill or a price moved,
and not the whole book each time.

## Features

- A struct taken as one event, `atomic<Fill>` ([TYPE-3][types],
  [TYPE-9][types]).
- A dictionary written one entry at a time with a delta,
  `delta<dict<str, i64>>(updated: ...)` ([TYPE-16][types],
  [TIME-7][temporal]).
- A position-book change carried whole to another node as
  `delta<dict<str, i64>>` ([TYPE-16][types]).
- The properties of a change: an entry that it `updated`, read by its key,
  and the keys that it `removed` ([TYPE-16][types], [END-3][core-endpoints]).
  Where an entry is a struct, the change of each says which of its fields moved.
- A list inside a dictionary, grown in place with `append` ([FN-15][functions]).
- A list grown from its own last entry, `append(held, held[-1] + quantity)`
  ([FN-15][functions], [EXPR-2][expressions]).
- An empty list from a generic function, which takes its type from the other
  entries of the list it stands in ([EXPR-9][expressions], [GEN-8][generics]).
- A child graph for each key with `map`, each with its own `state`
  ([MAP-1][core-mapping], [MAP-2][core-mapping], [MAP-7][core-mapping],
  [TIME-5][temporal], [TIME-6][temporal]).
- Two dictionaries joined by key with `map` over a value function: a key
  is in the result only while both have it ([FN-6][functions],
  [FN-17][functions], [MAP-5][core-mapping], [MAP-10][core-mapping]).
- The set of a dictionary's keys with `keys` ([SET-1][core-mapping]).
- A set that holds at most so many members: its node writes it, reads it
  whole and takes the write back ([TIME-7][temporal],
  [END-5][core-endpoints]).
- A dictionary of whole events, `dict<str, atomic<Fill>>`, each entry
  given whole to its child of `map` ([TYPE-9][types], [TYPE-16][types],
  [MAP-2][core-mapping]). Each child can also get the same whole reference
  fill at an omissible input ([TYPE-14][types], [UNIT-8][units]).
- A dictionary keyed by an enum, `dict<Side, i64>` ([TYPE-1][types]).
- A loop form with two names over a dictionary, one reporting row for each
  entry ([EXPR-17][expressions], [CTRL-12][control]).
- A loop form over fees fixed when the graph is built, an ordinary list
  given to a value function ([EXPR-17][expressions], [FN-1][functions]).
- A `return` inside a call's argument, which leaves the graph before the
  call ([CTRL-5][sources], [EXPR-2][expressions]).
- Tests that compare whole values and the deltas a reader sees
  ([TST-5][tests], [TST-6][tests]).
- Sources that replay fills and price changes, and an application that
  runs them as a simulation ([SOURCE-1][sources], [SOURCE-2][sources],
  [UNIT-14][units], [RUN-1][execution], [RUN-3][execution]).

## How it works

`positions.hgl` is the module `examples.positions`; `trading_day.hgl` is
an application that runs it.

A fill names an instrument and a signed quantity: positive bought,
negative sold. Market prices come on their own stream, so the fill does
not carry one:

```hgl
export struct Fill {
    instrument: str
    quantity: i64
}
```

A struct on a connection is otherwise a struct of connections, one for
each field, each ticking on its own. A fill is one event, and
`atomic<Fill>` keeps it whole: each fill arrives as a complete `Fill`
([TYPE-9][types]).

Each fill changes one instrument. `quantities` publishes the fill's
quantity under its instrument, as a `dict<str, i64>`. A `when` with no
selector wakes on every input ([TIME-3][temporal]). It returns a delta,
`delta<dict<str, i64>>(updated: ...)`, the change to the dictionary,
built by naming its properties ([TYPE-16][types]). A delta returned is
published as that change, so the entries of other instruments are kept
and do not tick ([TIME-7][temporal]):

```hgl
export fn quantities(fill: atomic<Fill>) -> dict<str, i64> {
    when { return delta<dict<str, i64>>(updated: {fill.instrument: fill.quantity}) }
}
```

`net` is the position of one instrument: a node whose `state` keeps the
running sum from one evaluation to the next ([TIME-5][temporal],
[TIME-6][temporal]):

```hgl
fn net(quantity: i64) -> i64 {
    state position: i64 = 0
    when {
        position += quantity
        return position
    }
}
```

`map` runs `net` once for each instrument, as a child graph of its own
([MAP-1][core-mapping]). The dictionary is split: each child reads the
entry of its own key ([MAP-2][core-mapping]). A child starts when its key
first appears, and its `state` is its own ([MAP-7][core-mapping]), so
each instrument has its own sum:

```hgl
export fn positions(fill: atomic<Fill>) -> dict<str, i64> => map(net, quantities(fill))
```

The result is the positions, whole, after each fill. The fourth fill is
the same as the third, and it is counted again: the entry of
`quantities` ticks on each fill, whether or not its value is new:

```hgl
test a_position_nets_its_fills {
    assert eval positions(fill: [
        Fill(instrument: "AAPL", quantity: 100),
        Fill(instrument: "MSFT", quantity: 50),
        Fill(instrument: "AAPL", quantity: -40),
        Fill(instrument: "AAPL", quantity: -40),
    ]) == [
        {"AAPL": 100},
        {"AAPL": 100, "MSFT": 50},
        {"AAPL": 60, "MSFT": 50},
        {"AAPL": 20, "MSFT": 50},
    ]
}
```

That is the value a reader holds. What a reader is given each cycle is
the change: a cell written as a delta is compared with what its cycle
published, and one written as a value with what the result then holds
([TST-5][tests]). A fill changes one entry, and the others are not
published again. The test also passes each position-book change through
a node whose output carries the whole delta ([TYPE-16][types]):

```hgl
test a_fill_changes_one_entry {
    # TST-4, TST-7, TST-16: the book and its explicit change publish
    # the same update at the first tick.
    assert eval positions(fill: [
        Fill(instrument: "AAPL", quantity: 100),
    ]) == eval position_change(book: [0s: {"AAPL": 100}])
    assert eval positions(fill: [
        Fill(instrument: "AAPL", quantity: 100),
        Fill(instrument: "MSFT", quantity: 50),
        Fill(instrument: "AAPL", quantity: -40),
    ]) == [
        delta<dict<str, i64>>(updated: {"AAPL": 100}),
        delta<dict<str, i64>>(updated: {"MSFT": 50}),
        delta<dict<str, i64>>(updated: {"AAPL": 60}),
    ]
    assert eval position_change(book: [
        {"AAPL": 100},
        delta<dict<str, i64>>(updated: {"MSFT": 50}),
    ]) == [
        delta<dict<str, i64>>(updated: {"AAPL": 100}),
        delta<dict<str, i64>>(updated: {"MSFT": 50}),
    ]
}
```

A node can read what a change says instead of the whole book: the entries
that it updated, by their keys, and the keys that left
([TYPE-16][types], [END-3][core-endpoints]):

```hgl
/** The new position in one instrument, where a change of the book moved it. */
fn moved_position(book: dict<str, i64>, instrument: str) -> i64 {
    when modified(book) {
        let change = delta_value(book)
        if has(change.updated, instrument) { return change.updated[instrument] }
    }
}

/** How many instruments each change of the prices withdrew. */
fn withdrawn(prices: dict<str, f64>) -> i64 {
    when modified(prices) { return len(delta_value(prices).removed) }
}
```

```hgl
test a_change_says_what_moved_and_what_left {
    assert eval moved_position(
        book: [{"AAPL": 100}, delta<dict<str, i64>>(updated: {"MSFT": 50}), {"AAPL": 60}],
        instrument: ["AAPL"],
    ) == [100, _, 60]
    assert eval withdrawn(prices: [
        {"AAPL": 10.0, "MSFT": 20.0},
        delta<dict<str, f64>>(removed: {"MSFT",}),
    ]) == [0, 1]
}
```

The positions of one instrument through the day are a list, each one the
last plus a fill. The argument of `append` reads the list before the call
changes it ([FN-15][functions], [EXPR-2][expressions]):

```hgl
export const fn running_position(quantities: list<i64>) -> list<i64> {
    var held = [0]
    for quantity in quantities { append(held, held[-1] + quantity) }
    return held
}
```

The exposure of one position is plain arithmetic, a value function. An
`i64` times an `f64` is an `f64` ([NUM-1][core-numeric]):

```hgl
const fn exposure(position: i64, price: f64) -> f64 => position * price
```

`map` takes `exposure` by name ([FN-17][functions]) and joins the
positions and the prices by key. The key set is the keys both
dictionaries have ([MAP-5][core-mapping]). Each child is `exposure`
lifted onto its own position and price ([FN-6][functions]):

```hgl
export fn exposures(fill: atomic<Fill>, prices: dict<str, f64>) -> dict<str, f64> =>
    map(exposure, positions(fill), prices)
```

An instrument with a position and no price has no child, and nothing is
published for it. In the second cycle MSFT is filled but has no price;
in the third its price arrives:

```hgl
test exposure_needs_a_position_and_a_price {
    assert eval exposures(
        fill: [Fill(instrument: "AAPL", quantity: 100), Fill(instrument: "MSFT", quantity: 50), _],
        prices: [{"AAPL": 10.0}, _, {"AAPL": 10.0, "MSFT": 20.5}],
    ) == [{"AAPL": 1000.0}, _, {"AAPL": 1000.0, "MSFT": 1025.0}]
}
```

When a price is withdrawn, its key leaves the join, its child stops, and
its entry is removed from the result in the same cycle
([MAP-7][core-mapping], [MAP-10][core-mapping]). When the price returns,
the key enters the join again, with a new child. The position is unchanged: it is held by the
children of `positions`, which still has the key. An input cell may be a
delta too, here one that removes a key:

```hgl
test an_instrument_without_a_price_leaves_the_book {
    assert eval exposures(
        fill: [Fill(instrument: "AAPL", quantity: 100), Fill(instrument: "MSFT", quantity: 50), _, _],
        prices: [
            {"AAPL": 10.0, "MSFT": 20.0},
            _,
            delta<dict<str, f64>>(removed: {"MSFT",}),
            delta<dict<str, f64>>(updated: {"MSFT": 21.0}),
        ],
    ) == [
        delta<dict<str, f64>>(updated: {"AAPL": 1000.0}),
        delta<dict<str, f64>>(updated: {"MSFT": 1000.0}),
        delta<dict<str, f64>>(removed: {"MSFT",}),
        delta<dict<str, f64>>(updated: {"MSFT": 1050.0}),
    ]
}
```

`keys` gives the set of the instruments filled ([SET-1][core-mapping]):

```hgl
export fn instruments(fill: atomic<Fill>) -> set<str> => keys(positions(fill))
```

The set changes when a key is added or removed, and not when an entry's
value changes. Selling out of MSFT leaves its position at zero, and the
key in the dictionary, so the third fill adds no tick:

```hgl
test the_instruments_change_only_when_one_arrives {
    assert eval instruments(fill: [
        Fill(instrument: "AAPL", quantity: 100),
        Fill(instrument: "MSFT", quantity: 50),
        Fill(instrument: "MSFT", quantity: -50),
    ]) == [{"AAPL",}, {"AAPL", "MSFT"}, _]
}
```

A desk can watch only so many instruments at once. `watch_list` keeps the
first `limit` of them, and reads its own result to know when it is full.
`inject out` gives the node its result, and `len(out)` counts the
instrument just added, since a read sees the writes before it
([TIME-7][temporal]):

```hgl
fn watch_list(instrument: str, const limit: i64) -> set<str> {
    inject out
    when {
        out = delta<set<str>>(added: {instrument,})
        if len(out) > limit { out = delta<set<str>>(removed: {instrument,}) }
    }
}
```

A reader is given one change for each evaluation, the net of its writes
([END-5][core-endpoints]). VOD is added and taken back, so the third cell
is no tick, and neither is the fourth, as AAPL is on the list already:

```hgl
test a_full_watch_list_admits_no_other {
    assert eval watch_list(instrument: ["AAPL", "MSFT", "VOD", "AAPL"], limit: 2) == [{"AAPL",}, {"AAPL", "MSFT"}, _, _]
}
```

A dictionary's entry can be a whole event too. `last_fills` keeps the
last fill of each instrument: its value is `atomic<Fill>`, so an entry is
one endpoint of the whole fill, not one for each field ([TYPE-9][types]),
and the delta of an entry is the fill ([TYPE-16][types]):

```hgl
export fn last_fills(fill: atomic<Fill>) -> dict<str, atomic<Fill>> {
    when { return delta<dict<str, atomic<Fill>>>(updated: {fill.instrument: fill}) }
}
```

`map` gives each child the whole fill of its key ([MAP-2][core-mapping]),
here to read its quantity:

```hgl
fn quantity_of(fill: atomic<Fill>) -> i64 {
    when { return fill.quantity }
}
```

```hgl
export fn last_quantities(fill: atomic<Fill>) -> dict<str, i64> => map(quantity_of, last_fills(fill))
```

A later fill of AAPL replaces the earlier one; it is not added to it:

```hgl
test the_last_fill_of_each_instrument_is_kept_whole {
    assert eval last_quantities(fill: [
        Fill(instrument: "AAPL", quantity: 100),
        Fill(instrument: "MSFT", quantity: 50),
        Fill(instrument: "AAPL", quantity: -40),
    ]) == [
        {"AAPL": 100},
        {"AAPL": 100, "MSFT": 50},
        {"AAPL": -40, "MSFT": 50},
    ]
}
```

To compare each instrument's last fill with a reference fill, split
`last_fills(fill)` and pass `reference` whole to every child
([MAP-2][core-mapping]). The callback's `?` permits omission. It reads
each atomic fill once the input is valid ([TYPE-14][types]).

```hgl
fn quantity_difference(fill: atomic<Fill>?, reference: atomic<Fill>?) -> i64 {
    when valid(fill) && valid(reference) { return fill.quantity - reference.quantity }
}
```

```hgl
export fn fill_differences(fill: atomic<Fill>, reference: atomic<Fill>) -> dict<str, i64> =>
    map(quantity_difference, last_fills(fill), reference: reference)
```

```hgl
test each_last_fill_uses_the_same_reference {
    assert eval fill_differences(
        fill: [Fill(instrument: "AAPL", quantity: 100), Fill(instrument: "MSFT", quantity: 50)],
        reference: [Fill(instrument: "reference", quantity: 40)],
    ) == [{"AAPL": 60}, {"AAPL": 60, "MSFT": 10}]
}
```

A function is passed whole too. Each child of `gross_sizes` gets one position
and the function that measures it ([MAP-2][core-mapping]):

```hgl
fn measured(position: i64, measure: fn(i64) -> i64) -> i64 => measure(position)
```

```hgl
export fn gross_sizes(fill: atomic<Fill>) -> dict<str, i64> =>
    map(measured, positions(fill), gross)
```

Fills can come in batches, one from each venue, and `joined` puts them in one
list:

```hgl
export const fn joined(batches: list<list<Fill>>) -> list<Fill> {
    var fills: list<Fill> = []
    for batch in batches {
        for fill in batch { append(fills, fill) }
    }
    return fills
}
```

A venue with no fills sends an empty batch. `nothing` gives a list of any type,
and the call names none: the other batch says that the list holds fills
([EXPR-9][expressions], [GEN-8][generics]):

```hgl
const fn nothing<T>() -> list<T> => []
```

```hgl
test a_quiet_venue_sends_an_empty_batch {
    let batches = [nothing(), [Fill(instrument: "AAPL", quantity: 100)]]
    assert by_instrument(joined(batches)) == {"AAPL": [100]}
}
```

A closed venue sends no batch at all. The `if` is then `null`, and its other arm
still says what the empty batch holds: the list is a `list<list<Fill>?>`
([CTRL-10][control], [TYPE-14][types]):

```hgl
const fn batches_sent(batch: list<Fill>, closed: bool) -> i64 {
    let batches = [nothing(), if closed { null } else { batch }]
    var sent = 0
    for each_batch in batches {
        if each_batch != null { sent += 1 }
    }
    return sent
}
```

```hgl
test a_closed_venue_sends_no_batch {
    let fills = [Fill(instrument: "AAPL", quantity: 100)]
    assert batches_sent(fills, false) == 2
    assert batches_sent(fills, true) == 1
}
```

A key need not be a scalar. `traded` keeps a total for each side of the
market, its key an enum ([TYPE-1][types]); a struct or a tuple can be
one too:

```hgl
export enum Side { buy, sell }
```

```hgl
fn sizes(fill: atomic<Fill>) -> dict<Side, i64> {
    when {
        if fill.quantity < 0 { return delta<dict<Side, i64>>(updated: {Side.sell: -fill.quantity}) }
        return delta<dict<Side, i64>>(updated: {Side.buy: fill.quantity})
    }
}
```

```hgl
export fn traded(fill: atomic<Fill>) -> dict<Side, i64> => map(net, sizes(fill))
```

A fill changes the total of its own side alone:

```hgl
test each_side_of_the_market_keeps_its_own_total {
    assert eval traded(fill: [
        Fill(instrument: "AAPL", quantity: 100),
        Fill(instrument: "MSFT", quantity: 50),
        Fill(instrument: "AAPL", quantity: -40),
    ]) == [
        delta<dict<Side, i64>>(updated: {Side.buy: 100}),
        delta<dict<Side, i64>>(updated: {Side.buy: 150}),
        delta<dict<Side, i64>>(updated: {Side.sell: 40}),
    ]
}
```

A venue shows several sizes on each side, and sometimes that trading is
halted. A struct holds them as lists and an optional field
([TYPE-5][types]). Each position ticks alone, and `all_valid` does not
wait for the field that is optional ([TIME-9][temporal]):

```hgl
struct Depth {
    bids: list<i64, 2>
    offers: list<i64, 2>
    halted: str?
}
```

```hgl
fn imbalance(depth: Depth) -> i64 {
    when all_valid(depth) && valid(depth.bids[0]) && valid(depth.offers[0]) {
        if depth.halted != null { return 0 }
        return depth.bids[0] - depth.offers[0]
    }
}
```

The first size on one side gives nothing yet, and a halt ticks without one:

```hgl
test a_halt_clears_the_imbalance {
    assert eval imbalance(depth: [
        delta<Depth>(bids: delta<list<i64, 2>>(updated: {0: 500})),
        delta<Depth>(offers: delta<list<i64, 2>>(updated: {0: 300})),
        delta<Depth>(halted: "volatility"),
    ]) == [_, 200, 0]
}
```

A book's total follows each exposure ([RED-4][core-mapping]), and is zero
while there is none ([RED-6][core-mapping]). The hgraph target refuses a
`reduce` over a dictionary so far (hgl-compiler#370), so `positions.hgl` has
none. hgl-rust runs this one:

```hgl no-run
/** The exposure of the whole book. */
export fn total_exposure(exposures: dict<str, f64>) -> f64 => reduce(add_, exposures, 0.0)
```

```hgl no-run
test total_exposure_follows_each_instrument {
    assert eval total_exposure(exposures: [
        {"AAPL": 1000.0, "MSFT": 1025.0},
        delta<dict<str, f64>>(updated: {"AAPL": 600.0}),
        delta<dict<str, f64>>(removed: {"AAPL", "MSFT"}),
    ]) == [2025.0, 1625.0, 0.0]
}
```

For a feed that assigns each venue a position in a growing list of
prices, the element type matters ([RED-2][core-mapping]). In a
`list<f64?>`, an ordered fold can count a published null as a venue
that declined to quote. It skips a venue whose position has no value.
Counting gaps too, by passing a `list<f64>` to a combiner that takes
`f64?`, needs the temporal declarations in hgl_core#871.

Two sources replay the streams, one value a second apart
([SOURCE-1][sources], [SOURCE-2][sources]). The price feed yields
changes, each a `delta<dict<str, f64>>`, and a `yield`, as a `return`
does, publishes a delta as that change ([TIME-7][temporal]):

```hgl
export fn fill_feed(const fills: list<Fill>, const every: duration = 1s) -> atomic<Fill> {
    for fill in fills {
        yield every: fill
    }
}
```

```hgl
export fn price_feed(const changes: list<delta<dict<str, f64>>>, const every: duration = 1s) -> dict<str, f64> {
    for change in changes {
        yield every: change
    }
}
```

`desk` takes only `const` parameters, so it can be the entry of a run
([RUN-1][execution]):

```hgl
export fn desk(const fills: list<Fill>, const prices: list<delta<dict<str, f64>>>) -> dict<str, f64> {
    return exposures(fill_feed(fills), price_feed(prices))
}
```

The application runs it as a simulation: `eval` runs the cycles one
after another in logical time, without waiting ([UNIT-14][units],
[RUN-3][execution]):

```hgl
eval desk(
    fills: [
        Fill(instrument: "AAPL", quantity: 100),
        Fill(instrument: "MSFT", quantity: 50),
        Fill(instrument: "AAPL", quantity: -40),
    ],
    prices: [
        delta<dict<str, f64>>(updated: {"AAPL": 10.0, "MSFT": 20.0}),
        delta<dict<str, f64>>(updated: {"AAPL": 10.5}),
        delta<dict<str, f64>>(removed: {"MSFT",}),
        delta<dict<str, f64>>(updated: {"MSFT": 21.0}),
    ],
)
```

To reconcile a single instrument at the close, start with its opening
position and add each signed change. The loop takes the two connections
returned by `signed_changes` in order. [CTRL-15][sources]

```hgl
/** Bought and sold quantities as signed changes to one position. */
fn signed_changes(bought: i64, sold: i64) -> list<i64, 2> => [bought, -sold]

/** Reconcile an opening position with both sides of the day's trading. */
export fn closing_position(opening: i64, bought: i64, sold: i64) -> i64 {
    var position = opening
    for change in signed_changes(bought, sold) { position = position + change }
    return position
}

test buys_and_sales_reconcile_to_the_close {
    assert eval closing_position([100], [8], [3]) == [105]
}
```

Divide a long position by its lot size to count whole lots. A change to
zero fails the run even after it has published a count ([TST-10][tests]).

```hgl
fn whole_lots(quantity: i64, lot_size: i64) -> i64 => quantity // lot_size

test lots_need_a_nonzero_size {
    assert eval whole_lots([125, _, 200], [50]) == [2, _, 4]
    assert raises("numeric.division_by_zero") { eval whole_lots([125], [50, 0]) }
}
```

To compare two possible trades, apply each change to the same live
balance. The list of changes is constant, so the graph builds two
connections in order, one for selling and one for buying
([EXPR-17][expressions], [TYPE-10][types]).

```hgl
/** Positions after selling or buying ten units at the current balance. */
export fn trade_scenarios(balance: i64) -> list<i64, 2> =>
    [for change in [-10, 10]: balance + change]

test both_scenarios_start_at_the_same_balance {
    assert eval trade_scenarios([100, 5]) == [[90, 110], [-5, 15]]
}
```

To charge the broker's fees, scale each configured fee by the number of
lots. The fees are fixed when the graph is built, so their count is known
only then: the loop gives the ordinary `list<i64>` with one entry per fee,
and a value function totals it ([EXPR-17][expressions], [FN-1][functions]).

```hgl
/** The sum of a list of amounts. */
const fn total(amounts: list<i64>) -> i64 {
    var sum = 0
    for amount in amounts { sum += amount }
    return sum
}

/** The balance after each configured fee is charged once per lot. */
export fn after_fees(balance: i64, const fees: list<i64>, const lots: i64) -> i64 =>
    balance - total([for fee in fees: fee * lots])

test configured_fees_are_charged_per_lot {
    assert eval after_fees(balance: [100, 50], fees: [1, 2], lots: 3) == [91, 41]
}
```

To show what is left after each of the next sales, loop over a range. The
number of sales is a `const` parameter, fixed when the graph is built, so
the result is a `list<i64>` with one live balance per sale and no fixed size
([EXPR-16][expressions], [EXPR-17][expressions]).

```hgl
/** The balance after each of the first `steps` sales of one lot. */
export fn sale_ladder(balance: i64, const steps: i64) -> list<i64> =>
    [for sold in 1..<(steps + 1): balance - sold]

test each_sale_leaves_one_lot_fewer {
    assert eval sale_ladder(balance: [100, 50], steps: 3) == [[99, 98, 97], [49, 48, 47]]
}
```

To find the first trade that leaves the position short, carry the balance
across both passes. A negative balance returns from the graph ([CTRL-5][sources]).
Otherwise the block gives its last expression to `position` ([CTRL-10][sources]).
If both trades leave it covered, the graph returns zero ([CTRL-15][sources]).

```hgl
/** The first short position after a trade, or zero if the position stays covered. */
export fn first_short(opening: i64, trades: list<i64, 2>) -> i64 {
    var position = opening
    for trade in trades {
        position = {
            let balance = position + trade
            if balance < 0 { return balance }
            balance
        }
    }
    return 0
}

test the_first_short_position_ends_the_search {
    assert eval first_short([5, 5, 5], [[-8, -4], [-3, -4], [-1, -2]]) == [-3, -2, 0]
}
```

A `return` can also stand inside a call's argument. While a position is
flat, `open_exposure` returns zero from the graph and does not call
`exposure`. Otherwise the branch gives the position to `exposure`. The
argument is evaluated before the call ([EXPR-2][expressions]), so the call
runs only on the branch that goes on ([CTRL-5][sources]):

```hgl
/** The exposure of one position at its price, zero while the position is flat. */
export fn open_exposure(position: i64, price: f64) -> f64 {
    return exposure(if position == 0 { return 0.0 } else { position }, price)
}

# NUM-2. Keep the last unit of the position until the exposure is rounded.
test a_large_position_keeps_its_last_unit {
    assert eval open_exposure(position: [9007199254740993], price: [3.0]) == [27021597764222980.0]
}

test a_flat_position_has_no_exposure {
    assert eval open_exposure(position: [100, 0, -40], price: [10.0, 10.0, 10.5]) == [1000.0, 0.0, -420.0]
}
```

A position snapshot can arrive as one event. With [TYPE-9][types], the
lifted lookup gets the whole snapshot and reads its ordinary dictionary.
Each event replaces the snapshot, so an instrument omitted from the next
snapshot has quantity zero.

```hgl
/** An end-of-period position snapshot supplied as one event. */
export struct PositionSnapshot { quantities: dict<str, i64> }

/** An instrument absent from the snapshot has no position. */
const fn snapshot_quantity(snapshot: PositionSnapshot, instrument: str) -> i64 {
    let quantity = get(snapshot.quantities, instrument)
    if quantity == null { return 0 }
    return quantity
}

/** Read one instrument from each complete snapshot. */
export fn quantity_at(snapshot: atomic<PositionSnapshot>, const instrument: str) -> i64 =>
    snapshot_quantity(snapshot, instrument)
```

The same struct can stay live. Its dictionary is then a connection, and a
read of one instrument ticks only when that instrument's entry changes
([TYPE-9][types]).

```hgl
/** Follow one instrument of a live snapshot, which ticks as its own entry does. */
export fn live_quantity(snapshot: PositionSnapshot, const instrument: str) -> i64 =>
    snapshot.quantities[instrument]
```

The test `one_instrument_of_a_live_snapshot` in `positions.hgl` starts from a
whole snapshot, changes another instrument, which gives no tick, and then this
one.

A value function can turn a snapshot into reporting rows. A loop form
with two names, `[for instrument, quantity in snapshot.quantities: ...]`,
binds each instrument and its quantity as a `for` statement does
([EXPR-17][expressions], [CTRL-12][control]). A dictionary promises no
order, so neither does the list of rows, and the check below reads rows
by instrument.

```hgl
/** One reporting row of a snapshot: an instrument and its quantity. */
export struct PositionRow {
    instrument: str
    quantity: i64
}

/** A row for each entry of a snapshot's dictionary. The order is not promised. */
const fn position_rows(snapshot: PositionSnapshot) -> list<PositionRow> =>
    [for instrument, quantity in snapshot.quantities: PositionRow(instrument: instrument, quantity: quantity)]

/** The quantity the rows give one instrument; an absent one has none. */
const fn row_quantity(snapshot: PositionSnapshot, instrument: str) -> i64 {
    var found = 0
    for row in position_rows(snapshot) {
        if row.instrument == instrument { found += row.quantity }
    }
    return found
}

test a_snapshot_projects_to_reporting_rows {
    let snapshot = PositionSnapshot(quantities: {"AAPL": 60, "MSFT": 50})
    assert row_quantity(snapshot, "AAPL") == 60
    assert row_quantity(snapshot, "MSFT") == 50
    assert row_quantity(snapshot, "GOOG") == 0
}
```

A price update belongs to the same session until the quote is withdrawn.
When the instrument returns, `map` builds a fresh child ([MAP-7][core-mapping]).
Its node takes the next number from the run's shared store in `start`, which
runs once in each child ([FN-9][functions], [TIME-5][temporal]). A call on
the store in a graph's own body is evaluated once, before the run, and would
give every session the same number.

```hgl
# FN-9, FN-3: `start` runs in each new child. A store call in a graph runs once, in wiring.
/** Give each uninterrupted price feed a number shared across the book. */
fn quote_session(price: f64) -> i64 {
    state number: i64 = 0
    inject global_state
    start {
        number = get<i64>(global_state, "sessions") + 1
        put(global_state, "sessions", number)
    }
    when { return number }
}

fn quote_sessions(prices: dict<str, f64>) -> dict<str, i64> {
    inject global_state
    put(global_state, "sessions", 0)
    return map(quote_session, prices)
}

# FN-9, MAP-7: the child that starts for the returning price takes the next number.
test a_returning_price_starts_a_new_session {
    assert eval quote_sessions(prices: [
        {"AAPL": 10.0},
        {"AAPL": 11.0},
        delta<dict<str, f64>>(removed: {"AAPL",}),
        {"AAPL": 12.0},
    ]) == [
        {"AAPL": 1},
        {"AAPL": 1},
        delta<dict<str, i64>>(removed: {"AAPL",}),
        {"AAPL": 2},
    ]
}
```

When the backup feed takes over, AAPL keeps its session and MSFT starts
one ([MAP-7][core-mapping]). The switch samples the backup's price even
when both feeds quote the same price. Selecting the backup again leaves
the book quiet ([TIME-10][temporal]).

```hgl
fn choose_prices(use_backup: bool, ref primary: dict<str, f64>, ref backup: dict<str, f64>) -> ref dict<str, f64> {
    when modified(use_backup) {
        if use_backup { return backup }
        return primary
    }
}

fn feed_sessions(use_backup: bool, primary: dict<str, f64>, backup: dict<str, f64>) -> dict<str, i64> =>
    quote_sessions(choose_prices(use_backup, primary, backup))

# FN-9, MAP-7: only MSFT starts a child at the switch, so AAPL keeps its number.
test a_feed_switch_keeps_an_uninterrupted_session {
    assert eval feed_sessions(
        use_backup: [false, true, true, false],
        primary: [{"AAPL": 10.0}],
        backup: [{"MSFT": 25.0, "AAPL": 10.0}],
    ) == [{"AAPL": 1}, {"AAPL": 1, "MSFT": 2}, _, {"AAPL": 1}]
}
```

A trial price follows the chosen instrument ([EXPR-15][expressions]).
When the desk switches to MSFT, AAPL returns to its market price.
Switching back removes MSFT because the feed had no price for it.

```hgl
# EXPR-15, GEN-21g. The desk marks one instrument at a trial price.
fn trial_prices(prices: dict<str, f64>, instrument: str, trial: f64) -> dict<str, f64> {
    var marked = prices
    marked[instrument] = trial
    return marked
}

test a_trial_price_follows_the_instrument {
    assert eval trial_prices(
        prices: [{"AAPL": 10.0}],
        instrument: ["AAPL", "MSFT", "AAPL"],
        trial: [12.0],
    ) == [{"AAPL": 12.0}, {"AAPL": 10.0, "MSFT": 12.0}, {"AAPL": 12.0}]
}
```

A share quote gives the price of one share. For a contract the desk
multiplies by the lot size. The same input can carry either kind of
quote. Its concrete struct selects the implementation of `lot_value`
([GEN-39][generics]).

```hgl
abstract struct Quote { price: f64 }
struct ShareQuote : Quote {}
struct ContractQuote : Quote { lot: f64 }

dispatch lot_value(quote: atomic<Quote>) -> f64 => quote.price

impl fn lot_value(quote: atomic<ContractQuote>) -> f64 {
    when { return quote.price * quote.lot }
}

test a_contract_quote_prices_the_whole_lot {
    assert eval lot_value(quote: [
        ShareQuote(price: 3.0),
        ContractQuote(price: 4.0, lot: 50.0),
    ]) == [3.0, 200.0]
}
```

The desk can declare a charge before any venue supplies a fee schedule.
With no fee selected, a fill alone produces no charge ([GEN-39][generics]).

```hgl
abstract struct Fee { venue: str }
dispatch charge(fee: atomic<Fee>, quantity: i64) -> i64

test no_fees_yet {
    assert eval charge(fee: [_], quantity: [100]) == []
}
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.positions::a_position_nets_its_fills
...
passed   executable  examples.positions::a_fill_changes_one_entry
...
passed   executable  examples.positions::a_contract_quote_prices_the_whole_lot
...
```

Run the application. It prints each publication of the entry's result
with its time: for a dictionary, the delta of the cycle, what a reader is
given ([CRUN-8][core-execution]). The run begins one microsecond after
1970-01-01T00:00:00Z ([CRUN-2][core-execution], [CRUN-3][core-execution]),
and each feed yields its first value a second later:

```console
$ hgl run .
1970-01-01T00:00:01.000001Z  delta<dict<str, f64>>(updated: {"AAPL": 1000.0})
1970-01-01T00:00:02.000001Z  delta<dict<str, f64>>(updated: {"AAPL": 1050.0, "MSFT": 1000.0})
1970-01-01T00:00:03.000001Z  delta<dict<str, f64>>(updated: {"AAPL": 630.0}, removed: {"MSFT",})
1970-01-01T00:00:04.000001Z  delta<dict<str, f64>>(updated: {"MSFT": 1050.0})
ran examples.positions.trading_day on hgraph: 4 publications
```

At the first second AAPL is bought at 10.0. At the second its price
moves to 10.5, and MSFT is bought at 20.0. At the third, AAPL is sold
down to 60, and MSFT's price is withdrawn, so MSFT leaves the book. At
the fourth MSFT's price returns at 21.0, and its exposure is that of the
position it kept.

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[core-endpoints]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
[core-numeric]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
