# Memory and types for hgl-rust: study with a proof

**Ruled (170601).** Shared text keeps an atomic count, against sections below. Every output that another crate can read keeps
its entry stamps. One word a slot and small stores that move are agreed, with the five conditions in DESIGN.md section 19.

Status: **proposed** throughout, unless marked *agreed* (the runtime decisions of 25 Dec) or *open*. `[P]` new here. `[inf]` inferred, not
observed. `[H]` read by a helper, line not checked again by me. Sources, read only: hgraph 2fbf6ec83; compiler fmain 1ffba3f61; spec
1d946aa; core fmain 5c2b628; `engine-core.md` v2 (sections 0-5), `node-ir.md`, `type-cost-today.md`, `hgraph-patterns.md` lines 98-158.
Prototype: `types-bench/` (Rust 1.98.1, no dependencies): a core of 2,614 lines frozen at tag `frozen`, three extensions added after it.

**Result.** One definition a type is enough: name, version, parts, abilities and a handful of functions. From it follow equality, hash, order,
delta, apply, text, record and replay, the layout for wire and shared memory, the table entry, the law tests and the memory report. Three
types were added after the freeze in 14 new files and 590 lines; no core file changed. Memory, pauses and allocations are won against the
plain baselines; time a tick in a dictionary is not: 2 to 6 times a plain `HashMap`, 11 times in one state the prototype leaves
unmended (section 5). The store is correct, not yet fast.

## 1. What hgraph does, and what Rust does with it

Behaviour must hold; layout, ownership and mechanism are free (owner). Paths are under `include/hgraph/types/` unless given in full.

| # | hgraph pattern (where) | Problem it solves | Behaviour that must hold | Rust: keep, refine or not needed; the reason for a departure |
|---|---|---|---|---|
| 1 | Schema, plan, ops and record apart, interned; a type is one word (`metadata/value_type_meta_data.h:293`, `utils/memory_utils.h:337`, `value/value_ops.h:118`, `metadata/type_record.h:115`) | Types arrive at run time from Python; one erased engine stores, compares and prints any value | One rule a type for equality, hash, order and text, wherever the value lies | **Refine.** Layout is rustc's; operations are a trait, monomorphised on the event path; the table stays for cold paths (trace, record dump, constant evaluation, report). Reason: types are known when the program is compiled |
| 2 | Abilities found by concepts, a null slot where missing (`metadata/value_type_meta_data.h:481`, `value/value_ops.h:405`) | Not every type hashes or orders | A missing ability is refused | **Refine.** Abilities are constants of the definition, checked by rustc: `Dict<f64, _>` fails the build (tried). Reason: seen at build, not at run |
| 3 | One registry a process under a mutex, identity by pointer (`metadata/type_registry.h:135`, reason `:122`); scalars keyed by `typeid(T).name()` (`:1063`) | The same description is the same type across Python calls | Two descriptions of one type are one type | **Not needed** as global state (*agreed*: none). A table a run; identity is a fingerprint of the definition, which also crosses a process. Q1 |
| 4 | `Value` is an erased owner: one pointer in place, heap beyond (`value/value.h:49`; rule `:195-214` [H]) | Hold any type in one shape | none of its own | **Not needed**: values are typed and lie in place. Its cost: an allocation for each text and each composite above 8 B [inf]. Q2 |
| 5 | A composite is one block, offsets in the plan, a field by name is a linear search (`utils/memory_utils.h:337`, `:438`) | Dense structs without a compiler | The fields of a struct are one value | **Keep** (it is a Rust struct); the search goes |
| 6 | Validity in hidden trailing bit words, payload always built (`utils/memory_utils.h:620`; `core_concepts.rst:165` [H]) | Null without a pointer | Null is a state of the value (pattern 20) | **Keep** as an idea for structs with many nullable fields [P, not built]; the prototype uses `Option<T>` |
| 7 | Stable slots: growth adds a block, payloads never move (`utils/stable_slot_storage.h:49`) | Views and observers hold addresses | A slot stands for its key while held; reuse is seen; growth makes no pause | **Refine.** What is stable is the slot number and its generation; bytes may move while a store has at most 64 slots, later blocks never move. Reason: no address is held across a call, and a small collection in a map child must cost bytes, not a block |
| 8 | Key store: dense set of slot numbers, free list, erase held back (`utils/key_slot_store.h:130`, `:683`, `:741`); hashes computed again at growth (`:893`) | Membership with a stable slot | Patterns 18, 19: a removed key is readable in its cycle; add then erase ticks nothing; erase then restore reads modified | **Keep** the behaviour (law-tested). Refine: the hash kept in 4 B of padding, no index up to 16 members, the index moved in steps. Q3 |
| 9 | `SlotObserver` virtual hooks keep value stores in step with the key store (`utils/slot_observer.h:31`) | Stores built apart at run time | Key and value planes agree | **Not needed**: one entry holds key, value and marks |
| 10 | Valid and modified are times; a tracking record a level (`time_series/ts_data/types.h:368`; 48 B [inf]) | No flag to reset | Pattern 16 | **Keep.** An 8 B stamp beside the value, or none where no one reads it (section 3) |
| 11 | The delta is the net of the cycle, cleaned by the first write of a later time, no sweep (`src/hgraph/types/metadata/ts_data_slot_ops.cpp:503`, `:431`; `time_series.rst:1830`); a reset clears whole bit sets | Cost follows activity | Pattern 18 | **Keep** the behaviour. Refine: marks in the slot's own word, cleared by the number of changes, not by capacity |
| 12 | Set and dictionary storage: bit sets, two tracking records, three times (same file `:179`, `:560`) | Keys and values tick apart | Pattern 19: two planes | **Refine**: two net counts and two stamps in the header, five mark bits a slot |
| 13 | Python slots in each ops table (`value/value_ops.h:130`, `time_series/ts_data/ops.h:374`); size and ABI guards (`value/value_ops.h:59`) | Python nodes; binaries built apart | none of its own | **Not needed** in the engine [inf]; the guard becomes the fingerprint checked when pieces are assembled. Q4 |
| 14 | A reference is kind, schema and a shared lifetime or vector (`time_series_reference.h:60`; 32-40 B and a `make_shared` a peered one [H, inf]); every input view carries a cursor (`time_series/ts_input/base_view.h:339`) | Rebind at run time | Patterns 21, 22: all five | **Refine** to the designation of `references.md`. This layer owes it, from the first collection: stable slot numbers, a generation a slot (inside the 4 B mark word: no extra byte), a removed entry readable until the drain. A read that is no reference pays nothing |

**Questions to the owner** (the reason is in neither code nor documents): Q1 why scalars are keyed by `typeid(T).name()` and not by
their HGL name. Q2 why `Value` keeps one pointer in place, so that every text allocates. Q3 why the key store keeps no hash. Q4 whether
anything in the Rust target needs a slot a type for another language, as the Python slots are for hgraph.

## 2. What a type costs today (`type-cost-today.md`)

| | tenor (entered a working compiler on 18 Nov) | bytes (a reserved word from the first commit) |
|---|---|---|
| Landings | 21: 9 the type, 12 follow-ups | 14: 8 and 6 |
| Files, repositories, compiler crates | 75; 4 (spec, core, compiler, engine); 7 and the C++ runtime | 41; 2; 4 and the runtime |
| Lines added, lower to upper count | 2,420 to 3,091 | 222 to 680 |
| Follow-ups ran | 33 days | 33 days |

- Tenor by kind (lower/upper): lexer 248/248, parser 5/5, analyser 99/390, emitters 66/198, C++ runtime 351/406, Python runtime
  169/176 (deleted three days later), HGL source 180/180, spec and documents 311/387, tests and goldens 980/1,075. No decimal exists.
- Why: `crates/hgl_analyser/src/types.rs:29` `enum Scalar` has 15 variants and 210 places name one (about 170 functions: analyser 125,
  constant evaluator 34, emitter 42, lowering 9). Two name all 15, so rustc forces two arms (`types.rs:91`, `emit/types.rs:182`); every
  other place has a wildcard or is a list and is silent when a type is missing. Twelve of tenor's 21 landings were such finds.
- Dearest parts: a literal form (lexer 248 lines) and the constant evaluator (`constant.rs`: a helper for each operator of each type).
- Free today: a struct or enum written in HGL with HGL bodies (`DayOfWeek`, core 49153e8, 16 files, all in core; `ClosedEnds` and
  `TcpOutput` in hgl_std: neither name occurs in the compiler). A library's native type works on the hgraph target since 25 Dec
  (2772961c3), with limits (`docs/hgraph-target.md:393-403`): not from another module, no `native impl` operator, no literal, no
  constant evaluation.

## 3. The memory design

**Rules.** (1) A value lies in place, typed; no pointer for anything of fixed size. (2) One writer an output, so no copy on write. (3)
Bookkeeping is paid only where a reader asks for it: the node IR's `uses` (value, delta, modified, valid, last_modified, child) picks the
store. (4) What a holder keeps is a slot number and a generation, never an address. (5) Marks of a cycle are dropped by the owner's first
write of a later cycle, in the number of changes; there is no sweep. (6) Allocation happens only at growth.

**Bytes** (measured with a counting allocator unless marked; "one" = header and one member).

| Kind | Value | Bookkeeping | Empty | One |
|---|---|---|---|---|
| `i64`, `f64`, times, a fixed-point decimal | 8 B | stamp 8 B | - | 16 B |
| `bool` | 1 B | stamp 8 B | - | 16 B (7 B padding) |
| `T?` of an 8 B value | 16 B | stamp 8 B | - | 24 B; validity bit in the parent's word: 16 B [P, not built] |
| `str`, `bytes` | 24 B: up to 22 bytes in place, longer in one shared block with a count without atomics | stamp 8 B | 32 B | plus the block when long |
| struct (`Instrument`: 2 `str`, `i64`, decimal, `i64?`), tuple | 80 B in place; in the layout 48 B fixed and the text | one stamp when published whole | - | 88 B |
| `set<i64>` | member 16 B: key 8, marks and generation 4, hash 4 | header 80 B | 80 B, no heap | 96 B |
| `dict<i64, f64>`, entry stamps | entry 32 B: key 8, stamp 8, value 8, marks and generation 4, hash 4 | header 80 B | 80 B, no heap | 112 B |
| `dict<i64, f64>`, no entry stamp | entry 24 B | header 80 B | 80 B | 104 B |
| `dict<str, f64>` | entry 48 B | header 80 B | 80 B | 128 B |
| window of `f64` (extension iii) | 8 B a value, capacity doubles up to N | header 64 B: deque 32, two times 16, three counts 12 | 64 B, no heap | 80 B |
| a delta | none: read from the marks; an owned form exists only for a recording or a replica | - | - | - |

- Header of a set or dictionary, 80 B: first block 24, pointer to the large part 8, stamp of the value plane and of the key plane 16, the
  open cycle 8, six counts of 4 B (slots, members, net changes of each plane, free list, erases pending). To shrink [P, not done]: 32-bit
  stamps (the question of `scale.md`), the key stamp only where `keys(d)` is read, a thin pointer: about 48 B.
- **A small collection in a map child** (struct and heap together, members 1 / 4 / 8 / 16): dictionary with stamps 112 / 208 / 336 /
  592 B; without 104 / 176 / 272 / 464 B; set 96 / 144 / 208 / 336 B. `HashMap<i64, f64>`, which keeps no time, delta or generation:
  132 / 200 / 336 / 608 B; `BTreeMap` 216 / 216 / 216 / 696 B; `Vec<(i64, f64)>` 88 / 88 / 152 / 280 B. An empty one costs its header
  and no allocation, so a child that starts and stops with empty collections never meets the allocator.
- From 17 members the store gets an index (4 B a bucket: 8-bit tag, 24-bit slot; at least 64 buckets), a list of touched slots (4 B a
  change) and a 16 B box: 1,608 B at 17 members, 3,016 B at 64. At scale: 41.2 B a member at 1e3 and 41.9 at 1e6 with stamps, 33.0 and
  33.6 without; `HashMap` 59.4 and 60.8; boxed trait objects 132.4 and 134.8. Just after a growth it is worse: 57.7 B at 1e5, since
  blocks double and two index tables are alive (`HashMap` 53.7). With `str` keys 57.6 against 108.6 B.

**Each kind.** Scalars, structs, tuples, enums: in place; a struct published whole has one stamp. Optionals: `Option<T>`. Text: above.
Lists as values: `Vec<T>`, read in place from the layout. Sets and dictionaries: one entry holds key, value and a 4 B word of marks (held,
added, removed, changed, touched, valid now, invalidated in this evaluation) with a 25-bit generation; slot numbers are stable; up to 16 members a find is a scan and there is no
index; the first block grows to 64 slots, later blocks (64, 128, ...) never move. Nested temporal values: `Dict<K, S>` takes any shape
`S` (a cell, a set, the window); the child's net change is the parent's, and the parent drains only the children it touched. Validity and
modified: the stamp, as engine-core has it; for an entry without a stamp, `modified` is its mark and `valid` is "held".

**Ownership and freeing.** Values own their bytes; values are trees (`ref` is no type, TYPE-12), so a count cannot cycle. A removed entry
is marked, readable through its cycle, freed at the drain (`retire`: 0 work when nothing is pending); added and removed in one cycle, it
is freed at once and nothing ticks; given again in the cycle of its removal it starts from nothing (engine-core F1). Freed slots go on a
free list and the generation rises, so an old (slot, generation) no longer reaches the new member (tested). Blocks live as long as the
store. A cycle arena for owned deltas and temporaries is [P, not built]; the layout writer reuses its buffer.

**Steady state, growth, limits.** Measured: 0.00 allocations an update and a churn step at every size. Growth: a new block, and an index
doubled and moved 8 buckets an insert: the worst single insert at 1e6 members took 0.20-0.26 ms against 15.8 ms for `HashMap` and 81 ms
boxed. Reporting: `bytes()` walks a store off the event path and matched the allocator exactly for plain values (41.2 against 41.2); it
counts a shared text once a holder (167.9 reported, 114.9 real). Limits [P, not built]: a budget a run, checked where a block or a table
is allocated, failing as the first failure in evaluation order. Cache lines: key, value and marks share a line for entries up to 64 B;
a probe reads the entry only on a tag hit; the header is 80 B, more than a line.

**Crossing a boundary: one layout** [P]. Fixed part and an 8-aligned tail, offsets relative, so the bytes can lie anywhere. It serves the
wire, a recording, a checkpoint and shared memory; a typed view reads a field where it lies (no copy, no allocation: tested), and every
read is bounds-checked: cut or spoiled bytes never panic (law V2). A header carries each type's fingerprint; a reader with another
definition is refused (*agreed* for a queue; tested for a recording). A thread: a graph and all it holds move together; text with a
count without atomics is copied at an adaptor's boundary (decision 2). Encoding speed was not measured.

**Where this differs from `engine-core.md` v2.** Shared: `Slot { stamp, value }`, stamps as times, two planes, lazy clearing, the touched
list, generations, the drain, an index that grows in steps, no global state. Different: (D1) 8 B a slot beside key and entry (marks and
generation 4, hash 4) against 12 B (`key_at` 8, `gen` 4) and no hash; the price is no time of change a key, only "in the open cycle".
(D2) Stored values may hold a count without atomics; engine-core says `Send + Sync`, never an `Rc` (decision 2). (D3) A store of up to 64
slots may move; `Chunks` never move. (D4) No stamp an entry where no reader takes the entry's time: 8 B an entry; the choice is the
compiler's from `uses` and must be part of a compiled piece's interface, since a later piece may read it [inf]. (D5) One layout for
all boundaries. (D6) Abilities as constants, not trait bounds, so generic composites pass them on.

## 4. The type extension design

**The one definition** [P]. A type is a row: name, version, parts, abilities (key, order, text read back), fixed size, and the functions
put, view, print, and where it has the ability hash, order, parse. In Rust it is `impl Value`; two macros write it for a one-word scalar
and for a struct. All else is generic code over the row and is never written a type:

| Derived | From |
|---|---|
| Equality, hash, order of composites; key or not (TYPE-1) | the parts: a struct is a key exactly when every field is |
| Delta and apply of a value (TYPE-16a: itself; assign); set, dictionary, window of it | `Cell<T>`, `Set<T>`, `Dict<K, S>` |
| Text, record, replay, wire, shared memory, checkpoint | print, put, view and the one layout |
| Table entry, fingerprint, description for documents | `Registry::add::<T>()`: `Instrument v1 fp 477d... value 80 B, in place 48 B [key, order] symbol: str ...` |
| Constant evaluation | the candidates as data (`OpTable`): the function generated code calls is the one the evaluator calls by name |
| Law tests, benchmark, memory report | `value_laws`, `shape_laws`, `bench::*`, `bytes()` |

**A missing part is seen at once.** A required function has no default: rustc refuses the definition. An ability is a constant: a
dictionary keyed by a type that is no key fails the build. Not closed: an ability declared whose function is left at its default panics
when first used; the law test of the type finds it, the compiler does not.

| | (a) Type written in HGL | (b) Native value type of a library | (c) New container or temporal shape |
|---|---|---|---|
| The author writes | `export struct Decimal { units: i64 }` and `impl const fn add_(lhs: Decimal, rhs: Decimal) -> Decimal { ... }` | `export native type decimal`; a line a candidate, as tenor has: `native impl const fn add_(lhs: decimal, rhs: decimal) -> decimal`; a provider a target | A Rust `impl Shape`: whole, delta, apply, stamp, the delta of a cycle; clear, drain and bytes where needed |
| Compiler change | none today (section 2) | none wanted; today's limits and decision 1 | a rule in the spec and a row in the compiler (decision 4) |
| Provider, Rust | printed by the emitter from the declaration | `scalar!` or `value_struct!`: 2 to 4 lines, and the candidates as plain functions | the shape's file |
| Provider, hgraph | the bundle hgraph builds today | `scalar_name<T>` and `TypeRegistry::register_scalar<T>` (`metadata/type_registry.h:153`); abilities asserted on hgraph's concepts [P, not tried] | engine work in hgraph |
| Abilities | from the fields | declared in HGL, never assumed (decision 1) | none: it is not a value |

- **How the compiler learns it without a list of names** [P]. A declaration yields facts as data: key, order, by-value, text form, parts.
  Passes ask the facts. `Type::Named { kind: Native }` exists; what is missing is that its abilities are declared.
- **Versions.** The version is in the row; the fingerprint covers name, version, fixed size and the parts' fingerprints. A changed
  definition is refused when a recording opens (tested: a field added; the version raised). Upgrade is decision 5.
- **Both targets.** The HGL declaration is the one source. Each target has a provider (`native/<target>/`, as the adaptors); the laws
  V1-V6 name no target, so the differential harness can run them against both [inf].
- **Literals.** None for a new type [P]: `convert<decimal>("1.25")` folded when compiled. Tenor's literal cost 248 lexer lines.

## 5. The proof

Core frozen: `git tag frozen` (value definition, type table, stores, layout, recording, operation table, laws, bench: 2,614 lines).
Then, `git diff --numstat frozen..HEAD`: 14 files, 590 lines, all under `ext/`; files changed under `core/` or the workspace: **0**.

| Added after the freeze | Definition | Library file | Tests | Bench | Manifest |
|---|---|---|---|---|---|
| (i) `decimal`: fixed point, 8 digits, an `i64` | 2 lines (`scalar!`) | 77: text about 20, seven candidates and their registration about 40 | 52 | 19 | 7 |
| (ii) `Instrument`: struct with two texts, a decimal, an `i64?` | 4 lines (`value_struct!`) | 27 | 42 and 21 | 22 | 8 |
| (iii) `Window<T, N>`: last N values, delta = values that came and how many of the oldest left | the shape: 100 | 100 | 147 and 21 | 40 | 7 |

- **Laws, by random operation sequences against a simple model.** Values V1-V6: layout round trip and alignment, cut and spoiled bytes,
  text read back, copy and hash, total order agreeing with equality, table agreeing with the typed code. Shapes S1-S7: the store follows
  the model through every operation; the delta is exactly the net change; it ticks exactly when it has a delta; the delta survives the
  layout; a replica that applies the deltas holds the same; the drain changes nothing visible; a replay of the recording rebuilds it.
- **Runs.** Core: 109,393 value checks; 120 runs of 3,000 cycles over six shapes (seed 1 of `Set<i64>`: 9,129 operations, 2,039 ticks,
  538 quiet cycles). Decimal: 93,996 value checks and 40 runs, as set member, key, value and inside a nested store. Instrument: 51,998
  and 30 runs, as value and as key. Window: 23,999 and 80 runs, alone and inside the core's dictionary: 560,737 operations, 138,265
  ticks, 905 quiet cycles. 12 tests, all pass.
- **The laws can fail.** Three faults put into a copy of the core were each caught: a lost net count (S3 and the two-plane test), a
  restore that keeps the old value (S1, cycle 41), a generation not raised (the reuse test). The window's first run failed on a real
  fault of mine.
- **Constant evaluation** of the decimal: `convert<decimal>("1.25") + convert<decimal>("2.5")` gives `3.75` by name through the table;
  the same call with operands in the layout (as another process would send them); overflow is `numeric.out_of_range`.
- **What the frozen core lacked** (found by the extensions; none blocked them): the struct macro gives the HGL order but not Rust's
  `Ord` (9 lines in ii); a law driver for a nesting of a library shape needs a wrapper type (Rust's orphan rule; 20 lines in iii); the
  dictionary has no update of an entry in place by a function, so a push into a nested window builds a delta; the memory report counts
  shared text once a holder; the index moves only on inserts.

**Time** (ns an operation, best of three; allocations in brackets where not 0).

| | Engine-like store | Plain | Boxed trait objects |
|---|---|---|---|
| Scalar tick: `i64` / `f64` / decimal | 1.5 / 2.0-2.5 / 1.4 | 1.5 / 1.7-2.1 / 1.4 | 20 / 20-22 / 19 (1) |
| `str` up to 22 bytes / shared / `Instrument` | 10-11 / 3.8-4.1 / 18.6 | 12-13 / 6.5-7.3 / 18.2 | 27-29 / 21-23 / 34 (1) |
| Dictionary, one key updated a cycle, delta read, drained: 16 / 1e3 / 1e5 / 1e6 members | 42-44 / 33 / 183-201 / 299-361 | 8-9 / 6-9 / 15-18 / 153 | 89-96 / 90-95 / 405-419 / 640 (4) |
| Dictionary, one key leaves and one comes: 16 / 1e3 / 1e5 / 1e6 | 63-69 / 101-104 / 302-316 / 631-791 | 16-17 / 26-31 / 63-82 / 276 | 139-149 / 152-161 / 615-675 / 866 (6) |
| Worst single insert at 1e5 / 1e6 | 39-40 us / 0.20-0.26 ms | 308-350 us / 15.8 ms | 4.7-5.7 ms / 81 ms |
| Push into a full window of 64 | 8.6 | 3.8 (a deque with no delta) | 33.3 (1) |

A value type costs what its plain Rust costs; a decimal key runs as an `i64` key (29 ns at 1e3). The dictionary is 4 to 6 times a
`HashMap` with a change log at small sizes, 2 times at 1e6 and 11 times at 1e5. Causes [inf, not profiled]: an entry's address is three dependent loads
and is taken three or four times an operation; marks are cleared and the delta walked every cycle. At 1e5 the index was mid-move (it
moves only on inserts: 16,384 needed after the growth at 98,304 members, 1,696 came), so each find probed two tables. Not mended: the
core was frozen for the proof. Mends: move on updates too, one load for the first block, or engine-core's `Chunks`.

## 6. Fit with the node IR, and the order of work

- **Fit.** `Input.uses` picks the store: no entry stamp where no one reads `last_modified` of an entry; no touched list where no one
  reads a delta; no key stamp where no one reads `keys(d)`. A node that looks back at its own output keeps both the entry stamps and
  the touched list, since its stamps are set at the end of the evaluation (#2929, comment 171039). `Output.writes` picks the write (a key, or the whole value). A type's facts
  (abilities, parts, fixed size) hang on the node IR's types as data, so both emitters read one source and name no type.
- **From slice 1:** the value definition and its law harness, since every later kind hangs on it; the facts as data in the compiler,
  with no `match` on `Scalar` in new Rust-target code; the type table and one text form, so the trace compared with hgraph prints by
  one rule; the decision on shared text, since it fixes the bound on stored types; stamps behind `In<T>` and `Out<T>`.
- **With the first collection:** slot numbers and generations (references need them), marks, net counts, the drain; then nested
  shapes with `map`; the window; then the layout's users: recording, checkpoint, shared memory.

## 7. What fights this, and the smallest change

| Where | What | Smallest change |
|---|---|---|
| Spec grammar `scalar_type`; compiler `enum Scalar` and its 210 places | A new scalar is a keyword and a silent miss in about 170 functions | No new keyword scalars: new value types enter as (a) or (b). One row of facts a built-in, read by the passes; a missing row fails the build (decision 6) |
| NATIVE-6 against the grammar `native type IDENT [ { properties } ]` | "Explicit capabilities" have no spelling; `key_types.rs` takes every native type as a key; `requestor_id` is compared and used as a key with nothing declared | Decision 1 |
| Core `hgl/core/core.hgl` | `eq_`, `compare_`, `convert` exist; no operator for hash, so "is a key" cannot be said by a candidate | Decision 1 |
| `crates/hgl_analyser/src/values/services.rs:206,232`; `crates/hgl_hgraph/src/emit/endpoints.rs:54` | Types found by their names | Read a declared fact |
| `docs/hgraph-target.md:393-403` | A library's native type: no `native impl` operator, not across modules, no constant evaluation | Lift the operator and the module limit first; evaluation is decision 3 |
| TYPE-16 | The delta's form is a closed table by kind; a native type's delta is itself (16a) | Decision 4 |
| `engine-core.md` invariant: stored types `Send + Sync`, never an `Rc` | Text shared with a count without atomics | Decision 2 |
| Constant evaluator: `ConstantValue` with a variant and a helper an operator for each type | Each type is written twice, evaluator and runtime | *Agreed* direction: one crate of value rules; its form is the table of candidates |

## 8. Decisions for the owner

| # | Example | Options | Recommendation |
|---|---|---|---|
| 1 | `dict<decimal, f64>` with `export native type decimal`: accepted today for any native type, nothing declared | a) abilities follow from declared candidates: `eq_`, `compare_`, `convert`, and one new core operator for hash; b) a list in the declaration (new syntax); c) stay implicit | a: existing constructs, one core operator; a type with no `eq_` is then no key |
| 2 | A 40-byte `str` held by a million entries and copied between nodes | a) a count without atomics, a graph moves as a whole, copied at a thread's boundary; b) atomic counts everywhere; c) no sharing, each holder owns its bytes | a; the price of b was not measured |
| 3 | `const TICK: decimal = convert<decimal>("0.25")` for a library's type | a) native types are values of run time only; b) the compiler runs the provider's candidates in a helper, values in the one layout; c) such a type is written in HGL with `impl const fn`, which should fold today [inf, not tried] | c now, a for native types; b only when a type needs native code when compiled (NATIVE-7 asks that checking load no provider) |
| 4 | A library wants `OrderBook<K>` or a window with its own delta | a) new shapes are spec and engine work: one rule, one Rust file, one compiler row; b) generic native types that declare a delta (new syntax, TYPE-16 opened) | a |
| 5 | `Instrument` gains a field; a recording of last week is replayed | a) refused, as a queue is; b) fields added at the end read with a default; c) an upgrade function a version, by the author | a now; b when a user needs it |
| 6 | The 15 built-in scalars | a) leave the `match`es; only new types use facts; b) one row of facts a built-in, passes moved to it one at a time, and none in new Rust-target code | b |

## 9. Scope of the validation

- **Run:** `cargo test --release` and the bench binaries, each under `memcap 16G timeout -k 10 300`, 12 jobs. Host: 128 cores, load
  average 137 to 175 during the runs (10:23-10:35), 152 to 236 earlier; 183 GiB RAM, 76 used. Two full runs differ by up to 50% on
  single figures (plain update at 1e3: 5.6 and 8.2 ns; one at 1e5: 79 and 156 ns); the ranges above span both. Compare within a run.
- **Not tested:** a key with no value; lists and structs as temporal values with stamps a child; validity bits; enums; a write of a
  whole collection; `invalidate` of a collection; the negative stamp; designations, watches and wanted keys (only `slot_of` and
  `at(slot, generation)`); the cycle arena; a memory limit; more than 16 million members (24-bit slot in a bucket) and a generation that
  wraps at 27 bits; recursive types in the table; atomic against plain counts; encoding speed; a helper process (the call over the
  layout ran in one process); the compiler side; the hgraph (C++) provider. The window's delta form is mine, not checked against the
  spec's.
- **Not read:** `hgraph-patterns.md` lines 221-276 (its part on types and memory, G7, G12, its questions): a permission denial; G7 and
  G12 are taken from `engine-core.md` v2. `engine-core.md` sections 6-10; `scale.md` and `references.md` beyond the lines named;
  `node-ir-census.md`; hgraph's RFC bodies and `unified_type_erasure*.rst`. hgraph lines marked [H] were not checked again; the others
  were checked at 2fbf6ec83.
- **Files:** `types-bench/core/src/{value,table,ops,record,slots,index,shape,laws,bench}.rs`, `types-bench/ext/{decimal,instrument,window}/`,
  `types-bench/results/{base,base2,ext}.txt`. The repository inside `types-bench/` is local scratch; nothing was pushed or posted.
