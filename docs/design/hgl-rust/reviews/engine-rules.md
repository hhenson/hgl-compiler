# engine-rules: engine-core.md against core and language rules

Read 25 Dec against core `fmain`, spec `1d946aa`. Programs are sketches: no engine exists to run them, so each finding is
proved by the quoted rule against the quoted design sentence. "Suspected" marks what I could not close.

## Findings (written as found; table at the end)

### F1 (P2) Remove-and-restore of a dictionary key keeps the old value in place: the entry's delta loses its `removed`
- Place: section 1, "Removing an older one sets `died = now` and leaves key and value in place. Setting it again in the
  same evaluation clears `died`".
- Program (END-5's own example): `out: dict<i64, Pair>` holds `1: Pair(a: 9, b: 9)`; one evaluation removes key 1 by a
  delta and then sets it with `delta<Pair>(a: 1)`.
- Rule: END-5, verbatim example: the update must be `1: delta<Pair>(a: 1, removed: ["b"])` and the entry ends `Pair(a: 1)`.
  With the value left in place and only `died` cleared, the entry ends `Pair(a: 1, b: 9)` and the delta is `1: (a: 1)`.
- Same for a nested collection value (`dict<K, dict<K2, V>>`, `dict<K, set<V>>`): restore must report every old inner key
  as removed.
- Mend: the removal itself (not the late erase) must walk the value and stamp each valid child lost (`-now`, inner slots
  `died = now`); the restore then starts from an invalid V. State it; the cost of a removal is then by the value's size.

### F2 (P2) One stamp per child cannot give "valid before the evaluation" for a child picked at run time
- Place: section 1, "`removed` is those with `stamp == -now`", "a write then `invalidate` needs 'was valid before'
  (END-4): one local, where `invalidate` occurs".
- Program: `out: list<f64, 4>`, positions all invalid; one evaluation does `out[i] = 1.0; invalidate(out[j])` with
  run-time `i == j`. The write overwrote the old stamp with `now`; the invalidate sets `-now`; the parent's computed delta
  names `j` in `removed` and the node wakes its readers.
- Rule: END-3 "names exactly the children that were valid before the cycle and are invalid after it"; END-5 "writing then
  invalidating an initially invalid endpoint ... stays unmodified ... wakes no reader". One local works only where the
  compiler can name the place; END-4 lists the run-time cases (key, index, delta, `var` call, a later handler).
- Also END-6/END-3: "The evaluation's writes do not move `last_modified(out)`": `out = 1.0; log(last_modified(out))` must give
  the time before the evaluation, but the write has replaced the only stamp. Holds for a scalar only with the same saved stamp.
- Mend: the first write of a cycle to a child saves its old stamp (a per-node undo list of `(child, old stamp)`, cleared in
  the epilogue), or the slot holds two words. Same list serves F1 and the parent's count of valid children.

### F3 (P2) `stop` of a mapped child is said to "still see the value" of a key that left: MAP-7 says the split input is invalid
- Place: section 1 "Late erase ... `stop` hooks and delta readers still see the value in the cycle (MAP-7)".
- Program: `map(f, prices)`; cycle T removes key "a" from `prices`; `f` has `stop { log(valid(price)) }`.
- Rule: MAP-7 "In `stop` it sees each input as it is in that cycle ... A split input is invalid if its argument has lost
  the key or position, even under `.inner`." The value kept in place by the late erase must not be readable through the
  child's input: `valid(price)` is false. (What `stop` may read is another argument's entry for the key, e.g. the price
  first supplied in the cycle `keys` drops the key.)
- Mend: a split input's read tests `died != now` (one compare, only in `stop` and in the cycle of removal); reword the
  sentence: the late erase serves the delta reader's removed key and `removed_value`, not `stop`.

### F4 (P2) A dictionary needs two memberships and two ticks; the slot table has one
- Place: section 1 table row `dict` ("Per slot `born`, `died` ... one stamp for the whole"), "A count of net changes ...
  decides whether the collection ticks", section 3 "The host's epilogue marks the result's readers once".
- Program: `let r = map(f, prices)` where `f` publishes nothing at first; readers `keys(r)` and `r`.
  Cycle T adds key "a": `keys(r)` ticks with `added: {"a",}`; `r` does not tick and, with no valid entry, is invalid.
  Later the child publishes then `invalidate(out)` while "b" stays valid: `r` ticks with `removed: {"a",}`, `keys(r)` does
  not tick, "a" stays a key and the second `map` over `r` keeps its child.
- Rule: MAP-10 ("The key enters `keys(result)` when the child starts ... even if the child never publishes. The entry is
  invalid until the child publishes ... the dictionary's delta names the first key in `removed`. The key still belongs to
  the result ... With entries but none valid, the dictionary is invalid").
- So "held before iff `born < now`" is wrong for the dictionary's own delta (it must be "entry valid before"), one stamp
  and one net count cannot serve `keys(r)` and `r`, and validity of the whole needs a count of valid entries, not of keys.
- The E3 code has an entry stamp beside the key times (`vals: Vec<Slot<f64>>`); the study's text and its tick rule do not
  use it this way.
- Mend: per slot key times (`born`, `died`) and the entry's own stamp (sign as for a scalar); per table two stamps and
  two net counts (keys, entries) and a count of valid entries; `keys(d)` is a view on the key times. Settle before the
  `map` slice: it fixes the table's layout.

### F5 (P2) Branch-start rule is given one formula; windows, signals and the `if`'s own sample do not fit it
- Place: section 1 "Branch start (END-2, CTRL-2) ... its delta view is then the whole value"; section 3 "When the
  designation changes, the reader ... notes `rebound_at = now`".
- (a) Window: `map(f, prices, w)` with `w` a valid outer `rolling_window<f64, 3>`, key added at T. Rule: END-9 / END-3
  "A reader that samples a window of either kind sees it modified, with no delta. This applies even when a value arrives in
  that cycle"; `removed_value` gives `err` in the sampled cycle. Design gives the whole value as delta. Signal: CTRL-2
  "counts as modified, and no more".
- (b) `if c { a } else { a }` (or two branches returning one outer connection): the designation does not change at a flip,
  so no `rebound_at`, no tick. Rule: CTRL-13 "It ticks once with the value held ... whether or not the result publishes
  then, and also where both branches give the same connection". Mend: the host stamps the designation `selected_at = now`
  at every change of branch; the reader keys on that time, not on identity. (A `ref` result is the opposite: END-10 "A
  result given the designation it holds gives its reader no tick", so the two cases need different stamps.)
- (c) `if {tick_on_change: false} c { a } else { b }`: END-6 "With `tick_on_change: false` it gets the selected result's
  own `last_modified`". No place in the design for a rebind that does not sample. Not covered.
- (d) A parent ticks with an empty delta when a child window is sampled or has an exit alone (END-3 "possibly an empty
  delta"; END-9 "The dictionary ticks without an update for that key"). "A count of net changes ... decides whether the
  collection ticks" then gives no tick; a struct's computed delta would list the window as updated because its time is
  `now`. Mend: tick = net count != 0 or validity changed or a child was sampled/exited; the window keeps arrival and
  exit times apart (it does: `left.stamp`), and `modified`/`last_modified` of a window use the later of the two.

### F6 (P2) A wake asked `0s` in the `start` of a child started mid-run has no path into the running cycle
- Place: section 2 "Timers ... fire the hints at T" (before the walk); section 3 "Start: ... run `start` hooks in rank
  order, set `started_at`, mark the ports".
- Program: `map(f, prices)` where `f` holds a node with no input: `start { schedule(scheduler, 0s) }`,
  `when scheduled() { out = 1 }`; key added at T.
- Rule: CAP-4 "in `start`, where `schedule(scheduler, 0s)` asks for a wake at the start, the node's first evaluation";
  TIME-7 "A node that publishes when the graph starts schedules itself in `start` and writes in its first scheduled
  evaluation". The hint for T enters the heap after T's hints fired; the node is no port, so nothing marks it. Either it
  is lost, or the engine picks T again (breaks CRUN-3: each cycle later than the one before).
- Mend: a wake at `now` asked inside `start` sets the node's due bit directly (it is above the host's rank in the child's
  own set, so no rank fault); only later times go to the heap.

### F7 (P3, not covered) Key set of a `map` over several dictionaries, or `keys`, is a join: net change must be taken over the join
- Program: `map{join: .outer}(f, xs, ys)`; cycle T removes "a" from `xs` and adds "a" to `ys`.
- Rule: MAP-5 (join), MAP-7 "A child starts in the cycle its key enters and stops in the cycle it leaves": "a" never
  leaves, so the child keeps its state and sees `x` invalid, `y` valid. Section 3 only says "walks the source's
  `touched`" and "a `u32` array maps source slot to host slot": walking `xs` then `ys` gives stop then start (fresh state).
- Mend: per host slot a count of the sources holding the key; pass 1 over all sources' `touched` updates counts, pass 2
  stops (count left the join), starts, then evaluates.

### F8 (P3, not covered) A child due for another reason in the cycle its key leaves must not run
- Program: `map(f, prices, tick)`; at T `tick` publishes (whole input, every child marked) or the child's own timer is due,
  and "a" leaves `prices`.
- Rule: MAP-7 "When a key or position leaves, the child stops without another evaluation." The design gives no order
  between "walk the source's `touched`", "walk due children" and stop. Mend: removals first, and stop clears the child's
  due word.

### F9 (P3) Tick decided by "a count of net changes" misses a change of validity
- Program: `out: set<i64>` never published; one evaluation adds 1 then removes 1 (or writes `delta<set<i64>>()`).
- Rule: END-5 "An initially invalid set that gains and loses a member becomes valid and empty and ticks once"; END-3 "such
  a delta makes the endpoint valid, empty and modified". Net count is zero: the design "wakes nobody".
- Mend: tick = net count != 0 or validity changed (see F5d for the third term).

### F10 (P3, not covered) `reduce`: ordered form, and a step that stops
- Section 3 gives the tree form only. RED-5 ordered form (`f(f(f(zero, x0), x1), x2)`, any `list`, needed for every
  non-associative `f`) has no design: a chain where position i's accumulator is the last valid step below it.
- RED-2 "A step runs while both its accumulator and member are valid. A step that stops starts again with fresh callback
  state": the tree node that turns into a pass-through must stop its `f` instance (stop hooks) and start a fresh one when
  the second side returns. The design keeps "an index of the subtree it passes on" and says nothing of the instance.
- Suspected: RED-2 "where `f` waits ... the reduction waits too" (Proposed) needs "started, has given nothing" told from
  "invalidated its result": two states of one stamp value 0 / <0. The sign encoding has them; say which is which.

### F11 (P2) A selection `d[k]` drops its watch at expiry: nothing wakes it when the key returns, or first appears
- Place: section 3 "the reader is invalid, is woken once without a tick (END-10) and drops its watch"; the watch is "under
  (container, slot)".
- Program: `let p = prices["a"]`; T1 removes "a"; T2 adds "a" again (new slot or new `gen`). Or `prices` has no "a" when
  the graph starts and gains it at T2.
- Rule: TIME-10 "A selection's designation can change when the key or index changes or becomes valid, when a dictionary
  entry appears or reappears, or when a growing list brings an index into bounds or shifts it"; END-9 "A key can select a
  new entry on reinsertion". (Dropping is right only for a saved `ref` designation: END-10 "The saved designation cannot
  reach it".) An absent key has no slot to watch.
- If the answer is "the selection node subscribes to the whole dictionary", say so and price it: 10,000 selections on one
  dictionary are 10,000 wasted wakes for each tick of one key, about 60 us at E2's 6 ns, against E3's 46-81 ns a key.
- Mend: a watch by key for keys not held (side table, looked up on insertion only); by position for a growing list, with
  `xs[-1]` a watch on the size. Also not covered: a watch on a container that itself sits in a slot (dict in dict): its
  name must carry the outer slot and `gen`.

### F13 (P2, not covered) A result dictionary whose entries are designations
- Program: `fn same(p: f64, x: Quote) -> Quote { x }` or `fn pick(p: f64, key: str, book: dict<str, f64>) -> f64 { book[key] }`,
  then `let r = map(same, prices, quote)` or `map(pick, prices, book)`, read by an ordinary reader with `delta_value(r)`.
- Section 3: "The child's last node writes its result entry in the host's dictionary in place" covers a child that
  computes. A child that returns an outer endpoint or a selection has no last node: its entry is a designation, and the
  references bullet describes one reader of one designation, not a collection of them.
- Rules to meet: END-10 "observes the endpoint designated as if wired to it"; MAP-10 (entry invalid while the target holds
  none, key still in `keys(r)`); END-9 "A mapped child returning a valid outer window as it starts gives the dictionary a
  sample ... The dictionary ticks without an update for that key".
- Open in the design: where the entry's stamp lives (at the target, in another container), who puts the slot into `r`'s
  `touched` when the target ticks (a watch per entry, served at whose rank), and whether a reader of `r` loads through
  per entry. This is hgraph's `map_` over `REF` results, the common case: settle with the `map` slice, not after.

### F12 (P3, not covered) Feedback holds "values"; the rule delivers the delta and re-homes windows
- Place: section 0 "values in a feedback", section 2 "A value fed back schedules T + 1us".
- Rule: CSVC-5.2 "What is delivered is what was published: the value, and what of it changed in that cycle"; CSVC-5.6 a
  `rolling_window` "crosses a feedback as a window of the same type ... Its first delivery of a window already held is a
  sample". Sched must hold the delta (or the far end re-derive it exactly), and the far end owns a second ring.

## Table

No `WIN-*` family exists at core `fmain` or spec `1d946aa`; windows are END-9, TYPE-11, CSVC-5.6.

| Rule | Case tried | Result |
| --- | --- | --- |
| CRUN-3 | time 0 as `never`, negative stamps | holds (`earliest_start` is 1us) |
| CRUN-4, CAP-4 | wake of a stopped child makes no cycle | holds |
| CAP-4, TIME-7 | `0s` wake in `start` of a mid-run child | breaks (F6) |
| TIME-1, END-1 | retained payload, null/NaN payloads valid | holds |
| TIME-2 | rank, once per node per cycle, feedback out of rank | holds |
| TIME-3, END-4 | wake on loss of value, `modified` false | holds (scalar) |
| TIME-5, MAP-7 | inputs as seen in `stop` when the key left | breaks (F3) |
| TIME-6 | state image, restore apart from init | holds |
| TIME-7, END-5 | scalar set twice, equal value ticks | holds |
| END-5 | set member removed and restored in one evaluation | holds |
| END-5 | dict key removed and restored by a delta | breaks (F1) |
| END-5, END-3 | invalid set gains and loses a member | breaks (F9) |
| END-3, END-4 | write then invalidate, child picked at run time | breaks (F2) |
| END-6 | `last_modified(out)` after own write | breaks (F2) |
| END-6 | `last_modified` of input at branch start | holds (`max(stamp, started_at)`) |
| END-2, CTRL-2 | branch start, held scalar or collection input | holds |
| END-2, END-9, CTRL-2 | branch start, held window or `signal` input | breaks (F5a) |
| END-3, END-9 | parent ticks with empty delta at a sample or exit | breaks (F5d) |
| END-7 | partly valid struct/list, last child lost | holds; null of `Quote?` clearing children not covered |
| END-9 | duration exit without arrival, one value per cycle | holds (one hint suffices: exits are 1us apart at least) |
| END-10 | expiry wakes an ordinary reader once, stale slot not reached | holds (the wake must be only "if it was valid") |
| TIME-10, END-9 | selection follows a key that returns or first appears | breaks (F11) |
| END-10, MAP-10 | `map` whose child returns an outer endpoint or a selection | not covered (F13) |
| END-11 | not read in the time | not checked |
| CTRL-2 | flip is stop and fresh start; repeat keeps child | holds; selector losing its value not covered |
| CTRL-13 | flip between branches giving one connection | breaks (F5b) |
| CTRL-13, END-6 | `tick_on_change: false` | not covered (F5c) |
| CTRL-2 | branch starts and ends in one cycle | cannot arise: one selector value per cycle; run end is CRUN-6 |
| MAP-5 | key moves between sources of an `.outer` join | not covered (F7) |
| MAP-7 | update keeps child; remove-and-restore keeps state; later return is fresh | holds |
| MAP-7 | child due by timer or whole input when its key goes | not covered (F8) |
| MAP-8 | split input invalid under `.outer`, entry cleared | holds |
| MAP-9 | `key` publishes once at start | holds |
| MAP-10 | key in result with invalid entry; `keys(r)` and `r` tick apart | breaks (F4) |
| MAP-1, MAP-6 | `map` by position over a growing list | not covered |
| nested | `dict<K, dict<K2, V>>` through `map` in `map`, outer key removed or restored | holds only with F1's mend |
| RED-2, RED-3 | tree, one side valid passes through | holds |
| RED-2 | step stops and restarts fresh | not covered (F10) |
| RED-5 | ordered form | not covered (F10) |
| CSVC-5 | fed-back delta, window through a feedback | not covered (F12) |

No P1: every break is mended inside the proposed shape. F1, F2, F4 and F9 add state the study says is not kept (a saved
old stamp per child first written in a cycle, two stamps and two net counts per table, a count of valid entries), so
"Nothing stored" and "The state before the evaluation is not saved" do not hold as written. The cost is not measured.
Nothing was run: no engine takes an HGL program. Read instead: `design/bench/rt/src/map.rs` (the E3 code). Its `Dict` has
`born`/`died`/`mark`/`gen` and restore (`slot_for` clears `died`), and `remove_slot` already stamps a scalar value `-now`
(so F1's mend exists for a scalar, against the study's "leaves ... value in place"). It has no net count (`feed_eval` always
sets `stamp = now`; `host_eval` ticks on `!out.touched.is_empty()`), no validity of the whole, no `keys(result)` tick at a
child's start (`born = now` without `touch`), no stop hook and one source: F3, F4, F7, F8, F9 are outside what E3 measured.

## For the owner

- Decision 7's "order of wiring" gives no order between the children of one `map`: the order in which they run, start
  and stop within a cycle shows in logs, `global_state` puts
  (TIME-12) and the first failure (hgl_spec#636), and no rule gives it: a) slot order (depends on the history of removals),
  b) key order (a sort per cycle), c) undefined as two nodes of one rank are. Recommend c in the rule, a in the engine,
  and first-failure parity with hgraph checked only between nodes of different rank.
