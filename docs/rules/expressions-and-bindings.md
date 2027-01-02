# Expressions and bindings

`expressions-and-bindings.md`

## EXPR-1

parser: done

- Precedence, associativity, grouping; a tuple has a comma

analyser: done

- A chained comparison is typed as written, `(a < b) < c`, not as a conjunction
- Parentheses preserve the declaration selected by a named call (FN-17) and the node requirement for `scheduled()` (TIME-9). Instance replay, result-tag checking and fixed-size slice arguments use the same callee through grouping (GEN-7, ERR-13, GEN-19f, #3834).
- Parentheses around `ok` or `err` preserve the list or set reading of the payload during candidate ranking (ERR-13, GEN-5g, #3840). Tested in `operator_literal_options`.

## EXPR-2

analyser: partial

- In a value function, a hook and a graph, the arguments of a value function's call, positional before named, and of a struct's construction, all named; duplicate, unknown, missing, surplus and mistyped arguments rejected
- A named operator call, and a symbol's configuration, may name an option its candidates declare
- Written `getitem_` and `getattr_` calls reject a positional argument following a named one at that argument (`argument.order`, #3120). Tested in `element_reads`.
- Binds, indexes and spreads homogeneous and reflected packs. Ordinary generic
  calls use their fitted parameter types. FN-17 and GEN-7 record remaining callback
  and forwarded type-evidence limits.

lowering: partial

- Graph wiring holds arguments that act or can fail in evaluation order, written arguments before defaults; it names each temporary before its use and holds earlier arguments across a later rebinding, named calls included (`hgl_lower::wire`, #1656).
- Graph calls and eval entries hold earlier arguments across a later `var` call (FN-15). Tested in `selection::wire`, `runs` and `demo.timing`.
- Hook operands use the call ordering rule, including checked reads. Changes include blocks with statements and calls that can assign a place through a `var` argument (FN-15, #3556).
- A value call holds its arguments in the order written and says whether each is evaluated before the next (`code::Call`, #3713). Tested in `node_calls` and `tests/check.rs`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Materializes arguments that can change state or fail in written order, before filling
  omitted defaults. Applies this to calls, constructors, lifted operands and entry
  calls. A scalar output payload read in a hook can fail when unset (TIME-7), and
  a native type's property wherever it is read (NATIVE-6).
- Holds earlier values across a later `var` call in tuples, dictionaries,
  field and error construction, indexing and nullable or boxed equality.
  Tested in `demo.var_places` (FN-15).
- Emits statement-block field defaults for concrete and specialized structs
  (UNIT-8, TYPE-5). In the emitted forms an omitted field default can propagate
  a failure. Calls with no resolved target or argument slot have defensive reports.
- Left: not itemised; the target reports each form it does not write.

hgl-rust: partial

- Scalar native calls in node handlers use lowering's hold decision. Named
  arguments reach the native in parameter order after any ordered evaluations.
  The release tests cover two failing operands in positional and named calls
  and skip both operands in an untaken arm.
- Lifted native calls visit operands in written order for the first refusal
  (ERR-9) and wire connections in parameter order. See `natives::tests`.
- Graph calls keep a mutable local's connection when a later argument
  rebinds it (#5028). Tested by the generated Rust composite argument regression.
  So do a comparison, a lifted call and a tuple, a list or a struct that is put together
  (CTRL-14, `graphs::rebinds`, #5868). Tested in `an_operand_is_read_before_the_next_rebinds_it`.
- A graph call works out each ordinary argument in the order written, and reads a `var` in
  its turn where another argument is worked out. One that is written before a connection is
  worked out before what wires that: lowering says how many producers come before it
  (`Ordinary::after`, #5310). Tested in `a_setting_comes_before_what_a_later_argument_wires`
  and `a_map_takes_its_settings_as_written`.
- Left: general HGL value function calls and passing places.

## EXPR-3

analyser: partial

- A function, mesh, operator, type, constant or generic parameter used as an assignment root reports `binding.immutable`. The value and the rest of the body are still checked.
- A local has the type written or its first value's; only a `var` is assigned, with a value of its type; a `var` is read only once assigned, through `if`, `switch` and loops (CTRL-11)
- In a graph a local is a connection or an ordinary value by its first value
- A `var` of a graph declared with no value takes the category of its first assignment
- In a value function, a hook and a source an assignment names a place inside a value, `point.x = 1`, `row[0] += 1`, `book["a"] = 1`: the root is a `var`, a `state`, a `cache` or `out`, a `let`, a parameter and an iteration binding are read-only all the way down (`binding.immutable`), the value is of the place's type, and a compound assignment in value code reads the selected place after the right operand (EXPR-18)
- A graph local's annotation checks its type. A typed binding keeps its
  initializer's value or connection category.
- A clean by-place argument reading keeps the assignment and category it
  settled on an existing local for the following arguments; a discarded
  reading restores them (GEN-5, CTRL-14).

optimiser: done

- Plans an in-place append for a local `str` variable with the built-in `+=` and splits independent string concatenation pieces (TYPE-1). An expression that can write the destination is evaluated whole, and appended to what the destination then holds (EXPR-18).
- Plans an in-place append for every place that holds a `bytes` or a `bytes?` (TYPE-1, #2824).

lowering: partial

- A value `let` of a hook (#3296) or a value function (#3782) records `Own` or `Refer` in `hgl_lower::code`.
- A value function records `Var` with its type in the local table and `Set` for whole-local assignments (#4426).
- The copy rule says where a binding takes a copy, so that a later write does not change what it holds (`hgl_lower::copies`).
- A hook's assignment to a part of a `var`, a `state` or a `cache` has a `SetPart` beside the typed statement (#5200).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Emits immutable and mutable bindings, assignments to supported places, and copy-
  before-write where later mutation would otherwise change a held value.
- An ordinary list assignment counts a negative index from the end for both
  growing and fixed lists. An index outside the list fails with
  `value.index_out_of_range`.
- A plain assignment evaluates its indices, then its value, and then looks its
  place up (GEN-20a, FN-15).
- A field of an abstract struct is a place through its class's `_place_`
  function, which gives the value a copy of its own where another shares it
  (`hglrt::owned`).
- Left: Unsupported assignment places include graph connection children other
  than struct fields and tuple positions (EXPR-15). A connection local must be a
  `var` for whole reassignment.

hgl-rust: partial

- Emits immutable scalar and nullable-scalar locals in supported node handlers.
- A `var` of a node's hook and what assigns it (#4543).
- An assignment, plain or compound, to an element of a list or an entry of a
  dictionary, in a local of a value function or a test (#4682).
- The same of a field, a tuple position and a nested place (#5199), and in a hook and in a
  source, of a `var`, a `state` or a `cache` (#5200).
- Left: a place that goes through a nullable, and other value types.

## EXPR-4

analyser: partial

- In a graph each value is a connection or an ordinary value: a temporal parameter and the result of a temporal or lifted call are connections
- A reassignment across the two is rejected (`binding.category`, with CTRL-14)

C++ rebinding is recorded under CTRL-14. A whole connection reassignment
rewires subsequent reads, and earlier aliases keep their original connection.
A supported temporal branch selects the replacement or the previous connection.

## EXPR-5

analyser: partial

- A value fits the type its place expects, in a value function, a hook and a graph; an integer literal is an `f64` where one is expected, the `f64` of its value (UNIT-13: `let x: f64 = 1` binds `1.0`), and a result or nullable value takes the form its place expects (ERR-12, ERR-15); `null`, a tuple and a sequence take the expected type, and so does a child read checked when it runs (ERR-14)
- A graph instance rechecks newly known values against established field, tuple, list, set and dictionary entry types (GEN-7).
- A dictionary literal in a generic graph takes the type of its keys, and that of its values, once the entries that wait for the instance settle, a late `f64` widening the literals beside it. The key's type is checked then (EXPR-9, GEN-7, TYPE-1). A generic call among the keys or values, or a collection, `if` or block that holds one, is read again in the type they share, which decides its generic arguments also where the type it has alone fits (GEN-2, GEN-2b, EXPR-5, #2977). A late `f64` key beside `id(1)` reports only `key.unstable` (TYPE-1, ERR-9, #4707). The settled type also supplies a generic call's missing result parameter (GEN-8, #4693) and reaches both generic calls in an `if` before their results are compared (CTRL-13, #4695). An open `W?` result alone leaves `W` unresolved. Beside an `f64` in either order the column is `f64`, or `f64?` with a `null` entry (TYPE-14, EXPR-9). Tests: `late_arguments`.
- A graph instance refits an assigned list literal's known entries against the element type established by the inferred variable's initializer (EXPR-3, GEN-7).
- What is read again to learn its place's type is counted for each statement, so a statement is judged the same whatever comes before it; one that needs more than its bound, 10,000 and 16 for each node of its syntax, is `reading.limit`, and is not accepted. Three forms keep their first reading, so that it does not multiply where they nest (#5298). Tests: `reread_budget` and the unit tests
  - An entry of a pack declared for a function, where it has its whole type alone and its place is that type (FN-8). Read again, and counted: one that takes its type from its place, which is a collection, a `null`, a `.member`, an `ok` or `err`, a list comprehension, and an `if` or a block that ends in one or a block that ends in an integer literal; one whose type the call writes or another argument gives; and each entry where any argument of the call, of the pack or not, holds a block with more in it than literals (CTRL-10)
  - The entries of a dictionary in an open place, where every entry can stay and none is reported (EXPR-9). In a column whose type is whole, an entry stays where it has that type alone and nothing in it turns on its place: no generic call, collection or `.member`, alone or as the value of an `if`, a block or an operator's operand (GEN-2). In a column of which nothing is known every entry stays, but for one that waits in a generic graph and is a generic call, or an `if` with one as an arm, whose result the column can supply (GEN-8). In a column known in part all are read again
  - An argument of an operator that takes a function, such as `map`, where it calls an operator or a function with no generic parameters and has its whole type alone, or is rejected (FN-17, ERR-9). Read again: a call of a generic function, one whose type settles late, and each where the call writes its type pack, is settled in an instance, or has an argument that holds a block with more in it than literals (CTRL-10)
- A reading of an argument or an anonymous function is kept for its statement by its node, the type expected of it and the state it is read in, the membership alternative being tried included (GEN-3), and is used again where the same reading recurs: a candidate's trial or the committed read. A reused reading is not counted, so callbacks nested through an operator are read once for each level (FN-17, #1039).
- An operator call whose result is a closed scalar type every candidate gives, a comparison among them, is read once whatever type its place expects: comparisons nested to any depth and such calls nested forty deep are judged (GEN-5, #1039). Left: a call whose result its place decides is read again for each type a trial expects of it, and its nesting still meets `reading.limit`; an operand first read with nothing expected is counted before its retry is known to be kept
- A written generic value argument that is a live connection rejects with
  `generic.argument_constant` (GEN-8).
- Left: A required-constant call to a `const fn` can pass checking without its
  failure being reported (UNIT-13, ERR-9).

lowering: partial

- Records integer literal widening in hook values as `Convert` (#3556).
- Left: conversions inside still-typed constructions.

hgl-rust: partial

- Emits a lowered integer literal widening to `f64` in a written node. The native probe
  checks an integer that rounds on conversion.
- Left: other conversions and target value types outside scalar node emission.

## EXPR-6

analyser: partial

- The Boolean connectives and `!` take bools, reading a fallible or nullable operand where a bool is expected (ERR-12, ERR-15).
- In value code, `!`, `&&`, `||` and a chain report the tie of their operator's candidates, `operator.ambiguous`, where a program declares one (GEN-5, #1279). Those of a `when` header join its forms and select none (TIME-3). Tests: `operator_symbols`.
- In a constant, a right operand that fails is held where the left one names a generic parameter: each instance decides whether `&&` or `||` skips it (GEN-7l, GEN-8c). Tests: `scalar_comparisons` (#5429).
- Composition selects core's Boolean operators, with unparenthesized chains selecting `all_` or `any_` over their operands. A graph instance selects after any deferred operands settle (FN-6, GEN-7, OPS-5).
- Boolean category probes defer nested scalar-flow retries to the real read, so 24 nested guards can each read the binding they refine without exponential rereading. Scalar subtrees retain their own short-circuit facts inside a temporal outer form (ERR-12, FN-6).
- A compile-time constant short-circuits (`constant`): the right operand of `false &&` and `true ||` is not needed where it is a parameter, a constant held by its name, or one whose evaluation fails, which is then no failure (`const NO: bool = false && (1 // 0 == 0)` is `false`); one of no type is held to a `bool` still
- A named struct keeps the offset requirement of the fields it evaluates. A skipped comparison of a zoned literal’s property needs no offset (LEX-12, `left_out_offsets`).
- A skipped Boolean call on a zoned literal or its property keeps its type through `!` without evaluating the argument, including when a struct default decides the guard (GEN-2d, LEX-12, `left_out_offsets`).
- A generic value argument keeps each `!`, `&&` and `||` around comparisons of boxes that wait for the run, in its instance key and in the instance, which short-circuits as it runs (GEN-8, GEN-13, #4571). Left: a connective with an operand of another kind that waits for the run, as `COUNT == 3` with `COUNT` held by its name.
- In a handler with manual validity, a leading `valid(input)` guards a read of
  that input on the right of `&&`. The reversed order reports `payload.unguarded`.
- A configured `&&` or `||` is the call of its candidate in value code and a graph. Its left operand guards nothing in its right one, and what either tests is not proved after it (EXPR-20, ERR-12). Tests: `is_tests`, `selections`.

lowering: partial

- Hook values keep `Not`, `And` and `Or` with their conditional operands (#3556).
- A composed null test that guards a later read of the same nullable connection uses temporal selection. The selected arm supplies the remaining operands or the connective's short-circuit value, including in chains grouped with the same connective (ERR-12, CTRL-2, CTRL-13, #4317).
- The guard applies to immutable connections. An unconfigured `!` reverses the test. Lowering finds reads throughout an operand, including in projections, constructed values and block statements, and follows a projection's base through block tails and conditional arms. When a separate operand assigns a local, directly or through a `var` parameter, only the operands needing a guard are selected (ERR-12, CTRL-14, FN-15, #4427).
- A block's `let` can name the tested connection, directly or through a block or a conditional. Its reads are guarded when every connection it can come from is tested. Otherwise the `let` adds no guard (EXPR-3, CTRL-10, #4569). Passing a `var` by value to an anonymous function keeps the whole continuation in the selected branch, including calls that use other inputs (EXPR-3, FN-14, FN-15, #4482).
- Left: an operand that both assigns and needs selection is refused (`GUARDED_ASSIGNMENT`). Null-test facts are not combined across mixed connectives.

hgraph: partial

- Value code and hooks use short-circuit Boolean expressions in operand order, including
  guarding a payload read.
- A guarded Boolean chain runs the nullable read in its selected child graph. Tested in `demo.nullable_payloads` and `demo.guarded_lets` (ERR-12, CTRL-2, #4317, #4569).
- Other Boolean calls over connections wire every connected operand as an input (FN-6, FN-11).
- Left: the assignment and mixed-connective cases listed under lowering.

hgl-rust: partial

- Scalar node handlers evaluate `!`, `&&` and `||` with Rust's short
  circuiting forms. The generated Boolean case exercises all three.
- Left: these forms on connections beyond the target's supported lifted calls.

## EXPR-7

analyser: partial

- A direct value call on constants can select a tuple position or expose an out-of-range fixed list index (GEN-8c, GEN-33, #4867). A nested argument that needs a zone lookup keeps the index dynamic (LEX-12). A failed call in a required tuple index or slice part gives `constant.failure` (ERR-9).
- A field of a struct value has its type, the value's generic arguments in place; a list's element by an `i64`, a tuple's by a constant within its length (where a position below zero counts from the end, folded to its non-negative position `0..len` for downstream stages, #2934), read by the one reader (`constant`): a literal, a constant of a module, a field or an entry of one (FN-1), and a constant expression of those. An index that is no constant, or is outside the tuple, is `tuple.index`; one whose evaluation fails, `t[XS[9]]` or `t[1 // 0]`, is `constant.failure` (ERR-9); one that is a connection is `connection.as_constant` (FN-3, #1611)
- In a `requires`, an index outside a tuple written in place is `tuple.index` also where another operand settles the condition, and where a struct's field applies the constrained struct with its own parameter: each such index is reported at the outer application (GEN-3, GEN-7p). A construction whose fields give such an index reports it before a parameter that it leaves unresolved, as a call does (ERR-9, #5981). One that names no parameter is reported once, where it is written, and rejects each application and call: no field or body is checked with those arguments (ERR-9, #5814). An `instantiate` request of a function that writes every generic argument reports the same as a call, and one of an operator reports an index outside a tuple in the operator's `requires` once (GEN-8a.3, #5928, #6003; calls of an operator await #5949). The key of a positional pack entry reads an entry of a literal in an equality (GEN-10b, GEN-17). Each key that `each` or `any` binds is held to the tuple, also where an earlier key settles the quantifier. A read is tried with the keys it names alone; a nested literal read inside a tuple index selects its element without binding keys of unselected elements, and checking quantifier-key combinations for an index is bounded by GEN-13's `instances` limit (`generic.instance_limit`, #6088). Where telling whether quantifiers over `field_types` reach such an index takes more instances of one struct than GEN-13 allows one declaration, or one past its argument bounds, the call is `generic.instance_limit`. Instances of different structs do not count together (#5777). Tests in `unstated_laws` (#5578).
- An atomic list, tuple or dictionary is indexed as its payload is: the same index type, tuple bounds and result (TYPE-9, #2067).
  An outer `?` allows omission. A nullable collection held inside an atomic
  needs a non-null payload for projection in composition (TYPE-14, ERR-12,
  GEN-19e, #3120). Tested in `element_reads`.
- The analyser still wraps non-ordinary fields of an atomic struct in an extra `atomic`, as `map` over `what.legs` in `examples.atomic_fields` shows (#3865).
- A bracket read or assignment on `list<V, N>` or `atomic<list<V, N>>` checks the same integer constants as a tuple. Positions from `-N` through `N - 1` are in range. Others report `list.index` at the index, including every constant position for an empty fixed list (GEN-21, GEN-33). A generic size or index waits for its instance (GEN-7i).
- When a graph's deferred collection type settles, its bracket reads get the element type and take the implicit reads needed by the base, index or key (GEN-7, ERR-12, ERR-15). For a fixed list, reads and assignments check the retained index with the instance's generic arguments (GEN-7i, GEN-7p).
- A tuple that settles in an instance checks the same constant index and bounds, and so does a known tuple's index whose category awaited selection (FN-3, GEN-7). A nullable or result index is checked as the payload it reads (ERR-12, ERR-15). A checked position is recorded as its integer value.
- A graph member read with a deferred base retains its member name until selection can check the field or property and its implicit reads (GEN-7, ERR-12, ERR-15).
- An element of a `str` is a `str`, of a `bytes` an `i64`, and of a window in a graph its V; the index is an `i64`, and of a connection each is one, whose index may be one too. The constant reader reads an element of a `str` whose text it knows (#2935). Tests: `element_reads`.
- A date or clock property of a connection, `trade.month`, lifts and selects no child (TYPE-2, #2499). Tests: `date_parts`.
- A generic graph rechecks a known nullable or `result` base once its category settles. An ordinary value can be read, and an unguarded connection is refused (GEN-7, GEN-19e, #3194). Tested in `element_reads`.
- An index whose base has a known type outside lists, tuples, dictionaries, `str`, `bytes` and windows reports `type.mismatch`, including when that base settles in a graph instance or through concrete generic instantiations (direct, forwarded, or wrapped in `T?`, `atomic<T>`, or `result<T, E>`) (GEN-7). A set has no indexed place to assign (EXPR-3).
- A member or an element of a nullable's payload is read where a null test proves it present (ERR-12), and a result's payload through its tag (ERR-3)
- A structural projection of a `ref` parameter in a hook, `xs[i]` or `quote.bid`, selects its child, an endpoint, and reads no payload; an atomic projection of one, `quote.bid` of `ref quote: atomic<Quote>`, reads its payload and is `ref.read` (FN-16)
- A bracket or a member of a type parameter that nothing bounds rejects where it is declared (GEN-7b, GEN-19).

lowering: partial

- Both writers read the same plan for an element of a list or window in
  value code (EXPR-2, TYPE-11, #4754). The plan keeps a snapshot of the list
  before an index calls a function that writes through `var` (FN-15).
  A temporal child stays an endpoint.
- A child of a fixed list at a connection-valued index in a graph is a node
  of its own that designates the child, which its reader follows as the index
  ticks (TIME-10).
- For a growing list connection, lowering recognizes a nonnegative constant
  index and selects the child directly. For a negative index or one whose sign lowering cannot establish, including
  a `const` parameter, lowering supplies a constant connection (FN-3).
- A position of an atomic tuple and an ordinary index into an atomic list are a
  child of the one endpoint, including an input or field that may be omitted
  (TYPE-9, TYPE-14, #1404, #3120).
- An entry of an atomic dictionary, at a constant or a connection-valued key, is one
  read of the whole, together with the plain fields and positions read of the entry:
  `legs[key].qty` needs no connection of the entry (TYPE-9, GEN-21b, #4514).
- Left: another child of a connection is reported (`WIRE_CHILD`), an atomic list at
  a connection-valued index among them.

hgraph: partial

- The emitted `element_port` uses `hgraph::tsl_element` to follow a growing list's
  position across size changes and rebinding. For a position lowering follows, the
  emitted node counts negative positions from the current end and follows the child
  as the list changes. It designates no child while the list does not reach the
  position (GEN-21, TIME-10, TIME-1) (`emit/graphs/children.rs`).
- Reads of one list at one live index, of one dictionary at one key, and of one part of
  an entry of an atomic dictionary share the node that selects it, also in a child graph
  that is given the collection twice (FN-3, #4372, #4582). So do the fields of the struct
  given for an abstract element (TIME-9a.1), also after a write at a live index or key
  (IDX-7), and the key changes that wake a dictionary among them (SET-1). Tested in
  `demo.shared_calls`.
- Writes ordinary checked list and dictionary indexing, tuple and struct projection,
  temporal child access, atomic struct projection, and keyed graph references.
  An entry read from a temporary dictionary owns its value through output
  publication (ERR-6, TIME-7, #4824).
- Writes a position of an atomic tuple, and an element of an atomic list, as a node
  that publishes it at each whole publication (`hglrt::atomic_field`,
  `hglrt::atomic_element`; #1404). An index outside the list fails with
  `value.index_out_of_range`.
- Writes an entry of an atomic dictionary, or a part of one, as a node that reads it as
  the dictionary or the key ticks (`hglrt::atomic_entry`, #4514). A key that is not there
  fails with `value.missing_key` (ERR-6). Left: an entry kept as a connection, as by a
  `let`, where its struct has no temporal form (TYPE-9); an entry with a plain abstract struct in it (TIME-9a); a key
  with one inside it, as in a tuple, where a key that is one is read whole
  (`hglrt::whole_port`, TIME-9a.2); and a part whose `?` only says that it may be left
  out, `atomic<Quote>?` (TYPE-14). Tests: `demo.atomic_entries`, `emit/elements.rs`.
- Ordinary list reads and fixed-list child selections count a negative index
  from the end. An ordinary list read or a live fixed-list index outside its
  bounds fails with `value.index_out_of_range`.
- Reads an element of a `str` by its Unicode scalar values and one of a `bytes` by its
  octets, across its blocks (`getitem__str_i64`, `getitem__bytes_i64`). One of a connection
  of either, or of a window in a graph, is a lifted node: it ticks with the value and with
  the index, and waits for a window's minimum. A window that has run empty gives nothing.
  An index outside fails with `value.index_out_of_range` (#2935). Tests: `demo.elements`,
  `demo.octets`.
- A hook can read a guarded field or tuple position of a fixed-list child, and
  a guarded nested dictionary entry through its selected child's endpoint.
  The emitter reports an unresolved tuple position defensively.
- A growing list's child at a connection-valued index is the same selection. An
  index that is not valid, or is outside the list, designates no child
  (GEN-21, TIME-10, #2171). Tests: `demo.live_list_index`.
- Left: Reports unsupported endpoint operations and projection forms.

hgl-rust: partial

- Value code reads an element of a list of scalars and of a window it is given, from
  either end. An index outside fails with `value.index_out_of_range` (#4507).
- Value code reads a field, a position of a tuple and the value of a dictionary's key. A key
  that is not there fails with `value.missing_key` (#4683).
- A graph selects a field of a struct connection (#3968).
- A node reads an element of a fixed list it is given, from either end, and a graph one
  at a literal index or a position of a tuple (#4543).
- Left: other elements in a graph, and those of any other type.

## EXPR-8

analyser: done

- Parentheses group, a tuple has a comma, and `()` is the empty tuple of type `tuple<>`. A call `f(())` supplies one empty tuple and `f()` none. A value function returning `()` produces one tuple value; a no-result function still produces none. Passing `()` to a `tuple<...Ts>` parameter binds `Ts` to the empty pack. A tuple's index is a constant within its length; the empty tuple has none, and its diagnostic says so. Only a written cardinality proves a nonzero lower bound before indexing a tuple pack's position (GEN-10).

- A `_` stands in a trace of a test. In an ordinary sequence it is `trace.placeholder` at the entry, including a sequence expected to be `any` or used as an ordinary operator operand.

- A connection of `signal` or `signal?` as an entry of a tuple of which no type is expected, `(tick, bid)`, rejects at that entry with `signal.position` (TYPE-12); where a `tuple<...>` is expected it is `type.mismatch` (EXPR-5). From hgl_spec#359, ahead of the pin. An instance that binds an entry's type parameter to `signal` rejects at the call that makes it (GEN-7, I11).

hgraph: partial

- Writes a tuple with an entry that is a connection as a structural port of its positions, which makes no node: each is the connection or the constant it is given (`hglrt::made`, FN-3) (#1327).
- Writes `()` and `tuple<>` as `std::tuple<>`, an hgraph `UnNamedTSB` of no fields, in values, collections, fields, nullables and call results.
- Traces a connection of `tuple<>` and wires `()` as a constant one, which ticks once (TIME-7, #1173).
- Prints the singleton comma in tuple values and tuple delta updates in application and trace failure text.

## EXPR-9

parser: done

- Brackets delimit a sequence whose entries are all values or all pairs. Braces delimit a set when an entry is followed by a comma, or a keyed literal when followed by a colon. `{,}` and `{:}` are the two empty collection forms. `{}` and `{a}` remain blocks.

analyser: partial

- EXPR-9, GEN-2: a sibling can supply the type of an empty collection nested in a tuple, dictionary entry or list. A list that settles its own empty entries can supply the type of a sibling. A nested conditional needs context when neither arm supplies a type (CTRL-10, #4148). One with a `null` arm supplies the type of its other arm, as a `T?`, where no other entry of the list has a type (TYPE-14, #5723). An `ok(...)` or `err(...)` takes the type of its siblings and makes no entry nullable (ERR-2, #5723).
- Left: a dictionary's key or value that is such a conditional does not supply the type of its column (#5728).
- Left: the passes of a loop form do not supply one another with the type of a generic call whose result alone is open, `empty()` in `[empty(), [x]]`. Beside an entry that waits for the graph instance, a tuple, a collection or a construction that holds such a call and a block that declares or assigns is not kept for the instance (GEN-7, GEN-8, CTRL-10, #5295).
- An inferred list reports `null.context_type` when a tuple position has no context for its null, including through a block or conditional. Where the callee's `requires` gives the list its type by an equality, that type is the context (GEN-3c). Other tuple positions keep their inferred context. The incomplete entry supplies no element type for an ordinary generic call (TYPE-14, GEN-2b, #2102). A list that waits for the graph instance reports the same code, and leaves a position that the instance can still settle to it (GEN-7, #5237). So does one where the sibling is typed already and only the null's own tuple waits. Where a later argument decides the pack, a nullable position accepts the null and another reports `type.mismatch` (GEN-2b, #5380). Tested in `analyser_values` and `analyser_generic_instances`.
- A local or ordinary parameter read in braces can coincide with a constant when generic arguments settle. A set keeps one member and a dictionary keeps the last value in source order. Earlier values still evaluate, including ones that fail (EXPR-2, EXPR-9, ERR-9, GEN-7l, UNIT-13). Before substitution, matching set members in any order or matching dictionary writes in source order establish identity (GEN-7a, UNIT-13).
- Comparisons of nested constants memoize only unordered collection and type pairs (`set`, `dict`, `Type`). A failed search among distinct scalar set members or dictionary entries retains no per-pair answers, avoiding quadratic memory growth (#6032).
- A block tail or conditional arm with braces rules out scalar operands before choosing a field schema (CTRL-10, TYPE-5, #5085).
- In explicit, named and configured generic arguments, duplicate checks follow the selected arm, including guards that read block locals. An unconfigured `&&` or `||` skips the same operand during these checks as during evaluation (CTRL-10, GEN-8c, GEN-7l, EXPR-6, EXPR-20). Resolved byte strings retain their identity after a local dictionary key repeats. Projected defaults compare nested constructors like explicit fields (TYPE-25, `constant_identity`, `constant_values`).
- Duplicate checks compare plain keys and members computed by direct value calls on constants (UNIT-13, GEN-8c, #4867). A named struct comparison can decide a conditional key in an instance (GEN-7l, #5085).
- An inferred struct keeps nested empty brackets until a sibling supplies the field type. A complete tuple key is checked at the literal even when a sibling waits for the graph instance. The instance checks newly inferred set and struct keys. A complete dictionary entry before or after a sibling can type a null inside that sibling’s nested tuples and collections. Without a place or such a sibling, the null needs a type (GEN-7, TYPE-1, TYPE-14, #3115).
- Where an argument or an initializer `{a}` is a block whose value is a member of the set expected, its `type.mismatch` has a note with the set to write, `{a,}`, and for a generic value parameter only where `a` is a constant (CTRL-10, #5688). Tests: `dependent_packs`.
- Brackets are always a list, and a set or a dictionary stands in braces. Left: the entries below that read brackets as a set or a dictionary are the earlier rule, which the compiler follows until #4064 (hgl_spec#699).
- Until then brackets whose final reading is a set or a dictionary have the compiler's own warning `sequence.braces_expected`, at the literal, with the text to write: `{8,}` for one member, `{,}` and `{:}` for none, and parentheses where the braces need them (EXPR-10, CTRL-9, GEN-3). A reading that is tried and dropped says nothing. A generic value parameter's default and argument have it too, a literal inside a call or an `if` that computes one among them. A default whose type a call says warns once, where a call, also one of a rejection case alone, makes it a set or a dictionary. A rejection case has it too. `@suppress_warning` does not take it (ERR-10). Code: `brackets.rs`, `constant.rs`. Tests: `bracket_warnings`, `rejection_owners` (#4062).
- A sequence of values is a list or a set by the type expected, and with none a list of its values' one type, nullable when a `null` is among them; entries of two types, and entries that give no type, rejected
- A list inferred in composition with a connected entry keeps its fixed length through a binding, even when an entry becomes a connection only after generic selection. Ordinary entries in it count as constant connections (TYPE-10, GEN-7, #2087).
- List branches that settle to different types reject when the conditional itself supplies a value pack entry (CTRL-10, CTRL-13, #2152), also where one branch has its type before the graph settles the other (GEN-7, #5218). Tested in `analyser_generic_instances`.
- An inferred list with unfinished entries keeps its element type open until graph specialization can join them and widen eligible literals (EXPR-5, GEN-7).
- Brackets given to a function's parameter or a struct's field of `set<T>` or `dict<K, V>`, at any depth of its type, are that set or dictionary, and their entries say what `T`, `K` and `V` are (GEN-2, #1317, #1318). Empty brackets, `{:}` and `{,}` leave nested collection types to nonempty entries or branches beside them, in either order (#3080, #4068). Brackets with no entries reject there too where the call is an operand, as in `in_list([]) == 1` (#729). In a generic graph brackets with an entry that settles late are read so in the instance (GEN-7, #2641). Left: an operator's candidate (#1316). Tests: `generic_arguments`, `late_arguments`.
- Bracketed colon entries in an ordinary list abbreviate ordered tuples, including repeated first elements. A dictionary context reads each key and value as its declared type.
- Braces give a set or dictionary its kind. Their contents and the surrounding type determine the member, key and value types. An empty set or dictionary requires these types from its context.
- A generic call reports an invalid collection key once, including when a nested brace literal already reported the same fault in its argument. Unary and binary operators wait for graph entries that determine a braced collection's type. Deferred calls and constructors identify the argument with the faulty key. Each report covers one matching literal, even when two literals in a tuple have the same key error. A braced dictionary in an incompatible pack position reports the type mismatch (ERR-9, GEN-7).
- A keyed brace can construct a known concrete struct with bare field names, with the same field defaults, validation and written evaluation order as a named construction. A dictionary evaluates bare keys as expressions.
- A named function's empty sequence argument takes the parameter type when another argument supplies the missing type in a graph instance (GEN-2, GEN-7).
- An inline operator argument uses a list reading before an admitted set reading (GEN-5). The public parameter can supply a set directly, including through a written type argument.
- A literal a dependent argument pack captures takes the one type the candidate's `each arg in arg_keys(As) { As[arg] in {...} }` admits that it is a value of (GEN-17, MAP-2).
- A dictionary key or set member already known to repeat when its source is checked reports at the later occurrence, with the first as a related location (`dict.duplicate_key`, `set.duplicate_member`, UNIT-13).
- In a trace, timed pairs have explicit publications. `_` is admitted in a dense
  trace and rejected in a timed trace or ordinary sequence (EXPR-8, TST-7).
- A connection of `signal` or `signal?` as an entry of a list of which no element type is expected, `[tick, tick]`, rejects at each such entry with `signal.position` (TYPE-12), and the entries are not judged against one another; where a `list<...>` is expected it is `type.mismatch` (EXPR-5). So does one as a key or a value in braces, `{tick: 1}` (#1584). From hgl_spec#359, ahead of the pin. An instance that binds an entry's type parameter to `signal` rejects at the call that makes it (GEN-7, I11).

lowering: done

- A list literal of connections wires each entry in order to its own list position, one with no size in its type too.
- A dictionary written with ordinary keys and a value that is a connection keeps each key beside the connection it holds (`Parts::Keyed`). A set with an entry that is a connection, and a dictionary with such a key, are EXPR-33's calls.

hgraph: partial

- Writes list, set and dictionary literals, and sequence-of-pairs where a timed trace is
  expected.
- A set retains a member once if two value-dependent entries turn out to be equal.
- A dictionary literal whose keys the compiler cannot tell apart holds the value written
  last for a key (`dict_of`'s `insert_or_assign`).
- Writes a list of connections as a structural port where its type has a size (#1327). hgraph has no such port of a growing list or of a dictionary, so one node holds the children of each and gives each the changes of its connection in the same cycle (`hglrt::made_list`, `hglrt::made_dictionary`). The list has its elements from the first cycle in which one is valid or holds a key. The dictionary has every key from when the graph starts (#1584). A child with a dictionary in it is watched for its keys too, which change with no tick of it where they have no value (`hglrt::key_ticks`, SET-1), also as a sibling ticks and while the child has no value (#2919).
- Left: a member or a key that is or holds a `list<T, N>`, a `timezone`, a `zoned_time`, an `any` or a `tuple<>` is declined (`emit/keyed.rs`, TYPE-1).
- Left: a dictionary whose values are a nullable struct, tuple, list, set or dictionary, `dict<str, list<i64>?>`, has no temporal value, whatever its key (`entry_form` in `emit/keyed.rs`, `entry` in `emit/nullables.rs`, TYPE-9).

## EXPR-10

parser: done

- A named-entry brace directly after a symbolic operator holds its configuration. The brace needs at least one entry.
- Reads the same configuration before a call's parentheses. In a control header a configured call must be parenthesized.

analyser: partial

- A brace entry names a configuration parameter first, then a generic value parameter, then an ordinary parameter. Functions, named operators and symbol operators use this order. Rejects repeated and unknown entries and entries no candidate for the operands declares.
- The configuration of `&&`, `||` and `!` is read as the named call's, in value code and a graph (#1280). The left operand of a link narrows no read in the right one (EXPR-20, ERR-12). Tests: `operator_symbols`, `selections`, emit `checked_calls`. Configuration after a callable name awaits #363.

## EXPR-11

parser: done

- `<=>` at the comparison tier

analyser: done

- In a value function, a hook and a graph `<=>` is core's `CmpResult`, through the candidates of `compare_`, and each other comparison a bool; an outcome where a bool is expected is rejected

## EXPR-12

analyser: partial

- In a value function, a hook and a graph, an option of an operator's call, by name or as a symbol's configuration, that a candidate's `requires` reads selects the candidate, and so the result type. A selecting option is a compile-time constant. The use of the result chooses its form (ERR-15).
- A runtime value given as division's `zero` option rejects with
  `generic.argument_constant` in both the named and symbol forms (GEN-8).

## EXPR-13

analyser: partial

- The configuration of `&&` and `||` is read between the operands, and that of `!` before its operand, in value code and a graph (#1280). Tests: `operator_symbols`, `selections`.

lowering: partial

- A value call keeps the order written apart from the order of its parameters (`code::Call::order`, #3713). Tested in `node_calls`.
- Left: the forms the `hgraph` entry of EXPR-2 lists.

hgraph: partial

- Preserves the order of operator operands and configuration when hoisting evaluations,
  and of eval configuration before target arguments and defaults.
- Configured `&&` and `||` call their candidate, evaluating the left operand, the settings in written order and the right operand (EXPR-20). Tests: emit `checked_calls`, `operator_symbols`, `examples.configured_values`.

## EXPR-14

analyser: done

- A value function's declared configuration slots take graph-construction values. Both spelling forms reject a connection in such a slot (`connection.as_constant`).
- An ordinary slot can receive a lifted input, including through a symbol's braces (FN-6). The selected declaration decides when candidates use the same option name in different slots.
- An instance checks a configuration argument again if its category was unsettled at declaration (GEN-7). In a value function or hook it is a value of the invocation.

hgraph: done

- Holds numeric tolerances at graph construction. Lifts an ordinary connection such as `calendar` or `utc` as an input. Value and hook calls evaluate their configuration at invocation.

## EXPR-15

analyser: done

- In a graph an assignment into a place of a `var` is read as one elsewhere is (EXPR-3), and is an assignment to the `var`: a connection stays one whatever its place is given, an ordinary value given a connection, indexed by one, including through implicit nullable and result reads, or assigned in a branch selected at runtime is rejected (`binding.category`)

lowering: partial

- A declaration introduces storage and an assignment reuses it; assigning a field, a constant position or an element of a fixed list at an ordinary index keeps every other member of the previous connection (`hgl_lower::wire`, `wire::children`).
- Left: an assignment to another part of a connection is reported (`WIRE_PLACE`).

hgraph: partial

- C++: a field of a struct or a constant position of a tuple of a `var`
  connection, at any depth, rebinds the `var` to a structural port of its other
  children and the assigned one (`hglrt::replaced_field`); a compound assignment
  reads from the connection saved before the right operand, and an earlier
  `let` keeps what it took (#944). Whole
  connection rebinding is under CTRL-14.
- An element of a fixed list is replaced in the same way, at an index evaluated
  once, before the value assigned (GEN-21e); one outside the list fails as the
  graph is built, `value.index_out_of_range` (`hglrt::replaced_element`, #1577).
- A plain write to a dictionary or growing list rebinds the variable to a node that follows the key and the value (`hglrt::replaced_index`, IDX-7).
- So does a plain write at a live index of a fixed list. One whose elements have an abstract struct in them is unsupported, as are fields of atomic parents.
- A place in a connection of a `T?` is written as one in the T (GEN-21c.7, `hglrt::replaced_held`, #2598).

## EXPR-16

parser: done

- Reads `..<` only in a loop's iterable, with additive expressions as bounds. In a value position the parser reports the illegal range as one expression.

analyser: done

- A range binds one `i64` in each pass. In composition a bound is any ordinary value fixed when the graph is built, a local or a `const` parameter among them, in a statement and in a loop form (#2605). A live connection cannot supply a bound (`connection.as_constant`).
- In composition, where both bounds are compile-time constants, the name is a constant in each pass (CTRL-16, #1277).
- One question decides the kind of a bound, the size of the list and the passes (`Typer::bound_value`, #2944). An operator of the program's own, or a function with a loop, is run on constants as the typed bound selects it (GEN-8c). A bound that needs the offset the run's provider finds is no compile-time constant (LEX-12). Left: an operator of the program's own on a generic value parameter or the name of a pass. Tests: `range_passes`.

lowering: done

- A composition loop's passes over an ordinary half-open range (`hgl_lower::each`).

hgraph: done

- Evaluates both bounds once in order and visits the increasing values before the exclusive end. A graph composes its passes while it is built.

## EXPR-17

parser: done

- Reads `[for pattern in iterable: expression]`, where the pattern is one name or two, as a `for` statement's (CTRL-12).

analyser: partial

- A range bound computed by a value call or an operator on constants, whoever declares it, supplies both the fixed count and the constant index of each graph pass (EXPR-16, CTRL-16, #4867).
- A loop passed to a function or operator with a `list<T, N>` input supplies `N` from its constant pass count. A fixed iterable can forward its generic size. A runtime bound supplies no count. Written lists inside a loop entry or a connected list supply their own counts independently (GEN-2, GEN-5d, #2466, #2087).
- Types each entry in the iteration scope. A fixed result gets the range's constant length or its fixed iterable's extent, which must agree with the destination after selection.
- When the iterable is missing, the body tree keeps the entry after the colon in the iterator's scope for name resolution. When the entry is missing, the iterable is read in the enclosing scope, so `[for item in item: ]` has no `item` there.
- In an operator's public input pattern, a comprehension entry can keep a fixed list extent where the pattern omits it. The candidate still checks its own extent (TYPE-10, GEN-8).
- A range in a forwarded body uses its enclosing instance's fitted bounds when the body is read again (GEN-7).
- In composition, a range, an ordinary fixed-size list or a constant collection binds ordinary values. Ordinary entries then make an ordinary list, fixed where its place asks for one. A connection in the entries or a fixed-list connection as the iterable makes a fixed list connection.
- A constant call returning an ordinary list, set or dictionary gives its count to value and graph comprehensions, directly or through a module constant (GEN-8c.3).
- Takes the pass count from a fixed list type, a constant range, a constant literal or a module constant with written entries (UNIT-13). Counts set members and dictionary keys where EXPR-9 can establish their identities. Checks generic keys for duplicates and determines the count in each instance (GEN-7 I6).
- Expands a struct comprehension in field order, with one constant name and an optional value per pass. The layout supplies the fixed count. Entries share a type, and an empty layout needs an element type from its place, which `any` cannot supply (EXPR-9, CTRL-12, #2485, #4359).
- Binds one name over a list, a set or a range, and two over a dictionary, as a `for` statement does. The wrong number of names is `type.mismatch` (CTRL-12) at the iterable.
- In value code, a dictionary literal with constant keys gives the loop form its fixed extent. So does a module constant read by its name, directly or through constants that only name it, where its value is a written list, or a written set or dictionary whose members or keys have identities EXPR-9 can establish (UNIT-13, #1734). A constant whose type is a `list<T, N>` gives its N. A list, set or dictionary constant with neither gives no count: the loop makes a list with no size, and a place that takes `list<T, N>` rejects it (TYPE-10). In composition the values must also be compile-time constants (GEN-8c).
- In composition, over a range with a bound that is no compile-time constant (#2605), a `const` parameter of a list, set or dictionary, a nonconstant call that gives one, or a literal with an entry known only when building the graph, the count is known only when the graph is built. The loop gives `list<T>` with no size: a connection where an entry is one, else the ordinary list. A place that takes `list<T, N>` rejects it with `type.mismatch` (TYPE-10). An iterable that awaits selection, or a nullable one, is counted, its names checked (CTRL-12) and a fixed result fitted in the instance (GEN-7).
- Over a connection whose members change, or of a tuple, the loop is `for.sequence`, whatever its place expects (CTRL-15).
- Over a constant range whose entry needs the name as a constant, the entry is typed in each pass, and the list is the one its entries make written out (CTRL-16, #1277). A range bounded by the name of an enclosing pass, `[for j in 0..<i: ...]` in `for i in 0..<3`, has its count in each pass.
- Left: constants the constant reader cannot evaluate keep `list.size`.

lowering: partial

- Where the count is known only when building the graph, the step's entry has none, and gives the connected `list<T>` (#1327).
- Lowering makes an `Each` step with an entry for fixed lists of connections over ranges, fixed list connections and ordinary collections of known size. The source runs once and the pass supplies one connection per entry. At every nesting level the return check visits the source and skips the entry when the extent is zero (CTRL-5, #3833).
- Reads in the entry tail and in ordinary branches count when checking whether a binding escapes a temporal `switch`. This includes nested case declarations, captured reduction inputs and store injections (UNIT-12, CTRL-15, FN-14, RED-5, CAP-6). A refused branch keeps its `CASE_BINDING` diagnostic and skips its result expression (CTRL-13, #3489).
- Left: a return to the enclosing graph needs the remaining passes and graph continuation (CTRL-5). Lowering reports `COMPREHENSION_RETURN` (#3833).

hgraph: partial

- Builds growing and fixed ordinary lists (`emit/lists.rs`).
- In a hook, a comprehension over a list or dictionary containing plain abstract children binds each child as a statement loop does. It checks the selected source before iteration and reads fields on demand (TIME-1, TIME-9a.3, `given.iteration`, #4412).
- Writes the ordinary `list<T>` a loop gives over a count known only when building the graph, built while the graph is built, and the connected one, whose elements are the connections the passes give (`hglrt::made_list`, EXPR-9). With no pass it is the constant empty list.
- Visits a stable list or dictionary place in place and holds a snapshot where its entry changes the place (CTRL-17). A dictionary binds its key and value by one structured binding.
- Temporal conditionals and switches in an entry capture that pass's range binding or list child.
- Cold constant initializers and field defaults keep their comprehension bindings. The target visits the source's extent and checks the count before constructing a fixed result.
- At zero passes a constant publishes the empty temporal list once (TIME-7).
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- A comprehension over a range in a graph wires a pass for each position, and gives a fixed list of scalars, tuples or fixed lists (`graphs::comprehensions`, #5192). Tests: `tests::maps`, the golden `map_lists`.
- One in value code walks as a `for` does (`hgl_lower::code::Comprehension`), also in a graph
  where no part of it is a connection (#5306). A hook returns a fixed list of scalars, structs,
  tuples or fixed lists made this way, with each entry written in the engine's form.
- Left: one in a graph over a collection or a connection that gives connections, and one of
  connections whose count only wiring knows.

## EXPR-18

parser: done

- A compound assignment with an optional configuration after its token.

analyser: partial

- A compound assignment to a place that is never written rejects: a module `const` (`binding.immutable`, EXPR-3) and `out` of a `ref` result (`binding.immutable`, FN-16); one outside a `when` reports what a write of `out` does (`out.lifecycle`, TIME-7).
- A keyed right operand takes its schema as it does after a binary symbol (EXPR-10). An atomic `out` is updated as its payload and publishes the whole value (TYPE-9). A local holding a value is checked for definite assignment after the right operand. A connection must already be assigned before it, even when the operand first assigns it. A temporal pack entry establishes this immediately. Graph placement checks a deferred candidate in the enclosing graph and in each anonymous graph that captures its result (EXPR-3, FN-7, FN-14, FN-19, tests in `phases.rs` and `graphs.rs`).
- Its configuration is its symbol's, read before the right operand. On an ordinary value the symbol gives the type of the place, or the statement is `operator.no_candidate` (ASG-7). Tests: `var_parameters`, `demo.result_forms`.
- Left: the compound identities, and a place in `out` given as its endpoint. They wait for core's declarations (`#1051`, hgl_core#187). Until then the symbol's candidate stands for the identity's.

lowering: partial

- The left operand of a graph compound assignment reads its leaf from the parents saved before the right operand runs (`hgl_lower::wire::children`).
- One of an ordinary value marks the operand its candidate reads last (`code::Argument::last`, #3713).
- A local compound assignment in a value function stores the call result with `Do` or uses the in-place `Append` plan (TYPE-1, #4426). The `functions` golden shows the operand marked `last`.
- A whole atomic output uses the publication action with the compound call's target argument read last (TYPE-9, TIME-7).
- A position of a fixed list is a place, `next[i] += by` (GEN-21e, #2858).
- Left in graph wiring: compound writes through the indices of a growing list or a dictionary, and through atomic fields.

hgraph: partial

- For graph compound assignments to fields and tuple positions, generated
  wiring saves the left operand's parents before the right operand can
  rebind the root (GEN-21e.3, Core IDX-7).
- A guarded compound update of a whole atomic output publishes the new payload (TYPE-9, TIME-7).
- One of an ordinary value evaluates its place's indices, then its right
  operand, and then reads the place, a `str` append included (`emit/calls.rs`).
- A nullable receiver in that place is checked at lookup (GEN-20g).
  Tests include `examples.assignment_through` and `demo.nullable_places`.
- Left in graph wiring: writes through list or dictionary indices and atomic fields.

## EXPR-19

analyser: partial

- Named calls and symbols give a keyed literal the struct type on which viable candidates agree from the other operands (GEN-5d, TYPE-5, #2265). A dictionary or set with a known type can supply that evidence even when both operands use braces. A lifted comparison uses the held value of an atomic or window, including inside a dictionary (FN-12, #4184). A struct used as a dictionary key leaves the literal a dictionary. The struct is settled also where a member beside the literal in the same operand is still open, or has only an integer literal to go by, which each candidate then types (GEN-2b, EXPR-5). Tested in `comparison_struct_literals`, `operator_literal_options` and `var_parameters`.
- A candidate that cannot take the written brackets supplies no competing type and costs no trial read of the literal (EXPR-5, EXPR-9). A field initializer can assign a local read by the next argument (EXPR-2, EXPR-3). Tested in `comparison_struct_literals` and `reread_budget` (#4195).
- `==` and `!=` with a nullable operand are the call of `eq_` and `ne_` where a program declares a candidate that takes the pair whole, or the pair is no values of one type: selected as the named call is, ties reported (`operator.ambiguous`), contextual operands read as its parameters (#1748, #1749). Tests: `nullable_comparisons`, SDK `part_equality`.
- A written `null` stands as it is only in a presence check, a `==` or `!=` with no configuration beside a value that may be null. Elsewhere it is an argument typed by the candidate's parameter, as a `T?` beside it in a configured `==` is (TYPE-14, #2303). Tests: `nullable_comparisons`.
- A brace operand of `+`, `*`, `/` or `%` is left to selection, as the named call's argument is, where a candidate whose place stays generic takes it: `marks * {,}` at `set<T>` (EXPR-9, #3666). Tests: `comparison_struct_literals`.
- Left: beyond the literal operands above, the other symbols, and `==` and `!=` of two values of one type where no candidate a program declares takes them, are not yet checked against this rule.

## EXPR-20

analyser: partial

- Three or more operands joined by `&&` alone, or `||` alone, are one call of `all_` or `any_`, whose tie is reported in value code too (#1279). Tests: `operator_symbols`.
- In graph composition a configured link selects its own `and_` or `or_` call. Adjacent unconfigured links can still form a chain (hgl_spec#640).
- In value code a configured link is that call too, with both operands evaluated (#4095). An immediate anonymous call counts reads and writes in the settings and right operand even when the left operand is known (#3886). Tests: `constant_values`, `is_tests` and emit `checked_calls`. The latter two check the rejections and emission of `examples.configured_values` without the SDK.

## EXPR-21

parser: done

- Reads contextual `in` at comparison precedence. The formatter keeps it on the left operand's line (LEX-5). Pack keys, loop binders and constraints keep their own syntax.

analyser: partial

- Resolves `x in c` as `in_(x, c)` with ordinary configuration, candidate selection and lifting (EXPR-10, GEN-5, FN-6). See `operator_symbols` and the [settlement example](../../examples/settlement-dates/README.md).
- For `name: str`, `name in ["a": 1]` still admits the dictionary candidate with a warning. Brackets must give a list of pairs here, so the call must reject with `operator.no_candidate` (EXPR-9, #4064).

## EXPR-22

analyser: done

- Proposed: rejects duplicate constant entries in a set literal at the later member with `type/set.duplicate_member` (`values/collection_constants.rs`, tested in `constant_values.rs`), matching constants by `ConstantValue::same` as `EXPR-9`.

## EXPR-23

analyser: planned

- Proposed: rejects compound assignment whose `out`-rooted place is not an endpoint of its own, such as a field of `atomic<S>` (EXPR-18).

## EXPR-24

analyser: planned

- Proposed: compound assignment into an `out`-rooted place reads the place under the usual `out` guard and validity rules (`payload.unguarded`, `value.unset_read`; EXPR-18).

## EXPR-25

parser: planned

- Proposed: the entries of a sparse delta field stand in braces, and so do its removals, including the empty `{:}` and `{,}` (EXPR-9).

analyser: planned

- Proposed: reads the entries of a sparse delta field as a dictionary and its removals as a set, both in braces (EXPR-9).

## EXPR-26

analyser: planned

- Proposed: allows any expression of the key, member or position type inside a sparse delta field (EXPR-25).

## EXPR-27

analyser: planned

- Proposed: retains the exact originating shape on sparse delta field entries (EXPR-25).

## EXPR-28

analyser: planned

- Proposed: checks key, member and position types in delta constructors at compile time.

hgraph: planned

- Proposed: resolves duplicate keys or members at publication as EXPR-9 does, without checking at publication.

## EXPR-30

hgraph: planned

- Proposed: evaluates delta constructor construction and payload in written order.

## EXPR-31

hgraph: planned

- Proposed: delta constructor construction and payload evaluation retain independent values.

## EXPR-32

analyser: planned

- Proposed: rejects compound assignment into an `out`-rooted place when the output is a `rolling_window` (EXPR-18, TIME-7).

## EXPR-33

analyser: done

- A set written with an entry that is a connection, `{bid, ask}`, and a dictionary with a key that is one select among the candidates of core's `make_set_` and `make_dict_`, with the type the place expects requested (GEN-5). One a program adds (GEN-4a) makes the literal its call, in each instance of a generic graph too (GEN-7). Core's leaves it the literal.
- Each entry is taken as lifting passes it, an `atomic<V>` as its V and a window as its list, also where the literal's type is inferred, so an `f64` in one is `key.unstable` (FN-12, TYPE-1). A pair is the tuple of its columns' types, as `{name: bid}` is at a `dict<str, f64?>`, and so is a window at a `list<V>?` or an `atomic<V>` at a `V?`.
- An instance of a generic graph decides which entries are connections (GEN-7). Where none is, or core's candidate is selected, the call is the literal again. Of a dictionary only the keys are asked. While they are unsettled, a value that only the call takes waits, and so do the column that it gives and the check that the values wired into a lifted call are of one type. With ordinary keys, where no lifted call takes the dictionary, such a value is `type.mismatch` at the call that makes the instance. Tests: `lifted_outputs` (#2918).
- EXPR-9's checks are of the literal and come first: `type.mismatch`, `set.duplicate_member`, `dict.duplicate_key`, `signal.position`.

lowering: done

- Where core's candidate is selected, the literal is a lifted value function whose parameters are its parts, a key and a value each its own (`wire::written`, FN-6, FN-11): a pair waits as they would, not as their tuple.

hgraph: partial

- Writes the lifted call as any other's: its node evaluates the literal and publishes the change from the one before (`emit/composites/collections.rs`).
- Left: the members and keys that EXPR-9 declines, and a dictionary that the analyser types with a window at a `list<V>?` or an `atomic<V>` at a `V?`. One of another nullable value, `dict<str, f64?>`, is emitted, a null entry too.

## EXPR-34

parser: done

- Parses `x is S` at comparison precedence, checked by `a_test_for_a_struct_sits_with_the_comparisons_and_takes_a_type`.
- Parses `x as S` at the same precedence, including a generic target.

analyser: partial

- Checks `x is S` of a value and `T is S` of a type, each a `bool` (`is_tests`, #2779).
- In a hook or node condition, a struct bound distinguishes omission from payload nullability on `atomic<T>?` and `atomic<T?>?` (TYPE-9, TYPE-14, GEN-7d, FN-12, FN-20, #4196). To prove a concrete struct in the hook, bind the payload to the stated parent type, such as `let shape: Shape? = x`, and test `shape is Round` (condition 5, `atomic_null_tests`).
- In the cast `x as S`, a value gives `S?`. A connection whose plain struct is retained gives a connection of `S?`. Other connections give `atomic<S?>` per tick. TYPE-9 can simplify this type to `S?`, as for `i64`. Each generic instance checks that the target is ordinary and uses the actual input type to decide whether a null test composes (condition 9, TIME-9a, #3868). A null test of a cast of a pack's entry is an ordinary `bool` in the declaration too (FN-19, #5277). Where a null test proves a cast present, it is a plain connection of S: a struct that inherits from S is tested and cast in it, and a second null test is a `bool` (conditions 8 and 9, `is_tests`, #4170).

lowering: partial

- Distinguishes a cast of a plain connection, a lifted test or cast and a proved read. A test of a plain connection, or of a cast of one, is an entry of the value code it stands in (`Inside`), which wires what is asked (condition 8, #3967).

hgraph: partial

- Tests, casts and proved reads of a value, in a value function and a hook, a nullable and an unrelated abstract struct among them (#2779). Tests: `fixtures/struct_connections`, `examples.is_test`.
- Casts keep the target even when `S?` flattens to `S` (TYPE-14). Lifted tests and casts wait for admission, then read the operand whole, including list gaps (FN-11, FN-12, `demo.lifted_admission.hgl`, #4829).
- A test, a cast and a proof of a plain connection as the graph is built.
- A cast of a plain connection used as a connection of `S?`, returned, given on or held by a `var` (`cast_port`, condition 9): the struct's own fields, which may be valid alone (TYPE-9), and no node. In a generic graph a target that is no struct gives a null (condition 3). Tests: `given.casts` (#4055).
- A branch can read a cast held by a `let`. A cast to a plain abstract struct keeps the struct it was given beside the declared fields, each valid on its own (TYPE-9, TIME-9a.1). A graph selects its fields, and refines it where a null test proves it. Tests: `given.boundaries`, `given.nullables` (#5243).
- A struct with a nullable struct or tuple field, its own or a parent's, is one of its abstract parents' in a test, a cast and a reader of the parent (TYPE-3, TIME-9a, `hglrt::parted`). Test: `given.nullable_fields` (#5343, #5464).

hgl-rust: partial

- In a graph, casts and tests the struct of a plain connection, joins the tests with `!`, `&&` and `||`, and checks a cast's presence, all as the graph is built (`graphs::structs`, `hgl_engine::StructWire`).
- Left: a test or a cast of an ordinary or an `atomic` value, which nodes and value functions do not take yet (#4056).

## EXPR-35

parser: done

- `x[a:b:c]` in an index is a slice, each part of which may be left out. A slice is no place to assign to. In its step `a::b` is a qualified name, whatever `a` is (UNIT-2, #3212). Tests: `slices`.

analyser: partial

- Direct value calls on constants can select tuple slice positions and expose a zero step (GEN-8c, #4867). The SDK fixture `demo.called_slices` checks that begin, end and step run once in order (EXPR-2).
- In value code and in a hook, a slice of a `str`, a `bytes` or a list is the call of core's `slice`, and one of a type of a program the call of its candidate (GEN-19f). A tuple's slice is written out as the elements taken, and a fixed list's, where a fixed list is expected, is the loop form over the positions taken (EXPR-17): its ends and its step are constants, and `x` is evaluated once. A fixed list's is a `list<T, M>` too for an operator's candidate whose parameter is one (GEN-5), a branch of an `if` among them, whatever stands in its other branch: each is held to the place (CTRL-10). So is an entry of a tuple, a list or a loop form, `pick((xs[:2], 0))` (EXPR-8, EXPR-9, EXPR-17), and what `ok` or `err` takes (ERR-2). A generic function's parameter written `list<T, 2>` is such a place too, and the list sliced says what T is (GEN-2). Units: `values/slices`, `values/slice_constants`, `values/sliced_operands`, `values/slice_walks`. Tests: `slices`.
- A constant step of 0 is `slice.step`, whatever the row's length, in an instance too where a generic argument gives it. A constant of a `T?` is read as its value, and a null one is `constant.failure` (ERR-9). A part that decides a tuple's elements and is no constant is `tuple.index`, or `connection.as_constant`.
- An end or a step that is rejected itself, as a name nothing binds or one used before its declaration, is the only report of its slice: no candidate is judged by it (ERR-9, #4631).
- Left: a slice of a tuple whose type is past the bound of a type's size (GEN-10) is `slice.unsupported`.
- A slice of a connection, or by one, is as GEN-21 has it (#3720).

hgraph: partial

- Tuple slices, slices of a fixed list as a fixed list, and slices of a pack run, in value code and in a node: they are the elements read one by one. Tests: the cheat sheet's `slices`.
- A slice of a `str`, a `bytes`, a window or any other list, and of a type of a program, runs as the call of its candidate, in value code, in a constant and in a node (#3720). Tests: `elements::called_slices_run_on_the_sdk`, which runs core's `slices` in brackets, 9,360 of them compared with Python's, `demo.called_slices` and `examples.slices`.
- A slice of a connection, or by one, runs (GEN-21h, #3720). A nullable tuple slice selects the tuple's own positions with no node, which are invalid while it holds null (#3771, #3935). Tests: `elements::called_slices_run_on_the_sdk`, which runs `demo.graph_slices` and `examples.composition_slices`.
- A slice of a nullable fixed list selects the held positions (`demo.nullable_collections`, #2351, TIME-9).
