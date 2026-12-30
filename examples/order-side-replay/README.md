# Order side replay

## Problem

A trader wants to replay a buy or sell signal without editing the application.

## Features

- A module alias names the order side ([UNIT-2][units]).
- An argument override uses a contextual enum member ([RUN-2][run], [TYPE-7][types]).

## How it works

The replay entry publishes the supplied value once. The application defaults
to a buy signal and names its enum through `market`.

```hgl
use examples.order_side_replay.market::{replay}
use examples.order_side_replay.market as market

eval replay(market::Side.buy)
```

## Run it

```console
$ hgl run .
1970-01-01T00:00:01.000001Z  Side.buy
ran examples.order_side_replay.orders on hgraph: 1 publication
$ hgl run . --arg value=.sell
1970-01-01T00:00:01.000001Z  Side.sell
ran examples.order_side_replay.orders on hgraph: 1 publication
```

[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
