## ERR-8

parser: done

- Only `restart` is accepted in the optional braces after `capture`.

analyser: done

- The option takes a wiring-time bool.

lowering: done

- ERR-8.3, MAP-2, TIME-10: a captured map watches value ticks of free connections and designation changes of whole arguments passed by reference (#4148).
- The enclosing graph evaluates the option before the arguments of the covered call.
  Admission and cycle checks include its service calls (SVC-11, SVC-39).
  Its writes and possible failures count in argument order (EXPR-2, EXPR-3).

hgraph: partial

- The host stops the failed part before its next sibling runs (TIME-2).
  Later input ticks can wake the initial host. It skips the stopped part
  even when only `.value` is read (`capture_tests.cpp`, #5083).
  A second host, of the rank of the first (TIME-2, #5347), starts a fresh part as
  conditions 3 and 4 say. Its two distinct live switch branches share one compiled
  graph so
  consecutive input ticks can each start a fresh part. For condition 3, an
  ordinary argument counts by its value ticks, not by a move of the
  designation beside it (#2111)
  (`captured_reference.hgl`, `fixtures::captures`, TIME-10).
  A parent node retains both outputs. A feed that a map callback reads
  contributes a tick too (SVC-4).
- After failure an outside endpoint returned by reference still supplies
  publications, withdrawals (END-4) and silent key changes (SET-1). Each position of a tuple or fixed list made
  of separate connections counts by itself (EXPR-9). A withdrawal in the
  failing pass clears the value (ERR-8.1). Selecting an empty endpoint in a successor
  leaves the outside observation in place until the successor has a value.
  Its first publication takes precedence over a simultaneous endpoint tick
  (CTRL-13, `review.capture_results`).
- A switch whose selector then matches no case leaves what its last branch gave:
  an outside endpoint goes on, and a value of the part's own stays (CTRL-6, #5887).
  The designation of a whole result that a selection in the part gives names the
  endpoint outside itself once the part has ended, also where another node failed.
  So does an entry `d[key]` that the part selects before a branch returns it (#5921,
  `demo.captures`). An entry that the part returns directly goes on whatever other
  keys do (`review.captured_entries`).
  An ordinary argument that the part returns with no selection and no `ref` is not
  observed through a reference, so `.value` keeps its last value (#4492).
- On restart, the captured part samples its ordinary input bindings with
  a whole delta and the restart time (CTRL-2, with the window exception).
  An inner capture starting in the same cycle also samples inputs from outside
  the part, including in a branch selected during that cycle (ERR-8.6). Such a
  branch also samples what the part makes outside it, so a window that the
  part makes has no arrival there (CTRL-2, TYPE-11, #4168).
  A first attempt samples the same way where its branch is selected while an
  input holds a value, with its inner captures (#3962) and the `.value` of a
  call that gives such an argument straight back. Tested by the capture
  samples fixture.
- The caller supplies its designation as data across both boundaries. The
  part restores the reference and follows clears. A new request client samples
  a held argument when it joins. The raising node's wiring slot identifies
  errors across attempts. Nested graphs keep their own identities.
- The first arrival at a window of a new part takes the place of the window held, also in the cycle
  in which a value of that one leaves by age (END-9, #5262). Test: `demo.window_refills`.
- `capture(map, f, xs)`: a fresh result replaces retained window history, keys and fields.
  Key-set notifications follow membership even before a first value (SET-1).
  A silent successor leaves those keys in place until it has a value.
- Three traces in the pinned core still assume a surviving child (hgl_core#884).
  The replacement assertions in `hgl_cli/tests/fixtures/probe.captured_function.hgl`
  run with the helpers assembled by `hgl_cli/tests/hgraph/captured_functions.rs`.
- The first part starts with its parent before evaluation, including in runs
  with no cycles. HGL start and stop failures
  escape enclosing boundaries with their raise sites (ERR-17). An exception of
  the host is no HGL failure (ERR-1): it ends the run from evaluation and hooks
  alike, and ticks no error (#2079). One from evaluation passes as it was
  thrown, and hgraph's root graph nests it in one that names the node.
- Left: an outside endpoint behind a member of a `map` in the part keeps its value and is
  not followed (ERR-8.5, MAP-10, #5957).
- Left: the place of a failure that native code held and threw again, as listed
  under ERR-17 (#5032).
- A writer's completed shrink clears dropped empty children before a capture
  resumes its parent. Pending tail state ends with the cycle (END-10, #3196).
- Left: a position of a tuple, struct or fixed list that came through a selection in the
  part may keep its last value after the part has ended (ERR-8.5, TYPE-5, #5936).
- Left: Capture support follows the unsupported callable and instance limits
  listed under ERR-7. Publication forms follow TYPE-9.

hgl-rust: partial

- The first part starts with its parent. Evaluation failure stops it after
  completed writes, including the other due map members (MAP-12). Restarts
  follow conditions 3 and 4. Further walks in the failure cycle cannot restart it.
  Lifecycle failures and panics escape without publishing a new error.
  The host retains the error site and time and copies scalar results and
  dictionary entries, including vacant keys. A fresh empty dictionary
  ticks even when the retained dictionary was empty.
- Tested by hand in `runtime/rust/tests/graph/capture.rs` and
  `runtime/rust/src/capture/tests.rs`. A generated `map` in a capture
  gives the error of its member and starts fresh members at the next input (MAP-7,
  #4736). Test: `generated::captures`. Window expiry, nested collection results and service
  inputs remain open.
- Generated code has `restart` and fresh parts with any result listed under ERR-7. A part
  of a struct is held and published alone (`generated::captures`, #5191). Its readers and
  those of the error are woken apart, also where nothing reads one of them (`graph::capture`, #5273).
- ERR-8.5: `.value` goes on with an endpoint outside that it observed through a reference:
  the entry that `d[key]` selected (also where a branch or an inner `capture` in the part
  gave `d`, #5501), what a branch gave, or an argument that is such a reference where the
  `capture` takes it. So it does through an inner capture or in one part of a composite,
  wherever in the part it was selected (#5488). It hears of its ticks and losses, in the
  failing cycle too, until a new part has a value. A later entry of the key is another one
  (END-10). A switch whose selector then matches no case leaves the endpoint of its last
  branch (CTRL-6, #5685). What a `ref` result of the part designates is followed so too, also
  where the node designated it in the cycle of the failure (ERR-8.1, #5710:
  `review.capture_references.hgl`). An ordinary argument that the part gives straight back is
  no reference: `.value` keeps what it held (#5899). Tests: `graph::capture`, `graph::rewalk`,
  `generated::captures` (with `review.capture_endpoints.hgl`,
  `review.capture_copied_entries.hgl` and the cheat sheet's `unmatched_switch.hgl`).
- Left: an outside endpoint behind a member of a `map` (where hgraph keeps the last value
  too, #5957) or a mesh ask (mesh generation awaits #3905) keeps its value and is not
  followed (#5501). A `capture` of what a `map` or a `reduce` makes of a reference is refused.
