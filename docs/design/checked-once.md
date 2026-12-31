# Checked once: core, and the source beside a rejection case

Design for #4678, for the architect's sign-off. No code follows before it. It extends steps 4 and 5 of #3221 (comment 180717) to a second user.

## What costs the time

Processor milliseconds for one analysis, optimisation level 1, on a busy server with 128 processors. The first two columns are one run each. The third is the mean of 6 cases, from a sample of 13 that a time limit cut short.

| Pass | Empty module, core supplied | `hgl check hgl` in hgl_core | One rejection case of `tests/conformance` |
|---|---:|---:|---:|
| tie search (GEN-6h) | 0 | 4,041 | 6,776 |
| `values::check`, core | 180 | 934 | 1,181 |
| `values::check`, other modules | 0 | 0 | 2,874 |
| `instance_checks::check` | 53 | 655 | 1,179 |
| `prepare_signatures` | 53 | 64 | 236 |
| all others | 31 | 101 | 373 |
| **Sum** | **317** | **5,795** | **12,619** |

- **Confirmed:** each case analyses the whole surviving program again. In hgl_core, core is an explicit source and not the supplied bundle, so `ResolvedCore` is `None` and every case searches all operators for ties.
- **The tie search can only warn, and a case is judged by its errors** (`Discovery::judge`, TST-13). Leaving it out of the cases gave 5,810 ms a case (11 cases).
- **The module a case changes is cheap.** Of 749 cases that restore an item, 732 are in `conformance.language.rejected`, which types in about 0.1 s. The rest is `conformance.runtime` (1.5 s), `conformance.language.accepted` (1.2 s) and core (1.2 s; more than the bundle, as its own tests and examples are read too).
- Two more cases restore a whole file (TST-18). They stay full analyses.

## The rule

A **base** is what a finished analysis made of each module: typed bodies, constants, defaults, headers, and what typing recorded in the tables of `Program`. An analysis takes module N from the base, whole, if all of these hold. Otherwise it types N as today.

1. N has the same files, omissions and selected owners, and the same module index, as in the base.
2. N imports no changed module, directly or through others.
3. No candidate of an operator declared outside the changed modules was added or removed, in any module, test or application. For supplied core this is `CoreTies::affected` being empty in every view.
4. No struct with a parent declared outside the changed modules was added or removed (`abstract_struct`, the gap named in 180717).
5. No bind, adaptor or application was added or removed.
6. Typing starts with no error outside the changed modules, N is not read early for `switch` labels (`label_candidates`), and no selection report is asked for.

Conditions 3 to 5 compare the two programs by owner ID, which an omission does not move. They do not judge the kind of the restored item. If one fails, the whole program is checked in full: no tracked lookups, no partial reuse. Of the 749 items, 2 are an `impl`; how many others fail a condition is not counted yet.

A changed module's declaration indices move, so a result that names one is not reused. In the conformance tree no typed body outside `language.rejected` names it, and 2 of 891 instances do. Freezing records this for each result.

**The two users**

- **Supplied core.** The base comes from the first analysis that meets the rule, one for each module index of core. That index moves when a user's module sorts before `core`. There is no separate analysis of core and no renumbering. What typing recorded is replayed in its order, so instance IDs and dumps stay the same.
- **Rejection cases.** The base is the surviving analysis, held by `RejectionChecks`. The changed module is the one that owns the item. Core as a source root needs nothing special.

Typed bodies and instances are `Send + Sync` today (checked by the compiler). Copying all bodies of the conformance tree takes 45 ms, and core's 4 ms, so the first version copies and changes no type.

## Steps, one pull request each

| Step | Change | One case after it | 751 cases | Empty module |
|---|---|---:|---:|---:|
| today | | 12.6 s | 9,500 s | 317 ms |
| 1 | A case reports errors only: no tie search | 5.8 s | 4,400 s | 317 ms |
| 2 | Typed bodies from the base | 2.0 s | 1,500 s | 140 ms |
| 3 | Instances, and their checks, from the base | 0.7 s | 550 s | 85 ms |
| 4 | Signatures and members, only if still worth it | 0.5 s | 370 s | 30 ms |

One case today and after step 1 is measured. Everything else is calculated: it assumes that the replaced pass costs nothing, so it is a lower bound. Step 1 depends on nothing else here. Stop after any step whose successor no longer pays.

**A single `hgl check` of a program without rejection cases gains nothing.** It analyses once, and a base stored on disk is outside #3221. The gain is for processes that analyse more than once: tests, rejection cases and replacements (RUN-2).

## Proof

- `shared_core_matches_fresh` gains: a candidate in a module, in a test only, in an application only, and one that is itself rejected; a restored candidate; a struct with a core parent; module paths on both sides of `core`; two orders of the same programs in one process.
- A new test checks each case with and without the base and compares the errors: a sample in the ordinary tests, all of core's conformance tree in the nightly ones.
- Counting tests, with no time limit: a second analysis types no body of core; a case types only its own module; an added candidate types everything.
- `scripts/compare-emit.sh` is byte-identical. `hgl test hgl tests/conformance --rejections-only` gives the same report, with its processor seconds before and after each step.

## For the architect

1. **Step 1 changes what `RejectionChecks::check` promises:** the errors of a case, not its warnings. A test in `hgl_analyser/src/tests.rs` compares both today and would compare errors. No command prints a case's warnings. Agreed?
2. **"Whole or not at all" goes from core to each module.** 180717 allowed it for core alone. Conditions 1 and 2 are what the wider use adds. Agreed?
