## TIME-2

analyser: partial

- In a graph, `const` parameters, `switch` labels, `while` conditions, store calls, and a value function's declared configuration need their values during construction. A connection in any of those places rejects with `connection.as_constant` (FN-3, CTRL-15, FN-9, EXPR-14). An endpoint operation takes no input there (TIME-9).
- A connection given as a written generic value argument rejects with `generic.argument_constant` (GEN-8).
- A connection used as a fixed list size in a local annotation rejects with
  `list.size` (TYPE-10). A local given an immediately invoked anonymous
  function and named as the size has the connection category of the result; a
  call written in the size itself always rejects (UNIT-13).
  The result depends on reached captures, supplied callbacks, selectors and
  writes that determine the returned value (CTRL-13 to CTRL-15, EXPR-16).
  A nested direct call uses the enclosing bindings of the pass that reaches it.
  The check follows known fixed ranges in order. Comparisons and case labels
  use the bounds of iteration names and their immutable aliases. Reached
  initializers and loop bindings supply the category of later reads.

lowering: partial

- Items 3 and 4: service timing treats joined meshes as a single host with direct reads and sends. An outside key crosses a feedback (MESH-3, MESH-8). Execution of the host awaits #3905.

hgraph: partial

- Wires dependencies without reading live payloads. hgraph evaluates the graph in
  dependency order, coalescing same-cycle work.
- A `capture` runs its part at the rank that its arguments give the host, the
  first part and each that follows a failure. What watches the arguments and
  chooses a new part has ranks inside the host alone (#5347). Tests:
  `audit.captured_ranks.hgl`, `audit.price_order.hgl`, `audit.paired_trades.hgl`
  and the rank cases of `capture_tests.cpp`.
- Left: an argument made of separate connections that the part takes by `ref`, or
  one of a plain abstract struct, goes through a node before the host, which is a
  rank later for it.
- Left: a reader of the result of a `capture`, an `if` or a `switch` is a rank or
  more later than one above the host, as the library gives the result by a node.
- Writes the feedbacks of the services an adaptor of HGL serves (SVC-23, SVC-24).
- A `rolling_window` crosses a feedback as core's `CSVC-5` says (SVC-53).

hgl-rust: partial

- The engine follows a reference within its producer's rank, before its
  readers (TIME-10, ERR-17, #3796).
- A dictionary map depends on every argument, also one that no node of a
  member reads: it counts for rank and keeps its producer (item 3, FN-3,
  #3796, #4736). Feedback is left.
