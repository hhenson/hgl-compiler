## ERR-6

analyser: done

- Brackets read an ordinary dictionary by its key. Core's two-argument `get` gives `result<V, error>` and the place selects its form (ERR-15).

hgraph: done

- C++ brackets perform a strict read. Two-argument `get` returns the whole result to the
  recorded ERR-15 form. A temporal dictionary child is an endpoint read (ERR-14).
- Evaluates the fallback in ordinary argument order, including on a key hit.
  The resulting fallback and the held value can both be null.

hgl-rust: partial

- In value code brackets fail for an absent key, and `get` gives the whole result, whose
  message is hgraph's. A held null is a success. Tests: `a_dictionary_read_gives_a_result`,
  `a_read_as_a_result_tells_null_from_absent`.
- Left: a lifted `get` without a fallback (#5517).
