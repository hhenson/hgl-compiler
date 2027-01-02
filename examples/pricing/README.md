# Pricing

A fair price from a two-sided quote, kept current as the market moves.

## Problem

A market maker quotes around a fair price. Here the fair price is the mid
of the best bid and the best ask, moved by a skew given in basis points.
The bid and the ask arrive separately, each when it changes, and the skew
is set on its own. The price follows all three, and none is shown until
both sides of the market are known. The market maker also watches how wide
the market has been: the widest spread seen so far, published each time it
grows.

## Features

- A struct, `Quote` ([TYPE-3][types]).
- Value functions, `const fn` ([FN-1][functions]), lifted onto connections
  in a graph ([FN-6][functions]).
- A constant that a value function gives ([UNIT-13][units]), and two structs
  compared whole ([OPS-2][core-scalar]).
- A graph that composes them ([FN-2][functions]).
- A node that remembers: `state` kept from one evaluation to the next
  ([FN-2][functions], [TIME-3][temporal], [TIME-5][temporal],
  [TIME-6][temporal]).
- One calculation for each entry of a dictionary, with an input they all share
  ([MAP-2][mapping]), and a join that keeps the entries of the first of two
  ([MAP-5][mapping]).
- A failed division that `capture` takes, so that the run goes on
  ([ERR-7][errors], [ERR-8][errors]).
- A source that replays values a step apart ([SOURCE-1][sources],
  [SOURCE-2][sources]).
- Tests of value code ([TST-3][tests]) and of a graph with `assert eval`
  over dense traces ([TST-5][tests], [TST-6][tests]).
- An application that runs a simulation ([UNIT-14][units],
  [RUN-1][execution], [RUN-3][execution]), gives its entry a function
  ([FN-17][functions]), and has an argument replaced from the command line
  ([RUN-2][execution]).

## How it works

`pricing.hgl` is the module `examples.pricing`; `backtest.hgl` is an
application that runs it.

A quote is two prices. A struct is nominal and its fields are public
([TYPE-3][types]):

```hgl
struct Quote {
    bid: f64
    ask: f64
}
```

A read of a field that the struct has not is rejected ([EXPR-7][expressions]).
With this line at the end of `pricing.hgl`,

```hgl no-run
const fn half_bid(quote: Quote) -> f64 => quote.bdi / 2.0
```

`hgl check .` names the field that was probably meant:

```text
error[name/member.unknown]: `Quote` has no field `bdi`
    ...
    = rule EXPR-7
    = `Quote` has a field `bid`
```

The arithmetic is in value functions. A `const fn` takes ordinary values
and gives one ([FN-1][functions]); it knows nothing of time:

```hgl
const fn mid_of(quote: Quote) -> f64 => (quote.bid + quote.ask) / 2.0
```

```hgl
const fn spread_bps_of(quote: Quote) -> f64 => (quote.ask - quote.bid) / mid_of(quote) * 10000.0
```

```hgl
const fn shifted(price: f64, bps: f64) -> f64 => price + price * bps / 10000.0
```

A value function can give a struct too, and a constant can be what one
gives ([UNIT-13][units]). It is worked out once:

```hgl
const fn around(mid: f64, half_spread: f64) -> Quote => Quote(bid: mid - half_spread, ask: mid + half_spread)
```

```hgl
const OPENING: Quote = around(100.0, half_spread: 1.0)
```

Two quotes are equal where both prices are ([OPS-2][core-scalar]):

```hgl
const fn has_moved(quote: Quote) -> bool => quote != OPENING
```

`fair` is a graph: its body has no node-only construct, so it describes
how the pieces connect and runs nothing itself ([FN-2][functions]):

```hgl
export fn fair(bid: f64, ask: f64, skew_bps: f64) -> f64 {
    let market = Quote(bid: bid, ask: ask)
    return shifted(mid_of(market), skew_bps)
}
```

`market` is a quote made of connections: its `bid` is the `bid` given, its
`ask` the `ask`, and no node is made ([TYPE-5][types]).

`mid_of` and `shifted` are value functions given connections, so each is
lifted: it becomes a node that calls the function with the current values
each time an input ticks, and publishes the result ([FN-6][functions]). A
lifted call is made only once each input it needs is valid, a quote where
both its sides are ([FN-11][functions]): so the first mid waits for both,
and each later tick of either gives a new one. `shifted` reprices on a new
mid and on a new skew alike.

A venue switch selects both sides of the market. `venue_mid` starts with the
primary bid and ask. While the backup venue is selected, each binding follows
its corresponding backup feed ([CTRL-4][sources], [CTRL-14][sources]).

```hgl
    if backup {
        best_bid = backup_bid
        best_ask = backup_ask
    }
```

Where each venue's feed is a quote already, the switch gives the whole one.
On a change of venue the selected quote ticks with both the sides it holds
([CTRL-13][sources]).

```hgl
/** The quote of the selected venue. Both of its sides change venue in one tick. */
export fn venue_quote(backup: bool, primary: Quote, secondary: Quote) -> Quote =>
    if backup { secondary } else { primary }
```

A session can also keep the venue it opens with. The result is a `ref Quote`,
so the node names the venue's quote and readers follow that quote directly
([FN-16][functions]). `last_modified(out.bid)` is null until the node has named
one, so a later selection changes nothing ([TIME-9][temporal]).

```hgl
/** The quote of the venue selected first, for the whole session. A later selection changes nothing. */
export fn opening_venue_quote(backup: bool, primary: Quote, secondary: Quote) -> ref Quote {
    inject out
    when modified(backup) && valid(backup) {
        if last_modified(out.bid) == null {
            if backup { out = secondary } else { out = primary }
        }
    }
}
```

```hgl
test the_opening_venue_is_kept {
    assert eval opening_venue_mid(
        backup: [false, true, _],
        primary: [Quote(bid: 99.0, ask: 101.0), _, delta<Quote>(bid: 99.5)],
        secondary: [Quote(bid: 98.0, ask: 104.0)],
    ) == [100.0, _, 100.25]
}
```

Where a feed gives one price, the result is a `ref f64`. `valid(out)` says
whether the node has named a venue ([TIME-10][temporal]). This runs on both
hgraph and hgl-rust. hgl-rust has references to scalars and enums alone so far,
and to a `?` of either but `str?`, such as `ref i64?`.

```hgl
/** The price of the venue selected first, of two feeds that give one price each. */
export fn opening_price(backup: bool, primary: f64, secondary: f64) -> ref f64 {
    inject out
    when modified(backup) && valid(backup) {
        if !valid(out) {
            if backup { out = secondary } else { out = primary }
        }
    }
}

# FN-16, TIME-10: readers follow the primary's price, and not the backup's.
test the_opening_price_follows_its_venue {
    assert eval opening_price(
        backup:    [false, true,     _],
        primary:   [100.0,    _, 100.5],
        secondary: [ 99.0, 98.0,     _],
    ) ==           [100.0,    _, 100.5]
}
```

A `ref f64` parameter can also sample a field of a quote selected from a
dictionary by key: switching the active venue leaves the saved reference
following the opening venue's entry ([FN-16][functions], [END-10][core-endpoints]).
This runs on both hgraph and hgl-rust.

```hgl
/** Saves the bid of the venue active when `take` ticks. */
fn saved_bid(take: bool, ref price: f64) -> ref f64 {
    when modified(take) && valid(take) { return price }
}

/** Keeps following the opening venue's bid from a book of venue quotes across a key switch. */
export fn opening_venue_bid(take: bool, venue: str, book: dict<str, Quote>) -> f64 =>
    saved_bid(take, book[venue].bid)

# FN-16, END-10: switching `venue` leaves the saved bid following the opening venue's entry.
test the_opening_venue_bid_stays_with_its_venue {
    assert eval opening_venue_bid(
        take:  [true, _, _],
        venue: ["XNYS", "XLON", _],
        book:  [
            {"XNYS": Quote(bid: 99.0, ask: 101.0), "XLON": Quote(bid: 98.0, ask: 102.0)},
            _,
            delta<dict<str, Quote>>(updated: {"XNYS": delta<Quote>(bid: 99.5)}),
        ],
    ) == [99.0, _, 99.5]
}
```

The venues' prices can also arrive as one dictionary, which holds only the
venues that show a price. `all_valid(prices)` admits the entries it holds,
and does not say that a given venue is among them. So the read of one takes
its form from its place: an `err` for a `result`, and null for an `f64?`
([ERR-14][errors], [TIME-1][temporal]).

```hgl
/** The primary venue's price, or the backup's while the primary shows none; null while neither does. */
export fn price_from_either(prices: dict<str, f64>) -> f64? {
    when all_valid(prices) {
        let primary: result<f64, error> = prices["XNYS"]
        if is_ok(primary) { return primary.value }
        return prices["XLON"]
    }
}
```

Another feed gives each quote as a `result`, a good quote or a failure.
`ok` makes a quote joined from two sides fit it. A success holds a whole
quote, so with only a bid there is no result yet, and no failure either
([ERR-2][errors], [ERR-15][errors]):

```hgl
/** The spread of each good quote of a feed, in basis points; a failed quote gives none. */
export fn quoted_spread_bps(quote: result<Quote, error>) -> f64 {
    when {
        if is_ok(quote) { return spread_bps_of(quote.value) }
    }
}

/** The spread of a market whose sides arrive apart. */
export fn joined_spread_bps(bid: f64, ask: f64) -> f64 => quoted_spread_bps(ok(Quote(bid: bid, ask: ask)))
```

```hgl
test a_quote_in_part_is_no_success_yet {
    assert eval joined_spread_bps(bid: [99.0, _, 98.0], ask: [_, 101.0, 102.0]) == [_, 200.0, 400.0]
}
```

The widest spread is different: it depends on every quote so far, not
only the latest. A function that remembers is a node, written by hand. A
body with `state` or a `when` is one ([FN-2][functions]):

```hgl
export fn widest_spread_bps(bid: f64, ask: f64) -> f64 {
    state widest: f64 = 0.0
    when {
        let spread = spread_bps_of(Quote(bid: bid, ask: ask))
        if spread > widest {
            widest = spread
            return widest
        }
    }
}
```

`state` comes before the hooks, and its value is kept from one evaluation
to the next ([TIME-5][temporal], [TIME-6][temporal]). A `when` with no
selector wakes on every input, and runs only where every input is valid
([TIME-3][temporal]). Inside it, the quote is one of values, and
`spread_bps_of` is called with it, as any value function is. The node
publishes only when it returns a value, so a spread no wider than the last
adds no tick ([FN-7][functions]).

A source publishes values it makes itself. A body with a `yield` is one
([SOURCE-1][sources]); `yield every: value` publishes `value` `every`
after the last publication, or after the start ([SOURCE-2][sources]):

```hgl
export fn ticks(const values: list<f64>, const every: duration = 1s) -> f64 {
    for value in values {
        yield every: value
    }
}
```

A `state` keeps its value from one `yield` to the next, so a source can count
what it has published ([SOURCE-1][sources], [TIME-6][temporal]). This runs on
both hgraph and hgl-rust.

```hgl
/** The number of each quote request, `every` apart, until `count` are sent. */
export fn requests(const count: i64, const every: duration = 1s) -> i64 {
    state sent: i64 = 0
    while sent < count {
        sent += 1
        yield every: sent
    }
}

# SOURCE-1, SOURCE-2: `sent` keeps its value from one `yield` to the next.
test each_request_has_the_next_number {
    assert eval requests(count: 3, every: 1us) == [_, 1, 2, 3]
}
```

`session` replays a market: a bid each second, an ask every two, and a
fixed skew. It takes the pricing function too, so another one can be
replayed over the same quotes ([FN-17][functions]). A function and a
`const` are both fixed when the graph is built, so `session` can be the
entry of a run ([RUN-1][execution]):

```hgl
export fn session(
    price: fn(f64, f64, f64) -> f64,
    const bids: list<f64>,
    const asks: list<f64>,
    const skew_bps: f64 = 0.0,
) -> f64 {
    return price(ticks(bids), ticks(asks, every: 2s), skew_bps)
}
```

Outside an `eval`, a test is value code, and calls value functions
directly ([TST-3][tests]):

```hgl
test a_value_function_is_called_with_values {
    const expected_mid: f64 = 100.0
    assert mid_of(Quote(bid: 99.0, ask: 101.0)) == expected_mid
    assert shifted(100.0, bps: 50.0) == 100.5
}
```

In private HTML documentation, the test's comment links to `expected_mid`
inside that test ([SDOC-8][source-docs]). The comment on `shifted` has a
runnable fence indented under `Examples:` and a display-only fence at the
heading's margin after a prose paragraph ([SDOC-3][source-docs], [SDOC-9][source-docs]).

`assert eval` runs a graph over traces written out: one cell a cycle, `_`
where an input does not tick ([TST-5][tests], [TST-6][tests]). There is no
price in the first cycle, which has a bid and no ask; the third has a new
bid, the fourth a new skew:

```hgl
test the_price_waits_for_both_sides {
    assert eval fair(
        bid:      [99.0,     _, 100.0,        _],
        ask:      [   _, 101.0,     _,        _],
        skew_bps: [ 0.0,     _,     _,     50.0],
    ) ==          [   _, 100.0, 100.5, 101.0025]
}
```

The spread is 200 basis points, then 100, then 400; the second is no
wider, and leaves a `_`:

```hgl
test the_widest_spread_is_published_when_it_grows {
    assert eval widest_spread_bps(bid: [99.0, 99.5, 98.0], ask: [101.0, 100.5, 102.0]) == [200.0, _, 400.0]
}
```

The application runs `session` as a simulation: `eval` runs the cycles
one after another in logical time, without waiting, until nothing is
scheduled ([UNIT-14][units], [RUN-3][execution]). It gives `fair` as the
pricing function:

```hgl
application examples.pricing.backtest

use examples.pricing::{fair, session}

eval session(price: fair, bids: [99.0, 99.5, 100.0, 100.5], asks: [101.0, 101.5])
```

The previous close and its venue can supply an opening reference before
live quotes arrive. The graph publishes this configured pair once at
startup. [FN-3][functions]

```hgl
/** The previous close and its venue, available once as a session opens. */
export fn opening_reference(const previous_close: f64, const venue: str) -> tuple<f64, str> =>
    (previous_close, venue)

test the_opening_reference_publishes_once {
    assert eval opening_reference(previous_close: 100.0, venue: "XNYS") == [(100.0, "XNYS")]
}
```

A feed that has no previous close yet publishes a null reference. The
pair and the null are one connection of `tuple<f64, str>?`, and a test
against null publishes on each tick, the null among them
([TYPE-14, TYPE-15][types]).

```hgl
/** Whether a feed has a reference: the previous close and its venue, or null while none is known. */
export fn has_reference(reference: tuple<f64, str>?) -> bool => reference != null

test an_unknown_reference_is_told_from_a_known_one {
    let known: tuple<f64, str>? = (100.0, "XNYS")
    assert eval has_reference(reference: [null, known, null]) == [false, true, false]
}
```

The optional pair can also be a field of a feed's struct. A graph selects
the field from the struct's connection and gives it to `has_reference`
([TYPE-9, TYPE-14][types]).

```hgl
/** What a feed gives for one instrument: its symbol, and its reference, or null while none is known. */
struct Listing {
    symbol: str
    reference: tuple<f64, str>?
}

/** Whether a listing has a reference yet. */
export fn listing_has_reference(listing: Listing) -> bool => has_reference(listing.reference)

test a_listing_shows_whether_its_reference_is_known {
    assert eval listing_has_reference(listing: [
        Listing(symbol: "VOD", reference: null),
        Listing(symbol: "VOD", reference: (100.0, "XNYS")),
        Listing(symbol: "VOD", reference: null),
    ]) == [false, true, false]
}
```

Each mark of a pair is measured from that opening reference. `map` splits
the marks and gives the whole pair to each child, whose parameter may also
be null ([MAP-2][core-mapping], [TYPE-14][types]).

```hgl
/** How far a mark is from the previous close, or zero while there is none. */
const fn moved_from(mark: f64, reference: tuple<f64, str>?) -> f64 =>
    if reference == null { 0.0 } else { mark - reference[0] }

/** How far each of two marks is from the close that a session opens with. */
export fn opening_moves(marks: list<f64, 2>, const previous_close: f64, const venue: str) -> list<f64, 2> =>
    map(moved_from, marks, opening_reference(previous_close, venue))

test each_mark_is_measured_from_the_opening_reference {
    assert eval opening_moves(marks: [[101.0, 98.0], [100.5, 100.0]], previous_close: 100.0, venue: "XNYS")
        == [[1.0, -2.0], [0.5, 0.0]]
}
```

A feed can update that pair as one delta of a struct. The delta's pair
compares with a pair written out, which is read as the pair's own type
([TYPE-16][types], [OPS-2][core-scalar]).

```hgl
/** A feed's reference: the previous close and its venue as one pair. */
struct Reference {
    pair: tuple<f64, str>
}

test an_update_to_the_reference_pair_is_recognised {
    let update = delta<Reference>(pair: (100.0, "XNYS"))
    assert update.pair == (100.0, "XNYS")
    assert update.pair != (100.0, "XLON")
}
```

The change of a tuple says two things: `updated` has each position's new
value, null where it has none, and `removed` the positions that lost
theirs ([TYPE-16][types]). So a feed that withdraws its close is told from
one that changes only the venue:

```hgl
/** What an update did to the previous close: its new value, or null where the feed withdrew it. */
export fn close_update(reference: tuple<f64, str>) -> f64? {
    when modified(reference) {
        let change = delta_value(reference)
        let close = change.updated[0]
        if close != null { return close }
        for position in change.removed { if position == 0 { return null } }
    }
}
```

```hgl
test a_withdrawn_close_is_told_from_one_left_alone {
    assert eval close_update(reference: [
        (100.0, "XNYS"), delta<tuple<f64, str>>(updated: (null, "XLON")), delta<tuple<f64, str>>(removed: {0,})
    ]) == [100.0, _, null]
}
```

When a feed supplies two marks in chronological order, `[-1]` selects the
latest mark each time it changes ([EXPR-7][expressions]).

```hgl
export fn latest_mark(marks: list<f64, 2>) -> f64 => marks[-1]
```

Where the marks come from two feeds, a display that is switched on starts
with the marks already held ([CTRL-2][sources]).

```hgl
/** The latest of two marks fed one by one, while `shown`. */
export fn shown_mark(shown: bool, previous: f64, latest: f64) -> f64 {
    let marks: list<f64, 2> = [previous, latest]
    if shown { latest_mark(marks) }
}
```

The feed can update a mark and set the displayed depth in one delta.
An update at or beyond that depth fails with `value.index_out_of_range`
([TYPE-16][types]).

```hgl
fn resize_marks(slot: i64, mark: f64, depth: i64) -> list<f64> {
    when { return delta<list<f64>>(updated: {slot: mark}, size_modified: depth) }
}
```

A reader of the marks finds the new depth in their change. It is null where a
mark moved and the depth did not ([TYPE-16][types]). It runs on both hgraph and
hgl-rust.

```hgl
fn depth_changes(marks: list<f64>) -> i64 {
    when modified(marks) {
        let depth = delta_value(marks).size_modified
        if depth != null { return depth }
    }
}
```

A user can select which displayed mark to follow. The position is a feed of
its own, and one below zero counts from the current depth. A position the list
does not have gives no price until the list reaches it
([EXPR-7][expressions]).

```hgl
export fn displayed_mark(marks: list<f64>, position: i64) -> f64 => marks[position]
```

Feeds that quote whole ticks can convert the count before applying the tick
size. The conversion lifts onto the feed ([OPS-6][core-scalar], [FN-6][functions]).

```hgl
export fn price_from_ticks(ticks: i64) -> f64 => convert<f64>(ticks) * 0.125
```

Venues do not share a tick size. The table of them is no feed: it is known
when the program is compiled, so it is a generic argument, a dictionary in
braces ([GEN-8][generics], [EXPR-9][expressions]). A value of another type,
or a venue written twice, is rejected at compile time.

```hgl
/** A price in whole points as ticks of its venue. How many ticks a point has is fixed when the program is compiled. */
const fn in_ticks<const per_point: dict<str, i64>>(points: i64, venue: str) -> i64 => points * per_point[venue]

/** A price in the ticks of the venue it comes from: a cent in New York, an eighth in London. */
export fn venue_ticks(points: i64, venue: str) -> i64 => in_ticks<{"XNYS": 100, "XLON": 8}>(points, venue)
```

A scalar node in `gated_ticks.hgl` applies a fixed tick adjustment while
the market is open, on both hgraph and hgl-rust. The open flag is passive. Its value admits a price tick
without waking the node itself ([TIME-3][temporal], [TIME-4][temporal]).

```hgl
fn approved_tick(price: i64, open: bool, const adjustment: i64) -> i64 {
    when modified(price) && valid(price, open) { if open { return price + adjustment } }
}
```

On hgraph, `checked_tick` in the same file withdraws the quote when the
adjusted price falls to zero or below. A second rejected tick leaves
readers asleep ([TIME-7][temporal]).

In `market`, a venue can keep quoting a bid while withdrawing the ask.
Only a change to the ask wakes `offer_available` on either target
([TIME-3][temporal], [TIME-7][temporal]).

On hgraph, `answered` gives a `Market?`: one side of a quote, or null where
the venue is closed. A reader guards the field it needs, and an ask that was
never quoted gives nothing rather than zero ([TYPE-9][types],
[TIME-9][temporal]).

```hgl
fn best_bid(quote: Market?) -> i64 {
    when valid(quote.bid) { return quote.bid }
}
```

The same price rule works for a single tick and for every tick in a trace
([FN-6][functions]). The test checks both forms on a price at the threshold.

```hgl
const fn tick_label(price: i64) -> str =>
    if price > 100 { "high" } else { "regular" }
```

A backup venue is of use while it shows the same market as the primary one.
Either may withdraw its quote, which is then null. The comparison waits while
a quote has only one of its sides, and two withdrawn quotes are equal
([OPS-2][core-scalar], [FN-11][functions], [TIME-9][temporal]). It runs on
hgraph.

```hgl
/** Whether two venues show the same market. A venue that withdraws its quote shows null. */
export fn same_market(primary: Quote?, backup: Quote?) -> bool => primary == backup

test two_venues_are_compared_once_their_quotes_are_whole {
    assert eval same_market(
        primary: [delta<Quote>(bid: 99.0), delta<Quote>(ask: 101.0), null, _],
        backup: [Quote(bid: 99.0, ask: 101.0), _, _, null],
    ) == [_, true, false, true]
}
```

A desk can keep a setting in the run's store, where each part of a program
finds it. A graph that injects `global_state` puts a value there, and reads
it, as the graph is built, before any node starts ([FN-9][functions],
[TIME-12][temporal]). `opening_scale.hgl` does so on both hgraph and hgl-rust.

```hgl
/** Prices in the units of a desk. The scale is put in the run's store once, as the graph is built. */
export fn desk_prices(price: f64, const lot: f64) -> f64 {
    inject global_state
    put(global_state, "scale", lot)
    return rescaled(price, get<f64>(global_state, "scale"))
}
```

A source can read the store too, and write to the run's log, each time its body
goes on ([SOURCE-1][sources]). This one runs on both as well.

```hgl
/** A reference price, `every` apart, in the units that the graph around it put in the store. */
fn references(const price: f64, const count: i64, const every: duration) -> f64 {
    inject global_state, logger
    for k in 0..<count {
        let scale: f64 = get(global_state, "scale")
        log_debug(logger, format("reference {}", k))
        yield every: price * scale
    }
}
```

A trade carries a size and an indication names a venue. Both carry a price.
Each tick of `atomic<Mark>` supplies the whole trade or indication, so
`marked_price` can read the price even as the source changes from one kind
of mark to the other ([TYPE-3][types], [TYPE-9][types]).

A trade has a size and an indication has none. The cast in `trade_size` gives a
trade or `null`, so the function checks for `null` before reading the size
([EXPR-34][expressions]). It runs on hgraph, and not yet on hgl-rust.

```hgl
abstract struct Mark { price: f64 }
struct Trade : Mark { size: i64 }
struct Indication : Mark { venue: str }

# EXPR-34: an indication has no trade size.
const fn trade_size(mark: Mark) -> i64? {
    let trade = mark as Trade
    if trade == null { return null }
    return trade.size
}

fn marked_price(mark: atomic<Mark>) -> f64 {
    when { return mark.price }
}
```

`notional` takes any mark, and needs the size of a trade. A graph keeps the
struct that a connection was given ([TIME-9a][temporal]), and `map` gives
each call one entry of the dictionary ([CTRL-7][sources]). Every entry of
`marks` is a `Trade`, so the cast gives the trade, and the table holds
what each venue's last trade was worth:

```hgl
fn notional(mark: Mark) -> f64 {
    let trade = mark as Trade
    if trade == null { return 0.0 }
    return trade.price * convert<f64>(trade.size)
}

/** What the last trade of each venue was worth. */
export fn traded_value(new_york: Trade, london: Trade) -> dict<str, f64> {
    let marks: dict<str, Mark> = {"XNYS": new_york, "XLON": london}
    return map(notional, marks)
}
```

`checked_trade` calls `notional` through `capture`. A change to size alone
updates the value from 5000 to 2000 even though only `Trade` declares size
([TIME-9a][temporal]).

A desk prices many instruments with one skew. `map` runs `shifted` once for
each entry of `mids`, with that entry's mid and the skew they all share
([MAP-2][mapping]). A new mid reprices its own instrument, a new skew reprices
all of them, and an instrument that leaves `mids` leaves the prices
([MAP-7][mapping]). This runs on both hgraph and hgl-rust.

```hgl
/** The fair price of each instrument: its own mid, moved by the skew that all of them share. */
export fn fair_prices(mids: dict<str, f64>, skew_bps: f64) -> dict<str, f64> => map(shifted, mids, skew_bps)

# MAP-2, MAP-7: a new mid moves one price, a new skew moves all, and a price goes with its instrument.
test one_skew_moves_every_instrument {
    assert eval fair_prices(
        mids: [
            {"VOD": 100.0, "BP": 200.0},
            delta<dict<str, f64>>(updated: {"VOD": 300.0}),
            _,
            delta<dict<str, f64>>(removed: {"BP",}),
        ],
        skew_bps: [50.0, _, 100.0, _],
    ) == [
        {"VOD": 100.5, "BP": 201.0},
        delta<dict<str, f64>>(updated: {"VOD": 301.5}),
        {"VOD": 303.0, "BP": 202.0},
        delta<dict<str, f64>>(removed: {"BP",}),
    ]
}
```

A desk can also set a skew for one instrument. `.left` joins the mids with
these skews: each instrument that has a mid has a price, and a skew for one
that has none starts nothing ([MAP-5][mapping]). Until an instrument has a skew
of its own, that input is not valid, and the price is the mid
([MAP-8][mapping]). This runs on both targets too.

```hgl
# MAP-5, MAP-8: with `.left` the mids alone say which instruments have a price.
/** A mid moved by the instrument's own skew, or as it is while there is none. */
fn own_skew(mid: f64, skew_bps: f64) -> f64 {
    when valid(mid) {
        if valid(skew_bps) { return shifted(mid, skew_bps) }
        return mid
    }
}

/** The fair price of each instrument, by a skew of its own where the desk has set one. */
export fn prices_by_own_skew(mids: dict<str, f64>, skews_bps: dict<str, f64>) -> dict<str, f64> =>
    map{join: .left}(own_skew, mids, skews_bps)

test an_instrument_without_a_skew_keeps_its_mid {
    assert eval prices_by_own_skew(
        mids: [{"VOD": 100.0, "BP": 200.0}, _],
        skews_bps: [{"VOD": 50.0, "XYZ": 10.0}, delta<dict<str, f64>>(updated: {"BP": 100.0})],
    ) == [{"VOD": 100.5, "BP": 200.0}, delta<dict<str, f64>>(updated: {"BP": 202.0})]
}
```

A feed can send a price of zero. `capture` takes the failed division
([ERR-7][errors]), so the run goes on, and the next price gives a count again
([ERR-8][errors]). This runs on both hgraph and hgl-rust.

```hgl
/** How many whole shares a budget buys at each price. */
fn whole_shares(cash: i64, price: i64) -> i64 { when { return cash // price } }

/** The same for a feed that can send a price of zero: that price gives no count, and the next one does. */
export fn affordable_shares(cash: i64, price: i64) -> i64 {
    let count = capture(whole_shares, cash, price)
    return count.value
}

# ERR-7, ERR-8: the division by zero ends the count, and the run goes on.
test a_zero_price_gives_no_count {
    assert eval affordable_shares(cash: [1000, _, _], price: [10, 0, 20]) == [100, _, 50]
}
```

A venue can quote in units that are each half the size of the one before. The
number of halvings is a `const` parameter, so the graph can work out the factor
in ordinary code: the loop runs once, as the graph is built, and each price is
then one multiplication ([FN-3][functions], [CTRL-15][sources]):

```hgl
export fn scaled(price: f64, const halvings: i64) -> f64 {
    var factor = 1.0
    for step in 0..<halvings { factor = factor * 2.0 }
    return price * factor
}
```

## Run it

From this directory, run the tests on the hgraph target. Save the case
results in a new file for a tool to read. For another run, choose a fresh
file name or omit `--results-json results.json`.

```console
$ hgl test . --target hgraph --results-json results.json
...
passed   executable  examples.pricing::a_value_function_is_called_with_values
...
passed   executable  examples.pricing::the_price_waits_for_both_sides
...
```

Run the application. It prints each publication of the entry's result
with its time ([CRUN-8][core-execution]). A run with no `start` begins at
the earliest start, one microsecond after 1970-01-01T00:00:00Z
([CRUN-2][core-execution], [CRUN-3][core-execution]), and the first ask
comes two seconds later:

```console
$ hgl run .
1970-01-01T00:00:02.000001Z  100.25
1970-01-01T00:00:03.000001Z  100.5
1970-01-01T00:00:04.000001Z  101.0
ran examples.pricing.backtest on hgraph: 3 publications
```

`--arg` replaces an argument of the entry with a constant; what the
application writes is the default ([RUN-2][execution]). A skew of 50
basis points:

```console
$ hgl run . --arg skew_bps=50.0
1970-01-01T00:00:02.000001Z  100.75125
1970-01-01T00:00:03.000001Z  101.0025
1970-01-01T00:00:04.000001Z  101.505
ran examples.pricing.backtest on hgraph: 3 publications
```

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[source-docs]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-documentation.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[core-endpoints]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
[mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[core-scalar]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[core-mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
