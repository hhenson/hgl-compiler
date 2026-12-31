## TEN-1

analyser: done

- The pairings are core's candidates, found as any operator's are: `date ± tenor`, `tenor ± tenor`, scaling in either order, negation, the order and `<=>`
- A tenor on the left of a date, an instant that is no date, and a division are `operator.no_candidate`

hgraph: done

- Writes tenor arithmetic, comparison and date movement through the selected native or
  HGL candidate.

hgl-rust: partial

- The native table covers tenor arithmetic, comparison and the optional
  `business_days` count. Operand emission and the HGL candidates for reversed
  scaling and date movement (2b) remain open.

## TEN-2

hgraph: done

- Uses the native count arithmetic, including mixed-unit and range errors.

hgl-rust: partial

- Value rules check each count and report `tenor.mixed_units` or
  `numeric.out_of_range`. The analyser folds the same operations. The Rust
  target still needs to emit tenor arithmetic.

## TEN-3

hgraph: done

- Uses count-wise tenor comparison, preserving the unordered result for incompatible
  counts or forms.

hgl-rust: partial

- Count-wise comparison gives all four `CmpResult` outcomes, including
  unordered for crossed counts and different forms. Emitting these values
  and calling the HGL comparison defaults (2b) remain open.

## TEN-4

hgraph: done

- Calls core's calendar movement candidate and its month-then-day native with checked
  final dates.

hgl-rust: partial

- `moved` clamps the day after shifting months, adds days and checks only
  the final date. Emitting the date and tenor operands and calling the HGL
  calendar functions (2b) remain open.

## TEN-5

analyser: done

- `calendar` is an option of `+` and `-`, an argument of the candidate that takes it (EXPR-10); a calendar is a value `business_day` has a candidate for, and one that has none finds no candidate
- A connected calendar is an input of the selected value candidate in either spelling (EXPR-14 and FN-6).

hgraph: done

- Binds the calendar argument or core's default and specializes the generic calls of the
  calendar predicate.

hgl-rust: partial

- `weekend` identifies Saturday and Sunday. Calendar arguments and
  `business_day` calls await HGL value functions (2b).

## TEN-6

hgraph: done

- Emits core's calendar candidate for movement by business days, including the starting
  business-day choice.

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

- `same_month` compares both year and month. Rolling candidates await HGL
  value functions (2b) and `rolling_number` needs enum representation (3c).

## TEN-9

hgraph: done

- Writes the native tenor-to-text conversion including mixed month/day units, signed
  counts and zero.

hgl-rust: partial

- The value conversion writes the largest units with each count's sign
  and preserves `0B` and `0D`. The transpiler still needs to emit the
  `tenor` to `str` conversion.

## TEN-10

hgraph: partial

- Writes core's `end_of_month` for dates, UTC instants and civil datetimes
  in value code. Lifted calls still need coverage.

## TEN-11

hgraph: partial

- Writes core's `day_of_week` of a `date`, a `datetime` and a `civil_datetime`, in value code and lifted. Core writes it in HGL.
- Core also supplies the weekday in a `zoned_datetime`'s own zone.
  Lifted calls for that type still need coverage.

## TEN-12

hgraph: done

- Writes core's enum `DayOfWeek`, numbered from 1, with its conversion to `i64`.
