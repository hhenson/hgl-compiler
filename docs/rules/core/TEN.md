## TEN-1

analyser: done

- The pairings are core's candidates, found as any operator's are: `date ± tenor`, `tenor ± tenor`, scaling in either order, negation, the order and `<=>`
- A tenor on the left of a date, an instant that is no date, and a division are `operator.no_candidate`

hgraph: done

- Writes tenor arithmetic, comparison and date movement through the selected native or
  HGL candidate.

hgl-rust: partial

- Value code writes each pairing, and a node keeps a tenor in a cell. Tests:
  `a_tenor_is_written_in_value_code`, `natives_of_core_compile_and_run`.
- Left: a connection or a setting of a tenor.

## TEN-2

hgraph: done

- Uses the native count arithmetic, including mixed-unit and range errors.

hgl-rust: done

- Value code checks each count and raises `tenor.mixed_units` or `numeric.out_of_range`.
  The analyser folds the same operations.

## TEN-3

hgraph: done

- Uses count-wise tenor comparison, preserving the unordered result for incompatible
  counts or forms.

hgl-rust: done

- Count-wise comparison gives all four `CmpResult` outcomes, including unordered for
  crossed counts and different forms. The Boolean comparisons read it.

## TEN-4

hgraph: done

- Calls core's calendar movement candidate and its month-then-day native with checked
  final dates.

hgl-rust: done

- `moved` clamps the day after shifting months, adds days and checks only the final date.
  Value code calls core's calendar functions with it.

## TEN-5

analyser: done

- `calendar` is an option of `+` and `-`, an argument of the candidate that takes it (EXPR-10); a calendar is a value `business_day` has a candidate for, and one that has none finds no candidate
- A connected calendar is an input of the selected value candidate in either spelling (EXPR-14 and FN-6).

hgraph: done

- Binds the calendar argument or core's default and specializes the generic calls of the
  calendar predicate.

hgl-rust: partial

- Value code moves a date on core's `Weekdays`.
- Left: a calendar of a program's own, which a function of core would call back (#5517).

## TEN-6

hgraph: done

- Emits core's calendar candidate for movement by business days, including the starting
  business-day choice.

hgl-rust: partial

- Value code writes core's counts of business days on `Weekdays`.
- Left: a calendar of a program's own (#5517).

## TEN-7

analyser: done

- `rolling_rule` is an option of `+` and `-`, with `calendar` or alone; a rolling rule is a value `roll` has a candidate for

hgraph: done

- Emits core's movement and rolling calls with the selected calendar and rolling rule.

## TEN-8

hgraph: done

- Emits core's rolling candidates and the calendar primitives on which they depend.
- Core's private `rolling_number(value: Rolling) -> i64` reads the declared member number directly from enum metadata (TYPE-7).

hgl-rust: partial

- Value code rolls a date by core's four rules on `Weekdays`. `rolling_number` is the
  member's own number.
- Left: a calendar or a rule of a program's own (#5517).

## TEN-9

hgraph: done

- Writes the native tenor-to-text conversion including mixed month/day units, signed
  counts and zero.

hgl-rust: done

- Writes the largest units with each count's sign and keeps `0B` and `0D`, by `convert<str>`
  and in `format`.

## TEN-10

hgraph: partial

- Writes core's `end_of_month` for dates, UTC instants and civil datetimes
  in value code. Lifted calls still need coverage.

hgl-rust: done

- Writes core's `end_of_month` for dates, UTC instants and civil datetimes in value code,
  and a lifted call for a date. The core conformance cases pass.

## TEN-11

hgraph: partial

- Writes core's `day_of_week` of a `date`, a `datetime` and a `civil_datetime`, in value code and lifted. Core writes it in HGL.
- Core also supplies the weekday in a `zoned_datetime`'s own zone.
  Lifted calls for that type still need coverage.

hgl-rust: partial

- Writes `day_of_week` for a `date`, a `datetime` and a `civil_datetime`, including a program's
  candidate for its own type, and lifts the call for a date. Those core conformance cases pass.
- Left: a `zoned_datetime`, and lifted calls for the other types.

## TEN-12

hgraph: done

- Writes core's enum `DayOfWeek`, numbered from 1, with its conversion to `i64`.

hgl-rust: done

- Writes `DayOfWeek` numbered from 1 and its conversion to `i64`; the core conformance case passes.
