## GEN-3

parser: done

analyser: partial

- `==` and `!=` of two constants in a `requires` are answered by the candidate that the scope selects, of two structs and of a list, a tuple or a dictionary that holds them too (OPS-12, `constant_comparisons`, `scalar_comparisons`, #5429, #5750).
- For multiple inferred packs each condition reads the pack the constructor supplied (#4100). A written application with an ambiguous split still leaves those packs unresolved.
- Left: every other form `requires` admits; a membership of a generic parameter of the declaration a call is written in, which is not told (GEN-7); a call settled by a membership whose argument is a comprehension, `pick([for v in a: v], null)`, which is `operator.no_candidate`: a `let` of it is accepted
