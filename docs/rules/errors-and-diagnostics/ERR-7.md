## ERR-7

analyser: partial

- `capture(callable, args...)` in a graph reads the call it names, from the same arguments less the name, as that call is read; in a value function or a hook, of what names no callable, and of a call that composes nothing it is `capture.phase`
- Bound with `let`, `.value` is the call's output and `.error` an `error`, both connections; `.value` of an outputless call is `capture.output_field`
- A function parameter is a callable it names (FN-17, #2391): the call is checked against the parameter's function type, and a `const fn` parameter given no connection is `capture.phase` at the call that makes the instance
- An instance also rechecks captures in nested anonymous graph bodies once the captured callable or the category of a captured local is known (FN-14, #2460, #4183). Test: `results::a_capture_inside_an_anonymous_graph_is_checked_in_the_instance`.
- Checks a direct `.value` or `.error` read as well as projection from a `let` binding.
- A list written out with `.value` or `.error` in it is settled before the `reduce` or `map` it is given to selects, as the same list bound with `let` is (RED-3, RED-5, MAP-1, #5365). Tests: `results::a_part_of_a_capture_in_a_list_settles_the_call_around_it`, `tests::captures::a_list_written_out_takes_a_part_of_a_capture`, `generated::captures::a_list_written_out_takes_a_part_of_a_capture`, `review.capture_list_entries.hgl`, `review.capture_error_entries.hgl`.
- Core's captured `slice` rejects a constant zero step at the argument (EXPR-35). A live zero step fails inside the boundary. Tests: `slices`, `child_sinks`.
- Any other use of a whole `capture`, bound with `var` among them, is `type.mismatch` at it: the name a `let` gives it is read only as `.value` or `.error`, and a second `let` takes neither.
- Left: Dropping the whole `capture` is unchecked.

lowering: partial

- Wires a temporal error boundary and its two connections (`hgl_lower::wire`).
- Finds the inputs the call may give to a reference input, so the boundary keeps
  their designations, and those it also projects (`hgl_lower::references`, #2105).
- Finds the calls that may return a designation: a `ref` result, or a graph that
  gives on one, its own parameter, a part of one or a temporal selection, also
  through another capture. Where those are only the designations of arguments, it
  says of which (#2111).
- A temporal branch takes `.value` and `.error` of a capture around it as
  connections of their own types (`hgl_lower::selection`, #2134).
- Left: a `capture` of a service (`CAPTURE_SERVICE`), of a native with no wiring (`CAPTURE_CALL`), of a native that takes a function or a pack (`CAPTURE_INSTANCE`), and of an ordered `reduce` (`CAPTURE_COLLECTION`, #370) are reported, and a function written in place that reads a capture (`UNREAD_CALL`).

hgraph: partial

- Wires an error boundary around a resolved temporal function, a temporal
  HGL operator candidate, a temporal native candidate whose wiring the runtime
  provides, or a lifted helper and exposes its value and error connections. The
  function given for a captured function parameter is one of these (FN-17, #2391).
- An anonymous function given for a captured function parameter is called inside the
  boundary, and what it captures crosses as further inputs (FN-14, FN-17, #2461).
  Two captures of one name, one of them that of a function it calls, stay apart in
  the boundary and in a lifted call, inside it or not (FN-6, UNIT-12, #3053).
- hgraph forwards a dictionary's key-set projection through the boundary for
  direct `capture(keys, rows)` and an HGL graph returning `keys(rows)` (SET-1, #897).
- Captures calls with fixed packs or inferred heterogeneous packs, and emits
  direct reads of the capture's fields.
- The callable receives the arguments of its own call: an input it may give to a
  reference input crosses as `::hgraph::REF<S>`, with its designation, and also as
  `S` where the call projects it or gives it to an ordinary reader too (CTRL-13).
  One the call may return crosses on both too, so
  that `.value` has the ticks of the argument's own, a selection's sample among them
  (CTRL-13, #2111). A `ref` result passed in is absent before its
  first reference and cleared on withdrawal inside the boundary too (TIME-10,
  FN-16, #2105).
- `.value` is an output of the boundary's own. It takes the sample of a change of
  branch inside the call (CTRL-13). After failure it continues to observe an
  outside endpoint through a returned reference. For the part's own endpoint it
  keeps the last value without a tick. A new part takes over when its result
  holds a value (ERR-8.5, #4492). A node beside the boundary publishes the
  designation for a `ref` input given `.value`. This covers a `ref` result or a graph that
  gives on one, an argument, a part of one or a temporal selection, also through
  nested captures (`hglrt::designated`, FN-16, TIME-10, #2111). `.error` has none.
  An argument given on is a reference only where the caller gives one, such as a
  `ref` result, a live element or a selection (`hglrt::designates_reference`). For
  an ordinary argument a `ref` input takes the boundary's own output, which keeps
  its value after the part stops (ERR-8).
- An argument of which the call returns only a part, or one through a selection,
  serves the call by one port. That is its value where it may have ticks of its own
  (`hglrt::has_own_ticks`), and a part of it is designated through the same part of
  the designation that crossed beside it (`hglrt::captured_argument`). An element at
  a live index or key, of it or of `.value`, is designated by a second selection
  from that designation, one for all readers of the element.
- Left: in a branch or a `map`'s child, an argument that comes from around it counts
  as an ordinary one where the call gives it on, so a reader that saves `.value`
  there follows the capture.
- Left: such an argument with ticks of its own that the call returns through a
  selection is designated as the part's copy of it (#4108). A branch that gives
  `.value` on gives the ordinary connection, so a reader that saves the branch's
  result follows the capture. A designation of an endpoint made inside the part
  ends with the part.
- A list written in the graph, or a struct or tuple with a field rebound, crosses
  position by position, so the callable reads each position's own connection
  (EXPR-9, EXPR-15, #2246).
- Left: Capturing an unsupported target or unemitted callable instance (for
  example, direct capture of temporal `reduce`, a native temporal
  function, or a native candidate with no provided wiring) is declined with
  `target.unsupported`. A key set nested in a captured composite output is not
  owned. Temporal schemas follow TYPE-9.

hgl-rust: partial

- Hand-wired graphs expose a captured value and error as independent
  connections. An outputless graph of sinks exposes only its error.
  Every part of a composite value ticks, and wakes its own readers alone (#5375).
  Tests: `graph/capture.rs`, `capture::tests::a_part_wakes_its_own_readers`,
  `generated::captures::a_captured_composite_gives_all_its_parts`.
- Generated graphs have `capture` of a graph, a node, a lifted call and a `map`, with a
  scalar, an enum, a nullable, an `error`, a `result`, a struct, a tuple, a fixed list, a
  set or a dictionary of scalars as the result, or none (`graphs::captures`, #5191). One
  can stand in a branch, in a member and in another, and a branch takes either connection.
  Tests: `tests::captures`, `generated::captures`.
- Left: a window taken or given, a dictionary of structs or an `atomic` as the result, an
  input given to a `ref` parameter, and a function written in place that reads a capture.
