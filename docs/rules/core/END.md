## END-1

hgraph: done

- Retains validity and payload across silence and publishes present scalar values,
  including null and nonfinite values.

## END-2

hgraph: done

- Reports scalar ticks even when values repeat. A newly selected temporal child sees
  pre-existing valid data on startup.

## END-3

analyser: partial

- `delta_value(x)` is a `delta<T>` for an input of T, and for a child of one (END-8), the value itself for a scalar
- For a nullable scalar it is the optional TYPE-16 gives it, and for a window the V that arrived
- A result place takes `CheckedDelta`, including in a generic body such as core's `record`. A nullable place takes the same checked delta and discards its error (ERR-14, ERR-15).
- A child's `delta_value` needs the child's admission (TIME-1)
- A direct input's delta read needs its validity admission (TIME-1, TIME-4), as a child's does. This reads no whole collection payload, so it does not require every child to be valid.
- An admitted result or nullable form needs no static proof of a tick; it handles a cycle with no delta (ERR-14, ERR-15).
- A node's read of its own result's delta is `out.tick_read` (TIME-9).
- A struct's delta has `removed`, a `set<str>` of its fields' names, and a tuple's `removed`, a `set<i64>` of its positions (TYPE-16i).

hgraph: partial

- Reads current scalar, nullable, collection and window deltas, with checked result
  and nullable forms where selected.
- A dictionary's delta looks at the entries that changed in the cycle, and at
  each entry only where the reader was given another dictionary (#5348). Where an
  entry can have the size of a list and no value, the check that the dictionary is
  valid (END-7) goes on to the other entries if none that changed holds a value.
- A mapped window sampled on entry ticks without an arrival. Its key is
  absent from `delta_value(d).updated` even on a coincident arrival (#2035).
- A struct's and a tuple's delta names in `removed` each child, of any form, that held a value before the cycle and
  lost it in the cycle (#5198). The child's own output says so, to a passive reader and through a parent made
  of connections too (`hglrt::detail::lost_its_value`). A sibling with no value, or with its first one in the
  cycle, does not hide the loss (#5274). Tests: `demo.cancelled_parts`, `review.lost_children`.
- Left: reports delta reads outside supported endpoint forms. The temporal
  forms are under TYPE-9.

hgl-rust: partial

- The engine dictionary exposes updates and removals on publication, including an empty first delta. Branch sampling remains open.
- A node reads what an input of any written type but a window published: a scalar, a nullable or an `atomic` its
  value, and a struct, a tuple or a fixed list the change of each part, with what it lost
  (`composite::delta`, #5307). Left: the `delta_value` of a part of an input, and that of a
  struct, a tuple, a fixed list or a dictionary that holds a window. Each is refused by name.
- A window lends its arrival even below the minimum. At a sample or an
  exit alone the checked delta read gives `value.unset_read` (#3798).
  Generated readers can keep this result and test its tag (#4524).
  An arrival in a window that is a field or an entry is in the delta of its parent. An exit
  alone ticks the parent with no change (`composite::rolled`, #5316).

## END-4

analyser: partial

- `invalidate` takes the node's own `out` or a part of it (END-11); a direct value or reference input, or a child of either, is `binding.immutable` (FN-15).
- A write that the program shows to follow an `invalidate(out)` is `out.write_after_invalidate` (TIME-7).
  A list's delta whose updates the program does not show to fit the size it gives is left to the run (TYPE-16f).
- The same holds of a part that was invalidated alone, `invalidate(out.b)` (END-11).
  Dictionary entries match by constant key in direct writes and explicit delta updates.
  A dynamic key leaves the check to the run only where it can change whether the write supplies the place (EXPR-9, TIME-7).
  Whole dictionary replacements are left to the run.

lowering: done

- A node reading a nullable input directly keeps that input through loop expansion, so it can observe invalidation (ERR-12, CTRL-5, #3733).

hgraph: partial

- Emits result invalidation, including clearing collection results and reference
  designations, and permits observation of the transition without a modified guard.
- Withdrawing a window discards its history (END-3, END-9, #2035).
  A keyed map also discards its published copy when the child clears
  the window but keeps its input key (END-5, #2161).
- `invalidate(out)` clears at once what the output holds, and marks the evaluation. In one that holds its
  writes (TIME-7) it drops them, and clears the output when the handlers have ended. Staged writes of an unset output that it drops wake no subscriber, including for scalars, nullables, atomic structs (TIME-7, #1812, #4837), structs, tuples and lists (#5198, #5262), and `ref` results (#5263).
- A connection that reads a held or relayed `result` as a `T?` is cleared when the result is
  (ERR-15, #2155).
- A write that gives the result a value after an invalidation in one evaluation fails with
  `value.write_after_invalidate`, read with what the result then holds (TIME-7).
- Left: unsupported output shapes follow TYPE-9.

hgl-rust: partial

- A fixed output rejects writes that restore a cleared leaf in the same
  evaluation, including through a computed index or a whole write (#4547).
- A struct, tuple or fixed list assembled from parts ticks on a loss if it stays valid (END-3, TIME-3).
  Losing its last valid part wakes the reader with `modified` false.
- Whole dictionary invalidation retires the entries and their designations.
  A returning key gets a fresh map member (END-10, MAP-7, #3796).
- A map starting during or after invalidation sees no value or key from the
  lost dictionary. A right-only wake leaves a left join invalid until the left
  input returns (`demo.map_after_loss`, `a_later_gather_ignores_loss_before_entry`,
  CTRL-13, MAP-5, #5361).
- The dictionary rejects writes that restore an explicitly invalidated entry or whole in the same evaluation. Nested places remain open.
- A generated node with a scalar result notes its `invalidate(out)` and fails at a later write of the evaluation (#5224).
- Hand-wired windows start afresh after withdrawal, cancelling pending
  exits, including one due that cycle. So does a window that is a field or an entry: a later
  arrival finds none of what it held (#5316).

## END-5

analyser: partial

- `activate` and `passivate` in `stop` reject as `input.lifecycle` (TIME-5); the input binding is passive there.

hgraph: partial

- Writes input activity control and suppresses silent no-change collection updates. A window result holds its last arrival until the handler's evaluation finishes (END-9).
- A list's designation observer follows the input's activity. During evaluation,
  the observer wake filter also admits publications and losses on other inputs
  activated by a `when` handler (TIME-3, TIME-10). Input activity cannot be
  changed in `start` (TIME-5).
- A keyed map reports a cleared window and a departing key together in
  the parent delta's `removed` set (#2161).
- A growing list position holding a valid empty child can be dropped and
  restored by a whole write or delta in one evaluation without a child tick.
  A final drop or a gap clears it (TIME-7, TYPE-16, #3196).
  An explicit removal followed by the same empty list stays quiet (#2586), and so
  does one of an empty tuple or a struct with no field (#4170).
  Fixed and growing lists report a composite position as removed when it
  held a value before evaluation and ends without one (#2813, #2816),
  also where each row has a writer of its own: a map's result, or a list made of
  separate connections (MAP-1, EXPR-9, `demo.resized_lists`, #4170). So does a
  list of scalars. A shrink names each position that it drops, with a value or
  not (TYPE-16e.6, #5346).
  A row that loses its last window value is named also where the only other change
  is a value that left a window of another row (TIME-7, #5892, `part_writes_tests.cpp`).
  A shrink still reports the loss if the writer first invalidated the
  position or its last value (END-11).
  A struct, tuple or dictionary also names a list that loses its last window
  value as a sample leaves another window in it (TIME-7, TYPE-16, #5898).
  Tests: `structs_window_tests.cpp`.
  Two fixed lists in one struct keep their records apart: a first value in one
  does not hide the loss of the same position in the other (#5274).
  Tests: `list_endpoints_tests.cpp`,
  `review.lost_children::a_row_lost_beside_the_first_of_another_list`.
- The wake check of TIME-3 and `modified` follow nested parts for a
  publication or loss, including inside dictionary entries and lists of
  dictionaries. An entry losing its last value wakes the dictionary reader
  even when it stays allocated to retain list sizes. A resize of a vacant
  list alone supplies neither (TIME-7, #4407, #4469).
  A list that drops a position and restores its empty value in one
  evaluation wakes its readers even when the position stays quiet.
  A write followed by a clear in one evaluation loses a value only if
  the list held one before (END-4).
- A scalar, enum, nullable or atomic struct result commits at most once, even when a later handler fails.
  A clear wakes readers only for a value held on entry (TIME-7, END-4, ERR-8, #4837).
  Tests in `demo.cancelled_whole.hgl` and `structs_nullable_tests.cpp`.
- A `ref` result commits its last designation once. Restoring the live one held before wakes no follower (#5263).
- A list that grows commits its length and each position once, and a window in a part its last arrival (TIME-7, #5262).
  Tests: `demo.cancelled_lists`, `demo.cancelled_windows`.
- Left: unsupported temporal shapes follow TYPE-9.

hgl-rust: partial

- A write and clear of a fixed part absent on entry cancel. A held part
  reports one loss, including when two indices name the same position (#4547).
- The engine dictionary reports net changes on both planes across writes and walks. For structs, tuples and fixed lists, only surviving field writes and losses of held fields publish a still-valid entry (#4889). General nested collection deltas remain open.
- Repeated writes to a window at one time retain the last arrival and displace
  at most one value by count. Both kinds notify active readers even below
  the minimum. A simultaneous arrival and exit give one tick (#3798).
  A window that is a field or an entry does the same, and ticks its parent once (#5316).

## END-6

analyser: done

- `last_modified` on an input or the node's output has type `datetime?`

hgraph: done

- Reads the last valid publication timestamp of a supported endpoint. Null payload
  publications retain a timestamp, invalidated endpoints do not.
- `last_modified(out)` in a handler's condition or body is read once, before
  any handler runs, including for window outputs (TIME-9). Guards that need
  the pending window arrival remain unsupported (END-9).
- Where an evaluation holds its writes, `last_modified(out[key])` and that of a part stay at the time before
  the evaluation, also once it removes, clears or restores them (TIME-9, #5198). Test: `demo.cancelled_parts`.

hgl-rust: partial

- The engine stamps dictionary entries on every exit from the writer. The writer sees the preceding publication time. Generated code reads the time of an entry by its key, and of a position of a growing list (#5215), of an input and of `out`. Left: that of a field, a fixed position or a part of an entry.
- Window readers see the latest arrival, exit or member sample time.
  Generated reads of a window output remain open.

## END-7

analyser: done

- `all_valid` takes a list, tuple, struct, dictionary or window. A set rejects with `endpoint.argument` (TIME-9).
- For an input or a child whose type is a type parameter, `all_valid` rejects with `endpoint.argument` where the body is declared, unless the `requires` makes the parameter one of these types (TIME-9, GEN-7q, #1227). A child of a type parameter is judged there in each type that the `requires`, in any arm of a disjunction, lists for the parameter and does not rule out. The analyser checks linked finite lists together and propagates singleton choices before deriving receiver types (GEN-3b.5, #5004). Above the 4,096 combination budget for a trial, it keeps choices that direct checks cannot exclude. Where an arm lists none (`T in struct`), the child is judged in the instance too. So is an entry of a type pack.

hgraph: partial

- Uses published-empty collection validity and one-level `all_valid`, excluding optional
  children in supported bundle forms.
- The HGL list publisher preserves the evidence of a held empty value when
  it grows a list, including a field, so a loss can wake the reader (TIME-3, #2982).
- A dictionary whose entries have only the size of a list is not valid,
  though hgraph calls it so. A handler or a lifted call that requires it
  does not run (TIME-4, FN-11, TYPE-16, #4518). A lifted call given such a
  dictionary runs only for a wake (TIME-3).
- For the wake check of TIME-3 and `modified`, a dictionary key that comes
  with only the size of a list, or leaves after its entry lost its last
  value, supplies neither a publication nor a loss, also where the entry is
  itself a dictionary that has only such keys. A list of dictionaries
  names a position whose dictionary lost its last value in the `removed` of
  its delta (TYPE-16, #4518, `demo.sized_entries`).
  The dictionary's own delta takes the same measure: it names such a key in
  `removed` as its entry loses its last value, not as the key then leaves,
  also where the reader moves (END-3, #4521, `keys_that_lost_a_value`).
  An empty dictionary that gets only such keys loses its value, which wakes
  a reader that does not require it to be valid (END-4).
- Left: deeper nested dictionary and list schemas follow TYPE-9.

hgl-rust: partial

- The engine dictionary is valid when published empty or when any entry is valid. Child checks for `all_valid` remain open.

## END-8

analyser: partial

- A collection's child is an endpoint, valid or not: `valid`, `modified`, `delta_value` and `last_modified` take it, and `all_valid` where it is a collection; its value and delta are read where it is admitted (TIME-1); a read at an index known only when it runs is `CheckedChild` (ERR-14)
- An inferred `let` holds its child and a value use reads it. A checked child,
  dictionary or unsized-list read takes the requested value, result or nullable form.
- A statically known struct, tuple or fixed list read whole still requires its own
  `all_valid` for a copy such as `var saved = quote` (TIME-1). Passing the input
  directly to a matching result or output field forwards its delta (TIME-7).
  The pinned `quote_without_admission` expectation awaits hgl_core#726.

hgraph: partial

- Emits child reads and endpoint observations for supported list, tuple, struct and
  dictionary projections. Reads and observes nested dictionary entries, including
  where a parent key or the final key is absent.
- Captures each held child's position or key at binding. A valid but incomplete
  dictionary entry fails the whole read, and a wholly unset entry is omitted.
- Left: The unsupported child forms under EXPR-7 and TYPE-9 are reported, including
  unsupported operations on a field or child.

hgl-rust: partial

- A dictionary entry has a value and stamp view even when unset. Checked payload failures remain open.

## END-9

analyser: partial

- `all_valid` takes a window, and its value is read in a hook, and given to a value function in composition, as a `list<V>` (TYPE-11, FN-12)
- `delta_value(x)` of a window is the V that arrived, read before it is all valid as after. A duration window's delta takes a result or nullable place, and a plain read is `payload.unguarded` (TYPE-11).
- `removed_value(x)` is core's declaration, given a window, read where a `result<V, error>` is taken, and a plain read is `payload.unguarded` for every window

hgraph: partial

- A default applies before the first arrival and stays unused after the last
  expiry of a duration window (LIFT-12, `empty_after_expiry`, #4889).
- Maps rolling windows to the SDK, writes their arrival publication and reads validity,
  deltas and removed values in supported contexts.
- Uses the same reads for a window child of a dictionary, struct, tuple or
  list. The parent's delta only includes a child arrival when one is present (#1325).
- Invalidating a struct, tuple or fixed list clears its windows before
  subscribers observe the withdrawal. No old sample can expire or return
  on republication (END-4, TYPE-11, #2140).
- Clearing a keyed child's window cancels even an exit due that cycle.
  A sibling can still report an exit and an arrival together (#2161).
- A reader that samples a window reads no removed value in that cycle, though
  one left it (#2040).
- A node's body observes its latest staged window arrival, including its
  retention and endpoint metadata (TIME-7).
- Left: Reports a handler whose guard needs its own window's pending
  arrival, a native call borrowing that result in its `when`, and unsupported
  window reads and operations.

hgl-rust: partial

- `bench.windows` reads count and duration windows in graphs and map members.
  Readers borrow the held list once ready and see departures even alongside
  arrivals. A joining member samples the contents without either change.
  The plan drops an unread window with its exit wake (#3798).
- Generated nodes read `valid`, `modified` and `all_valid` of a window, and its held
  values once it is ready. A node's publication is an arrival, one in each
  evaluation (END-5). A separate engine node handles duration exits (#4507)
  unless the producer needs the window itself for storage or reads of `out`.
  An active input losing its value at an exit still wakes the producer (TIME-3, #4524).
- Generated readers take `delta_value` and `removed_value` as checked scalar
  results, including simultaneous changes (#4524).
- A new dictionary member samples the shared window without either change
  (`join_on_exit`, #4524). Selection through references remains open.
- The windows of a duration in a struct or in the entries of a dictionary share one wake of the
  node that writes them. Each exit looks at the entry that it concerns
  (`table::endpoint::exits`, #5316).

## END-10

analyser: done

- A `ref` parameter of T is given a connection of T, and a `ref` result designates what its `return` names, a child of an input valid or not, read as `EndpointOf` or `ChildEndpointOf` with no payload read (FN-16)
- An assignment to a part of a `ref` result's `out` is `binding.immutable`, and `ref` on a `signal` parameter `ref.position` (FN-16, TYPE-12)

hgraph: partial

- A reader observes the designated input, fixed-list or growing-list child, tuple or struct
  field, or dictionary entry, of an input that is a `ref` parameter or not, through the
  reference port, including changes caused by rebinding or removing the target.
- The writer clears an entry or position that leaves its dictionary, growing list or map result,
  including a valid empty position at the end of the writer's evaluation (`detail::withdraw_leaving`,
  `detail::withdraw_tail`, #3196). An active ordinary reader of a saved reference
  is woken once and sees no value or time; the reference is not written, so a `ref` follower stays quiet
  (END-4, TIME-10, hgl_core#690, #2342). This includes the keys of a dropped empty dictionary,
  and the size of a list in it that holds no value, a list of structs or tuples among them (#4388).
  Tests: `saved_entries`, `list_endpoints_tests.cpp`. Left: a collection that a node of hgraph's own writes.
- A keyed map's `ref` reader observes a change of the selected entry's designation.
  Writing a value to the same entry leaves that reader quiet (MAP-2, #2061).
- Designations that one evaluation writes over are seen by no follower, and a captured handler leaves the same one
  whether it returns or fails (ERR-8, `demo.cancelled_references`, #5263).
- A timer can wake a node that designates an ordinary input. A follower-only wake refreshes
  the result without running the node's handlers.
- Left: Unsupported reference destinations follow FN-16.

hgl-rust: partial

- An engine dictionary keeps the slot identity across removal and restoration within an evaluation. A key that returns on a later walk of one cycle is a new entry. What a stopped member of a `map` held stays until the next cycle. Retired dictionary payloads, including those in exhausted slots, are released when the dictionary begins its first in-place edit in a later cycle. Removing an absent key leaves cleanup pending (#3741, #3959).
- Hand-wired references name an entry of a dictionary by its table, slot and generation, whatever type its keys have (#3724). A saved position expires when a list shrinks past it. See `graph::refs`, `graph::keys`, `graph::selections` and `table::endpoint`.
- Generated nodes name an entry by its key, and keep one that a `ref` parameter designated until it expires (#5301).
- Left: what the `hgl-rust` entry of FN-16 lists.

## END-11

analyser: partial

- `invalidate` takes `out`, or a place in it that is an endpoint of its own: a struct's field, a tuple's or a list's position, or a dictionary's entry, at any depth. A part of an `atomic<S>` is `endpoint.argument`, a part of a `ref` result `binding.immutable`, and either in `stop` is `out.lifecycle`.
- A direct value or reference input, or a child of either, is `binding.immutable` in any hook (FN-15). Tests: `endpoint_hooks`.
- A write that gives the place a value in the same handler is `out.write_after_invalidate` (END-4).
- A part of a `Pair?` result is named as one of a `Pair`: `invalidate(out.b)` (TYPE-9, END-8, #3908).

hgraph: partial

- A field or a position loses its value, and is in `removed` of the delta (END-3). A reader that is given the struct, tuple or list in that cycle, as at branch entry, never held it and has no removal (`hglrt::detail::before_cycle`, CTRL-2, #2049). CTRL-13 has the removals of one that moves from another source (#3021).
- A later write in the evaluation that gives the place a value fails with `value.write_after_invalidate`; any other is published. One to a part of `out` is checked before it is made, at a position that only the run gives too, so a write that fails publishes no other part. Tests: `review.write_after_invalidate` (#3160).
- A list position may be known only when the program runs. One past a growing list's end is not valid: nothing happens.
- For a `Pair?` result `invalidate(out.b)` withdraws `b` alone, and `a` keeps its value. Tests: `review.lost_children` (#3908).
- Left: a dictionary's entry.

hgl-rust: partial

- Invalidates a struct field or a tuple or fixed list position, including
  the leaves of a nested part. Siblings keep their stamps (#4547).
- Invalidates a whole dictionary or an entry alone, and a whole scalar or nullable result (#5224).
- Invalidates a window that is a field or an entry (#5316).
- Left: a part inside that entry, and a window by itself.
