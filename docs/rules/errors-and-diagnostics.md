# Errors and diagnostics

`errors-and-diagnostics.md`

## ERR-1

diagnostics: done

- Every diagnostic has a category and a code; a warning has its code alone, is listed apart from the source codes, and does not reject

hgraph: done

- Reports escaping failures with their code and HGL statement location. Test assertions,
  unsupported target forms and ordinary result data have separate outcomes.

## ERR-2

analyser: partial

- `ok(value)` and `err(value)` take one value by position and no generic argument (`generic.argument_count`), and both types from the complete `result<T, E>` the place expects, a nullable one included; with none, including a place of type `any`, it is `result.context_type`
- The payload is read as its side's type. This includes a named function argument whose result parameter type is completed by another argument in the graph instance (GEN-2, GEN-7). An inferred constructor field also keeps its scoped payload
  until an earlier field completes the result type.
- A binary operator candidate can supply the result type (GEN-5). In `==` and `!=`, a result on either side gives a constructor on the other side its type. The comparison takes both results whole (ERR-15). Each constructor left without a context reports `result.context_type`.
- Another argument or a solvable equality can complete the expected result type
  while a generic call is being inferred (GEN-2). When the result contains
  a tuple pack, the graph instance uses the selected payload as evidence
  alongside the pack before checking the constraint (GEN-2b, GEN-7, GEN-10).
  A direct constructor reports `result.context_type` if an ordinary type
  parameter remains unconstrained.
  The payload of a direct constructor decides a type pack that its side
  names, `ok((1, 2))` for a `result<tuple<...Ps>, str>` (GEN-2b). A pack on
  the other side remains unresolved (`generic.unresolved`, GEN-8).
- Left: when inference leaves a generic call unresolved, the call can still
  report `generic.unresolved` for contexts outside these direct arguments.

hgraph: done

- Emits tagged successes and errors with one evaluated payload. A temporal result is one
  publication of that tagged value.
- Equality compares the tag and active payload, including for temporal results (ERR-15).

## ERR-3

lowering: partial

- A hook's proved payload read records the success or error arm and its payload type (`code::Taken`, #3556).
- A tag test carries its operand and requested arm in `code::ResultOp` (#4524).
- Left: child endpoint paths.

hgl-rust: partial

- Scalar window changes keep their result tag across value calls. A proved
  success gives its payload. General error payloads remain open (#4524).

hgraph: done

- Emits the result tag test and the corresponding success or error payload read after
  the analyser proves the tag.
- A tag test of a whole result connection is a read node of its own (FN-6): an Err
  is data, an invalid input gives no tick, and the test grants no payload fact.

analyser: done

- `is_ok` and `is_err` take one result by position and give a `bool`. A graph instance checks the argument when its type first settles (GEN-7).
- An instance checks a direct tag test or a test of an inferred `let` against the operator's selected result. A written result place still guides selection (GEN-5, GEN-7).
- A direct guard on an immutable result binding proves its tag: in the branch it holds for, across `!` and the Boolean connectives, and after a branch that returns
- A block passes on proofs about outer bindings. After an `if` or `switch`, a tag, non-null fact or validity guard holds if every surviving path proves it (ERR-12, TIME-4). An omitted selector value contributes only its selector facts (CTRL-11).
- When the named cases cover every enum member or both Boolean values, the `default` is unreachable and contributes no path to the merge. This includes generic labels that must cover every value in each valid instance (CTRL-6, GEN-7 I8).
- A `while` proves its condition false on exit. A loop body alone proves nothing after the loop.
- `binding.value` and `binding.error` need the matching fact (`result.required_variant`), and have the T and the E
- A tag proof for a child held by an inferred `let` applies to that binding. The read still has the child admission and validity checks (ERR-14, TIME-1).
- In a graph a test of a connection gives no fact. A deferred projection checks its
  saved lexical fact against the settled category of the result (GEN-7).
- A direct tag test in a `while` condition proves the tag in the body. A guard on a
  loop's immutable iteration binding proves the tag for that binding.
- A `switch` on a direct tag test carries the fact into the case each side selects
  (CTRL-6) and keeps it on paths that survive a terminating case, through the other
  case, a `default` taking the side no case names, or the one side no case names,
  which an unmatched selector reaches and fails the run on (CTRL-6). A saved bool
  supplies no fact.

## ERR-4

analyser: done

- `error(message: text, code: optional_code)`: each by its name, `message` a `str` and required, `code` a `str?`; `.message` is a `str` and `.code` a `str?`
- A graph instance refits newly known `message` and `code` values, including any required read of the message (GEN-7, ERR-12).
- `.context` is an `error context?`, a type of this compiler's, whose `.node` and `.phase` are a `str` and `.evaluation_time` a `datetime`, read under ERR-12 and never assigned (`binding.immutable`)
- An assignment to `.message`, `.code` or `.context`, wherever the error is reached from, and the same place given to a `var` parameter, rejects with `binding.immutable` and not `argument.place`; a call's own `.message` stays `argument.place` (FN-15). Tested in `errors.rs` (#1282).

lowering: done

- A member read of an error or a context is a read step of its own (`hgl_lower::wire::reads`).

hgraph: done

- Emits error construction, message and code reads, equality and nullable provenance,
  and a direct property read of an error connection: a node of its own, the value
  read lifted over the connection, which fails on a read of a null context (FN-6,
  ERR-12). The runtime retains the first failure location on propagation and
  gives graph wiring failures construction provenance.

## ERR-5

analyser: partial

- A place that needs the value of a result records where a failure goes. A value function returning a result requires the same error type. In other phases only `error` can be raised (`result.propagation_type`).

lowering: partial

- Says of each value function which contextual reads in its `expect` lines and its body end it with its own error (`hgl_lower::code::Function::propagates`), and whether a false line does (`raises`, FN-20, #3782). Tested in the golden `functions` and `tests/check.rs`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- C++ returns the original error from a fallible value function. In a `when`, `start`,
  `stop` or source body, at graph build, and in test or application statements, it
  raises the error at the HGL read.
- Writes propagation in a `while` condition, an omitted callable default and a value
  expression block, as well as in an ordinary graph-building branch.
- Evaluates the ordinary work of every temporal branch and mapped function in wiring,
  so a failure there ends the run before its first cycle, also where no child is ever
  made (FN-3, RUN-4, #2429). This includes `switch.unmatched` from an ordinary switch
  (CTRL-6, #1501).
- Left: not itemised; the target reports each form it does not write.

hgl-rust: partial

- The hand-wired dictionary retains completed writes when evaluation fails. Generated dictionary writes remain open.

## ERR-6

analyser: done

- Brackets read an ordinary dictionary by its key. Core's two-argument `get` gives `result<V, error>` and the place selects its form (ERR-15).

hgraph: done

- C++ brackets perform a strict read. Two-argument `get` returns the whole result to the
  recorded ERR-15 form. A temporal dictionary child is an endpoint read (ERR-14).
- Evaluates the fallback in ordinary argument order, including on a key hit.
  The resulting fallback and the held value can both be null.

## ERR-7

analyser: partial

- `capture(callable, args...)` in a graph reads the call it names, from the same arguments less the name, as that call is read; in a value function or a hook, of what names no callable, and of a call that composes nothing it is `capture.phase`
- Bound with `let`, `.value` is the call's output and `.error` an `error`, both connections; `.value` of an outputless call is `capture.output_field`
- A function parameter is a callable it names (FN-17, #2391): the call is checked against the parameter's function type, and a `const fn` parameter given no connection is `capture.phase` at the call that makes the instance
- An instance also rechecks captures in nested anonymous graph bodies once the captured callable or the category of a captured local is known (FN-14, #2460, #4183). Test: `results::a_capture_inside_an_anonymous_graph_is_checked_in_the_instance`.
- Checks a direct `.value` or `.error` read as well as projection from a `let` binding.
- Core's captured `slice` rejects a constant zero step at the argument (EXPR-35). A live zero step fails inside the boundary. Tests: `slices`, `child_sinks`.
- Any other use of a whole `capture`, bound with `var` among them, is `type.mismatch` at it: the name a `let` gives it is read only as `.value` or `.error`, and a second `let` takes neither.
- Left: Dropping the whole `capture` is unchecked.

lowering: partial

- Wires a temporal error boundary and its two connections (`hgl_lower::wire`).
- Finds the inputs the call may give to a reference input, so the boundary keeps
  their designations, and those it also projects (`hgl_lower::references`, #2105).
- Finds the calls that may return a designation: a `ref` result, or a graph that
  gives on one, its own parameter, a part of one or a temporal selection, also
  through another capture. Where those are only the designations of arguments, it
  says of which (#2111).
- A temporal branch takes `.value` and `.error` of a capture around it as
  connections of their own types (`hgl_lower::selection`, #2134).
- Left: a `capture` of a service (`CAPTURE_SERVICE`), of a native with no wiring (`CAPTURE_CALL`), of a native that takes a function or a pack (`CAPTURE_INSTANCE`), and of an ordered `reduce` (`CAPTURE_COLLECTION`, #370) are reported, and a function written in place that reads a capture (`UNREAD_CALL`).

hgraph: partial

- Wires an error boundary around a resolved temporal function, a temporal
  HGL operator candidate, a temporal native candidate whose wiring the runtime
  provides, or a lifted helper and exposes its value and error connections. The
  function given for a captured function parameter is one of these (FN-17, #2391).
- An anonymous function given for a captured function parameter is called inside the
  boundary, and what it captures crosses as further inputs (FN-14, FN-17, #2461).
  Two captures of one name, one of them that of a function it calls, stay apart in
  the boundary and in a lifted call, inside it or not (FN-6, UNIT-12, #3053).
- hgraph forwards a dictionary's key-set projection through the boundary for
  direct `capture(keys, rows)` and an HGL graph returning `keys(rows)` (SET-1, #897).
- Captures calls with fixed packs or inferred heterogeneous packs, and emits
  direct reads of the capture's fields.
- The callable receives the arguments of its own call: an input it may give to a
  reference input crosses as `::hgraph::REF<S>`, with its designation, and also as
  `S` where the call projects it or gives it to an ordinary reader too (CTRL-13).
  One the call may return crosses on both too, so
  that `.value` has the ticks of the argument's own, a selection's sample among them
  (CTRL-13, #2111). A `ref` result passed in is absent before its
  first reference and cleared on withdrawal inside the boundary too (TIME-10,
  FN-16, #2105).
- `.value` is an output of the boundary's own. It takes the sample of a change of
  branch inside the call (CTRL-13). After failure it continues to observe an
  outside endpoint through a returned reference. For the part's own endpoint it
  keeps the last value without a tick. A new part takes over when its result
  holds a value (ERR-8.5, #4492). A node beside the boundary publishes the
  designation for a `ref` input given `.value`. This covers a `ref` result or a graph that
  gives on one, an argument, a part of one or a temporal selection, also through
  nested captures (`hglrt::designated`, FN-16, TIME-10, #2111). `.error` has none.
  An argument given on is a reference only where the caller gives one, such as a
  `ref` result, a live element or a selection (`hglrt::designates_reference`). For
  an ordinary argument a `ref` input takes the boundary's own output, which keeps
  its value after the part stops (ERR-8).
- An argument of which the call returns only a part, or one through a selection,
  serves the call by one port. That is its value where it may have ticks of its own
  (`hglrt::has_own_ticks`), and a part of it is designated through the same part of
  the designation that crossed beside it (`hglrt::captured_argument`). An element at
  a live index or key, of it or of `.value`, is designated by a second selection
  from that designation, one for all readers of the element.
- Left: in a branch or a `map`'s child, an argument that comes from around it counts
  as an ordinary one where the call gives it on, so a reader that saves `.value`
  there follows the capture.
- Left: such an argument with ticks of its own that the call returns through a
  selection is designated as the part's copy of it (#4108). A branch that gives
  `.value` on gives the ordinary connection, so a reader that saves the branch's
  result follows the capture. A designation of an endpoint made inside the part
  ends with the part.
- A list written in the graph, or a struct or tuple with a field rebound, crosses
  position by position, so the callable reads each position's own connection
  (EXPR-9, EXPR-15, #2246).
- Left: Capturing an unsupported target or unemitted callable instance (for
  example, direct capture of temporal `reduce`, a native temporal
  function, or a native candidate with no provided wiring) is declined with
  `target.unsupported`. A key set nested in a captured composite output is not
  owned. Temporal schemas follow TYPE-9.

hgl-rust: partial

- Hand-wired graphs expose a captured value and error as independent
  connections. An outputless graph of sinks exposes only its error.
  Rust emission and the full HGL error value remain open.

## ERR-8

parser: done

- Only `restart` is accepted in the optional braces after `capture`.

analyser: done

- The option takes a wiring-time bool.

lowering: done

- ERR-8.3, MAP-2, TIME-10: a captured map watches value ticks of free connections and designation changes of whole arguments passed by reference (#4148).
- The enclosing graph evaluates the option before the arguments of the covered call.
  Admission and cycle checks include its service calls (SVC-11, SVC-39).
  Its writes and possible failures count in argument order (EXPR-2, EXPR-3).

hgraph: partial

- The host stops the failed part before its next sibling runs (TIME-2).
  Later input ticks can wake the initial host. It skips the stopped part
  even when only `.value` is read (`capture_tests.cpp`, #5083).
  A selector in the enclosing graph starts a fresh part as conditions 3 and
  4 say. Two distinct live switch branches share one compiled graph so
  consecutive input ticks can each start a fresh part. For condition 3, an
  ordinary argument counts by its value ticks, not by a move of the
  designation beside it (#2111)
  (`captured_reference.hgl`, `fixtures::captures`, TIME-10).
  A parent node retains both outputs. A feed that a map callback reads
  contributes a tick too (SVC-4).
- After failure an outside endpoint returned by reference still supplies
  publications, withdrawals (END-4) and silent key changes (SET-1). Each position of a tuple or fixed list made
  of separate connections counts by itself (EXPR-9). A withdrawal in the
  failing pass clears the value (ERR-8.1). Selecting an empty endpoint in a successor
  leaves the outside observation in place until the successor has a value.
  Its first publication takes precedence over a simultaneous endpoint tick
  (CTRL-13, `review.capture_results`).
- On restart, the captured part samples its ordinary input bindings with
  a whole delta and the restart time (CTRL-2, with the window exception).
  An inner capture starting in the same cycle also samples inputs from outside
  the part, including in a branch selected during that cycle (ERR-8.6).
  A first attempt samples the same way where its branch is selected while an
  input holds a value, with its inner captures (#3962) and the `.value` of a
  call that gives such an argument straight back. Tested by the capture
  samples fixture.
- The caller supplies its designation as data across both boundaries. The
  part restores the reference and follows clears. A new request client samples
  a held argument when it joins. The raising node's wiring slot identifies
  errors across attempts. Nested graphs keep their own identities.
- `capture(map, f, xs)`: a fresh result replaces retained window history, keys and fields.
  Key-set notifications follow membership even before a first value (SET-1).
  A silent successor leaves those keys in place until it has a value.
- Three traces in the pinned core still assume a surviving child (hgl_core#884).
  The replacement assertions in `hgl_cli/tests/fixtures/probe.captured_function.hgl`
  run with the helpers assembled by `hgl_cli/tests/hgraph/captured_functions.rs`.
- The first part starts with its parent before evaluation, including in runs
  with no cycles. HGL start and stop failures
  escape enclosing boundaries with their raise sites (ERR-17). An exception of
  the host is no HGL failure (ERR-1): it ends the run from evaluation and hooks
  alike, and ticks no error (#2079). One from evaluation passes as it was
  thrown, and hgraph's root graph nests it in one that names the node.
- Left: the place of a failure that native code held and threw again, as listed
  under ERR-17 (#5032).
- A writer's completed shrink clears dropped empty children before a capture
  resumes its parent. Pending tail state ends with the cycle (END-10, #3196).
- Left: Capture support follows the unsupported callable and instance limits
  listed under ERR-7. Publication forms follow TYPE-9.

hgl-rust: partial

- The first part starts with its parent. Evaluation failure stops it after
  completed writes, including the other due map members (MAP-12). Restarts
  follow conditions 3 and 4. Further walks in the failure cycle cannot restart it.
  Lifecycle failures and panics escape without publishing a new error.
  The host retains the error site and time and copies scalar results and
  dictionary entries, including vacant keys. A fresh empty dictionary
  ticks even when the retained dictionary was empty.
- Tested by hand in `runtime/rust/tests/graph/capture.rs` and
  `runtime/rust/src/capture/tests.rs`. A generated `map` in a capture made by hand
  gives the error of its member and starts fresh members at the next input (MAP-7,
  #4736). Test: `generated::maps`. Window expiry, reference and nested
  collection results, service inputs and Rust emission remain open.

## ERR-9

runner: done

- Front-end errors reach analysis of declaration-owned and file-owned rejection cases before candidate contracts are checked (#2338).

analyser: partial

- A grouped constructor, a result payload (ERR-2) and a required operand under a unary operator or beside a deferred input still report `constant.failure`. A short-circuited operand is skipped (EXPR-6). Tests in `constant_parts`.
- A type that is not known is reported once, and nothing is reported of its uses
- A named test's helper that takes a name imported in any part is reported at its declaration (TST-2). It still binds in its test, so a use in a part without the import is of the helper and is not reported.
- When a callback input lacks a type, `generic.unresolved` stands alone. A sibling argument that needs a reflected member reports `pack.name` only when the pack is known and lacks that key (FN-17, GEN-17, #495).
- An initializer error that leaves a local's type unknown does not add `name.hides_declaration` (UNIT-12). A known type from a direct call, query operand or generic instance still counts, including a binding in a rejected `expect` condition (FN-20). Both hiding and dropped-value checks use the original error site when an instance reports at the call (GEN-7). Each dropped expression is checked against errors in its own reading. A later error in the body or an `expect` condition leaves earlier drops intact. A rejected outer call can still contain a valid call, even when the result mismatch (EXPR-5) labels that inner call.
- A fixed-arity type constructor keeps one edge for each grammar slot: an operand the parser found missing is an empty gap in its slot, so one written after it is not read as it (`dict<, V>`, `rolling_window<T, , minimum>`); a node that fills no slot stays outside the edges
- A module constant whose failure the constant reader establishes is rejected where it is declared (`constant.failure`, UNIT-13), and nothing is reported of its uses
- A failed constant evaluation in a list size or either window bound reports `constant.failure` at the size or at the application that fixes its arguments (TYPE-10, TYPE-11, GEN-7l).
- A written enum number that overflows or divides by zero gets `constant.failure` at the expression (TYPE-7), including integer `//` and `%` with explicit `zero: .fail` (NUM-12). An outer `zero: .error` leaves failures in either operand intact. Following unnumbered members have no known number and add no report.
- Known required-constant failures in parameter and field defaults use `constant.failure` (UNIT-8)
- A tuple's index whose evaluation fails, `row[1 // 0]`, is `constant.failure`, in the instance where a generic argument decides it (GEN-7l); one with a position outside the tuple is `tuple.index` (EXPR-7)
- A generic value argument a generic body works out from its own parameters, `times<(M * 2)>`, whose evaluation fails with what an instance gives them is `constant.failure`, and one that this compiler does not work out `generic.argument_constant`, at the call that makes the instance, as the same argument written in place is, and the callee's `requires` is then not told ("Failure during argument evaluation precedes later admission checks"); one fault is reported once at each such call
- Left: Required-constant failures the constant reader cannot establish in module
  constants, parameter defaults or struct-field defaults can pass checking and
  fail at runtime — for example, user-defined `const fn` calls (unlike supported
  enum constructors), indexing expressions such as `[8, 9][11]`, and blocks that
  bind local values (#240). A generic value argument it does not work out is
  `generic.argument_constant`, but an entry of a constant that a call computes,
  which is read at runtime.

optimiser: planned

- Folding keeps the failure phase of an executed operation

## ERR-10

parser: done

- `@suppress_warning("...")` before a named function

analyser: partial

- `operator.sequence_reading` warns at the literal when a unique list winner and a set or dictionary reading both fit, with a typed binding for each. The chapter lists it no more (hgl_spec#699): it is the compiler's own warning until #4064, and `@suppress_warning` does not take it. `sequence.braces_expected`, where brackets are read as a set or a dictionary (EXPR-9, #4062), is another of the kind.
- `@suppress_warning("node.no_activation")` before a function acknowledges its dormant-node warning
- `@suppress_warning("date_time.offset_chosen")` before a function keeps the run's log silent for the literals in it (LEX-12; `Program::acknowledges_warning_at`, written by the hgraph target)
- A string that is no code of the warning table is `warning.unknown`, at the string (`warnings.rs`)
- A dropped expression with no call, assignment or `return` gets `statement.no_effect` at the outermost such expression. The check covers functions, adaptors (SVC-10), tests and application `put`, `bind` and `run` statements (UNIT-14). It includes the block tail of an anonymous function with no result (FN-7), even when the callback is typed only in a concrete generic body (GEN-7), its `expect` condition (FN-20) or a default read for the call that leaves it out (UNIT-8). A call inside `type(e)` does not count (TYPE-18). An expression with an error (ERR-9) and the last expression of an `assert raises` block (TST-10) are exempt. Independent dropped statements inside a rejected expression still warn.
- In a graph, a standalone call with an unread result also gets `statement.no_effect` when the statement has no assignment or `return` and its calls reach no sink, service or adaptor send, wiring-time value computation or wiring-time `expect` (ERR-10, FN-3, FN-20). The warning suggests removing the call or passing its result to `null_sink` (`hgl_lower::sinks`, `hgl_lower::dropped_calls`). `hgl check`, `emit`, `build`, `run` and `test` each show it, and a reused build shows it again. An ask of a mesh holds its key, so an unread one has no warning (MESH-3.5).
- Calls that need no instance entry keep the dropped statements of the declaration and its `expect` conditions (GEN-7, FN-20). An instance can reuse the body and check the conditions separately.
- When one instance rejects a statement, another can support a warning if its caller's arguments fit (EXPR-5). This includes qualified calls (UNIT-10). The result of a block argument must fit, even when the analyser recovers the expected type after a mismatch (CTRL-10). One fitting caller suffices, including when a later branch reveals a rejected caller (GEN-7, CTRL-16).
- For a folded conditional, the selected arm must give a value to support the warning. The warning covers the written conditional, including parentheses (CTRL-10, CTRL-16, EXPR-1).
- A named or anonymous function with no result drops its last expression in both block and arrow bodies (FN-7, FN-17), including callbacks inside `type(e)`.
- `@suppress_warning("statement.no_effect")` and `@suppress_warning("name.hides_declaration")` before a function acknowledge those warnings in it

## ERR-11

hgraph: done

- Uses native numeric outcomes for infinities, NaNs, unordered comparisons and checked
  result data. Only an escaping failure fails execution (NUM-3, NUM-6, NUM-10).

## ERR-12

analyser: done

- In a value function, a hook and a graph, a direct test against null refines
  an immutable nullable parameter, `let` or loop binding to its payload's type
  in the branch where presence holds, across `!` and the Boolean connectives,
  and after a branch that returns if all paths reaching the read prove presence.
- A normal exit from a `while` applies the false side of its condition,
  including when the body runs zero times (#2309).
- In a graph the proved read of an `atomic<T?>` is an `atomic<T>`, including before generic substitution. An outer `?` marking omission supplies no proof. Generic bounds determine whether that suffix marks omission for both the guard and the resulting read, including in a type query (TYPE-9, TYPE-14, TYPE-18, GEN-7d, #3815, #3830).
- After a struct test in a hook, `atomic<S?>` and `atomic<S?>?` inputs still admit comparison with `null`. An omission-only `atomic<S>?` input rejects that comparison (EXPR-34, TYPE-14, #3079). Tests: `is_values.connections`.
- The proof of an inferred nullable child applies to value reads of that alias and retains the child's separate admission check (ERR-14, TIME-1).
- A generic graph keeps a non-null proof when the binding settles to a value or a connection. It completes the payload type inside an atomic connection and retains any recorded null failure on unproved reads (GEN-7, TYPE-9, #4128).
- A test of a value, `shape is Round` (#2779), proves an immutable binding
  not null where it holds, and an S where the type tested for is its own or
  inherits from it: across `!` and the connectives, after a block, a `while`
  or a branch that returns, and where the paths of an `if` or a `switch`
  meet, as the struct that each has proved. What a null test proves follows
  the same paths. A field, a `var`, a binding of a type parameter, a
  connection and an endpoint of a struct are tested and not proved. A test
  that can never hold is `type.mismatch`, and in an instance is false where
  either type names a generic parameter.
- A scalar Boolean category probe retains its value category after an unrefined constrained call fails, including under negation, so an outer short-circuit guard can reread it with the binding’s presence fact. The failed probe grants no fact to a separate temporal operand (EXPR-6, FN-6).
- An intrinsic comparison with a written null needs only presence. A block
  or conditional operand that yields only null needs no inferred payload
  type for that comparison (CTRL-10, TYPE-14, #3813).
- A nullable read in a place that expects its payload records a possible `value.null` failure and its phase. A written null still needs a nullable type (TYPE-14).

lowering: done

- A hook tests the declared nullable payload of an `atomic<T?>` or
  `atomic<T?>?` input even after a guard proves it present. The proved
  read has type `T` (TYPE-9, TYPE-14, #4128).
- Shared value lowering distinguishes testing the declared optional, reading a proved binding and taking a checked payload (#3556). A comparison with null also classifies blocks and conditionals whose only result is null (CTRL-10, TYPE-14, #3813).
- Places each contextual read at its producer, at its consumer or in a step of its own (`hgl_lower::wire::readers`, `reads`). A held result given to a node as a `T?` has a step of its own: that read cannot fail, and the node is then the one given the nullable by the call (FN-3, #4585). A composed null guard selects the branch that reads its nullable input (EXPR-6, CTRL-2, #4317).
- Collects node input variants while wiring each expanded pass of a returning loop, including in anonymous graphs. A direct reader observes the original input becoming invalid (CTRL-5, END-4, #3733).

hgraph: partial

- C++ reads the payload at the recorded expression and reports `value.null` in its recorded phase. A null publication on a required connection fails its consumer that cycle, before handler or lifted-call admission. This includes an input bound through a pack.
- Left: a test of a value, `shape is Round`, and a read of the struct it
  proves (#2779).
- A null test evaluates a compound operand and preserves a return from
  it where the operand's statements can be emitted before the enclosing
  statement (#3813). The right operand of `&&` or `||` still cannot
  return from the enclosing body (EXPR-6, CTRL-10).
- A refined connection in a temporal branch projects its present payload. That projection follows its source's validity when the branch changes.
- A graph can compare a nullable field of an atomic struct with null and pass the proved payload as an atomic connection (TYPE-9, #3826). The HGraph cheat-sheet tests exercise the guard and the explicit `not_null` filter.

hgl-rust: partial

- Written nodes test nullable scalar locals for null and read the narrowed
  binding only in the selected branch. Checked reads of folded nulls keep
  the operand's optional type and raise `value.null` when evaluated. Null
  tests preserve evaluation and early returns for compound operands (#3813).
- Left: nullable connections, reference and composite payloads, and shape tests.

## ERR-13

parser: done

- The result forms use calls: `ok(value)`, `is_err(value)`, and `capture(callable, args)` among them.

analyser: done

- `ok`, `err`, `is_ok`, `is_err` and `capture` as the callee of a call are the forms, looked up nowhere; no declaration, import alias, parameter or local takes one of the five names (`name.duplicate`)
- EXPR-1 grouping around `ok` or `err` preserves the payload's contribution to GEN-5g candidate ranking.

## ERR-14

analyser: partial

- An inferred `let` given a child holds the endpoint. Endpoint operations
  name it and a value use reads it under TIME-1 admission. A hook's `var`
  reads the child at initialization. A graph's `var` given a child denotes
  its connection (EXPR-4).
- An inferred `let` of a whole input holds that endpoint. No statement of the
  typed body stands for it: each use of the name is a use of the input, under
  the same admission, and a `ref` result designates it (FN-16). So after
  `let held = book`, a read of `held["a"]` needs the guard of `book["a"]`
  (TIME-1), and `held[key]` is the checked read of that child. A null, tag or
  struct test proves its fact of the name it tested alone (ERR-3, ERR-12). A
  written type or a `var` reads the input there. `start` may hold an input so
  too, and a use there that reads or asks it is `input.lifecycle` (TIME-5).
- A whole `ref` parameter or a `signal` is held so too. A use of the name that
  requires a value is refused where it stands, as one of the parameter's own
  name is (`ref.read`, `type.not_ordinary`; FN-16, TYPE-12, #2463).
- In a generic node, an instance that reads the operands of an operator call
  again reads a `let` that holds a child as that child. A read that is checked
  when it runs stays so there, and one that a test proves is not null keeps
  that proof (GEN-7, TIME-1, ERR-12, #2454).
- A runtime-checked child read, a constant key or position that only `all_valid` of its dictionary or unsized list admits among them, or an admitted whole read of a dictionary, an unsized list or a window, gives T, `result<T, error>`, or `T?` according to its place. The nullable form discards the error as ERR-15 does.
- FN-14. A direct anonymous call keeps the endpoint for these whole child reads. The body can guard the read or take its nullable or result form, including through a child alias (#4264).
- Comparing a runtime-checked child, a list, a dictionary or a window read whole, or a delta with `null` takes the nullable form when its concrete type is nonnullable (#2403). If the child has a nullable type, the comparison reads its payload, and an unset child still fails unless `all_valid` of its parent admits it (TIME-9). A child that is itself a result is tested for its read, and a held failure is not null. An operator candidate can keep the whole read result, including from a child bound in a generic hook (GEN-7, ERR-15).
- `delta_value` takes the same forms. TYPE-11 restricts a duration-window delta to a result or nullable place, and `removed_value` to a result place for every window.

hgraph: partial

- Holds the position or key of an inferred child binding through pack expansion
  and static value-function captures (FN-8, FN-14, FN-17). A payload read happens at
  the use, and a failed plain read names the child and reports the use's HGL location. A child bound
  inside a value helper, or checked where the helper reads it, borrows its captured
  parent's endpoint, an entry of an enclosing pack among them (#2436).
- Writes checked child, dictionary, unsized-list and window reads in the analysed
  value, result or nullable form. A dictionary omits wholly unset entries and a
  partial valid entry fails its whole read.
- A sampled window has no delta (CTRL-2). A result read gives
  `value.unset_read`, a nullable read gives null and a plain tick-count
  delta read fails with that code. `removed_value` gives the error there too (#2040).
- A direct index of a window's value, `readings[0]`, reads the ordinary `list<V>`
  the window read gives, oldest first, no child of the endpoint (TYPE-11, ERR-14, #899).
- Left: Window shape and remaining delta limits are under TYPE-11, END-3 and
  END-9. List children and nested dictionary entries have the EXPR-7 limits.
  A sampled `publish` entry reads so too, at once and through a feedback
  (SVC-52, SVC-53).

hgl-rust: partial

- Checked reads of a hand-wired window report `value.unset_read` for a list
  below the minimum, an absent arrival or an absent departure (#3798).
  Generated nodes can retain that fault in a scalar result for either
  change (#4524). Checked whole-window results remain open.

## ERR-15

analyser: partial

- A call or held result keeps its tag in a result place, gives its success or raises in a T place, and gives its success or null in a `T?` place. An unannotated `let` keeps the result. A nullable success type is itself the T form, but of a connection given where its `T?` is expected: that gives null for a failure too, and so does a comparison of one with `null` (#2919).
- A `result<U?, error>` given where a U is expected raises its original error on failure and reads the success under ERR-12. The owner confirmed the two reads while the specification update was in review. [Compiler issue #345](https://github.com/hhenson/hgl-compiler/issues/345#issuecomment-7060418814)
- In composition the analyser records whether a conversion belongs to the call's node or to a reader of a held connection. A field projection waits for an incomplete result type, then takes the success before reading the field (GEN-7, EXPR-7).
- A candidate keeps operands whole where possible. Equal minimum arrangements of result reads are `operator.ambiguous`. [Compiler issue #356](https://github.com/hhenson/hgl-compiler/issues/356)
- A named operator requirement keeps every supplied result or nullable operand whole, consistently for concrete and generic candidates, container projections, quantified requirements, generic functions and recorded answers (GEN-16). Required calls cannot materialize implicit reads; ordinary operator calls retain them. Core's nullable mixed-tuple guard is hgl_core#212.
- Where a requirement's candidates tie on a nullable operand, the requirement has no one answer: in a generic candidate's `requires`, that requirement is not answered by reading the tied `T?` to bind a parameter from the `T` (GEN-5, GEN-16, ERR-12; #1760). A read is refused only where some reading of the call leaves the `T?` whole, ties the requirement there on the operands as supplied and with the result arrow as asked, and lets the operator's and the candidate's conditions hold but for the tie; a requirement or relation that fails there, though the read gives it other types, calls for the read, and no tie refuses it (#1832). Other candidates, operands, disjuncts, quantifier passes and called-for reads are unaffected, and a reading that keeps a refused parameter whole is still tried. A tie below a requirement refuses its read only where, read, the candidate's conditions hold by the requirement that tied: one the read brings to hold by another disjunct or another pass of an `any` is answered (#1886). The conditions are judged with the generics the read call binds: from the result asked once read, then from the operands in parameter order, and a parameter only they bind, `K` of `K == T`, by them (GEN-2, GEN-3); a candidate that does not fit the read call as any call's candidate must, its operands, the parameters it leaves out and the result that call asks for once read (the success alone of a `result<T, error>` it is tried for, and a value pack bound by its operands as read), answers no read, and the tie stands (GEN-5 A3 to A5, GEN-8). Whether a requirement ties below itself is told for the outer reads it is asked with: a kept answer is not replayed for others. A candidate's requirement that spells its inferred type pack in a tuple or a struct application, as `tuple<A, ...Ts>` and `Packed<bool, ...Ts, A>` do, is asked and judged with the pack's types in place, beside a quantified conjunct and inside one too (GEN-10; #1837, #1843). On a pass of `each E in types(Us)` or `any E in types(Us)`, `E` is the entry of `Us` that a read changes (#1845). On a pass of `each k in arg_keys(Us)`, `Us[k]` is the entry the key names, read as the pack is, under `strip_null` too, and `Ts[k]` of another pack the entry of `Ts` the key names (GEN-17; #1903). A nested operator's public pack or scalar is read from the operands the outer read changes, and split by the arrow as read; one that only the arrow binds is no operand's read (GEN-10; #1902). A nested tie replay checks omitted generic value defaults against the parameter types it resolves (GEN-13, #1971). A search for such a reading that passes the compiler's bound reports local `reading.limit`. A named call or `!=` with no other candidate is `operator.no_candidate`; `==` of the tied pair is `operator.ambiguous`.
- Among admitted operator candidates, fewer result reads take precedence over GEN-5 ranking. This includes calls where keeping a result whole widens a literal inside an inferred constructor or generic call (GEN-5h, #4490). Equal counts use normal candidate ranking. [Compiler issue #429](https://github.com/hhenson/hgl-compiler/issues/429)
- A checked child supplies its payload type to ordinary parameter inference. A candidate with a result slot can keep the whole read, and ranking counts each checked child consumed as an ordinary operand (ERR-14).

lowering: done

- In hooks, `OrNull` and `Take` keep the result read at its use, including where a failure goes (#3556).
- Gives the reads a producer makes before publication and those its consumer makes (`hgl_lower::wire::readers`).

hgraph: partial

- C++ follows the recorded whole, success or nullable form. A lifted call or node publishes the result whole and as its nullable, whichever a call takes (FN-3, #2156). One taken as its success is a node of its own. A held failure taken as a value fails on its publication cycle, before the consumer runs a handler. Consumers that need child tracking use a projected endpoint. [Compiler issue #355](https://github.com/hhenson/hgl-compiler/issues/355)
- A held or relayed result read as a `T?` is the nullable that its call publishes, in the graph that holds the call, also where a lifted call takes it (FN-3, #4585, #4826). A lifted call reads the result itself where its `T?` has no connection, as a list's. Elsewhere, in a branch for example, it has a node of its own. Either clears the `T?` when the result loses its value (END-4, #2155).
- `ok(x)` of a connection publishes a success while `x` is whole (`hglrt::whole_if_held`), and clears the result with no failure while it is not (#4072). The SDK cases are a struct, a nested struct, a tuple, a fixed list, a gap of an unsized list and a dictionary's entry (`hgl_cli`'s `hgraph/fixtures/validity/demo.whole_success.hgl`).
- Left: a connection of T given where `result<T, error>` is expected, without `ok`, is not verified. Nor is a success of a T that has a window in it: no case runs one, and a struct that declares a window field is no ordinary value, so no success holds it (TYPE-12, TYPE-13).
- The SDK cases check that generic `i64` and `f64` instances read checked division into a nullable return in value functions, node handlers and graphs. [Compiler issue #465](https://github.com/hhenson/hgl-compiler/issues/465)

## ERR-16

parser: done

- `errors { ... }` is a declaration of a file, at any place among its declarations: one or more string literals, a comma after the last allowed. `errors` begins it only where an item begins and `{` follows; an empty block is `syntax.expected_token`. A documentation comment documents the code it precedes (SDOC-1). A test context holds none (TST-1).

analyser: done

- A warning code such as `node.no_activation` can be declared and matched by `assert raises` on a user error. The warning itself never satisfies the assertion (TST-10).
- A module's first block is its registry; its accepted codes are the catalogue's execution codes, its registry and the registries of the modules it imports, directly or through their imports.
- GEN-42 adds `impl.unmatched` and `graph.instance_limit` to the execution catalogue. Both are accepted in `error(...)` without a declaration and rejected in `errors { ... }` (`name/error_code.duplicate`).
- `struct.unknown` is reserved the same way. Lowering identifies the TIME-9a failure. Both targets fail with it as the graph is built (#3967, #3968).
- `mesh.circle` is reserved the same way. Its member error is pending (MESH-6, #3903, #3905).
- `error_code.duplicate`: a second block (the later one, whose codes the module does not take), a code written twice, an execution code of the catalogue, and a code a module it imports declares.
- `error_code.unknown`: a `code` of `error(...)` written as a string literal that the module does not accept; one given any other way is not checked. `assert raises` takes an accepted code (TST-10), and so does an `expect` line (FN-20).

hgraph: done

- Guards and `assert raises` keep every byte of the decoded code, including U+0000 (FN-20, TST-10). A computed code reaches `capture` even when no module declares it (`hgl_cli`'s `expect_guards`, #4866).

## ERR-17

lowering: partial

- Hook values keep the source location of each operation, including a checked result or nullable read (ERR-17.3, #3556).
- A captured call is at the name it calls, and its boundary at `capture` (ERR-17.3, ERR-17.7, #3381).
- Lifted bodies use the operator token or callable name. Attribution through core and run reporting belong to the target.

hgraph: partial

- An operation in a callback emitted with core’s `map` retains its own line for a failed `expect` (ERR-17.3, FN-20). Tests in `checked_calls`.
- A captured hook failure keeps its HGL raise site when it escapes during
  teardown or restart, including through an enclosing capture (ERR-8).
- Value operations, hooks, yields and writes report their HGL places. A false
  guard reports its call and declaration. Core inherits the external call.
- ERR-4: a capture publishes the first place with the error, outside its
  message and context. Reraising it preserves that place. Bounds name the run
  and a native adaptor names its bind. Tested by `audit.failure_places`,
  `expect_guards`, `capture_tests` and `connector_tests`.
- ERR-4, FN-3: calls whose configurations hold the same errors, their
  contexts and places included, share a node. Errors that differ only there
  keep two. Tested by `demo.configurations` and `sources_tests`.
- ERR-4, FN-3: constant connections compare error provenance when sharing
  nodes, including errors in tuples, fixed lists and nested structs. Tested
  by `demo.constant_connections` and `sources_tests`.
- Left (#5032): hgraph replaces a failure inside the node that threw it, and
  drops its place. Where hand-written C++ holds a failure and equal ones from
  other places can account for the one thrown, the error says that its place is
  not known. An `ExecutionFailure` thrown without `count_failure`, against its
  contract, can still have the place of an equal failure that is held.
- Left: user native temporal functions are unsupported by this target.
  Cross-target coverage still depends on the other targets.

hgl-rust: partial

- Following a reference preserves the first failure by rank (TIME-2, #3796).
- Reports a bounds failure at its `eval` (item 5). Preserves the first failure
  and a later stop failure under `assert raises` (item 6).
- Scalar arithmetic in value functions, written nodes and lifted calls reports the failing
  operator’s line (ERR-17.3). The first lifted call in wiring can fail even when
  only a later result is read (ERR-17.5).
- Left: locations for other native nodes and adaptors.
- A hand-written source passes the yield site to the writer even after suspension. Source emission and cross-target checks of failure locations are left.

## ERR-18

diagnostics: done

- The catalogue lists type code `delta.size_mismatch` and execution code `value.size_mismatch`. Emission remains under TYPE-16 (#5075).

## ERR-19

diagnostics: done

- The catalogue lists execution code `trace.before_start`. Reporting an early input remains under TST-7 (#5075).
