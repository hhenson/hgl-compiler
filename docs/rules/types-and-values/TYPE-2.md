## TYPE-2

lexer: done

- Literal dates keep years 1 to 9999; literal durations fit signed 64-bit microseconds

analyser: partial

- Each temporal scalar a type of its own
- A temporal constant is the value it denotes: two `datetime`s are one where they are one UTC instant (UNIT-13: "`@2026-09-03T09:30Z` and `@2026-09-03T10:30+01:00`, one instant"), and two `zoned_datetime`s where they are one instant in one zone ("zone aliases are distinct names"); a `zoned_time` is its parts. A `zoned_datetime` written without its offset has no value here (LEX-12)
- Left: The cold reader can leave a date computed through a call unevaluated.
  Calendar arithmetic checks its result's domain when it executes (#240).
- The six types with date or clock properties have those of their row of the table and no other member, each an `i64`: of a value, a part, a `T?` and a result, by `getattr_` too, and of a connection, where it lifts (#2499). One of a constant is a constant: of a `datetime` in UTC, of a `zoned_datetime` on its own clock. None is known of one written without its offset (LEX-12). Tests: `date_parts`.

hgraph: partial

- Writes temporal scalar domains as distinct SDK value types, including civil time and
  zoned values, with provider-backed zone lookup. A supplied `timezone` or
  `zoned_time` connection replays and records as the value it is (#957).
- A date or clock property is `hglrt::year_of` and its like (`temporal.h`, #2499). Tests: `date_parts`, `demo.date_parts`.
- A `zoned_datetime`'s text keeps non-zero offset seconds (`-04:56:02`) and writes
  whole-minute offsets as `±HH:MM` (#2563).
- Left: Unsupported
  literal forms and types are reported.

hgl-rust: partial

- The Rust engine checks date, time, datetime, civil datetime and duration layouts against their scalar domains. Zoned values remain open.
- The same datetime range applies to clock estimates and dated wall-clock
  wakes (CAP-3, CAP-4, CAP-8).
