## CAP-1

analyser: done

- `inject` binds each capability but `out` to a local of the native type core declares for it; a property is read with its type and not assigned, and no call constructs the type (with TIME-8 and NATIVE-6)

hgraph: done

- Uses the declared native capability type and emits its properties as ordinary reads in
  their admitted scopes.

## CAP-2

analyser: done

- `log_message` and `log_debug`, `log_info`, `log_warning`, `log_error` are core's declarations, typed as any call; `logger.level` is a `LogLevel`

hgraph: done

- Supplies the run logger and emits its property read, `log_message` and the
  standard HGL message helpers.
- `log_message` is HGL over core's private native `log`. The runtime library has the
  function under both names, so that core can make `log_message` the native (#2359).

hgl-rust: partial

- Writes core's helpers, its native `log` and `logger.level`. The engine keeps no text: the
  host of a run takes the records (`Given::log`), and that of the tests writes each
  to its error stream.

## CAP-3

analyser: done

- A clock's four properties, each with its type

hgraph: done

- Supplies the evaluation clock and its four distinct observations, including the cycle
  interval.

hgl-rust: partial

- `clock.now` is checked against the datetime domain (TYPE-2). A hook and a value
  function that is lent the clock read its four properties (`nodes::capabilities`). A
  node is `CLOCKED` only where it can read `now` or `cycle_time`.
- Left: a clock bound to a `let`.

## CAP-4

analyser: done

- A scheduler's three properties, `is_scheduled_now` among them; `schedule` with a `duration` or a `datetime`, a `tag` and `on_wall_clock`; `un_schedule`, with a tag or without, and `reset`

lowering: done

- An `inject scheduler` gives the node a timer: `scheduled()` holds where a wake it asked for is due (`hgl_lower::nodes::Timer`).

hgraph: done

- Supplies scheduler state and writes schedule, cancellation and reset using the SDK
  adapter. Distinguishes due scheduler wakes from input ticks. A cancellation
  with an omitted or null tag removes only the earliest untagged pending wake.
- Drops a nonfuture dated request on either clock, except for the node's first
  evaluation when asked at the current time in `start`. Logs the node's
  display name and the requested time on its first drop, then counts later
  drops at stop (TIME-8).

hgl-rust: partial

- After the evaluation-time check (TIME-8), a dated wall-clock request checks the clock and the resulting wake before
  replacing a pending wake (TYPE-2).
- Generated nodes call each operation and read each property, in `start`, `when` and a
  value function. A node has `DROPS` only where it can ask for a wake at a `datetime`
  (`hgl_lower::capabilities`).
- Left: a scheduler bound to a `let`.

## CAP-5

analyser: done

- An alarm has no property, and a node injects it or `scheduler` (TIME-8)
- `schedule` on it takes a `duration` or a `datetime`, and neither a tag nor a clock

lowering: done

- An `inject alarm` gives the node a timer: `scheduled()` holds at an alarm wake no active input caused (`hgl_lower::nodes::Timer`, TIME-11).

hgraph: done

- Supplies the alarm adapter and emits duration or datetime scheduling, retaining the
  earliest outstanding wake.
- Uses the same dated-wake rules and per-node warning as the scheduler (TIME-8).

hgl-rust: partial

- As the scheduler (CAP-4), with one wake, and `scheduled()` only where no active input
  woke the node.

## CAP-6

analyser: partial

- `get`, `has` and `put` on the global store, through core's candidates: the key a `str` that is a constant expression (`argument.constant`, FN-1), and `get` gives a `result<V, error>`, with V written by the caller or inferred from the place
- A `"run.output"` key the text fixes is rejected (`store.reserved_key`):
  a constant expression, or a `const` argument or generic value given
  through the calls that reach it. An instance rejection is reported at
  the call that fixes the key (GEN-7). Source is the earlier place; the
  target's operation checks every key.
- A key that can differ between the calls of a cycle is not checked in
  source: one computed on the way round, exchanged with another `const`
  parameter in any function of the cycle, or given anew by a literal or a
  default. A cycle closed through an operator's candidates is one. No
  instance is made to check each key such a cycle reaches; an instance
  another check needs still leaves the key to the run (TIME-12).
- A known key is used with one type in a program. A `put` or a `get` of a
  different type than an earlier use is `store.key_type` (TIME-12). So is one
  in the body of an anonymous function called on the spot (FN-7, #4404).
  In a generic function each instance supplies the payload type for a fixed
  key in that body (GEN-7, #4729).
- Core's private `_store_put` participates in the same key and type checks as `put`.
- A helper outside the cycle given a changing key is the run's on that
  route, even where it formats its key and an instance is made for each
  key: the instance records no fixed proof of a key its route leaves to
  the run (#877).
- A key forwarded to multiple aliased `const` parameters remains fixed.
  Store-cycle classification follows the candidates each type instance
  selects, with symbolic keys; an unselected candidate closes no cycle.
- Fixed-key proofs belong to each call route. An unused entry with other
  types or distinct aliases does not delay an independent fixed call.
- Entry aliases include repeated reads of a named constant, a fixed field,
  list or tuple position, or a primitive expression computed before the
  cycle. Equal source-known strings share that entry symmetrically across
  literals, direct aliases and primitive expressions. Distinct projections
  stay distinct; computing a key again on a recursive edge still leaves its
  check to the operation.

lowering: partial

- A child's plan lists the outer names of the run store it binds (`hgl_lower::selection`).
- `store::Keys::of` projects keys fixed by a node's or source's configuration
  for attachment checks (TIME-8, TIME-12). It follows helper calls and
  defaults and identifies core's recorder separately (CRUN-8).
- Left: keys used only in helpers' `expect` conditions (#3440). The target
  checks each operation at evaluation.

hgraph: partial

- Reads a store entry as a whole result before applying the recorded form, and writes
  supported ordinary payloads before a run, at graph build and in hooks.
- A stored nullable value reads back through an explicitly typed `get<V?>`. A
  stored null is successful and the key remains present.
- Reading an absent store key gives `value.missing_key`, the same code as a
  strict dictionary lookup (ERR-6).
- Reading or writing a key whose stored type differs gives `store.key_type`.
- Every store operation checks its key as it is evaluated, and fails with
  `store.reserved_key` on `"run.output"`. The check follows the call's
  arguments, each evaluated once in the order written (EXPR-2), and comes
  before the operation runs. Only core's recorder, which keeps the run's
  output under that key, writes it (TIME-8).
- Earlier places fail a key the graph fixes: a graph's call as the graph
  is built, and a node's keys its configuration fixes, its own and those it
  hands helpers, when the SDK attaches it, before any start hook. A key
  that can differ between the calls of a cycle is left to the operation.
- Branches and mapping children use the run's store in wiring, including reads
  that determine their wiring (FN-9, CRUN-7).
- Left: not itemised; the target reports each form it does not write.

hgl-rust: partial

- `get`, `has` and `put` in every hook, in a value function, and in a graph as it is built:
  a `put`, a `let` and an argument of a call (`graphs::store`). Types that share a Rust
  type keep keys of their own (`Store::get_of`).
- Left: in a graph, a store read in an `if`, a loop or a lifted call. A key that a node's
  settings give, which has to be checked as the graph is built.

## CAP-7

analyser: done

- `run_config` binds a local of core's native `RunConfig`, whose `start`, `end` and `length` are read with their types; no call constructs it (RUN-6)

hgraph: done

- Exposes the supplied start, end and length as nullable properties, distinct from the
  bounds resolved for execution.

hgl-rust: partial

- An integration test injects it, with computed entries too, and reads each property.
- Left: that of an application.

## CAP-8

hgraph: partial

- The runtime selects the earliest untagged wake for bare cancellation.
  The SDK continues to supply pending queries across all wakes, named
  cancellation, reset and delivery. Tests: `scheduler_tests.cpp`.
- Coverage for the clock and logger entries is tracked with CAP-2 and CAP-3.
  Core's comment examples still need to run as tests (#458).

hgl-rust: partial

- The engine reads UTC in real time and adds elapsed cycle time in simulation.
  UTC fractions before 1970 round down to the preceding microsecond.
  See `graph::given` and `given::tests`. Generated nodes read each property (CAP-2 to CAP-4).

## CAP-9

analyser: done

- The analyser checks known settings of `make_buffer_pool`, including results of value calls, against condition 5. Invalid settings report `constant.failure` in constants, adaptor defaults and binds (UNIT-13, UNIT-8, ERR-9). Tests include `buffer_pools`.

hgraph: done

- `BufferPool` is the runtime library's (`buffer_pool.h`): `make_buffer_pool`, `used_bytes`, `kept_bytes`, the run's own pool and those a program makes (#2825). Tests: `demo.pools`.
