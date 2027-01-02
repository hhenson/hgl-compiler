# Dynamic children: what `engine-core.md` leaves open

**Proposed, 25 Dec 2026, version 2. Nothing here is agreed beyond section 0.** Read after `engine-core.md` version 2 (start,
stop, three passes of a host, result column, resolvers, its bench), `scale.md` (hgraph's costs by file and line, level arrays,
limits), `references.md`, `memory-types.md`: none of that is repeated. Rules: core `fmain` mapping.md, capabilities.md,
execution.md; spec control-flow, errors. hgraph at `2fbf6ec83`: "(read)" is read by me in that commit's text, "(helper)" by a
helper. "(inference)" marks what no rule states.

**Prototype.** 960 lines outside the repository: one child mechanism under `map`, `switch`, tree and ordered `reduce`,
nested two deep, with three randomised tests. They pass; the last section has the run and its limits.

## 0. Decided by the owner (25 Dec), and what follows
- A nested graph (branch, map member, reduce step, captured graph) runs inside its host node, at that node's rank. It is a
  graph of its own; its ranks are not seen outside.
- The order between a map's members is the implementation's and never promised. Members may run in parallel, so none may
  rely on another's effects in the same cycle. HGL gets no context.

Follows (inference):
1. Which of two failing members is reported, the order of their log lines and the order of their starts and stops are not
   promised. The engine keeps slot order so that a run repeats itself; the differential test compares such output as a set
   within (cycle, host). OPEN item 2's part on `map` is settled by this.
2. CAP-6 already says it for the store: what a node sees of a `put` by a node of the same rank in the same cycle is undefined.
   Members of one host are in that position. Section 6 gives the engine's choice.
3. "Stops, then starts, then evaluation" (engine-core, F8) is a phase order of the host, not an order between members. It is
   this engine's choice, and no rule may demand it (the owner, OPEN.md C5).

## 1. A member's start and stop against its outputs and references
Host H at rank r, cycle T. Passes 1 to 3 are engine-core's.

**A key enters.**
1. Pass 1: the key is held. From here `keys(result)` has it whatever the member does (MAP-10).
2. Pass 2, after every leaving member has stopped: slot, image, `init`s, `start` hooks in the member's rank order. A hook
   reads no input (TIME-5); the member's result has no value yet; a hook that schedules sets a due bit (F6).
3. Pass 3: the first evaluation, every valid outside input sampled (CTRL-2). The result field is written or not.
4. H's epilogue: `keys(result)` ticks; `result` ticks if the entry got a value; a selection that wanted the absent key fires.
5. Above r in T: key and entry are there. A designation taken from now on names `(slot, gen)`.

**A key leaves.**
1. Pass 1: no longer held.
2. Pass 2, before any start: the due bit is cleared, so there is no evaluation at T (MAP-7). `stop` hooks in reverse rank see
   the inputs as at T; a split input is invalid only if its own source lost the key (MAP-7's example of `keys`); state and own
   result are still readable. Nested hosts stop their members here (section 2). Then `gen` is raised.
   Ruled (170601): `gen` is raised in the host's epilogue, and only for a slot that ends removed.
3. H's epilogue: `keys(result)` and `result` name the key removed; watches on the entry fire.
4. Above r in T: a read through a saved designation says invalid, and its resolver is woken once (S6, END-10); a hint of the
   member is refused when it is met. Nothing above r can read the stopped member.
5. After T, the drain: drops. The slot then goes on the free list and is taken again by its number. No page is given back in
   version 1.

**Neither.** An entry without a value (not yet published, or `invalidate(out)`): the key stays, the entry is `-now`, `result`'s
delta names it removed (MAP-10), `gen` is not raised, so a designation rides through the gap (TIME-10). A key removed and
restored in one evaluation of the source: neither list runs; the member is woken as for an update (END-5).

**As built (R1b.1, hgl-compiler#3037), for `map`.** As above, with these answers:
- Entering, 2: the slot is any free one. The first evaluation, not the hook, sees the inputs: what is valid is modified
  (CTRL-2). An `init` or `start` that fails leaves no member, and the key is no key of the result; the others still start.
- Leaving, 2: the host keeps the member's slot in each dictionary, so in `stop` an entry is invalid only where its own dictionary
  lost the key. Where that dictionary was itself an entry and has left, its entries are invalid too. `gen` is raised at the end of the
  turn; a slot that has had its last `gen` is not used again.
- Leaving, 4: there are no designations yet. A hint of the member is refused by its `gen`.
- Leaving, 5: there is no drain. The values are dropped at the host's next turn, before the slot can be taken.
- Neither: as written. A key that leaves and had no value loses none: its member stops, and the result's entry does not tick.
- Where the graph around ends, the host stops its members at its own place in the reverse order.

**`gen` at the stop (engine-core v2 against my v1).** v1 raised it at the free and compared `stopped_at` beside it wherever a
`gen` was compared: the same answers with two loads for one. Nothing needs the other reading: `stop` hooks and the delta's
`removed` read the block directly, never through a designation. I take v2's rule; the prototype now raises at the stop.

## 2. Nested maps (member M of H1 holds host H2)
- **Start.** M's start allocates nothing for H2: an empty table and slab (`memory-types.md`, small stores). H2 is a piece of M
  and runs in M's first evaluation: inner members start and run there. So: M's hooks, H2's members' hooks, their first
  evaluations, M's later pieces (a `reduce` over H2), all inside one evaluation of H1 at T.
- **An outer key removed and restored in one evaluation** (Carbon's finding 6, one level down):
  ```hgl
  # books: dict<str, dict<str, f64>>; "EU" holds {"DE": 1.0, "FR": 2.0}
  # one evaluation: remove "EU", then write "EU": {"DE": 3.0}
  ```
  "EU" is held before and after: M keeps its state and is woken. The removal walked the value (engine-core, F1): "DE" and "FR"
  lost `held`. The write sets "DE" again: removed and restored, its member keeps its state and ticks. "FR" ends removed: its
  member stops. END-5 at each level (inference: a rule holds at every level).
- **Stop of M.** H2's `stop` entry runs at H2's place in M's reverse walk and stops H2's members: by their number, and only
  if their template lists a `stop` hook; otherwise nothing per inner member. Inner `gen`s are not raised: every path into
  an inner member passes M's `(slot, gen)`, which is. M's result, a dictionary whose value column is H2's slab, is **not**
  walked: nobody can restore it in this evaluation, since H1 runs once and its key table has netted. Engine-core's
  "removal walks the value" is for an entry of a plain dictionary, which its writer can restore. So a stop costs hooks, not
  size; memory goes at the drain.
- **Timers.** As built (R1b.1) each host has the queue of its members' hints, and its own wake is the first of them that still
  counts. So a hint names no path, and one that a stopped member left wakes nobody above.
- **The nested result** `dict<K1, dict<K2, R>>`: the entry of k1 is H2's table and slab. No copy; the delta is by change at
  each level (outer `touched`, then inner).

## 3. `switch` and temporal `if`
**As built (#3797, #4737).** The switch copies its result and drops the old frame after stops: a scalar whole,
a composite part by part, a set or a dictionary whole at a flip and by its changes after. At a flip a part or a
key that the new result lacks is removed, which is the delta of CTRL-13.
The plan groups branch readers by leaf (#4547). The host records changed offsets on later walks but leaves
the `cx.parts` mask unset, so `notify` wakes every group. Each `PartLeaf` checks its leaf's stamp or the
later walk's publication report before waking downstream readers (TIME-3).
The host of a `capture` sets the mask, so its parts have no `PartLeaf` (#5628).
One region fits the largest arm. Each start runs the initializers in that region.
Only nested hosts save their own reusable buffers by arm. See [the counts](DECISIONS.md#bounded-storage-3797).

**Design for results that are read in the branch's frame.**
- **A flip at T, in order:** stop the old branch (hooks in reverse, `gen` raised); image of the new one into the other region,
  `init`s, hooks; its first evaluation; in H's epilogue the resolver's slot takes the new result or, if the branch gave none,
  loses its value. hgraph withdraws the old value (switch_node.cpp:360-376 (helper); OPEN G12 is with the architect).
- **Regions, not a block per branch.** Two regions of the largest branch's size, used alternately, as hgraph
  (switch_node.cpp:543-549 (read)). One region only where no branch owns memory and the result is no collection, tuple or
  struct: nothing then waits for the drain, and the old bytes have no reader after the hooks. Otherwise a
  reader still asks in the cycle of the flip what the old result held (CTRL-13, `references.md` 4.1). Own links are relative (`scale.md`), so a branch runs in either.
- **A flip every cycle.** The region wanted is the one stopped a cycle ago. If its drain has not run, the host runs it
  before the image copy (bounded by one branch), as the table takes back a slot that awaits the drain.
- **Flip back:** the image again, fresh (CTRL-2). A repeat of the selector: nothing. Selector without a value: stop, no start,
  the result loses its value. `if` without `else`: a stop only (CTRL-3).
- **A branch without state:** no hook, an image of outputs. A branch that only names an outer endpoint: no block at all, the
  resolver alone (`references.md`).

## 4. `reduce`
Tree shape, bytes and time a change: `scale.md` 3.5 and engine-core 5. Added here:
- **A pair has four states, not a bit** (RED-2; Carbon's finding 7).

  | State | Means | At the pair above |
  | --- | --- | --- |
  | none | no valid member below | the other side passes through |
  | value | `f`'s result, or the one valid side as it is | combined |
  | waits | `f` holds a member that is valid and not whole, and has not run | waits too; at the top no value, and not `zero` |
  | gave none | `f` ran and has no result, or invalidated it | as none; but at the top not `zero` |

  Engine-core's bit "a valid member lies below" decides `zero`; a second bit tells "waits" from the rest. A single member
  that is valid and not whole passes through as it is ("`reduce` does not test that a member is whole").
- **`f` with state: one member, one step.** With leaves by slot number an arriving member starts exactly one step, at the
  lowest pair on its path whose other side holds a member, and a leaving one stops exactly one. No other step restarts;
  the steps above keep their state and are woken. hgraph's dense leaves move the last leaf into a hole and swap banks at
  growth (reduce_node.cpp:915-964, 236-240 (helper); `scale.md`): steps restart whose members did not change. RED-3 allows
  any grouping, but each restart is a start and a lost state.
- **Order at T:** levels from the bottom, so a step starts after both its sides are written and is evaluated at once, sampled;
  a step stops before its pair is recomputed as a pass-through.
- **Depth is by the highest slot ever used**, not by live members: after a million keys, 20 levels for ever (20 loads a
  change). No shrink is proposed.
- **The grouping differs from hgraph's.** Over `f64` the last digits can differ (RED-7 allows it; OPEN G3). The differential
  test compares tree results over `f64` with a tolerance, or its cases use `i64`. Copying hgraph's shape brings back the
  restarts above.
- **Ordered form (RED-5).** A chain over positions. A change at position p runs every step from p to the end, because each
  later accumulator ticks: cost n - p, an append costs one step. hgraph keeps its chain the same way since 8fcd0ac68
  (`hgraph-patterns.md` 28: rebuilt before that, 4,000 members 10.3 s against 12 ms). Engine-core's "the last valid step
  below" needs no search and no copy through gaps: 4 bytes a position, written in the forward walk. A member no longer
  valid stops its step; valid again, it is fresh. A member valid and not whole: the fold waits from there, as in the table.
- **Running total:** stays with OPEN ("later, on a measurement"): core has no `inverse` law (RED-7); over `f64` a subtraction is no regrouping.

## 5. `mesh` and recursion
**`mesh` was left out of version 1 (the owner, 25 December; OPEN.md C12). It has rules now (MESH-1 to MESH-10), and the
engine has it wired by hand (README.md, decision 21).** This part was written before that. It says how
the design leaves room for it. The architect has agreed it (25 December). The study, with a trial by hand, is `mesh.md`.

What it needs beyond `map`: a member reads another member's result in the same cycle, so members have ranks among themselves,
and these change while the program runs. In hgraph (mesh_node.cpp (read)) a member that asks for a key that is absent makes
that member; one that asks for a result not yet settled in this cycle pauses and goes on from the same node once it is; the
asked member gets a rank below the asking one, and its readers are ranked again; a cycle of members is an error. The rank there
only avoids needless pauses: the pause is what makes the result right.

What stays as it is, and why it can:
- **A member has no place in an order.** Links are relative or go up to the host; the image and the plan are the template's;
  a holder names `(slot, gen)`. So a change of rank rewrites no link, no plan and no frame, and moves no block.
- **The order is the host's alone.** One routine of the host picks the next due member, by slot for a `map`. The order between
  a `map`'s members is promised to nobody, so no other code can have come to rely on it.
- **The due word is the cursor.** A piece's bit is cleared when it runs, and a piece that waits gets its bit back, or it would never
  run again. A walk that is left keeps the bits of the pieces not yet run, and walking the member again goes on from there.
- **A host inside a paused member needs more than the bits.** Where the member has a `map` or a `switch` inside, that host's
  passes 1 and 2 have run and must not run again at the same time, or a key is counted twice; and what its pass 3 needs from
  them must outlast the pause. The list of what the versions before `mesh` must keep to is comment 173307 on
  hgl-compiler#3022; rows 8 and 9 are this point.
- **A result of another member is an entry of the host's result column**, which is the slab: it lies in that member's own frame and is
  read there (last row of the table). The way to it is a designation and a resolver with a watch or a wanted key (`references.md`), as
  for `d[k]`.

What `mesh` adds, as a host kind of its own; `map` and the other hosts pay nothing for it:
| Part | What it is |
| --- | --- |
| Rank of a member | An array of the host by slot, beside `gen`; not in the frame. The host's routine takes the due members by (rank, slot) |
| Who reads whom | Per selection an edge: the key, slot and generation that it reads, a weak designation (`references.md` 4.2), listed at both members. A new edge puts the asked member below the reader where that moves nothing else, or raises the reader and its readers. An edge that closes a circle makes one group of its members with one rank (engine proposal, `mesh.md` 3). Each member on the circle gives an `err` (the owner, 27 December, `mesh.md` 2) |
| A pause | One more answer of a piece beside `Idle`, `Ran` and `Fail`: "waits for slot s". Only the resolver of a selection in a mesh gives it, and only the walk and the host read it, so generated code does not change |
| A key that is absent | Where a member asks for it, it starts a member in this cycle; it stops at the end of the cycle in which nobody asks for it any more |
| A reader outside | Every call of a mesh that stands in no implementation of a mesh is a request, as of a `subscribe`: a member that lives is read at once, and the key reaches the mesh in the next cycle, through a feedback (the owner, 27 December, `mesh.md` 1). The host has one turn per cycle (section 0), and outside hosts proceed without pausing. One host serves all meshes joined by calls in line (engine proposal, `mesh.md` 3) |
| Two frames at once | The member that runs is exclusive, and all others are shared: a result of any size is read where it lies, and nothing is copied. Where each frame is an allocation of its own (#3018), the host takes the running one out of its table, and no new view is needed. The slab needs one function of the unsafe core, with its own Miri tests: this slot to write, all others to read, the same slot refused |

- To keep from version 1 (PLAN.md section 4): the one routine that picks the next member, bits cleared piece by piece, and no
  rank or order of members in a frame, a plan or a link.
- A `mesh` runs its members on one thread, or in parallel only inside one rank; section 6 is for `map`.
- Until then, one step later it exists already: the map's result fed back and selected by key, a resolver with a watch
  (`references.md`).
- Recursion ends on an ordinary value (FN-3, `graph.recursive`): the templates are a finite tree at build, one a call site.

## 6. A parallel runner: what the layout keeps possible (not built)
Members of one host on several threads in pass 3, their starts and stops in pass 2; all else on one thread. Engine-core v2
gave up threads inside a graph; this is the one place the owner's ruling opens.
1. A member's pieces write only the member's block. Holds: the result column is the slab, nested hosts lie inside it.
2. They read outside only below the host's rank, frozen while the host runs. Holds: `Stored: Send + Sync`.
3. **Every other effect is an append through `cx`**: hints, watches and wanted keys, retire entries, the slot in the result's
   `touched`, log lines, sends to services, channels and adaptors, `put`s, a failure. Generated code never holds Sched. The
   host applies each member's appends in slot order when it ends. To keep from slice 1: the interface, not the buffers.
4. Applying at once (one thread) differs from applying at the end in two places only:
   - a `get` after a sibling's `put` in the same cycle. CAP-6 calls it undefined. Engine's choice: members see the store as
     it was when the host began, and their `put`s land at the host's end, in slot order. A test build reports a member
     that reads a key a sibling wrote in that cycle.
   - a failing member: one thread stops the walk, several have already run the others. See "For the owner" 2.
5. No counter shared between members. Engine-core's `start_no` is one: see section 7.
6. Arrays by slot (`gen`, due words, the key planes) are written by the host in passes 1 and 2; in pass 3 a thread owns
   whole due words, 64 slots each. No atomic.
7. The page pool is taken from several threads: a pool per host, or a lock on the rare path.
8. A nested host runs on its member's thread. A `reduce` after the host is on one thread.

## 7. Where this differs from `engine-core.md` version 2
| # | Engine-core | Here | Reason |
| --- | --- | --- | --- |
| 1 | A pair of the tree holds one bit | Two: section 4's table | RED-2: an `f` that ran and gave none lets the other side pass; one that waits does not |
| 2 | A `switch` holds a block per branch | Two regions of the largest, or one (section 3) | Bytes in every member that holds a `switch` with many cases. Scalar arms rerun initializers (#3797) |
| 3 | `start_no`, a run counter, 8 B a child, one sort at the end | The cycle of the start, already in the header, then the place in the structure; nothing at all if "For the owner" 3 is b | A shared counter cannot be taken by members in parallel, and the order between members is not promised |
| 4 | "Removal walks the value" | Not for a stopped member's result; inner `gen`s stay | Section 2: no restore is possible, the outer `gen` closes every path |
| 5 | Ordered form reads "the last valid step below" | An index of 4 B a position | No search, no copy of the accumulated value |
| 6 | Threads inside a graph given up | Members of a host stay possible: section 6 | The owner's ruling |

Why a member's start costs in hgraph: `scale.md` section 2. Added (read): a mutex and two shared-pointer counts a node at
construction (node.cpp:2700-2706, 785-803); a third attach of every node by the entry's move-assign (graph.cpp:2730-2740);
a tree node a child with a wake (graph.cpp:243, 1139-1175; the comment at 1205: 17% of a 200-key dense map).

## 8. The prototype, when it is run
`cd design/children-work && memcap 16G timeout -k 10 300 ./target/release/children test 20000` (about a minute). It asserts,
every cycle, against models that recompute everything:
- `map` of `map` of `switch` with a `reduce` over each `map`, timers at both depths: every entry, the total, the counts of
  starts, stops and timer fires, and that no member ran with nothing due. Covered and counted: a row removed and restored in
  one cycle with cells that keep their member (section 2); cells added and removed in one cycle; entries with a live member
  and no value (MAP-10); saved designations refused from the stop cycle on and never reaching a later occupant.
- the tree over slots with holes and growth, with members valid and not whole, with and without `zero` (three of section 4's
  four states; `f` is `add`, which always gives).
- the ordered form over a growing list with gaps and an `f` that counts its own runs: result, step starts and stops.
`children tick|life|reduce` print timings; engine-bench has the figures that count, these were not taken.

## For the owner
Ruled (170601), so none of the three goes to the owner: 1 a, only where `f` is a value function; 2 d is allowed by MAP-12; 3 b, by structure (`838.v4` on hgl_core#838).
1. **A step of a tree `reduce` that has given a result and then meets a member that is not whole.**
   ```hgl
   struct Quote { bid: f64  ask: f64 }
   const fn sum_q(a: Quote, b: Quote) -> Quote => Quote(bid: a.bid + b.bid, ask: a.ask + b.ask)
   fn total(qs: list<Quote>) -> Quote => reduce{associative: true}(sum_q, qs, Quote(bid: 0.0, ask: 0.0))
   ```
   Three whole quotes give a total. Then `qs[2].ask` loses its value, then `qs[0]` ticks. RED-2's proposed sentence covers
   only an `f` that "has given nothing yet". a) The result has no value while any of two or more valid members is not whole.
   b) Each step keeps what it gave, as any lifted call: `((q0, q1), q2)` then shows the old total and `(q0, (q1, q2))` a
   new `q0` with the old rest, so the grouping shows. **Recommend a**: the only answer that hides the grouping RED-3 leaves
   to the implementation.
2. **A member fails under a `capture` outside its `map`** (amends OPEN item 3). `capture(g, d)`, `g` holds `map(h, d)`; keys
   "a" and "b" tick in one cycle and `h` fails for "a". a) "b" does not run and its tick is lost (item 3's recommendation;
   hgraph's enclosing graph, graph.cpp:968-971 (read)): only a runner on one thread can give this, a parallel one has run
   "b" and cannot undo it (ERR-8: no rollback). d) The host finishes the members due in that cycle, then the failure
   leaves it; nothing else of the captured graph runs. hgraph's own keyed capture already goes on to the other keys
   (map_node.cpp:1397-1412 (read)). **Recommend d**: it follows from "no member relies on another".
3. **The order of stops.** CRUN-6: every node is stopped "in the reverse of the order they started in". A graph holds maps
   X and Y, X before Y; X's member x1 started in cycle 5, Y's y1 in cycle 7, X's x2 in cycle 9. At the end of the run:
   a) x2, y1, x1, then the graph's nodes: a number a child and a sort at the end (engine-core). b) By structure: the graph's
   nodes in reverse rank, each host stopping its members at its place, in no promised order: y1, then x2 and x1. hgraph
   does b (map_node.cpp:1477-1490 (read)); it needs nothing per child and stays parallel. **Recommend b**, CRUN-6 then
   reads "each graph stops its nodes in the reverse of their rank, a host its members there".

## Test run (25 December 2026, after the owner's word)

`children test 20000` passes in 5 s: `map`, `switch` and `reduce` against the model over 40 seeds x 20,000 cycles (2.28 million starts, 2.27 million stops, 6.05 million timer fires, 35,372 rows removed and restored in one cycle, 4.29 million entries with a live child and no value); the tree `reduce` and the ordered `reduce` over 20 seeds x 20,000 cycles each.
Five faults were put into a copy. Four are caught: `gen` not raised at a stop, a `reduce` step that forgets an unfinished member, an ordered step's count, a host that stops without its members.
**One is not caught:** a branch that starts and does not take the held value as modified (line 441 without `started ||`). In the model the selection is made from the same input that the branch reads, so a branch only ever starts in a cycle in which that input ticked. A slice's tests need a selector of its own. No timing was taken.
