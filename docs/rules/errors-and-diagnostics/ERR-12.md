## ERR-12

analyser: done

- In a value function, a hook and a graph, a direct test against null refines
  an immutable nullable parameter, `let` or loop binding to its payload's type
  in the branch where presence holds, across `!` and the Boolean connectives,
  and after a branch that returns if all paths reaching the read prove presence.
- A normal exit from a `while` applies the false side of its condition,
  including when the body runs zero times (#2309).
- In a graph the proved read of an `atomic<T?>` is an `atomic<T>`, including before generic substitution. An outer `?` marking omission supplies no proof. Generic bounds determine whether that suffix marks omission for both the guard and the resulting read, including in a type query (TYPE-9, TYPE-14, TYPE-18, GEN-7d, #3815, #3830).
- After a struct test in a hook, `atomic<S?>` and `atomic<S?>?` inputs still admit comparison with `null`. An omission-only `atomic<S>?` input rejects that comparison (EXPR-34, TYPE-14, #3079). Tests: `is_values.connections`.
- The proof of an inferred nullable child applies to value reads of that alias and to the path in `valid(q.bid)` after proving `q` present (#5171). It retains the child's separate admission check (ERR-14, TIME-1).
- A generic graph keeps a non-null proof when the binding settles to a value or a connection. It completes the payload type inside an atomic connection and retains any recorded null failure on unproved reads (GEN-7, TYPE-9, #4128).
- A test of a value, `shape is Round` (#2779), proves an immutable binding
  not null where it holds, and an S where the type tested for is its own or
  inherits from it: across `!` and the connectives, after a block, a `while`
  or a branch that returns, and where the paths of an `if` or a `switch`
  meet, as the struct that each has proved. What a null test proves follows
  the same paths. A field, a `var`, a binding of a type parameter, a
  connection and an endpoint of a struct are tested and not proved. A test
  that can never hold is `type.mismatch`, and in an instance is false where
  either type names a generic parameter.
- A scalar Boolean category probe retains its value category after an unrefined constrained call fails, including under negation, so an outer short-circuit guard can reread it with the binding’s presence fact. The failed probe grants no fact to a separate temporal operand (EXPR-6, FN-6).
- An intrinsic comparison with a written null needs only presence. A block
  or conditional operand that yields only null needs no inferred payload
  type for that comparison (CTRL-10, TYPE-14, #3813). In a graph, a
  temporal condition makes the conditional a connection, which needs a type:
  with only nulls and returns in its branches it is `null.context_type`
  (CTRL-13, #4159).
- An ordinary nullable in a place that expects its payload records a possible `value.null` failure and its phase. A written null still needs a nullable type (TYPE-14).
- In a graph each place of ERR-15 rejects a connection of a `T?` where a T is expected (`type.mismatch`), whether or not anything reads it, and an operator drops the candidate instead (GEN-5c, GEN-5d). A place typed before its value was known to be a connection is checked once the graph or the instance settles. A connection that one operand of a graph's `&&` or `||` tests against null is its payload in the operands after it, as it is in the branch of an `if` (EXPR-6). A child selected through the nullable, and a part of an error's `.context`, is no such place (TIME-9, ERR-4, #2157). Tests: `connection_types`.

lowering: done

- A hook tests the declared nullable payload of an `atomic<T?>` or
  `atomic<T?>?` input even after a guard proves it present. The proved
  read has type `T` (TYPE-9, TYPE-14, #4128).
- In an instance where V is a struct with an atomic or a window in a field, the `?` of a `V?` input marks omission: a null test finds a held value present, and the read it proves takes no nullable apart (TYPE-12, TYPE-14, #4168).
- Shared value lowering distinguishes testing the declared optional, reading a proved binding and taking a checked payload (#3556). A comparison with null also classifies blocks and conditionals whose only result is null (CTRL-10, TYPE-14, #3813).
- Places each contextual read at its producer, at its consumer or in a step of its own (`hgl_lower::wire::readers`, `reads`). A held result given to a node as a `T?` has a step of its own: that read cannot fail, and the node is then the one given the nullable by the call (FN-3, #4585). A composed null guard selects the branch that reads its nullable input (EXPR-6, CTRL-2, #4317).
- Collects node input variants while wiring each expanded pass of a returning loop, including in anonymous graphs. A direct reader observes the original input becoming invalid (CTRL-5, END-4, #3733).

hgraph: partial

- A helper that captures a child through a nullable checks for null when it reads the child. Endpoint queries can still ask about an absent child (FN-14, TIME-9, #5171).
- C++ reads the payload at the recorded expression and reports `value.null` in its recorded phase. A null given to a node or a lifted call fails nothing until its handler or its function reads it (#2157).
- Left: a test of a value, `shape is Round`, and a read of the struct it
  proves (#2779).
- A null test evaluates a compound operand and preserves a return from
  it where the operand's statements can be emitted before the enclosing
  statement (#3813). The right operand of `&&` or `||` still cannot
  return from the enclosing body (EXPR-6, CTRL-10).
- A refined connection in a temporal branch projects its present payload. That projection follows its source's validity when the branch changes.
- A graph can compare a nullable field of an atomic struct with null and pass the proved payload as an atomic connection (TYPE-9, #3826). The HGraph cheat-sheet tests exercise the guard and the explicit `not_null` filter.

hgl-rust: partial

- Written nodes test nullable scalar locals for null and read the narrowed
  binding only in the selected branch. Checked reads of folded nulls keep
  the operand's optional type and raise `value.null` when evaluated. Null
  tests preserve evaluation and early returns for compound operands (#3813).
- A graph reads the payload of a nullable scalar or enum connection where a test
  proved it. A null or a loss takes the payload away (`graphs::reads`, #5311).
- Left: reference and composite payloads, and shape tests.
