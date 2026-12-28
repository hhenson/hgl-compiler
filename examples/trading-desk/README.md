# Trading desk

A desk to play with: a seeded market of a few instruments, traders'
orders checked against limits, orders worked until they fill or expire,
and positions, exposure and P&L by instrument. One entry runs as a
backtest and live, and each knob is an argument.

## Problem

A desk wants to try its risk limits against a day of orders before it
trades. Each order is checked first: whole lots, a limit near the market,
and a position and an exposure under their limits. A refused order says
why. An accepted order is worked until the market reaches its limit, or
its time runs out. The desk watches a table of each instrument: the
quote, an average price, the position, the exposure and the P&L, and keeps
a blotter of what happened to the orders.

The same graph runs on a replayed day, where a seed fixes the market and
the orders, and on the host clock. The trader changes the instruments, the
volatility, the order rate and the limits from the command line.

The example puts the other examples together: the
[backtest and live](../backtest-and-live/) entry, the
[pricing](../pricing/) quote, [order validation](../order-validation/)'s
refusals, the [order lifecycle](../order-lifecycle/)'s status and
expiry, [positions](../positions/)' child graph for each key, and the
[rolling average](../rolling-average/)'s window.

## Features

- A source that keeps `state` and repeats until the run ends: a seeded
  random walk of each instrument's mid ([SOURCE-1][sources],
  [SOURCE-2][sources], [SOURCE-4][sources], [TIME-6][temporal]).
- Value code that loops, appends to a list and writes a dictionary one
  key at a time ([FN-1][functions], [CTRL-12][control],
  [LIST-1][core-lists]), and makes a list with a loop form
  ([EXPR-17][expressions]); a list of pairs written `["AAPL": 18750]`
  ([EXPR-9][expressions]).
- Structs, one with defaults, and an enum ([TYPE-3][types],
  [TYPE-4][types], [TYPE-7][types]); a struct taken whole, `atomic<Order>`,
  and a dictionary of them written one entry at a time ([TYPE-9][types],
  [TYPE-16][types]).
- A directly invoked anonymous function in value code, closing over a
  local ([FN-7][functions], [FN-14][functions]).
- A refusal as data: a value function that returns
  `result<Order, error>`, with the module's own error codes
  ([ERR-2][errors], [ERR-3][errors], [ERR-16][errors]).
- A graph that checks its arguments before it is built, with `expect`
  lines, and a test that its building fails ([FN-20][functions],
  [ERR-5][errors], [TST-10][tests]).
- A node that keeps a book in `state`, asks its scheduler for a wake under
  a tag, and has two `when` handlers with their own validity
  ([TIME-3][temporal], [TIME-4][temporal], [TIME-8][temporal],
  [TIME-9][temporal], [CAP-4][core-capabilities]).
- A child graph for each instrument with `map`, a left join, and inputs
  given whole to every child ([MAP-1][core-mapping],
  [MAP-2][core-mapping], [MAP-5][core-mapping], [MAP-7][core-mapping],
  [MAP-8][core-mapping]).
- A rolling window sized by a module constant ([TYPE-11][types],
  [UNIT-13][units]).
- A node that reads a dictionary entry by entry, `valid(rows[name])` and
  `modified(rows[name])` ([TIME-1][temporal], [TIME-4][temporal]).
- Text laid out with `format` specifiers, and written out with `write`
  ([FMT-1][core-formatting], [FMT-4][core-formatting],
  [OUT-1][core-output], [OUT-2][core-output]); a `\u{...}` escape and a
  text block ([LEX-24][source], [LEX-25][source]).
- The run's store and clock in a node ([FN-9][functions],
  [CAP-3][core-capabilities], [CAP-6][core-capabilities],
  [CRUN-7][core-execution]).
- One entry run by two applications, `eval` and `run`, with defaults in
  `run_config` and every knob an `--arg` ([RUN-1][execution],
  [RUN-2][execution], [RUN-3][execution], [RUN-6][execution],
  [UNIT-14][units]).
- Tests of value code, of nodes over timed traces, of the whole desk, and
  an integration test on the host clock ([TST-3][tests], [TST-5][tests],
  [TST-6][tests], [TST-7][tests], [TST-16][tests], [TST-17][tests]).

## How it works

`desk.hgl` is the module `examples.trading_desk`. `backtest.hgl` and
`live.hgl` are its two applications. Prices are whole cents, an `i64`,
so a fill, a position and a P&L are exact, and the same on every
platform.

### The market

A seed gives the same numbers every time. Park and Miller's generator
stays inside `i64`, and a draw from it is a number in a range:

```hgl
const fn next_seed(seed: i64) -> i64 => 16807 * seed % 2147483647
```

```hgl
const fn drawn(seed: i64, low: i64, high: i64) -> i64 => low + seed % (high - low + 1)
```

The instruments are a list of pairs, a name and an opening mid, so they
keep the order they are given in ([EXPR-9][expressions]). `market` is a
source: it keeps the draw and the mids in `state`, and each `every` it
moves each mid by up to `volatility` cents and publishes them under their
names. Its `while` has no condition, so it lasts as long as the run
([SOURCE-4][sources]):

```hgl
export fn market(const instruments: list<tuple<str, i64>>, const seed: i64, const volatility: i64, const every: duration) -> dict<str, i64> {
    state draw: i64 = seed
    state mids: list<i64> = opens_of(instruments)
    while {
        let step = walked(mids, draw, volatility)
        mids = step[0]
        draw = step[1]
        yield every: named(instruments, mids)
    }
}
```

A source declares no `var` ([SOURCE-1][sources]), so the walk itself is a
value function, which may ([CTRL-12][control], [LIST-1][core-lists]). It
draws once for each instrument, and gives back the seed after its last
draw, which `market` keeps for the next quote: no draw is used twice.

```hgl
const fn walked(mids: list<i64>, seed: i64, volatility: i64) -> tuple<list<i64>, i64> {
    var moved: list<i64> = []
    var draw = seed
    for mid in mids {
        draw = next_seed(draw)
        append(moved, mid + drawn(draw, -volatility, volatility))
    }
    return (moved, draw)
}
```

### The orders

At each beat the traders send one order, drawn from their own seed: an
instrument, a side, a size and a limit up to `reach` cents from the mid.
The number of the order is the beat's. `traders` is a node: it keeps its
draw in `state`, and wakes on the beat alone ([TIME-3][temporal]):

```hgl
export fn traders(beat: i64, mids: dict<str, i64>, const names: list<str>, const seed: i64, const reach: i64) -> atomic<Order> {
    state draw: i64 = seed
    when modified(beat) {
        draw = next_seed(draw)
        let name = names[drawn(draw, 0, count_of(names) - 1)]
        draw = next_seed(draw)
        let side = if drawn(draw, 0, 1) == 0 { 1 } else { -1 }
        draw = next_seed(draw)
        let size = sizes[drawn(draw, 0, 4)]
        draw = next_seed(draw)
        let mid: i64 = get(mids, name)
        return Order(id: beat, instrument: name, quantity: side * size, limit: mid + drawn(draw, -reach, reach))
    }
}
```

`count_of` counts a list with a loop: core's `len` is not on the hgraph
target yet (hgl-compiler#1337). One size in five is not a whole lot:

```hgl
const sizes: list<i64> = [100, 200, 300, 400, 250]
```

Each order goes under its instrument, as a fill does in
[positions](../positions/) ([TYPE-16][types]):

```hgl
export fn by_instrument(order: atomic<Order>) -> dict<str, atomic<Order>> {
    when { return delta<dict<str, atomic<Order>>>(updated: {order.instrument: order}) }
}
```

### The checks

An order is checked against the mid and the position before the desk
works it. A refusal is a value, an `err` with a code the module declares
([ERR-2][errors], [ERR-16][errors]):

```hgl
errors {
    /** The quantity is not a whole number of lots. */
    "order.lot",
    /** The limit is too far from the mid. */
    "order.band",
    /** A fill would take the position past its limit. */
    "order.position",
    /** A fill would take the exposure past its limit. */
    "order.exposure",
    /** The desk is given no instruments. */
    "instruments.empty",
    /** The desk is given an instrument's name more than once. */
    "instruments.repeated",
}
```

The last two are the desk's own, for its arguments ([The desk](#the-desk)).

```hgl
export const fn checked(order: Order, mid: i64, position: i64, limits: Limits) -> result<Order, error> {
    if order.quantity % limits.lot != 0 {
        return err(error(message: "not whole lots", code: "order.lot"))
    }
    if size_of(order.limit - mid) * 10000 > limits.band_bps * mid {
        return err(error(message: "limit outside the band", code: "order.band"))
    }
    let after = position + order.quantity
    if size_of(after) > limits.position {
        return err(error(message: "over the position limit", code: "order.position"))
    }
    if size_of(after) * mid > limits.exposure * 100 {
        return err(error(message: "over the exposure limit", code: "order.exposure"))
    }
    return ok(order)
}
```

The test of it gives each code once:

```hgl
test each_limit_refuses_with_its_code {
    let limits = Limits(lot: 100, position: 500, exposure: 150000, band_bps: 25)
    let buy = Order(id: 1, instrument: "AAPL", quantity: 200, limit: 18760)
    assert outcome_code(checked(buy, 18750, 0, limits)) == "accepted"
    let odd = Order(id: 2, instrument: "AAPL", quantity: 250, limit: 18760)
    assert outcome_code(checked(odd, 18750, 0, limits)) == "order.lot"
    let far = Order(id: 3, instrument: "AAPL", quantity: 200, limit: 18800)
    assert outcome_code(checked(far, 18750, 0, limits)) == "order.band"
    assert outcome_code(checked(buy, 18750, 400, limits)) == "order.position"
    let big = Order(id: 4, instrument: "MSFT", quantity: 400, limit: 41520)
    assert outcome_code(checked(big, 41520, 0, limits)) == "order.exposure"
}
```

### The book

The desk's holding in one instrument is a `Book`: what it holds, the
order it works, and what became of the last order ([TYPE-4][types],
[TYPE-7][types]):

```hgl
export enum Status { none, working, filled, expired }

/** What the desk holds in one instrument, and its last order. */
export struct Book {
    /** Shares held: bought less sold. */
    position: i64 = 0
    /** Cents received less cents paid. */
    cash: i64 = 0
    /** The order being worked, if one is. */
    working: Order? = null
    /** The last order accepted, by its number; 0 before the first. */
    last: i64 = 0
    /** Where the last order accepted stands. */
    status: Status = .none
    /** The last order refused, and why. */
    refusal: str = ""
}
```

What happens to a book is three value functions, tested as values. An
order is checked and worked, in place of the one before it, or refused:

```hgl
export const fn ordered(book: Book, order: Order, mid: i64, limits: Limits) -> Book {
    let outcome = checked(order, mid, book.position, limits)
    if is_err(outcome) {
        return Book(position: book.position, cash: book.cash, working: book.working, last: book.last,
                    status: book.status, refusal: format("#{} {}", order.id, outcome.error.code))
    }
    return Book(position: book.position, cash: book.cash, working: order, last: order.id,
                status: .working, refusal: book.refusal)
}
```

A quote fills the working order where it reaches the limit, a buy at the
ask and a sell at the bid ([ERR-12][errors]):

```hgl
export const fn matched(book: Book, quote: Quote) -> Book {
    let order = book.working
    if order == null { return book }
    let price = if order.quantity > 0 { quote.ask } else { quote.bid }
    let reached = if order.quantity > 0 { price <= order.limit } else { price >= order.limit }
    if !reached { return book }
    return Book(position: book.position + order.quantity, cash: book.cash - order.quantity * price,
                working: null, last: book.last, status: .filled, refusal: book.refusal)
}
```

And an order whose time is up expires:

```hgl
export const fn expired(book: Book) -> Book =>
    Book(position: book.position, cash: book.cash, working: null, last: book.last,
         status: .expired, refusal: book.refusal)
```

The node `book` remembers and is timed, so it is a node. It keeps the
book in `state`, and with each order it accepts, asks its scheduler for a
wake `good_for` later. The wake is asked under a tag, so a later order's
replaces it ([CAP-4][core-capabilities]). A wake alone runs the first
handler, which expires a working order ([TIME-3][temporal],
[TIME-9][temporal]). The second names the inputs it needs valid, so it
runs before the instrument's first order: under the left join below,
`order` is not valid until one arrives ([TIME-3][temporal],
[MAP-8][core-mapping]). Each publishes a `Row`, a flat line of the view
that says what happened since the line before:

```hgl
export fn book(
    mid: i64,
    average: f64,
    spread: i64,
    lot: i64,
    position_limit: i64,
    exposure_limit: i64,
    band_bps: i64,
    good_for: duration,
    order: atomic<Order>,
) -> atomic<Row> {
    inject scheduler
    state held: Book = Book()
    state shown: Book = Book()
    state told: str = ""
    when scheduled() && valid(mid, average, spread) {
        if held.working != null {
            held = expired(held)
            told = news(shown, held)
            shown = held
            if !modified() {
                let row = row_of(quote_at(mid, spread), average, told, shown, held)
                told = ""
                return row
            }
        }
    }
    when valid(mid, average, spread, lot, position_limit, exposure_limit, band_bps, good_for) {
        if modified(order) {
            let limits = Limits(lot: lot, position: position_limit, exposure: exposure_limit, band_bps: band_bps)
            held = ordered(held, order, mid, limits)
            if held.last == order.id { schedule(scheduler, good_for, tag: "expiry") }
        }
        held = matched(held, quote_at(mid, spread))
        let row = row_of(quote_at(mid, spread), average, told, shown, held)
        told = ""
        shown = held
        return row
    }
}
```

A wake and an order can land in one cycle: the first handler expires the
order and does not return, and the second takes the new order. The
first keeps the expiry's news in `told`, and the second's `Row` tells
it before its own, so the one publication of the cycle has both. The
published `Row` holds what the views read; `Book`, with its `Order?`,
stays the node's own.

A test plays an order the market does not reach. It is worked at 1s and
expires at 4s ([TST-7][tests]):

```hgl
test an_order_the_market_does_not_reach_expires {
    fn orders(mid: i64, order: atomic<Order>) -> str =>
        orders_text(instrument(mid, 5, 100, 500, 150000, 25, 3s, order))
    assert eval orders(
        mid: [1s: 10000, 2s: 10010],
        order: [1s: Order(id: 1, instrument: "X", quantity: 100, limit: 9990)],
    ) == [1s: "#1 working", 2s: "#1 working", 4s: "#1 expired"]
}
```

Another plays the collision. Order 1 is good for two seconds, so its
wake comes at 3s, with order 3:

```hgl
test an_expiry_and_an_order_in_one_cycle_are_both_told {
    fn events(mid: i64, order: atomic<Order>) -> str =>
        event_of(instrument(mid, 5, 100, 500, 150000, 25, 2s, order))
    assert eval events(
        mid: [1s: 10000],
        order: [
            1s: Order(id: 1, instrument: "X", quantity: 100, limit: 9990),
            3s: Order(id: 3, instrument: "X", quantity: 100, limit: 9980),
        ],
    ) == [1s: "#1 working", 3s: "#1 expired, #3 working", 5s: "#3 expired"]
}
```

The view's last two columns are written with a directly invoked
anonymous function, which reads the `order` text it closes over
([FN-7][functions], [FN-14][functions]):

```hgl
const fn orders_text(row: Row) -> str {
    let order = if row.last == 0 { "" } else { format("#{} {}", row.last, status_text(row.status)) }
    return (fn(refusal: str) -> str =>
        if refusal == "" { order } else { format("{:<12} {}", order, refusal) })(row.refusal)
}
```

### One instrument

The average is the mean of the last five mids, a rolling window as in
[rolling average](../rolling-average/) ([TYPE-11][types]):

```hgl
const average_over: i64 = 5

/** The mids of the last `average_over` quotes, from the first. */
fn recent(mid: i64) -> rolling_window<i64, average_over, 1> {
    when { return mid }
}
```

A window's size is part of its type, fixed where the program is
compiled, so it is a module constant ([UNIT-13][units]) and not an
argument: a `const` parameter is fixed only when the graph is built
([GEN-8][generics], hgl_spec#501).

An instrument is its book, with the average of its mids:

```hgl
export fn instrument(
    mid: i64,
    spread: i64,
    lot: i64,
    position_limit: i64,
    exposure_limit: i64,
    band_bps: i64,
    good_for: duration,
    order: atomic<Order>,
) -> atomic<Row> =>
    book(mid, mean_of(recent(mid)), spread, lot, position_limit, exposure_limit, band_bps, good_for, order)
```

### The desk

`map` makes a child of `instrument` for each instrument. `mids` and
`orders` are split, each child reading its own key's entry; the limits are
given whole to every child ([MAP-2][core-mapping]). The left join takes
the keys of `mids`, the first split argument, so an instrument has a
child from its first quote, before its first order ([MAP-5][core-mapping],
[MAP-7][core-mapping]):

```hgl
    let mids = market(instruments, seed, volatility, quote_every)
    let orders = by_instrument(traders(beats(order_every), mids, names_of(instruments), seed + 1, reach))
    return map{join: .left}(instrument, mids, spread, lot, position_limit, exposure_limit, band_bps, good_for, orders)
```

The limits go to the children one by one: a struct given as a constant
connection, one `Limits`, is not on the hgraph target yet
(hgl-compiler#449).

The map keeps one child for each name, but `table` and `blotter` visit
the names as they are listed, and the traders draw an instrument from
their count. So `desk_rows` expects at least one instrument, each named
once. Its `expect` lines are checked where the graph is built, before
anything is wired, and the first that fails raises its code
([FN-20][functions], [ERR-5][errors]):

```hgl
) -> dict<str, atomic<Row>>
    expect count_of(names_of(instruments)) > 0 raises "instruments.empty"
    expect distinct(names_of(instruments)) raises "instruments.repeated"
{
```

A test checks that the building fails with each code
([TST-10][tests]):

```hgl
    assert raises("instruments.repeated") {
        eval{length: 2s} day(instruments: ["AAPL": 18750, "AAPL": 18750])
    }
    assert raises("instruments.empty") {
        eval{length: 2s} day(instruments: [])
    }
```

The P&L formatter selects cents for `i64` and dollars for `f64`. The desk
view asks for dollars. The type and the constant field name together select
the formatting branch in the field loop ([CTRL-16][control],
[GEN-7j][generics]).

```hgl
/** Format the P&L column in cents or dollars. */
const fn pnl_text<T>(row: Row) -> str {
    for name in row {
        if T is i64 && name == "pnl" { return format("{}", row.pnl) }
        if T is f64 && name == "pnl" { return format("{:>+10.2f}", dollars(row.pnl)) }
    }
    return ""
}
```

`table` reads the rows entry by entry, in the order the instruments were
given, and lays them out with `format`'s widths and precisions
([FMT-4][core-formatting]):

```hgl
export fn table(rows: dict<str, atomic<Row>>, const names: list<str>) -> str {
    when {
        var text = heading
        var total = 0
        for name in names {
            if valid(rows[name]) {
                let row: Row = rows[name]
                text += line_of(name, row)
                total += row.pnl
            }
        }
        return text + format("{:<6} {:>+58.2f}\n", "total", dollars(total))
    }
}
```

`blotter` joins what happened in the cycle to the rows that changed in
it ([TIME-4][temporal]):

```hgl
export fn blotter(rows: dict<str, atomic<Row>>, const names: list<str>) -> str {
    when {
        var line = ""
        for name in names {
            if modified(rows[name]) {
                let row: Row = rows[name]
                if row.event != "" {
                    if line != "" { line += "; " }
                    line += name + " " + row.event
                }
            }
        }
        if line != "" { return line }
    }
}
```

The entry, `desk`, has a `const` parameter with a default for each knob
([RUN-1][execution]). It writes each table out and gives the blotter as
the run's output ([CRUN-8][core-execution]):

```hgl
export fn desk(
    const instruments: list<tuple<str, i64>> = ["AAPL": 18750, "MSFT": 41520, "TSLA": 25140],
    const seed: i64 = 71,
    const volatility: i64 = 15,
    const spread: i64 = 5,
    const quote_every: duration = 1s,
    const order_every: duration = 1s,
    const reach: i64 = 60,
    const lot: i64 = 100,
    const position_limit: i64 = 500,
    const exposure_limit: i64 = 150000,
    const band_bps: i64 = 25,
    const good_for: duration = 3s,
    const redraw: bool = false,
) -> str {
    let names = names_of(instruments)
    let rows = desk_rows(instruments, seed, volatility, spread, quote_every, order_every, reach,
                         lot, position_limit, exposure_limit, band_bps, good_for)
    shown(table(rows, names), redraw)
    return blotter(rows, names)
}
```

`shown` is a node with no result. It heads each table with the venue
from the run's store and the cycle's time, and writes it to standard
output, flushed so it is seen at once ([CAP-3][core-capabilities],
[CAP-6][core-capabilities], [OUT-1][core-output], [OUT-2][core-output]).
With `redraw`, it first moves the terminal's cursor home and clears the
screen, so a live table changes in place ([LEX-24][source]):

```hgl
fn shown(view: str, const redraw: bool) {
    inject global_state, clock
    cache venue: str = "?"
    start { venue = get(global_state, "venue") }
    when {
        let clear = if redraw { "\u{1b}[H\u{1b}[2J" } else { "" }
        write(format("{}{} {:%H:%M:%S}\n{}\n", clear, venue, clock.evaluation_time, view), flush: true)
    }
}
```

A test checks the table, written as a text block whose last empty line
gives the closing line feed ([LEX-25][source], [TST-5][tests]):

```hgl
test the_desk_view_is_a_table {
    fn view(const instruments: list<tuple<str, i64>>) -> str =>
        table(desk_rows(instruments, 71, 15, 5, 1s, 1s, 60, 100, 500, 150000, 25, 3s), names_of(instruments))
    assert eval{length: 2s} view(instruments: ["AAPL": 18750, "MSFT": 41520]) == [1s: """
                     bid       ask   average    pos    exposure        P&L  order        refused
        AAPL      187.44    187.54    187.49   -400   -74996.00     -20.00  #1 filled
        MSFT      415.30    415.40    415.35      0        0.00      +0.00
        total                                                      -20.00

        """]
}
```

### Backtest and live

The backtest replays eight seconds, and the live desk a minute of the
host clock, quoting twice a second and redrawing in place
([UNIT-14][units], [RUN-3][execution], [RUN-6][execution],
[CRUN-4][core-execution], [CRUN-5][core-execution]):

```hgl
application examples.trading_desk.backtest

use examples.trading_desk::{desk}

inject run_config{length: 8s}
inject global_state
put(global_state, "venue", "SIM")

eval desk()
```

```hgl
application examples.trading_desk.live

use examples.trading_desk::{desk}

inject run_config{length: 60s}
inject global_state
put(global_state, "venue", "LIVE")

run desk(quote_every: 500ms, redraw: true)
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
passed   executable  examples.trading_desk::a_seed_gives_the_same_numbers_every_time
passed   executable  examples.trading_desk::the_market_walks_each_instrument_from_its_open
passed   executable  examples.trading_desk::the_traders_are_seeded_too
passed   executable  examples.trading_desk::each_limit_refuses_with_its_code
passed   executable  examples.trading_desk::a_book_works_an_order_until_it_fills_or_expires
passed   executable  examples.trading_desk::an_order_the_market_does_not_reach_expires
passed   executable  examples.trading_desk::an_order_fills_when_the_quote_reaches_its_limit
passed   executable  examples.trading_desk::a_refusal_leaves_the_working_order_alone
passed   executable  examples.trading_desk::an_expiry_and_an_order_in_one_cycle_are_both_told
passed   executable  examples.trading_desk::the_blotter_says_what_happened
passed   executable  examples.trading_desk::the_names_are_kept_in_order_and_each_once
passed   executable  examples.trading_desk::the_instruments_are_checked_before_the_desk_is_built
passed   executable  examples.trading_desk::the_desk_view_is_a_table
rejection cases: 0 passed, 0 failed
executable cases: 13 passed, 0 failed, 0 not run
```

`--integration` adds a second of the desk on the host clock
([TST-17][tests]):

```console
$ hgl test . --target hgraph --integration
passed   executable  examples.trading_desk::a_seed_gives_the_same_numbers_every_time
passed   executable  examples.trading_desk::the_market_walks_each_instrument_from_its_open
passed   executable  examples.trading_desk::the_traders_are_seeded_too
passed   executable  examples.trading_desk::each_limit_refuses_with_its_code
passed   executable  examples.trading_desk::a_book_works_an_order_until_it_fills_or_expires
passed   executable  examples.trading_desk::an_order_the_market_does_not_reach_expires
passed   executable  examples.trading_desk::an_order_fills_when_the_quote_reaches_its_limit
passed   executable  examples.trading_desk::a_refusal_leaves_the_working_order_alone
passed   executable  examples.trading_desk::an_expiry_and_an_order_in_one_cycle_are_both_told
passed   executable  examples.trading_desk::the_blotter_says_what_happened
passed   executable  examples.trading_desk::the_names_are_kept_in_order_and_each_once
passed   executable  examples.trading_desk::the_instruments_are_checked_before_the_desk_is_built
passed   executable  examples.trading_desk::the_desk_view_is_a_table
passed   executable  examples.trading_desk::the_desk_runs_on_the_host_clock
rejection cases: 0 passed, 0 failed
executable cases: 14 passed, 0 failed, 0 not run
```

Run the backtest. Its output is the blotter, one line for each second in
which something happened to an order:

```console
$ hgl run . --application examples.trading_desk.backtest
1970-01-01T00:00:01.000001Z  "AAPL #1 filled"
1970-01-01T00:00:02.000001Z  "MSFT #2 working"
1970-01-01T00:00:03.000001Z  "AAPL refused #3 order.position"
1970-01-01T00:00:04.000001Z  "MSFT refused #4 order.exposure"
1970-01-01T00:00:05.000001Z  "AAPL #5 filled; MSFT #2 expired"
1970-01-01T00:00:06.000001Z  "AAPL refused #6 order.lot"
1970-01-01T00:00:07.000001Z  "AAPL refused #7 order.band"
ran examples.trading_desk.backtest on hgraph: 7 publications
```

AAPL's first order sells 400 and fills at once. Its third would take the
position past 500. MSFT's fourth, 400 shares at about $415, would be over
$150,000 of exposure. MSFT's second order rests at its limit for three
seconds and expires.

Before the blotter, the terminal shows the desk view, one table each
second. `hgl run` passes what the program writes to its own standard
error, not its standard output (hgl-compiler#1896), so these tables are
not part of the checked output above; the test
`the_desk_view_is_a_table` checks the first of a smaller desk. The first
four seconds:

```console no-run
$ hgl run . --application examples.trading_desk.backtest --config length=5s
SIM 00:00:01
             bid       ask   average    pos    exposure        P&L  order        refused
AAPL      187.44    187.54    187.49   -400   -74996.00     -20.00  #1 filled
MSFT      415.30    415.40    415.35      0        0.00      +0.00
TSLA      251.50    251.60    251.55      0        0.00      +0.00
total                                                      -20.00

SIM 00:00:02
             bid       ask   average    pos    exposure        P&L  order        refused
AAPL      187.46    187.56    187.50   -400   -75004.00     -28.00  #1 filled
MSFT      415.43    415.53    415.42      0        0.00      +0.00  #2 working
TSLA      251.49    251.59    251.54      0        0.00      +0.00
total                                                      -28.00

SIM 00:00:03
             bid       ask   average    pos    exposure        P&L  order        refused
AAPL      187.37    187.47    187.47   -400   -74968.00      +8.00  #1 filled    #3 order.position
MSFT      415.45    415.55    415.44      0        0.00      +0.00  #2 working
TSLA      251.54    251.64    251.56      0        0.00      +0.00
total                                                       +8.00

SIM 00:00:04
             bid       ask   average    pos    exposure        P&L  order        refused
AAPL      187.38    187.48    187.46   -400   -74972.00      +4.00  #1 filled    #3 order.position
MSFT      415.51    415.61    415.47      0        0.00      +0.00  #2 working   #4 order.exposure
TSLA      251.53    251.63    251.56      0        0.00      +0.00
total                                                       +4.00

1970-01-01T00:00:01.000001Z  "AAPL #1 filled"
1970-01-01T00:00:02.000001Z  "MSFT #2 working"
1970-01-01T00:00:03.000001Z  "AAPL refused #3 order.position"
1970-01-01T00:00:04.000001Z  "MSFT refused #4 order.exposure"
ran examples.trading_desk.backtest on hgraph: 4 publications
```

### Try this

Each knob is an `--arg` of `desk` ([RUN-2][execution]), and the run's
length a `--config` ([RUN-6][execution]):

| Knob | Default | What it is |
| --- | --- | --- |
| `instruments` | `["AAPL": 18750, "MSFT": 41520, "TSLA": 25140]` | Each name and its opening mid, in cents |
| `seed` | `71` | The market's seed; the traders' is one more |
| `volatility` | `15` | The most a mid moves in one quote, in cents |
| `spread` | `5` | Cents from the mid to the bid and to the ask |
| `quote_every` | `1s` | How often the market quotes |
| `order_every` | `1s` | How often the traders send an order |
| `reach` | `60` | The furthest a limit is from the mid, in cents |
| `lot` | `100` | An order is for whole lots of this many |
| `position_limit` | `500` | The largest position, long or short |
| `exposure_limit` | `150000` | The largest exposure, long or short, in dollars |
| `band_bps` | `25` | The furthest a limit may be from the mid, in basis points |
| `good_for` | `3s` | How long an order is worked before it expires |
| `redraw` | `false` | Clear the screen before each table |
| `--config length` | `8s` | How long the backtest runs |

Raise the limits, and AAPL's third order fills and MSFT's fourth is
worked:

```console
$ hgl run . --application examples.trading_desk.backtest --arg position_limit=1000 --arg exposure_limit=300000
1970-01-01T00:00:01.000001Z  "AAPL #1 filled"
1970-01-01T00:00:02.000001Z  "MSFT #2 working"
1970-01-01T00:00:03.000001Z  "AAPL #3 filled"
1970-01-01T00:00:04.000001Z  "MSFT #4 working"
1970-01-01T00:00:05.000001Z  "AAPL #5 filled"
1970-01-01T00:00:06.000001Z  "AAPL refused #6 order.lot"
1970-01-01T00:00:07.000001Z  "AAPL refused #7 order.band; MSFT #4 expired"
ran examples.trading_desk.backtest on hgraph: 7 publications
```

Narrow the band to 5 basis points, and most limits are too far from the
mid:

```console
$ hgl run . --application examples.trading_desk.backtest --arg band_bps=5
1970-01-01T00:00:01.000001Z  "AAPL refused #1 order.band"
1970-01-01T00:00:02.000001Z  "MSFT refused #2 order.band"
1970-01-01T00:00:03.000001Z  "AAPL #3 filled"
1970-01-01T00:00:04.000001Z  "MSFT refused #4 order.exposure"
1970-01-01T00:00:05.000001Z  "AAPL refused #5 order.band"
1970-01-01T00:00:06.000001Z  "AAPL refused #6 order.lot"
1970-01-01T00:00:07.000001Z  "AAPL refused #7 order.band"
ran examples.trading_desk.backtest on hgraph: 7 publications
```

Make orders good for two seconds, and MSFT's second order expires in
the cycle its fourth is worked. The blotter says both, the expiry first:

```console
$ hgl run . --application examples.trading_desk.backtest --arg good_for=2s --arg exposure_limit=300000
1970-01-01T00:00:01.000001Z  "AAPL #1 filled"
1970-01-01T00:00:02.000001Z  "MSFT #2 working"
1970-01-01T00:00:03.000001Z  "AAPL refused #3 order.position"
1970-01-01T00:00:04.000001Z  "MSFT #2 expired, #4 working"
1970-01-01T00:00:05.000001Z  "AAPL #5 filled"
1970-01-01T00:00:06.000001Z  "AAPL refused #6 order.lot; MSFT #4 expired"
1970-01-01T00:00:07.000001Z  "AAPL refused #7 order.band"
ran examples.trading_desk.backtest on hgraph: 7 publications
```

Another seed is another day:

```console
$ hgl run . --application examples.trading_desk.backtest --arg seed=7
1970-01-01T00:00:01.000001Z  "TSLA #1 working"
1970-01-01T00:00:02.000001Z  "MSFT #2 filled"
1970-01-01T00:00:03.000001Z  "TSLA refused #3 order.lot"
1970-01-01T00:00:04.000001Z  "AAPL #4 working; TSLA #1 expired"
1970-01-01T00:00:05.000001Z  "AAPL refused #5 order.lot"
1970-01-01T00:00:06.000001Z  "AAPL refused #6 order.lot"
1970-01-01T00:00:07.000001Z  "AAPL #4 expired; TSLA #7 working"
ran examples.trading_desk.backtest on hgraph: 7 publications
```

More to try: your own instruments,
`--arg 'instruments=["IBM": 22410, "NVDA": 13480]'`; a calm or a wild
market, `--arg volatility=0` or `--arg volatility=60`; a longer day, `--config length=60s`; a
busier one, `--arg order_every=500ms`, where the beat before the first
quote sends no order. A seed of `0` stays at `0`: use one from 1.

Each name is listed once. A name listed twice, or no instrument,
`--arg 'instruments=[]'`, fails the run before the desk is built: the
code, `instruments.repeated` or `instruments.empty`, goes to standard
error, and there is no blotter:

```console
$ hgl run . --application examples.trading_desk.backtest --arg 'instruments=["AAPL": 18750, "AAPL": 18750]'
? 1
```

### Live

Run the live desk in a terminal. It quotes twice a second, and the table
changes in place; when the run ends, the blotter is printed. The times
are the host's, so this is not checked. The last screen of four seconds:

```console no-run
$ hgl run . --application examples.trading_desk.live --config length=4s
LIVE 14:35:22
             bid       ask   average    pos    exposure        P&L  order        refused
AAPL      187.61    187.71    187.53   -400   -75064.00     -80.00  #1 filled    #3 order.position
MSFT      415.37    415.47    415.50      0        0.00      +0.00  #2 working
TSLA      251.69    251.79    251.66      0        0.00      +0.00
total                                                      -80.00

2026-12-18T14:35:19.566755Z  "AAPL #1 filled"
2026-12-18T14:35:20.566755Z  "MSFT #2 working"
2026-12-18T14:35:21.566755Z  "AAPL refused #3 order.position"
ran examples.trading_desk.live on hgraph: 3 publications
```

The seed is the backtest's, so the traders draw what they drew there:
each order's instrument, side and size, and how far its limit is from
the mid. The market moves twice as often, so the mid an order meets can
differ, and with it the limit, the checks and the fills. The first AAPL
sell is 13 cents under the mid in both: 18736 cents in the backtest,
where the mid at 1s is 18749, and 18738 live, where it is 18751.

Any knob works live too: `--arg quote_every=100ms`, or
`--config length=5m`.

### Left out

- The window's size as an argument: a window is sized where the program
  is compiled (hgl_spec#501). Change `average_over` in `desk.hgl`.
- The limits as one constant `Limits` given to every child: they go one
  by one (hgl-compiler#449).
- The tables in the checked output of `hgl run` (hgl-compiler#1896).
- `len` of a list (hgl-compiler#1337): `count_of` counts with a loop.

[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[source]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-capabilities]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[core-formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
[core-lists]: https://github.com/hhenson/hgl_core/blob/main/spec/list-operations.md
[core-mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[core-output]: https://github.com/hhenson/hgl_core/blob/main/spec/output.md
