## EXPR-20

analyser: partial

- Three or more operands joined by `&&` alone, or `||` alone, are one call of `all_` or `any_`, whose tie is reported in value code too (#1279). Tests: `operator_symbols`.
- In graph composition a configured link selects its own `and_` or `or_` call. Adjacent unconfigured links can still form a chain (hgl_spec#640).
- In value code a configured link is that call too, with both operands evaluated (#4095). An immediate anonymous call counts reads and writes in the settings and right operand even when the left operand is known (#3886). Tests: `constant_values`, `is_tests` and emit `checked_calls`. The latter two check the rejections and emission of `examples.configured_values` without the SDK.
