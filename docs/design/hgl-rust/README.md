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
14. The behaviour of the graph must be achieved exactly; the implementation is tuned to Rust and its limits. A pattern is
    judged by the behaviour it guarantees.
15. Four costs known from hgraph are the targets every slice is measured by: construction of the graph; initialisation and
    binding of sub-graphs, above all in `map` and `reduce`; memory, for graphs of millions of nodes; scheduling in `map` and
    its like.
16. HGL gets no context as in hgraph: much complexity for limited value. Captured values of a function written in place,
    `feed` and parameters with defaults cover the known uses.
17. A nested graph (a branch, a member of a `map`, a step of `reduce`, a captured graph) runs inside its host node, at that
    node's rank. It is a graph of its own, and its ranks are not seen outside. The order between the members of a `map` is
    the implementation's and is not promised; a runner may evaluate them in parallel.
18. The aim of the design is a plan that can be carried out without further decisions from the owner.
19. A failure ends the part that `capture` holds: it stops and its state is gone. A new part starts when an input ticks
    again, unless `restart: false` (hgl_spec#645).
20. A node whose result nothing uses is wired out, as in hgraph; `null_sink` keeps one (hgl_spec#643).
21. `mesh` is in the engine, wired by hand (MESH-1 to MESH-10; `runtime/rust/src/host/mesh.rs`; #3857, #3903, #3904). The
    target does not write one yet and declines an ask (#3905). Evaluating a node does nothing for a mesh: its host makes the
    walk that keeps a replaced value and lends the journal of the asks (#5542). Nor does a nested graph carry anything for
    one: a selection finds its mesh and its way there from the frames around it. `outside_tests.rs` beside it checks both.
22. Where hgraph and a rule differ, the owner validates each case, since the rule may be the bad one.
23. A change from one endpoint to another always gives the whole difference, lost keys and children as removed. `if` has no
    option to leave the tick out (hgl_spec#648).
24. A designation is weak: when its endpoint goes away it designates nothing, and a key that comes back is a new endpoint.

## Value lifetime (27 December 2026)

An output is fixed for one engine cycle (#2929, #3758 comment 199246). Read it by reference during that cycle.
A holder that keeps it longer needs its own copy so the writer can reuse the storage. A committed log frame stays fixed.

## The design

- [DESIGN.md](DESIGN.md): the whole in one voice, for those who build it
- [PLAN.md](PLAN.md): the slices in order, each with its tests and budgets
- [OPEN.md](OPEN.md): the owner's answers, the architect's eighteen rulings, what waits for the owner or is taken as
  proposed, and the list of differences from hgraph

Where a study and DESIGN.md differ, DESIGN.md holds.

## Studies

- [node-ir.md](node-ir.md): the node IR both targets are generated from
- [engine-core.md](engine-core.md): storage, waking and the cycle
- [memory-types.md](memory-types.md): memory layout, and what one new type costs
- [references.md](references.md): references, and why each has one resolver
- [scale.md](scale.md): construction, start and stop of children, memory and scheduling at millions of nodes
- [dynamic-children.md](dynamic-children.md): branches, members of a `map`, steps of `reduce`
- [mesh.md](mesh.md): `mesh`, members that read each other in one cycle; a trial beside hgraph. In the engine by hand, not yet generated
- [services.md](services.md): services in one process and between processes
- [shared-memory.md](shared-memory.md): the queue between processes on one machine
- [hgraph-patterns.md](hgraph-patterns.md): what hgraph's core patterns teach, with the places in its source
- [native-port.md](native-port.md): what native code there is to port
- [operations.md](operations.md): building, running and watching such a program
- [reviews](reviews): blind reviews of the first versions, and the answers. They read version 1 of the node IR and the engine.

The original study prototypes live outside this repository. The [decision register](DECISIONS.md) links to the
measurements kept here.
