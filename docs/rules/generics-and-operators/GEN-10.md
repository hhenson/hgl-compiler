## GEN-10

parser: done

analyser: partial

- A struct that gives its pack to another, `struct Duo<...Us> { both: Pair<...Us> }`, is counted where it is applied, through its parents and its fields at any depth: `Duo<i64>` is `generic.argument_count` where `Pair` takes two. One in a parameter's or a field's default is counted for the call or the construction that leaves it out (UNIT-8), in a parameter's default also in an arm that a test of a type selects (CTRL-16). What a loop there is over is counted, and so is the body of an ordinary loop, a range with a local in a bound among them, unless it is known to have no pass. Left, in a field's default: one in an arm that only an instance selects, or in the body of a loop over a struct's fields or a pack's keys (CTRL-16).
- A call refused by an `each` over `field_types` names the first field whose body is false, and its type (including nullable `f64?` as ``an `f64?` ``), also when an existential `any` over `field_types` leaves a result generic parameter unresolved (#6023). Through a named operator requirement of that type the path goes on into the one candidate that takes it: `Fill.legs[].zone`. Tests: `requirements::refused_fields`.
- Left: other conditions on the wrapper, a constrained struct or an operator can still leave a forwarded pack represented by a single entry.
- Left: where what an `each` states of every entry is followed through a second operator, an entry known only by a name, a requirement with options (GEN-16), one of two entries of the pack, `pair(A, B)` of two passes over it, and one of a type that holds the key of an entry, `Tag<k>`.
- Left: the view over a value of an abstract `S` in a loop (hgl_spec#298); a cycle through `!` is not told (hgl_spec#292).

lowering: partial

- Left: a `capture` of a native that takes a pack is reported (`CAPTURE_INSTANCE`).

hgraph: partial

- A struct with a type pack beside a generic value writes its nominal bundle (`hglrt::nominal_struct_name` with `pack_arg_slot` and `BundleArguments`) and can forward the pack directly as arguments of a struct field (`Nth<k, atomic<list<i64>>, ...Us>`, #5988, #6026). Tests: `struct_templates`, `sheet.instants`.
- Left: reading a pack as a whole and `schemas(pack)`; a second struct pack, a pack nested inside a type argument (`Box<tuple<...Ts>>`), one beside a reflected layout query, or one passed on past its parent's own pack (`F<...Us> : Base<...Us>` of `Base<...Ts, U>`); the hgraph bundle traits of an abstract struct.
