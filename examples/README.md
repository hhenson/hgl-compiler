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
  tests, and an application run with and without `--arg`.

## Windows

- [Rolling average](rolling-average/): moving averages over a count of
  readings and over a span of time, and what leaves a window.

## Keyed collections

## Errors

## Generics and operators

- [Generic statistics](generic-stats/): one running summary for `i64`,
  `f64` and a user struct `Money`. Operator candidates, named operator
  requirements, a generic struct and node, a `const` generic list size
  with `requires`, and a compile-time rejection.

## Control flow and state

## Dates and calendars

## Applications
