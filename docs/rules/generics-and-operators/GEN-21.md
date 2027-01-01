## GEN-21

analyser: partial

- In composition and value code, bracket reads and assignments reject a constant index outside a fixed list or its atomic wrapper with `list.index` (EXPR-7, GEN-33). Growing lists and runtime indices keep their existing behaviour.
- In composition, a connection of `atomic<K>` is a key of a `dict<K, V>`, read or written, as one of `K` is (GEN-21a, GEN-21e, #2393).
- An element of a connection of a `str`, a `bytes` or a window is a lifted call, and its index may be a connection (GEN-21a, condition 7, #2935). Tests: `element_reads`, `demo.elements`.
- A slice of a connection of a tuple or a fixed list, its ends known when the graph is built, is the children taken, put together: a tuple or a `list<T, M>` by constants, and a `list<T>` by core's `slice` of the positions otherwise. Any other slice with a connection in it is the lifted call of `slice`. Brackets are `Form::Slice`, and the call by name `Form::Named` (GEN-21h, #3720). A connection of a `T?` or a `result` given to the lifted call, and a step of `i64?`, are `type.mismatch`. Only a nullable permits selection through to the children. A connected `result` rejects even for an empty tuple slice. Where the candidate that an instance selects settles whether a row, an end or a step is a connection, the instance reads the slice again and rechecks these restrictions (GEN-7e, GEN-7g, GEN-21h, condition 4, #3834). Units: `values/slices`. The empty slice of an atomic tuple waits for the tuple. A slice's parts are evaluated in written order (EXPR-2). Tests: `slices`, `demo.graph_slices`.
- Left: structural composition binding of `getitem_`, `getattr_`, `setitem_`, and `setattr_`.

lowering: partial

- A list connection read at an index takes one of three paths (`hgl_lower::wire::children`). A connection index is followed by position (`Follow::Position`). An ordinary index into a growing list is selected directly where it is a known nonnegative constant (`Selector::At`), and otherwise followed as an offset (`Follow::Offset`), whose sign the runtime reads (EXPR-7). An ordinary index into a fixed list is selected directly.
- A dictionary selection carries the type its key connection is given as, K or `atomic<K>` (`Follow::Key`, `Position::Indexed`). An atomic of a struct that inherits K is first viewed as an `atomic<K>` (GEN-21a, condition 2, TYPE-3, #5364). Tests: `an_atomic_key_is_followed_in_its_own_form`.
- A lifted call that brackets are (`Form::Slice`) has no fallback for a begin, an end or a step whose type has no `?`, so it waits for each. An invalid begin or end of `i64?` gives null, also where it is a saved result taken as one (GEN-21h, condition 4, ERR-15, #4826). Tests: `graph_bodies::omitted`, `shared_results`.
- A structural slice of a nullable tuple forwards the selected children. A null leaves those children invalid (GEN-21h, condition 3, TIME-9, #3771). Tests: `demo.graph_slices`.
- In either spelling, a lifted slice of an atomic nullable list reads the list in the slice node (GEN-21h, FN-12, #4350). A result is its own atomic (TYPE-13), so `atomic<result<T, E>>` has the same connection restriction as `result<T, E>`. Core's `slice` takes no tuple, so a slice of an atomic nullable tuple is `type.mismatch` in a graph and is read in a node (#4413). Tests: `slices`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- For graph assignments to fields, tuple positions and elements of a fixed list
  at an ordinary index, each index evaluated once before the right operand, the generated C++
  saves each parent once and writes back innermost first (GEN-21e.2–3, Core IDX-7).
  Plain assignment reads the parents after the right operand. Compound
  assignment reuses the parents saved while reading the left operand,
  even if the right operand rebinds the root (EXPR-18).
- A read of a growing list at a live index is a node that resolves the index against the current
  length (`hglrt::select_element`, #2171).
- The node of a dictionary entry takes the key in the form it is given, K or `atomic<K>`, in a read and
  in the nested read of a write (GEN-21a.2, #5364). Tests: `demo.dictionary_selection`.
- GEN-21g, IDX-7. A plain write through a dictionary or growing list follows the selection and restores what it leaves. Nested writes read intermediate children once (`demo.rebind_place`).
- GEN-21c.7, GEN-21g.5. A place in a connection of a `T?` of a struct, a tuple, a list or a dictionary is written in its T, at any depth, with nothing read. A node keeps the null while the original holds one and nothing under it is valid (`hglrt::replaced_held`, `demo.nullable_rebind`, `examples.composition_through`). A nullable that the target has no temporal form for, such as one of a struct with a `Quote?` field, is refused as elsewhere (TYPE-14, #965, #1234).
- A plain write at a live index of a fixed list follows the index (`demo.nullable_rebind`).
- Live indices of fixed lists of abstract structs, compound writes through dynamic collections and atomic fields remain unsupported.
