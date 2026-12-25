# Review: node-ir (can the node IR carry all of HGL to both targets?)

Status: complete for the time allowed (25 min). Read at compiler `fmain`, spec `1d946aa6`. Nothing was built or run: every finding is proved by a quoted rule or quoted code, or marked "suspected". Not examined: `engine-core.md`, core conformance packs, the cheat sheet, `examples/`; `Template` and services were judged from the document and file lists only.

## Findings (most important first)

### P1-1. A source has no place in `Node`, and `Yield` drops three facts the Rust state machine needs
- Place: §1 `Node` (`kind: ... | Source`, but only `start`, `stop`, `handlers`), `StmtKind::Yield { after, value }`, §3 "a later pass over the tree", §4.5, slice 7.
- Program (SOURCE-1 illustration, spec control-flow-and-sources.md:1168):
  ```hgl
  export fn replay(const values: list<f64>, const every: duration = 1s) -> f64 {
      inject logger
      start { log_info(logger, "replay starts") }
      for value in values { let doubled = value * 2.0; yield every: doubled }
      stop { log_info(logger, "replay ends") }
  }
  ```
- What is missing, each proved by a quoted rule:
  1. **No body field.** A source "has no `when`" (SOURCE-1), so `handlers` is empty; the one block that holds every `yield` has nowhere to stand. Mend: `NodeKind::Source { body: Block }`.
  2. **`after` is wrong for a datetime.** SOURCE-2: "A duration is relative to current evaluation time; a datetime is absolute." SOURCE-3 gives three different outcomes for an absolute target (past: skipped, body goes on; current: publish now; future: suspend). `hir::Stmt::Yield` calls it `time`. Mend: `Yield { at_time: Expr, absolute: bool, ... }`, or leave it to `ty` and rename.
  3. **`publication` dropped.** `hir::Stmt::Yield` carries `publication: Publication` (Whole | Delta, TIME-7); the IR's `Yield` has none though `Publish` has `delta`. A source of `dict<..>` yielding a delta cannot be told from a whole. Mend: `Yield { ..., delta: bool }`.
  4. **What lives across a suspension.** SOURCE-4: "Locals survive suspension but are reconstructible, not recorded state. After restore the body restarts." Rust has no stable generators, so every local alive over a `Yield`, the position in each enclosing `for` (CTRL-17: `over` evaluated once) and the retained payload of a future target (SOURCE-3 "retains its payload and suspends") become fields of the node. The tree says none of this; the "later pass" must compute liveness over `If`/`Switch`/`For`/`While` with `Yield` nested in branches (`stamped`, spec :1246: `yield` in three arms of an `if` chain), i.e. it builds exactly the control-flow graph §7 rejects. Mend: say so, and make the resumable form a second IR (states + saved locals + resume points) produced once in `hgl_lower` and printed by both; give it a slice of its own before slice 7.
  5. **Failure-skipped turns** (SOURCE-3 "Agreed: if a captured failure ends the pass before a suspended source can run ... requests a turn one smallest step later") is engine behaviour the IR must at least flag (`Facts`), since the C++ coroutine gets it from hgraph and Rust gets it from nowhere.
- Byte-identity: §4.5 already concedes the C++ "changes whole". Then sources are not a "move" at all; say that slice 7 for sources is equivalence only, and that the C++ coroutine may simply stay on `Typed` forever (cheaper, and no rule forbids it).

### P2-1. Native nodes, native graphs and native adaptors have no `NodeKind`
- Place: §1 `NodeKind: Hooks | Lifted | Source`; `Target::Native(OpId, ..)` covers only value calls.
- Program (NATIVE-3 illustration): `native fn accumulate(value: i64) -> i64 { inject out; start; when; stop; }`.
- Rule: NATIVE-3 "A temporal implementation `{}` denotes a graph; `{ when; }` denotes a node"; NATIVE-4 "Selected injectables and hooks describe requirements; the provider must satisfy the same observable contract"; owner decision 1 "Native code becomes Rust as well."
- The Rust emitter must print the trait or signature a provider implements (inputs with modes, capabilities injected, which of start/when/stop exist, admitted failures, NATIVE-2) and the node shell that calls it. None of `handlers`, `facts`, `uses`, `writes` can be derived for a body the compiler never sees, yet fusing (§5) and input sizing read them. Mend: `NodeKind::Native { contract }` with every fact set to its most conservative value, stated; `NodeKind::NativeGraph`; adaptor contract (SVC-30) as its own kind or explicitly out of this IR.
- Also native types (NATIVE-6): "explicit capabilities ... ownership rules" - `Bind`/`Pass` decide copy vs move from `copies`, which knows no capability of an opaque handle. Suspected: a `let h = handle` of a non-copyable native type has no legal `Bind`. Needs a `Type` capability set (copy, eq, hash, order) the Rust emitter reads; this is also what decision 11 (cheap new types) needs.

### P2-2. "One form for ... tests" is not true of the listed kinds
- Place: §1 first paragraph; `StmtKind`, `ExprKind`.
- `hir::Stmt` has `Assert`, `AssertRaises { code, body }`; `hir::ExprKind` has `Eval { call, config, inherited, real_time }`, `Publications`, `Trace(Vec<Cell>)`, `TraceCompare`. None has an IR form. `test t { assert raises("numeric.division_by_zero") { ... } }` (TST-10) and `assert eval f(x: [1, _, 2]) == [2, _, 3]` cannot be written.
- Mend: either add `Assert`, `AssertRaises`, `Eval`, `Trace`, `TraceCompare`, or strike "tests" from the reach and say tests stay a separate lowered form (then the Rust emitter reads `hir` for tests and the "count at 0" claim of §3 is false).

### P2-3. Value-code kinds of `hir` with no IR form
Counted against `hir::ExprKind` at `fmain` (crates/hgl_analyser/src/hir.rs:945). Not expressible, or only by an unstated encoding:
- `StaticCallable` (a function passed as a value: `demo.callback_library`, `demo.bare_callback_templates`, `demo.function_arguments`). `Target::Anonymous(Box<Block>)` is a call target only; an argument that is a callable has no `ExprKind`, and a `Block` with no parameter list or captures cannot be a Rust closure (which locals it captures, by `Bind`, is exactly the borrow fact Rust needs).
- `ListComprehension { names, sequence, entry, ordinary_size, collection_size }` in value code, and `Range`. No loop-as-value form; `Do(Block{For ... append})` would need a `Var` the source does not have and loses the known size (`ordinary_size`) that lets Rust pre-size or use an array.
- `TagTest { success }` (`is ok` / `is err` on a `result`): `IsNull` is the only test; `Take` reads, it does not test.
- `EnumFrom` (may fail), `ErrorPart` (six parts incl. `Node`, `Phase`, `EvaluationTime`), `Error { message, code }` are presumably `Call`/`Part`/`Make`; say which, because `Part.step` has no variant for an error part.
- `Receive { form: Burst | Conflate, max_burst, call }` and `ServiceMember` (services): no form (see P2-6).
- Unary minus: only `Not` is a form; if negation is `Call(core.neg)` say so (it can fail for `i64::MIN`, NUM-2).
Mend: a table in node-ir.md, one row per `hir::ExprKind` and `hir::Stmt` variant, giving its IR form; the checker's test enumerates the variants so a new one cannot be forgotten.

### P2-4. Copies and moves are recorded on `Let` and `Arg` only; every other use of a place is a hidden copy in Rust
- Place: `Bind` (on `Let`, `For`), `Pass` (on `Arg`); §3 row "Copied, referred, moved"; §5 "`Bind` and `Pass` leave no hidden copy ... a last-use move is one more `Bind`".
- Program (`demo.var_places`): `const fn swap<T>(var a: T, var b: T) { let kept = a; a = b; b = kept }` at `T = list<i64>`.
  IR as specified: `let kept#2 (copy) = a#0 ; a#0 = b#1 ; b#1 = kept#2`. Rust must print `let kept = a.clone(); *a = b.clone(); *b = kept;`. The clone in `a = b` and the move in `b = kept` are on no IR edge: C++ copies silently (`a = b;`), so `copies.rs` never had to say it (it holds only `copied: HashSet<local>` and `references`, crates/hgl_lower/src/copies.rs:39; there is no last-use analysis at all today).
- Same hole: `Assign.value`, `Publish.value` reading a `Cell` (`return book` where `book` is `state`), `Return(Some(Local(var)))`, `Make.parts` reading places, `Cell` initialisers reading a `Setting`.
- "A move is `Own` at a last use" is a category error: last use is a fact of the use, not of the binding.
- Mend: put the fact on the read: `ExprKind::Local/Cell/Part/Setting` gain `take: Refer | Copy | Move` (or wrap in `ExprKind::Copy`, `ExprKind::Move`), computed by one new pass in `hgl_lower` (liveness). The C++ printer ignores it (bytes unchanged); `allocates` becomes true where a `Copy` of a heap type stands. Slice 0 must include `swap<list<i64>>`, `return state_dict`, and `[a, a]`.

### P2-5. `ordered` is documented differently from the rule that prints today's bytes, and `CopyBack` hides two semantic facts
- Place: §1 `Call.ordered`, §3 row 1 ("more than one operand may fail, or one changes what another reads (calls.rs:716)").
- The emitter's rule (crates/hgl_hgraph/src/emit/calls.rs:423, :715): hold every argument when `changing` (ANY argument changes anything: `arguments.iter().any(|a| changes(&a.value))`), or any is `Held::CopyOut`/`Held::Steps`, or more than one may fail. "Changes what another reads" is narrower: it would nest `f({ count += 1; count }, 1 // z)` where C++ today holds, and with unspecified C++ argument order the failure could come before the increment while Rust increments first: a visible difference after a captured failure (ERR-8), against decision 10.
- FN-15 rules it (functions-and-phases.md:885-894: "The place is looked up once ... keys, are evaluated in written order with the call's other arguments ... fail the call after every argument. A function that fails leaves the place holding what its parameter held when it failed"); node-ir.md carries it only as the names `Place` and `CopyBack`. The emitter's comment (calls.rs:730): "written back in parameter order on both normal return and failure. Every place is looked up after the last argument." A Rust emitter printing `f(&mut row[i], g()?)` looks the place up first (other failure order) and `?` skips the write-back. Mend: define `ordered` as the code does; in §3 state for `Pass::Place` "indices in argument order, the place after the last argument" and for `Pass::CopyBack` "written back in parameter order, on failure too", each with its rule.

### P2-6. Services, adaptors and channels are a line in slice 7 with no IR at all
- Place: slice 7 "then windows, sources, services, adaptors"; nothing in §1.
- `hir` has `Stmt::Output`, `Stmt::ChannelStatus`, `Stmt::Bind`, `ExprKind::Receive { form: Burst | Conflate, max_burst, call }`, `ExprKind::ServiceMember`; `hgl_lower` already has 12 files under `services/` (flow, admission, timing, connections) and `hgl_hgraph` has `services.rs`, `channels.rs`, `provider/adaptors.rs` (about 100 kB). The proposal does not say whether a service body is a `Node`, a `Template`, or stays the present services IR.
- Mend: one paragraph and one hand example (`services_wire` fixture) saying which; if "stays as lowered today, unchanged", say that the Rust emitter reads `hgl_lower::services` and the node IR is not involved. Must be settled before slice 4 fixes `Capability`, because a service call inside a node is a capability-like use.

### P2-7. `Template` cannot be judged: `map`, `switch`, `reduce` are named, not shown
- Place: `Template { graph, given, boundary, fixed }`; "what `map`, `switch`, `reduce` do with children stays the engine's".
- Missing facts a Rust engine needs to instantiate a child with no hgraph behind it: for `map`, which boundary port is the key and whether the child reads it (MAP-5); for `reduce`, the zero and associativity facts and the tree shape (RED-5); for `switch`, that "a changed selector stops" the old child before the new starts (CTRL-2) and which captures are `ref` (decision 12). `boundary: Vec<Port>` with a comment is not a definition. No worked example exists (§2 has three leaf nodes).
- Mend: a fourth example in §2: `fn totals(prices: dict<str, f64>) -> dict<str, f64> => map(prices, (k, p) => p * 2.0)` with its `Template`, `Port`s, and the sketch of the Rust start-up call; same for one `reduce` and one temporal `switch`.

### P2-8. References: `Designate` and `Mode` do not carry what decision 12 asks for
- Place: `Input.mode: Value | Ref`, `Output.designates`, `StmtKind::Designate { input, how, at: Option<Expr>, leaves }`.
- Programs (`demo.references`): `fn route(idx: i64, items: list<i64, 2>) -> ref i64 { when modified(idx) { return items[idx] } }` designates a child of a NON-ref input; `fn choose(...) -> ref i64 { inject out; ... out = low; ... return high; ... invalidate(out) }` mixes three kinds of write to a ref output.
  1. `at: Option<Expr>` is one step; `return holders[i].inner[k]` needs a path (`Vec<Step>` as `Publish`/`Invalidate` have). Suspected by reading; FN-16 not re-read for depth.
  2. A `ref` input's `uses` (`value | delta | modified ...`) is about the reference itself (does this node wake when the ref rebinds: `present` in the fixture counts `modified(target)`), not about the target. The IR does not distinguish "wakes on rebind" from "wakes on target tick"; hgraph's emitter does (`ref_start.rs`, "the start filter of an active `ref`", §4). A Rust engine must be told. Mend: `Uses` for `Mode::Ref` splits `rebinds` and `target`.
  3. `Output.forms` and `revalidation` are undefined for a `ref` output that is invalidated (`choose`, flag 0).

### P2-9. Byte-identical goldens: where it will stick
- **Slice 2/3 depend on slice 5.** `fails`, `changes`, `Held` and so `ordered` are computed by the emitter while it prints operands (calls.rs:423-790: `Held::CopyOut/Steps/Place/Last/Borrow/Reference/Value`, seven ways, chosen from C++ types such as `list<bool>` bit references: "an element of a `list<bool>` is read as the vector's reference to its bit"). `Pass` has six kinds; `Held` has seven and one (`Last`, `list<bool>`) is pure C++. Either the C++ printer recomputes `Held` from `Pass` + type (possible, but then slice 3 cannot land before `Pass` exists, i.e. slice 5), or C++ leaks into `Pass`. Mend: move `Pass` into slice 3, or state that slice 3's `Call` still asks the emitter for `Held`.
- **Temporary numbers** (§4.2) are worse than a normaliser: `self.temporary()` is one counter per node shared by `argument_`, `outcome_`, `writeback_` and bumped during printing, including printing that is thrown away (suspected: any speculative print). Comparing modulo numbers is right; say it is modulo the whole `[a-z]+_[0-9]+_` family.
- **Diagnostics order**: refusals moved to lowering are reported in lowering's walk order, not print order; `ci/unsupported_cases.toml` and diagnostic goldens change order, not only text. §4.3 names text only.
- **Mixed `Typed`**: a `Block` half lowered (an `If` lowered around a `Typed` statement) needs the C++ printer to enter the old printer mid-body with the old printer's context (`selected_empty`, `observed`, `marks_invalidation`, temporary counter, `#line` state). §6 treats `Typed` as free. It is the main cost of slices 2 to 6. Mend: lower whole bodies or none (`Typed` only at `Block` level of a handler), counted per node, not per expression.
- **`#line`/debug info**: only `at: Location` on `Stmt`/`Expr`/`Handler`. Instances (GEN-2) and inlined defaults (UNIT-7 "a default read with nothing in scope") have two places: where written and where instantiated/called. A debugger line and a failure's "file and line" (decision 10) for a failing default argument need the call site; the IR has one `at`. Mend: `at` plus optional `via: Location` for defaults and instances.

### P3
- `Guard` has `Valid`, `Modified`, `Holds`; `when all_valid(readings)` (`demo.windows` `total_when_ready`) and `when modified(data) && is_active(data)` (`demo.activity`) go through `Holds(Read{..})`, so "guards tested in order after the node-wide demand" silently mixes selector guards (which set subscription, TIME-3) with value guards. State that only top-level conjunct selectors become `Valid`/`Modified`.
- `Activity { input: LocalId, on }` and `Guard::Valid(LocalId)` have no path or pack entry; `hir::Header` has `subscribed_entries: Vec<PackEndpointSelection>`. Say that packs are expanded to inputs before this IR (`demo.pack_endpoint_guards`).
- `Publish` into a window output publishes an element, not the output's type (`fn collect(reading: i64) -> rolling_window<i64, 3, 2> { when { return reading } }`): neither `delta: false` (whole) nor a delta type. Add `Publish.form: Whole | Delta | Element`.
- `Check` "`EachEvaluation { reads }`": FN-20 timing relative to handlers (before the first guard?) is not stated; Rust needs the order.
- `Stmt::Inject` with `config` (`inject run_config{...}`, RUN-6) for applications and tests: no form.
- `Facts.pure` for a node with a `Capability` clock read: define (reads `evaluation_time` => not fusable across cycles).
- "No word of hgraph or C++": `Forms: Whole | Value | Nullable "as calls take it"` and `revalidation` ("a write checks `value.write_after_invalidate`") are named after emitter devices (`wholes.rs`, `Invalidation::admit`). Define both by language rule only (ERR-15, TIME-7) or move them to §4.
- Rust 1.100 "no stable generators (inferred; to be checked)": check it before slice 0, it decides P1-1.

## The constructs, one by one

E = expressed; P = expressed in part (fact missing, finding named); N = not expressed.

| Construct | Verdict |
| --- | --- |
| Node with `when` handlers, guards, wake | E |
| Lifted value call (FN-6) | E (`admits`: FN-11 fields named, not defined) |
| `state`, `cache`, `start`, `stop` | E |
| `inject clock/logger/store/out/scheduler/alarm` | E; `run_config{...}` N (P3) |
| `expect` checks | P (order vs handlers, P3) |
| Scheduler, alarm, `scheduled()` | E |
| `activate`/`passivate`/`is_active` | E for whole inputs; pack entries by expansion only (P3) |
| `invalidate(out)`, `out[k] = v`, deltas | E; ref outputs P (P2-8) |
| `ref` inputs/outputs, designation | P (P2-8) |
| Windows (`rolling_window`) write and read | P (element publish, P3) |
| Source, `yield` | N (P1-1) |
| Native value fn / operator candidate | E (`Target::Native`) |
| Native node, native graph, native adaptor, native type | N (P2-1) |
| Services, channels, adaptors, `receive` | N (P2-6) |
| `map`, `reduce`, temporal `switch`/`if`, `capture` | P: `Template` undefined in detail (P2-7); wiring stays Graph IR |
| Value functions: `let`/`var`/places/`for`/`while`/`switch` | E, less copies on uses (P2-4), comprehension, range (P2-3) |
| Function values, callbacks, anonymous blocks | N as values (P2-3) |
| `result`, `T?`, `error` parts | P: `TagTest` missing (P2-3) |
| Generic instances (GEN-2) | E by `NodeKey`; instantiation site for debug N (P2-9) |
| Tests: `assert`, `assert raises`, `eval`, traces | N (P2-2) |
| Applications (`demo.apps`), run config | N: not mentioned |
| Debug information | P: one `at`; no `via` (P2-9) |

## Twenty-four programs (compiler fixtures `crates/hgl_hgraph/tests/fixtures`, spec illustrations)

| # | Program | Verdict |
| --- | --- | --- |
| 1 | `demo.temporal` `add_one` | E |
| 2 | `demo.timing` `alarm_asked_once` | E |
| 3 | `demo.keyed` `write_book` | E (coarse `revalidation`) |
| 4 | `demo.activity` `gated` | E; `is_active` guard via `Holds` |
| 5 | `demo.activity` `bindings` (same input bound twice) | E; "activity belongs to the binding" is the engine's, say so |
| 6 | `demo.references` `pick` | E |
| 7 | `demo.references` `present` | P: rebind vs target wake (P2-8) |
| 8 | `demo.references` `choose` | P (P2-8.3) |
| 9 | `demo.references` `route` | E (one step); deeper N |
| 10 | `demo.references` `sampled<T>` | E by instance |
| 11 | `demo.windows` `collect` | P (element publish) |
| 12 | `demo.windows` `total_when_ready` | E via `Holds(all_valid)` |
| 13 | `demo.windows` `total` (value `for` over a window read) | E; `Read` of a window as `list<i64>`: whether it copies is not said (P2-4) |
| 14 | `demo.var_places` `swap<T>` | P (P2-4) |
| 15 | `demo.var_places` `both(var a, var b)` under one root | E only if slice 0 succeeds (P2-5) |
| 16 | `demo.mutable_places` `set_then_fail` | P: write-back on failure not stated (P2-5) |
| 17 | `demo.mutable_places` `set_read_book` | E (`Pass::Copy` for `seen`) |
| 18 | `demo.natives` `ratio`, `whole` | E |
| 19 | spec `examples.native` `accumulate` | N (P2-1) |
| 20 | spec `examples.source` `two_values`, `counter`, `replay` | N (P1-1) |
| 21 | spec `examples.closing_prices` `stamped` | N (P1-1.4) |
| 22 | spec `examples.closing_prices` `day` (`capture`) | wiring: Graph IR; failure-skipped source turn N |
| 23 | `demo.callback_library` (function passed as value) | N (P2-3) |
| 24 | any `test` with `assert eval ... == [...]` | N (P2-2) |
| 25 | `hgl_lower` fixture `services/wire.hgl` | N (P2-6) |
| 26 | `hgl_lower` fixture `mapping/m.hgl` | P (P2-7) |

## Six by hand

**1. `replay` (source).** Cannot be written in the IR as given. What it needs:
```text
node source examples.source::replay @..
  setting values#0: list<f64>   setting every#1: duration   capability logger#2   output f64 writes one
  start: eval core.log_info(logger#2, "replay starts")      stop: eval core.log_info(logger#2, "replay ends")
  body:  for value#3 (refer) in values#0 { let doubled#4 (own) = core.mul<f64,f64>(value#3, 2.0)! ; yield relative every#1 whole doubled#4 }
resumable form (missing): saved { for_position: usize, payload: f64 } ; states S0 (not begun), S1 (after yield, in loop), Done
```
Rust: `value#3 (refer)` borrows `self.values` across a suspension: must be an index, not a reference. No IR fact says so.

**2. `stamped` (yield in three arms).** `body: { yield absolute add(t,3us)! whole 7 ; let at#1 = clock.evaluation_time ; if eq(at#1, add(t,3us)) { yield .. 3 } else if eq(at#1, add(t,4us)) { yield .. 4 } else { yield .. 5 } }`. Three resume points inside an `If` value chain; `at#1` is dead after the test, so nothing is saved, but only a liveness pass knows. SOURCE-2 "time once, then payload once, before target validation": `Yield` must say the order time, payload, then validate (a failing payload wins over a non-increasing target, decision 10).

**3. `choose` (ref output, three writes).**
```text
node demo.references::choose   input flag#0: i64 active, required valid   input low#1: i64 ?mode   input high#2: i64 ?mode   output ref i64  writes many?, revalidation yes
  handler wake input, modified [flag#0]:
    if eq(read flag#0, 1) { designate low#1 how=?  }         // `out = low`: no `leaves`
    if eq(read flag#0, 2) { designate high#2 how=? leaves }   // `return high`
    if eq(read flag#0, 0) { invalidate out }
```
Unknown from the document: `Mode` of `low`/`high` (not declared `ref`, yet designated: are they subscribed? `active`?), the values of `Designated`, and whether `flag == 1` then `flag == 2` in one evaluation (impossible here, possible in general) is "one cycle one change" checked by `revalidation`.

**4. `swap<list<i64>>`.** Given under P2-4; the IR lacks the clone and the move.

**5. `collect` (window).** `handler wake any: publish <element> read reading#0 proved ; leave` with output `rolling_window<i64,3,2>`: needs `Publish.form = Element`; `Output.writes one`. Reader `total_when_ready`: `guards [Holds(read readings#0 what=AllValid)]`, body `publish call total(read readings#0 what=Value)`: the `Read` gives `list<i64>`; whether Rust passes a borrowed slice of the ring (two pieces when wrapped) or allocates is not derivable; `allocates` on `Read` must be defined by type.

**6. `accumulate` (native node).** `node native examples.native::accumulate  input value#0: i64 active?, required?  output i64  capability out  hooks start when stop`. Every `?` is unknowable: conservative defaults must be written down (active, not required, uses all, writes many, read_between yes, fails yes, allocates yes, not pure).

## For the owner
1. A `yield` whose time is a datetime in the past is skipped (SOURCE-3 agreed) but SOURCE-2 to 4 are otherwise only proposed: a) agree them before the source slice; b) build Rust sources on the proposal. Recommend a.
2. A native node on `hgl-rust`: a) the provider is a Rust trait the compiler generates from the contract; b) a C ABI. Recommend a (decision 1).
3. Tests on `hgl-rust`: a) the node IR carries `assert`, `eval`, traces; b) tests keep their own lowered form. Recommend b, and strike "tests" from node-ir.md.
