## EXPR-14

analyser: done

- A value function's declared configuration slots take graph-construction values. Both spelling forms reject a connection in such a slot (`connection.as_constant`).
- An ordinary slot can receive a lifted input, including through a symbol's braces (FN-6). The selected declaration decides when candidates use the same option name in different slots.
- An instance checks a configuration argument again if its category was unsettled at declaration (GEN-7). In a value function or hook it is a value of the invocation.

hgraph: done

- Holds numeric tolerances at graph construction. Lifts an ordinary connection such as `calendar` or `utc` as an input. Value and hook calls evaluate their configuration at invocation.
