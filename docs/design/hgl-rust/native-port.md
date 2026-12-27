# Native code: inventory and the way to Rust

Study, 25 Dec. Sources: core `fmain`, std `origin/main` (30c7652), compiler `fmain` (runtime/hgraph,
docs/rules/native-boundaries.md), hgraph 2fbf6ec83. Sizes are lines of C++ without tests and
third-party code. Proof and scripts: `design/native-work/`. *Proposed* marks what no rule fixes.

## 1. Two kinds of native code

Core declares 168 native items (160 functions, 8 types); the compiler's library `libhglrt` is
27,311 lines (81 files) plus 282 vendored Abseil files. They are not one job:

- **Value natives** (a result fixed by a rule from the arguments alone): 122 of core's 168, 5 of
  std's; about 4,250 lines of C++. These are *ported*: same inputs, same result, table-tested.
- **Engine natives** (endpoint reads, `map`/`reduce`, capabilities, services, the test host): 46 of
  core's 168 and 23,060 lines of `libhglrt`, bindings to hgraph (2,031 hgraph names; `Port` 210,
  `TS` 128, `Wiring` 127). These are *replaced* by the Rust engine and the emitter (studies
  engine-core, node-ir, services, references, memory-types), not ported line by line.

## 2. Inventory

| # | Group | Declared | C++ lines | Rule | HGL instead? | Rust | Equality with C++ |
|---|---|---|---|---|---|---|---|
| 1 | Scalar operators: `+ - *`, `/ // %` with `zero`, `==`, `<=>`, `and/or/not` | 81 candidates | 1,685 (scalar, checked, numbers, text, nullables) | NUM-1..12, OPS-1,2,12 | no (base); 34 policy variants generated, see 7 | `std` only; the shared value crate (decision 9) | f64 `//` `%` (CPython's method over `fmod`), i64 overflow codes |
| 2 | `convert` between scalars, text and enums | 26 candidates | 740 (conversions) | OPS-6, LEX-22,23 | no | `std` (3.1) | f64 to text (**std differs**), text to f64 and i64 |
| 3 | `format`, text of a value, `write` | 4 fns | 618 + `fmt` (28 calls) | FMT-1..8, OUT-1,2 | text of lists, sets, dicts, deltas is already HGL (collection_text, delta_text: 392 lines) | `std::fmt` for fixed places; own code (~300 lines) for `e`, `g`, `%` forms | exponent and general forms; set order (3.5) |
| 4 | Date, datetime, duration, zoned time | inside 1 and 2, + calendar.hgl (616 lines HGL) | 889 (temporal, timing) + hgraph `TimeZoneProvider` | temporal-arithmetic, temporal-endpoints | civil arithmetic yes; zones no | own civil code (*as built, V3a*); `jiff` (or `chrono-tz`) for zones | zone database version, gaps and folds |
| 5 | Tenors | 11 fns | 319 | tenor-operations, TEN-1..12 | **mostly**: over reads of a tenor's counts and a maker | 4 small primitives | none once in HGL |
| 6 | Endpoint reads, list `append`/`extend`, `keys`, dict `get` | 17 fns | 4,840 | TIME-9, endpoints | no: engine | emitted inline against the engine | none (structure) |
| 7 | Values: structs, `any`, list, set, dict | none (compiler forms) | 4,614 | TYPE-*, CTRL-12 | no: engine | memory-types study | hash and iteration order |
| 8 | `map`, `reduce`, `switch`, child graphs | 8 fns | 2,264 | mapping, RED-* | no: engine | engine | rank among children (rule missing) |
| 9 | Capabilities: logger, clock, scheduler, alarm, store, run config | 6 types, 11 fns | 1,304 + `spdlog` | CAP-1..8, TIME-8 | `get`/`put` wrappers are HGL already | engine; own logger | log line text, wall clock |
| 10 | Services, channels, adaptors, ids | 2 types, 2 fns | 7,001 | SVC-*, CSVC-* | no: engine | services study; proactor | arrival order across threads |
| 11 | Test and application host, traces | none | 3,037 | testing-and-eval | no | own | text of a failure (decision 10) |
| 12 | std text: split, slice, find, trim, lower | 5 fns | 217 + 876 (lower-case table) | std text spec | only with code-point reads on `str`; not now | `std` for 4; **the same table** for `lower` (Unicode 18.0.0, `make_lower_table.py`) | Unicode version of lower-casing |
| 13 | std adaptors: file reader, line reader, TCP client | 2 adaptors | 1,666 (+1,865 tests) | SVC-30, socket and buffer design (24 Dec) | no | own, on the proactor (decision 11) | timing only; bytes are exact |
| 14 | A program's own providers (NATIVE-4..7) | per program | examples: 2 | NATIVE-1..7 | n/a | `native/rust/`, or C through a C interface | author's |

Declared: 81+26+4+11+17+8+17+4 = 168. **Decimal, regular expressions and statistics** are declared
nowhere today (std `math` is HGL): nothing to port; what to settle before they come is in 3.6.

Third-party C++ reached today: `fmt` (format), `spdlog` (logger), Abseil `Cord` (`str`, compiler
#2823), `std::chrono` zones on Linux and `date/tz` on macOS (through hgraph), `std::to_chars` and
`std::from_chars`, `std::unordered_set/map` with the library's own hash, `simdjson` (hgraph only).

## 3. Where equal results are hard

1. **f64 to text.** C++: `std::to_chars` scientific, shortest digits, then our own layout (exponent
   from 1e16 and below 1e-4, `.0` added). **Rust's own shortest digits are not the same**: where
   two shortest texts are equally near the value, `to_chars` takes the even digit and Rust `std`
   the upper one (`2025999580995297.25`: C++ `…297.2`, Rust `…297.3`). Run: 2 of 400 random values
   differ, 24 of 400 between 2^50 and 2^53; with the `ryu` crate's digits 0 of 800. So: digits
   from `ryu` (or our own Ryu), never `{}`, `{:e}` or `{:?}` alone. *As built (V2)*: `{}` or `{:e}`, then the value
   rounded to as many digits (`{:.N}`, a tie to the even one), which is taken where it differs and still reads back;
   0 of 6,000,000 values differ, a sixth of them between 2^49 and 2^52, where ties are
   common, and the crate keeps no dependency. The layout is not the risk: ours is
   equal to Rust's `{:?}` on 2,000,000 random bit patterns, NaN apart (`NaN` against `nan`).
2. **Text to number.** Both `from_chars` and `str::parse::<f64>` round correctly; the grammar
   (`_` separators, `0x`, no leading `.`, `inf` but not `+inf` or `NaN`) is our own code on both
   sides and must be one lexer function in the shared crate, used by the constant evaluator too.
   A number out of range: C++ tells too large from rounds-to-zero by hand; Rust gives `inf` or `0`,
   so the test is `is_infinite` after a finite literal. Not run; table rows for both.
3. **Division.** Rust `/` and `%` truncate; HGL floors and `%` has the divisor's sign. f64 `//`
   follows CPython's `float_floor_div` over `fmod`: copy the method, not the idea (Rust `%` on f64
   is `fmod`; `rem_euclid` and `div_euclid` are wrong here). i64: `checked_div`, `checked_rem`.
   Proven equal: 10 rows of `i64`, 12 of `f64` with signed zeros and 1e300.
4. **Overflow.** C++ uses checked helpers and a failure with a code (`numeric.out_of_range`,
   `numeric.zero`). Rust: `checked_*` everywhere; never plain `+` on a program's `i64` (a release
   build wraps silently, a debug build panics: neither is the rule).
5. **Sorting and hash order.** `convert<str>` of a set is HGL: `for member in value`. The order of
   that loop is the container's: `std::unordered_set` with libhglrt's hash. CTRL-12 promises no
   order, yet text, a `reduce` that is not commutative, and `debug_print` show it. **Run on
   hgraph**: the set of 1, 2, 3 prints `{3, 2, 1}` built in that order and `{1, 2, 3}` built
   backwards; 70, 5, 1000 prints `{70, 5, 1000}` or `{1000, 5, 70}`. Two equal values, two texts:
   the Rust target cannot match this without copying libstdc++'s buckets, and macOS's libc++
   need not agree with Linux either (not run). See 10.1.
6. **Not yet declared.** Regular expressions: `std::regex`, RE2 and Rust's `regex` differ in syntax
   and in what matches; fix one dialect first (RE2's, which Rust's `regex` follows; no
   back-references). Decimal: no C++ library is in use, so the first code written sets the rule.
   Statistics: in HGL, so that the order of summation is one on both targets.
7. **Time zones.** hgraph reads the system database (`std::chrono::get_tzdb`, or `date/tz` on
   macOS); a Rust crate normally carries its own copy. The same instant can then print one hour
   apart on a host with old zone data. Gaps and folds: hgraph's `LocalResolution` (unique,
   ambiguous, nonexistent) maps one to one onto `jiff`'s (unambiguous, fold, gap). See 10.2.
8. **Text.** std counts and slices by characters, not bytes: `char_indices` in Rust. Lower-casing:
   `str::to_lowercase` follows the Rust release's Unicode; std's C++ has its own table from
   Unicode 18.0.0. Use the table, written for Rust by the same script.
9. **`format`.** Fixed places (`.2f`, width, fill, sign, zero) are equal in `fmt` and `std::fmt`:
   run on 411 values, with ties (0.125, 2.675, 99.995), `-0.004` as `-0` and a value of 178
   digits. The `e`, `g` and `%` forms are not (`fmt` writes `e+07`, Rust `e7`; not run): own code.

## 4. What needs no port: write it in HGL

Under the Rust target an HGL `const fn` becomes Rust, so an HGL body costs no speed unless the
native relied on a representation the language cannot reach.

| What | Natives saved | Speed |
|---|---|---|
| Tenors (`add_`, `sub_`, `neg_`, `mul_`, `compare_`, `convert`, `moved`, `weekend`, `same_month`), given reads of a tenor's counts and a maker (a tenor's parts are not readable in HGL today) | 11 → about 4 | same: integer and date arithmetic |
| `.error` and `.nan` forms of `/ // %` over one checked primitive per operand pair | 34 → 17 | same after inlining |
| `convert<const invalid>` pairs over one `result` form | 10 → 5 | same |
| mixed `i64`/`f64` arithmetic (`add_(i64, f64)` = widen, then `add_(f64, f64)`); not `compare_`, which is exact | about 7 | same |
| `and_ or_ not_ all_ any_`, `cmp_outcome_number` | 6 | same |
| `convert` of `requestor_id`, `request_id`, `Type` to text | stays native (engine values) | - |

Left as hand-written Rust: about 60 scalar and conversion bodies, 4 formatting, 5 std text. The
hgraph target keeps its C++ (decision 2); how the Rust target picks the HGL body is *proposed*
as a provider that is absent for that target, not a new HGL spelling.

## 5. How a package ships native code for two targets

Today (NATIVE-4, NATIVE-7, LIB-10, LIB-11): `hgl prepare` writes one provider header per module
under `native/<target>/`, and the source once; a build refuses a provider whose committed header
is not what the declarations give; formats 1 to 3 stay valid. The hgraph target says what
`libhglrt` provides of the list in `hgl_lower::operations`, and a test scans the headers for it (hgl_hgraph `runtime.rs`).

*Proposed* for Rust, the same shape:

```
hgl.toml                      [library] compiler = "2026.12.11"   (minimum, FND-12, STD-24)
                              [native.rust] crates = { jiff = "0.2" }      # deps in hgl.toml (21 Dec)
native/hgraph/std/text.hpp    generated, committed, checked
native/hgraph/std/text.cpp    the author's
native/rust/std/text.decl.rs  generated, committed, checked: one trait, one fn per native
native/rust/std/text.rs       the author's: `impl Decl for Provider`
tests/native/std/text.tsv     one table, both targets (section 6)
hgl.lock                      per target: provider format, crate name, version and checksum
```

- A trait instead of a scanned header: a missing or mistyped function fails in `rustc` under the
  declaration's name, before anything runs (NATIVE-7).
- A library's Rust files are compiled **into the program's crate** beside the engine (decision 1),
  not as crates of their own: one build, no version solving between libraries. Outside crates
  are named in `hgl.toml` with a floor and pinned in `hgl.lock` (version, checksum); two libraries
  whose floors for one crate do not unify are an error of `hgl fetch` naming both.
- A module with a provider for one target only is reported where the other uses it (NATIVE-7):
  its cases count as *not run*, never as passed.
- A vendor's C++ stays C++: `native/rust/x.rs` declares it `extern "C"`, `hgl.toml` names the
  archive (decision 1, "my reading, not yet confirmed": 10.3).

## 6. One test table proves both

Three levels, the first two new:

1. **Value table** per native module, `tests/native/<module>.tsv`: function, inputs, expected text.
   Three readers: a Rust unit test calls the function; a generated HGL probe feeds the inputs **as
   ticks** and writes the results, on `--target hgraph` and `--target rust`; the constant
   evaluator folds the same calls (decision 9). All agree with the table. Ticks, because a call
   on constants may be folded by the compiler and then proves nothing about a target's runtime.
2. **Differential run**: the probe on generated inputs, both targets, outputs diffed; hgraph is
   right unless a rule says otherwise (decision 3). Not optional: the 21 hand-picked f64 values
   of the proof were all equal, 400 random ones found the tie difference of 3.1. Generators aim
   at the hard places (ties, limits, signed zeros). Values are compared by `==` in the program
   as well as by text, so that a fault in `convert<str>` cannot hide one in the value.
3. **Conformance packs** of core: 1,338 cases (399 core, 623 runtime, 316 accepted language) on
   both targets, as now on one.

## 7. Order of porting

Cases gained as each group is added, in greedy order (`design/native-work/unlock.py`; rough: a
file needs a group whose words its text has, and its tests count once all its groups are in).

| Step | Group | Kind | Gains | Total of 1,338 |
|---|---|---|---|---|
| 1 | scalar operators and `convert` (1, 2) | port, ~2.4k C++ lines | 57 | 57 (4%) |
| 2 | structs, tuples, nullable, `result` (7) | engine + emitter | 81 | 138 (10%) |
| 3 | endpoint reads, lists, test host (6, 11) | engine | 135 | 273 (20%) |
| 4 | set, dict, `keys`, `get` (6, 7) | engine | 97 | 370 (27%) |
| 5 | `format`, text of values, `write` (3) | port, ~0.6k | 79 | 449 (33%) |
| 6 | date, datetime, duration, zones (4) | port, ~0.9k | 113 | 562 (42%) |
| 7 | capabilities (9) | engine | 166 | 728 (54%) |
| 8 | `map`, `reduce`, `switch` (8) | engine | 113 | 841 (62%) |
| 9 | services, channels, adaptors (10, 13) | engine | 127 | 968 (72%) |
| 10 | windows | engine | 162 | 1,130 (84%) |
| 11 | tenors (5) | HGL bodies over 4 primitives | 112 | 1,242 (92%) |
| 12 | references | engine | 96 | 1,338 |

The value port (steps 1, 5, 6: about 3.9k lines of C++, an estimated 2.5k of Rust) gates 42% of
the cases, does not depend on the engine, and can be written and table-tested **now** in the
shared value crate. References are last by count only: their design comes first (decision 14).

## 8. What tooling can generate

- `*.decl.rs` and an empty `impl` from the `native` declarations, as `hgl prepare` does for C++;
  what the Rust target provides then comes from the trait at compile time, with no header scan.
- The HGL probe and the Rust unit test from a `.tsv` table (done by hand in the proof: 40 lines).
- The policy variants of section 4 (34 + 10 declarations from 17 + 5 primitives), on both targets.
- The lower-case table for Rust from std's `scripts/make_lower_table.py`, which writes the C++ one.
- The unlock report of section 7 on every change of core's packs, as the plan's progress figure.
- A first draft of each scalar body from the C++ (`libhglrt` functions are small and named by
  rule: `floordiv__i64_i64<ZeroPolicy::fail>`); a draft only, the table decides.

## 9. Proof

`design/native-work/`: `table*.tsv`, the probes `hgl*/` generated from them, `rs/` (no dependency,
137 lines with its test), `rs-ryu/`, the outputs `cxx*.lines`, `rust*.out`, `ryu*.out`.

| Function | Kind | C++ | Rust | Rows | Equal to C++ |
|---|---|---|---|---|---|
| `convert(f64) -> str` | conversion | `std::to_chars` + layout | `std` `{:e}` + layout | 21, 400 random, 400 near ties | 21, **398**, **376** |
| the same | | | `ryu` digits + layout | 800 | 800 |
| `//` and `%` on `i64` | operator with a policy | checked helpers | `checked_div/rem` + floor fix | 10 | 10 |
| `//` and `%` on `f64` | operator, CPython's method | `fmod` | `%` | 12 | 12 |
| `format`, fixed places, 8 forms | third-party library | `fmt` | `std::fmt` | 411 | 411 |
| text of a set | HGL over a container | `unordered_set` | - | 5 | two texts for one value |

Run: `hgl 2026.12.14 (hgraph 0.9.41)`, `hgl test DIR --target hgraph --keep OUT`, then the kept
executable by test name (`hgl test` does not show its standard output); 7 s a build. Rust 1.98,
release. Scope: one Linux host; not macOS, not the `.error` policies, not text to number, not
zones. No Rust target exists yet: "Rust" here is the function alone, called from a small `main`.

## 10. For the owner

1. **Order of a set or dict where a program can see it** (text, `for`, a `reduce` that is not
   commutative): (a) keep CTRL-12's "no order" and compare the targets on such output as sets,
   (b) insertion order, the same on every target and host, (c) sorted, which alone makes text a
   function of the value but needs an order on every key type. Recommended (b).
2. **Zone data**: (a) the host's, as hgraph does, (b) carried by the runtime and named in
   `hgl.lock`, the same on every host. Recommended (b) for Rust, with the version printed at
   start; then a difference from hgraph on a host with other data is expected and named.
3. **A vendor's C++ under the Rust target**: through a C interface declared in `native/rust/`
   (the reading recorded on 25 Dec), yes or no.
4. **A library's Rust natives**: (a) source files built into the program's crate, (b) a crate per
   library. Recommended (a). Shows in `hgl.toml` only as the list of outside crates.
