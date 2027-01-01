## GEN-10

parser: partial

- Left: no form that the parser does not read is recorded. #5516 settles the state or names the form.

analyser: partial

- A struct that gives its pack to another, `struct Duo<...Us> { both: Pair<...Us> }`, is counted where it is applied, through its parents and its fields at any depth: `Duo<i64>` is `generic.argument_count` where `Pair` takes two. Left: one in a parameter's default, which UNIT-8 judges for the call that leaves it out.
- Left: other conditions on the wrapper, a constrained struct or an operator can still leave a forwarded pack represented by a single entry.
- Left: where what an `each` states of every entry is followed through a second operator, an entry known only by a name, a requirement with options (GEN-16), and one of two entries of the pack, `pair(A, B)` of two passes over it.
- Left: the view over a value of an abstract `S` in a loop (hgl_spec#298); a cycle through `!` is not told (hgl_spec#292).

lowering: partial

- Left: a `capture` of a native that takes a pack is reported (`CAPTURE_INSTANCE`).

hgraph: partial

- Left: reading a pack as a whole and `schemas(pack)`; a second struct pack, one indexed by a generic value or nested inside a type argument (`Ts[key]` of a `const key`, or a tuple inside a named type's argument, `Box<tuple<...Ts>>`), one beside a reflected layout query, or one passed on past its parent's own pack (`F<...Us> : Base<...Us>` of `Base<...Ts, U>`); the hgraph bundle traits of an abstract struct, or of a pack struct beside a generic value, so a temporal value of one is not written.
