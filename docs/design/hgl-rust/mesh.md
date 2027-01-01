# `mesh`: members that read each other

A study for hgl-compiler#3022, not a rule: the rules are the specification's MESH-1 to MESH-10. The engine has `mesh` wired
by hand, and the target does not write it yet (README.md, decision 21). This page says what it must do,
how it looks in HGL, how the engine does it, what a trial showed, and what it costs.

**Its purpose, in the owner's words** (25 December): "this is the objective of [the] code to share the computation dynamically and cache the
results".

| Standing | What |
| --- | --- |
| Decided by the owner, 25 and 27 December, on the issue | `mesh` is a kind of declaration of its own, beside `operator`, with implementations chosen by `requires` and by the key's actual type. It may have a default block, as a `dispatch` has, and the text for choosing is one for both (#3793). One asks by its name, as of a `subscribe`: "just use normal subscriptions". A `map` makes a collection. Members ask each other in one cycle, also those of two meshes; an ask from outside is answered in the next, or at once where the member lives. What is a circle, and that it is an error as a value, so that every mesh gives a `result<T, error>`. A failure is as in a `map`, and an error on purpose a `result` (section 2) |
| Open with the owner | Nothing of this page alone. Whether an abstract struct can be a key where a struct that inherits from it holds an `f64` is hgl_spec#665 |
| In the rules since | MESH-1 to MESH-10. Where they differ from this page, they hold. "What the rules need", at the end of "In HGL", is from before them |

**Main case: pricing and risk.** Members are prices or risk measures. An option asks for its underlying and a volatility, a
basket for its shares, a portfolio for its positions. Many members read the same few at the bottom. The depth is a few levels.
Market data ticks often, and who reads whom changes seldom.

**In one paragraph.** A mesh is a computation by key that one subscribes to. `price("VOD")` is a request for VOD, as of a `subscribe`: equal requests
share one member, the first waits a cycle, and the member ends when nobody asks any more (SVC-5, SVC-9, SVC-23, SVC-37). What a `subscribe` cannot do is
the other half: an implementation of `price` may ask for other prices, and for members of other
meshes, and these are computed in line, in the same cycle.

**How it runs.** The host gives each member a rank and runs the due members from the lowest rank up. A member that asks for one that is
absent, or that does not lie below it, waits: the host makes or ranks the asked one, runs it, and walks the first one again from the piece that waited. So each member
runs its nodes once a cycle and sees one consistent set of values. The memory module of #3018 is enough as it is; the slab of R1b.1
needs one function more.

Marks: (run) is seen in a run of hgraph 0.9.41 or of the trial, (test) is a test in hgraph's `tests/cpp/test_mesh.cpp`,
(read) is from hgraph's source, (proposed) is neither built nor run.

## In HGL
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

# A `const fn` waits for all that it takes.
const fn payoff(spot: f64, vol: f64, strike: f64) -> f64 =>
    if spot > strike { (spot - strike) * vol } else { 0.0 }

# These take a price as it is, so it can be an `err`. The first `err` that one reads is its own result (ERR-5).
const fn option(spot: result<f64, error>, vol: result<f64, error>, strike: f64) -> result<f64, error> =>
    ok(payoff(spot, vol, strike))
const fn spread(near: result<f64, error>, far: result<f64, error>) -> result<f64, error> => ok(near - far)
const fn scaled(price: result<f64, error>, by: f64) -> result<f64, error> => ok(price * by)
const fn summed(parts: dict<str, result<f64, error>>) -> result<f64, error> {
    var total = 0.0
    for key, value in parts { total += value }
    return ok(total)
}

# The price of an id.
mesh price(id: str) -> result<f64, error> {
    let terms = terms_of(id)
    switch terms.kind {
        case .share: { return ok(spot_of(id)) }
        case .alias: { return price(terms.near) }
        case .carry: { return spread(price(terms.near), price(terms.far)) }
        case .option: { return option(price(terms.near), price(terms.far), terms.strike) }
        case .basket: {
            return summed(map(fn(key: str, weight: f64) => scaled(price(key), weight), terms.legs))
        }
    }
}

# The value of each position.
fn book(positions: dict<str, f64>) -> dict<str, result<f64, error>> =>
    map(scaled, map(price, keys(positions)), positions)
```
**Why a `result`:** wrong terms can close a circle, and each price on it is then an `err`. So every mesh gives one (section 2, "A circle in the data").

- **A call of a mesh in an implementation of a mesh is in line,** whichever mesh it is. The body above is an implementation, as an `impl fn` is (below). The member is made if
  it is absent, and the reader sees its result of this cycle. That holds in all that stands in the implementation, a branch, a `map` or a `capture`, and in the graphs that it
  calls.
- **Anywhere else it is a request,** as of a `subscribe` (section 1). Which of the two a call is, is known when the graph is built.
- **`map(price, wanted)` makes a collection** (the owner), for a `wanted` of `set<str>`. It has an entry for each key of `wanted` and no other, from the cycle in which
  the key enters, and the entry has a value once the price is there (MAP-7, MAP-10). What only a member asked for is not in it: a total must not
  change when a basket gets another share. `map` takes no set today (`operator.no_candidate`, run).
- **`price` is given where a function is taken,** as a service is (SVC-3a): `map(price, wanted)`, or `map(fn(key: str, amount: f64) => scaled(price(key), amount), positions)`.
- **To hold keys that nobody reads yet,** `map(price, majors)` stands on a line of its own. A request sends its key, and a call that sends stays in the graph
  (hgl_spec#643; proposed for a mesh).

### Where the data comes from
A member gets its own data by its key, from services. The owner: "These could be obtained through subscription or reference services."
- **`terms_of(id)` and `spot_of(id)`:** a member is a client. It joins when it starts and leaves when it stops (SVC-9). Only the arm `.share` joins `spot_of`.
- **What all members share,** a rate that ticks or a shift, comes from a `feed`. A mesh takes nothing by capture, since it stands in no graph.
- **A constant is an option** (proposed), as an operator has it: `mesh price{rate: f64 = 0.01}(id: str) -> result<f64, error>`, asked as `price{rate: 0.05}("VOD")`.
- **A path** (the owner; the details are proposed): `price{path: "b"}("VOD")` is another set of members, as an instance of a service is (SVC-3). Nothing reports a
  path that is mistyped: no `bind` names it.
- **Each set of options, generic arguments and path is an instance, with members of its own** (proposed). Two values of an option are the same where they are
  identical (FN-3). In an implementation of the mesh:
  - A call to another instance is in line too.
  - A call without a path stays at its own path, as SVC-12 has it for a channel. One that leaves an option out asks for the default, so an implementation hands its own
    on by name: `price{rate: rate}(terms.near)`.
- **The instances of one mesh have a bound** (proposed), as those of a generic declaration have (GEN-13d). Options are fixed when the graph is built, so a program that passes
  the bound is refused there, at the call that passes it: `price{depth: depth + 1}(id)` in `price`, also by way of a helper graph or of another mesh. One that an
  ordinary `if` ends is allowed, as in FN-3's `nest`.
- **A test** binds adaptors to `terms_of` and `spot_of` (SVC-11). The mesh itself needs no `bind`.

**What a subscription costs.** A tick reaches the member in its cycle (SVC-22). A new key reaches an adaptor one cycle later where the adaptor works
its output out from its keys (SVC-23), and the value comes when the adaptor publishes it. So three things have a time of their own: the key reaches the mesh, the
member lives, and the member has a value. For a price that is asked for at T, without a member, and services whose output depends on their keys:

| `terms_of` and `spot_of` | The member | Its first value |
| --- | --- | --- |
| Cold: no other client holds these keys | T+1 | T+3 at the earliest for a share: the terms at T+2, the quote at T+3 (run) |
| Held by other clients, and valid | T+1 | T+1: the member samples the terms, and its arm the quote, in the cycle in which they join (SVC-37, item 3; run) |
| A new chain of aliases | The first at T+1, each next one when the terms before it are there | One cycle more for each level with cold terms. All in line at T+1 where terms and quote are held (both run) |

Run on the hgraph target, with a `subscribe` in place of the mesh and calls in one member for the chain. **A member that lives can still have no value.** Who asks for it
then gets nothing at once, and the value in the cycle in which the member gets it (run).

**What shows until then.** A price that needs all its parts has no value: `.alias`, `.carry`, `.option`. In the earlier direct graph call to
`payoff`, a spot of 90 and a strike of 100 gave 0.0 with volatility absent, since only the other branch read it (run). Changing only `payoff`
to a plain `fn` in the code above would make `const fn option` call a graph (`call.role`, FN-3). As written, the lifted `option` waits for
volatility (FN-11). The basket above does not wait:
`summed` gets the dictionary without the entries that have no value (TIME-1, FN-12), so a new one shows sums of some legs. One that waits for all has this node in
place of `summed`, with `keys(terms.legs)` for `wanted`:
```hgl
fn whole_sum(parts: dict<str, result<f64, error>>, wanted: set<str>) -> result<f64, error> {
    when modified(parts) || modified(wanted) {
        if len(parts) == len(wanted) { return summed(parts) }
    }
}
```
A `reduce` over a dictionary asks for a commutative function (RED-4). A sum of two results is none: of two `err` it gives the first.
`summed` gives the first that its loop meets, and a dictionary promises no order (CTRL-12). So which of several `err` a basket shows is not promised.

### Implementations, and the key's actual type
The body of a mesh is its **default block** (the owner). A simple mesh is one declaration with its block, as `price` is. An `impl fn` is for a special case. As with an operator
there can be several, in any module that imports the mesh (GEN-4b), with a `requires` or without:
```hgl
abstract struct Instrument { id: str }

struct Share : Instrument {}

struct Option : Instrument {
    on: Share
    strike: i64
}

subscribe vol_of(id: str) -> f64

# The block is the default: a `Share` takes it.
mesh worth(what: atomic<Instrument>) -> result<f64, error> {
    return ok(spot_of(what.id))
}

impl fn worth(what: atomic<Option>) -> result<f64, error> =>
    option(worth(what.on), ok(vol_of(what.on.id)), convert<f64>(what.strike))
```
`option` and `spot_of` are those of `book`. The strike is an `i64` since a key holds no `f64` (below), and a value that has a type is converted by `convert` alone
(EXPR-5).

An operator chooses by the types that the call is written with. A call with an `atomic<Instrument>` finds no `impl fn` for a struct that inherits from it today
(`operator.no_candidate`, run). A mesh needs five things more. But for the first, a `dispatch` needs the same, so their text is one (the owner):
1. **When.** The steps of GEN-5 run as the member is built, with the type that its key has: `atomic<Option>`. The key of a member never changes, so once is
   enough. The value behind a connection can change its type while the program runs: that is for `dispatch` (#3793).
2. **The type itself, then the nearest parent, then the block.** The type itself wins over a parent, as now (GEN-5l). Of two `impl fn` that take the key as a parent, the one
   whose parent inherits from the other's wins. Today that is `operator.ambiguous` (run with `atomic<Instrument>` and `atomic<Derivative>`). Two parents that have nothing to do with each
   other stay ambiguous. This is for every operator (proposed), as a part of R6 (GEN-5n, GEN-12): it decides only where R5 has left both, so only calls that are
   ambiguous today change. In R5 it could make a call ambiguous that is accepted now, where another argument decides.
3. **Without a block, every type must be covered** (the owner). Concrete structs are final (TYPE-3), so whoever builds an application knows each one that inherits from
   `Instrument`, in all its modules, a generic one with each set of arguments that the program uses. The build names each that no `impl fn` takes, as itself, as a
   parent or by a type parameter, also if nobody ever asks for it. So a struct that a module adds later breaks the application until it is covered. With a block nothing is
   missing, and a type that somebody forgot takes the block. Two equally good ones are refused at the build in either case.
   - Only a mesh that the program calls is judged for this (SVC-11, item 7), each instance by itself. So a library that leaves the implementations to an application can run its other
     tests. A struct that a named test declares must be covered in that test only (TST-1).
   - A type that the build could not know, say from another process, and that nothing covers is a failure that nobody declared. It names the mesh and the type. It comes as
     the member is made, so no `capture` inside holds it, and the run ends (proposed). Who wants an `err` under that key writes a block that returns one, and gives up
     the coverage.
4. **A narrower key.** An operator's candidate takes each parameter as the type that the operator gives it (GEN-6b), so `atomic<Option>` would be refused above. Where
   the key is declared as an abstract struct, an `impl fn` of a mesh takes it as a struct that inherits from that one, or as a type parameter whose `requires` does not hold of
   that one. All else is refused: `any`, a type with a `?`, a struct that does not inherit from `Instrument`. A generic parameter in the declaration is no way round: each type
   would be an instance of its own, and who holds an `atomic<Instrument>` would ask the instance of `Instrument`, and not that of the actual type.
5. **The declared type itself is the block's.** Beside a block, an `impl fn` for `atomic<Instrument>` is refused as a duplicate (the owner). Without one it is refused too: any
   module could switch off the coverage for all with it. A generic one with no `requires`, or with `T is Instrument`, would do the same, so point 4 refuses it.
   `T is Derivative` and `T in {Share, Option}` stay.

What points 4 and 5 refuse is refused where the `impl fn` is declared, also if nobody calls the mesh (GEN-6b, condition 1): its own text and the declaration of the mesh show it.
Only what hangs on the whole program waits for the build. Which forms of `requires` point 4 takes, and which calls point 3 counts, is for the rule text (#3793).

- **A `requires` sees the key's own type, and ranks nothing.** `impl fn worth<T>(what: atomic<T>) -> result<f64, error> requires T is Derivative` takes the key as the type it is, so it
  wins over every `impl fn` for a parent, also over a nearer one (GEN-5l; run by the architect with an operator). Two that differ only in their `requires` and
  both hold are ambiguous (run by the architect). So "all derivatives" is written `atomic<Derivative>`, and a `requires` is for what a type cannot say.
- **No `impl const fn`** (proposed): a value function can ask for nobody and join no service. A block or an `impl fn` calls one in a line. To allow it later breaks no program.
- **With a `str` for the key its type chooses nothing,** and so with every key that is no abstract struct. What VOD is stands in its terms, so the `switch` stays. To choose by
  type, who asks must know what they ask for. **Generic arguments and options still choose,** also by a `requires`: `mesh quote<T>(id: str) -> result<T, error>` can have one
  `impl fn` for `f64` and one for `i64` (run by the architect with an operator).
  - Without a block there is one implementation for each instance, so a library can leave it to an application. Two that hold for the same instance are refused.
  - Beside a block, an `impl fn` for some of the generic arguments or options alone is a special case, and wins over the block. One that restricts nothing is the block's, and is
    refused where it is declared (proposed by the architect).
- A key holds no `f64` (TYPE-1). Whether that is so for a struct behind an abstract one is hgl_spec#665.

### A mesh behind a service
An adaptor gives a mesh out as a `subscribe`, with one line and no rule of its own:
```hgl
export subscribe quotes(id: str) -> result<f64, error>

adaptor prices serves quotes {
    quotes = map(price, quotes.keys)
}
```
The table says when a reader reaches the member. A value is there only if the member has one by then ("What a subscription costs"):

| | `price(id)` | `quotes(id)` |
| --- | --- | --- |
| Who shares the members | Everybody in the run, at any depth | The same |
| A key that another `quotes` client holds | At once | At once (SVC-37) |
| A live member whose key is absent from `quotes.keys` | At once | One cycle later (SVC-23, SVC-37) |
| A key without a member | One cycle later | Two: the feedback of the service and that of the mesh (run, with a second `subscribe` in place of the mesh) |
| Another adaptor in its place, for a test or for another process | No | Yes, by a `bind`. The adaptor for another process is not written (#3527) |

If only a direct `price("VOD")` client holds VOD, the member lives and VOD is absent from `quotes.keys`. The first `quotes("VOD")`
waits one cycle (SVC-23, SVC-37).

An implementation of `price` asks by `price`, never by `quotes`: the adaptor calls `price`, so that would be a circle of calls (SVC-39, item 4).

### What the rules need
| Rule | What |
| --- | --- |
| LEX-10 | `mesh` as a contextual name where a top-level item begins, as `subscribe` is |
| GEN-4, GEN-4a | `mesh` as a declaration beside `operator`, with a block or without; an operator has none. An `impl fn` names an operator or a mesh |
| A new one, for `mesh` and `dispatch` | Points 2 to 5 of "Implementations": the order, what must be covered, the narrower key, and what is the block's. Codes for a type that is not covered, for an `impl fn` that would take the declared type itself, and for the failure in a run |
| GEN-5, GEN-5n, GEN-12 | The nearest parent, in R6. For a mesh the choice is made as the member is built |
| GEN-6b | Of a key declared as an abstract struct, an `impl fn` of a mesh takes a struct that inherits from it, or a type parameter whose `requires` does not hold of it. Nothing else, no `any` either. Any other key it takes as declared |
| GEN-13d | A bound on the instances that the options and paths of one mesh make, with a code of its own. Generic arguments have theirs |
| SVC-3, SVC-3a, SVC-3b | An instance by path, options and generic arguments. A call stands in composition only (`call.role`). A mesh is given where a function is taken |
| SVC-42 | The key is one atomic argument with no `?`, of a type that a set is written with |
| SVC-5, SVC-9, SVC-23, SVC-37 | They hold for a request to a mesh too. A call in line, from any mesh, is no request |
| SVC-11, item 7 | A service that an implementation of a mesh calls counts as called where that mesh is called, so admission asks for its `bind` |
| SVC-39, item 4 | Meshes that are joined ("Several meshes") count together as one adaptor that calls what all their implementations call. So an adaptor that serves `terms_of` and asks `price` is refused: the host would have no place, after `terms_of` and before who asks. Calls in line are the exception |
| ERR-2, ERR-4 | Every mesh gives a `result<T, error>` (section 2, "A circle in the data"). A code for a declaration that does not, an execution code for the `err`, and a warning for a mesh that neither asks a mesh in line nor is asked in line |
| TIME-2 | Members are child graphs of a host in the run's graph. A feedback lies under each request |
| FN-3 | A call of a mesh, in line or a request, is no call of a graph for `graph.recursive`: where a graph is declared, nobody knows which of the two it is. Instances without end are the bound's, and a circle is one of members, whose value is an `err` |
| MAP-1 to MAP-5, MAP-9 | `map` over a `set`: a child for each member, which gets it as its argument. The argument that is split may be a set. It gives the key set (MAP-5), as a split dictionary gives its keys: alone it is the key set, and beside others it takes part in the join. A given `keys` goes before it, as now. A mesh whose parameter is named `key` leaves no place for it, as with a service (SVC-3a, item 2) |

The programs of this page were checked with the compiler 2026.12.14, which knows no `mesh`: with a `subscribe` for the declaration, a plain `fn` for each block and each `impl fn`,
a dictionary for the set that `map` takes, and a count in place of `len`, which that build lacks, they pass. `per_lot` and `total_of` of section 2 are those of the
issue. No other helper differs from the page's.

## 1. Shared members: the first requirement
The owner, 25 December: "There are always shared nodes in these computations and we want an efficient means of computing this info."

1. A shared member finishes at most once a cycle, however many read it and by however many paths, and only if it is new, an input of its
   own ticked, or something it reads ticked or lost its value.
2. Its readers read its one result where it lies. None has a copy.
3. With steady edges outside circles, the order alone gives rule 1 and members do not pause. When a member on a circle is due,
   section 3 sets the edges inside the circle aside. Members can pause while checking them again, even if the same edges return.
4. It lives while somebody asks for it. A reader that leaves and one that comes in the same cycle do not rebuild it, where both reach the
   mesh in that cycle. A request does so one cycle later (below).

The random runs of section 5 assert rule 1 for each member in each cycle. In a cycle that changes edges, a member may also look again at
an edge that was set aside (section 3); in 2.4 million cycles 12 members ran for that reason alone.

### What identifies a member
**The instance of the mesh, and the value of the key. Nothing else**, so not who asks, nor where. What makes two results differ belongs in the
key: the curve of a scenario has the key `{ccy, scenario}`, and a price for each book `{book, id}`. A key that comes back after its member has stopped is a new member.

| Who needs the same result | hgraph | Here |
| --- | --- | --- |
| Two members of one mesh | One member | One member (run) |
| Two books, anywhere in the run | Two meshes, all of it computed twice, unless the calls are equal in everything (run, 0.9.37) | **One member.** Each book collects its own keys (the owner; run with two sets of keys) |
| Two functions: `price` and `risk` both need a curve | Each has its own, or `curves` is a mesh before both, which must be told its keys beforehand: `curves[k]` makes nothing there (read) | `mesh curve(ccy: str) -> result<f64, error>`, and a member of either asks `curve(ccy)`, in line |
| The graph around, and a `map` in it | It reads the result, and cannot ask | It asks, and gets the same member (the owner) |
| A step that is the same for every member | Computed once for each member: 6 times where 2 would do (run) | A `feed` has it, or a mesh of its own. It is read in place |

A member with state goes on for whoever asks later: a book that joins sees the average that began with the first.

### Asked from outside: as a `subscribe` request
The owner, 27 December: "outside we treat this the same as a subscribe request, in which case next cycle is fine if the node is not already
computed". Outside is every call that stands in no implementation of a mesh: in a graph, in a `map` there, in an adaptor.

- **What it is.** Who calls `price(k)` is a client that holds the key `k`. What the clients hold reaches the mesh through a feedback, in the next cycle, since every
  price depends on it (SVC-23, item 3).
- **What the reader sees** is what a client of a `subscribe` sees (SVC-37): a member that lives is read at once, whoever asked for it, with its value if it
  has one. For any other key there is no value until its member is there and has one.
- **The mesh runs once a cycle, before all who request,** and no reader outside waits.

In this table and the next each member has its value in the cycle in which it first runs, so what it reads is there already:

| In cycle T | The reader at T | In T+1 |
| --- | --- | --- |
| One asks for a key without a member | No value | The member is made and runs. The reader has the value |
| One asks for a key whose member lives, for another client or for a member | The value, in one tick | Nothing runs for that, and the reader has no second tick |
| Two swap their keys | Each has the other's value | Nothing is made or stopped |
| The last member that reads a key lets go of it, and one outside asks for it | No value: the member goes, since the request is still on its way | A new member is made, without the old state |
| The last client lets go of a key | | The member goes if no other member reads it |

**So a total can miss a price for one cycle.** The sum `summed(map(price, wanted))`, with USD at 1, EUR at 10 and GBP at 100 (run on the hgraph target with a `subscribe` in
place of the mesh, so with its feedback):

| In cycle T | Before | T | T+1 |
| --- | --- | --- | --- |
| GBP is added to `wanted` | 11 | 11 | 111 |
| GBP takes the place of USD | 11 | **10** | 110 |
| The same, summed by `whole_sum` | 11 | 11, without a tick | 110 |

- **Who must never show the 10 waits:** `whole_sum(map(price, wanted), wanted)`, with the node of "What shows until then". `summed` alone leaves a missing
  price out without a warning.
- **One timing for every form.** `map(fn(id: str) => scaled(price(id), 2.0), wanted)` asks and reads in one child, which without the feedback is a circle (SVC-39, item 6). So
  `map(price, wanted)` is not made faster either: the two would differ by a cycle.
- **Each step outside costs a cycle,** where a new key is worked out in a graph from the last one's result. Inside meshes no step does.
- **A key worked out from a price can ask for a new one in every cycle, without end,** and nothing reports it. The same is so with a `subscribe`
  (SVC-23, item 4).
- A change in what is held gives a cycle of its own, one smallest step later (core's CSVC-5).

### Several meshes
The owner, 27 December: two meshes may ask each other, in the same cycle.

- **`price` asks `curve(ccy)`:** a curve that is absent is made in this cycle, and the price has it in this cycle. `curve` may ask `price` back.
- **A circle can cross them,** and each member on it gives an `err`, a price like a curve (section 2).
- **Joined meshes share one order.** Two are joined where one asks the other in line, in whichever direction, and where both are joined to a third. So `price`, `risk` and
  `curve` are joined if `price` and `risk` ask `curve`, though neither asks the other. All that are joined have one host, with all their instances (section 3). The trial has
  this for two: its prices and curves are functions with results of different types, and each reads the other (section 5).
- **What it costs: an adaptor cannot stand between joined meshes.** Say one serves `vol_of`, which `price` needs, and asks for `curve`. It would have to run after the curves
  and before the prices, and these have one turn. Such a program is refused when the run is admitted (SVC-39, item 4). The way out is `vol_of` as a mesh of its own.
  One `curve` that many share joins all of them, so an adaptor that asks `price` and serves what `risk` needs is refused too. Between meshes that are not joined one may stand.

### A member whose result is another member's result
`case .alias: { return price(terms.near) }`. For a `map` the host is the resolver of such an entry (DESIGN.md 9 and 10). In a mesh the
selection is one, inside the member, and the host needs nothing new (run):
- The alias has an edge to the member it names. An edge outside a circle keeps the named member below the alias and alive while named.
  A and B can remain mutual aliases in a circle, with one rank and one `needed` count for the group (section 3).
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
the same for all, so the key is all that is left of "equal call". It is looked up when an ask gets a new key, and never in a steady tick.
Equal nodes in two members stay two. Who wants a step shared makes it a mesh, and its arguments the key.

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
- The prices of both programs are plain numbers. A `result<f64, error>` was not measured.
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
| 6 | The only reader of 1 leaves in the cycle in which another arrives | 1 lives on, keeps its state and does not tick | 1 is built again: its state is lost, and it ticks (run, test; hgraph#2373) | Lives on (run), as a key of a `subscribe` that passes from one client to another (SVC-9, item 4) |
| 7 | Two members swap direction in one cycle: 1 read 2, now 2 reads 1 | `1:10* 2:15*` | Error "dependency cycle". Mended on main (hgraph#2375, read) | No error, whichever of the two starts (the owner; run) |
| 8 | A circle: 1 reads 2 and 2 reads 1 | An error in the cycle that closes it: a cycle passes only through a feedback, and no source text writes one (TIME-2) | The same (run, test) | The same (the owner; run). The error is the value of 1 and of 2, an `err`, and the others go on (below) |
| 9 | A circle that would be gone by the end of the cycle: 1 reads 2. Now 2 begins to read 1, and 3, the only one that asked for 1, lets go | An error in the cycle that closes it | The same (run) | The same (the owner; run), and nobody sees it: nobody needs 1 or 2 any more, so both stop in this cycle. If a client held 1, and not 3, and its letting go arrives, neither runs at all (run) |
| 10 | A member fails | An error that it returns lies under its key. A failure that nobody declared ends the run, or the part that a `capture` inside the member holds (below) | A failure ends the run (run). An error output for each member is listed as not supported (read) | As in a `map` (the owner). Run by the operator with a `map` in two levels |
| 11 | A member stops and comes back two cycles later | A new member: `1:12* 2:12*`, no state from before | The same (run, test) | The same (run) |
| 12 | A pause inside a `map` inside a `switch` inside a member, while keys enter and leave that `map` | Each inner member starts, stops and counts once | (test, without the key changes) | The same (run, at random) |
| 13 | A member asks another mesh, which may ask back | In line, as within one mesh. A circle across both gives an `err` to each member on it | A member reads the mesh that it stands in (read). Another is built before it and passed in, or goes through a feedback | So (the owner). Run with two functions in one order, where a circle stops the mesh |
| 14 | A reader outside asks for a key | A member that lives is read at once, with its value if it has one. If there is none it is made in the next cycle | Makes no member (read) | So (the owner). Run with a `subscribe` in place of the mesh |
| 15 | What a collection shows | Only 4 is wanted, and it makes 1, 2 and 3 | All four (run), as MAP-10 has it: an entry for each live child | Only 4 (the owner): it is a `map` over the wanted keys |

Three rules cover the table:
1. **The value is that of the plain recursion.** In each cycle every member has the value that a recursive function would give,
   worked out from today's inputs and the member's own state before the cycle. On a circle, where the
   recursion would never end, it is the `err`. How the host orders and pauses the members is not seen in it.
   It can be seen in two ways: what members that do not read each other do beside their value has no order, as in a `map`
   (`dynamic-children.md` 0; for a `put`, CAP-6), and a member that is let go of may have run or not (below).
2. **A circle at any moment of a cycle is an error,** the `err` of each member on it. The owner: "The mesh may not ever represent a cycle in an evaluation cycle,
   and creating one during the cycle, even if it may go away by the end of the cycle is still a failure." It is judged on the reads of this
   cycle: a member that is asked for and has a tick runs first, so a read that it gives up is gone before the new one counts.
3. **A member that nobody needs any more goes away in that cycle,** as a branch that is left does (CTRL-2). The owner: "When the mesh is no longer needed, it's graph
   goes away, and there is not result associated to it. How that works exactly is an implementation detail." So no last evaluation is promised.
   It can have run in that cycle before its last reader let go. That run is an ordinary one, and so is its failure. One that is left and
   asked for again in one cycle has not gone, and keeps its state. What counts is when the ask reaches the mesh: one from outside
   comes a cycle later, and by then a member that nobody else held is gone.

**Where 2 and 3 meet:** a circle whose last reader lets go in the very cycle that closes it. Its members stop in that cycle, and who lives on reads none of them. So
nobody sees whether they had run and had the `err` (case 9). In the trial, where a circle stops the mesh, the order of the engine could decide that: 28 times in
6.2 million random cycles.

**The order still decides whether a member that is let go of had run before,** and so whether what it did in that run counts: an ordinary failure, a
`put` into `global_state`, a line of output. A later cycle can read what was put (CAP-6), so values can then differ with no failure at all. No
program may rely on either.

**All else was the same in any order in the trial,** whose members do nothing beside their value and their own state: the values, the members that
live on and their state, and that a circle that is still needed at the end is found (run, with other valid ranks and any order within a rank,
section 5).

### A member that fails
The owner: "I would prefer we use result when we want error handling", and of `capture`: "that still has a place, just not the dedicated error
keys." So a mesh has no rule of its own for errors, as a `map` and a `subscribe` have none.

**An error that a member returns** is a `result<T, error>`:
```hgl
struct Terms {
    base: str
    total: i64
    lots: i64
}

# per_lot gives `err` where there are no lots, and total_of the first `err` of the two
mesh price(id: str) -> result<i64, error> {
    let terms = terms_of(id)
    let own = per_lot(terms.total, terms.lots)
    return if terms.base == "" { own } else { total_of(own, price(terms.base)) }
}
```
This is a part of a program, with terms of its own shape. With no lots, the id has `err` for its price. What is based on it has the same `err` if its
own lots are right, and its own `err` if not. The others go on. All recover when the lots are right again (run by the operator with a `map` in two
levels, and `total` as an argument beside the terms; the functions are on the issue, without the two calls of `map`).

**A failure that nobody declared,** here a division by zero, ends the run, or the part that a `capture` inside the member holds:
```hgl
fn plain(total: i64, lots: i64) -> i64 => total // lots

mesh price(id: str) -> result<i64, error> {
    let terms = terms_of(id)
    return ok(capture(plain, terms.total, terms.lots).value)
}
```
The captured part ends and `.value` keeps what it held, so the readers of the member go on with the last good price. A new part starts when an input
ticks again (ERR-8).

**Nobody can put a `capture` around a mesh.** It lives in the run and not in the graph of who asks. A `capture` around a reader holds that reader alone (ERR-7),
as one around a client takes no failure of the adaptor.

### A circle in the data
Bad data can close a circle: A is based on B, and B on A. **It is an error as a value** (the owner, 27 December). Each member on the circle gives an `err`, its readers go
on with that, all others carry on, and it mends when the data does.

- **On a circle** is a member that comes back to itself by the reads of this cycle. Who only reads such a member is not on it: it gets the `err` as any other value,
  and may make something else of it.
- **Its own result is not shown** as long as it is on a circle, but its nodes run, so its state misses no tick (proposed).
- **It mends in the cycle in which one of the reads goes.** Each member that is on no circle any more shows its own result as it then stands. The mesh has no
  rule of its own for this (run on the hgraph target, with an `if` in place of the mesh):
  - It has a value: its readers see that in one tick.
  - It has none: the `err` goes and no value takes its place. A and B are aliases of each other, and A moves to C, whose terms are cold. C starts in this cycle and has no value
    yet, so neither have A and B. Their active readers wake once, without a tick (TIME-3, TIME-10, CTRL-13). They tick when C publishes.
  - What a node holds is such a value. `spread` is not called while an argument has none (FN-11), and its result stays. So where A is a `.carry` that moves in the same way, it
    shows the `err` that it had made of B's. A and its alias B tick once with that held value in the cycle the circle opens, even if it equals
    the previous `err` (CTRL-13). They next tick when C publishes.
- **The `err` is the standard `error`** (the owner), with a code of its own. Its text names the member's own mesh and no keys (proposed). So it is the same in each cycle,
  and does not tick as a circle grows, also into another mesh. The keys go to the log.
- **No order is seen in it.** In 202,000 random plans, 176,000 with a circle, six orders each gave the same values and the same reads, and the `err` for exactly the
  members on a circle (run, in a small model apart from the trial). For that, a reader outside must wait until each member of the circle has run to its end. Without this
  the order showed in 1,601 plans of 40,000.

**Every mesh gives a `result<T, error>`** (the owner), with the standard `error`. "By definition a mesh will ask for some additional thing or it could have been a dispatch
or a subscription instead."
- **A plain result is refused at the declaration.** No types of keys are looked at, so it also holds for `worth`, where an `Option` asks only for a `Share` and no circle is
  possible. A library learns it where it writes the mesh, and not from an application that adds an implementation.
- **A mesh that neither asks a mesh in line nor is asked in line is not refused,** since an implementation that does may be added later. An application that has one gets a
  warning: use a `dispatch` (#3793) or a `subscribe`. Asks from and to other meshes count (proposed). `curve` may ask nobody, but `price` has it in the same cycle. And nobody may
  ask `risk` in line, but it has `price` in the same cycle. A `subscribe` could do neither.

## 3. The engine
### What the host holds
There is one host for all meshes that are joined by calls in line (section 1, "Several meshes"), with all their instances. Which these are is known when the graph is built. It lies in the
graph of the run, as there is one graph for a bound adaptor, and ranks after what its members take from services and before all who request (proposed; the trial has one
graph, and one host with two functions).

The mesh is a host kind of its own. `map` and the others keep their code and pay nothing: a host whose members hold no selection
of a mesh never sees the answer "waits".

| By slot | |
| --- | --- |
| key index, generation, handle of the block | As in `map`, with a key index for each instance. The result column is the slab itself (DESIGN.md 9): entry k is the result field of member k |
| which implementation | Set as the member is made, by the type of its key: a table for each instance, from each concrete type to an implementation, the block or an `impl fn`, made when the application is built. Each implementation has a frame of its own shape, and all are in one order. The trial has two such functions in one host |
| `rank: i32` | Every edge that counts leads from a higher rank to a lower one. The members of a circle share one |
| `circle` | The circle that it is on, or none. A read of it then gives the `err`, and not the entry (proposed) |
| `needed: u32` | Who asks: 1 if clients hold the key, and each reader in the mesh that is itself needed. The members of a circle have one count together, without the reads among them (proposed). A member with 0 does not run, and stops at the end of the host's turn |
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

An ask `price(k)` in a member looks up the slot and its rank. If the member exists, is needed and lies below, the value is read at
once, with no pause. Otherwise it is written to a list, the walk answers "waits", and the host does what the ask says:

1. Absent: make it, at the reader's rank − 1. Ranks may be negative. There, but not needed until now: it comes back, with all that it reads, and
   what is due of these runs.
2. Not below the reader: if all that the asked one reads lies lower still, put it at the reader's rank − 1. This moves nothing
   else. If not, look for a path from the asked one down to the reader:
   - no path: raise the reader above it, and the reader's readers in turn;
   - a path with an edge from an earlier cycle: set that edge **aside**, of several the one nearest the reader. It orders nothing any
     more, and its reader becomes due, also if nothing it reads has ticked, and looks again. It asks for the same key, and the edge is new, or for another, and it is gone. Then try again;
   - a path of edges all asked for in this cycle: a circle (below).
3. The reader is due again, at its rank.

### A pause
A pause costs one more walk from the first piece that waited; nothing before it runs again, since a walk that is left keeps
its due bits, and the piece that waited gets its own back (`dynamic-children.md` 5). It goes up through each host on the way:
a `map` inside a member first goes on with its other due members and then answers "waits", so a basket of 500 new shares
pauses once and not 500 times. For that it keeps the members that wait apart until the end of its pass: due again at once, the first of them would be picked again.
Passes 1 and 2 and the epilogue of a nested host run once a cycle, however often it is entered.
The walk tells the host whether it goes on, so there is no field for it in the frame. **What such a host needs after the pause
lies in its frame, never in a local** (section 5, fault 1).

**The first piece met after a pause is the one that waited.** Earlier reads outside the member's circle, if any, come from lower ranks
that are done in this cycle. An earlier read inside the circle can give a same-rank `err`. No earlier piece becomes due again, so only the
piece that waited goes on. Those behind it begin as in any cycle: a `map` behind a selection
that waited has not run its passes 1 and 2 yet, nor, in a new member, started anything (section 5, fault 6).

### Who holds whom
A selection holds a weak designation: slot and generation. `needed` decides who runs and who lives on, and the host alone changes it, between two
walks. When it falls to 0, what the member reads loses one, and so on down, at once: none of these runs any more. Stops happen at the end of the
host's turn, so case 6 falls out: who is asked for again before that comes back with its state.
Inside a mesh the generation never decides: an edge counts, so what a living member reads is alive (no stale one in a million random
cycles). It is there for those who hold a member's result from outside.

### Asked from outside
Each instance has the key book of a `subscribe`: a count for each key, which clients join and leave, gathered once a cycle after all hosts
that hold clients, and given to the host one cycle later (`services.md` 1, "Order", and 2). So the host has one turn in a cycle, only its members ever
wait, and a `map` outside never answers "waits".

The reader looks its key up among the members. The mesh has had its turn by then, so who is found lives on, and the request that arrives in the next cycle holds the
member, also if its last other reader lets go in that very cycle.

### A circle
The ask that closes one finds it. Edges from earlier cycles on the way have been questioned before (2 above), so each edge on the path is one of this cycle, and case 7
passes. The trial stops the mesh there. What follows is proposed. The architect ran it over several cycles in a small model of the host, whose members have no state:
1. **One rank.** The circle is every member on **any** path from the asked one to the reader, not only on the path that was found. An edge from an earlier cycle on one of them
   is set aside first. Its reader becomes due, also if nothing it reads has ticked, and if it asks for the same key again, the circle grows. Without that the values can be
   wrong (run by the architect in the model of the host: 1,618 of 170,897 cycles, and none with it). All get the highest of their ranks, and their readers outside rise above it. If a circle lies on a
   path, all of it comes in. Edges inside order nothing. So who reads from outside comes after every member of the circle.
   With the path that was found alone, the ranks can rise without end. A basket has the legs X and F, F is an alias of X, and X one of the basket. If the basket and X make
   the circle, F must lie above it, since it reads X, and below it, since the basket reads F (run: 2,979 of 78,576 cycles do not end, and none of 336,996 with every path).
2. **Each walk goes on to its end.** A read inside the circle gives the `err` at once. What a walk still asks for can make the circle larger.
3. **The members have one `needed` together,** in which edges inside do not count. Otherwise they would hold each other for ever. They live as long as anybody outside needs
   one of them, and all stop in the cycle in which the last one lets go.
4. **In a later cycle in which one of its members is due,** the edges inside are set aside, and each member looks again. If the circle closes again, nothing ticks.
   Otherwise each member that is on none any more shows its own result as it then stands, or none (section 2).
5. **A `capture` in a member can end an ask of the circle in the cycle that closes it** (MESH-6, item 6). The target loses the hold at once, so it can stop in that
   cycle. The edge stays in the order until the end of the host's turn, so the circle is whole for whoever still has to read it, in any order. Then the edge goes, the
   members that are left get their ranks, and the host asks for a turn one smallest step later. In that turn each of them is due, and point 4 holds.

A mesh without a circle pays nothing for this but the field.

### Start, stop, checkpoint
- The first requests are case 1 with all keys at once: no special path. A member makes what it reads as it runs.
- A stop runs the member's hooks in the host's epilogue. Its slot is used again from the next cycle, under a new generation.
- **A member can stop while it is paused:** it loses its last reader while a host inside it is between its pass 2 and its epilogue. Each inner
  member then stops exactly once, also one that has started and never run (run). If somebody asks for the paused member again in that cycle, it
  goes on from the piece that waited (run). It is not run to its end for nobody: that would also run what it asked for, and a failure there would
  end the run. Where a failure ends the run, members stop while paused too, and the same must hold (not run).
- At the end of a cycle nothing waits and nothing is set aside. What clients asked for or let go of in it is on its way to the next, and is saved as
  for a `subscribe`. A checkpoint holds the members, the key of each selection, and **all that orders**
  (proposed, not built): the rank of each member (4 bytes), the slot numbers and the free list, which it has already (`engine-core.md` 7), and the
  order of the edges in each member's list of readers, which the search for a path follows. Which circle a member is on is not saved: the edges give it. It is worked out
  first, and then `needed` is counted again.
  Members that go in one cycle stop, and go on the free list, in slot order. Otherwise the free list would hang on the order of what a member
  reads, which is not saved (run by the architect).
- **So a run that starts again decides as the first would have,** also which of the members that are let go of have run (section 2). With ranks built
  anew a failure of such a member could end it where the first run went on, and then again at each try from the same checkpoint. The rule itself promises nothing about
  the order.

### Memory
The table of the host holds a handle to each member's block. While a member runs, its handle is taken out: the member is exclusive, and all
others are shared, for the running one to read. Members of two implementations or meshes have different layouts, and lie in slabs of their own. So a slot of the host leads to
an implementation, its slab and a slot there, by which an `Option` reads a `Share` (proposed). So a result of any size is read where it lies, a curve like a number, and neither value nor
stamp is copied. (The first trial had a column of its own and copied into it.) With #3018, where each frame is an allocation of its own,
this is safe Rust. **The slab of R1b.1 lays frames into chunks. There it takes one function of the unsafe core**, "two frames at once" in
`dynamic-children.md` 5: this slot to write, all others to read, and the same slot refused. A host inside the member hands the view of the
others on to its own walk. A member never touches the host: it appends
asks to a list, and the host applies them after the walk. Generated code sees an `In<T>` and does not learn where it leads (section 4, row 3).

### What stays out
- **Nobody reads which members exist,** neither a member nor a graph outside: it depends on what everybody asks. Who needs a set of keys has it, and makes a collection.
- An ask stands in a graph, never in a node's body, so no body waits.

## 4. What versions 1 to 4 must not do
The twelve rows of comment 173307 on #3022 stand after the trial. The trial broke row 9 itself (fault 1).

## 5. The trial
About 600 lines of Rust by hand, on the memory module of #3018 unchanged. Not for the repository. A member is
`switch(kind) { share | sum = map + reduce | option | one whose key follows a price | deal on two curves | one price + reduce(map(...)) }` and a node
with state, or a curve, the second function of the same host, whose result may be another curve, 256 bytes read through. All data comes in by the
member's key. Two sets of keys are asked for.

The rule that a circle is an `err` came after it: here a circle stops the mesh.

It is compared after every cycle with a model of about 60 lines that works everything out by recursion: values, ticks, losses,
which members live, how often each node ran, and that nobody publishes twice. For circles the model has two bounds. One among the members
that are needed in the end must fail. And a failure needs a circle in today's reads, followed from all who lived at the start and from all whose
keys are given in this cycle, through every member that they reach. So a new member that reads itself, and is still needed at the end, must fail by
the first, and may by the second. This is the run under the rules of 27 December. No difference is left:

| Random run | Cycles | What was in them |
| --- | --- | --- |
| Edges reversed all the time, 4 to 15 members | 571,000 | 152,000 with a reversal, 697,000 pauses, 3,500 circles |
| Edges in any direction, keys that follow a price, curves that read prices | 2,420,000 | 180,000 circles |
| Downward edges, up to 60 ids | 448,000 | Kinds flip, sources lose their value, two books ask; 182,000 pauses, 70,000 members stopped |
| A book of 1,000 and of 4,000 ids | 460 | Up to 2,451 members; baskets, positions, desks, kinds and keys change |
| Aliases that are turned round, 3 to 10 curves in chains, prices that read two | 3,170,000 | 3.5 million pauses; in 721,000 reads after a move, what the reader held was still there, 274,000 of them over more than one alias |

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

Nine faults were planted on purpose for these rules, and all are caught. Four are about a member that is set aside: what it reads still counts, it is
not brought back, its old result is read, and it forgets that it waited. The last of these showed only after some thousand random runs. One is
about who counts: the ask of a member that has just lost its last reader. Four are about circles:
an old read that counts without a look, one whose reader is not told, one that is read while in question, and a circle of new reads that is
not seen.

What is asked from outside reaches the mesh as the set of keys that clients hold, and that set changes in every row above.

The version of 25 December ran 25 million cycles of the same kinds. Of its 37 planted faults 35 were caught, and two change nothing: a reader that
is woken twice, and one that ignores the generation (section 3).

Not done: the feedback under a request (the timing was run with a `subscribe`), the choice by the key's type, a second host, a run under Miri (not installed here), a failure
inside a member, members that are clients of services, a checkpoint, a delta read through an alias that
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
then `capture` inside a member, then checkpoints, and after 6a the requests, with the key book of a `subscribe`. Tests: sections 1 and 2, the six faults
of section 5, and the random runs. These shapes must be among them:
- a member with a selection in front of an inner `map`: the first piece met after a pause is the one that waited;
- a member whose last client's letting go arrives as it ticks: it does not run; one that another member asks for later in that cycle: it runs, with its state;
- a member that stops while it is paused, by its last reader and by a failure that ends the run: each inner member stops exactly once, also one that
  has started and never run; one that is asked for again while it is paused: it goes on from there;
- a checkpoint in the cycle before a last reader lets go, once of a member that fails when it runs, once of a new circle, and one while a circle lives: the run that starts
  again goes on as the first does; one with a request on its way;
- a circle: of one member, of two, two that share a member, one inside a `map`; one with two ways round, as the basket in section 3, asked for in one pass and in two, and with F steady from an earlier cycle where only X changes; closed in the first cycle and later; one that grows by what a member asks for after it has
  read the `err`; a reader outside that makes a value of the `err`, and is due before and after the circle; a tick of a member on it, which shows nothing and is in its
  state; mended at one read of several, to a valid value;
  A and B, aliases of each other and both asked for, where A moves to a cold C: in that cycle both lose the `err`, and active readers wake once without a tick; no tick until C
  publishes, and then one; with a `.carry` for A and an alias for B, active readers of both see one tick with A's held `err` in the cycle the circle opens, even if
  it equals the previous `err` (CTRL-13), then one tick when C publishes and none in between; the last one outside lets go, and all of its members stop; none of its nodes runs twice in a cycle;
- the signature: a plain `f64` and another error type refused at the declaration; the warning where a mesh neither asks in line nor is asked, and none where it asks itself by way of
  a graph that it calls, where another mesh asks it, or where it asks another;
- two meshes: one makes a member of the other in the same cycle; they ask each other; an alias, and a last reader that lets go, across both; a circle across both, and one that
  grows into the second; two that only share a third; an adaptor between two that are joined, by a call and by a third, which admission refuses, and between two that are not;
- an alias that moves, small and large, and one behind it that moves in the same cycle: the delta counts from what was shown before, and the
  member that was named begins to read the alias in that very cycle;
- asked from outside: each row of the table in section 1; one that lets go and asks again in the next cycle, which gets a new member; the three totals of
  that section, `whole_sum` among them; the last other reader lets go as the request arrives: the member stays, with its state;
- clients in a `map`, in a branch, in a `capture` that fails, in an adaptor, which share one member with one that another mesh asks for; `map(price, majors)` that nobody reads;
- a call in line at each depth of an implementation: in a branch, a `map`, a `capture`, and a graph that it calls;
- the choice of an implementation: the type itself, the nearest parent, the block for the rest, a generic one beside a parent, by `requires`, from another module, a generic struct as the
  key;
- a `str` for the key: with a block; without one, with its `impl fn` in another module; one `impl fn` for `f64` and one for `i64`, with a block for the rest and without; two by a
  `requires` on an option;
- refused where the `impl fn` is declared, also if nobody calls the mesh: one for the declared type itself, with a block and without, and a generic one that would take it; one for
  `any`, for a type with a `?`, and for a struct that does not inherit from the declared one; with a `str` for the key, one that restricts nothing beside a block;
- refused when the application is built: without a block a concrete type that nothing covers, which the message names; two equally good ones for a type, with a block and without; two that
  hold for one instance of a mesh by `str`. What passes: a type that only a generic `impl fn` takes, a mesh that the program does not call, and a struct of a named test outside that test;
- in a run, a key of a type that the build did not know: with a parent's `impl fn`, with a block, with one that returns an `err`, and with neither;
- two values of an option and two paths, which share no member; a call in an implementation to its own instance and to another, both in line;
- instances without end, directly, by way of a helper graph and of another mesh, each refused when the graph is built; a depth that an ordinary `if` ends;
- an adaptor that serves what a member needs and asks the mesh, which admission refuses; a service that only an implementation calls and nothing binds, once
  with the mesh called and once not;
- a new member that subscribes, asked for from outside at T: it is made at T+1, and its key is in the adaptor's `keys` at T+1 where no output depends
  on them, and at T+2 where one does (SVC-23, item 3). A share then has its value at T+3 with cold services, and at T+1 where others hold its terms and its quote;
- a member that lives and has no value yet, asked for from outside: no tick at once, and one when the value comes;
- a mesh behind a `subscribe`, after 6a: the reader of a key without a member reaches it at T+2, and of one that lives at T+1 or at once, as the table in "In HGL" has it;
- a chain of new members that learn their links from a `subscribe`: with cold terms one level in a cycle, and no value before; with terms and quote held, all in line
  at T+1.

Budgets: a tick that reaches 3 members costs the same at 1,000 and at 100,000 members but for the cache; the start costs per member no more
than a `map`'s start and one more walk for each pause; `map` alone is not slower by any measurable amount.
