## ASG-1

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-2

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-3

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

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

analyser: unscheduled

- Configured compound assignments await compiler #1051 and hgl_core#187.
- Pending runtime case (#4939, EXPR-18, ERR-15): with `q` holding
  `err(error(message: "old", code: "old"))`, `q //={zero: .error} (1 // d)`
  raises `numeric.division_by_zero` for `d = 0` and `old` for `d = 1`.
