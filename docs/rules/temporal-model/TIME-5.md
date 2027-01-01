## TIME-5

analyser: done

- A node's declarations precede its hooks and stand in its body itself; one `start`, one `stop`; a source is held to the same
- A state's initialiser reads no temporal input (`state.input_read`)
- `start` reads no temporal input and gives none to an endpoint operation (`input.lifecycle`); `stop` reads one under manual admission, each read under a guard (`payload.unguarded`), a struct's, a tuple's or a fixed list's whole read under its `all_valid` (TIME-4)
- `valid()` and `modified()` select every temporal input (TIME-3). In `start` they report one `input.lifecycle` per call if the node has a temporal input (#2336); a pack that admits no entry, `...i64{0}`, is none (GEN-10c). The explicit empty selections `valid([])` and `modified([])` are allowed there.
- Native endpoint parameters and packs cannot borrow an input in `start` (`input.lifecycle`) or borrow `out` there (`out.lifecycle`, TIME-7, #2345).
- Inputs are passive in `stop`; `activate` and `passivate` there are `input.lifecycle`.
- A cache's initialiser reads no temporal input (`cache.input_read`, TIME-6).
- A read in an anonymous function written in any of them is held to the same

hgraph: partial

- Builds the node's state, cache and capability members, then emits distinct start,
  evaluation and stop hooks. Initializers and start do not read temporal inputs.
- Every input is passive in `stop`: `is_active` there is `false`, for an input
  active by its handler, one activated in evaluation and one passivated, on the
  SDK (#1794).
- An endpoint query on a captured input in an anonymous function written in
  `stop` is written; `is_active` is `false` there too (#397).

hgl-rust: partial

- A hand-wired map member reads the current cycle's split inputs at stop
  (MAP-7, #3796). Generated nodes have `start` and `stop` (`nodes::capabilities`),
  in a member and in a branch too (`generated::hooks`, #5304).
  Left: `stop` beside an injected `out` that is no scalar.
- A hand-wired node starts with activity only for its declared inputs
  (END-5, TIME-9). See `graph::activity`.
