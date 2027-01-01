## GEN-32

parser: done

- The parser rejects `tuple<...{Ks}>` at the opening brace with `syntax.expected_token`.

analyser: done

- An expansion gives a pack's types without keys. Where a tuple decides a pack that a named pack of the declaration also takes, the pack arguments give the types their keys, by name when supplied and by position otherwise, and are held to those types: another count is `pack.cardinality`, another type `type.mismatch` (`defaulted((0, ""), size: 2, side: "bid")` reads `arg_keys(Ks)` as `size`, `side`). An excess written named argument is reported at its key (#2288). An operator's candidate keeps the keys the same way, and the operator's own `requires` reads them (#2498). A naming callback takes precedence over the written keys. A whole named spread preserves the caller's keys only when they cannot bind a fixed slot (including one already supplied) or a generic value parameter. A tuple that holds the caller's pack is held to it: the named arguments are as many as it holds, each of the type at its place.

- Before expansion, a function or operator checks the caller's pack bounds against the receiver's. Each distinct required key guarantees one entry, so requiring both `side` and `size` in a pack of one or two entries proves it has two. Writing the other generic arguments leaves the named pack inferred (GEN-8b). For an ordinary named pack, a forwarded name must avoid the generic value parameters of the operator and all its candidates. In a dependent pack, names forwarded after the callback belong to that callback (FN-8, FN-18). Both the operator and its candidate can use the forwarded keys in `requires`.
