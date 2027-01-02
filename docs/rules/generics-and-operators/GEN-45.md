## GEN-45

parser: done

- Reads `ordered: false` and `ordered: requires …` as separate entries in the declaration's braces. The entry declares no call option. The grammar tour covers the separate order statement node.

program body builder: done

- Holds the written `ordered` marker in the declaration descriptor. The declaration fixture checks that the marker has its own origin, introduces no binder, and passes the clean-lowering check.

analyser: partial

- Checks the candidate kind, repeated entries, option defaults and references to options. Evaluates the order condition using inferred generic arguments when testing ordering, and checks native signatures for a matching entry. The pinned corpus includes `examples.no_order` and `examples.order_test`.
