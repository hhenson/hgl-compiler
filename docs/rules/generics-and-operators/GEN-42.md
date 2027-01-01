## GEN-42

diagnostics: partial

- The catalogue lists the dispatch codes. ERR-16 reserves both execution codes. The analyser reports `dispatch.selector`, `impl.default` and `impl.role` at declaration. It reports `impl.missing` and `operator.ambiguous` at program entries. On a round it reports `dispatch.recursive` at the call name. A mesh has these reports too, but for `dispatch.selector` and `dispatch.recursive` (GEN-40). Lowering's plans name the two execution codes. HGraph emits `impl.unmatched`, and `graph.instance_limit` past the bound on layouts. A mesh does not run yet (#3905).
