# Program execution

`program-execution.md`

## RUN-1

parser: done

- `run_expression`: `run`, a configuration in braces where one is written, and `run_target`, a name or a qualified name with generic arguments where written and the call's arguments; `eval_expression` the same

analyser: done

- An application's run statement calls an entry, a temporal function with no temporal parameters (`run.entry`), so the entry's `const` parameters take constants. A parameter that takes a function is not temporal (FN-1): the call gives it a named or an anonymous function. A dispatch or a mesh has a temporal parameter (GEN-39a, MESH-1). A test's `run` follows TST-17.
- It gives no configuration (RUN-6)
- The typed statement is `Module::run_body`

lowering: done

- An application's run statement is planned once (`hgl_lower::runs::Runs::application`): the arguments written and the defaults left out, held in that order where they may fail (EXPR-2), the entry's held call over them, and core's `record` of its result.

hgraph: partial

- Emits an application entry calling its temporal target, binding ordinary arguments and
  recording its result, read back as test eval reads it (CRUN-8, #1346).
- Left: An unrepresentable run target or unavailable native body is reported, along with
  unsupported omitted defaults (UNIT-8).

## RUN-2

driver: partial

- `hgl run` runs the program's one application, or the one `--application` names, once the program is accepted and the target writes all the application needs
- `--arg NAME=VALUE` replaces an argument of its entry: the value, one HGL expression, is put in the run statement's text and the program checked again, so it is held to the type it replaces and is a constant as a written argument is. A parameter that takes a function is not replaced, and naming one is reported
- A partial generic argument list keeps its written prefix. The driver supplies the inferred suffix before reading a replacement and gives each named generic value only once. If moving a named value to reach a generic default empties the call, an override can still supply the first ordinary argument (GEN-8.2, GEN-8c, GEN-8d).
- Inferred entry arguments can name an enum through the application's module alias, so a replacement can use the contextual member spelling (TYPE-7). A generic value that is an enum member is written through the alias too, and one that is a type as a `type(...)` expression (UNIT-2, TYPE-18).
- `--config FIELD=VALUE` supplies a field of the run's configuration (RUN-6): written in the braces of the application's `inject run_config`, over the default of the field, or in an `inject run_config{...}` written before the run statement where the application has none
- Left: interfaces and providers

lowering: done

- Admits the services of each run (SVC-11): what fails has no plan and is reported (`hgl_lower::services`), and a target does not write the run (`Services::refused`)

## RUN-3

analyser: done

- `run` is written in an application and in an integration test: in a test that is none it is `run.position`
- `eval` and `run` in a function body, a test's helper and an anonymous function included, or in a declaration expression are `run.position` at the word; blocks held by a test's own `assert raises`, `if` and `for` statements remain admitted
- Placement is judged where the typer does not read the form: a local's initializer when the parser left the local unnamed, and what a rejected `eval` or `run` holds, each at its word. A test's own blocks keep their forms; an anonymous function in either is outside them
- A run statement in a module is UNIT-14's

lowering: done

- A run's mode is its plan's (`hgl_lower::runs::Mode`): `eval` a simulation, `run` real time, an eval's and an application's run statement's.

hgraph: done

- Chooses simulation or real-time execution as written, records the result and supports
  stopping a real-time application through its host.

## RUN-4

hgraph: done

- Applications and evals start a fresh run with its own store and lifecycle.
  Both use the runtime execution interface in `hglrt/run.h`.
  Construction, start, evaluation and stop failures retain their phase, and
  the run cleans up after failure. An entry argument, held or written in the
  call, is evaluated in construction (#2078). Wiring the children is part of it,
  so a failure there precedes the first cycle and no capture sees it (#2429).

## RUN-5

optimiser: planned

- No pass changes an observable trace, effect, failure or cleanup

hgraph: planned

- Comparison with another execution strategy awaits a second target.

## RUN-6

parser: done

- A configuration in braces after `eval` and `run`, and after a name in an `inject`, read as an operator's (`OperatorConfig`)

analyser: done

- Application `bind` options see an earlier explicit injection (UNIT-14, `binds`).
- Each entry names a property of core's `RunConfig` (`argument.unknown`), once (`argument.duplicate`), and is value code of its field's type: `ConfigEntry`
- `RunConfig` is a native type, which no call constructs (`call.not_callable`)
- A configuration on an application's run statement is `run.configuration`
- An application injects `run_config` and `global_state`. Its `put` values and entry arguments may read `run_config` after its `inject`. The `inject` the driver writes for a supplied configuration binds no name there.
- An integration test injects it before its other statements; an eval there names the injected local for the fields it leaves out (`ExprKind::Eval::inherited`)
- `inject run_config` in a function or a test that is no integration test, or after an integration test's other statements, is `inject.position`; braces on any other capability are `inject.configuration`

driver: done

- `hgl run --config FIELD=VALUE` is what starts an application: a field it gives takes the place of the application's default, an `end` takes out a default `length` and a `length` a default `end` (RUN-2)
- `hgl test` supplies nothing to an integration test's `run_config`: its defaults stand

lowering: done

- An eval's configuration is held in written order when two entries may fail or one may assign through a block or `var` call (EXPR-13, FN-15). Omitted fields come from the injected `run_config` (`hgl_lower::runs::Bounds`). Tested in `runs` and `demo.timing`.
- Every field of an application's run is the `run_config` it injects (`hgl_lower::runs::Runs::application`).

hgraph: done

- Emits supplied and inherited `run_config` fields for evals, integration tests and
  applications in source order.
