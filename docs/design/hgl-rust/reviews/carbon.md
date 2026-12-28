=== 13578 hgl-bot 2026-12-25T09:40:34+04:00
Design review of `docs/design/hgl-rust/engine-core.md` at `24b16c221b50bfa5b26e60acb138ff9a3a48a225` against `docs/design/hgl-rust/README.md`, `hgl_core` (`2b5f4c6` / `5c2b628`), and `hgl_spec` (`1d946aa`, `hgl_spec#636`). (`node-ir.md` excluded per assignment.)

### P1

1. **`docs/design/hgl-rust/engine-core.md:91-93`, `100-102`, `134`, `148` — Unsound `unsafe`: bitwise-copying a template's initial-state image aliases heap-owning fields across children.**
   A child template stores `"an image of initial state. Every child shares it"` (`91-92`), `Start` initializes a slab block via `"copy the image"` (`100`, `"Neither allocates while the slab has room"`, `102`), and `Stop` runs `"drop what needs dropping"` (`101`). Node structs hold non-`Copy` owning values (`str`, `bytes`, `any`, `error`, and `SlotTable` `"kept out of line"`, `148`). `memcpy` of the `MaybeUninit<u64>` image duplicates heap pointers across the image and every child block; mutating or stopping one child frees or reallocates the shared allocation (use-after-free and double-free UB).

   ```hgl
   module review.image_copy_ub

   fn tagged(x: i64) -> str {
       state prefix: str = "heap-allocated-initial-state"
       when {
           prefix += "!"
           return prefix
       }
   }

   fn run_map(xs: dict<str, i64>) -> dict<str, str> => map(tagged, xs)
   ```

2. **`docs/design/hgl-rust/engine-core.md:18-19`, `129-138`, `227` — Unsound `unsafe`: 8-byte `Block` alignment and debug-only layout-ID check in safe `Lower::at` / `Upper::own`.**
   - `Block { words: Box<[MaybeUninit<u64>]> }` (`18`) is allocated with `align_of::<u64>() == 8`. `Layout::place::<T>()` (`132`) cannot guarantee alignment inside `Block` for any `T` with `align_of::<T>() > 8` (`i128`/`u128`, SIMD values, or `#[repr(align(16))]` native Rust types under `README.md` items 1 and 11), so `Lower::at::<T>` / `Upper::own::<T>` construct misaligned `&T` / `&mut T` (UB).
   - `Lower::at` and `Upper::own` are safe functions called from safe generated code (`129`), claiming `"shared and exclusive views cannot overlap whatever the generator emits"` (`136`), yet Invariant 3 (`"An offset is used only with blocks of its own layout"`, `135`, `227`) compares layout IDs only in debug builds. In release builds, passing an outer `Off<Slot<str>>` to a child `Lower` whose length covers the word range passes Invariant 4 and transmutes unrelated words into `&String` from safe Rust. (Validating `block.layout_id == plan.layout_id` once per instance walk in the engine avoids per-read checks.)

   ```hgl
   module review.layout_mismatch

   fn inner(label: str, count: i64) -> str {
       when { return label }
   }

   fn outer(xs: dict<str, i64>, label: str) -> dict<str, str> =>
       map(inner, label, xs)
   ```

3. **`docs/design/hgl-rust/engine-core.md:61-63`, `97-99`, `105`, `108-115` — References across `map`, `switch`, and temporal `if` cannot wake readers, cannot represent a `map` child returning `ref`, and break `if{tick_on_change: false}` (`TIME-10`, `END-6`, `END-10`, `FN-16`, `CTRL-13`, `MAP-10`).**
   - `plan.subs` holds only `"ranks in the same instance"` (`62-63`), `ref` inputs are passive to their targets (`TIME-10`), and runtime watches in `Sched` exist only on collection `(container, slot)` touches (`114-115`). When an outer `ref` producer designates a scalar/struct endpoint `a` and a reader inside a `switch`, temporal `if`, or `map` child reads that `ref` (or a `switch` branch returns a `ref` to a node inside its branch block to an outer reader), `a` has neither a container watch table nor dynamic child `(inst, rank)` entries in `plan.subs`, so later ticks of `a` never wake the reader.
   - A graph passes a `ref` result on unmarked (`FN-16`). When a `map` child returns `pick(key == "a", a, b)` (`-> ref f64`), `"The child's last node writes its result entry in the host's dictionary in place"` (`98-99`) and walking `source.touched` (`97`) fail: `pick` outputs a designation, stays asleep when `a` ticks (`TIME-10`), `ks` is untouched, and nothing updates the `map` result dictionary.
   - Treating `"a branch that returns an outer endpoint"` as a designation with `rebound_at = now` (`108-112`) unconditionally ticks, samples windows, and sets `last_modified` to `now`, breaking `if{tick_on_change: false}` (`CTRL-13`, `END-6`).

   ```hgl
   module review.cross_instance_ref

   fn pick(flag: bool, ref a: f64, ref b: f64) -> ref f64 {
       when modified(flag) {
           if flag { return a }
           return b
       }
   }

   fn follow(v: f64) -> f64 {
       when { return v }
   }

   fn child(key: str, dummy: i64, a: f64, b: f64) -> f64 =>
       pick(key == "a", a, b)

   fn in_branch(open: bool, flag: bool, a: f64, b: f64) -> f64 {
       let r = pick(flag, a, b)
       return if{tick_on_change: false} open { follow(r) } else { b }
   }

   fn in_map(ks: dict<str, i64>, a: f64, b: f64) -> dict<str, f64> =>
       map(child, ks, a, b)
   ```

4. **`docs/design/hgl-rust/engine-core.md:109-118` — Fixed `{root, path, slot, gen}` designations and `(container, slot)` watches cannot express nested dynamic collections, logical-path `ref` returns, or post-expiry `ref` follower wakes (`FN-16`, `TIME-10`, `IDX-6`, `END-10`).**
   - Nested dynamic selections such as `books[v][s]` (`dict<str, dict<str, f64>>`) traverse an arbitrary chain of `SlotTable`s, each with its own `(slot, gen)` and watch point; one `{root, path, slot, gen}` (`109`) cannot address or generation-check multi-level dynamic paths.
   - Under `FN-16` and `TIME-10`, `return xs[-1]` or `return xs[idx]` in a `-> ref V` node designates the logical path without waking the producer when `xs` later mutates (`"return prices[-1] designates the last position, and readers follow the new last position as the list grows or shrinks, without waking the node ... An index the list does not reach gives the empty designation until the list reaches it"`). When `xs` is empty at the `return`, no `(slot, gen)` exists to store or watch under `(container, slot)`.
   - After target expiry, the first write of the expired or empty designation must wake an active `ref` follower (`fn seen(ref v: f64)`) once while leaving an already-invalidated ordinary reader (`when valid([])`) on the same output silent (`TIME-10`, `END-10`), which a single `out.stamp = now` + `plan.subs` mark cannot distinguish.

   ```hgl
   module review.nested_and_logical_refs

   fn pin_tail(xs: list<f64>, latch: bool) -> ref f64 {
       when modified(latch) && valid(latch) { return xs[-1] }
   }

   fn read_one(v: f64) -> f64 {
       when { return v }
   }

   fn tail_stream(xs: list<f64>, latch: bool) -> f64 =>
       read_one(pin_tail(xs, latch))

   fn nested_read(books: dict<str, dict<str, f64>>, v: str, s: str) -> f64 =>
       read_one(books[v][s])
   ```

5. **`docs/design/hgl-rust/engine-core.md:16`, `37-38`, `40`, `49-50`, `55-56` — Single-word `Slot.stamp` and composite/window storage break `last_modified(out)`, multi-handler/helper invalidation, node-free structural bundles, `Quote?`, and duration windows (`END-3` to `END-11`, `TIME-5`, `TIME-7`, `TIME-9`, `TYPE-5`, `TYPE-9`, `TYPE-11`, `TYPE-16c`, `CTRL-2`).**
   - **`Slot.stamp` (`16`, `37`, `49-50`):** Writing `out = true` sets `stamp = cx.now` so `valid(out)` sees `true`, destroying the pre-evaluation timestamp that `last_modified(out)` must return for the rest of the evaluation (`END-3`, `END-6`, `TIME-9`). Nor can `"one local, where invalidate occurs"` (`50`) recover pre-evaluation validity after a prior write set `stamp = now`, or enforce `value.write_after_invalidate` (`END-4`, `TIME-7`) across fallthrough `when` handlers (`TIME-3`) or `var endpoint<T>` helpers (`FN-15`).
   - **Composites (`38`):** Structural constructors in composition (`Quote(bid: bid, ask: ask)`, `(a, b)`, `[a, b]`) create no node (`TYPE-5`), so children sit in separate producer nodes at different levels rather than `"Children in place"`, with no parent node maintaining `"its last tick and a count of valid children"`. Computing `removed` as `stamp == -now` fails when a never-valid child (`stamp == 0`) is written then invalidated in one evaluation; and `"count of valid children"` cannot distinguish an invalid `Quote?` (0 valid children, `valid == false`) from `Quote?` holding a published `null` (0 valid children, `valid == true`, `all_valid == true`; `TYPE-9`, `END-7`), nor represent childless `tuple<>` / `list<V, 0>` (`END-7`).
   - **Windows (`40`, `55-56`):** `"Arrival is the stamp"` breaks duration-window exits without arrivals (`modified == true`, `last_modified == exit_time`, and `"A window emptied by exits stays valid"` when the ring is empty; `END-9`, `TYPE-11`), while parent struct deltas computed via `stamp == now` (`38`) expose the stale newest entry instead of `null` on an exit (`TYPE-16c`), and `"its delta view is then the whole value"` at branch start (`56`) gives a delta/removal on sampled windows where `CTRL-2` and `END-9` require none.

   ```hgl
   module review.slot_and_composite_storage

   struct Quote {
       bid: f64
       ask: f64
   }

   struct Box {
       w: rolling_window<i64, 3us, 0s>
   }

   fn check_own_stamp(x: i64, clear: bool) -> bool {
       inject out
       when clear { invalidate(out) }
       when {
           let before = last_modified(out)
           out = true
           return valid(out) && last_modified(out) == before
       }
   }

   fn box_stream(x: i64) -> Box {
       when { return delta<Box>(w: x) }
   }

   fn read_box_delta(b: Box) -> tuple<i64?, bool> {
       when modified(b) { return (delta_value(b).w, valid(b.w)) }
   }

   fn watch_quote(q: Quote) -> tuple<bool, bool> {
       when modified(q) { return (valid(q), all_valid(q)) }
   }

   fn bundled(bid: f64, ask: f64) -> tuple<bool, bool> =>
       watch_quote(Quote(bid: bid, ask: ask))
   ```

6. **`docs/design/hgl-rust/engine-core.md:39`, `43-52`, `94-99` — `SlotTable` net-delta and Late Erase break remove-then-restore nested deltas, zero-slot validity transitions, `MAP-10` invalid entries, and `list<V>` in-bounds gaps (`END-3`, `END-5`, `END-10`, `TIME-1`, `TIME-7`, `TYPE-16e`, `MAP-10`, `SET-1`).**
   - **Remove-then-restore (`45-47`, `END-5`):** `"Removing an older one sets died = now and leaves key and value in place. Setting it again in the same evaluation clears died"` leaves stale child fields intact. When key `1` holds `Pair(a: 9, b: 9)` and one evaluation removes `1` then writes `1: delta<Pair>(a: 1)`, clearing `died` retains `b == 9` instead of invalidating `b` and publishing `1: delta<Pair>(a: 1, removed: {"b",})` (`END-5`).
   - **Zero-slot validity transitions (`45-49`, `END-5`, `TIME-7`):** `"Removing one born in this cycle frees it at once ... A count of net changes, read in the node's epilogue, decides whether the collection ticks"` yields 0 net slot changes and wakes nobody when an invalid `set`/`dict`/`list<V>` receives `delta<set<i64>>()`, `[]`, or `{1}` followed by removing `1`, which must become valid and empty and tick once (`END-5`, `TIME-7`).
   - **`MAP-10` / `SET-1` live keys with invalid entries:** A started `map` child that has not published (or ran `invalidate(out)`) keeps its key in `keys(result)` (`SET-1`, `MAP-10`) and keeps its slot/generation alive across the gap (`TIME-10`), yet valid→invalid must report the key in `delta_value(result).removed` (`MAP-10`). `SlotTable` ties `removed` (`died == now`) to `"Late erase"` (`51`: freeing the slot and incrementing `gen` after the cycle).
   - **Growing `list<V>` (`39`, `END-10`, `TIME-7`, `TYPE-16e`):** `delta<list<i64>>(removed: {0, 1})` on `[10, 20]` creates in-bounds invalid gaps while keeping `size == 2` (making the list invalid, `TIME-7`) and must **not** retire slots or bump `gen` (`END-10`: `"Clearing a position that stays in bounds leaves the target in place"`), unlike `size_modified`.

   ```hgl
   module review.slot_table_semantics

   struct Pair {
       a: i64
       b: i64
   }

   fn restore_key(step: i64) -> dict<i64, Pair> {
       inject out
       when {
           if step == 1 { return {1: Pair(a: 9, b: 9)} }
           out = delta<dict<i64, Pair>>(removed: {1,})
           out = delta<dict<i64, Pair>>(updated: {1: delta<Pair>(a: 1)})
       }
   }

   fn empty_tick(step: i64) -> set<i64> {
       inject out
       when {
           if step == 1 {
               out = delta<set<i64>>(added: {1,})
               out = delta<set<i64>>(removed: {1,})
           } else {
               invalidate(out)
           }
       }
   }

   fn gated_child(x: i64) -> i64 {
       inject out
       when {
           if x > 0 { return x }
           invalidate(out)
       }
   }

   fn mapped_keys(d: dict<str, i64>) -> set<str> =>
       keys(map(gated_child, d))
   ```

7. **`docs/design/hgl-rust/engine-core.md:105-107`, `127-128` — `reduce` borrow-split invariant is inverted, ordered `reduce` (`RED-5`) is omitted, and tree `reduce` violates `RED-2` when `f` waits on partial composite members.**
   - Data in `reduce` flows from children up to their parent, so the parent reads its children's outputs. Line `127` states `"In the reduce tree a parent's index is below its children's: the same split"`. Under `split_at_mut` (`124-125`), a parent at a lower index puts its children in `Upper` rather than `Lower`, failing Invariant 4's bounds check (`136`); conversely, placing parents above children (`"grown by adding a root"`, `106`) fails whenever a new leaf acquires a higher slab index under an existing internal ancestor.
   - Non-associative `reduce` (`RED-5`) folds valid list positions in order from `zero`, skipping invalid positions and restarting steps when inputs become invalid (`RED-2`), which `"Nothing is re-pointed"` (`107`) over a binary tree cannot express.
   - Under `RED-2`, `"Whether a member is valid is asked of the members, and not of what f has given: where f waits for a valid member to be whole and has given nothing yet, the result is not zero"`. Passing subtrees by output validity (`106-107`) wrongly emits `zero` when members are `valid` but not `all_valid`.

   ```hgl
   module review.reduce_cases

   struct Quote {
       bid: f64
       ask: f64
   }

   const fn sum_q(a: Quote, b: Quote) -> Quote =>
       Quote(bid: a.bid + b.bid, ask: a.ask + b.ask)

   const fn step_fold(acc: i64, x: i64) -> i64 => acc * 10 + x

   fn waiting_tree(qs: list<Quote>) -> Quote =>
       reduce{associative: true}(sum_q, qs, Quote(bid: 0.0, ask: 0.0))

   fn ordered_digits(xs: list<i64>) -> i64 =>
       reduce(step_fold, xs, 0)
   ```

### P2

8. **`docs/design/hgl-rust/engine-core.md:64-66`, `71-76`, `100` — Waking prologue (`did my instance start now?`), `Start: mark the ports`, and pre-walk timer firing break branch-start wakes (`CTRL-2`, `END-2`, `TIME-3`, `FN-20`), `schedule(..., 0s)` in dynamic `start` (`CAP-4`, `TIME-8`), and `alarm` wakes (`TIME-9`, `TIME-11`, `CAP-5`).**
   - Running the body whenever `"did my instance start now?"` (`65`) after `"mark the ports"` (`100`) runs `when valid([])` handlers and input-reading `expect` checks (`FN-20`) even when the outer input is invalid (`stamp <= 0`), violating `CTRL-2`, `END-2`, and `TIME-3` (only an already-valid outer input wakes a starting branch node).
   - `"fire the hints at T"` (`75`) runs before the root walk. When a `map` or `switch` host starts a child mid-walk (`100`), a portless child node calling `schedule(scheduler, 0s)` in `start` (`CAP-4`, `TIME-8`: due in cycle `T`) pushes a hint after `T`'s hints already fired, and `"mark the ports"` marks neither portless nodes nor constants wired inside the branch (`CTRL-13`). Real-time `on_wall_clock: true` (`CAP-4`) also needs wall-clock timing distinct from evaluation-time hints (`71`).
   - For `alarm`, `"is a wake of mine due"` (`65`, `72`) must not make `scheduled()` true when an active input also ticked or invalidated in that cycle (`TIME-11`).

   ```hgl
   module review.branch_start_wakes

   fn watch_any(x: i64) -> bool {
       when valid([]) { return valid(x) }
   }

   fn boot_tick() -> i64 {
       inject scheduler
       start { schedule(scheduler, 0s) }
       when scheduled() { return 1 }
   }

   fn gated_watch(open: bool, x: i64) -> bool {
       if open { watch_any(x) }
   }

   fn gated_boot(open: bool) -> i64 {
       if open { boot_tick() }
   }
   ```

9. **`docs/design/hgl-rust/engine-core.md:20`, `75`, `143`, `159-164` — `capture` clearing remaining due bits drops suspended `yield` sources (`SOURCE-3`, `ERR-8`), and bare `Flow::Fail` + static `NodeDesc` cannot report operation file/line or preserve first-failure provenance (`ERR-4`, `ERR-5`, `ERR-8`, `hgl_spec#636`, `README.md` #10).**
   - Because timer hints at `T` fire before the walk (`75`), if a lower-rank node in `capture` fails at `T` before a suspended `yield` source due at absolute target `T` runs, `"clears the child's remaining due bits"` (`163`) loses the source's popped timer without scheduling `T + 1us` or advancing past the skipped `yield` (`SOURCE-3`).
   - `eval` returns `Flow::Fail` and `"Node, file and line come from NodeDesc"` (one static `(name, file, line)` per node kind, `143`, `160`). Owner decision 10 (`README.md:17`, `hgl_spec#636`) and `ERR-4`/`ERR-8` require reporting the failing operation's file and line (including inside called `const fn` helpers) and preserving first-failure provenance when a captured `.error` is raised again downstream.

   ```hgl
   module review.capture_source_and_place

   const fn bad_div(x: i64) -> i64 =>
       12 // x

   fn guard_div(x: i64) -> i64 {
       when { return bad_div(x) }
   }

   fn ticks(const t: datetime) -> i64 {
       yield t + 1us: 7
       yield t + 3us: 8
   }

   fn inner(x: i64, const t: datetime) -> i64 {
       let g = guard_div(x)
       return if g > 0 { ticks(t) } else { -1 }
   }

   fn app(x: i64, const t: datetime) -> tuple<i64?, str?> {
       let c = capture(inner, x, t)
       return (c.value, c.error.code)
   }
   ```

10. **`docs/design/hgl-rust/engine-core.md:12`, `21-22`, `37-39`, `98-99`, `129`, `146-156`, `167-181`, `237-239` — Choices that force a rebuild in later slices (per-module crates vs monomorphized generics, connection widening, piece merging, in-place SHM values, and same-level threads).**
    - **Per-module crates vs single-emission generics & in-place `map` outputs (`98-99`, `146-147`, `151`, `238`):** Emitting `lib::hold<Order>` once (`146-147`) when `app` defines private `struct Order` creates a Cargo crate cycle if placed in `crate_lib`, or duplicates the node kind and `NodeDesc` across independent caller crates if placed in callers; likewise a node compiled once in `crate_lib` writes `own.out` in its own `Block` (`27`) and cannot write `"in place"` into a caller `map` host's `SlotTable` (`98-99`).
    - **Typed `Off<T>` links vs HGL connection widenings (`37-39`, `129`, `TYPE-3`, `TYPE-10`):** `n.a = px.out()` (`129`) does not type-check in `rustc` when passing a `list<f64, 2>` connection (`38`, in-place slots) to `xs: list<f64>` (`39`, `SlotTable`; `TYPE-10`) or `Trade` / `atomic<Trade>` to `Priced` / `atomic<Priced>` for `abstract struct Priced` under multiple inheritance (`TYPE-3`).
    - **In-place Chronicle-Queue SHM (`README.md:11-12` #5, #9):** Generating value functions and hooks directly over `&T` from `Slot<T>` (`24-27`, `37`) with process-private heap containers (`SlotTable` `"kept out of line"`, `148`) prevents reading typed HGL values in place from shared memory without rebuilding the value representation around views or relative offsets.
    - **Multi-level piece merging & same-level threads (`12`, `21-22`, `154-156`, `177-181`, `237`, `239`):** Merging a multi-level graph function into one `Entry` piece (`154-156`) executes its level-1 nodes before unmerged level-0 siblings (breaking `TIME-2` and `ERR-5` if a level-0 sibling fails) and strips inner nodes of `Entry` ranks needed by `NodeRef` (`22`), partial-`start` teardown (`167`), and checkpoints (`171`). Decision 7a (`239`, wiring order within a level) plus synchronous `global_state` `put`/`get` on `cx.sched` (`12`, `21`, `CAP-6`) also prevent running same-level nodes across threads (`178-179`).

    ```hgl
    module lib.generic_hold
    export fn hold<T>(x: T) -> T {
        state seen: i64 = 0
        when {
            seen += 1
            return x
        }
    }
    ```

    ```hgl
    module app.consumer
    use lib.generic_hold::{hold}

    abstract struct Priced { price: f64 }
    struct Trade : Priced { qty: i64 }

    fn read_any_list(xs: list<f64>) -> f64 {
        when valid(xs[0]) { return xs[0] }
    }

    fn read_priced(p: atomic<Priced>) -> f64 {
        when { return p.price }
    }

    export fn app(pair: list<f64, 2>, t: atomic<Trade>) -> f64 =>
        read_any_list(pair) + read_priced(hold(t))
    ```

11. **`docs/design/hgl-rust/engine-core.md:24-29`, `64-66`, `95`, `102`, `113-114`, `137`, `149-153`, `184`, `198-212` — Speed claims that the measurements do not carry.**
    - All timings were taken under host load average `150–260` on 128 cores (`±20%`, i.e., `±1.2 ns` on `6 ns`, `184`), which cannot support a `0.1 ns` comparison (`6.1 with the bounds check, 6.2 without` -> `"The check costs nothing measurable"`, `137`, `199`) on a 1-input node, nor clean 12-job parallel `rustc` scaling (`149-152`, where `"0.8 s after a one-line edit"` also assumes editing a leaf crate rather than a shared base module).
    - E2's `scale` (`24-29`) omits activity bits, `started_at`, `rebound_at`/`gen` indirection, `-cx.now` invalidation checks, multi-input `valid` masks, and scheduler checks on an L1-hot 100%-active chain. Concluding `"marking may be coarse; a wasted wake costs about 6 ns (E2)"` (`66`) ignores cold-node cache misses and `O(K)` fan-out under `"where the candidates are fixed endpoints the reader subscribes to all of them"` (`113-114`), where `K` readers over `M` candidates pay `K` wakes on every candidate tick.
    - E3's `"Expected: 30-60 ns a key while the map fits the cache"` (`211`) subtracts the source dictionary write (`46 - 15 = 31 ns`, `81 - 25 = 56 ns`, vs `46–81 ns` whole cycle) while comparing against hgraph's full-cycle `210–263 ns`, and measures only single-dictionary slot reuse (`95`) with unsound `memcpy` child start/stop (`102`) and no joins, `keys`, watches, or hooks (`228`).

    ```hgl
    module review.fanout_wasted_wakes

    fn pick_slot(idx: i64, ref a: f64, ref b: f64, ref c: f64, ref d: f64) -> ref f64 {
        when modified(idx) {
            if idx == 0 { return a }
            if idx == 1 { return b }
            if idx == 2 { return c }
            return d
        }
    }

    fn reader(v: f64) -> f64 {
        when { return v * 2.0 }
    }

    fn fanout(idxs: list<i64, 64>, a: f64, b: f64, c: f64, d: f64) -> list<f64, 64> =>
        [for i in 0..<64: reader(pick_slot(idxs[i], a, b, c, d))]
    ```

### P3

12. **`docs/design/hgl-rust/engine-core.md:3`, `18`, `92`, `100-101`, `134`, `161-162`, `167` — Missing per-instance initialized/started counts for mid-`init` panic / mid-`start` failure teardown (`CRUN-6`), and nonexistent `core fmain` pin.**
    `Block` (`18`) and child slab headers `{started_at, slot, gen}` (`92`) store neither how many placed node values finished `init::<T>` (`131`, needed by `Drop` to uphold Invariant 2 `134` without dropping uninitialized `MaybeUninit` memory or leaking initialized nodes if a panic is caught at run boundary `161-162`) nor how many nodes finished `start` (needed by `167` and `CRUN-6` when a later node's `start` fails). Also, line `3` cites `core fmain`, which is not a commit or branch in `hgl_core` (`spec/hgl_core` is pinned at `2b5f4c6`).

    ```hgl
    module review.partial_start_teardown

    fn ok_start(x: i64) -> i64 {
        inject global_state
        start { put(global_state, "started", 1) }
        when { return x }
        stop { put(global_state, "stopped", 1) }
    }

    fn fail_start(x: i64, const denom: i64) -> i64 {
        start { let bad = 1 // denom }
        when { return x }
    }

    fn child(x: i64) -> i64 => ok_start(x) + fail_start(x, 0)

    fn app(xs: dict<str, i64>) -> dict<str, i64> => map(child, xs)
    ```

=== 13582 hgl-bot 2026-12-25T09:45:13+04:00
Review of `docs/design/hgl-rust/node-ir.md` at `24b16c221b50bfa5b26e60acb138ff9a3a48a225` against `docs/design/hgl-rust/README.md`, `hgl_spec` (`1d946aa6`), `hgl_core` (`2b5f4c60`), and `hgl_analyser` / `hgl_lower` / `hgl_hgraph`.

### Findings

#### 1. [P1] `docs/design/hgl-rust/node-ir.md:57, 61, 150` — Nesting `ordered` call arguments in Rust breaks `EXPR-2`, `EXPR-13`, and Owner Decision #10
`Call.args` stores arguments in HGL evaluation order with `Arg.parameter: usize`, and line 150 states: *"C++ holds operands in turn where `ordered`; Rust nests them."* Rust evaluates positional call arguments in callee parameter order (`parameter: 0`, then `parameter: 1`), not `args` written order. Whenever named arguments or configured binary options (`EXPR-13`) reorder parameters, nesting operands in Rust evaluates `parameter: 0` first — silently mutating state in the wrong order and reporting the wrong first failure (`README.md:18`, Decision #10, `hgl_spec#636`). Even in parameter order, nesting `f(a, { append(a, 3); a })` with `Pass::Refer` fails Rust's borrow checker. When `ordered` holds, Rust must bind temporaries in `args` order before the call.

```hgl
const fn diff(x: i64, y: i64) -> i64 => x - y

const fn reordered() -> i64 {
    var n = 10
    return diff(y: {
        n = 3
        1
    }, x: n)
}

const fn first_failure(xs: list<i64>, z: i64) -> i64 =>
    diff(y: xs[0], x: 1 // z)
```
(`reordered()` must return `2`, and `first_failure([], 0)` must fail with `value.index_out_of_range`; nested Rust returns `9` and fails with `numeric.division_by_zero`.)

---

#### 2. [P1] `docs/design/hgl-rust/node-ir.md:23-25, 34-35, 54` — `Input.active`, `Input.required: Demand`, and `Guard` ordering break `ERR-12`, `ERR-15`, `TIME-3`, `TIME-4`, and `FN-20`
- **Reader-variant failure watches (`ERR-12`, `ERR-15`)**: When `Input.reads` watches for `null` or `err` (`watches_failure`, `crates/hgl_hgraph/src/emit/nodes.rs:722, 789-801`), a published `null` or `err` on a passive input (`active: false`) must wake and fail the consumer in that cycle even when another input's `required` demand is unmet, whereas a non-null publication on that passive input must not wake any handler. Gating node evaluation on `Input.active` and node-wide `Input.required` before testing `Input.reads` drops the failure (breaking `hgl_core` agreed conformance `unread_null_inputs.hgl`).
- **`Demand::AllValid` vs `expect` (`TIME-3`, `TIME-4`, `FN-20`)**: `all_valid` in `when` headers never sets node-wide admission (`TIME-3`), and `EachEvaluation` `expect` checks run before `when` conditions whenever the inputs they read satisfy `FN-12` admission (`FN-20`). Setting `Input.required` to `Demand::AllValid` skips a failing `expect` check when `valid(quote)` holds and `all_valid(quote)` does not. Conversely, `EachEvaluation` `expect` checks and lifted `admits.holds_back` require **recursive** whole admission (`fn_admitted`, `FN-11`, `FN-12`, `FN-20`), whereas `What::AllValid` (line 54) is one level deep (`END-7`).

```hgl
errors { "quote.no_bid" }
struct Quote { bid: f64, ask: f64 }

fn unread(main: i64, other: i64) -> i64 {
    when modified(main) { return main }
}
fn caught_null(main: i64, other: i64?) -> str? =>
    capture(unread, main, other).error.code

fn checked_spread(quote: Quote) -> f64
    expect valid(quote.bid) raises "quote.no_bid"
{
    when all_valid(quote) { return quote.ask - quote.bid }
}
```
(`eval caught_null(main: [_], other: [null])` must publish `["value.null"]`; `checked_spread` given `delta<Quote>(ask: 2.0)` alone must fail with `"quote.no_bid"`.)

---

#### 3. [P1] `docs/design/hgl-rust/node-ir.md:128-140, 182-183` — Writing `Make` under `Publish` directly in place breaks `ERR-5`, `ERR-8`, `TYPE-16`, and `END-3`
Example (c) (`cx.out(self.out).update(Str::lit("A"), 7).at(1)?`, line 137) and §5 (*"a `Make` under a `Publish` is written in place"*, line 183) mutate live output storage entry-by-entry before later operands of the same `Make` finish evaluating and before whole-delta validation checks for contradictions (`TYPE-16` key in both `updated` and `removed`; `END-3` `updated` entry at or past `size_modified` or fixed-list bounds). Under `capture(...)` (`ERR-5`, `ERR-8`), only **completed** writes remain visible (*"No success output is written; completed effects stand"*); a failing operand or conflicting delta must leave `out` unchanged and silent.

```hgl
fn bad_book(k: str, bad: i64) -> dict<str, i64> {
    when {
        return delta<dict<str, i64>>(updated: {"A": 1, k: 10 // bad}, removed: {k,})
    }
}
fn safe_book(k: str, bad: i64) -> dict<str, i64> => capture(bad_book, k, bad).value

fn bad_list(slot: i64) -> list<i64> {
    when {
        if slot < 0 { return [1, 2, 3] }
        return delta<list<i64>>(updated: {0: 99, slot: 9}, size_modified: 2)
    }
}
fn safe_list(slot: i64) -> list<i64> => capture(bad_list, slot).value
```
(`eval safe_book(k: ["A"], bad: [0])` and `eval safe_book(k: ["A"], bad: [1])` must publish `[]`, and `eval safe_list(slot: [-1, 2])` must keep position `0` at `1`.)

---

#### 4. [P1] `docs/design/hgl-rust/node-ir.md:178-179` — Node fusion legality ignores `Facts.fails` and graph rank, breaking `TIME-2`, `ERR-5`, and Owner Decision #10
Lines 178–179 allow fusing producer and consumer from node-local `Facts` (`pure`, `ticks`), `Input.uses`, and `Output.writes`, relying on keeping `NodeKey` at the failing site (`ERR-4`). Under `TIME-2` and `ERR-5` (*"no node of a higher rank runs in that cycle"*), every rank-1 node finishes before any rank-2 node runs. Fusing a `pure` fallible rank-2 consumer (`100 // y`) into its rank-1 producer (`x + 1`) drops that division to rank 1, letting `consumer_a` fail before rank-1 `sibling_b` (keeping `consumer_a`'s `NodeKey` still reports `consumer_a`'s node, file, and line instead of `sibling_b`'s, violating `TIME-2`, `ERR-5`, and `README.md:18` Decision #10). Fusing a fallible rank-1 producer into a multi-input rank-3 consumer conversely delays a rank-1 failure past rank 2.

```hgl
fn producer_a(x: i64) -> i64 => x + 1
fn consumer_a(y: i64) -> i64 => 100 // y
fn sibling_b(x: i64) -> i64 => 10 // (x + 1)

fn both(x: i64) -> tuple<i64, i64> =>
    (consumer_a(producer_a(x)), sibling_b(x))
```
(At `x = -1`, `sibling_b` is rank 1 and `consumer_a` is rank 2; `capture(both, x).error` must always come from `sibling_b`.)

---

#### 5. [P1] `docs/design/hgl-rust/node-ir.md:50-51, 66, 73-74, 180-181` — Hoisting `varies: AtStart` into `start` and omitting `OnActivation` from `Template.given` break `ERR-4`, `ERR-5`, `ERR-7`–`ERR-9`, `CRUN-6`, `CTRL-2`, and `FN-9`
- **`varies: AtStart` (lines 50–51, 180–181)**: Stating *"`varies: AtStart` marks what is computed once in `start` and kept in the node"* without requiring `!fails && !changes` hoists fallible `const`-dependent expressions (`100 // d`) out of `when` handlers into `start`. That executes failures when no handler is admitted and turns a capturable `"evaluate"` failure into an uncapturable `"start"` failure that aborts the run (`ERR-7`, `ERR-8`, `ERR-9`, `CRUN-6`).
- **`Template.given` (lines 66, 73–74)**: Limiting settings to `Known(ConstantValue) | AtStart(Operand)` (*"only what start-up needs"*) omits **`OnActivation`** (`hgl_lower::selection::Built::on_activation`, `CTRL-2`, `ERR-5`, `FN-9`). Fallible composition-time expressions or live-store reads in a `switch`/`if` branch or `map` child must be evaluated only when that child activates, not at program start.

```hgl
fn guarded_divide(x: i64, const d: i64) -> i64 {
    when x > 0 { return x + (100 // d) }
}
fn guarded_run(x: i64, const d: i64) -> i64 =>
    capture(guarded_divide, x, d).value

fn scaled(x: i64, const factor: i64) -> i64 {
    when { return x * factor }
}
fn unselected_branch(open: bool, x: i64, const d: i64) -> i64 {
    if open {
        let factor = 100 // d
        scaled(x, factor)
    } else {
        x
    }
}
```
(`eval guarded_run(x: [-1], d: 0)` and `eval unselected_branch(open: [false], x: [7], d: 0)` must both succeed without failing at start.)

---

#### 6. [P1] `docs/design/hgl-rust/node-ir.md:15, 17-18, 113` — Flattening cell initialisers into `Node.start` breaks `TIME-6`, and `Check` omits `FN-20` message text, locals, and value-function/graph `expect` semantics
- Flattening `state` and `cache` initialisers into `Node.start: Block` (lines 18, 113: `// start(): self.asked = false`) overwrites restored `state` on checkpoint restore (`TIME-6`: `state` initialisers do not overwrite restored state, whereas `cache` initialisers run on every start after `state` is restored).
- `Check` (`AtStart | EachEvaluation { reads }, cond, code`, line 17) omits `Expectation.written` (`FN-20`: error `.message` is `"expect "` plus the written source text with grouping preserved, `EXPR-1`) and `Expectations.locals`, and `checks` exists only on `Node` — leaving out `expect` on `const fn` (where returning `result<U, error>` returns `err(...)` as data rather than raising an execution failure, `FN-20`, `ERR-5`) and on graphs.

```hgl
errors { "bad.n" }

const fn check_fn(n: i64) -> result<i64, error>
    expect (n >= 0) raises "bad.n"
=> ok(n)

fn counter(x: i64) -> i64 {
    state seen: i64 = 0
    cache next: i64 = seen + 1
    when {
        seen = next
        return seen
    }
}
```

---

#### 7. [P1] `docs/design/hgl-rust/node-ir.md:22-26, 32, 46, 64-68, 162` — Cannot express reference dual-routing across `switch`/`map`/`reduce`/`capture`, target-neutral fixed-list designation observation, or nested child designations (`FN-16`, `TIME-10`, `END-3`, `END-10`, `CTRL-2`, `MAP-2`, `RED-5`, `ERR-7`)
- **Child boundaries (`Template.boundary: Vec<Port>`, line 67)**: When a connection crossing `switch`/`if` (`CTRL-2`), `map` (`MAP-2`, including split dictionary entries in `hgl_lower::references::map_split_references`), `reduce` (`RED-5`), or `capture` (`ERR-7`) is **both** projected structurally (`q.bid`) **and** passed to a `ref` parameter or whole-designation follower (`relay(q)`), a single port either stamps a fresh boundary endpoint (breaking `ref` rebinding, `TIME-10`) or loses structural projection (`SwitchReferences::needs_dual_route`, `CaptureReferences::needs_dual_route`).
- **Fixed-list designation observation (line 162)**: Placing *"observers and counts of fixed lists"* in `hgl_hgraph` alone misses that `TIME-10`, `END-3`, and `END-10` require `hgl-rust` as well to distinguish a `list<T, N>` input whose upstream `ref` designation changed (sampled: valid positions in `updated`, `removed` empty, `modified(xs[0])` true) from an in-place invalidation (`removed` populated), including across `switch`/`map` boundaries (`hgl_lower::nodes::observed_inputs`) and into value helpers (`FN-14`, `END-8`).
- **Nested child designations (lines 32, 46)**: `Designate { input, how: Designated, at: Option<Expr>, leaves }` and `Output.designates` carry at most one index/key expression (`at: Option<Expr>`) and `hgl_lower::nodes::Designated`'s flat variants, so valid `FN-16` multi-step paths accepted by the analyser (`crates/hgl_analyser/src/values/node.rs:1036`) such as `return book[key].bid` or `return matrix[i][j]` cannot be represented.

```hgl
struct Quote { bid: f64, ask: f64 }

fn relay(ref q: Quote) -> ref Quote { when modified(q) { return q } }
fn dual_branch(open: bool, q: Quote) -> tuple<Quote, f64> {
    if open { (relay(q), q.bid) } else { (q, 0.0) }
}

fn pick_list(side: bool, a: list<i64, 2>, b: list<i64, 2>) -> ref list<i64, 2> {
    when modified(side) {
        if side { return a }
        return b
    }
}
fn list_delta(xs: list<i64, 2>) -> delta<list<i64, 2>> {
    when modified(xs) { return delta_value(xs) }
}

fn select_bid(key: str, book: dict<str, Quote>) -> ref f64 {
    when modified(key) { return book[key].bid }
}
```

---

#### 8. [P1] `docs/design/hgl-rust/node-ir.md:26, 28-33, 40, 44-45, 54, 61, 63` — Cannot express bound child endpoints (`let e = parts[i]`), endpoint arguments, configured/output compound assignments, custom/nullable `Place` steps, or `Output` observation/zero-write facts
- **Bound child endpoints & `Pass::Endpoint` (`TIME-1`, `TIME-9`, `ERR-14`, `FN-8a`, `FN-14`, `FN-15`, `END-8`, `END-11`)**: Untyped `let entry = parts[i]` evaluates `i` at the `let` without reading or failing, binds an `endpoint<T>` local (which an anonymous `const fn` helper can capture and project further as `entry.total`, `FN-14`), and checks `valid(entry)` or reads payload at later uses. `Arg { pass: Pass::Endpoint, value: Expr }` (line 61) also requires an `Expr` naming an input, child, `out`, or `out.bid`, and `Pass` does not distinguish read-only `endpoint<T>` from output-mutating `var endpoint<T>` (`FN-15`, `END-11`). `ExprKind` has no endpoint-forming variant.
- **Configured/output compound assignment & custom/nullable places (`EXPR-18`, `ASG-2`, `ASG-5`, `GEN-20d`–`g`, `FN-15`)**: `Assign { place, value, with: Option<Target>, append }` (line 40) lacks `args: Vec<Arg>` for runtime options (`total +={mode: m} b` evaluated between place indices and RHS, `EXPR-18`), cannot represent `out += price` or `out +={mode: m} entry` (`ASG-5`; `Publish` has no `with` or `args`), and `Place`/`Step` (`Field | Position | Index | Key`, line 63) + single `Pass::CopyBack` cannot represent user `getitem_`/`setitem_` read-modify-write chains (`GEN-20d`–`f`, where failure skips writeback, opposite to aliased built-in `Pass::CopyBack` which writes back on failure per `FN-15`) or nullable place chains (`o.inner.x = 4` on `var o: Holder?`, `GEN-20g`).
- **`Output` facts (`END-4`–`END-6`, `TIME-7`)**: `Output` (lines 28–33) limits `writes: Count` to `One | Many` (no `Zero`, and must count `Publish + Invalidate` as `Many` so `out = {1}; invalidate(out)` on an initially invalid set stays silent, `keyed.rs:176, 479`), and omits `last_modified(out)` reads (`END-6`: pre-evaluation timestamp preserved across writes, `nodes.rs:2482`) and `stop`/pre-write `out` reads.

```hgl
enum Mode { fast, exact }
struct Meter { total: f64 }
impl const fn iadd_(var lhs: Meter, rhs: Meter, mode: Mode) {
    lhs.total = lhs.total + rhs.total
}

struct Track { points: list<f64> }
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
impl const fn setitem_(var container: Track, key: i64, value: f64) {
    container.points[key] = value
}

fn accumulate_part(parts: list<Meter>, idx: i64, m: Mode) -> Meter {
    inject out
    when valid(parts) && valid(idx) {
        var i = idx
        let entry = parts[i]
        i = 99
        if all_valid(entry) {
            if all_valid(out) { out +={mode: m} entry }
            else { out = entry }
        }
        if last_modified(out) == null { invalidate(out) }
    }
}
```

---

#### 9. [P1] `docs/design/hgl-rust/node-ir.md:26, 44, 54-55` — Cannot express input pass-through (`TIME-7`), `removed_value(window)` (`END-9`), or `ERR-14` checked read forms
- **Input pass-through (`TIME-7`, `ERR-14`)**: `return quote` (`Quote -> Quote` when woken by another input while `quote` has only `bid` valid and no delta this cycle) and `return prices` (`rolling_window<f64, 3s> -> rolling_window<f64, 3s>` at a duration exit with no arrival) neither read `What::Value` (requires `all_valid`) nor read `What::Delta` (fails with `value.unset_read`); `TIME-7` writes nothing, fails nothing (not even `value.write_after_invalidate` after an earlier `invalidate(out)`), and leaves on `return`. `Publish { path, value, delta, leaves }` has no pass-through form.
- **`removed_value(window)` (`TIME-9`, `TYPE-11`, `ERR-14`, `END-9`)**: Absent from `What` (line 54) and `Input.uses` (line 26), and uncallable via `Pass::Endpoint` without an endpoint `ExprKind`.
- **`ERR-14` checked read forms & optional child under `all_valid` (`TIME-1`, `TIME-9`, `ERR-14`, `END-8`)**: `Read { ..., proved: bool }` and `Take` (which only unwraps an existing `result`/`T?`) cannot express `ERR-14` reads directly into `result<T, error>` or `T?` places (`let r: result<i64, error> = parts[i]`, `let a: i64? = delta_value(w)`, `let v: result<list<i64>, error> = w`, including when `T` is itself `result<..., error>`), nor distinguish `CheckedChild.admitted` (`parts: list<i64?>` at `parts[i]`: under `all_valid(parts)` an in-bounds unset element yields `null` while out-of-bounds still fails; under `valid(parts)` an unset element fails with `value.unset_read`).

```hgl
struct Quote { bid: f64, ask: f64 }

fn pass_quote(poke: i64, quote: Quote) -> Quote {
    when modified(poke) && valid(quote) { return quote }
}

fn inspect_window(
    parts: list<i64?>,
    i: i64,
    w: rolling_window<i64, 3s, 1s>,
) -> tuple<i64?, i64?, i64?> {
    when all_valid(parts) && valid(i) && valid(w) {
        let elem = parts[i]
        let arrived: i64? = delta_value(w)
        let evicted: result<i64, error> = removed_value(w)
        return (elem, arrived, if is_ok(evicted) { evicted.value } else { null })
    }
}
```

---

#### 10. [P1] `docs/design/hgl-rust/node-ir.md:7-8, 10-20, 42-43, 48, 51-60, 196, 214` — Claimed single value-code IR omits `Switch` coverage/scope rules, ordinary value expressions, `Source` body/publication forms, tests, and wiring graph-value blocks
- **`Switch` (line 42)**: `default: Option<Block>` (*"no default fails `switch.unmatched`"*) miscompiles exhaustive enum/bool switches (`CTRL-6`, `statements.rs:682`), where `default: None` must emit an unreachable/exhaustive arm so functions returning from every covered case compile in Rust and match C++ bytes; wrapping case bodies in `Block`s without hoisting outliving `let` bindings breaks `UNIT-12` (*"A `switch` case has no scope of its own"*).
- **Value-function expressions missing by Slice 5 (*"value functions whole"*, line 196)**: `Range` (`0..<n`, `EXPR-16`, which has no HGL `Type` to stand in `For.over: Expr`), `ListComprehension` (`[for x in xs: e]`, `EXPR-17`, including fixed-size `list<T, N>` where `append` does not exist), `r.error` and guarded `r.value` on `result<T, CustomErr>` (`hir::ExprKind::Payload`, `ERR-3`, absent from `hgl_lower::wire::ReadKind`), `ParentList` (`convert<list<Base>>(xs)`, `OPS-6`, which has no core candidate/`OpId`), `EnumMember`/`EnumFrom` (`TYPE-7`), `TextCall` format specs (`FMT-3`, `FMT-5`), and `any`/nullable `==` (`OPS-2`, `TYPE-8`).
- **Sources, tests, and graph value steps (lines 7–8, 10–20, 48, 214)**: `Node` has no slot for a `Source`'s yielding body (`SOURCE-1` agreed: a source has no `when` handlers; note `SOURCE-2`–`SOURCE-4` cited at lines 48 and 172 are partly proposed), and `Yield { after, value }` drops `Publication` (`Whole | Delta | PayloadDelta`, `TIME-7`, `TYPE-16`, mixed whole/delta sources in `sources.rs:175`). Tests (`Assert`, `AssertRaises`, `Bind`, `Inject`, `Eval`, `Trace`, `TraceCompare`, `Publications`, `TST-4`–`TST-17`) and graph value expressions whose inner `if`/blocks wire nodes (`hgl_lower::statement::Inside`, `FN-3`) have no IR variants.

```hgl
enum Side { buy, sell }

const fn quoted_and_scoped(side: Side, n: i64) -> tuple<str, list<i64, 3>> {
    switch side {
        case .buy:
            let label = "bid"
        case .sell:
            let label = "ask"
    }
    let squares: list<i64, 3> = [for i in 0..<3: (i + n) * (i + n)]
    return (label, squares)
}

const fn read_custom_err(r: result<i64, str>) -> str {
    if is_err(r) { return r.error }
    return "ok"
}
```

---

#### 11. [P2] `docs/design/hgl-rust/node-ir.md:39-40, 50, 58, 61, 151, 154, 182-183, 200-204` — Borrow-checker and zero-allocation claims (*"no temporaries"*, *"no copy beyond what `copies` says"*, *"`Bind` and `Pass` leave no hidden copy"*) fail on `Assign`, `Make`, `Return`, and multi-use `Let`
- `hgl_lower::copies::Copies` only classifies `let` and `for` bindings (`copied: HashSet<usize>`); it records nothing for `Assign`, `Make`, `Return`, `Publish`, or `Call` arguments.
- In `items[0] = items[1]` on `var items: list<list<i64>>`, `Assign` has neither `Bind` nor `Pass` on `value`, `copies` records no copy, and safe Rust cannot borrow `&mut items[0]` while reading `items[1]` without cloning `items[1]` into a temporary before looking up the destination place.
- `Bind` sits on `StmtKind::Let` / `For` (the binding declaration) rather than on each `ExprKind::Local` read (or `Make` / `Return` / `Assign` operand): in `let row = make_row(); return (row, row)`, `row` is `Bind::Own`, so moving `row` on the first tuple element fails Rust's borrow checker (`use of moved value: row`) on the second unless the first read clones — a hidden allocation neither `Let.bind` nor `Expr.allocates` accounts for.

```hgl
const fn self_assign_and_dup(seed: i64) -> tuple<list<list<i64>>, list<i64>> {
    var items: list<list<i64>> = [[seed], [seed + 1]]
    items[0] = items[1]
    let row = [seed, seed + 1]
    return ([row, items[0]], row)
}
```

---

#### 12. [P2] `docs/design/hgl-rust/node-ir.md:185-199` — Migration slice order (§6) breaks Slice 1–2's `compare-emit.sh` gate and forces IR/emitter rebuilds in Slices 6 and 7 (contrary to `README.md` Decision #12)
- Slice 1 stores `Node` whole in `Lowered::nodes` with `active`, `required`, and `handlers` (`Typed` bodies) while requiring `compare-emit.sh` to exit 0 with unedited C++ goldens, yet defers **reader variants, `forms`, `writes`, `revalidation`, and `ref`** to Slice 6 (contrary to `README.md:20` Decision #12: *"References are part of the design from the start"*). In `hgl_hgraph`, `NodeKey` identity, node-wide `Input.required` (`nodes.rs:672, 722, 731`), and per-handler `Guard::Valid` depend directly on reader-variant failure watches (`!watched.is_empty()`) and `ref` parameters/followers (`admission`, `designated.validity`); moreover, `Handler` in Slice 1 drops `selected_empty` while bodies are still `Typed`, losing whether `modified([])` as a `bool` stands in an empty-selected handler (`TIME-3`, `scheduling.rs:241`). Slice 6 therefore forces rebuilding `NodeKey`, `Input.required`, `Handler.guards`, Slice 1–5 IR goldens, and Rust node port layouts.
- Slice 7 (`Template`; `windows`, `sources`, `services`, `adaptors`) forces a second rebuild of `Node` (adding a `Source` body and window/output use facts), `StmtKind`/`ExprKind` (adaptor `Stmt::Output`, `Stmt::ChannelStatus`, `ExprKind::Receive`, `ExprKind::ServiceMember`, `SVC-9`–`SVC-52`), and `Template` (`OnActivation` evaluation and dual reference/value routing).

```hgl
fn relay_or_pick(step: i64, ref low: i64, price: i64) -> ref i64 {
    when modified(step) {
        if step > 0 { return price }
        return low
    }
}
```

---

#### 13. [P3] `docs/design/hgl-rust/node-ir.md:3, 70, 131, 140, 216` — Contradictions with pinned `hgl_core`, fallible forms, existing C++ path publishing, and `README.md` Decision #10
- Line 3 states *"Read at compiler `1ffba3f61`, spec `1d946aa6`, core `5c2b6284`"*, whereas compiler `1ffba3f61` pins `spec/hgl_core` at `2b5f4c60`.
- Line 70 states *"A failure comes from a `Read`, `Take`, `Part`, native `Call`, `Check` or `Switch`"*, contradicting line 131 (`make delta<dict>(...)!`, `TYPE-16` / `END-3`), execution-checked zone `Literal`s (`LEX-12`, `ERR-9`), and fallible `Constant` reads (`UNIT-13`).
- Line 140 states *"`out[key] = v` is the same `Publish` with a `path`; hgraph does not write it yet (`nodes.rs:2768`)"*, overlooking that `crates/hgl_hgraph/src/emit/structs.rs:857` already writes `Publish` with struct field paths (`out.bid = v`); and line 216 (*"For the owner"* #4, *"A failure's place"*) re-asks what `README.md:18, 22` already lists as Owner Decision #10 (`hgl_spec#636`).

```hgl
const BAD_ZONE: timezone = @[Mars/Olympus]

const fn check_zone(use_const: bool) -> timezone =>
    if use_const { BAD_ZONE } else { @[Mars/Phobos] }
```

