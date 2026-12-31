## EXPR-24

analyser: planned

- Proposed: compound assignment into an `out`-rooted place reads the place under the usual `out` guard and validity rules (`payload.unguarded`, `value.unset_read`; EXPR-18).
