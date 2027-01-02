## TIME-9

analyser: partial

- A plain struct test in a graph composes a branch. A node rejects tests, casts, ordinary local bindings and atomic publications that need the whole value of a plain abstract input, including a pack entry or the result of a block or conditional (TIME-9a, EXPR-34, #3868). An arrival in a window and a value given to an atomic place in `out` need it too (TIME-7, TYPE-11, #4170).
- Lowering keeps the source of a graph call, joins temporal alternatives per part, and checks the parts supplied to lifted calls. A live index or a negative offset into a growing list can select or replace any position (TIME-9a.1, GEN-21a, #3868).
- In `examples.shape_held`, `moved_end` can select either struct, so the cast requires `struct.unknown` at graph construction. In `fixed_end`, the same offset selects the square alone, so the cast to a round gives null and the expected trace is `[0.0]`. The declared list type decides this even when the supplied list has a fixed size.
- On hgraph a connection declared as a plain abstract struct keeps what it was given through graph calls, bindings, parts and a selection, and a node has the declared fields. A test, a cast or a lifted call that the graph cannot answer fails with `struct.unknown` as it is built (`<hglrt/given.h>`, #3967). A rebound field leaves the struct, and a part that stands for none does not count (TIME-9a.1). What a graph knows of a connection goes with it into a parent's type, a part and a branch. What follows a returning `if` or `switch` knows of a binding only what all the branches that reach it give (CTRL-14, `Shared::settles`, #2429). A binding of a type that only holds a plain abstract struct is reported there. Tests: `fixtures/struct_connections`.
- A struct with a nullable struct or tuple field is given for its plain abstract parent on hgraph as any other is: a test, a cast and a lifted call keep the concrete child (TIME-9a.1), and a node of the parent reads the fields that the parent declares (TIME-9a.3, `hglrt::parted`). Test: `given.nullable_fields` (#5343, #5464).
- A fixed write replaces the source of its part. A moving key or end-relative index keeps both sources possible at each part. A fixed read follows the common concrete fields through nested parts. A dictionary admits a structure-only read of its length when its contents are partly unknown or when the possible sources at one key disagree on a concrete struct, including in a nested field. Where each part has a concrete struct, length waits for complete fields at every depth, including the fields of the current replacement (TIME-9a.3, FN-11). A live read of a common concrete struct carries its fields through branches and member replacement. Only surviving fields affect admission and ticks (FN-6, FN-11, EXPR-15). After admission a gap in a whole list follows TIME-1 at every depth (FN-12). The casts in `moved` and `moved_end` fail with `struct.unknown` at graph build (`given.held`, #4054).
- Hgraph lifts `len` on an optional list of structs with window fields using the list connection. An omitted input with no default gives no length (TIME-9a.3, TYPE-14, `sheet.nodes`, #4750).
- Hgraph checks the selected child's validity before reading its size or keys, testing membership, or iterating it (TIME-1, ERR-14, TIME-9a.3). A position of a row that a loop binds is such a child too (#5189). Forwarding the child still publishes only its delta (TIME-7). Tests: `given.checked_children` (#4263).
- What core's `map` gives a child graph has the struct that every entry of the dictionary, or element of the growing list, has. The child reads the fields beyond the declared ones by its own key through captures of the graph around (`<hglrt/given_children.h>`), some nodes for each entry in each child. An entry of the result has the declared struct. An ordinary value of an abstract struct wired as a connection has the value's own (`given_constant`). The code that makes a struct registers it (`emit/struct_constants.rs`), so a library can wire one that only its caller, an application or a test, can name (UNIT-14, TST-1). Tests: `given.mapped`, `given.constants` (#4055).
- Hgraph keeps the common struct of each selected output, field and position. Each selection keeps a named position’s common struct through later selections, including all moving writes that can reach it (IDX-7). An unknown producer at another position still prevents a whole read. Capture arguments and results of a plain abstract struct, or of its nullable beside the null mark (TYPE-9), carry field samples between hosts. A silent key change preserves membership without restarting capture (ERR-8.3). A continuing window keeps its departures (END-9). Ordered reduction uses a common member struct. Its accumulator has the struct that the seed and the steps share, where a null seed or member has none, and else the declared one: the step is wired again until that is settled, and its wiring calls are made once (`Recomposition`). A `dispatch` that chooses as the program runs gives each child what the connections beside its selector were given (GEN-39e). The result of any `dispatch` has the declared struct (GEN-39a.4). Constants and lifted calls can use structs, tuples and lists containing abstract fields. A growing list contributes only its live positions, including moving writes at their resolved indices (IDX-7). A gap in a whole argument fails after admission (FN-11, FN-12). What a branch gives is packed with a call table of the branch's own (#5189). Tests include `given.boundaries`, `given.crossings` (#5250) and `review.capture_results` (#4724).
- Left on hgraph (#4746) are whole dictionaries in lifted calls, whole reads of selected lists with unnamed producers, composite capture slots, captured references to plain abstract results (FN-16), capture or reduction of descendants with nested abstract fields, a fold that gives its gaps as null to a nullable of a plain abstract struct (RED-2) and a connection with one in it across a dispatch on a round (GEN-39g, #5387). On hgl-rust, the rest of it (below).
- `modified` and `delta_value` of `out` or a place in it, including a field of a nullable struct, and `removed_value` of a window that is one, are `out.tick_read` in a `when`'s condition, its body and `stop`, and that code alone (END-3). Of a `ref` result only `modified` is: the others are `ref.read` (FN-16). In `start` each is the lifecycle error alone, as one of an input is
- `valid`, `all_valid` and `last_modified` take a child of `out`, `out.bid` or `out[key]`, alone, and so does an `endpoint<T>` parameter (#4602). It is named and not read, and a test of it admits nothing, as a read of `out` is checked when it runs
- In a node's hooks the endpoint operations are read as the forms they are, by their name or through an alias of core, `c::valid(a)`, whether core declares them or nothing does yet: `valid`, `all_valid`, `modified` and `scheduled` are bools, `delta_value` the `delta<T>` of the input's type (TYPE-16), or where its place takes a `result` that result (ERR-14), `last_modified` a `datetime?`; each takes a temporal input of the node by its name, or `out` (`endpoint.argument`), and `valid`, `all_valid`, `modified`, `delta_value` and `last_modified` a child of one, `parts[1]`, `quote.bid`, `parts[i]`, alone (END-8); an `atomic<V>`'s field is no child; a selector may stand with no argument or with several inputs, and `valid` and `modified` with `[]`
- Native endpoint packs borrow each matched temporal input without reading its payload, including entries forwarded in a hook. A literal, local value or computed payload given to a borrowed slot reports `endpoint.argument`.
- An `endpoint<T>` parameter of a native value function is given an input by its name, `out`, or a child of either, in a hook, and its payload is not read; anything else, and any argument in a graph or a value function, is `endpoint.argument`
- A hook's value lambda can pass a captured input to that parameter before the input ticks. The borrow admits no payload read (FN-14, TIME-1, #3190, tested in `endpoint_capture`).
- Its default retains the endpoint expectation in the cold defining scope (UNIT-7, UNIT-8), so an ordinary value cannot supply the borrowed binding, even where the payload type remains generic.
- Core declares the endpoint operations, including `delta_value` (UNIT-12)
- `scheduled()` in a node that injects neither `scheduler` nor `alarm` is `inject.no_scheduler`: in a hook, a `state`'s or a `cache`'s initialiser, and a source's body (SOURCE-1)
- The unqualified call still selects the wake when the same name binds a declaration or a local (UNIT-10).
- `scheduled()` in a value function, a graph or a test, which is no node, is `scheduled.outside_node` (FN-9)
- `scheduled()` in `start` or `stop` is `scheduled.lifecycle`, wherever it stands in the hook, beside `inject.no_scheduler` in a node that injects neither
- `scheduled()` in an anonymous function is judged where the function is written, each of the above (FN-14), wherever it is called; so is every endpoint operation in one, by what it is given (`endpoint.argument`: the function's own parameter or `let` is no input), how many arguments and generic arguments it takes, and the type its generic argument names
- `scheduled<T>()` is the selector and is judged as `scheduled()` is, and takes no generic argument (`generic.argument_count`): core declares no function of the name
- `is_active`, `activate` and `passivate` take only a direct temporal input, and `all_valid` only a list, tuple, struct, dictionary or window (`endpoint.argument`); a test of `all_valid` guards as one of `valid` does
- `valid`, `modified` and `all_valid` name direct temporal pack entries by constant key (FN-19). `is_active`, `activate` and `passivate` on an entry obey the direct input's lifecycle checks (TIME-5).
- `delta_value` and `last_modified` take a pack entry by constant key, including through a pack alias. The delta requires that entry's admission and uses its endpoint type. Both operations also observe a child of a fitted heterogeneous pack entry. `is_active` reports the fitted child as an indirect input at the instantiating call (GEN-7).
- The core function `is_active` resolves by its declaration and returns a `bool` in a handler or in stop
- Core's `removed_value` resolves by its declaration, which takes a window's endpoint; where its place takes `result<V, error>` or `result<V, error>?` the place says what V is, and the read is of that result (ERR-14); given no window it binds nothing of the window's sizes (`generic.unresolved`)
- In a guard it sets neither subscription nor validity
- An `endpoint<T>` result or state member rejects with `endpoint.position` (TYPE-12).
- A native candidate that takes an endpoint for a parameter its operator leaves
  unmarked is `impl.parameter` where it is declared (GEN-6c, condition 5). FN-15 has
  what is left for a `var` one.
- Left: The analyser accepts `scheduled()` in state initializers and inline
  callbacks in a node with a scheduler.

lowering: partial

- `Ask` keeps direct endpoint questions and their ordered inputs. Child paths remain typed (#3556).
- Says what wakes a node beside its inputs, its scheduler or its alarm (`hgl_lower::nodes::Timer`), and selects a child of a connection as a step of its own (`hgl_lower::wire::children`).
- A struct field, tuple or list position, or dictionary entry of a nullable connection is selected from that connection (`Selector::Payload`), and nothing is read (TYPE-9, #3935, GEN-21h).
- `hgl_lower::endpoints` orders child selectors in hooks, follows declared types to
  distinguish endpoints from payloads, and identifies optional reads under admission
  and positions for invalidation (TYPE-9, TYPE-11, TYPE-14, END-8, END-11).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Writes observation and activity calls on supported endpoints, including borrowed
  arguments to known native helpers and scheduler wake detection.
  For an alarm, `scheduled()` uses the active inputs on entry (TIME-11).
- Reads an optional child that is not valid as null under `all_valid` of its parent, and
  `valid` tells it from a published null (`hglrt::admitted_value`, #2065).
- A nullable list or dictionary keeps its positions or entries. A graph selects them from the held port. A hook that reads one through null raises `value.null` (`demo.nullable_collections`, #2587, #2351).
- A position of a list that is a nullable struct or tuple keeps its own null and children, and a list with another valid position stays `all_valid` without it (`demo.nullable_list_rows`, #1604).
- A nullable struct or tuple has a child for each part. One ticks alone, a published null invalidates each valid child and wakes what reads it with `modified` false, and a value read through the null raises `value.null` (#1605, #3935). Tests: `demo.nullable_children`, `demo.nullable_ports`, `demo.graph_slices`.
- `valid` and `all_valid` of a list ask each position by its own form: a struct that a
  write reached and that holds no value is not valid (#2081).
- Asks a child of `out` through the view that its writes go to, so the answer has the writes so far.
  A node that asks `last_modified` of one holds its writes, a single one too, as a write published where it
  is made would move the time (#4602), for every form of a result (#5262). A part of a `ref` result has the time of the reference (#5263).
  A core native borrows a child of `out`
  through the same view. Tests: `review.own_tick`, `demo.cancelled_parts`, `demo.cancelled_references`.
- Left: Reports unsupported endpoint views, `modified([])` used as a value in
  `stop`, and `scheduled()` in a state initializer or an inline callback.
  END-5 records changes of input activity during stop.

hgl-rust: partial

- The engine dictionary distinguishes empty publication from having only unset entries. A hand-wired record with fields loses its value when the last valid field goes. Its key stays present. A zero-field record is valid on publication (#3860). Generated child endpoint operations remain open.
- Hand-wired windows distinguish `valid` at the first arrival from
  `all_valid` at the minimum count or span. A duration window emptied by
  exits stays valid and loses readiness (#3798).
- Scalar whole-input queries use `valid`, `modified` and the lowered activity
  of a fixed input. Reads of `out` see the scalar after writes in the current
  evaluation.
- `scheduled()` is read as the node is entered. `activate`, `passivate` and `is_active` of
  a whole input use the engine's `Activity`, and a node that switches none has none.
- The engine confines `is_active` to the node's input positions (TIME-5).
- `valid`, `all_valid` and `modified` of a struct, a tuple or a fixed list that a
  node is given, and of a part of one at a position that is written out (#4543).
  On fixed outputs, `valid` and `all_valid` see writes so far (#4547).
- Left: switching a part of an input or a `ref` input, and `last_modified` of a whole input.
- A graph carries a struct connection with its leaf and a wire for each field, through calls, bindings, field writes and an `if` over an ordinary value. An `eval`'s trace has the declared type. A child of a null struct or a silent graph result never ticks, even inside a node input. Replacing a field supplies its wire and leaves the other fields unchanged (CTRL-14, GEN-21c, #4830). An open test or cast fails with `struct.unknown` before the first cycle (TIME-9a.1–2, #3968).
- A field can also be an enum, a nullable, a tuple or a fixed list, and the struct generic. A fixed list and a dictionary can hold structs, and a value function is lifted over one (#5302). `all_valid` of a struct, a tuple or a fixed list does not ask a part of a nullable type. An unset one read at an index or a key known as the node runs is null only under that guard, and fails with `value.unset_read` without it, in generic code too (#5947).
- A field can be a window. `all_valid` of it asks for its minimum, and that of the struct only for a value (#5316).
- Left: a field that is a nullable struct, a list that grows, a set or a dictionary; struct constants; and a choice made as the program runs between abstract structs (#4056).
