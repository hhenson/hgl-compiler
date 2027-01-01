## TIME-12

analyser: partial

- A known global store key, including one resolved from a `const` parameter or
  generic value, is used with one exact ordinary type in a program. A
  conflicting `put` or `get` is `store.key_type` at the later use (CAP-6). A
  payload that names a generic parameter, in a constant too (`list<i64, N>`),
  has the type each instance gives it, and a conflict only an instance has is
  told at the call outside every generic body that led to it (GEN-7p). The
  conditions of `expect` lines are read as the body is (FN-20). The check
  includes direct anonymous calls with the enclosing instance's payload
  types (FN-7, #4729) and anonymous functions in an application's
  `run` or `eval` arguments (FN-14, RUN-1).
- A key read from a `str?` is as known as its value (ERR-12), and a constant
  that `map` hands to a named callback fixes that callback's `const` parameter
  (MAP-2). Left: a callback with a pack of its own, and a `const` of the
  enclosing function that a `let`-bound anonymous function hands on (#2305
  is to reject that `let`).
- The run's own key `"run.output"` rejects with `store.reserved_key` where the
  text fixes it, at the call that fixes it (GEN-7); keys that can differ
  between calls of a cycle or are computed in composition are left to the
  target (CAP-6).
- Target scope (separate from the analyser's part): graph-build and runtime
  checks for computed or dynamic keys, cross-program `store.key_type`
  failures, and runtime store semantics belong to the targets (the runner's
  rejection cases of `store.key_type` cite TIME-12 in
  `crates/hgl_cli/tests/rejection_owners.rs`; the hgraph target still cites
  TIME-8 for its checks).

lowering: partial

- `store::Keys::of` expresses keys fixed by a node's or source's configuration
  for the proposed attachment check (CAP-6, TIME-8). It follows helper
  arguments through instances and leaves keys that change around a cycle
  to the operation. Tested in `crates/hgl_lower/tests/lower/store.rs`.
- Left: the walk skips helper `expect` conditions (FN-20, #3440).
