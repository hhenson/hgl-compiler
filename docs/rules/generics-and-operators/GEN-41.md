## GEN-41

analyser: done

- Every argument in a pack can supply a struct inside a tuple or collection. An empty list in one argument leaves the others available for R6 (`aggregate_candidates`, #4821).
- At R6, prefer the nearer parent when both candidates take the supplied struct as a parent, including an atomic payload and parents with bound generic arguments. R5 exactness takes priority, including crossed widenings within written tuples and their nested collections. A fully written parent outranks a generic parent. Unrelated parents tie at their parameter. Tests: `atomic_parents`, `sheet.functions::nearer_parent`.
- Mixed list entries and brackets read as a set supply their own struct types for parent comparison. Empty brackets supply none. Tested in `atomic_parents`.
- A candidate that outranks every other candidate wins even if the defeated candidates' preferences cycle. With no such winner, the three-way cycle of hgl_spec#671 reports `operator.ambiguous` in every declaration order. Test: `atomic_parents`.
