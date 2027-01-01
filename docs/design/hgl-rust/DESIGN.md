# hgl-rust: the design, from HGL source to a running process

For whoever builds it; the studies beside it hold the proofs and the figures. Labels: **[D n]** decided by the owner
(README, decision n); **[S]** settled by the architect (comments 170278 and 170601 on hgl-compiler#2929, review of hgl-compiler#3020); **[P]**
proposed; **[O Ak]**, **[O Ck]** answered by the owner, item k of OPEN.md part A or C. Each part gives first the **behaviour** a program can see (rules,
and the test on both targets), then the **mechanism**. The behaviour binds; the mechanism is tuned to Rust and may
change on a measurement [D 14]. A pattern of hgraph is kept for the behaviour it guarantees [D 13].
Tests: *pack* = core's and std's conformance cases; *record* = per cycle, time and value or delta of every output of an
`eval`, or the failure, compared between targets; *reference* = a slow interpreter over the IR, a trial for scalars;
*laws* = properties on one target; *count* = allocations, bytes and work counters that fail a build; *Miri* = the unsafe core.

## 1. Vocabulary
| Name | Is | Also called |
| --- | --- | --- |
| node | What HGL names; the unit of rules, failures and reports | |
| piece | The unit of the plan: one Rust struct and function. One node a piece; more only if merging is agreed (section 21) | |
| template | A graph function as lowering describes it: wiring steps, ports, links, result | Graph IR + `Template` |
| plan | A template assembled at start: records in storage order, `seq`, hooks, drops, ports | |
| instance, frame | One live copy of a plan (the root, or a nested graph); its one memory block | engine-core: block (the IR keeps `Block` for value code) |
| `seq` | The order of evaluation, of the due set and of failures inside ONE graph: rank first, then order of wiring | |
| endpoint | An output as readers see it; stored as `Stamped<T>`, reached only through `In<T>` and `Out<T>` | engine-core: `Slot<T>` |
| slot | A numbered place in a table or slab, with a generation; what a holder keeps in place of an address | |
| host, member | A node that owns nested graphs (`map`, `switch`, `if`, `reduce`, `capture`); one of them | child |
| designation | The value of a reference: steps from a root to an endpoint | `ref` |
| resolver | The one piece per reference that follows the designation and gives plain readers a plain endpoint | |
| watch, wanted key | "Wake this resolver or host when that slot ticks"; the same for a key not held yet | |
| hint | An entry of the run's timer queue; the truth is the node's wake state; at most one a node | |
| arrival, channel, connector | Core's words: a delta from outside waiting for a cycle; the link; the handle an adaptor offers through | |
| link, queue | A stream of frames from one writing process to readers; its shared-memory form, a log | |

## 2. The four costs, as budgets [D 15]
Counted limits fail a build from the first engine slice; times are recorded beside hgraph's and reviewed (`scale.md`).
| Cost | hgraph, measured | Limit (count) | Budget (time) | By |
| --- | --- | --- | --- | --- |
| 1 Construction | 10-11 us and 2.3-2.6 KB a node | Allocations at start independent of the number of nodes; plan <= 64 B a node where all differ; frame <= 16 + 16 B a scalar node | First tick 100 ns a node (bench: 91-98 at 10,000,000) | Compiled pieces; the assembler places and links, nothing else |
| 2 Start and stop of a member | 133 us and 19.8 KB a member of 10 | 0 allocations for a start into a slab with room and for a stop; binds at a start == 0; a template's plan equal at 1 and 100,000 members; host <= 96 B a member | Start of a member of 10 in 500 ns; a stop no more than a start | An image and listed hooks; links are the template's; frees after the cycle |
| 3 Memory | 1.5 KB a node in a member | The limits above; `reduce` <= 16 B a key; one hint a node; keys that leave and return reuse their slots: a second round adds no chunk | 256 B a member of 10 | No object per endpoint or input; facts of a template live in its plan |
| 4 Scheduling in `map` | every node of a woken member scanned | Members visited == members due; nodes evaluated == nodes due; a quiet cycle and a tick allocate nothing | One key due of 1,000,000 in 1 us; all due 10 ns a node; a quiet map 10 ns | A due word per instance, a bit per member in its host |
Acceptance of the `map` slice: the many-member workload (250,000 members of five nodes, 6,705,000 checked events), ours beside
that workload's own engine and hgraph's on one machine. Growth, frees and stale hints never fall on one event.

## 3. From source to process
```
HGL -> parse, analyse -> hgl_lower: Graph IR (wiring, ServicePlan, runs) + node IR (nodes, value code, templates)
   -> hgl_hgraph: C++ on hgraph, the base line [D 2]   -> hgl_rust: Rust   -> reference: interpreter of the IR (tests only, a trial)
cargo, offline: generated crates at opt 0 in dev, engine at opt 3 -> one executable -> generated wiring runs once -> loop
```
| Crate | Holds | State |
| --- | --- | --- |
| `hgl_value_rules` (#2941) | Functions for `i64` and `f64` arithmetic first: generated code and the constant evaluator call the same ones; the table of candidates called by name comes later; one libm, no `mul_add`. The text of the scalars and `write` (V2); dates, times and durations, with no zone (V3a) | [D 9] |
| engine, `runtime/rust` | Unsafe core, plan, assembler, walk, Sched, tables, windows, hosts, resolvers, service books, record tap | [D 8]; shape [S] |
| engine I/O | Loop, proactor, `Connector`, `Io`, link and queue. A simulation links none of it | [P] |
| natives | Value natives in `hgl_value_rules`; a library's own in `native/rust/<module>.rs` beside a generated `<module>.decl.rs`; natives with `unsafe` of their own are a crate without the `forbid` | [S] |
| generated | One crate per HGL module, opt 0 in dev: pieces, value functions, wiring, descriptions. `#![forbid(unsafe_code)]`, which refuses `unsafe impl`: `Stored` is written by a `macro_rules!` of the engine that checks each field. No `static`, derive, proc macro or `format!` | [S] |

**As built (R2.1, hgl-compiler#3097).**
- A module's crate has its path as its name, `.` as `_` and `_` as `_1`: `a.b_c` is `a_b_1c`. A name that Rust, a carried crate or
  another module has gets a `_` at its end, and so does an HGL name inside a crate that Rust or the generated code has a use for.
- A call names its function with a path, `crate::f` or `::other_crate::f`, so no local hides it. The tests of a module are in its
  `pub mod tests`, away from its functions. A connection with no name in HGL is `temp0`, `temp1` within its statement.
- Rust compiles no call of a function that is not there: what reaches a form not written is left out with it, and a test says which.

**As built (R2.7, hgl-compiler#3103).**
- Each supported instance has a wiring function in its declaring module's crate, with its lowering suffix in the name.
  Each node instance defines its own Rust piece type. A type of the program is no Rust type, so it ties no instance to a crate.
- An instance that calls a function of a module that its own crate cannot use stands in the crate of one that can use all
  that it calls (hgl-compiler#5308). Its name there begins with the module that it is of: `core_reduce_...`. What calls it
  from core goes with it, and nothing else does. The calls between modules decide this, and all imports
  where those leave an instance without a crate.
- A reference from emitted code brings in the functions it reaches in core. The generated core crate contains those functions.
  Where core's own source is given, it also has core's tests, which bring in what they reach.

## 4. Shared lowering and the node IR [D 7] [S]
**Behaviour.** A move of a decision into lowering leaves the hgraph target's C++ byte for byte, temporary numbers
included; a change of C++ text is a pull request of its own. Test: C++ goldens, `compare-emit.sh`, a falling count of
`hir` read by the C++ emitter, 0 in the Rust emitter; IR goldens and a checker.
**Mechanism** (`node-ir.md`, agreed with 170278's corrections).
- One `Node` per node, generic instance and set of checked reads: settings, inputs (`reference`, `active`, `switched`,
  `required`, `reads`), output, cells, timer, checks, `start`, `work`, `stop`. `Guard::Valid` lists all a handler
  requires, in written order. `Handler.selects` from N1.
- Value code is one tree form for nodes, value functions, tests and a graph's ordinary values. A form fixes what is
  evaluated before what; no temporaries are stored; a step is whole (operands, check, act). `Typed` holds what is not
  lowered yet: C++ prints it, Rust reports "not written".
- Every operation that can fail has its place (`at`), written once by lowering (ERR-17.3); core is one operation.
- No form names a single type: a form names a role and the type's definition answers (section 12).
- A fact is stored with the change that first reads it; a slice adds a field or variant and never changes one stored.
- The IR holds no `seq` and no piece: wiring can depend on a launch constant, so the assembler gives both at start.
- The engine reads from it: per output its readers by part; per input passive by declaration or switched; the facts on
  writes (`writes`, `clears`, `read`, `asks_before`); per template the result made or returned; per port value,
  designation or both; a `ref` result's candidates as lists of steps; hooks and drops; equal calls joined (FN-3); which
  nodes are sinks or send to a service or an adaptor, and which hosts hold one (what the assembler keeps, section 6).

## 5. The structures, once [S for the shape of R1; P for the rest]
```rust
pub type Time = i64;                                     // microseconds; 0 is core's `never`
pub unsafe trait Stored: 'static + Send + Sync {}        // no reference, no inline cell; by the engine, or by its macro_rules! that checks each field
pub struct Off<T> { layout: LayoutId, at: u32 }          // private; only Layout::place::<T>(): aligned, checked sums; makes and owns the value
pub struct Link<T> { layout: Option<LayoutId>, at: u32, levels: u8, split: Option<u8> }  // private; the `out` in a placed Node, None for an entry; only reads: no start and no split
                                                         // takes one. `levels` hosts up, and there an output, or by `split` the entry of the member's key
#[repr(C)] pub struct Node<T, S> { out: Stamped<T>, own: S }  // what a node has in the frame; generated code writes only S, its `state`
#[repr(C)] pub struct Stamped<T> { stamp: Time, value: T }  // >0 valid, published then; <0 lost its value then; 0 never
pub struct In<'c, T>;  pub struct Out<'c, T>;            // the only door of generated and native code to a value and its times
pub struct Table {                                       // not generic: dict, set, list<V>, the keys of a host, a service's books
    keys_at: Time, entries_at: Time, open: Time,         // tick of the key plane, of the entry plane; the cycle the marks belong to
    net_keys: i32, net_entries: i32, valid_entries: u32, published_empty: bool,
    words: Blocks<u64>,                                  // per slot: 7 marks (held, added, removed, changed, touched, valid now, invalidated in this evaluation), generation 25 bits, hash 32 bits
    index: StepIndex, free: Blocks<u32>, touched: Blocks<u32>,  // a reader visits by slot: no order is promised [O A1]
    ops: &'static KeyOps }                               // size, align, hash, eq, drop of the key type
pub enum Step { Field(u32), Entry { slot: u32, gen: u32 }, Position { at: i32, from_end: bool } }  // a designation is steps from a root
pub struct RefSlot { changed_at: Time, to: Designation }
pub trait Piece: Stored { const DESC; const PASSIVE: u64; const SWITCHED: u64; const STARTS: bool; const STOPS: bool; const DROPS: bool; const CLOCKED: bool;
                          const SINK: bool;                  // the contract of generated code
                          type Consts: Stored; type In: Inputs; type Out: Stored + Default;    // In is a tuple: (i64, Parts<f64, 3>)
                          fn init(..); fn start(..); fn run(&mut self, &Consts, views of In, &mut Out<Self::Out>, &mut Cx) -> Result<(), Fault>; fn stop(..); }
pub struct Record<P: Piece> { at: Off<Node<P::Out, P>>, links: links of P::In, consts: P::Consts }  // in the block of records: call, Record<P>, count, readers
pub struct Plan { layout: Arc<Layout>, records: Records, levels: Levels, owners: Box<[u32]>, starts: Box<[u32]>, stops: Box<[u32]>, seqs: Box<[u32]>,
                  result: Option<Link<T>>, ports: Box<[Hearers]>, key: Option<KeyNode>, clocked: bool, globals: Entries }  // Records: one block in storage order, and the offsets by seq;
                                                         // levels: how the due words lie; owners: the nodes that a copy of the image has to make; ports: their readers
pub struct Header { started: Time, due: [u64] }          // head of every frame, the root's too; started == now says "started in this cycle"
pub struct Slab { layout: Arc<Layout>, image: Option<Block>, blocks: Vec<Block>, made: Vec<bool> }  // the frames of a host's members, by slot
pub struct NodeRef { path: Path, piece: u32 }            // Path: (slot, gen) per host from the root; nothing is registered
enum HintQueue<'r> { Host(&'r mut Hints), Run(&'r OnceLock<Arc<RunHints>>) }
pub struct Cx<'r> { now: Time, node: u32, says: Says /* DROPS and CLOCKED of its type */, woken: bool, in_cycle: bool, run: Option<(InstanceId, HintQueue<'r>)> /* None in the end of an instance */,
                    of: Option<(&'r Plan, &'r Shared)> /* None in a test of the engine alone */ }
pub struct Given { real_time: bool, clock: RunClock /* the computer's, or a Box<dyn HostClock> */, timed: Cell<bool>, began: Cell<Option<Time>>, level: Level, log: Option<Box<dyn Fn(&LogRecord) + Send>>, store: Store }
                                                         // what a run is given
pub struct Shared { identity: u64, given: Given, state: RunState }      // in the run's Sched; every body and every `stop` reaches it, shared
pub(crate) struct RunState { books: RefCell<Option<Arc<OwnBooks>>> /* of the instance that is walked, which owns them */, stops: RefCell<Vec<Failure>>, leading: Cell<usize> }  // what a run notes as it goes; later: channels, tap
pub trait HostClock: Send { fn utc(&self) -> Time; fn steady(&self) -> Time; }  // the computer's, or a test's
pub struct Clock<'c>;  pub struct Logger<'c>;            // what `inject clock` and `inject logger` give: `Copy` views from Cx
pub struct LogRecord<'a> { level: Level, node: &'static NodeDesc, time: Time, said: Said<'a> /* Text | Dropped(Time) | MoreDropped(u64) */ }
pub struct Store { entries: RefCell<Entries> }           // Entries: by key an Option<T>, whose type the first get or put binds
pub struct Settings { slab_first_slots: u32 /* 4 */, slab_block_slots: u32 /* 64 */, host_stack_bytes: usize /* 16 MiB; graph calls may use half */ }  // the tuning figures, for Wiring::with
pub struct StackStart { address: usize }               // a mark that the host takes as its thread begins, for Wiring::on_stack
pub struct RunConfig { start: Option<Time>, end: Option<Time>, length: Option<Time> }  // bounds(&Given) -> Result<Bounds, code>, before the wiring
pub struct Wakes { pending: Time, status: Status /* idle, queued by entry number or delivered */, earliest: Time }  // in the struct of a source; Piece::timer gives it
pub struct Alarm { wakes: Wakes, drops: Drops }          // in the struct of a node with an `alarm`, 32 B; Drops: how many wakes were dropped
pub struct Scheduler { wakes: Wakes, pending: Option<Box<Pending>>, drops: Drops }  // of one with a `scheduler`, 40 B; Pending: made by the first ask
pub enum Timer<'n> { Wakes(&'n mut Wakes), Scheduler(&'n mut Scheduler), Alarm(&'n mut Alarm) }
pub struct Activity { active: u16, switched: u16, input_woke: bool }  // in the struct of a node that switches inputs or asks `is_active`, 8 B in its frame; Piece::activity gives it
pub enum Flow<'p> { Idle, Ran(&'p [u32] /* the readers of an output that ticked or lost its value */), Fail(Box<Failure>), Waits }  // the engine's own
pub struct Fault { code: &'static str, at: Place }       // what a body returns; the engine adds the rest
pub struct Failure { code: &'static str, at: Place, node: &'static NodeDesc, phase: Phase, path: Vec<Step>, panic: Option<String> }  // later: check_at
                                                         // here a Step is a host's node and the key of its member, the outermost first
pub struct Failures { first: Failure, stop: Option<Box<Failure>> }  // the one to report, and the first of a `stop` after it
pub struct NodeDesc { name: &'static str, at: Place }    // later: fields, places
pub struct TypeDef { name: &'static str, version: u32, print: u128, parts: &'static [Part], key: bool, order: bool, fixed: u32,
                     put: PutFn, view: ViewFn, text: TextFn, hash: Option<HashFn>, cmp: Option<CmpFn>, parse: Option<ParseFn> }
pub struct Sched { hints: OnceLock<Arc<RunHints>>, numbered: u64, earliest: Time, end: Time, began: Option<Time>, shared: Shared }
```
**Later.** Not built, each with its slice of PLAN.md section 5:
- 6b: the deltas of `request` and `publish`, for which a run has no place yet.
- 6c: the channels of a run, each with what is pending, its bound (`max_pending`), its form, its status and its reader; `Connector<D>`
  (`Clone + Send + Sync`: `try_offer`, `offer_blocking`, `offer` as a future, `set_status`, `end_failed`); the tap (section 17).
- 8b: `QueueWriter` (`append`, `mark_image`, `epoch`) and `QueueReader` (`poll`: a message, empty or lost).

`Sched` has no watches, wanted keys or inboxes: a want lies in the host (R1b.2). It has no list of frames to free: each host clears its own.
Nor has it marks that wait for their level: no mark crosses a graph. A walk marks the readers in its own frame's due words, a host among
them, and the host marks its members in its own turn.
The key books of `subscribe` are built (6a): an instance owns its books, and `RunState` has them while it is walked.

Three memories. **Plan**, per template per call site, fixed after start: one `Record` per piece. **Frame**, per
instance: header, then the pieces' structs. **Sched**, per run: all that crosses instances. No thread-local state, and three
globals, each a counter of the process that gives a number once: of layouts (`places.rs`), of the tables of sets and
dictionaries (`table.rs`), and of `Sched`s (`sched.rs`). Nothing that a program can see depends on these numbers. Nothing holds an
address in a frame across a call, with one exception: a holder keeps a slot and a generation, a path, or an offset.

The exception is the way from a member of a `mesh` to a selection in it (`host/mesh/path.rs`, #5542). The selection's edge in the
mesh has the address of each frame on that way, as a number that is only compared: nothing is read through it. It is taken as the
selection asks, and serves to find the slot of a `map`'s member when the selection is first woken. From then on the edge has
the slot. This is sound for three reasons. The blocks of a slab never move, so a frame stays where it is while it lives. The slab
itself confirms that the slot it finds begins at that address. And the mesh wakes only a selection that lives, and so do the
frames around it. One that stops says so in the journal of its member's walk, and the mesh removes the edge right after that
walk, before it wakes anything. Only on a circle does the edge stay until the turn ends (`mend`). It was asked for in that turn, on a
circle already confirmed in it, so nothing wakes by it.

**The unsafe core** (at most 1150 lines with its comments, one module of four files; Miri in CI): a word range seen as a `T`. Its rules
are types and checks: `place<T: Stored>`; private fields; a view is made only by the walk, which holds a frame with the
records of its own plan; a member frame is compared with its plan's id in every build; a link upward leads only to what the
host put there for this walk; values are made only by the start routine, whose guard counts them and drops exactly those on
a failure or an unwind; native code gets `&T` and `&mut T`, never an offset.

The four files that implement `memory` have the 1150-line limit. The other file
that writes `unsafe`, `stored.rs`, has its own 150-line limit. It defines
`registered!`, which implements `Stored` for engine types beside their
definitions. An exhaustive match checks every variant and field, and each field
must be a `Part`. The same file records the primitive and container guarantees
that the macro relies on. Generated code uses `stored!`, which requires
`Stored` for each field.

**As built (R1b.1, hgl-compiler#3037).** One type is the exclusive view of a frame, wherever it lies: in a block of its own (the
root) or in a slab. A split at a node gives all below it, shared (`Lower`), and that node's struct, exclusive. `Slab::one` gives one
slot to write and all others to read, and refuses to read that one; a `map` uses it for each member. A host
asks a dictionary only for the keys touched now, or all, and by slot for the key, whether it is held, and what is new.

**As built (hgl-compiler#3724).** `Table<K, E>` is generic, with no `KeyOps`: a plain value lies in the slot beside its key, and Rust
writes the calls out for each key type. A key is any type that is `Stored`, a `Value`, and has Rust's `Eq`, `Hash` and `Default`: `i64`,
`str`, a struct. Sets, the output of a node, the result of a `map` and the keys of a host all stand on it, so there is one set of
rules for slots, generations and marks. The word has 9 marks and a 23-bit generation. Two marks are for hosts: *kept*, a slot that a
host needs though its key is no member (it stays in the index and is not freed), and *keyed*, only keys changed in the entry
(MAP-10). A host has its members in the slots of its table, so a member needs no number of its own. Hosts, readers and `reduce` that
do not know the type of the entries see the keys through `Slots<K>`. An evaluation of a node ends its output's in a guard, also where the
body fails or panics.

**As built (R1b.2, hgl-compiler#3040).** `Step` and `RefSlot` are not built. A designation is a `Copy` value of 24 bytes: nothing, candidate
`at`, or an entry `(at, table, slot, generation)` of candidate `at`, where `at` counts in the list of candidates that the plan holds for that
reference. `table` is the identity of the dictionary: one that is an entry itself may leave, and the next one in its place begins its
generations again (hgl-compiler#3177). It holds no offset, and none is made from it. It is the second output of the resolver, beside the
value, so it has the stamp and the link of any output. The generation is raised after an entry left, not where its key was removed and
set again in one evaluation (END-10); a slot at its last generation gets no key again. The unsafe core stayed within its limit, 950 lines then.
A node may name an entry by a key of any type (hgl-compiler#3724). An `i64` lies in the 24 bytes, and a key of another type behind a shared
pointer, one allocation each time a node names by it. What a resolver gives has no key, so it is copied and needs no `drop`. A graph that
selects by `d[key]` reads the key where it lies and allocates nothing.
The maps by number (times, wants) and the table hash with the last step of SplitMix64: the standard hash took 10 to 20% of a cycle's instructions, and
more wherever the compiler did not write it out in place.

## 6. Assembly at start [D 6]
**Behaviour.** `const` values are fixed when the graph is built and may come from the launch (FN-1); equal calls are one
node (FN-3), also where a launch constant makes them equal; nothing fixed changes afterwards. An unused node is wired
out [O C9] (FN-3 as hgl_spec#643 changes it): a node with a result is in the graph only where that result, directly or
through other nodes, reaches a sink, the result of the run, the result of a child graph that is itself in the graph, or
a call that sends to a service or an adaptor. Otherwise it has no `start`, no evaluation, no `stop` and no failure. A
sink stays, and with it the branch, `map` or `capture` that holds it. `null_sink` keeps a node. Test: pack; one program
under two launch sets; `invoice` of hgl_spec#643 with and without `null_sink`; count (cost 1; no record for an unused node).
**Mechanism.** The generated wiring runs once and gives the assembler its nodes. Which are used can depend on a launch
constant, so the pruning is part of making the plan: one walk back from the sinks, the results and the sends, over every
link (active, passive, a candidate of a reference), leaves out what it does not reach. An unused node gets no record, no
place in the frame and no hook, and the running engine knows nothing of it. For each node kept the assembler gives `seq` (rank first by
TIME-2, then order of wiring [S]; push sources lowest), places the piece's struct after its last input, depth first, so
that the pieces of one event are neighbours (storage order is apart from `seq`: 36 against 73 ns a warm node), writes
its `Record` with links and subscriber lists inline, leaves out of every list an input that is passive by declaration
and that its node never switches, and records hooks, `init`s and drops. Links are typed (`Off<T>`); where HGL widens, the assembler writes a widening and
checks it by layout id. A nested graph's plan is assembled once per call site; its members share it.

**As built (R1a.2, hgl-compiler#3025).**
- **`Piece` is all that generated code implements.** The engine makes the views and calls it: a body sees no offset, no
  record and no frame. It returns `Result<(), Fault>`. Whether it ticked, the engine reads from its `Out` afterwards, so
  a body cannot report it wrongly; `Flow` is the engine's own, and a `match` on it names every case (`Waits` came with `mesh`).
- `wiring.node::<P>(consts, wires)` gives a typed `Wire<P::Out>`: a wrong connection does not compile, and a wire of
  another `Wiring` panics. A wire and an `In` say nothing of where the value lies. A list built of N connections is
  `Parts<T, N>`: N links in the record and no place of its own (TYPE-5).
- Nothing is placed before the wiring is complete. Then two passes in storage order: places and bytes first, records
  second. The nodes of one type wait in one array, so no node costs an allocation.
- A record is called through the one function before it, which knows its type. 64 bytes of the plan for a node with one
  input and one `const`: 48 in the block, 4 each for its place in the frame, its place in the block, the block's
  order by `seq`, and the `seq` of its wire. `drop`s are a list of their own.
- In R1a.2, the single root instance kept its due words in a separate `Due` allocation. R1b.1
  (hgl-compiler#3037) moved them into the frame header for roots and members, with their levels recorded in the plan.
  Set bits are the only record of what is left, so an instance may be walked more than once at one `now`.

## 7. Values, validity, deltas
**Behaviour.** A reader sees value, `valid`, `modified`, `last_modified`, and the NET change of the evaluation (END-3 to
END-5, TIME-7): add then remove reports nothing; remove then restore reports the old parts removed; writing then
invalidating an invalid place wakes nobody. A dictionary has two planes: `keys(d)` and its entries tick apart (MAP-10).
A structural composite made in a graph is its parts (TYPE-5). Test: pack (END, TIME-7), record, laws S1-S7.
**Mechanism.**
- A value lies in place, typed, at its producer; a flag is a time compared with `now`; no pass clears anything. Stamps
  are 64 bits beside the value [S]; their width and place are behind `In`/`Out`. A stamp is left out only where the
  IR's `uses` shows no reader and no other crate can read the output: without it "held" passes for "valid" (MAP-10).
- "Before the evaluation" (#2929, comments 170988 and 171039; proposed by the owner). Two forms, one for each output,
  chosen when the program is compiled: `hgl_lower` states which places need their old state, the emitter chooses.
  1. **Local:** scalars, and parts reached by fixed steps with at most 8 stamps (a constant of the emitter). The old
     stamp is read into a local at the start of the evaluation; a write stamps at once.
  2. **Stamp at the end:** dictionaries, growing lists, more than 8 stamps. A write changes the value and marks the
     entry touched; the stamps are set in one step at the end of that node's evaluation, before other code runs and on
     every way out (end, `return`, failure, panic). Until then a stamp is the old one, so `last_modified(out[k])` is
     one load. The marks say "valid now" and "invalidated in this evaluation". Counts of valid children stay current
     at each write. Written at once: the empty stamp of a new slot, and a window's arrival times (data).
  Slice 3 measures form 2 against stamping at once in nodes that never look back.
- Struct, tuple, fixed list written by one node: in place, one word (stamp, count of valid children); the delta is
  read from child stamps, from a `touched` list at 16 children and more.
- Collections are a `Table` under a typed shell. Up to 16 members no index; up to 64 slots one block that may move
  (inside its writer's turn only); beyond, blocks that never move and an index that grows by a bounded number of
  moves per insert. Only a `Table`'s blocks move, never a frame. An empty collection allocates nothing. Marks of a
  cycle are cleared by the owner's first write of a later cycle, in the number of changes.
  **As built (hgl-compiler#4543, the first part of 3c).** A composite is a list of its parts in the types of Rust (`composite`), so no
  offset is written by hand. The output has its own stamp and one for each leaf. A whole write ticks every leaf. A leaf has a number among the nodes of the wiring and no
  record, no place in the frame of its own and no `seq`. Its reader has a `Link` into the output, which the unsafe core makes from the
  field's type, one step at a time. Those steps raised the limit of the unsafe core from 950 to 1010 lines. An input is a link for each
  leaf, as its parts may come from several nodes.
  **As built (#4547).** A fixed output can publish or invalidate one part. Its record groups readers by leaf.
  The evaluation saves each edited leaf’s first stamp in a local array. A bit per leaf marks surviving changes
  for notifications, including on a later walk. Edits still scan the leaves for validity at all sizes.
  **As built (hgl-compiler#4608).** An entry of a dictionary can be such a composite. A write of an entry is a change with a place for
  each leaf (`composite::EntryParts`), so one part is stamped and the others keep theirs. The leaf is stamped at once and the entry as
  the evaluation ends, so a leaf counts only while its entry has a value. In a graph a part of an entry has a node of its own, which
  ends the ticks of the other parts and entries. It runs at each tick of the dictionary, as a resolver does.
- A removal stamps the value's children lost; key and bytes stay readable for the delta's `removed`. The writer's
  epilogue raises the generation, only for a slot that ends removed: a key removed and set again in one evaluation
  ends no saved reference (END-10). The slot is freed after the cycle, in slices; an insert that finds its key
  awaiting the drain takes the slot back; a slot at its last generation is never used again.
- A window: ring, arrival stamp, the value that left with its own stamp; a sample is modified with no delta (END-9).

## 8. Waking and the cycle
**Behaviour.** A node runs at most once a cycle, after all it reads (TIME-2); only if an active input is modified or
loses its value (TIME-3, END-4: `when valid([])` then runs), its scheduler delivered now, or its instance started with
a valid input (TIME-4, CTRL-2); a passive input wakes nothing (TIME-3); a wake at `0s` asked in `start` is the first
evaluation (CAP-4); a withdrawn wake makes no cycle (CRUN-4); real time runs a cycle when the clock reaches its time,
each later than the last (CRUN-3, CRUN-5); an arrival never joins a cycle under way (CSVC-1). An item removed or
invalidated is a change of the input that holds it and wakes as any other [O C8]. Test: pack, record, count.
**Mechanism.**
- The walk takes pieces in `seq` order from the due word, calls `run` with the frame split at the piece's offset
  (`Lower` shared, its own struct exclusive), then ORs into due words the subscriber lists of the outputs in
  `Flow::Ran`: those that ticked or lost their value. A write marks nothing itself. Why the borrows hold: storage
  order is topological, so all a piece reads lies below it; a member reads the graphs around through a link that says how many hosts
  up, and the host's own struct lies above all that it reads.
- Activity is the reader's. Passive by declaration and never switched: in no list, costs nothing (17 ns a quote with 0 or 100
  passive readers). One that may be switched is in the list from the start, also before it is activated. Passivated at run time [S]: the reader's record filters (as built, 2d). Later, at the latest
  with 4d, whose ended parts need it: a list the reader leaves and rejoins (0 to 0.6 ns a passive reader a tick against
  5 to 7; it wins once a reader stays passive for two ticks). The list lies in the frame: a plan is shared by all members.
- Due set: the header's word (more words above 64 pieces); a host holds one bit a member. A mark from outside walks
  the path down and stops at a set bit. A mark for a reader in another instance waits in Sched until the walk is back
  at the level that owns it.
- Timers: one queue for the run in evaluation time, hints grouped by time, one per pending timer.
  It has the nodes of the root. Each host has such a
  queue for its members, and asks for one wake itself. A wake `on_wall_clock` is no second kind: its evaluation time is
  known when it is asked for.
- T: simulation, the first live hint; real time, hint h if h <= max(clock, last + 1 us), else that maximum when an
  arrival waits; stepped from outside, `step(to)` refuses to pass a hint. One cycle: choose T; fire hints; fix the
  arrivals pending and move them and fed-back deltas to their readers (the tap); walk; drain a slice of `retire`.

**As built (R1a.3, hgl-compiler#3026).**
- **`Wakes`** is a field of the node's struct with one pending time. A body calls `at`, `clear` and `delivered`; the call
  of its record does the rest around the body: it takes a wake that is due, sets and clears the delivered mark, and updates
  the hint after the body. So `delivered` holds in the node's own body and in no other walk of the same `now`.
  A time that is not after the cycle is dropped at the call, and what is pending stays (CAP-4).
- A timer keeps its entry number. Replacing or cancelling a wake unlinks the old entry immediately
  (CAP-4, CRUN-4, #3797). The queue also links hints by instance so retirement unlinks its pending hints before the next lookup (#3824).
- Hints at one time share a doubly linked list. Distinct times are leaves of a compressed binary radix tree.
  Removing the last hint at a time splices out the leaf and its parent with a fixed number of link updates.
  Empty lists, branches and entries return to free lists. See [the counts](DECISIONS.md#bounded-storage-3797).
- T is one pure function of the driver (`Simulation`, `RealTime` with the clock's time, `Step`), the first live hint, the
  first time allowed and the end. To choose T the engine reads no clock, and it does not sleep: `Next::Wait` tells the caller to.
- In an instance that starts inside a cycle, a wake that `start` asks for at that time sets the due bit of its node and
  makes no hint, so it runs in that cycle. A cycle lasts from `Sched::begin` until `Sched::next` is asked again.

**As built (R1b.1, hgl-compiler#3037).**
- **A host queues the hints of its members:** `(slot, generation, node)`. Its own wake is the first of them that still counts, so the run's
  queue holds one hint for a `map`, at any number of members and any depth. Each queued hint joins its member's list, which the host
  removes when the member stops or fails to start.
- **`Flow::Waits`** is the fourth answer: the walk gives the node its due bit back and returns, the host does the same with the member,
  and the caller walks again at the same `now`. Only a test makes one, at random at any depth, and every cell must stay the same.
- What a member reads from around counts from its start: `last_modified` is the later of the publication and the frame's
  `started`, in every cycle and in `stop`, and `modified` says that this is now. So in the cycle of its start all that is valid is
  modified, and nothing is lost (CTRL-2). Its entry left one of two dictionaries now: `lost`, not valid, no `last_modified`; an
  entry that had no value is not `lost` (END-5).
- Keys and entries tick apart (MAP-10), so the list of an output's readers has two parts: a host that splits the dictionary
  hears also of a key that comes or goes without a value. A dictionary that is itself an entry and leaves with such keys alone
  is told in the same way, in the member and in every graph inside it (hgl-compiler#3177).

**As built (R1b.2, hgl-compiler#3040): a member wakes by one key.**
- A dictionary that members read by key (`inner.outer_dict(d)`) makes the host due when it changes, and no member by itself. A
  resolver in a member *wants* a key: a node of a member, a dictionary, a key. It asks in the run in which it
  reads the dictionary, for a key that is there as for one that is not, so nothing happens in between.
- The wants lie in the host, not in `Sched`: 24 B each, in a list by key and one by member. The keys of each dictionary have their own type,
  which only who asks and who looks knows (hgl-compiler#3724). What a member wants goes when it stops.
  A nested host wants of the host around it each key that its own members want, once.
- The host's turn goes through the keys touched now or the keys wanted, whichever are fewer, and wakes for each one that has news.
  `Wants::of` with `wake_wanting` (whoever wants this key) stands alone and needs no other step, so it can be called between two members (#3022).
- A key that ticks runs as many resolvers as members select it: 1, 10 and 1,000 are counted, and none for another key.
- **Limit, accepted:** a candidate from around that is no entry, as `bid` in `pick(flag, bid, ask)`, wakes that resolver in every member,
  whichever they name.
- An ordinary connection given to an active `ref` parameter wakes its node once, in the first cycle (TIME-10).
  An instance started early sees the reference at the scheduler's earliest cycle. Its hooks and timers keep the requested
  start time. A passive parameter wakes nothing (TIME-3).

**As built (2c.1, hgl-compiler#3147): `scheduler` and `alarm`.**
- Both hold a `Wakes`, whose time is the earliest that is pending. So for the walk, the hints and a host each is the node with
  one wake of R1a.3, and none of them changed: at most one hint of a node counts, with any number pending. A delivery that
  leaves others pending asks for the next one.
- `Piece::timer` gives a node's timer as one of three. The record's call tells it the time before `start`, before and after the
  body, and before `stop`. In `stop` what is pending can still be read, and nothing is due.
- **`Scheduler`** keeps its wakes in slots, found by a hash of the tag, or of the time for one without a tag, and in two
  binary heaps by time, one for each kind: `un_schedule(None)` takes the earliest without a tag and no other. Each slot knows its
  place in its heap, so a tag that moves or goes is not searched for: of 10,000 pending, no call read more than 41 entries.
  Slots and the text of a tag are used again.
- All that is due is delivered in one evaluation and is not pending in it. `is_scheduled_now` holds until the body ends, also
  after `reset`.
- **`Alarm`** keeps the earliest time asked for. The evaluation at its time takes it, also where an input ticked (TIME-11):
  the body asks its inputs first, and then `is_due`.
- `after(duration, .., place)` fails at the call where the duration is not above 0, or below 0 in `start`
  (`schedule.non_positive_duration`), and where the sum is no `datetime` (`numeric.out_of_range`).
- A graph may start at or after `latest_end`. Its nodes start and stop without a cycle (CRUN-3).
- **For 4b:** a pending wake of a `Scheduler` in a member takes some 520 bytes in 4 or 5 allocations, beside the 40 in its
  frame. The budget of a whole member of 10 nodes is 256 bytes (`PLAN.md`, 3). An `Alarm` allocates nothing.

**As built (2c.2, hgl-compiler#3163): what a run is given.**
- **`Given`** holds the clock, the log, the store and whether the run is in real time. The run's `Sched` owns it, in `Shared`
  beside the `RunState` (books, failed stops), and each `Cx` has it shared, that of a `stop` too. What changes in it lies in cells, so a node may hold its clock while it logs. Nothing
  of it is global or of a thread.
- **On the wall clock**, `at(t)` asks for the latest of `t`, the clock's time and the first time that can still come;
  `after(d)` counts from the later of the clock's time and the evaluation time. Then it is a wake like any other. In a
  simulation the option is not looked at, so a time that has passed is dropped there and here not. One request reads the clock once.
- **`now`** is the clock's UTC in real time; in a simulation it is the evaluation time and the `cycle_time` (CAP-8).
  `cycle_time` is measured with a steady clock, so UTC may be set back. The beginning of each cycle is noted only where the
  plan is `clocked`, that is where a node in use, or in a graph of a `map`, says `Piece::CLOCKED`. Elsewhere a simulation reads
  no clock, not even as it is made. A graph that starts in the middle of a cycle counts from where that began: whoever holds it
  says so before (`Sched::may_hold`). A clock that panics as a cycle begins fails the run, and every `stop` runs (CRUN-6).
- **A wake that is dropped** is counted in the node's timer. The first since the start warns; how many more there were is
  logged after the `stop` hook, however that and the run ended. A log that fails there does not hide a failure of the hook. Only a
  call with a `datetime` can drop one, and `Piece::DROPS` says that a node has such a call: it is then in the plan's list of
  stops, hook or not. No other node pays for it.
- What a node does without saying so panics at the call, and names the constant, whatever other nodes say: a fault of the
  emitter gives no wrong answer. Its record tells `Cx` before each body what its type says.
- **The engine writes no text of its own.** A record says what happened, and the caller words it. A record below the level does not
  reach the caller, and what the level lets through costs no allocation. The name of a node is looked up only then.
- **`Store`:** the first `get` or `put` of a key binds its type, also a `get` that fails; `has` binds nothing (CAP-6). It wakes
  and orders nobody. What the wiring puts goes to the plan, that of a member's graph once (FN-9), and each run begins with a
  copy of that alone (CRUN-7). So a value has to be `Clone + Send + Sync`.
- **`RunConfig::bounds`** checks before there is a plan (CRUN-1). Its `Failure` gives the configuration code or reports a
  clock panic reading the default start. A negative length may give an empty run if the end is still a `datetime` (TYPE-2,
  CRUN-3). Its nodes start and stop, and no cycle comes.
  `Sched` excludes `latest_end` for every driver, including runs that specify no end (CRUN-2, CRUN-3).

**As built (2d, hgl-compiler#3169): `activate`, `passivate`, `is_active`.**
- **The reader filters.** `Piece::SWITCHED` says which inputs a node may switch, a bit each as in `PASSIVE`. Its struct holds an
  `Activity`, which `Piece::activity` gives. Before the body the record's call asks whether an active input ticked or lost its value
  (TIME-3, END-4), or the timer is due. If not, the body does not run, and nothing changes: a pending wake keeps its hint. The answer
  comes from the views of the body. The test is there for each
  node that has an `Activity`, also one that only asks `is_active`. A node without one has no test, and its frame and its record are as
  before.
- An input in both sets starts passive and is in the lists of readers, or `activate` could wake nothing. So each of its ticks
  costs a visit from the start on. It asks for no cycle at the
  start: a `ref` parameter given an ordinary connection does so only where it is active by declaration (TIME-10), since `start`
  cannot switch it (TIME-5).
- The activity is set as the node is made, so a member whose key comes back begins as declared. In `stop` no input is active.
- **`input_woke`** says whether an active input woke this evaluation. It is settled before the body, whatever that switches: an `alarm`
  is `scheduled()` only where it is false (TIME-11), and the handlers of inputs run only where it is true. `is_active` changes at the call.
- A list of connections is one input. A `ref` parameter is about another reference, never about a tick of what is named.
- Switching an input that is not in the constant panics and names it, as with `DROPS`.
- `Instance::wake` alone does not run such a node: the filter finds no news.
- **Measured** (ns a tick for each reader that is passive): 7.3, 5.9 and 5.8 with 1, 10 and 100 in a graph, and 20 for each of 10,000
  members of a `map` that passivated one connection from around, since the host makes each of them due.

## 9. Nested graphs: `map`, `switch`, `if`, `reduce`, `capture` [D 17]
**Behaviour.** A nested graph runs inside its host node, at that node's rank; its ranks are not seen outside; the order
between a `map`'s members is not promised and a runner may take them in parallel. A member starts in the cycle its key
enters and samples its inputs then; remove-and-restore in one evaluation keeps it and its state; a member whose key
leaves does not run again; in `stop` a split input is invalid only where that argument lost the key (MAP-7); a key
returning later gets a fresh member; the key is in `keys(result)` from the start, its entry invalid until the member
publishes (MAP-10); a branch selected again is fresh (CTRL-2); `reduce` counts valid members only, an empty one stays
invalid without a zero, a single member passes through (RED-2). A `map` over `list<V, N>` has no nested graph: its
calls are nodes of the graph around it, with that graph's ranks (MAP-7). Test: pack (MAP, RED, CTRL), record, laws;
`children test` against its model; the many-member workload; count (costs 2, 4).
**Mechanism.**
- One mechanism for all hosts; the root is a template with no ports, so slice 1 already runs it. Fixed members (a
  captured graph, the branches of `switch` and `if`) lie in the host's struct. The first part of a `capture` starts
  inside the host's start; a later one (section 13) and a branch start in the host's turn.
  Dynamic members lie in a slab of equal frames that never move; generation and slot are the host's arrays.
- Start: slot, copy of the image (which holds nothing that owns memory), the listed `init`s, the listed `start` hooks
  in `seq` order, `started`, due bits. Nothing is bound or registered: links are relative, a capture is a link that leads
  up. Stop: due bits cleared, listed hooks in reverse, the generation raised in the host's epilogue; drops
  wait for the drain. The slot then goes on the free list and is taken again by its number, as in hgraph [O C3].
  Memory may grow and does not shrink; giving chunks back is not part of version 1.
- A host's turn has three passes: update the count of sources holding each key from their `touched`; stop the
  leaving, then start the entering; walk the due members in slot order. The order of the stops and starts is this
  engine's choice and no rule may demand it [O C5].
- The order of the due members sits in one routine of the host. No frame, plan or link knows it, which is the room left
  for `mesh` [O C12]; `dynamic-children.md` section 5 says how.
- The result column is the slab: entry k is the result field of member k. Where a member returns an outer endpoint or
  a reference, the host is the resolver for that entry (section 10).
- `reduce`, tree form: level arrays of pair results over slot numbers, nothing moves when it grows; `f` is called
  directly where it is a value function, a pair owns an instance where `f` has state; a pair holds two bits: "a
  valid member lies below", and "waits" apart from "ran and gave none" (RED-2). Ordered form: a chain over positions.

**As built (R1b.1, hgl-compiler#3037): `map` over one or two dictionaries, `.inner` and `.outer`.**
- `wiring.map(&MAP, Join::Inner, (prices,), |inner, (v,)| ..)` gives a `Wire<Dict<K, V>>`. `inner` is a `Wiring`: `inner.outer(wire)` takes a
  connection of the graph around, `inner.key()` the key. The members' plan is made with the host's record, when all around has its place.
- What a member reads from around is a *port*: a wire, a rank and readers in the inner graph, no place and no record. One
  that no used node reads goes after its argument counts for the host's rank (TIME-2 item 3, FN-3).
  A port that only passive inputs read wakes no member (TIME-3), and the host looks at none for it.
- The host is a record of the engine's own and no `Piece`. Its turn is `gather` (who has which key, what is new for whom),
  `replace` (stop, then start), `walk_next` (one due member) and `finish` (generations, the host's next wake). The first two run
  once at one `now`, noted in the frame with all that a later step needs. `start_member` needs nothing of the others, and may be
  called while another member waits in the middle of its walk.
- "Has a live member" and "is a key of the result" are two facts. A slot is free where neither holds and no dictionary has
  the key. One at its last generation gets no member again: the key takes another slot. So does a key
  whose member stopped in this turn. The old slot and its values stay until the next cycle, and no key gets it before.
- The first member is made value by value, and its bytes before any hook are the image. A later one copies it and makes
  only the values that own memory, so `init` gives the same for the same `const`s. The slots are started in any order.
- There is no drain yet: the values of a member that stopped are dropped at the host's next turn, or with the host.
- A failure in a member leaves the host when its other due members have run (MAP-12); in a `stop` the others still stop; a panic
  leaves at once. The result is settled first and says what they wrote, but wakes nobody. The report names the node
  inside, and for each host its node and the key.
- Three intended differences from hgraph:
  1. Its `stop` still finds the entry of a key that left valid (hgl-compiler#2151). Here it is invalid (MAP-7).
  2. Its `map_`, where nothing captures the failure, ends at the first member that fails. Here the other due members run first (MAP-12).
  3. It drops a `map_` whose result nothing reads, also with a sink in its members. Here that one stays and runs (hgl_spec#643
     item 2; hgl-compiler#3016).
- Per member beside key and frame 46 to 86 bytes. A tick, a stop, and a start into a slab with room allocate nothing.

## 10. References [D 12]
**Behaviour** (`references.md` section 1 is the table of rows). A reader of a reference observes the designated
endpoint as if wired to it (END-10). Given the designation it holds, a reader gets no tick; a new one samples the
target; a flip of `switch` or `if` ticks once with the held value, also to the same connection (CTRL-13). A change from
one endpoint to another always gives the whole difference, from what the reader held before the cycle to what it holds
now, at every depth: a child of a list, a tuple or a struct that the new target lacks is removed as a key of a `dict` is;
a list's size is given only where it differs; two equal sets give a tick that names no change (CTRL-13,
hgl_spec#648, landed) [O C16, C18]. A designation is weak: when its
endpoint goes away it designates nothing, it never dangles, and a returning key is a new endpoint (END-10) [O C17]. A
selection `d[k]` binds again when the key returns or first appears (TIME-10); away and back in one evaluation is
nothing (TIME-7). Test: `examples.changed_endpoint` (CTRL-13), the 19 row tests and random graphs against the model,
pack, record; Miri: a stale designation never reaches a new occupant.
**Mechanism.** No link is ever re-pointed.
- Known at assembly (a result passed on, an alias, a field, a capture, a member's own key, the pairs of a `reduce`):
  a constant offset, no cell, no cost. That is most of today's `REF` plumbing.
- Chosen at run time (`switch` and `if` results that give an outer endpoint, `d[k]`, a `return` among inputs): the
  producer publishes a `RefSlot`; the assembler puts ONE resolver piece after the source and its candidates, below
  every reader. It holds what the reference named and showed, the watch on the target or the wanted key, and copies
  a value of 16 B or less into an ordinary endpoint: readers are plain, in any instance, and none registers. Larger
  values, collections and windows are read through. The delta after a move compares the new target with the old one as
  it was before the cycle, at every depth and only when it is read (`references.md` 4.1) [S].
- A watch belongs to a resolver or a host: a head a slot and wanted keys by key in Sched, fired from the owner's
  epilogue, 24 B, dropped by generation when met.
- The runtime's own code holds no designation of its own, and there is no registry of endpoints by name: services are linked
  at assembly, and `subscribe` is a `d[k]`. Where fixed wiring cannot do it, the fallback is a weak designation: checked at
  each use, its holder told when the endpoint goes. `mesh` is the one place expected (`references.md` 4.2).
- One resolver [S]: 6.4 ns a reader with 1,000 readers against 10.5 to 13.8 where each resolves; flat with depth; its
  state is needed by rule (END-4 at a move). It is no node and has no rank of its own, so it moves no order.
- Through a feedback the value crosses, not the designation: the far reader ticks one step later (CSVC-5) [S].

**As built (R1b.2, hgl-compiler#3040): references to scalars and to entries, in a graph and in the members of a `map`.**
- A node names with `out.name(..)` what a `ref` parameter gives (`Named<T>`: `valid`, `modified`, `get`) or an entry (`Keyed<K, T>`: `dict`,
  `at(key)`). `wiring.follow(w)` wires the one resolver of a `ref` result, and `wiring.select(d, key)` that of `d[key]`; both give
  a plain `Wire<T>`. A member takes a dictionary with `inner.outer_dict(d)`, and what a reference outside leads to with `inner.outer_ref(w)`.
- `inner.outer(w)` keeps the reference too: a `ref` parameter inside that is given its wire has what `w` follows. The port
  for it goes where nothing reads it, and is no argument of a `capture` (#5301).
- In generated code an ordinary input that is named is given to the node once more as a `Named`, and the node keeps in its
  struct which one its result follows. A wake by that input alone gives the new designation on and runs no handler (#5301).
- The value is always copied (`T: Copy`). Reading through, and the delta at a move, are later slices.
- A resolver has its record and its place in the order as a node has, after the reference and all candidates. Its readers are in
  one list: those of the value, of both, of the designation. A tick of the target wakes no follower of the designation.
- An entry that leaves ends the designation: the readers lose the value (END-4). It is no write, so the followers of the
  designation hear nothing until the next one, which then is a change (END-10).
- Each candidate occurs once per node. A forwarding input translates its candidate numbers into that list (FN-16).
  For `pick(flag, x, x)` both inputs have the same number. Distinct ports retain their own numbers.
- A followed reference's `out.last_modified()` reads the previous stamp of the resolver's designation (TIME-10, END-6).
  A change of key can leave the designation unchanged. An entry can come or go while the producer is silent.
  At teardown the resolver compares the final request with the retained designation before the producer stops.
  The hook sees completed writes, including invalidation, even when a failure interrupted resolution (ERR-5, TIME-7).
  Only the hook uses this stamp. The resolver publishes nothing and wakes no readers.
- A selected key without a value is named, and its reader is invalid; a key that is missing gives the empty designation (TIME-10, MAP-10).
- Not built: structs, lists and dictionaries through a reference, paths of more than one step, `switch` and `if`, a member that
  returns a reference, and a reference in a `mesh`.

## 11. State, timers, windows, sources
**Behaviour.** `state` keeps its value and has a first or restored one, `cache` its first at every start (TIME-6); a
scheduler holds tagged wakes, a new one under a tag replaces the pending; an `alarm`'s `scheduled()` is false in a
cycle its active input ticked (TIME-11); a window's exit makes a cycle only where a reader of it exists (END-9); a
source publishes at the times its `yield`s name (SOURCE-2 to 4, agreed as written [S]).
**Mechanism.** Cells are fields of the piece's struct; `init` is apart from `restore`. Wake state is in the node: a
`Scheduler`, an `Alarm`, or the `Wakes` of a source (section 8, 2c.1). A source is a state machine (#3579).
Its resume point and live locals lie in the piece beside `Source`, which holds one pending change and wake.
`stop` sees the fields and restart rebuilds them. The pinned `async` trial borrowed state across yields and failed `Stored`.
Counter, list and string bodies took 8/16/32 bytes and 1.51/0.95/2.30 ns per yield, against 96/112/120 bytes
and 2.21/2.79/3.25 ns for `async` (including its state and output cells, excluding scheduling).

## 12. Types: one definition, and what a new type costs [D 11]
**Behaviour.** One rule per type for equality, hash, order and text, wherever the value lies; a missing ability is
refused when the program is built; a reader with another definition of a type is refused (queue, recording). Test:
laws V1-V6 by random sequences against a model, on both targets; operand tables through C++ and Rust.
**Mechanism.** A type is ONE `TypeDef`: name, version, parts, abilities, fixed size, and the functions put, view,
text, and hash, order, parse where it has the ability. Everything else is generic over it: equality and order of
composites, delta and apply, text, record and replay, the table entry, the fingerprint, constant evaluation (the
candidates as data), the law tests, the memory report, and **one layout** (a fixed part and an aligned tail with
relative offsets) for wire, recording, checkpoint and shared memory, read in place through a bounds-checked view.

**As built: not yet one definition.** `Value` and its `TypeDef` (`types.rs`) give equality, hash, order, text and the
layout. Beside them some features keep a list of types of their own, and a new scalar needs a line in each that it uses:

| List | For |
| --- | --- |
| `roles!`, `runtime/rust/src/roles.rs` | What may lie in a frame and move between the members of a mesh, be a setting in the identity of a call (FN-3), select a `switch`, be given by a branch, and be recorded by a test. One line for each scalar |
| `scalars!`, `composite/told.rs` | The text of a scalar within a value that has parts |
| `alike!`, `composite/forms.rs` | The scalars that are the same in value code and in an endpoint |
| The names in `crates/hgl_rust/src/program.rs` | Which instances of generic nodes and graphs the target writes. Lowering has made them all; one for another type is left out. Value functions are not held to this list |

So the row "a native value type" below is the aim, not what one costs today.

| To add | The author writes | Compiler | Engine |
| --- | --- | --- | --- |
| A type in HGL (`struct`, `enum`, `impl const fn`) | HGL only | none | none |
| A native value type of a library (decimal, uuid) | `export native type`, one line per candidate, 2 to 4 lines of Rust and the candidates as functions | none wanted; its abilities follow from its candidates and one core operator for hash [O A2] | none |
| A new shape (a container with its own delta) | a rule, one Rust file (`whole`, `delta`, `apply`, stamp) | one row | that file |
Proof: three types added to a frozen prototype in 14 new files, no core file changed (`memory-types.md` 5). The
compiler's passes ask a type's facts as data: no `match` on a scalar's name in new code, an old pass moves in a pull
request of its own [S]. Text: up to 22 bytes in place; longer in one shared block with an atomic count [S].

## 13. Failures, start and stop [D 10]
**Behaviour.** A failure is (code, file and line of the operation, node, phase) (ERR-4, ERR-17.3). The run reports the
first in evaluation order: within a body the order of its forms; between nodes of one graph `seq`; a member's nodes
have their host's rank against nodes outside it; between two nodes of one rank and between members no order exists
and either report is right (ERR-17). `capture` ends the captured part: it stops and its state is gone, earlier writes
stay, and a new part starts when an input ticks again, unless `restart: false` (ERR-8, hgl_spec#645;
ruled by the owner [O C7]). `capture` of a node means `capture` of a graph with that node alone. The other members
due in that cycle may have run or not, and what they completed stands (MAP-12). Every node that started is stopped
(CRUN-6, RUN-4). Test: pack (ERR, CRUN); a seeded wrong cell names the same cycle, node and line on both.
**Mechanism.** `run` returns `Flow::Fail` with the place; value functions return it. A walk cut short is one routine:
clear the due words of the failed instance and below, run the failed piece's epilogue without marks, drain. A
`map` finishes its due members before the failure leaves it: the entries they wrote are seen in `.value`, and would
otherwise depend on the order of the members. A nested construction, start or stop failure escapes even when another
member already failed in evaluation (ERR-8). A panic in node or native code is caught once round the
walk; the run fails as an engine fault that no `capture` takes, and every `stop` runs [S]. A node whose `start`
failed is not stopped; a failing `stop` does not end the stopping; the first failure is reported.
As built (R1a.3, hgl-compiler#3026) the routine is **`Instance::end`**, for the end of a run, a failure and whoever
holds one part. It takes neither `Sched` nor the holder, but only what the `Sched` shares with every body (`Shared`, section 8), as a
`stop` may read the clock, log and use the store (2c.2, hgl-compiler#3163), and its failure is noted there. The instance uses its own number to remove its pending hints
from the shared queue without consulting the holder or any other instance. Dropping an instance also removes its hints.
The stop hooks run with the last cycle's time, and values and stamps stay until the instance is dropped (CRUN-6).
The first failure of a `stop` is returned
apart from the failure before it (`Failures`). A panic has the code `engine.panic`, the engine's own. Under
`panic = "abort"` the crate does not compile. Stop goes by
structure [S]: each graph stops its nodes in reverse `seq`, a host its members at its place.

The host of a `capture` (comment 172936 on hgl-compiler#2929):
| Point | What the engine does |
| --- | --- |
| The end | In the host's turn: finish the failed piece's epilogue (what it wrote stays, with its stamps), then stop the part as `switch` stops a branch it leaves. Pending wakes and arrivals of its sources go with it |
| The start of a new part | In the host's turn, as `switch` starts a branch: fresh image, new generation, inputs sampled |
| What wakes the host while the part is ended | A tick of any connection the part takes, also one it reads passively. The host joins those readers' lists at the end and leaves them at the new start, as for an input passivated at run time (section 8). A living part pays nothing for this |
| `restart: false` | The host joins no list. Later input ticks evaluate nothing, and the part's memory may be freed, but for the result |
| `.value` | It outlasts the part, so the host holds it, not the part's frame. The old value stays until the new part's result holds one. A collection or struct then ticks with the difference between the two, removed keys and children included (section 10). A window of a duration still loses values by age while the part is ended, so that wake is the host's. Where the result is a reference to an endpoint of the part itself, such as `t["a"]` of a `t` made in it, the host takes over the value when the part ends, with no tick (the rule text follows in hgl_spec#652) |
| `.error` | A cell of the host |
| A failing `stop` | The other nodes still stop, then the run fails |

## 14. The loop, adaptors, native code [D 4]
**Behaviour.** A native adaptor is made once an instance, its `start`, entry and `stop` run one at a time on the
graph's thread and may not block; offers and status come from any thread (CSVC-9). A value from outside gets its time at
ingress: the evaluation time of the cycle that takes it [O C14]. Back-pressure is the queue and its limits: arrivals are
bounded (`max_pending`, default 10,000) or conflated, an offer at the bound is refused or waits (CSVC-2, 10, 11). What
crosses toward the graph is a delta (CSVC-20); sockets carry bytes, pressure is a message, each direction ends with
`last: true` (hgl_std#88). Test: a connector pack (a script of offers and cycles with expected ticks) on both; pack
(CSVC) with simulated channels; live tier, path-gated: a busy graph still reads its sockets, the peer's end loses
nothing we queued, a task that wakes itself delays no cycle.
**Mechanism.**
- One turn of the loop: enter the kernel ONCE (submit, take completions; wait there only if no cycle is due and no
  task ready, until the next hint); one pass over the tasks ready when it began; fix arrivals; run a cycle if due.
- Two styles behind one `Connector<D>` and one `Io` (spawn, thread, sleep on engine time, sockets, files): a task on
  the proactor for our own network (io_uring on Linux; elsewhere the thread style until one is written); an own
  thread for a vendor's library, reached through a C interface. An offer joins the last pending arrival where they
  do not conflict; pending arrivals are fixed as a cycle begins.
- A provider is one generated trait a module (`native/rust/<module>.decl.rs`): a `fn` per value native, a type per
  native node or adaptor with `start(options, ..) -> Self`, `when(&mut self, ..)`, `stop(self, ..)`. A node's `Self`
  lies in the frame as any piece. A missing or mistyped provider fails in rustc by name (NATIVE-7). A design note
  precedes the first native node [S].
- A poll or entry that blocks cannot be interrupted: each is timed, named in the log past a setting, and a watchdog
  reports a loop that has not turned. A panic in a task or adaptor thread ends that adaptor (`end_failed`), not the run.

**By hand (#3578).** `runtime/rust/io` depends on the engine. The generated simulation carries only the engine,
test host and value rules. `Loop::kind` reports the selected backend and `fallback` gives the setup error.
Linux tries io_uring with fast poll, lossless completions and synchronous cancellation. Setup probes timed
enter and submits and reaps a NOP through the ordinary calls before taking loans. Readiness is the fallback
and the default elsewhere. `Loop::new` requires the default real-time clock. For a supplied clock use
`Loop::with_io` with waits on the same clock. Linux waits on an absolute realtime timerfd. On macOS the
kqueue carries both an absolute timer and Mach calendar change notifications. The loop rechecks UTC after
either wake, including when a full batch leaves room only for the timer (CRUN-5).
Each turn takes up to 64 completions by default. An early batch waits for admission. A source
takes it from `Inbox` when walked. The caller lends a socket handle per direction and a buffer per transfer and
gets them back even on error. Admission disables linger. A cleanup error is reported separately from bytes
transferred. `Loop::report_to` receives named slow polls and task panics. Channels, native adaptors and their
stop deadlines remain open.

## 15. Services
**Behaviour.** `feed`, `subscribe`, `request`, `publish` serve any number of clients at any depth; equal keys share
one stream; no member sees another member's send of the same cycle; a fed-back delta arrives one smallest step later
(CSVC-5); a request has one response and a time-out in evaluation time (CSVC-15 to 17, 25, 26); removing a client
cancels its requests (CSVC-36); a late client samples (SVC-37). Test: pack (SVC, CSVC), record.
**Mechanism.** Per service instance: books, ONE gather node and ONE post node; a client is two pieces, send and
receive. The `Instance` of the graph owns the books of its services until it ends or is dropped; `RunState` has them
only while that instance is walked. `ServicePlan` ranks post before every host that holds a client and gather after
them. A send appends `(client, change)` through `Cx`; gather folds the list once a cycle into the `keys`, `requests`
and `publish` deltas (10,000 members calling in one cycle make one tick); post routes each answered key to its client
and wakes it up its chain of hosts, O(answers). `feed`: every client links the adaptor's endpoint. `subscribe`: a
designation of the key's slot and a watch, exactly as `d[k]`. The request book holds the deadlines and one hint; ids
are run counters.

## 16. Between processes [D 3, 5]
**Behaviour.** One writer a link; within a link, order, and a writer's cycle is one frame, never half. Not promised:
equal evaluation times, an order between two links, cycle counts. A late or restarted reader first ticks once with
the present value; a writer that dies gives `failed`, values stay valid; another definition of the type is refused at
open, naming both. Back-pressure is a message, never a hidden block. Test: the service bench's 19 tests as the
link's pack; two processes in the live tier; kill tests and mutants of the queue.
**Mechanism.** A link is frames `[kind][epoch][writer's time][body]` of kinds IMAGE, DELTA, END, over TCP or the
shared-memory queue, in the one layout; a delta is read where it lies after one check, and a key is copied only
where the result does not hold it. In HGL a link is a pair of adaptors over generic channels from a library `link`;
HGL names it, and the run's configuration has its address [O A3]. The queue is a log, not a ring: append-only segments that every process maps, each reader its own position,
so a committed frame never changes and a `&T` to it is sound; `retain: n` on tmpfs is a live link, `retain: all` on
disk is the recording. The reader's connector polls through the loop.

## 17. Record, replay, checkpoint, operations
`record` and `replay` are core's HGL; the engine has its own for scalars until slice 3 and one case then runs both.
The engine's `replay` (R2.2, hgl-compiler#3098) is one node, generic over the type, with no input. Its `const` is the list of cells,
each the time since the start and the value; `_` is no cell. In `start` it asks for the wake of the first, and with each value it
publishes for that of the next: one hint, no allocation in a tick, no wake for an empty list. The list is `Cells<T>`, the one
`Stored` type that owns a list for a `const`; the plan holds it and drops it.
The test host observes the graph result through a scheduled dependent node
(CEVAL-4, CEVAL-6). On a failed cycle, the record keeps a cell if that node ran
before the failure. Graph rank and wiring order within a rank determine which
runs first.
Every input not fixed by T passes the tap, which can log `(T, channel, count taken)`: a real-time run replays over
that log and the kept queues. A checkpoint is kept possible (`init` apart from `restore`, all named by path), not
built. Operations: static descriptions, a status page and an event ring written by the graph thread, in the walk only.

## 18. Tests against hgraph [D 2, 3]
1. **Pack** on `--target hgraph|hgl-rust`; per target a list of cases not yet passing, each with its slice;
   a listed case that passes is an error, so the list only shrinks.
2. **Record**: every test also runs in record mode and the records of both targets are compared; where no order
   exists either is accepted; a difference is hgl-rust's fault until a rule is quoted. Where hgraph and a rule differ,
   hgl-rust follows the rule and the case goes on the list of differences (OPEN.md part D) with its program. The owner
   validates each case before it counts as settled, since the rule may be the bad one [O C13].
3. **Reference** [S]: a trial for scalars, in tests only; no slice waits for it; kept after stage 2 only if it found faults the comparison with hgraph missed.
4. **Laws and random programs**: nightly, differences reduced and filed by signature.
5. **Count** and **bench**: section 2, per slice, on the baseline programs and the many-member workload.

## 19. Where the studies differed, and what is taken
| Point | Taken | Not taken | Why |
| --- | --- | --- | --- |
| Per slot | `memory-types`: one word (marks, generation, hash) and lazy clearing | `engine-core`: a time per key and a generation, 12 B | 8 B, no rehash at growth, an entry stamp left out only under condition 2; the only layout proven by laws with planted faults. Its debt, 2 to 6 times a plain map a tick, has named mends and a budget in slice 3b |
| Small stores | May move up to 64 slots | Chunks that never move from the first slot | A member with small collections is costs 2 and 3; nothing holds an address; only a `Table`'s blocks move |
| Shared text | An atomic count | A count without atomics | Decision 17 keeps a parallel runner possible, which reads one parent from several threads |
| Stamp | 64 bits behind `In`/`Out` [S] | `scale`: 32 bits in runs from slice 1 | A re-base is a pass in a design with none; narrowing later is the emitter's change |
| Timers | One queue, hints grouped by time | `scale`: buckets per host | Measured: a burst 4 ns a hint; one fact, one place |
| Generation | Raised in the writer's epilogue, only for a slot that ends removed | At the free; at once | A read through a designation in the stop cycle says invalid; remove and set again in one evaluation ends no reference |
| Stop order | By structure | `engine-core`: sort by `start_no` at the end | Decision 17: members have no order; hgraph does it, so records agree; no sort of millions |

All rows are agreed [S]; the slot layout with five conditions: (1) the generation as above, a slot at its last one is
never used again; (2) every output another crate can read keeps its entry stamps; (3) before 3b.1 the laws also cover
a key with no value, `invalidate` of an entry and of a collection, the negative stamp, a whole write, lists and structs
with a stamp a child; (4) more than 16,777,216 members works or fails by name; (5) a member's frame never moves.

## 20. Three programs through the design
**T1. A chain with `state`**: `tracked(ticks(n))` read by `check` (`bench.scalar`).
1. Lowering: three `Node`s; `tracked` has cells, one handler, `required` valid; the wiring names three steps.
2. Emitter: three pieces, each a struct and `run`; `Tracked { count: i64, mean: f64, high: i64 }`, its output beside it.
3. Start: the wiring calls the assembler three times: `seq` 0 to 2, structs placed in a row, three `Record`s, one
   frame; `init`s, `start` hooks in `seq` order. Count: allocations independent of the chain's length.
4. Cycle T: the source's hint fires and sets its due bit; its `run` writes `out`, `Flow::Ran`; the engine marks
   `tracked`; its prologue sees the input's stamp == `now`, updates cells, publishes; `check` likewise.
5. An overflow in `tracked`: `Flow::Fail` with the place of the `+`; stops in reverse `seq`. Fits; one call a node (21).

**T2. `map` over a dictionary, a `switch` inside that returns a reference**: `map(pick, sides, bids, asks)`,
`fn pick(side: i64, bid: f64, ask: f64) -> f64 { switch side { case 0: { return bid } default: { return ask } } }`.
1. Lowering: `pick`'s template has ports key and three split inputs, each with facts value or designation; the
   `switch` is a host with fixed branches; each branch returns a port: the template's result is "returned".
2. Start: the root plan holds the `map` host; `pick`'s plan is assembled once; the branches lie in the `switch`'s struct.
3. Key "a" enters at T: pass 1 counts it; pass 2 takes slot s, copies the image, runs `init`s and hooks, `started`;
   pass 3 walks the member. No bind: the split inputs are links that lead up, and the host knows the slot in each dictionary.
4. The `switch` reads `side`, selects branch 0 (fresh, new generation) and publishes a `RefSlot` naming
   `bids` entry `(s', gen)`. The member's result is returned, so the `map` host is the resolver for entry s: it
   watches `bids` slot s', copies the `f64` into the result column, ticks entry s (sample).
5. `bids["a"]` ticks later: `bids`' epilogue fires the watch into the host's inbox with s; the host copies and puts
   s in the result's `touched`: `delta_value(r)` holds "a" only. Cost: 10 to 26 ns a member a tick.
6. `sides["a"]` becomes 1: branch 0 stops, branch 1 starts, the `RefSlot` names `asks`; the host moves its watch
   and entry s ticks with the held ask (CTRL-13).
7. "a" leaves `bids`: the join is `.inner` by default (MAP-5), so the member stops. Under `{join: .outer}` or `keys`
   it lives on: entry s is invalid and in `removed`, "a" stays in `keys(r)`; the host binds again when "a" returns.
Findings: a member that returns a reference makes its key tick with what it designates [O A4], a rule text to write; the per-entry resolver state is 24 B
a watch against cost 3 and must be in the `map` slice's count; the reference tests so far ran in one instance only.

**T3. A TCP or shared-memory adaptor feeding typed values into a service**: a native adaptor serves a channel of
bytes; an HGL adaptor frames and decodes `Tick`s and serves `export feed ticks() -> atomic<Tick>`; clients call it,
some inside `map` members.
1. Lowering: `ServicePlan` ranks the channel's reader, the adaptor's nodes, post, the hosts holding clients, gather.
2. Start: nodes start in rank order, then the native adaptor's `start` with its `Connector` and `Io`: a proactor
   task for TCP; for shared memory the queue is opened with the definition's text, another one is refused.
3. Bytes arrive: the task offers `Data { bytes, last }`; the offer joins the pending arrival; the loop's wait returns.
4. Cycle T: pending arrivals are fixed and moved into the channel's reader (lowest `seq`), which publishes the delta;
   the tap may log `(T, channel, count)`; framing and decoding (HGL in std) publish `Stamped<Tick>`.
5. Clients: at the root an ordinary subscriber of the adaptor's endpoint; inside a member a capture, a link that leads up: the
   host is the subscriber and marks its members that read it; a late member samples it in its first cycle.
6. A `subscribe quotes(symbol)` client in a member: its send piece appends its key; gather folds once; the adaptor's
   `keys` ticks one step later; the client reads its slot by a designation and a watch.
7. Shared memory, typed: the frame is a DELTA in the one layout; the reader's node reads fields where they lie and
   copies into its own endpoint what must outlive the cycle.
Findings: a feed read by every member wakes by number of members (measured in slice 6b); the shared bytes block needs
the socket design's pool in the one layout; the proactor is Linux only; no rule lets a client call another run.

## 21. Not agreed, and later
- **Merging nodes of one graph into one piece is not agreed** [S]. The order by rank is promised and visible: a
  failure, a logged line, and the store (what one node `put`s, a node of higher rank sees in the same cycle, CAP-6).
  Merging along a path measured 6.4 against 36 ns a warm node; no figure of it is a target. The architect's note asks
  how much can be merged unseen (nodes that cannot fail, log, touch the store or call native code); only if that is
  too little does it go to the owner. The contract speaks of pieces from R1, so no answer rebuilds generated code.
- **Threads in a graph** are later [D 3]; kept possible: no global state but the three counters (section 5), `Send + Sync` values, every effect through `Cx`, members independent.
- **`mesh`** [O C12] was left out of version 1. The engine now has it wired by hand (`host/mesh.rs`; #3857, #3903, #3904),
  and the target does not write it yet (#3905). Its members read each other in one cycle, so their ranks change while
  the program runs. `dynamic-children.md` section 5 says what stays as it is and what is added.
- **Not designed:** users' observers (no rules in core), a window through a feedback, giving chunks back and slab compaction,
  a memory budget a run.
