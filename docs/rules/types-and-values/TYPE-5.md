## TYPE-5

analyser: partial

- Constructors in value functions, graph composition and node hooks name the
  supplied fields. A graph also rejects a positional constructor argument.
- Constructors and keyed literals take an ordinary value of `V` for a field of `atomic<V>` (and `null` for `atomic<W?>` or `atomic<V>?`), in value code, hooks and graphs (TYPE-4, TYPE-6, TYPE-9, FN-3). A non-optional `atomic<V>` field rejects `null` (TYPE-14), and in a graph a structural connection given to an `atomic<...>` field rejects with `type.mismatch` (EXPR-5).
- A known concrete struct type admits a nonempty keyed literal with bare field names, including reserved words (LEX-9). Required fields, defaults and source evaluation order follow the named constructor. Field names alone cannot select a schema.
- Constant evaluation uses the supplied values for reserved-word field labels in keyed literals, including in constant generic arguments (GEN-8c).
- A comparison's other whole operand supplies a keyed literal's struct when every admitted candidate that determines its place agrees. A candidate whose place still contains an unbound generic supplies no schema, including under core's OPS-12 defaults; a differing concrete struct still leaves the literal untyped (EXPR-10).
- Once an inferred graph construction has concrete field types, its implied enum members, empty collections and null literals use those types, including in block tails (GEN-2, CTRL-10, TYPE-7, TYPE-14, EXPR-9).
- A connection of `signal` or `signal?` given to a field of `T` or `T?` whose parameter it would decide, `Box(value: tick)`, rejects at that connection with `signal.position` (TYPE-12), in a keyed literal too; the parameter is then not known, and no other field is judged against it. Where the written generic arguments, the expected type or an earlier field decide the parameter, the signal is `type.mismatch` (EXPR-5). From hgl_spec#359, ahead of the pin. An instance that binds the parameter to `signal` rejects at the call that makes it (GEN-7, I11).

hgraph: partial

- Constructs concrete structs by name and in argument order, using inherited defaults
  and implicit nulls.
- Writes omitted field defaults in their defining scope, including statement blocks
  and defaults whose type is supplied by a generic struct application.
- A one-field aggregate receives its written argument or default as a field
  even when TYPE-9 erases a nested atomic argument to the aggregate's own C++
  type (TYPE-3, TYPE-4, TYPE-8, #3293).
- Recursive omission is diagnosed in source as `default.cycle` (UNIT-8).
- A constructor given a connection in a graph is a structural port of its fields,
  at any depth, and makes no node (`hglrt::made`, #1225). A field is the
  connection, or the constant of the ordinary value, `null` among them, that it
  is given. One left out is its default's constant, or a child that is never
  valid, where the default is null once evaluated too (`hglrt::left_out`). A connection of another type that the field takes (ERR-15) is adapted
  to it before the port is made (#1328).
- Left: Reports defaults whose specialization cannot be emitted (#2871), and a
  constructor whose struct has no temporal form here (TYPE-9): one with an
  optional window or an optional atomic struct field, or an atomic collection
  field, optional or not, among them (#2871). Cold evaluation
  of failures is tracked separately (#240).

hgl-rust: partial

- A node puts a struct, a tuple or a fixed list together with every part
  written, and each part of the result is a connection of its own (#4543).
- Left: a field left to its default in a node, a generic or an abstract struct, and
  a struct in a tuple or a list.
