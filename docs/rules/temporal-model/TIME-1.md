## TIME-1

analyser: partial

- A direct fixed-list pack entry passed to a matching result needs ordinary admission. A mutable copy still requires `all_valid` of the entry (FN-19, TIME-7, #5176).
- A `V?` of a struct, a tuple or a fixed list is read whole under its `all_valid`, and a child of one under the child's own guard. A comparison with null needs `valid` alone (TYPE-9, TIME-9, ERR-12, #1605).
- A temporal input's payload is read where its `when` header or a guard proves it valid, and nowhere else: unguarded in a `when` or in `stop` (`payload.unguarded`, TIME-4, TIME-5), in `start` (`input.lifecycle`), in a `state`'s initialiser (`state.input_read`) and in a `cache`'s, which runs on every start (`cache.input_read`, TIME-5 and TIME-6)
- A read in an anonymous function is held to the admission where the function is written (FN-14), the callee of a call among them, which is read as any expression is
- An endpoint operation observes an invalid endpoint with no guard
- A child of a type with children, an element, a field or an entry at any depth, is an endpoint (`ChildEndpoint`); its value or `delta_value` is read where `all_valid` of that type or `valid` of the child holds, and at a constant index, a module's constant or a field one that is not is `payload.unguarded`; at an index known when it runs the read is `CheckedChild`, checked then
- `all_valid` of a dictionary or an unsized list admits a child at a constant key or position and does not show that it is held: that read is `CheckedChild` too (ERR-14, #2258)
- An anonymous function that is a value function captures the endpoint of an input, or of an entry of an enclosing pack, whose child it reads as `CheckedChild`, or which it reads whole into a `T?` or a `result` place (FN-14, ERR-14, #2403, #2436)
- `CheckedChild` records whether `all_valid` of the child's parent admits it (TIME-9, #2608). The parent is named when the program is compiled: no guard proves `rows[i]`, so a child of it is not admitted so
- A checked child or cycle read given to `result<T, error>?` keeps the result whole (ERR-14, ERR-15). A null comparison in an immediately called function keeps the checked read in the body (FN-14).
- An inferred `let` holds the endpoint of a child or of a whole input. One of a pack entry with a window field needs no admission at the `let`: each use of the name is judged (#5218). A hook's `var` reads its value at initialization (ERR-14).
- A `return` to a `ref` result names an input or a child and reads no payload, so it needs no admission (FN-16)
- Passing a non-`ref` composite input or child directly to a matching result or output place, including a nullable target, publishes its delta (TIME-4, TIME-7). It needs the same admission as `delta_value`. With `valid(q)`, both `return q` and `out.quote = q` can pass a `Quote` to a `Quote?` place. An atomic field takes a whole value.
- A struct, a tuple or a fixed list read whole, an input or a child named when the program is compiled, `var copy = quote`, `var first = rows[0]`, is admitted only by its own `all_valid`, in a header or as a guard: `valid` of it, and `all_valid` of what holds it, do not admit it (`payload.unguarded`); a dictionary and an unsized list are read whole where `valid` holds, an `atomic<V>` as any value that publishes whole
- A whole read in a generic hook needs `all_valid` at the declaration when the requirement already proves a struct or another shape that needs whole-value admission (GEN-7 D1, #2430).
- A generic hook checks a whole read of an input, or of a child of one such as `d["a"]` of a `dict<str, T>`, against the shape the instance gives it, including the `all_valid` guard for a fixed composite and the nullable form of a failing dictionary or unsized-list read (GEN-7q, ERR-14).
- For a child of type `T?` or a `T` bound to a nullable struct, tuple or fixed list, `all_valid(rows)` leaves a whole read of `rows[0]` unguarded. Its own `all_valid(rows[0])` admits it when the declaration permits that guard (TIME-9, GEN-7q, #4744). So for a field, an entry and a deeper child, read by `var`, a typed `let`, an argument or `==` with a value (#5937). `rows[0] == null` needs only the child's ordinary admission, which `all_valid(rows)` gives (ERR-12).

lowering: partial

- Hook values read whole locals by index, including their contextual failure checks (#3556).
- Says which values are read whole only where all valid: a struct with a field, a tuple, a fixed list (`hgl_lower::types::read_whole_all_valid`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Checks validity of reads, preserving silence, null and equal publications. Whole and
  child reads use the value's temporal family.
- A guarded child below a list, fixed or growing, an input or a field, follows its fields and
  positions to its own endpoint. A part of an atomic, a window or a nullable reads that value.
- So does a guarded child below a dictionary's entry at a key known when compiled,
  `book["a"].bid`, and an entry of a dictionary that is a field, `desk.quotes["a"]` (#2920):
  parts of the entry and other entries with no value do not fail it.
- A guarded field or position of a dictionary result's entry, `out["c"].x`, `out["c"].q.x` or
  `out["c"][0]`, reads its own endpoint (#5360, #5262, TIME-7).
- An admitted read of an optional child that is not valid gives null: a field, a constant tuple
  or list position, at any depth, written there or through an inferred `let` (TIME-9, ERR-14,
  #2065), and a position known when it runs (#2608). A `CheckedChild` that `all_valid` of its
  parent does not admit, a position past a growing list's end and a dictionary's own entry,
  also one an anonymous function captured (FN-14), still fail with `value.unset_read`.
- A field `rolling_window<T, N>?` or `atomic<V>?` that was left out is null too where `all_valid`
  of its struct admits it (TYPE-14, #2871). A window that has a value is read once it holds its
  minimum. At `rows[i].field` the read is of a nullable, and fails where the field has no value.
- Left: Whole reads, publications, temporal schemas and deltas outside TYPE-9's families
  are reported. Output reads, narrowed endpoint reads without a supported reader, and
  the projection limits of EXPR-7 remain.

hgl-rust: partial

- A whole read of the engine dictionary skips unset entries. A node's `len`, `has`
  and `keys` fail with `value.unset_read` on a held entry with a missing part (#5362).
  Checked reads of incomplete children remain open.
- A node reads a part of an input through its own view. One without a value fails
  with `value.unset_read` (#4543).
- A node reads a set or a dictionary of scalars in place, whole or by key (#4599).
- A node reads a part of a dictionary's entry through a view of its own, or the entry
  whole, which fails with `value.unset_read` where a part has no value. So does a loop
  over the entries (#4608).
- A node can read a struct, tuple or fixed list whole from its leaf views
  (#4547), a generic one and one within another too. A missing leaf fails with
  `value.unset_read`, but for an optional one, which is null there and where it is
  read under `all_valid` of its parent (#5302). Abstract structs remain open.
