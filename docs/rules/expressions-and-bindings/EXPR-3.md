## EXPR-3

analyser: partial

- A function, operator, type, constant or generic parameter used as an assignment root reports `binding.immutable`. The value and the rest of the body are still checked.
- A local has the type written or its first value's; only a `var` is assigned, with a value of its type; a `var` is read only once assigned, through `if`, `switch` and loops (CTRL-11)
- In a graph a local is a connection or an ordinary value by its first value
- A `var` of a graph declared with no value takes the category of its first assignment
- In a value function, a hook and a source an assignment names a place inside a value, `point.x = 1`, `row[0] += 1`, `book["a"] = 1`: the root is a `var`, a `state`, a `cache` or `out`, a `let`, a parameter and an iteration binding are read-only all the way down (`binding.immutable`), the value is of the place's type, and a compound assignment in value code reads the selected place after the right operand (EXPR-18)
- A graph local's annotation checks its type. A typed binding keeps its
  initializer's value or connection category.
- A clean by-place argument reading keeps the assignment and category it
  settled on an existing local for the following arguments; a discarded
  reading restores them (GEN-5, CTRL-14).

optimiser: done

- Plans an in-place append for a local `str` variable with the built-in `+=` and splits independent string concatenation pieces (TYPE-1). An expression that can write the destination is evaluated whole, and appended to what the destination then holds (EXPR-18).
- Plans an in-place append for every place that holds a `bytes` or a `bytes?` (TYPE-1, #2824).

lowering: partial

- A value `let` of a hook (#3296) or a value function (#3782) records `Own` or `Refer` in `hgl_lower::code`.
- A value function records `Var` with its type in the local table and `Set` for whole-local assignments (#4426).
- The copy rule says where a binding takes a copy, so that a later write does not change what it holds (`hgl_lower::copies`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Emits immutable and mutable bindings, assignments to supported places, and copy-
  before-write where later mutation would otherwise change a held value.
- An ordinary list assignment counts a negative index from the end for both
  growing and fixed lists. An index outside the list fails with
  `value.index_out_of_range`.
- A plain assignment evaluates its indices, then its value, and then looks its
  place up (GEN-20a, FN-15).
- A field of an abstract struct is a place through its class's `_place_`
  function, which gives the value a copy of its own where another shares it
  (`hglrt::owned`).
- Left: Unsupported assignment places include graph connection children other
  than struct fields and tuple positions (EXPR-15). A connection local must be a
  `var` for whole reassignment.

hgl-rust: partial

- Emits immutable scalar and nullable-scalar locals in supported node handlers.
- A `var` of a node's hook and what assigns it (#4543).
- Left: place assignments and other value types.
