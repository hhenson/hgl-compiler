## GEN-37

analyser: done

- Rejects a `getattr_` or `setattr_` candidate outside core declared for a struct, `error`, a native type, a date or clock type, a `bytes` (TYPE-24, #2824), or their `T?`, `result` or `atomic`, with `impl.member` (#1582, #1620, #3212). Tests: `operator_symbols`, `bytes_members`, `date_parts`.
