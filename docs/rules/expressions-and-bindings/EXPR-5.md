## EXPR-5

analyser: partial

- A value fits the type its place expects, in a value function, a hook and a graph; an integer literal is an `f64` where one is expected, the `f64` of its value (UNIT-13: `let x: f64 = 1` binds `1.0`), and a result or nullable value takes the form its place expects (ERR-12, ERR-15); `null`, a tuple and a sequence take the expected type, and so does a child read checked when it runs (ERR-14)
- A graph instance rechecks newly known values against established field, tuple, list, set and dictionary entry types (GEN-7).
- A dictionary literal in a generic graph takes the type of its keys, and that of its values, once the entries that wait for the instance settle, a late `f64` widening the literals beside it. The key's type is checked then (EXPR-9, GEN-7, TYPE-1). A generic call among the values, or a collection, `if` or block that holds one, is read again in the type they share, which decides its generic arguments also where the type it has alone fits (GEN-2, GEN-2b, EXPR-5, #2977). Left: among the values, a generic call whose own arguments leave a type parameter open (#4693) and an `if` of two generic calls of different types (#4695); among the keys, a generic call beside a late `f64` one gives `type.mismatch` after `key.unstable` (#4707). Tests: `late_arguments`.
- A graph instance refits an assigned list literal's known entries against the element type established by the inferred variable's initializer (EXPR-3, GEN-7).
- What is read again to learn its place's type is counted for each statement, so a statement is judged the same whatever comes before it; one that needs more than its bound, 10,000 and 16 for each node of its syntax, is `reading.limit`, and is not accepted
- A reading of an argument or an anonymous function is kept for its statement by its node, the type expected of it and the state it is read in, the membership alternative being tried included (GEN-3), and is used again where the same reading recurs: a candidate's trial or the committed read. A reused reading is not counted, so callbacks nested through an operator are read once for each level (FN-17, #1039).
- An operator call whose result is a closed scalar type every candidate gives, a comparison among them, is read once whatever type its place expects: comparisons nested to any depth and such calls nested forty deep are judged (GEN-5, #1039). Left: a call whose result its place decides is read again for each type a trial expects of it, and its nesting still meets `reading.limit`; an operand first read with nothing expected is counted before its retry is known to be kept
- A written generic value argument that is a live connection rejects with
  `generic.argument_constant` (GEN-8).
- Left: A required-constant call to a `const fn` can pass checking without its
  failure being reported (UNIT-13, ERR-9).

lowering: partial

- Records integer literal widening in hook values as `Convert` (#3556).
- Left: conversions inside still-typed constructions.

hgl-rust: partial

- Emits a lowered integer literal widening to `f64` in a written node. The native probe
  checks an integer that rounds on conversion.
- Left: other conversions and target value types outside scalar node emission.
