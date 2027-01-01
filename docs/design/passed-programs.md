# A test program that has passed is not run again

Design for #5597. No code follows before it is accepted. Today nine lists and rules say which tests a build runs. Here one key does: what a test program is built from and reads. The tester records "this key passed in this place" and leaves a program out while that holds.

## What it gains, and what it does not

Cargo's manifests give 129 test programs, without documentation tests. The table counts those built from each crate, test dependencies included.

| A change in | Programs with a new key | Of 129 |
| --- | ---: | ---: |
| `hgl_lexer` | 92 | 71% |
| `hgl_analyser` | 68 | 53% |
| `hgl_lower` | 65 | 50% |
| `hgl_hgraph` | 45 | 35% |
| `hgl_cli` | 27 | 21% |
| `hgl_engine` (`runtime/rust`) | 20 | 16% |
| one file of `tests/`, a fixture or a page | those that read it | |

A group without a front-end change gains most. An analyser change still runs half of the programs, and they are the long ones. #5591 (test dependencies) and #5595 (generated C++) lower that. The key alone does not bring such a change to three minutes.

## The key

`pack-tests` makes the key after the compile, with a digest of each file's content and each path written from the workspace's root.

| Part | Taken from |
| --- | --- |
| Sources | The dep-info that `rustc` writes for each workspace crate the program is built from. `cargo metadata` names the crates. Dep-info lists modules, `include_str!` files, what a build script generated, and the values that `env!` read |
| Build | `Cargo.lock`, the workspace's manifest, the manifests of those crates, and the features, profile, build-script output, compiler flags, target and `rustc -vV` of the build |
| Run-time files | The paths that the program declares (next section), and the sources and build of each program it starts, such as `hgl` |
| The key itself | The source of the module that makes keys, so a change of the rule makes every key new |

An edit of `tests/a.rs` leaves the key of `tests/b.rs` as it was. The executable's own digest is not used, because `hgl_test_paths::path!` compiles the checkout's path into it.

The pack's list, `keys.json`, is an artifact beside the archive, with one row `{id, tier, key}` for each program and tier. The `core:*` and `sdk:*` jobs of `packed.rs` have rows too. A documentation test has the sources of its library. The tester adds the **place**: the platform, the system and tool versions, the SDK, and the step's `env` from `tests.toml` without job counts. So a sanitized run and a plain one never share a record. The recipe step `hgraph-sdk` writes a digest of the SDK's sorted paths and contents, since the archive's own digest changes with file times.

## Files read at run time

Some tests walk `spec/`, `examples/` or `crates/`. The compiler does not see that, so two rules hold:

1. **Declare.** The crate's `Cargo.toml` names the paths for each program, in `[package.metadata.reads]`: `corpus = ["spec", "examples"]`. A folder counts with all that is below it. Patterns are not allowed, so a listing is never partial. Without an entry a program reads nothing from the tree.
2. **Enforce.** The launcher gives each program a tree of its own: the declared paths as hard links to read-only files, the programs it starts, the crate's folder to start in, and an empty `target/tmp`. `HGL_TEST_ROOT` names that tree. A folder that only leads to a declared one can be entered and not listed.

A read that nobody declared then finds no file, and the tester has no checkout to fall back on. A test that takes a missing file for an empty one would still pass, as `files_under` of the analyser's tests does (`common/mod.rs:945`): C2 makes such reads errors. What is left is the computer itself. Tests of its clock or the network get the tier `live` and no record.

## A test that fails only sometimes

- The tester writes a record only for a program that passed at its first attempt, and only if that key has no failure in that place. The retry of today stays: the step passes, but the key gets no record, so the next build runs the program again.
- A key with both results proves that the test is unsteady, as its inputs were the same. `hgl-ai test flakes` shows such tests. A changed key starts clean.
- A failure is never reused. An interrupted program has no result. A test that passed by luck is skipped until its key changes. The nightly run, which reads no records, finds it.

## Who writes and who reads a record

| Run | Reads records | Its records serve |
| --- | --- | --- |
| A single change | of main, and its own | the change, and all once it has landed |
| Landing group | of main and of its members | all once it has landed |
| Main | of main | all |
| Nightly, release | none | all |

A member's pass holds in the group only where the group's key is the same, so a pair of changes that affect each other is run. If a nightly run fails on a key that had passed, the tester runs that program once more. If it passes then, it is unsteady. If not, an input is missing from the key: the tester withdraws all records of that program and names it in the report. Lost records cost time, never a result.

## Order

A run starts programs in this order, in the lanes of today:

1. Those whose key has no pass, longest first. Only they can show a new failure.
2. In a run that reads no records, the rest, longest first.
3. Alone at the end, `analyser_declarations`, for its deadline checks (#3220).

The times are the tester's own, from each program's last pass on that platform. With no records at all every program is in the first group. Without times too, the order is the pack's.

## One tier, at the test

The first word of the `#[ignore]` text is the tier. libtest lists that text, so the launcher needs no other list and no second build. A test without `#[ignore]` runs in every build.

| Word | Runs in | Replaces |
| --- | --- | --- |
| `nightly` | nightly, release | feature `nightly` (430 uses) and the pack `test-full-programs` |
| `sdk` | main, nightly, release | `gate.txt`; `runtime.txt`, whose cases become the program's first batch by their time |
| `sdk-nightly` | nightly, release | the SDK tests that no list names |
| `sdk-plain` | as `sdk`, never with a sanitizer | the first case name in `check-hgraph-sdk.sh:41` |
| `sdk-alone` | nightly, release, in a step of its own | the second, `:42` |
| `live` | as `integration.txt` today, one at a time, always | `integration.txt` |
| `cargo` | where Cargo is | "needs Cargo" (109) |
| `manual` | by name only | the single texts |

A program with two tiers has two rows in `keys.json`, and each passes by itself. A step of `tests.toml` names tiers and no paths. 46 of the 430 uses are not on an `#[ignore]`: most compile a test or module out. They become `nightly` tests.

## What goes, and what stays

| Goes | After |
| --- | --- |
| `paths` of the workspace, gate and runtime test steps: the gate list (6 copies), the engine files (2 of 3) and the runtime inputs (4 of 8) | C5 |
| The engine files in `inert`, which become `runtime/rust/tests/**`; the other 4 runtime copies become one named list of the recipe, and a runtime test step starts when its build step made an archive | H4, C5 |
| `GATE_CONSUMERS` and the path copies of `pr_steps.rs`; the gate half of `step_inputs.rs` | C5 |
| `LONGEST_FIRST` (`order.rs`) | H3 |
| The three name lists, the two names in the script, the feature `nightly` | C4 |
| `STATIC`, `PINS`, `--lists-passed`, `static_tests` | #5594, then C5 |
| `selection.rs`, and the third group of `changed.rs` (unit tests of changed crates) | C6 |

`changed.rs` stays for the edited tests and their files. They run first in a single change, as a front-end change makes half of the keys new. The changed-fixture steps stay too: to the key, the SDK harness is one program. Reuse of a single C++ case is a matter of [gate results](../architecture/gate-results.md) and #5595.

## Slices

The Ready of each slice compares the list of test names (program, tier, name) before and after. No name may be missing.

| Slice | Change | Done when |
| --- | --- | --- |
| C1 | `keys.json`, `[package.metadata.reads]`, and the command `hgl-tests packed keys` | Tests show that an edit of a module, an embedded file, a declared file, a feature and the lock file each change the right keys and no others; two checkouts give the same keys |
| C2 | A tree of its own for each program | Every program passes in its tree, and an undeclared read fails |
| H1 | hgl-ai: the tester stores key, place, result, time and run, with the rule for a key that has failed, and reports what it would have left out | Seven nightly runs on each platform without a failure on a key that had passed |
| C3 | The launcher leaves out the programs in the tester's file `HGL_AI_PASSED_PROGRAMS` and prints `hgl-test-program-kept [id, key, run]` for each | A kept program counts as passed and names the run that passed it |
| H2 | hgl-ai: the tester writes that file, checks the kept programs against it, and does not start a step whose rows have all passed | The same build asked for twice runs only `live` programs the second time |
| H3 | hgl-ai: times for the order, the second run after a nightly failure, and withdrawal | A key with an input left out is withdrawn in a test |
| C4 | Tiers, one crate at a time, `hgl_cli` last | One pack, and no feature `nightly` |
| H4 | hgl-ai: `tier` in a step of `tests.toml`, a named path list in a recipe, and no start of a step without its archive | Both recipes read with the new fields |
| C5 | The path lists go | A new test file needs no list |
| C6 | A single change runs its edited tests, then each program without a pass, up to the step's limit; the group runs what is left | The report names each program left for the group |

C1, C2 and H1 change no selection. C4 needs only C1, and can go beside H1 to H3. **The figure** is the programs run per build of main. Before: the sum of `hgl-test-programs-complete N`, the last report line of `test`, `gate-core`, `gate-sdk` and their macOS steps in `hgl-ai test log RUN --step STEP`. After: the same lines, where N leaves out kept programs.
