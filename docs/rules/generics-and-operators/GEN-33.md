## GEN-33

analyser: partial

- The proposed `type/list.index` points to the out-of-range constant in a fixed-list bracket read or assignment (EXPR-7, GEN-21).
- A read by name, `getitem_(xs, 2)`, rejects as `xs[2]` does (GEN-19d).
- Left: `setitem_` by name, and the options of both.
