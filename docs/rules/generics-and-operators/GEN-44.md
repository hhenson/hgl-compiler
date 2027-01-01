## GEN-44

analyser: partial

- At candidate admission, the four ordering operators check whether the most specific visible comparisons declare an order for the operands. The shared admission pass checks symbols, named calls, named requirements, callbacks and concrete generic instances. Checks a generic declaration's singleton type bounds before accepting an ordering operation. Covers direct written tuple and collection entries before widening. Ordering evidence for unresolved generic domains beyond singleton bounds and contextual types behind spread or deferred aggregate entries remains incomplete. Tests: `analyser_calls` (`requirements`).
