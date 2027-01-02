## TIME-7

analyser: partial

- An entry, a field or a position of `out` that is a struct or a tuple takes a value of its type and no written delta, which `return` and `out =` take (EXPR-3, TIME-7d, #5881).
- A direct fixed-list pack entry returned to its matching result uses the entry's delta admission, with the instance supplying the entry type (FN-19, TIME-1, #5176).
- A direct `return q` or `out.quote = q` passes a non-`ref` composite input or window on to a matching place, including a nullable one. A window passes on to a window of the same type and bounds, and reads no list (TYPE-11, #5233). Like `delta_value(q)`, it needs ordinary admission (TIME-1, TIME-4).
- The shared rejection list excludes only `quote_without_admission` for hgl_core#726. Pinned Core expects a whole read for this direct return.

- After `invalidate(out[key])`, a direct write or an explicit delta update that supplies the same constant key is `out.write_after_invalidate` (END-4, END-11). An invalidated list entry starts with zero positions. Both write forms track later resizes by key (TYPE-16e). The name of a loop over `arg_keys(Ps)` is the key of its own pass, also in a projected key (CTRL-16, TYPE-16, #5277).
  A later dynamic key can replace an update (EXPR-9). The write still rejects if every possible replacement supplies the invalidated place. Otherwise the run checks it, as it does whole dictionary replacements.
- For list deltas after invalidation, removals preserve the sizes of children known to be unset, even when they have slots. Writes through dictionary keys preserve sibling list sizes, and a reduction that empties the list on every branch gives it a value (TYPE-16e, TYPE-16h).
- A nonempty fixed list with no valid position is itself unset, so removing it from its parent list preserves the sizes it holds (TIME-9, TYPE-16h).
- The declared type determines whether a nullable input, child or homogeneous pack entry can pass on (GEN-7q.5, FN-19). An instance supplies list sizes and element types for comparison with the destination and settles which tuple positions overlap (TYPE-10, GEN-10, EXPR-7). An atomic result takes a whole list even when the element type is generic (TYPE-9).
- A checked endpoint can pass on to a nullable result. A typed binding reads a whole value (ERR-14). A conditional delta entry supplies its part when every arm reaching the write supplies it (CTRL-10, TYPE-16).
- A write that every path of its handler reaches through `invalidate(out)`, and that shows it gives a value, is `out.write_after_invalidate` (END-4): a complete value, a designation, a compound assignment, or a delta written out that gives one. A held delta and an input passed on are left to the run. After `invalidate(out.b)` the same holds of `b` alone, in a write of it, of a part of it or of what holds it. A whole list that grows, `out = [7]` after `invalidate(out[0])`, is left to the run, as its type does not always have the position
- A null for a field of `out` whose `?` only marks omission gives it no value, so after `invalidate(out.tags)` it is no error. A value that may be null is left to the run (TYPE-14, #5278).
- `inject out` needs a result, including in a native contract, and is of the result's type
- `out` is read in a `when` and in `stop`, not in a `state`'s or a `cache`'s initialiser, and written only in a `when`, and a `return` with a value stands in neither `start` nor `stop` (`out.lifecycle`)
- A field or an element of `out` is assigned in a `when` as `out` is (EXPR-3)
- A window that is a child of `out` is read as the `list<V>` it holds, and assigned a V, which arrives, or a nullable V's delta (TYPE-11)
- No value held by a window in `out` is assigned, `out.prices[0] = x` (`binding.immutable`, TYPE-11)
- What a `return` in a hook, an assignment to `out` and a source's `yield` publish is a complete value of the result or its `delta<T>` (TYPE-16), as core's cases relay a set with `return delta_value(input)` and an `atomic<W?>` result takes `W?` or `delta<atomic<W?>>`; a window's result takes a V, which arrives, or an input passed on, and nothing else (`type.mismatch`), but of a nullable V its delta (`delta<atomic<V>>`) as well
- A `ref` result takes no value: a `return` to it, and `out =` of it, names an endpoint, which it designates, and `out` of it is as a `ref` parameter is (FN-16)

lowering: partial

- Plans designation observation for a fixed-list input that is passed on, itself or a position of it, to a matching result or a part of it, including a passive input (TIME-10, #5176, #5233).
- Lowers whole output writes and returns in written handlers to `Publish` (#3296).
- Plans writes and invalidations of fields and fixed positions alongside
  their typed statements, including computed indices (#4547).
- Left: other partial writes, designations and distinct changes for deltas and window arrivals.

hgraph: partial

- An input passed on publishes the delta it received, and a wake with none writes nothing (#5176, #5233): a struct, a tuple, a list, a dictionary, a set, the nullable of one or a window, by its name, a child of it at any depth, or the name that a `let` or a `for` gives to the child (ERR-14, TIME-9a). The place is the result or a part of it, of the same type or the nullable of it, which takes an unsized list, a dictionary and a child checked when it runs as their delta too (#5369). No value is read, so a partly valid input passes on what it has. A new key of `out[key] = q` is added only with a delta. The reader of a fixed list samples a new designation, for a position of the list too: each field, position and key in it that holds a value is given at every depth, quiet or shared, and a lost one is removed (TIME-10, CTRL-13). A set gives what the reader gained and lost. Tests: `demo.passed_on`, `demo.passed_windows`, `emit/passed_on.rs`. Two cases of the pinned core expect the whole value (hgl_core#726).
- A read of a struct field or tuple position of `out` sees earlier writes in the evaluation, even with a sibling unset (#5171).
- Left: a change of concrete struct alone ticks with an empty declared delta. A sample passes on valid concrete fields and drops those lost (TIME-9a, CTRL-2, #2778).
- Left: a struct, a tuple, a list or a dictionary that holds a window and is published whole is refused, as hgraph would give no arrival. An input that holds one passes on its delta (#5171, #5233).
- A list that grows, alone or in a part or an entry, holds the writes of each position and its length until the
  handlers finish, including on failure (TYPE-16e, END-3 to END-6, ERR-8, #5262). The length moves once, also where
  the list begins and ends with no value, which wakes no reader. A position cut off and given again is one update, and
  one regrown with nothing in it one removal. Tests: `demo.cancelled_lists`, `part_writes_tests.cpp`.
- A window in a part or an entry holds the last value that arrives, and takes one arrival in an evaluation (TYPE-11,
  END-9, #5262). One that the evaluation dropped and filled again starts anew, with no old exit to come. A cancelled
  write leaves an exit by age as it is. A V written is an arrival, and so is an input passed on that received one. An
  input with no arrival in the cycle writes nothing and does not count. Tests: `demo.cancelled_windows`,
  `demo.window_sampled`, `demo.window_exits`, `demo.window_refills`.
- A write that gives `out` a value after the evaluation invalidated it fails at the write with `value.write_after_invalidate`, for every form of a result and a `ref` one, in a later handler too (END-4). A delta that gives none, as `delta<Quote>()`, is written. After `invalidate(out.b)` a write fails where it gives `b` a value, and any other is written.
- A forwarded child delta passes the same check for the result and its invalidated parts. A child with no update writes nothing (TIME-9a.3, END-11, `given.iteration`, #4412).
- A scalar, enum, nullable or atomic struct result with multiple writes holds the last value or a clear
  until the handlers finish, including on failure (END-4, END-5, ERR-8, #4837). An equal write ticks.
  A published null is a value. A write then a clear on an invalid result stays silent.
- A struct, tuple, fixed list or nullable result with parts holds the writes of each part until the handlers
  finish, including on failure: single fields and positions, a whole value, and a clear of a part or of the whole
  meet in one change (END-3 to END-5, END-11, ERR-8, #5198). Each part is then set once, or invalidated once
  where it held a value on entry. One written and cleared on an invalid result stays silent. Tests:
  `demo.cancelled_parts`, `part_writes_tests.cpp`. The design is in `docs/design/delta-builder.md`.
- A `ref` result with multiple writes holds the last designation or a clear until the handlers finish, including on
  failure (END-4, END-5, ERR-8, #5263). One that restores the live designation held before publishes nothing, and
  the input written last is the one followed from then on (FN-16). A write then a clear on an invalid result stays
  silent. Tests: `demo.cancelled_references`, `references_tests.cpp`.
- Writes of fields and tuple positions that no two writes share, with no clear in the node, publish as they
  are made: each place is written once.
- A scalar or nullable `out` read in a `when` sees the latest write in the evaluation or the retained value.
  This includes a null test after an assignment (TIME-1, TYPE-15, #4837). A read in `stop` sees the last published value.
- A set, dictionary or list `out` read whole in a `when` sees the latest write in the evaluation or the retained value. A read of one that is not valid fails with `value.unset_read` (TIME-1).
- A read of an entry of a dictionary `out`, `out["a"]` or `out["a"]["b"]`, sees the latest write
  or the retained entry (#4702, #5198, #5262). A missing or removed key fails with `value.unset_read`.
- A field or a position of such an entry sees the writes so far, including a delta, or its retained
  value even with a sibling unset (#5360, #5262, `demo.out_entry_fields`, `demo.cancelled_lists`).
- Left: a read of a list result's element, `out[0]`.
- Publishes returns, whole `out` assignments and supported struct or tuple child writes.
- A null assigned to a field `V?` of `out`, V an atomic (`atomic<list<i64>>?`), takes the field's value, as it leaves the field out of a whole struct. It adds no list position and no key, and gives an unset dictionary no value. A field with no value stays as it is: a list keeps its size (END-4, TYPE-16). It is no `invalidate`: a later write may give a value (TYPE-14, #5278). Tests: `demo.left_out_places`, `emit/out_places.rs`.
- Writes `out[i] = v` and `out[key] = v`, alone or on a longer path (GEN-20,
  EXPR-3). An index or a key is evaluated before the value. A new key is added.
  A position at or past the end of a list that grows extends it, as a delta that
  sets the position does (TYPE-16). Left: a compound assignment to a part of `out`.
  A removal-only delta on a never-published or wholly invalidated dictionary
  establishes a valid empty value; later ignored removals are silent (TYPE-16).
  An entry's delta that sets no part, as `delta<Quote>()`, adds no absent key in a dictionary's delta, and makes an
  unset dictionary valid and empty (TIME-7g, #4380). Tests: `structs_nullable_tests.cpp`.
  An input passed on to an entry or a part of one, `out[key] = quote`, writes nothing where its delta gives an
  absent entry no value: no key is added and an unset dictionary stays unset, whether the evaluation holds its
  writes or not (TIME-7e, TIME-7g, #5881). An index outside a fixed list there fails all the same (EXPR-3).
  Tests: `structs_nullable_tests.cpp`, `demo.composite_deltas`, `demo.passed_on`.
  Whole-output invalidation notifies readers of supported collections. A source
  yields whole values or deltas. A window result exposes its latest
  staged arrival to reads in the handler body, and publishes the last arrival once.
  `valid(out)` asks the staged arrival directly.
  The first read of retained data after each write copies the samples in time
  and space proportional to their count. A later read reuses that copy until
  another write or withdrawal.
- A whole value or an empty delta makes an invalid `list<V, 0>` valid and
  ticks, including in a cycle after an invalidation. A repeat while valid is quiet.
- A set or a dictionary that one evaluation can write more than once holds its writes, and gives
  hgraph their net change once, when the handlers have ended, before a failure is passed on (END-5, ERR-8, #4702).
  What it holds follows the keys written, not the number of writes.
- The count is the static maximum along one evaluation path through the selected `when` handlers: `return`,
  `out = value` and `out[key] = value` each count one, and so does an `invalidate` of `out` or of a part of it. Runtime condition
  conjuncts count in short-circuit order before the body. Actions already taken still count along paths that
  continue into later handlers after a conjunct fails. A `return` ends its path, so two handlers that each only
  return count one. A read of `out` counts nothing, by a native that borrows it too (TIME-9). A call that gives `out`
  or a part of it to a `var` `endpoint<T>` parameter counts as one write of that place (FN-15, #5581).
- A node with fewer than two publishes at the write, but for one that asks `last_modified` of a part of `out` (TIME-9, #4602).
- An entry that is a struct, a tuple or a list holds the writes of each part. Removed
  and set again with fewer fields, its key is in `updated` alone, and the entry's delta has the lost fields in
  `removed` (TYPE-16i, #5198). The target writes no dictionary of nullable structs, tuples or lists yet (TYPE-9).
  A write that fails for what its delta names leaves the writes before it as they were (ERR-8, TYPE-16f).
- A key removed and set again in one evaluation starts a new entry, held or written directly: a
  direct write clears what hgraph kept of the old one, at every depth, before the
  delta applies.
- A list position dropped and given again in one evaluation starts anew in the
  same way (TYPE-16). An empty child, or a set with the members it had, given
  back by a whole write or delta stays valid and quiet. A final drop or a position left as a gap loses that
  value (END-5, #3196).
  The writer sees an explicitly removed empty row as absent immediately
  in validity checks and whole reads. Restoring it in the same evaluation
  preserves both publication times (#2586).
- A list delta names a composite position that lost its last value through
  a nested delta (#2813). `removed` leaves out a position in bounds that held no
  value on entry and ends with none, even after a temporary write, in a list of
  scalars too (#2757, #2816, #5346). One that ends with a value is in `updated`.
  A shrink names each position that it drops (TYPE-16e.6).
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
  fails (#4599). So it does with a result that is a scalar or a nullable one (#5224).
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
- A window input passed on, by its name or by a `let` of it, gives its arrival to the result. A wake with no
  arrival, as where a value only leaves it, writes nothing (TYPE-11, #5252).
- So does a window that is a field of a struct or an entry of a dictionary, by a `let` of it too, and one
  written to such a part. A struct or a dictionary that holds one is passed on by its change. A value
  written there arrives (#5316). Left: a whole value of what holds a window, which has no arrival.
- Generated scalar nodes publish whole values on return or assignment to
  `out`. Subsequent reads see the most recent write. Multiple writes in
  one evaluation produce one publication.
- A node gives a struct, a tuple or a fixed list whole. Every part is evaluated
  before the first is written, and every part ticks (#4543).
- A node can write, clear and read back individual fields and positions of
  these results. An input passed on directly supplies its change (#4547).
- Left: other partial writes, explicit composite deltas in general and designations.
