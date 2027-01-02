# One evaluator for typed value code

Plan for #4755. Keep execution in [analyser layer 5](analyser-layers.md).
Start with the interpreter in `known_constants`. A size, an instance key
and an `expect` should all get the same value from the same selected call.
Each caller still decides which expressions its rule admits and where a
failure belongs. No optimiser, target or provider is needed.

## Where typing needs a value

Consider `const N: i64 = total(4)` and a parameter of type `list<i64, N>`.
Finishing the signature needs N. Computing N needs the typed body of
`total`. Typing a body today assumes finished signatures.
`pipeline::prepare_signatures` runs `read::index`, `read::complete` and
`declared::check` before `values::check` types initializers and installs
bodies module by module. A retry inside the first comparison still lacks
the selected call. A retry as bodies arrive leaves earlier comparisons and
keys stale.

Cut the circle by typing on demand across the whole program.

* Keep `constant_terms`, name resolution, literal decoding, written type
  and argument positions, expected types and source spans. Check the
  written form independently of its value (UNIT-13, GEN-2a, GEN-8c,
  FN-1). A call can initialise N or supply a call's generic value argument.
  Writing that call directly as a size or switch label remains illegal.
* Index all declarations, operator candidates and parameter kinds before
  completing any. `read::index` and `read::complete` are split so (#5551).
  The import pass has bound the candidates by then. Still to do: give each
  pending expression an owner, use, expected type and environment.
  Before ordinary bodies, demand enum numbers (TYPE-7), list and window
  sizes (TYPE-10/11), applied type arguments, generic defaults and
  `requires` operands needed for identity or selection (GEN-2/3/5/8).
  During typing, force a tuple index before choosing its element type
  (EXPR-7), and a candidate's needed option/default before deciding
  admission. Delay checks such as duplicate labels and delta key overlap
  until their typed operands exist (CTRL-6, TYPE-16).
* Have the typing driver schedule dependencies. Suspend the consumer,
  finish just the requested signature, type the initializer in its own
  scope, then the selected value body and omitted defaults on demand.
  For N, finish `total(i64) -> i64`, type its loop, run it once, then
  resume the list type. Use ordinary selection and its trial rollback.
  An undecided candidate blocks a choice. Never publish a trial's
  bindings, diagnostics or provisional type as final.
* Extend the `ValueCalls` boundary so layer 5 can return a request for
  missing typed data. Only the driver invokes typing. Retain dependent
  expressions with generic slots until substitution and replay in the
  concrete instance (GEN-7). Reuse completed bodies in the normal pass.
  Track waiting, active and complete requests by owner/use and context.
  On re-entry record the edge and stop expanding it. Resolve independent
  work before diagnosing a blocked group. Keep `cycles::check` over
  written dependencies including erased type operands, selected callees
  and omitted defaults. Even an untaken value branch counts (UNIT-13).
  A recursive function alone proves no constant cycle. Report a remaining
  scheduling impasse locally with its dependency chain.

### When a type can be compared (#4749, step 6)

Keep pending uses in a separate table. Before `declared::agree`,
unification, candidate ranking or instance lookup, complete the concrete
operands recursively, including members of composite constants. Resume
the waiting operation with the completed types. Run `declared::check`
on those signatures before the ordinary body sweep. A diagnosed failure
allows error recovery but supplies no instance key.

For `N = len([1, 2, 3, 4])`, typing the initializer selects the core
candidate. Only then can the evaluator take the length. For a generic
helper, first complete its own type and value arguments, build its
GEN-7 instance and run that instance's loop. If either yields 4, publish
`list<i64, 4>` immediately to all waiting consumers. Test both against
literal 4 and 5, reversing file and declaration order and checking the
number of instances as well as diagnostics.

Budget one saved result per demanded declaration or instance and one
waiter per dependency edge. Wake only those waiters when a result arrives.
This moves some body typing earlier and retains the dependency table
through signature checking. Count retried candidate trials separately
since rollback can repeat work even when the chosen body is reused.

## One execution

Take a typed expression or body, its program view (application and test
scope), concrete instance and requirement answers, argument slots, local
bindings and captured functions. Evaluate arguments in written order,
bind by slot, apply only omitted defaults in their defining context and
run the selected value callee. Use explicit frames for locals, mutation,
branches, loops, returns and result propagation. Execute just the chosen
path. Keep dependency and provider analysis separate from execution.

Return a typed value with shared children, or a reason and originating
site. Distinguish a pending type/body or generic substitution, a runtime
input, a provider dependency (LEX-12, NATIVE-7), an evaluation failure,
a previously diagnosed error, an unsupported operation and a work limit.
Keep ordinary `err` data distinct from a raised failure (ERR-5).
Cache completed closed values per program view, declaration, instance
and bound inputs including captures. Skip caching open frames. Keep
source spelling and use sites outside value keys. Never cache exhaustion
as a property of the expression.

Proposed initial engineering bounds per root are 65,536 steps and
65,536 newly copied elements or text bytes, following today's typed
step and computed copy budgets. Charge expressions, statements, calls,
loop iterations and bulk operations before doing the work. Share fuel
across nested calls and resumptions. Bound the explicit frame stack by
steps. Evaluate module dependencies once as separate roots in dependency
order so a long alias chain consumes no recursive stack. Record logical
cost with memoised calls and debit hits too, so cache warmth cannot decide
acceptance. Keep GEN-13's instance bounds separate.

At a required site give a local implementation diagnostic for exhaustion
with the exhausted counter, bound, root and stopping site. Likewise name
an unsupported operation. Neither establishes `constant.failure`.
Report an actual required failure once at its declaration or use (ERR-9,
UNIT-8/13), suppress cascades and leave optional folds alone on failure
or exhaustion. Test both sides of each bound, repeated reads and an
empty infinite loop.

## Consumers and regression tests

Tests below are in `hgl_analyser`. Keep the suites while moving their
implementation, then add cases the old readers miss.

| Today | Destination | Tests to keep |
| --- | --- | --- |
| `constant.rs`, `parts`, `comparisons`, `equality`, `given`, `left_out`, `operator_calls`, `refusals`, `written_out` | Value operations are in `constant_values.rs`. The reader only shrinks: `[constant_reader]` in `crates/hgl_analyser/layers.toml` holds its lines. Keep written admission. Project typed values. Follow selected calls and defaults for missing offsets, then delete source candidate filtering. | `analyser_values` modules `constants`, `constant_values`, `constant_identity`, `left_out_offsets` (especially `a_candidate_the_call_cannot_select_leaves_the_constant_known`) |
| `constant/computed.rs` | Replace the restricted call interpreter and deferred choices with typed bodies and instance replay. | `analyser_values` module `constant_parts` including `a_computed_constant_is_its_value`, `a_conditional_waits_for_its_instance`, `following_a_call_ends` |
| `known_constants.rs` | Generalise the frame runner. Route formatting, store keys, configured labels and const inputs through it. Retain each caller's eligibility checks. | Library tests `module_helper_read_budgets_do_not_depend_on_previous_checks`, `const_keys_compare_normalized_parts`, `core_comparison_defaults_require_core_answers` |
| `expected_calls.rs` | Shares argument, default and condition execution. Keeps call discovery, provider and parameter reads, line order and blame. | `analyser_declarations` module `expected_calls` including `a_condition_runs_the_functions_it_calls`, `the_first_false_line_rejects`, `a_generic_value_is_judged_in_each_instance`, `a_provider_is_found_in_the_defaults_left_out` |

* **#4749 (UNIT-13).** Feed one canonical value to `same`, type identity
  and instance keys (TYPE-3, GEN-13). Replace name-only fallback for
  computed constants. Test a generic loop returning the same number as
  a literal, including inside a composite. Signed zeros have separate
  identities and NaNs one. Written equality including `requires` uses
  language equality (GEN-3), with the reverse results for these pairs.
* **#4273 (FN-20).** Check fixed calls at declaration and dependent ones
  per instance, reporting at the making call. Pass over runtime inputs,
  provider needs and failed conditions. Report the first known false
  line with its own code and declaration site. On unsupported work or
  exhaustion stop before any later code can win and preserve runtime
  guards. Track this as incomplete coverage. Exercise recursion across
  instances, packs, dictionary/set iteration, result reads and date order.
* **#2944 (EXPR-16/17, CTRL-16).** Ask once per bound and context
  whether the expression is a compile-time constant and what its value
  is. Combine GEN-8c written admission with the typed result. Preserve
  the check on written locals and `const` parameters across substitution,
  allowing enclosing constant pass bindings. Replace the separate
  `constant_range` and `given_constant` decisions in `values/control`.
  Use the same pair of answers to classify the range, compute the list
  size and decide whether unrolling gives each pass a constant binding.
  Replay pending selections in the instance (GEN-7).

  Test `[for i in 0..<(A + B): offset + i]` with an `i64` connection
  as `offset`. When the program's own `add_` returns 4 for constants A
  and B, expect a connection of `list<i64, 4>` and four passes with
  constant `i` from 0 through 3. Check the same result for a core sum.
  The older #2944 expectation of an unsized list here conflicts with
  GEN-8c(3) and UNIT-13, which admit operators on constants regardless
  of who declares them. Any exclusion would need a specification change.

  Repeat with `0..<N` where N depends on a zoned time with its offset
  omitted. That read needs the run's provider (LEX-12). Expect a
  connection of unsized `list<i64>` without a `list.size` diagnostic.
  The graph builder determines the count and `i` is an ordinary value.
* **#4735 (OPS-12/14).** Execute the selected direct comparison or core's
  typed default with its bound `compare_` (`<=>`) answer. Implement only
  specified core primitives such as `cmp_outcome_number` by resolved
  native identity and signature. Preserve unordered outcomes, configured
  defaults and user overrides. Replace `is_builtin_comparison_body` and
  forwarding recognisers. Test equivalent core bodies with an extra
  local, a user comparison and a direct override that disagrees with it.

## Cost trial

Release `hgl` built here from the #4755 starting tree (2026.12.18).
Run `hgl check spec/hgl_core/hgl` alone and with the `hgl` tree of
[hgl_std at eb2b8a54](https://github.com/hhenson/hgl_std/tree/eb2b8a54abea41fb48a52ac9c76bd5d3cb7c1d27/hgl)
as a second root. Both checked cleanly. Times below are wall seconds
per fresh process, including loading. Rotate the three runs each round,
discard one warm-up round and take nine rounds.

| Roots | Baseline median (range) | Zero iterations | 64 iterations | Median paired increase (64 minus zero) |
| --- | ---: | ---: | ---: | ---: |
| Core, 25 files | 34.89 (24.04–78.48) | 41.57 | 34.46 | 1.12 |
| Core and std, 46 files | 24.01 (15.21–40.47) | 25.99 | 32.69 | 2.42 |

For each trial add one module with 200 distinct parameterless value
functions each returning `bounded(n)` for literal 0 or 64. Its only
`expect` checks `total(n) >= 0`. Use the mutable sum over `0..<n` from
`a_condition_runs_the_functions_it_calls`, without the clamp. As a
control, one call with 1 and `total(n) < 0` rejected with the specified
code on both roots.

This exercises the existing typed interpreter for 12,800 additional
loop iterations with the same declarations. Subtract within each round
before taking the median. Paired changes ranged from −46.86 to +14.21 s
on core and −5.23 to +13.44 s with std. Load varied enough to obscure
the incremental cost. The two baselines ran in separate batches.
Do not infer a speedup or extrapolate to a second typing pass. The trial
excludes scheduling and any saving from removing source walks. Measure
those by alternating old and new binaries on identical roots, counting
bodies typed, evaluations, steps and cache hits as each caller moves.

## Progress on #5049

Steps 1 and 2 cover `expected_calls`. In layer 5,
`known_constants/evaluation.rs` owns the frames and budget.
`Reader::evaluate` runs each admitted argument, omitted default or
condition with a fresh root. Nested calls and their defaults share that
root. The recursive depth guard remains 64.

`Outcome` is what a root comes to (#5550): its value, a runtime input, a
provider, a failure, an unsupported operation or a spent limit, each but
the value with its place. A limit names its counter, bound and root.
`Limits` holds the bounds of a root. FN-20 stops at a limit or an
unsupported operation and leaves the runtime guard in place. No caller
reports a limit yet. Pending requests and errors already reported get
their outcomes with the change that first gives one.

The source and computed readers remain. Formatting, store keys,
configured labels and const inputs still use their existing bounded
reads. Move formatting next, comparing the value, source span and
helper budget before switching the pattern reader.

## Progress on #5350

`typed_constants.rs` gives type identity, instance keys and the bounds of
ranges one value (#4749, #2944). It types and runs on demand, in a copy of the
program, what an open constant or a closed bound reaches: bodies, `expect`
lines, defaults and instances. No pass suspends. The pipeline reads the
signatures again with the values found, until no constant gains one. A program
with no open constant is read once, and the ordinary pass makes every report.

The copy costs one more reading of the signatures for each link of a chain of
types that name open constants, and one more typing of each body reached. The
source reader, `constant/computed.rs` and its candidate guesses remain.

Left, in this order, each to be filed under #1041:

1. Values of structs, boxes and `bytes` from a typed expression, and a field or
   an entry of one: `typed_constants.rs`, `constant/parts.rs`, `read.rs`.
2. A call written in place that runs a loop, `Box<up_to(4)>`, and generic value
   defaults: `constant/computed.rs`, `read/applications.rs`,
   `values/constants.rs`.
3. A range bound whose own operator takes a generic value parameter or the name
   of a pass, replayed in the instance (GEN-7): `values/constants.rs`,
   `values/control.rs`, `values/requirements/branch_types.rs`.
4. A failure of a typed expression as `constant.failure` at the declaration, and
   a spent limit named there: `typed_constants.rs`, `constant/refusals.rs`.
5. Formatting, store keys, configured labels and const inputs on
   `Reader::evaluate`: `formatting.rs`, `store_keys.rs`, `const_inputs.rs`,
   `values/label_values.rs`.
6. Typed comparison defaults in place of body matching (#4735):
   `known_constants.rs`, `values/part_equalities.rs`.
7. The rest of FN-20 (#4273): `expected_calls.rs`,
   `known_constants/evaluation.rs`.
8. Suspended signature requests in place of the second reading, then the removal
   of the source execution: `pipeline.rs`, `read.rs`, `declared.rs`,
   `constant.rs`, `constant/computed.rs`, `constant/operator_calls.rs`.

## Independently landable changes

1. Preserve a spent limit as a separate outcome in
   `condition_value`. Map it and `Outcome::Unsupported` to today's
   stop at the FN-20 boundary. Add one small-budget unit test and one
   two-line regression proving the later code stays silent. No new syntax
   or diagnostic.
2. Extract frames and budget from `known_constants`. Move one typed
   consumer at a time behind the same entry point, comparing old and new
   results and locations in tests. Keep the original depth guard until
   frames are iterative.
3. Run typed comparison defaults and remove body matching (#4735).
   Extend FN-20 one missing operation family per change (#4273).
4. Add driver requests for closed initializers after typing. Compare
   values and dependencies with existing reads before switching a caller.
   Then enable completed generic instances and loop bodies for them.
   Move range classification, list extent and pass bindings together
   in a separate change (#2944).
5. Introduce suspended signature requests first for fixed list sizes.
   Run them alongside current reads in tests, keeping pending results
   out of published types until all identity consumers can switch.
   Test forward references, a cycle through a default and a rejected
   overload. Migrate remaining early consumers one family at a time,
   checking that each computes the same value at every use.
6. Switch identity and key consumers together (#4749). Check equal
   values share one instance and failures never produce keys. Delete
   the source execution and candidate guesses once their last users move.
   Recheck the timings and update the [rule tables](../rules.md) with
   each tested gain.
