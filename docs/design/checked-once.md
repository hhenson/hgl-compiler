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

A **base** is what a finished analysis made of each module: typed bodies, constants, defaults, headers, and what typing recorded in the tables of `Program`. What typing reported for a module is part of it, and is replayed at that module's turn. An analysis takes module N from the base, whole, if all of these hold. A module that fails 1, or imports a changed one, is typed as today and the others may still be taken. A changed core, or a failure of 3 or 4, means a full check of the whole program: no tracked lookups.

1. N has the same files, omissions and selected owners, and the same module index, as in the base.
2. No changed module is core, and N imports none, directly or through others. Every module reads core through the prelude (UNIT-11), and the import graph holds written imports only, so a change in core is a change for all.
3. The changed modules leave what N can see as it was, by the test of each user below.
4. Typing starts with no error outside the changed modules, N is not read early for `switch` labels (`label_candidates`), and no selection report is asked for.

A changed module's declaration indices move, so a result that names one is not reused. In the conformance tree no typed body outside `language.rejected` names it, and 2 of 891 instances do. Freezing records this for each result.

**Supplied core.** Every other module is a changed one. The base comes from the first analysis that qualifies, one for each module index of core, which moves when a user's module sorts before `core`. There is no separate analysis of core and no renumbering.

- Two programs are never compared with each other: an `OwnerId` is a position in one store and means nothing in another. **Each program, the one that makes the base and the one that takes it, must by itself add nothing to core:** no candidate of a core operator in any module, test or application (`CoreTies::affected` is empty in every view), and no struct with a core parent (`abstract_struct`, the gap named in 180717). Core declares no service or adaptor, so a bind cannot reach it.

**Rejection cases.** The base is the surviving analysis, held by `RejectionChecks`. The changed module is the one that owns the item.

- Case and base share one unbound store, where restoring an item moves no `OwnerId`. Only here are IDs compared. The restored item must add no candidate of an operator declared outside its module, no struct with a parent outside it, and no bind, adaptor or application.
- A case that restores an item of core is checked in full. Core as a source root is otherwise a module like any other.
- Of the 749 items, 2 are an `impl`. How many others fail a condition is not counted yet.

## Instances

An instance's ID is its place in the table at the first request (`Program::enter_instance`), and a user's module that sorts before `core` can ask first. A list of the instances that core *entered* would therefore miss those it found already there. So:

- Typing records every **request** in order, hits too. Each instance records the requests made while its own body was read, since a hit does not show them, and what that reading wrote in the other tables. A reading that is taken back keeps its requests, as the table keeps its instances today.
- Replay asks the current table for each key in turn. A key that is there gives the current instance. For one that is not, its own requests are replayed first and then it is entered, in the order `make_instance` has today.
- The base holds no call root, location or report of the instance walk. The walk collects the calls of the current program, groups them and reports them as today (`group_roots`). It only finds more bodies already made.

Typed bodies and instances are `Send + Sync` today (checked by the compiler). Copying all bodies of the conformance tree takes 45 ms, and core's 4 ms, so the first version copies and changes no type.

## Steps, one pull request each

| Step | Change | One case after it | 751 cases | Empty module |
|---|---|---:|---:|---:|
| today | | 12.6 s | 9,500 s | 317 ms |
| 1 | The runner asks a case for its errors only: no tie search | 5.8 s | 4,400 s | 317 ms |
| 2 | Typed bodies from the base, with their requests replayed | 2.0 s | 1,500 s | 140 ms |
| 3 | Instances made by the instance pass from the base | 0.7 to 2.0 s | 550 to 1,500 s | 85 to 140 ms |
| 4 | Signatures and members, only if still worth it | 0.2 s less | 180 s less | 50 ms less |

One case today and after step 1 is measured. Everything else is calculated: it assumes that the replaced pass costs nothing, so it is a lower bound. Step 3 is a range because the pass both makes instances and walks the calls, and only the first is saved; its pull request starts by measuring the two apart. Step 1 depends on nothing else here. Stop after any step whose successor no longer pays.

**A single `hgl check` of a program without rejection cases gains nothing.** It analyses once, and a base stored on disk is outside #3221. The gain is for processes that analyse more than once: tests, rejection cases and replacements (RUN-2).

## Proof

- `shared_core_matches_fresh` has candidates in a test and in an application, a rejected one and a restored one today. But it compares in the tests' view through `analyse_with_selections`, which never takes the base. It gains a comparison through plain `analyse` in that view, which also asserts whether the base was used: a hit for the ordinary programs, a full check for those that extend core. New programs: an accepted candidate in a plain module, and an accepted struct with a core parent.
- **Instance order:** two programs with one module sorting before `core`, where only one of them asks for an instance that core asks for too. They run in both orders, each order in a process of its own, and dumps, diagnostics and IDs equal a fresh analysis.
- **Two stores:** programs whose structs with different core parents, and whose binds, have the same `OwnerId`. Each is compared with a fresh analysis.
- **A restored item of explicit core** that another module names without an import is checked in full.
- `RejectionChecks::check` keeps its promise, and `rejection_checks_restore_only_the_requested_item` stays as it is: all diagnostics of a fresh analysis, in order. The runner's new path is compared with the errors among those: a sample in the ordinary tests, all of core's conformance tree in the nightly ones.
- Counting tests, with no time limit: a second analysis types no body of core; a case types only its own module; an added candidate types everything.
- `scripts/compare-emit.sh` is byte-identical. `hgl test hgl tests/conformance --rejections-only` gives the same report, with its processor seconds before and after each step.

## For the architect

**"Whole or not at all" goes from core to each module.** 180717 allowed it for core alone. Conditions 1 and 2 are what the wider use adds. Agreed?

Step 1 needs no ruling: the public `RejectionChecks::check` still gives every diagnostic. The runner, which reads errors only, gets a path of its own.
