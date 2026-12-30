# Payments desk

A desk that pays suppliers in several currencies. The fee, the exchange
rates and the cash come from services, so the desk is written once and a
test or an application chooses the treasury behind it.

## Problem

Each payment is priced with the rate of its currency and a fee, and cash is
set aside before it is paid. The treasury may be short of cash, and it may
not answer at all. The desk must say which, and must not wait for ever.

The rates, the fee and the cash belong to another system. A backtest wants
fixed ones, and a test wants a treasury that fails in a chosen way. The desk
should change for neither.

## Features

- Three interfaces: a `feed`, one stream for every client; a `subscribe`, a
  stream for each key; and a `request`, a question with its reply
  ([SVC-2][services], [SVC-4][services], [SVC-5][services],
  [SVC-6][services]).
- A `publish`, which every payment tells of its outcome and which gives
  nothing back ([SVC-50][services], [SVC-52][services]).
- An adaptor that serves the first three, with options for its cash, its rates and
  its fee ([SVC-10][services]). It reads the keys asked for and the requests
  outstanding, and assigns one output for each interface ([SVC-9][services]).
- `bind`, which chooses the adaptor in a test and in an application
  ([SVC-11][services]).
- Clients in a child graph of a `map`, which come and go with its keys
  ([MAP-1][core-mapping], [SVC-37][services]).
- A refusal and a time-out read from one `result` ([SVC-7][services],
  [ERR-2][errors], [ERR-3][errors]).
- A run that shows when each answer comes ([SVC-23][services],
  [SVC-24][services]).

## How it works

`desk.hgl` holds the interfaces, the desk, the treasury and the tests.
`backtest.hgl` is an application that runs a day.

An interface says what is asked and what comes back, and nothing of who
answers:

```hgl
# The fee of one payment, in cents.
export feed fee() -> i64

# What one unit of `currency` costs in the desk's own.
export subscribe rate(currency: str) -> f64

# Cash to set aside: `amount` cents, for a payment in `currency`.
export struct Reservation {
    currency: str
    amount: i64
}

# Sets the cash of a reservation aside. The reply is what is left.
export request reserve{timeout: duration = 1s}(wanted: atomic<Reservation>) -> response<atomic<Reservation>, i64>

# What became of one payment, `amount` in cents.
struct Settlement {
    amount: i64
    paid: bool
}

# Each payment as it settles, for whoever keeps the books.
export publish settled(payment: Settlement)
```

A request takes one argument, sent whole at each tick, so a struct is given
as an `atomic` ([SVC-42][services], [TYPE-9][types]).

A payment calls the four as it calls functions. `map` gives each currency
a `payment` of its own, so each has its own clients:

```hgl
fn payment(key: str, amount: i64) -> str {
    let wanted = first(key, cost(amount, rate(key), fee()))
    let reply = reserve(wanted)
    settled(settlement(reply.request, reply.outcome))
    return status(reply.request, reply.outcome)
}
```

- `fee()` is one stream that every payment shares ([SVC-4][services]). Two
  payments in one currency would share its rate too ([SVC-5][services]).
- `reserve(wanted)` sends a request each time `wanted` ticks. A rate that
  moves would send another, so `first` keeps the first price alone.
- The reply is a `response` ([CSVC-7][core-services]): the
  request it answers, and an `outcome` that is either the cash left or an
  error.
- `settled(...)` tells of the outcome, a struct of the amount and whether it
  was paid. It is a statement, as a `publish` gives nothing
  ([SVC-51][services]). Publishing keeps the settlement node wired while the
  graph returns status ([FN-3][functions], [ERR-10][errors]).

`status` turns that outcome into text. `is_ok` proves which side it holds
([ERR-3][errors]):

```hgl
if is_ok(outcome) { return format("reserved {}, {} left", wanted.amount, outcome.value) }
let code = outcome.error.code
```

The treasury is an adaptor. Inside it, `rate.keys` is the set of currencies
that some client reads now, and `reserve.requests` the requests that wait
for a reply ([SVC-9][services]):

```hgl
export adaptor treasury{cash: i64, rates: dict<str, f64>, charge: i64 = 25, on_demand: bool = true} serves fee, rate, reserve {
    fee = charge
    rate = if on_demand { quoted(rate.keys, rates) } else { rates }
    reserve = ledger(reserve.requests, cash)
}
```

`ledger` keeps the cash in `state` and answers what is new. Each reply is an
`ok` with what is left, or an `err` with the module's own code
([ERR-16][errors]):

```hgl
for key, wanted in delta_value(requests).updated {
    if wanted.amount <= left {
        left -= wanted.amount
        replies[key] = ok(left)
    } else {
        replies[key] = err(error(message: "not enough cash", code: "treasury.short"))
    }
}
```

The books are another adaptor. Inside it, `settled.payment` is a dictionary of
what each client publishes now, by the client ([SVC-52][services]). It ticks
as a payment settles, and `sum_refused` adds up those that were not made:

```hgl
export adaptor books serves settled, refused { refused = sum_refused(settled.payment) }
```

A test binds the treasury it wants, checks its fee directly, and evaluates
the desk:

```hgl
test a_payment_is_priced_and_reserved {
    bind treasury{cash: 1_000, rates: {"EUR": 1.5}}
    bind books
    # TST-5, SVC-3: check the default treasury's fee directly.
    assert eval fee() == [25]
    # The rate comes one step after the client asks for it, and the reply two
    # steps after the request.
    assert eval desk(payments: [{"EUR": 200}]) == [_, _, _, {"EUR": "reserved 325, 675 left"}]
}
```

By default the treasury quotes only the currencies requested, so a key
reaches it in the next step ([SVC-23][services]). With `on_demand: false`
it publishes the full table and the desk reads the rate in the same step.
The ledger takes two steps. The
request goes in one, and its reply comes back in the next
([SVC-24][services]). A step here is the smallest one, a microsecond, and
nothing else runs in between.

Another treasury never answers. The request then ends by its own `timeout`,
as an error with the code `request.timeout` ([SVC-7][services],
[CSVC-16][core-services]):

```hgl
test a_treasury_that_does_not_answer {
    bind stalled
    bind books
    assert eval desk(payments: [0s: {"EUR": 200}]) == [1.000002s: {"EUR": "not paid: request.timeout"}]
}
```

An application binds its adaptors in the same way, before its run statement
([SVC-11][services], [UNIT-14][units]):

```hgl
bind payments::treasury{cash: 1_000, rates: {"EUR": 1.5, "CHF": 2.0, "USD": 1.25}}
bind payments::books

eval day(amounts: [("EUR", 200), ("CHF", 100), ("USD", 400)])
```

## Run it

```console
$ hgl test . --target hgraph
passed   executable  examples.payments_desk::a_preloaded_table
passed   executable  examples.payments_desk::a_payment_is_priced_and_reserved
passed   executable  examples.payments_desk::cash_runs_out
passed   executable  examples.payments_desk::a_treasury_that_does_not_answer
passed   executable  examples.payments_desk::the_books_add_up_what_was_not_paid
rejection cases: 0 passed, 0 failed
executable cases: 5 passed, 0 failed, 0 not run
```

The application makes a payment each second. The third needs 525 cents, and
450 are left:

```console
$ hgl run . --optimise full
1970-01-01T00:00:01.000004Z  delta<dict<str, str>>(updated: ["EUR": "reserved 325, 675 left"], removed: [])
1970-01-01T00:00:02.000004Z  delta<dict<str, str>>(updated: ["CHF": "reserved 225, 450 left"], removed: [])
1970-01-01T00:00:03.000004Z  delta<dict<str, str>>(updated: ["USD": "not paid: treasury.short"], removed: [])
ran examples.payments_desk.backtest on hgraph: 3 publications
```

The application normally uses `normal` optimisation. The command above
selects `full`. Use `hgl test . --target hgraph --optimise normal` to run the
tests with the application's usual optimisation level.

### Left out

- A treasury in another system. A `channel` with a native adaptor connects
  one, as [Venue link](../venue-link/README.md) does a venue.

[services]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[core-mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[core-services]: https://github.com/hhenson/hgl_core/blob/main/spec/services.md
