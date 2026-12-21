# Services and adaptors

`services-and-adaptors.md`

## SVC-1

analyser: planned

- Distinguishes adaptors serving channels from adaptors serving feeds, subscribes and requests.

## SVC-2

parser: partial

- Parses `feed`, `subscribe`, `request` and `channel` declarations without bodies: generic parameters, configuration parameters, parameters, an optional result and `requires`, in one permissive form (`InterfaceDecl`).
- Item 7 (LEX-10): each word begins a declaration only where a top-level item begins, after `export` too (not across a blank line), and a name follows on its line; elsewhere it is a name. `adaptor` also after `native` and as a test's declaration.
- Left: `publish` and item 8 (one parameter, no result; #2009); the shapes of items 1 to 5 (parameter counts, marks, defaults, a `request`'s `timeout`) are the analyser's (#1995).

analyser: planned

- Registers interface declarations by kind and signature.

## SVC-3

parser: done

- A call's `{path: ...}` and `{timeout: ...}` are calls with configuration (EXPR-10); nothing new is parsed.
- SVC-3a item 3: `quotes{path: "venue.b"}` given as an argument with no call is an `InterfaceReference`, grouped in parentheses too (EXPR-1).

analyser: planned

- Gives interfaces nominal `(module, name)` identity and distinguishes bound instances by path.

## SVC-4

analyser: planned

- Reads a `feed` call with no input as one shared connection per bound instance.

hgraph: planned

- Shares one `feed` stream across every client of a bound instance.

## SVC-5

analyser: planned

- Types a `subscribe` call by its key and output.

hgraph: planned

- Shares one `subscribe` stream across clients with equal keys on an instance.

## SVC-6

analyser: planned

- Requires an atomic argument on a `request` call.

hgraph: planned

- Issues one request per tick and delivers its response or cancels on removal or run end.

## SVC-7

analyser: planned

- Types a `request` call as `response<Req, Resp>`.

hgraph: planned

- Client removal cancels outstanding requests for the whole cycle (SVC-9). A reply takes priority over a timeout for a request still outstanding.

## SVC-8

hgraph: planned

- Delivers at most one response per cycle to each `request` call in FIFO best-effort order.

## SVC-9

analyser: planned

- Exposes `keys`, `requests`, a `publish`'s member (under its parameter's name, with no output) and channel send streams inside the serving adaptor's scope.

## SVC-10

parser: partial

- Parses `adaptor name<...>{options} serves a, m::b, c<T> requires ... { ... }` (`AdaptorDecl`, `ServesClause`, `Served`).
- `name = expr` and `m::name = expr` in the body are `AssignStmt`s. A qualified place takes `=` only, and no index (`m::x[0] = v`, `m::x += v` are rejected, EXPR-3).
- Left: whether `name = expr` is an `output_assignment` or EXPR-3's assignment (item 5) is the analyser's (#1995).

analyser: planned

- Typechecks an adaptor's body as a graph serving all named interfaces; a `publish` exposes its parameter-named member and has no output to assign.

## SVC-11

parser: partial

- Parses `bind{options} target<...>{options} at path` (`BindStmt`, `BindTarget`) where a top-level item begins and where a test's statement begins, when a name follows the word on its line, or its braces across at most one line break (LEX-10, LEX-5). `bind(x)` and `bind{a: 1}(x)` stay calls. In a function body `bind` is a name (item 3).
- A test's `bind` after its other statements, or with its `}` on its line, is reported (TST-3).
- Left: a `bind` among a module's items is read as one for the analyser to reject (`application.statement`, #1996).

analyser: planned

- Validates `bind` selection and uniqueness per instance in applications and tests.

## SVC-12

analyser: planned

- Resolves unpathed channel calls inside an adaptor to the path the adaptor is bound at.

## SVC-13

analyser: planned

- Restricts channel calls to adaptors serving interfaces or other channels.

## SVC-14

parser: partial

- Parses `channel` declarations with an optional parameter and an optional result type.
- Left: at most one parameter is the analyser's (#1996).

analyser: planned

- Checks channel call arity and statement/connection usage by direction.

## SVC-15

analyser: planned

- Disallows configuration parameters on `channel` declarations.

## SVC-16

parser: done

- `burst(...)`, `burst{max_burst: n}(...)` and `conflate(...)` are calls with configuration (EXPR-10); nothing new is parsed.

analyser: planned

- Checks channel call reception options and resulting connection types: `burst` has one form and gives `atomic<list<delta<R>>>`, a member for each arrival taken; no `merge`.

## SVC-17

analyser: planned

- Exposes channel link status as `channel_status` on the calling adaptor.

## SVC-18

hgraph: planned

- Sends channel values without implicit delivery receipts.

## SVC-19

hgraph: planned

- Delivers channel arrivals in arrival order in cycles starting after they become pending.

## SVC-20

parser: done

- `max_pending` is an entry of the `bind`'s own braces, before the target.

hgraph: planned

- Bounds native adaptor pending arrival queues by `max_pending`.

## SVC-21

analyser: planned

- Determines service cycle latency solely from the serving adaptor's graph.

## SVC-22

hgraph: planned

- Ranks adaptor output nodes before client readers in the same cycle, except graph-answered responses.

## SVC-23

lowering: planned

- Inserts feedback edges on client-to-adaptor inputs only where an output depends on the input; the result assigned for a served channel is not judged (item 2).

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

parser: partial

- Parses `native adaptor` declarations, `export` on the bodiless form only, and the part's implementation with a native contract body (`NativeAdaptorDecl`). A test reports one (TST-1).
- Left: one served channel, the hooks, and `{}` as no implementation are the analyser's (#1996).

analyser: planned

- Validates `native adaptor` signatures and served channels.

## SVC-31

hgraph: planned

- Emits native adaptor bindings conforming to Core's services contract (`CSVC-9`).

## SVC-32

analyser: planned

- Binds a channel's parameter member on its name inside an HGL adaptor serving that channel.

## SVC-33

analyser: planned

- Exposes `<channel>.error` as an `error` connection on the calling adaptor.

## SVC-34

hgraph: planned

- Starts HGL-served channel status as `connected` and applies simulated status updates.

## SVC-35

analyser: planned

- Requires a generic adaptor to forward its exact generic parameters to every interface it serves.

## SVC-36

analyser: planned

- Enforces whole-value crossing on `request`, `subscribe` keys and `channel` sends; an arrival may be partial.

## SVC-37

hgraph: planned

- Tracks a `subscribe` client's result dynamically by its key connection (`TIME-10`).

## SVC-38

parser: done

- Output assignments (`name = expr`, `m::name = expr`) are statements (`AssignStmt`).

analyser: planned

- Requires adaptor output assignments to stand directly in the adaptor's body.

## SVC-39

lowering: planned

- Rejects connection cycles across the combined graph of entry and bound adaptors once feedback is placed. Separately, rejects any cycle of calls among adaptors containing a `feed`, `subscribe` or `publish` even when feedback breaks every connection cycle (item 4).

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

- Forbids hiding served interface names, called channels or their import aliases inside an adaptor.

## SVC-44

analyser: planned

- Checks `bind{max_status_pending: ...}` as a positive `i64` constant.

## SVC-47

analyser: planned

- Checks `reset` on a channel call as a `signal`-mode connection parameter.

## SVC-48

analyser: planned

- Rejects a channel parameter named `status` at declaration (`subscribe` and `request` parameters may still be named `status`).

## SVC-49

parser: partial

- `wire.status = x` and `m::wire.status = x` are `AssignStmt`s whose place is a member of a name, qualified or not. A qualified place takes one member and `=` only (`m::x.y.z = v` is rejected).
- Left: whether one is a `status_assignment` or EXPR-3's assignment (item 1) is the analyser's (#1996).

analyser: planned

- Admits `wire.status = value` in an HGL adaptor serving channel `wire`.

## SVC-50

analyser: planned

- Admits a `publish` as a service taking one ticking input with no output, no key and no queue.

lowering: planned

- Tracks `publish` instances and clients with no queue.

hgraph: planned

- Wires each client's stream to the serving adaptor under a `requestor_id`, with no key, no output and no queue.

## SVC-51

parser: planned

- Parses `publish name(parameter: T)` declarations without bodies (`grammar.ebnf`).

analyser: planned

- Checks `publish` declarations (one plain parameter, no result type, no configuration parameter), client calls as statements and `publish` fitting a function type with no result.

## SVC-52

analyser: planned

- Exposes a served `publish`'s member under its parameter's name as a read-only `dict<requestor_id, T>` connection inside the adaptor's body.

## SVC-53

lowering: planned

- Treats a `publish`'s dictionary as an input of `SVC-23`'s dependence test and places a feedback where a judged service output depends on it.

hgraph: planned

- Delivers a `publish`'s dictionary in the same cycle or through feedback one smallest step later.
- Across feedback, a window sampled on join (SVC-52) delivers its held values without a delta or removal, even on a coincident arrival. Each ordinary arrival crosses as a delta one smallest step later, including the first in a nested window of a continuing entry (item 7). [hgl_core#636](https://github.com/hhenson/hgl_core/issues/636) tracks Core alignment.

## SVC-54

analyser: planned

- Restricts a `publish`'s parameter to a temporal input type with no `signal` at any depth (outside a `delta` argument) and no `?` on the whole type (`list<i64?>` is allowed, `i64?` and `rolling_window<f64, 3>?` are not; `CSVC-44` item 1); a `rolling_window` is accepted.

## SVC-55

hgraph: planned

- Keeps an entry for a `publish`'s client while its argument is valid, joining with what the argument holds and leaving on invalidation or removal with no last value and no tick in the removal cycle.
