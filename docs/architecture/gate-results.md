# Reusing C++ gate results

**Recommendation for #4756.** Pilot reuse for a gate on a platform if
**at least 50% of its native cases are untouched** across the last twenty
landed groups. Compare each group with main immediately before it landed.
Divide the total cases with identical emitted C++, runtime library and SDK
by the total native cases selected across those groups. Count new cases
and unverified matches as misses. Below 50%, keep the existing
[object sharing](hgraph.md#the-build-driver) alone.

The threshold is a planning estimate. Aim to save 10% of gate CPU after
overheads. Suppose native work takes 60% of gate CPU, half of the untouched
cases survive the full key and whole-executable checks, and lookup, storage
and audit runs cost 5% of gate CPU. At equal cost per case, 50% untouched
would save `0.60 × 0.50 × 0.50 − 0.05 = 0.10` of gate CPU. A single changed
case can force a whole executable to run. Use measured CPU to decide
whether to enable reuse.

## Figures

Measured by the operator, to follow.

## Case inventory

For the source tree at `3d018e870`, the **gate-core plan covers 1,458
executable cases on macOS and 1,724 on Linux**. The difference is 266
documentation examples. **The 17 gate-sdk fixture folders selected 1,883 executable
cases** on each platform's common plan. The other SDK harness entries
need separate capture. All roster and file counts below refer to that revision.

I ran `hgl test ROOT --results-json FILE` on macOS without a target for
each root and counted rows by `kind` (TST-15). The Linux count applies
its plan to those same listings. All 22 listings returned
status 2 with cases left unrun. This counts selections before checking
target support. No C++ was compiled. The rejected root itself contains
seven executable cases, so filtering by directory would lose them.

| Root under `spec/hgl_core/` or SDK folder group | Executable | Rejection |
| --- | ---: | ---: |
| `tests/conformance/language/rejected` | 7 | 751 |
| `tests/conformance/language/accepted` | 336 | 0 |
| `tests/conformance/runtime` | 645 | 0 |
| `tests/core_conformance` | 470 | 0 |
| `hgl` (Linux only) | 266 | 0 |
| SDK folders from `fixtures::` entries in `gate.txt` | 1,883 | 55 |

For comparison the source scan counts files and lines starting with
`test `. It misses documentation examples and declaration errors and
includes tests that expect rejection.

| Source selected | HGL files | Ordinary test declarations |
| --- | ---: | ---: |
| Core language rejected | 156 | 89 |
| Core language accepted | 96 | 331 |
| Core runtime including its real-time files | 104 | 647 |
| Core's own tests | 61 | 473 |
| SDK gate fixture folders | 173 | 1,912 |
| SDK full-only fixture folders | 213 | 1,519 |
| SDK integration folder | 2 | 0 |
| SDK fixture at directory root | 1 | 7 |

[Packed jobs](../../crates/hgl_build_tool/src/packed.rs) run the four
[Core roots](../../crates/hgl_build_tool/src/core_gate.rs) without the
real-time tier, plus documentation on Linux. The SDK's
[79 entries](../../crates/hgl_cli/tests/hgraph/gate.txt) include 17
[folder programs](../../crates/hgl_cli/tests/hgraph/fixtures.rs).
The other 62 include application, provider, record and build tests. One
checks deliberate failures and an unsupported expectation in
`demo.nullable_delta_expectations.hgl`. The 389 fixture files alone
cannot reproduce either gate.

To repeat the case count, set `suite` to one of the roots above and
`report` to a fresh output path. With `hgl` and `jq` on the path, run

```sh
result=0
hgl test "$suite" --results-json "$report" || result=$?
test "$result" -eq 2 &&
    jq 'group_by(.kind) | map({kind: .[0].kind, cases: length})' "$report"
```

To repeat the SDK gate source count from the repository root, run

```sh
root=crates/hgl_cli/tests/hgraph
sed -n 's/^fixtures:://p' "$root/gate.txt" |
while IFS= read -r suite; do
    find "$root/fixtures/$suite" -name '*.hgl' -type f
done | xargs awk 'FNR == 1 { files++ } /^test / { tests++ } END { print files, tests }'
```

### Reading the comparison

1. Each landed group supplies one pair, regardless of how many changes
   it contains. Record both revisions, pinned submodules, pack and
   report IDs. Use each revision's own compiler, sources,
   suite lists and test host. Partition by platform and gate as in
   [tests.toml](../../tests.toml).
2. Enumerate fresh cases with the gate's selectors and results JSON
   (TST-14, TST-15). For harness entries capture each native invocation,
   including scratch inputs and selected entries. Match by suite, harness
   test, invocation, module, case kind and name. Keep the job ID for CPU
   accounting so splitting a job does not change case identity. Count newly selected
   cases as misses and report removals separately. Separate rejections,
   unsupported cases, harness-only checks and unavailable captures.
   Never match two failed emissions.
3. Stop the native build plan before compilation. For each executable,
   hash the sorted relative names and exact bytes of all generated
   inputs it uses, including entry, test and shared module units and
   transitive headers. Use identical logical paths. Where dependency
   information is incomplete compare the entire emitted tree. A
   [file-at-a-time diff](../../scripts/compare-emit.sh) loses program
   context. Compare the actual runtime library and SDK artifact contents
   separately, including headers. A matching version string is insufficient.
4. For each pair report selected native cases, comparable cases, equal
   emission, equal emission **and** runtime **and** SDK, then full-key
   matches. Count each case once within its invocation. Also report
   distinct matching invocations. Sum numerators and denominators across
   pairs and show missing coverage. Keep macOS and Linux separate.
5. Sum user and system seconds from each landing's
   [SDK job lines](../../crates/hgl_build_tool/src/packed/timing.rs)
   once per wholly matching job. Label this gross job CPU, including
   checks and emission that still run. For a mixed job report only its
   total as an upper bound and leave matching CPU unknown unless the
   report times the matching work separately. With reporting enabled,
   each Core root has a separate job and Linux adds `core:docs`.
   The two SDK groups `sdk:gate-runtime` and `sdk:gate-rest` each
   span harness entries. Without reporting the jobs collapse to
   `core:all` (plus Linux docs) and `sdk:gate`.
   Never prorate CPU by case count or add Ninja edge seconds to it.

Use the final passing attempt for each job. The [packed runner](../../crates/hgl_build_tool/src/packed.rs)
prints `SDK job` before validating the documentation report, so a timing
line alone cannot establish success. Record missing CPU readings as unknown.
The [build driver's object counts](hgraph.md#the-build-driver) measure
sharing within a run. Neither a restored object nor a ready-made runtime
library establishes equality with the previous landing.

## Conditions for a skip

Always rediscover, analyse, emit and verify inventory and diagnostics.
Use a versioned, length-delimited manifest with a content digest over
each of the following groups. Missing or ambiguous inputs force a run.

| Group | Include |
| --- | --- |
| Program | Emitted tree above, build graph, generated test host and launcher, ordered case selection and arguments, working directory and input files |
| Native dependencies | Runtime, SDK, precompiled headers, providers, transitive headers and loaded libraries by content |
| Toolchain | Compiler, linker, standard library, sysroot and build tools by content, target triple, ordered compile and link flags, defines, include order, optimisation, sanitizers and response files |
| Verdict | Test driver and comparator logic, record schema, expected records and traces, fixtures read at run time, gap lists and comparison options |
| Host | OS image, architecture, ABI and CPU features, environment including locale, time zone, loader paths and SDK settings, seeds, concurrency and resource limits |

Keep the compiler that emits HGL out of the key where its entire contribution
is captured by emission. If it also supplies the test driver, account for
that code. Start with a fixed environment and isolated inputs. Run clock,
network, progress, debugger, cache behaviour, failure-path and other
stateful checks every time. Keep changed-fixture checks independent.
Require agreement with the fresh case roster and rerun record comparison
on a hit. Record the producing revision and digest beside every reused case.

### Who can publish

Store immutable manifests, records and outcomes in a CI-owned artifact
store outside build workspaces. Only a trusted service can publish into
the shared index. It verifies the exact revision, trusted runner, input
digests, complete passing inventory and successful main run or confirmed
landing of that exact gate revision. Stage gate output privately until
landing. Discard it on replacement, failure or abandonment. Never promote
a branch cache or let test code write the index or hold publishing credentials.
Unreviewed runs can read verified public entries and keep scratch data
private to their run. No gate reads scratch data. Reject bad signatures,
mismatched contents and unavailable records as misses.

### Finding a wrong skip

Start with deterministic Core and SDK fixture executables. Log predicted
hits while building and running everything. Compare records and statuses.
Measure CPU in paired runs with identical object-sharing settings, charging
the pilot for lookup, storage and its share of audit runs. Enable reuse only
with at least 10% net CPU savings and complete agreement.

Daily, run both complete gate selections on each host on the same main
revision with result reads
and object sharing disabled, from clean workspaces. Compare fresh and
predicted inventories, records and outcomes before publishing. Sample
hits on landings too. On disagreement disable reads, quarantine the
affected key generation, retain both manifests and reports, and rerun
affected revisions cold. Fix the missing input or exclude the case and
invalidate old entries before resuming.

## Which files to take to Core

Apply [CONF-1 through CONF-4](../../spec/hgl_core/spec/testing-and-eval.md).
Start with the accepted and rejected rows. Preserve case expectations,
check for existing Core coverage, isolate competing candidates and keep
multi-module language programs under their own program roots. Keep
`q695.a` and `q695.z` with `q695.b`, and the parent declarations with
`audit.parent_order.rejected`. Split files with expected errors by case.
Move observable `eval` traces to runtime. In `demo.candidate_anonymous`
only the first two tests use traces. The other two test FN-17 selection.
Likewise separate the value cases from the trace checks in `audit.unmatched`
and `demo.generic_bracket_bases`. Take the latter's helper part with it.
Split the rejection in `given.held` from its TIME-9a traces.
Keep the GEN-39g basket expectation limited to what it actually exercises.

Run the same Core expectations on each target. Track unsupported cases by
qualified name and reason in [hgraph's list](../../crates/hgl_hgraph/ci/unsupported_cases.toml)
and [Rust's list](../../runtime/rust/ci/unsupported_cases.toml).
Fail on missing cases, changed reasons, unexpected failures or stale
exceptions. [CoreTarget](../../crates/hgl_build_tool/src/core_target.rs)
does not yet offer hgl-rust for the whole suite. Enable that runner before
claiming cross-target coverage. Retain compiler-specific checks and update
their source references before deleting any shared input.

### File survey

Paths are relative to `crates/hgl_cli/tests/hgraph/fixtures/`.
A scan found 286 compiler marks, one golden and 102 unmarked files.
The following command reproduces the initial grouping, including the
reason to inspect each marked file.

```sh
find crates/hgl_cli/tests/hgraph/fixtures -name '*.hgl' -type f |
LC_ALL=C sort | while IFS= read -r file; do
    awk '/^# eval-run:/ { mark=$0 }
         /^test / { tests++ }
         /# expect-error/ { errors++ }
         END { print FILENAME, tests+0, errors+0, mark }' "$file"
done
```

The table groups the scan by directory after reviewing exceptions.
**95 candidates** comprise 65 accepted, two rejected, 12 to split at
expected errors and 16 with traces. Of these, 26 files with 111 ordinary
test declarations are in the 17 gate folders. These are proposed
expectations for Core review.
A compiler mark can cover a portable assertion such as distinguishing
a published null from silence (TYPE-16, TST-5). Conversely an unmarked
file can exercise C++ header names. The ten part files need their
consumers. Keep the 22 listed local files for naming, native bindings,
target coverage or integration tests without a `run` (CONF-3).
Two compare runtime message text. Keep `demo.unread_null_input` local
under CONF-4 and separate the timeout wording in `demo.service_replies`
before considering its other traces.
All 262 files omitted from the table carry a compiler or golden mark.
Leave them in place pending individual review, especially those marked
only with a baseline date. A mark alone cannot establish portability.

| Disposition | Directory | Files |
| --- | --- | --- |
| accepted | `calls_and_types` | `audit.abstract_one_field.hgl`, `audit.boxed_places.hgl`, `audit.nullable_constants.hgl`, `audit.pany_values.hgl`, `audit.recursive_parent_conversions.hgl`, `audit.required_box_equality.hgl`, `demo.equality.hgl`, `demo.type_values.hgl`, `demo.var_places.hgl` |
| accepted | `collections` | `demo.atomic_deltas.hgl` |
| accepted | `full/atomic` | `demo.atomic_constructors.hgl`, `demo.atomic_members.hgl` |
| accepted | `full/collections` | `demo.fixed_list_arguments.hgl` |
| accepted | `full/constraints` | `examples.tuple_specificity.hgl` |
| accepted | `full/formatting` | `demo.conversion.hgl`, `demo.flags.hgl`, `demo.spin_both.hgl`, `demo.spin_inner.hgl`, `demo.spin_other.hgl`, `demo.spin_outer.hgl`, `forwarded_patterns.hgl`, `keyed_format.hgl`, `q695.b.hgl` |
| accepted | `full/generics` | `demo.callable_specialization.hgl`, `demo.field_defaults.hgl`, `demo.forwarded_callback_contexts.hgl`, `demo.generic_call_defaults.hgl`, `demo.inherited_defaults.hgl` |
| accepted | `full/keyed` | `demo.dictionary_loops.hgl`, `probe.keyed_keyword_const_miscompile.hgl` |
| accepted | `full/nullable` | `audit.abstract_recursive.hgl`, `audit.nullable_ancestor.hgl`, `audit.nullable_delta.hgl`, `audit.nullable_wider.hgl`, `audit.one_field_recursive.hgl`, `audit.recursive_nullable.hgl`, `demo.declared_part_equality.hgl` |
| accepted | `full/packs` | `demo.pack_signatures.hgl` |
| accepted | `full/places` | `audit.pvar_alias.hgl`, `audit.pvar_bit.hgl`, `audit.var_abstract.hgl`, `audit.var_dictionary.hgl`, `demo.computed_pack_passes.hgl`, `demo.mutable_places.hgl`, `demo.pack_member_facts.hgl`, `demo.string_append.hgl` |
| accepted | `full/types` | `audit.nested_requested_decl.hgl`, `audit.parent_candidates.hgl`, `audit.parent_order.hgl`, `audit.parent_test_candidates.hgl`, `audit.parent_test_types.hgl`, `demo.empty_tuples.hgl`, `demo.instance_obligations.hgl`, `demo.tagged_bounds.hgl`, `demo.tagged_dict.hgl`, `demo.tagged_failure.hgl`, `demo.tagged_field.hgl`, `demo.tagged_list.hgl`, `is_tests.configured_proofs.hgl`, `is_tests.types.hgl` |
| accepted | `operators` | `demo.adapting_literals.hgl` |
| accepted | `struct_connections` | `is_values.proved.hgl` |
| accepted | `values` | `demo.block_constants.hgl`, `demo.collections.hgl`, `demo.conditional_types.hgl` |
| keep | `full/graph` | `demo.unread_null_input.hgl` |
| keep | `full/keyed` | `demo.colliding_hash.hgl` |
| keep | `full/modules` | `cycle.left.hgl`, `cycle.right.hgl`, `demo.inner.hgl`, `demo.left.hgl`, `demo.named.hgl`, `demo.names.hgl`, `demo.outer.hgl`, `demo.right.hgl`, `demo.std.hgl`, `m.two.ex_tra.hgl`, `m.two.hgl`, `other.hgl`, `point.hgl` |
| keep | `full/operators` | `core.hgl`, `demo.required_symbol_configuration.hgl` |
| keep | `integration` | `core_conformance.named_test_helpers.hgl`, `demo.configured.hgl` |
| keep | `services` | `demo.service_replies.hgl` |
| keep | `values` | `demo.composites.hgl`, `demo.values.hgl` |
| part | `calls` | `demo.callback_library.hgl`, `demo.instance_selection_library.hgl` |
| part | `full/branches` | `review.across.widened.hgl` |
| part | `full/formatting` | `q695.a.hgl`, `q695.z.hgl` |
| part | `full/packs` | `demo.generic_bracket_bases.helpers.hgl`, `demo.packdepends.hgl` |
| part | `full/services` | `a.hgl`, `b.hgl` |
| part | `struct_connections` | `given.shapes.hgl` |
| rejected | `full/generics` | `demo.option_declarations_rejections.hgl` |
| rejected | `full/types` | `audit.parent_order.rejected.hgl` |
| split | `elements` | `examples.elements.hgl` |
| split | `full/candidates` | `demo.candidate_callable_options.hgl` |
| split | `full/collections` | `demo.fixed_reads.hgl` |
| split | `full/constraints` | `demo.tuple_text_requirements.hgl` |
| split | `full/generics` | `demo.named_law_requirements.hgl` |
| split | `full/nullable` | `demo.delta_tuple_comparison.hgl` |
| split | `full/places` | `demo.reflected_pack_followups.hgl` |
| split | `full/types` | `demo.tagged_places.hgl`, `is_tests.conditions.hgl` |
| split | `operators` | `demo.any_laws.hgl` |
| split | `struct_connections` | `given.held.hgl`, `given.instances.hgl` |
| trace | `calls_and_types` | `audit.one_field_any.hgl` |
| trace | `captures` | `demo.fold.hgl` |
| trace | `elements` | `demo.selected_list.hgl`, `demo.zero_size_list.hgl` |
| trace | `full/atomic` | `demo.dispatch.hgl`, `demo.dispatch_default.hgl`, `demo.dispatch_state.hgl` |
| trace | `full/candidates` | `demo.candidate_anonymous.hgl` |
| trace | `full/graph` | `audit.unmatched.hgl`, `demo.deltas.hgl` |
| trace | `full/packs` | `demo.generic_bracket_bases.hgl` |
| trace | `full/places` | `demo.last.hgl`, `demo.rebind_place.hgl` |
| trace | `selection` | `demo.dispatch_basket.hgl`, `demo.widened_branch.hgl` |
| trace | `services` | `demo.service_eval.hgl` |
