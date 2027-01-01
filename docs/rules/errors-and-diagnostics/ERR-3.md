## ERR-3

lowering: partial

- A hook's proved payload read records the success or error arm and its payload type (`code::Taken`, #3556).
- A tag test carries its operand and requested arm in `code::ResultOp` (#4524).
- Left: child endpoint paths.

hgl-rust: partial

- A guard proves the side of a `result<T, error>`, in value code of any T that it holds and
  in a node of a connection with a scalar or an enum T, and `.value` and `.error` read it. A test of a connection is a node of its own.
  Tests: `tests::captures`, `generated::captures` (#4524, #5191).
- Left: a connection with any other T, and an E that is not `error`.

hgraph: done

- Emits the result tag test and the corresponding success or error payload read after
  the analyser proves the tag.
- A tag test of a whole result connection is a read node of its own (FN-6): an Err
  is data, an invalid input gives no tick, and the test grants no payload fact.

analyser: done

- `is_ok` and `is_err` take one result by position and give a `bool`. A graph instance checks the argument when its type first settles (GEN-7).
- An instance checks a direct tag test or a test of an inferred `let` against the operator's selected result. A written result place still guides selection (GEN-5, GEN-7).
- A direct guard on an immutable result binding proves its tag: in the branch it holds for, across `!` and the Boolean connectives, and after a branch that returns
- A block passes on proofs about outer bindings. After an `if` or `switch`, a tag, non-null fact or validity guard holds if every surviving path proves it (ERR-12, TIME-4). An omitted selector value contributes only its selector facts (CTRL-11).
- When the named cases cover every enum member or both Boolean values, the `default` is unreachable and contributes no path to the merge. This includes generic labels that must cover every value in each valid instance (CTRL-6, GEN-7 I8).
- A `while` proves its condition false on exit. A loop body alone proves nothing after the loop.
- `binding.value` and `binding.error` need the matching fact (`result.required_variant`), and have the T and the E
- A tag proof for a child held by an inferred `let` applies to that binding. The read still has the child admission and validity checks (ERR-14, TIME-1).
- In a graph a test of a connection gives no fact. A deferred projection checks its
  saved lexical fact against the settled category of the result (GEN-7).
- A direct tag test in a `while` condition proves the tag in the body. A guard on a
  loop's immutable iteration binding proves the tag for that binding.
- A `switch` on a direct tag test carries the fact into the case each side selects
  (CTRL-6) and keeps it on paths that survive a terminating case, through the other
  case, a `default` taking the side no case names, or the one side no case names,
  which an unmatched selector reaches and fails the run on (CTRL-6). A saved bool
  supplies no fact.
