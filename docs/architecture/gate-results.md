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
need separate capture. The counts in this section refer to that revision.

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
   report times the matching work separately. Parallel runs give one
   `SDK job pool` total because the child CPU counter includes all
   overlapping groups. On serial runs with reporting enabled, each
   Core root has a separate job and Linux adds `core:docs`.
   The two SDK groups `sdk:gate-runtime` and `sdk:gate-rest` each
   span harness entries. Without reporting the jobs collapse to
   `core:all` (plus Linux docs) and `sdk:gate`.
   Never prorate CPU by case count or add Ninja edge seconds to it.

Use the final passing attempt for each job. The [packed runner](../../crates/hgl_build_tool/src/packed.rs)
can print `SDK job` before validating the documentation report, so a timing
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
revision from clean workspaces with result reads and object sharing disabled. Compare fresh and
predicted inventories, records and outcomes before publishing. Sample
hits on landings too. On disagreement disable reads, quarantine the
affected key generation, retain both manifests and reports, and rerun
affected revisions cold. Fix the missing input or exclude the case and
invalidate old entries before resuming.

## Which files to take to Core

Apply [CONF-1 through CONF-4](../../spec/hgl_core/spec/testing-and-eval.md)
to each expectation. The [fixture mark](hgraph.md#pull-request-checks)
records why the compiler exercises a file. Even a C++ golden can use an
ordinary HGL program whose expected results belong in Core.

- **Value** goes to language/accepted for results fixed before a run.
  Preserve module roots, imports and parts for multi-module cases (CONF-3).
- **Reject** goes to language/rejected for declarations and tests with
  `# expect-error`. Preserve the category and code. Rejection takes
  precedence even when the rejected source contains `eval`.
- **Trace** goes to runtime for observable `eval` behaviour (TST-5 to TST-9),
  including errors and assertions on a saved recording. Keep setup and
  dependent assertions together. Split independent value assertions out
  even within one test, as in `demo.generic_bracket_bases`. Its helper
  part also has an accepted test of its own.
- **Part** supplies declarations to a consumer. Keep `q695.a` and
  `q695.z` with `q695.b`, for example. Keep the parent declarations with
  `audit.parent_order.rejected` and isolate competing candidates.

In `demo.callable_block_defaults`, take `value_defaults` to accepted
and `graph_defaults` to runtime (UNIT-7, UNIT-8). In
`demo.reflected_eval_inputs`, take `scalar_cells` and `fixed_list_cells`
to runtime and `wrong_cell` to rejected with `type.mismatch` (GEN-17,
TST-5). Separate the rejected declaration in `given.held` from its four
TIME-9a traces. Keep the GEN-39g basket expectation limited to what it
actually exercises.

### What stays here

Retain the generated headers, C++ name and offset checks, golden comparisons
and SDK harness checks here (CONF-4). The table identifies HGL expectations
to share. For example, `full/modules` checks imported types and legal HGL
names (UNIT-6, UNIT-12), while header collisions are specific to the
compiler. In `demo.temporal` share the traces and keep the emitted C++
golden here. Check existing Core coverage first, especially the result
and nullable cases in `demo.lifting` and `demo.nullable_branches`.
Update compiler tests to read shared sources before deleting any inputs.

**Extract trace** means only the following portions are candidates.

- In [the nullable delta harness](../../crates/hgl_cli/tests/hgraph/nullable_delta_expectations.rs),
  take `scalar_null` and `atomic_null` (TYPE-16, TST-5). Keep the four
  deliberately wrong expectations and the unsupported payload report here.
- In `demo.service_replies` leave `a_direct_timeout` here for its exact
  message. Take the other ten traces. In contrast, FN-20 specifies the
  message in `audit.expect_guards`.
- Take `stubbed` in `examples.services.wire` with its HGL echo adaptor.
  Leave the unused native socket declaration here (SVC-3, CONF-2).

**Local** covers `demo.unread_null_input` (runtime wording and the ERR-12
gap in #2157), the two `full/operators` files (replacement Core with a
native equality binding), and both integration tests (no `run`, CONF-3).

Run the same Core expectations on each target. Track unsupported cases by
qualified name and reason in [hgraph's list](../../crates/hgl_hgraph/ci/unsupported_cases.toml)
and [Rust's list](../../runtime/rust/ci/unsupported_cases.toml).
Fail on missing cases, changed reasons, unexpected failures or stale
exceptions. [CoreTarget](../../crates/hgl_build_tool/src/core_target.rs)
does not yet offer hgl-rust for the whole suite. Enable that runner before
claiming cross-target coverage.

### File survey

At `cccfc626b` the 391 files under `crates/hgl_cli/tests/hgraph/fixtures/`
contain 3,469 ordinary test declarations. **373 files offer candidate
expectations**. Of these, 76 have value checks alone, two rejections alone,
204 traces alone, 88 need splitting between packs or accepted and rejected
cases, and three need extraction as above. The remaining 13 supporting
files and five local files are listed too. The 17 gate folders contain
171 candidate files with 1,933 ordinary test declarations before extraction.
These are source counts, separate from the earlier case inventory.

To reproduce the first pass, list test boundaries, expected errors and
uses of `eval` together. Check each match against the enclosing declaration
or test, including assertions that depend on a recording. The table groups
the reviewed results by directory. A plus sign identifies a split.

```sh
find crates/hgl_cli/tests/hgraph/fixtures -name '*.hgl' -type f |
LC_ALL=C sort | while IFS= read -r file; do
    awk 'FNR == 1 { print FILENAME }
         /^(integration_)?test |# expect-error/ { print FNR, $0; next }
         { sub(/#.*/, "") }
         /(^|[^[:alnum:]_])eval([^[:alnum:]_]|$)/ { print FNR, $0 }' "$file"
done
```

| Directory | Disposition | Files |
| --- | --- | --- |
| `.` | extract trace | `demo.nullable_delta_expectations.hgl` |
| `branches` | trace | `review.anonymous_routes.hgl`, `review.made_references.hgl`, `review.routes.hgl` |
| `calls` | trace | `demo.bare_callback_templates.hgl`, `demo.nullable_children.hgl`, `demo.shared_calls.hgl` |
| `calls` | value + reject + trace | `demo.callback_alternatives.hgl` |
| `calls` | value + trace | `demo.callback_results.hgl`, `demo.checked_calls.hgl`, `demo.function_arguments.hgl`, `demo.given_functions.hgl`, `demo.inherited_defaults.hgl`, `demo.instance_selection.hgl` |
| `calls` | value + trace | `demo.member_calls.hgl`, `demo.packs.hgl` |
| `calls` | part | `demo.callback_library.hgl`, `demo.instance_selection_library.hgl` |
| `calls_and_types` | trace | `probe.captured_list.hgl`, `probe.captured_names.hgl`, `probe.same_state.hgl` |
| `calls_and_types` | value | `audit.abstract_one_field.hgl`, `audit.boxed_places.hgl`, `audit.nullable_constants.hgl`, `audit.pany_values.hgl`, `audit.recursive_parent_conversions.hgl`, `audit.required_box_equality.hgl` |
| `calls_and_types` | value | `demo.equality.hgl`, `demo.type_values.hgl`, `demo.var_places.hgl` |
| `calls_and_types` | value + trace | `audit.expect_guards.hgl`, `audit.expect_instances.hgl`, `audit.joined_box_comparisons.hgl`, `audit.one_field_any.hgl`, `demo.type_argument_kinds.hgl`, `probe.fixed_list_parameters.hgl` |
| `captures` | trace | `audit.boxed_captures.hgl`, `demo.fold.hgl`, `demo.ordered_captures.hgl`, `review.capture_restart_arguments.hgl`, `review.capture_results.hgl`, `review.capture_routes.hgl` |
| `captures` | trace | `review.capture_samples.hgl`, `review.ref_start.hgl` |
| `collections` | trace | `demo.delta_arguments.hgl`, `demo.delta_results.hgl`, `demo.lists.hgl`, `demo.lists.overflow.hgl`, `demo.made_of_connections.hgl`, `guarded_index.hgl` |
| `collections` | value | `demo.atomic_deltas.hgl` |
| `collections` | value + trace | `demo.atomic_arguments.hgl` |
| `elements` | trace | `demo.selected_list.hgl`, `demo.zero_size_list.hgl`, `examples.composition_elements.hgl`, `m.hgl` |
| `elements` | value + reject | `examples.elements.hgl` |
| `elements` | value + trace | `demo.elements.hgl` |
| `full/atomic` | trace | `demo.atomic_constants.hgl`, `demo.atomic_fields.hgl`, `demo.atomic_forms.hgl`, `demo.atomic_struct_dict.hgl`, `demo.dispatch.hgl`, `demo.dispatch_default.hgl` |
| `full/atomic` | trace | `demo.dispatch_state.hgl`, `demo.guarded_lets.hgl`, `demo.inner_values.hgl`, `demo.loop_items.hgl`, `demo.nullable_payloads.hgl`, `demo.result_forms.hgl` |
| `full/atomic` | value | `demo.atomic_constructors.hgl`, `demo.atomic_members.hgl` |
| `full/atomic` | value + trace | `demo.abstract_boundaries.hgl`, `demo.atomic_abstract.hgl` |
| `full/branches` | trace | `audit.covered_switch_loop_return.hgl`, `audit.discarded_graph_call.hgl`, `audit.loop_nonlocal.hgl`, `audit.multiple_bindings.hgl`, `audit.temporal_loop_return.hgl`, `audit.unselected_ordinary_failures.hgl` |
| `full/branches` | trace | `audit.var_and_value.hgl`, `audit.wiring_switch_in_temporal_arm.hgl`, `demo.child_construction.hgl`, `demo.deferred_arms.hgl`, `demo.shared_continuation.hgl`, `review.across.hgl` |
| `full/branches` | value + trace | `audit.disambiguated_locals.hgl`, `demo.constant_parts.hgl` |
| `full/branches` | part | `review.across.widened.hgl` |
| `full/candidates` | value + reject | `demo.candidate_callable_options.hgl` |
| `full/candidates` | value + reject + trace | `demo.candidate_function_arguments.hgl` |
| `full/candidates` | value + trace | `demo.candidate_anonymous.hgl`, `demo.candidate_names.hgl`, `demo.exact_candidates.hgl`, `demo.instance_result_context.hgl`, `demo.instance_result_shapes.hgl`, `demo.operator_configuration.hgl` |
| `full/candidates` | value + trace | `demo.operator_symbols.hgl`, `demo.option_declarations.hgl` |
| `full/collections` | reject + trace | `demo.comprehension_phases.hgl` |
| `full/collections` | trace | `demo.list_positions.hgl`, `demo.nested_collections.hgl`, `demo.resized_lists.hgl`, `demo.staged_leaves.hgl` |
| `full/collections` | value | `demo.fixed_list_arguments.hgl` |
| `full/collections` | value + reject | `demo.fixed_reads.hgl` |
| `full/collections` | value + trace | `demo.fixed_list_candidates.hgl`, `demo.slices.hgl` |
| `full/constraints` | value | `examples.tuple_specificity.hgl` |
| `full/constraints` | value + reject | `demo.tuple_text_requirements.hgl` |
| `full/constraints` | value + reject + trace | `demo.categories.hgl` |
| `full/formatting` | value | `demo.conversion.hgl`, `demo.flags.hgl`, `demo.spin_both.hgl`, `demo.spin_inner.hgl`, `demo.spin_other.hgl`, `demo.spin_outer.hgl` |
| `full/formatting` | value | `forwarded_patterns.hgl`, `keyed_format.hgl`, `q695.b.hgl` |
| `full/formatting` | value + trace | `anonymous_const_keys.hgl`, `module_helper_patterns.hgl` |
| `full/formatting` | part | `q695.a.hgl`, `q695.z.hgl` |
| `full/generics` | reject | `demo.option_declarations_rejections.hgl` |
| `full/generics` | value | `demo.callable_specialization.hgl`, `demo.field_defaults.hgl`, `demo.forwarded_callback_contexts.hgl`, `demo.generic_call_defaults.hgl`, `demo.inherited_defaults.hgl` |
| `full/generics` | value + reject | `demo.named_law_requirements.hgl` |
| `full/generics` | value + reject + trace | `demo.call_roles.hgl`, `demo.instance_literals.hgl` |
| `full/generics` | value + trace | `demo.callable_block_defaults.hgl`, `demo.configuration_parameters.hgl`, `demo.generic_null_defaults.hgl` |
| `full/graph` | trace | `audit.raise_temporal_branch.hgl`, `demo.deltas.hgl`, `demo.keyed.hgl`, `demo.lifting.hgl`, `demo.nested.hgl`, `demo.nullable_branches.hgl` |
| `full/graph` | trace | `demo.ordered_nullable_accumulator.hgl`, `demo.structs.hgl` |
| `full/graph` | value + reject + trace | `examples.configured_values.hgl` |
| `full/graph` | value + trace | `audit.unmatched.hgl` |
| `full/graph` | local | `demo.unread_null_input.hgl` |
| `full/keyed` | trace | `demo.composite_entries.hgl`, `demo.composite_entry_parts.hgl`, `demo.keyed_field_configuration.hgl`, `demo.keyed_field_graphs.hgl`, `demo.keyed_field_kinds.hgl`, `demo.keyed_field_places.hgl` |
| `full/keyed` | trace | `demo.keyed_fields.hgl`, `demo.keyed_forms.hgl` |
| `full/keyed` | value | `demo.colliding_hash.hgl`, `demo.dictionary_loops.hgl`, `probe.keyed_keyword_const_miscompile.hgl` |
| `full/modules` | value | `cycle.right.hgl`, `demo.named.hgl`, `demo.names.hgl`, `demo.outer.hgl`, `demo.right.hgl`, `demo.std.hgl` |
| `full/modules` | value | `other.hgl` |
| `full/modules` | value + trace | `m.two.ex_tra.hgl`, `m.two.hgl` |
| `full/modules` | part | `cycle.left.hgl`, `demo.inner.hgl`, `demo.left.hgl`, `point.hgl` |
| `full/nullable` | trace | `audit.pnullable_default.hgl`, `audit.pnullable_generic.hgl` |
| `full/nullable` | value | `audit.abstract_recursive.hgl`, `audit.nullable_ancestor.hgl`, `audit.nullable_delta.hgl`, `audit.nullable_wider.hgl`, `audit.one_field_recursive.hgl`, `audit.recursive_nullable.hgl` |
| `full/nullable` | value | `demo.declared_part_equality.hgl` |
| `full/nullable` | value + reject | `demo.delta_tuple_comparison.hgl` |
| `full/operators` | local | `core.hgl`, `demo.required_symbol_configuration.hgl` |
| `full/packs` | trace | `demo.pack_child_operations.hgl`, `demo.pack_endpoint_guards.hgl` |
| `full/packs` | value | `demo.generic_bracket_bases.helpers.hgl`, `demo.pack_signatures.hgl` |
| `full/packs` | value + reject + trace | `demo.pack_reads.hgl`, `examples.pack_forms.hgl` |
| `full/packs` | value + trace | `demo.forwarded_packs.hgl`, `demo.generic_bracket_bases.hgl`, `demo.pack_key_conditions.hgl`, `demo.packdepends_tests.hgl` |
| `full/packs` | part | `demo.packdepends.hgl` |
| `full/places` | trace | `demo.last.hgl`, `demo.rebind_place.hgl` |
| `full/places` | value | `audit.pvar_alias.hgl`, `audit.pvar_bit.hgl`, `audit.var_abstract.hgl`, `audit.var_dictionary.hgl`, `demo.computed_pack_passes.hgl`, `demo.mutable_places.hgl` |
| `full/places` | value | `demo.pack_member_facts.hgl`, `demo.string_append.hgl` |
| `full/places` | value + reject | `demo.reflected_pack_followups.hgl` |
| `full/places` | value + reject + trace | `demo.written_pack_types.hgl` |
| `full/places` | value + trace | `demo.nullable_places.hgl` |
| `full/services` | trace | `demo.publish_composites.hgl`, `demo.publish_struct_literal.hgl`, `demo.publish_types.hgl`, `demo.publish_windows.hgl`, `demo.publishes.hgl`, `demo.service_captures.hgl` |
| `full/services` | trace | `demo.service_choice.hgl`, `demo.service_keys.hgl`, `demo.unused_binding.hgl`, `m.hgl` |
| `full/services` | part | `a.hgl`, `b.hgl` |
| `full/timing` | reject + trace | `demo.reflected_eval_inputs.hgl` |
| `full/timing` | trace | `demo.activity.hgl`, `demo.store.child_start.hgl`, `demo.timing.hgl`, `demo.wake_sources.hgl`, `probes.run_lifecycle.hgl`, `probes.store_keys.hgl` |
| `full/types` | reject | `audit.parent_order.rejected.hgl` |
| `full/types` | value | `audit.nested_requested_decl.hgl`, `audit.parent_candidates.hgl`, `audit.parent_order.hgl`, `audit.parent_test_candidates.hgl`, `audit.parent_test_types.hgl`, `demo.empty_tuples.hgl` |
| `full/types` | value | `demo.instance_obligations.hgl`, `demo.tagged_bounds.hgl`, `demo.tagged_dict.hgl`, `demo.tagged_failure.hgl`, `demo.tagged_field.hgl`, `demo.tagged_list.hgl` |
| `full/types` | value | `is_tests.configured_proofs.hgl`, `is_tests.types.hgl` |
| `full/types` | value + reject | `demo.tagged_places.hgl`, `is_tests.conditions.hgl` |
| `full/types` | value + trace | `demo.inherited_packs.hgl`, `demo.membership_conversions.hgl`, `demo.requires_parent.hgl`, `demo.struct_arguments.hgl`, `demo.struct_sizes.hgl`, `demo.tuple_fields.hgl` |
| `full/types` | value + trace | `demo.unbundled_structs.hgl`, `demo.written_selection.hgl`, `is_tests.bodies.hgl` |
| `full/validity` | trace | `audit.own_validity.hgl`, `demo.active_losses.hgl`, `demo.key_wakes.hgl`, `demo.lifted_admission.hgl`, `demo.list_child_guards.hgl`, `demo.net_dictionary.hgl` |
| `full/validity` | trace | `demo.net_writes.hgl`, `demo.ref_children.hgl`, `demo.restored_entries.hgl`, `demo.result_marks.hgl`, `demo.signal_inputs.hgl`, `demo.window_children.hgl` |
| `full/validity` | trace | `demo.window_places.hgl`, `review.own_tick.hgl`, `review.write_after_invalidate.hgl` |
| `full/validity` | value + trace | `review.lost_children.hgl` |
| `full/wakes` | trace | `demo.lifted_functions.hgl`, `demo.sized_entries.hgl`, `demo.unbounded.hgl`, `demo.wake_guard.hgl` |
| `integration` | local | `core_conformance.named_test_helpers.hgl`, `demo.configured.hgl` |
| `literals` | value + trace | `demo.made_by_candidates.hgl` |
| `map_children` | reject + trace | `demo.live_map.hgl` |
| `map_children` | trace | `demo.map_boundaries.hgl`, `demo.map_child_changes.hgl`, `demo.map_child_clear.hgl`, `demo.map_child_clear_routes.hgl`, `demo.map_child_routes.hgl`, `demo.map_child_start.hgl` |
| `map_children` | trace | `demo.map_over_sets.hgl`, `demo.map_switches.hgl`, `demo.selected_map_lists.hgl` |
| `operators` | value | `demo.adapting_literals.hgl` |
| `operators` | value + reject | `demo.any_laws.hgl` |
| `operators` | value + reject + trace | `demo.operator_literal_options.hgl` |
| `outputs` | trace | `audit.run_entry_order.hgl`, `audit.stop_activity.hgl`, `demo.cancelled_keyed.hgl`, `demo.generic_window_fields.hgl`, `demo.mapped_windows.hgl`, `demo.source_yields.hgl` |
| `outputs` | trace | `demo.window_invalidation.hgl` |
| `outputs` | value + reject + trace | `audit.collection_operations.hgl` |
| `selection` | trace | `demo.dictionary_selection.hgl`, `demo.dispatch_across.hgl`, `demo.dispatch_basket.hgl`, `demo.dispatch_options.hgl`, `demo.dispatch_parts.hgl`, `demo.live_list_index.hgl` |
| `selection` | trace | `demo.ordered_bindings.hgl`, `demo.saved_entries.hgl`, `demo.widened_branch.hgl`, `probe.list_branch_entry.hgl`, `probe.list_whole_selection.hgl`, `returning_readers.hgl` |
| `selection` | trace | `review.first_written_fields.hgl`, `review.forwarded_positions.hgl`, `review.moved_collections.hgl`, `review.moved_members.hgl`, `review.moved_readers.hgl`, `review.split_inputs.hgl` |
| `selection` | value + trace | `demo.dispatch_generic_child.hgl`, `demo.negative_list_indices.hgl` |
| `services` | trace | `demo.atomic_collections.hgl`, `demo.channels.hgl`, `demo.service_eval.hgl`, `demo.service_timing.hgl`, `demo.service_windows.hgl`, `demo.services.hgl` |
| `services` | trace | `demo.window_samples.hgl`, `examples.services.desk.hgl` |
| `services` | extract trace | `demo.service_replies.hgl`, `examples.services.wire.hgl` |
| `struct_connections` | reject + trace | `given.held.hgl` |
| `struct_connections` | trace | `given.checked_children.hgl`, `given.continued.hgl`, `given.empty_writes.hgl`, `given.graphs.hgl`, `given.iteration.hgl`, `given.kept.hgl` |
| `struct_connections` | trace | `given.lifted.hgl`, `given.loops.hgl`, `given.nodes.hgl`, `given.outputs.hgl`, `given.own_kind.hgl`, `given.parts.hgl` |
| `struct_connections` | trace | `given.split.hgl`, `given.widened.hgl`, `given.windows.hgl` |
| `struct_connections` | value | `is_values.proved.hgl` |
| `struct_connections` | value + reject | `given.instances.hgl` |
| `struct_connections` | value + reject + trace | `examples.is_test.hgl` |
| `struct_connections` | part | `given.shapes.hgl` |
| `temporal` | trace | `demo.atomic_entries.hgl`, `demo.atomic_inference.hgl`, `demo.atomic_positions.hgl`, `demo.atomic_traces.hgl`, `demo.branch_samples.hgl`, `demo.constant_connections.hgl` |
| `temporal` | trace | `demo.map_no_result.hgl`, `demo.map_no_result_services.hgl`, `demo.no_child.hgl`, `demo.references.hgl`, `demo.temporal.hgl`, `demo.trace_choices.hgl` |
| `validity` | trace | `audit.optional_children.hgl`, `demo.absent_children.hgl`, `demo.absent_children_in_a_call.hgl`, `demo.absent_children_of_a_pack.hgl`, `demo.dictionary_child_guards.hgl`, `demo.input_bindings.hgl` |
| `validity` | trace | `demo.optional_children_at_an_index.hgl`, `demo.result_children_and_null.hgl`, `demo.whole_reads_and_null.hgl`, `demo.whole_reads_in_a_function.hgl`, `demo.whole_success.hgl` |
| `values` | trace | `demo.captured_endpoints.hgl`, `demo.compound_null_tests.hgl`, `demo.configurations.hgl`, `demo.control.hgl`, `demo.left_out_inputs.hgl`, `demo.places_in_out.hgl` |
| `values` | value | `demo.block_constants.hgl`, `demo.collections.hgl`, `demo.composites.hgl`, `demo.conditional_types.hgl`, `demo.values.hgl` |
| `values` | value + trace | `demo.date_parts.hgl`, `demo.direct_graph_calls.hgl`, `demo.returning_values.hgl` |
| `windows` | reject + trace | `demo.struct_window_trace.hgl` |
| `windows` | trace | `demo.empty_window_lists.hgl`, `demo.own_window_reads.hgl`, `demo.window_elements.hgl`, `demo.window_outputs.hgl`, `demo.window_trace.hgl`, `demo.window_withdrawal.hgl` |
| `windows` | trace | `demo.windows.hgl` |
| `windows` | value + trace | `demo.window_arguments.hgl` |
