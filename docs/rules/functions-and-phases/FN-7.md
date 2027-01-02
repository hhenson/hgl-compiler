## FN-7

analyser: partial

- A value function's `return`, arrow body and final expression are of its result type; a `return` with no value is rejected where a result is declared, and one with a value where none is; a function that declares a result, a graph included, returns on every path (`return.missing`), an `any` as any other type, though the typing of `any` is pending (TYPE-8)
- In a hook or a graph a `return` with no value is accepted where a result is declared (CTRL-14), and one with a value is of the result's type
- A call that gives no result reports `type.mismatch` where its value is required (GEN-1).
- No value of a type is a function: a call of one, `plus_one(x)()`, `[x][0]()` or `(1 + 2)()`, is `type.mismatch`
- Calling an `any` value is also `type.mismatch` (TYPE-8). A call gives its callee no literal type context, so `null()` and `[]()` report their literal context errors (TYPE-14, EXPR-9).
- The analyser checks an anonymous function's body with its written parameter and result types. A direct call supplies unwritten parameter types from its arguments and the unwritten result type from the call's context, or, where that expects none, from the body's value (FN-17c).
- A callback whose result the receiving type leaves open takes its result from the body. An empty collection, an unplaced null inside a tuple, or a generic call that needs a result type reports at that expression if the result remains incomplete. A nullable place alone leaves a bare result parameter open (FN-17c, GEN-2b, GEN-2c, EXPR-9, TYPE-14, GEN-8, #2453).
- With a callback result written `R?`, a null return leaves the other returns to decide `R`. A returned `if` with no `else` whose branch returns supplies the implicit null on the false path, whatever follows that branch's `return` (CTRL-5, #4425). A `return` whose value returns on every path says nothing of `R`. Nulls alone need a type from their place. Two null-only callbacks sharing the same open result report `null.context_type` once, at the first literal (FN-17c, CTRL-10, TYPE-14, ERR-9, #2479, tested in `analyser_values`).
- Where a body infers an anonymous function's result, a direct call's or a function argument's, every path gives a value or none does: an end it can reach is `return.missing`, and in value code a `return` with no value is `type.mismatch`, also where the result is written `any`; in a graph a bare `return` is accepted (CTRL-14). A `null` among the values makes the result a `T?` (CTRL-10). Alone it is `null.context_type` (TYPE-14).
- A graph's direct call checks the anonymous function as a `fn`, whatever it is given: each parameter and the result is a connection, so one given to a `const` parameter is `connection.as_constant` (FN-3, #2448). In a function given where `const fn(...)` is expected it is value code, as in a value function, a hook or a test. Tested in `phases.rs`.
- A direct call in a generic value argument, a `switch` label (UNIT-13) or a graph's `expect` condition (FN-20) is no composition and stays a `const fn`: a `return` with no value in one that gives a result is `type.mismatch`.
- A direct call in a generic value argument of a call has its value, within the bounds of a call of a declared function (UNIT-13, GEN-8c, #5339): in a body, an `expect` condition, a module constant and the default of a parameter or a field. An argument left out for a parameter written `T?` is null (UNIT-8). What is wrong in the function is reported, and not that the argument has no value (ERR-9). Tested in `constant_parts` and `phases`.
- Left: the constant reader follows no direct call in a written type or an `instantiate` (`generic.argument_constant`), nor one in a `switch` label (`switch.label_constant`). In a generic value argument it follows a `return` only where the result type is written or the place of the call gives it: `flag<((fn(x: i64) { return x + 1 })(3) == 4)>()` is `generic.argument_constant`, and with `-> i64` or an arrow body it has its value. A module constant declared with one goes by its name.
- Composition returns remain pending. Accepting an anonymous function as an argument is tracked in [#362](https://github.com/hhenson/hgl-compiler/issues/362).
- A node's construct in an anonymous function of kind `fn`, a graph's direct call or one given where `fn(...)` is expected, is `node.in_composition` at its keyword (FN-17a). It is `node.in_value_function` in one of kind `const fn`.
- A direct call whose body gives no result is no value, in a graph too: its use as one is `type.mismatch` (`Callee::UnreadWithoutResult`). An inferred body that ends in a call each instance selects gives none where the operator declares none (GEN-6d), so a generic graph's direct call keeps a store write for the instance. Tested in `capabilities.rs`.
- The returns that settle an unwritten result agree in any order: an integer literal is an `f64` beside one, and an `i64` is not (FN-17c, EXPR-5).
- An `assert` outside a test gives no value, so a body that ends in one is still `return.missing` (TST-3).

lowering: partial

- A written handler leaves after a publishing return. A bare return leaves without publishing (#3296).
- A value function's `return` is `Give`, with its value or none (#3782). Tested in the golden `functions` and `tests/check.rs`.
- Loops and switch arms in value functions also use `Give`. Calls in statement position use `Do`, which records whether to discard a result (#4426).
- An expression that stands as a statement of a hook, a call, a block or the tail of one, has a `Do` plan beside its typed form. Its value is dropped, its effects and failures are not (#5247). Tested in `tests/nodes.rs`.
- In a value function a block, or another expression that is no call, has such a plan too, with a `return` in it as `Give` (#5305).
- The body of a function written in place is lowered as a value function's is (`Call::anonymous`).
- Lowers a graph's bindings, assignments and returns; a call standing alone can give a result that is ignored (`hgl_lower::wire`).

hgraph: partial

- Graph returns choose a connection, hook returns publish and exit the evaluation, and
  ordinary functions return values.
- A direct anonymous call in value code, `(fn(b) -> bool => true)(item)`, is
  closed by the analyser into its callee, with its captures (FN-14), and
  written as a private C++ helper, as a static function argument is: in a
  value function, a node's hook, a lambda a fixed receiver is given, each
  pass of a field loop (CTRL-12), nested, and in a generic function, placed
  in each instance (GEN-2) (#1884). A direct call in a hook is given the
  child it reads, `q.bid`, as an input of its own, where the hook has
  admitted it, and not the whole input, which `all_valid` alone admits
  (TIME-1). A child that its dictionary or unsized list may not hold is read
  in the body, where a failure or a null is the read's own (#2423). One
  waiting for pack inputs (CTRL-16) is not closed and is declined.
- A graph's direct call is composed as a `fn` is: each parameter is a
  connection, and an ordinary argument is wired as a constant (#1587), where
  every argument is ordinary too (#2448).
- Left: C++ declines an early return inside an ordinary call argument (#985) and some temporal branch continuations (#986). The analyser also rejects a valued source return under the proposed SOURCE-4.

hgl-rust: partial

- A generated handler leaves on either form of return, including from a
  branch of a consumed `if`. Assignment to `out` continues.
- A hook runs a call, a block or another expression as a statement and drops its value (#5247).
- So does a value function, and a `return` in such a block gives its result (#5305).
- Left: general runtime function emission and graph return forms beyond the
  supported wiring steps.
