## EXPR-6

analyser: partial

- The Boolean connectives and `!` take bools, reading a fallible or nullable operand where a bool is expected (ERR-12, ERR-15).
- In value code, `!`, `&&`, `||` and a chain report the tie of their operator's candidates, `operator.ambiguous`, where a program declares one (GEN-5, #1279). Those of a `when` header join its forms and select none (TIME-3). Tests: `operator_symbols`.
- Composition selects core's Boolean operators, with unparenthesized chains selecting `all_` or `any_` over their operands. A graph instance selects after any deferred operands settle (FN-6, GEN-7, OPS-5).
- Boolean category probes defer nested scalar-flow retries to the real read, so 24 nested guards can each read the binding they refine without exponential rereading. Scalar subtrees retain their own short-circuit facts inside a temporal outer form (ERR-12, FN-6).
- A compile-time constant short-circuits (`constant`): the right operand of `false &&` and `true ||` is not needed where it is a parameter, a constant held by its name, or one whose evaluation fails, which is then no failure (`const NO: bool = false && (1 // 0 == 0)` is `false`); one of no type is held to a `bool` still
- A generic value argument keeps each `!`, `&&` and `||` around comparisons of boxes that wait for the run, in its instance key and in the instance, which short-circuits as it runs (GEN-8, GEN-13, #4571). Left: a connective with an operand of another kind that waits for the run, as `COUNT == 3` with `COUNT` held by its name.
- In a handler with manual validity, a leading `valid(input)` guards a read of
  that input on the right of `&&`. The reversed order reports `payload.unguarded`.
- A configured `&&` or `||` is the call of its candidate in value code and a graph. Its left operand guards nothing in its right one, and what either tests is not proved after it (EXPR-20, ERR-12). Tests: `is_tests`, `selections`.

lowering: partial

- Hook values keep `Not`, `And` and `Or` with their conditional operands (#3556).
- A composed null test that guards a later read of the same nullable connection uses temporal selection. The selected arm supplies the remaining operands or the connective's short-circuit value, including in chains grouped with the same connective (ERR-12, CTRL-2, CTRL-13, #4317).
- The guard applies to immutable connections. An unconfigured `!` reverses the test. Lowering finds reads throughout an operand, including in projections, constructed values and block statements, and follows a projection's base through block tails and conditional arms. When a separate operand assigns a local, directly or through a `var` parameter, only the operands needing a guard are selected (ERR-12, CTRL-14, FN-15, #4427).
- A block's `let` can name the tested connection, directly or through a block or a conditional. Its reads are guarded when every connection it can come from is tested. Otherwise the `let` adds no guard (EXPR-3, CTRL-10, #4569). Passing a `var` by value to an anonymous function keeps the whole continuation in the selected branch, including calls that use other inputs (EXPR-3, FN-14, FN-15, #4482).
- Left: an operand that both assigns and needs selection is refused (`GUARDED_ASSIGNMENT`). Null-test facts are not combined across mixed connectives.

hgraph: partial

- Value code and hooks use short-circuit Boolean expressions in operand order, including
  guarding a payload read.
- A guarded Boolean chain runs the nullable read in its selected child graph. Tested in `demo.nullable_payloads` and `demo.guarded_lets` (ERR-12, CTRL-2, #4317, #4569).
- Other Boolean calls over connections wire every connected operand as an input (FN-6, FN-11).
- Left: the assignment and mixed-connective cases listed under lowering.

hgl-rust: partial

- Scalar node handlers evaluate `!`, `&&` and `||` with Rust's short
  circuiting forms. The generated Boolean case exercises all three.
- Left: these forms on connections beyond the target's supported lifted calls.
