## TIME-6

hgraph: partial

- Emits state members and reconstructs cache at start. Sources preserve coroutine locals
  across yields.
- Left: The target has no checkpoint and restore interface. TIME-6 describes
  checkpointing as an additional runtime facility.

hgl-rust: partial

- A `state` or a `cache` is a field of the node, set at each start from the settings and the
  cells before it. It holds a scalar, an enum, a nullable, a struct, a tuple, a list, a set or
  a dictionary, in the form of a local. A nullable with no first value starts as null (#5200).
- Left: another cell with no first value, one that holds a change, and restored state.
