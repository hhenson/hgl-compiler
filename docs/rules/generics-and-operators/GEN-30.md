## GEN-30

parser: done

- The operand of an expansion is a type, including a pattern such as `list<Ts>`.

analyser: partial

- A pattern, `...list<Ts>` or `...Pair<As, i64>`, is read with its pack one type in it, whatever the pack's cardinality, and is written once for each type the pack holds, in a tuple's types and a struct's arguments. Its pack is the first it names, in written order; another pack's name stands as outside an expansion (`pack.unexpanded`). A pattern that names no pack of the declaration, `...i64`, `...tuple<...Ts>`, `...Qs[item]`, is `pack.undeclared` at its `...`. An expansion inside a pattern of its own pack, the `...Ts` of `...tuple<Ts, ...Ts>`, is every type of the pack (condition 2). A tuple index counts a pattern as its pack's types, `Ts[k]` in the pattern (EXPR-7). A field of `Columns<...Us>` keeps `...list<Us>`. A pattern counts in the type-size bound once for each of its pack's types, nested ones included.
- Left: a pattern among a call's generic arguments that gives the callee a pack of the caller's (`f<...list<Us>>`) has no type for the callee's pack until an instance.
