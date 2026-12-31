# Functions and phases

`functions-and-phases.md`

## FN-1

analyser: partial

- A required value call (GEN-16b) and a result constructor (ERR-2) take fixed arguments to a fixed value. Tests in `constant_parts`.
- A value function's parameters and result, and a `const` parameter, are ordinary value types; each signature recorded; a value function holds no `state`, `cache`, `inject`, `start`, `when` or `stop`
- A named parameter or result with a window in an instantiated own, inherited or nested field outside a `delta` argument rejects with `type.not_ordinary` (TYPE-12).
- A value function cannot `yield` (FN-2, SOURCE-1), with `yield.outside_source`.
- A parameter of a capability's type, and `endpoint<T>` in a native value function, are admitted (TIME-8, TYPE-12)
- A `const fn` parameter marked `ref` is `ref.position` (FN-16)
- A generic parameter of a value function that a call's place, or what the call writes, binds to a type that holds a window is `type.not_ordinary`; one given a window binds to the `list<V>` it holds (GEN-1, TYPE-11)
- In a hook, a source and a value function a `const` parameter is given a constant expression (`argument.constant`); in a graph, no connection (`connection.as_constant`)
- What a constant may be computed by may be written there: a call of a value function, a constructor and an `if`, of constants and of the enclosing function's own `const` parameters, their date and clock properties among them, `pick(closes.hour + 1)` (UNIT-13, TYPE-2; owner's answer O1 on #2233, #2414). It is evaluated as the program runs. One that fails whatever the call is made with is `constant.failure` at the argument (ERR-9), where this compiler evaluates it: `pick(4 // 0)`, and a field a constructor there is given, `Settings(width: 4 // 0)`. One that names a generic value parameter is judged so in each instance, in each part of it that is evaluated (GEN-7l). The base of a field, a part of a time or an index is still a named fixed value or such a read: `pick([1][0])` is refused. The pattern of a `format` is read where the program is compiled and takes none of these (FMT-1). Tested in `constant_parts`.
- A constant, generic value parameter, or enclosing `const` parameter can be read by field or at a constant index in a constant expression; an octet of a `bytes` is an `i64`, and a position of a tuple that a call computes is one of its entries (EXPR-7, #3211). An admitted read can serve as the base of the next read.
- A candidate must keep its operator's `const` parameter mark (`impl.parameter`). Calls in bodies follow FN-3 and FN-4.

lowering: done

- A value function with a body, each instance of a generic one and an HGL value candidate has its statements in `hgl_lower::code::Functions` (GEN-2, GEN-4, #3782). Tested in the golden `functions` and `tests/check.rs`.
- Graph and lifted inputs and the arguments held for a run retain the parameter's `const` mark, including on defaults (FN-6, EXPR-2). A `capture` or `map` parent reads that mark by the child's input position (ERR-7, MAP-1).

hgraph: partial

- During composition a constant expression that reads no parameter and supplies a `const` argument is evaluated with each `bytes` in one block (TYPE-24, #3005). This includes a default converted from a fixed list and a scalar native call that leaves out an argument. Tested by `constant_arguments`.
- Value calls and hooks use the same runtime scope (`bytes_in_blocks`). A fixed-list default converted to an unsized list in a value call still misses it (#3005).

hgl-rust: partial

- Writes scalar value functions and their concrete instances from lowered code, including checks, calls and local control flow. Typed leaves still block emission.
- A parameter, a result and a local hold a struct, a tuple, a list, a set, a dictionary or a nullable, each of any of these (#4683).
- Left: a `var` parameter, a result, an abstract struct, and a lifted call that takes or gives any of these.

## FN-2

analyser: done

- Each temporal function and temporal candidate is a graph or a node by the constructs its body holds, wherever it holds them; an `inject` of `global_state` alone makes no node
- A node's body is its declarations and then its hooks: any other statement is rejected, but in a source, which has its own shape (SOURCE-1)

hgl-rust: partial

- Emits a piece and wiring function from the lowered node interface for
  scalar nodes, including generic instances and nodes with no result.
- Written handlers emit supported scalar native operations and Boolean equality.
- Left: other interfaces, hooks, storage and non-scalar calls in handlers.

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
- Left: `atomic<V>?` is not written as a temporal value, constant or not, and a tuple's
  connection is not widened to a `T?` parameter (#2501).

hgl-rust: partial

- Before each graph call, wiring reports `graph.depth_limit` if 64 calls are
  active or the stack has grown by 1 MiB from the first active call (RUN-4).
  Child wiring shares both bounds. A completed call releases its slot.
  The generated test host reserves a 16 MiB stack. Tested in
  `wiring_bounds_active_graph_calls`, `large_graph_frames_stop_before_the_call_limit`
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
- Equal written scalar calls share by concrete declaration or instance, endpoints and scalar
  settings. Tested with equal calls and with differences in endpoint order
  and individual settings.
- A resultless node stays in the plan, including through a direct graph call
  whose result is unread. Its inputs stay live. An unused result-bearing node
  has no plan record (hgl_spec#643).
- Left: other node kinds, non-scalar configuration and ordinary values wired
  as constant connections.

## FN-4

analyser: partial

- The selected role decides the type of a written generic value argument (GEN-8, GEN-14a). Tested in `declaration_calls`.
- A temporal and a value definition may share a name
- A call in a graph takes the temporal definition of a pair when given a connection, and the value definition when all arguments are ordinary (FN-6, GEN-5)
- A temporal function name, or an anonymous function that captures a connection or calls a temporal function, selects the temporal definition (FN-17, GEN-6). A callable both roles admit directly leaves the choice to the other arguments. The selected definition checks its template's input types.
- A graph that passes a bound `const fn` parameter's result to a named pair uses the callback's actual inputs and captures to choose the role. The selected definition checks its own inputs and result uses once the callback binds. Only that definition and consumers of its actual result contribute nested generic applications, including through a forwarding graph (FN-6, FN-17, GEN-3).
- An invariant rejection at a bound callback's use is told at the call that fixes the binding and not repeated at a forwarding caller of it; a rejection only a caller's binding makes is told at that call.
- The selected definition checks the call's signature
- Nested anonymous callbacks given to pairs reuse phase checks across unread lexical locals, branches, and monotonic temporal probes, and skip redundant inner committed reads while probing a role so each callback is read a bounded number of times at arbitrary nesting depth. A referenced local whose category or type affects selection still keeps its actual phase and type. In a generic pair, an unresolved callback input leaves independent result and parameter-annotation evidence in declared argument order (GEN-2, FN-17).
- While the role of a pair is probed, an argument of an operator call in a callback is read in the place of each candidate, also where that place names the callback input whose type is still inferred. An operator call inside a constructor or a generic call can give another type there than alone, so the callback selects the candidates that it selects with its input type written (GEN-5, #4579). Left: an argument that itself holds an anonymous function keeps the type it has alone there (#4508).
- A call in value code takes the value definition. An eval's target takes the temporal definition where it exists.
- An operand whose type only its place says, such as a call whose candidates differ in their results, is read as the parameter it is given to, the value definition's first, to say whether the call has a connection (GEN-5, #666). The parameter's type can come from a written generic, or be the element type of a homogeneous pack (GEN-8, FN-8). In a generic pair it can also come from the type that the call's place expects of the result, as in `let v: i64 = same(made())`, through a pair in the operand too (GEN-2b, #2924). Tests: `written_selection`.

## FN-5

parser: done

- `const` is a modifier only where one is admitted

analyser: done

- `const(argument)` resolves as an ordinary call, by the usual naming and role rules

## FN-6

analyser: partial

- In a graph a value function or a value candidate called with a connection among its arguments gives a connection, and one called with ordinary values alone an ordinary value
- Each call records whether it is lifted: in a graph's body, of a value function or a value candidate that marks no parameter `var` (FN-15), given a connection; its arguments that are connections are the node's inputs, and the rest its configuration
- An outputless value helper used in composition with a connection is a sink.

lowering: partial

- Turns a value helper over connections into a lifted step: its connections are the node's inputs and the rest its configuration (`hgl_lower::wire::lifting`).
- Omitted configuration uses the selected parameter type, including for an empty list inherited from an operator and a tuple whose entries come from a bound type pack (GEN-6g, GEN-10d, UNIT-8, #3175).
- Left: a lifted call of a native that takes a function is reported (`LIFT_INSTANCE`).

hgraph: partial

- Wires a helper's temporal inputs and binds ordinary arguments and omitted defaults as
  configuration. Includes the value-function eval path.
- Ordinary positional packs, statement defaults and constant set or dictionary inputs work on supported schemas.
- An omitted `T?` whose default may fail, a result read as its `T?` or an ordinary
  nullable-returning value function, is evaluated where the graph is built and held as the
  `std::optional` it gives (EXPR-14, ERR-6).
- The node calls the instance that the call's own arguments select, also where a constant of the graph decides it, as the pattern of a `format` does (GEN-2, FMT-3, #745).
- So does a helper with no result, as a `debug_print` of connections that no graph candidate takes (DBG-1, #1570).
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- Scalar natives and concrete HGL functions lift over active inputs. Boolean
  packs admit each connected operand. Equal calls share the first site (FN-3).
- Omitted scalar defaults of lifted value functions run in their declaration
  scope during composition. A fault stops composition through nested calls.
  Omitted non-const temporal inputs still require a supported literal or a
  silent connection.
- After all required inputs are valid, missing connected inputs take their
  defaults in written argument order (EXPR-2, FN-11). Delayed admission and
  collection inputs remain unsupported.

## FN-7

analyser: partial

- A value function's `return`, arrow body and final expression are of its result type; a `return` with no value is rejected where a result is declared, and one with a value where none is; a function that declares a result, a graph included, returns on every path (`return.missing`), an `any` as any other type, though the typing of `any` is pending (TYPE-8)
- In a hook or a graph a `return` with no value is accepted where a result is declared (CTRL-14), and one with a value is of the result's type
- A call that gives no result reports `type.mismatch` where its value is required (GEN-1).
- No value of a type is a function: a call of one, `plus_one(x)()`, `[x][0]()` or `(1 + 2)()`, is `type.mismatch`
- Calling an `any` value is also `type.mismatch` (TYPE-8). A call gives its callee no literal type context, so `null()` and `[]()` report their literal context errors (TYPE-14, EXPR-9).
- The analyser checks an anonymous function's body with its written parameter and result types. A direct call supplies unwritten parameter types from its arguments and the unwritten result type from the call's context, or, where that expects none, from the body's value (FN-17c).
- A callback whose result the receiving type leaves open takes its result from the body. An empty collection, an unplaced null inside a tuple, or a generic call that needs a result type reports at that expression if the result remains incomplete. A nullable place alone leaves a bare result parameter open (FN-17c, GEN-2b, GEN-2c, EXPR-9, TYPE-14, GEN-8, #2453).
- With a callback result written `R?`, a null return leaves the other returns to decide `R`. A returned `if` with no `else` whose branch returns supplies the implicit null on the false path, whatever follows that branch's `return` (CTRL-5, #4425). A `return` whose value returns on every path says nothing of `R`. Nulls alone need a type from their place. Two null-only callbacks sharing the same open result report `null.context_type` once, at the first literal (FN-17c, CTRL-10, TYPE-14, ERR-9, #2479, tested in `analyser_values`).
- Where a body infers an anonymous function's result, a direct call's or a function argument's, every path gives a value or none does: an end it can reach is `return.missing`, and in value code a `return` with no value is `type.mismatch`, also where the result is written `any`; in a graph a bare `return` is accepted (CTRL-14). A `null` among the values makes the result a `T?` (CTRL-10). Alone it is `null.context_type` (TYPE-14).
- A graph's direct call that is given a connection checks the anonymous function as a `fn`: each parameter is a connection, so one given to a `const` parameter is `connection.as_constant` (FN-3).
- Left: a graph's direct call given ordinary values alone is still checked as value code (#2448).
- Composition returns remain pending. Accepting an anonymous function as an argument is tracked in [#362](https://github.com/hhenson/hgl-compiler/issues/362).
- A node's construct in an anonymous function of kind `fn`, a graph's direct call or one given where `fn(...)` is expected, is `node.in_composition` at its keyword (FN-17a). It is `node.in_value_function` in one of kind `const fn`.
- A direct call whose body gives no result is no value, in a graph too: its use as one is `type.mismatch` (`Callee::UnreadWithoutResult`).
- The returns that settle an unwritten result agree in any order: an integer literal is an `f64` beside one, and an `i64` is not (FN-17c, EXPR-5).
- An `assert` outside a test gives no value, so a body that ends in one is still `return.missing` (TST-3).

lowering: partial

- A written handler leaves after a publishing return. A bare return leaves without publishing (#3296).
- A value function's `return` is `Give`, with its value or none (#3782). Tested in the golden `functions` and `tests/check.rs`.
- Loops and switch arms in value functions also use `Give`. Calls in statement position use `Do`, which records whether to discard a result (#4426).
- Left: a `return` in a standalone typed block and the body of a function written in place stay typed.
- Lowers a graph's bindings, assignments and returns; a call standing alone can give a result that is ignored (`hgl_lower::wire`).

hgraph: partial

- Graph returns choose a connection, hook returns publish and exit the evaluation, and
  ordinary functions return values.
- A direct anonymous call in value code, `(fn(b) -> bool => true)(item)`, is
  closed by the analyser into its callee, with its captures (FN-14), and
  written as a private C++ helper, as a static function argument is: in a
  value function, a node's hook, a lambda a fixed receiver is given, each
  pass of a field loop (CTRL-12), nested, and in a generic function, placed
  in each instance (GEN-2) (#1884). A direct call in a hook is given the
  child it reads, `q.bid`, as an input of its own, where the hook has
  admitted it, and not the whole input, which `all_valid` alone admits
  (TIME-1). A child that its dictionary or unsized list may not hold is read
  in the body, where a failure or a null is the read's own (#2423). One
  waiting for pack inputs (CTRL-16) is not closed and is declined.
- A graph's direct call that is given a connection is composed as a `fn` is:
  each parameter is a connection, and an ordinary argument is wired as a
  constant (#1587).
- Left: a graph's direct call given ordinary values alone is declined (#2448).
- Left: C++ declines an early return inside an ordinary call argument (#985) and some temporal branch continuations (#986). The analyser also rejects a valued source return under the proposed SOURCE-4.

hgl-rust: partial

- A generated handler leaves on either form of return, including from a
  branch of a consumed `if`. Assignment to `out` continues.
- Left: general runtime function emission and graph return forms beyond the
  supported wiring steps.

## FN-8

parser: done

- Reads positional and named packs and the `for` and `without` parts of a pack declared for a function.

analyser: partial

- Packs have no defaults, including one written after a glued `>=` (LEX-17), and are not const. A fixed parameter after either pack reports `pack.order`. A named pack names a type pack of its declaration.
- Function and operator calls bind leftover positional and named arguments to their corresponding packs and check the known element type. The HIR keeps each argument's pack slot and position or source name.
- A value pack shared with a forwarding callback is checked against the reflected bounds (GEN-10, GEN-17). A short pack reports at the closing parenthesis and a long one at the first excess argument.
- A native value declaration can borrow a homogeneous positional pack or capture heterogeneous positional and named endpoint packs. Reflected keys and types describe the original payloads (TIME-9).
- A second positional pack or a second named pack in one declaration reports `pack.duplicate` at its parameter name. A pack declared for a function counts as both kinds.
- Positional and named captures of the same type pack require a callback parameter reflecting that pack. Independent captures report local `pack.shared_capture` (GEN-1).
- A dependent call matches the supplied arguments to the selected callback, excluding the parameters named by `without`. A defaulted parameter is reflected and contributes no argument unless supplied. An argument that matches no parameter left, or a generic value rejected in the call's braces (an exclusion given twice), is reported at the call alone; no instance is made, so its body reports nothing that follows (#1628). A mistyped exclusion also leaves a callback's bounded reflected pack unchecked: its cardinality (GEN-10) is checked once the exclusion is known (#1745). A callback argument that fails to read suppresses its reflected pack's `pack.cardinality`; an empty reflection from a callback that reads is still checked (#1762). A failed callback leaves the pack unknown, so a sibling parameter typed `Ps[key]` adds no `pack.name` (ERR-9, #495, #713).
- Candidate inference reads the default of a `without` parameter before projecting a reflected pack. A written exclusion overrides that default (GEN-8).
- An entry of the enclosing declaration's pack given on to another pack, `inner(n: args["n"])`, has its type in the instance, which resolves that pack (GEN-7, #686).
- An operator call gives each entry of a pack declared for its callback as the callback's call would. A named or anonymous function entry is read against the callback parameter its key reaches. An anonymous entry takes its input types and kind there, and its body can resolve an open result (FN-17c, #3106). A value entry of the wrong type is rejected where the instance gives it on (`type.mismatch`, FN-19). A plain generic function's call reads its entries alike (FN-17e condition 2, #1624). In an instance, a call that passes a function parameter on to an operator beside the pack selects by the inputs of the function given, also for each key of a loop over the pack (GEN-7, CTRL-16, #2721). Core's fixed-size `map` passes a function entry on whole through its private `at_position` (FN-17 below).

lowering: partial

- Gives the runtime slots of a native value call with packed inputs, and identifies an instance by its captured types and keys, and by the function where an entry is one given whole (FN-17, #2720). Such an entry takes no slot, and what it captures follows the declaration's parameters (`hgl_lower::instances`).
- Left: a `capture` of a native that takes a pack is reported (`CAPTURE_INSTANCE`).

hgraph: partial

- C++ writes a concrete parameter for each captured argument in value functions, nodes, graphs, and lifted calls.
- FN-19 describes how the body reads and forwards these entries.
- Left: the forms the `lowering` entry reports.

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

## FN-10

parser: done

- Where an arrow body ends
- List recovery preserves a named function starting on the next line.
- An operator around a bare lambda, `[!fn(x) => a<b, c>(d)]`, is refused, and the entry has no comparison fork (`Comparisons::entry_fork`, GEN-14, #4413). Test: `an_operator_around_a_lambda_is_no_argument`.

## FN-11

analyser: partial

- The analyser records a nullable connection read as T at the reader (ERR-12). Lifted input admission is applied at execution.

lowering: partial

- Says how each lifted connection supplies its argument (`hgl_lower::wire::lifting`).
- Whether an input admits null is asked of the type the call gives the parameter: a bare `T` given an `i64?` does (UNIT-8, #2322).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Uses default or null when a lifted input is invalid and gates required inputs. Wires
  an omitted optional input with no publication.
- A graph's `p == null` is `true`, and `p != null` is `false`, when the connection `p`, a
  nullable or a `result` (ERR-15), loses its value (#2584). The `result` may be the
  call itself, held by a `let` or relayed by a graph call (#2155).
- The helper is not called while a struct, a tuple, a fixed list or a window in
  an argument, however deep, is valid and not all valid (`hglrt::fn_admitted`,
  core's LIFT-11, #1608). A new failure of an argument is raised first (ERR-12,
  ERR-15), then every argument is asked, then defaults and values are bound.

hgl-rust: partial

- Lifted calls wait for a required window to reach its minimum. Window defaults remain open. (#4524)

## FN-12

analyser: partial

- A window's connection is given to a value function's parameter in composition as the `list<V>` it holds, which binds its generic parameters: the `T` of `list<T>` is V, and a bare `T` is `list<V>` (TYPE-11, FN-1); a `list<V>?` takes it too, "whatever its default or null contract" (FN-11). An operator's value candidate takes the window as its `list<V>` in the same way, and the candidate is lifted over it; a temporal candidate's `list<T>` takes no window, and a window whose V is not the list's element admits no candidate (#997)
- Lifting reads atomics as payloads and windows as lists at any depth outside a `delta`. A valid dictionary omits invalid entries. A valid window below its minimum holds the call back. Blocks and branches keep the connection until the call (GEN-5d, TYPE-9, TYPE-11). Tests in `lifted_callbacks`, `lifted_ties` and `demo.inner_values.hgl`.
- An unsized list parameter checks the elements of the held list. A fixed list of windows supplies a list of lists once all positions are ready. An earlier argument that fixed the parameter type still constrains the size (TYPE-10, GEN-2b). Tests in `fixed_list_candidates`.
- A lifted helper whose parameter takes the complete ordinary V of an `atomic<V>` is given the payload read whole, one invocation per publication (TYPE-9, #962); an operator's value candidate is lifted over the atomic the same way.

lowering: partial

- Says which lifted inputs can hold the call back while valid: a struct, a tuple, a fixed list or a window, or an unsized list or a dictionary that holds one (`hgl_lower::types::may_hold_back`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Lifts whole list, dictionary, struct, tuple and window reads using the input's
  eligibility for a whole read.
- Borrows a window for synchronous list readers, including captures of value callbacks
  (FN-14). A return that selects the source list takes ownership when that branch runs
  (FN-7, CTRL-6, CTRL-10).
- A partially valid tuple waits for the missing position even with a declared default. Nested fixed lists can be supplied whole.
- Left: whole reads of the forms TYPE-9 does not write.

hgl-rust: partial

- A lifted list parameter receives held values oldest first when the element has the same Rust type in the window and the function. Lifted `len` counts in place. Nested windows and converting fixed lists inside composite elements remain open (#4524).

## FN-13

lowering: done

- Lowering retains copies that must survive mutation, and passes stable ordinary
  arguments or local read-only data for the duration of the call.

## FN-14

analyser: done

- What an anonymous function may use from around it
- An enclosing `var` parameter follows the same capture rule as a `var` local (`name.captured`). An anonymous function may read a `let` holding the parameter's value.
- A value lambda in a hook captures a direct input as an endpoint when it passes it to an `endpoint<T>` parameter, including when a guard also asks about that input (TIME-9, #3190).
- A call's callee is read as any expression is, so an anonymous function chosen by an `if` or taken from a list reads the node's inputs where it is written (TIME-1)
- An endpoint operation in one is judged where the function is written, in a hook, an initialiser, a source, a value function, a graph or a test (TIME-9). `scheduled()` in one is always `scheduled.outside_node` (FN-9); the guards of TIME-4 and the phases of TIME-5 hold in it as around it

lowering: partial

- Choice lowering counts an anonymous function's captures as reads of the
  enclosing locals, including bindings from a preceding switch (UNIT-12, CTRL-6, #3444).
- Left: value code keeps the typed tree for the targets to write.

hgl-rust: partial

- An anonymous graph function takes the connections and the ordinary values that it captures after its parameters (#4736). Tests: `maps_tests`, `generated::maps`.
- Left: an anonymous value function over connections.

## FN-15

parser: done

- `var` before a parameter's name, a name and a type; no pack and no default is read after one

analyser: partial

- A `var` parameter is a `var` of its function's body
- A call gives it a place: a `var`, a `state` or a `cache`, or a field or an element of one; a `let`, any other parameter, an iteration binding and a constant are `binding.immutable`, and what is no place `argument.place`
- A struct proof preserves the place of the tested binding, so giving the refined binding to a `var` parameter reports `binding.immutable` (EXPR-34, #3079). Tests: `is_values.rejected`.
- No argument of such a call is a connection (`connection.as_constant`), and the function is no target of an eval (`eval.target`)
- A value candidate of an operator may declare one too, and the candidate a call resolves to says which of its arguments are places (GEN-6); one of a temporal function, a temporal candidate or an operator, or of a capability's type or `endpoint<T>`, is `parameter.var`
- It is not left out though its type is nullable (`argument.missing`)
- A place is of the parameter's type exactly: one of a type the parameter's only admits, an `i64` place for an `i64?` parameter or a struct's for its abstract parent's, is `type.mismatch`
- The call is held to what an assignment of the place is: a property of a native value or of a delta is `binding.immutable` (NATIVE-6, TYPE-16), and in a graph a `var` of an ordinary value in a branch selected at runtime is `binding.category` (CTRL-14)
- A native implementation part's `var` marks match its declaration's (NATIVE-2)

lowering: partial

- The copy rule gives a `var` parameter the place the call gives (`hgl_lower::copies`).
- A value call says which arguments are places, which are copies written back in the order of the parameters, and which are copies of a place it changes (`code::Pass`, #3713). Tested in `node_calls` and `tests/check.rs`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Passes `var` places by mutable reference and holds ordinary arguments independently of
  changes a call makes. Resolves a negative index after evaluating all arguments.
  Writeback checks the original position even if an earlier write resized the list (EXPR-7).
- Stages shared-root `var` arguments and unsized `list<bool>` elements through mutable
  local copies, writing each place back in parameter order on normal return and failure.
  So is a field of an abstract struct beside an argument that reads its local.
- Gives a dictionary's entry as `hglrt::entry_at`, which fails with
  `value.missing_key` where the key is not there; beside an argument that runs
  statements, the key is held and the entry taken at the call.
- Checks nullable receivers of a `var` argument after argument evaluation
  (GEN-20g). Tests include `examples.assignment_through`.
- Left: C++ declines a call that assigns a place inside an expression (#774).

## FN-16

parser: done

- `ref` before a parameter's name and before a declared function's result type, a token of the parameter or of the result; no `const`, `var` or `...` after it, and none on an anonymous function's parameter or result

analyser: partial

- `modified(out)` of a `ref` result is `out.tick_read`. A delta read of `out` or a child, or a removed-value read of a window child, reports `ref.read` alone. In `start` these operations report only the lifecycle error (TIME-5, TIME-7, TIME-9, #2325).
- The mark is recorded on the parameter and on the signature, and is no part of the type (`Parameter::reference`, `Signature::reference`): a caller, a graph among them, gives a `ref` parameter a connection of its type, and a `ref` result is a connection of its type
- A function fits a function type whether or not either marks its result `ref`, and the mark does not rank two function types (FN-17b, GEN-12). Where the type marks its result and the function does not, the function's own output is the connection
- A value function given where the program writes `fn(...)` fits an `atomic<S>` input as its S and a window input as its list, as a lifted call of it does (FN-17a, GEN-5d). Fixed inputs supply these held types even when another input awaits a graph instance (GEN-7a D1, `late_arguments`). A temporal function keeps the connection types. Left: a member of a collection given to `map`, `map(qty, orders)` over a `dict<str, atomic<Order>>`
- A mark on a value function, a value candidate, a graph, an operator, or a native implementation part that is a graph (`{}`) is `ref.position`; a node, a temporal candidate that is one, and a native temporal declaration with no body take it
- A mark on a `signal` parameter, `ref tick: signal` or one that may be left out, of any of them is `ref.position` too (with TYPE-12: "a signal has no payload to designate")
- A mark on a window parameter or a window result, one that may be left out among them, is `ref.position` too: "Nor does `ref` stand on a window"; a window inside what is marked, a struct's field, is not
- When a generic type or a pack member supplies that signal or window, the outer call that supplies it gets `ref.position` (GEN-7p, GEN-17, #3193).
- An assignment to a part of `out` of a `ref` result in a `when`, `out.bid = x`, `out[0] = x`, at any depth and compound, is `binding.immutable`: "A `ref` result designates one endpoint whole"; the place is named and not read, so no `ref.read` is reported beside it
- In a hook a `ref` parameter, a child of one and `out` of a `ref` result are endpoints: the endpoint operations take them, and a read of the value or the `delta_value` of any of them is `ref.read`, and so is the `removed_value` of a window that is a child of one; an atomic projection, an iteration, a comparison and a call that reads one among them
- A `return` to a `ref` result, and `out =` of one, names a temporal input of the node, `ref` or not, or a child of one: it is read as the designation it is (`EndpointOf`, `ChildEndpointOf`), of the result's type (EXPR-5), reads no payload and needs no admission; a value there is `type.mismatch`, and so is a source's `yield` to a `ref` result: a source has no temporal input to name (TIME-7: "A `ref` result takes no value")
- A native implementation part's parameter and result `ref` marks match its declaration's (NATIVE-2)

lowering: partial

- Says which inputs a `ref` result, or an `out =` of one, designates and how: a whole input or a child of it (`hgl_lower::nodes`).
- A whole `ref` parameter is sampled. An ordinary input and children of either kind are followed. Lowering lists each path once in first-use order, with the fixed list extent or the field and tuple path's type, and keeps each write's index or key (`hgl_lower::references::follow`, TIME-10).
- Finds split dictionary arguments that reach a `ref` reader directly, through a forwarding graph, through a structural child, or through another keyed split. This includes a node that returns the child by reference (`hgl_lower::references`, EXPR-7, MAP-2, #2061).
- Computes which captured inputs of a runtime selection may flow to a `ref` parameter or whole-parameter designation follower, tracking reference-preserving returns separately from value-route demand (child projections, fixed-list iterations under CTRL-15, nullable widenings under TYPE-14, and non-whole node designation followers) and identifying calls returning an input unchanged (`hgl_lower::references`, #2051).
- Computes the same for the inputs of a `capture`, the graph parameters that need both routes, and those a graph may return with their designation through any return, other than through a selection over a connection (`capture_references`, `graph_routes`, #2105).
- Uses the same expanded passes for reference forwarding, wire demand and returned inputs. Each pass has distinct locals and writes to outer variables. An empty pass sequence contributes no writes or returns to a temporal `if` or `switch` (CTRL-5, CTRL-14, CTRL-15, EXPR-3, EXPR-7, #3465).
- Matches an instance to its expansion by constant identity for float literals, including NaNs and signed zeros (GEN-13, UNIT-13, #3465).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Reference writes use the node’s first-use order for follower slots (`wide_reference_selector_keeps_field_slots`, #4829).
- Writes node `ref` inputs and results. A return can sample a ref-parameter designation,
  designate a whole ordinary input, or designate a child of an input, `ref` or not: a
  fixed-list position, a growing-list position, a dictionary entry, or a struct field or
  tuple position path. Nodes with a scheduler or an alarm can make these designations.
  An assignment to the whole `out` designates as a return does. An assignment to a part of
  `out` rejects during analysis.
- A keyed map preserves the selected split entry's designation for a `ref` reader
  of the entry, a nested dictionary entry or a path of tuple positions such as
  `items[0][1]` (MAP-2, EXPR-7, END-10, #2061). With explicit keys or an outer
  join, a missing split leaves the tuple position invalid. A node that returns
  that position by reference publishes a valid empty designation if the entry
  is absent, and also publishes one when the selected entry disappears. It
  follows the same path when the entry returns, without another handler
  invocation (MAP-8, TIME-7, TIME-10, #2166).
  Dictionary entries of list or structural struct type remain unsupported (TYPE-9).
- Preserves captured reference designations across parent `switch_` boundaries as
  `::hgraph::REF<S>` while keeping a value route beside it when the same input also needs
  a value route, keeping captured `var` bindings mutable, updating reference routes on
  rebinding, propagating them through aliases and calls returning an input unchanged, and passing both
  ports to a node's `*_refs_` helper when its `ref` result also follows a child of a
  `ref` parameter (#2051).
- Preserves a reference designation across a `capture` boundary as `::hgraph::REF<S>`,
  with a value port beside it where the call projects the input, and gives a graph that
  projects a parameter and passes it to a reference input a `*_refs_` form taking the
  designation separately. A graph that may return a parameter, unchanged behind a guard,
  through a wiring-time choice, an early return, an alias or another graph, has a
  `*_refs_` form returning the value and designation; a caller holding the designation
  calls it whatever its own use of the result (CTRL-1, CTRL-5, ERR-7, FN-20, #2105).
  An anonymous function has one call, and is written in the form that call needs (#2120).
  A graph that gives a parameter to a reference input and to an ordinary reader, and
  projects nothing, has no second form: a caller with both routes gives it one port
  with the value's ticks, which leads to the designation (`hglrt::CrossedPort`, #2111).
- Preserves the designation of an argument given whole to a `map`, and of a connection
  captured by the callback of a `map` or an ordered `reduce`, with a value port beside it
  where the callback projects it (MAP-2, RED-5, FN-14, #2052, #2120).
- Left: C++ declines a child below a list position or a dictionary entry, `rows[idx].value` of a `list<Row>`, with `target.unsupported`.
  Widening `ref T` to `ref T?` fails in hgraph.

hgl-rust: partial

- A hand-wired node can name a dictionary key or a position before it
  exists. A relay can keep the current entry until it expires (#3860).
- General field designations and generated code remain open.

## FN-17

parser: partial

- Function types in parameter positions parse fixed inputs and the pack syntax, a result type and the optional `const fn` phase. Explicit generic function references are read as arguments, including a braced configuration entry (EXPR-10).
- Elsewhere a reference needs an attached `<`, a complete argument list and no following call or comparison operand (FN-17d, GEN-14). Directly inside an angle list, `>` closes the list (GEN-14c). A possible operand on the next line continues a comparison. A blank line separates it where line breaks count (LEX-5).
- References followed by a possible operand, including `scale<i64> - 1` and a name on the next line, still use comparison diagnostics (hgl-compiler#1703).

analyser: partial

- A written anonymous function takes its instance identity from its module or part and its order among anonymous functions in that file. Calls it specializes use source declaration identities, keeping generated names stable across unrelated Core edits.
- The declaration rejects a non-function, a required configuration parameter or a fixed mismatch in phase, inputs, names or result. A written generic prefix fixes the corresponding types. The known parts of inputs and results must agree on one set of generic arguments. A parameter with no inference source needs a written argument or a usable default. The declaration and instance resolve defaults together after inference, in either declaration order. A cycle alone supplies no value. A default that fails for fixed arguments is reported at the reference (GEN-1b, GEN-2d, GEN-7a, GEN-8c, #3115).
- An open pack preserves the shape of its enclosing collection. Repeated tuple captures must agree and fit the pack bounds. Each captured type constrains its position in a value pack. The analyser checks member lookups in inputs and results once the pack and key are known (FN-8, GEN-10c, GEN-10d, GEN-17b, #3115).
- A callback can return a tuple through an `if` or separate `switch` returns. A shared outer width survives when only one branch spells out a nested tuple. The fixed positions type empty lists while the other entries determine the pack. A lifted reference uses its held inputs and written generic arguments to find the width (CTRL-6, CTRL-10, GEN-10, tests in `pack_replay.rs`).
- A callback that names a pack an earlier tuple settled still decides another pack it names, in an input or in its result, before a later argument does. The types the function type fixes beside that pack still give a generic function its arguments (GEN-2, FN-17d, #2100). A bare generic function or candidate that is lifted infers from the list it reads a window as (GEN-5d, FN-17a, #2480).
- A graph instance expands settled tuple packs before selecting a callback, including a partially specialised operator, and holds a function whose type was already known to the settled pack (#2103). Callback results can supply an empty list’s element type or an earlier callback’s input. The instance retries in parameter order. Captures keep their evaluation order without shifting written arguments (FN-17a, FN-17b, FN-17d, FN-18, EXPR-9, GEN-2, GEN-7, GEN-8, GEN-10, GEN-17b, #3115).
- An operator given where no candidate fits the function type reports `operator.no_candidate`, and one of which several fit equally `operator.ambiguous`, both where it is given. In a generic body so does one that the `requires` makes no candidate known for. A function that does not fit, and a written reference whose own type does not, stay `type.mismatch` (GEN-5, GEN-7b, #1292).
- An ordinary function supplied with options reports `function.argument`. A mismatch in a fixed unnamed input identifies the argument by position (#2325).
- Check the fixed template's phase, input names and input and result types. A value target may lift in a temporal template. An anonymous body's phase comes from the accepting template (FN-7).
- A function type may reflect a named pack `...{Ps}` (GEN-17). A positional pack `...T` in a function type reports `pack.function_type` at the ellipsis. Callable declarations may still declare positional packs (FN-8).
- When a graph instance completes a call's parameter types, an anonymous callback takes the completed template in its lexical scope. Its synthesized capture inputs are separate from the written arguments (GEN-2).
- Match a declared function or an operator's selected candidate, infer generic types in either direction, and accept explicit generic arguments on function and operator references. An operator reference uses the public signature, with the written arguments and the template together resolving its generic parameters. Static parameters may be called or passed onward. They hold no runtime value.
- A named operator call reads a fixed callback against each candidate's function template, including when only the candidate declares the option. The other arguments can resolve its input types, its template sets an anonymous callback's phase, and the supplied function can resolve its result type (GEN-2, GEN-6).
- An anonymous function given where an operator's function type reflects a pack has the kind of the candidate's parameter, not the operator's: `const fn(...{Ps})` in a value candidate takes one in value code. Where the candidates differ, each reads it as its own kind (FN-17a, GEN-6j, #2714).
- In a generic body, an operator given to a parameter whose function type names a generic parameter of the body is admitted where one candidate takes every type, where a requirement states the call, or where each type a membership lists selects one candidate. Each instance selects its own (GEN-7b, GEN-7e, #2317).
- Left: such an operator where the receiver asks a law of it or takes a reflected pack, and a stated requirement for a graph's `fn` type.
- A function type written with no result accepts only a callback with no result. A result-only generic accepts that callback and binds its result to none (GEN-1). It does for an operator whose selected candidate gives none, bare or with its arguments written.
- Where the call leaves an input of the function type open, an operator, an anonymous function and a generic function given bare each report `generic.unresolved` (FN-17d). A candidate's callbacks bind its parameters in declared order, whatever order the call names them in (GEN-2). The function type's inputs are solved to a fixed point, so a later one settles the tuple of packs an earlier one could not split (GEN-3, GEN-10).
- A function given as an argument is checked as the instance its configuration's defaults make, where it is given: a format pattern among them (FN-18, FMT-4).
- An anonymous callback is read against the result type its template already knows, including one a candidate supplies or a later argument resolves (GEN-2, GEN-6). With an unresolved result-only generic and no written result, its arrow or block body supplies a value type or no result.
- Applies the proposed plain-parameter restriction to fixed inputs of plain functions and operator candidates. A candidate-only callback takes its template from that candidate's named or positional option. A braced option uses the parameter role in each candidate's signature (EXPR-10). Keeps the remaining callback slots in declared order with their modes, defaults and pack shape.
- A reflected operator callback selects from the resolved parameter types, including the dependent arguments. With no resolved parameter type, it reports `generic.unresolved` even for a lone candidate (FN-17). An operator that declares no parameter leaves the reflected pack empty; its parameter types select nothing, and the receiver's requirement on the result selects the candidate alone, ambiguity among satisfying results included (GEN-3, GEN-5).
- A bare operator or generic function takes its reflected input evidence from positive memberships and equalities of the enclosing declaration (GEN-3). Those readings must agree with the known types of the call and the callback's signature, including a candidate's signature for an operator. Ordinary forwarding supplies the actual argument types.
- A written operator reference binds its supplied generic arguments first. For a partially written reference, the enclosing dependent call's input alternatives and requirements constrain the callback before its candidates are ranked (GEN-3, GEN-5). Requirement trials use the candidate result, the reflected packs, already bound generic arguments, and laws of static arguments resolved at the trial's types, including in defaults (GEN-18). Candidates whose requirements hold take precedence over those still needing evidence, including when their reflected input types are identical (GEN-7). The enclosing call keeps its actual argument types, including split inputs given to `map` (MAP-2).
- An operator reference that writes the types of a pack has them in an input that spreads it: `k<i64, i64>` for `xs: tuple<...Ts>` is given where `const fn(tuple<i64, i64>) -> bool` is asked (GEN-8b, GEN-10, #2478).
- A reflected anonymous parameter beyond the fixed template needs a written type. This also applies when only a candidate supplies the reflected template. Arguments of a homogeneous callback pack can determine its generic element type.
- A named callback's `requires` is tested once its own input and result types are whole, though the template's result is still open, as `R` in `const fn(...{Ps}) -> R` (GEN-3).
- A call through a function parameter gives arguments by position or by a name written in its template (FN-17).
- A function's or an operator's name read as an ordinary value, anywhere but as a callee or the argument of a parameter that takes a function, reports `function.value` where it is written. Explicit generic references follow the same rule, including in parentheses and through dependent packs (EXPR-1, FN-8). An operand of a call not read, or of a parameter whose type was rejected, is left unread (FN-17).
- An anonymous function read as an ordinary value reports `function.value` where it is written, a result, an entry, an operand and a branch among them. The direct call and the argument of a parameter that takes a function accept one (FN-7, #2305). A `let`, a `var`, a `state` and a `cache` with no written type give it no context, so each rejects one too; its body is still checked, and a later use of the local adds no report (ERR-9, #2445).
- A function given in a pack declared for a callback goes to the callback parameter its key reaches (FN-8). If that parameter takes a function, the entry is checked against its function type and takes that type. If not, the entry reports `function.value`.
- A pack selection passes a whole function argument on to its matched parameter (hgl_spec#406). Core's private `at_position<P>(arg, at)` is selected by the compiler, keyed to that declaration: an argument of type `P` is passed on whole (a function as the function the call fixed, checked at the parameter it reaches), and a `list<P, N>` is read at `at`, an `i64`. Where `P` is a `T?`, a `T` and a `list<T, N>` are selected alike, as the `T`, which the parameter it reaches widens (MAP-2, TYPE-14, #1564). A whole argument reads no entry, so its `at` is held only to the type core declares, with the call's generic arguments in place: a key of any known type where that is generic, not a `null`, a `[]` or a function (#2719). A program's own `at_position` is an ordinary operator; FN-17 still rejects its candidate returning a function. FN-17 pinned carries the sentence (hgl_spec#406).

lowering: partial

- Gives the hidden inputs an instance's function argument takes, and the lowered specializations a child reaches (`hgl_lower::nodes`, `selection`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A static target specializes the called body. The hgraph target emits ordinary value helpers and composed graph calls; anonymous functions carry their permitted lexical captures as inputs.
- A resultless specialization emits its callback invocation and side effects without a result port (GEN-7).
- An anonymous target's identity also carries the normalized const inputs of its enclosing instance when those inputs determined its code (FN-1, FMT-3).
- The hgraph target bounds the size and structural depth of the bodies it copies when specializing static callable arguments, including each use of a named or anonymous target and the body of an anonymous target. It allows 200,000 copied nodes per request and 2,000,000 across all instances in one pass. It also bounds deeper requests of one declaration along a call chain. Exceeding a limit reports the request as unsupported.
- The hgraph target specializes reflected templates by the static callback and the dependent argument shape.
- An endpoint operation on an input that a value callback captures asks the caller's endpoint, and a read it guards waits for the answer (FN-14, TIME-9, #397).
- A value callback that reads one admitted child of an input, or of an entry of a pack, captures the input's endpoint and reads that child alone: its siblings can have no value yet (FN-14, TIME-1, #4425).

hgl-rust: partial

- A call of an anonymous graph function, that of a `map` among them, is a Rust function of its own in that of the graph (#4736). A named function is given to a `map` as its call.
- Left: a function specialized with a callable argument, and an anonymous value function over connections.

## FN-18

parser: partial

- The `order_statement` alternative of `configuration_entry` remains under GEN-45 (#4735).
- Reads configuration parameters in braces before the parentheses of functions, operators, candidates and native declarations.

analyser: partial

- Before forwarding a pack, braces reserve no positional slots (EXPR-10). Only declarations in the same test scope can form a pair (TST-2). Tested in `declaration_calls`.
- Binds configuration only by name in the braces. Checks defaults, missing and misplaced arguments, naming conflicts, and forbidden parameter modes. An entry the list recovered, such as a pack's ellipsis, keeps its origin and its `ref`, `var` or pack report.
- Holds omitted operator configuration defaults to the selected candidate's parameter types in the operator's defining scope (GEN-6, UNIT-7, UNIT-8).
- Fits supplied configuration of a required operator call to the selected candidate's parameters when instantiating the caller (GEN-16, EXPR-5).
- Configuration and named generic options go in braces when a dependent pack takes the callback's arguments in parentheses (FN-8). A name or a position written after the callback is the callback's own, also where the declaration has a parameter of that name or one still to fill. One still to fill that must be given is `argument.missing`, also where the call gives a pack on: no entry can reach it, so a function's call is rejected where it is written, before any instance (FN-19b, #2782); one of a pair called in composition only where neither definition is given it (FN-4). The braces give it.
- A callback can have defaulted configuration. Its function type and reflected pack omit those slots.
- Supplied configuration keeps its parameter slots in the written order (`call_inputs::runtime_arguments`).

hgraph: done

- Passes scalar configuration to value functions, hooks and value candidates, connected configuration to temporal declarations where their own parameter rules admit it (EXPR-14), and a static function parameter's callback defaults (FN-17). A function takes the parameters of its braces first. Tests: `collection_operations::configuration_stands_in_its_parameters_slots`, `unlisted_natives::a_function_takes_its_braces_first`.

## FN-19

parser: partial

- Reads a pack spread among ordinary call arguments.
- Reads a pack comprehension as a primary expression.

analyser: partial

- In a node hook a whole temporal pack forwards borrowed views to endpoint parameters. A matched ordinary value slot requires the corresponding input read guard, and takes the entry's payload, a window's list and an atomic's value, as an index of the pack does, in a function's and an operator's call. Each entry is read by its own key and the input's own type, which the spread carries, so a guard on one entry proves only that entry (FN-12, TIME-4, TYPE-9, TYPE-11; `values/pack_entries.rs`, tested in `tests/analyser/temporal_bodies.rs`).

- Reads a parameter pack entry by a constant name or position. In a pack declared by position (`...T` or `...Ts`), a position below zero counts from the end; braced (`...{...}`) and loop-constructed packs take keys as written (GEN-17a, #2934). The instance supplies the entry type. A missing key reports `pack.name` using its written spelling, with an instantiated generic parameter shown as the value supplied (GEN-17, UNIT-13).
- A selected pack-key branch can read the entry's value and its member type. A projection in an untaken branch does not ask for the key (CTRL-16, GEN-17).
- In a hook, the entry follows ordinary input admission and lifecycle rules (TIME-1, TIME-4, TIME-5) and reads the whole payload of an atomic or the list held by a window (TYPE-9, TYPE-11). A homogeneous pack loop uses the declared endpoint type to decide admission, including when an atomic holds a struct, tuple or fixed list.
- A direct temporal entry is named by its constant key in `valid`, `modified`, `all_valid`, `is_active`, `delta_value` and `last_modified`. An alias keeps the entry's origin and key. A delta uses that entry's type and admission, and its timestamp can be read while the entry is invalid (TIME-4, TIME-9, END-3, END-6).
- A checked whole read from a window, an unsized list or a dictionary takes the result or nullable form of its place, written as a bare argument or in parentheses (ERR-14, ERR-15).
- An expansion that reads an entry the hook does not admit names that entry, `items[1]` (TIME-1, TIME-4).
- A child of a structural pack entry uses the ordinary child admission check. For a heterogeneous pack, the fitted entry supplies the child's shape (GEN-7, TIME-9). The declaration checks entry admission unless a guard on a child of that entry dominates the projection, in which case the fitted body checks the child's admission (TIME-1, TIME-4).
- The instance resolves the key of a deferred `all_valid` guard before judging a read of an immediate child of the entry (GEN-7, TIME-1).
- Reads an entry by the name of a constant range in each of its passes (CTRL-16, #1277). Keeps an entry read pending when its constant key needs a module constant the compiler has not evaluated (UNIT-13). C++ declines the pending read.
- Resolves spreads of parameter packs when the enclosing callable is instantiated. Written arguments bind first, then named entries, then positional entries fill the remaining parameter slots in order.
- Equal outside calls can reuse a completed forwarding walk. Each discovered instance still carries the path from its own outside call (GEN-7p). The unit tests in `values/forwarding_walk.rs` count repeated visits and check the reports at two equal failing calls.
- A `const` parameter written among a forwarding call's arguments is followed into the instance with the call's entries, and is an input of the instance only where its body reads it at compile time (FN-1, FMT-3). A forwarding body that comes back on its own path with other entries takes the parameter as read there (GEN-13). What a function parameter is given goes to a plain parameter of its template and is no compile-time read (FN-17). A conditional input past the 64 KiB text budget ends the analyser's walk; lowering treats it as before.
- Checks function, operator and static callback arguments with the ordinary call diagnostics (EXPR-2) and uses the names written by a callback template (FN-17).
- A forwarded name that binds a generic value parameter or a selecting operator option reports `generic.argument_constant` at the runtime entry (GEN-6, GEN-8). Generic value names take priority over a callee's ordinary named pack.
- Follows concrete calls in parameter and field defaults and anonymous bodies. Struct fields bind by name, and positional entries reject (TYPE-5). An enum constructor with a spread reports the argument during analysis (TYPE-7).
- The forwarding validation walk memoizes typed callable source graphs, retaining generic, constant, pack, selected-target and capture contexts. Repeated runtime copies of the same checked callback graph add no type obligation; the complete callable HIR remains available to later stages (GEN-7, FN-14/17).
- Checks where a pack comprehension is held and requires its iterable to name a type pack's keys. At the declaration it checks condition chains for runtime bindings, including those read through projections and through call arguments, assignments to the iteration key, and ordinary reads of a type pack or callback. In an instance an inline computed spread visits the concrete keys, reads only each selected branch, and omits keys whose chain selects no entry (GEN-7, CTRL-16).
- A direct guard or an `else if` in a computed spread resolves `type(items[k])` separately for each key before selecting arguments (FN-19, CTRL-16, TYPE-18). Tests include `instances` and `is_tests.conditions`.
- A guard that reads a runtime binding rejects with `type.mismatch` in a spread or a `let` comprehension. When the guard contains a conditional, only its selected arm contributes to the guard's value. Selection that needs the key waits for the concrete pass (FN-19, CTRL-16, tested in `reflected_packs.rs`). Every other part counts, whether or not the value uses it: each entry of a literal, each statement of a block and the value it stores, what selects the place it stores to (`q[c] = false`), a loop, a `switch`, the value an `is` tests or an `as` casts, and the body of an anonymous function that the guard calls, where the arguments it is given select an `if` as the key does. An `if` whose condition is not evaluated counts when both arms read a runtime binding (FN-1, #4387, tested in `pack_key_loops.rs`).
- FN-19a.2–3, FN-1: a guard can call a value function with omitted defaults (UNIT-8), read a constant parameter, evaluate a block or index a literal. A callback in the guard binds ordinary arguments past configuration slots (FN-17, FN-18). The instance checks the selected entry against its destination. A false guard with no further arm leaves the key out (CTRL-16, #4776, tested in `pack_key_loops.rs`).
- A standalone `for key in arg_keys(Ps)` is read the same way: the iterable names a type pack, and each instance unrolls one pass per key in the pack's order, with the key as its constant and `Ps[key]` as the member type (GEN-7, GEN-17).
- Reads a declared function's written arguments, including its configuration, through their parameter types before the computed entries are known.
- Keeps the compile-time key comparison in anonymous bodies that capture a concrete key. A key differs from a constant of the other kind (FN-14, GEN-17).
- A computed entry has the type of its own pass (FN-19). The receiving parameter does not give a type to a bare implied enum member, `null`, or an empty sequence, and it does not widen an `i64` literal entry to `f64`.
- A `let` can name an existing pack or keep the selected entries of a comprehension. Both forms preserve their keys and support indexing and spreading. A pack name in an ordinary value expression rejects.
- A slice of a pack declared by position, `xs[1:]`, is the pack of the entries taken, their keys counted from 0; it calls nothing, and a `let` can name it (FN-19d). Its ends and its step are constants. It is spread, indexed, iterated and sliced again as a pack is, and in a hook it lends its inputs and reads none: an entry is admitted as the parameter pack's own is, by either name, and a loop over the slice needs the entries it takes and no other (TIME-4). A guard by one name and a guard by the other, on the two sides of an `||`, admit the entry or the child of it that both name, or that one names and the other has under an `all_valid` (GEN-7a, TIME-1). The instance determines the entry. For a pack of one type, the guards and the read must agree on each known child position at one set of lengths. Fitting checks the positions that depend on a generic argument. A child read through a slice needs a guard on that child, and one read whole its own `all_valid` (TIME-1). `xs[::-1]` is spread and iterated from the last. Any other pack has no slice (`type.mismatch`). Unit: `values/pack_slices`. Tests: `pack_slices`.
- A homogeneous positional parameter pack can be iterated in value code and in a node hook. In composition its fitted number of entries makes a fixed loop, with one pass per connection (CTRL-15).

lowering: partial

- A fitted pack supplies separate ports, in argument order, to the passes of a loop with a temporal return (`hgl_lower::each`). Demand for a returned item reaches its fitted input slot for both references and projections (FN-16, EXPR-7, #3465).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Lowers forwarded entries and constant-key reads from the same fitted pack input slots, including captured values and connections. The SDK cases also exercise operator selection, static callbacks and constructors.
- Lowers the concrete arguments of an inline computed spread. An anonymous body is specialized for the enclosing pack keys even when each pass supplies a value of the same type. The SDK cases also cover mixed entry types, named and positional keys, selected nested conditions, and written pack-member types.
- Stores each computed entry once where its `let` runs. Bindings of an existing pack reuse the same entries. SDK cases cover all four forwarding examples, constructor fields, reuse, and a fixed graph loop that carries a connection binding.
- Left: A computed spread can be declined when its pass condition depends on a constant computed by a value function (#240, CTRL-16). A condition that reads an ordinary runtime parameter rejects during analysis.

## FN-20

parser: done

- A function's and an `impl` candidate's `expect` lines, any number, after the signature and its `requires`. `expect` begins a clause only there and is an identifier elsewhere (LEX-10). A line with no `raises` and code is `syntax.expected_token`, and so is a line on an operator's or a native declaration (`grammar/items.rs`, tested in `tests/rules.rs`).

analyser: partial

- Reads each line where the declaration is: the condition is a `bool` of the parameters, the configuration, the generic value parameters, constants and calls on them. A graph's condition that reads a connection anywhere, a block's statement included, is `connection.as_constant`. A node's condition is no hook: it reads an input's value as a hook does (a window as its list, a `signal` as no payload), a pack's entry too, by index, by spread and in a loop (FN-12, FN-19), a read of a `ref` parameter or a child of one is `ref.read` (`type(low)` reads nothing), and an endpoint operation, including `scheduled()`, is `endpoint.argument`. A value function that gives a `result<U, E>` whose E is not `error`, `any` included, takes no line (`result.propagation_type`); a generic E is judged in each instance (below). The code is an accepted code of the module (`error_code.unknown`, ERR-16) (`values/expectations.rs`, tested in `expectations.rs`).
- Reads the lines again in each instance of a generic declaration, with its types and inputs, and places them as its body is placed (GEN-2): a call a membership authorises with the candidate the instance selects, a requirement's call with its answer and the type that gives (GEN-7, GEN-16), a generic value as its constant (GEN-13), a pattern that depends on a generic argument (FMT-3), the captures of a function given for a parameter as parameters (FN-17), and a pack's entries, read or given on whether or not the body reads them, as parameters of their own under the body's names (FN-8, FN-19). A `const` parameter a line reads as a pattern is a compile-time input as one the body reads is (FMT-3). A statement whose value is discarded, a resultless call or a pack loop's passes, needs no type. What the instance decides is judged wherever it is made, by the checks or by a target, and reported at each call outside every instance that makes it, through a relay any number of such calls share too, the failing expression and each call between them related (GEN-7p): `operator.no_candidate` (GEN-7 I3), `result.propagation_type` for a generic `result<U, E>` whose E is not `error`, and `switch.duplicate_label` (CTRL-6). A line that calls what each instance answers, a requirement's operation or a call each instance selects, with a result or none, in a directly invoked anonymous function too, leaves it to the instances (GEN-7 I1 to I3), so `hgl check` makes and judges each instance a call of the declaration asks for, a graph's and a node's too (`instance.rs`, `values.rs`, `values/expectations.rs`, `monomorphise.rs`, `pack_slots.rs`, tested in `expectations.rs` and in the hgraph target's `tests/emit/expectations.rs`).
- A return from the enclosing function inside a condition is `type.mismatch`, including an early return on one branch. A parameter declared `var` is read-only in the condition (`binding.immutable`). A block can bind local values and give a `bool` as its final expression (tested in `expectations.rs`).
- A line with no `raises` or no code is the parser's report alone: the analyser reads the missing code as a gap (`body/build/declarations.rs`, tested in `tests/analyser/expectations.rs`).
- `hgl check` follows the calls of a line as it follows a body's (GEN-7, #1915): the instance only a line asks for is made, and a fault in it is told at the line's call or at the call that makes the line's own instance (GEN-7p). It reads an instance's lines for what only they leave to it: a generic `result<U, E>`'s `result.propagation_type`, a generic value's `switch.duplicate_label` (CTRL-6), a dependent pattern (FMT-3) or index (GEN-21), and a pack read or given on (FN-19). A store key that a generic helper of a line uses is compared with its other uses (TIME-12). Tested in `tests/analyser/expectations.rs`.
- In a generic declaration, a call of a line that takes nothing of the generic parameters is judged where it is written (GEN-7a).
- A non-const temporal input in braces follows the same omission rule as one
  in parentheses (FN-18, UNIT-8). Tested in `expected_calls`.
- Rejects a call by name or by symbol whose compile-time constants make a line false: `constraint`, with the listed code, at the call, the first false line in written order, its condition and its place in the report. A default that is a value counts as given; an optional temporal input left out, or given the `null` that leaves it out, does not. A call in a generic body is judged there where its callee and constants are known (GEN-7 D1), and else in each instance, at the call outside it that makes it (I2, I8). A line that needs a provider (NATIVE-7), whose evaluation fails (ERR-9) or that reads what the call gives no constant rejects nothing (`expected_calls.rs`, tested in `tests/analyser/expected_calls.rs`).
- An open capture or forwarded callable leaves its line without a constant value. So does calling a supplied native callback that requires a provider, through any number of helpers. One that the helpers only hand on, and none calls, asks no provider (NATIVE-7). Later lines are still checked. A condition can run a supplied HGL value function or closed lambda with the arguments the condition gives it. A lambda that a helper writes keeps the functions that helper was given (FN-14). A callback takes its configuration defaults separately from its ordinary arguments. A supplied argument skips its default, including when a helper supplies a fixed input of the callback template (FN-17, FN-18, UNIT-8, #4477). Core’s `len` still returns an `i64` through a callback (COLL-1).
- A condition is evaluated by the bounded reader of `known_constants.rs`: core's symbols on scalars, `==` and `!=` of enum members and with `null`, `len` of a list, set, dictionary or `str`, fields and entries, and value functions written in HGL, as their instance has them (GEN-7) and with the defaults the call leaves out (UNIT-8), with their locals, assignments, `if`, `switch`, `for` over a range, list, set or dictionary (CTRL-12), `while` and `return`. A recursive function, or several that call each other, run until they end (UNIT-13). A default that a generic argument makes concrete is judged at the call or constructor that leaves the argument out (GEN-7 I8, TYPE-5).
- Left (#4273): a condition this reader does not run is a guard as the program runs. No later line of the call is judged then, as the code of the first false line is the one to report: a recursion past the reader's 64 nested expressions (some twenty calls), one that calls another instance of itself (GEN-13), a result raised or read, iteration and `len` with projected keys (TYPE-25), the order of two dates or times, any other native of core, a pack's entry, and more than 65536 steps. A literal that names a zone is left to the run's provider (LEX-12).

lowering: partial

- Gives an instance's `expect` lines with its arguments in place, and stores each node check with its inputs, empty for a start check (`hgl_lower::nodes::Check`).
- A value function's lines have their conditions lowered, with the function's own way to fail (`hgl_lower::code::Check`, `Raises`, ERR-5, #3782). Tested in the golden `functions` and `tests/check.rs`. Those of a node, a source and a graph stay typed.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- hgraph writes each line as a guard, in the order written, whose false condition raises its code with the message `expect` and the condition as written, at the line: a value function's before its body, at each call and so at each evaluation of its lifted call; one that gives `result<U, error>` returns the error as its `err(...)`; a graph's at the top of `compose`, where it is built, one in a temporal branch that is never selected among them (FN-3, #2429); a source's, and a node's that reads no input, in `start` after the state and caches are initialised and before the hook's own statements; a node's that reads an input in `eval` before the first `when`, after active-`ref` startup callback filtering (TIME-3, TIME-10, #2050), which a start-cycle initial designation passes through the designation prologue and failure-watched wake guards too (#2098), where each input it reads is valid, and one with children is `all_valid` where it is a struct, a tuple, a fixed list or a window, and holds no such child, however deep, that is valid and not all valid (`hglrt/admitted.h`, `fn_admitted`, core's LIFT-11). The line then reads each input's value whole, as a lifted argument is passed (FN-12), an input given through a reader (a `result`, or a nullable for a required parameter) converted once by it (ERR-12, ERR-15): a key the dictionary does not hold fails with `value.missing_key`, and a position of an unsized list that holds no value does not hold the line back but is read as TIME-1's table has it: NaN for an `f64`, null for a `T?`, and for any other element type the whole read fails with `value.unset_read`. A condition's grouping is kept in the message (EXPR-1), its block's bindings follow the copy rule (EXPR-3), and a contextual failure in a result function's condition is its `err` (ERR-5). Such a line subscribes to nothing, and node-wide validity counts it by the inputs it reads, the inputs a function it calls captures among them (TIME-4, FN-17, `hgl_lower::nodes::Input::required`). A condition's calls are finished as a body's are, callback captures given as arguments, and asked for instances (`values.rs`, `monomorphise`). An instance of a generic declaration, and one written by instance for a function or pack parameter, writes its lines with its arguments in place, in a value function, a node, a graph and a source (GEN-2, FN-17, FN-8, #1871) (`emit/expectations.rs`, tested in `tests/emit/expectations.rs` and on the SDK in `hgl_cli`'s `hgraph/fixtures/calls_and_types/audit.expect_instances.hgl`).
- A condition may call a native value function of the program's own that has a provider (NATIVE-7, tested on the SDK in `hgl_cli`'s `hgraph/providers.rs`).
- Left: an instance whose line does not read in it is declined (`EXPECT_INSTANCE`), so no line is left unchecked; the analyser reports why. A condition that calls a native with no provider runs nowhere (NATIVE-7, #519).

hgl-rust: partial

- A failed value function check reports its code, place and `expect` with the
  written condition, including on a lifted call. Tested in
  `a_lifted_expect_reports_the_condition` and `a_value_fault_reports_the_expectation`.
- Left: checks on graph and node declarations and result-valued functions.

## FN-21

analyser: done

- Proposed: a parameter written by a function type is plain and rejects a function marking `var`, `const` or `ref` at that position with `type/type.mismatch`. A candidate marking one there is none for an operator given bare (`values/function_arguments.rs`, tested in `reflected_callbacks.rs`). Named packs retain `FN-17` reflection.

## FN-22

analyser: planned

- Proposed: selects the unique best `requires` alternatives for argument-to-parameter relationships compatible with the function type and known types.

## FN-23

analyser: planned

- Proposed: allows a less specific `requires` alternative to select a candidate or resolve a generic when a more specific one contradicts known input or result types.

## FN-24

analyser: planned

- Proposed: two anonymous functions written separately are two functions where FN-3 compares calls (#2033).
