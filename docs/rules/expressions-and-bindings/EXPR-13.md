## EXPR-13

analyser: partial

- The configuration of `&&` and `||` is read between the operands, and that of `!` before its operand, in value code and a graph (#1280). Tests: `operator_symbols`, `selections`.

lowering: partial

- A value call keeps the order written apart from the order of its parameters (`code::Call::order`, #3713). Tested in `node_calls`.
- Left: the forms the `hgraph` entry of EXPR-2 lists.

hgraph: partial

- Preserves the order of operator operands and configuration when hoisting evaluations,
  and of eval configuration before target arguments and defaults.
- Configured `&&` and `||` call their candidate, evaluating the left operand, the settings in written order and the right operand (EXPR-20). Tests: emit `checked_calls`, `operator_symbols`, `examples.configured_values`.
