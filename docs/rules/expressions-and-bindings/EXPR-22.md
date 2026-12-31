## EXPR-22

analyser: done

- Proposed: rejects duplicate constant entries in a set literal at the later member with `type/set.duplicate_member` (`values/collection_constants.rs`, tested in `constant_values.rs`), matching constants by `ConstantValue::same` as `EXPR-9`.
