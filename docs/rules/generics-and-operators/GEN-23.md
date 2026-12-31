## GEN-23

analyser: partial

- Proposed rule (#1356): rejects a candidate that omits `const` or `var` on a parameter or callback type (`impl.parameter`, GEN-6c), including a temporal candidate that omits `const` on a declared configuration parameter (#2288, `signatures.rs`). Tested in `forms.rs`.
- Left: rejecting a candidate whose parameter writes a type other than its operator's (`GEN-6b`, #812, #1052).
