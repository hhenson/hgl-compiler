## EXPR-19

analyser: partial

- Named calls and symbols give a keyed literal the struct type on which viable candidates agree from the other operands (GEN-5d, TYPE-5, #2265). A dictionary or set with a known type can supply that evidence. A struct used as a dictionary key leaves the literal a dictionary. Tested in `comparison_struct_literals` and `var_parameters`.
- `==` and `!=` with a nullable operand are the call of `eq_` and `ne_` where a program declares a candidate that takes the pair whole, or the pair is no values of one type: selected as the named call is, ties reported (`operator.ambiguous`), contextual operands read as its parameters (#1748, #1749). Tests: `nullable_comparisons`, SDK `part_equality`.
- A written `null` stands as it is only in a presence check, a `==` or `!=` with no configuration beside a value that may be null. Elsewhere it is an argument typed by the candidate's parameter, as a `T?` beside it in a configured `==` is (TYPE-14, #2303). Tests: `nullable_comparisons`.
- A brace operand of `+`, `*`, `/` or `%` is left to selection, as the named call's argument is, where a candidate whose place stays generic takes it: `marks * {,}` at `set<T>` (EXPR-9, #3666). Tests: `comparison_struct_literals`.
- Left: beyond the literal operands above, the other symbols, and `==` and `!=` of two values of one type where no candidate a program declares takes them, are not yet checked against this rule.
