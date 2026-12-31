## EXPR-1

parser: done

- Precedence, associativity, grouping; a tuple has a comma

analyser: done

- A chained comparison is typed as written, `(a < b) < c`, not as a conjunction
- Parentheses preserve the declaration selected by a named call (FN-17) and the node requirement for `scheduled()` (TIME-9). Instance replay, result-tag checking and fixed-size slice arguments use the same callee through grouping (GEN-7, ERR-13, GEN-19f, #3834).
- Parentheses around `ok` or `err` preserve the list or set reading of the payload during candidate ranking (ERR-13, GEN-5g, #3840). Tested in `operator_literal_options`.
