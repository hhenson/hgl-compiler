# A node IR for the HGL compiler, version 2

**Agreed by the architect with corrections, 25 Dec 2026** (comment 170278 on hgl-compiler#2929); the corrections are entered
here and marked [S, 170278]: `Guard::Valid` lists all a handler requires, in written order; K1 is out, the assembler gives
`seq` and pieces at start; `Argument.hold` is not stored; `Origin`, `Work::Source` and `Work::Provided` come with their
slices; `Reach::Candidates` and `Use::Move` wait for the compiler. Merging nodes into one piece is not agreed (section 4).
Version 1 is `node-ir-v1.md`. This version mends it after the blind review (`reviews/carbon.md`, 13
findings, answered in `reviews/carbon-answers-node-ir.md`), the earlier review (`reviews/node-ir.md`), the architect's rulings
on hgl-compiler#2929 (comments 168003, 168055, 168463, 168938, 169675), `engine-core.md` version 2, `references.md` and the
gaps G1 to G13 of `hgraph-patterns.md`.

Read at compiler `1ffba3f61`, which pins spec `1d946aa6` and core `2b5f4c60`; core's rules were read at `5c2b628`; ERR-17 as
hgl_spec#638 landed it. Nothing was built or run. File:line is under `crates/hgl_hgraph/src/emit/` unless a crate is named.
Labels: **[D]** decided by the owner, **[S]** settled by the architect on #2929, **[P]** proposed here, **[O]** open.
"(inferred)" marks what no rule or line states.

## 0. What binds
- **[D] One failure.** A run reports the first failure in evaluation order, with file and line, the same on every target
  (ERR-17). Where no rule gives an order, either is right (ERR-17.2).
- **[D] No context** as hgraph has it. The IR has no ambient value: captures of a function written in place, `feed` and
  defaults cover it.
- **[D] Behaviour is fixed, mechanism is free.** The IR states what a program does, never how hgraph or the engine does it.
- **[D] A nested graph runs inside its host node, at that node's rank.** A branch, a `map` member, a `reduce` step and a
  captured graph are graphs of their own; their ranks are not seen outside. The order between the members of one `map` is the
  implementation's, never promised, and members may run in parallel. **The IR keeps a rank only inside a graph, and no fact in
  it may rely on one member seeing another's effects in the same cycle.**
- **[D] References from the start; a new type is cheap** (decisions 12 and 11 of the design's README).
- **[S] The shape.** A tree with facts; one form of value code for nodes, value functions, tests and a graph's ordinary values;
  `Typed` holds what is not lowered yet; no second printer; a fact is stored with the change that first reads it; C++ is
  compared with its temporary numbers. N0 passed (42 cases): no explicit holds. Slices N1 to N5 stand.
- **[S] 169675.** A node's inputs hold only conversions that cannot fail (ERR-15's table). hgl-rust never builds a child on
  selection: a child is made from what wiring laid out (FN-3, FN-9).

## 1. Rules of the IR
1. **A form says what is fixed before what.** No temporaries are stored. Section 3 gives the order for each form; both
   emitters obey it, each in its own way.
2. **A step is whole.** A `Publish`, a `Set` and a `Call` evaluate their operands, then check, then act. A failure before the
   act leaves nothing of it behind (ERR-5: "No success output is written; completed effects stand").
3. **An operation that may fail or change is evaluated where it stands**, in its phase (ERR-9). Nothing is hoisted or folded
   across a guard, a handler or a phase.
4. **Every operation that can fail has its place** (`at`), by ERR-17.3. Section 4.
5. **No form names a single type.** A form names a role (a member, a child chosen by a value, a change, a question); the
   type's definition answers what that is for it. Section 5.
6. **A field's meaning is fixed here, before its slice.** A slice adds a field or a variant; it never changes the value or
   the meaning of one stored earlier. Section 10.
7. **What answers hgraph or C++ stays in `hgl_hgraph`.** Section 9.

## 2. The types
Names are the architect's (168003 as corrected); what this version adds is marked `+`.
```rust
// One Node for each node, each generic instance (GEN-2) and each set of inputs taken in another form (ERR-15)            [S]
pub struct Node     { pub of: NodeId, pub at: Location, pub origin: Origin,        // + Origin: Written | Lifted (FN-6) | Native (NATIVE-3); each comes with its slice
                      pub locals: Vec<Local>,                                       // name, ty, Role: Setting | Input | Out | Cell | Injected | Held | Plain
                      pub settings: Vec<Setting>, pub inputs: Vec<Input>, pub output: Option<Output>,
                      pub cells: Vec<Cell>, pub injected: Vec<Injected>, pub timer: Option<Timer>,
                      pub checks: Vec<Check>, pub start: Block, pub work: Work, pub stop: Block }
pub struct NodeId   { pub declaration: DeclId, pub instance: Option<InstanceId>, pub reads: Option<usize> }
pub struct Input    { pub local: LocalId, pub ty: Type, pub reference: bool,       // FN-16: the node sees the reference, never its target
                      pub active: bool, pub switched: bool,                         // a handler subscribes (TIME-4); a hook turns it on or off (END-11)
                      pub required: Demand,                                         // node-wide (TIME-4)
                      pub reads: Vec<Convert>,                                      // ERR-15's table only: none can fail
                      pub fallback: Option<Value>,                                  // lifted: bound while the input is not valid (FN-11)
                      pub uses: Uses }                                              // + what the body asks of it, whole or of a child
pub enum   Demand   { None, Valid, Whole }                                          // + `Whole` for `AllValid`: see below
pub struct Output   { pub ty: Type, pub reference: bool,
                      pub writes: Count,                                            // None | One | Many actions on a path, an `invalidate` counted
                      pub clears: bool, pub read: bool, pub asks_before: bool,      // + see below
                      pub follows: Vec<Follow> }                                    // + Follow { root, steps, how: Logical | Sampled } (FN-16)
pub struct Cell     { pub local: LocalId, pub ty: Type, pub kept: Kept, pub first: Option<Value>, pub at: Location }  // + Kept: State | Cache
pub struct Check    { pub at: Location, pub written: String, pub code: Code, pub holds: Value,   // + `written`, `on_false`
                      pub reads: Vec<LocalId>, pub on_false: OnFalse }              // OnFalse: Fail | GiveErr (FN-20)
pub enum   Work     { Handlers(Vec<Handler>), Source(Block), Provided(Hooks) }      // + Provided: a native node's hooks, body not seen; Source, Provided come with their slices
pub struct Handler  { pub at: Location, pub selects: Selects, pub guards: Vec<Guard>, pub body: Block }  // + Selects: Every | Named(..) | None
pub enum   Guard    { Woken(Wake), Valid(LocalId), Modified(Vec<LocalId>), Holds(Value) }
// Valid: one for each input the handler requires, in written order, also those in `required`               [S, 170278]

// Value code: one form for hooks, value functions, tests and a graph's ordinary values                                    [S]
pub struct Function { pub of: FunctionId, pub at: Location, pub locals: Vec<Local>, pub parameters: Vec<LocalId>,
                      pub captures: Vec<(LocalId, Bind)>, pub checks: Vec<Check>,   // + captures (FN-14); checks (FN-20)
                      pub raises: Raises, pub reports: Reports, pub body: Block }   // + Raises: Fails | GivesErr (ERR-5). Reports: Own | AtCall (ERR-17.4)
pub struct Block    { pub statements: Vec<Statement>, pub value: Option<Box<Value>> }   // a block may be a value (CTRL-10)
pub struct Statement{ pub at: Location, pub kind: StatementKind }
pub enum StatementKind {
    Let { local: LocalId, bind: Bind, value: Value },         // Bind: Own | Refer | Copy | + Endpoint (ERR-14)
    Var { local: LocalId, value: Option<Value> },             // CTRL-11; + a name that a `switch` case binds for later (UNIT-12)
    Set { place: Place, value: Value },                       // EXPR-3
    Do(Call),                                                 // its value is dropped (FN-7); `x += v` is the call of its identity (EXPR-18)
    If { cond: Value, then: Block, otherwise: Option<Block> },
    Switch { on: Value, cases: Vec<(Vec<Constant>, Block)>, otherwise: Otherwise },  // + Otherwise: Default(Block) | Covered | Unmatched
    For { binds: Vec<(LocalId, Bind)>, over: Over, body: Block },                    // + Over: Values(Value) | Range { from, to } (EXPR-16)
    While { cond: Option<Value>, body: Block },               // no condition: in a source only (SOURCE-4)
    Publish { to: Place, change: Change },                    // `to`: `out` or a place in it (TIME-7)
    Activity { input: LocalId, on: bool },                    // END-11
    Leave, Give(Option<Value>),                               // a hook's `return`; a value function's (FN-7, CTRL-5)
    Yield { time: Value, change: Change },                    // SOURCE-1
    Assert { holds: Value }, AssertRaises { code: Option<Code>, body: Block },       // + a test's own statements (TST-4, TST-10)
    Wires(usize),                                             // + value code of a graph whose block wires: its steps in the Graph IR (FN-3)
    Typed(Box<hir::Stmt>),                                    // not lowered yet
}
pub enum Change     { Whole(Value), Delta(Value), Arrive(Value), PassedOn(Place), Designate(Place), Clear }
pub struct Value    { pub at: Location, pub ty: Type, pub kind: ValueKind, pub fails: bool, pub changes: bool }
pub enum ValueKind {
    Literal(Constant),                                        // a module constant and an enum member too (UNIT-13, TYPE-7)
    Read { of: Place, read: Read },                           // a local, a setting, a cell, an input, `out`, or a part of one
    Ask { question: Question, of: Place },                    // Valid | AllValid | Modified | LastModified | IsActive (TIME-9)
    Woken(Wake),                                              // `scheduled()` and `modified([])` read as a bool (TIME-3, TIME-9)
    Endpoint(Place),                                          // + an endpoint that is not read: held by a `let`, lent to a call (ERR-14)
    Take { of: Box<Value>, how: Taken },                      // a `T?` or a result read as its T. Taken: Value | Proved | + Error (ERR-3)
    Test { of: Box<Value>, is: Tested },                      // + Null | Ok | Err (ERR-3, ERR-12)
    Same { left: Box<Value>, right: Box<Value>, negated: bool },  // + `==` the language keeps: with null, of `any`, a `T?` with a T
    Convert { of: Box<Value>, to: Type },                     // + never fails: widening and the like (below)
    Not(Box<Value>), And(Box<Value>, Box<Value>), Or(Box<Value>, Box<Value>),        // lazy (EXPR-6)
    If { cond: Box<Value>, then: Block, otherwise: Option<Block> }, Do(Block),       // CTRL-10
    Call(Call),
    Make { parts: Vec<(Slot, Value)> },                       // + Slot: Member(usize) | Next | Keyed(Value); the type builds it
    Collect { binds: Vec<(LocalId, Bind)>, over: Over, entry: Box<Value>, size: Option<Constant> },  // + EXPR-17
    Part { of: Box<Value>, part: Part },                      // + a part of a value that is no place: `f(x).bid`
    Run(RunId),                                               // + a test's `eval`, trace and comparison: the run plan's (N5)
    Typed(Box<hir::Expr>),
}
pub struct Place    { pub root: LocalId, pub path: Vec<Part> }                      // the root's Role says what it is
pub struct Part     { pub at: Location, pub step: Step, pub reach: Reach }
pub enum   Step     { Member(usize), At(Box<Value>), Present }                      // + a child the type names; one a value chooses; through a `T?`
pub enum   Reach    { Stored, Candidates { get: Target, set: Option<Target> } }     // + GEN-20d to f
pub struct Read     { pub what: What, pub form: Form, pub guard: Guarded, pub take: Use }   // + all four
// What: Value | Delta | Left.  Form: Plain | Nullable | Result (ERR-14).  Guarded: Proved | Admitted | Checked.  Use: Lend | Copy | Move.
pub struct Call     { pub at: Location, pub target: Target, pub arguments: Vec<Argument>, pub text: Option<Text> }  // + text (FMT-3, FMT-5)
pub enum   Target   { Operation(OperationId), Function { declaration: DeclId, instance: Option<InstanceId> }, Anonymous(Box<Function>) }
pub struct Argument { pub parameter: usize, pub value: Value, pub pass: Pass }   // in written order (EXPR-2); no `hold` [S, 170278]
pub enum   Pass     { Value, Copy, Place, CopyBack, Endpoint { writes: bool } }     // + Endpoint (TIME-9, FN-15)
pub enum   Hold     { No, InTurn, AsValue }                                         // not stored: one function in lowering answers it, also for a `Make` or a `Set`

// A graph or a child graph, as start-up and its host make copies of it. Its wiring is the Graph IR's `Graph`.
// [S, 170278] `placed`, `Placed.seq` and `pieces` are made at start by the assembler, not stored by the compiler: a graph's
// nodes can depend on a launch constant. The IR holds what is known for each step of the wiring.
pub struct Template { pub graph: GraphId, pub checks: Vec<Check>,                   // a graph's `expect`, checked where it is built (FN-20)
                      pub placed: Vec<Placed>, pub pieces: Vec<Range<u32>>,         // at start; one node a piece (merging: open)
                      pub ports: Vec<Port>, pub result: Gives }
pub struct Placed   { pub what: Placing, pub seq: u32, pub at: Location,            // Placing: Node(NodeId) | Host { step, children, fixed }
                      pub given: Vec<Given>,                                        // per setting: Known(Constant) | AtStart(Operand)
                      pub links: Vec<Link>, pub readers: Vec<Reader> }              // per input: Direct | ByReference; who reads which part of the output
pub struct Port     { pub role: PortRole, pub ty: Type, pub value: bool, pub designation: bool }  // PortRole: Key | Member | Accumulator | Capture
pub enum   Gives    { Nothing, Made(u32), Passed(Operand) }                         // a node of this graph writes it; an endpoint or a reference passed on
```
- **`Demand::Whole` [S, 170278], said plainly: it replaces the settled `AllValid`.** A `when` header never sets it: `all_valid` "is a
  condition of the handler ... and sets no admission" (TIME-3), so it is a `Guard::Holds(Ask AllValid)`. `Whole` is what a
  lifted input and an `expect` line's read need: the input can be read whole, at every depth (FN-11, FN-12, FN-20). The
  question `AllValid` is one level deep (END-7). For a written node `required` is `None` or `Valid`.
- **`required` [S, N1]** is TIME-4's aggregate: what every handler that can run requires, less what an `expect` line does
  not read (FN-20); with no such handler, nothing. References are in it from the first day: a `ref` input that holds no
  reference holds back no default admission (TIME-10; references.rs:140). A handler's `Guard::Valid`s list
  everything it requires, in the order written, also what `required` holds [S, 170278]: `when modified(side) && valid(b, a)`
  prints `b` before `a`, and an emitter leaves out what the node has already asked. N2 adds that program (`pick`, in the
  comment) to the goldens first. Where an input has a `fallback`, `required` applies only while the input is valid. Where hgraph cannot ask the aggregate before `eval` (a result
  that follows an input, references.rs:286; an input that may be lost, nodes.rs:773; the watch of #2157), the C++ emitter
  tests it in `eval`: its own choice, and no part of the IR.
- **Lifted [S, slice 2].** `required` is `Valid` or `Whole`, by the type. With a `fallback` an input that is not valid binds
  it; one that is valid and not whole holds the node back, fallback or not (FN-11).
- **`Handler.selects` [P]** is the header's `modified` selector: every input, the named ones, or none (`modified([])`). In a
  handler that selects none, `modified([])` in the body is `Literal(true)` (TIME-3); lowering writes that, and a `Typed`
  body is printed with it (scheduling.rs:237).
- **`Cell` [P].** An initialiser stays on its cell; it is not a statement of `start`. Section 3 gives the order.
- **`Check` [P]** stands on every callable that may have `expect`: a `Node`, a `Function`, a `Template`. `written` is the
  failure's message after "expect " (FN-20). `on_false` is `GiveErr` in a value function that gives a `result<U, error>`.
  A node's line with no `reads` is checked as the node starts; any other in each evaluation.
- **`Output` facts [P].** `writes` counts the actions a path can make, an `invalidate` among them, so `out = v` and then
  `invalidate(out)` is `Many` (END-4, END-5). `clears`: an `invalidate` of `out` or of a place in it stands in the node, so
  a write checks `value.write_after_invalidate` and the state before the evaluation must be kept (TIME-7). `read`: `out` is
  read as a value or lent, anywhere (TIME-7). `asks_before`: `last_modified(out)` is asked; it is the time before the
  evaluation (END-6). `follows`: each endpoint a `ref` result can designate, as a root and the kinds of its steps;
  `Logical` for an input or a child path, `Sampled` for a whole `ref` input (FN-16).
- **`Uses` [P]:** for the whole input and for each child path the body names: value, delta, left, modified, valid,
  last-modified, lent. An engine keeps only what is asked; hgraph derives its observers from it (section 9).
- **`Convert`** holds what the analyser inserts and cannot fail: `i64` to `f64` (EXPR-5, NUM-1), a T or a result as a `T?`
  and a T as a result (ERR-15's table), a list of structs as a list of their parent (OPS-6), a `delta<V>` where a
  `delta<V?>` is expected (TYPE-16). `Take` holds what can fail (`Value`), what the analyser proved (`Proved`), and the E
  of a result proved to be an `err` (`Error`).
- **`Read` of an endpoint (ERR-14).** `what`: its value, its delta, or what left a window (`removed_value`). `form`: what
  the place expects, so a miss fails (`Plain`), is null (`Nullable`) or is an `err` (`Result`). `guard`: `Proved` by a
  dominating guard (TIME-4), `Admitted` where `all_valid` of the parent admits it, so an optional child that is not valid
  reads null and a child the parent does not hold still fails (TIME-9, END-7, END-8), or `Checked` when it runs. A read of
  an ordinary place is `Value`, `Plain`, `Proved`.
- **`Use` [P]** is on the read, not on the binding. `Lend`: the value is only looked at by what takes it. `Copy`: it is
  kept (bound, set, made part of, given, published, yielded, captured) and its source lives on. `Move`: it is kept and this
  is the last use of a local that owns it. The C++ emitter ignores `Lend` and `Move`. `hgl_lower::copies` has no last-use
  pass today; until one exists every kept read is `Copy`, which is right and may copy once too often.

## 3. Order: what each form fixes
| Form | Order | Rule |
| --- | --- | --- |
| `Call` | Arguments in the stored order, which is the written one; defaults after them, in parameter order. The index values of a `Place` argument in their turn. The place is looked up after the last argument; a miss fails then. The call. Write-backs in parameter order | EXPR-2, EXPR-13, FN-15 |
| `Hold` | `No`: may be nested, in any order: nothing can show. `InTurn`: bound before the next argument is evaluated. `AsValue`: bound as a value of its own, since a later argument can change what it read. Arguments are held where one changes, a place has steps to hold, or more than one may fail (calls.rs:716) | EXPR-2 [S] |
| Compound assignment | `Do(Call)` of the identity: the place's index values, the options in written order, the right operand, then the candidate reads the place. On `out`, the place is `Pass::Endpoint { writes: true }` | EXPR-18, ASG-5 |
| `Set` | The place's index values, the value, then the place is looked up, once, and written. A miss or a null on the way fails at the look-up | EXPR-3, EXPR-7, GEN-20g |
| `Reach::Candidates` | `get` into a temporary, the change, `set` back, the innermost first. A failure anywhere: no write-back | GEN-20e.3, GEN-20f.1 |
| `Pass::CopyBack` | Copied in, written back in parameter order, on a failure too: "no change it had made is undone" | FN-15 |
| `Publish`, `Yield` | The change's value, whole. Then its check against the output (`value.write_after_invalidate`, a position past the size). Then the write: all of it or none. `Yield`: the time once, then the payload once, then the target is checked | ERR-5, TIME-7, TYPE-16f, SOURCE-2 |
| `Let` with `Bind::Endpoint` | The index values at the `let`. Nothing is read and nothing fails there. Each later read is checked where it stands | ERR-14; endpoints.rs:116 |
| `Switch`, `For` | `on` once; `over` once, before the first pass | CTRL-6, CTRL-17 |
| `And`, `Or`, `If`, `Do` | Lazy; forms, never calls | EXPR-6, CTRL-10 |
| A node's start | Each `State` cell: its restored value, else its `first`. Each `Cache` cell: its `first`, at every start. The checks that read no input. Then `start`. A failure of any is of the phase "start" | TIME-6, FN-20, TIME-5 |
| A node's evaluation | The checks that read an input, in order, each where every input it reads is `Whole`. Then the handlers in order; a body that ends with no `Leave` lets the next be tested | FN-20, TIME-3 |
| A function's call | Its checks, in order, before its body | FN-20 |

A `Make` under a `Publish` may be written part by part only where no part after the first can fail and the change needs no
check as a whole; then nothing differs. Version 1's example c did it with a part that may fail: withdrawn.

## 4. Failures
- **What can fail.** A `Literal` of a zone (LEX-12) and a constant read that checks one (UNIT-13); a `Read` that is
  `Checked` (`value.unset_read`); a `Part` or a `Place` step (`value.index_out_of_range`, `value.missing_key`,
  `value.null`, a native property); a `Take` (`value.null`, the result's error); a `Make` of an enum from a value
  (`enum.no_member`) or of a set or a dictionary whose key may hold `any` (`key.unstable`); a `Call`; a `Check`; a `Switch`
  that is `Unmatched`; a `Publish`; a `Yield`. A `Make` of a delta does not fail: "the write that publishes it fails"
  (TYPE-16f). HGL has no `raise`.
- **The place (ERR-17.3).** `Value.at` is the operator's symbol, the name a call calls, the index; for a `Take`, where the
  expression read begins. `Statement.at` is where the statement begins. Lowering writes these once; no emitter chooses.
- **Core is one operation (ERR-17.4).** A failure inside a `Function` with `reports: AtCall` is at the call outside core
  that led to it. A function a program gives to core is `Own`.
- **A node with no operation of its own (ERR-17.5):** a native node and a lifted call of a native or of core fail at
  `Placed.at`, the first of the equal calls in wiring (FN-3).
- **A check (ERR-17.3)** fails at the call it is checked of, and the report names `Check.at` as well.
- **A failure** is (code, place, a second place for a check, node, phase). The phase is where the block stands: `start`
  with the cell initialisers, a handler or a source's body, `stop`, a graph's building, a test, an application. What raising
  means there is the owner's: the node fails, the source fails, the phase fails, a function with `GivesErr` gives its E
  (ERR-5). So no `Take` repeats `hir::Raise`.
- **The first (ERR-17.1, .2).** Within a body, section 3's order. Between the nodes of one graph, `seq`. Between two nodes
  of one rank, between a host's members, and between a nested graph's nodes and the nodes outside its host, no order
  exists: either report is right, and a comparison of targets accepts either.
  Ruled (170601): a member's nodes have their host's rank against the nodes outside it (ERR-17 as signed off in hgl_spec#641); the rest stands.
- **A piece is one node; merging is open [O] (not agreed, 170278).** Rank orders the nodes of one graph (TIME-2), and a
  failure or a logged line shows it. Printing a run of consecutive `seq` into one function never reorders them; which other
  nodes may be merged unseen needs a note (engine-core 2 says what it must show). Until then merged figures are no target. Version 1's fusing by `pure` and `ticks`, which moved a body to
  another rank, is withdrawn.
- **Withdrawn: `varies: AtStart`.** `100 // d` in a handler fails in "evaluate", where it stands, or not at all (rule 3).

## 5. Types: what a definition answers [P]
The IR holds a `Type` and asks one record a type, made from the type's definition. Nothing else knows a type's kind.

| Asked by | The definition answers |
| --- | --- |
| `Step::Member`, `Step::At`, `Follow.steps` | Its children: none; named members, each optional or not; or children chosen by a value of a key type, counted from the end or not, growing or not, and the code of a miss |
| `Change::Whole`, `Delta`; `Read Delta` | Whether it publishes whole, and its delta type (TYPE-16) |
| `Change::Arrive`, `Read Left` | Whether values of another type arrive in it and leave it (TYPE-11) |
| `Demand::Whole`, `Ask AllValid`, `Guarded` | What a whole read needs, and what `all_valid` of it means (TIME-1, TIME-9, FN-11) |
| `Use`, `Bind`, `Pass` | Copied as bits, copied deep, or never (a native handle, NATIVE-6) |
| `Same`, a key, a trace | Equal, hash, order, text |
| `Make` | How parts become a value: by members, by entries in turn, by pairs |
| `Yield.time` | Relative or absolute (SOURCE-2) |

- **No IR enum has a variant a type.** Version 1's `Shape`, `Designated`, `Forms` and `Step::{Field, Position, Index, Key}`
  are gone; `hgl_lower::nodes::Designated` becomes a path. A counted test holds `match` arms on `Type` at 0 in the IR's
  lowering and in the Rust emitter's node code, outside that record.
- **A scalar-like type** (decimal, uuid, a native handle) adds its record and its rows in the checked list of operations
  (N4a). No IR form, no arm in either emitter's node code.
- **A type with children or with members** adds its record: `Member` and `At` already name its parts.
- **A new kind of change**, as an arrival was, costs one `Change` and one `What`, an engine part and an emitter part.
- Today's cost: `type-cost-today.md`. Sites this removes from a new type's path: `copies.rs:816` `by_value`,
  `keyed.rs:77`, `:140`, `nullables.rs:62`, `:81`, `structs.rs:182` (deny-lists that pass a new type by default).

## 6. Templates: children, references, order
- **The wiring is the Graph IR's**, unchanged: `Step` (`Wire`, `KeyedMap`, `Reduction`, `Selection`, `Each`, `Evaluate`,
  `Choice`, `Block`, `Reserve`, `Leave`), `Wired`, `Operand`. Its ordinary values (`Evaluate.statement`, `Ordinary.value`,
  `Operand::Value`) become `Statement` and `Value`; an `Inside` is a `Wires`. `Wired::Read.reads` hold `Convert`s.
- **`seq` [D, S]** is the order of evaluation, of the due set and of failures inside one graph: rank first (TIME-2), then
  the order of wiring [S, 170278]; no program may rely on the order inside a rank. The assembler gives it at start, when the
  generated wiring runs: a graph's nodes can depend on a launch constant (`if n > 2 { piece(piece(x)) } else { piece(x) }`),
  so the compiler stores no `seq`. A host has one `seq`, in its own graph: a nested graph runs inside its host node at that
  node's rank [D]. A child's nodes have their own `seq`, from 0, seen by nobody outside. The order between a host's members
  is the implementation's [D]. Sources that take arrivals hold the lowest `seq` (G13).
- **Children are laid out by wiring** (FN-3: "a child that starts is made from what wiring laid out"). `Given` is `Known`
  or `AtStart`; there is no `OnActivation`. `Host.fixed`: the children live as long as the host (a `map` over a
  `list<V, N>`, the first part of a captured graph), so they start inside the host's start, in `seq` order (G3, RUN-4). After a
  failure a new part of a `capture` starts in the host's turn, from the same wiring (hgl_spec#645).
  Ruled (170601): a `map` over a `list<V, N>` has no child graph; its calls are nodes of the graph around it, with its ranks (MAP-7, hgl_core#838).
- **Equal calls are one `Placed`** (FN-3, G1): lowering joins them where every setting is `Known`; where one is `AtStart`,
  the assembler joins at start, comparing as HGL does.
- **A boundary port has two facts [P]:** `value`, it is read or projected inside; `designation`, a designation of it
  reaches a reference reader inside, a `ref` parameter or a whole follower. Both may hold of one connection (`relay(q)`
  and `q.bid`). They are computed in lowering by the passes of `hgl_lower::references` (`preserved_inputs`,
  `capture_references`, `map_references`, `reduction_references`, `map_split_references`) and stored; today the C++
  emitter asks for them and they walk `hir`. hgraph derives its second port from the two (control.rs:663); the engine
  derives a resolver or a constant link (`references.md` 2). No rule asks for a device: "not how a reference is carried"
  (TIME-10, END-10).
- **`Link`** says whether an input's source is a reference; **`Gives`** whether the result is made by a node of the graph
  or is an endpoint or a reference passed on (FN-7). A new selection always samples
  (CTRL-13, hgl_spec#648), so a host needs no field for it.
- **`Placed.readers`** give, per part of an output, who reads it; from them an output is interior to its piece or exported,
  and subscriber lists are per part. Hooks and drops follow from `start`, `stop` and the cells' types.

| The engine asks (engine-core 2, references 2) | Here |
| --- | --- |
| `seq` and piece of each node | Not in the IR: the assembler gives them at start [S, 170278] |
| An output exported or interior; readers per field | `Placed.readers` |
| An input passive by declaration | `Input.active == false` and `switched == false` |
| The facts on writes | `Output.writes`, `clears`, `read`, `asks_before` |
| The result made or returned | `Template.result` |
| A `ref` result's candidates as lists of steps, logical or sampled | `Output.follows` |
| An input `Value` or `Ref`; its source a reference | `Input.reference`; `Link` |
| A port: value, designation or both | `Port.value`, `Port.designation` |
| G1, G2, G3, G13; G12 | Equal calls; `seq`; `Host.fixed`; sources first; the type's record (hash, equal). G4 to G11 ask nothing of the IR |

## 7. Examples
IR in the printed form of `hgl_lower::print` (`name#n`; `!` may fail). C++ and Rust lines are sketches.

**a) Named arguments out of parameter order** (finding 1). `y>1`: given to parameter 1. `xs[0]` is first; nested Rust would run `1 // z` first.
```text
HGL   const fn first_failure(xs: list<i64>, z: i64) -> i64 => diff(y: xs[0], x: 1 // z)
IR    give call diff( y>1 in turn: read xs#0[at 0]! , x>0 in turn: core.floordiv<i64,i64>(1, read z#1)! )
Rust  let a0 = rt::at(&xs, 0).at(0)?; let a1 = rt::floordiv_i64(1, z).at(1)?; diff(a1, a0)
```
**b) A held endpoint, three forms of one read, an input passed on** (findings 8, 9).
```text
HGL   when all_valid(parts) && valid(i) && valid(w) {            // parts: list<i64?>, w: rolling_window<i64, 3s, 1s>
          let elem = parts[i]
          let arrived: i64? = delta_value(w)
          let evicted: result<i64, error> = removed_value(w)
          return (elem, arrived, if is_ok(evicted) { evicted.value } else { null }) }
IR    input parts#0  active      input i#1  active, required valid      input w#2  active, required valid
      handler selects every, holds ask all_valid parts#0:
        let elem#3 (endpoint) = endpoint parts#0[at read i#1]    -- `i` is read here; the child is not
        let arrived#4 (own) = read w#2 delta nullable checked
        let evicted#5 (own) = read w#2 left result checked
        publish out whole make(0: read elem#3 value plain admitted!, 1: read arrived#4,
                               2: if test evicted#5 ok { take evicted#5 proved } else { null })
        leave
      -- `return quote` of a struct input:  publish out passed-on quote#1 ; leave    (no delta: no write, no failure, TIME-7)
```
**c) A designation by path; one connection on two routes** (finding 7).
```text
HGL   fn select_bid(key: str, book: dict<str, Quote>) -> ref f64 { when modified(key) { return book[key].bid } }
IR    output ref f64  follows [book#1: at, member 0: logical]
      handler selects [key#0], modified [key#0]:  publish out designate book#1[at read key#0].0 ; leave
HGL   fn dual_branch(open: bool, q: Quote) -> tuple<Quote, f64> { if open { (relay(q), q.bid) } else { (q, 0.0) } }
IR    template dual_branch.then   port capture q: Quote  value yes, designation yes
```
**d) A covered `switch`, a case's binding, a comprehension** (finding 10).
```text
HGL   const fn quoted(side: Side, n: i64) -> tuple<str, list<i64, 3>> {
          switch side { case .buy: let label = "bid"   case .sell: return ("ask", [0, 0, 0]) }
          let squares: list<i64, 3> = [for i in 0..<3: (i + n) * (i + n)]
          return (label, squares) }
IR    var label#2
      switch read side#0 { [Side.buy]: { label#2 = "bid" }  [Side.sell]: { give make(..) } } covered
      let squares#3 (own) = collect i#4 over range(0, 3) size 3: core.mul<i64,i64>(..)!
      give make(0: read label#2 move, 1: read squares#3 move)
```
`covered` prints `::std::unreachable()` in C++ today (statements.rs:694) and no arm in Rust.

**e) Cells** (finding 6). C++ prints both as assignments in `start`, as today; the engine restores `seen` and still makes `next`.
```text
HGL   fn counter(x: i64) -> i64 { state seen: i64 = 0   cache next: i64 = seen + 1   when { seen = next; return seen } }
IR    cell seen#1: i64 state first 0     cell next#2: i64 cache first core.add<i64,i64>(read seen#1, 1)!     start: {}
```
**f) A source** (earlier review, P1-1).
```text
IR    node examples.source::replay  setting values#0, every#1   injected logger#2   output f64 writes one
      start: do core.log_info(logger#2, "replay starts")        stop: do core.log_info(logger#2, "replay ends")
      work source: for value#3 (refer) in read values#0 { let doubled#4 (own) = core.mul<f64,f64>(read value#3, 2.0)! ;
                                                           yield read every#1: whole read doubled#4 }
```

## 8. Every construct
The check: `hir::ExprKind` (61 variants), `hir::Stmt` (17), the Graph IR's `Step`, `Wired` and `Operand`, and the emitter's
arms and families, as listed in `node-ir-census.md`. A test in lowering enumerates the two `hir` enums against this table,
so a new variant cannot be forgotten [P].

| Construct | Where the IR holds it | Rule | First slice |
| --- | --- | --- | --- |
| A node, a generic instance, inputs taken in another form | `Node`, `NodeId` | FN-2, GEN-2, ERR-15 | N1 |
| A `const` parameter | `Setting`; its value `Placed.given` | FN-1 | N1 |
| A temporal input; a `ref` input | `Input`, `Input.reference` | TIME-1, FN-16, TIME-10 | N1 |
| Subscription; `activate`, `passivate`, `is_active` | `Input.active`, `switched`; `Activity`; `Ask IsActive` | TIME-3, TIME-4, END-11 | N1; 2 |
| Node-wide validity | `Input.required` | TIME-4 | N1 |
| `when`: selectors, conditions, order | `Handler.selects`, `guards`; the stored order | TIME-3 | N1, N2 |
| A handler no wake reaches | Absent | TIME-3 | N1 |
| `scheduled()`, `modified([])` as a value | `Guard::Woken`, `ValueKind::Woken` | TIME-3, TIME-9, TIME-11 | N2, 2 |
| `state`, `cache`, their initialisers | `Cell { kept, first }` | TIME-5, TIME-6 | N1; 2 |
| `inject` of a capability; scheduler, alarm; `out` | `injected`, `timer`; Role `Out` | TIME-7, TIME-8, CAP-4, CAP-5 | N1 |
| The store, `global_state` | `injected` and a `Call` with a constant key; in a graph, evaluated at wiring | TIME-12, CAP-6, FN-9 | 3 |
| `start`, `stop` | `Node.start`, `stop` | TIME-5 | N1 |
| `expect` of a node, a value function, a graph, a source | `checks` on `Node`, `Function`, `Template` | FN-20 | N1; 2; 4 |
| A lifted call | `Node` with `Origin::Lifted`, one handler; `fallback`; `Demand::Whole` | FN-6, FN-11, FN-12 | 2 |
| A source | `Work::Source`, `Yield { time, change }` | SOURCE-1; SOURCE-2 to 4 are proposed in the rules | 3 |
| A native node | `Origin::Native`, `Work::Provided`; facts at their most careful (section 12) | NATIVE-1 to 4 | [O] |
| A native value function or candidate | `Target::Function` with no body; core's: `Target::Operation` | NATIVE-5, GEN-4 | N4a |
| A native type | `Type` and its record; a property is `Step::Member` | NATIVE-6 | 3 |
| `let`: owned, referred, copied; of an endpoint | `Let.bind` | EXPR-3, FN-13, ERR-14 | N2; 3 |
| `var`; a name a `switch` case binds | `Var` | CTRL-11, UNIT-12 | 2 |
| Assignment to a local, a field, an index, a key | `Set`, `Place.path`, `Step::Member`, `Step::At` | EXPR-3, EXPR-7 | 2; 3 |
| A place of a program's type; through a `T?` | `Reach::Candidates`; `Step::Present` | GEN-20d to g | 3 |
| `+=` and its like; with options; on `out` | `Do(Call)` | EXPR-18, ASG-5 | 2 |
| `if`, a block as a value | `If`, `Do` | CTRL-10 | N2, N3 |
| `switch`: default, covered, unmatched | `Switch.otherwise` | CTRL-6, CTRL-11 | 2 |
| `for`, a range, `while` | `For`, `Over`, `While` | CTRL-12, CTRL-17, EXPR-16 | 2 |
| `[for x in xs: e]` | `Collect`; in composition, the Graph IR | EXPR-17 | 2 |
| A hook's `return v`, `return`; a function's | `Publish` then `Leave`; `Leave`; `Give` | TIME-7, FN-7, CTRL-5 | N2; 2 |
| `out = v`, `out.bid = v`, `out[k] = v` | `Publish { to, change: Whole }` | TIME-7 | N2; 3 |
| A delta written | `Change::Delta` | TYPE-16 | 3 |
| An input passed on | `Change::PassedOn` | TIME-7, ERR-14 | 3 |
| A value that arrives in a window | `Change::Arrive` | TYPE-11 | 5 |
| A `ref` result designates, also by a path | `Change::Designate`, `Output.follows` | FN-16, TIME-10 | 4 |
| `invalidate` | `Change::Clear` | END-4, END-11 | 3 |
| `out` read; `last_modified(out)` | `Read`, `Ask` with root `out`; `Output.read`, `asks_before` | TIME-7, END-6 | 3 |
| `valid`, `all_valid`, `modified`, `last_modified` | `Ask` | TIME-9, END-7 | N2, N3 |
| An input read; proved, admitted, checked; three forms | `Read { what: Value, form, guard }` | TIME-1, TIME-4, ERR-14 | N3; 3 |
| `delta_value`; `removed_value` | `Read { what: Delta }`; `Read { what: Left, form: Result }` | ERR-14, END-3, END-9 | 3; 5 |
| A child endpoint held or lent; `var endpoint<T>` | `Endpoint`, `Bind::Endpoint`, `Pass::Endpoint { writes }` | ERR-14, TIME-9, FN-15, FN-8 | 3 |
| Literals, constants, enum members | `Literal` | LEX-12, UNIT-13, TYPE-7 | N3 |
| `!`, `&&`, `||` | `Not`, `And`, `Or` | EXPR-6, EXPR-20 | N3 |
| A null test; `is_ok`, `is_err` | `Test` | ERR-12, ERR-3 | N3; 2 |
| A `T?` or a result read as T; `.value`, `.error` | `Take` | ERR-5, ERR-12, ERR-15, ERR-3 | N3; 2 |
| `==` with null, of `any`, a `T?` with a T | `Same` | OPS-2, TYPE-8, TYPE-14 | N3; 3 |
| Widening and the other conversions that cannot fail | `Convert` | EXPR-5, ERR-15, OPS-6, TYPE-16 | N3; 3 |
| A call: operator, function, candidate; named, defaults | `Call`, `Argument` | EXPR-2, EXPR-13, EXPR-19, UNIT-7, GEN-5 | N4b |
| A `var` parameter | `Pass::Place`, `Pass::CopyBack` | FN-15 | N4b |
| A formatted text | `Call.text`: pattern and conversions | FMT-3, FMT-5 | 2 |
| A function written in place; one given as an argument | `Target::Anonymous`, `Function.captures` | FN-14, FN-17 | 2 |
| Struct, tuple, list, set, dictionary, `ok`, `err`, `error`, delta, enum from a value | `Make` | EXPR-9, TYPE-5, TYPE-7, TYPE-16, ERR-2, ERR-4 | 3 |
| A field or an index of a value; an error's parts | `Part` | EXPR-7, ERR-4 | 3 |
| Value code in a graph; a block there that wires | `Statement`, `Value`, `Wires` in the Graph IR | FN-3, FN-9 | 4 |
| `switch` and `if` over a connection; `map`; `reduce`; `capture` | The Graph IR; a `Template` a child; `Placing::Host` | CTRL-2, CTRL-13, MAP-1 to 10, RED-1 to 8, ERR-7, ERR-8 | 4 |
| A reference through a boundary | `Port.value`, `Port.designation`, `Link`, `Gives` | TIME-10, END-10, FN-7 | 4 |
| A child selected by a connection, `d[k]` | `Wired::Child` | GEN-21, TIME-10 | 4 |
| Order; equal calls | The assembler, at start; one `Placed` | TIME-2, ERR-17, FN-3 | at start |
| A test | `Assert`, `AssertRaises`; `Run` into `hgl_lower::runs` | TST-3 to 17 | N5 |
| An application's `run`, `run_config` | `hgl_lower::runs` | UNIT-14, RUN-1, RUN-6 | N5 |
| Services, adaptors, channels, `bind` | None: `Services`, and an adaptor's body as a graph (services/adaptor.rs) | SVC-3 to 52 | 6 |
| Packs | Entries are inputs before the IR | FN-8, FN-19 | N1 |

| `hir::ExprKind` | IR |
| --- | --- |
| `Literal`, `Constant`, `EnumMember` | `Literal` |
| `Local`, `Narrowed`; `Field`, `Index` of a place | `Read` (`Narrowed` under `Take Proved`) |
| `Field`, `Index` of a value; `ErrorPart` | `Part` |
| `Endpoint`, `ChildEndpoint` | `Ask`, `Woken`; the statements `Publish Clear`, `Activity` |
| `EndpointOf`, `ChildEndpointOf`, `BoundChild` | `Endpoint` |
| `CheckedChild`, `CheckedWindow`, `CheckedWhole`, `CheckedDelta`, `PresentChild` | `Read` with its form and guard |
| `Block`, `If` | `Do`, `If` |
| `Unary`, `Binary` | `Not`, `And`, `Or`, `Test`, `Same`; any other symbol is a `Call` (EXPR-19) |
| `Widen`, `ParentList`, `OrNull` | `Convert` |
| `Call` | `Call` |
| `Construct`, `Tuple`, `Sequence`, `Pairs`, `Delta`, `Tagged`, `Error`, `EnumFrom` | `Make` |
| `TagTest` | `Test` |
| `Payload`, `Raised`, `NullRead` | `Take` |
| `Range`; `ListComprehension` | `Over::Range`; `Collect` |
| `Capture`, `Captured` | The Graph IR |
| `Eval`, `Publications`, `Trace`, `TraceCompare` | `Run` |
| `Receive`, `ServiceMember` | Rewritten by the adaptor's lowering; never value code |
| `StaticCallable`, `GenericValue`, `PackEntry`, `PackedEndpoint`, the seven `Deferred*`, `Unread` | Gone before the IR |

| `hir::Stmt` | IR |
| --- | --- |
| `Declare` | `Let`, `Var`; in a node `Cell` |
| `Assign`, `AssignPlace` | `Set`; `Do(Call)` for a compound one; to `out`, `Publish` |
| `Inject` | `Node.injected`, `timer`; `run_config`: the run plan |
| `Hook` | `start`, `Work::Handlers`, `stop` |
| `Return` | `Publish` then `Leave`; `Leave`; `Give` |
| `Expr` | `Do(Call)`; `Publish Clear`; `Activity` |
| `Assert`, `AssertRaises`, `Yield`, `For`, `While`, `Switch` | The same names |
| `Output`, `ChannelStatus`, `Bind` | The adaptor's lowering and `Services` |
| `Unread` | Never on a valid program |

## 9. Stays in `hgl_hgraph`
`In`, `Out`, `Scalar`, `Port`, `REF` and input validity modes; loss records and the start time; the start filter of an
active `ref`; observers and counts of fixed lists, derived from `Input.uses` and the ports (a reader's sample on a new
designation is every target's, TIME-10; the observer is hgraph's: "hgraph's list input holds no history of its
designation", `hgl_lower` nodes.rs:214); the second port of a connection on two routes; the result bundle and the form in
which a call takes a result [S]; holding operands in lambdas; the copy of a `list<bool>` element given to a `var`;
`KeyedEvaluation` and when writes are staged (keyed.rs:478-578), derived from `Output.writes` and `read`; the invalidation
mark, from `clears` and `writes`; dated wakes and the dropped-wake log; the coroutine of a source; `#line`; names.
Until their own changes land: the watch for a failing read of a `T?` connection, which empties `required` in those variants
(nodes.rs:581, :726; goes with #2157), and the branch built on selection (`Built::on_activation`; goes with #2429).

## 10. Slices
Every slice: the C++ goldens are not edited, `compare-emit.sh` exits 0, temporary numbers included, refusals keep their text
and order, the count of `hir` read by the emitter falls, IR goldens are added [S]. The column says which printed text now
rests on the IR and so is what a slice can break.

| Slice | Moves into lowering | C++ text that then rests on the IR | Rust then runs |
| --- | --- | --- | --- |
| N0 | Done: 42 cases, no explicit holds [S] | | |
| N1 | `Node` whole but its bodies: `NodeId`, roles, settings, `Input` (`reference`, `active`, `switched`, `required`, `reads`), `Output` (`ty`, `reference`), `Cell` (its `first` still `Typed`), `injected`, `timer`, `Check` (its `holds` still `Typed`), `Handler.selects`, absent handlers. Printed form, goldens, checker | Parameter order and validity modes; the TIME-4 test; which handlers are written; where each `expect` and each initialiser is printed | |
| N2 | `Guard`s; `Let` (`Own`, `Refer`), `If`, `Publish { to: out, change: Whole }`, `Leave` | Guard text and order; `const T` or `const T&`; `set` then `return` | |
| N3 | `Read` (empty path), `Literal`, `Convert` (widening), `Not`, `And`, `Or`, `Test Null`, `Take`, `If` as a value, `Ask`; `fails`, `changes`; `at` by ERR-17.3 | Spellings of reads and null tests | |
| N4a | The checked list of core's operations | What a runtime is reported not to provide | |
| N4b | `Call`, `Argument { parameter, pass }`, defaults; the four cases N0 named, named arguments out of order among them | `argument_NN_` numbers; nested or held (calls.rs:716); copy-out and write-back | |
| N5 | `assert eval ... == [...]` in the run plan | tests.rs `compared` | Slice 1: R2 to R4 |
| 2 | `Function`, `Give`, checks of functions with `GiveErr`; lifted nodes: `fallback`, `Demand::Whole`; `Set`, `Do`, `Var`, `For` with `Bind::Copy` and `Over`, `While`, `Switch`, `Collect`, `Test Ok`/`Err`, `Take Error`; `Cell.first` and `Check.holds` lowered; timers, `Woken`, `Activity`; `Target::Anonymous`; `Call.text` | Value functions whole; the hoisted declaration and `unreachable` of a `switch`; `fn_admitted` | Value functions, lifted calls, `state`, timers |
| 3 | `Part`, `Step`, `Reach::Stored`; `Make`, `Part` of a value, `Same`; `Change::Delta`, `PassedOn`, `Clear`; `Output.writes`, `clears`, `read`, `asks_before`; `Read` forms and guards, `Endpoint`, `Bind::Endpoint`, `Pass::Endpoint`; `Use`; `Input.uses`; `Work::Source`, `Yield` | Staged writes; the invalidation mark; writes by a struct path (structs.rs:846); the source's coroutine, which stays | Structs, lists, dictionaries, sources, the store |
| 4 | `Template` whole: child templates, `ports` with their two facts, `links`, `result`, `readers`, graphs' checks; `Change::Designate`, `Output.follows`; value code of graphs | `REF` ports, the second port (control.rs:663), observers, the start filter | `map`, `switch`, `reduce`, `capture`, `ref` |
| 5 | `Change::Arrive`, `What::Left` | windows.rs | Windows |
| 6 | Nothing in the node IR; `ServicePlan` is there | Adaptors | Services |
| With the first native node on hgl-rust | `Origin::Native`, `Work::Provided` | None: the C++ target reports them today (#519) | Native nodes |

**Taken out or moved [S, 170278]:** K1 (`Template { graph, placed.seq, pieces }`): the order is made at start, C++ reads none of
it and nothing before N1 needs it. `Argument.hold` is not stored. `Origin` comes with its slices (`Lifted` in 2, `Native`
with the first native node), `Work::Source` in 3, `Work::Provided` with the first native node. `Reach::Candidates` and
`Use::Move` wait for the compiler work that would fill them (#1051; a last-use pass).

**N4b as built (#3713).** `Pass` has three more facts: `Constant` (FN-1, TYPE-24), `Entries` (TYPE-10) and `Refer`, what
outlives the call. `Call::hold` asks none of them, so `Refer` holds nothing open, which is why N0 had dropped it. `Place` says
whether its index is evaluated in turn. A default carries its scope (UNIT-7). What cannot be bound is data (`Open`, `stop`),
since the target reports it. `Call.text` comes with slice 2.

**2a, first part, as built (#3782).** `Function` has `of`, `locals`, `parameters` as a count, `result`, `checks`, `raises` and
`body`. A check's condition numbers its locals apart, in `checked`. `propagates` is stored, since the C++ reads it for the
function's catch. `captures` and `reports` wait for their readers. Left in 2a: `Set`, `Do`, `Var`, `For`, `While`, `Switch`,
`Target::Anonymous` as a `Function`, and the checks of nodes, sources and graphs.

**2a, second part (#4426).** Value functions lower whole-local writes, calls for effect, loops and switches.
`Var` and `Set` index the typed locals. `Do` carries the call value and its effect (no result, discard, or store
after a compound call). `Append` keeps the TYPE-1 in-place plan. Each case label is a lowered constant expression,
so a target can print it as written. `Switch.reserve` declares the locals shared beyond the cases (UNIT-12).
Partial writes, standalone blocks and anonymous bodies still use the typed fallback.

**So that no slice rebuilds an earlier one:**
1. N1 computes `required` once, as the rule's aggregate with references in (section 2). hgraph's own cases are no part of
   it, so neither #2157 nor slice 4 changes a stored value.
2. `NodeId` never changes. `Input.reference` and `Output.reference` are stored from N1 (decision 12). `follows` arrives in
   slice 4 [S]: `required` does not rest on it, and the C++ emitter's rule for a followed input reads `hir` until then.
3. `Work` is `Handlers` until its slices; a source stays `Typed` until slice 3 and a native node is reported. Adding a
   variant later rebuilds nothing [S, 170278].
4. `Place` has its `path` from N2, empty; `Publish` its `Change` from N2. Slice 3 fills paths and adds changes.
5. `Handler.selects` is stored from N1, so a `Typed` body prints `modified([])` as today.
6. The printed form prints a field only where it differs from its default, so an IR golden of an earlier slice does not
   change when a field arrives [P].
7. `Typed` falls form by form; when a form moves, its old arm is deleted [S].

**Changes of C++ text, each in a pull request of its own, never inside a move:** #2157 (a `T?` connection given where a T
is expected is rejected; the watch variants go); #2429 (a branch's ordinary values are evaluated at wiring); N0's two (a key
held though adding one cannot fail; a block that only binds a `let` makes an earlier operand copy); the write-after-
invalidate check by path in place of "some handler invalidates and some handler writes" (nodes.rs:2505).

## 11. Withdrawn from version 1, and rejected
- **Withdrawn:** "Rust nests them" (section 3); a `Make` written in place under a `Publish`; fusing by `pure` and `ticks`;
  `varies`, `allocates`, `pure`, `ticks` (they wait for an optimisation that reads them [S]); `Forms` in the node [S];
  `Publish.leaves` [S]; `Assign.with` and `append`; `Designated`, `Shape`; `Demand::AllValid`; comparing C++ without its
  temporary numbers [S]; "a move is `Own` at a last use"; the seven questions for the owner, all answered.
- **Never added:** `Given::OnActivation` (FN-3, 169675); a failure watch on an input (FN-11, ERR-12, 169675); an order
  between a host's members [D].
- **Rejected, as before:** a control-flow graph in SSA form; no value-code IR and plans beside the typed tree. And now:
  explicit holds in `Value`, since N0 passed without them.

## 12. Open, with the architect's answers (comment 170278)
1. **[S] The order inside a rank:** the order of wiring, given by the assembler. No program may rely on it.
2. **[O] SOURCE-2 to 4 are proposed in the rules:** to be settled before slice 3; no change to the IR.
3. **[O] A native node on hgl-rust:** a design note before the first one. Its `Node` has every input active and not
   required, `uses` all, `writes: Many`, `clears`, `read` and `asks_before` true.
4. **[S] GEN-20d to f and configured compound assignment** are not stored until the compiler has them (#1051).
5. **[S] A held endpoint's index is evaluated at the `let`, once** (endpoints.rs:116); the missing sentence is hgl_spec#642.
6. **[S] A malformed delta at run time stays undefined** (TYPE-16h.3); the comparison of targets leaves such programs out.
7. **[S] `Use::Move`** waits for a last-use pass, as 4.
8. **Not checked, each to be checked by the author of the slice that first needs it [S]:** whether a `Callee::Parameter` or a unary minus that is no call remains after instancing; `Bind` as the
   program runs; that the analyser accepts `matrix[i][j]` as a designation (read, not run); the Rust lines above.
9. **[O] Merging nodes of one graph into one piece** (section 4): not agreed; needs its own note.
