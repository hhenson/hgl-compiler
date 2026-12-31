# Venue link

Prices that come from outside the program: a venue is asked for some
symbols and sends quotes when it likes, and a desk reads their midpoint and
the state of the link.

## Problem

A program's own sources say when they tick. A socket does not: its data
comes on a thread of its own, at any time, and its link goes up and down.
The desk's graphs should see ordinary connections, and nothing of the
thread, the queue or the socket.

## Features

- A `channel`, what crosses to the outside and back
  ([SVC-13][services], [SVC-14][services]).
- A native adaptor, declared in HGL and written in C++
  ([SVC-30][services], [NATIVE-7][natives]), with options and a bound on
  what waits, `max_pending` ([SVC-20][services]).
- A result of which the C++ sends only what changed ([SVC-16][services]).
- The state of the link, `venue.status` ([SVC-17][services]).
- A run in real time, in a test ([TST-17][tests]) and in an application
  ([UNIT-14][units]).

## How it works

The channel is sent the symbols wanted and gives their quotes:

```hgl
channel venue(symbols: atomic<set<str>>) -> atomic<Quote>
```

What serves it is not HGL. The declaration has options and no body:

```hgl
export native adaptor simulated_venue{first: f64, quotes: i64 = 3, max_ahead: i64 = 2} serves venue
```

`hgl prepare` writes its class, `simulated_venue_hgl`, into the
[header](native/hgraph/examples/venue_link.hpp), with a `Quote_hgl` like
the struct above. Its `on_input` is given the symbols as a
`::hglrt::set`. The [source](native/hgraph/examples/venue_link.cpp) is the
author's: a class that derives from it, with a thread that offers each quote
with `send_blocking`. This one makes its quotes up. One for a real venue
would read a socket there.

Each quote comes with a token, an object that the connector lets go when the
cycle that took the quote has ended. Its end makes room for another, so the
thread stays at most `max_ahead` quotes ahead of the program, two where the
`bind` does not say. A socket's reader would stop reading so. The run fails as
it starts with `numeric.out_of_range` where `max_ahead` is not between 1 and
`std::counting_semaphore<>::max() - 1` (one slot is kept for `stop()`'s
wake-up).

An adaptor of HGL is the one caller of the channel. To every other graph
its prices are a `feed`:

```hgl
export adaptor quoted{symbols: set<str>} serves mid, link {
    mid = midpoint(venue(symbols))
    link = described(venue.status)
}
```

Each quote is taken in a cycle of its own, in the order sent
([SVC-16][services]). `burst(venue(symbols))` would take all that wait at
once, and `conflate(venue(symbols))` the latest alone.

A run binds both. The options in braces after `bind` are the queue's, and
those after the name the adaptor's own:

```hgl
bind
venue::quoted{symbols: {"VOD.L",}}
bind
{max_pending: 100} venue::simulated_venue{first: 100.0, quotes: 5}
```

A second venue, in [`venue_book.hgl`](venue_book.hgl), gives a price for each
symbol:

```hgl
channel book(symbols: delta<set<str>>) -> dict<str, f64>
```

The desk sends its initial selection as the additions in a set delta.
The [provider](native/hgraph/examples/venue_book.cpp) reads those additions
in `on_input` and offers changes as a
`::hglrt::dict_delta`: the prices set and the symbols withdrawn. Changes that
wait and name different symbols arrive in one cycle. A second price of one
symbol waits for a later cycle, so none is missed.

A third venue, in [`venue_requests.hgl`](venue_requests.hgl), sends the
client and request IDs of each query:

```hgl
channel venue_requests(send: atomic<list<Query>>) -> atomic<Receipt>
```

The [provider](native/hgraph/examples/venue_requests.cpp) returns each
query's key and the ID of the preceding request. The first receipt has
`last: request_id?` set to null. The second request waits for the first
receipt, and its own receipt includes a predecessor.

## Run it

Run these from the example directory, with no source directory given: a
provider is found beside `hgl.toml`. A native adaptor runs in real time
only ([SVC-28][services]), so its tests are integration tests.

```console
$ hgl test --integration-only --target hgraph
...
passed   executable  examples.venue_book::changes_of_different_symbols_arrive_together
...
passed   executable  examples.venue_link::each_quote_arrives_in_a_cycle_of_its_own
...
passed   executable  examples.venue_requests::the_second_receipt_has_a_predecessor
...
```

The application prints each midpoint with the instant it was published,
which no two runs share:

```console no-run
$ hgl run
2026-12-23T10:22:14.332303Z  100.0
2026-12-23T10:22:14.332340Z  100.5
2026-12-23T10:22:14.332346Z  101.0
2026-12-23T10:22:14.332352Z  101.5
2026-12-23T10:22:14.332357Z  102.0
ran examples.venue_link.live on hgraph: 5 publications
```

[services]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[natives]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
