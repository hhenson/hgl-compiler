## FN-3

analyser: partial

- A value function calls only value functions (with FN-4), and an operator through a value candidate (GEN-5)
- So does value code, a test's outside an `eval` or a `run` and an application's statements, where a temporal function called is `call.role`, the code proposed (TST-3, UNIT-14)
- A node's hook is read as value code: a temporal parameter that is not `ref` is a value of its declared type, a `ref` one an endpoint (FN-16), and a temporal function called there is rejected (`call.role`)
- A graph's body calls any function: a temporal parameter and the result of a temporal or lifted call are connections, and a connection given to a `const` parameter, or as a tuple's index (EXPR-7, #1611), is rejected (`connection.as_constant`)
- An entry of a temporal pack is a connection, and so is the result of a call that spreads one: of a temporal function or a function parameter that composes one, or of any call where the pack, or the slice of it, cannot be empty or where another argument is a connection. Given to a `const` parameter either rejects where it is written, through a `let`, a `var`, a slice or a loop too (FN-1, FN-17, FN-19, #1496, tested in `phases.rs`). A call of a value function or an operator given only a pack that can be empty, and an entry of a pack declared for a function or made by a loop, wait for the instance
- An ordinary value of V is taken wherever composition expects an `atomic<V>`: an argument, a result, a binding, a branch, a keyed literal or a written collection, and a candidate's parameter, a generic one among them, ranked below a candidate that takes it as V (GEN-5, #2374). A connection of a structural struct is not
- What each expression is, a connection or an ordinary value, is recorded on it for the stages after the analyser, and on an instance's body with its candidates in place: a symbol, `&&`, `||` and `!` among them, and a construction, a result form, an element or a field of a connection is one
- The `graph.recursive` check excludes dispatch calls. The program checks dispatch rounds separately, including calls through function parameters (GEN-39g, tests in `dispatch.rs`).
- A graph that always calls itself, directly or through other graphs, is `graph.recursive`, whether or not anything calls it (hgl_spec#551, #2439). Arguments are scanned before the enclosing call (EXPR-2), so a return there can skip the call. A call counts unless it stands in a branch of an ordinary `if`, a case of an ordinary `switch`, a loop's body, an anonymous function's body or an operand of `type`, or after a `return` that can skip it; every branch and case of a temporal choice counts, and a `return` there ends that arm alone. No condition's value is looked at. An operator's call counts where the declaration fixes a graph candidate: the one selected where the call is written, so a test's candidate closes no round through a graph of its module (TST-1). Graphs that reach one another have one report, in the first by declaration. A round never crosses a module: one that another module's or an application's candidate closes is accepted here and is wiring's to bound (#2383). A module's calls are those it selects as it is released, so no application's candidate hides a round of its own (#2514).
- A round that an ordinary value never ends is accepted here; wiring bounds it, with `graph.depth_limit` (#2383, targets below).
- Left: A graph accepts a connection as the size of a local fixed list (#929, TYPE-10).

lowering: partial

- Lowers a graph's calls, and ordinary values taken as connections, to wire steps (`hgl_lower::wire`).
- Computes per-graph-instance `holds_sink` (shared by both targets) and marks child graphs whose body calls a node with no result, makes a call that sends to a service or an adaptor, or holds a child or calls a graph for which `holds_sink` is true (`hgl_lower::body`, `hgl_lower::selection`, hgl_spec#643, #3016). A sink in the `restart` option of an inner capture belongs to its parent graph. Tests: `child_sinks`.
- Left: a delta made of connections is reported (`WIRE_CONNECTION`). A connection that stands as a statement is refused (`CONNECTION_HERE`), where ERR-10 asks only for its warning, `statement.no_effect`, which the analyser gives.

hgraph: partial

- Within a wiring lifetime, equal declared nodes, sources, sinks, lifts and constants
  share one node (#2033). Ordinary graph calls compose in that lifetime. A branch,
  capture, fixed reduction or live map child gets a table of its own. Fixed map
  positions share the caller’s table (MAP-7, #4818). The hgraph tests exercise reference
  switches, aliasing, signed zero, replay and hook counts.
- A result taken whole in one place and as a nullable in another is one node's, of a
  declared node, a source or a lifted call: it publishes both, and each use takes its own
  connection (ERR-15, #2156). A saved result read as its nullable is that connection too
  (`hglrt::result_nullable`), so a node given `quote(x)` as a nullable and the same node
  given a saved `quote(x)` are one (#4585), and so are two such calls of a value function,
  where the nullable has a connection of its own (#4826). Two uses of a result from elsewhere as its
  nullable share one reader. The hgraph test `shared_results` counts starts, checks and stops.
- Equal reads of one connection that cannot fail share one node too: a property of a scalar,
  `trade.month` (IDX-8), a tag test (ERR-3) and a part of an error, `failure.message`
  (ERR-4). Two equal calls given such a read are then one (#5530). Tested in the hgraph
  test `shared_results`. A read that can fail keeps a node for each place, which its
  failure names (ERR-17).
- Left: a branch or another child that is given a result, and its nullable as another
  input, reads the result with a node of its own.
- Emits calls in their analysed phase and wires supported ordinary values as constant
  connections. A supported fixed-size list publishes its positions together at graph start
  (TIME-7), whether written as a literal or made by a loop.
- A supported set or dictionary publishes once at graph start where a connection is
  expected. This includes empty collections, nested values, and values bound to a `let`
  or returned from a graph.
- A struct or a tuple with supported member forms publishes all its parts together
  at graph start, one with no part once (TIME-7, #449, #1173), and a growing list its
  elements (#818).
- A value of an ordinary type `T?`, a null among them, publishes once at graph start (#449).
- An ordinary struct wired into an `atomic` of it publishes once on its one endpoint
  (TYPE-9, #2374). A candidate that takes the value as a V outranks one that has it
  wired; two that wire it rank by what their atomics hold.
- A graph may call itself where a value ends the calls. Wiring counts the graphs wired one
  inside another, a child graph as deep as the graph around it, and fails with the catalogued
  `graph.depth_limit` past 512 calls, or where half of the thread's stack is used
  (#2383), checked before each graph's body takes its frame, the outermost's too (#2518),
  and again at the start of a nested graph's body (#2538). Both checks report the
  call that crosses the bound (ERR-8, #2518). The SDK cases cover direct calls
  through anonymous functions and recursive calls at distinct source lines.
- A result-bearing child-hosting operator (`if`, `switch`, `capture`, `map`, `reduce`) whose
  child has `holds_sink` receives one passive no-output reader (`hglrt::keep`) in its
  enclosing graph so its sinks and kept child results run even when nothing reads the host's
  result; a host whose children hold no sink gets nothing (hgl_spec#643, #3016).
- Left: `atomic<V>?` is not written as a temporal value, constant or not.

hgl-rust: partial

- Before each graph call, wiring reports `graph.depth_limit` if 512 calls are
  active, as on hgraph, or half of `Settings::host_stack_bytes`, 16 MiB by default,
  is used (RUN-4). `Wiring::on_stack` counts from a mark, `StackStart::here()`, that
  the host takes as its thread begins, so what a test's body holds counts too (#5784).
  The few frames above the mark do not: hgraph reads the system's stack bounds instead.
  `Wiring::new` and `Wiring::with` count
  from the first active call. `Wiring::new`, which
  is told no stack, takes 2 MiB for it, that of a thread as Rust makes it.
  Child wiring shares both bounds. A completed call releases its slot.
  The generated test host gives its thread the default, and wiring the mark. Tested in
  `graphs_nested_100_deep_run`, `a_program_nested_100_deep_runs`, `wiring_bounds_active_graph_calls`,
  `half_the_host_stack_bounds_graph_calls`, `large_frames_may_use_half_of_a_default_stack`, `large_graph_frames_stop_before_the_call_limit`,
  `the_stack_in_use_before_the_first_graph_counts`, `the_stack_that_a_test_body_holds_counts`
  and `a_child_shares_the_graph_call_bound`.
- Graphs borrow fixed-list and tuple inputs and their parts (EXPR-7).
  Forwarding the same row many times, directly or by index, uses one
  array. Named list and tuple bindings and newly built temporaries use
  heap storage. An ordinary choice or block (CTRL-1, CTRL-10) gives its
  enclosing graph a box so the array survives its scope. Graph results
  remain owned. Tested in `graphs_borrow_composite_arguments`,
  `choices_and_blocks_store_composite_arguments`,
  `composite_arguments_outlive_their_scopes` and
  `one_call_can_forward_a_large_input_many_times`.
- Within one graph, equal lifted scalar calls share the first call's output
  before the plan drops unused nodes (hgl_spec#643). Wiring compares the candidate,
  policy, endpoints in parameter order and scalar binding. The sign of zero
  counts and all NaNs match.
- The key of a lifted `format` or enum conversion has each type with its module, also
  one inside another type. The keys of lists and tuples are tested in
  `the_modules_of_held_types_tell_two_lifted_calls_apart`, and the text of two lists when
  run in `shared_names_keep_their_own_meaning`.
- Equal written scalar calls share by concrete declaration or instance, endpoints and scalar
  settings. Tested with equal calls and with differences in endpoint order
  and individual settings.
- The connections of a type that are left out in one graph are one, so equal calls that leave
  out an input are one (UNIT-8, `Wiring::silent`, #5868).
- A resultless node stays in the plan, including through a direct graph call
  whose result is unread. Its inputs stay live. An unused result-bearing node
  has no plan record (hgl_spec#643).
- A graph runs its ordinary statements where they stand, from the plan that lowering gives
  each (`Evaluate::plan`), and its settings are of any ordinary type. A failure ends the
  construction at its own place, and nothing after it is wired. Tested in
  `a_graph_runs_its_ordinary_code_once` (#5310).
- What follows an early `return` is wired in each branch that goes on, and a branch can be wired
  twice to keep the order written. Each call that shows is still made once: see
  [CTRL-5](../control-flow-and-sources.md#ctrl-5) (#5776).
- An ordinary value that is worked out is a connection that publishes once at graph start. A
  struct, a tuple or a fixed list has a connection for each part (`graphs::constants`).
- A node and a lifted call take a scalar, an enum or a list of these as a setting, and
  compare each element in the key of equal calls.
- Left: other node kinds, a statement that wires within its value, and a setting of a node
  or a lifted call of another type.
