## ERR-14

analyser: partial

- An inferred `let` given a child holds the endpoint. Endpoint operations
  name it and a value use reads it under TIME-1 admission. A hook's `var`
  reads the child at initialization. A graph's `var` given a child denotes
  its connection (EXPR-4).
- An inferred `let` of a whole input holds that endpoint. No statement of the
  typed body stands for it: each use of the name is a use of the input, under
  the same admission, and a `ref` result designates it (FN-16). So after
  `let held = book`, a read of `held["a"]` needs the guard of `book["a"]`
  (TIME-1), and `held[key]` is the checked read of that child. A null, tag or
  struct test proves its fact of the name it tested alone (ERR-3, ERR-12). A
  written type or a `var` reads the input there. `start` may hold an input so
  too, and a use there that reads or asks it is `input.lifecycle` (TIME-5).
- An inferred `let` of a whole pack entry, `let v = d[0]`, holds that input so,
  whatever its type (FN-19, #5246). `valid`, `all_valid` and the other endpoint
  operations take the name, a guard on `v` or on `d[0]` holds for both, and
  `v.bid` is the child `d[0].bid`. Where only an instance knows the entry, the
  instance judges each use.
- A whole `ref` parameter or a `signal` is held so too. A use of the name that
  requires a value is refused where it stands, as one of the parameter's own
  name is (`ref.read`, `type.not_ordinary`; FN-16, TYPE-12, #2463).
- In a generic node, an instance that reads the operands of an operator call
  again reads a `let` that holds a child as that child. A read that is checked
  when it runs stays so there, and one that a test proves is not null keeps
  that proof (GEN-7, TIME-1, ERR-12, #2454).
- A runtime-checked child read, a constant key or position that only `all_valid` of its dictionary or unsized list admits among them, or an admitted whole read of a dictionary, an unsized list or a window, gives T, `result<T, error>`, or `T?` according to its place. The nullable form discards the error as ERR-15 does.
- FN-14. A direct anonymous call keeps the endpoint for these whole child reads. The body can guard the read or take its nullable or result form, including through a child alias (#4264).
- Comparing a runtime-checked child, a list, a dictionary or a window read whole, or a delta with `null` takes the nullable form when its concrete type is nonnullable (#2403). If the child has a nullable type, the comparison reads its payload, and an unset child still fails unless `all_valid` of its parent admits it (TIME-9). A child that is itself a result is tested for its read, and a held failure is not null. An operator candidate can keep the whole read result, including from a child bound in a generic hook (GEN-7, ERR-15).
- `delta_value` takes the same forms. TYPE-11 restricts a duration-window delta to a result or nullable place, and `removed_value` to a result place for every window.

hgraph: partial

- Holds the position or key of an inferred child binding through pack expansion
  and static value-function captures (FN-8, FN-14, FN-17). A payload read happens at
  the use, and a failed plain read names the child and reports the use's HGL location. A child bound
  inside a value helper, or checked where the helper reads it, borrows its captured
  parent's endpoint, an entry of an enclosing pack among them (#2436).
- Writes checked child, dictionary, unsized-list and window reads in the analysed
  value, result or nullable form. A dictionary omits wholly unset entries and a
  partial valid entry fails its whole read.
- A sampled window has no delta (CTRL-2). A result read gives
  `value.unset_read`, a nullable read gives null and a plain tick-count
  delta read fails with that code. `removed_value` gives the error there too (#2040).
- A direct index of a window's value, `readings[0]`, reads the ordinary `list<V>`
  the window read gives, oldest first, no child of the endpoint (TYPE-11, ERR-14, #899).
- Left: Window shape and remaining delta limits are under TYPE-11, END-3 and
  END-9. List children and nested dictionary entries have the EXPR-7 limits.
  A sampled `publish` entry reads so too, at once and through a feedback
  (SVC-52, SVC-53).

hgl-rust: partial

- Checked reads of a hand-wired window report `value.unset_read` for a list
  below the minimum, an absent arrival or an absent departure (#3798).
  Generated nodes can retain that fault in a scalar result for either
  change (#4524), also in the result of its `T?`. A null that left is no change in a
  `result<delta<T?>?, error>`, where one that arrived is a published null (#5732). Checked whole-window results remain open.
- A `delta_value` of an input of any other type fails with `value.unset_read` in a cycle in
  which that published nothing. A `T?` place takes null for it, and a
  `result<delta<T>, error>` the failure, which is not the `ok` of a published null (#5307).
  Left: an input that holds a window in a field or an entry. Its `delta_value` is refused by name.
- A plain read of a part at an index or a key known as the node runs fails with
  `value.unset_read` where the part has no value, also where its type is nullable, in generic
  code too. A nullable part is null there only under `all_valid` of its parent (TIME-9). A
  struct or a tuple read whole takes its unset optional parts as null, and fails for any other (#5947).
  Left: the `result<T, error>` and `T?` forms of such a read, a part that an inferred `let`
  holds, and a dictionary whose entries are nullable scalars.
