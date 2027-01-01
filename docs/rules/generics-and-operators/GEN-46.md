## GEN-46

diagnostics: done

- The catalogue lists `impl.closed` and `operator.unordered`.

analyser: partial

- Reports `parameter.configuration` at a misplaced or repeated order entry and `operator.unordered` for an ordering call refused by a comparison declaration. GEN-43 and `impl.closed` belong to the second change in #4735.
