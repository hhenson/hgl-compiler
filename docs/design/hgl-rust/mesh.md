# `mesh`: members that read each other

A study for hgl-compiler#3022, not a rule. `mesh` is not in version 1 (README.md, decision 21). This page says what it must do,
how it looks in HGL, how the engine does it, what a trial showed, and what it costs.

**Its purpose, in the owner's words** (25 December): "this is the objective of [the] code to share the computation dynamically and cache the
results".

| Standing | What |
| --- | --- |
| Decided by the owner, 25 December, on the issue | The spelling ("In HGL"). Which keys a result shows, that a mesh without `keys` takes them as a `map` does, with the same setting `join`, that equal calls are one mesh, and that any reader may ask a mesh by key, a `map` too (section 1) |
| Proposed, in no rule yet | A read by key in no `map` and no `mesh` asks as well; which read asks; what is reported when a whole reader stands before one who asks (section 1). A circle is the failure of the mesh as a whole (case 8), and one that nobody needs is none (case 9). What the call refuses ("What stays out") |
| Where `mesh` departs from a rule that stands | MAP-10: a member that only another member asked for is not in the result. FN-3, "What is not shared": two equal calls share their members |

**Main case: pricing and risk.** Members are prices or risk measures. An option asks for its underlying and a volatility, a
basket for its shares, a portfolio for its positions. Many members read the same few at the bottom. The depth is a few levels.
Market data ticks often, and who reads whom changes seldom.

**In one paragraph.** A mesh is a `map` whose members may read each other's results in the same cycle. The host gives each member
a rank and runs the due members from the lowest rank up. A member that asks for one that is absent, or that does not lie below it,
waits: the host makes or ranks the asked one, runs it, and walks the first one again from the piece that waited. So each member
runs its nodes once a cycle and sees one consistent set of values. The memory module of #3018 is enough as it is; the slab of R1b.1
needs one function more.

Marks: (run) is seen in a run of hgraph 0.9.41 or of the trial, (test) is a test in hgraph's `tests/cpp/test_mesh.cpp`,
(read) is from hgraph's source, (proposed) is neither built nor run.

## In HGL
The owner chose this form: the function takes the mesh's own results as an ordinary parameter, and `self` names it. "That is a better
explanation, and it seems reasonable with the only real constraint [that the] computation needs to have a "self" reference which is
reasonable and easy enough to support."

```hgl
module book

enum Kind { share, basket, option, carry, alias }

struct Terms {
    kind: Kind
    near: str
    far: str
    strike: f64
    legs: dict<str, f64>
}

fn payoff(spot: f64, vol: f64, strike: f64) -> f64 =>
    if spot > strike { (spot - strike) * vol } else { 0.0 }

# The price of one id. `others` are the prices of the other ids.
fn price(id: str, terms: Terms, spot: f64, others: dict<str, f64>) -> f64 {
    switch terms.kind {
        case .share: { return spot }
        case .alias: { return others[terms.near] }
        case .carry: { return others[terms.near] - others[terms.far] }
        case .option: { return payoff(others[terms.near], others[terms.far], terms.strike) }
        case .basket: {
            return reduce(add_, map(fn(key: str, weight: f64) => weight * others[key], terms.legs), 0.0)
        }
    }
}

# The value of each position.
fn book(terms: dict<str, Terms>, spots: dict<str, f64>, positions: dict<str, f64>) -> dict<str, f64> {
    let prices = mesh{keys: keys(positions), key: "id", self: "others"}(price, terms, spots)
    return map(mul_, prices, positions)
}
```

| Parameter of `price` | Where it comes from |
| --- | --- |
| `id` | The key of the member; `key` names the parameter, as in `map` (MAP-9) |
| `terms`, `spot` | The entry of that key in `terms` and in `spots`, split as in `map`. An option has none in `spots`: its `spot` has no value (MAP-8), and only the arm `.share` reads it |
| `others` | The results of the mesh itself; `self` names the parameter. No argument is given for it |

- **`others[k]` inside a member asks for member `k`:** it is made if it is absent, and the reader sees its result of this cycle.
- **`prices[k]` outside asks as well,** and `prices` then shows `k`. In `book` nobody does that, so `prices` has one entry for each key of `positions`.

Checked with the compiler 2026.12.14, which knows no `mesh`: that name is its only error, and with a `map` in that line the program passes.

## 1. Shared members: the first requirement
The owner, 25 December: "There are always shared nodes in these computations and we want an efficient means of computing this info."

1. A shared member finishes at most once a cycle, however many read it and by however many paths, and only if it is new, an input of its
   own ticked, or something it reads ticked or lost its value.
2. Its readers read its one result where it lies. None has a copy.
3. While the edges stay as they are, no member pauses. The order alone gives rule 1.
4. It lives while somebody reads it or asks for it. A reader that leaves and one that comes in the same cycle do not rebuild it.

The random runs of section 5 assert rule 1 for each member in each cycle. In a cycle that changes edges, a member may also look again at
an edge that was set aside (section 3); in a million cycles one member ran for that reason alone.

### What identifies a member
**The mesh, the function and the value of the key. Nothing else**, so not who asks, and not the other arguments: they are the mesh's own and
the same for every member. What makes two results differ belongs in the key: the curve of a scenario has the key `{ccy, scenario}`.
A key that comes back after its member has stopped is a new member.

| Who needs the same result | hgraph | Here |
| --- | --- | --- |
| Two members of one mesh | One member | One member (run) |
| Two books: `mesh` called twice, equal but for `keys` | Two meshes, all of it computed twice (run, 0.9.37). Two calls that are equal in everything are one | **One mesh.** Each result shows its own keys (the owner; run) |
| Two functions: `prices` and `risks` both need a curve | Each has its own, or `curves` is a mesh before both, which must be told its keys beforehand: `curves[k]` makes nothing there (read) | `curves` is a mesh, and `curves[k]` in a member of either asks for `k` (the owner; run) |
| The graph around the mesh, and a `map` in it | It reads the result, and cannot ask | It asks by key, and gets the same member (the owner; run) |
| A step that is the same for every member | Computed once for each member: 6 times where 2 would do (run) | The graph around computes it and passes it in. It is read in place |

### Which keys a result shows
The owner: "The keys requested of the mesh are either provided or are requested, if they are requested they still show up at the level they
were requested."

| Asked for by | Where it shows |
| --- | --- |
| `keys` of the call, or without it the join of the split dictionaries (MAP-5) | In the result of that call |
| A read by key of the result, from outside: `curves["USD"]` in `map(price, terms, curves)` | In the result of the call that was read, while somebody reads it so |
| A member, through its `self` parameter: `others["a"]` | For the members only, not in the result: a total must not change when a basket gets another share |

- Asked for both inside and outside: it shows.
- The last reader outside leaves: the entry goes in that cycle, as any removal (run). One that leaves and one that comes in the same cycle
  change nothing (run). The member lives on if another member reads it.
- A key that is asked for while its member already lives enters with the value it has, and the member does not run for that (run).

### Two equal calls are one mesh
```hgl
let london = mesh{keys: london_ids, key: "id", self: "others"}(price, terms, spots)
let tokyo = mesh{keys: tokyo_ids, key: "id", self: "others"}(price, terms, spots)
```
The owner: one shared mesh, and no setting for it. The rule has to say:
- **What "equal" is.** What FN-3 asks of two calls that share a node, with `keys` and `join` left out, since these two only say which keys a
  call provides: the same function with the same other settings, and inputs that are the same endpoints. Equal values from two endpoints
  are not enough.
- **Where.** Within one graph. A mesh inside a member of a `map` is that member's own, and so is one in a branch of a temporal `if` or
  `switch`, or in a `capture`: a child shares no node with the graph around it (FN-3).
- **State.** A member goes on for whoever asks later. A book that joins sees the average that began with the first.
- **What a result shows** is what was provided to that call and asked of it, never what the other was asked for.
- **The keys of one may depend on the result of the other:** `tokyo_ids` worked out from `london`. The mesh is entered again for them, later in
  the same cycle (run). `london` does not change by that, so nothing waits for itself.

### Who reads a mesh by key
A member of a `map` or of a mesh that reads `curves[k]` asks for `k`. The mesh makes it in the same cycle, once for all who ask, and stops
it when nobody reads it any more. **A `map` can do this, and it needs no `self` and no host shared with the mesh.**
- **How.** The reader waits, as a member does (section 3). Its host goes on with its other members and then answers "waits" to the walk of the
  graph around. That runs the mesh's piece again, where only members run that are new or were not needed, and then the reader's piece, from what
  waited. The walk takes the first due piece, so it goes back by itself. No node runs twice.
- **Not as one host.** That was the first answer here, and it would refuse this plain program: `total` lies between two that ask `curves`, so the
  one host would wait for itself. As it is now, it runs (run, as the same shape in the trial):
  ```hgl
  let curves = mesh{keys: {,}, key: "id", self: "others"}(curve, quotes)
  let prices = map(price, terms, curves)          # reads curves[ccy]
  let total = reduce(add_, prices, 0.0)
  let risks = map(risk, terms, curves, total)     # reads curves[ccy] too
  ```
- **In the steady state nobody waits** (run): every member that is needed has finished before the readers begin.
- **What a `map` that reads no mesh pays: nothing.** Whether a template reads a mesh by key is known when it is assembled. Only then can its host
  answer "waits". This is by construction, and not measured.
- **A read in no `map` and no `mesh`** (proposed): it asks too (run). A graph's call composes its body where it stands (FN-3), and
  `let c = curves[ccy]` must mean the same around a `map` as inside its function. Where `ccy` does not depend on the mesh, it is as good as one
  more key provided, and nobody waits. In a branch of a temporal `if` or `switch`, or in a `capture`, that child asks as a member of a `map` does.
- **No circle can come of it alone.** A name is bound before it is used, so what a mesh takes from around never depends on its readers.
- **Which read asks** (proposed): `d[k]` in a graph, where `d` is the mesh's own result as wiring sees it, through parameters and `let`. Any other
  read finds what the dictionary shows, and an absent key gives nothing: behind a node or a service, in a dictionary chosen while the program
  runs (`if live { a } else { b }`), in one that a child graph returns, and in a node's body. To ask, write the read in the branch:
  `if live { a[k] } else { b[k] }`. A split argument asks for nothing either, also with `keys` given: MAP-8 says what the child sees.
- **Without `keys`** a mesh takes the keys of the dictionaries it is split over (the owner: as in HGraph). MAP-5 holds unchanged, and a `map` that
  becomes a `mesh` keeps its keys. For only the members that somebody asks for, write an empty set. `quotes` has 1,000 currencies, and the
  positions are in USD and EUR:
  ```hgl
  mesh{key: "id", self: "others"}(curve, quotes)               # 1,000 curves
  mesh{keys: {,}, key: "id", self: "others"}(curve, quotes)    # two
  ```
  **Who forgets the empty `keys` gets the right numbers by key, and more work.** The result as a whole then shows all 1,000, a member with
  state has begun earlier, and a failure or a circle in one of the 998 that nobody reads ends the run.
- **Over several dictionaries** the setting `join` of MAP-5 says which keys, as for `map`. `.inner` is the default. `.outer` is what hgraph does (read).
  In `book`, `terms` has every id and `spots` only the shares:
  ```hgl
  mesh{key: "id", self: "others"}(price, terms, spots)                  # the ids in both: the shares
  mesh{key: "id", self: "others", join: .outer}(price, terms, spots)    # the ids in either: the options too
  ```
  What a member sees where a dictionary has no entry for its id (MAP-8; run with a `map`):
  - **An option, which is not in `spots`:** `spot` has no value. Only the arm `.share` reads it, so the option has its price. Under `.inner`
    an option that somebody asks for by key sees the same: the join did not choose that key, so what MAP-8 says of `.inner` does not reach it.
    The rule text should say so.
  - **An id that is only in `spots`,** under `.outer`: `terms` has no value, so no arm is chosen. The result has the key, and no value for it
    (MAP-10). `join: .left` takes the keys of `terms` alone, and has no such member.
- **For the rule text:** MAP-3 wants a split argument even where `keys` is given. hgraph takes a function of the key alone (read). The architect
  proposes that a `mesh` with `keys` needs none. That goes to the owner with the rule text.

### The whole of a result comes after all who ask it
Who reads a result as a whole (a total, a loop, `keys(curves)`, a split argument, an output of the graph) sees all that it shows. So that reader
runs after all who ask that call by key (run). Each call has a closing piece of its own for this, placed at assembly. It gives the keys and
the delta. A member stops only after it, so that a removed entry still has its key.

**A whole reader before one who asks is a circle** (TIME-2):
```hgl
let prices = mesh{keys: members, key: "id", self: "others"}(price, terms, spots)
let index = reduce(add_, prices, 0.0)
return map(fn(key: str, amount: f64) => prices[key] * amount / index, positions)
```
It is an error before the program runs, never in a cycle: who reads what, and what depends on what, is all in the graph. `hgl check` can give it
where no value known only at the start decides the graph's shape, and otherwise the start does. No such code is in the catalogue. Proposed:
```text
`index` needs the whole of `prices`, and a reader that waits for `index` asks `prices` for keys
    let index = reduce(add_, prices, 0.0)                   reads `prices` as a whole: after all who ask it
    map(fn(key: str, amount: f64) => prices[key] * amount / index    asks for `key`, and needs `index`
help: give each reader a call of its own. Equal calls are one mesh, so nothing is computed twice
```
The remedy, which then runs (run, as the same shape in the trial):
```hgl
let listed = mesh{keys: members, key: "id", self: "others"}(price, terms, spots)
let prices = mesh{keys: {,}, key: "id", self: "others"}(price, terms, spots)
let index = reduce(add_, listed, 0.0)
return map(fn(key: str, amount: f64) => prices[key] * amount / index, positions)
```
- **It is an error even where `keys` already has every key that is asked for.** That can surprise, since the same lines with a `map` for `mesh` are
  valid. But which keys `index` sees would hang on who asks. So the message names both reads and the remedy.
- One reader that does both, `curves[p.ccy] / reduce(add_, curves, 0.0)`, is the same circle.
- **It goes through meshes.** Members of `prices` read `curves[k]`. Then a reader that asks `prices` for a key can make a member that asks
  `curves`. So the whole of `curves` also comes after all who ask any call of `prices`, and the message names that way (proposed).

### A member whose result is another member's result
`case .alias: { return others[terms.near] }`. For a `map` the host is the resolver of such an entry (DESIGN.md 9 and 10). In a mesh the
selection is one, inside the member, and the host needs nothing new (run):
- The alias is a member like any other, with an edge to the one it names. So that one lies below it, and lives as long as it is named.
- A value of 16 B or less is copied into the alias's result. A larger one is read through, over any number of aliases, and never copied
  (both run).
- **When the alias moves,** a reader sees one tick with the value of the new member, or a loss where that has none, and nothing where neither
  had a value. The delta counts from what the alias showed before the cycle (CTRL-13, `references.md` 4.1).
- **What a reader held can still be read then.** Nothing is freed inside a cycle. And it is never the member that runs, which the slab's function
  refuses (section 3): what a member held lay below it before the cycle. That holds only if each alias on the way is read by what it named
  BEFORE the cycle. By what it names now, the way can end at the running member (section 5).

### What carries over from hgraph's interning
hgraph makes nodes one while wiring, by definition, inputs and scalar arguments. HGL says the same in FN-3, and that a child shares no node
with another child.
- **Inside a member:** all of it, once, in the template.
- **Between members: the key table is the interner.** Function and arguments are the same for all members, so the key is all that is left of
  "equal call". It is looked up when a selection gets a new key, and never in a steady tick.
- **Equal nodes in two members stay two.** To join them while running, a node's identity would be its inputs, and these move with every
  selection: a hash for each node at each start, and a node with state would split or merge at a move. Who wants a step shared makes it a
  member, and its arguments the key.

### Measured
100 quotes, 1,000 curves and surfaces of 10 quotes each, 100,000 prices that read one of each. "Smallest" is worked out from the edges
alone: the members that are new, or are reached by a tick. An evaluation is one walk of a member's graph, and one that ends in a pause
counts; an observer counts them in hgraph, in a run of its own. Both programs give the same total after every cycle.

| Event | Smallest | Trial: evaluations, pauses | hgraph 0.9.41: evaluations, pauses | Trial | hgraph |
| --- | --- | --- | --- | --- | --- |
| The first cycle | 101,132 | 102,175, 1,043 | 206,138, 105,006 | 50 to 62 ms | 4,500 ms |
| One quote ticks | 18,913 | 18,913, **0** | 18,913, **0** | 9 to 11 ms | 300 to 460 ms |
| All quotes tick | 101,132 | 101,132, **0** | 101,132, **0** | 68 to 77 ms | 2,000 ms |
| One strike ticks | 1 | 1, 0 | 1, 0 | 1 to 2 us | 570 us |
| A price moves to another curve | 1 | 1, 0 | 2, 1 | 2 us | 630 us |
| The last reader of a curve moves away, another moves in | 2 | 2, 0 | 3, 1 | 3 us | 760 us |
| The last reader leaves the book, another enters | 1 | 2, 1 | 12.6, 10.6: **the curve is built again** | 5 to 7 us | 2,200 us |
| A new price asks for a new curve | 2 | 3, 1 | 13.2, 11.2 | 8 to 14 us | 2,200 us |

- **In the steady state both make the smallest number of evaluations, and no pause.** The time is a cost for each member reached: 0.5 to
  0.8 us in the trial, 16 to 24 us in hgraph. For what the factor is worth, see the end of section 6.
- A new curve pauses once for each of its ten quotes in hgraph, and once in all here: the `map` inside goes on with its other members first.
- The times hold with curves of 256 bytes read in place as well as with one number for each curve.
- Steady ticks allocate nothing, but for buffers that grow at first.

## 2. Behaviour
In the traces a member is a number. Its value is its own number and the values it reads. `*` marks a tick.

| # | Case | Trace | hgraph 0.9.41 | Here |
| --- | --- | --- | --- | --- |
| 1 | Made on demand; paths meet again. Only 4 is asked for; it reads 2 and 3, and both read 1 | `1:10* 2:10* 3:10* 4:20*`, all in one cycle. 1 ticks: `1:11* 2:11* 3:11* 4:22*` | The same, each member once a cycle (run) | The same (run) |
| 2 | Paths of different length: 4 reads 1 and 3, 3 reads 2, 2 reads 1 | 1 ticks: `4:22*`, once, and never a mix of old and new | The same (run) | The same (run) |
| 3 | Nobody asks any more: 4 reads 3, 3 reads 2, 2 reads 1. Key 4 goes | All four stop in this cycle | The same (run; hgraph#2374) | The same (run) |
| 4 | A new edge, to a member that lay higher and ticks too: 5 reads 1, then 4 | `2:7* 3:7* 4:7* 5:7*` in the cycle of the change | The same (run) | The same (run) |
| 5 | One member reads 1 twice, and one of the two reads moves to 2. Then 1 goes from 10 to 11 | `3:16*`: the other read still holds 1 | **`3:15`**: member 1 is stopped, and the old value stays without an error (run; hgraph#2498) | Holds (run) |
| 6 | The only reader of 1 leaves in the cycle in which another arrives | 1 lives on, keeps its state and does not tick | 1 is built again: its state is lost, and it ticks (run, test; hgraph#2373) | Lives on (run), as MAP-7 has it for a key of `map` that is removed and restored |
| 7 | Two members swap direction in one cycle: 1 read 2, now 2 reads 1 | `1:10* 2:15*` | Error "dependency cycle". Mended on main (hgraph#2375, read) | No error (run) |
| 8 | A circle: 1 reads 2 and 2 reads 1 | An error in the cycle that closes it: a cycle passes only through a feedback, and no source text writes one (TIME-2) | The same (run, test) | The same (run). It is the failure of the mesh as a whole (proposed) |
| 9 | A circle that nobody needs by the end of the cycle: 2 begins to read 1, and 3, the only one that asked for 1, lets go | No error: 1 and 2 stop | An error (run) | No error (run; the rule: for the owner) |
| 10 | A failure in one member | Ends the run. With `capture` in the member's body it ends the part that `capture` holds (hgl_spec#645), and the readers see the result that `capture` gives | Ends the run (run). An error output for each member is listed as not supported (read) | (proposed) |
| 11 | A member stops and comes back two cycles later | A new member: `1:12* 2:12*`, no state from before | The same (run, test) | The same (run) |
| 12 | A pause inside a `map` inside a `switch` inside a member, while keys enter and leave that `map` | Each inner member starts, stops and counts once | (test, without the key changes) | The same (run, at random) |
| 13 | A mesh in a mesh | The inner host waits as an inner `map` does, and its other members go on | A name leads to the innermost mesh of that name (read) | (proposed) |
| 14 | A read by key from outside: `curves[k]` in a `map` | The member is made in this cycle, and the result shows `k` | Makes no member (read) | Makes it (the owner; run) |
| 15 | The keys of the result | Only 4 is asked for, and it makes 1, 2 and 3 | All four (run), as MAP-10 has it: an entry for each live child | Only 4 (the owner; section 1) |

Three rules cover the table:
1. **The value is that of the plain recursion.** In each cycle every member has the value that a recursive function would give,
   worked out from today's inputs and the member's own state before the cycle. How the host orders and pauses the members is never seen.
2. **A circle is an error exactly where that recursion would not end**, for a member that somebody asks for at the end of the
   cycle. So it does not depend on the order in which members ran, on what was read in the cycle before, or on a restart.
3. **A member lives while somebody needs it at the end of the cycle.** One that is left and asked for again in one cycle has not
   gone.

A member that is left in a cycle may still run in it, and this is not promised either way.

## 3. The engine
### What the host holds
The mesh is a host kind of its own. `map` and the others keep their code and pay nothing: a host whose members hold no selection
of a mesh never sees the answer "waits".

| By slot | |
| --- | --- |
| key index, generation, handle of the block | As in `map`. The result column is the slab itself (DESIGN.md 9): entry k is the result field of member k |
| `rank: i32` | Every edge that counts leads from a higher rank to a lower one |
| `needed: u32` | Who asks: each call that provides the key, and each reader that is itself needed. A member with 0 does not run, and stops at the end of the host's turn. Not enough on a circle (below) |
| `provided` and `asked`, for each call | Whether that call provides the key, by `keys` or by its join, and how many readers outside ask that call for it. Its result is a view of the slab that shows the slots with either. The closing piece compares that with what was shown before the cycle |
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

A selection `others[k]` looks up the slot and its rank. If the member exists, is needed and lies below, the value is read at once,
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
lies in its frame, never in a local** (section 5, fault 1).

**The first piece met after a pause is the one that waited.** All that a paused member has read lies below it and is done in this cycle, so
no earlier piece of it becomes due again. Only this one piece goes on. Those behind it begin as in any cycle: a `map` behind a selection
that waited has not run its passes 1 and 2 yet, nor, in a new member, started anything (section 5, fault 8).

### Who holds whom
A selection holds a weak designation: slot and generation. `needed` decides who lives, and the host alone changes it, between two walks.
When it falls to 0, what the member reads loses one, and so on down. Stops happen at the end of the host's turn, so case 6 falls out. Where
somebody outside reads the mesh, that is after its last reader and its last closing piece.
Inside a mesh the generation never decides: an edge counts, so what a living member reads is alive (no stale one in a million random
cycles). It is there for those who hold a member's result from outside.

### A circle
A member that closes a circle is held: it runs no further in this cycle. Its readers look again, find that out, and are held as well, so
nothing above a circle runs on an old price. The others go on. At the end, a circle that somebody needs is the error, and one that nobody
needs stops. A reader outside is held only by what it has asked for in this cycle: it may be about to leave. **The count cannot tell the
two apart:** members on a circle count each other. So, only in a cycle in which a member was held, the host looks up from it for one that
`keys` asks for.

### Start, stop, checkpoint
- The start of a mesh is case 1 with all keys at once: no special path. A member makes what it reads as it runs.
- A stop runs the member's hooks in the host's epilogue. Its slot is used again from the next cycle, under a new generation.
- **A member can stop while it is paused:** it loses its last reader, or is held and not needed, while a host inside it is between its
  pass 2 and its epilogue. Each inner member then stops exactly once, also one that has started and never run (run).
- At the end of a cycle nothing waits, nothing is set aside and nothing is held. A checkpoint therefore holds the members and the
  key of each selection. Edges, `needed` and ranks are built again from these (proposed). Rule 2 makes that safe: no outcome
  depends on a rank.

### Memory
The table of the host holds a handle to each member's block. While a member runs, its handle is taken out: the member is exclusive, and all
others are shared, for the running one to read. So a result of any size is read where it lies, a curve like a number, and neither value nor
stamp is copied. (The first trial had a column of its own and copied into it.) With #3018, where each frame is an allocation of its own,
this is safe Rust. **The slab of R1b.1 lays frames into chunks. There it takes one function of the unsafe core**, "two frames at once" in
`dynamic-children.md` 5: this slot to write, all others to read, and the same slot refused. A host inside the member hands the view of the
others on to its own walk. A member never touches the host: it appends
asks to a list, and the host applies them after the walk. Generated code sees an `In<T>` and does not learn where it leads (section 4, row 3).

### What stays out
- **A member does not read which members exist.** The graph around can pass in the set that it gives as `keys`.
  hgraph gives a new key to a member that has already run one cycle later (hgraph#2334), which is a feedback that TIME-2 does not allow.
- **The call of `mesh` refuses `keys(others)` and a whole read of `others`** (proposed). `price` alone cannot show that: there `others` is an
  ordinary `dict<str, f64>`.
- A selection stands in a graph, never inside a node's body, so no body waits.

## 4. What versions 1 to 4 must not do
The twelve rows of comment 173307 on #3022 stand after the trial. The trial broke row 9 itself (fault 1).

## 5. The trial
About 600 lines of Rust by hand, on the memory module of #3018 unchanged. Not for the repository. A member is
`switch(kind) { share | sum = map + reduce | option | one whose key follows a price | deal on two curves }` and a node with state, or a curve,
the second function of the same host. Two sets of keys ask. The fifth row of the table adds
`others[k] + reduce(map(...))`. The sixth adds a curve whose result is another curve, 256 bytes read through. In the last one readers
outside ask a mesh by key: two `map`s and the graph around, over several calls of it. One call is read as a whole and gives the keys of the next; two
hosts ask one call, and the key of the second comes from the result of the first; the whole of that call then goes into the last `map`.

It is compared after every cycle with a model of about 60 lines that works everything out by recursion: values, ticks, losses,
which members live, how often each node ran, and that nobody publishes twice. No difference is left in the final version:

| Random run | Cycles | What was in them |
| --- | --- | --- |
| Edges reversed all the time, 4 to 15 members | 146,000 | 37,000 with a reversal, 124,000 pauses, 770 circles |
| Edges in any direction, keys that follow a price, curves that read prices | 900,000 | 60,000 circles, all found and none too many |
| Downward edges, up to 60 ids | 138,000 | Kinds flip, sources lose their value, two books ask |
| A book of 1,000 and of 4,000 ids | 1,300 | Up to 2,452 members; baskets, positions, desks, kinds and keys change |
| The first three again, with a member that selects one price and then runs its inner `map` | 16,600,000 | 6.0 million walks that went on after a pause: 1.15 million at that selection, 0.83 million in the `map` behind it; 910,000 circles |
| Aliases that are turned round, 3 to 10 curves in chains, prices that read two | 4,750,000 | 5.2 million pauses; in 1.08 million reads after a move, what the reader held was still there, 0.41 million of them over more than one alias |
| Readers outside, 4 to 27 ids, edges downward and in any direction | 2,900,000 | 15.5 million reads by key; 904,000 times a host of readers waited; 622,000 members made for keys that came late; 2.8 million keys that a read brought into a result, 1.8 million that went; 240,000 circles |

The first version, which copied each result into its readers, ran 3.7 million cycles of the same kinds without curves, books up to 4,000 ids
among them. Ten faults were planted on purpose in this version. Eight are caught. Two change nothing: a reader that is woken twice, and
one that ignores the generation (section 3). Seven more were planted for the fifth row, and all are caught: it asserts that the first piece
met after a pause is the one that waited, and that each inner member stops once. 241,000 members stopped there while paused, and 296,000
inner members without ever having run. Eight more for the row with aliases, all caught. One of them reads what was held by what an alias on the
way names now: it ended at the member that was running. Twelve more for the last row, all caught. Not done: a mesh as the outside reader of another
mesh (a `map` and the graph around were run), a run under Miri (not installed here), a failure inside a member, a mesh in
a mesh, a checkpoint, a delta read through an alias that moved (only values, ticks and losses).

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
7. **The count let a circle live on.** 2 reads 1 twice, 1 begins to read 2, and the only one that asked for them lets go. Nobody needs the
   two, but each counts the other, so the run ended with an error that rule 2 of section 2 forbids. The first version of the trial and of
   this page had it. Reading one curve twice, as a deal does, made it common enough to be found, after 10,000 to 18,000 random runs of up to 60
   cycles.
8. **A selection in front of an inner `map`,** the architect's shape, which no member had. Read against it, the code was wrong twice: that the
   `map` had never run was kept in a local, so after the pause it started no member; and "goes on" would have reached a `map` that had not
   begun. Both were then planted and are caught.

## 6. Cost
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
  is the whole mesh on every tick. This is hgraph#2656.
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

The trial's figures here are from its first version. The version that reads in place gives the same within the noise.

**Read these with care.** The trial is code by hand for one program, with no error paths, no traces and plain numbers; hgraph is a
general engine. The factor between the two is an upper bound, and the shape of the curves is the result. The host was busy (load
70 to 100 on 128 threads), and single times moved by up to a factor of two. The values at N = 100,000 in hgraph come from one run,
the trial's are the middle of three.

## 7. A slice for it, when it comes
After R1b.2 and 4e. The host by itself (order, asks, `needed`, circles) with the model beside it, then the pause through each nested host,
then readers outside and closing pieces, then `capture`, then checkpoints. Tests: sections 1 and 2, the eight faults of section 5, and the
random runs. These shapes must be among them:
- a member with a selection in front of an inner `map`: the first piece met after a pause is the one that waited;
- a member that stops while it is paused, by its last reader and by a circle: each inner member stops exactly once, also one that has started
  and never run;
- an alias that moves, small and large, and one behind it that moves in the same cycle: the delta counts from what was shown before, and the
  member that was named begins to read the alias in that very cycle;
- a key that enters and leaves a result, by `keys` and by a read, while its member lives for another reader: the member does not run;
- two equal calls, one that joins later, two where the keys of one depend on the other, and two that differ in `join` alone;
- each `join` over two dictionaries, with a key that leaves one of them: under `.outer` the member lives on and loses that input, under `.inner`
  its entry goes, and it lives on only if somebody asks for it;
- a reader outside that waits, twice in a row too; two hosts that ask one call, with a value of the first going into the second; one that
  leaves a circle in the cycle that closes it; the whole of a result after its last reader by key; the error where that cannot be, also by way
  of a second mesh;
- a reader several levels below the graph of the mesh, and one that asks two meshes at different levels (not run in the trial). Expected: a walk
  that gets "waits" goes on while a mesh of its own graph has an ask, and otherwise answers "waits" itself.

Budgets: a tick that reaches 3 members costs the same at 1,000 and at 100,000 members but for the cache; the start costs per member no more
than a `map`'s start and one more walk for each pause; `map` alone is not slower by any measurable amount.
