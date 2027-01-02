# Examples

Small, practical HGL programs, each in a directory of its own with a
README that says what problem it solves, which features it uses, how they
work, and how to run it. Each example cites the rules of the
[language specification](https://github.com/hhenson/hgl_spec) and
[core](https://github.com/hhenson/hgl_core) it relies on.

The tests run every command an example shows and compare its output, and
check that the code shown is the code in its sources
([docs/examples.md](../docs/examples.md)).

## Graphs and nodes

- [Pricing](pricing/): a fair price from a two-sided quote. A struct,
  value functions lifted into a graph, a node that remembers, a source,
  one calculation for each instrument with `map`, tests, and an application run with and without `--arg`.

## Windows

- [Rolling average](rolling-average/): moving averages over a count of
  readings and over a span of time, and what leaves a window.

## Keyed collections

- [Positions](positions/): net positions and exposure by instrument from
  fills and prices. A dictionary written one key at a time, a child graph
  for each key with `map`, a join by key, `keys`, and a set that its node
  reads between two writes.

## Errors

- [Order validation](order-validation/): checking orders on arrival, with
  refusals read as data, as null, as a failure, and across a `capture`
  boundary.

## Generics and operators

- [Generic statistics](generic-stats/): one running summary for `i64`,
  `f64` and a user struct `Money`. Operator candidates, named operator
  requirements, a generic struct and node, a currency held in a type, and
  a compile-time rejection. Two more modules use `Money`: audit rows from a
  loop over a struct's fields, and quotes and trades with a price.

- [Audit records](audit-records/): labels, headings and tags for values of
  mixed types. Named packs, `any`, and a generic record of a change.

- [Trades and quotes](trades-and-quotes/): readings and quotes that inherit
  from abstract structs. A `dispatch`, a mesh keyed by type, keys checked by
  their concrete type, a list of optional quotes, an enum's own member, and a
  native signature.

- [Sized batches](sized-batches/): batches whose size is part of their type.
  `const` generic sizes with `requires`, sizes tied by a formula, nullable
  batches, and callbacks.

- [Order side replay](order-side-replay/): replay a buy or sell signal
  with a contextual enum argument and a module alias.

## Control flow and state

- [Order lifecycle](order-lifecycle/): an order's status from its events,
  and its expiry. Enums, a `switch` in a value function and over a
  connection, a node with `state` and a scheduled wake, and a source that
  plays a script.

- [Message frames](message-frames/): messages put together from mixed
  pieces, up to one cut short. A `bytes` in a list built in place, and an
  `if` as a value whose branch returns.

## Services

- [Payments desk](payments-desk/): a desk whose fee, rates and cash come
  from services. A `feed`, a `subscribe` and a `request`, an adaptor that
  serves all three, a refusal and a time-out, and a stand-in for tests.
- [Weather station](weather-station/): a display and the line to a station.
  A `channel`, `conflate`, a call in a child that is not always selected, the
  status of the line, and a recorded station that serves the channel.
- [Venue link](venue-link/): prices from a venue outside the program. A
  `channel`, a native adaptor written in C++ with a thread of its own, the
  state of its link, and a run in real time.

## Native C++

- [Native symbols](native-symbols/): a value function declared in HGL and
  written in C++, with `hgl prepare` and the project's own provider, and one
  C++ function that reads the fields of any struct.

## Dates and calendars

- [Settlement dates](settlement-dates/): trade settlement and bond coupon
  dates on a market calendar, with business-day tenors and month-end rolling.

## Applications

- [Backtest and live](backtest-and-live/): one entry run as a simulation
  (`eval`) and in real time (`run`), with `run_config` defaults,
  `global_state`, `clock`, and `--arg` / `--config` overrides.
- [Trading desk](trading-desk/): a desk to play with, run as a backtest
  and live. A seeded market, orders checked against limits and worked
  until they fill or expire, a child graph for each instrument, a desk
  view written each second and a blotter, and each knob an `--arg`.
