## GEN-38

analyser: done

- Rejects a `getitem_`, `setitem_` or `slice` candidate outside core declared for a list, tuple, `str`, `bytes` or window, and a `getitem_` or `setitem_` candidate for a dictionary, with `impl.index`. The check looks through nested `T?`, `result` and `atomic` wrappers and names the underlying type (#1610, #1620, #2935, #2936, #3212, #4350). Tests: `operator_symbols`, `element_reads`, `slices`.
