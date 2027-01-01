# Order side replay

## Problem

A trader wants to replay a buy or sell signal without editing the application.

## Features

- A module alias names the order side ([UNIT-2][units]).
- The call supplies the delay and infers the signal type ([GEN-8][generics]).
- An argument override uses a contextual enum member ([RUN-2][run], [TYPE-7][types]).
- A node keeps the side before in a `state`, which is null until there is one
  ([TIME-6][temporal], [TYPE-14][types]).
- A test keeps the recording of one run and replays it in another ([TST-16][tests]).

## How it works

The application writes the one-second delay and defaults to a buy signal.
The call infers `market::Side` from that default, so `--arg value=.sell`
keeps the same type and delay.

```hgl
use examples.order_side_replay.market::{replay}
use examples.order_side_replay.market as market

eval replay<1s>(market::Side.buy)
```

`turned_from` tells a desk which side a signal leaves. A signal that repeats
its side publishes nothing.

```hgl
state last: Side? = null
when {
    let before = last
    last = side
    if before != null {
        if before != side { return before }
    }
}
```

A test can keep what a run recorded, compare it, and give it to another run at
the same times.

```hgl
let turns = eval turned_from([Side.buy, Side.sell, Side.buy])
assert turns == [_, Side.buy, Side.sell]
assert eval turned_from(turns) == [_, _, Side.buy]
```

## Run it

```console
$ hgl run .
1970-01-01T00:00:01.000001Z  Side.buy
ran examples.order_side_replay.orders on hgraph: 1 publication
$ hgl run . --arg value=.sell
1970-01-01T00:00:01.000001Z  Side.sell
ran examples.order_side_replay.orders on hgraph: 1 publication
$ hgl test . --target hgraph
...
passed   executable  examples.order_side_replay.market::a_repeated_side_is_no_turn
...
```

[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
