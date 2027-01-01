## ASG-1

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-2

analyser: partial

- A compound assignment takes its symbol's options in braces after the token. One that the symbol does not declare is `argument.unknown` (EXPR-18). Tests: `var_parameters`.
- Left: options that a candidate of the compound identity declares. They wait for core's declarations (#1051, hgl_core#187).

## ASG-3

analyser: partial

- `a op= b` assigns what the symbol gives. Where it gives another type than the place's, the statement rejects. With options that is `operator.no_candidate`. Tests: `var_parameters`.
- Left: the identity's default candidate, and a more specific one of a program, which no compound assignment selects yet (#1051, hgl_core#187).

## ASG-4

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-5

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-6

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-7

analyser: partial

- `/=`, `//=` and `%=` take `zero` as their symbols do. The policy must give the type of the place, so `.error` takes a place that holds a `result`, and any other is `operator.no_candidate`. Tests: `var_parameters`.
- The right operand runs first. The place is then read as an operand, and an Err that it holds is raised (EXPR-18, ERR-15). Tests: `demo.result_forms`.
- Left: core's candidate for each result type. Until it declares them the symbol's candidate stands for each (#1051, hgl_core#187).
