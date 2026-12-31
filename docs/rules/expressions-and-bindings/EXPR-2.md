## EXPR-2

analyser: partial

- In a value function, a hook and a graph, the arguments of a value function's call, positional before named, and of a struct's construction, all named; duplicate, unknown, missing, surplus and mistyped arguments rejected
- A named operator call, and a symbol's configuration, may name an option its candidates declare
- Written `getitem_` and `getattr_` calls reject a positional argument following a named one at that argument (`argument.order`, #3120). Tested in `element_reads`.
- Binds, indexes and spreads homogeneous and reflected packs. Ordinary generic
  calls use their fitted parameter types. FN-17 and GEN-7 record remaining callback
  and forwarded type-evidence limits.

lowering: partial

- Graph wiring holds arguments that act or can fail in evaluation order, written arguments before defaults; it names each temporary before its use and holds earlier arguments across a later rebinding, named calls included (`hgl_lower::wire`, #1656).
- Hook operands use the call ordering rule, including checked reads. Changes include blocks with statements and calls that can assign a place through a `var` argument (FN-15, #3556).
- A value call holds its arguments in the order written and says whether each is evaluated before the next (`code::Call`, #3713). Tested in `node_calls` and `tests/check.rs`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Materializes arguments that can change state or fail in written order, before filling
  omitted defaults. Applies this to calls, constructors, lifted operands and entry
  calls. A scalar output payload read in a hook can fail when unset (TIME-7), and
  a native type's property wherever it is read (NATIVE-6).
- Emits statement-block field defaults for concrete and specialized structs
  (UNIT-8, TYPE-5). In the emitted forms an omitted field default can propagate
  a failure. Calls with no resolved target or argument slot have defensive reports.
- Left: not itemised; the target reports each form it does not write.

hgl-rust: partial

- Scalar native calls in node handlers use lowering's hold decision. Named
  arguments reach the native in parameter order after any ordered evaluations.
  The release tests cover two failing operands in positional and named calls
  and skip both operands in an untaken arm.
- Lifted native calls visit operands in written order for the first refusal
  (ERR-9) and wire connections in parameter order. See `natives::tests`.
- Left: HGL function calls and passing places.
