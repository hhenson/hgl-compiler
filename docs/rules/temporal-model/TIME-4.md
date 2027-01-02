## TIME-4

analyser: partial

- In a `when`, a payload read of an input its header does not admit needs a `valid(input)` that holds where it stands: in the branch it holds for, in the right operand of the `&&` it guards, after a branch that returns, or where every path reaching the read has guarded it (ERR-3, `payload.unguarded`)
- One path can guard a child directly and another with `all_valid` of its parent. Together they admit the child read. They do not prove its presence (ERR-14).
- A child's guard is `all_valid` of the type with children or `valid` of the child as the read names it, in a body or as a header's test; for a tuple or a fixed-length list `list<T, N>`, a negative constant position counts from the end so `xs[2]` and `xs[-1]` of length 3 share one guard key, while an unsized list keeps the written index (#2934); a child's `valid` in a header names no input, and the default admission stands with it
- A direct pack entry has its own guards, such as `valid(items[0])` and `all_valid(items["prior"])` (FN-19). Its validity does not admit another entry.
- An `all_valid` guard with a deferred pack key is checked in the instance for a read of an immediate child. The resolved entry must be the one whose child is read (GEN-7, TIME-1).
- A guard on a child of a heterogeneous pack entry proves that child and each containing collection valid up to the selected entry (TIME-1, TIME-9, FN-19). An inferred `let` keeps the written path for guards and reads through either name (ERR-14). A known sibling still needs its own guard or its immediate parent's `all_valid` (`payload.unguarded`). The instance resolves any unknown selector and checks whether a longer path reads an atomic payload (GEN-7, TYPE-9, #806, #3066).
- A guard on an inferred child alias of a generic input proves each known ancestor valid, including for a parent's delta read. The instance checks the remaining path (ERR-14, GEN-7, TIME-9, #3853).
- `getattr_(items["q"], "bid")` guards and reads the child that `items["q"].bid` is, before the entry's type is known too; the instance judges the field (GEN-19b, TIME-9, #3029). Tests: `children`.
- A child of a heterogeneous pack entry at an index known only when the program runs, `items[0][at]`, is left to the instance, which checks it as the same read of an input of that type (TIME-1, GEN-7, #2971). Tests: `children`.
- Where guards meet, `all_valid(q) || valid(q.bid)` admits `q.bid` alone. If either alternative uses a deferred pack entry or child index, fitting checks that both alternatives admit the selected child. Only a definite match rules out an atomic payload. A `delta_value` read requires the endpoint itself to be admitted (TIME-1, TIME-9, GEN-7a, TYPE-9, #3066).
- An uncalled generic declaration checks admission for `delta_value(items[0].bid)`. When alternative guards conditionally select the same entry, their joined collection shape still excludes atomic projection for that entry. Positions counted from opposite ends can share a guard when the pack admits the length at which they coincide. For a pack of one type, the join preserves the fixed field path and fitting checks both alternatives against the resolved selectors (TIME-1, TIME-9, GEN-7a, GEN-7l/p, TYPE-9, #3605).
- For a dictionary or an unsized list, `all_valid(xs) || valid(xs[3])` admits a read of that child but leaves its presence to be checked at runtime. This includes the error form for a `result` return (TIME-1, ERR-14, #3066).
- An endpoint argument is read through its grouping (EXPR-1) by every check: `valid((quote.bid))` is `valid(quote.bid)`
- Grouping a field read or placing it at the end of an expression block preserves the selected field's admission (EXPR-1, #2345).
- The guard of a whole read of a struct, a tuple or a fixed list, a child among them, is `all_valid` of what it reads (TIME-1)
- A test of `modified(input)` guards what `valid(input)` does, in a header's top-level conjunct, `when modified(a) && valid([])`, and in a body, in `stop` too, and `modified` of a child as the read names it guards that child: "An input is not modified without being valid"; `modified(a, b)` and `modified()` guard none, nor does a saved bool
- Not settled: whether `modified` of a collection admits a read of its child, which `valid` of it does not; such a read is left rejected (`payload.unguarded`)

lowering: partial

- Lowering takes the union of the handlers' subscriptions and shares only the
  validity requirements common to executable handlers. Other checks stay in
  their handlers.
- A node's `expect` line that reads an input counts with the handlers by the
  inputs it reads, and subscribes to none (FN-20, `hgl_lower::nodes::Input::required`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Resolves guards and subscriptions on direct pack entries to the corresponding concrete input slots. The SDK case observes the selected entry's active subscription and the other entry's passive subscription with `is_active`.
- Direct guards on `out` and fixed-list input children can run per handler.
- Left: Other endpoint views follow the limits in TIME-3 and END-9.

hgl-rust: partial

- Uses lowered node-wide requirements once and preserves each remaining handler
  guard. The generated tests exercise both shared and per-handler admission.
- Left: preconditions, references and child endpoint validity.
