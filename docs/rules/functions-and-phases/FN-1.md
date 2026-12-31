## FN-1

analyser: partial

- A required value call (GEN-16b) and a result constructor (ERR-2) take fixed arguments to a fixed value. Tests in `constant_parts`.
- A value function's parameters and result, and a `const` parameter, are ordinary value types; each signature recorded; a value function holds no `state`, `cache`, `inject`, `start`, `when` or `stop`
- A named parameter or result with a window in an instantiated own, inherited or nested field outside a `delta` argument rejects with `type.not_ordinary` (TYPE-12).
- A value function cannot `yield` (FN-2, SOURCE-1), with `yield.outside_source`.
- A parameter of a capability's type, and `endpoint<T>` in a native value function, are admitted (TIME-8, TYPE-12)
- A `const fn` parameter marked `ref` is `ref.position` (FN-16)
- A generic parameter of a value function that a call's place, or what the call writes, binds to a type that holds a window is `type.not_ordinary`; one given a window binds to the `list<V>` it holds (GEN-1, TYPE-11)
- In a hook, a source and a value function a `const` parameter is given a constant expression (`argument.constant`); in a graph, no connection (`connection.as_constant`)
- What a constant may be computed by may be written there: a call of a value function, a constructor and an `if`, of constants and of the enclosing function's own `const` parameters, their date and clock properties among them, `pick(closes.hour + 1)` (UNIT-13, TYPE-2; owner's answer O1 on #2233, #2414). It is evaluated as the program runs. One that fails whatever the call is made with is `constant.failure` at the argument (ERR-9), where this compiler evaluates it: `pick(4 // 0)`, and a field a constructor there is given, `Settings(width: 4 // 0)`. One that names a generic value parameter is judged so in each instance, in each part of it that is evaluated (GEN-7l). The base of a field, a part of a time or an index is still a named fixed value or such a read: `pick([1][0])` is refused. The pattern of a `format` is read where the program is compiled and takes none of these (FMT-1). Tested in `constant_parts`.
- A constant, generic value parameter, or enclosing `const` parameter can be read by field or at a constant index in a constant expression; an octet of a `bytes` is an `i64`, and a position of a tuple that a call computes is one of its entries (EXPR-7, #3211). An admitted read can serve as the base of the next read.
- A candidate must keep its operator's `const` parameter mark (`impl.parameter`). Calls in bodies follow FN-3 and FN-4.

lowering: done

- A value function with a body, each instance of a generic one and an HGL value candidate has its statements in `hgl_lower::code::Functions` (GEN-2, GEN-4, #3782). Tested in the golden `functions` and `tests/check.rs`.
- Graph and lifted inputs and the arguments held for a run retain the parameter's `const` mark, including on defaults (FN-6, EXPR-2). A `capture` or `map` parent reads that mark by the child's input position (ERR-7, MAP-1).

hgraph: partial

- During composition a constant expression that reads no parameter and supplies a `const` argument is evaluated with each `bytes` in one block (TYPE-24, #3005). This includes a default converted from a fixed list and a scalar native call that leaves out an argument. Tested by `constant_arguments`.
- Value calls and hooks use the same runtime scope (`bytes_in_blocks`). A fixed-list default converted to an unsized list in a value call still misses it (#3005).

hgl-rust: partial

- Writes scalar value functions and their concrete instances from lowered code, including checks, calls and local control flow. Typed leaves still block emission.
- A parameter, a result and a local hold a struct, a tuple, a list, a set, a dictionary or a nullable, each of any of these (#4683).
- Left: a `var` parameter, a result, an abstract struct, and a lifted call that takes or gives any of these.
