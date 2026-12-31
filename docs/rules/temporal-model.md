# Temporal model

`temporal-model.md`

## TIME-1

analyser: partial

- A temporal input's payload is read where its `when` header or a guard proves it valid, and nowhere else: unguarded in a `when` or in `stop` (`payload.unguarded`, TIME-4, TIME-5), in `start` (`input.lifecycle`), in a `state`'s initialiser (`state.input_read`) and in a `cache`'s, which runs on every start (`cache.input_read`, TIME-5 and TIME-6)
- A read in an anonymous function is held to the admission where the function is written (FN-14), the callee of a call among them, which is read as any expression is
- An endpoint operation observes an invalid endpoint with no guard
- A child of a type with children, an element, a field or an entry at any depth, is an endpoint (`ChildEndpoint`); its value or `delta_value` is read where `all_valid` of that type or `valid` of the child holds, and at a constant index, a module's constant or a field one that is not is `payload.unguarded`; at an index known when it runs the read is `CheckedChild`, checked then
- `all_valid` of a dictionary or an unsized list admits a child at a constant key or position and does not show that it is held: that read is `CheckedChild` too (ERR-14, #2258)
- An anonymous function that is a value function captures the endpoint of an input, or of an entry of an enclosing pack, whose child it reads as `CheckedChild`, or which it reads whole into a `T?` or a `result` place (FN-14, ERR-14, #2403, #2436)
- `CheckedChild` records whether `all_valid` of the child's parent admits it (TIME-9, #2608). The parent is named when the program is compiled: no guard proves `rows[i]`, so a child of it is not admitted so
- A checked child or cycle read given to `result<T, error>?` keeps the result whole (ERR-14, ERR-15). A null comparison in an immediately called function keeps the checked read in the body (FN-14).
- An inferred `let` holds the endpoint of a child or of a whole input. A hook's `var` reads its value at initialization (ERR-14).
- A `return` to a `ref` result names an input or a child and reads no payload, so it needs no admission (FN-16)
- A struct, a tuple or a fixed list read whole, an input or a child named when the program is compiled, `return quote`, `rows[0]`, is admitted only by its own `all_valid`, in a header or as a guard: `valid` of it, and `all_valid` of what holds it, do not admit it (`payload.unguarded`); a dictionary and an unsized list are read whole where `valid` holds, an `atomic<V>` as any value that publishes whole
- A whole read in a generic hook needs `all_valid` at the declaration when the requirement already proves a struct or another shape that needs whole-value admission (GEN-7 D1, #2430).
- A generic hook checks a whole read of an input, or of a child of one such as `d["a"]` of a `dict<str, T>`, against the shape the instance gives it, including the `all_valid` guard for a fixed composite and the nullable form of a failing dictionary or unsized-list read (GEN-7q, ERR-14).
- Left: a whole read of the nullable of a struct, a tuple or a fixed list, `rows[0]` of a `list<Quote?, 2>`, asks for no `all_valid`, in a plain node and in an instance alike, and `all_valid(rows[0])` is refused there (`endpoint.argument`, TIME-9, hgl_spec#610).

lowering: partial

- Hook values read whole locals by index, including their contextual failure checks (#3556).
- Says which values are read whole only where all valid: a struct with a field, a tuple, a fixed list (`hgl_lower::types::read_whole_all_valid`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Checks validity of reads, preserving silence, null and equal publications. Whole and
  child reads use the value's temporal family.
- A guarded child below a list, fixed or growing, an input or a field, follows its fields and
  positions to its own endpoint. A part of an atomic, a window or a nullable reads that value.
- So does a guarded child below a dictionary's entry at a key known when compiled,
  `book["a"].bid`, and an entry of a dictionary that is a field, `desk.quotes["a"]` (#2920):
  parts of the entry and other entries with no value do not fail it.
- An admitted read of an optional child that is not valid gives null: a field, a constant tuple
  or list position, at any depth, written there or through an inferred `let` (TIME-9, ERR-14,
  #2065), and a position known when it runs (#2608). A `CheckedChild` that `all_valid` of its
  parent does not admit, a position past a growing list's end and a dictionary's own entry,
  also one an anonymous function captured (FN-14), still fail with `value.unset_read`.
- A field `rolling_window<T, N>?` or `atomic<V>?` that was left out is null too where `all_valid`
  of its struct admits it (TYPE-14, #2871). A window that has a value is read once it holds its
  minimum. At `rows[i].field` the read is of a nullable, and fails where the field has no value.
- Left: Whole reads, publications, temporal schemas and deltas outside TYPE-9's families
  are reported. Output reads, narrowed endpoint reads without a supported reader, and
  the projection limits of EXPR-7 remain.

hgl-rust: partial

- A whole read of the engine dictionary skips unset entries. Checked reads of incomplete children remain open.
- A node reads a part of an input through its own view. One without a value fails
  with `value.unset_read` (#4543).
- A node reads a set or a dictionary of scalars in place, whole or by key (#4599).
- A node reads a part of a dictionary's entry through a view of its own, or the entry
  whole, which fails with `value.unset_read` where a part has no value. So does a loop
  over the entries (#4608).
- Left: a read of a whole struct, tuple or fixed list that is an input.

## TIME-2

analyser: partial

- In a graph, `const` parameters, `switch` labels, `while` conditions, store calls, and a value function's declared configuration need their values during construction. A connection in any of those places rejects with `connection.as_constant` (FN-3, CTRL-15, FN-9, EXPR-14). An endpoint operation takes no input there (TIME-9).
- A connection given as a written generic value argument rejects with `generic.argument_constant` (GEN-8).
- A connection used as a fixed list size in a local annotation rejects with
  `list.size` (TYPE-10). A local given an immediately invoked anonymous
  function and named as the size has the connection category of the result; a
  call written in the size itself always rejects (UNIT-13).
  The result depends on reached captures, supplied callbacks, selectors and
  writes that determine the returned value (CTRL-13 to CTRL-15, EXPR-16).
  A nested direct call uses the enclosing bindings of the pass that reaches it.
  The check follows known fixed ranges in order. Comparisons and case labels
  use the bounds of iteration names and their immutable aliases. Reached
  initializers and loop bindings supply the category of later reads.

lowering: partial

- Items 3 and 4: service timing treats joined meshes as a single host with direct reads and sends. An outside key crosses a feedback (MESH-3, MESH-8). Execution of the host awaits #3905.

hgraph: partial

- Wires dependencies without reading live payloads. hgraph evaluates the graph in
  dependency order, coalescing same-cycle work.
- Writes the feedbacks of the services an adaptor of HGL serves (SVC-23, SVC-24).
- A `rolling_window` crosses a feedback as core's `CSVC-5` says (SVC-53).

hgl-rust: partial

- The engine follows a reference within its producer's rank, before its
  readers (TIME-10, ERR-17, #3796).
- A dictionary map depends on every argument, also one that no node of a
  member reads: it counts for rank and keeps its producer (item 3, FN-3,
  #3796, #4736). Feedback is left.

## TIME-3

analyser: partial

- A `when` inside another block is rejected
- A `when` whose header has no `valid` selector alone or as a top-level conjunct runs with every temporal input valid; one that has admits those its selectors name
- `valid(out)` names no input: it stays in condition order (EXPR-6) and leaves default input admission intact. `valid(out, a)` requires both before checking conditions (#2392, #2496, #4814).
- A header that is `scheduled()` alone, in parentheses or not, admits none, and one that is `modified([])` alone every input
- The analyser records admission in `hir::Header` for lowering and for checking reads in the header and body. Core's `valid` through an alias, `c::valid(a)`, is a selector. A selector in a configured `&&` leaves the default admission in place (EXPR-20). Tests: `nodes`, `examples.configured_values`.
- The record is learnt by reading the header once with nothing admitted, and that reading is taken back with its activation findings and what it spent of the hook's rereads: one more reading of each header, with no bound of its own, so a header's reads are judged by its record however many handlers come before it
- `modified(a, b)` names the inputs it subscribes to, and `modified([])` none: where that leaves the handler dormant, the selector is warned of (`node.no_activation`) and the source accepted; `@suppress_warning("node.no_activation")` before the function acknowledges it
- `modified([])` is that selector alone or as a top-level conjunct of its header; read as a bool, in a body or under a negation or a disjunction, it sets no subscription, and is not warned of
- A sequence that names inputs is no selector's form (`endpoint.argument`)

driver: done

- Build, run and test commands report the surviving program's warnings on standard error. Reused native builds replay the warnings stored with the build.

lowering: partial

- Stores wake, validity, publication and remaining condition guards in test order. Validity includes every required input in header order (#3296).
- Preserves the inputs of a question in written order. In a handler selected by `modified([])`, the same question in its body gives literal true (#3556).
- A boolean `modified([])` outside that body observes passive fixed lists too (#4864).
- Stores each executable handler's selector and required inputs in `Lowered::nodes`. Omits a timer-only handler when no timer is injected. A mixed empty and named selector remains a refusal (#3002).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Runs eligible handlers in source order and stops on return. Filters scheduled and
  modified-input wakes and applies each handler's validity requirements. Ordinary
  block expressions can run in handler conditions.
- With no temporal inputs, `modified()` is false and `modified([])` true in
  a scheduled handler. A held input sampled on branch entry or on a whole
  list switch counts against `modified([])` outside its selected body (#4864).
  Tests include `demo.wake_sources`, `demo.branch_samples` and `probe.list_whole_selection`.
- hgraph also evaluates a node for what is no wake: a list with no valid
  position given another size, a branch's input that holds nothing at entry, a
  switch between entries with no value. A node with an `expect` line that reads
  an input, or a handler with no `modified` selector, leaves such an evaluation
  before either runs, unless an input it subscribes to lost its value
  (CTRL-2, FN-20, TIME-10, #2053, #2089). So does one whose `modified` selector
  names an input a hook can passivate, or stands after another condition: a
  passive publication is no wake, and the condition could fail (END-5, #2852).
  The check still applies when one part keeps a struct, tuple or fixed list
  valid while another vacant part changes size (END-7, #2917).
  END-5 and END-7 have the wakes of nested parts (#4407, #4469, #4518).
- A struct, a tuple or a list of them with no valid part has no value (END-7),
  though hgraph reports one as modified, or as held before, once a write reached
  it. Resizing a list in it, clearing it, or a switch from it to another with no
  value wakes nothing and leaves a due alarm its cycle (TIME-11, #2899).
- Growth from a published empty list to vacant positions delivers the loss
  after a skipped evaluation. Growth of an unpublished list in a struct
  remains quiet (END-7, ERR-8, #2982).
- An unrelated captured failure leaves an empty designation or a switch
  away from a target publishing for the first time quiet (TIME-10, ERR-8,
  #4360). Tests: `demo.wake_guard`.
- A failed key read that attachment handles interrupts no evaluation. A later
  switch from a target publishing for the first time to one with no value is
  no loss (CAP-6, ERR-8, #4420). Tested in
  `runtime/hgraph/tests/timing_run_tests.cpp`.
- Left: Reports a handler guard that needs preceding statements, validity checks of
  unsupported endpoint forms, and `modified([])` combined with another modified
  selector.

hgl-rust: partial

- `when modified(p)` observes the loss of a part when the composite stays valid (END-3, END-4).
- Runs generated scalar handlers in lowered order. The engine skips passive
  input publications and cycles with no wake. A return skips later handlers.
  The generated records for gated, both and quiet match hgraph's.
- A node with only `modified([])` and no timer has no active input or runnable
  handler. A resultless node with this selector still retains its inputs.
- Left: timer wakes, switched inputs, reference views and other composite endpoint views.

## TIME-4

analyser: partial

- In a `when`, a payload read of an input its header does not admit needs a `valid(input)` that holds where it stands: in the branch it holds for, in the right operand of the `&&` it guards, after a branch that returns, or where every path reaching the read has guarded it (ERR-3, `payload.unguarded`)
- One path can guard a child directly and another with `all_valid` of its parent. Together they admit the child read. They do not prove its presence (ERR-14).
- A child's guard is `all_valid` of the type with children or `valid` of the child as the read names it, in a body or as a header's test; for a tuple or a fixed-length list `list<T, N>`, a negative constant position counts from the end so `xs[2]` and `xs[-1]` of length 3 share one guard key, while an unsized list keeps the written index (#2934); a child's `valid` in a header names no input, and the default admission stands with it
- A direct pack entry has its own guards, such as `valid(items[0])` and `all_valid(items["prior"])` (FN-19). Its validity does not admit another entry.
- An `all_valid` guard with a deferred pack key is checked in the instance for a read of an immediate child. The resolved entry must be the one whose child is read (GEN-7, TIME-1).
- A guard on a child of a heterogeneous pack entry proves that child and each containing collection valid up to the selected entry (TIME-1, TIME-9, FN-19). An inferred `let` keeps the written path for guards and reads through either name (ERR-14). A known sibling still needs its own guard or its immediate parent's `all_valid` (`payload.unguarded`). The instance resolves any unknown selector and checks whether a longer path reads an atomic payload (GEN-7, TYPE-9, #806, #3066).
- A guard on an inferred child alias of a generic input proves each known ancestor valid, including for a parent's delta read. The instance checks the remaining path (ERR-14, GEN-7, TIME-9, #3853).
- `getattr_(items["q"], "bid")` guards and reads the child that `items["q"].bid` is, before the entry's type is known too; the instance judges the field (GEN-19b, TIME-9, #3029). Tests: `children`.
- A child of a heterogeneous pack entry at an index known only when the program runs, `items[0][at]`, is left to the instance, which checks it as the same read of an input of that type (TIME-1, GEN-7, #2971). Tests: `children`.
- Where guards meet, `all_valid(q) || valid(q.bid)` admits `q.bid` alone. If either alternative uses a deferred pack entry or child index, fitting checks that both alternatives admit the selected child. Only a definite match rules out an atomic payload. A `delta_value` read requires the endpoint itself to be admitted (TIME-1, TIME-9, GEN-7a, TYPE-9, #3066).
- An uncalled generic declaration checks admission for `delta_value(items[0].bid)`. When alternative guards conditionally select the same entry, their joined collection shape still excludes atomic projection for that entry. Positions counted from opposite ends can share a guard when the pack admits the length at which they coincide. For a pack of one type, the join preserves the fixed field path and fitting checks both alternatives against the resolved selectors (TIME-1, TIME-9, GEN-7a, GEN-7l/p, TYPE-9, #3605).
- For a dictionary or an unsized list, `all_valid(xs) || valid(xs[3])` admits a read of that child but leaves its presence to be checked at runtime. This includes the error form for a `result` return (TIME-1, ERR-14, #3066).
- An endpoint argument is read through its grouping (EXPR-1) by every check: `valid((quote.bid))` is `valid(quote.bid)`
- Grouping a field read or placing it at the end of an expression block preserves the selected field's admission (EXPR-1, #2345).
- The guard of a whole read of a struct, a tuple or a fixed list, a child among them, is `all_valid` of what it reads (TIME-1)
- A test of `modified(input)` guards what `valid(input)` does, in a header's top-level conjunct, `when modified(a) && valid([])`, and in a body, in `stop` too, and `modified` of a child as the read names it guards that child: "An input is not modified without being valid"; `modified(a, b)` and `modified()` guard none, nor does a saved bool
- Not settled: whether `modified` of a collection admits a read of its child, which `valid` of it does not; such a read is left rejected (`payload.unguarded`)

lowering: partial

- Lowering takes the union of the handlers' subscriptions and shares only the
  validity requirements common to executable handlers. Other checks stay in
  their handlers.
- A node's `expect` line that reads an input counts with the handlers by the
  inputs it reads, and subscribes to none (FN-20, `hgl_lower::nodes::Input::required`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Resolves guards and subscriptions on direct pack entries to the corresponding concrete input slots. The SDK case observes the selected entry's active subscription and the other entry's passive subscription with `is_active`.
- Direct guards on `out` and fixed-list input children can run per handler.
- Left: Other endpoint views follow the limits in TIME-3 and END-9.

hgl-rust: partial

- Uses lowered node-wide requirements once and preserves each remaining handler
  guard. The generated tests exercise both shared and per-handler admission.
- Left: preconditions, references and child endpoint validity.

## TIME-5

analyser: done

- A node's declarations precede its hooks and stand in its body itself; one `start`, one `stop`; a source is held to the same
- A state's initialiser reads no temporal input (`state.input_read`)
- `start` reads no temporal input and gives none to an endpoint operation (`input.lifecycle`); `stop` reads one under manual admission, each read under a guard (`payload.unguarded`), a struct's, a tuple's or a fixed list's whole read under its `all_valid` (TIME-4)
- `valid()` and `modified()` select every temporal input (TIME-3). In `start` they report one `input.lifecycle` per call if the node has a temporal input (#2336); a pack that admits no entry, `...i64{0}`, is none (GEN-10c). The explicit empty selections `valid([])` and `modified([])` are allowed there.
- Native endpoint parameters and packs cannot borrow an input in `start` (`input.lifecycle`) or borrow `out` there (`out.lifecycle`, TIME-7, #2345).
- Inputs are passive in `stop`; `activate` and `passivate` there are `input.lifecycle`.
- A cache's initialiser reads no temporal input (`cache.input_read`, TIME-6).
- A read in an anonymous function written in any of them is held to the same

hgraph: partial

- Builds the node's state, cache and capability members, then emits distinct start,
  evaluation and stop hooks. Initializers and start do not read temporal inputs.
- Every input is passive in `stop`: `is_active` there is `false`, for an input
  active by its handler, one activated in evaluation and one passivated, on the
  SDK (#1794).
- An endpoint query on a captured input in an anonymous function written in
  `stop` is written; `is_active` is `false` there too (#397).

hgl-rust: partial

- A hand-wired map member reads the current cycle's split inputs at stop
  (MAP-7, #3796). Emitting these hooks remains open.
- A hand-wired node starts with activity only for its declared inputs
  (END-5, TIME-9). See `graph::activity`.

## TIME-6

hgraph: partial

- Emits state members and reconstructs cache at start. Sources preserve coroutine locals
  across yields.
- Left: The target has no checkpoint and restore interface. TIME-6 describes
  checkpointing as an additional runtime facility.

hgl-rust: partial

- A scalar `state` or `cache` with a first value is a field of the node, set at each start from
  the settings and the cells before it.
- Left: a cell of another type or with no first value, and restored state.

## TIME-7

analyser: partial

- After `invalidate(out[key])`, a direct write or an explicit delta update that supplies the same constant key is `out.write_after_invalidate` (END-4, END-11). An invalidated list entry starts with zero positions. Both write forms track later resizes by key (TYPE-16e).
  A later dynamic key can replace an update (EXPR-9). The write still rejects if every possible replacement supplies the invalidated place. Otherwise the run checks it, as it does whole dictionary replacements.
- For list deltas after invalidation, removals preserve the sizes of children known to be unset, even when they have slots. Writes through dictionary keys preserve sibling list sizes, and a reduction that empties the list on every branch gives it a value (TYPE-16e, TYPE-16h).
- A nonempty fixed list with no valid position is itself unset, so removing it from its parent list preserves the sizes it holds (TIME-9, TYPE-16h).
- The declared type determines whether a nullable input, child or homogeneous pack entry can pass on (GEN-7q.5, FN-19). An instance supplies list sizes and element types for comparison with the destination and settles which tuple positions overlap (TYPE-10, GEN-10, EXPR-7). An atomic result takes a whole list even when the element type is generic (TYPE-9).
- A checked endpoint can pass on to a nullable result. A typed binding reads a whole value (ERR-14). A conditional delta entry supplies its part when every arm reaching the write supplies it (CTRL-10, TYPE-16).
- A write that every path of its handler reaches through `invalidate(out)`, and that shows it gives a value, is `out.write_after_invalidate` (END-4): a complete value, a designation, a compound assignment, or a delta written out that gives one. A held delta and an input passed on are left to the run. After `invalidate(out.b)` the same holds of `b` alone, in a write of it, of a part of it or of what holds it. A whole list that grows, `out = [7]` after `invalidate(out[0])`, is left to the run, as its type does not always have the position
- `inject out` needs a result, including in a native contract, and is of the result's type
- `out` is read in a `when` and in `stop`, not in a `state`'s or a `cache`'s initialiser, and written only in a `when`, and a `return` with a value stands in neither `start` nor `stop` (`out.lifecycle`)
- A field or an element of `out` is assigned in a `when` as `out` is (EXPR-3)
- A window that is a child of `out` is read as the `list<V>` it holds, and assigned a V, which arrives, or a nullable V's delta (TYPE-11)
- No value held by a window in `out` is assigned, `out.prices[0] = x` (`binding.immutable`, TYPE-11)
- What a `return` in a hook, an assignment to `out` and a source's `yield` publish is a complete value of the result or its `delta<T>` (TYPE-16), as core's cases relay a set with `return delta_value(input)` and an `atomic<W?>` result takes `W?` or `delta<atomic<W?>>`; a window's result takes a V, which arrives, and nothing else (`type.mismatch`), but of a nullable V its delta (`delta<atomic<V>>`) as well
- A `ref` result takes no value: a `return` to it, and `out =` of it, names an endpoint, which it designates, and `out` of it is as a `ref` parameter is (FN-16)

lowering: partial

- Lowers whole output writes and returns in written handlers to `Publish` (#3296).
- Left: partial writes, designations and distinct changes for deltas and window arrivals.

hgraph: partial

- Left: a change of concrete struct alone ticks with an empty declared delta. A sample passes on valid concrete fields and drops those lost (TIME-9a, CTRL-2, #2778).
- Left: a struct, a tuple, a list or a dictionary that holds a window and is published whole, `return book`, is refused, as hgraph would give no arrival. Its change, `return delta_value(book)`, is published (#2417).
- Left: compute one net change for the remaining output shapes (END-5, #2026: A3 a struct, a tuple, a fixed list and a dictionary's entry that is one; A4 an unsized list, a window and a `ref` result), and publish the delta of an input passed on (#2417): one returned after an `invalidate(out)` is published whole, and fails.
- A write that gives `out` a value after the evaluation invalidated it fails at the write with `value.write_after_invalidate`, for every form of a result and a `ref` one, in a later handler too (END-4). A delta that gives none, as `delta<Quote>()`, is written. After `invalidate(out.b)` a write fails where it gives `b` a value, and any other is written.
- A forwarded child delta passes the same check for the result and its invalidated parts. A child with no update writes nothing (TIME-9a.3, END-11, `given.iteration`, #4412).
- A scalar, enum, nullable or atomic struct result with multiple writes holds the last value or a clear
  until the handlers finish, including on failure (END-4, END-5, ERR-8, #4837). An equal write ticks.
  A published null is a value. A write then a clear on an invalid result stays silent.
- A scalar or nullable `out` read in a `when` sees the latest write in the evaluation or the retained value.
  This includes a null test after an assignment (TIME-1, TYPE-15, #4837). A read in `stop` sees the last published value.
- A set, dictionary or list `out` read whole in a `when` sees the latest write in the evaluation or the retained value. A read of one that is not valid fails with `value.unset_read` (TIME-1). So is an entry of a dictionary `out`, `out["a"]` or `out["a"]["b"]`, where the nested leaves are one endpoint (#4702): a key that is missing, or removed in the evaluation, fails the same way. Left: a read of an element of a list, `out[0]`, and of an entry that is or holds a struct, a tuple, a list or a window (#2026).
- Publishes returns, whole `out` assignments and supported struct or tuple child writes.
- Writes `out[i] = v` and `out[key] = v`, alone or on a longer path (GEN-20,
  EXPR-3). An index or a key is evaluated before the value. A new key is added.
  A position at or past the end of a list that grows extends it, as a delta that
  sets the position does (TYPE-16). Left: a compound assignment to a part of `out`.
  A removal-only delta on a never-published or wholly invalidated dictionary
  establishes a valid empty value; later ignored removals are silent (TYPE-16).
  Whole-output invalidation notifies readers of supported collections. A source
  yields whole values or deltas. A window result exposes its latest
  staged arrival to reads in the handler body, and publishes the last arrival once.
  `valid(out)` asks the staged arrival directly.
  The first read of retained data after each write copies the samples in time
  and space proportional to their count. A later read reuses that copy until
  another write or withdrawal.
- A whole value or an empty delta makes an invalid `list<V, 0>` valid and
  ticks, including in a cycle after an invalidation. A repeat while valid is quiet.
- A set, or a dictionary whose nested leaves are one endpoint (a scalar, a set, an atomic, an enum, a
  result, an error or a nullable), that one evaluation can write more than once holds its writes, and gives
  hgraph their net change once, when the handlers have ended, before a failure is passed on (END-5, ERR-8, #4702).
  What it holds follows the keys written, not the number of writes.
- The count is the static maximum along one evaluation path through the selected `when` handlers: `return`,
  `out = value` and `out[key] = value` each count one, and so does `invalidate(out)`. Runtime condition
  conjuncts count in short-circuit order before the body. Actions already taken still count along paths that
  continue into later handlers after a conjunct fails. A `return` ends its path, so two handlers that each only
  return count one. A read of `out` counts nothing, by a native that borrows it too (TIME-9): no `endpoint<T>`
  parameter is `var` (FN-15).
- A node with fewer than two publishes at the write.
- Left for #2026, and written directly: a dictionary with tuples, structs, lists or windows in its entries (A3,
  A4), and a `ref` result (A4). A dictionary of nullable structs or tuples publishes each write in order
  through its entries (A3).
- A key removed and set again in one evaluation starts a new entry, held or written directly: a
  direct write clears what hgraph kept of the old one, at every depth, before the
  delta applies.
- A list position dropped and given again in one evaluation starts anew in the
  same way (TYPE-16). An empty child given back by a whole write or delta
  stays valid and quiet. A final drop or a position left as a gap loses that
  value (END-5, #3196).
  The writer sees an explicitly removed empty row as absent immediately
  in validity checks and whole reads. Restoring it in the same evaluation
  preserves both publication times (#2586).
- A list delta names a composite position that lost its last value through
  a nested delta (#2813). A shrink or regrowth omits positions that held no
  value on entry, even after a temporary write (#2757, #2816, #2907).
- The delta of a list, tuple, struct or dictionary leaves out a part that ticks only
  because a value left a window in it; the parent still ticks (#2442).
- `invalidate(out)` drops the writes held. The handlers read `out` as not valid from there, and hgraph is told
  once, when they have ended or failed (END-5, #4702). No value follows it in the evaluation, and a later
  cycle's write is a fresh publication. An atomic entry publishes the whole struct (TYPE-16).
  Staged cancellation leaves an already valid result silent, including
  when the change cancels inside a nested keyed entry. Deltas visit only the keys they name.
  A whole assignment replaces earlier writes and commits its net change against the previously
  published collection; direct whole publications of already-valid nested keyed dictionaries do
  the same so unchanged nested set or empty-dictionary entries stay silent. A single-write
  removal-only delta on an unset nested dictionary entry establishes a valid empty inner dictionary.
  Withdrawing and restoring a scalar, set, or nested dictionary entry during an evaluation drops
  withdrawn inner entries, publishes the net change, and stays silent when a restored nested set
  or empty dictionary leaves the collection unchanged. Output validity and
  `all_valid` are visible to the handlers as they write or invalidate; `last_modified(out)`
  is as it was before the evaluation (TIME-9). Single-write nodes keep direct publication.
- Left: Other output observations or
  tuple-valued dictionary entries keep their existing keyed publication path.
  Unsupported reads and writes of `out` and its children are reported.
  Other publication forms are under TYPE-9 and window observation limits are under END-9.

hgl-rust: partial

- The hand-wired dictionary accumulates writes, removals, deltas and invalidations per evaluation. Replacing an entry preserves its fields’ pre-cycle history across repeated walks. Mixed whole and partial writes to hand-wired records track each nested field from its first write in the evaluation (#3860). General nested collection writes and emission remain open.
- A generated node writes one entry of a dictionary, a whole set or dictionary of
  scalars, or a change of one, and invalidates it or an entry. A write after that
  fails (#4599).
- Where the entry is a struct, a tuple or a fixed list, it writes the entry or one part,
  and passes on an input of that type. A part that is not written keeps its value and
  its time. An entry removed and given again in part has lost the others (#4608).
  A temporary part absent at both cycle and evaluation start reports no loss
  and leaves its composite unchanged. An equal write or loss of a held part
  still publishes. A whole write on a later
  walk preserves that walk’s initial field history. A key recreated on a later
  walk still reports losses of fields held before the cycle (CTRL-13, #4889).
- A window exposes the latest arrival during the cycle, including a null.
  A generated node publishes an arrival to its window result (#4507) and sees
  the updated list when it reads `out` in the same evaluation. An index that
  writes `out` still selects from the list read before that write (EXPR-2, #4524).
- Generated scalar nodes publish whole values on return or assignment to
  `out`. Subsequent reads see the most recent write. Multiple writes in
  one evaluation produce one publication.
- A node gives a struct, a tuple or a fixed list whole. Every part is evaluated
  before the first is written, and every part ticks (#4543). Writes of one part of
  such a result remain open.
- Left: invalidation, partial writes, composite changes and designations.

## TIME-8

analyser: partial

- `inject` names one of the listed capabilities and binds each but `out` to a local of the type core declares for it; `alarm` and `scheduler` in one node are rejected (`inject.alarm_and_scheduler`)
- `run_config` is an application's and an integration test's, and no function's (`inject.position`, RUN-6); braces after any other capability are `inject.configuration`
- A capability type may be written as the whole type of a parameter of a `const fn` or native value function, or as a type listed in an operator declaration's membership (GEN-3). Other positions reject with `capability.as_value`.
- The analyser reports `capability.as_value` for a capability held in `state`, `cache`, a tuple, list, set, dictionary or struct, returned or published, or given to a parameter written as a generic parameter or `any` (hhenson/hgl_spec#73). A `let` and an argument to a parameter of its type are uses. A property is read with its type (NATIVE-6).
- A capability alias assigned by a discarded reading is restored through `Mark`, including where the assigned `var` predates that reading; a clean by-place reading keeps the alias with its other flow (EXPR-3, GEN-5).
- A capture by an anonymous function is reported: of the injected name by the resolver (`name.captured`, FN-14), and of a `let` it is bound to or a parameter of its type here
- A wake asked of the scheduler or the alarm, a call of core's `schedule`, with a duration the compiler sees, a literal, a constant or a constant expression of them, that is not more than zero rejects (`schedule.duration_bounds`): in `start` a negative one, and in a `when` or `stop` zero too; in a value function given the capability a negative one, and a zero is left to the target, since the rule does not say whether a call there is in `start`

hgraph: partial

- Supplies the declared node, source and application capabilities, including timers and
  run configuration. Wires them before initializers that read them.
- Drops a graph-time `datetime` wake at or before the evaluation time, except
  for an equal-time request in `start`. The first drop warns once per node
  with its display name and the requested time. At stop, the node logs the
  number of further drops.
- Branches and mapping children are wired before the run, on the run's store
  (FN-3, FN-9, CRUN-7).

## TIME-9

analyser: partial

- A plain struct test in a graph composes a branch. A node rejects tests, casts, ordinary local bindings and atomic publications that need the whole value of a plain abstract input, including a pack entry or the result of a block or conditional (TIME-9a, EXPR-34, #3868).
- Lowering keeps the source of a graph call, joins temporal alternatives per part, and checks the parts supplied to lifted calls. A live index or a negative offset into a growing list can select or replace any position (TIME-9a.1, GEN-21a, #3868).
- In `examples.shape_held`, `moved_end` can select either struct, so the cast requires `struct.unknown` at graph construction. In `fixed_end`, the same offset selects the square alone, so the cast to a round gives null and the expected trace is `[0.0]`. The declared list type decides this even when the supplied list has a fixed size.
- On hgraph a connection declared as a plain abstract struct keeps what it was given through graph calls, bindings, parts and a selection, and a node has the declared fields. A test, a cast or a lifted call that the graph cannot answer fails with `struct.unknown` as it is built (`<hglrt/given.h>`, #3967). A rebound field leaves the struct, and a part that stands for none does not count (TIME-9a.1). What a graph knows of a connection goes with it into a parent's type, a part and a branch. What follows a returning `if` or `switch` knows of a binding only what all the branches that reach it give (CTRL-14, `Shared::settles`, #2429). A binding of a type that only holds a plain abstract struct is reported there. Tests: `fixtures/struct_connections`.
- A fixed write replaces the source of its part. A moving key or end-relative index keeps both sources possible at each part. A fixed read follows the common concrete fields through nested parts. A dictionary admits a structure-only read of its length when its contents are partly unknown or when the possible sources at one key disagree on a concrete struct, including in a nested field. Where each part has a concrete struct, length waits for complete fields at every depth, including the fields of the current replacement (TIME-9a.3, FN-11). A live read of a common concrete struct carries its fields through branches and member replacement. Only surviving fields affect admission and ticks (FN-6, FN-11, EXPR-15). After admission a gap in a whole list follows TIME-1 at every depth (FN-12). The casts in `moved` and `moved_end` fail with `struct.unknown` at graph build (`given.held`, #4054).
- Hgraph lifts `len` on an optional list of structs with window fields using the list connection. An omitted input with no default gives no length (TIME-9a.3, TYPE-14, `sheet.nodes`, #4750).
- Hgraph checks the selected child's validity before reading its size or keys, testing membership, or iterating it (TIME-1, ERR-14, TIME-9a.3). Forwarding the child still publishes only its delta (TIME-7). Tests: `given.checked_children` (#4263).
- What core's `map` gives a child graph has the struct that every entry of the dictionary, or element of the growing list, has. The child reads the fields beyond the declared ones by its own key through captures of the graph around (`<hglrt/given_children.h>`), some nodes for each entry in each child. An entry of the result has the declared struct. An ordinary value of an abstract struct wired as a connection has the value's own (`given_constant`). The code that makes a struct registers it (`emit/struct_constants.rs`), so a library can wire one that only its caller, an application or a test, can name (UNIT-14, TST-1). Tests: `given.mapped`, `given.constants` (#4055).
- Hgraph keeps the common struct of each selected output, field and position. Plain capture arguments and results carry field samples between hosts. A silent key change preserves membership without restarting capture (ERR-8.3). A continuing window keeps its departures (END-9). Ordered reduction uses a common member struct and a stable accumulator struct. Constants and lifted calls can use structs, tuples and lists containing abstract fields. A growing list contributes only its live positions, including moving writes at their resolved indices (IDX-7). A gap in a whole argument fails after admission (FN-11, FN-12). Tests include `given.boundaries` and `review.capture_results` (#4724).
- Left on hgraph (#4746) are whole dictionaries in lifted calls, composite capture slots, captured references to plain abstract results (FN-16), capture or reduction of descendants with nested abstract fields, reductions with changing accumulator structs and partially valid nullable structs (#1605). On hgl-rust, the rest of it (below).
- `modified` and `delta_value` of `out` or a place in it, and `removed_value` of a window that is one, are `out.tick_read` in a `when`'s condition, its body and `stop`, and that code alone (END-3). Of a `ref` result only `modified` is: the others are `ref.read` (FN-16). In `start` each is the lifecycle error alone, as one of an input is
- Left: a child of `out` as an endpoint, `valid(out.bid)`, which the specification proposes (EXPR-18)
- In a node's hooks the endpoint operations are read as the forms they are, by their name or through an alias of core, `c::valid(a)`, whether core declares them or nothing does yet: `valid`, `all_valid`, `modified` and `scheduled` are bools, `delta_value` the `delta<T>` of the input's type (TYPE-16), or where its place takes a `result` that result (ERR-14), `last_modified` a `datetime?`; each takes a temporal input of the node by its name, or `out` (`endpoint.argument`), and `valid`, `all_valid`, `modified`, `delta_value` and `last_modified` a child of one, `parts[1]`, `quote.bid`, `parts[i]`, alone (END-8); an `atomic<V>`'s field is no child; a selector may stand with no argument or with several inputs, and `valid` and `modified` with `[]`
- Native endpoint packs borrow each matched temporal input without reading its payload, including entries forwarded in a hook. A literal, local value or computed payload given to a borrowed slot reports `endpoint.argument`.
- An `endpoint<T>` parameter of a native value function is given an input by its name, a child of one, or `out`, in a hook, and its payload is not read; anything else, and any argument in a graph or a value function, is `endpoint.argument`
- A hook's value lambda can pass a captured input to that parameter before the input ticks. The borrow admits no payload read (FN-14, TIME-1, #3190, tested in `endpoint_capture`).
- Its default retains the endpoint expectation in the cold defining scope (UNIT-7, UNIT-8), so an ordinary value cannot supply the borrowed binding, even where the payload type remains generic.
- Core declares the endpoint operations, including `delta_value` (UNIT-12)
- `scheduled()` in a node that injects neither `scheduler` nor `alarm` is `inject.no_scheduler`: in a hook, a `state`'s or a `cache`'s initialiser, and a source's body (SOURCE-1)
- The unqualified call still selects the wake when the same name binds a declaration or a local (UNIT-10).
- `scheduled()` in a value function, a graph or a test, which is no node, is `scheduled.outside_node` (FN-9)
- `scheduled()` in `start` or `stop` is `scheduled.lifecycle`, wherever it stands in the hook, beside `inject.no_scheduler` in a node that injects neither
- `scheduled()` in an anonymous function is judged where the function is written, each of the above (FN-14), wherever it is called; so is every endpoint operation in one, by what it is given (`endpoint.argument`: the function's own parameter or `let` is no input), how many arguments and generic arguments it takes, and the type its generic argument names
- `scheduled<T>()` is the selector and is judged as `scheduled()` is, and takes no generic argument (`generic.argument_count`): core declares no function of the name
- `is_active`, `activate` and `passivate` take only a direct temporal input, and `all_valid` only a list, tuple, struct, dictionary or window (`endpoint.argument`); a test of `all_valid` guards as one of `valid` does
- `valid`, `modified` and `all_valid` name direct temporal pack entries by constant key (FN-19). `is_active`, `activate` and `passivate` on an entry obey the direct input's lifecycle checks (TIME-5).
- `delta_value` and `last_modified` take a pack entry by constant key, including through a pack alias. The delta requires that entry's admission and uses its endpoint type. Both operations also observe a child of a fitted heterogeneous pack entry. `is_active` reports the fitted child as an indirect input at the instantiating call (GEN-7).
- The core function `is_active` resolves by its declaration and returns a `bool` in a handler or in stop
- Core's `removed_value` resolves by its declaration, which takes a window's endpoint; where its place takes `result<V, error>` or `result<V, error>?` the place says what V is, and the read is of that result (ERR-14); given no window it binds nothing of the window's sizes (`generic.unresolved`)
- In a guard it sets neither subscription nor validity
- An `endpoint<T>` result or state member rejects with `endpoint.position` (TYPE-12).
- Left: An operator call through an ordinary public parameter does not match
  the native candidate's borrowed endpoint parameter. The analyser accepts
  `scheduled()` in state initializers and inline callbacks in a node with a
  scheduler.

lowering: partial

- `Ask` keeps direct endpoint questions and their ordered inputs. Child paths remain typed (#3556).
- Says what wakes a node beside its inputs, its scheduler or its alarm (`hgl_lower::nodes::Timer`), and selects a child of a connection as a step of its own (`hgl_lower::wire::children`).
- Forwarding a struct field or tuple position of a nullable connection projects the present payload before selecting the child (#3771, GEN-21h).
- `hgl_lower::endpoints` orders child selectors in hooks, follows declared types to
  distinguish endpoints from payloads, and identifies optional reads under admission
  and positions for invalidation (TYPE-9, TYPE-11, TYPE-14, END-8, END-11).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Writes observation and activity calls on supported endpoints, including borrowed
  arguments to known native helpers and scheduler wake detection.
  For an alarm, `scheduled()` uses the active inputs on entry (TIME-11).
- Reads an optional child that is not valid as null under `all_valid` of its parent, and
  `valid` tells it from a published null (`hglrt::admitted_value`, #2065).
- A nullable struct or tuple that publishes null leaves its forwarded children invalid. A later present payload supplies the children again (`demo.graph_slices`, #3771).
- Left: preserve independent child ticks on partial updates of a nullable struct (#3935).
- `valid` and `all_valid` of a list ask each position by its own form: a struct that a
  write reached and that holds no value is not valid (#2081).
- Left: Reports unsupported endpoint views, `modified([])` used as a value in
  `stop`, and `scheduled()` in a state initializer or an inline callback.
  END-5 records changes of input activity during stop.

hgl-rust: partial

- The engine dictionary distinguishes empty publication from having only unset entries. A hand-wired record with fields loses its value when the last valid field goes. Its key stays present. A zero-field record is valid on publication (#3860). Generated child endpoint operations remain open.
- Hand-wired windows distinguish `valid` at the first arrival from
  `all_valid` at the minimum count or span. A duration window emptied by
  exits stays valid and loses readiness (#3798).
- Scalar whole-input queries use `valid`, `modified` and the lowered activity
  of a fixed input. Reads of `out` see the scalar after writes in the current
  evaluation.
- The engine confines `is_active` to the node's input positions (TIME-5).
- `valid`, `all_valid` and `modified` of a struct, a tuple or a fixed list that a
  node is given, and of a part of one at a position that is written out (#4543).
- Left: switched activity, timers and other endpoint operations.
- A graph carries a struct connection with its leaf and a wire for each field, through calls, bindings, field writes and an `if` over an ordinary value. An `eval`'s trace has the declared type. A child of a null struct or a silent graph result never ticks, even inside a node input. Replacing a field supplies its wire and leaves the other fields unchanged (CTRL-14, GEN-21c, #4830). An open test or cast fails with `struct.unknown` before the first cycle (TIME-9a.1–2, #3968).
- Left: fields other than `i64`, `f64`, `bool`, `str` and structs of them, and generic structs. Struct constants, lifted calls, lists and dictionaries of structs, and a choice made as the program runs (#4056).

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
  a `ref` parameter. The follower refresh runs as the node ends, so a reader observes only
  the final designation of a wake.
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
- A node that subscribes to a nonempty fixed list or reads its modification or delta also observes the
  list it designates, a second `REF` input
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
  a reader first evaluated at the switch still knows it held a list. A `stop` reads as the last evaluation did. A valid position of a list given to the reader is modified for it, quiet as it may be (`modified(q[0])`, `modified(row)`, a window too), with or without a delta read; modification is separate from delta availability, which a window lacks there. A quiet position of a kept list stays silent. A row bound with `let row = q[0]` and given to a value helper or an anonymous function carries the reader's decision for its list, so the helper's `modified(row)` and `delta_value(row)` agree with the node's (FN-14). A list captured by a helper carries the same standing, and a row the helper binds from it reads with it; a nested helper is given it too. A row of a list the node does not observe reads plain. A reader that only checks `modified(q)` or returns a valid position also sees the switch. Repeating the designation stays quiet (#2350). Left: a struct, tuple or dictionary position of a fixed list taken whole reports
  its plain delta; a growing list is decided by hgraph's own report at the list; and a read through a reader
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

- A hand-wired key selection starts with a designation even for an absent
  key. Ordinary readers wake once on loss and sample the entry on recovery.
  See `graph::refs` and `graph::selections` (#3860).
- A generated graph selects an entry of a dictionary of scalars by key, and a tick
  of another entry wakes no reader of it (#4599). Each part of an entry that is a
  struct, a tuple or a fixed list is followed alone (#4608).
- General composite references and other generated references remain open.

## TIME-11

hgraph: done

- The alarm keeps the earliest requested wake (CAP-5). An active publication
  or an active input's loss of its value takes precedence, even when a
  passive input publishes too. A designation switch of an active observed
  fixed list with something to sample also takes precedence (TIME-10).
  An unsubscribed or passivated input alone leaves the wake to the alarm.
  Only the timer's handlers run then (TIME-3).
  Branch entry (CTRL-2), a successful check on a passive argument (ERR-12,
  ERR-15) or a designation refresh (FN-16) requires a due alarm to run its handler.
  A node with no temporal inputs handles the alarm the same way.
- hgraph reports the loss of a scalar cleared in place alone. A node that asks
  what woke it reads every other loss from what its input's data or binding did
  in the cycle: a collection's, a removed key's, a designation's
  (`hglrt::LossWatch`, #1708). A fresh node sees no loss from before its
  start, including on restart after a captured failure (CTRL-2, ERR-8).
  A loss by itself cannot restart the captured part.
  Such a node asks its required inputs' validity in `eval`, so a value lost or
  given while another input holds it back is known there (TIME-4).

## TIME-12

analyser: partial

- A known global store key, including one resolved from a `const` parameter or
  generic value, is used with one exact ordinary type in a program. A
  conflicting `put` or `get` is `store.key_type` at the later use (CAP-6). A
  payload that names a generic parameter, in a constant too (`list<i64, N>`),
  has the type each instance gives it, and a conflict only an instance has is
  told at the call outside every generic body that led to it (GEN-7p). The
  conditions of `expect` lines are read as the body is (FN-20). The check
  includes direct anonymous calls with the enclosing instance's payload
  types (FN-7, #4729) and anonymous functions in an application's
  `run` or `eval` arguments (FN-14, RUN-1).
- A key read from a `str?` is as known as its value (ERR-12), and a constant
  that `map` hands to a named callback fixes that callback's `const` parameter
  (MAP-2). Left: a callback with a pack of its own, and a `const` of the
  enclosing function that a `let`-bound anonymous function hands on (#2305
  is to reject that `let`).
- The run's own key `"run.output"` rejects with `store.reserved_key` where the
  text fixes it, at the call that fixes it (GEN-7); keys that can differ
  between calls of a cycle or are computed in composition are left to the
  target (CAP-6).
- Target scope (separate from the analyser's part): graph-build and runtime
  checks for computed or dynamic keys, cross-program `store.key_type`
  failures, and runtime store semantics belong to the targets (the runner's
  rejection cases of `store.key_type` cite TIME-12 in
  `crates/hgl_cli/tests/rejection_owners.rs`; the hgraph target still cites
  TIME-8 for its checks).

## TIME-13

analyser: done

- `buffer_pool` is one of the capabilities that `inject` names (TIME-8). A constant or an adaptor's option of the type `BufferPool`, or an option of the type `BufferPool?`, is given a call of core's `make_buffer_pool`, the name of a constant that is a pool, or a `null`. A node reads a pool in its hooks: for a property, for a `let`, or for a parameter of its type. Every other use of a pool, its type or `make_buffer_pool` rejects with `capability.as_value` (`pools`): a pool given to a place of the type `any`, `make_buffer_pool` given as a function, a pool in the size of a type or in a `requires`, and in the operand of a `type(...)` what would reject around it. A call whose known settings core's CAP-9 fails is `constant.failure` (UNIT-13).

hgraph: done

- A pool is each run's own. A constant that is one is
  made at its first read in a run, and no `static` holds it. A `bind` gives a native
  adaptor the pool itself, or the run's own for a `null`. The blocks of `+=` come from
  the run's own pool; a short value has memory of its own (TYPE-24, core's CAP-9, #2825).
