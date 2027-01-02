## TADD-1

analyser: done

- The option selects core's temporal candidate; without it the value candidate is selected and lifted (OPS-9).

## TADD-2

analyser: partial

- The candidate requires the value operations for the operands' common type.
  For `T?`, `atomic<T>` or `atomic<T?>` it asks for them on `T` (GEN-16).
  It converts nothing.
- Left to core: a struct and a tuple part by part (hgl_core#747).

## TADD-3

hgraph: partial

- Writes core's node: both operands, the left alone, the right alone, and otherwise a null or an invalidated output, in that order.
- `demo.identity_subtraction` checks that subtracting two minimum `i64` values
  gives zero and a right-only minimum raises `numeric.out_of_range` (OPS-9, NUM-2).
- Left to core: a struct and a tuple part by part (hgl_core#747).
