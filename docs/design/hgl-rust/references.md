# References in the `hgl-rust` engine: study and proof

**Proposed, 25 Dec 2026. Nothing here is agreed.** Tested against `engine-core.md` version 2 (the 10:07 text). Read at spec `1d946aa`,
core `5c2b628` (`fmain`), compiler `1ffba3f` (`fmain`), hgraph `2fbf6ec83`; copies in `design/ref-src/`. Prototype: `design/ref-bench/`
(3,300 lines of Rust, no new `unsafe`). The table in section 1 is the fixed part; the mechanism is free. "(inference)" marks what no
rule states; † marks a row where the rules are silent or two readings exist. Section 10 says what was not tested.

**Result in one paragraph.** The designation as a value, read with a generation compare, holds: 19 row tests and 60,000 random
graphs agree with the model on three designs. Two things in version 2 do not hold up. (1) A reader per reference that resolves and registers for
itself costs 10.5 ns a read against 6.3 direct, 20 at depth 4, and 23 to 43 ns a reader at a change that moves its watch; one resolver a
reference (hgraph's own pattern 4, as a small piece in the plan) costs 16 to 36 ns a reference a tick and leaves every reader a plain
reader: 6.4 ns, flat with depth, 7 a reader at a change. (2) A reader without state cannot give END-4, a removal by what it held, or "same endpoint,
no tick" across two references; the resolver holds those bits once. Re-pointed links (hgraph refined) pass too, after three faults of the kind
December's fixes show; they are the dearest at a change. Recommended: version 2's `RefSlot`, watches and wanted keys, placed in
one resolver a reference; inline only where the readers are few and in one instance (a setting: three to ten); no collection copied.

## 0. hgraph's patterns: what each is for, and what Rust does with it
In `ref-src/hgraph/`: `tsr` = `time_series_reference.{h,cpp}`, `alt` = `ts_output/alternative.cpp`, `tl` = `ts_input/target_link.{h,cpp}`,
`bv` = `ts_input/base_view.cpp`, `fwd` = `ts_input/impl/target_link_forwarding_storage.h`; `fc`, `ls`, `ng` = the `.rst` on forwarding
chains, linking strategies and nested graphs. Each pattern is judged by the behaviour it guarantees.

| # | Pattern (where) | Problem it solves | Rust | Reason for any departure |
| --- | --- | --- | --- | --- |
| 1 | Reference value: empty, peered, non-peered, with a shared lifetime guard (`tsr.h:63-68, 207-225`) | A value that names an output and outlives it | Refined: `{root, steps, (slot, gen)}` | Outputs are offsets, not objects; a generation compare replaces the guard and its allocation |
| 2 | Equality by current designation; the writer expires, then compares (`tsr.cpp:300-325`) | A repeat is quiet; first write after expiry is not (END-10) | Kept as is | - |
| 3 | The reader asks the output for a view; "no stub nodes at any layer" (`tl.cpp:145-168`, `ng.rst:260`) | No extra node in the schedule | Departs: a resolver piece | A node visit there costs microseconds; here 16 ns, and it removes all state from readers |
| 4 | The view of a reference lives on the reference's output, one a schema, shared by readers (`alt.cpp:2515-2558, 2662-2716`) | Resolve once, not once a reader | Kept: this is the resolver | Version 2 gave it up (one `RefSlot` read a reader); figures in section 6 |
| 5 | Structures of references seen as values: notifiers per leaf, `TSDProxy` (`alt.cpp:2719-2900`) | A `dict` of references read as a `dict` of values | Refined: only a `map` result can be one (TYPE-12); the host forwards | 11 ns a child, the result stays an ordinary `dict` |
| 6 | An output given to a `ref` input is sampled once at start (`alt.cpp:2423-2489`) | A designation that never changes | Kept as a compile-time fact: no cell, an offset | - |
| 8 | A re-bind stamps the link: "must LOOK like a tick" (`tl.h:192-266`, `ls.rst:585-588`) | Row 1: tick with the held value | Kept: the resolver's copy carries the stamp | - |
| 9 | Bind and unbind are silent; a withdrawal wakes once, not modified (`bv.cpp:1715-1760`) | END-4 | Kept; needs "valid before" a reader (finding 2) | - |
| 10 | One move a link a cycle; a round trip is no move (`fwd.h:18-37`, `tl.cpp:43-129`, `fc.rst:195`) | Intermediate states inside a cycle | Not needed | The resolver runs once a cycle, after every source: there is no intermediate state to undo |
| 11 | A link holds the producer; nothing reads through another link (`fwd.h:57-61`; "18 links 1.2 s", `fc.rst:27-34`) | Chains | Kept: readers link to the resolver; depth 1 to 4 flat | Read-through grows 4 to 5 ns a hop |
| 12 | Each output a reference names is observed on its own (`alt.cpp:1094-1274`) | Wake only for the one named | Kept: a watch at the endpoint named | Version 1's "all candidates" cost 10 to 12 ns a reader a wasted tick |
| 13 | A child of a reference is a node (`detail/reference_child_projection.h:26-74`) | `p.bid`, `p[k]` of a reference | Refined: a step of the designation | No node |
| 14 | Entry of a `dict`, also absent: observers by key (`keyed_observer_index.h:14-80`) | G4 | Kept: wanted keys by (table, key) | - |
| 15 | Expiry by walking the enclosing slots (`tsr.cpp:61-73`, `bv.cpp:330-381`) | END-10 | Refined: `(slot, gen)` a level | One compare, no walk, no clock |
| 16 | Nested nodes re-bind every boundary every cycle (`nested.cpp:334-347`) | A child input of a moving outer reference | Not needed | The child reads the resolver by a fixed link |
| 20 | A reference does not tick with its target; nodes add a second, plain input (`ctl.h:544-554`) | TIME-10 | Kept; the compiler's hidden inputs read the resolver | - |
| 22 | `notify` runs inside the write (`notifiable.h:11-41`; "a rebind callback can overwrite the reference", `alt.cpp:1248`) | Immediate propagation | Departs: watches fire in the owner's epilogue | The use-after-free class (hgraph #2064, #2069, #2172, #2056) |

Reasons not found in code or documents, for the owner: why a plain unbind is silent but a withdrawal wakes (9); why 6 samples only
at start; why a saved reference expires from the next cycle and not the cycle of removal; whether identity of a saved entry is the
slot and not the key by intent (15); whether `TSD[K, REF[V]]` was meant to be a user-visible `map_` result (decision 1).

## 1. What `ref` must do: the fixed table
An ordinary reader of a `ref` result. Notation of the tests: number = ticks with it, `x` = woken, not modified, `_` = silent.

| # | Situation | Observation | Rule | Test |
| --- | --- | --- | --- | --- |
| 1 | Scalar, `follow(pick(flag, bid, ask))` | Another endpoint: ticks that cycle with the held value, target silent or not. Same designation again: nothing. Endpoint left behind: nothing. New target without a value: not valid; woken once, not modified, only if valid before; ticks at its first publication | FN-16, TIME-10, END-4, END-10 | `r01` (2), core's `[2,3,_,1,4,_]`, `[1,_,7,_,1]`, `[7,-1,_,9]` |
| 2 | Field, `return q.bid`; `return p.bid` of a `ref` parameter | As 1 on the field; the second follows `p` as it is re-designated | FN-16 | `r02` |
| 3 | Whole struct or fixed list | At a change: every valid child updated; a child never held is not removed, even if the new target loses it in that cycle. A child held and not valid in the new target is removed, by what the reader held before the cycle, at every depth (CTRL-13, hgl_spec#648; the test covers only "never held") | FN-16, CTRL-2, CTRL-13, END-3 | `r03` |
| 4 | Element: `d[k]` in a graph; `return input[key]` in a node | Selection: designates the entry of now or nothing, first in the cycle its graph starts; live to empty is a change of the reference. In a node: the logical entry, the key as the `return` ran | GEN-21a, FN-16 | `r04` (2) |
| 5 | Key appears later, is removed, comes back | Logical: `_ 1 2 x 5 31 35 _`. A saved designation: row 11 | FN-16, END-10 | `r04_r05` |
| 6 | Child of `map` that returns `ref` † | Silent: MAP-7 to MAP-10 have no word on references. Assumed: the entry observes the endpoint as a reader would; `delta_value` holds the entries whose target ticked | - | `r06` |
| 7 | Result of `switch` or temporal `if` at a flip | Samples: one tick with the held value, also where both branches give one connection; a repeat of the selector: nothing; selector lost: woken once, no tick. Every collection, tuple and struct: all of the new target updated, removed = held before the cycle less held now, at every depth (section 4.1). A list's size only where it differs; two equal sets give a tick that names no change | CTRL-13, CTRL-2 | `r07` (3) |
| 8 | `ref` through `ref` | A relay that returns its `ref` parameter samples as it runs: `[1,2,3,11,12]`. An ordinary input given a `ref` result and returned follows: `[1,10,11]`. A designation taken from a selection is weak: when the entry goes away it designates nothing, and the returning key is a new endpoint (the owner, OPEN.md C17; the prototype still had it follow the key). No `ref<ref<T>>` | FN-16, TYPE-12, END-10 | `r08` |
| 9 | Absent | Never written, or `invalidate(out)`: `valid(param)` false, reader not valid and silent; clearing wakes an active follower once, `modified` false. Empty designation: a valid reference to nothing. A `ref` parameter is passive to its target: `[1,_,_]` | TIME-10, FN-16 | `r09` (2) |
| 10 | In a struct or collection | No type holds one (TYPE-12). A list literal of connections: each element its own link; one re-pointed, the other reports in place | TYPE-12 | `r10` |
| 11 | Kept across cycles | Not in `state` (TYPE-12). The designation that a relay's `ref` result keeps is weak: with its entry it goes away, designates nothing from then on and never dangles; expiry wakes no follower; the first write after wakes the follower once, the reader stays silent; the key back or the slot reused never reaches it | END-10 | `r11` (3 scripts) |
| 12 | Target dies in the cycle | Moves away as the old one dies: one tick, the new value. Moves to an entry removed then: woken once. Removed and restored in one evaluation: no change of membership | END-4, END-5 | `r12` |
| 13 | In a feedback † | No source text writes one (TIME-2). It "delivers what that input observes one smallest step later" (CSVC-5): the value crosses, the designation does not (inference) | CSVC-5 | `r13` |
| 14 | Reference changes and target ticks | One tick, the new target's value; the old one's tick is not seen; old ticks and new has no value: woken once | CTRL-13, END-4 | `r14` |
| 15 | Away and back in one cycle † | Ends on the endpoint it began on: not woken, not modified; a follower of the reference itself is woken. hgraph wakes the reader (pattern 10) | TIME-7 (inference) | `r15` |

## 2. References the user did not write
The compiler has no IR node for `ref`: modes on parameters and results (`hgl_analyser/src/types.rs:1233, 1129`), selections
(`src/wire/children.rs:20, 51`), and side tables (`src/references.rs:55`). Its 14 devices by what is known when:

| Known at assembly: a constant offset, no cell, no cost | Chosen at run time: a `RefSlot` and a resolver |
| --- | --- |
| A graph that passes a result on; an alias; a field, a constant index of a fixed list, a tuple position; an outer connection captured by a `map` child or a branch (bound once a child); an output given to a `ref` parameter; the entry of a `map` child's own key (slot number); the pairs of a `reduce` | `switch` and `if` results that give an outer endpoint or a `ref`; `d[k]` and a moving index; a node's `return` among several inputs; a `map` child that returns `ref`; per-requester service results |

In the 22 emitter goldens (demo fixtures, no `map` or `reduce`; a count of spellings, not of programs): 27 uses are fixed links
(`capture<` 10, `element_port(` 11, `field_port<` 6), 46 are `switch` results, 18 are references a reader must follow
(`follow_designation(` 6, `_refs_(` 6, `select_entry(` 4, `designated(` 2). A `switch` whose branches make their own result needs no
reference here: the result is the child's field (engine-core 5). So most of today's `REF` plumbing disappears (inference from that count).
The node IR must say, a result: `Ref`, its candidates as lists of steps (`return book[key].bid` is two; Carbon 7c), each logical or
sampled, and "selected" for a branch; an input: `Value` or `Ref`, and whether its source is a reference; a boundary port:
value, designation or both (Carbon 7a: `relay(q)` and `q.bid` of one connection; the cell and the resolver are those two routes).

## 3. Where hgraph pays
Every input pays about 48 B a link (`fc.rst:768-771`), a notify hop a tick, and `binding_for` at bind. A change of reference: refresh,
then detach, bind, subscribe and stamp a leaf, re-point each follower, rebuild the peers vector, wake. Every cycle regardless: the
re-bind compare of nested boundaries (16) and the publisher's compare (2). Complexity: code that runs inside a write (22), one fact
kept in several copies (producer, stamps, designation, key set), and intermediate states inside a cycle (10). The fault classes by
issue title: use after free in notify, stale designation (#2126, #2051), wrong tick at a re-bind (#2443, #2057, #2199, ...),
unobserved named output (#2357, #2052-#2055), nested boundaries (#2189, #1986). The compiler's own share: seven review rounds on
one boundary fix (hgl-compiler `36fb160c7`), and six classes of fix by commit title: a designation lost at a child boundary, `map`
split, sample at a change, stale target, wake at start, validity through a reference.

## 4. Three designs
P: every reader resolves the `RefSlot` itself (engine-core 2). S: one resolver a reference, a piece ranked after the source and its
candidates; it copies a small value into an ordinary slot, readers are plain. H: hgraph refined: one shared resolution, each
reader's link re-pointed when it changes, exact subscriber lists, no code inside a write.

| | P | S | H |
| --- | --- | --- | --- |
| Rules of section 1 | all | all | all, after 3 fixes |
| A target tick | K resolutions | 1 resolver, K plain reads | K reads through a link record |
| A change | K readers woken; each resolves and moves its watch | 1 resolve, 1 watch move, K ticks | 1 resolve, K re-points before any reader runs |
| A reader's state | 0 to 48 B, or the faults of finding 2 | 0 | 64 B link + 24 B watch |
| A reference | 32 to 48 B | + 64 to 96 B and one rank | + 96 B and a list |
| Reader with no reference | pays nothing (measured) | nothing | nothing |
| Stale slot | reads not valid: the generation is compared at every read | same, in one place | reads the old endpoint if one re-point is missed |
| Reused slot | never matches; a stale watch costs one evaluation (mutation M4: not observable) | same | same |
| Freed child | the host's `(slot, gen)`; not prototyped | same | every link re-pointed before the block is freed |
| Away and back | cannot arise | cannot arise | needs a move record (2 of my 3 faults) |
| Readers in other instances | each registers at the target | read the resolver like any outer endpoint | each link registers |
| Unsafe | none new; a typed offset is forged from data in three helpers | same | same |
Not suited to S: a collection or a window (the copy is by size); those readers resolve inline, with held bits (P).

**As built (R1b.2, hgl-compiler#3040): S, for scalars and the entries of a dictionary.** A reference adds one node: the value, the
designation and the place of its want. One that selects a key adds that want, 24 B, at the host; a member of a `map` that selects
takes 85 B more than one that reads its own entry (100,000 members, `tests/counts.rs`). No reader registers, and nothing is asked
when an instance starts. The two answers of the table that a host changes: a watch is not dropped by its generation when met, but
goes with its member; and readers in other instances read the resolver as any outer output.

### 4.1 What a reader held, at every depth
**Agreed by the architect (25 December); not built.** CTRL-13 (hgl_spec#648) counts a change of endpoint from what the reader held BEFORE the cycle, at every depth:
with a `dict<str, Quote>` whose entry x stays but has no ask in the new target, the delta is x with `ask` removed. The prototype's
readers hold a bit a key, which cannot say that. The old target as it is now cannot either: it can change or go in the same cycle.

- **A value that the resolver copies** (16 B or less): its copy is what the readers held. Before it takes the new value it goes over
  the children; one that was valid and is not in the new target gets the stamp `-now`, as at any loss.
- **A value that is read through:** the reader keeps nothing a key. In the cycle of a move the resolver holds the old designation
  beside the new one, and whether it showed a value at all. What was held is then the old target as it was before the cycle, read from
  the old target's own stamps and marks when the delta is read:

  | A child of the old target, at any depth | Held before the cycle T |
  | --- | --- |
  | stamp above 0 and before T | yes |
  | stamp `-T`: it lost its value in this cycle | yes |
  | stamp T: it ticked in this cycle | yes, unless it is marked "had no value before" |
  | stamp 0, or a loss before T | no |
  | a member of a set, or an entry that has no stamp of its own: held and not `added`, or `removed` | yes |

  `-T` is always "yes" because no writer leaves it on a child that had no value before its evaluation: the epilogue puts back the
  stamp of a place that was invalid and ends invalid (engine-core 3).

  Two facts are new:
  1. **The mark "had no value before"** is the lowest bit of the stamp's own word, in every stamp. A mark in a table's slot word would
     not be enough, even if that word had room: `Quote(bid: bid, ask: ask)` made in a graph has no storage, its children are the
     outputs of separate nodes, so a plain scalar output needs the mark too. Stamps keep their order, and engine time in microseconds
     leaves room for the bit. Only `In` and `Out` see it, so R1a does not wait for it: it comes with slice 3a, and 3b.1 uses it. The
     writer sets it at the end of its evaluation, where it still has the old stamp. It is read only beside a stamp T and written with
     it, so nothing clears it.
  2. **A list keeps the size from before the evaluation** beside its size, not the one before its last change: one evaluation can
     change the size twice. It is read only where the size's stamp is T, and `size_modified` is given only where the two sizes differ.
     The stamps of a dropped tail stay until the drain, so what the tail held can still be read.
- **The old side goes through references too.** With `let s = if a { p } else { q }` and `let r = if go { s } else { b }`, `a` and `go`
  can flip in one cycle. Then `s` already designates its new branch when `r` asks what it held. So every reference on the way, an
  entry of a `dict` among them, is read by its OLD designation if it moved in this cycle.
- **A reader whose own instance started in this cycle held nothing.** A `map` member that starts in the cycle of a move reads the same
  resolver as the others, but its delta removes nothing (CTRL-2).
- **An old target that goes in the same cycle** is still there: nothing is freed inside a cycle, and its drops wait for the drain. This
  read has a door of its own, open only to the delta of a move: it takes a generation that is current or was ended in this very cycle,
  and refuses any older one. By the ordinary door the designation already names nothing. So a `switch` may reuse the region of the
  branch it leaves only where no reader can ask what its result held (dynamic-children 3).
- **Cost:** nothing at a tick but the mark, nothing a reader; at a move by the size of the two values, and only if the delta is read.
- **Not taken:** bits at every depth in each reader. Every reader would pay by the size of the value, at every change, for a move that
  may never come.

What was never held is not named, even if the new target loses it in that cycle. A first selection, and one after a loss, removes nothing.

**Tests (4e.3 and 4e.4):**
1. The two flips above: `a` and `go` flip in one cycle, and what `r` removes is counted from the branch that `s` designated before it.
2. A `map` member that starts in the cycle of a move: its delta removes nothing, while that of a reader that was there does.
3. A move away from a `Quote` made of two connections, one of which gets its first value in that cycle: that child was not held, so it
   is not removed.
4. A list that shrinks and grows in the cycle in which its reader leaves it: what is removed, and whether the size is given, go by the
   list as it was before the cycle.

### 4.2 The runtime's own code: fixed wiring first, a weak designation as the fallback
An HGL program cannot store a `ref` (TYPE-12). hgraph's first runtime, in Python, kept outputs in its global state: a context and a mesh
each put one there under a path at their start and took it out at their stop (`_context_wiring.py`, `_mesh_node.py`), and
`_context_node.py` looked it up. The owner would allow that only with great care and by a weak pointer, and is open to doing without it
(25 December). hgl-rust does without it wherever wiring can be fixed at assembly.

**The rule.** The runtime's own code holds no designation of its own, and there is no registry of endpoints by name. Who reads what is
linked at assembly, or is a selection `d[k]` like any other, with its resolver, watch and wanted key.

| Looked at | How it does without |
| --- | --- |
| `feed`, `request`, `publish`, `channel` | Linked at assembly; nothing is looked up by name while the graph runs (services 1) |
| `subscribe` | An ordinary `d[k]` on the adaptor's dictionary |
| A link or an adaptor | A pair of adaptors over channels, bound by name when the graph is built; between processes only names, keys and values travel |
| `record`, `replay` | A sink and a source, wired as any node. A recording holds names and values, never a place |

**The fallback, where fixed wiring cannot do it.** Each such place is named here, with the reason:

| Place | Why wiring cannot be fixed | Holds |
| --- | --- | --- |
| `mesh`, when it comes (dynamic-children 5) | Which member reads which is known only while the graph runs, and members come and go | Per edge the key of the member asked for, and its slot and generation |

None is known in version 1. What such a place holds is a weak designation, and three things bind it (the mechanism is agreed by the architect, not built):
1. **Checked at each use.** It is a place and its generations, never an address and never a count that keeps the endpoint alive. The
   interface has one door, which compares every generation on the way and gives the endpoint or nothing. The fields are private, so
   there is no use without the check. The one other door is that of 4.1, for the cycle of a move, and it checks too.
2. **The holder is told when the endpoint goes.** A designation is taken together with its watch, and there is no way to take one
   without it. In the epilogue in which the endpoint goes the holder is woken or its entry is cleared, so nothing keeps an old entry.
   The watch lies at every step that can go, each table entry and each member: the outermost that goes tells the holder, and a stop
   need not walk what lies inside.
3. **The key is kept, not the endpoint,** where the endpoint may come back: the wanted key of `d[k]`. The new endpoint is taken when the
   key returns; the old designation does not come back to life.

A watch, a hint and a request book's client are no such case: they name a READER by its path (`NodeRef`), are checked by generation in
the same way, and a stale one is dropped when it is met. Native code never gets a designation, only `&T` for the call (engine-core 6).
**Tests:** with the first such place: the endpoint goes, and its holder is told once, in that cycle; the key returns, and Miri shows that
the old designation never reaches the new endpoint; an outer member stops, and the holder of an endpoint inside it is told.

## 5. The prototype and its faults
`ref-bench/src`: `store.rs` (slot table with `gen`, `pre`, late retire; watches by slot, wanted keys by key), `eng.rs` (designation,
`RefOut`, resolver, P, S and H readers, `map` host, `switch`), `build.rs` (assembly a design), `model.rs` (no ranks, slots,
generations or watches: recomputes every reader each cycle), `tests.rs`. 19 row tests pass on P, S, H and the model; the random test:
60,000 graphs of 8 to 23 nodes, 50 cycles, 8.9 million reader-cycles (5.2 million through references), 3.5 million ticks, 232,402
wakes without a tick, no difference. Mutations: no generation raise, no wake for a wanted key, no sample at a selection: each
caught by row tests and within 147 seeds. The prototype also had the option that hgl_spec#648 drops; faults 3 and 4 belong
to it. The faults I made:
1. H: a sample taken while following a `switch` was kept after the reference stopped following it in the same cycle (seed 257).
2. H: a sampled designation can itself follow another reference; the re-point was missed and the reader held 3 for 1 (seed 1345).
3. H: a change of branch without a tick, from an intermediate state, survived a plain move later in the cycle (seed 5228).
4. Model: after such a change it reported the old keys removed at the next tick.
5. First draft: a `dict` valid only while an entry is; END-7 makes an emptied one valid. One test expectation in the wrong order.
None found in P or S after the first build. They share the resolver, and the model shares my reading: a common error would pass.

## 6. Measurements
Release, 128 cores at load 226 to 246, so +-20 %; min to median of 7 runs, two runs agree within 10 %. Lean readers in generated
shape; a cycle includes 13 ns for the source and the harness. `ref-bench/bench-run2.txt`, `bench-million.txt`.

| Case | Direct | P | P, v2 reader (no state) | S | H |
| --- | --- | --- | --- | --- | --- |
| Target ticks, 1 reader, ns a cycle | 22.4 | 28.4 | 25.9 | 38.8 | 27.0 |
| 10 readers | 78 | 143 | 113 | 115 | 101 |
| 1,000 readers, ns a reader | 6.3-6.5 | 13.6-13.8 | 10.5-10.8 | 6.4-6.6 | 8.7-9.3 |
| No reference on the path, 1,000 readers, us | 5.0-6.8 | 6.7-6.8 | - | 5.5-6.7 | 6.3-6.8 |
| Reference flips each cycle, 1 reader, ns a cycle | - | 48 | 45 | 60 | 65 |
| 10 readers | - | 205 | 144 | 142 | 292 |
| 1,000 readers, ns a reader | - | 16.2 | 10.5 (no watch moved) | 7.0 | 23.4 |
| Flips between two `dict` entries, 1,000 readers, ns a reader | - | 42.7 | - | 6.7 | 23.7 |
| Candidate not designated ticks, 1,000 readers, ns a cycle | - | 12,158 | 9,701 | 29 | 14 |
| Chain depth 1, 2, 3, 4, 100 readers, ns a reader | 6.0-7.1 | 14.6, 18.7, 23.5, 24.9 | 10.0, 14.5, 19.5, 20.4 | 7.5, 6.5, 6.9, 6.8 | 6.9-9.4 |
| Chain, root flips, depth 1 and 4, ns a reader | - | 16.8, 27.8 | - | 7.5, 7.6 | 22.7, 23.7 |

| `switch` over two `dict`s (P; S within 10 %; H 43 to 45 and 115 to 122 ns at a flip) | 10,000 entries | 100,000 entries |
| --- | --- | --- |
| Flip, no reader, ns | 32-34 | 31 |
| Flip, one entry read, `(switch ...)[k]`, ns | 104-106 | 98-100 |
| Flip, whole read with removed keys, ns an entry | 5.8-5.9 | 19-23 |
| No flip, one entry ticks, ns | 63-66 | 77-78 |

`map` of 10,000 keys whose child returns `ref` (same in all designs: the host forwards): start 115 to 133 ns a key, of which the
source `dict` and its reader alone 75 to 91; stop 61 to 63; one key ticks 160 to 172 ns a cycle (source and reader alone 93 to
95); one child changes its designation 144 to 187; an outer target of 100 or 10,000 children ticks: 10.3 to 12.1 ns a child.
1,000,000 children on one outer target: 22 to 26 ns a child a tick, 150 to 158 ns to join or leave, watches 24 MB.
Memory: `RefOut` 48 B (32 with two stamps), reader state in P 48 B, resolver 96 B (64 for a scalar), link in H 64 B, watch entry 24 B
plus a 4 B head and a hash entry a watched slot or key; `map`: 12 B a child, 24 more where it names an outer target.
Reading: a flip costs nothing by size unless the whole delta is read; PLAN's gate (a read through over twice a direct one) is met
by S (1.0, plus 16 ns a reference a tick), by the v2 reader at depth 1 only (1.4 to 1.7; 2.2 at depth 2, 3.4 at depth 4), and not
by P with state (2.1). S loses with one reader (38.8 against 25.9 ns a cycle), is level at ten on plain ticks at depth 1 (115
against 113), and wins from about three where a change moves watches or the chain is deeper than one.

## 7. In the engine and the node IR from slice 1
1. Slot record with `gen`, raised when the member leaves, in the owner's epilogue; no slot freed inside a cycle; `pre`, the stamp
   before the cycle's first write (END-4, END-5, removed keys). 2. Watch heads by slot and wanted keys by key in Sched, fired from
   the owner's epilogue, entries `(node path, argument)` with an inbox for hosts; dropped when the slot is freed. 3. The plan
   builder can insert a resolver piece after a source and its candidates; a target lies below every reader. 4. A piece that is
   marked and finds nothing is not a wake (every prologue filters). 5. The unsafe core's rule for a forged typed offset: only from
   the assembler. 6. The IR fields of section 2, in its first version. 7. Reader observations `(valid, modified, value, delta, woke)`
   as the unit the differential harness compares.

| Step | Proves | Programs, both targets |
| --- | --- | --- |
| R1 structures | rows 11, 12 by hand-written pieces | this prototype's `r11`, `r12` |
| 4e-1 scalar, resolver | rows 1, 8, 9, 14 | core `reference_ticks.hgl` (pick, relay, wakes); `hgl_cli/tests/hgraph/ref_start.rs` |
| 4e-2 selections, keys | rows 4, 5, 11, 12 | `reference_children.hgl`, expiry tests of `reference_ticks.hgl`; `dictionary_selection.rs`, `absent_children.rs`; `by_key` of `examples.changed_endpoint` |
| 4e-3 whole struct, list | rows 2, 3, 10 | `list_whole_selection.rs`, `made_of_connections.rs`; Carbon 7's `pick_list`; `by_reference` of `examples.changed_endpoint` |
| 4e-4 `switch`, `if` | rows 7, 15 | `branch_samples.rs`, spec `examples.branch_sample`; Carbon 3's `in_branch` with a plain `if`; the rest of `examples.changed_endpoint` |
| 5 `map`, `reduce` | row 6, readers in children | `keyed_map_key_changes.hgl`, `map_children.rs`; Carbon 3's `in_map`, 4's `nested_read`, `pin_tail` |
| 6 services | row 13 | `captured_reference.hgl`, service conformance |

## 8. Against version 2 and Carbon
- Carbon 3a (reader in a child of an outer reference): with S the child reads the resolver as any outer endpoint; no new path.
  3b (`map` child returning `ref`): prototyped, the host forwards through watches with an inbox.
- Carbon 4a, 4b (`books[v][s]`, `xs[-1]`): steps in the designation; only one keyed step and chains of cells are prototyped.
  4c (first write after expiry): prototyped, `r11`.
- Finding 1, against "one `RefSlot` read a reader" and "a reader registers": section 6. Finding 2: two stamps on the writer cannot
  tell a reader that was valid from one whose old target first published in that cycle (END-4), nor a child it held (row 3), nor the
  same endpoint through another designation (row 15: the v2 reader ticks with the held value, hgraph and P/S do not).
  Finding 4: a `map` result as `RefSlot`s makes every read of the result a read through; copy values of 16 B or less.
- Confirmed: withdrawing "subscribes to all candidates" (10 to 12 ns a reader a wasted tick); wanted keys; expiry by generation;
  delta of a re-pointed collection by size only when read; watches by the million cost 24 B and 22 to 26 ns each.

## 9. Decisions for the owner

**Settled by the owner, against the recommendation of item 4** (OPEN.md C17). A designation is weak. When its endpoint goes away it
designates nothing, it never dangles, and a key that comes back is a new endpoint (END-10; hgraph's TS-23). A selection `d[k]`
keeps no reference: it selects anew when the key returns (TIME-10).

1. **A `map` child that returns `ref`** (rules silent). `fn child(key: str, n: i64, a: f64, b: f64) -> f64 => pick(key == "a", a, b)`,
   `let r = map(child, ks, a, b)`; `a` ticks. a) `delta_value(r)` holds the keys whose child designates `a`; b) a compile error;
   c) the entry changes only when the child runs. Recommend a: a graph passes a `ref` result on unmarked (FN-16).
2. **Same endpoint, another designation.** `fn route(g: bool, inner: f64, x: f64) -> ref f64 { when modified(g) { if g { return inner }
   return x } }`, `follow(route(g, pick(f, x, y), x))`; in one cycle `f` moves `inner` from `x` to `y` and `g` turns false: `x` before,
   `x` after. a) the reader is not woken, a `ref` follower of `route` is; b) woken, not modified (hgraph); c) ticks with the held
   value (version 2 as written). Recommend a: FN-16 speaks of "another endpoint".
3. **A child held, not valid in the new target.** `let q = if go { b } else { a }` over `list<i64, 2>`; `a` holds an ask, `b` none.
   a) the ask is removed in the delta, as a key of a `dict` is; b) nothing removed. **Answered: a** (OPEN.md C16).
4. **A designation taken from a selection.** `sample_reference(take, select_entry(key, book))`; `book["a"]` is removed and returns.
   a) it follows the key, as the selection does; b) it named the entry and has gone away with it (END-10). The study recommended a.
   **Answered: b.**
5. **Keys after a change of branch that gives no tick. Answered:** there is no such change. The owner has dropped the option
   (OPEN.md C18, hgl_spec#648); a change of endpoint always gives the whole difference, removals included.

## 10. Not tested
Several instances: a reader in a child block, a designation into a branch, a freed child, watches across instances. Nested dynamic
collections, what was held at more than one depth (4.1), list positions from the end, sets, windows through a reference, several steps in one `return`. Generated code: the
nodes are hand-written and generic. No run against hgraph cycle by cycle: the expected sequences are the core's tests and the
spec's examples, copied by hand. Checkpoints, per-requester service references, a real feedback loop, structs above two fields.
Timings on an idle host; the break-even between inline and resolver comes from two runs at one size of node.
