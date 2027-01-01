## RED-1

hgraph: partial

- Fixed-size list reduction runs both HGL candidates. The native growing-list ordered fold also accepts distinct member and accumulator types. Scalar sets take lifted value callbacks. Exact-member growing-list trees, temporal set callbacks and dictionary reduction await #370.

hgl-rust: partial

- Generated code reduces the values of a dictionary of scalars, and a list of a fixed size
  whose members and result are scalars of any two types (`hgl_rust`'s `graphs::reductions`,
  #5193). Tests: `tests::reductions`, `generated::reductions`, `reductions_on_the_sdk`.
- Left: a list that grows, a set, and a struct or a collection as a member or a result.

## RED-2

hgraph: partial

- The fixed-size HGL folds skip invalid members and recompute after withdrawal. A step runs while both its accumulator and member are valid. A step that stops starts again with fresh callback state. A tree without any valid member gives its identity if supplied and otherwise has no valid output.
- A nullable combiner over a fixed list of nonnullable members gets null for each invalid position. A held null in a list whose members are nullable is passed as a valid member. The nullable tree starts on the first list publication and takes no part of its zero.
- The SDK case `fixtures::nullable_fixed_list_reductions` runs the #2351 trace with the ordered and tree folds in the pinned Core `mapping.hgl`. The pinned traces in `reduction_members` remain `no-run`.
- Left: Core's `nullable_reduction_member` gives null for a partly valid fixed list (hgl_core#748). RED-2 passes that member as it is. A lifted value callback waits until the list is whole (FN-12). The #2351 trace checks the pin's current behaviour.
- For the native growing-list candidates of hgl_core#871, the target publishes a null for each gap before applying the step guard (#3672). Exact member types still skip gaps, including a gap in a list of nullable elements. The pin lacks these two native declarations, so the emission tests supply them. The bundled lifted value candidate still reads the list whole.

hgl-rust: partial

- Invalid positions drop out. A step starts fresh when both inputs
  return. The tree distinguishes no members, a value, waiting for a whole
  input and a callback without a result.
- In generated code the members are scalars, which are whole while they are valid, so no step
  waits (#5193).
- Left: a function that takes each position as null, and members that can be valid and not whole.

## RED-3

hgraph: partial

- A fixed-size tree fold starts from the first valid member and visits the remaining positions in order. It forwards the only valid side of a pair. A list of size zero follows its `zero`, and without one has no value (RED-2).
- The pinned nullable tree forwards an invalid intermediate result even when the next member is valid (#4879). When the core pin fixes this, move [the standalone reproducer](../../../crates/hgl_cli/tests/fixtures/demo.nullable_tree.hgl) into the hgraph `fixtures/collections` suite.
- The nullable growing-list tree groups from the left, starting at position zero, even when it holds a gap. Only an empty list uses the supplied identity. The candidate must preserve the actual collection type through selection to exclude fixed lists (hgl_core#871).
- Scalar set trees with lifted value callbacks group from the left in set iteration order (RED-4). Exact-member growing-list and dictionary trees await #370.

hgl-rust: partial

- The tree over a dictionary groups by its slots. One change calls the function once a level at
  most (`generated::reductions`, #5193).
- Over a list of a fixed size lowering names what core's own fold combines
  (`hgl_lower::wire::FixedFold`), and the engine folds with it in the order of the positions
  (`Wiring::reduce_fixed`). Left: a nullable tree, and a list that grows.

## RED-4

analyser: done

- A set or dictionary candidate requires both laws. An ordered function does not admit a dictionary reduction.

hgraph: partial

- `set_reduce` groups scalar set members from the left for a lifted value callback. The first member starts the tree. An empty set gives the supplied identity or has no valid result if none is supplied. See `reductions` in `docs/cheat-sheet/options.hgl`.
- Temporal callbacks, composite members and dictionary trees remain open (#370).

hgl-rust: partial

- A dictionary is reduced by the candidate that the analyser chose, with a value function, a
  node or a graph (#5193). Left: sets.

## RED-5

lowering: done

- Turns a growing-list ordered fold's callback into a child graph. It records whether the member parameter takes gaps as null (`hgl_lower::wire::mapping`).

hgraph: done

- Ordered folds wait for their required zero and visit positions in order.
  An omitted zero rejects during candidate selection.
- A growing-list callback retains captured values and reads captured connections
  (FN-14). A captured connection's tick re-evaluates the fold, and a returning
  member starts its callback with fresh state. A fold inside a branch or another
  child graph captures that graph's own inputs (CTRL-2, #2120). A struct or fixed list
  made of separate connections is captured by its parts, and a `ref` reader gets its
  designation in the step (EXPR-9, EXPR-15, #2614). A change of list length
  publishes the result again even if its value stays the same.

hgl-rust: partial

- Over a list of a fixed size generated code folds from the seed, which it waits for, past the
  positions without a value (`Wiring::reduce_fixed_ordered`, #5193).
- The engine's fold by hand over a list that grows uses dictionary keys as positions. Left:
  that list as a connection.

## RED-6

hgraph: partial

- The fixed-size tree fold uses the supplied identity when no valid members remain. It combines valid members without applying the identity.
- The native nullable growing-list tree for hgl_core#871 uses a non-null identity only when the list is empty. A gap counts as a position, including after the list switches sources (TIME-10).
- Scalar set trees with lifted value callbacks use a non-null identity only for an empty set. Without one the empty result is invalid. See `reductions` in `docs/cheat-sheet/options.hgl`. Exact-member growing-list and dictionary trees await #370.

hgl-rust: partial

- The tree uses its supplied identity only when no valid member
  remains. It can be a constant, a connection, or a connection that can be null, whose null
  counts as none given (#5193).

## RED-7

hgraph: partial

- `reductions` in `docs/cheat-sheet/options.hgl` uses the declared laws of `add_` and `mul_` on `set<i64>`. Coverage of the other native trees remains open (#367).

hgl-rust: partial

- The laws that `add_` and `mul_` declare select the tree over `i64` and `f64`, in
  `generated::reductions` (#5193).
- Left: `+` of collections.

## RED-8

hgraph: partial

- A null identity in the native nullable growing-list tree counts as omitted. An empty list then has no valid result, including when a live identity changes to null (#3672).
- `reduce` in value code runs as Core HGL. Target tests for the remaining value cases are pending (#2513).
- The pinned Core suite includes a nullable combiner on a growing list, with its zero returned for an empty list (hgl_core#911).

hgl-rust: partial

- A null identity of a tree in a graph counts as none given: written out, and as a connection
  that is null or becomes so while no member is valid (`Wiring::present`, `generated::reductions`,
  #5193).
- Left: `reduce` in value code but where it has no member (`value_reduce_of_nothing_fails_in_a_test`),
  and an ordered fold that starts from null.

## RED-9

hgraph: partial

- `child_sinks` checks that two fixed steps reading the same member connection each run their own sink (FN-3). The growing-list case checks print order.
- Left: check step ranks for growing lists, sets and dictionaries.

hgl-rust: partial

- Over a dictionary the steps run in the one node of the reduction, a step after those whose
  result it takes: in that node itself by a value function, and as child graphs by a node or a
  graph (`hgl_engine`'s `fold`, #5193). Over a list of a fixed size each step is a selection in
  the graph around.
- Left: a list that grows, a set, and a reduction by a graph in a member of a mesh.
