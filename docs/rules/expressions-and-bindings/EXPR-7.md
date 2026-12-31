## EXPR-7

analyser: partial

- A field of a struct value has its type, the value's generic arguments in place; a list's element by an `i64`, a tuple's by a constant within its length (where a position below zero counts from the end, folded to its non-negative position `0..len` for downstream stages, #2934), read by the one reader (`constant`): a literal, a constant of a module, a field or an entry of one (FN-1), and a constant expression of those. An index that is no constant, or is outside the tuple, is `tuple.index`; one whose evaluation fails, `t[XS[9]]` or `t[1 // 0]`, is `constant.failure` (ERR-9); one that is a connection is `connection.as_constant` (FN-3, #1611)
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
- Left: A bare type parameter can still be indexed without a requirement
  establishing a valid bracket base (GEN-7).

lowering: partial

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
- Reads of one fixed list at one live index share the node that selects the element,
  also in a child graph that is given the list twice (FN-3, #4372). Tested in
  `demo.shared_calls`.
- Writes ordinary checked list and dictionary indexing, tuple and struct projection,
  temporal child access, atomic struct projection, and keyed graph references.
- Writes a position of an atomic tuple, and an element of an atomic list, as a node
  that publishes it at each whole publication (`hglrt::atomic_field`,
  `hglrt::atomic_element`; #1404). An index outside the list fails with
  `value.index_out_of_range`.
- Writes an entry of an atomic dictionary, or a part of one, as a node that reads it as
  the dictionary or the key ticks (`hglrt::atomic_entry`, #4514). A key that is not there
  fails with `value.missing_key` (ERR-6). Left: an entry kept as a connection, as by a
  `let`, where its struct has no temporal form: one with an optional atomic field,
  `atomic<S>?`, among them (#2871); an entry with a plain abstract struct in it (TIME-9a); a key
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
- A graph selects a field of a struct connection (#3968).
- A node reads an element of a fixed list it is given, from either end, and a graph one
  at a literal index or a position of a tuple (#4543).
- Left: other elements in a graph, and those of any other type.
