## TIME-13

analyser: done

- `buffer_pool` is one of the capabilities that `inject` names (TIME-8), but not in a source (`source.statement`, SOURCE-1). A constant or an adaptor's option of the type `BufferPool`, or an option of the type `BufferPool?`, is given a call of core's `make_buffer_pool`, the name of a constant that is a pool, or a `null`. A node reads a pool in its hooks: for a property, for a `let`, or for a parameter of its type. Every other use of a pool, its type or `make_buffer_pool` rejects with `capability.as_value` (`pools`): a pool given to a place of the type `any`, `make_buffer_pool` given as a function, a pool in the size of a type or in a `requires`, and in the operand of a `type(...)` what would reject around it. A call whose known settings core's CAP-9 fails is `constant.failure` (UNIT-13).

hgraph: done

- A pool is each run's own. A constant that is one is
  made at its first read in a run, and no `static` holds it. A `bind` gives a native
  adaptor the pool itself, or the run's own for a `null`. The blocks of `+=` come from
  the run's own pool; a short value has memory of its own (TYPE-24, core's CAP-9, #2825).
