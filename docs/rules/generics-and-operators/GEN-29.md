## GEN-29

parser: done

- Calls and callable references accept expansions among generic arguments.

analyser: done

- An expansion among a call's or a reference's generic arguments for a parameter that is no type pack, or for a callee with none, is `generic.argument_count` at its `...`; a call of a value and temporal pair rejects only where both members do. `echo<...Us>(xs)` gives the callee the caller's pack whole, the empty pack included, also where the callee writes its pack in a pattern or a struct (`columns<...Us>(xs)` is `tuple<...list<Us>>`).
- Arguments written out for a callee's pack that holds the caller's are held to every length the caller's cardinality admits: one beyond the least is `pack.cardinality` at that argument, fewer than the most at the closing parenthesis (GEN-29a, condition 3). Each has the type at its place among the written types: under `Us{2}`, `count<...Us, i64>` takes `Us[0]`, `Us[1]`, `i64` (condition 2). The parameter's own bounds hold beside the caller's (`two<...Us>(xs[0])` for `items: ...Ts{2}` under `Us{1}` is `pack.cardinality`, GEN-10c). Calls of operators are held the same way, and a fixed input that spreads the written pack, `xs: tuple<...Ts>`, takes the written types. In value code a pair's value member alone is held to an expansion (FN-4).
- An expansion written beside a spread of the arguments, `f<...Us>(...xs)`, is as many types as the pack holds in the instance, none included, and each entry is held to its own (#2283). An operator's call holds a spread entry to the type it writes for it, as a function's does: `o<str>(...xs)` given an `i64` is `type.mismatch`, also where a type stands beside the pack in one input: `o<bool, str>(...xs)` for `v: tuple<A, ...Ts>` (GEN-8, #2397).
- A positive conjunct equating the pack tuple to an explicit tuple supplies the count and types for a written expansion, including the empty tuple. Negation, disjunction and `each` supply neither (GEN-29a.4).
