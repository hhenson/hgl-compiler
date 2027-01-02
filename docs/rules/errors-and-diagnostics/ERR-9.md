## ERR-9

runner: done

- Front-end errors reach analysis of declaration-owned and file-owned rejection cases before candidate contracts are checked (#2338).

analyser: partial

- The diagnostics sink refuses a report equal to one it holds, so two passes that find the same fault tell it once. A second read of a file, or of an open `bind` with the same arguments, into one sink refuses what the first did (`recovery`, `binds`). Tests in `hgl_diagnostics`.
- A generic type given too few or too many arguments supplies an unknown type each time it is read, also into a sink that has its `generic.argument_count` already, and is reported once (GEN-2, #5853). Test: `a_rejected_application_supplies_no_type_each_time_it_is_read` in `analyser_generics`.
- A list of generic arguments with a rejected one is left unjudged for the lengths of its packs (GEN-10d, GEN-14), and an adaptor whose instance GEN-7 rejects is not asked for its channel calls (SVC-13), each time they are read or checked, also into a sink that has the report already (#5894). Two instances of one open `bind` that repeat a `switch` label are one report, however often each is checked (CTRL-6, GEN-7p). Tests: `a_list_with_a_rejected_argument_is_left_unjudged_each_time_it_is_read` in `analyser_generics`, `a_rejected_adaptor_instance_ends_its_check_each_time` and `two_instances_of_one_bind_share_the_report_of_a_repeated_label` in `binds`.
- An `instantiate` request that neither role of a pair admits is recorded for none each time it is read, also into a sink that has its report already (GEN-8, #5951). Test: `a_rejected_paired_request_is_not_recorded_each_time_it_is_read` in `resolution`.
- A grouped constructor, a result payload (ERR-2) and a required operand under a unary operator or beside a deferred input still report `constant.failure`. A short-circuited operand is skipped (EXPR-6). Tests in `constant_parts`.
- A type that is not known is reported once, and nothing is reported of its uses
- A named test's helper that takes a name imported in any part is reported at its declaration (TST-2). It still binds in its test, so a use in a part without the import is of the helper and is not reported.
- When a callback input lacks a type, `generic.unresolved` stands alone. A sibling argument that needs a reflected member reports `pack.name` only when the pack is known and lacks that key (FN-17, GEN-17, #495).
- An initializer error that leaves a local's type unknown does not add `name.hides_declaration` (UNIT-12). A known type from a direct call, query operand or generic instance still counts, including a binding in a rejected `expect` condition (FN-20). Both hiding and dropped-value checks use the original error site when an instance reports at the call (GEN-7). Each dropped expression is checked against errors in its own reading. A later error in the body or an `expect` condition leaves earlier drops intact. A rejected outer call can still contain a valid call, even when the result mismatch (EXPR-5) labels that inner call.
- A fixed-arity type constructor keeps one edge for each grammar slot: an operand the parser found missing is an empty gap in its slot, so one written after it is not read as it (`dict<, V>`, `rolling_window<T, , minimum>`); a node that fills no slot stays outside the edges
- A module constant whose failure the constant reader establishes is rejected where it is declared (`constant.failure`, UNIT-13), and nothing is reported of its uses
- A failed constant evaluation in a list size or either window bound reports `constant.failure` at the size or at the application that fixes its arguments (TYPE-10, TYPE-11, GEN-7l).
- A written enum number that overflows or divides by zero gets `constant.failure` at the expression (TYPE-7), including integer `//` and `%` with explicit `zero: .fail` (NUM-12). An outer `zero: .error` leaves failures in either operand intact. Following unnumbered members have no known number and add no report.
- A date displaced outside the civil range and a failed operand of a configured Boolean link report `constant.failure` at the constant declaration (OPS-10, EXPR-20). Tests: `constant_values`.
- In a constant, an operand of a part read, a slice (`slice(xs, 1)` too) or core's `len` that fails is `constant.failure`, though the part taken is another or the read is not worked out: `[1 // 0, 7][len([7])]`, `Box(value: 1 // 0).value`, `len<list<i64>>([1, 1 // 0])` (UNIT-13, EXPR-2). A type that the call writes or a field gives decides what its literals are (EXPR-5), and a skipped operand is not judged (EXPR-6); a configured connective skips none (EXPR-20). What is left is under UNIT-13. Two `i64` divided by zero fail beside an `f64` too (NUM-12). Tests: `constant_values`.
- Known required-constant failures in parameter and field defaults use `constant.failure` (UNIT-8)
- A tuple's index whose evaluation fails, `row[1 // 0]`, is `constant.failure`, in the instance where a generic argument decides it (GEN-7l); one with a position outside the tuple is `tuple.index` (EXPR-7)
- A generic value argument a generic body works out from its own parameters, `times<(M * 2)>`, whose evaluation fails with what an instance gives them is `constant.failure`, and one that this compiler does not work out `generic.argument_constant`, at the call that makes the instance, as the same argument written in place is, and the callee's `requires` is then not told ("Failure during argument evaluation precedes later admission checks"); one fault is reported once at each such call
- A written generic argument in which the value an `if` selects repeats a dictionary key or a set member is `dict.duplicate_key` or `set.duplicate_member` alone, with no `constant.failure` beside it (EXPR-9, GEN-7l). Only the report of that same pair counts, and any other failure in the argument is still reported beside it. Tests: `constant_parts`.
- Left: Required-constant failures the constant reader cannot establish in module
  constants, parameter defaults or struct-field defaults can pass checking and
  fail at runtime — for example, user-defined `const fn` calls (unlike supported
  enum constructors), indexing expressions such as `[8, 9][11]`, and blocks that
  bind local values (#240). A generic value argument it does not work out is
  `generic.argument_constant`, but an entry of a constant that a call computes,
  which is read at runtime.

optimiser: planned

- Folding keeps the failure phase of an executed operation
