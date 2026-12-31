## EXPR-33

analyser: done

- A set written with an entry that is a connection, in braces or in brackets where a set is expected, and a dictionary with a key that is one select among the candidates of core's `make_set_` and `make_dict_`, with the type the place expects requested (GEN-5). One a program adds (GEN-4a) makes the literal its call, in each instance of a generic graph too (GEN-7). Core's leaves it the literal.
- EXPR-9's checks are of the literal and come first: `type.mismatch`, `set.duplicate_member`, `dict.duplicate_key`, `signal.position`.

lowering: done

- Where core's candidate is selected, the literal is a lifted value function whose parameters are its parts, a key and a value each its own (`wire::written`, FN-6, FN-11): a pair waits as they would, not as their tuple.

hgraph: done

- Writes the lifted call as any other's: its node evaluates the literal and publishes the change from the one before (`emit/composites/collections.rs`).
