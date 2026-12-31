## TYPE-24

analyser: done

- `is_contiguous` is the one member of a `bytes`, a `bool` that is read and never assigned (#2824). Tests: `bytes_members`.

optimiser: done

- Plans `+=` of a `bytes` in place, and says which constant expressions may make a `bytes` (#2824).

hgraph: partial

- One type of the runtime library in one block or several, compared and hashed by its octets (#2823).
- A constant, and each `bytes` made while its expression is evaluated, is one block. This includes explicit and defaulted `const` arguments that read no parameter in graphs, lifted calls, `capture`, `map`, `eval` and application entries (FN-1, #3005). Tests include `bytes_in_blocks`, `demo.octets` and `constant_arguments`.
- A value call still misses constant evaluation when a fixed-list default supplies an unsized list (#3005).

hgl-rust: partial

- The flat byte value helper preserves both the octets and their allocation
  through `contiguous`. The shared cases test both. Segmented byte storage,
  constants and `is_contiguous` emission still wait.
