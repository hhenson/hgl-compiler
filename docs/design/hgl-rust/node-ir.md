# A node IR for the HGL compiler (proposal)

Status: proposed, for the owner. Read at compiler `1ffba3f61`, spec `1d946aa6`, core `5c2b6284`; nothing built or run. It extends the
architect's sketch on hgl-compiler#2929 (§6). "(inferred)" marks what I concluded and did not find written. File:line is under `crates/hgl_hgraph/src/emit/` unless a crate is named.

## 1. The types
`Lowered::nodes` holds one `Node` for each node, generic instance and reader variant. The value code (`Block`, `Stmt`, `Expr`) is one
form for handlers, lifted calls, value functions, tests and a graph's value steps. It holds no word of hgraph or C++.
```rust
pub struct Node {
    pub key: NodeKey, pub at: Location, pub kind: NodeKind,  // instance (GEN-2), reader variant (ERR-12/15); Hooks | Lifted (FN-6) | Source
    pub roles: Vec<Role>,               // per LocalId: Setting(i) | Input(i) | Out | Cell(i) | Capability(i) | Plain (nodes.rs:358)
    pub settings: Vec<Setting>,         // `const` parameters, "fixed when the graph is built" (FN-1); their values are the Template's
    pub inputs: Vec<Input>, pub output: Option<Output>,
    pub cells: Vec<Cell>, pub capabilities: Vec<Capability>,  // `state`, `cache` with first value (TIME-6; nodes.rs:613); clock, logger, store (TIME-8)
    pub timer: Option<Timer>,           // Scheduler | Alarm (TIME-9, TIME-11); `dated`: hooks that may ask a datetime wake (scheduling.rs:76)
    pub checks: Vec<Check>,             // `expect` lines: AtStart | EachEvaluation { reads }, cond, code (FN-20; nodes.rs:706)
    pub start: Block, pub stop: Block,  // start: cell initialisers, start checks, then `start` (TIME-5)
    pub handlers: Vec<Handler>, pub facts: Facts,  // source order, one no wake can reach is absent (TIME-3; nodes.rs:682); fails, allocates, pure, ticks (§5)
}
pub struct Input {
    pub local: LocalId, pub ty: Type, pub mode: Mode,  // Mode: Value | Ref (FN-16, TIME-10)
    pub active: bool, pub switched: bool,  // a handler subscribes (TIME-4; nodes.rs:716); a hook calls activate/passivate (END-11; nodes.rs:2201)
    pub required: Demand,               // None | Valid | AllValid, node-wide: what all handlers require, less what a check does not read (TIME-4, FN-20; nodes.rs:726)
    pub admits: Option<Admits>, pub reads: Vec<Read>,  // lifted: fallback, holds_back (FN-11); the variant's reader chain (hgl_lower wire/)
    pub uses: Uses,                     // value | delta | modified | valid | last_modified | child: what an engine must keep for it
}
pub struct Output {
    pub ty: Type, pub mode: Mode, pub forms: Forms,  // Forms: Whole | Value | Nullable, as calls take it (ERR-15; nodes.rs:222)
    pub writes: Count, pub read_between: bool,  // One | Many in an evaluation (END-5; keyed.rs:176, :478); `out` read after a write (TIME-7)
    pub revalidation: bool,             // a handler invalidates and a handler writes: a write checks `value.write_after_invalidate` (TIME-7; nodes.rs:2505)
    pub designates: Vec<(LocalId, Designated, Location)>,  // FN-16 (hgl_lower nodes.rs today)
}
pub struct Handler { pub at: Location, pub wake: WakeBy, pub guards: Vec<Guard>, pub body: Block }  // WakeBy: Any | Input | Timer (TIME-3; scheduling.rs:369)
pub enum Guard { Valid(LocalId), Modified(Vec<LocalId>), Holds(Expr) }  // tested in order after the node-wide demand (nodes.rs:1532).
// Handlers are tested in order; a body that ends with no `Leave` lets the next one be tested (TIME-3, FN-7).
pub struct Block { pub stmts: Vec<Stmt>, pub value: Option<Box<Expr>> }  // a block may be a value (CTRL-10); Stmt = { at, kind }
pub enum StmtKind {
    Let { local: LocalId, bind: Bind, value: Expr }, Var { local: LocalId, value: Option<Expr> },  // Bind: Own | Copy | Refer (hgl_lower copies.rs; FN-13)
    Assign { place: Place, value: Expr, with: Option<Target>, append: bool },  // EXPR-3, EXPR-18; `append`: hgl_lower optimise.rs
    If { cond: Expr, then: Block, otherwise: Option<Block> },
    Switch { on: Expr, cases: Vec<(Vec<LabelValue>, Block)>, default: Option<Block> },  // CTRL-6: no default fails `switch.unmatched`
    For { binds: Vec<(LocalId, Bind)>, over: Expr, body: Block }, While { cond: Option<Expr>, body: Block },  // CTRL-12, CTRL-17
    Publish { path: Vec<Step>, value: Expr, delta: bool, leaves: bool },  // `return v`, `out = v`, `out[k] = v` (TIME-7; nodes.rs:2704)
    Eval(Expr), Invalidate { path: Vec<Step> }, Activity { input: LocalId, on: bool },  // value dropped (FN-7); END-4; END-11
    Designate { input: LocalId, how: Designated, at: Option<Expr>, leaves: bool },  // FN-16
    Leave, Return(Option<Expr>),                         // a hook's bare `return` ends the evaluation (FN-7); a value function's (CTRL-5)
    Yield { after: Expr, value: Expr }, Typed(Box<hir::Stmt>),  // SOURCE-2; `Typed`: not lowered yet, migration only
}
pub struct Expr { pub at: Location, pub ty: Type, pub kind: ExprKind, pub fails: bool, pub changes: bool, pub allocates: bool, pub varies: Varies }
pub enum ExprKind {                                      // Varies: Never | AtStart | EachCycle
    Literal(Value), Local(LocalId), Setting(usize), Cell(usize), Constant(ConstId), Typed(Box<hir::Expr>),
    Woke(Wake), IsNull(Box<Expr>), Widen(Box<Expr>), Not(Box<Expr>),  // Woke: `scheduled()`, `modified([])` read as values (TIME-3, TIME-9)
    Read { input: LocalId, path: Vec<Step>, what: What, proved: bool },  // What: Value | Delta | Valid | AllValid | Modified | LastModified | IsActive (TIME-1, TIME-9, END-3, END-8)
    Take { of: Box<Expr>, how: ReadKind },               // result to T or fail, T? to T or fail, or null, proved present (ERR-5, ERR-12, ERR-15)
    And(Box<Expr>, Box<Expr>), Or(Box<Expr>, Box<Expr>), If { cond: Box<Expr>, then: Block, otherwise: Option<Block> }, Do(Block),  // lazy (EXPR-6, CTRL-10)
    Call { target: Target, args: Vec<Arg>, ordered: bool },  // args in evaluation order, defaults filled in (EXPR-2, UNIT-7, UNIT-8; calls.rs:340)
    Make { shape: Shape, parts: Vec<Expr> },             // tuple, list, set, dict, struct, delta, ok/err, error (EXPR-9, TYPE-16)
    Part { of: Box<Expr>, step: Step, checked: bool },   // field, position, key; `checked` may fail `value.index_out_of_range` (EXPR-7)
}
pub struct Arg { pub parameter: usize, pub value: Expr, pub pass: Pass }  // Pass: Value | Copy | Refer | Place | CopyBack | Endpoint (FN-15; calls.rs:934)
pub enum Target { Native(OpId, Vec<GenericArgument>), Function(DeclId, Option<InstanceId>), Anonymous(Box<Block>) }
pub struct Place { pub root: LocalId, pub path: Vec<Step> }  // Step: Field(n) | Position(n) | Index(Expr) | Key(Expr)
pub struct Template {                   // a graph or child graph as a piece that start-up, `map`, `switch`, `reduce` make copies of
    pub graph: GraphId,                 // its wiring is the Graph IR's `selection::Graph`, unchanged; a call step names its NodeId
    pub given: Vec<(NodeUse, Vec<Given>)>,  // each setting: Known(ConstantValue) | AtStart(Operand)
    pub boundary: Vec<Port>, pub fixed: bool,  // key, element, accumulator, captures (MAP-5, RED-5, CTRL-4); fixed: no setting decides its wiring
}
```
- **Failures.** HGL has no `raise`. A failure comes from a `Read`, `Take`, `Part`, native `Call`, `Check` or `Switch`; each has `fails`
  and its own `at`. A failure is (code, `at`, `NodeKey`, phase), the phase being the block it stands in (ERR-4, CRUN-6).
- **`uses`, `writes`, `read_between`, `revalidation`** are neutral facts. The hgraph emitter derives its devices from them (observers,
  loss records, staging, the invalidation mark); a Rust engine sizes inputs and outputs from them. `Template` adds to the Graph IR only
  what start-up needs; what `map`, `switch`, `reduce` do with children stays the engine's.

## 2. Three examples
IR in the printed form of `hgl_lower::print` (`name#n`; `!` may fail); `core.add<i64,i64>` stands for an `OpId`. Lines are joined to save space.
The Rust is a sketch: the engine's API is not designed, so `cx`, `In`, `Out`, `rt::`, `.at(n)` (the site's index) are placeholders (inferred).

**a) A scalar calculating node.** `demo.temporal`:7, golden `mod-demo-temporal.cpp`:14. The `+` is lifted (FN-6).
```text
HGL   export fn add_one(value: i64) -> i64 { return value + 1 }
IR    node lifted demo.temporal:add_ @8
        input lhs#0: i64  active, required valid, uses value      setting rhs#1: i64 (given: known 1)      output i64  writes one
        handler @8 wake any:  publish core.add<i64,i64>(read lhs#0 proved, rhs#1)! ; leave
C++   static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
      { out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value())); return; }
Rust  pub struct Add { lhs: In<i64>, rhs: i64, out: Out<i64> }      // rhs filled in at start, or folded where known
      fn eval(&mut self, cx: &mut Cycle) -> Fallible { cx.set(self.out, rt::add_i64(cx.value(self.lhs), self.rhs).at(0)?); Ok(()) }
```
One operand may fail, so `ordered` is false and C++ nests the call. `proved` (inferred: the analyser's admission proof, TIME-4) lets Rust read untested.

**b) `state` and two handlers.** `demo.timing`:138, golden `mod-demo-timing.cpp`:748 (three binding lines and a comment left out).
```text
HGL   fn alarm_asked_once(value: i64) -> str {    state asked: bool = false    inject alarm
          when scheduled() && valid([]) { return "woke" }
          when modified(value) { if !asked { schedule(alarm, 3us); asked = true }; return "input" } }
IR    node demo.timing::alarm_asked_once @138
        input value#0: i64  active, not required, uses valid modified    output str  writes one    cell asked#1: bool = false    timer alarm#2
        handler @141 wake timer:  publish "woke"; leave
        handler @142 wake input, valid value#0, modified [value#0]:
          if not(asked#1) { eval core.schedule<Alarm,duration>(alarm#2, 3us)! ; asked#1 = true }
          publish "input"; leave
C++   [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
      [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
      [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
      if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
      // when, line 141 (TIME-3)
      if (timer_woke_) { out_.set(::hgraph::Str{"woke"}); return; }
      // when, line 142 (TIME-3)
      if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
      { if ((!asked_hgl)) { ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{3}); asked_hgl = true; } out_.set(::hgraph::Str{"input"}); return; }
Rust  pub struct AlarmAskedOnce { value: In<i64>, out: Out<Str>, alarm: Alarm, asked: bool }   // start(): self.asked = false
      fn eval(&mut self, cx: &mut Cycle) -> Fallible {
          let woke = cx.woke();                                     // read once on entry (TIME-9, TIME-11)
          if woke.timer() { cx.set(self.out, Str::lit("woke")); return Ok(()); }
          if woke.input() && cx.valid(self.value) && cx.modified(self.value) {
              if !self.asked { rt::schedule(&mut self.alarm, cx, Duration::micros(3)).at(0)?; self.asked = true; }
              cx.set(self.out, Str::lit("input")); return Ok(()); }
          Ok(()) }
```
Loss watch, `start_time_`, `input_valid_0_` and the early `return` are not in the IR: hgraph also evaluates a node for what is no wake (nodes.rs:744-768).

**c) A dictionary entry written.** `demo.keyed`:90, golden `mod-demo-keyed.cpp`:306. Six `if`s of one shape; one shown.
```text
HGL   fn write_book(step: i64) -> dict<str, i64> {    inject out
          when { ...; if step == 1 { return delta<dict<str, i64>>(updated: ["A": 7]) }; ...; invalidate(out) } }
IR    node demo.keyed::write_book @90
        input step#0: i64  active, required valid, uses value      output dict<str,i64>  writes one, revalidation yes
        handler @92 wake any:
          if core.eq<i64,i64>(read step#0 proved, 1, 0.0, 0.0) { publish delta make delta<dict>(updated: ["A": 7], removed: [])! ; leave }
          invalidate out
C++   ::hglrt::Invalidation invalidated_;
      if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_value(step_hgl), 1, 0.0, 0.0))
      { ::hglrt::keyed_publish(out_, invalidated_.admit(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 7}}), ::hglrt::set<::hgraph::Str>{}})); return; }
      (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
Rust  if rt::eq_i64(cx.value(self.step), 1, 0.0, 0.0) { cx.out(self.out).update(Str::lit("A"), 7).at(1)?; return Ok(()); }
      cx.out(self.out).invalidate();
```
The `Make` is the `Publish`'s own operand, so Rust writes the entry straight into the output and builds no dictionary. The `0.0, 0.0` are defaults lowering filled in. `out[key] = v` is the same `Publish` with a `path`; hgraph does not write it yet (nodes.rs:2768).

## 3. Level
**A tree, not a control-flow graph.** HGL value code has `if`, `switch`, `for`, `while`, an early `return` and failure; no `break`,
`continue` or jump (`hir::Stmt`). Both targets are structured, and so is today's C++: from a graph the C++ emitter would have to rebuild
blocks and nest operands again to print the same bytes. Only a source's `yield` needs a state machine in Rust (inferred: no stable
generators on the pinned Rust 1.100; to be checked); that is a later pass over the tree (§4).

| Question | Decided in the IR | Left to an emitter |
| --- | --- | --- |
| Order of evaluation | The stored order, left to right (EXPR-2, EXPR-13, EXPR-18). `ordered` says where it can be observed: more than one operand may fail, or one changes what another reads (calls.rs:716) | C++ holds operands in turn where `ordered`; Rust nests them |
| Temporaries | None. A construct says what is fixed before later steps: `Assign` (indices, the right operand, then the place is read), `Arg.pass`, `Switch.on`, `For.over` | How a value is held, and its name |
| Short circuit; null tests; reads of `T?` and `result` | `And`, `Or`, `If`, `Do` are forms, never calls. `IsNull`; `Take` with its kind and site; `proved` where the analyser proved it | Spelling |
| Checked arithmetic | Which operation: an `OpId` of core, its policies as arguments (NUM-2, NUM-3). Not expanded | The runtime's function of that id, both tested against one list |
| Copied, referred, moved | `Bind` and `Pass` from `copies`: a copy only where the place changes while the name lives; a move is `Own` at a last use (§5) | `const T` or `const T&`; `clone()`, `&` or a move |
| Net delta | Writes accumulate; the net is taken when the evaluation ends, by a failure too (END-5, ERR-8; my reading). `writes`, `read_between`, `revalidation` | Direct write or staging |
| What woke the node, which handler runs | `WakeBy`, the order of `guards`, `required` | Asked of the engine, or tested in `eval` |

Against drift: a printed form with goldens and a checker, as the Graph IR has; the Rust emitter reads no `hir` from its first day (a counted test at 0) and the C++ emitter's count falls to 0; the same evals are compared cycle by cycle on both targets.

## 4. hgraph: what stays out, and where equality costs
Stays in `hgl_hgraph`: `In`, `Out`, `Scalar`, `Port`, `REF`, input validity modes; loss records and the start time; the start filter of an
active `ref`; observers and counts of fixed lists; the result bundle and its mode scalar; the dropped-wake log; `KeyedEvaluation` and
when it is used (it follows hgraph versions, keyed.rs:574-588); `#line` and `source_location`; names; lambdas.

Where today's C++ bends the IR if every byte must hold:
1. **Coarse facts.** `revalidation` must mean "some handler invalidates and some handler writes" (nodes.rs:2505) to print `write_book`'s
   mark, though no write can follow its `invalidate`. The exact fact is by path. Move the coarse one first; refine it in its own change.
2. **Temporary numbers.** `argument_00_`, `outcome_00_` are numbered in the order the emitter prints. An IR printer must walk in exactly
   that order. I would compare modulo these numbers, with a normaliser in `scripts/compare-emit.sh`.
3. **Refusals.** A `target.unsupported` that is really the language's (#1942, evidence 3) changes code and text once lowering makes it; diagnostics are compared.
4. **Value code spelled by node context** (`selected_empty`, `observed`, `marks_invalidation`): the IR makes each a form (`Woke`, `Read.what`, `Take`). No byte changes.
5. **Sources.** C++ uses a coroutine. If both targets are to share the resumption logic (SOURCE-2 to 4), that C++ changes whole.

So: byte for byte for every move, modulo 2 and 3. Equivalence, proved by the eval goldens and core's packs with traces compared, for 1
and 5, each in a change that does only that, and for nothing else without a named reason.

## 5. Optimisation later
- **Fusing nodes** is IR to IR: a producer's `Publish` becomes a `Let`, the consumer's `Read` a `Local`, its `Modified` a bool. `Facts`
  (`pure`, `ticks`), `Input.uses` and `Output.writes` say when it is allowed. A site keeps its `NodeKey`: a failure names the node written (ERR-4).
- **Constants known at start.** `Given::Known` folds in lowering, with the one evaluator of `constant.rs`. `varies: AtStart` marks what
  is computed once in `start` and kept in the node. `Template.fixed` says where a whole piece can be merged when compiled.
- **No allocation.** `allocates` on each expression gives a checked "this handler allocates nothing". `Bind` and `Pass` leave no hidden
  copy; a `Make` under a `Publish` is written in place; `Assign.append` is in place; a last-use move is one more `Bind`.

## 6. Migration
Each slice lands alone: the C++ goldens are not edited, `compare-emit.sh` exits 0, the `hir` count falls, IR goldens are added.
Added to the architect's sketch: the whole `Node` stored from slice 1; `uses`, `writes`, `revalidation`; `Bind`, `Pass`, `Place`; `ordered`, `allocates`, `varies`; `Template`; the list of operations; slice 0.

| Slice | Moves into `hgl_lower` | Rust then runs |
| --- | --- | --- |
| 0 | **An experiment, not landed** (below) | |
| 1 | `Node` whole in `Lowered::nodes`, bodies `Typed`: parts, activity, `required`, `uses`, absent handlers, checks, timer; printed form, checker (N1 of #2929) | |
| 2 | Guards, `WakeBy`; `Let`, `If`, `Publish`, `Leave` (N2). Scalar expressions: reads, literals, `Widen`, `Not`, `And`, `Or`, `IsNull`, `Take`, `If` as a value; `fails`, `changes` (N3) | |
| 3 | `Call`: `OpId` from one checked list of core's natives (#1942 stage 6a), argument order, defaults, `ordered` (N4); the run's comparison (N5) | slice 1 of #2929 |
| 4 | Cells, `start` and `stop`, capabilities, timers, checks | `state` |
| 5 | Places: `Assign`, `Bind`, `Pass`, `Switch`, `For`, `While` | value functions whole |
| 6 | `Make`, deltas, `Publish` paths, `writes`, `revalidation`; lifted `admits`; forms and reader variants; `ref` | lists, dictionaries |
| 7 | `Template`; then windows, sources, services, adaptors | `map`, `switch`, `reduce`, and on |

**The riskiest question, first:** can one tree with no temporaries give both the same C++ and Rust that passes the borrow checker with
no copy beyond what `copies` says? Scalars prove nothing; places do: `book["b"] += { book["b"] = 3; ... }`, two `var` arguments under one
root, a `let` into a `var` that changes later. Experiment: write the IR by hand for the place cases of `demo.values`, `demo.composites`,
`demo.mutable_places`, `demo.var_places`, `demo.rebind_place`. A throw-away C++ printer must give today's lines modulo temporary numbers; a throw-away
Rust printer must compile with no `unsafe` and pass the same tests. Two to three days, a kept branch. If it fails, `Expr` needs explicit holds: to know before slice 2.

## 7. Rejected
- **A control-flow graph in SSA form** (as rustc's MIR). It serves optimisations that rustc and the C++ compiler already do on what we
  emit; ours are at node and graph level and work on the tree. It costs the byte comparison and a rebuild of structure in both emitters.
- **No value-code IR: a node description, and plans beside the typed tree** (#1942's recommendation of 19 Dec, "plans first"). The Rust emitter would print `hir::Expr` (about 60 kinds)
  and repeat each decision the C++ printer makes as it walks: order, holds, null reads. That is the 15,000 to 17,000 line emitter of #1942, and two printers that can differ silently.

## For the owner
1. **Form**: a) a tree with facts; b) a control-flow graph. Recommend a.
2. **Reach**: a) one value-code form for nodes, value functions, tests and graphs' value steps; b) nodes only. Recommend a.
3. **Equality**: a) every byte, always; b) every byte for moves, modulo temporary numbers and moved refusal texts, with equivalence only in named changes of their own (§4); c) equivalence only. Recommend b.
4. **A failure's place**: no rule asks for one (ERR-4, CRUN-6: node and phase). a) a rule: file and line of the operation that failed, the first in evaluation order, the same on both targets; b) each target's own. Recommend a; it also settles "which of two failures".
5. **Sources**: a) `Yield` stays in the tree and a shared pass makes the resumable form for Rust, hgraph decided later; b) both now. Recommend a.
6. **Operations**: a) one checked list of core's natives in the compiler, both runtimes tested against it, in slice 3; b) each target its own. Recommend a.
7. **Slice 0**: a) run the place experiment before slice 2's expressions; b) start at slice 1 and find out. Recommend a; slice 1 need not wait.
