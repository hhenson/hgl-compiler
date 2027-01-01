## CORE-1

docs: unscheduled

## CORE-2

docs: unscheduled

## CORE-3

docs: unscheduled

## CORE-4

docs: unscheduled

## CORE-5

docs: unscheduled

## CORE-6

docs: unscheduled

## CORE-7

docs: unscheduled

## CORE-8

docs: unscheduled

## CORE-9

docs: unscheduled

- Scope of core's operations.

## CORE-10

analyser: planned

- Authoring preference: a lifted `const fn` is preferred over a temporal candidate when an operation keeps no state, controls no activation, and needs no `start` or `stop` (dispatch itself follows GEN-5o).

## CORE-11

analyser: partial

- Calls inside Core bodies stay closed to outside declarations in four ways (single function, private operator, concrete Core candidate matching the operands, or an exported operator requested by `requires`), plus built-in bracket/dot accesses and hook child reads.
- `hgl check --open-calls` lists each operator call of the bodies, defaults and header constants that is not shown to be closed: `open` where a program's candidate could be selected in its place, by the GEN-5 step that would prefer it, and `undecided` where the analyser cannot tell (#3721). The CLI exits with status 1 for a nonempty list. GEN-19f applies to both bracket and named slices, and closes calls whose receivers limit selection to core's candidates. A comparison that selects the branch of a pass is a constant (CTRL-16) and no call. Units: `open_calls`, `values/open_cases`. Tests: `open_calls`. Left: a call of a generic body whose operand's type or connection only an instance settles is `undecided`, but for the cases the body shows: the types of a membership, the kinds of a pack's keys, and the lengths of a spread whose entries are of one type and have no names. A pack spread twice has one length. A length that a `requires`, an operator's own bounds or a pass's `if` may exclude shows a call closed and never open.

- GEN-5m includes a rival that keeps an anonymous result or takes a callback input at the type supplied by another argument, including a type inside a collection. Several inputs and the result can share that type. GEN-5l compares contextual enum members in written aggregate entries. A conditional that already gives a nullable value needs no nullable widening (CTRL-10). Tests in `open_calls` compare each finding with selection beside a rival.

lowering and transpilers: partial

- The private `_list_len`, `_set_len` and `_dict_len` bind directly to the
  collection size providers (COLL-1, #5147). Core must still declare them and
  use them in its collection order and mapping helpers (hgl_core#983).
