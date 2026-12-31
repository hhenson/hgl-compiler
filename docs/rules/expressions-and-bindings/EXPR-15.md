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
- Live indices of fixed lists and fields of atomic parents remain unsupported.
