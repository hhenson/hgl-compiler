# `mesh`: members that read each other

A study for hgl-compiler#3022, not a rule. `mesh` is not in version 1 (README.md, decision 21). This page says what it must do,
how it looks in HGL, how the engine does it, what a trial showed, and what it costs.

**Its purpose, in the owner's words** (25 December): "this is the objective of [the] code to share the computation dynamically and cache the
results".

| Standing | What |
| --- | --- |
| Decided by the owner, 25 and 27 December, on the issue | The spelling, and that a mesh takes no input, only the function ("In HGL"). Which keys a result shows, that equal calls are one mesh, that a result is a `mesh<K, V>`, which is a `dict<K, V>`, and who can extend it (section 1). That what is asked from outside is there in the same cycle, with the exception to TIME-2 that this needs (section 1). Circles and errors (section 2). **Where nothing else is said, a `mesh` behaves as a `map`** |
| Proposed, in no rule yet | What is reported when a whole reader stands before one who asks (section 1). The draft of the rule text is on the issue |
| Where `mesh` departs from a rule that stands | MAP-7: a member can have run in the cycle in which its last reader lets go. MAP-9: the key goes to the first parameter, whatever its name. MAP-10: a member that only another member asked for is not in the result. FN-3, "What is not shared": two equal calls share their members. TIME-10: a missing key asks, where it would give the empty designation. TIME-2, items 2 to 4: a mesh, and each host whose child returns one, can be entered again after a node of a higher rank has run (section 1). MAP-1 to MAP-6 and MAP-8 are about inputs, and a mesh has none |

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
**A mesh takes a function, and nothing else** (the owner, 27 December). `mesh{keys: wanted}(price)` has a member for each key of `wanted`, and
`mesh(price)` for each key that somebody asks for. The function has two parameters, by position: the key, and the other members as an ordinary
`mesh<K, V>`. One that asks for nobody can leave out the second.

A member gets its own data by its key. The owner: "A mesh is largely driven by its keys, does it really benefit from inputs?" and "These could be
obtained through subscription or reference services."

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

subscribe terms_of(id: str) -> Terms
subscribe spot_of(id: str) -> f64

# A `const fn`, so it waits for all three.
const fn payoff(spot: f64, vol: f64, strike: f64) -> f64 =>
    if spot > strike { (spot - strike) * vol } else { 0.0 }

# The price of one id. `others` are the prices of the other ids.
fn price(id: str, others: mesh<str, f64>) -> f64 {
    let terms = terms_of(id)
    switch terms.kind {
        case .share: { return spot_of(id) }
        case .alias: { return others[terms.near] }
        case .carry: { return others[terms.near] - others[terms.far] }
        case .option: { return payoff(others[terms.near], others[terms.far], terms.strike) }
        case .basket: {
            return reduce(add_, map(fn(key: str, weight: f64) => weight * others[key], terms.legs), 0.0)
        }
    }
}

# The value of each position.
fn book(positions: dict<str, f64>) -> dict<str, f64> {
    let prices = mesh{keys: keys(positions)}(price)
    return map(mul_, prices, positions)
}
```

| In `price` | Where it comes from |
| --- | --- |
| `id` | The key of the member |
| `others` | The results of the mesh itself. Declared as `dict<str, f64>` it works too |
| `terms_of(id)`, `spot_of(id)` | Services. A member is a client: it joins when it starts and leaves when it stops (SVC-9). Only the arm `.share` joins `spot_of`. What all members share comes from a `feed` |

- **`others[k]` inside a member asks for member `k`:** it is made if it is absent, and the reader sees its result of this cycle.
- **`prices` has one entry for each key of `positions`,** and none for what only a member asked for (section 1).
- **What a subscription costs.** A tick reaches the member in its cycle (SVC-22). A key that another client holds already is joined at once, and
  gives the value it has, if it has one (SVC-37). A new key reaches the adaptor one cycle later where the adaptor works its output out from its keys
  (SVC-23), and the value comes when the adaptor publishes it. So a new chain whose links come from subscribed terms takes at least one cycle for
  each level.
- **What shows until then.** A price that needs all its parts has no value: `.alias`, `.carry`, `.option`. With `payoff` as a graph, a plain `fn`, an
  option below its strike would show 0.0 before it has a volatility, since only the other branch reads that (run). The basket above does not wait:
  `reduce` takes the parts that are there (RED-2), so a new one shows 0.0 and then sums of some legs. One that waits for all has a node in place of `reduce`
  (run on the hgraph target, with a dictionary for `others`):
  ```hgl
  fn whole_sum(parts: dict<str, f64>, legs: dict<str, f64>) -> f64 {
      when modified(parts) || modified(legs) {
          var total = 0.0
          for key, value in parts { total += value }
          if len(parts) == len(legs) { return total }
      }
  }
  ```

**What comes from around the mesh comes in by a lambda:** a constant, a live value, or an entry of a dictionary by the member's key. That is also
the form for small graphs and tests, since all data is then there in the first cycle:
```hgl
# fn price{rate: f64 = 0.01}(id: str, others: mesh<str, f64>, spot: f64, shift: f64) -> f64
mesh{keys: wanted}(fn(id: str, others: mesh<str, f64>) => price{rate: 0.05}(id, others, spots[id], shift))
```
- `spots[id]` ticks its own member alone, and has no value where the key is absent (TIME-10). By this read a member of a `map` runs as often as with
  a split argument (run by the operator).
- `mesh(price{rate: 0.05})` is refused, as for `map`: only a service is given with its options (SVC-3a).
- **Two lambdas with the same text are two functions (FN-24), and so give two meshes.** Section 1, "Two equal calls are one mesh", has the way to
  share one.

Checked with the compiler 2026.12.14, which knows no `mesh`: with `dict` for the type, that name at the call is the only error, and with a `map`
over one split argument for the call these forms pass.

### A mesh behind a service
Keys go in, a dictionary comes out, and equal keys are shared: that is what the adaptor of a `subscribe` does. **A mesh can serve one
directly, with one line and no new rule,** since an adaptor assigns a `dict<K, V>` (SVC-9) and a mesh result is one:
```hgl
export subscribe price_of(id: str) -> f64

adaptor pricer serves price_of {
    price_of = mesh{keys: price_of.keys}(price)
}
```
| | A read of `mesh(price)` by key | A call of `price_of(id)` |
| --- | --- | --- |
| Who shares the members | All who read it in one graph | Every client in the run, at any depth |
| A key that nobody holds | The member starts in the same cycle | It starts one cycle later: the output depends on the keys, so these come through a feedback (SVC-23) |
| A key that another client holds | Joined in the same cycle | Joined in the same cycle (SVC-37) |
| A key whose member lives only for another member | Joined in the same cycle; the member does not run for that | Joined one cycle later; the member does not run for that |
| The first price | On joining, if the member has a price then. Otherwise when it gets its first, for each who waits | The same. With services behind it that work from their keys too: asked for at T, the key is at `pricer` at T+1, the terms at T+2, and the quote of a share at T+3 at the earliest. Who joins at T+1 waits as long |
| Another process | No | The interface stays, and the `bind` there names an adaptor that sends the keys across and brings the prices back. The mesh does not change |

- **Members ask through `others`, never through the service:** an adaptor that calls a `subscribe` that it serves fails admission (SVC-39, item 4).
  So this is what a mesh adds to a `subscribe`: its keys may depend on each other, within one cycle.
- The adaptor for another process is not written: the network protocol is #3527, and the engine's `subscribe` is step 6a (PLAN.md).
- Not run: no `mesh` exists to run it.

## 1. Shared members: the first requirement
The owner, 25 December: "There are always shared nodes in these computations and we want an efficient means of computing this info."

1. A shared member finishes at most once a cycle, however many read it and by however many paths, and only if it is new, an input of its
   own ticked, or something it reads ticked or lost its value.
2. Its readers read its one result where it lies. None has a copy.
3. While the edges stay as they are, no member pauses. The order alone gives rule 1.
4. It lives while somebody reads it or asks for it. A reader that leaves and one that comes in the same cycle do not rebuild it.

The random runs of section 5 assert rule 1 for each member in each cycle. In a cycle that changes edges, a member may also look again at
an edge that was set aside (section 3); in 2.4 million cycles 12 members ran for that reason alone.

### What identifies a member
**The mesh, the function and the value of the key. Nothing else**, so not who asks. What the function takes from around is the same for every
member. What makes two results differ belongs in the key: the curve of a scenario has the key `{ccy, scenario}`.
A key that comes back after its member has stopped is a new member.

| Who needs the same result | hgraph | Here |
| --- | --- | --- |
| Two members of one mesh | One member | One member (run) |
| Two books: `mesh` called twice, equal but for `keys` | Two meshes, all of it computed twice (run, 0.9.37). Two calls that are equal in everything are one | **One mesh.** Each result shows its own keys (the owner; run) |
| Two functions: `prices` and `risks` both need a curve | Each has its own, or `curves` is a mesh before both, which must be told its keys beforehand: `curves[k]` makes nothing there (read) | `curves` is a mesh called without `keys`, and `curves[k]` in a member of either asks for `k` (the owner; run) |
| The graph around the mesh, and a `map` in it | It reads the result, and cannot ask | It asks such a mesh by key, and gets the same member (the owner; run) |
| A step that is the same for every member | Computed once for each member: 6 times where 2 would do (run) | The graph around computes it and passes it in, or a `feed` has it. It is read in place |

### Which keys a result shows
The owner: "The keys requested of the mesh are either provided or are requested, if they are requested they still show up at the level they
were requested."

| Asked for by | Where it shows |
| --- | --- |
| `keys` of the call | In the result of that call, which has these keys and no others |
| A read by key from outside, of a mesh called without `keys`: `curves["USD"]` in `map(price, terms, curves)` | In the result of the call that was read, while somebody reads it so |
| A member, through its second parameter: `others["a"]` | For the members only, not in the result: a total must not change when a basket gets another share |

- **A call is one or the other, and its text says which.** Only one without `keys`, or with the literal `keys: {,}`, which means the same, can be
  extended from outside. Where `keys` is given, a read by key is that of any dictionary: a missing key gives nothing (TIME-10). A set that happens
  to be empty is a set that is given.
- **Who forgets `keys` gets an empty result, and no error,** where nobody asks by key: `reduce(add_, mesh(price), 0.0)` is 0.0.
- Asked for both inside and outside: it shows.
- The last reader outside leaves: the entry goes in that cycle, as any removal (run). One that leaves and one that comes in the same cycle
  change nothing (run). The member lives on if another member reads it.
- A key that is asked for while its member already lives enters with the value it has, and the member does not run for that (run).

### What a result is
The owner: "it would be a mesh dictionary, i.e. a mesh result that can be extended using the dictionary call (and only when called with the empty
set)", and "mesh<K,V> is dict<K,V> (i.e. it is subclass of dict)".

- **`mesh<K, V>` goes wherever a `dict<K, V>` goes,** with no conversion, and stays a mesh there: through a binding, a parameter, also one of
  `dict<K, V>`, the result of a graph, and a temporal `if` or `switch`. A node that hands it on as a `ref`, a field of a struct, a list or a
  service gives a plain dictionary, which no place declared `mesh<K, V>` takes.
- **All of it happens in one cycle.** The owner, 27 December, on what is asked from outside: "Same cycle calculations". So a mesh is entered again
  for a key that a reader asks for, and for `keys` that are worked out from the result of an equal call.
- **A mesh that a child returns** is asked in that child: `books["eu"]["VOD"]` for a member of a `map`, and the same for a branch of a temporal `if`
  or `switch`, or a `capture`, at any depth. Each host on the way is then entered again (not run). What it settled when it was first entered
  stays for that cycle: its keys, or its branch, and which mesh each entry is. So in `books["eu"][k]`, `k` may be worked out from `keys(books)`.
- **This is an exception to TIME-2, items 2 to 4,** and to `dynamic-children.md` 0, by which a child runs whole at the rank of its host, before every
  node of a higher rank. It holds for each mesh that is entered again, and for each host whose child returns one. Each node inside still runs at
  most once a cycle, and nothing that ran before depends on what comes later, since what leaves the mesh has an order:
  - **The whole of a call without `keys`** comes after all who ask that call by key ("The whole of a result" below). Of `books`: what is in such
    meshes, but not `keys(books)`. A call with `keys` is complete when its members have run, so `tokyo_ids` may be worked out from `london`.
  - **What members send or publish** comes after the last ask of any call of the mesh, and after its last `keys` (not run). So `spot_of.keys` is
    gathered then, and not only after the hosts that hold clients (`services.md`, "Order").
  - **`.error` of a `capture` around the mesh** comes then too (not run).
- **What closes a circle:** an ask that depends on the whole of the call that it asks, and an ask or late `keys` that depend on what the members send,
  or on that `.error`. It is refused before the program runs; one through a service where SVC-39 judges cycles, with the adaptors bound.
- **So a read asks the mesh that is chosen while the program runs.** With `a` and `b` called without `keys`:
  ```hgl
  let chosen = if live { a } else { b }
  return chosen["EUR"]
  ```
  When `live` flips, the reader lets go of the key in one and asks the other in the same cycle. If the member there has a value, the reader sees
  one tick with it (CTRL-13; run). If not, the reader has no value until that member gets one.
- **Only a read in a graph asks.** A node's body, a `when`, reads what the dictionary holds in that cycle.

### Two equal calls are one mesh
```hgl
let london = mesh{keys: london_ids}(price)
let tokyo = mesh{keys: tokyo_ids}(price)
```
The owner: one shared mesh, and no setting for it. The rule has to say:
- **What "equal" is.** The same function, with the same captures (FN-3). `keys` is left out, since it only says which keys a call provides. A
  captured live value must be the same endpoint: equal values from two are not enough.
- **With a lambda, write it once.** Written out in both calls it is two functions (FN-24, proposed), so two meshes, and every shared price is
  computed twice. In a helper that both books call, it is one, with the same captures:
  ```hgl
  fn prices_of(ids: set<str>, shift: f64) -> mesh<str, f64> =>
      mesh{keys: ids}(fn(id: str, others: mesh<str, f64>) => bumped(id, others, shift))
  ```
  A call with `keys` and one without share it where a helper takes the function as a parameter, and calls `mesh{keys: ids}(f)` and `mesh(f)`.
- **Where.** Within one graph. A mesh inside a member of a `map` is that member's own, and so is one in a branch of a temporal `if` or
  `switch`, or in a `capture`: a child shares no node with the graph around it (FN-3). For one mesh in the whole run, put it behind a service
  ("In HGL").
- **State.** A member goes on for whoever asks later. A book that joins sees the average that began with the first.
- **What a result shows** is what was provided to that call or asked of it, never what the other was asked for.
- **The keys of one may depend on the result of the other:** `tokyo_ids` worked out from `london`. The mesh is entered again for them, later in
  the same cycle (run). `london` does not change by that, so nothing waits for itself.

### Who reads a mesh by key
A member of a `map` or of a mesh that reads `curves[k]`, where `curves` is called without `keys`, asks for `k`. The mesh makes it in the same
cycle, once for all who ask, and stops it when nobody reads it any more. **A `map` can do this, and it
shares no host with the mesh.** So can a read in no `map` and no `mesh` (run): `let c = curves[ccy]` means the same around a `map` as inside its
function.
- **How.** The reader waits, as a member does (section 3). Its host goes on with its other members and then answers "waits" to the walk of the graph
  around. That runs the mesh's piece again, where only members run that are new or were not needed, and then the reader's piece, from what waited.
  The walk takes the first due piece, so it goes back by itself. No node runs twice.
- **What one reader makes may go into the next.** `total` lies between two that ask `curves` (run, as the same shape in the trial):
  ```hgl
  let curves = mesh(curve)
  let prices = map(price, terms, curves)          # reads curves[ccy]
  let total = reduce(add_, prices, 0.0)
  let risks = map(risk, terms, curves, total)     # reads curves[ccy] too
  ```
- **In the steady state nobody waits** (run): every member that is needed has finished before the readers begin.
- **What a `map` that reads no mesh pays: nothing.** Wiring knows from which call each dictionary comes, so whether a template reads a mesh by key is
  known when it is assembled. Only then can its host answer "waits". This is by construction, and not measured.
- **No circle can come of it alone.** A name is bound before it is used, so what a mesh takes from around never depends on its readers.

### The whole of a result comes after all who ask it
Who reads a result as a whole (a total, a loop, `keys(curves)`, a split argument, an output of the graph) sees all that it shows.
- **With `keys` given** the result is complete when the mesh's piece has run. Nothing waits for its readers.
- **Without `keys`** the reader of the whole runs after all who ask that call by key (run). The call has a closing piece for this, placed at
  assembly. It gives the keys and the delta. A member stops only after it, so that a removed entry still has its key.

**So a whole reader before one who asks is a circle** (TIME-2):
```hgl
let curves = mesh(curve)
let level = reduce(add_, map(mid, curves), 0.0)
return map(price, terms, curves, level)            # reads curves[ccy], and needs `level`
```
It is an error before the program runs, never in a cycle: who reads what, and what depends on what, is all in the graph. Of a choice, `if live
{ a } else { b }`, both count as asked. `hgl check` can give it where no value known only at the start decides the graph's shape, and otherwise the
start does. No such code is in the catalogue. Proposed:
```text
`level` needs the whole of `curves`, and a reader that waits for `level` asks `curves` for keys
    let level = reduce(add_, map(mid, curves), 0.0)    reads `curves` as a whole: after all who ask it
    map(price, terms, curves, level)                   asks `curves` for keys, and needs `level`
help: take the whole from a call of the same function with its own `keys`. The two are one mesh, so nothing is computed twice
```
- **The same lines with `keys` given are valid,** since a read by key asks for nothing then. This is a weight in an index:
  ```hgl
  let prices = mesh{keys: members}(price)
  let index = reduce(add_, prices, 0.0)
  return map(fn(key: str, amount: f64) => prices[key] * amount / index, positions)
  ```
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
  BEFORE the cycle. By what it names now, the way can end at the running member (run, as a planted fault).

### What carries over from hgraph's interning
hgraph makes nodes one while wiring, by definition, inputs and scalar arguments. HGL says the same in FN-3, and that a child shares no node
with another child. So inside a member it all holds, once, in the template. **Between members the key table is the interner:** the function is
the same for all, so the key is all that is left of "equal call". It is looked up when a selection gets a new key, and never in a steady tick.
Equal nodes in two members stay two. Who wants a step shared makes it a member, and its arguments the key.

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
| 7 | Two members swap direction in one cycle: 1 read 2, now 2 reads 1 | `1:10* 2:15*` | Error "dependency cycle". Mended on main (hgraph#2375, read) | No error, whichever of the two starts (the owner; run) |
| 8 | A circle: 1 reads 2 and 2 reads 1 | An error in the cycle that closes it: a cycle passes only through a feedback, and no source text writes one (TIME-2) | The same (run, test) | The same (the owner; run). It is the failure of the mesh, not of one member |
| 9 | A circle that would be gone by the end of the cycle: 1 reads 2. Now 2 begins to read 1, and 3, the only one that asked for 1, lets go | An error in the cycle that closes it | The same (run) | The same (the owner; run). If a key held 1, and not 3, and that key leaves, neither 1 nor 2 runs: no circle, and both stop (run) |
| 10 | A member fails | An error that it returns lies under its key. A failure that nobody declared ends the run, or the part that a `capture` holds (below) | A failure ends the run (run). An error output for each member is listed as not supported (read) | As in a `map` (the owner). Run by the operator with a `map` in two levels |
| 11 | A member stops and comes back two cycles later | A new member: `1:12* 2:12*`, no state from before | The same (run, test) | The same (run) |
| 12 | A pause inside a `map` inside a `switch` inside a member, while keys enter and leave that `map` | Each inner member starts, stops and counts once | (test, without the key changes) | The same (run, at random) |
| 13 | A mesh in a mesh | The inner host waits and ends as an inner `map` does, and its other members go on | A name leads to the innermost mesh of that name (read) | As an inner `map` (the owner). Not run |
| 14 | A read by key from outside: `curves[k]` in a `map`, where `curves` is called without `keys` | The member is made in this cycle, and the result shows `k` | Makes no member (read) | Makes it (the owner; run) |
| 15 | The keys of the result | Only 4 is asked for, and it makes 1, 2 and 3 | All four (run), as MAP-10 has it: an entry for each live child | Only 4 (the owner; section 1) |

Three rules cover the table:
1. **The value is that of the plain recursion.** In each cycle every member has the value that a recursive function would give,
   worked out from today's inputs and the member's own state before the cycle. How the host orders and pauses the members is not seen in it.
   It can be seen in two ways: what members that do not read each other do beside their value has no order, as in a `map`
   (`dynamic-children.md` 0; for a `put`, CAP-6), and a member that is let go of may have run or not (below).
2. **A circle at any moment of a cycle is the failure of the mesh.** The owner: "The mesh may not ever represent a cycle in an evaluation cycle,
   and creating one during the cycle, even if it may go away by the end of the cycle is still a failure." It is judged on the reads of this
   cycle: a member that is asked for and has a tick runs first, so a read that it gives up is gone before the new one counts.
3. **A member that nobody needs any more goes away in that cycle,** as in a `map` (MAP-7). The owner: "When the mesh is no longer needed, it's graph
   goes away, and there is not result associated to it. How that works exactly is an implementation detail." So no last evaluation is promised.
   It can have run in that cycle before its last reader let go. That run is an ordinary one, and so is its failure. One that is left and
   asked for again in one cycle has not gone, and keeps its state.

**Where 2 and 3 meet:** a circle whose last reader lets go in the very cycle that closes it. Here it fails if its members are needed as the cycle
begins, by the keys of now and the reads of the cycle before. So case 9 fails. If it was their key that left `keys`, none of them runs, and nothing
fails. Where more moves in that cycle, the order of the engine can decide otherwise: 28 times in 6.2 million random cycles.

**The order also decides whether a member that is let go of had run before,** and so whether what it did in that run counts: an ordinary failure, a
`put` into `global_state`, a line of output. A later cycle can read what was put (CAP-6), so values can then differ with no failure at all. No
program may rely on either.

**All else was the same in any order in the trial,** whose members do nothing beside their value and their own state: the values, the members that
live on and their state, and the failure of a circle that is still needed at the end (run, with other valid ranks and any order within a rank,
section 5).

### A member that fails
The owner: "I would prefer we use result when we want error handling", and of `capture`: "that still has a place, just not the dedicated error
keys." So a mesh has no rule of its own for errors, and gives no dictionary of errors by key. A `map` does not either.

**An error that a member returns** is a `result<T, error>`:
```hgl
struct Terms {
    base: str
    total: i64
    lots: i64
}

# per_lot gives `err` where there are no lots, and sum_of the first `err` of the two
fn price(id: str, others: mesh<str, result<i64, error>>) -> result<i64, error> {
    let terms = terms_of(id)
    let own = per_lot(terms.total, terms.lots)
    return if terms.base == "" { own } else { sum_of(own, others[terms.base]) }
}
```
This is a part of a program, with terms of its own shape. With no lots, the id has `err` under its key. What is based on it has the same `err` if its
own lots are right, and its own `err` if not. The others go on. All recover when the lots are right again (run by the operator with a `map` in two
levels, and `total` as an argument beside the terms; the functions are on the issue, without the two calls of `map`).

**A failure that nobody declared,** here a division by zero, ends the run, or the part that a `capture` holds:
```hgl
fn plain(total: i64, lots: i64) -> i64 => total // lots

fn price(id: str) -> i64 {
    let terms = terms_of(id)
    return capture(plain, terms.total, terms.lots).value
}
```
The captured part ends and `.value` keeps what it held, so the readers of the member go on with the last good price. A new part starts when an input
ticks again (ERR-8).

**A `capture` around a mesh** is as one around a `map`: the failure of one member ends every member (ERR-8, item 6). Only this one takes a circle; one
inside a member does not, since which member closes a circle depends on the order. `capture` names a callable, and that one takes no options
there (ERR-7), so a mesh with `keys` stands in a function. `capture` has an option of its own: `capture{restart: false}` gives up after the first
failure (ERR-8, item 4).
```hgl
fn prices(wanted: set<str>) -> dict<str, f64> => mesh{keys: wanted}(price)

let held = capture(prices, wanted).value
```
A new part starts when something ticks that the part takes from around it: `wanted`, a captured value, a `feed`, and so also a quote that comes in as
an argument or a captured value (ERR-8, item 3). A quote that a member subscribes to does not start one: that client went with the part (item 1).
So for one bad price, capture in the member.

## 3. The engine
### What the host holds
The mesh is a host kind of its own. `map` and the others keep their code and pay nothing: a host whose members hold no selection
of a mesh never sees the answer "waits".

| By slot | |
| --- | --- |
| key index, generation, handle of the block | As in `map`. The result column is the slab itself (DESIGN.md 9): entry k is the result field of member k |
| `rank: i32` | Every edge that counts leads from a higher rank to a lower one |
| `needed: u32` | Who asks: each call that provides the key, each reader outside, and each reader in the mesh that is itself needed. A member with 0 does not run, and stops at the end of the host's turn |
| `provided` or `asked`, for each call | With `keys`: whether that call provides the key. Without: how many readers outside ask that call for it. Its result is a view of the slab that shows these slots. The closing piece of the second kind compares that with what was shown before the cycle |
| two list heads | The edges to its readers and to what it reads |

| By edge | |
| --- | --- |
| reader slot and place in it, target slot and generation | A weak designation: it keeps nothing alive |
| `asked_at` | The cycle in which it was last asked for |
| `aside: bool` | From an earlier cycle, and under question now (below) |
| four links | So an edge goes in constant time |

An edge belongs to one selection, not to a pair of members. That is what case 5 needs.

### Order
Due members wait in one bucket for each rank, and the host takes the lowest, within a rank by slot (`dynamic-children.md` 5; the trial takes the
last one marked). Every member below it that is needed is then done, so "is the one I ask for finished?" is one comparison of ranks. There is no
list of waiting members to keep and to wake.

A selection `others[k]` looks up the slot and its rank. If the member exists, is needed and lies below, the value is read at
once, with no pause. Otherwise the selection writes an ask, the walk answers "waits", and the host does what the ask says:

1. Absent: make it, at the reader's rank − 1. Ranks may be negative. There, but not needed until now: it comes back, with all that it reads, and
   what is due of these runs.
2. Not below the reader: if all that the asked one reads lies lower still, put it at the reader's rank − 1. This moves nothing
   else. If not, look for a path from the asked one down to the reader:
   - no path: raise the reader above it, and the reader's readers in turn;
   - a path with an edge from an earlier cycle: set that edge **aside**, of several the one nearest the reader. It orders nothing any
     more, and its reader looks again when it runs. It asks for the same key, and the edge is new, or for another, and it is gone. Then try again;
   - a path of edges all asked for in this cycle: a circle, and the mesh fails here.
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
that waited has not run its passes 1 and 2 yet, nor, in a new member, started anything (section 5, fault 6).

### Who holds whom
A selection holds a weak designation: slot and generation. `needed` decides who runs and who lives on, and the host alone changes it, between two
walks. When it falls to 0, what the member reads loses one, and so on down, at once: none of these runs any more. Stops happen at the end of the
host's turn, so case 6 falls out: who is asked for again before that comes back with its state. Where somebody outside asks the mesh, that end comes
after its last reader and its last closing piece.
Inside a mesh the generation never decides: an edge counts, so what a living member reads is alive (no stale one in a million random
cycles). It is there for those who hold a member's result from outside.

### A circle
The ask that closes one finds it, and the mesh fails at once: no further member runs. Edges from earlier cycles on the way have been questioned
before (2 above), so each edge on the path is one of this cycle, and case 7 passes. **Nothing is held back and nothing is looked up at the end of
the cycle.** Members on a circle count each other, so the count alone would let one live on. None does: the reader of an edge in question is due,
so it gives the read up or closes the circle before the cycle ends.

### Start, stop, checkpoint
- The start of a mesh is case 1 with all keys at once: no special path. A member makes what it reads as it runs.
- A stop runs the member's hooks in the host's epilogue. Its slot is used again from the next cycle, under a new generation.
- **A member can stop while it is paused:** it loses its last reader while a host inside it is between its pass 2 and its epilogue. Each inner
  member then stops exactly once, also one that has started and never run (run). If somebody asks for the paused member again in that cycle, it
  goes on from the piece that waited (run). It is not run to its end for nobody: that would also run what it asked for, and a failure there would
  end the run. Where a mesh fails under a `capture`, members stop while paused too, and the same must hold (not run).
- At the end of a cycle nothing waits and nothing is set aside. A checkpoint holds the members, the key of each selection, and **all that orders**
  (proposed, not built): the rank of each member (4 bytes), the slot numbers and the free list, which it has already (`engine-core.md` 7), and the
  order of the edges in each member's list of readers, which the search for a path follows. `needed` is counted again.
  Members that go in one cycle stop, and go on the free list, in slot order. Otherwise the free list would hang on the order of what a member
  reads, which is not saved (run by the architect).
- **So a run that starts again decides as the first would have,** also what "Where 2 and 3 meet" in section 2 leaves to the order. With ranks built
  anew it could fail where the first run did not, and then again at each try from the same checkpoint. The rule itself promises nothing about
  the order.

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
- **A whole read of `others` in a member is a circle:** it includes the member's own entry. `keys(others)` and `k in others` are refused, since the
  set depends on what this member asks.
- A selection stands in a graph, never inside a node's body, so no body waits.

## 4. What versions 1 to 4 must not do
The twelve rows of comment 173307 on #3022 stand after the trial. The trial broke row 9 itself (fault 1).

## 5. The trial
About 600 lines of Rust by hand, on the memory module of #3018 unchanged. Not for the repository. A member is
`switch(kind) { share | sum = map + reduce | option | one whose key follows a price | deal on two curves | one price + reduce(map(...)) }` and a node
with state, or a curve, the second function of the same host, whose result may be another curve, 256 bytes read through. All data comes in by the
member's key, as `spots[id]` does. Readers outside are two `map`s and the graph around, over several calls. One call is read as a whole and gives the
keys of the next; two hosts ask one call, and the key of the second comes from the result of the first; one reader flips between two calls, as `if
live { a } else { b }`.

It is compared after every cycle with a model of about 60 lines that works everything out by recursion: values, ticks, losses,
which members live, how often each node ran, and that nobody publishes twice. For circles the model has two bounds. One among the members
that are needed in the end must fail. And a failure needs a circle in today's reads, followed from all who lived at the start and from all who are
asked for from outside in this cycle, late ones too, through every member that they reach. So a new member that reads itself, and is still
needed at the end, must fail by the first, and may by the second. This is the run under the rules of 27 December. No difference is left:

| Random run | Cycles | What was in them |
| --- | --- | --- |
| Edges reversed all the time, 4 to 15 members | 571,000 | 152,000 with a reversal, 697,000 pauses, 3,500 circles |
| Edges in any direction, keys that follow a price, curves that read prices | 2,420,000 | 180,000 circles |
| Downward edges, up to 60 ids | 448,000 | Kinds flip, sources lose their value, two books ask; 182,000 pauses, 70,000 members stopped |
| A book of 1,000 and of 4,000 ids | 460 | Up to 2,451 members; baskets, positions, desks, kinds and keys change |
| Aliases that are turned round, 3 to 10 curves in chains, prices that read two | 3,170,000 | 3.5 million pauses; in 721,000 reads after a move, what the reader held was still there, 274,000 of them over more than one alias |
| Readers outside, 4 to 27 ids, edges downward and in any direction | 2,290,000 | 11.6 million reads by key; 713,000 times a host of readers waited; 472,000 members made for keys that came late; 2.3 million keys that a read brought into a result, 1.4 million that went; 240,000 circles |

68,000 members stopped while they waited, and 78,000 inner members without ever having run. A circle whose last reader let go in the same cycle
failed 414 times and did not 1,597 times in the first, second and fifth row.

**Does the order decide anything?** The first, second and fifth kind ran again, 300,000 random runs with 9.0 million cycles, each four times: as the
engine is, with other valid ranks for the same edges after every cycle, with any member of the lowest rank next, and with both. Each agrees with the
model in values, ticks, losses, members and state. Failures were compared by cycle: 124,000 runs end in one, and 13, 40 and 52 runs end
otherwise than as the engine is. In each of them the first difference is a circle whose last reader let go in that cycle. The other kinds
ran with other ranks too, against the model alone: no difference.

No member of the trial fails or does anything beside its value, but the order decides which of those that are let go of have run. In 20,000 runs of
the first kind, 0.7 million cycles, that differed in 1,137 cycles with other ranks and in 2,225 with any order within a rank. The
architect ran a case where an ordinary failure hangs on it, in a small model of the order alone.

Eleven faults were planted on purpose for these rules, and all are caught. Four are about a member that is set aside: what it reads still counts, it is
not brought back, its old result is read, and it forgets that it waited. The last of these showed only after some thousand random runs. Two are
about who counts: the ask of a member that has just lost its last reader, and a reader outside that takes an old result. Four are about circles:
an old read that counts without a look, one whose reader is not told, one that is read while in question, and a circle of new reads that is
not seen. In the last a chosen read keeps its key in the call that it left.

The version of 25 December ran 25 million cycles of the same kinds. Of its 37 planted faults 35 were caught, and two change nothing: a reader that
is woken twice, and one that ignores the generation (section 3).

Not done: a mesh as the outside reader of another mesh (a `map` and the graph around were run), a run under Miri (not installed here), a failure
inside a member, `capture` around a mesh, a mesh in a mesh, members that are clients of services, a checkpoint, a delta read through an alias that
moved (only values, ticks and losses).

**What broke.** These are the tests a real slice needs first:
1. A `switch` whose branch changed kept "the old value is lost" in a local. The new branch paused, and the loss was forgotten.
2. A member lost its last reader while its own asks were being applied. The member it asked for next was made, and nobody counted
   it, so it lived for ever. One run in 5,000 showed it.
3. A selection that was asked again and gave the same member made its reader run, though nothing had ticked.
4. The first rule for circles counted last cycle's edges as well. It called a swap in one cycle (case 7) an error. hgraph had
   just mended the same thing.
5. Raising the reader each time made the reversal of a chain quadratic: 69 ms at a depth of 4,000. Putting the asked one lower
   where nothing else moves makes it 1.7 ms, and 2.7 ms at 8,000. A shape that is still quadratic may exist.
6. **A selection in front of an inner `map`,** the architect's shape, which no member had. Read against it, the code was wrong twice: that the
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
- One pause for every four to ten members made. After a change of edges, a reader does not pause if the asked member exists,
  is still needed and lies below it. It pauses once if that member must be made, moved, or brought back after it was set aside.

The trial's figures here are from its first version. The version that reads in place, and the one under the rules of 27 December, give the same
within the noise.

**Read these with care.** The trial is code by hand for one program, with no error paths, no traces and plain numbers; hgraph is a
general engine. The factor between the two is an upper bound, and the shape of the curves is the result. The host was busy (load
70 to 100 on 128 threads), and single times moved by up to a factor of two. The values at N = 100,000 in hgraph come from one run,
the trial's are the middle of three.

## 7. A slice for it, when it comes
After R1b.2 and 4e. The host by itself (order, asks, `needed`, circles) with the model beside it, then the pause through each nested host,
then readers outside and closing pieces, then `capture`, then checkpoints. Tests: sections 1 and 2, the six faults of section 5, and the
random runs. These shapes must be among them:
- a member with a selection in front of an inner `map`: the first piece met after a pause is the one that waited;
- a member whose key leaves `keys` as it ticks: it does not run; one that another member asks for later in that cycle: it runs, with its state;
- a member that stops while it is paused, by its last reader and by a failure under a `capture`: each inner member stops exactly once, also one that
  has started and never run; one that is asked for again while it is paused: it goes on from there;
- a checkpoint in the cycle before a last reader lets go, once of a member that fails when it runs, once of a new circle: the run that starts
  again ends as the first does;
- an alias that moves, small and large, and one behind it that moves in the same cycle: the delta counts from what was shown before, and the
  member that was named begins to read the alias in that very cycle;
- a key that enters and leaves a result, by `keys` and by a read, while its member lives for another reader: the member does not run;
- two equal calls, one that joins later, two where the keys of one depend on the other, two that capture the same live value, and two
  lambdas with the same text, which are two meshes;
- a reader outside that waits, twice in a row too; two hosts that ask one call, with a value of the first going into the second; one that
  leaves a circle in the cycle that closes it, which fails; one that flips between two meshes; the whole of a result after its last reader by key;
  the error where that cannot be, also by way of a second mesh;
- a mesh as the adaptor of a `subscribe`, after 6a: a key that comes one cycle later, and one whose member already lives for another;
- a chain of new members that learn their links from a `subscribe`: one level in a cycle, and no value before;
- a late ask, and `keys` that come late, whose new member subscribes: where no output of the adaptor depends on its keys, the key is in the `keys` of
  that cycle, gathered once; where one does, in those of the next (SVC-23, item 3);
- a late ask whose new member fails under a `capture` around the mesh: who reads `.error` sees it in that cycle;
- a reader several levels below the graph of the mesh, one that asks two meshes at different levels, and one that asks a mesh inside a
  member of a `map` (not run in the trial). Expected: a walk
  that gets "waits" goes on while a mesh of its own graph has an ask, and otherwise answers "waits" itself.

Budgets: a tick that reaches 3 members costs the same at 1,000 and at 100,000 members but for the cache; the start costs per member no more
than a `map`'s start and one more walk for each pause; `map` alone is not slower by any measurable amount.
