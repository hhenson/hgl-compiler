## TIME-15

analyser: done

- Proposed: a use of the run's own key `"run.output"` is `store.reserved_key` where the text fixes the key, at the call that fixes it (GEN-7). Keys that can differ between the calls of a cycle, or are computed in composition, are left to the target (CAP-6). Tests: `capabilities`.
