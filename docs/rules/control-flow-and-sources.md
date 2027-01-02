# Control flow and sources

`control-flow-and-sources.md`

## CTRL-1

analyser: done

- In a graph an `if` is told apart by its condition: an ordinary `bool` composes one branch, a connection selects a child graph at runtime; in a value function and a hook it is ordinary control flow.

## CTRL-2

lowering: partial

- Lowering supplies the selected child graph and its captured locals to the hgraph printer. Every child is wired with the graph around it, before the run, whether or not it is ever selected (FN-3, FN-9, #2429).
- `hgl_lower::references` tracks which captured inputs of a selection may flow to a `ref` parameter or whole-parameter designation follower (through aliases, nested selections, `reduce`/`map` callbacks, recursive graphs, generic instances, anonymous helpers, reference-preserving return-forwarding graphs, and cross-module graphs), stops backward reference demand at nullable widening including widened bindings and returns (TYPE-14), and records which of those inputs also require a value route (child projection, fixed-list iteration under CTRL-15, nullable widening, or non-whole node designation follower). So does one that an ordinary reader takes in any branch: its value has the sample of a selection, which its designation has not (CTRL-13, #2111).
- One branch analysis covers captures, locals, wiring-time arms and every output
  expression (CTRL-1, CTRL-4, CTRL-13, CTRL-14). For both locals and temporaries,
  a projection of a call result requires the value port of each input the call
  may return, even through a sink that reads the reference (EXPR-7, TYPE-9).
  A nested return in a call argument rules out treating the result as an
  unchanged input (CTRL-5, EXPR-2).
- Each whole assignment has its own readers. Its right-hand side reads the
  previous binding. A read after a choice can see the last binding from each
  continuing arm, including the incoming binding if an arm leaves it alone
  (EXPR-3, CTRL-4, CTRL-14, TIME-10, END-10). An unmatched switch fails
  and contributes no binding, even inside a continuing alternative. A
  hoisted `let` or `var` keeps its designation alongside its value where
  both are needed (CTRL-5/6, UNIT-12, END-10).
- Scalar conditions keep separate true and false exits through short-circuit
  operators, so a skipped operand contributes only to the arm it can reach.
  A `while` exits through its condition's false path (EXPR-6, CTRL-15).
- Loops and comprehensions carry writes only for outer variables they can
  change. Lowering follows immutable locals in range bounds and composes
  the passes of a known count. A reader inside the loop can see each pass,
  while a later projection sees the binding after the last pass. Zero passes
  keep the incoming bindings (EXPR-3/16/17, CTRL-15). For set and dictionary
  literals, lowering includes shorter runs when members or keys can coincide.
  Lists retain one pass per entry, including pairs (EXPR-9, CTRL-15/17).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A temporal `if` or `switch` wires only the selected child to run. It starts a new
  child on selection changes and leaves outside producers running. Losing the
  condition or selector stops the child in that cycle, including a sink.
  No case or default runs until a value returns. The fresh child samples
  its held inputs even if the key is unchanged (`demo.branch_samples`,
  #3524, #3834).
- Captured inputs that flow to a reference input cross the parent `switch_` boundary
  as `::hgraph::REF<S>` so the original designation survives, including across nested
  forwarding graphs and sink branches (#2051). When the same input also requires a value
  route (child projection, fixed-list iteration, nullable widening, or non-whole node
  designation follower), the boundary keeps a value route beside the reference route,
  binding non-projecting arms directly to the reference route (keeping captured `var`
  bindings mutable under CTRL-14), propagating the reference route through aliases and
  calls returning an input unchanged, updating it on rebinding, and substituting it on
  direct non-projecting `ref` calls or passing both ports to a node's `*_refs_` helper
  when its `ref` result also follows a child of a `ref` parameter.
  Nested calls returning an input unchanged run once each, including their sinks,
  and carry both ports through to the caller (EXPR-2, EXPR-7, FN-16).
- Fixed-list loops and list comprehensions project children from the structural
  route, including through calls that also use a switch capture's designation
  (CTRL-15, EXPR-17, TIME-10, FN-16, #2119).
- A window result starts with the newly selected child's samples (hgraph 0.9.35).
- A reader outside gets the held result once as a new child is selected, also
  where the old one gave the same connection, and nothing at a repeated
  selector (CTRL-13, `hglrt::selected_result`, #2276).
- A live keyed map entry follows the fresh window's first arrival and
  samples the outer history on switching back (TYPE-11, MAP-10, #2177).
  Reader deltas across generated projections remain under #2176.
- When a branch starts over a dictionary or struct with held window samples
  and no arrival in that cycle, the input counts as modified and the parent
  delta omits the child's arrival (hgl_spec#362, #1325). The child's own
  checked delta gives `value.unset_read`.
- Every branch is compiled in wiring, once. Its ordinary values and store calls are
  evaluated then, and each start of the child is made from that wiring (FN-3, FN-9, RUN-4,
  `demo.child_construction`, #2429). A branch that gives what a selection in it gives
  can stand beside one that computes its result (CTRL-13, #2683).
- At branch entry a valid window counts as modified and has no delta,
  even with a simultaneous arrival. The value includes that arrival,
  and a later arrival supplies a delta again (TYPE-11, ERR-14).
- At branch entry (a sampled rebind, `delta_is_sampled_rebind()`), a list
  reader that held no list omits the producer's prior removals and size delta: a growing list
  reports its nonzero held size (leaving an empty sample's size `null`), and
  both growing and fixed lists report no removals (`list_endpoints.h`,
  #1494; TYPE-16, END-3). Continuing readers keep the producer's delta.
  Verified on SDK 0.9.35 for the non-map cases; SDK 0.9.36 and map cases run
  on the builders (#1930).
- A fixed list's reader given another list whole while it runs (a `ref` result, a temporal `if`, a projection
  that moves) reports each position it held and holds no more, and no removal it never held; a list that stays
  the reader's keeps its removals (#2169, #3021; CTRL-13.2, TIME-10, TYPE-16, END-3). See TIME-10.
- Mapping children start on entry (CTRL-7, MAP-7).
- A fixed list, a struct or a tuple made of separate connections is an input of
  a branch at each position, at any depth, in a branch with no result too
  (`hglrt::branch_inputs`, #2049; EXPR-9, EXPR-15).
  One given to a `signal` keeps its positions (TYPE-12). So has a branch of a selection that
  takes or gives a plain abstract struct (`GivenBranches`, TIME-9a.1). Tests:
  `review.split_inputs`, `given.split`.
- `removed` of a struct or a tuple in a growing list or a dictionary names a
  part only where the reader held it before the cycle: not as a branch is entered or at
  a first selection, nor after a move from a source that did not hold it, one that
  publishes it in that cycle, itself or through a copy (a list or a dictionary made of
  connections, a `map`'s result), included. A selection that samples the source its reader
  has already keeps the removal (`before_cycle` in `timing.cpp`, #2049; CTRL-13.2,
  END-3). Tests: `review.split_inputs`. For what is left see CTRL-13.
- Each split growing list in a positional join samples its positions when its source changes (`copy_positions`, MAP-6, TIME-10). The left join keeps children across a switch to a shorter peer (`demo.map_boundaries.hgl`).

hgl-rust: partial

- A reader starts with no prior scalar value. A later walk at the same time
  can lose a value first seen then, including at stop before gather
  (`outside_history_starts_with_the_reader` and `loss_at_stop`, #3615).
- A starting map member samples a valid outer window as modified,
  with no delta or removed value even on a coincident tick (#3798).
- Composite deltas on selection remain open (4e).
- Of an `if` or a `switch` over a connection one child runs, in the host's turn. Another
  selector value, or its loss, stops it, and the next starts fresh. The host depends on each
  connection that a branch takes, read or not.
- Left: a branch that takes a window or a reference.

## CTRL-3

analyser: done

- A temporal `if` with no `else` whose value is used is a connection of `T`, not a `T?` (with CTRL-13)

lowering: done

- Selection gives a branch with no value a silent connection: an omitted `else` of a consumed `if` over a connection (`hgl_lower::selection`).

hgraph: done

- An omitted `else` of a consumed temporal `if` is a typed branch with no publication.
  An outputless `if` needs no synthetic result.

hgl-rust: partial

- An `if` over a connection with no `else` has one branch, and no value while the condition is
  false. One with no result keeps only its sinks.
- Left: the results that CTRL-13 names.

## CTRL-4

analyser: done

- A branch's locals do not escape
- Reading a `var` after a temporal `if` requires an incoming binding or an assignment on every continuing path (with CTRL-11 and CTRL-14).
- Assignments to multiple outer connections are checked separately.

lowering: done

- Temporal `if` and `switch` arms give the same ordered connections. Each outer
  binding takes its own typed port and forwards its incoming port in arms that
  leave it alone. A first assignment on only some paths stays in its arm.
  Nested selections preserve each projected field's designation when they
  forward it alone or alongside another field.
- A temporal selection captures first bindings from every continuing path of
  a wiring-time expression (CTRL-11). An iterable or loop condition can
  establish a binding before the first pass. A skipped body, comprehension
  entry or short-circuit operand contributes no first binding.

hgraph: done

- Writes the arms' ordered connections and outer bindings as `lowering` gives them (`emit/control.rs`).

## CTRL-5

analyser: done

- In a value function, a path that has returned takes no part in what is assigned or in the type of an `if`
- In a graph a `return` in a branch, with a value or with none, needs the continuation to return where a result is declared (CTRL-14)
- In a hook, a return leaves the continuation and its assignment checks to the
  paths that reach it. C++ continuation limits are tracked under CTRL-13 and CTRL-14.
- A speculative reading restores its return and assignment flow through `Mark`;
  a runtime-branch return and its outstanding tail checks cannot leak into the
  reading that stands (CTRL-14).

lowering: partial

- A connection block with a temporal exit used directly in a declaration,
  assignment to a local or return takes its consumer and the remaining graph
  into the continuing path (#3833, CTRL-10). An anonymous graph, including
  a `map` callback, owns its own returns (FN-14).
- The passes of a graph's loops that return, and apart from them its extra copies
  of a continuation (CTRL-14), are bounded by the command's
  `--returning-passes-limit`, with a target and with none.
- A wiring-time exit in an operand returns before the call runs.
- A block that stands as a statement of a hook has a plan beside its typed form, with a
  return in it and a tail whose value is dropped (#5247). So has one in a value function,
  each pass of an unrolled loop among them (#5305).
- Left: a temporal exit in a nested connection block (`BLOCK_RETURN`)
  and a return from the graph in a composed comprehension (`COMPREHENSION_RETURN`)
  are reported where lowering cannot carry the continuation.
- A temporal return in a fixed-position or resolved constant-range loop selects the
  enclosing graph result. Only its continuing arm runs the rest of that pass,
  later passes and the graph tail. A return inside a statement block has the same
  continuation, with block-local names scoped under UNIT-12. This includes a temporal
  `if` that initializes a binding in a wiring-time arm, and distinct bindings that
  reuse the same source spelling across a returning initializer and its branch keep
  separate C++ identities in generated selection children (#1506, UNIT-10, UNIT-12,
  CTRL-14). Expansion stops at the budget of passes that the command gives
  (`PASS_EXPANSION_LIMIT`): `Limits::returning_passes`, 128 by default and the same
  for each target. The hgraph driver's test `the_commands_limits_reach_lowering`
  refuses two passes under a budget of one. A pass counts once for each copy written: a guarded
  pass whose arms both continue writes the later passes in each (#1503, CTRL-15).
  The report names the first loop whose range alone is past what is left of the
  budget, and with none the first whose written copies exceed it (#1591).
- CTRL-5, CTRL-14 (#1571). In every graph, including one without loops,
  each continuing arm after the first adds a copy of the remaining statements.
  Two such guards in sequence add three copies, one at the first guard and
  two at the second. Lowering counts these separately against the same
  budget. It reports `CONTINUATION_LIMIT` at
  the first top-level statement that takes the graph over budget. The hgl-rust
  driver's test `the_commands_limits_reach_lowering` refuses one copy under a budget
  of zero.
- In a graph with no result, a bare `return` in a branch of an `if` or a
  `switch` over a connection ends that branch. The other branches run their
  statements and then what follows, and the selection gives nothing (#1656).
- A returning temporal `if` given as an argument of a call, an operator's
  operand included, at any depth of calls, stands as a statement. Its
  returning branch returns. The other runs its statements, then the
  statement with its value in the `if`'s place, then what follows (#1656,
  EXPR-2). An argument written before it must be a literal or a local that
  cannot fail and that neither the condition nor those statements name.
  Where the second branch returns and has work whose order can show, the `if`
  has a `let` of its own before the statement, as has each such `if` before it in
  the statement (FN-3, `held_argument`).
  An earlier argument that acts or can fail, a constant or zoned literal
  included (UNIT-13, LEX-12), a continuing branch whose building as
  rewritten (its statements, later arguments and the calls around the `if`),
  through the graphs it calls, checks a zoned literal, an `if` with no `else`, a continuing branch that can also return or gives an ordinary
  value, and an `if` anywhere but an argument keep the value refusal.
- Left: a temporal return in a loop over an ordinary collection or an unresolved
  range (`UNROLLED_RETURN`), and the forms above that keep the value refusal
  (`VALUE_RETURN`), are reported.
- A `switch` whose resolved labels cover its `bool` or enum
  selector, and every case body of which returns, returns on every path: it
  completes a returning branch's continuation, after a loop pass or inside one
  (#1502, CTRL-6, CTRL-14, CTRL-15). A covered `switch` with a case that can
  reach its end does not.

hgraph: partial

- Writes the selections and continuations `lowering` gives for a temporal return (`emit/control.rs`).
- Its nested selections are as many as the `lowering` entry's budget admits. Under the
  default, eight guarded passes whose arms both continue exceed it at the loop.
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- A block that stands as a statement of a hook (#5247) or of a value function (#5305) is
  written as a scope of its own. A `return` in it leaves the hook or the function.
- What follows an early `return` is wired in each branch that goes on. A failure there comes
  after one in the work of a later branch (ERR-17). Later branches skip the
  failed continuation when they reach it, even inside another selection.
  Tested in `a_failed_continuation_is_not_wired_twice` and
  `a_nested_branch_stops_at_the_failed_continuation`.
- Of the calls in what follows that show, those of `write`, the store and the wall clock, the
  first copy makes each and every later copy takes what it gave, through the graphs that it
  calls too (FN-3, DBG-2, `hgl_value_rules::once`). Tested in
  `what_follows_a_selection_acts_once` and `what_follows_a_return_prints_once`.
- Where a later branch has such calls or can fail, each branch is first wired up to what
  follows, so the work comes in the order written (`Wiring::switch_in_order`, ERR-17, #5796).
  Tested in `every_branch_comes_before_what_follows` and, on generated code,
  `a_generated_graph_prints_once_and_in_order`.
- Left: the forms the `lowering` entry reports.

## CTRL-6

analyser: partial

- A label is a compile-time constant of the selector's type (`switch.label_constant`, CTRL-12 and UNIT-13), read by the one reader (`constant`) and compared as the selector's `==` compares them (`ConstantValue::equals`): a literal however written, an enum member however written, a constant followed to its value, a field or an entry of one (FN-1), and a constant expression of those. One whose evaluation fails is `constant.failure` (ERR-9)
- A repeated value is rejected (`switch.duplicate_label`), `case 1:` beside `case 0x1:` among them, and the coverage by such labels of an enum, or of both values of a `bool`, stands for a `default`
- A covered `default` is checked. Its exit contributes nothing to assignment, return, proof or invalidation joins (CTRL-11, FN-7, ERR-3, TIME-7, #4814).
  A temporal default still wires once. Its nested continuation copies count
  against the limit. Its returns leave later statements in the parent
  when no named arm returns (FN-3, FN-9, CTRL-5).
- A selector whose type depends on an operator candidate defers the default's
  reachability to each instance (GEN-7 I3). A switch with no named cases retains
  its default even for an empty enum (#4814).
- A generic graph reads an implied enum label when its selector settles and checks repeats against that enum's resolved labels (TYPE-7, GEN-7).
- A configured symbol with a readable single return can supply a label directly, through a builtin operator, a module constant (UNIT-13) or a fixed struct field default (TYPE-5). Declaration checks see same-module implementations in either source order, including configured calls in their returns. Each resolved label counts once, even when a skipped operand names a generic parameter. A reread checks duplicates and coverage with the instance's arguments (EXPR-13, GEN-7 I8).
- An instance of a declaration whose label names a generic value parameter (CTRL-12), itself or in a constant expression of it (GEN-8), judges its labels by the values the call gives them (GEN-13), and rejects a repeat at the call outside every generic body, once for all the routes from it that reach the label (but for those that GEN-7p leaves, #5866), with each earlier label that it repeats in one of the instances (`switch.duplicate_label`, GEN-7p, ERR-9)
- Labels that name generic value parameters, or ask for a type an instance gives (`type(input) == type(0)`, TYPE-18), and leave no value out when distinct are exhaustive where the body is declared, in a value function, a graph and a hook; each instance judges its own labels (GEN-7, #3060). Too few labels, a selector's type said by one explicit label among them, or an unworked constant that names no generic parameter, reject at the declaration (GEN-7a).
- Two labels are duplicates where `==` of the selector's type holds for them, as CTRL-6 has it; a selector is a `bool`, an `i64`, a `str` or an enum (CTRL-12), whose `==` is their sameness as constants (UNIT-13)
- After a missing case colon, the analyser still resolves the recovered statements (UNIT-10) and checks their literals (LEX-7).
- `return case` before a label on its line takes the value. A `return` that takes any name, with a label behind it on the same line, is warned of at the name (`switch.return_value`, `warnings.rs`). The form of the line alone decides (`name_before_label` in `hgl_parser`): not what the name is, nor whether the `return` needs a value, nor an error, there or elsewhere, nor whether the program uses what holds it, such as a second run statement (UNIT-14). A rejection case does not build the warning again (TST-13). A name in parentheses, and a label after a line break, give no warning. The code of a documentation example is read too (SDOC-9). `@suppress_warning` takes the code (ERR-10).
- Left: Labels using module constants computed by calls still depend on
  constant evaluation (#240).

lowering: partial

- A value function's `Switch` records the selector, ordered labels, escaping case bindings (UNIT-12) and the default, coverage or failure at the switch (#4426). That of a hook has the same beside the typed statement (#5200).
- A `switch` over a connection wires every case and the written `default` (FN-3, FN-9).
  A covered default contributes no exit or assignment, including to an
  enclosing temporal selection. Its writes still wire within the default
  and leave the incoming designation available after the selection
  (CTRL-14, FN-16, #4988). An ordinary switch folded to a single default
  keeps that body (#4814).
- An ordinary switch with no matching case and no default raises
  `switch.unmatched` in wiring, in a temporal arm that is never selected too
  (`audit.wiring_switch_in_temporal_arm`, FN-3, #1501, #2429).
- An ordinary switch exposes the slot of a default binding used only as an
  anonymous call's capture after the switch. The default assigns that slot
  (UNIT-12, FN-14, #3444, tested in `hgl_lower` and `docs/cheat-sheet/branches.hgl`).
- Left: labels using module constants computed by calls depend on constant evaluation, as the analyser's entry says (#240).

hgraph: partial

- Value and temporal switches select by typed label value, with no fallthrough. An
  unmatched selector takes `default` if there is one, or fails with `switch.unmatched`
  in value code, hooks and both forms of composition. A switch over an ordinary value is
  written from its cases as ordered comparisons (`emit/statements.rs`); one over a
  connection from the selection `lowering` gives (`emit/control.rs`).
- A case binding read after an ordinary or wiring-time switch is declared around
  the `switch` and given its value where the continuing case binds it (UNIT-12);
  one of a case of a `switch` nested in a case is declared by the outer `switch`
  and assigned by the inner one.
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- A scalar value function evaluates its selector once and tests labels in order. An unmatched selector with no default raises `switch.unmatched`.
- A graph `switch` over a connection selects by a `bool`, an integer, a text or an enum, and a label may be computed.
  Wiring indexes the labels in construction order and keeps the default separately (#4825).
  An unmatched value without a default fails at the `switch`.
- A `switch` in a hook of a node does as one in a value function, and each arm can publish and leave (#5200).
- Left: a graph `switch` over an ordinary value.

## CTRL-7

analyser: done

- A graph loop binds values from ordinary data and child connections from a fixed-size temporal list.
- A loop over a connection whose members change rejects (CTRL-15): no loop makes a child for each member.
- A graph expands struct fields into lexical blocks before lowering (CTRL-15).

lowering: partial

- `Step::Each` gives the enclosing graph one pass over fixed connection positions,
  ordinary range bounds, or ordinary collection values.
- A branch takes each connection that it uses and that has a value where the branch is
  written, also a `let` that an anonymous function around it captures (FN-14, #5276). Tested by
  `each_graph_has_one_place` and `review.branch_lets`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A graph unrolls an ordinary collection or a fixed-list connection.
  Core mapping operators wire their function once, before the run, and start a
  child from that wiring at entry and re-entry, keeping it across updates (FN-3, MAP-7).
- Struct passes wire ordinary blocks and field projections.
- Left: Core mapping forms are tracked in #370. The target reports a list size left unresolved
  by constant evaluation (#240).

## CTRL-8

analyser: partial

- Iteration over a `ref` parameter reads it, and is `ref.read` (FN-16)
- The Core `keys` operator on a dictionary supplies a set to ordinary hook traversal.
- Left: Dedicated hook-scoped views remain pending. `elements`, `values` and `items`
  have no callable binding in the pinned Core.

hgraph: partial

- Hooks loop over the supported whole list, set and dictionary reads, retaining list
  index order.
- A hook can traverse the ordinary value from a guarded whole-struct read
  (CTRL-12).

## CTRL-9

parser: done

- The first `{` outside parentheses, brackets and configuration opens the body of an `if`, `for`, `switch`, `when` or `while`
- Where the line goes on after that block, the statement read and the rest of the line are `Error` nodes: the syntax error is the line's one report (ERR-9)

## CTRL-10

analyser: done

- In value functions and hooks: a block's value, the Boolean condition, required result
  and nullable reads (ERR-12, ERR-15), and the type of a consumed `if`. A block with no
  value rejects in a value position.
- Two `any` arms give `any`. An omitted or null arm makes it `any?` (TYPE-8, TYPE-14).
  A place expecting `any` reads the result with an omitted arm (ERR-12)
  and rejects a branch written as `null`.
- A float arm supplies the type of integer literal tails in nested blocks and
  else-if chains, including when the float arm is nullable. An omitted inner
  arm or an explicit `null` keeps its null path (EXPR-5, TYPE-14).

lowering: partial

- A value `if` keeps each arm’s statements, tail and exits from the enclosing hook (#3556).
- A statement `if` of a hook (#3296) or a value function (#3782) lowers each arm to its own block, dropping the tail value.
- The plan of a block that stands as a statement of a hook or a value function says whether a path in it returns from the owner, as that of a value block does (#5305, #5860). Tests: `a_block_of_a_value_function_has_a_plan`.
- In a graph, a block with no statements gives its tail as a connection. A block
  with a temporal exit follows CTRL-5 above. Other blocks with statements are
  `Block` steps.
- Nested wiring-time guards leave the fallthrough declarations and tail in the
  same connection block (CTRL-5).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Emits value blocks and typed `if`, including a nullable result for an omitted `else`,
  also of an `else if` chain, of an inner `if` and at the end of a block (#2290).
  A block with a `let` and a value can be used as a call argument, a module initializer
  or a parameter default.
- A test can compare the recording selected by an `if`, including in a block (TST-4, #4763). Tests: `demo.trace_choices`.
- A block or an `if` read as a value whose arm returns (CTRL-5) is written as
  statements before the statement that reads it (#1585). A tail after a
  statement that returns on every path, a `switch` in a hook too, gives it no
  value (CTRL-5, CTRL-6, #4159). Tests: `demo.returning_values`.
- In a graph, a block that gives a connection is its statements, written before
  the statement that reads it, and then its tail (#3720). Tests: `demo.graph_slices`.
- Left: one that returns is reported in the condition of a `while`, in an operand
  that runs only sometimes (EXPR-6), after an operand that acts, reads an
  endpoint or may fail (EXPR-2), and where it assigns a variable that an operand
  before it reads. A call, a constructed struct, a set and a dictionary count as
  ones that may fail.

hgl-rust: partial

- Written scalar handlers use Rust branches as statements and values, with
  scoped locals and early returns. Null-only arms and blocks take the expected
  optional type, and a tail after an unconditional return is discarded.
  The generated node tests exercise both arms and early exits.
- A block that stands as a statement of a value function is a Rust block. It can assign
  an outer `var` and return from the function, and its names end with it (#5305).
- Left: branches whose expressions or statements have unsupported forms.

## CTRL-11

analyser: done

- In value functions and hooks, tracks assignment after conditionals and loops,
  ignoring paths that return. An uninitialized `var` written `T?` starts as null.
- Constant evaluation resets a local declared without an initializer on each pass. A nullable local starts as null and other locals wait for assignment (`buffer_pools`).
- After a `switch` whose coverage only an instance knows, by its labels or by its selector's type, the instance judges the assignment (CTRL-6, GEN-7).

## CTRL-12

analyser: partial

- For FN-20, the constant reader visits each distinct set member or dictionary entry once, binding both dictionary names from the original value (CTRL-17, EXPR-9). Projected keys remain unsupported. Tested in `expected_calls.rs`.
- In a value function: `for` over a list, a set or a dictionary; `while` with its condition (`while.condition`), in an anonymous function inside a source too (FN-14, #1595); a `switch`'s selector, and each label a constant of its type (CTRL-6)
- Value code and hooks traverse a known nominal struct in parent-first
  declaration order. A one-name pattern binds the field name. A two-name
  pattern also binds the field at its own type (CTRL-15). An explicitly
  written value argument to an ordinary function can use the field name as
  a constant string in each pass. Its declared type can come from a later
  written or inferred type argument (GEN-8, GEN-13).
- A `T in struct` requirement admits ordinary field traversal. The name has
  type `str` and the generic body assumes no particular field type. Each
  concrete instance expands the loop using its own ordered layout (GEN-3/7).
- In the generic body, a condition on the field names selects its branch
  in each instance (CTRL-16), and `getattr_(other, name)` reads the same
  field of another value (GEN-19).
- In a hook a one-name loop over a struct input or a child of one reads none
  of its payload, so it needs no guard. Each field the body reads needs its
  own, and a two-name loop needs `all_valid` of what it runs over (TIME-1).
  This includes list comprehensions and generic children such as
  `rows[0]` where `rows: list<S, 2>` and `S in struct`. The field read
  keeps its input as the endpoint root until the instance supplies the
  field position (TIME-9, GEN-19b, #2400).
- Left: checks that need the specific field name or type to supply a
  constant argument in the generic body (#373).

lowering: partial

- Value functions keep the test and body of `While` and the bindings, sequence and body of `For` (#4426). `Over` records both range bounds or the collection. `Bind::Copy` requests a snapshot (CTRL-17). Tested in the `functions` golden and `tests/golden.rs`.
- Left: loops in hooks stay typed.

hgraph: partial

- Loops over ordinary lists, sets and dictionaries in value code and hooks.
- An ordinary struct iterable is held once. Each field pass has its own
  bindings and reads from that held value.
- A one-name loop in a hook holds the endpoint of a child, and holds
  nothing of an input.

hgl-rust: partial

- Value functions evaluate the condition before each pass of a `while` and the bounds once for a range loop. A loop over an ordinary collection of scalars takes a snapshot. Collection construction still has typed leaves.
- A hook loops over a range, an ordinary collection of scalars and the elements of a
  fixed list it is given (#4543).
- A loop over an ordinary struct, in a value function or a hook, binds the name of each
  field, and its value at its own type, in the block of its pass (#5305).

## CTRL-13

analyser: done

- In a graph the condition of an `if` expects a `bool`, a value or a connection, reading a result or nullable where necessary (ERR-12, ERR-15); the `if` has its branches' one type, and is a connection when its condition or a branch is one; with no `else` it is a `T` connection under a temporal condition, and a `T?` or a `T` connection under a wiring-time one by what its branch is
- When an instance selects a deferred operator call, the resulting categories settle a no-else expression. Its type propagates through inferred tuple and list members, block tails and local reads. The analyser fits newly known types at their conditions, assignments, arguments and returns, including any required implicit reads (GEN-7, EXPR-5).
- A consumed `if` with an `else` reconciles newly known branch types using the source rules. When one branch returns, the surviving branch supplies the type. A dropped `if` still has no common type requirement (CTRL-10, GEN-7).
- When a conditional supplies an inferred value pack entry, its settled branches must share a type. A partial tuple sharing the pack supplies no expected type (CTRL-10, EXPR-9, GEN-2b, #2152).

lowering: partial

- A graph selects an `if` during wiring for an ordinary condition or wires a runtime
  selector for a connection. A consumed branch can have no publication (CTRL-3).
  A returning `if` bound directly by a `let` can give the graph's result or continue
  with the other branch's value. A consumed temporal `if` can give its value
  alongside the selected bindings of outer variables.
- Left: A returning temporal `if` nested in another expression is reported (#1042), unless it is a call argument that CTRL-5 lets stand as a statement.
- Left: a `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value, is reported (`MISSING_VALUE`).

hgraph: partial

- Writes the selection `lowering` gives: its child graphs, and the value beside the selected bindings.
- A change of branch samples the held result once, whole, also over the same
  producer. A publication in that cycle is the same tick. A repeated condition,
  and a result that holds no value, give no sample. A sample passes through an
  outer `if` once. A `ref` reader follows the designation alone (TIME-10).
- Selecting an inner `if` that holds nothing wakes active readers of the old
  value without a tick, including a dictionary of lists (TIME-3, #5358).
  Test: `demo.branch_samples`.
- A branch may give a part of what an inner selection gives, at any depth of
  structs, tuples and fixed lists, with the same sample (EXPR-7, #2631).
- A result made in the branch passes its own first tick. The first arrival of
  such a window after a change of branch is left to #2176.
- A reader that moves (an `if`, a `ref` result, a key or an index) names in `removed` each field, tuple position
  or list position that it held before the cycle and that has no value after it, a field that is a collection
  included, and none that it never held, whatever either source does in that cycle, a first value that the
  source left gets in it included (`remember_first_value`, `remember_dictionary_value`, `writing_position`). A growing
  list gives its size where it differs from the size held (`before_cycle` and `list_before` in `timing.cpp`; #3021,
  #4161; CTRL-13.2, CTRL-13.4, CTRL-13.6, END-3, TYPE-16i). Tests: `examples.changed_endpoint`, run from the
  specification by `hgraph/changed_endpoint.rs`, `review.moved_readers`, `review.moved_collections`,
  `review.first_written_fields`, `list_replay_tests.cpp`, `publish_crossing_growing_lists_tests.cpp`.
- After a selected set or dictionary loses its value, a branch that makes its own
  collection gives no removals. A dictionary containing windows keeps the branch's
  own arrivals, including those of a fresh `map` child. In the restart cycle
  its reader takes updates from the branch
  terminal's input before the switch samples the windows (CTRL-13.5, CTRL-13.6,
  `SelectedResult` in `control.cpp`, `restarted_dictionary` in `map_entries.cpp`, #5357).
  Tests: `review.moved_collections`, `demo.mapped_windows`.
- A reader that moves to another set gets in `added` the members it did not hold and in `removed` those it holds no
  more, also where the set it left is cleared in that cycle. Between two sets with the same members it ticks with no
  change, and an entry, a field or a position that is such a set, or holds nothing else that changed, has no update.
  One that the reader did not hold before has one, also where its delta is empty (`members_moved` in
  `map_entries.cpp`, `held_a_value` in `timing.cpp`; #3021; CTRL-13.1, CTRL-13.3, TIME-10, TYPE-16c). Tests:
  `review.moved_members`, `branch_parts.hgl` (equal sets, shared by hgraph and Rust).
- A sample of the set, dictionary or growing list that the reader has already, as where both branches give one
  connection or two replays that are alike, gives what that source changed in the cycle: no member again, each key and
  position that left, and a size only where it changed. hgraph's `resample_current` leaves its link as a first source
  does, so the selection notes on each link that it was there before (`note_held` in `control.cpp`, `shown_before` in
  `timing.cpp`; #4911; CTRL-13.1 to CTRL-13.4). An entry or a position that its source gives again in that cycle is no
  update where it was held and is equal, and one that is new is, also where it is empty (`place_was_held`). Tests:
  `review.moved_members`, `demo.branch_samples`, `references_tests.cpp`, which has hgraph's part alone.
  An entry that follows a source of its own, as a map's result, is measured by the slots that got a first value in the
  cycle (`entry_held_before`), and one that moves in that cycle by what its link followed (`sampled_again`).
- A move to a result that the new branch makes itself is such a sample too, where the reader left another source:
  the result holds no value as the link moves, so hgraph records the move with no sample (`left_for_an_unset_source`
  in `control.cpp`; #5345; CTRL-13.2, CTRL-13.4). A list that its source clears in the cycle in which the reader
  leaves it keeps its positions until the cycle ends, and its size is that before the clear (`size_before` and
  `moved_from` in `timing.cpp`; #5345). Tests: `review.moved_collections`.
- Left (CTRL-13.2, CTRL-13.4, #5366): a collection with a window in it that the new branch makes gives the delta of that
  result alone, as a sample would hide the window's arrival (TYPE-11). So a loss in an entry, and a size that did not
  change, are told wrongly there.
- Left (CTRL-13.2): what an entry of a dictionary lost, where the dictionary is in a growing list that its source
  clears in the cycle in which the reader leaves it.
- The result of an `if` or a `switch` that is a fixed list of structs, tuples or collections names in `removed` each
  position that lost its value while the branch stays, and none that got a value and lost it in one cycle (`losses` in
  `list_endpoints.h`, `changed` in `timing.cpp`; #5344; TYPE-16e.1, TIME-7). Test: `review.forwarded_positions`.
- Left (CTRL-13.1, TYPE-16c, #4991): `references_tests.cpp` exercises two growing-list positions under a repeat
  sample. A vacant position given its first empty set by a direct hgraph writer loses its update. The same
  loss is expected for a first empty dictionary, which these cases do not exercise. A position
  following its own source keeps an empty update when that source republishes an unchanged set. The reader
  needs the position's index in the list even when the position forwards, and whether that index held a
  value at the start of the cycle. hgraph's previous size only tells which indices existed. The library's
  `writing_position` records vacancies only for writes it handles. A per-position first-value marker like
  dictionary `slot_added` would let direct writes supply the missing history.
- Left: a struct, a tuple, a list or a dictionary with a sampled window in it keeps its update in what holds it after
  a move, also where its delta is empty, as on the far side of a `publish` that crosses a feedback (`keeps_update`
  in `endpoints.h`; CTRL-13.5, SVC-53, TYPE-16c). Test: `publish_crossing_tuples_tests.cpp`.
- Left: a field with an output of its own that first publishes in the cycle in which the reader leaves it counts as
  held (CTRL-13.6).
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- Scalar inputs remember validity before the cycle across writes, losses
  and repeated walks. The hand-wired `Quote` checks two independent fields
  in `memory/tests.rs`. `loss_at_stop` checks split inputs across dictionary
  replacement (#3615).
- On a key change the hand-wired resolver samples valid fields and removes
  previously held fields missing from the new entry, recursively. See
  `graph::selections` for `examples.changed_endpoint.by_key` (#3860).
- A moving mesh reader keeps the previous fixed composite and its leaf stamps
  even if the old member edits it before the move. Whole replacements transfer
  ownership without requiring cloneable leaves
  (`moving_reader_keeps_the_quote_before_edits`,
  `moving_reader_accepts_opaque_fixed_outputs`, #4547). Where the member's result
  is one part of a node's output, that part alone is kept
  (`moving_from_a_part_of_an_output_uses_its_old_value`, #5673).
- A moving mesh reader that leaves a member with a `reduce` by a graph as its result compares with the result from
  before the cycle (RED-2, `moving_from_a_reduction_by_a_graph_uses_its_old_result`, #5903). Left: a run fails where a
  later walk of a cycle evaluates such a `reduce`, also for the first time in that cycle.
- A branch gives a nullable scalar, an `atomic` composite or a dictionary of composites. Of
  an entry only the parts that ticked tick, and a new branch gives each part that it has
  (`results.hgl`, #5200). On repeated walks a continuing branch copies only the fields
  its map members published or lost in that walk. A gathered field also needs a current stamp
  (`selected_member_price_hears_only_its_own_writes`, `a_switch_skips_an_older_ask_in_a_gathered_quote`, #4825).
- A branch gives a struct, a tuple, a fixed list, or a set, a dictionary or a growing list of
  scalars (`lists.hgl`, #5215). At a change of branch each part and key of the new result ticks,
  and one that it lacks is removed
  (`graph::branch_parts` against a model, `branch_parts.hgl`, #4737).
- Whole struct and list references remain open.
- A new selection copies the held scalar once. A branch with no value loses the old one.
- A branch gives the nullable of a struct or of a collection of scalars (`nullables.hgl`, #5215).
- Selecting a map with neither keys nor a value leaves the result invalid.
  A second map waits for the first publication (`demo.map_before_publication`, MAP-10, #5361).
- Left: a result that is the nullable of a tuple or a fixed list, a window or a reference.

## CTRL-14

analyser: done

- A `var` of a graph keeps the category of its first value, and one that holds an ordinary value is not assigned in a branch selected at runtime (`binding.category`); a graph with a result returns on every path (`return.missing`), and a `return` with no value is such a path, on which the result is never valid
- The same holds in the cases of a `switch` selected at runtime
- After specialization, the analyser checks the assignment against the first value's category and against any enclosing branch now selected at runtime (GEN-7, `graph_instances_recheck_assignments`).
- An instance applies the same temporal-branch restrictions to assignments through a call's `var` parameter (FN-15).
- A final switch whose cases all return can complete a graph's return when its enum or `bool` coverage becomes known in an instance, including at the end of an arm of a final two-branch conditional or of a case of an outer `switch` that leaves no value out (FN-7, CTRL-6).

lowering: partial

- Rebinds a whole connection in wiring-time branches. A temporal branch selects each
  assigned connection or the result of its return and continuation. A return from a wiring-time
  loop can skip its remaining passes. Ordinary `var` assignments under a temporal
  selector reject in the analyser. In a graph with a result a bare return gives a
  silent connection.
  In an outputless graph a bare return ends its temporal branch; the
  continuation of each other branch owns its writes, ordinary `var` copies
  included, and the selection gives nothing (#1656, CTRL-5).
- The continuation copy limit under CTRL-5 applies with or without a result.
- Left: Returns from a temporal branch in a loop over ordinary values or an unresolved
  range are reported (#1042, incorporating #986).

hgraph: partial

- Writes the selections and continuations `lowering` gives. Each selected `var`
  and result has the sample of CTRL-13.
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- A branch gives each `var` that it assigns, or the graph's result. Several are the parts of one
  composite, and each ticks alone (#5200). A `var` that each path replaces before a
  read keeps no producer (FN-3).
- A bare graph return leaves struct fields silent, including nested fields
  (TIME-9, TST-7, #4830).
- Left: a set, a dictionary or a growing list among several results.

## CTRL-15

analyser: partial

- A graph supports `switch` over an ordinary value or a connection with compile-time labels, and `while` with an ordinary condition. It binds loop items by sequence type.
- A graph instance rechecks a `while` condition after selecting deferred operator calls. A connection there is `connection.as_constant` (FN-3, GEN-7).
- An ordinary nullable or result selector reads its payload (ERR-12, ERR-15). Wrapped connections require an adaptor.
- A `switch` with a newly settled selector or label rechecks the selector type and fits the affected labels against it (CTRL-12, GEN-7).
- Selection also settles each `for` binding's type and category from the sequence before the instance checks its uses (CTRL-12, FN-3, GEN-7).
- A `for` over a connection of a tuple, or of `list<T>`, `list<T, unbounded>`, `set<T>` or `dict<K, V>`, nullable or not, is `for.sequence` at the sequence, and so is a loop form over one (EXPR-17). It is reported alone, whatever the number of names, an outer assignment or a `return` in the body.
- A sequence that settles to such a connection only in an instance is reported there (GEN-7).
- CTRL-15 allows an outer `var` to carry across passes over a connection of `list<T, N>` or a range (EXPR-16). Each pass rebinds the `var` at wiring time (EXPR-15).
- Graph statements visit parent fields first, then the declared fields. The name is constant and the optional second binding has the projected type and category, including over an atomic struct (EXPR-7). An input’s omission marker leaves its published layout intact (TYPE-14). Generic layouts expand in the instance, including when a temporal condition first gives a loop its struct type there (CTRL-13, GEN-7 I6). Tests in `graphs`, `field_types` and `graph_settlement`.
- An atomic list or a window keeps `type.mismatch`.

lowering: partial

- An unrolled loop's pass shares the graph's locals, including outer bindings
  carried across passes. A fitted pack supplies the ports in argument order.
  Lowering expands fixed positions and constant ranges for a temporal return,
  preserving outer bindings and giving each pass fresh local bindings (CTRL-5).
- A comprehension entry tail that reads a case binding across a temporal `switch` boundary is reported at that switch, including through nested case lists (`CASE_BINDING`, UNIT-12, EXPR-17).
- Left: a `for` over a connection of a list whose size lowering cannot give is reported (`LOOP_SIZE`).

hgraph: partial

- Wires a fixed-list source once, including a call result, and visits its child
  ports in position order (`emit/each.rs`).
- Emits wiring-time and temporal switches, and unrolls range and fixed-list connection loops.
- Struct passes use ordinary field connections or projections of the atomic payload.
- Left: the loop size and branch return
  restrictions are listed under CTRL-7 and CTRL-14.

hgl-rust: partial

- A graph `for` over a range, an ordinary list, set or dictionary, and the connections of a
  fixed list, a `while`, and a `switch` over a connection. A collection is evaluated once,
  before the first pass (CTRL-17). A `while` has no limit of its own, as on hgraph (#5310).
- Left: a comprehension over a collection in a graph, and an `if` with a computed condition
  or a `switch` over an ordinary value.

## CTRL-16

analyser: partial

- A field-name guard can read a qualified enum member or index a generic constant. The instance checks the selected arm (GEN-7j).
- When a graph loop's sequence type awaits an instance, a guard on the first name waits too. The instance checks the selected branch for each struct field and both branches for a runtime list element (GEN-7, `graph_settlement`).
- A computed pack reads only the branch selected in each concrete pack-key pass. The condition can call a value function, evaluate a block or index a literal with the pass key in scope (FN-19a, #4776). An inner type query can select a call that reads a `const` parameter (TYPE-18, FN-1). A chain with no selected branch and no `else` supplies no entry (FN-19, GEN-7).
- In a selected type branch, list sizes, collection keys and deltas are checked only in arms and loop bodies reached in that pass. The reaching pass supplies the key in a member type such as `Us[k]` and in size expressions. An empty pack contributes no passes (GEN-7j, GEN-17, #5012). Tests: `declared`, `is_tests`.
- A written struct application in a pack-key arm or loop checks its spread count and `requires` only where an instance selects the arm or supplies a pass. Inside a selected type branch, the inner guard must hold in the same pass. A loop with no keys checks no applications, even concrete ones (GEN-10c, GEN-7a, GEN-7j, #4719).
- A standalone `for key in arg_keys(Ps)` in a body unrolls into its passes only where the instance supplies the pack's keys, one pass per key in the pack's order. In a pass the key is a constant, a constant condition or membership selects its branch, and the loop is left unread at the declaration (GEN-7, GEN-17).
- The current pack key can supply a generic value argument (GEN-8, GEN-17).
- Before folding a guard in a pack-key pass, the body reader checks its
  `type(...)` queries with the pass's bindings. A query of an entry at a
  literal key uses that entry in every pass. A nested guard in a computed
  spread entry also reads the current pass's types (TYPE-18, GEN-17, FN-19, #3493).
- A pack-key condition with a resolved module constant or generic value parameter checks only the selected branch. A generic pack supplies its keys in the making instance. Ordinary `const` and runtime parameters cannot supply the key (FN-1, GEN-17).
- The name of a graph range is a constant in each pass only where both bounds are compile-time constants (GEN-8c). With a local or a `const` parameter in a bound it is an ordinary value, and cannot select a pack entry or its branch (#2605).
- A guard can combine a constant range index and a struct field name in a nested comprehension. A list element remains an ordinary value. Past the pass limit, the runtime fallback covers an index in a guarded arm only if it depends on the guarded range, directly or through inner range bounds. Independent indexes remain checked. A rejected arm reports `range.passes` only when the guard could select a branch in a pass. A temporal input prevents that selection. This also holds when a local names the struct or list (EXPR-17, EXPR-7).
- In a pass of such a range, in a statement and in a loop form, the name is a tuple's index, a generic value argument of a function, after its name or by name, of an operator, which selects its candidate in each pass (GEN-5), or of a struct, whose `requires` is held in each pass (GEN-7c), the size of a written list or window (`list.size`, `rolling_window.size_bounds`, #3961), a `switch` label, a pack key and the operand of a constant condition, and an `if` on it checks only the branch it selects (#1277). A body that needs this is read once for each pass. Any other stays one loop, whose constant list indexes are judged for each pass (`list.index`). A range bounded by the name of an outer pass has its passes there too. Where a bound names a generic value parameter, the passes are each instance's, and a fault in one reports at the call that makes the instance (GEN-7i, GEN-7j). Unit: `values/range_passes`. Tests: `range_passes`.
- Left: when a `for` statement needs separate readings for more than 4096 passes, counting nested ranges together, the name is read as an ordinary `i64`. A list index using it is checked as a runtime read (#4491). If the ordinary reading rejects, the analyser also reports `range.passes`, a local code. A loop form past the limit can still check a list index across the whole range. An operator that the program adds (GEN-4a) is not worked out: in a condition both branches are checked, and in a bound the range stays one loop, whose list form is `list.size`. A struct field's name is no generic argument of an operator (#2239).
- An ordinary `if` with no selected branch and no `else` in a pass gives `null`. A nullable place supplies its type, also to the `null` at a block's tail (#1751). A `let` with no type context reports `null.context_type` (CTRL-10, TYPE-14).
- In an ordinary struct pass, a resolved constant condition checks its
  selected branch. Type queries in that condition read the current field
  bindings (TYPE-18). The body reader uses the current field name and the
  instance's pack keys in negated and compound membership guards (GEN-7j,
  GEN-17c, #3458). A constant guard that depends on a generic pack waits for
  its keys even where the field layout is already known. In a reread
  over a generic struct, the type pack supplies the keys. A guard with a
  runtime operand checks both arms. A switch label can read the constant
  field name.
- Each instance selects a deferred call with the field name and types of
  the current pass (GEN-7e). A constant guard comparing the field name
  to a generic value waits for the instance to supply that value (GEN-7j).
- In a generic body, an `if` whose condition reads only the names of field
  loops over a generic struct parameter, constants and literals is
  selected and checked in each instance: `if name == other` in nested
  passes reads both fields only in the pass where they match (GEN-7).
  A constant guard over a generic pack can wait for its keys without
  reading the loop's field name (GEN-7j, GEN-17c, #3458).
- A pending field name is a symbolic string key, including inside a
  concrete outer field pass. Pack membership guards validate their key
  before selection. A selected arm reports its own source name and pack
  member faults. A nested field-name guard selects its arm before reporting
  those faults. A runtime guard checks both arms (#3458). A direct pack
  guard around a loop over a generic struct's fields has its arms checked
  where the body is declared, as one inside the loop has (GEN-7b, GEN-7c,
  #3581).
- An `if` in any body on a constant condition that holds a test of a type,
  `if T is Round`, `if !(T is Shape) && N == 3`, checks only the branch it
  selects (#2779). Where the condition names a generic parameter each
  instance selects, and what the branch does is judged there alone: its
  calls, and its types' sizes, keys and deltas, a `signal` or a spread pack
  in them, and the `requires` of the structs they apply, at any depth of
  their fields (#3057). A condition that is no constant, `T is Shape && flag`,
  checks both.
- A type-test guard can also read a field name or a pack key. Each pass
  checks only the arm it selects. A guard reading an ordinary loop value
  checks both arms (#3166).
- The instance walk checks a nested type-test arm only in passes that reach
  it through the enclosing guards (#3356).
- A report deferred to a CTRL-16 arm carries and amends a deferred
  singleton-set comma hint (GEN-8, EXPR-9) when the arm is selected, both in
  an ordinary body and in an instance, while a skipped arm reports nothing
  (#5904). Tests: `dependent_packs`
  (`a_block_inside_a_selected_type_test_arm_is_told_how_to_be_a_set`).
- Left: a test of a type is a `bool` in a body, and no constant where a
  constant is asked for: a list's size, or the condition of a computed pack
  (#2779).
- Left: A module constant computed by a call can remain unresolved in a generic
  value argument within a computed spread or in a pack-key condition (#240). Ordinary
  graph ranges can unroll a bound supplied by such a constant.
- Left: A nominal struct type or constructor with a field name as its
  written generic value argument still rejects before the pass (#373).

hgraph: partial

- C++ emits the entries supplied by the selected branches of a computed pack.
- C++ emits the selected branch of a resolved pack-key condition in a graph, node or value function.
- C++ emits selected constant branches of each pass over an ordinary struct.
- C++ emits the branch that a test of a type selects in a value function, a node or a graph (#2779).

hgl-rust: partial

- A loop over a pack or over the fields of a struct, in a value function or over an ordinary
  struct in a hook, is a block for each pass, which binds the names of the loop (#5305).
- Left: passes whose expressions or statements have unsupported forms.

## CTRL-17

analyser: partial

- A graph field loop holds its receiver once. Rebinding the source changes subsequent written reads and leaves the pass bindings on the original receiver. Tests in `graphs` and `sheet.loops`.
- Left: other iterables (#1453).

lowering: done

- The copy rule marks a loop that changes the place it iterates, so that it runs over a copy: a value function's `for` whose body changes the place, and a value loop form (EXPR-17) whose entry does, in an application's entry arguments too (UNIT-14) (`hgl_lower::copies`).

hgraph: done

- Evaluates the iterable once before the first pass so mutations to the source place during the loop do not affect its iterations.
- Holds a copy where `lowering` marks the loop. Otherwise a statement `for` visits a place
  where it is, and holds a value that is no place (`emit/composites/collections.rs`); a loop
  form visits a dictionary place where it is, and holds a copy of a list or set
  (`emit/lists.rs`).
- A composed loop form evaluates an ordinary list, set or dictionary once when its pass count is known at compile time (EXPR-17).

hgl-rust: partial

- A loop over an ordinary struct evaluates it once, before the first pass, and each pass
  reads that value (#5305). One over an ordinary collection of scalars takes a snapshot.
- Left: the loops that the CTRL-12 and CTRL-15 entries leave.

## SOURCE-1

analyser: done

- A source's shape: no temporal parameter (`source.input`), no `when` (`source.when`), no `var`, and no `inject` of `out`, `scheduler`, `alarm` or `buffer_pool` (`source.statement`; the last as no source reads a pool, TIME-13)
- One with a declaration or a hook has its declarations, `start`, one block that holds every `yield` (`{ }`, `while` or `for`), and `stop`, in that order and nothing else: a statement outside the block, a second block, a hook out of order and a `yield` in a hook or declaration initializer are `source.statement`
- Its declarations and hooks stand in its body itself and each hook once, as a node's do (TIME-5)
- Its body is read: its declarations and hooks as a node's, and its other statements as value code, with each `yield`'s value held to the result's type
- An anonymous function has its own body (FN-14). Its `yield` is rejected with `yield.outside_source`, including where the enclosing function is a source. Only the source's own `yield` counts towards its source classification (FN-2).
- It injects neither `scheduler` nor `alarm`, so `scheduled()` in it is `inject.no_scheduler` (TIME-9)
- A source with no result arrow is rejected at its name with the proposed code `source.result`.

hgraph: done

- Emits source bodies as coroutines, with state, cache, and lifecycle hooks. Supplies
  clock, logger and store capabilities.
- Disallowed injections, `when` and a missing result arrow reject before emission.

hgl-rust: partial

- A source is a piece of the engine, with its `state`, `cache`, `start` and `stop`. Stop sees the state before the first yield, during suspension and after completion. It ends with its branch or its member of a `map`. Its body and its hooks can use `clock`, `logger` and `global_state`.
- Left: a capability in the first value of a `state` or a `cache`, a store key that a setting gives, a setting that is no scalar, no enum and no list of these, a result that is a nullable composite, and one that is a window of a duration over lists, sets or dictionaries.

## SOURCE-2

analyser: done

- A `yield` time is a `duration` or `datetime` (`yield.time_type` for other types). A nullable or fallible time is read as its payload (ERR-12, ERR-15). Any failure is raised in the source (ERR-5).
- Agreed. A time of a generic type is admitted when its declared type bounds prove it can only be `duration` or `datetime`, for example `T == duration` or `T in {duration, datetime}` (GEN-7). Equality works in either order. Conjunctions intersect known bounds. In a disjunction, every branch must provide a bound. The full requirement removes only candidates it disproves, as in `T in {duration, i64} && T != i64`. The analyser checks finite choices of related parameters together, including alternatives written as equalities joined by `||` (GEN-3b.5). An empty set proves nothing. The typed body retains the time's generic type for each instance.

hgraph: done

- Evaluates each yield's time and payload once in order, then resolves relative or
  absolute time and validates it. Each generic instance uses the relative or
  absolute form selected by its actual time type. The `demo.yield_order` fixture checks both calls across suspension (FN-15).

hgl-rust: partial

- The engine starts the body on first evaluation and checks the duration or absolute target after the payload. Generated code evaluates the time and then the payload. Each generic instance has the form of its own time type.

## SOURCE-3

hgraph: done

- Skips past targets, publishes current ones, and holds a future payload until its wake.
  The generator resumes after that yield and checks strictly increasing targets.

hgl-rust: partial

- The engine checks rising targets including skipped ones, publishes current changes and holds future ones until their wake. A failed write stops the body at the yield (ERR-17). Generated code gives each yield with its place. A computed position or field that the type does not have fails the write when it is due (`Late`, TYPE-16f, #5667). `capture` in generated graphs is left.

## SOURCE-4

analyser: done

- Proposed SOURCE-4 rejects a source's `return` with a value and a `yield` inside a block or an `if` whose value is used. The proposed catalogue codes are `source.return_value` and `yield.in_value`.

hgraph: done

- Completes on a bare return or body end, retaining locals across suspension. A
  source's `while` with no condition is `while (true)`: the body suspends at each
  `yield`, and `stop` runs when the run ends with it suspended there (SOURCE-1).
  A valued return has a defensive target report.
- A source instance with an empty field layout or with every yield removed by a
  constant field guard completes without publishing.

hgl-rust: partial

- Lowering cuts the body into stages at each yield, and generated code is a state machine of them. The locals that two stages share lie in the frame. It ends on return or completion and starts fresh in a new instance. Restore is left.
