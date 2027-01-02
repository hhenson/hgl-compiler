## FN-2

analyser: done

- Each temporal function and temporal candidate is a graph or a node by the constructs its body holds, wherever it holds them; an `inject` of `global_state` alone makes no node
- A node's body is its declarations and then its hooks: any other statement is rejected, but in a source, which has its own shape (SOURCE-1)

hgl-rust: partial

- Emits a piece and wiring function from the lowered node interface for
  scalar nodes, including generic instances and nodes with no result.
- Written handlers emit supported scalar native operations and Boolean equality.
- Left: other interfaces, hooks, storage and non-scalar calls in handlers.
