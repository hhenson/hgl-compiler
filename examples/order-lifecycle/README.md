# Order lifecycle

An order's status, driven by its events: filled in parts, cancelled, or
expired when its time runs out.

## Problem

An order is for a quantity. Fills arrive in parts, and the order can be
cancelled. One that is neither filled nor cancelled within its time
limit expires on its own, whether or not an event arrives. Once filled,
cancelled or expired, the order takes no more events. A trader wants a
line of text each time the order changes: how much is filled while it
is part filled, and its final status after that.

## Features

- Enums ([TYPE-7][types]) and a struct with a default field
  ([TYPE-4][types], [TYPE-5][types]).
- A `switch` in a value function ([CTRL-6][control], [CTRL-12][control]).
- A node with two `state` values and two `when` handlers, one on
  `modified(event)` and one on `scheduled()`, that publishes only when
  the status changes ([TIME-3][temporal], [TIME-5][temporal],
  [TIME-6][temporal], [FN-7][functions]).
- A scheduler, injected and asked for a wake in `start`
  ([TIME-8][temporal], [TIME-9][temporal], [CAP-4][core-capabilities]).
- A `switch` over a connection in a graph, where each case is a child
  graph and only the selected one runs ([CTRL-2][control],
  [CTRL-15][control]), a bare `return` in a graph with a result that
  publishes nothing while its path is selected ([CTRL-14][control],
  [FN-7][functions]), and `format` in a graph
  ([FMT-6][core-formatting]).
- An ordinary struct given where a graph expects its atomic, wired as a
  constant ([FN-3][functions]).
- A source written with `yield` that plays a script of events
  ([SOURCE-1][sources], [SOURCE-2][sources]).
- Tests of value code ([TST-3][tests]) and of graphs with `assert eval`
  over dense and timed traces ([TST-5][tests], [TST-6][tests],
  [TST-7][tests]).
- An application that runs a simulation ([UNIT-14][units],
  [RUN-1][execution], [RUN-3][execution]), with an argument replaced from
  the command line ([RUN-2][execution]).

## How it works

`order_lifecycle.hgl` is the module `examples.order_lifecycle`;
`replay.hgl` is an application that runs it.

An enum's members are distinct constants of its type. `Status.filled`
names one, and where the enum's type is expected, `.filled` does too
([TYPE-7][types]):

```hgl
export enum Status { open, part_filled, filled, cancelled, expired }
```

```hgl
export enum Action { fill, cancel }
```

An event is an action and a quantity. A field may have a default
([TYPE-4][types]), and a constructor may then leave it out
([TYPE-5][types]): a cancel is `Event(action: .cancel)`, with a quantity
of 0.

```hgl
export struct Event {
    action: Action
    quantity: i64 = 0
}
```

A `switch` in a value function compares its selector with each label, a
constant of the selector's type, and runs the case that matches. There
is no fallthrough, and a `switch` has no value, so each case returns
([CTRL-6][control], [CTRL-12][control]). The cases cover every member of
the enum, so the empty `default` can never run. Adding a status makes
that path reachable. The compiler then reports a missing return until
the function handles the new status ([FN-7][functions]).

```hgl
const fn is_closed(status: Status) -> bool {
    switch status {
        case .open: return false
        case .part_filled: return false
        case .filled: return true
        case .cancelled: return true
        case .expired: return true
        default: {}
    }
}
```

The status depends on every event so far, and on time, so it is a node,
written by hand. `inject`, `state`, `start` and `when` each make a body a
node ([FN-2][functions]):

```hgl
export fn status_of(const quantity: i64, event: atomic<Event>, const good_for: duration = 5s) -> Status {
    inject scheduler
    state status: Status = .open
    state remaining: i64 = quantity
    start { schedule(scheduler, good_for) }
    when scheduled() {
        if !is_closed(status) {
            status = .expired
            return status
        }
    }
    when modified(event) {
        if is_closed(status) { return }
        var next = status
        switch event.action {
            case .fill:
                remaining -= event.quantity
                next = if remaining <= 0 { .filled } else { .part_filled }
            case .cancel: next = .cancelled
        }
        if next != status {
            status = next
            return status
        }
    }
}
```

`event` is an `atomic<Event>`: each event arrives as one whole value, its
action and quantity together, and not as a field at a time
([TYPE-9][types]).

The declarations come first, then the hooks ([TIME-5][temporal]). Each
`state` is kept from one evaluation to the next ([TIME-6][temporal]):
`status` starts open, and `remaining` starts at the order's quantity.

`inject scheduler` gives the node a scheduler ([TIME-8][temporal]). In
`start`, which runs once before any input has a value, the node asks it
for a wake `good_for` after the start ([CAP-4][core-capabilities]).

The `when` handlers are checked in the order written
([TIME-3][temporal]). `when scheduled()` runs in the evaluation where the
wake is due ([TIME-9][temporal], [CAP-4][core-capabilities]). It requires
no input to be valid, so an order that has seen no event expires too
([TIME-3][temporal]):

```hgl
test an_order_with_no_event_expires {
    assert eval status_of(quantity: 100, event: [6s: Event(action: .fill, quantity: 100)]) == [5s: Status.expired]
}
```

`when modified(event)` runs where an event has arrived. Where the wake
and an event come in one evaluation, the first handler expires the order
and returns, and the second is not reached: a `return` ends the node's
evaluation ([TIME-3][temporal], [FN-7][functions]). So a fill that comes
as the order expires is too late:

```hgl
test a_fill_as_the_order_expires_is_too_late {
    assert eval status_of(quantity: 100, event: [5s: Event(action: .fill, quantity: 100)]) == [5s: Status.expired]
}
```

A `return` with a value publishes it. A bare `return`, or a handler that
ends without one, publishes nothing ([FN-7][functions]). So a fill that
leaves an order part filled, as it was, adds no tick, and the wake that
comes after an order has closed adds none either:

```hgl
test an_order_fills_in_parts {
    assert eval status_of(
        quantity: 100,
        event: [
            Event(action: .fill, quantity: 40),
            Event(action: .fill, quantity: 10),
            Event(action: .fill, quantity: 50),
            Event(action: .cancel),
        ],
    ) == [Status.part_filled, _, Status.filled, _]
}
```

```hgl
test an_unfinished_order_expires {
    assert eval status_of(quantity: 100, event: [1s: Event(action: .fill, quantity: 40)])
        == [1s: Status.part_filled, 5s: Status.expired]
}
```

```hgl
test a_cancelled_order_does_not_expire {
    assert eval status_of(quantity: 100, event: [1s: Event(action: .cancel)]) == [1s: Status.cancelled]
}
```

A dense trace has one cell for each step from the start, `_` for none
([TST-6][tests]); a timed trace writes each tick at its time from the
start ([TST-7][tests]).

The quantity filled so far is a node too, with one `state`:

```hgl
export fn filled(event: atomic<Event>) -> i64 {
    state total: i64 = 0
    when {
        if event.action == .fill {
            total += event.quantity
            return total
        }
    }
}
```

A graph that has a whole event as ordinary values gives it where the
`atomic<Event>` connection is expected. It is wired as a constant, one
publication when the graph starts ([FN-3][functions]):

```hgl
export fn one_fill(const quantity: i64) -> i64 => filled(Event(action: .fill, quantity: quantity))
```

```hgl
test a_fill_the_graph_writes_is_filled_at_its_start {
    assert eval one_fill(quantity: 40) == [40]
}
```

The text is a graph: its body has no node-only construct
([FN-2][functions]). A `switch` over a connection makes each case a child
graph, and selects one as the program runs ([CTRL-15][control]). Only the
selected case runs. A new status stops the old case and starts the new
one fresh, and the same status again leaves it running
([CTRL-2][control]):

```hgl
export fn describe(status: Status, filled: i64) -> str {
    switch status {
        case .open: return "open"
        case .part_filled: return format("part filled: {}", filled)
        case .filled: return "filled"
        case .cancelled: return "cancelled"
        case .expired: return "expired"
    }
}
```

A text such as `"filled"` is wired as a constant, published once when
its case starts ([FN-3][functions]). In the part filled case, `format`
is given a connection, so it makes a text each time `filled` ticks
([FMT-6][core-formatting]). In `visible_text`, hiding the status stops
the selected case. When the status returns, the fresh case reads the
latest fill, even if the status itself is unchanged ([CTRL-2][control]).

```hgl
fn visible_text(visible: bool, status: Status, filled: i64) -> str =>
    describe(if visible { status }, filled)

test the_text_follows_the_status {
    assert eval describe(
        status: [Status.part_filled,                 _, Status.filled],
        filled: [                40,                50,           100],
    ) ==        [ "part filled: 40", "part filled: 50",      "filled"]
    assert eval visible_text(
          [              true, false,              true],
          [Status.part_filled],
          [                40,    50],
    ) ==  [ "part filled: 40",     _, "part filled: 50"]
}
```

A bare `return` in a graph that declares a result ends its path without
publishing while that branch is selected ([CTRL-14][control],
[FN-7][functions]). In `closing_note`, two cases are silent.
The next label ends the previous arm ([CTRL-6][control]).

```hgl
export fn closing_note(status: Status, filled: i64) -> str {
    switch status {
        case .open: return
        case .part_filled: return
        default: return describe(status, filled)
    }
}
```

```hgl
test a_closing_note_waits_for_the_order_to_close {
    assert eval closing_note(
        status: [Status.open, Status.part_filled, Status.filled],
        filled: [          0,                 40,           100],
    ) ==        [          _,                  _,      "filled"]
}
```

`case` and `default` can name values too ([LEX-10][source-text]). Support opens
a case for each order, and `case_to_review` publishes its number when the order
is cancelled. In parentheses, `return (case)`, a name is always a value. With
the next label on a line of its own, `return case` returns the number too. On
one line, `return case default:` still returns it. But a reader can take
`case default:` for a label there, so the compiler warns
(`switch.return_value`) of any name returned just before a label on its line
([CTRL-6][control]).

```hgl
export fn case_to_review(const case: i64, event: atomic<Event>) -> i64 {
    when {
        switch event.action {
            case .cancel: return (case)
            default: return
        }
    }
}
```

```hgl
test a_cancelled_order_has_a_case_to_review {
    assert eval case_to_review(
        case: 7,
        event: [
            Event(action: .fill, quantity: 40),
            Event(action: .cancel),
        ],
    ) == [_, 7]
}
```

A source publishes values it makes itself. A body with a `yield` is one
([SOURCE-1][sources]). `yield time: value` publishes `value` at `time`.
A duration is measured from the current evaluation
([SOURCE-2][sources]), so the first from the start, and each later one
from the event before it. A tuple's element is read by its index
([EXPR-7][expressions]):

```hgl
export fn script(const events: list<tuple<duration, Event>>) -> atomic<Event> {
    for entry in events {
        yield entry[0]: entry[1]
    }
}
```

`order` wires the script to both nodes and their results to the text.
Its parameters are all `const`, fixed when the graph is built, so it can
be the entry of a run ([RUN-1][execution]):

```hgl
export fn order(const quantity: i64, const events: list<tuple<duration, Event>>) -> str {
    let event = script(events)
    return describe(status_of(quantity, event), filled(event))
}
```

Events 1s and 2s apart publish at 1s and 3s:

```hgl
test each_event_plays_after_the_one_before {
    assert eval order(
        quantity: 100,
        events: [
            (1s, Event(action: .fill, quantity: 40)),
            (2s, Event(action: .fill, quantity: 60)),
        ],
    ) == [1s: "part filled: 40", 3s: "filled"]
}
```

A cancel before any fill is reported, though `filled` has never
published: the cancelled case does not read it.

```hgl
test a_cancel_needs_no_fill {
    assert eval order(quantity: 100, events: [(1s, Event(action: .cancel))]) == [1s: "cancelled"]
}
```

Outside an `eval`, a test is value code, and calls value functions
directly ([TST-3][tests]):

```hgl
test a_filled_order_takes_no_more_events {
    assert is_closed(.filled)
    assert !is_closed(.part_filled)
}
```

The application runs one order of 100, filled 40 and then 10, and left
to expire ([UNIT-14][units], [RUN-3][execution]):

```hgl
eval order(
    quantity: 100,
    events: [
        (1s, Event(action: .fill, quantity: 40)),
        (2s, Event(action: .fill, quantity: 10)),
    ],
)
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.order_lifecycle::a_filled_order_takes_no_more_events
...
passed   executable  examples.order_lifecycle::an_order_fills_in_parts
...
passed   executable  examples.order_lifecycle::a_cancelled_order_has_a_case_to_review
...
```

Run the application. It prints each publication of the entry's result
with its time ([CRUN-8][core-execution]). A run with no `start` begins
one microsecond after 1970-01-01T00:00:00Z ([CRUN-2][core-execution],
[CRUN-3][core-execution]). The fills arrive at 1.000001s and 3.000001s,
and the order, still part filled when its five seconds are up, expires
at 5.000001s:

```console
$ hgl run .
1970-01-01T00:00:01.000001Z  "part filled: 40"
1970-01-01T00:00:03.000001Z  "part filled: 50"
1970-01-01T00:00:05.000001Z  "expired"
ran examples.order_lifecycle.replay on hgraph: 3 publications
```

`--arg` replaces an argument of the entry with a constant
([RUN-2][execution]). An order of 50 is filled by the second fill, and
does not expire:

```console
$ hgl run . --arg quantity=50
1970-01-01T00:00:01.000001Z  "part filled: 40"
1970-01-01T00:00:03.000001Z  "filled"
ran examples.order_lifecycle.replay on hgraph: 2 publications
```

[source-text]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-capabilities]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[core-formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
