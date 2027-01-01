## GEN-3

parser: done

analyser: partial

- For multiple inferred packs each condition reads the pack the constructor supplied (#4100). A written application with an ambiguous split still leaves those packs unresolved.
- Left: every other form `requires` admits; a call settled by a membership whose argument is a comprehension, `pick([for v in a: v], null)`, which is `operator.no_candidate`: a `let` of it is accepted
