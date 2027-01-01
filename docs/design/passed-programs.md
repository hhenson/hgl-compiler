# A test program that has passed is not run again

Design for #5597. No code follows before it is accepted. Today nine lists and rules say which tests a build runs. Here one key does: what a test program is built from and reads. The tester records "this key passed in this place" and leaves a program out while that holds.

## What it gains, and what it does not

Cargo's manifests give 129 test programs, without documentation tests. The table counts those built from each crate, test dependencies included.

| A change in | Programs with a new key | Of 129 |
| --- | ---: | ---: |
| `hgl_lexer` | 92 | 71% |
| `hgl_analyser` | 68 | 53% |
| `hgl_engine` (`runtime/rust`) | 20 | 16% |
| one file of `tests/`, a fixture or a page | those that read it | |

A group without a front-end change gains most. An analyser change still runs half of the programs, and they are the long ones. #5591 (test dependencies) and #5595 (generated C++) lower that. The key alone does not bring such a change to three minutes.

## The key

`pack-tests` makes the key after the compile, with a digest of each file's content, the file's three execute bits (owner, group, others), and each path written from the workspace's root.

| Part | Taken from |
| --- | --- |
| Sources | The dep-info that `rustc` writes for each workspace crate the program is built from. `cargo metadata` names the crates. Dep-info lists modules, `include_str!` files, what a build script generated, and the values that `env!` read |
| Build | `Cargo.lock`, the workspace's manifest, the manifests of those crates, and the features, profile, build-script output, compiler flags, target and `rustc -vV` of the build |
| Run-time files | The paths that the program declares (next section), and the sources and build of each program it starts, such as `hgl`. The execute bits count here, each by itself: `packed.rs` starts `scripts/check-hgraph-sdk.sh` directly, its owner cannot start it with mode 0655, and the trace of an old run cannot show that a bit has gone |
| Cases | The sorted cases of the row (below). For a test program these are the names that libtest lists. For a `core:*` job, `core:docs` included, they are the kind and place of each case that `hgl_runner::inventory` finds in the job's folder, as `inventory_problems` of `core_gate.rs` reads them |
| The key itself | The source of the module that makes keys, so a change of the rule makes every key new |

An edit of `tests/a.rs` leaves the key of `tests/b.rs` as it was. The executable's own digest is not used, because `hgl_test_paths::path!` compiles the checkout's path into it. The pack's list, `keys.json`, is an artifact beside the archive, with one **row** `{id, tier, key}` for each program and tier. The `core:*` jobs of `packed.rs` and the SDK harness have rows too. A documentation test has the sources of its library. The tester adds the **place**: the platform, the system and tool versions, the SDK, and the step's `env` from `tests.toml` without job counts. The launcher adds the **mode**, which is what it chooses itself and no `env` shows: whether the programs share compiled objects (`HGL_PACKED_CXX`, today set by the gates, `sdk` in `packed.rs`, and by each changed-fixture step, that of a pull request too, for fixtures and documents, `run_fixtures` in `sdk_fixtures.rs`; custom C++ flags or `HGL_SDK_OBJECTS=0` turn it off in both), and whether they take the packed runtime library. A pass counts only for the same key, place and mode. So a sanitized run and a plain one never share a record, nor do a gate and a full run that compiles everything. The recipe step `hgraph-sdk` writes a digest of the SDK's sorted paths and contents, since the archive's own digest changes with file times.

**Whole rows.** A pass is of a whole row. The launcher reports a row as passed only if one run started it without a filter or a skip and each case of the key has exactly one result. For a `core:*` job `inventory_problems` compares the two, as it does today: no case may be missing, unexpected or there twice. Each case has passed, or in the suites fails as `unsupported_cases.toml` says, a file the job declares. A job or program whose cases cannot be listed or compared keeps its row, with `key: null`. Such a row never has a pass, so it always runs, and so does its step. `keys.json` has a row for each program and job that a step can plan: `pack-tests` fails where one is missing. Exact cases of `changed.rs`, a run with `--lists-passed` and an SDK retry of one batch report no pass, but a failure in such a part counts for the row. The SDK harness may run a row in batches: the row passes when all of them have passed in that run.

## Files read at run time

Some tests walk `spec/`, `examples/` or `crates/`. The compiler does not see that, so two rules hold:

1. **Declare.** The crate's `Cargo.toml` names the paths for each program, in `[package.metadata.reads]`: `corpus = ["spec", "examples"]`. A folder counts with all that is below it. Patterns are not allowed, so a listing is never partial. Without an entry a program reads nothing from the tree.
2. **Trace.** The launcher runs the program under `strace -f`, which follows every child and logs each path opened, listed or probed, also where the call failed. It compares the log with the declared paths, the files that the program wrote itself, and the system, tool and SDK paths that the place covers.

Any other path, or a log that is not complete, means no record, and the report names the path. So an `exists()` that finds nothing, a child that reads elsewhere in the unpacked tree, and a swallowed error, as in `files_under` of the analyser's tests (`common/mod.rs:945`), are all seen. The test's own result does not change. The trace belongs to the run that makes the record, so it holds for exactly that key. A program that cannot be traced is never recorded and always runs: one that starts a debugger, and every program on macOS until C7 finds a trace there. Tests of the computer's clock or the network get the tier `live` and no record.

## A test that fails only sometimes

- The tester records a pass only from a first attempt, and only if that key has no failure in that place. The retry of today stays: the step passes, and the key gets no pass. An interrupted program has no result.
- The first failure, in any run, removes the pass of that key and place for every reader and is kept itself. A later pass or retry does not clear it. So the next build runs the program again, until its key changes. A key with both results proves that the test is unsteady, as its inputs were the same. `hgl-ai test flakes` shows such tests.
- A test that passed by luck is skipped until its key changes. The nightly run, which reads no records, finds it.

## Who writes and who reads a record

| Run | Reads passes | Its passes serve |
| --- | --- | --- |
| A single change | of main, and its own | the change, and all once it has landed |
| Landing group | of main and of its members | all once it has landed |
| Main | of main | all |
| Nightly, release | none | all |

A member's pass holds in the group only where the group's key is the same, so a pair of changes that affect each other is run. If a nightly run fails on a key that had passed, that pass is gone at once, and the tester runs the program a second time to tell why. If it passes then, it is unsteady. If not, an input is missing from the key: the tester withdraws the passes of all keys of that program and names it in the report. Lost records cost time, never a result.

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
| `sdk-nightly` | nightly, release | the other ignored tests of the SDK harness |
| `sdk-plain` | as `sdk`, never with a sanitizer | the first case name in `check-hgraph-sdk.sh:41` |
| `sdk-shared` | main, nightly, only where objects are shared | the gate's `packed_objects_match_uncached_builds` |
| `sdk-alone` | nightly, release, in a step of its own | the second, `:42` |
| `live` | as `integration.txt` today, one at a time, never left out | `integration.txt` |
| `cargo` | the builder's step `hgl-rust-cargo` | the three texts "needs Cargo" (109 and 2 tests, all 111 of `hgl_rust_driver`) |
| `manual` | by name only | the texts of tests that no step runs today |

A step of `tests.toml` names tiers and no paths. The step that runs a test today decides its tier, not its text. 46 of the 430 uses are not on an `#[ignore]`. Most compile a test or module out, and those become `nightly` tests. One adds cases inside a test: `shared_core_matches_fresh` (`hgl_driver/tests/shared_core.rs:73`) compares a sample, and with the feature the corpus too. It stays an ordinary test with the sample, and a new `nightly` test compares the corpus. `packed_objects_match_uncached_builds` (`build_reuse.rs:3150`) passes without a check where no objects are shared. In its own tier it fails there instead, so a pass shows that it ran.

## What goes, and what stays

| Goes | After |
| --- | --- |
| `paths` of the workspace, gate and runtime test steps: the gate list (6 copies), the engine files (2 of 3) and the runtime inputs (4 of 8) | C5 |
| The engine files in `inert`, which become `runtime/rust/tests/**`; the other 4 runtime copies become one named list of the recipe, and a runtime test step starts when its build step made an archive | H4, C5 |
| `GATE_CONSUMERS` and the path copies of `pr_steps.rs`; the gate half of `step_inputs.rs` | C5 |
| `LONGEST_FIRST` (`order.rs`) | H3 |
| The three name lists, once each reader below takes the tiers; the two names in the script, the feature `nightly` | C4 |
| `STATIC`, `PINS`, `--lists-passed`, `static_tests` | #5594, then C5 |
| `selection.rs`, and the third group of `changed.rs` (unit tests of changed crates) | C6 |

`changed.rs` stays for the edited tests and their files. They run first in a single change, as a front-end change makes half of the keys new. The changed-fixture steps stay too: to the key, the SDK harness is one program. Two of their parts read `gate.txt` and `integration.txt`, so C4 moves both to the tiers before it deletes the lists. `selected` in `sdk_fixtures.rs` leaves out, with `--landing`, what the gate runs, and so decides, also for a change of a document alone, whether the step has anything to run. It does this before the SDK is unpacked, so it needs the tiers without the SDK. `every_checked_document_has_an_ignored_test` in `documents.rs` embeds both lists. The other readers are `check-hgraph-sdk.sh`, `pool.rs` and the check of the lists in `list_checks.rs`. Reuse of a single C++ case is a matter of [gate results](../architecture/gate-results.md) and #5595.

## Slices

The Ready of each slice compares the list of test names before and after, for each step and platform. No name may be missing from a step that ran it.

| Slice | Change | Done when |
| --- | --- | --- |
| C1 | `keys.json`, `[package.metadata.reads]`, and the command `hgl-tests packed keys` | Tests show that an edit of a module, an embedded file, a declared file, a test's name, a feature, the lock file and a script's owner execute bit alone (0755 to 0655) each change the right keys and no others; two checkouts give the same keys |
| C2 | The trace on Linux, and no pass from a part of a row | Tests show no pass after an undeclared read, a failed probe, a child's read, a filter or a skip. The report lists the programs without a record and the time that the trace costs. The test hosts need `strace` |
| H1 | hgl-ai: the tester stores row, place, mode, result, time and run, with the rules for a failure, and reports each row that it would have left out. It leaves none out | A pass, then a failure, then a passing retry leaves no pass, in a test |
| C4 | Tiers, one crate at a time, `hgl_cli` last. Main and nightly run the same pack, and nightly runs each row of main as that row, with the same `env` and mode. The plain full run without shared objects stays beside it, so a night costs one more gate | The names with and without the feature are all there, on each platform, with one new name. `packed_objects_match_uncached_builds` leaves only the steps where it checked nothing. The sample and the corpus test together compare each program that the nightly run compares today. With `--landing`, the changed-fixture steps choose the same fixtures and documents as with the lists, for a change of a fixture, of a document alone and of both |
| C3 | The launcher leaves out the rows in the tester's file `HGL_AI_PASSED_PROGRAMS` and prints `hgl-test-program-kept [id, tier, mode, key, run]` for each | A kept row counts as passed and names the run that passed it |
| H2 | hgl-ai: the tester writes that file, checks the kept rows against it, and leaves out a whole step only if each row that the step plans has a pass it may offer, for the key, place and mode of now. One row with `key: null`, or one that is not in `keys.json`, starts the step. It offers a row only after the overlap below | Four tests. A row that has its overlap and a pass is left out of the second of two equal builds. A new row, with a pass and no overlap, runs in both and is counted. A row with its overlap and a new key runs. A `gate-core` step in which every module may be left out and `core:docs` has `key: null` starts, and runs `core:docs` alone |
| H3 | hgl-ai: times for the order, the second run after a nightly failure, and withdrawal | A key with an input left out is withdrawn in a test |
| H4 | hgl-ai: `tier` in a step of `tests.toml`, a named path list in a recipe, and no start of a step without its archive | Both recipes read with the new fields |
| C5 | The path lists go | A new test file needs no list |
| C6 | A single change runs its edited tests, then each program without a pass, up to the step's limit; the group runs what is left | The report names each program left for the group |
| C7 | A trace on macOS | The tests of C2 pass there |

The order is that of the table. C1, C2, H1 and C4 leave no program out. **Overlap:** H2 offers a row in a place and mode only after ten runs there, two of them nightly, in which the whole row ran although its key at that time had already passed, and all ten passed. The ten may be of different keys. H1 counts these for each row after C4, since before it the feature `nightly` and the job `sdk:full-parallel`, which shares no objects, give nightly other rows than main. A row with no such runs is always run, however many nights went by. **The figure** is the programs run per build of main. Before: the sum of `hgl-test-programs-complete N`, the last report line of `test`, `gate-core`, `gate-sdk` and their macOS steps in `hgl-ai test log RUN --step STEP`. After: the same lines, where N leaves out kept programs.
