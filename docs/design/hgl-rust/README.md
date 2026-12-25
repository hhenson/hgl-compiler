# hgl-rust: a Rust target and runtime beside hgraph

Studies, not rules. The plan and the discussion are on hgl-compiler#2929. A study changes when its slice starts.

## Decided by the owner (25 December 2026)

1. The compiler generates Rust, compiled together with the engine as a library. Native code becomes Rust as well.
2. The target is called `hgl-rust` and stands beside hgraph. Work goes on for both. hgraph is the reliable base line the
   new target is compared with.
3. The aim is the lowest latency for each event. One thread for each graph, and many co-operating processes. Several threads
   in one graph may come later, not at the start.
4. Adaptors: a proactor on the loop of the engine for our own network and timers, own threads for vendor libraries, behind
   one interface.
5. Shared memory between processes on one machine, beside normal networking and in place of several threads. The model is a
   log like Chronicle Queue. It carries bytes, and typed HGL values read in place.
6. Compiled pieces are assembled when the program starts.
7. The node structure and the value code move into shared lowering first, slice by slice, with the node IR at the centre.
8. The engine lives in this repository under `runtime/rust` for now.
9. One crate of value rules, shared by the constant evaluator and the engine, comes before the engine.
10. A program reports the first failure in evaluation order, with file and line, the same on every target (hgl_spec#636).
11. Memory representation and management need careful thought, with hgraph's good ideas. The type system must be extensible:
    adding a type later must be as little work as possible.
12. References are part of the design from the start, since they add much overhead and complexity.
13. The design starts from the core patterns of hgraph and refines them. A departure from one needs a stated reason.
14. The aim of the design is a plan that can be carried out without further decisions from the owner.

## Studies

- [node-ir.md](node-ir.md): the node IR both targets are generated from
- [engine-core.md](engine-core.md): storage, waking and the cycle
