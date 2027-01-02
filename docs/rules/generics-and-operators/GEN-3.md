## GEN-3

parser: done

analyser: partial

- `==` and `!=` of two constants in a `requires` are answered by the candidate that the scope selects, of two structs and of a list, a tuple or a dictionary that holds them too, written out or held by its name (OPS-12, `constant_comparisons`, `scalar_comparisons`, #5429, #5750, #5769). A test's candidate is one of them in a call that a test makes, and not in one that the module makes (TST-1).
- A `!=` is answered by the `ne_` that the scope selects, and is the complement of `==` by core's alone. A declared `ne_` is not worked out, so a `requires` that rests on one is refused. A membership in listed constants asks the `==` of each member (OPS-12, UNIT-13, `constant_comparisons`, #5926).
- For multiple inferred packs each condition reads the pack the constructor supplied (#4100). A written application with an ambiguous split still leaves those packs unresolved.
- The signature stage reads each clause into a typed tree, `Module::requires`: `==`, `!=`, a membership of listed types or constants, and `is`, joined by `&&`, `||` and `!`. A category, a pack's keys, a quantifier, a named operator, a law, a bare bool parameter and `type(N)` are `Unread` in it. A constant beside a generic value parameter is read as a value of the parameter's type, and is `Unread` where it is none (#5838). No pass judges by the tree yet. Tests in `requires_tree` (#5619)
- Left: every other form `requires` admits; a call settled by a membership whose argument is a comprehension, `pick([for v in a: v], null)`, which is `operator.no_candidate`: a `let` of it is accepted
