# Soundness review: engine-core.md, design/bench/rt, rt-proto

Scope: memory safety only. Proof: Miri (nightly 1.103, toolchain in `reviews/soundness-work/rustup`) on
`bench/rt/src/core.rs` copied unchanged; tests in `reviews/soundness-work/miri/tests/t.rs`, every one safe code.
Run: `cd reviews/soundness-work/miri && RUSTUP_HOME=../rustup RUSTUP_TOOLCHAIN=nightly cargo miri test --test t NAME`.
rt-proto was read, not run (Miri has no io_uring). "Suspected" marks what no run shows.

No P1. Each hole has a mend of a few lines, but section 4's claim ("the borrow checker proves the aliasing",
"whatever the generator emits") is false for the core as written: 9 of 10 safe programs below are UB.

## P2

1. **A stored reference outlives its owner (S1, Miri: dangling reference).** `core.rs:20-23, 83, 97`. `Off<T>` is
   covariant, `Block` has no lifetime, no method asks `T: 'static`.
   `let off: Off<&'static str> = l.place(); { let s = String::from("x"); b.init::<&str>(off, &s); } lo.at(off)`.
   Breaks invariant 5 ("stored types are `'static`"): it is prose, not a bound. Mend: `T: 'static` on `place`.
2. **Invariant 5 names the wrong bounds and nothing enforces them (S6, S7).** `core.rs:59, 63, 97`.
   - S6: `Slot<AtomicU64>` is `'static + Send` and passes the invariant; `lo.at(off)` is UB (Miri: retag for
     SharedReadWrite from a SharedReadOnly tag), because the words are `&[MaybeUninit<u64>]`. Same for `Mutex`,
     `OnceLock`, `Cell` inside a native type.
   - S7: `Block` is `Send + Sync` and `Lower` is `Copy + Send + Sync` whatever they hold; an `Rc` in a block read
     from two threads is a data race (Miri). Section 7 shares `Lower` between threads: that needs `Sync`, and the
     invariant says `Send`.
   Mend: `unsafe trait Stored: 'static + Send + Sync` (no inline `UnsafeCell`, or make the words
   `UnsafeCell<MaybeUninit<u64>>`), `place<T: Stored>`, implemented by the generator and by the engine only; a
   native type of an adaptor author gets it by an `unsafe impl` it must write.
3. **Invariant 3 has no check in a release build, and rustc cannot see the slip (S3, Miri: dangling box).**
   `map.rs:217, 225`: `t.src` (parent's layout) and `t.hdr` (child's) are both `Off<_>`; `lo.at(t.src)` for
   `outer.at(t.src)` compiles. S3 reads a child's `f64` as the parent's `Box`. Section 9 admits "checked in debug
   builds only"; the bench has no check at all. Mend: a second type for a link one level up (`OuterOff<T>`, taken
   only by `cx.outer`), and the assembler checks each link's layout id once at start in every build.
4. **Invariant 1 is open (S4, S5, S10).** `core.rs:21, 32, 60, 73, 87, 179-180`.
   - S4: `Off::forge` and the field `o` are public and safe: any offset as any type.
   - S5: `split(at)` with `at % 8 != 0` (`Entry.split` is a public `u32`): `Upper.base` is `at`, the slice starts
     at `at / 8 * 8`; `own` then returns an unaligned `&mut` over another value (Miri: unaligned reference).
   - S10, release: `place` adds in `u32` and truncates `size_of` with `as`; after 4 GiB two live offsets are equal
     (run: `a.o=0 bad.o=0 words=1`). A `list<V, N>` in place reaches that.
   - `Block.w` is public: the words can be swapped, overwritten or copied by safe code.
   Mend: private fields, `forge` private to the assembler, `assert!(at % 8 == 0)` or a split type made only from a
   level start, `checked_add` and `u32::try_from` in `place`.
5. **Invariant 2 is nobody's job (S2, S2b, S8, S9).** `core.rs:79-90`; engine-core.md section 3 "Start".
   - S2, S2b: a view before `init` reads uninitialised words; the first assignment through `own` drops a value
     that was never there. Nothing records which offsets are initialised.
   - S9: `Block` has no `Drop`; a second `init` forgets the first value. Teardown is not prototyped.
   - S8: "copy the image" is a bit copy. The words are `Copy`; two children of an image holding a `String` both
     own its heap (Miri: use after free). Sound only for node structs with no heap memory.
   Mend: `init` only through the assembler's start routine, which runs a generated `init` per node (bit copy only
   where the node struct is `Copy`) and counts the nodes initialised; teardown drops that many, in reverse.
6. **Stop drops a child's values in the cycle, its generation rises only after the cycle. Suspected.**
   engine-core.md section 3 "Stop ... drop what needs dropping, put the slot on the retire list" against section 1
   "its generation goes up then" and section 3 "every read through a designation compares `gen`". A reader of
   higher rank that holds a designation into the stopped child passes the `gen` compare in that cycle and reads
   dropped memory. `switch` is worse: "one block kept per branch template; a flip is a stop and a start", so the
   same words hold a new occupant in the same cycle under the same `gen`. Mend: raise `gen` at stop, drop and free
   at the retire drain, and say which of the two MAP-7's "still see the value" needs.
7. **A panic (decision 8a) is not safe to catch as designed. Suspected.** Section 6. A panic between "take a slot"
   and the end of `start` leaves a part-initialised child; a teardown that follows drops uninitialised words or
   must know the count (finding 5). A panic in a value's `drop` during the retire drain or teardown, with teardown
   also in `Drop`, drops the earlier values twice or aborts. The non-generic `SlotTable` calls `Hash`/`Eq`/`drop`
   of native types inside the unsafe core: each such call is a panic point and may lie. The bench builds with
   `panic = "abort"` (`bench/rt/Cargo.toml`), so nothing here was tried. Mend: after a caught panic the run's
   blocks are leaked, never dropped; a state bit is set before any drop loop; the slot table indexes checked.

## P3

8. `map.rs:143` `gen += 1` wraps in release; the rule "a slot at `u32::MAX` is not used again" is not in the bench.
9. Section 0: `Cx` holds `due: &mut DueSet` and `sched: &mut Sched`, and the table puts every instance's due bits
   in Sched: two exclusive borrows of one object. The due sets must be an object apart.
10. Section 3, `reduce`: "a parent's index is below its children's: the same split" is the mirror of the split
    (the node written must be in `Upper`), and "grown by adding a root" gives the new root the highest index.
11. A designation fed back names a target above its reader; `Lower::at` then fails I4 (a panic, not UB). Whether a
    `ref` may pass a feedback: no rule found. Suspected.
12. rt-proto `proactor.rs:172`: `read<F: AsRawFd>` takes `Arc<i32>`: any descriptor number, nothing kept open.
    Mend: `F: AsFd`.
13. rt-proto `proactor.rs:199-201, 374`: `expect` on submit inside `OpFuture::drop`: a panic in a drop, an abort
    while unwinding. `reap` (`:226, 229`) drops an `Op` and wakes a waker while `ops` is borrowed: a file type or
    waker of an adaptor author that starts an operation there panics (`BorrowMutError`). No UB.

## rt-proto hand-over: holds
One `unsafe` (`proactor.rs:199`). The buffer is moved into the table before submission, leaves it only when
`result` is set by a completion (`:228, 356`) or, for a dropped future, in `reap` (`:226`); `shutdown` waits 1 s
and `Inner::drop` (`:333`) leaks what is still in flight. Each operation used gives one completion. A task that
holds an `Rt` makes an `Rc` cycle: without `shutdown` the ring and buffers leak, which is safe.

## For the owner
- A Rust panic (decision 8): a) caught, the run fails, its memory leaked and never dropped; b) abort.
  Recommended: b) until the slot table and start/stop are proven panic-safe, then a).
- Native types of adaptor authors as stored values: a) the author writes one `unsafe impl Stored`; b) only types
  the generator can check field by field. Recommended: a).
