## TIME-8

analyser: partial

- `inject` names one of the listed capabilities and binds each but `out` to a local of the type core declares for it; `alarm` and `scheduler` in one node are rejected (`inject.alarm_and_scheduler`)
- `run_config` is an application's and an integration test's, and no function's (`inject.position`, RUN-6); braces after any other capability are `inject.configuration`
- A capability type may be written as the whole type of a parameter of a `const fn` or native value function, or as a type listed in an operator declaration's membership (GEN-3). Other positions reject with `capability.as_value`.
- The analyser reports `capability.as_value` for a capability held in `state`, `cache`, a tuple, list, set, dictionary or struct, returned or published, or given to a parameter written as a generic parameter or `any` (hhenson/hgl_spec#73). A `let` and an argument to a parameter of its type are uses. A property is read with its type (NATIVE-6).
- A capability alias assigned by a discarded reading is restored through `Mark`, including where the assigned `var` predates that reading; a clean by-place reading keeps the alias with its other flow (EXPR-3, GEN-5).
- A capture by an anonymous function is reported: of the injected name by the resolver (`name.captured`, FN-14), and of a `let` it is bound to or a parameter of its type here
- A wake asked of the scheduler or the alarm, a call of core's `schedule`, with a duration the compiler sees, a literal, a constant or a constant expression of them, that is not more than zero rejects (`schedule.duration_bounds`): in `start` a negative one, and in a `when` or `stop` zero too; in a value function given the capability a negative one, and a zero is left to the target, since the rule does not say whether a call there is in `start`

lowering: partial

- `capabilities` records what a node needs directly and through value
  functions. `store::Keys::of` supplies configuration keys for attachment
  checks (CAP-6, TIME-12).
- Left: helper `expect` conditions in the key walk (#3440). The target
  supplies the capabilities and performs the checks.

hgraph: partial

- Supplies the declared node, source and application capabilities, including timers and
  run configuration. Wires them before initializers that read them.
- Drops a `datetime` wake on either clock at or before the evaluation time, except
  for an equal-time request in `start`. The first drop warns once per node
  with its display name and the requested time. At stop, the node logs the
  number of further drops.
- Branches and mapping children are wired before the run, on the run's store
  (FN-3, FN-9, CRUN-7).

hgl-rust: partial

- The scheduler drops past requests and equal-time requests outside `start` before reading the wall clock. Generated nodes inject `scheduler`, `alarm`, `clock`, `logger` and `global_state`, and sources the last three. They lend each to a value function (CAP-1 to CAP-6). Left: a capability bound to a `let`, a timer given twice in one call, and `buffer_pool`.
