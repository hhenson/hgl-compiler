## FN-9

analyser: partial

- A value callback in a value function cannot inject `run_config` (RUN-6). Tested in `declaration_calls`.
- An `inject` in a `const fn`, a value candidate, or an anonymous function written in a node is rejected (`node.in_value_function`); one in the contract of a native value function is `native.const_inject` (NATIVE-3); a value function is given a capability by a parameter of its type (TIME-8)
- A node's construct, an `inject` among them, in an anonymous function written in composition or in a test — a graph or a test, however deep the callback nests, or the call an eval takes (TST-5) — is rejected too: `node.in_value_function` where a `const fn` is expected, and `node.in_composition` where a `fn` is, which injects `global_state` alone. The function type gives the callback its kind (FN-17)
- An application injects `global_state`, for the statements before its run statement (UNIT-14), and `run_config` (RUN-6), and no other
- A graph injects it alone too, and a call on it there is given no connection (`connection.as_constant`). An instance checks arguments whose categories were unsettled at the declaration (GEN-7).
- `scheduled()` in a value function or a graph, which has no schedule of its own (TIME-9), is `scheduled.outside_node`; so is one in an anonymous function, whatever function encloses it, and `scheduled<T>()`

lowering: partial

- A graph's `inject global_state` and its calls on the store are evaluated where they stand (`Step::Evaluate`, FN-9); `a_statement_that_wires_nothing_is_one_step`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Executes the root graph's native store calls at construction in source order. Nodes
  and sources bind their admitted capabilities in the corresponding hooks.
- Evaluates each store call and other ordinary value of a graph once, in wiring: in
  every branch of a temporal `if` or `switch`, in a function given to a mapping
  operator, and in the graphs they call (FN-3, CTRL-2, CTRL-7, #2429). Tested by
  `demo.child_construction` and `demo.store.child_start`.
- A child graph's calls act on the run's one store (`hglrt::run_store`), as hgraph
  gives the wiring of a child a store of its own. Captured aliases name it too (CRUN-7).
- A node of a child that reads the store in `start` reads it at each start.
- Each ordinary call that can be told from its absence, of the store, of `write`, of a
  provider's function or property, or one that reads the wall clock, is made once and in
  the order written, also where branches of a temporal `if` or `switch` return: a
  branch's own work, a failure too, comes before what follows. Every graph call and
  ordinary operation counts as one that may fail, but for the few forms that cannot
  (CTRL-5, DBG-2, `hglrt/continuation.h`, `demo.shared_continuation`, #4096).
- A map with several split growing lists wires its child once. Each position in the join shares the run’s store (MAP-6, `demo.map_no_result.hgl`).
