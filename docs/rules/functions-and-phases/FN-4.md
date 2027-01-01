## FN-4

analyser: partial

- The selected role decides the type of a written generic value argument (GEN-8, GEN-14a). Tested in `declaration_calls`.
- A temporal and a value definition may share a name
- A call in a graph takes the temporal definition of a pair when given a connection, and the value definition when all arguments are ordinary (FN-6, GEN-5)
- A temporal function name, or an anonymous function that captures a connection or calls a temporal function, selects the temporal definition (FN-17, GEN-6). A callable both roles admit directly leaves the choice to the other arguments. The selected definition checks its template's input types.
- A graph that passes a bound `const fn` parameter's result to a named pair uses the callback's actual inputs and captures to choose the role. The selected definition checks its own inputs and result uses once the callback binds. Only that definition and consumers of its actual result contribute nested generic applications, including through a forwarding graph (FN-6, FN-17, GEN-3).
- An invariant rejection at a bound callback's use is told at the call that fixes the binding and not repeated at a forwarding caller of it; a rejection only a caller's binding makes is told at that call.
- The selected definition checks the call's signature
- Nested anonymous callbacks given to pairs reuse phase checks across unread lexical locals, branches, and monotonic temporal probes, and skip redundant inner committed reads while probing a role so each callback is read a bounded number of times at arbitrary nesting depth. A referenced local whose category or type affects selection still keeps its actual phase and type. In a generic pair, an unresolved callback input leaves independent result and parameter-annotation evidence in declared argument order (GEN-2, FN-17).
- While the role of a pair is probed, an argument of an operator call in a callback is read in the place of each candidate, also where that place names the callback input whose type is still inferred. An operator call inside a constructor or a generic call can give another type there than alone, so the callback selects the candidates that it selects with its input type written (GEN-5, #4579). Left: an argument that itself holds an anonymous function keeps the type it has alone there (#4508).
- A call in value code takes the value definition. An eval's target takes the temporal definition where it exists.
- An operand whose type only its place says, such as a call whose candidates differ in their results, is read as the parameter it is given to, the value definition's first, to say whether the call has a connection (GEN-5, #666). The parameter's type can come from a written generic, or be the element type of a homogeneous pack (GEN-8, FN-8). In a generic pair it can also come from the type that the call's place expects of the result, as in `let v: i64 = same(made())`, through a pair in the operand too (GEN-2b, #2924). Tests: `written_selection`.
