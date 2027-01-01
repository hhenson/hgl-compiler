## GEN-36

analyser: partial

- Native signatures and repeated dispatch conditions match `T != U` with `!(T == U)` as a nonbinding comparison, including reversed operands (NATIVE-2, GEN-39b.7, tests in `rules` and `dispatch`, #4880). Left: general equivalence in the requirement solver and native conditions compared as written.
