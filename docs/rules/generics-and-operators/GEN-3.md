## GEN-3

parser: done

analyser: partial

- For multiple inferred packs each condition reads the pack the constructor supplied (#4100). A written application with an ambiguous split still leaves those packs unresolved.
- The signature stage reads each clause into a typed tree, `Module::requires`: `==`, `!=`, a membership of listed types or constants, and `is`, joined by `&&`, `||` and `!`. A category, a pack's keys, a quantifier, a named operator, a law, a bare bool parameter and `type(N)` are `Unread` in it. A constant beside a generic value parameter is read as a value of the parameter's type, and is `Unread` where it is none (#5838). No pass judges by the tree yet. Tests in `requires_tree` (#5619)
- Left: every other form `requires` admits; a call settled by a membership whose argument is a comprehension, `pick([for v in a: v], null)`, which is `operator.no_candidate`: a `let` of it is accepted
