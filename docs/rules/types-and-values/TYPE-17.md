## TYPE-17

analyser: done

- `tenor` is a scalar type of its own, and a tenor literal is one: its count of months and of days, or of business days, so `1Y` and `12M` are one value
- Its operators are core's (TEN-1)

hgraph: done

- Uses the shared SDK tenor scalar and preserves its two forms and checked counts in
  emitted values.

hgl-rust: partial

- The lexer, analyser and Rust value rules share `Tenor` and its two forms
  with signed 64-bit counts. The Rust target still needs to emit tenor
  values and calls.
