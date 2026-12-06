# Pricing

A fair price from a two-sided quote, kept current as the market moves.

## Problem

A market maker quotes around a fair price. Here the fair price is the mid
of the best bid and the best ask, moved by a skew given in basis points.
The bid and the ask arrive separately, each when it changes, and the skew
is set on its own. The price follows all three, and none is shown until
both sides of the market are known.

## Features

- A struct, `Quote` ([TYPE-3][types]).
- Value functions, `const fn` ([FN-1][functions]), lifted onto connections
  in a graph ([FN-6][functions]).
- A node that gathers two inputs into one value published whole
  ([FN-2][functions], [TIME-3][temporal], [TYPE-9][types]).
- A graph that composes them ([FN-2][functions]).
- A source that replays values a step apart ([SOURCE-1][sources],
  [SOURCE-2][sources]).
- Tests of value code ([TST-3][tests]) and of a graph with `assert eval`
  over dense traces ([TST-5][tests], [TST-6][tests]).
- An application that runs a simulation ([UNIT-14][units],
  [RUN-1][execution], [RUN-3][execution]), with an argument replaced from
  the command line ([RUN-2][execution]).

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

The arithmetic is in value functions. A `const fn` takes ordinary values
and gives one ([FN-1][functions]); it knows nothing of time:

```hgl
const fn mid_of(quote: Quote) -> f64 => (quote.bid + quote.ask) / 2.0
```

```hgl
const fn shifted(price: f64, bps: f64) -> f64 => price + price * bps / 10000.0
```

The bid and the ask are separate inputs, and `mid_of` needs both of one
moment. The node `quote` makes them one value:

```hgl
fn quote(bid: f64, ask: f64) -> atomic<Quote> {
    when { return Quote(bid: bid, ask: ask) }
}
```

A body with a `when` is a node ([FN-2][functions]). A `when` with no
selector wakes on every input, and runs only where every input is valid
([TIME-3][temporal]): so the first quote waits for both sides, and each
later tick of either side gives a new one. `atomic<Quote>` is published
whole, as one value, where a `Quote` would be a connection of two fields
that tick apart ([TYPE-9][types]).

`fair` is a graph: its body has no node-only construct, so it describes
how the pieces connect and runs nothing itself ([FN-2][functions]):

```hgl
export fn fair(bid: f64, ask: f64, skew_bps: f64) -> f64 {
    let market = quote(bid, ask)
    return shifted(mid_of(market), skew_bps)
}
```

`mid_of` and `shifted` are value functions given connections, so each is
lifted: it becomes a node that calls the function with the current values
each time an input ticks, and publishes the result ([FN-6][functions]).
`shifted` reprices on a new mid and on a new skew alike.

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

`session` replays a market: a bid each second, an ask every two, and a
fixed skew. Its parameters are all `const`, fixed when the graph is
built, so it can be the entry of a run ([RUN-1][execution]):

```hgl
export fn session(const bids: list<f64>, const asks: list<f64>, const skew_bps: f64 = 0.0) -> f64 {
    return fair(ticks(bids), ticks(asks, every: 2s), skew_bps)
}
```

Outside an `eval`, a test is value code, and calls value functions
directly ([TST-3][tests]):

```hgl
test a_value_function_is_called_with_values {
    assert mid_of(Quote(bid: 99.0, ask: 101.0)) == 100.0
    assert shifted(100.0, bps: 50.0) == 100.5
}
```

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

The application runs `session` as a simulation: `eval` runs the cycles
one after another in logical time, without waiting, until nothing is
scheduled ([UNIT-14][units], [RUN-3][execution]):

```hgl
application examples.pricing.backtest

use examples.pricing::{session}

eval session(bids: [99.0, 99.5, 100.0, 100.5], asks: [101.0, 101.5])
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
passed   executable  examples.pricing::a_value_function_is_called_with_values
passed   executable  examples.pricing::the_price_waits_for_both_sides
rejection cases: 0 passed, 0 failed
executable cases: 2 passed, 0 failed, 0 not run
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
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
