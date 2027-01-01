## TIME-14

analyser: partial

- Proposed: `valid`, `all_valid` and `last_modified`, and an `endpoint<T>` parameter, take a child of `out` (#4602). Tests: `own_tick`.
- Left: a child of `out` whose field waits for the instance, `valid(out.bid)` of a result `S`, is `endpoint.argument`
