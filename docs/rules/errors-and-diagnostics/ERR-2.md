## ERR-2

analyser: partial

- `ok(value)` and `err(value)` take one value by position and no generic argument (`generic.argument_count`), and both types from the complete `result<T, E>` the place expects, a nullable one included; with none, including a place of type `any`, it is `result.context_type`
- The payload is read as its side's type. This includes a named function argument whose result parameter type is completed by another argument in the graph instance (GEN-2, GEN-7). An inferred constructor field also keeps its scoped payload
  until an earlier field completes the result type.
- A binary operator candidate can supply the result type (GEN-5). In `==` and `!=`, a result on either side gives a constructor on the other side its type. The comparison takes both results whole (ERR-15). Each constructor left without a context reports `result.context_type`.
- Another argument or a solvable equality can complete the expected result type
  while a generic call is being inferred (GEN-2). When the result contains
  a tuple pack, the graph instance uses the selected payload as evidence
  alongside the pack before checking the constraint (GEN-2b, GEN-7, GEN-10).
  A direct constructor reports `result.context_type` if an ordinary type
  parameter remains unconstrained.
  The payload of a direct constructor decides a type pack that its side
  names, `ok((1, 2))` for a `result<tuple<...Ps>, str>` (GEN-2b). A pack on
  the other side remains unresolved (`generic.unresolved`, GEN-8).
- Left: when inference leaves a generic call unresolved, the call can still
  report `generic.unresolved` for contexts outside these direct arguments.

hgraph: done

- Emits tagged successes and errors with one evaluated payload. A temporal result is one
  publication of that tagged value.
- Equality compares the tag and active payload, including for temporal results (ERR-15).

hgl-rust: partial

- `ok` and `err` of any T that value code holds, a nullable and a list among them, and a
  published `result<T, error>` with a scalar or an enum T (`hgl_engine::Outcome`, #5191, #5309).
- Left: the equality of two results, a connection with any other T, and an E that is not
  `error`.
