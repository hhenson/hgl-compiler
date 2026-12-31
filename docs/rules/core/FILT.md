## FILT-1

hgraph: done

- Writes `ok_value`, `err_value` and `not_null`. Core writes them in HGL; the target has no code of its own for them. Core's `tests/core_conformance/value_filters.hgl` checks what they publish.

## FILT-2

hgraph: done

- A drop leaves the node's output as it is, with no tick.

## FILT-3

hgraph: done

- The output is invalidated in the cycle its input loses its value.

## FILT-4

hgraph: done

- `ok_value` and `err_value` publish each value whole: an equal scalar ticks and an equal set does not.

## FILT-5

hgraph: partial

- `not_null` of a scalar `T?` and of a `Quote?` passes on each value.
- Left: a part of a struct published to a null `Quote?`, whose other fields read as zero (TYPE-14, #1605), and a `set<T>?`, a `dict<K, V>?` and a `list<T>?`, which the target does not write yet (#2587). Core's cases of these wait in hgl_core#785.

## FILT-6

analyser: partial

- `ok_value` of a plain T rejects (`type.mismatch`).
- `not_null` of a `signal` rejects at the call, as it has no delta (`delta.unsupported_shape`, GEN-7).
- Left: `not_null` of a `rolling_window` or of an `atomic<T>` that holds no null is accepted (#2599).

hgraph: partial

- Writes `ok_value` of a `result<i64?, error>`, `err_value` of a result whose error is an enum, and `not_null` of a plain T and of a `result<T, error>` where a T is expected.
- Writes `not_null` of an `atomic<T?>` for a composite T, and of a result with no T expected, preserving failures (GEN-2b, `inferred_result_keeps_failures`, #4889).
- Left: `not_null` of a `result<i64?, error>` where an `i64` is expected (#2157).
