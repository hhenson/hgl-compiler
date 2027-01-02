# Rules and stages

Each rule of the pinned specification and core, the stage that implements
it, and whether that stage does so yet, by chapter, some with a file
for each rule: see [Chapters](#chapters). A rule shared between stages has
one entry for each. `crates/hgl_cli/tests/rule_table.rs` checks the chapters
against the pinned documents: every rule has an entry, no entry names an
unknown rule, and a `done` or `partial` entry's rule is cited in its stage's
code.

| State | Meaning |
| --- | --- |
| `done` | The stage implements its part of the rule and a test cites the rule |
| `partial` | The stage implements some of its part, and a test cites the rule; the entry says what is left |
| `planned` | The rule is expected to land in this stage; the entry moves if building the stage shows otherwise |
| `unscheduled` | No stage in the [planned order](architecture.md#planned-order) takes it yet |

`done` records what this compiler implements and tests. It is not a
conformance claim. A proposed rule is listed like an agreed one; the
specification says which is which.

The library rules belong to `hgl-project`. For LIB-6 the driver checks that
each selected `source` and `tests` root resolves to a directory within its
own manifest's tree. The driver implements the
[project root and compiler checks](architecture/cli.md#project-roots)
and [release selection for add and update](architecture/cli.md#fetching-libraries)
of LIB-12 and LIB-13. [Libraries that use libraries](architecture/cli.md#fetching-libraries)
(LIB-3, LIB-9, LIB-10), a missing or damaged locked tree (LIB-11),
[`hgl libraries`](architecture/cli.md#listing-libraries) (LIB-12), the
[libraries a `use` may name](architecture/cli.md#project-roots) (LIB-12) and the
module names of a library (LIB-16) are implemented. LIB-15 is partial: `hgl prepare`
writes [a provider's header](architecture/cli.md#preparing-providers)
(LIB-15e), and a build validates, compiles and links
[the provider](hgraph-target.md#providers) (LIB-15a, LIB-15b, LIB-15f,
LIB-15g), for native value functions, adaptors and types (NATIVE-6).
External packages (LIB-15c, #2355) and the digest in `hgl.lock` (LIB-15d, #2356) are left.

## What an entry holds

An entry holds its stage, its state and what is left. It does not say what
the rule means, nor retell how the rule was built: the code's documentation
and the tests hold that. Before a fact is cut from an entry, see that one of
them holds it. A fact that nothing holds stays, or becomes an issue.

A reading of the rule is an issue of the repository that owns the rule,
`hgl_spec` or `hgl_core`, one for each rule. While the issue is open, the
entry names it in a line of its own:

```text
- Reading: hgl_spec#N
```

No check measures an entry: a reviewer holds it to this rule.

## Stages

| Stage | Crates | Its part |
| --- | --- | --- |
| lexer | `hgl_source`, `hgl_lexer` | Source text to tokens and literal values |
| parser | `hgl_parser` | Tokens to a syntax tree |
| formatter | `hgl_format` | Syntax tree to source text |
| analyser | `hgl_program`, `hgl_analyser`, `hgl_value_rules` | Names, types, phases and constants: every source rejection the parser cannot make |
| optimiser | `hgl_lower::optimise` | Plans changes that preserve a program's result and evaluation order |
| lowering | `hgl_lower` | What follows from the language's rules alone, for every target: copies, instances, graph wiring and selection, node and type facts, and the forms it does not write |
| hgraph | `hgl_hgraph`, `runtime/hgraph` | The generated program and its runtime library. A rule here may need a change to the runtime library, not to generated code |
| hgl-rust | `hgl_rust`, `hgl_value_rules`, `runtime/rust` | Rust emission, shared value rules and the Rust engine |
| runner | `hgl_runner` | `hgl test`: selects cases, matches `# expect-error`, runs eval; the rejection cases of `check`, `doc`, `emit`, `build` and `run` |
| driver | `hgl_cli`, `hgl_driver`, `hgl_inputs`, `hgl_targets`, `hgl_hgraph_driver`, `hgl_rust_driver` | Source roots, target selection, entry and run configuration, and native build and execution |
| diagnostics | `hgl_diagnostics` | The diagnostic model every stage reports through |
| docs | none | Documentation extraction |

A `lowering` entry is for what `hgl_lower` decides for a rule, which every
target takes; an `hgraph` entry is for what the hgraph target writes and its
runtime library does, which another engine implements again. A rule with an
`hgraph` entry and no `lowering` entry is one for which `hgl_lower` decides
nothing of its own: another engine implements what the hgraph target does,
beside what the analyser records. A `lowering` entry names lowering's own
refusals where they are left. What a check has already rejected is no such form: lowering reports
it as `RULED_OUT`, with the rule and the code `compiler.fault`. A `partial` entry says what is left, or points to the other stage's
entry where that one does.
`rule_table.rs` counts a `done` or `partial` `hgraph` entry's rule as cited
where `hgl_hgraph` or the C++ of `runtime/hgraph` cites it. For `hgl-rust`
it checks the two crates and the Rust sources and tests in `runtime/rust`.
The control-flow chapter records the separate selection outputs for CTRL-4,
CTRL-13 and CTRL-14. `hgl_lower::reasons` lists lowering's refusals: selection,
composition loops and continuation copies (CTRL-5, CTRL-14), graph wiring
and runs. `hgl_hgraph::emit::reasons` lists the target's selection
capability refusal and refusals from its value writer and type forms.
The catalogues record the rule and tracking issue where they apply, and
`every_reason_names_its_issue_or_says_why_not` has lowering's say why one has none.
`catalogues_match_their_refusal_sites` checks the catalogues against the
source. `refusal_reasons_track_open_issues` takes current open issue numbers
in `HGL_OPEN_COMPILER_ISSUES` (space-separated).
Core cases skipped on that target are listed with their reasons in
`crates/hgl_hgraph/ci/unsupported_cases.toml`. The `hgl_build_tool check-core`
command checks each reported case against the parsed sources and the list
([architecture](architecture/hgraph.md)). Its `[differences]` are Core cases
whose expected trace Core has still to correct, by issue.

Not listed: `TEST-1` to `TEST-4` and `WRITE-1` to `WRITE-12` of the
specification. They say who owns what and how the documents are written;
no compiler stage implements them.

The Rust test host compares literal traces of scalars, nullable scalars,
fixed lists, tuples, structs and supported collections. It checks escaping
execution failures. See [Tests and eval](rules/tests-and-eval.md) for the
supported forms and [CRUN-2](rules/core/CRUN.md#crun-2) for simulation bounds.

The Rust target tests sharing of lifted scalar natives and the first call's
failure location in generated graphs (FN-3, FN-6, ERR-17). It also tests
the wiring depth and stack bounds, repeated forwarding of large lists
directly, by index or through a choice, failure order in copied
continuations and the condition reported by a failed lifted `expect` (FN-3, RUN-4, CTRL-5, FN-20). Generated scalar
nodes exercise ordered handlers, passive inputs, validity and whole
publication (TIME-3, TIME-4, TIME-7). Generated dictionary tests check that
a forwarded loss can cancel a temporary field without waking a reader (END-5, TIME-7).
The [experimental Rust engine](design/hgl-rust/DESIGN.md) also tests hand-wired
graphs. Its coverage here is partial. Sections 8, 10 and 13 record the run
bounds and lifecycle (TYPE-2, CRUN-1 to CRUN-3, CRUN-6), scalar and dictionary
entry references (TIME-10, FN-16, END-5, END-6), completed reference writes
at failed teardown across walks at one time (ERR-5, TIME-7, TIME-10, END-6) and nested member failures
(ERR-8). Hand-wired captures retain values and errors across failures and
test restart on input, including a passive argument (ERR-7, ERR-8).
It also tests tree and ordered reduction (RED-1 to RED-7) over
dictionary entries and list positions by hand. Full capture, references to
collections and reduction emission remain open.
Hand-wired graphs check failure order through references (TIME-2, ERR-17)
and loss of selections and members on whole dictionary invalidation
(END-4, END-11, MAP-7).
The hand-wired `Quote` and split-input stop tests check scalar validity before
the cycle across repeated walks (CTRL-2, CTRL-13, #3615). Composite deltas
on a change of endpoint remain open (4e).
Hand-wired count and duration windows support checked reads, withdrawals
and exit wakes in graphs and map members (TYPE-11, TYPE-16, TIME-7, TIME-9,
END-3 to END-6, END-9, ERR-14, CRUN-3). A new member samples an outer
window without an arrival or departure (CTRL-2). Generated nodes read
their own windows and test scalar arrivals and departures. Lifted list
readers wait for the minimum and scalar traces record arrivals only
(FN-11, FN-12, TST-16, #4524). Dictionary map members can maintain
their own windows or sample a shared window (MAP-2, END-9).
Section 14 covers the hand-wired real-time loop and socket inputs (CRUN-5, CSVC-1).

## Grammar

Productions carry no rule ID. `crates/hgl_parser/tests/grammar.rs` compares
the pinned chapters' productions with a fixture, so raising the pin
shows which ones moved. Pending syntax is listed by rule below and by
sample in the parser corpus test.

The `run_target` production covers the calls of `eval` and `run`. The
allowed targets are listed under [TST-5 and TST-17](rules/tests-and-eval.md)
for tests and [RUN-1](rules/program-execution.md) for applications.

| Productions | Stage | State |
| --- | --- | --- |
| Tokens: `source-text.md`, less `literal`, `NL` and `EOF` | lexer | done |
| `expect_error`, `gap`, `error_category`: a comment's form | runner | done |
| `dispatch_decl` in a module or test (GEN-39a) | parser | done |
| `mesh_decl` in a module or test (MESH-1) | parser | done |
| `as` at comparison precedence (EXPR-34, #3868) | parser | done |
| `key_argument`, `key_holder`, nested key types and dotted key parts (TYPE-25, #3884) | parser | done |
| `order_statement` in a `configuration_entry` (GEN-45, #4735) | parser | done |
| All others | parser | partial |

The parser reads `ordered: false` and `ordered: requires …` in a callable's configuration braces (GEN-45). The analyser restricts the entry to `compare_` candidates.

The parser reads `value_type` and its variants as `type`. Which types are
value types is the analyser's to check (TYPE-12, TYPE-14). Both tuple
productions accept type expansions, as do generic argument lists (GEN-10).
When both readings of `name<…>(…)` parse, the parser retains both trees
and the analyser selects one by name binding (GEN-14). The name inside an argument can decide whether
a later `>` compares the call result (GEN-14c, #5004). Overlapping
choices are subject to the local `generic.choice_limit` during lowering.

## Chapters

Each chapter below has a file, `rules/CHAPTER.md`. Where a chapter also has a
folder, `rules/CHAPTER/`, its file keeps the introduction and the folder holds
the rules: one file for each rule, such as
[`FN-7.md`](rules/functions-and-phases/FN-7.md), and in `rules/core/` one
for each family, such as [`NUM.md`](rules/core/NUM.md). A new rule of such a
chapter goes in the folder. The other chapters hold their rules themselves.

A rule is a `## RULE` heading, given once; under it, each stage's entry is a
line `stage: state`, then a line `- ...` for each part that is left. Two changes to one rule, made apart, then merge as long as they change
different lines.

The units and names chapter records nearest lexical binding and callable
shadowing (UNIT-10, UNIT-12), including switch bindings read by a later
anonymous capture (CTRL-6, FN-14). The control flow chapter covers
configured switch labels reached through module constants and field
defaults (CTRL-6, UNIT-13, TYPE-5).

- [Source text](rules/source-text.md)
- [Units and names](rules/units-and-names.md)
- [Types and values](rules/types-and-values.md)
- [Expressions and bindings](rules/expressions-and-bindings.md)
- [Functions and phases](rules/functions-and-phases.md)
- [Generics and operators](rules/generics-and-operators.md)
- [Temporal model](rules/temporal-model.md)
- [Control flow and sources](rules/control-flow-and-sources.md)
- [Native boundaries](rules/native-boundaries.md)
- [Errors and diagnostics](rules/errors-and-diagnostics.md)
- [Tests and eval](rules/tests-and-eval.md)
- [Program execution](rules/program-execution.md)
- [Services and adaptors](rules/services-and-adaptors.md)
- [Source documentation](rules/source-documentation.md)
- [Meshes](rules/meshes.md)
- [Core](rules/core.md)

## The hgraph target's emitter

What `hgl_hgraph` writes of value code, value functions and the tests of
them, and the rules it follows doing so. Core cases it skips are listed
in `crates/hgl_hgraph/ci/unsupported_cases.toml` ([architecture](architecture/hgraph.md)).

| What it writes | Rules |
| --- | --- |
| A `const fn`, an HGL candidate of an operator, and each instance of a generic one | FN-1, GEN-2, GEN-4 |
| A parameter, a `var` parameter, and a call that gives it a place; a copy where the copy rule says | FN-13, FN-15 |
| A module constant, one value wherever it is read | UNIT-13 |
| An enum and its members; `switch` on one | TYPE-7, CTRL-6 |
| The scalars, `tenor` among them, `T?` and `null`, tuples, lists and fixed lists, and their literals | TYPE-1, TYPE-2, TYPE-4, TYPE-10, TYPE-14, TYPE-17, LEX-11 |
| `let`, `var`, assignment, compound assignment, a place of a list or a tuple | EXPR-3 |
| `if` and `else`, as statements and values; blocks; `while`; `for` over a list; `return` | CTRL-5, CTRL-10, CTRL-12, FN-7 |
| A test against `null`, and what it proves | ERR-12 |
| A default, and a `T?` left out | UNIT-7, UNIT-8 |
| Arguments evaluated in the order written | EXPR-2, EXPR-13 |
| `ok`, `err`, `is_ok`, `is_err`, `.value`, `.error`, `error(...)`, `?` in a value function, including tag proofs where paths meet | ERR-2, ERR-3, ERR-4, ERR-5 |
| A failure with its code, reported at the statement of the test that ran | ERR-1, EXPR-3 |
| `assert`; `assert raises` with the full decoded code | TST-4, TST-10, TST-11, ERR-16 |
| A call of core's native candidates and functions, the library's | NATIVE-7, OPS-4 |
| A struct, a generic one and an abstract one, with `==` of each field; its construction by named fields, defaults and nulls, in the order written; its fields read and assigned; structs in lists, tuples, optionals, sets and dictionaries; a candidate of an operator over one | TYPE-3, TYPE-4, TYPE-5, OPS-2, GEN-4 |
| A set and a dictionary, in no order, equal whatever the order; their literals; a strict read that fails with `value.missing_key`, an assignment that adds a key, core's `get`; `for` over each | TYPE-14, EXPR-3, EXPR-9, ERR-6, CTRL-12, OPS-2 |
| The delta of a nullable, an `atomic<W?>`, a list, a set, a dictionary and a struct, built by its properties and read through them; a tuple's as a tuple | TYPE-16 |
| An enum's member made from its number or its name | TYPE-7 |
| `timezone` and `zoned_time`, and their literals; a zone's literal checked against the run provider's catalogue, and a `zoned_datetime`'s offset against its zone, or taken from it where none is written; a `T?` compared with a `T` | TYPE-2, LEX-12, TYPE-14, OPS-2 |
| A `var` place resolved after argument evaluation. Writeback keeps the list position and precedes the next operand | FN-15, EXPR-2 |
| A nullable fixed list passed to a nullable growing list parameter in value code | TYPE-10, GEN-5d |
| A node of scalars: its inputs' activity and validity, handlers in source order, `state` and `cache`, `start` and `stop` | FN-2, TIME-3, TIME-4, TIME-5, TIME-6 |
| A `const` parameter of any ordinary value, given to a node, a source, a lifted call or a branch; a nullable one tested against null and read narrowed in a hook | FN-1, ERR-12 |
| `return value`, `out = value`, `invalidate(out)`, `invalidate(out.bid)` in a handler | TIME-7, FN-7, END-4, END-11 |
| A payload read; `valid`, `modified`, `delta_value` plain and into a `result`, `last_modified` of an input | TIME-1, END-1, END-2, END-3, END-6, ERR-14 |
| `is_active`, `activate` and `passivate` of a direct input in a handler, `is_active` in `stop` too | TIME-9, END-5 |
| A temporal value of an enum: read, published, replayed, recorded, wired as a constant | TYPE-7, TYPE-16 |
| `inject clock`, `logger`, `global_state`, and a property of each | TIME-8, CAP-1, CAP-2, CAP-3 |
| A source, and its `state`, `cache`, `inject`, `start` and `stop` | SOURCE-1, SOURCE-2, SOURCE-3, SOURCE-4 |
| `inject scheduler` and `inject alarm` in a node; `schedule`, `un_schedule`, `reset`; what woke the node, which decides the handlers it runs; `scheduled()` and `modified([])` read as a `bool` | TIME-3, TIME-8, TIME-9, TIME-11, CAP-4, CAP-5 |
| A graph; a value where a connection is expected; a lifted call, an input that binds its default or null where it is not valid, a parameter left out bound as configuration, a sink | FN-2, FN-3, FN-6, FN-11 |
| A constant tuple with supported member forms, published whole at graph start | FN-3, TYPE-9, TIME-7 |
| `eval`, dense and timed traces, recordings compared by publication instant, a `let` of one, a trace given to a `const fn`; an eval of a value function | TST-4 to TST-8, TST-16 |
| `capture`, its `.value` and `.error`; an `error` and a `result` as temporal values and in a trace; `?` in a `when`; an error's `.message`, `.code` and `.context`, on a value and on a connection | ERR-2, ERR-4, ERR-5, ERR-7, ERR-8, FN-6, TST-5 |
| A connection of T where one of `T?` is taken | TYPE-14, FN-11 |
| A temporal candidate of an operator | GEN-4, OPS-9 |
| A run's configuration: an eval's entries in braces, and in an integration test the `run_config` it injects for the fields an eval leaves out; an application's `inject run_config`, which gives its run's bounds; a property of `run_config` | RUN-6, RUN-1, CRUN-2, CAP-7 |
| A window of a scalar, of a tick count or of a duration: a publication to one, the last of an evaluation's writes its one arrival, `all_valid`, its value read in a hook or given to a lifted helper where it is all valid, its delta and `removed_value` in the form their place takes, its trace, record and replay | TYPE-11, TYPE-16, END-3, END-5, END-9, ERR-8, ERR-14, FN-12, TIME-7, TST-16 |
| A temporal list, growing and fixed: published whole and by delta, read whole, `valid`, `all_valid` and `delta_value` of one; a child read, at a constant index and one that runs, plain and into a `result`, given to `valid` and the other operations, and wired; a trace cell of one, whole or a delta, an input of one replayed, and a whole cell compared with the value the result holds | TYPE-9, TYPE-10, TYPE-16, TIME-1, TIME-7, TIME-9, END-3, END-7, END-8, ERR-14, TST-5, TST-9 |
| A `ref` parameter and result: hgraph's `REF` input and output; a `ref` parameter required only by a header that asks `valid` of it (TIME-3, TIME-10); a whole `ref` parameter returned sampled, the empty reference where it holds none; an input that is no `ref` parameter designated whole, or a position of a fixed list by an index known when it runs, and followed through its re-binding with no handler run for it; `out =` and `invalidate(out)` of a `ref` result | FN-16, TIME-10, END-10 |
| A captured designation crosses a graph branch through aliases and unchanged returns, alongside the value port used for child projections | CTRL-2, CTRL-4, CTRL-5, CTRL-13, CTRL-14, EXPR-2, EXPR-7, FN-16, TIME-10, END-10 |
| A designation passed into `capture` crosses its boundary as `REF`, beside the value port where the call projects it; a graph that projects a parameter and gives it to a reference input takes its designation apart in a `*_refs_` form; a graph that may return a parameter gives its designation on through each return, guarded or early, a wiring-time choice, an alias or another call | ERR-7, CTRL-1, CTRL-5, CTRL-13, EXPR-7, FN-16, FN-20, TIME-3, TIME-10, END-4, END-10 |
| A dictionary's entry selected by a key in a graph, a connection or a value: a node whose `REF` result designates the entry, which its reader observes, and none while the dictionary holds none | EXPR-7, TIME-10, TIME-1 |
| A child of a growing list selected by a constant index below zero in a graph, or by an index whose value is no constant the emitter can read, a `const` parameter among them: a node whose `REF` result designates the child the index names, counted from the list's current end, which its reader observes as the list changes, and none while the list does not reach the position; a nonnegative constant is a direct child selection | EXPR-7, TIME-10, TIME-1 |
| `inject global_state` in a graph, and `get`, `has`, `put` on it where the graph is built, once each, in the order written | FN-9, CAP-6, CRUN-7 |
| An application: its statements setting the run's store before its run statement, in the order written; its run statement, `eval` in simulation and `run` in real time, with the entry's arguments held in the order written and the bounds of its `run_config`; its entry unit and executable | UNIT-14, RUN-1, RUN-3, RUN-6, EXPR-2 |
| `if` and `switch` over a connection in a graph: each branch a child graph of hgraph's `switch_`, taking what it reads whole; the ordinary values and store calls of every branch evaluated once, in wiring; its value, the `var` it assigns, or a `return` and what follows; no `else`, no `default` | CTRL-2, CTRL-3, CTRL-5, CTRL-6, CTRL-13, CTRL-14, CTRL-15, FN-9, ERR-5 |
| A `var` of a connection; an `if` over an ordinary value that gives a connection | CTRL-1, CTRL-13, CTRL-14 |
| The analyser expands graph statements over struct and atomic struct fields into blocks with one held receiver. Graph lowering describes unrolled `for` passes over positions of a fixed connection wired once, ordinary ranges and ordinary collections. Temporal returns in fixed positions and constant ranges select the rest of the passes and the graph tail as their continuation. A loop over changing members rejects in the analyser | CTRL-5, CTRL-7, CTRL-15, CTRL-17 |
| Core `map` wires its function once, before the run, with its store calls and other ordinary work, and starts each live dictionary or growing-list child from that wiring on entry. Removal stops the child. Results include local field and growing-list element projections and nullable widening. Fixed positions compose at wiring | FN-9, CTRL-7, MAP-7, MAP-10, CRUN-7, ERR-5, TYPE-14 |
| A temporal struct, tuple and atomic struct: a field and a position a child of its own, read, given to an endpoint operation and written in a `when` (`out.bid = value`), and its connection in a graph; a whole read, `all_valid` one level deep with an optional child aside, a publication whole and by a delta, `delta_value`, trace cells | TYPE-9, TYPE-15, TYPE-16, TIME-1, TIME-7, TIME-9, EXPR-7, TST-5 |
| An abstract struct held whole in HGraph's polymorphic bundle, including a dictionary entry or a field of an atomic struct, and an atomic connection widened to its parent | TYPE-3, TYPE-9 |
| A position of an atomic tuple or an ordinary index into an atomic list, including an input that may be omitted | TYPE-9, TYPE-14, EXPR-7 |
| An atomic struct's set, dictionary and growing-list fields given whole to lifted helpers, with source-located diagnostics for unsupported dictionary fields | TYPE-9, FN-6, TST-5 |
| A field of a struct or a constant position of a tuple of a `var` connection assigned in a graph: the `var` rebound to a structural port of its other children and the assigned one, an earlier `let` keeping what it took | EXPR-15, CTRL-14 |
| A temporal nullable scalar or enum: a published null, its delta, a test against null of an input, a trace cell; a nullable tuple of supported positions, published whole, by position or null, tested against null and compared whole in a graph by each position's selected `==` | TYPE-14, TYPE-15, TYPE-16, END-1, END-3, END-6, ERR-12, OPS-2 |
| A temporal set and dictionary: published whole and as a delta, read whole, `delta_value`, `all_valid` of a dictionary, an entry of a dictionary read in a hook and given to an endpoint operation, a guarded nested dictionary entry, or position of a list or tuple entry, read through its selected child, `invalidate(out)`, their trace cells whole and as deltas, and a dictionary's value that is an enum, a `result`, an `error`, a nullable of these or of a scalar, a struct, a list or an atomic as its own form; an element or a key that is an enum, a struct, a tuple or a growing list | TYPE-9, TYPE-14, TYPE-16, TIME-1, TIME-7, TIME-9, EXPR-7, END-3, END-4, TST-5, TST-9 |

The [chapter entries](#chapters) list remaining emitter work under its
rules. Some target reports are defensive checks on HIR the analyser
normally rejects. For example, the emitter can report a source with
no result, an unmapped argument or an unresolved expression. An
unsupported case blocks only the pieces that depend on it.

## Pinned changes still to implement

| Rule | Remaining work |
| --- | --- |
| GEN-43, GEN-46 | Reject program candidates for closed comparisons with `impl.closed` (#4735). |
| GEN-4d, GEN-49, GEN-50 | Candidate ownership across libraries and projects (#5082). |
| GEN-3c, GEN-13c, GEN-18, TYPE-10, TYPE-16e, RUN-6, UNIT-14, TST-7, ERR-18, ERR-19 | Tied offers, supplied functions, fixed list sizes, configuration injection and early eval inputs (#5075). |
| CTRL-7, CTRL-12, CTRL-15, CTRL-2 | Move dynamic child startup to core mapping. The dictionary conformance case stays passing. [#370](https://github.com/hhenson/hgl-compiler/issues/370) |
| IDX-4 | Bind `book[key]` to Core's dictionary `getitem_` candidate (#1283), once Core declares one. |
| FN-17, GEN-17, FN-8 | Parameter reflection and packs declared for a function, including `pack.name`. [#366](https://github.com/hhenson/hgl-compiler/issues/366) |
| FN-18 | Configuration with a pack declared for a function and compatibility with function types. [#366](https://github.com/hhenson/hgl-compiler/issues/366) |
| GEN-3, GEN-6, GEN-18 | Read law predicates and bare Boolean constraints. [#367](https://github.com/hhenson/hgl-compiler/issues/367) |
| LEX-29, EXPR-16, EXPR-17, FN-19, CTRL-16 | Ranges, loops that make lists and packs, and constant branches in unrolled passes. [#368](https://github.com/hhenson/hgl-compiler/issues/368) |
| MAP-1 to MAP-10, RED-1 to RED-7, SET-2 | Core mapping, reduction and key sets. [#367](https://github.com/hhenson/hgl-compiler/issues/367), [#369](https://github.com/hhenson/hgl-compiler/issues/369), [#370](https://github.com/hhenson/hgl-compiler/issues/370) |
| SET-3 | Make `difference` callable with the next core pin, and check which of two values of one key it holds. [#6066](https://github.com/hhenson/hgl-compiler/issues/6066) |
| LIFT-1 to LIFT-23, TADD-1 to TADD-3 | Cite each rule where it is implemented and tested, and set its state. [#1409](https://github.com/hhenson/hgl-compiler/issues/1409) |
| END-5 | Enforce the rule for changing input activity during stop. |
| END-3 to END-5, TIME-7 | Finish net changes. |
| CTRL-3, CTRL-13 | Verify and preserve validity when a branch with no publication is selected. |

## The hgraph target's runtime library

The runtime library `libhglrt` (`runtime/hgraph`) supplies the following
operations. See the [chapter entries](#chapters) for each rule's status
and [progress and acceptance](hgraph-target.md#progress-and-acceptance) for
the runtime case counts.

| What | Rules or core declarations | Header | Tests |
| --- | --- | --- | --- |
| A keyed map preserves each window's held samples and reports only arrivals in the dictionary delta, including when a child publishes again | TYPE-11, END-3, MAP-10 | `keyed.h`, `windows.h` | `mapped_window_tests.cpp`, `demo.mapped_windows.hgl` |
| A keyed child clearing its window discards the published history and pending exits while siblings still deliver their exits and arrivals | END-4, END-5, END-9, TYPE-11 | `keyed.h` | `demo.mapped_windows.hgl` |
| A set split by a map reads as the dictionary that has each member under its own key, whose entry ticks as the member enters | MAP-2, MAP-5, MAP-7, MAP-8 | `keyed.h` | `keyed_tests.cpp`, `demo.map_over_sets.hgl` |
| A map's key enters as its child starts and leaves as it stops, with a value only while the child has one, through nested maps, second maps, references and switches. A vacant list entry retains its positions | MAP-6, MAP-7, MAP-10, SET-1, END-4, TIME-3, TIME-7, TIME-9, TIME-10, CTRL-2 | `key_sets.h`, `key_ticks.h`, `key_forwards.h`, `keyed.h`, `map_entries.cpp`, `made.h` | `map_entries_tests.cpp`, `map_entries_run_tests.cpp`, `demo.key_wakes.hgl`, `demo.map_child_start.hgl`, `demo.map_child_routes.hgl`, `demo.map_child_clear.hgl`, `demo.map_child_clear_routes.hgl` |
| A dictionary's delta names as removed the keys that lost a value, whether or not the key stays, and none that had no value, also as a reader switches to another dictionary or an entry keeps only the size of a list. A copy of a map's result that changes its source keeps neither a value nor a key of the one before, nor a value in a position or a member of a set | TIME-7, END-5, MAP-8, MAP-10, SET-1, TIME-10, CTRL-2 | `keyed.h`, `map_entries.cpp`, `timing.cpp`, `key_sets.cpp` | `demo.map_child_changes.hgl`, `demo.map_switches.hgl`, `demo.sized_entries.hgl` |
| A live map key switching to a fresh window publishes its first arrival without the previous window's samples or exit | CTRL-2, TYPE-11, END-9, MAP-10 | `map_entries.cpp` | `demo.mapped_windows.hgl` |
| Invalidating a composite output or removing a list position discards descendant window samples and cancels their expiry | END-4, END-9, TYPE-11 | `endpoints.h`, `list_endpoints.h`, `windows.cpp` | `demo.window_invalidation.hgl` |
| An execution failure: hgraph's `ExecutionFailure` carrying the error, its code or none, and the place it was raised at; `?` raising a retained error with its provenance | ERR-1, ERR-4, ERR-5, ERR-8 | `failure.h` | `failure_tests.cpp` |
| Reads checked when they run: `value.unset_read`, or `err` of it where the place takes a result; an index outside an ordinary list, read or assigned, `value.index_out_of_range` | TIME-1, ERR-14, EXPR-3, EXPR-7 | `checked.h` | `checked_tests.cpp` |
| `add_`, `sub_`, `mul_`, `neg_`, `floordiv_`, `mod_` of `i64`, checked, with their zero policies | NUM-1, NUM-2, NUM-3, NUM-9, NUM-12 | `scalar.h` | `scalar_tests.cpp` |
| `add_`, `sub_`, `mul_`, `neg_` of `f64`; `div_` of two `f64` and of two `i64` under each zero policy | NUM-1, NUM-2, NUM-3, NUM-9, NUM-12 | `scalar.h` | `scalar_tests.cpp` |
| `sqrt` of `f64`, IEEE correctly rounded, preserving `-0.0` and `+inf` | NUM-14 | `scalar.h` | `scalar_tests.cpp` |
| `add_`, `sub_`, `mul_` of an `i64` and an `f64` with one rounding, as for mixed `div_`; `floordiv_`, `mod_` of an `i64` and an `f64`, and `floordiv_`, `mod_` of two `f64`, under each zero policy, special values included | NUM-1, NUM-2, NUM-3, NUM-9, NUM-12 | `scalar.h` | `scalar_tests.cpp` |
| `eq_`, `ne_` of `i64` and `i64`, `f64` and `f64`, `i64` and `f64`: exact, and within `abs` and `rel` | NUM-2, NUM-4, NUM-5 | `scalar.h` | `scalar_tests.cpp` |
| `eq_<T>`, `ne_<T>`; `lt_<T>`, `le_<T>`, `gt_<T>`, `ge_<T>`, `compare_<T>` of each ordered type; `lt_`, `le_`, `gt_`, `ge_`, `compare_` of an `i64` and an `f64`, exactly | OPS-2, OPS-3, NUM-2, NUM-6 | `scalar.h` | `scalar_tests.cpp`, `text_tests.cpp` |
| `and_`, `or_`, `not_`, `all_`, `any_` | OPS-5 | `scalar.h` | `scalar_tests.cpp` |
| A duration's `neg_`, `add_`, `sub_`, `mul_` by an `i64` or an `f64`, `div_` by a number or a duration under each zero policy it admits, and `floordiv_` of two: rounded to the microsecond, a tie to the even one, checked | OPS-1, OPS-10, NUM-12 | `temporal.h` | `temporal_tests.cpp` |
| An instant moved by a duration, and the duration between two: `datetime`, `civil_datetime`, a `date` as a `civil_datetime`, a `zoned_datetime` in its zone; `date + time`; two zoned datetimes equal by instant and zone, or as UTC; a zone's literals, the offset one leaves out and its warning | OPS-1, OPS-2, OPS-10, TYPE-2, LEX-12, ERR-10 | `temporal.h` | `temporal_tests.cpp` |
| `str` concatenation and repetition, a count below zero `numeric.out_of_range`; `bytes` concatenation | OPS-1 | `text.h` | `text_tests.cpp` |
| Every `convert` of the scalars: those that cannot fail, and those that can under `invalid`, with `rounding` and `nan`; `fn_int_in_bytes` and `fn_bytes_of_int` with `ByteOrder` for core's `convert` between `i64` and `bytes` | OPS-4, OPS-6, OPS-7, OPS-8 | `conversions.h` | `conversion_tests.cpp` |
| The text of an `i64`, an `f64`, a `bool`, a `str`, a `date`, a `time`, a `datetime` and a `duration` with a specifier and with none, by the table that `hgl_value_rules` reads too; `#` alone, more than 767 digits and `?` beside a width or a precision are not in it (`rules/core/FMT.md`, FMT-4) | FMT-4, FMT-5, OPS-6 | `formatting.h`, `conversions.h` | `formatting_tests.cpp` |
| A tenor, hgraph's `Tenor`: its arithmetic, count by count and checked; its order and `compare_`; its text; and the parts core's calendar candidates are written with, `business_days`, `moved`, `weekend`, `same_month` | TYPE-17, TEN-1 to TEN-6, TEN-8, TEN-9 | `tenors.h` | `tenor_tests.cpp` |
| `append`, `extend` | LIST-1, LIST-2, LIST-3 | `lists.h` | `capabilities_tests.cpp` |
| `fn_slice_str`, `fn_slice_bytes` and `fn_slice_walk` with `ClosedEnds`, for core's `slice`: what Python's slices take, any `i64` an end and any but 0 a step, a step of 0 `numeric.out_of_range` | EXPR-35, IDX-10 | `slices.h` | `slices_tests.cpp` |
| The difference of two sets, as values and as connections: an input that is not valid is an empty set, the first result published even if empty, and an unchanged one silent | SET-3, FN-3, TIME-7 | `key_sets.h`, `key_sets.cpp` | `set_difference_tests.cpp`; the constant's type and a captured call in `crates/hgl_hgraph/tests/emit/private_natives.rs` |
| `len` of a list, a set, a dictionary, a `str` and a `bytes`; `has` of a dictionary and of a set; `remove` of a dictionary key and of a set member | COLL-1, COLL-2, COLL-3, COLL-4, COLL-5 | `collection_operations.h` | `collection_operations_tests.cpp` (`COLL-1` to `COLL-4`); `COLL-5` lifting and connection rejection in `crates/hgl_cli/tests/hgraph/fixtures/outputs/audit.collection_operations.hgl` |
| A set and a dictionary, hash containers equal where their members are; a key told apart by `==` of its type, and its hash; a strict read, `value.missing_key`; the place an assignment adds a key at; core's `get`; the deltas of a set and a dictionary, and a list's delta's properties; what a struct names of its fields, a value of an abstract struct, and what a struct inherits from; an enum's member made from a value | TYPE-3, TYPE-7, TYPE-14, TYPE-16, EXPR-3, ERR-6, OPS-2 | `collections.h` | `collections_tests.cpp` |
| `compare_<S>` of two values typed as one abstract struct: `unordered` for different structs or generic arguments, otherwise field by field, each by the `compare_` that the program declares for its type or by core's, and a field whose type has neither by `==` | OPS-14, OPS-3, TYPE-3, TYPE-6 | `parent_order.h` | `collections_tests.cpp` |
| The operations on an endpoint of a scalar or a nullable scalar, input or result: `valid`, `modified`, `delta_value` plain and where a `result` is taken, `last_modified`, `invalidate` of the result, `is_active`, `activate`, `passivate`; `all_valid` and a form's own delta wait for their forms | TIME-9, END-1 to END-6, ERR-14 | `endpoints.h` | `endpoint_tests.cpp` |
| A temporal list, growing or fixed (including zero), published whole or as its delta, with `value.index_out_of_range` when a delta position fails publication; read whole, a gap of a growing list as TIME-1's table has it; `all_valid`; its delta reports composite positions that lost a value across the evaluation, and restoring an explicitly removed empty list stays quiet; a child of one, read, given to the operations on an endpoint, and wired, of a fixed list at a live index through a node of its own; each element through its own form, a tuple's among them | TYPE-9, TYPE-10, TYPE-16, TIME-1, TIME-7, TIME-9, TIME-10, END-3, END-5, END-6, END-7, END-8, ERR-14, EXPR-3, EXPR-7, TST-5 | `list_endpoints.h`, `list_endpoints.cpp`, `list_growth.h`, `timing.cpp` | `list_endpoints_tests.cpp`, `list_positions_tests.cpp`, `list_replay_tests.cpp` |
| `Logger` and `log_message`, `Clock` and its four properties | CAP-1, CAP-2, CAP-3 | `capabilities.h` | `capabilities_tests.cpp` |
| `Scheduler`: its three properties, `schedule` with a duration or a datetime under a tag or none, on the wall clock in real time and unchanged by it in simulation, `un_schedule`, `reset`; `Alarm` and its `schedule`; what may be asked of each | CAP-4, CAP-5, TIME-8 | `capabilities.h` | `scheduler_tests.cpp` |
| A buffer pool: buffers of one size, taken without waiting on any thread and closed into a `bytes` with no copy; what it keeps between its marks, and what goes back to the system above them; a pool that outlives its run; the pools of a run, its own and one for each constant | TIME-13, TYPE-24, core's CAP-9 | `buffer_pool.h`, `run_pools.h` | `buffer_pool_tests.cpp` |
| `get`, `has`, `put` of the global store, in a node and where a graph is built, of every ordinary value: a struct, a tuple, a fixed list, a set, a dictionary and a delta among them; a supported tuple or fixed list is stored as hgraph's native value | CAP-6, FN-9 | `capabilities.h` | `capabilities_tests.cpp`, `store_tests.cpp` |
| `RunConfig`, what `inject run_config` binds, and its three properties | CAP-7, RUN-6 | `capabilities.h` | `capabilities_tests.cpp` |
| A value wired as a constant connection | FN-3 | `sources.h` | `sources_tests.cpp` |
| Loss of a published empty list when it grows to vacant positions after a skipped evaluation or a same-cycle clear | TIME-3, TIME-7, END-7, ERR-8 | `list_endpoints.h`, `timing.cpp` | `timing_run_tests.cpp`, `review.write_after_invalidate.hgl` |
| The first failure reports its HGL operation, including through capture and a later raise | ERR-4, ERR-17 | `failure.cpp`, `capture.cpp`, `testing.cpp` | `capture_tests.cpp`, `audit.failure_places.hgl` |
| A capture starts with its parent, stops the failed part and restarts on input unless disabled. It exposes its value, and its error ticked with each failure and where it failed; a failure of `start` escaping it; a child's key-set projection forwarded by hgraph; a `result` published whole | ERR-2, ERR-4, ERR-7, ERR-8, SET-1 | `capture.h`, `capture.cpp`, `key_sets.h` | `capture_tests.cpp` |
| What a `ref` parameter designates: the reference its `REF` input holds, present from the start where it is given a connection, one made of separate connections included, or none, which an ordinary reader of the result it is published to observes; a position of a fixed list designated, the index checked, `value.index_out_of_range` outside it; a dictionary's entry selected by key, what its reader observes as the key and the membership change, including reuse of a watched slot; the child of a growing list an index names, one below zero counted from the end the list has; an endpoint operation on a child of a reference, which observes the reference; one net change of several designations, and the refresh as a failure leaves | FN-16, TIME-7, TIME-10, IDX-6, END-5, END-10, ERR-8, EXPR-3, EXPR-7 | `references.h` | `references_tests.cpp`; the index below zero in `hgl_cli`'s `tests/hgraph/list_indices.rs`, the child of a reference in its `demo.ref_children.hgl` |
| The services an adaptor of HGL serves, a `feed`, a `subscribe` and a `request`, with clients in the root graph and in children at any depth: ids, `keys` and `requests`, replies, time-outs, removal of a client, and what crosses a feedback, at core's times | SVC-9, CSVC-5 to CSVC-7, CSVC-14 to CSVC-17, CSVC-23 to CSVC-27, CSVC-29, CSVC-32, CSVC-35, CSVC-36 | `services.h` | `services_tests.cpp`, `services_streams_tests.cpp`, `services_integration_tests.cpp`, `demo.service_replies.hgl` (crossed client and request IDs) |
| A `publish`: a client's id and entry, joins, leaves and removals alone, an argument that changes its source, a key that comes or goes with no value, and the dictionary one smallest step later through a feedback, windows included, over the forms an argument has | SVC-50 to SVC-53, SVC-55, CSVC-5, CSVC-43 to CSVC-47, TYPE-11, END-5, SET-1 | `services.h`, `crossing.cpp`, `map_entries.cpp` | `publish_tests.cpp`, the `publish_crossing` tests, `services_integration_tests.cpp`, `demo.publishes.hgl`, `demo.publish_types.hgl`, `demo.publish_windows.hgl`, `demo.service_choice.hgl` |
| A native channel carrying a delta value in either direction, including the removal of a struct field | CSVC-9, CSVC-20, TYPE-16a, TYPE-16i | `channel_calls.h` | `demo.channels/shapes.hgl`, `shapes.cpp` |
| The arrivals of a native adaptor's channel as deltas of its result type: which join and which are arrivals of their own, and what `conflate` publishes of any, held against the offers published one by one | CSVC-2, CSVC-3, CSVC-11, CSVC-20, END-5, TYPE-16e, TYPE-16f | `arrivals.h`, `channels.h` | `arrivals_tests.cpp`, the `arrivals_merge` tests, `connector_tests.cpp`, `connector_dict_run_tests.cpp` |
| The channels an adaptor of HGL serves: what is sent, the three takes, a call in a child, the status, and an instance that nothing calls, at core's times | CSVC-1, CSVC-3, CSVC-4, CSVC-11 to CSVC-13, CSVC-19, CSVC-20, CSVC-33, CSVC-38, CSVC-39 | `service_channels.h` | the `service_channels` tests, `services_integration_tests.cpp`, `demo.channels.hgl` |
| The branch of no `else`, a connection that never ticks; the branch of no `default`, which fails with the selector's value; a child's result given a terminal of its own | CTRL-3, CTRL-6, CTRL-13, FN-9 | `control.h` | `control_tests.cpp` |
| Stopping a child on selector loss and sampling a newly selected result once, including through an outer selection or the same connection | CTRL-2, CTRL-13, CTRL-14, CTRL-15, EXPR-7, TIME-3, TIME-10, TYPE-11 | `control.h`, `control.cpp` | `control_tests.cpp`, `demo.branch_samples.hgl` |
| A nullable scalar's temporal form: its payload read checked, a published null; a nullable value held by hgraph as an atomic; `==` and `!=` of two connections of one nullable type compared whole, by a program's selected equality where one is given; a nullable struct or tuple with a null mark beside its own children | TYPE-14, TYPE-15, TYPE-16, TIME-1, TIME-7, OPS-2 | `nullables.h`, `structs.h` | `structs_nullable_tests.cpp` |
| A nullable set, dictionary or fixed or growing list: whole, by a delta, a null, repeated, and a delta after it; no value left by an invalidation; its null test; its port widened and refined | TYPE-9, TYPE-14, TYPE-15, TIME-7, TIME-9, ERR-12, ERR-15, END-4 | `structs.h`, `nullable_collections.h` | `nullable_collections_tests.cpp`, `demo.nullable_collections.hgl` |
| A struct's, a tuple's and an atomic struct's temporal forms: a child's view and connection, a whole read checked, `all_valid`, a publication whole and by a delta, the delta read, a field of an atomic struct, what a whole cell publishes and the text of a struct; one as a part of a list, and a list as a part of one, a list field carried whole across hgraph's value layer | TYPE-9, TYPE-16, TIME-1, TIME-7, TIME-9, EXPR-7, TST-9 | `structs.h` | `structs_tests.cpp` |
| A set's and a dictionary's temporal forms, hgraph's `TSS` and `TSD`: published whole and by a delta, an empty delta and a removal of what is not held no tick but where it makes one valid, two deltas in a cycle one change, a pair that cancels no tick where direct replay ticks an empty one, an invalidation emptying it; read whole checked; an entry of a dictionary an endpoint whether or not it is held; a nullable value's entry, a held null among them; an entry that is a struct, a tuple or a list published through its own form; whole trace cells published as their change; their names and text | TYPE-9, TYPE-14, TYPE-16, TIME-1, TIME-2, TIME-7, TIME-9, END-3, END-4, END-5, END-6, SET-1, ERR-14, TST-5, TST-9 | `keyed.h`, `key_sets.h` | the `keyed` tests |
| An enum as a value of the library and of the test host: its HGL name, its members' text, its schema with hgraph; core's `CmpResult`, `ZeroPolicy`, `Rounding`, `ByteOrder`, `InvalidPolicy`, `LogLevel`, `ClosedEnds` | TYPE-7, TST-4, TST-5, OPS-3 | `values.h`, `traces.h` | `traces_tests.cpp` |
| The timing of a source's `yield`, and its completion | SOURCE-2, SOURCE-3, SOURCE-4 | `sources.h` | `sources_tests.cpp`, `demo.yield_order.hgl` |
| Whether an input ticked in an evaluation, published or lost its value, by which a node with a timer tells its wakes apart; a capability lent to a source's body for one resumption | TIME-3, TIME-9, END-4, SOURCE-1, TIME-8 | `timing.h` | `timing_tests.cpp` |
| A source's body as a coroutine, `generator<T>`: run on to each `yield` as it is resumed, in loops and branches, giving what it yields; what it lets out thrown again where it was resumed; its frame and the locals in it destroyed wherever it stopped | SOURCE-1 | `generator.h` | `generator_tests.cpp` |
| Tests registered by name and run as named, from an entry unit that includes no hgraph or C++ standard library header; `assert`; `assert raises`; a test held to a time limit, failed once past it and its runs stopped | TST-2, TST-10, TST-11, TST-15, TST-17 | `host.h`, `testing.h` | `host_entry.cpp`, `host_tests.cpp`, `host_run_tests.cpp`, `testing_tests.cpp` |
| Two traces compared within `abs` and `rel`: each pair of numbers at any depth, with the first too far apart named, and a bad option refused for empty traces | TST-4, NUM-4, NUM-5 | `tolerance.h`, `any.h`, `traces.h` | `traces_tests.cpp` |
| Traces of scalars, nullables, tuples and lists, written dense and timed, each cell whole or a delta; their comparison with an eval's recording and the values its result held, and where two first differ; what one written out replays to an input and gives a `const fn`, a cell written whole published from what each position of a list or a tuple held, a list of lists among them | TST-4, TST-5, TST-6, TST-7, TST-9, TST-16, CEVAL-2, TYPE-16 | `traces.h`, `testing.h` | `traces_tests.cpp`, `testing_tests.cpp` |
| A dictionary of windows given to a `const fn` as a trace preserves arrivals and empty changes on expiry | TYPE-11, TYPE-16, TST-16, CEVAL-4 | `traces.h`, `testing.h` | `traces_window_tests.cpp`, `demo.window_trace.hgl` in `fixtures::windows` |
| A list, a fixed list or a tuple of windows keeps each arrival as its delta through its recording, its written traces and their replay; an empty one written whole, `[]`, `{:}` or `([], 3)`, removes what each position or key held, and a window written whole fails as an internal fault | TYPE-11, TYPE-16, TST-5, TST-9, TST-16, TIME-7, CEVAL-2, CEVAL-4 | `traces.h`, `testing.h` | `traces_window_tests.cpp`, `demo.window_trace.hgl` in `fixtures::windows` |
| A struct written whole in a trace keeps each window field's state from earlier cells, the struct nested in a struct, a list, a tuple or a dictionary among them: a whole `xs: []` after an arrival removes each position; a recursive nullable beside a window is no window | TYPE-6, TYPE-11, TYPE-16, TST-5, TST-9, TST-16, TIME-7 | `structs.h`, `traces.h` | `structs_window_tests.cpp`, `demo.struct_window_trace.hgl` in `fixtures::windows` |
| A run's bounds, the run in simulation and in real time, its store and its recording; an eval and its failure | CRUN-1, CRUN-2, CRUN-3, CRUN-7, CRUN-8, CEVAL-1, CEVAL-4, CEVAL-5, CEVAL-6, RUN-3 | `run.h`, `testing.h` | `testing_tests.cpp`, `sources_tests.cpp` |
| What each run of a test published and how it ended, recorded for the comparison of two targets (#3001), a run that failed with what it had published | TST-5, CEVAL-4, CEVAL-6 | `record.h`, `testing.h` | `record_tests.cpp`, `two_records_of_a_program_are_the_same_on_the_sdk` |
| A window of a tick count and of a duration, hgraph's `TSW` and `TSWDuration`: a publication to one; `all_valid`; its value read checked, where hgraph reads the values held below the minimum (`hgraph_window_read.cpp`, hgraph alone); its delta, absent at branch entry or an exit alone, in plain, result and nullable reads; `removed_value` where a `result` is taken; values leaving by age, and `last_modified` at an exit | CTRL-2, TYPE-11, END-3, END-9, ERR-14 | `windows.h` | `window_tests.cpp`, `hgraph_window_read.cpp` |
| Whether an input holds what a lifted call reads, as a node's `expect` line reads it: valid, all valid where a struct, a tuple, a fixed list or a window, and no child however deep valid and not all valid; a position of an unsized list that holds no value read as TIME-1's table has it, NaN for an `f64`, null for a `T?`, and a failed read, `value.unset_read`, for any other | FN-11, FN-12, FN-20, LIFT-11 | `admitted.h` | `hgl_cli`'s `hgraph/fixtures/calls_and_types/audit.expect_guards.hgl` |
| An application's run: its store set before its graph is built, its output as text; its host, from an entry unit that includes no hgraph header, writing what became of the run, and stopping a run in real time asked down standard input or by an interrupt, as at its end; a simulation asked to stop, and a second interrupt, ending at once | UNIT-14, RUN-1, RUN-3, RUN-4, CRUN-1, CRUN-2, CRUN-6, CRUN-7, CRUN-8 | `application.h`, `application_host.h` | `application_tests.cpp` |
