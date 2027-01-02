# Tests and eval

`tests-and-eval.md`

## TST-1

parser: partial

- An unnamed test context holds functions, structs, enums and named tests only
- A named test, including an integration test, admits private functions, constants, structs, enums, operators, dispatches, meshes, candidates and adaptors before its statements. Imports, native declarations (a native adaptor among them) and declarations after statements reject.

analyser: partial

- Dispatches bind in their named test. A named test adds its structs to its own dispatch tables. Its candidates count in all tests of the module (GEN-39d).
- Meshes bind in their named test (MESH-1).
- Unnamed test contexts share a scope across parts. Each named test binds its own private declarations. A type or operator it declares has identity `(module, test, name)`.
- In both contexts, an exported declaration reports `test.export` at `export` (SVC-2 item 7).
- A test-declared candidate is visible to every test of its module, including inside functions and operators the tests call. Those calls use ordinary selection (GEN-5, GEN-6). A module constant, an entry of it and a field of it keep the value of the production candidates in every test (#5575, `application_candidates`). So does a `switch` label that a module's function writes (#5758, `scalar_comparisons`). TST-26 has the defaults and the const expressions. What a test declares, a type of its own function among it, is worked out with the candidates of tests (#5825, `scalar_comparisons`). An application run uses production candidates. Another module's tests use the production candidates and their own module's test candidates.
- Production commands diagnose test bodies. The application and its artifacts use the production candidate view.
- Left: a size or a `switch` label that a program's `getitem_` gives, `TOP[0]` on a struct, is not worked out in any view, so a type with it fits no known size and a `case` with it reports `switch.label_constant` (#5758).
- Left: `<=>` of two scalars in the type of a test's own generic declaration, `Truth<((N <=> 3) == .less)>`, is settled without the candidates of tests.

## TST-2

analyser: done

- Production and other tests cannot name a named test’s private declarations. A test-local declaration cannot reuse a name visible to its test. FN-4 allows a pair of function roles within one test. Duplicate test names, declarations and roles reject.

hgraph: partial

- A plain build or run writes and compiles production units alone. A mixed
  build includes both a runnable application and tests. It writes test bodies,
  helpers and test-only instances to separate `test-mod-` objects. An
  application entry links reachable production units. A module's test entry
  links its own runnable dependency set. Test-local types and
  callables have distinct generated identities, a stateful helper's
  registered state among them. Generic instances retain the
  test candidates that answer their requirements (GEN-16). Calls within a test get separate instance identities so their candidate scope cannot change production.
- A mixed build's production and test objects share their module declaration
  header. Units that define test bodies include `hglrt/testing.h` for assertions
  and statement markers (TST-3). Test objects include their own applied generic
  leaf registrations when needed, including those reached through another
  module. The emitter has defensive reports for a missing test block and a
  return in a test.

## TST-3

parser: done

- A test's `bind` statements follow its declarations, each with a line break after it; one after another statement is read and reported (SVC-11).

analyser: partial

- A test's own statements declare no `state` or `cache`, inject nothing but an integration test's `run_config` (RUN-6), and have no hook, `yield` or `return` (`test.statement_phase`)
- Each leading helper is checked as a function of its declared role; an `eval` or `run` in its body is `run.position` at the word, as one in an anonymous function or a declaration expression is (RUN-3)
- Outside the call an `eval` or a `run` takes its statements are value code, with `assert` among them: a call of a node, a graph or a source is `call.role` (the code proposed), an operator selects among all its candidates and one that selects a temporal candidate is `call.role` too (GEN-5), a `const` parameter takes any value, and nothing is lifted; the call an `eval` or a `run` takes is read as composition is
- An eval of a target with a result is a trace of the result's type, bound with `let` and compared; a trace stored in a field, collection (including comprehension entries), tuple or `any`, or given to a temporal function, reports `trace.escape`; a `const fn`, including a selected value candidate, takes the list of publications (TST-16)
- A `var` declared with an `eval` or `run` trace reports `trace.variable` at its name.
- An `assert` outside a test's own statements is `assert.position`, the code proposed, at the word: in a function, a helper or an anonymous function of a test among them, in a declaration's expression, in an `instantiate` item, and in an application. What it holds is not read. A block in an option of a test's `bind` is among the test's own statements, and an `assert` there is typed as any is (SVC-11 item 2)
- Assigning a trace to an existing variable or place reports `trace.escape`. Storage checks follow block tails and conditional arms through an explicit or inferred `any`, including optional traces and checked reads after an omitted `else` (CTRL-10, TYPE-8, ERR-12).

hgl-rust: partial

- Executes statements in order through the first failure. This includes ordinary assertions, `let`, `var`, assignments, expression statements, `if`, `for`, `while` and `switch`, with assertions and evals inside them (#4682).
- A `let` of an `eval`, or of another such `let`, keeps what the run recorded (TST-16).
- Left: a `let` of a trace that is written out or chosen by an `if` or a `switch`, or of a `run` in real time; a `bind`; and locals of a type with no ordinary form there: an `any`, a `result`, an `atomic`, an abstract or a recursive struct, and what holds one.

## TST-4

analyser: done

- An `assert` takes a `bool` (`type.mismatch`) that is no connection (`connection.as_constant`)
- `==` and `!=` with a trace are the harness's own comparison, a `bool`, selected through no operator. The other side is a trace of the same cells.
- An option name other than `abs` or `rel` reports `argument.unknown` before candidate selection. Repeating either recognized option reports `argument.duplicate` at the repeated name (EXPR-10). The harness recognizes traces returned from blocks and conditionals (CTRL-10) and reads the operands and option values in written order. The typed comparison keeps its options in that order, each an `f64` (`type.mismatch`). Tests: `evals`.

lowering: done

- The test plan gives each boolean assertion its condition as `code::Value`. A direct comparison of trace sides keeps both sides in evaluation order and the choice of equality or inequality. Its `abs` and `rel` are `code::Value`s, evaluated between the two sides (EXPR-13). One that is a value, under a `let` or in a condition, has the same parts beside its typed form (`ResultOp::Compared`, #5942).

hgraph: partial

- Writes wiring-time assertions and intrinsic trace comparisons, reporting the first
  differing presence, value or position. Two recordings compare their published
  deltas at the recorded instants, even when their runs start at different times
  or they hold different types (TYPE-16, TST-16).
- Either operand can select a recording with an `if`, including in a block or through a binding (CTRL-10, #4763). The selected recording keeps its held values and published deltas for comparisons and first-mismatch reports. Tests: `demo.trace_choices`, `demo.delta_results`.
- Compares each number of the data within `abs` and `rel`, at any depth, for written traces and for two recordings (NUM-4, NUM-5). Keys, set members, positions, sizes, times and presence are exact. The options are evaluated between the operands and checked when the traces are compared, empty ones too. A mismatch of two numbers gives both and the tolerance. Tests: `demo.trace_tolerance`, `demo.tolerance_order`, `traces_tests.cpp`.
- Left: optional traces with different storage types and conditionals mixing recordings with written traces that require different storage types.

runner: planned

- Harness comparison and the mismatch report

hgl-rust: partial

- Compares an eval with a literal trace by exact time, presence and data for numbers, Booleans, text, `CmpResult` members and unzoned temporal scalars, reporting the first difference. A set or a dictionary of scalars is compared too, without an order (#4599), and a dictionary of structs, tuples or fixed lists by the parts of its entries (#4608). See TST-5 for nullable and composite results.
- Compares two recordings with results of one type by their instants and changes, each an `eval` or a `let` of one (TST-16). No result is a window of `CmpResult`, which is not written (TYPE-11). Cells to the left of a run are worked out before it and those to its right after it (EXPR-2).
- Compares each number of the data within `abs` and `rel` (NUM-4), as the hgraph target does, with the same message. The parts of an `atomic` value are compared so too, a set's members and a dictionary's keys exactly. So are the numbers of a nullable list, dictionary or struct, and a null is met by a null alone (#5215). The left trace, the options and the right trace are evaluated in this order (EXPR-13). The options are checked next, before the times of a written trace (TST-7). An option can hold statements of the test (TST-3). Tests: `traces_compare_within_a_tolerance`, `two_evals_are_compared`, `options_are_evaluated_between_the_traces` (it runs `demo.tolerance_order`), `two_recordings_compare_by_their_instants`, `two_evals_are_compared_after_their_options`, `a_kept_trace_is_compared_after_the_options`, `a_trace_tolerance_is_given_to_the_host`, `a_value_is_near_by_its_numbers`, `the_numbers_are_named_before_a_removed_key`.
- What a collection holds is kept for the whole cells of a written trace alone, with a tolerance too, where their times are written out. Test: `a_tolerance_keeps_no_more_than_the_cells_read`.
- A comparison is a value under a `let`, in `&&` and `||`, in an `if` and in its branches (CTRL-10), and in a cell of an expectation (TST-5). One of recordings can also be a cell of an input, an ordinary argument or a bound of a run (RUN-6). Tests: `a_comparison_of_traces_is_a_value`, `a_comparison_is_a_cell_of_an_expectation`, `a_comparison_is_given_to_a_run`.
- A failed comparison and a record write a `date`, a `time` and a `datetime` as its literal at any depth (LEX-11, LEX-12), and a set and a dictionary in the order of that text. Tested in `temporal_records.hgl`.
- A failed comparison names the updated and the removed positions of a list's delta in the order of their numbers, in the record and in the trace written out. Tests: `listed::tests::a_written_change_names_its_positions_in_order`, `listed::tests::a_shrink_names_the_tail_that_it_drops`.
- Left: a trace that is chosen by a branch (#5388), an `eval`, an `assert` or another statement of the test in what another run is given (#5999), and two recordings with results of different types.

## TST-5

parser: done

- `eval_expression`: `eval`, a configuration in braces where one is written, and a call of a name (`run_target`); no call after the word is `syntax.expected_token`

analyser: partial

- Signal traces reject untyped cells. A dependent pack takes tick types from named and positional callback inputs (FN-8) and recognizes omitted nulls (UNIT-8). Tested in `declaration_calls`.
- An eval can target a module function, a helper of its test, a service, a dispatch or a mesh in scope. It selects the temporal definition where both roles exist. An operator or struct gives `eval.target`.
- A channel call is restricted to an adaptor's own body (SVC-13), so a test's eval rejects it with the local `channel.call` diagnostic.
- The call's arguments are bound as any call's are, its generic arguments among them: a `const` parameter takes configuration and every other a trace
- Each positional or named pack capture takes its own trace (FN-8). A heterogeneous pack infers the types it replays from those traces or takes its written types.
- Each cell expected to be `any` is boxed independently (TYPE-8). A bound trace of `T` can replay at an input of `T?` (TYPE-14), one of an `atomic<T>` that is kept, as of a list, at neither. An `atomic<i64>` is `i64` (TYPE-9).
- A constructor with written type arguments and a local in a block cell hold ordinary values even when their types contain `atomic` (TYPE-9, #4139).
- Cells and timed keys must be available before replay starts. A connection in either reports `connection.as_constant`.
- A parameter whose type is a reflected pack member takes a trace of that member's publication type, determined once the callback supplies the pack (GEN-17).
- A cell is written as a `return` is: a T whole or a `delta<T>`, each by its type, for a list, a set, a dictionary, a struct and a tuple; a tuple that is a T is the whole tuple, a null position a published null, and one that is no T, `(null, 3)` of a `tuple<i64, i64>`, its delta, a tuple of its positions; a window's cell is the V that arrived, its delta (TYPE-16), a generic target's window once its arguments are known
- A `signal`, a pack's entry and a generic argument that is one among them, takes a trace written out where it is given, of the literal `true` and `_`; any other cell and a bound trace are `type.mismatch`. It is replayed as a `bool` (#1286)
- A `null` that leaves nothing out is no trace (`type.mismatch`, TYPE-14); one that leaves its input out is UNIT-8's (#1295)
- A generic target's parameters are found from the cells, or from a trace an eval gave; a tuple that names one, `tuple<T, T>`, has its cells read as any tuple's once they are found
- A trace is an argument of the eval's call and of no call inside it, which takes a value there (`type.mismatch`)
- Its configuration, `eval{length: 4s} target(...)`, is read before the call, each entry a field of core's `RunConfig` (RUN-6)
- A typed struct cell, a growing-list cell or a dictionary cell written as pairs
  can supply generic arguments of the target: the declared dictionary gives the
  cell its shape, and its entries say what the member type is (#838).
- Rejects whole expected cells of types containing a plain abstract struct, including in block tails and conditional arms (CTRL-10). Those expectations can use a delta, `_`, or `null` where the type admits it (TIME-9a, #3868).

lowering: partial

- A direct service target uses temporal call wiring, which resolves its instance (SVC-3, SVC-3a, #3919).
- An eval's result is compared read whole after each publication where its delta is no T and it is no window (`hgl_lower::runs::Record::whole`).
- The choice of implementation for a direct dispatch is pending (#3846).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Runs a direct `feed`, `subscribe`, `publish`, or `request` against the bound service instance. A `publish` runs the sink without recording a result (TST-8). A direct `request` records the complete response and uses its declared timeout when omitted (SVC-7, #3919).
- Running a direct dispatch is pending (#3848). HGraph declines mesh asks with `target.unsupported` (MESH-1, #3898).
- Runs resolved value and temporal functions with replayed literal or recorded traces
  and ordinary configuration. Applies ordinary value helper lifting and expands
  supported packed inputs.
- An eval can replay a recording selected by an `if` and bound to a local
  (CTRL-10, CEVAL-2, #4763). Tests: `demo.delta_results`.
- Missing native replay or recording support is reported under CEVAL-1. The
  test with the unsupported input is omitted (TST-14).
- A dictionary, a list, a fixed list or a tuple that holds a window names its
  HGL delta, the window's arrival, in its eval, written traces and cells. A
  written delta replays as it is; an empty one written whole, `[]`, `{:}` or
  `([], 3)`, replays as what removes each position or key it held (TST-9,
  TIME-7, TYPE-11, TYPE-16, #2072).
- A struct written whole keeps what each window field held from the cells
  before it, in a list, a tuple, a struct and a mapped list too. A whole
  `xs: []` after an arrival removes the position (TST-9, TIME-7, #2139).
- A trace of a list or a dictionary that holds an atomic, recorded, written out or
  replayed, and an application's output of one (CRUN-8), has the whole value as
  the atomic's delta (TYPE-16, #1429).
- A written dense or timed expectation for a function returning a dictionary,
  list or set delta holds the delta itself in each publication cell (TYPE-16,
  #4386). A dense `_` remains a gap.
- For a result of type `delta<V?>` or `delta<atomic<S?>>`, an expected
  `null` cell holds a published delta with an empty payload. A dense `_`
  matches silence. Payload cells that require conversion to the result
  delta remain unsupported (TST-6, TYPE-16, #4442).

hgl-rust: partial

- A nullable scalar cell publishes or expects a value or null. A fixed list, tuple or concrete struct of supported scalars compares a literal whole with the held value and a literal delta with the exact change (#4692).
- A null property in a struct delta omits that update. An expectation with an explicitly empty nested delta is declined because leaf updates cannot distinguish it from an omitted child.
- A cell, or a member, a key, a value or a field of one, can be any ordinary value of its type: a local, a constant or a call. It is worked out once, in the order written. That of an input is worked out as the run is wired, after its bounds are checked, and its failure is the run's (RUN-4). A whole set, dictionary, list, struct or tuple can be such a value.
- A cell of a growing list of scalars, whole or a change with what it removes and its size
  (#5192), and one of a nullable struct, set, dictionary or growing list of scalars, a null among
  them (#5215), is published and expected.
- A change takes parts of a struct, a tuple or a fixed list away by their written names or positions, in the same cycle as what it gives (TYPE-16i, #5307). An expectation with a loss inside a part that has parts itself is declined.
- Left: a change (`delta<T>`) that is not written out, nullable parts, the nullable of a tuple or a
  fixed list, and a cell of a nullable composite that is worked out as a nullable.

## TST-6

hgraph: done

- Maps dense entries to run-relative microsteps and ignores silent cells as scheduled
  events. Renders dense recorded comparisons with their gaps.

runner: planned

- Dense traces: positions, `_` placeholders, a result ending at its last publication

hgl-rust: partial

- Compares dense publications by microsecond offset, skipping placeholders including trailing ones. A recording that a `let` keeps is compared with cells in the same way.

## TST-7

analyser: done

- A timed trace uses either durations or datetimes. Constant keys must strictly increase in inputs and expectations (`trace.key_order`). The analyser compares datetimes by UTC instant and evaluates generic value calls and chains of additions.
- A timed trace has no `_` (`trace.placeholder`). An eval's traces and its expectation share dense or timed notation (`trace.style`). Separate timed traces can use absolute or relative keys. Two independent evals can use different notation.

runner: planned

- Sparse expectations match the actual ticks and times

hgraph: done

- An input before the resolved start fails construction with `trace.before_start` (ERR-19).
- Emits timed replay from duration offsets or absolute times and compares a timed
  expectation at its recorded timestamps.
- The C++ harness checks the order of absolute datetime keys in both input
  traces and expectations.

hgl-rust: partial

- Reads literal duration and datetime keys relative to the simulation start. Expectations can compare keys before the start. Earlier replay inputs raise `trace.before_start` during construction (CEVAL-2, ERR-19).
- A key can be any `duration` or `datetime` of the test. Its offset from the start, and whether the keys rise, are found as the test runs. Keys that do not rise fail with no code, as on hgraph.

## TST-8

analyser: done

- An eval of a target with no result stands as a statement; bound or compared it is `eval.no_result`

lowering: done

- An eval's call is a held call of a temporal target or a value function lifted, with what it records or nothing for a target with no result (`hgl_lower::runs::RunPlan`).

runner: planned

- Eval builds core replay, the target and core record; fresh state for each invocation

hgl-rust: partial

- Records each eval separately. The result wires of a fixed composite feed one recorder (#4692). See TST-5 for the remaining forms.

## TST-9

hgraph: partial

- Replays scalar false, zero and empty values as present and dispatches whole and delta
  cells through their publication forms. An empty cell for a zero-size fixed
  list publishes to a native fixed `TSL` (TYPE-10, TIME-7).
- Reports trace literals or comparisons that reach emission without a harness
  context.
- Left: Replay for temporal forms without a C++ representation (TYPE-9).

runner: planned

- Arguments and profile admission validated before the graph starts

## TST-10

analyser: done

- `assert raises` takes one string literal whose value is an accepted code of the test's module (`test.raises_code`, ERR-16). A block yielding a string is no literal. Accepted codes include an execution code of the catalogue, `value.index_out_of_range` among them, a code of its `errors` block, or one of a module it imports

lowering: done

- The test plan keeps the expected code and the block's statement order, including each copy of a field loop (CTRL-12).

hgraph: done

- Emits an assertion and its `raises` block. The whole code must match, including any U+0000 (ERR-16).
  Assertion messages show a zero byte as `\u{0}` so the rest of the code stays visible. A matching escaping failure passes after
  successful teardown; a node whose `stop` fails after it fails the test, and is named. Assertion statements outside the harness have defensive reports.

runner: planned

- The block runs once; a matching escaping error passes after cleanup

hgl-rust: partial

- Runs a block once and accepts only a matching execution code after successful cleanup. A fault inside an ordinary statement or assertion of the block can match.
- A `stop` that fails where nothing failed before is the run's own failure and can match, as on hgraph (CRUN-6, CEVAL-6, #5224). One that fails after another failure, of a `stop` too, fails the test.
- Left: the statements and types that TST-3 names.

## TST-11

hgraph: done

- The runtime keeps nested assertion failures and cleanup-only failures distinct from an
  escaping execution failure.

runner: planned

- What cannot satisfy `raises`

hgl-rust: partial

- Rejects nested assertion failures, panics and failed cleanup as matches, also inside the ordinary statements of the block (#4682).
- Left: the statements and types that TST-3 names.

## TST-12

runner: done

- `# expect-error` annotations read from line comments; one before a declaration's documentation comment applies to the declaration's first line when only spaces, tabs or comments precede the comment on its line (hgl_spec#350, hgl_spec#445); the owner of each case, including lines between a cut-short final item and the end of the file, and a whole file whose `module` or `application` line is annotated (hgl_spec#446)
- With the category `constraint`, the code may be any accepted code of the module (ERR-16, FN-20); one that is neither that nor catalogued is invalid metadata, found once the surviving source is analysed

diagnostics: done

- The catalogue's source categories and codes, which an annotation may name

## TST-13

parser: done

- An error at the end of the file points at the end of the file
- The unexpected token immediately after an unfinished item and its skipped tail are kept inside the item (#2395). This includes private declarations in named tests, so a bad candidate result type reports only the syntax error (TST-1, ERR-9, #4196).

runner: done

- Rejection owners excluded (including whole-file owners), by `test` and by `check`, `doc`, `emit`, `build` and `run`, which report a met annotation's error as expected (TST-14, #1940); each case checked beside the whole surviving source, its tests and documentation examples among it, by every command; diagnostics and annotations matched one to one; an error inside a text block or block/documentation comment (including EOF inside an unclosed one) matches at the line it begins on, and an error in a declaration's documentation comment matches at the declaration's line where TST-12 redirects annotations there (hgl_spec#445); duplicate-file diagnostics for a file owner report once in the owner's file (hgl_spec#446)
- A case leaves unread the surviving bodies that its item neither reaches nor changes; its errors are those of the whole check (#5260)

## TST-14

runner: done

- Invalid metadata and surviving-source errors stop the run, and nothing is then executed, and are errors of `check` and `build` (#1940); selectors; counts of rejection cases and of tests passed, failed and not run
- The given source roots determine which modules' named tests and documentation examples are checked and run.
- Declaration-owned rejection cases run with every test-kind or name selector, within the selected paths (#2395). Both target drivers apply the selection before judging owners (#4898).

hgraph: partial

- The target excludes a case whose reachable code cannot be emitted and retains
  independent supported cases, with the first source-located reason.
- The Core suite checker tracks unsupported C++ cases.

## TST-15

runner: done

- The runner reports each case’s identity, kind and outcome in text and optionally in JSON (`--results-json FILE`).
  It publishes the completed report at a new path. Core suite and documentation
  checks compare the reported locations and names with the selected source
  cases, so a result under another name is none of the case at its place.
- A test is run by the executor the run is given, and is not run with none
- The driver preserves complete case outcomes from an interrupted host and
  explains each failure or skipped case in a mixed report.

hgraph: done

- Registers executable cases by module and name and reports their execution status to
  the runner. Partial native builds track registered identities separately from
  the complete case list (#3790).

## TST-16

analyser: done

- A trace given to a `const fn`, an eval or a `let` bound to one, is a `list<tuple<datetime, delta<T>>>` there: it is held to the parameter's type and says what a generic parameter is; an `atomic<W?>` trace holds `delta<atomic<W?>>` and a window's holds its arrivals (`delta<atomic<V>>` for nullable V)
- A trace that an argument selects through blocks or conditionals of type `any` becomes its publication list before boxing (CTRL-10, TYPE-8). A checked read still fails on a missing arm (ERR-12).
- A sequence written as a `const fn`'s argument is the list it is written as
- A trace nested in a value such as `[seen]` reports `trace.escape` at the entry (TST-3).

hgraph: partial

- Two recordings keep their publication times in a comparison (TST-4).
- Exposes a recorded trace to a value helper as a list of timestamp and delta pairs.
  An inferred optional recording keeps the run's result type through aliases,
  including atomic and delta results, and is checked for presence before
  extracting its publications (CTRL-10, TYPE-9, TYPE-16, ERR-12).
  A choice of optional recordings uses their emitted recording types.
  A window and a scalar can share storage when the window records arrivals
  of that scalar type (TYPE-11). A list and its delta require different storage.
  A dictionary of windows passes the arrival for each updated key and an empty
  dictionary delta when a child only expires (TYPE-11, TYPE-16, CEVAL-4).
  Lists, fixed lists and tuples of windows pass each position's arrival
  (#2072).
  A struct written whole passes each window field's change from what the
  field held (#2139).
- Left: A trace whose form has no value representation, or an unsupported trace read in
  ordinary code, is reported (TYPE-16, TST-9).

runner: planned

- The recorded trace as that value

hgl-rust: partial

- Records a nullable scalar publication even when null. Records a fixed composite’s changes together, with the held value when all leaves are valid (#4692).
- A count or duration window replays and records arrivals that are scalars (#4524), members of an
  enum but `CmpResult` (TYPE-11), or the nullable of one, a null among them (#5316). A departure alone gives no trace cell.
  Left: arrivals that are collections or composites, and a trace of what holds a window.
- A recording that a `let` keeps is compared with cells or another recording, replayed in
  another `eval` at its instants, also as a nullable (TYPE-14), or given to a `const fn`.
- Left: a kept recording of a type that is no scalar, an enum, a nullable of one or a
  window of any of these is only compared. A window of `CmpResult` is not written
  at all (TYPE-11), so no recording has one. One of a nullable is given to no
  `const fn` (#5467); and an `eval` written as an argument.

## TST-17

parser: done

- `integration_test name { ... }` is a `TestDecl`; `run`, a reserved word, begins a `RunExpr` wherever an operand is due
- `@timeout(5s)` on the line before an integration test is a `TimeoutAnnotation`: its argument is a duration, and it stands before nothing else

analyser: partial

- An integration test is a test, marked as one, with the limit `@timeout(...)` gives it
- Its `run call` admits the same targets as an eval, including a mesh. It runs in real time; in a test that is none it is `run.position`
- It may inject `run_config` before its other statements, and read it in its value code (RUN-6)
- See TST-5 for the pending target forms.

hgraph: partial

- Emits integration test runs in both modes and passes inherited run configuration and
  timeouts to the host.
- Maps integration test statements to their HGL lines in debugger builds.
- See TST-5 for the pending target forms.

runner: done

- A test with a run that fails admission (RUN-2) is not run, and is given the report.
- An integration test and its rejection case are selected only when asked for. `--integration` adds integration cases, `--test` names one, and `--integration-only` selects integration tests and their cases alongside declaration-owned cases.
- A host-clock timeout stops and fails that test alone. For hgraph, the host times the body and reports the last statement entered before the deadline, when available. If the host outlasts the driver's backstop, the driver reaps it without waiting for helpers to close stderr. On an interrupt, the hgraph driver stops and reaps all running test executables before releasing the workspace.
- Debugger launches use the same selectors. Their integration tests can pause at a breakpoint without a host-clock limit.

## TST-18

analyser: done

- Checks an owner's file alongside the surviving source: its own declarations and `run` count are read, and the surviving modules and their importers stay as they are.

runner: done

- An annotation on a file's `module` line makes that file the owner of one rejection case, left out of the surviving source and checked alongside it. Every annotation and every lexical or syntax error in the file belongs to that case; its named tests are no executable cases.

## TST-19

runner: done

- An annotated `application` line owns its file as a `module` line does.

## TST-20

analyser: done

- `module.duplicate_unnamed`, `module.duplicate_part` and `application.duplicate_path` involving a file-owned rejection case are reported once, at the owner's file, whatever the order of the paths.

runner: done

- Matches that one error on the file-owned case. Where every file of a path owns a case, none survives and each is checked without a duplicate.

## TST-21

runner: done

- A file-owned rejection case is declaration-owned, identified by its file and its `module` or `application` line. It runs with `--test`, `--rejections-only` and `--integration-only`, subject to the path filter.

## TST-22

analyser: done

- Proposed: an `assert` in a block outside a test's own statements has the code `assert.position`, at the word

## TST-23

runner: done

- Proposed: each case is checked beside every module and application of the surviving source, whether or not a `use` connects it to the owner's. Tests: `rejection_owners`.

## TST-24

analyser: done

- Proposed: a production build reports each error of the named tests, one that only their candidates cause among them (`impl.option_kind`, #5707). Tests: `application_candidates`, `rejection_owners`.

runner: done

- Proposed: the surviving source of a case holds its named tests and documentation examples, in a run of tests and in every other command. An error in an example rejects none of `emit`, `build` and `run`, whether a rejection owner causes it or not (#5660). One in the owner's own example is its case's. Tests: `rejection_owners`.

## TST-25

driver: done

- Proposed: a file that fails rejects `run` of an application whose program does not have that file, and `check` and `build` of everything beside it. Tests: `rejection_owners`.

## TST-26

analyser: partial

- Proposed: a default that a module declares, of a parameter, of a field or of a generic value parameter, keeps the production candidate in a test, also for a call that the declaration's `requires` answers (GEN-16). A test's own default has the candidates of tests (#5706). Tests: `parameter_defaults`, `generic_defaults`, `omitted_defaults` of the emitter, SDK `demo.inherited_defaults`.
- Proposed: so does an expression that a declaration of the module writes for a generic value parameter, `flag<(1 < 2)>()` or `flag<(N < 3)>()`, where a test calls the declaration. Tests: `scalar_comparisons`, SDK `demo.scoped_comparisons`.
- Left: an expression that a hook or a value function of the module writes for a `const` parameter (FN-1) still selects a test's candidate where a test calls it (#5706)
