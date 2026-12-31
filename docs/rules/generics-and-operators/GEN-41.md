## GEN-41

analyser: done

- At R6, prefer the nearer parent when both candidates take the supplied struct as a parent, including an atomic payload and parents with bound generic arguments. R5 exactness takes priority, including crossed widenings within written tuples and their nested collections. A fully written parent outranks a generic parent. Unrelated parents tie at their parameter. Tests: `atomic_parents`, `sheet.functions::nearer_parent`.
- A candidate that outranks every other candidate wins even if the defeated candidates' preferences cycle. With no such winner, the three-way cycle of hgl_spec#671 reports `operator.ambiguous` in every declaration order. Test: `atomic_parents`.
