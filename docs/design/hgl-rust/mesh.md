# `mesh`: members that read each other

A study for hgl-compiler#3022, not a rule. `mesh` is not in version 1 (README.md, decision 21). This page says what it must do,
how the engine does it, what a trial showed, and what it costs. How it looks in HGL is on the issue, for the owner to decide.

**Main case: pricing and risk.** Members are prices or risk measures. An option asks for its underlying and a volatility, a
basket for its shares, a portfolio for its positions. Many members read the same few at the bottom. The depth is a few levels.
Market data ticks often, and who reads whom changes seldom.

**In one paragraph.** A mesh is a `map` whose members may read each other's results in the same cycle. The host gives each member
a rank and runs the due members from the lowest rank up. A member that asks for one that is absent, or that does not lie below it,
waits: the host makes or ranks the asked one, runs it, and walks the first one again from the piece that waited. So each member
runs its nodes once a cycle and sees one consistent set of values. The memory module of #3018 is enough as it is.

Marks: (run) is seen in a run of hgraph 0.9.41 or of the trial, (test) is a test in hgraph's `tests/cpp/test_mesh.cpp`,
(read) is from hgraph's source, (proposed) is neither built nor run.

## 1. Behaviour
In the traces a member is a number. Its value is its own number and the values it reads. `*` marks a tick.

| # | Case | Trace | hgraph 0.9.41 | Here |
| --- | --- | --- | --- | --- |
| 1 | Made on demand; paths meet again. Only 4 is asked for; it reads 2 and 3, and both read 1 | `1:10* 2:10* 3:10* 4:20*`, all in one cycle. 1 ticks: `1:11* 2:11* 3:11* 4:22*` | The same, each member once a cycle (run) | The same (run) |
| 2 | Paths of different length: 4 reads 1 and 3, 3 reads 2, 2 reads 1 | 1 ticks: `4:22*`, once, and never a mix of old and new | The same (run) | The same (run) |
| 3 | Nobody asks any more: 4 reads 3, 3 reads 2, 2 reads 1. Key 4 goes | All four stop in this cycle | The same (run; hgraph#2374) | The same (run) |
| 4 | A new edge, to a member that lay higher and ticks too: 5 reads 1, then 4 | `2:7* 3:7* 4:7* 5:7*` in the cycle of the change | The same (run) | The same (run) |
| 5 | One member reads 1 twice, and one of the two reads moves to 2. Then 1 goes from 10 to 11 | `3:16*`: the other read still holds 1 | **`3:15`**: member 1 is stopped, and the old value stays without an error (run; hgraph#2498) | Holds (run) |
| 6 | The only reader of 1 leaves in the cycle in which another arrives | 1 lives on, keeps its state and does not tick | 1 is built again: its state is lost, and it ticks (run, test; hgraph#2373) | Lives on (run) |
| 7 | Two members swap direction in one cycle: 1 read 2, now 2 reads 1 | `1:10* 2:15*` | Error "dependency cycle". Mended on main (hgraph#2375, read) | No error (run) |
| 8 | A circle: 1 reads 2 and 2 reads 1 | An error in the cycle that closes it | The same (run, test) | The same (run) |
| 9 | A circle that nobody needs by the end of the cycle: 2 begins to read 1, and 3, the only one that asked for 1, lets go | No error: 1 and 2 stop | An error (run) | No error (run) |
| 10 | A failure in one member | Ends the run. With `capture` in the member's body it ends the part that `capture` holds (hgl_spec#645), and the readers see the result that `capture` gives | Ends the run (run). An error output for each member is listed as not supported (read) | (proposed) |
| 11 | A member stops and comes back two cycles later | A new member: `1:12* 2:12*`, no state from before | The same (run, test) | The same (run) |
| 12 | A pause inside a `map` inside a `switch` inside a member, while keys enter and leave that `map` | Each inner member starts, stops and counts once | (test, without the key changes) | The same (run, at random) |
| 13 | A mesh in a mesh | The inner host waits as an inner `map` does, and its other members go on | A name leads to the innermost mesh of that name (read) | (proposed) |
| 14 | A name used from outside | The mesh's result is an ordinary dictionary: reading `prices[k]` there makes no member | The same (read) | The same |
| 15 | The keys of the result | The keys asked for, and no others | Also the ones made on demand (run) | Those asked for |

Three rules cover the table:
1. **The value is that of the plain recursion.** In each cycle every member has the value that a recursive function would give,
   worked out from today's inputs. How the host orders and pauses the members is never seen.
2. **A circle is an error exactly where that recursion would not end**, for a member that somebody asks for at the end of the
   cycle. So it does not depend on the order in which members ran, on what was read in the cycle before, or on a restart.
3. **A member lives while somebody needs it at the end of the cycle.** One that is left and asked for again in one cycle has not
   gone.

A member that is left in a cycle may still run in it, and this is not promised either way.

## 2. The engine
### What the host holds
The mesh is a host kind of its own. `map` and the others keep their code and pay nothing: a host whose members hold no selection
of a mesh never sees the answer "waits".

| By slot | |
| --- | --- |
| key index, generation, result column | As in `map` |
| `rank: i32` | Every edge that counts leads from a higher rank to a lower one |
| `needed: u32` | Who asks: `keys`, and each reader that is itself needed. A member with 0 does not run, and stops at the end of the host's turn |
| `held: bool` | It is on a circle or reads one that is |
| two list heads | The edges to its readers and to what it reads |

| By edge | |
| --- | --- |
| reader slot and place in it, target slot and generation | A weak designation: it keeps nothing alive |
| `asked_at` | The cycle in which it was last asked for |
| `aside: bool` | From an earlier cycle, and under question now (below) |
| four links | So an edge goes in constant time |

An edge belongs to one selection, not to a pair of members. That is what case 5 needs.

### Order
Due members wait in one bucket for each rank, and the host takes the lowest. Every member below it is then done, so "is the one I
ask for finished?" is one comparison of ranks. There is no list of waiting members to keep and to wake.

A selection `prices[k]` looks up the slot and its rank. If the member exists, is needed and lies below, the value is read at once,
with no pause. Otherwise the selection writes an ask, the walk answers "waits", and the host does what the ask says:

1. Absent: make it, at the reader's rank − 1. Ranks may be negative.
2. Not below the reader: if all that the asked one reads lies lower still, put it at the reader's rank − 1. This moves nothing
   else. If not, look for a path from the asked one down to the reader:
   - no path: raise the reader above it, and the reader's readers in turn;
   - a path with an edge from an earlier cycle: set that edge **aside**. It orders nothing any more, and its reader looks
     again when it runs. It asks for the same key, and the edge is new, or for another, and it is gone. Then try again;
   - a path of edges all asked for in this cycle: a circle. The reader is **held**.
3. The reader is due again, at its rank.

### A pause
A pause costs one more walk from the first piece that waited; nothing before it runs again, since a walk that is left keeps
its due bits, and the piece that waited gets its own back (`dynamic-children.md` 5). It goes up through each host on the way:
a `map` inside a member first goes on with its other due members and then answers "waits", so a basket of 500 new shares
pauses once and not 500 times. Passes 1 and 2 and the epilogue of a nested host run once a cycle, however often it is entered.
The walk tells the host whether it goes on, so there is no field for it in the frame. **What such a host needs after the pause
lies in its frame, never in a local** (section 4, fault 1).

### Who holds whom
Only weak designations between members. `needed` decides who lives, and the host alone changes it, between two walks. When it
falls to 0, what the member reads loses one, and so on down. Stops happen at the end of the host's turn, so case 6 falls out.

### A circle
A member that closes a circle is held: it runs no further in this cycle. Its readers look again, find that out, and are held as
well, so nothing above a circle runs on an old price. The others go on. At the end, a held member that is still needed is the
error, and one that is not needed stops like any other.

### Start, stop, checkpoint
- The start of a mesh is case 1 with all keys at once: no special path. A member makes what it reads as it runs.
- A stop runs the member's hooks in the host's epilogue. Its slot is used again from the next cycle, under a new generation.
- At the end of a cycle nothing waits, nothing is set aside and nothing is held. A checkpoint therefore holds the members and the
  key of each selection. Edges, `needed` and ranks are built again from these (proposed). Rule 2 makes that safe: no outcome
  depends on a rank.

### Memory
The outer frame holds, in this order: the sources, what members may see (key index, ranks, results, edge targets), and the
members. While a member runs it is exclusive and lies above; all it reads lies below and is shared. The split of #3018 gives
exactly that, so **`mesh` needs no new view of the unsafe core**. A member never touches the host: it appends asks to a list,
and the host applies them after the walk. A result of up to 16 bytes is copied into the column. A large one (a curve) needs a
pointer there, or the "two frames at once" view that `dynamic-children.md` 5 names; that one can come later.

### What stays out
- A member does not read the mesh's own key set in the same cycle: that set depends on what the members ask. hgraph has it, and
  gives a change to a member that has already run one cycle later (hgraph#2334).
- A selection stands in a graph, never inside a node's body, so no body waits.

## 3. What versions 1 to 4 must not do
The twelve rows of comment 173307 on #3022 stand after the trial. The trial broke row 9 itself (fault 1).

## 4. The trial
About 400 lines of Rust by hand, on the memory module of #3018 unchanged. Not for the repository. A member is
`switch(kind) { share | sum = map + reduce | option | one whose key follows a price }` and a node with state.

It is compared after every cycle with a model of about 40 lines that works everything out by recursion: values, ticks, losses,
which members live, how often each node ran, and that nobody publishes twice. No difference is left in the final version:

| Random run | Cycles | What was in them |
| --- | --- | --- |
| Edges reversed all the time, 4 to 15 members | 546,000 | 138,000 with a reversal, 462,000 pauses, 2,800 circles |
| Edges in any direction, keys that follow a price | 3,030,000 | 92,000 circles, all found and none too many |
| Downward edges, up to 60 ids | 144,000 | Kinds flip, sources lose their value |
| A book of 1,000 and of 4,000 ids | 1,800 | Up to 2,452 members; baskets, positions, desks, kinds and keys change |

Five faults planted on purpose are all caught. Not done: a run under Miri (not installed here), a failure inside a member, a mesh
in a mesh, a checkpoint.

**What broke.** These are the tests a real slice needs first:
1. A `switch` whose branch changed kept "the old value is lost" in a local. The new branch paused, and the loss was forgotten.
2. A member lost its last reader while its own asks were being applied. The member it asked for next was made, and nobody counted
   it, so it lived for ever. One run in 5,000 showed it.
3. A selection that was asked again and gave the same member made its reader run, though nothing had ticked.
4. The first rule for circles counted last cycle's edges as well. It called a swap in one cycle (case 7) an error. hgraph had
   just mended the same thing.
5. Raising the reader each time made the reversal of a chain quadratic: 69 ms at a depth of 4,000. Putting the asked one lower
   where nothing else moves makes it 1.7 ms, and 2.7 ms at 8,000. A shape that is still quadratic may exist.
6. The first tests did not see that a reader above a circle could run on an old price in the failing cycle.

## 5. Cost
The same book, with the same numbers in both programs, and the same totals after every cycle. Of N ids, 0.5 % are shares and 0.5 %
volatilities, 1 % baskets of 15 shares, 5 % portfolios of 20 positions, then desks and one firm; the rest are options. Only
the firm is asked for, so 642, 6,086 and 60,806 members live.

A tick, by the members it reaches (median, microseconds):

| Event | N | Reached | Trial | hgraph 0.9.41 |
| --- | --- | --- | --- | --- |
| A position opens | 1,000 | 3 | 0.7 | 880 |
| | 10,000 | 3 | 0.7 | 16,000 |
| | 100,000 | 3 | 1.3 | 420,000 |
| A basket is recomposed | 1,000 | 45 | 3.1 | 1,200 |
| | 10,000 | 52 | 6.4 | 24,000 |
| | 100,000 | 58 | 25 | 440,000 |
| A volatility ticks | 1,000 | 74 | 4.3 | 1,300 |
| | 10,000 | 328 | 53 | 25,000 |
| | 100,000 | 386 | 200 | 450,000 |
| A share ticks | 1,000 | 245 | 17 | 2,400 |
| | 10,000 | 1,193 | 220 | 45,000 |
| | 100,000 | 1,609 | 1,060 | 520,000 |
| Nothing in the mesh ticks | any | 0 | 0.1 | 3 |

- **The trial's cost follows the members reached, not the size of the mesh.** A member that runs costs about 0.1 µs in a mesh
  of 642 and 0.4 to 0.8 µs in one of 60,806. The work is the same; the memory is colder. A member is about 1 KB in several
  blocks here, so one block for each member, as `scale.md` has it, matters more for `mesh` than any part of its order.
- **hgraph's cost follows all that lies below the members reached.** Before a member runs, hgraph offers everything it reads,
  directly or not, and binds its inputs again (`materialize_mesh_evaluation_order`, read and sampled). Under a firm total that
  is the whole mesh on every tick. It is reported as an issue of hgraph.
- A steady tick allocates nothing in the trial.
- "Reached" counts ids by their edges. Up to a third of them do not live, since the firm does not need them.

The first cycle:

| Members asked for | N | Members made | Pauses | Trial | hgraph 0.9.41 |
| --- | --- | --- | --- | --- | --- |
| The firm | 1,000 | 642 | 146 | 0.4 ms | 28 ms |
| | 10,000 | 6,086 | 1,027 | 4.5 ms | 280 ms |
| | 100,000 | 60,806 | 10,037 | 53 ms | 4,100 ms |
| All | 1,000 | 1,000 | 146 | 0.5 ms | 48 ms |
| | 10,000 | 10,000 | 1,027 | 7.1 ms | 550 ms |
| | 100,000 | 100,000 | 10,037 | 106 ms | 7,200 ms |

- For each member made: 0.5 to 1.1 µs and 1 KB, against 44 to 72 µs and 33 to 40 KB. The trial allocates about five times for
  each.
- One pause for every four to ten members made. After a change of edges, a reader does not pause if the asked member exists
  and lies below it. It pauses once if that member must be made or moved.

**Read these with care.** The trial is code by hand for one program, with no error paths, no traces and plain numbers; hgraph is a
general engine. The factor between the two is an upper bound, and the shape of the curves is the result. The host was busy (load
70 to 100 on 128 threads), and single times moved by up to a factor of two. The values at N = 100,000 in hgraph come from one run,
the trial's are the middle of three.

## 6. A slice for it, when it comes
After R1b.2 and 4e. The host by itself (order, asks, `needed`, circles) with the model beside it, then the pause through each
nested host, then `capture`, then checkpoints. Tests: the table of section 1, the six faults of section 4, and the random
runs. Budgets: a tick that reaches 3 members costs the same at 1,000 and at 100,000 members but for the cache; the start costs
per member no more than a `map`'s start and one more walk for each pause; `map` alone is not slower by any measurable amount.
