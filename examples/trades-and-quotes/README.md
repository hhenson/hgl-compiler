# Trades and quotes

Kinds of readings, trades and quotes that inherit from abstract structs,
functions written once for every kind, and quotes with an equality of
their own.

## Problem

A desk handles several kinds of trade. Some rules hold for every kind, such
as the size of a trade, and some for one kind alone, such as the months
until a forward trade settles. Each kind should take the most specific rule
that fits it. The desk also compares quotes from several venues by price,
whichever venue sent them, wherever a quote is held.

## Features

- `magnitude` dispatches on a whole `Reading`. A `Count` has its own
  candidate. A `Temperature` takes the candidate for its parent
  `Measurement`. A `Scaled` reading multiplies its factor by the magnitude of
  the reading it contains, which may be scaled itself ([GEN-39][generics]).
- `heading` is a mesh whose result depends on the type of its key. A `str`
  has its own implementation, and the block takes every other type
  ([MESH-1][meshes], [GEN-40][generics]). Executing a mesh is still pending.
- A generic function over every struct that inherits from an abstract one,
  `larger_trade<T>` with `requires T is Trade` ([GEN-3][generics],
  [GEN-7][generics]), and one with a branch for one kind,
  `if T is ForwardTrade` ([CTRL-16][control]).
- An operator, `booking_desk`, that sends a `ForwardTrade` to the forwards
  desk because `DeferredTrade` is its nearer parent ([GEN-41][generics]).
- A struct with its own `eq_`, `Quote`, compared by it inside a tuple, a
  list, a dictionary and a nullable ([OPS-2][core-scalar],
  [GEN-4][generics], [TYPE-14][types]), and inside a tuple that a
  generic function builds ([GEN-7][generics], [GEN-16][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

The readings, trades and quotes are in `trades_and_quotes.hgl`, the module
`examples.trades_and_quotes`. Two more files hold a native signature, checked
at the end of this section. An amount is a `Money`, declared here
because each example stands alone.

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
passed   executable  examples.trades_and_quotes::quotes_compare_by_their_own_equality_inside_values
...
```

Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check` finds the
source without a directory argument. This project uses only core and needs
no lock file.

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[natives]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[meshes]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[core-scalar]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
