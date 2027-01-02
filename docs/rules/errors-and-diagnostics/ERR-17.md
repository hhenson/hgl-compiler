## ERR-17

lowering: partial

- Hook values keep the source location of each operation, including a checked result or nullable read (ERR-17.3, #3556).
- A captured call is at the name it calls, and its boundary at `capture` (ERR-17.3, ERR-17.7, #3381).
- Lifted bodies use the operator token or callable name. Attribution through core and run reporting belong to the target.

hgraph: partial

- An operation in a callback emitted with core’s `map` retains its own line for a failed `expect` (ERR-17.3, FN-20). Tests in `checked_calls`.
- A captured hook failure keeps its HGL raise site when it escapes during
  teardown or restart, including through an enclosing capture (ERR-8).
- Value operations, hooks, yields and writes report their HGL places. A false
  guard reports its call and declaration. Core inherits the external call.
- ERR-4: a capture publishes the first place with the error, outside its
  message and context. Reraising it preserves that place. Bounds name the run
  and a native adaptor names its bind. Tested by `audit.failure_places`,
  `expect_guards`, `capture_tests` and `connector_tests`.
- ERR-4, FN-3: calls whose configurations hold the same errors, their
  contexts and places included, share a node. Errors that differ only there
  keep two. Tested by `demo.configurations` and `tests::sources`.
- ERR-4, FN-3: constant connections compare error provenance when sharing
  nodes, including errors in tuples, fixed lists and nested structs. Tested
  by `demo.constant_connections` and `tests::sources`.
- Left (#5032): hgraph replaces a failure inside the node that threw it, and
  drops its place. Where hand-written C++ holds a failure and equal ones from
  other places can account for the one thrown, the error says that its place is
  not known. An `ExecutionFailure` thrown without `count_failure`, against its
  contract, can still have the place of an equal failure that is held.
- Left: user native temporal functions are unsupported by this target.
  Cross-target coverage still depends on the other targets.

hgl-rust: partial

- Following a reference preserves the first failure by rank (TIME-2, #3796).
- Reports a bounds failure at its `eval` (item 5). Preserves the first failure
  and a later stop failure under `assert raises` (item 6), also where the first is that of
  another `stop`. Both name the members and branches that they come from (ERR-4, #5224).
- A panic in the key lookup of a map that stops, or in the cleanup of a mesh member, counts
  as such a stop failure, so a later one is reported beside it (item 6, #5240). The lookups
  of one map count once. Tested by `map_ends` and `mesh`.
- Scalar arithmetic in value functions, written nodes and lifted calls reports the failing
  operator’s line (ERR-17.3). The first lifted call in wiring can fail even when
  only a later result is read (ERR-17.5).
- The `.error` of a generated `capture` keeps the line of the operation that failed, and
  one raised again keeps its first line (items 3 and 7, #5191).
- A false `expect` of a value function is at its call, and the report names the line of the
  `expect` too (item 3, #5191). So is one of a `convert` that gives the text of a part (#5268),
  and one of a node or a source, at the first of its equal calls (item 5, #5304).
- Left: locations for other native nodes and adaptors.
- A source passes the yield site to the writer even after suspension. A late write that fails is at its `yield`, also where the position stands on a later line (#5732). Both targets are held to the lines of a failing payload, time and late write by `source_failures.hgl`.
- Left: cross-target checks of a computed field and of a write that fails at once, in a source or a hook, where either is on several lines.
