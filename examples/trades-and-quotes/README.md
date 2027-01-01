# Trades and quotes

Readings and quotes that inherit from abstract structs, and the
implementation, key or member chosen for each kind.

## Problem

A desk receives several kinds of readings and quotes. A rule can cover a
whole family, and one kind can have a rule of its own. Each value should
take the rule that fits its kind. A venue can stop quoting while the others
carry on. A basket of quotes should hold only the
kinds that are safe as keys.

## Features

- `magnitude` dispatches on a whole `Reading`. A `Count` has its own
  candidate. A `Temperature` takes the candidate for its parent
  `Measurement`. A `Scaled` reading multiplies its factor by the magnitude of
  the reading it contains, which may be scaled itself ([GEN-39][generics]).
- `heading` is a mesh whose result depends on the type of its key. A `str`
  has its own implementation, and the block takes every other type
  ([MESH-1][meshes], [GEN-40][generics]). Executing a mesh is still pending.
- A set of an abstract struct, `set<MarketQuote>`, that checks the concrete
  quote put in it ([TYPE-1][types]).
- A `PricedQuote` connection given where a `MarketQuote?` is expected. Its
  symbol is read before its price arrives ([TYPE-9][types],
  [TIME-9a][temporal]).
- An ordered `reduce` over optional quotes of two kinds, which starts from null
  ([RED-5][mapping], [TIME-9a][temporal]).
- A list of optional quotes, `list<VenueQuote?, 2>`, one for each venue. A
  venue that stops quoting is null, and the others keep their quotes
  ([TYPE-9][types], [TIME-9][temporal]).
- A plain `VenueQuote` connection given where a `VenueQuote?` is expected
  ([TYPE-14][types]).
- A field of an optional quote replaced in a graph, `next.bid = own`, which a
  null does not stop ([GEN-21c][generics], [GEN-21g][generics]).
- A member of an enum value from the program's own `getattr_`,
  `side.is_buy` ([GEN-19][generics]).
- Brackets on a struct from the program's own `getitem_`, `prices[side]`
  ([GEN-19][generics]).
- A native signature whose `requires` is written in two equal ways
  ([NATIVE-2][natives], [GEN-3][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

The readings, quotes and fill sides are in `trades_and_quotes.hgl`, the
module `examples.trades_and_quotes`. Two more files hold a native signature,
checked at the end of this section.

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

A quote can name its symbol before it has a price. `quoted_symbol` takes an
optional quote of any kind, so it sees the fields of `MarketQuote` alone.
The symbol is read as soon as it arrives, and the price that follows gives
no new symbol ([TYPE-9][types], [TIME-9a][temporal]).

```hgl
/** The symbol of a quote of any kind, which can be null. */
fn quoted_symbol(quote: MarketQuote?) -> str {
    when valid(quote.symbol) { return quote.symbol }
}

/** The symbol of a priced quote, which does not wait for its price. */
fn early_symbol(quote: PricedQuote) -> str => quoted_symbol(quote)

# TYPE-9, TIME-9a: a node sees the symbol alone, so the price wakes nothing.
test a_symbol_arrives_before_its_price {
    let named = delta<PricedQuote>(symbol: "GBP")
    let priced = delta<PricedQuote>(price: 1.27)
    assert eval early_symbol(quote: [named, priced]) == ["GBP", _]
}
```

A row can hold quotes of two kinds. `last_symbol` folds over it from null, and
passes over a quote that has nothing yet ([RED-5][mapping], [TIME-9a][temporal]).

```hgl
/** The later of two quotes, each of any kind. */
fn later_quote(held: MarketQuote?, next: MarketQuote?) -> MarketQuote? => next

/** The symbol of the last quote in a row of two kinds. */
fn last_symbol(named: SymbolQuote, priced: PricedQuote) -> str {
    let quotes: list<MarketQuote?> = [named as MarketQuote, priced as MarketQuote]
    let nothing: MarketQuote? = null
    let last = reduce<MarketQuote?, MarketQuote?, list<MarketQuote?>>(later_quote, quotes, nothing)
    return quoted_symbol(last)
}

# RED-5, TIME-9a: the fold passes over a quote until its symbol arrives.
test the_last_quote_gives_the_symbol {
    let named = SymbolQuote(symbol: "GBP")
    let priced = delta<PricedQuote>(symbol: "EUR")
    assert eval last_symbol(named: [named, _], priced: [_, priced]) == ["GBP", "EUR"]
}
```

Each venue has a position in a list, and its quote is optional. When the
first venue stops quoting, its position becomes null. The count of quoting
venues falls, and `venues[0].ask` has no value until the venue quotes again
([TYPE-9][types], [TIME-9][temporal]).

```hgl
/** The two prices of one venue. */
struct VenueQuote {
    bid: f64
    ask: f64
}

/** How many venues quote. A venue that stops quoting is null. */
const fn quoting(venues: list<VenueQuote?, 2>) -> i64 {
    var count = 0
    for quote in venues {
        if quote != null { count += 1 }
    }
    return count
}

fn venues_quoting(venues: list<VenueQuote?, 2>) -> i64 => quoting(venues)
fn first_venue_ask(venues: list<VenueQuote?, 2>) -> f64 => venues[0].ask

# TYPE-9, TIME-9: the first venue stops quoting, and quotes again.
test a_venue_stops_quoting {
    let near = VenueQuote(bid: 99.5, ask: 100.5)
    let far = VenueQuote(bid: 99.0, ask: 101.0)
    let quotes: list<VenueQuote?, 2> = [near, far]
    let stopped: list<VenueQuote?, 2> = [null, far]
    assert eval venues_quoting(venues: [quotes, stopped, quotes]) == [2, 1, 2]
    assert eval first_venue_ask(venues: [quotes, stopped, quotes]) == [100.5, _, 100.5]
}
```

A function can take an optional quote, and a venue that always quotes can
still be given to it. The bid and the ask keep their own ticks, so an ask
that moves alone gives no new bid ([TYPE-14][types], [TYPE-9][types]).

```hgl
/** The bid of a quote that can be null. */
fn offered_bid(quote: VenueQuote?) -> f64 => quote.bid

/** The bid of a venue that always quotes. Its quote is taken as an optional one. */
fn steady_bid(quote: VenueQuote) -> f64 => offered_bid(quote)

# TYPE-14, TYPE-9: an ask that moves alone gives no bid.
test a_steady_quote_is_taken_as_an_optional_one {
    let quote = VenueQuote(bid: 99.5, ask: 100.5)
    let moved = delta<VenueQuote>(ask: 100.75)
    assert eval steady_bid(quote: [quote, moved]) == [99.5, _]
}
```

The desk can put its own bid into a venue's quote. The assignment reads no
quote, so a venue that stops quoting fails nothing. The ask goes and the
desk's bid stays. Until the desk has a bid, the quote stays null
([GEN-21c][generics], [GEN-21g][generics]).

```hgl
/** The quote of a venue with the desk's own bid in place of the venue's. */
fn with_own_bid(own: f64, quote: VenueQuote?) -> VenueQuote? {
    var next = quote
    next.bid = own
    return next
}

# GEN-21c, GEN-21g: the venue stops quoting, and the desk's bid stays.
test an_own_bid_outlives_the_venue_quote {
    let quote = VenueQuote(bid: 99.5, ask: 100.5)
    assert eval with_own_bid(own: [99.75], quote: [quote, null])
        == [VenueQuote(bid: 99.75, ask: 100.5), delta<VenueQuote>(removed: {"ask",})]
    assert eval with_own_bid(own: [_, 99.75], quote: [null]) == [null, delta<VenueQuote>(bid: 99.75)]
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

`FillPrices` has no brackets of the language's. The program's candidate of
`getitem_` gives it some, with a side as the key. In value code they call it
at once. Of a connection, as in `filled_at`, the call is lifted and ticks
with the prices and with the side ([GEN-19][generics], [FN-6][functions]).

```hgl
# GEN-19: brackets select the program's candidate, by the type of the key.
struct FillPrices {
    bought: f64
    sold: f64
}

impl const fn getitem_(container: FillPrices, key: FillSide) -> f64 =>
    if key == FillSide.buy { container.bought } else { container.sold }

/** The price of the side that filled, each time the prices or the side tick. */
fn filled_at(prices: atomic<FillPrices>, side: FillSide) -> f64 => prices[side]

test reads_a_fill_price_by_side {
    let prices = FillPrices(bought: 100.5, sold: 99.5)
    assert prices[.buy] == 100.5
    assert getitem_(prices, .sell) == 99.5
    assert eval filled_at(prices: [prices, _], side: [FillSide.buy, FillSide.sell]) == [100.5, 99.5]
}
```

### Checking a native signature

This two-file fixture checks two native signatures. The first declaration in
[spread.hgl](spread.hgl) requires the bid, ask, and last price to have the same type
([GEN-3][generics], [GEN-3c][generics]).

```hgl
export native const fn spread<T, U, V>(bid: T, ask: U, last: V) -> i64
    requires T == U && U == V
```

The [provider part](spread_provider.hgl) renames the generic parameters and
reverses both the conjunct order and the operands of each equality
([NATIVE-2][natives], [GEN-8][generics]).

```hgl
native const fn spread<A, B, C>(bid: A, ask: B, last: C) -> i64
    requires C == B && B == A
{}
```

For `mixed_spread`, the bid and ask must have different types.
The declaration uses `!=` and the provider negates equality. Both test
the types without binding them ([GEN-36][generics], [NATIVE-2][natives]).

```hgl
export native const fn mixed_spread<T, U>(bid: T, ask: U) -> i64
    requires T != U
```

```hgl
native const fn mixed_spread<T, U>(bid: T, ask: U) -> i64
    requires !(T == U)
{}
```

The project check covers both files. Removing either provider's
`requires` gives `native.signature`. The empty braces mark the provider
part. The fixture supplies no C++ bodies and calls neither function.

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.trades_and_quotes::keys_check_the_concrete_quote
...
passed   executable  examples.trades_and_quotes::a_scaled_reading_takes_every_factor
...
```

Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check` finds the
source without a directory argument. This project uses only core and needs
no lock file.

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[natives]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[meshes]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
