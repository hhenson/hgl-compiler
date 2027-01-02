## TIME-10

analyser: done

- A `ref` parameter's `valid`, `modified` and `last_modified` are endpoint operations as any input's are (FN-16)

lowering: partial

- A child of a connection is followed by its readers as its designation changes (`hgl_lower::wire::children`).
- `hgl_lower::references` tracks captured selection inputs that may flow to a reference input or whole-parameter designation follower while tracking reference-preserving returns separately, stopping backward demand at nullable widening including widened bindings and returns (TYPE-14), and keeping a value route for child projections, fixed-list iterations (CTRL-15), nullable widenings, and non-whole node designation followers (#2051).
- `hgl_lower::references::capture_references` finds the `capture` inputs that may flow to a reference input, and those also projected; `graph_routes` finds a graph's parameters needing both routes, and those it may return with their designation (#2105).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Concrete fields follow the ordinary reader's designation after an indexed write, including a fixed lookup of a temporary dictionary key or growing-list position. A move samples the new entry even when both entries have the same producer. A missing key gives no fields until it appears (`given.held`, IDX-6, #4054).
- A growing-list selector observes index invalidation and publishes an empty designation. A valid index resumes selection (EXPR-7, TIME-1).
- Dropping a silent dictionary clears vacant list sizes and warming windows
  before removing keys. Saved references see the loss in the removal cycle
  (END-10, TYPE-16, EXPR-7). See `list_endpoints_tests.cpp`.
- A dictionary selector publishes the same empty designation for an invalid
  key and a missing entry. It drops the dictionary and pending child watches
  on key loss and samples the selected entry on recovery (IDX-6, #2170).
- Uses hgraph reference ports to follow endpoint rebinding without re-evaluating the
  designating node. Supports sampled, whole-input, fixed-list and growing-list child,
  dictionary entry, struct field and tuple position designations, of an ordinary input or
  a `ref` parameter. The follower refresh runs as the node ends, also where a handler
  fails, so a reader observes only the final designation of a wake (ERR-8, #5263).
- Several designations in one evaluation are one change, and none where they restore the live one held before.
  The first write after expiry is a change also through an index that the list does not reach (#5263).
- An executed return or assignment of an ordinary input to a `ref` result
  publishes a valid empty designation if the source holds no reference.
  The selected path also publishes an empty designation on loss and follows
  rebinding without another handler invocation (FN-16, TIME-7, MAP-8, #2166).
- A dictionary entry or list position that is removed is not valid in that cycle for an ordinary reader
  that a saved reference gave it to, and the reader is woken, including on loss
  of a valid empty collection or zero-child composite (END-10, #2342, #3196).
- A struct, tuple or fixed list made of separate connections (EXPR-9, EXPR-15) is a designation from the first
  cycle, as one with a single source is: given to a `ref` parameter, followed by a `ref` result, or taken as a
  `REF` by a map, a branch or a `capture` (`hglrt::designated`, #2618). A part that is a `ref` result and comes to
  designate another endpoint leaves the whole's designation as it is.
- A node observes a nonempty fixed-list input's designation when it subscribes to the list,
  reads its modification or delta, or passes it directly to a matching result. Direct forwarding
  also observes a passive input, so a handler woken by another input can sample its new designation
  (TIME-7, #5176). The observer is a second `REF` input
  on the same port (`hgl.designation.input.N`; `hgl_lower::nodes::observed_inputs`). The observer is
  declared passive, so hgraph schedules nothing for it at start. The generated start hook subscribes it
  where a handler subscribes to the list, and `activate` and `passivate` change both subscriptions (END-5).
  A switch that publishes nothing still wakes an active reader, and `modified(q)` is true of a list so
  given that has something valid (TIME-3). An observer evaluation with nothing valid to sample needs
  another wake source or a loss of the value the reader held (TIME-3, END-4). Where the observer
  ticks, the reader was given another list whole (a `ref` result, a temporal `if`, a projection such as
  `rows[-1]` that moves as a list shrinks): `delta_value` reports each valid position as updated, a row of a
  list of lists as a whole, and as removed each position that the reader held in the old list and that has no
  value in the new one, read by `delta_value` or recorded (CTRL-13.2, TIME-10, TYPE-16e.1, END-3, #2169, #3021). That includes a whole switch onto a held bid or row that is shared with the old list, whose
  link stays bound and publishes nothing. Where it does not tick, the list is the reader's own and every
  removal is kept: a stable list whose forwarding bid switches as the ask withdraws, and a list assembled from
  separate connections whose bid alone switches. An argument that reaches such a node is routed as a `REF`
  across a switch or branch boundary, as a `ref` parameter's is (`references`); a node whose `ref` result
  follows a child of that list takes the `REF` for its observer and the value route for the child. hgraph's
  per-position sampled flags and links cannot tell these apart. A nonempty fixed list with no valid position
  is invalid and silent (TIME-9), and a zero-length one has no position to remove. A window position of a list
  given to a reader that held another reports no arrival of the cycle, its first included, held rather than
  received (TIME-10, TYPE-11); a reader that held none (a first bind), and one the list stays with, receive
  each. A position read on its own (`delta_value(q[0])`, or through `let row = q[0]`) takes the list's
  designation. A runtime node counts the designations (`DesignationCount`), which the reader takes passively, so
  a reader first evaluated at the switch still knows it held a list. A `stop` reads as the last evaluation did. A valid position of a list given to the reader is modified for it, quiet as it may be (`modified(q[0])`, `modified(row)`, a window too), with or without a delta read; modification is separate from delta availability, which a window lacks there. A quiet position of a kept list stays silent. A row bound with `let row = q[0]` and given to a value helper or an anonymous function carries the reader's decision for its list, so the helper's `modified(row)` and `delta_value(row)` agree with the node's (FN-14). A list captured by a helper carries the same standing, and a row the helper binds from it reads with it; a nested helper is given it too. A row of a list the node does not observe reads plain. A reader that only checks `modified(q)` or returns a valid position also sees the switch. Repeating the designation stays quiet (#2350). A struct, tuple, nullable or dictionary position of a list given to the reader reports each field, position and key that holds a value, at every depth, quiet or shared, and those that a switch lost; a set reports what the reader gained and lost (CTRL-13, #5233, `demo.passed_on`). The same holds of `delta_value(q[0])` and of a position passed on (TIME-7). Left: a growing list is decided by hgraph's own report at the list; and a read through a reader
  variant (`result` or `T?` inputs) keeps the plain delta.
- A keyed map samples each switched split independently. A `ref` reader observes the
  selected entry's designation. The map's membership reader leaves the selected
  set's sample visible to ordinary readers (MAP-2, MAP-5, END-10, #2061).
- Parent `switch_` boundaries pass `::hgraph::REF<S>` for captured inputs that flow to
  a reference input (including across forwarding graphs and sink branches), keeping a
  value route beside it when the same input also needs a value route, keeping captured
  `var` bindings mutable, updating reference routes on rebinding, propagating them
  through aliases and calls returning an input unchanged, and passing both ports to a node's `*_refs_`
  helper when its `ref` result also follows a child of a `ref` parameter (#2051).
- A `capture` child takes such an input as `::hgraph::REF<S>`, keeping its
  designation, and also as `S` where the call projects it. A graph that projects
  a parameter and gives it to a reference input has a `*_refs_` form that takes
  its designation separately. A graph that may return a parameter, through any
  return other than a selection over a connection, has a `*_refs_` form
  returning the value and designation as a pair, which a caller holding the
  designation calls (#2105). An anonymous function is written in that form where
  its call holds a separate designation (#2120).
- A `map` child takes an argument given whole, and a captured connection, as
  `::hgraph::REF<S>` where the callback gives it to a reference input, and also as
  `S` where the callback projects it. The callback of an ordered `reduce` takes its
  captures the same way (MAP-2, RED-5, FN-14, #2052, #2120).
- Filters hgraph's `schedule_on_start` callback for active `ref` parameters in each
  node's start cycle unless a genuine initial designation, an active input wake
  (including an observed list designation or a sampled input on branch entry), or
  a due timer woke the node; runs before
  input-reading `expect` checks and handlers, keeps a delayed first evaluation active,
  and keeps later active withdrawals (verified on SDK 0.9.35; recheck on 0.9.36 under
  #1930, #2050). A start-cycle initial designation with no payload also passes the
  wake guards of a `ref` result's designation prologue and of failure-watched
  inputs (ERR-12, ERR-15), and is an input wake ahead of a due alarm (TIME-11);
  a later evaluation still needs a tick (#2098).
- Left: A child reached through a list position or a dictionary entry, `rows[idx].value` of a `list<Row>`, is reported as unsupported (FN-16).
  Widening `ref T` to `ref T?` fails in hgraph.

hgl-rust: partial

- In the root graph, a chain forwarding only whole endpoint names leaves value notifications to the value reader (#4825).
- A hand-wired key selection starts with a designation even for an absent
  key. Ordinary readers wake once on loss and sample the entry on recovery.
  See `graph::refs` and `graph::selections` (#3860).
- A generated graph selects an entry of a dictionary of scalars by key, and a tick
  of another entry wakes no reader of it (#4599). Each part of an entry that is a
  struct, a tuple or a fixed list is followed alone (#4608).
- A member of a `map` that follows one part of its entry does not hear of it again where
  another walk at the same time edits only a sibling (TIME-3, CTRL-13, #5261).
  So too where the member that gives the entry puts it together from parts (#5267).
  Nor does a reader of a part selected by key, where that walk edits a sibling or another
  entry, or gives the same key again (#5628).
  Equal writes still publish through a continuing switch, and a move samples the new field
  (#4825). Tested in `graph::rewalk`.
- A generated `ref` parameter is asked for its reference alone, and wakes its node by that alone. A branch, a
  member of a `map` and a step of a `reduce` keep the reference that a connection of the graph around follows
  (#5301). See `graph::refs::brought_in`.
- Each scalar or nullable leaf of a composite entry selected by key (`book[k].bid`) is a resolver of that
  entry's leaf (`Wiring::select_leaf`), so a `ref` input or `ref` result follows or expires with that entry
  (END-10, #6050). A scalar split entry of a `map` with explicit `keys`, an outer join or a non-first left
  join tracks entry presence apart from value ticks (`NamedLink::Split`), so a `ref` reader or an ordinary
  input followed by a `ref` result wakes on arrival and loss (MAP-8, #6050). Independent fields and fixed
  positions of structs, tuples and fixed lists keep separate designation tracking (`hgl_rust::designations`,
  TYPE-5, #6050).
- Left: references to composites and to collections, and one that an argument of a `capture` carries to a `ref`
  parameter, also through a graph that the `capture` calls (ERR-8.3). The
  engine copies what leaves a branch, a member of a `map`, a step of a `reduce` or a `capture`, so the
  designation is lost there. A `ref` input that is given such a connection is refused, through graph calls
  too, and where a function at a position of a fixed list captures it (`hgl_rust::designations`, CTRL-13,
  MAP-7, MAP-10). So is an entry that a live key chose, once it left a `capture`. So too: a composite entry
  of a split argument of a `map` that a member can lack (which goes through `OwnLeaf`), and a `ref` result
  that samples a missing-capable scalar split entry (whose `To::At` would not expire on removal, END-10,
  MAP-8, #6050).
