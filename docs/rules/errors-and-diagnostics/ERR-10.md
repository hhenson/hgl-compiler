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
- `@suppress_warning("switch.return_value")` before a function acknowledges its `return`s of a name before a label on the line (CTRL-6)
