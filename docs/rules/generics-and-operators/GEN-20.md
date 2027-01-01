## GEN-20

analyser: partial

- A result payload reached through a struct-proved binding and given to a `var` parameter reports only `binding.immutable` (EXPR-34, FN-15, #3079). Tests: `is_values.rejected`.
- An assignment to a place that is never assigned rejects with `binding.immutable`: a module `const`, a field of an `error`, a part of `out` of a `ref` result, and a compound assignment to that `out`. An assignment to `.value` or `.error` of a result, or the place given to a `var` parameter, is one `binding.immutable`, and not the guard's `result.required_variant` (#1282): through a nullable read, from a module constant, from a capture, when the place settles in a graph instance, and before the exact write-back type is checked. A read in the place's own index keeps its report. A compound assignment to `out` outside a `when` reports `out.lifecycle` once.
- An element of a `str` or a `bytes`, and in a graph one of a window, is read-only: assigning it, compound or not, or giving it to a `var` parameter is `binding.immutable` (GEN-20b, #2935). Tests: `element_reads`.
- A date or clock property is never assigned: a write to one, compound or not, or one given to a `var` parameter is `binding.immutable`, and a name that is none is `member.unknown` (GEN-20b, TYPE-2, #2499). Tests: `date_parts`. Pinned Core declares no `setattr_`, so a written call of it is `name.unknown`.
- Assigning a member of a type with no members, or passing it to a `var` parameter, rejects at the member name (#2267). A plain assignment asks only for a setter. Core declares no `setattr_` that writes back a value read by a candidate of `getattr_`. Tested in `value_code`.
- An element of a type that is none of the language's own takes no write: a plain or a compound assignment, one inside it, and one given to a `var` parameter are `operator.no_candidate`, since pinned Core declares no `setitem_` (GEN-20d, GEN-20e, #1283). A plain assignment asks for no read. Tests: `bracket_candidates`.
- GEN-20g admits a field or index reached through a nullable place for assignment or a `var` argument. A place reached through a result's implicit payload read reports `binding.immutable`. Tests include `result_receivers_are_read_only`.
- Left: assignments bind `setitem_` and `setattr_` and select their candidates; a list write's option, a program candidate's read and write-back, and the places in composition.

hgraph: partial

- GEN-20g checks nullable receivers while looking up a writable place, after the right side or the call's arguments. It keeps the payload writable at every depth. Tests include `examples.assignment_through`.
- Left: named setters and writes through nullable connections.
