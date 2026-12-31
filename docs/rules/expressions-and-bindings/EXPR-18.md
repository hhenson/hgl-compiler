## EXPR-18

parser: planned

- Compound assignments with optional operator configuration (`#1051`).

analyser: partial

- A compound assignment to a place that is never written rejects: a module `const` (`binding.immutable`, EXPR-3) and `out` of a `ref` result (`binding.immutable`, FN-16); one outside a `when` reports what a write of `out` does (`out.lifecycle`, TIME-7).
- A keyed right operand takes its schema as it does after a binary symbol (EXPR-10). An atomic `out` is updated as its payload and publishes the whole value (TYPE-9). A local in value code is checked for definite assignment after the right operand.
- Left: compound assignment operator identity binding and `var` endpoint calls (`#1051`).

lowering: partial

- The left operand of a graph compound assignment reads its leaf from the parents saved before the right operand runs (`hgl_lower::wire::children`).
- One of an ordinary value marks the operand its candidate reads last (`code::Argument::last`, #3713).
- A local compound assignment in a value function stores the call result with `Do` or uses the in-place `Append` plan (TYPE-1, #4426). The `functions` golden shows the operand marked `last`.
- A whole atomic output uses the publication action with the compound call's target argument read last (TYPE-9, TIME-7).
- Left in graph wiring: writes through list or dictionary indices and atomic fields.

hgraph: partial

- For graph compound assignments to fields and tuple positions, generated
  wiring saves the left operand's parents before the right operand can
  rebind the root (GEN-21e.3, Core IDX-7).
- A guarded compound update of a whole atomic output publishes the new payload (TYPE-9, TIME-7).
- One of an ordinary value evaluates its place's indices, then its right
  operand, and then reads the place, a `str` append included (`emit/calls.rs`).
- A nullable receiver in that place is checked at lookup (GEN-20g).
  Tests include `examples.assignment_through` and `demo.nullable_places`.
- Left in graph wiring: writes through list or dictionary indices and atomic fields.
