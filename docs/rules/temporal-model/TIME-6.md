## TIME-6

hgraph: partial

- Emits state members and reconstructs cache at start. Sources preserve coroutine locals
  across yields.
- Left: The target has no checkpoint and restore interface. TIME-6 describes
  checkpointing as an additional runtime facility.

hgl-rust: partial

- A scalar `state` or `cache` with a first value is a field of the node, set at each start from
  the settings and the cells before it.
- Left: a cell of another type or with no first value, and restored state.
