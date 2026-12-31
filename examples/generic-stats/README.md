# Generic statistics

One running summary written once and used for `i64`, `f64` and a user's
own `Money` struct, and amounts whose currency is part of their type.

## Problem

A desk tracks the same running summary (count, total and largest value
seen so far) over several streams: integer fills, floating-point
readings, and monetary amounts held in minor units of a currency.
Writing a separate accumulator for each type duplicates the logic.
Instead, `Money` supplies its own `+` and `<` candidates to core's
operators, and one generic node summarizes any type that supports them.

## Features

- A user struct, `Money` ([TYPE-3][types]), and value candidates of
  core's `+` (`add_`) and `<` (`lt_`) operators for it
  ([GEN-4][generics], [GEN-5][generics]).
- A generic value function, `larger<T>`, with a named operator
  requirement `requires lt_(T, T) -> bool` ([FN-1][functions],
  [GEN-3][generics], [GEN-7][generics], [GEN-16][generics]).
- A generic struct, `Summary<T>` ([TYPE-3][types], [GEN-1][generics],
  [GEN-2][generics]).
- A generic node, `summary<T>`, taking and returning an `atomic<...>`
  connection ([TYPE-9][types]), keeping nullable `state`
  ([FN-2][functions], [TYPE-14][types], [ERR-12][errors],
  [TIME-3][temporal], [TIME-5][temporal], [TIME-6][temporal]), and
  requiring the `add_` its body uses ([GEN-16][generics]), and leaving
  the `lt_` that `larger` requires to each call ([GEN-7][generics]).
- A generic struct whose `const` argument is a `str`, `Amount<"GBP">`,
  that the compiler tells apart from `Amount<"EUR">`
  ([TYPE-3][types], [GEN-8][generics], [GEN-13][generics],
  [TYPE-18][types], [FMT-5][core-formatting]).
- Explicit generic arguments on a call, `summary<Money>(...)`
  ([GEN-8][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

Everything lives in `generic_stats.hgl`, the module
`examples.generic_stats`.

`Money` is a nominal struct with public fields ([TYPE-3][types]):

```hgl
export struct Money {
    currency: str
    minor: i64
}
```

Core's `+` and `<` bind the nominal operators `add_` and `lt_`, in scope
from the prelude. An `impl const fn` declares a value candidate for a
named operator ([GEN-4][generics]); here each candidate takes two
`Money` values:

```hgl
impl const fn add_(lhs: Money, rhs: Money) -> Money =>
    Money(currency: lhs.currency, minor: lhs.minor + rhs.minor)
```

```hgl
impl const fn lt_(lhs: Money, rhs: Money) -> bool => lhs.minor < rhs.minor
```

When `+` or `<` is applied to two `Money` values, candidate selection
picks these concrete candidates ([GEN-5][generics]). Equality (`==`)
comes from core's structural equality on structs ([OPS-2][core-scalar]).

`larger` is a generic value function ([FN-1][functions],
[GEN-1][generics]). A generic body is checked once at its declaration
under its stated `requires`, not re-checked per call
([GEN-7][generics]). Writing `requires lt_(T, T) -> bool` asks for a
value candidate of `lt_` taking two `T` and returning `bool`
([GEN-3][generics], [GEN-16][generics]), which authorizes `a < b` in the
body; each concrete instance then selects its own candidate
([GEN-5][generics]):

```hgl
export const fn larger<T>(a: T, b: T) -> T requires lt_(T, T) -> bool =>
    if a < b { b } else { a }
```

`Summary<T>` is a generic struct ([TYPE-3][types]); different arguments
produce distinct nominal types (`Summary<i64>`, `Summary<f64>`,
`Summary<Money>`):

```hgl
export struct Summary<T> {
    count: i64
    total: T
    largest: T
}
```

`summary` remembers what it has seen, so it is a node with `state` and
`when` ([FN-2][functions], [TIME-3][temporal], [TIME-5][temporal],
[TIME-6][temporal]). Its `requires` asks for the `add_(T, T) -> T` that its
own `+` uses ([GEN-3][generics], [GEN-16][generics]). It says nothing of the
`<` in `larger`, which states that itself: each instance of `summary` is
held to it ([GEN-7][generics]), and a `requires` that repeated it would be
warned of (`requires.unused`, [GEN-16][generics]):

```hgl
export fn summary<T>(value: atomic<T>) -> atomic<Summary<T>> requires add_(T, T) -> T {
    state seen: Summary<T>? = null
    when {
        let before = seen
        let next = if before == null {
            Summary(count: 1, total: value, largest: value)
        } else {
            Summary(
                count: before.count + 1,
                total: before.total + value,
                largest: larger(before.largest, value),
            )
        }
        seen = next
        return next
    }
}
```

The node takes `atomic<T>` and returns `atomic<Summary<T>>`. `atomic<V>`
keeps a composite value whole on the wire, and for non-composite scalars
like `i64` and `f64` it normalizes to the scalar itself
([TYPE-9][types]). Using `atomic<T>` means one node works for scalars
and structs alike without `all_valid` (a bare `T` read whole needs
`all_valid` for a struct, and `all_valid` of a scalar instance is
hgl-compiler#1227).

`seen` starts `null` as a nullable `Summary<T>?` ([TYPE-14][types]).
Binding the immutable local `let before = seen` and testing
`before == null` refines `before` to `Summary<T>` in the `else` branch
([ERR-12][errors]). The `Summary(...)` constructor infers `T` from its
field values ([GEN-2][generics]).

Value tests check `Money`'s operator candidates and `larger` directly
([TST-3][tests]):

```hgl
test money_uses_its_own_operator_candidates {
    let small = Money(currency: "GBP", minor: 150)
    let large = Money(currency: "GBP", minor: 250)
    assert small + large == Money(currency: "GBP", minor: 400)
    assert small < large
    assert (small<large, large.minor>(small.minor)) == (true, true)
    assert larger(small, large) == large
}
```

The last pair of comparisons checks the ordering in both directions.
Since `small` is a local value, `<` compares and the comma separates the
two results ([GEN-14][generics]).

`assert eval` runs `summary` over dense traces, with `_` marking a
silent cycle ([TST-5][tests], [TST-6][tests]). For `i64` and `f64`,
`atomic<T>` normalizes to `T` and `T` is inferred from the trace
([TYPE-9][types], [GEN-2][generics]):

```hgl
test summary_runs_for_numbers {
    assert eval summary(value: [2, _, 1, 5]) == [
        Summary(count: 1, total: 2, largest: 2),
        _,
        Summary(count: 2, total: 3, largest: 2),
        Summary(count: 3, total: 8, largest: 5),
    ]
    assert eval summary(value: [1.5, 0.5, 2.5]) == [
        Summary(count: 1, total: 1.5, largest: 1.5),
        Summary(count: 2, total: 2.0, largest: 1.5),
        Summary(count: 3, total: 4.5, largest: 2.5),
    ]
}
```

For `Money`, `summary<Money>` supplies the generic argument explicitly
([GEN-8][generics]), and the same node runs with `Money`'s `add_` and
`lt_` candidates:

```hgl
test summary_runs_for_money {
    let a = Money(currency: "GBP", minor: 150)
    let b = Money(currency: "GBP", minor: 100)
    let c = Money(currency: "GBP", minor: 250)
    assert eval summary<Money>(value: [a, b, c]) == [
        Summary(count: 1, total: Money(currency: "GBP", minor: 150), largest: a),
        Summary(count: 2, total: Money(currency: "GBP", minor: 250), largest: a),
        Summary(count: 3, total: Money(currency: "GBP", minor: 500), largest: c),
    ]
}
```

An amount can carry its currency in its type, as a `const` argument that
is a `str` ([GEN-13][generics]). `Amount<"GBP">` and `Amount<"EUR">` are
two types, so a function that takes one currency cannot be given the other,
and the type's text shows the argument ([TYPE-18][types],
[FMT-5][core-formatting]):

```hgl
export struct Amount<const Currency: str> {
    minor: i64
}
```

`add_amounts` reads its currency from its arguments and returns the same
one ([GEN-2][generics]):

```hgl
export const fn add_amounts<const Currency: str>(
    a: Amount<Currency>,
    b: Amount<Currency>,
) -> Amount<Currency> => Amount<Currency>(minor: a.minor + b.minor)
```

```hgl
test amounts_carry_their_currency {
    let pounds = add_amounts(Amount<"GBP">(minor: 150), Amount<"GBP">(minor: 250))
    assert pounds.minor == 400
    assert convert<str>(type(pounds)) == "Amount<\"GBP\">"
    assert type(pounds) != type(Amount<"EUR">(minor: 400))
}
```

Adding pounds to euros is rejected when the program is checked:

```hgl
# expect-error(type, "type.mismatch")
const fn mixed_currencies() -> i64 => add_amounts(Amount<"GBP">(minor: 1), Amount<"EUR">(minor: 1)).minor
```

The `str` argument is written with Rust's escapes, not HGL's, for a
character such as U+0000 (hgl-compiler#1667), and `Amount` is used as an
ordinary value here: a node that publishes one is not written yet.

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   rejection   ./generic_stats.hgl const fn mixed_currencies
...
passed   executable  examples.generic_stats::money_uses_its_own_operator_candidates
...
```

`hgl check` leaves `mixed_currencies` out of the program and checks its
case as `hgl test` does ([TST-13][tests]): the error its annotation
expects is counted and the program is accepted. Run this from the example
directory. Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check`
finds the source without a directory argument. Both `source` and `tests`
name directories inside the project, including when reached through a link.
To check the file directly, run `hgl check generic_stats.hgl`. This project
uses only core and needs no lock file.

```console
$ hgl check
checked 1 file in 1 module: no errors
rejection cases: 1 passed, 0 failed; 1 error expected
modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run
```

To try adding a library, work in a copy of this example. The first
command adds std to `hgl.toml` and writes `hgl.lock`. Run the second after
a new release to raise the requirement to the newest version your
compiler supports. These commands need repository access and their
output depends on the available tags, so they are shown only.

```console no-run
$ hgl add std
$ hgl update std
```

An `eval` application returning `atomic<Summary<Money>>` is left out:
`hgl run` currently fails reading an `atomic` struct's output
(hgl-compiler#1346).

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[core-scalar]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[core-formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
