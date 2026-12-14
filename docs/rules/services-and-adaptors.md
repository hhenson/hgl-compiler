# Services and adaptors

`services-and-adaptors.md`

## SVC-1

analyser: planned

- Distinguishes adaptors serving channels from adaptors serving feeds, subscribes and requests.

## SVC-2

parser: planned

- Parses `feed`, `subscribe`, `request` and `channel` interface declarations without bodies.

analyser: planned

- Registers interface declarations by kind and signature.

## SVC-3

analyser: planned

- Gives interfaces nominal `(module, name)` identity and distinguishes bound instances by path.

## SVC-4

analyser: planned

- Reads a `feed` call with no input as one shared connection per bound instance.

transpiler: planned

- Shares one `feed` stream across every client of a bound instance.

## SVC-5

analyser: planned

- Types a `subscribe` call by its key and output.

transpiler: planned

- Shares one `subscribe` stream across clients with equal keys on an instance.

## SVC-6

analyser: planned

- Requires an atomic argument on a `request` call.

transpiler: planned

- Issues one request per tick and delivers its response or cancels on removal or run end.

## SVC-7

analyser: planned

- Types a `request` call as `response<Req, Resp>`.

## SVC-8

transpiler: planned

- Delivers at most one response per cycle to each `request` call in FIFO best-effort order.

## SVC-9

analyser: planned

- Exposes `keys`, `requests` and channel send streams inside the serving adaptor's scope.

## SVC-10

parser: planned

- Parses `adaptor name{options} serves ... { ... }` declarations.

analyser: planned

- Typechecks an adaptor's body as a graph serving all named interfaces.

## SVC-11

parser: planned

- Parses `bind` statements in applications and tests.

analyser: planned

- Validates `bind` selection and uniqueness per instance in applications and tests.

## SVC-12

analyser: planned

- Resolves unpathed channel calls inside an adaptor to the path the adaptor is bound at.

## SVC-13

analyser: planned

- Restricts channel calls to adaptors serving interfaces or other channels.

## SVC-14

parser: planned

- Parses `channel` declarations with optional single parameter and optional return type.

analyser: planned

- Checks channel call arity and statement/connection usage by direction.

## SVC-15

analyser: planned

- Disallows configuration parameters on `channel` declarations.

## SVC-16

parser: planned

- Parses channel call reception modifiers (`conflate`, `burst`, etc.).

analyser: planned

- Checks channel call reception options and resulting connection types.

## SVC-17

analyser: planned

- Exposes channel link status as `channel_status` on the calling adaptor.

## SVC-18

transpiler: planned

- Sends channel values without implicit delivery receipts.

## SVC-19

transpiler: planned

- Delivers channel arrivals in arrival order in cycles starting after they become pending.

## SVC-20

parser: planned

- Parses `max_pending` in `bind` configuration.

transpiler: planned

- Bounds native adaptor pending arrival queues by `max_pending`.

## SVC-21

analyser: planned

- Determines service cycle latency solely from the serving adaptor's graph.

## SVC-22

transpiler: planned

- Ranks adaptor output nodes before client readers in the same cycle, except graph-answered responses.

## SVC-23

analyser: planned

- Inserts feedback edges on client-to-adaptor inputs only where an output depends on the input.

## SVC-24

analyser: planned

- Routes graph-answered `request` outputs across feedback so requests take two cycles.

## SVC-25

analyser: planned

- Treats channel outputs as cycle-independent of channel inputs.

## SVC-27

analyser: planned

- Admits channel-free adaptors in simulation `eval` runs as in real time.

## SVC-28

analyser: planned

- Admits HGL adaptors serving channels in simulation and rejects native adaptors under `eval`.

## SVC-29

runner: planned

- Records and replays `feed` outputs and `subscribe` keys/assigned dictionaries (`request` has no replay wrapper and matches only recorded requests).

## SVC-30

parser: planned

- Parses `native adaptor` declarations and optional native contract bodies.

analyser: planned

- Validates `native adaptor` signatures and served channels.

## SVC-31

transpiler: planned

- Emits native adaptor bindings conforming to Core's services contract (`CSVC-9`).

## SVC-32

analyser: planned

- Binds a channel's parameter member on its name inside an HGL adaptor serving that channel.

## SVC-33

analyser: planned

- Exposes `<channel>.error` as an `error` connection on the calling adaptor.

## SVC-34

transpiler: planned

- Starts HGL-served channel status as `connected` and applies simulated status updates.

## SVC-35

analyser: planned

- Requires a generic adaptor to forward its exact generic parameters to every interface it serves.

## SVC-36

analyser: planned

- Enforces whole-value crossing on `request`, `subscribe` keys and `channel` transfers.

## SVC-37

transpiler: planned

- Tracks a `subscribe` client's result dynamically by its key connection (`TIME-10`).

## SVC-38

parser: planned

- Parses output assignments (`name = expr`) as statements.

analyser: planned

- Requires adaptor output assignments to stand directly in the adaptor's body.

## SVC-39

analyser: planned

- Rejects connection cycles across the combined graph of entry and bound adaptors once feedback is placed.

## SVC-40

analyser: planned

- Allows channel calls in temporal `if`/`switch` branches and rejects them in `map` callback functions.

## SVC-41

analyser: planned

- Rejects `rolling_window`, `signal` (outside a `delta` argument), and non-ordinary `T?` nullables in channel parameter and result types.

## SVC-42

analyser: planned

- Requires `request` parameters and `subscribe` keys to be non-nullable atomic types.

## SVC-43

analyser: planned

- Proposed: forbids hiding served interface names, called channels or their import aliases inside an adaptor.

## SVC-44

analyser: planned

- Checks `bind{max_status_pending: ...}` as a positive `i64` constant.

## SVC-46

analyser: planned

- Proposed: checks `burst`'s optional `merge: bool` configuration parameter at admission.

## SVC-47

analyser: planned

- Proposed: checks `reset` on a channel call as a `signal`-mode connection parameter.

## SVC-48

analyser: planned

- Proposed: rejects a channel parameter named `status` at declaration (`subscribe` and `request` parameters may still be named `status`).

## SVC-49

parser: planned

- Proposed: parses `status_assignment` (`name.member = expression`) as a statement (`grammar.ebnf`).

analyser: planned

- Proposed: admits `wire.status = value` in an HGL adaptor serving channel `wire`.
