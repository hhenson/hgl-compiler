## EXPR-8

analyser: done

- Parentheses group, a tuple has a comma, and `()` is the empty tuple of type `tuple<>`. A call `f(())` supplies one empty tuple and `f()` none. A value function returning `()` produces one tuple value; a no-result function still produces none. Passing `()` to a `tuple<...Ts>` parameter binds `Ts` to the empty pack. A tuple's index is a constant within its length; the empty tuple has none, and its diagnostic says so. Only a written cardinality proves a nonzero lower bound before indexing a tuple pack's position (GEN-10).

- A `_` stands in a trace of a test. In an ordinary sequence it is `trace.placeholder` at the entry, including a sequence expected to be `any` or used as an ordinary operator operand.

- A connection of `signal` or `signal?` as an entry of a tuple of which no type is expected, `(tick, bid)`, rejects at that entry with `signal.position` (TYPE-12); where a `tuple<...>` is expected it is `type.mismatch` (EXPR-5). From hgl_spec#359, ahead of the pin. An instance that binds an entry's type parameter to `signal` rejects at the call that makes it (GEN-7, I11).

hgraph: partial

- Writes a tuple with an entry that is a connection as a structural port of its positions, which makes no node: each is the connection or the constant it is given (`hglrt::made`, FN-3) (#1327).
- Writes `()` and `tuple<>` as `std::tuple<>`, an hgraph `UnNamedTSB` of no fields, in values, collections, fields, nullables and call results.
- Traces a connection of `tuple<>` and wires `()` as a constant one, which ticks once (TIME-7, #1173).
- Prints the singleton comma in tuple values and tuple delta updates in application and trace failure text.
